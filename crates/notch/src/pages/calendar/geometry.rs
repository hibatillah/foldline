//! Where the day grid, its cells and the event cards sit; the left column starts at the top of the page and the events fill its height.

use super::dates::DayGrid;
use super::{COLUMN_GAP, LEFT_WIDTH, view::View};
use crate::{
    gfx::{Point, Rect},
    page::DEFAULT_CONTENT_HEIGHT,
};

pub(super) const CELL_WIDTH: f32 = 26.0;
pub(super) const CELL_HEIGHT: f32 = 20.0;
pub(super) const CIRCLE_SIZE: f32 = 20.0;
pub(super) const HEADER_HEIGHT: f32 = 24.0;
pub(super) const WEEKDAY_HEIGHT: f32 = 12.0;
/// Month line to weekday letters: a 2 px margin and the 6 px column gap.
const HEADER_GAP: f32 = 8.0;
/// Weekday letters to the first row of dates.
const WEEKDAY_GAP: f32 = 6.0;
pub(super) const ROW_HEIGHT: f32 = 34.0;
pub(super) const ROW_GAP: f32 = 5.0;
/// One wheel notch scrolls one card.
pub(super) const WHEEL_NOTCH_DISTANCE: f32 = ROW_HEIGHT + ROW_GAP;

pub(super) fn widest_form(text: &str) -> String {
    text.chars().map(|character| if character.is_ascii_digit() { '0' } else { character }).collect()
}

/// Height of the left column: the month line, the weekday letters and the rows of the month.
pub(super) fn left_height(rows: usize) -> f32 {
    HEADER_HEIGHT + HEADER_GAP + WEEKDAY_HEIGHT + WEEKDAY_GAP + rows as f32 * CELL_HEIGHT
}

/// The month page is as high as its grid, so no space is left under the dates; the week page keeps the default height.
/// The events list fills the page, so this is also the height of its viewport.
pub(super) fn content_height(rows: usize, view: View) -> f32 {
    match view {
        View::Month => left_height(rows),
        View::Week => DEFAULT_CONTENT_HEIGHT,
    }
}

/// The cards stacked end to end.
pub(super) fn stack_height(row_count: usize) -> f32 {
    row_count as f32 * ROW_HEIGHT + row_count.saturating_sub(1) as f32 * ROW_GAP
}

/// How far the list can scroll: zero while the cards fit the viewport.
pub(super) fn max_scroll(row_count: usize, viewport_height: f32) -> f32 {
    (stack_height(row_count) - viewport_height).max(0.0)
}

/// The viewport sits on the bottom of the page, right of the left column.
pub(super) fn events_area(bounds: Rect, viewport_height: f32) -> Rect {
    Rect::new(bounds.left + (LEFT_WIDTH + COLUMN_GAP), bounds.bottom - viewport_height, bounds.right, bounds.bottom)
}

/// The month line and the year, on the top of the page.
pub(super) fn header(bounds: Rect) -> Rect {
    Rect::new(bounds.left, bounds.top, bounds.left + LEFT_WIDTH, bounds.top + HEADER_HEIGHT)
}

/// The row of weekday letters, 8 px under the month line.
pub(super) fn weekday_row(bounds: Rect) -> Rect {
    let top = header(bounds).bottom + HEADER_GAP;
    Rect::new(bounds.left, top, bounds.left + 7.0 * CELL_WIDTH, top + WEEKDAY_HEIGHT)
}

/// The cell of grid position `cell` (0 is the Monday of the first row), the first row 6 px under the letters.
pub(super) fn day_cell(cell: usize, bounds: Rect) -> Rect {
    let (row, column) = (cell / 7, cell % 7);
    let top = weekday_row(bounds).bottom + WEEKDAY_GAP + row as f32 * CELL_HEIGHT;
    let left = bounds.left + column as f32 * CELL_WIDTH;
    Rect::new(left, top, left + CELL_WIDTH, top + CELL_HEIGHT)
}

/// The 20 px circle inside a cell.
pub(super) fn day_circle(cell: Rect) -> Rect {
    let inset = (cell.width() - CIRCLE_SIZE) / 2.0;
    Rect::new(cell.left + inset, cell.top, cell.right - inset, cell.bottom)
}

/// The grid position under `point`; only cells that hold a day count.
pub(super) fn day_at(point: Point, grid: &DayGrid, bounds: Rect) -> Option<usize> {
    (grid.leading..grid.leading + grid.day_count as usize).find(|&cell| day_cell(cell, bounds).contains(point))
}

/// Card `position` of the list, moved up by `scroll`; the list starts at the top of the viewport.
pub(super) fn row_rect(position: usize, scroll: f32, bounds: Rect, viewport_height: f32) -> Rect {
    let area = events_area(bounds, viewport_height);
    let top = area.top + (position as f32 * (ROW_HEIGHT + ROW_GAP) - scroll);
    Rect::new(area.left, top, area.right, top + ROW_HEIGHT)
}

#[cfg(test)]
mod tests {
    use super::super::dates::{DayGrid, days_from_civil};
    use super::*;
    use crate::page::DEFAULT_CONTENT_HEIGHT;

    const BOUNDS: Rect = Rect::new(0.0, 0.0, 508.0, 150.0);
    const MONTH_VIEWPORT: f32 = 150.0;

    #[test]
    fn the_month_page_is_as_high_as_its_grid_for_four_five_and_six_rows() {
        assert_eq!(left_height(1), 70.0);
        for (rows, height) in [(4, 130.0), (5, 150.0), (6, 170.0)] {
            assert_eq!(left_height(rows), height, "{rows} rows");
            assert_eq!(content_height(rows, View::Month), height, "{rows} rows");
        }
    }

    #[test]
    fn the_week_view_is_as_tall_as_the_default_page_and_its_list_scrolls() {
        assert_eq!(content_height(1, View::Week), DEFAULT_CONTENT_HEIGHT);
        assert_eq!(max_scroll(4, content_height(1, View::Week)), stack_height(4) - 86.0);
        assert!(left_height(1) < DEFAULT_CONTENT_HEIGHT, "the week row fits the page");
    }

    #[test]
    fn the_month_list_scrolls_by_what_the_page_height_cannot_show() {
        assert_eq!(max_scroll(0, MONTH_VIEWPORT), 0.0);
        assert_eq!(max_scroll(3, MONTH_VIEWPORT), 0.0, "three cards (112 px) fit 150 px");
        assert_eq!(max_scroll(4, MONTH_VIEWPORT), 151.0 - 150.0);
        assert_eq!(max_scroll(4, content_height(4, View::Month)), 151.0 - 130.0, "a shorter page scrolls sooner");
        assert_eq!(max_scroll(9, content_height(6, View::Month)), stack_height(9) - 170.0);
    }

    #[test]
    fn the_week_list_scrolls_past_two_cards() {
        let week = content_height(1, View::Week);
        assert_eq!(max_scroll(2, week), 0.0);
        assert_eq!(max_scroll(3, week), 26.0);
        assert_eq!(max_scroll(4, week), 65.0);
    }

    #[test]
    fn the_fourth_card_shows_by_the_rest_of_the_page_height() {
        let fourth = row_rect(3, 0.0, BOUNDS, MONTH_VIEWPORT);
        assert_eq!(BOUNDS.bottom - fourth.top, 150.0 - 3.0 * 39.0);
        assert_eq!(fourth.height(), 34.0);
        assert_eq!(row_rect(0, 0.0, BOUNDS, MONTH_VIEWPORT).top, BOUNDS.top);
    }

    #[test]
    fn the_cards_start_at_the_top_of_the_viewport_and_move_up_with_the_scroll() {
        let tall = Rect::new(0.0, 0.0, 508.0, 170.0);
        let first = row_rect(0, 0.0, tall, 170.0);
        assert_eq!(first.top, tall.top);
        assert_eq!(row_rect(1, 0.0, tall, 170.0).top - first.bottom, ROW_GAP);
        assert_eq!(row_rect(2, 39.0, tall, 170.0).top, row_rect(1, 0.0, tall, 170.0).top);
    }

    #[test]
    fn the_month_hangs_from_the_top_edge_with_the_weekday_letters_and_the_dates_under_the_month_line() {
        let first_row = day_cell(0, BOUNDS);
        assert_eq!(first_row.left, BOUNDS.left);
        assert_eq!(day_cell(6, BOUNDS).right, 7.0 * CELL_WIDTH);
        assert_eq!(weekday_row(BOUNDS).bottom + 6.0, first_row.top);
        assert_eq!(header(BOUNDS).bottom + 8.0, weekday_row(BOUNDS).top);
        assert_eq!(header(BOUNDS).height(), HEADER_HEIGHT);
        assert_eq!(day_cell(7, BOUNDS).top, first_row.bottom);
        assert_eq!(day_circle(first_row).width(), CIRCLE_SIZE);
    }

    #[test]
    fn the_month_title_starts_at_the_top_of_the_page_for_four_five_and_six_rows() {
        for rows in [4, 5, 6] {
            let page = Rect::new(0.0, 0.0, 508.0, content_height(rows, View::Month));
            assert_eq!(header(page).top, page.top, "{rows} rows");
            let last_row = day_cell((rows - 1) * 7, page);
            assert_eq!(last_row.bottom, page.top + left_height(rows), "{rows} rows");
            assert!(last_row.bottom <= page.bottom, "{rows} rows fit the page");
        }
    }

    #[test]
    fn no_month_leaves_space_under_the_last_row_and_the_events_fill_the_page() {
        for rows in [4, 5, 6] {
            let page = Rect::new(0.0, 0.0, 508.0, content_height(rows, View::Month));
            assert_eq!(day_cell((rows - 1) * 7, page).bottom, page.bottom, "{rows} rows");
            let area = events_area(page, content_height(rows, View::Month));
            assert_eq!((area.top, area.bottom), (page.top, page.bottom), "{rows} rows");
        }
        let week = Rect::new(0.0, 0.0, 508.0, content_height(1, View::Week));
        assert!(day_cell(0, week).bottom <= week.bottom);
    }

    #[test]
    fn a_press_finds_only_the_days_of_the_month() {
        let month = DayGrid::month_of(days_from_civil(2026, 11, 13));
        let first = day_cell(month.leading, BOUNDS);
        assert_eq!(day_at(Point::new(first.center_x(), first.center_y()), &month, BOUNDS), Some(month.leading));
        let blank = day_cell(0, BOUNDS);
        assert_eq!(day_at(Point::new(blank.center_x(), blank.center_y()), &month, BOUNDS), None);
        assert_eq!(day_at(Point::new(LEFT_WIDTH + 40.0, 100.0), &month, BOUNDS), None);
    }

    #[test]
    fn the_events_sit_16_px_to_the_right_of_the_left_column_on_the_bottom() {
        let area = events_area(BOUNDS, MONTH_VIEWPORT);
        assert_eq!(area.left, LEFT_WIDTH + COLUMN_GAP);
        assert_eq!((area.right, area.bottom, area.height()), (BOUNDS.right, BOUNDS.bottom, MONTH_VIEWPORT));
    }

    #[test]
    fn the_widest_form_keeps_the_shape_and_drops_the_digits() {
        assert_eq!(widest_form("in 12m"), "in 00m");
    }
}
