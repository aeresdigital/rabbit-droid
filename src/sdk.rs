//! Localização do Android SDK e do que ele contém (engine, adb, imagens de sistema).

use crate::error::{Error, Result};
use crate::ini::Ini;
use std::path::{Path, PathBuf};

#[derive(Clone, Debug)]
pub struct Sdk {
    pub root: PathBuf,
}

#[derive(Clone, Debug)]
pub struct SystemImage {
    /// Caminho relativo ao SDK, no formato usado em `image.sysdir.1`.
    pub rel_path: String,
    /// Diretório de plataforma, ex.: `android-36.1`.
    pub platform: String,
    /// Nível de API como aparece em `source.properties`, ex.: `36.1`.
    pub api: String,
    pub tag_id: String,
    pub tag_display: String,
    pub abi: String,
    pub play_store: bool,
}

impl SystemImage {
    pub fn label(&self) -> String {
        format!("Android API {} · {} · {}", self.api, self.tag_display, self.abi)
    }
}

pub fn home_dir() -> PathBuf {
    std::env::var_os("HOME").map(PathBuf::from).unwrap_or_else(|| PathBuf::from("/"))
}

impl Sdk {
    pub fn locate() -> Result<Sdk> {
        let mut candidates: Vec<PathBuf> = Vec::new();
        for var in ["ANDROID_HOME", "ANDROID_SDK_ROOT"] {
            if let Some(v) = std::env::var_os(var)
                && !v.is_empty()
            {
                candidates.push(PathBuf::from(v));
            }
        }
        candidates.push(home_dir().join("Library/Android/sdk"));
        candidates.push(PathBuf::from("/opt/homebrew/share/android-commandlinetools"));
        candidates.push(PathBuf::from("/usr/local/share/android-commandlinetools"));
        for c in candidates {
            if c.join("emulator/emulator").is_file() {
                return Ok(Sdk { root: c });
            }
        }
        Err(Error(
            "Android SDK com o pacote \"emulator\" não encontrado. Instale pelo Android Studio \
             (SDK Manager → Android Emulator) ou defina ANDROID_HOME."
                .into(),
        ))
    }

    pub fn emulator_bin(&self) -> PathBuf {
        self.root.join("emulator/emulator")
    }

    pub fn adb_bin(&self) -> PathBuf {
        self.root.join("platform-tools/adb")
    }

    pub fn engine_version(&self) -> Option<String> {
        let p = Ini::load(&self.root.join("emulator/source.properties")).ok()?;
        p.get("Pkg.Revision").map(str::to_string)
    }

    /// Imagens de sistema instaladas (`system-images/<plataforma>/<tag>/<abi>`).
    pub fn system_images(&self) -> Vec<SystemImage> {
        let mut out = Vec::new();
        let base = self.root.join("system-images");
        for platform in read_dirs(&base) {
            for tag in read_dirs(&platform) {
                for abi in read_dirs(&tag) {
                    if !abi.join("system.img").is_file() {
                        continue;
                    }
                    let props = Ini::load(&abi.join("source.properties")).unwrap_or_default();
                    let platform_name = file_name(&platform);
                    let tag_id = props.get("SystemImage.TagId").map(str::to_string).unwrap_or_else(|| file_name(&tag));
                    let abi_name = props.get("SystemImage.Abi").map(str::to_string).unwrap_or_else(|| file_name(&abi));
                    let api = props
                        .get("AndroidVersion.ApiLevel")
                        .map(str::to_string)
                        .unwrap_or_else(|| platform_name.trim_start_matches("android-").to_string());
                    out.push(SystemImage {
                        rel_path: format!("system-images/{}/{}/{}/", platform_name, file_name(&tag), file_name(&abi)),
                        platform: platform_name,
                        api,
                        tag_display: props.get("SystemImage.TagDisplay").unwrap_or(&tag_id).to_string(),
                        play_store: tag_id.contains("playstore"),
                        tag_id,
                        abi: abi_name,
                    });
                }
            }
        }
        // Mais novas primeiro.
        out.sort_by(|a, b| api_key(&b.api).partial_cmp(&api_key(&a.api)).unwrap_or(std::cmp::Ordering::Equal));
        out
    }
}

fn api_key(api: &str) -> f64 {
    api.parse::<f64>().unwrap_or(0.0)
}

fn file_name(p: &Path) -> String {
    p.file_name().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default()
}

fn read_dirs(p: &Path) -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> =
        std::fs::read_dir(p).map(|rd| rd.flatten().map(|e| e.path()).filter(|p| p.is_dir()).collect()).unwrap_or_default();
    v.sort();
    v
}
