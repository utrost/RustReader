//! Search a single section without changing the offsets used by the reader.
use crate::search_text::SearchText;
use regex::{Regex, RegexBuilder};
use std::ops::Range;

const MAX_QUERY: usize = 8192;

/// Convert a book selection into an editable, literal single-line Find query.
pub fn selected_phrase(text: &str) -> crate::Result<String> {
    if text.len() > MAX_QUERY {
        return Err("Select a shorter phrase (up to 8 KiB) to search.".into());
    }
    let source = SearchText::literal(text, false);
    let query = source
        .as_str()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    if query.is_empty() {
        return Err("Select a word or phrase to search.".into());
    }
    Ok(query)
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Options {
    pub regex: bool,
    pub match_case: bool,
    pub whole_words: bool,
}

#[derive(Clone)]
pub struct SearchQuery {
    pattern: Regex,
    options: Options,
    keep_hyphens: bool,
    edge_chars: usize,
    phrase: bool,
}

impl SearchQuery {
    pub fn new(input: &str, regex_mode: bool) -> crate::Result<Self> {
        Self::with_options(
            input,
            Options {
                regex: regex_mode,
                ..Default::default()
            },
        )
    }

    pub fn with_options(input: &str, options: Options) -> crate::Result<Self> {
        if input.len() > MAX_QUERY {
            return Err("Search text exceeds 8 KiB".into());
        }
        let keep_hyphens = !options.regex && input.contains(['-', '‐', '\u{ad}', '\x02']);
        let mut literal = String::new();
        let pattern = if options.regex {
            input
        } else {
            let mut last = ' ';
            for ch in input.trim().chars() {
                if ch.is_whitespace() {
                    if !last.is_whitespace() {
                        literal.push_str(r"\s+");
                    }
                } else {
                    if keep_hyphens && ch.is_alphabetic() && last.is_alphabetic() {
                        literal.push_str(r"\x02?");
                    }
                    if matches!(ch, '-' | '‐' | '\u{ad}' | '\x02') {
                        literal.push_str(r"[-‐\x02\u{ad}]");
                    } else {
                        literal.push_str(&regex::escape(&ch.to_string()));
                    }
                }
                last = ch;
            }
            &literal
        };
        let build = |pattern: &str| {
            RegexBuilder::new(pattern)
                .case_insensitive(!options.match_case)
                .crlf(true)
                .size_limit(4 << 20)
                .build()
                .map_err(|e| e.to_string())
        };
        let pattern = if options.whole_words {
            // Half boundaries also surround terms with punctuation, e.g. C++.
            let bounded = |p: &str| format!(r"\b{{start-half}}(?:{p})\b{{end-half}}");
            match build(&bounded(pattern)) {
                Ok(re) => re,
                Err(_) if options.regex => {
                    // Report errors against the user's expression. A valid expression with
                    // a trailing verbose-mode comment needs a newline before the closing group.
                    build(pattern)?;
                    build(&bounded(&format!("{pattern}\n")))?
                }
                Err(e) => return Err(e),
            }
        } else {
            build(pattern)?
        };
        Ok(Self {
            pattern,
            options,
            keep_hyphens,
            edge_chars: input.chars().count() + 2,
            phrase: input.trim().contains(char::is_whitespace),
        })
    }

    pub fn ranges<'a>(
        &'a self,
        text: &'a str,
        from: usize,
    ) -> impl Iterator<Item = Range<usize>> + 'a {
        let view = if self.options.regex {
            SearchText::raw(text)
        } else {
            SearchText::literal(text, self.keep_hyphens)
        };
        let mut cursor = view.cursor(from);
        std::iter::from_fn(move || {
            let searchable = view.as_str();
            while cursor <= searchable.len() {
                let found = self.pattern.find_at(searchable, cursor)?;
                if !found.is_empty()
                    && !(self.options.whole_words && view.splits_joined_word(&found.range()))
                {
                    cursor = found.end();
                    return Some(view.original(found.range()));
                }
                // Retry after this start for an empty match or a partial word.
                cursor = found.start() + searchable[found.start()..].chars().next()?.len_utf8();
            }
            None
        })
    }

    pub fn may_cross(&self, left: &str) -> bool {
        !self.options.regex
            && (self.phrase || left.trim_end().ends_with(['-', '‐', '\u{ad}', '\x02']))
    }

    /// Keep a full word of context at each match boundary and count only significant
    /// characters so a long run of PDF whitespace cannot truncate a phrase.
    pub fn across(&self, left: &str, right: &str) -> Option<(Range<usize>, Range<usize>)> {
        if !self.may_cross(left) || right.trim().is_empty() {
            return None;
        }
        let significant = |(_, c): &(usize, char)| {
            !c.is_whitespace() && !matches!(c, '-' | '‐' | '\u{ad}' | '\x02')
        };
        let start = left
            .char_indices()
            .rev()
            .filter(significant)
            .nth(self.edge_chars)
            .map_or(0, |(i, _)| i);
        let end = right
            .char_indices()
            .filter(significant)
            .nth(self.edge_chars)
            .map_or(right.len(), |(i, c)| i + c.len_utf8());
        let joined = format!("{}\n{}", &left[start..], &right[..end]);
        let boundary = left.len() - start;
        let mut cursor = 0;
        while let Some(found) = self.ranges(&joined, cursor).next() {
            if found.start >= boundary {
                return None;
            }
            if found.end > boundary + 1 {
                return Some((start + found.start..left.len(), 0..found.end - boundary - 1));
            }
            cursor = found.start + joined[found.start..].chars().next()?.len_utf8();
        }
        None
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
    fn selected_phrases_find_the_source_across_wrapped_words_and_punctuation() {
        let source = "Das Wörter-\r\nbuch für C++\n und e-books.";
        let query = selected_phrase(source).unwrap();
        assert_eq!(query, "Das Wörterbuch für C++ und e-books.");
        assert_eq!(
            SearchQuery::new(&query, false)
                .unwrap()
                .ranges(source, 0)
                .next(),
            Some(0..source.len())
        );
        assert!(selected_phrase(" \n ").is_err());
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
    fn word_and_case_options_respect_german_compounds_and_source_boundaries() {
        let run = |q: &str, text: &str, options: Options| {
            SearchQuery::with_options(q, options)
                .unwrap()
                .ranges(text, 0)
                .map(|r| text[r].to_owned())
                .collect::<Vec<_>>()
        };
        let mut options = Options {
            whole_words: true,
            ..Default::default()
        };
        let text = "Öl. öl Ölfeld Rapsöl Sommer-\r\nzeit Zeit; zEiT";
        assert_eq!(run("Öl", text, options), ["Öl", "öl"]);
        options.match_case = true;
        assert_eq!(run("Öl", text, options), ["Öl"]);
        assert!(run("Sommer", text, options).is_empty());
        assert_eq!(run("Zeit", text, options), ["Zeit"]);
        assert_eq!(run("Sommerzeit", text, options), ["Sommer-\r\nzeit"]);
        assert_eq!(run("C++", "C++17 C++ Xc++", options), ["C++"]);
        options.regex = true;
        assert_eq!(
            run(r"(?i)ö(?:l|fen)", "Öl Öfen ölig", options),
            ["Öl", "Öfen"]
        );
        assert_eq!(
            run(r"(?x) Öl \s+ Feld # two words", "Öl Feld", options),
            ["Öl Feld"]
        );
        assert_eq!(run("Ö|Öl", "Öl", options), ["Öl"]);
    }

    #[test]
    fn hyphenated_queries_map_glyphs_whitespace_and_resume_after_each_hit() {
        for marker in ["-\n", "‐ \r\n  ", "\u{ad}", "\x02\n"] {
            let text = format!("🌱 Som{marker}mer E{marker}Mail; E-Mail E‐Mail");
            let query = SearchQuery::new("Sommer E-Mail", false).unwrap();
            let found = query.ranges(&text, 0).next().unwrap();
            assert_eq!(&text[found], format!("Som{marker}mer E{marker}Mail"));
            let query = SearchQuery::new("E-Mail", false).unwrap();
            let hits = query.ranges(&text, 0).collect::<Vec<_>>();
            assert_eq!(hits.len(), 3);
            assert_eq!(
                query.ranges(&text, hits[0].end).next(),
                Some(hits[1].clone())
            );
            let end = SearchQuery::new("E-", false)
                .unwrap()
                .ranges(&text, 0)
                .next()
                .unwrap();
            assert_eq!(&text[end], format!("E{}", marker.chars().next().unwrap()));
            let options = Options {
                whole_words: true,
                ..Default::default()
            };
            let text = format!("Vor{marker}E-Mail E-Mail{marker}Adresse E-Mail");
            let hits = SearchQuery::with_options("E-Mail", options)
                .unwrap()
                .ranges(&text, 0)
                .collect::<Vec<_>>();
            assert_eq!(hits, [text.len() - 6..text.len()]);
        }
        let text = "123-\nDruck";
        assert_eq!(matches("123-Druck", false, text), [text]);
    }

    #[test]
    fn pasted_paragraphs_can_be_found_across_discretionary_hyphens() {
        let query = "Geschichten aus dem Garten ".repeat(110);
        let source = query.replace("Geschichten", "Geschich-\nten");
        let matches = SearchQuery::new(&query, false)
            .unwrap()
            .ranges(&source, 0)
            .collect::<Vec<_>>();
        assert_eq!(matches, [0..source.trim_end().len()]);
        assert!(SearchQuery::new(&"a".repeat(8193), false).is_err());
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

#[cfg(test)]
mod boundary_tests {
    use super::*;
    #[test]
    fn finds_original_fragments_across_adjacent_sections() {
        let query = SearchQuery::new("software development life cycle", false).unwrap();
        let a = "A software develop-\nment";
        let b = "\r\nlife cycle ends.";
        let (first, next) = query.across(a, b).unwrap();
        assert_eq!(&a[first], "software develop-\nment");
        assert_eq!(&b[next], "\r\nlife cycle");
        assert!(SearchQuery::new("Wörterbuch", false)
            .unwrap()
            .across("Das Wörter-", "buch")
            .is_some());
        assert!(SearchQuery::new("life.*cycle", true)
            .unwrap()
            .across("life", "cycle")
            .is_none());
        assert!(query
            .across("software development life cycle", "end")
            .is_none());
    }
}
