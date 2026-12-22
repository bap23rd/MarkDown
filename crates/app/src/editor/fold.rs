//! Blocks that fold away under a title: `<details>`.
//!
//! Which are open is how this view is being read, not part of the document, so
//! folding one changes no text.

use markdown_core::Edit;
use markdown_core::parse::{PieceKind, RowKind};

use super::Editor;

impl Editor {
    /// Match each title with its end and hide what is folded away. Called
    /// whenever rows change or a block is opened or closed.
    pub(super) fn refold(&mut self) {
        let rows = &self.tree.rows;
        let mut open: Vec<usize> = vec![];
        self.folds.clear();
        if !self.engine.source_mode {
            for (i, row) in rows.iter().enumerate() {
                match row.kind {
                    RowKind::Summary { .. } => open.push(i),
                    RowKind::DetailsEnd => {
                        if let Some(start) = open.pop() {
                            self.folds.push((start, i));
                        }
                    }
                    _ => {}
                }
            }
        }
        let mut shape = vec![(false, 0u8, false); rows.len()];
        for &(start, end) in &self.folds {
            shape[start].2 = true;
            let shut = !self.is_open(start);
            for part in &mut shape[start + 1..=end] {
                part.0 |= shut;
                part.1 = part.1.saturating_add(1);
            }
        }
        let width = self.column_width();
        for (i, (hidden, depth, paired)) in shape.into_iter().enumerate() {
            let slot = &mut self.slots[i];
            (slot.depth, slot.paired) = (depth, paired);
            if slot.hidden == hidden {
                continue;
            }
            slot.hidden = hidden;
            slot.layout = None;
            slot.height =
                if hidden { 0.0 } else { self.engine.estimate(&self.tree.rows[i], width) };
            self.tops_stale = true;
        }
    }

    fn is_open(&self, i: usize) -> bool {
        let asked = matches!(self.tree.rows[i].kind, RowKind::Summary { open: true });
        self.slots[i].fold.unwrap_or(asked)
    }

    /// How many blocks row `i` is inside, and for a title that has an end,
    /// whether it is open.
    pub fn folding(&self, i: usize) -> (u8, Option<bool>) {
        let slot = &self.slots[i];
        (slot.depth, slot.paired.then(|| self.is_open(i)))
    }

    /// Open whatever hides `position`, so that the cursor is never out of sight.
    pub(super) fn unfold_at(&mut self, position: usize) {
        let i = self.row_of(position);
        if !self.slots.get(i).is_some_and(|s| s.hidden) {
            return;
        }
        for &(start, end) in &self.folds {
            if start < i && i <= end {
                self.slots[start].fold = Some(true);
            }
        }
        self.refold();
    }

    /// Open or close the block whose title is row `i`.
    pub fn toggle_fold(&mut self, i: usize) {
        let shut = self.is_open(i);
        let inside = self.row_of(self.head);
        if shut && self.folds.iter().any(|&(s, e)| s == i && s < inside && inside <= e) {
            // Bring the cursor out to the title first.
            let at = self.last_position(i);
            self.select(at, at);
        }
        self.slots[i].fold = Some(!shut);
        self.refold();
    }

    /// The title whose triangle is under a point in document pixels.
    pub fn triangle_at(&mut self, x: f32, y: f32) -> Option<usize> {
        let i = self.row_at_y(y);
        if !self.slots[i].paired || self.slots[i].hidden {
            return None;
        }
        let layout = self.slots[i].layout.as_ref()?;
        let left = self.column_left() + layout.indent;
        let top = self.tops[i] + layout.boxes.first().map_or(0.0, |b| b.y);
        let size = 20.0 * self.engine.scale;
        let line = self.engine.line_height();
        (x >= left && x < left + size && y >= top && y < top + line).then_some(i)
    }

    /// Would removing the text between these take away part of a block's
    /// tags?
    pub(super) fn crosses_block(&self, a: usize, b: usize) -> bool {
        let (first, last) = (self.row_of(a.min(b)), self.row_of(a.max(b)));
        first != last
            && !self.engine.source_mode
            && self.tree.rows[first..=last]
                .iter()
                .any(|r| matches!(r.kind, RowKind::Summary { .. } | RowKind::DetailsEnd))
    }

    /// Deleting towards a block's edge takes an empty line with it, and
    /// otherwise only moves.
    pub(super) fn delete_at_edge(&mut self, i: usize, target: usize) {
        let row = &self.tree.rows[i];
        let empty = self.first_position(i) >= row.range.end;
        if empty && target < row.range.start {
            let above = (0..i).rev().find(|r| self.tree.rows[*r].kind != RowKind::Blank { gap: true });
            if let Some(above) = above {
                let range = self.tree.rows[above].range.end..row.range.end;
                return self.edit(vec![Edit::new(range, "")], target, target);
            }
        }
        self.select(target, target);
        self.reveal_cursor();
    }

    /// Backspace at the start of a title removes a block with nothing in it.
    pub(super) fn delete_block(&mut self, i: usize) {
        let Some(&(_, end)) = self.folds.iter().find(|f| f.0 == i) else { return };
        let title = self.tree.rows[i].content[0]
            .pieces
            .iter()
            .any(|p| matches!(p.kind, PieceKind::Text(_)) && !p.range.is_empty());
        let empty = self.tree.rows[i + 1..end]
            .iter()
            .all(|r| matches!(r.kind, RowKind::Blank { .. }));
        if !title && empty {
            let range = self.tree.rows[i].range.start..self.tree.rows[end].range.end;
            let at = range.start;
            self.edit(vec![Edit::new(range, "")], at, at);
        }
    }

    /// Enter on an empty last line of a block carries on after it.
    pub(super) fn leave_block(&mut self, head: usize) -> bool {
        let i = self.row_of(head);
        let row = &self.tree.rows[i];
        if self.first_position(i) < row.range.end {
            return false;
        }
        let Some(&(start, end)) = self.folds.iter().rev().find(|f| f.0 < i && i < f.1) else {
            return false;
        };
        let after = |r: &markdown_core::parse::Row| r.kind == RowKind::Blank { gap: true };
        if !self.tree.rows[i + 1..end].iter().all(after) {
            return false;
        }
        let (from, to) = (row.range.start, self.tree.rows[end].range.start);
        let mut finish = self.tree.rows[end].range.end;
        // The empty line goes, unless it is all the block holds.
        let others = self.tree.rows[start + 1..i].iter().any(|r| !after(r));
        let removed = if others { to - from } else { 0 };
        let mut edits = vec![];
        // Somewhere to go: an empty line already there, or a new one.
        let next = (end + 1..self.tree.rows.len()).find(|r| !after(&self.tree.rows[*r]));
        let there = next.filter(|n| self.first_position(*n) >= self.tree.rows[*n].range.end);
        let at = match there {
            Some(n) => self.tree.rows[n].range.start - removed,
            None => {
                edits.push(Edit::new(finish..finish, "\n\n"));
                finish += 2;
                finish - removed
            }
        };
        if removed > 0 {
            edits.push(Edit::new(from..to, ""));
        }
        self.edit(edits, at, at);
        true
    }

    /// Enter at a title goes into its block.
    pub(super) fn enter_block(&mut self, i: usize) {
        if self.slots[i].paired && !self.is_open(i) {
            self.toggle_fold(i);
        }
        let end = self.folds.iter().find(|f| f.0 == i).map_or(self.tree.rows.len(), |f| f.1);
        match (i + 1..end).find(|r| self.is_stop(*r)) {
            Some(next) => {
                let at = self.first_position(next);
                self.select(at, at);
                self.reveal_cursor();
            }
            // Nothing inside yet: make room.
            None => {
                let row = &self.tree.rows[i];
                let written = &self.text()[row.range.clone()];
                let lead = written.len() - written.trim_start_matches(['>', ' ']).len();
                let quote = written[..lead].to_owned();
                let end = row.range.end;
                let insert = format!("\n{}\n{quote}", quote.trim_end());
                let at = end + insert.len();
                self.edit(vec![Edit::new(end..end, insert)], at, at);
            }
        }
    }
}
