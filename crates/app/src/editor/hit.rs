//! What on the page can be clicked: checkboxes, links and the language of a
//! block of code. Points are in document pixels.

use markdown_core::Edit;
use markdown_core::parse::{Marker, RowKind};
use parley::{Affinity, Cursor, Selection};

use super::Editor;
use crate::layout::Rect;

impl Editor {
    /// The list item whose checkbox is under a point.
    pub fn task_at(&mut self, x: f32, y: f32) -> Option<usize> {
        let i = self.row_at_y(y);
        let row = &self.tree.rows[i];
        if !matches!(row.marker, Some(Marker::Task(..))) {
            return None;
        }
        let indent = self.engine.indent(&row.containers);
        let x = x - self.column_left();
        let size = 26.0 * self.engine.scale;
        let line = self.engine.line_height();
        (x >= indent - size && x < indent && y <= self.tops[i] + line).then_some(i)
    }

    /// The address of the link under a point.
    pub fn link_at(&mut self, x: f32, y: f32) -> Option<String> {
        if self.engine.source_mode {
            return None;
        }
        let i = self.row_at_y(y);
        let (x, y) = (x - self.column_left(), y - self.tops[i]);
        let layout = self.slots[i].layout.as_ref()?;
        if layout.pan.is_some_and(|pan| x < pan.left || x > pan.left + pan.view) {
            return None;
        }
        let row = &self.tree.rows[i];
        for (text_box, content) in layout.boxes.iter().zip(&row.content) {
            let (x, y) = (f64::from(x - text_box.x), f64::from(y - text_box.y));
            for element in &content.elements {
                let Some(address) = address(&self.doc.text()[element.clone()]) else { continue };
                let shown = &text_box.shown;
                let at = |p: usize| {
                    let index = shown.to_shown(layout.base + p - row.range.start);
                    Cursor::from_byte_index(&text_box.layout, index, Affinity::Downstream)
                };
                let held = Selection::new(at(element.start), at(element.end));
                let over = held.geometry(&text_box.layout).iter().any(|(area, _)| {
                    x >= area.x0 && x < area.x1 && y >= area.y0 && y < area.y1
                });
                if over {
                    return Some(address);
                }
            }
        }
        None
    }

    /// The block of code whose language box is under a point, and the box.
    pub fn language_at(&mut self, x: f32, y: f32) -> Option<(usize, Rect)> {
        let i = self.row_at_y(y);
        let layout = self.slots[i].layout.as_ref()?;
        let (area, _) = layout.language.as_ref()?;
        let area = Rect {
            x: self.column_left() + area.x,
            y: self.tops[i] + area.y,
            ..*area
        };
        area.contains(x, y).then_some((i, area))
    }

    /// The language written for row `i`.
    pub fn language(&self, i: usize) -> String {
        match &self.tree.rows[i].kind {
            RowKind::Code { language } => language.clone(),
            _ => String::new(),
        }
    }

    pub fn set_language(&mut self, i: usize, language: &str) {
        let Some(row) = self.tree.rows.get(i) else { return };
        if !matches!(row.kind, RowKind::Code { .. }) {
            return;
        }
        let language: String =
            language.chars().filter(|c| !c.is_whitespace() && *c != '`').collect();
        let written = &self.doc.text()[row.range.clone()];
        let first = written.split('\n').next().unwrap_or("");
        let start = first.len() - first.trim_start_matches([' ', '\t', '>', '-', '*']).len();
        let fence = &first[start..];
        let mark = fence.chars().next().filter(|c| *c == '`' || *c == '~');
        let run = mark.map_or(0, |m| fence.chars().take_while(|c| *c == m).count());
        let edit = if run >= 3 {
            let from = row.range.start + start + run;
            Edit::new(from..row.range.start + first.len(), language)
        } else {
            // Code marked only by its indent has nowhere to name a language.
            let body: Vec<&str> =
                written.lines().map(|l| l.strip_prefix("    ").unwrap_or(l)).collect();
            let body = body.join("\n");
            Edit::new(row.range.clone(), format!("```{language}\n{body}\n```"))
        };
        let head = self.head;
        self.doc.seal();
        let head = edit.map(head, false);
        self.edit(vec![edit], head, head);
        self.doc.seal();
    }
}

/// Where a link written like this goes.
fn address(source: &str) -> Option<String> {
    if let Some(inside) = source.strip_prefix('<').and_then(|s| s.strip_suffix('>')) {
        return (inside.contains(':') && !inside.contains(' ')).then(|| inside.to_owned());
    }
    let inside = source.strip_prefix('[')?.strip_suffix(')')?;
    let address = &inside[inside.rfind("](")? + 2..];
    Some(address.to_owned())
}

impl Editor {
    /// Is the point, in document pixels, on selected text?
    pub fn selection_at(&mut self, x: f32, y: f32) -> bool {
        let selection = self.selection();
        let at = self.position_at(x, y);
        !selection.is_empty() && selection.start <= at && at <= selection.end
    }

    /// Where the address of the link at the cursor is written.
    pub fn link_address(&self) -> Option<std::ops::Range<usize>> {
        let selection = self.selection();
        let row = &self.tree.rows[self.row_of(selection.start)];
        let holding = row.content.iter().flat_map(|c| &c.elements).filter(|e| {
            e.start <= selection.start && selection.end <= e.end
        });
        holding.filter_map(|e| {
            let source = &self.doc.text()[e.clone()];
            let inside = source.strip_prefix('[')?.strip_suffix(')')?;
            let at = e.start + 1 + inside.rfind("](")? + 2;
            Some(at..e.end - 1)
        }).next()
    }

    /// Give the link at the cursor this address. One left with no address is
    /// no link, and one with no words shows its address.
    pub fn set_link_address(&mut self, address: Option<&str>) {
        let Some(old) = self.link_address() else { return };
        let text = self.doc.text();
        let new = address.map_or_else(|| text[old.clone()].to_owned(), |a| a.replace(' ', "%20"));
        let start = text[..old.start].rfind('[').unwrap_or(old.start);
        let words = text[start + 1..old.start - 2].to_owned();
        let element = start..old.end + 1;
        let written = if new.is_empty() {
            words
        } else {
            let words = if words.is_empty() { new.clone() } else { words };
            format!("[{words}]({new})")
        };
        if written == text[element.clone()] {
            return;
        }
        self.doc.seal();
        self.replace(element, &written);
        self.doc.seal();
    }

    /// Wrap the selection, or what is typed next, in one of our tags.
    pub fn style(&mut self, tag: &str, value: &str) {
        self.tag(tag, Some(value));
        self.doc.seal();
    }
}
