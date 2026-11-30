//! Android adapters for the same mutually confirmed pairing used by desktop.
use std::{
    io,
    net::SocketAddr,
    path::PathBuf,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex,
    },
    thread,
    time::Duration,
};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::TcpStream,
    sync::oneshot,
};
use trinix_security::{
    pairing::{asynchronous, DeviceIdentity, PairingMode, PairingOffer, SystemClock},
    store::DeviceStore,
};

pub fn runtime() -> io::Result<tokio::runtime::Runtime> {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
}
pub async fn dial(address: SocketAddr, pair: bool) -> io::Result<TcpStream> {
    tokio::time::timeout(Duration::from_secs(5), async {
        let mut stream = TcpStream::connect(address).await?;
        let mut magic = [0; 8];
        stream.read_exact(&mut magic).await?;
        if &magic != b"TXROUTE1" {
            return Err(io::Error::other("Invalid device response"));
        }
        stream.write_u8(u8::from(pair)).await?;
        Ok(stream)
    })
    .await
    .map_err(|_| io::Error::other("Device did not answer"))?
}
#[derive(Default)]
pub struct Prompt {
    status: Mutex<String>,
    decision: Mutex<Option<oneshot::Sender<bool>>>,
}
impl Prompt {
    pub fn status(&self) -> String {
        self.status
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }
    pub fn decide(&self, yes: bool) {
        if let Some(tx) = self
            .decision
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .take()
        {
            let _ = tx.send(yes);
            self.set("WAIT".into());
        }
    }
    fn set(&self, text: String) {
        *self.status.lock().unwrap_or_else(|e| e.into_inner()) = text;
    }
    pub async fn confirm(&self, code: String) -> bool {
        let (tx, rx) = oneshot::channel();
        *self.decision.lock().unwrap_or_else(|e| e.into_inner()) = Some(tx);
        self.set(format!("CODE {code}"));
        rx.await.unwrap_or(false)
    }
    pub fn finish(&self, text: String) {
        self.decision
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .take();
        self.set(text);
    }
}
pub struct PairClient {
    pub prompt: Arc<Prompt>,
    stopped: Arc<AtomicBool>,
    worker: Option<thread::JoinHandle<()>>,
}
impl PairClient {
    pub fn start(value: String, directory: PathBuf) -> io::Result<Self> {
        let offer = if value.starts_with("trinix-pair:") {
            Some(PairingOffer::parse(&value, &SystemClock)?)
        } else {
            None
        };
        let address = match &offer {
            Some(o) => o.address(),
            None => value
                .parse()
                .map_err(|_| io::Error::other("Invalid device address"))?,
        };
        let identity = DeviceIdentity::open(&directory)?;
        let rt = runtime()?;
        let prompt = Arc::new(Prompt::default());
        prompt.set("WAIT".into());
        let stopped = Arc::new(AtomicBool::new(false));
        let state = prompt.clone();
        let stop = stopped.clone();
        let worker = thread::spawn(move || {
            rt.block_on(async {
            let result = cancellable(&stop, async {
                let stream = dial(address, true).await?;
                let peer = match offer {
                    Some(offer) => asynchronous::pair_client_offer(stream, &identity, &offer, |code| state.confirm(code)).await?,
                    None => asynchronous::pair_client(stream, &identity, |code| state.confirm(code)).await?,
                };
                let id = trinix_security::store::short_id(&peer.fingerprint);
                DeviceStore::open(&directory)?.insert(peer)?;
                Ok(format!("DONE paired://{id}@{address}"))
            }).await;
            state.finish(result.unwrap_or_else(|_| "ERROR Pairing did not finish. Renew pairing on the sharing device and try again.".into()));
        })
        });
        Ok(Self {
            prompt,
            stopped,
            worker: Some(worker),
        })
    }
}
impl Drop for PairClient {
    fn drop(&mut self) {
        self.stopped.store(true, Ordering::Relaxed);
        if let Some(w) = self.worker.take() {
            let _ = w.join();
        }
    }
}
pub async fn cancellable<T>(
    stopped: &AtomicBool,
    future: impl std::future::Future<Output = io::Result<T>>,
) -> io::Result<T> {
    tokio::select! {
        result = future => result,
        _ = async { while !stopped.load(Ordering::Relaxed) { tokio::time::sleep(Duration::from_millis(50)).await; } } => Err(io::Error::other("Pairing stopped")),
    }
}
/// A separate device endpoint leaves existing private-link TLS unchanged.
pub struct DeviceServer {
    pub address: SocketAddr,
    pub id: String,
    pub name: String,
    pub prompt: Arc<Prompt>,
    mode: Arc<Mutex<Arc<PairingMode>>>,
    stopped: Arc<AtomicBool>,
    worker: Option<thread::JoinHandle<()>>,
}
impl DeviceServer {
    pub fn start(
        directory: PathBuf,
        name: &str,
        serve: impl Fn(trinix_security::blocking::SecureChannel) + Send + 'static,
    ) -> io::Result<Self> {
        let mut identity = DeviceIdentity::open(&directory)?;
        identity.set_friendly_name(name)?;
        let id = identity.id();
        let name = identity.friendly_name().into();
        let listener = std::net::TcpListener::bind("0.0.0.0:0")?;
        let address = listener.local_addr()?;
        listener.set_nonblocking(true)?;
        let rt = runtime()?;
        let prompt = Arc::new(Prompt::default());
        let mode = Arc::new(Mutex::new(Arc::new(PairingMode::enable())));
        let stopped = Arc::new(AtomicBool::new(false));
        let stop = stopped.clone();
        let state = prompt.clone();
        let modes = mode.clone();
        let worker = thread::spawn(move || {
            rt.block_on(async {
                let listener = tokio::net::TcpListener::from_std(listener)?;
                while !stop.load(Ordering::Relaxed) {
                    let accepted = cancellable(&stop, async { listener.accept().await }).await;
                    let Ok((mut stream, _)) = accepted else {
                        break;
                    };
                    let result = cancellable(&stop, async {
                        let pair = tokio::time::timeout(Duration::from_secs(5), async {
                            stream.write_all(b"TXROUTE1").await?;
                            stream.read_u8().await
                        })
                        .await
                        .map_err(|_| io::Error::other("Device request timed out"))??;
                        match pair {
                            1 => {
                                let mode = modes.lock().unwrap_or_else(|e| e.into_inner()).clone();
                                let peer = asynchronous::pair_host(
                                    stream,
                                    &identity,
                                    Some(&mode),
                                    |code| state.confirm(code),
                                )
                                .await?;
                                DeviceStore::open(&directory)?.insert(peer)?;
                                state.finish("PAIRED".into());
                                Ok(None)
                            }
                            0 => {
                                let tls =
                                    asynchronous::accept(stream, &identity, &directory).await?;
                                Ok(Some(
                                    trinix_security::blocking::SecureChannel::from_paired_server(
                                        tls,
                                        stop.clone(),
                                    )?,
                                ))
                            }
                            _ => Err(io::Error::other("Invalid device request")),
                        }
                    })
                    .await;
                    match result {
                        Ok(Some(tls)) => serve(tls),
                        Ok(None) => {}
                        Err(_) => state.finish(
                            "ERROR Pairing or connection did not finish. Try again.".into(),
                        ),
                    }
                }
                Ok::<_, io::Error>(())
            })
            .ok();
        });
        Ok(Self {
            address,
            id,
            name,
            prompt,
            mode,
            stopped,
            worker: Some(worker),
        })
    }
    pub fn renew(&self) {
        self.prompt.decide(false);
        *self.mode.lock().unwrap_or_else(|e| e.into_inner()) = Arc::new(PairingMode::enable());
        self.prompt.finish("READY".into());
    }
}
impl Drop for DeviceServer {
    fn drop(&mut self) {
        self.stopped.store(true, Ordering::Relaxed);
        self.prompt.decide(false);
        if let Some(w) = self.worker.take() {
            let _ = w.join();
        }
    }
}
