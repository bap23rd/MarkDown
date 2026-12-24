//! Pictures on the page: finding them, resizing them and wrapping text round
//! them. The size and side are written into the text as an `<img>` tag.

use markdown_core::parse::{Image, Piece, PieceKind, Side};
use markdown_core::{Edit, tags};
use pulldown_cmark::{Event, Parser, Tag};

use super::Editor;
use crate::card::Held;
use crate::layout::Rect;

impl Editor {
    /// The picture under a point in document pixels: where it starts in the
    /// text, and where it is drawn.
    pub fn picture_under(&mut self, x: f32, y: f32) -> Option<(usize, Rect)> {
        let near = self.row_at_y(y);
        // A floating picture can reach down past its own row.
        (near.saturating_sub(12)..=near)
            .rev()
            .flat_map(|i| self.pictures_in(i))
            .find(|(_, rect)| rect.contains(x, y))
    }

    /// Where the picture starting at `at` is drawn.
    pub fn picture_rect(&mut self, at: usize) -> Option<Rect> {
        let row = self.row_of(at);
        self.pictures_in(row).into_iter().find(|p| p.0 == at).map(|p| p.1)
    }

    /// The pictures of a row that has been laid out.
    fn pictures_in(&mut self, i: usize) -> Vec<(usize, Rect)> {
        self.update_tops();
        let (left, top) = (self.column_left(), self.tops[i]);
        let Some(layout) = &self.slots[i].layout else { return vec![] };
        let mut found = vec![];
        let seen = layout.pan.map(|p| (left + p.left, left + p.left + p.view));
        for (text_box, content) in layout.boxes.iter().zip(&self.tree.rows[i].content) {
            let pieces: Vec<&Piece> = content
                .pieces
                .iter()
                .filter(|p| matches!(p.kind, PieceKind::Image(..)))
                .collect();
            for picture in &text_box.pictures {
                let Some(piece) = pieces.get(picture.id) else { continue };
                let r = picture.rect;
                let rect = Rect { x: left + text_box.x + r.x, y: top + text_box.y + r.y, ..r };
                // Not one scrolled out of sight in a wide table.
                if seen.is_none_or(|(a, b)| rect.x + rect.w > a && rect.x < b) {
                    found.push((piece.range.start, rect));
                }
            }
        }
        found
    }

    /// The boxes on screen that ask about online pictures: where each picture
    /// is written, its address, where the box is, and the part of the page it
    /// shows in, which is less than all of it in a wide table.
    pub fn asking(&mut self) -> Vec<(usize, String, Rect, Rect)> {
        let rows = self.visible();
        let mut found = vec![];
        // A floating one can hang below its own row.
        for i in rows.start.saturating_sub(12)..rows.end {
            let pan = self.slots[i].layout.as_ref().and_then(|l| l.pan);
            let left = self.column_left();
            let (x, w) = pan.map_or((0.0, self.width), |p| (left + p.left, p.view));
            let seen = Rect { x, y: self.scroll, w, h: self.height };
            for (at, rect) in self.pictures_in(i) {
                let Some((image, _)) = self.picture(at) else { continue };
                if self.images.held(&image.src).is_some_and(|held| held != Held::Never) {
                    found.push((at, image.src, rect, seen));
                }
            }
        }
        found
    }

    /// The picture starting at `at`, and where its source ends.
    pub fn picture(&self, at: usize) -> Option<(Image, usize)> {
        let row = &self.tree.rows[self.row_of(at)];
        let pieces = row.content.iter().flat_map(|c| &c.pieces);
        pieces.into_iter().find_map(|p| match &p.kind {
            PieceKind::Image(_, image) if p.range.start == at => Some((image.clone(), p.range.end)),
            _ => None,
        })
    }

    /// Show a picture this wide, or at its own size.
    pub fn set_picture_width(&mut self, at: usize, width: Option<f32>) {
        let Some((image, _)) = self.picture(at) else { return };
        self.rewrite_picture(at, width.map(f32::round), image.float);
    }

    /// Put a picture at one side with the text beside it, or back in line.
    pub fn set_picture_side(&mut self, at: usize, side: Option<Side>) {
        let Some((image, _)) = self.picture(at) else { return };
        self.rewrite_picture(at, image.width, side);
    }

    fn rewrite_picture(&mut self, at: usize, width: Option<f32>, side: Option<Side>) {
        let Some((image, end)) = self.picture(at) else { return };
        let source = &self.text()[at..end];
        let number = width.map(|w| format!("{w}"));
        let float = side.map(|s| if s == Side::Left { "left" } else { "right" });
        let mut new = if source.starts_with("<img") {
            let mut tag = tags::set_attribute(source, "width", number.as_deref());
            // A new width keeps the shape, so an old height would distort it.
            if width != image.width {
                tag = tags::set_attribute(&tag, "height", None);
            }
            tags::set_attribute(&tag, "float", float)
        } else {
            let title = title_of(source);
            let mut tag = format!("<img src=\"{}\"", address(&image.src));
            let plain = |s: &str| s.replace(['"', '<', '>', '\n'], "");
            if !image.alt.is_empty() {
                tag += &format!(" alt=\"{}\"", plain(&image.alt));
            }
            if !title.is_empty() {
                tag += &format!(" title=\"{}\"", plain(&title));
            }
            if let Some(number) = &number {
                tag += &format!(" width={number}");
            }
            if let Some(float) = float {
                tag += &format!(" float={float}");
            }
            tag + ">"
        };
        // With nothing left to say, ordinary Markdown says it.
        if width.is_none() && side.is_none() && only(&new, &["src", "alt"]) {
            let (_, attributes) = tags::opening(&new);
            let src = tags::attribute(attributes, "src").unwrap_or_default();
            let alt = tags::attribute(attributes, "alt").unwrap_or_default().replace(['[', ']'], "");
            new = format!("![{alt}]({})", address(&src).replace(' ', "%20").replace('(', "%28").replace(')', "%29"));
        }
        if new == source {
            return;
        }
        // A line holding only a tag is HTML to the lines under it, which would
        // stop being Markdown.
        let text = self.text();
        let line = text[..at].rfind('\n').map_or(0, |i| i + 1);
        let alone = text[line..at].chars().all(|c| c == '>' || c.is_whitespace());
        let mut below = text[end..].split('\n');
        let rest = below.next().unwrap_or("");
        let next = below.next().unwrap_or("");
        let filled = |s: &str| !s.chars().all(|c| c == '>' || c.is_whitespace());
        if new.starts_with('<') && alone && rest.trim().is_empty() && filled(next) {
            new.push('\n');
            new += text[line..at].trim_end();
        }
        self.doc.seal();
        self.amend(vec![Edit::new(at..end, new)]);
    }
}

/// An address safe to put in quotes inside a tag.
fn address(url: &str) -> String {
    url.replace('"', "%22").replace('<', "%3C").replace('>', "%3E")
}

fn title_of(markdown: &str) -> String {
    let found = Parser::new(markdown).find_map(|event| match event {
        Event::Start(Tag::Image { title, .. }) => Some(title.into_string()),
        _ => None,
    });
    found.unwrap_or_default()
}

/// Are these the only attributes the tag has?
fn only(tag: &str, names: &[&str]) -> bool {
    let rest = names.iter().fold(tag.to_owned(), |tag, name| tags::set_attribute(&tag, name, None));
    rest.trim_end_matches(['>', '/']).trim() == "<img"
}

impl Editor {
    /// The picture that is all there is in the selection: where it starts, and
    /// what it is.
    pub fn selected_picture(&self) -> Option<(usize, Image)> {
        let selection = self.selection();
        if selection.is_empty() || self.engine.source_mode {
            return None;
        }
        let row = &self.tree.rows[self.row_of(selection.start)];
        row.content.iter().find_map(|content| {
            content.pieces.iter().find_map(|piece| {
                let PieceKind::Image(element, image) = &piece.kind else { return None };
                let element = &content.elements[*element];
                let blank = |from: usize, to: usize| {
                    from <= to && self.text()[from..to].trim().is_empty()
                };
                let alone = blank(selection.start, element.start)
                    && blank(element.end, selection.end);
                alone.then(|| (piece.range.start, image.clone()))
            })
        })
    }

    /// Select the picture under a point, if there is one.
    pub fn select_picture_at(&mut self, x: f32, y: f32) -> bool {
        let Some((at, _)) = self.picture_under(x, y) else { return false };
        let Some((_, end)) = self.picture(at) else { return false };
        self.select(at, end);
        true
    }
}
