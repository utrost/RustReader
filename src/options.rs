use directories::ProjectDirs;
use eframe::egui;
use serde::{Deserialize, Serialize};
use std::io;
use std::path::PathBuf;

#[derive(Default, Deserialize, Serialize)]
#[serde(default)]
pub struct Options {
    pub copy_with_source: bool,
}

impl Options {
    fn path() -> io::Result<PathBuf> {
        ProjectDirs::from("", "RustReader", "RustReader")
            .map(|dirs| dirs.data_local_dir().join("options.json"))
            .ok_or_else(|| io::Error::other("Could not locate application data folder"))
    }

    pub fn load() -> Self {
        Self::path()
            .ok()
            .and_then(|path| std::fs::read(path).ok())
            .and_then(|data| serde_json::from_slice(&data).ok())
            .unwrap_or_default()
    }

    pub fn dialog(&mut self, ctx: &egui::Context, error: &mut String, help: &mut bool) -> bool {
        let modal = egui::Modal::new("reader options".into()).show(ctx, |ui| {
            ui.set_max_width(360.);
            ui.heading("Reading options");
            if ui
                .checkbox(&mut self.copy_with_source, "Copy with source reference")
                .changed()
            {
                if let Err(e) = Self::path().and_then(|p| crate::appearance::save(&p, self)) {
                    self.copy_with_source = !self.copy_with_source;
                    *error = format!("Could not save reading options: {e}");
                }
            }
            ui.label("Append the book and passage location when copying selected text.");
            if ui.button("Keyboard controls (F1)").clicked() {
                *help = true;
                return true;
            }
            ui.button("Done").clicked()
        });
        modal.inner || modal.should_close()
    }
}
