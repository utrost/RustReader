use directories::ProjectDirs;
use eframe::egui;
use reader_core::editing::FilenameOrder;
use serde::{Deserialize, Serialize};
use std::io;
use std::path::PathBuf;

#[derive(Default, Deserialize, Serialize)]
#[serde(default)]
pub struct Options {
    pub dictionary_german: bool,
    pub dictionaries: [Option<PathBuf>; 2],
    pub copy_with_source: bool,
    pub filename_order: FilenameOrder,
    pub filename_isbn: bool,
    crop_resolution: Option<u16>,
    pub ocr: crate::ocr_engine::Config,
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

    pub(crate) fn update(&mut self, change: impl FnOnce(&mut Self)) -> io::Result<()> {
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
    pub fn set_filename_format(&mut self, order: FilenameOrder, isbn: bool) -> io::Result<()> {
        self.update(|opts| {
            opts.filename_order = order;
            opts.filename_isbn = isbn;
        })
    }

    pub fn ocr_setup(&mut self, ui: &mut egui::Ui) -> io::Result<()> {
        let mut next = self.ocr.clone();
        egui::CollapsingHeader::new("OCR setup").show(ui, |ui| {
            ui.strong("Tesseract executable");
            ui.label(
                next.executable
                    .as_ref()
                    .map_or_else(|| "Find automatically".into(), |p| p.display().to_string()),
            );
            if ui.button("Choose executable…").clicked() {
                if let Some(path) = tinyfiledialogs::open_file_dialog(
                    "Choose Tesseract executable",
                    next.executable
                        .as_ref()
                        .and_then(|p| p.to_str())
                        .unwrap_or(""),
                    None,
                ) {
                    next.executable = Some(path.into());
                }
            }
            ui.strong("Language data folder");
            ui.label(next.data.as_ref().map_or_else(
                || "Use Tesseract’s installed data".into(),
                |p| p.display().to_string(),
            ));
            if ui.button("Choose tessdata folder…").clicked() {
                if let Some(path) = tinyfiledialogs::select_folder_dialog(
                    "Choose the folder containing traineddata files",
                    next.data.as_ref().and_then(|p| p.to_str()).unwrap_or(""),
                ) {
                    next.data = Some(path.into());
                }
            }
            if (next.executable.is_some() || next.data.is_some())
                && ui.button("Use automatic settings").clicked()
            {
                next = Default::default();
            }
        });
        if next != self.ocr {
            self.update(|o| o.ocr = next)?;
        }
        Ok(())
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
            if let Err(e) = self.ocr_setup(ui) {
                *error = format!("Could not save OCR settings: {e}");
            }
            if ui.button("Keyboard controls (F1)").clicked() {
                *help = true;
                return true;
            }
            ui.button("Done").clicked()
        });
        modal.inner || modal.should_close()
    }
}
