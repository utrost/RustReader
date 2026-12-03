use eframe::egui::{self, text::LayoutJob, Color32, FontId, Galley, Pos2, Rect, TextFormat};
use reader_core::{Chapter, Span, TextStyle};
use std::ops::Range;

pub fn spans(chapter: &Chapter, range: Range<usize>) -> &[Span] {
    let first = chapter.spans.partition_point(|s| s.end <= range.start);
    let count = chapter.spans[first..].partition_point(|s| s.start < range.end);
    &chapter.spans[first..first + count]
}

fn format(font: &FontId, color: Color32, style: TextStyle) -> TextFormat {
    let mut font_id = font.clone();
    if style.bold {
        font_id.family = egui::FontFamily::Name("Reading bold".into());
    }
    font_id.size *= match style.heading {
        1 => 1.35,
        2 => 1.22,
        3..=6 => 1.10,
        _ => 1.,
    };
    let mut format = TextFormat {
        font_id,
        color,
        italics: style.italic,
        ..Default::default()
    };
    if style.link.is_some() {
        format.color = Color32::from_rgb(25, 77, 116);
        format.underline = egui::Stroke::new(1_f32, format.color);
    }
    format
}

pub fn layout(
    chapter: &Chapter,
    bytes: Range<usize>,
    font: &FontId,
    width: f32,
    color: Color32,
) -> LayoutJob {
    let mut job = LayoutJob::default();
    job.wrap.max_width = width;
    let base = format(font, color, TextStyle::default());
    let mut cursor = bytes.start;
    for span in spans(chapter, bytes.clone()) {
        let start = span.start.max(bytes.start);
        let end = span.end.min(bytes.end);
        if cursor < start {
            job.append(&chapter.text[cursor..start], 0., base.clone());
        }
        job.append(
            &chapter.text[start..end],
            0.,
            format(font, color, span.style),
        );
        cursor = end;
    }
    if cursor < bytes.end || job.sections.is_empty() {
        job.append(&chapter.text[cursor..bytes.end], 0., base);
    }
    job
}

/// Convert a UTF-8 range to its visible rectangles, including a link that wraps
/// across lines or starts on the preceding page.
pub fn rectangles(
    galley: &Galley,
    origin: Pos2,
    page_start: usize,
    range: Range<usize>,
    mut draw: impl FnMut(Rect),
) {
    let text = galley.text();
    let start = range.start.saturating_sub(page_start).min(text.len());
    let end = range.end.saturating_sub(page_start).min(text.len());
    if start >= end {
        return;
    }
    let from = text[..start].chars().count();
    let to = from + text[start..end].chars().count();
    let mut row_start = 0;
    for row in &galley.rows {
        let row_end = row_start + row.glyphs.len();
        let a = from.max(row_start);
        let b = to.min(row_end);
        if a < b {
            let min = origin + egui::vec2(row.x_offset(a - row_start), row.rect.top());
            let max = origin + egui::vec2(row.x_offset(b - row_start), row.rect.bottom());
            draw(Rect::from_min_max(min, max));
        }
        row_start = row_end + usize::from(row.ends_with_newline);
        if row_start >= to {
            break;
        }
    }
}
