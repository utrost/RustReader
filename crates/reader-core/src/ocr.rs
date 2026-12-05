use crate::{search_cache::SearchCache, Result};
use serde::{Deserialize, Serialize};
use std::{
    collections::VecDeque,
    ops::Range,
    sync::{
        atomic::{AtomicU64, Ordering},
        Arc, Mutex,
    },
};

#[derive(Serialize, Deserialize)]
struct Word {
    start: usize,
    end: usize,
    bounds: [f32; 4],
}

#[derive(Serialize, Deserialize)]
pub struct Page {
    pub text: String,
    pub language: String,
    words: Vec<Word>,
}

fn class(node: roxmltree::Node, value: &str) -> bool {
    node.attribute("class")
        .is_some_and(|attr| attr.split_ascii_whitespace().any(|c| c == value))
}
fn bbox(node: roxmltree::Node) -> Option<[f32; 4]> {
    let title = node.attribute("title")?;
    let field = title
        .split(';')
        .find_map(|s| s.trim().strip_prefix("bbox "))?;
    let mut nums = field.split_whitespace().map(str::parse::<f32>);
    let bounds = [
        nums.next()?.ok()?,
        nums.next()?.ok()?,
        nums.next()?.ok()?,
        nums.next()?.ok()?,
    ];
    (bounds.iter().all(|n| n.is_finite()) && bounds[2] > bounds[0] && bounds[3] > bounds[1])
        .then_some(bounds)
}
impl Page {
    pub fn from_hocr(input: &str, language: &str) -> Result<Self> {
        let doc = roxmltree::Document::parse_with_options(
            input,
            roxmltree::ParsingOptions {
                allow_dtd: true,
                ..Default::default()
            },
        )
        .map_err(|e| format!("Invalid OCR layout: {e}"))?;
        let root = doc
            .descendants()
            .find(|n| class(*n, "ocr_page"))
            .ok_or("OCR result has no page")?;
        let [left, top, right, bottom] = bbox(root).ok_or("OCR result has no page dimensions")?;
        let mut page = Self {
            text: String::new(),
            language: language.into(),
            words: Vec::new(),
        };
        let mut line_id = None;
        for node in root.descendants().filter(|n| class(*n, "ocrx_word")) {
            let Some([l, t, r, b]) = bbox(node) else {
                continue;
            };
            let text: String = node
                .descendants()
                .filter(|n| n.is_text())
                .filter_map(|n| n.text())
                .collect();
            let text = text.trim();
            if text.is_empty() {
                continue;
            }
            let line = node
                .ancestors()
                .find(|n| class(*n, "ocr_line") || class(*n, "ocr_header"))
                .map(|n| n.id());
            if !page.text.is_empty() {
                page.text.push(if line == line_id { ' ' } else { '\n' });
            }
            line_id = line;
            let start = page.text.len();
            page.text.push_str(text);
            page.words.push(Word {
                start,
                end: page.text.len(),
                bounds: [
                    (l - left) / (right - left),
                    (t - top) / (bottom - top),
                    (r - left) / (right - left),
                    (b - top) / (bottom - top),
                ]
                .map(|n| n.clamp(0., 1.)),
            });
        }
        if page.words.is_empty() {
            return Err("OCR found no words on this page.".into());
        }
        Ok(page)
    }
    pub fn bounds(&self, selected: Range<usize>) -> Vec<[f32; 4]> {
        self.words
            .iter()
            .filter(|w| w.start < selected.end && selected.start < w.end)
            .map(|w| w.bounds)
            .collect()
    }
    /// Select words in reading order. An omitted endpoint extends to the page edge.
    pub fn selected_words(
        &self,
        from: Option<[f32; 2]>,
        to: Option<[f32; 2]>,
    ) -> Option<(&str, Vec<[f32; 4]>)> {
        let hit = |[x, y]: [f32; 2]| {
            self.words.iter().position(|w| {
                let [l, t, r, b] = w.bounds;
                x >= l && x <= r && y >= t && y <= b
            })
        };
        let a = match from {
            Some(point) => hit(point)?,
            None => 0,
        };
        let b = match to {
            Some(point) => hit(point)?,
            None => self.words.len().checked_sub(1)?,
        };
        let words = self.words.get(a.min(b)..=a.max(b))?;
        let text = self.text.get(words.first()?.start..words.last()?.end)?;
        Some((text, words.iter().map(|w| w.bounds).collect()))
    }
    pub fn region(&self, [l, t, r, b]: [f32; 4]) -> String {
        let mut text = String::new();
        let mut end = 0;
        for w in &self.words {
            let [x, y, z, v] = w.bounds;
            if (x + z) * 0.5 < l || (x + z) * 0.5 > r || (y + v) * 0.5 < t || (y + v) * 0.5 > b {
                continue;
            }
            if !text.is_empty() {
                text.push(if self.text[end..w.start].contains('\n') {
                    '\n'
                } else {
                    ' '
                });
            }
            text.push_str(&self.text[w.start..w.end]);
            end = w.end;
        }
        text
    }
    fn valid(&self) -> bool {
        let mut end = 0;
        self.words.iter().all(|w| {
            let ok = w.start >= end
                && w.start < w.end
                && self.text.get(w.start..w.end).is_some()
                && w.bounds.iter().all(|n| (0.0..=1.0).contains(n));
            end = w.end;
            ok
        }) && !self.words.is_empty()
    }
}

/// Keep recently viewed pages in memory and persist recognized text with its word coordinates.
#[derive(Clone, Default)]
pub struct Pages {
    cache: Option<SearchCache>,
    recent: Arc<Mutex<VecDeque<(usize, Arc<Page>)>>>,
    revision: Arc<AtomicU64>,
}
impl Pages {
    pub fn new(cache: Option<&SearchCache>) -> Self {
        Self {
            cache: cache.map(SearchCache::for_ocr),
            ..Default::default()
        }
    }
    fn remember(&self, index: usize, page: Arc<Page>) {
        if let Ok(mut recent) = self.recent.lock() {
            recent.retain(|(n, _)| *n != index);
            recent.push_back((index, page));
            if recent.len() > 64 {
                recent.pop_front();
            }
        }
    }
    pub fn put(&self, index: usize, page: Page) {
        if let Some(cache) = &self.cache {
            if let Ok(json) = serde_json::to_string(&page) {
                cache.store(index, &json);
            }
        }
        self.remember(index, Arc::new(page));
        self.revision.fetch_add(1, Ordering::Release);
    }
    pub fn revision(&self) -> u64 {
        self.revision.load(Ordering::Acquire)
    }
    pub fn get(&self, index: usize) -> Option<Arc<Page>> {
        if let Some(p) = self
            .recent
            .lock()
            .ok()?
            .iter()
            .find(|(n, _)| *n == index)
            .map(|(_, p)| p.clone())
        {
            return Some(p);
        }
        let json = self.cache.as_ref()?.read(index)?;
        let page: Page = serde_json::from_str(&json).ok()?;
        if !page.valid() {
            return None;
        }
        let page = Arc::new(page);
        self.remember(index, page.clone());
        Some(page)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn word_coordinates_and_utf8_offsets_survive_reopening() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("book.pdf");
        std::fs::write(&path, "fixture").unwrap();
        let cache = SearchCache::open(&path, dir.path()).unwrap();
        let pages = Pages::new(Some(&cache));
        let html = r#"<div class="ocr_page" title="image 'p'; bbox 0 0 400 200">
            <span class="ocr_line"><span class="ocrx_word" title="bbox 10 5 80 20"><strong>Grüne</strong></span>
            <span class="ocrx_word" title="bbox 100 5 160 20">Bäume</span></span>
            <span class="ocr_line"><span class="ocrx_word" title="bbox 10 150 100 170">blühen.</span></span></div>"#;
        pages.put(3, Page::from_hocr(html, "deu").unwrap());
        let reopened = Pages::new(Some(&cache));
        let page = reopened.get(3).unwrap();
        assert_eq!(page.text, "Grüne Bäume\nblühen.");
        let index = page.text.find("Bäume").unwrap();
        assert_eq!(
            page.bounds(index..index + "Bäume".len()),
            vec![[0.25, 0.025, 0.4, 0.1]]
        );
        assert_eq!(page.region([0., 0., 0.22, 1.]), "Grüne\nblühen.");
        std::fs::write(&path, "revision two").unwrap();
        assert!(Pages::new(SearchCache::open(&path, dir.path()).as_ref())
            .get(3)
            .is_none());
    }
}
