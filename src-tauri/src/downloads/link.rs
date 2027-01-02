//! Asks a server about a link without downloading the file.

use std::time::Duration;

use reqwest::header::{self, HeaderMap, HeaderName};
use reqwest::{Client, StatusCode, Url};

use super::{GrabError, name};

pub const AGENT: &str = concat!("Grab/", env!("CARGO_PKG_VERSION"));

/// What a server says about a file.
#[derive(Debug, Clone, PartialEq)]
pub struct Facts {
    pub name: String,
    pub host: String,
    pub total: Option<u64>,
    pub can_resume: bool,
    pub etag: Option<String>,
    pub modified: Option<String>,
}

impl Facts {
    /// Whether the file behind the link is no longer the one we started on.
    pub fn differs_from(&self, before: &Facts) -> bool {
        fn both_differ<T: PartialEq>(a: &Option<T>, b: &Option<T>) -> bool {
            a.is_some() && b.is_some() && a != b
        }
        both_differ(&self.total, &before.total)
            || both_differ(&self.etag, &before.etag)
            || both_differ(&self.modified, &before.modified)
    }
}

pub fn client() -> Result<Client, GrabError> {
    Client::builder()
        .user_agent(AGENT)
        // Off in aria2 too, so that a link that checks out also downloads.
        .no_proxy()
        // By default a redirect tells the next site the whole link before it,
        // which can hold a key.
        .referer(false)
        .connect_timeout(Duration::from_secs(15))
        .timeout(Duration::from_secs(30))
        .build()
        .map_err(|_| GrabError::Unknown)
}

pub fn parse(link: &str) -> Result<Url, GrabError> {
    let url = Url::parse(link.trim()).map_err(|_| GrabError::InvalidLink)?;
    if !matches!(url.scheme(), "http" | "https") || url.host_str().is_none() {
        return Err(GrabError::InvalidLink);
    }
    Ok(url)
}

/// Longer than any link a person copies to download from.
const LONGEST_COPIED: usize = 4096;

/// The link in copied text, if the whole of it is one web link.
pub fn copied(text: &str) -> Option<&str> {
    // Before anything reads it: the clipboard can hold a whole book.
    if text.len() > LONGEST_COPIED {
        return None;
    }
    let text = text.trim();
    // The parser would quietly drop line breaks and join two lines into one.
    if text.contains(|c: char| c.is_whitespace() || c.is_control()) {
        return None;
    }
    let web = ["http://", "https://"].iter().any(|start| {
        let first = text.get(..start.len());
        first.is_some_and(|first| first.eq_ignore_ascii_case(start))
    });
    (web && parse(text).is_ok()).then_some(text)
}

/// What a new link leads to.
pub enum Target {
    File(Box<Facts>),
    /// A web page, which may have a video. `refused` is what Grab's own request
    /// was told, if it was an error.
    Page {
        refused: Option<GrabError>,
    },
}

/// The check for a link being added. A web page is not a file: saving it would
/// look like success to someone who wanted what it shows (BUG-0006).
///
/// A page that answers Grab with an error is still offered to the video helper,
/// which the site may let in when it refuses Grab (BUG-0010). Not one that is
/// not there at all.
pub async fn check_new(client: &Client, link: &str) -> Result<Target, GrabError> {
    match ask(client, link).await? {
        (Ok(facts), false) => Ok(Target::File(Box::new(facts))),
        (Ok(_), true) => Ok(Target::Page { refused: None }),
        (Err(error), true) if error != GrabError::NotFound => Ok(Target::Page {
            refused: Some(error),
        }),
        (Err(error), _) => Err(error),
    }
}

/// The check for a download already on the list. A page here may be a sign-in
/// page standing in for the file, which is left to the manager (BUG-0001).
pub async fn check(client: &Client, link: &str) -> Result<Facts, GrabError> {
    ask(client, link).await?.0
}

/// What the server says, and whether it answered with a web page. Requests the
/// first byte only, which also shows whether ranges work.
/// The outer error is for no answer at all; the inner one for an error status.
async fn ask(client: &Client, link: &str) -> Result<(Result<Facts, GrabError>, bool), GrabError> {
    let url = parse(link)?;
    let host = url.host_str().unwrap_or_default().to_string();

    let reply = client
        .get(url)
        .header(header::RANGE, "bytes=0-0")
        .send()
        .await
        .map_err(|error| {
            if error.is_redirect() {
                GrabError::Server
            } else {
                GrabError::Network
            }
        })?;

    let headers = reply.headers();
    let answered = match reply.status() {
        StatusCode::PARTIAL_CONTENT => Ok((range_total(headers), true)),
        StatusCode::OK => Ok((reply.content_length(), false)),
        // An empty file has no first byte to give.
        StatusCode::RANGE_NOT_SATISFIABLE if range_total(headers) == Some(0) => {
            Ok((Some(0), false))
        }
        StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN => Err(GrabError::AccessDenied),
        StatusCode::NOT_FOUND | StatusCode::GONE => Err(GrabError::NotFound),
        _ => Err(GrabError::Server),
    };

    let disposition = headers
        .get(header::CONTENT_DISPOSITION)
        .map(|value| String::from_utf8_lossy(value.as_bytes()));

    // The 416 of an empty file describes its error text, not the file.
    let describes = reply.status().is_success() || answered.is_err();
    let web_page = describes && is_web_page(headers, disposition.as_deref());

    let facts = answered.map(|(total, can_resume)| Facts {
        name: name::from_reply(
            disposition.as_deref(),
            reply.url().path(),
            text(headers, header::CONTENT_TYPE)
                .filter(|_| describes)
                .as_deref(),
        ),
        host,
        total,
        can_resume,
        etag: text(headers, header::ETAG),
        modified: text(headers, header::LAST_MODIFIED),
    });
    Ok((facts, web_page))
}

/// A page to be shown, not one the server sends to be saved.
fn is_web_page(headers: &header::HeaderMap, disposition: Option<&str>) -> bool {
    // The part before any parameters, such as a charset or a file name.
    let first = |value: &str| {
        value
            .split(';')
            .next()
            .unwrap_or_default()
            .trim()
            .to_string()
    };
    let kind = text(headers, header::CONTENT_TYPE).map(|value| first(&value));
    let page = kind.is_some_and(|kind| {
        kind.eq_ignore_ascii_case("text/html") || kind.eq_ignore_ascii_case("application/xhtml+xml")
    });
    page && !disposition.is_some_and(|value| first(value).eq_ignore_ascii_case("attachment"))
}

fn text(headers: &HeaderMap, key: HeaderName) -> Option<String> {
    Some(headers.get(key)?.to_str().ok()?.to_string())
}

/// The size in `Content-Range: bytes 0-0/1234`.
fn range_total(headers: &HeaderMap) -> Option<u64> {
    let value = headers.get(header::CONTENT_RANGE)?.to_str().ok()?;
    value.rsplit('/').next()?.trim().parse().ok()
}

#[cfg(test)]
mod tests {
    use super::{LONGEST_COPIED, copied};

    #[test]
    fn only_one_whole_web_link_is_taken_from_copied_text() {
        assert_eq!(
            copied(" https://a.test/b?c=1\r\n"),
            Some("https://a.test/b?c=1")
        );
        assert_eq!(copied("HTTP://a.test"), Some("HTTP://a.test"));
        let long = format!("https://a.test/{}", "x".repeat(LONGEST_COPIED));
        for text in [
            "",
            "hello",
            "a.test/file",
            "http:a.test",
            "ftp://a.test/b",
            "file:///C:/a",
            "https://",
            "see https://a.test",
            "https://a.test https://b.test",
            "https://a.test/\nsecret",
            "https://a.test/\u{0}",
            &long,
        ] {
            assert_eq!(copied(text), None, "{text:.40}");
        }
    }
}
