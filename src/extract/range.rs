use super::{worker, Engine, Result};
use crate::Document;
use eframe::egui;
use reader_core::Epub;
use std::{
    io::Write,
    path::Path,
    sync::{mpsc::Receiver, Arc},
};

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
        if first == 0 || last < first || last > self.count() {
            return Err("Enter a valid inclusive range".into());
        }
        for number in first..=last {
            let i = number - 1;
            let (label, text) = match self {
                Self::Epub(book) => (
                    format!("Chapter {number} · {}", book.chapters[i].1),
                    book.search_text(i)?,
                ),
                Self::Pdf(engine, _, ocr) => {
                    let embedded = engine.lock().map_err(|e| e.to_string())?.text(i)?;
                    let text = if embedded.trim().is_empty() {
                        ocr.get(&i)
                            .cloned()
                            .unwrap_or_else(|| "[No embedded text on this page]".into())
                    } else {
                        embedded.into()
                    };
                    (format!("Page {number}"), text)
                }
            };
            if number != first {
                writeln!(out).map_err(|e| e.to_string())?;
            }
            writeln!(out, "{label}\n{text}").map_err(|e| e.to_string())?;
        }
        Ok(())
    }
}

pub(super) fn menu(
    ui: &mut egui::Ui,
    doc: &Document,
    book: &Path,
    ocr: &crate::search::OcrPages,
    bounds: &mut Option<[usize; 2]>,
    current: usize,
) -> Option<Receiver<Result<()>>> {
    let count = doc.page_count();
    let mut job = None;
    ui.menu_button("Export text range…", |ui| {
        let limits = bounds.get_or_insert([current + 1; 2]);
        for (v, name) in limits.iter_mut().zip(["From", "Through"]) {
            ui.horizontal(|ui| {
                let label = ui.label(name);
                ui.add(egui::DragValue::new(v).range(1..=count))
                    .labelled_by(label.id);
            });
        }
        let [first, last] = *limits;
        if first > last {
            ui.label("The end must follow the start.");
        }
        if ui
            .add_enabled(first <= last, egui::Button::new("Save text…"))
            .clicked()
        {
            let units = match doc {
                Document::Pdf(_) => "pages",
                _ => "chapters",
            };
            let stem = book.file_stem().unwrap_or_default().to_string_lossy();
            let suggested = format!("{stem} - {units} {first}-{last}.txt");
            if let Some(dest) = tinyfiledialogs::save_file_dialog("Export text range", &suggested) {
                let path = Path::new(&dest).to_owned();
                if path.canonicalize().is_ok_and(|p| p == book) {
                    job = Some(worker(ui.ctx(), || {
                        Err("Choose a different file from the open book".into())
                    }));
                    return;
                }
                let sections = match doc {
                    Document::Epub(b) => Sections::Epub(b.clone()),
                    Document::Pdf(p) => match &p.engine {
                        Some(e) => Sections::Pdf(e.clone(), p.count, ocr.clone()),
                        None => return,
                    },
                    _ => return,
                };
                job = Some(worker(ui.ctx(), move || {
                    let dir = path
                        .parent()
                        .filter(|p| !p.as_os_str().is_empty())
                        .unwrap_or(Path::new("."));
                    let mut tmp =
                        tempfile::NamedTempFile::new_in(dir).map_err(|e| e.to_string())?;
                    sections.write(first, last, &mut tmp)?;
                    tmp.persist(path).map_err(|e| e.to_string())?;
                    Ok(())
                }));
                ui.close_menu();
            }
        }
    });
    job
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
        let recognized = Arc::new([(0, "Grüne Bäume".into())].into_iter().collect());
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
