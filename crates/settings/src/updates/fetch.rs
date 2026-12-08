//! Asks GitHub for the latest release of Foldline and downloads what it names, over `Windows.Web.Http`.

use windows::{
    Data::Json::{JsonObject, JsonValueType},
    Foundation::Uri,
    Storage::Streams::DataReader,
    Web::Http::{HttpClient, HttpResponseMessage},
    core::HSTRING,
};

use crate::{
    links::{LATEST_RELEASE_API_URL, REPOSITORY_URL},
    version::displayed_version,
};

/// The site must be a comment in parentheses: a bare `github.com/...` is not a product token, so `HttpClient` drops
/// the header without an error and sends its own, and GitHub rejects a request without a User-Agent.
fn user_agent(version: &str) -> String {
    format!("Foldline/{version} (+{REPOSITORY_URL})")
}

/// Why no tag came back: the network is unreachable, the service refused or answered with an error status, or the
/// body held no tag. The strings are reasons for the log.
#[derive(Clone, Debug, PartialEq)]
pub(super) enum Failure {
    Network(String),
    Service(String),
    Unreadable,
}

/// `None` for a success status, otherwise the reason the service refused.
fn status_problem(status: i32) -> Option<String> {
    match status {
        200..=299 => None,
        403 | 429 => Some(format!("{status}: rate limited or refused")),
        404 => Some("404: no release published".to_owned()),
        other => Some(format!("status {other}")),
    }
}

fn tag_from_body(body: &str) -> Result<String, Failure> {
    let release = JsonObject::Parse(&HSTRING::from(body)).map_err(|_| Failure::Unreadable)?;
    let tag = release.GetNamedValue(&HSTRING::from("tag_name")).map_err(|_| Failure::Unreadable)?;
    if tag.ValueType().map_err(|_| Failure::Unreadable)? != JsonValueType::String {
        return Err(Failure::Unreadable);
    }
    let tag = tag.GetString().map_err(|_| Failure::Unreadable)?.to_string();
    if tag.is_empty() { Err(Failure::Unreadable) } else { Ok(tag) }
}

fn network_failure(error: windows::core::Error) -> Failure {
    Failure::Network(error.message())
}

/// A client that sends the project's User-Agent and asks for `accept`.
pub(super) fn new_client(accept: &str) -> Result<HttpClient, Failure> {
    let client = HttpClient::new().map_err(network_failure)?;
    let headers = client.DefaultRequestHeaders().map_err(network_failure)?;
    let agent = HSTRING::from(user_agent(displayed_version()));
    headers.UserAgent().and_then(|headers| headers.TryParseAdd(&agent)).map_err(network_failure)?;
    headers.Accept().and_then(|header| header.TryParseAdd(&HSTRING::from(accept))).map_err(network_failure)?;
    Ok(client)
}

/// Blocking GET that returns the response once its status is a success.
fn get(client: &HttpClient, url: &str) -> Result<HttpResponseMessage, Failure> {
    let uri = Uri::CreateUri(&HSTRING::from(url)).map_err(network_failure)?;
    let response = client.GetAsync(&uri).map_err(network_failure)?.join().map_err(network_failure)?;
    let status = response.StatusCode().map_err(network_failure)?.0;
    match status_problem(status) {
        Some(problem) => Err(Failure::Service(problem)),
        None => Ok(response),
    }
}

/// Blocking: the body of `url` as text.
pub(super) fn get_text(client: &HttpClient, url: &str) -> Result<String, Failure> {
    let response = get(client, url)?;
    let text = response.Content().and_then(|content| content.ReadAsStringAsync()).map_err(network_failure)?;
    Ok(text.join().map_err(network_failure)?.to_string())
}

/// Blocking: the body of `url` as bytes, with redirects followed.
pub(super) fn get_bytes(client: &HttpClient, url: &str) -> Result<Vec<u8>, Failure> {
    let response = get(client, url)?;
    let buffer = response.Content().and_then(|content| content.ReadAsBufferAsync()).map_err(network_failure)?;
    let buffer = buffer.join().map_err(network_failure)?;
    let mut bytes = vec![0u8; buffer.Length().map_err(network_failure)? as usize];
    DataReader::FromBuffer(&buffer).and_then(|reader| reader.ReadBytes(&mut bytes)).map_err(network_failure)?;
    Ok(bytes)
}

/// Blocking: asks GitHub for the latest release and returns its `tag_name`.
pub(super) fn latest_tag() -> Result<String, Failure> {
    tag_from_body(&latest_release_body()?)
}

/// Blocking: the JSON of the latest release.
pub(super) fn latest_release_body() -> Result<String, Failure> {
    get_text(&new_client("application/vnd.github+json")?, LATEST_RELEASE_API_URL)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_user_agent_names_the_product_version_and_site_in_parentheses() {
        let agent = user_agent("0.6.0-alpha.2");
        assert!(agent.starts_with("Foldline/"), "{agent}");
        assert!(agent.contains("0.6.0-alpha.2"), "{agent}");
        assert!(agent.contains("(+https://github.com/"), "{agent}");
    }

    #[test]
    fn a_release_body_gives_its_tag() {
        assert_eq!(tag_from_body(r#"{"tag_name":"v0.7.0","html_url":"x"}"#), Ok("v0.7.0".to_owned()));
    }

    #[test]
    fn a_body_without_a_tag_is_unreadable() {
        for body in [r#"{"name":"x"}"#, r#"{"tag_name":null}"#, "[]", "not json"] {
            assert_eq!(tag_from_body(body), Err(Failure::Unreadable), "body: {body}");
        }
    }

    #[test]
    fn a_rate_limit_or_a_missing_release_is_a_problem() {
        assert_eq!(status_problem(200), None);
        for status in [403, 404, 429, 500] {
            let problem = status_problem(status).expect("an error status is a problem");
            assert!(problem.contains(&status.to_string()), "{problem}");
        }
    }
}
