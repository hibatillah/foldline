//! A press of Windows' concealed flyout reaches one system HUD, never both.

use std::time::Duration;

use windows::Win32::UI::WindowsAndMessaging::KillTimer;

use super::*;
use crate::activity::SystemMessage;

#[derive(Default)]
struct HudState {
    presence: Cell<Option<Presence>>,
    flyout_shows: Cell<u32>,
}

/// A stand-in for the volume or brightness activity: a notify is a level change, and both answers flash a level.
struct LevelHud {
    id: &'static str,
    answers_volume_keys: bool,
    state: Rc<HudState>,
}

impl LevelHud {
    fn flash(&self, context: &mut Context) {
        self.state.presence.set(Some(Presence::Transient { width: 150.0 }));
        context.request_repaint();
    }
}

impl Activity for LevelHud {
    fn id(&self) -> &'static str {
        self.id
    }

    fn is_system_hud(&self) -> bool {
        true
    }

    fn answers_volume_keys(&self) -> bool {
        self.answers_volume_keys
    }

    fn presence(&self) -> Option<Presence> {
        self.state.presence.get()
    }

    fn draw(&self, _canvas: &Canvas, _area: Rect, _opacity: f32) {}

    fn on_notify(&mut self, context: &mut Context) {
        self.flash(context);
    }

    fn on_system_message(&mut self, message: &SystemMessage, context: &mut Context) {
        if *message == SystemMessage::FlyoutShown {
            self.state.flyout_shows.set(self.state.flyout_shows.get() + 1);
            self.flash(context);
        }
    }
}

const VOLUME: usize = 0;
const BRIGHTNESS: usize = 1;

fn hud_rig() -> (Notch, Rc<HudState>, Rc<HudState>) {
    let (volume, brightness) = (Rc::new(HudState::default()), Rc::new(HudState::default()));
    let mut notch = configured_rig(
        SampleOptions::default(),
        Settings::at(None),
        vec![
            Box::new(LevelHud { id: "speaker_level", answers_volume_keys: true, state: volume.clone() }),
            Box::new(LevelHud { id: "screen_level", answers_volume_keys: false, state: brightness.clone() }),
        ],
    );
    for slot in &mut notch.activities {
        slot.is_started = true;
    }
    settle(&mut notch);
    (notch, volume, brightness)
}

/// The brightness level changed a second ago and its bar has gone.
fn brightness_changed_a_second_ago(notch: &mut Notch, brightness: &HudState) {
    notch.activity_notified(BRIGHTNESS);
    brightness.presence.set(None);
    notch.flyout_target.age_level_changes(Duration::from_secs(1));
}

fn wait_timer_was_armed(notch: &Notch) -> bool {
    unsafe { KillTimer(Some(notch.window), FLYOUT_WAIT_TIMER_ID) }.is_ok()
}

#[test]
fn a_volume_key_press_that_changes_the_level_never_flashes_brightness() {
    let (mut notch, volume, brightness) = hud_rig();
    brightness_changed_a_second_ago(&mut notch, &brightness);
    notch.activity_notified(VOLUME);
    notch.flyout_shown(false);
    assert_eq!((volume.flyout_shows.get(), brightness.flyout_shows.get()), (1, 0));
    assert_eq!(brightness.presence.get(), None, "brightness stays hidden");
}

#[test]
fn a_volume_press_at_full_volume_with_the_key_down_shows_volume_although_brightness_showed_last() {
    let (mut notch, volume, brightness) = hud_rig();
    brightness_changed_a_second_ago(&mut notch, &brightness);
    notch.flyout_shown(true);
    assert_eq!((volume.flyout_shows.get(), brightness.flyout_shows.get()), (1, 0));
}

#[test]
fn a_press_at_the_limit_with_no_volume_key_waits_then_shows_the_hud_shown_last_and_leaves_no_timer() {
    let (mut notch, volume, brightness) = hud_rig();
    brightness_changed_a_second_ago(&mut notch, &brightness);
    notch.flyout_shown(false);
    assert_eq!(brightness.flyout_shows.get(), 0, "the press waits for a late level change");
    assert!(notch.flyout_target.is_waiting());
    notch.timer_fired(FLYOUT_WAIT_TIMER_ID);
    assert_eq!((volume.flyout_shows.get(), brightness.flyout_shows.get()), (0, 1));
    assert!(!wait_timer_was_armed(&notch), "the wait timer stopped");
}

#[test]
fn a_level_change_that_arrives_after_its_press_answers_the_press_and_stops_the_wait() {
    let (mut notch, volume, brightness) = hud_rig();
    notch.activity_notified(VOLUME);
    volume.presence.set(None);
    notch.flyout_target.age_level_changes(Duration::from_secs(1));
    notch.flyout_shown(false);
    notch.activity_notified(BRIGHTNESS);
    assert!(!notch.flyout_target.is_waiting());
    assert!(!wait_timer_was_armed(&notch), "the wait timer stopped");
    assert_eq!(volume.presence.get(), None, "volume, shown last, stays hidden");
    assert_eq!(
        (volume.flyout_shows.get(), brightness.flyout_shows.get()),
        (0, 0),
        "the change itself showed brightness"
    );
}

#[test]
fn a_press_before_any_hud_showed_a_level_shows_nothing() {
    let (mut notch, volume, brightness) = hud_rig();
    notch.flyout_shown(false);
    assert_eq!((volume.flyout_shows.get(), brightness.flyout_shows.get()), (0, 0));
    assert!(!wait_timer_was_armed(&notch));
}
