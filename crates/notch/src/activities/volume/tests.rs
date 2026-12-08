use super::*;

#[test]
fn the_volume_is_shown_as_a_percentage() {
    assert_eq!(value_text(0.42), "42");
    assert_eq!(value_text(1.0), "100");
    assert_eq!(value_text(0.0), "0");
}

#[test]
fn a_muted_output_stays_as_an_icon_badge_after_its_level_message_ends() {
    let mut activity = VolumeActivity::new();
    assert_eq!(activity.presence(), None);
    activity.is_muted = true;
    assert_eq!(activity.presence(), Some(Presence::Badge { width: Icon::VolumeMuted.size() }));
    activity.flash = Flash::visible();
    assert_eq!(activity.presence(), Some(Presence::Transient { width: ui::LEVEL_WIDTH }));
}

#[test]
fn muting_and_a_volume_change_show_the_same_level_message() {
    let mut activity = VolumeActivity::new();
    activity.flash = Flash::visible();
    let unmuted = activity.presence();
    activity.is_muted = true;
    assert_eq!(activity.presence(), unmuted);
}

#[test]
fn the_level_bar_is_a_control_but_the_muted_badge_is_not() {
    let mut activity = VolumeActivity::new();
    activity.is_muted = true;
    assert!(!activity.takes_pointer());
    activity.flash = Flash::visible();
    assert!(activity.takes_pointer());
}

#[test]
fn dragging_above_zero_unmutes_but_dragging_to_zero_does_not() {
    assert!(should_unmute(0.37, true));
    assert!(!should_unmute(0.0, true));
    assert!(!should_unmute(0.37, false));
}

#[test]
fn a_reported_level_is_a_change_only_when_it_differs_from_the_bar() {
    let mut activity = VolumeActivity::sample(0.5, false);
    assert_eq!(activity.accept_reported(0.5, false), Some(false));
    assert_eq!(activity.accept_reported(0.51, false), Some(true));
    assert_eq!(activity.accept_reported(0.51, true), Some(true));
    assert_eq!((activity.volume, activity.is_muted), (0.51, true));
}

#[test]
fn a_repeated_level_is_not_written_again_until_a_report_resets_it() {
    let mut activity = VolumeActivity::sample(0.5, false);
    activity.last_written_level = Some(0.37);
    activity.write_level(0.37);
    assert_eq!(activity.last_written_level, Some(0.37));
    activity.accept_reported(0.6, false);
    assert_eq!(activity.last_written_level, None);
}

#[test]
fn the_pointer_wins_over_reports_while_dragging() {
    let mut activity = VolumeActivity::sample(0.37, false);
    let area = Rect::new(0.0, 0.0, ui::LEVEL_WIDTH, 32.0);
    activity.pointer.on_pointer(PointerEvent::Pressed(Point::new(60.0, 16.0)), area);
    assert_eq!(activity.accept_reported(0.8, false), None);
    assert_eq!(activity.volume, 0.37);
    activity.pointer.on_pointer(PointerEvent::Released(Point::new(60.0, 16.0)), area);
    assert_eq!(activity.accept_reported(0.8, false), Some(true));
}

#[test]
fn an_open_notch_closes_for_a_volume_change_but_a_collapsed_one_does_not() {
    let mut activity = VolumeActivity::sample(0.5, false);
    let changed = activity.accept_reported(0.6, false).unwrap();
    assert!(!closes_open_notch(activity.is_open, changed));
    activity.is_open = true;
    assert!(closes_open_notch(activity.is_open, changed));
    let repeat = activity.accept_reported(0.6, false).unwrap();
    assert!(!closes_open_notch(activity.is_open, repeat));
}

#[test]
fn volume_is_a_system_hud_that_overrides_the_hiding_words() {
    assert!(VolumeActivity::new().is_system_hud());
}

#[test]
fn volume_answers_the_flyout_shown_for_a_volume_key() {
    assert!(VolumeActivity::new().answers_volume_keys());
}

#[test]
fn an_unmuted_output_shows_only_its_level_message() {
    let mut activity = VolumeActivity::new();
    activity.flash = Flash::visible();
    assert_eq!(activity.presence(), Some(Presence::Transient { width: ui::LEVEL_WIDTH }));
}

#[test]
fn muted_ranks_after_the_wave_and_caps_lock() {
    assert_eq!(VolumeActivity::new().header_status_rank(), 2);
    assert_eq!(VolumeActivity::new().header_status_page(), None);
}

#[test]
fn the_level_bar_icon_follows_the_dragged_level_before_the_system_reports_it() {
    let mut activity = VolumeActivity::sample(0.8, false);
    let area = Rect::new(0.0, 0.0, ui::LEVEL_WIDTH, 32.0);
    let mut icons = Vec::new();
    for x in [3.0, 40.0, 56.0, 62.0, 120.0] {
        let event = PointerEvent::Moved(Point::new(x, 16.0));
        activity.pointer.on_pointer(PointerEvent::Pressed(Point::new(x, 16.0)), area);
        let level = activity.pointer.on_pointer(event, area).level.expect("a drag sets a level");
        activity.follow_drag(level);
        icons.push(volume_icon(activity.volume, activity.is_muted));
    }
    assert!(icons.first() == Some(&Icon::Volume) && icons.last() == Some(&Icon::VolumeHigh), "{}", icons.len());
    assert!(icons.contains(&Icon::VolumeLow), "the middle of the bar shows one wave");
}

#[test]
fn a_muted_level_bar_keeps_the_cross_at_any_level() {
    let mut activity = VolumeActivity::sample(0.4, true);
    activity.follow_drag(0.9);
    assert!(volume_icon(activity.volume, activity.is_muted) == Icon::VolumeMuted);
}

#[test]
fn the_header_shows_nothing_for_an_unmuted_output_without_a_recent_change() {
    let activity = VolumeActivity::new();
    assert_eq!(activity.header_status_width(), None);
    assert!(activity.header_icon().is_none());
}

#[test]
fn a_change_in_an_open_notch_puts_the_level_icon_in_the_header_until_it_ends() {
    let mut activity = VolumeActivity::sample(0.3, false);
    activity.is_open = true;
    assert!(activity.header_indicator.on_change(activity.is_open));
    assert!(activity.header_icon() == Some(Icon::VolumeLow));
    assert_eq!(activity.header_status_width(), Some(Icon::VolumeLow.size()));
    activity.header_indicator.hide();
    assert_eq!(activity.header_status_width(), None);
}

#[test]
fn the_header_icon_tracks_the_level_while_the_indicator_shows() {
    let mut activity = VolumeActivity::sample(0.3, false);
    activity.header_indicator = header_indicator::HeaderIndicator::visible();
    activity.accept_reported(0.8, false);
    assert!(activity.header_icon() == Some(Icon::VolumeHigh));
}

#[test]
fn a_collapsed_notch_never_has_a_header_indicator() {
    let mut activity = VolumeActivity::sample(0.3, false);
    activity.is_open = false;
    assert!(!activity.header_indicator.on_change(activity.is_open));
    assert_eq!(activity.header_status_width(), None);
}

#[test]
fn a_muted_output_keeps_its_header_cross_with_no_recent_change() {
    let activity = VolumeActivity::sample(0.3, true);
    assert!(activity.header_icon() == Some(Icon::VolumeMuted));
    assert_eq!(activity.header_status_width(), Some(Icon::VolumeMuted.size()));
}

#[test]
fn the_flyout_shows_the_level_again_without_changing_it() {
    let mut activity = VolumeActivity::sample(1.0, false);
    assert_eq!(activity.accept_reported(1.0, false), Some(false), "a key at 100 % reports no change");
    assert!(activity.repeats_on_flyout());
    assert_eq!((activity.volume, activity.is_muted), (1.0, false));
}

#[test]
fn the_flyout_shows_nothing_before_the_endpoint_gave_a_level() {
    let activity = VolumeActivity::new();
    assert!(!activity.repeats_on_flyout());
}
