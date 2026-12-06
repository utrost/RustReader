use eframe::egui::{self, Color32, Context, FontId};

use serde::{Deserialize, Serialize};
use std::cell::OnceCell;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::sync::OnceLock;

#[derive(Copy, Clone, PartialEq, Serialize, Deserialize)]
struct Geometry {
    viewport: [f32; 4],
    spacing: f32,
    sans: bool,
}
const MAX_SAVED_STARTS: usize = 8192;
static FONTS: OnceLock<u64> = OnceLock::new();

pub fn register_fonts(fonts: &egui::FontDefinitions) {
    FONTS.get_or_init(|| {
        let mut hash = DefaultHasher::new();
        for (name, data) in &fonts.font_data {
            name.hash(&mut hash);
            data.font.hash(&mut hash);
            data.index.hash(&mut hash);
        }
        hash.finish()
    });
}

#[derive(Clone, Serialize, Deserialize)]
pub struct SavedPages {
    #[serde(default, deserialize_with = "read_geometry")]
    geometry: Option<Geometry>,
    signature: u64,
    starts: Vec<usize>,
}

// A stale or damaged pagination hint must never discard the authoritative passage.
pub fn read_hint<'de, D: serde::Deserializer<'de>>(
    input: D,
) -> Result<Option<SavedPages>, D::Error> {
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum Hint {
        Pages(SavedPages),
        Invalid(serde::de::IgnoredAny),
    }
    Ok(match Option::<Hint>::deserialize(input)? {
        Some(Hint::Pages(pages)) => Some(pages),
        _ => None,
    })
}

fn read_geometry<'de, D: serde::Deserializer<'de>>(input: D) -> Result<Option<Geometry>, D::Error> {
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum Stored {
        Current(Geometry),
        Legacy([f32; 4]),
    }
    Ok(Some(match Stored::deserialize(input)? {
        Stored::Current(value) => value,
        Stored::Legacy(viewport) => Geometry {
            viewport,
            spacing: 1.,
            sans: false,
        },
    }))
}

// Keep the previous viewport as well: closing a side panel often restores it.
#[derive(Default)]
pub struct Pages {
    pub starts: Vec<usize>,
    geometry: Option<Geometry>,
    previous: Option<(Geometry, Vec<usize>)>,
    saved: Option<SavedPages>,
    signature: OnceCell<u64>,
}
impl Pages {
    pub fn resume(saved: Option<SavedPages>) -> Self {
        Self {
            saved,
            ..Default::default()
        }
    }

    fn signature(&self, chapter: &reader_core::Chapter) -> u64 {
        *self.signature.get_or_init(|| {
            let mut hash = DefaultHasher::new();
            env!("CARGO_PKG_VERSION").hash(&mut hash);
            FONTS.get().hash(&mut hash);
            chapter.text.hash(&mut hash);
            chapter.spans.hash(&mut hash);
            chapter.headings.hash(&mut hash);
            hash.finish()
        })
    }

    pub fn snapshot(&self, chapter: &reader_core::Chapter) -> Option<SavedPages> {
        if self.starts.len() < 64 {
            return None;
        }
        Some(SavedPages {
            geometry: Some(self.geometry?),
            signature: self.signature(chapter),
            starts: self.starts[..self.starts.len().min(MAX_SAVED_STARTS)].to_vec(),
        })
    }

    pub fn locate(
        &mut self,
        ctx: &Context,
        chapter: &reader_core::Chapter,
        font: &FontId,
        viewport: egui::Vec2,
        spacing: f32,
        anchor: usize,
    ) -> usize {
        let (width, height) = (viewport.x, viewport.y);
        let text = &chapter.text;
        let geometry = Geometry {
            viewport: [width, height, font.size, ctx.pixels_per_point()],
            spacing,
            sans: font.family == egui::FontFamily::Proportional,
        };
        if self.geometry != Some(geometry) {
            let old = std::mem::take(&mut self.starts);
            self.starts = if self
                .previous
                .as_ref()
                .is_some_and(|(key, _)| *key == geometry)
            {
                self.previous.take().unwrap().1
            } else if let Some(saved) = self.saved.take().filter(|s| s.geometry == Some(geometry)) {
                // A book, application or OS font update can change line breaks.
                // The text anchor is authoritative even when this hint is stale.
                if saved.signature == self.signature(chapter)
                    && saved.starts.len() <= MAX_SAVED_STARTS
                    && saved.starts.first() == Some(&0)
                    && saved
                        .starts
                        .windows(2)
                        .all(|s| s[0] < s[1] && text.is_char_boundary(s[1]))
                {
                    saved.starts
                } else {
                    vec![0]
                }
            } else {
                vec![0]
            };
            self.previous = self.geometry.map(|key| (key, old));
            self.geometry = Some(geometry);
        }
        let anchor = anchor.min(text.len().saturating_sub(1));
        while let Some(&start) = self.starts.last() {
            if start > anchor || start >= text.len() {
                break;
            }
            let end = measure(ctx, chapter, start, font, width, height, spacing);
            let candidate = start + end;
            self.starts.push(if candidate < text.len() {
                reader_core::heading_break(start, candidate, &chapter.headings)
            } else {
                candidate
            });
        }
        self.starts
            .partition_point(|&start| start <= anchor)
            .saturating_sub(1)
    }
}

fn measure(
    ctx: &Context,
    chapter: &reader_core::Chapter,
    start: usize,
    font: &FontId,
    width: f32,
    height: f32,
    spacing: f32,
) -> usize {
    let text = &chapter.text[start..];
    let mut limit = 4096;
    loop {
        let mut n = text.len().min(limit);
        while !text.is_char_boundary(n) {
            n -= 1
        }
        let job = crate::passage::layout(
            chapter,
            start..start + n,
            font,
            width,
            spacing,
            crate::passage::Paint {
                ink: Color32::BLACK,
                publisher: false,
                image_height: crate::epub_flow::image_height(width, height),
            },
        );
        let galley = ctx.fonts(|f| f.layout_job(job));
        let mut chars = text.char_indices();
        let mut end = 0;
        let lines = galley.rows.iter().map(|row| {
            for _ in 0..row.glyphs.len() + usize::from(row.ends_with_newline) {
                if let Some((i, c)) = chars.next() {
                    end = i + c.len_utf8()
                }
            }
            (end, row.rect.bottom())
        });
        let page = reader_core::fitted_end(lines, height);
        if n == text.len() || page < n {
            return page.max(text.chars().next().unwrap().len_utf8());
        }
        limit *= 2;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn stored_boundaries_reopen_only_the_same_chapter_and_geometry() {
        let ctx = Context::default();
        let chapter = reader_core::Chapter::from_legacy(vec!["Zwölf grüne Bäume. ".repeat(2200)]);
        let other = reader_core::Chapter::from_legacy(vec!["Drei rote Blätter. ".repeat(2200)]);
        let font = FontId::proportional(20.);
        let _ = ctx.run(Default::default(), |ctx| {
            let mut first = Pages::default();
            let anchor = chapter.text.len() * 3 / 4;
            let number = first.locate(ctx, &chapter, &font, egui::vec2(160., 120.), 1., anchor);
            let mut same = Pages::resume(first.snapshot(&chapter));
            same.locate(ctx, &chapter, &font, egui::vec2(160., 120.), 1., 0);
            assert_eq!(same.starts, first.starts);
            assert_eq!(
                same.locate(ctx, &chapter, &font, egui::vec2(160., 120.), 1., anchor),
                number
            );

            let mut changed = Pages::resume(first.snapshot(&chapter));
            changed.locate(ctx, &other, &font, egui::vec2(160., 120.), 1., 0);
            assert_eq!(changed.starts.len(), 2);

            let mut changed = Pages::resume(first.snapshot(&chapter));
            changed.locate(ctx, &chapter, &font, egui::vec2(220., 120.), 1., 0);
            assert_eq!(changed.starts.len(), 2);

            same.locate(ctx, &chapter, &font, egui::vec2(220., 120.), 1., 0);
            same.locate(ctx, &chapter, &font, egui::vec2(160., 120.), 1., 0);
            assert_eq!(same.starts, first.starts);
        });
    }

    #[test]
    fn reflow_keeps_the_anchor_and_pages_cover_every_character() {
        let ctx = Context::default();
        let text = "Zwölf 🌳 stehen über dem Fluß.\n\n".repeat(90) + "Ende";
        let chapter = reader_core::Chapter::from_legacy(vec![text.clone()]);
        let mut pages = Pages::default();
        let _ = ctx.run(Default::default(), |ctx| {
            for (width, height, size) in [(160., 140., 17.), (490., 220., 22.), (75., 63., 28.)] {
                let font = FontId::proportional(size);
                pages.locate(
                    ctx,
                    &chapter,
                    &font,
                    egui::vec2(width, height),
                    1.,
                    text.len() - 1,
                );
                assert_eq!(pages.starts.last(), Some(&text.len()));
                assert!(pages
                    .starts
                    .windows(2)
                    .all(|w| w[0] < w[1] && text.is_char_boundary(w[0])));
                let anchor = text.match_indices("über").nth(52).unwrap().0;
                let n = pages.locate(ctx, &chapter, &font, egui::vec2(width, height), 1., anchor);
                assert!(pages.starts[n] <= anchor && anchor < pages.starts[n + 1]);
            }
        });
    }
}
