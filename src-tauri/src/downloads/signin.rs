//! The YouTube sign-in the extension may send with a link (docs/PLANNING.md,
//! "Contract for C2" and "C4"). It is kept in memory only: never in the list,
//! the database, a log or an error.

use std::fmt;
use std::sync::Arc;

use reqwest::Url;
use serde::Deserialize;

/// One cookie, as Chrome gave it. Its `Debug` shows nothing of it.
#[derive(Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Cookie {
    pub name: String,
    pub value: String,
    pub domain: String,
    pub path: String,
    pub secure: bool,
    /// Seconds since 1970. Left out for a cookie of the browser's session.
    pub expires: Option<u64>,
}

impl fmt::Debug for Cookie {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("Cookie(hidden)")
    }
}

/// The cookies for one link. Cheap to clone.
#[derive(Clone, PartialEq)]
pub struct SignIn(Arc<[Cookie]>);

impl fmt::Debug for SignIn {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("SignIn(hidden)")
    }
}

impl SignIn {
    /// None without cookies.
    pub fn new(cookies: Vec<Cookie>) -> Option<SignIn> {
        (!cookies.is_empty()).then(|| SignIn(cookies.into()))
    }

    /// Whether these may go with `link`: all of them, and the link, are
    /// YouTube's. A tab or a line break would add fields or lines to the file
    /// yt-dlp reads, so no control character is let through.
    pub fn accepts(link: &str, cookies: &[Cookie]) -> bool {
        let youtube = Url::parse(link).is_ok_and(|url| url.host_str().is_some_and(is_youtube));
        let plain = |text: &str| !text.chars().any(char::is_control);
        cookies.is_empty()
            || youtube
                && cookies.iter().all(|cookie| {
                    let domain = &cookie.domain;
                    is_youtube(domain.strip_prefix('.').unwrap_or(domain))
                        && [&cookie.name, &cookie.value, domain, &cookie.path]
                            .iter()
                            .all(|text| plain(text))
                })
    }

    pub fn cookies(&self) -> &[Cookie] {
        &self.0
    }
}

fn is_youtube(host: &str) -> bool {
    ["youtube.com", "youtu.be"].iter().any(|site| {
        host.strip_suffix(site)
            .is_some_and(|before| before.is_empty() || before.ends_with('.'))
    })
}

#[cfg(test)]
mod tests {
    use super::{Cookie, SignIn};

    fn cookie(domain: &str, value: &str) -> Cookie {
        Cookie {
            name: "SID".into(),
            value: value.into(),
            domain: domain.into(),
            path: "/".into(),
            secure: true,
            expires: None,
        }
    }

    #[test]
    fn only_youtube_cookies_go_with_only_youtube_links() {
        let good = [cookie(".youtube.com", "made-up"), cookie("youtu.be", "x")];
        for link in [
            "https://www.youtube.com/watch?v=a",
            "https://youtu.be/a",
            "https://music.youtube.com/watch?v=a",
        ] {
            assert!(SignIn::accepts(link, &good), "{link}");
        }
        for link in [
            "https://notyoutube.com/a",
            "https://youtube.com.example.org/a",
            "https://example.org/youtube.com",
            "nonsense",
        ] {
            assert!(!SignIn::accepts(link, &good), "{link}");
            assert!(SignIn::accepts(link, &[]), "{link}");
        }
        let link = "https://youtu.be/a";
        for bad in [
            cookie(".google.com", "x"),
            cookie("evilyoutube.com", "x"),
            cookie("..youtube.com.example.org", "x"),
            cookie(".youtube.com", "a\tb"),
            cookie(".youtube.com", "a\r\n.youtube.com"),
            cookie(".youtube.com", "a\0"),
        ] {
            let mixed = [cookie(".youtube.com", "x"), bad];
            assert!(!SignIn::accepts(link, &mixed), "{}", mixed[1].domain);
        }
    }

    #[test]
    fn debug_output_shows_nothing_of_a_cookie() {
        let secret = cookie(".youtube.com", "very-secret");
        let sign_in = SignIn::new(vec![secret.clone()]);
        let shown = format!("{secret:?} {sign_in:?}");
        assert_eq!(shown, "Cookie(hidden) Some(SignIn(hidden))");
        assert!(SignIn::new(Vec::new()).is_none());
    }
}
