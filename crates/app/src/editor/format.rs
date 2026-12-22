//! Formatting commands: they only ever write ordinary Markdown into the text.
//!
//! All of them work from the parsed rows, in the source view too, so they
//! toggle what is really there rather than guess from nearby characters.

use std::borrow::Cow;
use std::collections::BTreeMap;
use std::ops::Range;

use markdown_core::parse::{self, Container, Content, Marker, PieceKind, Row, RowKind};
use markdown_core::{Author, Edit};

use super::Editor;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Format {
    Bold,
    Italic,
    Strike,
    Code,
    /// 1 to 6, or 0 for ordinary text.
    Heading(u8),
    Bullets,
    Numbers,
    Tasks,
    Quote,
    CodeBlock,
    Divider,
    Link,
    Table,
    /// A table row below the cursor.
    Row,
    /// A table column to the right of the cursor.
    Column,
    Underline,
    Superscript,
    Subscript,
    /// With the value written in the tag; `None` removes it.
    Colour(Option<&'static str>),
    Highlight(Option<&'static str>),
    LetterSpacing(Option<&'static str>),
    LineSpacing(Option<&'static str>),
    LineBreak,
    /// A block that can be folded away under its title.
    Dropdown,
}

/// Edits to make together. The flag says whether a cursor exactly where text is
/// inserted ends up after it.
pub(super) type Steps = Vec<(Edit, bool)>;

impl Editor {
    pub fn format(&mut self, format: Format) {
        match format {
            Format::Bold => self.toggle_mark("**"),
            Format::Italic => self.toggle_mark("*"),
            Format::Strike => self.toggle_mark("~~"),
            Format::Code => self.toggle_mark("`"),
            Format::Heading(level) => self.heading(level),
            Format::Bullets | Format::Numbers | Format::Tasks => self.list(format),
            Format::Quote => self.quote(),
            Format::CodeBlock => self.code_block(),
            Format::Divider => {
                // At the very top, `---` would open a block of metadata.
                let top = self.text()[..self.selection().end].trim().is_empty();
                self.insert_block(if top { "***" } else { "---" });
            }
            Format::Underline => self.tag("u", Some("")),
            Format::Superscript => self.tag("sup", Some("")),
            Format::Subscript => self.tag("sub", Some("")),
            Format::Colour(value) => self.tag("c", value),
            Format::Highlight(value) => self.tag("mark", value),
            Format::LetterSpacing(value) => self.tag("ls", value),
            Format::LineSpacing(value) => self.tag("lh", value),
            Format::LineBreak => self.line_break(),
            Format::Dropdown => self.dropdown_block(),
            Format::Link => self.link(),
            Format::Table => {
                let blank = "|  |  |  |";
                self.insert_block(&format!("{blank}\n| --- | --- | --- |\n{blank}\n{blank}"));
            }
            Format::Row => self.add_row(),
            Format::Column => self.add_column(),
        }
        self.doc.seal();
    }

    /// The formatting at the cursor, for showing which buttons are on.
    pub fn formats(&self) -> Vec<Format> {
        let mut found = vec![];
        if self.engine.source_mode {
            return found;
        }
        let row = &self.tree.rows[self.row_of(self.head)];
        let selection = self.selection();
        for (mark, format) in [
            ("**", Format::Bold),
            ("*", Format::Italic),
            ("~~", Format::Strike),
            ("`", Format::Code),
        ] {
            let on = |c: &Content| enclosing(self.text(), c, &selection, mark).is_some();
            if row.content.iter().any(on) || self.pending.contains(&mark) {
                found.push(format);
            }
        }
        self.styles_on(row, &mut found);
        match row.kind {
            RowKind::Heading(level) => found.push(Format::Heading(level)),
            RowKind::Code { .. } => found.push(Format::CodeBlock),
            // Not a button that is on, but says that rows can be added.
            RowKind::Table { .. } => found.push(Format::Row),
            _ => {}
        }
        found.extend(row.marker.as_ref().map(list_kind));
        if row.containers.contains(&Container::Quote) {
            found.push(Format::Quote);
        }
        found
    }

    pub(super) fn parsed(&self) -> Cow<'_, [Row]> {
        if self.engine.source_mode {
            Cow::Owned(parse::parse(self.text()))
        } else {
            Cow::Borrowed(&self.tree.rows)
        }
    }

    /// The rows the selection touches.
    pub(super) fn chosen(&self, rows: &[Row]) -> Range<usize> {
        let selection = self.selection();
        let mut first = rows.partition_point(|r| r.range.end < selection.start).min(rows.len() - 1);
        let past = rows.partition_point(|r| r.range.start < selection.end).max(first + 1);
        if rows[first].range.end == selection.start && past > first + 1 {
            first += 1;
        }
        first..past
    }

    /// Make edits as one undo step, keeping the selection on the same text.
    pub(super) fn make(&mut self, mut steps: Steps) {
        if steps.is_empty() {
            return;
        }
        // Last first. Where text is both removed and inserted, remove first.
        steps.sort_by_key(|(e, _)| (std::cmp::Reverse(e.range.start), e.range.is_empty()));
        let moved = |p: usize| steps.iter().fold(p, |p, (edit, after)| edit.map(p, *after));
        let (anchor, head) = (moved(self.anchor), moved(self.head));
        self.doc.seal();
        self.doc.apply_all(Author::LOCAL, steps.into_iter().map(|(edit, _)| edit).collect());
        self.doc.seal();
        self.reparse();
        self.select(anchor, head);
        self.reveal_cursor();
    }

    // ---- Within text -------------------------------------------------------

    /// Wrap the selection, or the word at the cursor, in `mark`, or unwrap it.
    pub fn toggle_mark(&mut self, mark: &str) {
        let rows = self.parsed();
        let text = self.text();
        let selection = self.selection();
        let chosen = &rows[self.chosen(&rows)];

        if selection.is_empty() {
            let head = selection.start;
            let row = &chosen[0];
            if matches!(row.kind, RowKind::Code { .. }) {
                return;
            }
            // Just switched on, and nothing typed yet.
            let run = |bytes: &mut dyn Iterator<Item = u8>| {
                bytes.take_while(|b| *b == mark.as_bytes()[0]).count()
            };
            let before = run(&mut text[..head].bytes().rev());
            if before == mark.len() && run(&mut text[head..].bytes()) == before {
                let pair = head - before..head + before;
                return self.make(vec![(Edit::new(pair, ""), false)]);
            }
            let inside =
                row.content.iter().find_map(|c| enclosing(text, c, &selection, mark));
            if let Some((element, n)) = inside {
                if head == element.end - n {
                    // At the end of it: carry on typing without the mark.
                    drop(rows);
                    self.doc.seal();
                    return self.select(element.end, element.end);
                }
                return self.make(unwrap(&element, n));
            }
            if word_at(text, head).is_none() {
                if !self.engine.source_mode {
                    // Kept until there is something to put it round.
                    let mark = match mark {
                        "**" => "**",
                        "*" => "*",
                        "~~" => "~~",
                        _ => "`",
                    };
                    drop(rows);
                    match self.pending.iter().position(|m| *m == mark) {
                        Some(i) => drop(self.pending.remove(i)),
                        None => self.pending.push(mark),
                    }
                    return;
                }
                if mark == "~~" && matches!(row.kind, RowKind::Blank { .. }) {
                    return; // `~~~~` would open a code block.
                }
                drop(rows);
                self.make(vec![(Edit::new(head..head, mark.repeat(2)), true)]);
                return self.select(head + mark.len(), head + mark.len());
            }
        }

        let mut spans = vec![];
        for row in chosen {
            if !matches!(
                row.kind,
                RowKind::Paragraph | RowKind::Heading(_) | RowKind::Table { .. }
            ) {
                continue;
            }
            for content in &row.content {
                let body = body(content);
                let wanted = word_at(text, selection.start)
                    .filter(|_| selection.is_empty())
                    .unwrap_or(selection.clone());
                let span = wanted.start.max(body.start)..wanted.end.min(body.end);
                if span.start < span.end {
                    let span = trimmed(text, span);
                    if !span.is_empty() {
                        spans.push((content, span));
                    }
                }
            }
        }
        let on: Vec<_> = spans.iter().map(|(c, span)| enclosing(text, c, span, mark)).collect();
        let mut steps = vec![];
        if on.iter().all(Option::is_some) {
            for ((content, span), (element, n)) in spans.iter().zip(on.into_iter().flatten()) {
                steps.extend(unmark(text, content, span, &element, n, mark));
            }
        } else {
            for ((content, span), on) in spans.iter().zip(on) {
                if on.is_none() {
                    steps.extend(wrap(text, content, span.clone(), mark));
                }
            }
        }
        self.make(steps);
    }

    fn link(&mut self) {
        let rows = self.parsed();
        let text = self.text();
        let selection = self.selection();
        let row = &rows[self.chosen(&rows).start];
        if matches!(row.kind, RowKind::Code { .. }) {
            return;
        }
        // Already a link: go to its address.
        for content in &row.content {
            for element in &content.elements {
                let inside = element.start < selection.end.max(selection.start + 1)
                    && element.end > selection.start
                    && selection.end <= element.end;
                let source = &text[element.clone()];
                if inside
                    && source.starts_with('[')
                    && source.ends_with(')')
                    && let Some(at) = source.rfind("](")
                {
                    let address = element.start + at + 2..element.end - 1;
                    drop(rows);
                    return self.select(address.start, address.end);
                }
            }
        }
        let span = if selection.is_empty() {
            word_at(text, selection.start).unwrap_or(selection)
        } else {
            let end = selection.end.min(row.range.end).max(selection.start);
            trimmed(text, selection.start..end)
        };
        let words = &text[span.clone()];
        let address = words.contains("://") && !words.contains(char::is_whitespace);
        let (open, close) = if address { ("[](", ")") } else { ("[", "]()") };
        let cursor = if address || span.is_empty() {
            span.start + 1
        } else {
            span.end + open.len() + 2
        };
        drop(rows);
        self.make(vec![
            (Edit::new(span.end..span.end, close), false),
            (Edit::new(span.start..span.start, open), true),
        ]);
        self.select(cursor, cursor);
    }

    // ---- Blocks ------------------------------------------------------------

    fn heading(&mut self, level: u8) {
        let rows = self.parsed();
        let text = self.text();
        let chosen = self.chosen(&rows);
        let single = chosen.len() == 1;
        let fits = |row: &Row| match row.kind {
            RowKind::Paragraph | RowKind::Heading(_) => true,
            RowKind::Blank { .. } => single,
            _ => false,
        };
        let affected: Vec<&Row> = rows[chosen].iter().filter(|r| fits(r)).collect();
        let already = affected.iter().all(|r| r.kind == RowKind::Heading(level));
        let level = if already { 0 } else { level };

        let mut steps = vec![];
        for row in affected {
            let start = prefix_end(row);
            let mut end = row.range.end;
            let is_heading = matches!(row.kind, RowKind::Heading(_));
            if is_heading {
                let pieces = &row.content[0].pieces;
                let syntax = |i: usize| pieces[i].kind == PieceKind::Syntax(None);
                let (last, first) = (pieces.len() - 1, pieces.iter().position(|p| p.range.start == start));
                if let Some(first) = first.filter(|i| syntax(*i)) {
                    steps.push((Edit::new(pieces[first].range.clone(), ""), false));
                }
                // Closing `##`, or the line of `===` below.
                if syntax(last) && first != Some(last) {
                    end = pieces[last].range.start;
                    steps.push((Edit::new(pieces[last].range.clone(), ""), false));
                }
            }
            if level > 0 {
                steps.push((Edit::new(start..start, "#".repeat(level.into()) + " "), true));
                // A heading is a single line.
                for (at, _) in text[start..end].match_indices('\n') {
                    let at = start + at;
                    let rest = &text[at + 1..end];
                    let prefix = rest.len() - rest.trim_start_matches([' ', '\t', '>']).len();
                    steps.push((Edit::new(at..at + 1 + prefix, " "), false));
                }
            } else if is_heading {
                steps.extend(gaps(text, row, true, true));
            }
        }
        self.make(steps);
    }

    fn list(&mut self, kind: Format) {
        let rows = self.parsed();
        let text = self.text();
        let chosen = self.chosen(&rows);
        let single = chosen.len() == 1;
        let fits = |row: &Row| {
            let plain = !row.containers.contains(&Container::Item);
            row.marker.is_some()
                || plain
                    && match row.kind {
                        RowKind::Paragraph | RowKind::Heading(_) => true,
                        RowKind::Blank { .. } => single,
                        _ => false,
                    }
        };
        let affected: Vec<usize> = chosen.filter(|i| fits(&rows[*i])).collect();
        if affected.is_empty() {
            return;
        }
        let off = affected.iter().all(|i| rows[*i].marker.as_ref().map(list_kind) == Some(kind));

        let mut steps = vec![];
        // How far lines move right, so that nested content stays nested.
        let mut shifts: BTreeMap<usize, isize> = BTreeMap::new();
        // The next number at each depth.
        let mut numbers: Vec<(usize, u64)> = vec![];
        for (n, &i) in affected.iter().enumerate() {
            let row = &rows[i];
            let end = prefix_end(row);
            let old = marker_range(text, row, end);
            let depth = row.containers.len() + usize::from(row.marker.is_none());
            let marker = match kind {
                _ if off => String::new(),
                Format::Bullets => "- ".into(),
                Format::Tasks => "- [ ] ".into(),
                _ => {
                    numbers.retain(|(d, _)| *d <= depth);
                    if numbers.last().is_none_or(|(d, _)| *d < depth) {
                        numbers.push((depth, number_after(&rows[..i], depth)));
                    }
                    let (_, next) = numbers.last_mut().unwrap();
                    *next += 1;
                    format!("{}. ", *next - 1)
                }
            };
            let width = |marker: &str| marker.trim_end_matches("[ ] ").len() as isize;
            let before = match &row.marker {
                Some(Marker::Task(_, tick)) => tick.start - old.start,
                _ => old.len(),
            };
            let shift = width(&marker) - before as isize;
            if shift != 0 {
                let quotes = row.containers.iter().filter(|c| **c == Container::Quote).count();
                let family = rows[i + 1..].iter().take_while(|r| {
                    let nested = r.containers.len() > row.containers.len()
                        || r.containers.len() == row.containers.len() && r.marker.is_none();
                    matches!(r.kind, RowKind::Blank { .. }) || row.marker.is_some() && nested
                });
                let own = lines(text, row.range.clone()).skip(1);
                let below = family
                    .filter(|r| !matches!(r.kind, RowKind::Blank { .. }))
                    .flat_map(|r| lines(text, r.range.clone()));
                for line in own.chain(below) {
                    *shifts.entry(after_quotes(text, line, quotes)).or_default() += shift;
                }
            }
            if !old.is_empty() || !marker.is_empty() {
                steps.push((Edit::new(old.clone(), marker), true));
            }
            if off {
                let above = n == 0 || affected[n - 1] + 1 != i;
                steps.extend(gaps(text, row, above, true));
            } else if row.marker.is_none()
                && let Some(&next) = affected.get(n + 1)
                && rows[next].marker.is_none()
                && rows[i + 1..next].iter().all(|r| matches!(r.kind, RowKind::Blank { .. }))
            {
                // Paragraphs become neighbouring items.
                steps.push((Edit::new(row.range.end + 1..rows[next].range.start, ""), false));
            }
        }
        for (at, shift) in shifts {
            if shift > 0 {
                steps.push((Edit::new(at..at, " ".repeat(shift as usize)), true));
            } else {
                let spaces = text[at..].bytes().take_while(|b| *b == b' ').count();
                let remove = spaces.min(shift.unsigned_abs());
                if remove > 0 {
                    steps.push((Edit::new(at..at + remove, ""), false));
                }
            }
        }
        self.make(steps);
    }

    fn quote(&mut self) {
        let rows = self.parsed();
        let text = self.text();
        let chosen = &rows[self.chosen(&rows)];
        let blank = |r: &Row| matches!(r.kind, RowKind::Blank { .. });
        let quoted = |r: &Row| r.containers.contains(&Container::Quote);
        let single = chosen.len() == 1;
        let off = chosen.iter().filter(|r| single || !blank(r)).all(quoted);
        let (first, last) = (&chosen[0], &chosen[chosen.len() - 1]);
        let mut steps = vec![];
        for line in lines(text, first.range.start..last.range.end) {
            let end = text[line..].find('\n').map_or(text.len(), |i| line + i);
            let written = &text[line..end];
            if !off {
                let mark = if written.trim().is_empty() && !single { ">" } else { "> " };
                steps.push((Edit::new(line..line, mark), true));
                continue;
            }
            // It may follow a list marker.
            let lead = |c: char| c.is_whitespace() || c.is_ascii_digit() || "-*+.)".contains(c);
            let start = written.find(|c| !lead(c)).unwrap_or(written.len());
            if written[start..].starts_with('>') {
                let space = usize::from(written[start + 1..].starts_with(' '));
                let mark = line + start..line + start + 1 + space;
                steps.push((Edit::new(mark, ""), false));
            }
        }
        if off && !steps.is_empty() {
            // Only one level goes, so these stay inside any outer quote.
            let left = |row: &Row| {
                let all = row.containers.iter().filter(|c| **c == Container::Quote).count();
                all.saturating_sub(1)
            };
            steps.extend(gaps_in(left(first), text, first, true, false));
            steps.extend(gaps_in(left(last), text, last, false, true));
        }
        self.make(steps);
    }

    fn code_block(&mut self) {
        let rows = self.parsed();
        let text = self.text();
        let chosen = &rows[self.chosen(&rows)];
        let (first, last) = (&chosen[0], &chosen[chosen.len() - 1]);
        let mut start = prefix_end(first);
        let end = last.range.end;

        if chosen.len() == 1 && matches!(first.kind, RowKind::Code { .. }) {
            let written = &text[start..end];
            let is_fence = |line: &str| {
                let line = line.trim_start_matches([' ', '\t', '>']);
                line.starts_with("```") || line.starts_with("~~~")
            };
            if !is_fence(written) {
                return; // Made by indenting.
            }
            let Some(opening) = written.find('\n') else {
                // Only an opening fence so far. What follows it may be words.
                let mark = written.trim_start().chars().next().unwrap_or('`');
                let info = written.trim_start().trim_start_matches(mark).len();
                return self.make(vec![(Edit::new(start..end - info, ""), false)]);
            };
            let closing = written.rfind('\n').filter(|i| is_fence(&written[i + 1..]));
            let inner = match closing {
                Some(at) if at == opening => return self.make(vec![(Edit::new(start..end, ""), false)]),
                Some(at) => at,
                None => written.len(),
            };
            // The first line of code brings its own prefix.
            let line = opening + 1;
            let prefix = written[line..].len() - written[line..].trim_start_matches('>').len();
            let prefix = if prefix > 0 { prefix + usize::from(written[line + prefix..].starts_with(' ')) } else { 0 };
            let mut steps = vec![
                (Edit::new(start..start + line + prefix, ""), false),
                (Edit::new(start + inner..end, ""), false),
            ];
            steps.extend(gaps(text, first, true, true));
            return self.make(steps);
        }

        if chosen.len() > 1 {
            // Whole lines, list markers and all; only a quote stays around it.
            let quotes = chosen.iter().map(|r| r.containers.iter().take_while(|c| **c == Container::Quote).count());
            start = after_quotes(text, first.range.start, quotes.min().unwrap_or(0));
        }
        let next = continuation(&text[first.range.start..start]);
        let longest = text[start..end].split(|c| c != '`').map(str::len).max().unwrap_or(0);
        let fence = "`".repeat(3.max(longest + 1));
        if start == end {
            let at = start + fence.len() + 1 + next.len();
            drop(rows);
            self.make(vec![(Edit::new(start..end, format!("{fence}\n{next}\n{next}{fence}")), true)]);
            return self.select(at, at);
        }
        self.make(vec![
            (Edit::new(start..start, format!("{fence}\n{next}")), true),
            (Edit::new(end..end, format!("\n{next}{fence}")), false),
        ]);
    }

    /// Add a block of its own after the current one, and put the cursor in it,
    /// or after it if there is nothing to type there. Returns where it starts.
    pub(super) fn insert_block(&mut self, block: &str) -> usize {
        let rows = self.parsed();
        let text = self.text();
        let row = &rows[self.chosen(&rows).end - 1];
        let start = prefix_end(row);
        let next = continuation(&text[row.range.start..start]);
        let quotes = next.trim_end().to_owned();
        let blank = matches!(row.kind, RowKind::Blank { .. });
        let mut insert = String::new();
        if !blank || filled_above(text, row.range.start) {
            if !blank {
                insert += "\n";
            }
            insert += &format!("{quotes}\n{next}");
        }
        let at = row.range.end + insert.len();
        insert += &block.replace('\n', &format!("\n{next}"));
        let end = row.range.end + insert.len();
        let finish = if row.range.end == text.len() {
            // Room to carry on below.
            insert += &format!("\n{quotes}\n{next}");
            row.range.end + insert.len()
        } else {
            if filled_below(text, row.range.end) {
                insert += &format!("\n{quotes}");
            }
            end
        };
        let place = row.range.end..row.range.end;
        drop(rows);
        self.make(vec![(Edit::new(place, insert), true)]);
        if block.starts_with('|') {
            self.enter_cell(at);
        } else {
            let below = self.text()[end..].bytes().take_while(|b| *b == b'\n').count();
            let after = if finish > end { finish } else { end + below };
            let after = self.nearest_stop(after);
            self.select(after, after);
        }
        self.reveal_cursor();
        at
    }

    // ---- Tables ------------------------------------------------------------

    /// Put the cursor in the table cell that starts at or after `position`.
    fn enter_cell(&mut self, position: usize) {
        let row = &self.tree.rows[self.row_of(position)];
        let cell = row.content.iter().find(|c| c.range.start > position);
        let at = match (&row.kind, cell) {
            (RowKind::Table { .. }, Some(cell)) => cell.range.start,
            // The source view: past the pipe and its space.
            _ => position + self.text()[position..].bytes().take(2).filter(|b| b"| ".contains(b)).count(),
        };
        self.select(at, at);
        self.reveal_cursor();
    }

    pub(super) fn add_row(&mut self) {
        let rows = self.parsed();
        let text = self.text();
        let row = &rows[self.chosen(&rows).end - 1];
        let RowKind::Table { align } = &row.kind else { return };
        let next = continuation(&text[row.range.start..prefix_end_of_table(text, row)]);
        let lines: Vec<usize> = lines(text, row.range.clone()).collect();
        // Below the header means below the line of dashes too.
        let current = lines.partition_point(|l| *l <= self.head).saturating_sub(1).max(1);
        let end = lines.get(current + 1).map_or(row.range.end, |l| l - 1);
        let insert = format!("\n{next}|{}", "  |".repeat(align.len()));
        let at = end + 1 + next.len();
        drop(rows);
        self.make(vec![(Edit::new(end..end, insert), false)]);
        self.enter_cell(at);
    }

    fn add_column(&mut self) {
        let rows = self.parsed();
        let text = self.text();
        let row = &rows[self.chosen(&rows).end - 1];
        let RowKind::Table { align } = &row.kind else { return };
        let columns = align.len();
        let cell = row.content.iter().rposition(|c| c.range.start <= self.head).unwrap_or(0);
        let column = cell % columns.max(1);
        let quotes = row.containers.iter().filter(|c| **c == Container::Quote).count();
        let mut steps = vec![];
        let mut added = 0;
        let mut target = None;
        for (i, line) in lines(text, row.range.clone()).enumerate() {
            let end = text[line..].find('\n').map_or(text.len(), |n| line + n);
            let start = if i == 0 { prefix_end_of_table(text, row) } else { after_quotes(text, line, quotes) };
            let written = text[start..end].trim_end();
            let lead = written.len() - written.trim_start().len();
            let bytes = written.as_bytes();
            let mut pipes = (lead..written.len())
                .filter(|&p| bytes[p] == b'|' && (p == 0 || bytes[p - 1] != b'\\'))
                .skip(usize::from(bytes.get(lead) == Some(&b'|')));
            let fill = if i == 1 { " --- " } else { "  " };
            let (at, insert) = match pipes.nth(column) {
                Some(pipe) => (start + pipe, format!("|{fill}")),
                None => (start + written.len(), format!("|{fill}|")),
            };
            if (line..=end).contains(&self.head) {
                target = Some(at + added);
            }
            added += insert.len();
            steps.push((Edit::new(at..at, insert), false));
        }
        drop(rows);
        self.make(steps);
        if let Some(at) = target {
            self.enter_cell(at);
        }
    }
}

// ---- Marks -----------------------------------------------------------------

/// Which mark an element is made with, and how many characters of it.
fn mark_of(source: &str) -> Option<(&'static str, usize)> {
    let c = source.chars().next()?;
    let run = |s: &mut dyn Iterator<Item = char>| s.take_while(|x| *x == c).count();
    let n = run(&mut source.chars()).min(run(&mut source.chars().rev()));
    match c {
        // In `***both***` the outer mark is the single one.
        '*' | '_' if n % 2 == 1 => Some(("*", 1)),
        '*' | '_' if n > 0 => Some(("**", 2)),
        '~' if n > 0 => Some(("~~", n)),
        '`' if n > 0 => Some(("`", n)),
        _ => None,
    }
}

/// The smallest element around `span` made with `mark`, and its mark's length.
fn enclosing(
    text: &str,
    content: &Content,
    span: &Range<usize>,
    mark: &str,
) -> Option<(Range<usize>, usize)> {
    let around = |e: &Range<usize>| {
        if span.is_empty() {
            e.start < span.start && span.end < e.end
        } else {
            e.start <= span.start && span.end <= e.end
        }
    };
    let elements = content.elements.iter().filter(|e| around(e));
    elements
        .filter_map(|e| match mark_of(&text[e.clone()])? {
            (m, n) if m == mark => Some((e.clone(), n)),
            _ => None,
        })
        .min_by_key(|(e, _)| e.len())
}

fn unwrap(element: &Range<usize>, n: usize) -> Steps {
    vec![
        (Edit::new(element.end - n..element.end, ""), false),
        (Edit::new(element.start..element.start + n, ""), false),
    ]
}

/// Take a mark off `span`, leaving it on whatever else the element holds.
fn unmark(
    text: &str,
    content: &Content,
    span: &Range<usize>,
    element: &Range<usize>,
    n: usize,
    mark: &str,
) -> Steps {
    let inner = element.start + n..element.end - n;
    let cuts = |p: usize| {
        content.elements.iter().any(|e| {
            e.start < p && p < e.end && element.start <= e.start && e.end <= element.end && e != element
        })
    };
    if cuts(span.start) || cuts(span.end) || span.start < inner.start || span.end > inner.end {
        return unwrap(element, n);
    }
    let left = trimmed(text, inner.start..span.start);
    let right = trimmed(text, span.end..inner.end);
    vec![
        if right.is_empty() {
            (Edit::new(inner.end..element.end, ""), false)
        } else {
            (Edit::new(right.start..right.start, mark), false)
        },
        if left.is_empty() {
            (Edit::new(element.start..inner.start, ""), false)
        } else {
            (Edit::new(left.end..left.end, mark), true)
        },
    ]
}

/// Put a mark around `span`, taking in any it overlaps.
fn wrap(text: &str, content: &Content, mut span: Range<usize>, mark: &str) -> Steps {
    let same = |e: &Range<usize>| mark_of(&text[e.clone()]).filter(|(m, _)| *m == mark);
    loop {
        let before = span.clone();
        for e in &content.elements {
            let crosses = (e.start < span.start && span.start < e.end && e.end < span.end)
                || (span.start < e.start && e.start < span.end && span.end < e.end);
            let joins = same(e).is_some() && e.start <= span.end && span.start <= e.end;
            if crosses || joins {
                span = span.start.min(e.start)..span.end.max(e.end);
            }
        }
        if span == before {
            break;
        }
    }
    let mut steps = vec![];
    for e in &content.elements {
        if span.start <= e.start
            && e.end <= span.end
            && let Some((_, n)) = same(e)
        {
            steps.extend(unwrap(e, n));
        }
    }
    let mut mark = mark.to_owned();
    if mark == "`" {
        let longest = text[span.clone()].split(|c| c != '`').map(str::len).max().unwrap_or(0);
        mark = "`".repeat(longest + 1);
    }
    steps.push((Edit::new(span.end..span.end, mark.clone()), false));
    steps.push((Edit::new(span.start..span.start, mark), true));
    steps
}

/// Where the text of a row or cell is, without prefix or heading marks.
pub(super) fn body(content: &Content) -> Range<usize> {
    let outside =
        |kind: &PieceKind| matches!(kind, PieceKind::Prefix | PieceKind::Syntax(None));
    let first = content.pieces.iter().find(|p| !outside(&p.kind));
    let last = content.pieces.iter().rfind(|p| !outside(&p.kind));
    match (first, last) {
        (Some(first), Some(last)) => first.range.start..last.range.end,
        _ => content.range.end..content.range.end,
    }
}

pub(super) fn trimmed(text: &str, range: Range<usize>) -> Range<usize> {
    let written = &text[range.clone()];
    let start = range.start + written.len() - written.trim_start().len();
    start..(start + written.trim().len())
}

/// The word around a cursor that is inside one, not at its edge.
pub(super) fn word_at(text: &str, at: usize) -> Option<Range<usize>> {
    let part = |c: char| c.is_alphanumeric() || c == '\'' || c == '’';
    let before = text[..at].chars().rev().take_while(|c| part(*c)).map(char::len_utf8).sum::<usize>();
    let after = text[at..].chars().take_while(|c| part(*c)).map(char::len_utf8).sum::<usize>();
    (before > 0 && after > 0).then(|| at - before..at + after)
}

// ---- Rows and lines --------------------------------------------------------

fn list_kind(marker: &Marker) -> Format {
    match marker {
        Marker::Bullet => Format::Bullets,
        Marker::Number(_) => Format::Numbers,
        Marker::Task(..) => Format::Tasks,
    }
}

/// Where a row's text starts, after its quote and list prefix.
fn prefix_end(row: &Row) -> usize {
    let mut at = row.range.start;
    if matches!(row.kind, RowKind::Table { .. }) {
        return at;
    }
    for piece in &row.content[0].pieces {
        if piece.kind != PieceKind::Prefix || piece.range.start != at {
            break;
        }
        at = piece.range.end;
    }
    at
}

/// The same for a table, whose cells do not record it.
fn prefix_end_of_table(text: &str, row: &Row) -> usize {
    let first = row.content.first().map_or(row.range.end, |c| c.range.start);
    let written = &text[row.range.start..first.max(row.range.start)];
    let end = written.find('|').unwrap_or(written.len());
    row.range.start + end
}

/// What later lines of a block need so as to stay in it.
pub(super) fn continuation(prefix: &str) -> String {
    prefix.chars().map(|c| if c == '>' { '>' } else { ' ' }).collect()
}

/// A row's list marker with its spaces and checkbox, or where one would go.
fn marker_range(text: &str, row: &Row, end: usize) -> Range<usize> {
    let written = &text[row.range.start..end];
    let start = match &row.marker {
        None => written.len(),
        Some(Marker::Number(_)) => {
            let marker = written.trim_end();
            let marker = &marker[..marker.len().saturating_sub(1)];
            marker.trim_end_matches(|c: char| c.is_ascii_digit()).len()
        }
        Some(Marker::Bullet) => written.trim_end().len().saturating_sub(1),
        Some(Marker::Task(_, tick)) => {
            text[row.range.start..tick.start].trim_end().trim_end_matches(|c: char| {
                c.is_ascii_digit() || matches!(c, '-' | '*' | '+' | '.' | ')')
            }).len()
        }
    };
    row.range.start + start..end
}

/// The number that carries on a list just above, or 1.
fn number_after(rows: &[Row], depth: usize) -> u64 {
    let above = rows.iter().rev().find(|r| {
        !matches!(r.kind, RowKind::Blank { .. }) && r.containers.len() <= depth
    });
    match above {
        Some(row) if row.containers.len() == depth => match row.marker {
            Some(Marker::Number(n)) => n + 1,
            _ => 1,
        },
        _ => 1,
    }
}

/// Start of each line in a range that starts at one.
fn lines(text: &str, range: Range<usize>) -> impl Iterator<Item = usize> {
    let start = range.start;
    let breaks = text[range].match_indices('\n');
    std::iter::once(start).chain(breaks.map(move |(i, _)| start + i + 1))
}

/// Skip up to `count` quote marks at the start of a line.
fn after_quotes(text: &str, line: usize, count: usize) -> usize {
    let mut at = line;
    for _ in 0..count {
        let rest = &text[at..];
        let spaces = rest.bytes().take_while(|b| *b == b' ').count();
        if !rest[spaces..].starts_with('>') {
            break;
        }
        at += spaces + 1;
        at += usize::from(text[at..].starts_with(' '));
    }
    at
}

fn is_filled(line: &str) -> bool {
    !line.chars().all(|c| c == '>' || c.is_whitespace())
}

pub(super) fn filled_above(text: &str, line: usize) -> bool {
    line > 0 && text[..line - 1].rsplit('\n').next().is_some_and(is_filled)
}

pub(super) fn filled_below(text: &str, end: usize) -> bool {
    end < text.len() && text[end + 1..].split('\n').next().is_some_and(is_filled)
}

/// Blank lines that keep a row apart from text right next to it.
fn gaps(text: &str, row: &Row, above: bool, below: bool) -> Steps {
    let quotes = row.containers.iter().filter(|c| **c == Container::Quote).count();
    gaps_in(quotes, text, row, above, below)
}

fn gaps_in(quotes: usize, text: &str, row: &Row, above: bool, below: bool) -> Steps {
    let quote = "> ".repeat(quotes).trim_end().to_owned();
    let mut steps = vec![];
    if above && filled_above(text, row.range.start) {
        steps.push((Edit::new(row.range.start..row.range.start, format!("{quote}\n")), true));
    }
    if below && filled_below(text, row.range.end) {
        steps.push((Edit::new(row.range.end..row.range.end, format!("\n{quote}")), false));
    }
    steps
}
