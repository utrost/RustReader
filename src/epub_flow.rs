//! Text offsets in book files remain authoritative. Only the layout copy has image rows.
use reader_core::{Chapter, Span, TextStyle};
use std::ops::Range;

const SLOT: &str = "\n~\n";

#[derive(Default)]
pub struct Flow {
    layout: Option<Chapter>,
    slots: Vec<usize>,
}
impl Flow {
    pub fn new(book: &Chapter) -> Self {
        if book.image_only || book.figures.is_empty() {
            return Self::default();
        }
        let mut layout = Chapter::default();
        let mut slots = Vec::new();
        let mut from = 0;
        for figure in &book.figures {
            append(&mut layout, book, from..figure.offset);
            let start = layout.text.len();
            slots.push(start);
            layout.text.push_str(SLOT);
            layout.spans.push(Span {
                start: start + 1,
                end: start + 2,
                style: TextStyle {
                    illustration: true,
                    ..Default::default()
                },
            });
            from = figure.offset;
        }
        append(&mut layout, book, from..book.text.len());
        let mut flow = Self {
            layout: None,
            slots,
        };
        layout.headings = book
            .headings
            .iter()
            .map(|&(a, b)| (flow.after(a), flow.before(b)))
            .collect();
        flow.layout = Some(layout);
        flow
    }
    pub fn chapter<'a>(&'a self, original: &'a Chapter) -> &'a Chapter {
        self.layout.as_ref().unwrap_or(original)
    }
    fn count(&self, source: usize, inclusive: bool) -> usize {
        let mut l = 0;
        let mut r = self.slots.len();
        while l < r {
            let m = l + (r - l) / 2;
            let at = self.slots[m] - SLOT.len() * m;
            if at < source || inclusive && at == source {
                l = m + 1;
            } else {
                r = m;
            }
        }
        l
    }
    pub fn before(&self, source: usize) -> usize {
        source + self.count(source, false) * SLOT.len()
    }
    pub fn after(&self, source: usize) -> usize {
        source + self.count(source, true) * SLOT.len()
    }
    pub fn source(&self, at: usize) -> (usize, Option<usize>) {
        let count = self.slots.partition_point(|&s| s + SLOT.len() <= at);
        if let Some(&start) = self.slots.get(count).filter(|&&s| s <= at) {
            (start - count * SLOT.len(), Some(count))
        } else {
            (at - count * SLOT.len(), None)
        }
    }
    pub fn marker(&self, index: usize) -> Option<usize> {
        self.slots.get(index).map(|p| p + 1)
    }
    pub fn visible(&self, start: usize, end: usize) -> Range<usize> {
        self.slots.partition_point(|s| s + 1 < start)..self.slots.partition_point(|s| s + 1 < end)
    }
}
fn append(layout: &mut Chapter, book: &Chapter, range: Range<usize>) {
    let shift = layout.text.len() - range.start;
    for s in crate::passage::spans(book, range.clone()) {
        let a = s.start.max(range.start);
        let b = s.end.min(range.end);
        if a < b {
            layout.spans.push(Span {
                start: a + shift,
                end: b + shift,
                style: s.style,
            });
        }
    }
    layout.text.push_str(&book.text[range]);
}
pub fn image_height(width: f32, height: f32) -> f32 {
    (height * 0.32).min(width * 0.60).max(1.)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn text_bookmarks_and_adjacent_illustrations_round_trip_through_pagination() {
        let mut book = Chapter::from_legacy(vec!["Grün 🦋 am Ufer.".into()]);
        let start = book.text.find("am").unwrap();
        for at in [0, start, start, start, start, start, book.text.len()] {
            book.figures.push(reader_core::Figure {
                offset: at,
                label: String::new(),
                path: String::new(),
            });
        }
        let flow = Flow::new(&book);
        for (at, _) in book.text.char_indices() {
            assert_eq!(flow.source(flow.after(at)), (at, None));
        }
        for (i, f) in book.figures.iter().enumerate() {
            assert_eq!(flow.source(flow.marker(i).unwrap()), (f.offset, Some(i)));
        }
        let ctx = eframe::egui::Context::default();
        let _ = ctx.run(Default::default(), |ctx| {
            let mut pages = crate::pagination::Pages::default();
            let display = flow.chapter(&book);
            let font = eframe::egui::FontId::proportional(17.);
            let size = eframe::egui::vec2(260., 170.);
            pages.locate(ctx, display, &font, size, 1., display.text.len());
            assert!(pages.starts.len() > 3);
            for (page, &at) in pages
                .starts
                .clone()
                .iter()
                .enumerate()
                .take_while(|(_, p)| **p < display.text.len())
            {
                let (offset, fig) = flow.source(at);
                let anchor = fig
                    .and_then(|i| flow.marker(i))
                    .unwrap_or_else(|| flow.after(offset));
                assert_eq!(
                    pages.locate(ctx, display, &font, size, 1., anchor),
                    page,
                    "{at} {anchor}"
                );
            }
        });
    }
}
