//! The engine connects the core node to the platform: it owns screen hosting,
//! viewers, input focus, clipboard-on-focus, file transfers and audio routes.
//! The UI only reads [`State`] and calls engine methods.

use std::{
    collections::{BTreeMap, HashMap, HashSet, VecDeque},
    fs::File,
    io::{Read, Write},
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc, Arc,
    },
    time::{Duration, Instant},
};

use eframe::egui;
use parking_lot::Mutex;
use sha2::{Digest, Sha256};
use txu_core::{kind, AudioSource, Card, Consent, Ctrl, Desk, DisplayMode, Event, Frame, InputEvent, NearbyDevice, Node, PeerStatus, Role, FILE_CHUNK};

use crate::{
    kvm::{Action, KvmSource, SourceEvent},
    platform::{self, audio, displays},
    video,
};

#[derive(Clone, Debug, PartialEq)]
pub enum Focus {
    Local,
    /// Keyboard/mouse crossed the edge into this device.
    Edge(String),
    /// Pointer is inside this device's viewer window.
    Window(String),
}

#[derive(Clone, Debug, PartialEq)]
pub enum PromptKind {
    View { control: bool, extend: bool },
    Control,
}

#[derive(Clone, Debug)]
pub struct Prompt {
    pub peer: String,
    pub kind: PromptKind,
}

#[derive(Clone, Debug)]
pub struct Transfer {
    pub id: u64,
    pub peer: String,
    pub name: String,
    pub size: u64,
    pub done: u64,
    pub incoming: bool,
    /// None while running, Some(Ok(path or msg)) / Some(Err(msg)) when finished.
    pub result: Option<Result<String, String>>,
    pub started: Instant,
}

pub struct ViewerState {
    pub picture: Option<video::Picture>,
    pub fresh: bool,
    pub w: u32,
    pub h: u32,
    pub control: bool,
    pub extend: bool,
    pub status: String,
    pub fps: f32,
    /// Opened because of the desk role (Second screen / Mirror) rather than by hand.
    pub by_role: bool,
}

#[derive(Default)]
pub struct State {
    pub peers: Vec<PeerStatus>,
    pub nearby: Vec<NearbyDevice>,
    pub desk: Desk,
    pub focus: Option<Focus>,
    pub viewers: BTreeMap<String, ViewerState>,
    /// Peers currently viewing this screen.
    pub watchers: BTreeMap<String, bool>,
    pub prompts: VecDeque<Prompt>,
    pub toasts: Vec<(String, Instant)>,
    pub transfers: Vec<Transfer>,
    /// Audio this device is sending: (source, peer).
    pub sending: HashSet<(AudioSource, String)>,
    /// Audio this device is playing: (peer, source).
    pub playing: HashSet<(String, AudioSource)>,
    /// Receive routes the user asked for.
    pub wanted: HashSet<(String, AudioSource)>,
    pub kvm_status: String,
    pub pair_result: Option<(bool, String)>,
    /// Peer currently allowed to drive this device's input.
    pub input_owner: Option<String>,
    /// Mode of each PC whose screen is shown here, as it reported it.
    pub host_display: HashMap<String, DisplayMode>,
    pub display_confirm: Option<DisplayConfirm>,
    /// The keyboard/mouse capture reported the real desktop size (it then owns this device's card size).
    pub capture_bounds: bool,
}

/// "Keep this display setup?" while a PC's own screens are off.
#[derive(Clone, Debug)]
pub struct DisplayConfirm {
    pub peer: String,
    pub until: Instant,
    /// This PC's screens are off (otherwise: the peer's, shown here).
    pub mine: bool,
}

/// Unanswered after this long, the screens come back on.
const CONFIRM_SECS: u32 = 20;

/// "Second screen only" towards one device.
struct Only {
    peer: String,
    phase: OnlyPhase,
    /// Own screens are off while this is held; dropping it restores them.
    off: Option<displays::ScreensOff>,
}

enum OnlyPhase {
    /// Until the other device really receives video.
    Waiting(Instant),
    Applying,
    Confirm(Instant),
    Kept,
}

pub enum Msg {
    Node(Event),
    Kvm(SourceEvent),
    Tick,
}

struct HostHandle {
    viewers: Arc<Mutex<HashMap<String, bool>>>,
    keyframe: Arc<AtomicBool>,
    stop: Arc<AtomicBool>,
    source: Arc<Mutex<Option<Arc<platform::ScreenSource>>>>,
    /// Video has been sent to a viewer.
    live: Arc<AtomicBool>,
}

impl HostHandle {
    /// Stop quietly: viewers already moved on, so they get no "sharing stopped".
    fn retire(self) {
        self.viewers.lock().clear();
        self.stop.store(true, Ordering::Relaxed);
    }
}

struct Incoming {
    file: File,
    path: PathBuf,
    final_path: PathBuf,
    hasher: Sha256,
    size: u64,
    got: u64,
}

pub struct Engine {
    pub node: Node,
    pub state: Arc<Mutex<State>>,
    ctx: Arc<Mutex<Option<egui::Context>>>,
    tx: mpsc::Sender<Msg>,
    desktop: Arc<platform::Desktop>,
    downloads: PathBuf,
    data_dir: PathBuf,
    inner: Mutex<Inner>,
    /// Lock order: `only` before `inner` and `state`.
    only: Mutex<Option<Only>>,
}

#[derive(Default)]
struct Inner {
    mirror: Option<HostHandle>,
    extend: HashMap<String, HostHandle>,
    decoders: HashMap<String, mpsc::SyncSender<Vec<u8>>>,
    incoming: HashMap<(String, u64), Incoming>,
    captures: HashMap<AudioSource, (audio::AudioCapture, Arc<Mutex<HashSet<String>>>)>,
    players: HashMap<(String, AudioSource), audio::AudioPlayer>,
    player_failed: HashMap<(String, AudioSource), Instant>,
    clip_last: Option<u64>,
    edge: Option<platform::EdgeCapture>,
    edge_failed: bool,
    kvm: KvmSource,
    barriers: Vec<(txu_core::Edge, f32, f32)>,
}

impl Engine {
    pub fn start(node: Node, events: mpsc::Receiver<Event>, data_dir: &Path) -> Arc<Self> {
        audio::cleanup();
        let (tx, rx) = mpsc::channel();
        let downloads = dirs::download_dir().unwrap_or_else(|| dirs::home_dir().unwrap_or_default().join("Downloads")).join("Trinix Ultra");
        let engine = Arc::new(Self {
            state: Arc::new(Mutex::new(State { peers: node.peers(), desk: node.desk(), focus: Some(Focus::Local), ..Default::default() })),
            node,
            ctx: Arc::new(Mutex::new(None)),
            tx: tx.clone(),
            desktop: platform::Desktop::new(data_dir),
            downloads,
            data_dir: data_dir.to_path_buf(),
            inner: Mutex::new(Inner::default()),
            only: Mutex::new(None),
        });
        let t = tx.clone();
        std::thread::spawn(move || {
            for e in events {
                if t.send(Msg::Node(e)).is_err() {
                    break;
                }
            }
        });
        let t = tx.clone();
        std::thread::spawn(move || loop {
            std::thread::sleep(Duration::from_millis(500));
            if t.send(Msg::Tick).is_err() {
                break;
            }
        });
        let e = engine.clone();
        std::thread::Builder::new().name("txu-engine".into()).spawn(move || {
            for msg in rx {
                e.handle(msg);
            }
        }).expect("engine thread");
        engine
    }

    /// One setup moment: on the first run with paired devices, ask the desktop for
    /// screen/control permission right away so it is remembered for later use.
    pub fn prepare_permissions(self: &Arc<Self>) {
        if std::env::var_os("TXU_NO_EDGES").is_some() || !self.desktop.needs_first_permission() || self.node.peers().is_empty() {
            return;
        }
        let e = self.clone();
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_secs(2));
            match e.desktop.session() {
                Ok(_) => log::info!("screen & control permission granted and remembered"),
                Err(err) => log::warn!("screen & control permission: {err:#}"),
            }
        });
    }

    pub fn set_ctx(&self, ctx: egui::Context) {
        *self.ctx.lock() = Some(ctx);
    }
    fn repaint(&self) {
        if let Some(c) = self.ctx.lock().as_ref() {
            c.request_repaint();
        }
    }
    pub fn toast(&self, text: impl Into<String>) {
        let text = text.into();
        log::info!("{text}");
        let mut s = self.state.lock();
        s.toasts.push((text, Instant::now()));
        if s.toasts.len() > 4 {
            s.toasts.remove(0);
        }
        drop(s);
        self.repaint();
    }
    fn name_of(&self, id: &str) -> String {
        self.state.lock().peers.iter().find(|p| p.id == id).map(|p| p.name.clone()).unwrap_or_else(|| txu_core::short_id(id))
    }

    fn handle(self: &Arc<Self>, msg: Msg) {
        match msg {
            Msg::Node(ev) => self.on_node(ev),
            Msg::Kvm(ev) => self.on_kvm(ev),
            Msg::Tick => self.tick(),
        }
        self.repaint();
    }

    fn tick(self: &Arc<Self>) {
        let mut s = self.state.lock();
        s.toasts.retain(|t| t.1.elapsed() < Duration::from_secs(6));
        if s.display_confirm.as_ref().is_some_and(|c| Instant::now() > c.until) {
            s.display_confirm = None;
        }
        drop(s);
        self.tick_only();
        self.refresh_edges();
    }

    // ------------------------------------------------------------------ node

    fn on_node(self: &Arc<Self>, ev: Event) {
        match ev {
            Event::Peers(p) => {
                self.state.lock().peers = p;
                self.apply_roles();
            }
            Event::Nearby(n) => self.state.lock().nearby = n,
            Event::Desk(d) => {
                self.state.lock().desk = d;
                self.apply_roles();
                self.refresh_edges();
            }
            Event::Connected(peer) => self.restore_routes(&peer),
            Event::Disconnected(peer) => self.peer_gone(&peer),
            Event::PairResult { ok, message, .. } => {
                self.state.lock().pair_result = Some((ok, message.clone()));
                if ok {
                    self.toast("Paired");
                }
            }
            Event::NeedKeyframe(peer) => self.keyframe_for(&peer),
            Event::Frame(peer, frame) => self.on_frame(&peer, frame),
        }
    }

    fn peer_gone(self: &Arc<Self>, peer: &str) {
        self.unwatch(peer);
        if let Some(v) = self.state.lock().viewers.get_mut(peer) {
            v.status = "Disconnected · waiting to reconnect".into();
        }
        self.inner.lock().decoders.remove(peer);
        {
            let mut inner = self.inner.lock();
            inner.players.retain(|(p, _), _| p != peer);
            for (_, (_, set)) in inner.captures.iter() {
                set.lock().remove(peer);
            }
        }
        {
            let mut s = self.state.lock();
            s.sending.retain(|(_, p)| p != peer);
            s.playing.retain(|(p, _)| p != peer);
            if s.input_owner.as_deref() == Some(peer) {
                s.input_owner = None;
            }
            if matches!(&s.focus, Some(Focus::Edge(p)) | Some(Focus::Window(p)) if p == peer) {
                s.focus = Some(Focus::Local);
            }
        }
        self.stop_unused_captures();
        let release = {
            let mut inner = self.inner.lock();
            if inner.kvm.target() == Some(peer) {
                let node = self.node.clone();
                inner.kvm.abort(&node, &mut |_| {})
            } else {
                None
            }
        };
        if let Some((x, y)) = release {
            if let Some(e) = self.inner.lock().edge.as_ref() {
                e.release(x, y);
            }
        }
    }

    fn on_frame(self: &Arc<Self>, peer: &str, frame: Frame) {
        match frame.kind {
            kind::CTRL => {
                if let Some(c) = frame.parse_ctrl() {
                    self.on_ctrl(peer, c);
                }
            }
            kind::INPUT => {
                if let Some(ev) = frame.parse_input() {
                    self.on_input(peer, ev);
                }
            }
            kind::VIDEO => {
                if let Some(tx) = self.inner.lock().decoders.get(peer) {
                    if let Some((_, _, key, au)) = frame.parse_video() {
                        if tx.try_send(au.to_vec()).is_err() && !key {
                            // Decoder is behind: ask for a fresh keyframe.
                            self.node.send_ctrl(peer, &Ctrl::Keyframe);
                        }
                    }
                }
            }
            kind::AUDIO => self.on_audio(peer, &frame),
            kind::FILE => self.on_file_chunk(peer, &frame),
            kind::CLIP_IMAGE => self.set_clip_image(peer, &frame.data),
            _ => {}
        }
    }

    fn perms(&self, peer: &str) -> txu_core::Permissions {
        self.node.permissions(peer).unwrap_or_default()
    }

    fn on_ctrl(self: &Arc<Self>, peer: &str, c: Ctrl) {
        match c {
            Ctrl::ViewRequest { control, extend } => {
                let p = self.perms(peer);
                match p.view {
                    Consent::Never => {
                        self.node.send_ctrl(peer, &Ctrl::ViewDenied { reason: "Screen viewing is turned off for this device".into() });
                    }
                    Consent::Always => self.start_hosting(peer, control && p.control != Consent::Never, extend),
                    Consent::Ask => {
                        self.state.lock().prompts.push_back(Prompt { peer: peer.into(), kind: PromptKind::View { control, extend } });
                        self.focus_window();
                    }
                }
            }
            Ctrl::ViewStarted { stream: _, w, h, control } => {
                let mut s = self.state.lock();
                if let Some(v) = s.viewers.get_mut(peer) {
                    v.w = w;
                    v.h = h;
                    v.control = control;
                    v.status = if control { "Connected · you can control it".into() } else { "Connected · view only".into() };
                }
            }
            Ctrl::ViewDenied { reason } => {
                let mut s = self.state.lock();
                if let Some(v) = s.viewers.get_mut(peer) {
                    v.status = format!("Not shared: {reason}");
                }
                drop(s);
                self.inner.lock().decoders.remove(peer);
                self.toast(format!("{}: {reason}", self.name_of(peer)));
            }
            Ctrl::ViewStop { reason } => {
                // Either the host stopped sending to us, or our viewer left.
                let was_watching = self.state.lock().watchers.contains_key(peer);
                if was_watching {
                    self.unwatch(peer);
                } else {
                    self.inner.lock().decoders.remove(peer);
                    let mut s = self.state.lock();
                    if let Some(v) = s.viewers.get_mut(peer) {
                        v.status = if reason.is_empty() { "Sharing stopped".into() } else { reason };
                    }
                }
            }
            Ctrl::DisplaySet { mode } => {
                // Switching this PC's screens off is control, so it needs that permission.
                let p = self.perms(peer);
                if p.view == Consent::Never || (mode == DisplayMode::Only && p.control != Consent::Always) {
                    self.node.send_ctrl(peer, &Ctrl::Notice { text: "Not allowed by this device's permissions".into() });
                } else {
                    self.set_display_mode(peer, mode);
                }
            }
            Ctrl::DisplayState { mode, confirm_secs } => {
                let mut s = self.state.lock();
                s.host_display.insert(peer.to_string(), mode);
                if confirm_secs > 0 {
                    s.display_confirm = Some(DisplayConfirm { peer: peer.into(), until: Instant::now() + Duration::from_secs(confirm_secs.min(60) as u64), mine: false });
                    drop(s);
                    self.focus_window();
                } else if s.display_confirm.as_ref().is_some_and(|c| !c.mine && c.peer == peer) {
                    s.display_confirm = None;
                }
            }
            Ctrl::DisplayKeep { keep } => self.confirm_only(peer, keep),
            Ctrl::Keyframe => self.keyframe_for(peer),
            Ctrl::Stats { .. } => {}
            Ctrl::KvmEnter { x, y, .. } => {
                if !self.claim_input(peer) {
                    return;
                }
                self.inject(InputEvent::Abs { x, y });
            }
            Ctrl::KvmLeave => {
                // Focus leaves this device: hand our clipboard back (clipboard follows focus).
                self.push_clipboard(peer);
                let mut s = self.state.lock();
                if s.input_owner.as_deref() == Some(peer) {
                    s.input_owner = None;
                }
            }
            Ctrl::ClipText { text } => self.set_clip_text(peer, text),
            Ctrl::FileOffer { id, name, size } => self.file_offer(peer, id, &name, size),
            Ctrl::FileDone { id, sha256 } => self.file_done(peer, id, &sha256),
            Ctrl::FileCancel { id, reason } => {
                log::info!("file {id:x} cancelled by peer: {reason}");
                self.file_cancel(peer, id, &reason, true)
            }
            Ctrl::FileResult { id, ok, message } => {
                log::info!("file {id:x} result ok={ok} {message}");
                let mut s = self.state.lock();
                if let Some(t) = s.transfers.iter_mut().find(|t| t.id == id && t.peer == peer && !t.incoming) {
                    t.result = Some(if ok { Ok("Delivered".into()) } else { Err(message) });
                }
            }
            Ctrl::AudioRequest { source, on } => {
                if on {
                    if !self.perms(peer).audio {
                        self.node.send_ctrl(peer, &Ctrl::AudioState { source, on: false, error: "Audio sharing is turned off for this device".into() });
                    } else {
                        self.start_sending_audio(source, peer);
                    }
                } else {
                    self.stop_sending_audio(source, peer);
                }
            }
            Ctrl::AudioState { source, on, error } => {
                if !on {
                    self.inner.lock().players.remove(&(peer.to_string(), source));
                    let mut s = self.state.lock();
                    s.playing.remove(&(peer.to_string(), source));
                    s.wanted.remove(&(peer.to_string(), source));
                    drop(s);
                    if !error.is_empty() {
                        self.toast(format!("{}: {error}", self.name_of(peer)));
                    }
                }
            }
            Ctrl::Notice { text } => self.toast(format!("{}: {text}", self.name_of(peer))),
            Ctrl::Info { .. } | Ctrl::Desk { .. } => {}
        }
    }

    // ------------------------------------------------------------------ input

    /// One source drives this device at a time.
    fn claim_input(&self, peer: &str) -> bool {
        let p = self.perms(peer);
        if p.control == Consent::Never {
            self.node.send_ctrl(peer, &Ctrl::Notice { text: "Control is turned off on this device".into() });
            return false;
        }
        let previous = {
            let mut s = self.state.lock();
            let prev = s.input_owner.replace(peer.to_string());
            prev.filter(|x| x != peer)
        };
        if let Some(prev) = previous {
            self.node.send_ctrl(&prev, &Ctrl::Notice { text: format!("{} took control", self.name_of(peer)) });
        }
        true
    }

    fn on_input(&self, peer: &str, ev: InputEvent) {
        // Viewer with control rights: inject into the shared screen.
        let host = {
            let inner = self.inner.lock();
            let from_extend = inner.extend.get(peer).map(|h| (h.source.clone(), *h.viewers.lock().get(peer).unwrap_or(&false)));
            from_extend.or_else(|| inner.mirror.as_ref().and_then(|m| m.viewers.lock().get(peer).copied().map(|c| (m.source.clone(), c))))
        };
        if let Some((source, control)) = host {
            if control {
                if self.state.lock().input_owner.as_deref() != Some(peer) && !self.claim_input(peer) {
                    return;
                }
                if let Some(src) = source.lock().as_ref() {
                    src.inject(ev);
                }
            }
            return;
        }
        // Keyboard/mouse sharing target.
        if self.state.lock().input_owner.as_deref() == Some(peer) {
            self.inject(ev);
        }
    }

    fn inject(&self, ev: InputEvent) {
        self.desktop.inject_nonblocking(ev);
    }

    // ------------------------------------------------------------------ hosting

    fn start_hosting(self: &Arc<Self>, peer: &str, control: bool, extend: bool) {
        let stream: u32 = rand::random();
        if !extend {
            // A copy of a screen that is off would be black.
            self.end_only(peer, true);
        }
        if extend {
            let h = self.spawn_host(stream, true);
            h.viewers.lock().insert(peer.to_string(), control);
            let mut inner = self.inner.lock();
            if let Some(old) = inner.extend.insert(peer.to_string(), h) {
                old.retire();
            }
            // Switched from Duplicate: leave the shared copy.
            let last = inner.mirror.as_ref().is_some_and(|m| {
                let mut v = m.viewers.lock();
                v.remove(peer).is_some() && v.is_empty()
            });
            if last {
                if let Some(m) = inner.mirror.take() {
                    m.retire();
                }
            }
        } else {
            let mut inner = self.inner.lock();
            // Switched from Extend: remove the extra monitor.
            if let Some(old) = inner.extend.remove(peer) {
                old.retire();
            }
            if inner.mirror.as_ref().is_none_or(|m| m.stop.load(Ordering::Relaxed)) {
                inner.mirror = Some(self.spawn_host(stream, false));
            }
            let m = inner.mirror.as_ref().expect("mirror");
            m.viewers.lock().insert(peer.to_string(), control);
            m.keyframe.store(true, Ordering::Relaxed);
        }
        self.state.lock().watchers.insert(peer.to_string(), control);
        self.report_display(peer, 0);
        self.toast(format!("{} is {} this screen", self.name_of(peer), if extend { "extending" } else if control { "viewing and controlling" } else { "viewing" }));
    }

    fn unwatch(&self, peer: &str) {
        let mut inner = self.inner.lock();
        if let Some(h) = inner.extend.remove(peer) {
            h.stop.store(true, Ordering::Relaxed);
        }
        if let Some(m) = &inner.mirror {
            let mut v = m.viewers.lock();
            v.remove(peer);
            if v.is_empty() {
                m.stop.store(true, Ordering::Relaxed);
            }
        }
        if inner.mirror.as_ref().is_some_and(|m| m.stop.load(Ordering::Relaxed)) {
            inner.mirror = None;
        }
        drop(inner);
        let mut s = self.state.lock();
        s.watchers.remove(peer);
        if s.input_owner.as_deref() == Some(peer) {
            s.input_owner = None;
        }
        drop(s);
        // The other device stopped showing this PC: never leave it without a screen.
        self.end_only(peer, false);
    }

    pub fn stop_sharing_with(&self, peer: &str) {
        self.unwatch(peer);
        self.node.send_ctrl(peer, &Ctrl::ViewStop { reason: "Sharing was stopped".into() });
    }

    fn keyframe_for(&self, peer: &str) {
        let inner = self.inner.lock();
        if let Some(h) = inner.extend.get(peer) {
            h.keyframe.store(true, Ordering::Relaxed);
        } else if let Some(m) = &inner.mirror {
            m.keyframe.store(true, Ordering::Relaxed);
        }
    }

    fn spawn_host(self: &Arc<Self>, stream: u32, extend: bool) -> HostHandle {
        let h = HostHandle {
            viewers: Arc::new(Mutex::new(HashMap::new())),
            keyframe: Arc::new(AtomicBool::new(true)),
            stop: Arc::new(AtomicBool::new(false)),
            source: Arc::new(Mutex::new(None)),
            live: Arc::new(AtomicBool::new(false)),
        };
        let (viewers, keyframe, stop, slot, live) = (h.viewers.clone(), h.keyframe.clone(), h.stop.clone(), h.source.clone(), h.live.clone());
        let e = self.clone();
        std::thread::Builder::new()
            .name("txu-host".into())
            .spawn(move || {
                let result = (|| -> anyhow::Result<()> {
                    let source = Arc::new(if extend { platform::ScreenSource::extend()? } else { platform::ScreenSource::mirror(&e.desktop)? });
                    *slot.lock() = Some(source.clone());
                    let mut enc: Option<video::Encoder> = None;
                    let mut last: Option<platform::RawFrame> = None;
                    let mut announced: HashSet<String> = HashSet::new();
                    let start = Instant::now();
                    while !stop.load(Ordering::Relaxed) {
                        let frame = source.next(Duration::from_millis(100))?;
                        if let Some(f) = frame {
                            last = Some(f);
                        } else if !keyframe.load(Ordering::Relaxed) {
                            continue;
                        }
                        let Some(f) = last.as_ref() else { continue };
                        if enc.as_ref().is_none_or(|x| !x.matches(f.w, f.h)) {
                            enc = Some(video::Encoder::new(f.w, f.h)?);
                            announced.clear();
                        }
                        let encoder = enc.as_mut().expect("encoder");
                        let targets: Vec<(String, bool)> = viewers.lock().iter().map(|(k, v)| (k.clone(), *v)).collect();
                        if targets.is_empty() {
                            continue;
                        }
                        for (p, control) in &targets {
                            if announced.insert(p.clone()) {
                                e.node.send_ctrl(p, &Ctrl::ViewStarted { stream, w: encoder.w, h: encoder.h, control: *control });
                                keyframe.store(true, Ordering::Relaxed);
                            }
                        }
                        if keyframe.swap(false, Ordering::Relaxed) {
                            encoder.request_keyframe();
                        }
                        if let Some((au, key)) = encoder.encode(f.w, f.h, &f.bgra)? {
                            let pts = start.elapsed().as_micros() as u64;
                            let vf = Frame::video(stream, pts, key, &au);
                            for (p, _) in &targets {
                                if e.node.send(p, vf.clone()) {
                                    live.store(true, Ordering::Relaxed);
                                }
                            }
                        }
                        e.desktop.touch();
                    }
                    Ok(())
                })();
                *slot.lock() = None;
                let peers: Vec<String> = viewers.lock().keys().cloned().collect();
                if stop.load(Ordering::Relaxed) && peers.is_empty() {
                    // Retired: another mode took over.
                } else if let Err(err) = result {
                    log::warn!("hosting: {err:#}");
                    for p in &peers {
                        e.node.send_ctrl(p, &Ctrl::ViewDenied { reason: format!("{err:#}") });
                        e.unwatch(p);
                    }
                    e.toast(format!("Screen sharing stopped: {err:#}"));
                } else {
                    for p in &peers {
                        e.node.send_ctrl(p, &Ctrl::ViewStop { reason: String::new() });
                    }
                }
                e.repaint();
            })
            .expect("host thread");
        h
    }

    // ------------------------------------------------------------------ viewing

    pub fn view(self: &Arc<Self>, peer: &str, control: bool, extend: bool, by_role: bool) {
        let (tx, rx) = mpsc::sync_channel::<Vec<u8>>(8);
        self.inner.lock().decoders.insert(peer.to_string(), tx);
        self.state.lock().viewers.insert(
            peer.to_string(),
            ViewerState { picture: None, fresh: false, w: 0, h: 0, control: false, extend, status: "Asking the device to share its screen…".into(), fps: 0.0, by_role },
        );
        let e = self.clone();
        let p = peer.to_string();
        std::thread::Builder::new()
            .name("txu-decode".into())
            .spawn(move || {
                let mut dec = match video::Decoder::new() {
                    Ok(d) => d,
                    Err(err) => {
                        e.toast(format!("Video decoder: {err}"));
                        return;
                    }
                };
                let mut frames = 0u32;
                let mut logged_first = false;
                let mut since = Instant::now();
                for au in rx {
                    match dec.decode(&au) {
                        Ok(Some(pic)) => {
                            if !logged_first {
                                logged_first = true;
                                log::info!("first video frame from {}: {}x{}", txu_core::short_id(&p), pic.w, pic.h);
                            }
                            frames += 1;
                            let mut s = e.state.lock();
                            if let Some(v) = s.viewers.get_mut(&p) {
                                v.picture = Some(pic);
                                v.fresh = true;
                                if since.elapsed() > Duration::from_secs(1) {
                                    v.fps = frames as f32 / since.elapsed().as_secs_f32();
                                    log::debug!("viewer fps {:.1}", v.fps);
                                    frames = 0;
                                    since = Instant::now();
                                }
                            }
                            drop(s);
                            e.repaint();
                        }
                        Ok(None) => {}
                        Err(_) => {
                            e.node.send_ctrl(&p, &Ctrl::Keyframe);
                        }
                    }
                }
            })
            .expect("decoder thread");
        self.node.send_ctrl(peer, &Ctrl::ViewRequest { control, extend });
        // Viewing brings the device's sound along (can be turned off on the card).
        if !extend && self.node.info(peer).is_some_and(|i| i.caps.audio_out.contains(&AudioSource::System)) {
            self.request_audio(peer, AudioSource::System, true);
        }
    }

    pub fn stop_view(&self, peer: &str) {
        self.inner.lock().decoders.remove(peer);
        let by_role = self.state.lock().viewers.remove(peer).is_some_and(|v| v.by_role);
        let _ = by_role;
        self.node.send_ctrl(peer, &Ctrl::ViewStop { reason: String::new() });
        let wanted = self.state.lock().wanted.contains(&(peer.to_string(), AudioSource::System));
        if wanted {
            self.request_audio(peer, AudioSource::System, false);
        }
        self.set_window_focus(peer, false);
    }

    /// Input typed/clicked inside a viewer window.
    pub fn viewer_input(&self, peer: &str, ev: InputEvent) {
        self.node.send(peer, Frame::input(&ev));
    }

    /// Pointer entered/left a viewer window: focus (and the clipboard) follows.
    pub fn set_window_focus(&self, peer: &str, on: bool) {
        let mut s = self.state.lock();
        let now = if on { Focus::Window(peer.to_string()) } else { Focus::Local };
        if s.focus.as_ref() == Some(&now) {
            return;
        }
        let was_remote = matches!(&s.focus, Some(Focus::Window(p)) if p == peer);
        s.focus = Some(now);
        drop(s);
        if on {
            self.push_clipboard(peer);
        } else if was_remote {
            self.node.send(peer, Frame::input(&InputEvent::ReleaseAll));
            self.node.send_ctrl(peer, &Ctrl::KvmLeave);
        }
    }

    /// Desk roles drive viewing: a card set to Second screen / Mirror of a
    /// host makes *that* device request the stream from the host.
    fn apply_roles(self: &Arc<Self>) {
        let me = self.node.id();
        let (card, viewers): (Option<Card>, Vec<(String, bool)>) = {
            let s = self.state.lock();
            (s.desk.card(&me).cloned(), s.viewers.iter().map(|(k, v)| (k.clone(), v.by_role)).collect())
        };
        let Some(card) = card else { return };
        let allowed = |host: &str| self.perms(host).project;
        let desired = match card.role {
            Role::Own => None,
            Role::SecondScreen | Role::Mirror if !card.host.is_empty() && !allowed(&card.host) => None,
            Role::SecondScreen | Role::Mirror if !card.host.is_empty() && self.node.is_connected(&card.host) => Some((card.host.clone(), card.role == Role::SecondScreen)),
            _ => None,
        };
        for (p, by_role) in viewers {
            if by_role && desired.as_ref().is_none_or(|d| d.0 != p) {
                self.stop_view(&p);
            }
        }
        if let Some((host, extend)) = desired {
            let active = self.state.lock().viewers.get(&host).is_some_and(|v| v.by_role && v.extend == extend);
            if !active {
                self.view(&host, true, extend, true);
            }
        }
    }

    /// Cast this device's screen onto `peer`'s screen, in the mode used last.
    pub fn cast(self: &Arc<Self>, peer: &str, on: bool) {
        if on {
            let saved = std::fs::read(self.data_dir.join("display-mode.json")).ok().and_then(|b| serde_json::from_slice(&b).ok());
            let mode = match saved {
                Some(DisplayMode::Duplicate) => DisplayMode::Duplicate,
                _ if platform::has_virtual_display() => DisplayMode::Extend,
                _ => DisplayMode::Duplicate,
            };
            self.set_display_mode(peer, mode);
        } else {
            self.end_only(peer, true);
            self.set_role(peer, Role::Own, "");
        }
    }

    /// Show this PC on `peer` as an extra monitor, a copy, or the only screen.
    pub fn set_display_mode(self: &Arc<Self>, peer: &str, mode: DisplayMode) {
        if mode != DisplayMode::Duplicate && !platform::has_virtual_display() {
            self.toast("Extend needs the virtual display: use Install virtual display first");
            return;
        }
        if mode == DisplayMode::Only {
            if !displays::can_only_other() {
                self.toast("Second screen only needs KDE Plasma on Linux");
                return;
            }
            let current = self.only.lock().as_ref().map(|o| o.peer.clone());
            match current {
                Some(p) if p == peer => return,
                Some(p) => self.end_only(&p, true),
                None => {}
            }
            *self.only.lock() = Some(Only { peer: peer.into(), phase: OnlyPhase::Waiting(Instant::now()), off: None });
        } else {
            self.end_only(peer, true);
            if let Ok(b) = serde_json::to_vec(&mode) {
                let _ = std::fs::write(self.data_dir.join("display-mode.json"), b);
            }
        }
        let me = self.node.id();
        self.set_role(peer, if mode == DisplayMode::Duplicate { Role::Mirror } else { Role::SecondScreen }, &me);
        self.report_display(peer, 0);
        self.repaint();
    }

    /// How this PC's screen is shown on `peer` right now.
    pub fn display_mode(&self, peer: &str) -> Option<DisplayMode> {
        if self.only.lock().as_ref().is_some_and(|o| o.peer == peer) {
            return Some(DisplayMode::Only);
        }
        let me = self.node.id();
        self.state.lock().desk.card(peer).filter(|c| c.host == me).and_then(|c| match c.role {
            Role::Own => None,
            Role::SecondScreen => Some(DisplayMode::Extend),
            Role::Mirror => Some(DisplayMode::Duplicate),
        })
    }

    /// Ask the PC shown here to change its mode.
    pub fn ask_display_mode(&self, host: &str, mode: DisplayMode) {
        self.node.send_ctrl(host, &Ctrl::DisplaySet { mode });
    }

    fn report_display(&self, peer: &str, confirm_secs: u32) {
        if let Some(mode) = self.display_mode(peer) {
            self.node.send_ctrl(peer, &Ctrl::DisplayState { mode, confirm_secs });
        }
    }

    /// Leave "Second screen only": this PC's screens come back on.
    /// `even_waiting` also cancels a request that has not taken effect yet.
    fn end_only(&self, peer: &str, even_waiting: bool) {
        let ended = {
            let mut only = self.only.lock();
            match only.as_ref() {
                Some(o) if o.peer == peer && (even_waiting || !matches!(o.phase, OnlyPhase::Waiting(_))) => only.take(),
                _ => None,
            }
        };
        let Some(ended) = ended else { return };
        {
            let mut s = self.state.lock();
            if s.display_confirm.as_ref().is_some_and(|c| c.mine) {
                s.display_confirm = None;
            }
        }
        // Restoring talks to the desktop and takes a moment.
        std::thread::spawn(move || drop(ended));
        self.report_display(peer, 0);
        self.repaint();
    }

    /// Answer to "Keep this display setup?" from the viewer or from this PC.
    pub fn confirm_only(&self, peer: &str, keep: bool) {
        if !keep {
            return self.end_only(peer, true);
        }
        let mut only = self.only.lock();
        if let Some(o) = only.as_mut().filter(|o| o.peer == peer && matches!(o.phase, OnlyPhase::Confirm(_))) {
            o.phase = OnlyPhase::Kept;
        } else {
            return;
        }
        drop(only);
        self.state.lock().display_confirm = None;
        self.report_display(peer, 0);
        self.repaint();
    }

    fn tick_only(self: &Arc<Self>) {
        let mut only = self.only.lock();
        let Some(o) = only.as_mut() else { return };
        let peer = o.peer.clone();
        match o.phase {
            OnlyPhase::Waiting(since) => {
                if self.inner.lock().extend.get(&peer).is_some_and(|h| h.live.load(Ordering::Relaxed)) {
                    o.phase = OnlyPhase::Applying;
                    drop(only);
                    let e = self.clone();
                    std::thread::spawn(move || e.apply_only(&peer));
                } else if since.elapsed() > Duration::from_secs(150) {
                    drop(only);
                    self.end_only(&peer, true);
                }
            }
            OnlyPhase::Confirm(until) if Instant::now() > until => {
                drop(only);
                self.end_only(&peer, true);
                self.toast("Not confirmed, so this PC's screen is back on");
            }
            _ => {}
        }
    }

    fn apply_only(&self, peer: &str) {
        let result = displays::screens_off();
        let mut only = self.only.lock();
        let current = only.as_mut().filter(|o| o.peer == peer && matches!(o.phase, OnlyPhase::Applying));
        match (result, current) {
            (Ok(off), Some(o)) => {
                let until = Instant::now() + Duration::from_secs(CONFIRM_SECS as u64);
                o.off = Some(off);
                o.phase = OnlyPhase::Confirm(until);
                drop(only);
                self.state.lock().display_confirm = Some(DisplayConfirm { peer: peer.into(), until, mine: true });
                self.report_display(peer, CONFIRM_SECS);
                self.focus_window();
            }
            // Cancelled meanwhile: dropping `off` restores the screens.
            (Ok(off), None) => {
                drop(only);
                drop(off);
            }
            (Err(err), current) => {
                let active = current.is_some();
                drop(only);
                if active {
                    self.end_only(peer, true);
                    self.toast(format!("Second screen only: {err:#}"));
                }
            }
        }
        self.repaint();
    }

    /// The app is closing: bring this PC's screens back before it goes.
    pub fn shutdown(&self) {
        drop(self.only.lock().take());
    }

    /// Is this device currently cast onto `peer`?
    pub fn casting_to(&self, peer: &str) -> bool {
        let me = self.node.id();
        self.state.lock().desk.card(peer).is_some_and(|c| c.role != Role::Own && c.host == me)
    }

    /// I/O sharing: keyboard & mouse cross the shared edge in both directions.
    pub fn set_io(&self, peer: &str, on: bool) {
        let me = self.node.id();
        self.node.update_desk(|d| {
            let mut changed = false;
            for id in [peer, me.as_str()] {
                if let Some(c) = d.card_mut(id) {
                    if c.edge != on {
                        c.edge = on;
                        changed = true;
                    }
                }
            }
            changed
        });
    }

    /// Side by side (keyboard/mouse across the edge) on or off for a device.
    pub fn set_edge(&self, peer: &str, on: bool) {
        self.node.update_desk(|d| match d.card_mut(peer) {
            Some(c) if c.edge != on => {
                c.edge = on;
                true
            }
            _ => false,
        });
    }

    /// Change a device's role on the shared desk.
    pub fn set_role(&self, peer: &str, role: Role, host: &str) {
        self.node.update_desk(|d| match d.card_mut(peer) {
            Some(c) if c.role != role || c.host != host => {
                c.role = role;
                c.host = host.to_string();
                true
            }
            _ => false,
        });
    }

    // ------------------------------------------------------------------ prompts

    pub fn answer(self: &Arc<Self>, allow: bool, control: bool) {
        let Some(p) = self.state.lock().prompts.pop_front() else { return };
        match p.kind {
            PromptKind::View { extend, .. } => {
                if allow {
                    self.start_hosting(&p.peer, control, extend);
                } else {
                    self.node.send_ctrl(&p.peer, &Ctrl::ViewDenied { reason: "Declined on the device".into() });
                }
            }
            PromptKind::Control => {}
        }
    }

    fn focus_window(&self) {
        if let Some(c) = self.ctx.lock().as_ref() {
            c.send_viewport_cmd(egui::ViewportCommand::Focus);
            c.send_viewport_cmd(egui::ViewportCommand::RequestUserAttention(egui::UserAttentionType::Informational));
        }
    }

    // ------------------------------------------------------------------ keyboard/mouse sharing (source)

    fn refresh_edges(self: &Arc<Self>) {
        // Test runs set TXU_NO_EDGES so they never ask the desktop for input capture.
        if std::env::var_os("TXU_NO_EDGES").is_some() {
            return;
        }
        let me = self.node.id();
        let desk = self.state.lock().desk.clone();
        let node = self.node.clone();
        let spans: Vec<_> = desk
            .shared_edges(&me, &|id| node.is_connected(id))
            .into_iter()
            .filter(|(_, _, _, id)| node.info(id).is_some_and(|i| i.caps.control))
            .map(|(e, a, b, _)| (e, a, b))
            .collect();
        let mut inner = self.inner.lock();
        if spans == inner.barriers && (inner.edge.is_some() || spans.is_empty() || inner.edge_failed) {
            return;
        }
        inner.barriers = spans.clone();
        if spans.is_empty() {
            if inner.edge.is_some() {
                if let Some(e) = &inner.edge {
                    e.set_barriers(vec![]);
                }
            }
            drop(inner);
            self.state.lock().kvm_status = String::new();
            return;
        }
        if let Some(e) = &inner.edge {
            e.set_barriers(spans);
            drop(inner);
            self.state.lock().kvm_status = "Keyboard & mouse sharing is on".into();
            return;
        }
        if inner.edge_failed {
            return;
        }
        // Start capture (may show a system permission dialog).
        inner.edge_failed = true; // set until it succeeds, to avoid repeated dialogs
        drop(inner);
        self.state.lock().kvm_status = "Asking the desktop for keyboard & mouse sharing…".into();
        let e = self.clone();
        std::thread::spawn(move || {
            let tx = e.tx.clone();
            let (stx, srx) = mpsc::channel();
            std::thread::spawn(move || {
                for ev in srx {
                    if tx.send(Msg::Kvm(ev)).is_err() {
                        break;
                    }
                }
            });
            match platform::EdgeCapture::start(stx) {
                Ok(cap) => {
                    log::info!("edge sharing: capture session ready");
                    let mut inner = e.inner.lock();
                    cap.set_barriers(inner.barriers.clone());
                    inner.edge = Some(cap);
                    inner.edge_failed = false;
                    drop(inner);
                    e.state.lock().kvm_status = "Keyboard & mouse sharing is on".into();
                }
                Err(err) => {
                    log::warn!("edge sharing: {err:#}");
                    e.state.lock().kvm_status = format!("Keyboard & mouse sharing unavailable: {err:#}");
                }
            }
            e.repaint();
        });
    }

    /// Retry keyboard/mouse sharing after a failure (from the UI).
    pub fn retry_edges(self: &Arc<Self>) {
        let mut inner = self.inner.lock();
        inner.edge_failed = false;
        inner.barriers.clear();
        drop(inner);
        self.refresh_edges();
    }

    fn on_kvm(self: &Arc<Self>, ev: SourceEvent) {
        match &ev {
            SourceEvent::Motion { .. } | SourceEvent::Key { .. } | SourceEvent::Button { .. } | SourceEvent::Scroll { .. } => {}
            other => log::info!("edge sharing: {other:?}"),
        }
        if let SourceEvent::Failed(err) = &ev {
            let mut inner = self.inner.lock();
            inner.edge = None;
            inner.edge_failed = true;
            drop(inner);
            self.state.lock().kvm_status = format!("Keyboard & mouse sharing stopped: {err}");
        }
        let desk = self.state.lock().desk.clone();
        let node = self.node.clone();
        let mut entered = vec![];
        let mut left = vec![];
        let action = {
            let mut inner = self.inner.lock();
            if let SourceEvent::Bounds(b) = &ev {
                self.state.lock().capture_bounds = true;
                // The card follows the real desktop size.
                let (w, h) = (b.w as f32, b.h as f32);
                let me = node.id();
                let changed = desk.card(&me).is_some_and(|c| (c.w - w).abs() > 1.0 || (c.h - h).abs() > 1.0);
                if changed {
                    node.update_desk(|d| {
                        if let Some(c) = d.card_mut(&me) {
                            c.w = w;
                            c.h = h;
                        }
                        true
                    });
                }
            }
            inner.kvm.handle(ev, &node, &desk, &mut |p| entered.push(p.to_string()), &mut |p| left.push(p.to_string()))
        };
        for p in &left {
            let mut s = self.state.lock();
            if s.focus == Some(Focus::Edge(p.clone())) {
                s.focus = Some(Focus::Local);
            }
        }
        for p in &entered {
            self.state.lock().focus = Some(Focus::Edge(p.clone()));
            self.push_clipboard(p);
        }
        for p in &entered {
            log::info!("edge sharing: pointer entered {}", txu_core::short_id(p));
        }
        if let Action::Release(x, y) = action {
            log::info!("edge sharing: pointer back home at {x:.0},{y:.0}");
            if let Some(e) = self.inner.lock().edge.as_ref() {
                e.release(x, y);
            }
            let mut s = self.state.lock();
            if matches!(s.focus, Some(Focus::Edge(_))) {
                s.focus = Some(Focus::Local);
            }
        }
    }

    // ------------------------------------------------------------------ clipboard (follows focus)

    fn clip_hash(data: &[u8]) -> u64 {
        let d = Sha256::digest(data);
        u64::from_be_bytes(d[..8].try_into().expect("8 bytes"))
    }

    /// Send our clipboard to `peer` if it changed since we last synced.
    fn push_clipboard(&self, peer: &str) {
        if !self.perms(peer).clipboard || !self.node.info(peer).is_some_and(|i| i.caps.clipboard) {
            return;
        }
        let node = self.node.clone();
        let peer = peer.to_string();
        let last = self.inner.lock().clip_last;
        let inner_hash = std::thread::spawn(move || -> Option<u64> {
            let mut cb = arboard::Clipboard::new().ok()?;
            if let Ok(text) = cb.get_text() {
                if text.is_empty() || text.len() > 4 * 1024 * 1024 {
                    return None;
                }
                let h = Self::clip_hash(text.as_bytes());
                if Some(h) != last {
                    node.send_ctrl(&peer, &Ctrl::ClipText { text });
                }
                return Some(h);
            }
            if let Ok(img) = cb.get_image() {
                let mut png = Vec::new();
                let buf = image::RgbaImage::from_raw(img.width as u32, img.height as u32, img.bytes.into_owned())?;
                image::DynamicImage::ImageRgba8(buf).write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png).ok()?;
                let h = Self::clip_hash(&png);
                if Some(h) != last && png.len() < 15 * 1024 * 1024 {
                    node.send(&peer, Frame { kind: kind::CLIP_IMAGE, data: png });
                }
                return Some(h);
            }
            None
        })
        .join()
        .ok()
        .flatten();
        if let Some(h) = inner_hash {
            self.inner.lock().clip_last = Some(h);
        }
    }

    fn set_clip_text(&self, peer: &str, text: String) {
        if !self.perms(peer).clipboard {
            return;
        }
        log::info!("clipboard from {}: {} chars", txu_core::short_id(peer), text.chars().count());
        self.inner.lock().clip_last = Some(Self::clip_hash(text.as_bytes()));
        std::thread::spawn(move || {
            if let Ok(mut cb) = arboard::Clipboard::new() {
                let _ = cb.set_text(text);
                // Keep the owner alive briefly so Wayland can serve the data.
                std::thread::sleep(Duration::from_millis(500));
            }
        });
    }

    fn set_clip_image(&self, peer: &str, png: &[u8]) {
        if !self.perms(peer).clipboard {
            return;
        }
        self.inner.lock().clip_last = Some(Self::clip_hash(png));
        let Ok(img) = image::load_from_memory_with_format(png, image::ImageFormat::Png) else { return };
        let rgba = img.to_rgba8();
        std::thread::spawn(move || {
            if let Ok(mut cb) = arboard::Clipboard::new() {
                let _ = cb.set_image(arboard::ImageData { width: rgba.width() as usize, height: rgba.height() as usize, bytes: rgba.into_raw().into() });
                std::thread::sleep(Duration::from_millis(500));
            }
        });
    }

    // ------------------------------------------------------------------ files

    pub fn send_files(self: &Arc<Self>, peer: &str, paths: Vec<PathBuf>) {
        for path in paths {
            let e = self.clone();
            let peer = peer.to_string();
            std::thread::spawn(move || e.send_file(&peer, &path));
        }
    }

    fn send_file(&self, peer: &str, path: &Path) {
        let id: u64 = rand::random::<u64>() >> 1;
        let name = path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_else(|| "file".into());
        let size = match std::fs::metadata(path) {
            Ok(m) if m.is_file() => m.len(),
            _ => {
                self.toast(format!("{name} is not a file (folders are not supported yet)"));
                return;
            }
        };
        self.state.lock().transfers.push(Transfer { id, peer: peer.into(), name: name.clone(), size, done: 0, incoming: false, result: None, started: Instant::now() });
        let fail = |msg: String| {
            let mut s = self.state.lock();
            if let Some(t) = s.transfers.iter_mut().find(|t| t.id == id) {
                t.result = Some(Err(msg));
            }
        };
        if !self.node.send_ctrl(peer, &Ctrl::FileOffer { id, name: name.clone(), size }) {
            return fail("Device is offline".into());
        }
        let mut f = match File::open(path) {
            Ok(f) => f,
            Err(err) => {
                self.node.send_ctrl(peer, &Ctrl::FileCancel { id, reason: "read error".into() });
                return fail(err.to_string());
            }
        };
        let mut hasher = Sha256::new();
        let mut buf = vec![0u8; FILE_CHUNK];
        let mut off = 0u64;
        loop {
            if self.state.lock().transfers.iter().any(|t| t.id == id && t.result.is_some()) {
                return; // cancelled
            }
            let n = match f.read(&mut buf) {
                Ok(0) => break,
                Ok(n) => n,
                Err(err) => {
                    self.node.send_ctrl(peer, &Ctrl::FileCancel { id, reason: "read error".into() });
                    return fail(err.to_string());
                }
            };
            hasher.update(&buf[..n]);
            if !self.node.send(peer, Frame::file(id, off, &buf[..n])) {
                return fail("Connection lost".into());
            }
            off += n as u64;
            let mut s = self.state.lock();
            if let Some(t) = s.transfers.iter_mut().find(|t| t.id == id) {
                t.done = off;
            }
            drop(s);
            self.repaint();
        }
        self.node.send_ordered(peer, Frame::ctrl(&Ctrl::FileDone { id, sha256: hex::encode(hasher.finalize()) }));
    }

    pub fn cancel_transfer(&self, id: u64) {
        let t = self.state.lock().transfers.iter().find(|t| t.id == id).cloned();
        if let Some(t) = t {
            self.node.send_ctrl(&t.peer, &Ctrl::FileCancel { id, reason: "Cancelled".into() });
            self.file_cancel(&t.peer, id, "Cancelled", false);
        }
    }

    fn file_offer(&self, peer: &str, id: u64, name: &str, size: u64) {
        if !self.perms(peer).files {
            self.node.send_ctrl(peer, &Ctrl::FileCancel { id, reason: "File sharing is turned off on this device".into() });
            return;
        }
        let safe: String = name.chars().map(|c| if c == '/' || c == '\\' || c.is_control() { '_' } else { c }).collect();
        let safe = if safe.trim_matches('.').is_empty() { "file".to_string() } else { safe };
        let _ = std::fs::create_dir_all(&self.downloads);
        let final_path = unique_path(&self.downloads, &safe);
        let path = self.downloads.join(format!(".{safe}.{id:x}.part"));
        match File::create(&path) {
            Ok(file) => {
                self.inner.lock().incoming.insert((peer.into(), id), Incoming { file, path, final_path, hasher: Sha256::new(), size, got: 0 });
                self.state.lock().transfers.push(Transfer { id, peer: peer.into(), name: safe, size, done: 0, incoming: true, result: None, started: Instant::now() });
            }
            Err(err) => {
                self.node.send_ctrl(peer, &Ctrl::FileCancel { id, reason: format!("Cannot save: {err}") });
            }
        }
    }

    fn on_file_chunk(&self, peer: &str, frame: &Frame) {
        let Some((id, off, bytes)) = frame.parse_file() else { return };
        let mut inner = self.inner.lock();
        let Some(inc) = inner.incoming.get_mut(&(peer.to_string(), id)) else { return };
        if off != inc.got || inc.got + bytes.len() as u64 > inc.size || inc.file.write_all(bytes).is_err() {
            drop(inner);
            self.node.send_ctrl(peer, &Ctrl::FileCancel { id, reason: "Transfer error".into() });
            self.file_cancel(peer, id, "Transfer error", false);
            return;
        }
        inc.hasher.update(bytes);
        inc.got += bytes.len() as u64;
        let got = inc.got;
        drop(inner);
        let mut s = self.state.lock();
        if let Some(t) = s.transfers.iter_mut().find(|t| t.id == id && t.peer == peer) {
            t.done = got;
        }
    }

    fn file_done(&self, peer: &str, id: u64, sha: &str) {
        let Some(inc) = self.inner.lock().incoming.remove(&(peer.to_string(), id)) else { return };
        let ok = inc.got == inc.size && hex::encode(inc.hasher.finalize()) == sha;
        drop(inc.file);
        let result = if ok {
            let final_path = unique_path(inc.final_path.parent().unwrap_or(Path::new(".")), &inc.final_path.file_name().unwrap_or_default().to_string_lossy());
            match std::fs::rename(&inc.path, &final_path) {
                Ok(()) => Ok(final_path.display().to_string()),
                Err(e) => Err(e.to_string()),
            }
        } else {
            let _ = std::fs::remove_file(&inc.path);
            Err("Checksum mismatch".into())
        };
        self.node.send_ctrl(peer, &Ctrl::FileResult { id, ok: result.is_ok(), message: result.clone().err().unwrap_or_default() });
        if let Ok(p) = &result {
            self.toast(format!("Received {}", Path::new(p).file_name().unwrap_or_default().to_string_lossy()));
        }
        let mut s = self.state.lock();
        if let Some(t) = s.transfers.iter_mut().find(|t| t.id == id && t.peer == peer) {
            t.result = Some(result);
        }
    }

    fn file_cancel(&self, peer: &str, id: u64, reason: &str, _remote: bool) {
        if let Some(inc) = self.inner.lock().incoming.remove(&(peer.to_string(), id)) {
            let _ = std::fs::remove_file(&inc.path);
        }
        let mut s = self.state.lock();
        if let Some(t) = s.transfers.iter_mut().find(|t| t.id == id && t.peer == peer && t.result.is_none()) {
            t.result = Some(Err(reason.to_string()));
        }
    }

    pub fn downloads_dir(&self) -> &Path {
        &self.downloads
    }

    // ------------------------------------------------------------------ audio routes

    fn routes_path(&self) -> PathBuf {
        self.data_dir.join("routes.json")
    }

    /// Remember which sound routes are switched on, per device (restored on reconnect).
    fn save_routes(&self) {
        let s = self.state.lock();
        let mut list: Vec<(String, String)> = vec![];
        for (p, src) in &s.wanted {
            list.push((p.clone(), format!("in:{}", if *src == AudioSource::Mic { "mic" } else { "system" })));
        }
        for (src, p) in &s.sending {
            list.push((p.clone(), format!("out:{}", if *src == AudioSource::Mic { "mic" } else { "system" })));
        }
        drop(s);
        // Keep the saved routes of devices that are offline right now.
        if let Ok(old) = std::fs::read(self.routes_path()).map(|b| serde_json::from_slice::<Vec<(String, String)>>(&b).unwrap_or_default()) {
            for (p, r) in old {
                if !self.node.is_connected(&p) && !list.iter().any(|(q, x)| q == &p && x == &r) {
                    list.push((p, r));
                }
            }
        }
        if let Ok(b) = serde_json::to_vec(&list) {
            let _ = std::fs::write(self.routes_path(), b);
        }
    }

    fn restore_routes(self: &Arc<Self>, peer: &str) {
        let Ok(b) = std::fs::read(self.routes_path()) else { return };
        let Ok(list) = serde_json::from_slice::<Vec<(String, String)>>(&b) else { return };
        for (p, route) in list.into_iter().filter(|(p, _)| p == peer) {
            let src = if route.ends_with("mic") { AudioSource::Mic } else { AudioSource::System };
            if route.starts_with("in:") {
                self.request_audio(&p, src, true);
            } else {
                self.send_audio(&p, src, true);
            }
        }
    }

    /// Ask `peer` to send us its system sound or microphone.
    pub fn request_audio(&self, peer: &str, source: AudioSource, on: bool) {
        {
            let mut s = self.state.lock();
            if on {
                if source == AudioSource::System && s.sending.contains(&(AudioSource::System, peer.to_string())) {
                    drop(s);
                    self.toast("Stop sending your sound to that device first (it would echo back)");
                    return;
                }
                s.wanted.insert((peer.to_string(), source));
            } else {
                s.wanted.remove(&(peer.to_string(), source));
                s.playing.remove(&(peer.to_string(), source));
            }
        }
        if !on {
            self.inner.lock().players.remove(&(peer.to_string(), source));
        } else if source == AudioSource::Mic {
            // Create the virtual microphone right away so apps (Teams, OBS, browsers)
            // list it even before the first audio arrives. Android sends 48 kHz mono.
            let key = (peer.to_string(), source);
            if !self.inner.lock().players.contains_key(&key) {
                match audio::AudioPlayer::start(true, 48_000, 1) {
                    Ok(p) => {
                        self.inner.lock().players.insert(key.clone(), p);
                        self.state.lock().playing.insert(key);
                        self.toast(format!("\"Trinix Ultra Microphone\" is ready: choose it in Teams, OBS or your browser ({} is the source)", self.name_of(peer)));
                    }
                    Err(err) => self.toast(format!("Microphone: {err:#}")),
                }
            }
        }
        self.node.send_ctrl(peer, &Ctrl::AudioRequest { source, on });
        self.save_routes();
    }

    /// Push our own sound / mic to `peer`.
    pub fn send_audio(self: &Arc<Self>, peer: &str, source: AudioSource, on: bool) {
        if on {
            if source == AudioSource::System && self.state.lock().playing.contains(&(peer.to_string(), AudioSource::System)) {
                self.toast("You're playing that device's sound here; sending yours back would echo");
                return;
            }
            self.start_sending_audio(source, peer);
        } else {
            self.stop_sending_audio(source, peer);
            self.node.send_ctrl(peer, &Ctrl::AudioState { source, on: false, error: String::new() });
        }
        self.save_routes();
    }

    fn start_sending_audio(self: &Arc<Self>, source: AudioSource, peer: &str) {
        let mut inner = self.inner.lock();
        if let Some((_, set)) = inner.captures.get(&source) {
            set.lock().insert(peer.to_string());
        } else {
            let set = Arc::new(Mutex::new(HashSet::from([peer.to_string()])));
            let set2 = set.clone();
            let node = self.node.clone();
            match audio::AudioCapture::start(source, move |pcm| {
                let f = Frame::audio(source, audio::RATE, audio::CHANNELS, pcm);
                for p in set2.lock().iter() {
                    node.send(p, f.clone());
                }
            }) {
                Ok(cap) => {
                    inner.captures.insert(source, (cap, set));
                }
                Err(err) => {
                    drop(inner);
                    self.node.send_ctrl(peer, &Ctrl::AudioState { source, on: false, error: format!("{err:#}") });
                    self.toast(format!("Audio: {err:#}"));
                    return;
                }
            }
        }
        drop(inner);
        self.state.lock().sending.insert((source, peer.to_string()));
        self.node.send_ctrl(peer, &Ctrl::AudioState { source, on: true, error: String::new() });
    }

    fn stop_sending_audio(&self, source: AudioSource, peer: &str) {
        if let Some((_, set)) = self.inner.lock().captures.get(&source) {
            set.lock().remove(peer);
        }
        self.state.lock().sending.remove(&(source, peer.to_string()));
        self.stop_unused_captures();
    }

    fn stop_unused_captures(&self) {
        self.inner.lock().captures.retain(|_, (_, set)| !set.lock().is_empty());
    }

    fn on_audio(&self, peer: &str, frame: &Frame) {
        let Some((source, rate, ch, pcm)) = frame.parse_audio() else { return };
        if !self.perms(peer).audio || rate == 0 || ch == 0 || ch > 8 {
            return;
        }
        let key = (peer.to_string(), source);
        let mut inner = self.inner.lock();
        let ok = inner.players.get(&key).is_some_and(|p| p.matches(rate, ch));
        if !ok && inner.player_failed.get(&key).is_some_and(|t| t.elapsed() < Duration::from_secs(10)) {
            return;
        }
        if !ok {
            // A remote microphone becomes this PC's microphone; sound goes to the speakers.
            let as_mic = source == AudioSource::Mic;
            match audio::AudioPlayer::start(as_mic, rate, ch) {
                Ok(p) => {
                    inner.players.insert(key.clone(), p);
                    drop(inner);
                    self.state.lock().playing.insert(key.clone());

                    inner = self.inner.lock();
                }
                Err(err) => {
                    inner.player_failed.insert(key.clone(), Instant::now());
                    drop(inner);
                    self.toast(format!("Cannot play audio: {err:#}"));
                    self.node.send_ctrl(peer, &Ctrl::AudioRequest { source, on: false });
                    return;
                }
            }
        }
        if let Some(p) = inner.players.get_mut(&key) {
            if !p.write(pcm) {
                inner.players.remove(&key);
                inner.player_failed.insert(key.clone(), Instant::now());
                log::warn!("audio player for {} stopped", txu_core::short_id(peer));
            }
        }
    }
}

impl Engine {
    /// Test hook: TXU_DEBUG="action;action;..." runs against the first online
    /// peer once it connects. Actions: file:<path> clip:<text> view stopview
    /// play-sound speaker mic role:<own|second|mirror> kvm:<x>,<y> click key:<code> wait:<ms>
    pub fn run_debug_script(self: &Arc<Self>) {
        let Ok(script) = std::env::var("TXU_DEBUG") else { return };
        let e = self.clone();
        std::thread::spawn(move || {
            let peer = loop {
                if let Some(p) = e.node.connected().into_iter().next() {
                    break p;
                }
                std::thread::sleep(Duration::from_millis(300));
            };
            std::thread::sleep(Duration::from_secs(1));
            for action in script.split(';').map(str::trim).filter(|a| !a.is_empty()) {
                log::info!("debug action: {action}");
                let (cmd, arg) = action.split_once(':').unwrap_or((action, ""));
                match cmd {
                    "file" => e.send_files(&peer, vec![PathBuf::from(arg)]),
                    "clip" => {
                        e.node.send_ctrl(&peer, &Ctrl::ClipText { text: arg.to_string() });
                    }
                    "view" => e.view(&peer, true, false, false),
                    "stopview" => e.stop_view(&peer),
                    "play-sound" => e.request_audio(&peer, AudioSource::System, true),
                    "speaker" => e.send_audio(&peer, AudioSource::System, true),
                    "mic" => e.request_audio(&peer, AudioSource::Mic, true),
                    "role" => {
                        let me = e.node.id();
                        let role = match arg { "second" => Role::SecondScreen, "mirror" => Role::Mirror, _ => Role::Own };
                        e.set_role(&peer, role, if role == Role::Own { "" } else { &me });
                    }
                    "kvm" => {
                        let (x, y) = arg.split_once(',').and_then(|(a, b)| Some((a.parse().ok()?, b.parse().ok()?))).unwrap_or((0.5, 0.5));
                        e.node.send_ctrl(&peer, &Ctrl::KvmEnter { x, y, edge: txu_core::Edge::Left });
                        e.node.send(&peer, Frame::input(&InputEvent::Abs { x, y }));
                    }
                    "click" => {
                        e.node.send(&peer, Frame::input(&InputEvent::Button { b: txu_core::MouseButton::Left, d: true }));
                        e.node.send(&peer, Frame::input(&InputEvent::Button { b: txu_core::MouseButton::Left, d: false }));
                    }
                    "key" => {
                        if let Ok(c) = arg.parse() {
                            e.node.send(&peer, Frame::input(&InputEvent::Key { c, d: true }));
                            e.node.send(&peer, Frame::input(&InputEvent::Key { c, d: false }));
                        }
                    }
                    "combo" => {
                        // combo:29+47 = Ctrl+V
                        let codes: Vec<u32> = arg.split('+').filter_map(|c| c.parse().ok()).collect();
                        for c in &codes {
                            e.node.send(&peer, Frame::input(&InputEvent::Key { c: *c, d: true }));
                        }
                        for c in codes.iter().rev() {
                            e.node.send(&peer, Frame::input(&InputEvent::Key { c: *c, d: false }));
                        }
                    }
                    "push-edge" => {
                        // Move the real pointer against the right edge through the desktop's
                        // remote-desktop permission, to exercise edge sharing end to end.
                        match e.desktop.session() {
                            Ok(sess) => {
                                for _ in 0..60 {
                                    sess.input(InputEvent::Rel { dx: 40.0, dy: 0.0 });
                                    std::thread::sleep(Duration::from_millis(16));
                                }
                                std::thread::sleep(Duration::from_millis(800));
                                log::info!("push-edge: kvm target now {:?}", e.inner.lock().kvm.target());
                            }
                            Err(err) => log::warn!("push-edge: {err:#}"),
                        }
                    }
                    "leave" => {
                        e.node.send_ctrl(&peer, &Ctrl::KvmLeave);
                    }
                    "wait" => std::thread::sleep(Duration::from_millis(arg.parse().unwrap_or(1000))),
                    _ => log::warn!("unknown debug action {cmd}"),
                }
            }
            log::info!("debug script done");
        });
    }
}

fn unique_path(dir: &Path, name: &str) -> PathBuf {
    let p = dir.join(name);
    if !p.exists() {
        return p;
    }
    let (stem, ext) = match name.rsplit_once('.') {
        Some((s, e)) if !s.is_empty() => (s.to_string(), format!(".{e}")),
        _ => (name.to_string(), String::new()),
    };
    (1..10_000).map(|i| dir.join(format!("{stem} ({i}){ext}"))).find(|p| !p.exists()).unwrap_or(p)
}
