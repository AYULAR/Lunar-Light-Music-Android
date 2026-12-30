//! Joins two Lunars, for listening with a friend and for a phone that steers the computer.
//!
//! Nothing runs until `Link::open`, and nothing is left after `Link::close`. Who may come in is not
//! decided here: a `Gate` is asked about every caller, and until it agrees nothing else is read.
use std::collections::HashMap;
use std::future::Future;
use std::pin::Pin;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use iroh::endpoint::{presets, Connection, QuicTransportConfig, RecvStream, SendStream, VarInt};
use iroh::{Endpoint, EndpointAddr, RelayMode, SecretKey};
use serde::{de::DeserializeOwned, Deserialize, Serialize};
use tokio::sync::{mpsc, watch, Semaphore};
use tokio::time::{sleep, timeout, Instant};

mod clock;
mod words;
pub use clock::now;
/// Where to call someone. With only the id, the way there is looked up.
pub use iroh::EndpointAddr as Address;
/// The public key of a Lunar. Only the holder of its secret key can answer to it or call with it.
pub use iroh::EndpointId as PeerId;
use words::Answer;
pub use words::{Command, Hello, Person, PlayState, Queue, Room, Word};

/// Changes when the two sides could no longer understand each other at all.
const ALPN: &[u8] = b"lunar/link/1";
/// The longest word: a queue of some thousand songs.
const LONGEST: usize = 4 << 20;
/// What someone may send before being let in.
const LONGEST_HELLO: usize = 4 << 10;
/// How many may stand before the gate at once.
const WAITING: usize = 4;
/// The person asked may be looking elsewhere.
const ANSWER: Duration = Duration::from_secs(180);

const LEFT: u32 = 1;
const REFUSED: u32 = 2;
const REPLACED: u32 = 3;

/// Which ways a link may take.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Ways {
    /// Directly where that works, else through the free relays.
    #[default]
    Any,
    /// Only through the relays, so that the other one does not learn our IP address.
    Hidden,
    /// Only directly and only to addresses that are given: no server is asked anything.
    Near,
}

#[derive(Debug, Clone, Default)]
pub struct Options {
    /// The secret key to go by (`new_key`); a new one for this time when there is none.
    pub key: Option<[u8; 32]>,
    /// The name the other one is shown.
    pub name: String,
    pub ways: Ways,
    /// Whether others may call. One that only calls leaves this off.
    pub listen: bool,
}

pub fn new_key() -> [u8; 32] {
    SecretKey::generate().to_bytes()
}

/// The id that goes with a secret key.
pub fn id_of(key: &[u8; 32]) -> PeerId {
    SecretKey::from_bytes(key).public()
}

pub type Verdict<'a> = Pin<Box<dyn Future<Output = Result<(), String>> + Send + 'a>>;

/// Decides who comes in. It may take its time, for instance to ask the person.
pub trait Gate: Send + Sync + 'static {
    /// `Err` holds what the caller is told.
    fn admit<'a>(&'a self, who: PeerId, hello: &'a Hello) -> Verdict<'a>;
}

/// Lets nobody in.
pub struct Shut;
impl Gate for Shut {
    fn admit<'a>(&'a self, _: PeerId, _: &'a Hello) -> Verdict<'a> {
        Box::pin(async { Err("not listening".into()) })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Route {
    Direct,
    Relay,
}

#[derive(Debug, Clone)]
pub enum Event {
    /// Someone is there, for the first time or again.
    Joined {
        peer: Peer,
        name: String,
        purpose: String,
    },
    Said {
        who: PeerId,
        word: Word,
    },
    /// The connection broke. The one who called tries again by itself.
    Lost {
        who: PeerId,
    },
    /// The other one left on purpose.
    Left {
        who: PeerId,
    },
    /// The other one did not let us in.
    Refused {
        who: PeerId,
        why: String,
    },
    /// Called for as long as was asked, without an answer.
    GaveUp {
        who: PeerId,
    },
}

/// Someone we are joined with.
#[derive(Debug, Clone)]
pub struct Peer {
    pub id: PeerId,
    out: mpsc::Sender<Vec<u8>>,
    conn: Connection,
    clock: Arc<Mutex<clock::Clock>>,
}

impl Peer {
    /// Sends a word, in order. `false` when the connection is gone or stuck, or the word is too long.
    pub fn say(&self, word: &Word) -> bool {
        serde_json::to_vec(word).is_ok_and(|w| w.len() <= LONGEST && self.out.try_send(w).is_ok())
    }
    /// What the other one's clock shows now; `None` in the first moments.
    pub fn their_now(&self) -> Option<f64> {
        self.clock.lock().unwrap().off().map(|o| now() + o)
    }
    /// Milliseconds there and back.
    pub fn round_trip(&self) -> Option<f64> {
        self.clock.lock().unwrap().trip()
    }
    pub fn route(&self) -> Option<Route> {
        self.conn.paths().iter().find(|p| p.is_selected()).map(|p| {
            if p.is_relay() {
                Route::Relay
            } else {
                Route::Direct
            }
        })
    }
    /// Leaves on purpose, so that the other one does not call again.
    pub fn leave(&self) {
        self.conn.close(VarInt::from_u32(LEFT), b"left");
    }
}

struct Inner {
    end: Endpoint,
    name: String,
    events: mpsc::Sender<Event>,
    /// The connection that counts for each peer.
    here: Mutex<HashMap<PeerId, Connection>>,
    shut: watch::Sender<bool>,
}

#[derive(Clone)]
pub struct Link(Arc<Inner>);

/// A call that goes on, and calls again when the connection breaks, until it is dropped.
pub struct Call(tokio::task::JoinHandle<()>);
impl Drop for Call {
    fn drop(&mut self) {
        self.0.abort();
    }
}

impl Link {
    /// Starts. The events have to be read, or the link stands still.
    pub async fn open(
        o: Options,
        gate: Arc<dyn Gate>,
    ) -> Result<(Link, mpsc::Receiver<Event>), String> {
        let b = match o.ways {
            Ways::Any => Endpoint::builder(presets::N0),
            Ways::Hidden => Endpoint::builder(presets::N0).clear_ip_transports(),
            Ways::Near => Endpoint::builder(presets::Minimal).relay_mode(RelayMode::Disabled),
        };
        // Three signs of life that did not come, and the connection counts as broken.
        let b = b.transport_config(
            QuicTransportConfig::builder()
                .max_idle_timeout(Some(VarInt::from_u32(15_000).into()))
                .build(),
        );
        let b = if o.listen {
            b.alpns(vec![ALPN.to_vec()])
        } else {
            b
        };
        let key = SecretKey::from_bytes(&o.key.unwrap_or_else(new_key));
        let end = b.secret_key(key).bind().await.map_err(|e| e.to_string())?;
        let (events, heard) = mpsc::channel(64);
        let link = Link(Arc::new(Inner {
            end,
            name: o.name,
            events,
            here: Mutex::default(),
            shut: watch::channel(false).0,
        }));
        if o.listen {
            tokio::spawn(link.clone().listen(gate));
        }
        Ok((link, heard))
    }

    pub fn id(&self) -> PeerId {
        self.0.end.id()
    }
    /// Where this one can be called now. Holds IP addresses: not for an invitation.
    pub fn address(&self) -> Address {
        self.0.end.addr()
    }
    /// Waits until others can find this one through the servers. `false` when that takes too long.
    pub async fn reachable(&self, wait: Duration) -> bool {
        timeout(wait, self.0.end.online()).await.is_ok()
    }
    /// To be called when the phone changes between Wi-Fi and mobile data.
    pub async fn network_changed(&self) {
        self.0.end.network_change().await;
    }
    /// Leaves everyone and stops.
    pub async fn close(&self) {
        self.0.shut.send_replace(true);
        for (_, c) in self.0.here.lock().unwrap().drain() {
            c.close(VarInt::from_u32(LEFT), b"left");
        }
        self.0.end.close().await;
    }

    async fn listen(self, gate: Arc<dyn Gate>) {
        let door = Arc::new(Semaphore::new(WAITING));
        while let Some(caller) = self.0.end.accept().await {
            let Ok(place) = door.clone().try_acquire_owned() else {
                caller.refuse();
                continue;
            };
            let (link, gate) = (self.clone(), gate.clone());
            tokio::spawn(async move {
                let Ok(Ok(conn)) = timeout(Duration::from_secs(10), async { caller.await }).await
                else {
                    return;
                };
                let who = conn.remote_id();
                let hello = timeout(Duration::from_secs(10), async {
                    let (out, mut inn) = conn.accept_bi().await.ok()?;
                    let hello: Hello = read(&mut inn, LONGEST_HELLO).await.ok()??;
                    Some((out, inn, hello))
                });
                let Ok(Some((mut out, inn, hello))) = hello.await else {
                    return conn.close(VarInt::from_u32(REFUSED), b"no hello");
                };
                let verdict = tokio::select! {
                    v = timeout(ANSWER, gate.admit(who, &hello)) => v.unwrap_or_else(|_| Err("no answer".into())),
                    _ = conn.closed() => return,
                };
                drop(place);
                let answer = match &verdict {
                    Ok(()) => Answer::Welcome {
                        name: link.0.name.clone(),
                    },
                    Err(why) => Answer::Refused { why: why.clone() },
                };
                let told = write(&mut out, &serde_json::to_vec(&answer).unwrap_or_default()).await;
                if verdict.is_err() {
                    // The answer has to arrive before the connection goes.
                    let _ = out.finish();
                    let _ = timeout(Duration::from_secs(3), conn.closed()).await;
                    return conn.close(VarInt::from_u32(REFUSED), b"refused");
                }
                if told.is_ok() {
                    let end = link.talk(conn, out, inn, hello.name, hello.purpose).await;
                    link.after(who, end).await;
                }
            });
        }
    }

    /// Calls someone, and again whenever the connection breaks. Gives up after `patience` without
    /// a connection.
    pub fn call(&self, to: impl Into<Address>, hello: Hello, patience: Duration) -> Call {
        let (link, to) = (self.clone(), to.into());
        Call(tokio::spawn(async move {
            let who = to.id;
            let (mut since, mut pause) = (Instant::now(), 1);
            loop {
                match timeout(
                    Duration::from_secs(20).min(patience),
                    link.reach(&to, &hello),
                )
                .await
                {
                    Ok(Ok((conn, out, mut inn))) => {
                        match timeout(ANSWER, read::<Answer>(&mut inn, LONGEST_HELLO)).await {
                            Ok(Ok(Some(Answer::Welcome { name }))) => {
                                let end =
                                    link.talk(conn, out, inn, name, hello.purpose.clone()).await;
                                let gone = end != End::Broke;
                                link.after(who, end).await;
                                if gone {
                                    return;
                                }
                                (since, pause) = (Instant::now(), 1);
                            }
                            Ok(Ok(Some(Answer::Refused { why }))) => {
                                conn.close(VarInt::from_u32(LEFT), b"heard");
                                let _ = link.0.events.send(Event::Refused { who, why }).await;
                                return;
                            }
                            _ => conn.close(VarInt::from_u32(LEFT), b"no answer"),
                        }
                    }
                    _ if link.0.end.is_closed() => return,
                    _ => {}
                }
                if since.elapsed() + Duration::from_secs(pause) > patience {
                    let _ = link.0.events.send(Event::GaveUp { who }).await;
                    return;
                }
                sleep(Duration::from_secs(pause)).await;
                pause = (pause * 2).min(15);
            }
        }))
    }

    async fn reach(
        &self,
        to: &EndpointAddr,
        hello: &Hello,
    ) -> Result<(Connection, SendStream, RecvStream), String> {
        let conn = self
            .0
            .end
            .connect(to.clone(), ALPN)
            .await
            .map_err(|e| e.to_string())?;
        let (mut out, inn) = conn.open_bi().await.map_err(|e| e.to_string())?;
        write(
            &mut out,
            &serde_json::to_vec(hello).map_err(|e| e.to_string())?,
        )
        .await?;
        Ok((conn, out, inn))
    }

    async fn after(&self, who: PeerId, end: End) {
        let e = match end {
            End::Replaced => return,
            End::Left => Event::Left { who },
            End::Broke => Event::Lost { who },
        };
        let _ = self.0.events.send(e).await;
    }

    /// From the welcome to the end of the connection.
    async fn talk(
        &self,
        conn: Connection,
        mut out: SendStream,
        mut inn: RecvStream,
        name: String,
        purpose: String,
    ) -> End {
        let who = conn.remote_id();
        let clock = Arc::new(Mutex::new(clock::Clock::default()));
        let (say, mut said) = mpsc::channel::<Vec<u8>>(64);
        let mut shut = self.0.shut.subscribe();
        // Someone who comes again before the old connection is found dead takes its place.
        if let Some(old) = self.0.here.lock().unwrap().insert(who, conn.clone()) {
            old.close(VarInt::from_u32(REPLACED), b"replaced");
        }
        let peer = Peer {
            id: who,
            out: say,
            conn: conn.clone(),
            clock: clock.clone(),
        };
        let _ = self
            .0
            .events
            .send(Event::Joined {
                peer,
                name,
                purpose,
            })
            .await;
        let writing = async {
            while let Some(w) = said.recv().await {
                if write(&mut out, &w).await.is_err() {
                    break;
                }
            }
            std::future::pending::<()>().await
        };
        let reading = async {
            while let Ok(word) = read::<Word>(&mut inn, LONGEST).await {
                // `None`: a word of a later version.
                if let Some(word) = word {
                    let _ = self.0.events.send(Event::Said { who, word }).await;
                }
            }
        };
        let asking = async {
            let mut first = 8;
            loop {
                let _ = conn.send_datagram(
                    serde_json::to_vec(&Time::Ask { sent: now() })
                        .unwrap_or_default()
                        .into(),
                );
                sleep(Duration::from_millis(if first > 0 { 120 } else { 10_000 })).await;
                first = (first - 1).max(0);
            }
        };
        let answering = async {
            while let Ok(d) = conn.read_datagram().await {
                let got = now();
                match serde_json::from_slice(&d) {
                    Ok(Time::Ask { sent }) => {
                        let _ = conn.send_datagram(
                            serde_json::to_vec(&Time::Is { sent, here: got })
                                .unwrap_or_default()
                                .into(),
                        );
                    }
                    Ok(Time::Is { sent, here }) => clock.lock().unwrap().heard(sent, here, got),
                    Err(_) => {}
                }
            }
        };
        tokio::select! {
            _ = writing => {}
            _ = reading => {}
            _ = asking => {}
            _ = answering => {}
            _ = conn.closed() => {}
            _ = shut.wait_for(|s| *s) => {}
        }
        let current = {
            let mut here = self.0.here.lock().unwrap();
            let current = here
                .get(&who)
                .is_some_and(|c| c.stable_id() == conn.stable_id());
            if current {
                here.remove(&who);
            }
            current
        };
        // A stream ends a moment before the connection says why.
        let why = timeout(Duration::from_millis(500), conn.closed()).await;
        conn.close(VarInt::from_u32(0), b"done");
        let code = |c: u32| {
            use iroh::endpoint::ConnectionError::*;
            matches!(&why, Ok(ApplicationClosed(a)) if a.error_code == VarInt::from_u32(c))
        };
        let ours = matches!(&why, Ok(iroh::endpoint::ConnectionError::LocallyClosed));
        if code(REPLACED) || (ours && !current) && !*self.0.shut.borrow() {
            End::Replaced
        } else if code(LEFT) || ours || *self.0.shut.borrow() {
            End::Left
        } else {
            End::Broke
        }
    }
}

#[derive(Debug, PartialEq)]
enum End {
    Left,
    Broke,
    Replaced,
}

#[derive(Serialize, Deserialize)]
enum Time {
    Ask { sent: f64 },
    Is { sent: f64, here: f64 },
}

async fn write(out: &mut SendStream, word: &[u8]) -> Result<(), String> {
    out.write_all(&(word.len() as u32).to_be_bytes())
        .await
        .map_err(|e| e.to_string())?;
    out.write_all(word).await.map_err(|e| e.to_string())
}

/// `Ok(None)` for something that is no such word.
async fn read<T: DeserializeOwned>(
    inn: &mut RecvStream,
    longest: usize,
) -> Result<Option<T>, String> {
    let mut len = [0; 4];
    inn.read_exact(&mut len).await.map_err(|e| e.to_string())?;
    let len = u32::from_be_bytes(len) as usize;
    if len > longest {
        return Err("too long".into());
    }
    let mut word = vec![0; len];
    inn.read_exact(&mut word).await.map_err(|e| e.to_string())?;
    Ok(serde_json::from_slice(&word).ok())
}
