//! Which system HUD answers a press of Windows' concealed volume and brightness flyout. One flyout serves both kinds
//! and says neither, so the notch guesses from what it saw; brightness keys have no virtual key, so brightness at its
//! limit is found only by exclusion and by what showed last.

use std::time::{Duration, Instant};

use windows::Win32::UI::WindowsAndMessaging::{KillTimer, SetTimer};

use super::{FLYOUT_WAIT_TIMER_ID, Notch};
use crate::{
    activity::{Activity, Presence, SystemMessage},
    log,
    page::Context,
};

/// A level change reaches the notch about 30 ms before the flyout's press, so a change this recent is that press.
const RECENT_CHANGE: Duration = Duration::from_millis(300);
/// How long a press with no recent change and no volume key waits for a late level change before using the HUD
/// shown last; a guess, since the order of a brightness change and its flyout press was never measured.
const WAIT_MILLISECONDS: u32 = 200;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum FlyoutReason {
    LevelChanged,
    VolumeKeyDown,
    ShownLast,
}

impl FlyoutReason {
    fn describe(self) -> &'static str {
        match self {
            Self::LevelChanged => "its level just changed",
            Self::VolumeKeyDown => "a volume key is down",
            Self::ShownLast => "it showed last",
        }
    }
}

/// What the choice knows of one shown system HUD.
#[derive(Clone, Copy, Debug)]
pub(super) struct HudFacts {
    pub(super) index: usize,
    /// How long ago it last showed for a level change it reported; `None` when it never did.
    pub(super) since_level_change: Option<Duration>,
    pub(super) answers_volume_keys: bool,
}

/// The HUD a flyout press goes to: the one whose level just changed (the newest), else the volume HUD while a volume
/// key is down, else the one that showed last; `None` when no shown HUD fits.
pub(super) fn choose_flyout_hud(
    huds: &[HudFacts],
    is_volume_key_down: bool,
    last_shown: Option<usize>,
) -> Option<(usize, FlyoutReason)> {
    let just_changed = huds
        .iter()
        .filter_map(|hud| {
            hud.since_level_change.filter(|&since| since <= RECENT_CHANGE).map(|since| (since, hud.index))
        })
        .min();
    if let Some((_, index)) = just_changed {
        return Some((index, FlyoutReason::LevelChanged));
    }
    if is_volume_key_down && let Some(hud) = huds.iter().find(|hud| hud.answers_volume_keys) {
        return Some((hud.index, FlyoutReason::VolumeKeyDown));
    }
    last_shown.filter(|&index| huds.iter().any(|hud| hud.index == index)).map(|index| (index, FlyoutReason::ShownLast))
}

/// What the notch remembers of the system HUDs between flyout presses.
#[derive(Default)]
pub(super) struct FlyoutTarget {
    /// When each system HUD last showed for a level it reported, by activity index.
    level_changes: Vec<(usize, Instant)>,
    last_shown: Option<usize>,
    /// A press waits for a late level change (`FLYOUT_WAIT_TIMER_ID` runs).
    is_waiting: bool,
}

impl FlyoutTarget {
    fn since_level_change(&self, index: usize, now: Instant) -> Option<Duration> {
        self.level_changes.iter().find(|&&(owner, _)| owner == index).map(|&(_, at)| now.duration_since(at))
    }

    fn record_level_change(&mut self, index: usize, now: Instant) {
        match self.level_changes.iter_mut().find(|(owner, _)| *owner == index) {
            Some(entry) => entry.1 = now,
            None => self.level_changes.push((index, now)),
        }
        self.last_shown = Some(index);
    }

    /// Makes every remembered level change `by` older, so a test needs no sleep.
    #[cfg(test)]
    pub(super) fn age_level_changes(&mut self, by: Duration) {
        for (_, at) in &mut self.level_changes {
            *at = at.checked_sub(by).expect("the clock started long enough ago");
        }
    }

    #[cfg(test)]
    pub(super) fn is_waiting(&self) -> bool {
        self.is_waiting
    }
}

impl Notch {
    /// Windows' flyout answered a key press; `is_volume_key_down` was read on the hook thread at that moment.
    pub fn flyout_shown(&mut self, is_volume_key_down: bool) {
        if self.flyout_target.is_waiting {
            if !is_volume_key_down {
                return;
            }
            self.stop_flyout_wait();
        }
        let huds = self.system_hud_facts(Instant::now());
        match choose_flyout_hud(&huds, is_volume_key_down, self.flyout_target.last_shown) {
            Some((_, FlyoutReason::ShownLast)) => {
                self.flyout_target.is_waiting = true;
                unsafe { SetTimer(Some(self.window), FLYOUT_WAIT_TIMER_ID, WAIT_MILLISECONDS, None) };
            }
            Some((index, reason)) => self.deliver_flyout_show(index, reason),
            None => log::debug("volume flyout: show for no system HUD (none has shown a level yet)"),
        }
    }

    /// No level change came while the press waited: the HUD shown last takes it.
    pub(super) fn flyout_wait_ended(&mut self) {
        self.stop_flyout_wait();
        let huds = self.system_hud_facts(Instant::now());
        match choose_flyout_hud(&huds, false, self.flyout_target.last_shown) {
            Some((index, reason)) => self.deliver_flyout_show(index, reason),
            None => log::debug("volume flyout: show for no system HUD (the one shown last is gone)"),
        }
    }

    fn stop_flyout_wait(&mut self) {
        self.flyout_target.is_waiting = false;
        let _ = unsafe { KillTimer(Some(self.window), FLYOUT_WAIT_TIMER_ID) };
    }

    fn system_hud_facts(&self, now: Instant) -> Vec<HudFacts> {
        self.activities
            .iter()
            .enumerate()
            .filter(|(_, slot)| slot.is_showing() && slot.activity.is_system_hud())
            .map(|(index, slot)| HudFacts {
                index,
                since_level_change: self.flyout_target.since_level_change(index, now),
                answers_volume_keys: slot.activity.answers_volume_keys(),
            })
            .collect()
    }

    fn deliver_flyout_show(&mut self, index: usize, reason: FlyoutReason) {
        log::debug(&format!(
            "volume flyout: show for {} ({})",
            self.activities[index].activity.id(),
            reason.describe()
        ));
        self.flyout_target.last_shown = Some(index);
        self.with_activity(index, |activity, context| activity.on_system_message(&SystemMessage::FlyoutShown, context));
        self.flush();
    }

    /// Runs an event hook on an activity and, when a shown system HUD answered it with a fresh level (it asked for a
    /// repaint and shows a transient), remembers that for the next flyout press.
    pub(super) fn with_activity_noting_level<R>(
        &mut self,
        index: usize,
        hook: impl FnOnce(&mut dyn Activity, &mut Context) -> R,
    ) -> R {
        let earlier_repaint = std::mem::take(&mut self.pending.repaint);
        let result = self.with_activity(index, hook);
        let slot = &self.activities[index];
        let showed_level = self.pending.repaint
            && slot.is_showing()
            && slot.activity.is_system_hud()
            && matches!(slot.activity.presence(), Some(Presence::Transient { .. }));
        self.pending.repaint |= earlier_repaint;
        if showed_level {
            self.flyout_target.record_level_change(index, Instant::now());
            if self.flyout_target.is_waiting {
                // The change already showed its HUD, which is the waiting press's answer.
                self.stop_flyout_wait();
                log::debug(&format!(
                    "volume flyout: show for {} (its level changed after the press)",
                    self.activities[index].activity.id()
                ));
            }
        }
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const VOLUME: usize = 0;
    const BRIGHTNESS: usize = 1;

    fn huds(volume_since: Option<u64>, brightness_since: Option<u64>) -> [HudFacts; 2] {
        [
            HudFacts {
                index: VOLUME,
                since_level_change: volume_since.map(Duration::from_millis),
                answers_volume_keys: true,
            },
            HudFacts {
                index: BRIGHTNESS,
                since_level_change: brightness_since.map(Duration::from_millis),
                answers_volume_keys: false,
            },
        ]
    }

    #[test]
    fn a_volume_press_that_changed_the_level_goes_to_volume_only() {
        let choice = choose_flyout_hud(&huds(Some(30), Some(5_000)), false, Some(BRIGHTNESS));
        assert_eq!(choice, Some((VOLUME, FlyoutReason::LevelChanged)));
    }

    #[test]
    fn a_brightness_press_that_changed_the_level_goes_to_brightness_even_with_volume_shown_last() {
        let choice = choose_flyout_hud(&huds(Some(900), Some(40)), false, Some(VOLUME));
        assert_eq!(choice, Some((BRIGHTNESS, FlyoutReason::LevelChanged)));
    }

    #[test]
    fn of_two_recent_changes_the_newer_takes_the_press() {
        let choice = choose_flyout_hud(&huds(Some(250), Some(20)), true, Some(VOLUME));
        assert_eq!(choice, Some((BRIGHTNESS, FlyoutReason::LevelChanged)));
    }

    #[test]
    fn a_volume_press_at_the_limit_with_the_key_down_goes_to_volume() {
        let choice = choose_flyout_hud(&huds(Some(4_000), Some(1_000)), true, Some(BRIGHTNESS));
        assert_eq!(choice, Some((VOLUME, FlyoutReason::VolumeKeyDown)));
    }

    #[test]
    fn a_brightness_press_at_the_limit_with_no_volume_key_goes_to_the_hud_shown_last() {
        let choice = choose_flyout_hud(&huds(Some(4_000), Some(2_000)), false, Some(BRIGHTNESS));
        assert_eq!(choice, Some((BRIGHTNESS, FlyoutReason::ShownLast)));
    }

    #[test]
    fn a_press_before_any_hud_ever_showed_goes_nowhere() {
        assert_eq!(choose_flyout_hud(&huds(None, None), false, None), None);
    }

    #[test]
    fn a_hud_shown_last_that_is_now_switched_off_takes_nothing() {
        let only_volume = [huds(None, None)[VOLUME]];
        assert_eq!(choose_flyout_hud(&only_volume, false, Some(BRIGHTNESS)), None);
    }

    #[test]
    fn a_volume_key_down_with_no_volume_hud_falls_back_to_the_hud_shown_last() {
        let only_brightness = [huds(None, None)[BRIGHTNESS]];
        assert_eq!(
            choose_flyout_hud(&only_brightness, true, Some(BRIGHTNESS)),
            Some((BRIGHTNESS, FlyoutReason::ShownLast))
        );
    }
}
