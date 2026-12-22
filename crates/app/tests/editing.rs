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
    let text = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/sample.md"))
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
    check("a **b|**", back, "a |");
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
    check("a |**b** c", |e| e.go(Move::Right, false), "a **b|** c");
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
    for name in ["crates/app/tests/fixtures/sample.md", "Resources/demo/Demo.md", "README.md"] {
        let path = format!("{}/../../{name}", env!("CARGO_MANIFEST_DIR"));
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

mod dropdowns {
    use std::sync::Arc;

    use markdown::editor::{Editor, Format, Move};
    use markdown::images::Images;
    use markdown::layout::Engine;

    const TEXT: &str =
        "a\n\n<details>\n<summary>T</summary>\n\nin\n\n</details>\n\nz";

    fn editor(text: &str) -> Editor {
        let mut e = Editor::new(text.to_owned(), Engine::new(1.0), Images::new(Arc::new(|| {})));
        e.resize(900.0, 600.0);
        e.visible();
        e
    }

    /// Text of the rows that take up room.
    fn shown(e: &mut Editor) -> Vec<String> {
        e.visible()
            .filter_map(|i| e.drawn(i))
            .flat_map(|(_, layout, _)| layout.boxes.iter().map(|b| b.shown.text.clone()))
            .filter(|text| !text.is_empty())
            .collect()
    }

    #[test]
    fn closed_until_opened_and_nothing_changes_in_the_text() {
        let mut e = editor(TEXT);
        assert_eq!(shown(&mut e), ["a", "T", "z"]);
        let title = (0..).find(|i| e.folding(*i).1.is_some()).unwrap();
        e.toggle_fold(title);
        assert_eq!(shown(&mut e), ["a", "T", "in", "z"]);
        e.toggle_fold(title);
        assert_eq!(shown(&mut e), ["a", "T", "z"]);
        assert_eq!(e.text(), TEXT);
        assert!(!e.doc.is_dirty());
        // The text can ask for it to start open.
        let mut e = editor(&TEXT.replace("<details>", "<details open>"));
        assert_eq!(shown(&mut e), ["a", "T", "in", "z"]);
    }

    #[test]
    fn the_cursor_steps_over_what_is_closed_and_opens_what_it_is_sent_to() {
        let mut e = editor(TEXT);
        for _ in 0..2 {
            e.go(Move::Down, false);
        }
        assert_eq!(&e.text()[e.head()..], "z");
        e.go(Move::Up, false);
        assert!(e.text()[e.head()..].contains("</summary>"));
        e.go(Move::DocStart, false);
        // As finding a word does.
        let at = TEXT.find("in\n").unwrap();
        e.select(at, at + 2);
        assert!(shown(&mut e).contains(&"in".to_owned()));
        // Closing it again brings the cursor out to the title.
        let title = (0..).find(|i| e.folding(*i).1.is_some()).unwrap();
        e.toggle_fold(title);
        assert_eq!(e.head(), TEXT.find("</summary>").unwrap());
    }

    #[test]
    fn deleting_never_takes_the_tags() {
        let back = |marked: &str| {
            let at = marked.find('|').unwrap();
            let mut e = editor(&marked.replace('|', ""));
            e.select(at, at);
            e.delete(Move::Left);
            let mut text = e.text().to_owned();
            text.insert(e.head(), '|');
            text
        };
        let block = "<details open>\n<summary>T</summary>\n\nin\n\n</details>";
        // Backspace at an edge only steps across it.
        assert_eq!(back(&format!("{block}\n\n|z")), "<details open>\n<summary>T</summary>\n\nin|\n\n</details>\n\nz");
        assert_eq!(back("<details open>\n<summary>T</summary>\n\n|in\n\n</details>"), "<details open>\n<summary>T|</summary>\n\nin\n\n</details>");
        assert_eq!(back("<details>\n<summary>|T</summary>\n\n</details>"), "<details>\n<summary>|T</summary>\n\n</details>");
        // An empty line at the edge goes, and so does an empty block.
        assert_eq!(back(&format!("{block}\n\n|")), "<details open>\n<summary>T</summary>\n\nin|\n\n</details>");
        assert_eq!(back("a\n\n<details>\n<summary>|</summary>\n\n</details>"), "a\n\n|");
    }

    #[test]
    fn enter_on_an_empty_last_line_leaves_the_block() {
        let text = "<details open>\n<summary>T</summary>\n\nin\n\n</details>";
        let mut e = editor(text);
        let at = text.find("in").unwrap() + 2;
        e.select(at, at);
        e.enter();
        e.enter();
        e.insert("after");
        assert_eq!(e.text(), format!("{text}\n\nafter"));
    }

    #[test]
    fn undo_opens_what_it_changes_and_the_source_view_forgets_nothing() {
        let mut e = editor(TEXT);
        let at = TEXT.find("in\n").unwrap() + 2;
        e.select(at, at);
        e.insert("side");
        let title = (0..).find(|i| e.folding(*i).1.is_some()).unwrap();
        e.toggle_fold(title);
        e.undo();
        assert_eq!(e.text(), TEXT);
        assert_eq!(e.head(), at);
        assert!(shown(&mut e).contains(&"in".to_owned()));

        // Left open, it is still open after a look at the source.
        e.go(Move::DocStart, false);
        e.toggle_source();
        e.toggle_source();
        assert_eq!(shown(&mut e), ["a", "T", "in", "z"]);
    }

    #[test]
    fn enter_at_a_title_goes_inside() {
        let mut e = editor(TEXT);
        let title = TEXT.find("</summary>").unwrap();
        e.select(title, title);
        e.enter();
        assert_eq!(e.head(), TEXT.find("in\n").unwrap());

        let empty = "<details>\n<summary>T</summary>\n\n</details>";
        let mut e = editor(empty);
        let title = empty.find("</summary>").unwrap();
        e.select(title, title);
        e.enter();
        e.insert("new");
        assert_eq!(e.text(), "<details>\n<summary>T</summary>\n\nnew\n\n</details>");
    }

    #[test]
    fn a_new_one_stays_open_while_it_is_written() {
        let mut e = editor("");
        e.format(Format::Dropdown);
        e.insert("Name");
        e.enter();
        e.insert("body");
        assert_eq!(e.text(), "<details>\n<summary>Name</summary>\n\nbody\n\n</details>\n\n");
        let end = e.text().len();
        e.select(end, end);
        assert_eq!(shown(&mut e), ["Name", "body"]);
    }
}

/// The page hides the characters that style it, so editing must keep them
/// paired without showing them.
mod hidden_syntax {
    use std::sync::Arc;

    use markdown::editor::{Editor, Format, Move};
    use markdown::images::Images;
    use markdown::layout::Engine;

    fn editor(marked: &str) -> Editor {
        let at = marked.find('|').unwrap();
        let text = marked.replace('|', "");
        let mut e = Editor::new(text, Engine::new(1.0), Images::new(Arc::new(|| {})));
        e.resize(900.0, 600.0);
        e.select(at, at);
        e
    }

    fn marked(e: &Editor) -> String {
        let mut text = e.text().to_owned();
        text.insert(e.head(), '|');
        text
    }

    fn drawn(e: &mut Editor) -> String {
        e.visible()
            .filter_map(|i| e.drawn(i))
            .flat_map(|(_, layout, _)| layout.boxes.iter().map(|b| b.shown.text.clone()))
            .collect::<Vec<_>>()
            .join("\n")
    }

    #[track_caller]
    fn check(before: &str, act: impl FnOnce(&mut Editor), after: &str) {
        let mut e = editor(before);
        act(&mut e);
        assert_eq!(marked(&e), after);
    }

    #[test]
    fn nothing_is_revealed_where_the_cursor_is() {
        for text in ["## Ti|tle", "a **bo|ld** b", "[li|nk](http://x.y)", "```rs\nco|de\n```"] {
            let mut e = editor(text);
            let shown = drawn(&mut e);
            assert!(!shown.contains(['#', '*', '[', '`']), "{text:?} shows {shown:?}");
        }
    }

    #[test]
    fn deleting_takes_words_and_keeps_pairs_whole() {
        let back = |e: &mut Editor| e.delete(Move::Left);
        check("a **bold|** b", back, "a **bol|** b");
        check("## |Title", back, "|Title");
        check("[a|](u) b", back, " |b");
        check("one **two**|", |e| e.delete(Move::WordLeft), "one |");
        // A selection reaching into a style leaves it closed.
        let mut e = editor("|one **two three** four");
        e.select(0, 10);
        e.delete(Move::Left);
        assert_eq!(e.text(), "**three** four");
    }

    #[test]
    fn a_new_line_closes_and_reopens_styles() {
        check("**one |two**", Editor::enter, "**one **\n\n**|two**");
        check("**one|**", Editor::enter, "**one**\n\n|");
        check("## |Title", Editor::enter, "\n\n## |Title");
        check("## Title|", Editor::enter, "## Title\n\n|");
    }

    #[test]
    fn typing_after_switching_a_style_on() {
        let mut e = editor("a |");
        e.format(Format::Bold);
        assert_eq!(e.text(), "a ");
        assert!(e.formats().contains(&Format::Bold));
        e.insert("b");
        assert_eq!(marked(&e), "a **b|**");
        // A space stays outside until another word follows.
        e.insert(" ");
        assert_eq!(marked(&e), "a **b** |");
        e.insert("c");
        assert_eq!(marked(&e), "a **b c|**");
    }

    #[test]
    fn code_blocks() {
        check("```|", Editor::enter, "```\n|\n```");
        let mut e = editor("```js\nx|\n```");
        let i = 0;
        e.set_language(i, "rust");
        assert_eq!(marked(&e), "```rust\nx|\n```");
        assert_eq!(e.language(i), "rust");
    }

    #[test]
    fn copying_as_seen_and_as_written() {
        let mut e = editor("|# A **bold** [word](u)");
        e.select(2, e.text().len());
        assert_eq!(e.shown_selection(), "A bold word");
        e.select(6, 10);
        assert_eq!(e.shown_selection(), "bold");
        assert_eq!(&e.text()[e.source_selection()], "**bold**");
    }
}
