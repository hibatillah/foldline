//! Checking a downloaded installer against the SHA-256 the release publishes.

use windows::Win32::Security::Cryptography::{
    BCRYPT_ALG_HANDLE, BCRYPT_OPEN_ALGORITHM_PROVIDER_FLAGS, BCRYPT_SHA256_ALGORITHM, BCryptCloseAlgorithmProvider,
    BCryptHash, BCryptOpenAlgorithmProvider,
};

const DIGEST_BYTES: usize = 32;

/// The SHA-256 of `bytes`, from the Windows CNG API; the error says which call failed.
pub(super) fn sha256(bytes: &[u8]) -> Result<[u8; DIGEST_BYTES], String> {
    let mut provider = BCRYPT_ALG_HANDLE::default();
    // SAFETY: `provider` is a valid out pointer, and the handle is closed below on every path.
    let opened = unsafe {
        BCryptOpenAlgorithmProvider(
            &mut provider,
            BCRYPT_SHA256_ALGORITHM,
            None,
            BCRYPT_OPEN_ALGORITHM_PROVIDER_FLAGS(0),
        )
    };
    if opened.is_err() {
        return Err(format!("could not open the SHA-256 provider: {:#x}", opened.0));
    }
    let mut digest = [0u8; DIGEST_BYTES];
    // SAFETY: the provider is open, and the buffers are valid for their lengths.
    let hashed = unsafe { BCryptHash(provider, None, bytes, &mut digest) };
    // SAFETY: the provider was opened above and is not used afterwards.
    unsafe {
        let _ = BCryptCloseAlgorithmProvider(provider, 0);
    }
    if hashed.is_err() { Err(format!("could not hash the installer: {:#x}", hashed.0)) } else { Ok(digest) }
}

fn to_hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

/// The digest a `.sha256` file holds: its first whitespace-separated token, when that is 64 hex digits.
pub(super) fn parse_expected_digest(text: &str) -> Option<String> {
    let token = text.split_whitespace().next()?;
    (token.len() == DIGEST_BYTES * 2 && token.chars().all(|character| character.is_ascii_hexdigit()))
        .then(|| token.to_ascii_lowercase())
}

/// Whether `bytes` hash to the published digest, ignoring case.
pub(super) fn matches_digest(bytes: &[u8], expected_digest: &str) -> Result<bool, String> {
    Ok(to_hex(&sha256(bytes)?).eq_ignore_ascii_case(expected_digest))
}

#[cfg(test)]
mod tests {
    use super::*;

    const ABC_DIGEST: &str = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";

    #[test]
    fn sha256_of_abc_is_the_standard_vector() {
        assert_eq!(to_hex(&sha256(b"abc").unwrap()), ABC_DIGEST);
    }

    #[test]
    fn sha256_of_nothing_is_the_standard_vector() {
        assert_eq!(to_hex(&sha256(b"").unwrap()), "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855");
    }

    #[test]
    fn a_digest_file_gives_its_first_token_in_lowercase() {
        let text = format!("{}  foldline-v0.7.0-windows-x64-setup.exe\n", ABC_DIGEST.to_ascii_uppercase());
        assert_eq!(parse_expected_digest(&text).as_deref(), Some(ABC_DIGEST));
    }

    #[test]
    fn a_digest_file_without_a_sha256_token_is_refused() {
        for text in ["", "   \n", "not-a-digest file.exe", "ba7816bf", &"g".repeat(64)] {
            assert_eq!(parse_expected_digest(text), None, "text: {text:?}");
        }
    }

    #[test]
    fn the_matching_bytes_pass_in_any_case() {
        assert_eq!(matches_digest(b"abc", ABC_DIGEST), Ok(true));
        assert_eq!(matches_digest(b"abc", &ABC_DIGEST.to_ascii_uppercase()), Ok(true));
    }

    #[test]
    fn changed_bytes_fail() {
        assert_eq!(matches_digest(b"abd", ABC_DIGEST), Ok(false));
    }
}
