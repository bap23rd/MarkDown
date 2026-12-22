//! Styling Markdown cannot express, written as our tags.

use std::ops::Range;

use markdown_core::parse::{Container, Content, PieceKind, Row, RowKind};
use markdown_core::{Edit, tags};

use super::format::{Format, Steps, body, continuation, filled_above, filled_below, trimmed, word_at};
use super::Editor;

/// What each menu offers: the value written in the tag, and its name.
pub const COLOURS: [(&str, &str); 7] = [
    ("red", "Red"),
    ("orange", "Orange"),
    ("yellow", "Yellow"),
    ("green", "Green"),
    ("blue", "Blue"),
    ("purple", "Purple"),
    ("grey", "Grey"),
];
/// A plain `<mark>` is yellow.
pub const HIGHLIGHTS: [(&str, &str); 5] =
    [("", "Yellow"), ("green", "Green"), ("blue", "Blue"), ("red", "Pink"), ("purple", "Purple")];
pub const LETTER_SPACINGS: [(&str, &str); 4] =
    [("-0.5", "Tight"), ("1", "Wide"), ("2", "Wider"), ("4", "Widest")];
pub const LINE_SPACINGS: [(&str, &str); 4] =
    [("1.2", "1.2 lines"), ("1.5", "1.5 lines"), ("2", "Double"), ("2.5", "2.5 lines")];

/// Stands for a value that none of the lists has.
pub const OTHER: &str = "custom";

/// A tag of ours in the text.
pub(super) struct Tagged {
    element: Range<usize>,
    /// The opening and closing tags.
    pub open: Range<usize>,
    pub close: Range<usize>,
}

impl Tagged {
    pub fn inner(&self) -> Range<usize> {
        self.open.end..self.close.start
    }
}

pub(super) fn tagged(text: &str, content: &Content, name: &str) -> Vec<Tagged> {
    let mut found = vec![];
    for (i, element) in content.elements.iter().enumerate() {
        let ours = text[element.clone()]
            .strip_prefix('<')
            .and_then(|s| s.strip_prefix(name))
            .is_some_and(|s| s.starts_with(|c: char| c.is_whitespace() || c == '>'));
        if !ours {
            continue;
        }
        let own = |p: &&markdown_core::parse::Piece| p.kind == PieceKind::Syntax(Some(i));
        let mut pieces = content.pieces.iter().filter(own);
        let open = pieces.clone().find(|p| p.range.start == element.start);
        let close = pieces.find(|p| p.range.end == element.end && p.range.start > element.start);
        if let (Some(open), Some(close)) = (open, close) {
            let (open, close) = (open.range.clone(), close.range.clone());
            found.push(Tagged { element: element.clone(), open, close });
        }
    }
    found
}

/// Do two ways of writing a value mean the same?
fn same(a: &str, b: &str) -> bool {
    let number = |s: &str| s.parse::<f32>().ok();
    a == b
        || tags::color(a).is_some_and(|c| Some(c) == tags::color(b))
        || number(a).is_some_and(|n| Some(n) == number(b))
}

fn value(text: &str, tag: &Tagged) -> String {
    let (_, attributes) = tags::opening(&text[tag.open.clone()]);
    tags::value_of(attributes)
}

/// The smallest tag of this name around `span`.
fn around(text: &str, content: &Content, name: &str, span: &Range<usize>) -> Option<Tagged> {
    let holds = |t: &Tagged| {
        if span.is_empty() {
            t.open.end <= span.start && span.end <= t.close.start
        } else {
            t.element.start <= span.start && span.end <= t.element.end
        }
    };
    tagged(text, content, name).into_iter().filter(holds).min_by_key(|t| t.element.len())
}

/// Widen `span` so that tags around it nest properly with what is there.
pub(super) fn nesting(text: &str, content: &Content, mut span: Range<usize>) -> Range<usize> {
    loop {
        let before = span.clone();
        for e in &content.elements {
            let crosses = (e.start < span.start && span.start < e.end && e.end < span.end)
                || (span.start < e.start && e.start < span.end && span.end < e.end);
            let source = &text[e.clone()];
            // Code shows tags as words, and a mark right against a tag may
            // stop meaning anything.
            let inside = e.start <= span.start && span.end <= e.end;
            let whole = source.starts_with('`')
                || source.starts_with(['*', '_', '~']) && {
                    let mark = source.chars().next().unwrap_or('*');
                    let n = source.chars().take_while(|c| *c == mark).count();
                    span == (e.start + n..e.end - n)
                };
            if crosses || inside && whole {
                span = span.start.min(e.start)..span.end.max(e.end);
            }
        }
        if span == before {
            return span;
        }
    }
}

/// Take a tag off `span`, leaving it on whatever else it holds.
fn untag(text: &str, content: &Content, span: &Range<usize>, tag: &Tagged) -> Steps {
    let inner = tag.inner();
    let cuts = |p: usize| {
        content.elements.iter().any(|e| {
            e.start < p && p < e.end && inner.start <= e.start && e.end <= inner.end
        })
    };
    let outside = span.start < inner.start || span.end > inner.end;
    let (left, right) = if outside || cuts(span.start) || cuts(span.end) {
        (inner.start..inner.start, inner.end..inner.end)
    } else {
        (trimmed(text, inner.start..span.start), trimmed(text, span.end..inner.end))
    };
    let (open, close) = (&text[tag.open.clone()], &text[tag.close.clone()]);
    vec![
        if right.is_empty() {
            (Edit::new(tag.close.clone(), ""), false)
        } else {
            (Edit::new(right.start..right.start, open), false)
        },
        if left.is_empty() {
            (Edit::new(tag.open.clone(), ""), false)
        } else {
            (Edit::new(left.end..left.end, close), true)
        },
    ]
}

/// Remove tags of this name from inside `span`.
fn clear(text: &str, content: &Content, name: &str, span: &Range<usize>) -> Steps {
    tagged(text, content, name)
        .into_iter()
        .filter(|t| span.start <= t.element.start && t.element.end <= span.end)
        .flat_map(|t| [(Edit::new(t.close, ""), false), (Edit::new(t.open, ""), false)])
        .collect()
}

pub(super) fn takes_style(row: &Row) -> bool {
    matches!(row.kind, RowKind::Paragraph | RowKind::Heading(_) | RowKind::Table { .. })
}

impl Editor {
    /// Put `<name value>` around the selection or the word at the cursor, or
    /// take it off if it is already there. `None` only ever removes.
    pub(super) fn tag(&mut self, name: &str, wanted: Option<&str>) {
        let rows = self.parsed();
        let text = self.text();
        let selection = self.selection();
        let chosen = &rows[self.chosen(&rows)];
        // Superscript and subscript replace each other.
        let other = match name {
            "sup" => Some("sub"),
            "sub" => Some("sup"),
            _ => None,
        };
        let written = wanted.map(|v| if v.is_empty() { format!("<{name}>") } else {
            let v = if matches!(name, "ls" | "lh") { format!("v={v}") } else { v.to_owned() };
            format!("<{name} {v}>")
        });
        let closing = format!("</{name}>");
        // Line spacing belongs to whole paragraphs.
        let paragraphs = name == "lh";

        if selection.is_empty() && !paragraphs && word_at(text, selection.start).is_none() {
            let head = selection.start;
            let row = &chosen[0];
            if !takes_style(row) && !matches!(row.kind, RowKind::Blank { .. }) {
                return;
            }
            let found = row.content.iter().find_map(|c| around(text, c, name, &selection));
            if let Some(tag) = found {
                let same = wanted.is_some_and(|v| same(v, &value(text, &tag)));
                if let Some(new) = written.filter(|_| !same) {
                    return self.make(vec![(Edit::new(tag.open, new), false)]);
                }
                if tag.inner().is_empty() {
                    return self.make(vec![(Edit::new(tag.element, ""), false)]);
                }
                if head == tag.close.start {
                    // At the end of it: carry on typing without.
                    let end = tag.element.end;
                    drop(rows);
                    self.doc.seal();
                    return self.select(end, end);
                }
                return self.make(vec![(Edit::new(tag.close, ""), false), (Edit::new(tag.open, ""), false)]);
            }
            let Some(open) = written else { return };
            let at = head + open.len();
            drop(rows);
            self.make(vec![(Edit::new(head..head, format!("{open}{closing}")), true)]);
            return self.select(at, at);
        }

        let mut spans = vec![];
        for row in chosen.iter().filter(|r| takes_style(r)) {
            if paragraphs && matches!(row.kind, RowKind::Table { .. }) {
                continue;
            }
            for content in &row.content {
                let body = body(content);
                let chosen = if paragraphs {
                    body.clone()
                } else {
                    word_at(text, selection.start)
                        .filter(|_| selection.is_empty())
                        .unwrap_or(selection.clone())
                };
                let span = chosen.start.max(body.start)..chosen.end.min(body.end);
                if span.start >= span.end {
                    continue;
                }
                let span = trimmed(text, span);
                if !span.is_empty() {
                    spans.push((content, nesting(text, content, span)));
                }
            }
        }
        let found: Vec<_> =
            spans.iter().map(|(c, span)| around(text, c, name, span)).collect();
        let all_on = wanted.is_some_and(|v| {
            found.iter().all(|t| t.as_ref().is_some_and(|t| same(v, &value(text, t))))
        });
        let off = written.is_none() || all_on;

        let mut steps = vec![];
        for ((content, span), found) in spans.iter().zip(found) {
            if let Some(other) = other
                && !off
            {
                steps.extend(around(text, content, other, span).map_or(vec![], |t| untag(text, content, span, &t)));
                steps.extend(clear(text, content, other, span));
            }
            if off {
                match &found {
                    // Tags inside it go too, having been chosen with it.
                    Some(tag) if tag.element != *span => steps.extend(untag(text, content, span, tag)),
                    _ => {}
                }
                steps.extend(clear(text, content, name, span));
                continue;
            }
            let Some(open) = &written else { continue };
            match &found {
                Some(tag) if wanted.is_some_and(|v| same(v, &value(text, tag))) => {}
                // The whole of one with another value: change it.
                Some(tag) if *span == tag.inner() || *span == tag.element => {
                    steps.push((Edit::new(tag.open.clone(), open.clone()), false));
                    steps.extend(clear(text, content, name, &tag.inner()));
                }
                _ => {
                    steps.extend(clear(text, content, name, span));
                    steps.push((Edit::new(span.end..span.end, closing.clone()), false));
                    steps.push((Edit::new(span.start..span.start, open.clone()), true));
                }
            }
        }
        self.make(steps);
    }

    /// The styles around the cursor, for showing which are on.
    pub(super) fn styles_on(&self, row: &Row, found: &mut Vec<Format>) {
        let text = self.text();
        let selection = self.selection();
        let holding = |name: &str| {
            row.content.iter().find_map(|c| around(text, c, name, &selection)).map(|t| value(text, &t))
        };
        let listed = |name: &str, list: &[(&'static str, &str)]| {
            let value = holding(name)?;
            Some(list.iter().map(|(v, _)| *v).find(|v| same(v, &value)).unwrap_or(OTHER))
        };
        for (name, format) in
            [("u", Format::Underline), ("sup", Format::Superscript), ("sub", Format::Subscript)]
        {
            if holding(name).is_some() {
                found.push(format);
            }
        }
        found.extend(listed("c", &COLOURS).map(|v| Format::Colour(Some(v))));
        found.extend(listed("mark", &HIGHLIGHTS).map(|v| Format::Highlight(Some(v))));
        found.extend(listed("ls", &LETTER_SPACINGS).map(|v| Format::LetterSpacing(Some(v))));
        found.extend(listed("lh", &LINE_SPACINGS).map(|v| Format::LineSpacing(Some(v))));
    }

    /// Put the chosen rows inside a block that can be folded away, or start a
    /// new one, with its title ready to be typed over.
    pub(super) fn dropdown_block(&mut self) {
        const TITLE: &str = "Title";
        let rows = self.parsed();
        let text = self.text();
        let chosen = &rows[self.chosen(&rows)];
        let (first, last) = (&chosen[0], &chosen[chosen.len() - 1]);
        let from = if self.selection().is_empty() {
            drop(rows);
            self.insert_block("<details>\n<summary>Title</summary>\n\n\n\n</details>")
        } else {
            let quotes = first.containers.iter().take_while(|c| **c == Container::Quote).count();
            let quote = "> ".repeat(quotes);
            let bare = quote.trim_end();
            let next = continuation(&quote);
            let above = if filled_above(text, first.range.start) { format!("{bare}\n") } else { String::new() };
            let below = if filled_below(text, last.range.end) { format!("\n{bare}") } else { String::new() };
            let open = format!("{above}{next}<details>\n{next}<summary>{TITLE}</summary>\n{bare}\n");
            let close = format!("\n{bare}\n{next}</details>{below}");
            let (start, end) = (first.range.start, last.range.end);
            drop(rows);
            self.make(vec![(Edit::new(end..end, close), false), (Edit::new(start..start, open), true)]);
            start
        };
        if let Some(at) = self.text()[from..].find("<summary>") {
            let start = from + at + "<summary>".len();
            // What is in it is about to be written, or was chosen.
            let row = self.row_of(start);
            if self.folding(row).1 == Some(false) {
                self.toggle_fold(row);
            }
            self.select(start, start + TITLE.len());
            self.reveal_cursor();
        }
    }
}
