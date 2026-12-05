use super::{worker, Engine, Result};
use crate::Document;
use eframe::egui;
use reader_core::Epub;
use std::{
    io::Write,
    path::Path,
    sync::{mpsc::Receiver, Arc},
};

#[derive(Clone)]
pub(super) enum Sections {
    Epub(Arc<Epub>),
    Pdf(Engine, usize, crate::search::OcrPages),
}
impl Sections {
    fn count(&self) -> usize {
        match self {
            Self::Epub(book) => book.chapters.len(),
            Self::Pdf(_, count, _) => *count,
        }
    }
    fn write(&self, first: usize, last: usize, out: &mut impl Write) -> Result<()> {
        reader_core::extraction::write_range(first, last, self.count(), out, |index| match self {
            Self::Epub(book) => reader_core::extraction::Section::chapter(book, index),
            Self::Pdf(engine, _, ocr) => {
                let text = engine.lock().map_err(|e| e.to_string())?.text(index)?;
                let text = if text.trim().is_empty() {
                    ocr.get(index)
                        .map(|p| Arc::from(p.text.as_str()))
                        .unwrap_or_else(|| "[No embedded text on this page]".into())
                } else {
                    text.into()
                };
                Ok(reader_core::extraction::Section::page(index, text))
            }
        })
    }
}

pub(super) struct Picker {
    sections: Sections,
    first: usize,
    last: usize,
    loading: Option<Receiver<Result<reader_core::extraction::Passage>>>,
    passage: Option<reader_core::extraction::Passage>,
    selection: std::ops::Range<usize>,
    focus: bool,
    error: String,
}
impl Picker {
    pub fn new(doc: &Document, ocr: &crate::search::OcrPages, current: usize) -> Option<Self> {
        let sections = match doc {
            Document::Epub(book) => Sections::Epub(book.clone()),
            Document::Pdf(p) => Sections::Pdf(p.engine.clone()?, p.count, ocr.clone()),
            _ => return None,
        };
        let last = (current + 2).min(sections.count());
        Some(Self {
            sections,
            first: current + 1,
            last,
            loading: None,
            passage: None,
            selection: 0..0,
            focus: true,
            error: String::new(),
        })
    }
    pub fn show(
        &mut self,
        ctx: &egui::Context,
        book: &Path,
        with_source: bool,
        writing: &mut Option<Receiver<Result<()>>>,
    ) -> bool {
        if let Some(result) = self.loading.as_ref().and_then(|r| r.try_recv().ok()) {
            self.loading = None;
            match result {
                Ok(p) => {
                    self.passage = Some(p);
                    self.focus = true;
                    self.selection = 0..0;
                }
                Err(e) => self.error = e,
            }
        }
        let mut close = false;
        let modal = egui::Modal::new("text range".into()).show(ctx, |ui| {
            ui.set_width((ctx.screen_rect().width() * 0.72).min(600.));
            if let Some(passage) = &self.passage {
                ui.heading("Select passage");
                if !passage.skipped.is_empty() {
                    ui.label(format!(
                        "Sections without selectable text: {}",
                        passage.skipped.join(", ")
                    ));
                }
                if crate::page_actions::copy_selection(
                    ui,
                    &passage.text,
                    &mut self.focus,
                    &mut self.selection,
                ) {
                    if let Some(quote) = passage.text.get(self.selection.clone()) {
                        let source = with_source
                            .then(|| passage.reference(self.selection.clone()))
                            .flatten();
                        ctx.copy_text(match source {
                            Some(s) => format!("{quote}\n\n— {s}"),
                            None => quote.to_string(),
                        });
                        close = true;
                    }
                }
                if ui.button("Change range").clicked() {
                    self.passage = None;
                }
            } else {
                let units = if matches!(&self.sections, Sections::Epub(_)) {
                    "chapters"
                } else {
                    "pages"
                };
                let count = self.sections.count();
                ui.heading(format!("Select or export {units}"));
                ui.horizontal(|ui| {
                    for (v, name) in [(&mut self.first, "From"), (&mut self.last, "Through")] {
                        let label = ui.label(name);
                        ui.add(egui::DragValue::new(v).range(1..=count))
                            .labelled_by(label.id);
                    }
                    ui.label(format!("of {count}"));
                });
                if self.first > self.last {
                    ui.label("The end must follow the start.");
                }
                if !self.error.is_empty() {
                    ui.label(&self.error);
                }
                if self.loading.is_some() {
                    ui.spinner();
                }
                ui.add_enabled_ui(self.first <= self.last && self.loading.is_none(), |ui| {
                    ui.horizontal(|ui| {
                        let (first, last) = (self.first, self.last);
                        if ui.button("Select passage…").clicked() {
                            self.error.clear();
                            let sections = self.sections.clone();
                            let filename = book
                                .file_name()
                                .unwrap_or_default()
                                .to_string_lossy()
                                .into_owned();
                            self.loading = Some(worker(ctx, move || {
                                let mut passage = reader_core::extraction::Passage::default();
                                match sections {
                                    Sections::Epub(b) => {
                                        passage.bibliography = reader_core::citation::bibliography(
                                            &b.fields, &filename, false,
                                        );
                                        for n in first..=last {
                                            passage.push_chapter(&b, n - 1)?;
                                        }
                                    }
                                    Sections::Pdf(engine, _, ocr) => {
                                        if with_source {
                                            let doc = engine.lock().map_err(|e| e.to_string())?;
                                            passage.bibliography =
                                                reader_core::citation::bibliography(
                                                    doc.details(),
                                                    &filename,
                                                    true,
                                                );
                                        }
                                        for n in first..=last {
                                            engine
                                                .lock()
                                                .map_err(|e| e.to_string())?
                                                .append_passage_page(&mut passage, n - 1, &ocr)?;
                                        }
                                    }
                                }
                                passage.finish()
                            }));
                        }
                        if ui.button("Save text…").clicked() {
                            let stem = book.file_stem().unwrap_or_default().to_string_lossy();
                            let suggested = format!("{stem} - {units} {first}-{last}.txt");
                            if let Some(dest) =
                                tinyfiledialogs::save_file_dialog("Export text range", &suggested)
                            {
                                let path = std::path::PathBuf::from(dest);
                                if path.canonicalize().is_ok_and(|p| p == book) {
                                    self.error =
                                        "Choose a different file from the open book".into();
                                    return;
                                }
                                let sections = self.sections.clone();
                                *writing = Some(worker(ctx, move || {
                                    let dir = path
                                        .parent()
                                        .filter(|p| !p.as_os_str().is_empty())
                                        .unwrap_or(Path::new("."));
                                    let mut tmp = tempfile::NamedTempFile::new_in(dir)
                                        .map_err(|e| e.to_string())?;
                                    sections.write(first, last, &mut tmp)?;
                                    tmp.persist(path).map_err(|e| e.to_string())?;
                                    Ok(())
                                }));
                                close = true;
                            }
                        }
                    })
                });
            }
            close |= ui.button("Close").clicked();
        });
        close || modal.should_close()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    #[ignore = "requires packaged PDFium"]
    fn pdf_range_keeps_both_pages_and_marks_a_missing_text_layer() {
        let path = Path::new("tests/fixtures/mixed-scan.pdf");
        let lib = Path::new("target/release")
            .join(reader_pdf::desktop_library().unwrap().file_name().unwrap());
        let doc =
            reader_pdf::Document::from_file(std::fs::File::open(path).unwrap(), &lib).unwrap();
        let engine = Arc::new(std::sync::Mutex::new(doc));
        let sections = Sections::Pdf(engine.clone(), 2, Default::default());
        let mut bytes = Vec::new();
        sections.write(1, 2, &mut bytes).unwrap();
        let text = String::from_utf8(bytes).unwrap();
        assert!(text.starts_with("Page 1\n[No embedded text on this page]\n\nPage 2\nIm Garten."));
        let recognized = crate::search::OcrPages::default();
        recognized.put(0,reader_core::ocr::Page::from_hocr(r#"<div class="ocr_page" title="bbox 0 0 10 10"><b class="ocrx_word" title="bbox 1 1 9 9">Grüne Bäume</b></div>"#,"deu").unwrap());
        let sections = Sections::Pdf(engine, 2, recognized);
        let mut bytes = Vec::new();
        sections.write(1, 2, &mut bytes).unwrap();
        assert!(String::from_utf8(bytes)
            .unwrap()
            .starts_with("Page 1\nGrüne Bäume\n\nPage 2"));
    }

    #[test]
    fn epub_inclusive_range_and_invalid_bounds() {
        let sections = Sections::Epub(Arc::new(
            Epub::open(Path::new("tests/fixtures/illustrated.epub")).unwrap(),
        ));
        let mut output = Vec::new();
        sections.write(1, 1, &mut output).unwrap();
        assert!(String::from_utf8(output).unwrap().starts_with("Chapter 1"));
        for (a, b) in [(0, 1), (2, 1), (1, sections.count() + 1)] {
            assert!(sections.write(a, b, &mut Vec::new()).is_err());
        }
    }
}
