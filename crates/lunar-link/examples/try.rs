//! Measures a link between two programs: `try host [hidden]` prints a name, `try guest <name>
//! [hidden]` calls it. The host says the time of day as the place in a song, so that on one
//! computer the guest sees how far off its reckoning is.
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use lunar_link::*;

struct Open;
impl Gate for Open {
    fn admit<'a>(&'a self, _: PeerId, _: &'a Hello) -> Verdict<'a> {
        Box::pin(async { Ok(()) })
    }
}
fn day() -> f64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_secs_f64()
        * 1e3
}

#[tokio::main]
async fn main() -> Result<(), String> {
    let a: Vec<String> = std::env::args().collect();
    let ways = if a.last().is_some_and(|l| l == "hidden") {
        Ways::Hidden
    } else {
        Ways::Any
    };
    let t = Instant::now();
    let host = a.get(1).is_some_and(|m| m == "host");
    let (link, mut events) = Link::open(
        Options {
            ways,
            listen: host,
            name: "try".into(),
            ..Default::default()
        },
        Arc::new(Open),
    )
    .await?;
    let _call = if host {
        println!("{}", link.reachable(Duration::from_secs(15)).await);
        eprintln!("reachable after {:?}", t.elapsed());
        println!("{}", link.id());
        None
    } else {
        let who: PeerId = a[2].parse().map_err(|_| "no such name")?;
        Some(link.call(
            who,
            Hello {
                name: "try".into(),
                purpose: "try".into(),
                proof: String::new(),
            },
            Duration::from_secs(60),
        ))
    };
    let mut there: Option<Peer> = None;
    let mut last: Option<PlayState> = None;
    let mut tick = tokio::time::interval(Duration::from_secs(2));
    loop {
        tokio::select! {
            e = events.recv() => match e {
                Some(Event::Joined { peer, .. }) => { eprintln!("{:?} joined", t.elapsed()); there = Some(peer); }
                Some(Event::Said { word: Word::State(s), .. }) => last = Some(s),
                Some(e) => eprintln!("{:?} {e:?}", t.elapsed()),
                None => return Ok(()),
            },
            _ = tick.tick() => if let Some(p) = &there {
                if host {
                    p.say(&Word::State(PlayState { track: None, playing: true, position: day(), at: now(), speed: 1., volume: 1., shuffle: false, repeat: Default::default(), index: None, edition: 0 }));
                } else if let (Some(s), Some(theirs)) = (&last, p.their_now()) {
                    println!("{:?} {:?}, round trip {:.1} ms, place off by {:.2} ms", t.elapsed(), p.route(), p.round_trip().unwrap_or(0.), s.position_at(theirs) - day());
                }
            }
        }
    }
}
