//! Pictures must keep showing wherever their document is saved.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use markdown::assets::{self, Source};
use markdown::settings::Settings;
use markdown::shell::Shell;
use markdown_core::parse::{PieceKind, parse};

struct Folder(PathBuf);

impl Folder {
    fn new(name: &str) -> Self {
        let folder = std::env::temp_dir().join(format!("markdown-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(folder.join("other place")).unwrap();
        Self(folder)
    }

    fn shell(&self) -> Shell {
        let settings = Settings::load(Some(self.0.join("app").join("settings.txt")));
        Shell::new(1.0, settings, Arc::new(|| {}))
    }

    fn file(&self, name: &str, bytes: &[u8]) -> PathBuf {
        let path = self.0.join(name);
        std::fs::write(&path, bytes).unwrap();
        path
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn pixels(shade: u8) -> Source {
    Source::Pixels { width: 2, height: 2, rgba: vec![shade; 16] }
}

/// The files the document's pictures lead to, all of which must exist.
#[track_caller]
fn pictures(text: &str, document: Option<&Path>) -> Vec<PathBuf> {
    let mut found = vec![];
    for piece in parse(text).iter().flat_map(|r| &r.content).flat_map(|c| &c.pieces) {
        if let PieceKind::Image(_, image) = &piece.kind {
            let file = assets::resolve(&image.src, document.and_then(Path::parent)).unwrap();
            assert!(file.is_file(), "{} leads to {file:?}", image.src);
            found.push(file);
        }
    }
    found
}

#[test]
fn pasting_into_a_saved_document() {
    let folder = Folder::new("paste");
    let document = folder.file("My notes (1).md", b"word");
    let mut shell = folder.shell();
    shell.open(&document).unwrap();
    shell.editor().select(4, 4);
    shell.add_picture(pixels(9)).unwrap();
    assert_eq!(
        shell.editor().text(),
        "word ![image](My%20notes%20%281%29.assets/image.png)"
    );
    shell.add_picture(pixels(200)).unwrap();
    shell.add_picture(pixels(9)).unwrap();
    let found = pictures(shell.editor().text(), Some(&document));
    assert_eq!(found.len(), 3);
    assert_ne!(found[0], found[1], "never overwrites another picture");
    assert_eq!(found[0], found[2], "keeps one copy of the same picture");
    assert_eq!(image::open(&found[0]).unwrap().to_rgba8().into_raw(), vec![9; 16]);
}

#[test]
fn pictures_follow_a_document_to_its_first_file_and_beyond() {
    let folder = Folder::new("follow");
    let mut shell = folder.shell();
    shell.insert("Before.\n\n");
    shell.add_picture(pixels(1)).unwrap();
    let text = shell.editor().text().to_owned();
    assert!(pictures(&text, None)[0].starts_with(folder.0.join("app")));

    let first = folder.0.join("a.md");
    shell.save(first.clone()).unwrap();
    assert_eq!(shell.editor().text(), "Before.\n\n![image](a.assets/image.png)");
    assert_eq!(shell.editor().head(), shell.editor().text().len(), "the cursor stays put");
    assert_eq!(std::fs::read_to_string(&first).unwrap(), shell.editor().text());
    pictures(shell.editor().text(), Some(&first));

    let second = folder.0.join("other place").join("b.md");
    shell.save(second.clone()).unwrap();
    assert_eq!(shell.editor().text(), "Before.\n\n![image](b.assets/image.png)");
    pictures(shell.editor().text(), Some(&second));
    // The first file is left whole.
    pictures(&std::fs::read_to_string(&first).unwrap(), Some(&first));

    // Saving again in place changes nothing.
    shell.save(second.clone()).unwrap();
    assert_eq!(shell.editor().text(), "Before.\n\n![image](b.assets/image.png)");
}

#[test]
fn files_beside_the_document_are_linked_and_others_copied() {
    let folder = Folder::new("files");
    let document = folder.file("doc.md", b"");
    let near = folder.file("50% [a] _b_ `c`.png", b"near");
    let far_folder = Folder::new("files-far");
    let far = far_folder.file("far é.png", b"far");
    let mut shell = folder.shell();
    shell.open(&document).unwrap();
    for file in [&near, &far] {
        shell.add_picture(Source::File(file.clone())).unwrap();
    }
    let found = pictures(shell.editor().text(), Some(&document));
    assert_eq!(found, [near, folder.0.join("doc.assets").join("far é.png")]);
    assert_eq!(std::fs::read(&found[1]).unwrap(), b"far");
}

#[test]
fn a_failed_save_leaves_the_text_alone() {
    let folder = Folder::new("failed");
    let mut shell = folder.shell();
    shell.add_picture(pixels(1)).unwrap();
    let before = shell.editor().text().to_owned();
    // A folder is in the way of the file.
    let blocked = folder.0.join("taken.md");
    std::fs::create_dir(&blocked).unwrap();
    assert!(shell.save(blocked).is_err());
    assert_eq!(shell.editor().text(), before);
    assert!(shell.editor().doc.is_dirty());
}

#[test]
fn links_find_their_files() {
    let folder = Folder::new("links");
    let odd = folder.file("a%20b.png", b"");
    folder.file("c d.png", b"");
    let here = Some(folder.0.as_path());
    assert_eq!(assets::resolve("a%20b.png", here), Some(odd.clone()), "a name with %20 in it");
    assert_eq!(assets::resolve("c%20d.png", here), Some(folder.0.join("c d.png")));
    assert_eq!(assets::resolve("other%20place/../c d.png", here), Some(folder.0.join("c d.png")));
    assert_eq!(assets::resolve(&odd.to_string_lossy(), None), Some(odd));
    assert_eq!(assets::resolve("https://example.com/a.png", here), None);
    assert_eq!(assets::resolve("100%.png", here), Some(folder.0.join("100%.png")));
}

#[test]
fn the_cursor_beside_a_picture_is_as_tall_as_text() {
    let folder = Folder::new("caret");
    let mut shell = folder.shell();
    shell.resize(900.0, 700.0);
    let tall = Source::Pixels { width: 50, height: 200, rgba: vec![0; 40_000] };
    shell.insert("word");
    let normal = shell.caret().unwrap();
    shell.add_picture(tall).unwrap();
    let beside = shell.caret().unwrap();
    assert!(beside.h <= normal.h, "{beside:?} against {normal:?}");
    assert!(beside.y > normal.y + 100.0, "at the lower edge, where the text is");
}

#[test]
fn size_and_side_are_written_into_the_text() {
    use markdown::editor::Editor;
    use markdown::images::Images;
    use markdown::layout::Engine;
    use markdown_core::parse::Side;

    let folder = std::env::temp_dir().join(format!("markdown-resize-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    let pixels = image::RgbaImage::from_pixel(200, 100, image::Rgba([9, 9, 9, 255]));
    pixels.save(folder.join("a b.png")).unwrap();

    let mut images = Images::new(Arc::new(|| {}));
    images.set_folder(Some(&folder));
    let text = "![p](a%20b.png \"T\")\n\nwords\n";
    let mut e = Editor::new(text.to_owned(), Engine::new(1.0), images);
    e.resize(900.0, 600.0);
    e.visible();
    let rect = e.picture_rect(0).expect("drawn");
    assert_eq!((rect.w, rect.h), (200.0, 100.0));
    assert_eq!(e.picture_under(rect.x + 5.0, rect.y + 5.0).map(|p| p.0), Some(0));

    e.set_picture_width(0, Some(100.0));
    assert_eq!(e.text(), "<img src=\"a%20b.png\" alt=\"p\" title=\"T\" width=100>\n\nwords\n");
    e.visible();
    assert_eq!(e.picture_rect(0).map(|r| (r.w, r.h)), Some((100.0, 50.0)));
    e.set_picture_side(0, Some(Side::Right));
    assert!(e.text().contains("width=100 float=right>"), "{}", e.text());
    e.visible();
    assert!(e.picture_rect(0).unwrap().x > rect.x + 100.0);

    // With nothing left to say it is Markdown again, unless it has a title.
    e.set_picture_side(0, None);
    e.set_picture_width(0, None);
    assert_eq!(e.text(), "<img src=\"a%20b.png\" alt=\"p\" title=\"T\">\n\nwords\n");
    e.undo();
    e.undo();
    e.undo();
    e.undo();
    assert_eq!(e.text(), text);

    // Lines under it stay Markdown.
    let mut e = Editor::new("![p](x.png)\n**bold**".to_owned(), Engine::new(1.0), Images::new(Arc::new(|| {})));
    e.resize(900.0, 600.0);
    e.set_picture_width(0, Some(50.0));
    assert_eq!(e.text(), "<img src=\"x.png\" alt=\"p\" width=50>\n\n**bold**");
    e.set_picture_width(0, None);
    assert_eq!(e.text(), "![p](x.png)\n\n**bold**");

    std::fs::remove_dir_all(folder).unwrap();
}

#[test]
fn a_selected_picture_is_what_gets_copied() {
    use std::sync::Arc;

    use markdown::editor::{Editor, Move};
    use markdown::images::Images;
    use markdown::layout::Engine;

    let text = "a ![x](p.png) b";
    let mut e = Editor::new(text.into(), Engine::new(1.0), Images::new(Arc::new(|| {})));
    e.resize(900.0, 600.0);
    assert!(e.selected_picture().is_none());
    e.select(2, 13);
    assert_eq!(e.selected_picture().unwrap().1.src, "p.png");
    // With words as well, it is the words that are copied.
    e.select(0, 13);
    assert!(e.selected_picture().is_none());
    // Typing does not replace the picture; Delete removes it.
    e.select(2, 13);
    e.insert("!");
    assert_eq!(e.text(), "a ![x](p.png)! b");
    e.select(2, 13);
    e.delete(Move::Left);
    assert_eq!(e.text(), "a ! b");
}
