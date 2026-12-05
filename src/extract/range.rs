use super::{
    progress::{Job, Progress},
    Engine, Result,
};
use crate::section_range::SectionRange;
use crate::Document;
use eframe::egui;
use reader_core::Epub;
use std::{io::Write, path::Path, sync::Arc};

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
    fn write(
        &self,
        first: usize,
        last: usize,
        out: &mut impl Write,
        mut visit: impl FnMut(usize) -> Result<()>,
    ) -> Result<()> {
        reader_core::extraction::write_range(first, last, self.count(), out, |index| {
            visit(index + 1)?;
            match self {
                Self::Epub(book) => reader_core::extraction::Section::chapter(book, index),
                Self::Pdf(engine, _, ocr) => {
                    let embedded = engine
                        .lock()
                        .map_err(|e| e.to_string())?
                        .search_text(index)?;
                    let mut text = ocr.text(index, embedded);
                    if text.trim().is_empty() {
                        text = "[No embedded text on this page]".into();
                    }
                    Ok(reader_core::extraction::Section::page(index, text))
                }
            }
        })
    }
}

fn save_range(
    sections: &Sections,
    first: usize,
    last: usize,
    path: &Path,
    mut visit: impl FnMut(usize) -> Result<()>,
) -> Result<()> {
    let dir = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let mut tmp = tempfile::NamedTempFile::new_in(dir).map_err(|e| e.to_string())?;
    {
        let mut out = std::io::BufWriter::new(&mut tmp);
        sections.write(first, last, &mut out, &mut visit)?;
        out.flush().map_err(|e| e.to_string())?;
    }
    visit(last)?;
    tmp.persist(path).map_err(|e| e.to_string())?;
    Ok(())
}

pub(super) struct Picker {
    sections: Sections,
    bounds: SectionRange,
    loading: Option<Job<reader_core::extraction::Passage>>,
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
            bounds: SectionRange::new(current + 1, last),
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
        writing: &mut Option<Job<String>>,
    ) -> bool {
        if let Some(result) = self.loading.as_ref().and_then(Job::poll) {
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
                let copy_selection = crate::page_actions::copy_selection(
                    ui,
                    &passage.text,
                    &mut self.focus,
                    &mut self.selection,
                );
                let copy_range = ui.button("Copy entire range").clicked();
                if copy_selection || copy_range {
                    let range = if copy_range {
                        0..passage.text.len()
                    } else {
                        self.selection.clone()
                    };
                    if let Some(quote) = passage.text.get(range.clone()) {
                        let source = with_source.then(|| passage.reference(range)).flatten();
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
                let bounds = ui
                    .add_enabled_ui(self.loading.is_none(), |ui| self.bounds.show(ui, count))
                    .inner;
                if !self.error.is_empty() {
                    ui.label(&self.error);
                }
                if let Some(load) = &self.loading {
                    load.status(
                        ui,
                        "Preparing passage",
                        if units == "chapters" {
                            "chapter"
                        } else {
                            "page"
                        },
                    );
                }
                ui.add_enabled_ui(bounds.is_ok() && self.loading.is_none(), |ui| {
                    ui.horizontal(|ui| {
                        let (first, last) = bounds.unwrap_or_default();
                        if ui.button("Select passage…").clicked() {
                            self.error.clear();
                            let sections = self.sections.clone();
                            let filename = book
                                .file_name()
                                .unwrap_or_default()
                                .to_string_lossy()
                                .into_owned();
                            self.loading =
                                Some(Job::start(ctx, first, last, move |progress: &Progress| {
                                    let mut passage = reader_core::extraction::Passage::default();
                                    match sections {
                                        Sections::Epub(b) => {
                                            passage.bibliography =
                                                reader_core::citation::bibliography(
                                                    &b.fields, &filename, false,
                                                );
                                            for n in first..=last {
                                                progress.visit(n)?;
                                                passage.push_chapter(&b, n - 1)?;
                                            }
                                        }
                                        Sections::Pdf(engine, _, ocr) => {
                                            if with_source {
                                                let doc =
                                                    engine.lock().map_err(|e| e.to_string())?;
                                                passage.bibliography =
                                                    reader_core::citation::bibliography(
                                                        doc.details(),
                                                        &filename,
                                                        true,
                                                    );
                                            }
                                            for n in first..=last {
                                                progress.visit(n)?;
                                                engine
                                                    .lock()
                                                    .map_err(|e| e.to_string())?
                                                    .append_passage_page(
                                                        &mut passage,
                                                        n - 1,
                                                        &ocr,
                                                    )?;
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
                                *writing = Some(Job::start(ctx, first, last, move |progress| {
                                    save_range(&sections, first, last, &path, |n| {
                                        progress.visit(n)
                                    })?;
                                    Ok(format!(
                                        "Saved {}",
                                        path.file_name().unwrap_or_default().to_string_lossy()
                                    ))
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
        sections.write(1, 2, &mut bytes, |_| Ok(())).unwrap();
        let text = String::from_utf8(bytes).unwrap();
        assert!(text.starts_with("Page 1\n[No embedded text on this page]\n\nPage 2\nIm Garten."));
        let recognized = crate::search::OcrPages::default();
        recognized.put(0,reader_core::ocr::Page::from_hocr(r#"<div class="ocr_page" title="bbox 0 0 10 10"><b class="ocrx_word" title="bbox 1 1 9 9">Grüne Bäume</b></div>"#,"deu").unwrap());
        let sections = Sections::Pdf(engine, 2, recognized);
        let mut bytes = Vec::new();
        sections.write(1, 2, &mut bytes, |_| Ok(())).unwrap();
        assert!(String::from_utf8(bytes)
            .unwrap()
            .starts_with("Page 1\nGrüne Bäume\n\nPage 2"));
    }

    #[test]
    fn cancelled_export_keeps_existing_destination_and_cleans_temporary_output() {
        let sections = Sections::Epub(Arc::new(
            Epub::open(Path::new("tests/fixtures/illustrated.epub")).unwrap(),
        ));
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("export.txt");
        std::fs::write(&path, "previous contents").unwrap();
        let mut visits = 0;
        assert!(save_range(&sections, 1, 1, &path, |_| {
            visits += 1;
            if visits == 2 {
                Err("Cancelled".into())
            } else {
                Ok(())
            }
        })
        .is_err());
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "previous contents");
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 1);
    }

    #[test]
    fn epub_inclusive_range_and_invalid_bounds() {
        let sections = Sections::Epub(Arc::new(
            Epub::open(Path::new("tests/fixtures/illustrated.epub")).unwrap(),
        ));
        let mut output = Vec::new();
        sections.write(1, 1, &mut output, |_| Ok(())).unwrap();
        assert!(String::from_utf8(output).unwrap().starts_with("Chapter 1"));
        for (a, b) in [(0, 1), (2, 1), (1, sections.count() + 1)] {
            assert!(sections.write(a, b, &mut Vec::new(), |_| Ok(())).is_err());
        }
    }
}
