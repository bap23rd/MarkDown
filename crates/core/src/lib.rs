//! The document model: text, edits, undo and Markdown structure.
//!
//! Nothing here knows about windows, fonts or pixels. The raw text is the
//! document: an edit changes only the characters edited, and everyone who
//! changes it does so the same way.

pub mod code;
pub mod document;
pub mod export;
pub mod parse;
pub mod tags;
pub mod tree;
pub mod view;

pub use document::{Author, Change, Document, Edit};
