//! Formatting commands, checked by the Markdown they write. `|` marks the
//! cursor; a second one marks the other end of a selection. Tables use `¦` for
//! the cursor instead.

use std::sync::Arc;

use markdown::editor::{Editor, Format};
use markdown::images::Images;
use markdown::layout::Engine;
use markdown_core::parse::{RowKind, parse};

fn editor(marked: &str, cursor: char, source: bool) -> Editor {
    editor_with(Engine::new(1.0), marked, cursor, source)
}

fn editor_with(engine: Engine, marked: &str, cursor: char, source: bool) -> Editor {
    let at = marked.find(cursor).expect("a cursor");
    let text = marked.replacen(cursor, "", 1);
    let other = text.find(cursor).unwrap_or(at);
    let text = text.replacen(cursor, "", 1);
    let mut editor = Editor::new(text, engine, Images::new(Arc::new(|| {})));
    editor.resize(900.0, 700.0);
    if source {
        editor.toggle_source();
    }
    editor.select(at, other);
    editor
}

fn marked(editor: &Editor, cursor: char) -> String {
    let selection = editor.selection();
    let mut text = editor.text().to_owned();
    text.insert(selection.end, cursor);
    if !selection.is_empty() {
        text.insert(selection.start, cursor);
    }
    text
}

#[track_caller]
fn check_with(cursor: char, format: Format, before: &str, after: &str) {
    for source in [false, true] {
        let mut e = editor(before, cursor, source);
        let original = e.text().to_owned();
        e.format(format);
        assert_eq!(marked(&e, cursor), after, "source view: {source}");
        if e.text() != original {
            e.undo();
            assert_eq!(e.text(), original, "undoes in one step");
        }
    }
}

#[track_caller]
fn check(format: Format, before: &str, after: &str) {
    check_with('|', format, before, after);
}

/// Both directions.
#[track_caller]
fn toggles(format: Format, off: &str, on: &str) {
    check(format, off, on);
    check(format, on, off);
}

#[test]
fn marks() {
    use Format::*;
    toggles(Bold, "a |word| b", "a **|word|** b");
    toggles(Italic, "**|word|**", "***|word|***");
    toggles(Bold, "*|word|*", "***|word|***");
    toggles(Strike, "|a b|", "~~|a b|~~");
    toggles(Code, "|a|", "`|a|`");
    check(Italic, "_|word|_", "|word|");
    check(Bold, "|**word**|", "|word|");
    check(Bold, "a| word |b", "a| **word** |b");
    check(Code, "|a`b|", "``|a`b|``");
    // The word the cursor is in.
    check(Bold, "some wo|rd here", "some **wo|rd** here");
    check(Bold, "some **wo|rd** here", "some wo|rd here");
    // Switch on, type, switch off.
    check(Bold, "a |", "a **|**");
    check(Bold, "a **|**", "a |");
    check(Bold, "a **b|** c", "a **b**| c");
    check(Bold, "|", "**|**");
}

#[test]
fn marks_on_part_of_marked_text() {
    use Format::*;
    check(Bold, "**one |two| three**", "**one** |two| **three**");
    check(Bold, "**|one| two**", "|one| **two**");
    check(Bold, "**on|e two| three**", "**on**|e two| **three**");
    check(Bold, "a |b **c** d|", "a **|b c d|**");
    check(Bold, "a |b **c| d**", "a **|b c| d**");
    check(Bold, "**a**|b|", "**a|b|**");
    // Another mark is never cut in half.
    check(Bold, "*a |b* c|", "***a |b* c|**");
    check(Bold, "**a *b |c* d| e**", "a *b |c* d| e");
}

#[test]
fn marks_across_blocks() {
    use Format::*;
    toggles(
        Bold,
        "# |One\n\n- two\n- three\n\n> four|",
        "# **|One**\n\n- **two**\n- **three**\n\n> **four|**",
    );
    check(Bold, "|a\n\n```\ncode\n```\n\nb|", "**|a**\n\n```\ncode\n```\n\n**b|**");
    check(Bold, "```\nco|de\n```", "```\nco|de\n```");
    // Off only when all of it is on.
    check(Bold, "|**a**\n\nb|", "|**a**\n\n**b|**");
}

#[test]
fn headings() {
    use Format::Heading;
    toggles(Heading(2), "Ti|tle", "## Ti|tle");
    check(Heading(1), "### Ti|tle ###", "# Ti|tle");
    check(Heading(2), "Title|\n=====\n\ntext", "## Title|\n\ntext");
    check(Heading(0), "Title|\n---\ntext", "Title|\n\ntext");
    check(Heading(0), "# Title|\ntext", "Title|\n\ntext");
    check(Heading(1), "one\ntw|o", "# one tw|o");
    check(Heading(1), "> one\n> tw|o", "> # one tw|o");
    check(Heading(1), "|", "# |");
    check(Heading(3), "- it|em", "- ### it|em");
    check(Heading(2), "|a\n\n# b\n\nc|", "## |a\n\n## b\n\n## c|");
    check(Heading(0), "te|xt", "te|xt");
}

#[test]
fn lists() {
    use Format::*;
    toggles(Bullets, "it|em", "- it|em");
    toggles(Numbers, "> it|em", "> 1. it|em");
    toggles(Tasks, "it|em", "- [ ] it|em");
    check(Bullets, "|", "- |");
    check(Bullets, "|a\n\nb\n\nc|", "- |a\n- b\n- c|");
    check(Bullets, "- |a\n- b|\n\nc", "|a\n\nb|\n\nc");
    check(Bullets, "- a\n- |b\n- c", "- a\n\n|b\n\n- c");
    check(Numbers, "- |a\n- b\n- c|", "1. |a\n2. b\n3. c|");
    check(Tasks, "1. |a\n2. b|", "- [ ] |a\n- [ ] b|");
    check(Bullets, "- [x] |a\n- [ ] b|", "- |a\n- b|");
    check(Numbers, "1. a\n2. b\n\n|c", "1. a\n2. b\n\n3. |c");
    check(Numbers, "1. a\n2. b\n- |c", "1. a\n2. b\n3. |c");
}

#[test]
fn nested_lists_stay_nested() {
    use Format::*;
    check(Numbers, "- |a\n  - b\n\n    more\n- c", "1. |a\n   - b\n\n     more\n- c");
    check(Bullets, "1. |a\n   - b\n2. c", "- |a\n  - b\n2. c");
    check(Numbers, "- |a\n  - b\n  - c\n- d|", "1. |a\n   1. b\n   2. c\n2. d|");
    check(Bullets, "- |a\n  - b\n- c", "|a\n\n- b\n- c");
    check(Numbers, "> - |a\n>   - b", "> 1. |a\n>    - b");
}

#[test]
fn quotes() {
    use Format::Quote;
    toggles(Quote, "te|xt", "> te|xt");
    toggles(Quote, "|a\nb\n\n- c|", "> |a\n> b\n>\n> - c|");
    check(Quote, "|", "> |");
    check(Quote, "> > te|xt", "> te|xt");
    check(Quote, "> # a|\n> b", "# a|\n\n> b");
}

#[test]
fn code_blocks() {
    use Format::CodeBlock;
    toggles(CodeBlock, "a\n\nco|de\n\nb", "a\n\n```\nco|de\n```\n\nb");
    toggles(CodeBlock, "|", "```\n|\n```");
    check(CodeBlock, "|- a\n- b|", "```\n|- a\n- b|\n```");
    check(CodeBlock, "- co|de", "- ```\n  co|de\n  ```");
    check(CodeBlock, "> co|de", "> ```\n> co|de\n> ```");
    check(CodeBlock, "> ```\n> co|de\n> ```", "> co|de");
    check(CodeBlock, "|a ``` b|", "````\n|a ``` b|\n````");
}

#[test]
fn links() {
    use Format::Link;
    check(Link, "a |word| b", "a [word](|) b");
    check(Link, "a wo|rd b", "a [word](|) b");
    check(Link, "a |", "a [|]()");
    check(Link, "|https://example.com|", "[|](https://example.com)");
    check(Link, "a [wo|rd](there) b", "a [word](|there|) b");
}

#[test]
fn dividers() {
    use Format::Divider;
    check(Divider, "te|xt", "text\n\n---\n\n|");
    check(Divider, "te|xt\n\nmore", "text\n\n---\n\n|more");
    check(Divider, "|", "***\n\n|");
}

#[test]
fn tables() {
    let table = |marked: &str, format, after: &str| check_with('¦', format, marked, after);
    let blank = "| ¦ |  |  |\n| --- | --- | --- |\n|  |  |  |\n|  |  |  |\n\n";
    table("¦", Format::Table, blank);
    table("a¦\n\nb", Format::Table, &format!("a\n\n{}\n\nb", blank.trim_end()));
    table("| a¦ | b |\n|---|---|\n| c | d |", Format::Row, "| a | b |\n|---|---|\n| ¦ |  |\n| c | d |");
    table("> | a | b |\n> |---|---|\n> | c | d¦ |", Format::Row, "> | a | b |\n> |---|---|\n> | c | d |\n> | ¦ |  |");
    table("| a¦ | b |\n|---|---|\n| c \\| | d |", Format::Column, "| a | ¦ | b |\n|---| --- |---|\n| c \\| |  | d |");
    table("| a | b¦ |\n|---|---|\n| c |", Format::Column, "| a | b | ¦ |\n|---|---| --- |\n| c ||  |");
    table("a | b\n--|--\nc | d¦", Format::Column, "a | b|  |\n--|--| --- |\nc | d| ¦ |");
    table("te¦xt", Format::Row, "te¦xt");
}

/// Typing into a new table and tabbing through it, which adds rows.
#[test]
fn filling_in_a_table() {
    let mut e = editor("|", '|', false);
    e.format(Format::Table);
    for i in 0..12 {
        e.insert(&i.to_string());
        e.tab(false);
    }
    let rows = parse(e.text());
    let RowKind::Table { align } = &rows[0].kind else { panic!("{}", e.text()) };
    assert_eq!(align.len(), 3);
    let cells: Vec<&str> = rows[0].content.iter().map(|c| &e.text()[c.range.clone()]).collect();
    let expected: Vec<String> = (0..12).map(|i| i.to_string()).collect();
    assert_eq!(cells[..12], expected);
    assert_eq!(cells.len(), 15, "Tab in the last cell added a row");
}

/// Whatever is selected, formatting must not lose or invent words.
#[test]
fn words_survive_every_command() {
    use Format::*;
    let formats = [
        Bold, Italic, Strike, Code, Heading(0), Heading(1), Heading(3), Bullets, Numbers, Tasks,
        Quote, CodeBlock, Divider, Link, Table, Row, Column,
    ];
    let bits = [
        "alpha", "beta", " ", "**", "*", "~~", "`", "\n", "\n\n", "\n\n", "- ", "1. ", "> ", "# ",
        "  ", "- [ ] ", "```\n", "\n| a | b |\n|---|---|\n| c | d |\n", "[x](y)", "é", "---\n",
    ];
    let words = |text: &str| -> String { text.chars().filter(|c| c.is_alphabetic()).collect() };
    let mut seed = 5u64;
    let mut random = |n: usize| {
        seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        (seed >> 33) as usize % n
    };
    let fonts = Engine::new(1.0);
    for _ in 0..1_500 {
        let text: String = (0..14).map(|_| bits[random(bits.len())]).collect();
        let ends: Vec<usize> = text.char_indices().map(|(i, _)| i).chain([text.len()]).collect();
        let (a, b) = (ends[random(ends.len())], ends[random(ends.len())]);
        let marked_text = format!("¦{text}");
        let mut e = editor_with(fonts.another(), &marked_text, '¦', random(4) == 0);
        e.select(a, b);
        for _ in 0..3 {
            let format = formats[random(formats.len())];
            let before = marked(&e, '¦');
            let act = std::panic::AssertUnwindSafe(|| e.format(format));
            assert!(std::panic::catch_unwind(act).is_ok(), "{format:?} on {before:?}");
            let ends = e.selection();
            assert!(e.text().get(ends.clone()).is_some(), "{format:?} on {before:?} to {ends:?}");
            if format == CodeBlock && e.text().len() < before.len() {
                break; // The language goes with the fence.
            }
            assert_eq!(words(e.text()), words(&before), "{format:?} on {before:?}");
            e.formats();
        }
    }
}

#[test]
fn tags() {
    use Format::*;
    toggles(Underline, "a |word| b", "a <u>|word|</u> b");
    toggles(Superscript, "x|2|", "x<sup>|2|</sup>");
    toggles(Highlight(Some("")), "|a b|", "<mark>|a b|</mark>");
    toggles(Highlight(Some("green")), "|a b|", "<mark green>|a b|</mark>");
    toggles(Colour(Some("red")), "some |word|", "some <c red>|word|</c>");
    toggles(LetterSpacing(Some("2")), "|wide|", "<ls v=2>|wide|</ls>");
    // The word the cursor is in.
    check(Underline, "some wo|rd here", "some <u>wo|rd</u> here");
    check(Underline, "some <u>wo|rd</u> here", "some wo|rd here");
    // Nothing to put it on yet.
    toggles(Underline, "a |", "a <u>|</u>");
    // Another value replaces the first; none takes it off.
    check(Colour(Some("blue")), "<c red>|word|</c>", "<c blue>|word|</c>");
    check(Colour(None), "<c red>|word|</c>", "|word|");
    check(Colour(None), "a |b| c", "a |b| c");
    check(Subscript, "x<sup>|2|</sup>", "x<sub>|2|</sub>");
    // Part of a styled stretch.
    check(Colour(None), "<c red>one |two| three</c>", "<c red>one</c> |two| <c red>three</c>");
    check(Colour(Some("blue")), "<c red>one |two|</c>", "<c red>one <c blue>|two|</c></c>");
    // Tags go around marks and code, not into them.
    check(Underline, "**|word|**", "<u>**|word|**</u>");
    check(Underline, "a `co|de|` b", "a <u>`co|de|`</u> b");
    check(Underline, "**bo|ld** x|", "<u>**bo|ld** x|</u>");
    // Each paragraph on its own.
    check(Colour(Some("red")), "|one\n\ntwo|", "<c red>|one</c>\n\n<c red>two|</c>");
    // Spacing of lines belongs to the whole paragraph.
    toggles(LineSpacing(Some("2")), "one |two| three", "<lh v=2>one |two| three</lh>");
    check(LineSpacing(None), "<lh v=2>one |two</lh>", "one |two");
}

#[test]
fn dropdown_blocks_and_breaks() {
    use Format::*;
    check(Dropdown, "|", "<details>\n<summary>|Title|</summary>\n\n\n\n</details>\n\n");
    check(
        Dropdown,
        "a\n\n|b\n\nc|\n\nd",
        "a\n\n<details>\n<summary>|Title|</summary>\n\nb\n\nc\n\n</details>\n\nd",
    );
    // In the source view it is simply a new line.
    let mut e = editor("a|b", '|', false);
    e.format(LineBreak);
    assert_eq!(marked(&e, '|'), "a<br>|b");
}

#[test]
fn styles_are_reported() {
    use Format::*;
    let e = editor("<c red><u>a <lh v=2>b|c</lh></u></c>", '|', false);
    let on = e.formats();
    for format in [Colour(Some("red")), Underline, LineSpacing(Some("2"))] {
        assert!(on.contains(&format), "{format:?} in {on:?}");
    }
}
