//! Downloading the installer of a newer release, checking it, and starting it.

use std::{
    fs,
    os::windows::process::CommandExt,
    path::{Path, PathBuf},
    process::{Command, Stdio},
};

use windows::Win32::System::Threading::CREATE_NO_WINDOW;

use super::{
    assets::{self, AssetProblem},
    checksum,
    fetch::{self, Failure},
};

/// Why an update was not installed; the reasons go to the log, the window only says it failed.
#[derive(Debug, PartialEq)]
pub(super) enum InstallError {
    Request(Failure),
    Assets(AssetProblem),
    ChecksumUnreadable,
    ChecksumMismatch,
    Hashing(String),
    Disk(String),
    Launch(String),
}

impl From<Failure> for InstallError {
    fn from(failure: Failure) -> Self {
        Self::Request(failure)
    }
}

impl From<AssetProblem> for InstallError {
    fn from(problem: AssetProblem) -> Self {
        Self::Assets(problem)
    }
}

/// The arguments that make the installer run without a window or a question and leave the restart to the app.
pub(super) fn installer_arguments() -> [&'static str; 3] {
    ["/VERYSILENT", "/SUPPRESSMSGBOXES", "/NORESTART"]
}

/// `%TEMP%\foldline-update`, where the installer is kept until it runs.
fn update_folder() -> PathBuf {
    std::env::temp_dir().join("foldline-update")
}

/// Leaves `folder` existing and empty, so no earlier download can be run by mistake.
fn prepare_folder(folder: &Path) -> Result<(), InstallError> {
    let disk = |error: std::io::Error| InstallError::Disk(error.to_string());
    if folder.exists() {
        fs::remove_dir_all(folder).map_err(disk)?;
    }
    fs::create_dir_all(folder).map_err(disk)
}

/// Whether `installer` hashes to the digest in `checksum_text`; a text with no digest is its own error.
fn verify(installer: &[u8], checksum_text: &str) -> Result<(), InstallError> {
    let expected = checksum::parse_expected_digest(checksum_text).ok_or(InstallError::ChecksumUnreadable)?;
    match checksum::matches_digest(installer, &expected).map_err(InstallError::Hashing)? {
        true => Ok(()),
        false => Err(InstallError::ChecksumMismatch),
    }
}

/// Writes `installer` into the emptied `folder` as `name`, only after it passed `verify`.
fn store_verified(folder: &Path, name: &str, installer: &[u8], checksum_text: &str) -> Result<PathBuf, InstallError> {
    prepare_folder(folder)?;
    verify(installer, checksum_text)?;
    let path = folder.join(name);
    fs::write(&path, installer).map_err(|error| InstallError::Disk(error.to_string()))?;
    Ok(path)
}

/// Blocking: downloads the installer of `version` and its checksum from the latest release, and returns the path of
/// the installer once its SHA-256 matches. A file that does not match is never written.
pub(super) fn download_verified(version: &str) -> Result<PathBuf, InstallError> {
    let assets = assets::select_assets(&fetch::latest_release_body()?, version)?;
    let client = fetch::new_client("application/octet-stream")?;
    let checksum_text = fetch::get_text(&client, &assets.checksum_url)?;
    let installer = fetch::get_bytes(&client, &assets.installer_url)?;
    store_verified(&update_folder(), &assets.installer_name, &installer, &checksum_text)
}

/// Starts the installer without a window, on its own, so it keeps running after this process exits.
pub(super) fn launch(installer: &Path) -> Result<(), InstallError> {
    Command::new(installer)
        .args(installer_arguments())
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .creation_flags(CREATE_NO_WINDOW.0)
        .spawn()
        .map(drop)
        .map_err(|error| InstallError::Launch(error.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;

    const ABC_DIGEST: &str = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";

    fn scratch_folder(label: &str) -> PathBuf {
        let folder = std::env::temp_dir().join(format!("foldline-update-test-{label}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&folder);
        folder
    }

    #[test]
    fn the_installer_runs_silently_without_a_restart() {
        assert_eq!(installer_arguments(), ["/VERYSILENT", "/SUPPRESSMSGBOXES", "/NORESTART"]);
    }

    #[test]
    fn the_update_folder_is_foldline_update_in_the_temp_folder() {
        assert_eq!(update_folder(), std::env::temp_dir().join("foldline-update"));
    }

    #[test]
    fn preparing_a_folder_removes_what_an_earlier_download_left() {
        let folder = scratch_folder("prepare");
        fs::create_dir_all(&folder).unwrap();
        fs::write(folder.join("old-setup.exe"), b"old").unwrap();
        prepare_folder(&folder).unwrap();
        assert!(folder.is_dir());
        assert_eq!(fs::read_dir(&folder).unwrap().count(), 0);
        fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn a_matching_installer_is_written_under_its_name() {
        let folder = scratch_folder("store");
        let text = format!("{ABC_DIGEST}  setup.exe");
        let path = store_verified(&folder, "setup.exe", b"abc", &text).unwrap();
        assert_eq!(path, folder.join("setup.exe"));
        assert_eq!(fs::read(&path).unwrap(), b"abc");
        fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn a_mismatching_installer_leaves_no_file_behind() {
        let folder = scratch_folder("mismatch");
        let text = format!("{ABC_DIGEST}  setup.exe");
        assert_eq!(store_verified(&folder, "setup.exe", b"abd", &text), Err(InstallError::ChecksumMismatch));
        assert!(!folder.join("setup.exe").exists());
        fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn a_checksum_text_without_a_digest_is_unreadable() {
        assert_eq!(verify(b"abc", "<html>Not Found</html>"), Err(InstallError::ChecksumUnreadable));
    }
}
