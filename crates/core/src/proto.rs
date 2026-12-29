//! Trinix Ultra wire protocol (version 1).
//!
//! Every message on an encrypted peer connection is a frame:
//! `u32 length (big endian, counts kind + payload) | u8 kind | payload`.
//! Control and input payloads are UTF-8 JSON so every platform (Rust desktop,
//! Java on Android) can read them without generated code. Media and file data
//! use small fixed binary headers. See docs/PROTOCOL.md.

use serde::{Deserialize, Serialize};

fn one() -> f32 {
    1.0
}

pub const PROTOCOL_VERSION: u32 = 1;
pub const DEFAULT_PORT: u16 = 38400;
pub const DISCOVERY_PORT: u16 = 38401;
/// Largest frame accepted from a peer (kind + payload).
pub const MAX_FRAME: usize = 16 * 1024 * 1024;
/// Size of a file transfer chunk payload.
pub const FILE_CHUNK: usize = 256 * 1024;

/// Frame kinds.
pub mod kind {
    /// Node-internal keepalive. Never delivered to applications.
    pub const KEEPALIVE: u8 = 0;
    /// JSON [`super::Ctrl`].
    pub const CTRL: u8 = 1;
    /// JSON [`super::InputEvent`].
    pub const INPUT: u8 = 2;
    /// `u32 stream | u64 pts_us | u8 flags (bit0 = keyframe) | H.264 Annex-B access unit`.
    pub const VIDEO: u8 = 3;
    /// `u8 source (0 system audio, 1 microphone) | u32 sample_rate | u8 channels | s16le PCM`.
    pub const AUDIO: u8 = 4;
    /// `u64 transfer id | u64 offset | bytes`.
    pub const FILE: u8 = 5;
    /// PNG encoded clipboard image.
    pub const CLIP_IMAGE: u8 = 6;
}

/// Delivery priority used by the per-peer outbox.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Priority {
    /// Control, input, clipboard. Never dropped.
    High,
    /// Audio. Oldest dropped when congested.
    Audio,
    /// Video. Dropped up to the next keyframe when congested.
    Video,
    /// File chunks. Sender waits for space (backpressure).
    Bulk,
}

pub fn priority_of(kind: u8) -> Priority {
    match kind {
        kind::VIDEO => Priority::Video,
        kind::AUDIO => Priority::Audio,
        kind::FILE => Priority::Bulk,
        _ => Priority::High,
    }
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq, Hash)]
#[serde(rename_all = "lowercase")]
pub enum DeviceKind {
    Linux,
    Windows,
    Android,
}

impl DeviceKind {
    pub fn current() -> Self {
        if cfg!(target_os = "android") {
            Self::Android
        } else if cfg!(windows) {
            Self::Windows
        } else {
            Self::Linux
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            Self::Linux => "Linux",
            Self::Windows => "Windows",
            Self::Android => "Android",
        }
    }
}

/// Audio sources a device can stream.
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq, Hash)]
#[serde(rename_all = "lowercase")]
pub enum AudioSource {
    /// Everything the device is playing (speaker output).
    System,
    /// The device microphone.
    Mic,
}

impl AudioSource {
    pub fn code(self) -> u8 {
        match self {
            Self::System => 0,
            Self::Mic => 1,
        }
    }
    pub fn from_code(code: u8) -> Option<Self> {
        match code {
            0 => Some(Self::System),
            1 => Some(Self::Mic),
            _ => None,
        }
    }
}

/// Screen edge, used for keyboard/mouse sharing layout.
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq, Hash)]
#[serde(rename_all = "lowercase")]
pub enum Edge {
    Left,
    Right,
    Top,
    Bottom,
}

impl Edge {
    pub fn opposite(self) -> Self {
        match self {
            Self::Left => Self::Right,
            Self::Right => Self::Left,
            Self::Top => Self::Bottom,
            Self::Bottom => Self::Top,
        }
    }
    pub const ALL: [Edge; 4] = [Edge::Left, Edge::Right, Edge::Top, Edge::Bottom];
    pub fn label(self) -> &'static str {
        match self {
            Self::Left => "left",
            Self::Right => "right",
            Self::Top => "above",
            Self::Bottom => "below",
        }
    }
}

/// How a PC uses another device as its display (the Win+P choices).
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq, Hash)]
#[serde(rename_all = "snake_case")]
pub enum DisplayMode {
    /// The other device is an extra monitor.
    Extend,
    /// The other device shows a copy of the PC's screen.
    Duplicate,
    /// Extend, with the PC's own screens switched off.
    Only,
}

/// Capabilities a device advertises.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct Caps {
    /// Can share its screen.
    #[serde(default)]
    pub screen: bool,
    /// Can be controlled (inject input).
    #[serde(default)]
    pub control: bool,
    /// Can act as keyboard/mouse source for edge sharing.
    #[serde(default)]
    pub kvm_source: bool,
    #[serde(default)]
    pub clipboard: bool,
    #[serde(default)]
    pub files: bool,
    /// Sources this device can stream.
    #[serde(default)]
    pub audio_out: Vec<AudioSource>,
    /// Can play received audio.
    #[serde(default)]
    pub audio_play: bool,
    /// Can expose a received microphone as a system microphone.
    #[serde(default)]
    pub virtual_mic: bool,
    /// Can create a virtual display when casting, so the OS display settings
    /// decide extend or duplicate (Linux Wayland portals).
    #[serde(default)]
    pub virtual_display: bool,
    /// Ways this device can show its screen on another one (empty: only a plain cast).
    #[serde(default)]
    pub display_modes: Vec<DisplayMode>,
}

/// Control messages (frame kind CTRL).
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(tag = "t", rename_all = "snake_case")]
pub enum Ctrl {
    /// Device description; sent after connecting and whenever it changes.
    Info {
        name: String,
        kind: DeviceKind,
        /// Primary screen size in physical pixels.
        w: u32,
        h: u32,
        caps: Caps,
        /// Physical pixels per logical pixel (Android density, desktop scale).
        #[serde(default = "one")]
        density: f32,
        #[serde(default)]
        version: String,
    },
    /// The shared desk layout (newest revision wins).
    Desk { desk: crate::desk::Desk },
    /// Viewer asks the peer to stream its screen. `control` asks for input rights.
    ViewRequest {
        #[serde(default)]
        control: bool,
        /// Create a new virtual monitor for the viewer (Second screen role)
        /// instead of mirroring an existing one.
        #[serde(default)]
        extend: bool,
    },
    /// Host accepted; video frames for `stream` follow.
    ViewStarted {
        stream: u32,
        w: u32,
        h: u32,
        control: bool,
    },
    /// Host could not or would not share.
    ViewDenied { reason: String },
    /// Either side ends viewing.
    ViewStop {
        #[serde(default)]
        reason: String,
    },
    /// Viewer needs a keyframe (decoder reset or dropped data).
    Keyframe,
    /// Viewer feedback for rate adaptation.
    Stats {
        /// Frames decoded per second.
        fps: f32,
        /// Frames dropped since last report.
        #[serde(default)]
        dropped: u32,
    },
    /// Keyboard/mouse sharing: pointer entered this device at normalized position.
    KvmEnter { x: f32, y: f32, edge: Edge },
    /// Keyboard/mouse sharing: control returned to the source.
    KvmLeave,
    /// Text clipboard content.
    ClipText { text: String },
    /// A file transfer starts; FILE frames follow.
    FileOffer { id: u64, name: String, size: u64 },
    /// All bytes sent; receiver verifies the SHA-256 (hex).
    FileDone { id: u64, sha256: String },
    /// Receiver result.
    FileResult {
        id: u64,
        ok: bool,
        #[serde(default)]
        message: String,
    },
    /// Either side cancels.
    FileCancel {
        id: u64,
        #[serde(default)]
        reason: String,
    },
    /// Receiver asks the peer to start/stop streaming an audio source to it.
    AudioRequest { source: AudioSource, on: bool },
    /// Source reports the state of an audio stream.
    AudioState {
        source: AudioSource,
        on: bool,
        #[serde(default)]
        error: String,
    },
    /// Viewer asks the PC to show its screen here in this mode.
    DisplaySet { mode: DisplayMode },
    /// The PC reports its mode. `confirm_secs` > 0: its own screens just went
    /// off and come back after that time unless the viewer answers.
    DisplayState {
        mode: DisplayMode,
        #[serde(default)]
        confirm_secs: u32,
    },
    /// Viewer's answer to `confirm_secs`.
    DisplayKeep { keep: bool },
    /// Free-form notice shown to the user.
    Notice { text: String },
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum MouseButton {
    Left,
    Right,
    Middle,
    Back,
    Forward,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum TouchPhase {
    Down,
    Move,
    Up,
    Cancel,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum SystemAction {
    Back,
    Home,
    Recents,
}

/// Input events (frame kind INPUT). Coordinates are normalized 0..1 of the
/// receiving screen. Key codes are Linux evdev key codes on every platform.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(tag = "e", rename_all = "snake_case")]
pub enum InputEvent {
    Abs { x: f32, y: f32 },
    Rel { dx: f32, dy: f32 },
    Button { b: MouseButton, d: bool },
    /// Scroll in wheel notches (positive dy = scroll content up / wheel away from user).
    Wheel { dx: f32, dy: f32 },
    Key { c: u32, d: bool },
    Text { s: String },
    Touch { id: u32, ph: TouchPhase, x: f32, y: f32 },
    Action { a: SystemAction },
    ReleaseAll,
}

/// Messages exchanged before a session is established (inside TLS, kind CTRL).
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "t", rename_all = "snake_case")]
pub enum Handshake {
    Hello {
        v: u32,
        id: String,
        name: String,
        kind: DeviceKind,
        /// "pair" or "resume".
        mode: String,
    },
    /// SPAKE2 message (base64).
    Spake { msg: String },
    /// Key confirmation (hex HMAC).
    Confirm { mac: String },
    Welcome {
        id: String,
        name: String,
        kind: DeviceKind,
    },
    Reject { reason: String },
}

/// Raw frame.
#[derive(Clone, Debug)]
pub struct Frame {
    pub kind: u8,
    pub data: Vec<u8>,
}

impl Frame {
    pub fn ctrl(msg: &Ctrl) -> Self {
        Self { kind: kind::CTRL, data: serde_json::to_vec(msg).expect("ctrl serializes") }
    }
    pub fn input(ev: &InputEvent) -> Self {
        Self { kind: kind::INPUT, data: serde_json::to_vec(ev).expect("input serializes") }
    }
    pub fn video(stream: u32, pts_us: u64, key: bool, annexb: &[u8]) -> Self {
        let mut data = Vec::with_capacity(13 + annexb.len());
        data.extend_from_slice(&stream.to_be_bytes());
        data.extend_from_slice(&pts_us.to_be_bytes());
        data.push(key as u8);
        data.extend_from_slice(annexb);
        Self { kind: kind::VIDEO, data }
    }
    pub fn audio(source: AudioSource, rate: u32, channels: u8, pcm: &[u8]) -> Self {
        let mut data = Vec::with_capacity(6 + pcm.len());
        data.push(source.code());
        data.extend_from_slice(&rate.to_be_bytes());
        data.push(channels);
        data.extend_from_slice(pcm);
        Self { kind: kind::AUDIO, data }
    }
    pub fn file(id: u64, offset: u64, bytes: &[u8]) -> Self {
        let mut data = Vec::with_capacity(16 + bytes.len());
        data.extend_from_slice(&id.to_be_bytes());
        data.extend_from_slice(&offset.to_be_bytes());
        data.extend_from_slice(bytes);
        Self { kind: kind::FILE, data }
    }
    pub fn is_keyframe(&self) -> bool {
        self.kind == kind::VIDEO && self.data.len() > 12 && self.data[12] & 1 == 1
    }
    pub fn parse_ctrl(&self) -> Option<Ctrl> {
        (self.kind == kind::CTRL).then(|| serde_json::from_slice(&self.data).ok()).flatten()
    }
    pub fn parse_input(&self) -> Option<InputEvent> {
        (self.kind == kind::INPUT).then(|| serde_json::from_slice(&self.data).ok()).flatten()
    }
    /// (stream, pts_us, keyframe, annexb)
    pub fn parse_video(&self) -> Option<(u32, u64, bool, &[u8])> {
        if self.kind != kind::VIDEO || self.data.len() < 13 {
            return None;
        }
        let d = &self.data;
        Some((
            u32::from_be_bytes(d[0..4].try_into().ok()?),
            u64::from_be_bytes(d[4..12].try_into().ok()?),
            d[12] & 1 == 1,
            &d[13..],
        ))
    }
    /// (source, rate, channels, pcm)
    pub fn parse_audio(&self) -> Option<(AudioSource, u32, u8, &[u8])> {
        if self.kind != kind::AUDIO || self.data.len() < 6 {
            return None;
        }
        let d = &self.data;
        Some((
            AudioSource::from_code(d[0])?,
            u32::from_be_bytes(d[1..5].try_into().ok()?),
            d[5],
            &d[6..],
        ))
    }
    /// (id, offset, bytes)
    pub fn parse_file(&self) -> Option<(u64, u64, &[u8])> {
        if self.kind != kind::FILE || self.data.len() < 16 {
            return None;
        }
        let d = &self.data;
        Some((
            u64::from_be_bytes(d[0..8].try_into().ok()?),
            u64::from_be_bytes(d[8..16].try_into().ok()?),
            &d[16..],
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn ctrl_json_shape() {
        let f = Frame::ctrl(&Ctrl::AudioRequest { source: AudioSource::Mic, on: true });
        assert_eq!(std::str::from_utf8(&f.data).unwrap(), r#"{"t":"audio_request","source":"mic","on":true}"#);
        assert_eq!(f.parse_ctrl(), Some(Ctrl::AudioRequest { source: AudioSource::Mic, on: true }));
        let i = Frame::input(&InputEvent::Key { c: 30, d: true });
        assert_eq!(std::str::from_utf8(&i.data).unwrap(), r#"{"e":"key","c":30,"d":true}"#);
    }
    #[test]
    fn display_json_shape_matches_android() {
        let f = Frame::ctrl(&Ctrl::DisplaySet { mode: DisplayMode::Only });
        assert_eq!(std::str::from_utf8(&f.data).unwrap(), r#"{"t":"display_set","mode":"only"}"#);
        let old: Caps = serde_json::from_str(r#"{"screen":true}"#).unwrap();
        assert!(old.display_modes.is_empty(), "older devices advertise no modes");
    }
    #[test]
    fn binary_roundtrip() {
        let v = Frame::video(7, 99, true, &[0, 0, 0, 1, 0x65]);
        assert!(v.is_keyframe());
        assert_eq!(v.parse_video().unwrap(), (7, 99, true, &[0u8, 0, 0, 1, 0x65][..]));
        let a = Frame::audio(AudioSource::System, 48000, 2, &[1, 2, 3, 4]);
        assert_eq!(a.parse_audio().unwrap(), (AudioSource::System, 48000, 2, &[1u8, 2, 3, 4][..]));
        let f = Frame::file(5, 10, b"abc");
        assert_eq!(f.parse_file().unwrap(), (5, 10, &b"abc"[..]));
    }
}
