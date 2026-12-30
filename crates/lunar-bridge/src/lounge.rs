//! Lunar Lounge: friends listen to the same place of the same song, each with their own Lunar.
//! The screens hear from it through `lounge_next`, which waits until there is something, and tell
//! it what plays (`lounge_tell`, the one who invited) or ask where to go (`lounge_look`, the others).
//!
//! Nothing of it runs before someone opens a lounge or takes an invitation, and every time there is
//! a new key, so that nobody can be known again by it.
use std::collections::{HashMap, VecDeque};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use llm_core::Track;
use lunar_link::{Call, Command, Event, Hello, Link, Options, Peer, PeerId, PlayState, Queue, Room, Shut, Ways, Word};
use lunar_together::{safe_track, shown_name, Asked, Door, Follow, Invite, Mine, Party, Rights, Sign, Step, Ticket, LONGEST, MOST, PURPOSE};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use tokio::sync::mpsc;
use tokio::time::timeout;

use crate::remote::{bad, repeat_name, repeat_of, state_json, state_of};
use crate::state::{js_item_to_track, track_to_js_item};

/// The others reckon where the song is; this much off, in milliseconds, they are told again.
const DRIFT: f64 = 50.;
/// They are told at least this often while something plays.
const OFTEN: f64 = 5000.;
/// So long a broken connection is tried again.
const PATIENCE: Duration = Duration::from_secs(120);

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
struct Kept {
    /// The nickname the others see.
    name: String,
    /// Only through the relays, so that nobody learns our IP address.
    hidden: bool,
}

/// The one who invites.
struct Host {
    link: Link,
    door: Arc<Door>,
    /// Gives out the invitation under a code. None once it is no longer good.
    sign: Option<Sign>,
    party: Party,
    peers: HashMap<PeerId, Peer>,
    asks: VecDeque<Asked>,
    edition: u64,
    queue: Vec<Track>,
    told: Option<PlayState>,
}

/// The one who came, or who still waits at the door.
struct Guest {
    link: Link,
    /// Calls again by itself for as long as it is held.
    _call: Call,
    inside: bool,
    host: Option<Peer>,
    room: Option<Room>,
    state: Option<PlayState>,
    /// The edition of the queue that is shown here.
    shown: u64,
    follow: Follow,
}

#[derive(Default)]
enum Role {
    #[default]
    None,
    Host(Box<Host>),
    Guest(Box<Guest>),
}

#[derive(Default)]
struct Now {
    role: Role,
    /// Counts openings and endings, so that what comes late is dropped.
    turn: u64,
}

pub struct Lounge {
    file: PathBuf,
    kept: Mutex<Kept>,
    now: Arc<Mutex<Now>>,
    tell: mpsc::UnboundedSender<Value>,
    told: tokio::sync::Mutex<mpsc::UnboundedReceiver<Value>>,
    /// Straight to the other one, for the tests.
    #[cfg(test)]
    near: Mutex<Option<lunar_link::Address>>,
}

fn done() -> Value {
    json!({ "ok": true })
}

/// The code to be shown, and what is sent to the friends.
fn given(s: &Sign) -> Value {
    json!({ "ok": true, "invite": s.code.shown(), "text": s.message() })
}

fn list_of(v: &Value) -> Vec<Track> {
    v.as_array().into_iter().flatten().map(|t| js_item_to_track(t, "")).collect()
}

/// Whether the others have to be told: something changed, or the song is not where they reckon.
fn news(told: Option<&PlayState>, now: &PlayState) -> bool {
    told.is_none_or(|t| {
        let same = PlayState { position: t.position, at: t.at, volume: t.volume, ..now.clone() } == *t;
        !same || (t.position_at(now.at) - now.position).abs() > DRIFT || (now.playing && now.at - t.at > OFTEN)
    })
}

fn room_json(r: &Room, host: bool, here: bool) -> Value {
    json!({ "ev": "room", "host": host, "here": here, "you": r.you, "play": r.play, "add": r.add, "arrange": r.arrange,
        "turns": r.turns, "by": r.by, "edition": r.edition,
        "people": r.people.iter().map(|p| json!({ "n": p.n, "name": shown_name(&p.name), "here": p.here })).collect::<Vec<_>>() })
}

/// Why the door stayed shut, in words.
fn refusal(why: &str) -> &'static str {
    match why {
        "full" => "人数がいっぱいです",
        "old" => "招待の期限が切れています。新しいコードをもらってください",
        "busy" => "ほかの人の参加を確認しているところです。少し待ってからもう一度お試しください",
        "invitation" => "このコードはもう使えません。新しいコードをもらってください",
        _ => "参加できませんでした",
    }
}

impl Host {
    fn room(&self) -> Value {
        room_json(&self.party.room(0, self.edition), true, !self.peers.is_empty())
    }
    fn say(&self, w: &Word) {
        for p in self.peers.values() {
            p.say(w);
        }
    }
    fn tell_room(&self) {
        for (who, p) in &self.peers {
            p.say(&Word::Room(self.party.room(self.party.number(*who).unwrap_or(0), self.edition)));
        }
    }
    fn waiting(&mut self) -> Value {
        self.asks.retain(|a| !a.gone());
        json!({ "ev": "asks", "name": self.asks.front().map(|a| &a.name), "more": self.asks.len().saturating_sub(1) })
    }

    fn hear(&mut self, e: Event) -> Vec<Value> {
        let mut out = vec![];
        match e {
            Event::Joined { peer, name, .. } => {
                // Told anew to the others too: it is little.
                self.told = None;
                if self.edition > 0 {
                    peer.say(&Word::Queue(Queue { edition: self.edition, tracks: self.queue.clone(), auto: Vec::new() }));
                }
                self.peers.insert(peer.id, peer.clone());
                if self.party.came(peer.id, &name) {
                    out.push(json!({ "ev": "came", "name": shown_name(&name) }));
                }
                out.push(json!({ "ev": "tell" }));
            }
            Event::Said { who, word: Word::Ask(c) } => return self.asked(who, c).into_iter().collect(),
            Event::Lost { who } => {
                self.peers.remove(&who);
                self.party.lost(who);
            }
            Event::Left { who } => {
                self.peers.remove(&who);
                self.door.leave(who, false);
                if let Some(p) = self.party.left(who) {
                    out.push(json!({ "ev": "went", "name": p.name }));
                }
            }
            _ => return out,
        }
        self.tell_room();
        out.push(self.room());
        out
    }

    /// What someone asks for, when they may and when it fits the queue as it is.
    fn asked(&mut self, who: PeerId, c: Command) -> Option<Value> {
        let from = self.party.number(who).filter(|_| self.party.rights.allows(&c))?;
        let there = |e: u64, i: &[usize]| e == self.edition && i.iter().all(|i| *i < self.queue.len());
        let v = match c {
            Command::Play => json!({ "do": "play" }),
            Command::Pause => json!({ "do": "pause" }),
            Command::Next => json!({ "do": "next" }),
            Command::Previous => json!({ "do": "back" }),
            Command::Seek { position } if position.is_finite() => json!({ "do": "seek", "at": position.max(0.) / 1e3 }),
            Command::Speed { to } if to.is_finite() => json!({ "do": "speed", "to": to.clamp(0.5, 2.) }),
            Command::Shuffle { on } => json!({ "do": "shuffle", "on": on }),
            Command::Repeat { mode } => json!({ "do": "repeat", "mode": repeat_name(mode) }),
            Command::PlayAt { index, edition } if there(edition, &[index]) => json!({ "do": "jump", "index": index }),
            Command::Move { from, to, edition } if there(edition, &[from, to]) => json!({ "do": "move", "index": from, "to": to }),
            Command::Remove { index, edition } if there(edition, &[index]) => json!({ "do": "remove", "index": index }),
            Command::Add { tracks, next } => {
                let room = LONGEST.saturating_sub(self.queue.len());
                let tracks: Vec<_> = tracks.into_iter().filter_map(safe_track).take(room).map(|t| track_to_js_item(&t)).collect();
                if tracks.is_empty() {
                    return None;
                }
                json!({ "do": "add", "queue": tracks, "next": next })
            }
            Command::PlayAt { .. } | Command::Move { .. } | Command::Remove { .. } => {
                // It went by an old list, and gets the new one.
                if let Some(p) = self.peers.get(&who) {
                    p.say(&Word::Queue(Queue { edition: self.edition, tracks: self.queue.clone(), auto: Vec::new() }));
                }
                return None;
            }
            _ => return None,
        };
        Some(json!({ "ev": "do", "from": from, "edition": self.edition, "what": v }))
    }

    /// What plays here now. `queue` comes only when it is another one than before; `from` says who
    /// added what is new in it. Gives the order it should have when the songs go round.
    fn tell(&mut self, a: &Value) -> (Value, Option<Value>) {
        let mut answer = done();
        let mut room = None;
        let state = state_of(a).1;
        if a["queue"].is_array() {
            let tracks = list_of(&a["queue"]);
            let from = a["from"].as_u64().unwrap_or(0) as u8;
            self.party.queue_is(&tracks, from);
            // In shuffle the order says nothing.
            if a["from"].is_u64() && !state.shuffle {
                if let Some(order) = self.party.round(state.index) {
                    // The next word brings it in this order.
                    answer["order"] = json!(order);
                    return (answer, None);
                }
            }
            if tracks != self.queue || self.edition == 0 {
                self.edition += 1;
                self.queue = tracks;
                self.say(&Word::Queue(Queue { edition: self.edition, tracks: self.queue.clone(), auto: Vec::new() }));
            }
            self.tell_room();
            room = Some(self.room());
        }
        let index = a["index"].as_u64().map(|i| i as usize).filter(|i| *i < self.queue.len());
        let track = index.map(|i| self.queue[i].clone()).map(|mut t| {
            // How long it is may only be known now.
            t.duration_secs = t.duration_secs.or(a["seconds"].as_f64().filter(|s| *s > 0.).map(|s| s.round() as _));
            t
        });
        let now = PlayState { index, track, edition: self.edition, ..state };
        if !self.peers.is_empty() && news(self.told.as_ref(), &now) {
            self.say(&Word::State(now.clone()));
            self.told = Some(now);
        }
        (answer, room)
    }

    fn switch(&mut self, what: &str, on: bool) -> bool {
        let Rights { play, add, arrange } = &mut self.party.rights;
        *(match what {
            "play" => play,
            "add" => add,
            "arrange" => arrange,
            "turns" => &mut self.party.turns,
            _ => return false,
        }) = on;
        self.tell_room();
        true
    }
}

impl Guest {
    fn room(&self) -> Option<Value> {
        self.room.as_ref().map(|r| room_json(r, false, self.host.is_some()))
    }

    fn hear(&mut self, w: Word) -> Option<Value> {
        match w {
            Word::Queue(q) => {
                let tracks: Vec<_> = q.tracks.into_iter().take(LONGEST).map_while(safe_track).collect();
                self.shown = q.edition;
                Some(json!({ "ev": "queue", "edition": q.edition, "queue": tracks.iter().map(track_to_js_item).collect::<Vec<_>>() }))
            }
            Word::Room(r) => {
                self.room = Some(Room { people: r.people.into_iter().take(MOST).collect(), by: r.by.into_iter().take(LONGEST).collect(), ..r });
                self.room()
            }
            Word::State(mut st) => {
                st.track = st.track.and_then(safe_track);
                st.speed = if st.speed.is_finite() { st.speed.clamp(0.5, 2.) } else { 1. };
                let then = self.host.as_ref().and_then(Peer::their_now);
                let v = state_json("state", &st, then, None);
                self.state = Some(st);
                Some(v)
            }
            _ => None,
        }
    }

    fn may(&self, c: &Command) -> bool {
        self.room.as_ref().is_none_or(|r| Rights { play: r.play, add: r.add, arrange: r.arrange }.allows(c))
    }

    /// `why`: "not allowed" or "lost".
    fn ask(&self, c: Command) -> Value {
        if !self.may(&c) {
            return json!({ "ok": true, "why": "not allowed" });
        }
        let said = self.host.as_ref().is_some_and(|h| h.say(&Word::Ask(c)));
        if said { done() } else { json!({ "ok": true, "why": "lost" }) }
    }

    /// What to do here, so that this phone is where the other one is. Without a connection the song
    /// goes on by itself.
    fn look(&mut self, a: &Value) -> Vec<Value> {
        let (Some(st), Some(theirs)) = (&self.state, self.host.as_ref().and_then(Peer::their_now)) else {
            return vec![];
        };
        // This phone was made silent by itself, as by headphones that came off: it stays so, at the
        // place where the others are.
        let still = PlayState { playing: false, position: st.position_at(theirs), at: theirs, ..st.clone() };
        let st = if a["aside"] == true { &still } else { st };
        let mine = Mine {
            id: a["id"].as_str().filter(|s| !s.is_empty()),
            playing: a["playing"] == true,
            ready: a["ready"] == true,
            failed: a["failed"] == true,
            position: a["at"].as_f64().unwrap_or(0.) * 1e3,
        };
        let steps = self.follow.look(st, mine, lunar_link::now(), theirs);
        steps.into_iter().map(|s| match s {
            Step::Start { track, position, playing } => json!({ "do": "start", "track": track_to_js_item(&track), "at": position / 1e3, "playing": playing }),
            Step::Pause => json!({ "do": "pause" }),
            Step::Resume => json!({ "do": "play" }),
            Step::Seek { position } => json!({ "do": "seek", "at": position / 1e3 }),
            Step::Speed { to } => json!({ "do": "speed", "to": to }),
            Step::Nudge { to } => json!({ "do": "nudge", "to": to }),
        }).collect()
    }
}

impl Lounge {
    pub fn new(file: PathBuf) -> Self {
        let kept = std::fs::read(&file).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
        let (tell, told) = mpsc::unbounded_channel();
        Self { file, kept: Mutex::new(kept), now: Default::default(), tell, told: tokio::sync::Mutex::new(told), #[cfg(test)] near: Default::default() }
    }

    pub async fn call(&self, cmd: &str, a: &Value) -> Value {
        match cmd {
            "lounge_status" => {
                let k = self.kept.lock().unwrap();
                json!({ "ok": true, "name": k.name, "hidden": k.hidden })
            }
            "lounge_next" => {
                let got = timeout(Duration::from_secs(20), async { self.told.lock().await.recv().await }).await;
                got.ok().flatten().unwrap_or_else(|| json!({ "ev": "" }))
            }
            // Whether there is an invitation in a text.
            "lounge_read" => json!({ "ok": true, "good": Ticket::found(a["text"].as_str().unwrap_or("")).is_some() }),
            "lounge_open" => self.open(a).await.unwrap_or_else(bad),
            "lounge_invite" => self.invite(a["new"] == true).await.unwrap_or_else(bad),
            "lounge_join" => self.join(a).await.map_or_else(bad, |_| done()),
            "lounge_close" => {
                self.close().await;
                done()
            }
            "lounge_network" => {
                let link = match &self.now.lock().unwrap().role {
                    Role::Host(h) => Some(h.link.clone()),
                    Role::Guest(g) => Some(g.link.clone()),
                    Role::None => None,
                };
                if let Some(l) = link {
                    l.network_changed().await;
                }
                done()
            }
            _ => self.quick(cmd, a),
        }
    }

    /// What is answered at once.
    fn quick(&self, cmd: &str, a: &Value) -> Value {
        let mut n = self.now.lock().unwrap();
        let say = |v: Value| {
            let _ = self.tell.send(v);
        };
        match (&mut n.role, cmd) {
            (Role::Host(h), "lounge_answer") => {
                h.asks.retain(|a| !a.gone());
                let one = h.asks.pop_front();
                let gone = one.is_none();
                if let Some(o) = one {
                    o.answer(a["yes"] == true);
                    if a["yes"] != true {
                        // It got into the wrong hands: that invitation is over, and so is its code.
                        h.sign = None;
                    }
                }
                say(h.waiting());
                json!({ "ok": true, "gone": gone })
            }
            (Role::Host(h), "lounge_switch") => {
                let ok = h.switch(a["what"].as_str().unwrap_or(""), a["on"] == true);
                say(h.room());
                json!({ "ok": ok })
            }
            (Role::Host(h), "lounge_send_away") => {
                if let Some(who) = a["n"].as_u64().and_then(|n| u8::try_from(n).ok()).and_then(|n| h.party.who(n)) {
                    h.door.leave(who, true);
                    h.party.left(who);
                    if let Some(p) = h.peers.remove(&who) {
                        p.leave();
                    }
                    h.tell_room();
                    say(h.room());
                }
                done()
            }
            (Role::Host(h), "lounge_tell") => {
                let (answer, room) = h.tell(a);
                room.into_iter().for_each(say);
                answer
            }
            (Role::Guest(g), "lounge_look") => json!({ "ok": true, "steps": g.look(a) }),
            (Role::Guest(g), "lounge_ask") => match command(a, g.shown) {
                Some(c) => g.ask(c),
                None => bad("?"),
            },
            _ => bad("not in a lounge"),
        }
    }

    fn keep(&self, a: &Value) -> Result<Kept, String> {
        let name = shown_name(a["name"].as_str().unwrap_or(""));
        if a["name"].as_str().unwrap_or("").trim().is_empty() {
            return Err("名前を入れてください".into());
        }
        let new = Kept { name, hidden: a["hidden"] == true };
        *self.kept.lock().unwrap() = new.clone();
        let text = serde_json::to_vec(&new).map_err(|e| e.to_string())?;
        std::fs::write(&self.file, text).map_err(|e| e.to_string())?;
        Ok(new)
    }

    fn turn(&self) -> Result<u64, String> {
        let mut n = self.now.lock().unwrap();
        if !matches!(n.role, Role::None) {
            return Err("もうLunar Loungeに入っています".into());
        }
        // Left while it was still being opened, nobody heard the last word of that lounge. It would
        // be taken for the end of this one.
        if let Ok(mut told) = self.told.try_lock() {
            while told.try_recv().is_ok() {}
        }
        n.turn += 1;
        Ok(n.turn)
    }

    fn ways(&self, k: &Kept) -> Ways {
        #[cfg(test)]
        if self.near.lock().unwrap().is_some() {
            return Ways::Near;
        }
        if k.hidden { Ways::Hidden } else { Ways::Any }
    }

    /// The code that is good, or a new one.
    async fn invite(&self, new: bool) -> Result<Value, String> {
        let (turn, id) = {
            let n = self.now.lock().unwrap();
            let Role::Host(h) = &n.role else { return Err("not in a lounge".into()) };
            if let Some(s) = h.sign.as_ref().filter(|_| !new && h.door.left().is_some()) {
                return Ok(given(s));
            }
            (n.turn, h.link.id())
        };
        let ways = self.ways(&self.kept.lock().unwrap().clone());
        let sign = Sign::put_up(Invite::new(id), ways).await.map_err(|_| "コードを作れませんでした。もう一度お試しください")?;
        let mut n = self.now.lock().unwrap();
        let same = n.turn == turn;
        let Role::Host(h) = &mut n.role else { return Err(String::new()) };
        if !same {
            return Err(String::new());
        }
        h.door.invite(&sign.invite);
        let out = given(&sign);
        h.sign = Some(sign);
        Ok(out)
    }

    async fn open(&self, a: &Value) -> Result<Value, String> {
        let turn = self.turn()?;
        let kept = self.keep(a)?;
        let (door, mut asked) = Door::new();
        let ways = self.ways(&kept);
        let near = matches!(ways, Ways::Near);
        let how = Options { key: None, name: kept.name.clone(), ways, listen: true };
        let (link, mut heard) = Link::open(how, door.clone()).await.map_err(|_| "準備ができませんでした")?;
        let there = async { near || link.reachable(Duration::from_secs(12)).await };
        let sign = match tokio::join!(there, Sign::put_up(Invite::new(link.id()), ways)) {
            (true, Ok(s)) => s,
            _ => {
                link.close().await;
                return Err("インターネットにつながっていません".into());
            }
        };
        door.invite(&sign.invite);
        let out = given(&sign);
        let host = Host {
            link: link.clone(),
            door,
            sign: Some(sign),
            party: Party::new(&kept.name),
            peers: HashMap::new(),
            asks: VecDeque::new(),
            edition: 0,
            queue: vec![],
            told: None,
        };
        let late = {
            let mut n = self.now.lock().unwrap();
            let late = n.turn != turn;
            if !late {
                let _ = self.tell.send(host.room());
                n.role = Role::Host(Box::new(host));
            }
            late
        };
        if late {
            link.close().await;
            return Err(String::new());
        }
        let (now, tell) = (self.now.clone(), self.tell.clone());
        tokio::spawn(async move {
            loop {
                let one = tokio::select! {
                    e = heard.recv() => match e { Some(e) => Ok(e), None => return },
                    Some(a) = asked.recv() => Err(a),
                };
                let mut n = now.lock().unwrap();
                let turned = n.turn != turn;
                let Role::Host(h) = &mut n.role else { return };
                if turned {
                    return;
                }
                let say = match one {
                    Ok(e) => h.hear(e),
                    Err(a) => {
                        h.asks.push_back(a);
                        vec![h.waiting()]
                    }
                };
                for v in say {
                    let _ = tell.send(v);
                }
            }
        });
        Ok(out)
    }

    async fn join(&self, a: &Value) -> Result<(), String> {
        let turn = self.turn()?;
        let text = a["invite"].as_str().unwrap_or("");
        let ticket = Ticket::read(text).ok_or("コードが正しくありません。8けたの数字を入れてください")?;
        let kept = self.keep(a)?;
        let invite = ticket.invite(self.ways(&kept)).await?;
        // Who gave up in the meantime does not knock.
        if self.now.lock().unwrap().turn != turn {
            return Err(String::new());
        }
        let how = Options { key: None, name: kept.name.clone(), ways: self.ways(&kept), listen: false };
        let (link, mut heard) = Link::open(how, Arc::new(Shut)).await.map_err(|_| "準備ができませんでした")?;
        let hello = Hello { name: kept.name, purpose: PURPOSE.into(), proof: invite.proof() };
        #[cfg(test)]
        let to = self.near.lock().unwrap().clone().unwrap_or(invite.host.into());
        #[cfg(not(test))]
        let to = invite.host;
        let guest = Guest {
            _call: link.call(to, hello, PATIENCE),
            link: link.clone(),
            inside: false,
            host: None,
            room: None,
            state: None,
            shown: 0,
            follow: Follow::default(),
        };
        let late = {
            let mut n = self.now.lock().unwrap();
            let late = n.turn != turn;
            if !late {
                n.role = Role::Guest(Box::new(guest));
            }
            late
        };
        if late {
            link.close().await;
            return Err(String::new());
        }
        let (now, tell) = (self.now.clone(), self.tell.clone());
        tokio::spawn(async move {
            while let Some(e) = heard.recv().await {
                let mut n = now.lock().unwrap();
                let turned = n.turn != turn;
                let Role::Guest(g) = &mut n.role else { return };
                if turned {
                    return;
                }
                let mut over = false;
                let say = match e {
                    Event::Joined { peer, .. } => {
                        g.host = Some(peer);
                        let first = !std::mem::replace(&mut g.inside, true);
                        if first { Some(json!({ "ev": "in" })) } else { g.room() }
                    }
                    Event::Said { word, .. } => g.hear(word),
                    Event::Lost { .. } => {
                        g.host = None;
                        g.follow.let_go();
                        let _ = tell.send(json!({ "ev": "lost" }));
                        g.room()
                    }
                    Event::Left { .. } => {
                        over = true;
                        Some(json!({ "ev": "ended" }))
                    }
                    Event::GaveUp { .. } => {
                        over = true;
                        Some(json!({ "ev": "failed", "inside": g.inside, "why": "つながりませんでした。相手のLunarが開いているか確かめてください" }))
                    }
                    Event::Refused { why, .. } => {
                        over = true;
                        Some(json!({ "ev": "failed", "inside": g.inside, "why": refusal(&why) }))
                    }
                };
                if let Some(v) = say {
                    let _ = tell.send(v);
                }
                if over {
                    let link = g.link.clone();
                    (n.role, n.turn) = (Role::None, turn + 1);
                    let _ = tell.send(json!({ "ev": "closed" }));
                    drop(n);
                    tokio::spawn(async move { link.close().await });
                    return;
                }
            }
        });
        Ok(())
    }

    async fn close(&self) {
        let old = {
            let mut n = self.now.lock().unwrap();
            n.turn += 1;
            let old = std::mem::take(&mut n.role);
            if !matches!(old, Role::None) {
                // The last word of this lounge, so that none of them is taken for one of the next.
                let _ = self.tell.send(json!({ "ev": "closed" }));
            }
            old
        };
        let link = match old {
            Role::Host(h) => {
                h.door.shut();
                h.link.clone()
            }
            // It would call again.
            Role::Guest(g) => g.link.clone(),
            Role::None => return,
        };
        let _ = timeout(Duration::from_secs(2), link.close()).await;
    }
}

fn command(a: &Value, edition: u64) -> Option<Command> {
    let at = |k: &str| a[k].as_u64().map(|i| i as usize);
    Some(match a["do"].as_str()? {
        "play" => Command::Play,
        "pause" => Command::Pause,
        "next" => Command::Next,
        "back" => Command::Previous,
        "seek" => Command::Seek { position: a["at"].as_f64()? * 1e3 },
        "speed" => Command::Speed { to: a["to"].as_f64()? as f32 },
        "shuffle" => Command::Shuffle { on: a["on"] == true },
        "repeat" => Command::Repeat { mode: repeat_of(&a["mode"]) },
        "jump" => Command::PlayAt { index: at("index")?, edition },
        "move" => Command::Move { from: at("index")?, to: at("to")?, edition },
        "remove" => Command::Remove { index: at("index")?, edition },
        "add" => Command::Add { tracks: list_of(&a["queue"]), next: a["next"] == true },
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn song(id: &str) -> Value {
        json!({ "kind": "song", "id": id, "title": id, "artistName": "a", "duration": "3:20", "durationSecs": 200 })
    }
    fn lounge(name: &str) -> Lounge {
        let file = std::env::temp_dir().join(format!("lunar-lounge-{}-{name}.json", std::process::id()));
        Lounge::new(file)
    }
    /// Waits for this event, passing over the others.
    async fn until(l: &Lounge, ev: &str) -> Value {
        timeout(Duration::from_secs(8), async {
            loop {
                let v = l.call("lounge_next", &Value::Null).await;
                if v["ev"] == ev {
                    return v;
                }
            }
        })
        .await
        .unwrap_or_else(|_| panic!("no {ev}"))
    }
    /// Both in one lounge, over this computer's own network only.
    async fn two(name: &str) -> (Lounge, Lounge) {
        let (a, b) = (lounge(&format!("{name}-a")), lounge(&format!("{name}-b")));
        *a.near.lock().unwrap() = Some(lunar_link::id_of(&lunar_link::new_key()).into());
        let open = a.call("lounge_open", &json!({ "name": "あお" })).await;
        assert_eq!(open["ok"], true, "{open}");
        assert!(open["invite"].as_str().is_some_and(|c| c.len() == 9 && open["text"].as_str().unwrap().contains(c)), "{open}");
        // The code itself is looked up through the servers; lunar-together tries that. Here the
        // long invitation goes straight to the other one.
        let (to, long) = match &a.now.lock().unwrap().role {
            Role::Host(h) => (h.link.address(), h.sign.as_ref().unwrap().invite),
            _ => panic!(),
        };
        *b.near.lock().unwrap() = Some(to);
        let join = b.call("lounge_join", &json!({ "name": "ミナト", "invite": format!("来て\n{long}") })).await;
        assert_eq!(join["ok"], true, "{join}");
        assert_eq!(until(&a, "asks").await["name"], "ミナト");
        a.call("lounge_answer", &json!({ "yes": true })).await;
        until(&b, "in").await;
        until(&a, "came").await;
        until(&a, "tell").await;
        (a, b)
    }
    fn plays(queue: &[&str], index: usize, at: f64) -> Value {
        json!({ "queue": queue.iter().map(|i| song(i)).collect::<Vec<_>>(), "index": index, "at": at, "playing": true })
    }
    async fn end(l: Lounge) {
        l.call("lounge_close", &Value::Null).await;
        let _ = std::fs::remove_file(&l.file);
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_friend_comes_and_follows() {
        let (a, b) = two("follows").await;
        a.call("lounge_tell", &plays(&["x", "y"], 0, 30.)).await;
        let q = until(&b, "queue").await;
        assert_eq!(q["queue"].as_array().unwrap().len(), 2);
        assert_eq!(until(&b, "state").await["track"]["id"], "x");
        // Right after coming in the clocks are not compared yet, and there is nothing to do so far.
        let steps = timeout(Duration::from_secs(8), async {
            loop {
                let v = b.call("lounge_look", &json!({ "id": "", "playing": false })).await;
                if !v["steps"].as_array().unwrap().is_empty() {
                    return v;
                }
                tokio::time::sleep(Duration::from_millis(50)).await;
            }
        }).await.expect("nothing to do");
        let first = &steps["steps"][0];
        assert_eq!((first["do"].as_str(), first["track"]["id"].as_str(), first["playing"].as_bool()), (Some("start"), Some("x"), Some(true)));
        let at = first["at"].as_f64().unwrap();
        assert!((29.9..39.).contains(&at), "{at}");
        // Silent by itself, it does not begin again.
        let aside = b.call("lounge_look", &json!({ "id": "x", "playing": false, "ready": true, "at": at, "aside": true })).await;
        assert!(aside["steps"].as_array().unwrap().iter().all(|s| s["do"] != "play"), "{aside}");
        let back = b.call("lounge_look", &json!({ "id": "x", "playing": false, "ready": true, "at": at })).await;
        assert_eq!(back["steps"][0]["do"], "play");
        a.call("lounge_close", &Value::Null).await;
        until(&b, "ended").await;
        until(&b, "closed").await;
        assert_eq!(b.call("lounge_look", &Value::Null).await["ok"], false);
        end(a).await;
        end(b).await;
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn refusing_someone_ends_the_code() {
        let a = lounge("refuse");
        *a.near.lock().unwrap() = Some(lunar_link::id_of(&lunar_link::new_key()).into());
        let first = a.call("lounge_open", &json!({ "name": "あお" })).await;
        let same = a.call("lounge_invite", &Value::Null).await;
        assert_eq!(first["invite"], same["invite"]);
        let (to, long) = match &a.now.lock().unwrap().role {
            Role::Host(h) => (h.link.address(), h.sign.as_ref().unwrap().invite),
            _ => panic!(),
        };
        let b = lounge("stranger");
        *b.near.lock().unwrap() = Some(to);
        b.call("lounge_join", &json!({ "name": "だれか", "invite": long.to_string() })).await;
        until(&a, "asks").await;
        a.call("lounge_answer", &json!({ "yes": false })).await;
        assert_eq!(until(&b, "failed").await["inside"], false);
        let new = a.call("lounge_invite", &Value::Null).await;
        assert!(new["ok"] == true && new["invite"] != first["invite"], "{new}");
        end(a).await;
        end(b).await;
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn the_end_nobody_heard_is_not_the_end_of_the_next() {
        let a = lounge("unheard");
        *a.near.lock().unwrap() = Some(lunar_link::id_of(&lunar_link::new_key()).into());
        for _ in 0..2 {
            assert_eq!(a.call("lounge_open", &json!({ "name": "あお" })).await["ok"], true);
            assert_eq!(a.call("lounge_next", &Value::Null).await["ev"], "room");
            a.call("lounge_close", &Value::Null).await;
        }
        end(a).await;
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn what_friends_ask_goes_by_their_rights() {
        let (a, b) = two("rights").await;
        a.call("lounge_tell", &plays(&["x", "y"], 0, 30.)).await;
        until(&b, "state").await;
        b.call("lounge_ask", &json!({ "do": "remove", "index": 1 })).await;
        let ask = until(&a, "do").await;
        assert_eq!((ask["from"].as_u64(), &ask["what"]), (Some(1), &json!({ "do": "remove", "index": 1 })));
        // By an old list nothing is removed.
        a.call("lounge_tell", &plays(&["x", "z", "y"], 0, 30.)).await;
        let old = match &a.now.lock().unwrap().role {
            Role::Host(h) => h.peers.keys().copied().next().unwrap(),
            _ => panic!(),
        };
        if let Role::Host(h) = &mut a.now.lock().unwrap().role {
            assert_eq!(h.asked(old, Command::Remove { index: 1, edition: 1 }), None);
            assert_eq!(h.asked(old, Command::Volume { to: 1. }), None);
        }
        a.call("lounge_switch", &json!({ "what": "play", "on": false })).await;
        timeout(Duration::from_secs(5), async { while until(&b, "room").await["play"] == true {} }).await.unwrap();
        assert_eq!(b.call("lounge_ask", &json!({ "do": "next" })).await["why"], "not allowed");
        assert_eq!(b.call("lounge_ask", &json!({ "do": "add", "queue": [song("n")] })).await["why"], Value::Null);
        assert_eq!(until(&a, "do").await["what"]["queue"][0]["id"], "n");
        end(b).await;
        assert_eq!(until(&a, "went").await["name"], "ミナト");
        end(a).await;
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn songs_go_round_and_say_who_added_them() {
        let (a, b) = two("turns").await;
        a.call("lounge_tell", &plays(&["a", "b", "c"], 0, 1.)).await;
        let mut more = plays(&["a", "b", "c", "d", "e"], 0, 1.);
        more["from"] = json!(1);
        let order = a.call("lounge_tell", &more).await;
        assert_eq!(order["order"], json!([0, 3, 1, 4, 2]));
        a.call("lounge_tell", &plays(&["a", "d", "b", "e", "c"], 0, 1.)).await;
        let room = timeout(Duration::from_secs(5), async {
            loop {
                let r = until(&b, "room").await;
                if r["by"].as_array().unwrap().len() == 5 {
                    return r;
                }
            }
        })
        .await
        .unwrap();
        assert_eq!((&room["by"], &room["you"]), (&json!([0, 1, 0, 1, 0]), &json!(1)));
        assert_eq!(room["people"][0]["name"], "あお");
        end(a).await;
        end(b).await;
    }

    #[tokio::test]
    async fn a_lounge_wants_a_name_and_a_true_invitation() {
        let l = lounge("alone");
        assert_eq!(l.call("lounge_open", &json!({ "name": "  " })).await["error"], "名前を入れてください");
        assert!(l.call("lounge_join", &json!({ "name": "a", "invite": "lunar-lounge-x" })).await["error"].as_str().unwrap().starts_with("コードが正しく"));
        assert_eq!(l.call("lounge_read", &json!({ "text": "https://example.com" })).await["good"], false);
        assert_eq!(l.call("lounge_tell", &json!({})).await["ok"], false);
    }
}
