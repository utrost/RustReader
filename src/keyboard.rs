use eframe::egui::{
    self, Color32, Event, Key, Modifiers, PointerButton, Pos2, RawInput, Stroke, Vec2,
};

pub const HELP: &str = "Tab / Shift+Tab move between controls. Enter or Space activates a control. In a focused scroll area, use arrows or Page Up / Down to scroll. F6 switches between the toolbar and reading. Left / Right or Page Up / Page Down turn pages. Space advances while reading. Scroll past the top or bottom of a page to turn it. F7 opens page text, links and illustrations. F9 hides or shows controls. In PDFs and comics, Ctrl/Cmd+G goes to a page, + / − zoom and Shift+arrows pan. Ctrl/Cmd+O opens a book in a tab. Ctrl+Tab and Ctrl+Shift+Tab switch books. Ctrl/Cmd+W closes the current tab. In a book, Ctrl/Cmd+F finds text, Ctrl/Cmd+Shift+C copies the current Find match, Ctrl/Cmd+Shift+E selects or exports a range, and Alt+Left returns to your previous place.";
pub const POINTER_HELP: &str = "F8 enables a keyboard pointer for any part of the window. Arrows move it, Shift moves precisely and Ctrl moves faster. Space clicks. Enter starts or ends a drag. Page Up / Down scroll the area under the pointer. Esc or F8 leaves pointer mode.";

/// A physical wheel reports discrete lines; trackpads can send a stream of pixel
/// deltas including momentum. Allow one page turn per continuous pixel gesture.
#[derive(Default)]
pub struct WheelPaging {
    last_pixel: Option<(f64, bool)>,
    pixel_distance: f32,
    turned: bool,
}

impl WheelPaging {
    pub fn turn(
        &mut self,
        input: &mut egui::InputState,
        offset: f32,
        extent: Option<f32>,
    ) -> Option<bool> {
        let mut turn = None;
        for event in &input.events {
            let Event::MouseWheel {
                unit,
                delta,
                modifiers,
            } = event
            else {
                continue;
            };
            if !modifiers.is_none() || delta.y.abs() <= delta.x.abs() {
                continue;
            }
            let forward = delta.y < 0.;
            let at_edge = extent.is_some_and(|max| {
                if forward {
                    offset >= max - 0.5
                } else {
                    offset <= 0.5
                }
            });
            if *unit == egui::MouseWheelUnit::Point {
                if self
                    .last_pixel
                    .is_none_or(|(time, dir)| input.time - time > 0.18 || dir != forward)
                {
                    self.turned = false;
                    self.pixel_distance = 0.;
                }
                self.last_pixel = Some((input.time, forward));
                self.pixel_distance += delta.y.abs();
                if self.turned || self.pixel_distance < 8. || !at_edge {
                    continue;
                }
            } else {
                self.last_pixel = None;
                self.turned = false;
            }
            if at_edge {
                self.turned = true;
                turn = Some(forward);
            }
        }
        // egui spreads a wheel notch across frames. Keep that remaining motion
        // from panning the page that the notch just opened.
        if self.turned {
            input.smooth_scroll_delta.y = 0.;
        }
        turn
    }
}

pub fn focus_ring(ctx: &egui::Context) {
    let Some(response) = ctx
        .memory(|m| m.focused())
        .and_then(|id| ctx.read_response(id))
    else {
        return;
    };
    let rect = response.interact_rect;
    if rect.is_positive() {
        let painter = ctx.debug_painter();
        painter.rect_stroke(
            rect,
            2.,
            Stroke::new(3_f32, Color32::WHITE),
            egui::StrokeKind::Inside,
        );
        painter.rect_stroke(
            rect,
            2.,
            Stroke::new(1.5_f32, Color32::from_rgb(39, 87, 164)),
            egui::StrokeKind::Inside,
        );
    }
}

/// Make the scroll viewport itself a tab stop. This also reaches rows a
/// virtualized list hasn't created yet and metadata with no interactive items.
pub fn scroll_region(ui: &egui::Ui, label: &str) {
    let rect = ui.clip_rect().intersect(ui.max_rect());
    if !rect.is_positive() {
        return;
    }
    let id = ui.id().with(label);
    let response = ui.interact(rect, id, egui::Sense::focusable_noninteractive());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Other, true, label));
    if !response.has_focus() {
        return;
    }
    ui.memory_mut(|m| {
        m.set_focus_lock_filter(
            id,
            egui::EventFilter {
                vertical_arrows: true,
                horizontal_arrows: true,
                ..Default::default()
            },
        )
    });
    ui.painter().rect_stroke(
        rect,
        2.,
        ui.visuals().selection.stroke,
        egui::StrokeKind::Inside,
    );
    let height = rect.height() * 0.85;
    for (key, delta) in [
        (Key::ArrowUp, Vec2::Y * 36.),
        (Key::ArrowDown, -Vec2::Y * 36.),
        (Key::PageUp, Vec2::Y * height),
        (Key::PageDown, -Vec2::Y * height),
        (Key::ArrowLeft, Vec2::X * 36.),
        (Key::ArrowRight, -Vec2::X * 36.),
    ] {
        if ui.input_mut(|i| i.consume_key(Modifiers::NONE, key)) {
            ui.scroll_with_delta(delta);
        }
    }
}

#[derive(Default)]
pub struct Pointer {
    position: Option<Pos2>,
    dragging: bool,
}

impl Pointer {
    // Translate before egui hit testing, so scroll areas, menus, sliders and selections
    // use exactly the same event path as a physical pointer.
    pub fn input(&mut self, ctx: &egui::Context, raw: &mut RawInput) {
        if self.position.is_none()
            && !raw.events.iter().any(|e| {
                matches!(
                    e,
                    Event::Key {
                        key: Key::F8,
                        pressed: true,
                        ..
                    }
                )
            })
        {
            return;
        }
        let bounds = raw.screen_rect.unwrap_or_else(|| ctx.screen_rect());
        let button = |pos, pressed| Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        };
        let events = std::mem::take(&mut raw.events);
        for event in events {
            if matches!(event, Event::WindowFocused(false))
                || matches!(event, Event::PointerButton { .. })
            {
                if let Some(pos) = self.position.take() {
                    if std::mem::take(&mut self.dragging) {
                        raw.events.push(button(pos, false));
                    }
                }
            }
            let Event::Key {
                key,
                pressed,
                repeat,
                modifiers,
                ..
            } = event
            else {
                if !(self.position.is_some() && matches!(&event,Event::Text(s) if s==" ")) {
                    raw.events.push(event);
                }
                continue;
            };
            if key == Key::F8 || (key == Key::Escape && self.position.is_some()) {
                if pressed && !repeat {
                    if let Some(pos) = self.position.take() {
                        if std::mem::take(&mut self.dragging) {
                            raw.events.push(button(pos, false));
                        }
                        raw.events.push(Event::PointerGone);
                    } else {
                        let pos = bounds.center();
                        self.position = Some(pos);
                        raw.events.push(Event::PointerMoved(pos));
                    }
                }
                continue;
            }
            let Some(pos) = self.position.as_mut() else {
                raw.events.push(event);
                continue;
            };
            let delta = match key {
                Key::ArrowUp => Vec2::UP,
                Key::ArrowDown => Vec2::DOWN,
                Key::ArrowLeft => Vec2::LEFT,
                Key::ArrowRight => Vec2::RIGHT,
                Key::PageUp | Key::PageDown => {
                    if pressed {
                        let dy = if key == Key::PageUp { 180. } else { -180. };
                        raw.events.push(Event::PointerMoved(*pos));
                        raw.events.push(Event::MouseWheel {
                            unit: egui::MouseWheelUnit::Point,
                            delta: egui::vec2(0., dy),
                            modifiers,
                        });
                    }
                    continue;
                }
                Key::Space | Key::Enter => {
                    if pressed && !repeat {
                        raw.events.push(Event::PointerMoved(*pos));
                        if key == Key::Enter {
                            self.dragging = !self.dragging;
                            raw.events.push(button(*pos, self.dragging));
                        } else if !self.dragging {
                            raw.events.push(button(*pos, true));
                            raw.events.push(button(*pos, false));
                        }
                    }
                    continue;
                }
                _ => {
                    raw.events.push(event);
                    continue;
                }
            };
            if pressed {
                let step = if modifiers.shift {
                    1.
                } else if modifiers.ctrl {
                    64.
                } else {
                    12.
                };
                *pos = bounds.clamp(*pos + delta * step);
                raw.events.push(Event::PointerMoved(*pos));
            }
        }
    }

    pub fn draw(&self, ctx: &egui::Context) {
        let Some(pos) = self.position else {
            return;
        };
        let paint = ctx.debug_painter();
        for (color, width) in [(Color32::BLACK, 4.), (Color32::WHITE, 1.5_f32)] {
            paint.circle_stroke(
                pos,
                if self.dragging { 8. } else { 5. },
                Stroke::new(width, color),
            );
            paint.line_segment(
                [pos - Vec2::X * 10., pos + Vec2::X * 10.],
                Stroke::new(width, color),
            );
            paint.line_segment(
                [pos - Vec2::Y * 10., pos + Vec2::Y * 10.],
                Stroke::new(width, color),
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn trackpad_turns_once_at_an_edge_and_ignores_momentum_on_the_new_page() {
        let mut wheel = WheelPaging::default();
        let mut input = egui::InputState::default();
        let mut scroll = |time, dy, offset| {
            input.time = time;
            input.events = vec![Event::MouseWheel {
                unit: egui::MouseWheelUnit::Point,
                delta: egui::vec2(0., dy),
                modifiers: Modifiers::NONE,
            }];
            input.smooth_scroll_delta.y = dy;
            let turn = wheel.turn(&mut input, offset, Some(40.));
            (turn, input.smooth_scroll_delta.y)
        };
        assert_eq!(scroll(0., -12., 20.), (None, -12.));
        assert_eq!(scroll(0.02, -12., 40.), (Some(true), 0.));
        assert_eq!(scroll(0.04, -9., 0.), (None, 0.));
        assert_eq!(scroll(0.30, -15., 0.), (None, -15.));
        assert_eq!(scroll(0.33, 12., 0.), (Some(false), 0.));
    }

    #[test]
    fn keyboard_drag_releases_on_focus_loss_and_returns_arrow_keys_to_the_reader() {
        let ctx = egui::Context::default();
        let mut pointer = Pointer::default();
        let key = |key| Event::Key {
            key,
            physical_key: Some(key),
            pressed: true,
            repeat: false,
            modifiers: Modifiers::NONE,
        };
        let mut raw = RawInput {
            screen_rect: Some(egui::Rect::from_min_size(Pos2::ZERO, Vec2::splat(100.))),
            events: vec![
                key(Key::F8),
                key(Key::Enter),
                key(Key::ArrowLeft),
                Event::WindowFocused(false),
                key(Key::ArrowRight),
            ],
            ..Default::default()
        };
        pointer.input(&ctx, &mut raw);
        assert!(matches!(raw.events.as_slice(),[
            Event::PointerMoved(_),Event::PointerMoved(_),Event::PointerButton{pressed:true,..},
            Event::PointerMoved(_), Event::PointerButton{pressed:false,pos,..},
            Event::WindowFocused(false),Event::Key{key:Key::ArrowRight,..}
        ] if *pos==egui::pos2(38.,50.)));
        assert!(pointer.position.is_none() && !pointer.dragging);
    }
}
