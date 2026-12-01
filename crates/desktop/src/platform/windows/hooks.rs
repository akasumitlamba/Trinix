//! Keyboard/mouse sharing source on Windows (Velixa's approach): low-level
//! hooks notice the pointer reaching a shared screen edge, then swallow local
//! input and report raw movement while the pointer is parked in the middle.

use std::sync::{
    atomic::{AtomicBool, AtomicI32, Ordering},
    mpsc, Mutex, OnceLock,
};

use anyhow::Result;
use txu_core::Edge;
use windows::Win32::{
    Foundation::{LPARAM, LRESULT, WPARAM},
    System::LibraryLoader::GetModuleHandleW,
    UI::WindowsAndMessaging::{
        CallNextHookEx, DispatchMessageW, GetMessageW, GetSystemMetrics, SetCursorPos, SetWindowsHookExW, TranslateMessage, KBDLLHOOKSTRUCT, LLKHF_EXTENDED, LLMHF_INJECTED, MSG, MSLLHOOKSTRUCT,
        SM_CXVIRTUALSCREEN, SM_CYVIRTUALSCREEN, SM_XVIRTUALSCREEN, SM_YVIRTUALSCREEN, WH_KEYBOARD_LL, WH_MOUSE_LL, WM_KEYDOWN, WM_KEYUP, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MBUTTONDOWN,
        WM_MBUTTONUP, WM_MOUSEHWHEEL, WM_MOUSEMOVE, WM_MOUSEWHEEL, WM_RBUTTONDOWN, WM_RBUTTONUP, WM_SYSKEYDOWN, WM_SYSKEYUP, WM_XBUTTONDOWN, WM_XBUTTONUP,
    },
};

use crate::kvm::{Bounds, SourceEvent};

struct Shared {
    tx: Mutex<Option<mpsc::Sender<SourceEvent>>>,
    edges: Mutex<Vec<Edge>>,
    capturing: AtomicBool,
    cx: AtomicI32,
    cy: AtomicI32,
}

static SHARED: OnceLock<Shared> = OnceLock::new();

fn shared() -> &'static Shared {
    SHARED.get_or_init(|| Shared { tx: Mutex::new(None), edges: Mutex::new(vec![]), capturing: AtomicBool::new(false), cx: AtomicI32::new(0), cy: AtomicI32::new(0) })
}

fn emit(ev: SourceEvent) {
    if let Some(tx) = shared().tx.lock().unwrap().as_ref() {
        let _ = tx.send(ev);
    }
}

fn bounds() -> Bounds {
    unsafe {
        Bounds {
            x: GetSystemMetrics(SM_XVIRTUALSCREEN) as f64,
            y: GetSystemMetrics(SM_YVIRTUALSCREEN) as f64,
            w: GetSystemMetrics(SM_CXVIRTUALSCREEN) as f64,
            h: GetSystemMetrics(SM_CYVIRTUALSCREEN) as f64,
        }
    }
}

pub struct EdgeCapture;

impl EdgeCapture {
    pub fn start(events: mpsc::Sender<SourceEvent>) -> Result<Self> {
        *shared().tx.lock().unwrap() = Some(events);
        static STARTED: AtomicBool = AtomicBool::new(false);
        if !STARTED.swap(true, Ordering::AcqRel) {
            std::thread::Builder::new().name("txu-hooks".into()).spawn(|| unsafe {
                let module = GetModuleHandleW(None).unwrap_or_default();
                let _m = SetWindowsHookExW(WH_MOUSE_LL, Some(mouse_proc), module, 0);
                let _k = SetWindowsHookExW(WH_KEYBOARD_LL, Some(keyboard_proc), module, 0);
                let mut msg = MSG::default();
                while GetMessageW(&mut msg, None, 0, 0).as_bool() {
                    let _ = TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
            })?;
        }
        emit(SourceEvent::Bounds(bounds()));
        Ok(Self)
    }

    pub fn set_barriers(&self, spans: Vec<(Edge, f32, f32)>) {
        let mut edges: Vec<Edge> = vec![];
        for s in spans {
            if !edges.contains(&s.0) {
                edges.push(s.0);
            }
        }
        *shared().edges.lock().unwrap() = edges;
    }

    pub fn release(&self, x: f64, y: f64) {
        shared().capturing.store(false, Ordering::Release);
        unsafe {
            let _ = SetCursorPos(x as i32, y as i32);
        }
    }
}

impl Drop for EdgeCapture {
    fn drop(&mut self) {
        shared().capturing.store(false, Ordering::Release);
        shared().edges.lock().unwrap().clear();
    }
}

unsafe extern "system" fn mouse_proc(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code < 0 {
        return CallNextHookEx(None, code, wparam, lparam);
    }
    let info = &*(lparam.0 as *const MSLLHOOKSTRUCT);
    if info.flags & LLMHF_INJECTED != 0 {
        return CallNextHookEx(None, code, wparam, lparam);
    }
    let s = shared();
    let msg = wparam.0 as u32;
    if !s.capturing.load(Ordering::Acquire) {
        if msg == WM_MOUSEMOVE {
            let b = bounds();
            let (x, y) = (info.pt.x as f64, info.pt.y as f64);
            let hit = if x <= b.x {
                Some(Edge::Left)
            } else if x >= b.x + b.w - 1.0 {
                Some(Edge::Right)
            } else if y <= b.y {
                Some(Edge::Top)
            } else if y >= b.y + b.h - 1.0 {
                Some(Edge::Bottom)
            } else {
                None
            };
            if let Some(edge) = hit.filter(|e| s.edges.lock().unwrap().contains(e)) {
                let (cx, cy) = ((b.x + b.w / 2.0) as i32, (b.y + b.h / 2.0) as i32);
                s.cx.store(cx, Ordering::Relaxed);
                s.cy.store(cy, Ordering::Relaxed);
                s.capturing.store(true, Ordering::Release);
                emit(SourceEvent::Activated { edge, x, y });
                let _ = SetCursorPos(cx, cy);
                return LRESULT(1);
            }
        }
        return CallNextHookEx(None, code, wparam, lparam);
    }
    // Capturing: report and swallow.
    match msg {
        WM_MOUSEMOVE => {
            let (cx, cy) = (s.cx.load(Ordering::Relaxed), s.cy.load(Ordering::Relaxed));
            let (dx, dy) = (info.pt.x - cx, info.pt.y - cy);
            if dx != 0 || dy != 0 {
                emit(SourceEvent::Motion { dx: dx as f64, dy: dy as f64 });
            }
        }
        WM_LBUTTONDOWN | WM_LBUTTONUP => emit(SourceEvent::Button { code: 0x110, pressed: msg == WM_LBUTTONDOWN }),
        WM_RBUTTONDOWN | WM_RBUTTONUP => emit(SourceEvent::Button { code: 0x111, pressed: msg == WM_RBUTTONDOWN }),
        WM_MBUTTONDOWN | WM_MBUTTONUP => emit(SourceEvent::Button { code: 0x112, pressed: msg == WM_MBUTTONDOWN }),
        WM_XBUTTONDOWN | WM_XBUTTONUP => {
            let which = (info.mouseData >> 16) & 0xffff;
            emit(SourceEvent::Button { code: if which == 1 { 0x113 } else { 0x114 }, pressed: msg == WM_XBUTTONDOWN });
        }
        WM_MOUSEWHEEL => emit(SourceEvent::Scroll { dx: 0.0, dy: ((info.mouseData >> 16) as i16) as f32 / 120.0, discrete: true }),
        WM_MOUSEHWHEEL => emit(SourceEvent::Scroll { dx: ((info.mouseData >> 16) as i16) as f32 / 120.0, dy: 0.0, discrete: true }),
        _ => {}
    }
    LRESULT(1)
}

unsafe extern "system" fn keyboard_proc(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    let s = shared();
    if code < 0 || !s.capturing.load(Ordering::Acquire) {
        return CallNextHookEx(None, code, wparam, lparam);
    }
    let info = &*(lparam.0 as *const KBDLLHOOKSTRUCT);
    let msg = wparam.0 as u32;
    let pressed = msg == WM_KEYDOWN || msg == WM_SYSKEYDOWN;
    if pressed || msg == WM_KEYUP || msg == WM_SYSKEYUP {
        let scan = (info.scanCode as u16 & 0xff) | if info.flags.0 & LLKHF_EXTENDED.0 != 0 { 0x100 } else { 0 };
        if let Some(code) = crate::keys::win::evdev(scan) {
            emit(SourceEvent::Key { code, pressed });
        }
    }
    LRESULT(1)
}
