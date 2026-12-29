//! Where ads and trackers are blocked.

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};
use url::Url;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Blocking {
    pub on: bool,
    /// Sites the user turned it off for, as `site_of` names them.
    off_on: BTreeSet<String>,
}

impl Default for Blocking {
    fn default() -> Self {
        Self {
            on: true,
            off_on: BTreeSet::new(),
        }
    }
}

impl Blocking {
    pub fn is_on_for(&self, page: &Url) -> bool {
        self.on && !site_of(page).is_some_and(|site| self.is_off_on(site))
    }

    /// A site covers its subdomains.
    fn is_off_on(&self, site: &str) -> bool {
        self.off_on.iter().any(|off| is_under(site, off))
    }

    pub fn set_site(&mut self, site: &str, on: bool) {
        if on {
            // Also what made it off from above, or nothing would happen.
            self.off_on.retain(|off| !is_under(site, off));
        } else if !self.is_off_on(site) {
            self.off_on.insert(site.to_owned());
        }
    }
}

fn is_under(site: &str, parent: &str) -> bool {
    site.strip_suffix(parent)
        .is_some_and(|rest| rest.is_empty() || rest.ends_with('.'))
}

/// The host without `www.`, or `None` for pages that are not on the web.
pub fn site_of(page: &Url) -> Option<&str> {
    let host = page.host_str().filter(|host| !host.is_empty())?;
    Some(host.strip_prefix("www.").unwrap_or(host))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn on(blocking: &Blocking, page: &str) -> bool {
        blocking.is_on_for(&Url::parse(page).unwrap())
    }

    #[test]
    fn a_site_can_be_left_alone() {
        let mut b = Blocking::default();
        assert!(on(&b, "https://news.test/"));
        b.set_site("news.test", false);
        assert!(!on(&b, "https://news.test/a"));
        assert!(!on(&b, "https://www.news.test/"));
        assert!(!on(&b, "https://live.news.test/"));
        assert!(on(&b, "https://fakenews.test/"));
        assert!(on(&b, "about:blank"));

        b.set_site("live.news.test", true);
        assert!(on(&b, "https://live.news.test/"));
        assert_eq!(b, Blocking::default());
    }

    #[test]
    fn off_means_off_everywhere() {
        let b = Blocking {
            on: false,
            ..Blocking::default()
        };
        assert!(!on(&b, "https://news.test/"));
        assert!(!on(&b, "about:blank"));
    }
}
