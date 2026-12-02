use eframe::egui::{Color32, Context, FontId};

// Only measure enough of the current chapter to find the requested page.
#[derive(Default)]
pub struct Pages {
    pub starts: Vec<usize>,
    geometry: Option<(f32, f32, f32, f32)>,
}
impl Pages {
    pub fn locate(
        &mut self,
        ctx: &Context,
        text: &str,
        font: &FontId,
        width: f32,
        height: f32,
        anchor: usize,
    ) -> usize {
        let geometry = (width, height, font.size, ctx.pixels_per_point());
        if self.geometry != Some(geometry) {
            self.starts = vec![0];
            self.geometry = Some(geometry)
        }
        let anchor = anchor.min(text.len().saturating_sub(1));
        while let Some(&start) = self.starts.last() {
            if start > anchor || start >= text.len() {
                break;
            }
            let end = measure(ctx, &text[start..], font, width, height);
            self.starts.push(start + end);
        }
        self.starts
            .partition_point(|&start| start <= anchor)
            .saturating_sub(1)
    }
}

fn measure(ctx: &Context, text: &str, font: &FontId, width: f32, height: f32) -> usize {
    let mut limit = 4096;
    loop {
        let mut n = text.len().min(limit);
        while !text.is_char_boundary(n) {
            n -= 1
        }
        let galley = ctx.fonts(|f| f.layout(text[..n].into(), font.clone(), Color32::BLACK, width));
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
    fn reflow_keeps_the_anchor_and_pages_cover_every_character() {
        let ctx = Context::default();
        let text = "Zwölf 🌳 stehen über dem Fluß.\n\n".repeat(90) + "Ende";
        let mut pages = Pages::default();
        let _ = ctx.run(Default::default(), |ctx| {
            for (width, height, size) in [(160., 140., 17.), (490., 220., 22.), (75., 63., 28.)] {
                let font = FontId::proportional(size);
                pages.locate(ctx, &text, &font, width, height, text.len() - 1);
                assert_eq!(pages.starts.last(), Some(&text.len()));
                assert!(pages
                    .starts
                    .windows(2)
                    .all(|w| w[0] < w[1] && text.is_char_boundary(w[0])));
                let anchor = text.match_indices("über").nth(52).unwrap().0;
                let n = pages.locate(ctx, &text, &font, width, height, anchor);
                assert!(pages.starts[n] <= anchor && anchor < pages.starts[n + 1]);
            }
        });
    }
}
