//! Documents from someone who means harm: what they may load, take and hide.

use std::io::{Read, Write};
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::{Receiver, channel};
use std::time::{Duration, Instant};

use markdown::assets;
use markdown::card::Choice;
use markdown::paint::Painter;
use markdown::settings::{Online, Settings};
use markdown::shell::{Command, Shell, Target};
use winit::keyboard::{Key, ModifiersState, NamedKey};

struct Folder(PathBuf);

impl Folder {
    fn new(name: &str) -> Self {
        let folder = std::env::temp_dir().join(format!("markdown-safety-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(&folder).unwrap();
        Self(folder)
    }

    fn package(&self, files: &[(&str, &[u8])]) -> PathBuf {
        let path = self.0.join("a.mdp");
        let mut zip = zip::ZipWriter::new(std::fs::File::create(&path).unwrap());
        for (name, bytes) in files {
            zip.start_file(*name, zip::write::SimpleFileOptions::default()).unwrap();
            zip.write_all(bytes).unwrap();
        }
        zip.finish().unwrap();
        path
    }

    fn page(&self, text: &str) -> PathBuf {
        let path = self.0.join("a.md");
        std::fs::write(&path, text).unwrap();
        path
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn png() -> Vec<u8> {
    let mut out = std::io::Cursor::new(vec![]);
    image::RgbaImage::new(2, 2).write_to(&mut out, image::ImageFormat::Png).unwrap();
    out.into_inner()
}

fn shell(path: &Path, online: Online) -> Shell {
    let settings = { let mut s = Settings::default(); s.online = online; s };
    let mut shell = Shell::new(1.0, settings, Arc::new(|| {}));
    shell.resize(1000.0, 900.0);
    shell.open(path).unwrap();
    draw(&mut shell);
    shell
}

fn draw(shell: &mut Shell) {
    shell.draw(&mut Painter::new(1000, 900));
}

fn find(shell: &mut Shell, target: Target) -> Option<(f32, f32)> {
    draw(shell);
    let mut at = (0..1000).step_by(4).flat_map(|x| (0..900).step_by(4).map(move |y| (x as f32, y as f32)));
    at.find(|(x, y)| shell.target(*x, *y) == Some(target))
}

fn click(shell: &mut Shell, target: Target) {
    let (x, y) = find(shell, target).expect("on screen");
    shell.mouse_moved(x, y);
    shell.mouse_down(false);
    shell.mouse_up();
    draw(shell);
}

fn press_escape(shell: &mut Shell) {
    shell.key(&Key::Named(NamedKey::Escape), None, ModifiersState::empty());
}

/// Long enough that the next click is not part of a double click.
fn pause() {
    std::thread::sleep(Duration::from_millis(600));
}

fn entries(path: &Path) -> Vec<String> {
    let archive = zip::ZipArchive::new(std::fs::File::open(path).unwrap()).unwrap();
    let mut names: Vec<String> = archive.file_names().map(|n| n.unwrap().into_owned()).collect();
    names.sort();
    names
}

/// A site on this computer that says what it was asked for.
fn site() -> (String, Receiver<String>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = format!("http://{}", listener.local_addr().unwrap());
    let (send, asked) = channel();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let mut stream = stream.unwrap();
            let mut request = [0; 2048];
            let n = stream.read(&mut request).unwrap();
            let line = String::from_utf8_lossy(&request[..n]).split(' ').nth(1).unwrap_or("").to_owned();
            let _ = send.send(line);
            let body = png();
            let head = format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len());
            stream.write_all(head.as_bytes()).unwrap();
            stream.write_all(&body).unwrap();
        }
    });
    (address, asked)
}

fn asked(from: &Receiver<String>) -> Option<String> {
    from.recv_timeout(Duration::from_secs(10)).ok()
}

fn quiet(from: &Receiver<String>) -> bool {
    from.recv_timeout(Duration::from_millis(400)).is_err()
}

#[test]
fn every_picture_asks_for_itself() {
    let (site, requests) = site();
    let folder = Folder::new("link");
    let text = format!("![a]({site}/1.png)\n\n![b]({site}/2.png)\n\n![c]({site}/3.png)\n");
    let mut s = shell(&folder.page(&text), Online::AskLink);
    let link = |n: usize| format!("{site}/{n}.png");
    assert_eq!(s.asking(), [link(1), link(2), link(3)]);
    assert!(quiet(&requests), "nothing before the answer");

    // In any order.
    click(&mut s, Target::Online(Choice::Load, 1));
    assert_eq!(asked(&requests).as_deref(), Some("/2.png"));
    assert_eq!(s.asking(), [link(1), link(3)]);
    // A second click straight after does not answer for another.
    click(&mut s, Target::Online(Choice::Load, 0));
    assert_eq!(s.asking().len(), 2);
    pause();
    click(&mut s, Target::Online(Choice::Refuse, 0));
    assert!(find(&mut s, Target::Online(Choice::Refuse, 0)).is_none());
    assert!(quiet(&requests));

    // All of them, this once: even the refused one, and not the rule.
    pause();
    click(&mut s, Target::Online(Choice::LoadAll, 1));
    let mut both = [asked(&requests).unwrap(), asked(&requests).unwrap()];
    both.sort();
    assert_eq!(both, ["/1.png", "/3.png"]);
    assert!(s.asking().is_empty());
    assert_eq!(s.settings.online, Online::AskLink);
    let other = folder.0.join("b.md");
    std::fs::write(&other, format!("![a]({site}/4.png)\n")).unwrap();
    s.open(&other).unwrap();
    draw(&mut s);
    assert_eq!(s.asking(), [link(4)]);
    assert!(quiet(&requests));
}

#[test]
fn a_refused_picture_can_still_be_loaded() {
    let (site, requests) = site();
    let folder = Folder::new("refused");
    let mut s = shell(&folder.page(&format!("![a]({site}/1.png)\n")), Online::AskLink);
    click(&mut s, Target::Online(Choice::Refuse, 0));
    assert!(quiet(&requests));
    pause();
    click(&mut s, Target::Online(Choice::Load, 0));
    assert_eq!(asked(&requests).as_deref(), Some("/1.png"));
}

#[test]
fn the_other_rules() {
    let (site, requests) = site();
    let folder = Folder::new("rules");
    let page = folder.page(&format!("![a]({site}/1.png)\n\n![b]({site}/2.png)\n"));

    let mut s = shell(&page, Online::Never);
    assert!(s.asking().is_empty() && quiet(&requests));

    // By document, there is no choosing one by one.
    s.run(Command::Online(Online::AskDocument));
    assert!(find(&mut s, Target::Online(Choice::Load, 0)).is_none());
    assert!(find(&mut s, Target::Online(Choice::Refuse, 0)).is_none());
    assert!(quiet(&requests));
    click(&mut s, Target::Online(Choice::Options, 1));
    assert!(find(&mut s, Target::Item(4)).is_some(), "the rules drop down");
    press_escape(&mut s);
    click(&mut s, Target::Online(Choice::LoadAll, 1));
    let mut both = [asked(&requests).unwrap(), asked(&requests).unwrap()];
    both.sort();
    assert_eq!(both, ["/1.png", "/2.png"]);

    let other = folder.0.join("b.md");
    std::fs::write(&other, format!("![a]({site}/3.png)\n")).unwrap();
    s.open(&other).unwrap();
    draw(&mut s);
    assert!(s.asking().len() == 1 && quiet(&requests), "each document is asked about");
    s.run(Command::Online(Online::Always));
    draw(&mut s);
    assert!(s.asking().is_empty());
    assert_eq!(asked(&requests).as_deref(), Some("/3.png"));
}

#[test]
fn local_pictures_need_no_answer() {
    let folder = Folder::new("local");
    std::fs::write(folder.0.join("photo.png"), png()).unwrap();
    let full = folder.0.display().to_string().replace('\\', "/");
    let page = folder.page(&format!("![a](photo.png)\n\n![b]({full}/photo.png)\n"));
    for (rule, _) in Online::ALL {
        let mut s = shell(&page, rule);
        assert!(s.asking().is_empty());
        for link in ["photo.png".to_owned(), format!("{full}/photo.png")] {
            assert!(s.editor().images.held(&link).is_none());
            assert!(s.editor().images.resolve(&link).is_some_and(|p| p.is_file()), "{link}");
        }
    }
}

#[test]
fn boxes_fit_wherever_the_picture_is() {
    let long = format!("https://example.com/{}/x.png", "long/".repeat(60));
    let folder = Folder::new("fit");
    let text = format!(
        "Text ![a]({long}) in a line\n\n<img src=\"{long}\" align=\"right\" width=\"40\">\n\nBeside it\n\n\
         | a | b |\n|---|---|\n| ![c]({long}) | ![d]({long}) |\n"
    );
    let page = folder.page(&text);
    for width in [1000.0, 420.0, 200.0] {
        for command in [None, Some(Command::Split), Some(Command::Source)] {
            let mut s = shell(&page, Online::AskLink);
            s.resize(width, 900.0);
            command.map(|c| s.run(c));
            draw(&mut s);
            assert_eq!(s.asking().is_empty(), command == Some(Command::Source), "{width}");
        }
    }
}

#[test]
fn the_rule_is_remembered() {
    let folder = Folder::new("settings");
    let file = folder.0.join("settings.txt");
    assert_eq!(Settings::load(Some(file.clone())).online, Online::AskLink);
    for (rule, _) in Online::ALL {
        let mut settings = Settings::load(Some(file.clone()));
        settings.online = rule;
        settings.save();
        assert_eq!(Settings::load(Some(file.clone())).online, rule);
    }
    // Turned off in an older version.
    std::fs::write(&file, "online=no\n").unwrap();
    assert_eq!(Settings::load(Some(file)).online, Online::Never);
}

#[test]
fn another_computer_is_not_contacted_without_asking() {
    // Nothing answers at this address, so trying it takes a long time.
    for link in [
        "//192.0.2.1/share/x.png",
        r"\\\\192.0.2.1\\share\\x.png",
        "%2F%2F192.0.2.1/share/x.png",
        "%5C%5C192.0.2.1%5Cshare%5Cx.png",
        "//?/UNC/192.0.2.1/share/x.png",
        "<//192.0.2.1/share/x y.png>",
    ] {
        let folder = Folder::new("share");
        let package = folder.package(&[("document.md", format!("Hi\n\n![p]({link})\n").as_bytes())]);
        let start = Instant::now();
        let mut s = shell(&package, Online::AskLink);
        assert_eq!(s.asking().len(), 1, "{link}");
        s.editor().insert("x");
        s.save(package.clone()).unwrap();
        s.export(folder.0.join("out.md"), markdown_core::export::Flavor::Clean).unwrap();
        // Even when allowed, waiting for it does not hold up the page.
        click(&mut s, Target::Online(Choice::LoadAll, 0));
        draw(&mut s);
        assert!(start.elapsed() < Duration::from_secs(5), "{link}: {:?}", start.elapsed());
    }
    for link in [r"\\.\pipe\x", r"\\.\UNC\192.0.2.1\share\x.png", r"\??\UNC\192.0.2.1\share\x.png", "//./C:/x.png"] {
        for folder in [None, Some(Path::new(r"C:\a"))] {
            let safe = |p: PathBuf| p.starts_with(r"C:\");
            assert!(assets::resolve(link, folder).is_none_or(safe), "{link}");
        }
    }
    // A document on a share finds the pictures beside it.
    let there = Path::new(r"\\nas\docs\notes");
    assert_eq!(assets::resolve("a.png", Some(there)), Some(there.join("a.png")));
    assert_eq!(assets::share("a.png", Some(there)), None);
    assert!(assets::share("//other/docs/a.png", Some(there)).is_some());
}

#[test]
fn a_package_cannot_take_files_from_outside_it() {
    let folder = Folder::new("steal");
    let name = folder.0.file_name().unwrap().to_string_lossy().into_owned();
    std::fs::write(folder.0.join("secret.txt"), "TOP SECRET").unwrap();
    std::fs::write(folder.0.join("photo.png"), png()).unwrap();
    let full = folder.0.display().to_string().replace('\\', "/");
    let text = format!(
        "Hi\n\n![ ](../../../{name}/secret.txt)\n\n![ ](../../../{name}/photo.png)\n\n![ ]({full}/photo.png)\n\n\
         ![ ](..%2F..%2F..%2F{name}%2Fphoto.png)\n\n<img src=\"{full}/photo.png\">\n"
    );
    let package = folder.package(&[("document.md", text.as_bytes())]);
    let mut s = shell(&package, Online::AskLink);
    s.editor().insert("x");
    s.save(package.clone()).unwrap();
    assert_eq!(entries(&package), ["document.md", "manifest.json"]);
    // Nor by saving it as something else.
    let other = folder.0.join("b.mdp");
    s.save(folder.0.join("b.md")).unwrap();
    s.save(other.clone()).unwrap();
    assert_eq!(entries(&other), ["document.md", "manifest.json"]);
}

#[test]
fn only_pictures_are_taken_in() {
    let folder = Folder::new("only");
    // The name says nothing: one is a picture and the others are not.
    std::fs::write(folder.0.join("real.txt"), png()).unwrap();
    std::fs::write(folder.0.join("fake.png"), "TOP SECRET").unwrap();
    std::fs::write(folder.0.join("BM.txt"), "BM is how a bitmap starts").unwrap();
    std::fs::write(folder.0.join("badge.svg"), "<svg xmlns='x'></svg>").unwrap();
    let page = folder.page("![](real.txt) ![](fake.png) ![](BM.txt) ![](badge.svg)\n");
    let mut s = shell(&page, Online::AskLink);
    let package = folder.0.join("a.mdp");
    s.save(package.clone()).unwrap();
    assert_eq!(entries(&package), ["assets/badge.svg", "assets/real.txt", "document.md", "manifest.json"]);
}

#[test]
fn unrecognised_files_are_pointed_out() {
    let folder = Folder::new("unknown");
    let files: &[(&str, &[u8])] = &[
        ("document.md", b"Hi\n"),
        ("assets/a.png", &png()),
        ("assets/evil.exe", b"MZ"),
        ("payload/run.bat", b"x"),
        ("comments.json", b"{}"),
    ];
    let package = folder.package(files);
    let mut s = shell(&package, Online::AskLink);
    assert!(s.asks_about_files());
    assert_eq!(s.tab().file.unknown, ["assets/evil.exe", "payload/run.bat"]);
    // Nothing behind it can be reached, and Escape is not an answer.
    assert!(find(&mut s, Target::Tool(Command::Checklist)).is_none());
    press_escape(&mut s);
    assert!(s.asks_about_files());
    let told = s.agent("list_documents", &serde_json::json!({}), "x").unwrap();
    assert_eq!(told["documents"][0]["unrecognised_files"][1], "payload/run.bat");

    click(&mut s, Target::KeepFiles);
    assert!(!s.asks_about_files() && !s.tab().is_dirty());
    s.save(package.clone()).unwrap();
    assert!(entries(&package).contains(&"payload/run.bat".to_owned()));

    let mut s = shell(&package, Online::AskLink);
    click(&mut s, Target::RemoveFiles);
    assert!(!s.asks_about_files() && s.tab().is_dirty());
    s.save(package.clone()).unwrap();
    assert!(!s.tab().is_dirty());
    assert_eq!(entries(&package), ["document.md", "manifest.json"]);
    assert!(!shell(&package, Online::AskLink).asks_about_files());

    // One made here has nothing to point out, and hidden streams are refused.
    let package = folder.package(&[("document.md", b"Hi\n"), ("assets/a.png:x", b"MZ")]);
    assert!(s.open(&folder.0.join("a.mdp")).is_ok(), "already open");
    let mut other = Shell::new(1.0, Settings::default(), Arc::new(|| {}));
    assert!(other.open(&package).is_err());
}
