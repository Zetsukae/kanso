//! From the text of filter lists to a `Blocker`.

use std::collections::BTreeSet;

use adblock::lists::{FilterSet, ParseOptions, ParsedLine, parse_filter};
use adblock::{Engine, filters::cosmetic::CosmeticFilter};

use super::Blocker;

/// Takes a second or so with all the lists: not for the window's thread.
pub fn prepare(lists: impl IntoIterator<Item = String>) -> Blocker {
    let options = ParseOptions::default();
    let mut set = FilterSet::new(false);
    let mut generic = BTreeSet::new();
    for list in lists {
        let mut rest = String::with_capacity(list.len());
        for line in for_kanso(&list) {
            if !is_only_generic(line, options, &mut generic) {
                rest.push_str(line);
                rest.push('\n');
            }
        }
        set.add_filter_list(rest, options);
    }
    Blocker {
        engine: Engine::new_with_filter_set(set),
        generic: generic.into_iter().collect::<Vec<_>>().join("\n"),
    }
}

/// Notes the selector of a filter that hides something on every site. Returns
/// whether that is all the line does.
fn is_only_generic(line: &str, options: ParseOptions, generic: &mut BTreeSet<String>) -> bool {
    // Most lines are network filters: do not read them twice.
    if !line.contains("##") {
        return false;
    }
    let Ok(ParsedLine::Cosmetic(filter)) = parse_filter(line, false, options) else {
        return false;
    };
    let mut note = |filter: &CosmeticFilter| {
        if filter.action.is_none()
            && let Some(selector) = filter.plain_css_selector()
        {
            generic.insert(selector.to_owned());
        }
    };
    if !filter.has_hostname_constraint() {
        note(&filter);
        return true;
    }
    // `~site##selector`: everywhere but there. The exception stays a filter.
    if let Some(everywhere) = filter.hidden_generic_rule() {
        note(&everywhere);
    }
    false
}

/// Drops the lines that uBlock Origin's lists keep for other browsers, between
/// `!#if` and `!#endif`.
fn for_kanso(list: &str) -> impl Iterator<Item = &str> {
    // One entry per open `!#if`: is its current half meant for us?
    let mut open: Vec<bool> = Vec::new();
    list.lines().filter(move |line| {
        let Some(directive) = line.trim().strip_prefix("!#") else {
            return open.iter().all(|&ours| ours);
        };
        if let Some(condition) = directive.strip_prefix("if ") {
            open.push(holds(condition));
        } else if directive.starts_with("else") {
            if let Some(last) = open.last_mut() {
                *last = !*last;
            }
        } else if directive.starts_with("endif") {
            open.pop();
        }
        false
    })
}

/// `!a && b || c`. Parentheses are not used by the lists.
fn holds(condition: &str) -> bool {
    let is_true = |word: &str| match word.trim().strip_prefix('!') {
        Some(word) => !is_ours(word.trim()),
        None => is_ours(word.trim()),
    };
    condition
        .split("||")
        .any(|part| part.split("&&").all(is_true))
}

/// Kanso is not Chromium, Firefox, Safari or a phone, and cannot do what the
/// `cap_` words mean, except for style sheets of the user.
fn is_ours(word: &str) -> bool {
    matches!(word, "true" | "ext_ublock" | "cap_user_stylesheet")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parts_for_other_browsers_are_dropped() {
        let list = "a\n!#if env_firefox\nb\n!#else\nc\n!#if !env_mobile\nd\n!#endif\n!#endif\n\
                    !#if env_safari\n!#if true\ne\n!#endif\n!#else\nf\n!#endif\n!#include x\ng";
        let kept: Vec<_> = for_kanso(list).collect();
        assert_eq!(kept, ["a", "c", "d", "f", "g"]);
    }

    #[test]
    fn conditions() {
        assert!(holds("!env_chromium && !env_safari"));
        assert!(holds("env_chromium || !env_mobile"));
        assert!(!holds("cap_html_filtering"));
        assert!(!holds("!env_mobile && env_firefox"));
    }
}
