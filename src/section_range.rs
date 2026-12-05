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
                if self.focus {
                    field.request_focus();
                    self.focus = false;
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
