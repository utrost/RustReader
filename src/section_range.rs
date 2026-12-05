use eframe::egui;
use reader_core::Result;

/// One-based, inclusive numbers as shown to a reader.
pub struct SectionRange {
    first: String,
    last: String,
    focus: bool,
}
impl SectionRange {
    pub fn new(first: usize, last: usize) -> Self {
        Self {
            first: first.to_string(),
            last: last.to_string(),
            focus: true,
        }
    }
    pub fn show(&mut self, ui: &mut egui::Ui, count: usize) -> Result<(usize, usize)> {
        ui.horizontal_wrapped(|ui| {
            for (value, label) in [(&mut self.first, "From"), (&mut self.last, "Through")] {
                let name = ui.label(label);
                let field = ui
                    .add(egui::TextEdit::singleline(value).desired_width(58.))
                    .labelled_by(name.id);
                let first_focus = self.focus && ui.is_enabled() && !ui.is_sizing_pass();
                if first_focus {
                    field.request_focus();
                    self.focus = false;
                }
                if first_focus || field.gained_focus() {
                    use egui::text::{CCursor, CCursorRange};
                    let mut state =
                        egui::TextEdit::load_state(ui.ctx(), field.id).unwrap_or_default();
                    state.cursor.set_char_range(Some(CCursorRange::two(
                        CCursor::new(0),
                        CCursor::new(value.chars().count()),
                    )));
                    state.store(ui.ctx(), field.id);
                }
            }
            ui.label(format!("of {count}"));
        });
        let result = parse_bounds(&self.first, &self.last, count);
        if let Err(message) = &result {
            ui.label(message);
        }
        result
    }
}
fn parse_bounds(first: &str, last: &str, count: usize) -> Result<(usize, usize)> {
    let parse = |text: &str| {
        text.trim()
            .parse::<usize>()
            .ok()
            .filter(|n| (1..=count).contains(n))
    };
    let first = parse(first).ok_or_else(|| format!("Enter a start from 1 through {count}."))?;
    let last = parse(last).ok_or_else(|| format!("Enter an end from 1 through {count}."))?;
    if last < first {
        return Err("The end must follow the start.".into());
    }
    Ok((first, last))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn typing_replaces_each_default_when_tabbing_through_the_modal() {
        let ctx = egui::Context::default();
        let mut range = SectionRange::new(1, 2);
        let mut frame = |events: Vec<egui::Event>| {
            let _ = ctx.run(
                egui::RawInput {
                    events,
                    ..Default::default()
                },
                |ctx| {
                    egui::Modal::new("range test".into()).show(ctx, |ui| {
                        let _ = range.show(ui, 53);
                    });
                },
            );
        };
        frame(vec![]);
        frame(vec![]);
        frame(vec![egui::Event::Text("44".into())]);
        frame(vec![egui::Event::Key {
            key: egui::Key::Tab,
            physical_key: Some(egui::Key::Tab),
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        }]);
        frame(vec![]);
        frame(vec![egui::Event::Text("46".into())]);
        assert_eq!(parse_bounds(&range.first, &range.last, 53), Ok((44, 46)));
    }
    #[test]
    fn typed_range_validates_both_fields_before_starting_work() {
        assert_eq!(parse_bounds("42", " 48 ", 51).unwrap(), (42, 48));
        for (a, b) in [
            ("", "3"),
            ("8", ""),
            ("3", "2"),
            ("0", "4"),
            ("2", "52"),
            ("x", "3"),
        ] {
            assert!(parse_bounds(a, b, 51).is_err());
        }
    }
}
