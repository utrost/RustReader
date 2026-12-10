use crate::{
    book::Engine,
    bookmarks::{Bookmark, Place},
    passage, visible_pages, Document, Reader,
};
use eframe::egui;
use std::{
    ops::Range,
    sync::{mpsc, Arc},
};

enum Link {
    Passage(usize),
    Illustration(usize),
    Pdf([f32; 2]),
}

struct Content {
    ocr: Option<std::sync::Arc<reader_core::ocr::Page>>,
    text: Arc<str>,
    links: Vec<(String, Link)>,
}

pub struct PageActions {
    page: usize,
    base: usize,
    content: Option<Content>,
    loading: Option<mpsc::Receiver<Result<Content, String>>>,
    error: String,
    selection: Range<usize>,
    focus: bool,
}

impl PageActions {
    pub fn open(r: &Reader, ctx: &egui::Context) -> Self {
        let mut this = Self {
            page: r.pos.page,
            base: 0,
            content: None,
            loading: None,
            error: String::new(),
            selection: 0..0,
            focus: true,
        };
        match &r.doc {
            Document::Epub(_) => {
                let start = r.pages.starts.get(r.pos.page).copied().unwrap_or(0);
                let end = r
                    .pages
                    .starts
                    .get(r.pos.page + 1)
                    .copied()
                    .unwrap_or_else(|| r.flow.chapter(&r.chapter).text.len());
                let (a, b) = (r.flow.source(start).0, r.flow.source(end).0);
                this.base = a;
                let mut links = Vec::new();
                for s in passage::spans(&r.chapter, a..b) {
                    if let Some(index) = s.style.link {
                        let label = &r.chapter.text[s.start.max(a)..s.end.min(b)];
                        if let Some((previous, Link::Passage(i))) = links.last_mut() {
                            if *i == index {
                                String::push_str(previous, label);
                                continue;
                            }
                        }
                        links.push((format!("Follow link · {label}"), Link::Passage(index)));
                    }
                }
                let figures = if r.chapter.image_only {
                    r.pos.figure.map(|i| i..i + 1).unwrap_or(0..0)
                } else {
                    r.flow.visible(start, end)
                };
                for i in figures {
                    links.push((
                        format!("Illustration {} · {}", i + 1, r.chapter.figures[i].label),
                        Link::Illustration(i),
                    ));
                }
                this.content = Some(Content {
                    ocr: None,
                    text: r.chapter.text[a..b].into(),
                    links,
                });
            }
            Document::Pdf(pdf) => {
                if let Some(engine) = &pdf.engine {
                    this.load(ctx, engine, this.page, r.extract.ocr_pages.clone());
                } else {
                    this.error = "PDF text requires the bundled PDF engine.".into();
                }
            }
            Document::Comic(_) => (),
        }
        this
    }

    fn load(
        &mut self,
        ctx: &egui::Context,
        engine: &Engine,
        page: usize,
        pages: reader_core::ocr::Pages,
    ) {
        self.page = page;
        self.content = None;
        self.selection = 0..0;
        self.error.clear();
        self.focus = true;
        let engine = engine.clone();
        self.loading = Some(crate::pdf_navigation::task(ctx, move || {
            engine.lock().map_err(|e| e.to_string()).and_then(|doc| {
                let embedded = doc.search_text(page)?;
                let ocr = pages.active(page, !embedded.trim().is_empty());
                let text = ocr
                    .as_ref()
                    .map_or(embedded, |p| std::sync::Arc::from(p.text.as_str()));
                let links = doc
                    .page_info(page)?
                    .links
                    .into_iter()
                    .enumerate()
                    .map(|(i, [l, t, r, b])| {
                        (
                            format!("Follow link {}", i + 1),
                            Link::Pdf([(l + r) / 2., (t + b) / 2.]),
                        )
                    })
                    .collect();
                Ok(Content { text, links, ocr })
            })
        }));
    }

    pub fn show(
        &mut self,
        ctx: &egui::Context,
        r: &mut Reader,
        marks: &mut crate::marks_panel::Panel,
        with_source: bool,
    ) -> bool {
        if let Some(result) = self.loading.as_ref().and_then(|rx| rx.try_recv().ok()) {
            self.loading = None;
            match result {
                Ok(content) => self.content = Some(content),
                Err(e) => self.error = e,
            }
        }
        let mut close = false;
        let modal = egui::Modal::new("page actions".into()).show(ctx, |ui| {
            ui.set_width((ctx.screen_rect().width() * 0.72).min(620.));
            ui.heading("Page actions");
            if let Document::Pdf(pdf) = &r.doc {
                if let Some(engine) = &pdf.engine {
                    let pages =
                        visible_pages(r.pos.page, pdf.count, r.pos.spread, r.pos.pair_cover);
                    if pages.len() > 1 {
                        ui.horizontal(|ui| {
                            for page in pages {
                                if ui
                                    .selectable_label(
                                        page == self.page,
                                        format!("Page {}", page + 1),
                                    )
                                    .clicked()
                                    && page != self.page
                                {
                                    self.load(ctx, engine, page, r.extract.ocr_pages.clone());
                                }
                            }
                        });
                    }
                }
            }
            if self.loading.is_some() {
                ui.spinner();
            }
            if !self.error.is_empty() {
                ui.label(&self.error);
            }
            if let Some(content) = &self.content {
                if content.text.trim().is_empty() {
                    ui.label("This page has no selectable text.");
                } else if let Some(action) = select_text(
                    ui,
                    self.page,
                    &content.text,
                    &mut self.focus,
                    &mut self.selection,
                    true,
                ) {
                    let range = self.selection.clone();
                    let quote = &content.text[range.clone()];
                    let place = if let Some(spine) = &r.pos.spine {
                        Place::Passage {
                            spine: spine.clone(),
                            offset: self.base + range.start,
                            figure: None,
                        }
                    } else {
                        Place::Page(self.page)
                    };
                    let mut mark = Bookmark::quotation(place, quote.to_owned());
                    close = match action {
                        Action::LinkedNote => {
                            r.note_selection = Some(mark);
                            true
                        }
                        Action::Copy => {
                            r.copy_passage(ctx, &mark, with_source);
                            true
                        }
                        Action::Find => r.find_selection(quote),
                        Action::Lookup => {
                            r.dictionary.open(quote);
                            false
                        }
                        Action::Highlight | Action::Note => {
                            let note = action == Action::Note;
                            if let Some(ocr) = &content.ocr {
                                mark.boxes = ocr.bounds(range);
                                marks.annotate(r, mark, note)
                            } else if let Document::Pdf(pdf) = &r.doc {
                                if let Some(engine) = &pdf.engine {
                                    let start = content.text[..range.start].encode_utf16().count();
                                    r.fixed.select_range(
                                        engine.clone(),
                                        self.page,
                                        start..start + quote.encode_utf16().count(),
                                        mark,
                                        note,
                                        ctx,
                                    );
                                }
                                true
                            } else {
                                marks.annotate(r, mark, note)
                            }
                        }
                    };
                }
                egui::ScrollArea::vertical()
                    .id_salt("page targets")
                    .max_height(ctx.screen_rect().height() * 0.2)
                    .show(ui, |ui| {
                        for (label, link) in &content.links {
                            let response = ui.button(label);
                            if response.gained_focus() {
                                response.scroll_to_me(None);
                            }
                            if response.clicked() {
                                match *link {
                                    Link::Passage(i) => r.follow_link(i, ctx),
                                    Link::Illustration(i) => {
                                        r.illustrations.expanded = Some((r.pos.chapter, i))
                                    }
                                    Link::Pdf(point) => {
                                        if let Document::Pdf(pdf) = &r.doc {
                                            if let Some(engine) = &pdf.engine {
                                                r.fixed
                                                    .navigation
                                                    .follow(ctx, engine, self.page, point);
                                            }
                                        }
                                    }
                                }
                                close = true;
                            }
                        }
                    });
            }
            if matches!(r.doc, Document::Epub(_))
                && !self.selection.is_empty()
                && ui.button(r.extended.action()).clicked()
            {
                r.extend_selection(
                    self.base + self.selection.start..self.base + self.selection.end,
                    ctx,
                );
                close = true;
            }
            if !matches!(r.doc, Document::Comic(_)) && ui.button("Select across pages…").clicked()
            {
                r.extract.open_range(&r.doc, &r.pos);
                close = true;
            }
            close |= ui.button("Close").clicked();
        });
        close || modal.should_close()
    }
}

#[derive(PartialEq, Debug)]
enum Action {
    LinkedNote,
    Copy,
    Find,
    Lookup,
    Highlight,
    Note,
}

pub(crate) fn copy_selection(
    ui: &mut egui::Ui,
    text: &str,
    focus: &mut bool,
    selection: &mut Range<usize>,
) -> bool {
    select_text(ui, 0, text, focus, selection, false) == Some(Action::Copy)
}

fn select_text(
    ui: &mut egui::Ui,
    page: usize,
    mut text: &str,
    focus: &mut bool,
    selection: &mut Range<usize>,
    annotations: bool,
) -> Option<Action> {
    ui.label(if annotations {"Select with Shift+arrows. Tab to an action, or use Alt+H to highlight and Alt+N to add a note."} else {"Select a passage with the pointer or Shift+arrows, then copy."});
    let ctx = ui.ctx().clone();
    let id = ui.id().with(("page text", page));
    if *focus && ui.is_enabled() && !ui.is_sizing_pass() {
        *focus = false;
        egui::TextEdit::store_state(&ctx, id, Default::default());
        ctx.memory_mut(|m| m.request_focus(id));
    }
    let find =
        annotations && ctx.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, egui::Key::F));
    let highlight =
        annotations && ctx.input_mut(|i| i.consume_key(egui::Modifiers::ALT, egui::Key::H));
    let note = annotations && ctx.input_mut(|i| i.consume_key(egui::Modifiers::ALT, egui::Key::N));
    // Some layouts deliver a Text event alongside an Alt shortcut. A read-only
    // TextEdit still collapses its selection on this event.
    let copy = ctx.memory(|m| m.has_focus(id))
        && ctx.input_mut(|input| {
            let copy = input.events.iter().any(|e| matches!(e, egui::Event::Copy));
            input.events.retain(|e| {
                !matches!(
                    e,
                    egui::Event::Copy
                        | egui::Event::Cut
                        | egui::Event::Text(_)
                        | egui::Event::Paste(_)
                )
            });
            copy
        });
    let edit = egui::ScrollArea::vertical()
        .id_salt(id)
        .max_height(ctx.screen_rect().height() * 0.35)
        .show(ui, |ui| {
            egui::TextEdit::multiline(&mut text)
                .id(id)
                .cursor_at_end(false)
                .desired_width(f32::INFINITY)
                .desired_rows(1)
                .show(ui)
        })
        .inner;
    if let Some(cursor) = edit.cursor_range {
        let caret = edit
            .galley
            .pos_from_cursor(&cursor.primary)
            .translate(edit.galley_pos.to_vec2());
        ui.painter()
            .with_clip_rect(edit.text_clip_rect.intersect(ui.clip_rect()))
            .line_segment(
                [caret.left_top(), caret.left_bottom()],
                egui::Stroke::new(1.5_f32, ui.visuals().text_color()),
            );
        let index = cursor.as_sorted_char_range();
        let byte = |n| text.char_indices().nth(n).map_or(text.len(), |(i, _)| i);
        *selection = byte(index.start)..byte(index.end);
    }
    let enabled = !text[selection.clone()].trim().is_empty();
    let mut action = None;
    ui.add_enabled_ui(enabled, |ui| {
        ui.horizontal_wrapped(|ui| {
            if ui.button("Copy").clicked() || copy {
                action = Some(Action::Copy);
            }
            if annotations
                && (ui
                    .button("Find in book")
                    .on_hover_text("Ctrl/Cmd+F")
                    .clicked()
                    || find)
            {
                action = Some(Action::Find);
            }
            if annotations && ui.button("Send to Library note…").clicked() {
                action = Some(Action::LinkedNote);
            }
            if annotations && ui.button("Look up").clicked() {
                action = Some(Action::Lookup);
            }
            if annotations && (ui.button("Highlight").on_hover_text("Alt+H").clicked() || highlight)
            {
                action = Some(Action::Highlight);
            }
            if annotations && (ui.button("Add note").on_hover_text("Alt+N").clicked() || note) {
                action = Some(Action::Note);
            }
        })
    });
    action.filter(|_| enabled)
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Event, Key, Modifiers};

    #[test]
    fn annotation_keeps_the_selected_utf8_range_when_alt_also_types_a_character() {
        let ctx = egui::Context::default();
        let mut focus = true;
        let mut range = 0..0;
        let key = |key, modifiers| Event::Key {
            key,
            modifiers,
            physical_key: Some(key),
            pressed: true,
            repeat: false,
        };
        let mut frame = |events: Vec<Event>| {
            let mut action = None;
            let _ = ctx.run(
                egui::RawInput {
                    events,
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        action = select_text(ui, 0, "🌳ü text", &mut focus, &mut range, true);
                    });
                },
            );
            (action, range.clone())
        };
        frame(vec![]);
        frame(vec![key(Key::ArrowRight, Modifiers::SHIFT)]);
        frame(vec![key(Key::ArrowRight, Modifiers::SHIFT)]);
        let result = frame(vec![key(Key::H, Modifiers::ALT), Event::Text("h".into())]);
        assert_eq!(result, (Some(Action::Highlight), 0.."🌳ü".len()));
    }
}
