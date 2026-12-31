use crate::{metadata_text, Document, Reader, Theme};
use eframe::egui;
#[derive(Default)]
pub(super) struct Inspector {
    open: bool,
    loading: Option<std::sync::mpsc::Receiver<Result<reader_core::Fields, String>>>,
    rows: reader_core::Fields,
}
impl Inspector {
    fn select(&mut self, ui: &mut egui::Ui, path: &std::path::Path) {
        let before = self.open;
        ui.horizontal(|ui| {
            ui.selectable_value(&mut self.open, false, "Summary");
            ui.selectable_value(&mut self.open, true, "All embedded fields");
        });
        if !self.open {
            self.loading = None;
            self.rows.clear();
        } else if !before {
            let path = path.to_owned();
            self.loading = Some(crate::pdf_navigation::task(ui.ctx(), move || {
                let file = std::fs::File::open(&path).map_err(|e| e.to_string())?;
                crate::metadata_report::extract(file, &path, crate::metadata_report::Mode::Embedded)
                    .map(|r| r.embedded_fields())
            }));
        }
        if let Some(result) = crate::jobs::result(&mut self.loading) {
            self.rows = result.unwrap_or_else(|e| vec![("Metadata error".into(), e)]);
        }
        if self.loading.is_some() {
            ui.label("Reading embedded metadata…");
        }
    }
}
pub(super) fn show(
    ctx: &egui::Context,
    r: &mut Reader,
    theme: Theme,
    open: &mut bool,
    filter: &mut String,
    max_side_width: f32,
) {
    r.load_details(ctx);
    egui::SidePanel::right("details")
        .frame(theme.side_panel(ctx))
        .default_width(315_f32.min(max_side_width))
        .width_range(160.0..=max_side_width)
        .show(ctx, |ui| {
            ui.add_space(5.);
            ui.horizontal(|ui| {
                ui.heading("Book details");
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.small_button("Close").clicked() {
                        *open = false;
                    }
                });
            });
            let embedded = !reader_core::markdown::is_markdown(&r.path);
            if embedded {
                r.extract.metadata_button(ui, &r.path);
            }
            if embedded && matches!(r.doc, Document::Epub(_) | Document::Pdf(_)) {
                r.metadata_editor.button(ui, &r.path);
            }
            match &r.doc {
                Document::Pdf(p) if !p.details_loaded => {
                    ui.label("Reading PDF metadata…");
                }
                Document::Comic(c) if c.details_pending() => {
                    ui.label("Reading ComicInfo.xml…");
                }
                _ => (),
            }
            ui.separator();
            if embedded {
                r.metadata_inspector.select(ui, &r.path);
            }
            let fields = if r.metadata_inspector.open {
                &r.metadata_inspector.rows
            } else {
                r.doc.fields()
            };
            if r.metadata_inspector.open || fields.len() > 6 || !filter.is_empty() {
                metadata_text::singleline(ui, filter, |field| field.hint_text("Filter fields"));
            }
            let query = metadata_text::display(filter.trim()).to_lowercase();
            let matches = |key: &str, value: &str| {
                query.is_empty()
                    || key.to_lowercase().contains(&query)
                    || value.to_lowercase().contains(&query)
            };
            egui::ScrollArea::vertical().show(ui, |ui| {
                crate::keyboard::scroll_region(ui, "Scroll book details");
                let mut found = false;
                for (k, v) in fields {
                    let k = metadata_text::display(k);
                    let v = metadata_text::display(v);
                    if !matches(&k, &v) {
                        continue;
                    }
                    found = true;
                    ui.label(egui::RichText::new(k).small().strong());
                    ui.label(v);
                    ui.add_space(8.)
                }
                let path = r.path.to_string_lossy();
                let file = metadata_text::display(&path);
                if matches("File", &file) {
                    ui.label(egui::RichText::new("File").small().strong());
                    ui.label(file);
                } else if !found {
                    ui.label("No matching fields.");
                }
            });
        });
}
