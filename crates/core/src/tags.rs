//! The extended tags this app understands. See "Extended tags" in
//! `Resources/Plan.md`.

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
        "mark" => style.mark = true,
        "u" => style.underline = true,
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

/// Value of `name=value` or `name="value"`.
fn attribute(attributes: &str, name: &str) -> Option<String> {
    let mut rest = attributes.trim_start();
    while !rest.is_empty() {
        let key_end = rest.find(|c: char| c == '=' || c.is_whitespace()).unwrap_or(rest.len());
        let key = &rest[..key_end];
        rest = rest[key_end..].trim_start();
        let Some(after) = rest.strip_prefix('=') else { continue };
        let after = after.trim_start();
        let (value, next) = match after.chars().next() {
            Some(quote @ ('"' | '\'')) => after[1..].split_once(quote)?,
            _ => after.split_at(after.find(char::is_whitespace).unwrap_or(after.len())),
        };
        if key.eq_ignore_ascii_case(name) {
            return Some(value.to_owned());
        }
        rest = next.trim_start();
    }
    None
}

fn color(value: &str) -> Option<[u8; 3]> {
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
    fn attributes() {
        assert_eq!(attribute("a=1 b='x y' c", "b").as_deref(), Some("x y"));
        assert_eq!(attribute("flag src = \"q\"", "src").as_deref(), Some("q"));
        assert_eq!(attribute("src=\"unclosed", "src"), None);
        assert_eq!(attribute("= = =", "src"), None);
    }
}
