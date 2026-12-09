//! Interface gráfica (egui sobre wgpu/Metal).

mod autotest;
mod awake;
mod brand;
mod device;
mod home;
mod icons;
mod tools;
mod video;

use crate::avd::Avd;
use crate::engine::{self, LaunchOptions};
use crate::error::{Error, Result};
use crate::sdk::Sdk;
use eframe::egui::{self, ViewportCommand, vec2};
use std::time::{Duration, Instant};

pub mod theme {
    use eframe::egui::{self, Color32, Stroke, vec2};

    // Paleta Rabbit Squad (assets/marca/tokens.json): Floresta e Papel são as superfícies,
    // Sálvia é o acento principal. Âmbar (Relay) sinaliza atenção; rosa (Query), falha.
    /// Floresta #142820, fundo escuro da marca.
    pub const BG: Color32 = Color32::from_rgb(0x14, 0x28, 0x20);
    pub const PANEL: Color32 = Color32::from_rgb(0x19, 0x31, 0x28);
    /// Fundo de ícone do Patch #203C31.
    pub const CARD: Color32 = Color32::from_rgb(0x20, 0x3C, 0x31);
    pub const CARD_HOVER: Color32 = Color32::from_rgb(0x28, 0x4A, 0x3C);
    pub const BORDER: Color32 = Color32::from_rgb(0x34, 0x55, 0x47);
    /// Papel #F5F1E7.
    pub const TEXT: Color32 = Color32::from_rgb(0xF5, 0xF1, 0xE7);
    pub const MUTED: Color32 = Color32::from_rgb(0xA4, 0xB3, 0xA9);
    /// Entre o Papel e o texto secundário: informação importante, mas não título.
    pub const SOFT: Color32 = Color32::from_rgb(0xD6, 0xDB, 0xD1);
    /// Sálvia #A9CD9B.
    pub const ACCENT: Color32 = Color32::from_rgb(0xA9, 0xCD, 0x9B);
    /// Texto sobre o acento (Floresta).
    pub const ON_ACCENT: Color32 = Color32::from_rgb(0x14, 0x28, 0x20);
    /// Acento de Query #EAA7AD.
    pub const DANGER: Color32 = Color32::from_rgb(0xEA, 0xA7, 0xAD);
    /// Acento de Relay #F2BE72.
    pub const WARN: Color32 = Color32::from_rgb(0xF2, 0xBE, 0x72);

    pub fn apply(ctx: &egui::Context) {
        ctx.set_theme(egui::Theme::Dark);
        let mut v = egui::Visuals::dark();
        v.panel_fill = BG;
        v.window_fill = PANEL;
        v.extreme_bg_color = Color32::from_rgb(0x0E, 0x1D, 0x17);
        v.faint_bg_color = CARD;
        v.override_text_color = Some(TEXT);
        v.window_stroke = Stroke::new(1.0, BORDER);
        v.window_corner_radius = 12.into();
        v.menu_corner_radius = 10.into();
        v.selection.bg_fill = ACCENT.gamma_multiply(0.30);
        v.selection.stroke = Stroke::new(1.0, ACCENT);
        v.hyperlink_color = ACCENT;
        v.error_fg_color = DANGER;
        v.warn_fg_color = WARN;
        let w = &mut v.widgets;
        for s in [&mut w.noninteractive, &mut w.inactive, &mut w.hovered, &mut w.active, &mut w.open] {
            s.corner_radius = 8.into();
            s.fg_stroke = Stroke::new(1.0, TEXT);
        }
        w.noninteractive.bg_stroke = Stroke::new(1.0, BORDER);
        w.noninteractive.bg_fill = PANEL;
        w.inactive.bg_fill = CARD;
        w.inactive.weak_bg_fill = CARD;
        w.inactive.bg_stroke = Stroke::new(1.0, BORDER);
        w.hovered.bg_fill = CARD_HOVER;
        w.hovered.weak_bg_fill = CARD_HOVER;
        w.hovered.bg_stroke = Stroke::new(1.0, MUTED);
        w.active.bg_fill = BORDER;
        w.active.weak_bg_fill = BORDER;
        w.active.bg_stroke = Stroke::new(1.0, ACCENT);
        w.open.bg_fill = CARD_HOVER;
        w.open.weak_bg_fill = CARD_HOVER;
        ctx.set_visuals(v);
        ctx.all_styles_mut(|s| {
            s.spacing.item_spacing = vec2(8.0, 7.0);
            s.spacing.button_padding = vec2(10.0, 5.0);
            s.spacing.interact_size.y = 26.0;
        });
    }
}

const HOME_SIZE: egui::Vec2 = vec2(600.0, 640.0);

enum Screen {
    Home,
    Device(Box<device::DeviceView>),
    /// Esperando uma instância terminar de desligar para iniciá-la de novo (reinício).
    Restarting {
        avd: Avd,
        opts: LaunchOptions,
        pid: i32,
        since: Instant,
    },
    Fatal(String),
}

/// Texto de um atalho no padrão do sistema: "⌘⇧H" no macOS, "Ctrl+Shift+H" no Linux e no Windows.
pub fn kbd(s: &str) -> String {
    if cfg!(target_os = "macos") {
        return s.to_string();
    }
    s.replace('⌘', "Ctrl+").replace('⇧', "Shift+").replace('⌥', "Alt+").replace('⌫', "Backspace")
}

pub struct App {
    rt: tokio::runtime::Runtime,
    sdk: Option<Sdk>,
    screen: Screen,
    home: home::Home,
    exit_handled: bool,
    script: Option<autotest::Script>,
    /// Ativo enquanto há um dispositivo na janela (veja `awake`).
    awake: Option<awake::Awake>,
    /// Ativo durante um roteiro de autoteste, que depende de temporizadores pontuais.
    _script_awake: Option<awake::Awake>,
}

/// Tamanho inicial da janela para mostrar o dispositivo em "tamanho natural" (dp → pontos),
/// limitado para caber em telas de notebook.
fn device_window_size(avd: &Avd) -> egui::Vec2 {
    let d = avd.density().max(120) as f32;
    let mut w = avd.width() as f32 * 160.0 / d;
    let mut h = avd.height() as f32 * 160.0 / d;
    let max_h = 800.0;
    if h > max_h {
        w *= max_h / h;
        h = max_h;
    }
    let max_w = 1100.0;
    if w > max_w {
        h *= max_w / w;
        w = max_w;
    }
    vec2(w + 2.0 * device::SCREEN_MARGIN + device::TOOLBAR_W, h + 2.0 * device::SCREEN_MARGIN)
}

pub fn run(initial: Option<(Avd, LaunchOptions)>) -> Result<()> {
    let size = match &initial {
        Some((avd, _)) => device_window_size(avd),
        None => HOME_SIZE,
    };
    let title = match &initial {
        Some((avd, _)) => avd.display_name(),
        None => "Rabbit Droid".to_string(),
    };
    let mut options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title(title)
            // No Linux liga a janela ao atalho rabbit-droid.desktop (ícone certo na barra do GNOME/KDE).
            .with_app_id("rabbit-droid")
            .with_inner_size(size)
            .with_min_inner_size(vec2(260.0, 300.0))
            .with_drag_and_drop(true),
        ..Default::default()
    };
    if let Some(icon) = brand::app_icon() {
        options.viewport = options.viewport.with_icon(icon);
    }
    // Ajuste fino de apresentação (diagnóstico): RDROID_PRESENT=vsync | novsync | mailbox.
    if let Ok(mode) = std::env::var("RDROID_PRESENT") {
        use eframe::wgpu::PresentMode;
        let s = &mut options.wgpu_options.surface;
        match mode.as_str() {
            "novsync" => s.present_mode = PresentMode::AutoNoVsync,
            "mailbox" => s.present_mode = PresentMode::Mailbox,
            "vsync2" => s.desired_maximum_frame_latency = Some(2),
            _ => {}
        }
    }
    eframe::run_native(
        "Rabbit Droid",
        options,
        Box::new(move |cc| {
            theme::apply(&cc.egui_ctx);
            brand::install_fonts(&cc.egui_ctx);
            Ok(Box::new(App::new(&cc.egui_ctx, initial)))
        }),
    )
    .map_err(|e| Error(format!("falha ao abrir a janela: {e}")))?;
    if autotest::falhou() {
        return Err(Error("o roteiro de autoteste encontrou falhas (veja as linhas FALHA acima)".into()));
    }
    Ok(())
}

impl App {
    fn new(ctx: &egui::Context, initial: Option<(Avd, LaunchOptions)>) -> Self {
        let rt = crate::cli::rt();
        let (sdk, fatal) = match Sdk::locate() {
            Ok(s) => (Some(s), None),
            Err(e) => (None, Some(e.0)),
        };
        let mut app = App {
            rt,
            home: home::Home::new(sdk.as_ref()),
            sdk,
            screen: Screen::Home,
            exit_handled: false,
            script: autotest::Script::from_env(),
            awake: None,
            _script_awake: None,
        };
        if app.script.is_some() {
            app._script_awake = Some(awake::Awake::begin("Roteiro de autoteste"));
        }
        match (fatal, initial) {
            (Some(msg), _) => app.screen = Screen::Fatal(msg),
            (None, Some((avd, opts))) => app.open_device(ctx, avd, opts, false),
            (None, None) => {}
        }
        app
    }

    fn open_device(&mut self, ctx: &egui::Context, avd: Avd, opts: LaunchOptions, resize: bool) {
        let Some(sdk) = self.sdk.clone() else { return };
        ctx.send_viewport_cmd(ViewportCommand::Title(avd.display_name()));
        if resize {
            ctx.send_viewport_cmd(ViewportCommand::InnerSize(device_window_size(&avd)));
        }
        let view = device::DeviceView::new(self.rt.handle(), ctx.clone(), sdk, avd, opts);
        self.screen = Screen::Device(Box::new(view));
        self.awake.get_or_insert_with(|| awake::Awake::begin("Dispositivo Android em execução"));
    }

    fn go_home(&mut self, ctx: &egui::Context, message: Option<String>) {
        ctx.send_viewport_cmd(ViewportCommand::Title("Rabbit Droid".into()));
        ctx.send_viewport_cmd(ViewportCommand::InnerSize(HOME_SIZE));
        self.home.refresh();
        self.awake = None;
        if let Some(m) = message {
            self.home.notice = Some((m, Instant::now()));
        }
        self.screen = Screen::Home;
    }

    /// Ao fechar a janela: desliga o dispositivo em exibição (salvando o snapshot), a menos que
    /// ele esteja marcado para continuar em segundo plano. O engine conclui o desligamento
    /// sozinho, então a janela fecha na hora.
    fn handle_exit(&mut self) {
        if self.exit_handled {
            return;
        }
        self.exit_handled = true;
        if let Screen::Device(dv) = &self.screen
            && !dv.keep_alive()
        {
            let ch = dv.session.shared.channel.lock().unwrap().clone();
            if let Some(ch) = ch {
                let _ = self.rt.block_on(async {
                    tokio::time::timeout(Duration::from_millis(1500), ch.set_vm_state(crate::grpc::proto::run_state::SHUTDOWN)).await
                });
            } else if let Some(pid) = dv.session.shared.pid() {
                engine::terminate(pid);
            }
        }
    }
    fn ui_inner(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        if ctx.input(|i| i.viewport().close_requested()) {
            self.handle_exit();
        }

        enum Next {
            Stay,
            Home(Option<String>),
            Open(Avd, LaunchOptions),
            Restart(Avd, LaunchOptions, i32),
        }
        let mut next = Next::Stay;

        match &mut self.screen {
            Screen::Fatal(msg) => {
                egui::CentralPanel::default().show(ui, |ui| {
                    ui.add_space(40.0);
                    ui.vertical_centered(|ui| {
                        ui.heading("Não foi possível iniciar");
                        ui.add_space(8.0);
                        ui.label(msg.as_str());
                    });
                });
            }
            Screen::Home => {
                if let Some(sdk) = &self.sdk
                    && let Some(action) = self.home.ui(ui, sdk, self.rt.handle())
                {
                    match action {
                        home::Action::Open(avd, opts) => next = Next::Open(avd, opts),
                    }
                }
            }
            Screen::Device(dv) => match dv.ui(ui, frame) {
                Some(device::Action::Home) => next = Next::Home(None),
                Some(device::Action::Closed(msg)) => next = Next::Home(msg),
                Some(device::Action::Restart(opts)) => match dv.session.shared.pid() {
                    Some(pid) => next = Next::Restart(dv.session.avd.clone(), opts, pid),
                    None => next = Next::Open(dv.session.avd.clone(), opts),
                },
                None => {}
            },
            Screen::Restarting { avd, opts, pid, since } => {
                egui::CentralPanel::default().show(ui, |ui| {
                    ui.add_space(ui.available_height() * 0.4);
                    ui.vertical_centered(|ui| {
                        ui.spinner();
                        ui.add_space(6.0);
                        ui.label("Reiniciando o dispositivo…");
                    });
                });
                if !engine::pid_alive(*pid) {
                    next = Next::Open(avd.clone(), opts.clone());
                } else if since.elapsed() > Duration::from_secs(45) {
                    engine::force_kill(*pid);
                }
                ctx.request_repaint_after(Duration::from_millis(50));
            }
        }

        match next {
            Next::Stay => {}
            Next::Home(msg) => {
                if let (Screen::Device(dv), Some(rs)) = (&mut self.screen, frame.wgpu_render_state()) {
                    dv.free(rs);
                }
                self.go_home(&ctx, msg);
            }
            Next::Open(avd, opts) => {
                let resize = !matches!(self.screen, Screen::Restarting { .. });
                self.open_device(&ctx, avd, opts, resize);
            }
            Next::Restart(avd, opts, pid) => {
                if let (Screen::Device(dv), Some(rs)) = (&mut self.screen, frame.wgpu_render_state()) {
                    dv.free(rs);
                }
                self.screen = Screen::Restarting { avd, opts, pid, since: Instant::now() };
            }
        }
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        let t_ui = Instant::now();
        self.ui_inner(ui, frame);
        if let Some(s) = &self.script {
            let ms = t_ui.elapsed().as_millis();
            if ms > 40 {
                s.slow_frame(ms, if matches!(self.screen, Screen::Device(_)) { "tela do dispositivo" } else { "outra tela" });
            }
        }
    }

    fn on_exit(&mut self) {
        self.handle_exit();
    }

    fn raw_input_hook(&mut self, ctx: &egui::Context, raw: &mut egui::RawInput) {
        let Some(script) = self.script.as_mut() else { return };
        let probe = match &self.screen {
            Screen::Device(dv) => autotest::Probe {
                stats: {
                    let sh = &dv.session.shared;
                    let lat = sh.latency.lock().unwrap();
                    match lat.summary() {
                        Some((p50, p95, max)) => format!(
                            "vídeo: {} quadros exibidos, {} pulados · latência p50 {p50:.1} ms, p95 {p95:.1} ms, máx {max:.1} ms",
                            lat.shown, lat.skipped
                        ),
                        None => "vídeo: sem quadros".into(),
                    }
                },
                screen: dv.screen_rect(),
                ready: dv.session.shared.phase() == crate::session::Phase::Ready,
                frames: dv.session.shared.frames.load(std::sync::atomic::Ordering::Relaxed),
                video: {
                    let fr = dv.session.shared.frame.lock().unwrap();
                    let bytes = fr.inline.as_deref().or(fr.shm.as_deref().map(|s| s.bytes()));
                    bytes.map(|b| !crate::session::zerado(b))
                },
                phase: format!("{:?}", dv.session.shared.phase()),
            },
            _ => autotest::Probe { screen: None, ready: false, frames: 0, video: None, phase: "Home".into(), stats: String::new() },
        };
        script.drive(ctx, raw, &probe);
        if std::mem::take(&mut script.reset_stats)
            && let Screen::Device(dv) = &self.screen
        {
            dv.session.shared.latency.lock().unwrap().reset();
        }
    }

    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        theme::BG.to_normalized_gamma_f32()
    }
}

#[cfg(test)]
mod tests {
    use super::kbd;

    #[test]
    fn atalhos_no_padrao_do_sistema() {
        if cfg!(target_os = "macos") {
            assert_eq!(kbd("Início (⌘⇧H)"), "Início (⌘⇧H)");
        } else {
            assert_eq!(kbd("Início (⌘⇧H)"), "Início (Ctrl+Shift+H)");
            assert_eq!(kbd("Voltar (⌘⌫ ou botão direito)"), "Voltar (Ctrl+Backspace ou botão direito)");
            assert_eq!(kbd("Aumentar volume (⌘↑)"), "Aumentar volume (Ctrl+↑)");
        }
    }
}
