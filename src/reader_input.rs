use crate::{App, Document};
use eframe::egui;

pub(super) struct Shortcuts {
    pub(super) busy: bool,
    pub(super) focus_toolbar: bool,
    pub(super) page_shortcut: bool,
    pub(super) open_shortcut: bool,
    pub(super) focus_find: bool,
    pub(super) step: Option<bool>,
}
impl App {
    pub(super) fn reader_input(&mut self, ctx: &egui::Context) -> Shortcuts {
        let busy = self.recent_books.is_some()
            || self.cloud.open
            || self.reader.as_ref().is_some_and(|r| r.dictionary.active())
            || self.find.dialog()
            || self.options_open
            || self.keyboard_help
            || self.page_actions.is_some()
            || self.marks_panel.editing()
            || self.reader.as_ref().is_some_and(|r| {
                r.fixed.navigation.dialog
                    || r.illustrations.expanded.is_some()
                    || r.metadata_editor.active()
                    || r.extract.active()
                    || r.extended.reviewing()
            });
        if !busy && ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::F1)) {
            self.keyboard_help = true;
        }
        let switch_focus =
            !busy && ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::F6));
        let focus_toolbar = switch_focus && !ctx.wants_keyboard_input();
        if switch_focus {
            if focus_toolbar {
                self.focus_mode = false;
            } else {
                ctx.memory_mut(|m| {
                    if let Some(id) = m.focused() {
                        m.surrender_focus(id);
                    }
                });
            }
        }
        let page_shortcut =
            !busy && ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::F7));
        let open_shortcut =
            !busy && ctx.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, egui::Key::O));
        let searchable = !busy
            && self
                .reader
                .as_ref()
                .is_some_and(|r| !matches!(r.doc, Document::Comic(_)));
        if searchable
            && ctx.input_mut(|i| {
                i.consume_key(
                    egui::Modifiers::COMMAND | egui::Modifiers::SHIFT,
                    egui::Key::E,
                )
            })
        {
            if let Some(r) = &mut self.reader {
                r.extract.open_range(&r.doc, &r.pos);
            }
        }
        let mut focus_find =
            searchable && ctx.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, egui::Key::F));
        if searchable {
            if let Some(r) = &mut self.reader {
                if focus_find && r.find_phrase.is_none() {
                    let quote = r
                        .selection
                        .as_ref()
                        .and_then(|range| r.chapter.text.get(range.clone()))
                        .or_else(|| r.fixed.selected.as_ref().map(|mark| mark.quote.as_str()));
                    if let Some(quote) = quote.filter(|s| !s.trim().is_empty()) {
                        match reader_core::search::selected_phrase(quote) {
                            Ok(phrase) => r.find_phrase = Some(phrase),
                            Err(e) => r.warning = e,
                        }
                    }
                }
                if let Some(phrase) = r.find_phrase.take() {
                    r.selection = None;
                    r.fixed.selected = None;
                    self.find.find_phrase(phrase);
                    focus_find = true;
                }
            }
        }
        let step = searchable
            .then(|| {
                ctx.input_mut(|i| {
                    if i.consume_key(egui::Modifiers::SHIFT, egui::Key::F3) {
                        Some(false)
                    } else {
                        i.consume_key(egui::Modifiers::NONE, egui::Key::F3)
                            .then_some(true)
                    }
                })
            })
            .flatten();
        if focus_find || step.is_some() {
            self.find.open = true;
            self.contents = false;
            focus_find |= self.find.hits.is_empty();
        }
        if !busy
            && self.reader.is_some()
            && ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::F9))
        {
            self.focus_mode = !self.focus_mode;
        }
        if focus_find || step.is_some() {
            if let Some(r) = &mut self.reader {
                if r.previews.open {
                    r.previews.toggle();
                }
            }
        }
        if focus_find || step.is_some() || open_shortcut {
            self.focus_mode = false;
        }
        if !self.find.dialog()
            && !self.reader.as_ref().is_some_and(|r| {
                r.fixed.navigation.dialog
                    || r.metadata_editor.active()
                    || r.extract.active()
                    || r.extended.reviewing()
            })
            && !self.options_open
            && !self.keyboard_help
            && self.page_actions.is_none()
            && !self
                .reader
                .as_ref()
                .is_some_and(|r| r.illustrations.expanded.is_some())
            && ctx.input(|i| i.key_pressed(egui::Key::Escape))
        {
            if let Some(reader) = self.reader.as_mut().filter(|r| r.extended.active()) {
                reader.extended.clear();
            } else if let Some(reader) = self
                .reader
                .as_mut()
                .filter(|r| r.fixed.can_cancel_selection())
            {
                reader.fixed.cancel_selection();
            } else if self.marks_panel.editing() {
                self.marks_panel.close_editor();
            } else if self.focus_mode {
                self.focus_mode = false;
            } else if self.marks_panel.open {
                self.marks_panel.open = false;
            } else if self.find.open {
                self.find.open = false;
            } else if self.reader.as_ref().is_some_and(|r| r.previews.open) {
                self.reader.as_mut().unwrap().previews.toggle();
            } else if self.contents {
                self.contents = false;
            } else {
                self.details = false;
            }
        }
        Shortcuts {
            busy,
            focus_toolbar,
            page_shortcut,
            open_shortcut,
            focus_find,
            step,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn reader_shortcuts_respect_modal_input_and_escape() {
        for modal in [false, true] {
            for (key, modifiers) in [
                (egui::Key::O, egui::Modifiers::COMMAND),
                (egui::Key::F3, egui::Modifiers::NONE),
                (egui::Key::F7, egui::Modifiers::NONE),
                (egui::Key::Escape, egui::Modifiers::NONE),
            ] {
                let mut app = App::default();
                app.reader = Some(
                    crate::Reader::open(std::path::Path::new("tests/fixtures/illustrated.epub"))
                        .unwrap(),
                );
                app.details = true;
                app.options_open = modal;
                let ctx = egui::Context::default();
                let input = egui::RawInput {
                    modifiers,
                    events: vec![egui::Event::Key {
                        key,
                        physical_key: None,
                        pressed: true,
                        repeat: false,
                        modifiers,
                    }],
                    ..Default::default()
                };
                let _ = ctx.run(input, |ctx| {
                    let shortcuts = app.reader_input(ctx);
                    match key {
                        egui::Key::O => assert_eq!(shortcuts.open_shortcut, !modal),
                        egui::Key::F3 => assert_eq!(shortcuts.step.is_some(), !modal),
                        egui::Key::F7 => assert_eq!(shortcuts.page_shortcut, !modal),
                        _ => assert_eq!(app.details, modal),
                    }
                });
            }
        }
    }
}
