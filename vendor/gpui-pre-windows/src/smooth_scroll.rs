use std::time::{Duration, Instant};

const WHEEL_DURATION: Duration = Duration::from_millis(120);

/// Signed line deltas for a single window's vertical wheel gesture.
#[derive(Debug, Default)]
pub(crate) struct SmoothScroll {
    started: Option<Instant>,
    distance: f32,
    sampled: f32,
    due: f32,
}

impl SmoothScroll {
    /// The immediate sample lets a discrete wheel action consume the notch
    /// before the platform dispatches the remaining distance on frame ticks.
    pub(crate) fn begin(&mut self, lines: f32, animate: bool, now: Instant) -> f32 {
        if !animate || lines == 0.0 {
            self.clear();
            return lines;
        }
        let first = lines * 0.125;
        let remaining = lines - first;
        if self.is_active() && self.distance.signum() == lines.signum() {
            // Keep the movement already owed to the next frame. Restarting from
            // the last painted position would stall on inputs faster than vsync.
            self.due = self.advance(now);
            self.distance = self.distance - self.sampled + remaining;
        } else {
            self.distance = remaining;
            self.due = 0.0;
        }
        self.started = Some(now);
        self.sampled = 0.0;
        first
    }

    pub(crate) fn advance(&mut self, now: Instant) -> f32 {
        let Some(started) = self.started else {
            return 0.0;
        };
        let elapsed = now.saturating_duration_since(started);
        let position = if elapsed >= WHEEL_DURATION {
            self.started = None;
            self.distance
        } else {
            let t = elapsed.as_secs_f32() / WHEEL_DURATION.as_secs_f32();
            self.distance * t * (2.0 - t)
        };
        let delta = std::mem::take(&mut self.due) + (position - self.sampled);
        self.sampled = position;
        delta
    }

    pub(crate) fn is_active(&self) -> bool {
        self.started.is_some()
    }

    pub(crate) fn finish(&mut self) -> f32 {
        let remaining = if self.is_active() {
            self.due + (self.distance - self.sampled)
        } else {
            0.0
        };
        self.clear();
        remaining
    }

    pub(crate) fn clear(&mut self) {
        *self = Self::default();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wheel_distance_includes_the_immediate_sample_and_unsmoothed_input_cancels_the_tail() {
        let start = Instant::now();
        let mut scroll = SmoothScroll::default();
        let first = scroll.begin(3.0, true, start);
        assert!(first > 0.0 && first < 3.0);
        assert_eq!(first + scroll.advance(start + WHEEL_DURATION), 3.0);
        scroll.begin(3.0, true, start);
        assert_eq!(scroll.begin(-3.0, false, start), -3.0);
        assert!(!scroll.is_active());
    }

    #[test]
    fn a_notch_eases_out_and_settles_at_the_requested_distance() {
        let start = Instant::now();
        let mut scroll = SmoothScroll::default();
        let mut total = scroll.begin(3.0, true, start);
        let mut previous = 3.0;
        for millis in [30, 60, 90, 120] {
            let delta = scroll.advance(start + Duration::from_millis(millis));
            assert!(delta > 0.0 && delta < previous);
            total += delta;
            previous = delta;
        }
        assert_eq!(total, 3.0);
        assert!(!scroll.is_active());
        assert_eq!(scroll.advance(start + Duration::from_secs(1)), 0.0);
    }

    #[test]
    fn inputs_between_frames_preserve_motion_and_accumulate_every_notch() {
        let start = Instant::now();
        let mut scroll = SmoothScroll::default();
        let mut immediate = 0.0;
        for millis in [0, 5, 10, 15] {
            immediate += scroll.begin(-3.0, true, start + Duration::from_millis(millis));
        }
        let first = scroll.advance(start + Duration::from_millis(15));
        assert!(first < 0.0 && first > -12.0);
        let last = scroll.advance(start + Duration::from_secs(1));
        assert!((immediate + first + last + 12.0).abs() < 0.00001);
        assert!(!scroll.is_active());
    }

    #[test]
    fn reversing_discards_the_previous_direction_and_clear_stops_pending_frames() {
        let start = Instant::now();
        let mut scroll = SmoothScroll::default();
        scroll.begin(3.0, true, start);
        scroll.begin(3.0, true, start + Duration::from_millis(10));
        let first = scroll.begin(-1.0, true, start + Duration::from_millis(20));
        assert_eq!(
            first + scroll.advance(start + Duration::from_millis(140)),
            -1.0
        );
        scroll.begin(1.0, true, start + Duration::from_millis(150));
        scroll.clear();
        assert!(!scroll.is_active());
        assert_eq!(scroll.advance(start + Duration::from_millis(200)), 0.0);
    }

    #[test]
    fn leaving_the_target_settles_the_remainder_once() {
        let start = Instant::now();
        let mut scroll = SmoothScroll::default();
        let first = scroll.begin(3.0, true, start);
        let frame = scroll.advance(start + Duration::from_millis(31));
        assert!((first + frame + scroll.finish() - 3.0).abs() < 0.00001);
        assert_eq!(scroll.finish(), 0.0);
    }
}
