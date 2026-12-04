//! Input injection with SendInput (evdev key codes → scan codes).

use std::{collections::BTreeSet, sync::Mutex};

use txu_core::{InputEvent, MouseButton, TouchPhase};
use windows::Win32::UI::{
    Input::KeyboardAndMouse::{
        SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, INPUT_MOUSE, KEYBDINPUT, KEYBD_EVENT_FLAGS, KEYEVENTF_EXTENDEDKEY, KEYEVENTF_KEYUP, KEYEVENTF_SCANCODE, KEYEVENTF_UNICODE, MOUSEEVENTF_ABSOLUTE,
        MOUSEEVENTF_HWHEEL, MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP, MOUSEEVENTF_MIDDLEDOWN, MOUSEEVENTF_MIDDLEUP, MOUSEEVENTF_MOVE, MOUSEEVENTF_RIGHTDOWN, MOUSEEVENTF_RIGHTUP,
        MOUSEEVENTF_VIRTUALDESK, MOUSEEVENTF_WHEEL, MOUSEEVENTF_XDOWN, MOUSEEVENTF_XUP, MOUSEINPUT, MOUSE_EVENT_FLAGS, VIRTUAL_KEY,
    },
    WindowsAndMessaging::{GetSystemMetrics, SM_CXVIRTUALSCREEN, SM_CYVIRTUALSCREEN, SM_XVIRTUALSCREEN, SM_YVIRTUALSCREEN},
};

use super::capture::MonitorRect;
use crate::keys::win::scancode;

#[derive(Default)]
pub struct Injector {
    held: Mutex<(BTreeSet<u32>, BTreeSet<u8>)>,
    touch: Mutex<Touch>,
}

/// Real Windows touch input (InjectTouchInput): tablet fingers become touchscreen
/// contacts, so Windows handles taps, swipes, pinch and press-and-hold itself.
#[derive(Default)]
struct Touch {
    ready: Option<bool>,
    /// Active contacts: id -> pixel position.
    contacts: std::collections::BTreeMap<u32, (i32, i32)>,
}

fn contact(id: u32, x: i32, y: i32, flags: windows::Win32::UI::Input::Pointer::POINTER_FLAGS) -> windows::Win32::UI::Input::Pointer::POINTER_TOUCH_INFO {
    use windows::Win32::{Foundation::{POINT, RECT}, UI::{Input::Pointer::{POINTER_INFO, POINTER_TOUCH_INFO}, WindowsAndMessaging::{PT_TOUCH, TOUCH_MASK_CONTACTAREA, TOUCH_MASK_ORIENTATION, TOUCH_MASK_PRESSURE}}};
    POINTER_TOUCH_INFO {
        pointerInfo: POINTER_INFO { pointerType: PT_TOUCH, pointerId: id, pointerFlags: flags, ptPixelLocation: POINT { x, y }, ..Default::default() },
        touchMask: TOUCH_MASK_CONTACTAREA | TOUCH_MASK_ORIENTATION | TOUCH_MASK_PRESSURE,
        rcContact: RECT { left: x - 2, top: y - 2, right: x + 2, bottom: y + 2 },
        orientation: 90,
        pressure: 32000,
        ..Default::default()
    }
}

fn mouse(flags: MOUSE_EVENT_FLAGS, dx: i32, dy: i32, data: i32) -> INPUT {
    INPUT { r#type: INPUT_MOUSE, Anonymous: INPUT_0 { mi: MOUSEINPUT { dx, dy, mouseData: data as u32, dwFlags: flags, time: 0, dwExtraInfo: 0 } } }
}

fn key(scan: u16, unicode: bool, up: bool, extended: bool) -> INPUT {
    let mut flags = if unicode { KEYEVENTF_UNICODE } else { KEYEVENTF_SCANCODE };
    if up {
        flags |= KEYEVENTF_KEYUP;
    }
    if extended {
        flags |= KEYEVENTF_EXTENDEDKEY;
    }
    INPUT { r#type: INPUT_KEYBOARD, Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: VIRTUAL_KEY(0), wScan: scan, dwFlags: KEYBD_EVENT_FLAGS(flags.0), time: 0, dwExtraInfo: 0 } } }
}

fn send(inputs: &[INPUT]) {
    unsafe {
        SendInput(inputs, std::mem::size_of::<INPUT>() as i32);
    }
}

/// Normalized (0..1) point in `rect` → SendInput absolute virtual-desktop units.
fn absolute(x: f32, y: f32, rect: Option<MonitorRect>) -> (i32, i32) {
    unsafe {
        let (vx, vy, vw, vh) = (GetSystemMetrics(SM_XVIRTUALSCREEN), GetSystemMetrics(SM_YVIRTUALSCREEN), GetSystemMetrics(SM_CXVIRTUALSCREEN).max(1), GetSystemMetrics(SM_CYVIRTUALSCREEN).max(1));
        let (l, t, w, h) = rect.unwrap_or((vx, vy, vw, vh));
        let px = l as f32 + x.clamp(0.0, 1.0) * (w - 1) as f32;
        let py = t as f32 + y.clamp(0.0, 1.0) * (h - 1) as f32;
        (((px - vx as f32) * 65535.0 / (vw - 1).max(1) as f32) as i32, ((py - vy as f32) * 65535.0 / (vh - 1).max(1) as f32) as i32)
    }
}

impl Injector {
    pub fn apply(&self, ev: InputEvent, rect: Option<MonitorRect>) {
        let abs_flags = MOUSEEVENTF_MOVE | MOUSEEVENTF_ABSOLUTE | MOUSEEVENTF_VIRTUALDESK;
        match ev {
            InputEvent::Abs { x, y } => {
                let (ax, ay) = absolute(x, y, rect);
                send(&[mouse(abs_flags, ax, ay, 0)]);
            }
            InputEvent::Rel { dx, dy } => send(&[mouse(MOUSEEVENTF_MOVE, dx as i32, dy as i32, 0)]),
            InputEvent::Button { b, d } => self.button(b, d),
            InputEvent::Wheel { dx, dy } => {
                if dy != 0.0 {
                    send(&[mouse(MOUSEEVENTF_WHEEL, 0, 0, (dy * 120.0) as i32)]);
                }
                if dx != 0.0 {
                    send(&[mouse(MOUSEEVENTF_HWHEEL, 0, 0, (dx * 120.0) as i32)]);
                }
            }
            InputEvent::Key { c, d } => {
                if let Some(sc) = scancode(c) {
                    let mut held = self.held.lock().unwrap();
                    if d {
                        held.0.insert(c);
                    } else {
                        held.0.remove(&c);
                    }
                    send(&[key(sc & 0xff, false, !d, sc > 0xff)]);
                }
            }
            InputEvent::Text { s } => {
                for u in s.encode_utf16() {
                    send(&[key(u, true, false, false), key(u, true, true, false)]);
                }
            }
            InputEvent::Touch { id, ph, x, y } if self.touch_inject(id, ph, x, y, rect) => {}
            InputEvent::Touch { id, .. } if id != 0 => {}
            InputEvent::Touch { ph, x, y, .. } => {
                let (ax, ay) = absolute(x, y, rect);
                send(&[mouse(abs_flags, ax, ay, 0)]);
                match ph {
                    TouchPhase::Down => self.button(MouseButton::Left, true),
                    TouchPhase::Up | TouchPhase::Cancel => self.button(MouseButton::Left, false),
                    TouchPhase::Move => {}
                }
            }
            InputEvent::Action { .. } => {}
            InputEvent::ReleaseAll => {
                let (keys, buttons) = std::mem::take(&mut *self.held.lock().unwrap());
                for c in keys {
                    if let Some(sc) = scancode(c) {
                        send(&[key(sc & 0xff, false, true, sc > 0xff)]);
                    }
                }
                for b in buttons {
                    let b = [MouseButton::Left, MouseButton::Right, MouseButton::Middle, MouseButton::Back, MouseButton::Forward][b as usize];
                    self.button(b, false);
                }
            }
        }
    }

    /// Returns false if touch injection is unavailable (falls back to mouse emulation).
    fn touch_inject(&self, id: u32, ph: TouchPhase, x: f32, y: f32, rect: Option<MonitorRect>) -> bool {
        use windows::Win32::UI::Input::Pointer::*;
        let mut t = self.touch.lock().unwrap();
        if t.ready.is_none() {
            t.ready = Some(unsafe { InitializeTouchInjection(10, TOUCH_FEEDBACK_DEFAULT) }.is_ok());
        }
        if t.ready != Some(true) {
            return false;
        }
        let (px, py) = unsafe {
            let (vx, vy, vw, vh) = (GetSystemMetrics(SM_XVIRTUALSCREEN), GetSystemMetrics(SM_YVIRTUALSCREEN), GetSystemMetrics(SM_CXVIRTUALSCREEN), GetSystemMetrics(SM_CYVIRTUALSCREEN));
            let (l, top, w, h) = rect.unwrap_or((vx, vy, vw, vh));
            (l + (x.clamp(0.0, 1.0) * (w - 1) as f32) as i32, top + (y.clamp(0.0, 1.0) * (h - 1) as f32) as i32)
        };
        let id = id.min(9);
        let down = POINTER_FLAG_DOWN | POINTER_FLAG_INRANGE | POINTER_FLAG_INCONTACT;
        let held = POINTER_FLAG_UPDATE | POINTER_FLAG_INRANGE | POINTER_FLAG_INCONTACT;
        // Every injection frame lists all fingers currently down.
        let mut frame: Vec<POINTER_TOUCH_INFO> = vec![];
        match ph {
            TouchPhase::Down => {
                for (&cid, &(cx, cy)) in t.contacts.iter().filter(|(c, _)| **c != id) {
                    frame.push(contact(cid, cx, cy, held));
                }
                frame.push(contact(id, px, py, down));
                t.contacts.insert(id, (px, py));
            }
            TouchPhase::Move => {
                if !t.contacts.contains_key(&id) {
                    return true;
                }
                t.contacts.insert(id, (px, py));
                for (&cid, &(cx, cy)) in t.contacts.iter() {
                    frame.push(contact(cid, cx, cy, held));
                }
            }
            TouchPhase::Up | TouchPhase::Cancel => {
                let Some((ox, oy)) = t.contacts.remove(&id) else { return true };
                for (&cid, &(cx, cy)) in t.contacts.iter() {
                    frame.push(contact(cid, cx, cy, held));
                }
                let mut flags = POINTER_FLAG_UP;
                if ph == TouchPhase::Cancel {
                    flags |= POINTER_FLAG_CANCELED;
                }
                frame.push(contact(id, ox, oy, flags));
            }
        }
        if unsafe { InjectTouchInput(&frame) }.is_err() {
            log::warn!("touch injection failed; using mouse emulation");
            t.ready = Some(false);
            t.contacts.clear();
            return false;
        }
        true
    }

    fn button(&self, b: MouseButton, d: bool) {
        let idx = b as u8;
        {
            let mut held = self.held.lock().unwrap();
            if d {
                held.1.insert(idx);
            } else {
                held.1.remove(&idx);
            }
        }
        let (flags, data) = match (b, d) {
            (MouseButton::Left, true) => (MOUSEEVENTF_LEFTDOWN, 0),
            (MouseButton::Left, false) => (MOUSEEVENTF_LEFTUP, 0),
            (MouseButton::Right, true) => (MOUSEEVENTF_RIGHTDOWN, 0),
            (MouseButton::Right, false) => (MOUSEEVENTF_RIGHTUP, 0),
            (MouseButton::Middle, true) => (MOUSEEVENTF_MIDDLEDOWN, 0),
            (MouseButton::Middle, false) => (MOUSEEVENTF_MIDDLEUP, 0),
            (MouseButton::Back, true) => (MOUSEEVENTF_XDOWN, 1),
            (MouseButton::Back, false) => (MOUSEEVENTF_XUP, 1),
            (MouseButton::Forward, true) => (MOUSEEVENTF_XDOWN, 2),
            (MouseButton::Forward, false) => (MOUSEEVENTF_XUP, 2),
        };
        send(&[mouse(flags, 0, 0, data)]);
    }
}
