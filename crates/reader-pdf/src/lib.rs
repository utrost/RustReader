//! File-backed PDF text, rendering and navigation for the desktop and Android readers.
pub mod annotations;
pub mod editing;
mod extraction;
mod input;
mod metadata;
mod navigation;
mod outline;
pub mod raster_cache;
mod record;
mod search;
pub use navigation::{Destination, PageInfo};
use pdfium_render::prelude::*;
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::{
    fs::File,
    path::{Path, PathBuf},
    sync::OnceLock,
};

type Result<T> = std::result::Result<T, String>;
static ENGINE: OnceLock<Result<Pdfium>> = OnceLock::new();

pub use metadata::MetadataReader;

pub fn desktop_library() -> Result<PathBuf> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let directory = exe.parent().ok_or("Missing program directory")?;
    #[cfg(target_os = "macos")]
    if directory.ends_with("Contents/MacOS") {
        return Ok(Pdfium::pdfium_platform_library_name_at_path(
            &directory.with_file_name("Frameworks"),
        ));
    }
    Ok(Pdfium::pdfium_platform_library_name_at_path(directory))
}

// Keep the first part of very large documents resident: evicting earlier
// pages during a sequential scan would miss every page on the next search.
#[derive(Default)]
struct TextCache {
    pages: HashMap<usize, Arc<str>>,
    bytes: usize,
}

pub struct Document {
    inner: PdfDocument<'static>,
    metadata: Arc<metadata::MetadataReader>,
    outline: OnceLock<Vec<(usize, String)>>,
    labels: OnceLock<HashMap<String, usize>>,
    details: OnceLock<Vec<(String, String)>>,
    text_cache: Mutex<TextCache>,
    pub fields: Vec<(String, String)>,
    pub count: usize,
}

pub struct Selection {
    pub text: String,
    pub boxes: Vec<[f32; 4]>,
}

pub struct Raster {
    pub width: usize,
    pub height: usize,
    pub rgba: Vec<u8>,
}

pub struct SpreadSelection {
    pub first_page: usize,
    pub first: Selection,
    pub second: Option<Selection>,
}

impl Document {
    pub fn from_file(file: File, library: &Path) -> Result<Self> {
        let engine = ENGINE
            .get_or_init(|| {
                Pdfium::bind_to_library(library)
                    .map(Pdfium::new)
                    .map_err(|e| format!("Could not load {}: {e}", library.display()))
            })
            .as_ref()
            .map_err(Clone::clone)?;
        let source = input::Input::new(file).map_err(|e| e.to_string())?;
        let inner = engine
            .load_pdf_from_reader(source.cursor(), None)
            .map_err(|e| format!("Could not open PDF: {e}"))?;
        let count = usize::try_from(inner.pages().len()).map_err(|_| "Invalid PDF page count")?;
        if count == 0 {
            return Err("PDF contains no pages".into());
        }
        let mut fields: Vec<_> = inner
            .metadata()
            .iter()
            .map(|tag| (format!("{:?}", tag.tag_type()), tag.value().to_owned()))
            .collect();
        fields.push(("Pages".into(), count.to_string()));
        fields.push(("File size".into(), format!("{} bytes", source.length)));
        Ok(Self {
            metadata: Arc::new(metadata::MetadataReader::new(source)),
            outline: OnceLock::new(),
            labels: OnceLock::new(),
            details: OnceLock::new(),
            text_cache: Mutex::default(),
            inner,
            count,
            fields,
        })
    }

    /// A metadata worker can keep reading the open file without holding the renderer lock.
    pub fn metadata_reader(&self) -> Arc<MetadataReader> {
        Arc::clone(&self.metadata)
    }

    pub fn details(&self) -> &[(String, String)] {
        self.details
            .get_or_init(|| self.metadata.read(&self.fields))
    }

    fn page(&self, index: usize) -> Result<PdfPage<'_>> {
        if index >= self.count {
            return Err("Invalid PDF page".into());
        }
        self.inner
            .pages()
            .get(index as i32)
            .map_err(|e| e.to_string())
    }

    pub fn page_size(&self, index: usize) -> Result<[f32; 2]> {
        if index >= self.count {
            return Err("Invalid PDF page".into());
        }
        let rect = self
            .inner
            .pages()
            .page_size(index as i32)
            .map_err(|e| e.to_string())?;
        let size = [rect.width().value, rect.height().value];
        if size.iter().all(|n| n.is_finite() && *n > 0.) {
            Ok(size)
        } else {
            Err("Invalid PDF page dimensions".into())
        }
    }

    pub fn render(&self, index: usize, longest_edge: u16) -> Result<Raster> {
        Self::raster(&self.page(index)?, longest_edge)
    }

    /// Show a readable raster first on pages containing thousands of gradient
    /// fills. Keep one parsed page alive for both passes so refinement neither
    /// reparses the display list nor replaces the requested final resolution.
    pub fn render_with_preview(
        &self,
        index: usize,
        longest_edge: u16,
        preview: impl FnOnce(Raster),
    ) -> Result<Raster> {
        let page = self.page(index)?;
        if longest_edge >= 1024 {
            let objects = page.objects();
            let count = objects.len();
            if count >= 4096 {
                // Sample across the display list. Many ordinary path or text
                // objects can be costly to parse yet inexpensive to rasterize.
                let shades = (0..16)
                    .filter(|&i| {
                        objects
                            .get((count / 16) * i)
                            .is_ok_and(|object| object.object_type() == PdfPageObjectType::Shading)
                    })
                    .count();
                if shades >= 4 {
                    if let Ok(image) = Self::raster(&page, (longest_edge / 2).min(768)) {
                        preview(image);
                    }
                }
            }
        }
        Self::raster(&page, longest_edge)
    }

    fn raster_size(page: &PdfPage<'_>, longest_edge: u16) -> Result<(i32, i32)> {
        let [w, h] = reader_core::extraction::crop::raster_size(
            [page.width().value, page.height().value],
            longest_edge,
        )?;
        Ok((w, h))
    }
    fn raster(page: &PdfPage<'_>, longest_edge: u16) -> Result<Raster> {
        let (w, h) = Self::raster_size(page, longest_edge)?;
        Self::paint(page, (w, h), (w, h))
    }

    fn paint(page: &PdfPage<'_>, page_size: (i32, i32), bitmap_size: (i32, i32)) -> Result<Raster> {
        let (w, h) = bitmap_size;
        let size = w
            .checked_mul(h)
            .and_then(|pixels| pixels.checked_mul(4))
            .and_then(|bytes| usize::try_from(bytes).ok())
            .ok_or("PDF bitmap exceeds the render size limit")?;
        let mut rgba = Vec::new();
        rgba.try_reserve_exact(size).map_err(|e| e.to_string())?;
        rgba.resize(size, 0);
        // PDFium writes directly into the returned RGBA allocation. BGRA rows are
        // four-byte aligned, and the reverse-byte-order flag swaps B and R while painting.
        let mut bitmap = PdfBitmap::from_bytes(w, h, PdfBitmapFormat::BGRA, &mut rgba)
            .map_err(|e| e.to_string())?;
        let config = PdfRenderConfig::new()
            .set_fixed_size(page_size.0, page_size.1)
            .set_reverse_byte_order(true);
        page.render_into_bitmap_with_config(&mut bitmap, &config)
            .map_err(|e| e.to_string())?;
        drop(bitmap);
        Ok(Raster {
            width: w as usize,
            height: h as usize,
            rgba,
        })
    }

    pub fn text(&self, index: usize) -> Result<String> {
        Ok(self.page(index)?.text().map_err(|e| e.to_string())?.all())
    }

    pub fn search_text(&self, index: usize) -> Result<Arc<str>> {
        if let Some(text) = self
            .text_cache
            .lock()
            .map_err(|e| e.to_string())?
            .pages
            .get(&index)
        {
            return Ok(Arc::clone(text));
        }
        let text: Arc<str> = self.indexed_text(index)?.into();
        let mut cache = self.text_cache.lock().map_err(|e| e.to_string())?;
        if cache.bytes + text.len() <= 16 * 1024 * 1024
            && cache.pages.len() < 16_384
            && !cache.pages.contains_key(&index)
        {
            cache.bytes += text.len();
            cache.pages.insert(index, Arc::clone(&text));
        }
        Ok(text)
    }

    /// Highlight a selected occurrence in bitmap coordinates, normalized to the
    /// displayed page so the same rectangles work at every zoom and rotation.
    pub fn match_bounds(
        &self,
        index: usize,
        query: &str,
        occurrence: usize,
    ) -> Result<Vec<[f32; 4]>> {
        if query.is_empty() {
            return Ok(Vec::new());
        }
        let page = self.page(index)?;
        let text = page.text().map_err(|e| e.to_string())?;
        let search = text
            .search(query, &PdfSearchOptions::new())
            .map_err(|e| e.to_string())?;
        let Some(hit) = search
            .iter(PdfSearchDirection::SearchForward)
            .nth(occurrence)
        else {
            return Ok(Vec::new());
        };
        Self::boxes(&page, hit.iter().map(|segment| segment.bounds()))
    }

    /// The endpoints are relative to the rendered page, including its intrinsic rotation.
    pub fn select(&self, index: usize, from: [f32; 2], to: [f32; 2]) -> Result<Option<Selection>> {
        self.select_part(index, Some(from), Some(to), None)
    }

    /// The physical document order determines the quote even for a backwards drag or RTL layout.
    pub fn select_spread(
        &self,
        start: (usize, [f32; 2]),
        end: (usize, [f32; 2]),
        ocr: &reader_core::ocr::Pages,
    ) -> Result<Option<SpreadSelection>> {
        let ((first, from), (last, to)) = if start.0 <= end.0 {
            (start, end)
        } else {
            (end, start)
        };
        if last - first > 1 {
            return Err("Selection must begin and end on the same spread.".into());
        }
        let one_page = first == last;
        let Some(leading) =
            self.select_part(first, Some(from), one_page.then_some(to), Some(ocr))?
        else {
            return Ok(None);
        };
        let trailing = if one_page {
            None
        } else {
            let Some(part) = self.select_part(last, None, Some(to), Some(ocr))? else {
                return Ok(None);
            };
            Some(part)
        };
        Ok(Some(SpreadSelection {
            first_page: first,
            first: leading,
            second: trailing,
        }))
    }

    fn select_part(
        &self,
        index: usize,
        from: Option<[f32; 2]>,
        to: Option<[f32; 2]>,
        ocr: Option<&reader_core::ocr::Pages>,
    ) -> Result<Option<Selection>> {
        if let Some(ocr) = ocr {
            if let Some(recognized) = self.active_ocr(index, ocr)? {
                return Ok(recognized
                    .selected_words(from, to)
                    .map(|(text, boxes)| Selection {
                        text: text.to_owned(),
                        boxes,
                    }));
            }
        }
        let page = self.page(index)?;
        let text = page.text().map_err(|e| e.to_string())?;
        if text.is_empty() {
            return Ok(None);
        }
        let chars = text.chars();
        let (config, width, height) = Self::coordinates(&page);
        let hit = |point: [f32; 2]| -> Result<Option<usize>> {
            if !point.iter().all(|n| (0.0..=1.0).contains(n)) {
                return Ok(None);
            }
            let (x, y) = page
                .pixels_to_points(
                    (point[0] * width).round() as i32,
                    (point[1] * height).round() as i32,
                    &config,
                )
                .map_err(|e| e.to_string())?;
            let tolerance = PdfPoints::new(4.);
            Ok(chars
                .get_char_near_point(x, tolerance, y, tolerance)
                .map(|c| c.index()))
        };
        let a = match from {
            Some(p) => hit(p)?,
            None => Some(0),
        };
        let b = match to {
            Some(p) => hit(p)?,
            None => chars.len().checked_sub(1),
        };
        let (Some(a), Some(b)) = (a, b) else {
            return Ok(None);
        };
        let (mut start, mut end) = (a.min(b), a.max(b));
        if a == b && from.is_some() && from == to {
            let word = |i| {
                chars
                    .get(i)
                    .ok()
                    .and_then(|c| c.unicode_char())
                    .is_some_and(|c| c.is_alphanumeric() || matches!(c, '\'' | '’' | '-'))
            };
            if word(a) {
                while start > 0 && word(start - 1) {
                    start -= 1;
                }
                while end + 1 < chars.len() && word(end + 1) {
                    end += 1;
                }
            }
        }
        let quote: String = (start..=end)
            .filter_map(|i| chars.get(i).ok()?.unicode_char())
            .collect();
        if quote.trim().is_empty() {
            return Ok(None);
        }
        let segments = text.segments_subset(start, end - start + 1);
        let boxes = Self::boxes(&page, segments.iter().map(|s| s.bounds()))?;
        Ok(Some(Selection {
            text: quote.replace("\r\n", "\n"),
            boxes,
        }))
    }

    fn coordinates(page: &PdfPage<'_>) -> (PdfRenderConfig, f32, f32) {
        let scale = 4096. / page.width().value.max(page.height().value);
        let width = (page.width().value * scale).round().max(1.);
        let height = (page.height().value * scale).round().max(1.);
        (
            PdfRenderConfig::new().scale_page_by_factor(scale),
            width,
            height,
        )
    }

    fn boxes(page: &PdfPage<'_>, rects: impl Iterator<Item = PdfRect>) -> Result<Vec<[f32; 4]>> {
        let (config, width, height) = Self::coordinates(page);
        let mut boxes = Vec::new();
        for rect in rects {
            let (ax, ay) = page
                .points_to_pixels(rect.left(), rect.top(), &config)
                .map_err(|e| e.to_string())?;
            let (bx, by) = page
                .points_to_pixels(rect.right(), rect.bottom(), &config)
                .map_err(|e| e.to_string())?;
            let normalized = [
                ax.min(bx) as f32 / width,
                ay.min(by) as f32 / height,
                ax.max(bx) as f32 / width,
                ay.max(by) as f32 / height,
            ]
            .map(|v| v.clamp(0., 1.));
            if normalized[0] < normalized[2] && normalized[1] < normalized[3] {
                boxes.push(normalized);
            }
        }
        Ok(boxes)
    }

    pub fn contents(&self) -> &[(usize, String)] {
        self.outline.get_or_init(|| {
            self.metadata
                .syntax()
                .and_then(outline::read)
                .unwrap_or_else(|| self.pdfium_contents())
        })
    }

    fn pdfium_contents(&self) -> Vec<(usize, String)> {
        self.inner
            .bookmarks()
            .iter()
            .filter_map(|bookmark| {
                let page = bookmark
                    .destination()
                    .and_then(|d| d.page_index().ok())
                    .or_else(|| {
                        let action = bookmark.action()?;
                        action
                            .as_local_destination_action()?
                            .destination()
                            .ok()?
                            .page_index()
                            .ok()
                    })?;
                let index = usize::try_from(page).ok().filter(|n| *n < self.count)?;
                Some((index, bookmark.title()?))
            })
            .collect()
    }
}
