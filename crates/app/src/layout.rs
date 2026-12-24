//! Lays out one row: fonts, line breaking, images, tables.
//!
//! Everything is measured from the row's own top and first byte, so a layout
//! stays valid when the text above it changes.

use std::ops::Range;
use std::path::PathBuf;

use markdown_core::code;
use markdown_core::parse::{Align, Container, Content, Image, Marker, Row, RowKind, Side, Style};
use markdown_core::view::{self, Shown};
use parley::{
    Alignment, AlignmentOptions, FloatedBox, FontContext, FontFamily, FontStyle, FontWeight,
    InlineBox, Layout, LayoutContext, LineHeight, PositionedLayoutItem, StyleProperty, VerticalAlign,
    YieldData,
};

use crate::card::Held;
use crate::images::Images;
use crate::theme::{self, Color, Theme};

const FONT_CONTENT: &str = "Georgia, 'Segoe UI', serif";
/// Not Cascadia Code, which joins characters such as `/>` into one symbol.
const FONT_MONO: &str = "'Cascadia Mono', Consolas, monospace";

const TEXT_SIZE: f32 = 16.0;
const CODE_SIZE: f32 = 13.5;
const LINE_HEIGHT: f32 = 1.7;
/// Text narrower than this beside an image moves below it instead.
const MIN_WRAP_WIDTH: f32 = 140.0;
const IMAGE_MARGIN: f32 = 14.0;

/// Paint for a run of text.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Ink {
    pub color: Color,
    pub background: Option<Color>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl Rect {
    pub fn contains(&self, x: f32, y: f32) -> bool {
        x >= self.x && x < self.x + self.w && y >= self.y && y < self.y + self.h
    }
}

/// A floating image still taking up space, relative to the current row's top.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Float {
    side: Side,
    width: f32,
    top: f32,
    bottom: f32,
}

#[derive(Clone, Debug)]
pub struct Picture {
    /// Which of the text's pictures it is, in source order.
    pub id: usize,
    pub rect: Rect,
    pub path: Option<PathBuf>,
    pub alt: String,
    /// It is somewhere online and has not been allowed.
    pub held: Option<Held>,
}

/// One block of flowing text. Tables have one per cell.
pub struct TextBox {
    pub x: f32,
    pub y: f32,
    /// Area that clicks belong to: the whole cell, in tables.
    pub area: Rect,
    pub shown: Shown,
    pub layout: Layout<Ink>,
    pub pictures: Vec<Picture>,
    /// Source range, relative to the row.
    pub range: Range<usize>,
}

pub struct RowLayout {
    /// Where the row started in the source when this was laid out. Positions in
    /// each box's `shown` count from there.
    pub base: usize,
    pub height: f32,
    pub boxes: Vec<TextBox>,
    /// Column edges and row edges of a table.
    pub grid: Option<(Vec<f32>, Vec<f32>)>,
    /// For a table too wide to show at once.
    pub pan: Option<Pan>,
    /// Left edge of the row's text.
    pub indent: f32,
    pub floats_in: Vec<Float>,
    pub floats_out: Vec<Float>,
    /// Where a block of code names its language, and what it says.
    pub language: Option<(Rect, String)>,
}

/// A table seen through a window narrower than itself.
#[derive(Clone, Copy, Debug)]
pub struct Pan {
    /// Left edge and width of what can be seen, from the text column's left.
    pub left: f32,
    pub view: f32,
    /// Width of the whole table.
    pub content: f32,
    /// How far along it has been scrolled.
    pub at: f32,
}

impl RowLayout {
    /// Scroll a wide table sideways, as far as it goes.
    pub fn pan_to(&mut self, at: f32) {
        let Some(pan) = &mut self.pan else { return };
        let at = at.clamp(0.0, pan.content - pan.view).round();
        let by = pan.at - at;
        pan.at = at;
        for x in self.grid.iter_mut().flat_map(|(xs, _)| xs) {
            *x += by;
        }
        for text_box in &mut self.boxes {
            text_box.x += by;
            text_box.area.x += by;
        }
    }
}

/// Width a column of a scrolling table may have before its text wraps.
const COMFORTABLE: f32 = 130.0;

/// Widest a table spreads past the text column, before scaling.
const WIDEST_TABLE: f32 = 1200.0;

pub struct Engine {
    fonts: FontContext,
    context: LayoutContext<Ink>,
    pub scale: f32,
    pub theme: Theme,
    /// Every line in a fixed-width font, for the source view.
    pub source_mode: bool,
    /// Space beside the text column, on each side, that a table may use.
    pub spare: f32,
}

/// An image with its size on screen.
type Placed = (Image, (f32, f32));

struct Flow<'a> {
    kind: &'a RowKind,
    width: f32,
    align: Align,
    header: bool,
    floats: &'a [Float],
}

impl Engine {
    pub fn new(scale: f32) -> Self {
        Self {
            fonts: FontContext::new(),
            context: LayoutContext::new(),
            scale,
            theme: theme::LIGHT,
            source_mode: false,
            spare: 0.0,
        }
    }

    /// One for another document, without looking for fonts again.
    pub fn another(&self) -> Self {
        Self {
            fonts: self.fonts.clone(),
            context: LayoutContext::new(),
            scale: self.scale,
            theme: self.theme,
            source_mode: false,
            spare: 0.0,
        }
    }

    /// Width of the quote bars and list indents to the left of a row.
    pub fn indent(&self, containers: &[Container]) -> f32 {
        let widths = containers.iter().map(|c| match c {
            Container::Quote => 19.0,
            Container::Item => 26.0,
        });
        widths.sum::<f32>() * self.scale
    }

    pub fn line_height(&self) -> f32 {
        (TEXT_SIZE * LINE_HEIGHT * self.scale).round()
    }

    /// Rough height for a row that has not been laid out yet.
    pub fn estimate(&self, row: &Row, width: f32) -> f32 {
        let line = self.line_height();
        let length = row.range.len() as f32;
        let per_line = (width / (7.6 * self.scale)).max(10.0);
        match &row.kind {
            _ if self.source_mode => line * (length / per_line).ceil().max(1.0),
            RowKind::Blank { gap: true } => self.gap(),
            RowKind::Table { align } => {
                let rows = row.content.len() / align.len().max(1);
                rows as f32 * line * 1.3
            }
            // Lines are counted from length: near enough until it is seen.
            RowKind::Code { .. } => line * (length / 38.0).ceil() + 24.0 * self.scale,
            RowKind::Heading(_) => line * 1.7,
            _ => line * (length / per_line).ceil().max(1.0),
        }
    }

    fn gap(&self) -> f32 {
        (12.0 * self.scale).round()
    }

    /// `text` is the whole document.
    pub fn row(
        &mut self,
        text: &str,
        row: &Row,
        width: f32,
        floats_in: Vec<Float>,
        images: &mut Images,
    ) -> RowLayout {
        let s = self.scale;
        let base = row.range.start;
        let mut out = RowLayout {
            base,
            height: 0.0,
            boxes: vec![],
            grid: None,
            pan: None,
            indent: self.indent(&row.containers),
            floats_in: floats_in.clone(),
            floats_out: vec![],
            language: None,
        };
        let mut floats = floats_in;
        let inner = (width - out.indent).max(40.0 * s);

        match &row.kind {
            RowKind::Blank { gap: true } if !self.source_mode => {
                out.height = self.gap();
            }
            RowKind::DetailsEnd if !self.source_mode => {
                out.height = self.gap();
            }
            RowKind::Table { align } => {
                let top = clear(&mut floats);
                self.table(text, row, align, inner, top, images, &mut out);
            }
            kind => {
                let boxed = matches!(kind, RowKind::Code { .. });
                let (pad_x, pad_y) = if boxed { (14.0 * s, 11.0 * s) } else { (0.0, 0.0) };
                // Room for the triangle beside a dropdown's title.
                let title = matches!(kind, RowKind::Summary { .. }) && !self.source_mode;
                let before = if title { 20.0 * s } else { pad_x };
                let above = match kind {
                    RowKind::Heading(1 | 2) if base > 0 => 12.0 * s,
                    RowKind::Heading(_) if base > 0 => 6.0 * s,
                    _ => 0.0,
                };
                let top = above + if boxed { clear(&mut floats) } else { 0.0 };
                let mut header = 0.0;
                if let RowKind::Code { language } = kind
                    && !self.source_mode
                {
                    header = (24.0 * s).round();
                    let area = Rect {
                        x: out.indent + 8.0 * s,
                        y: top + 6.0 * s,
                        w: (150.0 * s).round(),
                        h: (22.0 * s).round(),
                    };
                    out.language = Some((area, language.clone()));
                }
                let shifted: Vec<Float> = floats
                    .iter()
                    .map(|f| Float { top: f.top - top, bottom: f.bottom - top, ..*f })
                    .collect();
                let flow = Flow {
                    kind,
                    width: inner - before - pad_x,
                    align: Align::Left,
                    header: false,
                    floats: &shifted,
                };
                let (mut text_box, height, added) =
                    self.flow(text, &row.content[0], flow, images);
                text_box.x = out.indent + before;
                text_box.y = top + pad_y + header;
                let below = if *kind == RowKind::Heading(1) { 5.0 * s } else { 0.0 };
                out.height = (top + height + header + 2.0 * pad_y + below).round();
                text_box.area = Rect { x: 0.0, y: 0.0, w: width, h: out.height };
                text_box.range = 0..row.range.len();
                floats.extend(
                    added.iter().map(|f| Float { top: f.top + top, bottom: f.bottom + top, ..*f }),
                );
                out.boxes.push(text_box);
            }
        }
        out.floats_out = floats
            .into_iter()
            .filter(|f| f.bottom > out.height)
            .map(|f| Float { top: f.top - out.height, bottom: f.bottom - out.height, ..f })
            .collect();
        out
    }

    #[expect(clippy::too_many_arguments)]
    fn table(
        &mut self,
        text: &str,
        row: &Row,
        align: &[Align],
        width: f32,
        top: f32,
        images: &mut Images,
        out: &mut RowLayout,
    ) {
        let s = self.scale;
        let columns = align.len().max(1);
        let (mut pad_x, pad_y) = (11.0 * s, 5.0 * s);
        // Share the width by content, but never below what the longest word
        // needs while there is room.
        let mut widest = vec![0f32; columns];
        let mut narrowest = vec![0f32; columns];
        for (i, content) in row.content.iter().enumerate() {
            let shown = view::show(text, content, None);
            let layout =
                self.build(&shown, &RowKind::Paragraph, i < columns, f32::INFINITY, images).0;
            let measured = layout.calculate_content_widths();
            let column = i % columns;
            widest[column] = widest[column].max(measured.max + 2.0 * pad_x + 1.0);
            narrowest[column] = narrowest[column].max(measured.min + 2.0 * pad_x + 1.0);
        }
        // A table may reach past the text column: to both sides, or only to the
        // right of a quote or list.
        let sides = if out.indent == 0.0 { 2.0 } else { 1.0 };
        let most = (width + sides * self.spare).min((WIDEST_TABLE * s).max(width));
        // With no room for the longest words, close the cells up first.
        if narrowest.iter().sum::<f32>() > most {
            let less = 5.0 * s;
            pad_x -= less;
            for w in widest.iter_mut().chain(&mut narrowest) {
                *w -= 2.0 * less;
            }
        }
        let total: f32 = widest.iter().sum();
        let least: f32 = narrowest.iter().sum();
        let view = total.clamp(width, most);
        let widths: Vec<f32> = if total <= view {
            widest.iter().map(|w| w * view / total).collect()
        } else if least < view {
            // Columns that need less than an equal share get what they need;
            // the rest divide what remains.
            let mut order: Vec<usize> = (0..columns).collect();
            order.sort_by(|a, b| widest[*a].total_cmp(&widest[*b]));
            let mut widths = vec![0.0; columns];
            let mut left = view;
            let mut reserved = least;
            for (done, c) in order.into_iter().enumerate() {
                reserved -= narrowest[c];
                let share = left / (columns - done) as f32;
                let limit = (left - reserved).max(narrowest[c]);
                let last = done + 1 == columns;
                widths[c] = if last { left } else { widest[c].min(share.max(narrowest[c])).min(limit) };
                left -= widths[c];
            }
            widths
        } else {
            // The table scrolls instead, with room enough that headings of a
            // few words do not stack up, and never narrower than the longest.
            let roomy = |(w, n): (&f32, &f32)| w.min(n.max(COMFORTABLE * s)).ceil();
            widest.iter().zip(&narrowest).map(roomy).collect()
        };

        let outward = if sides == 2.0 { ((view - width) / 2.0).round() } else { 0.0 };
        let start = out.indent - outward;
        let mut xs = vec![start];
        for w in &widths {
            xs.push((xs[xs.len() - 1] + w).round());
        }
        let content = xs[xs.len() - 1] - start;
        // A pixel or two of rounding is not worth a scroll bar.
        if content > view + 2.0 {
            out.pan = Some(Pan { left: start, view: view.round(), content, at: 0.0 });
        }
        let mut ys = vec![top];
        for (r, cells) in row.content.chunks(columns).enumerate() {
            let y = ys[r];
            let mut tallest = self.line_height();
            let first = out.boxes.len();
            for (c, content) in cells.iter().enumerate() {
                let flow = Flow {
                    kind: &RowKind::Paragraph,
                    width: (xs[c + 1] - xs[c] - 2.0 * pad_x).max(20.0 * s),
                    align: align.get(c).copied().unwrap_or(Align::Left),
                    header: r == 0,
                    floats: &[],
                };
                let (mut cell, height, _) =
                    self.flow(text, content, flow, images);
                cell.x = xs[c] + pad_x;
                cell.y = y + pad_y;
                cell.range =
                    content.range.start - row.range.start..content.range.end - row.range.start;
                tallest = tallest.max(height);
                out.boxes.push(cell);
            }
            let bottom = (y + tallest + 2.0 * pad_y).round();
            for (c, cell) in out.boxes[first..].iter_mut().enumerate() {
                cell.area = Rect { x: xs[c], y, w: xs[c + 1] - xs[c], h: bottom - y };
            }
            ys.push(bottom);
        }
        // Room underneath for the scroll bar.
        let bar = if out.pan.is_some() { (12.0 * s).round() } else { 0.0 };
        out.height = ys[ys.len() - 1] + 1.0 + bar;
        out.grid = Some((xs, ys));
    }

    /// Lay out text around `flow.floats`. Returns the height and any floating
    /// images it introduced.
    fn flow(
        &mut self,
        text: &str,
        content: &Content,
        flow: Flow<'_>,
        images: &mut Images,
    ) -> (TextBox, f32, Vec<Float>) {
        let s = self.scale;
        let shown = view::show(text, content, None);
        let (mut layout, placed) =
            self.build(&shown, flow.kind, flow.header, flow.width, images);

        let alignment = match flow.align {
            Align::Left => Alignment::Start,
            Align::Center => Alignment::Center,
            Align::Right => Alignment::End,
        };
        layout.set_alignment(alignment, AlignmentOptions::default());

        let mut floats = flow.floats.to_vec();
        let mut added = vec![];
        let mut pictures: Vec<Picture> = vec![];
        let floating = placed.iter().any(|(image, _)| image.float.is_some());

        if floats.is_empty() && !floating {
            layout.break_all_lines(Some(flow.width));
        } else {
            let mut lines = layout.break_lines();
            lines.state_mut().set_layout_max_advance(flow.width);
            loop {
                let mut y = lines.state().line_y() as f32;
                let (mut left, mut right) = insets(&floats, y);
                // Too narrow to read: drop below whichever image ends first.
                while (left > 0.0 || right > 0.0)
                    && flow.width - left - right < MIN_WRAP_WIDTH * s
                {
                    let next = floats
                        .iter()
                        .filter(|f| f.top <= y && f.bottom > y)
                        .map(|f| f.bottom)
                        .fold(f32::INFINITY, f32::min);
                    y = next.ceil();
                    (left, right) = insets(&floats, y);
                    lines.state_mut().set_line_y(f64::from(y));
                }
                lines.state_mut().set_line_x(left);
                lines.state_mut().set_line_max_advance(flow.width - left - right);
                match lines.break_next() {
                    Some(YieldData::LineBreak(_)) => {}
                    Some(YieldData::FloatedBox(found)) => {
                        let (image, (w, h)) = &placed[found.id as usize];
                        let side = image.float.unwrap_or(Side::Left);
                        let margin = IMAGE_MARGIN * s;
                        // Beside text already on this line there may be no room,
                        // so start under it.
                        let top = if found.advance + w + margin > flow.width - left - right {
                            y + self.line_height()
                        } else {
                            y
                        };
                        let (l, r) = insets(&floats, top);
                        let x = match side {
                            Side::Left => l,
                            Side::Right => flow.width - r - w,
                        };
                        let offset = 6.0 * s;
                        let float = Float {
                            side,
                            width: w + margin + if side == Side::Left { l } else { r },
                            top,
                            bottom: top + h + offset + 4.0 * s,
                        };
                        floats.push(float);
                        added.push(float);
                        let rect = Rect { x, y: top + offset, w: *w, h: *h };
                        let id = found.id as usize;
                        pictures.push(Picture { id, ..images.picture(image, rect) });
                    }
                    // Only happens with a height limit, which is never set.
                    Some(YieldData::MaxHeightExceeded(_)) | None => break,
                }
            }
            lines.finish();
        }
        let mut height = 0f32;
        for line in layout.lines() {
            height = height.max(line.metrics().block_max_coord);
            for item in line.items() {
                if let PositionedLayoutItem::InlineBox(b) = item {
                    let rect = Rect { x: b.x, y: b.y, w: b.width, h: b.height };
                    let id = b.id as usize;
                    pictures.push(Picture { id, ..images.picture(&placed[id].0, rect) });
                }
            }
        }
        // Nothing but a floating image: the next row starts beside it.
        if shown.text.is_empty() && !added.is_empty() {
            height = 0.0;
        }
        let text_box = TextBox {
            x: 0.0,
            y: 0.0,
            area: Rect::default(),
            shown,
            layout,
            pictures,
            range: 0..0,
        };
        (text_box, height, added)
    }

    /// Shape the text. Also returns each image with its size on screen.
    fn build(
        &mut self,
        shown: &Shown,
        kind: &RowKind,
        header: bool,
        width: f32,
        images: &mut Images,
    ) -> (Layout<Ink>, Vec<Placed>) {
        let s = self.scale;
        let mono = self.source_mode || matches!(kind, RowKind::Code { .. } | RowKind::Raw);
        let size = match kind {
            _ if mono => CODE_SIZE,
            RowKind::Heading(1) => TEXT_SIZE * 1.9,
            RowKind::Heading(2) => TEXT_SIZE * 1.5,
            RowKind::Heading(3) => TEXT_SIZE * 1.2,
            _ => TEXT_SIZE,
        };
        let heading = matches!(kind, RowKind::Heading(_));
        // A spacing tag anywhere in a paragraph spaces all of it.
        let spaced = shown.styles.iter().map(|(_, s)| s.line_spacing).fold(0.0, f32::max);
        let line_height = match () {
            _ if spaced > 0.0 && !self.source_mode => spaced,
            _ if heading => 1.35,
            _ => LINE_HEIGHT,
        };
        let theme = self.theme;

        let mut placed = vec![];
        for (_, image) in &shown.images {
            placed.push((image.clone(), images.size(image, width, s)));
        }

        let mut builder =
            self.context.ranged_builder(&mut self.fonts, &shown.text, 1.0, true);
        let family = if mono { FONT_MONO } else { FONT_CONTENT };
        builder.push_default(StyleProperty::FontFamily(FontFamily::from(family)));
        builder.push_default(StyleProperty::FontSize(size * s));
        builder.push_default(LineHeight::Absolute((size * line_height * s).round()));
        builder.push_default(StyleProperty::Brush(Ink { color: theme.text, background: None }));
        if heading || header || matches!(kind, RowKind::Summary { .. }) {
            builder.push_default(FontWeight::SEMI_BOLD);
        }
        for (range, style) in &shown.styles {
            let style = Style { spacing: style.spacing * s, ..*style };
            apply(&mut builder, range.clone(), style, theme, size * s, mono);
        }
        if let RowKind::Code { language } = kind
            && !self.source_mode
        {
            for (range, token) in code::highlight(language, &shown.text) {
                let ink = Ink { color: theme.code.of(token), background: None };
                builder.push(StyleProperty::Brush(ink), range);
            }
        }
        for (id, ((at, image), (_, (w, h)))) in shown.images.iter().zip(&placed).enumerate() {
            let id = id as u64;
            if image.float.is_some() {
                builder.push_floated_box(FloatedBox { id, index: *at });
            } else {
                builder.push_inline_box(InlineBox {
                    id,
                    index: *at,
                    width: *w,
                    height: *h,
                    baseline: None,
                    vertical_align: VerticalAlign::default(),
                });
            }
        }
        (builder.build(&shown.text), placed)
    }

    /// A single line of interface text.
    pub fn label(&mut self, text: &str, size: f32, color: Color) -> Layout<Ink> {
        let mut builder = self.context.ranged_builder(&mut self.fonts, text, 1.0, true);
        builder.push_default(StyleProperty::FontFamily(FontFamily::from("'Segoe UI', sans-serif")));
        builder.push_default(StyleProperty::FontSize(size * self.scale));
        builder.push_default(StyleProperty::Brush(Ink { color, background: None }));
        let mut layout = builder.build(text);
        layout.break_all_lines(None);
        layout
    }

    /// Interface text wrapped to a width.
    pub fn paragraph(&mut self, text: &str, size: f32, color: Color, width: f32) -> Layout<Ink> {
        let mut layout = self.label(text, size, color);
        layout.break_all_lines(Some(width));
        layout
    }

    /// What to draw beside a list item.
    pub fn marker(&mut self, marker: &Marker) -> Option<Layout<Ink>> {
        let text = match marker {
            Marker::Bullet => "•".to_owned(),
            Marker::Number(n) => format!("{n}."),
            Marker::Task(..) => return None,
        };
        let color = self.theme.muted;
        Some(self.label(&text, 15.0, color))
    }
}

fn apply(
    builder: &mut parley::RangedBuilder<'_, Ink>,
    range: Range<usize>,
    style: Style,
    theme: Theme,
    size: f32,
    mono: bool,
) {
    let mut ink = Ink { color: theme.text, background: None };
    if style.bold {
        builder.push(FontWeight::BOLD, range.clone());
    }
    if style.italic {
        builder.push(FontStyle::Italic, range.clone());
    }
    if style.strike {
        builder.push(StyleProperty::Strikethrough(true), range.clone());
    }
    if style.underline {
        builder.push(StyleProperty::Underline(true), range.clone());
    }
    if style.spacing != 0.0 {
        builder.push(StyleProperty::LetterSpacing(style.spacing), range.clone());
    }
    if style.link {
        ink.color = theme.link;
    }
    if let Some([r, g, b]) = style.color {
        ink.color = theme.readable(Color::rgb(r, g, b));
    }
    if style.syntax {
        ink.color = theme.muted;
    }
    if style.mark {
        let own = style.mark_color.map(|[r, g, b]| theme.tint(Color::rgb(r, g, b)));
        ink.background = Some(own.unwrap_or(theme.mark));
    }
    if style.raise != 0 {
        let align = if style.raise > 0 { VerticalAlign::SUPER } else { VerticalAlign::SUB };
        builder.push(StyleProperty::VerticalAlign(align), range.clone());
        builder.push(StyleProperty::FontSize(size * 0.72), range.clone());
    }
    if style.code && !mono {
        builder.push(StyleProperty::FontFamily(FontFamily::from(FONT_MONO)), range.clone());
        builder.push(StyleProperty::FontSize(size * 0.86), range.clone());
        ink.background = Some(theme.panel);
    }
    builder.push(StyleProperty::Brush(ink), range);
}

/// Width taken on each side at height `y`.
fn insets(floats: &[Float], y: f32) -> (f32, f32) {
    let (mut left, mut right) = (0f32, 0f32);
    for f in floats.iter().filter(|f| f.top <= y + 0.5 && f.bottom > y + 0.5) {
        match f.side {
            Side::Left => left = left.max(f.width),
            Side::Right => right = right.max(f.width),
        }
    }
    (left, right)
}

/// Height needed to get below every float, which then no longer matter.
fn clear(floats: &mut Vec<Float>) -> f32 {
    let bottom = floats.iter().map(|f| f.bottom).fold(0.0, f32::max);
    floats.clear();
    bottom.ceil()
}
