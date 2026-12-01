//! The peer node: listener, dialer, pairing, discovery, keepalive and desk sync.
//!
//! Applications talk to it through [`Node`] (a cheap clonable handle with
//! synchronous methods) and receive [`Event`]s on a std channel. A private
//! tokio runtime runs all networking.

use std::{
    collections::{BTreeMap, HashMap, HashSet},
    net::{Ipv4Addr, SocketAddr},
    path::PathBuf,
    sync::{
        atomic::{AtomicU64, Ordering},
        mpsc, Arc, Mutex,
    },
    time::{Duration, Instant},
};

use anyhow::{anyhow, bail, Context, Result};
use base64::Engine;
use hmac::{Hmac, Mac};
use rand::Rng;
use serde::{Deserialize, Serialize};
use sha2::Sha256;
use spake2::{Ed25519Group, Identity as SpakeId, Password, Spake2};
use tokio::{
    io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt},
    net::{TcpListener, TcpStream, UdpSocket},
};
use tokio_rustls::{TlsAcceptor, TlsConnector};

use crate::{
    desk::Desk,
    identity::{Identity, Permissions, TrustStore, TrustedPeer},
    outbox::{Outbox, Push},
    proto::{kind, Caps, Ctrl, DeviceKind, Frame, Handshake, DEFAULT_PORT, DISCOVERY_PORT, MAX_FRAME, PROTOCOL_VERSION},
    tls,
};

pub struct NodeConfig {
    pub data_dir: PathBuf,
    pub name: String,
    pub kind: DeviceKind,
    pub port: u16,
    pub discovery_port: u16,
    /// Local screen description sent to peers.
    pub info: LocalInfo,
}

#[derive(Clone, Debug, Default)]
pub struct LocalInfo {
    pub w: u32,
    pub h: u32,
    pub density: f32,
    pub caps: Caps,
}

impl NodeConfig {
    pub fn new(data_dir: PathBuf, name: String, kind: DeviceKind) -> Self {
        Self { data_dir, name, kind, port: DEFAULT_PORT, discovery_port: DISCOVERY_PORT, info: LocalInfo { w: 1920, h: 1080, density: 1.0, caps: Caps::default() } }
    }
}

/// Description of a remote device (from its Info message).
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct RemoteInfo {
    pub w: u32,
    pub h: u32,
    pub density: f32,
    pub caps: Caps,
    pub version: String,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct PeerStatus {
    pub id: String,
    pub name: String,
    pub kind: DeviceKind,
    pub online: bool,
    pub addr: String,
    pub perms: Permissions,
    pub info: Option<RemoteInfo>,
    /// Connection switched off by the user on this device.
    #[serde(default)]
    pub paused: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct NearbyDevice {
    pub id: String,
    pub name: String,
    pub kind: DeviceKind,
    pub addr: String,
}

#[derive(Debug)]
pub enum Event {
    /// Trusted devices changed (status, info, permissions).
    Peers(Vec<PeerStatus>),
    /// Unpaired devices seen on the network.
    Nearby(Vec<NearbyDevice>),
    Connected(String),
    Disconnected(String),
    /// Application frame from a connected peer.
    Frame(String, Frame),
    /// The desk changed (locally or from a peer).
    Desk(Desk),
    /// Pairing finished. `peer` is set on success.
    PairResult { ok: bool, message: String, peer: Option<String> },
    /// Video to this peer was dropped; produce a keyframe.
    NeedKeyframe(String),
}

struct Conn {
    outbox: Arc<Outbox>,
    dialer: String,
    gen: u64,
}

#[derive(Default)]
struct Pairing {
    code: Option<String>,
    until: Option<Instant>,
    attempts: u32,
}

struct Seen {
    dev: NearbyDevice,
    at: Instant,
}

struct State {
    trust: TrustStore,
    conns: HashMap<String, Conn>,
    infos: HashMap<String, RemoteInfo>,
    nearby: HashMap<String, Seen>,
    dialing: HashSet<String>,
    pairing: Pairing,
    desk: Desk,
    local: LocalInfo,
    name: String,
}

struct Inner {
    id: Identity,
    kind: DeviceKind,
    port: u16,
    discovery_port: u16,
    data_dir: PathBuf,
    state: Mutex<State>,
    events: mpsc::Sender<Event>,
    gen: AtomicU64,
    server: Arc<rustls::ServerConfig>,
    client: Arc<rustls::ClientConfig>,
    rt: tokio::runtime::Handle,
    udp: Mutex<Option<Arc<UdpSocket>>>,
}

/// Handle to a running node.
#[derive(Clone)]
pub struct Node(Arc<Inner>);

const KEEPALIVE: Duration = Duration::from_secs(2);
const READ_TIMEOUT: Duration = Duration::from_secs(10);
const PAIR_WINDOW: Duration = Duration::from_secs(180);

impl Node {
    pub fn start(cfg: NodeConfig) -> Result<(Node, mpsc::Receiver<Event>)> {
        let identity = Identity::load_or_create(&cfg.data_dir)?;
        let trust = TrustStore::load(&cfg.data_dir);
        let mut desk: Desk = std::fs::read(cfg.data_dir.join("desk.json")).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
        let migrated = desk.v < 2;
        if desk.v < 2 {
            // One-time: older builds switched Side by side on for every screen.
            for c in &mut desk.cards {
                c.edge = false;
            }
            desk.v = 2;
            desk.rev += 1;
        }
        let (tx, rx) = mpsc::channel();
        let rt = tokio::runtime::Builder::new_multi_thread().worker_threads(3).thread_name("txu-net").enable_all().build()?;
        let handle = rt.handle().clone();
        std::thread::Builder::new().name("txu-runtime".into()).spawn(move || rt.block_on(std::future::pending::<()>()))?;
        let inner = Arc::new(Inner {
            server: tls::server_config(&identity)?,
            client: tls::client_config(&identity)?,
            id: identity,
            kind: cfg.kind,
            port: cfg.port,
            discovery_port: cfg.discovery_port,
            data_dir: cfg.data_dir,
            state: Mutex::new(State {
                trust,
                conns: HashMap::new(),
                infos: HashMap::new(),
                nearby: HashMap::new(),
                dialing: HashSet::new(),
                pairing: Pairing::default(),
                desk,
                local: cfg.info,
                name: cfg.name,
            }),
            events: tx,
            gen: AtomicU64::new(1),
            rt: handle.clone(),
            udp: Mutex::new(None),
        });
        let node = Node(inner);
        if migrated {
            node.persist_desk(&node.desk());
        }
        {
            let (w, h) = node.local_card_size();
            let me = node.id();
            node.update_desk(|d| d.ensure(&me, w, h));
        }
        let listener = handle.block_on(TcpListener::bind((Ipv4Addr::UNSPECIFIED, node.0.port))).with_context(|| format!("listen on TCP port {}", node.0.port))?;
        let n = node.clone();
        handle.spawn(async move { n.accept_loop(listener).await });
        let n = node.clone();
        handle.spawn(async move {
            if let Err(e) = n.discovery_loop().await {
                log::warn!("discovery disabled: {e:#}");
            }
        });
        let n = node.clone();
        handle.spawn(async move { n.dial_loop().await });
        node.emit_peers();
        Ok((node, rx))
    }

    pub fn id(&self) -> String {
        self.0.id.id.clone()
    }
    pub fn name(&self) -> String {
        self.0.state.lock().unwrap().name.clone()
    }
    pub fn kind(&self) -> DeviceKind {
        self.0.kind
    }
    pub fn port(&self) -> u16 {
        self.0.port
    }
    pub fn runtime(&self) -> tokio::runtime::Handle {
        self.0.rt.clone()
    }

    // ---------- sending ----------

    /// Queue a frame for a connected peer. File frames block for backpressure.
    pub fn send(&self, peer: &str, frame: Frame) -> bool {
        let outbox = self.0.state.lock().unwrap().conns.get(peer).map(|c| c.outbox.clone());
        match outbox.map(|o| o.push(frame)) {
            Some(Push::Queued) => true,
            Some(Push::NeedKeyframe) => {
                let _ = self.0.events.send(Event::NeedKeyframe(peer.to_string()));
                true
            }
            _ => false,
        }
    }
    /// Send after every file chunk already queued for `peer` (keeps FileDone
    /// behind the data it describes).
    pub fn send_ordered(&self, peer: &str, frame: Frame) -> bool {
        let outbox = self.0.state.lock().unwrap().conns.get(peer).map(|c| c.outbox.clone());
        matches!(outbox.map(|o| o.push_with(frame, crate::proto::Priority::Bulk)), Some(Push::Queued))
    }

    pub fn send_ctrl(&self, peer: &str, msg: &Ctrl) -> bool {
        self.send(peer, Frame::ctrl(msg))
    }
    pub fn broadcast(&self, frame: Frame) {
        for p in self.connected() {
            self.send(&p, frame.clone());
        }
    }
    pub fn connected(&self) -> Vec<String> {
        self.0.state.lock().unwrap().conns.keys().cloned().collect()
    }
    pub fn is_connected(&self, peer: &str) -> bool {
        self.0.state.lock().unwrap().conns.contains_key(peer)
    }

    // ---------- device state ----------

    pub fn set_name(&self, name: String) {
        self.0.state.lock().unwrap().name = name;
        self.broadcast_info();
    }
    pub fn set_local_info(&self, info: LocalInfo) {
        self.0.state.lock().unwrap().local = info;
        self.broadcast_info();
    }
    fn info_msg(&self) -> Ctrl {
        let s = self.0.state.lock().unwrap();
        Ctrl::Info {
            name: s.name.clone(),
            kind: self.0.kind,
            w: s.local.w,
            h: s.local.h,
            caps: s.local.caps.clone(),
            density: s.local.density,
            version: env!("CARGO_PKG_VERSION").to_string(),
        }
    }
    fn broadcast_info(&self) {
        self.broadcast(Frame::ctrl(&self.info_msg()));
    }
    fn local_card_size(&self) -> (f32, f32) {
        let s = self.0.state.lock().unwrap();
        let d = if s.local.density > 0.0 { s.local.density } else { 1.0 };
        (s.local.w.max(100) as f32 / d, s.local.h.max(100) as f32 / d)
    }

    pub fn peers(&self) -> Vec<PeerStatus> {
        let s = self.0.state.lock().unwrap();
        s.trust
            .peers
            .values()
            .map(|p| PeerStatus {
                id: p.id.clone(),
                name: p.name.clone(),
                kind: p.kind,
                online: s.conns.contains_key(&p.id),
                addr: p.addr.clone(),
                perms: p.perms.clone(),
                info: s.infos.get(&p.id).cloned(),
                paused: p.paused,
            })
            .collect()
    }
    pub fn peer(&self, id: &str) -> Option<PeerStatus> {
        self.peers().into_iter().find(|p| p.id == id)
    }
    pub fn info(&self, id: &str) -> Option<RemoteInfo> {
        self.0.state.lock().unwrap().infos.get(id).cloned()
    }
    pub fn permissions(&self, id: &str) -> Option<Permissions> {
        self.0.state.lock().unwrap().trust.peers.get(id).map(|p| p.perms.clone())
    }
    pub fn set_permissions(&self, id: &str, perms: Permissions) {
        {
            let mut s = self.0.state.lock().unwrap();
            if let Some(p) = s.trust.peers.get_mut(id) {
                p.perms = perms;
            }
            s.trust.save();
        }
        self.emit_peers();
    }
    /// Temporarily switch the connection with a paired device off (or back on).
    pub fn set_paused(&self, id: &str, paused: bool) {
        let conn = {
            let mut s = self.0.state.lock().unwrap();
            if let Some(p) = s.trust.peers.get_mut(id) {
                p.paused = paused;
            }
            s.trust.save();
            if paused { s.conns.remove(id) } else { None }
        };
        if let Some(c) = conn {
            c.outbox.close();
            let _ = self.0.events.send(Event::Disconnected(id.to_string()));
        }
        self.emit_peers();
    }

    pub fn forget(&self, id: &str) {
        let conn = {
            let mut s = self.0.state.lock().unwrap();
            s.trust.peers.remove(id);
            s.trust.save();
            s.infos.remove(id);
            s.conns.remove(id)
        };
        if let Some(c) = conn {
            c.outbox.close();
        }
        let me = self.id();
        self.update_desk(|d| {
            let before = d.cards.len();
            d.cards.retain(|c| c.id != id || c.id == me);
            d.cards.len() != before
        });
        self.emit_peers();
    }

    pub fn nearby(&self) -> Vec<NearbyDevice> {
        let s = self.0.state.lock().unwrap();
        let mut v: Vec<_> = s.nearby.values().filter(|n| !s.trust.peers.contains_key(&n.dev.id) && n.at.elapsed() < Duration::from_secs(12)).map(|n| n.dev.clone()).collect();
        v.sort_by(|a, b| a.name.cmp(&b.name));
        v
    }

    // ---------- desk ----------

    pub fn desk(&self) -> Desk {
        self.0.state.lock().unwrap().desk.clone()
    }
    /// Apply a local change. `f` returns true if it changed anything.
    pub fn update_desk(&self, f: impl FnOnce(&mut Desk) -> bool) {
        let desk = {
            let mut s = self.0.state.lock().unwrap();
            let changed = f(&mut s.desk);
            let separated = s.desk.resolve_overlaps();
            if !changed && !separated {
                return;
            }
            let me = self.0.id.id.clone();
            s.desk.bump(&me);
            s.desk.clone()
        };
        self.persist_desk(&desk);
        let _ = self.0.events.send(Event::Desk(desk.clone()));
        self.broadcast(Frame::ctrl(&Ctrl::Desk { desk }));
    }
    fn persist_desk(&self, desk: &Desk) {
        if let Ok(b) = serde_json::to_vec_pretty(desk) {
            let _ = std::fs::write(self.0.data_dir.join("desk.json"), b);
        }
    }
    fn receive_desk(&self, from: &str, mut desk: Desk) {
        let adopted = {
            let mut s = self.0.state.lock().unwrap();
            if !s.desk.is_older_than(&desk) {
                false
            } else {
                // Never drop ourselves or devices we still trust from the layout.
                let me = self.0.id.id.clone();
                desk.cards.retain(|c| c.id == me || s.trust.peers.contains_key(&c.id) || c.id == from);
                if desk.v < 2 {
                    // A peer still on an old layout: keep Side by side opt-in.
                    for c in &mut desk.cards {
                        c.edge = false;
                    }
                    desk.v = 2;
                }
                s.desk = desk.clone();
                true
            }
        };
        if adopted {
            self.persist_desk(&desk);
            let _ = self.0.events.send(Event::Desk(desk.clone()));
            // Flood to other peers so the mesh converges.
            for p in self.connected().into_iter().filter(|p| p != from) {
                self.send_ctrl(&p, &Ctrl::Desk { desk: desk.clone() });
            }
            let (w, h) = self.local_card_size();
            let me = self.id();
            self.update_desk(|d| d.ensure(&me, w, h));
        }
    }

    // ---------- pairing ----------

    /// Open a pairing window and return the 6-digit code to show.
    pub fn open_pairing(&self) -> String {
        let code = format!("{:06}", rand::thread_rng().gen_range(0..1_000_000));
        let mut s = self.0.state.lock().unwrap();
        s.pairing = Pairing { code: Some(code.clone()), until: Some(Instant::now() + PAIR_WINDOW), attempts: 0 };
        code
    }
    pub fn close_pairing(&self) {
        self.0.state.lock().unwrap().pairing = Pairing::default();
    }
    pub fn pairing_code(&self) -> Option<String> {
        let s = self.0.state.lock().unwrap();
        match (&s.pairing.code, s.pairing.until) {
            (Some(c), Some(u)) if Instant::now() < u => Some(c.clone()),
            _ => None,
        }
    }
    /// `txu://pair?a=<ip:port>&c=<code>&id=<short id>` for QR codes.
    pub fn pairing_uri(&self, code: &str) -> String {
        let ip = local_ipv4().map(|i| i.to_string()).unwrap_or_else(|| "0.0.0.0".into());
        format!("txu://pair?a={}:{}&c={}&n={}", ip, self.0.port, code, urlish(&self.name()))
    }

    /// Pair with the device at `addr` ("ip" or "ip:port") using its code.
    pub fn pair(&self, addr: &str, code: &str) {
        let n = self.clone();
        let addr = if addr.contains(':') { addr.to_string() } else { format!("{addr}:{DEFAULT_PORT}") };
        let code = code.trim().to_string();
        self.0.rt.spawn(async move {
            let result = tokio::time::timeout(Duration::from_secs(20), n.dial(&addr, None, Some(&code))).await.unwrap_or_else(|_| Err(anyhow!("timed out")));
            let ev = match result {
                Ok(id) => Event::PairResult { ok: true, message: "Paired".into(), peer: Some(id) },
                Err(e) => Event::PairResult { ok: false, message: format!("{e:#}"), peer: None },
            };
            let _ = n.0.events.send(ev);
        });
    }

    // ---------- internals ----------

    fn emit_peers(&self) {
        let _ = self.0.events.send(Event::Peers(self.peers()));
    }

    async fn accept_loop(self, listener: TcpListener) {
        let acceptor = TlsAcceptor::from(self.0.server.clone());
        loop {
            let Ok((tcp, addr)) = listener.accept().await else {
                tokio::time::sleep(Duration::from_millis(200)).await;
                continue;
            };
            let n = self.clone();
            let acceptor = acceptor.clone();
            tokio::spawn(async move {
                if let Err(e) = n.accept(tcp, addr, acceptor).await {
                    log::info!("incoming {addr}: {e:#}");
                }
            });
        }
    }

    async fn accept(self, tcp: TcpStream, addr: SocketAddr, acceptor: TlsAcceptor) -> Result<()> {
        tcp.set_nodelay(true)?;
        let mut tls = tokio::time::timeout(Duration::from_secs(8), acceptor.accept(tcp)).await??;
        let fp = tls::peer_fingerprint(tls.get_ref().1.peer_certificates())?;
        let hello = read_hs(&mut tls).await?;
        let Handshake::Hello { v, id, name, kind, mode } = hello else { bail!("expected hello") };
        let reject = |reason: &str| Handshake::Reject { reason: reason.to_string() };
        if v != PROTOCOL_VERSION {
            write_hs(&mut tls, &reject("Different Trinix Ultra version; update both devices")).await?;
            bail!("version {v}");
        }
        if id != fp || id == self.0.id.id {
            write_hs(&mut tls, &reject("Identity mismatch")).await?;
            bail!("identity mismatch");
        }
        let name = clean_name(&name);
        match mode.as_str() {
            "resume" => {
                if self.0.state.lock().unwrap().trust.peers.get(&id).is_some_and(|p| p.paused) {
                    write_hs(&mut tls, &reject("The connection is switched off on the other device")).await?;
                    bail!("paused {}", &id[..8]);
                }
                if !self.0.state.lock().unwrap().trust.peers.contains_key(&id) {
                    write_hs(&mut tls, &reject("This device is not paired. Pair again.")).await?;
                    bail!("unknown device {}", &id[..8]);
                }
            }
            "pair" => {
                let code = {
                    let mut s = self.0.state.lock().unwrap();
                    let open = matches!(s.pairing.until, Some(u) if Instant::now() < u);
                    s.pairing.attempts += 1;
                    if !open || s.pairing.attempts > 5 {
                        None
                    } else {
                        s.pairing.code.clone()
                    }
                };
                let Some(code) = code else {
                    write_hs(&mut tls, &reject("The other device is not showing a pairing code (or it expired)")).await?;
                    bail!("pairing not open");
                };
                let mine = self.0.id.id.clone();
                let key = match read_hs(&mut tls).await? {
                    Handshake::Spake { msg } => {
                        let (s, out) = Spake2::<Ed25519Group>::start_b(&Password::new(code.as_bytes()), &SpakeId::new(b"txu-client"), &SpakeId::new(b"txu-server"));
                        write_hs(&mut tls, &Handshake::Spake { msg: b64(&out) }).await?;
                        s.finish(&unb64(&msg)?).map_err(|_| anyhow!("pairing exchange failed"))?
                    }
                    _ => bail!("expected spake"),
                };
                let Handshake::Confirm { mac } = read_hs(&mut tls).await? else { bail!("expected confirm") };
                if !verify_mac(&key, b"client", &id, &mine, &mac) {
                    write_hs(&mut tls, &reject("Wrong pairing code")).await?;
                    bail!("wrong code");
                }
                write_hs(&mut tls, &Handshake::Confirm { mac: make_mac(&key, b"server", &id, &mine) }).await?;
                self.close_pairing();
                self.trust(&id, &name, kind, &format!("{}:{}", addr.ip(), DEFAULT_PORT));
            }
            _ => bail!("bad mode"),
        }
        let (my_name, my_kind) = (self.name(), self.0.kind);
        write_hs(&mut tls, &Handshake::Welcome { id: self.0.id.id.clone(), name: my_name, kind: my_kind }).await?;
        {
            let mut s = self.0.state.lock().unwrap();
            if let Some(p) = s.trust.peers.get_mut(&id) {
                p.name = name;
                p.kind = kind;
            }
        }
        self.run_session(id.clone(), id, tls).await;
        Ok(())
    }

    /// Dial `addr`. With `code`, pair; otherwise resume with trusted `expect`.
    async fn dial(&self, addr: &str, expect: Option<&str>, code: Option<&str>) -> Result<String> {
        let tcp = tokio::time::timeout(Duration::from_secs(4), TcpStream::connect(addr)).await.map_err(|_| anyhow!("device did not answer"))??;
        tcp.set_nodelay(true)?;
        let connector = TlsConnector::from(self.0.client.clone());
        let name = rustls::pki_types::ServerName::try_from("trinix-ultra.local")?;
        let mut tls = tokio::time::timeout(Duration::from_secs(8), connector.connect(name, tcp)).await??;
        let fp = tls::peer_fingerprint(tls.get_ref().1.peer_certificates())?;
        if let Some(expect) = expect {
            if fp != expect {
                bail!("a different device answered at {addr}");
            }
        }
        if fp == self.0.id.id {
            bail!("that address is this device");
        }
        let mine = self.0.id.id.clone();
        write_hs(&mut tls, &Handshake::Hello { v: PROTOCOL_VERSION, id: mine.clone(), name: self.name(), kind: self.0.kind, mode: if code.is_some() { "pair" } else { "resume" }.into() }).await?;
        if let Some(code) = code {
            let (s, out) = Spake2::<Ed25519Group>::start_a(&Password::new(code.as_bytes()), &SpakeId::new(b"txu-client"), &SpakeId::new(b"txu-server"));
            write_hs(&mut tls, &Handshake::Spake { msg: b64(&out) }).await?;
            let key = match read_hs(&mut tls).await? {
                Handshake::Spake { msg } => s.finish(&unb64(&msg)?).map_err(|_| anyhow!("pairing exchange failed"))?,
                Handshake::Reject { reason } => bail!("{reason}"),
                _ => bail!("unexpected reply"),
            };
            write_hs(&mut tls, &Handshake::Confirm { mac: make_mac(&key, b"client", &mine, &fp) }).await?;
            match read_hs(&mut tls).await? {
                Handshake::Confirm { mac } if verify_mac(&key, b"server", &mine, &fp, &mac) => {}
                Handshake::Reject { reason } => bail!("{reason}"),
                _ => bail!("Wrong pairing code"),
            }
        }
        let (id, name, kind) = match read_hs(&mut tls).await? {
            Handshake::Welcome { id, name, kind } => (id, clean_name(&name), kind),
            Handshake::Reject { reason } => bail!("{reason}"),
            _ => bail!("unexpected reply"),
        };
        if id != fp {
            bail!("identity mismatch");
        }
        self.trust(&id, &name, kind, addr);
        let n = self.clone();
        let peer = id.clone();
        tokio::spawn(async move { n.run_session(peer, mine, tls).await });
        Ok(id)
    }

    fn trust(&self, id: &str, name: &str, kind: DeviceKind, addr: &str) {
        let mut s = self.0.state.lock().unwrap();
        let entry = s.trust.peers.entry(id.to_string()).or_insert_with(|| TrustedPeer { id: id.to_string(), name: name.to_string(), kind, addr: addr.to_string(), perms: Permissions::default(), paused: false, v: 1 });
        entry.name = name.to_string();
        entry.kind = kind;
        if !addr.is_empty() {
            entry.addr = addr.to_string();
        }
        s.trust.save();
    }

    async fn run_session<S>(self, peer: String, dialer: String, stream: S)
    where
        S: AsyncRead + AsyncWrite + Unpin + Send + 'static,
    {
        let gen = self.0.gen.fetch_add(1, Ordering::Relaxed);
        let outbox = Arc::new(Outbox::default());
        // Register; resolve duplicates (keep the connection dialed by the smaller id).
        {
            let mut s = self.0.state.lock().unwrap();
            if let Some(old) = s.conns.get(&peer) {
                let smaller = if self.0.id.id < peer { self.0.id.id.clone() } else { peer.clone() };
                let keep_old = old.dialer != dialer && old.dialer == smaller && !old.outbox.is_closed();
                if keep_old {
                    return;
                }
                old.outbox.close();
            }
            s.conns.insert(peer.clone(), Conn { outbox: outbox.clone(), dialer, gen });
        }
        log::info!("connected to {}", &peer[..8]);
        let _ = self.0.events.send(Event::Connected(peer.clone()));
        self.emit_peers();
        outbox.push(Frame::ctrl(&self.info_msg()));
        outbox.push(Frame::ctrl(&Ctrl::Desk { desk: self.desk() }));

        let (mut rd, mut wr) = tokio::io::split(stream);
        let w_out = outbox.clone();
        let writer = tokio::spawn(async move {
            let mut ka = tokio::time::interval(KEEPALIVE);
            loop {
                tokio::select! {
                    f = w_out.pop() => match f {
                        Some(f) => if write_frame(&mut wr, &f).await.is_err() { break },
                        None => break,
                    },
                    _ = ka.tick() => if write_frame(&mut wr, &Frame { kind: kind::KEEPALIVE, data: vec![] }).await.is_err() { break },
                }
            }
            w_out.close();
            let _ = wr.shutdown().await;
        });
        loop {
            let frame = tokio::select! {
                r = tokio::time::timeout(READ_TIMEOUT, read_frame(&mut rd)) => match r { Ok(Ok(f)) => f, _ => break },
                _ = closed(&outbox) => break,
            };
            match frame.kind {
                kind::KEEPALIVE => {}
                kind::CTRL => match frame.parse_ctrl() {
                    Some(Ctrl::Info { name, kind, w, h, caps, density, version }) => {
                        {
                            let mut s = self.0.state.lock().unwrap();
                            s.infos.insert(peer.clone(), RemoteInfo { w, h, density, caps, version });
                            if let Some(p) = s.trust.peers.get_mut(&peer) {
                                if p.name != name || p.kind != kind {
                                    p.name = clean_name(&name);
                                    p.kind = kind;
                                    s.trust.save();
                                }
                            }
                        }
                        let d = if density > 0.0 { density } else { 1.0 };
                        let pid = peer.clone();
                        self.update_desk(|desk| desk.ensure(&pid, w.max(100) as f32 / d, h.max(100) as f32 / d));
                        self.emit_peers();
                    }
                    Some(Ctrl::Desk { desk }) => self.receive_desk(&peer, desk),
                    _ => {
                        let _ = self.0.events.send(Event::Frame(peer.clone(), frame));
                    }
                },
                _ => {
                    let _ = self.0.events.send(Event::Frame(peer.clone(), frame));
                }
            }
        }
        outbox.close();
        writer.abort();
        let current = {
            let mut s = self.0.state.lock().unwrap();
            if s.conns.get(&peer).is_some_and(|c| c.gen == gen) {
                s.conns.remove(&peer);
                true
            } else {
                false
            }
        };
        if current {
            log::info!("disconnected from {}", &peer[..8]);
            let _ = self.0.events.send(Event::Disconnected(peer.clone()));
            self.emit_peers();
        }
    }

    async fn dial_loop(self) {
        let mut tick = tokio::time::interval(Duration::from_secs(3));
        loop {
            tick.tick().await;
            let targets: Vec<(String, String)> = {
                let s = self.0.state.lock().unwrap();
                s.trust
                    .peers
                    .values()
                    .filter(|p| !p.paused && !s.conns.contains_key(&p.id) && !s.dialing.contains(&p.id))
                    .filter_map(|p| {
                        let seen = s.nearby.get(&p.id).filter(|n| n.at.elapsed() < Duration::from_secs(15)).map(|n| n.dev.addr.clone());
                        seen.or_else(|| (!p.addr.is_empty()).then(|| p.addr.clone())).map(|a| (p.id.clone(), a))
                    })
                    .collect()
            };
            for (id, addr) in targets {
                self.0.state.lock().unwrap().dialing.insert(id.clone());
                let n = self.clone();
                tokio::spawn(async move {
                    if let Err(e) = n.dial(&addr, Some(&id), None).await {
                        log::debug!("dial {}: {e:#}", &id[..8]);
                    }
                    n.0.state.lock().unwrap().dialing.remove(&id);
                });
            }
        }
    }

    async fn discovery_loop(self) -> Result<()> {
        let sock = socket2::Socket::new(socket2::Domain::IPV4, socket2::Type::DGRAM, Some(socket2::Protocol::UDP))?;
        sock.set_reuse_address(true)?;
        #[cfg(all(unix, not(target_os = "solaris")))]
        sock.set_reuse_port(true)?;
        sock.set_broadcast(true)?;
        sock.set_nonblocking(true)?;
        sock.bind(&SocketAddr::from((Ipv4Addr::UNSPECIFIED, self.0.discovery_port)).into())?;
        let udp = Arc::new(UdpSocket::from_std(sock.into())?);
        *self.0.udp.lock().unwrap() = Some(udp.clone());
        let n = self.clone();
        let u = udp.clone();
        tokio::spawn(async move {
            let mut tick = tokio::time::interval(Duration::from_secs(3));
            loop {
                tick.tick().await;
                n.announce(&u, "announce").await;
            }
        });
        let mut buf = vec![0u8; 2048];
        let mut last_emit = Instant::now();
        loop {
            let (len, from) = udp.recv_from(&mut buf).await?;
            let Ok(msg) = serde_json::from_slice::<Beacon>(&buf[..len]) else { continue };
            if msg.p != "txu" || msg.id == self.0.id.id || msg.v != PROTOCOL_VERSION {
                continue;
            }
            if msg.op == "probe" {
                self.announce(&udp, "announce").await;
            }
            let addr = format!("{}:{}", from.ip(), msg.port);
            let dev = NearbyDevice { id: msg.id.clone(), name: clean_name(&msg.name), kind: msg.kind, addr: addr.clone() };
            let changed = {
                let mut s = self.0.state.lock().unwrap();
                let new = s.nearby.get(&msg.id).is_none_or(|n| n.dev != dev || n.at.elapsed() > Duration::from_secs(10));
                s.nearby.insert(msg.id.clone(), Seen { dev, at: Instant::now() });
                if let Some(p) = s.trust.peers.get_mut(&msg.id) {
                    if p.addr != addr {
                        p.addr = addr;
                        s.trust.save();
                    }
                }
                new
            };
            if changed || last_emit.elapsed() > Duration::from_secs(5) {
                last_emit = Instant::now();
                let _ = self.0.events.send(Event::Nearby(self.nearby()));
            }
        }
    }

    async fn announce(&self, udp: &UdpSocket, op: &str) {
        let b = Beacon { p: "txu".into(), v: PROTOCOL_VERSION, op: op.into(), id: self.0.id.id.clone(), name: self.name(), kind: self.0.kind, port: self.0.port };
        let Ok(bytes) = serde_json::to_vec(&b) else { return };
        for target in broadcast_targets() {
            let _ = udp.send_to(&bytes, SocketAddr::from((target, self.0.discovery_port))).await;
        }
    }

    /// Ask everyone nearby to announce now.
    pub fn scan(&self) {
        let n = self.clone();
        self.0.rt.spawn(async move {
            let udp = n.0.udp.lock().unwrap().clone();
            if let Some(u) = udp {
                n.announce(&u, "probe").await;
            }
            tokio::time::sleep(Duration::from_millis(800)).await;
            let _ = n.0.events.send(Event::Nearby(n.nearby()));
        });
    }
}

async fn closed(o: &Outbox) {
    while !o.is_closed() {
        tokio::time::sleep(Duration::from_millis(250)).await;
    }
}

#[derive(Serialize, Deserialize)]
struct Beacon {
    p: String,
    v: u32,
    op: String,
    id: String,
    name: String,
    kind: DeviceKind,
    port: u16,
}

fn broadcast_targets() -> Vec<Ipv4Addr> {
    let mut v = vec![Ipv4Addr::BROADCAST];
    if let Ok(ifs) = if_addrs::get_if_addrs() {
        for i in ifs {
            if let if_addrs::IfAddr::V4(a) = i.addr {
                if !a.ip.is_loopback() {
                    if let Some(b) = a.broadcast {
                        if !v.contains(&b) {
                            v.push(b);
                        }
                    }
                }
            }
        }
    }
    v.push(Ipv4Addr::LOCALHOST);
    v
}

/// Best guess at this device's LAN address (for QR codes).
pub fn local_ipv4() -> Option<Ipv4Addr> {
    let ifs = if_addrs::get_if_addrs().ok()?;
    let mut candidates: Vec<Ipv4Addr> = ifs
        .into_iter()
        .filter_map(|i| match i.addr {
            if_addrs::IfAddr::V4(a) if !a.ip.is_loopback() && !i.name.starts_with("docker") && !i.name.starts_with("br-") && !i.name.starts_with("virbr") => Some(a.ip),
            _ => None,
        })
        .collect();
    candidates.sort_by_key(|ip| !ip.is_private());
    candidates.first().copied()
}

fn clean_name(name: &str) -> String {
    let n: String = name.chars().filter(|c| !c.is_control()).take(48).collect();
    if n.trim().is_empty() {
        "Device".into()
    } else {
        n.trim().to_string()
    }
}

fn urlish(s: &str) -> String {
    s.chars().map(|c| if c.is_ascii_alphanumeric() || c == '-' { c } else { '_' }).collect()
}

fn b64(b: &[u8]) -> String {
    base64::engine::general_purpose::STANDARD.encode(b)
}
fn unb64(s: &str) -> Result<Vec<u8>> {
    Ok(base64::engine::general_purpose::STANDARD.decode(s)?)
}
fn make_mac(key: &[u8], role: &[u8], client: &str, server: &str) -> String {
    let mut m = <Hmac<Sha256> as Mac>::new_from_slice(key).expect("hmac key");
    m.update(b"trinix-ultra-pair-v1|");
    m.update(role);
    m.update(b"|");
    m.update(client.as_bytes());
    m.update(b"|");
    m.update(server.as_bytes());
    hex::encode(m.finalize().into_bytes())
}
fn verify_mac(key: &[u8], role: &[u8], client: &str, server: &str, mac: &str) -> bool {
    let Ok(bytes) = hex::decode(mac) else { return false };
    let mut m = <Hmac<Sha256> as Mac>::new_from_slice(key).expect("hmac key");
    m.update(b"trinix-ultra-pair-v1|");
    m.update(role);
    m.update(b"|");
    m.update(client.as_bytes());
    m.update(b"|");
    m.update(server.as_bytes());
    m.verify_slice(&bytes).is_ok()
}

async fn read_hs<R: AsyncRead + Unpin>(r: &mut R) -> Result<Handshake> {
    let f = tokio::time::timeout(Duration::from_secs(15), read_frame(r)).await.map_err(|_| anyhow!("handshake timed out"))??;
    if f.kind != kind::CTRL || f.data.len() > 64 * 1024 {
        bail!("bad handshake frame");
    }
    Ok(serde_json::from_slice(&f.data)?)
}
async fn write_hs<W: AsyncWrite + Unpin>(w: &mut W, h: &Handshake) -> Result<()> {
    write_frame(w, &Frame { kind: kind::CTRL, data: serde_json::to_vec(h)? }).await?;
    w.flush().await?;
    Ok(())
}

pub async fn read_frame<R: AsyncRead + Unpin>(r: &mut R) -> Result<Frame> {
    let len = r.read_u32().await? as usize;
    if len == 0 || len > MAX_FRAME {
        bail!("bad frame length {len}");
    }
    let k = r.read_u8().await?;
    let mut data = vec![0u8; len - 1];
    r.read_exact(&mut data).await?;
    Ok(Frame { kind: k, data })
}

pub async fn write_frame<W: AsyncWrite + Unpin>(w: &mut W, f: &Frame) -> Result<()> {
    let mut head = [0u8; 5];
    head[..4].copy_from_slice(&((f.data.len() + 1) as u32).to_be_bytes());
    head[4] = f.kind;
    w.write_all(&head).await?;
    w.write_all(&f.data).await?;
    w.flush().await?;
    Ok(())
}

/// Debug helper: map of peer id -> name.
pub fn names(peers: &[PeerStatus]) -> BTreeMap<String, String> {
    peers.iter().map(|p| (p.id.clone(), p.name.clone())).collect()
}
