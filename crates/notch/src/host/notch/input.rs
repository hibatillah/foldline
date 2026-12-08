use std::time::Instant;

use super::{
    Notch, Source,
    badge_pointer::BadgeDelivery,
    transient_pointer::{CaptureChange, TransientDelivery, TransientRouting},
    units,
};
use windows::Win32::{
    Foundation::{POINT, RECT},
    UI::{
        Input::KeyboardAndMouse::{ReleaseCapture, SetCapture},
        WindowsAndMessaging::GetCursorPos,
    },
};

use crate::host::{chrome, motion::WHEEL_NOTCH};
use crate::{gfx::Point, log, page::PointerEvent};

impl Notch {
    pub fn pointer_moved(&mut self, window_x: i32, window_y: i32) {
        let point = self.to_surface_space(window_x, window_y);
        if !self.open.is_open {
            log::debug(&format!("enter move window=({window_x},{window_y}) surface=({:.0},{:.0})", point.x, point.y));
        }
        let (cursor, bounds) = self.pointer_and_window_bounds();
        let is_over_window = self.open.is_dragging_files || contains(bounds, cursor);
        // The message's point can be stale (the drop overlay posts it from its own thread), so the screen cursor decides
        // whether the pointer moved; surface space is the screen minus `screen_position`.
        let cursor_point =
            Point::new((cursor.x - self.screen_position.x) as f32, (cursor.y - self.screen_position.y) as f32);
        self.pointer_moved_with_cursor(point, cursor_point, is_over_window);
    }

    /// A move whose message point is also where the cursor is.
    #[cfg(test)]
    pub(super) fn pointer_moved_at(&mut self, point: Point, is_over_window: bool) {
        self.pointer_moved_with_cursor(point, point, is_over_window);
    }

    /// `point` and `cursor_point` are in surface space; `is_over_window` says whether the pointer is over the pill (or
    /// files are dragged).
    fn pointer_moved_with_cursor(&mut self, point: Point, cursor_point: Point, is_over_window: bool) {
        // A captured drag on a transient control goes on wherever the pointer is and never opens the notch.
        if self.transient_pointer.is_dragging() {
            self.open.last_move = Some(cursor_point);
            self.route_pointer(PointerEvent::Moved(point));
            self.flush();
            return;
        }
        // The shadow remains during closing but must never count as hovering the pill.
        if !is_over_window {
            self.open.last_move = None;
            if self.open.is_open {
                self.pointer_left();
                self.flush();
            }
            return;
        }
        self.cancel_close();
        let has_moved = self.open.last_move.replace(cursor_point) != Some(cursor_point);
        // Over a control the pointer counts as outside for opening, so leaving it for the rest of the pill opens anew.
        let is_over_control = self.transient_control_at(point);
        if has_moved && is_over_control == self.open.is_open {
            self.set_open(!is_over_control);
        }
        self.route_pointer(PointerEvent::Moved(point));
        self.flush();
    }

    /// Whether `point` is over a transient control of the collapsed pill (`Activity::takes_pointer`).
    pub(super) fn transient_control_at(&self, point: Point) -> bool {
        let viewport = self.frame();
        self.springs.expansion.target == 0.0
            && !viewport.is_open()
            && self.transient_controls(&viewport).any(|(_, area)| area.contains(point))
    }

    pub fn pointer_pressed(&mut self, window_x: i32, window_y: i32) {
        let point = self.to_surface_space(window_x, window_y);
        if self.press_header(point) {
            self.flush();
            return;
        }
        self.route_pointer(PointerEvent::Pressed(point));
        self.flush();
    }

    pub(super) fn drop_page(&self) -> Option<usize> {
        (0..self.pages.len()).find(|&index| self.page_list.is_enabled(index) && self.pages[index].accepts_drops())
    }

    pub(super) fn show_drop_page(&mut self, index: usize) {
        if self.open.is_open {
            self.go_to_page(index);
        }
    }

    pub fn drag_entered(&mut self) {
        let Some(index) = self.drop_page() else { return };
        self.open.is_dragging_files = true;
        self.set_open(true);
        self.hiding.is_revealed = true;
        self.begin_opening();
        self.with_page(index, |page, context| page.on_file_drag_changed(true, context));
        self.show_drop_page(index);
        self.start_animation();
        self.flush();
    }

    pub fn drag_left(&mut self) {
        self.open.is_dragging_files = false;
        if let Some(index) = self.drop_page() {
            self.with_page(index, |page, context| page.on_file_drag_changed(false, context));
        }
        if !self.open.is_pinned && !self.pointer_is_over_window() {
            self.set_open(false);
        }
        self.flush();
    }

    pub fn files_dropped(&mut self, paths: Vec<std::path::PathBuf>) {
        self.open.is_dragging_files = false;
        let Some(index) = self.drop_page() else { return };
        self.with_page(index, |page, context| {
            page.on_file_drag_changed(false, context);
            page.on_drop(paths, context);
        });
        self.show_drop_page(index);
        if !self.open.is_pinned && !self.pointer_is_over_window() {
            self.set_open(false);
        }
        self.flush();
    }

    /// A right-click reaches only a page that uses it itself (a file on the shelf).
    pub fn right_clicked(&mut self, window_x: i32, window_y: i32) {
        let point = self.to_surface_space(window_x, window_y);
        let frame = self.frame();
        if !frame.is_open() || !frame.bounds.contains(point) {
            return;
        }
        let in_content = chrome::content_rect(frame.bounds, self.scale).contains(point);
        if in_content && self.page_uses_right_click(point) {
            self.route_pointer(PointerEvent::SecondaryReleased(point));
        }
        self.flush();
    }

    pub fn scrolled(&mut self, amount: i32, is_horizontal: bool, is_touchpad: bool) {
        self.scrolled_at(Instant::now(), amount, is_horizontal, is_touchpad);
    }

    pub(super) fn scrolled_at(&mut self, now: Instant, amount: i32, is_horizontal: bool, is_touchpad: bool) {
        if !self.open.is_open {
            return;
        }
        if !is_horizontal {
            let (cursor, bounds) = self.pointer_and_window_bounds();
            let point = self.to_surface_space(cursor.x - bounds.left, cursor.y - bounds.top);
            if self.page_claims_scroll(point) {
                let notches = -(amount as f32) / WHEEL_NOTCH as f32;
                self.route_pointer(PointerEvent::Scrolled { notches });
                self.flush();
                return;
            }
        }
        let toward_next = if is_horizontal { amount } else { -amount };
        let is_smooth =
            is_touchpad || is_horizontal || toward_next.abs() < WHEEL_NOTCH || self.scroll_gate.is_in_gesture(now);
        if let Some(step) = self.scroll_gate.feed(now, toward_next, is_smooth) {
            self.navigate(step);
        }
        self.flush();
    }

    pub fn pointer_released(&mut self, window_x: i32, window_y: i32) {
        let point = self.to_surface_space(window_x, window_y);
        self.route_pointer(PointerEvent::Released(point));
        self.flush();
    }

    /// Handles `WM_MOUSELEAVE`; returns false when the leave was not real and tracking must be re-armed.
    pub fn pointer_left_window(&mut self) -> bool {
        if self.open.is_dragging_files {
            return true;
        }
        // A resize under a stationary pointer can report a leave that did not happen; only believe a real one.
        let over_window = self.pointer_is_over_window();
        log::debug(&format!("mouse leave message, pointer still over window: {over_window}"));
        if over_window {
            return false;
        }
        // The capture keeps a drag on a transient control going; its release decides what follows.
        if self.transient_pointer.is_dragging() {
            return true;
        }
        self.pointer_left();
        self.flush();
        true
    }

    pub fn capture_lost(&mut self) {
        self.route_pointer(PointerEvent::CaptureLost);
        self.flush();
    }

    pub(super) fn route_pointer(&mut self, event: PointerEvent) {
        self.follow_header_hover(event);
        let viewport = self.frame();
        // A collapsed notch shows no page, so its input belongs to the banner on it, a page badge under it, or nothing.
        if self.springs.expansion.target == 0.0 && !viewport.is_open() {
            if let Some((source, area)) = self.banner_area(&viewport) {
                self.leave_badge();
                self.leave_transient();
                let scale = self.scale;
                match source {
                    Source::Activity(index) => self.with_activity(index, |activity, context| {
                        units::activity_pointer(activity, event, area, scale, context)
                    }),
                    Source::Page(index) => self.with_page(index, |page, context| {
                        units::page_presence_pointer(page, event, area, scale, context)
                    }),
                }
            } else if self.transient_pointer.is_engaged() || self.springs.activity_blend.target != 0.0 {
                self.leave_badge();
                // Taken out for the call, because the lazy controls borrow the whole notch.
                let mut transient_pointer = std::mem::take(&mut self.transient_pointer);
                let routing = transient_pointer.route(event, self.transient_controls(&viewport));
                self.transient_pointer = transient_pointer;
                self.apply_transient_routing(routing);
            } else {
                // Badges draw only while no message takes over the pill and the pill is not hidden.
                let shows_badges = self.springs.activity_blend.target == 0.0 && !self.is_hidden();
                let badges = if shows_badges { self.page_badge_areas(&viewport) } else { Vec::new() };
                for delivery in self.badge_pointer.route(event, &badges).into_iter().flatten() {
                    self.deliver_to_badge(delivery);
                }
            }
            return;
        }
        self.leave_badge();
        self.leave_transient();
        // During a swap only the arriving page takes input, at the place it is moving to.
        let Some(index) = self.expanded_index else { return };
        let frame = self.natural_page_frame(index, &viewport, 0.0);
        let scale = self.scale;
        self.with_page(index, |page, context| units::page_pointer(page, event, &frame, scale, context));
    }

    fn leave_badge(&mut self) {
        if let Some(delivery) = self.badge_pointer.leave() {
            self.deliver_to_badge(delivery);
        }
    }

    /// Ends a hover or a drag on a transient control, releasing the capture a drag holds; a host-made `CaptureLost`
    /// (session reset, rescale) goes through here first, because routing it alone would keep Windows' capture.
    pub(super) fn leave_transient(&mut self) {
        if self.transient_pointer.is_engaged() {
            let routing = self.transient_pointer.leave();
            self.apply_transient_routing(routing);
        }
    }

    /// Ends the hover or drag at once when its control stops taking input without a pointer event: the notch opened
    /// or was suppressed, a banner took the pill, or the activity stopped showing or was switched off.
    pub(super) fn leave_transient_if_gone(&mut self) {
        let Some(activity_index) = self.transient_pointer.engaged_activity() else { return };
        let viewport = self.frame();
        let is_still_a_control = self.springs.expansion.target == 0.0
            && !viewport.is_open()
            && !self.is_suppressed()
            && self.transient_controls(&viewport).any(|(index, _)| index == activity_index);
        if !is_still_a_control {
            self.leave_transient();
        }
    }

    /// Whether the collapsed pill shows a transient that takes the pointer; the drop overlay steps aside for it.
    pub(super) fn shows_pointer_control(&self) -> bool {
        self.transient_controls(&self.frame()).next().is_some()
    }

    /// Delivers the events, then takes or releases the capture; the `WM_CAPTURECHANGED` a release sends arrives while
    /// the notch is borrowed and is dropped, which is right because the drag already ended here.
    fn apply_transient_routing(&mut self, routing: TransientRouting) {
        let scale = self.scale;
        for TransientDelivery { activity_index, event, area } in routing.deliveries.into_iter().flatten() {
            self.with_activity(activity_index, |activity, context| {
                units::activity_pointer(activity, event, area, scale, context)
            });
        }
        match routing.capture {
            Some(CaptureChange::Take) => {
                unsafe { SetCapture(self.window) };
            }
            Some(CaptureChange::Release) => {
                #[cfg(test)]
                {
                    self.transient_pointer.released_captures += 1;
                }
                if let Err(error) = unsafe { ReleaseCapture() } {
                    log::debug(&format!("could not release the pointer capture: {error}"));
                }
            }
            None => {}
        }
    }

    fn deliver_to_badge(&mut self, delivery: BadgeDelivery) {
        let BadgeDelivery { page_index, event, area } = delivery;
        let scale = self.scale;
        self.with_page(page_index, |page, context| units::page_presence_pointer(page, event, area, scale, context));
    }

    pub(super) fn pointer_is_over_window(&self) -> bool {
        let (cursor, bounds) = self.pointer_and_window_bounds();
        contains(bounds, cursor)
    }

    pub(super) fn pointer_and_window_bounds(&self) -> (POINT, RECT) {
        let mut cursor = POINT::default();
        let _ = unsafe { GetCursorPos(&mut cursor) };
        let region = self.pill_region(&self.frame(), false);
        let bounds = RECT {
            left: self.screen_position.x + region.left,
            top: self.screen_position.y + region.top,
            right: self.screen_position.x + region.right,
            bottom: self.screen_position.y + region.bottom,
        };
        (cursor, bounds)
    }

    /// Mouse coordinates arrive relative to the window, which only covers the pill; pages use surface space.
    pub(super) fn to_surface_space(&self, window_x: i32, window_y: i32) -> Point {
        let (origin_x, origin_y) = self.region_origin.get();
        Point::new((window_x + origin_x) as f32, (window_y + origin_y) as f32)
    }
}

fn contains(bounds: RECT, point: POINT) -> bool {
    point.x >= bounds.left && point.x < bounds.right && point.y >= bounds.top && point.y < bounds.bottom
}
