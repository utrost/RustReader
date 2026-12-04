use eframe::egui::{self, Color32, FontFamily, FontId};
use serde::{Deserialize, Serialize};
use std::io;
use std::path::Path;

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub enum Theme {
    #[default]
    Light,
    Sepia,
    Dark,
    Contrast,
}

impl Theme {
    fn visuals(self) -> egui::Visuals {
        let mut visuals = if self == Self::Dark {
            egui::Visuals::dark()
        } else {
            egui::Visuals::light()
        };
        visuals.panel_fill = match self {
            Self::Light => Color32::from_rgb(250, 248, 240),
            Self::Sepia => Color32::from_rgb(237, 220, 184),
            Self::Dark => Color32::from_rgb(29, 30, 32),
            Self::Contrast => Color32::WHITE,
        };
        visuals.override_text_color = match self {
            Self::Light => None,
            Self::Sepia => Some(Color32::from_rgb(60, 43, 26)),
            Self::Dark => Some(Color32::from_gray(226)),
            Self::Contrast => Some(Color32::BLACK),
        };
        visuals
    }

    pub fn apply(self, ctx: &egui::Context) {
        ctx.set_visuals(self.visuals());
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ReadingStyle {
    pub size: f32,
    pub sans: bool,
    pub spacing: f32,
    pub margin: f32,
    pub theme: Theme,
}
impl Default for ReadingStyle {
    fn default() -> Self {
        Self {
            size: 22.,
            sans: false,
            spacing: 1.,
            margin: 16.,
            theme: Theme::Light,
        }
    }
}

#[derive(Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Overrides {
    pub size: Option<f32>,
    sans: Option<bool>,
    spacing: Option<f32>,
    margin: Option<f32>,
    theme: Option<Theme>,
}

impl Overrides {
    pub fn apply(self, defaults: ReadingStyle) -> ReadingStyle {
        ReadingStyle {
            size: self.size.unwrap_or(defaults.size),
            sans: self.sans.unwrap_or(defaults.sans),
            spacing: self.spacing.unwrap_or(defaults.spacing),
            margin: self.margin.unwrap_or(defaults.margin),
            theme: self.theme.unwrap_or(defaults.theme),
        }
        .bounded()
    }
    pub fn between(base: ReadingStyle, value: ReadingStyle) -> Option<Self> {
        (base != value).then_some(Self {
            size: (base.size != value.size).then_some(value.size),
            sans: (base.sans != value.sans).then_some(value.sans),
            spacing: (base.spacing != value.spacing).then_some(value.spacing),
            margin: (base.margin != value.margin).then_some(value.margin),
            theme: (base.theme != value.theme).then_some(value.theme),
        })
    }
}

impl ReadingStyle {
    pub fn bounded(mut self) -> Self {
        self.size = self.size.clamp(14., 42.);
        self.spacing = self.spacing.clamp(1., 1.8);
        self.margin = self.margin.clamp(4., 80.);
        self
    }

    pub fn font(self) -> FontId {
        FontId::new(
            self.size,
            if self.sans {
                FontFamily::Proportional
            } else {
                FontFamily::Name("Reading".into())
            },
        )
    }

    pub fn read(path: &Path) -> Self {
        std::fs::read(path)
            .ok()
            .and_then(|b| serde_json::from_slice::<Self>(&b).ok())
            .unwrap_or_default()
            .bounded()
    }

    pub fn write(self, path: &Path) -> io::Result<()> {
        save(path, &self)
    }

    pub fn controls(&mut self, ui: &mut egui::Ui, epub: bool) {
        if epub {
            ui.add(egui::Slider::new(&mut self.size, 14.0..=42.0).text("Text size"));
            ui.horizontal(|ui| {
                ui.selectable_value(&mut self.sans, false, "Serif");
                ui.selectable_value(&mut self.sans, true, "Sans serif");
            });
            ui.add(
                egui::Slider::new(&mut self.spacing, 1.0..=1.8)
                    .step_by(0.1)
                    .text("Line spacing"),
            );
            ui.add(egui::Slider::new(&mut self.margin, 4.0..=80.0).text("Margins"));
            ui.separator();
        }
        ui.label("Appearance");
        ui.horizontal_wrapped(|ui| {
            for (theme, name) in [
                (Theme::Light, "Light"),
                (Theme::Sepia, "Sepia"),
                (Theme::Dark, "Dark"),
                (Theme::Contrast, "High contrast"),
            ] {
                ui.selectable_value(&mut self.theme, theme, name);
            }
        });
    }
}

pub fn save(path: &Path, value: &impl Serialize) -> io::Result<()> {
    let dir = path.parent().unwrap();
    std::fs::create_dir_all(dir)?;
    let temp = tempfile::NamedTempFile::new_in(dir)?;
    serde_json::to_writer(temp.as_file(), value)?;
    temp.persist(path)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn one_books_margin_override_follows_later_device_font_and_theme_changes() {
        let first = ReadingStyle::default();
        let custom = ReadingStyle {
            margin: 48.,
            ..first
        };
        let overrides = Overrides::between(first, custom).unwrap();
        let later = ReadingStyle {
            size: 29.,
            theme: Theme::Dark,
            ..first
        };
        assert_eq!(
            overrides.apply(later),
            ReadingStyle {
                margin: 48.,
                ..later
            }
        );
        assert!(Overrides::between(first, first).is_none());
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("appearance.json");
        later.write(&path).unwrap();
        assert_eq!(ReadingStyle::read(&path), later);
    }
}
