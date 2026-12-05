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
fn read(path: &Path) -> Result<Values> {
    let source = File::open(path).map_err(|e| e.to_string())?;
    if extension(path)?.eq_ignore_ascii_case("epub") {
        editing::read_epub(source)
    } else {
        reader_pdf::editing::read_pdf(source)
    }
}
fn save(source: &Path, destination: &Path, old: &Values, new: &Values) -> Result<()> {
    let ext = extension(source)?;
    if !extension(destination)?.eq_ignore_ascii_case(ext) {
        return Err(format!("Choose a .{ext} filename"));
    }
    let input = File::open(source).map_err(|e| e.to_string())?;
    let dir = destination
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let mut tmp = tempfile::NamedTempFile::new_in(dir).map_err(|e| e.to_string())?;
    if ext.eq_ignore_ascii_case("epub") {
        editing::write_epub(input, tmp.as_file_mut(), old, new)?;
    } else {
        reader_pdf::editing::write_pdf(input, tmp.as_file_mut(), old, new)?;
    }
    tmp.as_file().sync_all().map_err(|e| e.to_string())?;
    tmp.persist_noclobber(destination)
        .map_err(|e| format!("Could not create {}: {}", destination.display(), e.error))?;
    Ok(())
}

#[derive(Default)]
pub struct Editor {
    loading: Option<Receiver<Result<Values>>>,
    draft: Option<(Values, Values)>,
    saving: Option<Receiver<Result<PathBuf>>>,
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
            let path = path.to_owned();
            self.message.clear();
            self.loading = Some(task(ui.ctx(), move || read(&path)));
        }
        if self.loading.is_some() || self.saving.is_some() {
            ui.spinner();
        }
        if !self.message.is_empty() {
            ui.label(&self.message);
        }
    }
    pub fn show(&mut self, ctx: &egui::Context, path: &Path) -> Result<()> {
        if let Some(result) = self.loading.as_ref().and_then(|r| r.try_recv().ok()) {
            self.loading = None;
            let fields = result?;
            self.draft = Some((fields.clone(), fields));
        }
        if let Some(result) = self.saving.as_ref().and_then(|r| r.try_recv().ok()) {
            self.saving = None;
            match result {
                Ok(dest) => {
                    self.message = format!("Saved {}", dest.display());
                    self.draft = None;
                }
                Err(err) => self.message = err,
            }
        }
        let Some((old, new)) = &mut self.draft else {
            return Ok(());
        };
        let mut close = false;
        let modal = egui::Modal::new("metadata editor".into()).show(ctx, |ui| {
            ui.heading("Edit book metadata");
            for (name, value) in LABELS.iter().zip(new.iter_mut()) {
                let label = ui.label(*name);
                ui.text_edit_singleline(value).labelled_by(label.id);
            }
            let suggested =
                editing::validate(old, new).and_then(|_| editing::filename(new, extension(path)?));
            match suggested {
                Ok(name) => {
                    ui.label(format!("Suggested filename: {name}"));
                    if ui
                        .add_enabled(
                            self.saving.is_none(),
                            egui::Button::new("Save edited copy…"),
                        )
                        .clicked()
                    {
                        let suggested = path.with_file_name(name);
                        if let Some(dest) = tinyfiledialogs::save_file_dialog(
                            "Save edited copy",
                            &suggested.to_string_lossy(),
                        ) {
                            let dest = PathBuf::from(dest);
                            let (source, old, new) = (path.to_owned(), old.clone(), new.clone());
                            self.saving = Some(task(ctx, move || {
                                save(&source, &dest, &old, &new)?;
                                Ok(dest)
                            }));
                        }
                    }
                }
                Err(err) => {
                    ui.label(err);
                }
            }
            if !self.message.is_empty() {
                ui.label(&self.message);
            }
            close = ui.button("Close").clicked();
        });
        if self.saving.is_none() && (close || modal.should_close()) {
            self.draft = None;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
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
            save(&src, &dest, &old, &new).unwrap();
            assert_eq!(read(&dest).unwrap(), new);
            assert!(save(&src, &dest, &old, &new).is_err());
            assert_eq!(read(&src).unwrap(), old);
        }
    }
}
