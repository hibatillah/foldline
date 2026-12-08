//! Which registry keys under the notification settings belong to an app, and the path of each app's key.
//!
//! Windows names an app's key after its app id. An id holding `\` (a desktop app known by its path, such as
//! `{1AC14E77-...}\WindowsPowerShell\v1.0\powershell.exe`) becomes nested keys, with the settings on the deepest one;
//! an id holding `/` stays one key name. The app id is therefore the key's path below the settings key.

pub(super) const SETTINGS_PATH: &str = r"Software\Microsoft\Windows\CurrentVersion\Notifications\Settings";
/// Path ids seen so far nest four levels deep; the cap keeps a walk over a damaged tree bounded.
pub(super) const MAX_DEPTH: usize = 8;

/// The app id of a key named `name` under the key of `parent_id` (empty for the settings key itself).
pub(super) fn child_app_id(parent_id: &str, name: &str) -> String {
    if parent_id.is_empty() { name.to_owned() } else { format!(r"{parent_id}\{name}") }
}

/// The app's key below `HKEY_CURRENT_USER`.
pub(super) fn app_key_path(app_id: &str) -> String {
    format!(r"{SETTINGS_PATH}\{app_id}")
}

/// A key with values holds an app's settings; an empty key with no children is an app Windows has not filled yet.
/// A key with only children is a folder of a path id and is skipped.
pub(super) fn is_app_key(value_count: u32, subkey_count: u32) -> bool {
    value_count > 0 || subkey_count == 0
}

/// `depth` counts from 1 for a key right under the settings key.
pub(super) fn descends_into(depth: usize, subkey_count: u32) -> bool {
    subkey_count > 0 && depth < MAX_DEPTH
}

#[cfg(test)]
mod tests {
    use super::*;

    const POWERSHELL_ID: &str = r"{1AC14E77-02E7-4E5D-B744-2EB1AE5198B7}\WindowsPowerShell\v1.0\powershell.exe";

    #[test]
    fn a_key_right_under_the_settings_is_named_by_its_own_name() {
        assert_eq!(child_app_id("", "Chrome"), "Chrome");
    }

    #[test]
    fn a_nested_key_is_named_by_its_path_below_the_settings() {
        let folder = child_app_id("", "{1AC14E77-02E7-4E5D-B744-2EB1AE5198B7}");
        let version = child_app_id(&child_app_id(&folder, "WindowsPowerShell"), "v1.0");
        assert_eq!(child_app_id(&version, "powershell.exe"), POWERSHELL_ID);
    }

    #[test]
    fn a_path_id_with_backslashes_points_at_the_nested_key() {
        assert_eq!(
            app_key_path(POWERSHELL_ID),
            r"Software\Microsoft\Windows\CurrentVersion\Notifications\Settings\{1AC14E77-02E7-4E5D-B744-2EB1AE5198B7}\WindowsPowerShell\v1.0\powershell.exe"
        );
    }

    #[test]
    fn a_path_id_with_slashes_points_at_one_key_name() {
        let app_id = "{6D809377-6AF0-444B-8957-A3773F02200E}/Cloudflare/Cloudflare WARP/Cloudflare WARP.exe";
        assert_eq!(app_key_path(app_id), format!(r"{SETTINGS_PATH}\{app_id}"));
    }

    #[test]
    fn a_key_with_notification_values_is_an_app() {
        assert!(is_app_key(2, 0));
    }

    #[test]
    fn a_key_with_values_and_children_is_still_an_app() {
        assert!(is_app_key(1, 1));
    }

    #[test]
    fn an_empty_key_without_children_is_an_app_windows_has_not_filled_yet() {
        assert!(is_app_key(0, 0));
    }

    #[test]
    fn a_key_with_only_children_is_a_folder_of_a_path_id() {
        assert!(!is_app_key(0, 1));
    }

    #[test]
    fn the_walk_goes_into_a_key_with_children() {
        assert!(descends_into(1, 1));
    }

    #[test]
    fn the_walk_stops_at_the_depth_cap() {
        assert!(!descends_into(MAX_DEPTH, 1));
    }

    #[test]
    fn the_walk_does_not_open_a_key_without_children() {
        assert!(!descends_into(1, 0));
    }
}
