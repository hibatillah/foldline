//! The command line, read once by the host at start-up; the only argument is `--updated`, and anything else is ignored.

use std::sync::atomic::{AtomicBool, Ordering};

/// The in-app updater relaunches the notch with this argument after the installer finished.
const UPDATED_ARGUMENT: &str = "--updated";

static WAS_UPDATED: AtomicBool = AtomicBool::new(false);

/// Whether `arguments` (without the program path) name the relaunch after an update.
fn is_update_relaunch<I>(arguments: I) -> bool
where
    I: IntoIterator,
    I::Item: AsRef<str>,
{
    arguments.into_iter().any(|argument| argument.as_ref() == UPDATED_ARGUMENT)
}

/// Called once by `host::run`, before any activity starts.
pub(crate) fn read_at_start() {
    // `args_os` with a lossy conversion, because `args` panics on an argument that is not valid Unicode.
    let arguments = std::env::args_os().skip(1).map(|argument| argument.to_string_lossy().into_owned());
    let was_updated = is_update_relaunch(arguments);
    if was_updated {
        crate::log::debug("started with --updated");
    }
    WAS_UPDATED.store(was_updated, Ordering::Relaxed);
}

/// Whether this run was started by the in-app updater right after it installed a new version.
pub fn was_updated() -> bool {
    WAS_UPDATED.load(Ordering::Relaxed)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_updated_argument_marks_a_relaunch_after_an_update() {
        assert!(is_update_relaunch(["--updated"]));
    }

    #[test]
    fn the_updated_argument_counts_among_other_arguments() {
        assert!(is_update_relaunch(["--unknown", "--updated"]));
    }

    #[test]
    fn a_start_without_arguments_is_not_a_relaunch_after_an_update() {
        assert!(!is_update_relaunch(Vec::<String>::new()));
    }

    #[test]
    fn unknown_arguments_and_lookalikes_are_ignored() {
        assert!(!is_update_relaunch(["--update", "updated", "--UPDATED", "--updated=1"]));
    }
}
