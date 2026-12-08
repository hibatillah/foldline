use super::{WeatherPage, WeatherTarget};
use crate::page::{Context, Frame, PointerEvent};

impl WeatherPage {
    pub(super) fn handle_pointer(&mut self, event: PointerEvent, frame: &Frame, context: &mut Context) {
        let is_available = self.forecast.is_some() && !self.is_offline;
        let toggle = Self::toggle_area(frame.bounds);
        match event {
            PointerEvent::Moved(point) => {
                let target = if !is_available {
                    None
                } else if toggle.contains(point) {
                    Some(WeatherTarget::Toggle)
                } else {
                    self.cell_at(frame, point).map(WeatherTarget::Cell)
                };
                if self.hover.set(target) {
                    context.request_repaint();
                }
            }
            PointerEvent::Pressed(point) if frame.is_open() && is_available => {
                if toggle.contains(point) {
                    self.toggle_view();
                    context.request_repaint();
                } else if let Some(cell) = self.cell_at(frame, point)
                    && self.select_cell(cell)
                {
                    context.request_repaint();
                }
            }
            PointerEvent::Left | PointerEvent::CaptureLost if self.hover.clear() => context.request_repaint(),
            _ => {}
        }
    }
}
