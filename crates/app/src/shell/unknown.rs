//! The box that asks about files in a package that this app does not know.

use super::{Shell, Target};
use crate::layout::Rect;
use crate::paint::Painter;

const ROW: f32 = 24.0;

impl Shell {
    /// Is the document in front waiting for an answer about its files?
    pub fn asks_about_files(&self) -> bool {
        let tab = &self.tabs[self.active];
        !tab.keeps_unknown && !tab.file.unknown.is_empty()
    }

    pub(super) fn remove_unknown(&mut self) {
        let tab = self.tab();
        tab.file.discard_unknown();
        tab.trimmed = true;
    }

    pub(super) fn draw_unknown(&mut self, painter: &mut Painter) {
        if !self.asks_about_files() {
            self.files_scroll = 0.0;
            return;
        }
        let names: Vec<String> =
            self.tabs[self.active].file.unknown.iter().map(|n| harmless(n)).collect();
        let document = self.tabs[self.active].file.name();
        let theme = self.ui.theme;
        let window = Rect { x: 0.0, y: 0.0, w: self.width, h: self.height };
        self.hot.push((window, Target::Nothing));
        painter.dim(window);

        let (pad, row) = (self.px(20.0), self.px(ROW));
        let w = self.px(520.0).min(self.width - self.px(16.0));
        let inside = w - 2.0 * pad;
        let words = format!(
            "Something other than MarkDown may have added {}. Nothing has been run. Remove {} \
             unless you know what {} for.",
            if names.len() == 1 { "it" } else { "them" },
            if names.len() == 1 { "it" } else { "them" },
            if names.len() == 1 { "it is" } else { "they are" },
        );
        let words = self.ui.paragraph(&words, 12.5, theme.text, inside);
        // All but the list, which takes what room is left.
        let rest = self.px(8.0 + 32.0 + 24.0 + 10.0 + 12.0 + 16.0 + 30.0 + 18.0) + words.height();
        let total = names.len() as f32 * row + self.px(12.0);
        let most = (self.height - rest - self.px(16.0)).min(self.px(12.0) + 8.5 * row);
        let list = total.min(most.max(row));
        let h = (rest + list).round();
        let x = ((self.width - w) / 2.0).round();
        let y = ((self.height - h) / 2.0).max(self.px(4.0)).round();
        self.framed(painter, Rect { x, y, w, h });

        let line = |y: f32, h: f32| Rect { x: x + pad, y, w: inside, h };
        let mut top = y + self.px(8.0);
        let title = match names.len() {
            1 => "This document holds a file MarkDown does not recognise".to_owned(),
            n => format!("This document holds {n} files MarkDown does not recognise"),
        };
        let heading = self.ui.label(&title, 14.0, theme.text);
        painter.text(&heading, x + pad, (top + self.px(6.0)).round(), theme.text);
        top += self.px(32.0);
        let document = self.fit(&document, inside);
        self.label(painter, &document, x + pad, line(top, self.px(20.0)), true);
        top += self.px(34.0);

        let area = line(top.round(), list);
        painter.rounded(area, self.px(5.0), theme.panel);
        self.files_scroll = self.files_scroll.clamp(0.0, total - list).round();
        let scroll = self.files_scroll;
        painter.clip(area, |painter| {
            for (i, name) in names.iter().enumerate() {
                let y = area.y + self.px(6.0) + i as f32 * row - scroll;
                if y + row < area.y || y > area.y + area.h {
                    continue;
                }
                let place = Rect { x: area.x + self.px(12.0), y, w: area.w - self.px(30.0), h: row };
                // The end of a name says what kind of file it is.
                let name = self.fit_end(name, place.w);
                self.label(painter, &name, place.x, place, false);
            }
            if total > list {
                let size = (list * list / total).max(self.px(20.0));
                let y = area.y + scroll / (total - list) * (list - size);
                let thumb = Rect { x: area.x + area.w - self.px(9.0), y, w: self.px(5.0), h: size };
                painter.rounded(thumb, thumb.w / 2.0, theme.border);
            }
        });
        top += list + self.px(12.0);
        painter.text(&words, x + pad, top.round(), theme.text);
        top += words.height() + self.px(16.0);

        let mut right = x + w - pad;
        for (name, wide, target) in [
            ("Remove Files", 104.0, Target::RemoveFiles),
            ("Keep Files", 88.0, Target::KeepFiles),
            ("Close Document", 116.0, Target::CloseFiles),
        ] {
            let wide = self.px(wide);
            let place = Rect { x: right - wide, y: top.round(), w: wide, h: self.px(30.0) };
            self.push_button(painter, name, place, target);
            right = place.x - self.px(8.0);
        }
    }

    /// Shorten a name to fit, keeping its end.
    fn fit_end(&mut self, name: &str, width: f32) -> String {
        let backwards: String = name.chars().rev().collect();
        let shown = self.fit(&backwards, width);
        shown.chars().rev().collect()
    }
}

/// A name without the characters that would reorder or hide the rest.
fn harmless(name: &str) -> String {
    let odd = |c: char| {
        c.is_control() || matches!(c, '\u{200B}'..='\u{200F}' | '\u{202A}'..='\u{202E}' | '\u{2060}'..='\u{206F}')
    };
    name.chars().map(|c| if odd(c) { '\u{FFFD}' } else { c }).collect()
}
