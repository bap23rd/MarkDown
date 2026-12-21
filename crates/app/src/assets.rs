//! Where a document's pictures live.
//!
//! Pasted and dropped pictures go in a folder beside the document,
//! `Notes.assets` for `Notes.md`, and are linked by relative path so the two can
//! be moved together. A document that has no file yet keeps them in a holding
//! folder until it is saved.

use std::io;
use std::path::{Component, Path, PathBuf};

use image::ImageEncoder;
use image::codecs::png::{CompressionType, FilterType, PngEncoder};
use markdown_core::Edit;
use markdown_core::parse::{self, PieceKind};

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

fn folder_of(document: &Path) -> PathBuf {
    let mut name = document.file_stem().unwrap_or_default().to_owned();
    name.push(".assets");
    document.with_file_name(name)
}

/// Store a picture and return the Markdown that shows it.
pub fn add(source: Source, document: Option<&Path>, holding: &Path) -> io::Result<String> {
    let folder = document.map_or(holding.to_owned(), folder_of);
    let (path, name) = match source {
        Source::File(file) => {
            let name = file.file_stem().unwrap_or_default().to_string_lossy().into_owned();
            let beside = document.and_then(Path::parent).is_some_and(|d| file.starts_with(d));
            (if beside { file } else { copy_into(&file, &folder)? }, name)
        }
        Source::Pixels { width, height, rgba } => {
            let mut png = vec![];
            PngEncoder::new_with_quality(&mut png, CompressionType::Fast, FilterType::Adaptive)
                .write_image(&rgba, width, height, image::ExtendedColorType::Rgba8)
                .map_err(io::Error::other)?;
            (write_new(&folder, "image", "png", &png)?, "image".to_owned())
        }
    };
    // Brackets would end the description early.
    let name = name.replace(['[', ']'], "");
    Ok(format!("![{name}]({})", link(&path, document)))
}

/// The document is moving to `to`: copy the pictures kept for it into its new
/// folder. Returns edits that update the links, last first.
pub fn bring_along(
    text: &str,
    from: Option<&Path>,
    to: &Path,
    holding: &Path,
) -> io::Result<Vec<Edit>> {
    let folder = folder_of(to);
    let own: Vec<PathBuf> = from.map(folder_of).into_iter().chain([holding.to_owned()]).collect();
    let mut edits = vec![];
    for piece in parse::parse(text).iter().flat_map(|r| &r.content).flat_map(|c| &c.pieces) {
        let PieceKind::Image(_, image) = &piece.kind else { continue };
        let Some(file) = resolve(&image.src, from.and_then(Path::parent)) else { continue };
        let ours = own.iter().any(|folder| file.starts_with(folder)) && !file.starts_with(&folder);
        if !ours || !file.is_file() {
            continue;
        }
        // The link comes last, after a description that may repeat it.
        let Some(at) = text[piece.range.clone()].rfind(&image.src) else { continue };
        let start = piece.range.start + at;
        let new = link(&copy_into(&file, &folder)?, Some(to));
        edits.push(Edit::new(start..start + image.src.len(), new));
    }
    edits.reverse();
    Ok(edits)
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

/// Relative to the document if it is inside the same folder.
fn link(path: &Path, document: Option<&Path>) -> String {
    let folder = document.and_then(Path::parent);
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
