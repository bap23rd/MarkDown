//! The document model: text, edits, undo and Markdown structure.
//!
//! Nothing here knows about windows, fonts or pixels. See `Resources/Plan.md`
//! for the rules this crate exists to enforce.

pub mod code;
pub mod document;
pub mod export;
pub mod parse;
pub mod tags;
pub mod tree;
pub mod view;

pub use document::{Author, Change, Document, Edit};
