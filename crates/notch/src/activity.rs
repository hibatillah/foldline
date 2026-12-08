//! Collapsed activity contracts; see docs/how-to/add-an-activity.md.

use windows::{Win32::UI::WindowsAndMessaging::WM_APP, core::GUID};

use crate::{
    gfx::{Canvas, Rect},
    page::{Context, KeyInput, PAGE_TIMER_LIMIT, PointerEvent, TimerId},
};

pub(crate) const WM_ACTIVITY_NOTIFY: u32 = WM_APP + 3;
/// Win32 timer ids from here up belong to activities; each activity owns 16 of them, like a page.
pub(crate) const ACTIVITY_TIMER_BASE: usize = PAGE_TIMER_LIMIT;

/// How an activity wants to appear in the collapsed pill. Widths are in device-independent pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Presence {
    /// Takes over the pill for a moment, like a volume change. Several at once share the pill, side by side.
    Transient { width: f32 },
    /// A small mark kept at the right end of the pill while something lasts, like a timer running.
    Badge { width: f32 },
    /// Banners preempt transients (except a system HUD's, which dismisses them) and block hover expansion; pointer input over them arrives in `on_pointer`.
    Banner { width: f32, height: f32 },
    /// A mark right of the clock, kept while something lasts, like the battery ring or a camera dot.
    Companion { slot: Slot, width: f32 },
}

/// Where a companion sits right of the clock.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Slot {
    /// Right after the clock; holds one item.
    Ring,
    /// After the ring; every companion here draws into the same rect, each in its own row.
    Dots,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum SystemMessage {
    /// A Windows power setting the activity listens to changed; the first one after registering is its current value.
    PowerSettingChanged {
        setting: GUID,
        value: u32,
    },
    ClipboardChanged,
    /// Windows just showed its own volume or brightness flyout, which the notch conceals. A system HUD shows its
    /// current level again, so a key pressed at the limit (nothing changes, nothing is reported) still gets a HUD.
    FlyoutShown,
}

pub trait Activity {
    /// Stable name used in logs and settings keys (`activity.<id>`).
    fn id(&self) -> &'static str;

    /// Optional activities expose a settings toggle; required activities ignore saved disable settings.
    fn is_optional(&self) -> bool {
        false
    }

    /// Whether this is a system HUD: it stands in for a Windows on-screen display (volume, brightness), and its transient
    /// level shows over windows that hide the notch (any `notch.maximized` or `notch.fullscreen` word, Hide when idle),
    /// only while the notch replaces Windows' volume flyout.
    fn is_system_hud(&self) -> bool {
        false
    }

    /// Whether the Windows flyout shown for a volume key is this activity's level: true for the volume activity.
    fn answers_volume_keys(&self) -> bool {
        false
    }

    /// A system HUD (volume, brightness) needs the pill: drop the banner you show, for good, as if it had timed
    /// out. The notch calls it while a system HUD transient shows; keep the underlying data (a notification stays listed).
    fn dismiss_banner(&mut self, _context: &mut Context) {}

    /// What this activity shows right now; `None` means nothing. Asked again after every event.
    fn presence(&self) -> Option<Presence>;

    /// Whether `presence`, what `presence()` returned just now, is a notice a snooze drops (a banner, a message like
    /// "Copied"); an icon-only indicator (a level, Caps Lock, the camera dot) answers false. Banners are notices by default.
    fn is_notice(&self, presence: Option<Presence>) -> bool {
        matches!(presence, Some(Presence::Banner { .. }))
    }

    /// Draws into `area` (units, starting at zero), which is as wide as the width the presence asked for.
    fn draw(&self, canvas: &Canvas, area: Rect, opacity: f32);

    /// Header status width in DIP, independent of page selection; None hides it.
    fn header_status_width(&self) -> Option<f32> {
        None
    }

    /// Lower ranks sit nearer the clock, in the pill group and in the header; equal ranks keep list order.
    fn header_status_rank(&self) -> u8 {
        0
    }

    /// Draws the mark into `area` (units, starting at zero, as high as the header), faded by `opacity`.
    fn draw_header_status(&self, _canvas: &Canvas, _area: Rect, _opacity: f32) {}

    /// The id of the page a click on this activity's header status opens; `None` when it opens nothing.
    fn header_status_page(&self) -> Option<&'static str> {
        None
    }

    /// Called once after the window exists, only when the activity is switched on: start listening here.
    fn on_start(&mut self, _context: &mut Context) {}

    fn on_timer(&mut self, _timer: TimerId, _context: &mut Context) {}

    fn on_open_changed(&mut self, _is_open: bool, _context: &mut Context) {}

    /// Whether the transient this activity shows right now is a control (a level bar to drag): the pointer over it does
    /// not open the notch, and its hover, press and drag arrive in `on_pointer`. Asked on every pointer event.
    fn takes_pointer(&self) -> bool {
        false
    }

    /// Pointer input over this activity's banner, or over its transient while `takes_pointer` says so, while the notch
    /// is collapsed; `area` is what `draw` got. A press on a transient captures the pointer, so `Moved` and `Released`
    /// keep arriving outside `area` until `Released` or `CaptureLost` ends the drag. `Left` means the pointer left.
    fn on_pointer(&mut self, _event: PointerEvent, _area: Rect, _context: &mut Context) {}

    /// Typing, delivered only while this activity holds the keyboard (`Context::take_keyboard`).
    fn on_key(&mut self, _key: KeyInput, _context: &mut Context) {}

    /// The keyboard went elsewhere without the activity releasing it: stop editing.
    fn on_keyboard_lost(&mut self, _context: &mut Context) {}

    fn on_notify(&mut self, _context: &mut Context) {}

    fn on_system_message(&mut self, _message: &SystemMessage, _context: &mut Context) {}

    /// Called on a started activity after another program changed settings.txt: re-read this activity's keys here.
    fn on_settings_changed(&mut self, _context: &mut Context) {}

    /// The language changed, or the notch moved to a monitor of another scale: rebuild any cached text. Called once per change, for started activities.
    fn on_language_changed(&mut self, _context: &mut Context) {}
}

/// The timer a `Flash` uses; an activity that also needs timers of its own starts from `TimerId(1)`.
pub const FLASH_TIMER: TimerId = TimerId(0);

/// Whether a transient is on screen. Showing it again while it is visible keeps it up for a fresh duration.
#[derive(Default)]
pub struct Flash {
    is_visible: bool,
}

impl Flash {
    #[cfg(test)]
    pub fn visible() -> Self {
        Self { is_visible: true }
    }

    pub fn is_visible(&self) -> bool {
        self.is_visible
    }

    pub fn show(&mut self, context: &mut Context, milliseconds: u32) {
        self.is_visible = true;
        context.set_timer(FLASH_TIMER, milliseconds);
        context.request_repaint();
    }

    /// Hides the flash when its timer fires; returns whether `timer` was the flash timer.
    pub fn on_timer(&mut self, timer: TimerId, context: &mut Context) -> bool {
        if timer != FLASH_TIMER {
            return false;
        }
        self.is_visible = false;
        context.kill_timer(FLASH_TIMER);
        context.request_repaint();
        true
    }
}

/// The initial report and repeated values are not changes worth announcing.
pub fn is_change(last: &mut Option<u32>, value: u32) -> bool {
    let previous = last.replace(value);
    previous.is_some_and(|previous| previous != value)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_first_value_is_only_the_starting_point() {
        let mut last = None;
        assert!(!is_change(&mut last, 70));
        assert_eq!(last, Some(70));
    }

    #[test]
    fn a_different_value_is_a_change_and_a_repeat_is_not() {
        let mut last = Some(70);
        assert!(!is_change(&mut last, 70));
        assert!(is_change(&mut last, 80));
        assert!(!is_change(&mut last, 80));
    }

    #[test]
    fn activity_timers_start_where_page_timers_end() {
        assert_eq!(ACTIVITY_TIMER_BASE, PAGE_TIMER_LIMIT);
    }
}
