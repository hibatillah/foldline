//! Pointer handling shared by the volume and brightness level bars: what a press, drag or release means.

use std::time::{Duration, Instant};

use crate::{gfx::Rect, page::PointerEvent, ui};

/// Tracks whether a drag on a level bar is in progress and turns pointer events into what the activity should do.
#[derive(Default)]
pub struct LevelPointer {
    is_dragging: bool,
}

/// What an activity does after one pointer event on its level bar.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LevelStep {
    /// The new level, 0..1 and not stepped; `None` when the event does not set one.
    pub level: Option<f32>,
    /// The drag ended (release or lost capture): write the final value now.
    pub is_final: bool,
    /// Re-arm the flash, so the bar stays while the pointer is on it and ends a fresh duration after it leaves.
    pub keeps_bar_visible: bool,
}

impl LevelStep {
    const NOTHING: Self = Self { level: None, is_final: false, keeps_bar_visible: false };

    fn setting(level: f32, is_final: bool) -> Self {
        Self { level: Some(level), is_final, keeps_bar_visible: true }
    }
}

impl LevelPointer {
    pub fn is_dragging(&self) -> bool {
        self.is_dragging
    }

    pub fn on_pointer(&mut self, event: PointerEvent, area: Rect) -> LevelStep {
        match event {
            PointerEvent::Pressed(point) => {
                self.is_dragging = true;
                LevelStep::setting(ui::level_at(area, point.x), false)
            }
            PointerEvent::Moved(point) if self.is_dragging => LevelStep::setting(ui::level_at(area, point.x), false),
            PointerEvent::Released(point) if self.is_dragging => {
                self.is_dragging = false;
                LevelStep::setting(ui::level_at(area, point.x), true)
            }
            PointerEvent::CaptureLost if self.is_dragging => {
                self.is_dragging = false;
                LevelStep { level: None, is_final: true, keeps_bar_visible: true }
            }
            PointerEvent::Moved(_) | PointerEvent::Released(_) | PointerEvent::Left => {
                LevelStep { level: None, is_final: false, keeps_bar_visible: true }
            }
            PointerEvent::CaptureLost | PointerEvent::SecondaryReleased(_) | PointerEvent::Scrolled { .. } => {
                LevelStep::NOTHING
            }
        }
    }
}

/// A level change from outside collapses the open notch so the bar shows; the pinned case is the host's to refuse.
pub fn closes_open_notch(is_open: bool, level_changed: bool) -> bool {
    is_open && level_changed
}

/// Spaces slow writes (the power plan) apart while a drag goes on.
pub struct WriteThrottle {
    interval: Duration,
    last_write: Option<Instant>,
}

impl WriteThrottle {
    pub const fn new(interval: Duration) -> Self {
        Self { interval, last_write: None }
    }

    /// How long until a write may happen; zero means now.
    pub fn wait(&self, now: Instant) -> Duration {
        let Some(last_write) = self.last_write else { return Duration::ZERO };
        self.interval.saturating_sub(now.saturating_duration_since(last_write))
    }

    pub fn record_write(&mut self, now: Instant) {
        self.last_write = Some(now);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gfx::Point;

    fn area() -> Rect {
        Rect::new(0.0, 0.0, ui::LEVEL_WIDTH, 32.0)
    }

    /// A pointer on the bar at `level`, found from two probes since the bar is linear between its ends.
    fn at(level: f32) -> Point {
        let (near, far) = (50.0, 60.0);
        let (near_level, far_level) = (ui::level_at(area(), near), ui::level_at(area(), far));
        assert!(0.0 < near_level && far_level < 1.0, "the probes must be on the bar");
        let x = near + (level - near_level) * (far - near) / (far_level - near_level);
        Point::new(x, 16.0)
    }

    #[test]
    fn pressing_on_the_bar_sets_the_level_at_that_point_at_once() {
        let mut pointer = LevelPointer::default();
        let step = pointer.on_pointer(PointerEvent::Pressed(at(0.51)), area());
        assert!((step.level.unwrap() - 0.51).abs() < 1e-4);
        assert!(pointer.is_dragging());
        assert!(step.keeps_bar_visible && !step.is_final);
    }

    #[test]
    fn dragging_gives_unstepped_levels() {
        let mut pointer = LevelPointer::default();
        pointer.on_pointer(PointerEvent::Pressed(at(0.2)), area());
        let first = pointer.on_pointer(PointerEvent::Moved(at(0.51)), area()).level.unwrap();
        let second = pointer.on_pointer(PointerEvent::Moved(at(0.37)), area()).level.unwrap();
        assert!((first - 0.51).abs() < 1e-4);
        assert!((second - 0.37).abs() < 1e-4);
    }

    #[test]
    fn dragging_far_outside_the_bar_clamps_to_the_ends() {
        let mut pointer = LevelPointer::default();
        pointer.on_pointer(PointerEvent::Pressed(at(0.5)), area());
        assert_eq!(pointer.on_pointer(PointerEvent::Moved(Point::new(-300.0, 200.0)), area()).level, Some(0.0));
        assert_eq!(pointer.on_pointer(PointerEvent::Moved(Point::new(900.0, -80.0)), area()).level, Some(1.0));
    }

    #[test]
    fn every_move_press_release_and_leave_re_arms_the_flash() {
        let mut pointer = LevelPointer::default();
        assert!(pointer.on_pointer(PointerEvent::Moved(at(0.4)), area()).keeps_bar_visible);
        assert!(pointer.on_pointer(PointerEvent::Pressed(at(0.4)), area()).keeps_bar_visible);
        assert!(pointer.on_pointer(PointerEvent::Moved(at(0.6)), area()).keeps_bar_visible);
        assert!(pointer.on_pointer(PointerEvent::Released(at(0.6)), area()).keeps_bar_visible);
        assert!(pointer.on_pointer(PointerEvent::Left, area()).keeps_bar_visible);
    }

    #[test]
    fn hovering_without_a_press_changes_no_level() {
        let mut pointer = LevelPointer::default();
        let step = pointer.on_pointer(PointerEvent::Moved(at(0.9)), area());
        assert_eq!(step.level, None);
        assert!(!pointer.is_dragging());
    }

    #[test]
    fn releasing_sets_the_final_level_and_ends_the_drag() {
        let mut pointer = LevelPointer::default();
        pointer.on_pointer(PointerEvent::Pressed(at(0.3)), area());
        let step = pointer.on_pointer(PointerEvent::Released(at(0.8)), area());
        assert!(step.is_final);
        assert!((step.level.unwrap() - 0.8).abs() < 1e-4);
        assert!(!pointer.is_dragging());
    }

    #[test]
    fn losing_the_capture_ends_the_drag_and_asks_for_the_final_write() {
        let mut pointer = LevelPointer::default();
        pointer.on_pointer(PointerEvent::Pressed(at(0.3)), area());
        let step = pointer.on_pointer(PointerEvent::CaptureLost, area());
        assert!(step.is_final);
        assert_eq!(step.level, None);
        assert!(!pointer.is_dragging());
    }

    #[test]
    fn a_lost_capture_without_a_drag_does_nothing() {
        let mut pointer = LevelPointer::default();
        assert_eq!(pointer.on_pointer(PointerEvent::CaptureLost, area()), LevelStep::NOTHING);
    }

    #[test]
    fn a_level_change_closes_the_notch_only_while_it_is_open() {
        assert!(closes_open_notch(true, true));
        assert!(!closes_open_notch(false, true));
        assert!(!closes_open_notch(true, false));
    }

    #[test]
    fn writes_are_spaced_by_the_interval_and_the_first_is_immediate() {
        let start = Instant::now();
        let mut throttle = WriteThrottle::new(Duration::from_millis(80));
        assert_eq!(throttle.wait(start), Duration::ZERO);
        throttle.record_write(start);
        assert_eq!(throttle.wait(start + Duration::from_millis(30)), Duration::from_millis(50));
        assert_eq!(throttle.wait(start + Duration::from_millis(80)), Duration::ZERO);
        assert_eq!(throttle.wait(start + Duration::from_millis(500)), Duration::ZERO);
    }
}
