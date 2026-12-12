use patina_activity_model::views::mini::Rect;
use std::time::{Duration, Instant};

const LEAVE_GRACE: Duration = Duration::from_millis(450);
pub(super) const INPUT_INTERVAL: Duration = Duration::from_millis(150);

const MORPH_DURATION: Duration = Duration::from_millis(180);

pub(super) fn motion_progress(
    target: f32,
    motion: Option<(Instant, f32)>,
    now: Instant,
    reduced: bool,
) -> f32 {
    let Some((start, from)) = motion.filter(|_| !reduced) else {
        return target;
    };
    let step = now.saturating_duration_since(start).as_secs_f32() / MORPH_DURATION.as_secs_f32();
    if target > from {
        (from + step).min(target)
    } else {
        (from - step).max(target)
    }
}

#[derive(Clone, Copy)]
pub(super) struct InputSample {
    pub cursor: Option<(i32, i32)>,
    pub timestamp: Option<u32>,
}

impl InputSample {
    fn changed_since(self, opened: Self) -> bool {
        self.cursor.zip(opened.cursor).is_some_and(|(a, b)| a != b)
            || self
                .timestamp
                .zip(opened.timestamp)
                .is_some_and(|(a, b)| a != b)
    }
}

pub(super) struct OpeningPath {
    origin: Option<(i32, i32)>,
    last: InputSample,
    deadline: Option<Instant>,
}

impl OpeningPath {
    pub fn new(opened: InputSample) -> Self {
        Self {
            origin: opened.cursor,
            last: opened,
            deadline: None,
        }
    }

    pub fn observe(&mut self, input: InputSample, panel: Rect, now: Instant) -> Option<Instant> {
        if input.changed_since(self.last) {
            let toward = match (self.origin, self.last.cursor, input.cursor) {
                (Some(start), Some(prev), Some(pos)) => approaching_panel(start, prev, pos, panel),
                _ => false,
            };
            // Stay open before the first input. Allow a pause while approaching,
            // but never extend the deadline for consecutive moves away.
            self.deadline = Some(if toward {
                now + LEAVE_GRACE * 2
            } else {
                let leave = now + LEAVE_GRACE;
                self.deadline.map_or(leave, |old| old.min(leave))
            });
            self.last = input;
        }
        self.deadline.filter(|&deadline| now >= deadline)
    }
}

fn approaching_panel(
    start: (i32, i32),
    previous: (i32, i32),
    current: (i32, i32),
    panel: Rect,
) -> bool {
    let point = |(x, y): (i32, i32)| [f64::from(x), f64::from(y)];
    let start = point(start);
    let previous = point(previous);
    let current = point(current);
    let min = point((panel.x, panel.y));
    let max = [
        min[0] + f64::from(panel.width),
        min[1] + f64::from(panel.height),
    ];
    let slack = f64::from(panel.width.min(panel.height)) / 32.;

    // Each edge facing the opening point forms a safe triangle. Interpolate
    // its two sides at the cursor, allowing a little drift near the tip.
    for (axis, cross) in [(0, 1), (1, 0)] {
        let edge = start[axis].clamp(min[axis], max[axis]);
        let distance = edge - start[axis];
        if (current[axis] - previous[axis]) * distance <= 0. {
            continue;
        }
        let progress = (current[axis] - start[axis]) / distance;
        let side = |end: f64| start[cross] + progress * (end - start[cross]);
        if (0.0..=1.0).contains(&progress)
            && (side(min[cross]) - slack..=side(max[cross]) + slack).contains(&current[cross])
        {
            return true;
        }
    }
    false
}

#[derive(Clone, Default)]
pub(super) struct Interaction {
    pub expanded: bool,
    pub opening_input: Option<InputSample>,
    pub protected: bool,
    pub leave_deadline: Option<Instant>,
    pub require_leave: bool,
}

impl Interaction {
    pub fn reveal(&mut self) {
        self.expanded = true;
        self.leave_deadline = None;
    }

    pub fn observe_pointer(&mut self, inside: bool, now: Instant) {
        if !inside {
            self.require_leave = false;
        }
        if inside || self.protected {
            self.opening_input = None;
        }
        if self.protected || self.opening_input.is_some() {
            self.leave_deadline = None;
        } else if inside {
            if !self.require_leave {
                self.reveal();
            }
            self.leave_deadline = None;
        } else if self.expanded {
            let deadline = self.leave_deadline.get_or_insert(now + LEAVE_GRACE);
            if now >= *deadline {
                self.expanded = false;
                self.leave_deadline = None;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const OPENED: InputSample = InputSample {
        cursor: Some((100, 300)),
        timestamp: Some(10),
    };
    const PANEL: Rect = Rect {
        x: 500,
        y: 150,
        width: 400,
        height: 300,
    };

    #[test]
    fn slow_approach_keeps_mini_open_across_multiple_leave_deadlines() {
        let now = Instant::now();
        for slope in [-3, 0, 3] {
            let mut path = OpeningPath::new(OPENED);
            for step in 1..50 {
                let input = InputSample {
                    cursor: Some((100 + step * 8, 300 + step * slope)),
                    timestamp: Some(10 + step as u32),
                };
                let at = now + INPUT_INTERVAL * step as u32;
                assert!(path.observe(input, PANEL, at).is_none());
            }
        }
    }

    #[test]
    fn approach_uses_the_facing_edges_on_negative_coordinates_and_at_different_sizes() {
        let left = Rect {
            x: -1920,
            y: 100,
            width: 160,
            height: 120,
        };
        let start = (-1000, 160);
        assert!(approaching_panel(start, start, (-1380, 180), left));
        assert!(!approaching_panel(start, start, (-1380, 260), left));
        let top = Rect {
            x: -700,
            y: -1080,
            width: 600,
            height: 450,
        };
        let start = (-400, 170);
        assert!(approaching_panel(start, start, (-300, -230), top));
        assert!(!approaching_panel(start, start, (-200, -230), top));
        // From below and to the left, either visible edge is a valid target.
        let start = (-1100, 170);
        assert!(approaching_panel(start, start, (-900, -430), top));
        assert!(approaching_panel(start, start, (-650, -230), top));
    }

    #[test]
    fn a_turn_click_or_abandoned_approach_allows_the_normal_leave_grace() {
        let now = Instant::now();
        let halfway = InputSample {
            cursor: Some((300, 300)),
            timestamp: Some(20),
        };
        for cursor in [(280, 300), (320, 430), (300, 300)] {
            let mut path = OpeningPath::new(OPENED);
            assert!(path.observe(halfway, PANEL, now).is_none());
            let input = InputSample {
                cursor: Some(cursor),
                timestamp: Some(21),
            };
            let turn = now + INPUT_INTERVAL;
            assert!(path.observe(input, PANEL, turn).is_none());
            let end = turn + LEAVE_GRACE;
            assert_eq!(path.observe(input, PANEL, end), Some(end));
        }
    }

    #[test]
    fn resuming_after_a_pause_renews_the_deadline_but_stopping_does_not() {
        let mut path = OpeningPath::new(OPENED);
        let now = Instant::now();
        let mut input = InputSample {
            cursor: Some((200, 300)),
            ..OPENED
        };
        assert!(path.observe(input, PANEL, now).is_none());
        assert!(path.observe(input, PANEL, now + LEAVE_GRACE).is_none());
        input.cursor = Some((250, 300));
        let resumed = now + LEAVE_GRACE + INPUT_INTERVAL;
        assert!(path.observe(input, PANEL, resumed).is_none());
        assert!(path.observe(input, PANEL, now + LEAVE_GRACE * 2).is_none());
        let end = resumed + LEAVE_GRACE * 2;
        assert_eq!(path.observe(input, PANEL, end), Some(end));
    }

    #[test]
    fn outside_motion_or_a_stationary_click_ends_the_initial_wait_without_entry() {
        let now = Instant::now();
        for input in [
            InputSample {
                cursor: Some((99, 300)),
                ..OPENED
            },
            InputSample {
                timestamp: Some(11),
                ..OPENED
            },
        ] {
            let mut state = Interaction {
                expanded: true,
                opening_input: Some(OPENED),
                ..Default::default()
            };
            state.observe_pointer(false, now);
            state.observe_pointer(false, now + LEAVE_GRACE * 2);
            assert!(state.expanded && state.leave_deadline.is_none());
            let mut path = OpeningPath::new(state.opening_input.unwrap());
            assert!(path.observe(OPENED, PANEL, now + LEAVE_GRACE * 2).is_none());
            let start = now + LEAVE_GRACE * 3;
            assert!(path.observe(input, PANEL, start).is_none());
            let end = start + LEAVE_GRACE;
            let deadline = path.observe(input, PANEL, end).unwrap();
            state.opening_input = None;
            state.leave_deadline = Some(deadline);
            state.observe_pointer(false, end);
            assert!(!state.expanded);
        }
    }

    #[test]
    fn entry_or_protection_stops_waiting_for_outside_input() {
        let now = Instant::now();
        for protected in [false, true] {
            let mut state = Interaction {
                expanded: true,
                opening_input: Some(OPENED),
                protected,
                ..Default::default()
            };
            state.observe_pointer(!protected, now);
            assert!(state.opening_input.is_none() && state.leave_deadline.is_none());
            state.observe_pointer(!protected, now + LEAVE_GRACE);
            assert!(state.expanded);
            state.protected = false;
            state.observe_pointer(false, now + LEAVE_GRACE * 2);
            state.observe_pointer(false, now + LEAVE_GRACE * 3);
            assert!(!state.expanded);
        }
    }

    #[test]
    fn leave_deadline_starts_over_after_reentry_or_protection() {
        let now = Instant::now();
        let mut state = Interaction::default();
        state.observe_pointer(true, now);
        state.observe_pointer(false, now);
        state.observe_pointer(false, now + LEAVE_GRACE - Duration::from_millis(1));
        assert!(state.expanded);
        state.observe_pointer(true, now + LEAVE_GRACE);
        assert!(state.leave_deadline.is_none());
        state.protected = true;
        state.observe_pointer(false, now + LEAVE_GRACE * 2);
        assert!(state.expanded && state.leave_deadline.is_none());
        state.protected = false;
        state.observe_pointer(false, now + LEAVE_GRACE * 3);
        state.observe_pointer(false, now + LEAVE_GRACE * 4);
        assert!(!state.expanded && state.leave_deadline.is_none());
    }

    #[test]
    fn motion_reverses_from_the_displayed_frame_and_reduced_motion_finishes_immediately() {
        let start = Instant::now();
        let midpoint = start + MORPH_DURATION / 2;
        let half = motion_progress(0., Some((start, 1.)), midpoint, false);
        assert_eq!(half, 0.5);
        assert_eq!(
            motion_progress(1., Some((midpoint, half)), midpoint, false),
            half
        );
        assert_eq!(
            motion_progress(1., Some((midpoint, half)), midpoint + MORPH_DURATION, false),
            1.
        );
        assert_eq!(
            motion_progress(0., Some((midpoint, half)), midpoint, true),
            0.
        );
        assert_eq!(motion_progress(1., None, midpoint, false), 1.);
    }

    #[test]
    fn escape_over_the_handle_requires_leaving_before_hover_reopens() {
        let now = Instant::now();
        let mut state = Interaction {
            require_leave: true,
            ..Default::default()
        };
        state.observe_pointer(true, now);
        assert!(!state.expanded);
        state.observe_pointer(false, now);
        state.observe_pointer(true, now);
        assert!(state.expanded);
    }
}
