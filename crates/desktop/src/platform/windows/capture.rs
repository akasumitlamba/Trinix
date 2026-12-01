//! Primary-monitor capture with DXGI Desktop Duplication (Windows 8+).

use std::{
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc, Arc, Mutex,
    },
    time::Duration,
};

use anyhow::{anyhow, Result};
use windows::{
    core::Interface,
    Win32::{
        Foundation::HMODULE,
        Graphics::{
            Direct3D::D3D_DRIVER_TYPE_HARDWARE,
            Direct3D11::{
                D3D11CreateDevice, ID3D11Device, ID3D11DeviceContext, ID3D11Texture2D, D3D11_CPU_ACCESS_READ, D3D11_CREATE_DEVICE_BGRA_SUPPORT, D3D11_MAPPED_SUBRESOURCE, D3D11_MAP_READ,
                D3D11_SDK_VERSION, D3D11_TEXTURE2D_DESC, D3D11_USAGE_STAGING,
            },
            Dxgi::{IDXGIDevice, IDXGIOutput1, IDXGIOutputDuplication, IDXGIResource, DXGI_ERROR_ACCESS_LOST, DXGI_ERROR_WAIT_TIMEOUT, DXGI_OUTDUPL_FRAME_INFO},
        },
    },
};

/// Tightly packed BGRA frame.
pub struct RawFrame {
    pub w: u32,
    pub h: u32,
    pub bgra: Vec<u8>,
}

/// (left, top, width, height) of the captured monitor in virtual-desktop pixels.
pub type MonitorRect = (i32, i32, i32, i32);

pub struct Duplication {
    frames: Mutex<mpsc::Receiver<RawFrame>>,
    stop: Arc<AtomicBool>,
    rect: Arc<Mutex<MonitorRect>>,
}

impl Duplication {
    pub fn start() -> Result<Self> {
        let (tx, rx) = mpsc::sync_channel(2);
        let (ready_tx, ready_rx) = mpsc::sync_channel(1);
        let stop = Arc::new(AtomicBool::new(false));
        let rect = Arc::new(Mutex::new((0, 0, 1920, 1080)));
        let (s, r) = (stop.clone(), rect.clone());
        std::thread::Builder::new().name("txu-dxgi".into()).spawn(move || {
            let mut first = true;
            while !s.load(Ordering::Relaxed) {
                match run(&tx, &s, &r, &ready_tx, first) {
                    Ok(()) => break,
                    Err(e) if first => {
                        let _ = ready_tx.send(Err(e.to_string()));
                        break;
                    }
                    Err(e) => {
                        // Desktop switch, resolution change, UAC prompt: recreate.
                        log::info!("screen capture restarting: {e}");
                        std::thread::sleep(Duration::from_millis(300));
                    }
                }
                first = false;
            }
        })?;
        match ready_rx.recv_timeout(Duration::from_secs(10)) {
            Ok(Ok(())) => Ok(Self { frames: Mutex::new(rx), stop, rect }),
            Ok(Err(e)) => Err(anyhow!("Screen capture: {e}")),
            Err(_) => Err(anyhow!("Screen capture did not start")),
        }
    }

    pub fn next(&self, timeout: Duration) -> Result<Option<RawFrame>> {
        let rx = self.frames.lock().unwrap();
        match rx.recv_timeout(timeout) {
            Ok(mut f) => {
                while let Ok(n) = rx.try_recv() {
                    f = n;
                }
                Ok(Some(f))
            }
            Err(mpsc::RecvTimeoutError::Timeout) => Ok(None),
            Err(mpsc::RecvTimeoutError::Disconnected) => Err(anyhow!("screen capture ended")),
        }
    }

    pub fn monitor_rect(&self) -> MonitorRect {
        *self.rect.lock().unwrap()
    }
}

impl Drop for Duplication {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

fn run(tx: &mpsc::SyncSender<RawFrame>, stop: &AtomicBool, rect: &Mutex<MonitorRect>, ready: &mpsc::SyncSender<Result<(), String>>, first: bool) -> windows::core::Result<()> {
    unsafe {
        let mut device: Option<ID3D11Device> = None;
        let mut ctx: Option<ID3D11DeviceContext> = None;
        D3D11CreateDevice(None, D3D_DRIVER_TYPE_HARDWARE, HMODULE::default(), D3D11_CREATE_DEVICE_BGRA_SUPPORT, None, D3D11_SDK_VERSION, Some(&mut device), None, Some(&mut ctx))?;
        let device = device.ok_or_else(|| windows::core::Error::from_win32())?;
        let ctx = ctx.ok_or_else(|| windows::core::Error::from_win32())?;
        let dxgi: IDXGIDevice = device.cast()?;
        let adapter = dxgi.GetAdapter()?;
        let output = adapter.EnumOutputs(0)?;
        let desc = output.GetDesc()?;
        let r = desc.DesktopCoordinates;
        *rect.lock().unwrap() = (r.left, r.top, r.right - r.left, r.bottom - r.top);
        let output1: IDXGIOutput1 = output.cast()?;
        let dup: IDXGIOutputDuplication = output1.DuplicateOutput(&device)?;
        if first {
            let _ = ready.send(Ok(()));
        }
        let mut staging: Option<(ID3D11Texture2D, u32, u32)> = None;
        while !stop.load(Ordering::Relaxed) {
            let mut info = DXGI_OUTDUPL_FRAME_INFO::default();
            let mut res: Option<IDXGIResource> = None;
            match dup.AcquireNextFrame(100, &mut info, &mut res) {
                Ok(()) => {}
                Err(e) if e.code() == DXGI_ERROR_WAIT_TIMEOUT => continue,
                Err(e) if e.code() == DXGI_ERROR_ACCESS_LOST => return Err(e),
                Err(e) => return Err(e),
            }
            let result = (|| -> windows::core::Result<()> {
                if info.LastPresentTime == 0 {
                    return Ok(()); // pointer-only update
                }
                let Some(res) = res.as_ref() else { return Ok(()) };
                let tex: ID3D11Texture2D = res.cast()?;
                let mut d = D3D11_TEXTURE2D_DESC::default();
                tex.GetDesc(&mut d);
                if staging.as_ref().is_none_or(|s| s.1 != d.Width || s.2 != d.Height) {
                    let mut sd = d;
                    sd.Usage = D3D11_USAGE_STAGING;
                    sd.BindFlags = 0;
                    sd.CPUAccessFlags = D3D11_CPU_ACCESS_READ.0 as u32;
                    sd.MiscFlags = 0;
                    sd.MipLevels = 1;
                    sd.ArraySize = 1;
                    let mut t: Option<ID3D11Texture2D> = None;
                    device.CreateTexture2D(&sd, None, Some(&mut t))?;
                    staging = t.map(|t| (t, d.Width, d.Height));
                }
                let Some((st, w, h)) = staging.as_ref() else { return Ok(()) };
                ctx.CopyResource(st, &tex);
                let mut m = D3D11_MAPPED_SUBRESOURCE::default();
                ctx.Map(st, 0, D3D11_MAP_READ, 0, Some(&mut m))?;
                let pitch = m.RowPitch as usize;
                let row = *w as usize * 4;
                let src = std::slice::from_raw_parts(m.pData as *const u8, pitch * *h as usize);
                let mut bgra = Vec::with_capacity(row * *h as usize);
                for y in 0..*h as usize {
                    bgra.extend_from_slice(&src[y * pitch..y * pitch + row]);
                }
                ctx.Unmap(st, 0);
                let _ = tx.try_send(RawFrame { w: *w, h: *h, bgra });
                Ok(())
            })();
            let _ = dup.ReleaseFrame();
            result?;
        }
        Ok(())
    }
}
