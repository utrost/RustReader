use super::{Document, Result};
use pdfium_render::prelude::*;
use std::ops::Range;

// The text indices returned by Find refer to GetText's UTF-16 stream. PDFium's
// internal character indices can differ (for example, unmapped glyphs).
struct TextPage<'a> {
    api: &'a dyn PdfiumLibraryBindings,
    handle: FPDF_TEXTPAGE,
}
impl<'a> TextPage<'a> {
    fn open(page: &'a PdfPage<'_>) -> Result<Self> {
        let api = page.bindings();
        let handle = unsafe { api.FPDFText_LoadPage(api.get_handle_from_page(page)) };
        if handle.is_null() {
            return Err("Could not read the PDF text layer".into());
        }
        Ok(Self { api, handle })
    }
}
impl Drop for TextPage<'_> {
    fn drop(&mut self) {
        unsafe { self.api.FPDFText_ClosePage(self.handle) }
    }
}

impl Document {
    pub(super) fn indexed_text(&self, index: usize) -> Result<String> {
        let page = self.page(index)?;
        let text = TextPage::open(&page)?;
        let count = unsafe { text.api.FPDFText_CountChars(text.handle) };
        if count < 0 {
            return Err("Could not count PDF characters".into());
        }
        if count == 0 {
            return Ok(String::new());
        }
        let mut units = vec![0u16; count as usize + 1];
        // PDFium writes at most count UCS-2 units plus the terminating NUL.
        let written = unsafe {
            text.api
                .FPDFText_GetText(text.handle, 0, count, units.as_mut_ptr())
        };
        if written < 1 || written as usize > units.len() {
            return Err("Could not extract PDF search text".into());
        }
        // PDFium uses U+FFFE for a discretionary line-end hyphen in GetText.
        // Keep one UTF-16 unit so that PDFium's glyph indices still map exactly.
        for unit in &mut units[..written as usize - 1] {
            if matches!(*unit, 0xfffe | 0x0002) {
                *unit = 0x00ad;
            }
        }
        Ok(String::from_utf16_lossy(&units[..written as usize - 1]))
    }

    pub fn text_range_bounds(&self, index: usize, units: Range<usize>) -> Result<Vec<[f32; 4]>> {
        if units.is_empty() {
            return Ok(Vec::new());
        }
        let page = self.page(index)?;
        let text = TextPage::open(&page)?;
        let glyph = |i: usize| {
            i32::try_from(i).ok().and_then(|i| {
                usize::try_from(unsafe {
                    text.api.FPDFText_GetCharIndexFromTextIndex(text.handle, i)
                })
                .ok()
            })
        };
        let Some((first, last)) = glyph(units.start).zip(glyph(units.end - 1)) else {
            return Ok(Vec::new());
        };
        if first > last {
            return Ok(Vec::new());
        }
        let layout = page.text().map_err(|e| e.to_string())?;
        let segments = layout.segments_subset(first, last - first + 1);
        Self::boxes(&page, segments.iter().map(|s| s.bounds()))
    }
}
