//! Gerenciamento de AVDs lendo e escrevendo os arquivos direto (sem o `avdmanager` em Java).

use crate::bail;
use crate::error::{Ctx, Result};
use crate::ini::{Ini, parse_size_mb};
use crate::sdk::{Sdk, SystemImage, home_dir};
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Clone, Debug)]
pub struct Avd {
    /// Nome usado em `-avd` (nome do arquivo .ini, sem extensão).
    pub name: String,
    pub ini_path: PathBuf,
    pub dir: PathBuf,
    pub config: Ini,
}

impl Avd {
    pub fn display_name(&self) -> String {
        self.config.get("avd.ini.displayname").map(str::to_string).unwrap_or_else(|| self.name.replace('_', " "))
    }
    pub fn width(&self) -> u32 {
        self.config.get_u32("hw.lcd.width").unwrap_or(1080)
    }
    pub fn height(&self) -> u32 {
        self.config.get_u32("hw.lcd.height").unwrap_or(1920)
    }
    pub fn density(&self) -> u32 {
        self.config.get_u32("hw.lcd.density").unwrap_or(420)
    }
    pub fn ram_mb(&self) -> u32 {
        self.config.get("hw.ramSize").and_then(parse_size_mb).unwrap_or(2048) as u32
    }
    pub fn cores(&self) -> u32 {
        self.config.get_u32("hw.cpu.ncore").unwrap_or(2)
    }
    pub fn sysdir(&self) -> &str {
        self.config.get_or("image.sysdir.1", "")
    }
    /// Nível de API da imagem, ex.: "36.1".
    pub fn api(&self) -> Option<&str> {
        self.sysdir().split('/').find_map(|p| p.strip_prefix("android-"))
    }
    /// Ex.: "Android 16".
    pub fn android_version(&self) -> Option<String> {
        android_version(self.api()?)
    }
    /// Nome curto do tipo de imagem: "Google Play", "Google APIs", "AOSP"…
    pub fn system_tag(&self) -> Option<String> {
        let ids = self.config.get("tag.ids").or(self.config.get("tag.id")).unwrap_or("");
        let principal = ids.split(',').find(|id| *id != "page_size_16kb").unwrap_or("");
        let nome = match principal {
            "google_apis_playstore" | "google_apis_playstore_ps16k" => "Google Play",
            "google_apis" | "google_apis_ps16k" => "Google APIs",
            "default" => "AOSP",
            "android-tv" | "google-tv" => "TV",
            "android-wear" | "wear" => "Wear OS",
            "android-automotive" | "android-automotive-playstore" => "Automotive",
            _ => return self.config.get("tag.display").filter(|t| !t.is_empty()).map(str::to_string),
        };
        Some(nome.to_string())
    }
    /// Imagem com páginas de memória de 16 KB (para testar apps nesse modo).
    pub fn page_16k(&self) -> bool {
        self.config.get("tag.ids").is_some_and(|ids| ids.contains("16k")) || self.sysdir().contains("16k")
    }
    /// Ex.: "API 36.1 · Google Play".
    pub fn api_label(&self) -> String {
        let api = self.api().unwrap_or("?").to_string();
        match self.config.get("tag.display") {
            Some(tag) if !tag.is_empty() => format!("API {api} · {tag}"),
            _ => format!("API {api}"),
        }
    }
    pub fn has_quickboot(&self) -> bool {
        self.dir.join("snapshots/default_boot/ram.bin").is_file() || self.dir.join("snapshots/default_boot/snapshot.pb").is_file()
    }
    pub fn config_path(&self) -> PathBuf {
        self.dir.join("config.ini")
    }
    pub fn save_config(&self) -> Result<()> {
        self.config.save(&self.config_path()).ctx("ao gravar config.ini")
    }
    /// Arquivo com as preferências do Rabbit Droid para este dispositivo.
    pub fn prefs_path(&self) -> PathBuf {
        self.dir.join("rabbit-droid.ini")
    }
}

/// Versão do Android de um nível de API ("36.1" → "Android 16"). Da API 29 à 31 a versão é a API
/// menos 19; depois do 12L (API 32), a API menos 20.
pub fn android_version(api: &str) -> Option<String> {
    let major: u32 = api.split(['.', '-']).next()?.parse().ok()?;
    let v = match major {
        21 => "5.0",
        22 => "5.1",
        23 => "6",
        24 => "7.0",
        25 => "7.1",
        26 => "8.0",
        27 => "8.1",
        28 => "9",
        29..=31 => return Some(format!("Android {}", major - 19)),
        32 => "12L",
        33.. => return Some(format!("Android {}", major - 20)),
        _ => return None,
    };
    Some(format!("Android {v}"))
}

pub fn android_user_home() -> PathBuf {
    match std::env::var_os("ANDROID_USER_HOME") {
        Some(v) if !v.is_empty() => PathBuf::from(v),
        _ => home_dir().join(".android"),
    }
}

pub fn avd_home() -> PathBuf {
    match std::env::var_os("ANDROID_AVD_HOME") {
        Some(v) if !v.is_empty() => PathBuf::from(v),
        _ => android_user_home().join("avd"),
    }
}

pub fn list() -> Vec<Avd> {
    let home = avd_home();
    let mut out = Vec::new();
    let Ok(rd) = fs::read_dir(&home) else { return out };
    for e in rd.flatten() {
        let ini_path = e.path();
        if ini_path.extension().and_then(|s| s.to_str()) != Some("ini") {
            continue;
        }
        if let Some(avd) = load(&ini_path) {
            out.push(avd);
        }
    }
    out.sort_by_key(|a| a.display_name().to_lowercase());
    out
}

fn load(ini_path: &Path) -> Option<Avd> {
    let name = ini_path.file_stem()?.to_string_lossy().into_owned();
    let ini = Ini::load(ini_path).ok()?;
    let mut dir = ini.get("path").map(PathBuf::from);
    if !dir.as_ref().is_some_and(|d| d.is_dir()) {
        dir = ini.get("path.rel").map(|rel| android_user_home().join(rel));
    }
    let dir = dir.filter(|d| d.is_dir())?;
    let config = Ini::load(&dir.join("config.ini")).ok()?;
    Some(Avd { name, ini_path: ini_path.to_path_buf(), dir, config })
}

pub fn find(name: &str) -> Option<Avd> {
    let all = list();
    let lower = name.to_lowercase();
    all.iter()
        .find(|a| a.name == name)
        .or_else(|| all.iter().find(|a| a.name.to_lowercase() == lower || a.display_name().to_lowercase() == lower))
        .or_else(|| all.iter().find(|a| a.name.to_lowercase().contains(&lower) || a.display_name().to_lowercase().contains(&lower)))
        .cloned()
}

// ---------------------------------------------------------------------------------------------
// Criação / remoção
// ---------------------------------------------------------------------------------------------

#[derive(Clone, Copy, Debug)]
pub struct DeviceProfile {
    pub id: &'static str,
    pub label: &'static str,
    pub width: u32,
    pub height: u32,
    pub density: u32,
}

pub const PROFILES: &[DeviceProfile] = &[
    DeviceProfile { id: "pixel_9", label: "Pixel 9 (6,3\")", width: 1080, height: 2424, density: 420 },
    DeviceProfile { id: "pixel_9_pro_xl", label: "Pixel 9 Pro XL (6,8\")", width: 1344, height: 2992, density: 480 },
    DeviceProfile { id: "pixel_8", label: "Pixel 8 (6,2\")", width: 1080, height: 2400, density: 420 },
    DeviceProfile { id: "pixel_7", label: "Pixel 7 (6,3\")", width: 1080, height: 2400, density: 420 },
    DeviceProfile { id: "pixel_6a", label: "Pixel 6a (6,1\")", width: 1080, height: 2400, density: 420 },
    DeviceProfile { id: "medium_phone", label: "Telefone médio (6,4\")", width: 1080, height: 2400, density: 420 },
    DeviceProfile { id: "small_phone", label: "Telefone pequeno (4,6\")", width: 720, height: 1280, density: 320 },
    DeviceProfile { id: "pixel_fold", label: "Dobrável aberto (7,6\")", width: 2208, height: 1840, density: 420 },
    DeviceProfile { id: "pixel_tablet", label: "Tablet (10,9\")", width: 2560, height: 1600, density: 320 },
    DeviceProfile { id: "leve_720p", label: "Leve 720p (menos GPU/RAM)", width: 720, height: 1560, density: 280 },
];

#[derive(Clone, Debug)]
pub struct NewAvd {
    pub name: String,
    pub image: SystemImage,
    pub profile: DeviceProfile,
    pub ram_mb: u32,
    pub cores: u32,
    pub data_gb: u32,
}

pub fn sanitize_name(name: &str) -> String {
    let s: String = name.trim().chars().map(|c| if c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-') { c } else { '_' }).collect();
    s.trim_matches('_').to_string()
}

pub fn create(sdk: &Sdk, spec: &NewAvd) -> Result<Avd> {
    let id = sanitize_name(&spec.name);
    if id.is_empty() {
        bail!("Informe um nome para o dispositivo");
    }
    let home = avd_home();
    fs::create_dir_all(&home).ctx("ao criar a pasta de AVDs")?;
    let ini_path = home.join(format!("{id}.ini"));
    let dir = home.join(format!("{id}.avd"));
    if ini_path.exists() || dir.exists() {
        bail!("Já existe um dispositivo chamado \"{id}\"");
    }
    if !sdk.root.join(&spec.image.rel_path).join("system.img").is_file() {
        bail!("Imagem de sistema não encontrada: {}", spec.image.rel_path);
    }
    fs::create_dir_all(&dir).ctx("ao criar a pasta do AVD")?;

    let p = &spec.profile;
    let mut c = Ini::default();
    let mut put = |k: &str, v: &str| c.set(k, v);
    put("AvdId", &id);
    put("PlayStore.enabled", if spec.image.play_store { "true" } else { "false" });
    put("abi.type", &spec.image.abi);
    put("avd.ini.displayname", spec.name.trim());
    put("avd.ini.encoding", "UTF-8");
    put("disk.dataPartition.size", &format!("{}G", spec.data_gb.max(2)));
    put("fastboot.forceChosenSnapshotBoot", "no");
    put("fastboot.forceColdBoot", "no");
    put("fastboot.forceFastBoot", "yes");
    put("hw.accelerometer", "yes");
    put("hw.arc", "false");
    put("hw.audioInput", "yes");
    put("hw.battery", "yes");
    put("hw.camera.back", "none");
    put("hw.camera.front", "none");
    put("hw.cpu.arch", if spec.image.abi.starts_with("arm64") { "arm64" } else { "x86_64" });
    put("hw.cpu.ncore", &spec.cores.max(1).to_string());
    put("hw.dPad", "no");
    put("hw.device.manufacturer", "Google");
    put("hw.device.name", p.id);
    put("hw.gps", "yes");
    put("hw.gpu.enabled", "yes");
    put("hw.gpu.mode", "host");
    put("hw.gyroscope", "yes");
    put("hw.initialOrientation", "portrait");
    put("hw.keyboard", "yes");
    put("hw.lcd.density", &p.density.to_string());
    put("hw.lcd.height", &p.height.to_string());
    put("hw.lcd.width", &p.width.to_string());
    put("hw.mainKeys", "no");
    put("hw.ramSize", &spec.ram_mb.max(1024).to_string());
    put("hw.sdCard", "no");
    put("hw.sensors.light", "yes");
    put("hw.sensors.magnetic_field", "yes");
    put("hw.sensors.orientation", "yes");
    put("hw.sensors.pressure", "yes");
    put("hw.sensors.proximity", "yes");
    put("hw.trackBall", "no");
    put("image.sysdir.1", &spec.image.rel_path);
    put("runtime.network.latency", "none");
    put("runtime.network.speed", "full");
    put("showDeviceFrame", "no");
    put("skin.dynamic", "yes");
    put("skin.name", &format!("{}x{}", p.width, p.height));
    put("skin.path", "_no_skin");
    put("tag.display", &spec.image.tag_display);
    put("tag.id", &spec.image.tag_id);
    put("tag.ids", &spec.image.tag_id);
    put("vm.heapSize", "256");
    c.sort();
    c.save(&dir.join("config.ini")).ctx("ao gravar config.ini")?;

    let mut top = Ini::default();
    top.set("avd.ini.encoding", "UTF-8");
    top.set("path", dir.to_string_lossy());
    top.set("path.rel", format!("avd/{id}.avd"));
    top.set("target", &spec.image.platform);
    top.save(&ini_path).ctx("ao gravar o .ini do AVD")?;

    load(&ini_path).ok_or_else(|| "AVD criado, mas não foi possível relê-lo".into())
}

pub fn delete(avd: &Avd) -> Result<()> {
    // Quem chama já verificou que não há instância viva usando este AVD.
    fs::remove_dir_all(&avd.dir).ctx("ao remover a pasta do AVD")?;
    fs::remove_file(&avd.ini_path).ctx("ao remover o .ini do AVD")?;
    Ok(())
}

/// Bytes realmente ocupados no disco (os discos do AVD são esparsos no macOS e no Linux).
#[cfg(unix)]
fn allocated(md: &fs::Metadata) -> u64 {
    use std::os::unix::fs::MetadataExt;
    md.blocks() * 512
}

#[cfg(not(unix))]
fn allocated(md: &fs::Metadata) -> u64 {
    md.len()
}

/// Tamanho em disco da pasta do AVD (blocos realmente alocados), em bytes.
pub fn disk_usage(dir: &Path) -> u64 {
    let mut total = 0u64;
    let mut stack = vec![dir.to_path_buf()];
    while let Some(d) = stack.pop() {
        let Ok(rd) = fs::read_dir(&d) else { continue };
        for e in rd.flatten() {
            let Ok(md) = e.metadata() else { continue };
            if md.is_dir() {
                stack.push(e.path());
            } else {
                total += allocated(&md);
            }
        }
    }
    total
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versao_do_android_pela_api() {
        assert_eq!(android_version("36.1").as_deref(), Some("Android 16"));
        assert_eq!(android_version("37.0").as_deref(), Some("Android 17"));
        assert_eq!(android_version("34").as_deref(), Some("Android 14"));
        assert_eq!(android_version("32").as_deref(), Some("Android 12L"));
        assert_eq!(android_version("31").as_deref(), Some("Android 12"));
        assert_eq!(android_version("29").as_deref(), Some("Android 10"));
        assert_eq!(android_version("28").as_deref(), Some("Android 9"));
        assert_eq!(android_version("Baklava"), None);
    }

    #[test]
    fn nome_curto_da_imagem() {
        let mut a = Avd { name: "x".into(), ini_path: "x.ini".into(), dir: "x.avd".into(), config: Ini::default() };
        a.config.set("tag.display", "Google APIs PlayStore");
        a.config.set("tag.ids", "google_apis_playstore,page_size_16kb");
        a.config.set("image.sysdir.1", "system-images/android-37.0/google_apis_playstore_ps16k/arm64-v8a/");
        assert_eq!(a.system_tag().as_deref(), Some("Google Play"));
        assert!(a.page_16k());
        assert_eq!(a.api(), Some("37.0"));
        assert_eq!(a.android_version().as_deref(), Some("Android 17"));
    }

    #[test]
    fn sanitize_name_gera_um_id_valido_para_o_engine() {
        assert_eq!(sanitize_name("  Meu Pixel 9! "), "Meu_Pixel_9");
        assert_eq!(sanitize_name("__api-36.1_teste__"), "api-36.1_teste");
        assert_eq!(sanitize_name("Ação"), "A__o");
        assert_eq!(sanitize_name("!!!"), "");
    }

    #[test]
    fn perfis_tem_ids_unicos() {
        let mut ids: Vec<&str> = PROFILES.iter().map(|p| p.id).collect();
        ids.sort_unstable();
        ids.dedup();
        assert_eq!(ids.len(), PROFILES.len());
    }
}
