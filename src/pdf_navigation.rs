use crate::book::Engine;
use eframe::egui;
use reader_pdf::{Destination, PageInfo};
use std::{ops::Range, sync::mpsc};

pub(crate) fn task<T: Send + 'static>(
    ctx: &egui::Context,
    work: impl FnOnce() -> T + Send + 'static,
) -> mpsc::Receiver<T> {
    let (send, recv) = mpsc::channel();
    let wake = ctx.clone();
    std::thread::spawn(move || {
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(work));
        if let Ok(value) = result {
            let _ = send.send(value);
        }
        drop(send);
        wake.request_repaint();
    });
    recv
}

#[derive(Default)]
pub struct Navigation {
    first: usize,
    pages: Vec<PageInfo>,
    loading: Option<mpsc::Receiver<(usize, Vec<PageInfo>)>>,
    jump: Option<mpsc::Receiver<Result<Option<Destination>, String>>>,
    input: String,
    pub dialog: bool,
    focus: bool,
}

impl Navigation {
    pub fn visible(&mut self, ctx: &egui::Context, engine: &Engine, visible: Range<usize>) {
        if let Some(result) = crate::jobs::poll(&mut self.loading) {
            if let Ok(pages) = result {
                (self.first, self.pages) = pages;
            }
        }
        if self.loading.is_none()
            && (self.first != visible.start || self.pages.len() != visible.len())
        {
            let engine = engine.clone();
            self.loading = Some(task(ctx, move || {
                let first = visible.start;
                let pages = visible
                    .map(|i| {
                        engine
                            .lock()
                            .ok()
                            .and_then(|doc| doc.page_info(i).ok())
                            .unwrap_or_default()
                    })
                    .collect();
                (first, pages)
            }));
        }
    }

    pub fn info(&self, page: usize) -> Option<&PageInfo> {
        self.pages.get(page.checked_sub(self.first)?)
    }

    pub fn link_area(
        &mut self,
        ui: &mut egui::Ui,
        engine: &Engine,
        page: usize,
        rect: egui::Rect,
        hit: &egui::Response,
    ) {
        let Some(mouse) = ui.ctx().pointer_hover_pos().filter(|p| rect.contains(*p)) else {
            return;
        };
        let fraction = (mouse - rect.min) / rect.size();
        let point = [fraction.x, fraction.y];
        let known = self.info(page);
        if known.is_some_and(|info| {
            !info
                .links
                .iter()
                .any(|[l, t, r, b]| (*l..=*r).contains(&point[0]) && (*t..=*b).contains(&point[1]))
        }) {
            return;
        }
        if known.is_some() && hit.hovered() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        if hit.clicked() {
            self.follow(ui.ctx(), engine, page, point);
        }
    }

    pub fn follow(&mut self, ctx: &egui::Context, engine: &Engine, page: usize, point: [f32; 2]) {
        let engine = engine.clone();
        self.jump = Some(task(ctx, move || {
            engine
                .lock()
                .map_err(|e| e.to_string())?
                .link_at(page, point)
        }));
    }

    pub fn open_dialog(&mut self, current: usize) {
        self.input = self
            .info(current)
            .map(|p| p.label.clone())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| format!("#{}", current + 1));
        self.dialog = true;
        self.focus = true;
    }

    pub fn show_dialog(&mut self, ctx: &egui::Context, engine: &Engine) {
        if !self.dialog {
            return;
        }
        let mut submit = false;
        let modal = egui::Modal::new("go to pdf page".into()).show(ctx, |ui| {
            ui.heading("Go to PDF page");
            ui.label("Enter a printed label or a file page (for example, #12).");
            let mut field = egui::TextEdit::singleline(&mut self.input).show(ui);
            if std::mem::take(&mut self.focus) {
                use egui::text::{CCursor, CCursorRange};
                field.response.request_focus();
                field.state.cursor.set_char_range(Some(CCursorRange::two(
                    CCursor::new(0),
                    CCursor::new(self.input.chars().count()),
                )));
                field.state.store(ctx, field.response.id);
            }
            submit = field.response.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            ui.horizontal(|ui| {
                submit |= ui
                    .add_enabled(!self.input.trim().is_empty(), egui::Button::new("Go"))
                    .clicked();
                if ui.button("Cancel").clicked() {
                    self.dialog = false;
                }
            });
        });
        if submit && !self.input.trim().is_empty() {
            self.go_to(ctx, engine.clone());
            self.dialog = false;
        } else if modal.should_close() {
            self.dialog = false;
        }
    }

    fn go_to(&mut self, ctx: &egui::Context, engine: Engine) {
        let query = self.input.clone();
        self.jump = Some(task(ctx, move || {
            engine
                .lock()
                .map_err(|e| e.to_string())?
                .resolve_page(&query)
                .map(|page| Some(Destination { page, point: None }))
        }));
    }

    pub fn cancel(&mut self) {
        self.jump = None;
    }

    pub fn destination(&mut self) -> Option<Result<Option<Destination>, String>> {
        crate::jobs::result(&mut self.jump)
    }
}
