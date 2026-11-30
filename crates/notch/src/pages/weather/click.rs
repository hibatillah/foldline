//! The hour and day cells as buttons: which cell is under the pointer, and which one a click marks as selected.

use super::{WeatherPage, WeatherTarget, draw::COLUMNS};
use crate::{
    gfx::{Point, Rect},
    page::Frame,
};

/// The cell whose area holds `point`, left to right; the gaps between cells hold none.
pub(super) fn column_at(bounds: Rect, point: Point) -> Option<usize> {
    (0..COLUMNS).find(|&column| WeatherPage::column_area(bounds, column).contains(point))
}

impl WeatherPage {
    /// The cell under `point` that has something to show.
    pub(super) fn cell_at(&self, frame: &Frame, point: Point) -> Option<usize> {
        let column = column_at(frame.bounds, point)?;
        self.has_cell(column).then_some(column)
    }

    /// Today: an hour of the forecast. Week: a day of it.
    fn has_cell(&self, column: usize) -> bool {
        let Some(forecast) = self.forecast.as_ref() else { return false };
        if self.shows_days {
            forecast.days.get(column).is_some()
        } else {
            forecast.hours.get(forecast.first_hour_index(self.now()) + column).is_some()
        }
    }

    /// Marks `column` as the selected cell; false when it already was, so nothing needs repainting.
    pub(super) fn select_cell(&mut self, column: usize) -> bool {
        self.selected_cell.replace(column) != Some(column)
    }

    /// Today becomes Week and back; the cells change meaning, so the selection and the hover go.
    pub(super) fn toggle_view(&mut self) {
        self.shows_days = !self.shows_days;
        self.selected_cell = None;
        if matches!(self.hover.get(), Some(WeatherTarget::Cell(_))) {
            self.hover.clear();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pages::weather::{CONTENT_HEIGHT, CONTENT_WIDTH};

    const BOUNDS: Rect = Rect::new(0.0, 0.0, CONTENT_WIDTH, CONTENT_HEIGHT);

    #[test]
    fn a_point_in_a_cell_finds_its_column() {
        for column in 0..COLUMNS {
            let area = WeatherPage::column_area(BOUNDS, column);
            assert_eq!(column_at(BOUNDS, Point::new(area.center_x(), area.center_y())), Some(column));
        }
    }

    #[test]
    fn the_left_column_and_the_gaps_hit_no_cell() {
        let first = WeatherPage::column_area(BOUNDS, 0);
        let second = WeatherPage::column_area(BOUNDS, 1);
        assert_eq!(column_at(BOUNDS, Point::new(40.0, 40.0)), None);
        assert_eq!(column_at(BOUNDS, Point::new((first.right + second.left) / 2.0, 40.0)), None);
    }

    #[test]
    fn a_click_selects_the_cell_and_another_click_moves_the_selection() {
        let mut page = WeatherPage::sample(false);
        assert_eq!(page.selected_cell, None);
        assert!(page.select_cell(2));
        assert_eq!(page.selected_cell, Some(2));
        assert!(page.select_cell(4));
        assert_eq!(page.selected_cell, Some(4));
    }

    #[test]
    fn a_click_on_the_selected_cell_keeps_it_selected_and_asks_for_no_repaint() {
        let mut page = WeatherPage::sample(false);
        page.select_cell(3);
        assert!(!page.select_cell(3));
        assert_eq!(page.selected_cell, Some(3));
    }

    #[test]
    fn switching_between_today_and_week_clears_the_selection() {
        let mut page = WeatherPage::sample(false);
        page.select_cell(1);
        page.toggle_view();
        assert!(page.shows_days);
        assert_eq!(page.selected_cell, None);
        page.select_cell(1);
        page.toggle_view();
        assert!(!page.shows_days);
        assert_eq!(page.selected_cell, None);
    }

    #[test]
    fn a_cell_without_data_cannot_be_hit() {
        let page = WeatherPage::sample(false);
        assert!(page.has_cell(0));
        assert!(!page.has_cell(COLUMNS + 40));
        assert!(!WeatherPage::new().has_cell(0));
    }
}
