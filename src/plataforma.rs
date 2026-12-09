//! O que muda entre macOS, Linux e Windows: pastas, processos e pequenos utilitários do sistema.
//!
//! O resto do Rabbit Droid chama só estas funções e não precisa saber em que sistema está.

use std::path::{Path, PathBuf};
use std::process::Command;

/// Nome do sistema para mensagens ("macOS", "Linux", "Windows").
pub const SISTEMA: &str = if cfg!(target_os = "macos") {
    "macOS"
} else if cfg!(windows) {
    "Windows"
} else {
    "Linux"
};

/// Como o sistema chama o gerenciador de arquivos e a área de trabalho, para os textos da interface.
pub const GERENCIADOR_ARQUIVOS: &str = if cfg!(target_os = "macos") {
    "Finder"
} else if cfg!(windows) {
    "Explorador de Arquivos"
} else {
    "gerenciador de arquivos"
};
pub const NOME_MESA: &str = if cfg!(target_os = "macos") { "Mesa" } else { "Área de Trabalho" };
/// O app do sistema que mostra memória e CPU de cada processo.
pub const MONITOR_SISTEMA: &str = if cfg!(target_os = "macos") {
    "Monitor de Atividade"
} else if cfg!(windows) {
    "Gerenciador de Tarefas"
} else {
    "monitor do sistema"
};

/// Fontes do sistema com setas e símbolos de teclado, que as fontes embutidas do egui não têm.
pub fn symbol_fonts() -> Vec<PathBuf> {
    #[cfg(target_os = "macos")]
    {
        vec![PathBuf::from("/System/Library/Fonts/Apple Symbols.ttf")]
    }
    #[cfg(windows)]
    {
        let windir = env_path("WINDIR").unwrap_or_else(|| PathBuf::from("C:\\Windows"));
        vec![windir.join("Fonts").join("seguisym.ttf"), windir.join("Fonts").join("segoeui.ttf")]
    }
    #[cfg(not(any(target_os = "macos", windows)))]
    {
        [
            "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",
            "/usr/share/fonts/dejavu-sans-fonts/DejaVuSans.ttf",
            "/usr/share/fonts/TTF/DejaVuSans.ttf",
            "/usr/share/fonts/truetype/noto/NotoSansSymbols2-Regular.ttf",
            "/usr/share/fonts/noto/NotoSansSymbols2-Regular.ttf",
        ]
        .into_iter()
        .map(PathBuf::from)
        .collect()
    }
}

/// Extensão dos executáveis do SDK (`emulator.exe`, `adb.exe` no Windows).
pub const EXE: &str = if cfg!(windows) { ".exe" } else { "" };

fn env_path(var: &str) -> Option<PathBuf> {
    std::env::var_os(var).filter(|v| !v.is_empty()).map(PathBuf::from)
}

pub fn home_dir() -> PathBuf {
    let var = if cfg!(windows) { "USERPROFILE" } else { "HOME" };
    env_path(var).unwrap_or_else(|| PathBuf::from(if cfg!(windows) { "C:\\" } else { "/" }))
}

/// `%LOCALAPPDATA%` no Windows.
#[cfg(windows)]
fn local_app_data() -> PathBuf {
    env_path("LOCALAPPDATA").unwrap_or_else(|| home_dir().join("AppData").join("Local"))
}

/// Onde procurar o Android SDK quando `ANDROID_HOME` não está definido.
pub fn sdk_candidates() -> Vec<PathBuf> {
    #[cfg(target_os = "macos")]
    {
        vec![
            home_dir().join("Library/Android/sdk"),
            PathBuf::from("/opt/homebrew/share/android-commandlinetools"),
            PathBuf::from("/usr/local/share/android-commandlinetools"),
        ]
    }
    #[cfg(windows)]
    {
        let mut v = vec![local_app_data().join("Android").join("Sdk"), PathBuf::from("C:\\Android\\android-sdk")];
        if let Some(pf) = env_path("ProgramFiles(x86)") {
            v.push(pf.join("Android").join("android-sdk"));
        }
        v
    }
    #[cfg(not(any(target_os = "macos", windows)))]
    {
        vec![
            home_dir().join("Android/Sdk"),
            home_dir().join("Android/sdk"),
            PathBuf::from("/usr/lib/android-sdk"),
            PathBuf::from("/opt/android-sdk"),
            PathBuf::from("/usr/local/lib/android/sdk"),
        ]
    }
}

/// Pastas onde o engine publica `pid_<pid>.ini` com as portas de cada instância.
/// São as mesmas que o Android Studio lê; no Linux há mais de um lugar possível.
pub fn discovery_dirs() -> Vec<PathBuf> {
    #[cfg(target_os = "macos")]
    {
        vec![home_dir().join("Library/Caches/TemporaryItems/avd/running")]
    }
    #[cfg(windows)]
    {
        let mut v = vec![local_app_data().join("Temp").join("avd").join("running")];
        let tmp = std::env::temp_dir().join("avd").join("running");
        if !v.contains(&tmp) {
            v.push(tmp);
        }
        v
    }
    #[cfg(not(any(target_os = "macos", windows)))]
    {
        let mut v = Vec::new();
        if let Some(x) = env_path("XDG_RUNTIME_DIR") {
            v.push(x.join("avd/running"));
        }
        let uid = unsafe { libc::getuid() };
        let run_user = PathBuf::from(format!("/run/user/{uid}/avd/running"));
        if !v.contains(&run_user) {
            v.push(run_user);
        }
        let user = std::env::var("USER").unwrap_or_default();
        v.push(std::env::temp_dir().join(format!("android-{user}/avd/running")));
        v.push(std::env::temp_dir().join("avd/running"));
        v
    }
}

/// Pasta dos logs do engine.
pub fn logs_dir() -> PathBuf {
    #[cfg(target_os = "macos")]
    {
        home_dir().join("Library/Logs/Rabbit Droid")
    }
    #[cfg(windows)]
    {
        local_app_data().join("Rabbit Droid").join("Logs")
    }
    #[cfg(not(any(target_os = "macos", windows)))]
    {
        env_path("XDG_STATE_HOME").unwrap_or_else(|| home_dir().join(".local/state")).join("rabbit-droid/logs")
    }
}

/// Onde salvar as capturas de tela: a Mesa, ou a pasta pessoal se ela não existir.
pub fn desktop_dir() -> PathBuf {
    let home = home_dir();
    #[cfg(not(any(target_os = "macos", windows)))]
    {
        // O nome da pasta depende do idioma ("Área de Trabalho" em português).
        if let Some(d) = xdg_user_dir("XDG_DESKTOP_DIR", &home)
            && d.is_dir()
        {
            return d;
        }
    }
    #[cfg(windows)]
    {
        if let Some(od) = env_path("OneDrive") {
            let d = od.join("Desktop");
            if d.is_dir() {
                return d;
            }
        }
    }
    let d = home.join("Desktop");
    if d.is_dir() { d } else { home }
}

/// Lê uma pasta de `~/.config/user-dirs.dirs` (formato `XDG_DESKTOP_DIR="$HOME/Desktop"`).
#[cfg(not(any(target_os = "macos", windows)))]
fn xdg_user_dir(key: &str, home: &Path) -> Option<PathBuf> {
    let cfg = env_path("XDG_CONFIG_HOME").unwrap_or_else(|| home.join(".config"));
    let text = std::fs::read_to_string(cfg.join("user-dirs.dirs")).ok()?;
    parse_user_dirs(&text, key, home)
}

#[cfg(any(test, not(any(target_os = "macos", windows))))]
fn parse_user_dirs(text: &str, key: &str, home: &Path) -> Option<PathBuf> {
    let line = text.lines().map(str::trim).find(|l| l.starts_with(key) && l[key.len()..].trim_start().starts_with('='))?;
    let value = line.split_once('=')?.1.trim().trim_matches('"');
    let home_s = home.to_string_lossy();
    let value = value.replace("$HOME", &home_s);
    Some(PathBuf::from(value))
}

/// Abre um arquivo ou pasta no aplicativo padrão do sistema.
pub fn open_path(p: &Path) {
    let program = if cfg!(target_os = "macos") {
        "/usr/bin/open"
    } else if cfg!(windows) {
        "explorer.exe"
    } else {
        "xdg-open"
    };
    let _ = Command::new(program).arg(p).spawn();
}

/// Ajustes do processo, feitos uma vez ao iniciar.
///
/// No Windows, um processo filho herda todos os handles herdáveis do pai, inclusive os pipes de
/// saída do terminal. O servidor do adb e o engine seguem rodando depois que o Rabbit Droid fecha
/// e manteriam esses pipes abertos: `$x = rabbit-droid shell ...` no PowerShell nunca terminaria.
/// Um filho que precisa da saída recebe a sua própria cópia (`Stdio::inherit` duplica o handle).
pub fn preparar_processo() {
    #[cfg(windows)]
    unsafe {
        use windows_sys::Win32::Foundation::{HANDLE_FLAG_INHERIT, INVALID_HANDLE_VALUE, SetHandleInformation};
        use windows_sys::Win32::System::Console::{GetStdHandle, STD_ERROR_HANDLE, STD_INPUT_HANDLE, STD_OUTPUT_HANDLE};
        for id in [STD_INPUT_HANDLE, STD_OUTPUT_HANDLE, STD_ERROR_HANDLE] {
            let h = GetStdHandle(id);
            if !h.is_null() && h != INVALID_HANDLE_VALUE {
                SetHandleInformation(h, HANDLE_FLAG_INHERIT, 0);
            }
        }
    }
}

/// Prepara um processo filho para seguir vivo e sem janela de console depois que o Rabbit Droid fechar.
pub fn detach(cmd: &mut Command) {
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        cmd.process_group(0);
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        use windows_sys::Win32::System::Threading::{CREATE_NEW_PROCESS_GROUP, CREATE_NO_WINDOW};
        cmd.creation_flags(CREATE_NEW_PROCESS_GROUP | CREATE_NO_WINDOW);
    }
}

/// Evita que um comando auxiliar (adb, verificação de aceleração) abra uma janela de console no Windows.
pub fn no_console(cmd: &mut Command) {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(windows_sys::Win32::System::Threading::CREATE_NO_WINDOW);
    }
    #[cfg(not(windows))]
    let _ = cmd;
}

pub fn pid_alive(pid: i32) -> bool {
    #[cfg(unix)]
    {
        // kill(pid, 0) retorna 0 se o processo existe e é nosso; EPERM também indica que existe.
        let r = unsafe { libc::kill(pid, 0) };
        r == 0 || std::io::Error::last_os_error().raw_os_error() == Some(libc::EPERM)
    }
    #[cfg(windows)]
    {
        use windows_sys::Win32::Foundation::{CloseHandle, STILL_ACTIVE};
        use windows_sys::Win32::System::Threading::{GetExitCodeProcess, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION};
        unsafe {
            let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid as u32);
            if h.is_null() {
                return false;
            }
            let mut code = 0u32;
            let ok = GetExitCodeProcess(h, &mut code) != 0;
            CloseHandle(h);
            ok && code == STILL_ACTIVE as u32
        }
    }
}

/// Pede para o processo encerrar. No Windows não há sinal equivalente ao SIGTERM: encerra direto.
pub fn terminate(pid: i32) {
    #[cfg(unix)]
    unsafe {
        libc::kill(pid, libc::SIGTERM);
    }
    #[cfg(windows)]
    force_kill(pid);
}

pub fn force_kill(pid: i32) {
    #[cfg(unix)]
    unsafe {
        libc::kill(pid, libc::SIGKILL);
    }
    #[cfg(windows)]
    {
        use windows_sys::Win32::Foundation::CloseHandle;
        use windows_sys::Win32::System::Threading::{OpenProcess, PROCESS_TERMINATE, TerminateProcess};
        unsafe {
            let h = OpenProcess(PROCESS_TERMINATE, 0, pid as u32);
            if !h.is_null() {
                TerminateProcess(h, 1);
                CloseHandle(h);
            }
        }
    }
}

/// Data e hora locais no formato `2026-12-09 10.41.07`, usado no nome das capturas.
pub fn local_timestamp() -> String {
    #[cfg(unix)]
    unsafe {
        let t = libc::time(std::ptr::null_mut());
        let mut tm: libc::tm = std::mem::zeroed();
        libc::localtime_r(&t, &mut tm);
        format!("{:04}-{:02}-{:02} {:02}.{:02}.{:02}", tm.tm_year + 1900, tm.tm_mon + 1, tm.tm_mday, tm.tm_hour, tm.tm_min, tm.tm_sec)
    }
    #[cfg(windows)]
    unsafe {
        let mut st: windows_sys::Win32::Foundation::SYSTEMTIME = std::mem::zeroed();
        windows_sys::Win32::System::SystemInformation::GetLocalTime(&mut st);
        format!("{:04}-{:02}-{:02} {:02}.{:02}.{:02}", st.wYear, st.wMonth, st.wDay, st.wHour, st.wMinute, st.wSecond)
    }
}

/// ABIs de imagem de sistema que o engine consegue rodar neste computador.
pub fn host_abis() -> &'static [&'static str] {
    if cfg!(target_arch = "aarch64") { &["arm64-v8a"] } else { &["x86_64", "x86"] }
}

/// Pasta do engine dentro do SDK para este sistema (`emulator/qemu/<pasta>`).
pub fn qemu_dir() -> &'static str {
    match (cfg!(target_os = "macos"), cfg!(windows), cfg!(target_arch = "aarch64")) {
        (true, _, true) => "darwin-aarch64",
        (true, _, false) => "darwin-x86_64",
        (_, true, _) => "windows-x86_64",
        (_, _, true) => "linux-aarch64",
        _ => "linux-x86_64",
    }
}

/// Modo de GPU padrão do engine. No macOS a GPU do Mac é sempre usada; nos outros sistemas o
/// engine escolhe sozinho e cai para renderização por software quando não há GPU utilizável.
pub fn default_gpu() -> &'static str {
    if cfg!(target_os = "macos") { "host" } else { "auto" }
}

/// Verifica a aceleração de hardware da máquina virtual. Devolve se está disponível e uma descrição.
pub fn accel_check(emulator: &Path) -> (bool, String) {
    #[cfg(target_os = "macos")]
    {
        let _ = emulator;
        let out = Command::new("/usr/sbin/sysctl").args(["-n", "kern.hv_support"]).output();
        let ok = out.map(|o| String::from_utf8_lossy(&o.stdout).trim() == "1").unwrap_or(false);
        (
            ok,
            if ok {
                "disponível (Hypervisor.framework)".into()
            } else {
                "indisponível: este Mac não oferece Hypervisor.framework".into()
            },
        )
    }
    #[cfg(not(target_os = "macos"))]
    {
        // O próprio engine sabe testar KVM (Linux) e WHPX/AEHD (Windows).
        let mut cmd = Command::new(emulator);
        cmd.arg("-accel-check");
        no_console(&mut cmd);
        match cmd.output() {
            Ok(o) => parse_accel_check(&String::from_utf8_lossy(&o.stdout), o.status.success()),
            Err(e) => (false, format!("não foi possível rodar o engine: {e}")),
        }
    }
}

/// Saída de `emulator -accel-check`: `accel:` / código / descrição / `accel`.
#[cfg(any(test, not(target_os = "macos")))]
fn parse_accel_check(out: &str, success: bool) -> (bool, String) {
    let lines: Vec<&str> = out.lines().map(str::trim).filter(|l| !l.is_empty()).collect();
    let start = lines.iter().position(|l| *l == "accel:");
    let (code, desc) = match start {
        Some(i) => (lines.get(i + 1).copied(), lines.get(i + 2).copied().filter(|l| *l != "accel")),
        None => (None, lines.last().copied()),
    };
    let ok = code.map(|c| c == "0").unwrap_or(success);
    let desc = desc.unwrap_or(if ok { "disponível" } else { "indisponível" }).to_string();
    (ok, desc)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accel_check_le_codigo_e_descricao() {
        let ok = "accel:\n0\nKVM (version 12) is installed and usable.\naccel\n";
        assert_eq!(parse_accel_check(ok, true), (true, "KVM (version 12) is installed and usable.".into()));
        let falha = "accel:\n8\n/dev/kvm is not found: VT disabled in BIOS or KVM kernel module not loaded\naccel\n";
        let (ok, desc) = parse_accel_check(falha, false);
        assert!(!ok);
        assert!(desc.starts_with("/dev/kvm is not found"));
        assert_eq!(parse_accel_check("", false), (false, "indisponível".into()));
    }

    #[test]
    fn user_dirs_expande_home() {
        let txt = "# comentário\nXDG_DESKTOP_DIR=\"$HOME/Área de Trabalho\"\nXDG_DOWNLOAD_DIR=\"$HOME/Downloads\"\n";
        let home = Path::new("/home/ana");
        assert_eq!(parse_user_dirs(txt, "XDG_DESKTOP_DIR", home), Some(PathBuf::from("/home/ana/Área de Trabalho")));
        assert_eq!(parse_user_dirs(txt, "XDG_MUSIC_DIR", home), None);
    }

    #[test]
    fn caminhos_ficam_dentro_da_pasta_pessoal_ou_do_sistema() {
        assert!(!sdk_candidates().is_empty());
        assert!(!discovery_dirs().is_empty());
        assert!(discovery_dirs().iter().all(|d| d.ends_with("avd/running") || d.ends_with("avd\\running")));
        assert!(logs_dir().is_absolute());
    }
}
