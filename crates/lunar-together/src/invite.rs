//! An invitation as text, to be sent by any messenger. It holds the id of the one who invites and a
//! key made for this one time, and no IP address.
use lunar_link::PeerId;

const MARK: &str = "lunar-lounge-";
const ABC: &[u8; 32] = b"abcdefghijkmnpqrstuvwxyz23456789";
const LONG: usize = 32 + 16 + 2;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Invite {
    pub host: PeerId,
    pub key: [u8; 16],
}

/// Notices a letter that got lost or changed on the way.
fn sum(b: &[u8]) -> [u8; 2] {
    let h = b.iter().fold(0x811c_9dc5u32, |h, &b| {
        (h ^ b as u32).wrapping_mul(0x0100_0193)
    });
    ((h >> 16) as u16 ^ h as u16).to_be_bytes()
}

impl Invite {
    pub fn new(host: PeerId) -> Self {
        // The secret keys come from the random numbers of the system.
        let key = lunar_link::new_key()[..16].try_into().expect("16 of 32");
        Self { host, key }
    }

    /// The key as the one who comes shows it (`lunar_link::Hello::proof`).
    pub fn proof(&self) -> String {
        self.key.iter().map(|b| format!("{b:02x}")).collect()
    }

    /// Finds the invitation in what was pasted: alone, in a link or in the middle of a message.
    pub fn read(text: &str) -> Option<Self> {
        let low = text.to_ascii_lowercase();
        low.match_indices(MARK)
            .find_map(|(i, _)| Self::decode(&low[i + MARK.len()..]))
    }

    fn decode(s: &str) -> Option<Self> {
        let mut b = Vec::with_capacity(LONG);
        let (mut hold, mut bits) = (0u32, 0);
        for c in s.bytes().take(LONG.div_ceil(5) * 8) {
            hold = hold << 5 | ABC.iter().position(|a| *a == c)? as u32;
            bits += 5;
            if bits >= 8 {
                bits -= 8;
                b.push((hold >> bits) as u8);
                hold &= (1 << bits) - 1;
            }
        }
        if b.len() != LONG || sum(&b[..48]) != b[48..] {
            return None;
        }
        let host = PeerId::from_bytes(b[..32].try_into().ok()?).ok()?;
        Some(Self {
            host,
            key: b[32..48].try_into().ok()?,
        })
    }
}

impl std::fmt::Display for Invite {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let mut b = Vec::with_capacity(LONG);
        b.extend_from_slice(self.host.as_bytes());
        b.extend_from_slice(&self.key);
        b.extend(sum(&b));
        f.write_str(MARK)?;
        for five in b.chunks(5) {
            let n = five.iter().fold(0u64, |n, &x| n << 8 | x as u64);
            for i in (0..8).rev() {
                write!(f, "{}", ABC[(n >> (i * 5) & 31) as usize] as char)?;
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn invite() -> Invite {
        Invite::new(lunar_link::id_of(&lunar_link::new_key()))
    }

    #[test]
    fn it_is_found_wherever_it_stands() {
        let i = invite();
        let t = i.to_string();
        assert_eq!(t.len(), MARK.len() + 80);
        for text in [
            t.clone(),
            t.to_uppercase(),
            format!("一緒に聴こう\n{t}\n1時間だけ使えます"),
            format!("https://example.org/lunar-lounge/#{t}"),
            format!("「{t}」"),
        ] {
            assert_eq!(Invite::read(&text), Some(i), "{text}");
        }
    }

    #[test]
    fn a_broken_one_is_none() {
        let t = invite().to_string();
        assert_eq!(Invite::read(""), None);
        assert_eq!(Invite::read(MARK), None);
        assert_eq!(Invite::read(&t[..t.len() - 1]), None);
        for at in MARK.len()..t.len() {
            let mut b = t.clone().into_bytes();
            b[at] = if b[at] == b'a' { b'b' } else { b'a' };
            assert_eq!(
                Invite::read(std::str::from_utf8(&b).unwrap()),
                None,
                "letter {at}"
            );
        }
        assert_eq!(Invite::read("lunar-lounge-月"), None);
    }
}
