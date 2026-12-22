//! The marks that say which text a comment is about.

use std::collections::HashSet;
use std::ops::Range;

use markdown_core::Edit;
use markdown_core::parse::Row;
use markdown_core::tags;

use super::Editor;
use super::format::{Steps, body, trimmed, word_at};
use super::style::{nesting, tagged, takes_style};
use crate::comments::id_of;

/// One marked stretch. A comment over several paragraphs has one in each.
#[derive(Clone, Debug, PartialEq)]
pub struct Mark {
    pub id: u32,
    /// The text between the tags.
    pub inner: Range<usize>,
}

impl Editor {
    /// Every mark in the document, in order.
    pub fn comment_marks(&self) -> Vec<Mark> {
        let text = self.text();
        if !text.contains("<cm") {
            return vec![];
        }
        let mut found = vec![];
        for content in self.parsed().iter().flat_map(|row| &row.content) {
            for tag in tagged(text, content, "cm") {
                if let Some(id) = id_of(tags::opening(&text[tag.open.clone()]).1) {
                    found.push(Mark { id, inner: tag.inner() });
                }
            }
        }
        found.sort_by_key(|m| (m.inner.start, std::cmp::Reverse(m.inner.end)));
        found
    }

    pub fn comment_ids(&self) -> HashSet<u32> {
        self.comment_marks().into_iter().map(|m| m.id).collect()
    }

    /// What a new comment would be about: the selection, or the word at the
    /// cursor. `None` where nothing can be marked, such as in code.
    pub fn commentable(&self) -> Option<Range<usize>> {
        let selection = self.selection();
        let range = if selection.is_empty() {
            word_at(self.text(), selection.start)?
        } else {
            selection
        };
        let rows = self.parsed();
        (!self.spans(&rows, &range).is_empty()).then_some(range)
    }

    /// The part of `range` in each paragraph, heading or cell it touches.
    fn spans(&self, rows: &[Row], range: &Range<usize>) -> Vec<Range<usize>> {
        let text = self.text();
        let mut spans = vec![];
        for row in rows.iter().filter(|r| takes_style(r)) {
            for content in &row.content {
                let body = body(content);
                let span = range.start.max(body.start)..range.end.min(body.end);
                if span.start >= span.end {
                    continue;
                }
                let span = trimmed(text, span);
                if !span.is_empty() {
                    spans.push(nesting(text, content, span));
                }
            }
        }
        spans
    }

    /// Mark `range` as what comment `id` is about. Returns false if it cannot be.
    pub fn mark_comment(&mut self, id: u32, range: Range<usize>) -> bool {
        let steps: Steps = self
            .comment_edits(id, range)
            .into_iter()
            // Only the opening tag pushes the selection along.
            .map(|edit| {
                let opening = edit.insert.starts_with("<cm");
                (edit, opening)
            })
            .collect();
        let marked = !steps.is_empty();
        self.make(steps);
        marked
    }

    /// The edits that mark `range`, last first so that each leaves the places
    /// of those after it alone.
    pub fn comment_edits(&self, id: u32, range: Range<usize>) -> Vec<Edit> {
        let rows = self.parsed();
        let mut spans = self.spans(&rows, &range);
        spans.sort_by_key(|span| std::cmp::Reverse(span.start));
        spans
            .into_iter()
            .flat_map(|span| {
                [
                    Edit::new(span.end..span.end, "</cm>"),
                    Edit::new(span.start..span.start, format!("<cm id={id}>")),
                ]
            })
            .collect()
    }

    /// Take comment `id`'s marks off the text, as one step that can be undone.
    pub fn unmark_comment(&mut self, id: u32) {
        let text = self.text();
        let mut steps: Steps = vec![];
        for content in self.parsed().iter().flat_map(|row| &row.content) {
            for tag in tagged(text, content, "cm") {
                if id_of(tags::opening(&text[tag.open.clone()]).1) == Some(id) {
                    steps.push((Edit::new(tag.close, ""), false));
                    steps.push((Edit::new(tag.open, ""), false));
                }
            }
        }
        self.make(steps);
    }
}
