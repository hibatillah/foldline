//! "Updated to <version>" once, when the in-app updater relaunched the notch with `--updated`.

use crate::i18n::tr;

use crate::{
    activity::{Activity, Flash, Presence},
    gfx::{Canvas, Color, Rect},
    page::{Context, TimerId},
    platform::launch_arguments,
    ui::{self, Icon},
};

/// Longer than the 1.2 s of "Copied": the notch has just appeared, so the eye needs a moment to find it.
const SHOW_MILLISECONDS: u32 = 3000;
const RUNNING_VERSION: &str = env!("CARGO_PKG_VERSION");

fn message(version: &str) -> String {
    tr!("updated.to_version", version = version).into_owned()
}

pub struct UpdatedActivity {
    flash: Flash,
    text: String,
    width: f32,
}

impl UpdatedActivity {
    pub fn new() -> Self {
        Self { flash: Flash::default(), text: String::new(), width: 0.0 }
    }
}

impl Activity for UpdatedActivity {
    fn id(&self) -> &'static str {
        "updated"
    }

    fn presence(&self) -> Option<Presence> {
        self.flash.is_visible().then_some(Presence::Transient { width: self.width })
    }

    fn is_notice(&self, _presence: Option<Presence>) -> bool {
        self.flash.is_visible()
    }

    fn draw(&self, canvas: &Canvas, area: Rect, opacity: f32) {
        ui::draw_message(canvas, area, opacity, Icon::CircleCheck, Color::WHITE, &self.text, None);
    }

    fn on_start(&mut self, context: &mut Context) {
        if !launch_arguments::was_updated() {
            return;
        }
        self.text = message(RUNNING_VERSION);
        self.width = ui::message_width(context.fonts(), &self.text, None);
        self.flash.show(context, SHOW_MILLISECONDS);
    }

    fn on_timer(&mut self, timer: TimerId, context: &mut Context) {
        self.flash.on_timer(timer, context);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_message_names_the_version_that_was_installed() {
        assert_eq!(message("0.8.0"), "Updated to 0.8.0");
    }

    #[test]
    fn the_update_message_reads_in_indonesian() {
        store::language::with_override(store::language::Language::Indonesian, || {
            assert_eq!(message("0.8.0"), "Diperbarui ke 0.8.0");
        });
    }

    #[test]
    fn nothing_shows_in_the_pill_before_or_after_the_message() {
        assert_eq!(UpdatedActivity::new().presence(), None);
    }

    #[test]
    fn the_message_takes_over_the_pill_while_it_shows() {
        let mut activity = UpdatedActivity::new();
        activity.width = 120.0;
        activity.flash = Flash::visible();
        assert_eq!(activity.presence(), Some(Presence::Transient { width: 120.0 }));
    }
}
