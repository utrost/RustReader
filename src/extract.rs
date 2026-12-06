pub(crate) mod ocr;
pub(crate) mod progress;
mod range;
mod region;
mod region_preview;
use crate::pdf_navigation::task as worker;
use crate::{book::Engine, visible_pages, Chapter, Document, Position};
use eframe::egui;
use reader_core::Result;

use std::{io::Write, path::Path, sync::mpsc::Receiver};

struct FileContent {
    name: String,
    bytes: Vec<u8>,
}
type Images = (usize, Result<Vec<[i32; 2]>>);
#[derive(Default)]
pub struct Extract {
    pub draw_region: bool,
    region: Option<region::Region>,
    range: Option<range::Picker>,
    pub ocr_pages: crate::search::OcrPages,
    recognition: ocr::Recognition,
    recognized: Option<usize>,
    source_change: Option<Receiver<Result<()>>>,
    pub copied: Option<(usize, String)>,
    listing: Option<Receiver<Images>>,
    spread_page: Option<usize>,
    images: Option<Images>,
    content: Option<Receiver<Result<FileContent>>>,
    range_write: Option<progress::Job<String>>,
    export_notice: Option<String>,
    writing: Option<Receiver<Result<()>>>,
}

impl Extract {
    pub fn selected_region(
        &mut self,
        ctx: &egui::Context,
        engine: &Engine,
        page: usize,
        bounds: [f32; 4],
    ) {
        self.region = Some(region::Region::new(
            ctx,
            engine,
            page,
            bounds,
            self.ocr_pages.clone(),
        ));
    }
    pub fn pending_work(&self) -> bool {
        self.active()
            || self.recognizing()
            || self.content.is_some()
            || self.writing.is_some()
            || self.range_write.is_some()
            || self.source_change.is_some()
            || self.export_notice.is_some()
    }

    pub fn recognizing(&self) -> bool {
        self.recognition.running()
    }
    pub fn recognize_missing(
        &mut self,
        ui: &mut egui::Ui,
        doc: &Document,
        missing: crate::search::MissingText,
    ) {
        if let Document::Pdf(pdf) = doc {
            if let Some(engine) = &pdf.engine {
                self.recognition.button(
                    ui,
                    engine,
                    missing.first,
                    missing.last,
                    pdf.count,
                    ocr::Entry::MissingPages,
                );
            }
        }
    }
    pub fn recognize_page_images(
        &mut self,
        ui: &mut egui::Ui,
        doc: &Document,
        first: usize,
        last: usize,
    ) {
        if let Document::Pdf(pdf) = doc {
            if let Some(engine) = &pdf.engine {
                self.recognition
                    .button(ui, engine, first, last, pdf.count, ocr::Entry::PageImages);
            }
        }
    }
    pub fn has_status(&self) -> bool {
        self.recognition.has_status() || self.range_write.is_some() || self.export_notice.is_some()
    }
    pub fn status(&mut self, ui: &mut egui::Ui, unit: &str) {
        if self.recognition.has_status() {
            ui.horizontal_wrapped(|ui| self.recognition.status(ui));
        }
        if self.range_write.is_none() && self.export_notice.is_none() {
            return;
        }
        ui.horizontal_wrapped(|ui| {
            if let Some(job) = &self.range_write {
                job.status(ui, "Exporting", unit);
                if ui.button("Cancel export").clicked() {
                    self.range_write = None;
                    self.export_notice = Some("Export cancelled".into());
                }
            } else if let Some(notice) = &self.export_notice {
                ui.label(notice);
                if ui.small_button("Dismiss").clicked() {
                    self.export_notice = None;
                }
            }
        });
    }
    pub fn active(&self) -> bool {
        self.region.is_some()
            || self.recognized.is_some()
            || self.recognition.active()
            || self.range.is_some()
    }

    pub fn metadata_button(&mut self, ui: &mut egui::Ui, path: &Path) {
        if ui
            .add_enabled(
                self.content.is_none() && self.writing.is_none() && self.range_write.is_none(),
                egui::Button::new("Save metadata JSON…"),
            )
            .clicked()
        {
            let path = path.to_owned();
            self.content = Some(worker(ui.ctx(), move || {
                let report =
                    crate::metadata_report::read(&path, crate::metadata_report::Mode::Embedded)?;
                let bytes = serde_json::to_vec_pretty(&report).map_err(|e| e.to_string())?;
                Ok(FileContent {
                    name: "metadata.json".into(),
                    bytes,
                })
            }));
        }
    }

    pub fn open_range(&mut self, doc: &Document, pos: &Position) {
        if self.range_write.is_some() {
            return;
        }
        self.export_notice = None;
        let current = if matches!(doc, Document::Pdf(_)) {
            pos.page
        } else {
            pos.chapter
        };
        self.range = range::Picker::new(doc, &self.ocr_pages, current);
    }

    pub fn menu(&mut self, ui: &mut egui::Ui, doc: &Document, chapter: &Chapter, pos: &Position) {
        if self.content.is_some() || self.writing.is_some() || self.range_write.is_some() {
            ui.label("Saving…");
            return;
        }
        if ui
            .button("Select or export a range…")
            .on_hover_text("Ctrl/Cmd+Shift+E")
            .clicked()
        {
            self.open_range(doc, pos);
            ui.close_menu();
        }
        match doc {
            Document::Epub(book) => {
                let number = pos.chapter + 1;
                if ui.button("Save chapter text…").clicked() {
                    let text = chapter.text.clone();
                    self.content = Some(worker(ui.ctx(), move || {
                        Ok(FileContent {
                            name: format!("Chapter {number}.txt"),
                            bytes: text.into_bytes(),
                        })
                    }));
                    ui.close_menu();
                }
                egui::ScrollArea::vertical()
                    .max_height(280.)
                    .show(ui, |ui| {
                        crate::keyboard::scroll_region(ui, "Scroll images");
                        for (i, figure) in chapter.figures.iter().enumerate() {
                            if ui
                                .button(format!("Save illustration {}…", i + 1))
                                .on_hover_text(&figure.label)
                                .clicked()
                            {
                                let resources = book.resources.clone();
                                let path = figure.path.clone();
                                self.content = Some(worker(ui.ctx(), move || {
                                    let (ext, bytes) = resources.original_image(&path)?;
                                    Ok(FileContent {
                                        name: format!(
                                            "Chapter {number} illustration {}.{ext}",
                                            i + 1
                                        ),
                                        bytes,
                                    })
                                }));
                                ui.close_menu();
                            }
                        }
                    });
            }
            Document::Pdf(pdf) => {
                let Some(engine) = &pdf.engine else {
                    return;
                };
                let pages = visible_pages(pos.page, pdf.count, pos.spread, pos.pair_cover);
                let mut page = self
                    .spread_page
                    .filter(|p| pages.contains(p))
                    .unwrap_or(pos.page);
                if pages.len() > 1 {
                    ui.horizontal(|ui| {
                        for number in pages {
                            ui.selectable_value(&mut page, number, format!("Page {}", number + 1));
                        }
                    });
                    self.spread_page = Some(page);
                }
                self.pdf(ui, engine, page, pdf.count);
            }
            _ => (),
        }
    }

    fn pdf(&mut self, ui: &mut egui::Ui, engine: &Engine, page: usize, count: usize) {
        if let Some(done) = self.listing.as_ref().and_then(|job| job.try_recv().ok()) {
            self.images = Some(done);
            self.listing = None;
        }
        let number = page + 1;
        if ui.button("Select rectangular region…").clicked() {
            self.region = Some(region::Region::new(
                ui.ctx(),
                engine,
                page,
                [0.1, 0.1, 0.9, 0.9],
                self.ocr_pages.clone(),
            ));
            ui.close_menu();
        }
        self.recognition
            .button(ui, engine, page, page, count, ocr::Entry::Extract);
        if let Some(recognized) = self.ocr_pages.get(page) {
            if ui.button("Show recognized text").clicked() {
                self.recognized = Some(page);
                ui.close_menu();
            }
            if let Some(selected) = recognized.use_for_embedded {
                let action = if selected {
                    "Use embedded text for this page"
                } else {
                    "Use recognized text for this page"
                };
                if ui
                    .add_enabled(self.source_change.is_none(), egui::Button::new(action))
                    .clicked()
                {
                    let pages = self.ocr_pages.clone();
                    self.source_change =
                        Some(worker(ui.ctx(), move || pages.set_source(page, !selected)));
                    ui.close_menu();
                }
            }
        }
        let mut choice = None;
        if ui.button("Save page text…").clicked() {
            choice = Some(("txt", None));
        }
        if ui.button("Save page as PNG…").clicked() {
            choice = Some(("png", None));
        }
        match self
            .images
            .as_ref()
            .filter(|(p, _)| *p == page)
            .map(|(_, data)| data)
        {
            Some(Ok(sizes)) => {
                egui::ScrollArea::vertical()
                    .max_height(280.)
                    .show(ui, |ui| {
                        crate::keyboard::scroll_region(ui, "Scroll images");
                        for (i, [w, h]) in sizes.iter().enumerate() {
                            if ui
                                .button(format!("Save image {} · {w} × {h}…", i + 1))
                                .clicked()
                            {
                                choice = Some(("png", Some(i)));
                            }
                        }
                    });
            }
            Some(Err(message)) => {
                ui.label(message);
            }
            None => {
                ui.spinner();
                if self.listing.is_none() {
                    let engine = engine.clone();
                    self.listing = Some(worker(ui.ctx(), move || {
                        (
                            page,
                            engine
                                .lock()
                                .map_err(|e| e.to_string())
                                .and_then(|d| d.image_sizes(page)),
                        )
                    }));
                }
            }
        }
        if let Some((ext, image)) = choice {
            let ocr = self.ocr_pages.clone();
            let engine = engine.clone();
            self.content = Some(worker(ui.ctx(), move || {
                let doc = engine.lock().map_err(|e| e.to_string())?;
                let (name, bytes) = if let Some(index) = image {
                    (
                        format!("Page {number} image {}.png", index + 1),
                        doc.image_png(page, index)?,
                    )
                } else if ext == "txt" {
                    let text = ocr.text(page, doc.search_text(page)?);
                    if text.trim().is_empty() {
                        return Err(
                            "This page has no text to save. Recognize it or save it as PNG.".into(),
                        );
                    }
                    (format!("Page {number}.txt"), text.as_bytes().to_vec())
                } else {
                    (format!("Page {number}.png"), doc.page_png(page)?)
                };
                Ok(FileContent { name, bytes })
            }));
            ui.close_menu();
        }
    }

    pub fn poll(
        &mut self,
        ctx: &egui::Context,
        book: &Path,
        options: &mut crate::options::Options,
    ) -> Result<()> {
        if self
            .range
            .as_mut()
            .is_some_and(|r| r.show(ctx, book, options.copy_with_source, &mut self.range_write))
        {
            self.range = None;
        }
        if let Some(update) = self
            .source_change
            .as_ref()
            .and_then(|job| job.try_recv().ok())
        {
            self.source_change = None;
            update?;
        }
        if let Some(done) = self.range_write.as_ref().and_then(progress::Job::poll) {
            self.range_write = None;
            self.export_notice = Some(done?);
        }
        if let Some(page) = self.recognition.poll(ctx, &self.ocr_pages, options)? {
            self.recognized = Some(page);
        }
        if let Some((page, recognized)) = self
            .recognized
            .and_then(|p| self.ocr_pages.get(p).map(|text| (p, text)))
        {
            let text = recognized.text.as_str();
            let modal = egui::Modal::new("recognized text".into()).show(ctx, |ui| {
                ui.heading(format!("Recognized text · Page {}", page + 1));
                egui::ScrollArea::vertical()
                    .max_height(ctx.screen_rect().height() * 0.5)
                    .show(ui, |ui| {
                        ui.set_max_width(520.);
                        ui.label(text);
                    });
                if ui.button("Copy page text").clicked() {
                    self.copied = Some((page, text.to_owned()));
                    return true;
                }
                ui.button("Close").clicked()
            });
            if modal.inner || modal.should_close() {
                self.recognized = None;
            }
        }
        let mut region_file = None;
        if let Some(region) = &mut self.region {
            match region.show(
                ctx,
                options,
                &book.file_name().unwrap_or_default().to_string_lossy(),
            ) {
                Ok(region::Event::Pending) => (),
                Ok(region::Event::Draw) => {
                    self.region = None;
                    self.draw_region = true;
                }
                Ok(region::Event::Close) => self.region = None,
                Ok(region::Event::Output(output)) => {
                    self.region = None;
                    match output {
                        region::Output::File(file) => region_file = Some(Ok(file)),
                        region::Output::Image(image) => ctx.copy_image(image),
                        region::Output::Text(page, text) => self.copied = Some((page, text)),
                    }
                }
                Err(err) => {
                    self.region = None;
                    return Err(err);
                }
            }
        }
        if let Some(status) = self.writing.as_ref().and_then(|job| job.try_recv().ok()) {
            self.writing = None;
            status?;
        }
        let Some(result) =
            region_file.or_else(|| self.content.as_ref().and_then(|job| job.try_recv().ok()))
        else {
            return Ok(());
        };
        self.content = None;
        let file = result?;
        let stem: String = book
            .file_stem()
            .unwrap_or_default()
            .to_string_lossy()
            .chars()
            .take(48)
            .map(|c| {
                if c.is_alphanumeric() || matches!(c, ' ' | '-' | '_') {
                    c
                } else {
                    '_'
                }
            })
            .collect();
        let name = format!("{stem} - {}", file.name);
        let Some(destination) = tinyfiledialogs::save_file_dialog("Save extracted content", &name)
        else {
            return Ok(());
        };
        let path = std::path::PathBuf::from(destination);
        if path.canonicalize().is_ok_and(|p| p == book) {
            return Err("Choose a different file from the open book".into());
        }
        self.writing = Some(worker(ctx, move || {
            let write = || -> std::io::Result<()> {
                let mut tmp =
                    tempfile::NamedTempFile::new_in(path.parent().unwrap_or(Path::new(".")))?;
                tmp.write_all(&file.bytes)?;
                tmp.persist(path)?;
                Ok(())
            };
            write().map_err(|e| e.to_string())
        }));
        Ok(())
    }
}
