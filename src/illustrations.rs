use eframe::egui;
use reader_core::{Figure, Resources};
use std::collections::VecDeque;
use std::sync::mpsc::{self, Receiver};

type Key = (usize, usize);
type ImageResult = reader_core::Result<egui::ColorImage>;

/// A single background decoder per cache bounds peak memory on illustrated pages.
#[derive(Default)]
struct Images {
    pending: Option<(Key, Receiver<ImageResult>)>,
    cached: VecDeque<(Key, reader_core::Result<egui::TextureHandle>)>,
}

impl Images {
    fn get(
        &mut self,
        ctx: &egui::Context,
        resources: &Resources,
        key: Key,
        figure: &Figure,
        full: bool,
    ) -> Option<&reader_core::Result<egui::TextureHandle>> {
        let ready = self
            .pending
            .as_ref()
            .and_then(|(_, job)| match job.try_recv() {
                Ok(image) => Some(image),
                Err(mpsc::TryRecvError::Disconnected) => {
                    Some(Err("Illustration worker stopped".into()))
                }
                Err(mpsc::TryRecvError::Empty) => None,
            });
        if let Some(result) = ready {
            let id = self.pending.take().unwrap().0;
            let image =
                result.map(|im| ctx.load_texture("illustration", im, egui::TextureOptions::LINEAR));
            self.cached.push_back((id, image));
            if self.cached.len() > if full { 1 } else { 8 } {
                self.cached.pop_front();
            }
            ctx.request_repaint();
        }
        if let Some((_, image)) = self.cached.iter().find(|(k, _)| *k == key) {
            return Some(image);
        }
        if self.pending.is_none() {
            let (send, recv) = mpsc::channel();
            self.pending = Some((key, recv));
            let path = figure.path.clone();
            let resources = resources.clone();
            let ctx = ctx.clone();
            std::thread::spawn(move || {
                let result = resources
                    .image(&path)
                    .and_then(|b| crate::comic::decode(&b, if full { 2048 } else { 1024 }));
                let _ = send.send(result);
                ctx.request_repaint();
            });
        }
        None
    }
}

#[derive(Default)]
pub struct Illustrations {
    full: Images,
    inline: Images,
    zoomed: Option<Key>,
    pub expanded: Option<Key>,
}
impl Illustrations {
    pub fn show(&mut self, ui: &mut egui::Ui, resources: &Resources, key: Key, figure: &Figure) {
        let Some(image) = self.full.get(ui.ctx(), resources, key, figure, true) else {
            ui.spinner();
            return;
        };
        ui.label(&figure.label);
        match image {
            Err(message) => {
                ui.label(message);
            }
            Ok(texture) => {
                let size = texture.size_vec2();
                let avail = ui.available_size();
                let fit = (avail.x / size.x).min(avail.y / size.y).max(0.01);
                let scale = if self.zoomed == Some(key) {
                    (avail.x / size.x).max(fit * 2.)
                } else {
                    fit
                };
                egui::ScrollArea::both()
                    .id_salt(("figure", key))
                    .show(ui, |ui| {
                        crate::keyboard::scroll_region(ui, "Pan illustration");
                        let picture = egui::Image::new((texture.id(), size * scale))
                            .sense(egui::Sense::click());
                        if ui.add(picture).on_hover_text("Click to zoom").clicked() {
                            self.zoomed = (self.zoomed != Some(key)).then_some(key);
                        }
                    });
            }
        }
    }
    pub fn paint(
        &mut self,
        ui: &egui::Ui,
        resources: &Resources,
        key: Key,
        figure: &Figure,
        rect: egui::Rect,
    ) {
        match self.inline.get(ui.ctx(), resources, key, figure, false) {
            Some(Ok(tex)) => {
                let size = tex.size_vec2();
                let scale = (rect.width() / size.x).min(rect.height() / size.y);
                let dest = egui::Rect::from_center_size(rect.center(), size * scale);
                ui.painter().image(
                    tex.id(),
                    dest,
                    egui::Rect::from_min_max(egui::pos2(0., 0.), egui::pos2(1., 1.)),
                    egui::Color32::WHITE,
                );
                if ui
                    .interact(
                        dest,
                        ui.id().with(("inline figure", key)),
                        egui::Sense::click(),
                    )
                    .on_hover_text("Enlarge illustration")
                    .clicked()
                {
                    self.expanded = Some(key);
                    self.zoomed = None;
                }
            }
            Some(Err(_)) => {
                ui.painter().text(
                    rect.center(),
                    egui::Align2::CENTER_CENTER,
                    &figure.label,
                    egui::FontId::default(),
                    ui.visuals().text_color(),
                );
            }
            None => (),
        }
    }
    pub fn preview(&mut self, ctx: &egui::Context, resources: &Resources, figures: &[Figure]) {
        let Some(key) = self.expanded else { return };
        let modal = egui::Modal::new("expanded EPUB illustration".into()).show(ctx, |ui| {
            let size = ctx.screen_rect().size() * 0.8;
            ui.set_width(size.x);
            let close = ui.button("Back to passage").clicked();
            if let Some(figure) = figures.get(key.1) {
                ui.allocate_ui(size, |ui| self.show(ui, resources, key, figure));
            }
            close
        });
        if modal.inner || modal.should_close() {
            self.expanded = None;
        }
    }
}
