use super::{worker, Engine, FileContent, Result};
use eframe::egui;
use reader_pdf::Raster;
use std::sync::mpsc::Receiver;

enum Action {
    Figure,
    CopyImage,
    SavePng,
    CopyText,
}

pub(super) enum Output {
    Image(egui::ColorImage),
    File(FileContent),
    Text(usize, String),
}
enum Prepared {
    Output(Output),
    Figure(Vec<u8>, String, String),
}
pub(super) struct Region {
    figure: Option<(Vec<u8>, String, String)>,
    engine: Engine,
    ocr: reader_core::ocr::Pages,
    page: usize,
    preview: Option<Receiver<Result<(Raster, [f32; 2])>>>,
    page_size: Option<[f32; 2]>,
    texture: Option<egui::TextureHandle>,
    bounds: [f32; 4],
    preference_error: String,
    drag: Option<super::region_preview::Drag>,
    job: Option<Receiver<Result<Prepared>>>,
}
pub(super) enum Event {
    Draw,
    Close,
    Output(Output),
    Pending,
}

impl Region {
    pub fn new(
        ctx: &egui::Context,
        engine: &Engine,
        page: usize,
        bounds: [f32; 4],
        ocr: reader_core::ocr::Pages,
    ) -> Self {
        let doc = engine.clone();
        let preview = worker(ctx, move || {
            let doc = doc.lock().map_err(|e| e.to_string())?;
            Ok((doc.render(page, 768)?, doc.page_size(page)?))
        });
        Self {
            figure: None,
            engine: engine.clone(),
            ocr,
            page,
            preview: Some(preview),
            page_size: None,
            texture: None,
            bounds: bounds.map(|v| v * 100.),
            preference_error: String::new(),
            drag: None,
            job: None,
        }
    }

    pub fn show(
        &mut self,
        ctx: &egui::Context,
        options: &mut crate::options::Options,
        filename: &str,
    ) -> Result<Event> {
        if let Some(result) = self.preview.as_ref().and_then(|r| r.try_recv().ok()) {
            self.preview = None;
            let (raster, size) = result?;
            self.page_size = Some(size);
            let image = egui::ColorImage::from_rgba_unmultiplied(
                [raster.width, raster.height],
                &raster.rgba,
            );
            self.texture = Some(ctx.load_texture("region preview", image, Default::default()));
        }
        if let Some(result) = self.job.as_ref().and_then(|r| r.try_recv().ok()) {
            self.job = None;
            match result? {
                Prepared::Figure(png, caption, reference) => {
                    self.figure = Some((png, caption, reference))
                }
                Prepared::Output(output) => return Ok(Event::Output(output)),
            }
        }
        if let Some((png, caption, reference)) = &mut self.figure {
            let modal = egui::Modal::new("figure with source".into()).show(ctx, |ui| {
                ui.set_width(390.);
                ui.heading("Copy figure with source");
                if let Some(texture) = &self.texture {
                    let [l, t, r, b] = self.bounds.map(|x| x / 100.);
                    let uv = egui::Rect::from_min_max(egui::pos2(l, t), egui::pos2(r, b));
                    let size = texture.size_vec2() * uv.size();
                    let k = (ui.available_width() / size.x)
                        .min(ctx.screen_rect().height() * 0.32 / size.y);
                    ui.add(egui::Image::new(texture).uv(uv).fit_to_exact_size(size * k));
                }
                ui.label("Caption");
                ui.text_edit_multiline(caption);
                ui.label(reference.as_str());
                (
                    ui.button("Copy figure, caption and source").clicked(),
                    ui.button("Back").clicked(),
                )
            });
            if modal.inner.0 {
                use base64::Engine;
                let image = base64::engine::general_purpose::STANDARD.encode(png);
                let escape = |s: &str| {
                    s.replace('&', "&amp;")
                        .replace('<', "&lt;")
                        .replace('>', "&gt;")
                        .replace('\n', "<br>")
                };
                let html=format!("<figure><img alt='Figure' src='data:image/png;base64,{image}'><figcaption>{}<br>{}</figcaption></figure>",escape(caption),escape(reference));
                let text = format!("{}\n{}", caption.trim(), reference);
                thread_local! {static CLIP:std::cell::RefCell<Option<arboard::Clipboard>>=const{std::cell::RefCell::new(None)};}
                CLIP.with(|cell| {
                    let mut clip = cell.borrow_mut();
                    if clip.is_none() {
                        *clip = Some(arboard::Clipboard::new()?);
                    }
                    clip.as_mut().unwrap().set_html(html, Some(text))
                })
                .map_err(|e| e.to_string())?;
                return Ok(Event::Close);
            }
            if modal.inner.1 || modal.should_close() {
                self.figure = None;
            }
            return Ok(Event::Pending);
        }
        let mut resolution = options.crop_resolution();
        let mut close = false;
        let mut draw = false;
        let modal = egui::Modal::new("pdf-region".into()).show(ctx, |ui| {
            ui.set_width((ctx.screen_rect().width() * 0.82).min(520.));
            ui.heading(format!("Select region · Page {}", self.page + 1));
            if let Some(texture) = &self.texture {
                ui.vertical_centered(|ui| {
                    super::region_preview::show(ui, texture, &mut self.bounds, &mut self.drag)
                });
            } else {
                ui.spinner();
            }
            ui.horizontal_wrapped(|ui| {
                for (value, label) in self
                    .bounds
                    .iter_mut()
                    .zip(["Left", "Top", "Right", "Bottom"])
                {
                    ui.horizontal(|ui| {
                        let caption = ui.label(label);
                        ui.add(egui::DragValue::new(value).range(0.0..=100.0).suffix("%"))
                            .labelled_by(caption.id);
                    });
                }
            });
            ui.horizontal_wrapped(|ui| {
                let caption = ui.label("Image detail");
                egui::ComboBox::from_id_salt("region resolution")
                    .selected_text(format!("{} px page", resolution))
                    .show_ui(ui, |ui| {
                        for edge in [1024, 2048, 4096] {
                            ui.selectable_value(&mut resolution, edge, format!("{edge} px page"));
                        }
                    })
                    .response
                    .labelled_by(caption.id);
                if resolution != options.crop_resolution() {
                    self.preference_error = options
                        .set_crop_resolution(resolution)
                        .err()
                        .map(|e| format!("Could not save image detail: {e}"))
                        .unwrap_or_default();
                }
                let bounds = self.bounds.map(|v| v / 100.);
                if let Some(pixels) = self.page_size.and_then(|size| {
                    reader_core::extraction::crop::raster_size(size, resolution).ok()
                }) {
                    if reader_core::extraction::crop::valid(bounds) {
                        let [l, t, r, b] = reader_core::extraction::crop::pixels(bounds, pixels);
                        ui.label(format!("{} × {} px", r - l, b - t));
                    }
                }
            });
            if !self.preference_error.is_empty() {
                ui.label(&self.preference_error);
            }
            let [l, t, r, b] = self.bounds;
            ui.add_enabled_ui(self.job.is_none() && l < r && t < b, |ui| {
                ui.horizontal(|ui| {
                    let mut action = None;
                    if ui.button("Copy image").clicked() {
                        action = Some(Action::CopyImage);
                    }
                    if ui.button("Copy figure with source…").clicked() {
                        action = Some(Action::Figure);
                    }
                    if ui.button("Save PNG…").clicked() {
                        action = Some(Action::SavePng);
                    }
                    if ui.button("Copy text").clicked() {
                        action = Some(Action::CopyText);
                    }
                    if let Some(action) = action {
                        let ocr = self.ocr.clone();
                        let (engine, page, resolution) =
                            (self.engine.clone(), self.page, resolution);
                        let bounds = self.bounds.map(|v| v / 100.);
                        let filename = filename.to_owned();
                        self.job = Some(worker(ctx, move || {
                            let doc = engine.lock().map_err(|e| e.to_string())?;
                            if matches!(action, Action::CopyText) {
                                let text = doc.region_passage(page, bounds, &ocr)?;
                                if text.trim().is_empty() {
                                    return Err(
                                        "The selected region contains no selectable text.".into()
                                    );
                                }
                                return Ok(Prepared::Output(Output::Text(page, text)));
                            }
                            let raster = doc.region(page, bounds, resolution)?;
                            if matches!(action, Action::Figure) {
                                let [l, _, r, b] = bounds;
                                let caption = if b < 1. {
                                    doc.region_passage(page, [l, b, r, (b + 0.12).min(1.)], &ocr)
                                        .unwrap_or_default()
                                } else {
                                    String::new()
                                };
                                let label = doc.page_info(page)?.label;
                                let source = format!(
                                    "{} · {}",
                                    reader_core::citation::bibliography(
                                        doc.details(),
                                        &filename,
                                        true
                                    ),
                                    reader_core::citation::pdf_location(
                                        page,
                                        &label,
                                        doc.contents()
                                    )
                                );
                                return Ok(Prepared::Figure(raster.png()?, caption, source));
                            }
                            drop(doc);
                            if matches!(action, Action::SavePng) {
                                return Ok(Prepared::Output(Output::File(FileContent {
                                    name: format!("Page {} region.png", page + 1),
                                    bytes: raster.png()?,
                                })));
                            }
                            Ok(Prepared::Output(Output::Image(
                                egui::ColorImage::from_rgba_unmultiplied(
                                    [raster.width, raster.height],
                                    &raster.rgba,
                                ),
                            )))
                        }));
                    }
                });
            });
            ui.horizontal(|ui| {
                draw = ui.button("Draw on reading page").clicked();
                close = ui.button("Cancel").clicked();
            });
        });
        Ok(if draw {
            Event::Draw
        } else if close || modal.should_close() {
            Event::Close
        } else {
            Event::Pending
        })
    }
}
