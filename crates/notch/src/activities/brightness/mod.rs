//! A brightness change, from the Windows slider or the brightness keys. Windows reports the laptop panel's setting
//! as a power setting, so this needs no polling and no WMI; an external monitor is not covered. Dragging the level
//! bar writes the same power plan setting back (`power_plan`).

mod pending_write;
mod power_plan;

use std::time::{Duration, Instant};

use super::level_drag::{LevelPointer, WriteThrottle, closes_open_notch};
use crate::{
    activity::{Activity, FLASH_TIMER, Flash, Presence, SystemMessage, is_change},
    gfx::{Canvas, Rect},
    log,
    page::{Context, PointerEvent, TimerId},
    ui::{self, Icon},
};

use pending_write::PendingWrite;
use power_plan::BRIGHTNESS_SETTING;

const SHOW_MILLISECONDS: u32 = 1500;
/// The panel applies a plan change slowly, so a drag writes at most this often (and once more on release).
const WRITE_INTERVAL: Duration = Duration::from_millis(80);
/// A one-shot timer that writes the latest dragged value once the interval has passed.
const WRITE_TIMER: TimerId = TimerId(1);

pub struct BrightnessActivity {
    last_value: Option<u32>,
    /// What the bar shows; continuous while dragging, so the fill follows the pointer exactly.
    fraction: f32,
    flash: Flash,
    pointer: LevelPointer,
    throttle: WriteThrottle,
    /// The percent last written to the plan, so a drag does not write the same value twice.
    written_percent: Option<u32>,
    pending: PendingWrite,
    is_open: bool,
}

fn percent_of(fraction: f32) -> u32 {
    (fraction.clamp(0.0, 1.0) * 100.0).round() as u32
}

impl BrightnessActivity {
    pub fn new() -> Self {
        Self {
            last_value: None,
            fraction: 0.0,
            flash: Flash::default(),
            pointer: LevelPointer::default(),
            throttle: WriteThrottle::new(WRITE_INTERVAL),
            written_percent: None,
            pending: PendingWrite::default(),
            is_open: false,
        }
    }

    fn percent(&self) -> u32 {
        percent_of(self.fraction)
    }

    /// Takes a level Windows reported; returns whether it is a change worth announcing. While the pointer drags,
    /// the pointer's value wins and the echo of our own writes is dropped.
    fn accept_reported(&mut self, value: u32) -> bool {
        let value = value.min(100);
        let is_new = is_change(&mut self.last_value, value);
        if self.pointer.is_dragging() || !is_new {
            return false;
        }
        if value != self.percent() {
            self.fraction = value as f32 / 100.0;
        }
        true
    }

    /// Whether the flyout of a key pressed at the limit shows the level again: only once Windows has reported one.
    fn repeats_on_flyout(&self) -> bool {
        self.last_value.is_some()
    }

    fn write_pending(&mut self, context: &mut Context) {
        let (pending_percent, must_kill_timer) = self.pending.take();
        if must_kill_timer {
            context.kill_timer(WRITE_TIMER);
        }
        let Some(percent) = pending_percent else { return };
        self.throttle.record_write(Instant::now());
        match power_plan::write_percent(percent) {
            Ok(()) => self.written_percent = Some(percent),
            Err(error) => log::debug(&format!("brightness: could not write the power plan: {error}")),
        }
    }

    /// Drops the unwritten value and its timer, so nothing is written after the bar is gone.
    fn cancel_pending_write(&mut self, context: &mut Context) {
        if self.pending.cancel() {
            context.kill_timer(WRITE_TIMER);
        }
    }

    fn write_or_wait(&mut self, context: &mut Context) {
        if !self.pending.is_pending() {
            return;
        }
        let wait = self.throttle.wait(Instant::now());
        if wait.is_zero() {
            self.write_pending(context);
        } else if self.pending.arm_timer() {
            context.set_timer(WRITE_TIMER, wait.as_millis().max(1) as u32);
        }
    }
}

impl Activity for BrightnessActivity {
    fn id(&self) -> &'static str {
        "brightness"
    }

    fn is_system_hud(&self) -> bool {
        true
    }

    fn presence(&self) -> Option<Presence> {
        self.flash.is_visible().then_some(Presence::Transient { width: ui::LEVEL_WIDTH })
    }

    fn draw(&self, canvas: &Canvas, area: Rect, opacity: f32) {
        ui::draw_level(canvas, area, opacity, Icon::Sun, self.fraction, &self.percent().to_string());
    }

    /// Only a laptop panel reports a setting, so only then is there something to write.
    fn takes_pointer(&self) -> bool {
        self.flash.is_visible() && self.last_value.is_some()
    }

    fn on_start(&mut self, context: &mut Context) {
        context.listen_to_power_setting(&BRIGHTNESS_SETTING);
    }

    fn on_open_changed(&mut self, is_open: bool, _context: &mut Context) {
        self.is_open = is_open;
    }

    fn on_pointer(&mut self, event: PointerEvent, area: Rect, context: &mut Context) {
        let step = self.pointer.on_pointer(event, area);
        if let Some(level) = step.level {
            self.fraction = level;
            let percent = self.percent();
            self.pending.set((self.written_percent != Some(percent)).then_some(percent));
        }
        if step.keeps_bar_visible {
            self.flash.show(context, SHOW_MILLISECONDS);
        }
        if step.is_final {
            self.write_pending(context);
        } else {
            self.write_or_wait(context);
        }
    }

    fn on_timer(&mut self, timer: TimerId, context: &mut Context) {
        if timer == WRITE_TIMER {
            self.write_pending(context);
        } else if timer == FLASH_TIMER && self.pointer.is_dragging() {
            // A held, motionless drag keeps its bar.
            self.flash.show(context, SHOW_MILLISECONDS);
        } else if self.flash.on_timer(timer, context) {
            self.cancel_pending_write(context);
        }
    }

    fn on_system_message(&mut self, message: &SystemMessage, context: &mut Context) {
        let is_announced = match message {
            SystemMessage::PowerSettingChanged { setting, value } => {
                *setting == BRIGHTNESS_SETTING && self.accept_reported(*value)
            }
            SystemMessage::FlyoutShown => self.repeats_on_flyout(),
            SystemMessage::ClipboardChanged => false,
        };
        if is_announced {
            // Showing again re-arms the one flash timer, so a change followed by the flyout keeps a single message.
            self.flash.show(context, SHOW_MILLISECONDS);
            if closes_open_notch(self.is_open, true) {
                context.request_close();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_bar_shows_whole_percents_for_a_continuous_fraction() {
        assert_eq!(percent_of(0.514), 51);
        assert_eq!(percent_of(0.376), 38);
        assert_eq!(percent_of(1.7), 100);
        assert_eq!(percent_of(-0.2), 0);
    }

    #[test]
    fn the_bar_is_a_control_only_while_visible_and_a_panel_has_reported() {
        let mut activity = BrightnessActivity::new();
        assert!(!activity.takes_pointer());
        activity.flash = Flash::visible();
        assert!(!activity.takes_pointer(), "no panel has reported a brightness");
        activity.last_value = Some(40);
        assert!(activity.takes_pointer());
        activity.flash = Flash::default();
        assert!(!activity.takes_pointer());
    }

    #[test]
    fn a_reported_change_moves_the_bar_and_is_announced() {
        let mut activity = BrightnessActivity::new();
        assert!(!activity.accept_reported(40), "the first report is only the starting point");
        assert!(activity.accept_reported(55));
        assert_eq!(activity.percent(), 55);
        assert!(!activity.accept_reported(55));
    }

    #[test]
    fn the_pointer_wins_over_the_echo_of_its_own_writes_while_dragging() {
        let mut activity = BrightnessActivity::new();
        activity.accept_reported(40);
        activity.fraction = 0.513;
        activity.pointer.on_pointer(
            PointerEvent::Pressed(crate::gfx::Point::new(60.0, 16.0)),
            Rect::new(0.0, 0.0, ui::LEVEL_WIDTH, 32.0),
        );
        assert!(!activity.accept_reported(45));
        assert_eq!(activity.fraction, 0.513);
    }

    #[test]
    fn a_report_that_matches_the_bar_keeps_its_exact_fraction() {
        let mut activity = BrightnessActivity::new();
        activity.accept_reported(40);
        activity.fraction = 0.514;
        assert!(activity.accept_reported(51));
        assert_eq!(activity.fraction, 0.514);
    }

    #[test]
    fn the_flyout_shows_the_level_again_without_changing_it() {
        let mut activity = BrightnessActivity::new();
        activity.accept_reported(90);
        assert!(activity.accept_reported(100));
        assert!(!activity.accept_reported(100), "a key at 100 % reports the same level");
        assert!(activity.repeats_on_flyout());
        assert_eq!((activity.last_value, activity.percent()), (Some(100), 100));
    }

    #[test]
    fn the_flyout_shows_nothing_before_any_level_was_reported() {
        let activity = BrightnessActivity::new();
        assert!(!activity.repeats_on_flyout());
    }

    #[test]
    fn a_change_closes_the_open_notch_only_while_it_is_open() {
        let mut activity = BrightnessActivity::new();
        activity.accept_reported(40);
        assert!(activity.accept_reported(60));
        assert!(!closes_open_notch(activity.is_open, true));
        activity.is_open = true;
        assert!(closes_open_notch(activity.is_open, true));
    }
}
