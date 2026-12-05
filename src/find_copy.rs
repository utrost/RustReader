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
    pdf_source: Option<(usize, Option<usize>)>,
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
        let Some(source) = search::Source::from_reader(r) else {
            return;
        };
        let pdf = matches!(source, search::Source::Pdf(..));
        let next_end = hit.next_end;
        self.pdf_source = (pdf && with_source).then_some((section, next_end.map(|_| section + 1)));
        let cache = r.search_cache.clone();
        self.pending = Some(task(ctx, move || {
            let text = source.section_text(&path, section, cache.as_ref())?;
            if let Some(next_end) = next_end {
                let next = source.section_text(&path, section + 1, cache.as_ref())?;
                let quote =
                    search_result::across(&text, &next, first, next_end, &query, surrounding, pdf)?;
                if let search::Source::Epub(book) = source {
                    if with_source {
                        return Ok(search_result::cite_chapters(
                            &book,
                            section,
                            &path.file_name().unwrap_or_default().to_string_lossy(),
                            &quote,
                        ));
                    }
                }
                return Ok(quote);
            }
            let bytes = search_result::range(
                &text,
                first,
                Offsets::Bytes,
                number,
                &query,
                surrounding,
                pdf,
            )?;
            if let search::Source::Epub(book) = source {
                let name = path.file_name().unwrap_or_default().to_string_lossy();
                search_result::epub(
                    &book,
                    section,
                    &text,
                    bytes,
                    with_source.then_some(name.as_ref()),
                )
            } else {
                Ok(text[bytes].to_owned())
            }
        }));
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
                if let (Some((page, end)), Document::Pdf(pdf)) =
                    (self.pdf_source.take(), &mut r.doc)
                {
                    pdf.copy_passage(ctx, page, end, None, &text, true);
                } else {
                    ctx.copy_text(text);
                }
            }
            Err(message) => r.warning = message,
        }
    }
}
