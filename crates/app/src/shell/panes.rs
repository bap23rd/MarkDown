//! The three ways to see a document, one of which shows it twice.
//!
//! In the split view the tab's `editor` is always the pane being worked in, and
//! holds the document with its history. The other pane follows it: a copy of the
//! text, brought up to date before drawing. Clicking there swaps the two.

use super::{Rect, Shell, Tab};
use crate::editor::Editor;
use crate::images::Images;
use crate::paint::Painter;

const DIVIDER: f32 = 1.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum View {
    Live,
    Source,
    Split,
}

pub(super) struct Other {
    pub editor: Editor,
    /// What it was last brought into line with: revision and selection.
    seen: Option<(u64, usize, usize)>,
    /// Scroll positions of both panes at that time.
    scrolls: (f32, f32),
}

impl Tab {
    pub fn view(&self) -> View {
        match (&self.other, self.editor.engine.source_mode) {
            (Some(_), _) => View::Split,
            (None, true) => View::Source,
            (None, false) => View::Live,
        }
    }

    /// Every editor showing this document.
    pub fn editors(&mut self) -> impl Iterator<Item = &mut Editor> {
        std::iter::once(&mut self.editor).chain(self.other.as_mut().map(|o| &mut o.editor))
    }

    /// The pane of a split view that is not being worked in.
    pub fn beside(&self) -> Option<&Editor> {
        self.other.as_ref().map(|other| &other.editor)
    }

    /// Bring the panes into line: text, selection and scrolling.
    fn follow(&mut self) {
        let Some(other) = &mut self.other else { return };
        let (from, to) = (&mut self.editor, &mut other.editor);
        let revision = from.doc.revision();
        let seen = Some((revision, from.anchor(), from.head()));
        if other.seen.is_none_or(|(r, ..)| r != revision) {
            to.mirror(from.text());
        }
        if other.seen != seen {
            to.select(from.anchor(), from.head());
            to.show_beside(from);
        } else if from.scroll != other.scrolls.0 {
            to.align_with(from);
        } else if to.scroll != other.scrolls.1 {
            from.align_with(to);
        }
        // Measuring rows can move the view, which must not count as scrolling.
        from.visible();
        to.visible();
        other.seen = seen;
        other.scrolls = (from.scroll, to.scroll);
    }
}

impl Shell {
    pub fn set_view(&mut self, view: View) {
        let now = self.tab().view();
        if now == view {
            return;
        }
        if view == View::Split {
            let mut images = Images::new(self.wake.clone());
            let engine = self.ui.another();
            let tab = self.tab();
            images.set_folder(tab.file.folder());
            images.set_barred(tab.file.barred());
            images.set_access(tab.access.clone());
            let mut editor = Editor::new(tab.editor.text().to_owned(), engine, images);
            if !tab.editor.engine.source_mode {
                editor.toggle_source();
            }
            editor.highlights = tab.editor.highlights.clone();
            tab.other = Some(Other { editor, seen: None, scrolls: (0.0, 0.0) });
        } else if now == View::Split {
            if self.editor().engine.source_mode != (view == View::Source) {
                self.switch_pane();
            }
            self.tab().other = None;
        } else {
            self.editor().toggle_source();
        }
        self.arrange();
        self.editor().reveal_cursor();
    }

    /// Work in the other pane of a split view.
    pub fn switch_pane(&mut self) {
        let tab = self.tab();
        tab.follow();
        let Some(other) = &mut tab.other else { return };
        std::mem::swap(&mut tab.editor, &mut other.editor);
        // The document itself, with its history, goes with the cursor.
        std::mem::swap(&mut tab.editor.doc, &mut other.editor.doc);
        other.editor.dragging = false;
        tab.editor.settle();
        // Changing panes must not scroll either of them.
        other.scrolls = (other.scrolls.1, other.scrolls.0);
        other.seen = Some((tab.editor.doc.revision(), tab.editor.anchor(), tab.editor.head()));
    }

    /// The part of the window for the document: one pane, or both.
    pub(super) fn document_area(&self) -> Rect {
        let find = if self.find.is_some() { self.px(super::FIND_HEIGHT) } else { 0.0 };
        let y = self.find_top() + find;
        let h = (self.height - y - self.px(super::STATUS_HEIGHT)).max(1.0);
        let x = if self.settings.outline { self.px(super::OUTLINE_WIDTH) } else { 0.0 };
        let comments = match self.panel.open {
            true => self.px(super::comments::WIDTH).min(self.width * 0.45).round(),
            false => 0.0,
        };
        Rect { x, y, w: (self.width - x - comments).max(1.0), h }
    }

    /// Where the pane being worked in is.
    pub fn page(&self) -> Rect {
        let (left, right) = self.halves();
        if self.tabs[self.active].editor.engine.source_mode { left } else { right }
    }

    /// Where the other pane is, if there is one.
    pub fn other_page(&self) -> Option<Rect> {
        let (left, right) = self.halves();
        let other = self.tabs[self.active].other.as_ref()?;
        Some(if other.editor.engine.source_mode { left } else { right })
    }

    /// Places for the source and the page; the same place without a split.
    fn halves(&self) -> (Rect, Rect) {
        let area = self.document_area();
        if self.tabs[self.active].other.is_none() {
            return (area, area);
        }
        let w = (area.w / 2.0).floor();
        let x = area.x + w + self.px(DIVIDER);
        (Rect { w, ..area }, Rect { x, w: area.x + area.w - x, ..area })
    }

    pub(super) fn arrange(&mut self) {
        let (page, other_page) = (self.page(), self.other_page());
        let tab = self.tab();
        tab.editor.resize(page.w, page.h);
        if let (Some(page), Some(other)) = (other_page, &mut tab.other) {
            other.editor.resize(page.w, page.h);
        }
    }

    pub(super) fn draw_pages(&mut self, painter: &mut Painter) {
        let (page, other_page) = (self.page(), self.other_page());
        let (divider, border) = (self.px(DIVIDER), self.ui.theme.border);
        let tab = self.tab();
        tab.follow();
        painter.page(&mut tab.editor, page);
        if let (Some(other_page), Some(other)) = (other_page, &mut tab.other) {
            painter.page(&mut other.editor, other_page);
            let x = page.x.max(other_page.x) - divider;
            painter.fill(Rect { x, w: divider, ..page }, border);
        }
    }
}
