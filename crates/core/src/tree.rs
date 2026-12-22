//! Keeps a document's rows up to date without parsing all of it on every key.
//!
//! Markdown blocks end at a blank line followed by ordinary text at the left
//! margin: whatever came before, parsing starts afresh there. So after an edit
//! it is enough to parse from one such row above it to the next one below.

use std::ops::Range;

use crate::document::Change;
use crate::parse::{self, Marker, Row, RowKind};

/// Which rows an update replaced.
#[derive(Clone, Debug, PartialEq)]
pub struct Splice {
    pub old: Range<usize>,
    pub new: Range<usize>,
}

pub struct Tree {
    pub rows: Vec<Row>,
    source: bool,
    /// The text may hold link definitions, which affect links anywhere.
    references: bool,
}

impl Tree {
    /// `source` gives one plain row per line instead of parsing Markdown.
    pub fn new(text: &str, source: bool) -> Self {
        let rows = if source { parse::parse_source(text) } else { parse::parse(text) };
        Self { rows, source, references: may_have_references(text) }
    }

    /// Bring the rows up to date with `text`, which differs from the text they
    /// were made from only by `change`.
    pub fn update(&mut self, text: &str, change: &Change) -> Splice {
        let references = may_have_references(text);
        let anywhere = references || self.references || text.starts_with("---");
        self.references = references;
        if (self.source || !anywhere)
            && let Some(splice) = self.update_part(text, change)
        {
            return splice;
        }
        let old = 0..self.rows.len();
        self.rows = if self.source { parse::parse_source(text) } else { parse::parse(text) };
        Splice { old, new: 0..self.rows.len() }
    }

    fn update_part(&mut self, text: &str, change: &Change) -> Option<Splice> {
        let moved = |p: usize| p - change.old_end + change.new_end;
        let above = self.rows.partition_point(|r| r.range.end < change.start);
        let first = if self.source {
            above
        } else {
            (0..above).rev().find(|i| self.is_fresh_start(&self.rows, *i)).unwrap_or(0)
        };
        let from = self.rows[first].range.start;

        let mut below = self.rows.partition_point(|r| r.range.start < change.old_end).max(first + 1);
        for attempt in 0..4 {
            let last = (below..self.rows.len()).find(|i| self.is_fresh_start(&self.rows, *i));
            let to = last.map_or(text.len(), |i| moved(self.rows[i].range.end));
            let part = &text[from..to];
            let mut rows = if self.source { parse::parse_source(part) } else { parse::parse(part) };
            rows.iter_mut().for_each(|r| shift(r, |p| p + from));

            let Some(last) = last else {
                let new = first..first + rows.len();
                let old = first..self.rows.len();
                self.rows.splice(old.clone(), rows);
                return Some(Splice { old, new });
            };
            // The old rows from `last` on still hold if the parser arrives
            // there with every earlier block closed.
            let start = moved(self.rows[last].range.start);
            let same = rows.partition_point(|r| r.range.start < start);
            let arrives = rows.get(same).is_some_and(|r| r.range.start == start);
            if arrives && self.is_fresh_start(&rows, same) {
                rows.truncate(same);
                if change.old_end != change.new_end {
                    self.rows[last..].iter_mut().for_each(|r| shift(r, moved));
                }
                let new = first..first + rows.len();
                self.rows.splice(first..last, rows);
                return Some(Splice { old: first..last, new });
            }
            // Perhaps a code block or comment was opened: look further on.
            below = last + (8 << (2 * attempt));
        }
        None
    }

    fn is_fresh_start(&self, rows: &[Row], i: usize) -> bool {
        if self.source {
            return true;
        }
        let row = &rows[i];
        i > 0
            && row.containers.is_empty()
            && matches!(row.kind, RowKind::Paragraph | RowKind::Heading(_))
            && rows[i - 1].containers.is_empty()
            && matches!(rows[i - 1].kind, RowKind::Blank { .. })
    }
}

/// `[name]: address` lines. Errs on the side of yes.
fn may_have_references(text: &str) -> bool {
    text.contains("]:")
}

fn shift(row: &mut Row, to: impl Fn(usize) -> usize) {
    let shift = |r: &mut Range<usize>| *r = to(r.start)..to(r.end);
    shift(&mut row.range);
    if let Some(Marker::Task(_, range)) = &mut row.marker {
        shift(range);
    }
    for content in &mut row.content {
        shift(&mut content.range);
        content.elements.iter_mut().for_each(shift);
        content.pieces.iter_mut().for_each(|p| shift(&mut p.range));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Author, Document, Edit};

    /// Random edits to random documents: updating must give exactly what
    /// parsing from scratch gives, and report exactly which rows changed.
    #[test]
    fn updating_matches_parsing_from_scratch() {
        let bits = [
            "*", "**", "`", "```\n", "\n", "\n\n", "\n\n", "> ", "- ", "1. ", "# ", "|", "---\n",
            "[a]", "]: b", "](c)", "<c red>", "</c>", "<img src=a>", "<details>\n<summary>t</summary>\n\n", "</details>\n", "a", "é", "word ", "    ",
            "&amp;", "[ ] ", "\r\n", "\t", "=", "<!--", "-->", "<div>\n", "| a | b |\n|---|---|\n",
            "\n\ntext\n\n", "\n\ntext\n\n", "\n\n# head\n\n", "\n\ntext\n\n", "~~~\n", "...\n",
        ];
        let mut seed = 11u64;
        let mut random = |n: usize| {
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            (seed >> 33) as usize % n
        };
        let mut partial = 0;
        for round in 0..6_000 {
            let text: String = (0..40).map(|_| bits[random(bits.len())]).collect();
            let source = round % 5 == 0;
            let mut doc = Document::new(text);
            let mut tree = Tree::new(doc.text(), source);
            for _ in 0..6 {
                // Several edits between updates, as pasting or undoing makes.
                for _ in 0..1 + random(2) {
                    let text = doc.text();
                    let boundary = |mut p: usize| {
                        while !text.is_char_boundary(p) {
                            p -= 1;
                        }
                        p
                    };
                    let start = boundary(random(text.len() + 1));
                    let end = boundary((start + random(12) * random(2)).min(text.len()));
                    let insert = if random(3) == 0 { "" } else { bits[random(bits.len())] };
                    if random(8) == 0 && doc.undo(Author::LOCAL).is_some() {
                        continue;
                    }
                    doc.apply(Author::LOCAL, Edit::new(start.min(end)..end, insert));
                }
                let before = tree.rows.clone();
                let change = doc.take_change().unwrap();
                let splice = tree.update(doc.text(), &change);
                let fresh = Tree::new(doc.text(), source);
                assert_eq!(tree.rows, fresh.rows, "{:?} after {change:?}", doc.text());

                let kept = (before.len() - splice.old.len(), tree.rows.len() - splice.new.len());
                assert_eq!(kept.0, kept.1);
                assert_eq!(before[..splice.old.start], tree.rows[..splice.new.start]);
                partial += usize::from(splice.old.len() < before.len());
            }
        }
        assert!(partial > 10_000, "only {partial} updates were partial");
    }

    #[test]
    fn two_dividers_are_not_metadata() {
        let kinds = |text| Tree::new(text, false).rows.into_iter().map(|r| r.kind).collect::<Vec<_>>();
        assert_eq!(kinds("a\n\n---\nb\n\n---")[2..4], [RowKind::Rule, RowKind::Paragraph]);
        assert_eq!(kinds("---\ntitle: x\n---\n# b"), [RowKind::Raw, RowKind::Heading(1)]);
        assert_eq!(kinds("---\n\nb\n\n---")[0], RowKind::Rule);
        assert_eq!(kinds("---\nunclosed")[0], RowKind::Rule);
    }
}
