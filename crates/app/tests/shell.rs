//! Clicks and types through the whole interface, without a window.

use std::path::PathBuf;
use std::sync::Arc;

use markdown::paint::Painter;
use markdown::settings::Settings;
use markdown::editor::Format;
use markdown::shell::{Command, Outcome, Shell, Target, View};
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
        let action = random(19);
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
            14 | 15 => {
                w.click(Target::Menu(random(4)));
            }
            16 => {
                w.shell.run([Command::Split, Command::Toolbar, Command::OtherPane][random(3)]);
            }
            17 => {
                let formats = [Format::Bold, Format::Heading(2), Format::Bullets, Format::Quote];
                w.shell.run(Command::Format(formats[random(4)]));
            }
            _ => {
                w.shell.mouse_moved(200.0 + random(700) as f32, 200.0 + random(400) as f32);
                w.shell.mouse_down(false);
                w.shell.mouse_up();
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

impl Window {
    /// Click a place in one half of the split view.
    fn click_at(&mut self, x: f32, y: f32) {
        self.shell.mouse_moved(x, y);
        self.shell.mouse_down(false);
        self.shell.mouse_up();
        self.shell.draw(&mut self.painter);
    }

    #[track_caller]
    fn check_split(&mut self, text: &str) {
        self.shell.draw(&mut self.painter);
        assert_eq!(self.text(), text);
        assert_eq!(self.shell.tab().beside().expect("two panes").text(), text);
    }
}

#[test]
fn both_halves_of_a_split_edit_one_document() {
    let folder = Folder::new("split", &[("a.md", "# One\r\n\r\nSome **bold** words\r\n")]);
    let file = folder.0.join("a.md");
    let mut w = Window::new();
    w.shell.open(&file).unwrap();
    w.shell.editor().select(5, 5);
    w.click(Target::View(View::Split));
    let (page, source) = (w.shell.page(), w.shell.other_page().unwrap());
    assert!(source.x + source.w <= page.x, "the source is on the left");
    w.type_text("!");
    w.check_split("# One!\n\nSome **bold** words\n");

    // Click at the end of the source's first line, and type there.
    w.click_at(source.x + source.w - 40.0, source.y + 52.0);
    assert_eq!(w.shell.page().x, source.x, "now working in the source");
    assert_eq!(w.shell.editor().head(), 6);
    w.type_text("?");
    w.check_split("# One!?\n\nSome **bold** words\n");
    w.press(NamedKey::F6);
    assert_eq!(w.shell.page().x, page.x);
    w.type_text(" é");
    w.check_split("# One!? é\n\nSome **bold** words\n");

    // One history, whichever half the edits were made in.
    let mut seen = vec![];
    for _ in 0..6 {
        w.ctrl("z");
        w.shell.draw(&mut w.painter);
        let text = w.text();
        assert_eq!(w.shell.tab().beside().unwrap().text(), text);
        if seen.last() != Some(&text) {
            seen.push(text);
        }
    }
    assert_eq!(seen.last().unwrap(), "# One\n\nSome **bold** words\n");
    assert!(seen.contains(&"# One!\n\nSome **bold** words\n".to_owned()), "{seen:?}");
    while w.text() != "# One!? é\n\nSome **bold** words\n" {
        let before = w.text();
        w.ctrl("y");
        assert_ne!(w.text(), before);
    }

    // Saving and closing the split keep everything.
    w.press(NamedKey::F6);
    w.shell.save(file.clone()).unwrap();
    assert!(!w.shell.editor().doc.is_dirty());
    let saved = std::fs::read_to_string(&file).unwrap();
    assert_eq!(saved, "# One!? é\r\n\r\nSome **bold** words\r\n");
    w.click(Target::View(View::Live));
    assert!(w.shell.other_page().is_none());
    assert_eq!(w.text(), "# One!? é\n\nSome **bold** words\n");
    w.ctrl("z");
    assert_ne!(w.text(), "# One!? é\n\nSome **bold** words\n", "history survives");
    for view in [View::Source, View::Split, View::Source, View::Live, View::Split, View::Live] {
        w.click(Target::View(view));
        assert_eq!(w.shell.tab().view(), view);
    }
}

/// What the top of a pane shows, roughly: the section number there.
fn section(editor: &markdown::editor::Editor) -> usize {
    editor.text()[..editor.top_position()].matches("## ").count()
}

#[test]
fn split_halves_scroll_together() {
    let mut w = Window::new();
    let text: String =
        (1..=80).map(|n| format!("## Part {n}\n\n{}\n\n- a\n- b\n\n", "words ".repeat(70))).collect();
    w.shell.paste(&text);
    w.shell.run(Command::Split);
    w.shell.editor().select(0, 0);
    w.shell.editor().reveal_cursor();
    w.shell.draw(&mut w.painter);
    let (page, source) = (w.shell.page(), w.shell.other_page().unwrap());
    for over in [page, source] {
        w.shell.mouse_moved(over.x + 50.0, over.y + 100.0);
        for amount in [900.0, 4_000.0, 7_000.0, -3_000.0] {
            w.shell.scroll(amount);
            w.shell.draw(&mut w.painter);
            let (a, b) = (section(w.shell.editor()), section(w.shell.tab().beside().unwrap()));
            assert!(a.abs_diff(b) <= 1, "sections {a} and {b}");
            assert!(a > 1);
            // Drawing again must not creep.
            let at = (w.shell.editor().scroll, w.shell.tab().beside().unwrap().scroll);
            for _ in 0..3 {
                w.shell.draw(&mut w.painter);
            }
            assert_eq!(at, (w.shell.editor().scroll, w.shell.tab().beside().unwrap().scroll));
        }
        for (amount, end) in [(-1e9, true), (1e9, false)] {
            w.shell.scroll(amount);
            w.shell.draw(&mut w.painter);
            let scrolls = [w.shell.editor().scroll, w.shell.tab().beside().unwrap().scroll];
            assert_eq!(scrolls == [0.0, 0.0], end);
        }
        let last = [section(w.shell.editor()), section(w.shell.tab().beside().unwrap())];
        assert!(last.iter().all(|s| *s > 70), "both reach the end: {last:?}");
    }

    // Moving the cursor brings the other half along.
    let at = text.find("Part 40").unwrap();
    w.shell.editor().jump(at);
    w.shell.draw(&mut w.painter);
    let beside = section(w.shell.tab().beside().unwrap());
    assert!(beside.abs_diff(40) <= 2, "at {beside}");
}

/// The toolbar's menus come after the four in the menu bar.
const DROPDOWNS: std::ops::Range<usize> = 4..13;
const TABLE_MENU: usize = 12;

impl Window {
    /// Click a command in the toolbar, opening the dropdown it is in if needed.
    #[track_caller]
    fn tool(&mut self, format: Format) {
        self.shell.draw(&mut self.painter);
        let target = Target::Tool(Command::Format(format));
        if self.find(target).is_some() {
            assert_eq!(self.click(target), Outcome::Done);
            return;
        }
        for menu in DROPDOWNS {
            self.shell.draw(&mut self.painter);
            if self.find(Target::Menu(menu)).is_none() {
                continue;
            }
            self.click(Target::Menu(menu));
            for item in 0..self.shell.menu_commands().len() {
                if self.shell.menu_commands()[item] == Some(Command::Format(format)) {
                    self.shell.draw(&mut self.painter);
                    assert_eq!(self.click(Target::Item(item)), Outcome::Done);
                    return;
                }
            }
            self.press(NamedKey::Escape);
        }
        panic!("no button for {format:?}");
    }

    fn find(&self, target: Target) -> Option<(f32, f32)> {
        let (w, h) = (1000, 700);
        let points = (0..h).step_by(3).flat_map(|y| (0..w).step_by(3).map(move |x| (x, y)));
        let mut points = points.map(|(x, y)| (x as f32, y as f32));
        points.find(|(x, y)| self.shell.target(*x, *y) == Some(target))
    }
}

#[test]
fn toolbar_formats_at_any_width() {
    use Format::*;
    let mut seen = vec![];
    // The window can be made no narrower than 640.
    for width in [1000.0, 720.0, 640.0, 560.0, 480.0] {
        let mut w = Window::new();
        w.shell.resize(width, 700.0);
        w.type_text("word");
        w.shell.editor().select(0, 4);
        for (format, text) in [
            (Bold, "**word**"), (Bold, "word"), (Italic, "*word*"), (Italic, "word"),
            (Strike, "~~word~~"), (Strike, "word"), (Code, "`word`"), (Code, "word"),
            (Heading(1), "# word"), (Heading(3), "### word"), (Heading(6), "###### word"),
            (Heading(0), "word"), (Bullets, "- word"), (Numbers, "1. word"),
            (Tasks, "- [ ] word"), (Tasks, "word"), (Quote, "> word"), (Quote, "word"),
            (CodeBlock, "```\nword\n```"), (CodeBlock, "word"),
        ] {
            w.tool(format);
            assert_eq!(w.text(), text, "{format:?} at {width}");
        }
        w.shell.editor().format(Bold);
        assert_eq!(w.shell.editor().formats(), [Bold]);
        w.shell.editor().select(0, 0);
        w.tool(Table);
        w.tool(Row);
        w.tool(Column);
        assert!(w.text().contains("| --- | --- | --- | --- |"), "{}", w.text());

        w.shell.draw(&mut w.painter);
        let shown = DROPDOWNS.filter(|m| w.find(Target::Menu(*m)).is_some()).count();
        seen.push(shown);
        // Nothing runs off the window: the last button is inside it.
        let far = w.find(Target::Tool(Command::Format(Column)));
        let last = far.or_else(|| w.find(Target::Menu(TABLE_MENU))).expect("table buttons");
        assert!(last.0 + 30.0 < width, "{last:?} at {width}");
    }
    // Three arrows and three menus with room for everything.
    assert_eq!((seen[0], *seen.last().unwrap()), (6, 8), "{seen:?}");
    assert!(seen.is_sorted(), "{seen:?}");
}

#[test]
fn toolbar_is_shown_until_hidden() {
    let folder = Folder::new("toolbar", &[("old.txt", "dark=yes\ntoolbar=no\n")]);
    let (new, old) = (folder.0.join("new.txt"), folder.0.join("old.txt"));
    assert!(Settings::load(Some(new.clone())).toolbar);
    // Written before anyone could have chosen this.
    assert!(Settings::load(Some(old)).toolbar);
    let mut shell = Shell::new(1.0, Settings::load(Some(new.clone())), Arc::new(|| {}));
    shell.run(Command::Toolbar);
    assert!(!Settings::load(Some(new.clone())).toolbar);
    shell.run(Command::Toolbar);
    assert!(Settings::load(Some(new)).toolbar);
}

#[test]
fn a_dropdown_whose_button_goes_away_closes() {
    let mut w = Window::new();
    w.shell.resize(480.0, 700.0);
    w.shell.editor().format(Format::Table);
    w.shell.draw(&mut w.painter);
    w.click(Target::Menu(TABLE_MENU));
    assert!(!w.shell.menu_commands().is_empty());
    w.shell.editor().undo();
    w.shell.draw(&mut w.painter);
    assert!(w.shell.menu_commands().is_empty());
    w.type_text("still typing");
    assert_eq!(w.text(), "still typing");
}

#[test]
fn every_menu_fits_the_smallest_window() {
    let mut w = Window::new();
    w.shell.resize(640.0, 420.0);
    w.shell.editor().format(Format::Table);
    for menu in 0..DROPDOWNS.end {
        w.shell.draw(&mut w.painter);
        if w.find(Target::Menu(menu)).is_none() {
            continue;
        }
        w.click(Target::Menu(menu));
        w.shell.draw(&mut w.painter);
        let last = (0..420).rev().find_map(|y| match (0..64).find_map(|x| match w.shell.target(x as f32 * 10.0, y as f32) {
            Some(Target::Item(i)) => Some(Target::Item(i)),
            _ => None,
        }) {
            Some(Target::Item(i)) => Some((i, y)),
            _ => None,
        });
        let (item, y) = last.expect("an open menu");
        assert!(y < 419, "menu {menu} runs off the window at item {item}");
        w.press(NamedKey::Escape);
    }
}

#[test]
fn resizing_and_dark_mode_keep_the_place() {
    let text: String =
        (1..=80).map(|n| format!("## Part {n}\n\n{}\n\n- a\n- b\n\n", "words ".repeat(70))).collect();
    for view in [View::Live, View::Source, View::Split] {
        let mut w = Window::new();
        w.shell.paste(&text);
        w.shell.set_view(view);
        w.shell.editor().select(0, 0);
        w.shell.editor().reveal_cursor();
        for pane in 0..2 {
            w.shell.scroll(6_000.0);
            w.shell.draw(&mut w.painter);
            let before = section(w.shell.editor());
            assert!(before > 5);
            for step in 0..20 {
                match step % 4 {
                    0 => w.shell.resize(1009.0, 709.0),
                    1 => w.shell.resize(700.0, 500.0),
                    2 => drop(w.shell.run(Command::Dark)),
                    _ => w.shell.resize(1000.0, 700.0),
                }
                w.shell.draw(&mut w.painter);
                let now = section(w.shell.editor());
                assert!(now.abs_diff(before) <= 1, "{view:?} {pane} {step}: {before} to {now}");
                if let Some(beside) = w.shell.tab().beside() {
                    assert!(section(beside).abs_diff(now) <= 1, "{pane} {step}");
                }
            }
            w.shell.run(Command::OtherPane);
        }
    }
}

#[test]
fn a_picture_is_resized_by_its_corner_and_wrapped_by_its_buttons() {
    let folder = Folder::new("corner", &[("note.md", "![p](p.png)\n\nwords")]);
    let pixels = image::RgbaImage::from_pixel(300, 200, image::Rgba([9, 9, 9, 255]));
    pixels.save(folder.0.join("p.png")).unwrap();
    let mut w = Window::new();
    w.shell.open(&folder.0.join("note.md")).unwrap();
    w.shell.draw(&mut w.painter);
    let page = w.shell.page();
    let rect = w.shell.editor().picture_rect(0).expect("drawn");
    let (left, top) = (page.x + rect.x, page.y + rect.y);
    assert_eq!(w.shell.mouse_moved(left + 50.0, top + 50.0), Outcome::Done);
    w.shell.draw(&mut w.painter);

    let (x, y) = w.find(Target::Resize).expect("a corner");
    w.shell.mouse_moved(x + 3.0, y + 3.0);
    w.shell.mouse_down(false);
    w.shell.mouse_moved(x - 97.0, y + 3.0);
    w.shell.draw(&mut w.painter);
    w.shell.mouse_up();
    assert_eq!(w.text(), "<img src=\"p.png\" alt=\"p\" width=200>\n\nwords");

    // The source now shows before the picture, which has moved along.
    w.shell.draw(&mut w.painter);
    let rect = w.shell.editor().picture_rect(0).expect("drawn");
    w.shell.mouse_moved(page.x + rect.x + 20.0, page.y + rect.y + 60.0);
    w.click(Target::Wrap(Some(markdown_core::parse::Side::Left)));
    assert_eq!(w.text(), "<img src=\"p.png\" alt=\"p\" width=200 float=left>\n\nwords");
}

mod popups {
    use markdown::shell::{Command, Custom, Shell};
    use markdown::settings::Settings;
    use std::sync::Arc;
    use winit::keyboard::{Key, ModifiersState, NamedKey};

    fn shell(text: &str) -> Shell {
        let mut shell = Shell::new(1.0, Settings::default(), Arc::new(|| {}));
        shell.resize(1100.0, 750.0);
        shell.insert(text);
        shell
    }

    fn typed(shell: &mut Shell, text: &str) {
        for c in text.chars() {
            let key = Key::Character(c.to_string().into());
            shell.key(&key, Some(&c.to_string()), ModifiersState::empty());
        }
        shell.key(&Key::Named(NamedKey::Enter), None, ModifiersState::empty());
    }

    #[test]
    fn custom_values_are_typed_into_a_box() {
        let mut s = shell("word");
        s.run(Command::SelectAll);
        s.run(Command::Custom(Custom::Colour));
        typed(&mut s, "ff8800");
        assert_eq!(s.editor().text(), "<c #ff8800>word</c>");
        s.run(Command::Custom(Custom::Lines));
        // One out of range keeps the box open.
        typed(&mut s, "9");
        assert!(!s.on_page());
        s.key(&Key::Named(NamedKey::Escape), None, ModifiersState::empty());
        assert!(s.on_page());
    }

    #[test]
    fn copying_as_seen_pastes_back_with_its_styling() {
        let mut s = shell("a **b** c");
        s.run(Command::SelectAll);
        let seen = s.copied();
        assert_eq!(seen, "a b c");
        assert_eq!(s.copied_source(), "a **b** c");
        s.paste(&seen);
        assert_eq!(s.editor().text(), "a **b** c");
    }
}

mod comments {
    use markdown::editor::Move;

    use super::*;

    /// A window on `text` with the words at `range` chosen.
    fn chosen(text: &str, range: std::ops::Range<usize>) -> Window {
        let mut w = Window::new();
        w.shell.insert(text);
        w.shell.editor().select(range.start, range.end);
        w
    }

    fn comment(w: &mut Window, words: &str) {
        w.ctrl("m");
        w.type_text(words);
        w.press(NamedKey::Enter);
        w.shell.draw(&mut w.painter);
    }

    #[test]
    fn commenting_marks_the_text_and_keeps_a_thread() {
        let mut w = chosen("one two three", 4..7);
        comment(&mut w, "why two?");
        assert_eq!(w.text(), "one <cm id=1>two</cm> three");
        let thread = &w.shell.tabs[0].comments.threads[0];
        assert_eq!((thread.id, thread.comments[0].text.as_str()), (1, "why two?"));

        w.click(Target::Card(1));
        w.click(Target::CommentField);
        w.type_text("because");
        w.press(NamedKey::Enter);
        assert_eq!(w.shell.tabs[0].comments.threads[0].comments.len(), 2);

        w.click(Target::Resolve(1));
        assert!(w.shell.tabs[0].comments.threads[0].resolved);
    }

    #[test]
    fn giving_up_on_a_comment_changes_nothing() {
        let mut w = chosen("one two", 4..7);
        w.ctrl("m");
        w.type_text("never mind");
        w.press(NamedKey::Escape);
        assert_eq!(w.text(), "one two");
        assert!(w.shell.tabs[0].comments.threads.is_empty());
    }

    #[test]
    fn a_comment_can_span_paragraphs_and_is_deleted_whole() {
        let mut w = chosen("**one** two\n\nthree four", 0..18);
        comment(&mut w, "both");
        assert_eq!(w.text(), "<cm id=1>**one** two</cm>\n\n<cm id=1>three</cm> four");
        w.click(Target::DeleteThread(1));
        assert_eq!(w.text(), "**one** two\n\nthree four");
        assert!(!w.shell.has_comments());
        w.shell.editor().undo();
        assert!(w.shell.has_comments());
    }

    #[test]
    fn code_cannot_be_commented() {
        let mut w = chosen("```\nlet x;\n```", 4..7);
        w.ctrl("m");
        w.type_text("z");
        assert!(!w.text().contains("<cm"));
    }

    #[test]
    fn cut_text_takes_its_comment_and_a_copy_does_not() {
        let mut w = chosen("one two three", 4..7);
        comment(&mut w, "note");
        let all = w.text();
        w.shell.editor().select(4, all.find(" three").unwrap());
        let copied = w.shell.copied();
        assert_eq!(copied, "two");
        let end = w.text().len();
        w.shell.editor().select(end, end);
        w.shell.paste(&copied);
        assert_eq!(w.text().matches("<cm").count(), 1);

        let marked = w.text().find("<cm").unwrap();
        let past = w.text().find("</cm>").unwrap() + "</cm>".len();
        w.shell.editor().select(marked, past);
        let cut = w.shell.copied();
        w.shell.cut();
        assert!(!w.shell.has_comments());
        w.shell.editor().delete(Move::Left);
        w.shell.paste(&cut);
        assert!(w.shell.has_comments(), "{}", w.text());
    }

    #[test]
    fn comments_are_kept_in_a_package_and_left_out_of_markdown() {
        let folder = Folder::new("comments", &[]);
        let mut w = chosen("one two three", 4..7);
        comment(&mut w, "kept");
        let package = folder.0.join("a.mdp");
        w.shell.save(package.clone()).unwrap();
        assert!(!w.shell.tab().is_dirty());

        let mut again = Window::new();
        again.shell.open(&package).unwrap();
        again.shell.draw(&mut again.painter);
        assert_eq!(again.text(), "one <cm id=1>two</cm> three");
        assert_eq!(again.shell.tab().comments.threads[0].comments[0].text, "kept");
        // A reply is unsaved work, though the text has not changed.
        again.click(Target::Card(1));
        again.click(Target::CommentField);
        again.type_text("more");
        again.press(NamedKey::Enter);
        assert!(again.shell.tab().is_dirty());

        let plain = folder.0.join("a.md");
        again.shell.save(plain.clone()).unwrap();
        assert_eq!(std::fs::read_to_string(&plain).unwrap(), "one two three");
    }
}
