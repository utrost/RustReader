use eframe::egui::{self, text::LayoutJob, Color32, FontId, Galley, Pos2, Rect, TextFormat};
use reader_core::{Chapter, Span, TextStyle};
use std::ops::Range;

pub fn spans(chapter: &Chapter, range: Range<usize>) -> &[Span] {
    let first = chapter.spans.partition_point(|s| s.end <= range.start);
    let count = chapter.spans[first..].partition_point(|s| s.start < range.end);
    &chapter.spans[first..first + count]
}

pub fn color(argb: u32) -> Color32 {
    let [a, r, g, b] = argb.to_be_bytes();
    Color32::from_rgba_unmultiplied(r, g, b, a)
}
#[derive(Clone, Copy)]
pub struct Paint {
    pub ink: Color32,
    pub publisher: bool,
    pub image_height: f32,
}
fn format(font: &FontId, paint: Paint, spacing: f32, style: TextStyle) -> TextFormat {
    let mut font_id = font.clone();
    if style.monospace {
        font_id.family = egui::FontFamily::Monospace;
    } else if style.bold {
        let family = if font.family == egui::FontFamily::Proportional {
            "Sans bold"
        } else {
            "Reading bold"
        };
        font_id.family = egui::FontFamily::Name(family.into());
    }
    font_id.size *= match style.heading {
        1 => 1.35,
        2 => 1.22,
        3..=6 => 1.10,
        _ => 1.,
    };
    let mut format = TextFormat {
        line_height: (spacing > 1.).then_some(font_id.size * 1.2 * spacing),
        font_id,
        color: paint.ink,
        italics: style.italic,
        ..Default::default()
    };
    if style.link.is_some() {
        format.color = if paint.ink.r() > 160 {
            Color32::from_rgb(145, 201, 252)
        } else {
            Color32::from_rgb(25, 77, 116)
        };
        format.underline = egui::Stroke::new(1_f32, format.color);
    }
    if paint.publisher {
        if let Some(ink) = style.ink {
            format.color = color(ink);
        }
    }
    if style.illustration {
        format.line_height = Some(paint.image_height);
        format.color = Color32::TRANSPARENT;
    }
    format
}

pub fn layout(
    chapter: &Chapter,
    bytes: Range<usize>,
    font: &FontId,
    width: f32,
    spacing: f32,
    paint: Paint,
) -> LayoutJob {
    let mut job = LayoutJob::default();
    job.wrap.max_width = width;
    let base = format(font, paint, spacing, TextStyle::default());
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
            format(font, paint, spacing, span.style),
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

pub fn backgrounds(
    ui: &egui::Ui,
    chapter: &Chapter,
    page: Range<usize>,
    galley: &Galley,
    origin: Pos2,
    width: f32,
    paper: Option<u32>,
) {
    let visible = spans(chapter, page.clone());
    // Paint blocks first so a later span cannot cover an inline highlight.
    for block in [true, false] {
        for span in visible {
            let paint = if block {
                span.style.block_paper.filter(|c| Some(*c) != paper)
            } else {
                span.style
                    .paper
                    .filter(|c| Some(*c) != span.style.block_paper.or(paper))
            };
            if let Some(rgb) = paint {
                rectangles(
                    galley,
                    origin,
                    page.start,
                    span.start..span.end,
                    |mut rect| {
                        if block {
                            rect.min.x = origin.x;
                            rect.max.x = origin.x + width;
                        }
                        ui.painter().rect_filled(rect, 0., color(rgb));
                    },
                );
            }
        }
    }
}

pub enum Action {
    Select(Range<usize>),
    Link(usize),
    Clear,
}

pub fn interact(
    ui: &mut egui::Ui,
    galley: &Galley,
    origin: Pos2,
    start: usize,
    chapter: &Chapter,
) -> Option<Action> {
    let rect = Rect::from_min_size(origin, galley.size());
    let response = ui.interact(
        rect,
        ui.id().with("reading passage"),
        egui::Sense::click_and_drag(),
    );
    let pos = response
        .interact_pointer_pos()
        .or_else(|| response.hover_pos())?;
    let byte = |point: Pos2| {
        let index = galley.cursor_from_pos(point - origin).ccursor.index;
        start
            + galley
                .text()
                .char_indices()
                .nth(index)
                .map_or(galley.text().len(), |(n, _)| n)
    };
    let end = byte(pos);
    if response.dragged() || response.drag_stopped() {
        let from = byte(ui.input(|i| i.pointer.press_origin()).unwrap_or(pos));
        // Some backends discard press_origin on release. The last dragged frame already holds the selection.
        if from != end {
            return Some(Action::Select(from.min(end)..from.max(end)));
        }
        return None;
    }
    let link = spans(chapter, end.saturating_sub(1)..end.saturating_add(1))
        .iter()
        .find_map(|span| {
            let link = span.style.link?;
            let mut inside = false;
            rectangles(galley, origin, start, span.start..span.end, |rect| {
                inside |= rect.contains(pos)
            });
            inside.then_some(link)
        });
    response.clone().on_hover_cursor(if link.is_some() {
        egui::CursorIcon::PointingHand
    } else {
        egui::CursorIcon::Text
    });
    response
        .clicked()
        .then(|| link.map(Action::Link).unwrap_or(Action::Clear))
}
