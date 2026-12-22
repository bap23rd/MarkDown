//! The extended tags this app understands. Each is
//! valid inline HTML, so other viewers show the text and pass over the tag.

use std::ops::Range;

use crate::parse::{Image, Side, Style};

/// Name of a closing tag such as `</c>`.
pub fn closing(html: &str) -> Option<&str> {
    Some(html.strip_prefix("</")?.strip_suffix('>')?.trim())
}

/// Name and attributes of an opening tag such as `<c red>`.
pub fn opening(html: &str) -> (&str, &str) {
    let inner = html.trim_start_matches('<').trim_end_matches('>').trim_end_matches('/').trim();
    inner.split_once(char::is_whitespace).unwrap_or((inner, ""))
}

/// The style inside a tag, or `None` if it isn't one of ours.
pub fn styled(name: &str, attributes: &str, outer: Style) -> Option<Style> {
    let value = attribute(attributes, "v").unwrap_or_else(|| attributes.trim().to_owned());
    let mut style = outer;
    match name {
        "c" => style.color = Some(color(&value)?),
        "ls" => style.spacing = value.parse().ok().filter(|v| (-5.0..=50.0).contains(v))?,
        "lh" => style.line_spacing = value.parse().ok().filter(|v| (0.8..=5.0).contains(v))?,
        "mark" => {
            style.mark = true;
            style.mark_color = color(&value);
        }
        "u" => style.underline = true,
        // Looks no different: what it marks is drawn behind the text.
        "cm" => {
            attribute(attributes, "id")?.parse::<u32>().ok()?;
        }
        "sup" => style.raise = 1,
        "sub" => style.raise = -1,
        _ => return None,
    }
    Some(style)
}

pub fn image(html: &str) -> Option<Image> {
    let attributes = html.strip_prefix("<img")?.strip_suffix('>')?;
    if !attributes.starts_with(char::is_whitespace) || attributes.contains(['<', '>']) {
        return None;
    }
    let attributes = attributes.trim_end_matches('/');
    let size = |name| {
        attribute(attributes, name)
            .and_then(|v| v.trim_end_matches("px").parse::<f32>().ok())
            .filter(|v| (1.0..=10_000.0).contains(v))
    };
    Some(Image {
        src: attribute(attributes, "src")?,
        alt: attribute(attributes, "alt").unwrap_or_default(),
        width: size("width"),
        height: size("height"),
        float: match attribute(attributes, "float").as_deref() {
            Some("left") => Some(Side::Left),
            Some("right") => Some(Side::Right),
            _ => None,
        },
    })
}

/// A tag found in a stretch of HTML.
pub struct Tag<'a> {
    pub range: Range<usize>,
    pub name: &'a str,
    pub closing: bool,
    /// Everything between the name and the end, for [`attribute`].
    pub attributes: &'a str,
}

/// The tags in some HTML, leaving out those inside comments.
pub fn scan(html: &str) -> Vec<Tag<'_>> {
    let mut found = vec![];
    let mut at = 0;
    while let Some(start) = html[at..].find('<').map(|i| at + i) {
        if html[start..].starts_with("<!--") {
            at = html[start..].find("-->").map_or(html.len(), |i| start + i + 3);
            continue;
        }
        let closing = html[start + 1..].starts_with('/');
        let name_at = start + 1 + usize::from(closing);
        let name_end = html[name_at..]
            .find(|c: char| !c.is_ascii_alphanumeric() && c != '-')
            .map_or(html.len(), |i| name_at + i);
        at = name_at;
        if !html[name_at..].starts_with(|c: char| c.is_ascii_alphabetic()) {
            continue;
        }
        // The end is the first `>` outside quotes.
        let mut quote = None;
        let end = html[name_end..].char_indices().find(|&(_, c)| match quote {
            Some(q) => {
                if c == q {
                    quote = None;
                }
                false
            }
            None => {
                if c == '"' || c == '\'' {
                    quote = Some(c);
                }
                c == '>'
            }
        });
        let Some((end, _)) = end else { break };
        let end = name_end + end;
        let attributes = html[name_end..end].trim_end_matches('/');
        let name = &html[name_at..name_end];
        found.push(Tag { range: start..end + 1, name, closing, attributes });
        at = end + 1;
    }
    found
}

/// The colour a tag such as `<c red>` or `<mark v=#ff0>` names.
pub fn color_of(attributes: &str) -> Option<[u8; 3]> {
    color(&attribute(attributes, "v").unwrap_or_else(|| attributes.trim().to_owned()))
}

/// The number in a tag such as `<ls v=2>`, as written.
pub fn value_of(attributes: &str) -> String {
    attribute(attributes, "v").unwrap_or_else(|| attributes.trim().to_owned())
}

/// Value of `name=value` or `name="value"`.
pub fn attribute(attributes: &str, name: &str) -> Option<String> {
    attribute_range(attributes, name).map(|r| attributes[r].to_owned())
}

/// Where that value is within `attributes`.
pub fn attribute_range(attributes: &str, name: &str) -> Option<Range<usize>> {
    find(attributes, name).map(|(_, value)| value)
}

/// `tag` with an attribute given a new value, added or removed.
pub fn set_attribute(tag: &str, name: &str, value: Option<&str>) -> String {
    let inside = tag.trim_end_matches('>').trim_end_matches('/').trim_end();
    let end = inside.len();
    // Past the name of the tag.
    let from = inside.find(char::is_whitespace).unwrap_or(end);
    let found = find(&inside[from..], name).map(|(start, value)| (start + from, value.start + from..value.end + from));
    let mut out = tag.to_owned();
    let write = |v: &str| {
        let bare = !v.is_empty() && v.chars().all(|c| c.is_ascii_alphanumeric() || c == '.');
        if bare { format!("{name}={v}") } else { format!("{name}=\"{v}\"") }
    };
    match (found, value) {
        (Some((start, old)), value) => {
            // With its closing quote, if it has one.
            let quoted = inside[old.end..].starts_with(['"', '\'']);
            let stop = old.end + usize::from(quoted);
            match value {
                Some(v) if inside[old.clone()] == *v => {}
                Some(v) => out.replace_range(start..stop, &write(v)),
                None => {
                    let start = inside[..start].trim_end().len();
                    out.replace_range(start..stop, "");
                }
            }
        }
        (None, Some(v)) => out.insert_str(end, &format!(" {}", write(v))),
        (None, None) => {}
    }
    out
}

/// Where an attribute's name starts, and where its value is.
fn find(attributes: &str, name: &str) -> Option<(usize, Range<usize>)> {
    let mut rest = attributes.trim_start();
    while !rest.is_empty() {
        let key_start = attributes.len() - rest.len();
        let key_end = rest.find(|c: char| c == '=' || c.is_whitespace()).unwrap_or(rest.len());
        let key = &rest[..key_end];
        rest = rest[key_end..].trim_start();
        let Some(after) = rest.strip_prefix('=') else { continue };
        let after = after.trim_start();
        let mut start = attributes.len() - after.len();
        let (value, next) = match after.chars().next() {
            Some(quote @ ('"' | '\'')) => {
                start += 1;
                after[1..].split_once(quote)?
            }
            _ => after.split_at(after.find(char::is_whitespace).unwrap_or(after.len())),
        };
        if key.eq_ignore_ascii_case(name) {
            return Some((key_start, start..start + value.len()));
        }
        rest = next.trim_start();
    }
    None
}

/// The colour of a name or `#rrggbb`.
pub fn color(value: &str) -> Option<[u8; 3]> {
    if let Some(hex) = value.strip_prefix('#') {
        let number = u32::from_str_radix(hex, 16).ok()?;
        let [_, r, g, b] = number.to_be_bytes();
        return match hex.len() {
            6 => Some([r, g, b]),
            3 => Some([(g & 15) * 17, (b >> 4) * 17, (b & 15) * 17]),
            _ => None,
        };
    }
    // Chosen to read well on white, unlike the harsher CSS primaries.
    Some(match value {
        "red" => [0xc0, 0x39, 0x2b],
        "orange" => [0xca, 0x6f, 0x1e],
        "yellow" => [0xb7, 0x95, 0x0b],
        "green" => [0x1e, 0x84, 0x49],
        "blue" => [0x1f, 0x61, 0xa8],
        "purple" => [0x7d, 0x3c, 0x98],
        "grey" | "gray" => [0x70, 0x70, 0x70],
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colors() {
        assert_eq!(color("#c0392b"), Some([0xc0, 0x39, 0x2b]));
        assert_eq!(color("#1af"), Some([0x11, 0xaa, 0xff]));
        assert_eq!(color("#12"), None);
        assert_eq!(color("#ééé"), None);
        assert_eq!(color("teal-ish"), None);
    }

    #[test]
    fn setting_attributes() {
        let tag = "<img src=\"a b\" width=40 alt=x />";
        assert_eq!(set_attribute(tag, "width", Some("90")), "<img src=\"a b\" width=90 alt=x />");
        assert_eq!(set_attribute(tag, "width", None), "<img src=\"a b\" alt=x />");
        assert_eq!(set_attribute(tag, "src", None), "<img width=40 alt=x />");
        assert_eq!(set_attribute(tag, "float", Some("left")), "<img src=\"a b\" width=40 alt=x float=left />");
        assert_eq!(set_attribute("<img>", "src", Some("a/b")), "<img src=\"a/b\">");
    }

    #[test]
    fn attributes() {
        assert_eq!(attribute("a=1 b='x y' c", "b").as_deref(), Some("x y"));
        assert_eq!(attribute("flag src = \"q\"", "src").as_deref(), Some("q"));
        assert_eq!(attribute("src=\"unclosed", "src"), None);
        assert_eq!(attribute("= = =", "src"), None);
    }
}
