//! Audio on Linux via PipeWire's command line tools (always installed with
//! PipeWire): `pw-record` captures, `pw-play` plays, and a virtual source made
//! with `pactl` turns a remote microphone into a real system microphone.

use std::{
    io::{Read, Write},
    process::{Child, ChildStdin, Command, Stdio},
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
};

use anyhow::{anyhow, Context, Result};
use txu_core::AudioSource;

pub const RATE: u32 = 48_000;
pub const CHANNELS: u8 = 2;

/// Captures system output or the default microphone as s16le stereo 48 kHz.
pub struct AudioCapture {
    child: Child,
    stop: Arc<AtomicBool>,
    /// Local speakers were muted for this capture (restored on drop).
    unmute: bool,
}

impl AudioCapture {
    /// `on_chunk` receives ~20 ms PCM chunks on a background thread.
    pub fn start(source: AudioSource, mut on_chunk: impl FnMut(&[u8]) + Send + 'static) -> Result<Self> {
        let mut cmd = Command::new("pw-record");
        cmd.args(["--raw", "--rate", "48000", "--channels", "2", "--format", "s16", "--latency", "20ms"]);
        if source == AudioSource::System {
            // Record what the default output plays (its monitor).
            cmd.args(["-P", "{ stream.capture.sink=true }"]);
        }
        cmd.args(["--media-role", "Communication", "-"]);
        let mut child = cmd.stdout(Stdio::piped()).stderr(Stdio::null()).spawn().context("pw-record is not available")?;
        let mut out = child.stdout.take().ok_or_else(|| anyhow!("no stdout"))?;
        let stop = Arc::new(AtomicBool::new(false));
        let stop2 = stop.clone();
        std::thread::Builder::new().name("txu-audio-cap".into()).spawn(move || {
            let mut buf = vec![0u8; 3840]; // 20 ms of 48 kHz stereo s16
            while !stop2.load(Ordering::Relaxed) {
                match out.read_exact(&mut buf) {
                    Ok(()) => on_chunk(&buf),
                    Err(_) => break,
                }
            }
        })?;
        // The other device is the speaker now: mute this PC's speakers (capture is unaffected).
        let mut unmute = false;
        if source == AudioSource::System {
            let muted = Command::new("pactl").args(["get-sink-mute", "@DEFAULT_SINK@"]).output().map(|o| String::from_utf8_lossy(&o.stdout).contains("yes")).unwrap_or(true);
            if !muted && Command::new("pactl").args(["set-sink-mute", "@DEFAULT_SINK@", "1"]).status().is_ok_and(|s| s.success()) {
                unmute = true;
            }
        }
        Ok(Self { child, stop, unmute })
    }
}

impl Drop for AudioCapture {
    fn drop(&mut self) {
        if self.unmute {
            let _ = Command::new("pactl").args(["set-sink-mute", "@DEFAULT_SINK@", "0"]).status();
        }
        self.stop.store(true, Ordering::Relaxed);
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// Plays PCM either to the speakers or into a virtual microphone.
pub struct AudioPlayer {
    child: Child,
    stdin: Option<ChildStdin>,
    modules: Vec<u32>,
    previous_default: Option<String>,
    rate: u32,
    channels: u8,
}

pub const VIRTUAL_MIC: &str = "TrinixUltraMic";

impl AudioPlayer {
    pub fn start(virtual_mic: bool, rate: u32, channels: u8) -> Result<Self> {
        let mut modules = vec![];
        let mut previous_default = None;
        let mut cmd = Command::new("pw-play");
        cmd.args(["--raw", "--rate", &rate.to_string(), "--channels", &channels.to_string(), "--format", "s16", "--latency", "40ms"]);
        if virtual_mic {
            modules = create_virtual_mic()?;
            cmd.args(["--target", VIRTUAL_SINK]);
            // Make it the default microphone while in use (apps on "Default" follow), like Velixa did.
            previous_default = Command::new("pactl").arg("get-default-source").output().ok().map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string()).filter(|s| !s.is_empty() && s != VIRTUAL_MIC);
            let _ = Command::new("pactl").args(["set-default-source", VIRTUAL_MIC]).status();
        }
        cmd.arg("-");
        let mut child = cmd.stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::null()).spawn().context("pw-play is not available")?;
        let stdin = child.stdin.take();
        Ok(Self { child, stdin, modules, previous_default, rate, channels })
    }
    pub fn matches(&self, rate: u32, channels: u8) -> bool {
        self.rate == rate && self.channels == channels
    }
    pub fn write(&mut self, pcm: &[u8]) -> bool {
        self.stdin.as_mut().is_some_and(|s| s.write_all(pcm).is_ok())
    }
}

impl Drop for AudioPlayer {
    fn drop(&mut self) {
        self.stdin.take();
        let _ = self.child.kill();
        let _ = self.child.wait();
        if let Some(prev) = &self.previous_default {
            let _ = Command::new("pactl").args(["set-default-source", prev]).status();
        }
        for m in self.modules.iter().rev() {
            let _ = Command::new("pactl").args(["unload-module", &m.to_string()]).status();
        }
    }
}

const VIRTUAL_SINK: &str = "TrinixUltraMicSink";

fn pactl_load(args: &[&str]) -> Result<u32> {
    let out = Command::new("pactl").arg("load-module").args(args).output().context("pactl is not available")?;
    if !out.status.success() {
        return Err(anyhow!("Could not create the virtual microphone: {}", String::from_utf8_lossy(&out.stderr).trim()));
    }
    String::from_utf8_lossy(&out.stdout).trim().parse().map_err(|_| anyhow!("unexpected pactl output"))
}

/// A hidden sink we play the remote microphone into, plus a microphone
/// ("Trinix Ultra Microphone") that apps can pick, fed from that sink.
fn create_virtual_mic() -> Result<Vec<u32>> {
    let sink = pactl_load(&["module-null-sink", &format!("sink_name={VIRTUAL_SINK}"), "channel_map=mono", "sink_properties=device.description=\"Trinix Ultra Mic (internal)\""])?;
    match pactl_load(&["module-remap-source", &format!("master={VIRTUAL_SINK}.monitor"), &format!("source_name={VIRTUAL_MIC}"), "channel_map=mono", "source_properties=device.description=\"Trinix Ultra Microphone\""]) {
        Ok(src) => Ok(vec![sink, src]),
        Err(e) => {
            let _ = Command::new("pactl").args(["unload-module", &sink.to_string()]).status();
            Err(e)
        }
    }
}

/// The virtual microphone needs no driver on Linux (PipeWire).
pub fn virtual_mic_ready() -> bool {
    true
}

pub const MIC_NAME: &str = "Trinix Ultra Microphone";

pub fn install_virtual_mic() -> Result<()> {
    Ok(())
}

/// Remove virtual-mic modules left behind by a previous run that was killed.
pub fn cleanup() {
    let Ok(out) = Command::new("pactl").args(["list", "short", "modules"]).output() else { return };
    for line in String::from_utf8_lossy(&out.stdout).lines() {
        if line.contains(VIRTUAL_SINK) || line.contains(VIRTUAL_MIC) {
            if let Some(id) = line.split_whitespace().next() {
                let _ = Command::new("pactl").args(["unload-module", id]).status();
            }
        }
    }
}

pub fn available() -> bool {
    Command::new("pw-play").arg("--version").stdout(Stdio::null()).stderr(Stdio::null()).status().is_ok()
}
