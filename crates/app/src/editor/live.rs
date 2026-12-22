//! Editing the page while the characters that style it stay hidden: what is
//! typed, deleted, split or copied must not leave half of a pair behind.

use std::ops::Range;

use markdown_core::Edit;
use markdown_core::parse::{Content, Marker, PieceKind, Row, RowKind};
use markdown_core::view;

use super::{Editor, Move};

/// A space typed at the end of a styled word was put after its closing
/// characters. More words bring them along.
#[derive(Clone, Copy)]
pub(super) struct Outside {
    closers: (usize, usize),
    head: usize,
    revision: u64,
}

/// Where the parts of an element that can be seen start and end.
fn seen(content: &Content, element: &Range<usize>) -> Option<Range<usize>> {
    let mut parts = content.pieces.iter().filter(|p| {
        let visible = match &p.kind {
            PieceKind::Text(_) | PieceKind::Image(..) => true,
            PieceKind::Replaced(shown, _) => !shown.is_empty(),
            _ => false,
        };
        visible && element.start <= p.range.start && p.range.end <= element.end
    });
    let first = parts.next()?.range.clone();
    Some(parts.fold(first, |all, p| all.start..p.range.end))
}

impl Editor {
    fn contents(&self, range: &Range<usize>) -> impl Iterator<Item = &Content> {
        let (first, last) = (self.row_of(range.start), self.row_of(range.end));
        self.tree.rows[first..=last].iter().flat_map(|r| &r.content)
    }

    /// Where the cursor may be in row `i`, kept out of the block's own syntax.
    pub(super) fn within(&self, i: usize, position: usize) -> usize {
        if self.engine.source_mode || matches!(self.tree.rows[i].kind, RowKind::Table { .. }) {
            return position;
        }
        let first = self.first_position(i);
        position.clamp(first, self.last_position(i).max(first))
    }

    /// The parts of `range` to remove so that every pair of styling characters
    /// stays whole or goes altogether. When something is to be typed in its
    /// place, a style whose words are all chosen is kept for the new ones.
    fn removal(&self, range: Range<usize>, replacing: bool) -> Vec<Range<usize>> {
        let mut range = range;
        loop {
            let before = range.clone();
            for content in self.contents(&before) {
                for element in &content.elements {
                    let Some(words) = seen(content, element) else { continue };
                    let all = range.start <= words.start && words.end <= range.end;
                    let exactly = range == words;
                    let touches = element.start < range.end && range.start < element.end;
                    if touches && all && !(replacing && exactly) {
                        range = range.start.min(element.start)..range.end.max(element.end);
                    }
                }
            }
            if range == before {
                break;
            }
        }
        let mut kept = vec![];
        for content in self.contents(&range) {
            for piece in &content.pieces {
                let PieceKind::Syntax(Some(i)) = piece.kind else { continue };
                let element = &content.elements[i];
                let whole = range.start <= element.start && element.end <= range.end;
                if !whole && piece.range.start < range.end && range.start < piece.range.end {
                    kept.push(piece.range.clone());
                }
            }
        }
        kept.sort_by_key(|r| r.start);
        let mut out = vec![];
        let mut at = range.start;
        for keep in kept {
            if at < keep.start {
                out.push(at..keep.start.min(range.end));
            }
            at = at.max(keep.end);
        }
        if at < range.end {
            out.push(at..range.end);
        }
        out
    }

    /// Remove `range` as it is seen, putting `insert` in its place.
    pub(super) fn erase(&mut self, range: Range<usize>, insert: &str) {
        if self.engine.source_mode {
            return self.replace(range, insert);
        }
        let parts = self.removal(range.clone(), !insert.is_empty());
        let at = parts.first().map_or(range.start, |r| r.start);
        let mut parts = parts.into_iter();
        let first = parts.next().unwrap_or(at..at);
        // Last first, so that earlier positions stay correct.
        let mut edits: Vec<Edit> = parts.rev().map(|r| Edit::new(r, "")).collect();
        edits.push(Edit::new(first, insert));
        let head = at + insert.len();
        self.edit(edits, head, head);
    }

    /// Past any closing characters that start at `position`.
    fn after_closers(&self, position: usize) -> usize {
        let mut at = position;
        for content in self.contents(&(position..position)) {
            for piece in &content.pieces {
                if let PieceKind::Syntax(Some(i)) = piece.kind
                    && piece.range.start == at
                    && piece.range.start > content.elements[i].start
                {
                    at = piece.range.end;
                }
            }
        }
        at
    }

    /// Type at the cursor, or over the selection.
    pub fn insert(&mut self, text: &str) {
        self.step_off_picture();
        let selection = self.selection();
        if self.engine.source_mode {
            return self.replace(selection, text);
        }
        if !selection.is_empty() {
            return self.erase(selection, text);
        }
        let head = self.head;
        let space = !text.is_empty() && text.chars().all(|c| c == ' ');
        let held = self.outside.take();
        if let Some(held) = held.filter(|h| h.head == head && h.revision == self.doc.revision()) {
            let (at, length) = held.closers;
            if space {
                self.replace(head..head, text);
                self.outside = Some(Outside { head: self.head, revision: self.doc.revision(), ..held });
                return;
            }
            let closers = self.text()[at..at + length].to_owned();
            let edits = vec![
                Edit::new(head..head, format!("{text}{closers}")),
                Edit::new(at..at + length, ""),
            ];
            let end = head - length + text.len();
            return self.edit(edits, end, end);
        }
        if space {
            let past = self.after_closers(head);
            if past > head {
                self.replace(past..past, text);
                let held = Outside {
                    closers: (head, past - head),
                    head: self.head,
                    revision: self.doc.revision(),
                };
                self.outside = Some(held);
                return;
            }
        }
        if !self.pending.is_empty() && !space {
            let marks = std::mem::take(&mut self.pending);
            let open: String = marks.concat();
            let close: String = marks.iter().rev().copied().collect();
            let end = head + open.len() + text.len();
            let insert = format!("{open}{text}{close}");
            return self.edit(vec![Edit::new(head..head, insert)], end, end);
        }
        // A rule is a line of its own: typing beside it starts another.
        let row = &self.tree.rows[self.row_of(head)];
        if row.kind == RowKind::Rule {
            let at = row.range.end;
            let insert = format!("\n\n{text}");
            return self.replace(at..at, &insert);
        }
        self.replace(selection, text);
    }

    /// Typing with a picture selected goes after it, and leaves it there.
    /// Only Delete, Backspace and Cut take it away.
    pub(super) fn step_off_picture(&mut self) {
        if self.selected_picture().is_some() {
            let end = self.selection().end;
            self.select(end, end);
        }
    }

    /// Delete what is seen before or after the cursor.
    pub fn delete(&mut self, to: Move) {
        if !self.selection().is_empty() {
            self.doc.seal();
            let selection = self.selection();
            return self.erase(selection, "");
        }
        let head = self.head;
        let i = self.row_of(head);
        let row = &self.tree.rows[i];
        let source = self.engine.source_mode;
        let back = matches!(to, Move::Left | Move::WordLeft);
        if !source {
            // A picture goes as one thing.
            let picture = row.content.iter().flat_map(|c| c.pieces.iter().map(move |p| (c, p)))
                .filter_map(|(c, p)| match p.kind {
                    PieceKind::Image(element, _) => Some(c.elements[element].clone()),
                    _ => None,
                })
                .find(|e| if back { e.end == head } else { e.start == head });
            if let Some(picture) = picture {
                return self.replace(picture, "");
            }
        }
        if back && !source {
            let first = self.first_position(i);
            if head == first {
                match &row.kind {
                    RowKind::Summary { .. } => return self.delete_block(i),
                    RowKind::Heading(_) => return self.format(super::Format::Heading(0)),
                    RowKind::Code { .. } | RowKind::Rule => {
                        let empty = self.last_position(i) == first;
                        if empty || row.kind == RowKind::Rule {
                            let range = row.range.clone();
                            return self.replace(range, "");
                        }
                        return self.go(Move::Left, false);
                    }
                    _ if first > row.range.start && row.content.len() == 1 => {
                        // At the start of a list item or quote: remove its prefix.
                        let start = row.range.start;
                        return self.replace(start..first, "");
                    }
                    _ => {}
                }
            }
        }
        let target = self.target(to);
        // A table's structure is not editable by backspacing out of a cell.
        let cell = |p: usize| {
            let row = &self.tree.rows[self.row_of(p)];
            let table = matches!(row.kind, RowKind::Table { .. });
            table.then(|| {
                row.content.iter().position(|c| c.range.start <= p && p <= c.range.end)
                    .map(|c| (row.range.start, c))
            })
        };
        if cell(head) != cell(target) {
            return;
        }
        if self.crosses_block(head, target) {
            return self.delete_at_edge(i, target);
        }
        let other = self.row_of(target);
        if !source && other != i {
            // Text is never run into a block of code, or a rule.
            let blocked = |r: &Row| matches!(r.kind, RowKind::Code { .. } | RowKind::Rule);
            let row = &self.tree.rows[i];
            if blocked(&self.tree.rows[other]) || blocked(row) {
                return self.go(to, false);
            }
        }
        self.erase(head.min(target)..head.max(target), "");
    }

    /// Before a new line: step outside styles at their edges, and say what has
    /// to close and reopen around it inside one.
    pub(super) fn split_styles(&mut self) -> (String, String) {
        let (mut close, mut open) = (String::new(), String::new());
        if self.engine.source_mode {
            return (close, open);
        }
        let row = &self.tree.rows[self.row_of(self.head)];
        if matches!(row.kind, RowKind::Code { .. }) {
            return (close, open);
        }
        let mut head = self.head;
        let text = self.doc.text();
        for content in &row.content {
            let mut around: Vec<usize> = (0..content.elements.len()).collect();
            around.sort_by_key(|i| content.elements[*i].len());
            for i in around {
                let element = &content.elements[i];
                if head < element.start || head > element.end {
                    continue;
                }
                let Some(words) = seen(content, element) else { continue };
                if head <= words.start {
                    head = element.start;
                } else if head >= words.end {
                    head = element.end;
                } else {
                    for piece in &content.pieces {
                        if piece.kind == PieceKind::Syntax(Some(i)) {
                            let written = &text[piece.range.clone()];
                            if piece.range.start == element.start {
                                open.insert_str(0, written);
                            } else {
                                close.push_str(written);
                            }
                        }
                    }
                }
            }
        }
        self.select(head, head);
        (close, open)
    }

    /// The selection with the styling characters of whatever it wholly holds.
    pub fn source_selection(&self) -> Range<usize> {
        let mut range = self.selection();
        if self.engine.source_mode || range.is_empty() {
            return range;
        }
        for content in self.contents(&range.clone()) {
            for element in &content.elements {
                if let Some(words) = seen(content, element)
                    && range.start <= words.start
                    && words.end <= range.end
                {
                    range = range.start.min(element.start)..range.end.max(element.end);
                }
            }
        }
        range
    }

    /// The selected text as the page shows it.
    pub fn shown_selection(&self) -> String {
        let selection = self.selection();
        if self.engine.source_mode || selection.is_empty() {
            return self.text()[selection].to_owned();
        }
        let (first, last) = (self.row_of(selection.start), self.row_of(selection.end));
        let mut lines: Vec<String> = vec![];
        for row in &self.tree.rows[first..=last] {
            if row.kind == RowKind::DetailsEnd {
                continue;
            }
            let cells: Vec<String> = row
                .content
                .iter()
                .filter(|c| c.range.start <= selection.end && c.range.end >= selection.start)
                .map(|content| {
                    let shown = view::show(self.text(), content, None);
                    let from = shown.to_shown(selection.start.max(content.range.start));
                    let to = shown.to_shown(selection.end.min(content.range.end));
                    shown.text[from..to.max(from)].replace('\u{FFFC}', "")
                })
                .collect();
            let marker = match row.marker {
                _ if first == last => String::new(),
                Some(Marker::Bullet) => "- ".into(),
                Some(Marker::Number(n)) => format!("{n}. "),
                Some(Marker::Task(done, _)) => format!("- [{}] ", if done { "x" } else { " " }),
                None => String::new(),
            };
            lines.push(marker + &cells.join("\t"));
        }
        lines.join("\n")
    }
}
