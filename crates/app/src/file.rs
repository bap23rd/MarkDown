//! Opening and saving without surprises.

use std::hash::{DefaultHasher, Hasher};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use crate::assets::{self, Barred, Home};
use crate::package::{self, Package};

/// A file's text plus what is needed to write it back exactly as it was.
#[derive(Clone, Debug, Default)]
pub struct File {
    pub path: Option<PathBuf>,
    /// Every line ended with CR LF, so the editor works with plain LF.
    windows_lines: bool,
    byte_order_mark: bool,
    /// Set for a `.mdp`: where it is unpacked.
    package: Option<Arc<Package>>,
    /// The file's contents as last read or written here.
    seen: Option<u64>,
    /// Links it came with that are not followed.
    barred: Barred,
    /// Files in the package that this version knows no use for.
    pub unknown: Vec<String>,
}

const BOM: &str = "\u{FEFF}";

impl File {
    pub fn open(path: &Path) -> io::Result<(Self, String)> {
        let mut bytes = std::fs::read(path)?;
        let seen = Some(fingerprint(&bytes));
        let mut unknown = vec![];
        let package = if package::is_package(path) {
            let package = Package::new()?;
            (bytes, unknown) = package.unpack(&bytes)?;
            Some(Arc::new(package))
        } else {
            None
        };
        let text = String::from_utf8(bytes)
            .map_err(|_| io::Error::new(io::ErrorKind::InvalidData, "This is not a UTF-8 text file."))?;
        let (byte_order_mark, text) = match text.strip_prefix(BOM) {
            Some(rest) => (true, rest.to_owned()),
            None => (false, text),
        };
        // With mixed endings, leave them alone: converting would change lines
        // nobody touched.
        let breaks = text.matches('\n').count();
        let windows_lines = breaks > 0 && breaks == text.matches("\r\n").count();
        let text = if windows_lines { text.replace("\r\n", "\n") } else { text };
        let barred = package.as_ref().map(|p| assets::outside(&text, p.folder()));
        let barred = Barred::new(barred.unwrap_or_default());
        let path = Some(path.to_owned());
        Ok((Self { path, windows_lines, byte_order_mark, package, seen, barred, unknown }, text))
    }

    /// Where the document's pictures are. `holding` is for one with no file.
    pub fn home(&self, holding: &Path) -> Home {
        let home = match (&self.package, &self.path) {
            (Some(package), _) => Home::inside(package.folder()),
            (None, Some(path)) => Home::beside(path),
            (None, None) => Home::unsaved(holding),
        };
        Home { barred: self.barred.clone(), ..home }
    }

    pub fn barred(&self) -> Barred {
        self.barred.clone()
    }

    /// Take out the files this version does not know.
    pub fn discard_unknown(&mut self) {
        if let Some(package) = &self.package {
            self.unknown = package.discard(std::mem::take(&mut self.unknown));
        }
    }

    /// Where a `.mdp` is unpacked, if this is one.
    pub fn package_folder(&self) -> Option<&Path> {
        self.package.as_ref().map(|p| p.folder())
    }

    /// The folder that relative links start from.
    pub fn folder(&self) -> Option<&Path> {
        match &self.package {
            Some(package) => Some(package.folder()),
            None => self.path.as_deref().and_then(Path::parent),
        }
    }

    /// What this file would be if saved as `path`. Nothing is written.
    pub fn moved_to(&self, path: &Path) -> io::Result<Self> {
        let package = match (package::is_package(path), &self.package) {
            (false, _) => None,
            (true, Some(package)) => Some(package.clone()),
            (true, None) => Some(Arc::new(Package::new()?)),
        };
        // They go no further than a package.
        let unknown = if package.is_some() { self.unknown.clone() } else { vec![] };
        Ok(Self { path: Some(path.to_owned()), package, seen: None, unknown, ..self.clone() })
    }

    /// The text as it is written: line endings and byte order mark restored.
    pub fn encode(&self, text: &str) -> Vec<u8> {
        let mut out = String::with_capacity(text.len() + 3);
        if self.byte_order_mark {
            out.push_str(BOM);
        }
        if self.windows_lines {
            out.push_str(&text.replace('\n', "\r\n"));
        } else {
            out.push_str(text);
        }
        out.into_bytes()
    }

    /// Has something else written to the file since it was read or saved here?
    /// Compared by contents, as sync tools touch files without changing them.
    /// One that has gone is no loss to write again.
    pub fn changed_on_disk(&self) -> bool {
        let (Some(path), Some(seen)) = (&self.path, self.seen) else { return false };
        std::fs::read(path).is_ok_and(|now| fingerprint(&now) != seen)
    }

    /// Write `text` to this file's path.
    pub fn save(&mut self, text: &str) -> io::Result<()> {
        let path = self.path.as_deref().ok_or_else(|| io::Error::other("no file chosen"))?;
        let mut bytes = self.encode(text);
        if let Some(package) = &self.package {
            bytes = package.pack(&bytes)?;
        }
        write(path, &bytes)?;
        self.seen = Some(fingerprint(&bytes));
        Ok(())
    }

    pub fn name(&self) -> String {
        let name = self.path.as_ref().and_then(|p| p.file_name());
        name.map_or("Untitled".into(), |n| n.to_string_lossy().into_owned())
    }
}

fn fingerprint(bytes: &[u8]) -> u64 {
    let mut hasher = DefaultHasher::new();
    hasher.write(bytes);
    hasher.finish()
}

/// Write to a temporary file first, so a crash or full disk cannot destroy the
/// previous version.
pub fn write(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let mut name = path.file_name().unwrap_or_default().to_owned();
    name.push(".saving");
    let temporary = path.with_file_name(name);
    let result = std::fs::File::create(&temporary)
        .and_then(|mut file| {
            file.write_all(bytes)?;
            file.sync_all()
        })
        .and_then(|()| std::fs::rename(&temporary, path));
    if result.is_err() {
        let _ = std::fs::remove_file(&temporary);
    }
    result
}
