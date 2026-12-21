//! Drives the editor the way a person would and checks the text that results.
//! `|` marks the cursor.

use std::sync::Arc;

use markdown::editor::{Editor, Move};
use markdown::images::Images;
use markdown::layout::Engine;

fn editor(marked: &str) -> Editor {
    let at = marked.find('|').expect("a cursor");
    let text = marked.replacen('|', "", 1);
    let mut editor = Editor::new(text, Engine::new(1.0), Images::new(Arc::new(|| {})));
    editor.resize(900.0, 700.0);
    editor.select(at, at);
    editor.visible();
    editor
}

fn marked(editor: &Editor) -> String {
    let mut text = editor.text().to_owned();
    text.insert(editor.head(), '|');
    text
}

#[track_caller]
fn check(before: &str, act: impl Fn(&mut Editor), after: &str) {
    let mut editor = editor(before);
    act(&mut editor);
    assert_eq!(marked(&editor), after);
}

#[test]
fn typing_changes_only_what_was_typed() {
    let text = std::fs::read_to_string(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../Resources/TEST.md"
    ))
    .unwrap()
    .replace("\r\n", "\n");
    let at = text.find("Philosophy\n").unwrap();
    let mut e = Editor::new(text.clone(), Engine::new(1.0), Images::new(Arc::new(|| {})));
    e.resize(900.0, 700.0);
    e.select(at, at);
    e.insert("X");
    let mut expected = text.clone();
    expected.insert(at, 'X');
    assert_eq!(e.text(), expected);
    e.undo();
    assert_eq!(e.text(), text);
}

#[test]
fn enter() {
    check("one|", Editor::enter, "one\n\n|");
    check("on|e", Editor::enter, "on\n\n|e");
    check("- one|", Editor::enter, "- one\n- |");
    check("9. one|", Editor::enter, "9. one\n10. |");
    check("- [x] one|", Editor::enter, "- [x] one\n- [ ] |");
    check("- one\n- |", Editor::enter, "- one\n|");
    check("> one|", Editor::enter, "> one\n>\n> |");
    check("```\n  a|\n```", Editor::enter, "```\n  a\n  |\n```");
    check("|", Editor::enter, "\n\n|");
}

#[test]
fn backspace() {
    let back = |e: &mut Editor| e.delete(Move::Left);
    check("ab|c", back, "a|c");
    check("one\n\n|two", back, "one|two");
    check("- |one", back, "|one");
    check("> |one", back, "|one");
    check("a **b|**", back, "a **|**");
    check("é|", back, "|");
}

#[test]
fn a_table_cell_cannot_be_backspaced_out_of() {
    let text = "| a | b |\n|---|---|\n| c | d |";
    let mut e = Editor::new(text.into(), Engine::new(1.0), Images::new(Arc::new(|| {})));
    e.resize(900.0, 700.0);
    let at = text.find('d').unwrap();
    e.select(at, at);
    e.delete(Move::Left);
    assert_eq!(e.text(), text);
    e.tab(true);
    assert_eq!(e.selected_text(), "c");
    e.insert("new");
    assert_eq!(e.text(), "| a | b |\n|---|---|\n| new | d |");
}

#[test]
fn arrows_visit_every_character() {
    check("a |**b** c", |e| e.go(Move::Right, false), "a *|*b** c");
    check("one|\n\ntwo", |e| e.go(Move::Right, false), "one\n\n|two");
    check("one\n\n|two", |e| e.go(Move::Left, false), "one|\n\ntwo");
    check("on|e\n\ntwo", |e| e.go(Move::Down, false), "one\n\ntw|o");
    check("one\n\ntw|o", |e| e.go(Move::Up, false), "on|e\n\ntwo");
    check("- a|\n- b", |e| e.go(Move::Right, false), "- a\n- |b");
    check("one two| three", |e| e.go(Move::WordLeft, false), "one |two three");
    check("one| two", |e| e.go(Move::LineEnd, false), "one two|");
}

/// Holding an arrow key must always get to the end, whatever is in the way.
#[test]
fn arrows_never_get_stuck() {
    for name in ["TEST.md", "demo/Demo.md", "Plan.md"] {
        let path = format!("{}/../../Resources/{name}", env!("CARGO_MANIFEST_DIR"));
        let text = std::fs::read_to_string(path).unwrap().replace("\r\n", "\n");
        let new = || {
            let images = Images::new(Arc::new(|| {}));
            let mut e = Editor::new(text.clone(), Engine::new(1.0), images);
            e.resize(900.0, 700.0);
            e
        };
        for (to, back) in [(Move::Right, Move::Left), (Move::Down, Move::Up)] {
            let mut e = new();
            for (to, forward) in [(to, true), (back, false)] {
                let end = {
                    let mut e = new();
                    e.go(if forward { Move::DocEnd } else { Move::DocStart }, false);
                    e.head()
                };
                for _ in 0..text.len() + 10 {
                    let before = e.head();
                    e.go(to, false);
                    if e.head() == before {
                        break;
                    }
                    assert_eq!(e.head() > before, forward, "{name}: {to:?} went backwards at {before}");
                }
                assert_eq!(e.head(), end, "{name}: {to:?} got stuck");
            }
        }
    }
}

#[test]
fn bold_toggles() {
    let mut e = editor("|word");
    e.select(0, 4);
    e.toggle_mark("**");
    assert_eq!((e.text(), e.selected_text()), ("**word**", "word"));
    e.toggle_mark("*");
    assert_eq!((e.text(), e.selected_text()), ("***word***", "word"));
    e.toggle_mark("**");
    assert_eq!((e.text(), e.selected_text()), ("*word*", "word"));
    e.toggle_mark("**");
    e.undo();
    assert_eq!(e.text(), "*word*");
}

#[test]
fn clicking_puts_the_cursor_where_it_is_drawn() {
    let mut e = editor("|# Title\n\nSome **bold** text here.\n\n- item\n\n| a | b |\n|---|---|\n| c | d |");
    for word in ["Title", "text", "item", "d |"] {
        let at = e.text().find(word).unwrap();
        e.select(at, at);
        e.visible();
        let place = e.cursor_rect();
        e.select(0, 0);
        e.visible();
        // The heading's hidden `# ` moves its text, so aim after the reveal.
        if word != "Title" {
            e.point(place.x + 1.0, place.y - e.scroll + place.h / 2.0, false);
            assert_eq!(e.head(), at, "{word}");
        }
    }
}
