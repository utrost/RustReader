use std::{borrow::Cow, ops::Range};

/// One discretionary line break, recorded only when the searchable representation changes.
struct Join {
    source: Range<usize>,
    hyphen_end: usize,
    joined_word: bool,
    at: usize,
}

/// Literal searches can join physical line endings while returning original UTF-8 positions.
pub(super) struct SearchText<'a> {
    text: Cow<'a, str>,
    joins: Vec<Join>,
    keep_hyphens: bool,
}

impl<'a> SearchText<'a> {
    pub fn raw(source: &'a str) -> Self {
        Self {
            text: Cow::Borrowed(source),
            joins: Vec::new(),
            keep_hyphens: false,
        }
    }

    pub fn literal(source: &'a str, keep_hyphens: bool) -> Self {
        let mut joins = Vec::new();
        let mut buf = String::new();
        let mut previous = 0;
        for (start, hyphen) in source.match_indices(['-', '‐', '\u{ad}', '\x02']) {
            let joined_word = source[..start]
                .chars()
                .next_back()
                .is_some_and(char::is_alphabetic);
            if !keep_hyphens && !joined_word {
                continue;
            }
            let hyphen_end = start + hyphen.len();
            let rest = &source[hyphen_end..];
            let after_space = rest.trim_start();
            let whitespace = &rest[..rest.len() - after_space.len()];
            let discretionary = matches!(hyphen, "\u{ad}" | "\x02");
            if !(discretionary && whitespace.is_empty() || whitespace.contains(['\n', '\r']))
                || !after_space.starts_with(char::is_alphabetic)
            {
                continue;
            }
            if joins.is_empty() {
                buf.reserve(source.len());
            }
            buf.push_str(&source[previous..start]);
            // PDFium also uses U+0002 for a discretionary mark. An explicitly hyphenated
            // query can consume it. Ordinary hard hyphens remain distinct in the text.
            if keep_hyphens {
                buf.push('\x02');
            }
            previous = hyphen_end + whitespace.len();
            joins.push(Join {
                source: start..previous,
                hyphen_end,
                joined_word,
                at: buf.len(),
            });
        }
        if joins.is_empty() {
            return Self::raw(source);
        }
        buf.push_str(&source[previous..]);
        Self {
            text: Cow::Owned(buf),
            joins,
            keep_hyphens,
        }
    }

    pub fn as_str(&self) -> &str {
        &self.text
    }

    pub fn cursor(&self, source: usize) -> usize {
        let previous = self.joins.partition_point(|j| j.source.end <= source);
        if let Some(join) = self
            .joins
            .get(previous)
            .filter(|j| source >= j.source.start)
        {
            return join.at - usize::from(self.keep_hyphens && source == join.source.start);
        }
        let removed = previous
            .checked_sub(1)
            .map_or(0, |i| self.joins[i].source.end - self.joins[i].at);
        source - removed
    }

    fn source_edge(&self, position: usize, start: bool) -> usize {
        let n = self.joins.partition_point(|j| j.at <= position);
        let Some(j) = n.checked_sub(1).map(|i| &self.joins[i]) else {
            return position;
        };
        if position == j.at && !start {
            return if self.keep_hyphens {
                j.hyphen_end
            } else {
                j.source.start
            };
        }
        position + (j.source.end - j.at)
    }

    pub fn original(&self, found: Range<usize>) -> Range<usize> {
        self.source_edge(found.start, true)..self.source_edge(found.end, false)
    }

    pub fn splits_joined_word(&self, found: &Range<usize>) -> bool {
        self.keep_hyphens
            && ([found.start, found.end + 1].into_iter().any(|edge| {
                self.joins
                    .binary_search_by_key(&edge, |j| j.at)
                    .is_ok_and(|i| self.joins[i].joined_word)
            }))
    }
}
