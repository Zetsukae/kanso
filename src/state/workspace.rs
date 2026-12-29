use serde::{Deserialize, Serialize};
use url::Url;

use super::{TabId, WorkspaceId};

/// The colour that tells workspaces apart. The actual shades live in `theme`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Accent {
    Moss,
    Indigo,
    Persimmon,
    Plum,
    Ochre,
}

impl Accent {
    pub const ALL: [Self; 5] = [
        Self::Moss,
        Self::Indigo,
        Self::Persimmon,
        Self::Plum,
        Self::Ochre,
    ];
}

/// A tab is only an address and a title. Its page (a Servo `WebView`) is
/// created the first time it is shown, so restored tabs cost next to nothing.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Tab {
    pub id: TabId,
    pub url: Url,
    #[serde(default)]
    pub title: String,
}

impl Tab {
    pub fn new(id: TabId, url: Url) -> Self {
        Self {
            id,
            url,
            title: String::new(),
        }
    }

    /// The title, or the host while the page has not given one.
    pub fn label(&self) -> &str {
        if !self.title.trim().is_empty() {
            self.title.trim()
        } else {
            self.url.host_str().unwrap_or(self.url.as_str())
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Pane {
    #[default]
    Left,
    Right,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Split {
    /// The tab on the right. The left one is `Workspace::shown`.
    pub right: TabId,
    /// Share of the width given to the left pane.
    pub ratio: f32,
    pub focus: Pane,
}

impl Split {
    pub const RATIO: std::ops::RangeInclusive<f32> = 0.2..=0.8;
}

/// Invariants, kept by every method here:
/// - `shown` is `None` only when there are no tabs;
/// - `shown` and `split.right` are different tabs of this workspace.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Workspace {
    pub id: WorkspaceId,
    pub name: String,
    pub accent: Accent,
    #[serde(default)]
    tabs: Vec<Tab>,
    #[serde(default)]
    shown: Option<TabId>,
    #[serde(default)]
    split: Option<Split>,
}

impl Workspace {
    pub fn new(id: WorkspaceId, name: String, accent: Accent) -> Self {
        Self {
            id,
            name,
            accent,
            tabs: Vec::new(),
            shown: None,
            split: None,
        }
    }

    pub fn tabs(&self) -> &[Tab] {
        &self.tabs
    }

    pub fn tab(&self, id: TabId) -> Option<&Tab> {
        self.tabs.iter().find(|t| t.id == id)
    }

    pub fn tab_mut(&mut self, id: TabId) -> Option<&mut Tab> {
        self.tabs.iter_mut().find(|t| t.id == id)
    }

    pub fn left(&self) -> Option<TabId> {
        self.shown
    }

    pub fn split(&self) -> Option<Split> {
        self.split
    }

    pub fn is_visible(&self, id: TabId) -> bool {
        self.shown == Some(id) || self.split.is_some_and(|s| s.right == id)
    }

    /// The tab that receives the keyboard and the navigation commands.
    pub fn focused(&self) -> Option<TabId> {
        match self.split {
            Some(split) if split.focus == Pane::Right => Some(split.right),
            _ => self.shown,
        }
    }

    pub(super) fn insert(&mut self, tab: Tab, select: bool) {
        let id = tab.id;
        let at = self
            .focused()
            .and_then(|f| self.index(f))
            .map_or(self.tabs.len(), |i| i + 1);
        self.tabs.insert(at, tab);
        if select || self.shown.is_none() {
            self.select(id);
        }
    }

    /// Shows a tab in the focused pane, or focuses its pane if it is already
    /// on screen.
    pub fn select(&mut self, id: TabId) {
        if self.index(id).is_none() {
            return;
        }
        let shown = self.shown;
        match &mut self.split {
            Some(split) if split.right == id => split.focus = Pane::Right,
            Some(split) if shown == Some(id) => split.focus = Pane::Left,
            Some(split) if split.focus == Pane::Right => split.right = id,
            _ => self.shown = Some(id),
        }
    }

    /// Selects the next (`1`) or previous (`-1`) tab of the list.
    pub fn cycle(&mut self, step: isize) {
        let Some(current) = self.focused().and_then(|f| self.index(f)) else {
            return;
        };
        let next = (current as isize + step).rem_euclid(self.tabs.len() as isize);
        self.select(self.tabs[next as usize].id);
    }

    pub fn close(&mut self, id: TabId) {
        let Some(index) = self.index(id) else {
            return;
        };
        self.tabs.remove(index);

        match self.split {
            Some(split) if split.right == id => self.split = None,
            Some(split) if self.shown == Some(id) => {
                self.shown = Some(split.right);
                self.split = None;
            }
            _ if self.shown == Some(id) => {
                let neighbour = index.min(self.tabs.len().saturating_sub(1));
                self.shown = self.tabs.get(neighbour).map(|t| t.id);
            }
            _ => {}
        }
    }

    /// Puts a tab in the right pane. If it is the one on the left, a
    /// neighbour takes its place there.
    pub fn open_split(&mut self, id: TabId) {
        let Some(index) = self.index(id) else {
            return;
        };
        if self.shown == Some(id) {
            let other = self
                .split
                .map(|s| s.right)
                .or_else(|| self.tabs.get(index + 1).map(|t| t.id))
                .or_else(|| index.checked_sub(1).map(|i| self.tabs[i].id));
            let Some(other) = other else {
                return;
            };
            self.shown = Some(other);
        }
        self.split = Some(Split {
            right: id,
            ratio: self.split.map_or(0.5, |s| s.ratio),
            focus: Pane::Right,
        });
    }

    /// Goes back to one pane and keeps the focused tab.
    pub fn close_split(&mut self) {
        self.shown = self.focused();
        self.split = None;
    }

    pub fn focus_pane(&mut self, pane: Pane) {
        if let Some(split) = &mut self.split {
            split.focus = pane;
        }
    }

    pub fn set_split_ratio(&mut self, ratio: f32) {
        if let Some(split) = &mut self.split
            && ratio.is_finite()
        {
            split.ratio = ratio.clamp(*Split::RATIO.start(), *Split::RATIO.end());
        }
    }

    pub(super) fn repair(&mut self) {
        let mut seen = std::collections::HashSet::new();
        self.tabs.retain(|t| seen.insert(t.id));
        if self.shown.is_none_or(|id| self.index(id).is_none()) {
            self.shown = self.tabs.first().map(|t| t.id);
        }
        if let Some(split) = self.split {
            if self.index(split.right).is_none() || self.shown == Some(split.right) {
                self.split = None;
            } else {
                self.split = Some(Split {
                    ratio: 0.5,
                    ..split
                });
                self.set_split_ratio(split.ratio);
            }
        }
    }

    fn index(&self, id: TabId) -> Option<usize> {
        self.tabs.iter().position(|t| t.id == id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn workspace(count: u64) -> Workspace {
        let mut w = Workspace::new(WorkspaceId(100), "Test".to_owned(), Accent::Moss);
        for id in 1..=count {
            let url = Url::parse(&format!("https://{id}.test")).unwrap();
            w.insert(Tab::new(TabId(id), url), true);
        }
        w
    }

    fn check(w: &Workspace) {
        assert_eq!(w.shown.is_none(), w.tabs.is_empty());
        if let Some(shown) = w.shown {
            assert!(w.tab(shown).is_some());
        }
        if let Some(split) = w.split {
            assert!(w.tab(split.right).is_some());
            assert_ne!(Some(split.right), w.shown);
        }
    }

    #[test]
    fn closing_moves_to_a_neighbour() {
        let mut w = workspace(3);
        w.select(TabId(2));
        w.close(TabId(2));
        assert_eq!(w.focused(), Some(TabId(3)));
        w.close(TabId(3));
        assert_eq!(w.focused(), Some(TabId(1)));
        w.close(TabId(1));
        assert_eq!(w.focused(), None);
        check(&w);
    }

    #[test]
    fn selecting_replaces_only_the_focused_pane() {
        let mut w = workspace(3);
        w.select(TabId(1));
        w.open_split(TabId(2));
        assert_eq!(w.focused(), Some(TabId(2)));
        w.select(TabId(3));
        assert_eq!(
            (w.left(), w.split().unwrap().right),
            (Some(TabId(1)), TabId(3))
        );
        w.select(TabId(1));
        assert_eq!(w.split().unwrap().focus, Pane::Left);
        assert_eq!(w.split().unwrap().right, TabId(3));
        check(&w);
    }

    #[test]
    fn splitting_the_shown_tab_brings_a_neighbour() {
        let mut w = workspace(2);
        w.select(TabId(2));
        w.open_split(TabId(2));
        assert_eq!((w.left(), w.focused()), (Some(TabId(1)), Some(TabId(2))));
        check(&w);

        let mut alone = workspace(1);
        alone.open_split(TabId(1));
        assert_eq!(alone.split(), None);
    }

    #[test]
    fn closing_a_split_tab_keeps_the_other() {
        let mut w = workspace(2);
        w.select(TabId(1));
        w.open_split(TabId(2));
        w.close(TabId(1));
        assert_eq!((w.left(), w.split()), (Some(TabId(2)), None));
        check(&w);
    }

    #[test]
    fn cycling_wraps_around() {
        let mut w = workspace(3);
        w.cycle(1);
        assert_eq!(w.focused(), Some(TabId(1)));
        w.cycle(-1);
        assert_eq!(w.focused(), Some(TabId(3)));
    }

    #[test]
    fn invariants_survive_every_short_sequence() {
        // 3 tabs, 4 kinds of action, every sequence of 4 actions.
        for code in 0..12_usize.pow(4) {
            let mut w = workspace(3);
            let mut rest = code;
            for _ in 0..4 {
                let id = TabId((rest % 3) as u64 + 1);
                match rest / 3 % 4 {
                    0 => w.select(id),
                    1 => w.close(id),
                    2 => w.open_split(id),
                    _ => w.close_split(),
                }
                rest /= 12;
                check(&w);
            }
        }
    }

    #[test]
    fn repair_drops_a_dangling_split() {
        let mut w = workspace(2);
        w.split = Some(Split {
            right: TabId(9),
            ratio: f32::NAN,
            focus: Pane::Right,
        });
        w.shown = Some(TabId(8));
        w.repair();
        check(&w);
        assert_eq!(w.shown, Some(TabId(1)));
    }
}
