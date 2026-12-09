//! Localização do Android SDK e do que ele contém (engine, adb, imagens de sistema).

use crate::error::{Error, Result};
use crate::ini::Ini;
use crate::plataforma::{self, EXE};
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

    /// O engine roda esta imagem neste computador? (arm64 no Apple Silicon, x86_64 em PCs Intel/AMD)
    pub fn compatible(&self) -> bool {
        plataforma::host_abis().contains(&self.abi.as_str())
    }
}

pub use crate::plataforma::home_dir;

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
        candidates.extend(plataforma::sdk_candidates());
        for c in candidates {
            if c.join("emulator").join(format!("emulator{EXE}")).is_file() {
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
        self.root.join("emulator").join(format!("emulator{EXE}"))
    }

    pub fn adb_bin(&self) -> PathBuf {
        self.root.join("platform-tools").join(format!("adb{EXE}"))
    }

    /// Binário do engine que roda sem janela, quando o SDK traz um separado.
    pub fn headless_engine(&self) -> Option<PathBuf> {
        let dir = self.root.join("emulator/qemu").join(plataforma::qemu_dir());
        let arch = if cfg!(target_arch = "aarch64") { "aarch64" } else { "x86_64" };
        [format!("qemu-system-{arch}-headless{EXE}"), format!("qemu-system-{arch}{EXE}")]
            .into_iter()
            .map(|n| dir.join(n))
            .find(|p| p.is_file())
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
        // Primeiro as que rodam neste computador; dentro de cada grupo, da API mais nova para a mais antiga.
        out.sort_by(|a, b| {
            b.compatible().cmp(&a.compatible()).then(api_key(&b.api).partial_cmp(&api_key(&a.api)).unwrap_or(std::cmp::Ordering::Equal))
        });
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
