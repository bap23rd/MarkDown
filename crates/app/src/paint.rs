//! Draws the editor into a pixel buffer.

use markdown_core::parse::{Container, Marker, Row, RowKind};
use parley::{Affinity, Cursor, Layout, PositionedLayoutItem, Selection};
use vello_cpu::kurbo::{Affine, BezPath, Rect as Area, RoundedRect, Shape, Stroke};
use vello_cpu::peniko::{self, ImageSampler};
use vello_cpu::{Glyph, Image, ImageSource, Pixmap, RenderContext, Resources};

use crate::editor::Editor;
use crate::layout::{Ink, Rect, RowLayout};
use crate::theme::{Color, Theme};

pub struct Painter {
    context: RenderContext,
    resources: Resources,
    pub pixmap: Pixmap,
}

impl Painter {
    pub fn new(width: u32, height: u32) -> Self {
        let clamp = |n: u32| n.clamp(1, u32::from(u16::MAX)) as u16;
        let (width, height) = (clamp(width), clamp(height));
        Self {
            context: RenderContext::new(width, height),
            resources: Resources::new(),
            pixmap: Pixmap::new(width, height),
        }
    }

    pub fn begin(&mut self, background: Color) {
        self.context.reset();
        let (w, h) = (f32::from(self.pixmap.width()), f32::from(self.pixmap.height()));
        self.fill(Rect { x: 0.0, y: 0.0, w, h }, background);
    }

    pub fn finish(&mut self) {
        self.context.flush();
        self.context.render(&mut self.pixmap, &mut self.resources);
    }

    /// Draw a document into part of the window.
    pub fn page(&mut self, editor: &mut Editor, place: Rect) {
        let theme = editor.engine.theme;
        let visible = editor.visible();
        self.context.push_clip_rect(&area(place));
        // A floating image can hang below its own row, so draw those too.
        for i in visible.start.saturating_sub(12)..visible.end {
            self.row(editor, i, place, theme);
        }
        if let Some(thumb) = scroll_thumb(editor, place.w) {
            let thumb = Rect { x: place.x + thumb.x, y: place.y + thumb.y, ..thumb };
            self.rounded(thumb, thumb.w / 2.0, theme.border);
        }
        self.context.pop_clip();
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
        let marker = row.marker.clone();
        let indent = left + layout.indent;

        self.backdrop(row, layout, left, top, column, s, theme);
        let mut wanted = vec![];
        for text_box in &layout.boxes {
            let (x, y) = (left + text_box.x, top + text_box.y);
            let bands = matches.iter().map(|m| (m, theme.found));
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
                    if picture.path.is_none() {
                        let text = format!("Image not found: {}", picture.alt);
                        let label = editor.engine.label(&text, 12.0, theme.muted);
                        self.context.push_clip_rect(&area(rect));
                        let y = rect.y + (rect.h - label.height()) / 2.0;
                        self.text(&label, rect.x + 10.0 * s, y, theme.muted);
                        self.context.pop_clip();
                    }
                }
            }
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
                let y = top + layout.boxes.first().map_or(0.0, |b| b.y) - 11.0 * s;
                let bottom = top + layout.height;
                let rect = Rect { x, y, w: inner, h: bottom - y };
                self.context.set_paint(paint(theme.panel));
                let path = RoundedRect::from_rect(area(rect), f64::from(6.0 * s)).to_path(0.1);
                self.context.fill_path(&path);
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
        self.context.set_transform(Affine::translate((f64::from(x), f64::from(y))));
        let bounds = f32::from(self.pixmap.height());
        for line in layout.lines() {
            let metrics = line.metrics();
            if y + metrics.block_max_coord < 0.0 || y + metrics.block_min_coord > bounds {
                continue;
            }
            for item in line.items() {
                let PositionedLayoutItem::GlyphRun(run) = item else { continue };
                let ink = run.style().brush;
                if let Some(background) = ink.background {
                    let font = run.run().font_metrics();
                    let rect = Rect {
                        x: run.offset() - 1.0,
                        y: run.baseline() - font.ascent - 1.0,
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
                self.context.set_paint(paint(color));
                let coords: &[i16] = bytemuck::cast_slice(font.normalized_coords());
                let glyphs = run.positioned_glyphs().map(|g| Glyph { id: g.id, x: g.x, y: g.y });
                // A font that cannot be drawn leaves a gap rather than a crash.
                let _ = self
                    .context
                    .glyph_run(&mut self.resources, font.font())
                    .font_size(font.font_size())
                    .hint(true)
                    // The cache would save half a millisecond a page and cost
                    // 64 MB, a size the library fixes.
                    .atlas_cache(false)
                    .normalized_coords(coords)
                    .fill_glyphs(glyphs);
                let metrics = font.font_metrics();
                let lines = [
                    (&style.underline, metrics.underline_offset, metrics.underline_size),
                    (&style.strikethrough, metrics.strikethrough_offset, metrics.strikethrough_size),
                ];
                for (decoration, offset, size) in lines {
                    if decoration.is_some() {
                        let y = (run.baseline() - offset).round();
                        let rect = Rect { x: run.offset(), y, w: run.advance(), h: size.max(1.0).round() };
                        self.fill(rect, color);
                    }
                }
            }
        }
        self.context.reset_transform();
    }

    fn picture(&mut self, rect: Rect, pixels: std::sync::Arc<Pixmap>) {
        let (x, y) = (f64::from(rect.x.round()), f64::from(rect.y.round()));
        self.context.set_transform(Affine::translate((x, y)));
        self.context.set_paint(Image {
            image: ImageSource::Pixmap(pixels),
            sampler: ImageSampler::default(),
        });
        self.context.fill_rect(&Area::new(0.0, 0.0, f64::from(rect.w), f64::from(rect.h)));
        self.context.reset_transform();
    }

    fn checkbox(&mut self, rect: Rect, done: bool, s: f32, theme: Theme) {
        let shape = RoundedRect::from_rect(area(rect), f64::from(3.0 * s)).to_path(0.1);
        if done {
            self.context.set_paint(paint(theme.text));
            self.context.fill_path(&shape);
            let at = |x: f32, y: f32| (f64::from(rect.x + x * rect.w), f64::from(rect.y + y * rect.h));
            let mut tick = BezPath::new();
            tick.move_to(at(0.24, 0.52));
            tick.line_to(at(0.43, 0.71));
            tick.line_to(at(0.77, 0.31));
            self.context.set_paint(paint(theme.background));
            self.context.set_stroke(Stroke::new(f64::from(1.8 * s)));
            self.context.stroke_path(&tick);
        } else {
            self.context.set_paint(paint(theme.muted));
            self.context.set_stroke(Stroke::new(f64::from(1.2 * s)));
            self.context.stroke_path(&shape);
        }
    }

    pub fn rounded(&mut self, rect: Rect, radius: f32, color: Color) {
        self.context.set_paint(paint(color));
        let shape = RoundedRect::from_rect(area(rect), f64::from(radius)).to_path(0.1);
        self.context.fill_path(&shape);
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
        self.context.set_paint(paint(border));
        self.context.fill_path(&shape(0.0));
        self.context.set_paint(paint(color));
        self.context.fill_path(&shape(thick));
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
            self.context.set_paint(peniko::Color::from_rgba8(0, 0, 0, 12));
            let shape = RoundedRect::from_rect(area(around), f64::from(size)).to_path(0.1);
            self.context.fill_path(&shape);
        }
    }

    pub fn line(&mut self, points: &[(f32, f32)], width: f32, color: Color) {
        let mut path = BezPath::new();
        for (i, (x, y)) in points.iter().enumerate() {
            let point = (f64::from(*x), f64::from(*y));
            if i == 0 { path.move_to(point) } else { path.line_to(point) }
        }
        self.context.set_paint(paint(color));
        self.context.set_stroke(Stroke::new(f64::from(width)));
        self.context.stroke_path(&path);
    }

    /// Draw only what falls inside `rect`.
    pub fn clip(&mut self, rect: Rect, draw: impl FnOnce(&mut Self)) {
        self.context.push_clip_rect(&area(rect));
        draw(self);
        self.context.pop_clip();
    }

    pub fn fill(&mut self, rect: Rect, color: Color) {
        self.context.set_paint(paint(color));
        self.context.fill_rect(&area(rect));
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
