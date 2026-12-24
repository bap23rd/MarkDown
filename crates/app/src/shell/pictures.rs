//! The controls on a picture under the mouse: a corner to drag for its size,
//! and buttons to wrap the text round it.

use markdown_core::parse::Side;

use super::{Outcome, Rect, Shell, TEXT, Target};
use crate::paint::Painter;

const HANDLE: f32 = 14.0;
const BAR: f32 = 26.0;
const SMALLEST: f32 = 24.0;
const BUTTONS: [(&str, Target); 4] = [
    ("Left", Target::Wrap(Some(Side::Left))),
    ("In line", Target::Wrap(None)),
    ("Right", Target::Wrap(Some(Side::Right))),
    ("Full size", Target::FullSize),
];

/// A corner being dragged. Widths are before screen scaling.
#[derive(Clone, Copy, Debug)]
pub(super) struct Resize {
    /// Where the picture starts in the text.
    at: usize,
    /// Where the mouse was to begin with.
    from: f32,
    width: f32,
    now: f32,
    most: f32,
    /// -1 when dragging leftwards makes it wider.
    grow: f32,
}

impl Shell {
    /// The picture the mouse is over, or keeps hold of by being on its
    /// controls.
    pub(super) fn picture_at_mouse(&mut self, target: Option<Target>) -> Option<usize> {
        match target {
            Some(Target::Resize | Target::Wrap(_) | Target::FullSize) => self.picture,
            Some(_) => None,
            None => {
                let (x, y) = self.mouse;
                let page = self.page();
                if !page.contains(x, y) || self.menu.is_some() {
                    return None;
                }
                let editor = self.editor();
                let y = y - page.y + editor.scroll;
                let (at, _) = editor.picture_under(x - page.x, y)?;
                // One that has not been loaded has no size to change.
                let (image, _) = editor.picture(at)?;
                editor.images.held(&image.src).is_none().then_some(at)
            }
        }
    }

    /// Where the picture with controls is in the window.
    fn picture_on_screen(&mut self, at: usize) -> Option<Rect> {
        let page = self.page();
        let editor = self.editor();
        let rect = editor.picture_rect(at)?;
        Some(Rect { x: page.x + rect.x, y: page.y + rect.y - editor.scroll, ..rect })
    }

    pub(super) fn start_resize(&mut self) {
        let Some(at) = self.picture else { return };
        let Some(rect) = self.picture_on_screen(at) else { return };
        let scale = self.ui.scale;
        let Some((image, _)) = self.editor().picture(at) else { return };
        let share = if image.float.is_some() { 0.7 } else { 1.0 };
        let most = (self.editor().column_width() * share / scale).floor();
        let width = (rect.w / scale).round();
        let grow = if image.float == Some(Side::Right) { -1.0 } else { 1.0 };
        self.resize = Some(Resize { at, from: self.mouse.0, width, now: width, most, grow });
    }

    pub(super) fn drag_resize(&mut self) -> Option<Outcome> {
        let scale = self.ui.scale;
        let x = self.mouse.0;
        let drag = self.resize.as_mut()?;
        let now = drag.width + (x - drag.from) / scale * drag.grow;
        drag.now = now.round().clamp(SMALLEST, drag.most.max(SMALLEST));
        Some(Outcome::Done)
    }

    /// Let go of the corner, which writes the new width.
    pub(super) fn end_resize(&mut self) -> bool {
        let Some(drag) = self.resize.take() else { return false };
        if (drag.now - drag.width).abs() >= 1.0 {
            self.editor().set_picture_width(drag.at, Some(drag.now));
        }
        true
    }

    pub(super) fn wrap_picture(&mut self, side: Option<Side>) {
        if let Some(at) = self.picture {
            self.editor().set_picture_side(at, side);
        }
    }

    pub(super) fn picture_full_size(&mut self) {
        if let Some(at) = self.picture {
            self.editor().set_picture_width(at, None);
        }
    }

    /// Which corner is being offered or dragged: on the left for a picture at
    /// the right.
    pub fn resize_corner(&mut self) -> Option<Side> {
        let at = match self.resize {
            Some(drag) => drag.at,
            None if self.target(self.mouse.0, self.mouse.1) == Some(Target::Resize) => self.picture?,
            None => return None,
        };
        let (image, _) = self.editor().picture(at)?;
        Some(if image.float == Some(Side::Right) { Side::Left } else { Side::Right })
    }

    /// An outline round the picture that Copy would take.
    pub(super) fn draw_selected_picture(&mut self, painter: &mut Painter) {
        let Some((at, _)) = self.editor().selected_picture() else { return };
        let Some(Rect { x, y, w, h }) = self.picture_on_screen(at) else { return };
        let (page, color, line) = (self.page(), self.ui.theme.link, self.px(2.0));
        painter.clip(page, |painter| {
            for edge in [
                Rect { x, y, w, h: line },
                Rect { x, y: y + h - line, w, h: line },
                Rect { x, y, w: line, h },
                Rect { x: x + w - line, y, w: line, h },
            ] {
                painter.fill(edge, color);
            }
        });
    }

    pub(super) fn draw_picture_controls(&mut self, painter: &mut Painter) {
        let Some(at) = self.resize.map(|r| r.at).or(self.picture) else { return };
        let Some(rect) = self.picture_on_screen(at) else { return };
        let Some((image, _)) = self.editor().picture(at) else { return };
        let page = self.page();
        if self.editor().engine.source_mode || rect.y >= page.y + page.h || rect.y + rect.h <= page.y {
            return;
        }
        let theme = self.ui.theme;
        let line = self.px(2.0);
        let left_corner = image.float == Some(Side::Right);
        painter.clip(page, |painter| {
            // While dragging, the outline shows the size it will be.
            let shown = match self.resize {
                Some(drag) => {
                    let w = drag.now * self.ui.scale;
                    let h = (w * rect.h / rect.w).round();
                    let x = if left_corner { rect.x + rect.w - w } else { rect.x };
                    Rect { x, w, h, ..rect }
                }
                None => rect,
            };
            let Rect { x, y, w, h } = shown;
            for edge in [
                Rect { x, y, w, h: line },
                Rect { x, y: y + h - line, w, h: line },
                Rect { x, y, w: line, h },
                Rect { x: x + w - line, y, w: line, h },
            ] {
                painter.fill(edge, theme.link);
            }
            let size = self.px(HANDLE);
            let corner = if left_corner { x } else { x + w - size };
            let handle = Rect { x: corner, y: y + h - size, w: size, h: size };
            painter.rounded(handle, self.px(3.0), theme.link);

            if let Some(drag) = self.resize {
                let label = self.ui.label(&format!("{} px", drag.now), TEXT, theme.background);
                let pad = self.px(6.0);
                let tag = Rect { x, y, w: label.width() + 2.0 * pad, h: label.height() + pad };
                painter.fill(tag, theme.link);
                painter.text(&label, x + pad, y + pad / 2.0, theme.background);
                return;
            }
            self.hot.push((handle, Target::Resize));

            let pad = self.px(8.0);
            let labels: Vec<_> = BUTTONS
                .iter()
                .map(|(name, target)| {
                    let label = self.ui.label(name, TEXT, theme.text);
                    (label, *target)
                })
                .collect();
            let width: f32 = labels.iter().map(|(l, _)| l.width() + 2.0 * pad).sum();
            let tall = self.px(BAR);
            // On the picture if it has room, under it if not.
            let inside = w >= width + self.px(8.0) && h >= tall + size + self.px(8.0);
            let top = if inside { y.max(page.y) + self.px(4.0) } else { y + h };
            let start = if inside { x + self.px(4.0) } else { x };
            let start = start.min(page.x + page.w - width - self.px(4.0)).max(page.x);
            let bar = Rect { x: start, y: top, w: width, h: tall };
            painter.shadow(bar, self.px(5.0));
            painter.rounded(bar, self.px(5.0), theme.panel);
            self.hot.push((bar, Target::Wrap(image.float)));
            let mut x = bar.x;
            for (label, target) in labels {
                let area = Rect { x, w: label.width() + 2.0 * pad, ..bar };
                x += area.w;
                let on = target == Target::Wrap(image.float);
                if on || self.hover == Some(target) && self.target(self.mouse.0, self.mouse.1) == Some(target)
                {
                    painter.rounded(area, self.px(4.0), theme.active);
                }
                painter.text(&label, area.x + pad, area.y + (area.h - label.height()) / 2.0, theme.text);
                self.hot.push((area, target));
            }
        });
    }
}
