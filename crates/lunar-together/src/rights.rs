//! What those who came may do. The one who invited sets it, and it is checked where the music
//! plays, whatever the other program shows.
use lunar_link::Command;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rights {
    /// Play, pause, seek, the speed, and another song.
    pub play: bool,
    /// Add songs.
    pub add: bool,
    /// Move and remove songs, shuffle and repeat.
    pub arrange: bool,
}

impl Default for Rights {
    fn default() -> Self {
        Self {
            play: true,
            add: true,
            arrange: true,
        }
    }
}

impl Rights {
    pub fn allows(&self, c: &Command) -> bool {
        match c {
            Command::Play | Command::Pause | Command::Next | Command::Previous => self.play,
            Command::Seek { .. } | Command::Speed { .. } | Command::PlayAt { .. } => self.play,
            Command::Add { .. } => self.add,
            Command::Move { .. } | Command::Remove { .. } => self.arrange,
            Command::Shuffle { .. } | Command::Repeat { .. } => self.arrange,
            // Everyone has their own volume, and the playback is not for taking away.
            Command::Volume { .. } | Command::Fetch => false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_right_opens_only_its_own() {
        let all = [
            (Command::Pause, 0),
            (
                Command::PlayAt {
                    index: 1,
                    edition: 1,
                },
                0,
            ),
            (
                Command::Add {
                    tracks: vec![],
                    next: true,
                },
                1,
            ),
            (
                Command::Remove {
                    index: 1,
                    edition: 1,
                },
                2,
            ),
            (Command::Shuffle { on: true }, 2),
            (Command::Volume { to: 0. }, 3),
            (Command::Fetch, 3),
        ];
        for (c, kind) in all {
            assert_eq!(Rights::default().allows(&c), kind < 3, "{c:?}");
            for only in 0..3 {
                let r = Rights {
                    play: only == 0,
                    add: only == 1,
                    arrange: only == 2,
                };
                assert_eq!(r.allows(&c), kind == only, "{c:?} with {r:?}");
            }
        }
    }
}
