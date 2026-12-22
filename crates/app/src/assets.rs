//! Where a document's pictures live.
//!
//! Pasted and dropped pictures go in a folder beside the document,
//! `Notes.assets` for `Notes.md`, and are linked by relative path so the two can
//! be moved together. A `.mdp` carries them inside it. A document that has no
//! file yet keeps them in a holding folder until it is saved.

use std::io;
use std::path::{Component, Path, PathBuf};

use image::ImageEncoder;
use image::codecs::png::{CompressionType, FilterType, PngEncoder};
use markdown_core::Edit;
use markdown_core::export::{self, Flavor};

use crate::package;

/// A picture to add to a document.
pub enum Source {
    File(PathBuf),
    /// Four bytes a pixel: red, green, blue, alpha.
    Pixels { width: u32, height: u32, rgba: Vec<u8> },
}

pub const PICTURES: &[&str] = &["png", "jpg", "jpeg", "gif", "webp", "bmp"];

/// Can this file be shown as a picture?
pub fn is_picture(path: &Path) -> bool {
    let extension = path.extension().unwrap_or_default().to_string_lossy().to_lowercase();
    PICTURES.contains(&extension.as_str())
}

/// Where a document's links start from, and where its new pictures go.
#[derive(Clone, Debug, PartialEq)]
pub struct Home {
    /// `None` while there is no file, so links are written in full.
    pub base: Option<PathBuf>,
    pub pictures: PathBuf,
    /// Everything it shows must be inside it.
    pub sealed: bool,
}

impl Home {
    pub fn beside(document: &Path) -> Self {
        let mut name = document.file_stem().unwrap_or_default().to_owned();
        name.push(".assets");
        let base = document.parent().map(Path::to_owned);
        Self { base, pictures: document.with_file_name(name), sealed: false }
    }

    pub fn inside(package: &Path) -> Self {
        let pictures = package.join(package::ASSETS);
        Self { base: Some(package.to_owned()), pictures, sealed: true }
    }

    pub fn unsaved(holding: &Path) -> Self {
        Self { base: None, pictures: holding.to_owned(), sealed: false }
    }
}

/// Store a picture and return the Markdown that shows it.
pub fn add(source: Source, home: &Home) -> io::Result<String> {
    let folder = &home.pictures;
    let (path, name) = match source {
        Source::File(file) => {
            let name = file.file_stem().unwrap_or_default().to_string_lossy().into_owned();
            // One already beside the document can stay where it is.
            let beside = !home.sealed && home.base.as_ref().is_some_and(|d| file.starts_with(d));
            (if beside { file } else { copy_into(&file, folder)? }, name)
        }
        Source::Pixels { width, height, rgba } => {
            let mut png = vec![];
            PngEncoder::new_with_quality(&mut png, CompressionType::Fast, FilterType::Adaptive)
                .write_image(&rgba, width, height, image::ExtendedColorType::Rgba8)
                .map_err(io::Error::other)?;
            (write_new(folder, "image", "png", &png)?, "image".to_owned())
        }
    };
    // Brackets would end the description early.
    let name = name.replace(['[', ']'], "");
    Ok(format!("![{name}]({})", link(&path, home.base.as_deref())))
}

/// The document is moving from one home to another: copy the files kept for it
/// into the new one. Returns edits that update the links, last first.
pub fn bring_along(text: &str, from: &Home, to: &Home, holding: &Path) -> io::Result<Vec<Edit>> {
    let mut edits = carry(text, None, from, to, holding)?;
    edits.reverse();
    Ok(edits)
}

/// The plain Markdown for a document, with every picture copied to `to`.
pub fn export(
    text: &str,
    flavor: Flavor,
    from: &Home,
    to: &Home,
    holding: &Path,
) -> io::Result<String> {
    let edits = carry(text, Some(flavor), from, to, holding)?;
    Ok(export::render(text, 0..text.len(), &edits))
}

fn carry(
    text: &str,
    flavor: Option<Flavor>,
    from: &Home,
    to: &Home,
    holding: &Path,
) -> io::Result<Vec<Edit>> {
    let own = [from.pictures.as_path(), holding];
    let mut failed = None;
    let mut relink = |url: &str, image: bool| {
        let file = resolve(url, from.base.as_deref())?;
        // An export or a package takes every picture; a plain move only those
        // kept for this document.
        let kept = own.iter().any(|folder| file.starts_with(folder));
        let wanted = kept || image && (to.sealed || flavor.is_some());
        if !wanted || file.starts_with(&to.pictures) || !file.is_file() {
            return None;
        }
        match copy_into(&file, &to.pictures) {
            Ok(copy) => Some(link(&copy, to.base.as_deref())),
            Err(error) => {
                failed = Some(error);
                None
            }
        }
    };
    let edits = match flavor {
        Some(flavor) => export::plain(text, flavor, &mut relink),
        None => export::relink(text, &mut relink),
    };
    failed.map_or(Ok(edits), Err)
}

/// The file a link means. Web addresses are not fetched.
pub fn resolve(src: &str, folder: Option<&Path>) -> Option<PathBuf> {
    if src.is_empty() || src.contains("://") || src.starts_with("data:") {
        return None;
    }
    // Joining an absolute path, such as `C:\…`, replaces the folder.
    let folder = folder.unwrap_or(Path::new(""));
    let written = tidy(&folder.join(src));
    // A name may really contain `%20`.
    if !src.contains('%') || written.is_file() {
        return Some(written);
    }
    Some(tidy(&folder.join(decode(src))))
}

/// Remove `.` and `..`, so paths can be compared.
fn tidy(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for part in path.components() {
        match part {
            Component::CurDir => {}
            Component::ParentDir => drop(out.pop()),
            _ => out.push(part),
        }
    }
    out
}

/// Relative to `folder` if it is inside it.
fn link(path: &Path, folder: Option<&Path>) -> String {
    let short = folder.and_then(|f| path.strip_prefix(f).ok()).unwrap_or(path);
    let mut out = String::new();
    for c in short.to_string_lossy().chars() {
        match c {
            '\\' => out.push('/'),
            ' ' | '(' | ')' | '<' | '>' | '%' | '*' | '_' | '`' | '[' | ']' | '&' | '"' => {
                out += &format!("%{:02X}", c as u8);
            }
            _ => out.push(c),
        }
    }
    out
}

fn decode(link: &str) -> String {
    let bytes = link.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        let hex = link.get(i + 1..i + 3).filter(|_| bytes[i] == b'%');
        match hex.and_then(|h| u8::from_str_radix(h, 16).ok()) {
            Some(byte) => {
                out.push(byte);
                i += 3;
            }
            None => {
                out.push(bytes[i]);
                i += 1;
            }
        }
    }
    String::from_utf8(out).unwrap_or_else(|_| link.to_owned())
}

fn copy_into(file: &Path, folder: &Path) -> io::Result<PathBuf> {
    let part = |p: Option<&std::ffi::OsStr>| p.unwrap_or_default().to_string_lossy().into_owned();
    write_new(folder, &part(file.file_stem()), &part(file.extension()), &std::fs::read(file)?)
}

/// Write a file without replacing any other. An identical one is used again.
fn write_new(folder: &Path, stem: &str, extension: &str, bytes: &[u8]) -> io::Result<PathBuf> {
    std::fs::create_dir_all(folder)?;
    for n in 1.. {
        let number = if n == 1 { String::new() } else { format!("-{n}") };
        let path = folder.join(format!("{stem}{number}.{extension}"));
        match std::fs::File::create_new(&path) {
            Ok(mut file) => {
                let written = io::Write::write_all(&mut file, bytes);
                if written.is_err() {
                    let _ = std::fs::remove_file(&path);
                }
                return written.map(|()| path);
            }
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {
                if std::fs::read(&path).is_ok_and(|old| old == bytes) {
                    return Ok(path);
                }
            }
            Err(e) => return Err(e),
        }
    }
    unreachable!("a free name is always found")
}
