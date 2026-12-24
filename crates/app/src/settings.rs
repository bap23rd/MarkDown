//! What is remembered between runs: the theme and recent files.
//!
//! A plain text file, one `name=value` per line. Unknown lines are ignored and
//! a missing or unwritable file is not an error: nothing here is worth
//! interrupting anyone for.

use std::path::{Path, PathBuf};

const RECENT: usize = 8;

/// When pictures may be fetched from the web or another computer.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Online {
    Never,
    /// Once for all of a document's pictures.
    AskDocument,
    #[default]
    AskLink,
    Always,
}

impl Online {
    pub const ALL: [(Online, &str); 4] = [
        (Online::Never, "Never Load"),
        (Online::AskDocument, "Ask for Every Document"),
        (Online::AskLink, "Ask for Every Link"),
        (Online::Always, "Always Load"),
    ];

    fn word(self) -> &'static str {
        match self {
            Online::Never => "no",
            Online::AskDocument => "ask-document",
            Online::AskLink => "ask-link",
            Online::Always => "always",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Settings {
    pub dark: bool,
    /// Show the outline beside the page.
    pub outline: bool,
    /// Show the formatting buttons.
    pub toolbar: bool,
    /// May agents on this computer read and edit what is open?
    pub agents: bool,
    pub online: Online,
    /// Who comments are from; the Windows user name if empty.
    pub name: String,
    /// Most recent first.
    pub recent: Vec<PathBuf>,
    /// `None` keeps settings in memory only.
    file: Option<PathBuf>,
}

impl Default for Settings {
    fn default() -> Self {
        Self { dark: false, outline: false, toolbar: true, agents: false, online: Online::default(), name: String::new(), recent: vec![], file: None }
    }
}

impl Settings {
    /// `MARKDOWN_SETTINGS` names another file, for testing.
    pub fn default_file() -> Option<PathBuf> {
        let other = std::env::var_os("MARKDOWN_SETTINGS").map(PathBuf::from);
        other.or_else(|| {
            let folder = PathBuf::from(std::env::var_os("APPDATA")?);
            Some(folder.join("MarkDown").join("settings.txt"))
        })
    }

    pub fn load(file: Option<PathBuf>) -> Self {
        let mut settings = Self { file, ..Self::default() };
        let text = settings.file.as_ref().and_then(|f| std::fs::read_to_string(f).ok());
        for line in text.iter().flat_map(|t| t.lines()) {
            match line.split_once('=') {
                Some(("dark", value)) => settings.dark = value == "yes",
                Some(("outline", value)) => settings.outline = value == "yes",
                Some(("toolbar", value)) => settings.toolbar = value != "hidden",
                Some(("agents", value)) => settings.agents = value == "yes",
                Some(("online", value)) => {
                    let known = Online::ALL.into_iter().find(|(rule, _)| rule.word() == value);
                    settings.online = known.map_or(Online::default(), |(rule, _)| rule);
                }
                Some(("name", value)) => settings.name = value.trim().to_owned(),
                Some(("recent", path)) if settings.recent.len() < RECENT => {
                    settings.recent.push(path.into());
                }
                _ => {}
            }
        }
        settings
    }

    pub fn author(&self) -> String {
        let user = || std::env::var("USERNAME").ok().filter(|n| !n.is_empty());
        let own = Some(self.name.clone()).filter(|n| !n.is_empty());
        own.or_else(user).unwrap_or_else(|| "Me".into())
    }

    /// Where pictures wait until their document has a file of its own.
    pub fn holding_folder(&self) -> PathBuf {
        let folder = self.file.as_ref().and_then(|f| f.parent());
        folder.map_or(std::env::temp_dir().join("MarkDown"), Path::to_owned).join("Pasted images")
    }

    pub fn save(&self) {
        let Some(file) = &self.file else { return };
        let word = |on: bool| if on { "yes" } else { "no" };
        let mut text = format!("dark={}\noutline={}\n", word(self.dark), word(self.outline));
        text += if self.toolbar { "toolbar=shown\n" } else { "toolbar=hidden\n" };
        if !self.name.is_empty() {
            text += &format!("name={}\n", self.name);
        }
        if self.online != Online::default() {
            text += &format!("online={}\n", self.online.word());
        }
        if self.agents {
            text += "agents=yes\n";
        }
        for path in &self.recent {
            text += &format!("recent={}\n", path.display());
        }
        if let Some(folder) = file.parent() {
            let _ = std::fs::create_dir_all(folder);
        }
        let _ = std::fs::write(file, text);
    }

    pub fn remember(&mut self, path: &Path) {
        self.recent.retain(|p| p != path);
        self.recent.insert(0, path.to_owned());
        self.recent.truncate(RECENT);
        self.save();
    }

    pub fn forget(&mut self, path: &Path) {
        self.recent.retain(|p| p != path);
        self.save();
    }

    pub fn clear_recent(&mut self) {
        self.recent.clear();
        self.save();
    }
}
