//! Pointer input on a collapsed transient that is a control (`Activity::takes_pointer`, the volume bar): hover, press
//! and a drag that keeps going outside the pill while the pointer is captured.

use crate::{gfx::Rect, page::PointerEvent};

/// The control the pointer is over, the rect it draws into, and whether a press on it holds the pointer captured.
#[derive(Default)]
pub(super) struct TransientPointer {
    over: Option<(usize, Rect)>,
    is_pressed: bool,
    /// How often the host released the capture, so a test sees a release the null test window cannot show.
    #[cfg(test)]
    pub(super) released_captures: usize,
}

/// One pointer event for the activity at `activity_index`, measured in the `area` its transient draws into.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct TransientDelivery {
    pub(super) activity_index: usize,
    pub(super) event: PointerEvent,
    pub(super) area: Rect,
}

/// What the window must do with the mouse capture after a routed event.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum CaptureChange {
    Take,
    Release,
}

/// The events to deliver, in order, and the capture change to make after them.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) struct TransientRouting {
    pub(super) deliveries: [Option<TransientDelivery>; 2],
    pub(super) capture: Option<CaptureChange>,
}

impl TransientPointer {
    /// A press on a control holds the pointer until `Released` or `CaptureLost`.
    pub(super) fn is_dragging(&self) -> bool {
        self.is_pressed
    }

    /// The pointer is over a control or drags one.
    pub(super) fn is_engaged(&self) -> bool {
        self.over.is_some()
    }

    /// The activity whose control the pointer is over or drags.
    pub(super) fn engaged_activity(&self) -> Option<usize> {
        self.over.map(|(activity_index, _)| activity_index)
    }

    /// Routes `event`, given every shown control as `(activity_index, area)`. A control that stopped showing hears that
    /// it was left (or lost a drag) first.
    pub(super) fn route<C>(&mut self, event: PointerEvent, controls: C) -> TransientRouting
    where
        C: IntoIterator<Item = (usize, Rect)> + Clone,
    {
        if let Some((index, _)) = self.over {
            match controls.clone().into_iter().find(|&(candidate, _)| candidate == index) {
                Some(current) => self.over = Some(current),
                None => return self.leave(),
            }
        }
        if self.is_pressed { self.route_drag(event) } else { self.route_hover(event, controls) }
    }

    /// Ends a hover with `Left`, or a drag with `CaptureLost` and a release of the capture: the notch opened, a banner
    /// took the pill or the control went away.
    pub(super) fn leave(&mut self) -> TransientRouting {
        let event = if self.is_pressed { PointerEvent::CaptureLost } else { PointerEvent::Left };
        let capture = std::mem::take(&mut self.is_pressed).then_some(CaptureChange::Release);
        TransientRouting { deliveries: [self.take_over_with(event), None], capture }
    }

    fn route_drag(&mut self, event: PointerEvent) -> TransientRouting {
        let Some((activity_index, area)) = self.over else { return TransientRouting::default() };
        let deliver = |event| Some(TransientDelivery { activity_index, event, area });
        match event {
            PointerEvent::Moved(_) | PointerEvent::Pressed(_) => {
                TransientRouting { deliveries: [deliver(event), None], capture: None }
            }
            PointerEvent::Released(point) => {
                self.is_pressed = false;
                let left = if area.contains(point) { None } else { self.take_over_with(PointerEvent::Left) };
                TransientRouting { deliveries: [deliver(event), left], capture: Some(CaptureChange::Release) }
            }
            PointerEvent::CaptureLost => {
                self.is_pressed = false;
                TransientRouting { deliveries: [self.take_over_with(event), None], capture: None }
            }
            // The capture keeps the drag going after the pointer leaves the pill.
            PointerEvent::Left | PointerEvent::Scrolled { .. } | PointerEvent::SecondaryReleased(_) => {
                TransientRouting::default()
            }
        }
    }

    fn route_hover(
        &mut self,
        event: PointerEvent,
        controls: impl IntoIterator<Item = (usize, Rect)>,
    ) -> TransientRouting {
        let point = match event {
            PointerEvent::Moved(point) | PointerEvent::Pressed(point) | PointerEvent::Released(point) => point,
            PointerEvent::Left | PointerEvent::CaptureLost => {
                return TransientRouting { deliveries: [self.take_over_with(PointerEvent::Left), None], capture: None };
            }
            PointerEvent::Scrolled { .. } | PointerEvent::SecondaryReleased(_) => return TransientRouting::default(),
        };
        let target = controls.into_iter().find(|(_, area)| area.contains(point));
        let left = match (self.over, target) {
            (Some((was, _)), Some((now, _))) if was == now => None,
            _ => self.take_over_with(PointerEvent::Left),
        };
        self.over = target;
        let delivered = target.map(|(activity_index, area)| TransientDelivery { activity_index, event, area });
        let capture = (delivered.is_some() && matches!(event, PointerEvent::Pressed(_))).then(|| {
            self.is_pressed = true;
            CaptureChange::Take
        });
        TransientRouting { deliveries: [left, delivered], capture }
    }

    fn take_over_with(&mut self, event: PointerEvent) -> Option<TransientDelivery> {
        self.over.take().map(|(activity_index, area)| TransientDelivery { activity_index, event, area })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gfx::Point;

    const VOLUME: usize = 2;
    const BAR: Rect = Rect::new(100.0, 0.0, 300.0, 41.0);

    fn controls() -> [(usize, Rect); 1] {
        [(VOLUME, BAR)]
    }

    fn events(routing: TransientRouting) -> Vec<PointerEvent> {
        routing.deliveries.into_iter().flatten().map(|delivery| delivery.event).collect()
    }

    fn pressed_on_the_bar() -> TransientPointer {
        let mut pointer = TransientPointer::default();
        pointer.route(PointerEvent::Pressed(Point::new(150.0, 20.0)), controls());
        pointer
    }

    #[test]
    fn a_press_on_a_control_reaches_its_activity_in_the_bar_area_and_takes_the_capture() {
        let mut pointer = TransientPointer::default();
        let press = PointerEvent::Pressed(Point::new(150.0, 20.0));
        let routing = pointer.route(press, controls());
        let expected = TransientDelivery { activity_index: VOLUME, event: press, area: BAR };
        assert_eq!(
            routing,
            TransientRouting { deliveries: [None, Some(expected)], capture: Some(CaptureChange::Take) }
        );
    }

    #[test]
    fn a_drag_keeps_delivering_moves_after_the_pointer_leaves_the_bar() {
        let mut pointer = pressed_on_the_bar();
        let far = PointerEvent::Moved(Point::new(520.0, 180.0));
        assert_eq!(events(pointer.route(far, controls())), [far]);
    }

    #[test]
    fn a_drag_ignores_the_pointer_leaving_the_window() {
        let mut pointer = pressed_on_the_bar();
        assert_eq!(pointer.route(PointerEvent::Left, controls()), TransientRouting::default());
        assert!(pointer.is_dragging());
    }

    #[test]
    fn a_release_away_from_the_bar_ends_the_drag_releases_the_capture_and_says_the_pointer_left() {
        let mut pointer = pressed_on_the_bar();
        let release = PointerEvent::Released(Point::new(520.0, 180.0));
        let routing = pointer.route(release, controls());
        assert_eq!(
            (events(routing), routing.capture),
            (vec![release, PointerEvent::Left], Some(CaptureChange::Release))
        );
        assert!(!pointer.is_engaged());
    }

    #[test]
    fn a_release_on_the_bar_keeps_the_hover() {
        let mut pointer = pressed_on_the_bar();
        let release = PointerEvent::Released(Point::new(160.0, 20.0));
        assert_eq!(events(pointer.route(release, controls())), [release]);
        assert!(pointer.is_engaged() && !pointer.is_dragging());
    }

    #[test]
    fn a_lost_capture_ends_the_drag_without_releasing_again() {
        let mut pointer = pressed_on_the_bar();
        let routing = pointer.route(PointerEvent::CaptureLost, controls());
        assert_eq!((events(routing), routing.capture), (vec![PointerEvent::CaptureLost], None));
        assert!(!pointer.is_dragging());
    }

    #[test]
    fn a_control_that_stops_showing_mid_drag_loses_the_drag_and_the_capture() {
        let mut pointer = pressed_on_the_bar();
        let routing = pointer.route(PointerEvent::Moved(Point::new(150.0, 20.0)), std::iter::empty());
        assert_eq!((events(routing), routing.capture), (vec![PointerEvent::CaptureLost], Some(CaptureChange::Release)));
    }

    #[test]
    fn leaving_mid_drag_says_the_capture_was_lost_and_releases_it() {
        let mut pointer = pressed_on_the_bar();
        let routing = pointer.leave();
        assert_eq!((events(routing), routing.capture), (vec![PointerEvent::CaptureLost], Some(CaptureChange::Release)));
    }

    #[test]
    fn moving_off_a_control_without_a_press_tells_it_the_pointer_left() {
        let mut pointer = TransientPointer::default();
        pointer.route(PointerEvent::Moved(Point::new(150.0, 20.0)), controls());
        let routing = pointer.route(PointerEvent::Moved(Point::new(40.0, 20.0)), controls());
        assert_eq!(events(routing), [PointerEvent::Left]);
    }

    #[test]
    fn a_press_beside_every_control_takes_no_capture() {
        let mut pointer = TransientPointer::default();
        let routing = pointer.route(PointerEvent::Pressed(Point::new(40.0, 20.0)), controls());
        assert_eq!(routing, TransientRouting::default());
    }
}
