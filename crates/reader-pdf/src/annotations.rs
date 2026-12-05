use crate::{Document, Result};
use pdfium_render::prelude::*;
use std::fs::File;
use std::path::Path;

#[derive(serde::Deserialize)]
pub struct Annotation {
    pub page: usize,
    pub boxes: Vec<[f32; 4]>,
    pub contents: String,
}

fn err(e: impl std::fmt::Display) -> String {
    e.to_string()
}

/// Open a separate PDFium document so exporting never mutates the live renderer.
pub fn write(source: File, library: &Path, notes: &[Annotation], output: &mut File) -> Result<()> {
    if notes.is_empty() {
        return Err("There are no notes or highlights to export.".into());
    }
    let doc = Document::from_file(source, library)?;
    for note in notes {
        let mut page = doc.page(note.page)?;
        page.set_content_regeneration_strategy(PdfPageContentRegenerationStrategy::Manual);
        let (config, w, h) = Document::coordinates(&page);
        let point = |x: f32, y: f32| {
            page.pixels_to_points((x * w).round() as i32, (y * h).round() as i32, &config)
                .map_err(err)
        };
        if note.boxes.is_empty() {
            let (x, y) = point(0.04, 0.06)?;
            let mut annotation = page
                .annotations_mut()
                .create_text_annotation(&note.contents)
                .map_err(err)?;
            annotation
                .set_bounds(PdfRect::new_from_values(
                    y.value - 16.,
                    x.value,
                    y.value,
                    x.value + 16.,
                ))
                .map_err(err)?;
        } else {
            let mut quads = Vec::new();
            let (mut left, mut bottom, mut right, mut top) = (
                f32::INFINITY,
                f32::INFINITY,
                f32::NEG_INFINITY,
                f32::NEG_INFINITY,
            );
            for &rect in &note.boxes {
                if !reader_core::extraction::crop::valid(rect) {
                    return Err("A saved highlight has invalid page coordinates.".into());
                }
                let [l, t, r, b] = rect;
                // Quadrilaterals use PDF-space top-left, top-right, bottom-left, bottom-right.
                // Viewer coordinates have already been rotated by the page's /Rotate.
                let mut corners = [point(l, t)?, point(r, t)?, point(l, b)?, point(r, b)?];
                corners.sort_by(|a, b| {
                    b.1.value
                        .total_cmp(&a.1.value)
                        .then(a.0.value.total_cmp(&b.0.value))
                });
                let [a, b, c, d] = corners;
                for (x, y) in [a, b, c, d] {
                    left = left.min(x.value);
                    right = right.max(x.value);
                    top = top.max(y.value);
                    bottom = bottom.min(y.value);
                }
                quads.push(PdfQuadPoints::new(a.0, a.1, b.0, b.1, c.0, c.1, d.0, d.1));
            }
            let mut annotation = page
                .annotations_mut()
                .create_highlight_annotation()
                .map_err(err)?;
            annotation
                .set_bounds(PdfRect::new_from_values(bottom, left, top, right))
                .map_err(err)?;
            annotation
                .set_stroke_color(PdfColor::new(255, 215, 48, 150))
                .map_err(err)?;
            for quad in quads {
                annotation
                    .attachment_points_mut()
                    .create_attachment_point_at_end(quad)
                    .map_err(err)?;
            }
            annotation.set_contents(&note.contents).map_err(err)?;
        }
    }
    doc.inner.save_to_writer(output).map_err(err)
}
