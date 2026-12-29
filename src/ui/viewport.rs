//! The pages: one, or two side by side.

use std::sync::Arc;

use egui::emath::GuiRounding;
use egui::{
    Align2, CursorIcon, FontId, PaintCallback, Rect, Sense, Stroke, StrokeKind, Ui, Vec2, pos2,
};
use egui_glow::CallbackFn;
use euclid::default::{Point2D, Rect as PixelRect, Size2D};
use winit::dpi::PhysicalSize;

use crate::engine::{Engine, input};
use crate::state::{BrowserState, Pane, Split, Tab};
use crate::theme;

use super::{Command, PageArea};

const GAP: f32 = 8.0;
const RADIUS: f32 = 8.0;

pub fn show(
    ui: &mut Ui,
    state: &BrowserState,
    engine: &mut Engine,
    pages: &mut Vec<PageArea>,
    out: &mut Vec<Command>,
) {
    pages.clear();
    let compact = state.prefs.compact;
    let mut area = ui.available_rect_before_wrap();
    if !compact {
        let beside_sidebar = area.left() > ui.max_rect().left() + 1.0;
        area = area.shrink(GAP);
        if beside_sidebar {
            area.min.x -= GAP;
        }
    }
    let area = area.round_to_pixels(ui.pixels_per_point());
    if !area.is_positive() {
        return;
    }

    let workspace = state.active();
    let Some(left) = workspace.left().and_then(|id| workspace.tab(id)) else {
        empty(ui, area);
        return;
    };
    let right = workspace
        .split()
        .and_then(|s| Some((s, workspace.tab(s.right)?)));

    match right {
        None => page(ui, engine, left, Pane::Left, area, compact, pages, out),
        Some((split, right)) => {
            let (first, second) = divide(area, split.ratio, ui.pixels_per_point());
            divider(ui, area, first, second, split, out);
            page(ui, engine, left, Pane::Left, first, false, pages, out);
            page(ui, engine, right, Pane::Right, second, false, pages, out);
            let focused = if split.focus == Pane::Left {
                first
            } else {
                second
            };
            let accent = theme::accent(workspace.accent, ui.theme());
            ui.painter().rect_stroke(
                focused,
                RADIUS,
                Stroke::new(1.5, accent),
                StrokeKind::Outside,
            );
        }
    }
    engine.set_on_screen(|tab| workspace.is_visible(tab));
}

fn divide(area: Rect, ratio: f32, scale: f32) -> (Rect, Rect) {
    let middle = area.left() + area.width() * ratio;
    let first = Rect::from_min_max(area.min, pos2(middle - GAP / 2.0, area.bottom()));
    let second = Rect::from_min_max(pos2(middle + GAP / 2.0, area.top()), area.max);
    (first.round_to_pixels(scale), second.round_to_pixels(scale))
}

fn divider(ui: &Ui, area: Rect, first: Rect, second: Rect, split: Split, out: &mut Vec<Command>) {
    let handle = Rect::from_min_max(first.right_top(), second.left_bottom());
    let response = ui
        .interact(
            handle,
            ui.scope_id().with("split_divider"),
            Sense::click_and_drag(),
        )
        .on_hover_cursor(CursorIcon::ResizeHorizontal);
    if response.hovered() || response.dragged() {
        let mark = Rect::from_center_size(handle.center(), Vec2::new(3.0, 36.0));
        ui.painter()
            .rect_filled(mark, 1.5, ui.visuals().weak_text_color());
    }
    if response.double_clicked() {
        out.push(Command::SetSplitRatio(0.5));
    } else if response.dragged()
        && let Some(at) = response.interact_pointer_pos()
    {
        let ratio = (at.x - area.left()) / area.width();
        if ratio != split.ratio {
            out.push(Command::SetSplitRatio(ratio));
        }
    }
}

#[expect(clippy::too_many_arguments, reason = "one caller, all of them needed")]
fn page(
    ui: &mut Ui,
    engine: &mut Engine,
    tab: &Tab,
    pane: Pane,
    rect: Rect,
    square: bool,
    pages: &mut Vec<PageArea>,
    out: &mut Vec<Command>,
) {
    ui.painter()
        .rect_filled(rect, 0.0, ui.visuals().extreme_bg_color);

    let scale = ui.pixels_per_point();
    let size = PhysicalSize::new(
        (rect.width() * scale).round() as u32,
        (rect.height() * scale).round() as u32,
    );
    let blit = engine.paint(tab, size);
    if engine.is_crashed(tab.id) {
        crashed(ui, rect, out);
        return;
    }
    // Also while it loads: a click must focus the pane.
    pages.push(PageArea {
        tab: tab.id,
        pane,
        rect,
    });
    if let Some(blit) = blit {
        ui.painter().add(PaintCallback {
            rect,
            callback: Arc::new(CallbackFn::new(move |info, painter| {
                let target = info.viewport_in_pixels();
                blit(
                    painter.gl(),
                    PixelRect::new(
                        Point2D::new(target.left_px, target.from_bottom_px),
                        Size2D::new(target.width_px, target.height_px),
                    ),
                );
            })),
        });
    }

    if !square {
        // Pages are square. A thick frame in the window's colour rounds them.
        let frame = Stroke::new(RADIUS, ui.visuals().panel_fill);
        ui.painter().with_clip_rect(rect).rect_stroke(
            rect.expand(RADIUS),
            2.0 * RADIUS,
            frame,
            StrokeKind::Inside,
        );
    }

    let on_top = |at| {
        ui.ctx()
            .layer_id_at(at)
            .is_none_or(|layer| layer == ui.layer_id())
    };
    if let Some(at) = ui.ctx().pointer_hover_pos()
        && rect.contains(at)
        && on_top(at)
    {
        ui.ctx()
            .set_cursor_icon(input::cursor(engine.cursor(tab.id)));
    }
}

fn empty(ui: &Ui, area: Rect) {
    ui.painter()
        .rect_filled(area, RADIUS, ui.visuals().extreme_bg_color);
    ui.painter().text(
        area.center(),
        Align2::CENTER_CENTER,
        "Press Ctrl+L to search or enter an address",
        FontId::proportional(15.0),
        ui.visuals().weak_text_color(),
    );
}

fn crashed(ui: &mut Ui, rect: Rect, out: &mut Vec<Command>) {
    ui.painter().text(
        rect.center() - Vec2::new(0.0, 24.0),
        Align2::CENTER_CENTER,
        "This page crashed",
        FontId::proportional(17.0),
        ui.visuals().text_color(),
    );
    let button =
        Rect::from_center_size(rect.center() + Vec2::new(0.0, 14.0), Vec2::new(120.0, 32.0));
    if ui.put(button, egui::Button::new("Load it again")).clicked() {
        out.push(Command::Reload);
    }
}
