//! Everything Kanso remembers: workspaces, their tabs, and a few preferences.
//!
//! This module knows nothing about Servo or egui. The UI reads it, and only
//! `App` changes it.

mod blocking;
mod store;
mod workspace;

use serde::{Deserialize, Serialize};
use url::Url;

pub use blocking::{Blocking, site_of};
pub use store::{Paths, ProfileLock, load, save};
pub use workspace::{Accent, Pane, Split, Tab, Workspace};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct TabId(u64);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct WorkspaceId(u64);

impl std::fmt::Display for WorkspaceId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.0.fmt(f)
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Prefs {
    /// The sidebar hides itself and slides over the page at the left edge.
    pub compact: bool,
    pub sidebar_open: bool,
    pub sidebar_width: f32,
    /// `{}` is replaced by the encoded search terms.
    pub search_url: String,
    pub blocking: Blocking,
}

impl Default for Prefs {
    fn default() -> Self {
        Self {
            compact: false,
            sidebar_open: true,
            sidebar_width: 232.0,
            search_url: "https://duckduckgo.com/?q={}".to_owned(),
            blocking: Blocking::default(),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct WindowGeometry {
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
    pub maximized: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct BrowserState {
    next_id: u64,
    active: WorkspaceId,
    workspaces: Vec<Workspace>,
    #[serde(default)]
    pub prefs: Prefs,
    #[serde(default)]
    pub window: Option<WindowGeometry>,
}

impl Default for BrowserState {
    fn default() -> Self {
        let id = WorkspaceId(1);
        Self {
            next_id: 2,
            active: id,
            workspaces: vec![Workspace::new(id, "Personal".to_owned(), Accent::Moss)],
            prefs: Prefs::default(),
            window: None,
        }
    }
}

impl BrowserState {
    pub fn workspaces(&self) -> &[Workspace] {
        &self.workspaces
    }

    pub fn active_id(&self) -> WorkspaceId {
        self.active
    }

    pub fn active(&self) -> &Workspace {
        self.workspaces
            .iter()
            .find(|w| w.id == self.active)
            .expect("the active workspace always exists")
    }

    pub fn active_mut(&mut self) -> &mut Workspace {
        let active = self.active;
        self.workspaces
            .iter_mut()
            .find(|w| w.id == active)
            .expect("the active workspace always exists")
    }

    /// Adds a tab to the active workspace, right after the focused one, and
    /// shows it in the focused pane when `select` is set.
    pub fn open_tab(&mut self, url: Url, select: bool) -> TabId {
        let id = TabId(self.fresh_id());
        self.active_mut().insert(Tab::new(id, url), select);
        id
    }

    pub fn add_workspace(&mut self, name: &str) -> Option<WorkspaceId> {
        let name = name.trim();
        if name.is_empty() {
            return None;
        }
        let id = WorkspaceId(self.fresh_id());
        let accent = Accent::ALL[self.workspaces.len() % Accent::ALL.len()];
        self.workspaces
            .push(Workspace::new(id, name.to_owned(), accent));
        Some(id)
    }

    pub fn rename_workspace(&mut self, id: WorkspaceId, name: &str) {
        let name = name.trim();
        if let Some(workspace) = self.workspaces.iter_mut().find(|w| w.id == id)
            && !name.is_empty()
        {
            workspace.name = name.to_owned();
        }
    }

    /// Returns whether the active workspace changed.
    pub fn activate(&mut self, id: WorkspaceId) -> bool {
        let known = self.workspaces.iter().any(|w| w.id == id);
        let changed = known && id != self.active;
        if changed {
            self.active = id;
        }
        changed
    }

    /// The active workspace cannot be removed: its profile is in use.
    pub fn remove_workspace(&mut self, id: WorkspaceId) -> bool {
        if id == self.active {
            return false;
        }
        let before = self.workspaces.len();
        self.workspaces.retain(|w| w.id != id);
        self.workspaces.len() != before
    }

    fn fresh_id(&mut self) -> u64 {
        let id = self.next_id;
        self.next_id += 1;
        id
    }

    /// Restores the rules the rest of the code relies on, for a file that was
    /// edited by hand or written by another version.
    fn repair(&mut self) {
        if self.workspaces.is_empty() {
            let Self { prefs, window, .. } = std::mem::take(self);
            self.prefs = prefs;
            self.window = window;
            return;
        }
        if !self.workspaces.iter().any(|w| w.id == self.active) {
            self.active = self.workspaces[0].id;
        }
        let highest = self
            .workspaces
            .iter()
            .flat_map(|w| w.tabs().iter().map(|t| t.id.0).chain([w.id.0]))
            .max()
            .unwrap_or(0);
        self.next_id = self.next_id.max(highest + 1);
        for workspace in &mut self.workspaces {
            workspace.repair();
        }
        if !self.prefs.sidebar_width.is_finite() {
            self.prefs.sidebar_width = Prefs::default().sidebar_width;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    pub(super) fn url(s: &str) -> Url {
        Url::parse(s).unwrap()
    }

    #[test]
    fn ids_are_never_reused() {
        let mut state = BrowserState::default();
        let a = state.open_tab(url("https://a.test"), true);
        state.active_mut().close(a);
        let b = state.open_tab(url("https://b.test"), true);
        assert_ne!(a, b);
    }

    #[test]
    fn workspaces_keep_their_own_tabs() {
        let mut state = BrowserState::default();
        state.open_tab(url("https://a.test"), true);
        let work = state.add_workspace("  Work ").unwrap();
        assert_eq!(state.workspaces()[1].name, "Work");
        assert!(state.activate(work));
        assert!(state.active().tabs().is_empty());
        assert!(!state.activate(work), "already active");
    }

    #[test]
    fn active_workspace_cannot_be_removed() {
        let mut state = BrowserState::default();
        let first = state.active_id();
        let work = state.add_workspace("Work").unwrap();
        assert!(!state.remove_workspace(first));
        assert!(state.remove_workspace(work));
        assert_eq!(state.workspaces().len(), 1);
    }

    #[test]
    fn empty_names_are_refused() {
        let mut state = BrowserState::default();
        assert_eq!(state.add_workspace("   "), None);
        state.rename_workspace(state.active_id(), " ");
        assert_eq!(state.active().name, "Personal");
    }

    #[test]
    fn repair_fixes_a_damaged_file() {
        let mut state = BrowserState::default();
        state.open_tab(url("https://a.test"), true);
        state.active = WorkspaceId(99);
        state.next_id = 0;
        state.repair();
        assert_eq!(state.active_id(), WorkspaceId(1));
        assert_eq!(state.next_id, 3);

        state.workspaces.clear();
        state.prefs.compact = true;
        state.repair();
        assert_eq!(state.workspaces().len(), 1);
        assert!(state.prefs.compact, "preferences survive");
    }
}
