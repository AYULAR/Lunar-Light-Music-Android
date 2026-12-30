//! How far the other one's clock is from ours.
use std::collections::VecDeque;
use std::sync::OnceLock;
use std::time::Instant;

/// Milliseconds of this program's own clock, which nobody sets.
pub fn now() -> f64 {
    static START: OnceLock<Instant> = OnceLock::new();
    START.get_or_init(Instant::now).elapsed().as_secs_f64() * 1e3
}

/// The last answers to "what time is it". An answer is wrong by at most half its round trip, so the
/// quickest one counts.
#[derive(Debug, Default)]
pub(crate) struct Clock {
    seen: VecDeque<(f64, f64)>, // round trip, their clock less ours
}

impl Clock {
    pub fn heard(&mut self, sent: f64, theirs: f64, got: f64) {
        let (trip, off) = (got - sent, theirs - (sent + got) / 2.);
        if !(trip >= 0. && off.is_finite()) {
            return;
        }
        // Further apart than both can be wrong: a clock stood still, as in a computer that slept.
        if self
            .best()
            .is_some_and(|(t, o)| (off - o).abs() > (trip + t) / 2. + 5.)
        {
            self.seen.clear();
        }
        self.seen.push_back((trip, off));
        if self.seen.len() > 8 {
            self.seen.pop_front();
        }
    }
    fn best(&self) -> Option<(f64, f64)> {
        self.seen.iter().copied().min_by(|a, b| a.0.total_cmp(&b.0))
    }
    pub fn off(&self) -> Option<f64> {
        self.best().map(|b| b.1)
    }
    pub fn trip(&self) -> Option<f64> {
        self.best().map(|b| b.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_quickest_answer_counts() {
        let mut c = Clock::default();
        assert_eq!(c.off(), None);
        c.heard(0., 1090., 100.); // came back slowly: seems 1040 ahead
        c.heard(200., 1205., 210.); // 1000 ahead
        c.heard(300., 1390., 400.);
        assert_eq!((c.off(), c.trip()), (Some(1000.), Some(10.)));
    }

    #[test]
    fn a_clock_that_stood_still_is_measured_anew() {
        let mut c = Clock::default();
        c.heard(0., 1005., 10.);
        c.heard(100., 9150., 200.);
        assert_eq!(c.off(), Some(9000.));
    }

    #[test]
    fn nonsense_is_passed_over() {
        let mut c = Clock::default();
        c.heard(0., f64::NAN, 10.);
        c.heard(10., 5., 0.);
        assert_eq!(c.off(), None);
    }
}
