//! The checklist, the other half of the side panel, and the buttons that open
//! either half.

use parley::{Affinity, Cursor, Layout};

use super::{Command, Focus, Shell, TEXT, Target};
use crate::checklist::Item;
use crate::field::Field;
use crate::layout::{Ink, Rect};
use crate::paint::Painter;

const SMALL: f32 = 11.0;

/// What the side panel is showing.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Half {
    #[default]
    Comments,
    Checklist,
}

#[derive(Default)]
pub(super) struct List {
    /// What is being typed, for a new item or the one being changed.
    pub field: Field,
    /// Tab and item being changed.
    editing: Option<(u64, u32)>,
    /// The field as drawn, to place a click in it.
    typed: Option<(Layout<Ink>, f32, f32)>,
    /// What was last removed, and from which tab and place.
    removed: Option<(u64, usize, Item)>,
    pub scroll: f32,
    /// Bring the end into view when next drawn.
    reveal: bool,
}

impl Shell {
    /// Open the panel at one half, or close it if it is there already.
    pub(super) fn toggle_side(&mut self, side: Half) {
        let there = self.panel.open && self.panel.side == side;
        self.show_side(side);
        self.open_panel(!there);
    }

    pub(super) fn show_side(&mut self, side: Half) {
        if self.panel.side != side {
            self.finish_item();
            if matches!(self.focus, Focus::Comment | Focus::Checklist) {
                self.focus = Focus::Page;
            }
            self.panel.side = side;
        }
    }

    pub(super) fn click_item_field(&mut self, x: f32, y: f32) {
        self.focus = Focus::Checklist;
        if let Some((layout, left, top)) = &self.list.typed {
            self.list.field.click_at(layout, x - left, y - top);
        }
    }

    /// Enter: add what was typed, or keep the change to an item.
    pub(super) fn enter_item(&mut self) {
        if self.list.editing.is_some() {
            self.finish_item();
            self.focus = Focus::Page;
            return;
        }
        let text = self.list.field.text().trim().to_owned();
        if text.is_empty() {
            return;
        }
        let by = self.settings.author();
        self.tabs[self.active].checklist.add(&text, &by);
        self.list.field = Field::default();
        self.list.reveal = true;
    }

    /// Keep a change to an item, wherever it is. Emptied, it stays as it was.
    pub(super) fn finish_item(&mut self) {
        let Some((tab, id)) = self.list.editing.take() else { return };
        let text = std::mem::take(&mut self.list.field).text().trim().to_owned();
        let Some(tab) = self.tabs.iter_mut().find(|t| t.id == tab) else { return };
        if let Some(item) = tab.checklist.item(id)
            && !text.is_empty()
            && item.text != text
        {
            item.text = text;
            tab.checklist.unsaved = true;
        }
    }

    pub(super) fn cancel_item(&mut self) {
        self.list.editing = None;
        self.list.field = Field::default();
        self.focus = Focus::Page;
    }

    pub(super) fn tick_item(&mut self, id: u32) {
        let list = &mut self.tabs[self.active].checklist;
        if let Some(item) = list.item(id) {
            item.done = !item.done;
            list.unsaved = true;
        }
    }

    pub(super) fn edit_item(&mut self, id: u32) {
        self.finish_item();
        let tab = &mut self.tabs[self.active];
        let Some(item) = tab.checklist.item(id) else { return };
        self.list.field.set(&item.text);
        self.list.editing = Some((tab.id, id));
        self.focus = Focus::Checklist;
    }

    pub(super) fn remove_item(&mut self, id: u32) {
        self.finish_item();
        let tab = &mut self.tabs[self.active];
        if let Some((at, item)) = tab.checklist.remove(id) {
            self.list.removed = Some((tab.id, at, item));
        }
    }

    pub(super) fn put_item_back(&mut self) {
        let tab = &mut self.tabs[self.active];
        if self.list.removed.as_ref().is_some_and(|(of, ..)| *of == tab.id)
            && let Some((_, at, item)) = self.list.removed.take()
        {
            tab.checklist.put_back(at, item);
        }
    }

    pub(super) fn draw_checklist(&mut self, painter: &mut Painter, list: Rect) {
        // A change is kept once attention moves elsewhere.
        let here = self.list.editing.map(|(tab, _)| tab) == Some(self.tabs[self.active].id);
        if self.list.editing.is_some() && (self.focus != Focus::Checklist || !here) {
            self.finish_item();
        }
        let scroll = self.list.scroll.round();
        let mut y = list.y + self.px(6.0) - scroll;
        painter.clip(list, |painter| y = self.items_drawn(painter, list, y));
        let total = y + scroll - list.y;
        let most = (total - list.h).max(0.0);
        let mut wanted = self.list.scroll;
        if std::mem::take(&mut self.list.reveal) {
            wanted = most;
        }
        wanted = wanted.clamp(0.0, most).round();
        let moved = wanted != self.list.scroll.round();
        self.list.scroll = wanted;
        if moved {
            // Drawn in the wrong place; do it again.
            self.draw_side(painter);
        }
    }

    /// Returns where the last thing ends.
    fn items_drawn(&mut self, painter: &mut Painter, list: Rect, mut y: f32) -> f32 {
        let theme = self.ui.theme;
        let (pad, box_size, line) = (self.px(12.0), self.px(15.0).round(), self.px(18.0));
        let left = list.x + pad + box_size + self.px(8.0);
        let width = list.x + list.w - left - self.px(30.0);
        let tab = &self.tabs[self.active];
        let (tab_id, items) = (tab.id, tab.checklist.items.clone());

        for item in &items {
            if self.list.editing == Some((tab_id, item.id)) {
                y += self.item_field(painter, list, left, y, "") + self.px(6.0);
                y += self.send_item(painter, list, y, "Save") + self.px(8.0);
                continue;
            }
            let color = if item.done { theme.muted } else { theme.text };
            let text = self.ui.paragraph(&item.text, TEXT, color, width);
            let by = self.ui.label(&item.by, SMALL, theme.muted);
            let h = (text.height().max(line) + line + self.px(8.0)).round();
            let row = Rect { x: list.x, y, w: list.w, h };
            let [tick, edit, remove] =
                [Target::TickItem(item.id), Target::EditItem(item.id), Target::RemoveItem(item.id)];
            let over = [Some(tick), Some(edit), Some(remove)].contains(&self.hover);
            if over {
                painter.fill(row, theme.active);
            }
            let top = y + self.px(4.0);
            // The whole row, so that the mouse stays on it on the way to the
            // cross.
            self.hot.push((super::comments::shown(row, list), edit));

            let check = Rect {
                x: (list.x + pad).round(),
                y: (top + (line - box_size) / 2.0).round(),
                w: box_size,
                h: box_size,
            };
            let thick = self.px(1.5);
            painter.rounded(check, self.px(3.0), if item.done { theme.link } else { theme.muted });
            if item.done {
                let (x, y, s) = (check.x, check.y, box_size);
                let mark = [
                    (x + s * 0.22, y + s * 0.52),
                    (x + s * 0.43, y + s * 0.73),
                    (x + s * 0.79, y + s * 0.30),
                ];
                painter.line(&mark, thick, theme.background);
            } else {
                let inner = Rect {
                    x: check.x + thick,
                    y: check.y + thick,
                    w: check.w - 2.0 * thick,
                    h: check.h - 2.0 * thick,
                };
                painter.rounded(inner, self.px(2.0), theme.background);
            }
            // Easier to hit than to see.
            let around = self.px(5.0);
            let reach = Rect {
                x: check.x - around,
                y: check.y - around,
                w: check.w + 2.0 * around,
                h: check.h + 2.0 * around,
            };
            self.hot.push((super::comments::shown(reach, list), tick));

            painter.text(&text, left, top, color);
            painter.text(&by, left, top + text.height().max(line), theme.muted);
            if over {
                let size = self.px(20.0);
                let close = Rect { x: list.x + list.w - size - self.px(6.0), y: top, w: size, h: size };
                if self.hover == Some(remove) {
                    painter.rounded(close, self.px(4.0), theme.border);
                }
                let (cx, cy) = (close.x + size / 2.0, close.y + size / 2.0);
                super::cross(painter, cx, cy, self.px(3.5), self.ui.scale, theme);
                self.hot.push((super::comments::shown(close, list), remove));
            }
            y += h;
        }

        if self.list.editing.is_none() {
            y += self.px(4.0);
            y += self.item_field(painter, list, list.x + pad, y, "Add an item…") + self.px(6.0);
            y += self.send_item(painter, list, y, "Add") + self.px(8.0);
        }
        if self.list.removed.as_ref().is_some_and(|(of, ..)| *of == tab_id) {
            let words = "Put back the removed item";
            let w = self.ui.label(words, SMALL, theme.link).width() + self.px(12.0);
            let place = Rect { x: list.x + pad - self.px(6.0), y, w, h: self.px(22.0) };
            self.text_button(painter, words, place, Target::PutItemBack);
            if let Some((area, _)) = self.hot.last_mut() {
                *area = super::comments::shown(*area, list);
            }
            y += self.px(28.0);
        }
        y
    }

    /// The button under the box. Returns its height.
    fn send_item(&mut self, painter: &mut Painter, list: Rect, y: f32, words: &str) -> f32 {
        let w = self.send_width(words);
        let h = self.px(24.0);
        let area = Rect { x: list.x + list.w - self.px(10.0) - w, y, w, h };
        self.send_button(painter, words, area, Target::SendItem);
        if let Some((area, _)) = self.hot.last_mut() {
            *area = super::comments::shown(*area, list);
        }
        h
    }

    pub(super) fn send_width(&mut self, words: &str) -> f32 {
        let color = self.ui.theme.background;
        // Room for the words, then the Enter arrow.
        (self.ui.label(words, TEXT, color).width() + self.px(20.0 + 17.0)).round()
    }

    /// A solid button, for sending what has been typed, marked with the
    /// Enter arrow. That is drawn, as the interface font has no such letter.
    pub(super) fn send_button(
        &mut self,
        painter: &mut Painter,
        words: &str,
        area: Rect,
        target: Target,
    ) {
        let theme = self.ui.theme;
        painter.rounded(area, self.px(5.0), theme.link);
        if self.hover == Some(target) {
            // A ring, as the fill is already strong.
            let ring = self.px(1.5);
            let inner = Rect {
                x: area.x + ring,
                y: area.y + ring,
                w: area.w - 2.0 * ring,
                h: area.h - 2.0 * ring,
            };
            painter.rounded(inner, self.px(4.0), theme.background);
            let inner = Rect {
                x: inner.x + ring,
                y: inner.y + ring,
                w: inner.w - 2.0 * ring,
                h: inner.h - 2.0 * ring,
            };
            painter.rounded(inner, self.px(3.0), theme.link);
        }
        let label = self.ui.label(words, TEXT, theme.background);
        let x = (area.x + self.px(10.0)).round();
        let y = area.y + (area.h - label.height()) / 2.0;
        painter.text(&label, x, y.round(), theme.background);
        // Down, then left to an arrow head.
        let left = x + label.width() + self.px(7.0);
        let right = left + self.px(10.0);
        let middle = area.y + area.h / 2.0 + self.px(1.5);
        let (head, thick) = (self.px(3.0), self.px(1.3));
        let bend = [(right, middle - self.px(6.0)), (right, middle), (left, middle)];
        painter.line(&bend, thick, theme.background);
        let tip = [(left + head, middle - head), (left, middle), (left + head, middle + head)];
        painter.line(&tip, thick, theme.background);
        self.hot.push((area, target));
    }

    /// The box being typed in. Returns its height.
    fn item_field(&mut self, painter: &mut Painter, list: Rect, x: f32, y: f32, hint: &str) -> f32 {
        let theme = self.ui.theme;
        let (thick, inset) = (self.px(1.0), self.px(6.0));
        let w = list.x + list.w - self.px(10.0) - x;
        let typed = self.ui.paragraph(self.list.field.text(), TEXT, theme.text, w - 2.0 * inset);
        let h = typed.height().max(self.px(18.0)) + self.px(8.0);
        let area = Rect { x, y, w, h };
        let focused = self.focus == Focus::Checklist;
        painter.rounded(area, self.px(5.0), if focused { theme.link } else { theme.border });
        let inner = Rect { x: x + thick, y: y + thick, w: w - 2.0 * thick, h: h - 2.0 * thick };
        painter.rounded(inner, self.px(4.0), theme.background);
        self.hot.push((super::comments::shown(area, list), Target::ItemField));
        let (tx, ty) = (x + inset, y + self.px(4.0));
        if self.list.field.text().is_empty() {
            let hint = self.ui.label(hint, TEXT, theme.muted);
            painter.text(&hint, tx, ty, theme.muted);
        }
        if focused {
            let (anchor, head) = self.list.field.ends();
            let cursor = |at| Cursor::from_byte_index(&typed, at, Affinity::Downstream);
            if anchor != head {
                let chosen = parley::Selection::new(cursor(anchor), cursor(head));
                for (part, _) in chosen.geometry(&typed) {
                    let part = Rect {
                        x: tx + part.x0 as f32,
                        y: ty + part.y0 as f32,
                        w: (part.x1 - part.x0) as f32,
                        h: (part.y1 - part.y0) as f32,
                    };
                    painter.fill(part, theme.selection);
                }
            }
            let caret = cursor(head).geometry(&typed, 1.0);
            let place = Rect {
                x: (tx + caret.x0 as f32).round(),
                y: (ty + caret.y0 as f32).round(),
                w: self.px(1.0).max(1.0),
                h: (caret.y1 - caret.y0) as f32,
            };
            // Only while it is in view.
            self.field_caret = list.contains(place.x, place.y).then_some(place);
        }
        painter.text(&typed, tx, ty, theme.text);
        self.list.typed = Some((typed, tx, ty));
        h
    }

    /// The buttons at the end of the tab bar. Returns the width they take.
    pub(super) fn draw_side_buttons(&mut self, painter: &mut Painter, bar: Rect) -> f32 {
        let theme = self.ui.theme;
        let tab = &mut self.tabs[self.active];
        // The cached marks: this is drawn on every keystroke.
        let marked: Vec<u32> = tab.marks().iter().map(|m| m.id).collect();
        let waiting = tab.comments.threads.iter();
        let open = waiting.filter(|t| !t.resolved && marked.contains(&t.id)).count();
        let (done, total) = tab.checklist.progress();
        let comments = match open {
            0 => "Comments".to_owned(),
            n => format!("Comments {n}"),
        };
        let checklist = match total {
            0 => "Checklist".to_owned(),
            n => format!("Checklist {done}/{n}"),
        };
        let buttons = [
            (checklist, Command::Checklist, Half::Checklist),
            (comments, Command::Comments, Half::Comments),
        ];
        let mut right = bar.x + bar.w - self.px(8.0);
        for (words, command, side) in buttons {
            let label = self.ui.label(&words, TEXT, theme.text);
            let w = (label.width() + self.px(18.0)).round();
            let h = self.px(24.0);
            let area = Rect { x: right - w, y: (bar.y + (bar.h - h) / 2.0).round(), w, h };
            let on = self.panel.open && self.panel.side == side;
            let target = Target::Tool(command);
            let edge = if on { theme.link } else { theme.border };
            painter.rounded(area, self.px(5.0), edge);
            let thick = self.px(1.0);
            let inner = Rect {
                x: area.x + thick,
                y: area.y + thick,
                w: area.w - 2.0 * thick,
                h: area.h - 2.0 * thick,
            };
            let fill = match on || self.hover == Some(target) {
                true => theme.active,
                false => theme.background,
            };
            painter.rounded(inner, self.px(4.0), fill);
            let y = area.y + (area.h - label.height()) / 2.0;
            painter.text(&label, area.x + self.px(9.0), y.round(), theme.text);
            self.hot.push((area, target));
            right = area.x - self.px(6.0);
        }
        bar.x + bar.w - right
    }
}
