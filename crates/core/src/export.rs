//! Turns a document back into plain Markdown.
//!
//! Only our tags and picture addresses are touched. They are found by parsing,
//! so tags written inside code stay as they are.

use std::ops::Range;

use pulldown_cmark::{Event, LinkType, Options, Parser, Tag, TagEnd};

use crate::{Edit, parse, tags};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Flavor {
    /// No extended formatting at all; the text is kept.
    Clean,
    /// Whatever standard HTML can show is kept.
    Compatible,
}

/// Given an address and whether it is a picture, the address to write instead.
pub type Relink<'a> = dyn FnMut(&str, bool) -> Option<String> + 'a;

/// The options documents are read with.
fn parser(text: &str) -> Parser<'_> {
    let options =
        Options::ENABLE_TABLES | Options::ENABLE_STRIKETHROUGH | Options::ENABLE_TASKLISTS;
    Parser::new_ext(text, options)
}

/// Where the text after any metadata block starts.
fn body(text: &str) -> usize {
    parse::front_matter(text).map_or(0, |end| (end + 1).min(text.len()))
}

/// Every address the document links to or shows, and whether it is a picture.
pub fn destinations(text: &str) -> Vec<(String, bool)> {
    let mut found = vec![];
    relink(text, &mut |url, image| {
        found.push((url.to_owned(), image));
        None
    });
    found
}

/// The changes that give the addresses in `text` new values, in order.
pub fn relink(text: &str, relink: &mut Relink<'_>) -> Vec<Edit> {
    changes(text, None, relink)
}

/// The changes that turn `text` into plain Markdown, in order.
pub fn plain(text: &str, flavor: Flavor, relink: &mut Relink<'_>) -> Vec<Edit> {
    changes(text, Some(flavor), relink)
}

fn changes(text: &str, flavor: Option<Flavor>, relink: &mut Relink<'_>) -> Vec<Edit> {
    let mut export = Export { text, flavor, edits: vec![], spans: vec![], heading: false, table: false };
    let start = body(text);
    let parser = parser(&text[start..]);
    let definitions: Vec<(Range<usize>, String)> = parser
        .reference_definitions()
        .iter()
        .map(|(_, def)| (def.span.start + start..def.span.end + start, def.dest.to_string()))
        .collect();
    // Which labels are used by pictures, to know what a definition points at.
    let mut pictures = vec![];
    for (event, range) in parser.into_offset_iter() {
        let range = range.start + start..range.end + start;
        match event {
            Event::Start(Tag::Heading { .. }) => export.heading = true,
            Event::End(TagEnd::Heading(_)) => export.heading = false,
            Event::Start(Tag::Table(_)) => export.table = true,
            Event::End(TagEnd::Table) => export.table = false,
            Event::Start(Tag::Image { link_type, dest_url, .. }) => match link_type {
                LinkType::Inline => export.destination(range, &dest_url, true, relink),
                _ => pictures.push(dest_url.to_string()),
            },
            Event::Start(Tag::Link { link_type: LinkType::Inline, dest_url, .. }) => {
                export.destination(range, &dest_url, false, relink);
            }
            Event::InlineHtml(_) => export.html(range, false, relink),
            Event::Html(_) => export.html(range, true, relink),
            _ => {}
        }
    }
    for (span, dest) in definitions {
        let Some(label_end) = text[span.clone()].find("]:") else { continue };
        let from = span.start + label_end + 2;
        if let Some(at) = text[from..span.end].find(&dest)
            && let Some(new) = relink(&dest, pictures.contains(&dest))
        {
            export.edits.push(Edit::new(from + at..from + at + dest.len(), new));
        }
    }
    export.edits.sort_by_key(|e| e.range.start);
    export.tidy();
    export.edits
}

/// `range` of `text`, with the edits that fall inside it made.
pub fn render(text: &str, range: Range<usize>, edits: &[Edit]) -> String {
    let mut out = String::with_capacity(range.len());
    let mut at = range.start;
    for edit in edits {
        if edit.range.end <= range.start || edit.range.start >= range.end {
            continue;
        }
        let start = edit.range.start.max(at);
        out.push_str(&text[at..start]);
        // A tag only half chosen is left out.
        if edit.range.start >= range.start && edit.range.end <= range.end {
            out.push_str(&edit.insert);
        }
        at = edit.range.end.min(range.end);
    }
    out.push_str(&text[at..range.end]);
    out
}

struct Export<'a> {
    text: &'a str,
    /// `None` to change addresses only.
    flavor: Option<Flavor>,
    edits: Vec<Edit>,
    /// Names of our tags that were turned into another element, to close.
    spans: Vec<(String, &'static str)>,
    heading: bool,
    table: bool,
}

impl Export<'_> {
    fn destination(&mut self, element: Range<usize>, url: &str, image: bool, relink: &mut Relink<'_>) {
        let source = &self.text[element.clone()];
        let Some(at) = source.rfind("](") else { return };
        let after = &source[at + 2..];
        let mut from = element.start + at + 2 + after.len() - after.trim_start().len();
        let rest = &self.text[from..element.end];
        let length = if let Some(inside) = rest.strip_prefix('<') {
            from += 1;
            inside.find('>')
        } else {
            rest.find(char::is_whitespace).or_else(|| rest.rfind(')'))
        };
        let Some(length) = length else { return };
        if let Some(new) = relink(url, image) {
            self.edits.push(Edit::new(from..from + length, new));
        }
    }

    /// Change the tags in a stretch of HTML. `block` when it is not inside a
    /// paragraph.
    fn html(&mut self, range: Range<usize>, block: bool, relink: &mut Relink<'_>) {
        let html = &self.text[range.clone()];
        // A picture converted inside other HTML would no longer be shown.
        let only_pictures = {
            let mut left = html.to_owned();
            for tag in tags::scan(html).iter().rev().filter(|t| t.name == "img") {
                left.replace_range(tag.range.clone(), "");
            }
            left.trim().is_empty()
        };
        for tag in tags::scan(html) {
            let at = range.start + tag.range.start..range.start + tag.range.end;
            let clean = self.flavor == Some(Flavor::Clean);
            match tag.name {
                "img" => self.image(at, tag.attributes, !block || only_pictures, relink),
                _ if self.flavor.is_none() => {}
                "cm" => self.put(at, ""),
                "c" | "ls" | "lh" if clean => self.put(at, ""),
                "c" | "ls" | "lh" => self.span(at, &tag, block),
                "mark" if clean => self.put(at, ""),
                "mark" if !tag.closing => {
                    if let Some([r, g, b]) = tags::color_of(tag.attributes) {
                        let tag = format!("<mark style=\"background-color: #{r:02x}{g:02x}{b:02x}\">");
                        self.put(at, tag);
                    }
                }
                "u" | "sup" | "sub" | "details" if clean => self.put(at, ""),
                "summary" if clean => {
                    let mut new = "**".to_owned();
                    // The words below must not run on from the title.
                    let below = &self.text[at.end..];
                    let next = below.strip_prefix('\n').map(|r| r.split('\n').next().unwrap_or(""));
                    if tag.closing && next.is_some_and(|line| !line.trim().is_empty()) {
                        new.push('\n');
                    }
                    // Spaces inside the tags would stop it being bold.
                    let at = if tag.closing {
                        self.text[..at.start].trim_end_matches([' ', '\t']).len()..at.end
                    } else {
                        let rest = &self.text[at.end..];
                        at.start..at.end + rest.len() - rest.trim_start_matches([' ', '\t']).len()
                    };
                    self.put(at, new);
                }
                "br" if clean => self.line_break(at),
                _ => {}
            }
        }
    }

    fn put(&mut self, range: Range<usize>, insert: impl Into<String>) {
        self.edits.push(Edit::new(range, insert));
    }

    /// Our tags become the standard element that looks the same.
    fn span(&mut self, at: Range<usize>, tag: &tags::Tag<'_>, block: bool) {
        if tag.closing {
            if let Some(open) = self.spans.iter().rposition(|(name, _)| name == tag.name) {
                let (_, element) = self.spans.remove(open);
                self.put(at, format!("</{element}>"));
            }
            return;
        }
        let value = tags::value_of(tag.attributes);
        let style = match tag.name {
            "c" => tags::color_of(tag.attributes)
                .map(|[r, g, b]| format!("color: #{r:02x}{g:02x}{b:02x}")),
            "ls" => value.parse::<f32>().ok().map(|v| format!("letter-spacing: {v}px")),
            _ => value.parse::<f32>().ok().map(|v| format!("line-height: {v}")),
        };
        let Some(style) = style else { return };
        // On a line of its own it wraps blocks, which a span may not.
        let alone = block && self.text[at.end..].lines().next().is_none_or(|l| l.trim().is_empty());
        let element = if alone { "div" } else { "span" };
        self.spans.push((tag.name.to_owned(), element));
        self.put(at, format!("<{element} style=\"{style}\">"));
    }

    fn image(&mut self, at: Range<usize>, attributes: &str, convert: bool, relink: &mut Relink<'_>) {
        let Some(src) = tags::attribute(attributes, "src") else { return };
        let new = relink(&src, true);
        if self.flavor == Some(Flavor::Clean) && convert {
            let src = new.unwrap_or(src);
            let alt = tags::attribute(attributes, "alt").unwrap_or_default().replace(['[', ']'], "");
            return self.put(at, format!("![{alt}]({})", escape(&src)));
        }
        // Only the parts that change, so that the rest stays as written.
        let base = at.end - 1 - attributes.len();
        let base = base - usize::from(self.text[..at.end - 1].ends_with('/'));
        if let Some(new) = new
            && let Some(value) = tags::attribute_range(attributes, "src")
        {
            self.put(base + value.start..base + value.end, escape(&new));
        }
        if self.flavor.is_some()
            && let Some(side) = tags::attribute_range(attributes, "float")
            && let Some(name) = attributes[..side.start].rfind("float")
        {
            self.put(base + name..base + name + "float".len(), "align");
        }
    }

    fn line_break(&mut self, at: Range<usize>) {
        if self.table || self.heading {
            return self.put(at, " ");
        }
        let rest = &self.text[at.end..];
        let spaces = rest.len() - rest.trim_start_matches([' ', '\t']).len();
        let rest = &rest[spaces..];
        let at = at.start..at.end + spaces;
        if let Some(below) = rest.strip_prefix('\n') {
            let ends = below.split('\n').next().is_none_or(|l| l.chars().all(|c| c == '>' || c.is_whitespace()));
            return self.put(at, if ends { "" } else { "\\" });
        }
        if rest.is_empty() {
            return self.put(at, "");
        }
        let line = self.text[..at.start].rfind('\n').map_or(0, |i| i + 1);
        let prefix: String = self.text[line..at.start]
            .chars()
            .take_while(|c| *c == '>' || *c == ' ')
            .collect();
        // What would start a list, heading or quote must stay text.
        let digits = rest.len() - rest.trim_start_matches(|c: char| c.is_ascii_digit()).len();
        let escape = if rest.starts_with(['#', '-', '+', '>', '=']) || rest.starts_with("* ") {
            "\\"
        } else {
            ""
        };
        let mut new = format!("\\\n{prefix}{escape}");
        if digits > 0 && rest[digits..].starts_with(['.', ')']) {
            // The mark after the number is what needs escaping.
            new += &rest[..digits];
            new.push('\\');
            return self.put(at.start..at.end + digits, new);
        }
        self.put(at, new);
    }

    /// Remove lines that held nothing but what was taken out.
    fn tidy(&mut self) {
        let text = self.text;
        let line_of = |at: usize| text[..at].rfind('\n').map_or(0, |i| i + 1);
        let end_of = |at: usize| text[at..].find('\n').map_or(text.len(), |i| at + i);
        let blank = |s: &str| s.chars().all(|c| c == '>' || c.is_whitespace());
        let mut out: Vec<Edit> = Vec::with_capacity(self.edits.len());
        let mut edits = std::mem::take(&mut self.edits).into_iter().peekable();
        while let Some(first) = edits.next() {
            let (start, end) = (line_of(first.range.start), end_of(first.range.start));
            let mut line = vec![first];
            while let Some(next) = edits.next_if(|e| e.range.start < end) {
                line.push(next);
            }
            let removals = line.iter().all(|e| e.insert.is_empty() && e.range.end <= end);
            if !removals || !blank(&render(text, start..end, &line)) {
                out.append(&mut line);
                continue;
            }
            // With the line go its break, and one of two blank lines around it.
            let mut from = start;
            let mut to = (end + 1).min(text.len());
            let written_before = out.last().map_or(0, |e| e.range.end);
            let blank_above = start == 0 || blank(&text[line_of(start - 1)..start - 1]);
            let next_edited = edits.peek().is_some_and(|e| e.range.start <= end_of(to));
            if blank_above && to < text.len() && blank(&text[to..end_of(to)]) && !next_edited {
                to = (end_of(to) + 1).min(text.len());
            }
            if to == text.len() && end == text.len() && from > written_before {
                from -= 1;
            }
            out.push(Edit::new(from.max(written_before)..to, ""));
        }
        self.edits = out;
    }
}

/// Characters that would end a Markdown address early.
fn escape(url: &str) -> String {
    url.replace(' ', "%20")
        .replace('(', "%28")
        .replace(')', "%29")
        .replace('<', "%3C")
        .replace('>', "%3E")
        .replace('"', "%22")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn export(text: &str, flavor: Flavor) -> String {
        let edits = plain(text, flavor, &mut |_, _| None);
        render(text, 0..text.len(), &edits)
    }

    fn clean(text: &str) -> String {
        export(text, Flavor::Clean)
    }

    fn compatible(text: &str) -> String {
        export(text, Flavor::Compatible)
    }

    #[test]
    fn plain_markdown_is_left_alone() {
        for text in [
            "# Title\n\n**bold** and `<c red>x</c>`\n\n```\n<mark>y</mark>\n```\n",
            "---\ntitle: <u>\n---\n\n- a\n- <span>b</span>\n",
            "<!-- <c red> -->\n\n<div>\n<em>x</em>\n</div>\n",
        ] {
            assert_eq!(clean(text), text);
            assert_eq!(compatible(text), text);
        }
    }

    #[test]
    fn styling_is_removed_or_translated() {
        let text = "A <c red>red **word**</c> and <ls v=1.5>wide</ls> <lh v=2>tall</lh>.";
        assert_eq!(clean(text), "A red **word** and wide tall.");
        assert_eq!(
            compatible(text),
            "A <span style=\"color: #c0392b\">red **word**</span> and \
             <span style=\"letter-spacing: 1.5px\">wide</span> \
             <span style=\"line-height: 2\">tall</span>."
        );
        let text = "<u>u</u> <mark>m</mark> <mark green>g</mark> x<sup>2</sup> H<sub>2</sub>O <cm id=3>c</cm>";
        assert_eq!(clean(text), "u m g x2 H2O c");
        assert_eq!(
            compatible(text),
            "<u>u</u> <mark>m</mark> <mark style=\"background-color: #1e8449\">g</mark> \
             x<sup>2</sup> H<sub>2</sub>O c"
        );
    }

    #[test]
    fn lines_left_empty_go() {
        let text = "a\n\n<lh v=2>\n\nb\n\n</lh>\n\nc";
        assert_eq!(clean(text), "a\n\nb\n\nc");
        assert_eq!(
            compatible(text),
            "a\n\n<div style=\"line-height: 2\">\n\nb\n\n</div>\n\nc"
        );
        assert_eq!(clean("> <mark>\n> x\n"), "> x\n");
    }

    #[test]
    fn line_breaks() {
        assert_eq!(clean("a<br>b"), "a\\\nb");
        assert_eq!(clean("> a<br> b"), "> a\\\n> b");
        assert_eq!(clean("a<br>\nb"), "a\\\nb");
        assert_eq!(clean("a<br>\n\nb"), "a\n\nb");
        assert_eq!(clean("a<br>"), "a");
        assert_eq!(clean("a<br># b<br>1. c"), "a\\\n\\# b\\\n1\\. c");
        assert_eq!(clean("| a<br>b |\n|---|\n"), "| a b |\n|---|\n");
        assert_eq!(compatible("a<br>b"), "a<br>b");
    }

    #[test]
    fn dropdowns() {
        let text = "<details>\n<summary> More </summary>\n\nInside\n\n</details>\n\nAfter";
        assert_eq!(clean(text), "**More**\n\nInside\n\nAfter");
        assert_eq!(compatible(text), text);
        assert_eq!(clean("<details><summary>T</summary>\nbody\n</details>"), "**T**\n\nbody");
    }

    #[test]
    fn pictures_move_with_the_export() {
        let text = "![a](old/x.png \"t\") <img src=\"old/y.png\" width=40 float=right>\n\n\
                    [file](old/z.pdf) ![r][ref]\n\n[ref]: old/r.png\n\n<img src=old/w.png>";
        let mut relink = |url: &str, _| Some(url.replace("old/", "new/"));
        let edits = plain(text, Flavor::Clean, &mut relink);
        assert_eq!(
            render(text, 0..text.len(), &edits),
            "![a](new/x.png \"t\") ![](new/y.png)\n\n\
             [file](new/z.pdf) ![r][ref]\n\n[ref]: new/r.png\n\n![](new/w.png)"
        );
        let edits = plain(text, Flavor::Compatible, &mut relink);
        assert_eq!(
            render(text, 0..text.len(), &edits),
            "![a](new/x.png \"t\") <img src=\"new/y.png\" width=40 align=right>\n\n\
             [file](new/z.pdf) ![r][ref]\n\n[ref]: new/r.png\n\n<img src=new/w.png>"
        );
        let found = destinations(text);
        assert_eq!(found.len(), 5, "{found:?}");
    }

    #[test]
    fn part_of_a_document() {
        let text = "a <c red>word</c> b";
        let edits = plain(text, Flavor::Compatible, &mut |_, _| None);
        assert_eq!(render(text, 9..13, &edits), "word");
        assert_eq!(render(text, 4..13, &edits), "word");
        assert_eq!(render(text, 0..text.len(), &edits), "a <span style=\"color: #c0392b\">word</span> b");
    }
}
