use crate::{pdf_navigation::task, search, Document, Reader};
use eframe::egui;
use reader_core::{
    extraction::{quote::Offsets, search_result},
    search::SearchQuery,
    Result,
};
use std::sync::mpsc::{Receiver, TryRecvError};

#[derive(Default)]
pub struct Copy {
    pending: Option<Receiver<Result<String>>>,
    pdf_source: Option<usize>,
}
impl Copy {
    pub fn start(
        &mut self,
        r: &Reader,
        hit: &search::Hit,
        number: usize,
        query: SearchQuery,
        surrounding: bool,
        with_source: bool,
        ctx: &egui::Context,
    ) {
        let first = hit.range.clone();
        let section = hit.section;
        let path = r.path.clone();
        self.pdf_source = None;
        self.pending = Some(match &r.doc {
            Document::Epub(book) => {
                let book = book.clone();
                task(ctx, move || {
                    let text = book.search_text(section)?;
                    let bytes = search_result::range(
                        &text,
                        first,
                        Offsets::Bytes,
                        number,
                        &query,
                        surrounding,
                        false,
                    )?;
                    let name = path.file_name().unwrap_or_default().to_string_lossy();
                    search_result::epub(
                        &book,
                        section,
                        &text,
                        bytes,
                        with_source.then_some(name.as_ref()),
                    )
                })
            }
            Document::Pdf(pdf) => {
                self.pdf_source = with_source.then_some(section);
                let engine = pdf.engine.clone();
                let ocr = r.extract.ocr_pages.clone();
                task(ctx, move || {
                    let text = match engine {
                        Some(e) => ocr.text(
                            section,
                            e.lock().map_err(|e| e.to_string())?.search_text(section)?,
                        ),
                        None => search::poppler_page(&path, section)?,
                    };
                    let bytes = search_result::range(
                        &text,
                        first,
                        Offsets::Bytes,
                        number,
                        &query,
                        surrounding,
                        true,
                    )?;
                    Ok(text[bytes].to_owned())
                })
            }
            Document::Comic(_) => return,
        });
    }
    pub fn poll(&mut self, ctx: &egui::Context, r: &mut Reader) {
        let Some(result) = self.pending.as_ref().map(Receiver::try_recv) else {
            return;
        };
        let result = match result {
            Ok(r) => r,
            Err(TryRecvError::Empty) => return,
            Err(TryRecvError::Disconnected) => Err("Could not read the search result.".into()),
        };
        self.pending = None;
        match result {
            Ok(text) => {
                if let (Some(page), Document::Pdf(pdf)) = (self.pdf_source.take(), &mut r.doc) {
                    pdf.copy_passage(ctx, page, None, None, &text, true);
                } else {
                    ctx.copy_text(text);
                }
            }
            Err(message) => r.warning = message,
        }
    }
}
