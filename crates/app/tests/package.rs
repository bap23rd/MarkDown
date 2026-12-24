//! Saving as `.mdp` and exporting back to plain Markdown.

use std::path::PathBuf;
use std::sync::Arc;

use markdown::assets::Source;
use markdown::settings::Settings;
use markdown::shell::Shell;
use markdown_core::export::Flavor;

/// A folder of files that is removed afterwards.
struct Folder(PathBuf);

impl Folder {
    fn new(name: &str) -> Self {
        let folder = std::env::temp_dir().join(format!("markdown-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        Self(folder)
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn shell() -> Shell {
    let mut shell = Shell::new(1.0, Settings::default(), Arc::new(|| {}));
    shell.resize(900.0, 600.0);
    shell
}

fn pixel() -> Source {
    Source::Pixels { width: 1, height: 1, rgba: vec![10, 20, 30, 255] }
}

fn entries(path: &std::path::Path) -> Vec<String> {
    let archive = zip::ZipArchive::new(std::fs::File::open(path).unwrap()).unwrap();
    let mut names: Vec<String> = archive.file_names().map(|n| n.unwrap().into_owned()).collect();
    names.sort();
    names
}

#[test]
fn a_package_carries_its_pictures() {
    let folder = Folder::new("package");
    // A picture that lives somewhere else entirely.
    let photo = folder.0.join("elsewhere");
    std::fs::create_dir_all(&photo).unwrap();
    image::RgbaImage::new(1, 1).save_with_format(photo.join("photo.png"), image::ImageFormat::Png).unwrap();

    let mut shell = shell();
    shell.editor().insert("Words\n\n![p](elsewhere/photo.png)\n\n");
    shell.save(folder.0.join("notes.md")).unwrap();
    let end = shell.editor().text().len();
    shell.editor().select(end, end);
    shell.add_picture(pixel()).unwrap();

    let package = folder.0.join("notes.mdp");
    shell.save(package.clone()).unwrap();
    assert_eq!(
        entries(&package),
        ["assets/image.png", "assets/photo.png", "document.md", "manifest.json"]
    );
    let text = shell.editor().text().to_owned();
    assert!(text.contains("![p](assets/photo.png)") && text.contains("![image](assets/image.png)"));

    // It opens on its own, with everything it came from gone.
    std::fs::remove_dir_all(&photo).unwrap();
    std::fs::remove_dir_all(folder.0.join("notes.assets")).unwrap();
    let mut other = self::shell();
    other.open(&package).unwrap();
    assert_eq!(other.editor().text(), text);
    other.save(package.clone()).unwrap();
    assert_eq!(entries(&package).len(), 4);

    // A picture no longer linked is left out.
    let without = other.editor().text().replace("![p](assets/photo.png)", "");
    let all = 0..other.editor().text().len();
    other.editor().replace(all, &without);
    other.save(package.clone()).unwrap();
    assert_eq!(entries(&package), ["assets/image.png", "document.md", "manifest.json"]);

    // Saved as a plain file again, the pictures go beside it.
    let plain = folder.0.join("back.md");
    other.save(plain).unwrap();
    assert!(other.editor().text().contains("![image](back.assets/image.png)"));
    assert!(folder.0.join("back.assets/image.png").is_file());
}

#[test]
fn entries_it_does_not_know_are_kept() {
    use std::io::Write;
    let folder = Folder::new("unknown");
    let package = folder.0.join("a.mdp");
    let mut zip = zip::ZipWriter::new(std::fs::File::create(&package).unwrap());
    for (name, text) in [("document.md", "Hi\r\nthere\r\n"), ("comments.json", "[1]")] {
        zip.start_file(name, zip::write::SimpleFileOptions::default()).unwrap();
        zip.write_all(text.as_bytes()).unwrap();
    }
    zip.finish().unwrap();

    let mut shell = shell();
    shell.open(&package).unwrap();
    assert_eq!(shell.editor().text(), "Hi\nthere\n");
    shell.save(package.clone()).unwrap();
    assert_eq!(entries(&package), ["comments.json", "document.md", "manifest.json"]);
    let mut archive = zip::ZipArchive::new(std::fs::File::open(&package).unwrap()).unwrap();
    let mut text = String::new();
    std::io::Read::read_to_string(&mut archive.by_name("document.md").unwrap(), &mut text).unwrap();
    assert_eq!(text, "Hi\r\nthere\r\n");
}

#[test]
fn damaged_and_dangerous_packages_are_refused() {
    use std::io::Write;
    let folder = Folder::new("damaged");
    let path = folder.0.join("bad.mdp");
    std::fs::write(&path, b"not a zip").unwrap();
    let mut shell = shell();
    assert!(shell.open(&path).is_err());

    for names in [&["other.txt"][..], &["document.md", "../../escaped.txt"]] {
        let mut zip = zip::ZipWriter::new(std::fs::File::create(&path).unwrap());
        for name in names {
            zip.start_file(*name, zip::write::SimpleFileOptions::default()).unwrap();
            zip.write_all(b"x").unwrap();
        }
        zip.finish().unwrap();
        assert!(shell.open(&path).is_err(), "{names:?}");
    }
    assert_eq!(shell.tabs.len(), 1);
}

#[test]
fn export_copies_pictures_and_leaves_the_original() {
    let folder = Folder::new("export");
    let mut shell = shell();
    shell.editor().insert("A <c red>red</c> word.\n\n");
    shell.add_picture(pixel()).unwrap();
    let package = folder.0.join("report.mdp");
    shell.save(package.clone()).unwrap();
    let before = shell.editor().text().to_owned();

    let out = folder.0.join("out");
    std::fs::create_dir_all(&out).unwrap();
    shell.export(out.join("report.md"), Flavor::Clean).unwrap();
    let written = std::fs::read_to_string(out.join("report.md")).unwrap();
    assert_eq!(written, "A red word.\n\n![image](report.assets/image.png)");
    assert!(out.join("report.assets/image.png").is_file());
    assert_eq!(shell.editor().text(), before);
    assert!(!shell.editor().doc.is_dirty());

    assert!(shell.export(package, Flavor::Clean).is_err(), "not over the original");
    assert!(shell.plain_copy(Flavor::Compatible).contains("<span style=\"color: #c0392b\">"));
}
