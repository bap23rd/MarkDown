//! Draws the editor into a pixel buffer.
//!
//! Drawing is recorded first. Each thin strip of the window is then compared
//! with the frame before, and only strips that differ are turned into pixels.

use std::hash::{DefaultHasher, Hash, Hasher};
use std::ops::Range;
use std::sync::Arc;

use markdown_core::parse::{Container, Marker, Row, RowKind};
use parley::{Affinity, Cursor, Layout, PositionedLayoutItem, Selection};

use vello_cpu::kurbo::{Affine, BezPath, PathEl, Rect as Area, RoundedRect, Shape, Stroke};
use vello_cpu::peniko::{self, FontData, ImageSampler};
use vello_cpu::{
    Glyph, Image, ImageSource, Pixmap, PixmapMut, RasterizerSettings, RenderContext, Resources,
};

use crate::card::Held;
use crate::editor::Editor;
use crate::layout::{Ink, Rect, RowLayout};
use crate::theme::{Color, Theme};

/// Height of the strips compared between frames.
const STRIP: usize = 8;

pub struct Painter {
    context: RenderContext,
    resources: Resources,
    pub pixmap: Pixmap,
    frame: Frame,
    /// Kept so that a picture's address cannot be reused while it is compared.
    before: Frame,
    /// What each strip holds, as a hash of everything drawn in it.
    strips: Vec<u64>,
    clip: Area,
    changed: Vec<Range<usize>>,
}

#[derive(Default)]
struct Frame {
    marks: Vec<Mark>,
    glyphs: Vec<Glyph>,
    coords: Vec<i16>,
}

/// One thing to draw, and where it can leave pixels.
struct Mark {
    ink: Drawn,
    clip: Area,
    strips: Range<usize>,
}

enum Drawn {
    Fill(Area, peniko::Color),
    Path(BezPath, peniko::Color),
    Line(BezPath, f64, peniko::Color),
    Text(Box<Run>),
    Picture(Area, Arc<Pixmap>),
}

struct Run {
    at: (f64, f64),
    font: FontData,
    size: f32,
    glyphs: Range<usize>,
    coords: Range<usize>,
    color: peniko::Color,
}

impl Painter {
    pub fn new(width: u32, height: u32) -> Self {
        let clamp = |n: u32| n.clamp(1, u32::from(u16::MAX)) as u16;
        let (width, height) = (clamp(width), clamp(height));
        Self {
            context: RenderContext::new(width, height),
            resources: Resources::new(),
            pixmap: Pixmap::new(width, height),
            frame: Frame::default(),
            before: Frame::default(),
            strips: vec![],
            clip: Area::ZERO,
            changed: vec![],
        }
    }

    /// Rows of pixels that the last `finish` drew again.
    pub fn changed(&self) -> &[Range<usize>] {
        &self.changed
    }

    pub fn begin(&mut self, background: Color) {
        std::mem::swap(&mut self.frame, &mut self.before);
        self.frame.marks.clear();
        self.frame.glyphs.clear();
        self.frame.coords.clear();
        let (w, h) = (f32::from(self.pixmap.width()), f32::from(self.pixmap.height()));
        let all = Rect { x: 0.0, y: 0.0, w, h };
        self.clip = area(all);
        self.fill(all, background);
    }

    pub fn finish(&mut self) {
        let height = usize::from(self.pixmap.height());
        let mut strips = vec![DefaultHasher::default(); height.div_ceil(STRIP)];
        for mark in &self.frame.marks {
            let hash = self.frame.hash(mark);
            for strip in &mut strips[mark.strips.clone()] {
                strip.write_u64(hash);
            }
        }
        let strips: Vec<u64> = strips.iter().map(Hasher::finish).collect();

        self.changed.clear();
        for (i, strip) in strips.iter().enumerate() {
            if self.strips.get(i) == Some(strip) {
                continue;
            }
            match self.changed.last_mut() {
                // Going back for a small gap costs more than drawing it.
                Some(last) if last.end + 2 >= i => last.end = i + 1,
                _ => self.changed.push(i..i + 1),
            }
        }
        self.strips = strips;
        for i in 0..self.changed.len() {
            let strips = self.changed[i].clone();
            let rows = strips.start * STRIP..(strips.end * STRIP).min(height);
            self.render(&strips, &rows);
            self.changed[i] = rows;
        }
    }

    /// Turn some rows of the recorded frame into pixels.
    fn render(&mut self, strips: &Range<usize>, rows: &Range<usize>) {
        let context = &mut self.context;
        context.reset();
        let (width, height) = (self.pixmap.width(), self.pixmap.height());
        let whole = Area::new(0.0, 0.0, f64::from(width), f64::from(height));
        let band = Area::new(0.0, rows.start as f64, whole.x1, rows.end as f64);
        let mut clip = whole;
        for mark in &self.frame.marks {
            if mark.strips.start >= strips.end || mark.strips.end <= strips.start {
                continue;
            }
            if mark.clip != clip {
                if clip != whole {
                    context.pop_clip();
                }
                clip = mark.clip;
                if clip != whole {
                    context.push_clip_rect(&clip);
                }
            }
            match &mark.ink {
                Drawn::Fill(rect, color) => {
                    context.set_paint(*color);
                    context.fill_rect(&rect.intersect(band));
                }
                Drawn::Path(path, color) => {
                    context.set_paint(*color);
                    context.fill_path(path);
                }
                Drawn::Line(path, width, color) => {
                    context.set_paint(*color);
                    context.set_stroke(Stroke::new(*width));
                    context.stroke_path(path);
                }
                Drawn::Text(run) => {
                    context.set_transform(Affine::translate(run.at));
                    context.set_paint(run.color);
                    // A font that cannot be drawn leaves a gap rather than a crash.
                    let _ = context
                        .glyph_run(&mut self.resources, &run.font)
                        .font_size(run.size)
                        .hint(true)
                        // The cache would save half a millisecond a page and cost
                        // 64 MB, a size the library fixes.
                        .atlas_cache(false)
                        .normalized_coords(&self.frame.coords[run.coords.clone()])
                        .fill_glyphs(self.frame.glyphs[run.glyphs.clone()].iter().copied());
                    context.reset_transform();
                }
                Drawn::Picture(rect, pixels) => {
                    context.set_transform(Affine::translate((rect.x0, rect.y0)));
                    context.set_paint(Image {
                        image: ImageSource::Pixmap(pixels.clone()),
                        sampler: ImageSampler::default(),
                    });
                    context.fill_rect(&Area::new(0.0, 0.0, rect.width(), rect.height()));
                    context.reset_transform();
                }
            }
        }
        if clip != whole {
            context.pop_clip();
        }
        context.flush();
        let line = usize::from(width) * 4;
        let pixels = &mut self.pixmap.data_as_u8_slice_mut()[rows.start * line..rows.end * line];
        let target = PixmapMut::new(width, rows.len() as u16, pixels).expect("whole rows");
        let settings =
            RasterizerSettings { offset: (0, -(rows.start as i32)), ..RasterizerSettings::default() };
        context.render_with(target, &mut self.resources, settings);
    }

    /// Record something that stays between `top` and `bottom`.
    fn mark(&mut self, ink: Drawn, top: f64, bottom: f64) {
        let (top, bottom) = (top.max(self.clip.y0), bottom.min(self.clip.y1));
        if top >= bottom || self.clip.x0 >= self.clip.x1 {
            return;
        }
        let strips = top as usize / STRIP..(bottom.ceil() as usize).div_ceil(STRIP);
        self.frame.marks.push(Mark { ink, clip: self.clip, strips });
    }

    fn path(&mut self, path: BezPath, color: Color) {
        let bounds = path.bounding_box();
        self.mark(Drawn::Path(path, paint(color)), bounds.y0, bounds.y1);
    }

    fn stroke(&mut self, path: BezPath, width: f64, color: Color) {
        let bounds = path.bounding_box().inflate(2.0 * width, 2.0 * width);
        self.mark(Drawn::Line(path, width, paint(color)), bounds.y0, bounds.y1);
    }

    /// Draw a document into part of the window.
    pub fn page(&mut self, editor: &mut Editor, place: Rect) {
        let theme = editor.engine.theme;
        let visible = editor.visible();
        let outside = self.narrow(place);
        // A floating image can hang below its own row, so draw those too.
        for i in visible.start.saturating_sub(12)..visible.end {
            self.row(editor, i, place, theme);
        }
        if let Some(thumb) = scroll_thumb(editor, place.w) {
            let thumb = Rect { x: place.x + thumb.x, y: place.y + thumb.y, ..thumb };
            self.rounded(thumb, thumb.w / 2.0, theme.border);
        }
        self.clip = outside;
    }

    fn row(&mut self, editor: &mut Editor, i: usize, place: Rect, theme: Theme) {
        let s = editor.engine.scale;
        let line = editor.engine.line_height();
        let column = editor.width - 2.0 * editor.column_left();
        let left = place.x + editor.column_left();
        let selection = editor.selection();
        let Some((row, layout, top)) = editor.drawn(i) else { return };
        let top = place.y + top;
        let matches = {
            let all = &editor.highlights;
            let first = all.partition_point(|m| m.end <= row.range.start);
            let last = all.partition_point(|m| m.start < row.range.end);
            &all[first..last.max(first)]
        };
        let commented: Vec<_> = editor
            .commented
            .iter()
            .filter(|(m, _)| m.end > row.range.start && m.start < row.range.end)
            .cloned()
            .collect();
        let marker = row.marker.clone();
        let indent = left + layout.indent;
        let language = layout.language.clone();

        // A wide table shows only through its window.
        let window = layout.pan.map(|pan| Rect {
            x: left + pan.left,
            y: top,
            w: pan.view + s.round().max(1.0),
            h: layout.height,
        });
        let outside = window.map(|window| self.narrow(window));
        self.backdrop(row, layout, left, top, column, s, theme);
        let (depth, open) = editor.folding(i);
        // A line beside what is inside each dropdown.
        for level in 0..depth.min(3) {
            let x = left - (10.0 + 6.0 * f32::from(level)) * s;
            let bar = Rect { x: x.round(), y: top, w: (2.0 * s).round(), h: layout.height };
            self.fill(bar, theme.border);
        }
        if let Some(open) = open {
            let y = top + layout.boxes.first().map_or(0.0, |b| b.y) + line / 2.0;
            self.triangle(indent + 7.0 * s, y, 4.5 * s, open, theme.muted);
        }
        let mut wanted = vec![];
        for text_box in &layout.boxes {
            let (x, y) = (left + text_box.x, top + text_box.y);
            let marked = commented.iter().map(|(m, active)| {
                (m, if *active { theme.comment_active } else { theme.comment })
            });
            let bands = marked.chain(matches.iter().map(|m| (m, theme.found)));
            for (range, color) in bands.chain([(&selection, theme.selection)]) {
                let place = |p: usize| {
                    let (start, end) = (text_box.range.start, text_box.range.end);
                    let relative = p.saturating_sub(row.range.start).clamp(start, end);
                    let shown = text_box.shown.to_shown(layout.base + relative);
                    Cursor::from_byte_index(&text_box.layout, shown, Affinity::Downstream)
                };
                let (from, to) = (place(range.start), place(range.end));
                if from.index() == to.index() {
                    continue;
                }
                for (area, _) in Selection::new(from, to).geometry(&text_box.layout) {
                    let rect = Rect {
                        x: x + area.x0 as f32,
                        y: y + area.y0 as f32,
                        w: (area.x1 - area.x0) as f32,
                        h: (area.y1 - area.y0) as f32,
                    };
                    self.fill(rect, color);
                }
            }
            self.text(&text_box.layout, x, y, theme.text);
            for picture in &text_box.pictures {
                let r = picture.rect;
                wanted.push((Rect { x: x + r.x, y: y + r.y, ..r }, picture.clone()));
            }
        }

        for (rect, picture) in wanted {
            let on_screen = rect.y < place.y + place.h && rect.y + rect.h > place.y;
            if !on_screen {
                continue;
            }
            let pixels =
                picture.path.as_ref().and_then(|p| editor.images.pixels(p, rect.w, rect.h));
            match pixels {
                Some(pixels) => self.picture(rect, pixels),
                None => {
                    self.fill(rect, theme.panel);
                    // The shell fills in the ones that ask.
                    let asks = picture.held.is_some_and(|held| held != Held::Never);
                    if picture.path.is_none() && !asks {
                        let state = if picture.held.is_some() { "Online image, not loaded" } else { "Image not available" };
                        let text = format!("{state}: {}", picture.alt);
                        let label = editor.engine.label(&text, 12.0, theme.muted);
                        let outside = self.narrow(rect);
                        let y = rect.y + (rect.h - label.height()) / 2.0;
                        self.text(&label, rect.x + 10.0 * s, y, theme.muted);
                        self.clip = outside;
                    }
                }
            }
        }

        if let Some(outside) = outside {
            self.clip = outside;
        }
        if let Some((track, thumb)) = editor.pan_bar(i) {
            let shift = place.y - editor.scroll;
            let moved = |r: Rect| Rect { x: place.x + r.x, y: r.y + shift, ..r };
            self.rounded(moved(track), track.h / 2.0, theme.panel);
            self.rounded(moved(thumb), thumb.h / 2.0, theme.border);
        }

        if let Some((area, language)) = language {
            let area = Rect { x: left + area.x, y: top + area.y, ..area };
            let thick = s.round().max(1.0);
            self.rounded(area, 4.0 * s, theme.border);
            let inner = Rect {
                x: area.x + thick,
                y: area.y + thick,
                w: area.w - 2.0 * thick,
                h: area.h - 2.0 * thick,
            };
            self.rounded(inner, 3.0 * s, theme.background);
            let name = if language.is_empty() { "plain text" } else { &language };
            let name = editor.engine.label(name, 12.0, theme.muted);
            let y = area.y + (area.h - name.height()) / 2.0;
            self.clip(inner, |painter| painter.text(&name, area.x + 8.0 * s, y, theme.muted));
        }
        if editor.engine.source_mode {
            return;
        }
        match marker {
            Some(Marker::Task(done, _)) => {
                let size = 14.0 * s;
                let rect = Rect { x: indent - 22.0 * s, y: top + (line - size) / 2.0, w: size, h: size };
                self.checkbox(rect, done, s, theme);
            }
            Some(marker) => {
                if let Some(label) = editor.engine.marker(&marker) {
                    let y = top + (line - label.height()) / 2.0;
                    self.text(&label, indent - label.width() - 9.0 * s, y, theme.muted);
                }
            }
            None => {}
        }
    }

    /// What goes behind a row's text.
    #[expect(clippy::too_many_arguments)]
    fn backdrop(
        &mut self,
        row: &Row,
        layout: &RowLayout,
        left: f32,
        top: f32,
        column: f32,
        s: f32,
        theme: Theme,
    ) {
        let mut x = left;
        for container in &row.containers {
            match container {
                Container::Quote => {
                    let bar = Rect { x, y: top, w: (3.0 * s).round(), h: layout.height };
                    self.fill(bar, theme.border);
                    x += 19.0 * s;
                }
                Container::Item => x += 26.0 * s,
            }
        }
        let inner = left + column - x;
        match &row.kind {
            RowKind::Code { .. } => {
                let header = if layout.language.is_some() { (24.0 * s).round() } else { 0.0 };
                let y = top + layout.boxes.first().map_or(0.0, |b| b.y) - 11.0 * s - header;
                let bottom = top + layout.height;
                let rect = Rect { x, y, w: inner, h: bottom - y };
                self.rounded(rect, 6.0 * s, theme.panel);
            }
            RowKind::Heading(1) => {
                let y = top + layout.height - (2.0 * s).round();
                self.fill(Rect { x, y, w: inner, h: s.round().max(1.0) }, theme.border);
            }
            RowKind::Rule if layout.boxes.iter().all(|b| b.shown.text.is_empty()) => {
                let y = (top + layout.height / 2.0).round();
                self.fill(Rect { x, y, w: inner, h: s.round().max(1.0) }, theme.border);
            }
            _ => {}
        }
        if let Some((xs, ys)) = &layout.grid {
            let (x0, x1) = (left + xs[0], left + xs[xs.len() - 1]);
            let (y0, y1) = (top + ys[0], top + ys[ys.len() - 1]);
            if ys.len() > 1 {
                self.fill(Rect { x: x0, y: y0, w: x1 - x0, h: ys[1] - ys[0] }, theme.panel);
            }
            let thick = s.round().max(1.0);
            for x in xs {
                self.fill(Rect { x: left + x, y: y0, w: thick, h: y1 - y0 }, theme.border);
            }
            for y in ys {
                self.fill(Rect { x: x0, y: top + y, w: x1 - x0 + thick, h: thick }, theme.border);
            }
        }
    }

    /// Text with its highlights, underlines and strikethroughs.
    pub fn text(&mut self, layout: &Layout<Ink>, x: f32, y: f32, fallback: Color) {
        let (above, below) = (self.clip.y0 as f32, self.clip.y1 as f32);
        for line in layout.lines() {
            let metrics = line.metrics();
            if y + metrics.block_max_coord < above || y + metrics.block_min_coord > below {
                continue;
            }
            for item in line.items() {
                let PositionedLayoutItem::GlyphRun(run) = item else { continue };
                let ink = run.style().brush;
                if let Some(background) = ink.background {
                    let font = run.run().font_metrics();
                    let rect = Rect {
                        x: x + run.offset() - 1.0,
                        y: y + run.baseline() - font.ascent - 1.0,
                        w: run.advance() + 2.0,
                        h: font.ascent + font.descent + 2.0,
                    };
                    self.fill(rect, background);
                }
            }
            for item in line.items() {
                let PositionedLayoutItem::GlyphRun(run) = item else { continue };
                let style = run.style();
                let font = run.run();
                let color = if style.brush == Ink::default() { fallback } else { style.brush.color };
                let metrics = font.font_metrics();
                let (glyphs, coords) = (self.frame.glyphs.len(), self.frame.coords.len());
                let placed = run.positioned_glyphs().map(|g| Glyph { id: g.id, x: g.x, y: g.y });
                self.frame.glyphs.extend(placed);
                self.frame.coords.extend_from_slice(bytemuck::cast_slice(font.normalized_coords()));
                let ink = Run {
                    at: (f64::from(x), f64::from(y)),
                    font: font.font().clone(),
                    size: font.font_size(),
                    glyphs: glyphs..self.frame.glyphs.len(),
                    coords: coords..self.frame.coords.len(),
                    color: paint(color),
                };
                // Stacked accents can reach past the font's own limits.
                let spare = font.font_size() / 2.0;
                let top = y + run.baseline() - metrics.ascent - spare;
                let bottom = y + run.baseline() + metrics.descent + spare;
                self.mark(Drawn::Text(Box::new(ink)), f64::from(top), f64::from(bottom));
                let lines = [
                    (&style.underline, metrics.underline_offset, metrics.underline_size),
                    (&style.strikethrough, metrics.strikethrough_offset, metrics.strikethrough_size),
                ];
                for (decoration, offset, size) in lines {
                    if decoration.is_some() {
                        let y = y + (run.baseline() - offset).round();
                        let rect = Rect { x: x + run.offset(), y, w: run.advance(), h: size.max(1.0).round() };
                        self.fill(rect, color);
                    }
                }
            }
        }
    }

    fn picture(&mut self, rect: Rect, pixels: Arc<Pixmap>) {
        let place = area(Rect { x: rect.x.round(), y: rect.y.round(), ..rect });
        self.mark(Drawn::Picture(place, pixels), place.y0, place.y1);
    }

    /// Pointing right when closed, down when open.
    fn triangle(&mut self, x: f32, y: f32, r: f32, open: bool, color: Color) {
        let points = if open {
            [(x - r, y - r / 2.0), (x + r, y - r / 2.0), (x, y + r * 0.8)]
        } else {
            [(x - r / 2.0, y - r), (x + r * 0.8, y), (x - r / 2.0, y + r)]
        };
        let mut path = BezPath::new();
        path.move_to((f64::from(points[0].0), f64::from(points[0].1)));
        for (x, y) in &points[1..] {
            path.line_to((f64::from(*x), f64::from(*y)));
        }
        path.close_path();
        self.path(path, color);
    }

    fn checkbox(&mut self, rect: Rect, done: bool, s: f32, theme: Theme) {
        let shape = RoundedRect::from_rect(area(rect), f64::from(3.0 * s)).to_path(0.1);
        if done {
            self.path(shape, theme.text);
            let at = |x: f32, y: f32| (f64::from(rect.x + x * rect.w), f64::from(rect.y + y * rect.h));
            let mut tick = BezPath::new();
            tick.move_to(at(0.24, 0.52));
            tick.line_to(at(0.43, 0.71));
            tick.line_to(at(0.77, 0.31));
            self.stroke(tick, f64::from(1.8 * s), theme.background);
        } else {
            self.stroke(shape, f64::from(1.2 * s), theme.muted);
        }
    }

    pub fn rounded(&mut self, rect: Rect, radius: f32, color: Color) {
        self.path(RoundedRect::from_rect(area(rect), f64::from(radius)).to_path(0.1), color);
    }

    /// A tab joined to the page below it: no lower edge.
    pub fn tab(&mut self, rect: Rect, radius: f32, color: Color, border: Color, thick: f32) {
        let shape = |inset: f32| {
            let r = area(rect);
            let inset = f64::from(inset);
            let radii = (f64::from(radius), f64::from(radius), 0.0, 0.0);
            let r = Area::new(r.x0 + inset, r.y0 + inset, r.x1 - inset, r.y1);
            RoundedRect::from_rect(r, radii).to_path(0.1)
        };
        self.path(shape(0.0), border);
        self.path(shape(thick), color);
    }

    /// Darken what is drawn so far, behind something that wants an answer.
    pub fn dim(&mut self, rect: Rect) {
        let shape = area(rect).to_path(0.1);
        let ink = Drawn::Path(shape, peniko::Color::from_rgba8(0, 0, 0, 110));
        self.mark(ink, f64::from(rect.y), f64::from(rect.y + rect.h));
    }

    /// A soft edge under something that floats above the page.
    pub fn shadow(&mut self, rect: Rect, size: f32) {
        for step in 1..=4u8 {
            let grow = size * f32::from(step) / 4.0;
            let around = Rect {
                x: rect.x - grow / 2.0,
                y: rect.y,
                w: rect.w + grow,
                h: rect.h + grow,
            };
            let shape = RoundedRect::from_rect(area(around), f64::from(size)).to_path(0.1);
            let bounds = shape.bounding_box();
            let ink = Drawn::Path(shape, peniko::Color::from_rgba8(0, 0, 0, 12));
            self.mark(ink, bounds.y0, bounds.y1);
        }
    }

    pub fn line(&mut self, points: &[(f32, f32)], width: f32, color: Color) {
        let mut path = BezPath::new();
        for (i, (x, y)) in points.iter().enumerate() {
            let point = (f64::from(*x), f64::from(*y));
            if i == 0 { path.move_to(point) } else { path.line_to(point) }
        }
        self.stroke(path, f64::from(width), color);
    }

    /// An outline icon given as an SVG path on a 24 by 24 grid.
    pub fn icon(&mut self, path: &str, x: f32, y: f32, size: f32, color: Color) {
        let mut path = BezPath::from_svg(path).expect("icons are valid paths");
        let scale = f64::from(size) / 24.0;
        path.apply_affine(Affine::translate((f64::from(x), f64::from(y))) * Affine::scale(scale));
        self.stroke(path, 1.75 * scale, color);
    }

    /// Draw only what falls inside `rect`.
    pub fn clip(&mut self, rect: Rect, draw: impl FnOnce(&mut Self)) {
        let outside = self.narrow(rect);
        draw(self);
        self.clip = outside;
    }

    /// Clip to `rect` as well, returning the clip to put back afterwards.
    fn narrow(&mut self, rect: Rect) -> Area {
        let inside = self.clip.intersect(area(rect));
        std::mem::replace(&mut self.clip, inside)
    }

    pub fn fill(&mut self, rect: Rect, color: Color) {
        let rect = area(rect);
        self.mark(Drawn::Fill(rect, paint(color)), rect.y0, rect.y1);
    }
}

impl Frame {
    /// The same for two marks only if they draw the same thing.
    fn hash(&self, mark: &Mark) -> u64 {
        let mut state = DefaultHasher::default();
        let to = &mut state;
        let number = |to: &mut DefaultHasher, n: f64| to.write_u64(n.to_bits());
        let area = |to: &mut DefaultHasher, a: &Area| [a.x0, a.y0, a.x1, a.y1].map(|n| number(to, n));
        let color = |to: &mut DefaultHasher, c: &peniko::Color| c.to_rgba8().to_u32().hash(to);
        let path = |to: &mut DefaultHasher, path: &BezPath| {
            for part in path {
                std::mem::discriminant(&part).hash(to);
                let points = match part {
                    PathEl::MoveTo(a) | PathEl::LineTo(a) => vec![a],
                    PathEl::QuadTo(a, b) => vec![a, b],
                    PathEl::CurveTo(a, b, c) => vec![a, b, c],
                    PathEl::ClosePath => vec![],
                };
                for point in points {
                    number(to, point.x);
                    number(to, point.y);
                }
            }
        };
        area(to, &mark.clip);
        std::mem::discriminant(&mark.ink).hash(to);
        match &mark.ink {
            Drawn::Fill(rect, ink) => {
                area(to, rect);
                color(to, ink);
            }
            Drawn::Path(shape, ink) => {
                path(to, shape);
                color(to, ink);
            }
            Drawn::Line(shape, width, ink) => {
                path(to, shape);
                number(to, *width);
                color(to, ink);
            }
            Drawn::Text(run) => {
                number(to, run.at.0);
                number(to, run.at.1);
                run.font.data.id().hash(to);
                run.font.index.hash(to);
                run.size.to_bits().hash(to);
                color(to, &run.color);
                self.coords[run.coords.clone()].hash(to);
                for glyph in &self.glyphs[run.glyphs.clone()] {
                    glyph.id.hash(to);
                    to.write_u64(u64::from(glyph.x.to_bits()) << 32 | u64::from(glyph.y.to_bits()));
                }
            }
            Drawn::Picture(rect, pixels) => {
                area(to, rect);
                Arc::as_ptr(pixels).hash(to);
            }
        }
        state.finish()
    }
}

/// The draggable part of the scroll bar, if there is anything to scroll.
pub fn scroll_thumb(editor: &mut Editor, width: f32) -> Option<Rect> {
    let s = editor.engine.scale;
    let total = editor.content_height();
    let view = editor.height;
    if total <= view + 1.0 {
        return None;
    }
    let size = (view * view / total).max(32.0 * s);
    let y = editor.scroll / (total - view) * (view - size);
    Some(Rect { x: width - 10.0 * s, y, w: 6.0 * s, h: size })
}

fn area(r: Rect) -> Area {
    let (x, y) = (f64::from(r.x), f64::from(r.y));
    Area::new(x, y, x + f64::from(r.w), y + f64::from(r.h))
}

fn paint(c: Color) -> peniko::Color {
    peniko::Color::from_rgb8(c.r, c.g, c.b)
}
