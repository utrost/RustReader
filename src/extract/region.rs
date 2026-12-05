use super::{worker, Engine, FileContent, Result};
use eframe::egui;
use reader_pdf::Raster;
use std::sync::mpsc::Receiver;

enum Action {
    CopyImage,
    SavePng,
    CopyText,
}

pub(super) enum Output {
    Image(egui::ColorImage),
    File(FileContent),
    Text(usize, String),
}
pub(super) struct Region {
    engine: Engine,
    ocr: reader_core::ocr::Pages,
    page: usize,
    preview: Option<Receiver<Result<Raster>>>,
    texture: Option<egui::TextureHandle>,
    bounds: [f32; 4],
    resolution: u16,
    drag: Option<super::region_preview::Drag>,
    job: Option<Receiver<Result<Output>>>,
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
            doc.lock().map_err(|e| e.to_string())?.render(page, 768)
        });
        Self {
            engine: engine.clone(),
            ocr,
            page,
            preview: Some(preview),
            texture: None,
            bounds: bounds.map(|v| v * 100.),
            resolution: 2048,
            drag: None,
            job: None,
        }
    }

    pub fn show(&mut self, ctx: &egui::Context) -> Result<Event> {
        if let Some(result) = self.preview.as_ref().and_then(|r| r.try_recv().ok()) {
            self.preview = None;
            let raster = result?;
            let image = egui::ColorImage::from_rgba_unmultiplied(
                [raster.width, raster.height],
                &raster.rgba,
            );
            self.texture = Some(ctx.load_texture("region preview", image, Default::default()));
        }
        if let Some(result) = self.job.as_ref().and_then(|r| r.try_recv().ok()) {
            self.job = None;
            return result.map(Event::Output);
        }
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
                    .selected_text(format!("{} px page", self.resolution))
                    .show_ui(ui, |ui| {
                        for edge in [1024, 2048, 4096] {
                            ui.selectable_value(
                                &mut self.resolution,
                                edge,
                                format!("{edge} px page"),
                            );
                        }
                    })
                    .response
                    .labelled_by(caption.id);
                if let Some(texture) = &self.texture {
                    let p = texture.size_vec2();
                    let scale = f32::from(self.resolution) / p.x.max(p.y);
                    let [l, t, r, b] = self.bounds;
                    if l < r && t < b {
                        ui.label(format!(
                            "≈ {} × {} px",
                            ((r - l) * p.x * scale / 100.).round() as usize,
                            ((b - t) * p.y * scale / 100.).round() as usize
                        ));
                    }
                }
            });
            let [l, t, r, b] = self.bounds;
            ui.add_enabled_ui(self.job.is_none() && l < r && t < b, |ui| {
                ui.horizontal(|ui| {
                    let mut action = None;
                    if ui.button("Copy image").clicked() {
                        action = Some(Action::CopyImage);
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
                            (self.engine.clone(), self.page, self.resolution);
                        let bounds = self.bounds.map(|v| v / 100.);
                        self.job = Some(worker(ctx, move || {
                            let doc = engine.lock().map_err(|e| e.to_string())?;
                            if matches!(action, Action::CopyText) {
                                let text = doc.region_passage(page, bounds, &ocr)?;
                                if text.trim().is_empty() {
                                    return Err(
                                        "The selected region contains no selectable text.".into()
                                    );
                                }
                                return Ok(Output::Text(page, text));
                            }
                            let raster = doc.region(page, bounds, resolution)?;
                            drop(doc);
                            if matches!(action, Action::SavePng) {
                                return Ok(Output::File(FileContent {
                                    name: format!("Page {} region.png", page + 1),
                                    bytes: raster.png()?,
                                }));
                            }
                            Ok(Output::Image(egui::ColorImage::from_rgba_unmultiplied(
                                [raster.width, raster.height],
                                &raster.rgba,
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
