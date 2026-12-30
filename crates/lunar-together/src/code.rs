//! A short code of digits in place of the invitation: easy to type and to say aloud.
//!
//! No server of ours keeps it. Both sides make the same key pair out of the code. The one who
//! invites answers under that key for as long as the invitation is good, and hands the invitation
//! to whoever knows the code; the caller finds that key through the same free servers that lead the
//! way to everyone. What the code opens is only the way to the door: nobody comes in before the
//! person agrees, and refusing someone ends the invitation and its code.
//!
//! Whoever wants to stumble into a lounge has to try 10^8 codes, each at 64 MB of memory and some
//! hundred milliseconds, and to ask the servers for each. The day goes into the key, so that
//! nothing of it can be worked out once and for all.
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use lunar_link::{Address, Event, Gate, Hello, Link, Options, PeerId, Shut, Verdict, Ways};
use tokio::sync::oneshot;

use crate::door::GOOD_FOR;
use crate::Invite;

const LONG: usize = 8;
/// What such a call says it is for.
const PURPOSE: &str = "together/code";
const DAY: u64 = 86_400;
/// How far the clocks of the two may be apart around midnight.
const APART: u64 = 600;
/// How long someone is looked for under a code.
const LOOK: Duration = Duration::from_secs(25);

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Code(String);

struct Keys {
    key: [u8; 32],
    proof: String,
}

impl Code {
    pub fn new() -> Self {
        let mut b = [0u8; 16];
        getrandom::fill(&mut b).expect("random numbers");
        // Of 128 bits the last digits are as good as equally likely.
        let n = u128::from_le_bytes(b) % 10u128.pow(LONG as u32);
        Self(format!("{n:0LONG$}"))
    }

    /// Finds a code in what was typed or pasted: alone or in a message. Full-width digits, and a
    /// space or a dash between the digits, do not matter.
    pub fn read(text: &str) -> Option<Self> {
        let (mut run, mut gap) = (String::new(), 0);
        for c in text.chars().chain(['\n']) {
            let c = match c {
                '０'..='９' => (b'0' + (c as u32 - '０' as u32) as u8) as char,
                c => c,
            };
            match c {
                '0'..='9' => {
                    run.push(c);
                    gap = 0;
                }
                ' ' | '\u{3000}' | '-' | '－' | 'ー' | '−' if gap == 0 && !run.is_empty() => {
                    gap = 1
                }
                _ => {
                    if run.len() == LONG {
                        return Some(Self(run));
                    }
                    run.clear();
                    gap = 0;
                }
            }
        }
        None
    }

    /// In two halves, to be read out.
    pub fn shown(&self) -> String {
        format!("{} {}", &self.0[..LONG / 2], &self.0[LONG / 2..])
    }

    /// Slow on purpose.
    fn keys(&self, day: u64) -> Keys {
        let how = argon2::Params::new(64 << 10, 3, 1, Some(64)).expect("parameters");
        let mut out = [0u8; 64];
        argon2::Argon2::new(argon2::Algorithm::Argon2id, argon2::Version::V0x13, how)
            .hash_password_into(
                self.0.as_bytes(),
                format!("lunar lounge code 1 {day}").as_bytes(),
                &mut out,
            )
            .expect("lengths that fit");
        let (key, proof) = out.split_at(32);
        Keys {
            key: key.try_into().expect("32"),
            proof: proof.iter().map(|b| format!("{b:02x}")).collect(),
        }
    }

    async fn keys_of(&self, day: u64) -> Keys {
        let code = self.clone();
        tokio::task::spawn_blocking(move || code.keys(day))
            .await
            .expect("no panic")
    }

    /// The invitation that is given out under this code.
    async fn find(&self, ways: Ways, near: Option<Address>) -> Result<Invite, &'static str> {
        const NOBODY: &str =
            "このコードの相手が見つかりません。数字を確かめるか、新しいコードをもらってください";
        let how = Options {
            ways,
            ..Default::default()
        };
        let (link, mut heard) = Link::open(how, Arc::new(Shut))
            .await
            .map_err(|_| "準備ができませんでした")?;
        let mut calls = vec![];
        for day in days(seconds()) {
            let k = self.keys_of(day).await;
            let to = near
                .clone()
                .unwrap_or_else(|| lunar_link::id_of(&k.key).into());
            let hello = Hello {
                name: String::new(),
                purpose: PURPOSE.into(),
                proof: k.proof,
            };
            calls.push(link.call(to, hello, LOOK));
        }
        let mut left = calls.len();
        let found = loop {
            match heard.recv().await {
                Some(Event::Joined { name, .. }) => break Invite::read(&name),
                Some(Event::GaveUp { .. } | Event::Refused { .. }) => left -= 1,
                Some(_) => {}
                None => break None,
            }
            if left == 0 {
                break None;
            }
        };
        drop(calls);
        link.close().await;
        found.ok_or(NOBODY)
    }
}

impl Default for Code {
    fn default() -> Self {
        Self::new()
    }
}

fn seconds() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

/// The days on which a code that is still good may have been made.
fn days(now: u64) -> Vec<u64> {
    let first = now.saturating_sub(GOOD_FOR.as_secs() + APART) / DAY;
    (first..=(now + APART) / DAY).rev().collect()
}

/// Lets in who knows the code, to hear the invitation and go.
struct Knows(String);
impl Gate for Knows {
    fn admit<'a>(&'a self, _: PeerId, hello: &'a Hello) -> Verdict<'a> {
        Box::pin(async move {
            let (a, b) = (self.0.as_bytes(), hello.proof.as_bytes());
            let same = a.len() == b.len() && a.iter().zip(b).fold(0, |d, (a, b)| d | (a ^ b)) == 0;
            if hello.purpose == PURPOSE && same {
                Ok(())
            } else {
                Err("code".into())
            }
        })
    }
}

/// Gives out an invitation under a code, until it is dropped or the invitation is too old.
#[derive(Debug)]
pub struct Sign {
    pub code: Code,
    pub invite: Invite,
    #[cfg(test)]
    at: Address,
    _stop: oneshot::Sender<()>,
}

impl Sign {
    pub async fn put_up(invite: Invite, ways: Ways) -> Result<Self, String> {
        let code = Code::new();
        let k = code.keys_of(seconds() / DAY).await;
        let how = Options {
            key: Some(k.key),
            // The answer to whoever comes in is the name, and all they came for.
            name: invite.to_string(),
            ways,
            listen: true,
        };
        let (link, mut heard) = Link::open(how, Arc::new(Knows(k.proof))).await?;
        if ways != Ways::Near && !link.reachable(Duration::from_secs(12)).await {
            link.close().await;
            return Err("offline".into());
        }
        #[cfg(test)]
        let at = link.address();
        let (stop, mut stopped) = oneshot::channel::<()>();
        tokio::spawn(async move {
            let end = tokio::time::sleep(GOOD_FOR);
            tokio::pin!(end);
            loop {
                tokio::select! {
                    _ = &mut end => break,
                    _ = &mut stopped => break,
                    e = heard.recv() => match e {
                        // They have the invitation and go by themselves. Nobody stays.
                        Some(Event::Joined { peer, .. }) => {
                            tokio::spawn(async move {
                                tokio::time::sleep(Duration::from_secs(5)).await;
                                peer.leave();
                            });
                        }
                        Some(_) => {}
                        None => break,
                    },
                }
            }
            link.close().await;
        });
        Ok(Self {
            code,
            invite,
            #[cfg(test)]
            at,
            _stop: stop,
        })
    }

    /// What is sent to the friends.
    pub fn message(&self) -> String {
        format!(
            "Lunar Loungeの招待コード\n{}\n1時間使えます。Lunarの検索欄の右のアイコンから参加できます。",
            self.code.shown()
        )
    }
}

/// What someone typed or pasted to come in: the code, or the long invitation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Ticket {
    Long(Invite),
    Short(Code),
}

impl Ticket {
    pub fn read(text: &str) -> Option<Self> {
        Invite::read(text)
            .map(Self::Long)
            .or_else(|| Code::read(text).map(Self::Short))
    }

    /// The same for words that may be anything, as in the search: eight digits alone are no code.
    pub fn found(words: &str) -> Option<Self> {
        let named = words.to_lowercase().contains("lunar lounge");
        Self::read(words).filter(|t| named || matches!(t, Self::Long(_)))
    }

    /// Looks up a code, which takes a moment. `Err` says why not, for the person.
    pub async fn invite(&self, ways: Ways) -> Result<Invite, &'static str> {
        match self {
            Self::Long(i) => Ok(*i),
            Self::Short(c) => c.find(ways, None).await,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn invite() -> Invite {
        Invite::new(lunar_link::id_of(&lunar_link::new_key()))
    }

    #[test]
    fn a_code_is_found_however_it_is_written() {
        let c = Code("01234567".into());
        for text in [
            "01234567",
            "0123 4567",
            " 0123-4567 ",
            "０１２３　４５６７",
            "Lunar Loungeの招待コード\n0123 4567\n1時間使えます。",
            "コードは0123 4567です",
        ] {
            assert_eq!(Code::read(text), Some(c.clone()), "{text}");
        }
        for text in ["", "0123456", "012345678", "0123\n4567", "0123  4567", "あ"] {
            assert_eq!(Code::read(text), None, "{text}");
        }
        assert_eq!(Code::read(&c.shown()), Some(c));
        assert!((0..50).all(|_| Code::new().0.len() == LONG));
    }

    #[test]
    fn a_search_for_digits_is_no_invitation() {
        assert_eq!(Ticket::found("1234 5678"), None);
        assert!(matches!(
            Ticket::found("lunar loungeの招待コード 1234 5678"),
            Some(Ticket::Short(_))
        ));
        let i = invite();
        assert_eq!(Ticket::found(&i.to_string()), Some(Ticket::Long(i)));
    }

    #[test]
    fn around_midnight_both_days_are_tried() {
        let noon = 20_000 * DAY + DAY / 2;
        assert_eq!(days(noon), [20_000]);
        assert_eq!(days(20_000 * DAY + 60), [20_000, 19_999]);
        assert_eq!(days(20_001 * DAY - 60), [20_001, 20_000]);
        let c = Code::new();
        let (a, b) = (c.keys(1), c.keys(1));
        assert!(a.key == b.key && a.proof == b.proof);
        assert!(a.key != c.keys(2).key && a.key != Code::new().keys(1).key);
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn the_code_leads_to_the_invitation_and_a_wrong_one_does_not() {
        let i = invite();
        let sign = Sign::put_up(i, Ways::Near).await.unwrap();
        for _ in 0..2 {
            let got = sign.code.find(Ways::Near, Some(sign.at.clone())).await;
            assert_eq!(got, Ok(i));
        }
        let wrong = Code::new().find(Ways::Near, Some(sign.at.clone())).await;
        assert!(wrong.is_err());
    }

    /// Through the real servers, as between two homes: `cargo test -- --ignored`.
    #[tokio::test(flavor = "multi_thread")]
    #[ignore = "needs the internet"]
    async fn the_code_is_found_through_the_servers() {
        for ways in [Ways::Any, Ways::Hidden] {
            let i = invite();
            let t = std::time::Instant::now();
            let sign = Sign::put_up(i, ways).await.unwrap();
            println!("{ways:?}: up after {:?}", t.elapsed());
            let t = std::time::Instant::now();
            assert_eq!(sign.code.find(ways, None).await, Ok(i));
            println!("{ways:?}: found after {:?}", t.elapsed());
            let code = sign.code.clone();
            drop(sign);
            tokio::time::sleep(Duration::from_secs(1)).await;
            assert!(code.find(ways, None).await.is_err());
        }
    }
}
