use super::{
    ANIMATION_TIMER_ID, CLOSE_TIMER_ID, EXPAND_TIMER_ID, FLYOUT_WAIT_TIMER_ID, HOVER_WATCH_TIMER_ID,
    LOCATION_SETTLE_TIMER_ID, Notch, PAUSE_TIMER_ID, RAISE_TIMER_ID, REVEAL_TIMER_ID, SNOOZE_TIMER_ID,
    WINDOW_REVEAL_TIMER_ID,
};
use windows::Win32::UI::WindowsAndMessaging::{KillTimer, SetTimer};

use crate::host::clock;
use crate::{
    activity::ACTIVITY_TIMER_BASE,
    log,
    page::{split_owned_timer_key, split_timer_key},
};

const EXPAND_DELAY_MILLISECONDS: u32 = 450;
pub(super) const CLOCK_TIMER_ID: usize = 6;

impl Notch {
    pub(super) fn arm_clock_timer(&self) {
        unsafe { SetTimer(Some(self.window), CLOCK_TIMER_ID, clock::milliseconds_until_next_minute(), None) };
    }

    pub fn timer_fired(&mut self, timer_key: usize) {
        match timer_key {
            ANIMATION_TIMER_ID => self.advance_animation(),
            CLOCK_TIMER_ID => {
                if self.is_paused() {
                    let _ = unsafe { KillTimer(Some(self.window), CLOCK_TIMER_ID) };
                    return;
                }
                self.arm_clock_timer();
                let layout_changed = self.refresh_layout();
                if layout_changed || self.resting_index.is_none() || self.springs.expansion.position > 0.001 {
                    self.paint();
                }
            }
            REVEAL_TIMER_ID => {
                let _ = unsafe { KillTimer(Some(self.window), REVEAL_TIMER_ID) };
                unsafe { SetTimer(Some(self.window), EXPAND_TIMER_ID, EXPAND_DELAY_MILLISECONDS, None) };
                if self.open.is_open && self.opens_on_pointer() {
                    self.hiding.is_revealed = true;
                    self.flush();
                }
            }
            EXPAND_TIMER_ID => {
                let _ = unsafe { KillTimer(Some(self.window), EXPAND_TIMER_ID) };
                // The window in front can change to one that refuses hover while this timer runs.
                if self.open.is_open && self.presences.banner.is_none() && self.opens_on_pointer() {
                    self.begin_opening();
                    self.start_animation();
                    self.flush();
                }
            }
            HOVER_WATCH_TIMER_ID => {
                if !self.open.is_dragging_files && !self.open.is_close_pending && !self.pointer_is_over_window() {
                    let (cursor, bounds) = self.pointer_and_window_bounds();
                    log::debug(&format!(
                        "hover watch: pointer left the window; cursor=({},{}) window=({},{})-({},{}) expansion={:.2}",
                        cursor.x,
                        cursor.y,
                        bounds.left,
                        bounds.top,
                        bounds.right,
                        bounds.bottom,
                        self.springs.expansion.position
                    ));
                    self.pointer_left();
                    self.flush();
                }
            }
            RAISE_TIMER_ID => {
                let _ = unsafe { KillTimer(Some(self.window), RAISE_TIMER_ID) };
                if !self.is_suppressed() {
                    crate::host::window::raise_topmost(self.window);
                }
            }
            LOCATION_SETTLE_TIMER_ID => self.location_settled(),
            PAUSE_TIMER_ID => self.pause_timer_fired(store::pause::now_unix()),
            SNOOZE_TIMER_ID => self.snooze_timer_fired(store::snooze::now_unix()),
            FLYOUT_WAIT_TIMER_ID => self.flyout_wait_ended(),
            WINDOW_REVEAL_TIMER_ID => {
                let _ = unsafe { KillTimer(Some(self.window), WINDOW_REVEAL_TIMER_ID) };
                self.finish_window_reveal();
            }
            CLOSE_TIMER_ID => {
                let _ = unsafe { KillTimer(Some(self.window), CLOSE_TIMER_ID) };
                self.open.is_close_pending = false;
                // The pointer may have come back without moving, which sends no message; a page that is typing keeps
                // the notch open until it gives the keyboard back.
                let is_held_open = self.open.is_dragging_files || self.open.is_pinned || self.keyboard.owner.is_some();
                if !is_held_open && !self.pointer_is_over_window() {
                    self.set_open(false);
                    self.flush();
                }
            }
            key if key >= ACTIVITY_TIMER_BASE => {
                let Some((index, timer)) = split_owned_timer_key(ACTIVITY_TIMER_BASE, usize::MAX, key) else { return };
                if index < self.activities.len() {
                    self.with_activity(index, |activity, context| activity.on_timer(timer, context));
                    self.flush();
                }
            }
            key => {
                let Some((index, timer)) = split_timer_key(key) else { return };
                if index < self.pages.len() {
                    self.with_page(index, |page, context| page.on_timer(timer, context));
                    self.flush();
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::{tests::rig, *};
    use crate::pages::SampleOptions;
    use windows::Win32::UI::WindowsAndMessaging::KillTimer;

    fn armed_host_timers(notch: &Notch) -> Vec<usize> {
        [
            ANIMATION_TIMER_ID,
            HOVER_WATCH_TIMER_ID,
            REVEAL_TIMER_ID,
            EXPAND_TIMER_ID,
            CLOSE_TIMER_ID,
            RAISE_TIMER_ID,
            WINDOW_REVEAL_TIMER_ID,
            FLYOUT_WAIT_TIMER_ID,
        ]
        .into_iter()
        .filter(|&timer_key| unsafe { KillTimer(Some(notch.window), timer_key) }.is_ok())
        .collect()
    }

    fn run_animation_to_rest(notch: &mut Notch) {
        for _ in 0..600 {
            if !notch.frame_timer.is_running {
                return;
            }
            notch.advance_by(1.0 / 60.0);
        }
    }

    #[test]
    fn the_window_reveal_timer_is_gone_after_it_fires_even_with_no_screen_mode_waiting() {
        use crate::host::notch::hiding::WINDOW_REVEAL_DELAY_MILLISECONDS;
        use windows::Win32::UI::WindowsAndMessaging::SetTimer;
        let mut notch = rig(SampleOptions::default());
        unsafe { SetTimer(Some(notch.window), WINDOW_REVEAL_TIMER_ID, WINDOW_REVEAL_DELAY_MILLISECONDS, None) };
        assert_eq!(notch.hiding.pending_screen_mode, None);
        notch.timer_fired(WINDOW_REVEAL_TIMER_ID);
        assert_eq!(armed_host_timers(&notch), Vec::<usize>::new());
    }

    #[test]
    fn the_minute_tick_of_a_settled_collapsed_notch_starts_no_animation() {
        let mut notch = rig(SampleOptions::default());
        crate::host::notch::tests::settle(&mut notch);
        run_animation_to_rest(&mut notch);
        assert!(!notch.frame_timer.is_running, "the notch settled before the tick");
        notch.timer_fired(super::CLOCK_TIMER_ID);
        assert!(!notch.frame_timer.is_running, "the frame timer started on the minute tick");
        assert_eq!(armed_host_timers(&notch), Vec::<usize>::new());
    }

    #[test]
    fn no_host_timer_stays_armed_once_a_hover_open_and_close_have_settled() {
        let mut notch = rig(SampleOptions::default());
        crate::host::notch::tests::settle(&mut notch);
        for _ in 0..3 {
            notch.set_open(true);
            notch.timer_fired(EXPAND_TIMER_ID);
            run_animation_to_rest(&mut notch);
            assert!(notch.springs.expansion.position > 0.99, "the notch opened");
            notch.set_open(false);
            run_animation_to_rest(&mut notch);
            assert_eq!(notch.springs.expansion.position, 0.0, "the notch closed");
            assert_eq!(armed_host_timers(&notch), Vec::<usize>::new());
        }
    }
}
