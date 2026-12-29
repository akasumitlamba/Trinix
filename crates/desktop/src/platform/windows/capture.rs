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
            Direct3D::D3D_DRIVER_TYPE_UNKNOWN,
            Direct3D11::{
                D3D11CreateDevice, ID3D11Device, ID3D11DeviceContext, ID3D11Texture2D, D3D11_CPU_ACCESS_READ, D3D11_CREATE_DEVICE_BGRA_SUPPORT, D3D11_MAPPED_SUBRESOURCE, D3D11_MAP_READ,
                D3D11_SDK_VERSION, D3D11_TEXTURE2D_DESC, D3D11_USAGE_STAGING,
            },
            Dxgi::{IDXGIAdapter1, IDXGIOutput, IDXGIOutput1, IDXGIOutputDuplication, IDXGIResource, DXGI_ERROR_ACCESS_LOST, DXGI_ERROR_WAIT_TIMEOUT, DXGI_OUTDUPL_FRAME_INFO},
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
    /// Capture the main monitor, or (`virtual_only`) a virtual display created by a
    /// virtual display driver, which Windows treats as a real extra monitor.
    pub fn start(virtual_only: bool) -> Result<Self> {
        let (tx, rx) = mpsc::sync_channel(2);
        let (ready_tx, ready_rx) = mpsc::sync_channel(1);
        let stop = Arc::new(AtomicBool::new(false));
        let rect = Arc::new(Mutex::new((0, 0, 1920, 1080)));
        let (s, r) = (stop.clone(), rect.clone());
        std::thread::Builder::new().name("txu-dxgi".into()).spawn(move || {
            let mut first = true;
            while !s.load(Ordering::Relaxed) {
                match run(&tx, &s, &r, &ready_tx, first, virtual_only) {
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

/// Monitor names that belong to virtual display drivers.
fn is_virtual_name(s: &str) -> bool {
    let s = s.to_lowercase();
    ["virtual display", "idd", "parsec", "mtt", "virtual monitor", "spacedesk"].iter().any(|k| s.contains(k))
}

fn wide(b: &[u16]) -> String {
    String::from_utf16_lossy(&b[..b.iter().position(|c| *c == 0).unwrap_or(b.len())])
}

/// Find the output to capture: the main monitor, or a virtual display.
pub fn find_output(virtual_only: bool) -> Option<(IDXGIAdapter1, IDXGIOutput)> {
    use windows::Win32::Graphics::{Dxgi::{CreateDXGIFactory1, IDXGIFactory1}, Gdi::{EnumDisplayDevicesW, DISPLAY_DEVICEW}};
    unsafe {
        let factory: IDXGIFactory1 = CreateDXGIFactory1().ok()?;
        let mut ai = 0;
        while let Ok(adapter) = factory.EnumAdapters1(ai) {
            let mut oi = 0;
            while let Ok(output) = adapter.EnumOutputs(oi) {
                if let Ok(desc) = output.GetDesc() {
                    let mut dd = DISPLAY_DEVICEW { cb: std::mem::size_of::<DISPLAY_DEVICEW>() as u32, ..Default::default() };
                    let name = windows::core::PCWSTR(desc.DeviceName.as_ptr());
                    let monitor = if EnumDisplayDevicesW(name, 0, &mut dd, 0).as_bool() { wide(&dd.DeviceString) } else { String::new() };
                    let mut adapter_dd = DISPLAY_DEVICEW { cb: std::mem::size_of::<DISPLAY_DEVICEW>() as u32, ..Default::default() };
                    let adapter_name = if EnumDisplayDevicesW(None, oi_index(&desc.DeviceName), &mut adapter_dd, 0).as_bool() { wide(&adapter_dd.DeviceString) } else { String::new() };
                    let virt = is_virtual_name(&monitor) || is_virtual_name(&adapter_name);
                    let primary = desc.DesktopCoordinates.left == 0 && desc.DesktopCoordinates.top == 0;
                    if (virtual_only && virt && desc.AttachedToDesktop.as_bool()) || (!virtual_only && primary) {
                        return Some((adapter, output));
                    }
                }
                oi += 1;
            }
            ai += 1;
        }
        None
    }
}

/// Index of a "\\.\DISPLAYn" device for EnumDisplayDevices (n - 1).
fn oi_index(name: &[u16; 32]) -> u32 {
    wide(name).trim_start_matches(r"\\.\DISPLAY").parse::<u32>().map(|n| n.saturating_sub(1)).unwrap_or(u32::MAX)
}

/// True when a virtual display driver is installed, even if its monitor is
/// currently switched off or duplicated in the display settings.
pub fn virtual_display_installed() -> bool {
    use windows::Win32::Graphics::Gdi::{EnumDisplayDevicesW, DISPLAY_DEVICEW};
    (0..64).any(|i| {
        let mut dd = DISPLAY_DEVICEW { cb: std::mem::size_of::<DISPLAY_DEVICEW>() as u32, ..Default::default() };
        unsafe { EnumDisplayDevicesW(None, i, &mut dd, 0) }.as_bool() && is_virtual_name(&wide(&dd.DeviceString))
    }) || has_virtual_display()
}

/// True when a virtual display driver provides an extra monitor that is in use.
pub fn has_virtual_display() -> bool {
    find_output(true).is_some()
}

fn run(tx: &mpsc::SyncSender<RawFrame>, stop: &AtomicBool, rect: &Mutex<MonitorRect>, ready: &mpsc::SyncSender<Result<(), String>>, first: bool, virtual_only: bool) -> windows::core::Result<()> {
    unsafe {
        let (adapter, output) = find_output(virtual_only).ok_or_else(|| windows::core::Error::new(windows::core::HRESULT(0x887A0002u32 as i32), if virtual_only { "No virtual display found. Install a virtual display driver." } else { "No monitor found" }))?;
        let mut device: Option<ID3D11Device> = None;
        let mut ctx: Option<ID3D11DeviceContext> = None;
        D3D11CreateDevice(&adapter, D3D_DRIVER_TYPE_UNKNOWN, HMODULE::default(), D3D11_CREATE_DEVICE_BGRA_SUPPORT, None, D3D11_SDK_VERSION, Some(&mut device), None, Some(&mut ctx))?;
        let device = device.ok_or_else(|| windows::core::Error::from_win32())?;
        let ctx = ctx.ok_or_else(|| windows::core::Error::from_win32())?;
        let desc = output.GetDesc()?;
        let r = desc.DesktopCoordinates;
        *rect.lock().unwrap() = (r.left, r.top, r.right - r.left, r.bottom - r.top);
        let output1: IDXGIOutput1 = output.cast()?;
        let dup: IDXGIOutputDuplication = output1.DuplicateOutput(&device)?;
        if first {
            let _ = ready.send(Ok(()));
        }
        let mut staging: Option<(ID3D11Texture2D, u32, u32)> = None;
        // Desktop Duplication leaves the mouse pointer out: keep the last image and
        // the pointer shape/position, and draw the pointer on every frame we send.
        let mut last: Option<RawFrame> = None;
        let mut pointer = Pointer::default();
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
                if info.LastMouseUpdateTime != 0 {
                    pointer.visible = info.PointerPosition.Visible.as_bool();
                    pointer.x = info.PointerPosition.Position.x;
                    pointer.y = info.PointerPosition.Position.y;
                }
                if info.PointerShapeBufferSize > 0 {
                    let mut buf = vec![0u8; info.PointerShapeBufferSize as usize];
                    let mut need = 0u32;
                    let mut si = windows::Win32::Graphics::Dxgi::DXGI_OUTDUPL_POINTER_SHAPE_INFO::default();
                    if dup.GetFramePointerShape(buf.len() as u32, buf.as_mut_ptr() as *mut _, &mut need, &mut si).is_ok() {
                        pointer.set_shape(&si, buf);
                    }
                }
                if info.LastPresentTime == 0 {
                    // Pointer-only update: resend the last image with the pointer moved.
                    if info.LastMouseUpdateTime != 0 {
                        if let Some(f) = &last {
                            let mut bgra = f.bgra.clone();
                            pointer.draw(&mut bgra, f.w, f.h);
                            let _ = tx.try_send(RawFrame { w: f.w, h: f.h, bgra });
                        }
                    }
                    return Ok(());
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
                last = Some(RawFrame { w: *w, h: *h, bgra: bgra.clone() });
                pointer.draw(&mut bgra, *w, *h);
                let _ = tx.try_send(RawFrame { w: *w, h: *h, bgra });
                Ok(())
            })();
            let _ = dup.ReleaseFrame();
            result?;
        }
        Ok(())
    }
}

/// The mouse pointer as reported by Desktop Duplication, drawn into frames.
#[derive(Default)]
struct Pointer {
    visible: bool,
    x: i32,
    y: i32,
    /// BGRA pixels (premultiplied-ish alpha), size, hot spot.
    pixels: Vec<u8>,
    w: u32,
    h: u32,
    hot: (i32, i32),
    /// XOR pixels for masked/monochrome shapes (inverts what is under them).
    invert: Vec<bool>,
}

impl Pointer {
    fn set_shape(&mut self, si: &windows::Win32::Graphics::Dxgi::DXGI_OUTDUPL_POINTER_SHAPE_INFO, buf: Vec<u8>) {
        let (w, pitch) = (si.Width as usize, si.Pitch as usize);
        self.hot = (si.HotSpot.x, si.HotSpot.y);
        match si.Type {
            1 => {
                // Monochrome: AND mask then XOR mask, 1 bit per pixel, height is doubled.
                let h = si.Height as usize / 2;
                self.w = w as u32;
                self.h = h as u32;
                self.pixels = vec![0; w * h * 4];
                self.invert = vec![false; w * h];
                for y in 0..h {
                    for x in 0..w {
                        let bit = |row: usize| (buf.get(row * pitch + x / 8).copied().unwrap_or(0) >> (7 - (x % 8))) & 1;
                        let (and, xor) = (bit(y), bit(y + h));
                        let i = y * w + x;
                        match (and, xor) {
                            (0, 0) => self.pixels[i * 4..i * 4 + 4].copy_from_slice(&[0, 0, 0, 255]),
                            (0, 1) => self.pixels[i * 4..i * 4 + 4].copy_from_slice(&[255, 255, 255, 255]),
                            (1, 1) => self.invert[i] = true,
                            _ => {}
                        }
                    }
                }
            }
            t => {
                // Color (alpha blended) or masked color (alpha byte = XOR flag).
                let h = si.Height as usize;
                self.w = w as u32;
                self.h = h as u32;
                self.pixels = vec![0; w * h * 4];
                self.invert = vec![false; w * h];
                for y in 0..h {
                    for x in 0..w {
                        let s = y * pitch + x * 4;
                        let Some(p) = buf.get(s..s + 4) else { continue };
                        let i = y * w + x;
                        if t == 4 {
                            if p[3] == 0 {
                                self.pixels[i * 4..i * 4 + 4].copy_from_slice(&[p[0], p[1], p[2], 255]);
                            } else if p[0] | p[1] | p[2] != 0 {
                                self.invert[i] = true;
                            }
                        } else {
                            self.pixels[i * 4..i * 4 + 4].copy_from_slice(p);
                        }
                    }
                }
            }
        }
    }

    fn draw(&self, frame: &mut [u8], fw: u32, fh: u32) {
        if !self.visible || self.w == 0 {
            return;
        }
        let (ox, oy) = (self.x, self.y);
        let _ = self.hot; // DXGI positions are already the top-left of the shape
        for y in 0..self.h as i32 {
            let fy = oy + y;
            if fy < 0 || fy >= fh as i32 {
                continue;
            }
            for x in 0..self.w as i32 {
                let fx = ox + x;
                if fx < 0 || fx >= fw as i32 {
                    continue;
                }
                let i = (y as u32 * self.w + x as u32) as usize;
                let d = ((fy as u32 * fw + fx as u32) * 4) as usize;
                if self.invert[i] {
                    for c in 0..3 {
                        frame[d + c] = 255 - frame[d + c];
                    }
                    continue;
                }
                let a = self.pixels[i * 4 + 3] as u32;
                if a == 0 {
                    continue;
                }
                for c in 0..3 {
                    let src = self.pixels[i * 4 + c] as u32;
                    frame[d + c] = ((src * a + frame[d + c] as u32 * (255 - a)) / 255) as u8;
                }
            }
        }
    }
}
