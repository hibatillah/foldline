//! Lucide volume icons (ISC license, https://lucide.dev) as SVG path data on the 24 grid, and the pick by level.

use super::Icon;

const SPEAKER: &str = "M11 4.702a.705.705 0 0 0-1.203-.498L6.413 7.587A1.4 1.4 0 0 1 5.416 8H3a1 1 0 0 0-1 1v6a1 1 0 0 0 1 1h2.416a1.4 1.4 0 0 1 .997.413l3.383 3.384A.705.705 0 0 0 11 19.298z";
const SPEAKER_MUTED: &str = "M11 4.702a.7.7 0 0 0-1.203-.498L6.413 7.587A1.4 1.4 0 0 1 5.416 8H3a1 1 0 0 0-1 1v6a1 1 0 0 0 1 1h2.416a1.4 1.4 0 0 1 .997.413l3.383 3.384A.7.7 0 0 0 11 19.298z";
const INNER_WAVE: &str = "M16 9a5 5 0 0 1 0 6";
const OUTER_WAVE: &str = "M19.364 18.364a9 9 0 0 0 0-12.728";

/// The strokes of `icon`, each one SVG path; `None` for an icon that is not a volume icon.
pub(super) fn strokes(icon: Icon) -> Option<&'static [&'static str]> {
    Some(match icon {
        Icon::Volume => &[SPEAKER],
        Icon::VolumeLow => &[SPEAKER, INNER_WAVE],
        Icon::VolumeHigh => &[SPEAKER, INNER_WAVE, OUTER_WAVE],
        Icon::VolumeMuted => &[SPEAKER_MUTED, "m16.5 14.5 5-5", "m16.5 9.5 5 5"],
        _ => return None,
    })
}

/// The volume icon for an output at `level` (0.0 to 1.0): the muted cross when muted, otherwise the speaker with no
/// wave below 10 %, one wave from 10 % to 50 % and two above 50 %. The level is rounded to a whole percent the way
/// the bar's value text is, so 9.6 % reads "10" and gets one wave; exactly 10 % and exactly 50 % belong to the
/// one-wave icon.
pub fn volume_icon(level: f32, is_muted: bool) -> Icon {
    if is_muted {
        return Icon::VolumeMuted;
    }
    match (level * 100.0).round() as u32 {
        0..10 => Icon::Volume,
        10..=50 => Icon::VolumeLow,
        _ => Icon::VolumeHigh,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_muted_output_shows_the_cross_at_any_level() {
        for level in [0.0, 0.3, 1.0] {
            assert!(volume_icon(level, true) == Icon::VolumeMuted, "level {level}");
        }
    }

    #[test]
    fn below_ten_percent_the_speaker_has_no_wave() {
        assert!(volume_icon(0.0, false) == Icon::Volume);
        assert!(volume_icon(0.09, false) == Icon::Volume);
    }

    #[test]
    fn ten_to_fifty_percent_shows_one_wave_with_both_ends_included() {
        assert!(volume_icon(0.10, false) == Icon::VolumeLow);
        assert!(volume_icon(0.50, false) == Icon::VolumeLow);
    }

    #[test]
    fn above_fifty_percent_shows_two_waves() {
        assert!(volume_icon(0.51, false) == Icon::VolumeHigh);
        assert!(volume_icon(1.0, false) == Icon::VolumeHigh);
    }

    #[test]
    fn the_level_is_rounded_to_a_whole_percent_before_the_pick() {
        assert!(volume_icon(0.0951, false) == Icon::VolumeLow, "9.51 % shows as 10");
        assert!(volume_icon(0.0949, false) == Icon::Volume, "9.49 % shows as 9");
        assert!(volume_icon(0.504, false) == Icon::VolumeLow, "50.4 % shows as 50");
        assert!(volume_icon(0.506, false) == Icon::VolumeHigh, "50.6 % shows as 51");
    }
}
