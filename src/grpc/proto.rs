//! Mensagens protobuf do serviço `android.emulation.control.EmulatorController`.
//!
//! Escritas à mão (prost derive) a partir do `emulator_controller.proto` que acompanha o
//! engine, só com o subconjunto que o Rabbit Droid usa. Campos desconhecidos são ignorados na
//! decodificação, então versões mais novas do engine continuam compatíveis.

#![allow(dead_code)]

use bytes::Bytes;
use prost::{Message, Oneof};
use std::collections::HashMap;

#[derive(Clone, PartialEq, Message)]
pub struct Empty {}

// ---- Estado da VM ---------------------------------------------------------------------------

#[derive(Clone, PartialEq, Message)]
pub struct VmRunState {
    #[prost(int32, tag = "1")]
    pub state: i32,
}

pub mod run_state {
    pub const RUNNING: i32 = 1;
    pub const PAUSED: i32 = 3;
    pub const SHUTDOWN: i32 = 5;
    pub const TERMINATE: i32 = 7;
    pub const RESET: i32 = 9;
    pub const RESTART: i32 = 11;
    pub const START: i32 = 12;
    pub const STOP: i32 = 13;
}

#[derive(Clone, PartialEq, Message)]
pub struct VmConfiguration {
    #[prost(int32, tag = "1")]
    pub hypervisor_type: i32,
    #[prost(int32, tag = "2")]
    pub number_of_cpu_cores: i32,
    #[prost(int64, tag = "3")]
    pub ram_size_bytes: i64,
}

#[derive(Clone, PartialEq, Message)]
pub struct Entry {
    #[prost(string, tag = "1")]
    pub key: String,
    #[prost(string, tag = "2")]
    pub value: String,
}

#[derive(Clone, PartialEq, Message)]
pub struct EntryList {
    #[prost(message, repeated, tag = "1")]
    pub entry: Vec<Entry>,
}

#[derive(Clone, PartialEq, Message)]
pub struct EmulatorStatus {
    #[prost(string, tag = "1")]
    pub version: String,
    #[prost(uint64, tag = "2")]
    pub uptime: u64,
    #[prost(bool, tag = "3")]
    pub booted: bool,
    #[prost(message, optional, tag = "4")]
    pub vm_config: Option<VmConfiguration>,
    #[prost(message, optional, tag = "5")]
    pub hardware_config: Option<EntryList>,
    #[prost(uint64, tag = "6")]
    pub heartbeat: u64,
    #[prost(map = "string, string", tag = "7")]
    pub guest_config: HashMap<String, String>,
}

// ---- Modelo físico / sensores ---------------------------------------------------------------

#[derive(Clone, PartialEq, Message)]
pub struct ParameterValue {
    #[prost(float, repeated, tag = "1")]
    pub data: Vec<f32>,
}

#[derive(Clone, PartialEq, Message)]
pub struct PhysicalModelValue {
    #[prost(int32, tag = "1")]
    pub target: i32,
    #[prost(int32, tag = "2")]
    pub status: i32,
    #[prost(message, optional, tag = "3")]
    pub value: Option<ParameterValue>,
    #[prost(int32, tag = "4")]
    pub interpolation: i32,
}

pub mod physical {
    pub const POSITION: i32 = 0;
    pub const ROTATION: i32 = 1;
}

// ---- Entrada --------------------------------------------------------------------------------

#[derive(Clone, PartialEq, Message)]
pub struct Touch {
    #[prost(int32, tag = "1")]
    pub x: i32,
    #[prost(int32, tag = "2")]
    pub y: i32,
    #[prost(int32, tag = "3")]
    pub identifier: i32,
    #[prost(int32, tag = "4")]
    pub pressure: i32,
    #[prost(int32, tag = "5")]
    pub touch_major: i32,
    #[prost(int32, tag = "6")]
    pub touch_minor: i32,
    #[prost(int32, tag = "7")]
    pub expiration: i32,
    #[prost(int32, tag = "8")]
    pub orientation: i32,
}

#[derive(Clone, PartialEq, Message)]
pub struct TouchEvent {
    #[prost(message, repeated, tag = "1")]
    pub touches: Vec<Touch>,
    #[prost(int32, tag = "2")]
    pub display: i32,
}

#[derive(Clone, PartialEq, Message)]
pub struct MouseEvent {
    #[prost(int32, tag = "1")]
    pub x: i32,
    #[prost(int32, tag = "2")]
    pub y: i32,
    #[prost(int32, tag = "3")]
    pub buttons: i32,
    #[prost(int32, tag = "4")]
    pub display: i32,
}

#[derive(Clone, PartialEq, Message)]
pub struct WheelEvent {
    #[prost(int32, tag = "1")]
    pub dx: i32,
    #[prost(int32, tag = "2")]
    pub dy: i32,
    #[prost(int32, tag = "3")]
    pub display: i32,
}

#[derive(Clone, PartialEq, Message)]
pub struct KeyboardEvent {
    #[prost(int32, tag = "1")]
    pub code_type: i32,
    #[prost(int32, tag = "2")]
    pub event_type: i32,
    #[prost(int32, tag = "3")]
    pub key_code: i32,
    #[prost(string, tag = "4")]
    pub key: String,
    #[prost(string, tag = "5")]
    pub text: String,
}

pub mod key {
    pub const CODE_USB: i32 = 0;
    pub const CODE_EVDEV: i32 = 1;
    pub const DOWN: i32 = 0;
    pub const UP: i32 = 1;
    pub const PRESS: i32 = 2;
}

#[derive(Clone, PartialEq, Message)]
pub struct AndroidEvent {
    #[prost(int32, tag = "1")]
    pub r#type: i32,
    #[prost(int32, tag = "2")]
    pub code: i32,
    #[prost(int32, tag = "3")]
    pub value: i32,
    #[prost(int32, tag = "4")]
    pub display: i32,
}

#[derive(Clone, PartialEq, Message)]
pub struct InputEvent {
    #[prost(oneof = "input_event::Type", tags = "1, 2, 3, 4, 6")]
    pub r#type: Option<input_event::Type>,
}

pub mod input_event {
    use super::*;

    // Os nomes seguem os campos do .proto do emulador (key_event, touch_event...).
    #[allow(clippy::enum_variant_names)]
    #[derive(Clone, PartialEq, Oneof)]
    pub enum Type {
        #[prost(message, tag = "1")]
        KeyEvent(KeyboardEvent),
        #[prost(message, tag = "2")]
        TouchEvent(TouchEvent),
        #[prost(message, tag = "3")]
        MouseEvent(MouseEvent),
        #[prost(message, tag = "4")]
        AndroidEvent(AndroidEvent),
        #[prost(message, tag = "6")]
        WheelEvent(WheelEvent),
    }
}

// ---- Área de transferência, bateria, GPS, telefonia -----------------------------------------

#[derive(Clone, PartialEq, Message)]
pub struct ClipData {
    #[prost(string, tag = "1")]
    pub text: String,
}

#[derive(Clone, PartialEq, Message)]
pub struct BatteryState {
    #[prost(bool, tag = "1")]
    pub has_battery: bool,
    #[prost(bool, tag = "2")]
    pub is_present: bool,
    /// 0 nenhum, 1 AC, 2 USB, 3 sem fio
    #[prost(int32, tag = "3")]
    pub charger: i32,
    #[prost(int32, tag = "4")]
    pub charge_level: i32,
    #[prost(int32, tag = "5")]
    pub health: i32,
    /// 0 desconhecido, 1 carregando, 2 descarregando, 3 sem carregar, 4 cheia
    #[prost(int32, tag = "6")]
    pub status: i32,
}

#[derive(Clone, PartialEq, Message)]
pub struct GpsState {
    #[prost(bool, tag = "1")]
    pub passive_update: bool,
    #[prost(double, tag = "2")]
    pub latitude: f64,
    #[prost(double, tag = "3")]
    pub longitude: f64,
    #[prost(double, tag = "4")]
    pub speed: f64,
    #[prost(double, tag = "5")]
    pub bearing: f64,
    #[prost(double, tag = "6")]
    pub altitude: f64,
    #[prost(int32, tag = "7")]
    pub satellites: i32,
}

#[derive(Clone, PartialEq, Message)]
pub struct Fingerprint {
    #[prost(bool, tag = "1")]
    pub is_touching: bool,
    #[prost(int32, tag = "2")]
    pub touch_id: i32,
}

#[derive(Clone, PartialEq, Message)]
pub struct PhoneCall {
    /// 0 iniciar chamada, 1 aceitar, 2 rejeitar, 4 desligar
    #[prost(int32, tag = "1")]
    pub operation: i32,
    #[prost(string, tag = "2")]
    pub number: String,
}

#[derive(Clone, PartialEq, Message)]
pub struct PhoneResponse {
    #[prost(int32, tag = "1")]
    pub response: i32,
}

#[derive(Clone, PartialEq, Message)]
pub struct SmsMessage {
    #[prost(string, tag = "1")]
    pub src_address: String,
    #[prost(string, tag = "2")]
    pub text: String,
}

// ---- Imagem / vídeo -------------------------------------------------------------------------

#[derive(Clone, PartialEq, Message)]
pub struct ImageTransport {
    /// 0 = bytes na própria mensagem, 1 = MMAP (memória compartilhada)
    #[prost(int32, tag = "1")]
    pub channel: i32,
    #[prost(string, tag = "2")]
    pub handle: String,
}

#[derive(Clone, PartialEq, Message)]
pub struct Rotation {
    /// 0 retrato, 1 paisagem, 2 retrato invertido, 3 paisagem invertida
    #[prost(int32, tag = "1")]
    pub rotation: i32,
    #[prost(double, tag = "2")]
    pub x_axis: f64,
    #[prost(double, tag = "3")]
    pub y_axis: f64,
    #[prost(double, tag = "4")]
    pub z_axis: f64,
}

#[derive(Clone, PartialEq, Message)]
pub struct ImageFormat {
    /// 0 PNG, 1 RGBA8888, 2 RGB888
    #[prost(int32, tag = "1")]
    pub format: i32,
    #[prost(message, optional, tag = "2")]
    pub rotation: Option<Rotation>,
    #[prost(uint32, tag = "3")]
    pub width: u32,
    #[prost(uint32, tag = "4")]
    pub height: u32,
    #[prost(uint32, tag = "5")]
    pub display: u32,
    #[prost(message, optional, tag = "6")]
    pub transport: Option<ImageTransport>,
}

pub mod img {
    pub const PNG: i32 = 0;
    pub const RGBA8888: i32 = 1;
    pub const RGB888: i32 = 2;
    pub const TRANSPORT_MMAP: i32 = 1;
}

#[derive(Clone, PartialEq, Message)]
pub struct Image {
    #[prost(message, optional, tag = "1")]
    pub format: Option<ImageFormat>,
    #[prost(bytes = "bytes", tag = "4")]
    pub image: Bytes,
    #[prost(uint32, tag = "5")]
    pub seq: u32,
    #[prost(uint64, tag = "6")]
    pub timestamp_us: u64,
}

// ---- Telas e notificações -------------------------------------------------------------------

#[derive(Clone, PartialEq, Message)]
pub struct DisplayConfiguration {
    #[prost(uint32, tag = "1")]
    pub width: u32,
    #[prost(uint32, tag = "2")]
    pub height: u32,
    #[prost(uint32, tag = "3")]
    pub dpi: u32,
    #[prost(uint32, tag = "4")]
    pub flags: u32,
    #[prost(uint32, tag = "5")]
    pub display: u32,
}

#[derive(Clone, PartialEq, Message)]
pub struct DisplayConfigurations {
    #[prost(message, repeated, tag = "1")]
    pub displays: Vec<DisplayConfiguration>,
}

#[derive(Clone, PartialEq, Message)]
pub struct BootCompletedNotification {
    #[prost(int32, tag = "1")]
    pub time: i32,
}

#[derive(Clone, PartialEq, Message)]
pub struct Notification {
    #[prost(message, optional, tag = "5")]
    pub booted: Option<BootCompletedNotification>,
}

// ---- Snapshots (android.emulation.control.SnapshotService) ----------------------------------

#[derive(Clone, PartialEq, Message)]
pub struct SnapshotPackage {
    #[prost(string, tag = "1")]
    pub snapshot_id: String,
    #[prost(bool, tag = "3")]
    pub success: bool,
    #[prost(bytes = "vec", tag = "4")]
    pub err: Vec<u8>,
}

#[derive(Clone, PartialEq, Message)]
pub struct SnapshotFilter {
    /// 0 = só compatíveis, 1 = todos
    #[prost(int32, tag = "1")]
    pub status_filter: i32,
}

#[derive(Clone, PartialEq, Message)]
pub struct SnapshotDetails {
    #[prost(string, tag = "1")]
    pub snapshot_id: String,
    /// 0 compatível, 1 incompatível, 2 carregado
    #[prost(int32, tag = "3")]
    pub status: i32,
    #[prost(uint64, tag = "4")]
    pub size: u64,
}

#[derive(Clone, PartialEq, Message)]
pub struct SnapshotList {
    #[prost(message, repeated, tag = "1")]
    pub snapshots: Vec<SnapshotDetails>,
}
