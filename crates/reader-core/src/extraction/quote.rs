use crate::{Epub, Result};
use serde::{Deserialize, Serialize};
use std::ops::Range;

/// The source text is UTF-8 on desktop and UTF-16 in Android's text views.
#[derive(Clone, Copy)]
pub enum Offsets {
    Bytes,
    Utf16,
}

impl Offsets {
    fn length(self, text: &str) -> usize {
        match self {
            Self::Bytes => text.len(),
            Self::Utf16 => text.encode_utf16().count(),
        }
    }

    pub(super) fn byte(self, text: &str, position: usize) -> Result<usize> {
        if matches!(self, Self::Bytes) && text.is_char_boundary(position) {
            return Ok(position);
        }
        if matches!(self, Self::Utf16) {
            let mut used = 0;
            for (byte, ch) in text.char_indices() {
                if used == position {
                    return Ok(byte);
                }
                if used > position {
                    break;
                }
                used += ch.len_utf16();
            }
            if used == position {
                return Ok(text.len());
            }
        }
        Err("The selected word no longer matches this chapter.".into())
    }
}

#[derive(Clone)]
pub struct Endpoint {
    pub chapter: usize,
    pub words: Range<usize>,
}

/// A fragment's location within one spine item and within the saved quotation.
#[derive(Clone, Serialize, Deserialize)]
pub struct Fragment {
    pub spine: String,
    pub offset: usize,
    pub quote: Range<usize>,
}

#[derive(Serialize)]
pub struct Quotation {
    pub text: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub preview: Option<String>,
    pub location: String,
    pub fragments: Vec<Fragment>,
    pub skipped: Vec<String>,
}

impl Quotation {
    pub fn between(
        book: &Epub,
        a: Endpoint,
        b: Endpoint,
        units: Offsets,
        mut visit: impl FnMut(usize) -> Result<()>,
    ) -> Result<Self> {
        if a.words.is_empty() || b.words.is_empty() {
            return Err("Select a word at each end of the passage.".into());
        }
        let (first, last) = if (a.chapter, a.words.start) <= (b.chapter, b.words.start) {
            (a, b)
        } else {
            (b, a)
        };
        if last.chapter >= book.chapters.len() {
            return Err("A selected chapter is outside this EPUB.".into());
        }
        let mut quote = Self {
            text: String::new(),
            preview: None,
            location: String::new(),
            fragments: Vec::new(),
            skipped: Vec::new(),
        };
        let mut units_written = 0;
        let mut last_location = String::new();
        for index in first.chapter..=last.chapter {
            visit(index + 1)?;
            let chapter = book.read_chapter(index, false)?;
            let (spine, title) = &book.chapters[index];
            if chapter.image_only || chapter.text.trim().is_empty() {
                if index == first.chapter || index == last.chapter {
                    return Err(format!("Chapter {} has no selectable text.", index + 1));
                }
                quote
                    .skipped
                    .push(format!("Chapter {} · {title}", index + 1));
                continue;
            }
            let start = if index == first.chapter {
                units.byte(&chapter.text, first.words.start)?
            } else {
                0
            };
            let end = if index == last.chapter {
                let position = if index == first.chapter {
                    last.words.end.max(first.words.end)
                } else {
                    last.words.end
                };
                units.byte(&chapter.text, position)?
            } else {
                chapter.text.len()
            };
            let selected = chapter.text.get(start..end).ok_or("Invalid selection")?;
            if quote
                .text
                .len()
                .saturating_add(selected.len())
                .saturating_add(2)
                > 1024 * 1024
            {
                return Err(
                    "The passage exceeds 1 MiB. Use Save text to export a longer range.".into(),
                );
            }
            if !quote.text.is_empty() {
                quote.text.push_str("\n\n");
                units_written += 2;
            }
            let length = units.length(selected);
            quote.fragments.push(Fragment {
                spine: spine.clone(),
                offset: units.length(&chapter.text[..start]),
                quote: units_written..units_written + length,
            });
            units_written += length;
            quote.text.push_str(selected);
            let at = |byte: usize| {
                let para = 1 + chapter.text[..byte].matches("\n\n").count();
                let detail = chapter.locations.location(byte, byte + 1, None, para);
                let chapter_label = format!("Chapter {}", index + 1);
                if detail.starts_with(&chapter_label) || detail.starts_with(title) {
                    detail
                } else {
                    format!("{title} · {detail}")
                }
            };
            if quote.location.is_empty() {
                quote.location = at(start + selected.len() - selected.trim_start().len());
            }
            if index == last.chapter {
                let tail = selected.trim_end();
                last_location =
                    at(start + tail.char_indices().next_back().map_or(0, |(byte, _)| byte));
            }
        }
        if quote.text.trim().is_empty() {
            return Err("Select a passage containing text.".into());
        }
        if !last_location.is_empty() && last_location != quote.location {
            quote.location.push_str(" – ");
            quote.location.push_str(&last_location);
        }
        quote.preview = short_preview(&quote.text);
        Ok(quote)
    }
}

fn short_preview(text: &str) -> Option<String> {
    if text.len() <= 4000 {
        return None;
    }
    let (left, _) = text.char_indices().nth(3000)?;
    let (right, _) = text.char_indices().rev().nth(799)?;
    if left >= right {
        return None;
    }
    Some(format!("{}\n[…]\n{}", &text[..left], &text[right..]))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn ebook_endpoints_use_source_boundaries_in_both_offset_encodings() {
        let text = "a🌳Ö";
        assert_eq!(Offsets::Utf16.byte(text, 3).unwrap(), 5);
        assert!(Offsets::Utf16.byte(text, 2).is_err());
        assert_eq!(Offsets::Utf16.byte(text, 4).unwrap(), text.len());
        assert!(Offsets::Bytes.byte(text, 3).is_err());
        assert!(Offsets::Bytes.byte(text, 20).is_err());
    }

    #[test]
    fn short_preview_preserves_both_ends_and_unicode_boundaries() {
        assert!(super::short_preview("Short text").is_none());
        let text = format!("Start{} middle {}end", "😀".repeat(3000), "Ö".repeat(1000));
        let out = super::short_preview(&text).unwrap();
        assert!(out.starts_with("Start😀") && out.ends_with("Öend") && out.contains("\n[…]\n"));
        assert!(!out.contains("middle"));
        assert!(text.contains("middle"));
    }
}
