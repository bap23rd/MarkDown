//! The small boxes over the page: typing a language, an address or a value,
//! the right-click menu, and where a link goes.

use markdown_core::tags;

use super::{CONTEXT, Focus, OpenMenu, Outcome, Shell, TEXT, Target};
use crate::field::Field;
use crate::layout::Rect;
use crate::paint::Painter;

/// A value the menus do not list.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Custom {
    Colour,
    Highlight,
    Letters,
    Lines,
}

impl Custom {
    fn tag(self) -> &'static str {
        match self {
            Custom::Colour => "c",
            Custom::Highlight => "mark",
            Custom::Letters => "ls",
            Custom::Lines => "lh",
        }
    }

    fn title(self) -> &'static str {
        match self {
            Custom::Colour => "Text colour",
            Custom::Highlight => "Highlight colour",
            Custom::Letters => "Letter spacing",
            Custom::Lines => "Line spacing",
        }
    }

    fn hint(self) -> &'static str {
        match self {
            Custom::Colour | Custom::Highlight => "#c0392b or a name",
            Custom::Letters => "Pixels, -5 to 50",
            Custom::Lines => "Lines, 0.8 to 5",
        }
    }

    /// The value as the tag writes it, if it will do.
    fn read(self, typed: &str) -> Option<String> {
        let typed = typed.trim().to_lowercase();
        match self {
            Custom::Colour | Custom::Highlight => {
                let hex = format!("#{typed}");
                if tags::color(&typed).is_some() {
                    Some(typed)
                } else {
                    tags::color(&hex).map(|_| hex)
                }
            }
            Custom::Letters | Custom::Lines => {
                let range =
                    if self == Custom::Letters { -5.0..=50.0 } else { 0.8..=5.0 };
                let typed = typed.replace(',', ".");
                let value: f32 = typed.parse().ok()?;
                range.contains(&value).then_some(typed)
            }
        }
    }
}

#[derive(Clone, Debug)]
pub(super) enum Asks {
    /// The language of the block of code in this row.
    Language(usize),
    /// The address of a link.
    Address,
    Value(Custom),
}

pub(super) struct Popup {
    asks: Asks,
    pub field: Field,
    /// Top left corner it would like, in the window.
    at: (f32, f32),
    wrong: bool,
}

impl Shell {
    pub(super) fn ask(&mut self, asks: Asks, value: &str, at: Option<(f32, f32)>) {
        let at = at.unwrap_or_else(|| self.below_cursor());
        let mut field = Field::default();
        field.set(value);
        self.popup = Some(Popup { asks, field, at, wrong: false });
        self.focus = Focus::Popup;
        self.menu = None;
    }

    fn below_cursor(&mut self) -> (f32, f32) {
        let page = self.page();
        let editor = self.editor();
        let place = editor.cursor_rect();
        let y = place.y + place.h - editor.scroll;
        (page.x + place.x, page.y + y.clamp(0.0, page.h))
    }

    pub(super) fn edit_link(&mut self) {
        if let Some(address) = self.editor().link_address() {
            let value = self.editor().text()[address].to_owned();
            self.ask(Asks::Address, &value, None);
        }
    }

    /// Close the box, keeping what was typed or not.
    pub(super) fn close_popup(&mut self, keep: bool) {
        let Some(popup) = self.popup.take() else { return };
        self.focus = Focus::Page;
        let typed = popup.field.text().to_owned();
        let editor = self.editor();
        match popup.asks {
            Asks::Language(row) if keep => editor.set_language(row, &typed),
            Asks::Address => editor.set_link_address(keep.then_some(typed.trim())),
            Asks::Value(custom) if keep => match custom.read(&typed) {
                Some(value) => editor.style(custom.tag(), &value),
                // Stay open to be put right.
                None if !typed.trim().is_empty() => {
                    self.popup = Some(Popup { wrong: true, ..popup });
                    self.focus = Focus::Popup;
                }
                None => {}
            },
            _ => {}
        }
    }

    pub(super) fn draw_popup(&mut self, painter: &mut Painter) {
        let Some(popup) = &self.popup else { return };
        let (at, field, wrong) = (popup.at, popup.field.clone(), popup.wrong);
        let (title, hint) = match &popup.asks {
            Asks::Language(_) => ("Language", "plain text"),
            Asks::Address => ("Link address", "https://"),
            Asks::Value(custom) => (custom.title(), custom.hint()),
        };
        // A language is typed where it is shown.
        if let Asks::Language(_) = popup.asks {
            let (w, h) = (self.px(150.0), self.px(22.0));
            let area = Rect { x: at.0.round(), y: at.1.round(), w, h };
            return self.draw_field(painter, &field, area, hint, Target::PopupField);
        }
        let wide = if matches!(popup.asks, Asks::Address) { 360.0 } else { 230.0 };
        let (w, h) = (self.px(wide), self.px(62.0));
        let x = at.0.min(self.width - w - self.px(8.0)).max(self.px(8.0)).round();
        let y = (at.1 + self.px(4.0)).min(self.height - h - self.px(8.0)).round();
        let area = Rect { x, y, w, h };
        self.framed(painter, area);
        self.hot.push((area, Target::Nothing));
        let line = Rect { x: x + self.px(10.0), y: y + self.px(4.0), w, h: self.px(20.0) };
        let title = if wrong { format!("{title}: {hint}") } else { title.to_owned() };
        self.label(painter, &title, line.x, line, !wrong);
        let inside = Rect {
            x: x + self.px(8.0),
            y: y + self.px(27.0),
            w: w - self.px(16.0),
            h: self.px(28.0),
        };
        self.draw_field(painter, &field, inside, hint, Target::PopupField);
    }

    /// A raised box, as menus and tips are.
    pub(super) fn framed(&mut self, painter: &mut Painter, area: Rect) {
        let theme = self.ui.theme;
        let thick = self.px(1.0);
        painter.shadow(area, self.px(8.0));
        let outer = Rect {
            x: area.x - thick,
            y: area.y - thick,
            w: area.w + 2.0 * thick,
            h: area.h + 2.0 * thick,
        };
        painter.rounded(outer, self.px(7.0), theme.border);
        painter.rounded(area, self.px(6.0), theme.background);
    }

    // ---- Right click -------------------------------------------------------

    pub fn right_down(&mut self) -> Outcome {
        let (x, y) = self.mouse;
        self.close_popup(false);
        self.menu = None;
        if self.connecting() || self.target(x, y).is_some() {
            return Outcome::Done;
        }
        self.reach(x, y);
        let page = self.page();
        if !page.contains(x, y) {
            return Outcome::Done;
        }
        self.focus = Focus::Page;
        let editor = self.editor();
        let at = (x - page.x, y - page.y + editor.scroll);
        // A click inside the selection keeps it.
        if !editor.select_picture_at(at.0, at.1) && !editor.selection_at(at.0, at.1) {
            editor.place(x - page.x, y - page.y);
        }
        self.context = (x, y);
        self.menu = Some(OpenMenu { which: CONTEXT, item: None });
        Outcome::Done
    }

    // ---- Links -------------------------------------------------------------

    /// The link under the mouse.
    pub(super) fn link_under_mouse(&mut self) -> Option<String> {
        let (x, y) = self.mouse;
        let page = self.page();
        if self.menu.is_some() || self.target(x, y).is_some() || !page.contains(x, y) {
            return None;
        }
        let editor = self.editor();
        let y = y - page.y + editor.scroll;
        editor.link_at(x - page.x, y)
    }

    /// Is the mouse over something on the page that a click would work?
    pub fn over_control(&mut self) -> bool {
        if self.link_tip.is_some() {
            return true;
        }
        let (x, y) = self.mouse;
        let page = self.page();
        if self.menu.is_some() || self.target(x, y).is_some() || !page.contains(x, y) {
            return false;
        }
        let editor = self.editor();
        let (x, y) = (x - page.x, y - page.y + editor.scroll);
        editor.triangle_at(x, y).is_some()
            || editor.task_at(x, y).is_some()
            || editor.language_at(x, y).is_some()
            || editor.pan_grab(x, y).is_some()
    }

    pub(super) fn draw_link_tip(&mut self, painter: &mut Painter) {
        let Some(link) = self.link_tip.clone() else { return };
        if self.menu.is_some() || self.popup.is_some() {
            return;
        }
        let theme = self.ui.theme;
        let pad = self.px(8.0);
        let most = self.width - self.px(16.0) - 2.0 * pad;
        let shown = self.fit(&link, most);
        let text = self.ui.label(&shown, TEXT, theme.text);
        let (w, h) = ((text.width() + 2.0 * pad).ceil(), self.px(26.0));
        let (x, y) = self.mouse;
        let x = x.min(self.width - w - self.px(8.0)).max(self.px(8.0)).round();
        let below = y + self.px(20.0);
        let y = if below + h > self.height { y - h - self.px(8.0) } else { below };
        let tip = Rect { x, y: y.round(), w, h };
        self.framed(painter, tip);
        painter.text(&text, x + pad, (tip.y + (h - text.height()) / 2.0).round(), theme.text);
    }

    pub(super) fn custom(&mut self, custom: Custom) {
        self.ask(Asks::Value(custom), "", None);
    }
}
