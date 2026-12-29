//! The left sidebar: address, vertical tabs, workspaces.

use egui::{
    Align, Area, Color32, Context, FontId, Frame, Id, Layout, Margin, Order, Panel, Popup,
    PopupCloseBehavior, Rect, RichText, ScrollArea, Sense, TextEdit, TextWrapMode, Ui, UiBuilder,
    Vec2, WidgetInfo, WidgetText, accesskit::Role, pos2, vec2,
};

use crate::engine::Engine;
use crate::state::{BrowserState, Tab, Workspace};
use crate::theme;

use super::icons::{self, Icon};
use super::{Command, Filters, OpenIn, shield};

/// Width of the strip at the window's edge that calls the compact sidebar.
pub const EDGE: f32 = 6.0;
/// How far the pointer may stray from the compact sidebar before it leaves.
const LEEWAY: f32 = 24.0;
const WIDTH: std::ops::RangeInclusive<f32> = 176.0..=420.0;
const ROW: f32 = 32.0;

#[derive(Default)]
pub struct Sidebar {
    revealed: bool,
    /// Text of the workspace name field, for a new or a renamed workspace.
    name: String,
}

impl Sidebar {
    pub fn is_revealed(&self) -> bool {
        self.revealed
    }

    /// Beside the page, resizable, sliding when it is opened or closed.
    pub fn show_docked(
        &mut self,
        ui: &mut Ui,
        state: &BrowserState,
        engine: &Engine,
        filters: &Filters,
        out: &mut Vec<Command>,
    ) {
        self.revealed = false;
        let mut open = state.prefs.sidebar_open;
        let shown = Panel::left("sidebar")
            .resizable(true)
            .show_separator_line(false)
            .default_size(state.prefs.sidebar_width)
            .size_range(WIDTH)
            .frame(Frame::NONE.inner_margin(Margin::same(10)))
            .show_collapsible(ui, &mut open, |ui| {
                self.contents(ui, state, engine, filters, out)
            });

        if open != state.prefs.sidebar_open {
            out.push(Command::SetSidebarOpen(open));
        } else if let Some(shown) = shown
            && open
            && ui.ctx().input(|i| i.pointer.any_released())
        {
            let width = shown.response.rect.width().round();
            if WIDTH.contains(&width) && width != state.prefs.sidebar_width {
                out.push(Command::SetSidebarWidth(width));
            }
        }
    }

    /// Compact mode: over the page, only while the pointer asks for it.
    pub fn show_overlay(
        &mut self,
        ui: &mut Ui,
        state: &BrowserState,
        engine: &Engine,
        filters: &Filters,
        out: &mut Vec<Command>,
    ) {
        let ctx = ui.ctx().clone();
        let screen = ui.max_rect();
        let width = state
            .prefs
            .sidebar_width
            .clamp(*WIDTH.start(), *WIDTH.end());
        self.revealed = self.wants_reveal(&ctx, width);

        let slide = ctx.animate_bool_with_time_and_easing(
            Id::unique("compact_sidebar"),
            self.revealed,
            0.16,
            egui::emath::easing::cubic_out,
        );
        if slide <= 0.0 {
            return;
        }
        let margin = 8.0;
        let left = screen.left() + margin - (1.0 - slide) * (width + 2.0 * margin);
        let frame = Frame::window(ui.style())
            .fill(ui.visuals().panel_fill)
            .inner_margin(Margin::same(10));
        let size = vec2(width, screen.height() - 2.0 * margin);
        Area::new(Id::unique("compact_sidebar_area"))
            .order(Order::Middle)
            .constrain(false)
            .fade_in(false)
            .fixed_pos(pos2(left, screen.top() + margin))
            .show(&ctx, |ui| {
                // The size is fixed: the contents must not stretch the frame.
                let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
                let inside = rect - frame.total_margin();
                ui.painter().add(frame.paint(inside));
                let mut ui = ui.new_child(UiBuilder::new().max_rect(inside));
                self.contents(&mut ui, state, engine, filters, out);
            });
    }

    fn wants_reveal(&self, ctx: &Context, width: f32) -> bool {
        if self.revealed && ctx.any_popup_open() {
            return true;
        }
        // While a button is held, the page may be selecting text.
        let (pointer, held) = ctx.input(|i| (i.pointer.latest_pos(), i.pointer.any_down()));
        match pointer {
            Some(at) if self.revealed => held || at.x <= width + LEEWAY,
            Some(at) => !held && at.x <= EDGE,
            None => false,
        }
    }

    fn contents(
        &mut self,
        ui: &mut Ui,
        state: &BrowserState,
        engine: &Engine,
        filters: &Filters,
        out: &mut Vec<Command>,
    ) {
        let workspace = state.active();
        toolbar(ui, state, engine, filters, out);
        ui.add_space(4.0);
        address(ui, workspace, out);
        ui.add_space(10.0);

        // The bottom row is placed first, so the tabs get what is left.
        ui.with_layout(Layout::bottom_up(Align::Min), |ui| {
            self.workspaces(ui, state, out);
            ui.add_space(6.0);
            ui.with_layout(Layout::top_down(Align::Min), |ui| {
                self.workspace_name(ui, workspace, out);
                tabs(ui, workspace, engine, out);
            });
        });
    }

    fn workspace_name(&mut self, ui: &mut Ui, workspace: &Workspace, out: &mut Vec<Command>) {
        let label = RichText::new(&workspace.name).small().strong();
        let label = label.color(accent(ui, workspace));
        let title = ui
            .add(egui::Label::new(label).truncate().sense(Sense::click()))
            .on_hover_text("Click to rename");
        if title.clicked() {
            self.name.clone_from(&workspace.name);
        }
        Popup::menu(&title)
            .close_behavior(PopupCloseBehavior::CloseOnClickOutside)
            .show(|ui| {
                if self.name_field(ui, "Rename") {
                    out.push(Command::RenameWorkspace(workspace.id, self.name.clone()));
                }
            });
        ui.add_space(2.0);
    }

    /// One dot per workspace, then the buttons.
    fn workspaces(&mut self, ui: &mut Ui, state: &BrowserState, out: &mut Vec<Command>) {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 2.0;
            let compact = icons::button(ui, Icon::Compact, "Compact mode (Ctrl+Shift+B)", true);
            if compact.clicked() {
                out.push(Command::ToggleCompact);
            }
            let can_split = state.active().tabs().len() > 1;
            if icons::button(ui, Icon::Split, "Split view (Ctrl+Shift+E)", can_split).clicked() {
                out.push(Command::ToggleSplit);
            }
            ui.add_space(4.0);

            for workspace in state.workspaces() {
                workspace_dot(ui, workspace, workspace.id == state.active_id(), out);
            }

            let add = icons::button(ui, Icon::Plus, "New workspace", true);
            if add.clicked() {
                self.name.clear();
            }
            Popup::menu(&add)
                .close_behavior(PopupCloseBehavior::CloseOnClickOutside)
                .show(|ui| {
                    if self.name_field(ui, "Create") {
                        out.push(Command::AddWorkspace(self.name.clone()));
                    }
                    ui.label(
                        RichText::new("Has its own cookies and logins")
                            .small()
                            .weak(),
                    );
                });
        });
    }

    /// Returns true once, when a name has been confirmed.
    fn name_field(&mut self, ui: &mut Ui, action: &str) -> bool {
        ui.horizontal(|ui| {
            let field = ui.add(
                TextEdit::singleline(&mut self.name)
                    .hint_text("Name")
                    .char_limit(40)
                    .desired_width(150.0),
            );
            let submitted = field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            if !field.has_focus() && !submitted {
                field.request_focus();
            }
            let named = !self.name.trim().is_empty();
            let clicked = ui.add_enabled(named, egui::Button::new(action)).clicked();
            let done = named && (submitted || clicked);
            if done {
                Popup::close_all(ui.ctx());
            }
            done
        })
        .inner
    }
}

fn accent(ui: &Ui, workspace: &Workspace) -> Color32 {
    theme::accent(workspace.accent, ui.theme())
}

fn toolbar(
    ui: &mut Ui,
    state: &BrowserState,
    engine: &Engine,
    filters: &Filters,
    out: &mut Vec<Command>,
) {
    let workspace = state.active();
    let focused = workspace.focused();
    let can =
        |ask: fn(&Engine, crate::state::TabId) -> bool| focused.is_some_and(|t| ask(engine, t));
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 2.0;
        if icons::button(ui, Icon::Back, "Back (Alt+Left)", can(Engine::can_go_back)).clicked() {
            out.push(Command::Back);
        }
        let forward = can(Engine::can_go_forward);
        if icons::button(ui, Icon::Forward, "Forward (Alt+Right)", forward).clicked() {
            out.push(Command::Forward);
        }
        if icons::button(ui, Icon::Reload, "Reload (Ctrl+R)", focused.is_some()).clicked() {
            out.push(Command::Reload);
        }
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if icons::button(ui, Icon::Plus, "New tab (Ctrl+T)", true).clicked() {
                out.push(Command::OpenBar(OpenIn::NewTab));
            }
            shield::button(ui, state, engine, filters, out);
        });
    });
}

/// Shows where the page comes from, and opens the command bar.
fn address(ui: &mut Ui, workspace: &Workspace, out: &mut Vec<Command>) {
    let tab = workspace.focused().and_then(|id| workspace.tab(id));
    let text = match tab {
        Some(tab) => tab.url.host_str().unwrap_or(tab.url.as_str()),
        None => "Search or enter an address",
    };
    let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), 34.0), Sense::click());
    let visuals = ui.visuals();
    let fill = if response.hovered() {
        visuals.widgets.hovered.bg_fill
    } else {
        visuals.extreme_bg_color
    };
    let color = if tab.is_some() {
        visuals.text_color()
    } else {
        visuals.weak_text_color()
    };
    ui.painter().rect_filled(rect, 9.0, fill);
    text_in(ui, rect.shrink2(vec2(12.0, 0.0)), text, color);
    response.widget_info(|| WidgetInfo::labeled(Role::Button, true, "Address"));

    let response = match tab {
        Some(tab) => response.on_hover_text(tab.url.as_str()),
        None => response,
    };
    if response.clicked() {
        let target = if tab.is_some() {
            OpenIn::CurrentTab
        } else {
            OpenIn::NewTab
        };
        out.push(Command::OpenBar(target));
    }
}

fn tabs(ui: &mut Ui, workspace: &Workspace, engine: &Engine, out: &mut Vec<Command>) {
    let list = workspace.tabs();
    ui.spacing_mut().item_spacing.y = 2.0;
    // Only the rows on screen are laid out, however many tabs there are.
    ScrollArea::vertical()
        .auto_shrink([false, false])
        .show_rows(ui, ROW, list.len(), |ui, rows| {
            for tab in &list[rows] {
                ui.push_id(tab.id, |ui| tab_row(ui, workspace, tab, engine, out));
            }
        });
}

fn tab_row(ui: &mut Ui, workspace: &Workspace, tab: &Tab, engine: &Engine, out: &mut Vec<Command>) {
    let (rect, row) = ui.allocate_exact_size(vec2(ui.available_width(), ROW), Sense::click());
    let close_rect = Rect::from_center_size(
        pos2(rect.right() - ROW / 2.0, rect.center().y),
        Vec2::splat(20.0),
    );
    let close = ui.interact(close_rect, row.id.with("close"), Sense::click());
    let hovered = row.hovered() || close.hovered();
    let focused = workspace.focused() == Some(tab.id);
    let visible = workspace.is_visible(tab.id);

    let visuals = ui.visuals();
    if visible {
        ui.painter()
            .rect_filled(rect, 8.0, visuals.extreme_bg_color);
    } else if hovered {
        ui.painter()
            .rect_filled(rect, 8.0, visuals.widgets.hovered.bg_fill);
    }
    if focused {
        let mark =
            Rect::from_center_size(pos2(rect.left() + 3.5, rect.center().y), vec2(3.0, 14.0));
        ui.painter().rect_filled(mark, 1.5, accent(ui, workspace));
    }

    let color = if engine.is_loading(tab.id) || !visible {
        visuals.weak_text_color()
    } else {
        visuals.text_color()
    };
    let mut label = rect.shrink2(vec2(12.0, 0.0));
    if hovered {
        label.max.x = close_rect.left() - 4.0;
        let color = if close.hovered() {
            visuals.text_color()
        } else {
            visuals.weak_text_color()
        };
        if close.hovered() {
            ui.painter()
                .rect_filled(close_rect, 5.0, visuals.widgets.active.bg_fill);
        }
        Icon::Close.paint(ui.painter(), close_rect.shrink(5.0), color);
    }
    text_in(ui, label, tab.label(), color);

    row.widget_info(|| WidgetInfo::selected(Role::ListItem, true, focused, tab.label()));
    close.widget_info(|| WidgetInfo::labeled(Role::Button, true, "Close tab"));

    if close.clicked() || row.middle_clicked() {
        out.push(Command::CloseTab(tab.id));
    } else if row.clicked() {
        out.push(Command::SelectTab(tab.id));
    }
    row.context_menu(|ui| {
        let splittable = workspace.tabs().len() > 1;
        if ui
            .add_enabled(splittable, egui::Button::new("Open in split view"))
            .clicked()
        {
            out.push(Command::OpenSplit(tab.id));
        }
        if workspace.split().is_some() && ui.button("Close split view").clicked() {
            out.push(Command::CloseSplit);
        }
        if ui.button("Close tab").clicked() {
            out.push(Command::CloseTab(tab.id));
        }
    });
}

fn workspace_dot(ui: &mut Ui, workspace: &Workspace, active: bool, out: &mut Vec<Command>) {
    let (rect, dot) = ui.allocate_exact_size(vec2(20.0, 28.0), Sense::click());
    let color = accent(ui, workspace);
    let radius = if active { 5.0 } else { 3.5 };
    let color = if active || dot.hovered() {
        color
    } else {
        color.gamma_multiply(0.6)
    };
    ui.painter().circle_filled(rect.center(), radius, color);
    dot.widget_info(|| WidgetInfo::selected(Role::Button, true, active, &workspace.name));

    let dot = dot.on_hover_text(&workspace.name);
    if active {
        return;
    }
    if dot.clicked() {
        out.push(Command::SwitchWorkspace(workspace.id));
    }
    dot.context_menu(|ui| {
        ui.menu_button("Delete workspace", |ui| {
            ui.label("Its tabs, cookies and logins are deleted for good.");
            if ui.button(format!("Delete {}", workspace.name)).clicked() {
                out.push(Command::DeleteWorkspace(workspace.id));
            }
        });
    });
}

/// One line of text, vertically centred, cut with an ellipsis.
fn text_in(ui: &Ui, rect: Rect, text: &str, color: Color32) {
    let galley = WidgetText::from(RichText::new(text).color(color)).into_galley(
        ui,
        Some(TextWrapMode::Truncate),
        rect.width(),
        FontId::proportional(13.5),
    );
    let at = pos2(rect.left(), rect.center().y - galley.size().y / 2.0);
    ui.painter().galley(at, galley, color);
}
