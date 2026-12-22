//! Splits Markdown source into rows.
//!
//! Rows tile the text: every line belongs to exactly one row, and every byte of
//! a row belongs to exactly one [`Piece`]. That is what lets the live view hide
//! syntax while still knowing where each character lives in the source.

use std::ops::Range;

use pulldown_cmark::{Alignment, CodeBlockKind, Event, Options, Parser, Tag, TagEnd};

use crate::tags;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Container {
    Quote,
    Item,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Marker {
    Bullet,
    Number(u64),
    /// A checkbox; the range is the `[ ]` in the source.
    Task(bool, Range<usize>),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Align {
    Left,
    Center,
    Right,
}

#[derive(Clone, Debug, PartialEq)]
pub enum RowKind {
    /// A blank line. `gap` marks the one that merely separates two blocks,
    /// which is drawn as paragraph spacing and never holds the cursor.
    Blank { gap: bool },
    Paragraph,
    Heading(u8),
    Code { language: String },
    Table { align: Vec<Align> },
    Rule,
    /// The title of a block that can be folded away. `open` is how the text
    /// asks for it to start.
    Summary { open: bool },
    /// The end of such a block.
    DetailsEnd,
    /// Shown exactly as written: HTML, metadata, link definitions.
    Raw,
}

/// How a stretch of text looks. Independent of fonts and themes.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Style {
    pub bold: bool,
    pub italic: bool,
    pub strike: bool,
    pub underline: bool,
    pub code: bool,
    pub link: bool,
    pub mark: bool,
    /// Syntax characters, shown quietly while being edited.
    pub syntax: bool,
    pub color: Option<[u8; 3]>,
    /// Colour of a highlight, if not the usual one.
    pub mark_color: Option<[u8; 3]>,
    /// Extra pixels between letters.
    pub spacing: f32,
    /// Line height in lines of text, or 0 for the usual.
    pub line_spacing: f32,
    /// 1 for superscript, -1 for subscript.
    pub raise: i8,
}

impl Style {
    pub fn syntax() -> Self {
        Self { syntax: true, ..Self::default() }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    Left,
    Right,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Image {
    pub src: String,
    pub alt: String,
    pub width: Option<f32>,
    pub height: Option<f32>,
    pub float: Option<Side>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum PieceKind {
    /// Shown as written.
    Text(Style),
    /// Shown as something else, such as an entity or a joined line break.
    Replaced(String, Style),
    /// Syntax, hidden unless the cursor is in its owner: an element (by index)
    /// or, with `None`, the whole row.
    Syntax(Option<usize>),
    /// Quote and list prefixes. Never shown; the row draws them itself.
    Prefix,
    /// The element it belongs to, and the picture.
    Image(usize, Image),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Piece {
    pub range: Range<usize>,
    pub kind: PieceKind,
}

/// Inline content: a paragraph, a heading, or one table cell.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Content {
    pub range: Range<usize>,
    pub pieces: Vec<Piece>,
    /// Source ranges of inline elements, such as `**bold**`.
    pub elements: Vec<Range<usize>>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    /// Whole lines, without the final line break.
    pub range: Range<usize>,
    pub kind: RowKind,
    pub containers: Vec<Container>,
    pub marker: Option<Marker>,
    /// One entry, except in tables, which have one per cell in reading order.
    pub content: Vec<Content>,
}

/// Parse for the live view.
pub fn parse(text: &str) -> Vec<Row> {
    let mut builder = Builder::new(text);
    let options = Options::ENABLE_TABLES
        | Options::ENABLE_STRIKETHROUGH
        | Options::ENABLE_TASKLISTS;
    let start = match front_matter(text) {
        Some(end) => {
            builder.rows.push(raw_row(0..end, Style::syntax()));
            (end + 1).min(text.len())
        }
        None => 0,
    };
    for (event, range) in Parser::new_ext(&text[start..], options).into_offset_iter() {
        builder.event(event, range.start + start..range.end + start);
    }
    builder.close_leaf();
    fill_gaps(text, builder.rows)
}

/// End of the metadata block that may open a document. The parser library also
/// finds these further down, where `---` is meant as a divider.
pub(crate) fn front_matter(text: &str) -> Option<usize> {
    let mut lines = text.split('\n');
    let mut end = lines.next().filter(|line| line.trim_end() == "---")?.len();
    for (i, line) in lines.enumerate() {
        end += 1 + line.len();
        let closes = matches!(line.trim_end(), "---" | "...");
        if closes || (i == 0 && line.trim().is_empty()) {
            return (closes && i > 0).then_some(end);
        }
    }
    None
}

/// One row per line, nothing hidden, for the source view.
pub fn parse_source(text: &str) -> Vec<Row> {
    let mut start = 0;
    let mut rows = Vec::new();
    for line in text.split('\n') {
        rows.push(raw_row(start..start + line.len(), Style::default()));
        start += line.len() + 1;
    }
    rows
}

fn raw_row(range: Range<usize>, style: Style) -> Row {
    let pieces = vec![Piece { range: range.clone(), kind: PieceKind::Text(style) }];
    Row {
        content: vec![Content { range: range.clone(), pieces, elements: vec![] }],
        range,
        kind: RowKind::Raw,
        containers: vec![],
        marker: None,
    }
}

fn blank_row(range: Range<usize>, quotes: usize, gap: bool) -> Row {
    let pieces = vec![Piece { range: range.clone(), kind: PieceKind::Prefix }];
    Row {
        content: vec![Content { range: range.clone(), pieces, elements: vec![] }],
        range,
        kind: RowKind::Blank { gap },
        containers: vec![Container::Quote; quotes],
        marker: None,
    }
}

/// Add rows for every line the parser did not claim.
fn fill_gaps(text: &str, leaves: Vec<Row>) -> Vec<Row> {
    let mut rows: Vec<Row> = Vec::with_capacity(leaves.len() * 2 + 1);
    // Start of the next line without a row; one past the end when finished.
    let mut at = 0;
    for leaf in leaves {
        // Overlap would break tiling, so the first claim on a line wins.
        if leaf.range.start < at {
            continue;
        }
        unclaimed_lines(text, at, leaf.range.start, &mut rows);
        at = leaf.range.end + 1;
        rows.push(leaf);
    }
    unclaimed_lines(text, at, text.len() + 1, &mut rows);
    rows
}

fn unclaimed_lines(text: &str, mut at: usize, end: usize, rows: &mut Vec<Row>) {
    // Blank lines alternate: separator, empty line, separator. That is the
    // shape pressing Enter produces. With nothing above, there is no separator.
    let mut gap = !rows.is_empty();
    while at < end {
        let stop = line_end(text, at);
        let line = &text[at..stop];
        if line.chars().all(|c| c == '>' || c.is_whitespace()) {
            rows.push(blank_row(at..stop, line.matches('>').count(), gap));
            gap = !gap;
        } else {
            rows.push(raw_row(at..stop, Style::syntax()));
            gap = true;
        }
        at = stop + 1;
    }
}

struct Open {
    element: usize,
    style: Style,
    /// Set for elements opened by one of our tags, to match the closing tag.
    tag: Option<String>,
}

struct Leaf {
    kind: RowKind,
    marker: Option<Marker>,
    /// Where its own text starts, after any quote or list prefix, and ends.
    range: Range<usize>,
    content: Content,
    cells: Vec<Content>,
    open: Vec<Open>,
    /// Inside an image, whose alt text is not shown.
    in_image: bool,
    fenced: bool,
}

impl Leaf {
    fn style(&self) -> Style {
        self.open.last().map_or(Style::default(), |o| o.style)
    }

    fn push(&mut self, range: Range<usize>, kind: PieceKind) {
        self.range.end = self.range.end.max(range.end);
        self.content.pieces.push(Piece { range, kind });
    }

    fn open_element(&mut self, range: Range<usize>, style: Style, tag: Option<String>) -> usize {
        self.content.elements.push(range);
        let element = self.content.elements.len() - 1;
        self.open.push(Open { element, style, tag });
        element
    }

    fn image(&mut self, range: Range<usize>, image: Image) {
        self.content.elements.push(range.clone());
        let element = self.content.elements.len() - 1;
        self.push(range, PieceKind::Image(element, image));
    }
}

struct Builder<'a> {
    text: &'a str,
    rows: Vec<Row>,
    containers: Vec<Container>,
    /// Next number of each open list, or `None` for bullets.
    lists: Vec<Option<u64>>,
    /// Marker waiting for the first row of its item.
    marker: Option<Marker>,
    leaf: Option<Leaf>,
}

impl<'a> Builder<'a> {
    fn new(text: &'a str) -> Self {
        Self { text, rows: vec![], containers: vec![], lists: vec![], marker: None, leaf: None }
    }

    fn event(&mut self, event: Event<'_>, range: Range<usize>) {
        match event {
            Event::Start(tag) => self.start(tag, range),
            Event::End(tag) => self.end(tag, range),
            Event::Rule => {
                self.open_leaf(RowKind::Rule, range);
                self.close_leaf();
            }
            Event::TaskListMarker(done) => {
                // The space after the box belongs to it.
                let space = self.text[range.end..].starts_with(' ') as usize;
                let leaf = self.leaf_at(&range);
                leaf.marker = Some(Marker::Task(done, range.clone()));
                leaf.push(range.start..range.end + space, PieceKind::Prefix);
            }
            other => self.inline(other, range),
        }
    }

    fn start(&mut self, tag: Tag<'_>, range: Range<usize>) {
        match tag {
            Tag::Paragraph => self.open_leaf(RowKind::Paragraph, range),
            Tag::Heading { level, .. } => self.open_leaf(RowKind::Heading(level as u8), range),
            Tag::CodeBlock(CodeBlockKind::Fenced(info)) => {
                let language = info.split_whitespace().next().unwrap_or("").to_owned();
                self.open_leaf(RowKind::Code { language }, range);
                self.leaf.as_mut().unwrap().fenced = true;
            }
            Tag::CodeBlock(CodeBlockKind::Indented) => {
                self.open_leaf(RowKind::Code { language: String::new() }, range);
            }
            Tag::HtmlBlock | Tag::MetadataBlock(_) => self.open_leaf(RowKind::Raw, range),
            Tag::Table(align) => {
                let align = align.iter().map(|a| match a {
                    Alignment::Center => Align::Center,
                    Alignment::Right => Align::Right,
                    _ => Align::Left,
                });
                self.open_leaf(RowKind::Table { align: align.collect() }, range);
            }
            Tag::TableCell => {
                let content = Content { range: range.clone(), ..Content::default() };
                self.leaf_at(&range).content = content;
            }
            Tag::BlockQuote(_) => {
                self.close_leaf();
                self.containers.push(Container::Quote);
            }
            Tag::List(first) => {
                self.close_leaf();
                self.lists.push(first);
            }
            Tag::Item => {
                self.close_leaf();
                self.containers.push(Container::Item);
                self.marker = Some(match self.lists.last_mut() {
                    Some(Some(n)) => {
                        *n += 1;
                        Marker::Number(*n - 1)
                    }
                    _ => Marker::Bullet,
                });
            }
            Tag::Strong => self.element(range, |s| s.bold = true),
            Tag::Emphasis => self.element(range, |s| s.italic = true),
            Tag::Strikethrough => self.element(range, |s| s.strike = true),
            Tag::Link { .. } => self.element(range, |s| s.link = true),
            Tag::Image { dest_url, .. } => {
                let alt = self.text[range.clone()]
                    .strip_prefix("![")
                    .and_then(|s| s.split(']').next())
                    .unwrap_or("")
                    .to_owned();
                let src = dest_url.into_string();
                let leaf = self.leaf_at(&range);
                if !leaf.in_image {
                    leaf.image(range, Image { src, alt, width: None, height: None, float: None });
                }
                leaf.in_image = true;
            }
            _ => {}
        }
    }

    fn end(&mut self, tag: TagEnd, range: Range<usize>) {
        match tag {
            TagEnd::Paragraph
            | TagEnd::Heading(_)
            | TagEnd::CodeBlock
            | TagEnd::HtmlBlock
            | TagEnd::MetadataBlock(_)
            | TagEnd::Table => self.close_leaf(),
            TagEnd::TableCell => {
                if let Some(leaf) = &mut self.leaf {
                    let mut cell = std::mem::take(&mut leaf.content);
                    leaf.open.clear();
                    trim_cell(self.text, &mut cell);
                    tile(self.text, &mut cell);
                    leaf.cells.push(cell);
                }
            }
            TagEnd::BlockQuote(_) => {
                self.close_leaf();
                self.containers.pop();
            }
            TagEnd::List(_) => {
                self.close_leaf();
                self.lists.pop();
            }
            TagEnd::Item => {
                self.close_leaf();
                if self.marker.is_some() {
                    // An empty item still needs a line to type on.
                    let end = line_end(self.text, range.start);
                    self.open_leaf(RowKind::Paragraph, end..end);
                    self.close_leaf();
                }
                self.containers.pop();
            }
            TagEnd::Strong | TagEnd::Emphasis | TagEnd::Strikethrough | TagEnd::Link => {
                if let Some(leaf) = &mut self.leaf {
                    // Along with any of our tags left open inside it.
                    while leaf.open.pop().is_some_and(|open| open.tag.is_some()) {}
                }
            }
            TagEnd::Image => {
                if let Some(leaf) = &mut self.leaf {
                    leaf.in_image = false;
                }
            }
            _ => {}
        }
    }

    fn inline(&mut self, event: Event<'_>, range: Range<usize>) {
        let text = self.text;
        let leaf = self.leaf_at(&range);
        if leaf.in_image {
            return;
        }
        let style = leaf.style();
        match event {
            Event::Text(_) if leaf.kind == RowKind::Raw => {
                leaf.push(range, PieceKind::Text(Style::syntax()));
            }
            Event::Text(shown) if text[range.clone()] == *shown => {
                leaf.push(range, PieceKind::Text(style));
            }
            Event::Text(shown) => leaf.push(range, PieceKind::Replaced(shown.into_string(), style)),
            Event::Code(shown) => {
                let style = Style { code: true, ..style };
                leaf.content.elements.push(range.clone());
                let source = &text[range.clone()];
                let ticks = source.bytes().take_while(|b| *b == b'`').count();
                let inner = range.start + ticks..range.end - ticks;
                match text[inner.clone()].find(&*shown) {
                    Some(at) => {
                        let start = inner.start + at;
                        leaf.push(start..start + shown.len(), PieceKind::Text(style));
                    }
                    None => leaf.push(inner, PieceKind::Replaced(shown.into_string(), style)),
                }
                leaf.range.end = leaf.range.end.max(range.end);
            }
            Event::SoftBreak => leaf.push(range, PieceKind::Replaced(" ".into(), style)),
            Event::HardBreak => leaf.push(range, PieceKind::Replaced("\n".into(), style)),
            Event::Html(html) => {
                let line = html.trim();
                match tags::image(line) {
                    // An `<img>` alone on its line is HTML to CommonMark, but a
                    // picture to anyone writing one.
                    Some(image) if leaf.content.pieces.is_empty() => {
                        leaf.kind = RowKind::Paragraph;
                        let start = range.start + html.find('<').unwrap_or(0);
                        leaf.image(start..start + line.len(), image);
                    }
                    _ => leaf.push(range, PieceKind::Text(Style::syntax())),
                }
            }
            Event::InlineHtml(html) => inline_tag(text, leaf, &html, range),
            _ => leaf.push(range, PieceKind::Text(style)),
        }
    }

    fn element(&mut self, range: Range<usize>, change: impl FnOnce(&mut Style)) {
        let leaf = self.leaf_at(&range);
        let mut style = leaf.style();
        change(&mut style);
        leaf.open_element(range, style, None);
    }

    /// The open leaf. Tight list items have text without a paragraph around it,
    /// so one is started here if needed.
    fn leaf_at(&mut self, range: &Range<usize>) -> &mut Leaf {
        if self.leaf.is_none() {
            self.open_leaf(RowKind::Paragraph, range.clone());
        }
        self.leaf.as_mut().unwrap()
    }

    fn open_leaf(&mut self, kind: RowKind, range: Range<usize>) {
        self.close_leaf();
        self.leaf = Some(Leaf {
            kind,
            marker: self.marker.take(),
            range,
            content: Content::default(),
            cells: vec![],
            open: vec![],
            in_image: false,
            fenced: false,
        });
    }

    fn close_leaf(&mut self) {
        let Some(leaf) = self.leaf.take() else { return };
        let text = self.text;
        let own = text[leaf.range.clone()].trim_end_matches('\n');
        let last_line = own.split('\n').skip(1).last().unwrap_or("");
        let fence = last_line.trim_start_matches(|c: char| c == '>' || c.is_whitespace());
        let closed = leaf.fenced && (fence.starts_with("```") || fence.starts_with("~~~"));

        let start = text[..leaf.range.start].rfind('\n').map_or(0, |i| i + 1);
        // While a fence is still open, everything to the end is code, including
        // the empty line being typed on.
        let end = if leaf.fenced && !closed && leaf.range.end == text.len() {
            text.len()
        } else {
            line_end(text, leaf.range.start + own.len())
        };

        let mut kind = leaf.kind;
        let content = if matches!(kind, RowKind::Table { .. }) {
            leaf.cells
        } else {
            let mut content = Content { range: start..end, ..leaf.content };
            if leaf.range.start > start {
                let range = start..leaf.range.start;
                content.pieces.insert(0, Piece { range, kind: PieceKind::Prefix });
            }
            if let Some(last) = content.pieces.last_mut()
                && matches!(last.kind, PieceKind::Text(_))
            {
                // The line break before a closing fence belongs to the fence,
                // and one at the very end belongs to no row.
                if closed && text[last.range.clone()].ends_with('\n') {
                    last.range.end -= 1;
                }
                last.range.end = last.range.end.min(end);
                if last.range.is_empty() || last.range.start > end {
                    content.pieces.pop();
                }
            }
            tile(text, &mut content);
            if kind == RowKind::Raw
                && let Some((found, title)) = dropdown(text, &content)
            {
                kind = found;
                retitle(&mut content, title);
            }
            vec![content]
        };
        self.rows.push(Row {
            range: start..end,
            kind,
            containers: self.containers.clone(),
            marker: leaf.marker,
            content,
        });
    }
}

/// Is this HTML the start or end of a block that folds? If it is the start,
/// also where its title is.
fn dropdown(text: &str, content: &Content) -> Option<(RowKind, Range<usize>)> {
    let written = |p: &&Piece| p.kind != PieceKind::Prefix;
    let pieces: Vec<&Piece> = content.pieces.iter().filter(written).collect();
    let (from, to) = (pieces.first()?.range.start, pieces.last()?.range.end);
    let html = &text[from..to];
    if html.trim() == "</details>" {
        return Some((RowKind::DetailsEnd, to..to));
    }
    let tags = tags::scan(html);
    let [details, summary, end] = tags.as_slice() else { return None };
    let named = |t: &tags::Tag<'_>, name: &str, closing| t.name == name && t.closing == closing;
    let title = summary.range.end..end.range.start;
    // Nothing but the tags and the title, which is one line.
    let blank = |s: &str| s.chars().all(|c| c == '>' || c.is_whitespace());
    let fits = named(details, "details", false)
        && named(summary, "summary", false)
        && named(end, "summary", true)
        && blank(&html[..details.range.start])
        && blank(&html[details.range.end..summary.range.start])
        && blank(&html[end.range.end..])
        && !html[title.clone()].contains(['\n', '<']);
    let open = details.attributes.split_whitespace().any(|a| a == "open" || a.starts_with("open="));
    fits.then(|| (RowKind::Summary { open }, from + title.start..from + title.end))
}

/// Show the title as words and nothing else. The tags are drawn as a
/// triangle and a line, and are edited in the source view: were they shown
/// here, a cursor moving through could land before them.
fn retitle(content: &mut Content, title: Range<usize>) {
    let mut pieces = Vec::with_capacity(content.pieces.len() + 2);
    for piece in content.pieces.drain(..) {
        if piece.kind == PieceKind::Prefix {
            pieces.push(piece);
            continue;
        }
        let Range { start, end } = piece.range;
        let inside = title.start.clamp(start, end)..title.end.clamp(start, end);
        for (range, kind) in [
            (start..inside.start, PieceKind::Prefix),
            (inside.clone(), PieceKind::Text(Style::default())),
            (inside.end..end, PieceKind::Prefix),
        ] {
            // An empty title still needs a place for the cursor.
            let place = matches!(kind, PieceKind::Text(_))
                && title.is_empty()
                && start < title.start
                && title.start < end;
            if !range.is_empty() || place {
                pieces.push(Piece { range, kind });
            }
        }
    }
    content.pieces = pieces;
}

/// One of our tags, or HTML that stays visible.
fn inline_tag(text: &str, leaf: &mut Leaf, html: &str, range: Range<usize>) {
    let style = leaf.style();
    if let Some(image) = tags::image(html) {
        return leaf.image(range, image);
    }
    if let Some(name) = tags::closing(html) {
        let open = leaf
            .open
            .iter()
            .rposition(|o| o.tag.as_deref() == Some(name))
            // Tags cannot close across Markdown elements.
            .filter(|&i| leaf.open[i..].iter().all(|o| o.tag.is_some()));
        return match open {
            Some(at) => {
                let element = leaf.open[at].element;
                leaf.content.elements[element].end = range.end;
                leaf.open.truncate(at);
                leaf.push(range, PieceKind::Syntax(Some(element)));
            }
            None => leaf.push(range, PieceKind::Text(Style::syntax())),
        };
    }
    let (name, attributes) = tags::opening(html);
    if name == "br" {
        return leaf.push(range, PieceKind::Replaced("\n".into(), style));
    }
    let limit = leaf.range.end.max(range.end);
    let closed = text[range.end..limit].contains(&format!("</{name}>"));
    match tags::styled(name, attributes, style) {
        Some(style) if closed => {
            let element = leaf.open_element(range.clone(), style, Some(name.to_owned()));
            leaf.push(range, PieceKind::Syntax(Some(element)));
        }
        _ => leaf.push(range, PieceKind::Text(Style::syntax())),
    }
}

fn line_end(text: &str, at: usize) -> usize {
    text[at..].find('\n').map_or(text.len(), |i| at + i)
}

/// Ignore the padding and pipes around a cell's text.
fn trim_cell(text: &str, cell: &mut Content) {
    let source = &text[cell.range.clone()];
    let padding = |c: char| c == '|' || c.is_whitespace();
    let lead = source.len() - source.trim_start_matches(padding).len();
    let inner = source.trim_matches(padding).len();
    let start = cell.range.start;
    cell.range = if inner == 0 {
        // Empty: the cursor goes just after the pipe and its space.
        let at = start + source.chars().take(1).map(char::len_utf8).sum::<usize>();
        at..at
    } else {
        start + lead..start + lead + inner
    };
    for piece in &cell.pieces {
        cell.range.start = cell.range.start.min(piece.range.start);
        cell.range.end = cell.range.end.max(piece.range.end);
    }
}

/// Make the pieces cover the whole range. What the parser skipped is syntax, or
/// prefix where it follows a line break.
fn tile(text: &str, content: &mut Content) {
    let mut pieces: Vec<Piece> = Vec::with_capacity(content.pieces.len() + 4);
    let elements = &content.elements;
    let fill = |pieces: &mut Vec<Piece>, from: usize, to: usize| {
        let skipped = &text[from..to];
        let line_start = from > 0 && text.as_bytes()[from - 1] == b'\n';
        let blank = skipped.chars().all(|c| c != '\n' && (c == '>' || c.is_whitespace()));
        if line_start && blank {
            return pieces.push(Piece { range: from..to, kind: PieceKind::Prefix });
        }
        // Several elements may start or end here, each owning its own part.
        let mut at = from;
        while at < to {
            let ends = elements.iter().flat_map(|e| [e.start, e.end]);
            let next = ends.filter(|p| *p > at && *p < to).min().unwrap_or(to);
            let owner = elements
                .iter()
                .enumerate()
                .filter(|(_, e)| e.start <= at && e.end >= next)
                .min_by_key(|(_, e)| e.end - e.start);
            let kind = PieceKind::Syntax(owner.map(|(i, _)| i));
            pieces.push(Piece { range: at..next, kind });
            at = next;
        }
    };
    let mut at = content.range.start;
    for piece in content.pieces.drain(..) {
        if piece.range.start < at || piece.range.end > content.range.end {
            continue;
        }
        if piece.range.start > at {
            fill(&mut pieces, at, piece.range.start);
        }
        at = piece.range.end;
        pieces.push(piece);
    }
    if at < content.range.end {
        fill(&mut pieces, at, content.range.end);
    }
    content.pieces = pieces;
}
