//! Janela do dispositivo: tela ao vivo, entrada (toque, teclado, gestos) e barra de botões.

use super::icons::{Icon, icon_button};
use super::kbd;
use super::theme;
use super::tools::{self, Tools};
use super::video::Video;
use crate::avd::Avd;
use crate::engine::{self, LaunchOptions};
use crate::sdk::Sdk;
use crate::session::{Cmd, Phase, Session, UiPrefs};
use eframe::egui::{
    self, Align, Align2, Color32, Event, FontId, Key, Layout, MouseWheelUnit, PointerButton, Pos2, Rect, RichText, Sense, Stroke,
    StrokeKind, Vec2, ViewportCommand, pos2, vec2,
};
use eframe::egui_wgpu::RenderState;
use std::time::{Duration, Instant};

pub const TOOLBAR_W: f32 = 46.0;
pub const SCREEN_MARGIN: f32 = 10.0;
const TOOLS_W: f32 = 310.0;
const LOGCAT_H: f32 = 240.0;
const BTN: f32 = 34.0;

pub enum Action {
    /// Voltar para a lista (o dispositivo continua rodando).
    Home,
    /// O dispositivo desligou; volta para a lista com um aviso opcional.
    Closed(Option<String>),
    /// Desligar e iniciar de novo com estas opções.
    Restart(LaunchOptions),
}

#[derive(PartialEq)]
enum GestureKind {
    Scroll,
    Pinch,
}

/// Gesto sintetizado a partir do trackpad (rolagem com dois dedos, pinça).
struct Gesture {
    kind: GestureKind,
    /// Posição do dedo virtual, em pontos da janela.
    pos: Pos2,
    center: Pos2,
    spread: f32,
    last: Instant,
}

pub struct DeviceView {
    pub session: Session,
    video: Video,
    opts: LaunchOptions,
    prefs: UiPrefs,
    /// Resolução nativa (sem rotação) da tela do dispositivo.
    native: (u32, u32),
    density: u32,
    screen_rect: Rect,
    touching: bool,
    pinch: bool,
    last_touch: Pos2,
    gesture: Option<Gesture>,
    held_key: Option<&'static str>,
    shift: bool,
    ctrl: bool,
    show_tools: bool,
    show_logcat: bool,
    tools: Tools,
    last_rotation: i32,
    fitted: bool,
    confirm_wipe: bool,
    shutting_down: bool,
}

impl DeviceView {
    pub fn new(rt: &tokio::runtime::Handle, ctx: egui::Context, sdk: Sdk, avd: Avd, opts: LaunchOptions) -> Self {
        let native = (avd.width(), avd.height());
        let density = avd.density();
        let prefs = UiPrefs::load(&avd);
        let session = Session::start(rt, ctx, sdk, avd, opts.clone());
        DeviceView {
            session,
            video: Video::default(),
            opts,
            prefs,
            native,
            density,
            screen_rect: Rect::NOTHING,
            touching: false,
            pinch: false,
            last_touch: Pos2::ZERO,
            gesture: None,
            held_key: None,
            shift: false,
            ctrl: false,
            show_tools: false,
            show_logcat: false,
            tools: Tools::default(),
            last_rotation: 0,
            fitted: false,
            confirm_wipe: false,
            shutting_down: false,
        }
    }

    /// Onde a tela do aparelho está desenhada (pontos lógicos da janela).
    pub fn screen_rect(&self) -> Option<Rect> {
        self.screen_rect.is_positive().then_some(self.screen_rect)
    }

    pub fn keep_alive(&self) -> bool {
        self.prefs.keep_alive
    }

    pub fn free(&mut self, rs: &RenderState) {
        self.video.free(rs);
    }

    pub fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) -> Option<Action> {
        let ctx = ui.ctx().clone();
        let shared = self.session.shared.clone();
        let phase = shared.phase();
        if phase == Phase::Stopped {
            let msg = if self.shutting_down { None } else { Some(format!("{} foi desligado", self.session.avd.display_name())) };
            return Some(Action::Closed(msg));
        }

        // Área de transferência: dispositivo → Mac.
        if let Some(text) = shared.clip_in.lock().unwrap().take() {
            ctx.copy_text(text);
        }
        if let Some((w, h, data)) = shared.clip_image.lock().unwrap().take() {
            ctx.copy_image(egui::ColorImage::from_rgba_unmultiplied([w as usize, h as usize], &data));
        }

        if let Some(rs) = frame.wgpu_render_state() {
            self.video.update(rs, &shared);
        }

        let mut action = None;

        if self.show_logcat {
            egui::Panel::bottom("logcat")
                .resizable(true)
                .default_size(LOGCAT_H)
                .min_size(110.0)
                .frame(egui::Frame::new().fill(theme::PANEL).inner_margin(egui::Margin::symmetric(10, 8)))
                .show(ui, |ui| tools::logcat(ui, &mut self.tools, &self.session));
        }
        if self.show_tools {
            egui::Panel::right("ferramentas")
                .exact_size(TOOLS_W)
                .resizable(false)
                .frame(egui::Frame::new().fill(theme::PANEL).inner_margin(egui::Margin::symmetric(12, 10)))
                .show(ui, |ui| tools::drawer(ui, &mut self.tools, &self.session));
        }
        egui::Panel::right("barra")
            .exact_size(TOOLBAR_W)
            .resizable(false)
            .show_separator_line(false)
            .frame(egui::Frame::new().fill(theme::PANEL).inner_margin(egui::Margin::symmetric(6, 8)))
            .show(ui, |ui| self.toolbar(ui, &mut action));

        egui::CentralPanel::default().frame(egui::Frame::new().fill(theme::BG)).show(ui, |ui| self.screen(ui, &phase, &mut action));

        let modal_open = self.wipe_dialog(&ctx, &mut action);
        if !modal_open && matches!(phase, Phase::Ready | Phase::Booting) {
            self.keyboard(&ctx, &mut action);
        }
        self.drops(&ctx);
        self.overlays(&ctx);
        self.fit_window(&ctx);
        action
    }

    // ---- Tela ------------------------------------------------------------------------------

    fn screen(&mut self, ui: &mut egui::Ui, phase: &Phase, action: &mut Option<Action>) {
        let ctx = ui.ctx().clone();
        let ppp = ctx.pixels_per_point();
        let avail = ui.available_rect_before_wrap().shrink(SCREEN_MARGIN);
        if avail.width() < 20.0 || avail.height() < 20.0 {
            return;
        }
        // O engine entrega os quadros já redimensionados para caber nesta área (em pixels físicos).
        self.session.set_view_size((avail.width() * ppp).floor() as u32, (avail.height() * ppp).floor() as u32);

        let (fw, fh) = match self.video.size() {
            Some((w, h)) => (w as f32, h as f32),
            None => (self.native.0 as f32, self.native.1 as f32),
        };
        let scale = (avail.width() / fw).min(avail.height() / fh);
        let size = vec2(fw * scale, fh * scale);
        let min = avail.center() - size / 2.0;
        // Alinha à grade de pixels físicos para a imagem ficar nítida (1:1).
        let snap = |v: f32| (v * ppp).round() / ppp;
        let rect = Rect::from_min_size(pos2(snap(min.x), snap(min.y)), vec2(snap(size.x), snap(size.y)));
        self.screen_rect = rect;

        let painter = ui.painter().clone();
        let radius = (rect.width().min(rect.height()) * 0.045).clamp(6.0, 22.0);
        match self.video.texture() {
            Some(tex) => {
                let uv = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
                painter.add(egui::epaint::RectShape::filled(rect, radius, Color32::WHITE).with_texture(tex, uv));
            }
            None => {
                painter.rect_filled(rect, radius, Color32::BLACK);
            }
        }
        painter.rect_stroke(rect, radius, Stroke::new(1.0, theme::BORDER), StrokeKind::Outside);

        let resp = ui.interact(rect, ui.scope_id().with("tela"), Sense::click_and_drag());

        match phase {
            Phase::Starting | Phase::Booting => {
                let has_frame = self.video.texture().is_some();
                // Depois que a tela aparece, o aviso fica discreto para não cobrir o boot.
                let alpha = if has_frame { 110 } else { 255 };
                painter.rect_filled(rect, radius, Color32::from_black_alpha(alpha));
                let c = rect.center();
                egui::Spinner::new()
                    .size(26.0)
                    .color(theme::ACCENT)
                    .paint_at(ui, Rect::from_center_size(c - vec2(0.0, 22.0), vec2(26.0, 26.0)));
                let step = self.session.shared.step.lock().unwrap().clone();
                painter.text(c + vec2(0.0, 10.0), Align2::CENTER_CENTER, step, FontId::proportional(14.0), theme::TEXT);
                let secs = self.session.shared.started.elapsed().as_secs_f32();
                painter.text(c + vec2(0.0, 30.0), Align2::CENTER_CENTER, format!("{secs:.1} s"), FontId::proportional(11.5), theme::MUTED);
                ctx.request_repaint_after(Duration::from_millis(50));
            }
            Phase::Failed(msg) => {
                painter.rect_filled(rect, radius, Color32::from_black_alpha(235));
                let inner = rect.shrink(18.0);
                let mut child = ui.new_child(egui::UiBuilder::new().max_rect(inner).layout(Layout::top_down(Align::Center)));
                child.add_space(inner.height() * 0.12);
                child.label(RichText::new("Não foi possível iniciar").size(16.0).strong());
                child.add_space(6.0);
                egui::ScrollArea::vertical().max_height(inner.height() * 0.5).show(&mut child, |ui| {
                    ui.label(RichText::new(msg).color(theme::MUTED).size(11.5));
                });
                child.add_space(10.0);
                if child.button("Tentar de novo").clicked() {
                    self.kill_leftover();
                    *action = Some(Action::Restart(self.opts.clone()));
                }
                if child.button("Tentar com boot a frio").clicked() {
                    self.kill_leftover();
                    let mut o = self.opts.clone();
                    o.cold_boot = true;
                    *action = Some(Action::Restart(o));
                }
                if child.button("Voltar para a lista").clicked() {
                    *action = Some(Action::Home);
                }
                return;
            }
            _ => {}
        }

        self.pointer(&ctx, &resp);

        // Indicador dos dois dedos durante a pinça com Option.
        if self.touching && self.pinch {
            let other = rect.center() + (rect.center() - self.last_touch);
            for p in [self.last_touch, other] {
                painter.circle_filled(p, 11.0, Color32::from_white_alpha(70));
                painter.circle_stroke(p, 11.0, Stroke::new(1.5, Color32::from_white_alpha(160)));
            }
        }
    }

    fn kill_leftover(&self) {
        if let Some(pid) = self.session.shared.pid()
            && engine::pid_alive(pid)
        {
            engine::terminate(pid);
        }
    }

    /// Converte uma posição da janela em coordenadas do painel do dispositivo (sem rotação).
    fn to_device(&self, pos: Pos2) -> (i32, i32) {
        let r = self.screen_rect;
        let nx = ((pos.x - r.min.x) / r.width()).clamp(0.0, 1.0);
        let ny = ((pos.y - r.min.y) / r.height()).clamp(0.0, 1.0);
        let (w, h) = (self.native.0 as f32 - 1.0, self.native.1 as f32 - 1.0);
        let (x, y) = match self.video.rotation.rem_euclid(4) {
            0 => (nx * w, ny * h),
            1 => ((1.0 - ny) * w, nx * h),
            2 => ((1.0 - nx) * w, (1.0 - ny) * h),
            _ => (ny * w, (1.0 - nx) * h),
        };
        (x.round() as i32, y.round() as i32)
    }

    fn send_touch(&mut self, pos: Pos2, down: bool) {
        self.last_touch = pos;
        let (x, y) = self.to_device(pos);
        if self.pinch {
            let c = self.screen_rect.center();
            let (x2, y2) = self.to_device(c + (c - pos));
            self.session.touch(&[(0, x, y, down), (1, x2, y2, down)]);
        } else {
            self.session.touch(&[(0, x, y, down)]);
        }
    }

    fn pointer(&mut self, ctx: &egui::Context, resp: &egui::Response) {
        let over = resp.contains_pointer();
        let events = ctx.input(|i| i.events.clone());
        let hover = ctx.input(|i| i.pointer.hover_pos());
        for ev in &events {
            match ev {
                Event::PointerButton { pos, button: PointerButton::Primary, pressed: true, modifiers } if over && !self.touching => {
                    self.end_gesture();
                    // Clicar na tela devolve o teclado ao dispositivo.
                    if let Some(id) = ctx.memory(|m| m.focused()) {
                        ctx.memory_mut(|m| m.surrender_focus(id));
                    }
                    self.touching = true;
                    self.pinch = modifiers.alt;
                    self.send_touch(*pos, true);
                }
                Event::PointerMoved(pos) if self.touching => self.send_touch(*pos, true),
                Event::PointerButton { pos, button: PointerButton::Primary, pressed: false, .. } if self.touching => {
                    self.send_touch(*pos, false);
                    self.touching = false;
                    self.pinch = false;
                }
                Event::PointerGone if self.touching => {
                    let p = self.last_touch;
                    self.send_touch(p, false);
                    self.touching = false;
                    self.pinch = false;
                }
                // Botão direito = Voltar, como um mouse ligado num Android.
                Event::PointerButton { button: PointerButton::Secondary, pressed: true, .. } if over => {
                    self.session.key("GoBack");
                }
                Event::MouseWheel { unit, delta, .. } if over && !self.touching => {
                    if let Some(at) = hover {
                        self.scroll(*unit, *delta, at);
                    }
                }
                Event::Zoom(factor) if over && !self.touching => {
                    if let Some(at) = hover {
                        self.zoom(*factor, at);
                    }
                }
                _ => {}
            }
        }
        // Encerra o gesto sintetizado quando o trackpad para de mandar eventos.
        if let Some(g) = &self.gesture {
            if g.last.elapsed() > Duration::from_millis(110) {
                self.end_gesture();
            } else {
                ctx.request_repaint_after(Duration::from_millis(30));
            }
        }
    }

    /// Pontos da janela por pixel do dispositivo, na orientação atual.
    fn pt_per_px(&self) -> f32 {
        let w = if self.video.rotation % 2 == 0 { self.native.0 } else { self.native.1 };
        self.screen_rect.width() / w.max(1) as f32
    }

    /// Rolagem do trackpad vira um arrasto de dedo: funciona em qualquer app e acompanha o
    /// movimento pixel a pixel, com a inércia do próprio macOS.
    fn scroll(&mut self, unit: MouseWheelUnit, delta: Vec2, at: Pos2) {
        let delta = match unit {
            MouseWheelUnit::Point => delta,
            MouseWheelUnit::Line => delta * 48.0,
            MouseWheelUnit::Page => delta * 400.0,
        };
        if delta == Vec2::ZERO {
            return;
        }
        if self.gesture.as_ref().is_some_and(|g| g.kind != GestureKind::Scroll) {
            self.end_gesture();
        }
        let bounds = self.screen_rect.shrink(4.0);
        // Dedo virtual chegou à borda: solta e recomeça de onde o cursor está.
        if self.gesture.as_ref().is_some_and(|g| !bounds.contains(g.pos + delta)) {
            self.end_gesture();
        }
        if self.gesture.is_none() {
            let (x, y) = self.to_device(at);
            self.session.touch(&[(0, x, y, true)]);
            // Passa do "touch slop" de uma vez para o Android tratar como arrasto, nunca toque.
            let slop = (10.0 * self.density as f32 / 160.0 + 2.0) * self.pt_per_px();
            let dir = if delta.y.abs() >= delta.x.abs() { vec2(0.0, delta.y.signum()) } else { vec2(delta.x.signum(), 0.0) };
            let pos = at + dir * slop;
            let (x, y) = self.to_device(pos);
            self.session.touch(&[(0, x, y, true)]);
            self.gesture = Some(Gesture { kind: GestureKind::Scroll, pos, center: at, spread: 0.0, last: Instant::now() });
        }
        if let Some(g) = &mut self.gesture {
            g.pos += delta;
            g.last = Instant::now();
            let pos = g.pos;
            let (x, y) = self.to_device(pos);
            self.session.touch(&[(0, x, y, true)]);
        }
    }

    /// Pinça no trackpad vira dois dedos abrindo/fechando em torno do cursor.
    fn zoom(&mut self, factor: f32, at: Pos2) {
        if self.gesture.as_ref().is_some_and(|g| g.kind != GestureKind::Pinch) {
            self.end_gesture();
        }
        if self.gesture.is_none() {
            let spread = self.screen_rect.width() * 0.16;
            self.gesture = Some(Gesture { kind: GestureKind::Pinch, pos: at, center: at, spread, last: Instant::now() });
        }
        let max = self.screen_rect.width() * 0.48;
        if let Some(g) = &mut self.gesture {
            g.spread = (g.spread * factor).clamp(8.0, max);
            g.last = Instant::now();
            let (c, s) = (g.center, g.spread);
            let (x1, y1) = self.to_device(c - vec2(s, 0.0));
            let (x2, y2) = self.to_device(c + vec2(s, 0.0));
            self.session.touch(&[(0, x1, y1, true), (1, x2, y2, true)]);
        }
    }

    fn end_gesture(&mut self) {
        if let Some(g) = self.gesture.take() {
            match g.kind {
                GestureKind::Scroll => {
                    let (x, y) = self.to_device(g.pos);
                    self.session.touch(&[(0, x, y, false)]);
                }
                GestureKind::Pinch => {
                    let (x1, y1) = self.to_device(g.center - vec2(g.spread, 0.0));
                    let (x2, y2) = self.to_device(g.center + vec2(g.spread, 0.0));
                    self.session.touch(&[(0, x1, y1, false), (1, x2, y2, false)]);
                }
            }
        }
    }

    // ---- Teclado ---------------------------------------------------------------------------

    fn keyboard(&mut self, ctx: &egui::Context, action: &mut Option<Action>) {
        if ctx.text_edit_focused() {
            return;
        }
        // Foco em botões faria Espaço/Enter acioná-los; o teclado aqui é do dispositivo.
        if let Some(id) = ctx.memory(|m| m.focused()) {
            ctx.memory_mut(|m| m.surrender_focus(id));
        }
        let events = ctx.input(|i| i.events.clone());
        for ev in events {
            match ev {
                Event::Text(t) => {
                    if t.is_ascii() {
                        self.session.text(&t);
                    } else {
                        // Acentos e emoji não existem no teclado físico emulado: vão por colagem.
                        self.session.send(Cmd::Paste(t));
                    }
                }
                Event::Paste(t) => {
                    if !t.is_empty() {
                        self.session.send(Cmd::Paste(t));
                    }
                }
                Event::Copy => self.session.ctrl_combo(46),
                Event::Cut => self.session.ctrl_combo(45),
                Event::ModifiersChanged(m) => {
                    if m.shift != self.shift {
                        self.shift = m.shift;
                        self.session.key_updown("Shift", m.shift);
                    }
                    // No macOS o Ctrl vai para o Android; no Linux e no Windows ele é a tecla dos atalhos.
                    if cfg!(target_os = "macos") && m.ctrl != self.ctrl {
                        self.ctrl = m.ctrl;
                        self.session.key_updown("Control", m.ctrl);
                    }
                }
                Event::Key { key, pressed, repeat, modifiers, .. } => {
                    let atalho = if cfg!(target_os = "macos") {
                        modifiers.mac_cmd || modifiers.command && !modifiers.ctrl
                    } else {
                        // Ctrl+Alt é o AltGr do Windows (caracteres de teclados internacionais), não atalho.
                        (modifiers.ctrl || modifiers.command) && !modifiers.alt
                    };
                    if atalho {
                        if pressed && !repeat && !self.shortcut(ctx, key, modifiers.shift, action) && !cfg!(target_os = "macos") {
                            // Ctrl + letra sem atalho no Rabbit Droid vai para o Android (Ctrl+F para buscar, por exemplo).
                            if let Some(code) = evdev_letter(key) {
                                self.session.ctrl_combo(code);
                            }
                        }
                        continue;
                    }
                    if let Some(name) = special_key(key) {
                        self.session.key_updown(name, pressed);
                    }
                }
                _ => {}
            }
        }
    }

    /// Executa o atalho de teclado. Devolve `false` se a tecla não tem atalho.
    fn shortcut(&mut self, ctx: &egui::Context, key: Key, shift: bool, action: &mut Option<Action>) -> bool {
        match key {
            Key::ArrowLeft => self.session.send(Cmd::Rotate(1)),
            Key::ArrowRight => self.session.send(Cmd::Rotate(-1)),
            Key::ArrowUp => self.session.key("AudioVolumeUp"),
            Key::ArrowDown => self.session.key("AudioVolumeDown"),
            Key::S => self.session.send(Cmd::Screenshot),
            Key::Backspace | Key::B => self.session.key("GoBack"),
            Key::H if shift => self.session.key("GoHome"),
            Key::O => self.session.key("AppSwitch"),
            Key::P => self.session.key("Power"),
            Key::M => self.session.evdev_press(139),
            Key::R => self.session.text("rr"),
            Key::A => self.session.ctrl_combo(30),
            Key::Z => self.session.ctrl_combo(44),
            Key::I => self.pick_apk(),
            Key::L => self.toggle_logcat(ctx),
            Key::T => self.toggle_tools(ctx),
            Key::D => *action = Some(Action::Home),
            _ => return false,
        }
        true
    }

    // ---- Barra de botões -------------------------------------------------------------------

    fn hold_button(&mut self, ui: &mut egui::Ui, icon: Icon, tip: &str, key: &'static str) {
        let resp = icon_button(ui, icon, tip, BTN, false);
        let down = resp.is_pointer_button_down_on();
        if down && self.held_key != Some(key) {
            if let Some(k) = self.held_key.take() {
                self.session.key_updown(k, false);
            }
            self.session.key_updown(key, true);
            self.held_key = Some(key);
        } else if !down && self.held_key == Some(key) {
            self.session.key_updown(key, false);
            self.held_key = None;
        }
    }

    fn toolbar(&mut self, ui: &mut egui::Ui, action: &mut Option<Action>) {
        let ctx = ui.ctx().clone();
        ui.spacing_mut().item_spacing = vec2(0.0, 3.0);
        let sep = |ui: &mut egui::Ui| {
            ui.add_space(3.0);
            let (r, _) = ui.allocate_exact_size(vec2(BTN, 1.0), Sense::hover());
            ui.painter().hline(r.x_range().shrink(6.0), r.center().y, Stroke::new(1.0, theme::BORDER));
            ui.add_space(3.0);
        };
        ui.vertical_centered(|ui| {
            self.hold_button(ui, Icon::Power, &kbd("Energia (⌘P) — segure para o menu de energia"), "Power");
            self.hold_button(ui, Icon::VolUp, &kbd("Aumentar volume (⌘↑)"), "AudioVolumeUp");
            self.hold_button(ui, Icon::VolDown, &kbd("Diminuir volume (⌘↓)"), "AudioVolumeDown");
            sep(ui);
            if icon_button(ui, Icon::RotateLeft, &kbd("Girar para a esquerda (⌘←)"), BTN, false).clicked() {
                self.session.send(Cmd::Rotate(1));
            }
            if icon_button(ui, Icon::RotateRight, &kbd("Girar para a direita (⌘→)"), BTN, false).clicked() {
                self.session.send(Cmd::Rotate(-1));
            }
            sep(ui);
            if icon_button(ui, Icon::Back, &kbd("Voltar (⌘⌫ ou botão direito)"), BTN, false).clicked() {
                self.session.key("GoBack");
            }
            if icon_button(ui, Icon::Home, &kbd("Início (⌘⇧H)"), BTN, false).clicked() {
                self.session.key("GoHome");
            }
            if icon_button(ui, Icon::Overview, &kbd("Apps recentes (⌘O)"), BTN, false).clicked() {
                self.session.key("AppSwitch");
            }
            sep(ui);
            if icon_button(
                ui,
                Icon::Camera,
                &kbd(&format!("Capturar tela (⌘S) — salva na {} e copia", crate::plataforma::NOME_MESA)),
                BTN,
                false,
            )
            .clicked()
            {
                self.session.send(Cmd::Screenshot);
            }
            if icon_button(ui, Icon::Install, &kbd("Instalar APK (⌘I) — ou arraste o arquivo para a janela"), BTN, false).clicked() {
                self.pick_apk();
            }
            sep(ui);
            if icon_button(ui, Icon::Tools, &kbd("Ferramentas (⌘T)"), BTN, self.show_tools).clicked() {
                self.toggle_tools(&ctx);
            }
            if icon_button(ui, Icon::Terminal, &kbd("Logcat (⌘L)"), BTN, self.show_logcat).clicked() {
                self.toggle_logcat(&ctx);
            }

            ui.with_layout(Layout::bottom_up(Align::Center), |ui| {
                let more = icon_button(ui, Icon::More, "Mais", BTN, false);
                egui::Popup::menu(&more).show(|ui| {
                    ui.set_min_width(240.0);
                    if ui.button(kbd("Menu de desenvolvedor do app (⌘M)")).clicked() {
                        self.session.evdev_press(139);
                        ui.close();
                    }
                    if ui.button(kbd("Recarregar React Native (⌘R)")).clicked() {
                        self.session.text("rr");
                        ui.close();
                    }
                    ui.separator();
                    let mut keep = self.prefs.keep_alive;
                    if ui.checkbox(&mut keep, "Manter rodando ao fechar a janela").changed() {
                        self.prefs.keep_alive = keep;
                        let _ = self.prefs.save(&self.session.avd);
                    }
                    if ui.button("Reiniciar com boot a frio").clicked() {
                        let mut o = self.opts.clone();
                        o.cold_boot = true;
                        o.wipe_data = false;
                        self.restart(o, action);
                        ui.close();
                    }
                    if ui.button("Apagar dados e reiniciar…").clicked() {
                        self.confirm_wipe = true;
                        ui.close();
                    }
                    if ui.button("Abrir log do engine").clicked() {
                        crate::plataforma::open_path(&engine::log_path(&self.session.avd));
                        ui.close();
                    }
                    ui.separator();
                    if ui.button(RichText::new("Desligar dispositivo").color(theme::DANGER)).clicked() {
                        self.shutting_down = true;
                        self.session.send(Cmd::Shutdown);
                        ui.close();
                    }
                });
                if icon_button(ui, Icon::Grid, &kbd("Lista de dispositivos (⌘D) — este continua rodando"), BTN, false).clicked() {
                    *action = Some(Action::Home);
                }
            });
        });
    }

    fn restart(&mut self, opts: LaunchOptions, action: &mut Option<Action>) {
        self.shutting_down = true;
        self.session.send(Cmd::Shutdown);
        *action = Some(Action::Restart(opts));
    }

    fn wipe_dialog(&mut self, ctx: &egui::Context, action: &mut Option<Action>) -> bool {
        if !self.confirm_wipe {
            return false;
        }
        egui::Modal::new(egui::Id::unique("apagar-dados-dispositivo")).show(ctx, |ui| {
            ui.set_width(340.0);
            ui.label(RichText::new("Apagar os dados e reiniciar?").size(16.0).strong());
            ui.add_space(4.0);
            ui.label("O dispositivo volta ao estado de fábrica: apps instalados, contas e arquivos são removidos.");
            ui.add_space(10.0);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let wipe = egui::Button::new(RichText::new("Apagar e reiniciar").color(theme::ON_ACCENT).strong()).fill(theme::DANGER);
                if ui.add(wipe).clicked() {
                    let mut o = self.opts.clone();
                    o.wipe_data = true;
                    o.cold_boot = false;
                    self.confirm_wipe = false;
                    self.restart(o, action);
                }
                if ui.button("Cancelar").clicked() {
                    self.confirm_wipe = false;
                }
            });
        });
        if ctx.input(|i| i.key_pressed(Key::Escape)) {
            self.confirm_wipe = false;
        }
        true
    }

    fn pick_apk(&mut self) {
        let picked = rfd::FileDialog::new().add_filter("Pacote Android", &["apk"]).set_title("Instalar APK").pick_file();
        if let Some(path) = picked {
            self.session.send(Cmd::Install(path));
        }
    }

    // ---- Janela ----------------------------------------------------------------------------

    fn grow(ctx: &egui::Context, delta: Vec2) {
        if let Some(r) = ctx.input(|i| i.viewport().inner_rect) {
            ctx.send_viewport_cmd(ViewportCommand::InnerSize(r.size() + delta));
        }
    }

    fn toggle_tools(&mut self, ctx: &egui::Context) {
        self.show_tools = !self.show_tools;
        Self::grow(ctx, vec2(if self.show_tools { TOOLS_W } else { -TOOLS_W }, 0.0));
        if self.show_tools {
            self.session.send(Cmd::RefreshApps);
        }
    }

    fn toggle_logcat(&mut self, ctx: &egui::Context) {
        self.show_logcat = !self.show_logcat;
        Self::grow(ctx, vec2(0.0, if self.show_logcat { LOGCAT_H } else { -LOGCAT_H }));
        self.session.send(Cmd::Logcat(self.show_logcat));
    }

    /// Mantém a janela coerente com o dispositivo: cabe no monitor e acompanha a rotação.
    fn fit_window(&mut self, ctx: &egui::Context) {
        let (inner, monitor) = ctx.input(|i| (i.viewport().inner_rect, i.viewport().monitor_size));
        let (Some(inner), Some(monitor)) = (inner, monitor) else { return };
        let limit = vec2((monitor.x - 40.0).max(300.0), (monitor.y - 110.0).max(300.0));
        let screen = self.screen_rect.size();
        if !screen.x.is_finite() || screen.x <= 0.0 {
            return;
        }
        // Parte da janela que não é a tela (barras, painéis, margens).
        let chrome = inner.size() - screen;

        let rotated = self.video.rotation % 2 != self.last_rotation % 2;
        self.last_rotation = self.video.rotation;
        let mut target = None;
        if rotated {
            target = Some(vec2(screen.y, screen.x));
        } else if !self.fitted && (inner.height() > limit.y || inner.width() > limit.x) {
            target = Some(screen);
        }
        self.fitted = true;
        if let Some(mut s) = target {
            let k = ((limit.x - chrome.x) / s.x).min((limit.y - chrome.y) / s.y).min(1.0);
            if k > 0.0 {
                s *= k;
            }
            ctx.send_viewport_cmd(ViewportCommand::InnerSize(s + chrome));
        }
    }

    // ---- Arquivos soltos e avisos ----------------------------------------------------------

    fn drops(&mut self, ctx: &egui::Context) {
        let dropped = ctx.input(|i| i.raw.dropped_files.clone());
        for f in dropped {
            let path = f.path().to_path_buf();
            if path.as_os_str().is_empty() {
                continue;
            }
            if path.extension().and_then(|e| e.to_str()).is_some_and(|e| e.eq_ignore_ascii_case("apk")) {
                self.session.send(Cmd::Install(path));
            } else if path.is_file() {
                self.session.send(Cmd::Push(path));
            }
        }
    }

    fn overlays(&mut self, ctx: &egui::Context) {
        let shared = &self.session.shared;
        let rect = self.screen_rect;
        if !rect.is_positive() {
            return;
        }
        let hovering_files = ctx.input(|i| !i.raw.hovered_files.is_empty());
        let busy = shared.busy.lock().unwrap().clone();
        let mut toasts = shared.toasts.lock().unwrap();
        toasts.retain(|t| t.at.elapsed() < Duration::from_millis(if t.error { 7000 } else { 3200 }));
        let list = toasts.clone();
        drop(toasts);
        if !list.is_empty() {
            ctx.request_repaint_after(Duration::from_millis(250));
        }
        if list.is_empty() && busy.is_none() && !hovering_files {
            return;
        }
        egui::Area::new(egui::Id::unique("avisos"))
            .order(egui::Order::Foreground)
            .fixed_pos(rect.center_top() + vec2(0.0, 14.0))
            .pivot(Align2::CENTER_TOP)
            .interactable(false)
            .show(ctx, |ui| {
                ui.set_max_width((rect.width() - 24.0).max(160.0));
                ui.with_layout(Layout::top_down(Align::Center), |ui| {
                    let pill = |ui: &mut egui::Ui, text: &str, color: Color32, spinner: bool| {
                        egui::Frame::new()
                            .fill(Color32::from_rgba_unmultiplied(24, 26, 31, 240))
                            .stroke(Stroke::new(1.0, color.gamma_multiply(0.6)))
                            .corner_radius(10)
                            .inner_margin(egui::Margin::symmetric(12, 8))
                            .show(ui, |ui| {
                                ui.horizontal(|ui| {
                                    if spinner {
                                        ui.add(egui::Spinner::new().size(13.0).color(theme::ACCENT));
                                    }
                                    ui.label(RichText::new(text).size(12.5).color(color));
                                });
                            });
                    };
                    if hovering_files {
                        pill(ui, "Solte para instalar (APK) ou enviar para Download", theme::ACCENT, false);
                    }
                    if let Some(b) = &busy {
                        pill(ui, b, theme::TEXT, true);
                    }
                    for t in &list {
                        pill(ui, &t.text, if t.error { theme::DANGER } else { theme::TEXT }, false);
                    }
                });
            });
    }
}

/// Teclas sem caractere, pelo nome W3C que o engine entende.
/// Código evdev (teclado Linux do Android) de uma letra, para combinações com Ctrl.
fn evdev_letter(key: Key) -> Option<i32> {
    const LETRAS: [(Key, i32); 26] = [
        (Key::Q, 16),
        (Key::W, 17),
        (Key::E, 18),
        (Key::R, 19),
        (Key::T, 20),
        (Key::Y, 21),
        (Key::U, 22),
        (Key::I, 23),
        (Key::O, 24),
        (Key::P, 25),
        (Key::A, 30),
        (Key::S, 31),
        (Key::D, 32),
        (Key::F, 33),
        (Key::G, 34),
        (Key::H, 35),
        (Key::J, 36),
        (Key::K, 37),
        (Key::L, 38),
        (Key::Z, 44),
        (Key::X, 45),
        (Key::C, 46),
        (Key::V, 47),
        (Key::B, 48),
        (Key::N, 49),
        (Key::M, 50),
    ];
    LETRAS.iter().find(|(k, _)| *k == key).map(|(_, c)| *c)
}

fn special_key(key: Key) -> Option<&'static str> {
    Some(match key {
        Key::Enter => "Enter",
        Key::Backspace => "Backspace",
        Key::Delete => "Delete",
        Key::Tab => "Tab",
        Key::Escape => "Escape",
        Key::ArrowLeft => "ArrowLeft",
        Key::ArrowRight => "ArrowRight",
        Key::ArrowUp => "ArrowUp",
        Key::ArrowDown => "ArrowDown",
        Key::Home => "Home",
        Key::End => "End",
        Key::PageUp => "PageUp",
        Key::PageDown => "PageDown",
        _ => return None,
    })
}
