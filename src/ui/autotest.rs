//! Roteiro de autoteste da interface: injeta eventos de mouse/teclado pelo mesmo caminho que
//! os eventos reais (o `RawInput` do egui) e captura a própria janela em PNG. Serve para
//! verificar a janela sem ninguém na frente do Mac e para medir tempos de abertura.
//!
//! Ative com `RDROID_SCRIPT="passo; passo; …"` (ou `RDROID_SCRIPT=@arquivo`). Passos:
//!
//! ```text
//! wait ready            espera o Android ficar pronto (e o primeiro quadro chegar)
//! wait frame            espera o próximo quadro de vídeo
//! expect video          confere se o último quadro tem conteúdo; se não, o app sai com erro
//! sleep 500             espera N ms
//! shot /tmp/a.png       salva a janela inteira em PNG
//! tap 0.5 0.9           toca na tela do aparelho (coordenadas 0..1 da tela)
//! swipe 0.5 0.8 0.5 0.3 400   arrasta na tela do aparelho em N ms
//! click 20 40           clique do mouse em pontos da janela (botões da barra)
//! hover 20 40           move o mouse para um ponto da janela, sem clicar
//! size 900 640          muda o tamanho da janela (pontos)
//! key cmd+ArrowLeft     tecla com modificadores (cmd, shift, ctrl, alt)
//! type olá mundo        digita texto
//! mark rótulo           escreve no stderr o tempo desde a abertura
//! stats / reset-stats   mostra / zera a latência do vídeo
//! focus                 traz a janela para a frente com foco
//! quit                  fecha a janela (como o botão vermelho)
//! ```

use eframe::egui::{self, Event, Key, Modifiers, PointerButton, Pos2, RawInput, pos2};
use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// Alguma verificação do roteiro falhou: o app termina com código de erro.
static FALHOU: AtomicBool = AtomicBool::new(false);

pub fn falhou() -> bool {
    FALHOU.load(Ordering::Relaxed)
}

/// O que o roteiro precisa saber da tela atual.
pub struct Probe {
    /// Retângulo da tela do aparelho na janela (pontos lógicos), se houver.
    pub screen: Option<egui::Rect>,
    pub ready: bool,
    pub frames: u64,
    /// O último quadro tem conteúdo (algum pixel diferente de zero)? `None` sem quadro.
    pub video: Option<bool>,
    /// Fase atual, para registrar as transições.
    pub phase: String,
    /// Resumo da latência de vídeo (texto pronto), para o passo `stats`.
    pub stats: String,
}

enum Step {
    WaitReady,
    WaitFrame,
    ExpectVideo,
    Sleep(Duration),
    Shot(String),
    Tap(f32, f32),
    Swipe(f32, f32, f32, f32, Duration),
    Click(f32, f32),
    Hover(f32, f32),
    Size(f32, f32),
    Key(Key, Modifiers),
    Type(String),
    Mark(String),
    Stats,
    ResetStats,
    Focus,
    Quit,
}

enum Active {
    Idle,
    Sleeping(Instant),
    WaitingFrame(u64),
    Shooting(Arc<Mutex<bool>>),
    Swiping { from: Pos2, to: Pos2, start: Instant, dur: Duration },
    Releasing(Pos2),
}

pub struct Script {
    /// Pedido para zerar as estatísticas de vídeo (lido e limpo por quem chama).
    pub reset_stats: bool,
    steps: VecDeque<Step>,
    active: Active,
    t0: Instant,
    last_phase: String,
    saw_frame: bool,
}

fn parse_key(spec: &str) -> Option<(Key, Modifiers)> {
    let mut m = Modifiers::default();
    let mut parts: Vec<&str> = spec.split('+').collect();
    let name = parts.pop()?;
    for p in parts {
        match p.to_ascii_lowercase().as_str() {
            // "cmd" é a tecla dos atalhos: ⌘ no macOS, Ctrl no Linux e no Windows.
            "cmd" | "command" => {
                m.command = true;
                if cfg!(target_os = "macos") {
                    m.mac_cmd = true;
                } else {
                    m.ctrl = true;
                }
            }
            "shift" => m.shift = true,
            "ctrl" => m.ctrl = true,
            "alt" | "option" => m.alt = true,
            _ => return None,
        }
    }
    Some((Key::from_name(name)?, m))
}

fn parse(src: &str) -> Result<VecDeque<Step>, String> {
    let mut out = VecDeque::new();
    for raw in src.split([';', '\n']) {
        let line = raw.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let (cmd, rest) = line.split_once(' ').unwrap_or((line, ""));
        let nums: Vec<f32> = rest.split_whitespace().filter_map(|v| v.parse().ok()).collect();
        let bad = || format!("passo inválido: {line}");
        let step = match cmd {
            "wait" if rest == "ready" => Step::WaitReady,
            "wait" if rest == "frame" => Step::WaitFrame,
            "expect" if rest == "video" => Step::ExpectVideo,
            "sleep" if nums.len() == 1 => Step::Sleep(Duration::from_millis(nums[0] as u64)),
            "shot" if !rest.is_empty() => Step::Shot(rest.to_string()),
            "tap" if nums.len() == 2 => Step::Tap(nums[0], nums[1]),
            "swipe" if nums.len() == 5 => Step::Swipe(nums[0], nums[1], nums[2], nums[3], Duration::from_millis(nums[4] as u64)),
            "click" if nums.len() == 2 => Step::Click(nums[0], nums[1]),
            "hover" if nums.len() == 2 => Step::Hover(nums[0], nums[1]),
            "size" if nums.len() == 2 => Step::Size(nums[0], nums[1]),
            "key" => {
                let (k, m) = parse_key(rest).ok_or_else(bad)?;
                Step::Key(k, m)
            }
            "type" => Step::Type(rest.to_string()),
            "mark" => Step::Mark(rest.to_string()),
            "stats" => Step::Stats,
            "focus" => Step::Focus,
            "reset-stats" => Step::ResetStats,
            "quit" => Step::Quit,
            _ => return Err(bad()),
        };
        out.push_back(step);
    }
    Ok(out)
}

impl Script {
    pub fn from_env() -> Option<Script> {
        let v = std::env::var("RDROID_SCRIPT").ok()?;
        let src = match v.strip_prefix('@') {
            Some(path) => std::fs::read_to_string(path).map_err(|e| eprintln!("autoteste: {path}: {e}")).ok()?,
            None => v,
        };
        match parse(&src) {
            Ok(steps) => Some(Script {
                reset_stats: false,
                steps,
                active: Active::Idle,
                t0: Instant::now(),
                last_phase: String::new(),
                saw_frame: false,
            }),
            Err(e) => {
                eprintln!("autoteste: {e}");
                None
            }
        }
    }

    fn log(&self, msg: &str) {
        eprintln!("[autoteste {:>7.3}s] {msg}", self.t0.elapsed().as_secs_f64());
    }

    fn on_screen(probe: &Probe, nx: f32, ny: f32) -> Option<Pos2> {
        let r = probe.screen?;
        Some(pos2(r.left() + r.width() * nx, r.top() + r.height() * ny))
    }

    fn press(raw: &mut RawInput, pos: Pos2, pressed: bool) {
        raw.events.push(Event::PointerMoved(pos));
        raw.events.push(Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers: Modifiers::default() });
    }

    /// Registra quadros em que a própria interface demorou (ms).
    pub fn slow_frame(&self, ms: u128, what: &str) {
        self.log(&format!("quadro lento: {ms} ms em {what}"));
    }

    pub fn finished(&self) -> bool {
        self.steps.is_empty() && matches!(self.active, Active::Idle)
    }

    /// Chamado a cada quadro, antes de a interface processar a entrada.
    pub fn drive(&mut self, ctx: &egui::Context, raw: &mut RawInput, probe: &Probe) {
        if self.finished() {
            return;
        }
        // Enquanto o roteiro roda, o mouse e o trackpad reais não interferem nos gestos.
        raw.events.retain(|e| {
            !matches!(
                e,
                Event::PointerMoved(_)
                    | Event::MouseMoved(_)
                    | Event::PointerButton { .. }
                    | Event::PointerGone
                    | Event::MouseWheel { .. }
                    | Event::Zoom(_)
            )
        });
        if probe.phase != self.last_phase {
            self.log(&format!("fase: {}", probe.phase));
            self.last_phase = probe.phase.clone();
        }
        if probe.frames > 0 && !self.saw_frame {
            self.saw_frame = true;
            self.log("primeiro quadro de vídeo");
        }
        // Passo em andamento.
        match std::mem::replace(&mut self.active, Active::Idle) {
            Active::Idle => {}
            Active::Sleeping(until) => {
                let now = Instant::now();
                let late = now.saturating_duration_since(until);
                if late > Duration::from_millis(120) {
                    self.log(&format!("despertar atrasado {} ms", late.as_millis()));
                }
                if now < until {
                    ctx.request_repaint_after(until - now);
                    self.active = Active::Sleeping(until);
                    return;
                }
            }
            Active::WaitingFrame(n) => {
                if probe.frames <= n {
                    ctx.request_repaint_after(Duration::from_millis(50));
                    self.active = Active::WaitingFrame(n);
                    return;
                }
            }
            Active::Shooting(done) => {
                if !*done.lock().unwrap() {
                    self.active = Active::Shooting(done);
                    return;
                }
            }
            Active::Swiping { from, to, start, dur } => {
                let t = (start.elapsed().as_secs_f32() / dur.as_secs_f32().max(0.001)).min(1.0);
                let p = from + (to - from) * t;
                raw.events.push(Event::PointerMoved(p));
                self.active = if t >= 1.0 { Active::Releasing(p) } else { Active::Swiping { from, to, start, dur } };
                ctx.request_repaint_after(Duration::from_millis(8));
                return;
            }
            Active::Releasing(p) => {
                Self::press(raw, p, false);
                ctx.request_repaint();
                return;
            }
        }

        let Some(step) = self.steps.front() else { return };
        // Há passo pendente: garante que a interface volte aqui logo.
        ctx.request_repaint_after(Duration::from_millis(30));
        match step {
            Step::WaitReady => {
                if !(probe.ready && probe.frames > 0 && probe.screen.is_some()) {
                    return;
                }
                self.log("dispositivo pronto e com vídeo");
            }
            Step::WaitFrame => self.active = Active::WaitingFrame(probe.frames),
            Step::ExpectVideo => match probe.video {
                Some(true) => self.log("vídeo com conteúdo"),
                Some(false) => {
                    self.log("FALHA: o último quadro de vídeo está vazio (todos os pixels zerados)");
                    FALHOU.store(true, Ordering::Relaxed);
                }
                None => {
                    self.log("FALHA: nenhum quadro de vídeo chegou");
                    FALHOU.store(true, Ordering::Relaxed);
                }
            },
            Step::Sleep(d) => self.active = Active::Sleeping(Instant::now() + *d),
            Step::Shot(path) => {
                let done = Arc::new(Mutex::new(false));
                let (d2, path2, ctx2, t0) = (done.clone(), path.clone(), ctx.clone(), self.t0);
                ctx.request_screenshot(move |img| {
                    let [w, h] = img.resolution();
                    let rgba: Vec<u8> = img.pixels().iter().flat_map(|c| c.to_srgba_unmultiplied()).collect();
                    let res = crate::cli::save_png(std::path::Path::new(&path2), w as u32, h as u32, &rgba);
                    let at = t0.elapsed().as_secs_f64();
                    match res {
                        Ok(()) => eprintln!("[autoteste {at:>7.3}s] captura {w}x{h} → {path2}"),
                        Err(e) => eprintln!("[autoteste {at:>7.3}s] captura falhou: {e}"),
                    }
                    *d2.lock().unwrap() = true;
                    ctx2.request_repaint();
                });
                self.active = Active::Shooting(done);
            }
            Step::Tap(nx, ny) => match Self::on_screen(probe, *nx, *ny) {
                Some(p) => {
                    Self::press(raw, p, true);
                    self.active = Active::Releasing(p);
                }
                None => self.log("tap ignorado: sem tela do aparelho"),
            },
            Step::Swipe(x0, y0, x1, y1, dur) => match (Self::on_screen(probe, *x0, *y0), Self::on_screen(probe, *x1, *y1)) {
                (Some(from), Some(to)) => {
                    Self::press(raw, from, true);
                    self.active = Active::Swiping { from, to, start: Instant::now(), dur: *dur };
                }
                _ => self.log("swipe ignorado: sem tela do aparelho"),
            },
            Step::Click(x, y) => {
                let p = pos2(*x, *y);
                Self::press(raw, p, true);
                self.active = Active::Releasing(p);
            }
            Step::Hover(x, y) => raw.events.push(Event::PointerMoved(pos2(*x, *y))),
            Step::Size(w, h) => ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(egui::vec2(*w, *h))),
            Step::Key(key, m) => {
                for pressed in [true, false] {
                    raw.events.push(Event::Key { key: *key, physical_key: Some(*key), pressed, repeat: false, modifiers: *m });
                }
            }
            Step::Type(t) => raw.events.push(Event::Text(t.clone())),
            Step::Mark(m) => self.log(m),
            Step::Stats => self.log(&probe.stats),
            Step::Focus => ctx.send_viewport_cmd(egui::ViewportCommand::Focus),
            Step::ResetStats => self.reset_stats = true,
            Step::Quit => {
                self.log("fechando a janela");
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
        }
        self.steps.pop_front();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roteiro_aceita_ponto_e_virgula_quebras_de_linha_e_comentarios() {
        let s =
            parse("wait ready; tap 0.5 0.25\n# comentário\nswipe 0.5 0.9 0.5 0.2 300; key cmd+ArrowLeft; shot /tmp/a.png; quit").unwrap();
        assert_eq!(s.len(), 6);
        assert!(matches!(s[0], Step::WaitReady));
        assert!(matches!(s[1], Step::Tap(x, y) if x == 0.5 && y == 0.25));
        assert!(matches!(s[2], Step::Swipe(_, _, _, _, d) if d == Duration::from_millis(300)));
        assert!(matches!(s[3], Step::Key(Key::ArrowLeft, m) if m.command && !m.shift));
        assert!(matches!(&s[4], Step::Shot(p) if p == "/tmp/a.png"));
        assert!(matches!(s[5], Step::Quit));
    }

    #[test]
    fn roteiro_confere_o_video() {
        let s = parse("wait frame; expect video; size 900 640; hover 10 20; quit").unwrap();
        assert!(matches!(s[1], Step::ExpectVideo));
        assert!(matches!(s[2], Step::Size(900.0, 640.0)));
        assert!(matches!(s[3], Step::Hover(10.0, 20.0)));
        assert!(parse("expect audio").is_err());
    }

    #[test]
    fn roteiro_invalido_aponta_o_passo() {
        assert_eq!(parse("wait ready; tap 0.5").err().unwrap(), "passo inválido: tap 0.5");
        assert_eq!(parse("pular").err().unwrap(), "passo inválido: pular");
        assert!(parse("key hyper+A").is_err());
    }

    #[test]
    fn teclas_com_modificadores() {
        let (k, m) = parse_key("cmd+shift+H").unwrap();
        assert_eq!(k, Key::H);
        assert!(m.command && m.shift && !m.alt);
        let (k, m) = parse_key("option+Backspace").unwrap();
        assert_eq!(k, Key::Backspace);
        assert!(m.alt && !m.command);
        assert!(parse_key("cmd+NaoExiste").is_none());
    }
}
