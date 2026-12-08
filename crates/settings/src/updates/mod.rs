//! Checking GitHub for a newer release and installing it: the state the About page shows and the one background run
//! that changes it.

mod assets;
mod checksum;
mod fetch;
mod install;
mod version_order;

use std::sync::Mutex;

use gpui::App;

use crate::version::displayed_version;

/// What the About page shows about the last check.
#[derive(Clone, Debug, PartialEq)]
pub enum CheckState {
    Idle,
    Checking,
    UpToDate,
    /// The newer release's version, without its `v`.
    Available {
        version: String,
    },
    Failed,
    /// The installer of this version is being downloaded and checked.
    Downloading {
        version: String,
    },
    /// The installer is checked and about to start.
    Installing,
    /// The update was found but could not be installed; the release page is the fallback.
    InstallFailed,
}

static STATE: Mutex<CheckState> = Mutex::new(CheckState::Idle);

fn lock_state() -> std::sync::MutexGuard<'static, CheckState> {
    STATE.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// The state now; cheap enough to call on every paint.
pub fn state() -> CheckState {
    lock_state().clone()
}

/// Marks a check as running; `false` when a check or an install already runs.
fn begin(state: &mut CheckState) -> bool {
    if matches!(state, CheckState::Checking | CheckState::Downloading { .. } | CheckState::Installing) {
        return false;
    }
    *state = CheckState::Checking;
    true
}

/// A build installs its own updates unless it is a pre-release: a dev build has its own installer identity, so an
/// installer of the stable release would not replace it.
pub fn installs_itself(running_version: &str) -> bool {
    !running_version.contains('-')
}

/// Marks the download of the available version as running and returns that version; `None` in any other state.
fn begin_install(state: &mut CheckState) -> Option<String> {
    let CheckState::Available { version } = state else {
        return None;
    };
    let version = std::mem::take(version);
    *state = CheckState::Downloading { version: version.clone() };
    Some(version)
}

/// Turns the outcome of a request into the state to show.
fn decide(outcome: Result<String, fetch::Failure>, current_version: &str) -> CheckState {
    match outcome {
        Err(_) => CheckState::Failed,
        // A tag or a running version that cannot be read must not claim "up to date".
        Ok(tag) if !version_order::is_readable(&tag) || !version_order::is_readable(current_version) => {
            CheckState::Failed
        }
        Ok(tag) if version_order::is_newer(&tag, current_version) => {
            CheckState::Available { version: tag.trim_start_matches('v').to_owned() }
        }
        Ok(_) => CheckState::UpToDate,
    }
}

/// Starts one check on a background thread and repaints when it ends; does nothing while a check runs.
pub fn start(cx: &mut App) {
    if !begin(&mut lock_state()) {
        return;
    }
    // Repaint now so the card shows "Checking..." at once.
    cx.refresh_windows();
    cx.spawn(async move |cx| {
        let outcome = cx.background_executor().spawn(async { fetch::latest_tag() }).await;
        if let Err(reason) = &outcome {
            eprintln!("update check failed: {reason:?}");
        }
        *lock_state() = decide(outcome, displayed_version());
        cx.update(|cx| cx.refresh_windows());
    })
    .detach();
}

/// Downloads and checks the available version on a background thread, starts its installer and quits so the installer
/// can replace this program; a failure shows the fallback instead. Does nothing unless a version is available.
pub fn start_install(cx: &mut App) {
    let Some(version) = begin_install(&mut lock_state()) else {
        return;
    };
    cx.refresh_windows();
    cx.spawn(async move |cx| {
        let downloaded = cx.background_executor().spawn(async move { install::download_verified(&version) }).await;
        let launched = match downloaded {
            Ok(installer) => {
                *lock_state() = CheckState::Installing;
                cx.update(|cx| cx.refresh_windows());
                cx.background_executor().spawn(async move { install::launch(&installer) }).await
            }
            Err(reason) => Err(reason),
        };
        match launched {
            Ok(()) => cx.update(|cx| cx.quit()),
            Err(reason) => {
                eprintln!("update install failed: {reason:?}");
                *lock_state() = CheckState::InstallFailed;
                cx.update(|cx| cx.refresh_windows());
            }
        }
    })
    .detach();
}

#[cfg(test)]
mod tests {
    use super::*;

    fn available(version: &str) -> CheckState {
        CheckState::Available { version: version.to_owned() }
    }

    #[test]
    fn begin_refuses_a_second_check_while_one_runs() {
        let mut state = CheckState::Idle;
        assert!(begin(&mut state));
        assert_eq!(state, CheckState::Checking);
        assert!(!begin(&mut state));
        state = CheckState::Failed;
        assert!(begin(&mut state));
    }

    #[test]
    fn begin_refuses_a_check_while_an_install_runs() {
        for running in [CheckState::Downloading { version: "0.7.0".to_owned() }, CheckState::Installing] {
            let mut state = running.clone();
            assert!(!begin(&mut state));
            assert_eq!(state, running);
        }
    }

    #[test]
    fn a_newer_tag_is_available_without_its_v() {
        assert_eq!(decide(Ok("v0.7.0".into()), "0.6.0"), available("0.7.0"));
    }

    #[test]
    fn the_same_tag_is_up_to_date() {
        assert_eq!(decide(Ok("v0.6.0".into()), "0.6.0"), CheckState::UpToDate);
    }

    #[test]
    fn a_dev_build_sees_the_stable_release() {
        assert_eq!(decide(Ok("v0.6.0".into()), "0.6.0-alpha.2"), available("0.6.0"));
    }

    #[test]
    fn any_failure_is_failed_not_up_to_date() {
        for failure in
            [fetch::Failure::Network("x".into()), fetch::Failure::Service("x".into()), fetch::Failure::Unreadable]
        {
            assert_eq!(decide(Err(failure.clone()), "0.6.0"), CheckState::Failed, "{failure:?}");
        }
    }

    #[test]
    fn a_malformed_tag_is_failed_not_up_to_date() {
        for tag in ["latest", "v1.2", "v1.2.3.4", ""] {
            assert_eq!(decide(Ok(tag.into()), "0.6.0"), CheckState::Failed, "tag: {tag:?}");
        }
    }

    #[test]
    fn an_unreadable_current_version_is_failed() {
        assert_eq!(decide(Ok("v0.7.0".into()), "dev"), CheckState::Failed);
    }

    #[test]
    fn a_tag_with_a_suffix_is_up_to_date_not_failed() {
        assert_eq!(decide(Ok("v0.7.0-rc.1".into()), "0.6.0"), CheckState::UpToDate);
    }

    #[test]
    fn an_install_starts_only_from_an_available_version() {
        let mut state = available("0.7.0");
        assert_eq!(begin_install(&mut state), Some("0.7.0".to_owned()));
        assert_eq!(state, CheckState::Downloading { version: "0.7.0".to_owned() });
    }

    #[test]
    fn a_second_install_click_changes_nothing() {
        for start in [
            CheckState::Idle,
            CheckState::Checking,
            CheckState::UpToDate,
            CheckState::Failed,
            CheckState::Downloading { version: "0.7.0".to_owned() },
            CheckState::Installing,
            CheckState::InstallFailed,
        ] {
            let mut state = start.clone();
            assert_eq!(begin_install(&mut state), None, "{start:?}");
            assert_eq!(state, start);
        }
    }

    #[test]
    fn only_a_stable_build_installs_its_own_updates() {
        assert!(installs_itself("0.6.0"));
        for version in ["0.6.0-alpha.2", "1.1.0-beta.1", "1.0.0-rc.2"] {
            assert!(!installs_itself(version), "{version}");
        }
    }
}
