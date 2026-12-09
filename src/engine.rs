//! Ciclo de vida do engine de virtualização (headless): iniciar, descobrir, parar.
//!
//! O engine é o hipervisor + GPU virtual do pacote "emulator" do SDK, executado sem a interface
//! Qt (`-no-window`). O Rabbit Droid conversa com ele por gRPC e mostra a tela na própria janela.

use crate::avd::Avd;
use crate::bail;
use crate::error::{Ctx, Result};
use crate::ini::Ini;
use crate::plataforma;
use crate::sdk::Sdk;
use std::fs;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

#[derive(Clone, Debug, PartialEq)]
pub struct LaunchOptions {
    /// Ignora o snapshot de quick boot e faz um boot completo.
    pub cold_boot: bool,
    /// Apaga os dados do usuário antes de iniciar.
    pub wipe_data: bool,
    /// Áudio do dispositivo. Desligado economiza CPU no host mesmo com o aparelho ocioso.
    pub audio: bool,
    /// Câmeras emuladas.
    pub camera: bool,
    /// Salvar snapshot ao desligar (quick boot na próxima abertura).
    pub save_snapshot: bool,
    /// Sobrescreve a RAM do AVD (MB).
    pub memory_mb: Option<u32>,
    /// Sobrescreve o número de núcleos do AVD.
    pub cores: Option<u32>,
    /// Modo de GPU do engine (`host`, `auto`, `swiftshader_indirect`...). Sem valor, usa o padrão do sistema.
    pub gpu: Option<String>,
    /// Argumentos extras repassados ao engine.
    pub extra: Vec<String>,
}

impl Default for LaunchOptions {
    fn default() -> Self {
        LaunchOptions {
            cold_boot: false,
            wipe_data: false,
            audio: false,
            camera: false,
            save_snapshot: true,
            memory_mb: None,
            cores: None,
            gpu: None,
            extra: Vec::new(),
        }
    }
}

impl LaunchOptions {
    /// Carrega as preferências salvas para o AVD (`rabbit-droid.ini` dentro da pasta dele).
    pub fn load(avd: &Avd) -> Self {
        let mut o = LaunchOptions::default();
        if let Ok(p) = Ini::load(&avd.prefs_path()) {
            o.audio = p.get_bool("audio").unwrap_or(o.audio);
            o.camera = p.get_bool("camera").unwrap_or(o.camera);
            o.save_snapshot = p.get_bool("save_snapshot").unwrap_or(o.save_snapshot);
            o.memory_mb = p.get_u32("memory_mb").filter(|v| *v >= 512);
            o.cores = p.get_u32("cores").filter(|v| *v >= 1);
            o.gpu = p.get("gpu").filter(|g| !g.is_empty()).map(str::to_string);
            if let Some(extra) = p.get("extra_args") {
                o.extra = extra.split_whitespace().map(str::to_string).collect();
            }
        }
        o
    }

    pub fn save(&self, avd: &Avd) -> Result<()> {
        let mut p = Ini::load(&avd.prefs_path()).unwrap_or_default();
        let yn = |b: bool| if b { "yes" } else { "no" };
        p.set("audio", yn(self.audio));
        p.set("camera", yn(self.camera));
        p.set("save_snapshot", yn(self.save_snapshot));
        match self.memory_mb {
            Some(v) => p.set("memory_mb", v.to_string()),
            None => p.remove("memory_mb"),
        }
        match self.cores {
            Some(v) => p.set("cores", v.to_string()),
            None => p.remove("cores"),
        }
        match &self.gpu {
            Some(g) => p.set("gpu", g.as_str()),
            None => p.remove("gpu"),
        }
        if self.extra.is_empty() {
            p.remove("extra_args");
        } else {
            p.set("extra_args", self.extra.join(" "));
        }
        p.save(&avd.prefs_path()).ctx("ao salvar preferências")
    }
}

/// Uma instância do engine em execução, como descrita no arquivo de descoberta.
#[derive(Clone, Debug)]
pub struct Running {
    pub pid: i32,
    /// Identificador do AVD (o mesmo usado em `-avd`).
    pub avd_id: String,
    /// Nome de exibição do AVD.
    pub avd_name: String,
    pub avd_dir: PathBuf,
    pub console_port: u16,
    pub grpc_port: u16,
    pub grpc_token: Option<String>,
    /// Presente quando o engine exige JWT (instâncias abertas pelo Android Studio).
    pub grpc_jwks: Option<String>,
}

impl Running {
    pub fn serial(&self) -> String {
        format!("emulator-{}", self.console_port)
    }
    /// Esta instância é do AVD dado?
    pub fn is(&self, avd: &Avd) -> bool {
        self.avd_id == avd.name
            || avd.config.get("AvdId").is_some_and(|id| id == self.avd_id)
            || (!self.avd_dir.as_os_str().is_empty() && self.avd_dir == avd.dir)
    }
    /// O Rabbit Droid só controla instâncias com gRPC acessível por token (ou sem autenticação).
    pub fn controllable(&self) -> bool {
        self.grpc_port != 0 && (self.grpc_token.is_some() || self.grpc_jwks.is_none())
    }
}

pub fn logs_dir() -> PathBuf {
    plataforma::logs_dir()
}

pub fn log_path(avd: &Avd) -> PathBuf {
    logs_dir().join(format!("{}.log", avd.name))
}

pub fn pid_alive(pid: i32) -> bool {
    plataforma::pid_alive(pid)
}

fn parse_discovery(pid: i32, ini: &Ini) -> Option<Running> {
    Some(Running {
        pid,
        avd_id: ini.get("avd.id").or_else(|| ini.get("avd.name"))?.to_string(),
        avd_name: ini.get("avd.name").or_else(|| ini.get("avd.id"))?.to_string(),
        avd_dir: PathBuf::from(ini.get_or("avd.dir", "")),
        console_port: ini.get("port.serial")?.parse().ok()?,
        grpc_port: ini.get("grpc.port").and_then(|v| v.parse().ok()).unwrap_or(0),
        grpc_token: ini.get("grpc.token").filter(|t| !t.is_empty()).map(str::to_string),
        grpc_jwks: ini.get("grpc.jwks").filter(|t| !t.is_empty()).map(str::to_string),
    })
}

fn read_discovery(pid: i32) -> Option<Running> {
    plataforma::discovery_dirs().iter().find_map(|d| {
        let ini = Ini::load(&d.join(format!("pid_{pid}.ini"))).ok()?;
        parse_discovery(pid, &ini)
    })
}

/// Todas as instâncias vivas, inclusive as abertas por outras ferramentas.
pub fn running_instances() -> Vec<Running> {
    let mut out: Vec<Running> = Vec::new();
    let entries = plataforma::discovery_dirs().into_iter().filter_map(|d| fs::read_dir(d).ok()).flat_map(|rd| rd.flatten());
    for e in entries {
        let name = e.file_name().to_string_lossy().into_owned();
        let Some(pid) = name.strip_prefix("pid_").and_then(|s| s.strip_suffix(".ini")).and_then(|s| s.parse::<i32>().ok()) else {
            continue;
        };
        if !pid_alive(pid) {
            continue;
        }
        if out.iter().any(|r| r.pid == pid) {
            continue;
        }
        if let Some(r) = read_discovery(pid) {
            out.push(r);
        }
    }
    out
}

pub fn find_running(avd: &Avd) -> Option<Running> {
    running_instances().into_iter().find(|r| r.is(avd))
}

fn free_port() -> Result<u16> {
    let l = std::net::TcpListener::bind(("127.0.0.1", 0)).ctx("ao reservar porta")?;
    Ok(l.local_addr().ctx("ao ler porta")?.port())
}

pub fn build_args(avd: &Avd, o: &LaunchOptions, grpc_port: u16) -> Vec<String> {
    let mut a: Vec<String> = vec![
        "-avd".into(),
        avd.name.clone(),
        // Sem janela Qt: é o binário headless que roda, bem mais leve.
        "-no-window".into(),
        "-grpc".into(),
        grpc_port.to_string(),
        "-grpc-use-token".into(),
        "-no-boot-anim".into(),
        "-gpu".into(),
        o.gpu.clone().unwrap_or_else(|| plataforma::default_gpu().to_string()),
    ];
    if !o.audio {
        a.push("-no-audio".into());
    }
    if !o.camera {
        a.extend(["-camera-back", "none", "-camera-front", "none"].map(String::from));
    }
    if o.cold_boot {
        a.push("-no-snapshot-load".into());
    }
    if !o.save_snapshot {
        a.push("-no-snapshot-save".into());
    }
    if o.wipe_data {
        a.push("-wipe-data".into());
    }
    if let Some(m) = o.memory_mb {
        a.extend(["-memory".to_string(), m.to_string()]);
    }
    if let Some(c) = o.cores {
        a.extend(["-cores".to_string(), c.to_string()]);
    }
    a.extend(o.extra.iter().cloned());
    a
}

/// Inicia o engine em segundo plano e devolve o PID. O processo fica independente do Rabbit Droid:
/// fechar a janela não derruba o dispositivo a menos que isso seja pedido.
pub fn launch(sdk: &Sdk, avd: &Avd, o: &LaunchOptions) -> Result<i32> {
    if let Some(r) = find_running(avd) {
        bail!("\"{}\" já está em execução (pid {})", avd.display_name(), r.pid);
    }
    fs::create_dir_all(logs_dir()).ctx("ao criar pasta de logs")?;
    let log = fs::File::create(log_path(avd)).ctx("ao criar log do engine")?;
    let grpc_port = free_port()?;

    let mut cmd = Command::new(sdk.emulator_bin());
    cmd.args(build_args(avd, o, grpc_port))
        .env("ANDROID_SDK_ROOT", &sdk.root)
        .env("ANDROID_HOME", &sdk.root)
        .stdin(Stdio::null())
        .stdout(log.try_clone().ctx("ao duplicar log")?)
        .stderr(log);
    plataforma::detach(&mut cmd);
    let mut child = cmd.spawn().ctx("ao iniciar o engine")?;
    let pid = child.id() as i32;
    // Recolhe o status de saída para não deixar zumbi enquanto o Rabbit Droid estiver aberto.
    std::thread::Builder::new()
        .name("engine-wait".into())
        .spawn(move || {
            let _ = child.wait();
        })
        .ok();
    Ok(pid)
}

/// Quanto esperar o engine publicar as portas. Costuma levar menos de 1 s; na primeira abertura,
/// num disco lento (comum no Windows), criar a partição de dados de vários GB leva bem mais.
pub const DISCOVERY_TIMEOUT: Duration = Duration::from_secs(120);

/// Espera o engine publicar o arquivo de descoberta (portas e token).
///
/// No macOS e no Linux o `emulator` vira o próprio engine (mesmo PID). No Windows ele abre o
/// engine como outro processo, então a instância também é procurada pelo AVD.
pub fn wait_discovery(pid: i32, avd: &Avd, timeout: Duration) -> Result<Running> {
    let start = Instant::now();
    let mut gone_since: Option<Instant> = None;
    loop {
        let found = read_discovery(pid).or_else(|| find_running(avd)).filter(|r| r.grpc_port != 0);
        if let Some(r) = found {
            return Ok(r);
        }
        if !pid_alive(pid) {
            let since = *gone_since.get_or_insert_with(Instant::now);
            let grace = if cfg!(windows) { Duration::from_secs(10) } else { Duration::ZERO };
            if since.elapsed() >= grace {
                bail!("o engine encerrou durante a inicialização");
            }
        }
        if start.elapsed() > timeout {
            bail!("o engine não publicou as portas a tempo");
        }
        std::thread::sleep(Duration::from_millis(15));
    }
}

/// Últimas linhas do log do engine, para diagnosticar falhas de inicialização.
pub fn log_tail(avd: &Avd, max_lines: usize) -> String {
    let text = fs::read(log_path(avd)).map(|b| String::from_utf8_lossy(&b).into_owned()).unwrap_or_default();
    let lines: Vec<&str> = text.lines().filter(|l| !l.trim().is_empty()).collect();
    let from = lines.len().saturating_sub(max_lines);
    lines[from..].join("\n")
}

/// Encerra à força (último recurso, quando o desligamento limpo via gRPC falha).
pub fn terminate(pid: i32) {
    plataforma::terminate(pid);
}

pub fn force_kill(pid: i32) {
    plataforma::force_kill(pid);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn avd(name: &str, config: &str) -> Avd {
        Avd {
            name: name.into(),
            ini_path: PathBuf::from(format!("/avd/{name}.ini")),
            dir: PathBuf::from(format!("/avd/{name}.avd")),
            config: Ini::parse(config),
        }
    }

    fn descoberta(texto: &str) -> Option<Running> {
        parse_discovery(4242, &Ini::parse(texto))
    }

    #[test]
    fn descoberta_le_portas_e_token() {
        let r = descoberta(
            "avd.id=Meu_Pixel\navd.name=Meu Pixel\navd.dir=/avd/Meu_Pixel.avd\nport.serial=5554\ngrpc.port=8554\ngrpc.token=abc\n",
        )
        .unwrap();
        assert_eq!(r.pid, 4242);
        assert_eq!(r.serial(), "emulator-5554");
        assert_eq!(r.grpc_port, 8554);
        assert_eq!(r.grpc_token.as_deref(), Some("abc"));
        assert!(r.controllable());
    }

    #[test]
    fn instancia_com_jwt_nao_e_controlavel() {
        let r = descoberta("avd.name=Pixel\nport.serial=5556\ngrpc.port=8556\ngrpc.jwks=/tmp/jwks\n").unwrap();
        assert_eq!(r.avd_id, "Pixel");
        assert!(!r.controllable());
    }

    #[test]
    fn descoberta_sem_porta_serial_e_ignorada() {
        assert!(descoberta("avd.id=Pixel\ngrpc.port=8554\n").is_none());
    }

    #[test]
    fn instancia_e_reconhecida_por_id_avdid_ou_pasta() {
        let r = descoberta("avd.id=Outro_Nome\navd.dir=/avd/Meu_Pixel.avd\nport.serial=5554\n").unwrap();
        assert!(r.is(&avd("Meu_Pixel", "")));
        let r = descoberta("avd.id=Meu_Pixel\nport.serial=5554\n").unwrap();
        assert!(r.is(&avd("Meu_Pixel", "")));
        let r = descoberta("avd.id=id_interno\nport.serial=5554\n").unwrap();
        assert!(r.is(&avd("Meu_Pixel", "AvdId=id_interno\n")));
        assert!(!r.is(&avd("Outro", "")));
    }

    #[test]
    fn argumentos_padrao_rodam_headless_e_economicos() {
        let a = build_args(&avd("Meu_Pixel", ""), &LaunchOptions::default(), 8554);
        let s = a.join(" ");
        assert!(s.starts_with("-avd Meu_Pixel -no-window -grpc 8554 -grpc-use-token"));
        assert!(s.contains("-no-audio"));
        assert!(s.contains(&format!("-gpu {}", plataforma::default_gpu())));
        assert!(s.contains("-camera-back none -camera-front none"));
        assert!(!s.contains("-no-snapshot-load"));
        assert!(!s.contains("-no-snapshot-save"));
        assert!(!s.contains("-wipe-data"));
    }

    #[test]
    fn argumentos_refletem_as_opcoes() {
        let o = LaunchOptions {
            cold_boot: true,
            wipe_data: true,
            audio: true,
            camera: true,
            save_snapshot: false,
            memory_mb: Some(3072),
            cores: Some(4),
            gpu: Some("swiftshader_indirect".into()),
            extra: vec!["-feature".into(), "-Vulkan".into()],
        };
        let s = build_args(&avd("Meu_Pixel", ""), &o, 8554).join(" ");
        assert!(!s.contains("-no-audio"));
        assert!(!s.contains("-camera-back"));
        assert!(s.contains("-no-snapshot-load"));
        assert!(s.contains("-no-snapshot-save"));
        assert!(s.contains("-wipe-data"));
        assert!(s.contains("-memory 3072"));
        assert!(s.contains("-cores 4"));
        assert!(s.contains("-gpu swiftshader_indirect"));
        assert!(s.ends_with("-feature -Vulkan"));
    }
}
