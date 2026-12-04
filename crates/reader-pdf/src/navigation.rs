use super::{Document, Result};
use pdfium_render::prelude::*;
use std::collections::HashMap;

#[derive(Default)]
pub struct PageInfo {
    pub label: String,
    pub links: Vec<[f32; 4]>,
}

pub struct Destination {
    pub page: usize,
    pub point: Option<[f32; 2]>,
}

impl Document {
    /// Read the label directly from the document's number tree without loading a page.
    fn printed_label(&self, index: usize) -> Option<String> {
        let api = self.inner.bindings();
        let doc = api.get_handle_from_document(&self.inner);
        let index = i32::try_from(index).ok()?;
        // PDFium borrows the live document and writes at most the supplied byte count.
        let len = unsafe { api.FPDF_GetPageLabel(doc, index, std::ptr::null_mut(), 0) };
        if !(2..=131072).contains(&len) || len % 2 != 0 {
            return None;
        }
        let mut words = vec![0u16; len as usize / 2];
        let got = unsafe { api.FPDF_GetPageLabel(doc, index, words.as_mut_ptr().cast(), len) };
        if got != len {
            return None;
        }
        words.pop(); // terminating UTF-16 NUL
        Some(String::from_utf16_lossy(&words))
    }

    pub fn resolve_page(&self, input: &str) -> Result<usize> {
        let input = input.trim();
        let physical = |s: &str| {
            s.parse::<usize>()
                .ok()
                .filter(|n| (1..=self.count).contains(n))
                .map(|n| n - 1)
        };
        if let Some(number) = input
            .strip_prefix('#')
            .filter(|s| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit()))
        {
            return physical(number)
                .ok_or_else(|| format!("Enter a file page from #1 to #{}", self.count));
        }
        if input.is_empty() {
            return Err("Enter a printed label or file page".into());
        }
        let index = self.labels.get_or_init(|| {
            let mut labels = HashMap::new();
            // An unnumbered cover may precede a later label range. Consult the catalog
            // before skipping the index, rather than assuming an empty cover rules it out.
            if self.printed_label(0).is_none()
                && self
                    .metadata
                    .syntax()
                    .and_then(|file| file.resolve_dict(file.trailer().get(b"Root")?))
                    .is_some_and(|catalog| catalog.get(b"PageLabels").is_none())
            {
                return labels;
            }
            for page in 0..self.count {
                if let Some(label) = self.printed_label(page) {
                    if !label.is_empty() {
                        labels.entry(label).or_insert(page);
                    }
                }
            }
            labels
        });
        index
            .get(input)
            .copied()
            .or_else(|| physical(input))
            .ok_or_else(|| "No matching printed label or file page".into())
    }

    pub fn page_info(&self, index: usize) -> Result<PageInfo> {
        let page = self.page(index)?;
        let mut rects = Vec::new();
        for annotation in page.annotations().iter() {
            let Some(link) = annotation.as_link_annotation().and_then(|a| a.link().ok()) else {
                continue;
            };
            if link.destination().is_some()
                || link
                    .action()
                    .is_some_and(|a| a.as_local_destination_action().is_some())
            {
                if let Ok(rect) = link.rect() {
                    rects.push(rect);
                }
            }
        }
        Ok(PageInfo {
            label: page.label().unwrap_or("").to_owned(),
            links: Self::boxes(&page, rects.into_iter())?,
        })
    }

    pub fn link_at(&self, index: usize, point: [f32; 2]) -> Result<Option<Destination>> {
        if !point.iter().all(|n| (0.0..=1.0).contains(n)) {
            return Ok(None);
        }
        let source = self.page(index)?;
        let (config, w, h) = Self::coordinates(&source);
        let (x, y) = source
            .pixels_to_points(
                (point[0] * w).round() as i32,
                (point[1] * h).round() as i32,
                &config,
            )
            .map_err(|e| e.to_string())?;
        let Some(link) = source.links().link_at_point(x, y) else {
            return Ok(None);
        };
        let action = link.action();
        let dest = link.destination().or_else(|| {
            action
                .as_ref()?
                .as_local_destination_action()?
                .destination()
                .ok()
        });
        let Some(dest) = dest else { return Ok(None) };
        let Some(page) = dest
            .page_index()
            .ok()
            .and_then(|i| usize::try_from(i).ok())
            .filter(|i| *i < self.count)
        else {
            return Ok(None);
        };
        use PdfDestinationViewSettings::*;
        let coords = match dest.view_settings() {
            Ok(SpecificCoordinatesAndZoom(x, y, _)) if x.is_some() || y.is_some() => Some((x, y)),
            Ok(FitPageHorizontallyToWindow(Some(y)) | FitBoundsHorizontallyToWindow(Some(y))) => {
                Some((None, Some(y)))
            }
            Ok(FitPageVerticallyToWindow(Some(x)) | FitBoundsVerticallyToWindow(Some(x))) => {
                Some((Some(x), None))
            }
            Ok(FitPageToRectangle(rect)) => Some((Some(rect.left()), Some(rect.top()))),
            _ => None,
        };
        let point = if let Some((x, y)) = coords {
            let target = self.page(page)?;
            let (config, w, h) = Self::coordinates(&target);
            let origin = target
                .pixels_to_points(0, 0, &config)
                .map_err(|e| e.to_string())?;
            let (px, py) = target
                .points_to_pixels(x.unwrap_or(origin.0), y.unwrap_or(origin.1), &config)
                .map_err(|e| e.to_string())?;
            Some([(px as f32 / w).clamp(0., 1.), (py as f32 / h).clamp(0., 1.)])
        } else {
            None
        };
        Ok(Some(Destination { page, point }))
    }
}
