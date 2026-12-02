use eframe::egui;
use reader_core::{Figure, Resources};
use std::sync::mpsc::{self, Receiver};

type Key = (usize, usize);
type ImageResult = reader_core::Result<egui::ColorImage>;

#[derive(Default)]
pub struct Illustrations {
    pending: Option<(Key, Receiver<ImageResult>)>,
    current: Option<(Key, reader_core::Result<egui::TextureHandle>)>,
    zoomed: bool,
}

impl Illustrations {
    pub fn show(&mut self, ui: &mut egui::Ui, resources: &Resources, key: Key, figure: &Figure) {
        let ready = self
            .pending
            .as_ref()
            .and_then(|(id, rx)| match rx.try_recv() {
                Ok(image) => Some((*id, image)),
                Err(mpsc::TryRecvError::Disconnected) => {
                    Some((*id, Err("Illustration worker stopped".into())))
                }
                Err(mpsc::TryRecvError::Empty) => None,
            });
        if let Some((id, result)) = ready {
            self.pending = None;
            if id == key {
                self.current = Some((
                    id,
                    result.map(|image| {
                        ui.ctx()
                            .load_texture("illustration", image, egui::TextureOptions::LINEAR)
                    }),
                ));
            }
        }
        if self.current.as_ref().map(|(id, _)| *id) != Some(key) {
            self.current = None;
            if self.pending.is_none() {
                let (tx, rx) = mpsc::channel();
                self.pending = Some((key, rx));
                let resources = resources.clone();
                let path = figure.path.clone();
                let ctx = ui.ctx().clone();
                self.zoomed = false;
                std::thread::spawn(move || {
                    let result = resources
                        .image(&path)
                        .and_then(|b| crate::comic::decode(&b, 2048));
                    let _ = tx.send(result);
                    ctx.request_repaint();
                });
            }
            ui.spinner();
            return;
        }
        let (_, image) = self.current.as_ref().unwrap();
        ui.label(&figure.label);
        match image {
            Err(message) => {
                ui.label(message);
            }
            Ok(texture) => {
                let size = texture.size_vec2();
                let avail = ui.available_size();
                let fit = (avail.x / size.x).min(avail.y / size.y).max(0.01);
                let scale = if self.zoomed {
                    (avail.x / size.x).max(fit * 2.)
                } else {
                    fit
                };
                egui::ScrollArea::both()
                    .id_salt(("figure", key))
                    .show(ui, |ui| {
                        let picture = egui::Image::new((texture.id(), size * scale))
                            .sense(egui::Sense::click());
                        if ui.add(picture).on_hover_text("Click to zoom").clicked() {
                            self.zoomed = !self.zoomed;
                        }
                    });
            }
        }
    }
}
