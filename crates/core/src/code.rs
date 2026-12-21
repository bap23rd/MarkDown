//! Colours for code blocks.
//!
//! One small scanner driven by a table of languages. It knows comments, strings,
//! numbers and names, not grammar: enough to read code comfortably, and fast
//! enough to run again on every key.

use std::ops::Range;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Token {
    Comment,
    Keyword,
    String,
    /// Numbers, and constants such as `true`.
    Number,
    Type,
    Function,
    /// Attributes, properties, keys and variables.
    Name,
    Added,
    Removed,
}

type Tokens = Vec<(Range<usize>, Token)>;

struct Language {
    names: &'static [&'static str],
    comments: &'static [&'static str],
    block: Option<(&'static str, &'static str)>,
    /// Quotes that may span lines, longest first.
    long_quotes: &'static [&'static str],
    quotes: &'static str,
    keywords: &'static str,
    /// Character that starts a variable or decorator.
    sigils: &'static str,
    ignore_case: bool,
    /// `name:` or `name =` at the start of a line is a key.
    keys: Option<char>,
    /// `-` can be part of a name.
    dashes: bool,
}

const BASE: Language = Language {
    names: &[],
    comments: &["//"],
    block: Some(("/*", "*/")),
    long_quotes: &[],
    quotes: "\"'",
    keywords: "",
    sigils: "",
    ignore_case: false,
    keys: None,
    dashes: false,
};

const CONSTANTS: &str =
    "true false null nil None True False undefined NaN Infinity nullptr NULL TRUE FALSE yes no on off";

const LANGUAGES: &[Language] = &[
    Language {
        names: &["rust", "rs"],
        quotes: "\"",
        keywords: "as async await break const continue crate dyn else enum extern fn for if impl in \
            let loop match mod move mut pub ref return self Self static struct super trait type \
            union unsafe use where while bool char str u8 u16 u32 u64 u128 usize i8 i16 i32 i64 \
            i128 isize f32 f64",
        ..BASE
    },
    Language {
        names: &["javascript", "js", "jsx", "mjs", "typescript", "ts", "tsx"],
        long_quotes: &["`"],
        sigils: "@",
        keywords: "abstract any as async await boolean break case catch class const continue \
            debugger declare default delete do else enum export extends finally for from function \
            get if implements import in instanceof interface is keyof let namespace never new \
            number object of private protected public readonly return satisfies set static string \
            super switch symbol this throw try type typeof unknown var void while with yield",
        ..BASE
    },
    Language {
        names: &["python", "py"],
        comments: &["#"],
        block: None,
        long_quotes: &["\"\"\"", "'''"],
        sigils: "@",
        keywords: "and as assert async await break case class continue def del elif else except \
            finally for from global if import in is lambda match nonlocal not or pass raise return \
            try while with yield self int float str bool list dict set tuple bytes",
        ..BASE
    },
    Language {
        names: &["c", "h", "cpp", "c++", "cc", "hpp", "arduino", "ino"],
        sigils: "#",
        keywords: "alignas alignof auto bool break case catch char class const constexpr continue \
            decltype default delete do double else enum explicit export extern final float for \
            friend goto if inline int long mutable namespace new noexcept operator override \
            private protected public register requires return short signed sizeof static \
            static_assert static_cast struct switch template this throw try typedef typename \
            union unsigned using virtual void volatile wchar_t while size_t uint8_t uint16_t \
            uint32_t uint64_t int8_t int16_t int32_t int64_t",
        ..BASE
    },
    Language {
        names: &["csharp", "cs", "c#"],
        long_quotes: &["\"\"\""],
        sigils: "#",
        keywords: "abstract as async await base bool break byte case catch char checked class const \
            continue decimal default delegate do double else enum event explicit extern finally \
            fixed float for foreach get goto if implicit in init int interface internal is lock \
            long namespace new object operator out override params private protected public \
            readonly record ref required return sbyte sealed set short sizeof stackalloc static \
            string struct switch this throw try typeof uint ulong unchecked unsafe ushort using \
            var virtual void volatile when where while with yield",
        ..BASE
    },
    Language {
        names: &["java", "kotlin", "kt", "scala", "groovy", "dart"],
        long_quotes: &["\"\"\""],
        sigils: "@",
        keywords: "abstract as assert boolean break by byte case catch char class companion const \
            continue data def default do double else enum extends final finally float for fun if \
            implements import in init inline instanceof int interface internal is it lateinit \
            lazy long match native new object open operator out override package private \
            protected public record return sealed short static super suspend switch \
            synchronized this throw throws trait transient try typealias val var void volatile \
            when where while with yield",
        ..BASE
    },
    Language {
        names: &["go", "golang"],
        long_quotes: &["`"],
        keywords: "any bool break byte case chan complex64 complex128 const continue default defer \
            else error fallthrough float32 float64 for func go goto if import int int8 int16 int32 \
            int64 interface map package range return rune select string struct switch type uint \
            uint8 uint16 uint32 uint64 uintptr var iota make new append len cap",
        ..BASE
    },
    Language {
        names: &["swift"],
        long_quotes: &["\"\"\""],
        sigils: "@#",
        keywords: "actor any as associatedtype async await break case catch class continue default \
            defer deinit do else enum extension fallthrough fileprivate final for func get guard \
            if import in indirect init inout internal is lazy let mutating open operator override \
            private protocol public repeat required rethrows return self Self set some static \
            struct subscript super switch throw throws try typealias var weak where while",
        ..BASE
    },
    Language {
        names: &["php"],
        comments: &["//", "#"],
        sigils: "$",
        keywords: "abstract and array as break callable case catch class clone const continue \
            declare default do echo else elseif enum extends final finally fn for foreach function \
            global if implements include include_once instanceof interface isset list match \
            namespace new or print private protected public readonly require require_once return \
            static switch throw trait try unset use var while yield int float string bool void",
        ..BASE
    },
    Language {
        names: &["ruby", "rb"],
        comments: &["#"],
        block: Some(("=begin", "=end")),
        sigils: "@$",
        keywords: "alias and begin break case class def defined do else elsif end ensure extend for \
            if in include loop module next not or private protected public raise redo require \
            require_relative rescue retry return self super then undef unless until when while \
            yield attr_accessor attr_reader attr_writer puts",
        ..BASE
    },
    Language {
        names: &["lua"],
        comments: &["--"],
        block: Some(("--[[", "]]")),
        keywords: "and break do else elseif end for function goto if in local not or repeat return \
            then until while",
        ..BASE
    },
    Language {
        names: &["bash", "sh", "shell", "zsh", "console", "dockerfile", "docker", "makefile", "make"],
        comments: &["#"],
        block: None,
        sigils: "$",
        dashes: true,
        keywords: "case do done elif else esac exit export fi for function if in local readonly \
            return select set shift source then trap unset until while sudo cd echo FROM RUN CMD \
            COPY ADD ENV ARG WORKDIR EXPOSE ENTRYPOINT USER VOLUME LABEL AS",
        ..BASE
    },
    Language {
        names: &["powershell", "ps1", "ps", "pwsh"],
        comments: &["#"],
        block: Some(("<#", "#>")),
        sigils: "$",
        dashes: true,
        ignore_case: true,
        keywords: "begin break catch class continue data do dynamicparam else elseif end enum exit \
            filter finally for foreach from function if in param process return switch throw trap \
            try until using while",
        ..BASE
    },
    Language {
        names: &["batch", "bat", "cmd"],
        comments: &["::", "REM ", "rem "],
        block: None,
        quotes: "\"",
        ignore_case: true,
        keywords: "call cd copy del do echo else endlocal exit exist for goto if in mkdir move not \
            pause set setlocal shift start",
        ..BASE
    },
    Language {
        names: &["sql", "mysql", "postgresql", "postgres", "sqlite", "tsql"],
        comments: &["--"],
        ignore_case: true,
        keywords: "add all alter and any as asc begin between bigint blob boolean by cascade case \
            cast char check column commit constraint create cross date datetime decimal default \
            delete desc distinct drop else end exists float foreign from full function grant group \
            having if in index inner insert int integer into is join key left like limit not null \
            numeric offset on or order outer over partition primary procedure real references \
            replace returning right rollback select set table text then timestamp to transaction \
            trigger union unique update using values varchar view when where with",
        ..BASE
    },
    Language { names: &["json", "jsonc", "json5"], ..BASE },
    Language {
        names: &["yaml", "yml"],
        comments: &["#"],
        block: None,
        keys: Some(':'),
        dashes: true,
        ..BASE
    },
    Language {
        names: &["toml", "ini", "cfg", "conf", "properties", "env", "dotenv", "editorconfig"],
        comments: &["#", ";"],
        block: None,
        long_quotes: &["\"\"\"", "'''"],
        keys: Some('='),
        dashes: true,
        ..BASE
    },
    Language { names: &["css", "scss", "less"], sigils: "@$", dashes: true, ..BASE },
];

const MARKUP: &[&str] = &["html", "htm", "xml", "svg", "xaml", "vue", "svelte", "astro"];

/// Coloured parts of `text`, in order and without overlaps. `info` is what
/// follows the opening fence, such as `rust` or `js {1,3}`.
pub fn highlight(info: &str, text: &str) -> Tokens {
    let info = info.trim_start_matches(['{', '.']);
    let end = info.find([' ', ',', '{', '}', ':']).unwrap_or(info.len());
    let name = info[..end].to_lowercase();
    let mut out = vec![];
    if name == "diff" || name == "patch" {
        diff(text, &mut out);
    } else if MARKUP.contains(&name.as_str()) {
        markup(text, 0..text.len(), &mut out);
    } else if let Some(language) = find(&name) {
        scan(language, text, 0..text.len(), &mut out);
    }
    out
}

fn find(name: &str) -> Option<&'static Language> {
    LANGUAGES.iter().find(|l| l.names.contains(&name))
}

fn diff(text: &str, out: &mut Tokens) {
    let mut at = 0;
    for line in text.split_inclusive('\n') {
        let token = match line.as_bytes().first() {
            Some(b'+') => Some(Token::Added),
            Some(b'-') => Some(Token::Removed),
            Some(b'@') => Some(Token::Function),
            _ => None,
        };
        if let Some(token) = token {
            out.push((at..at + line.trim_end().len(), token));
        }
        at += line.len();
    }
}

fn markup(text: &str, range: Range<usize>, out: &mut Tokens) {
    let mut at = range.start;
    while let Some(found) = text[at..range.end].find('<') {
        let start = at + found;
        let rest = &text[start..range.end];
        if rest.starts_with("<!--") {
            at = start + rest.find("-->").map_or(rest.len(), |i| i + 3);
            out.push((start..at, Token::Comment));
            continue;
        }
        let open = rest.find(|c: char| !matches!(c, '<' | '/' | '!' | '?')).unwrap_or(rest.len());
        let name = start + open;
        let stop = |c: char| !(c.is_alphanumeric() || matches!(c, '-' | ':' | '_' | '.'));
        let end = name + text[name..range.end].find(stop).unwrap_or(range.end - name);
        if end == name {
            at = start + open;
            continue;
        }
        out.push((name..end, Token::Keyword));
        at = attributes(text, end..range.end, out);

        // What these hold is another language.
        let inner = match &text[name..end] {
            "script" if open == 1 => find("ts"),
            "style" if open == 1 => find("css"),
            _ => None,
        };
        if let Some(language) = inner {
            let close = format!("</{}", &text[name..end]);
            let end = text[at..range.end].find(&close).map_or(range.end, |i| at + i);
            scan(language, text, at..end, out);
            at = end;
        }
    }
}

/// Colours the inside of a tag, and returns where it ends.
fn attributes(text: &str, range: Range<usize>, out: &mut Tokens) -> usize {
    let mut at = range.start;
    while let Some(c) = text[at..range.end].chars().next() {
        let rest = &text[at..range.end];
        match c {
            '>' => return at + 1,
            // The tag was never closed.
            '<' => return at,
            '"' | '\'' => {
                let end = rest[1..].find(c).map_or(rest.len(), |i| i + 2);
                out.push((at..at + end, Token::String));
                at += end;
            }
            _ if c.is_alphabetic() || matches!(c, '@' | ':' | '_') => {
                let stop = |c: char| c.is_whitespace() || matches!(c, '=' | '>' | '<' | '"' | '\'');
                let end = rest.find(stop).unwrap_or(rest.len());
                out.push((at..at + end, Token::Name));
                at += end;
            }
            _ => at += c.len_utf8(),
        }
    }
    at
}

fn scan(language: &Language, text: &str, range: Range<usize>, out: &mut Tokens) {
    let is_json = language.names[0] == "json";
    let is_css = language.names[0] == "css";
    let is_rust = language.names[0] == "rust";
    let is_powershell = language.names[0] == "powershell";
    let escape = if is_powershell { '`' } else { '\\' };
    let text = &text[..range.end];
    let mut at = range.start;
    let mut depth = 0;
    while let Some(c) = text[at..].chars().next() {
        let rest = &text[at..];
        let before = text[..at].chars().next_back();
        // `#` in the middle of a word is not a comment in a shell.
        let apart = before.is_none_or(|b| b.is_whitespace() || matches!(b, ';' | ')'));
        let here = at;
        let mut take = |length: usize, token: Token| {
            out.push((at..at + length, token));
            at += length;
        };

        if let Some((open, close)) = language.block
            && rest.starts_with(open)
        {
            let end = rest[open.len()..].find(close);
            take(end.map_or(rest.len(), |i| open.len() + i + close.len()), Token::Comment);
        } else if language
            .comments
            .iter()
            .any(|mark| rest.starts_with(mark) && (apart || !matches!(*mark, "#" | ";")))
        {
            take(rest.find('\n').unwrap_or(rest.len()), Token::Comment);
        } else if let Some(quote) = language.long_quotes.iter().find(|q| rest.starts_with(**q)) {
            take(string(rest, quote, escape, true), Token::String);
        } else if language.quotes.contains(c) {
            let length = string(rest, &rest[..1], escape, false);
            let key = is_json && rest[length..].trim_start().starts_with(':');
            take(length, if key { Token::Name } else { Token::String });
        } else if is_rust && c == '\'' {
            // A character, unless it is a lifetime.
            let mut inside = rest[1..].chars();
            let first = inside.next();
            if first == Some('\\') || inside.next() == Some('\'') {
                take(string(rest, "'", escape, false), Token::String);
            } else {
                at += 1;
            }
        } else if c.is_ascii_digit() || (is_css && depth > 0 && c == '#') {
            take(number(rest), Token::Number);
        } else if language.sigils.contains(c) {
            let length = c.len_utf8() + word(&rest[c.len_utf8()..], is_css);
            let keyword = matches!(c, '#' | '@') && language.names[0] != "python";
            take(length, if keyword { Token::Keyword } else { Token::Name });
        } else if is_css && matches!(c, '.' | '#' | '&') && depth == 0 {
            take(1 + word(&rest[1..], true), Token::Type);
        } else if language.keys == Some('=') && c == '[' && line_start(text, here) {
            let line = rest.find('\n').unwrap_or(rest.len());
            take(rest[..line].find('#').unwrap_or(line), Token::Type);
        } else if c.is_alphabetic() || c == '_' {
            let length = word(rest, language.dashes);
            let name = &rest[..length];
            let after = rest[length..].trim_start_matches([' ', '\t']);
            let token = if is_css {
                match after.chars().next() {
                    Some(':') if depth > 0 => Some(Token::Name),
                    Some('(') => Some(Token::Function),
                    _ if depth == 0 => Some(Token::Keyword),
                    _ => None,
                }
            } else if language.keys.is_some_and(|k| after.starts_with(k)) && line_start(text, here) {
                Some(Token::Name)
            } else if is_keyword(language, name) {
                Some(Token::Keyword)
            } else if CONSTANTS.split(' ').any(|k| k == name) {
                Some(Token::Number)
            } else if after.starts_with('(')
                || (is_rust && rest[length..].starts_with('!'))
                || (is_powershell && name.contains('-'))
            {
                Some(Token::Function)
            } else if !language.ignore_case && language.keys.is_none() && is_type(name) {
                Some(Token::Type)
            } else {
                None
            };
            match token {
                Some(token) => take(length, token),
                None => at += length,
            }
        } else {
            match c {
                '{' => depth += 1,
                '}' => depth = (depth - 1).max(0),
                _ => {}
            }
            at += c.len_utf8();
        }
    }
}

fn is_keyword(language: &Language, name: &str) -> bool {
    let mut keywords = language.keywords.split_ascii_whitespace();
    if language.ignore_case {
        keywords.any(|k| k.eq_ignore_ascii_case(name))
    } else {
        keywords.any(|k| k == name)
    }
}

/// `LikeThis`, but not `LIKE_THIS`.
fn is_type(name: &str) -> bool {
    name.starts_with(char::is_uppercase) && (name.len() == 1 || name.contains(char::is_lowercase))
}

/// Only spaces or a list dash before `at` on its line?
fn line_start(text: &str, at: usize) -> bool {
    let line = text[..at].rfind('\n').map_or(0, |i| i + 1);
    text[line..at].chars().all(|c| matches!(c, ' ' | '\t' | '-'))
}

fn word(text: &str, dashes: bool) -> usize {
    let part = |c: char| c.is_alphanumeric() || c == '_' || (dashes && c == '-');
    text.find(|c| !part(c)).unwrap_or(text.len())
}

fn number(text: &str) -> usize {
    let mut last = ' ';
    let mut chars = text.char_indices().peekable();
    while let Some((i, c)) = chars.next() {
        let next = chars.peek().map(|(_, c)| *c);
        let part = c.is_alphanumeric()
            || matches!(c, '_' | '%')
            || (i == 0 && c == '#')
            || (c == '.' && next.is_some_and(|n| n.is_ascii_digit()))
            || (matches!(c, '+' | '-') && matches!(last, 'e' | 'E') && !text.starts_with("0x"));
        if !part {
            return i;
        }
        last = c;
    }
    text.len()
}

/// Length of the string at the start of `text`. Left open, a short one ends with
/// its line.
fn string(text: &str, quote: &str, escape: char, long: bool) -> usize {
    let mut chars = text.char_indices().skip(quote.len());
    while let Some((i, c)) = chars.next() {
        if text[i..].starts_with(quote) {
            return i + quote.len();
        }
        if c == '\n' && !long {
            return i;
        }
        if c == escape {
            chars.next();
        }
    }
    text.len()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The coloured parts, as `kind:text`.
    fn parts(language: &str, text: &str) -> Vec<String> {
        highlight(language, text)
            .into_iter()
            .map(|(range, token)| format!("{token:?}:{}", &text[range]))
            .collect()
    }

    #[test]
    fn rust() {
        assert_eq!(
            parts("rust,ignore", "fn f<'a>(x: &'a Vec) { g!('x', '\\'', \"a\\\"b\", 1.5e-3) } // end"),
            [
                "Keyword:fn", "Type:Vec", "Function:g", "String:'x'", "String:'\\''",
                "String:\"a\\\"b\"", "Number:1.5e-3", "Comment:// end"
            ]
        );
        assert_eq!(parts("rs", "0..10"), ["Number:0", "Number:10"]);
    }

    #[test]
    fn other_languages() {
        assert_eq!(
            parts("js", "const a = `x\ny` /* c */ + null"),
            ["Keyword:const", "String:`x\ny`", "Comment:/* c */", "Number:null"]
        );
        assert_eq!(
            parts("python", "@wraps\ndef go(): # hi\n  '''a\nb'''"),
            ["Name:@wraps", "Keyword:def", "Function:go", "Comment:# hi", "String:'''a\nb'''"]
        );
        assert_eq!(parts("json", "{\"a\": \"b\", \"c\": 1}")[..2], ["Name:\"a\"", "String:\"b\""]);
        assert_eq!(parts("sh", "echo ${#x} a#b # c"), ["Keyword:echo", "Name:$", "Comment:# c"]);
        assert_eq!(parts("yaml", "- a-b: yes # c"), ["Name:a-b", "Number:yes", "Comment:# c"]);
        assert_eq!(parts("toml", "[a.b]\nc = 1"), ["Type:[a.b]", "Name:c", "Number:1"]);
        assert_eq!(
            parts("css", "a.b { color: #fff; width: 5px }"),
            ["Keyword:a", "Type:.b", "Name:color", "Number:#fff", "Name:width", "Number:5px"]
        );
        assert_eq!(
            parts("powershell", "Get-Item $a -Force"),
            ["Function:Get-Item", "Name:$a"]
        );
        assert_eq!(parts("diff", "+a\n b\n-c"), ["Added:+a", "Removed:-c"]);
        assert!(parts("SQL", "select 1")[0].starts_with("Keyword"));
        assert!(parts("nonsense", "fn main").is_empty());
    }

    #[test]
    fn markup_holds_other_languages() {
        assert_eq!(
            parts("html", "<!-- c --><p class=\"a\">if</p><script>if (1)</script>"),
            [
                "Comment:<!-- c -->", "Keyword:p", "Name:class", "String:\"a\"", "Keyword:p",
                "Keyword:script", "Keyword:if", "Number:1", "Keyword:script"
            ]
        );
    }

    /// Half-typed code is the normal case while editing.
    #[test]
    fn any_text_gives_ordered_parts() {
        let bits = [
            "\"", "'", "`", "\\", "/*", "*/", "//", "#", "<", ">", "</", "<!--", "-->", "script",
            "{", "}", "(", ")", "é", "日", "\n", " ", "a", "Bc", "1", ".", "$", "@", "-", ":", "=",
            "[", "]", "\"\"\"", "<#", "#>", "--[[", "e+", "+",
        ];
        let names = LANGUAGES.iter().map(|l| l.names[0]).chain(["html", "diff"]);
        let mut seed = 3u64;
        for name in names {
            for _ in 0..1_500 {
                let mut text = String::new();
                for _ in 0..14 {
                    seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
                    text.push_str(bits[(seed >> 33) as usize % bits.len()]);
                }
                let mut at = 0;
                for (range, _) in highlight(name, &text) {
                    assert!(range.start >= at && range.end > range.start, "{name}: {text:?}");
                    assert!(text.get(range.clone()).is_some(), "{name}: {text:?}");
                    at = range.end;
                }
            }
        }
    }
}
