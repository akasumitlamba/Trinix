//! PipeWire video stream consumer (adapted from Trinix host-linux).

use std::{
    os::fd::OwnedFd,
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc, Arc,
    },
    thread::JoinHandle,
    time::Duration,
};

use anyhow::{anyhow, Result};
use pipewire::{self as pw, properties::properties, spa};

/// Tightly packed BGRA frame.
pub struct RawFrame {
    pub w: u32,
    pub h: u32,
    pub bgra: Vec<u8>,
}

pub struct Capture {
    frames: std::sync::Mutex<mpsc::Receiver<RawFrame>>,
    stop: Arc<AtomicBool>,
    worker: Option<JoinHandle<()>>,
}

#[derive(Clone, Copy)]
enum Fmt {
    Bgrx,
    Rgbx,
}

impl Capture {
    pub fn start(fd: OwnedFd, node: u32) -> Result<Self> {
        let (tx, frames) = mpsc::sync_channel(2);
        let (ready_tx, ready_rx) = mpsc::sync_channel(1);
        let stop = Arc::new(AtomicBool::new(false));
        let stop2 = stop.clone();
        let worker = std::thread::Builder::new().name("txu-pipewire".into()).spawn(move || {
            if let Err(e) = receive(fd, node, tx, &ready_tx, &stop2) {
                log::warn!("pipewire: {e}");
                let _ = ready_tx.try_send(Err(e.to_string()));
            }
        })?;
        match ready_rx.recv_timeout(Duration::from_secs(10)) {
            Ok(Ok(())) => Ok(Self { frames: std::sync::Mutex::new(frames), stop, worker: Some(worker) }),
            Ok(Err(e)) => Err(anyhow!(e)),
            Err(_) => Err(anyhow!("screen stream did not start")),
        }
    }

    /// Next frame or None on timeout. Err when the stream ended.
    pub fn next(&self, timeout: Duration) -> Result<Option<RawFrame>> {
        let frames = self.frames.lock().unwrap();
        match frames.recv_timeout(timeout) {
            Ok(f) => {
                // Always use the newest frame.
                let mut f = f;
                while let Ok(n) = frames.try_recv() {
                    f = n;
                }
                Ok(Some(f))
            }
            Err(mpsc::RecvTimeoutError::Timeout) => Ok(None),
            Err(mpsc::RecvTimeoutError::Disconnected) => Err(anyhow!("screen stream ended")),
        }
    }
}

impl Drop for Capture {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(w) = self.worker.take() {
            let _ = w.join();
        }
    }
}

fn convert(bytes: &[u8], w: u32, h: u32, stride: i32, fmt: Fmt) -> Option<RawFrame> {
    let row = (w as usize).checked_mul(4)?;
    let rows = h as usize;
    let stride = usize::try_from(stride).ok()?;
    if row == 0 || rows == 0 || stride < row || bytes.len() < stride * (rows - 1) + row {
        return None;
    }
    let mut out = Vec::with_capacity(row * rows);
    for y in 0..rows {
        let src = &bytes[y * stride..y * stride + row];
        match fmt {
            Fmt::Bgrx => out.extend_from_slice(src),
            Fmt::Rgbx => {
                for p in src.chunks_exact(4) {
                    out.extend_from_slice(&[p[2], p[1], p[0], 255]);
                }
            }
        }
    }
    Some(RawFrame { w, h, bgra: out })
}

fn receive(fd: OwnedFd, node: u32, frames: mpsc::SyncSender<RawFrame>, ready: &mpsc::SyncSender<Result<(), String>>, stop: &AtomicBool) -> Result<(), Box<dyn std::error::Error>> {
    pw::init();
    let mainloop = pw::main_loop::MainLoop::new(None)?;
    let context = pw::context::Context::new(&mainloop)?;
    let core = context.connect_fd(fd, None)?;
    let stream = pw::stream::Stream::new(&core, "Trinix Ultra", properties! { *pw::keys::MEDIA_TYPE => "Video", *pw::keys::MEDIA_CATEGORY => "Capture", *pw::keys::MEDIA_ROLE => "Screen" })?;
    let failed = std::rc::Rc::new(std::cell::RefCell::new(None::<String>));
    let f2 = failed.clone();
    let _core_listener = core.add_listener_local().error(move |_, _, _, msg| *f2.borrow_mut() = Some(msg.to_string())).register();
    let f3 = failed.clone();
    let _listener = stream
        .add_local_listener_with_user_data(spa::param::video::VideoInfoRaw::default())
        .state_changed(move |_, _, _, state| {
            if let pw::stream::StreamState::Error(e) = state {
                *f3.borrow_mut() = Some(e.to_string());
            }
        })
        .param_changed(|_, format, id, param| {
            if id == spa::param::ParamType::Format.as_raw() {
                *format = Default::default();
                if let Some(param) = param {
                    let _ = format.parse(param);
                }
            }
        })
        .process(move |stream, info| {
            let Some(mut buffer) = stream.dequeue_buffer() else { return };
            let Some(data) = buffer.datas_mut().first_mut() else { return };
            let fmt = match info.format() {
                spa::param::video::VideoFormat::BGRx | spa::param::video::VideoFormat::BGRA => Fmt::Bgrx,
                spa::param::video::VideoFormat::RGBx | spa::param::video::VideoFormat::RGBA => Fmt::Rgbx,
                _ => return,
            };
            let offset = data.chunk().offset() as usize;
            let size = data.chunk().size() as usize;
            let stride = data.chunk().stride();
            let Some(bytes) = data.data() else { return };
            let Some(bytes) = bytes.get(offset..offset.saturating_add(size)) else { return };
            if let Some(frame) = convert(bytes, info.size().width, info.size().height, stride, fmt) {
                let _ = frames.try_send(frame);
            }
        })
        .register()?;
    let object = spa::pod::object!(
        spa::utils::SpaTypes::ObjectParamFormat,
        spa::param::ParamType::EnumFormat,
        spa::pod::property!(spa::param::format::FormatProperties::MediaType, Id, spa::param::format::MediaType::Video),
        spa::pod::property!(spa::param::format::FormatProperties::MediaSubtype, Id, spa::param::format::MediaSubtype::Raw),
        spa::pod::property!(
            spa::param::format::FormatProperties::VideoFormat,
            Choice,
            Enum,
            Id,
            spa::param::video::VideoFormat::BGRx,
            spa::param::video::VideoFormat::BGRx,
            spa::param::video::VideoFormat::RGBx,
            spa::param::video::VideoFormat::BGRA,
            spa::param::video::VideoFormat::RGBA
        ),
        spa::pod::property!(
            spa::param::format::FormatProperties::VideoFramerate,
            Choice,
            Range,
            Fraction,
            spa::utils::Fraction { num: 30, denom: 1 },
            spa::utils::Fraction { num: 0, denom: 1 },
            spa::utils::Fraction { num: 60, denom: 1 }
        )
    );
    let bytes = spa::pod::serialize::PodSerializer::serialize(std::io::Cursor::new(Vec::new()), &spa::pod::Value::Object(object))?.0.into_inner();
    let mut params = [spa::pod::Pod::from_bytes(&bytes).ok_or("invalid format pod")?];
    stream.connect(spa::utils::Direction::Input, Some(node), pw::stream::StreamFlags::AUTOCONNECT | pw::stream::StreamFlags::MAP_BUFFERS, &mut params)?;
    let _ = ready.send(Ok(()));
    while !stop.load(Ordering::Relaxed) {
        mainloop.loop_().iterate(Duration::from_millis(10));
        if let Some(e) = failed.borrow_mut().take() {
            return Err(e.into());
        }
    }
    Ok(())
}
