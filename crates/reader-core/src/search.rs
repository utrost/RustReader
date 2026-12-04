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

/// Keep each result one line tall without changing where the underlying match starts.
pub fn excerpt(text: &str, range: Range<usize>) -> (String, Range<usize>) {
    let before = &text[..range.start];
    let left = before.char_indices().rev().nth(9).map_or(0, |(i, _)| i);
    let mut snippet = String::new();
    let mut push = |s: &str, limit: usize| {
        for ch in s.chars().take(limit) {
            if ch.is_whitespace() {
                if !snippet.ends_with(' ') {
                    snippet.push(' ');
                }
            } else if !matches!(ch, '\u{ad}' | '\x02') {
                snippet.push(
                    if ch.is_control() || matches!(ch, '\u{ffff}' | '\u{fffe}') {
                        char::REPLACEMENT_CHARACTER
                    } else {
                        ch
                    },
                );
            }
        }
        snippet.len()
    };
    let start = push(&before[left..], 10);
    let end = push(&text[range.clone()], 65);
    push(&text[range.end..], 45);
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
    fn regex_uses_source_text_boundaries_and_skips_empty_matches() {
        let text = "Öl.\r\nÖl2";
        assert_eq!(matches(r"(?m)^öl\d?", true, text), ["Öl", "Öl2"]);
        assert_eq!(matches(r"(?s)öl.*2", true, text), [text]);
        assert!(matches(r"^|$", true, text).is_empty());
        assert!(SearchQuery::new("[", true).is_err());
    }
}
