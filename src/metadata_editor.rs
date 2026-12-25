use crate::{metadata_text, pdf_navigation::task};
use eframe::egui;
use reader_core::{
    editing::{self, Credit, FilenameOrder, Metadata, Term, LABELS},
    Result,
};
use std::{
    fs::File,
    path::{Path, PathBuf},
    sync::mpsc::Receiver,
};

fn extension(path: &Path) -> Result<&str> {
    path.extension()
        .and_then(|v| v.to_str())
        .ok_or_else(|| "Missing book extension".into())
}
mod copy;
use copy::CopyDestination;

#[cfg(test)]
fn read(path: &Path) -> Result<Metadata> {
    let source = File::open(path).map_err(|e| e.to_string())?;
    if extension(path)?.eq_ignore_ascii_case("epub") {
        editing::read_epub(source)
    } else {
        reader_pdf::editing::read_pdf(source)
    }
}
#[derive(Clone, PartialEq, Eq)]
struct Revision {
    id: String,
    modified: std::time::SystemTime,
}
fn revision(file: &File) -> Result<Revision> {
    Ok(Revision {
        id: crate::file_state::identity(file).map_err(|e| e.to_string())?,
        modified: file
            .metadata()
            .and_then(|m| m.modified())
            .map_err(|e| e.to_string())?,
    })
}
struct Draft {
    old: Metadata,
    values: Metadata,
    revision: Revision,
    isbn_locked: bool,
}
impl Draft {
    fn save(
        &self,
        ctx: &egui::Context,
        source: &Path,
        dest: PathBuf,
        state: Option<&Path>,
    ) -> Receiver<Result<(PathBuf, bool)>> {
        let (old, new, stamp) = (self.old.clone(), self.values.clone(), self.revision.clone());
        let source = source.to_owned();
        let state = state.map(Path::to_owned);
        task(ctx, move || {
            write_copy(&source, &dest, &old, &new, &stamp, state.as_deref())?;
            Ok((dest, state.is_some()))
        })
    }
}
fn load(path: &Path) -> Result<Draft> {
    let file = File::open(path).map_err(|e| e.to_string())?;
    let stamp = revision(&file)?;
    let (fields, isbn_locked) = if extension(path)?.eq_ignore_ascii_case("epub") {
        editing::epub_fields(file)?
    } else {
        (reader_pdf::editing::read_pdf(file)?, false)
    };
    Ok(Draft {
        values: fields.clone(),
        old: fields,
        revision: stamp,
        isbn_locked,
    })
}
fn replace_book(temp: tempfile::NamedTempFile, destination: &Path) -> Result<()> {
    #[cfg(windows)]
    {
        // The reader can still have the previous revision open. Rust's Windows rename
        // uses FileRenameInfoEx when MoveFileExW cannot replace an open destination.
        let path = temp
            .into_temp_path()
            .keep()
            .map_err(|e| e.error.to_string())?;
        if let Err(e) = std::fs::rename(&path, destination) {
            let _ = std::fs::remove_file(path);
            return Err(format!("Could not replace the open book: {e}"));
        }
        Ok(())
    }
    #[cfg(not(windows))]
    temp.persist(destination)
        .map(|_| ())
        .map_err(|e| e.to_string())
}
fn write_copy(
    source: &Path,
    dest: &Path,
    old: &Metadata,
    new: &Metadata,
    stamp: &Revision,
    replace_state: Option<&Path>,
) -> Result<()> {
    let ext = extension(source)?;
    if !extension(dest)?.eq_ignore_ascii_case(ext) {
        return Err(format!("Choose a .{ext} filename"));
    }
    let _lock = replace_state
        .map(crate::file_state::lock)
        .transpose()
        .map_err(|e| e.to_string())?;
    let input = File::open(source).map_err(|e| e.to_string())?;
    if &revision(&input)? != stamp {
        return Err("The file changed. Reopen the metadata editor.".into());
    }
    let permissions = input.metadata().map_err(|e| e.to_string())?.permissions();
    if replace_state.is_some() && permissions.readonly() {
        return Err("The book is read-only. Save an edited copy instead.".into());
    }
    let dir = dest
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let mut tmp = tempfile::NamedTempFile::new_in(dir).map_err(|e| e.to_string())?;
    if ext.eq_ignore_ascii_case("epub") {
        editing::write_epub(input, tmp.as_file_mut(), old, new)?;
    } else {
        reader_pdf::editing::write_pdf(input, tmp.as_file_mut(), old, new)?;
    }
    let checked = if ext.eq_ignore_ascii_case("epub") {
        editing::read_epub(tmp.reopen().map_err(|e| e.to_string())?)?
    } else {
        reader_pdf::editing::read_pdf(tmp.reopen().map_err(|e| e.to_string())?)?
    };
    checked.verify(&new.checked(old, ext.eq_ignore_ascii_case("pdf"))?)?;
    tmp.as_file().sync_all().map_err(|e| e.to_string())?;
    if let Some(state) = replace_state {
        let now = File::open(source).map_err(|e| e.to_string())?;
        if &revision(&now)? != stamp {
            return Err("The file changed while saving. Reopen the metadata editor.".into());
        }
        tmp.as_file()
            .set_permissions(permissions)
            .map_err(|e| e.to_string())?;
        let new_id = crate::file_state::identity(tmp.as_file()).map_err(|e| e.to_string())?;
        crate::file_state::update_identity(source, state, &stamp.id, &new_id)
            .map_err(|e| e.to_string())?;
        drop(now);
        replace_book(tmp, dest)?;
    } else {
        tmp.persist_noclobber(dest)
            .map_err(|e| format!("Could not create {}: {}", dest.display(), e.error))?;
    }
    Ok(())
}
fn review_value(ui: &mut egui::Ui, label: &str, value: &str) {
    ui.label(label);
    ui.add(
        egui::Label::new(egui::RichText::new(metadata_text::display(value)).strong())
            .wrap()
            .selectable(true),
    );
}

fn credit_rows(ui: &mut egui::Ui, credits: &mut Vec<Credit>, saved: usize, label: &str) {
    let mut remove = None;
    for (i, p) in credits.iter_mut().enumerate() {
        ui.push_id((label, i), |ui| {
            let role = match p.role.as_str() {
                "aut" => "Author",
                "edt" => "Editor",
                "trl" => "Translator",
                other => other,
            };
            let name = if role.is_empty() {
                format!("{label} {}", i + 1)
            } else {
                format!("{label} {} · {role}", i + 1)
            };
            let caption = ui.label(name);
            ui.horizontal(|ui| {
                let width = if i >= saved {
                    ui.available_width() - 68.0
                } else {
                    ui.available_width()
                };
                metadata_text::singleline(ui, &mut p.name, |field| {
                    field.desired_width(width.max(80.0))
                })
                .labelled_by(caption.id);
                if i >= saved && ui.button("Remove").clicked() {
                    remove = Some(i);
                }
            });
        });
    }
    if let Some(i) = remove {
        credits.remove(i);
    }
}

fn contributors(ui: &mut egui::Ui, draft: &mut Draft, pdf: bool) {
    let count = draft.values.creators.len() + draft.values.contributors.len();
    egui::CollapsingHeader::new(format!("Contributors ({count})")).id_salt("credit list").show(ui,|ui|{
        if pdf {
            ui.label("The PDF author field and XMP credits can differ. Matching author names update together.");
        }
        credit_rows(ui, &mut draft.values.creators, draft.old.creators.len(), if pdf {"XMP creator"} else {"Additional creator"});
        credit_rows(ui, &mut draft.values.contributors,draft.old.contributors.len(), if pdf {"XMP contributor"} else {"Contributor"});
        ui.menu_button("Add credit…",|ui|{
            for (label,is_creator,role) in [("Creator",true,""),("Contributor",false,""),("Editor",false,"edt"),("Translator",false,"trl")] {
                if pdf && !role.is_empty(){continue;}
                if ui.button(label).clicked(){
                    let list=if is_creator {&mut draft.values.creators} else {&mut draft.values.contributors};
                    list.push(Credit { name:String::new(),role:role.into() });
                    ui.close_menu();
                }
            }
        });
    });
}

fn terms(ui: &mut egui::Ui, list: &mut Vec<Term>, label: &str, singular: &str) {
    egui::CollapsingHeader::new(format!("{label} ({})", list.len()))
        .id_salt(label)
        .show(ui, |ui| {
            let mut remove = None;
            let mut focus = None;
            for (i, term) in list.iter_mut().enumerate() {
                ui.push_id(i, |ui| {
                    ui.horizontal(|ui| {
                        let caption = ui.label(format!("{singular} {}", i + 1));
                        let width = (ui.available_width() - 70.).max(60.);
                        let input = metadata_text::singleline(ui, &mut term.value, |field| {
                            field.id_salt("value").desired_width(width)
                        })
                        .labelled_by(caption.id);
                        focus = Some(input.id);
                        if ui
                            .button("Remove")
                            .on_hover_text(format!("Remove {singular} {}", i + 1))
                            .clicked()
                        {
                            remove = Some(i);
                        }
                    });
                });
            }
            if let Some(i) = remove {
                list.remove(i);
            }
            let add = ui.button(format!("Add {singular}"));
            let focus_key = ui.make_persistent_id("focus added field");
            if add.clicked() {
                list.push(Term::default());
                ui.data_mut(|d| d.insert_temp(focus_key, true));
            } else if ui
                .data_mut(|d| d.remove_temp::<bool>(focus_key))
                .unwrap_or(false)
            {
                if let Some(id) = focus {
                    ui.memory_mut(|m| m.request_focus(id));
                }
            }
        });
}

struct DestinationCheck {
    path: PathBuf,
    since: std::time::Instant,
    pending: Option<Receiver<std::io::Result<bool>>>,
    result: Option<std::io::Result<bool>>,
}
impl DestinationCheck {
    fn show(check: &mut Option<Self>, ui: &mut egui::Ui, path: &Path, original: &Path) -> bool {
        if path == original {
            *check = None;
            return false;
        }
        let now = std::time::Instant::now();
        if check.as_ref().is_none_or(|c| c.path != path) {
            *check = Some(Self {
                path: path.to_owned(),
                since: now,
                pending: None,
                result: None,
            });
        }
        let check = check.as_mut().unwrap();
        if let Some(result) = crate::jobs::poll(&mut check.pending) {
            check.result = Some(result.map_err(std::io::Error::other).flatten());
        }
        if check.pending.is_none() && check.result.is_none() {
            let pause = std::time::Duration::from_millis(250);
            let elapsed = now - check.since;
            if elapsed < pause {
                ui.ctx().request_repaint_after(pause - elapsed);
            } else {
                let name = check.path.clone();
                check.pending = Some(task(ui.ctx(), move || {
                    match std::fs::symlink_metadata(name) {
                        Ok(_) => Ok(true),
                        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(false),
                        Err(e) => Err(e),
                    }
                }));
            }
        }
        let exists = matches!(check.result, Some(Ok(true)));
        let warning = match &check.result {
            Some(Ok(true)) => Some("A file already has this name in this folder.".to_owned()),
            Some(Err(e)) => Some(format!("Could not check the proposed name: {e}")),
            _ => None,
        };
        if let Some(message) = warning {
            ui.horizontal_wrapped(|ui| {
                ui.label(message);
                if ui.button("Check again").clicked() {
                    check.result = None;
                    ui.ctx().request_repaint();
                }
            });
        }
        exists
    }
}

#[derive(Default)]
pub struct Editor {
    loading: Option<Receiver<Result<Draft>>>,
    draft: Option<Draft>,
    saving: Option<Receiver<Result<(PathBuf, bool)>>>,
    message: String,
    destination: Option<DestinationCheck>,
    review: Option<(Vec<editing::Change>, CopyDestination)>,
    copy: Option<CopyDestination>,
}
impl Editor {
    pub fn active(&self) -> bool {
        self.draft.is_some()
    }
    pub fn button(&mut self, ui: &mut egui::Ui, path: &Path) {
        if ui
            .add_enabled(
                self.loading.is_none() && self.saving.is_none(),
                egui::Button::new("Edit metadata…"),
            )
            .clicked()
        {
            self.message.clear();
            self.destination = None;
            self.copy = None;
            let path = path.to_owned();
            self.loading = Some(task(ui.ctx(), move || load(&path)));
        }
        if self.loading.is_some() || self.saving.is_some() {
            ui.spinner();
        }
        if !self.message.is_empty() {
            ui.label(&self.message);
        }
    }
    pub fn show(
        &mut self,
        ctx: &egui::Context,
        path: &Path,
        state: &Path,
        options: &mut crate::options::Options,
    ) -> Result<Option<PathBuf>> {
        if let Some(result) = crate::jobs::result(&mut self.loading) {
            self.draft = Some(result?);
        }
        if let Some(result) = crate::jobs::result(&mut self.saving) {
            match result {
                Ok((dest, reopen)) => {
                    self.draft = None;
                    self.message = format!("Saved {}", dest.display());
                    if reopen {
                        return Ok(Some(dest));
                    }
                }
                Err(e) => self.message = e,
            }
        }
        let Some(draft) = &mut self.draft else {
            return Ok(None);
        };
        if let Some(copy) = &mut self.copy {
            let (destination, back) = copy.show(ctx, path, &mut self.destination);
            if let Some(dest) = destination {
                self.saving = Some(draft.save(ctx, path, dest, None));
                self.copy = None;
            } else if back {
                self.copy = None;
            }
            return Ok(None);
        }
        if let Some((changes, _)) = &self.review {
            let mut save_original = false;
            let mut save_copy = false;
            let mut back = false;
            let modal = egui::Modal::new("review metadata changes".into()).show(ctx, |ui| {
                ui.set_width((ctx.screen_rect().width() * 0.76).min(620.));
                ui.heading("Review metadata changes");
                ui.label(metadata_text::display(
                    &path.file_name().unwrap_or_default().to_string_lossy(),
                ));
                ui.separator();
                egui::ScrollArea::vertical()
                    .max_height((ctx.screen_rect().height() - 150.).max(80.))
                    .show(ui, |ui| {
                        crate::keyboard::scroll_region(ui, "Scroll metadata changes");
                        for change in changes {
                            ui.strong(&change.field);
                            match (&change.before, &change.after) {
                                (Some(old), Some(new)) if ui.available_width() >= 420. => {
                                    ui.columns(2, |cols| {
                                        review_value(&mut cols[0], "Before", old);
                                        review_value(&mut cols[1], "After", new);
                                    });
                                }
                                (Some(old), Some(new)) => {
                                    review_value(ui, "Before", old);
                                    review_value(ui, "After", new);
                                }
                                (None, Some(new)) => review_value(ui, "Add", new),
                                (Some(old), None) => review_value(ui, "Remove this entry", old),
                                (None, None) => {}
                            }
                            ui.separator();
                        }
                    });
                ui.label(format!("Open book: {}", path.display()));
                ui.horizontal_wrapped(|ui| {
                    save_original = ui.button("Save to open book").clicked();
                    save_copy = ui.button("Save edited copy…").clicked();
                    back = ui.button("Back to editing").clicked();
                });
            });
            if save_copy {
                self.copy = self.review.take().map(|(_, destination)| destination);
            } else if save_original {
                self.review = None;
                self.saving = Some(draft.save(ctx, path, path.to_owned(), Some(state)));
            } else if back || modal.should_close() {
                self.review = None;
            }
            return Ok(None);
        }
        let mut close = false;
        let pdf = extension(path)?.eq_ignore_ascii_case("pdf");
        let modal = egui::Modal::new("metadata editor".into()).show(ctx, |ui| {
            ui.set_width((ctx.screen_rect().width() * 0.76).min(520.));
            ui.heading("Edit book metadata");
            ui.label(metadata_text::display(
                &path.file_name().unwrap_or_default().to_string_lossy(),
            ));
            ui.separator();
            ui.add_enabled_ui(self.saving.is_none(), |ui| {
                egui::ScrollArea::vertical()
                    .id_salt("metadata form")
                    .max_height((ctx.screen_rect().height() - 272.).max(96.))
                    .show(ui, |ui| {
                        egui::Grid::new("metadata fields")
                            .num_columns(2)
                            .spacing([12., 8.])
                            .show(ui, |ui| {
                                for (i, (label, value)) in LABELS
                                    .iter()
                                    .zip(draft.values.values.iter_mut())
                                    .enumerate()
                                {
                                    let locked = i == editing::ISBN && draft.isbn_locked;
                                    let caption =
                                        ui.label(if locked { "ISBN (package ID)" } else { *label });
                                    let width = ui.available_width();
                                    metadata_text::singleline(ui, value, |field| {
                                        let mut field = field.desired_width(width);
                                        if i == editing::YEAR {
                                            field = field.hint_text("YYYY, YYYY-MM or YYYY-MM-DD");
                                        }
                                        if locked {
                                            field = field.interactive(false);
                                        }
                                        field
                                    })
                                    .labelled_by(caption.id);
                                    ui.end_row();
                                }
                            });
                        contributors(ui, draft, pdf);
                        terms(ui, &mut draft.values.languages, "Languages", "language");
                        terms(ui, &mut draft.values.subjects, "Subjects", "subject");
                    });
                ui.separator();
                let mut order = options.filename_order;
                let mut include_isbn = options.filename_isbn;
                ui.horizontal_wrapped(|ui| {
                    let caption = ui.label("Filename format");
                    egui::ComboBox::from_id_salt("filename order")
                        .selected_text(order.label())
                        .show_ui(ui, |ui| {
                            for format in [
                                FilenameOrder::TitleAuthor,
                                FilenameOrder::AuthorTitle,
                                FilenameOrder::Title,
                                FilenameOrder::FamilyNameTitle,
                            ] {
                                ui.selectable_value(&mut order, format, format.label());
                            }
                        })
                        .response
                        .labelled_by(caption.id);
                });
                ui.checkbox(&mut include_isbn, "Include ISBN when available");
                if order != options.filename_order || include_isbn != options.filename_isbn {
                    if let Err(e) = options.set_filename_format(order, include_isbn) {
                        self.message = format!("Could not save filename format: {e}");
                    }
                }
                let checked = draft.values.checked(&draft.old, pdf);
                let valid = checked.is_ok();
                let suggested = checked.and_then(|m| {
                    editing::filename_with_isbn(
                        &m.values,
                        extension(path)?,
                        options.filename_order,
                        options.filename_isbn,
                    )
                });
                let mut occupied = false;
                if let Ok(name) = &suggested {
                    ui.horizontal_wrapped(|ui| {
                        ui.strong("Suggested filename");
                        if ui.small_button("Copy filename").clicked() {
                            ui.ctx().copy_text(name.clone());
                            self.message = "Filename copied".into();
                        }
                    });
                    ui.label(metadata_text::display(name));
                    occupied = DestinationCheck::show(
                        &mut self.destination,
                        ui,
                        &path.with_file_name(name),
                        path,
                    );
                } else if let Err(err) = &suggested {
                    ui.label(err);
                }
                let changed = draft.values != draft.old;
                ui.horizontal_wrapped(|ui| {
                    if ui
                        .add_enabled(changed && valid, egui::Button::new("Review changes…"))
                        .clicked()
                    {
                        match draft.values.changes(&draft.old, pdf) {
                            Ok(changes) => {
                                self.review = Some((
                                    changes,
                                    CopyDestination::new(path, suggested.as_deref().ok(), occupied),
                                ))
                            }
                            Err(e) => self.message = e,
                        }
                    }
                    let apply = ui
                        .add_enabled(changed && valid, egui::Button::new("Save to open book"))
                        .clicked();
                    let copy = ui
                        .add_enabled(valid, egui::Button::new("Save edited copy…"))
                        .clicked();
                    if apply {
                        self.saving = Some(draft.save(ctx, path, path.to_owned(), Some(state)));
                    } else if copy {
                        self.copy = Some(CopyDestination::new(
                            path,
                            suggested.as_deref().ok(),
                            occupied,
                        ));
                    }
                    if let Ok(name) = suggested {
                        let dest = path.with_file_name(name);
                        if ui
                            .add_enabled(
                                !changed && !occupied && dest != path,
                                egui::Button::new("Rename open file"),
                            )
                            .on_disabled_hover_text(
                                "Save metadata changes before renaming the file.",
                            )
                            .clicked()
                        {
                            let (source, state, stamp) =
                                (path.to_owned(), state.to_owned(), draft.revision.clone());
                            self.saving = Some(task(ctx, move || {
                                if revision(&File::open(&source).map_err(|e| e.to_string())?)?
                                    != stamp
                                {
                                    return Err(
                                        "The file changed. Reopen the metadata editor.".into()
                                    );
                                }
                                crate::file_state::rename(&source, &dest, &state, &stamp.id)
                                    .map_err(|e| e.to_string())?;
                                Ok((dest, true))
                            }));
                        }
                    }
                });
            });
            if self.saving.is_some() {
                ui.spinner();
            }
            if !self.message.is_empty() {
                ui.label(&self.message);
            }
            close = ui.button("Close").clicked();
        });
        if self.saving.is_none() && (close || modal.should_close()) {
            self.draft = None;
        }
        Ok(None)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn disconnected_metadata_jobs_release_the_editor() {
        let mut editor = Editor::default();
        let ctx = egui::Context::default();
        let (sender, rx) = std::sync::mpsc::channel();
        editor.loading = Some(rx);
        drop(sender);
        let path = Path::new("book.epub");
        assert!(editor
            .show(&ctx, path, path, &mut Default::default())
            .is_err());
        assert!(editor.loading.is_none());
        let (sender, rx) = std::sync::mpsc::channel();
        editor.saving = Some(rx);
        drop(sender);
        editor
            .show(&ctx, path, path, &mut Default::default())
            .unwrap();
        assert!(editor.saving.is_none() && editor.message.contains("interrupted"));
    }
    #[test]
    #[ignore = "invoked by tests/check_library_roundtrip.py with generated Marsh Atlas editions"]
    fn edit_shared_catalog_editions() {
        let root = PathBuf::from(std::env::var_os("RUSTREADER_ROUNDTRIP_DIR").unwrap());
        let expected: serde_json::Value =
            serde_json::from_str(include_str!("../tests/fixtures/catalog/roundtrip.json")).unwrap();
        for name in ["marsh-epub2.epub", "marsh-epub3.epub", "marsh.pdf"] {
            let path = root.join("original").join(name);
            let draft = load(&path).unwrap();
            assert_eq!(
                draft.old.values[editing::TITLE],
                expected["title"].as_str().unwrap()
            );
            let mut edited = draft.old.clone();
            edited.values[editing::TITLE] = expected["readerTitle"].as_str().unwrap().into();
            let copy = root.join("reader").join(name);
            write_copy(&path, &copy, &draft.old, &edited, &draft.revision, None).unwrap();
            assert_eq!(read(&copy).unwrap(), edited);
        }
    }

    #[test]
    #[ignore = "set RUSTREADER_EDIT_FIXTURES to the OS-separated paths to EPUB/PDF acceptance copies"]
    fn verify_local_editions_after_editing() {
        let paths = std::env::var_os("RUSTREADER_EDIT_FIXTURES").unwrap();
        let dir = tempfile::tempdir().unwrap();
        for (i, path) in std::env::split_paths(&paths).enumerate() {
            let dest = dir
                .path()
                .join(format!("{i}.{}", extension(&path).unwrap()));
            let loaded = load(&path).unwrap();
            let mut fields = loaded.old.clone();
            let pdf = extension(&path).unwrap().eq_ignore_ascii_case("pdf");
            if let Some(person) = fields.contributors.first_mut() {
                person.name = "Verification contributor & Co.".into();
            }
            fields.creators.push(Credit {
                name: "Additional verification author".into(),
                role: String::new(),
            });
            fields.contributors.push(Credit {
                name: "Additional credit".into(),
                role: if pdf { String::new() } else { "trl".into() },
            });
            if let Some(first) = fields.subjects.first_mut() {
                first.value = "Verification, subject".into();
            }
            if fields.subjects.len() > 2 {
                fields.subjects.remove(1);
            }
            fields.subjects.push(Term {
                source: None,
                value: "Edition & text".into(),
            });
            fields.languages.push(Term {
                source: None,
                value: "de-CH".into(),
            });
            fields.values[editing::TITLE] = "Edited verification title".into();
            fields.values[editing::PUBLISHER] = "Test Verlag".into();
            fields.values[editing::YEAR] = "2019-05".into();
            fields.values[editing::AUTHOR] = "Verification author".into();
            if !loaded.isbn_locked {
                fields.values[editing::ISBN] = "978-0-19-870210-8".into();
            }
            write_copy(&path, &dest, &loaded.old, &fields, &loaded.revision, None).unwrap();
            read(&dest)
                .unwrap()
                .verify(
                    &fields
                        .checked(
                            &loaded.old,
                            extension(&path).unwrap().eq_ignore_ascii_case("pdf"),
                        )
                        .unwrap(),
                )
                .unwrap();
            assert_eq!(read(&path).unwrap(), loaded.old);
            if extension(&path).unwrap().eq_ignore_ascii_case("pdf") {
                let library = Path::new("target/release")
                    .join(reader_pdf::desktop_library().unwrap().file_name().unwrap());
                let original =
                    reader_pdf::Document::from_file(File::open(&path).unwrap(), &library).unwrap();
                let saved =
                    reader_pdf::Document::from_file(File::open(&dest).unwrap(), &library).unwrap();
                assert_eq!(original.count, saved.count);
                for page in [0, original.count / 2, original.count - 1] {
                    assert_eq!(
                        original.search_text(page).unwrap(),
                        saved.search_text(page).unwrap()
                    );
                    assert_eq!(
                        original.render(page, 256).unwrap().rgba,
                        saved.render(page, 256).unwrap().rgba
                    );
                }
                assert!(std::fs::read(&dest)
                    .unwrap()
                    .starts_with(&std::fs::read(&path).unwrap()));
            } else {
                let mut a = zip::ZipArchive::new(File::open(&path).unwrap()).unwrap();
                let mut b = zip::ZipArchive::new(File::open(&dest).unwrap()).unwrap();
                assert_eq!(a.len(), b.len());
                for n in 0..a.len() {
                    let f = a.by_index(n).unwrap();
                    let g = b.by_name(f.name()).unwrap();
                    if !f.name().ends_with(".opf") {
                        assert_eq!(f.crc32(), g.crc32());
                        assert_eq!(f.size(), g.size());
                    }
                }
            }
        }
    }

    #[test]
    fn in_place_edits_reopen_with_the_same_state_after_renaming() {
        let dir = tempfile::tempdir().unwrap();
        let positions = dir.path().join("positions");
        let a = dir.path().join("sample.epub");
        let b = dir.path().join("renamed.epub");
        std::fs::copy("tests/fixtures/illustrated.epub", &a).unwrap();
        let state = crate::file_state::position(&positions, &a);
        let draft = load(&a).unwrap();
        crate::file_state::rename(&a, &b, &state, &draft.revision.id).unwrap();
        let d = load(&b).unwrap();
        let open_reader = File::open(&b).unwrap();
        let mut new = d.old.clone();
        new.values[editing::TITLE] = "Another title".into();
        write_copy(&b, &b, &d.old, &new, &d.revision, Some(&state)).unwrap();
        assert_eq!(read(&b).unwrap(), new);
        assert_eq!(editing::read_epub(open_reader).unwrap(), d.old);
        assert_eq!(crate::file_state::position(&positions, &b), state);
        assert!(write_copy(&b, &b, &d.old, &new, &d.revision, Some(&state)).is_err());
    }
    #[test]
    fn edited_copies_round_trip_without_overwriting() {
        let dir = tempfile::tempdir().unwrap();
        for name in ["illustrated.epub", "extraction.pdf"] {
            let src = Path::new("tests/fixtures").join(name);
            let dest = dir.path().join(name);
            let old = read(&src).unwrap();
            let mut new = old.clone();
            new.values[editing::TITLE] = "Märchen & more".into();
            new.values[editing::YEAR] = "2019-05".into();
            write_copy(&src, &dest, &old, &new, &load(&src).unwrap().revision, None).unwrap();
            assert_eq!(read(&dest).unwrap(), new);
            assert!(
                write_copy(&src, &dest, &old, &new, &load(&src).unwrap().revision, None).is_err()
            );
            assert_eq!(read(&src).unwrap(), old);
        }
    }
}
