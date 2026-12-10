use crate::bookmarks::{Bookmark, Place};
use crate::{visible_pages, Document, Reader};
use eframe::egui;
use std::path::PathBuf;

struct Editor {
    path: Option<PathBuf>,
    mark: Bookmark,
    focus: bool,
    note_first: bool,
}

#[derive(Default)]
pub struct Panel {
    pub open: bool,
    notes: bool,
    exporting: Option<std::sync::mpsc::Receiver<reader_core::Result<()>>>,
    editor: Option<Editor>,
}

impl Panel {
    pub fn editing(&self) -> bool {
        self.editor.is_some()
    }

    pub fn toggle(&mut self, r: &mut Reader, ctx: &egui::Context) {
        self.open = !self.open;
        if self.open {
            r.marks.refresh(ctx);
        }
    }

    pub fn close_editor(&mut self) {
        self.editor = None;
    }

    pub fn edit(&mut self, mark: Bookmark, note_first: bool) {
        self.editor = Some(Editor {
            path: None,
            mark,
            note_first,
            focus: true,
        });
    }

    pub fn add_place(&mut self, r: &Reader, place: Place) {
        let reference = r.reference(&place);
        let mut mark = Bookmark::new(r.mark_label(&place), place);
        mark.reference = reference;
        self.edit(mark, self.notes && self.open);
    }

    pub fn show(&mut self, ctx: &egui::Context, r: &mut Reader, focus_mode: bool) {
        if let Some(result) = self.exporting.as_ref().and_then(|job| job.try_recv().ok()) {
            self.exporting = None;
            if let Err(e) = result {
                r.warning = e;
            }
        }
        if self.open && !focus_mode {
            let wants_metadata =
                self.notes && r.marks.entries.iter().any(|e| e.bookmark.annotated());
            if wants_metadata {
                r.load_details(ctx);
            }
            let metadata_ready = match &r.doc {
                Document::Pdf(pdf) => pdf.details_loaded,
                Document::Comic(comic) => !comic.details_pending(),
                _ => true,
            };
            egui::SidePanel::right("bookmarks")
                .frame(r.style().theme.side_panel(ctx))
                .default_width(280.)
                .width_range(160.0..=(ctx.screen_rect().width() * 0.48).clamp(164., 480.))
                .show(ctx, |ui| {
                    ui.horizontal(|ui| {
                        ui.selectable_value(&mut self.notes, false, "Bookmarks");
                        ui.selectable_value(&mut self.notes, true, "Notes & highlights");
                    });
                    let action = if self.notes { "Note on" } else { "Bookmark" };
                    if !matches!(r.doc, Document::Epub(_)) && r.pos.spread {
                        for page in
                            visible_pages(r.pos.page, r.doc.page_count(), true, r.pos.pair_cover)
                        {
                            if ui.button(format!("{action} page {}", page + 1)).clicked() {
                                self.add_place(r, Place::Page(page));
                            }
                        }
                    } else if ui
                        .button(if self.notes {
                            "Add a note here"
                        } else {
                            "Bookmark this place"
                        })
                        .on_hover_text("Ctrl/Cmd+D")
                        .clicked()
                    {
                        self.add_place(r, r.place());
                    }
                    ui.separator();
                    let mut destination = None;
                    let mut remove = None;
                    let mut count = 0;
                    egui::ScrollArea::vertical()
                        .auto_shrink([false, true])
                        .show(ui, |ui| {
                            crate::keyboard::scroll_region(ui, "Scroll bookmarks and notes");
                            for entry in &r.marks.entries {
                                let mark = &entry.bookmark;
                                let visible = if self.notes {
                                    mark.annotated()
                                } else {
                                    mark.quote.is_empty()
                                };
                                if !visible {
                                    continue;
                                }
                                count += 1;
                                ui.push_id(&entry.path, |ui| {
                                    if ui.button(&mark.name).clicked() {
                                        destination = Some(mark.clone());
                                    }
                                    if !mark.reference.is_empty() && mark.reference != mark.name {
                                        ui.small(&mark.reference);
                                    }
                                    if self.notes && !mark.note.is_empty() {
                                        ui.label(&mark.note);
                                    }
                                    ui.horizontal(|ui| {
                                        if ui
                                            .small_button(if self.notes {
                                                "Edit"
                                            } else {
                                                "Rename"
                                            })
                                            .clicked()
                                        {
                                            self.editor = Some(Editor {
                                                path: Some(entry.path.clone()),
                                                mark: mark.clone(),
                                                focus: true,
                                                note_first: self.notes,
                                            });
                                        }
                                        if ui.small_button("Remove").clicked() {
                                            remove = Some(entry.path.clone());
                                        }
                                    });
                                    ui.separator();
                                });
                            }
                            if r.marks.unreadable > 0 {
                                ui.label(format!(
                                    "{} saved items could not be read.",
                                    r.marks.unreadable
                                ));
                            }
                            if r.marks.loading() {
                                ui.spinner();
                            } else if count == 0 {
                                ui.label(if self.notes {
                                    "No notes or highlights in this book yet."
                                } else {
                                    "No bookmarks in this book yet."
                                });
                            }
                            if self.notes
                                && count > 0
                                && ui
                                    .add_enabled(
                                        metadata_ready && !r.marks.loading(),
                                        egui::Button::new("Export Markdown…"),
                                    )
                                    .on_disabled_hover_text("Reading the book’s metadata and notes")
                                    .clicked()
                            {
                                Self::export(r);
                            }
                            if self.notes
                                && count > 0
                                && matches!(r.doc, Document::Pdf(_))
                                && ui
                                    .add_enabled(
                                        !r.marks.loading() && self.exporting.is_none(),
                                        egui::Button::new("Save annotated PDF copy…"),
                                    )
                                    .clicked()
                            {
                                self.export_pdf(r, ctx);
                            }
                            if self.exporting.is_some() {
                                ui.spinner();
                            }
                        });
                    if let Some(path) = remove {
                        if let Err(e) = r.marks.remove(&path) {
                            r.warning = format!("Could not remove bookmark: {e}");
                        }
                    }
                    if let Some(mark) = destination {
                        r.jump(&mark.place, mark.boxes, ctx);
                        self.open = false;
                    }
                });
        }
        let Some(editor) = &mut self.editor else {
            return;
        };
        let mut close = false;
        let modal = egui::Modal::new("bookmark editor".into()).show(ctx, |ui| {
            ui.set_width(300.);
            ui.heading(match (editor.path.is_some(), editor.note_first) {
                (true, false) => "Rename bookmark",
                (true, true) => "Edit note",
                (false, true) => "Add note",
                (false, false) => "Add bookmark",
            });
            ui.label("Name");
            let mut field = egui::TextEdit::singleline(&mut editor.mark.name).show(ui);
            if editor.focus && !editor.note_first {
                use egui::text::{CCursor, CCursorRange};
                field.response.request_focus();
                field.state.cursor.set_char_range(Some(CCursorRange::two(
                    CCursor::new(0),
                    CCursor::new(editor.mark.name.chars().count()),
                )));
                field.state.store(ctx, field.response.id);
            }
            let submit =
                field.response.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            if !editor.mark.quote.is_empty() {
                ui.label(editor.mark.quote.chars().take(180).collect::<String>());
            }
            let note_required = editor.note_first && editor.mark.quote.is_empty();
            ui.label(if note_required {
                "Note"
            } else {
                "Note (optional)"
            });
            let note = ui.add(egui::TextEdit::multiline(&mut editor.mark.note).desired_rows(2));
            if editor.focus && editor.note_first {
                note.request_focus();
            }
            editor.focus = false;
            ui.horizontal(|ui| {
                let name = editor.mark.name.trim();
                let valid =
                    !name.is_empty() && (!note_required || !editor.mark.note.trim().is_empty());
                if (ui.add_enabled(valid, egui::Button::new("Save")).clicked() || submit) && valid {
                    editor.mark.name = name.to_owned();
                    let result = if let Some(path) = &editor.path {
                        r.marks.update(path, &editor.mark)
                    } else {
                        r.marks.add(editor.mark.clone())
                    };
                    match result {
                        Ok(()) => close = true,
                        Err(e) => {
                            r.warning = format!("Could not save bookmark: {e}");
                            ui.label(&r.warning);
                        }
                    }
                }
                close |= ui.button("Cancel").clicked();
            });
        });
        if close || modal.should_close() {
            self.editor = None;
        }
    }

    pub fn annotate(&mut self, r: &mut Reader, mut mark: Bookmark, note: bool) -> bool {
        if mark.reference.is_empty() {
            mark.reference = r.reference(&mark.place);
        }
        if let Some(last) = mark.facing_page() {
            mark.reference.push_str(&format!(" – Page {}", last + 1));
        }
        if note {
            self.edit(mark, true);
            return true;
        }
        match r.marks.add(mark) {
            Ok(()) => true,
            Err(e) => {
                r.warning = format!("Could not save highlight: {e}");
                false
            }
        }
    }

    pub fn selection(
        &mut self,
        ctx: &egui::Context,
        r: &mut Reader,
        mark: Bookmark,
        with_source: bool,
        bounds: egui::Rect,
    ) -> bool {
        let mut dismiss = false;
        let id = egui::Id::new("selection actions");
        let screen = ctx.available_rect();
        let size = ctx
            .memory(|m| m.area_rect(id))
            .map_or(egui::vec2(420., 42.), |r| r.size());
        let target = if bounds.is_positive() {
            bounds
        } else {
            egui::Rect::from_center_size(screen.center_bottom(), egui::Vec2::ZERO)
        };
        let below = target.bottom() + 6.;
        let top = if below + size.y <= screen.bottom() {
            below
        } else {
            target.top() - size.y - 6.
        };
        egui::Area::new(id)
            .order(egui::Order::Foreground)
            .fixed_pos(egui::pos2(target.center().x - size.x * 0.5, top))
            .constrain_to(screen)
            .show(ctx, |ui| {
                egui::Frame::popup(ui.style()).show(ui, |ui| {
                    ui.set_max_width((screen.width() - 20.).max(60.));
                    ui.horizontal_wrapped(|ui| {
                        if ui.button("Copy").clicked()
                            || (!ctx.wants_keyboard_input()
                                && ctx.input(|i| {
                                    i.events.iter().any(|e| matches!(e, egui::Event::Copy))
                                }))
                        {
                            r.copy_passage(ctx, &mark, with_source);
                            dismiss = true;
                        }
                        if ui
                            .button("Find in book")
                            .on_hover_text("Ctrl/Cmd+F")
                            .clicked()
                        {
                            dismiss |= r.find_selection(&mark.quote);
                        }
                        if ui.button("Look up").clicked() {
                            r.dictionary.open(&mark.quote);
                        }
                        if ui.button("Highlight").clicked() {
                            dismiss |= self.annotate(r, mark.clone(), false);
                        }
                        if let Place::Passage { offset, .. } = &mark.place {
                            if mark.fragments.is_empty() && ui.button(r.extended.action()).clicked()
                            {
                                r.extend_selection(*offset..*offset + mark.quote.len(), ctx);
                                dismiss = true;
                            }
                        }
                        if ui.button("Send to Library note…").clicked() {
                            r.note_selection = Some(mark.clone());
                            dismiss = true;
                        }
                        if ui.button("Add note").clicked() {
                            dismiss |= self.annotate(r, mark, true);
                        }
                        dismiss |= ui.button("Close").clicked();
                    });
                });
            });
        dismiss
    }

    fn export_pdf(&mut self, r: &Reader, ctx: &egui::Context) {
        let Some(path) = tinyfiledialogs::save_file_dialog_with_filter(
            "Save a new annotated PDF copy",
            "Annotated copy.pdf",
            &["*.pdf"],
            "PDF",
        ) else {
            return;
        };
        let mut notes = Vec::new();
        for entry in &r.marks.entries {
            let mark = &entry.bookmark;
            if let Place::Page(page) = mark.place {
                if !mark.annotated() {
                    continue;
                }
                let contents = if mark.note.is_empty() {
                    &mark.quote
                } else {
                    &mark.note
                };
                notes.push(reader_pdf::annotations::Annotation {
                    page,
                    boxes: mark.boxes.clone(),
                    contents: contents.clone(),
                });
                if let Some(boxes) = &mark.facing_boxes {
                    if !boxes.is_empty() {
                        notes.push(reader_pdf::annotations::Annotation {
                            page: page + 1,
                            boxes: boxes.clone(),
                            contents: contents.clone(),
                        });
                    }
                }
            }
        }
        let source = r.path.clone();
        self.exporting = Some(crate::pdf_navigation::task(ctx, move || {
            let dest = std::path::Path::new(&path);
            if dest.exists() {
                return Err("Choose a new filename for the annotated copy.".into());
            }
            let mut temp = tempfile::NamedTempFile::new_in(
                dest.parent().ok_or("Missing destination directory")?,
            )
            .map_err(|e| e.to_string())?;
            reader_pdf::annotations::write(
                std::fs::File::open(source).map_err(|e| e.to_string())?,
                &reader_pdf::desktop_library()?,
                &notes,
                temp.as_file_mut(),
            )?;
            temp.persist_noclobber(dest).map_err(|e| e.to_string())?;
            Ok(())
        }));
    }

    fn export(r: &mut Reader) {
        let Some(path) = tinyfiledialogs::save_file_dialog_with_filter(
            "Export notes",
            "Reading notes.md",
            &["*.md"],
            "Markdown",
        ) else {
            return;
        };
        let markdown = r
            .marks
            .markdown(&r.title, r.doc.fields(), |place| match place {
                Place::Page(p) => (*p, 0, format!("Page {}", p + 1)),
                Place::Passage {
                    spine,
                    offset,
                    figure,
                } => {
                    let (chapter, title) = match &r.doc {
                        Document::Epub(e) => e
                            .chapters
                            .iter()
                            .enumerate()
                            .find(|(_, (id, _))| id == spine)
                            .map(|(i, (_, label))| (i, label.as_str()))
                            .unwrap_or((usize::MAX, spine.as_str())),
                        _ => (0, spine.as_str()),
                    };
                    let label = if let Some(i) = figure {
                        format!("{title} · Illustration {}", i + 1)
                    } else {
                        format!("{title} · Text offset {offset}")
                    };
                    (chapter, *offset, label)
                }
            });
        let path = std::path::Path::new(&path);
        if path.canonicalize().is_ok_and(|p| p == r.path) {
            r.warning = "Choose a separate file for the exported notes.".into();
            return;
        }
        let write = || -> std::io::Result<()> {
            use std::io::Write;
            let mut output = tempfile::NamedTempFile::new_in(
                path.parent().unwrap_or(std::path::Path::new(".")),
            )?;
            output.write_all(markdown.as_bytes())?;
            output.persist(path)?;
            Ok(())
        };
        if let Err(e) = write() {
            r.warning = format!("Could not export notes: {e}");
        }
    }
}
