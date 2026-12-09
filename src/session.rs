//! Sessão de um dispositivo: tudo o que roda em segundo plano enquanto a janela mostra a tela
//! (inicialização do engine, fluxo de vídeo, entrada, boot, ADB, logcat).
//!
//! A interface só lê o estado compartilhado (`Shared`) e envia comandos (`Cmd`); nada aqui
//! bloqueia a thread de desenho.

use crate::adb::{self, Adb};
use crate::avd::Avd;
use crate::cli::{connect_retry, save_png};
use crate::engine::{self, LaunchOptions, Running};
use crate::error::{Error, Result};
use crate::grpc::proto::{self, input_event::Type as Ev};
use crate::grpc::{Channel, ClientStream};
use crate::ini::Ini;
use crate::sdk::{Sdk, home_dir};
use crate::shm::Shm;
use bytes::Bytes;
use eframe::egui;
use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tokio::io::{AsyncBufReadExt, BufReader};
use tokio::sync::{mpsc, watch};
use tokio::task::JoinSet;

pub const LOGCAT_MAX: usize = 6000;

#[derive(Clone, PartialEq, Debug)]
pub enum Phase {
    /// Subindo o processo do engine.
    Starting,
    /// Engine no ar; Android carregando (snapshot ou boot completo).
    Booting,
    Ready,
    Stopped,
    Failed(String),
}

#[derive(Default)]
pub struct Frame {
    pub shm: Option<Arc<Shm>>,
    pub inline: Option<Bytes>,
    pub w: u32,
    pub h: u32,
    pub seq: u64,
    /// 0 retrato, 1 paisagem, 2 retrato invertido, 3 paisagem invertida.
    pub rotation: i32,
    /// Quando o quadro chegou do engine (para medir a latência até a tela).
    pub arrived: Option<Instant>,
}

/// Latência entre o quadro chegar do engine e a janela usá-lo, nos últimos quadros.
#[derive(Default)]
pub struct Latency {
    samples: VecDeque<u32>,
    /// Quadros substituídos por um mais novo antes de a janela desenhá-los.
    pub skipped: u64,
    pub shown: u64,
}

impl Latency {
    pub fn push(&mut self, micros: u32, skipped: u64) {
        self.samples.push_back(micros);
        if self.samples.len() > 600 {
            self.samples.pop_front();
        }
        self.skipped += skipped;
        self.shown += 1;
    }
    /// (p50, p95, máx) em milissegundos.
    pub fn summary(&self) -> Option<(f32, f32, f32)> {
        if self.samples.is_empty() {
            return None;
        }
        let mut v: Vec<u32> = self.samples.iter().copied().collect();
        v.sort_unstable();
        let at = |q: f32| v[((v.len() - 1) as f32 * q).round() as usize] as f32 / 1000.0;
        Some((at(0.5), at(0.95), *v.last().unwrap() as f32 / 1000.0))
    }
    pub fn reset(&mut self) {
        *self = Latency::default();
    }
}

#[derive(Clone)]
pub struct Toast {
    pub text: String,
    pub error: bool,
    pub at: Instant,
}

#[derive(Clone)]
pub struct LogLine {
    pub time: String,
    pub pid: u32,
    pub level: char,
    pub tag: String,
    pub msg: String,
}

#[derive(Clone, Default)]
pub struct AppInfo {
    pub package: String,
}

/// Preferências de interface por dispositivo (ficam em `rabbit-droid.ini` na pasta do AVD).
#[derive(Clone, Debug, PartialEq)]
pub struct UiPrefs {
    /// Ao fechar a janela, manter o dispositivo rodando em segundo plano.
    pub keep_alive: bool,
    /// Portas para `adb reverse` automático quando o dispositivo fica pronto.
    pub reverse_ports: Vec<u16>,
}

impl UiPrefs {
    pub fn load(avd: &Avd) -> Self {
        let p = Ini::load(&avd.prefs_path()).unwrap_or_default();
        UiPrefs {
            keep_alive: p.get_bool("keep_alive").unwrap_or(false),
            reverse_ports: p.get("reverse_ports").map(|s| s.split(',').filter_map(|v| v.trim().parse().ok()).collect()).unwrap_or_default(),
        }
    }

    pub fn save(&self, avd: &Avd) -> Result<()> {
        let mut p = Ini::load(&avd.prefs_path()).unwrap_or_default();
        p.set("keep_alive", if self.keep_alive { "yes" } else { "no" });
        let ports: Vec<String> = self.reverse_ports.iter().map(u16::to_string).collect();
        p.set("reverse_ports", ports.join(","));
        p.save(&avd.prefs_path()).map_err(|e| Error(format!("ao salvar preferências: {e}")))
    }
}

pub struct Shared {
    pub ctx: egui::Context,
    pub phase: Mutex<Phase>,
    pub step: Mutex<String>,
    pub frame: Mutex<Frame>,
    pub running: Mutex<Option<Running>>,
    pub channel: Mutex<Option<Channel>>,
    pub toasts: Mutex<Vec<Toast>>,
    /// Operação demorada em andamento (ex.: "Instalando app.apk… 42%").
    pub busy: Mutex<Option<String>>,
    /// Texto copiado dentro do dispositivo, a caminho da área de transferência do Mac.
    pub clip_in: Mutex<Option<String>>,
    /// Captura pronta para ir à área de transferência do Mac (largura, altura, RGBA).
    pub clip_image: Mutex<Option<(u32, u32, Vec<u8>)>>,
    pub logcat: Mutex<VecDeque<LogLine>>,
    pub logcat_on: AtomicBool,
    /// Quando há filtro por pacote: os PIDs atuais desse pacote (vazio = app fechado).
    pub log_pids: Mutex<Option<Vec<u32>>>,
    pub apps: Mutex<Vec<AppInfo>>,
    pub battery: Mutex<Option<proto::BatteryState>>,
    pub reverse: Mutex<Vec<(u16, u16)>>,
    pub frames: AtomicU64,
    pub latency: Mutex<Latency>,
    pub boot_ms: AtomicU64,
    pub adb_ready: AtomicBool,
    pub attached: AtomicBool,
    pub started: Instant,
}

impl Shared {
    pub fn phase(&self) -> Phase {
        self.phase.lock().unwrap().clone()
    }
    fn set_phase(&self, p: Phase) {
        *self.phase.lock().unwrap() = p;
        self.ctx.request_repaint();
    }
    fn set_step(&self, s: &str) {
        *self.step.lock().unwrap() = s.to_string();
        self.ctx.request_repaint();
    }
    pub fn toast(&self, text: impl Into<String>) {
        self.push_toast(text.into(), false);
    }
    pub fn toast_err(&self, text: impl Into<String>) {
        self.push_toast(text.into(), true);
    }
    fn push_toast(&self, text: String, error: bool) {
        let mut t = self.toasts.lock().unwrap();
        t.push(Toast { text, error, at: Instant::now() });
        if t.len() > 4 {
            t.remove(0);
        }
        drop(t);
        self.ctx.request_repaint();
    }
    fn set_busy(&self, s: Option<String>) {
        *self.busy.lock().unwrap() = s;
        self.ctx.request_repaint();
    }
    pub fn serial(&self) -> Option<String> {
        self.running.lock().unwrap().as_ref().map(Running::serial)
    }
    pub fn pid(&self) -> Option<i32> {
        self.running.lock().unwrap().as_ref().map(|r| r.pid)
    }
}

pub enum Cmd {
    Input(proto::InputEvent),
    /// Gira o aparelho em quartos de volta (+1 = sentido anti-horário, como no Android Studio).
    Rotate(i32),
    Shutdown,
    Screenshot,
    Install(PathBuf),
    Push(PathBuf),
    /// Cola texto no campo em foco do dispositivo (qualquer Unicode).
    Paste(String),
    OpenUrl(String),
    Reverse(u16),
    ReverseRemove(u16),
    /// Executa um comando de shell; se `toast` vier, mostra essa mensagem ao terminar.
    Shell {
        cmd: String,
        toast: Option<String>,
    },
    Battery {
        level: i32,
        charging: bool,
    },
    Gps {
        lat: f64,
        lon: f64,
    },
    Sms {
        from: String,
        text: String,
    },
    Call {
        number: String,
        hang_up: bool,
    },
    Fingerprint,
    Logcat(bool),
    /// Filtra o logcat pelos processos de um pacote ("" remove o filtro).
    LogcatPackage(String),
    LogcatClear,
    RefreshApps,
    AppAction {
        package: String,
        action: AppAction,
    },
}

#[derive(Clone, Copy, PartialEq)]
pub enum AppAction {
    Launch,
    ForceStop,
    ClearData,
    Uninstall,
}

pub struct Session {
    pub shared: Arc<Shared>,
    pub avd: Avd,
    tx: mpsc::UnboundedSender<Cmd>,
    size_tx: watch::Sender<(u32, u32)>,
}

impl Session {
    pub fn start(rt: &tokio::runtime::Handle, ctx: egui::Context, sdk: Sdk, avd: Avd, opts: LaunchOptions) -> Session {
        let shared = Arc::new(Shared {
            ctx,
            phase: Mutex::new(Phase::Starting),
            step: Mutex::new("Iniciando…".into()),
            frame: Mutex::new(Frame::default()),
            running: Mutex::new(None),
            channel: Mutex::new(None),
            toasts: Mutex::new(Vec::new()),
            busy: Mutex::new(None),
            clip_in: Mutex::new(None),
            clip_image: Mutex::new(None),
            logcat: Mutex::new(VecDeque::new()),
            logcat_on: AtomicBool::new(false),
            log_pids: Mutex::new(None),
            apps: Mutex::new(Vec::new()),
            battery: Mutex::new(None),
            reverse: Mutex::new(Vec::new()),
            frames: AtomicU64::new(0),
            latency: Mutex::new(Latency::default()),
            boot_ms: AtomicU64::new(0),
            adb_ready: AtomicBool::new(false),
            attached: AtomicBool::new(false),
            started: Instant::now(),
        });
        let (tx, rx) = mpsc::unbounded_channel();
        let (size_tx, size_rx) = watch::channel((0u32, 0u32));
        let sh = shared.clone();
        let avd2 = avd.clone();
        rt.spawn(async move {
            if let Err(e) = run(sh.clone(), rx, size_rx, sdk, avd2, opts).await {
                sh.set_phase(Phase::Failed(e.0));
            }
        });
        Session { shared, avd, tx, size_tx }
    }

    pub fn send(&self, cmd: Cmd) {
        let _ = self.tx.send(cmd);
    }

    /// Tamanho (em pixels físicos) da área onde a tela é desenhada; o engine entrega os quadros
    /// já nessa escala.
    pub fn set_view_size(&self, w: u32, h: u32) {
        self.size_tx.send_if_modified(|cur| {
            if *cur != (w, h) {
                *cur = (w, h);
                true
            } else {
                false
            }
        });
    }

    pub fn key(&self, name: &str) {
        self.send(Cmd::Input(key_event(proto::key::PRESS, name)));
    }

    pub fn key_updown(&self, name: &str, down: bool) {
        self.send(Cmd::Input(key_event(if down { proto::key::DOWN } else { proto::key::UP }, name)));
    }

    pub fn text(&self, text: &str) {
        let ev = proto::KeyboardEvent { event_type: proto::key::PRESS, text: text.to_string(), ..Default::default() };
        self.send(Cmd::Input(proto::InputEvent { r#type: Some(Ev::KeyEvent(ev)) }));
    }

    /// Pressiona e solta uma tecla pelo código evdev do Linux (ex.: 139 = Menu).
    pub fn evdev_press(&self, code: i32) {
        self.send(Cmd::Input(evdev_key(code, true)));
        self.send(Cmd::Input(evdev_key(code, false)));
    }

    /// Ctrl + tecla dentro do dispositivo (copiar, colar, selecionar tudo…).
    pub fn ctrl_combo(&self, code: i32) {
        self.send(Cmd::Input(evdev_key(29, true)));
        self.send(Cmd::Input(evdev_key(code, true)));
        self.send(Cmd::Input(evdev_key(code, false)));
        self.send(Cmd::Input(evdev_key(29, false)));
    }

    /// Envia o estado completo dos dedos na tela. `pressure == 0` solta o dedo.
    pub fn touch(&self, touches: &[(i32, i32, i32, bool)]) {
        let touches = touches
            .iter()
            .map(|&(id, x, y, down)| proto::Touch {
                x,
                y,
                identifier: id,
                pressure: if down { 1024 } else { 0 },
                touch_major: if down { 24 } else { 0 },
                expiration: 1,
                ..Default::default()
            })
            .collect();
        let ev = proto::TouchEvent { touches, display: 0 };
        self.send(Cmd::Input(proto::InputEvent { r#type: Some(Ev::TouchEvent(ev)) }));
    }
}

fn key_event(event_type: i32, name: &str) -> proto::InputEvent {
    let ev = proto::KeyboardEvent { event_type, key: name.to_string(), ..Default::default() };
    proto::InputEvent { r#type: Some(Ev::KeyEvent(ev)) }
}

fn evdev_key(code: i32, down: bool) -> proto::InputEvent {
    let ev = proto::KeyboardEvent {
        code_type: proto::key::CODE_EVDEV,
        event_type: if down { proto::key::DOWN } else { proto::key::UP },
        key_code: code,
        ..Default::default()
    };
    proto::InputEvent { r#type: Some(Ev::KeyEvent(ev)) }
}

pub fn timestamp() -> String {
    crate::plataforma::local_timestamp()
}

// ---------------------------------------------------------------------------------------------

async fn run(
    shared: Arc<Shared>,
    mut rx: mpsc::UnboundedReceiver<Cmd>,
    size_rx: watch::Receiver<(u32, u32)>,
    sdk: Sdk,
    avd: Avd,
    opts: LaunchOptions,
) -> Result<()> {
    let t0 = Instant::now();
    let mut attached: Option<(Running, Channel)> = None;

    // Já existe uma instância? Reconecta (abre na hora).
    if let Some(r) = engine::find_running(&avd) {
        shared.set_step("Reconectando…");
        match connect_retry(&r, Duration::from_secs(3)).await {
            Ok(ch) => {
                shared.attached.store(true, Ordering::Relaxed);
                attached = Some((r, ch));
            }
            Err(e) => {
                if !r.controllable() {
                    return Err(e);
                }
                // Provavelmente está terminando de desligar: espera sair e inicia de novo.
                shared.set_step("Aguardando o desligamento anterior…");
                let w = Instant::now();
                while engine::pid_alive(r.pid) && w.elapsed() < Duration::from_secs(45) {
                    tokio::time::sleep(Duration::from_millis(50)).await;
                }
            }
        }
    }

    let (running, ch) = match attached {
        Some(x) => x,
        None => {
            shared.set_step("Iniciando o engine…");
            let (sdk2, avd2, opts2) = (sdk.clone(), avd.clone(), opts.clone());
            let r = tokio::task::spawn_blocking(move || -> Result<Running> {
                let pid = engine::launch(&sdk2, &avd2, &opts2)?;
                engine::wait_discovery(pid, &avd2, engine::DISCOVERY_TIMEOUT)
            })
            .await
            .map_err(|e| Error(e.to_string()))?
            .map_err(|e| Error(format!("{e}\n\n{}", engine::log_tail(&avd, 12))))?;
            *shared.running.lock().unwrap() = Some(r.clone());
            shared.set_step("Conectando…");
            let ch =
                connect_retry(&r, Duration::from_secs(60)).await.map_err(|e| Error(format!("{e}\n\n{}", engine::log_tail(&avd, 12))))?;
            (r, ch)
        }
    };
    *shared.running.lock().unwrap() = Some(running.clone());
    *shared.channel.lock().unwrap() = Some(ch.clone());
    shared.set_step(if opts.cold_boot || !avd.has_quickboot() { "Boot completo do Android…" } else { "Carregando snapshot…" });
    shared.set_phase(Phase::Booting);

    let adb = Adb::new(running.serial());
    let mut tasks = JoinSet::new();
    tasks.spawn(video_task(ch.clone(), shared.clone(), size_rx));
    tasks.spawn(boot_task(ch.clone(), shared.clone(), sdk.clone(), avd.clone(), running.clone(), t0));
    tasks.spawn(clipboard_task(ch.clone(), shared.clone()));

    let mut input: Option<ClientStream<proto::InputEvent>> = ch.input_stream().await.ok();
    let mut logcat_task: Option<tokio::task::JoinHandle<()>> = None;
    let mut pids_task: Option<tokio::task::JoinHandle<()>> = None;

    while let Some(cmd) = rx.recv().await {
        match cmd {
            Cmd::Input(ev) => send_input(&ch, &mut input, ev).await,
            Cmd::Rotate(delta) => {
                let cur = shared.frame.lock().unwrap().rotation;
                let next = (cur + delta).rem_euclid(4);
                if let Err(e) = ch.set_rotation(next as f32 * 90.0).await {
                    shared.toast_err(format!("Não foi possível girar: {e}"));
                }
            }
            Cmd::Shutdown => {
                shared.set_step("Desligando…");
                let _ = ch.set_vm_state(proto::run_state::SHUTDOWN).await;
            }
            Cmd::Screenshot => {
                let (ch, sh, name) = (ch.clone(), shared.clone(), avd.display_name());
                tokio::spawn(async move {
                    match screenshot(&ch, &sh, &name).await {
                        Ok(path) => sh.toast(format!("Captura salva em {} e copiada", tilde(&path))),
                        Err(e) => sh.toast_err(format!("Captura falhou: {e}")),
                    }
                });
            }
            Cmd::Install(path) => {
                let (adb, sh) = (adb.clone(), shared.clone());
                tokio::spawn(async move {
                    let name = path.file_name().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
                    sh.set_busy(Some(format!("Instalando {name}…")));
                    let t = Instant::now();
                    let sh2 = sh.clone();
                    let name2 = name.clone();
                    let mut last = 0u64;
                    let res = adb
                        .install(&path, move |sent, total| {
                            let pct = sent * 100 / total.max(1);
                            if pct != last {
                                last = pct;
                                *sh2.busy.lock().unwrap() = Some(format!("Instalando {name2}… {pct}%"));
                                sh2.ctx.request_repaint();
                            }
                        })
                        .await;
                    sh.set_busy(None);
                    match res {
                        Ok(()) => sh.toast(format!("{name} instalado em {:.1} s", t.elapsed().as_secs_f64())),
                        Err(e) => sh.toast_err(format!("Falha ao instalar {name}: {e}")),
                    }
                });
            }
            Cmd::Push(path) => {
                let (adb, sh) = (adb.clone(), shared.clone());
                tokio::spawn(async move {
                    let name = path.file_name().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
                    sh.set_busy(Some(format!("Enviando {name}…")));
                    let remote = format!("/sdcard/Download/{name}");
                    let res = adb.push(&path, &remote, |_, _| {}).await;
                    sh.set_busy(None);
                    match res {
                        Ok(()) => {
                            // Avisa a galeria/arquivos do novo item.
                            let _ = adb
                                .shell(&format!(
                                    "am broadcast -a android.intent.action.MEDIA_SCANNER_SCAN_FILE -d file://{}",
                                    adb::sh_quote(&remote)
                                ))
                                .await;
                            sh.toast(format!("{name} enviado para Download"));
                        }
                        Err(e) => sh.toast_err(format!("Falha ao enviar {name}: {e}")),
                    }
                });
            }
            Cmd::Paste(text) => {
                if ch.set_clipboard(&text).await.is_ok() {
                    // Ctrl+V no dispositivo (KEY_LEFTCTRL = 29, KEY_V = 47).
                    tokio::time::sleep(Duration::from_millis(30)).await;
                    for ev in [evdev_key(29, true), evdev_key(47, true), evdev_key(47, false), evdev_key(29, false)] {
                        send_input(&ch, &mut input, ev).await;
                    }
                }
            }
            Cmd::OpenUrl(url) => {
                let (adb, sh) = (adb.clone(), shared.clone());
                tokio::spawn(async move {
                    let cmd = format!("am start -a android.intent.action.VIEW -d {}", adb::sh_quote(&url));
                    match adb.shell(&cmd).await {
                        Ok(out) if out.contains("Error") => sh.toast_err(first_error_line(&out)),
                        Ok(_) => sh.toast(format!("Aberto: {url}")),
                        Err(e) => sh.toast_err(e.to_string()),
                    }
                });
            }
            Cmd::Reverse(port) => {
                let (adb, sh) = (adb.clone(), shared.clone());
                tokio::spawn(async move {
                    match adb.reverse(port, port).await {
                        Ok(()) => sh.toast(format!("localhost:{port} do dispositivo → Mac")),
                        Err(e) => sh.toast_err(format!("adb reverse falhou: {e}")),
                    }
                    refresh_reverse(&adb, &sh).await;
                });
            }
            Cmd::ReverseRemove(port) => {
                let (adb, sh) = (adb.clone(), shared.clone());
                tokio::spawn(async move {
                    let _ = adb.reverse_remove(port).await;
                    refresh_reverse(&adb, &sh).await;
                });
            }
            Cmd::Shell { cmd, toast } => {
                let (adb, sh) = (adb.clone(), shared.clone());
                tokio::spawn(async move {
                    match adb.shell(&cmd).await {
                        Ok(_) => {
                            if let Some(t) = toast {
                                sh.toast(t);
                            }
                        }
                        Err(e) => sh.toast_err(e.to_string()),
                    }
                });
            }
            Cmd::Battery { level, charging } => {
                let b = proto::BatteryState {
                    has_battery: true,
                    is_present: true,
                    charger: if charging { 1 } else { 0 },
                    charge_level: level.clamp(0, 100),
                    health: 0,
                    status: if charging { 1 } else { 2 },
                };
                match ch.set_battery(&b).await {
                    Ok(()) => *shared.battery.lock().unwrap() = Some(b),
                    Err(e) => shared.toast_err(e.to_string()),
                }
            }
            Cmd::Gps { lat, lon } => {
                let g = proto::GpsState { latitude: lat, longitude: lon, satellites: 8, ..Default::default() };
                match ch.set_gps(&g).await {
                    Ok(()) => shared.toast(format!("Localização: {lat:.5}, {lon:.5}")),
                    Err(e) => shared.toast_err(e.to_string()),
                }
            }
            Cmd::Sms { from, text } => match ch.send_sms(&from, &text).await {
                Ok(()) => shared.toast("SMS entregue ao dispositivo"),
                Err(e) => shared.toast_err(e.to_string()),
            },
            Cmd::Call { number, hang_up } => {
                let op = if hang_up { 4 } else { 0 };
                match ch.phone_call(op, &number).await {
                    Ok(()) => shared.toast(if hang_up { "Chamada encerrada" } else { "Chamada recebida no dispositivo" }),
                    Err(e) => shared.toast_err(e.to_string()),
                }
            }
            Cmd::Fingerprint => {
                let ch = ch.clone();
                tokio::spawn(async move {
                    let _ = ch.send_fingerprint(true, 1).await;
                    tokio::time::sleep(Duration::from_millis(400)).await;
                    let _ = ch.send_fingerprint(false, 1).await;
                });
            }
            Cmd::Logcat(on) => {
                if let Some(t) = logcat_task.take() {
                    t.abort();
                }
                shared.logcat_on.store(on, Ordering::Relaxed);
                if on {
                    logcat_task = Some(tokio::spawn(logcat(adb.clone(), shared.clone())));
                }
            }
            Cmd::LogcatPackage(pkg) => {
                if let Some(t) = pids_task.take() {
                    t.abort();
                }
                if pkg.is_empty() {
                    *shared.log_pids.lock().unwrap() = None;
                } else {
                    *shared.log_pids.lock().unwrap() = Some(Vec::new());
                    pids_task = Some(tokio::spawn(watch_pids(adb.clone(), shared.clone(), pkg)));
                }
                shared.ctx.request_repaint();
            }
            Cmd::LogcatClear => {
                shared.logcat.lock().unwrap().clear();
                let adb = adb.clone();
                tokio::spawn(async move {
                    let _ = adb.shell("logcat -c").await;
                });
            }
            Cmd::RefreshApps => {
                let (adb, sh) = (adb.clone(), shared.clone());
                tokio::spawn(async move { refresh_apps(&adb, &sh).await });
            }
            Cmd::AppAction { package, action } => {
                let (adb, sh) = (adb.clone(), shared.clone());
                tokio::spawn(async move {
                    let q = adb::sh_quote(&package);
                    let (cmd, done) = match action {
                        AppAction::Launch => (format!("monkey -p {q} -c android.intent.category.LAUNCHER 1"), "aberto"),
                        AppAction::ForceStop => (format!("am force-stop {q}"), "parado"),
                        AppAction::ClearData => (format!("pm clear {q}"), "com dados limpos"),
                        AppAction::Uninstall => (format!("pm uninstall {q}"), "desinstalado"),
                    };
                    match adb.shell(&cmd).await {
                        Ok(out) if out.contains("Failure") || out.contains("Error") => sh.toast_err(first_error_line(&out)),
                        Ok(_) => sh.toast(format!("{package} {done}")),
                        Err(e) => sh.toast_err(e.to_string()),
                    }
                    if action == AppAction::Uninstall {
                        refresh_apps(&adb, &sh).await;
                    }
                });
            }
        }
    }

    // A janela largou a sessão: encerra as tarefas (o dispositivo segue rodando por conta própria).
    if let Some(t) = logcat_task {
        t.abort();
    }
    if let Some(t) = pids_task {
        t.abort();
    }
    tasks.abort_all();
    Ok(())
}

fn first_error_line(out: &str) -> String {
    out.lines().find(|l| l.contains("Error") || l.contains("Failure")).unwrap_or(out.trim()).trim().chars().take(160).collect()
}

fn tilde(p: &std::path::Path) -> String {
    let home = home_dir();
    match p.strip_prefix(&home) {
        Ok(rest) => format!("~/{}", rest.display()),
        Err(_) => p.display().to_string(),
    }
}

async fn send_input(ch: &Channel, stream: &mut Option<ClientStream<proto::InputEvent>>, ev: proto::InputEvent) {
    if let Some(s) = stream.as_mut()
        && s.send(&ev).is_ok()
    {
        return;
    }
    // Fluxo caiu (ou engine sem streamInputEvent): reabre e, em último caso, usa chamadas avulsas.
    *stream = ch.input_stream().await.ok();
    if let Some(s) = stream.as_mut()
        && s.send(&ev).is_ok()
    {
        return;
    }
    match ev.r#type {
        Some(Ev::KeyEvent(k)) => {
            let _ = ch.send_key(&k).await;
        }
        Some(Ev::TouchEvent(t)) => {
            let _ = ch.send_touch(&t).await;
        }
        _ => {}
    }
}

async fn video_task(ch: Channel, shared: Arc<Shared>, mut size_rx: watch::Receiver<(u32, u32)>) {
    let mut seq = 0u64;
    let mut failures = 0u32;
    // Ligado quando o engine não escreve na nossa região de memória compartilhada.
    let mut sem_shm = false;
    loop {
        let (w, h) = *size_rx.borrow_and_update();
        if w < 16 || h < 16 {
            if size_rx.changed().await.is_err() {
                return;
            }
            continue;
        }
        // Depois de falhas repetidas com memória compartilhada, cai para pixels na mensagem.
        let shm = if failures < 3 && !sem_shm { Shm::create(w as usize * h as usize * 4).ok().map(Arc::new) } else { None };
        let mut conferir_shm = shm.is_some();
        let fmt = proto::ImageFormat {
            format: proto::img::RGBA8888,
            width: w,
            height: h,
            transport: shm.as_ref().map(|s| proto::ImageTransport { channel: proto::img::TRANSPORT_MMAP, handle: s.handle.clone() }),
            ..Default::default()
        };
        let mut stream = match ch.stream_screenshot(&fmt).await {
            Ok(s) => s,
            Err(_) => {
                failures += 1;
                tokio::time::sleep(Duration::from_millis(250)).await;
                continue;
            }
        };
        loop {
            tokio::select! {
                changed = size_rx.changed() => {
                    if changed.is_err() {
                        return;
                    }
                    // Espera a janela parar de mudar de tamanho antes de reabrir o fluxo.
                    tokio::time::sleep(Duration::from_millis(60)).await;
                    break;
                }
                msg = stream.next() => match msg {
                    Ok(Some(img)) => {
                        failures = 0;
                        let f = img.format.unwrap_or_default();
                        if f.width == 0 || f.height == 0 {
                            continue;
                        }
                        // O primeiro quadro pela memória compartilhada veio todo zerado? Confere com
                        // uma captura comum: se ela tem conteúdo, o engine escreve em outra região.
                        if conferir_shm && img.image.is_empty() {
                            conferir_shm = false;
                            if let Some(s) = &shm
                                && zerado(s.bytes())
                                && let Ok(amostra) = ch.screenshot(&proto::ImageFormat { format: proto::img::RGBA8888, width: (w / 4).max(16), height: (h / 4).max(16), ..Default::default() }).await
                                && !zerado(&amostra.image)
                            {
                                eprintln!("aviso: o engine não escreve na memória compartilhada; recebendo os pixels pela mensagem");
                                sem_shm = true;
                                break;
                            }
                        }
                        seq += 1;
                        {
                            let mut fr = shared.frame.lock().unwrap();
                            fr.w = f.width;
                            fr.h = f.height;
                            fr.rotation = f.rotation.map(|r| r.rotation).unwrap_or(0);
                            fr.seq = seq;
                            fr.arrived = Some(Instant::now());
                            if img.image.is_empty() {
                                fr.shm = shm.clone();
                                fr.inline = None;
                            } else {
                                fr.inline = Some(img.image);
                                fr.shm = None;
                            }
                        }
                        shared.frames.fetch_add(1, Ordering::Relaxed);
                        shared.ctx.request_repaint();
                    }
                    Ok(None) | Err(_) => {
                        failures += 1;
                        tokio::time::sleep(Duration::from_millis(250)).await;
                        break;
                    }
                }
            }
        }
    }
}

/// Nenhum pixel com conteúdo numa amostra de ~1000 pixels espalhados pelo quadro RGBA. A amostra
/// pega pixels inteiros: um passo em bytes múltiplo de 4 leria sempre o mesmo canal de cor.
pub(crate) fn zerado(bytes: &[u8]) -> bool {
    let pixels = bytes.len() / 4;
    bytes.as_chunks::<4>().0.iter().step_by((pixels / 1024).max(1)).all(|p| *p == [0, 0, 0, 0])
}

async fn boot_task(ch: Channel, shared: Arc<Shared>, sdk: Sdk, avd: Avd, running: Running, t0: Instant) {
    // Espera o Android terminar o boot.
    loop {
        match ch.status().await {
            Ok(st) if st.booted => break,
            Ok(_) => {}
            Err(_) => {
                if !engine::pid_alive(running.pid) {
                    shared.set_phase(Phase::Failed(format!("O engine encerrou durante o boot.\n\n{}", engine::log_tail(&avd, 12))));
                    return;
                }
            }
        }
        tokio::time::sleep(Duration::from_millis(40)).await;
    }
    shared.boot_ms.store(t0.elapsed().as_millis() as u64, Ordering::Relaxed);
    shared.set_phase(Phase::Ready);

    if let Ok(b) = ch.battery().await {
        *shared.battery.lock().unwrap() = Some(b);
    }

    // ADB: necessário para instalar apps, logcat, deep links etc.
    let adb = Adb::new(running.serial());
    if adb::ensure_server(&sdk).await.is_ok() && adb.wait_online(Duration::from_secs(90)).await.is_ok() {
        shared.adb_ready.store(true, Ordering::Relaxed);
        for port in UiPrefs::load(&avd).reverse_ports {
            let _ = adb.reverse(port, port).await;
        }
        refresh_reverse(&adb, &shared).await;
        shared.ctx.request_repaint();
    }

    // Vigia o processo: se o dispositivo desligar (pelo menu de energia, por exemplo), avisa a UI.
    loop {
        tokio::time::sleep(Duration::from_millis(500)).await;
        if !engine::pid_alive(running.pid) {
            shared.set_phase(Phase::Stopped);
            return;
        }
    }
}

async fn clipboard_task(ch: Channel, shared: Arc<Shared>) {
    loop {
        if let Ok(mut s) = ch.stream_clipboard().await {
            let mut first = true;
            while let Ok(Some(clip)) = s.next().await {
                // O primeiro item é o estado atual, não uma cópia nova.
                if first {
                    first = false;
                    continue;
                }
                if !clip.text.is_empty() {
                    *shared.clip_in.lock().unwrap() = Some(clip.text);
                    shared.ctx.request_repaint();
                }
            }
        }
        tokio::time::sleep(Duration::from_secs(2)).await;
    }
}

async fn screenshot(ch: &Channel, shared: &Shared, name: &str) -> Result<PathBuf> {
    let img = ch.screenshot(&proto::ImageFormat { format: proto::img::RGBA8888, ..Default::default() }).await?;
    let f = img.format.unwrap_or_default();
    let (w, h) = (f.width, f.height);
    if w == 0 || h == 0 || img.image.len() < (w * h * 4) as usize {
        return Err("o engine devolveu uma imagem vazia".into());
    }
    let dir = crate::plataforma::desktop_dir();
    let path = dir.join(format!("{} {}.png", name, timestamp()));
    let data = img.image.clone();
    let p2 = path.clone();
    tokio::task::spawn_blocking(move || save_png(&p2, w, h, &data)).await.map_err(|e| Error(e.to_string()))??;
    *shared.clip_image.lock().unwrap() = Some((w, h, img.image.to_vec()));
    shared.ctx.request_repaint();
    Ok(path)
}

async fn refresh_reverse(adb: &Adb, shared: &Shared) {
    if let Ok(list) = adb.reverse_list().await {
        *shared.reverse.lock().unwrap() = list;
        shared.ctx.request_repaint();
    }
}

async fn refresh_apps(adb: &Adb, shared: &Shared) {
    match adb.shell("pm list packages -3").await {
        Ok(out) => {
            let mut apps: Vec<AppInfo> =
                out.lines().filter_map(|l| l.trim().strip_prefix("package:")).map(|p| AppInfo { package: p.to_string() }).collect();
            apps.sort_by(|a, b| a.package.cmp(&b.package));
            *shared.apps.lock().unwrap() = apps;
            shared.ctx.request_repaint();
        }
        Err(e) => shared.toast_err(format!("Não foi possível listar apps: {e}")),
    }
}

/// Acompanha os PIDs de um pacote (o app reinicia a cada instalação, então o PID muda).
async fn watch_pids(adb: Adb, shared: Arc<Shared>, pkg: String) {
    let cmd = format!("pidof {}", adb::sh_quote(&pkg));
    loop {
        if let Ok(out) = adb.shell(&cmd).await {
            let pids: Vec<u32> = out.split_whitespace().filter_map(|p| p.parse().ok()).collect();
            let mut cur = shared.log_pids.lock().unwrap();
            if cur.as_ref() != Some(&pids) {
                *cur = Some(pids);
                drop(cur);
                shared.ctx.request_repaint();
            }
        }
        tokio::time::sleep(Duration::from_millis(1500)).await;
    }
}

/// Lê o logcat continuamente (formato threadtime) para o buffer circular.
async fn logcat(adb: Adb, shared: Arc<Shared>) {
    loop {
        if let Ok(stream) = adb.open("shell:logcat -v threadtime -T 400").await {
            let mut lines = BufReader::with_capacity(64 * 1024, stream).lines();
            let mut dirty = false;
            loop {
                // Redesenha no máximo a cada ~120 ms, e sempre depois da última linha de uma rajada.
                match tokio::time::timeout(Duration::from_millis(120), lines.next_line()).await {
                    Ok(Ok(Some(line))) => {
                        if let Some(l) = parse_logcat(&line) {
                            let mut buf = shared.logcat.lock().unwrap();
                            buf.push_back(l);
                            while buf.len() > LOGCAT_MAX {
                                buf.pop_front();
                            }
                            dirty = true;
                        }
                    }
                    Ok(_) => break,
                    Err(_) => {
                        if dirty {
                            dirty = false;
                            shared.ctx.request_repaint();
                        }
                    }
                }
            }
        }
        tokio::time::sleep(Duration::from_secs(1)).await;
    }
}

/// `12-09 00:55:01.123  1234  5678 I Tag     : mensagem`
fn parse_logcat(line: &str) -> Option<LogLine> {
    let line = line.trim_end_matches('\r');
    // As colunas são alinhadas com vários espaços, então separa na mão.
    let mut rest = line;
    let mut cols: [&str; 5] = [""; 5];
    for c in cols.iter_mut() {
        rest = rest.trim_start();
        let end = rest.find(char::is_whitespace)?;
        *c = &rest[..end];
        rest = &rest[end..];
    }
    let rest = rest.trim_start();
    let (tag, msg) = rest.split_once(": ").unwrap_or((rest.trim_end_matches(':'), ""));
    Some(LogLine {
        time: cols[1].to_string(),
        pid: cols[2].parse().ok()?,
        level: cols[4].chars().next()?,
        tag: tag.trim().to_string(),
        msg: msg.to_string(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quadro_zerado_so_quando_nao_ha_conteudo() {
        assert!(zerado(&vec![0u8; 1080 * 2424 * 4]));
        assert!(zerado(&[]));
        // Tela preta do Android: RGB zero, alfa 255.
        let preta: Vec<u8> = (0..64 * 64).flat_map(|_| [0, 0, 0, 255]).collect();
        assert!(!zerado(&preta));
        // Só azul, numa tela do tamanho de um Pixel 9.
        let azul: Vec<u8> = (0..1080 * 2424).flat_map(|_| [0, 0, 200, 0]).collect();
        assert!(!zerado(&azul));
    }

    #[test]
    fn logcat_threadtime_separa_as_colunas() {
        let l = parse_logcat("12-09 00:55:01.123  1234  5678 I ActivityManager: Start proc 4321: com.exemplo\r").unwrap();
        assert_eq!(l.time, "00:55:01.123");
        assert_eq!(l.pid, 1234);
        assert_eq!(l.level, 'I');
        assert_eq!(l.tag, "ActivityManager");
        assert_eq!(l.msg, "Start proc 4321: com.exemplo");
    }

    #[test]
    fn logcat_tag_com_espacos_de_alinhamento() {
        let l = parse_logcat("12-09 10:41:07.307  1059  1100 D SatelliteController : satellite is disabled").unwrap();
        assert_eq!(l.tag, "SatelliteController");
        assert_eq!(l.level, 'D');
        assert_eq!(l.msg, "satellite is disabled");
    }

    #[test]
    fn logcat_ignora_linhas_que_nao_sao_registros() {
        assert!(parse_logcat("--------- beginning of main").is_none());
        assert!(parse_logcat("").is_none());
    }

    #[test]
    fn latencia_calcula_percentis_em_ms() {
        let mut l = Latency::default();
        assert!(l.summary().is_none());
        for us in 1..=100 {
            l.push(us * 100, 0);
        }
        l.push(50_000, 2);
        let (p50, p95, max) = l.summary().unwrap();
        assert!((5.0..=5.2).contains(&p50), "p50 = {p50}");
        assert!((9.4..=9.7).contains(&p95), "p95 = {p95}");
        assert_eq!(max, 50.0);
        assert_eq!(l.skipped, 2);
        assert_eq!(l.shown, 101);
        l.reset();
        assert!(l.summary().is_none());
    }

    #[test]
    fn latencia_guarda_so_as_ultimas_600_amostras() {
        let mut l = Latency::default();
        l.push(1_000_000, 0);
        for _ in 0..600 {
            l.push(1000, 0);
        }
        assert_eq!(l.summary().unwrap().2, 1.0);
    }
}
