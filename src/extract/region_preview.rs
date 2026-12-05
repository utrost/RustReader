use eframe::egui;
use reader_core::extraction::crop::{self, Bounds, Point};

pub(super) struct Drag {
    from: Point,
    bounds: Bounds,
    grip: Option<[i8; 2]>,
}

pub(super) fn show(
    ui: &mut egui::Ui,
    texture: &egui::TextureHandle,
    percentages: &mut Bounds,
    drag: &mut Option<Drag>,
) {
    let size = texture.size_vec2();
    let screen = ui.ctx().screen_rect().size();
    let scale = (ui.available_width() / size.x)
        .min(screen.y * 0.46 / size.y)
        .min(1.0);
    let response = ui.add(
        egui::Image::new(texture)
            .fit_to_exact_size(size * scale)
            .sense(egui::Sense::click_and_drag()),
    );
    let sheet = response.rect;
    let unit = |p: egui::Pos2| {
        let v = (p - sheet.min) / sheet.size();
        [v.x.clamp(0., 1.), v.y.clamp(0., 1.)]
    };
    let point = |p: Point| sheet.min + sheet.size() * egui::vec2(p[0], p[1]);
    let mut bounds = percentages.map(|v| v / 100.);
    let radius = [9. / sheet.width(), 9. / sheet.height()];
    response.widget_info(|| {
        egui::WidgetInfo::labeled(
            egui::WidgetType::Image,
            true,
            "Crop preview. Arrow keys move the crop. Shift and arrows resize it.",
        )
    });
    if response.drag_started() {
        response.request_focus();
        if let Some(from) = ui.input(|i| i.pointer.press_origin()).map(unit) {
            *drag = Some(Drag {
                from,
                bounds,
                grip: crop::hit(bounds, from, radius),
            });
        }
    }
    if let Some(d) = drag {
        if let Some(to) = response.interact_pointer_pos().map(unit) {
            bounds = crop::adjust(d.bounds, d.from, to, d.grip);
            *percentages = bounds.map(|v| v * 100.);
        }
    }
    if response.drag_stopped() {
        *drag = None;
    }
    if response.has_focus() {
        ui.memory_mut(|m| {
            m.set_focus_lock_filter(
                response.id,
                egui::EventFilter {
                    vertical_arrows: true,
                    horizontal_arrows: true,
                    ..Default::default()
                },
            )
        });
        if crop::valid(bounds) {
            for (key, delta) in [
                (egui::Key::ArrowLeft, [-0.01, 0.]),
                (egui::Key::ArrowRight, [0.01, 0.]),
                (egui::Key::ArrowUp, [0., -0.01]),
                (egui::Key::ArrowDown, [0., 0.01]),
            ] {
                for (modifiers, grip) in [
                    (egui::Modifiers::SHIFT, [1, 1]),
                    (egui::Modifiers::NONE, [0, 0]),
                ] {
                    if ui.input_mut(|i| i.consume_key(modifiers, key)) {
                        bounds = crop::adjust(bounds, [0., 0.], delta, Some(grip));
                        *percentages = bounds.map(|v| v * 100.);
                    }
                }
            }
        }
        ui.painter().rect_stroke(
            sheet,
            0.,
            ui.visuals().selection.stroke,
            egui::StrokeKind::Inside,
        );
    }
    if crop::valid(bounds) {
        let rect =
            egui::Rect::from_two_pos(point([bounds[0], bounds[1]]), point([bounds[2], bounds[3]]));
        let paint = ui.painter().with_clip_rect(sheet);
        for r in [
            egui::Rect::from_min_max(sheet.min, egui::pos2(sheet.right(), rect.top())),
            egui::Rect::from_min_max(egui::pos2(sheet.left(), rect.bottom()), sheet.max),
            egui::Rect::from_min_max(egui::pos2(sheet.left(), rect.top()), rect.left_bottom()),
            egui::Rect::from_min_max(rect.right_top(), egui::pos2(sheet.right(), rect.bottom())),
        ] {
            paint.rect_filled(r, 0., egui::Color32::from_black_alpha(95));
        }
        paint.rect_stroke(
            rect,
            0.,
            (3., egui::Color32::BLACK),
            egui::StrokeKind::Inside,
        );
        paint.rect_stroke(
            rect,
            0.,
            (1., egui::Color32::WHITE),
            egui::StrokeKind::Inside,
        );
        for grip in crop::GRIPS {
            let at = point(crop::position(bounds, grip));
            if grip == [0, 0] {
                paint.circle(at, 6., egui::Color32::WHITE, (1., egui::Color32::BLACK));
                for delta in [egui::vec2(4., 0.), egui::vec2(0., 4.)] {
                    paint.line_segment([at - delta, at + delta], (1., egui::Color32::BLACK));
                }
            } else {
                paint.rect(
                    egui::Rect::from_center_size(at, egui::vec2(7., 7.)),
                    1.,
                    egui::Color32::WHITE,
                    (1., egui::Color32::BLACK),
                    egui::StrokeKind::Inside,
                );
            }
        }
        if let Some(p) = response.hover_pos() {
            let grip = drag
                .as_ref()
                .and_then(|d| d.grip)
                .or_else(|| crop::hit(bounds, unit(p), radius));
            let cursor = match grip {
                Some([0, 0]) => egui::CursorIcon::Move,
                Some([0, _]) => egui::CursorIcon::ResizeVertical,
                Some([_, 0]) => egui::CursorIcon::ResizeHorizontal,
                Some([a, b]) if a == b => egui::CursorIcon::ResizeNwSe,
                Some(_) => egui::CursorIcon::ResizeNeSw,
                None => egui::CursorIcon::Crosshair,
            };
            ui.ctx().set_cursor_icon(cursor);
        }
    }
    ui.small(if ui.memory(|m| m.has_focus(response.id)) {
        "Arrow keys move the crop. Shift+arrows resize it."
    } else {
        "Drag to select. Move the center handle or resize from an edge."
    });
}
