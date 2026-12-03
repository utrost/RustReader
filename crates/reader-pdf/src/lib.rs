//! File-backed PDF text, rendering and navigation for the desktop and Android readers.
mod input;
mod metadata;
mod outline;
use pdfium_render::prelude::*;
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::{
    fs::File,
    io::BufReader,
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
    details: OnceLock<Vec<(String, String)>>,
    text_cache: Mutex<TextCache>,
    pub fields: Vec<(String, String)>,
    pub count: usize,
}

pub struct Raster {
    pub width: usize,
    pub height: usize,
    pub rgba: Vec<u8>,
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
            .load_pdf_from_reader(BufReader::new(source.cursor()), None)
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

    fn raster(page: &PdfPage<'_>, longest_edge: u16) -> Result<Raster> {
        let edge = page.width().value.max(page.height().value);
        if edge <= 0.0 || !edge.is_finite() {
            return Err("Invalid PDF page dimensions".into());
        }
        let config = PdfRenderConfig::new()
            .scale_page_by_factor(f32::from(longest_edge) / edge)
            .set_reverse_byte_order(true);
        let bitmap = page
            .render_with_config(&config)
            .map_err(|e| e.to_string())?;
        Ok(Raster {
            width: bitmap.width() as usize,
            height: bitmap.height() as usize,
            rgba: bitmap.as_rgba_bytes(),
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
        let text: Arc<str> = self.text(index)?.into();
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
        let scale = 4096. / page.width().value.max(page.height().value);
        let width = (page.width().value * scale).round().max(1.);
        let height = (page.height().value * scale).round().max(1.);
        let config = PdfRenderConfig::new().scale_page_by_factor(scale);
        let mut boxes = Vec::new();
        for segment in hit.iter() {
            let rect = segment.bounds();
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
