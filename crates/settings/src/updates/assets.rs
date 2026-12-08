//! Which files of a release the installer downloads, and whether their addresses can be trusted.

use windows::{
    Data::Json::{JsonObject, JsonValueType},
    core::HSTRING,
};

use crate::links::RELEASE_DOWNLOAD_URL_PREFIX;

/// The two addresses an update needs, already checked against the allow-list.
#[derive(Debug, PartialEq, Eq)]
pub(super) struct ReleaseAssets {
    pub installer_name: String,
    pub installer_url: String,
    pub checksum_url: String,
}

/// Why no usable pair of assets was found.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum AssetProblem {
    Unreadable,
    Missing(String),
    Untrusted(String),
}

/// The installer's file name for a stable version, `None` when the version holds anything but digits and dots.
pub(super) fn installer_name(version: &str) -> Option<String> {
    let readable =
        !version.is_empty() && version.chars().all(|character| character.is_ascii_digit() || character == '.');
    readable.then(|| format!("foldline-v{version}-windows-x64-setup.exe"))
}

/// The file with the installer's SHA-256, named after the installer.
fn checksum_name(installer_name: &str) -> String {
    format!("{installer_name}.sha256")
}

/// An address is trusted when it points into this repository's release downloads and cannot climb out of them.
pub(super) fn is_trusted_download_url(url: &str) -> bool {
    url.starts_with(RELEASE_DOWNLOAD_URL_PREFIX)
        && !url.contains("..")
        && !url.contains('\\')
        && !url.chars().any(char::is_control)
}

/// The `browser_download_url` of the asset called `name`.
fn download_url_of(assets: &windows::Data::Json::JsonArray, name: &str) -> Option<String> {
    assets.into_iter().find_map(|asset| {
        let asset = asset.GetObject().ok()?;
        let text = |key: &str| {
            let value = asset.GetNamedValue(&HSTRING::from(key)).ok()?;
            (value.ValueType().ok()? == JsonValueType::String)
                .then(|| value.GetString().ok().map(|text| text.to_string()))?
        };
        (text("name")? == name).then(|| text("browser_download_url"))?
    })
}

/// Picks the installer and its checksum for `version` out of a release's JSON.
pub(super) fn select_assets(release_body: &str, version: &str) -> Result<ReleaseAssets, AssetProblem> {
    let installer_name = installer_name(version).ok_or(AssetProblem::Unreadable)?;
    let release = JsonObject::Parse(&HSTRING::from(release_body)).map_err(|_| AssetProblem::Unreadable)?;
    let assets = release.GetNamedArray(&HSTRING::from("assets")).map_err(|_| AssetProblem::Unreadable)?;
    let checksum_name = checksum_name(&installer_name);
    let find = |name: &str| download_url_of(&assets, name).ok_or_else(|| AssetProblem::Missing(name.to_owned()));
    let installer_url = find(&installer_name)?;
    let checksum_url = find(&checksum_name)?;
    for url in [&installer_url, &checksum_url] {
        if !is_trusted_download_url(url) {
            return Err(AssetProblem::Untrusted(url.clone()));
        }
    }
    Ok(ReleaseAssets { installer_name, installer_url, checksum_url })
}

#[cfg(test)]
mod tests {
    use super::*;

    const BASE: &str = "https://github.com/hibatillah/foldline/releases/download/v0.7.0";

    fn release(installer_url: &str, checksum_url: &str) -> String {
        format!(
            r#"{{"tag_name":"v0.7.0","assets":[
                {{"name":"foldline-v0.7.0-windows-x64.zip","browser_download_url":"{BASE}/foldline-v0.7.0-windows-x64.zip"}},
                {{"name":"foldline-v0.7.0-windows-x64-setup.exe","browser_download_url":"{installer_url}"}},
                {{"name":"foldline-v0.7.0-windows-x64-setup.exe.sha256","browser_download_url":"{checksum_url}"}}]}}"#
        )
    }

    fn good_release() -> String {
        release(
            &format!("{BASE}/foldline-v0.7.0-windows-x64-setup.exe"),
            &format!("{BASE}/foldline-v0.7.0-windows-x64-setup.exe.sha256"),
        )
    }

    #[test]
    fn the_installer_and_its_checksum_are_picked_by_name() {
        let assets = select_assets(&good_release(), "0.7.0").unwrap();
        assert_eq!(assets.installer_name, "foldline-v0.7.0-windows-x64-setup.exe");
        assert_eq!(assets.installer_url, format!("{BASE}/foldline-v0.7.0-windows-x64-setup.exe"));
        assert_eq!(assets.checksum_url, format!("{BASE}/foldline-v0.7.0-windows-x64-setup.exe.sha256"));
    }

    #[test]
    fn a_release_without_the_checksum_is_refused() {
        let body = r#"{"assets":[{"name":"foldline-v0.7.0-windows-x64-setup.exe","browser_download_url":"https://github.com/hibatillah/foldline/releases/download/v0.7.0/x"}]}"#;
        assert_eq!(
            select_assets(body, "0.7.0"),
            Err(AssetProblem::Missing("foldline-v0.7.0-windows-x64-setup.exe.sha256".to_owned()))
        );
    }

    #[test]
    fn assets_of_another_version_are_not_taken() {
        assert!(matches!(select_assets(&good_release(), "0.8.0"), Err(AssetProblem::Missing(_))));
    }

    #[test]
    fn an_address_outside_the_release_downloads_is_refused() {
        let body = release(
            "https://evil.example/foldline-v0.7.0-windows-x64-setup.exe",
            &format!("{BASE}/foldline-v0.7.0-windows-x64-setup.exe.sha256"),
        );
        assert!(matches!(select_assets(&body, "0.7.0"), Err(AssetProblem::Untrusted(_))));
    }

    #[test]
    fn a_body_that_is_not_a_release_is_unreadable() {
        for body in ["not json", "[]", r#"{"tag_name":"v0.7.0"}"#] {
            assert_eq!(select_assets(body, "0.7.0"), Err(AssetProblem::Unreadable), "body: {body}");
        }
    }

    #[test]
    fn only_digits_and_dots_make_an_installer_name() {
        assert_eq!(installer_name("0.7.0").as_deref(), Some("foldline-v0.7.0-windows-x64-setup.exe"));
        for version in ["", "0.7.0-rc.1", "..\\x", "0.7.0/../../y"] {
            assert_eq!(installer_name(version), None, "version: {version}");
        }
    }

    #[test]
    fn the_allow_list_checks_the_prefix_and_rejects_climbing() {
        assert!(is_trusted_download_url(&format!("{BASE}/a.exe")));
        for url in [
            "http://github.com/hibatillah/foldline/releases/download/v1/a.exe",
            "https://github.com/hibatillah/foldline/releases/latest",
            "https://github.com.evil.example/hibatillah/foldline/releases/download/v1/a.exe",
            "https://github.com/hibatillah/foldline/releases/download/../../../evil/a.exe",
            "https://github.com/hibatillah/foldline/releases/download/v1\\a.exe",
            "",
        ] {
            assert!(!is_trusted_download_url(url), "url: {url}");
        }
    }
}
