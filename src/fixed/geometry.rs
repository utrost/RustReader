use eframe::egui::{self, Pos2, Rect, Vec2};

pub(super) fn full_page(sheet: Rect, size: Vec2, crop: [f32; 4]) -> Rect {
    Rect::from_min_size(sheet.min - size * egui::vec2(crop[0], crop[1]), size)
}
pub(super) fn normalized(page: Rect, p: Pos2) -> [f32; 2] {
    ((p - page.min) / page.size()).into()
}
pub(super) fn screen_rect(page: Rect, bounds: [f32; 4]) -> Rect {
    let point = |x, y| page.min + page.size() * egui::vec2(x, y);
    Rect::from_min_max(point(bounds[0], bounds[1]), point(bounds[2], bounds[3]))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn cropped_facing_pages_round_trip_at_each_zoom_and_slot() {
        for left in [-320., 12., 800.] {
            for zoom in [0.5, 1., 2.] {
                let size = egui::vec2(400., 800.) * zoom;
                let crop = [0.25, 0.125, 0.75, 0.875];
                let sheet =
                    Rect::from_min_size(egui::pos2(left, 32.), size * egui::vec2(0.5, 0.75));
                let page = full_page(sheet, size, crop);
                assert_eq!(screen_rect(page, crop), sheet);
                assert_eq!(normalized(page, sheet.min), [crop[0], crop[1]]);
                assert_eq!(normalized(page, sheet.max), [crop[2], crop[3]]);
            }
        }
    }
}
