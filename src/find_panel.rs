use crate::{
    keyboard,
    search::{self, Search},
    Document, Reader,
};
use eframe::egui;
use std::{ops::Range, sync::mpsc};

type Excerpt = (String, Range<usize>);

#[derive(Default)]
pub struct Panel {
    pub open: bool,
    pub copy: crate::find_copy::Copy,
    saved: Option<crate::find_saved::Saved>,
    query: String,
    scope: Option<std::ops::Range<usize>>,
    range_picker: Option<crate::section_range::SectionRange>,
    options: reader_core::search::Options,
    filters_open: bool,
    search_error: String,
    search_due: Option<std::time::Instant>,
    pub pattern: Option<reader_core::search::SearchQuery>,
    pub selected_match: Option<(usize, usize)>,
    excerpt: Option<Excerpt>,
    loading_excerpt: Option<mpsc::Receiver<reader_core::Result<Excerpt>>>,
    search: Option<Search>,
    pub hits: search::Hits,
    match_count: usize,
    missing: search::MissingText,
    ocr_revision: u64,
    compiling: Option<mpsc::Receiver<reader_core::Result<reader_core::search::SearchQuery>>>,
}

impl Panel {
    pub fn dialog(&self) -> bool {
        self.saved.is_some() || self.range_picker.is_some()
    }
    pub fn reset(&mut self) {
        *self = Self {
            options: self.options,
            ..Default::default()
        };
    }
    pub fn find_phrase(&mut self, phrase: String) {
        *self = Self {
            open: true,
            query: phrase,
            search_due: Some(std::time::Instant::now()),
            ..Default::default()
        };
    }
    pub fn pause(&self, hidden: bool) {
        if let Some(search) = &self.search {
            search.pause(!self.open || hidden);
        }
    }

    fn scope_picker(&mut self, ui: &mut egui::Ui, current: usize, count: usize, pdf: bool) -> bool {
        let (unit, units) = if pdf {
            ("Page", "pages")
        } else {
            ("Chapter", "chapters")
        };
        let label = match &self.scope {
            None => "Entire book".into(),
            Some(r) if r.len() == 1 => format!("{unit} {}", r.start + 1),
            Some(r) => format!("{unit}s {}–{}", r.start + 1, r.end),
        };
        let before = self.scope.clone();
        let response = egui::ComboBox::from_id_salt("search scope")
            .selected_text(label)
            .show_ui(ui, |ui| {
                ui.selectable_value(&mut self.scope, None, "Entire book");
                ui.selectable_value(
                    &mut self.scope,
                    Some(current..current + 1),
                    format!("This {} ({})", unit.to_lowercase(), current + 1),
                );
                if ui.button(format!("Choose {units}…")).clicked() {
                    let range = self
                        .scope
                        .clone()
                        .unwrap_or(current..(current + 2).min(count));
                    self.range_picker = Some(crate::section_range::SectionRange::new(
                        range.start + 1,
                        range.end,
                    ));
                    ui.close_menu();
                }
            })
            .response;
        response.on_hover_text("Limit this search to part of the book");
        if let Some(picker) = &mut self.range_picker {
            let mut close = false;
            let modal = egui::Modal::new("search range".into()).show(ui.ctx(), |ui| {
                ui.heading(format!("Search {units}"));
                let bounds = picker.show(ui, count);
                ui.horizontal(|ui| {
                    if ui
                        .add_enabled(bounds.is_ok(), egui::Button::new("Apply range"))
                        .clicked()
                    {
                        if let Ok((from, through)) = bounds {
                            self.scope = Some(from - 1..through);
                            close = true;
                        }
                    }
                    close |= ui.button("Cancel").clicked();
                });
            });
            if close || modal.should_close() {
                self.range_picker = None;
            }
        }
        before != self.scope
    }

    pub fn show(
        &mut self,
        ui: &mut egui::Ui,
        r: &mut Reader,
        with_source: bool,
        focus_find: bool,
        mut step: Option<bool>,
    ) -> Option<(usize, usize)> {
        let ctx = &ui.ctx().clone();
        let shortcut = !self.dialog()
            && !self.hits.is_empty()
            && ctx.input_mut(|input| {
                // egui-winit delivers Command/Ctrl+C, including its Shift variant, as a clipboard event.
                if input.modifiers.shift {
                    if let Some(i) = input
                        .events
                        .iter()
                        .position(|event| matches!(event, egui::Event::Copy))
                    {
                        input.events.remove(i);
                        return true;
                    }
                }
                input.consume_key(
                    egui::Modifiers::COMMAND | egui::Modifiers::SHIFT,
                    egui::Key::C,
                )
            });
        let mut select = None;
        ui.spacing_mut().item_spacing.y = 5.;
        ui.horizontal(|ui| {
            ui.heading(if ui.available_width() < 200. {
                "Find"
            } else {
                "Find in book"
            });
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.small_button("Close").clicked() {
                    self.open = false;
                }
                if ui
                    .small_button("Saved")
                    .on_hover_text("Saved searches for this book")
                    .clicked()
                {
                    self.saved = Some(crate::find_saved::Saved::open(
                        r.statefile.with_extension("searches.json"),
                        ctx,
                    ));
                }
            });
        });
        ui.add_space(3.);
        let revision = r.extract.ocr_pages.revision();
        if revision != self.ocr_revision && !r.extract.recognizing() {
            self.ocr_revision = revision;
            if self.pattern.is_some() {
                self.search_due = Some(std::time::Instant::now());
            }
        }
        let mut input = ui.add(
            egui::TextEdit::singleline(&mut self.query)
                .margin(egui::Margin::symmetric(8, 6))
                .desired_width(f32::INFINITY)
                .hint_text("Word or phrase"),
        );
        if focus_find {
            input.request_focus();
        }
        let pdf = matches!(r.doc, Document::Pdf(_));
        let current = if pdf { r.pos.page } else { r.pos.chapter };
        let count = r.doc.page_count();
        let submit = ui
            .horizontal_wrapped(|ui| {
                let submit = ui
                    .add_enabled(!self.query.trim().is_empty(), egui::Button::new("Search"))
                    .clicked();
                if ui
                    .add_enabled(!self.query.is_empty(), egui::Button::new("Clear"))
                    .on_hover_text("Clear the query and keep the search options")
                    .clicked()
                {
                    self.query.clear();
                    input.mark_changed();
                    input.request_focus();
                }
                ui.toggle_value(&mut self.filters_open, "Filters");
                submit
            })
            .inner;
        let mut recalled = false;
        if let Some(saved) = &mut self.saved {
            let current = reader_core::saved_searches::SavedSearch {
                query: if self.options.regex {
                    self.query.clone()
                } else {
                    self.query.trim().to_owned()
                },
                options: self.options,
                scope: self.scope.clone(),
            };
            let (close, chosen) = saved.show(ctx, &current, count, pdf);
            if close {
                self.saved = None;
            }
            if let Some(s) = chosen {
                self.query = s.query;
                self.options = s.options;
                self.scope = s.scope;
                recalled = true;
            }
        }
        let mut scope_changed = false;
        let mut regex_changed = false;
        let mut filter_changed = false;
        if self.filters_open {
            scope_changed = self.scope_picker(ui, current, count, pdf);
            ui.horizontal_wrapped(|ui| {
                regex_changed = ui
                    .checkbox(&mut self.options.regex, "Regular expression")
                    .changed();
                filter_changed |= ui
                    .checkbox(&mut self.options.match_case, "Match case")
                    .changed();
                filter_changed |= ui
                    .checkbox(&mut self.options.whole_words, "Whole words")
                    .changed();
            });
        } else {
            let mut active = Vec::new();
            if let Some(range) = &self.scope {
                let unit = if pdf { "Pages" } else { "Chapters" };
                active.push(format!("{unit} {}–{}", range.start + 1, range.end));
            }
            for (enabled, label) in [
                (self.options.regex, "Regex"),
                (self.options.match_case, "Match case"),
                (self.options.whole_words, "Whole words"),
            ] {
                if enabled {
                    active.push(label.to_owned());
                }
            }
            if !active.is_empty() {
                ui.small(active.join(" · "));
            }
        }
        if input.changed() || regex_changed || filter_changed || scope_changed {
            let repeat_search = (filter_changed || scope_changed) && self.pattern.is_some();
            self.search = None;
            self.compiling = None;
            self.missing = Default::default();
            self.pattern = None;
            self.search_error.clear();
            self.hits.clear();
            self.selected_match = None;
            self.excerpt = None;
            self.loading_excerpt = None;
            self.match_count = 0;
            r.fixed.clear_match();
            r.highlight = None;
            self.search_due = (repeat_search
                || !self.options.regex && self.query.trim().chars().take(2).count() == 2)
                .then(|| std::time::Instant::now() + std::time::Duration::from_millis(300));
        }
        if self.filters_open && self.options.regex {
            ui.small(r"Examples: Kapitel\s+\d+  ·  (?s)word.*end");
        }
        if self.missing.count > 0 {
            ui.label(if self.missing.count == 1 {
                "1 page has no searchable text.".to_owned()
            } else {
                format!("{} pages have no searchable text.", self.missing.count)
            });
            r.extract.recognize_missing(ui, &r.doc, self.missing);
        }
        if !self.search_error.is_empty() {
            ui.colored_label(ui.visuals().error_fg_color, &self.search_error);
        }
        let due = self.search_due.is_some_and(|time| {
            let wait = time.saturating_duration_since(std::time::Instant::now());
            if !wait.is_zero() {
                ctx.request_repaint_after(wait);
            }
            wait.is_zero()
        });
        if recalled
            || due
            || submit
            || (input.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)))
        {
            self.search_due = None;
            self.hits.clear();
            self.match_count = 0;
            self.selected_match = None;
            self.excerpt = None;
            self.loading_excerpt = None;
            self.pattern = None;
            self.search = None;
            self.search_error.clear();
            let term = if self.options.regex {
                self.query.as_str()
            } else {
                self.query.trim()
            };
            self.missing = Default::default();
            self.compiling = None;
            if !term.is_empty() {
                let (term, options) = (term.to_owned(), self.options);
                self.compiling = Some(crate::pdf_navigation::task(ctx, move || {
                    reader_core::search::SearchQuery::with_options(&term, options)
                }));
            }
        }
        if let Some(result) = self.compiling.as_ref().and_then(|job| job.try_recv().ok()) {
            self.compiling = None;
            match result {
                Ok(pattern) => {
                    self.pattern = Some(pattern.clone());
                    r.fixed.clear_match();
                    self.search = Some(Search::start(
                        r.path.clone(),
                        r.search_cache.clone(),
                        search::Source::from_reader(r).expect("searchable book"),
                        search::SearchOrder {
                            current,
                            range: self.scope.clone().unwrap_or(0..count),
                        },
                        pattern,
                        ctx.clone(),
                    ))
                }
                Err(err) => self.search_error = err,
            }
        }
        if self.compiling.is_some() {
            ui.spinner();
        }
        if let Some(rx) = &self.search {
            loop {
                match rx.results.try_recv() {
                    Ok(Ok(hits)) => {
                        for mut hit in hits {
                            hit.preceding = self.match_count;
                            self.match_count += hit.count;
                            self.hits.push(hit);
                        }
                    }
                    Ok(Err(err)) => r.warning = err,
                    Err(mpsc::TryRecvError::Disconnected) => {
                        self.missing = rx.missing_text();
                        self.search = None;
                        break;
                    }
                    Err(mpsc::TryRecvError::Empty) => break,
                }
            }
        }
        if let Some(job) = &self.search {
            self.missing = job.missing_text();
        }
        if self.search.is_some() || self.pattern.is_some() {
            ui.horizontal(|ui| {
                if self.search.is_some() {
                    ui.spinner();
                }
                let mut label = match self.match_count {
                    0 if self.search.is_some() => "Searching…".into(),
                    0 => "No matches".into(),
                    1 => "1 match".into(),
                    n => format!("{n} matches"),
                };
                if let Some(job) = &self.search {
                    let total = self.scope.as_ref().map_or(count, |r| r.len());
                    label.push_str(&format!(" · {} / {total}", job.scanned().min(total)));
                }
                if let Some((i, n)) = self.selected_match {
                    if let Some(hit) = self.hits.get(i) {
                        label = format!(
                            "Match {} of {}{}",
                            hit.preceding + n + 1,
                            self.match_count,
                            if self.search.is_some() { " so far" } else { "" }
                        );
                    }
                }
                ui.label(label);
            });
        }
        if self.pattern.is_some()
            && self.search.is_none()
            && self.match_count == 0
            && self.missing.count == 0
        {
            let pages = self.scope.clone().unwrap_or(current..current + 1);
            r.extract
                .recognize_page_images(ui, &r.doc, pages.start, pages.end.saturating_sub(1));
        }
        if !self.hits.is_empty() {
            ui.horizontal(|ui| {
                if ui
                    .button("Previous match")
                    .on_hover_text("Shift+F3")
                    .clicked()
                {
                    step = Some(false);
                }
                if ui.button("Next match").on_hover_text("F3").clicked() {
                    step = Some(true);
                }
            });
            if let Some(forward) = step {
                select = search::step(&self.hits, self.selected_match, forward);
            }
        }
        if !self.hits.is_empty() {
            ui.separator();
        }
        let max_height = ui.available_height();
        let row_height = ui.text_style_height(&egui::TextStyle::Small)
            + 2. * ui.text_style_height(&egui::TextStyle::Body)
            + 13.;
        let stride = row_height + ui.spacing().item_spacing.y;
        let mut scroll = egui::ScrollArea::vertical()
            .id_salt("matches")
            .max_height(max_height);
        if let Some((index, _)) = select {
            let id = ui.make_persistent_id(egui::Id::new("matches"));
            let offset =
                egui::scroll_area::State::load(ctx, id).map_or(0.0, |state| state.offset.y);
            let top = index as f32 * stride;
            let height = max_height.max(stride);
            if top < offset {
                scroll = scroll.vertical_scroll_offset(top);
            } else if top + stride > offset + height {
                scroll = scroll.vertical_scroll_offset(top + stride - height);
            }
        }
        if let Some(result) = self
            .loading_excerpt
            .as_ref()
            .and_then(|job| job.try_recv().ok())
        {
            self.loading_excerpt = None;
            self.excerpt = result.ok();
        }
        let mut copy = shortcut.then(|| {
            let (row, n) = self.selected_match.unwrap_or((0, 0));
            (row, n, false)
        });
        scroll.show_rows(ui, row_height, self.hits.len(), |ui, range| {
            keyboard::scroll_region(ui, "Scroll search results");
            for index in range {
                let hit = &self.hits[index];
                let occurrence = select
                    .or(self.selected_match)
                    .filter(|(row, _)| *row == index)
                    .map(|(_, n)| n);
                let excerpt = (select.is_none() && occurrence.is_some_and(|n| n > 0))
                    .then_some(self.excerpt.as_ref())
                    .flatten();
                ui.push_id(index, |ui| {
                    ui.horizontal(|ui| {
                        let width = (ui.available_width() - 54.).max(40.);
                        let row = result_row(ui, hit, occurrence, excerpt, row_height, width);
                        if shortcut && row.has_focus() {
                            copy = Some((
                                index,
                                self.selected_match
                                    .filter(|(r, _)| *r == index)
                                    .map_or(0, |(_, n)| n),
                                false,
                            ));
                        }
                        if row.clicked() {
                            select = Some((index, 0));
                        }
                        ui.menu_button("Copy", |ui| {
                            for (label, context) in [
                                ("Copy match", false),
                                (
                                    if pdf {
                                        "Copy matching lines"
                                    } else {
                                        "Copy paragraph"
                                    },
                                    true,
                                ),
                            ] {
                                if ui.button(label).clicked() {
                                    let number = self
                                        .selected_match
                                        .filter(|(row, _)| *row == index)
                                        .map_or(0, |(_, n)| n);
                                    copy = Some((index, number, context));
                                    ui.close_menu();
                                }
                            }
                        })
                        .response
                        .on_hover_text(format!("Copy from {}", hit.label));
                    })
                });
            }
        });
        if let Some((index, number)) = select {
            self.excerpt = None;
            self.loading_excerpt = None;
            if number > 0 {
                if let (Some(pattern), Some(source)) =
                    (self.pattern.clone(), search::Source::from_reader(r))
                {
                    let hit = &self.hits[index];
                    let (section, first, path) = (hit.section, hit.range.clone(), r.path.clone());
                    let cache = r.search_cache.clone();
                    self.loading_excerpt = Some(crate::pdf_navigation::task(ctx, move || {
                        let text = source.section_text(&path, section, cache.as_ref())?;
                        let range = pattern
                            .occurrence(&text, first, number)
                            .ok_or("Search result has changed")?;
                        Ok(reader_core::search::excerpt(&text, range))
                    }));
                }
            }
        }
        if let (Some((index, number, context)), Some(query)) = (copy, self.pattern.as_ref()) {
            self.copy.start(
                r,
                &self.hits[index],
                number,
                query.clone(),
                context,
                with_source,
                ctx,
            );
        }
        select
    }
}

fn result_row(
    ui: &mut egui::Ui,
    hit: &search::Hit,
    occurrence: Option<usize>,
    excerpt: Option<&Excerpt>,
    height: f32,
    width: f32,
) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(egui::vec2(width, height), egui::Sense::click());
    let active = occurrence.is_some();
    let (snippet, emphasis) = if let Some((text, range)) = excerpt {
        (text.as_str(), range.clone())
    } else {
        let range = if occurrence.is_some_and(|n| n > 0) {
            0..0
        } else {
            hit.emphasis.clone()
        };
        (hit.snippet.as_str(), range)
    };
    let label = match (hit.count, occurrence) {
        (1, _) => hit.label.clone(),
        (count, Some(n)) => format!("{} · {} of {count} here", hit.label, n + 1),
        (count, None) => format!("{} · {count} matches", hit.label),
    };
    response.widget_info(|| {
        egui::WidgetInfo::selected(
            egui::WidgetType::SelectableLabel,
            ui.is_enabled(),
            active,
            format!("{label} · {snippet}"),
        )
    });
    if ui.is_rect_visible(rect) {
        let visuals = ui.visuals();
        let ink = visuals.text_color();
        let accent = visuals.selection.stroke.color;
        if active || response.hovered() {
            let fill = if active {
                visuals.selection.bg_fill
            } else {
                visuals.widgets.hovered.weak_bg_fill
            };
            ui.painter().rect_filled(rect, 4., fill);
        }
        if active {
            ui.painter().rect_filled(
                egui::Rect::from_min_size(
                    rect.min + egui::vec2(0., 4.),
                    egui::vec2(3., height - 8.),
                ),
                2.,
                accent,
            );
        }
        if response.has_focus() {
            ui.painter()
                .rect_stroke(rect, 4., visuals.selection.stroke, egui::StrokeKind::Inside);
        }
        let text_rect = rect.shrink2(egui::vec2(9., 4.));
        let normal = egui::TextFormat {
            font_id: egui::TextStyle::Body.resolve(ui.style()),
            color: ink,
            ..Default::default()
        };
        let matched = egui::TextFormat {
            color: accent,
            underline: egui::Stroke::new(1.0_f32, accent),
            ..normal.clone()
        };
        let meta = egui::TextFormat {
            font_id: egui::TextStyle::Small.resolve(ui.style()),
            color: ink,
            ..Default::default()
        };
        let mut job = egui::text::LayoutJob::default();
        job.wrap.max_width = text_rect.width();
        job.wrap.max_rows = 1;
        job.append(&label, 0., meta);
        let galley = ui.fonts(|f| f.layout_job(job));
        let origin = text_rect.min + egui::vec2(0., galley.size().y + 3.);
        ui.painter().galley(text_rect.min, galley, ink);
        let mut job = egui::text::LayoutJob::default();
        job.wrap.max_width = text_rect.width();
        job.wrap.max_rows = 2;
        job.append(&snippet[..emphasis.start], 0., normal.clone());
        job.append(&snippet[emphasis.clone()], 0., matched);
        job.append(&snippet[emphasis.end..], 0., normal);
        ui.painter()
            .galley(origin, ui.fonts(|f| f.layout_job(job)), ink);
    }
    response.on_hover_text(snippet)
}
