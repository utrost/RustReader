use crate::{book::Pdf, comic, Document};
use eframe::egui::{self, ColorImage, TextureHandle};
use reader_core::Result;
use std::{collections::BTreeMap, path::Path, sync::mpsc};

const EDGE: usize = 160;
const ROW: f32 = 94.;

#[derive(Default)]
pub struct Thumbnails {
    pub open: bool,
    center: bool,
    cache: BTreeMap<usize, Result<TextureHandle>>,
    pending: Option<mpsc::Receiver<(usize, Result<ColorImage>)>>,
}

impl Thumbnails {
    pub fn toggle(&mut self) {
        self.open = !self.open;
        self.center = self.open;
        if !self.open {
            self.cache.clear();
        }
    }

    pub fn show(
        &mut self,
        ctx: &egui::Context,
        doc: &Document,
        path: &Path,
        current: usize,
    ) -> Option<usize> {
        if let Some((page, image)) = self.pending.as_ref().and_then(|job| job.try_recv().ok()) {
            self.pending = None;
            self.cache.insert(
                page,
                image.map(|im| {
                    ctx.load_texture(
                        format!("Thumbnail {}", page + 1),
                        im,
                        egui::TextureOptions::LINEAR,
                    )
                }),
            );
        }
        let mut jump = None;
        let mut request = None;
        egui::SidePanel::left("page thumbnails")
            .default_width(160.)
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.heading("Pages");
                    if ui.button("Close").clicked() {
                        self.toggle();
                    }
                });
                let mut list = egui::ScrollArea::vertical();
                if std::mem::take(&mut self.center) {
                    list = list.vertical_scroll_offset(
                        (current as f32 * (ROW + ui.spacing().item_spacing.y)
                            - ui.available_height() / 2.)
                            .max(0.),
                    );
                }
                list.show_rows(ui, ROW, doc.page_count(), |ui, range| {
                    crate::keyboard::scroll_region(ui, "Scroll page thumbnails");
                    self.cache.retain(|page, _| {
                        *page >= range.start.saturating_sub(12)
                            && *page < range.end.saturating_add(12)
                    });
                    for page in range {
                        let row = ui.allocate_ui_with_layout(
                            egui::vec2(ui.available_width(), ROW),
                            egui::Layout::left_to_right(egui::Align::Center),
                            |ui| {
                                let space = egui::vec2(80., ROW - 6.);
                                let (rect, _) = ui.allocate_exact_size(space, egui::Sense::hover());
                                match self.cache.get(&page) {
                                    Some(Ok(image)) => {
                                        egui::Image::new(image)
                                            .maintain_aspect_ratio(true)
                                            .shrink_to_fit()
                                            .paint_at(ui, centered(rect, image.size_vec2()));
                                    }
                                    Some(Err(_)) => {
                                        ui.painter().text(
                                            rect.center(),
                                            egui::Align2::CENTER_CENTER,
                                            "Unavailable",
                                            egui::FontId::proportional(11.),
                                            ui.visuals().text_color(),
                                        );
                                    }
                                    None => {
                                        request.get_or_insert(page);
                                    }
                                }
                                ui.label(format!("{}", page + 1));
                            },
                        );
                        let item = ui
                            .interact(row.response.rect, ui.id().with(page), egui::Sense::click())
                            .on_hover_text(format!("Go to page {}", page + 1));
                        if page == current || item.hovered() || item.has_focus() {
                            ui.painter().rect_stroke(
                                item.rect,
                                2.,
                                ui.visuals().selection.stroke,
                                egui::StrokeKind::Inside,
                            );
                        }
                        if item.clicked() {
                            jump = Some(page);
                        }
                    }
                });
            });
        if self.open && self.pending.is_none() {
            if let Some(page) = request {
                self.start(ctx, doc, path, page);
            }
        }
        jump
    }

    fn start(&mut self, ctx: &egui::Context, doc: &Document, path: &Path, page: usize) {
        let pdf = if let Document::Pdf(p) = doc {
            p.engine.clone()
        } else {
            None
        };
        let comic = if let Document::Comic(c) = doc {
            Some(c.clone())
        } else {
            None
        };
        let path = path.to_owned();
        let ctx = ctx.clone();
        let (send, recv) = mpsc::channel();
        self.pending = Some(recv);
        std::thread::spawn(move || {
            let image = if let Some(engine) = pdf {
                engine
                    .lock()
                    .map_err(|e| e.to_string())
                    .and_then(|pdf| pdf.render(page, EDGE as u16))
                    .map(|r| ColorImage::from_rgba_unmultiplied([r.width, r.height], &r.rgba))
            } else if let Some(book) = comic {
                book.page_bytes(page)
                    .and_then(|bytes| comic::decode(&bytes, EDGE))
            } else {
                Pdf::render_at(&path, page, EDGE)
            };
            let _ = send.send((page, image));
            ctx.request_repaint();
        });
    }
}
fn centered(rect: egui::Rect, size: egui::Vec2) -> egui::Rect {
    let scale = (rect.width() / size.x).min(rect.height() / size.y);
    egui::Rect::from_center_size(rect.center(), size * scale)
}
