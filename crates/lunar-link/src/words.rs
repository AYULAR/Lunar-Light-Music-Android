//! What the two say to each other, as JSON. A word that a version does not know is passed over,
//! and a new field needs a default, so that a phone and a computer of different versions get along.
use llm_core::{RepeatMode, Track};
use serde::{Deserialize, Serialize};

fn one() -> f32 {
    1.
}

/// The first thing the one who calls says.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Hello {
    /// Chosen by the caller, so it proves nothing.
    pub name: String,
    /// What the call is for, such as "remote" or "together".
    pub purpose: String,
    /// What shows that the caller was let in on it: the key of an invitation or of a pairing.
    #[serde(default)]
    pub proof: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(crate) enum Answer {
    Welcome { name: String },
    Refused { why: String },
}

/// What plays, and where in the song it was at a moment of the sender's clock.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PlayState {
    pub track: Option<Track>,
    pub playing: bool,
    /// Milliseconds into the song at `at`.
    pub position: f64,
    /// When that was, by the clock of the one who says it (`lunar_link::now`).
    pub at: f64,
    #[serde(default = "one")]
    pub speed: f32,
    #[serde(default = "one")]
    pub volume: f32,
    #[serde(default)]
    pub shuffle: bool,
    #[serde(default)]
    pub repeat: RepeatMode,
    /// Where in the queue it is, and which edition of the queue that counts in.
    #[serde(default)]
    pub index: Option<usize>,
    #[serde(default)]
    pub edition: u64,
}

impl PlayState {
    /// Where the song is once the sender's clock shows `then` (`Peer::their_now`).
    pub fn position_at(&self, then: f64) -> f64 {
        let gone = if self.playing {
            (then - self.at).max(0.) * self.speed as f64
        } else {
            0.
        };
        let end = self
            .track
            .as_ref()
            .and_then(|t| t.duration_secs)
            .map_or(f64::MAX, |s| (s + 1) as f64 * 1e3);
        (self.position + gone).min(end)
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Queue {
    /// Counts up with every change of the queue.
    pub edition: u64,
    pub tracks: Vec<Track>,
    /// The songs of `tracks` that nobody chose by hand.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub auto: Vec<String>,
}

/// Someone who listens along.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Person {
    /// Stays the same while they are together. 0 is the one who invited.
    pub n: u8,
    pub name: String,
    /// `false` while the connection is broken.
    pub here: bool,
}

/// Who listens together, and what is agreed.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Room {
    pub people: Vec<Person>,
    /// The number of the one who is told this.
    pub you: u8,
    /// What those who came may do: steer the playback, add songs, move and remove them.
    pub play: bool,
    pub add: bool,
    pub arrange: bool,
    /// The songs go round between those who added them.
    #[serde(default)]
    pub turns: bool,
    /// Who added each song of this edition of the queue.
    #[serde(default)]
    pub by: Vec<u8>,
    #[serde(default)]
    pub edition: u64,
}

/// Something the other one asks for. The one who plays does it and tells the new state.
///
/// Where a command names a place in the queue it also says which edition it saw. For another
/// edition it must not be carried out: the place may hold another song by now.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "do", rename_all = "snake_case")]
pub enum Command {
    Play,
    Pause,
    Next,
    Previous,
    Seek {
        position: f64,
    },
    Volume {
        to: f32,
    },
    Speed {
        to: f32,
    },
    Shuffle {
        on: bool,
    },
    Repeat {
        mode: RepeatMode,
    },
    PlayAt {
        index: usize,
        edition: u64,
    },
    Add {
        tracks: Vec<Track>,
        next: bool,
    },
    Move {
        from: usize,
        to: usize,
        edition: u64,
    },
    Remove {
        index: usize,
        edition: u64,
    },
    /// Asks for the playback itself; `Word::Give` is the answer.
    Fetch,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "say", rename_all = "snake_case")]
pub enum Word {
    State(PlayState),
    Queue(Queue),
    Ask(Command),
    /// Hands the playback over: the other one plays on from here. The giver goes on playing until
    /// `Taken` comes, so that a song never stops because something went wrong on the way.
    Give {
        queue: Queue,
        state: PlayState,
    },
    Taken {
        ok: bool,
    },
    /// The id to call from now on, for a first meeting that ran under a key made only for it.
    Meet {
        id: String,
    },
    Room(Room),
}
