use super::DestinationCheck;
use eframe::egui;
use std::path::{Path, PathBuf};

pub(super) struct CopyDestination {
    name: String,
    focus: bool,
}

impl CopyDestination {
    pub(super) fn new(source: &Path, suggested: Option<&str>, occupied: bool) -> Self {
        let suggested = suggested.map(Path::new);
        let name = match suggested {
            Some(name) if !occupied && source.file_name() != name.file_name() => {
                name.to_string_lossy().into_owned()
            }
            _ => {
                let base = suggested.unwrap_or(source);
                let stem = base.file_stem().unwrap_or_default().to_string_lossy();
                // Reserve bytes for the suffix and extension without splitting a character.
                let end = stem
                    .char_indices()
                    .find(|(i, _)| *i >= 225)
                    .map_or(stem.len(), |(i, _)| i);
                let ext = source.extension().unwrap_or_default().to_string_lossy();
                format!("{} - edited.{ext}", &stem[..end])
            }
        };
        Self { name, focus: true }
    }

    fn destination(&self, source: &Path) -> Result<PathBuf, &'static str> {
        let name = self.name.trim();
        let file = Path::new(name);
        if file.file_name() != Some(std::ffi::OsStr::new(name)) || name.contains(['/', '\\']) {
            return Err("Enter a filename for the copy.");
        }
        let dest = source.with_file_name(name);
        if dest == source {
            return Err("Choose a different name for the copy.");
        }
        if !file
            .extension()
            .zip(source.extension())
            .is_some_and(|(a, b)| a.eq_ignore_ascii_case(b))
        {
            return Err("Keep the book’s original file extension.");
        }
        Ok(dest)
    }

    pub(super) fn show(
        &mut self,
        ctx: &egui::Context,
        source: &Path,
        check: &mut Option<DestinationCheck>,
    ) -> (Option<PathBuf>, bool) {
        let mut selected = None;
        let mut back = false;
        let modal = egui::Modal::new("edited copy destination".into()).show(ctx, |ui| {
            ui.set_width((ctx.screen_rect().width() * 0.76).min(510.));
            ui.heading("Save edited copy");
            let caption = ui.label("Filename");
            let input = crate::metadata_text::singleline(ui, &mut self.name, |field| {
                field.desired_width(f32::INFINITY)
            })
            .labelled_by(caption.id);
            if self.focus {
                input.request_focus();
                self.focus = false;
            }
            let enter = input.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            let folder = source.parent().unwrap_or(Path::new("."));
            ui.label(format!("Folder · {}", folder.display()));
            let dest = self.destination(source);
            let mut can_save = false;
            match &dest {
                Ok(path) => can_save = !DestinationCheck::show(check, ui, path, source),
                Err(message) => {
                    ui.label(*message);
                }
            }
            ui.separator();
            ui.horizontal_wrapped(|ui| {
                if ui
                    .add_enabled(can_save, egui::Button::new("Save here"))
                    .clicked()
                    || (enter && can_save)
                {
                    selected = dest.clone().ok();
                }
                if ui.button("Choose location…").clicked() {
                    let suggestion = dest.unwrap_or_else(|_| folder.to_owned());
                    selected = tinyfiledialogs::save_file_dialog(
                        "Save edited copy",
                        &suggestion.to_string_lossy(),
                    )
                    .map(PathBuf::from);
                }
                back = ui.button("Back to editing").clicked();
            });
        });
        (selected, back || modal.should_close())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn suggests_a_distinct_copy_and_validates_edits() {
        let source = Path::new("books").join("Scan.PDF");
        for (suggested, occupied, expected) in [
            (None, false, "Scan - edited.PDF"),
            (Some("Scan.PDF"), false, "Scan - edited.PDF"),
            (Some("Atlas.PDF"), false, "Atlas.PDF"),
            (Some("Atlas.PDF"), true, "Atlas - edited.PDF"),
        ] {
            let copy = CopyDestination::new(&source, suggested, occupied);
            assert_eq!(
                copy.destination(&source).unwrap(),
                source.with_file_name(expected)
            );
        }
        let mut copy = CopyDestination::new(&source, None, false);
        for name in [
            "",
            "..",
            "Scan.PDF",
            "dir/page.pdf",
            "dir\\page.pdf",
            "book.epub",
        ] {
            copy.name = name.to_owned();
            assert!(copy.destination(&source).is_err(), "{name}");
        }
        copy.name = "Grüße.pdf".into();
        assert_eq!(
            copy.destination(&source).unwrap(),
            source.with_file_name("Grüße.pdf")
        );
    }
}
