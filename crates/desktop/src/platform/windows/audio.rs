//! Audio on Windows via WASAPI (cpal): loopback capture of the speakers,
//! microphone capture, playback to speakers or into VB-CABLE as a virtual mic.

use std::{
    collections::VecDeque,
    sync::{Arc, Mutex},
};

use anyhow::{anyhow, Context, Result};
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use txu_core::AudioSource;

pub const RATE: u32 = 48_000;
pub const CHANNELS: u8 = 2;

pub fn cleanup() {}

/// The virtual microphone driver (VB-CABLE) is installed.
pub fn virtual_mic_ready() -> bool {
    cpal::default_host().output_devices().map(|mut d| d.any(|d| d.name().map(|n| n.contains("CABLE Input")).unwrap_or(false))).unwrap_or(false)
}

/// Name apps show for the virtual microphone.
pub const MIC_NAME: &str = "CABLE Output (VB-Audio Virtual Cable)";

/// One click: run the bundled VB-CABLE setup (Windows asks for admin once).
pub fn install_virtual_mic() -> Result<()> {
    let dir = std::env::current_exe()?.parent().map(|p| p.join("VB-CABLE")).ok_or_else(|| anyhow!("app folder not found"))?;
    let setup = dir.join("VBCABLE_Setup_x64.exe");
    if !setup.exists() {
        return Err(anyhow!("The driver files are missing next to the app; reinstall Trinix Ultra"));
    }
    let script = format!("Start-Process -Verb RunAs -Wait -FilePath '{}' -ArgumentList '-i','-h'", setup.display());
    let status = std::process::Command::new("powershell").args(["-NoProfile", "-WindowStyle", "Hidden", "-Command", &script]).status()?;
    if !status.success() {
        return Err(anyhow!("Installation was cancelled"));
    }
    Ok(())
}

/// cpal streams are not Send on Windows; keep them on their own thread.
struct StreamThread {
    stop: Arc<Mutex<bool>>,
}

impl Drop for StreamThread {
    fn drop(&mut self) {
        *self.stop.lock().unwrap() = true;
    }
}

fn hold<F: FnOnce() -> Result<cpal::Stream> + Send + 'static>(make: F) -> Result<StreamThread> {
    let stop = Arc::new(Mutex::new(false));
    let s2 = stop.clone();
    let (tx, rx) = std::sync::mpsc::sync_channel(1);
    std::thread::spawn(move || match make() {
        Ok(stream) => {
            let ok = stream.play().map_err(|e| anyhow!("{e}"));
            let failed = ok.is_err();
            let _ = tx.send(ok);
            if failed {
                return;
            }
            while !*s2.lock().unwrap() {
                std::thread::sleep(std::time::Duration::from_millis(100));
            }
            drop(stream);
        }
        Err(e) => {
            let _ = tx.send(Err(e));
        }
    });
    rx.recv().map_err(|_| anyhow!("audio thread failed"))??;
    Ok(StreamThread { stop })
}

/// Captures speaker output (loopback) or the default microphone as s16le stereo 48 kHz.
pub struct AudioCapture {
    _t: StreamThread,
}

impl AudioCapture {
    pub fn start(source: AudioSource, on_chunk: impl FnMut(&[u8]) + Send + 'static) -> Result<Self> {
        let on_chunk = Arc::new(Mutex::new(on_chunk));
        let t = hold(move || {
            let host = cpal::default_host();
            let device = match source {
                // WASAPI loopback: an input stream on the output device.
                AudioSource::System => host.default_output_device().context("no speakers found")?,
                AudioSource::Mic => host.default_input_device().context("no microphone found")?,
            };
            let cfg = match source {
                AudioSource::System => device.default_output_config()?,
                AudioSource::Mic => device.default_input_config()?,
            };
            let in_rate = cfg.sample_rate().0;
            let in_ch = cfg.channels() as usize;
            let mut buf: Vec<u8> = Vec::with_capacity(7680);
            let mut pos = 0.0f64;
            let step = in_rate as f64 / RATE as f64;
            let cb = on_chunk.clone();
            let err = |e| log::warn!("audio capture: {e}");
            let stream = device.build_input_stream(
                &cfg.config(),
                move |data: &[f32], _: &cpal::InputCallbackInfo| {
                    let frames = data.len() / in_ch.max(1);
                    // Resample (nearest) to 48 kHz stereo s16.
                    while (pos as usize) < frames {
                        let i = pos as usize * in_ch;
                        let l = data[i];
                        let r = if in_ch > 1 { data[i + 1] } else { l };
                        for v in [l, r] {
                            buf.extend_from_slice(&((v.clamp(-1.0, 1.0) * 32767.0) as i16).to_le_bytes());
                        }
                        pos += step;
                        if buf.len() >= 3840 {
                            (cb.lock().unwrap())(&buf);
                            buf.clear();
                        }
                    }
                    pos -= frames as f64;
                },
                err,
                None,
            )?;
            Ok(stream)
        })?;
        Ok(Self { _t: t })
    }
}

/// Plays PCM to the speakers, or into VB-CABLE so apps can use it as a microphone.
pub struct AudioPlayer {
    _t: StreamThread,
    queue: Arc<Mutex<VecDeque<f32>>>,
    rate: u32,
    channels: u8,
}

impl AudioPlayer {
    pub fn start(virtual_mic: bool, rate: u32, channels: u8) -> Result<Self> {
        let queue = Arc::new(Mutex::new(VecDeque::<f32>::new()));
        let q = queue.clone();
        let t = hold(move || {
            let host = cpal::default_host();
            let device = if virtual_mic {
                host.output_devices()?
                    .find(|d| d.name().map(|n| n.contains("CABLE Input")).unwrap_or(false))
                    .ok_or_else(|| anyhow!("The virtual microphone driver is not installed yet: switch the option on again and choose Install"))?
            } else {
                host.default_output_device().context("no speakers found")?
            };
            let cfg = device.default_output_config()?;
            let out_rate = cfg.sample_rate().0;
            let out_ch = cfg.channels() as usize;
            let in_ch = channels.max(1) as usize;
            let step = rate as f64 / out_rate as f64;
            let mut pos = 0.0f64;
            let stream = device.build_output_stream(
                &cfg.config(),
                move |out: &mut [f32], _: &cpal::OutputCallbackInfo| {
                    let mut q = q.lock().unwrap();
                    // Keep latency bounded (~200 ms).
                    let max = (rate as usize * in_ch) / 5;
                    if q.len() > max {
                        let drop = q.len() - max / 2;
                        q.drain(..drop - drop % in_ch);
                    }
                    for frame in out.chunks_mut(out_ch) {
                        let idx = pos as usize * in_ch;
                        let (l, r) = if idx + in_ch <= q.len() { (q[idx], q[idx + in_ch - 1]) } else { (0.0, 0.0) };
                        for (c, s) in frame.iter_mut().enumerate() {
                            *s = if c % 2 == 0 { l } else { r };
                        }
                        pos += step;
                    }
                    let consumed = (pos as usize * in_ch).min(q.len());
                    q.drain(..consumed);
                    pos -= pos.floor();
                },
                |e| log::warn!("audio playback: {e}"),
                None,
            )?;
            Ok(stream)
        })?;
        Ok(Self { _t: t, queue, rate, channels })
    }

    pub fn matches(&self, rate: u32, channels: u8) -> bool {
        self.rate == rate && self.channels == channels
    }

    pub fn write(&mut self, pcm: &[u8]) -> bool {
        let mut q = self.queue.lock().unwrap();
        q.extend(pcm.chunks_exact(2).map(|b| i16::from_le_bytes([b[0], b[1]]) as f32 / 32768.0));
        true
    }
}
