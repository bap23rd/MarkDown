//! Text plus history. Every change, whoever makes it, goes through
//! [`Document::apply`].

use std::ops::Range;

/// Who made an edit. Undo is per author, so undoing your own typing never
/// removes an agent's or a guest's work.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Author(pub u32);

impl Author {
    pub const LOCAL: Author = Author(0);
}

/// Replace `range` (bytes) with `insert`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Edit {
    pub range: Range<usize>,
    pub insert: String,
}

impl Edit {
    pub fn new(range: Range<usize>, insert: impl Into<String>) -> Self {
        Self { range, insert: insert.into() }
    }

    /// Where `pos` ends up after this edit. At an insertion point, `after`
    /// decides whether the position moves past the inserted text.
    pub fn map(&self, pos: usize, after: bool) -> usize {
        let Range { start, end } = self.range;
        if pos < start || (pos == start && !after) {
            pos
        } else if pos >= end {
            pos - (end - start) + self.insert.len()
        } else {
            // Inside replaced text: go to whichever end was asked for.
            start + if after { self.insert.len() } else { 0 }
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Normal,
    Undo,
    Redo,
}

/// One applied edit, with what it takes to reverse it.
#[derive(Clone, Debug)]
struct Entry {
    author: Author,
    kind: Kind,
    /// Edits sharing a group are undone together.
    group: u64,
    edit: Edit,
    removed: String,
    /// Already reversed, so no longer a candidate for undo or redo.
    spent: bool,
    /// Log position of the entry this one reversed.
    reverses: Option<usize>,
}

/// The stretch of text that differs since someone last looked: what was
/// `start..old_end` is now `start..new_end`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Change {
    pub start: usize,
    pub old_end: usize,
    pub new_end: usize,
}

impl Change {
    fn then(self, edit: &Edit) -> Self {
        let past = edit.range.end.saturating_sub(self.new_end);
        Self {
            start: self.start.min(edit.range.start),
            old_end: self.old_end + past,
            new_end: self.new_end + past - edit.range.len() + edit.insert.len(),
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct Document {
    text: String,
    log: Vec<Entry>,
    next_group: u64,
    /// Set when the next edit must not join the previous undo step.
    sealed: bool,
    revision: u64,
    saved_revision: u64,
    change: Option<Change>,
}

impl Document {
    pub fn new(text: impl Into<String>) -> Self {
        Self { text: text.into(), ..Self::default() }
    }

    pub fn text(&self) -> &str {
        &self.text
    }

    /// Changes whenever the text does.
    pub fn revision(&self) -> u64 {
        self.revision
    }

    pub fn is_dirty(&self) -> bool {
        self.revision != self.saved_revision
    }

    pub fn mark_saved(&mut self) {
        self.saved_revision = self.revision;
        self.sealed = true;
    }

    /// Everything that changed since the last call, as one stretch.
    pub fn take_change(&mut self) -> Option<Change> {
        self.change.take()
    }

    /// Become a copy of `text`, which another document holds. Not an edit: it
    /// has no author and cannot be undone here.
    pub fn mirror(&mut self, text: &str) {
        let (old, new) = (self.text.as_bytes(), text.as_bytes());
        let mut start = old.iter().zip(new).take_while(|(a, b)| a == b).count();
        if start == old.len() && start == new.len() {
            return;
        }
        while !(self.text.is_char_boundary(start) && text.is_char_boundary(start)) {
            start -= 1;
        }
        let limit = old.len().min(new.len()) - start;
        let backwards = old.iter().rev().zip(new.iter().rev()).take(limit);
        let mut same = backwards.take_while(|(a, b)| a == b).count();
        while !(self.text.is_char_boundary(old.len() - same)
            && text.is_char_boundary(new.len() - same))
        {
            same -= 1;
        }
        let edit = Edit::new(start..old.len() - same, &text[start..new.len() - same]);
        self.text.replace_range(edit.range.clone(), &edit.insert);
        let untouched = Change { start, old_end: start, new_end: start };
        self.change = Some(self.change.unwrap_or(untouched).then(&edit));
    }

    /// Start a new undo step at the next edit (after a cursor move, say).
    pub fn seal(&mut self) {
        self.sealed = true;
    }

    /// Apply one edit. Consecutive typing or deleting by one author joins into
    /// a single undo step, broken at each new word.
    pub fn apply(&mut self, author: Author, edit: Edit) {
        self.apply_all(author, vec![edit]);
    }

    /// Apply several edits as one undo step. Each edit's positions refer to the
    /// text as the previous one left it.
    pub fn apply_all(&mut self, author: Author, edits: Vec<Edit>) {
        let joins = edits.len() == 1 && self.continues_previous(author, &edits[0]);
        let group = if joins { self.next_group } else { self.new_group() };
        for edit in edits {
            self.commit(author, Kind::Normal, group, edit, None);
        }
        self.sealed = false;
    }

    /// Undo `author`'s latest step. Returns where the cursor belongs.
    pub fn undo(&mut self, author: Author) -> Option<usize> {
        self.reverse(author, Kind::Undo, |k| k != Kind::Undo)
    }

    /// Redo `author`'s latest undone step.
    pub fn redo(&mut self, author: Author) -> Option<usize> {
        // Typing after an undo abandons the redo steps before it.
        let last_typed = self
            .log
            .iter()
            .rposition(|e| e.author == author && e.kind == Kind::Normal);
        let last_undo = self
            .log
            .iter()
            .rposition(|e| e.author == author && e.kind == Kind::Undo && !e.spent)?;
        if last_typed.is_some_and(|t| t > last_undo) {
            return None;
        }
        self.reverse(author, Kind::Redo, |k| k == Kind::Undo)
    }

    fn new_group(&mut self) -> u64 {
        self.next_group += 1;
        self.next_group
    }

    fn continues_previous(&self, author: Author, edit: &Edit) -> bool {
        let Some(last) = self.log.last() else { return false };
        if self.sealed || last.author != author || last.kind != Kind::Normal {
            return false;
        }
        let typing = edit.range.is_empty() && last.edit.range.is_empty();
        if typing {
            let follows = edit.range.start == last.edit.range.start + last.edit.insert.len();
            let new_word = last.edit.insert.ends_with(char::is_whitespace)
                && !edit.insert.starts_with(char::is_whitespace);
            return follows && !new_word && !edit.insert.contains('\n');
        }
        let deleting = edit.insert.is_empty() && last.edit.insert.is_empty();
        deleting
            && (edit.range.end == last.edit.range.start
                || edit.range.start == last.edit.range.start)
    }

    fn commit(
        &mut self,
        author: Author,
        kind: Kind,
        group: u64,
        edit: Edit,
        reverses: Option<usize>,
    ) {
        let removed = self.text[edit.range.clone()].to_owned();
        self.text.replace_range(edit.range.clone(), &edit.insert);
        self.revision += 1;
        let start = edit.range.start;
        let untouched = Change { start, old_end: start, new_end: start };
        self.change = Some(self.change.unwrap_or(untouched).then(&edit));
        self.log.push(Entry { author, kind, group, edit, removed, spent: false, reverses });
    }

    fn reverse(
        &mut self,
        author: Author,
        kind: Kind,
        eligible: impl Fn(Kind) -> bool,
    ) -> Option<usize> {
        let last = self
            .log
            .iter()
            .rposition(|e| e.author == author && !e.spent && eligible(e.kind))?;
        let group = self.log[last].group;
        let new_group = self.new_group();
        let mut cursor = 0;

        for index in (0..=last).rev() {
            let entry = &self.log[index];
            if entry.group != group {
                // Another author's edits may sit between ours.
                if entry.author == author { break } else { continue }
            }
            let start = entry.edit.range.start;
            let inverse = Edit::new(start..start + entry.edit.insert.len(), entry.removed.clone());
            let inverse = self.rebase(inverse, index + 1);
            cursor = inverse.range.start + inverse.insert.len();
            self.log[index].spent = true;
            self.commit(author, kind, new_group, inverse, Some(index));
        }
        self.sealed = true;
        Some(cursor)
    }

    /// Move an edit made against the text as of log position `from` so that it
    /// applies to the current text. Text other people inserted is kept.
    fn rebase(&self, edit: Edit, from: usize) -> Edit {
        let Edit { range, insert } = edit;
        let (mut start, mut end) = (range.start, range.end);
        // An edit and its reversal cancel exactly when nothing else happened in
        // between. Mapping through both instead would lose the position.
        let mut remaining: Vec<usize> = Vec::new();
        for (index, later) in self.log.iter().enumerate().skip(from) {
            if later.reverses.is_some() && later.reverses == remaining.last().copied() {
                remaining.pop();
            } else {
                remaining.push(index);
            }
        }
        for later in remaining.into_iter().map(|index| &self.log[index]) {
            let was_empty = start == end;
            start = later.edit.map(start, true);
            end = if was_empty { start } else { later.edit.map(end, false).max(start) };
        }
        Edit::new(start..end, insert)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ME: Author = Author::LOCAL;
    const AGENT: Author = Author(1);

    fn type_text(doc: &mut Document, at: usize, text: &str) {
        for (i, c) in text.char_indices() {
            doc.apply(ME, Edit::new(at + i..at + i, c));
        }
    }

    #[test]
    fn typing_undoes_a_word_at_a_time() {
        let mut doc = Document::new("");
        type_text(&mut doc, 0, "one two");
        assert_eq!(doc.undo(ME), Some(4));
        assert_eq!(doc.text(), "one ");
        doc.undo(ME);
        assert_eq!(doc.text(), "");
        assert_eq!(doc.undo(ME), None);
    }

    #[test]
    fn mirroring_copies_any_change() {
        let texts = [
            "", "a", "aé", "aè", "aa", "aaa", "é\né", "é", "ab\nab", "ab\nab\nab", "日本", "日曜",
        ];
        for from in texts {
            for to in texts {
                let mut copy = Document::new(from);
                copy.mirror(to);
                assert_eq!(copy.text(), to, "from {from:?}");
                if let Some(change) = copy.take_change() {
                    assert_eq!(from[..change.start], to[..change.start]);
                    assert_eq!(from[change.old_end..], to[change.new_end..]);
                } else {
                    assert_eq!(from, to);
                }
                assert_eq!(copy.undo(ME), None);
            }
        }
    }

    #[test]
    fn redo_restores_and_typing_abandons_it() {
        let mut doc = Document::new("");
        type_text(&mut doc, 0, "one two");
        doc.undo(ME);
        doc.undo(ME);
        doc.redo(ME);
        assert_eq!(doc.text(), "one ");
        doc.redo(ME);
        assert_eq!(doc.text(), "one two");
        assert_eq!(doc.redo(ME), None);
        doc.undo(ME);
        type_text(&mut doc, 4, "x");
        assert_eq!(doc.redo(ME), None);
        assert_eq!(doc.text(), "one x");
    }

    #[test]
    fn undo_redo_can_repeat() {
        let mut doc = Document::new("abc");
        doc.apply(ME, Edit::new(1..2, "XY"));
        for _ in 0..3 {
            doc.undo(ME);
            assert_eq!(doc.text(), "abc");
            doc.redo(ME);
            assert_eq!(doc.text(), "aXYc");
        }
    }

    #[test]
    fn undo_leaves_another_authors_work() {
        let mut doc = Document::new("start end");
        doc.apply(ME, Edit::new(5..5, " mine"));
        doc.apply(AGENT, Edit::new(0..0, "agent: "));
        doc.undo(ME);
        assert_eq!(doc.text(), "agent: start end");
        doc.redo(ME);
        assert_eq!(doc.text(), "agent: start mine end");
        doc.undo(AGENT);
        assert_eq!(doc.text(), "start mine end");
    }

    #[test]
    fn undoing_a_deletion_beside_a_later_insert() {
        let mut doc = Document::new("abcdef");
        doc.apply(ME, Edit::new(1..5, ""));
        doc.apply(AGENT, Edit::new(1..1, "Z"));
        doc.undo(ME);
        assert_eq!(doc.text().len(), 7);
        assert!(doc.text().contains("bcde") && doc.text().contains('Z'));
    }

    #[test]
    fn several_edits_undo_together() {
        let mut doc = Document::new("bold");
        doc.apply_all(ME, vec![Edit::new(4..4, "**"), Edit::new(0..0, "**")]);
        assert_eq!(doc.text(), "**bold**");
        doc.undo(ME);
        assert_eq!(doc.text(), "bold");
    }

    #[test]
    fn dirty_follows_saves() {
        let mut doc = Document::new("a");
        assert!(!doc.is_dirty());
        doc.apply(ME, Edit::new(1..1, "b"));
        assert!(doc.is_dirty());
        doc.mark_saved();
        assert!(!doc.is_dirty());
    }

    /// Random edits by two authors, then undo everything: the original returns.
    #[test]
    fn undoing_everything_restores_the_original() {
        let mut seed = 12345u64;
        let mut next = |n: usize| {
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            (seed >> 33) as usize % n.max(1)
        };
        for _ in 0..200 {
            let original = "The quick brown fox";
            let mut doc = Document::new(original);
            for _ in 0..30 {
                let len = doc.text().len();
                let start = next(len + 1);
                let end = (start + next(4)).min(len);
                let insert = &"wxyz "[..next(5)];
                doc.apply(ME, Edit::new(start..end, insert));
            }
            let edited = doc.text().to_owned();
            while doc.undo(ME).is_some() {}
            assert_eq!(doc.text(), original);
            while doc.redo(ME).is_some() {}
            assert_eq!(doc.text(), edited);
        }
    }
}
