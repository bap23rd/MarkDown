//! Where a document's pictures live.
//!
//! Pasted and dropped pictures go in a folder beside the document,
//! `Notes.assets` for `Notes.md`, and are linked by relative path so the two can
//! be moved together. A `.mdp` carries them inside it. A document that has no
//! file yet keeps them in a holding folder until it is saved.

use std::collections::HashSet;
use std::io::{self, Read};
use std::path::{Component, Path, PathBuf, Prefix};
use std::sync::Arc;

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
    /// Links never followed: see [`outside`].
    pub barred: Barred,
}

/// Links as they are written.
pub type Barred = Arc<HashSet<String>>;

impl Home {
    pub fn beside(document: &Path) -> Self {
        let mut name = document.file_stem().unwrap_or_default().to_owned();
        name.push(".assets");
        let base = document.parent().map(Path::to_owned);
        let pictures = document.with_file_name(name);
        Self { base, pictures, sealed: false, barred: Barred::default() }
    }

    pub fn inside(package: &Path) -> Self {
        let pictures = package.join(package::ASSETS);
        Self { base: Some(package.to_owned()), pictures, sealed: true, barred: Barred::default() }
    }

    pub fn unsaved(holding: &Path) -> Self {
        let pictures = holding.to_owned();
        Self { base: None, pictures, sealed: false, barred: Barred::default() }
    }
}

/// The links in a package's text that lead out of its folder. Whoever wrote
/// the file could aim them at anything on this computer, and saving copies
/// pictures in, so they are not followed. Ones added while it is open are.
pub fn outside(text: &str, folder: &Path) -> HashSet<String> {
    let leads_out = |url: &str| {
        let [written, decoded] = both(url, folder);
        !written.starts_with(folder) || !decoded.starts_with(folder)
    };
    let links = export::destinations(text).into_iter().map(|(url, _)| url);
    links.filter(|url| !elsewhere(url) && leads_out(url)).collect()
}

/// Is this file a picture, going by what it holds and not its name?
pub fn holds_picture(path: &Path) -> bool {
    let Ok(reader) = image::ImageReader::open(path).and_then(|r| r.with_guessed_format()) else {
        return false;
    };
    if reader.into_dimensions().is_ok() {
        return true;
    }
    // Not shown here, but a picture to whatever else reads the document.
    let mut start = vec![];
    let read = std::fs::File::open(path).and_then(|f| f.take(4096).read_to_end(&mut start));
    let start = String::from_utf8_lossy(&start);
    let start = start.trim_start_matches('\u{FEFF}').trim_start();
    read.is_ok() && (start.starts_with("<svg") || start.starts_with("<?xml") && start.contains("<svg"))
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
        if from.barred.contains(url) {
            return None;
        }
        let file = resolve(url, from.base.as_deref())?;
        // An export or a package takes every picture; a plain move only those
        // kept for this document.
        let kept = own.iter().any(|folder| file.starts_with(folder));
        let wanted = kept || image && (to.sealed || flavor.is_some());
        if !wanted || file.starts_with(&to.pictures) || !file.is_file() {
            return None;
        }
        // A link can name any file. Only a picture is taken in as one.
        if image && !holds_picture(&file) {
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

/// The file a link means. Web addresses are not fetched, and other computers
/// are not contacted: merely looking for a file there would do that.
pub fn resolve(src: &str, folder: Option<&Path>) -> Option<PathBuf> {
    if elsewhere(src) {
        return None;
    }
    let folder = folder.unwrap_or(Path::new(""));
    let [written, decoded] = both(src, folder);
    if reach(&written, folder) != Reach::Here || reach(&decoded, folder) != Reach::Here {
        return None;
    }
    // A name may really contain `%20`.
    let plain = !src.contains('%') || written.is_file();
    Some(if plain { written } else { decoded })
}

/// The file a link means on another computer, such as `//server/share/a.png`.
/// `None` for one on the share the document itself is on.
pub fn share(src: &str, folder: Option<&Path>) -> Option<PathBuf> {
    if elsewhere(src) {
        return None;
    }
    let folder = folder.unwrap_or(Path::new(""));
    let [_, decoded] = both(src, folder);
    (reach(&decoded, folder) == Reach::Share).then_some(decoded)
}

/// Not a path at all.
fn elsewhere(src: &str) -> bool {
    src.is_empty() || src.contains("://") || src.starts_with("data:")
}

/// The path as it is written, and with its `%20`s read as spaces. Joining an
/// absolute path, such as `C:\…`, replaces the folder.
fn both(src: &str, folder: &Path) -> [PathBuf; 2] {
    [tidy(&folder.join(src)), tidy(&folder.join(decode(src)))]
}

#[derive(PartialEq)]
enum Reach {
    Here,
    Share,
    /// Devices, and ways of writing a path that would hide where it goes.
    Nowhere,
}

fn reach(path: &Path, folder: &Path) -> Reach {
    fn start(path: &Path) -> Option<Prefix<'_>> {
        match path.components().next() {
            Some(Component::Prefix(prefix)) => Some(prefix.kind()),
            _ => None,
        }
    }
    let odd = |part: Component| {
        matches!(part, Component::Normal(name) if name.to_string_lossy().contains('?'))
    };
    if path.components().any(odd) {
        return Reach::Nowhere;
    }
    let text = path.to_string_lossy();
    match start(path) {
        Some(prefix) if start(folder) == Some(prefix) => Reach::Here,
        Some(Prefix::Disk(_) | Prefix::VerbatimDisk(_)) => Reach::Here,
        Some(Prefix::UNC(..) | Prefix::VerbatimUNC(..)) => Reach::Share,
        Some(_) => Reach::Nowhere,
        None if text.starts_with(['/', '\\']) && text[1..].starts_with(['/', '\\']) => {
            Reach::Nowhere
        }
        None => Reach::Here,
    }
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
