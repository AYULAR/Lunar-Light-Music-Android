//! The code that joins a phone to a computer: eight letters, shown as a picture or typed.
//!
//! Both sides make the same key pair out of the code. The computer answers under that key for two
//! minutes, so the phone finds it by the code alone, and only someone with the code can answer. The
//! phone shows the proof, so only someone with the code gets in. What the two remember afterwards
//! are their own lasting keys; the code is good for nothing any more.
//!
//! The public half of the key can be seen by whoever runs the servers that lead the way. Finding
//! the code from it means trying 6.5 * 10^11 codes at 64 MB and some hundred milliseconds each.
use std::time::Duration;

/// How long a code is good for.
pub const GOOD_FOR: Duration = Duration::from_secs(120);
/// Without letters that are taken for others: no I, L, O, U, 0 or 1.
const LETTERS: &[u8] = b"ABCDEFGHJKMNPQRSTVWXYZ23456789";
const LONG: usize = 8;
/// What the picture says before the code. Opens the app when the phone's camera reads it.
const LINK: &str = "lunarlight://pair/";

#[derive(Clone, PartialEq, Eq)]
pub struct Code(String);

/// What both sides make of a code.
#[derive(Clone, PartialEq, Eq)]
pub struct Keys {
    /// The secret key the computer answers with for the time being.
    pub key: [u8; 32],
    /// What the phone says to be let in.
    pub proof: String,
}

impl Code {
    pub fn new() -> Self {
        let mut out = String::new();
        while out.len() < LONG {
            let mut b = [0u8; 16];
            getrandom::fill(&mut b).expect("random numbers");
            // Every letter as likely as the others: what is left over at the top is thrown away.
            let most = 256 / LETTERS.len() * LETTERS.len();
            let fit = b.iter().filter(|b| (**b as usize) < most);
            out.extend(fit.map(|b| LETTERS[*b as usize % LETTERS.len()] as char));
        }
        out.truncate(LONG);
        Self(out)
    }

    /// Reads what was typed or what the picture says. Small letters, spaces and dashes do not
    /// matter, nor full-width letters, which a Japanese keyboard likes to give.
    pub fn read(text: &str) -> Option<Self> {
        let text = text.trim();
        let text = text.strip_prefix(LINK).unwrap_or(text);
        let mut out = String::new();
        for c in text.chars() {
            let c = match c {
                '\u{ff01}'..='\u{ff5e}' => char::from_u32(c as u32 - 0xfee0)?,
                c => c,
            };
            match c.to_ascii_uppercase() {
                ' ' | '\u{3000}' | '-' | 'ー' | '−' => {}
                c if c.is_ascii() && LETTERS.contains(&(c as u8)) => out.push(c),
                _ => return None,
            }
        }
        (out.len() == LONG).then_some(Self(out))
    }

    /// In two halves, to be read out.
    pub fn shown(&self) -> String {
        format!("{} {}", &self.0[..LONG / 2], &self.0[LONG / 2..])
    }

    /// What the picture holds.
    pub fn link(&self) -> String {
        format!("{LINK}{}", self.0)
    }

    /// Slow on purpose; not for the thread that draws.
    pub fn keys(&self) -> Keys {
        let how = argon2::Params::new(64 << 10, 3, 1, Some(64)).expect("parameters");
        let mut out = [0u8; 64];
        argon2::Argon2::new(argon2::Algorithm::Argon2id, argon2::Version::V0x13, how)
            .hash_password_into(self.0.as_bytes(), b"lunar light pair 1", &mut out)
            .expect("lengths that fit");
        let (key, proof) = out.split_at(32);
        Keys {
            key: key.try_into().expect("32"),
            proof: proof.iter().map(|b| format!("{b:02x}")).collect(),
        }
    }
}

impl Default for Code {
    fn default() -> Self {
        Self::new()
    }
}

impl Keys {
    /// Compares without telling by the time it takes how much was right.
    pub fn proven_by(&self, proof: &str) -> bool {
        let (a, b) = (self.proof.as_bytes(), proof.as_bytes());
        a.len() == b.len() && a.iter().zip(b).fold(0, |all, (x, y)| all | (x ^ y)) == 0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_code_comes_back_however_it_is_written() {
        let c = Code::new();
        assert_eq!(c.0.len(), LONG);
        for text in [
            c.shown(),
            c.link(),
            c.0.to_lowercase(),
            format!(" {}-{} ", &c.0[..4], &c.0[4..]),
            c.0.chars()
                .map(|c| char::from_u32(c as u32 + 0xfee0).unwrap())
                .collect(),
        ] {
            assert!(Code::read(&text) == Some(c.clone()), "{text}");
        }
    }

    #[test]
    fn what_is_no_code_is_refused() {
        for text in [
            "",
            "ABCD",
            "ABCD EFG0",
            "ABCD EFGHJ",
            "https://example.com/ABCDEFGH",
            "あいうえおかきく",
        ] {
            assert!(Code::read(text).is_none(), "{text}");
        }
    }

    #[test]
    fn both_sides_make_the_same_keys_and_another_code_makes_others() {
        let c = Code::read("ABCDEFGH").unwrap();
        let (a, b) = (c.keys(), Code::read("abcd efgh").unwrap().keys());
        assert!(a == b && a.proven_by(&b.proof));
        let other = Code::read("ABCDEFGJ").unwrap().keys();
        assert!(a.key != other.key && !a.proven_by(&other.proof) && !a.proven_by(""));
        assert_ne!(a.key.as_slice(), a.proof.as_bytes());
    }

    #[test]
    fn codes_differ() {
        let all: std::collections::HashSet<_> = (0..200).map(|_| Code::new().0).collect();
        assert_eq!(all.len(), 200);
    }
}
