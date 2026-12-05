use crate::bookmarks::{Bookmark, Place};
use eframe::egui;
use reader_core::extraction::quote::{Endpoint, Offsets, Quotation};
use std::ops::Range;
use std::sync::{mpsc, Arc};

#[derive(Default)]
pub enum Selection {
    #[default]
    Idle,
    Started(Endpoint),
    Loading(mpsc::Receiver<reader_core::Result<Quotation>>),
    Ready(Quotation),
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Action {
    Copy,
    Highlight,
    Note,
}

impl Selection {
    pub fn active(&self) -> bool {
        !matches!(self, Self::Idle)
    }
    pub fn reviewing(&self) -> bool {
        matches!(self, Self::Ready(_))
    }
    pub fn clear(&mut self) {
        *self = Self::Idle;
    }
    pub fn action(&self) -> &'static str {
        if matches!(self, Self::Started(_)) {
            "Finish selection"
        } else {
            "Extend selection"
        }
    }
    pub fn select(
        &mut self,
        book: &Arc<reader_core::Epub>,
        chapter: usize,
        words: Range<usize>,
        ctx: &egui::Context,
    ) {
        let end = Endpoint { chapter, words };
        if let Self::Started(start) = self {
            let (start, book) = (start.clone(), book.clone());
            *self = Self::Loading(crate::pdf_navigation::task(ctx, move || {
                Quotation::between(&book, start, end, Offsets::Bytes)
            }));
        } else {
            *self = Self::Started(end);
        }
    }

    pub fn status(&mut self, ui: &mut egui::Ui) {
        match self {
            Self::Started(start) => {
                ui.label(format!(
                    "Started in chapter {}. Select the other end.",
                    start.chapter + 1
                ));
            }
            Self::Loading(_) => {
                ui.spinner();
                ui.label("Preparing passage…");
            }
            _ => return,
        }
        if ui.button("Cancel selection").clicked() {
            self.clear();
        }
    }

    pub fn poll(&mut self) -> reader_core::Result<()> {
        if let Self::Loading(job) = self {
            match job.try_recv() {
                Ok(Ok(quote)) => *self = Self::Ready(quote),
                Ok(Err(message)) => {
                    self.clear();
                    return Err(message);
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.clear();
                    return Err("The passage could not be loaded.".into());
                }
                Err(mpsc::TryRecvError::Empty) => (),
            }
        }
        Ok(())
    }

    pub fn preview(&mut self, ctx: &egui::Context) -> Option<(Bookmark, Action)> {
        let Self::Ready(quote) = self else {
            return None;
        };
        let mut choice = None;
        let mut close = false;
        let dialog = egui::Modal::new("extended quote".into()).show(ctx, |ui| {
            ui.set_width((ctx.screen_rect().width() * 0.72).min(580.));
            ui.heading("Selected passage");
            ui.label(&quote.location);
            if !quote.skipped.is_empty() {
                ui.label(format!(
                    "Sections without selectable text: {}",
                    quote.skipped.join(", ")
                ));
            }
            ui.separator();
            egui::ScrollArea::vertical()
                .max_height(ctx.screen_rect().height() * 0.4)
                .show(ui, |ui| {
                    crate::keyboard::scroll_region(ui, "Scroll selected passage");
                    ui.label(&quote.text);
                });
            ui.separator();
            ui.horizontal_wrapped(|ui| {
                if ui.button("Copy").clicked()
                    || ctx.input(|i| i.events.iter().any(|e| matches!(e, egui::Event::Copy)))
                {
                    choice = Some(Action::Copy);
                }
                if ui.button("Highlight").clicked() {
                    choice = Some(Action::Highlight);
                }
                if ui.button("Add note").clicked() {
                    choice = Some(Action::Note);
                }
                close = ui.button("Close").clicked();
            });
        });
        if let Some(action) = choice {
            let Self::Ready(quote) = std::mem::take(self) else {
                unreachable!()
            };
            let first = quote.fragments.first()?;
            let mut mark = Bookmark::quotation(
                Place::Passage {
                    spine: first.spine.clone(),
                    offset: first.offset,
                    figure: None,
                },
                quote.text,
            );
            mark.reference = quote.location;
            mark.fragments = quote.fragments;
            return Some((mark, action));
        }
        if close || dialog.should_close() {
            self.clear();
        }
        None
    }
}
