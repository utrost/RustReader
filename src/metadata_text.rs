use eframe::egui;
use icu_normalizer::ComposingNormalizer;
use std::borrow::Cow;

// egui lays out individual characters. Use composed glyphs when Unicode defines one.
pub fn display(text: &str) -> Cow<'_, str> {
    ComposingNormalizer::new_nfc().normalize(text)
}

pub fn singleline(
    ui: &mut egui::Ui,
    value: &mut String,
    configure: impl FnOnce(egui::TextEdit<'_>) -> egui::TextEdit<'_>,
) -> egui::Response {
    let mut buffer = display(value);
    let mut output = configure(egui::TextEdit::singleline(&mut buffer)).show(ui);
    if output.response.changed() {
        // A paste or dead key can introduce combining characters. Translate the
        // selection to the character offsets the next frame will display.
        if let Cow::Owned(composed) = display(&buffer) {
            if let Some(mut range) = output.state.cursor.char_range() {
                for cursor in [&mut range.primary, &mut range.secondary] {
                    let prefix = egui::TextBuffer::char_range(&buffer, 0..cursor.index);
                    cursor.index = display(prefix).chars().count();
                }
                output.state.cursor.set_char_range(Some(range));
                output.state.store(ui.ctx(), output.response.id);
            }
            *value = composed;
        } else {
            *value = buffer.into_owned();
        }
    }
    output.response
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn metadata_field_displays_composed_umlauts_without_modifying_source() {
        let source = "A\u{308}O\u{308}U\u{308} a\u{308}o\u{308}u\u{308} ß";
        const EXPECTED: &str = "ÄÖÜ äöü ß";
        let mut value = source.to_owned();
        let ctx = egui::Context::default();
        let frame = ctx.run(Default::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                assert!(!singleline(ui, &mut value, |field| field).changed());
            });
        });
        assert!(frame.shapes.iter().any(|s| matches!(&s.shape,
            egui::Shape::Text(t) if t.galley.text() == EXPECTED)));
        assert_eq!(value, source);
    }

    #[test]
    fn cursor_stays_after_a_pasted_decomposed_letter() {
        let ctx = egui::Context::default();
        let mut value = String::from("ll");
        let mut frame = |events, focus| {
            let input = egui::RawInput {
                events,
                ..Default::default()
            };
            let _ = ctx.run(input, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    let response = singleline(ui, &mut value, |field| field);
                    if focus {
                        response.request_focus();
                        let mut state = egui::TextEdit::load_state(ctx, response.id).unwrap();
                        state
                            .cursor
                            .set_char_range(Some(egui::text::CCursorRange::one(
                                egui::text::CCursor::new(0),
                            )));
                        state.store(ctx, response.id);
                    }
                });
            });
        };
        frame(vec![], true);
        frame(vec![egui::Event::Paste("Mu\u{308}".into())], false);
        frame(vec![egui::Event::Text("x".into())], false);
        assert_eq!(value, "Müxll");
    }
}
