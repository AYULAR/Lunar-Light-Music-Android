//! Who comes in: those who have the invitation, one by one, if the person agrees to each.
use std::collections::HashSet;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use lunar_link::{Gate, Hello, PeerId, Verdict};
use tokio::sync::{mpsc, oneshot};

use crate::{shown_name, Invite, PURPOSE};

/// How long an invitation is good for.
pub const GOOD_FOR: Duration = Duration::from_secs(3600);
/// How many may be together, with the one who invites.
pub const MOST: usize = 8;

/// Someone stands at the door. Dropping it without an answer refuses.
#[derive(Debug)]
pub struct Asked {
    pub who: PeerId,
    pub name: String,
    answer: oneshot::Sender<bool>,
}

impl Asked {
    pub fn answer(self, yes: bool) {
        let _ = self.answer.send(yes);
    }
    /// The other one stopped waiting.
    pub fn gone(&self) -> bool {
        self.answer.is_closed()
    }
}

#[derive(Debug, Default)]
struct State {
    open: Option<(String, Instant)>,
    /// Someone is asked about right now.
    waits: bool,
    /// Were let in, and may come back when the connection broke.
    guests: HashSet<PeerId>,
    /// Were refused, and are not asked about again.
    refused: HashSet<PeerId>,
}

/// The gate for `lunar_link::Link::open`.
#[derive(Debug)]
pub struct Door {
    state: Arc<Mutex<State>>,
    ask: mpsc::Sender<Asked>,
}

/// Makes room again when the caller leaves before there was an answer.
struct Place(Arc<Mutex<State>>);
impl Drop for Place {
    fn drop(&mut self) {
        self.0.lock().unwrap().waits = false;
    }
}

fn same(a: &str, b: &str) -> bool {
    a.len() == b.len() && a.bytes().zip(b.bytes()).fold(0, |d, (a, b)| d | (a ^ b)) == 0
}

impl Door {
    /// The receiver hears who wants to come in.
    pub fn new() -> (Arc<Self>, mpsc::Receiver<Asked>) {
        let (ask, asked) = mpsc::channel(1);
        (
            Arc::new(Self {
                state: Arc::default(),
                ask,
            }),
            asked,
        )
    }

    /// From now on only this invitation counts. Those who are in stay.
    pub fn invite(&self, i: &Invite) {
        self.invite_until(i, Instant::now() + GOOD_FOR);
    }
    fn invite_until(&self, i: &Invite, end: Instant) {
        let mut s = self.state.lock().unwrap();
        s.open = Some((i.proof(), end));
        s.refused.clear();
    }

    /// Nobody comes in any more, not even those who were here.
    pub fn shut(&self) {
        let mut s = self.state.lock().unwrap();
        s.open = None;
        s.guests.clear();
    }

    /// Someone left for good, or is sent away: there is room for another.
    pub fn leave(&self, who: PeerId, for_good: bool) {
        let mut s = self.state.lock().unwrap();
        s.guests.remove(&who);
        if for_good {
            s.refused.insert(who);
        }
    }

    /// How long the invitation is good for.
    pub fn left(&self) -> Option<Duration> {
        let s = self.state.lock().unwrap();
        s.open
            .as_ref()
            .and_then(|(_, end)| end.checked_duration_since(Instant::now()))
    }
}

impl Gate for Door {
    fn admit<'a>(&'a self, who: PeerId, hello: &'a Hello) -> Verdict<'a> {
        Box::pin(async move {
            let no = |why: &str| Err(why.to_string());
            if hello.purpose != PURPOSE {
                return no("purpose");
            }
            let _place = {
                let mut s = self.state.lock().unwrap();
                if s.guests.contains(&who) {
                    return Ok(());
                }
                match &s.open {
                    Some((key, end)) if same(key, &hello.proof) => {
                        if *end <= Instant::now() {
                            return no("old");
                        }
                    }
                    _ => return no("invitation"),
                }
                if s.refused.contains(&who) {
                    return no("refused");
                }
                if s.guests.len() + 1 >= MOST {
                    return no("full");
                }
                if s.waits {
                    return no("busy");
                }
                s.waits = true;
                Place(self.state.clone())
            };
            let (answer, heard) = oneshot::channel();
            let asked = Asked {
                who,
                name: shown_name(&hello.name),
                answer,
            };
            if self.ask.send(asked).await.is_err() {
                return no("closed");
            }
            let yes = heard.await.unwrap_or(false);
            let mut s = self.state.lock().unwrap();
            // A new invitation, or none, while the person thought about it.
            if !s.open.as_ref().is_some_and(|(k, _)| same(k, &hello.proof)) {
                return no("invitation");
            }
            if !yes {
                s.refused.insert(who);
                // A stranger got hold of it, and could come again as someone else.
                s.open = None;
                return no("refused");
            }
            s.guests.insert(who);
            Ok(())
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use lunar_link::{id_of, new_key};

    fn hello(i: &Invite) -> Hello {
        Hello {
            name: "ミナト\u{202e}\n".into(),
            purpose: PURPOSE.into(),
            proof: i.proof(),
        }
    }
    fn who() -> PeerId {
        id_of(&new_key())
    }

    async fn come(
        door: &Door,
        asked: &mut mpsc::Receiver<Asked>,
        who: PeerId,
        h: &Hello,
        yes: bool,
    ) -> Result<(), String> {
        tokio::join!(door.admit(who, h), async {
            asked.recv().await.unwrap().answer(yes)
        })
        .0
    }

    #[tokio::test]
    async fn each_is_asked_about_and_may_come_back() {
        let (door, mut asked) = Door::new();
        let i = Invite::new(who());
        door.invite(&i);
        let (friend, other, h) = (who(), who(), hello(&i));
        let person = async {
            let a = asked.recv().await.unwrap();
            assert_eq!((a.who, a.name.as_str()), (friend, "ミナト"));
            assert_eq!(door.admit(other, &h).await, Err("busy".into()));
            a.answer(true);
        };
        let (came, _) = tokio::join!(door.admit(friend, &h), person);
        assert_eq!(came, Ok(()));
        // Again without a question.
        assert_eq!(door.admit(friend, &h).await, Ok(()));
        assert_eq!(come(&door, &mut asked, other, &h, true).await, Ok(()));
        door.shut();
        assert_eq!(door.admit(friend, &h).await, Err("invitation".into()));
    }

    #[tokio::test]
    async fn a_no_is_not_asked_about_twice() {
        let (door, mut asked) = Door::new();
        let i = Invite::new(who());
        door.invite(&i);
        let (stranger, h) = (who(), hello(&i));
        assert_eq!(
            come(&door, &mut asked, stranger, &h, false).await,
            Err("refused".into())
        );
        // Nor does the stranger get in as someone else: the invitation is over.
        assert_eq!(door.left(), None);
        for w in [stranger, who()] {
            assert_eq!(door.admit(w, &h).await, Err("invitation".into()));
        }
        assert!(asked.try_recv().is_err());
        let new = Invite::new(who());
        door.invite(&new);
        let h = hello(&new);
        assert_eq!(come(&door, &mut asked, who(), &h, true).await, Ok(()));
    }

    #[tokio::test]
    async fn there_is_room_for_eight() {
        let (door, mut asked) = Door::new();
        let i = Invite::new(who());
        door.invite(&i);
        let h = hello(&i);
        let all: Vec<_> = (1..MOST).map(|_| who()).collect();
        for &w in &all {
            assert_eq!(come(&door, &mut asked, w, &h, true).await, Ok(()));
        }
        assert_eq!(door.admit(who(), &h).await, Err("full".into()));
        door.leave(all[0], false);
        assert_eq!(come(&door, &mut asked, who(), &h, true).await, Ok(()));
        door.leave(all[1], true);
        assert_eq!(door.admit(all[1], &h).await, Err("refused".into()));
    }

    #[tokio::test]
    async fn the_wrong_and_the_old_are_never_asked_about() {
        let (door, mut asked) = Door::new();
        let (i, friend) = (Invite::new(who()), who());
        assert_eq!(
            door.admit(friend, &hello(&i)).await,
            Err("invitation".into())
        );
        door.invite(&i);
        assert_eq!(
            door.admit(friend, &hello(&Invite::new(i.host))).await,
            Err("invitation".into())
        );
        assert_eq!(
            door.admit(
                friend,
                &Hello {
                    purpose: "remote".into(),
                    ..hello(&i)
                }
            )
            .await,
            Err("purpose".into())
        );
        door.invite_until(&i, Instant::now());
        assert_eq!(door.admit(friend, &hello(&i)).await, Err("old".into()));
        assert!(asked.try_recv().is_err());
    }

    #[tokio::test]
    async fn one_who_leaves_makes_room() {
        let (door, mut asked) = Door::new();
        let i = Invite::new(who());
        door.invite(&i);
        let h = hello(&i);
        let waited = tokio::time::timeout(Duration::from_millis(20), door.admit(who(), &h)).await;
        assert!(waited.is_err());
        assert!(asked.recv().await.unwrap().gone());
        let (came, _) = tokio::join!(door.admit(who(), &h), async {
            asked.recv().await.unwrap().answer(true)
        });
        assert_eq!(came, Ok(()));
    }

    #[tokio::test]
    async fn a_new_invitation_ends_the_old_one() {
        let (door, mut asked) = Door::new();
        let i = Invite::new(who());
        door.invite(&i);
        let h = hello(&i);
        let person = async {
            let a = asked.recv().await.unwrap();
            door.invite(&Invite::new(i.host));
            a.answer(true);
        };
        let (came, _) = tokio::join!(door.admit(who(), &h), person);
        assert_eq!(came, Err("invitation".into()));
        assert!(door.left().is_some());
    }
}
