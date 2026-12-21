//! Clicks and types through the whole interface, without a window.

use std::path::PathBuf;
use std::sync::Arc;

use markdown::paint::Painter;
use markdown::settings::Settings;
use markdown::shell::{Command, Outcome, Shell, Target};
use winit::keyboard::{Key, ModifiersState, NamedKey};

struct Window {
    shell: Shell,
    painter: Painter,
}

impl Window {
    fn new() -> Self {
        let mut shell = Shell::new(1.0, Settings::default(), Arc::new(|| {}));
        shell.resize(1000.0, 700.0);
        Self { shell, painter: Painter::new(1000, 700) }
    }

    /// Click the middle of something, found by looking for it on screen.
    #[track_caller]
    fn click(&mut self, target: Target) -> Outcome {
        self.shell.draw(&mut self.painter);
        for y in (0..700).step_by(3) {
            for x in (0..1000).step_by(3) {
                if self.shell.target(x as f32, y as f32) == Some(target) {
                    self.shell.mouse_moved(x as f32 + 3.0, y as f32 + 3.0);
                    let outcome = self.shell.mouse_down(false);
                    self.shell.mouse_up();
                    return outcome;
                }
            }
        }
        panic!("{target:?} is not on screen");
    }

    fn ctrl(&mut self, c: &str) -> Outcome {
        self.shell.key(&Key::Character(c.into()), None, ModifiersState::CONTROL)
    }

    fn press(&mut self, key: NamedKey) -> Outcome {
        self.shell.key(&Key::Named(key), None, ModifiersState::empty())
    }

    fn type_text(&mut self, text: &str) {
        for c in text.chars() {
            let c = c.to_string();
            self.shell.key(&Key::Character(c.as_str().into()), Some(&c), ModifiersState::empty());
        }
    }

    fn text(&mut self) -> String {
        self.shell.editor().text().to_owned()
    }

    fn names(&self) -> Vec<String> {
        self.shell.tabs.iter().map(|t| t.file.name()).collect()
    }
}

/// A folder of files that is removed afterwards.
struct Folder(PathBuf);

impl Folder {
    fn new(name: &str, files: &[(&str, &str)]) -> Self {
        let folder = std::env::temp_dir().join(format!("markdown-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        for (file, text) in files {
            std::fs::write(folder.join(file), text).unwrap();
        }
        Self(folder)
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[test]
fn tabs_keep_their_own_text_and_undo() {
    let folder = Folder::new("tabs", &[("a.md", "one"), ("b.md", "two")]);
    let mut w = Window::new();
    w.shell.open(&folder.0.join("a.md")).unwrap();
    assert_eq!(w.names(), ["a.md"], "the blank tab is replaced");
    w.type_text("X");
    w.shell.open(&folder.0.join("b.md")).unwrap();
    w.type_text("Y");
    assert_eq!((w.names().len(), w.text().as_str()), (2, "Ytwo"));

    w.click(Target::Tab(0));
    assert_eq!(w.text(), "Xone");
    // Undo still works after switching away and back.
    w.ctrl("z");
    assert_eq!(w.text(), "one");
    w.shell.open(&folder.0.join("B.MD")).unwrap();
    assert_eq!((w.shell.active, w.names().len()), (1, 2), "already open");
    assert_eq!(w.text(), "Ytwo");
}

#[test]
fn closing_tabs_asks_first_and_never_leaves_none() {
    let mut w = Window::new();
    w.type_text("unsaved");
    assert_eq!(w.click(Target::CloseTab(0)), Outcome::Ask(Command::CloseTab(0)));
    assert_eq!(w.text(), "unsaved", "nothing closes until the question is answered");
    assert_eq!(w.ctrl("w"), Outcome::Ask(Command::CloseTab(0)));
    w.click(Target::NewTab);
    assert_eq!(w.shell.tabs.len(), 2);
    w.shell.close_tab(0);
    w.shell.close_tab(0);
    assert_eq!((w.names(), w.text()), (vec!["Untitled".to_owned()], String::new()));
}

#[test]
fn every_menu_entry_can_be_clicked() {
    for menu in 0..3 {
        for item in 0..14 {
            let mut w = Window::new();
            w.type_text("some words");
            w.click(Target::Menu(menu));
            w.shell.draw(&mut w.painter);
            let there = (0..700).any(|y| (0..300).any(|x| {
                w.shell.target(x as f32, y as f32) == Some(Target::Item(item))
            }));
            if there {
                assert_ne!(w.click(Target::Item(item)), Outcome::Ignored, "{menu} {item}");
                w.shell.draw(&mut w.painter);
            }
        }
    }
}

#[test]
fn menus_work_from_the_keyboard() {
    let mut w = Window::new();
    w.type_text("word");
    w.shell.key(&Key::Character("e".into()), None, ModifiersState::ALT);
    w.press(NamedKey::ArrowDown);
    w.press(NamedKey::Enter);
    assert_eq!(w.text(), "", "Edit, Undo");
    w.shell.key(&Key::Character("v".into()), None, ModifiersState::ALT);
    w.press(NamedKey::Escape);
    w.type_text("back on the page");
    assert_eq!(w.text(), "back on the page");
}

#[test]
fn clicking_away_from_a_menu_only_closes_it() {
    let mut w = Window::new();
    w.type_text("word");
    w.click(Target::Menu(0));
    w.shell.draw(&mut w.painter);
    w.shell.mouse_moved(600.0, 400.0);
    assert_eq!(w.shell.mouse_down(false), Outcome::Done);
    assert_eq!(w.shell.editor().head(), 4);
}

#[test]
fn find_steps_through_matches_and_wraps() {
    let mut w = Window::new();
    w.type_text("cat Cat dog cat");
    w.shell.editor().select(0, 0);
    w.ctrl("f");
    w.type_text("cat");
    let at = |w: &mut Window| w.shell.editor().selection().start;
    assert_eq!(at(&mut w), 0);
    let mut visited = vec![];
    for _ in 0..3 {
        w.press(NamedKey::Enter);
        visited.push(at(&mut w));
    }
    assert_eq!(visited, [4, 12, 0]);
    w.click(Target::PreviousMatch);
    assert_eq!(at(&mut w), 12);
    w.click(Target::MatchCase);
    assert_eq!(w.shell.editor().highlights.len(), 2);
    assert_eq!(w.text(), "cat Cat dog cat", "typing in the box leaves the page alone");
    w.press(NamedKey::Escape);
    assert!(w.shell.editor().highlights.is_empty());
    w.type_text("X");
    assert_eq!(w.text(), "cat Cat dog X");
}

#[test]
fn replacing() {
    let mut w = Window::new();
    w.type_text("cat Cat dog cat");
    w.shell.editor().select(0, 0);
    w.ctrl("f");
    w.type_text("cat");
    w.press(NamedKey::Tab);
    w.type_text("bird");
    w.click(Target::ReplaceOne);
    assert_eq!(w.text(), "bird Cat dog cat");
    w.click(Target::ReplaceAll);
    assert_eq!(w.text(), "bird bird dog bird");
    w.click(Target::ReplaceAll);
    assert_eq!(w.text(), "bird bird dog bird", "nothing left to replace");
    w.press(NamedKey::Escape);
    w.ctrl("z");
    assert_eq!(w.text(), "bird Cat dog cat", "replacing all is one step");
}

#[test]
fn settings_survive_a_restart() {
    let folder = Folder::new("settings", &[("a.md", "one")]);
    let file = Some(folder.0.join("made").join("settings.txt"));
    let mut shell = Shell::new(1.0, Settings::load(file.clone()), Arc::new(|| {}));
    shell.run(Command::Dark);
    shell.open(&folder.0.join("a.md")).unwrap();
    assert!(shell.open(&folder.0.join("missing.md")).is_err());
    let loaded = Settings::load(file);
    assert!(loaded.dark);
    assert_eq!(loaded.recent, [folder.0.join("a.md")]);
}

#[test]
fn saving_under_a_new_name() {
    let folder = Folder::new("saving", &[]);
    let mut w = Window::new();
    w.type_text("text");
    assert!(w.shell.title().starts_with("• Untitled"));
    w.shell.save(folder.0.join("new.md")).unwrap();
    assert_eq!(w.shell.title(), "new.md - MarkDown");
    assert_eq!(std::fs::read_to_string(folder.0.join("new.md")).unwrap(), "text");
}

#[test]
fn clicking_typing_and_saving_keeps_the_rest_of_the_file() {
    let folder = Folder::new("click", &[("a.md", "# First\n\nHello world"), ("b.md", "# Second")]);
    let path = folder.0.join("a.md");
    let mut w = Window::new();
    w.shell.open(&path).unwrap();
    w.shell.open(&folder.0.join("b.md")).unwrap();
    w.click(Target::Tab(0));
    for y in (100..600).step_by(7) {
        w.shell.draw(&mut w.painter);
        w.shell.mouse_moved(600.0, y as f32);
        w.shell.mouse_down(false);
        w.shell.mouse_up();
        w.type_text("x");
        w.shell.save(path.clone()).unwrap();
        let saved = std::fs::read_to_string(&path).unwrap();
        assert_eq!(saved.replace('x', ""), "# First\n\nHello world", "clicked at {y}");
    }
}

#[test]
fn the_outline_leads_to_headings() {
    let mut w = Window::new();
    let sections: String =
        (1..=60).map(|n| format!("## Part *{n}*\n\n{}\n\n", "words ".repeat(150))).collect();
    w.shell.paste(&format!("# Title\n\n```\n# not one\n```\n\n{sections}"));
    w.shell.run(Command::Outline);
    w.shell.editor().select(0, 0);
    // Clicking puts that heading at the top of the page, with the cursor in it.
    for heading in [5, 0, 9, 3] {
        assert_eq!(w.click(Target::Heading(heading)), Outcome::Done);
        let headings = w.shell.editor().headings();
        assert_eq!(headings.len(), 61);
        let head = w.shell.editor().head();
        let under = headings.iter().rposition(|h| h.at <= head);
        assert_eq!(under, Some(heading), "clicked {heading}");
        assert!(w.shell.caret().unwrap().y - w.shell.page().y < 60.0);
    }
    assert_eq!(w.shell.editor().headings()[1].text, "Part 1");

    // The wheel scrolls whichever side the mouse is over.
    w.shell.draw(&mut w.painter);
    let before = w.shell.editor().scroll;
    w.shell.mouse_moved(100.0, 400.0);
    w.shell.scroll(100_000.0);
    assert_eq!(w.shell.editor().scroll, before);
    assert_eq!(w.click(Target::Heading(60)), Outcome::Done);
    let source = w.shell.editor().headings();
    w.shell.run(Command::Source);
    assert_eq!(w.shell.editor().headings(), source, "the same in the source view");
}

/// With the outline open the page starts further right, and so must clicks.
#[test]
fn clicks_land_correctly_beside_the_outline() {
    let mut w = Window::new();
    w.shell.paste("# One\n\nSome words here");
    for _ in 0..2 {
        w.shell.run(Command::Outline);
        let at = w.text().find("words").unwrap();
        w.shell.editor().select(at, at);
        w.shell.draw(&mut w.painter);
        let caret = w.shell.caret().unwrap();
        w.shell.editor().select(0, 0);
        w.shell.mouse_moved(caret.x + 1.0, caret.y + caret.h / 2.0);
        w.shell.mouse_down(false);
        w.shell.mouse_up();
        assert_eq!(w.shell.editor().head(), at);
        w.shell.editor().select(0, 0);
        w.shell.drop_at(caret.x + 1.0, caret.y + caret.h / 2.0);
        assert_eq!(w.shell.editor().head(), at);
    }
}

/// Only changed parts are drawn again, which must never show.
#[test]
fn partial_drawing_matches_drawing_everything() {
    let mut w = Window::new();
    let demo = concat!(env!("CARGO_MANIFEST_DIR"), "/../../Resources/demo/Demo.md");
    w.shell.open(std::path::Path::new(demo)).unwrap();
    w.shell.paste("```rust\nfn a() {} // Z\u{301}\u{302}\u{303}a\n```\n\n");
    w.shell.draw(&mut w.painter);
    let mut seed = 11u64;
    let mut random = |n: usize| {
        seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        (seed >> 33) as usize % n
    };
    let (mut drawn, mut rows, mut last) = (0, 0, None);
    for step in 0..400 {
        let action = random(16);
        let length = w.shell.editor().text().len();
        match action {
            0..=5 => w.shell.insert(["a", " word", "**", "Å", "<c red>x</c>", "\u{301}"][random(6)]),
            6 => w.shell.paste("\n\n- [x] done\n\n> quote\n"),
            7 => w.shell.editor().undo(),
            8 | 9 => w.shell.scroll(random(500) as f32 - 250.0),
            10 | 11 => {
                let mut at = [random(length + 1), random(length + 1)];
                for at in &mut at {
                    while !w.shell.editor().text().is_char_boundary(*at) {
                        *at -= 1;
                    }
                }
                w.shell.editor().select(at[0], if action == 10 { at[0] } else { at[1] });
                w.shell.editor().reveal_cursor();
            }
            12 => {
                w.shell.mouse_moved(random(1000) as f32, random(700) as f32);
            }
            13 => {
                w.shell.run([Command::Outline, Command::Dark, Command::Source, Command::Find][random(4)]);
            }
            _ => {
                w.click(Target::Menu(random(3)));
            }
        }
        w.shell.draw(&mut w.painter);
        drawn += 1;
        rows += w.painter.changed().iter().map(|r| r.len()).sum::<usize>();
        // A picture may finish loading between the two drawings, so look again.
        // A row wrongly left alone would stay wrong.
        let wrong = (0..40).find_map(|_| {
            let mut whole = Painter::new(1000, 700);
            w.shell.draw(&mut whole);
            let (left, right) = (w.painter.pixmap.data(), whole.pixmap.data());
            let wrong = (0..700).find(|y| left[y * 1000..][..1000] != right[y * 1000..][..1000]);
            if wrong.is_some() {
                std::thread::sleep(std::time::Duration::from_millis(25));
                w.shell.draw(&mut w.painter);
            }
            wrong.is_none().then_some(()).or_else(|| { last = wrong; None })
        });
        assert!(wrong.is_some(), "row {last:?} differs after step {step}, action {action}");
    }
    assert!(rows < drawn * 700 * 3 / 4, "drew {rows} rows in {drawn} frames");
}

#[test]
fn a_letter_redraws_one_line() {
    let mut w = Window::new();
    w.shell.paste(&"Some words in a paragraph.\n\n".repeat(30));
    w.shell.editor().select(4, 4);
    w.shell.editor().reveal_cursor();
    w.shell.draw(&mut w.painter);
    w.shell.insert("s");
    w.shell.draw(&mut w.painter);
    let changed = w.painter.changed().to_vec();
    assert!(changed.iter().map(|r| r.len()).sum::<usize>() < 130, "{changed:?}");
    w.shell.draw(&mut w.painter);
    assert!(w.painter.changed().is_empty(), "nothing changed, so nothing is drawn");
}
