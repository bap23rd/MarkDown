//! A one-line text box.

use parley::{Affinity, Cursor, Layout};
use winit::keyboard::{Key, NamedKey};

use crate::layout::Ink;

#[derive(Clone, Debug, Default)]
pub struct Field {
    text: String,
    anchor: usize,
    head: usize,
}

impl Field {
    pub fn text(&self) -> &str {
        &self.text
    }

    pub fn set(&mut self, text: &str) {
        self.text = text.to_owned();
        self.select_all();
    }

    pub fn select_all(&mut self) {
        (self.anchor, self.head) = (0, self.text.len());
    }

    pub fn selected(&self) -> &str {
        &self.text[self.anchor.min(self.head)..self.anchor.max(self.head)]
    }

    pub fn insert(&mut self, text: &str) {
        let start = self.anchor.min(self.head);
        self.text.replace_range(start..self.anchor.max(self.head), text);
        self.head = start + text.len();
        self.anchor = self.head;
    }

    /// Returns whether the key meant anything here.
    pub fn key(&mut self, key: &Key, text: Option<&str>, ctrl: bool, shift: bool) -> bool {
        let before = self.text[..self.head].char_indices().next_back().map_or(0, |(i, _)| i);
        let after = self.head + self.text[self.head..].chars().next().map_or(0, char::len_utf8);
        let empty = self.anchor == self.head;
        match key {
            Key::Named(NamedKey::Backspace | NamedKey::Delete) => {
                if empty {
                    let back = *key == Key::Named(NamedKey::Backspace);
                    self.anchor = match (ctrl, back) {
                        (true, true) => 0,
                        (true, false) => self.text.len(),
                        (false, true) => before,
                        (false, false) => after,
                    };
                }
                self.insert("");
                return true;
            }
            Key::Named(NamedKey::ArrowLeft) if !empty && !shift => {
                self.head = self.anchor.min(self.head);
            }
            Key::Named(NamedKey::ArrowRight) if !empty && !shift => {
                self.head = self.anchor.max(self.head);
            }
            Key::Named(NamedKey::ArrowLeft) => self.head = before,
            Key::Named(NamedKey::ArrowRight) => self.head = after,
            Key::Named(NamedKey::Home) => self.head = 0,
            Key::Named(NamedKey::End) => self.head = self.text.len(),
            Key::Named(NamedKey::Space) => {
                self.insert(" ");
                return true;
            }
            Key::Named(_) => return false,
            _ => match text {
                Some(text) if !text.is_empty() && !text.chars().any(char::is_control) => {
                    self.insert(text);
                    return true;
                }
                _ => return false,
            },
        }
        if !shift {
            self.anchor = self.head;
        }
        true
    }

    /// Put the cursor at `x`, measured from the start of the text.
    pub fn click(&mut self, layout: &Layout<Ink>, x: f32) {
        self.head = Cursor::from_point(layout, x, 1.0).index().min(self.text.len());
        self.anchor = self.head;
    }

    /// The two ends of the selection; the second is the cursor.
    pub fn ends(&self) -> (usize, usize) {
        (self.anchor, self.head)
    }

    /// Put the cursor at a point in text wrapped over several lines.
    pub fn click_at(&mut self, layout: &Layout<Ink>, x: f32, y: f32) {
        self.head = Cursor::from_point(layout, x, y).index().min(self.text.len());
        self.anchor = self.head;
    }

    /// Where the selection starts and ends, and the cursor, in pixels.
    pub fn measure(&self, layout: &Layout<Ink>) -> (f32, f32, f32) {
        let x = |at: usize| {
            let cursor = Cursor::from_byte_index(layout, at, Affinity::Downstream);
            cursor.geometry(layout, 1.0).x0 as f32
        };
        let (anchor, head) = (x(self.anchor), x(self.head));
        (anchor.min(head), anchor.max(head), head)
    }
}
