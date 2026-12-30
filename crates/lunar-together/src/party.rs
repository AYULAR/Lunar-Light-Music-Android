//! What the one who invites keeps: who is there, who added which song, and what is agreed.
use std::collections::{HashMap, VecDeque};

use llm_core::Track;
use lunar_link::{PeerId, Person, Room};

use crate::{fair_order, shown_name, Rights};

#[derive(Debug)]
struct Seat {
    who: PeerId,
    person: Person,
}

#[derive(Debug, Default)]
pub struct Party {
    name: String,
    seats: Vec<Seat>,
    pub rights: Rights,
    /// The songs go round between those who added them.
    pub turns: bool,
    /// The songs of the queue, and who added each.
    by: Vec<(String, u8)>,
}

impl Party {
    pub fn new(name: &str) -> Self {
        Self {
            name: shown_name(name),
            turns: true,
            ..Default::default()
        }
    }

    /// Someone came in, or came back. Says whether it is the first time.
    pub fn came(&mut self, who: PeerId, name: &str) -> bool {
        if let Some(s) = self.seats.iter_mut().find(|s| s.who == who) {
            (s.person.name, s.person.here) = (shown_name(name), true);
            return false;
        }
        let taken = |n: &u8| {
            self.seats.iter().any(|s| s.person.n == *n) || self.by.iter().any(|b| b.1 == *n)
        };
        let n = (1..u8::MAX).find(|n| !taken(n)).unwrap_or(u8::MAX);
        self.seats.push(Seat {
            who,
            person: Person {
                n,
                name: shown_name(name),
                here: true,
            },
        });
        true
    }

    /// The connection broke.
    pub fn lost(&mut self, who: PeerId) {
        if let Some(s) = self.seats.iter_mut().find(|s| s.who == who) {
            s.person.here = false;
        }
    }

    /// Left, or was sent away. The songs stay.
    pub fn left(&mut self, who: PeerId) -> Option<Person> {
        let i = self.seats.iter().position(|s| s.who == who)?;
        Some(self.seats.remove(i).person)
    }

    pub fn number(&self, who: PeerId) -> Option<u8> {
        self.seats.iter().find(|s| s.who == who).map(|s| s.person.n)
    }

    pub fn who(&self, n: u8) -> Option<PeerId> {
        self.seats.iter().find(|s| s.person.n == n).map(|s| s.who)
    }

    /// The queue looks like this now. What was not in it before was added by `adder`.
    pub fn queue_is(&mut self, now: &[Track], adder: u8) {
        let mut old: HashMap<String, VecDeque<u8>> = HashMap::new();
        for (id, n) in self.by.drain(..) {
            old.entry(id).or_default().push_back(n);
        }
        self.by = now
            .iter()
            .map(|t| {
                (
                    t.id.clone(),
                    old.get_mut(&t.id)
                        .and_then(VecDeque::pop_front)
                        .unwrap_or(adder),
                )
            })
            .collect();
    }

    /// Where each song behind the one that plays belongs, so that they go round: the place each
    /// one has now, in the new order. `None` when nothing has to move.
    pub fn round(&self, playing: Option<usize>) -> Option<Vec<usize>> {
        let first = playing.map_or(0, |i| i + 1);
        let ahead: Vec<u8> = self.by.get(first..)?.iter().map(|b| b.1).collect();
        let last = playing.and_then(|i| self.by.get(i)).map(|b| b.1);
        let order = fair_order(&ahead, last.as_ref());
        let moved = self.turns && order.iter().enumerate().any(|(i, o)| i != *o);
        moved.then(|| {
            (0..first)
                .chain(order.into_iter().map(|o| o + first))
                .collect()
        })
    }

    /// The songs were put in this order.
    pub fn arranged(&mut self, order: &[usize]) {
        self.by = order
            .iter()
            .filter_map(|i| self.by.get(*i).cloned())
            .collect();
    }

    pub fn room(&self, you: u8, edition: u64) -> Room {
        let me = Person {
            n: 0,
            name: self.name.clone(),
            here: true,
        };
        Room {
            people: std::iter::once(me)
                .chain(self.seats.iter().map(|s| s.person.clone()))
                .collect(),
            you,
            play: self.rights.play,
            add: self.rights.add,
            arrange: self.rights.arrange,
            turns: self.turns,
            by: self.by.iter().map(|b| b.1).collect(),
            edition,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn songs(ids: &str) -> Vec<Track> {
        ids.chars()
            .map(|c| Track {
                id: c.into(),
                title: c.into(),
                artists: vec![],
                artist_id: None,
                album: None,
                album_id: None,
                duration_secs: None,
                thumbnail_url: None,
            })
            .collect()
    }
    fn someone() -> PeerId {
        lunar_link::id_of(&lunar_link::new_key())
    }
    fn by(p: &Party) -> Vec<u8> {
        p.room(0, 1).by
    }

    #[test]
    fn numbers_stay_and_are_not_mixed_up() {
        let mut p = Party::new("A");
        let (a, b, c) = (someone(), someone(), someone());
        assert!(p.came(a, "ミナト") && p.came(b, "ハル"));
        p.queue_is(&songs("x"), 1);
        p.lost(a);
        assert!(!p.room(0, 1).people[1].here);
        assert!(!p.came(a, "ミナト"));
        assert_eq!((p.number(a), p.number(b)), (Some(1), Some(2)));
        p.left(a);
        assert!(p.came(c, "リオ"));
        assert_eq!(p.number(c), Some(3), "1 still has a song in the queue");
        assert_eq!((p.who(3), p.who(1)), (Some(c), None));
        assert_eq!(
            p.room(3, 1).people.iter().map(|p| p.n).collect::<Vec<_>>(),
            [0, 2, 3]
        );
    }

    #[test]
    fn songs_keep_who_added_them() {
        let mut p = Party::new("A");
        p.queue_is(&songs("abc"), 0);
        p.queue_is(&songs("abcab"), 1);
        assert_eq!(by(&p), [0, 0, 0, 1, 1]);
        // Moved and removed.
        p.queue_is(&songs("cab"), 2);
        assert_eq!(by(&p), [0, 0, 0]);
        p.queue_is(&songs("cadb"), 2);
        assert_eq!(by(&p), [0, 0, 2, 0]);
    }

    #[test]
    fn what_was_played_stays_and_the_rest_goes_round() {
        let mut p = Party::new("A");
        p.queue_is(&songs("abcd"), 0);
        assert_eq!(p.round(Some(0)), None, "one alone");
        p.queue_is(&songs("abcdef"), 1);
        let order = p.round(Some(1)).unwrap();
        assert_eq!(order, [0, 1, 4, 2, 5, 3]);
        p.arranged(&order);
        assert_eq!(by(&p), [0, 0, 1, 0, 1, 0]);
        assert_eq!(p.round(Some(1)), None);
        p.queue_is(&songs("abcdefgh"), 1);
        p.turns = false;
        assert_eq!(p.round(Some(1)), None);
        assert_eq!(Party::new("A").round(None), None);
    }
}
