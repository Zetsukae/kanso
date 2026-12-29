//! Line icons, drawn rather than shipped as a font.

use egui::{
    Color32, Painter, Pos2, Rect, Response, Sense, Shape, Stroke, StrokeKind, Ui, Vec2, pos2,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Icon {
    Back,
    Forward,
    Reload,
    Plus,
    Close,
    Compact,
    Split,
    Shield,
    /// The same, filled: something is being blocked.
    ShieldOn,
    ShieldOff,
}

impl Icon {
    /// `rect` is the box of the drawing itself, usually 14 points wide.
    pub fn paint(self, painter: &Painter, rect: Rect, color: Color32) {
        let stroke = Stroke::new(1.4, color);
        let at = |x: f32, y: f32| rect.lerp_inside(Vec2::new(x, y));
        let line = |points: Vec<Pos2>| {
            painter.add(Shape::line(points, stroke));
        };
        match self {
            Self::Back => line(vec![at(0.65, 0.1), at(0.25, 0.5), at(0.65, 0.9)]),
            Self::Forward => line(vec![at(0.35, 0.1), at(0.75, 0.5), at(0.35, 0.9)]),
            Self::Plus => {
                line(vec![at(0.5, 0.08), at(0.5, 0.92)]);
                line(vec![at(0.08, 0.5), at(0.92, 0.5)]);
            }
            Self::Close => {
                line(vec![at(0.18, 0.18), at(0.82, 0.82)]);
                line(vec![at(0.82, 0.18), at(0.18, 0.82)]);
            }
            Self::Reload => {
                // Most of a circle, then an arrow head on its open end.
                let (center, radius) = (rect.center(), rect.width() * 0.42);
                let on_circle = |turn: f32| {
                    let angle = turn * std::f32::consts::TAU;
                    pos2(
                        center.x + radius * angle.cos(),
                        center.y + radius * angle.sin(),
                    )
                };
                line((0..=20).map(|i| on_circle(i as f32 / 20.0 * 0.8)).collect());
                let tip = on_circle(0.8);
                let arm = rect.width() * 0.26;
                line(vec![
                    tip + Vec2::new(-arm * 0.2, -arm),
                    tip + Vec2::new(arm * 0.35, arm * 0.1),
                    tip + Vec2::new(-arm * 0.8, arm * 0.6),
                ]);
            }
            Self::Shield | Self::ShieldOn | Self::ShieldOff => {
                let outline = [
                    (0.5, 0.02),
                    (0.9, 0.16),
                    (0.9, 0.48),
                    (0.82, 0.7),
                    (0.68, 0.87),
                    (0.5, 0.98),
                    (0.32, 0.87),
                    (0.18, 0.7),
                    (0.1, 0.48),
                    (0.1, 0.16),
                ];
                let points = outline.iter().map(|&(x, y)| at(x, y)).collect();
                let fill = if self == Self::ShieldOn {
                    color.gamma_multiply(0.4)
                } else {
                    Color32::TRANSPARENT
                };
                painter.add(Shape::convex_polygon(points, fill, stroke));
                if self == Self::ShieldOff {
                    line(vec![at(0.02, 0.96), at(0.98, 0.04)]);
                }
            }
            Self::Compact | Self::Split => {
                painter.rect_stroke(rect.shrink(0.8), 2.5, stroke, StrokeKind::Middle);
                let x = if self == Self::Split { 0.5 } else { 0.33 };
                line(vec![at(x, 0.06), at(x, 0.94)]);
            }
        }
    }
}

/// A square button with an icon. `hint` also names it for screen readers.
pub fn button(ui: &mut Ui, icon: Icon, hint: &str, enabled: bool) -> Response {
    let sense = if enabled {
        Sense::click()
    } else {
        Sense::hover()
    };
    let (rect, response) = ui.allocate_exact_size(Vec2::splat(28.0), sense);
    let color = if !enabled {
        ui.visuals().weak_text_color().gamma_multiply(0.45)
    } else if response.hovered() {
        ui.painter()
            .rect_filled(rect, 7.0, ui.visuals().widgets.hovered.bg_fill);
        ui.visuals().text_color()
    } else {
        ui.visuals().weak_text_color()
    };
    icon.paint(
        ui.painter(),
        Rect::from_center_size(rect.center(), Vec2::splat(13.0)),
        color,
    );
    response
        .widget_info(|| egui::WidgetInfo::labeled(egui::accesskit::Role::Button, enabled, hint));
    response.on_hover_text(hint)
}
