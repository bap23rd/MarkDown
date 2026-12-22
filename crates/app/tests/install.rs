//! Installing into a folder and registry key made for the test.

use std::path::PathBuf;
use std::process::{Child, Command, Stdio};

use markdown::install::{Place, VERSION};
use windows_registry::CURRENT_USER;

struct Sandbox {
    root: PathBuf,
    place: Place,
}

impl Sandbox {
    fn new(name: &str) -> Self {
        let name = format!("MarkDown test {name} {}", std::process::id());
        let root = std::env::temp_dir().join(&name);
        let place = Place {
            folder: root.join("Program é"),
            shortcut: root.join("Menu").join("MarkDown.lnk"),
            registry: format!("Software\\{name}"),
        };
        Self { root, place }
    }

    fn set(&self, path: &str, name: &str, value: &str) {
        let key = CURRENT_USER.create(format!("{}\\{path}", self.place.registry)).unwrap();
        key.set_string(name, value).unwrap();
    }

    fn get(&self, path: &str, name: &str) -> Option<String> {
        let key = CURRENT_USER.open(format!("{}\\{path}", self.place.registry)).ok()?;
        key.get_string(name).ok()
    }

    /// Everything in the registry key: paths and values.
    fn all(&self) -> Vec<String> {
        fn walk(path: &str, found: &mut Vec<String>) {
            let Ok(key) = CURRENT_USER.open(path) else { return };
            for (name, value) in key.values().unwrap() {
                found.push(format!("{path}: {name}={value:?}"));
            }
            for name in key.keys().unwrap() {
                walk(&format!("{path}\\{name}"), found);
            }
        }
        let mut found = vec![];
        walk(&self.place.registry, &mut found);
        found
    }

    /// Install a program that keeps running for a while, and start it.
    fn running(&self) -> Child {
        let ping = std::fs::read("C:/Windows/System32/ping.exe").unwrap();
        self.place.install(&ping).unwrap();
        let mut command = Command::new(self.place.program());
        command.args(["-n", "60", "127.0.0.1"]).stdout(Stdio::null()).spawn().unwrap()
    }
}

impl Drop for Sandbox {
    fn drop(&mut self) {
        let _ = CURRENT_USER.remove_tree(&self.place.registry);
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

#[test]
fn uninstalling_leaves_nothing_behind() {
    let s = Sandbox::new("clean");
    assert_eq!(s.place.installed(), None);
    s.place.install(b"program").unwrap();
    assert_eq!(s.place.installed().as_deref(), Some(VERSION));
    assert_eq!(std::fs::read(s.place.program()).unwrap(), b"program");
    // The licences travel with the program.
    for name in ["LICENSE.txt", "THIRD-PARTY-NOTICES.txt"] {
        assert!(std::fs::metadata(s.place.folder.join(name)).unwrap().len() > 500, "{name}");
    }
    assert_eq!(std::fs::read_dir(&s.place.folder).unwrap().count(), 3);

    let program = s.place.program().display().to_string();
    let kind = s.get("Classes\\.md", "").unwrap();
    let open = s.get(&format!("Classes\\{kind}\\shell\\open\\command"), "").unwrap();
    assert_eq!(open, format!("\"{program}\" \"%1\""));
    assert_eq!(s.get("Classes\\.mdp", "").as_deref(), Some("MarkDown.Package"));
    assert!(s.get("Classes\\MarkDown.Package\\shell\\open\\command", "").is_some());
    for extension in [".md", ".markdown", ".mdown", ".mkd"] {
        assert!(s.get(&format!("Classes\\{extension}\\OpenWithProgids"), &kind).is_some());
        let offered = s.get("MarkDown\\Capabilities\\FileAssociations", extension);
        assert_eq!(offered.as_ref(), Some(&kind));
    }
    let abilities = s.get("RegisteredApplications", "MarkDown").unwrap();
    assert!(CURRENT_USER.open(abilities).is_ok());
    let script = "$s = (New-Object -ComObject WScript.Shell).CreateShortcut($env:LINK); \
        exit [int]($s.TargetPath -ne $env:PROGRAM)";
    let mut powershell = Command::new("powershell.exe");
    powershell.args(["-NoProfile", "-Command", script]);
    powershell.env("LINK", &s.place.shortcut).env("PROGRAM", &program);
    assert!(powershell.status().unwrap().success(), "the shortcut leads elsewhere");

    assert!(s.place.uninstall().unwrap().is_empty());
    assert!(!s.place.folder.exists() && !s.place.shortcut.exists());
    assert_eq!(s.all(), Vec::<String>::new());
    // Again, with nothing there.
    assert!(s.place.uninstall().unwrap().is_empty());
}

#[test]
fn other_apps_keep_their_files() {
    let s = Sandbox::new("others");
    s.set("Classes\\.md", "", "Other.md");
    s.set("Classes\\.md\\OpenWithProgids", "Other.md", "");
    s.set("RegisteredApplications", "Other", "Software\\Other");
    let before = s.all();
    std::fs::create_dir_all(&s.place.folder).unwrap();
    std::fs::write(s.place.folder.join("notes.md"), "mine").unwrap();

    s.place.install(b"program").unwrap();
    assert_eq!(s.get("Classes\\.md", "").as_deref(), Some("Other.md"));
    s.place.uninstall().unwrap();
    assert_eq!(s.all(), before);
    assert_eq!(std::fs::read(s.place.folder.join("notes.md")).unwrap(), b"mine");
}

#[test]
fn version_0_2_is_replaced() {
    let s = Sandbox::new("old");
    // As its installer left things.
    std::fs::create_dir_all(&s.place.folder).unwrap();
    std::fs::write(s.place.program(), "old").unwrap();
    std::fs::write(s.place.folder.join("uninstall.exe"), "old").unwrap();
    s.set("Classes\\.md", "", "Markdown Document");
    s.set("Classes\\.md", "Markdown Document_backup", "Other.md");
    s.set("Microsoft\\Windows\\CurrentVersion\\Uninstall\\MarkDown", "DisplayVersion", "0.2.0");
    assert_eq!(s.place.installed().as_deref(), Some("0.2.0"));

    s.place.install(b"new").unwrap();
    assert_eq!(s.place.installed().as_deref(), Some(VERSION));
    assert_eq!(std::fs::read(s.place.program()).unwrap(), b"new");
    assert!(!s.place.folder.join("uninstall.exe").exists());
    assert_eq!(s.get("Classes\\.md", "").as_deref(), Some("Markdown Document"));
    s.place.uninstall().unwrap();
    // What opened these files before either version.
    assert_eq!(s.get("Classes\\.md", "").as_deref(), Some("Other.md"));
    assert_eq!(s.get("Classes\\.md", "Markdown Document_backup"), None);
}

#[test]
fn a_running_program_can_be_replaced_and_removed() {
    let s = Sandbox::new("running");
    let mut first = s.running();
    let mut second = s.running();
    assert!(first.try_wait().unwrap().is_none(), "the first still runs");
    // The new program, the running one moved aside, and the two licences.
    assert_eq!(std::fs::read_dir(&s.place.folder).unwrap().count(), 4);

    let leftovers = s.place.uninstall().unwrap();
    assert_eq!(leftovers.len(), 2);
    assert!(second.try_wait().unwrap().is_none(), "the second still runs");
    assert!(!s.place.folder.exists());
    for program in [&mut first, &mut second] {
        program.kill().unwrap();
        program.wait().unwrap();
    }
    leftovers.iter().for_each(|path| std::fs::remove_file(path).unwrap());
}
