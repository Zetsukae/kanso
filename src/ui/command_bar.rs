//! The floating address and search bar (Ctrl+L, Ctrl+T).

use egui::text::{CCursor, CCursorRange};
use egui::{Align2, Context, Frame, Id, Key, Margin, Order, RichText, TextEdit, Vec2, Window};

use crate::net::{self, Destination};

use super::{Command, OpenIn};

#[derive(Default)]
pub struct CommandBar {
    open: Option<OpenIn>,
    text: String,
    /// The field still has to take the focus and select its text.
    fresh: bool,
}

impl CommandBar {
    pub fn is_open(&self) -> bool {
        self.open.is_some()
    }

    pub fn open(&mut self, target: OpenIn, text: String) {
        self.open = Some(target);
        self.text = text;
        self.fresh = true;
    }

    pub fn close(&mut self) {
        self.open = None;
        self.text.clear();
    }

    pub fn show(&mut self, ctx: &Context, search_url: &str, out: &mut Vec<Command>) {
        let Some(target) = self.open else {
            return;
        };
        let screen = ctx.content_rect();
        let width = (screen.width() - 48.0).clamp(200.0, 600.0);
        let field = Id::unique("command_bar_field");

        let shown = Window::new("Address and search")
            .id(Id::unique("command_bar"))
            .title_bar(false)
            .resizable(false)
            .order(Order::Foreground)
            .anchor(Align2::CENTER_TOP, Vec2::new(0.0, screen.height() * 0.22))
            .fixed_size(Vec2::new(width, 0.0))
            .frame(Frame::window(&ctx.global_style()).inner_margin(Margin::symmetric(18, 14)))
            .show(ctx, |ui| {
                let hint = RichText::new("Search or enter an address").weak();
                let mut output = TextEdit::singleline(&mut self.text)
                    .id(field)
                    .frame(Frame::NONE)
                    .font(egui::FontId::proportional(18.0))
                    .hint_text(hint)
                    .desired_width(f32::INFINITY)
                    .show(ui);
                if std::mem::take(&mut self.fresh) {
                    output.response.request_focus();
                    let all =
                        CCursorRange::two(CCursor::new(0), CCursor::new(self.text.chars().count()));
                    output.state.cursor.set_char_range(Some(all));
                    output.state.store(ui.ctx(), field);
                }

                let destination = net::parse(&self.text, search_url);
                let preview = match &destination {
                    Some(Destination::Page(url)) => format!("Open {url}"),
                    Some(Destination::Search { terms, .. }) => format!("Search for {terms}"),
                    None if target == OpenIn::NewTab => "Opens in a new tab".to_owned(),
                    None => "Opens in this tab".to_owned(),
                };
                ui.add_space(4.0);
                ui.add(egui::Label::new(RichText::new(preview).small().weak()).truncate());
                destination
            });

        let Some(shown) = shown else {
            return;
        };
        let (enter, escape) =
            ctx.input(|i| (i.key_pressed(Key::Enter), i.key_pressed(Key::Escape)));
        if escape || shown.response.clicked_elsewhere() {
            self.close();
        } else if enter && let Some(destination) = shown.inner.flatten() {
            out.push(Command::Go(destination, target));
            self.close();
        }
    }
}
