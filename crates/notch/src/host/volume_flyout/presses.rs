//! Which events of the flyout's thread are key presses. Explorer shows the flyout at the first press only; while it
//! stays up (3 to 9 s) a further press raises no show, but every press, auto-repeat included, re-raises the flyout and
//! that raises `EVENT_OBJECT_REORDER` on its thread. A fresh show raises both within a millisecond.

use std::time::Duration;

/// A show and the reorder that comes with it arrive within this of each other for one press; auto-repeat is ~30 ms
/// apart but repeats the same event, so it is never merged.
const SAME_PRESS: Duration = Duration::from_millis(50);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum FlyoutEvent {
    Shown,
    Reordered,
}

/// Whether `event` is a press of its own, given the last event reported and how long ago it was.
pub(super) fn is_new_press(event: FlyoutEvent, previous: Option<(FlyoutEvent, Duration)>) -> bool {
    match previous {
        Some((previous_event, since)) => previous_event == event || since >= SAME_PRESS,
        None => true,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_first_event_is_a_press() {
        assert!(is_new_press(FlyoutEvent::Reordered, None));
    }

    #[test]
    fn the_reorder_that_comes_with_a_show_is_the_same_press() {
        assert!(!is_new_press(FlyoutEvent::Reordered, Some((FlyoutEvent::Shown, Duration::from_millis(1)))));
    }

    #[test]
    fn a_show_just_after_a_reorder_is_the_same_press() {
        assert!(!is_new_press(FlyoutEvent::Shown, Some((FlyoutEvent::Reordered, Duration::ZERO))));
    }

    #[test]
    fn auto_repeat_reorders_thirty_milliseconds_apart_are_each_a_press() {
        assert!(is_new_press(FlyoutEvent::Reordered, Some((FlyoutEvent::Reordered, Duration::from_millis(30)))));
    }

    #[test]
    fn a_reorder_half_a_second_after_the_show_is_a_new_press() {
        assert!(is_new_press(FlyoutEvent::Reordered, Some((FlyoutEvent::Shown, Duration::from_millis(514)))));
    }
}
