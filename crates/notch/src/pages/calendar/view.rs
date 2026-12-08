use super::dates::DayGrid;

/// How much of the calendar the left column shows, set by `calendar.view`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum View {
    #[default]
    Month,
    Week,
}

impl View {
    /// A missing or unknown word keeps `current`.
    pub fn from_setting(text: Option<&str>, current: View) -> View {
        match text.map(str::trim) {
            Some("month") => View::Month,
            Some("week") => View::Week,
            _ => current,
        }
    }

    pub fn grid_of(self, day: i64) -> DayGrid {
        match self {
            View::Month => DayGrid::month_of(day),
            View::Week => DayGrid::week_of(day),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_setting_picks_a_view_and_an_unknown_word_keeps_the_current_one() {
        assert_eq!(View::from_setting(Some("week"), View::Month), View::Week);
        assert_eq!(View::from_setting(Some(" month "), View::Week), View::Month);
        assert_eq!(View::from_setting(Some("year"), View::Week), View::Week);
        assert_eq!(View::from_setting(None, View::Week), View::Week);
    }

    #[test]
    fn each_view_builds_its_own_grid() {
        let today = 20_400;
        assert_eq!(View::Week.grid_of(today).day_count, 7);
        assert!(View::Month.grid_of(today).day_count >= 28);
    }
}
