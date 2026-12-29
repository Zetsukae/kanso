//! Turns what is typed in the command bar into a destination.

use url::Url;

use super::upgrade;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Destination {
    Page(Url),
    Search { terms: String, url: Url },
}

impl Destination {
    pub fn into_url(self) -> Url {
        match self {
            Self::Page(url) | Self::Search { url, .. } => url,
        }
    }
}

/// Returns `None` for empty input. Pages always come back HTTPS-upgraded.
pub fn parse(input: &str, search_url: &str) -> Option<Destination> {
    let input = input.trim();
    if input.is_empty() {
        return None;
    }
    if let Some(url) = as_page(input) {
        return Some(Destination::Page(upgrade(url)));
    }
    let terms: String = url::form_urlencoded::byte_serialize(input.as_bytes()).collect();
    let url = Url::parse(&search_url.replace("{}", &terms)).ok()?;
    Some(Destination::Search {
        terms: input.to_owned(),
        url: upgrade(url),
    })
}

fn as_page(input: &str) -> Option<Url> {
    if input.contains(char::is_whitespace) {
        return None;
    }
    if let Ok(url) = Url::parse(input) {
        match url.scheme() {
            "http" | "https" if url.has_host() => return Some(url),
            "about" | "file" => return Some(url),
            _ => {} // `localhost:3000` parses as scheme `localhost`.
        }
    }
    let host = input.split(['/', '?', '#']).next()?;
    let (name, port) = match host.rsplit_once(':') {
        Some((name, port)) if !name.ends_with(':') => (name, Some(port)),
        _ => (host, None),
    };
    if port.is_some_and(|p| p.parse::<u16>().is_err()) || name.contains('@') {
        return None;
    }
    let looks_like_host = name == "localhost"
        || (name.starts_with('[') && host.contains(']'))
        || name.parse::<std::net::Ipv4Addr>().is_ok()
        || is_domain(name);
    if !looks_like_host {
        return None;
    }
    // `upgrade` leaves http only where it is allowed, such as localhost.
    Url::parse(&format!("http://{input}")).ok()
}

/// `example.org` yes; `3.14`, `foo.`, `.net` and `hello` no.
fn is_domain(name: &str) -> bool {
    let mut labels = name.split('.');
    let ending = labels.next_back().unwrap_or_default();
    name.contains('.')
        && labels.all(|l| !l.is_empty())
        && ending.chars().count() >= 2
        && ending.chars().any(char::is_alphabetic)
}

#[cfg(test)]
mod tests {
    use super::*;

    const SEARCH: &str = "https://duckduckgo.com/?q={}";

    fn page(input: &str) -> Option<String> {
        match parse(input, SEARCH)? {
            Destination::Page(url) => Some(url.to_string()),
            Destination::Search { .. } => None,
        }
    }

    #[test]
    fn addresses_open_directly_over_https() {
        assert_eq!(page("example.org").unwrap(), "https://example.org/");
        assert_eq!(
            page(" http://example.org/a ").unwrap(),
            "https://example.org/a"
        );
        assert_eq!(
            page("example.org:8443/x").unwrap(),
            "https://example.org:8443/x"
        );
        assert_eq!(page("münchen.de").unwrap(), "https://xn--mnchen-3ya.de/");
        assert_eq!(page("192.168.1.1").unwrap(), "https://192.168.1.1/");
        assert_eq!(page("localhost:3000/a").unwrap(), "http://localhost:3000/a");
        assert_eq!(page("[::1]:3000").unwrap(), "http://[::1]:3000/");
        assert_eq!(page("about:blank").unwrap(), "about:blank");
    }

    #[test]
    fn everything_else_is_a_search() {
        for input in [
            "hello",
            "what is example.org",
            "3.14",
            "foo.",
            ".net",
            "rust:lang",
            "me@example.org",
            "javascript:alert(1)",
            "data:text/html,x",
        ] {
            assert_eq!(page(input), None, "{input}");
        }
    }

    #[test]
    fn search_terms_are_encoded() {
        let found = parse("a&b=c d", SEARCH).unwrap();
        assert_eq!(
            found.into_url().as_str(),
            "https://duckduckgo.com/?q=a%26b%3Dc+d"
        );
        assert_eq!(parse("   ", SEARCH), None);
    }
}
