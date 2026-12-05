//! Search a single section without changing its text or the offsets used by the reader.
use regex::{Regex, RegexBuilder};
use std::ops::Range;

#[derive(Clone)]
pub struct SearchQuery {
    pattern: Regex,
    wrapped: Option<Regex>,
}

impl SearchQuery {
    pub fn new(input: &str, regex_mode: bool) -> crate::Result<Self> {
        if input.len() > 8192 {
            return Err("Search text exceeds 8 KiB".into());
        }
        let compile = |s: &str| {
            RegexBuilder::new(s)
                .case_insensitive(true)
                .crlf(true)
                .size_limit(4 << 20)
                .build()
                .map_err(|e| e.to_string())
        };
        if regex_mode {
            return Ok(Self {
                pattern: compile(input)?,
                wrapped: None,
            });
        }
        let mut plain = String::new();
        let mut wrapped = String::new();
        let mut previous = ' ';
        // PDFium may encode a discretionary hyphen as U+0002 in extracted text.
        const BREAK: &str = r"[^\S\r\n]*(?:\r\n|[\r\n])\s*";
        let join = format!(r"(?:[\u{{ad}}\x02](?:{BREAK})?|[-‐]{BREAK})?");
        let after_hyphen = format!("(?:{BREAK})?");
        for ch in input.trim().chars() {
            if ch.is_whitespace() {
                if !previous.is_whitespace() {
                    plain.push_str(r"\s+");
                    wrapped.push_str(r"\s+");
                }
            } else {
                if previous.is_alphabetic() && ch.is_alphabetic() {
                    wrapped.push_str(&join);
                } else if matches!(previous, '-' | '‐') && ch.is_alphabetic() {
                    wrapped.push_str(&after_hyphen);
                }
                let literal = regex::escape(&ch.to_string());
                plain.push_str(&literal);
                if matches!(ch, '-' | '‐') {
                    wrapped.push_str(r"[-‐\u{ad}\x02]");
                } else {
                    wrapped.push_str(&literal);
                }
            }
            previous = ch;
        }
        Ok(Self {
            pattern: compile(&plain)?,
            wrapped: if wrapped != plain {
                Some(compile(&wrapped)?)
            } else {
                None
            },
        })
    }

    pub fn ranges<'a>(
        &'a self,
        text: &'a str,
        from: usize,
    ) -> impl Iterator<Item = Range<usize>> + 'a {
        let mut cursor = from;
        let regex = self
            .wrapped
            .as_ref()
            .filter(|_| {
                text.contains(['\u{ad}', '\x02'])
                    || (text.contains(['-', '‐']) && text.contains(['\r', '\n']))
            })
            .unwrap_or(&self.pattern);
        std::iter::from_fn(move || {
            while cursor <= text.len() {
                let found = regex.find_at(text, cursor)?;
                if !found.is_empty() {
                    cursor = found.end();
                    return Some(found.range());
                }
                // An insertion point has no text to display or highlight.
                cursor = found.end() + text[found.end()..].chars().next()?.len_utf8();
            }
            None
        })
    }

    pub fn occurrence(
        &self,
        text: &str,
        first: Range<usize>,
        number: usize,
    ) -> Option<Range<usize>> {
        if number == 0 {
            Some(first)
        } else {
            self.ranges(text, first.end).nth(number - 1)
        }
    }
}

/// Make a short excerpt on word boundaries. Match offsets always refer to the unmodified source.
pub fn excerpt(text: &str, range: Range<usize>) -> (String, Range<usize>) {
    fn append(out: &mut String, s: &str) {
        for ch in s.chars() {
            if ch.is_whitespace() {
                if !out.is_empty() && !out.ends_with(' ') {
                    out.push(' ');
                }
            } else if !matches!(ch, '\u{ad}' | '\x02') {
                out.push(
                    if ch.is_control() || matches!(ch, '\u{ffff}' | '\u{fffe}') {
                        char::REPLACEMENT_CHARACTER
                    } else {
                        ch
                    },
                );
            }
        }
    }
    let before = &text[..range.start];
    let left = before.char_indices().rev().nth(23).map_or(0, |(i, _)| i);
    let mut prefix = &before[left..];
    let mut clipped = left > 0;
    if let Some((_, line)) = prefix.rsplit_once(['\n', '\r']) {
        clipped = false;
        prefix = line;
    } else if left > 0 && !before[..left].ends_with(char::is_whitespace) {
        if let Some(space) = prefix.find(char::is_whitespace) {
            prefix = prefix[space..].trim_start();
        }
    }
    let mut snippet = String::new();
    if clipped && !prefix.trim().is_empty() {
        snippet.push('…');
    }
    append(&mut snippet, prefix);
    let start = snippet.len();
    let matched = &text[range.clone()];
    let stop = matched
        .char_indices()
        .nth(65)
        .map_or(matched.len(), |(n, _)| n);
    append(&mut snippet, &matched[..stop]);
    if stop < matched.len() {
        snippet.push('…');
    }
    let end = snippet.len();
    let after = &text[range.end..];
    let right = after.char_indices().nth(58).map_or(after.len(), |(n, _)| n);
    let tail = &after[..right];
    if let Some((line, _)) = tail.split_once(['\r', '\n']) {
        append(&mut snippet, line);
    } else if right < after.len() {
        let until = tail
            .rfind(char::is_whitespace)
            .filter(|n| *n > 0)
            .unwrap_or(right);
        append(&mut snippet, &tail[..until]);
        snippet.push('…');
    } else {
        append(&mut snippet, tail);
    }
    (snippet, start..end)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn matches<'a>(input: &str, regex: bool, text: &'a str) -> Vec<&'a str> {
        SearchQuery::new(input, regex)
            .unwrap()
            .ranges(text, 0)
            .map(|r| &text[r])
            .collect()
    }
    #[test]
    fn literal_phrases_and_broken_words_return_original_utf8_ranges() {
        assert_eq!(
            matches("grüne Äpfel", false, "GRÜNE\r\n  Äpfel"),
            ["GRÜNE\r\n  Äpfel"]
        );
        assert_eq!(
            matches(
                "Sommerzeit",
                false,
                "Sommer-\nzeit Sommer\u{ad}zeit Sommer-zeit"
            ),
            ["Sommer-\nzeit", "Sommer\u{ad}zeit"]
        );
        assert_eq!(matches("E-Mail", false, "E-\r\nMail"), ["E-\r\nMail"]);
        assert_eq!(matches("a.b", false, "acb a.b"), ["a.b"]);
    }
    #[test]
    fn snippet_keeps_match_boundaries_and_starts_at_a_complete_line_or_word() {
        let text = "An entirely different line of text.\nÜber die grünen\r\nÄpfel und Böden.";
        let range = SearchQuery::new("grünen Äpfel", false)
            .unwrap()
            .ranges(text, 0)
            .next()
            .unwrap();
        let (shown, matched) = excerpt(text, range);
        assert_eq!(shown, "Über die grünen Äpfel und Böden.");
        assert_eq!(&shown[matched], "grünen Äpfel");
        let text = "This is much more context than fits before the word Garten.";
        let start = text.find("Garten").unwrap();
        let (shown, matched) = excerpt(text, start..start + 6);
        assert!(shown.starts_with("…"));
        assert!(!shown.starts_with("…ts"));
        assert_eq!(&shown[matched], "Garten");
    }

    #[test]
    fn regex_uses_source_text_boundaries_and_skips_empty_matches() {
        let text = "Öl.\r\nÖl2";
        assert_eq!(matches(r"(?m)^öl\d?", true, text), ["Öl", "Öl2"]);
        assert_eq!(matches(r"(?s)öl.*2", true, text), [text]);
        assert!(matches(r"^|$", true, text).is_empty());
        assert!(SearchQuery::new("[", true).is_err());
    }
}
