use crate::{book::Engine, visible_pages, Chapter, Document, Position};
use eframe::egui;
use reader_core::Result;
use std::{
    io::Write,
    path::Path,
    sync::mpsc::{self, Receiver},
};

struct FileContent {
    name: String,
    bytes: Vec<u8>,
}
type Images = (usize, Result<Vec<[i32; 2]>>);
#[derive(Default)]
pub struct Extract {
    listing: Option<Receiver<Images>>,
    spread_page: Option<usize>,
    images: Option<Images>,
    content: Option<Receiver<Result<FileContent>>>,
    writing: Option<Receiver<Result<()>>>,
}

fn worker<T: Send + 'static>(
    ctx: &egui::Context,
    job: impl FnOnce() -> T + Send + 'static,
) -> Receiver<T> {
    let ctx = ctx.clone();
    let (send, recv) = mpsc::channel();
    std::thread::spawn(move || {
        let _ = send.send(job());
        ctx.request_repaint();
    });
    recv
}

impl Extract {
    pub fn metadata_button(&mut self, ui: &mut egui::Ui, path: &Path) {
        if ui
            .add_enabled(
                self.content.is_none() && self.writing.is_none(),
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

    pub fn menu(&mut self, ui: &mut egui::Ui, doc: &Document, chapter: &Chapter, pos: &Position) {
        if self.content.is_some() || self.writing.is_some() {
            ui.label("Saving…");
            return;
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
                self.pdf(ui, engine, page);
            }
            _ => (),
        }
    }

    fn pdf(&mut self, ui: &mut egui::Ui, engine: &Engine, page: usize) {
        if let Some(done) = self.listing.as_ref().and_then(|job| job.try_recv().ok()) {
            self.images = Some(done);
            self.listing = None;
        }
        let number = page + 1;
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
            let engine = engine.clone();
            self.content = Some(worker(ui.ctx(), move || {
                let doc = engine.lock().map_err(|e| e.to_string())?;
                let (name, bytes) = if let Some(index) = image {
                    (
                        format!("Page {number} image {}.png", index + 1),
                        doc.image_png(page, index)?,
                    )
                } else if ext == "txt" {
                    let text = doc.text(page)?;
                    if text.trim().is_empty() {
                        return Err(
                            "This page has no embedded text. Choose Save page as PNG.".into()
                        );
                    }
                    (format!("Page {number}.txt"), text.into_bytes())
                } else {
                    (format!("Page {number}.png"), doc.page_png(page)?)
                };
                Ok(FileContent { name, bytes })
            }));
            ui.close_menu();
        }
    }

    pub fn poll(&mut self, ctx: &egui::Context, book: &Path) -> Result<()> {
        if let Some(status) = self.writing.as_ref().and_then(|job| job.try_recv().ok()) {
            self.writing = None;
            status?;
        }
        let Some(result) = self.content.as_ref().and_then(|job| job.try_recv().ok()) else {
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
