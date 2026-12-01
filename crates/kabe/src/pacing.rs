//! Frame limiter based on absolute deadlines.

use std::num::NonZeroU32;
use std::time::{Duration, Instant};

const NANOS_PER_SEC: u128 = 1_000_000_000;

/// Schedules frame start deadlines at a fixed target frame rate.
#[derive(Debug, Clone)]
pub struct Pacer {
    fps: NonZeroU32,
    origin: Option<Instant>,
    frame: u64,
}

impl Pacer {
    /// Creates a pacer for the given target frame rate in frames per second.
    #[must_use]
    pub fn new(fps: NonZeroU32) -> Self {
        Self {
            fps,
            origin: None,
            frame: 0,
        }
    }

    /// Returns the target frame rate in frames per second.
    #[must_use]
    pub fn fps(&self) -> NonZeroU32 {
        self.fps
    }

    /// Returns the next frame start time given `now`, the start time of the current frame.
    pub fn next_deadline(&mut self, now: Instant) -> Instant {
        if let Some(origin) = self.origin
            && let Some(next_frame) = self.frame.checked_add(1)
        {
            let candidate = origin + frame_offset(next_frame, self.fps);
            if candidate > now {
                self.frame = next_frame;
                return candidate;
            }
        }
        // Missed the next deadline by at least one frame; re-anchor to avoid a burst.
        self.origin = Some(now);
        self.frame = 1;
        now + frame_offset(1, self.fps)
    }

    /// Clears the current pacing anchor so the next call starts fresh.
    pub fn reset(&mut self) {
        self.origin = None;
        self.frame = 0;
    }
}

fn frame_offset(frame: u64, fps: NonZeroU32) -> Duration {
    let rate = u64::from(fps.get());
    let secs = frame / rate;
    let rem = u128::from(frame % rate);
    let nanos = (rem * NANOS_PER_SEC) / u128::from(rate);
    Duration::new(secs, nanos as u32)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn average_rate_is_exact_at_30_60_and_144_fps() {
        let start = Instant::now();
        for rate in [30_u32, 60, 144] {
            let fps = NonZeroU32::new(rate).unwrap();
            let mut pacer = Pacer::new(fps);
            assert_eq!(pacer.fps(), fps);

            let seconds = 100_u64;
            let total_frames = seconds * u64::from(rate);
            let mut now = start;
            for _ in 0..total_frames {
                let next = pacer.next_deadline(now);
                assert!(next > now);
                now = next;
            }
            assert_eq!(
                now.duration_since(start),
                Duration::from_secs(seconds),
                "rate {rate}"
            );
        }
    }

    #[test]
    fn a_late_frame_does_not_shift_later_deadlines() {
        let start = Instant::now();
        let fps = NonZeroU32::new(60).unwrap();
        let mut pacer = Pacer::new(fps);

        let d1 = pacer.next_deadline(start);
        assert_eq!(d1, start + frame_offset(1, fps));

        // Frame 1 finishes 5 ms late, still before frame 2's deadline.
        let d2 = pacer.next_deadline(d1 + Duration::from_millis(5));
        assert_eq!(d2, start + frame_offset(2, fps));

        let d3 = pacer.next_deadline(d2);
        assert_eq!(d3, start + frame_offset(3, fps));

        let mut now = d3;
        for _ in 3..60 {
            now = pacer.next_deadline(now);
        }
        assert_eq!(now.duration_since(start), Duration::from_secs(1));
    }

    #[test]
    fn a_long_stall_resumes_without_a_catch_up_burst() {
        let start = Instant::now();
        let fps = NonZeroU32::new(60).unwrap();
        let mut pacer = Pacer::new(fps);

        let d1 = pacer.next_deadline(start);
        let after_stall = d1 + Duration::from_secs(5);
        let d2 = pacer.next_deadline(after_stall);
        assert_eq!(d2, after_stall + frame_offset(1, fps));

        let d3 = pacer.next_deadline(d2);
        assert_eq!(d3, after_stall + frame_offset(2, fps));

        let mut now = d3;
        for _ in 2..60 {
            now = pacer.next_deadline(now);
        }
        assert_eq!(now.duration_since(after_stall), Duration::from_secs(1));
    }

    #[test]
    fn reset_clears_the_previous_anchor() {
        let start = Instant::now();
        let fps = NonZeroU32::new(60).unwrap();
        let mut pacer = Pacer::new(fps);

        let _ = pacer.next_deadline(start);
        pacer.reset();

        let later = start + Duration::from_millis(7);
        assert_eq!(pacer.next_deadline(later), later + frame_offset(1, fps));
    }

    #[test]
    fn slow_17_ms_frames_at_60_fps_run_without_extra_sleep() {
        let start = Instant::now();
        let fps = NonZeroU32::new(60).unwrap();
        let mut pacer = Pacer::new(fps);
        let render_time = Duration::from_millis(17);

        let frames = 600_u32;
        let mut frame_start = start;
        for _ in 0..frames {
            let deadline = pacer.next_deadline(frame_start);
            let frame_end = frame_start + render_time;
            frame_start = frame_end.max(deadline);
        }

        let elapsed = frame_start.duration_since(start);
        assert_eq!(elapsed, render_time * frames);
        let actual_fps = f64::from(frames) / elapsed.as_secs_f64();
        assert!((actual_fps - (1000.0 / 17.0)).abs() < 1e-6);
    }
}
