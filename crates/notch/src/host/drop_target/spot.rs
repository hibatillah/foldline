//! Where the drop overlay goes: over the collapsed pill, over the drag area during a file drag, or hidden.

#[derive(Clone, Copy, Default)]
pub(super) struct OverlayState {
    pub(super) is_suppressed: bool,
    pub(super) is_dragging: bool,
    pub(super) is_notch_open: bool,
    pub(super) is_control_shown: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum OverlaySpot {
    Hidden,
    DragArea,
    RestingArea,
}

/// Over the collapsed pill the overlay must stay above the notch to be the window a file drag enters, so it steps aside
/// while a pointer control shows instead: it forwards no presses, and a control needs them to be dragged.
pub(super) fn overlay_spot(state: OverlayState) -> OverlaySpot {
    if state.is_suppressed {
        OverlaySpot::Hidden
    } else if state.is_dragging {
        OverlaySpot::DragArea
    } else if state.is_notch_open || state.is_control_shown {
        OverlaySpot::Hidden
    } else {
        OverlaySpot::RestingArea
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_overlay_covers_the_collapsed_pill_so_a_file_drag_enters_it() {
        assert_eq!(overlay_spot(OverlayState::default()), OverlaySpot::RestingArea);
    }

    #[test]
    fn the_overlay_steps_aside_while_a_level_bar_shows_so_presses_reach_the_bar() {
        let state = OverlayState { is_control_shown: true, ..OverlayState::default() };
        assert_eq!(overlay_spot(state), OverlaySpot::Hidden);
    }

    #[test]
    fn a_file_drag_already_entered_keeps_its_area_while_a_level_bar_shows() {
        let state = OverlayState { is_dragging: true, is_control_shown: true, ..OverlayState::default() };
        assert_eq!(overlay_spot(state), OverlaySpot::DragArea);
    }

    #[test]
    fn a_screen_capture_hides_the_overlay_even_during_a_file_drag() {
        let state = OverlayState { is_suppressed: true, is_dragging: true, ..OverlayState::default() };
        assert_eq!(overlay_spot(state), OverlaySpot::Hidden);
    }
}
