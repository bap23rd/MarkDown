//! The `.mdp` file: a zip archive holding the text, its pictures and, later,
//! its comments.
//!
//! An open one is unpacked into a folder of its own, so that pictures load as
//! they do for a plain file. Entries this version does not know are kept.

use std::io::{self, Cursor, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};

use markdown_core::export;
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipArchive, ZipWriter};

use crate::assets;

const TEXT: &str = "document.md";
const MANIFEST: &str = "manifest.json";
pub const ASSETS: &str = "assets";
const FORMAT: u32 = 1;
/// Far more than any document, and short of filling a disk.
const LARGEST: u64 = 1 << 30;

pub fn is_package(path: &Path) -> bool {
    path.extension().is_some_and(|e| e.eq_ignore_ascii_case("mdp"))
}

/// The folder an open package is unpacked in, removed when it is closed.
#[derive(Debug)]
pub struct Package {
    folder: PathBuf,
}

impl Package {
    pub fn new() -> io::Result<Self> {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let root = std::env::temp_dir().join("MarkDown").join("open");
        std::fs::create_dir_all(&root)?;
        loop {
            let n = NEXT.fetch_add(1, Ordering::Relaxed);
            let folder = root.join(format!("{}-{n}", std::process::id()));
            match std::fs::create_dir(&folder) {
                Ok(()) => return Ok(Self { folder }),
                Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {}
                Err(e) => return Err(e),
            }
        }
    }

    /// Where the document's links start from.
    pub fn folder(&self) -> &Path {
        &self.folder
    }

    /// Unpack an archive, returning the text and the names of any files this
    /// version knows no use for.
    pub fn unpack(&self, archive: &[u8]) -> io::Result<(Vec<u8>, Vec<String>)> {
        let damaged = |what: &str| io::Error::new(io::ErrorKind::InvalidData, what.to_owned());
        let mut archive = ZipArchive::new(Cursor::new(archive))
            .map_err(|_| damaged("This is not a .mdp file, or it is damaged."))?;
        let mut left = LARGEST;
        let mut text = None;
        let mut unknown = vec![];
        for i in 0..archive.len() {
            let entry = archive.by_index(i).map_err(io::Error::other)?;
            if entry.is_dir() {
                continue;
            }
            // Refuses names that would land outside the folder.
            let name = entry
                .enclosed_name()
                // On Windows a colon would hide the file behind another.
                .filter(|name| !name.to_string_lossy().contains(':'))
                .ok_or_else(|| damaged("It holds an unsafe file name."))?;
            let mut bytes = vec![];
            entry.take(left + 1).read_to_end(&mut bytes)?;
            left = left.checked_sub(bytes.len() as u64).ok_or_else(|| damaged("It is too large."))?;
            if name == Path::new(MANIFEST) && version(&bytes) > FORMAT {
                return Err(damaged("It was made by a newer version of MarkDown."));
            }
            if name == Path::new(TEXT) {
                text = Some(bytes);
                continue;
            }
            let target = self.folder.join(&name);
            if let Some(parent) = target.parent() {
                std::fs::create_dir_all(parent)?;
            }
            std::fs::write(&target, bytes)?;
            if !known(&name, &target) {
                unknown.push(name.to_string_lossy().replace('\\', "/"));
            }
        }
        unknown.sort();
        unknown.dedup();
        Ok((text.ok_or_else(|| damaged("It holds no document."))?, unknown))
    }

    /// Take files out, so that saving leaves them behind. Returns any that
    /// could not be removed.
    pub fn discard(&self, names: Vec<String>) -> Vec<String> {
        let gone = |name: &String| match std::fs::remove_file(self.folder.join(name)) {
            Err(error) => error.kind() == io::ErrorKind::NotFound,
            Ok(()) => true,
        };
        names.into_iter().filter(|name| !gone(name)).collect()
    }

    /// The archive for this text, with the files it uses.
    pub fn pack(&self, text: &[u8]) -> io::Result<Vec<u8>> {
        let mut zip = ZipWriter::new(Cursor::new(vec![]));
        let squeezed = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
        let stored = SimpleFileOptions::default().compression_method(CompressionMethod::Stored);
        let mut add = |name: &str, bytes: &[u8]| {
            // Pictures are compressed already.
            let path = Path::new(name);
            let options = if assets::is_picture(path) { stored } else { squeezed };
            zip.start_file(name, options).map_err(io::Error::other)?;
            zip.write_all(bytes)
        };
        let manifest = std::fs::read(self.folder.join(MANIFEST));
        let manifest = manifest.unwrap_or_else(|_| format!("{{\"format\": {FORMAT}}}\n").into_bytes());
        add(MANIFEST, &manifest)?;
        add(TEXT, text)?;

        let used: Vec<PathBuf> = export::destinations(&String::from_utf8_lossy(text))
            .into_iter()
            .filter_map(|(url, _)| assets::resolve(&url, Some(&self.folder)))
            .collect();
        for path in files(&self.folder)? {
            let Ok(name) = path.strip_prefix(&self.folder) else { continue };
            // Pictures no longer linked are left out.
            if name == Path::new(MANIFEST) || name.starts_with(ASSETS) && !used.contains(&path) {
                continue;
            }
            let name = name.to_string_lossy().replace('\\', "/");
            add(&name, &std::fs::read(&path)?)?;
        }
        Ok(zip.finish().map_err(io::Error::other)?.into_inner())
    }
}

impl Drop for Package {
    fn drop(&mut self) {
        // Only ever the folder made by `new`.
        let _ = std::fs::remove_dir_all(&self.folder);
    }
}

/// Is this one of the files a package is made of? `file` is where it is now.
fn known(name: &Path, file: &Path) -> bool {
    const OWN: [&str; 5] = [
        MANIFEST,
        "comments.json",
        "checklist.json",
        // Set aside here when they could not be read.
        "comments.unreadable.json",
        "checklist.unreadable.json",
    ];
    OWN.iter().any(|own| name == Path::new(own))
        || name.starts_with(ASSETS) && assets::holds_picture(file)
}

fn files(folder: &Path) -> io::Result<Vec<PathBuf>> {
    let mut found = vec![];
    for entry in std::fs::read_dir(folder)? {
        let entry = entry?;
        if entry.file_type()?.is_dir() {
            found.extend(files(&entry.path())?);
        } else {
            found.push(entry.path());
        }
    }
    found.sort();
    Ok(found)
}

/// The number after `"format":` in the manifest.
fn version(manifest: &[u8]) -> u32 {
    let text = String::from_utf8_lossy(manifest);
    let after = text.split_once("\"format\"").map_or("", |(_, after)| after);
    let digits: String = after
        .trim_start_matches([':', ' ', '\t', '\r', '\n'])
        .chars()
        .take_while(char::is_ascii_digit)
        .collect();
    digits.parse().unwrap_or(FORMAT)
}
