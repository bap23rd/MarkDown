//! Searching the document's source text.

use std::ops::Range;

/// Every match, in order, without overlaps.
pub fn matches(text: &str, query: &str, match_case: bool) -> Vec<Range<usize>> {
    if query.is_empty() {
        return vec![];
    }
    if match_case {
        return text.match_indices(query).map(|(i, m)| i..i + m.len()).collect();
    }
    let query: Vec<char> = query.chars().flat_map(char::to_lowercase).collect();
    let mut found = vec![];
    let mut past = 0;
    for (start, first) in text.char_indices() {
        let hit = first == query[0] || first.to_lowercase().next() == Some(query[0]);
        if hit
            && start >= past
            && let Some(length) = match_length(&text[start..], &query)
        {
            past = start + length;
            found.push(start..past);
        }
    }
    found
}

/// Bytes of `text` that equal the lower-case `query`. Lower case can be longer
/// than the original, so lengths have to be counted in the text itself.
fn match_length(text: &str, query: &[char]) -> Option<usize> {
    let mut wanted = query.iter();
    for (at, c) in text.char_indices() {
        if wanted.len() == 0 {
            return Some(at);
        }
        for lower in c.to_lowercase() {
            if wanted.next() != Some(&lower) {
                return None;
            }
        }
    }
    (wanted.len() == 0).then_some(text.len())
}

#[cfg(test)]
#[expect(clippy::single_range_in_vec_init)]
mod tests {
    use super::matches;

    #[test]
    fn finds_without_overlap() {
        assert_eq!(matches("aaaa", "aa", true), [0..2, 2..4]);
        assert_eq!(matches("One one ONE", "one", false), [0..3, 4..7, 8..11]);
        assert_eq!(matches("One one ONE", "one", true), [4..7]);
        assert_eq!(matches("ÉTÉ été", "été", false), [0..5, 6..11]);
        // This letter's lower case is two characters.
        assert_eq!(matches("İx", "x", false), [2..3]);
        assert!(matches("abc", "", false).is_empty());
        assert!(matches("ab", "abc", false).is_empty());
    }
}
