//! Cliente gRPC mínimo sobre HTTP/2 (h2 + prost), sem geração de código nem `protoc`.
//!
//! gRPC é só HTTP/2 com um enquadramento simples: cada mensagem vai precedida de 1 byte
//! (compressão) + 4 bytes big-endian (tamanho), e o status volta nos trailers.

pub mod proto;

use crate::bail;
use crate::error::{Ctx, Error, Result};
use bytes::{Buf, BufMut, Bytes, BytesMut};
use h2::client::{ResponseFuture, SendRequest};
use h2::{RecvStream, SendStream};
use http::{HeaderMap, HeaderValue, Request};
use prost::Message;
use proto::*;
use std::marker::PhantomData;
use tokio::net::TcpStream;

const CTRL: &str = "/android.emulation.control.EmulatorController/";
#[allow(dead_code, reason = "API do engine ainda sem uso na interface")]
const SNAP: &str = "/android.emulation.control.SnapshotService/";

#[derive(Clone)]
pub struct Channel {
    sender: SendRequest<Bytes>,
    base: String,
    auth: Option<HeaderValue>,
}

fn frame<M: Message>(m: &M) -> Bytes {
    let len = m.encoded_len();
    let mut b = BytesMut::with_capacity(5 + len);
    b.put_u8(0);
    b.put_u32(len as u32);
    m.encode(&mut b).expect("buffer com capacidade suficiente");
    b.freeze()
}

fn percent_decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' && i + 2 < b.len() {
            let hex = std::str::from_utf8(&b[i + 1..i + 3]).ok().and_then(|h| u8::from_str_radix(h, 16).ok());
            if let Some(v) = hex {
                out.push(v);
                i += 3;
                continue;
            }
        }
        out.push(b[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn check_status(h: &HeaderMap, path: &str) -> Result<()> {
    if let Some(s) = h.get("grpc-status") {
        let code: i32 = s.to_str().ok().and_then(|v| v.parse().ok()).unwrap_or(2);
        if code != 0 {
            let msg = h.get("grpc-message").and_then(|m| m.to_str().ok()).unwrap_or("");
            let method = path.rsplit('/').next().unwrap_or(path);
            bail!("{method}: status gRPC {code} {}", percent_decode(msg));
        }
    }
    Ok(())
}

/// Fluxo de mensagens vindas do servidor.
pub struct Streaming<T> {
    body: RecvStream,
    buf: BytesMut,
    path: String,
    _p: PhantomData<T>,
}

impl<T: Message + Default> Streaming<T> {
    fn new(body: RecvStream, path: &str) -> Self {
        Streaming { body, buf: BytesMut::new(), path: path.to_string(), _p: PhantomData }
    }

    /// Próxima mensagem; `None` quando o servidor encerra o fluxo normalmente.
    pub async fn next(&mut self) -> Result<Option<T>> {
        loop {
            if self.buf.len() >= 5 {
                let len = u32::from_be_bytes([self.buf[1], self.buf[2], self.buf[3], self.buf[4]]) as usize;
                if self.buf.len() >= 5 + len {
                    if self.buf[0] != 0 {
                        bail!("compressão gRPC não suportada");
                    }
                    self.buf.advance(5);
                    let payload = self.buf.split_to(len).freeze();
                    return Ok(Some(T::decode(payload)?));
                }
                self.buf.reserve(5 + len - self.buf.len());
            }
            match self.body.data().await {
                Some(chunk) => {
                    let chunk = chunk?;
                    let n = chunk.len();
                    self.buf.extend_from_slice(&chunk);
                    self.body.flow_control().release_capacity(n)?;
                }
                None => {
                    if let Some(t) = self.body.trailers().await? {
                        check_status(&t, &self.path)?;
                    }
                    return Ok(None);
                }
            }
        }
    }
}

/// Fluxo de mensagens enviadas ao servidor (ex.: eventos de entrada em ordem, sem custo por
/// chamada).
pub struct ClientStream<T> {
    send: SendStream<Bytes>,
    _p: PhantomData<T>,
}

impl<T: Message> ClientStream<T> {
    pub fn send(&mut self, msg: &T) -> Result<()> {
        self.send.send_data(frame(msg), false)?;
        Ok(())
    }
}

impl Channel {
    pub async fn connect(port: u16, token: Option<&str>) -> Result<Channel> {
        let tcp = TcpStream::connect(("127.0.0.1", port)).await.ctx("conexão gRPC")?;
        tcp.set_nodelay(true).ok();
        let (sender, conn) = h2::client::Builder::new()
            .initial_window_size(32 << 20)
            .initial_connection_window_size(128 << 20)
            .max_frame_size((1 << 24) - 1)
            .handshake::<_, Bytes>(tcp)
            .await?;
        tokio::spawn(async move {
            let _ = conn.await;
        });
        let auth = match token {
            Some(t) => Some(HeaderValue::from_str(&format!("Bearer {t}")).map_err(|_| Error("token gRPC inválido".into()))?),
            None => None,
        };
        Ok(Channel { sender, base: format!("http://127.0.0.1:{port}"), auth })
    }

    async fn open(&self, path: &str, first: Option<Bytes>, end: bool) -> Result<(ResponseFuture, SendStream<Bytes>)> {
        let mut b = Request::builder()
            .method("POST")
            .uri(format!("{}{}", self.base, path))
            .header("content-type", "application/grpc")
            .header("te", "trailers");
        if let Some(a) = &self.auth {
            b = b.header("authorization", a.clone());
        }
        let req = b.body(())?;
        let mut sender = self.sender.clone().ready().await?;
        let (resp, mut send) = sender.send_request(req, false)?;
        if let Some(data) = first {
            send.send_data(data, end)?;
        }
        Ok((resp, send))
    }

    pub async fn unary<Req: Message, Resp: Message + Default>(&self, path: &str, req: &Req) -> Result<Resp> {
        let mut s = self.server_stream::<Req, Resp>(path, req).await?;
        match s.next().await? {
            Some(m) => Ok(m),
            None => bail!("{}: resposta vazia", path.rsplit('/').next().unwrap_or(path)),
        }
    }

    pub async fn server_stream<Req: Message, Resp: Message + Default>(&self, path: &str, req: &Req) -> Result<Streaming<Resp>> {
        let (resp, _send) = self.open(path, Some(frame(req)), true).await?;
        let (parts, body) = resp.await?.into_parts();
        if !parts.status.is_success() {
            bail!("{path}: HTTP {}", parts.status);
        }
        check_status(&parts.headers, path)?;
        Ok(Streaming::new(body, path))
    }

    pub async fn client_stream<Req: Message>(&self, path: &str) -> Result<ClientStream<Req>> {
        let (resp, send) = self.open(path, None, false).await?;
        tokio::spawn(async move {
            let _ = resp.await;
        });
        Ok(ClientStream { send, _p: PhantomData })
    }

    // ---- EmulatorController ----------------------------------------------------------------

    pub async fn status(&self) -> Result<EmulatorStatus> {
        self.unary(&format!("{CTRL}getStatus"), &Empty {}).await
    }

    pub async fn set_vm_state(&self, state: i32) -> Result<()> {
        self.unary::<_, Empty>(&format!("{CTRL}setVmState"), &VmRunState { state }).await.map(drop)
    }

    pub async fn send_key(&self, ev: &KeyboardEvent) -> Result<()> {
        self.unary::<_, Empty>(&format!("{CTRL}sendKey"), ev).await.map(drop)
    }

    pub async fn send_touch(&self, ev: &TouchEvent) -> Result<()> {
        self.unary::<_, Empty>(&format!("{CTRL}sendTouch"), ev).await.map(drop)
    }

    pub async fn input_stream(&self) -> Result<ClientStream<InputEvent>> {
        self.client_stream(&format!("{CTRL}streamInputEvent")).await
    }

    pub async fn screenshot(&self, fmt: &ImageFormat) -> Result<Image> {
        self.unary(&format!("{CTRL}getScreenshot"), fmt).await
    }

    pub async fn stream_screenshot(&self, fmt: &ImageFormat) -> Result<Streaming<Image>> {
        self.server_stream(&format!("{CTRL}streamScreenshot"), fmt).await
    }

    #[allow(dead_code, reason = "API do engine ainda sem uso na interface")]
    pub async fn stream_notification(&self) -> Result<Streaming<Notification>> {
        self.server_stream(&format!("{CTRL}streamNotification"), &Empty {}).await
    }

    pub async fn display_configurations(&self) -> Result<DisplayConfigurations> {
        self.unary(&format!("{CTRL}getDisplayConfigurations"), &Empty {}).await
    }

    /// Rotação física do aparelho em graus no eixo Z (0, 90, 180, 270).
    pub async fn set_rotation(&self, degrees: f32) -> Result<()> {
        let v = PhysicalModelValue {
            target: physical::ROTATION,
            status: 0,
            value: Some(ParameterValue { data: vec![0.0, 0.0, degrees] }),
            interpolation: 0,
        };
        self.unary::<_, Empty>(&format!("{CTRL}setPhysicalModel"), &v).await.map(drop)
    }

    pub async fn rotation(&self) -> Result<f32> {
        let q = PhysicalModelValue { target: physical::ROTATION, status: 0, value: None, interpolation: 0 };
        let r: PhysicalModelValue = self.unary(&format!("{CTRL}getPhysicalModel"), &q).await?;
        Ok(r.value.and_then(|v| v.data.get(2).copied()).unwrap_or(0.0))
    }

    pub async fn set_clipboard(&self, text: &str) -> Result<()> {
        self.unary::<_, Empty>(&format!("{CTRL}setClipboard"), &ClipData { text: text.to_string() }).await.map(drop)
    }

    #[allow(dead_code, reason = "API do engine ainda sem uso na interface")]
    pub async fn clipboard(&self) -> Result<String> {
        Ok(self.unary::<_, ClipData>(&format!("{CTRL}getClipboard"), &Empty {}).await?.text)
    }

    pub async fn stream_clipboard(&self) -> Result<Streaming<ClipData>> {
        self.server_stream(&format!("{CTRL}streamClipboard"), &Empty {}).await
    }

    pub async fn battery(&self) -> Result<BatteryState> {
        self.unary(&format!("{CTRL}getBattery"), &Empty {}).await
    }

    pub async fn set_battery(&self, b: &BatteryState) -> Result<()> {
        self.unary::<_, Empty>(&format!("{CTRL}setBattery"), b).await.map(drop)
    }

    #[allow(dead_code, reason = "API do engine ainda sem uso na interface")]
    pub async fn gps(&self) -> Result<GpsState> {
        self.unary(&format!("{CTRL}getGps"), &Empty {}).await
    }

    pub async fn set_gps(&self, g: &GpsState) -> Result<()> {
        self.unary::<_, Empty>(&format!("{CTRL}setGps"), g).await.map(drop)
    }

    pub async fn send_fingerprint(&self, touching: bool, id: i32) -> Result<()> {
        let f = Fingerprint { is_touching: touching, touch_id: id };
        self.unary::<_, Empty>(&format!("{CTRL}sendFingerprint"), &f).await.map(drop)
    }

    pub async fn send_sms(&self, from: &str, text: &str) -> Result<()> {
        let m = SmsMessage { src_address: from.to_string(), text: text.to_string() };
        let r: PhoneResponse = self.unary(&format!("{CTRL}sendSms"), &m).await?;
        if r.response != 0 {
            bail!("o modem recusou o SMS (código {})", r.response);
        }
        Ok(())
    }

    pub async fn phone_call(&self, operation: i32, number: &str) -> Result<()> {
        let m = PhoneCall { operation, number: number.to_string() };
        let r: PhoneResponse = self.unary(&format!("{CTRL}sendPhone"), &m).await?;
        if r.response != 0 {
            bail!("o modem recusou a operação (código {})", r.response);
        }
        Ok(())
    }

    // ---- SnapshotService -------------------------------------------------------------------

    #[allow(dead_code, reason = "API do engine ainda sem uso na interface")]
    pub async fn list_snapshots(&self) -> Result<Vec<SnapshotDetails>> {
        let l: SnapshotList = self.unary(&format!("{SNAP}ListSnapshots"), &SnapshotFilter { status_filter: 1 }).await?;
        Ok(l.snapshots)
    }

    #[allow(dead_code, reason = "API do engine ainda sem uso na interface")]
    async fn snapshot_op(&self, op: &str, id: &str) -> Result<()> {
        let req = SnapshotPackage { snapshot_id: id.to_string(), success: false, err: Vec::new() };
        let r: SnapshotPackage = self.unary(&format!("{SNAP}{op}"), &req).await?;
        if !r.success {
            bail!("{}", String::from_utf8_lossy(&r.err));
        }
        Ok(())
    }

    #[allow(dead_code, reason = "API do engine ainda sem uso na interface")]
    pub async fn save_snapshot(&self, id: &str) -> Result<()> {
        self.snapshot_op("SaveSnapshot", id).await
    }

    #[allow(dead_code, reason = "API do engine ainda sem uso na interface")]
    pub async fn load_snapshot(&self, id: &str) -> Result<()> {
        self.snapshot_op("LoadSnapshot", id).await
    }

    #[allow(dead_code, reason = "API do engine ainda sem uso na interface")]
    pub async fn delete_snapshot(&self, id: &str) -> Result<()> {
        self.snapshot_op("DeleteSnapshot", id).await
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frame_usa_o_enquadramento_grpc() {
        let b = frame(&ClipData { text: "oi".into() });
        // 1 byte de compressão, 4 bytes de tamanho (big-endian) e a mensagem protobuf.
        assert_eq!(&b[..], &[0, 0, 0, 0, 4, 0x0a, 2, b'o', b'i']);
    }

    #[test]
    fn percent_decode_trata_utf8_e_sequencias_invalidas() {
        assert_eq!(percent_decode("n%C3%A3o%20encontrado"), "não encontrado");
        assert_eq!(percent_decode("100%"), "100%");
        assert_eq!(percent_decode("%zz"), "%zz");
    }

    #[test]
    fn check_status_vira_erro_legivel() {
        let mut h = HeaderMap::new();
        assert!(check_status(&h, "/x/getGps").is_ok());
        h.insert("grpc-status", HeaderValue::from_static("0"));
        assert!(check_status(&h, "/x/getGps").is_ok());
        h.insert("grpc-status", HeaderValue::from_static("5"));
        h.insert("grpc-message", HeaderValue::from_static("n%C3%A3o%20achei"));
        let e = check_status(&h, "/android.emulation.control.EmulatorController/getGps").unwrap_err();
        assert_eq!(e.to_string(), "getGps: status gRPC 5 não achei");
    }
}
