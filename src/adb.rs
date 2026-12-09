//! Cliente ADB nativo: fala direto com o servidor adb (porta 5037) pelo protocolo de
//! "smart sockets", sem abrir um processo `adb` a cada comando.

use crate::bail;
use crate::error::{Ctx, Error, Result};
use crate::sdk::Sdk;
use std::path::Path;
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;

const SERVER: (&str, u16) = ("127.0.0.1", 5037);

#[derive(Clone, Debug)]
pub struct Adb {
    pub serial: String,
}

async fn connect() -> Result<TcpStream> {
    let s = TcpStream::connect(SERVER).await.ctx("servidor adb indisponível")?;
    s.set_nodelay(true).ok();
    Ok(s)
}

/// Garante que o servidor adb esteja no ar (inicia com o binário do SDK se preciso).
pub async fn ensure_server(sdk: &Sdk) -> Result<()> {
    if TcpStream::connect(SERVER).await.is_ok() {
        return Ok(());
    }
    let adb = sdk.adb_bin();
    if !adb.is_file() {
        bail!("adb não encontrado em {}", adb.display());
    }
    let status = tokio::task::spawn_blocking(move || {
        let mut cmd = std::process::Command::new(adb);
        cmd.arg("start-server").stdin(std::process::Stdio::null()).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null());
        crate::plataforma::no_console(&mut cmd);
        cmd.status()
    })
    .await
    .map_err(|e| Error(e.to_string()))?
    .ctx("ao iniciar o servidor adb")?;
    if !status.success() {
        bail!("`adb start-server` falhou");
    }
    Ok(())
}

async fn read_status(s: &mut TcpStream) -> Result<()> {
    let mut st = [0u8; 4];
    s.read_exact(&mut st).await.ctx("adb")?;
    match &st {
        b"OKAY" => Ok(()),
        b"FAIL" => {
            let msg = read_hex_block(s).await.unwrap_or_default();
            Err(Error(format!("adb: {msg}")))
        }
        other => Err(Error(format!("adb: resposta inesperada {:?}", String::from_utf8_lossy(other)))),
    }
}

async fn read_hex_block(s: &mut TcpStream) -> Result<String> {
    let mut len = [0u8; 4];
    s.read_exact(&mut len).await.ctx("adb")?;
    let n = usize::from_str_radix(std::str::from_utf8(&len).unwrap_or("0"), 16).unwrap_or(0);
    let mut buf = vec![0u8; n];
    s.read_exact(&mut buf).await.ctx("adb")?;
    Ok(String::from_utf8_lossy(&buf).into_owned())
}

async fn request(s: &mut TcpStream, req: &str) -> Result<()> {
    let msg = format!("{:04x}{}", req.len(), req);
    s.write_all(msg.as_bytes()).await.ctx("adb")?;
    read_status(s).await
}

/// Consulta ao servidor (ex.: `host:devices`).
pub async fn host_query(req: &str) -> Result<String> {
    let mut s = connect().await?;
    request(&mut s, req).await?;
    read_hex_block(&mut s).await
}

/// Seriais conhecidos pelo servidor adb, com o estado ("device", "offline"...).
pub async fn devices() -> Result<Vec<(String, String)>> {
    let out = host_query("host:devices").await?;
    Ok(out
        .lines()
        .filter_map(|l| {
            let mut p = l.split_whitespace();
            Some((p.next()?.to_string(), p.next()?.to_string()))
        })
        .collect())
}

impl Adb {
    pub fn new(serial: impl Into<String>) -> Self {
        Adb { serial: serial.into() }
    }

    /// Abre uma conexão já roteada para o dispositivo.
    async fn transport(&self) -> Result<TcpStream> {
        let mut s = connect().await?;
        request(&mut s, &format!("host:transport:{}", self.serial)).await?;
        Ok(s)
    }

    pub async fn is_online(&self) -> bool {
        devices().await.map(|d| d.iter().any(|(s, st)| *s == self.serial && st == "device")).unwrap_or(false)
    }

    pub async fn wait_online(&self, timeout: Duration) -> Result<()> {
        let start = std::time::Instant::now();
        while start.elapsed() < timeout {
            if self.is_online().await {
                return Ok(());
            }
            tokio::time::sleep(Duration::from_millis(250)).await;
        }
        bail!("{} não ficou online no adb", self.serial)
    }

    /// Abre um serviço no dispositivo e devolve o socket (para fluxos como o logcat).
    pub async fn open(&self, service: &str) -> Result<TcpStream> {
        let mut s = self.transport().await?;
        request(&mut s, service).await?;
        Ok(s)
    }

    /// Executa um comando de shell e devolve a saída (stdout+stderr).
    pub async fn shell(&self, cmd: &str) -> Result<String> {
        let mut s = self.open(&format!("shell:{cmd}")).await?;
        let mut out = Vec::new();
        s.read_to_end(&mut out).await.ctx("adb shell")?;
        Ok(String::from_utf8_lossy(&out).into_owned())
    }

    /// Como `shell`, mas com dados binários intactos (equivale a `adb exec-out`).
    #[allow(dead_code, reason = "parte do cliente ADB ainda sem uso no app")]
    pub async fn exec(&self, cmd: &str) -> Result<Vec<u8>> {
        let mut s = self.open(&format!("exec:{cmd}")).await?;
        let mut out = Vec::new();
        s.read_to_end(&mut out).await.ctx("adb exec")?;
        Ok(out)
    }

    #[allow(dead_code, reason = "parte do cliente ADB ainda sem uso no app")]
    pub async fn getprop(&self, name: &str) -> Result<String> {
        Ok(self.shell(&format!("getprop {name}")).await?.trim().to_string())
    }

    /// Instala um APK transmitindo o arquivo direto para o gerenciador de pacotes
    /// (sem cópia intermediária em /data/local/tmp).
    pub async fn install(&self, apk: &Path, mut progress: impl FnMut(u64, u64)) -> Result<()> {
        let mut file = tokio::fs::File::open(apk).await.ctx("ao abrir o APK")?;
        let size = file.metadata().await.ctx("ao ler o APK")?.len();
        let mut s = self.open(&format!("exec:cmd package install -r -t -d -S {size}")).await?;
        let mut buf = vec![0u8; 256 * 1024];
        let mut sent = 0u64;
        loop {
            let n = file.read(&mut buf).await.ctx("ao ler o APK")?;
            if n == 0 {
                break;
            }
            s.write_all(&buf[..n]).await.ctx("ao enviar o APK")?;
            sent += n as u64;
            progress(sent, size);
        }
        s.flush().await.ok();
        let mut out = Vec::new();
        s.read_to_end(&mut out).await.ctx("ao ler o resultado da instalação")?;
        let out = String::from_utf8_lossy(&out);
        let out = out.trim();
        if out.starts_with("Success") {
            Ok(())
        } else {
            Err(Error(if out.is_empty() { "instalação falhou".into() } else { out.to_string() }))
        }
    }

    /// Envia um arquivo para o dispositivo (protocolo sync).
    pub async fn push(&self, local: &Path, remote: &str, mut progress: impl FnMut(u64, u64)) -> Result<()> {
        let mut file = tokio::fs::File::open(local).await.ctx("ao abrir arquivo")?;
        let md = file.metadata().await.ctx("ao ler arquivo")?;
        let size = md.len();
        let mut s = self.open("sync:").await?;
        let spec = format!("{remote},{}", 0o100644);
        s.write_all(b"SEND").await?;
        s.write_all(&(spec.len() as u32).to_le_bytes()).await?;
        s.write_all(spec.as_bytes()).await?;
        let mut buf = vec![0u8; 64 * 1024];
        let mut sent = 0u64;
        loop {
            let n = file.read(&mut buf).await.ctx("ao ler arquivo")?;
            if n == 0 {
                break;
            }
            s.write_all(b"DATA").await?;
            s.write_all(&(n as u32).to_le_bytes()).await?;
            s.write_all(&buf[..n]).await?;
            sent += n as u64;
            progress(sent, size);
        }
        let mtime = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs() as u32).unwrap_or(0);
        s.write_all(b"DONE").await?;
        s.write_all(&mtime.to_le_bytes()).await?;
        let mut st = [0u8; 8];
        s.read_exact(&mut st).await.ctx("adb sync")?;
        if &st[..4] == b"FAIL" {
            let n = u32::from_le_bytes([st[4], st[5], st[6], st[7]]) as usize;
            let mut msg = vec![0u8; n];
            s.read_exact(&mut msg).await.ok();
            bail!("envio falhou: {}", String::from_utf8_lossy(&msg));
        }
        s.write_all(b"QUIT\0\0\0\0").await.ok();
        Ok(())
    }

    /// Baixa um arquivo do dispositivo (protocolo sync).
    #[allow(dead_code, reason = "parte do cliente ADB ainda sem uso no app")]
    pub async fn pull(&self, remote: &str, local: &Path) -> Result<u64> {
        let mut s = self.open("sync:").await?;
        s.write_all(b"RECV").await?;
        s.write_all(&(remote.len() as u32).to_le_bytes()).await?;
        s.write_all(remote.as_bytes()).await?;
        let mut out = tokio::fs::File::create(local).await.ctx("ao criar arquivo local")?;
        let mut total = 0u64;
        loop {
            let mut hdr = [0u8; 8];
            s.read_exact(&mut hdr).await.ctx("adb sync")?;
            let n = u32::from_le_bytes([hdr[4], hdr[5], hdr[6], hdr[7]]) as usize;
            match &hdr[..4] {
                b"DATA" => {
                    let mut chunk = vec![0u8; n];
                    s.read_exact(&mut chunk).await.ctx("adb sync")?;
                    out.write_all(&chunk).await.ctx("ao gravar arquivo local")?;
                    total += n as u64;
                }
                b"DONE" => break,
                b"FAIL" => {
                    let mut msg = vec![0u8; n];
                    s.read_exact(&mut msg).await.ok();
                    bail!("download falhou: {}", String::from_utf8_lossy(&msg));
                }
                other => bail!("adb sync: resposta inesperada {:?}", String::from_utf8_lossy(other)),
            }
        }
        out.flush().await.ok();
        Ok(total)
    }

    /// `adb reverse`: o app no dispositivo alcança `localhost:<porta>` do Mac
    /// (Metro/Expo, servidores de API locais etc.).
    pub async fn reverse(&self, device_port: u16, host_port: u16) -> Result<()> {
        let mut s = self.transport().await?;
        request(&mut s, &format!("reverse:forward:tcp:{device_port};tcp:{host_port}")).await?;
        read_status(&mut s).await.or(Ok(()))
    }

    pub async fn reverse_remove(&self, device_port: u16) -> Result<()> {
        let mut s = self.transport().await?;
        request(&mut s, &format!("reverse:killforward:tcp:{device_port}")).await
    }

    pub async fn reverse_list(&self) -> Result<Vec<(u16, u16)>> {
        let mut s = self.transport().await?;
        request(&mut s, "reverse:list-forward").await?;
        let out = read_hex_block(&mut s).await?;
        Ok(out
            .lines()
            .filter_map(|l| {
                let mut p = l.split_whitespace().skip(1);
                let dev = p.next()?.strip_prefix("tcp:")?.parse().ok()?;
                let host = p.next()?.strip_prefix("tcp:")?.parse().ok()?;
                Some((dev, host))
            })
            .collect())
    }
}

/// Protege um argumento para uso em linha de comando do shell do dispositivo.
pub fn sh_quote(s: &str) -> String {
    format!("'{}'", s.replace('\'', "'\\''"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sh_quote_protege_aspas_simples() {
        assert_eq!(sh_quote("simples"), "'simples'");
        assert_eq!(sh_quote("it's"), r"'it'\''s'");
        assert_eq!(sh_quote("a b; rm -rf /"), "'a b; rm -rf /'");
    }
}
