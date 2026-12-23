//! The editor: a document, a selection, a scroll position, and the layouts of
//! whatever is on screen. Knows nothing about the window, so tests can drive it.

mod fold;
mod format;
mod comment;
mod hit;
mod live;
mod pan;
mod picture;
mod style;

use std::hash::{DefaultHasher, Hash, Hasher};
use std::ops::Range;

use markdown_core::parse::{self, Container, Marker, Row, RowKind};
use markdown_core::tree::{Splice, Tree};
use markdown_core::view;
use markdown_core::{Author, Document, Edit};
use parley::{Affinity, Cursor};

use crate::images::Images;
use crate::layout::{Engine, Float, Rect, RowLayout, TextBox};

pub use format::Format;
pub use comment::Mark;
pub use style::{COLOURS, HIGHLIGHTS, LETTER_SPACINGS, LINE_SPACINGS, OTHER};

/// Text column width, before scaling.
const COLUMN: f32 = 728.0;
const MARGIN: f32 = 24.0;
const TOP: f32 = 40.0;

/// A direction to move the cursor or delete in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Move {
    Left,
    Right,
    WordLeft,
    WordRight,
    Up,
    Down,
    LineStart,
    LineEnd,
    PageUp,
    PageDown,
    DocStart,
    DocEnd,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Heading {
    pub level: u8,
    pub text: String,
    /// Where it starts in the source.
    pub at: usize,
}

struct Slot {
    /// Identifies the row's text and shape, to spot rows an edit left alone.
    fingerprint: u64,
    height: f32,
    layout: Option<RowLayout>,
    /// A dropdown's title, and whether the reader has opened or closed it.
    summary: bool,
    fold: Option<bool>,
    /// Has an end to fold up to.
    paired: bool,
    hidden: bool,
    depth: u8,
    /// How far a wide table has been scrolled sideways.
    pan: f32,
}

pub struct Editor {
    pub doc: Document,
    pub engine: Engine,
    pub images: Images,
    tree: Tree,
    slots: Vec<Slot>,
    /// The first and last rows of each dropdown block.
    folds: Vec<(usize, usize)>,
    /// Which were open or shut, kept while the source is shown.
    folded: Vec<Option<bool>>,
    /// Top of each row, plus the bottom of the last.
    tops: Vec<f32>,
    tops_stale: bool,
    anchor: usize,
    head: usize,
    /// Remembered so moving through short lines keeps its column.
    column: Option<f32>,
    /// While the mouse is down, text must not shift under it.
    pub dragging: bool,
    /// Styles switched on with nothing to put them round yet.
    pending: Vec<&'static str>,
    outside: Option<live::Outside>,
    /// Search matches to show, in order.
    pub highlights: Vec<Range<usize>>,
    /// Text with comments on it, and whether it is the one being looked at.
    pub commented: Vec<(Range<usize>, bool)>,
    pub scroll: f32,
    pub width: f32,
    pub height: f32,
}

impl Editor {
    pub fn new(text: String, engine: Engine, images: Images) -> Self {
        let mut editor = Self {
            tree: Tree::new(&text, false),
            doc: Document::new(text),
            engine,
            images,
            slots: vec![],
            folds: vec![],
            folded: vec![],
            tops: vec![],
            tops_stale: true,
            anchor: 0,
            head: 0,
            column: None,
            dragging: false,
            pending: vec![],
            outside: None,
            highlights: vec![],
            commented: vec![],
            scroll: 0.0,
            width: 800.0,
            height: 600.0,
        };
        editor.parse_all();
        editor.head = editor.nearest_stop(0);
        editor.anchor = editor.head;
        editor
    }

    // ---- State -------------------------------------------------------------

    pub fn text(&self) -> &str {
        self.doc.text()
    }

    pub fn selection(&self) -> Range<usize> {
        self.anchor.min(self.head)..self.anchor.max(self.head)
    }

    pub fn selected_text(&self) -> &str {
        &self.text()[self.selection()]
    }

    pub fn head(&self) -> usize {
        self.head
    }

    pub fn anchor(&self) -> usize {
        self.anchor
    }

    pub fn select(&mut self, anchor: usize, head: usize) {
        self.anchor = anchor.min(self.text().len());
        self.head = head.min(self.text().len());
        self.column = None;
        self.pending.clear();
        self.unfold_at(self.head);
        if self.anchor == self.head {
            self.head = self.within(self.row_of(self.head), self.head);
            self.anchor = self.head;
        }
    }

    pub fn resize(&mut self, width: f32, height: f32) {
        let before = self.column_width();
        if width != self.width {
            self.forget_tables();
        }
        (self.width, self.height) = (width, height);
        if self.column_width() != before {
            self.forget_layouts();
        }
    }

    pub fn set_scale(&mut self, scale: f32) {
        self.engine.scale = scale;
        self.forget_layouts();
    }

    pub fn toggle_source(&mut self) {
        if !self.engine.source_mode {
            self.folded = self.slots.iter().filter(|s| s.summary).map(|s| s.fold).collect();
        }
        self.engine.source_mode = !self.engine.source_mode;
        self.parse_all();
        if !self.engine.source_mode {
            let mut kept = std::mem::take(&mut self.folded).into_iter();
            for slot in self.slots.iter_mut().filter(|s| s.summary) {
                slot.fold = kept.next().flatten();
            }
            self.refold();
        }
        self.unfold_at(self.head);
        self.head = self.nearest_stop(self.head);
        self.anchor = self.head;
        self.reveal_cursor();
    }

    /// The width, scale, theme or image folder changed. The text at the top of
    /// the view stays there.
    pub fn forget_layouts(&mut self) {
        let first = self.row_at_y(self.scroll);
        let past = (self.scroll - self.tops[first]) / self.slots[first].height.max(1.0);
        let width = self.column_width();
        for (slot, row) in self.slots.iter_mut().zip(&self.tree.rows) {
            slot.layout = None;
            slot.height = if slot.hidden { 0.0 } else { self.engine.estimate(row, width) };
        }
        self.tops_stale = true;
        // At the very top there is only the margin, which is not in any row.
        if past >= 0.0 {
            self.ensure_after_floats(first);
            self.update_tops();
            self.scroll = self.tops[first] + past * self.slots[first].height;
        }
    }

    pub fn column_width(&self) -> f32 {
        let s = self.engine.scale;
        (COLUMN * s).min(self.width - 2.0 * MARGIN * s).max(80.0 * s).round()
    }

    pub fn column_left(&self) -> f32 {
        ((self.width - self.column_width()) / 2.0).round()
    }

    // ---- Rows and layouts --------------------------------------------------

    fn parse_all(&mut self) {
        self.doc.take_change();
        self.tree = Tree::new(self.doc.text(), self.engine.source_mode);
        self.slots.clear();
        self.replace_slots(Splice { old: 0..0, new: 0..self.tree.rows.len() }, false);
    }

    /// Catch up with edits, keeping the layouts of rows that did not change.
    fn reparse(&mut self) {
        if let Some(change) = self.doc.take_change() {
            let splice = self.tree.update(self.doc.text(), &change);
            self.replace_slots(splice, true);
        }
    }

    /// `editing` when the rows changed under someone, rather than being read
    /// afresh.
    fn replace_slots(&mut self, Splice { old, new }: Splice, editing: bool) {
        let text = self.doc.text();
        let rows = &self.tree.rows[new];
        let prints: Vec<u64> = rows.iter().map(|r| fingerprint(text, r)).collect();
        let slots = &self.slots[old.clone()];
        let same = |(a, b): &(&Slot, &u64)| a.fingerprint == **b;
        let before = slots.iter().zip(&prints).take_while(same).count();
        let limit = slots.len().min(prints.len()) - before;
        let after = slots.iter().rev().zip(prints.iter().rev()).take(limit).take_while(same).count();

        let width = self.column_width();
        let changed = before..prints.len() - after;
        // A title that was edited stays as open or shut as it was. A new one
        // made by typing is open, so what is being written does not vanish.
        let replaced = old.start + before..old.end - after;
        let mut kept = self.slots[replaced.clone()].iter().filter(|s| s.summary).map(|s| s.fold);
        let fresh: Vec<Slot> = changed
            .map(|i| {
                let summary = matches!(rows[i].kind, RowKind::Summary { .. });
                let fold =
                    if summary { kept.next().unwrap_or(editing.then_some(true)) } else { None };
                Slot {
                    fingerprint: prints[i],
                    height: self.engine.estimate(&rows[i], width),
                    layout: None,
                    summary,
                    fold,
                    paired: false,
                    hidden: false,
                    depth: 0,
                    pan: 0.0,
                }
            })
            .collect();
        drop(kept);
        let mut fresh = fresh;
        // Typing in a wide table leaves it scrolled where it was.
        if fresh.len() == replaced.len() {
            for (new, old) in fresh.iter_mut().zip(&self.slots[replaced.clone()]) {
                new.pan = old.pan;
            }
        }
        self.slots.splice(replaced, fresh);
        self.tops_stale = true;
        self.refold();
    }

    fn update_tops(&mut self) {
        if !self.tops_stale {
            return;
        }
        self.tops.clear();
        let mut y = (TOP * self.engine.scale).round();
        for slot in &self.slots {
            self.tops.push(y);
            y += slot.height;
        }
        self.tops.push(y);
        self.tops_stale = false;
    }

    /// Lay out row `i` if needed. Returns how much its height changed.
    fn ensure(&mut self, i: usize) -> f32 {
        if self.slots[i].hidden {
            return 0.0;
        }
        // Pictures reach past anything folded away.
        let floats: Vec<Float> = match (0..i).rev().find(|p| !self.slots[*p].hidden) {
            Some(p) => match &self.slots[p].layout {
                Some(layout) => layout.floats_out.clone(),
                None => vec![],
            },
            None => vec![],
        };
        if let Some(layout) = &self.slots[i].layout
            && layout.floats_in == floats
        {
            return 0.0;
        }
        let width = self.column_width();
        self.engine.spare = (self.column_left() - MARGIN * self.engine.scale).max(0.0);
        let mut layout = self.engine.row(
            self.doc.text(),
            &self.tree.rows[i],
            width,
            floats,
            &mut self.images,
        );
        let slot = &mut self.slots[i];
        layout.pan_to(slot.pan);
        let change = layout.height - slot.height;
        slot.height = layout.height;
        slot.layout = Some(layout);
        self.tops_stale |= change != 0.0;
        change
    }

    /// Lay out row `i`, after any earlier row whose floating image may reach it.
    fn ensure_after_floats(&mut self, i: usize) -> f32 {
        let mut first = i;
        for back in (i.saturating_sub(12)..i).rev() {
            let has_float = self.tree.rows[back].content.iter().flat_map(|c| &c.pieces).any(|p| {
                matches!(&p.kind, parse::PieceKind::Image(_, image) if image.float.is_some())
            });
            if has_float {
                first = back;
            }
        }
        (first..=i).map(|row| self.ensure(row)).sum()
    }

    fn row_at_y(&mut self, y: f32) -> usize {
        self.update_tops();
        let last = self.tree.rows.len() - 1;
        self.tops[..=last].partition_point(|top| *top <= y).saturating_sub(1)
    }

    fn row_of(&self, position: usize) -> usize {
        self.tree.rows.partition_point(|r| r.range.end < position).min(self.tree.rows.len() - 1)
    }

    /// Lay out everything on screen and return those rows. Rows found to be
    /// taller or shorter than estimated above the view do not move the view.
    pub fn visible(&mut self) -> Range<usize> {
        self.clamp_scroll();
        for _ in 0..8 {
            let first = self.row_at_y(self.scroll);
            let top = self.tops[first];
            let change = self.ensure_after_floats(first);
            if change != 0.0 && top < self.scroll {
                self.scroll += change;
            }
            let mut last = first;
            self.update_tops();
            while last + 1 < self.tree.rows.len() && self.tops[last + 1] < self.scroll + self.height {
                last += 1;
                self.ensure(last);
                self.update_tops();
            }
            let before = self.scroll;
            self.clamp_scroll();
            if self.scroll == before && self.row_at_y(self.scroll) == first {
                return first..last + 1;
            }
        }
        let first = self.row_at_y(self.scroll);
        let last = self.row_at_y(self.scroll + self.height);
        for i in first..=last {
            self.ensure(i);
        }
        self.update_tops();
        first..last + 1
    }

    /// Everything needed to draw row `i`: the row, its layout, and its top edge
    /// on screen.
    pub fn drawn(&self, i: usize) -> Option<(&Row, &RowLayout, f32)> {
        let layout = self.slots[i].layout.as_ref()?;
        Some((&self.tree.rows[i], layout, self.tops[i] - self.scroll))
    }

    pub fn content_height(&mut self) -> f32 {
        self.update_tops();
        self.tops[self.tree.rows.len()] + self.height * 0.4
    }

    fn clamp_scroll(&mut self) {
        let limit = (self.content_height() - self.height).max(0.0);
        self.scroll = self.scroll.clamp(0.0, limit).round();
    }

    pub fn scroll_by(&mut self, amount: f32) {
        self.scroll += amount;
        self.clamp_scroll();
    }

    // ---- Positions ---------------------------------------------------------

    /// Is this somewhere the cursor can rest?
    fn is_stop(&self, i: usize) -> bool {
        let kind = &self.tree.rows[i].kind;
        let tag = *kind == RowKind::DetailsEnd && !self.engine.source_mode;
        *kind != RowKind::Blank { gap: true } && !tag && !self.slots[i].hidden
    }

    /// `position`, or the closest place to it where the cursor can rest.
    fn nearest_stop(&self, position: usize) -> usize {
        let i = self.row_of(position);
        if self.is_stop(i) {
            return position.max(self.first_position(i));
        }
        match (0..i).rev().find(|r| self.is_stop(*r)) {
            Some(r) => self.last_position(r),
            None => position,
        }
    }

    /// Last place to type in a row, before any closing tags.
    fn last_position(&self, i: usize) -> usize {
        let row = &self.tree.rows[i];
        match row.kind {
            RowKind::Table { .. } => row.content.last().map_or(0, |c| c.range.end),
            RowKind::Summary { .. } if !self.engine.source_mode => {
                let title = row.content[0]
                    .pieces
                    .iter()
                    .rfind(|p| matches!(p.kind, parse::PieceKind::Text(_)));
                title.map_or(self.first_position(i), |p| p.range.end)
            }
            _ if self.engine.source_mode => row.range.end,
            // Before closing fences and the like.
            _ => {
                let pieces = row.content.first().map_or(&[][..], |c| &c.pieces);
                let mut at = row.range.end;
                for piece in pieces.iter().rev() {
                    let block = matches!(
                        piece.kind,
                        parse::PieceKind::Syntax(None) | parse::PieceKind::Prefix
                    );
                    let written = &self.text()[piece.range.clone()];
                    let spaces = written.chars().all(|c| c == ' ' || c == '\t');
                    if !block || spaces || piece.range.end != at {
                        break;
                    }
                    at = piece.range.start;
                }
                at.max(self.first_position(i))
            }
        }
    }

    /// First place to type in a row, after its list or quote prefix.
    fn first_position(&self, i: usize) -> usize {
        let row = &self.tree.rows[i];
        let live = !self.engine.source_mode;
        let block = |kind: &parse::PieceKind| {
            *kind == parse::PieceKind::Prefix || live && *kind == parse::PieceKind::Syntax(None)
        };
        let mut at = row.range.start;
        for piece in row.content.first().map_or(&[][..], |c| &c.pieces) {
            if !block(&piece.kind) || piece.range.start != at {
                break;
            }
            at = piece.range.end;
        }
        // An empty block of code: the line between its fences.
        if live && at == row.range.end && matches!(row.kind, RowKind::Code { .. }) {
            let written = &self.text()[row.range.clone()];
            at = written.find('\n').map_or(at, |n| row.range.start + n + 1);
        }
        if matches!(row.kind, RowKind::Table { .. }) {
            at = row.content.first().map_or(at, |c| c.range.start);
        }
        at
    }

    /// The text box holding a source position, and the position's place in it.
    fn locate(&mut self, position: usize) -> Option<(usize, usize, Cursor)> {
        let i = self.row_of(position);
        self.ensure_after_floats(i);
        let relative = position - self.tree.rows[i].range.start;
        let layout = self.slots[i].layout.as_ref()?;
        let distance = |b: &TextBox| {
            b.range.start.saturating_sub(relative) + relative.saturating_sub(b.range.end)
        };
        let (b, text_box) =
            layout.boxes.iter().enumerate().min_by_key(|(_, b)| distance(b))?;
        let shown = text_box.shown.to_shown(layout.base + relative);
        let cursor = Cursor::from_byte_index(&text_box.layout, shown, Affinity::Downstream);
        Some((i, b, cursor))
    }

    /// Where the cursor is drawn, in document pixels.
    pub fn cursor_rect(&mut self) -> Rect {
        let head = self.head;
        let line = self.engine.line_height();
        let left = self.column_left();
        let Some((i, b, cursor)) = self.locate(head) else {
            self.update_tops();
            return Rect { x: left, y: self.tops[self.row_of(head)], w: 1.0, h: line };
        };
        self.update_tops();
        let text_box = &self.slots[i].layout.as_ref().unwrap().boxes[b];
        let place = cursor.geometry(&text_box.layout, 1.0);
        let (y0, y1) = (place.y0 as f32, place.y1 as f32);
        // An empty layout has no line to measure. Beside a picture the line is
        // as tall as the picture, with the text along its lower edge.
        let height = if y1 <= y0 || y1 - y0 > line * 1.8 { line } else { y1 - y0 };
        let y0 = (y1 - height).max(y0);
        Rect {
            x: left + text_box.x + place.x0 as f32,
            y: self.tops[i] + text_box.y + y0,
            w: 1.0,
            h: height,
        }
    }

    /// Source position under a point in document pixels.
    fn position_at(&mut self, x: f32, y: f32) -> usize {
        let mut i = self.row_at_y(y);
        if !self.is_stop(i) {
            let middle = self.tops[i] + self.slots[i].height / 2.0;
            let below = (i + 1..self.tree.rows.len()).find(|r| self.is_stop(*r));
            let above = (0..i).rev().find(|r| self.is_stop(*r));
            i = match (above, below) {
                (Some(a), Some(b)) => if y < middle { a } else { b },
                (a, b) => a.or(b).unwrap_or(i),
            };
        }
        self.ensure_after_floats(i);
        self.update_tops();
        let (mut x, y) = (x - self.column_left(), y - self.tops[i]);
        let start = self.tree.rows[i].range.start;
        let Some(layout) = &self.slots[i].layout else { return start };
        // Only what can be seen of a wide table can be pointed at.
        if let Some(pan) = layout.pan {
            x = x.clamp(pan.left, pan.left + pan.view - 1.0);
        }
        let distance = |b: &TextBox| {
            let dx = (b.area.x - x).max(x - b.area.x - b.area.w).max(0.0);
            let dy = (b.area.y - y).max(y - b.area.y - b.area.h).max(0.0);
            dx + dy * 4.0
        };
        let nearest = layout.boxes.iter().min_by(|a, b| distance(a).total_cmp(&distance(b)));
        let Some(text_box) = nearest else { return start };
        let cursor = Cursor::from_point(&text_box.layout, x - text_box.x, y - text_box.y);
        let position = start + text_box.shown.to_source(cursor.index()) - layout.base;
        self.within(i, position)
    }

    // ---- Outline -----------------------------------------------------------

    pub fn headings(&self) -> Vec<Heading> {
        let text = self.doc.text();
        let parsed;
        let rows = if self.engine.source_mode {
            parsed = parse::parse(text);
            &parsed
        } else {
            &self.tree.rows
        };
        let heading = |row: &Row| {
            let RowKind::Heading(level) = row.kind else { return None };
            let shown = view::show(text, &row.content[0], None).text;
            // Pictures are a placeholder character.
            let shown = shown.replace(['\u{FFFC}', '\n'], " ").trim().to_owned();
            Some(Heading { level, text: shown, at: row.range.start })
        };
        rows.iter().filter_map(heading).filter(|h| !h.text.is_empty()).collect()
    }

    /// Put the cursor in the row at `position` and the row at the top.
    pub fn jump(&mut self, position: usize) {
        self.doc.seal();
        let start = self.first_position(self.row_of(position)).max(position);
        self.select(start, start);
        // Rows on the way are measured as they come into view, which moves it.
        for _ in 0..3 {
            self.scroll = self.cursor_rect().y - 20.0 * self.engine.scale;
            self.visible();
        }
    }

    // ---- Beside another view -----------------------------------------------

    /// Take over text edited in another view of the document.
    pub fn mirror(&mut self, text: &str) {
        self.doc.mirror(text);
        self.reparse();
    }

    /// Put the cursor somewhere it can rest in this view.
    pub fn settle(&mut self) {
        self.unfold_at(self.head);
        let head = self.nearest_stop(self.head);
        let caret = self.selection().is_empty();
        self.select(if caret { head } else { self.nearest_stop(self.anchor) }, head);
    }

    /// Bring the cursor into view, level with where `from` has it. Stays put if
    /// it is in view already.
    pub fn show_beside(&mut self, from: &mut Editor) {
        let level = from.cursor_rect().y - from.scroll;
        let margin = self.engine.line_height().min(self.height / 4.0);
        for _ in 0..3 {
            let cursor = self.cursor_rect();
            let y = cursor.y - self.scroll;
            if y >= margin && y + cursor.h <= self.height - margin {
                break;
            }
            let before = self.scroll;
            self.scroll = cursor.y - level.clamp(0.0, self.height - margin);
            self.visible();
            if self.scroll == before {
                break;
            }
        }
    }

    /// Where in the source the text at the top of the view is, by row.
    pub fn top_position(&self) -> usize {
        let i = self.tops.partition_point(|top| *top <= self.scroll).saturating_sub(1);
        self.tree.rows[i.min(self.tree.rows.len() - 1)].range.end
    }

    /// Scroll to the text at the top of `from`.
    pub fn align_with(&mut self, from: &mut Editor) {
        let first = from.row_at_y(from.scroll);
        let past = from.scroll - from.tops[first];
        if past < 0.0 {
            // In the margin above the first row.
            self.scroll = from.scroll;
        } else if from.scroll + from.height >= from.content_height() - 1.0 {
            self.scroll = f32::MAX;
        } else {
            let row = &from.tree.rows[first].range;
            let within = f64::from(past / from.slots[first].height.max(1.0));
            let position = row.start as f64 + within * (row.len() + 1) as f64;
            for _ in 0..3 {
                let i = self.row_of(position as usize);
                self.ensure_after_floats(i);
                self.update_tops();
                let row = &self.tree.rows[i].range;
                let within = (position - row.start as f64) / (row.len() + 1) as f64;
                self.scroll = self.tops[i] + within.clamp(0.0, 1.0) as f32 * self.slots[i].height;
                self.visible();
            }
        }
        self.visible();
    }

    // ---- Mouse -------------------------------------------------------------

    /// Click or drag at a point on screen.
    pub fn point(&mut self, x: f32, y: f32, extend: bool) {
        let y = y + self.scroll;
        if !extend {
            if self.toggle_task_at(x, y) {
                return;
            }
            if self.select_picture_at(x, y) {
                return;
            }
        } else if let Some((at, _)) = self.picture_under(x, y)
            && self.selected_picture().is_some_and(|(chosen, _)| chosen == at)
        {
            // The mouse moving a little on a picture leaves it selected.
            return;
        }
        let head = self.position_at(x, y);
        self.select(if extend { self.anchor } else { head }, head);
    }

    /// Put the cursor at a point on screen, whatever is there.
    pub fn place(&mut self, x: f32, y: f32) {
        self.doc.seal();
        let head = self.position_at(x, y + self.scroll);
        self.select(head, head);
    }

    pub fn select_word_at(&mut self, x: f32, y: f32) {
        self.point(x, y, false);
        let text = self.text();
        let is_word = |c: char| c.is_alphanumeric() || c == '_' || c == '\'';
        let start = text[..self.head].rfind(|c| !is_word(c)).map_or(0, |i| {
            i + text[i..].chars().next().map_or(1, char::len_utf8)
        });
        let end = text[self.head..].find(|c| !is_word(c)).map_or(text.len(), |i| self.head + i);
        self.select(start, end);
    }

    pub fn select_row_at(&mut self, x: f32, y: f32) {
        self.point(x, y, false);
        let i = self.row_of(self.head);
        self.select(self.first_position(i), self.tree.rows[i].range.end);
    }

    fn toggle_task_at(&mut self, x: f32, y: f32) -> bool {
        let Some(i) = self.task_at(x, y) else { return false };
        let Some(Marker::Task(done, range)) = &self.tree.rows[i].marker else { return false };
        let edit = Edit::new(range.start + 1..range.start + 2, if *done { " " } else { "x" });
        self.doc.seal();
        self.doc.apply(Author::LOCAL, edit);
        self.reparse();
        true
    }

    // ---- Moving ------------------------------------------------------------

    pub fn go(&mut self, to: Move, extend: bool) {
        let selection = self.selection();
        let head = match to {
            Move::Left if !extend && !selection.is_empty() => selection.start,
            Move::Right if !extend && !selection.is_empty() => selection.end,
            _ => self.target(to),
        };
        // Read after moving, which may have just set it.
        let column = self.column;
        self.select(if extend { self.anchor } else { head }, head);
        if matches!(to, Move::Up | Move::Down | Move::PageUp | Move::PageDown) {
            self.column = column.or(self.column);
        }
        self.doc.seal();
        self.reveal_cursor();
    }

    fn target(&mut self, to: Move) -> usize {
        match to {
            Move::Left | Move::Right | Move::WordLeft | Move::WordRight => self.sideways(to),
            Move::Up => self.vertical(-1.0),
            Move::Down => self.vertical(1.0),
            Move::PageUp => self.vertical(-self.height * 0.85),
            Move::PageDown => self.vertical(self.height * 0.85),
            Move::DocStart => self.nearest_stop(0),
            Move::DocEnd => self.nearest_stop(self.text().len()),
            Move::LineStart | Move::LineEnd => {
                let Some((i, b, cursor)) = self.locate(self.head) else { return self.head };
                let layout = self.slots[i].layout.as_ref().unwrap();
                let text_box = &layout.boxes[b];
                let place = cursor.geometry(&text_box.layout, 1.0);
                let y = ((place.y0 + place.y1) / 2.0) as f32;
                let x = if to == Move::LineStart { -1.0 } else { 1e6 };
                let index = Cursor::from_point(&text_box.layout, x, y).index();
                self.tree.rows[i].range.start + text_box.shown.to_source(index) - layout.base
            }
        }
    }

    fn sideways(&mut self, to: Move) -> usize {
        let forward = matches!(to, Move::Right | Move::WordRight);
        let head = self.head;
        let Some((i, b, cursor)) = self.locate(head) else {
            return self.neighbour(self.row_of(head), forward);
        };
        let start = self.tree.rows[i].range.start;
        let slot = self.slots[i].layout.as_ref().unwrap();
        let text_box = &slot.boxes[b];
        let mut next = cursor;
        loop {
            let from = next.index();
            next = match to {
                Move::Left => next.previous_visual(&text_box.layout),
                Move::Right => next.next_visual(&text_box.layout),
                Move::WordLeft => next.previous_logical_word(&text_box.layout),
                _ => next.next_logical_word(&text_box.layout),
            };
            if next.index() == from {
                break;
            }
            // Skip steps that only cross hidden syntax.
            let position = start + text_box.shown.to_source(next.index()) - slot.base;
            let position = self.within(i, position);
            if position != head {
                return position;
            }
        }
        // Out of this box: the next cell, or the next row.
        let other = if forward { b + 1 } else { b.wrapping_sub(1) };
        if let Some(cell) = slot.boxes.get(other) {
            return start + if forward { cell.range.start } else { cell.range.end };
        }
        self.neighbour(i, forward)
    }

    /// Nearest end of the next row the cursor can rest in.
    fn neighbour(&self, i: usize, forward: bool) -> usize {
        if forward {
            (i + 1..self.tree.rows.len())
                .find(|r| self.is_stop(*r))
                .map_or(self.head, |r| self.first_position(r))
        } else {
            (0..i).rev().find(|r| self.is_stop(*r)).map_or(self.head, |r| self.last_position(r))
        }
    }

    /// Move by lines (`amount` of ±1) or by a distance.
    fn vertical(&mut self, amount: f32) -> usize {
        let from = self.cursor_rect();
        let x = *self.column.get_or_insert(from.x);
        let (step, down) = (4.0 * self.engine.scale, amount > 0.0);
        let mut y = if amount.abs() > 1.0 {
            from.y + from.h / 2.0 + amount
        } else if down {
            from.y + from.h + 1.0
        } else {
            from.y - 1.0
        };
        let original = self.head;
        let column = self.column;
        let mut result = original;
        while y > 0.0 && y < self.content_height() {
            let position = self.position_at(x, y);
            self.head = position;
            let to = self.cursor_rect();
            self.head = original;
            let moved = if down { to.y > from.y + 1.0 } else { to.y < from.y - 1.0 };
            if position != original && moved {
                result = position;
                break;
            }
            y += if down { step } else { -step };
        }
        self.column = column;
        if result == original {
            // Nothing further that way: finish at the very start or end.
            result = self.nearest_stop(if down { self.text().len() } else { 0 });
        }
        result
    }

    /// Scroll just enough to show the cursor.
    pub fn reveal_cursor(&mut self) {
        for _ in 0..3 {
            let cursor = self.cursor_rect();
            let margin = (self.engine.line_height() * 1.5).min(self.height / 4.0);
            let before = self.scroll;
            if cursor.y - margin < self.scroll {
                self.scroll = cursor.y - margin;
            } else if cursor.y + cursor.h + margin > self.scroll + self.height {
                self.scroll = cursor.y + cursor.h + margin - self.height;
            }
            self.visible();
            if (self.scroll - before).abs() < 1.0 {
                break;
            }
        }
        self.pan_to_cursor();
    }

    // ---- Editing -----------------------------------------------------------

    fn edit(&mut self, edits: Vec<Edit>, anchor: usize, head: usize) {
        match <[Edit; 1]>::try_from(edits) {
            Ok([edit]) => self.doc.apply(Author::LOCAL, edit),
            Err(edits) => self.doc.apply_all(Author::LOCAL, edits),
        }
        self.reparse();
        self.select(anchor, head);
        self.reveal_cursor();
    }

    pub fn replace(&mut self, range: Range<usize>, insert: &str) {
        let head = range.start + insert.len();
        self.edit(vec![Edit::new(range, insert)], head, head);
    }

    /// Replace each of these ranges, which must be in order, as one undo step.
    pub fn replace_all(&mut self, ranges: &[Range<usize>], insert: &str) {
        let Some(first) = ranges.first() else { return };
        let at = first.start;
        // Last first, so that earlier positions stay correct.
        let edits = ranges.iter().rev().map(|r| Edit::new(r.clone(), insert)).collect();
        self.doc.seal();
        self.doc.apply_all(Author::LOCAL, edits);
        self.doc.seal();
        self.reparse();
        self.unfold_at(at);
        let at = self.nearest_stop(at);
        self.select(at, at);
        self.reveal_cursor();
    }

    /// Apply edits made elsewhere in the text, given last first, as one undo
    /// step. The selection stays on the same text.
    pub fn amend(&mut self, edits: Vec<Edit>) {
        let moved = |p: usize| edits.iter().fold(p, |p, e| e.map(p, false));
        let (anchor, head) = (moved(self.anchor), moved(self.head));
        self.doc.seal();
        self.doc.apply_all(Author::LOCAL, edits);
        self.doc.seal();
        self.reparse();
        self.select(anchor, head);
    }

    /// Someone else's edits, as one step of their own. The cursor stays on the
    /// same text and the view does not move to it.
    pub fn apply_as(&mut self, author: Author, edits: &[Edit]) {
        let moved = |p: usize| edits.iter().fold(p, |p, e| e.map(p, false));
        let (anchor, head) = (moved(self.anchor), moved(self.head));
        self.doc.seal();
        self.doc.apply_all(author, edits.to_vec());
        self.doc.seal();
        self.reparse();
        self.select(anchor, head);
    }

    /// Take back `author`'s latest step, leaving everyone else's.
    pub fn undo_by(&mut self, author: Author) {
        if let Some(at) = self.doc.undo(author) {
            self.after_history(at);
        }
    }

    /// Add a picture's Markdown, apart from any word before it.
    pub fn insert_picture(&mut self, markdown: &str) {
        self.doc.seal();
        let before = self.text()[..self.selection().start].chars().next_back();
        let space = if before.is_some_and(|c| !c.is_whitespace()) { " " } else { "" };
        self.insert(&format!("{space}{markdown}"));
        self.doc.seal();
    }

    /// Paste, as its own undo step.
    pub fn paste(&mut self, text: &str) {
        self.doc.seal();
        let text = text.replace("\r\n", "\n");
        match self.tree.rows[self.row_of(self.head)].kind {
            // A line break would end the table.
            RowKind::Table { .. } => self.insert(text.trim_end().replace('\n', "<br>").as_str()),
            // And a title is one line.
            RowKind::Summary { .. } => self.insert(text.trim().replace('\n', " ").as_str()),
            _ => self.insert(&text),
        }
        self.doc.seal();
    }

    /// Enter: a new paragraph, list item, quote line or line of code.
    pub fn enter(&mut self) {
        self.doc.seal();
        if self.engine.source_mode {
            return self.insert("\n");
        }
        self.step_off_picture();
        if !self.selection().is_empty() {
            let selection = self.selection();
            self.erase(selection, "");
        }
        let i = self.row_of(self.head);
        let row = &self.tree.rows[i];
        // At the start of a heading, the new line goes above it.
        if matches!(row.kind, RowKind::Heading(_))
            && self.head == self.first_position(i)
            && self.head < self.last_position(i)
        {
            let (at, head) = (row.range.start, self.head + 2);
            return self.edit(vec![Edit::new(at..at, "\n\n")], head, head);
        }
        let (close, open) = self.split_styles();
        let split = |insert: String| format!("{close}{insert}{open}");
        let head = self.head;
        let row = &self.tree.rows[self.row_of(head)];
        let text = self.doc.text();
        let line_start = text[..head].rfind('\n').map_or(0, |i| i + 1);
        let quotes: String = {
            let line = &text[row.range.clone()];
            let end = line.find(|c: char| c != '>' && c != ' ').unwrap_or(line.len());
            line[..end].to_owned()
        };
        if self.leave_block(head) {
            return;
        }
        let row = &self.tree.rows[self.row_of(head)];
        let text = self.doc.text();
        match &row.kind {
            RowKind::Summary { .. } => {
                let i = self.row_of(head);
                self.enter_block(i);
            }
            RowKind::Table { .. } => {
                let next = self.vertical(1.0);
                self.select(next, next);
                self.reveal_cursor();
            }
            RowKind::Code { .. } => {
                // Keep the indentation of the line above.
                let line = &text[line_start..head];
                let indent = line.len() - line.trim_start_matches([' ', '\t', '>']).len();
                let insert = format!("\n{}", &line[..indent]);
                // Only the opening fence so far: give it a body and an end.
                let written = &text[row.range.clone()];
                let fence: String =
                    written.trim_start().chars().take_while(|c| *c == '`' || *c == '~').collect();
                if !self.engine.source_mode && fence.len() >= 3 && !written.contains('\n') {
                    let at = row.range.end;
                    let body = vec![Edit::new(at..at, format!("\n\n{fence}"))];
                    return self.edit(body, at + 1, at + 1);
                }
                self.insert(&insert);
            }
            RowKind::Raw => self.insert("\n"),
            _ if row.marker.is_some() => {
                let first = self.first_position(self.row_of(head));
                if row.range.end == first {
                    // Enter on an empty item ends the list.
                    return self.replace(row.range.start..first, "");
                }
                let prefix = &text[row.range.start..first];
                let next = match row.marker.as_ref().unwrap() {
                    Marker::Number(n) => {
                        prefix.replacen(&n.to_string(), &(n + 1).to_string(), 1)
                    }
                    Marker::Task(true, _) => prefix.replace("[x]", "[ ]").replace("[X]", "[ ]"),
                    _ => prefix.to_owned(),
                };
                let insert = split(format!("\n{next}"));
                self.replace(head..head, &insert);
            }
            _ if row.containers.contains(&Container::Quote) => {
                if row.range.end == self.first_position(self.row_of(head)) {
                    return self.replace(row.range.clone(), "");
                }
                let insert = split(format!("\n{}\n{quotes}", quotes.trim_end()));
                self.replace(head..head, &insert);
            }
            _ => {
                let insert = split("\n\n".into());
                self.replace(head..head, &insert);
            }
        }
    }

    /// Shift+Enter: a line break inside the same block.
    pub fn line_break(&mut self) {
        self.doc.seal();
        let row = &self.tree.rows[self.row_of(self.head)];
        let insert = match row.kind {
            _ if self.engine.source_mode => "\n",
            RowKind::Paragraph | RowKind::Table { .. } => "<br>",
            _ => return self.enter(),
        };
        self.insert(insert);
    }

    /// Tab: next cell, deeper list item, or spaces.
    pub fn tab(&mut self, back: bool) {
        let head = self.head;
        let i = self.row_of(head);
        let row = &self.tree.rows[i];
        if matches!(row.kind, RowKind::Table { .. }) {
            let cell = row.content.iter().rposition(|c| c.range.start <= head).unwrap_or(0);
            let next = if back { cell.checked_sub(1) } else { Some(cell + 1) };
            if let Some(content) = next.and_then(|n| row.content.get(n)) {
                self.select(content.range.start, content.range.end);
                self.reveal_cursor();
            } else if !back {
                self.add_row();
            }
            return;
        }
        if row.marker.is_none() || self.engine.source_mode {
            if !back {
                self.insert("    ");
            }
            return;
        }
        self.doc.seal();
        let start = row.range.start;
        // Nesting needs the width of the marker above, such as "- " or "10. ".
        let width = if matches!(row.marker, Some(Marker::Number(_))) { 3 } else { 2 };
        if back {
            let line = &self.text()[start..];
            let spaces = line.bytes().take_while(|b| *b == b' ').count().min(width);
            if spaces > 0 {
                let edit = Edit::new(start..start + spaces, "");
                self.edit(vec![edit], self.anchor - spaces, head - spaces);
            }
        } else {
            let edit = Edit::new(start..start, " ".repeat(width));
            self.edit(vec![edit], self.anchor + width, head + width);
        }
    }

    pub fn undo(&mut self) {
        if let Some(at) = self.doc.undo(Author::LOCAL) {
            self.after_history(at);
        }
    }

    pub fn redo(&mut self) {
        if let Some(at) = self.doc.redo(Author::LOCAL) {
            self.after_history(at);
        }
    }

    fn after_history(&mut self, at: usize) {
        self.reparse();
        self.unfold_at(at);
        let at = self.nearest_stop(at);
        self.select(at, at);
        self.reveal_cursor();
    }

    pub fn select_all(&mut self) {
        // Without opening a dropdown that happens to be at the end.
        (self.anchor, self.head, self.column) = (0, self.text().len(), None);
    }
}

fn fingerprint(text: &str, row: &Row) -> u64 {
    let mut hasher = DefaultHasher::new();
    text[row.range.clone()].hash(&mut hasher);
    row.containers.hash(&mut hasher);
    std::mem::discriminant(&row.kind).hash(&mut hasher);
    match &row.kind {
        RowKind::Blank { gap } => gap.hash(&mut hasher),
        RowKind::Heading(level) => level.hash(&mut hasher),
        RowKind::Summary { open } => open.hash(&mut hasher),
        _ => {}
    }
    if let Some(Marker::Number(n)) = row.marker {
        n.hash(&mut hasher);
    }
    // How it parsed can depend on link definitions elsewhere.
    for content in &row.content {
        (content.pieces.len(), content.elements.len()).hash(&mut hasher);
    }
    // The first heading has no space above it.
    (row.range.start == 0).hash(&mut hasher);
    hasher.finish()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A row whose top edge is exactly at the top of the view is not the start
    /// of the document.
    #[test]
    fn the_place_is_kept_at_the_edge_of_a_row() {
        let text = format!("## Part\n\n{}\n\n- a\n\n", "words ".repeat(70)).repeat(60);
        let editor = |width| {
            let images = Images::new(std::sync::Arc::new(|| {}));
            let mut e = Editor::new(text.clone(), Engine::new(1.0), images);
            e.resize(width, 600.0);
            e
        };
        for part in [20, 40] {
            let row = part * 6;
            let mut e = editor(900.0);
            let mut beside = editor(400.0);
            for _ in 0..3 {
                e.update_tops();
                e.scroll = e.tops[row];
                e.visible();
            }
            e.scroll = e.tops[row];
            beside.align_with(&mut e);
            let near = |e: &mut Editor| e.row_at_y(e.scroll + 1.0).abs_diff(row) <= 1;
            assert!(near(&mut beside), "beside, row {row}");
            e.scroll = e.tops[row];
            e.resize(500.0, 600.0);
            e.visible();
            assert!(near(&mut e), "resized, row {row}");
        }
    }
}
