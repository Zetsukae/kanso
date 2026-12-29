//! HTTPS-Only mode.
//!
//! Addresses are rewritten here before a navigation starts. Links, redirects,
//! frames and subresources are covered inside Servo's network code by the
//! `network_enforce_tls_enabled` preference (see `engine`), with the same
//! exceptions. There is no fallback to plain HTTP.

use url::{Host, Url};

/// Rewrites `http` to `https`, except for this computer and `.onion` sites,
/// where TLS adds nothing.
pub fn upgrade(mut url: Url) -> Url {
    if url.scheme() == "http" && !is_exempt(&url) {
        // An explicit port 80 is already dropped by the parser. Other ports
        // are kept: the server has to speak TLS there.
        url.set_scheme("https")
            .expect("http and https are both special schemes");
    }
    url
}

fn is_exempt(url: &Url) -> bool {
    match url.host() {
        Some(Host::Domain(d)) => {
            d == "localhost" || d.ends_with(".localhost") || d.ends_with(".onion")
        }
        Some(Host::Ipv4(ip)) => ip.is_loopback(),
        Some(Host::Ipv6(ip)) => ip.is_loopback(),
        None => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn up(s: &str) -> String {
        upgrade(Url::parse(s).unwrap()).to_string()
    }

    #[test]
    fn plain_http_is_rewritten() {
        assert_eq!(up("http://example.org/a?b#c"), "https://example.org/a?b#c");
        assert_eq!(up("http://example.org:80/"), "https://example.org/");
        assert_eq!(up("http://example.org:8080/"), "https://example.org:8080/");
        assert_eq!(up("http://192.168.1.1/"), "https://192.168.1.1/");
        assert_eq!(up("http://notlocalhost/"), "https://notlocalhost/");
        assert_eq!(
            up("http://localhost.example.org/"),
            "https://localhost.example.org/"
        );
    }

    #[test]
    fn local_and_other_schemes_are_left_alone() {
        for s in [
            "http://localhost:3000/",
            "http://app.localhost/",
            "http://127.0.0.1:8000/",
            "http://[::1]/",
            "http://abc.onion/",
            "https://example.org/",
            "about:blank",
        ] {
            assert_eq!(up(s), s);
        }
    }
}
