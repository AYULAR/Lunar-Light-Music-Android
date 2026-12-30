//! The computer this phone is joined with. The screens hear from it through `pc_next`, which waits
//! until there is something.
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use llm_core::RepeatMode;
use lunar_link::{Call, Command, Event, Hello, Link, Options, Peer, PlayState, Queue, Shut, Word};
use lunar_pair::Code;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use tokio::sync::mpsc;
use tokio::time::timeout;

use crate::state::{js_item_to_track, track_to_js_item};

/// It is called for as long as the app is open.
const PATIENCE: Duration = Duration::from_secs(7 * 86400);
const NO_CODE: &str = "コードが違います。PCの画面の8文字を入れてください";

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct Known {
    id: String,
    name: String,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
struct Store {
    /// The secret key this phone is known by.
    key: Option<[u8; 32]>,
    pc: Option<Known>,
}

#[derive(Default)]
struct Now {
    link: Option<Link>,
    call: Option<Call>,
    peer: Option<Peer>,
    /// Counts starts and stops, so that what comes late is dropped.
    turn: u64,
    /// What the computer said before it could have heard our last word is old, by its clock.
    since: f64,
    queue: Option<Queue>,
    /// The edition of the queue the screens know.
    shown: Option<u64>,
}

pub struct Remote {
    file: PathBuf,
    store: Mutex<Store>,
    now: Arc<Mutex<Now>>,
    tell: mpsc::UnboundedSender<Value>,
    told: tokio::sync::Mutex<mpsc::UnboundedReceiver<Value>>,
    /// The connection ends.
    over: tokio::sync::Notify,
}

pub fn repeat_name(r: RepeatMode) -> &'static str {
    match r {
        RepeatMode::All => "all",
        RepeatMode::One => "one",
        RepeatMode::Off => "off",
    }
}
pub fn repeat_of(v: &Value) -> RepeatMode {
    match v.as_str() {
        Some("all") => RepeatMode::All,
        Some("one") => RepeatMode::One,
        _ => RepeatMode::Off,
    }
}
pub fn bad(why: impl ToString) -> Value {
    json!({ "ok": false, "error": why.to_string() })
}

/// As the screens want it, with the place in the song as it is now.
pub fn state_json(what: &str, st: &PlayState, then: Option<f64>, queue: Option<&Queue>) -> Value {
    let mut v = json!({ "ev": what, "track": st.track.as_ref().map(track_to_js_item), "playing": st.playing,
        "seconds": st.track.as_ref().and_then(|t| t.duration_secs),
        "at": then.map_or(st.position, |t| st.position_at(t)) / 1e3, "speed": st.speed, "volume": st.volume,
        "shuffle": st.shuffle, "repeat": repeat_name(st.repeat), "index": st.index });
    if let Some(q) = queue {
        v["queue"] = q.tracks.iter().map(track_to_js_item).collect();
        if !q.auto.is_empty() {
            v["auto"] = json!(q.auto);
        }
    }
    v
}

pub fn state_of(a: &Value) -> (Queue, PlayState) {
    let list = a["queue"].as_array().into_iter().flatten();
    let tracks: Vec<_> = list.map(|t| js_item_to_track(t, "")).collect();
    let auto: Vec<String> = a["auto"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|v| v.as_str().map(String::from))
        .collect();
    let index = a["index"].as_u64().map(|i| i as usize).filter(|i| *i < tracks.len());
    let state = PlayState {
        track: index.map(|i| tracks[i].clone()),
        playing: a["playing"] == true,
        position: a["at"].as_f64().unwrap_or(0.).max(0.) * 1e3,
        at: lunar_link::now(),
        speed: a["speed"].as_f64().unwrap_or(1.) as f32,
        volume: 1.,
        shuffle: a["shuffle"] == true,
        repeat: repeat_of(&a["repeat"]),
        index,
        edition: 0,
    };
    (Queue { edition: 0, tracks, auto }, state)
}

impl Now {
    /// What the computer says, made into what the screens are told.
    fn hear(&mut self, word: Word) -> Option<Value> {
        let then = self.peer.as_ref().and_then(|p| p.their_now());
        match word {
            Word::Queue(q) => {
                self.queue = Some(q);
                None
            }
            Word::State(st) => self.state(st, then),
            Word::Give { queue, state } => {
                self.shown = None;
                Some(state_json("give", &state, then, Some(&queue)))
            }
            Word::Taken { ok } => Some(json!({ "ev": "taken", "ok": ok })),
            Word::Ask(Command::Fetch) => Some(json!({ "ev": "fetch" })),
            Word::Ask(Command::Pause) => Some(json!({ "ev": "pause" })),
            _ => None,
        }
    }

    fn state(&mut self, st: PlayState, then: Option<f64>) -> Option<Value> {
        if st.at < self.since {
            return None;
        }
        // The queue comes before the state that counts in it.
        let new = self.shown != Some(st.edition);
        let queue = self.queue.as_ref().filter(|q| new && q.edition == st.edition);
        if queue.is_some() {
            self.shown = Some(st.edition);
        }
        Some(state_json("state", &st, then, queue))
    }

    fn say(&mut self, w: Word) -> bool {
        let Some(p) = &self.peer else { return false };
        if let Some(t) = p.their_now() {
            // What it said while our word was on its way is old as well.
            self.since = t + p.round_trip().unwrap_or(0.) / 2.;
        }
        p.say(&w)
    }
}

impl Remote {
    pub fn new(file: PathBuf) -> Self {
        let store = std::fs::read(&file).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
        let (tell, told) = mpsc::unbounded_channel();
        Self { file, store: Mutex::new(store), now: Default::default(), tell, told: tokio::sync::Mutex::new(told), over: Default::default() }
    }

    fn keep(&self) -> Result<(), String> {
        let new = self.file.with_extension("new");
        let text = serde_json::to_vec(&*self.store.lock().unwrap()).map_err(|e| e.to_string())?;
        std::fs::write(&new, text).and_then(|_| std::fs::rename(&new, &self.file)).map_err(|e| e.to_string())
    }

    fn key(&self) -> [u8; 32] {
        *self.store.lock().unwrap().key.get_or_insert_with(lunar_link::new_key)
    }

    pub async fn call(&self, cmd: &str, a: &Value) -> Value {
        match cmd {
            "pc_status" => json!({ "ok": true, "name": self.store.lock().unwrap().pc.as_ref().map(|p| &p.name) }),
            "pc_next" => self.next().await,
            "pc_start" => self.start(a["name"].as_str().unwrap_or("スマホ")).await,
            "pc_stop" => {
                self.stop().await;
                json!({ "ok": true })
            }
            "pc_pair" => match self.pair(a["code"].as_str().unwrap_or(""), a["name"].as_str().unwrap_or("スマホ")).await {
                Ok(name) => json!({ "ok": true, "name": name }),
                Err(e) => bad(e),
            },
            "pc_forget" => {
                self.stop().await;
                self.store.lock().unwrap().pc = None;
                self.keep().map_or_else(bad, |_| json!({ "ok": true }))
            }
            "pc_network" => {
                let link = self.now.lock().unwrap().link.clone();
                if let Some(l) = link {
                    l.network_changed().await;
                }
                json!({ "ok": true })
            }
            _ => match self.word(cmd, a) {
                Some(w) => json!({ "ok": self.now.lock().unwrap().say(w) }),
                None => bad(format!("{cmd}?")),
            },
        }
    }

    fn word(&self, cmd: &str, a: &Value) -> Option<Word> {
        let list = || a["queue"].as_array().into_iter().flatten().map(|t| js_item_to_track(t, "")).collect::<Vec<_>>();
        let index = || a["index"].as_u64().map(|i| i as usize);
        let edition = || self.now.lock().unwrap().shown.unwrap_or(0);
        Some(match cmd {
            "pc_play" => Word::Ask(Command::Play),
            "pc_pause" => Word::Ask(Command::Pause),
            "pc_skip" => Word::Ask(Command::Next),
            "pc_back" => Word::Ask(Command::Previous),
            "pc_seek" => Word::Ask(Command::Seek { position: a["at"].as_f64()? * 1e3 }),
            "pc_volume" => Word::Ask(Command::Volume { to: a["to"].as_f64()? as f32 }),
            "pc_speed" => Word::Ask(Command::Speed { to: a["to"].as_f64()? as f32 }),
            "pc_shuffle" => Word::Ask(Command::Shuffle { on: a["on"] == true }),
            "pc_repeat" => Word::Ask(Command::Repeat { mode: repeat_of(&a["mode"]) }),
            "pc_jump" => Word::Ask(Command::PlayAt { index: index()?, edition: edition() }),
            "pc_add" => Word::Ask(Command::Add { tracks: list(), next: a["next"] == true }),
            "pc_fetch" => Word::Ask(Command::Fetch),
            "pc_taken" => Word::Taken { ok: a["ok"] == true },
            "pc_give" => {
                let (queue, state) = state_of(a);
                Word::Give { queue, state }
            }
            // What this phone plays by itself, so that the computer knows of it.
            "pc_mine" => Word::State(state_of(a).1),
            _ => return None,
        })
    }

    async fn next(&self) -> Value {
        let word = async {
            tokio::select! {
                biased;
                _ = self.over.notified() => None,
                e = async { self.told.lock().await.recv().await } => e,
            }
        };
        let got = timeout(Duration::from_secs(20), word).await;
        got.ok().flatten().unwrap_or_else(|| json!({ "ev": "" }))
    }

    async fn stop(&self) {
        // Whoever still waits belongs to the old connection, and must not take a word of the next.
        self.over.notify_waiters();
        let link = {
            let mut n = self.now.lock().unwrap();
            let turn = n.turn + 1;
            let old = std::mem::replace(&mut *n, Now { turn, ..Default::default() });
            old.link
        };
        if let Some(l) = link {
            let _ = timeout(Duration::from_secs(2), l.close()).await;
        }
    }

    async fn start(&self, name: &str) -> Value {
        let Some(pc) = self.store.lock().unwrap().pc.clone() else {
            return bad("登録されていません");
        };
        let Ok(id) = pc.id.parse::<lunar_link::PeerId>() else {
            return bad("登録が読めません");
        };
        let turn = {
            let mut n = self.now.lock().unwrap();
            if n.link.is_some() {
                return json!({ "ok": true });
            }
            n.turn += 1;
            n.turn
        };
        let how = Options { key: Some(self.key()), name: name.into(), ..Default::default() };
        let (link, mut heard) = match Link::open(how, Arc::new(Shut)).await {
            Ok(l) => l,
            Err(e) => return bad(e),
        };
        let left = {
            let mut n = self.now.lock().unwrap();
            if n.turn == turn {
                let hello = Hello { name: name.into(), purpose: "remote".into(), proof: String::new() };
                n.call = Some(link.call(id, hello, PATIENCE));
                n.link = Some(link.clone());
            }
            n.turn != turn
        };
        if left {
            link.close().await;
            return json!({ "ok": true });
        }
        let (now, tell) = (self.now.clone(), self.tell.clone());
        tokio::spawn(async move {
            while let Some(e) = heard.recv().await {
                let mut n = now.lock().unwrap();
                if n.turn != turn {
                    return;
                }
                let say = match e {
                    Event::Joined { peer, name, .. } => {
                        (n.peer, n.since, n.queue, n.shown) = (Some(peer), 0., None, None);
                        Some(json!({ "ev": "there", "name": name }))
                    }
                    Event::Said { word, .. } => n.hear(word),
                    Event::Lost { .. } | Event::GaveUp { .. } => {
                        n.peer = None;
                        Some(json!({ "ev": "lost" }))
                    }
                    Event::Left { .. } => {
                        n.peer = None;
                        Some(json!({ "ev": "left" }))
                    }
                    Event::Refused { why, .. } => {
                        n.peer = None;
                        Some(json!({ "ev": "refused", "why": why }))
                    }
                };
                if let Some(v) = say {
                    let _ = tell.send(v);
                }
            }
        });
        json!({ "ok": true })
    }

    /// Meets a computer by the code on its screen. Gives its name.
    async fn pair(&self, text: &str, name: &str) -> Result<String, String> {
        let code = Code::read(text).ok_or(NO_CODE)?;
        // Two connections under one key would take the way from each other.
        self.stop().await;
        let keys = tokio::task::spawn_blocking(move || code.keys()).await.map_err(|e| e.to_string())?;
        let how = Options { key: Some(self.key()), name: name.into(), ..Default::default() };
        let (link, mut heard) = Link::open(how, Arc::new(Shut)).await?;
        let hello = Hello { name: name.into(), purpose: "pair".into(), proof: keys.proof.clone() };
        let call = link.call(lunar_link::id_of(&keys.key), hello, Duration::from_secs(25));
        let met = timeout(Duration::from_secs(30), async {
            let mut pc = String::new();
            while let Some(e) = heard.recv().await {
                match e {
                    Event::Joined { name, .. } => pc = name,
                    Event::Said { word: Word::Meet { id }, .. } => return Some(Known { id, name: pc }),
                    Event::Refused { .. } | Event::GaveUp { .. } | Event::Left { .. } => return None,
                    _ => {}
                }
            }
            None
        })
        .await;
        drop(call);
        let _ = timeout(Duration::from_secs(2), link.close()).await;
        let pc = met.ok().flatten().filter(|p| p.id.parse::<lunar_link::PeerId>().is_ok());
        let pc = pc.ok_or("PCが見つかりません。PCの画面のコードがまだ使えるか、確かめてください")?;
        let name = pc.name.clone();
        self.store.lock().unwrap().pc = Some(pc);
        self.keep()?;
        Ok(name)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn song(id: &str) -> Value {
        json!({ "kind": "song", "id": id, "title": id, "artistName": "a", "duration": "1:35", "durationSecs": 95 })
    }

    #[test]
    fn what_was_said_too_early_is_old() {
        let (queue, state) = state_of(&json!({ "queue": [song("dQw4w9WgXcQ"), song("dQw4w9WgXcA")], "auto": ["dQw4w9WgXcA"], "index": 1, "at": 31.0, "playing": true, "repeat": "one" }));
        let mut n = Now { since: 1000., ..Default::default() };
        let queue = Queue { edition: 3, ..queue };
        let st = |at: f64| PlayState { at, edition: 3, ..state.clone() };
        assert!(n.hear(Word::Queue(queue.clone())).is_none());
        assert!(n.hear(Word::State(st(999.))).is_none());
        let v = n.hear(Word::State(st(1001.))).unwrap();
        assert_eq!((v["queue"].as_array().unwrap().len(), v["index"].as_u64(), v["at"].as_f64()), (2, Some(1), Some(31.)));
        assert_eq!(v["auto"], json!(["dQw4w9WgXcA"]));
        assert_eq!((v["repeat"].as_str(), v["seconds"].as_u64()), (Some("one"), Some(95)));
        assert_eq!(v["track"]["id"], "dQw4w9WgXcA");
        assert!(n.hear(Word::State(st(1002.))).unwrap()["queue"].is_null(), "the same queue is told once");
    }

    #[test]
    fn what_is_kept_comes_back() {
        let file = std::env::temp_dir().join(format!("lunar-computer-{}.json", std::process::id()));
        let r = Remote::new(file.clone());
        let key = r.key();
        r.store.lock().unwrap().pc = Some(Known { id: "x".into(), name: "PC".into() });
        r.keep().unwrap();
        let again = Remote::new(file.clone());
        assert_eq!(again.key(), key);
        assert_eq!(again.store.lock().unwrap().pc.as_ref().unwrap().name, "PC");
        std::fs::remove_file(file).unwrap();
    }

    /// The whole meeting, with a made-up computer. Needs the network: `cargo test -- --ignored`.
    #[tokio::test]
    async fn who_waited_before_the_end_hears_nothing_of_the_next_connection() {
        let r = Arc::new(Remote::new(std::env::temp_dir().join("lunar-nobody.json")));
        let old = tokio::spawn({
            let r = r.clone();
            async move { r.next().await }
        });
        tokio::time::sleep(Duration::from_millis(50)).await;
        r.stop().await;
        r.tell.send(json!({ "ev": "there" })).unwrap();
        assert_eq!(r.next().await["ev"], "there");
        assert_eq!(old.await.unwrap()["ev"], "");
    }

    #[tokio::test]
    #[ignore]
    async fn meets_a_computer_by_its_code() {
        struct Door(String);
        impl lunar_link::Gate for Door {
            fn admit<'a>(&'a self, _: lunar_link::PeerId, h: &'a Hello) -> lunar_link::Verdict<'a> {
                let ok = h.proof == self.0;
                Box::pin(async move { ok.then_some(()).ok_or("no".into()) })
            }
        }
        let code = Code::new();
        let keys = code.keys();
        let lasting = lunar_link::id_of(&lunar_link::new_key()).to_string();
        let how = Options { key: Some(keys.key), name: "デスク".into(), listen: true, ..Default::default() };
        let (link, mut heard) = Link::open(how, Arc::new(Door(keys.proof.clone()))).await.unwrap();
        assert!(link.reachable(Duration::from_secs(15)).await);
        let id = lasting.clone();
        tokio::spawn(async move {
            while let Some(e) = heard.recv().await {
                if let Event::Joined { peer, .. } = e {
                    peer.say(&Word::Meet { id: id.clone() });
                    tokio::time::sleep(Duration::from_secs(5)).await;
                }
            }
        });
        let file = std::env::temp_dir().join(format!("lunar-meets-{}.json", std::process::id()));
        let r = Remote::new(file.clone());
        assert_eq!(r.pair(&code.shown(), "Xperia").await, Ok("デスク".into()));
        assert_eq!(r.store.lock().unwrap().pc.as_ref().unwrap().id, lasting);
        std::fs::remove_file(file).unwrap();
    }
}
