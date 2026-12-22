//! Turns a row's content into the text actually shown, and maps positions
//! between that text and the source.

use std::ops::Range;

use crate::parse::{Content, Image, PieceKind, Style};

#[derive(Clone, Debug)]
struct Segment {
    source: Range<usize>,
    shown: Range<usize>,
    /// Shown text equals source text, so positions inside map one to one.
    exact: bool,
    prefix: bool,
}

#[derive(Clone, Debug, Default)]
pub struct Shown {
    pub text: String,
    pub styles: Vec<(Range<usize>, Style)>,
    /// Images with their position in `text`. Inline ones occupy the
    /// object-replacement character there; floating ones occupy nothing.
    pub images: Vec<(usize, Image)>,
    segments: Vec<Segment>,
    start: usize,
}

/// `cursor` is the selection, if it touches this row. Syntax it touches is
/// revealed.
pub fn show(text: &str, content: &Content, cursor: Option<Range<usize>>) -> Shown {
    let touches =
        |r: &Range<usize>| cursor.as_ref().is_some_and(|c| c.start <= r.end && c.end >= r.start);
    let mut out = Shown { start: content.range.start, ..Shown::default() };
    for piece in &content.pieces {
        let source = piece.range.clone();
        let written = &text[source.clone()];
        match &piece.kind {
            PieceKind::Text(style) => out.push(source, written, *style, true),
            PieceKind::Replaced(shown, style) => out.push(source, shown, *style, false),
            PieceKind::Prefix => {
                out.push(source, "", Style::default(), false);
                out.segments.last_mut().unwrap().prefix = true;
            }
            PieceKind::Syntax(owner) => {
                if touches(owner.map_or(&content.range, |i| &content.elements[i])) {
                    out.push(source, written, Style::syntax(), true);
                } else if owner.is_none()
                    && !out.text.is_empty()
                    && written.chars().all(|c| c == ' ' || c == '\t')
                {
                    // Spaces style nothing, and typing one must move the cursor.
                    out.push(source, written, Style::default(), true);
                } else {
                    // The block's own syntax at the start is stepped over like
                    // a prefix: typing goes after it.
                    let leading = owner.is_none() && out.text.is_empty();
                    out.push(source, "", Style::default(), false);
                    out.segments.last_mut().unwrap().prefix = leading;
                }
            }
            PieceKind::Image(element, image) => {
                let end = source.end;
                let revealed = touches(&content.elements[*element]);
                if revealed {
                    out.push(source.clone(), written, Style::syntax(), true);
                }
                out.images.push((out.text.len(), image.clone()));
                let rest = if revealed { end..end } else { source };
                let shown = if image.float.is_some() { "" } else { "\u{FFFC}" };
                out.push(rest, shown, Style::default(), false);
            }
        }
    }
    out
}

impl Shown {
    fn push(&mut self, source: Range<usize>, shown: &str, style: Style, exact: bool) {
        let start = self.text.len();
        self.text.push_str(shown);
        let range = start..self.text.len();
        if !range.is_empty() {
            match self.styles.last_mut() {
                Some((last, s)) if *s == style => last.end = range.end,
                _ => self.styles.push((range.clone(), style)),
            }
        }
        self.segments.push(Segment { source, shown: range, exact, prefix: false });
    }

    /// Source position to position in the shown text.
    pub fn to_shown(&self, source: usize) -> usize {
        for s in &self.segments {
            if source <= s.source.end {
                return if s.exact {
                    s.shown.start + source.saturating_sub(s.source.start)
                } else if source == s.source.end && !s.source.is_empty() {
                    s.shown.end
                } else {
                    s.shown.start
                };
            }
        }
        self.text.len()
    }

    /// Position in the shown text to source position. Beside hidden syntax this
    /// stays with the character on the left, so typing at the end of a bold
    /// word stays bold.
    pub fn to_source(&self, shown: usize) -> usize {
        let hit = self.segments.iter().position(|s| s.shown.start < shown && shown <= s.shown.end);
        let (mut at, next) = match hit {
            Some(i) => {
                let s = &self.segments[i];
                let inside = s.exact.then(|| s.source.start + shown - s.shown.start);
                (inside.unwrap_or(s.source.end), i + 1)
            }
            None => (self.start, 0),
        };
        // Quote and list prefixes are not places to type.
        for s in &self.segments[next..] {
            if !s.prefix || s.source.start != at {
                break;
            }
            at = s.source.end;
        }
        at
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::parse::{Marker, Row, RowKind, Side, parse};

    /// Everything the parser must guarantee, whatever it is given.
    fn check_tiling(text: &str) -> Vec<Row> {
        let rows = parse(text);
        let mut at = 0;
        for row in &rows {
            assert_eq!(row.range.start, at, "rows must tile {text:?}: {rows:#?}");
            at = row.range.end + 1;
            if matches!(row.kind, RowKind::Table { .. }) {
                continue;
            }
            let mut inner = row.range.start;
            for piece in &row.content[0].pieces {
                assert_eq!(piece.range.start, inner, "pieces must tile {text:?}: {row:#?}");
                inner = piece.range.end;
            }
            assert_eq!(inner, row.range.end, "pieces must reach the end of {text:?}: {row:#?}");
        }
        assert_eq!(at, text.len() + 1, "rows must cover {text:?}: {rows:#?}");
        rows
    }

    fn shown(text: &str, cursor: Option<usize>) -> Vec<String> {
        let mut out = vec![];
        for row in check_tiling(text) {
            if matches!(row.kind, RowKind::Blank { .. }) {
                continue;
            }
            let cursor = cursor.filter(|c| row.range.start <= *c && *c <= row.range.end);
            for content in &row.content {
                out.push(show(text, content, cursor.map(|c| c..c)).text);
            }
        }
        out
    }

    #[test]
    fn dropdown_rows() {
        let text = "<details open>\n<summary>More *here*</summary>\n\nIn\n\n</details>\n\n> <details><summary>q</summary>\n\n> </details>";
        let rows = check_tiling(text);
        let kinds: Vec<&RowKind> =
            rows.iter().map(|r| &r.kind).filter(|k| !matches!(k, RowKind::Blank { .. })).collect();
        assert_eq!(
            kinds,
            [
                &RowKind::Summary { open: true },
                &RowKind::Paragraph,
                &RowKind::DetailsEnd,
                &RowKind::Summary { open: false },
                &RowKind::DetailsEnd,
            ]
        );
        assert_eq!(show(text, &rows[0].content[0], None).text, "More *here*");
        // Anything else stays as written.
        for text in ["<details>\n<summary>a</summary>\nbody\n</details>", "<details>\n\nx"] {
            assert_eq!(check_tiling(text)[0].kind, RowKind::Raw);
        }
    }

    #[test]
    fn syntax_hides_until_the_cursor_touches_it() {
        let text = "a **bold** and *it*";
        assert_eq!(shown(text, None), ["a bold and it"]);
        assert_eq!(shown(text, Some(0)), ["a bold and it"]);
        assert_eq!(shown(text, Some(5)), ["a **bold** and it"]);
        assert_eq!(shown(text, Some(10)), ["a **bold** and it"]);
    }

    #[test]
    fn headings_reveal_as_a_row() {
        assert_eq!(shown("## Title\n\ntext", None), ["Title", "text"]);
        assert_eq!(shown("## Title\n\ntext", Some(5)), ["## Title", "text"]);
        assert_eq!(shown("Title\n=====", None), ["Title"]);
    }

    #[test]
    fn our_tags_style_and_hide() {
        let text = "x <c red>red</c> <ls v=2>wide</ls> <mark>hi</mark>";
        assert_eq!(shown(text, None), ["x red wide hi"]);
        assert_eq!(shown(text, Some(10)), ["x <c red>red</c> wide hi"]);
        let rows = parse(text);
        let s = show(text, &rows[0].content[0], None);
        assert!(s.styles.iter().any(|(r, st)| &s.text[r.clone()] == "red" && st.color.is_some()));
        assert!(s.styles.iter().any(|(r, st)| &s.text[r.clone()] == "wide" && st.spacing == 2.0));
    }

    #[test]
    fn unknown_or_unclosed_tags_stay_visible() {
        assert_eq!(shown("a <c red>b", None), ["a <c red>b"]);
        assert_eq!(shown("a <blink>b</blink>", None), ["a <blink>b</blink>"]);
        assert_eq!(shown("a <c nonsense>b</c>", None), ["a <c nonsense>b</c>"]);
        assert_eq!(shown("`<c red>b</c>`", None), ["<c red>b</c>"]);
    }

    #[test]
    fn lists_quotes_and_tasks_hide_their_prefixes() {
        assert_eq!(shown("- one\n- two\n  more", None), ["one", "two more"]);
        assert_eq!(shown("> quoted\n> text", None), ["quoted text"]);
        assert_eq!(shown("- [x] done\n- [ ] todo", None), ["done", "todo"]);
        assert_eq!(parse("3. a\n4. b")[1].marker, Some(Marker::Number(4)));
        assert_eq!(shown("- ", None), [""]);
        assert_eq!(shown("- a\n-\n- c", None), ["a", "", "c"]);
    }

    #[test]
    fn code_blocks_show_only_code() {
        assert_eq!(shown("```rust\nlet a;\n\nlet b;\n```", None), ["let a;\n\nlet b;"]);
        assert_eq!(shown("```rust\nlet a;\n```", Some(9)), ["```rust\nlet a;\n```"]);
        assert_eq!(shown("    indented\n    code", None), ["indented\ncode"]);
        assert_eq!(shown("```\nopen\n", None), ["open\n"]);
        assert_eq!(shown("> ```\n> a\n> b\n> ```", None), ["a\nb"]);
    }

    #[test]
    fn tables_have_a_content_per_cell() {
        assert_eq!(shown("| a | **b** |\n|---|---|\n| | d |", None), ["a", "b", "", "d"]);
    }

    #[test]
    fn images_carry_size_and_side() {
        for text in [
            "<img src=\"a b.png\" width=200 float=right>",
            "x <img src='a b.png' width=200 float=right> y",
        ] {
            let rows = check_tiling(text);
            let s = show(text, &rows[0].content[0], None);
            let image = &s.images[0].1;
            assert_eq!((image.src.as_str(), image.width), ("a b.png", Some(200.0)));
            assert_eq!(image.float, Some(Side::Right));
        }
        assert_eq!(shown("![alt](p.png)", None), ["\u{FFFC}"]);
    }

    #[test]
    fn positions_survive_the_round_trip() {
        let text = "> a **bold** &amp; `code`\n> next\n\n- item *x*";
        for row in parse(text) {
            for content in &row.content {
                for cursor in [None, Some(row.range.clone())] {
                    let s = show(text, content, cursor);
                    for (i, _) in s.text.char_indices().chain([(s.text.len(), ' ')]) {
                        let source = s.to_source(i);
                        assert_eq!(s.to_shown(source), i, "{:?} at {i} via {source}", s.text);
                    }
                }
            }
        }
    }

    #[test]
    fn typing_at_the_end_of_bold_stays_bold() {
        let text = "a **bold** b";
        let s = show(text, &parse(text)[0].content[0], None);
        assert_eq!(s.to_source(6), 8);
        assert_eq!(s.to_source(2), 2);
    }

    #[test]
    fn blank_lines_alternate_between_gap_and_line() {
        let rows = parse("a\n\n\n\nb");
        let gaps: Vec<_> = rows
            .iter()
            .filter_map(|r| if let RowKind::Blank { gap } = r.kind { Some(gap) } else { None })
            .collect();
        assert_eq!(gaps, [true, false, true]);
        assert_eq!(parse("")[0].kind, RowKind::Blank { gap: false });
    }

    #[test]
    fn real_documents_tile() {
        let root = concat!(env!("CARGO_MANIFEST_DIR"), "/../../");
        let names = [
            "crates/app/tests/fixtures/sample.md",
            "Resources/demo/Demo.md",
            "README.md",
            "skills/markdown-editor/SKILL.md",
        ];
        for name in names {
            let text = std::fs::read_to_string(format!("{root}{name}")).unwrap();
            let unix = text.replace("\r\n", "\n");
            check_tiling(&unix);
            check_tiling(&unix.replace('\n', "\r\n"));
        }
    }

    /// Random soup of the characters Markdown cares about.
    #[test]
    fn hostile_input_tiles_and_maps() {
        let bits = [
            "*", "**", "_", "`", "```", "\n", "\n\n", "> ", "- ", "1. ", "# ", "|", "---", "[",
            "](", ")", "![", "<c red>", "</c>", "<img src=a>", "<br>", "a", "é", " ", "    ", "\\",
            "&amp;", "[ ] ", "~~", "\r\n", "\t", "<", "=",
        ];
        let mut seed = 7u64;
        for _ in 0..20_000 {
            let mut text = String::new();
            for _ in 0..12 {
                seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
                text.push_str(bits[(seed >> 33) as usize % bits.len()]);
            }
            for row in check_tiling(&text) {
                for content in &row.content {
                    for cursor in [None, Some(row.range.clone())] {
                        let s = show(&text, content, cursor);
                        for (i, _) in s.text.char_indices().chain([(s.text.len(), ' ')]) {
                            assert!(text.is_char_boundary(s.to_source(i)), "{text:?}");
                        }
                    }
                }
            }
        }
    }
}
