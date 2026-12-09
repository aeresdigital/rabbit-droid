//! No Windows, embute o ícone do Patch e as informações de versão nos dois executáveis
//! (aparecem no Explorador de Arquivos, na barra de tarefas e no Gerenciador de Tarefas).
//! Nos outros sistemas não faz nada.

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=assets/windows/rabbit-droid.ico");
    #[cfg(windows)]
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        recursos_windows();
    }
}

#[cfg(windows)]
fn recursos_windows() {
    use std::path::PathBuf;

    let env = |k: &str| std::env::var(k).unwrap_or_default();
    let raiz = PathBuf::from(env("CARGO_MANIFEST_DIR"));
    let icone = raiz.join("assets").join("windows").join("rabbit-droid.ico");
    let (ma, mi, pa) = (env("CARGO_PKG_VERSION_MAJOR"), env("CARGO_PKG_VERSION_MINOR"), env("CARGO_PKG_VERSION_PATCH"));
    let versao = env("CARGO_PKG_VERSION");
    let rc = format!(
        r#"1 ICON "{icone}"

1 VERSIONINFO
FILEVERSION {ma},{mi},{pa},0
PRODUCTVERSION {ma},{mi},{pa},0
FILEOS 0x40004
FILETYPE 0x1
BEGIN
  BLOCK "StringFileInfo"
  BEGIN
    BLOCK "041604B0"
    BEGIN
      VALUE "CompanyName", "Rabbit Squad"
      VALUE "FileDescription", "Rabbit Droid"
      VALUE "FileVersion", "{versao}"
      VALUE "ProductName", "Rabbit Droid"
      VALUE "ProductVersion", "{versao}"
      VALUE "LegalCopyright", "Rabbit Squad"
    END
  END
  BLOCK "VarFileInfo"
  BEGIN
    VALUE "Translation", 0x0416, 1200
  END
END
"#,
        icone = icone.display().to_string().replace('\\', "\\\\"),
    );
    let destino = PathBuf::from(env("OUT_DIR")).join("rabbit-droid.rc");
    std::fs::write(&destino, rc).expect("gravar rabbit-droid.rc");
    embed_resource::compile(&destino, embed_resource::NONE).manifest_optional().expect("compilar os recursos do Windows");
}
