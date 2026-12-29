//! Ad and tracker blocking with community filter lists.
//!
//! `lists` gets them and keeps them on disk, `prepare` turns their text into
//! a `Blocker`, and `engine::shield` applies it to pages. Nothing here knows
//! about Servo.

mod lists;
mod prepare;

use std::collections::HashSet;

use adblock::Engine;
use adblock::cosmetic_filter_cache::ProceduralOrActionFilter;
use adblock::request::Request;
use url::Url;

pub use lists::{Lists, Update};

/// Prepared filter lists, ready to answer.
pub struct Blocker {
    engine: Engine,
    /// CSS selectors to hide on every site, one per line. They are not in
    /// `engine`, which only gives them out for known class names.
    generic: String,
}

/// What to hide on one page, as style sheets.
#[derive(Debug, PartialEq)]
pub struct Hiding {
    pub generic: Generic,
    /// Only for this site. Often empty.
    pub specific: String,
}

#[derive(Debug, PartialEq)]
pub enum Generic {
    /// The same sheet as nearly everywhere: `Blocker::generic_sheet`.
    Shared,
    /// This site is excepted from some of the rules.
    Reduced(String),
    None,
}

impl Blocker {
    /// Whether a request made by `page` must not be sent. `kind` is a request
    /// type as uBlock Origin names them: "script", "image", "sub_frame"...
    pub fn blocks(&self, url: &Url, page: &Url, kind: &str, method: &str) -> bool {
        // An address it cannot read has no host, so no list can mean it.
        Request::new(url.as_str(), page.as_str(), kind, method)
            .is_ok_and(|request| self.engine.check_network_request(&request).should_block())
    }

    pub fn hiding(&self, page: &Url) -> Hiding {
        let found = self.engine.url_cosmetic_resources(page.as_str());
        let generic = if found.generichide {
            Generic::None
        } else {
            self.generic_without(&found.exceptions)
        };

        let mut rules: Vec<String> = found.hide_selectors.iter().map(|s| hide(s)).collect();
        rules.extend(found.procedural_actions.iter().filter_map(|f| restyle(f)));
        // In a set's random order, the same page would look like another one.
        rules.sort_unstable();
        Hiding {
            generic,
            specific: rules.concat(),
        }
    }

    pub fn generic_sheet(&self) -> String {
        self.generic.lines().map(hide).collect()
    }

    fn generic_without(&self, exceptions: &HashSet<String>) -> Generic {
        let excepted = |selector: &str| exceptions.contains(selector);
        if exceptions.is_empty() || !self.generic.lines().any(excepted) {
            return Generic::Shared;
        }
        let kept = self.generic.lines().filter(|s| !excepted(s));
        Generic::Reduced(kept.map(hide).collect())
    }
}

impl std::fmt::Debug for Blocker {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Blocker").finish_non_exhaustive()
    }
}

/// One rule per selector: a selector Servo does not know spoils only its own.
fn hide(selector: &str) -> String {
    format!("{selector}{{display:none!important}}\n")
}

/// The `:style()` filters are plain CSS too. The other procedural ones, such
/// as `:has-text()`, would need a script in the page and are left out.
fn restyle(filter: &str) -> Option<String> {
    let filter: ProceduralOrActionFilter = serde_json::from_str(filter).ok()?;
    let (selector, style) = filter.as_css()?;
    // A list must not be able to load anything or leave its own rule.
    let harmless = !style.contains(['{', '}', '\\', '@']) && !style.to_lowercase().contains("url(");
    harmless.then(|| format!("{selector}{{{style}}}\n"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn url(s: &str) -> Url {
        Url::parse(s).unwrap()
    }

    fn blocker(list: &str) -> Blocker {
        prepare::prepare([list.to_owned()])
    }

    #[test]
    fn requests_are_matched_by_address_site_and_kind() {
        let b = blocker(
            "||ads.test^\n||cdn.test^$script,third-party\n@@||ads.test/ok.js\n/banner/*$image\n",
        );
        let page = url("https://news.test/");
        let blocks = |u: &str, kind| b.blocks(&url(u), &page, kind, "GET");
        assert!(blocks("https://ads.test/a.js", "script"));
        assert!(blocks("https://sub.ads.test/a.png", "image"));
        assert!(!blocks("https://ads.test/ok.js", "script"));
        assert!(!blocks("https://notads.test/a.js", "script"));
        assert!(blocks("https://cdn.test/a.js", "script"));
        assert!(!blocks("https://cdn.test/a.png", "image"));
        assert!(!b.blocks(
            &url("https://cdn.test/a.js"),
            &url("https://www.cdn.test/"),
            "script",
            "GET"
        ));
        assert!(blocks("https://news.test/banner/1.png", "image"));
        assert!(!blocks("https://news.test/banner/1.js", "script"));
        assert!(!b.blocks(&url("data:,x"), &page, "image", "GET"));
    }

    #[test]
    fn pages_themselves_are_blocked_only_when_the_list_says_so() {
        let b = blocker("||bad.test^$document\n/banner/*$image\n");
        let bad = url("https://bad.test/");
        let fine = url("https://news.test/banner/");
        assert!(b.blocks(&bad, &bad, "main_frame", "GET"));
        assert!(!b.blocks(&fine, &fine, "main_frame", "GET"));
    }

    #[test]
    fn hiding_is_split_in_generic_and_specific() {
        let b = blocker(
            "##.ad\n###top-ad\n##a[href^=\"https://ads.\"]\nnews.test##.promo\n\
             shop.test#@#.ad\n@@||calm.test^$generichide\n~wiki.test##.sponsor\n",
        );
        let sheet = b.generic_sheet();
        for selector in [".ad", "#top-ad", "a[href^=\"https://ads.\"]", ".sponsor"] {
            assert!(
                sheet.contains(&format!("{selector}{{display:none!important}}\n")),
                "{selector}"
            );
        }
        assert!(!sheet.contains(".promo"));

        let news = b.hiding(&url("https://www.news.test/a"));
        assert_eq!(news.generic, Generic::Shared);
        assert_eq!(news.specific, ".promo{display:none!important}\n");

        let Generic::Reduced(shop) = b.hiding(&url("https://shop.test/")).generic else {
            panic!("the shop has an exception");
        };
        assert!(!shop.contains(".ad{") && shop.contains("#top-ad{"));
        let Generic::Reduced(wiki) = b.hiding(&url("https://wiki.test/")).generic else {
            panic!("the wiki has an exception");
        };
        assert!(!wiki.contains(".sponsor{"));
        assert_eq!(b.hiding(&url("https://calm.test/")).generic, Generic::None);
    }

    #[test]
    fn style_filters_become_rules_and_cannot_load_anything() {
        let b = blocker(
            "a.test##.x:style(margin: 0 !important)\na.test##.y:has-text(Ad)\n\
             b.test##.x:style(background: url(https://spy.test))\n",
        );
        let a = b.hiding(&url("https://a.test/")).specific;
        assert_eq!(a, ".x{margin: 0 !important}\n");
        assert_eq!(b.hiding(&url("https://b.test/")).specific, "");
    }

    #[test]
    fn broken_selectors_do_not_reach_the_style_sheet() {
        let b = blocker("##.a{}\n##.b[\n##.c}\n##.fine\n");
        assert_eq!(b.generic_sheet(), ".fine{display:none!important}\n");
    }
}
