use crate::pdf_navigation::task;
use eframe::egui;
use reader_core::{
    saved_searches::{self, SavedSearch},
    Result,
};
use std::{
    path::PathBuf,
    sync::mpsc::{Receiver, TryRecvError},
};

pub struct Saved {
    path: PathBuf,
    entries: Vec<SavedSearch>,
    loading: Option<Receiver<Result<Vec<SavedSearch>>>>,
    error: String,
}
impl Saved {
    pub fn open(path: PathBuf, ctx: &egui::Context) -> Self {
        let read = path.clone();
        Self {
            path,
            entries: Vec::new(),
            loading: Some(task(ctx, move || saved_searches::list(&read))),
            error: String::new(),
        }
    }
    fn update(&mut self, ctx: &egui::Context, search: SavedSearch, add: bool) {
        let path = self.path.clone();
        self.error.clear();
        self.loading = Some(task(ctx, move || {
            saved_searches::update(&path, search, add)
        }));
    }
    pub fn show(
        &mut self,
        ctx: &egui::Context,
        current: &SavedSearch,
        count: usize,
        pdf: bool,
    ) -> (bool, Option<SavedSearch>) {
        if let Some(result) = self.loading.as_ref().map(Receiver::try_recv) {
            match result {
                Ok(Ok(entries)) => {
                    self.entries = entries;
                    self.loading = None;
                }
                Ok(Err(err)) => {
                    self.error = err;
                    self.loading = None;
                }
                Err(TryRecvError::Disconnected) => {
                    self.error = "The saved-search task stopped.".into();
                    self.loading = None;
                }
                Err(TryRecvError::Empty) => (),
            }
        }
        let mut selected = None;
        let mut close = false;
        let mut remove = None;
        let modal = egui::Modal::new("saved searches".into()).show(ctx, |ui| {
            ui.set_width((ctx.screen_rect().width() * 0.72).min(510.));
            ui.heading("Saved searches");
            if self.loading.is_some() {
                ui.spinner();
            }
            if !self.error.is_empty() {
                ui.colored_label(ui.visuals().error_fg_color, &self.error);
            }
            ui.add_enabled_ui(self.loading.is_none(), |ui| {
                if !current.query.trim().is_empty() {
                    let already = self.entries.contains(current);
                    ui.add(egui::Label::new(&current.query).truncate())
                        .on_hover_text(&current.query);
                    ui.small(current.description(pdf));
                    if ui
                        .add_enabled(
                            !already,
                            egui::Button::new(if already {
                                "Current search saved"
                            } else {
                                "Save current search"
                            }),
                        )
                        .clicked()
                    {
                        self.update(ctx, current.clone(), true);
                    }
                    ui.separator();
                }
                if self.entries.is_empty() && self.loading.is_none() && self.error.is_empty() {
                    ui.label("No saved searches for this book.");
                }
                egui::ScrollArea::vertical()
                    .max_height((ctx.screen_rect().height() * 0.5).max(80.))
                    .show(ui, |ui| {
                        crate::keyboard::scroll_region(ui, "Scroll saved searches");
                        for (i, s) in self.entries.iter().enumerate() {
                            ui.push_id(i, |ui| {
                                ui.horizontal(|ui| {
                                    let space = (ui.available_width() - 75.).max(60.);
                                    let use_query = ui
                                        .add_enabled(
                                            s.available(count),
                                            egui::Button::new(s.query.as_str())
                                                .min_size(egui::vec2(space, 24.))
                                                .truncate(),
                                        )
                                        .on_hover_text(&s.query)
                                        .on_disabled_hover_text(
                                            "This range extends beyond the end of the book.",
                                        );
                                    if use_query.clicked() {
                                        selected = Some(s.clone());
                                    }
                                    if ui
                                        .button("Remove")
                                        .on_hover_text(format!("Remove {}", s.query))
                                        .clicked()
                                    {
                                        remove = Some(s.clone());
                                    }
                                });
                                ui.small(s.description(pdf));
                                ui.separator();
                            });
                        }
                    });
            });
            close = ui.button("Back to Find").clicked();
        });
        if let Some(s) = remove {
            self.update(ctx, s, false);
        }
        (
            close || modal.should_close() || selected.is_some(),
            selected,
        )
    }
}
