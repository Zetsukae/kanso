//! The shield button and its menu: ads and trackers.

use std::time::SystemTime;

use egui::{Align, Button, Layout, Popup, PopupCloseBehavior, RichText, Ui, vec2};

use crate::engine::Engine;
use crate::state::{BrowserState, site_of};

use super::Command;
use super::icons::{self, Icon};

/// How the filter lists are doing.
#[derive(Debug, Default)]
pub struct Filters {
    /// There is at least one list to block with.
    pub ready: bool,
    pub updated: Option<SystemTime>,
    pub updating: bool,
    /// Lists that the last update could not get.
    pub failed: Vec<&'static str>,
}

pub fn button(
    ui: &mut Ui,
    state: &BrowserState,
    engine: &Engine,
    filters: &Filters,
    out: &mut Vec<Command>,
) {
    let blocking = &state.prefs.blocking;
    let workspace = state.active();
    let tab = workspace.focused().and_then(|id| workspace.tab(id));
    let on_here = tab.map_or(blocking.on, |tab| blocking.is_on_for(&tab.url));
    let (icon, hint) = if !filters.ready {
        (Icon::Shield, "Ads and trackers: no filter lists yet")
    } else if on_here {
        (Icon::ShieldOn, "Ads and trackers are blocked")
    } else {
        (Icon::ShieldOff, "Ads and trackers are not blocked here")
    };
    let button = icons::button(ui, icon, hint, true);

    Popup::menu(&button)
        .close_behavior(PopupCloseBehavior::CloseOnClickOutside)
        .show(|ui| {
            ui.set_width(236.0);
            ui.label(RichText::new("Ads and trackers").strong());
            if filters.ready {
                if let Some(tab) = tab.filter(|_| on_here) {
                    let blocked = match engine.blocked(tab.id) {
                        0 => "Nothing blocked on this page".to_owned(),
                        n => format!("{n} blocked on this page"),
                    };
                    note(ui, &blocked);
                } else if !on_here {
                    note(ui, "Not blocked");
                }
                if blocking.on
                    && let Some(site) = tab.and_then(|tab| site_of(&tab.url))
                {
                    let text = if on_here {
                        "Turn off for"
                    } else {
                        "Turn on for"
                    };
                    if row(ui, &format!("{text} {site}")) {
                        out.push(Command::SetBlockingOn {
                            site: site.to_owned(),
                            on: !on_here,
                        });
                    }
                }
                let text = if blocking.on {
                    "Turn off everywhere"
                } else {
                    "Turn on"
                };
                if row(ui, text) {
                    out.push(Command::SetBlocking(!blocking.on));
                }
                ui.separator();
            }
            lists(ui, filters, out);
        });
}

fn lists(ui: &mut Ui, filters: &Filters, out: &mut Vec<Command>) {
    let status = if filters.updating {
        "Downloading the filter lists...".to_owned()
    } else if !filters.ready {
        "Kanso needs filter lists to block with. It downloads nothing by itself: \
         this gets EasyList, EasyPrivacy and the uBlock Origin lists, about 2 MB."
            .to_owned()
    } else {
        match filters.updated {
            Some(at) => format!("Filter lists updated {}", ago(at, SystemTime::now())),
            None => "Filter lists".to_owned(),
        }
    };
    note(ui, &status);
    if !filters.updating && !filters.failed.is_empty() {
        let failed = filters.failed.join(", ");
        note(ui, &format!("Could not be downloaded: {failed}"));
    }
    if !filters.updating {
        let text = if filters.ready {
            "Update the filter lists"
        } else {
            "Download the filter lists"
        };
        if row(ui, text) {
            out.push(Command::UpdateFilters);
        }
    }
}

fn note(ui: &mut Ui, text: &str) {
    // Menus stretch their lines to both edges, which spaces out a paragraph.
    ui.with_layout(Layout::top_down(Align::Min), |ui| {
        ui.label(RichText::new(text).small().weak());
    });
}

/// Menus are justified, so it takes the whole width.
fn row(ui: &mut Ui, text: &str) -> bool {
    let button = Button::new(text).truncate().min_size(vec2(0.0, 28.0));
    ui.add(button).clicked()
}

fn ago(then: SystemTime, now: SystemTime) -> String {
    let days = now
        .duration_since(then)
        .map_or(0, |passed| passed.as_secs() / 86_400);
    match days {
        0 => "today".to_owned(),
        1 => "yesterday".to_owned(),
        _ => format!("{days} days ago"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn ages_are_told_in_days() {
        let day = Duration::from_secs(86_400);
        let now = SystemTime::UNIX_EPOCH + day * 1000;
        assert_eq!(ago(now - day / 2, now), "today");
        assert_eq!(ago(now + day, now), "today");
        assert_eq!(ago(now - day, now), "yesterday");
        assert_eq!(ago(now - day * 9, now), "9 days ago");
    }
}
