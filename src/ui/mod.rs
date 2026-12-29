//! Kanso's interface. It reads the state and answers with `Command`s; it
//! never changes the state itself.

mod command_bar;
mod icons;
mod shield;
mod sidebar;
mod viewport;

use egui::{Context, Order, Pos2, Rect};

use crate::engine::Engine;
use crate::net::Destination;
use crate::state::{BrowserState, Pane, TabId, WorkspaceId};

pub use command_bar::CommandBar;
pub use shield::Filters;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OpenIn {
    CurrentTab,
    NewTab,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Command {
    OpenBar(OpenIn),
    Go(Destination, OpenIn),
    Back,
    Forward,
    Reload,
    /// Multiplies the page zoom, or resets it with `None`.
    Zoom(Option<f32>),

    SelectTab(TabId),
    CycleTab(isize),
    CloseTab(TabId),
    CloseFocusedTab,

    OpenSplit(TabId),
    ToggleSplit,
    CloseSplit,
    SetSplitRatio(f32),

    SwitchWorkspace(WorkspaceId),
    AddWorkspace(String),
    RenameWorkspace(WorkspaceId, String),
    DeleteWorkspace(WorkspaceId),

    ToggleCompact,
    ToggleSidebar,
    SetSidebarOpen(bool),
    SetSidebarWidth(f32),

    UpdateFilters,
    SetBlocking(bool),
    SetBlockingOn {
        site: String,
        on: bool,
    },
}

/// Where a page is on screen, in egui points.
#[derive(Clone, Copy, Debug)]
pub struct PageArea {
    pub tab: TabId,
    pub pane: Pane,
    pub rect: Rect,
}

#[derive(Default)]
pub struct Chrome {
    pub bar: CommandBar,
    pub filters: Filters,
    sidebar: sidebar::Sidebar,
    pages: Vec<PageArea>,
}

impl Chrome {
    pub fn show(
        &mut self,
        ui: &mut egui::Ui,
        state: &BrowserState,
        engine: &mut Engine,
        out: &mut Vec<Command>,
    ) {
        let background = ui.visuals().panel_fill;
        ui.painter().rect_filled(ui.max_rect(), 0.0, background);

        if state.prefs.compact {
            viewport::show(ui, state, engine, &mut self.pages, out);
            self.sidebar
                .show_overlay(ui, state, engine, &self.filters, out);
        } else {
            self.sidebar
                .show_docked(ui, state, engine, &self.filters, out);
            viewport::show(ui, state, engine, &mut self.pages, out);
        }
        self.bar.show(ui.ctx(), &state.prefs.search_url, out);
    }

    /// The page under a point, unless something of Kanso's lies over it.
    pub fn page_at(&self, ctx: &Context, at: Pos2) -> Option<PageArea> {
        let covered = self.bar.is_open()
            || ctx
                .layer_id_at(at)
                .is_some_and(|layer| layer.order != Order::Background);
        if covered {
            return None;
        }
        self.pages.iter().copied().find(|p| p.rect.contains(at))
    }

    pub fn page(&self, tab: TabId) -> Option<PageArea> {
        self.pages.iter().copied().find(|p| p.tab == tab)
    }

    /// Whether the interface must see pointer moves even over a page, to slide
    /// the compact sidebar in or out.
    pub fn follows_pointer(&self, state: &BrowserState, at: Pos2) -> bool {
        state.prefs.compact && (self.sidebar.is_revealed() || at.x <= sidebar::EDGE)
    }
}
