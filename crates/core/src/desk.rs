//! The Desk: a shared layout of every paired device. Each device holds a copy;
//! changes carry a revision and the newest (rev, author) wins everywhere, so
//! there is no coordinator.

use serde::{Deserialize, Serialize};

use crate::proto::Edge;

/// How a device is used on the desk. A device has exactly one role.
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum Role {
    /// Runs its own OS; reached by pushing the pointer across a shared edge.
    #[default]
    Own,
    /// Extra monitor of the PC named by `host` (virtual output streamed to it).
    SecondScreen,
    /// Shows a copy of `host`'s screen.
    Mirror,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Card {
    pub id: String,
    /// Top-left position in desk units (roughly logical pixels).
    pub x: f32,
    pub y: f32,
    /// Size in desk units.
    pub w: f32,
    pub h: f32,
    #[serde(default)]
    pub role: Role,
    /// For SecondScreen / Mirror: the device whose screen is shown.
    #[serde(default)]
    pub host: String,
    /// Side by side (keyboard/mouse across the edge) switched on for this device.
    /// Off until the user switches it on.
    #[serde(default)]
    pub edge: bool,
}

impl Card {
    pub fn right(&self) -> f32 {
        self.x + self.w
    }
    pub fn bottom(&self) -> f32 {
        self.y + self.h
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Default)]
pub struct Desk {
    pub rev: u64,
    pub author: String,
    pub cards: Vec<Card>,
    /// Layout format version. 2: Side by side is opt-in (older layouts had it on everywhere).
    #[serde(default)]
    pub v: u32,
}

/// Where the pointer lands after crossing an edge.
#[derive(Clone, Debug, PartialEq)]
pub struct Crossing {
    pub target: String,
    /// Normalized entry point on the target screen.
    pub x: f32,
    pub y: f32,
    /// Edge of the *target* through which the pointer entered.
    pub entered: Edge,
}

const TOUCH: f32 = 24.0;

impl Desk {
    pub fn card(&self, id: &str) -> Option<&Card> {
        self.cards.iter().find(|c| c.id == id)
    }
    pub fn card_mut(&mut self, id: &str) -> Option<&mut Card> {
        self.cards.iter_mut().find(|c| c.id == id)
    }
    /// True when `other` is newer and should replace this desk.
    pub fn is_older_than(&self, other: &Desk) -> bool {
        (other.rev, &other.author) > (self.rev, &self.author)
    }
    pub fn bump(&mut self, author: &str) {
        self.rev += 1;
        self.author = author.to_string();
    }

    /// Ensure `id` has a card; new cards are placed to the right of everything.
    pub fn ensure(&mut self, id: &str, w: f32, h: f32) -> bool {
        if self.card(id).is_some() {
            return false;
        }
        let x = self.cards.iter().map(|c| c.right()).fold(0.0, f32::max);
        let y = self.cards.first().map(|c| c.y + (c.h - h) / 2.0).unwrap_or(0.0);
        self.cards.push(Card { id: id.to_string(), x, y, w, h, role: Role::Own, host: String::new(), edge: false });
        true
    }

    /// Pointer leaves card `from` through `edge` at normalized position `t`
    /// along that edge (0 = top/left end). Returns the neighbour it enters.
    /// Only devices in the `Own` role take part in edge crossing; other roles
    /// are part of a PC desktop and handled by its OS.
    pub fn cross(&self, from: &str, edge: Edge, t: f32, online: &dyn Fn(&str) -> bool) -> Option<Crossing> {
        let s = self.card(from)?;
        let (px, py) = match edge {
            Edge::Left => (s.x, s.y + t * s.h),
            Edge::Right => (s.right(), s.y + t * s.h),
            Edge::Top => (s.x + t * s.w, s.y),
            Edge::Bottom => (s.x + t * s.w, s.bottom()),
        };
        self.cards
            .iter()
            .filter(|c| c.id != from && c.role == Role::Own && c.edge && online(&c.id))
            .filter_map(|c| {
                let (touch, within, x, y) = match edge {
                    Edge::Left => ((c.right() - s.x).abs(), py >= c.y && py <= c.bottom(), 1.0, (py - c.y) / c.h),
                    Edge::Right => ((c.x - s.right()).abs(), py >= c.y && py <= c.bottom(), 0.0, (py - c.y) / c.h),
                    Edge::Top => ((c.bottom() - s.y).abs(), px >= c.x && px <= c.right(), (px - c.x) / c.w, 1.0),
                    Edge::Bottom => ((c.y - s.bottom()).abs(), px >= c.x && px <= c.right(), (px - c.x) / c.w, 0.0),
                };
                (touch <= TOUCH && within).then(|| (touch, Crossing { target: c.id.clone(), x: x.clamp(0.0, 1.0), y: y.clamp(0.0, 1.0), entered: edge.opposite() }))
            })
            .min_by(|a, b| a.0.total_cmp(&b.0))
            .map(|(_, c)| c)
    }

    /// Edges of `id` that touch another online `Own` device: (edge, from, to) as
    /// normalized spans along the edge. Used for edge glow and pointer barriers.
    pub fn shared_edges(&self, id: &str, online: &dyn Fn(&str) -> bool) -> Vec<(Edge, f32, f32, String)> {
        let Some(s) = self.card(id) else { return vec![] };
        let mut out = vec![];
        for c in self.cards.iter().filter(|c| c.id != id && c.role == Role::Own && c.edge && online(&c.id)) {
            let horizontal = |a: f32, b: f32| -> Option<(f32, f32)> {
                let lo = c.y.max(s.y);
                let hi = c.bottom().min(s.bottom());
                ((a - b).abs() <= TOUCH && hi > lo).then(|| ((lo - s.y) / s.h, (hi - s.y) / s.h))
            };
            let vertical = |a: f32, b: f32| -> Option<(f32, f32)> {
                let lo = c.x.max(s.x);
                let hi = c.right().min(s.right());
                ((a - b).abs() <= TOUCH && hi > lo).then(|| ((lo - s.x) / s.w, (hi - s.x) / s.w))
            };
            if let Some((a, b)) = horizontal(c.right(), s.x) {
                out.push((Edge::Left, a, b, c.id.clone()));
            }
            if let Some((a, b)) = horizontal(c.x, s.right()) {
                out.push((Edge::Right, a, b, c.id.clone()));
            }
            if let Some((a, b)) = vertical(c.bottom(), s.y) {
                out.push((Edge::Top, a, b, c.id.clone()));
            }
            if let Some((a, b)) = vertical(c.y, s.bottom()) {
                out.push((Edge::Bottom, a, b, c.id.clone()));
            }
        }
        out
    }

    /// Move any screen that overlaps another (e.g. after a size change) to the
    /// nearest free spot touching a neighbour. Returns true if something moved.
    pub fn resolve_overlaps(&mut self) -> bool {
        let mut moved = false;
        for i in 1..self.cards.len() {
            let me = self.cards[i].clone();
            let hit = self.cards[..i].iter().any(|o| me.x < o.right() - 0.5 && me.right() > o.x + 0.5 && me.y < o.bottom() - 0.5 && me.bottom() > o.y + 0.5);
            if hit {
                self.snap(&me.id);
                moved |= self.cards[i].x != me.x || self.cards[i].y != me.y;
            }
        }
        moved
    }

    /// Snap a dropped card flush against the nearest other screen, at the
    /// closest position that overlaps nothing (screens never overlap and a
    /// dropped screen always touches a neighbour).
    pub fn snap(&mut self, id: &str) {
        let Some(me) = self.card(id).cloned() else { return };
        let others: Vec<Card> = self.cards.iter().filter(|c| c.id != id).cloned().collect();
        if others.is_empty() {
            return;
        }
        let min_touch = 0.2f32;
        let mut best: Option<(f32, f32, f32)> = None;
        for c in &others {
            let ylo = c.y - me.h + me.h.min(c.h) * min_touch;
            let yhi = c.bottom() - me.h.min(c.h) * min_touch;
            let xlo = c.x - me.w + me.w.min(c.w) * min_touch;
            let xhi = c.right() - me.w.min(c.w) * min_touch;
            let cands = [
                (c.right(), me.y.clamp(ylo, yhi)),
                (c.x - me.w, me.y.clamp(ylo, yhi)),
                (me.x.clamp(xlo, xhi), c.bottom()),
                (me.x.clamp(xlo, xhi), c.y - me.h),
            ];
            for (x, y) in cands {
                let overlaps = others.iter().any(|o| x < o.right() - 0.5 && x + me.w > o.x + 0.5 && y < o.bottom() - 0.5 && y + me.h > o.y + 0.5);
                if overlaps {
                    continue;
                }
                let d = (x - me.x).powi(2) + (y - me.y).powi(2);
                if best.is_none_or(|b| d < b.0) {
                    best = Some((d, x, y));
                }
            }
        }
        if let Some((_, x, y)) = best {
            if let Some(card) = self.card_mut(id) {
                card.x = x;
                card.y = y;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn desk() -> Desk {
        let mut d = Desk::default();
        d.cards.push(Card { id: "pc".into(), x: 0.0, y: 0.0, w: 1920.0, h: 1080.0, role: Role::Own, host: String::new(), edge: true });
        d.cards.push(Card { id: "tab".into(), x: 1920.0, y: 100.0, w: 600.0, h: 960.0, role: Role::Own, host: String::new(), edge: true });
        d
    }
    #[test]
    fn crossing_right_edge_enters_left_of_tablet() {
        let d = desk();
        let c = d.cross("pc", Edge::Right, 0.5, &|_| true).unwrap();
        assert_eq!(c.target, "tab");
        assert_eq!(c.entered, Edge::Left);
        assert_eq!(c.x, 0.0);
        assert!((c.y - (540.0 - 100.0) / 960.0).abs() < 1e-4);
        assert!(d.cross("pc", Edge::Right, 0.01, &|_| true).is_none(), "above the tablet");
        assert!(d.cross("pc", Edge::Left, 0.5, &|_| true).is_none());
        assert!(d.cross("pc", Edge::Right, 0.5, &|_| false).is_none(), "offline");
        let back = d.cross("tab", Edge::Left, 0.0, &|_| true).unwrap();
        assert_eq!(back.target, "pc");
        let e = d.shared_edges("pc", &|_| true);
        assert_eq!(e.len(), 1);
        assert_eq!(e[0].0, Edge::Right);
    }
    #[test]
    fn second_screen_role_does_not_take_edges() {
        let mut d = desk();
        d.card_mut("tab").unwrap().role = Role::SecondScreen;
        assert!(d.cross("pc", Edge::Right, 0.5, &|_| true).is_none());
    }
    #[test]
    fn snap_never_overlaps() {
        let mut d = desk();
        // Drop the tablet half on top of the PC: it must end up beside it, touching.
        let t = d.card_mut("tab").unwrap();
        t.x = 1500.0;
        t.y = 300.0;
        d.snap("tab");
        let (pc, tab) = (d.card("pc").unwrap().clone(), d.card("tab").unwrap().clone());
        let overlap = tab.x < pc.right() && tab.right() > pc.x && tab.y < pc.bottom() && tab.bottom() > pc.y;
        assert!(!overlap, "{tab:?}");
        assert!(!d.shared_edges("tab", &|_| true).is_empty(), "still touching");
    }
    #[test]
    fn edge_switch_off_disables_crossing() {
        let mut d = desk();
        d.card_mut("tab").unwrap().edge = false;
        assert!(d.cross("pc", Edge::Right, 0.5, &|_| true).is_none());
    }
    #[test]
    fn lww() {
        let a = Desk { rev: 2, author: "a".into(), cards: vec![], v: 2 };
        let b = Desk { rev: 2, author: "b".into(), cards: vec![], v: 2 };
        assert!(a.is_older_than(&b));
        assert!(!b.is_older_than(&a));
    }
}
