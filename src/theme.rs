//! Kanso's look: stone greys with a green cast, one accent per workspace.
//!
//! Both styles are installed once in egui. Following the system is then only
//! a matter of telling egui which one to use.

use std::sync::Arc;

use egui::{
    Color32, Context, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Margin, Shadow,
    Stroke, Style, TextStyle, Theme, Vec2, Visuals,
};

use crate::state::Accent;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Palette {
    /// Window and sidebar.
    pub base: Color32,
    /// Fields, menus, the command bar, an empty page.
    pub surface: Color32,
    pub hover: Color32,
    pub line: Color32,
    pub text: Color32,
    pub muted: Color32,
}

const LIGHT: Palette = Palette {
    base: Color32::from_rgb(0xE9, 0xEC, 0xE7),
    surface: Color32::from_rgb(0xFA, 0xFB, 0xF9),
    hover: Color32::from_rgb(0xDD, 0xE1, 0xDA),
    line: Color32::from_rgb(0xD0, 0xD6, 0xCD),
    text: Color32::from_rgb(0x22, 0x27, 0x23),
    muted: Color32::from_rgb(0x53, 0x5C, 0x55),
};

const DARK: Palette = Palette {
    base: Color32::from_rgb(0x16, 0x19, 0x17),
    surface: Color32::from_rgb(0x20, 0x24, 0x21),
    hover: Color32::from_rgb(0x28, 0x2D, 0x29),
    line: Color32::from_rgb(0x33, 0x39, 0x35),
    text: Color32::from_rgb(0xDD, 0xE3, 0xDC),
    muted: Color32::from_rgb(0x8F, 0x99, 0x91),
};

pub fn palette(theme: Theme) -> &'static Palette {
    match theme {
        Theme::Light => &LIGHT,
        Theme::Dark => &DARK,
    }
}

pub fn accent(accent: Accent, theme: Theme) -> Color32 {
    let (light, dark) = match accent {
        Accent::Moss => (0x4B7350, 0x8DB68F),
        Accent::Indigo => (0x3F608C, 0x8AABD6),
        Accent::Persimmon => (0xA6502F, 0xE39A79),
        Accent::Plum => (0x83496F, 0xCC93B8),
        Accent::Ochre => (0x80651C, 0xD2B266),
    };
    let [_, r, g, b] = u32::to_be_bytes(match theme {
        Theme::Light => light,
        Theme::Dark => dark,
    });
    Color32::from_rgb(r, g, b)
}

/// Prepares both looks. Call once at startup.
pub fn install(ctx: &Context, workspace: Accent) {
    ctx.set_fonts(fonts());
    for theme in [Theme::Light, Theme::Dark] {
        ctx.set_style_of(theme, style(theme, accent(workspace, theme)));
    }
    ctx.options_mut(|o| o.zoom_with_keyboard = false);
}

/// The system theme, for egui. winit does not know it on every desktop.
pub fn from_system(theme: Option<winit::window::Theme>) -> Theme {
    match theme {
        Some(winit::window::Theme::Dark) => Theme::Dark,
        Some(winit::window::Theme::Light) | None => Theme::Light,
    }
}

/// The same theme, for the `prefers-color-scheme` of web pages.
pub fn for_pages(theme: Theme) -> servo::Theme {
    match theme {
        Theme::Dark => servo::Theme::Dark,
        Theme::Light => servo::Theme::Light,
    }
}

fn style(theme: Theme, accent: Color32) -> Style {
    let p = palette(theme);
    let mut visuals = match theme {
        Theme::Light => Visuals::light(),
        Theme::Dark => Visuals::dark(),
    };
    let radius = CornerRadius::same(7);

    visuals.panel_fill = p.base;
    visuals.window_fill = p.surface;
    visuals.window_stroke = Stroke::new(1.0, p.line);
    visuals.window_corner_radius = CornerRadius::same(12);
    visuals.menu_corner_radius = CornerRadius::same(9);
    visuals.extreme_bg_color = p.surface;
    visuals.faint_bg_color = p.hover;
    visuals.weak_text_color = Some(p.muted);
    visuals.hyperlink_color = accent;
    visuals.selection.bg_fill = accent.gamma_multiply(0.35);
    visuals.selection.stroke = Stroke::new(1.0, p.text);
    let shade = if theme == Theme::Dark { 110 } else { 40 };
    visuals.window_shadow = Shadow {
        offset: [0, 10],
        blur: 32,
        spread: 0,
        color: Color32::from_black_alpha(shade),
    };
    visuals.popup_shadow = Shadow {
        offset: [0, 4],
        blur: 14,
        spread: 0,
        color: Color32::from_black_alpha(shade),
    };

    let widgets = &mut visuals.widgets;
    for (widget, fill, text) in [
        (&mut widgets.noninteractive, p.base, p.text),
        (&mut widgets.inactive, Color32::TRANSPARENT, p.text),
        (&mut widgets.hovered, p.hover, p.text),
        (&mut widgets.active, p.line, p.text),
        (&mut widgets.open, p.hover, p.text),
    ] {
        widget.bg_fill = fill;
        widget.weak_bg_fill = fill;
        widget.bg_stroke = Stroke::NONE;
        widget.fg_stroke = Stroke::new(1.0, text);
        widget.corner_radius = radius;
        widget.expansion = 0.0;
    }
    widgets.noninteractive.bg_stroke = Stroke::new(1.0, p.line);

    let mut style = Style {
        visuals,
        ..Style::default()
    };
    style.text_styles = [
        (TextStyle::Small, 11.5),
        (TextStyle::Body, 13.5),
        (TextStyle::Button, 13.5),
        (TextStyle::Heading, 17.0),
    ]
    .into_iter()
    .map(|(kind, size)| (kind, FontId::proportional(size)))
    .chain([(TextStyle::Monospace, FontId::monospace(13.0))])
    .collect();
    style.spacing.item_spacing = Vec2::new(6.0, 4.0);
    style.spacing.button_padding = Vec2::new(10.0, 6.0);
    style.spacing.menu_margin = Margin::same(6);
    style.animation_time = 0.12;
    style
}

/// The system's own interface font where there is one, with egui's fonts for
/// anything it lacks.
fn fonts() -> FontDefinitions {
    let mut fonts = FontDefinitions::default();
    let path = if cfg!(windows) {
        std::env::var_os("WINDIR").map(|w| std::path::Path::new(&w).join("Fonts/segoeui.ttf"))
    } else if cfg!(target_os = "macos") {
        Some("/System/Library/Fonts/SFNS.ttf".into())
    } else {
        None
    };
    if let Some(bytes) = path.and_then(|p| std::fs::read(p).ok()) {
        let name = "system".to_owned();
        fonts
            .font_data
            .insert(name.clone(), Arc::new(FontData::from_owned(bytes)));
        fonts
            .families
            .entry(FontFamily::Proportional)
            .or_default()
            .insert(0, name);
    }
    fonts
}

#[cfg(test)]
mod tests {
    use super::*;

    fn contrast(a: Color32, b: Color32) -> f32 {
        let light = |c: Color32| {
            let [r, g, b, _] = egui::Rgba::from(c).to_array();
            0.2126 * r + 0.7152 * g + 0.0722 * b + 0.05
        };
        let (a, b) = (light(a), light(b));
        a.max(b) / a.min(b)
    }

    #[test]
    fn text_is_readable_in_both_themes() {
        for theme in [Theme::Light, Theme::Dark] {
            let p = palette(theme);
            for back in [p.base, p.surface, p.hover] {
                assert!(contrast(p.text, back) >= 7.0, "{theme:?} text");
                assert!(contrast(p.muted, back) >= 4.5, "{theme:?} muted text");
                for a in Accent::ALL {
                    assert!(contrast(accent(a, theme), back) >= 3.0, "{theme:?} {a:?}");
                }
            }
        }
    }
}
