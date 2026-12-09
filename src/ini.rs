//! Leitor/escritor dos arquivos `.ini` do Android (chave=valor), preservando a ordem.

use std::{fs, io, path::Path};

#[derive(Clone, Debug, Default)]
pub struct Ini {
    entries: Vec<(String, String)>,
}

impl Ini {
    pub fn parse(text: &str) -> Self {
        let mut entries = Vec::new();
        for line in text.lines() {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') || line.starts_with(';') {
                continue;
            }
            if let Some((k, v)) = line.split_once('=') {
                entries.push((k.trim().to_string(), v.trim().to_string()));
            }
        }
        Ini { entries }
    }

    pub fn load(path: &Path) -> io::Result<Self> {
        let bytes = fs::read(path)?;
        Ok(Self::parse(&String::from_utf8_lossy(&bytes)))
    }

    /// Grava de forma atômica (arquivo temporário + rename).
    pub fn save(&self, path: &Path) -> io::Result<()> {
        let mut out = String::new();
        for (k, v) in &self.entries {
            out.push_str(k);
            out.push('=');
            out.push_str(v);
            out.push('\n');
        }
        let tmp = path.with_extension("ini.tmp");
        fs::write(&tmp, out)?;
        fs::rename(&tmp, path)
    }

    pub fn get(&self, key: &str) -> Option<&str> {
        self.entries.iter().find(|(k, _)| k == key).map(|(_, v)| v.as_str())
    }

    pub fn get_or<'a>(&'a self, key: &str, default: &'a str) -> &'a str {
        self.get(key).unwrap_or(default)
    }

    pub fn get_u32(&self, key: &str) -> Option<u32> {
        self.get(key).and_then(|v| v.trim().parse().ok())
    }

    pub fn get_bool(&self, key: &str) -> Option<bool> {
        match self.get(key)?.to_ascii_lowercase().as_str() {
            "yes" | "true" | "1" | "on" => Some(true),
            "no" | "false" | "0" | "off" => Some(false),
            _ => None,
        }
    }

    pub fn set(&mut self, key: &str, value: impl Into<String>) {
        let value = value.into();
        match self.entries.iter_mut().find(|(k, _)| k == key) {
            Some(e) => e.1 = value,
            None => self.entries.push((key.to_string(), value)),
        }
    }

    pub fn remove(&mut self, key: &str) {
        self.entries.retain(|(k, _)| k != key);
    }

    pub fn sort(&mut self) {
        self.entries.sort_by(|a, b| a.0.cmp(&b.0));
    }
}

/// Converte tamanhos como "2048", "2048M", "6G", "800K" em megabytes.
pub fn parse_size_mb(s: &str) -> Option<u64> {
    let s = s.trim();
    let (num, mult): (&str, f64) = match s.chars().last()? {
        'G' | 'g' => (&s[..s.len() - 1], 1024.0),
        'M' | 'm' => (&s[..s.len() - 1], 1.0),
        'K' | 'k' => (&s[..s.len() - 1], 1.0 / 1024.0),
        'B' | 'b' => (&s[..s.len() - 1], 1.0 / (1024.0 * 1024.0)),
        _ => (s, 1.0),
    };
    let n: f64 = num.trim().parse().ok()?;
    Some((n * mult) as u64)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_ignora_comentarios_linhas_vazias_e_espacos() {
        let ini = Ini::parse("# comentário\n; outro\n\n  hw.lcd.width = 1080 \nimage.sysdir.1=system-images/android-36.1/\nsem_igual\n");
        assert_eq!(ini.get("hw.lcd.width"), Some("1080"));
        assert_eq!(ini.get_u32("hw.lcd.width"), Some(1080));
        assert_eq!(ini.get("image.sysdir.1"), Some("system-images/android-36.1/"));
        assert_eq!(ini.get("sem_igual"), None);
        assert_eq!(ini.entries.len(), 2);
    }

    #[test]
    fn valor_pode_conter_sinal_de_igual() {
        let ini = Ini::parse("extra_args=-prop a=b\n");
        assert_eq!(ini.get("extra_args"), Some("-prop a=b"));
    }

    #[test]
    fn get_bool_aceita_as_variantes_do_sdk() {
        let ini = Ini::parse("a=yes\nb=TRUE\nc=1\nd=no\ne=off\nf=talvez\n");
        assert_eq!(ini.get_bool("a"), Some(true));
        assert_eq!(ini.get_bool("b"), Some(true));
        assert_eq!(ini.get_bool("c"), Some(true));
        assert_eq!(ini.get_bool("d"), Some(false));
        assert_eq!(ini.get_bool("e"), Some(false));
        assert_eq!(ini.get_bool("f"), None);
        assert_eq!(ini.get_bool("ausente"), None);
    }

    #[test]
    fn set_substitui_no_lugar_e_acrescenta_no_fim() {
        let mut ini = Ini::parse("b=1\na=2\n");
        ini.set("b", "10");
        ini.set("c", "3");
        ini.remove("a");
        let keys: Vec<&str> = ini.entries.iter().map(|(k, _)| k.as_str()).collect();
        assert_eq!(keys, ["b", "c"]);
        assert_eq!(ini.get("b"), Some("10"));
        assert_eq!(ini.get_or("a", "padrão"), "padrão");
    }

    #[test]
    fn save_e_load_preservam_as_entradas() {
        let dir = std::env::temp_dir().join(format!("rabbit-droid-teste-ini-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("config.ini");
        let mut ini = Ini::default();
        ini.set("hw.ramSize", "2048");
        ini.set("AvdId", "Meu_Pixel");
        ini.save(&path).unwrap();
        let lido = Ini::load(&path).unwrap();
        assert_eq!(lido.get("hw.ramSize"), Some("2048"));
        assert_eq!(lido.get("AvdId"), Some("Meu_Pixel"));
        assert!(!path.with_extension("ini.tmp").exists(), "o arquivo temporário deve virar o definitivo");
        fs::remove_dir_all(&dir).unwrap();
    }
}
