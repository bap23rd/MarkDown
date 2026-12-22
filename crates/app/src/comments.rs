//! Comment threads, kept in a package's `comments.json`. The text only marks
//! what each one is about, with `<cm id=3>…</cm>`.

use std::collections::HashSet;
use std::io;
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

use markdown_core::tags;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

const FILE: &str = "comments.json";

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Comment {
    pub author: String,
    /// Seconds since 1970.
    pub at: u64,
    pub text: String,
    /// Fields a newer version added, kept as they are.
    #[serde(flatten)]
    other: Map<String, Value>,
}

impl Comment {
    pub fn new(author: &str, text: &str) -> Self {
        Self { author: author.into(), at: now(), text: text.into(), other: Map::new() }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Thread {
    pub id: u32,
    #[serde(default)]
    pub resolved: bool,
    #[serde(default)]
    pub comments: Vec<Comment>,
    #[serde(flatten)]
    other: Map<String, Value>,
    /// It arrived without a mark in the text, so saving must not drop it.
    #[serde(skip)]
    pub unmarked: bool,
}

impl Thread {
    pub fn new(id: u32, first: Comment) -> Self {
        Self { id, comments: vec![first], ..Self::default() }
    }
}

#[derive(Default, Serialize, Deserialize)]
struct Stored {
    #[serde(default)]
    threads: Vec<Thread>,
    #[serde(flatten)]
    other: Map<String, Value>,
}

/// A document's threads. One whose mark has been deleted stays here, so that
/// undoing brings it back, but is not shown or saved.
#[derive(Default)]
pub struct Comments {
    pub threads: Vec<Thread>,
    /// Something changed that the text does not show.
    pub unsaved: bool,
    other: Map<String, Value>,
    /// The file is there and is not ours to overwrite.
    unreadable: bool,
}

impl Comments {
    /// Read from an unpacked package. `marked` are the ids in its text.
    pub fn load(folder: &Path, marked: &HashSet<u32>) -> Self {
        let Ok(bytes) = std::fs::read(folder.join(FILE)) else { return Self::default() };
        match serde_json::from_slice::<Stored>(&bytes) {
            Ok(mut stored) => {
                for thread in &mut stored.threads {
                    thread.unmarked = !marked.contains(&thread.id);
                }
                Self { threads: stored.threads, other: stored.other, ..Self::default() }
            }
            Err(_) => Self { unreadable: true, ..Self::default() },
        }
    }

    /// Put the threads worth keeping into the folder a package is made from.
    pub fn write(&self, folder: &Path, marked: &HashSet<u32>) -> io::Result<()> {
        let kept = |t: &&Thread| t.unmarked || marked.contains(&t.id);
        let threads: Vec<Thread> = self.threads.iter().filter(kept).cloned().collect();
        let file = folder.join(FILE);
        if self.unreadable && file.exists() {
            if threads.is_empty() {
                return Ok(());
            }
            std::fs::rename(&file, folder.join("comments.unreadable.json"))?;
        }
        if threads.is_empty() {
            return match std::fs::remove_file(file) {
                Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e),
                _ => Ok(()),
            };
        }
        let stored = Stored { threads, other: self.other.clone() };
        std::fs::write(file, serde_json::to_vec_pretty(&stored)?)
    }

    pub fn thread(&mut self, id: u32) -> Option<&mut Thread> {
        self.threads.iter_mut().find(|t| t.id == id)
    }

    pub fn has(&self, id: u32) -> bool {
        self.threads.iter().any(|t| t.id == id)
    }
}

/// The number in `<cm id=3>`.
pub fn id_of(attributes: &str) -> Option<u32> {
    tags::attribute(attributes, "id")?.parse().ok()
}

/// `text` without the marks whose id is not wanted. What they held stays.
pub fn strip(text: &str, keep: impl Fn(u32) -> bool) -> String {
    let mut open = vec![];
    let mut cuts = vec![];
    for tag in tags::scan(text).into_iter().filter(|t| t.name == "cm") {
        if !tag.closing {
            open.push((tag.range, id_of(tag.attributes)));
        } else if let Some((opening, Some(id))) = open.pop()
            && !keep(id)
        {
            cuts.extend([opening, tag.range]);
        }
    }
    cuts.sort_by_key(|r| r.start);
    let mut out = text.to_owned();
    for cut in cuts.into_iter().rev() {
        out.replace_range(cut, "");
    }
    out
}

fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

/// How long ago a comment was made, in words.
pub fn ago(at: u64) -> String {
    let seconds = now().saturating_sub(at);
    let many = |n: u64, unit: &str| format!("{n} {unit}{} ago", if n == 1 { "" } else { "s" });
    match seconds {
        0..60 => "just now".into(),
        60..3600 => many(seconds / 60, "minute"),
        3600..86_400 => many(seconds / 3600, "hour"),
        _ => many(seconds / 86_400, "day"),
    }
}
