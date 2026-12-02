//! Pause rules: when an output draws, and with which frame limit.

use std::num::NonZeroU32;
use std::time::{Duration, Instant};

/// What a run does on battery power.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OnBattery {
    /// Draw as on mains power.
    Draw,
    /// Draw nothing.
    Pause,
    /// Draw with this frame limit when it is below the normal one.
    Limit(NonZeroU32),
}

/// The pause rules of a run.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rules {
    /// The frame limit in frames per second.
    pub fps: NonZeroU32,
    /// An output draws nothing while it is covered.
    pub pause_covered: bool,
    /// The rule for battery power.
    pub on_battery: OnBattery,
}

impl Rules {
    /// The frame limit of an output, or `None` while the output is paused.
    #[must_use]
    pub fn limit(&self, covered: bool, on_battery: bool) -> Option<NonZeroU32> {
        if covered && self.pause_covered {
            return None;
        }
        match self.on_battery {
            OnBattery::Pause if on_battery => None,
            OnBattery::Limit(limit) if on_battery => Some(limit.min(self.fps)),
            _ => Some(self.fps),
        }
    }
}

/// The paused time of one output.
#[derive(Debug, Clone, Copy, Default)]
pub struct Paused {
    since: Option<Instant>,
    total: Duration,
}

impl Paused {
    /// Records at `now` whether the output is paused.
    pub fn set(&mut self, paused: bool, now: Instant) {
        match (paused, self.since) {
            (true, None) => self.since = Some(now),
            (false, Some(since)) => {
                self.total += now - since;
                self.since = None;
            }
            _ => {}
        }
    }

    /// Whether the output is paused.
    #[must_use]
    pub fn is_paused(&self) -> bool {
        self.since.is_some()
    }

    /// The paused time until `now`.
    #[must_use]
    pub fn total(&self, now: Instant) -> Duration {
        self.total + self.since.map_or(Duration::ZERO, |since| now - since)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fps(rate: u32) -> NonZeroU32 {
        NonZeroU32::new(rate).unwrap()
    }

    fn rules(pause_covered: bool, on_battery: OnBattery) -> Rules {
        Rules {
            fps: fps(60),
            pause_covered,
            on_battery,
        }
    }

    #[test]
    fn an_output_draws_at_the_frame_limit_with_no_reason_to_pause() {
        for on_battery in [OnBattery::Draw, OnBattery::Pause, OnBattery::Limit(fps(30))] {
            assert_eq!(rules(true, on_battery).limit(false, false), Some(fps(60)));
        }
    }

    #[test]
    fn a_covered_output_pauses_only_when_the_rule_is_on() {
        assert_eq!(rules(true, OnBattery::Draw).limit(true, false), None);
        assert_eq!(
            rules(false, OnBattery::Draw).limit(true, false),
            Some(fps(60))
        );
    }

    #[test]
    fn battery_power_follows_its_rule() {
        assert_eq!(
            rules(true, OnBattery::Draw).limit(false, true),
            Some(fps(60))
        );
        assert_eq!(rules(true, OnBattery::Pause).limit(false, true), None);
        assert_eq!(
            rules(true, OnBattery::Limit(fps(30))).limit(false, true),
            Some(fps(30))
        );
    }

    #[test]
    fn a_battery_limit_is_never_above_the_frame_limit() {
        assert_eq!(
            rules(true, OnBattery::Limit(fps(144))).limit(false, true),
            Some(fps(60))
        );
    }

    #[test]
    fn a_covered_output_pauses_also_with_a_battery_limit() {
        assert_eq!(
            rules(true, OnBattery::Limit(fps(30))).limit(true, true),
            None
        );
    }

    #[test]
    fn paused_time_adds_up_over_two_pauses() {
        let start = Instant::now();
        let at = |seconds| start + Duration::from_secs(seconds);
        let mut paused = Paused::default();
        paused.set(false, at(0));
        assert!(!paused.is_paused());
        paused.set(true, at(1));
        paused.set(true, at(2));
        paused.set(false, at(4));
        paused.set(true, at(10));
        paused.set(false, at(15));
        assert!(!paused.is_paused());
        assert_eq!(paused.total(at(20)), Duration::from_secs(8));
    }

    #[test]
    fn paused_time_counts_a_pause_that_is_still_open() {
        let start = Instant::now();
        let mut paused = Paused::default();
        paused.set(true, start);
        assert!(paused.is_paused());
        assert_eq!(
            paused.total(start + Duration::from_secs(3)),
            Duration::from_secs(3)
        );
    }
}
