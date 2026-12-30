//! Two links on this computer, with no server in between.
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::Duration;

use llm_core::Track;
use lunar_link::*;
use tokio::sync::mpsc::Receiver;
use tokio::time::timeout;

/// Knows one word, and counts who asked.
struct Key(&'static str, AtomicUsize);
impl Gate for Key {
    fn admit<'a>(&'a self, _: PeerId, hello: &'a Hello) -> Verdict<'a> {
        self.1.fetch_add(1, Ordering::SeqCst);
        Box::pin(async move {
            if hello.proof == self.0 {
                Ok(())
            } else {
                Err("wrong key".into())
            }
        })
    }
}
fn key() -> Arc<Key> {
    Arc::new(Key("moon", AtomicUsize::new(0)))
}
fn hello(proof: &str) -> Hello {
    Hello {
        name: "phone".into(),
        purpose: "remote".into(),
        proof: proof.into(),
    }
}
async fn open(
    name: &str,
    listen: bool,
    key: Option<[u8; 32]>,
    gate: Arc<dyn Gate>,
) -> (Link, Receiver<Event>) {
    Link::open(
        Options {
            key,
            name: name.into(),
            ways: Ways::Near,
            listen,
        },
        gate,
    )
    .await
    .unwrap()
}
async fn next(r: &mut Receiver<Event>) -> Event {
    timeout(Duration::from_secs(30), r.recv())
        .await
        .expect("nothing came")
        .expect("closed")
}
async fn joined(r: &mut Receiver<Event>) -> Peer {
    match next(r).await {
        Event::Joined { peer, .. } => peer,
        e => panic!("{e:?}"),
    }
}
fn song(n: usize) -> Track {
    Track {
        id: format!("id{n}"),
        title: "月明かりのメモ".into(),
        artists: vec!["Lunar Demo".into()],
        artist_id: None,
        album: None,
        album_id: None,
        duration_secs: Some(95),
        thumbnail_url: None,
    }
}
fn state() -> PlayState {
    PlayState {
        track: Some(song(0)),
        playing: true,
        position: 31_000.,
        at: now(),
        speed: 1.,
        volume: 0.8,
        shuffle: false,
        repeat: Default::default(),
        index: Some(0),
        edition: 3,
    }
}
const LONG: Duration = Duration::from_secs(20);

#[tokio::test(flavor = "multi_thread")]
async fn words_go_both_ways_and_in_order() {
    let (pc, mut at_pc) = open("computer", true, None, key()).await;
    let secret = new_key();
    let (phone, mut at_phone) = open("phone", false, Some(secret), Arc::new(Shut)).await;
    assert_eq!(id_of(&secret), phone.id());
    let _call = phone.call(pc.address(), hello("moon"), LONG);
    let to_phone = match next(&mut at_pc).await {
        Event::Joined {
            peer,
            name,
            purpose,
        } => {
            assert_eq!(
                (peer.id, name.as_str(), purpose.as_str()),
                (phone.id(), "phone", "remote")
            );
            peer
        }
        e => panic!("{e:?}"),
    };
    let to_pc = joined(&mut at_phone).await;

    let queue = Queue {
        edition: 3,
        tracks: (0..500).map(song).collect(),
        auto: vec!["s1".into(), "s2".into()],
    };
    // A round moment: a number with many digits may change in its last one on the way.
    let give = Word::Give {
        queue,
        state: PlayState {
            at: 5_000.5,
            ..state()
        },
    };
    assert!(to_phone.say(&give) && to_phone.say(&Word::State(state())));
    assert!(matches!(next(&mut at_phone).await, Event::Said { word, .. } if word == give));
    assert!(matches!(
        next(&mut at_phone).await,
        Event::Said {
            word: Word::State(_),
            ..
        }
    ));

    for c in [
        Command::Pause,
        Command::Seek { position: 5. },
        Command::Volume { to: 0.5 },
        Command::Fetch,
    ] {
        assert!(to_pc.say(&Word::Ask(c.clone())));
        assert!(matches!(next(&mut at_pc).await, Event::Said { word: Word::Ask(x), .. } if x == c));
    }

    tokio::time::sleep(Duration::from_millis(600)).await;
    // The same program, so both clocks are one.
    let off = to_pc.their_now().unwrap() - now();
    assert!(off.abs() < 5., "off by {off} ms");
    assert_eq!(to_pc.route(), Some(Route::Direct));

    to_pc.leave();
    assert!(matches!(next(&mut at_pc).await, Event::Left { who } if who == phone.id()));
    assert!(matches!(next(&mut at_phone).await, Event::Left { .. }));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_wrong_key_stays_outside() {
    let gate = key();
    let (pc, mut at_pc) = open("computer", true, None, gate.clone()).await;
    let (phone, mut at_phone) = open("phone", false, None, Arc::new(Shut)).await;
    let _call = phone.call(pc.address(), hello("sun"), LONG);
    assert!(matches!(next(&mut at_phone).await, Event::Refused { why, .. } if why == "wrong key"));
    assert!(
        timeout(Duration::from_millis(500), at_pc.recv())
            .await
            .is_err(),
        "the computer must not hear of it"
    );
    assert_eq!(gate.1.load(Ordering::SeqCst), 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn closing_is_leaving() {
    let (pc, mut at_pc) = open("computer", true, None, key()).await;
    let (phone, mut at_phone) = open("phone", false, None, Arc::new(Shut)).await;
    let _call = phone.call(pc.address(), hello("moon"), LONG);
    joined(&mut at_pc).await;
    joined(&mut at_phone).await;
    pc.close().await;
    assert!(matches!(next(&mut at_phone).await, Event::Left { .. }));
}

#[tokio::test(flavor = "multi_thread")]
async fn the_same_phone_twice_counts_once() {
    let own = new_key();
    let (pc, mut at_pc) = open("computer", true, None, key()).await;
    let (a, mut at_a) = open("phone", false, Some(own), Arc::new(Shut)).await;
    let _one = a.call(pc.address(), hello("moon"), LONG);
    joined(&mut at_pc).await;
    joined(&mut at_a).await;
    let (b, mut at_b) = open("phone", false, Some(own), Arc::new(Shut)).await;
    let _two = b.call(pc.address(), hello("moon"), LONG);
    joined(&mut at_b).await;
    assert_eq!(joined(&mut at_pc).await.id, a.id());
    assert!(
        timeout(Duration::from_millis(800), at_pc.recv())
            .await
            .is_err(),
        "no loss for a connection that was replaced"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn nobody_there_is_given_up() {
    let (gone, _r) = open("computer", true, None, key()).await;
    let to = gone.address();
    gone.close().await;
    let (phone, mut at_phone) = open("phone", false, None, Arc::new(Shut)).await;
    let _call = phone.call(to, hello("moon"), Duration::from_secs(3));
    assert!(matches!(next(&mut at_phone).await, Event::GaveUp { .. }));
}

#[test]
fn the_place_goes_on_with_the_clock() {
    let s = PlayState {
        at: 1000.,
        ..state()
    };
    assert_eq!(s.position_at(1500.), 31_500.);
    assert_eq!(s.position_at(900.), 31_000.);
    assert_eq!(
        PlayState {
            speed: 1.5,
            ..s.clone()
        }
        .position_at(2000.),
        32_500.
    );
    assert_eq!(
        PlayState {
            playing: false,
            ..s.clone()
        }
        .position_at(9000.),
        31_000.
    );
    assert_eq!(s.position_at(1e9), 96_000.);
}

#[test]
fn an_older_version_understands() {
    let s =
        r#"{"say":"state","track":null,"playing":false,"position":0.0,"at":1.0,"colour":"new"}"#;
    assert!(
        matches!(serde_json::from_str(s).unwrap(), Word::State(p) if p.speed == 1. && p.volume == 1.)
    );
    assert_eq!(
        serde_json::to_string(&Word::Meet { id: "k7".into() }).unwrap(),
        r#"{"say":"meet","id":"k7"}"#
    );
    assert_eq!(
        serde_json::to_string(&Word::Ask(Command::PlayAt {
            index: 2,
            edition: 7
        }))
        .unwrap(),
        r#"{"say":"ask","do":"play_at","index":2,"edition":7}"#
    );
}
