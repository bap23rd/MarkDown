//! A document's checklist: things to do about it, kept in a package's
//! `checklist.json` and not in the text.

use std::io;
use std::path::Path;

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

const FILE: &str = "checklist.json";

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Item {
    pub id: u32,
    pub text: String,
    #[serde(default)]
    pub done: bool,
    /// Who added it.
    #[serde(default)]
    pub by: String,
    /// Fields a newer version added, kept as they are.
    #[serde(flatten)]
    other: Map<String, Value>,
}

#[derive(Default, Serialize, Deserialize)]
struct Stored {
    #[serde(default)]
    items: Vec<Item>,
    #[serde(flatten)]
    other: Map<String, Value>,
}

#[derive(Default)]
pub struct Checklist {
    pub items: Vec<Item>,
    pub unsaved: bool,
    other: Map<String, Value>,
    /// The file is there and is not ours to overwrite.
    unreadable: bool,
}

impl Checklist {
    /// Read from an unpacked package.
    pub fn load(folder: &Path) -> Self {
        let Ok(bytes) = std::fs::read(folder.join(FILE)) else { return Self::default() };
        match serde_json::from_slice::<Stored>(&bytes) {
            Ok(stored) => Self { items: stored.items, other: stored.other, ..Self::default() },
            Err(_) => Self { unreadable: true, ..Self::default() },
        }
    }

    /// Put the list into the folder a package is made from.
    pub fn write(&self, folder: &Path) -> io::Result<()> {
        let file = folder.join(FILE);
        if self.unreadable && file.exists() {
            if self.items.is_empty() {
                return Ok(());
            }
            std::fs::rename(&file, folder.join("checklist.unreadable.json"))?;
        }
        if self.items.is_empty() {
            return match std::fs::remove_file(file) {
                Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e),
                _ => Ok(()),
            };
        }
        let stored = Stored { items: self.items.clone(), other: self.other.clone() };
        std::fs::write(file, serde_json::to_vec_pretty(&stored)?)
    }

    /// Add to the end, returning the new item's number.
    pub fn add(&mut self, text: &str, by: &str) -> u32 {
        let id = self.items.iter().map(|i| i.id).max().unwrap_or(0) + 1;
        let (text, by) = (text.to_owned(), by.to_owned());
        self.items.push(Item { id, text, by, ..Item::default() });
        self.unsaved = true;
        id
    }

    pub fn item(&mut self, id: u32) -> Option<&mut Item> {
        self.items.iter_mut().find(|i| i.id == id)
    }

    /// Take an item out, returning where it was.
    pub fn remove(&mut self, id: u32) -> Option<(usize, Item)> {
        let at = self.items.iter().position(|i| i.id == id)?;
        self.unsaved = true;
        Some((at, self.items.remove(at)))
    }

    pub fn put_back(&mut self, at: usize, mut item: Item) {
        if self.items.iter().any(|i| i.id == item.id) {
            item.id = self.items.iter().map(|i| i.id).max().unwrap_or(0) + 1;
        }
        self.items.insert(at.min(self.items.len()), item);
        self.unsaved = true;
    }

    /// How many are done, of how many.
    pub fn progress(&self) -> (usize, usize) {
        (self.items.iter().filter(|i| i.done).count(), self.items.len())
    }
}
