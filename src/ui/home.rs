//! Tela inicial: lista de dispositivos, criação, configuração e remoção.

use super::icons::{Icon, icon_button};
use super::theme;
use crate::avd::{self, Avd, NewAvd, PROFILES};
use crate::engine::{self, LaunchOptions, Running};
use crate::grpc::{Channel, proto};
use crate::sdk::{Sdk, SystemImage};
use crate::session::UiPrefs;
use eframe::egui::{self, Align, Layout, RichText, Stroke, vec2};
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

pub enum Action {
    Open(Avd, LaunchOptions),
}

struct NewForm {
    name: String,
    image: usize,
    profile: usize,
    ram: u32,
    cores: u32,
    error: Option<String>,
}

struct SettingsForm {
    avd: Avd,
    ram: u32,
    cores: u32,
    opts: LaunchOptions,
    prefs: UiPrefs,
    reverse: String,
    error: Option<String>,
}

enum Dialog {
    None,
    New(NewForm),
    Settings(Box<SettingsForm>),
    ConfirmDelete(Avd),
    ConfirmWipe(Avd),
}

pub struct Home {
    avds: Vec<Avd>,
    running: Vec<Running>,
    images: Vec<SystemImage>,
    engine_version: String,
    last_refresh: Instant,
    pub notice: Option<(String, Instant)>,
    sizes: Arc<Mutex<HashMap<String, u64>>>,
    dialog: Dialog,
}

fn human_size(b: u64) -> String {
    let gb = b as f64 / (1024.0 * 1024.0 * 1024.0);
    if gb >= 1.0 { format!("{gb:.1} GB") } else { format!("{:.0} MB", b as f64 / (1024.0 * 1024.0)) }
}

/// Modos de GPU do engine oferecidos nas configurações do dispositivo.
const GPU_MODOS: &[(&str, &str)] = &[
    ("host", "GPU do computador"),
    ("auto", "Automático"),
    ("swiftshader_indirect", "Software, sem GPU"),
    #[cfg(windows)]
    ("angle_indirect", "ANGLE (DirectX)"),
];

pub fn host_cores() -> u32 {
    std::thread::available_parallelism().map(|n| n.get() as u32).unwrap_or(4)
}

impl Home {
    pub fn new(sdk: Option<&Sdk>) -> Self {
        let mut h = Home {
            avds: Vec::new(),
            running: Vec::new(),
            images: sdk.map(Sdk::system_images).unwrap_or_default(),
            engine_version: sdk.and_then(Sdk::engine_version).unwrap_or_else(|| "?".into()),
            last_refresh: Instant::now(),
            notice: None,
            sizes: Arc::new(Mutex::new(HashMap::new())),
            dialog: Dialog::None,
        };
        h.refresh();
        h
    }

    pub fn refresh(&mut self) {
        self.avds = avd::list();
        self.running = engine::running_instances();
        self.last_refresh = Instant::now();
        // O tamanho em disco exige varrer as pastas; calcula fora da thread da interface.
        let dirs: Vec<(String, std::path::PathBuf)> = self.avds.iter().map(|a| (a.name.clone(), a.dir.clone())).collect();
        let sizes = self.sizes.clone();
        std::thread::spawn(move || {
            for (name, dir) in dirs {
                let s = avd::disk_usage(&dir);
                sizes.lock().unwrap().insert(name, s);
            }
        });
    }

    fn running_of(&self, avd: &Avd) -> Option<&Running> {
        self.running.iter().find(|r| r.is(avd))
    }

    pub fn ui(&mut self, ui: &mut egui::Ui, sdk: &Sdk, rt: &tokio::runtime::Handle) -> Option<Action> {
        let ctx = ui.ctx().clone();
        let mut action = None;

        if self.last_refresh.elapsed() > Duration::from_millis(900) {
            self.avds = avd::list();
            self.running = engine::running_instances();
            self.last_refresh = Instant::now();
        }
        ctx.request_repaint_after(Duration::from_secs(1));

        egui::Panel::top("home-top").frame(egui::Frame::new().fill(theme::BG).inner_margin(egui::Margin::symmetric(18, 14))).show(
            ui,
            |ui| {
                ui.horizontal(|ui| {
                    ui.vertical(|ui| {
                        match super::brand::signature(&ctx) {
                            Some(tex) => {
                                ui.add(egui::Image::new(&tex).fit_to_exact_size(vec2(162.0, 32.0)));
                            }
                            None => {
                                ui.label(RichText::new("Rabbit Droid").size(22.0).strong());
                            }
                        }
                        ui.label(RichText::new("Simulador Android leve · Rabbit Squad").color(theme::MUTED).size(12.0));
                    });
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let btn = egui::Button::new(RichText::new("+  Novo dispositivo").color(theme::ON_ACCENT).strong())
                            .fill(theme::ACCENT)
                            .min_size(vec2(0.0, 30.0));
                        if ui.add(btn).clicked() {
                            self.dialog = Dialog::New(NewForm {
                                name: String::new(),
                                image: 0,
                                profile: 0,
                                ram: 2048,
                                cores: host_cores().min(4),
                                error: None,
                            });
                        }
                    });
                });
            },
        );

        egui::Panel::bottom("home-bottom").frame(egui::Frame::new().fill(theme::PANEL).inner_margin(egui::Margin::symmetric(18, 8))).show(
            ui,
            |ui| {
                ui.horizontal(|ui| {
                    let n = self.running.len();
                    let status = match n {
                        0 => format!("Engine {} · nenhum dispositivo rodando", self.engine_version),
                        1 => format!("Engine {} · 1 dispositivo rodando", self.engine_version),
                        _ => format!("Engine {} · {n} dispositivos rodando", self.engine_version),
                    };
                    ui.label(RichText::new(status).color(theme::MUTED).size(11.5));
                    if let Some((msg, at)) = &self.notice
                        && at.elapsed() < Duration::from_secs(6)
                    {
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            ui.label(RichText::new(msg).color(theme::WARN).size(11.5));
                        });
                    }
                });
            },
        );

        egui::CentralPanel::default().frame(egui::Frame::new().fill(theme::BG).inner_margin(egui::Margin::symmetric(18, 4))).show(
            ui,
            |ui| {
                if self.avds.is_empty() {
                    ui.add_space(60.0);
                    ui.vertical_centered(|ui| {
                        ui.label(RichText::new("Nenhum dispositivo ainda").size(16.0).strong());
                        ui.add_space(4.0);
                        ui.label(RichText::new("Crie um com o botão “Novo dispositivo”.").color(theme::MUTED));
                    });
                    return;
                }
                egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                    let avds = self.avds.clone();
                    for a in &avds {
                        if let Some(act) = self.card(ui, a, rt) {
                            action = Some(act);
                        }
                        ui.add_space(4.0);
                    }
                });
            },
        );

        if let Some(act) = self.dialogs(&ctx, sdk) {
            action = Some(act);
        }
        action
    }

    fn card(&mut self, ui: &mut egui::Ui, a: &Avd, rt: &tokio::runtime::Handle) -> Option<Action> {
        let mut action = None;
        let running = self.running_of(a).cloned();
        egui::Frame::new().fill(theme::CARD).stroke(Stroke::new(1.0, theme::BORDER)).corner_radius(12).inner_margin(14).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    ui.horizontal(|ui| {
                        let dot = if running.is_some() { theme::ACCENT } else { theme::BORDER };
                        let (r, _) = ui.allocate_exact_size(vec2(8.0, 8.0), egui::Sense::hover());
                        ui.painter().circle_filled(r.center(), 4.0, dot);
                        ui.label(RichText::new(a.display_name()).size(15.0).strong());
                    });
                    let ram = a.ram_mb();
                    let ram_txt =
                        if ram.is_multiple_of(1024) { format!("{} GB", ram / 1024) } else { format!("{:.1} GB", ram as f32 / 1024.0) };
                    ui.label(
                        RichText::new(format!("{} · {}×{} · {} · {} núcleos", a.api_label(), a.width(), a.height(), ram_txt, a.cores()))
                            .color(theme::MUTED)
                            .size(11.5),
                    );
                    let size =
                        self.sizes.lock().unwrap().get(&a.name).map(|s| format!(" · {} em disco", human_size(*s))).unwrap_or_default();
                    let (state, color) = match &running {
                        Some(r) if r.controllable() => (format!("Rodando · {}{size}", r.serial()), theme::ACCENT),
                        Some(r) => (format!("Aberto por outra ferramenta · {}{size}", r.serial()), theme::WARN),
                        None if a.has_quickboot() => (format!("Quick boot pronto{size}"), theme::MUTED),
                        None => (format!("Próxima abertura com boot completo{size}"), theme::MUTED),
                    };
                    ui.label(RichText::new(state).color(color).size(11.5));
                });
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.menu_button(RichText::new("•••").size(13.0), |ui| {
                        ui.set_min_width(190.0);
                        if running.is_none() && ui.button("Iniciar com boot a frio").clicked() {
                            let mut o = LaunchOptions::load(a);
                            o.cold_boot = true;
                            action = Some(Action::Open(a.clone(), o));
                            ui.close();
                        }
                        if ui.button("Abrir em nova janela").clicked() {
                            if let Ok(exe) = std::env::current_exe() {
                                let _ = std::process::Command::new(exe).args(["run", &a.name]).spawn();
                            }
                            ui.close();
                        }
                        if ui.button("Configurações…").clicked() {
                            let prefs = UiPrefs::load(a);
                            self.dialog = Dialog::Settings(Box::new(SettingsForm {
                                avd: a.clone(),
                                ram: a.ram_mb(),
                                cores: a.cores(),
                                opts: LaunchOptions::load(a),
                                reverse: prefs.reverse_ports.iter().map(u16::to_string).collect::<Vec<_>>().join(", "),
                                prefs,
                                error: None,
                            }));
                            ui.close();
                        }
                        if ui.button(format!("Mostrar no {}", crate::plataforma::GERENCIADOR_ARQUIVOS)).clicked() {
                            crate::plataforma::open_path(&a.dir);
                            ui.close();
                        }
                        ui.separator();
                        ui.add_enabled_ui(running.is_none(), |ui| {
                            if ui.button("Apagar dados e iniciar…").clicked() {
                                self.dialog = Dialog::ConfirmWipe(a.clone());
                                ui.close();
                            }
                            if ui.button(RichText::new("Excluir…").color(theme::DANGER)).clicked() {
                                self.dialog = Dialog::ConfirmDelete(a.clone());
                                ui.close();
                            }
                        });
                    });
                    match &running {
                        Some(r) => {
                            if icon_button(ui, Icon::Stop, "Desligar (salva o snapshot)", 30.0, false).clicked() {
                                stop(rt, r.clone());
                                self.notice = Some((format!("Desligando {}…", a.display_name()), Instant::now()));
                            }
                            let open = egui::Button::new(RichText::new("Abrir").strong()).min_size(vec2(74.0, 30.0));
                            if ui.add_enabled(r.controllable(), open).clicked() {
                                action = Some(Action::Open(a.clone(), LaunchOptions::load(a)));
                            }
                        }
                        None => {
                            let start = egui::Button::new(RichText::new("Iniciar").color(theme::ON_ACCENT).strong())
                                .fill(theme::ACCENT)
                                .min_size(vec2(74.0, 30.0));
                            if ui.add(start).clicked() {
                                action = Some(Action::Open(a.clone(), LaunchOptions::load(a)));
                            }
                        }
                    }
                });
            });
        });
        action
    }

    fn dialogs(&mut self, ctx: &egui::Context, sdk: &Sdk) -> Option<Action> {
        let mut action = None;
        let mut close = false;
        match &mut self.dialog {
            Dialog::None => {}
            Dialog::New(f) => {
                let mut created = false;
                egui::Modal::new(egui::Id::unique("novo-dispositivo")).show(ctx, |ui| {
                    ui.set_width(380.0);
                    ui.label(RichText::new("Novo dispositivo").size(17.0).strong());
                    ui.add_space(6.0);
                    if self.images.is_empty() {
                        ui.label(
                            "Nenhuma imagem de sistema instalada. Instale uma pelo SDK Manager do Android Studio \
                             (aba SDK Platforms → Show Package Details).",
                        );
                        ui.add_space(8.0);
                        if ui.button("Fechar").clicked() {
                            close = true;
                        }
                        return;
                    }
                    egui::Grid::new("novo-grid").num_columns(2).spacing([12.0, 10.0]).show(ui, |ui| {
                        ui.label("Nome");
                        ui.add(egui::TextEdit::singleline(&mut f.name).hint_text("Ex.: Pixel 9 API 36").desired_width(250.0));
                        ui.end_row();

                        ui.label("Sistema");
                        egui::ComboBox::from_id_salt("novo-img").width(250.0).selected_text(self.images[f.image].label()).show_ui(
                            ui,
                            |ui| {
                                for (i, im) in self.images.iter().enumerate() {
                                    ui.selectable_value(&mut f.image, i, im.label());
                                }
                            },
                        );
                        ui.end_row();

                        ui.label("Aparelho");
                        egui::ComboBox::from_id_salt("novo-perfil").width(250.0).selected_text(PROFILES[f.profile].label).show_ui(
                            ui,
                            |ui| {
                                for (i, p) in PROFILES.iter().enumerate() {
                                    ui.selectable_value(&mut f.profile, i, format!("{} · {}×{}", p.label, p.width, p.height));
                                }
                            },
                        );
                        ui.end_row();

                        ui.label("Memória");
                        ui.add(egui::Slider::new(&mut f.ram, 1536..=8192).step_by(256.0).suffix(" MB"));
                        ui.end_row();

                        ui.label("Núcleos");
                        ui.add(egui::Slider::new(&mut f.cores, 1..=host_cores().min(8)));
                        ui.end_row();
                    });
                    if let Some(e) = &f.error {
                        ui.add_space(4.0);
                        ui.label(RichText::new(e).color(theme::DANGER));
                    }
                    ui.add_space(10.0);
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let ok = egui::Button::new(RichText::new("Criar").color(theme::ON_ACCENT).strong()).fill(theme::ACCENT);
                        if ui.add(ok).clicked() {
                            let spec = NewAvd {
                                name: f.name.clone(),
                                image: self.images[f.image].clone(),
                                profile: PROFILES[f.profile],
                                ram_mb: f.ram,
                                cores: f.cores,
                                data_gb: 8,
                            };
                            match avd::create(sdk, &spec) {
                                Ok(_) => created = true,
                                Err(e) => f.error = Some(e.0),
                            }
                        }
                        if ui.button("Cancelar").clicked() {
                            close = true;
                        }
                    });
                });
                if created {
                    close = true;
                    self.avds = avd::list();
                }
            }
            Dialog::Settings(f) => {
                let mut saved = false;
                egui::Modal::new(egui::Id::unique("config-dispositivo")).show(ctx, |ui| {
                    ui.set_width(400.0);
                    ui.label(RichText::new(format!("Configurações · {}", f.avd.display_name())).size(17.0).strong());
                    ui.add_space(6.0);
                    egui::Grid::new("config-grid").num_columns(2).spacing([12.0, 10.0]).show(ui, |ui| {
                        ui.label("Memória");
                        ui.add(egui::Slider::new(&mut f.ram, 1536..=8192).step_by(256.0).suffix(" MB"));
                        ui.end_row();
                        ui.label("Núcleos");
                        ui.add(egui::Slider::new(&mut f.cores, 1..=host_cores().min(8)));
                        ui.end_row();
                        ui.label("GPU");
                        let padrao = format!("Padrão do sistema ({})", crate::plataforma::default_gpu());
                        let nome = |g: Option<&str>| match g {
                            None => padrao.clone(),
                            Some(g) => GPU_MODOS.iter().find(|(id, _)| *id == g).map_or_else(|| g.to_string(), |(_, n)| n.to_string()),
                        };
                        egui::ComboBox::from_id_salt("config-gpu").width(220.0).selected_text(nome(f.opts.gpu.as_deref())).show_ui(
                            ui,
                            |ui| {
                                ui.selectable_value(&mut f.opts.gpu, None, padrao.clone());
                                for (id, n) in GPU_MODOS {
                                    ui.selectable_value(&mut f.opts.gpu, Some(id.to_string()), *n);
                                }
                            },
                        );
                        ui.end_row();
                        ui.label("adb reverse");
                        ui.add(egui::TextEdit::singleline(&mut f.reverse).hint_text("portas, ex.: 8081, 3000").desired_width(220.0));
                        ui.end_row();
                    });
                    ui.add_space(4.0);
                    ui.checkbox(&mut f.opts.save_snapshot, "Salvar snapshot ao desligar (quick boot)");
                    ui.checkbox(&mut f.prefs.keep_alive, "Manter rodando ao fechar a janela (reabre na hora)");
                    ui.checkbox(&mut f.opts.audio, "Áudio do dispositivo (usa mais CPU)");
                    ui.checkbox(&mut f.opts.camera, "Câmeras emuladas");
                    ui.add_space(2.0);
                    ui.label(
                        RichText::new(
                            "Mudar memória, núcleos, GPU, áudio ou câmeras invalida o snapshot: a próxima abertura faz boot completo.",
                        )
                        .color(theme::MUTED)
                        .size(11.5),
                    );
                    if let Some(e) = &f.error {
                        ui.label(RichText::new(e).color(theme::DANGER));
                    }
                    ui.add_space(10.0);
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let ok = egui::Button::new(RichText::new("Salvar").color(theme::ON_ACCENT).strong()).fill(theme::ACCENT);
                        if ui.add(ok).clicked() {
                            f.prefs.reverse_ports = f.reverse.split(|c: char| !c.is_ascii_digit()).filter_map(|p| p.parse().ok()).collect();
                            f.avd.config.set("hw.ramSize", f.ram.to_string());
                            f.avd.config.set("hw.cpu.ncore", f.cores.to_string());
                            let res = f.avd.save_config().and_then(|_| f.opts.save(&f.avd)).and_then(|_| f.prefs.save(&f.avd));
                            match res {
                                Ok(()) => saved = true,
                                Err(e) => f.error = Some(e.0),
                            }
                        }
                        if ui.button("Cancelar").clicked() {
                            close = true;
                        }
                    });
                });
                if saved {
                    close = true;
                    self.avds = avd::list();
                }
            }
            Dialog::ConfirmDelete(a) => {
                let mut confirmed = false;
                egui::Modal::new(egui::Id::unique("excluir")).show(ctx, |ui| {
                    ui.set_width(360.0);
                    ui.label(RichText::new(format!("Excluir “{}”?", a.display_name())).size(16.0).strong());
                    ui.add_space(4.0);
                    ui.label("O dispositivo, os apps instalados e todos os dados dele serão apagados. Não dá para desfazer.");
                    ui.add_space(10.0);
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let del = egui::Button::new(RichText::new("Excluir").color(theme::ON_ACCENT).strong()).fill(theme::DANGER);
                        if ui.add(del).clicked() {
                            confirmed = true;
                        }
                        if ui.button("Cancelar").clicked() {
                            close = true;
                        }
                    });
                });
                if confirmed {
                    if let Err(e) = avd::delete(a) {
                        self.notice = Some((e.0, Instant::now()));
                    }
                    close = true;
                    self.avds = avd::list();
                }
            }
            Dialog::ConfirmWipe(a) => {
                egui::Modal::new(egui::Id::unique("apagar-dados")).show(ctx, |ui| {
                    ui.set_width(360.0);
                    ui.label(RichText::new(format!("Apagar os dados de “{}”?", a.display_name())).size(16.0).strong());
                    ui.add_space(4.0);
                    ui.label("O dispositivo volta ao estado de fábrica: apps instalados, contas e arquivos são removidos.");
                    ui.add_space(10.0);
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let wipe =
                            egui::Button::new(RichText::new("Apagar e iniciar").color(theme::ON_ACCENT).strong()).fill(theme::DANGER);
                        if ui.add(wipe).clicked() {
                            let mut o = LaunchOptions::load(a);
                            o.wipe_data = true;
                            action = Some(Action::Open(a.clone(), o));
                            close = true;
                        }
                        if ui.button("Cancelar").clicked() {
                            close = true;
                        }
                    });
                });
            }
        }
        if close || ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            self.dialog = Dialog::None;
        }
        action
    }
}

/// Desliga uma instância em segundo plano (o engine salva o snapshot e sai).
pub fn stop(rt: &tokio::runtime::Handle, r: Running) {
    rt.spawn(async move {
        match Channel::connect(r.grpc_port, r.grpc_token.as_deref()).await {
            Ok(ch) => {
                let _ = ch.set_vm_state(proto::run_state::SHUTDOWN).await;
            }
            Err(_) => engine::terminate(r.pid),
        }
    });
}
