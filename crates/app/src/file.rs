//! Opening and saving without surprises.

use std::io::{self, Write};
use std::path::{Path, PathBuf};

/// A file's text plus what is needed to write it back exactly as it was.
#[derive(Clone, Debug, Default)]
pub struct File {
    pub path: Option<PathBuf>,
    /// Every line ended with CR LF, so the editor works with plain LF.
    windows_lines: bool,
    byte_order_mark: bool,
}

const BOM: &str = "\u{FEFF}";

impl File {
    pub fn open(path: &Path) -> io::Result<(Self, String)> {
        let bytes = std::fs::read(path)?;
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
        Ok((Self { path: Some(path.to_owned()), windows_lines, byte_order_mark }, text))
    }

    /// Write to a temporary file first, so a crash or full disk cannot destroy
    /// the previous version.
    pub fn save(&self, path: &Path, text: &str) -> io::Result<()> {
        let mut out = String::with_capacity(text.len() + 3);
        if self.byte_order_mark {
            out.push_str(BOM);
        }
        if self.windows_lines {
            out.push_str(&text.replace('\n', "\r\n"));
        } else {
            out.push_str(text);
        }
        let mut name = path.file_name().unwrap_or_default().to_owned();
        name.push(".saving");
        let temporary = path.with_file_name(name);
        let result = std::fs::File::create(&temporary)
            .and_then(|mut file| {
                file.write_all(out.as_bytes())?;
                file.sync_all()
            })
            .and_then(|()| std::fs::rename(&temporary, path));
        if result.is_err() {
            let _ = std::fs::remove_file(&temporary);
        }
        result
    }

    pub fn name(&self) -> String {
        let name = self.path.as_ref().and_then(|p| p.file_name());
        name.map_or("Untitled".into(), |n| n.to_string_lossy().into_owned())
    }
}
