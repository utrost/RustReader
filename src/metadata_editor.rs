use crate::pdf_navigation::task;
use eframe::egui;
use reader_core::{
    editing::{self, Values, LABELS},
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
#[cfg(test)]
fn read(path: &Path) -> Result<Values> {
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
    old: Values,
    values: Values,
    revision: Revision,
    isbn_locked: bool,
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
    old: &Values,
    new: &Values,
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
    editing::verify(&checked, new)?;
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
#[derive(Default)]
pub struct Editor {
    loading: Option<Receiver<Result<Draft>>>,
    draft: Option<Draft>,
    saving: Option<Receiver<Result<(PathBuf, bool)>>>,
    message: String,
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
    ) -> Result<Option<PathBuf>> {
        if let Some(result) = self.loading.as_ref().and_then(|r| r.try_recv().ok()) {
            self.loading = None;
            self.draft = Some(result?);
        }
        if let Some(result) = self.saving.as_ref().and_then(|r| r.try_recv().ok()) {
            self.saving = None;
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
        let mut close = false;
        let modal = egui::Modal::new("metadata editor".into()).show(ctx, |ui| {
            ui.set_width((ctx.screen_rect().width() * 0.76).min(520.));
            ui.heading("Edit book metadata");
            ui.label(path.file_name().unwrap_or_default().to_string_lossy());
            ui.separator();
            ui.add_enabled_ui(self.saving.is_none(), |ui| {
                egui::Grid::new("metadata fields")
                    .num_columns(2)
                    .spacing([12., 8.])
                    .show(ui, |ui| {
                        for (i, (label, value)) in
                            LABELS.iter().zip(draft.values.iter_mut()).enumerate()
                        {
                            let locked = i == editing::ISBN && draft.isbn_locked;
                            let caption =
                                ui.label(if locked { "ISBN (package ID)" } else { *label });
                            let mut field = egui::TextEdit::singleline(value)
                                .desired_width(ui.available_width());
                            if i == editing::YEAR {
                                field = field.hint_text("YYYY, YYYY-MM or YYYY-MM-DD");
                            }
                            if locked {
                                field = field.interactive(false);
                            }
                            ui.add(field).labelled_by(caption.id);
                            ui.end_row();
                        }
                    });
                ui.separator();
                let suggested = editing::validate(&draft.old, &draft.values)
                    .and_then(|_| editing::filename(&draft.values, extension(path)?));
                if let Ok(name) = &suggested {
                    ui.strong("Suggested filename");
                    ui.label(name);
                } else if let Err(err) = &suggested {
                    ui.label(err);
                }
                let changed = draft.values != draft.old;
                ui.horizontal_wrapped(|ui| {
                    let valid = editing::validate(&draft.old, &draft.values).is_ok();
                    let apply = ui
                        .add_enabled(changed && valid, egui::Button::new("Save to open book"))
                        .clicked();
                    let copy = ui
                        .add_enabled(valid, egui::Button::new("Save edited copy…"))
                        .clicked();
                    if apply || copy {
                        let dest = if apply {
                            Some(path.to_owned())
                        } else {
                            let name = suggested
                                .as_ref()
                                .ok()
                                .map(|n| path.with_file_name(n))
                                .unwrap_or_else(|| path.to_owned());
                            tinyfiledialogs::save_file_dialog(
                                "Save edited copy",
                                &name.to_string_lossy(),
                            )
                            .map(PathBuf::from)
                        };
                        if let Some(dest) = dest {
                            let (old, new, stamp) = (
                                draft.old.clone(),
                                draft.values.clone(),
                                draft.revision.clone(),
                            );
                            let (source, state) = (path.to_owned(), state.to_owned());
                            self.saving = Some(task(ctx, move || {
                                write_copy(
                                    &source,
                                    &dest,
                                    &old,
                                    &new,
                                    &stamp,
                                    apply.then_some(state.as_path()),
                                )?;
                                Ok((dest, apply))
                            }));
                        }
                    }
                    if let Ok(name) = suggested {
                        let dest = path.with_file_name(name);
                        if ui
                            .add_enabled(
                                !changed && dest != path,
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
            fields[editing::TITLE] = "Edited verification title".into();
            fields[editing::PUBLISHER] = "Test Verlag".into();
            fields[editing::YEAR] = "2019-05".into();
            fields[editing::AUTHOR] = "Verification author".into();
            if !loaded.isbn_locked {
                fields[editing::ISBN] = "978-0-19-870210-8".into();
            }
            write_copy(&path, &dest, &loaded.old, &fields, &loaded.revision, None).unwrap();
            editing::verify(&read(&dest).unwrap(), &fields).unwrap();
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
        new[editing::TITLE] = "Another title".into();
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
            new[editing::TITLE] = "Märchen & more".into();
            new[editing::YEAR] = "2019-05".into();
            write_copy(&src, &dest, &old, &new, &load(&src).unwrap().revision, None).unwrap();
            assert_eq!(read(&dest).unwrap(), new);
            assert!(
                write_copy(&src, &dest, &old, &new, &load(&src).unwrap().revision, None).is_err()
            );
            assert_eq!(read(&src).unwrap(), old);
        }
    }
}
