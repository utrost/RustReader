use directories::ProjectDirs;
use eframe::egui;
use reader_core::editing::FilenameOrder;
use serde::{Deserialize, Serialize};
use std::io;
use std::path::PathBuf;

#[derive(Default, Deserialize, Serialize)]
#[serde(default)]
pub struct Options {
    pub copy_with_source: bool,
    pub filename_order: FilenameOrder,
    crop_resolution: Option<u16>,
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

    fn update(&mut self, change: impl FnOnce(&mut Self)) -> io::Result<()> {
        let path = Self::path()?;
        let _lock = crate::file_state::lock(&path)?;
        let mut saved = Self::load();
        change(&mut saved);
        crate::appearance::save(&path, &saved)?;
        *self = saved;
        Ok(())
    }

    pub fn crop_resolution(&self) -> u16 {
        self.crop_resolution
            .filter(|v| matches!(v, 1024 | 2048 | 4096))
            .unwrap_or(2048)
    }
    pub fn set_crop_resolution(&mut self, value: u16) -> io::Result<()> {
        self.crop_resolution = Some(value);
        self.update(|opts| opts.crop_resolution = Some(value))
    }
    pub fn set_filename_order(&mut self, order: FilenameOrder) -> io::Result<()> {
        self.update(|opts| opts.filename_order = order)
    }

    pub fn dialog(&mut self, ctx: &egui::Context, error: &mut String, help: &mut bool) -> bool {
        let modal = egui::Modal::new("reader options".into()).show(ctx, |ui| {
            ui.set_max_width(360.);
            ui.heading("Reading options");
            if ui
                .checkbox(&mut self.copy_with_source, "Copy with source reference")
                .changed()
            {
                let new = self.copy_with_source;
                if let Err(e) = self.update(|o| o.copy_with_source = new) {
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
