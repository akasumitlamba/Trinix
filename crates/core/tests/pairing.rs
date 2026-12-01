use std::{sync::mpsc::Receiver, time::Duration};
use txu_core::*;

fn node(name: &str, port: u16, disc: u16) -> (Node, Receiver<Event>, tempdir::Dir) {
    let dir = tempdir::Dir::new(name);
    let mut cfg = NodeConfig::new(dir.0.clone(), name.into(), DeviceKind::Linux);
    cfg.port = port;
    cfg.discovery_port = disc;
    let (n, rx) = Node::start(cfg).unwrap();
    (n, rx, dir)
}

mod tempdir {
    pub struct Dir(pub std::path::PathBuf);
    impl Dir {
        pub fn new(n: &str) -> Self {
            let p = std::env::temp_dir().join(format!("txu-test-{n}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&p);
            Self(p)
        }
    }
    impl Drop for Dir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }
}

fn wait<T>(rx: &Receiver<Event>, mut f: impl FnMut(Event) -> Option<T>) -> T {
    let end = std::time::Instant::now() + Duration::from_secs(15);
    while std::time::Instant::now() < end {
        if let Ok(e) = rx.recv_timeout(Duration::from_millis(100)) {
            if let Some(t) = f(e) {
                return t;
            }
        }
    }
    panic!("timed out");
}

#[test]
fn pair_wrong_code_then_right_code_then_exchange_and_desk_sync() {
    let (a, arx, _da) = node("a", 48410, 48411);
    let (b, brx, _db) = node("b", 48420, 48421);
    let code = a.open_pairing();
    let wrong = if code == "000000" { "111111" } else { "000000" };
    b.pair("127.0.0.1:48410", wrong);
    let (ok, msg) = wait(&brx, |e| match e { Event::PairResult { ok, message, .. } => Some((ok, message)), _ => None });
    assert!(!ok, "{msg}");
    b.pair("127.0.0.1:48410", &code);
    let peer = wait(&brx, |e| match e { Event::PairResult { ok: true, peer, .. } => peer, Event::PairResult { ok: false, message, .. } => panic!("{message}"), _ => None });
    assert_eq!(peer, a.id());
    wait(&arx, |e| matches!(e, Event::Connected(_)).then_some(()));
    assert!(a.peers().iter().any(|p| p.id == b.id()));
    assert!(b.send_ctrl(&a.id(), &Ctrl::ClipText { text: "hello".into() }));
    let got = wait(&arx, |e| match e { Event::Frame(from, f) => f.parse_ctrl().map(|c| (from, c)), _ => None });
    assert_eq!(got, (b.id(), Ctrl::ClipText { text: "hello".into() }));
    // Desk converges to contain both devices on both sides.
    std::thread::sleep(Duration::from_millis(500));
    let (da, db) = (a.desk(), b.desk());
    assert_eq!(da.cards.len(), 2, "{da:?}");
    assert_eq!(da, db);
    a.update_desk(|d| { d.card_mut(&b.id()).unwrap().x = 5000.0; true });
    wait(&brx, |e| match e { Event::Desk(d) if d.card(&b.id()).map(|c| c.x) == Some(5000.0) => Some(()), _ => None });
}
