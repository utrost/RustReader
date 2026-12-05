pub mod crop;
pub mod margins;
pub mod quote;
pub mod search_result;
use crate::{Epub, Result};
use std::{io::Write, sync::Arc};

pub struct Section {
    pub label: String,
    pub text: Arc<str>,
}

impl Section {
    pub fn chapter(book: &Epub, index: usize) -> Result<Self> {
        let (_, title) = book
            .chapters
            .get(index)
            .ok_or("Chapter is outside this EPUB")?;
        Ok(Self {
            label: format!("Chapter {} · {title}", index + 1),
            text: {
                let chapter = book.read_chapter(index, false)?;
                if chapter.image_only {
                    "".into()
                } else {
                    chapter.text.into()
                }
            },
        })
    }

    pub fn page(index: usize, text: Arc<str>) -> Self {
        Self {
            label: format!("Page {}", index + 1),
            text,
        }
    }
}

/// Write one section at a time. Page numbers in the user interface are one-based and inclusive.
pub fn write_range(
    first: usize,
    last: usize,
    count: usize,
    out: &mut impl Write,
    mut section: impl FnMut(usize) -> Result<Section>,
) -> Result<()> {
    if first == 0 || last < first || last > count {
        return Err(format!(
            "Enter a range from 1 through {count} in reading order."
        ));
    }
    for number in first..=last {
        let section = section(number - 1)?;
        if number != first {
            writeln!(out).map_err(|e| e.to_string())?;
        }
        let text = if section.text.trim().is_empty() {
            "[No embedded text in this section]"
        } else {
            &section.text
        };
        writeln!(out, "{}\n{text}", section.label).map_err(|e| e.to_string())?;
    }
    Ok(())
}

/// Include the spine chapter and a more specific section or page when the book provides one.
fn chapter_reference(number: usize, title: &str, detail: &str) -> String {
    let chapter = format!("Chapter {number}");
    let title = title.trim();
    let mut label = if title.is_empty() || title == chapter {
        chapter.clone()
    } else {
        format!("{chapter} · {title}")
    };
    let detail = [title, chapter.as_str()]
        .into_iter()
        .find_map(|heading| detail.strip_prefix(heading)?.strip_prefix(" · "))
        .unwrap_or(detail);
    if !detail.is_empty() {
        label.push_str(" · ");
        label.push_str(detail);
    }
    label
}

/// A selectable excerpt keeps location changes as UTF-8 byte offsets into the combined text.
#[derive(Default)]
pub struct Passage {
    pub text: String,
    pub anchors: Vec<(usize, String)>,
    pub bibliography: String,
    pub skipped: Vec<String>,
}
impl Passage {
    pub fn finish(self) -> Result<Self> {
        if self.anchors.is_empty() {
            return Err("This range has no selectable text.".into());
        }
        Ok(self)
    }
    fn append(&mut self, text: &str) -> Result<usize> {
        if self.text.len().saturating_add(text.len()).saturating_add(1) > 1024 * 1024 {
            return Err(
                "Choose a shorter selection. Save text can export the complete range.".into(),
            );
        }
        if !self.text.is_empty() {
            self.text.push('\n');
        }
        let base = self.text.len();
        self.text.push_str(text);
        Ok(base)
    }
    pub fn push_page(&mut self, text: &str, location: String) -> Result<()> {
        if text.trim().is_empty() {
            self.skipped.push(location);
            return Ok(());
        }
        let start = self.append(text)?;
        self.anchors.push((start, location));
        Ok(())
    }
    pub fn push_chapter(&mut self, book: &Epub, index: usize) -> Result<()> {
        let chapter = book.read_chapter(index, false)?;
        let (_, title) = book
            .chapters
            .get(index)
            .ok_or("Chapter is outside this EPUB")?;
        if chapter.image_only || chapter.text.trim().is_empty() {
            self.skipped.push(chapter_reference(index + 1, title, ""));
            return Ok(());
        }
        let base = self.append(&chapter.text)?;
        let mut offsets = vec![0];
        let paragraphs: Vec<_> = chapter
            .text
            .match_indices("\n\n")
            .map(|(i, _)| i + 2)
            .collect();
        offsets.extend(&paragraphs);
        offsets.extend(
            chapter
                .locations
                .pages
                .iter()
                .chain(&chapter.locations.sections)
                .map(|p| p.0),
        );
        offsets.sort_unstable();
        offsets.dedup();
        for offset in offsets.into_iter().filter(|o| *o < chapter.text.len()) {
            let paragraph = 1 + paragraphs.partition_point(|p| *p <= offset);
            let detail = chapter
                .locations
                .location(offset, offset + 1, None, paragraph);
            let label = chapter_reference(index + 1, title, &detail);
            if self.anchors.last().is_none_or(|(_, last)| last != &label) {
                self.anchors.push((base + offset, label));
            }
        }
        Ok(())
    }
    pub fn reference(&self, range: std::ops::Range<usize>) -> Option<String> {
        let selected = self.text.get(range.clone())?;
        let trim = selected.trim();
        if trim.is_empty() {
            return None;
        }
        let first = range.start + selected.len() - selected.trim_start().len();
        let last = first + trim.len() - 1;
        let at = |offset| {
            self.anchors
                .partition_point(|(n, _)| *n <= offset)
                .checked_sub(1)
                .map(|i| self.anchors[i].1.as_str())
        };
        let (a, b) = (at(first)?, at(last)?);
        Some(if a == b {
            format!("{} · {a}", self.bibliography)
        } else {
            format!("{} · {a} – {b}", self.bibliography)
        })
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn chapter_references_use_each_heading_once_and_distinguish_subsections() {
        assert_eq!(
            chapter_reference(1, "The garden", "The garden · p. iv"),
            "Chapter 1 · The garden · p. iv"
        );
        assert_eq!(
            chapter_reference(2, "Chapter 2", "Chapter 2 · para. 3"),
            "Chapter 2 · para. 3"
        );
        assert_eq!(
            chapter_reference(1, "Field", "Field notes · p. 6"),
            "Chapter 1 · Field · Field notes · p. 6"
        );
        assert_eq!(chapter_reference(3, "", ""), "Chapter 3");
    }

    #[test]
    fn blank_sections_are_reported_without_entering_the_quotation() {
        let mut p = Passage::default();
        p.push_page(" ", "p. 1".into()).unwrap();
        assert!(p.finish().is_err());
        let mut p = Passage::default();
        p.push_page("First", "p. 1".into()).unwrap();
        p.push_page("", "p. 2".into()).unwrap();
        p.push_page("Last", "p. 3".into()).unwrap();
        let p = p.finish().unwrap();
        assert_eq!(p.skipped, ["p. 2"]);
        assert_eq!(p.text, "First\nLast");
        assert_eq!(p.anchors[1].0, "First\n".len());
    }

    #[test]
    fn copied_range_uses_only_selected_pages() {
        let mut p = Passage {
            bibliography: "Author · Book".into(),
            ..Default::default()
        };
        for (page, text) in ["First.", "Grüne Bäume", "blühen.", "After."]
            .iter()
            .enumerate()
        {
            p.push_page(text, format!("p. {}", page + 1)).unwrap();
        }
        let a = p.text.find("Bäume").unwrap();
        let b = p.text.find("After").unwrap();
        assert_eq!(p.reference(a..b).unwrap(), "Author · Book · p. 2 – p. 3");
        assert_eq!(
            p.reference(a..a + "Bäume".len() + 1).unwrap(),
            "Author · Book · p. 2"
        );
        assert!(p.reference(a + 2..a + 3).is_none());
    }
}
