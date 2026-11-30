//! The brief volume icon in the open header: pure state, so its lifetime is testable without a window.

use crate::page::TimerId;

/// The timer that ends the indicator; `FLASH_TIMER` (0) belongs to the level bar.
pub const INDICATOR_TIMER: TimerId = TimerId(1);
/// How long the indicator stays after the last change.
pub const INDICATOR_MILLISECONDS: u32 = 1000;

/// Whether the header shows the volume icon for a recent change. Only an open notch has a header to show it in.
#[derive(Default)]
pub struct HeaderIndicator {
    is_showing: bool,
}

impl HeaderIndicator {
    #[cfg(test)]
    pub fn visible() -> Self {
        Self { is_showing: true }
    }

    pub fn is_visible(&self) -> bool {
        self.is_showing
    }

    /// A change happened; returns whether the indicator now shows, so the caller arms its timer for a fresh duration.
    /// A collapsed notch shows the level bar instead, so it never shows the indicator.
    pub fn on_change(&mut self, is_open: bool) -> bool {
        self.is_showing = is_open;
        self.is_showing
    }

    /// The timer ran out or the notch closed.
    pub fn hide(&mut self) {
        self.is_showing = false;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const _: () =
        assert!(INDICATOR_MILLISECONDS == 1000 && INDICATOR_TIMER.0 != 0, "one second, apart from the bar flash");

    #[test]
    fn a_change_in_an_open_notch_shows_the_indicator_and_asks_for_the_timer() {
        let mut indicator = HeaderIndicator::default();
        assert!(!indicator.is_visible());
        assert!(indicator.on_change(true));
        assert!(indicator.is_visible());
    }

    #[test]
    fn a_change_in_a_collapsed_notch_never_shows_the_indicator() {
        let mut indicator = HeaderIndicator::default();
        assert!(!indicator.on_change(false));
        assert!(!indicator.is_visible());
    }

    #[test]
    fn another_change_keeps_the_indicator_and_asks_to_arm_the_timer_again() {
        let mut indicator = HeaderIndicator::default();
        indicator.on_change(true);
        assert!(indicator.on_change(true), "each change restarts the second");
        assert!(indicator.is_visible());
    }

    #[test]
    fn the_indicator_ends_when_its_second_ends_or_the_notch_closes() {
        let mut indicator = HeaderIndicator::visible();
        indicator.hide();
        assert!(!indicator.is_visible());
    }
}
