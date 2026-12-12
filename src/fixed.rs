//! Keep fixed-layout pages at a stable logical size while rendering enough pixels
//! for the current monitor, spread and zoom. All decoding runs off the UI thread.
use crate::{
    book::Pdf,
    bookmarks::{Bookmark, Bookmarks, Place},
    comic, Document, Position,
};
use eframe::egui::{self, ColorImage, Context, TextureHandle, Vec2};
use reader_core::Result;
use std::{collections::BTreeMap, ops::Range, path::Path, sync::mpsc};

const MAX_EDGE: usize = 4096;
const MAX_PAGE_PIXELS: f32 = 8_000_000.;
const CACHE_PIXELS: usize = 24_000_000;

#[derive(Clone, Copy)]
struct View {
    size: Vec2,
    density: f32,
    limit: usize,
    continuous: bool,
    fit: bool,
    fit_page: bool,
    zoom: f32,
}

impl View {
    fn scale(self, sizes: &[Vec2], pdf: bool) -> f32 {
        let total_width: f32 = sizes.iter().map(|size| size.x).sum();
        let height = sizes.iter().map(|size| size.y).fold(1., f32::max);
        if self.fit {
            let width_scale = self.size.x / total_width.max(1.);
            if self.fit_page {
                width_scale.min(self.size.y / height)
            } else {
                width_scale
            }
        } else if pdf {
            let longest = sizes.iter().map(|size| size.max_elem()).fold(1., f32::max);
            1300. * self.zoom / longest
        } else {
            0.65 * self.zoom
        }
    }

    fn raster_edge(self, size: Vec2, scale: f32) -> usize {
        let longest = size.max_elem();
        let desired = (longest * scale * self.density / 64.).ceil() * 64.;
        let limit = longest * (MAX_PAGE_PIXELS / (size.x * size.y)).sqrt();
        desired.min(limit).clamp(1., self.limit as f32) as usize
    }
}

struct Page {
    size: Vec2,
    edge: usize,
    texture: Result<TextureHandle>,
}

struct Raster {
    page: usize,
    size: Vec2,
    edge: usize,
    image: Result<ColorImage>,
}

impl Page {
    fn pixels(&self) -> usize {
        self.texture
            .as_ref()
            .map_or(0, |texture| texture.size().iter().product())
    }

    fn show(&self, ui: &mut egui::Ui, size: Vec2, number: usize, crop: [f32; 4]) -> egui::Rect {
        match &self.texture {
            Ok(texture) => {
                ui.add(
                    egui::Image::new(texture)
                        .uv(egui::Rect::from_min_max(
                            egui::pos2(crop[0], crop[1]),
                            egui::pos2(crop[2], crop[3]),
                        ))
                        .fit_to_exact_size(size),
                )
                .rect
            }
            Err(error) => {
                let (rect, response) = ui.allocate_exact_size(size, egui::Sense::hover());
                ui.painter().rect_filled(rect, 0., egui::Color32::WHITE);
                ui.painter().text(
                    rect.intersect(ui.clip_rect()).center(),
                    egui::Align2::CENTER_CENTER,
                    format!("Page {number} could not be read"),
                    egui::FontId::proportional(16.),
                    egui::Color32::DARK_GRAY,
                );
                response.on_hover_text(error);
                rect
            }
        }
    }
}

enum RenderUpdate {
    Page(Raster, [f32; 4]),
    Finished(Range<usize>, Result<()>),
}

fn native_image(raster: reader_pdf::Raster) -> ColorImage {
    ColorImage::from_rgba_unmultiplied([raster.width, raster.height], &raster.rgba)
}

struct Match {
    next: Vec<[f32; 4]>,
    page: usize,
    boxes: Vec<[f32; 4]>,
    reveal: bool,
}

type PagePoint = (usize, [f32; 2]);
type SelectionJob = mpsc::Receiver<Result<Option<Bookmark>>>;

#[derive(Default)]
struct DragPreview {
    endpoint: Option<PagePoint>,
    job: Option<SelectionJob>,
    mark: Option<Bookmark>,
}

impl DragPreview {
    fn poll(&mut self) {
        if let Some(result) = self.job.as_ref().and_then(|job| job.try_recv().ok()) {
            self.job = None;
            self.mark = result.ok().flatten();
        }
    }
}

#[derive(Default)]
pub struct FixedPages {
    pub navigation: crate::pdf_navigation::Navigation,
    cache: BTreeMap<usize, Page>,
    margins: BTreeMap<usize, (Vec2, [f32; 4])>,
    job: Option<mpsc::Receiver<RenderUpdate>>,
    failed: Option<Range<usize>>,
    found: Option<Match>,
    focus_page: Option<usize>,
    focus_point: Option<[f32; 2]>,
    finding: Option<mpsc::Receiver<Match>>,
    pub draw_region: bool,
    pub region: Option<(usize, [f32; 4])>,
    drag: Option<PagePoint>,
    preview: DragPreview,
    selecting: Option<SelectionJob>,
    pub selected: Option<Bookmark>,
    pub annotate_selection: Option<bool>,
    pub missed_selection: Option<usize>,
    pub fitted_zoom: Option<f32>,
    pub wheel_extent: Option<f32>,
    pub land_at_bottom: bool,
}

impl FixedPages {
    pub fn can_cancel_selection(&self) -> bool {
        self.draw_region
            || self.drag.is_some()
            || self.selecting.is_some()
            || self.selected.is_some()
    }

    pub fn cancel_selection(&mut self) {
        self.missed_selection = None;
        self.draw_region = false;
        self.region = None;
        self.drag = None;
        self.preview = DragPreview::default();
        self.selected = None;
        self.selecting = None;
        self.annotate_selection = None;
    }

    fn selection_job(
        engine: crate::book::Engine,
        from: PagePoint,
        to: PagePoint,
        ocr: crate::search::OcrPages,
        ctx: &Context,
    ) -> SelectionJob {
        crate::pdf_navigation::task(ctx, move || {
            engine
                .lock()
                .map_err(|e| e.to_string())
                .and_then(|doc| doc.select_spread(from, to, &ocr))
                .map(|selection| {
                    selection.map(|s| {
                        let mut quote = s.first.text;
                        let facing = s.second.map(|part| {
                            quote.push('\n');
                            quote.push_str(&part.text);
                            part.boxes
                        });
                        let mut mark = Bookmark::quotation(Place::Page(s.first_page), quote);
                        mark.boxes = s.first.boxes;
                        mark.facing_boxes = facing;
                        mark
                    })
                })
        })
    }

    fn update_text_drag(
        &mut self,
        from: PagePoint,
        to: PagePoint,
        released: bool,
        ctx: &Context,
        start_job: impl FnOnce() -> SelectionJob,
    ) {
        // Only one preview can run at a time. While it runs, pointer moves coalesce
        // into the latest endpoint. Mouse-up always resolves its own exact range.
        if released {
            let preview = std::mem::take(&mut self.preview);
            self.missed_selection = Some(from.0);
            if preview.endpoint == Some(to) {
                if let Some(job) = preview.job {
                    self.selecting = Some(job);
                    return;
                }
                if preview.mark.is_some() {
                    self.selected = preview.mark;
                    self.missed_selection = None;
                    ctx.request_repaint();
                    return;
                }
            }
            self.selecting = Some(start_job());
        } else if self.preview.job.is_none() && self.preview.endpoint != Some(to) {
            self.preview.endpoint = Some(to);
            self.preview.job = Some(start_job());
        }
    }

    pub fn select_range(
        &mut self,
        engine: crate::book::Engine,
        page: usize,
        units: Range<usize>,
        mut mark: Bookmark,
        note: bool,
        ctx: &Context,
    ) {
        self.annotate_selection = Some(note);
        self.selected = None;
        self.selecting = Some(crate::pdf_navigation::task(ctx, move || {
            engine
                .lock()
                .map_err(|e| e.to_string())
                .and_then(|doc| doc.text_range_bounds(page, units))
                .map(|boxes| {
                    mark.boxes = boxes;
                    Some(mark)
                })
        }));
    }

    pub fn retry(&mut self) {
        self.cancel_selection();
        self.fitted_zoom = None;
        self.land_at_bottom = false;
        self.wheel_extent = None;
        self.navigation.cancel();
        self.focus_page = None;
        self.focus_point = None;
        self.failed = None;
        self.cache.retain(|_, page| page.texture.is_ok());
    }

    pub fn reveal(&mut self, page: usize, boxes: Vec<[f32; 4]>) {
        if boxes.is_empty() {
            self.focus_page = Some(page);
        } else {
            self.found = Some(Match {
                next: Vec::new(),
                page,
                boxes,
                reveal: true,
            });
        }
    }

    pub fn destination_point(&mut self, page: usize, point: [f32; 2]) {
        self.focus_page = Some(page);
        self.focus_point = Some(point);
    }

    pub fn clear_match(&mut self) {
        self.focus_point = None;
        self.focus_page = None;
        self.found = None;
        self.finding = None;
    }

    pub fn find(
        &mut self,
        engine: crate::book::Engine,
        page: usize,
        query: reader_core::search::SearchQuery,
        first: Range<usize>,
        occurrence: usize,
        ctx: &Context,
    ) {
        self.clear_match();
        let (tx, rx) = mpsc::channel();
        self.finding = Some(rx);
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let boxes = engine
                .lock()
                .ok()
                .and_then(|doc| {
                    let text = doc.search_text(page).ok()?;
                    let range = query.occurrence(&text, first, occurrence)?;
                    let start = text[..range.start].encode_utf16().count();
                    let end = start + text[range].encode_utf16().count();
                    doc.text_range_bounds(page, start..end).ok()
                })
                .unwrap_or_default();
            let _ = tx.send(Match {
                next: Vec::new(),
                page,
                boxes,
                reveal: true,
            });
            ctx.request_repaint();
        });
    }

    pub fn find_span(
        &mut self,
        engine: crate::book::Engine,
        page: usize,
        left: Range<usize>,
        next_end: usize,
        ocr: crate::search::OcrPages,
        ctx: &Context,
    ) {
        self.clear_match();
        let (tx, rx) = mpsc::channel();
        self.finding = Some(rx);
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let bounds = |page, range: Range<usize>| -> Option<Vec<[f32; 4]>> {
                let doc = engine.lock().ok()?;
                if let Some(active) = doc.active_ocr(page, &ocr).ok()? {
                    return Some(active.bounds(range));
                }
                let text = doc.search_text(page).ok()?;
                let selected = text.get(range.clone())?;
                let start = range.start + selected.len() - selected.trim_start().len();
                let end = range.start + selected.trim_end().len();
                if start >= end {
                    return Some(vec![]);
                }
                let a = text[..start].encode_utf16().count();
                doc.text_range_bounds(page, a..a + text[start..end].encode_utf16().count())
                    .ok()
            };
            let _ = tx.send(Match {
                page,
                boxes: bounds(page, left).unwrap_or_default(),
                next: bounds(page + 1, 0..next_end).unwrap_or_default(),
                reveal: true,
            });
            ctx.request_repaint();
        });
    }

    fn trim(&mut self, visible: &Range<usize>) {
        let mut pixels: usize = self.cache.values().map(Page::pixels).sum();
        while self.cache.len() > 6 || pixels > CACHE_PIXELS {
            let victim = self
                .cache
                .keys()
                .copied()
                .filter(|n| !visible.contains(n))
                .max_by_key(|n| {
                    visible
                        .start
                        .saturating_sub(*n)
                        .max(n.saturating_sub(visible.end - 1))
                });
            let Some(victim) = victim else { break };
            if let Some(page) = self.cache.remove(&victim) {
                pixels -= page.pixels();
            }
        }
    }

    pub fn show(
        &mut self,
        ui: &mut egui::Ui,
        doc: &Document,
        path: &Path,
        pos: &mut Position,
        restore: &mut bool,
        marks: &Bookmarks,
        ocr: &crate::search::OcrPages,
        selection_bounds: &mut egui::Rect,
    ) -> Result<bool> {
        self.wheel_extent = None;
        let visible = if pos.continuous {
            pos.page.saturating_sub(1)..(pos.page.saturating_add(4)).min(doc.page_count())
        } else {
            crate::visible_pages(pos.page, doc.page_count(), pos.spread, pos.pair_cover)
        };
        let ctx = ui.ctx();
        self.preview.poll();
        if let Some(result) = self.selecting.as_ref().and_then(|job| job.try_recv().ok()) {
            self.selecting = None;
            self.selected = result?;
            if self.selected.is_none() {
                return Err("Start and end on a word. For scanned pages, use Recognize scanned pages first.".into());
            }
            self.missed_selection = None;
        }
        if let Some(found) = self.finding.as_ref().and_then(|job| job.try_recv().ok()) {
            self.finding = None;
            self.found = Some(found);
        }
        let view = View {
            size: ui.available_size().max(Vec2::splat(1.)),
            density: ctx.pixels_per_point(),
            limit: ctx.input(|i| i.max_texture_side).clamp(1, MAX_EDGE),
            continuous: pos.continuous,
            fit: pos.fit,
            fit_page: pos.fit_page,
            zoom: pos.zoom,
        };
        while let Some(job) = &self.job {
            match job.try_recv() {
                Ok(RenderUpdate::Page(raster, content)) => {
                    if raster.image.is_err()
                        && self
                            .cache
                            .get(&raster.page)
                            .is_some_and(|p| p.texture.is_ok())
                    {
                        // A readable lower-resolution raster survives a failed refinement.
                        self.cache.get_mut(&raster.page).unwrap().edge = usize::MAX;
                        continue;
                    }
                    if raster.image.is_ok() {
                        self.margins
                            .entry(raster.page)
                            .or_insert((raster.size, content));
                    }
                    self.cache.insert(
                        raster.page,
                        Page {
                            size: raster.size,
                            edge: raster.edge,
                            texture: raster.image.map(|image| {
                                ctx.load_texture("page", image, egui::TextureOptions::LINEAR)
                            }),
                        },
                    );
                    self.trim(&visible);
                }
                Ok(RenderUpdate::Finished(requested, result)) => {
                    self.job = None;
                    if requested == visible {
                        if let Err(message) = result {
                            self.failed = Some(requested);
                            return Err(message);
                        }
                    }
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.job = None;
                    self.failed = Some(visible.clone());
                    return Err("The page renderer stopped".into());
                }
                Err(mpsc::TryRecvError::Empty) => break,
            }
        }
        let ready = visible.clone().all(|i| self.cache.contains_key(&i));
        let placeholder = self
            .cache
            .get(&pos.page)
            .map_or(egui::vec2(612., 792.), |p| p.size);
        let originals: Vec<_> = visible
            .clone()
            .map(|i| self.cache.get(&i).map_or(placeholder, |p| p.size))
            .collect();
        let crops: Vec<_> = visible
            .clone()
            .map(|i| {
                let Some(&(size, bounds)) = self.margins.get(&i).filter(|_| pos.crop_margins)
                else {
                    return reader_core::extraction::margins::FULL;
                };
                let adjacent = [i.checked_sub(1), i.checked_add(1)].map(|index| {
                    index
                        .and_then(|n| self.margins.get(&n))
                        .filter(|(s, _)| matches!(doc, Document::Pdf(_)) && *s == size)
                        .map_or(0., |(_, b)| b[2] - b[0])
                });
                reader_core::extraction::margins::reading_bounds(bounds, adjacent, pos.crop_padding)
            })
            .collect();
        let sizes: Vec<_> = originals
            .iter()
            .zip(&crops)
            .map(|(s, [l, t, r, b])| *s * egui::vec2(r - l, b - t))
            .collect();
        let pdf = matches!(doc, Document::Pdf(_));
        let direct = matches!(doc, Document::Pdf(p) if p.engine.is_some());
        let target = pos.page - visible.start;
        let scale = if pos.continuous {
            view.scale(&sizes[target..=target], pdf)
        } else {
            view.scale(&sizes, pdf)
        };
        let scales: Vec<_> = sizes
            .iter()
            .map(|s| {
                if pos.continuous {
                    view.scale(std::slice::from_ref(s), pdf)
                } else {
                    scale
                }
            })
            .collect();
        let heights: Vec<_> = sizes
            .iter()
            .zip(&scales)
            .map(|(s, k)| s.y * k + 6.)
            .collect();
        if ready && pos.fit {
            self.fitted_zoom = Some(
                scale
                    / View {
                        fit: false,
                        zoom: 1.,
                        ..view
                    }
                    .scale(&sizes, pdf),
            );
        }
        let sharp = ready
            && visible.clone().all(|i| {
                let page = &self.cache[&i];
                page.edge >= view.raster_edge(page.size, scales[i - visible.start])
            });
        if !sharp && self.job.is_none() && self.failed.as_ref() != Some(&visible) {
            let boost = if view.fit {
                scales
                    .iter()
                    .enumerate()
                    .map(|(i, k)| {
                        k / if pos.continuous {
                            view.scale(&originals[i..=i], pdf)
                        } else {
                            view.scale(&originals, pdf)
                        }
                    })
                    .fold(1., f32::max)
            } else {
                1.
            };
            self.start(
                ctx,
                doc,
                path,
                visible.clone(),
                View {
                    size: view.size * boost,
                    ..view
                },
            );
        }
        if let Document::Pdf(pdf) = doc {
            if let Some(engine) = &pdf.engine {
                self.navigation.visible(ctx, engine, visible.clone());
            }
        }
        if !ready && !pos.continuous {
            if self.job.is_some() {
                ui.spinner();
            }
            return Ok(false);
        }
        let mut scroll = egui::ScrollArea::both()
            .auto_shrink([false, false])
            .drag_to_scroll(!direct && !self.draw_region);
        let ratio = if pos.page_height > 0. {
            heights[target] / pos.page_height
        } else {
            1.
        };
        if pos.continuous {
            let prefix: f32 = heights[..target].iter().sum();
            scroll =
                scroll.scroll_offset(egui::vec2(pos.scroll[0], prefix + pos.scroll[1] * ratio));
            *restore = false;
        } else if *restore {
            let y = if std::mem::take(&mut self.land_at_bottom) {
                sizes.iter().map(|s| s.y * scale).fold(0., f32::max) - view.size.y
            } else {
                pos.scroll[1] * ratio
            };
            scroll = scroll.scroll_offset(egui::vec2(pos.scroll[0], y.max(0.)));
            *restore = false;
        }
        let mut selection = None;
        let mut page_rects = Vec::with_capacity(2);
        let area = scroll.show(ui, |ui| {
            let layout = if pos.continuous {
                egui::Layout::top_down(egui::Align::Center)
            } else {
                egui::Layout::left_to_right(egui::Align::Min)
            };
            ui.with_layout(layout, |ui| {
                ui.spacing_mut().item_spacing.y = 6.;
                ui.spacing_mut().item_spacing.x = 0.;
                let used: f32 = sizes.iter().map(|s| s.x * scale).sum();
                if !pos.continuous {
                    ui.add_space(((view.size.x - used) / 2.).max(0.));
                }
                for slot in 0..visible.len() {
                    let logical = if pos.rtl && !pos.continuous {
                        visible.len() - slot - 1
                    } else {
                        slot
                    };
                    let i = visible.start + logical;
                    let size = sizes[logical];
                    let extent = size * scales[logical];
                    let Some(cached) = self.cache.get(&i) else {
                        let (rect, _) = ui.allocate_exact_size(extent, egui::Sense::hover());
                        ui.painter().text(
                            rect.center(),
                            egui::Align2::CENTER_CENTER,
                            format!("Page {}", i + 1),
                            egui::FontId::default(),
                            ui.visuals().text_color(),
                        );
                        continue;
                    };
                    let crop = crops[logical];
                    let sheet = cached.show(ui, extent, i + 1, crop);
                    let full = originals[logical] * scales[logical];
                    let page = egui::Rect::from_min_size(
                        sheet.min - full * egui::vec2(crop[0], crop[1]),
                        full,
                    );
                    page_rects.push((i, sheet, page));
                    let paint = ui.painter().with_clip_rect(sheet.intersect(ui.clip_rect()));
                    if self.focus_page == Some(i) {
                        ui.scroll_to_rect(
                            egui::Rect::from_min_size(
                                page.min
                                    + page.size()
                                        * Vec2::from(self.focus_point.take().unwrap_or([0.; 2])),
                                Vec2::splat(1.),
                            ),
                            Some(egui::Align::Min),
                        );
                        self.focus_page = None;
                    }
                    let screen_rect = |[left, top, right, bottom]: [f32; 4]| {
                        egui::Rect::from_min_max(
                            page.min + page.size() * egui::vec2(left, top),
                            page.min + page.size() * egui::vec2(right, bottom),
                        )
                    };
                    for entry in &marks.entries {
                        for &bounds in entry.bookmark.page_boxes(i) {
                            paint.rect_filled(
                                screen_rect(bounds),
                                1.,
                                egui::Color32::from_rgba_unmultiplied(174, 209, 59, 80),
                            );
                        }
                    }
                    if let Some(mark) = self.preview.mark.as_ref().or(self.selected.as_ref()) {
                        for &bounds in mark.page_boxes(i) {
                            let visible = screen_rect(bounds).intersect(paint.clip_rect());
                            if visible.is_positive() {
                                *selection_bounds = selection_bounds.union(visible);
                            }
                            paint.rect_filled(
                                screen_rect(bounds),
                                1.,
                                egui::Color32::from_rgba_unmultiplied(73, 134, 220, 90),
                            );
                        }
                    }
                    if direct || self.draw_region {
                        let input = ui
                            .interact(
                                sheet,
                                ui.id().with(("select pdf text", i)),
                                egui::Sense::click_and_drag(),
                            )
                            .on_hover_cursor(if self.draw_region {
                                egui::CursorIcon::Crosshair
                            } else {
                                egui::CursorIcon::Text
                            });
                        if !self.draw_region {
                            if let Document::Pdf(pdf) = doc {
                                if let Some(engine) = &pdf.engine {
                                    self.navigation.link_area(ui, engine, i, page, &input);
                                }
                            }
                        }
                        let normalized = |p: egui::Pos2| {
                            let n = (p - page.min) / page.size();
                            [n.x, n.y]
                        };
                        if !self.draw_region && input.clicked_by(egui::PointerButton::Primary) {
                            self.cancel_selection();
                        }
                        if input.drag_started_by(egui::PointerButton::Primary) {
                            if let Some(start) = ui.input(|k| k.pointer.press_origin()) {
                                if !self.draw_region {
                                    self.cancel_selection();
                                }
                                self.drag = Some((i, normalized(sheet.clamp(start))));
                            }
                        }
                        if let (Some((index, start)), Some(to)) =
                            (self.drag, input.interact_pointer_pos())
                        {
                            if index == i {
                                let released = input.drag_stopped_by(egui::PointerButton::Primary);
                                if self.draw_region {
                                    let from = page.min + page.size() * Vec2::from(start);
                                    let rect = egui::Rect::from_two_pos(
                                        sheet.clamp(from),
                                        sheet.clamp(to),
                                    );
                                    paint.rect_filled(
                                        rect,
                                        0.,
                                        ui.visuals().selection.bg_fill.linear_multiply(0.25),
                                    );
                                    paint.rect_stroke(
                                        rect,
                                        0.,
                                        ui.visuals().selection.stroke,
                                        egui::StrokeKind::Inside,
                                    );
                                    if released && rect.is_positive() {
                                        let [left, top] = normalized(rect.min);
                                        let [right, bottom] = normalized(rect.max);
                                        self.region = Some((i, [left, top, right, bottom]));
                                        self.draw_region = false;
                                    }
                                } else {
                                    selection = Some(((i, start), to, released));
                                }
                                if released {
                                    self.drag = None;
                                }
                            }
                        }
                    }
                    if let Some(hit) = self
                        .found
                        .as_mut()
                        .filter(|hit| hit.page == i || (hit.page + 1 == i && !hit.next.is_empty()))
                    {
                        for &[left, top, right, bottom] in
                            if i == hit.page { &hit.boxes } else { &hit.next }
                        {
                            let rect = egui::Rect::from_min_max(
                                page.min + page.size() * egui::vec2(left, top),
                                page.min + page.size() * egui::vec2(right, bottom),
                            );
                            paint.rect_filled(
                                rect.expand(1.),
                                1.,
                                egui::Color32::from_rgba_unmultiplied(255, 193, 31, 100),
                            );
                            if hit.reveal && hit.page == i {
                                ui.scroll_to_rect(rect.expand(16.), None);
                                hit.reveal = false;
                            }
                        }
                    }
                }
                if pos.continuous {
                    // A jump can align the last page at the top even when it is shorter than the viewport.
                    ui.add_space((view.size.y - heights.last().copied().unwrap_or(0.)).max(0.));
                }
            });
        });
        if let (Some((from, end, released)), Document::Pdf(pdf)) = (selection, doc) {
            if let Some((page, _, rect)) = page_rects
                .into_iter()
                .find(|(_, sheet, _)| sheet.contains(end))
            {
                if let Some(engine) = &pdf.engine {
                    let relative = (end - rect.min) / rect.size();
                    let to = (page, [relative.x, relative.y]);
                    self.update_text_drag(from, to, released, ui.ctx(), || {
                        Self::selection_job(engine.clone(), from, to, ocr.clone(), ui.ctx())
                    });
                }
            }
        }
        // A release outside a rendered sheet (or after the page scrolled away)
        // must never leave a preview or a drag alive.
        if !ui.input(|input| input.pointer.primary_down()) {
            self.drag = None;
            self.preview = DragPreview::default();
        }
        let mut offset = [area.state.offset.x, area.state.offset.y];
        let old_page = pos.page;
        if pos.continuous {
            let mut slot = 0;
            while slot + 1 < heights.len() && offset[1] >= heights[slot] {
                offset[1] -= heights[slot];
                slot += 1;
            }
            pos.page = visible.start + slot;
            pos.page_height = heights[slot];
            if pos.page != old_page {
                ui.ctx().request_repaint();
            }
        } else {
            pos.page_height = heights[target];
            self.wheel_extent = Some((area.content_size.y - area.inner_rect.height()).max(0.));
        }
        let changed = pos.scroll != offset || pos.page != old_page;
        pos.scroll = offset;
        Ok(changed)
    }

    fn start(
        &mut self,
        ctx: &Context,
        doc: &Document,
        path: &Path,
        visible: Range<usize>,
        view: View,
    ) {
        let cache: BTreeMap<_, _> = visible
            .clone()
            .filter_map(|i| self.cache.get(&i).map(|p| (i, (p.size, p.edge))))
            .collect();
        let known_bounds: BTreeMap<_, _> = self
            .margins
            .range(visible.clone())
            .map(|(&page, &(_, bounds))| (page, bounds))
            .collect();
        let disk = match doc {
            Document::Pdf(p) => p.rasters.clone(),
            _ => None,
        };
        let engine = match doc {
            Document::Pdf(p) => p.engine.clone(),
            _ => None,
        };
        let comic = match doc {
            Document::Comic(c) => Some(c.clone()),
            _ => None,
        };
        let (tx, rx) = mpsc::channel();
        self.job = Some(rx);
        let ctx = ctx.clone();
        let path = path.to_owned();
        std::thread::spawn(move || {
            let emit = |raster: Raster| {
                let content = known_bounds.get(&raster.page).copied().unwrap_or_else(|| {
                    raster
                        .image
                        .as_ref()
                        .map(|img| {
                            let [w, h] = img.size;
                            let nx = w.min(384);
                            let ny = h.min(384);
                            reader_core::extraction::margins::detect(nx, ny, |x, y| {
                                let color = img.pixels[(y * h / ny) * w + (x * w / nx)];
                                [color.r(), color.g(), color.b()]
                            })
                        })
                        .unwrap_or(reader_core::extraction::margins::FULL)
                });
                let _ = tx.send(RenderUpdate::Page(raster, content));
                ctx.request_repaint();
            };
            let result = (|| {
                if let Some(engine) = engine {
                    let doc = engine.lock().map_err(|e| e.to_string())?;
                    let sizes = visible
                        .clone()
                        .map(|i| {
                            cache.get(&i).map_or_else(
                                || doc.page_size(i).map(Vec2::from),
                                |(size, _)| Ok(*size),
                            )
                        })
                        .collect();
                    rasterize(
                        visible.clone(),
                        sizes,
                        &cache,
                        view,
                        true,
                        |page, edge, size| {
                            if let Some(image) = disk.as_ref().and_then(|d| d.load(page, edge)) {
                                return Ok(native_image(image));
                            }
                            let started = std::time::Instant::now();
                            let image = if cache.contains_key(&page) {
                                doc.render(page, edge as u16)
                            } else {
                                doc.render_with_preview(page, edge as u16, |image| {
                                    emit(Raster {
                                        page,
                                        size,
                                        edge: image.width.max(image.height),
                                        image: Ok(native_image(image)),
                                    });
                                })
                            };
                            if started.elapsed() >= std::time::Duration::from_millis(300) {
                                if let (Ok(raster), Some(disk)) = (&image, &disk) {
                                    let _ = disk.store(page, edge, raster);
                                }
                            }
                            image.map(native_image)
                        },
                        emit,
                    );
                    return Ok(());
                }
                if let Some(comic) = comic {
                    let mut sources = BTreeMap::new();
                    let sizes = visible
                        .clone()
                        .map(|page| {
                            if let Some((size, _)) = cache.get(&page) {
                                return Ok(*size);
                            }
                            let bytes = comic.page_bytes(page)?;
                            let [w, h] = comic::dimensions(&bytes)?;
                            if visible.len() == 1 || bytes.len() <= 4 * 1024 * 1024 {
                                sources.insert(page, bytes);
                            }
                            // Preserve the manual zoom coordinates from 0.1.x.
                            let size = egui::vec2(w as f32, h as f32);
                            Ok(size * (2048. / size.max_elem()).min(1.))
                        })
                        .collect();
                    rasterize(
                        visible.clone(),
                        sizes,
                        &cache,
                        view,
                        false,
                        |page, edge, _| {
                            let bytes = match sources.remove(&page) {
                                Some(bytes) => bytes,
                                None => comic.page_bytes(page)?,
                            };
                            comic::decode(&bytes, edge)
                        },
                        emit,
                    );
                    return Ok(());
                }
                for page in visible.clone().filter(|i| !cache.contains_key(i)) {
                    let image = Pdf::render(&path, page);
                    let size = image.as_ref().map_or(egui::vec2(612., 792.), |image| {
                        egui::vec2(image.size[0] as f32, image.size[1] as f32)
                    });
                    emit(Raster {
                        page,
                        size,
                        edge: usize::MAX,
                        image,
                    });
                }
                Ok(())
            })();
            let _ = tx.send(RenderUpdate::Finished(visible, result));
            ctx.request_repaint();
        });
    }
}

// A broken member still occupies its printed page number in a spread.
fn rasterize(
    visible: Range<usize>,
    measurements: Vec<Result<Vec2>>,
    cache: &BTreeMap<usize, (Vec2, usize)>,
    view: View,
    pdf: bool,
    mut render: impl FnMut(usize, usize, Vec2) -> Result<ColorImage>,
    emit: impl Fn(Raster),
) {
    let fallback = measurements
        .iter()
        .find_map(|value| value.as_ref().ok().copied())
        .unwrap_or(egui::vec2(612., 792.));
    let sizes: Vec<_> = measurements
        .iter()
        .map(|value| value.as_ref().copied().unwrap_or(fallback))
        .collect();
    let scale = view.scale(&sizes, pdf);
    for ((page, measurement), size) in visible.zip(measurements).zip(sizes) {
        let scale = if view.continuous {
            view.scale(std::slice::from_ref(&size), pdf)
        } else {
            scale
        };
        let edge = view.raster_edge(size, scale);
        if cache.get(&page).is_some_and(|(_, prev)| *prev >= edge) {
            continue;
        }
        let image = measurement.and_then(|_| render(page, edge, size));
        let complete = match &image {
            Err(_) => true,
            Ok(image) => !pdf && image.size[0].max(image.size[1]) < edge,
        };
        emit(Raster {
            page,
            size,
            edge: if complete { usize::MAX } else { edge },
            image,
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn drag_preview_coalesces_motion_and_commits_the_release_range() {
        let ctx = Context::default();
        let mut pages = FixedPages::default();
        let start = (0, [0.2, 0.3]);
        let middle = (0, [0.4, 0.3]);
        let end = (0, [0.6, 0.5]);
        let (old_tx, old_rx) = mpsc::channel();
        pages.update_text_drag(start, middle, false, &ctx, || old_rx);
        pages.update_text_drag(start, end, false, &ctx, || panic!("duplicate worker"));
        assert!(pages.selected.is_none());

        // Release before the first preview returns. Its late reply cannot replace the final quote.
        let (_final_tx, final_rx) = mpsc::channel();
        pages.update_text_drag(start, end, true, &ctx, || final_rx);
        assert!(old_tx.send(Ok(None)).is_err());

        pages.cancel_selection();
        let (tx, rx) = mpsc::channel();
        pages.update_text_drag(start, end, false, &ctx, || rx);
        tx.send(Ok(Some(Bookmark::quotation(
            Place::Page(0),
            "partial text".into(),
        ))))
        .unwrap();
        pages.preview.poll();
        assert_eq!(pages.preview.mark.as_ref().unwrap().quote, "partial text");
        assert!(pages.selected.is_none());
        pages.update_text_drag(start, end, true, &ctx, || panic!("recalculated preview"));
        assert_eq!(pages.selected.unwrap().quote, "partial text");
    }

    #[test]
    fn fit_uses_page_points_and_limits_pixels_after_zoom() {
        let pages = [egui::vec2(600., 800.), egui::vec2(300., 200.)];
        let mut view = View {
            size: egui::vec2(900., 400.),
            density: 1.,
            limit: 4096,
            continuous: false,
            fit: true,
            fit_page: false,
            zoom: 1.,
        };
        let scale = view.scale(&pages, true);
        assert_eq!(scale, 1.);
        assert_eq!(view.raster_edge(pages[0], scale), 832);
        assert_eq!(view.raster_edge(pages[1], scale), 320);
        view.fit_page = true;
        assert_eq!(view.scale(&pages, true), 0.5);
        view.fit = false;
        view.zoom = 4.;
        view.density = 2.;
        let edge = view.raster_edge(pages[0], view.scale(&pages, true));
        assert!(edge < 4096 && (edge * edge) as f32 * 0.75 <= MAX_PAGE_PIXELS);
        view.limit = 2048;
        assert_eq!(view.raster_edge(pages[0], 10.), 2048);
    }
}
