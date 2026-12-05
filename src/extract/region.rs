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
    anchor: Option<[f32; 2]>,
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
            anchor: None,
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
            ui.heading(format!("Select region · Page {}", self.page + 1));
            if let Some(texture) = &self.texture {
                let size = texture.size_vec2();
                let screen = ctx.screen_rect().size();
                let scale = (screen.x * 0.72 / size.x)
                    .min(screen.y * 0.48 / size.y)
                    .min(1.0);
                let response = ui.add(
                    egui::Image::new(texture)
                        .fit_to_exact_size(size * scale)
                        .sense(egui::Sense::drag()),
                );
                let rect = response.rect;
                let unit = |pos: egui::Pos2| {
                    let p = (pos - rect.min) / rect.size();
                    [p.x.clamp(0., 1.) * 100., p.y.clamp(0., 1.) * 100.]
                };
                if response.drag_started() {
                    self.anchor = ui.input(|i| i.pointer.press_origin()).map(unit);
                }
                if let Some((a, b)) = self.anchor.zip(response.interact_pointer_pos().map(unit)) {
                    self.bounds = [
                        a[0].min(b[0]),
                        a[1].min(b[1]),
                        a[0].max(b[0]),
                        a[1].max(b[1]),
                    ];
                }
                if response.drag_stopped() {
                    self.anchor = None;
                }
                let point = |x, y| rect.min + rect.size() * egui::vec2(x / 100., y / 100.);
                let [l, t, r, b] = self.bounds;
                ui.painter().rect_stroke(
                    egui::Rect::from_two_pos(point(l, t), point(r, b)),
                    0.,
                    (2., egui::Color32::from_rgb(32, 132, 224)),
                    egui::StrokeKind::Inside,
                );
            } else {
                ui.spinner();
            }
            ui.horizontal_wrapped(|ui| {
                for (value, label) in self
                    .bounds
                    .iter_mut()
                    .zip(["Left", "Top", "Right", "Bottom"])
                {
                    let caption = ui.label(label);
                    ui.add(egui::DragValue::new(value).range(0.0..=100.0).suffix("%"))
                        .labelled_by(caption.id);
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
                                let mut text = doc.region_text(page, bounds)?;
                                if text.trim().is_empty() {
                                    if let Some(scanned) = ocr.get(page) {
                                        text = scanned.region(bounds);
                                    }
                                }
                                if text.trim().is_empty() {
                                    return Err(
                                        "The selected region contains no embedded text.".into()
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
