//! The panel of comments beside the page.

use std::ops::Range;

use parley::{Affinity, Cursor, Layout, Selection};

use super::{Focus, Half, Outcome, Shell, TEXT, Tab, Target};
use crate::comments::{self, Comment, Thread};
use crate::editor::Mark;
use crate::field::Field;
use crate::layout::{Ink, Rect};
use crate::paint::Painter;

pub(super) const WIDTH: f32 = 290.0;
const SMALL: f32 = 11.0;

/// A comment being written, before there is anything to keep.
pub(super) struct Draft {
    tab: usize,
    range: Range<usize>,
    /// The text it was chosen in; any change abandons it.
    revision: u64,
}

#[derive(Default)]
pub(super) struct Panel {
    pub open: bool,
    pub side: Half,
    draft: Option<Draft>,
    /// The thread being looked at.
    active: Option<u32>,
    pub field: Field,
    /// The field's text as drawn, to place a click in it.
    typed: Option<(Layout<Ink>, f32, f32)>,
    show_resolved: bool,
    pub scroll: f32,
    /// Bring the active card into view when next drawn.
    reveal: bool,
    /// Tab and cursor last drawn, to follow the cursor into marked text.
    cursor: (usize, usize),
}

impl Panel {
    /// What the comment being written in `tab` is about, if its text is as it was.
    pub fn draft_range(&self, tab: usize, revision: u64) -> Option<Range<usize>> {
        let draft = self.draft.as_ref().filter(|d| d.tab == tab && d.revision == revision)?;
        Some(draft.range.clone())
    }

    pub fn move_draft(&mut self, range: Range<usize>, revision: u64) {
        if let Some(draft) = &mut self.draft {
            (draft.range, draft.revision) = (range, revision);
        }
    }
}

/// What one card says, ready to measure and draw.
struct Card {
    id: Option<u32>,
    quote: String,
    entries: Vec<(String, String)>,
    resolved: bool,
    active: bool,
}

impl Tab {
    /// Is there work that saving would keep?
    pub fn is_dirty(&self) -> bool {
        self.editor.doc.is_dirty() || self.comments.unsaved || self.checklist.unsaved || self.trimmed
    }

    /// The marks in the text, read again only when it changes.
    pub(super) fn marks(&mut self) -> &[Mark] {
        let revision = self.editor.doc.revision();
        if self.marks.0 != Some(revision) {
            self.marks = (Some(revision), self.editor.comment_marks());
        }
        &self.marks.1
    }
}

impl Shell {
    /// Would saving as plain Markdown leave comments behind?
    pub fn has_comments(&mut self) -> bool {
        let tab = self.tab();
        let ids = tab.editor.comment_ids();
        tab.comments.threads.iter().any(|t| ids.contains(&t.id))
    }

    /// Would saving as plain Markdown leave comments or a checklist behind?
    pub fn has_extras(&mut self) -> bool {
        !self.tab().checklist.items.is_empty() || self.has_comments()
    }

    /// Start writing a comment about the selection or the word at the cursor.
    pub(super) fn add_comment(&mut self) {
        let Some(range) = self.editor().commentable() else { return };
        let revision = self.editor().doc.revision();
        self.editor().select(range.start, range.end);
        self.panel.draft = Some(Draft { tab: self.active, range, revision });
        self.panel.field = Field::default();
        (self.panel.scroll, self.panel.active) = (0.0, None);
        self.show_side(Half::Comments);
        self.open_panel(true);
        self.focus = Focus::Comment;
    }

    pub(super) fn open_panel(&mut self, open: bool) {
        self.panel.open = open;
        if !open {
            self.finish_item();
            self.panel.draft = None;
            if matches!(self.focus, Focus::Comment | Focus::Checklist) {
                self.focus = Focus::Page;
            }
        }
        self.arrange();
    }

    /// Keep what is in the field, as a new thread or a reply.
    pub(super) fn post_comment(&mut self) {
        let text = self.panel.field.text().trim().to_owned();
        if text.is_empty() {
            return;
        }
        let comment = Comment::new(&self.settings.author(), &text);
        if let Some(draft) = self.panel.draft.take() {
            let tab = &mut self.tabs[self.active];
            let taken: Vec<u32> = tab.marks().iter().map(|m| m.id).collect();
            let kept = tab.comments.threads.iter().map(|t| t.id);
            let id = taken.into_iter().chain(kept).max().unwrap_or(0) + 1;
            if tab.editor.mark_comment(id, draft.range) {
                tab.comments.threads.push(Thread::new(id, comment));
                tab.comments.unsaved = true;
                (self.panel.active, self.panel.reveal) = (Some(id), true);
                // Past what was chosen, so the mark shows.
                let head = tab.editor.selection().end;
                tab.editor.select(head, head);
                self.panel.cursor = (self.active, tab.editor.head());
            }
        } else if let Some(id) = self.panel.active {
            let tab = &mut self.tabs[self.active];
            let Some(thread) = tab.comments.thread(id) else { return };
            thread.comments.push(comment);
            tab.comments.unsaved = true;
            self.panel.reveal = true;
        }
        self.panel.field = Field::default();
        self.focus = Focus::Page;
    }

    pub(super) fn cancel_comment(&mut self) {
        self.panel.draft = None;
        self.panel.field = Field::default();
        self.focus = Focus::Page;
    }

    /// Look at a thread, and show what it is about.
    pub(super) fn show_thread(&mut self, id: u32) {
        if self.panel.active != Some(id) {
            self.panel.field = Field::default();
        }
        self.panel.draft = None;
        (self.panel.active, self.panel.reveal) = (Some(id), true);
        let tab = &mut self.tabs[self.active];
        let at = tab.marks().iter().find(|m| m.id == id).map(|m| m.inner.start);
        if let Some(at) = at {
            tab.editor.jump(at);
            self.panel.cursor = (self.active, tab.editor.head());
        }
        self.focus = Focus::Page;
    }

    pub(super) fn resolve_thread(&mut self, id: u32) {
        let tab = &mut self.tabs[self.active];
        if let Some(thread) = tab.comments.thread(id) {
            thread.resolved = !thread.resolved;
            tab.comments.unsaved = true;
        }
        self.panel.field = Field::default();
        self.focus = Focus::Page;
    }

    /// Delete by taking the mark away, so that undo brings the thread back.
    pub(super) fn delete_thread(&mut self, id: u32) {
        self.editor().unmark_comment(id);
        self.panel.active = None;
        self.panel.field = Field::default();
        self.focus = Focus::Page;
    }

    pub(super) fn toggle_resolved(&mut self) {
        self.panel.show_resolved = !self.panel.show_resolved;
    }

    pub(super) fn click_comment_field(&mut self, x: f32, y: f32) -> Outcome {
        self.focus = Focus::Comment;
        if let Some((layout, left, top)) = &self.panel.typed {
            self.panel.field.click_at(layout, x - left, y - top);
        }
        Outcome::Done
    }

    /// Note where the cursor is, and tell the pages what to mark.
    pub(super) fn follow_comments(&mut self) {
        let active_tab = self.active;
        let tab = &mut self.tabs[active_tab];
        let stale = |d: &Draft| d.tab != active_tab || d.revision != tab.editor.doc.revision();
        if self.panel.draft.as_ref().is_some_and(stale) {
            self.panel.draft = None;
            if self.focus == Focus::Comment {
                self.focus = Focus::Page;
            }
        }
        let head = tab.editor.head();
        let marks = tab.marks().to_vec();
        if self.panel.cursor != (active_tab, head) {
            self.panel.cursor = (active_tab, head);
            let inside = |m: &&Mark| m.inner.start <= head && head <= m.inner.end;
            let under = marks
                .iter()
                .filter(inside)
                .filter(|m| tab.comments.has(m.id))
                .min_by_key(|m| m.inner.len());
            if let Some(mark) = under
                && self.panel.active != Some(mark.id)
                && self.focus == Focus::Page
            {
                (self.panel.active, self.panel.reveal) = (Some(mark.id), true);
                self.panel.field = Field::default();
            }
        }
        let open = self.panel.open;
        let mut shown: Vec<(Range<usize>, bool)> = marks
            .iter()
            .filter_map(|m| {
                let thread = tab.comments.threads.iter().find(|t| t.id == m.id)?;
                let active = open && self.panel.active == Some(m.id);
                (active || !thread.resolved).then(|| (m.inner.clone(), active))
            })
            .collect();
        shown.extend(self.panel.draft.as_ref().map(|d| (d.range.clone(), true)));
        shown.sort_by_key(|(range, active)| (*active, range.start));
        for editor in tab.editors() {
            editor.commented = shown.clone();
        }
    }

    fn cards(&mut self) -> (Vec<Card>, usize) {
        let tab = &mut self.tabs[self.active];
        let marks = tab.marks().to_vec();
        let text = tab.editor.text();
        let quote = |id: u32| {
            let parts = marks.iter().filter(|m| m.id == id);
            let words: Vec<String> = parts.map(|m| plain_words(&text[m.inner.clone()])).collect();
            words.join(" ")
        };
        let mut cards = vec![];
        if let Some(draft) = &self.panel.draft {
            let quote = plain_words(&text[draft.range.clone()]);
            cards.push(Card { id: None, quote, entries: vec![], resolved: false, active: true });
        }
        let mut seen = vec![];
        let mut resolved = 0;
        for mark in &marks {
            if seen.contains(&mark.id) {
                continue;
            }
            seen.push(mark.id);
            let Some(thread) = tab.comments.threads.iter().find(|t| t.id == mark.id) else {
                continue;
            };
            resolved += usize::from(thread.resolved);
            if thread.resolved && !self.panel.show_resolved && self.panel.active != Some(thread.id) {
                continue;
            }
            let said = |c: &Comment| {
                (format!("{} · {}", c.author, comments::ago(c.at)), c.text.clone())
            };
            cards.push(Card {
                id: Some(thread.id),
                quote: quote(thread.id),
                entries: thread.comments.iter().map(said).collect(),
                resolved: thread.resolved,
                active: self.panel.active == Some(thread.id),
            });
        }
        (cards, resolved)
    }

    /// The panel beside the page: comments or the checklist.
    pub(super) fn draw_side(&mut self, painter: &mut Painter) {
        self.panel.typed = None;
        if !self.panel.open {
            return;
        }
        let theme = self.ui.theme;
        let document = self.document_area();
        let x = document.x + document.w;
        let area = Rect { x, w: self.width - x, ..document };
        painter.fill(area, theme.panel);
        painter.fill(Rect { w: self.px(1.0), ..area }, theme.border);
        self.hot.push((area, Target::Comments));

        let pad = self.px(10.0);
        let head = Rect { h: self.px(34.0), ..area };
        let mut at = area.x + self.px(4.0);
        for (words, side) in [("Comments", Half::Comments), ("Checklist", Half::Checklist)] {
            let on = self.panel.side == side;
            let color = if on { theme.text } else { theme.muted };
            let label = self.ui.label(words, TEXT, color);
            let w = (label.width() + self.px(16.0)).round();
            let tab = Rect { x: at, y: head.y + self.px(5.0), w, h: self.px(24.0) };
            self.button(painter, tab, Target::Side(side), false);
            let y = head.y + (head.h - label.height()) / 2.0;
            painter.text(&label, at + self.px(8.0), y.round(), color);
            if on {
                let under = Rect {
                    x: at + self.px(8.0),
                    y: head.y + head.h - self.px(3.0),
                    w: w - self.px(16.0),
                    h: self.px(2.0),
                };
                painter.fill(under, theme.link);
            }
            at += w + self.px(2.0);
        }
        let close = Rect {
            x: area.x + area.w - self.px(30.0),
            y: area.y + self.px(6.0),
            w: self.px(22.0),
            h: self.px(22.0),
        };
        self.button(painter, close, Target::CloseComments, false);
        let (cx, cy, r) = (close.x + close.w / 2.0, close.y + close.h / 2.0, self.px(4.0));
        super::cross(painter, cx, cy, r, self.ui.scale, theme);
        let mut list = Rect { y: head.y + head.h, h: (area.h - head.h).max(0.0), ..area };
        if self.panel.side == Half::Checklist {
            return self.draw_checklist(painter, list);
        }
        let (cards, resolved) = self.cards();
        if resolved > 0 {
            let words = if self.panel.show_resolved {
                "Hide resolved".to_owned()
            } else {
                format!("Show resolved ({resolved})")
            };
            let width = self.ui.label(&words, SMALL, theme.link).width();
            let at = Rect {
                x: area.x + area.w - width - self.px(16.0),
                y: list.y + self.px(2.0),
                w: width + self.px(8.0),
                h: self.px(20.0),
            };
            self.text_button(painter, &words, at, Target::ShowResolved);
            let row = self.px(24.0);
            (list.y, list.h) = (list.y + row, (list.h - row).max(0.0));
        }

        if cards.is_empty() {
            let hint = "Select some text and press Ctrl+M.";
            let layout = self.ui.paragraph(hint, TEXT, theme.muted, area.w - 2.0 * pad);
            painter.text(&layout, area.x + pad, list.y + pad, theme.muted);
            return;
        }
        let scroll = self.panel.scroll.round();
        let mut y = list.y + self.px(2.0) - scroll;
        let mut active = None;
        painter.clip(list, |painter| {
            for card in &cards {
                let h = self.card(painter, card, list, y);
                if card.active {
                    active = Some((y + scroll - list.y, h));
                }
                y += h + self.px(8.0);
            }
        });
        let total = y + scroll - list.y;
        let mut wanted = self.panel.scroll;
        if std::mem::take(&mut self.panel.reveal)
            && let Some((top, h)) = active
        {
            wanted = wanted.clamp((top + h + pad - list.h).min(top), top);
        }
        wanted = wanted.clamp(0.0, (total - list.h).max(0.0)).round();
        if wanted != self.panel.scroll.round() {
            self.panel.scroll = wanted;
            // Drawn in the wrong place; do it again.
            self.draw_side(painter);
        } else {
            self.panel.scroll = wanted;
        }
    }

    /// Draw a card with its top at `top`, returning its height.
    fn card(&mut self, painter: &mut Painter, card: &Card, list: Rect, top: f32) -> f32 {
        let theme = self.ui.theme;
        let (margin, pad) = (self.px(8.0), self.px(10.0));
        let (x, w) = (list.x + margin, list.w - 2.0 * margin);
        let inside = w - 2.0 * pad;
        let line = self.px(18.0);

        // Measure first, to draw what is behind.
        let color = if card.resolved { theme.muted } else { theme.text };
        let said: Vec<(&str, Layout<Ink>)> = card
            .entries
            .iter()
            .map(|(who, text)| (who.as_str(), self.ui.paragraph(text, TEXT, color, inside)))
            .collect();
        let field = card.active && !card.resolved;
        let typed = field.then(|| {
            let text = self.panel.field.text();
            self.ui.paragraph(text, TEXT, theme.text, inside - 2.0 * self.px(6.0))
        });
        let field_height = typed.as_ref().map_or(0.0, |t| t.height().max(line) + self.px(10.0));
        let buttons = if card.active { self.px(28.0) } else { 0.0 };
        let spoken: f32 = said.iter().map(|(_, t)| line + t.height() + self.px(6.0)).sum();
        let h = (pad + line + self.px(4.0) + spoken + field_height + buttons + pad / 2.0).round();

        let outer = Rect { x, y: top, w, h };
        let thick = self.px(1.0);
        let edge = if card.active { theme.link } else { theme.border };
        painter.rounded(outer, self.px(7.0), edge);
        let body = Rect {
            x: x + thick,
            y: top + thick,
            w: w - 2.0 * thick,
            h: h - 2.0 * thick,
        };
        painter.rounded(body, self.px(6.0), theme.background);
        if let Some(id) = card.id {
            self.hot.push((shown(outer, list), Target::Card(id)));
        }

        let left = x + pad;
        let mut y = top + pad;
        painter.fill(Rect { x: left, y, w: self.px(2.0), h: line }, theme.comment_active);
        let quote = self.fit(&card.quote, inside - self.px(10.0));
        let row = Rect { x: left, y, w: inside, h: line };
        self.label(painter, &quote, left + self.px(8.0), row, true);
        y += line + self.px(4.0);

        for (who, text) in &said {
            let who = self.ui.label(who, SMALL, theme.muted);
            painter.text(&who, left, y, theme.muted);
            y += line;
            painter.text(text, left, y, color);
            y += text.height() + self.px(6.0);
        }

        if let Some(typed) = typed {
            let area = Rect { x: left, y, w: inside, h: field_height - self.px(4.0) };
            let focused = self.focus == Focus::Comment;
            painter.rounded(area, self.px(5.0), if focused { theme.link } else { theme.border });
            let inner = Rect {
                x: area.x + thick,
                y: area.y + thick,
                w: area.w - 2.0 * thick,
                h: area.h - 2.0 * thick,
            };
            painter.rounded(inner, self.px(4.0), theme.background);
            self.hot.push((shown(area, list), Target::CommentField));
            let (tx, ty) = (area.x + self.px(6.0), area.y + self.px(3.0));
            if self.panel.field.text().is_empty() {
                let hint = if card.id.is_some() { "Reply…" } else { "Comment…" };
                let hint = self.ui.label(hint, TEXT, theme.muted);
                painter.text(&hint, tx, ty, theme.muted);
            }
            let (anchor, head) = self.panel.field.ends();
            let cursor = |at| Cursor::from_byte_index(&typed, at, Affinity::Downstream);
            if focused && anchor != head {
                for (part, _) in Selection::new(cursor(anchor), cursor(head)).geometry(&typed) {
                    let part = Rect {
                        x: tx + part.x0 as f32,
                        y: ty + part.y0 as f32,
                        w: (part.x1 - part.x0) as f32,
                        h: (part.y1 - part.y0) as f32,
                    };
                    painter.fill(part, theme.selection);
                }
            }
            painter.text(&typed, tx, ty, theme.text);
            if focused {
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
            self.panel.typed = Some((typed, tx, ty));
            y += field_height;
        }

        if card.active {
            let mut at = left;
            let post = if card.id.is_some() { "Reply" } else { "Comment" };
            let mut actions = vec![];
            if !card.resolved {
                actions.push((post, Target::PostComment));
            }
            match card.id {
                Some(id) => {
                    let resolve = if card.resolved { "Reopen" } else { "Resolve" };
                    actions.push((resolve, Target::Resolve(id)));
                    actions.push(("Delete", Target::DeleteThread(id)));
                }
                None => actions.push(("Cancel", Target::CancelComment)),
            }
            for (words, target) in actions {
                let send = target == Target::PostComment;
                let width = match send {
                    true => self.send_width(words),
                    false => self.ui.label(words, SMALL, theme.link).width() + self.px(12.0),
                };
                let place = Rect { x: at, y, w: width, h: self.px(22.0) };
                match send {
                    true => self.send_button(painter, words, place, target),
                    false => self.text_button(painter, words, place, target),
                }
                // The part scrolled away cannot be clicked.
                if let Some((area, _)) = self.hot.last_mut() {
                    *area = shown(*area, list);
                }
                at += width + self.px(6.0);
            }
        }
        h
    }

    pub(super) fn text_button(&mut self, painter: &mut Painter, words: &str, area: Rect, target: Target) {
        let theme = self.ui.theme;
        self.button(painter, area, target, false);
        let label = self.ui.label(words, SMALL, theme.link);
        let x = area.x + (area.w - label.width()) / 2.0;
        let y = area.y + (area.h - label.height()) / 2.0;
        painter.text(&label, x.round(), y.round(), theme.link);
    }
}

/// The part of `area` inside `list`.
pub(super) fn shown(area: Rect, list: Rect) -> Rect {
    let top = area.y.max(list.y);
    let bottom = (area.y + area.h).min(list.y + list.h);
    Rect { y: top, h: (bottom - top).max(0.0), ..area }
}

/// Marked text as a line of words, for quoting.
fn plain_words(source: &str) -> String {
    let mut out = String::new();
    let mut in_tag = false;
    for c in source.chars() {
        match c {
            '<' => in_tag = true,
            '>' if in_tag => in_tag = false,
            '*' | '`' | '~' => {}
            c if !in_tag => out.push(if c == '\n' { ' ' } else { c }),
            _ => {}
        }
    }
    out
}
