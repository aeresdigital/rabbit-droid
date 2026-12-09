//! Tela inicial: lista de dispositivos, criação, configuração e remoção.

use super::icons::{Icon, action_button, icon_button, pill};
use super::theme;
use crate::avd::{self, Avd, NewAvd, PROFILES};
use crate::engine::{self, LaunchOptions, Running};
use crate::grpc::{Channel, proto};
use crate::sdk::{Sdk, SystemImage};
use crate::session::UiPrefs;
use eframe::egui::{self, Align, Color32, Layout, Rect, RichText, Sense, Stroke, StrokeKind, vec2};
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
    /// Memória e CPU de cada instância rodando, por pid.
    usage: HashMap<i32, Uso>,
    dialog: Dialog,
}

/// Última amostra de memória e CPU de uma instância.
struct Uso {
    at: Instant,
    cpu_ns: u64,
    mem: u64,
    /// Porcentagem de um núcleo desde a amostra anterior (pode passar de 100).
    cpu: Option<f32>,
}

/// Largura mínima de um cartão: a lista ganha colunas quando a janela é larga.
const CARD_MIN_W: f32 = 500.0;
/// Largura máxima: em janelas largas o conteúdo fica centralizado, sem espalhar.
const CARD_MAX_W: f32 = 680.0;
const GAP: f32 = 10.0;

/// Colunas e largura dos cartões para a largura disponível.
#[derive(Debug, PartialEq)]
struct Grade {
    colunas: usize,
    card_w: f32,
    /// Largura total do conteúdo (cartões e espaços entre eles).
    largura: f32,
}

fn grade(disponivel: f32) -> Grade {
    let colunas = (((disponivel + GAP) / (CARD_MIN_W + GAP)).floor() as usize).clamp(1, 3);
    let card_w = ((disponivel - GAP * (colunas - 1) as f32) / colunas as f32).min(CARD_MAX_W);
    Grade { colunas, card_w, largura: card_w * colunas as f32 + GAP * (colunas - 1) as f32 }
}

/// Mostra `add` numa coluna centralizada com a largura do conteúdo da grade.
fn centralizado<R>(ui: &mut egui::Ui, add: impl FnOnce(&mut egui::Ui) -> R) -> R {
    let mut r = ui.available_rect_before_wrap();
    let g = grade(r.width());
    r.min.x += ((r.width() - g.largura) / 2.0).floor();
    r.max.x = r.min.x + g.largura;
    ui.scope_builder(egui::UiBuilder::new().max_rect(r).layout(Layout::top_down(Align::Min)), add).inner
}

/// Número com uma casa decimal no padrão brasileiro ("10,2"); inteiros sem casa ("2").
fn decimal(x: f64) -> String {
    let s = format!("{x:.1}");
    s.strip_suffix(".0").unwrap_or(&s).replace('.', ",")
}

fn human_size(b: u64) -> String {
    let gb = b as f64 / (1024.0 * 1024.0 * 1024.0);
    if gb >= 1.0 { format!("{} GB", decimal(gb)) } else { format!("{:.0} MB", b as f64 / (1024.0 * 1024.0)) }
}

fn plural(n: usize, um: &str, varios: &str) -> String {
    if n == 1 { format!("1 {um}") } else { format!("{n} {varios}") }
}

/// Linha do sistema: "Android 16 · Google Play · API 36.1".
fn system_line(a: &Avd) -> String {
    let mut parts: Vec<String> = Vec::new();
    parts.extend(a.android_version());
    parts.extend(a.system_tag());
    if a.page_16k() {
        parts.push("16 KB".into());
    }
    parts.push(format!("API {}", a.api().unwrap_or("?")));
    parts.join(" · ")
}

/// Silhueta do aparelho na proporção da tela; acesa quando ele está rodando.
fn device_glyph(ui: &mut egui::Ui, width: u32, height: u32, on: bool) {
    let caixa = vec2(38.0, 60.0);
    let (rect, _) = ui.allocate_exact_size(caixa, Sense::hover());
    if !ui.is_rect_visible(rect) {
        return;
    }
    let aspect = (width.max(1) as f32 / height.max(1) as f32).clamp(0.3, 2.5);
    let size = if aspect <= caixa.x / caixa.y { vec2(caixa.y * aspect, caixa.y) } else { vec2(caixa.x, caixa.x / aspect) };
    let corpo = Rect::from_center_size(rect.center(), size);
    let raio = size.min_elem() * 0.2;
    let p = ui.painter();
    let borda = if on { theme::ACCENT } else { theme::MUTED.gamma_multiply(0.55) };
    p.rect(corpo, raio, Color32::from_rgb(0x0E, 0x1D, 0x17), Stroke::new(1.5, borda), StrokeKind::Inside);
    let tela = corpo.shrink(3.0);
    if on {
        p.rect_filled(tela, raio - 2.0, theme::ACCENT.gamma_multiply(0.28));
        // Barra de navegação de gestos.
        let y = tela.bottom() - 3.5;
        p.line_segment(
            [egui::pos2(tela.center().x - tela.width() * 0.2, y), egui::pos2(tela.center().x + tela.width() * 0.2, y)],
            Stroke::new(1.2, theme::ACCENT),
        );
    }
    // Câmera frontal.
    p.circle_filled(egui::pos2(tela.center().x, tela.top() + 3.5), 1.4, if on { theme::ACCENT } else { borda });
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
            usage: HashMap::new(),
            dialog: Dialog::None,
        };
        h.refresh();
        h
    }

    pub fn refresh(&mut self) {
        self.avds = avd::list();
        self.running = engine::running_instances();
        self.last_refresh = Instant::now();
        self.sample_usage();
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

    /// Mede memória e CPU das instâncias rodando (barato: uma chamada ao sistema por processo).
    fn sample_usage(&mut self) {
        let agora = Instant::now();
        let mut novo = HashMap::new();
        for r in &self.running {
            let Some(s) = crate::procstat::sample(r.pid) else { continue };
            let cpu = self.usage.get(&r.pid).and_then(|u| {
                let dt = agora.duration_since(u.at).as_nanos() as f64;
                (dt > 0.0 && s.cpu_ns >= u.cpu_ns).then(|| ((s.cpu_ns - u.cpu_ns) as f64 / dt * 100.0) as f32)
            });
            novo.insert(r.pid, Uso { at: agora, cpu_ns: s.cpu_ns, mem: s.footprint, cpu });
        }
        self.usage = novo;
    }

    fn new_dialog(&mut self) {
        self.dialog =
            Dialog::New(NewForm { name: String::new(), image: 0, profile: 0, ram: 2048, cores: host_cores().min(4), error: None });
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
            self.sample_usage();
        }
        ctx.request_repaint_after(Duration::from_secs(1));

        egui::Panel::top("home-top")
            .frame(egui::Frame::new().fill(theme::BG).inner_margin(egui::Margin { left: 18, right: 18, top: 16, bottom: 14 }))
            .show(ui, |ui| {
                centralizado(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 12.0;
                        if let Some(logo) = super::brand::logo(&ctx) {
                            ui.add(egui::Image::new(&logo).fit_to_exact_size(vec2(46.0, 46.0)).corner_radius(11));
                        }
                        ui.vertical(|ui| {
                            ui.spacing_mut().item_spacing.y = 5.0;
                            ui.add_space(3.0);
                            match super::brand::name(&ctx) {
                                Some(nome) => {
                                    let h = 20.0;
                                    let w = h * nome.resolution_vec2().x / nome.resolution_vec2().y;
                                    ui.add(egui::Image::new(&nome).fit_to_exact_size(vec2(w, h)));
                                }
                                None => {
                                    ui.label(RichText::new("Rabbit Droid").size(20.0).strong());
                                }
                            }
                            ui.label(RichText::new("Simulador Android leve · Rabbit Squad").color(theme::MUTED).size(12.0));
                        });
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if action_button(ui, Some(Icon::Plus), "Novo dispositivo", true).clicked() {
                                self.new_dialog();
                            }
                        });
                    })
                });
            });

        egui::Panel::bottom("home-bottom").frame(egui::Frame::new().fill(theme::PANEL).inner_margin(egui::Margin::symmetric(18, 8))).show(
            ui,
            |ui| {
                ui.horizontal(|ui| {
                    let n = self.running.len();
                    let status = match n {
                        0 => format!("Engine {} · nenhum dispositivo rodando", self.engine_version),
                        _ => format!("Engine {} · {} rodando", self.engine_version, plural(n, "dispositivo", "dispositivos")),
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

        egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(theme::BG).inner_margin(egui::Margin { left: 18, right: 18, top: 14, bottom: 4 }))
            .show(ui, |ui| {
                if self.avds.is_empty() {
                    if self.empty_state(ui) {
                        self.new_dialog();
                    }
                    return;
                }
                centralizado(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.label(RichText::new("Dispositivos").size(13.5).strong());
                        pill(ui, None, &self.avds.len().to_string(), theme::MUTED, Color32::TRANSPARENT, theme::BORDER);
                        let total: u64 = {
                            let sizes = self.sizes.lock().unwrap();
                            self.avds.iter().filter_map(|a| sizes.get(&a.name)).sum()
                        };
                        if total > 0 {
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                ui.label(RichText::new(format!("{} em disco", human_size(total))).color(theme::MUTED).size(11.5))
                                    .on_hover_text("Espaço ocupado pelos dispositivos: sistema, apps, dados e snapshots");
                            });
                        }
                    })
                });
                ui.add_space(8.0);
                egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                    let g = grade(ui.available_width());
                    let avds = self.avds.clone();
                    centralizado(ui, |ui| {
                        ui.spacing_mut().item_spacing.y = GAP;
                        for linha in avds.chunks(g.colunas) {
                            ui.with_layout(Layout::left_to_right(Align::Min), |ui| {
                                ui.spacing_mut().item_spacing.x = GAP;
                                for a in linha {
                                    ui.allocate_ui_with_layout(vec2(g.card_w, 0.0), Layout::top_down(Align::Min), |ui| {
                                        ui.set_width(g.card_w);
                                        if let Some(act) = self.card(ui, a, rt) {
                                            action = Some(act);
                                        }
                                    });
                                }
                            });
                        }
                    });
                });
            });

        if let Some(act) = self.dialogs(&ctx, sdk) {
            action = Some(act);
        }
        action
    }

    /// Tela sem dispositivos. Devolve `true` se a pessoa pediu para criar um.
    fn empty_state(&self, ui: &mut egui::Ui) -> bool {
        let mut criar = false;
        ui.add_space((ui.available_height() * 0.22).max(24.0));
        ui.vertical_centered(|ui| {
            if let Some(logo) = super::brand::logo(ui.ctx()) {
                ui.add(egui::Image::new(&logo).fit_to_exact_size(vec2(88.0, 88.0)).corner_radius(20));
                ui.add_space(10.0);
            }
            ui.label(RichText::new("Nenhum dispositivo ainda").size(17.0).strong());
            ui.add_space(2.0);
            ui.label(RichText::new("Crie um aparelho virtual para começar. Leva alguns segundos.").color(theme::MUTED));
            ui.add_space(12.0);
            criar = action_button(ui, Some(Icon::Plus), "Criar dispositivo", true).clicked();
        });
        criar
    }

    fn card(&mut self, ui: &mut egui::Ui, a: &Avd, rt: &tokio::runtime::Handle) -> Option<Action> {
        let mut action = None;
        let running = self.running_of(a).cloned();
        let ligado = running.is_some();
        let uso = running.as_ref().and_then(|r| self.usage.get(&r.pid)).map(|u| (u.mem, u.cpu));
        let disco = self.sizes.lock().unwrap().get(&a.name).copied();

        let cartao = ui.scope_builder(egui::UiBuilder::new().id_salt(("cartao", &a.name)).sense(Sense::click()), |ui| {
            let em_cima = ui.response().contains_pointer();
            let (fill, borda) = match &running {
                Some(r) if r.controllable() => (theme::CARD, theme::ACCENT.gamma_multiply(0.55)),
                Some(_) => (theme::CARD, theme::WARN.gamma_multiply(0.5)),
                None => (theme::CARD, theme::BORDER),
            };
            let fill = if em_cima { theme::CARD_HOVER } else { fill };
            egui::Frame::new()
                .fill(fill)
                .stroke(Stroke::new(1.0, borda))
                .corner_radius(12)
                .inner_margin(egui::Margin::symmetric(14, 12))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 12.0;
                        device_glyph(ui, a.width(), a.height(), ligado);
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            ui.spacing_mut().item_spacing.x = 6.0;
                            let mais = icon_button(ui, Icon::More, "Mais opções", 30.0, false);
                            egui::Popup::menu(&mais).show(|ui| {
                                if let Some(act) = self.menu(ui, a, running.as_ref()) {
                                    action = Some(act);
                                }
                            });
                            match &running {
                                Some(r) => {
                                    let abrir = ui.add_enabled_ui(r.controllable(), |ui| action_button(ui, None, "Abrir", true)).inner;
                                    if abrir.clicked() {
                                        action = Some(Action::Open(a.clone(), LaunchOptions::load(a)));
                                    }
                                    if action_button(ui, Some(Icon::Power), "Desligar", false)
                                        .on_hover_text("Desliga o Android e salva o snapshot para o quick boot")
                                        .clicked()
                                    {
                                        stop(rt, r.clone());
                                        self.notice = Some((format!("Desligando {}…", a.display_name()), Instant::now()));
                                    }
                                }
                                None => {
                                    if action_button(ui, Some(Icon::Play), "Iniciar", true).clicked() {
                                        action = Some(Action::Open(a.clone(), LaunchOptions::load(a)));
                                    }
                                }
                            }
                            ui.add_space(6.0);
                            ui.with_layout(Layout::top_down(Align::Min), |ui| {
                                ui.spacing_mut().item_spacing.y = 4.0;
                                self.card_text(ui, a, running.as_ref(), uso, disco);
                            });
                        });
                    });
                });
        });
        let resp = cartao.response;
        if resp.double_clicked() && action.is_none() && running.as_ref().is_none_or(Running::controllable) {
            action = Some(Action::Open(a.clone(), LaunchOptions::load(a)));
        }
        resp.context_menu(|ui| {
            if let Some(act) = self.menu(ui, a, running.as_ref()) {
                action = Some(act);
            }
        });
        action
    }

    /// Nome com o estado, sistema e detalhes (ou o consumo, se estiver rodando).
    fn card_text(&self, ui: &mut egui::Ui, a: &Avd, running: Option<&Running>, uso: Option<(u64, Option<f32>)>, disco: Option<u64>) {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            // Reserva espaço para o selo de estado; nomes longos terminam em "…".
            let reserva = 116.0;
            ui.scope(|ui| {
                ui.set_max_width((ui.available_width() - reserva).max(60.0));
                ui.add(egui::Label::new(RichText::new(a.display_name()).size(15.0).strong()).truncate());
            });
            match running {
                Some(r) if r.controllable() => {
                    pill(
                        ui,
                        Some(Icon::Dot),
                        "Rodando",
                        theme::ACCENT,
                        theme::ACCENT.gamma_multiply(0.14),
                        theme::ACCENT.gamma_multiply(0.45),
                    )
                    .on_hover_text(r.serial());
                }
                Some(r) => {
                    pill(ui, None, "Outra ferramenta", theme::WARN, theme::WARN.gamma_multiply(0.12), theme::WARN.gamma_multiply(0.45))
                        .on_hover_text(format!(
                            "{} foi aberto por outra ferramenta (como o Android Studio) e não aceita controle externo.",
                            r.serial()
                        ));
                }
                None if a.has_quickboot() => {
                    pill(ui, Some(Icon::Bolt), "Quick boot", theme::MUTED, Color32::TRANSPARENT, theme::BORDER)
                        .on_hover_text("Abre em poucos segundos, a partir do snapshot salvo ao desligar.");
                }
                None => {
                    pill(ui, None, "Boot completo", theme::MUTED, Color32::TRANSPARENT, theme::BORDER)
                        .on_hover_text("Sem snapshot: a próxima abertura liga o Android do zero, o que leva mais tempo.");
                }
            }
        });
        let sistema = ui.add(egui::Label::new(RichText::new(system_line(a)).color(theme::SOFT).size(12.0)).truncate());
        if a.page_16k() {
            sistema.on_hover_text("Imagem com páginas de memória de 16 KB, para testar apps nesse modo.");
        }
        let ram = decimal(a.ram_mb() as f64 / 1024.0);
        let specs = format!("{}×{} · {ram} GB de RAM · {}", a.width(), a.height(), plural(a.cores() as usize, "núcleo", "núcleos"));
        let (linha, cor) = match (running, uso) {
            (Some(r), Some((mem, cpu))) if r.controllable() => {
                let cpu = cpu.map(|c| format!(" · CPU {c:.0}%")).unwrap_or_default();
                (format!("{} · {} em uso{cpu}", r.serial(), human_size(mem)), theme::ACCENT)
            }
            // Um dispositivo que nunca ligou ocupa só alguns KB: o tamanho não diz nada.
            _ => match disco {
                Some(d) if d >= 1024 * 1024 => (format!("{specs} · {} em disco", human_size(d)), theme::MUTED),
                _ => (specs, theme::MUTED),
            },
        };
        let detalhes = ui.add(egui::Label::new(RichText::new(linha).color(cor).size(11.5)).truncate());
        if uso.is_some() {
            detalhes.on_hover_text(format!(
                "Memória e CPU do processo do engine, como no {}. 100% de CPU equivale a um núcleo inteiro.",
                crate::plataforma::MONITOR_SISTEMA
            ));
        }
    }

    /// Ações secundárias, no botão "•••" e no clique com o botão direito.
    fn menu(&mut self, ui: &mut egui::Ui, a: &Avd, running: Option<&Running>) -> Option<Action> {
        let mut action = None;
        ui.set_min_width(200.0);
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numeros_no_padrao_brasileiro() {
        assert_eq!(decimal(10.24), "10,2");
        assert_eq!(decimal(2.0), "2");
        assert_eq!(decimal(1.5), "1,5");
        assert_eq!(human_size(5_798_205_849), "5,4 GB");
        assert_eq!(human_size(300 * 1024 * 1024), "300 MB");
        assert_eq!(plural(1, "núcleo", "núcleos"), "1 núcleo");
        assert_eq!(plural(4, "núcleo", "núcleos"), "4 núcleos");
    }

    #[test]
    fn grade_centraliza_e_ganha_colunas() {
        assert_eq!(grade(564.0), Grade { colunas: 1, card_w: 564.0, largura: 564.0 });
        assert_eq!(grade(904.0), Grade { colunas: 1, card_w: 680.0, largura: 680.0 });
        let g = grade(1064.0);
        assert_eq!((g.colunas, g.card_w), (2, 527.0));
        assert_eq!(grade(1700.0).colunas, 3);
    }
}
