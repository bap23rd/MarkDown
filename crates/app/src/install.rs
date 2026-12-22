//! Installing and removing the app, for one person and without administrator
//! rights.
//!
//! There is no separate installer: the program copies itself. Version 0.2 used
//! the same folder and registry names, so installing over it is an upgrade, and
//! a choice of default app made for it still holds.

use std::io;
use std::path::{Path, PathBuf};

use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx, IPersistFile,
};
use windows::Win32::UI::Shell::{
    ASSOCF_NONE, ASSOCSTR_EXECUTABLE, AssocQueryStringW, IShellLinkW, SHCNE_ASSOCCHANGED,
    SHCNF_IDLIST, SHChangeNotify, ShellLink,
};
use windows::core::{HSTRING, Interface, PWSTR, w};
use windows_registry::{CURRENT_USER, Key};

pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/// Put beside the program, as the licences ask that they travel with it.
const LICENCES: [(&str, &str); 2] = [
    ("LICENSE.txt", include_str!("../../../LICENSE")),
    ("THIRD-PARTY-NOTICES.txt", include_str!("../../../THIRD-PARTY-NOTICES.txt")),
];
const NAME: &str = "MarkDown";
const PROGRAM: &str = "markdown.exe";
/// The file type, by the name version 0.2 gave it.
const KIND: &str = "Markdown Document";
/// Our own file type.
const PACKAGE_KIND: &str = "MarkDown.Package";
const KINDS: [(&str, &str); 2] = [(KIND, "Markdown document"), (PACKAGE_KIND, "MarkDown package")];
const EXTENSIONS: [(&str, &str); 5] = [
    (".md", KIND),
    (".markdown", KIND),
    (".mdown", KIND),
    (".mkd", KIND),
    (".mdp", PACKAGE_KIND),
];

/// Where everything goes. Tests use places of their own.
pub struct Place {
    pub folder: PathBuf,
    pub shortcut: PathBuf,
    /// A key under the current user's, normally `Software`.
    pub registry: String,
}

impl Place {
    /// `MARKDOWN_INSTALL` names a folder to use instead, for testing.
    pub fn usual() -> Option<Self> {
        let folder = |name| std::env::var_os(name).map(PathBuf::from);
        if let Some(root) = folder("MARKDOWN_INSTALL") {
            return Some(Self {
                folder: root.join(NAME),
                shortcut: root.join("MarkDown.lnk"),
                registry: "Software\\MarkDown test".into(),
            });
        }
        let menu = folder("APPDATA")?.join("Microsoft/Windows/Start Menu/Programs");
        Some(Self {
            folder: folder("LOCALAPPDATA")?.join(NAME),
            shortcut: menu.join("MarkDown.lnk"),
            registry: "Software".into(),
        })
    }

    pub fn program(&self) -> PathBuf {
        self.folder.join(PROGRAM)
    }

    fn key(&self, path: &str) -> String {
        format!("{}\\{path}", self.registry)
    }

    fn uninstall_key(&self) -> String {
        self.key("Microsoft\\Windows\\CurrentVersion\\Uninstall\\MarkDown")
    }

    fn app_path_key(&self) -> String {
        self.key("Microsoft\\Windows\\CurrentVersion\\App Paths\\markdown.exe")
    }

    /// The version installed now, or an empty text if it does not say.
    pub fn installed(&self) -> Option<String> {
        self.program().exists().then(|| {
            let key = CURRENT_USER.open(self.uninstall_key());
            key.and_then(|k| k.get_string("DisplayVersion")).unwrap_or_default()
        })
    }

    /// Install `program`, or replace what is installed, even while it runs.
    pub fn install(&self, program: &[u8]) -> io::Result<()> {
        std::fs::create_dir_all(&self.folder)?;
        for path in self.replaced() {
            let _ = std::fs::remove_file(path);
        }
        let new = self.folder.join("markdown.new");
        std::fs::write(&new, program)?;
        // A running program cannot be overwritten, but it can be renamed.
        let aside = self.aside();
        let replacing = self.program().exists();
        if replacing {
            std::fs::rename(self.program(), &aside)?;
        }
        if let Err(error) = std::fs::rename(&new, self.program()) {
            if replacing {
                std::fs::rename(&aside, self.program())?;
            }
            return Err(error);
        }
        let _ = std::fs::remove_file(&aside);
        // Version 0.2 had a separate one, which would undo only its own work.
        let _ = std::fs::remove_file(self.folder.join("uninstall.exe"));

        for (name, text) in LICENCES {
            std::fs::write(self.folder.join(name), text)?;
        }

        make_shortcut(&self.shortcut, &self.program())?;
        self.register(program.len())?;
        announce();
        Ok(())
    }

    fn aside(&self) -> PathBuf {
        let names = (1..).map(|n| self.folder.join(format!("markdown.{n}.old")));
        names.into_iter().find(|path| !path.exists()).expect("a free name")
    }

    /// Programs that were still running when they were replaced.
    fn replaced(&self) -> Vec<PathBuf> {
        let entries = std::fs::read_dir(&self.folder).into_iter().flatten().flatten();
        let ours = |path: &PathBuf| {
            let name = path.file_name().unwrap_or_default().to_string_lossy();
            name.starts_with("markdown.") && name.ends_with(".old")
        };
        entries.map(|entry| entry.path()).filter(ours).collect()
    }

    fn register(&self, size: usize) -> io::Result<()> {
        let program = self.program().display().to_string();
        let open = format!("\"{program}\" \"%1\"");
        let icon = format!("{program},0");
        let set = |path: &str, name: &str, value: &str| -> io::Result<()> {
            Ok(CURRENT_USER.create(self.key(path))?.set_string(name, value)?)
        };

        for (kind, description) in KINDS {
            let kind = format!("Classes\\{kind}");
            set(&kind, "", description)?;
            set(&format!("{kind}\\DefaultIcon"), "", &icon)?;
            set(&format!("{kind}\\shell\\open"), "", "Open with MarkDown")?;
            set(&format!("{kind}\\shell\\open\\command"), "", &open)?;
        }

        // Offered by Open With, and by Settings as a default app.
        let app = "Classes\\Applications\\markdown.exe";
        set(app, "FriendlyAppName", NAME)?;
        set(&format!("{app}\\DefaultIcon"), "", &icon)?;
        set(&format!("{app}\\shell\\open\\command"), "", &open)?;
        let abilities = "MarkDown\\Capabilities";
        set(abilities, "ApplicationName", NAME)?;
        set(abilities, "ApplicationDescription", "Markdown editor")?;
        set("RegisteredApplications", NAME, &self.key(abilities))?;
        for (extension, kind) in EXTENSIONS {
            set(&format!("{app}\\SupportedTypes"), extension, "")?;
            set(&format!("{abilities}\\FileAssociations"), extension, kind)?;
            set(&format!("Classes\\{extension}\\OpenWithProgids"), kind, "")?;
            // Someone else's file type stays as it is.
            let key = CURRENT_USER.create(self.key(&format!("Classes\\{extension}")))?;
            if key.get_string("").unwrap_or_default().is_empty() {
                key.set_string("", kind)?;
            }
        }

        // Started by name from the Run box.
        let key = CURRENT_USER.create(self.app_path_key())?;
        key.set_string("", &program)?;
        key.set_string("Path", self.folder.display().to_string())?;

        let key = CURRENT_USER.create(self.uninstall_key())?;
        key.set_string("DisplayName", NAME)?;
        key.set_string("DisplayVersion", VERSION)?;
        key.set_string("DisplayIcon", &icon)?;
        key.set_string("InstallLocation", self.folder.display().to_string())?;
        key.set_string("UninstallString", format!("\"{program}\" --uninstall"))?;
        key.set_string("QuietUninstallString", format!("\"{program}\" --uninstall --quiet"))?;
        key.set_u32("EstimatedSize", (size / 1024) as u32)?;
        key.set_u32("NoModify", 1)?;
        key.set_u32("NoRepair", 1)?;
        Ok(())
    }

    /// Remove everything `install` made. Settings and documents are kept.
    /// Programs still running are moved out of the way instead, and returned to
    /// be deleted once they have ended.
    pub fn uninstall(&self) -> io::Result<Vec<PathBuf>> {
        let mut leftovers = vec![];
        let program = Some(self.program()).filter(|p| p.exists());
        for path in program.into_iter().chain(self.replaced()) {
            if std::fs::remove_file(&path).is_ok() {
                continue;
            }
            let name = format!("markdown-removed-{}-{}.exe", std::process::id(), leftovers.len());
            let mut aside = std::env::temp_dir().join(name);
            if std::fs::rename(&path, &aside).is_err() {
                // Temporary files are on another drive.
                aside = self.aside();
                std::fs::rename(&path, &aside)?;
            }
            leftovers.push(aside);
        }
        for (name, _) in LICENCES {
            let _ = std::fs::remove_file(self.folder.join(name));
        }
        // Only if there is nothing else in it.
        let _ = std::fs::remove_dir(&self.folder);
        if let Err(error) = std::fs::remove_file(&self.shortcut)
            && error.kind() != io::ErrorKind::NotFound
        {
            return Err(error);
        }

        for (extension, kind) in EXTENSIONS {
            let path = self.key(&format!("Classes\\{extension}"));
            let Ok(key) = CURRENT_USER.options().read().write().open(&path) else { continue };
            let backup = format!("{kind}_backup");
            if key.get_string("").is_ok_and(|current| current == kind) {
                // Version 0.2 kept the file type it replaced.
                match key.get_string(&backup) {
                    Ok(before) if !before.is_empty() && before != kind => {
                        key.set_string("", before)?;
                    }
                    _ => key.remove_value("")?,
                }
            }
            let _ = key.remove_value(&backup);
            remove_value(&self.key(&format!("Classes\\{extension}\\OpenWithProgids")), kind);
        }
        remove_value(&self.key("RegisteredApplications"), NAME);
        for path in [
            self.key(&format!("Classes\\{KIND}")),
            self.key(&format!("Classes\\{PACKAGE_KIND}")),
            self.key("Classes\\Applications\\markdown.exe"),
            self.key("MarkDown"),
            self.app_path_key(),
            self.uninstall_key(),
        ] {
            if CURRENT_USER.open(&path).is_ok() {
                CURRENT_USER.remove_tree(&path)?;
            }
        }
        announce();
        Ok(leftovers)
    }

    /// Does Windows open Markdown files with the installed program?
    pub fn is_default(&self) -> bool {
        let mut text = [0u16; 1024];
        let mut length = text.len() as u32;
        // SAFETY: `length` is the size of the buffer `text` provides.
        let found = unsafe {
            let buffer = Some(PWSTR(text.as_mut_ptr()));
            let (kind, extension) = (ASSOCSTR_EXECUTABLE, w!(".md"));
            AssocQueryStringW(ASSOCF_NONE, kind, extension, None, buffer, &mut length)
        };
        let text = &text[..(length as usize).saturating_sub(1).min(text.len())];
        let program = self.program().display().to_string();
        found.is_ok() && String::from_utf16_lossy(text).eq_ignore_ascii_case(&program)
    }
}

fn remove_value(path: &str, name: &str) {
    let key: windows_registry::Result<Key> = CURRENT_USER.options().read().write().open(path);
    if let Ok(key) = key {
        let _ = key.remove_value(name);
    }
}

/// Tell Explorer that file types have changed.
fn announce() {
    // SAFETY: this event takes no items.
    unsafe { SHChangeNotify(SHCNE_ASSOCCHANGED, SHCNF_IDLIST, None, None) };
}

fn make_shortcut(shortcut: &Path, program: &Path) -> io::Result<()> {
    if let Some(folder) = shortcut.parent() {
        std::fs::create_dir_all(folder)?;
    }
    // SAFETY: plain calls into COM, which stays initialised on this thread.
    unsafe {
        // Fails if already set up another way, which is fine too.
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)?;
        link.SetPath(&HSTRING::from(program))?;
        link.SetDescription(w!("Markdown editor"))?;
        link.cast::<IPersistFile>()?.Save(&HSTRING::from(shortcut), true)?;
    }
    Ok(())
}
