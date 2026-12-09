//! Painel de ferramentas de desenvolvimento e painel de logcat.

use super::icons::{Icon, icon_button};
use super::theme;
use crate::procstat;
use crate::session::{AppAction, Cmd, LogLine, Session};
use eframe::egui::{self, Align, Color32, Layout, RichText, TextWrapMode};
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

pub struct Tools {
    url: String,
    port: String,
    sms_from: String,
    sms_text: String,
    phone: String,
    lat: String,
    lon: String,
    battery_level: i32,
    charging: bool,
    battery_loaded: bool,
    log_filter: String,
    log_level: usize,
    log_pkg: String,
    log_pkg_sent: String,
    stats: Stats,
}

#[derive(Default)]
struct Stats {
    last: Option<Instant>,
    frames: u64,
    fps: f32,
    engine: Option<procstat::Sample>,
    engine_cpu: f32,
    own: Option<procstat::Sample>,
    own_cpu: f32,
}

impl Default for Tools {
    fn default() -> Self {
        Tools {
            url: String::new(),
            port: "8081".into(),
            sms_from: "11999990000".into(),
            sms_text: String::new(),
            phone: "11999990000".into(),
            lat: "-23.55052".into(),
            lon: "-46.63331".into(),
            battery_level: 100,
            charging: true,
            battery_loaded: false,
            log_filter: String::new(),
            log_level: 0,
            log_pkg: String::new(),
            log_pkg_sent: String::new(),
            stats: Stats::default(),
        }
    }
}

const LEVELS: [(&str, char); 5] = [("Tudo", 'V'), ("Debug", 'D'), ("Info", 'I'), ("Avisos", 'W'), ("Erros", 'E')];

fn level_rank(c: char) -> u8 {
    match c {
        'V' => 0,
        'D' => 1,
        'I' => 2,
        'W' => 3,
        'E' => 4,
        'F' | 'A' => 5,
        _ => 0,
    }
}

fn level_color(c: char) -> Color32 {
    match c {
        'E' | 'F' | 'A' => theme::DANGER,
        'W' => theme::WARN,
        'I' => theme::TEXT,
        'D' => Color32::from_rgb(120, 170, 255),
        _ => theme::MUTED,
    }
}

/// `hay` contém `needle` (já em minúsculas) ignorando maiúsculas ASCII, sem alocar.
fn contains_ci(hay: &str, needle: &str) -> bool {
    let (h, n) = (hay.as_bytes(), needle.as_bytes());
    if n.is_empty() {
        return true;
    }
    if h.len() < n.len() {
        return false;
    }
    h.windows(n.len()).any(|w| w.iter().zip(n).all(|(a, b)| a.to_ascii_lowercase() == *b))
}

fn human(b: u64) -> String {
    let mb = b as f64 / (1024.0 * 1024.0);
    if mb >= 1024.0 { format!("{:.2} GB", mb / 1024.0) } else { format!("{mb:.0} MB") }
}

fn shell(s: &Session, cmd: &str, toast: &str) {
    s.send(Cmd::Shell { cmd: cmd.to_string(), toast: Some(toast.to_string()) });
}

fn section(ui: &mut egui::Ui, title: &str, open: bool, add: impl FnOnce(&mut egui::Ui)) {
    egui::CollapsingHeader::new(RichText::new(title).strong()).default_open(open).show(ui, |ui| {
        ui.spacing_mut().item_spacing.y = 6.0;
        add(ui);
        ui.add_space(2.0);
    });
}

/// Linha "rótulo .... [Ligar] [Desligar]" para ajustes do sistema que não têm estado legível.
fn on_off(ui: &mut egui::Ui, s: &Session, label: &str, on: &str, off: &str) {
    ui.horizontal(|ui| {
        ui.label(label);
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if ui.small_button("Desligar").clicked() {
                shell(s, off, &format!("{label}: desligado"));
            }
            if ui.small_button("Ligar").clicked() {
                shell(s, on, &format!("{label}: ligado"));
            }
        });
    });
}

fn choices(ui: &mut egui::Ui, s: &Session, label: &str, opts: &[(&str, String)]) {
    ui.horizontal(|ui| {
        ui.label(label);
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            for (name, cmd) in opts.iter().rev() {
                if ui.small_button(*name).clicked() {
                    shell(s, cmd, &format!("{label}: {name}"));
                }
            }
        });
    });
}

fn update_stats(t: &mut Tools, s: &Session) {
    let now = Instant::now();
    let due = t.stats.last.is_none_or(|l| now.duration_since(l) >= Duration::from_millis(1000));
    if !due {
        return;
    }
    let dt = t.stats.last.map(|l| now.duration_since(l).as_secs_f32()).unwrap_or(0.0);
    let frames = s.shared.frames.load(Ordering::Relaxed);
    if dt > 0.0 {
        t.stats.fps = (frames - t.stats.frames) as f32 / dt;
    }
    t.stats.frames = frames;
    t.stats.last = Some(now);

    let cpu = |old: &Option<procstat::Sample>, new: &Option<procstat::Sample>| match (old, new) {
        (Some(a), Some(b)) if dt > 0.0 => (b.cpu_ns.saturating_sub(a.cpu_ns)) as f32 / (dt * 1e9) * 100.0,
        _ => 0.0,
    };
    let engine = s.shared.pid().and_then(procstat::sample);
    t.stats.engine_cpu = cpu(&t.stats.engine, &engine);
    t.stats.engine = engine;
    let own = procstat::sample(std::process::id() as i32);
    t.stats.own_cpu = cpu(&t.stats.own, &own);
    t.stats.own = own;
}

pub fn drawer(ui: &mut egui::Ui, t: &mut Tools, s: &Session) {
    let shared = &s.shared;
    let adb = shared.adb_ready.load(Ordering::Relaxed);
    update_stats(t, s);
    ui.ctx().request_repaint_after(Duration::from_millis(1000));

    if !t.battery_loaded
        && let Some(b) = shared.battery.lock().unwrap().clone()
    {
        t.battery_level = b.charge_level;
        t.charging = b.charger != 0;
        t.battery_loaded = true;
    }

    ui.horizontal(|ui| {
        ui.label(RichText::new("Ferramentas").size(15.0).strong());
        if !adb {
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.label(RichText::new("aguardando adb…").color(theme::MUTED).size(11.0));
            });
        }
    });
    ui.add_space(2.0);

    egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
        section(ui, "Desenvolvimento", true, |ui| {
            ui.add_enabled_ui(adb, |ui| {
                ui.horizontal(|ui| {
                    let edit = egui::TextEdit::singleline(&mut t.url).hint_text("URL ou deep link (meuapp://tela)").desired_width(190.0);
                    let r = ui.add(edit);
                    let enter = r.lost_focus() && ui.ctx().input(|i| i.key_pressed(egui::Key::Enter));
                    if (ui.button("Abrir").clicked() || enter) && !t.url.trim().is_empty() {
                        s.send(Cmd::OpenUrl(t.url.trim().to_string()));
                    }
                });
                ui.horizontal(|ui| {
                    ui.label("adb reverse");
                    ui.add(egui::TextEdit::singleline(&mut t.port).desired_width(52.0));
                    if ui.button("Adicionar").clicked()
                        && let Ok(p) = t.port.trim().parse::<u16>()
                    {
                        s.send(Cmd::Reverse(p));
                    }
                });
                let active = shared.reverse.lock().unwrap().clone();
                if !active.is_empty() {
                    ui.horizontal_wrapped(|ui| {
                        for (dev, host) in active {
                            let txt = if dev == host { format!("{dev}  ×") } else { format!("{dev}→{host}  ×") };
                            if ui.small_button(txt).on_hover_text("Remover").clicked() {
                                s.send(Cmd::ReverseRemove(dev));
                            }
                        }
                    });
                }
                ui.horizontal(|ui| {
                    if ui
                        .button("Menu dev")
                        .on_hover_text(super::kbd("Tecla Menu: abre o menu de desenvolvedor do React Native (⌘M)"))
                        .clicked()
                    {
                        s.evdev_press(139);
                    }
                    if ui.button("Recarregar").on_hover_text(super::kbd("Envia R R: recarrega o bundle do React Native (⌘R)")).clicked() {
                        s.text("rr");
                    }
                });
            });
        });

        section(ui, "Aparência e sistema", false, |ui| {
            ui.add_enabled_ui(adb, |ui| {
                on_off(ui, s, "Tema escuro", "cmd uimode night yes", "cmd uimode night no");
                on_off(ui, s, "Mostrar toques", "settings put system show_touches 1", "settings put system show_touches 0");
                on_off(
                    ui,
                    s,
                    "Limites de layout",
                    "setprop debug.layout true; service call activity 1599295570 >/dev/null",
                    "setprop debug.layout false; service call activity 1599295570 >/dev/null",
                );
                on_off(
                    ui,
                    s,
                    "Não manter atividades",
                    "settings put global always_finish_activities 1",
                    "settings put global always_finish_activities 0",
                );
                let anim = |v: &str| {
                    format!(
                        "settings put global window_animation_scale {v}; settings put global transition_animation_scale {v}; \
                         settings put global animator_duration_scale {v}"
                    )
                };
                choices(ui, s, "Animações", &[("0×", anim("0")), ("0,5×", anim("0.5")), ("1×", anim("1"))]);
                let font = |v: &str| format!("settings put system font_scale {v}");
                choices(ui, s, "Fonte", &[("0,85", font("0.85")), ("1,0", font("1.0")), ("1,3", font("1.3")), ("2,0", font("2.0"))]);
            });
        });

        section(ui, "Bateria", false, |ui| {
            let mut changed = false;
            changed |= ui.add(egui::Slider::new(&mut t.battery_level, 0..=100).suffix(" %")).changed();
            changed |= ui.checkbox(&mut t.charging, "Carregando").changed();
            if changed {
                s.send(Cmd::Battery { level: t.battery_level, charging: t.charging });
            }
        });

        section(ui, "Localização", false, |ui| {
            ui.horizontal(|ui| {
                ui.label("Lat");
                ui.add(egui::TextEdit::singleline(&mut t.lat).desired_width(84.0));
                ui.label("Lon");
                ui.add(egui::TextEdit::singleline(&mut t.lon).desired_width(84.0));
            });
            ui.horizontal_wrapped(|ui| {
                for (name, lat, lon) in [
                    ("São Paulo", "-23.55052", "-46.63331"),
                    ("Rio", "-22.90685", "-43.17290"),
                    ("Lisboa", "38.72225", "-9.13934"),
                    ("Nova York", "40.71278", "-74.00594"),
                ] {
                    if ui.small_button(name).clicked() {
                        t.lat = lat.into();
                        t.lon = lon.into();
                    }
                }
            });
            if ui.button("Aplicar localização").clicked() {
                let parse = |v: &str| v.trim().replace(',', ".").parse::<f64>();
                match (parse(&t.lat), parse(&t.lon)) {
                    (Ok(lat), Ok(lon)) if (-90.0..=90.0).contains(&lat) && (-180.0..=180.0).contains(&lon) => {
                        s.send(Cmd::Gps { lat, lon });
                    }
                    _ => shared.toast_err("Latitude ou longitude inválida"),
                }
            }
        });

        section(ui, "Telefone e SMS", false, |ui| {
            ui.horizontal(|ui| {
                ui.label("Número");
                ui.add(egui::TextEdit::singleline(&mut t.phone).desired_width(120.0));
            });
            ui.horizontal(|ui| {
                if ui.button("Ligar para o dispositivo").clicked() {
                    s.send(Cmd::Call { number: t.phone.trim().to_string(), hang_up: false });
                }
                if ui.button("Encerrar").clicked() {
                    s.send(Cmd::Call { number: t.phone.trim().to_string(), hang_up: true });
                }
            });
            ui.horizontal(|ui| {
                ui.label("De");
                ui.add(egui::TextEdit::singleline(&mut t.sms_from).desired_width(120.0));
            });
            ui.add(
                egui::TextEdit::multiline(&mut t.sms_text)
                    .hint_text("Texto do SMS (ex.: código de verificação)")
                    .desired_rows(2)
                    .desired_width(f32::INFINITY),
            );
            if ui.button("Enviar SMS").clicked() && !t.sms_text.trim().is_empty() {
                s.send(Cmd::Sms { from: t.sms_from.trim().to_string(), text: t.sms_text.clone() });
            }
        });

        section(ui, "Biometria", false, |ui| {
            if ui.button("Tocar no sensor de digital").on_hover_text("Simula o dedo 1 cadastrado").clicked() {
                s.send(Cmd::Fingerprint);
            }
        });

        section(ui, "Apps instalados", false, |ui| {
            ui.add_enabled_ui(adb, |ui| {
                if icon_button(ui, Icon::Refresh, "Atualizar a lista", 24.0, false).clicked() {
                    s.send(Cmd::RefreshApps);
                }
                let apps = shared.apps.lock().unwrap().clone();
                if apps.is_empty() {
                    ui.label(RichText::new("Nenhum app de terceiros instalado.").color(theme::MUTED).size(11.5));
                }
                for app in apps {
                    ui.horizontal(|ui| {
                        ui.menu_button("•••", |ui| {
                            let act = |ui: &mut egui::Ui, label: &str, action: AppAction| {
                                if ui.button(label).clicked() {
                                    s.send(Cmd::AppAction { package: app.package.clone(), action });
                                    ui.close();
                                }
                            };
                            act(ui, "Abrir", AppAction::Launch);
                            act(ui, "Forçar parada", AppAction::ForceStop);
                            act(ui, "Limpar dados", AppAction::ClearData);
                            ui.separator();
                            act(ui, "Desinstalar", AppAction::Uninstall);
                        });
                        ui.add(egui::Label::new(RichText::new(&app.package).size(11.5)).truncate());
                    });
                }
            });
        });

        section(ui, "Desempenho", true, |ui| {
            let st = &t.stats;
            let row = |ui: &mut egui::Ui, k: &str, v: String| {
                ui.horizontal(|ui| {
                    ui.label(RichText::new(k).color(theme::MUTED).size(11.5));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.label(RichText::new(v).monospace().size(11.5));
                    });
                });
            };
            row(ui, "Quadros recebidos", format!("{:.0} fps", st.fps));
            if let Some(e) = &st.engine {
                row(ui, "Engine · memória", human(e.footprint));
                row(ui, "Engine · CPU", format!("{:.0} %", st.engine_cpu));
            }
            if let Some(o) = &st.own {
                row(ui, "Rabbit Droid · memória", human(o.footprint));
                row(ui, "Rabbit Droid · CPU", format!("{:.0} %", st.own_cpu));
            }
            let boot = shared.boot_ms.load(Ordering::Relaxed);
            if boot > 0 {
                let how = if shared.attached.load(Ordering::Relaxed) { "Reconexão" } else { "Abertura" };
                row(ui, how, format!("{:.2} s", boot as f32 / 1000.0));
            }
            if let Some(serial) = shared.serial() {
                row(ui, "Serial adb", serial);
            }
        });
    });
}

pub fn logcat(ui: &mut egui::Ui, t: &mut Tools, s: &Session) {
    let shared = &s.shared;
    ui.horizontal(|ui| {
        ui.label(RichText::new("Logcat").strong());
        ui.add(egui::TextEdit::singleline(&mut t.log_filter).hint_text("Filtrar por texto ou tag").desired_width(190.0));
        egui::ComboBox::from_id_salt("log-nivel").width(84.0).selected_text(LEVELS[t.log_level].0).show_ui(ui, |ui| {
            for (i, (name, _)) in LEVELS.iter().enumerate() {
                ui.selectable_value(&mut t.log_level, i, *name);
            }
        });
        let r = ui.add(egui::TextEdit::singleline(&mut t.log_pkg).hint_text("Pacote (com.meuapp)").desired_width(170.0));
        if r.lost_focus() && t.log_pkg.trim() != t.log_pkg_sent {
            t.log_pkg_sent = t.log_pkg.trim().to_string();
            s.send(Cmd::LogcatPackage(t.log_pkg_sent.clone()));
        }
        if ui.button("Limpar").clicked() {
            s.send(Cmd::LogcatClear);
        }
        if !shared.adb_ready.load(Ordering::Relaxed) {
            ui.label(RichText::new("aguardando adb…").color(theme::MUTED).size(11.0));
        }
    });
    ui.add_space(2.0);

    let min = level_rank(LEVELS[t.log_level].1);
    let needle = t.log_filter.trim().to_ascii_lowercase();
    let pids = shared.log_pids.lock().unwrap().clone();
    let lines = shared.logcat.lock().unwrap();
    let filtered: Vec<&LogLine> = lines
        .iter()
        .filter(|l| level_rank(l.level) >= min)
        .filter(|l| pids.as_ref().is_none_or(|p| p.contains(&l.pid)))
        .filter(|l| needle.is_empty() || contains_ci(&l.msg, &needle) || contains_ci(&l.tag, &needle))
        .collect();

    egui::Frame::new().fill(theme::BG).corner_radius(8).inner_margin(6).show(ui, |ui| {
        let font = egui::FontId::monospace(11.0);
        let row_h = ui.ctx().fonts_mut(|f| f.row_height(&font));
        egui::ScrollArea::both().auto_shrink([false, false]).stick_to_bottom(true).show_rows(ui, row_h, filtered.len(), |ui, range| {
            ui.spacing_mut().item_spacing.y = 0.0;
            for l in &filtered[range] {
                let tag: String = l.tag.chars().take(22).collect();
                let text = format!("{} {:>5} {} {:<22} {}", l.time, l.pid, l.level, tag, l.msg);
                let label =
                    egui::Label::new(RichText::new(text).font(font.clone()).color(level_color(l.level))).wrap_mode(TextWrapMode::Extend);
                ui.add(label);
            }
        });
    });
}
