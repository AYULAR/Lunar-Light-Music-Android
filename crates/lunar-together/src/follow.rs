//! Stays where the other one is in the song.
use llm_core::Track;
use lunar_link::PlayState;

/// Milliseconds. Below `NEAR` nothing is done; what was begun goes on until `THERE`.
const NEAR: f64 = 100.;
const THERE: f64 = 25.;
/// Further off than this, it jumps instead of catching up.
const FAR: f64 = 1_200.;
/// Right after a song began it may jump already from here: what loading cost is made up at once.
const LATE: f64 = 250.;
/// How much faster or slower it catches up. The pitch goes with it, but so little is not heard.
const CATCH_UP: f32 = 0.005;
/// The same when there is much to make up.
const CATCH_UP_MORE: f32 = 0.01;
const MUCH: f64 = 300.;
/// Time for a song to begin or a jump to be heard, before it is measured again.
const SETTLE: f64 = 1_500.;
/// A song that will not start is asked for again after this.
const AGAIN: f64 = 15_000.;
/// The end of a song is left alone: a jump there would only skip into the next.
const END: f64 = 3_000.;

/// What plays here.
#[derive(Debug, Clone, Copy)]
pub struct Mine<'a> {
    pub id: Option<&'a str>,
    /// Meant to play, also while it still loads.
    pub playing: bool,
    /// Sound is coming out, or would without the pause.
    pub ready: bool,
    /// Cannot be played here: the region, the age, or it is gone.
    pub failed: bool,
    pub position: f64,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Step {
    /// Start this song at this place, in milliseconds.
    Start {
        track: Track,
        position: f64,
        playing: bool,
    },
    Pause,
    Resume,
    Seek {
        position: f64,
    },
    /// Set the speed that was chosen.
    Speed {
        to: f32,
    },
    /// On top of the speed: play a hair faster (above 1) or slower, to catch up.
    Nudge {
        to: f32,
    },
}

/// What is shown about it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Standing {
    /// Still loading, or the other one has nothing on.
    #[default]
    Waiting,
    Same,
    Off,
    /// The song cannot be played here; the next one is waited for.
    Cannot,
}

#[derive(Debug, Default)]
pub struct Follow {
    /// The song last started, and when.
    began: Option<(String, f64)>,
    /// Not measured before this moment.
    rest: f64,
    speed: Option<f32>,
    nudge: f32,
    catching: bool,
    /// The song has begun and was not measured yet.
    fresh: bool,
    pub standing: Standing,
}

impl Follow {
    /// To be called about twice a second and with every word that comes. `now` is our own clock,
    /// `theirs` what the other one's clock shows at that moment.
    pub fn look(&mut self, s: &PlayState, mine: Mine, now: f64, theirs: f64) -> Vec<Step> {
        let Some(track) = &s.track else {
            self.standing = Standing::Waiting;
            return if mine.playing {
                vec![Step::Pause]
            } else {
                vec![]
            };
        };
        let place = s.position_at(theirs).max(0.);
        if mine.id != Some(&track.id) {
            let asked = self
                .began
                .as_ref()
                .is_some_and(|(id, at)| *id == track.id && now - at < AGAIN);
            self.standing = Standing::Waiting;
            return if asked {
                vec![]
            } else {
                self.start(track, place, s, now)
            };
        }
        if mine.failed {
            self.standing = Standing::Cannot;
            return vec![];
        }
        let mut steps = vec![];
        if mine.playing != s.playing {
            steps.push(if s.playing { Step::Resume } else { Step::Pause });
            self.rest = self.rest.max(now + 300.);
        }
        if !mine.ready {
            self.standing = Standing::Waiting;
            // Loading takes as long as it takes; where it ends up is looked at afterwards.
            self.rest = self.rest.max(now + 300.);
            return steps;
        }
        let off = mine.position - place;
        if now >= self.rest {
            let end = track
                .duration_secs
                .map_or(f64::MAX, |d| d as f64 * 1e3 - END);
            self.standing = if off.abs() <= FAR.min(NEAR * 3.) {
                Standing::Same
            } else {
                Standing::Off
            };
            // Paused, there is no catching up.
            let far = if !s.playing {
                NEAR
            } else if self.fresh {
                LATE
            } else {
                FAR
            };
            self.fresh = false;
            if off.abs() > far && (place < end || !s.playing) {
                self.catching = false;
                self.rest = now + SETTLE;
                steps.push(Step::Seek { position: place });
            } else if s.playing {
                self.catching = off.abs() > if self.catching { THERE } else { NEAR };
            } else {
                self.catching = false;
            }
        }
        let by = if !self.catching {
            0.
        } else if off.abs() > MUCH {
            CATCH_UP_MORE
        } else {
            CATCH_UP
        };
        steps.extend(self.at_speed(s.speed));
        steps.extend(self.nudged(1. - by * off.signum() as f32));
        steps
    }

    /// The speed that was chosen.
    pub fn speed(&self) -> Option<f32> {
        self.speed
    }

    /// The connection broke: the song goes on by itself, without catching up.
    pub fn let_go(&mut self) {
        (self.nudge, self.catching) = (1., false);
    }

    /// Another song or a jump that was done by hand here and is on its way to the other one.
    pub fn wait(&mut self, now: f64) {
        self.rest = now + SETTLE;
    }

    fn start(&mut self, track: &Track, place: f64, s: &PlayState, now: f64) -> Vec<Step> {
        self.began = Some((track.id.clone(), now));
        self.rest = now + SETTLE;
        (self.catching, self.fresh) = (false, true);
        let mut steps = vec![Step::Start {
            track: track.clone(),
            position: place,
            playing: s.playing,
        }];
        steps.extend(self.at_speed(s.speed));
        steps.extend(self.nudged(1.));
        steps
    }

    fn nudged(&mut self, to: f32) -> Option<Step> {
        // At the beginning it is 0, which nothing is set to.
        let new = self.nudge != to;
        self.nudge = to;
        new.then_some(Step::Nudge { to })
    }

    fn at_speed(&mut self, to: f32) -> Option<Step> {
        let new = self.speed.is_none_or(|v| (v - to).abs() > 1e-4);
        new.then(|| {
            self.speed = Some(to);
            Step::Speed { to }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const THEIR_CLOCK: f64 = 777_000.; // ahead of ours by this

    fn song(id: &str) -> Track {
        Track {
            id: id.into(),
            title: id.into(),
            artists: vec![],
            artist_id: None,
            album: None,
            album_id: None,
            duration_secs: Some(200),
            thumbnail_url: None,
        }
    }
    fn state(id: &str, position: f64, at: f64) -> PlayState {
        PlayState {
            track: Some(song(id)),
            playing: true,
            position,
            at: at + THEIR_CLOCK,
            speed: 1.,
            volume: 1.,
            shuffle: false,
            repeat: Default::default(),
            index: None,
            edition: 0,
        }
    }

    /// A player that takes a while to load, and does what it is told.
    struct Player {
        id: Option<String>,
        position: f64,
        playing: bool,
        speed: f64,
        nudge: f64,
        loads: f64,
        failed: bool,
        steps: Vec<Step>,
    }
    impl Player {
        fn new() -> Self {
            Self {
                id: None,
                position: 0.,
                playing: false,
                speed: 1.,
                nudge: 1.,
                loads: 0.,
                failed: false,
                steps: vec![],
            }
        }
        fn run(&mut self, f: &mut Follow, s: &PlayState, from: f64, to: f64) {
            let mut now = from;
            while now < to {
                let mine = Mine {
                    id: self.id.as_deref(),
                    playing: self.playing,
                    ready: self.loads <= 0.,
                    failed: self.failed,
                    position: self.position,
                };
                for step in f.look(s, mine, now, now + THEIR_CLOCK) {
                    match &step {
                        Step::Start {
                            track,
                            position,
                            playing,
                        } => {
                            (self.id, self.position, self.playing, self.loads) =
                                (Some(track.id.clone()), *position, *playing, 1_200.);
                        }
                        Step::Pause => self.playing = false,
                        Step::Resume => self.playing = true,
                        Step::Seek { position } => self.position = *position,
                        Step::Speed { to } => self.speed = *to as f64,
                        Step::Nudge { to } => self.nudge = *to as f64,
                    }
                    self.steps.push(step);
                }
                if self.loads > 0. {
                    self.loads -= 500.;
                } else if self.playing {
                    self.position += 500. * self.speed * self.nudge;
                }
                now += 500.;
            }
        }
        fn count(&self, f: fn(&Step) -> bool) -> usize {
            self.steps.iter().filter(|s| f(s)).count()
        }
    }
    fn off(p: &Player, s: &PlayState, now: f64) -> f64 {
        p.position - s.position_at(now + THEIR_CLOCK)
    }

    #[test]
    fn it_joins_in_the_middle_and_catches_up() {
        let (mut f, mut p) = (Follow::default(), Player::new());
        let s = state("a", 30_000., 0.);
        p.run(&mut f, &s, 0., 90_000.);
        assert!(
            off(&p, &s, 90_000.).abs() < NEAR,
            "{}",
            off(&p, &s, 90_000.)
        );
        assert_eq!(p.count(|s| matches!(s, Step::Start { .. })), 1);
        assert!(p.count(|s| matches!(s, Step::Seek { .. })) <= 1);
        assert_eq!((f.standing, p.speed, p.nudge), (Standing::Same, 1., 1.));
    }

    #[test]
    fn far_off_it_jumps_once() {
        let (mut f, mut p) = (Follow::default(), Player::new());
        p.run(&mut f, &state("a", 0., 0.), 0., 60_000.);
        p.steps.clear();
        let s = state("a", 120_000., 60_000.);
        p.run(&mut f, &s, 60_000., 70_000.);
        assert_eq!(p.count(|s| matches!(s, Step::Seek { .. })), 1);
        assert!(off(&p, &s, 70_000.).abs() < NEAR);
    }

    #[test]
    fn pause_and_resume_at_the_same_place() {
        let (mut f, mut p) = (Follow::default(), Player::new());
        p.run(&mut f, &state("a", 0., 0.), 0., 60_000.);
        let still = PlayState {
            playing: false,
            ..state("a", 60_400., 60_000.)
        };
        p.run(&mut f, &still, 60_000., 65_000.);
        assert!(!p.playing);
        assert!((p.position - 60_400.).abs() < 1., "{}", p.position);
        let s = state("a", 60_400., 65_000.);
        p.run(&mut f, &s, 65_000., 70_000.);
        assert!(p.playing && off(&p, &s, 70_000.).abs() < NEAR);
    }

    #[test]
    fn the_chosen_speed_is_kept() {
        let (mut f, mut p) = (Follow::default(), Player::new());
        let s = PlayState {
            speed: 1.25,
            ..state("a", 0., 0.)
        };
        p.run(&mut f, &s, 0., 90_000.);
        assert_eq!(p.speed, 1.25);
        assert!(off(&p, &s, 90_000.).abs() < NEAR);
    }

    #[test]
    fn a_song_that_cannot_play_waits_for_the_next() {
        let (mut f, mut p) = (Follow::default(), Player::new());
        p.failed = true;
        p.run(&mut f, &state("a", 0., 0.), 0., 60_000.);
        assert_eq!(f.standing, Standing::Cannot);
        assert_eq!(p.count(|s| matches!(s, Step::Start { .. })), 1);
        p.failed = false;
        p.run(&mut f, &state("b", 0., 60_000.), 60_000., 100_000.);
        assert_eq!((p.id.as_deref(), f.standing), (Some("b"), Standing::Same));
    }

    #[test]
    fn nothing_on_is_nothing_here() {
        let (mut f, mut p) = (Follow::default(), Player::new());
        p.run(&mut f, &state("a", 0., 0.), 0., 5_000.);
        p.run(
            &mut f,
            &PlayState {
                track: None,
                ..state("a", 0., 5_000.)
            },
            5_000.,
            8_000.,
        );
        assert!(!p.playing);
        assert_eq!(p.count(|s| *s == Step::Pause), 1);
    }
}
