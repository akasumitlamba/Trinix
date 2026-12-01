//! Keyboard/mouse sharing (source side): turns captured local input into
//! input for the device the pointer crossed into, following the shared desk.
//! Platform capture code (Wayland InputCapture, Windows hooks) only produces
//! [`SourceEvent`]s; all desk logic lives here.

use std::collections::BTreeSet;

use txu_core::{Crossing, Ctrl, Desk, Edge, Frame, InputEvent, MouseButton, Node};

use crate::keys;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Bounds {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

impl Bounds {
    pub fn nearest_edge(&self, x: f64, y: f64) -> Edge {
        let d = [(Edge::Left, (x - self.x).abs()), (Edge::Right, (self.x + self.w - x).abs()), (Edge::Top, (y - self.y).abs()), (Edge::Bottom, (self.y + self.h - y).abs())];
        d.iter().min_by(|a, b| a.1.total_cmp(&b.1)).map(|e| e.0).unwrap_or(Edge::Right)
    }
    /// Position along an edge, 0..1.
    pub fn along(&self, edge: Edge, x: f64, y: f64) -> f32 {
        let t = match edge {
            Edge::Left | Edge::Right => (y - self.y) / self.h,
            Edge::Top | Edge::Bottom => (x - self.x) / self.w,
        };
        t.clamp(0.0, 1.0) as f32
    }
    /// Point just inside this screen at normalized (nx, ny), entering through `edge`.
    pub fn inside(&self, edge: Edge, nx: f32, ny: f32) -> (f64, f64) {
        let inset = 3.0;
        let mut x = self.x + nx as f64 * self.w;
        let mut y = self.y + ny as f64 * self.h;
        match edge {
            Edge::Left => x = self.x + inset,
            Edge::Right => x = self.x + self.w - 1.0 - inset,
            Edge::Top => y = self.y + inset,
            Edge::Bottom => y = self.y + self.h - 1.0 - inset,
        }
        (x.clamp(self.x, self.x + self.w - 1.0), y.clamp(self.y, self.y + self.h - 1.0))
    }
}

#[derive(Debug)]
pub enum SourceEvent {
    Bounds(Bounds),
    Activated { edge: Edge, x: f64, y: f64 },
    Deactivated,
    Motion { dx: f64, dy: f64 },
    Button { code: u32, pressed: bool },
    Scroll { dx: f32, dy: f32, discrete: bool },
    Key { code: u32, pressed: bool },
    Failed(String),
}

struct Active {
    target: String,
    /// Virtual pointer in target desk units.
    vx: f64,
    vy: f64,
    w: f64,
    h: f64,
    keys: BTreeSet<u32>,
}

/// What the platform capture must do after an event.
pub enum Action {
    None,
    /// Give the pointer back at this local position.
    Release(f64, f64),
}

pub struct KvmSource {
    pub bounds: Bounds,
    active: Option<Active>,
    scroll_acc: (f32, f32),
}

impl Default for KvmSource {
    fn default() -> Self {
        Self { bounds: Bounds { x: 0.0, y: 0.0, w: 1920.0, h: 1080.0 }, active: None, scroll_acc: (0.0, 0.0) }
    }
}

impl KvmSource {
    pub fn target(&self) -> Option<&str> {
        self.active.as_ref().map(|a| a.target.as_str())
    }

    pub fn handle(&mut self, ev: SourceEvent, node: &Node, desk: &Desk, on_enter: &mut dyn FnMut(&str), on_leave: &mut dyn FnMut(&str)) -> Action {
        let me = node.id();
        let online = |id: &str| node.is_connected(id);
        match ev {
            SourceEvent::Bounds(b) => {
                self.bounds = b;
                Action::None
            }
            SourceEvent::Activated { edge, x, y } => {
                let t = self.bounds.along(edge, x, y);
                match desk.cross(&me, edge, t, &online) {
                    Some(c) => {
                        self.enter(c, node, desk, on_enter);
                        Action::None
                    }
                    None => {
                        let (x, y) = self.bounds.inside(edge.opposite(), (x - self.bounds.x) as f32 / self.bounds.w as f32, (y - self.bounds.y) as f32 / self.bounds.h as f32);
                        Action::Release(x, y)
                    }
                }
            }
            SourceEvent::Deactivated => {
                if let Some(a) = self.active.take() {
                    self.leave(&a, node, on_leave);
                }
                Action::None
            }
            SourceEvent::Failed(_) => {
                if let Some(a) = self.active.take() {
                    self.leave(&a, node, on_leave);
                }
                Action::None
            }
            SourceEvent::Motion { dx, dy } => {
                let Some(a) = self.active.as_mut() else { return Action::None };
                a.vx += dx;
                a.vy += dy;
                let exit = if a.vx < 0.0 {
                    Some((Edge::Left, (a.vy / a.h) as f32))
                } else if a.vx >= a.w {
                    Some((Edge::Right, (a.vy / a.h) as f32))
                } else if a.vy < 0.0 {
                    Some((Edge::Top, (a.vx / a.w) as f32))
                } else if a.vy >= a.h {
                    Some((Edge::Bottom, (a.vx / a.w) as f32))
                } else {
                    None
                };
                if let Some((edge, t)) = exit {
                    let target = a.target.clone();
                    match desk.cross(&target, edge, t.clamp(0.0, 1.0), &|id| id == me || online(id)) {
                        Some(c) if c.target == me => {
                            let a = self.active.take().expect("active");
                            self.leave(&a, node, on_leave);
                            let (x, y) = self.bounds.inside(c.entered, c.x, c.y);
                            return Action::Release(x, y);
                        }
                        Some(c) => {
                            let a = self.active.take().expect("active");
                            self.leave(&a, node, on_leave);
                            self.enter(c, node, desk, on_enter);
                            return Action::None;
                        }
                        None => {
                            let a = self.active.as_mut().expect("active");
                            a.vx = a.vx.clamp(0.0, a.w - 1.0);
                            a.vy = a.vy.clamp(0.0, a.h - 1.0);
                        }
                    }
                }
                let a = self.active.as_ref().expect("active");
                node.send(&a.target, Frame::input(&InputEvent::Abs { x: (a.vx / a.w) as f32, y: (a.vy / a.h) as f32 }));
                Action::None
            }
            SourceEvent::Button { code, pressed } => {
                let Some(a) = &self.active else { return Action::None };
                let b = match code {
                    0x110 => MouseButton::Left,
                    0x111 => MouseButton::Right,
                    0x112 => MouseButton::Middle,
                    0x113 | 0x116 => MouseButton::Back,
                    0x114 | 0x115 => MouseButton::Forward,
                    _ => return Action::None,
                };
                node.send(&a.target, Frame::input(&InputEvent::Button { b, d: pressed }));
                Action::None
            }
            SourceEvent::Scroll { dx, dy, discrete } => {
                let Some(a) = &self.active else { return Action::None };
                if discrete {
                    node.send(&a.target, Frame::input(&InputEvent::Wheel { dx, dy }));
                } else {
                    self.scroll_acc.0 += dx;
                    self.scroll_acc.1 += dy;
                    if self.scroll_acc.0.abs() >= 0.25 || self.scroll_acc.1.abs() >= 0.25 {
                        let (sx, sy) = std::mem::take(&mut self.scroll_acc);
                        node.send(&a.target, Frame::input(&InputEvent::Wheel { dx: sx, dy: sy }));
                    }
                }
                Action::None
            }
            SourceEvent::Key { code, pressed } => {
                let Some(a) = self.active.as_mut() else { return Action::None };
                if pressed {
                    a.keys.insert(code);
                } else {
                    a.keys.remove(&code);
                }
                // Ctrl+Alt+Backspace always brings the pointer home.
                let ctrl = a.keys.contains(&keys::KEY_LEFTCTRL) || a.keys.contains(&97);
                let alt = a.keys.contains(&keys::KEY_LEFTALT) || a.keys.contains(&100);
                if pressed && code == keys::KEY_BACKSPACE && ctrl && alt {
                    let a = self.active.take().expect("active");
                    self.leave(&a, node, on_leave);
                    return Action::Release(self.bounds.x + self.bounds.w / 2.0, self.bounds.y + self.bounds.h / 2.0);
                }
                node.send(&a.target, Frame::input(&InputEvent::Key { c: code, d: pressed }));
                Action::None
            }
        }
    }

    fn enter(&mut self, c: Crossing, node: &Node, desk: &Desk, on_enter: &mut dyn FnMut(&str)) {
        let Some(card) = desk.card(&c.target) else { return };
        let (w, h) = (card.w as f64, card.h as f64);
        let a = Active { target: c.target.clone(), vx: c.x as f64 * (w - 1.0), vy: c.y as f64 * (h - 1.0), w, h, keys: BTreeSet::new() };
        on_enter(&c.target);
        node.send_ctrl(&c.target, &Ctrl::KvmEnter { x: c.x, y: c.y, edge: c.entered });
        node.send(&c.target, Frame::input(&InputEvent::Abs { x: c.x, y: c.y }));
        self.active = Some(a);
    }

    fn leave(&mut self, a: &Active, node: &Node, on_leave: &mut dyn FnMut(&str)) {
        node.send(&a.target, Frame::input(&InputEvent::ReleaseAll));
        node.send_ctrl(&a.target, &Ctrl::KvmLeave);
        on_leave(&a.target);
    }

    /// Abort (peer disconnected etc.). Returns where to release the pointer.
    pub fn abort(&mut self, node: &Node, on_leave: &mut dyn FnMut(&str)) -> Option<(f64, f64)> {
        let a = self.active.take()?;
        self.leave(&a, node, on_leave);
        Some((self.bounds.x + self.bounds.w / 2.0, self.bounds.y + self.bounds.h / 2.0))
    }
}
