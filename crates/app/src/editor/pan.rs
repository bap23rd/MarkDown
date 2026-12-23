//! Scrolling a wide table sideways. Points are in document pixels.

use markdown_core::parse::RowKind;

use super::Editor;
use crate::layout::Rect;

impl Editor {
    /// Lay tables out again: how wide they may be depends on the window.
    pub(super) fn forget_tables(&mut self) {
        for (slot, row) in self.slots.iter_mut().zip(&self.tree.rows) {
            if matches!(row.kind, RowKind::Table { .. }) {
                slot.layout = None;
            }
        }
    }

    /// The track and thumb of row `i`'s sideways scroll bar.
    pub fn pan_bar(&self, i: usize) -> Option<(Rect, Rect)> {
        let layout = self.slots[i].layout.as_ref()?;
        let pan = layout.pan?;
        let s = self.engine.scale;
        let ys = &layout.grid.as_ref()?.1;
        // Under the table, or along the bottom of the view while the table
        // runs on below it, once a line or so of it shows.
        let under = self.tops[i] + ys.last()? + 4.0 * s;
        let lowest = (self.tops[i] + ys[0] + 40.0 * s).max(self.scroll + self.height - 10.0 * s);
        let top = under.min(lowest);
        let track = Rect { x: self.column_left() + pan.left, y: top, w: pan.view, h: 6.0 * s };
        let size = (pan.view * pan.view / pan.content).max(32.0 * s);
        let along = pan.at / (pan.content - pan.view) * (pan.view - size);
        Some((track, Rect { x: track.x + along, w: size, ..track }))
    }

    fn pan_row(&mut self, i: usize, to: f32) {
        let slot = &mut self.slots[i];
        let Some(layout) = &mut slot.layout else { return };
        layout.pan_to(to);
        if let Some(pan) = layout.pan {
            slot.pan = pan.at;
        }
    }

    /// Scroll the wide table under a point. False if there is none there.
    pub fn pan_at(&mut self, y: f32, by: f32) -> bool {
        let i = self.row_at_y(y);
        let Some(pan) = self.slots[i].layout.as_ref().and_then(|l| l.pan) else { return false };
        self.pan_row(i, pan.at + by);
        true
    }

    /// The row whose scroll bar is under a point, and where along its thumb.
    pub fn pan_grab(&mut self, x: f32, y: f32) -> Option<(usize, f32)> {
        let i = self.row_at_y(y);
        let (track, thumb) = self.pan_bar(i)?;
        let reach = 4.0 * self.engine.scale;
        let on = x >= track.x && x < track.x + track.w;
        if !on || y < track.y - reach || y >= track.y + track.h + reach {
            return None;
        }
        let inside = x >= thumb.x && x < thumb.x + thumb.w;
        Some((i, if inside { x - thumb.x } else { thumb.w / 2.0 }))
    }

    /// Move a scroll bar's thumb so that its `grab`bed point is at `x`.
    pub fn pan_drag(&mut self, (i, grab): (usize, f32), x: f32) {
        if i >= self.slots.len() {
            return;
        }
        let Some((track, thumb)) = self.pan_bar(i) else { return };
        let Some(pan) = self.slots[i].layout.as_ref().and_then(|l| l.pan) else { return };
        let share = (x - grab - track.x) / (track.w - thumb.w).max(1.0);
        self.pan_row(i, share * (pan.content - pan.view));
    }

    /// Selecting past the edge of a wide table brings more of it into view.
    pub fn pan_towards(&mut self, x: f32, y: f32) {
        let i = self.row_at_y(y);
        let Some(pan) = self.slots[i].layout.as_ref().and_then(|l| l.pan) else { return };
        let x = x - self.column_left();
        let past = (x - pan.left).min(0.0) + (x - pan.left - pan.view).max(0.0);
        if past != 0.0 {
            self.pan_row(i, pan.at + past);
        }
    }

    /// Bring the cursor into view in a wide table.
    pub(super) fn pan_to_cursor(&mut self) {
        let cursor = self.cursor_rect();
        let i = self.row_of(self.head);
        let Some(pan) = self.slots[i].layout.as_ref().and_then(|l| l.pan) else { return };
        let margin = (24.0 * self.engine.scale).min(pan.view / 4.0);
        let x = cursor.x - self.column_left() - pan.left;
        if x < margin {
            self.pan_row(i, pan.at + x - margin);
        } else if x > pan.view - margin {
            self.pan_row(i, pan.at + x - pan.view + margin);
        }
    }

    /// Is a place in the cursor's row scrolled out of sight?
    pub fn panned_away(&self, x: f32) -> bool {
        let layout = self.slots[self.row_of(self.head)].layout.as_ref();
        let Some(pan) = layout.and_then(|l| l.pan) else { return false };
        let x = x - self.column_left() - pan.left;
        x < 0.0 || x > pan.view
    }
}
