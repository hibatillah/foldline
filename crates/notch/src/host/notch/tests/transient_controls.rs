//! A transient that takes the pointer (a level bar to drag) in the collapsed pill: no hover opening, and a drag that
//! keeps going outside the pill.

use std::cell::RefCell;

use super::*;
use crate::page::PointerEvent;

const LEVEL_WIDTH: f32 = 200.0;

/// A stand-in level: a transient bar that keeps every pointer event it hears.
struct Level {
    takes_pointer: bool,
    heard: Rc<RefCell<Vec<PointerEvent>>>,
}

impl Activity for Level {
    fn id(&self) -> &'static str {
        "level"
    }

    fn presence(&self) -> Option<Presence> {
        Some(Presence::Transient { width: LEVEL_WIDTH })
    }

    fn draw(&self, _canvas: &Canvas, _area: Rect, _opacity: f32) {}

    fn takes_pointer(&self) -> bool {
        self.takes_pointer
    }

    fn on_pointer(&mut self, event: PointerEvent, _area: Rect, _context: &mut Context) {
        self.heard.borrow_mut().push(event);
    }
}

/// A settled, collapsed notch showing one `Level`; returns the device rect it draws into and what it hears.
fn level_rig(takes_pointer: bool) -> (Notch, Rect, Rc<RefCell<Vec<PointerEvent>>>) {
    let heard = Rc::new(RefCell::new(Vec::new()));
    let level: Box<dyn Activity> = Box::new(Level { takes_pointer, heard: heard.clone() });
    let mut notch = configured_rig(SampleOptions::default(), Settings::at(None), vec![level]);
    notch.activities[0].is_started = true;
    settle(&mut notch);
    let (_, area) = notch.transient_areas(&notch.frame()).next().expect("the level shows");
    (notch, area, heard)
}

/// A device point `x` and `y` units right of and below the bar's top-left; the level hears `Point::new(x, y)`.
fn inside(area: Rect, x: f32, y: f32) -> Point {
    Point::new(area.left + x * SCALE, area.top + y * SCALE)
}

#[test]
fn hovering_a_level_that_takes_the_pointer_does_not_open_the_notch() {
    let (mut notch, area, heard) = level_rig(true);
    notch.pointer_moved_at(inside(area, 40.0, 10.0), true);
    notch.timer_fired(EXPAND_TIMER_ID);
    assert_eq!((notch.open.is_open, notch.springs.expansion.target), (false, 0.0));
    assert_eq!(*heard.borrow(), [PointerEvent::Moved(Point::new(40.0, 10.0))]);
}

#[test]
fn hovering_a_level_that_takes_no_pointer_still_opens_the_notch() {
    let (mut notch, area, heard) = level_rig(false);
    notch.pointer_moved_at(inside(area, 40.0, 10.0), true);
    notch.timer_fired(EXPAND_TIMER_ID);
    assert_eq!(notch.springs.expansion.target, 1.0);
    assert!(heard.borrow().is_empty());
}

#[test]
fn moving_from_the_level_onto_the_rest_of_the_pill_opens_the_notch_again() {
    let (mut notch, area, heard) = level_rig(true);
    notch.pointer_moved_at(inside(area, 40.0, 10.0), true);
    notch.pointer_moved_at(Point::new(area.left - 4.0, area.center_y()), true);
    notch.timer_fired(EXPAND_TIMER_ID);
    assert_eq!(notch.springs.expansion.target, 1.0);
    assert_eq!(heard.borrow().last(), Some(&PointerEvent::Left));
}

#[test]
fn a_drag_on_the_level_keeps_reaching_it_after_the_pointer_leaves_the_pill() {
    let (mut notch, area, heard) = level_rig(true);
    notch.pointer_moved_at(inside(area, 40.0, 10.0), true);
    notch.route_pointer(PointerEvent::Pressed(inside(area, 40.0, 10.0)));
    notch.pointer_moved_at(inside(area, 260.0, 90.0), false);
    notch.route_pointer(PointerEvent::Left);
    notch.timer_fired(EXPAND_TIMER_ID);
    assert_eq!(heard.borrow().last(), Some(&PointerEvent::Moved(Point::new(260.0, 90.0))));
    assert_eq!((notch.open.is_open, notch.springs.expansion.target), (false, 0.0));
}

#[test]
fn releasing_a_drag_away_from_the_level_ends_it_and_says_the_pointer_left() {
    let (mut notch, area, heard) = level_rig(true);
    notch.route_pointer(PointerEvent::Pressed(inside(area, 40.0, 10.0)));
    notch.route_pointer(PointerEvent::Released(inside(area, 260.0, 90.0)));
    assert!(!notch.transient_pointer.is_dragging());
    let tail: Vec<PointerEvent> = heard.borrow().iter().rev().take(2).rev().copied().collect();
    assert_eq!(tail, [PointerEvent::Released(Point::new(260.0, 90.0)), PointerEvent::Left]);
}

/// Starts a drag on the level of a fresh rig.
fn dragging_rig() -> (Notch, Rc<RefCell<Vec<PointerEvent>>>) {
    let (mut notch, area, heard) = level_rig(true);
    notch.route_pointer(PointerEvent::Pressed(inside(area, 40.0, 10.0)));
    assert!(notch.transient_pointer.is_dragging());
    (notch, heard)
}

/// The drag ended, the level heard one `CaptureLost`, and the host released Windows' capture once.
fn assert_drag_ended_with_a_release(notch: &Notch, heard: &RefCell<Vec<PointerEvent>>) {
    let lost = heard.borrow().iter().filter(|&&event| event == PointerEvent::CaptureLost).count();
    let state = (notch.transient_pointer.is_engaged(), notch.transient_pointer.released_captures, lost);
    assert_eq!(state, (false, 1, 1));
}

#[test]
fn a_session_lock_mid_drag_releases_the_capture_and_tells_the_level() {
    let (mut notch, heard) = dragging_rig();
    notch.reset_session_interaction();
    assert_drag_ended_with_a_release(&notch, &heard);
}

#[test]
fn a_screen_capture_hiding_the_notch_mid_drag_releases_the_capture() {
    let (mut notch, heard) = dragging_rig();
    let was_suppressed = notch.is_suppressed();
    notch.hiding.screen_mode = ScreenMode::Capture;
    notch.apply_suppression(was_suppressed);
    assert_drag_ended_with_a_release(&notch, &heard);
}

#[test]
fn switching_the_level_off_mid_drag_releases_the_capture() {
    let (mut notch, heard) = dragging_rig();
    notch.activities[0].is_enabled = false;
    notch.flush();
    assert_drag_ended_with_a_release(&notch, &heard);
}

#[test]
fn pinning_the_notch_open_from_the_tray_mid_drag_releases_the_capture() {
    let (mut notch, heard) = dragging_rig();
    notch.set_pinned(true);
    assert_drag_ended_with_a_release(&notch, &heard);
}

#[test]
fn a_request_to_close_the_collapsed_notch_keeps_the_drag() {
    let (mut notch, _heard) = dragging_rig();
    notch.with_activity(0, |_, context| context.request_close());
    notch.flush();
    assert!(notch.transient_pointer.is_dragging());
}

#[test]
fn a_lost_capture_ends_a_drag_on_the_level() {
    let (mut notch, area, heard) = level_rig(true);
    notch.route_pointer(PointerEvent::Pressed(inside(area, 40.0, 10.0)));
    notch.capture_lost();
    assert!(!notch.transient_pointer.is_dragging());
    assert_eq!(heard.borrow().last(), Some(&PointerEvent::CaptureLost));
}

/// A notch opened by the pointer resting at `resting` (on the pill beside the level), then closed by the level.
fn closed_by_a_level_change_under_a_resting_pointer() -> (Notch, Point) {
    let (mut notch, area, _heard) = level_rig(true);
    let resting = Point::new(area.left - 4.0, area.center_y());
    notch.pointer_moved_at(resting, true);
    notch.timer_fired(EXPAND_TIMER_ID);
    settle(&mut notch);
    assert!(notch.open.is_open && notch.frame().is_open());
    notch.with_activity(0, |_, context| context.request_close());
    notch.flush();
    (notch, resting)
}

#[test]
fn a_move_the_shrinking_window_fakes_under_a_resting_pointer_does_not_reopen_the_notch() {
    let (mut notch, resting) = closed_by_a_level_change_under_a_resting_pointer();
    notch.pointer_moved_at(resting, true);
    notch.timer_fired(EXPAND_TIMER_ID);
    assert_eq!((notch.open.is_open, notch.springs.expansion.target), (false, 0.0));
}

#[test]
fn moving_the_pointer_after_a_level_closed_the_notch_opens_it_again() {
    let (mut notch, resting) = closed_by_a_level_change_under_a_resting_pointer();
    notch.pointer_moved_at(resting, true);
    notch.pointer_moved_at(Point::new(resting.x - 2.0, resting.y), true);
    notch.timer_fired(EXPAND_TIMER_ID);
    assert_eq!((notch.open.is_open, notch.springs.expansion.target), (true, 1.0));
}

#[test]
fn coming_back_to_the_same_point_after_leaving_the_pill_opens_the_notch() {
    let (mut notch, resting) = closed_by_a_level_change_under_a_resting_pointer();
    notch.pointer_moved_at(resting, false);
    notch.pointer_moved_at(resting, true);
    notch.timer_fired(EXPAND_TIMER_ID);
    assert_eq!((notch.open.is_open, notch.springs.expansion.target), (true, 1.0));
}

#[test]
fn a_session_reset_forgets_the_resting_point_so_the_pointer_opens_the_notch_again() {
    let (mut notch, resting) = closed_by_a_level_change_under_a_resting_pointer();
    notch.reset_session_interaction();
    notch.pointer_moved_at(resting, true);
    notch.timer_fired(EXPAND_TIMER_ID);
    assert_eq!((notch.open.is_open, notch.springs.expansion.target), (true, 1.0));
}

#[test]
fn a_shown_level_that_takes_the_pointer_counts_as_a_pointer_control() {
    let (notch, _area, _heard) = level_rig(true);
    assert!(notch.shows_pointer_control());
}

#[test]
fn a_shown_level_that_takes_no_pointer_leaves_the_drop_overlay_over_the_pill() {
    let (notch, _area, _heard) = level_rig(false);
    assert!(!notch.shows_pointer_control());
}
