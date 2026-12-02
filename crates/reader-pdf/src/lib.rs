//! File-backed PDF text, rendering and navigation for the desktop and Android readers.
mod input;
mod metadata;
use pdfium_render::prelude::*;
use std::sync::Arc;
use std::{
    fs::File,
    io::BufReader,
    path::{Path, PathBuf},
    sync::OnceLock,
};

type Result<T> = std::result::Result<T, String>;
static ENGINE: OnceLock<Result<Pdfium>> = OnceLock::new();

pub fn desktop_library() -> Result<PathBuf> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    Ok(Pdfium::pdfium_platform_library_name_at_path(
        exe.parent().ok_or("Missing program directory")?,
    ))
}

pub struct Document {
    inner: PdfDocument<'static>,
    source: Arc<input::Input>,
    details: OnceLock<Vec<(String, String)>>,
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
            source,
            details: OnceLock::new(),
            inner,
            count,
            fields,
        })
    }

    pub fn details(&self) -> &[(String, String)] {
        self.details
            .get_or_init(|| metadata::load(Arc::clone(&self.source), &self.fields))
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

    pub fn render(&self, index: usize, longest_edge: u16) -> Result<Raster> {
        let page = self.page(index)?;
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

    pub fn contents(&self) -> Vec<(usize, String)> {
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
