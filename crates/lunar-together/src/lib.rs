//! Lunar Lounge: listening to the same place of the same song with friends.
//!
//! The one who invites plays as always and tells what plays. Those who came follow, and ask for
//! changes; each is joined only with the one who invited. Everything here is without a screen and
//! without sound, the same for the computer and the phone.
mod code;
mod door;
mod follow;
mod invite;
mod party;
mod rights;
mod safe;
mod turns;

pub use code::{Code, Sign, Ticket};
pub use door::{Asked, Door, GOOD_FOR, MOST};
pub use follow::{Follow, Mine, Standing, Step};
pub use invite::Invite;
pub use party::Party;
pub use rights::Rights;
pub use safe::{safe_track, LONGEST};
pub use turns::fair_order;

/// What such a call says it is for (`lunar_link::Hello::purpose`).
pub const PURPOSE: &str = "together";

/// A name as it may be shown: the other one chose it.
pub fn shown_name(name: &str) -> String {
    let odd = |c: &char| {
        c.is_control()
            || matches!(c, '\u{200b}'..='\u{200f}' | '\u{2028}'..='\u{202e}' | '\u{2060}'..='\u{206f}' | '\u{feff}')
    };
    let name: String = name.chars().filter(|c| !odd(c)).take(24).collect();
    let name = name.trim();
    if name.is_empty() {
        "友人".into()
    } else {
        name.into()
    }
}
