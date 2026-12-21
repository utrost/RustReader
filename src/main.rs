#![cfg_attr(target_os = "windows", windows_subsystem = "windows")]
mod appearance;
mod book;
mod bookmarks;
mod cloud;
mod comic;
mod dictionary;
mod epub_flow;
mod epub_selection;
mod extract;
mod file_state;
mod find_copy;
mod find_panel;
mod find_saved;
mod fixed;
mod illustrations;
mod keyboard;
mod library_passage;
mod linked_note;
#[cfg(target_os = "macos")]
mod macos;
mod marks_panel;
mod metadata_editor;
mod metadata_report;
mod metadata_text;
mod ocr_engine;
mod options;
mod page_actions;
mod pagination;
mod passage;
mod pdf_navigation;
mod recent;
mod search;
mod section_range;
use reader_core::search_cache;
mod thumbnails;
use appearance::{Overrides, ReadingStyle, Theme};
use book::Pdf;
use bookmarks::{Bookmark, Bookmarks, Place};
use directories::ProjectDirs;
use eframe::egui::{self, Color32};
use pagination::Pages;
use reader_core::comic::Comic;
use reader_core::{Chapter, Epub};
use serde::{Deserialize, Serialize};
use std::ops::Range;
use std::{
    fs,
    path::{Path, PathBuf},
    sync::mpsc,
    time::{Duration, Instant},
};

#[derive(Clone, Serialize, Deserialize)]
#[serde(default)]
struct Position {
    chapter: usize,
    spine: Option<String>,
    offset: Option<usize>,
    figure: Option<usize>,
    #[serde(
        skip_serializing_if = "Option::is_none",
        deserialize_with = "pagination::read_hint"
    )]
    layout: Option<pagination::SavedPages>,
    page: usize,
    font: f32,
    style: Option<Overrides>,
    appearance_version: u8,
    zoom: f32,
    fit: bool,
    fit_page: bool,
    crop_margins: bool,
    crop_padding: f32,
    spread: bool,
    continuous: bool,
    page_height: f32,
    auto_spread: bool,
    pair_cover: bool,
    rtl: bool,
    scroll: [f32; 2],
}
impl Default for Position {
    fn default() -> Self {
        Self {
            chapter: 0,
            spine: None,
            offset: None,
            figure: None,
            layout: None,
            page: 0,
            font: 22.,
            style: None,
            appearance_version: 0,
            zoom: 1.,
            fit: true,
            fit_page: true,
            crop_margins: false,
            crop_padding: 0.,
            spread: false,
            continuous: false,
            page_height: 0.,
            auto_spread: false,
            pair_cover: false,
            rtl: false,
            scroll: [0.; 2],
        }
    }
}
enum Document {
    Epub(std::sync::Arc<Epub>),
    Pdf(Pdf),
    Comic(std::sync::Arc<Comic>),
}
impl Document {
    fn page_count(&self) -> usize {
        match self {
            Self::Pdf(p) => p.count,
            Self::Comic(c) => c.count(),
            Self::Epub(e) => e.chapters.len(),
        }
    }
    fn fields(&self) -> &reader_core::Fields {
        match self {
            Self::Pdf(p) => &p.fields,
            Self::Comic(c) => c.known_fields(),
            Self::Epub(e) => &e.fields,
        }
    }
}
fn visible_pages(page: usize, count: usize, spread: bool, pair_cover: bool) -> Range<usize> {
    let page = page.min(count - 1);
    let first_pair = usize::from(!pair_cover);
    if !spread || page < first_pair {
        return page..page + 1;
    }
    let start = first_pair + (page - first_pair) / 2 * 2;
    start..(start + 2).min(count)
}
#[derive(Clone)]
struct ReturnPlace {
    place: Place,
    scroll: [f32; 2],
    zoom: f32,
    fit: bool,
    fit_page: bool,
    spread: bool,
    continuous: bool,
    page_height: f32,
    auto_spread: bool,
    pair_cover: bool,
    rtl: bool,
}

struct Reader {
    recent: Option<recent::Book>,
    exchange_job: Option<library_passage::Job>,
    note_selection: Option<Bookmark>,
    linked_note: Option<linked_note::Dialog>,
    dictionary: dictionary::Lookup,
    search_cache: Option<search_cache::SearchCache>,
    metadata_editor: metadata_editor::Editor,
    find_phrase: Option<String>,
    path: PathBuf,
    doc: Document,
    title: String,
    statefile: PathBuf,
    defaults_file: PathBuf,
    defaults: ReadingStyle,
    pos: Position,
    chapter: Chapter,
    progress: Vec<i64>,
    progress_job: Option<mpsc::Receiver<Vec<i64>>>,
    back: Vec<ReturnPlace>,
    marks: Bookmarks,
    highlight: Option<Range<usize>>,
    next_highlight: Option<(usize, Range<usize>)>,
    selection: Option<Range<usize>>,
    extended: epub_selection::Selection,
    flow: epub_flow::Flow,
    figure_offsets: Vec<usize>,
    landing: Option<bool>,
    illustrations: illustrations::Illustrations,
    comic_details_started: bool,
    pages: Pages,
    legacy_scroll: f32,
    fixed: fixed::FixedPages,
    wheel: keyboard::WheelPaging,
    extract: extract::Extract,
    previews: thumbnails::Thumbnails,
    restore: bool,
    save_at: Option<Instant>,
    warning: String,
}
impl Reader {
    fn find_selection(&mut self, quote: &str) -> bool {
        match reader_core::search::selected_phrase(quote) {
            Ok(phrase) => {
                self.find_phrase = Some(phrase);
                true
            }
            Err(e) => {
                self.warning = e;
                false
            }
        }
    }

    fn open(path: &Path) -> reader_core::Result<Self> {
        Self::open_at(path, None, &[])
    }

    fn open_at(
        path: &Path,
        resume: Option<(&Path, Position, Option<&recent::Book>)>,
        known: &[recent::Book],
    ) -> reader_core::Result<Self> {
        let path = path.canonicalize().map_err(|e| e.to_string())?;
        let dirs = ProjectDirs::from("", "RustReader", "RustReader")
            .ok_or("Could not locate application data folder")?;
        let dir = dirs.data_local_dir().join("positions");
        let file = fs::File::open(&path).map_err(|e| e.to_string())?;
        let identity = file_state::identity(&file).ok();
        if let Some((_, _, Some(expected))) = &resume {
            if !expected.identifies(identity.as_deref()) {
                return Err("The file changed while reopening this tab.".into());
            }
        }
        if let Some(id) = &identity {
            let _ = recent::route(&dir, &path, id, known);
        }
        let statefile = file_state::position(&dir, &path);
        let waking_tab = resume.is_some();
        let saved =
            match resume {
                Some((expected, pos, _)) if statefile == expected => Some(pos),
                Some(_) => return Err(
                    "The file at this location has changed. Open the book at its current location."
                        .into(),
                ),
                None => fs::read(&statefile)
                    .ok()
                    .and_then(|b| serde_json::from_slice(&b).ok()),
            };
        let fresh = saved.is_none();
        let mut pos = saved.unwrap_or_default();
        let extension = path
            .extension()
            .and_then(|s| s.to_str())
            .unwrap_or_default()
            .to_ascii_lowercase();
        let (doc, search_cache) = match extension.as_str() {
            "epub" | "pdf" => {
                let cache = search_cache::SearchCache::from_file(
                    path.as_os_str().as_encoded_bytes(),
                    &file,
                    dirs.cache_dir(),
                );
                let doc = if extension == "epub" {
                    Document::Epub(std::sync::Arc::new(Epub::from_file(file)?))
                } else {
                    Document::Pdf(Pdf::open(&path, file, cache.as_ref())?)
                };
                (doc, cache)
            }
            "cbr" | "cbz" => {
                let comic = Comic::from_file(file, extension == "cbz", Some(dirs.cache_dir()))?;
                (Document::Comic(std::sync::Arc::new(comic)), None)
            }
            _ => return Err("Choose an EPUB, PDF, CBZ or CBR file.".into()),
        };
        let title = doc
            .fields()
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case("title"))
            .map(|(_, v)| v.clone())
            .unwrap_or_else(|| {
                path.file_name()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .into()
            });
        let defaults_file = dirs.data_local_dir().join("appearance.json");
        let defaults = ReadingStyle::read(&defaults_file);
        if pos.appearance_version == 0 && pos.style.is_none() && pos.font != 22. {
            pos.style = Overrides::between(
                defaults,
                ReadingStyle {
                    size: pos.font.clamp(14., 42.),
                    ..defaults
                },
            );
        }
        pos.font = pos.style.unwrap_or_default().apply(defaults).size;
        pos.appearance_version = 1;
        pos.zoom = pos.zoom.clamp(0.25, 4.);
        let fit_on_open = !waking_tab && !matches!(doc, Document::Epub(_));
        if fit_on_open {
            pos.fit = true;
            pos.fit_page = true;
            pos.zoom = 1.;
            pos.scroll[0] = 0.;
            if !pos.continuous {
                pos.scroll[1] = 0.;
            }
        }
        let mut extract = extract::Extract::default();
        extract.ocr_pages = reader_core::ocr::Pages::new(search_cache.as_ref());
        let recent = identity.map(|id| recent::Book::new(&path, &title, id, &statefile));
        let mut r = Self {
            recent,
            dictionary: Default::default(),
            search_cache,
            find_phrase: None,
            metadata_editor: Default::default(),
            path,
            doc,
            title,
            marks: Bookmarks::new(bookmarks::directory(&statefile)),
            statefile,
            defaults_file,
            defaults,
            pos,
            chapter: Chapter::default(),
            progress: Vec::new(),
            progress_job: None,
            back: Vec::new(),
            highlight: None,
            next_highlight: None,
            selection: None,
            extended: Default::default(),
            flow: Default::default(),
            figure_offsets: Vec::new(),
            illustrations: Default::default(),
            comic_details_started: false,
            landing: fresh.then_some(true),
            pages: Pages::default(),
            legacy_scroll: 0.,
            fixed: Default::default(),
            wheel: Default::default(),
            extract,
            previews: Default::default(),
            restore: true,
            save_at: fit_on_open.then(Instant::now),
            exchange_job: None,
            note_selection: None,
            linked_note: None,
            warning: String::new(),
        };
        if let (Document::Epub(e), Some(spine)) = (&r.doc, &r.pos.spine) {
            if let Some(index) = e.chapters.iter().position(|(id, _)| id == spine) {
                r.pos.chapter = index
            }
        }
        r.load_position();
        Ok(r)
    }
    fn load(&mut self, ctx: &egui::Context) {
        ctx.request_repaint();
        self.load_position();
    }
    fn load_position(&mut self) {
        self.warning.clear();
        self.highlight = self
            .next_highlight
            .as_ref()
            .filter(|(index, _)| *index == self.pos.chapter)
            .map(|(_, r)| r.clone());
        self.selection = None;
        self.illustrations.expanded = None;
        match &mut self.doc {
            Document::Epub(e) => {
                self.pos.chapter = self.pos.chapter.min(e.chapters.len() - 1);
                self.chapter = e.chapter(self.pos.chapter).unwrap_or_else(|err| {
                    Chapter::from_legacy(vec![format!("Could not display this chapter: {err}")])
                });
                self.flow = epub_flow::Flow::new(&self.chapter);
                self.figure_offsets = self.chapter.figures.iter().map(|f| f.offset).collect();
                self.pos.figure = self.pos.figure.filter(|&i| i < self.figure_offsets.len());
                self.pages = Pages::resume(self.pos.layout.take());
                if self.pos.offset.is_none() {
                    self.pos.page = self
                        .pos
                        .page
                        .min(self.chapter.legacy_starts.len().saturating_sub(1));
                    self.legacy_scroll = self.pos.scroll[1];
                    self.pos.offset = Some(self.chapter.legacy_offset(self.pos.page));
                    self.save_at = Some(Instant::now());
                }
                self.pos.spine = Some(e.chapters[self.pos.chapter].0.clone());
                self.pos.scroll = [0.; 2];
            }
            Document::Pdf(_) | Document::Comic(_) => {
                let count = self.doc.page_count();
                self.pos.page = self.pos.page.min(count - 1);
                self.fixed.retry();
            }
        }
        self.restore = true;
    }
    fn follow_link(&mut self, index: usize, ctx: &egui::Context) {
        let Some(link) = self.chapter.links.get(index).cloned() else {
            return;
        };
        self.remember();
        self.pos.chapter = link.chapter;
        self.pos.figure = None;
        self.pos.offset = Some(0);
        self.landing = link.fragment.is_empty().then_some(true);
        self.load(ctx);
        self.pos.offset = Some(
            self.chapter
                .anchors
                .get(&link.fragment)
                .copied()
                .unwrap_or(0),
        );
        self.changed();
    }

    fn place(&self) -> Place {
        match &self.doc {
            Document::Epub(e) => Place::Passage {
                spine: e.chapters[self.pos.chapter].0.clone(),
                offset: self.pos.offset.unwrap_or(0),
                figure: self.pos.figure,
            },
            _ => Place::Page(self.pos.page),
        }
    }

    fn remember(&mut self) {
        if self.back.len() == 64 {
            self.back.remove(0);
        }
        self.back.push(ReturnPlace {
            place: self.place(),
            scroll: self.pos.scroll,
            zoom: self.pos.zoom,
            fit: self.pos.fit,
            fit_page: self.pos.fit_page,
            spread: self.pos.spread,
            continuous: self.pos.continuous,
            page_height: self.pos.page_height,
            auto_spread: self.pos.auto_spread,
            pair_cover: self.pos.pair_cover,
            rtl: self.pos.rtl,
        });
    }

    fn visit(&mut self, place: &Place, ctx: &egui::Context) {
        match (&self.doc, place) {
            (
                Document::Epub(e),
                Place::Passage {
                    spine,
                    offset,
                    figure,
                },
            ) => {
                let Some(chapter) = e.chapters.iter().position(|(id, _)| id == spine) else {
                    self.warning = "The bookmarked chapter is missing from this edition.".into();
                    return;
                };
                self.landing = None;
                self.pos.figure = *figure;
                if self.pos.chapter != chapter {
                    self.pos.chapter = chapter;
                    self.load(ctx);
                }
                let mut offset = (*offset).min(self.chapter.text.len());
                while !self.chapter.text.is_char_boundary(offset) {
                    offset -= 1;
                }
                self.pos.offset = Some(offset);
                self.pos.figure = figure.filter(|&i| i < self.figure_offsets.len());
            }
            (Document::Pdf(_) | Document::Comic(_), Place::Page(page)) => {
                self.pos.page = (*page).min(self.doc.page_count() - 1);
                self.fixed.clear_match();
                self.load(ctx);
            }
            _ => return,
        }
        self.highlight = None;
        self.selection = None;
        self.changed();
        ctx.request_repaint();
    }

    fn jump(&mut self, place: &Place, boxes: Vec<[f32; 4]>, ctx: &egui::Context) {
        self.remember();
        self.pos.scroll = [0.; 2];
        self.visit(place, ctx);
        if let Place::Page(page) = place {
            self.fixed.reveal(*page, boxes);
        }
    }

    fn back(&mut self, ctx: &egui::Context) {
        if let Some(last) = self.back.pop() {
            self.pos.scroll = last.scroll;
            self.pos.zoom = last.zoom;
            self.pos.fit = last.fit;
            self.pos.fit_page = last.fit_page;
            self.pos.spread = last.spread;
            self.pos.continuous = last.continuous;
            self.pos.page_height = last.page_height;
            self.pos.auto_spread = last.auto_spread;
            self.pos.pair_cover = last.pair_cover;
            self.pos.rtl = last.rtl;
            self.visit(&last.place, ctx);
        }
    }

    fn mark_label(&self, place: &Place) -> String {
        match place {
            Place::Page(page) => format!("Page {}", page + 1),
            Place::Passage {
                figure: Some(i), ..
            } => format!("Chapter {} · Illustration {}", self.pos.chapter + 1, i + 1),
            Place::Passage { offset, .. } => self
                .chapter
                .text
                .get(*offset..)
                .and_then(|s| s.trim_start().lines().next())
                .map(|line| line.chars().take(55).collect())
                .unwrap_or_else(|| format!("Chapter {}", self.pos.chapter + 1)),
        }
    }

    fn reference(&self, place: &Place) -> String {
        match (&self.doc, place) {
            (
                Document::Epub(e),
                Place::Passage {
                    spine,
                    offset,
                    figure,
                },
            ) => {
                let Some((index, (_, title))) = e
                    .chapters
                    .iter()
                    .enumerate()
                    .find(|(_, (id, _))| id == spine)
                else {
                    return spine.clone();
                };
                if let Some(i) = figure {
                    return format!("{title} · Illustration {}", i + 1);
                }
                if index == self.pos.chapter {
                    if let Some(before) = self.chapter.text.get(..*offset) {
                        return format!(
                            "{title} · Paragraph {}",
                            before.matches("\n\n").count() + 1
                        );
                    }
                }
                format!("{title} · Text offset {offset}")
            }
            (_, Place::Page(page)) => format!("Page {}", page + 1),
            _ => String::new(),
        }
    }

    fn extend_selection(&mut self, words: Range<usize>, ctx: &egui::Context) {
        if let Document::Epub(book) = &self.doc {
            self.extended.select(book, self.pos.chapter, words, ctx);
            self.selection = None;
        }
    }

    fn copy_passage(&mut self, ctx: &egui::Context, mark: &Bookmark, with_source: bool) {
        if let (Document::Pdf(pdf), Place::Page(page)) = (&mut self.doc, &mark.place) {
            let label = self.fixed.navigation.info(*page).map(|p| p.label.as_str());
            pdf.copy_passage(
                ctx,
                *page,
                mark.facing_page(),
                label,
                &mark.quote,
                with_source,
            );
            return;
        }
        if with_source && !mark.fragments.is_empty() {
            let filename = self.path.file_name().unwrap_or_default().to_string_lossy();
            let book = reader_core::citation::bibliography(self.doc.fields(), &filename, false);
            ctx.copy_text(format!("{}\n\n— {book} · {}", mark.quote, mark.reference));
            return;
        }
        if with_source {
            if let Place::Passage { offset, .. } = &mark.place {
                let paragraph = 1 + self.chapter.text[..*offset].matches("\n\n").count();
                let location = self.chapter.locations.location(
                    *offset,
                    offset + mark.quote.len(),
                    Some(self.pos.page + 1),
                    paragraph,
                );
                let filename = self.path.file_name().unwrap_or_default().to_string_lossy();
                let book = reader_core::citation::bibliography(self.doc.fields(), &filename, false);
                ctx.copy_text(format!("{}\n\n— {book} · {location}", mark.quote));
                return;
            }
        }
        ctx.copy_text(mark.quote.clone());
    }

    fn style(&self) -> ReadingStyle {
        self.pos.style.unwrap_or_default().apply(self.defaults)
    }

    fn load_details(&mut self, ctx: &egui::Context) {
        match &mut self.doc {
            Document::Pdf(p) => p.load_details(ctx),
            Document::Comic(c) if c.details_pending() && !self.comic_details_started => {
                self.comic_details_started = true;
                let book = c.clone();
                let wake = ctx.clone();
                std::thread::spawn(move || {
                    book.details();
                    wake.request_repaint();
                });
            }
            _ => (),
        }
    }

    fn layout_options(&mut self, ui: &mut egui::Ui) {
        let auto = ui
            .checkbox(&mut self.pos.auto_spread, "Two pages in landscape")
            .changed();
        let pairing = ui
            .checkbox(&mut self.pos.pair_cover, "Pair pages 1 and 2")
            .changed();
        let direction = matches!(self.doc, Document::Comic(_))
            && ui
                .checkbox(&mut self.pos.rtl, "Right-to-left reading")
                .changed();
        if auto && self.pos.auto_spread {
            self.pos.continuous = false;
        }
        if auto || pairing || direction {
            self.pos.scroll = [0.; 2];
            self.restore = true;
            self.changed();
        }
    }

    fn orient(&mut self, ctx: &egui::Context) {
        let screen = ctx.screen_rect();
        let landscape = screen.width() > screen.height();
        if self.pos.auto_spread && self.pos.spread != landscape {
            self.pos.spread = landscape;
            self.pos.scroll = [0.; 2];
            self.restore = true;
            self.fixed.cancel_selection();
            self.changed();
        }
    }

    fn appearance(&mut self, ui: &mut egui::Ui) {
        let mut style = self.style();
        style.controls(ui, matches!(self.doc, Document::Epub(_)));
        if style != self.style() {
            self.pos.style = Overrides::between(self.defaults, style);
            self.pos.font = style.size;
            self.changed();
        }
        ui.separator();
        if ui
            .add_enabled(
                self.pos.style.is_some(),
                egui::Button::new("Use device defaults"),
            )
            .clicked()
        {
            self.defaults = ReadingStyle::read(&self.defaults_file);
            self.pos.style = None;
            self.pos.font = self.defaults.size;
            self.changed();
        }
        if ui.button("Set as device defaults").clicked() {
            let style = if matches!(self.doc, Document::Epub(_)) {
                style
            } else {
                ReadingStyle {
                    theme: style.theme,
                    ..ReadingStyle::read(&self.defaults_file)
                }
            };
            match style.write(&self.defaults_file) {
                Ok(()) => {
                    self.defaults = style;
                    self.pos.style = None;
                    self.changed();
                }
                Err(e) => self.warning = format!("Could not save reading defaults: {e}"),
            }
        }
    }

    fn changed(&mut self) {
        self.save_at = Some(Instant::now() + Duration::from_millis(350))
    }
    fn save(&mut self) {
        if self.save_at.is_none() {
            return;
        }
        self.pos.layout = self.pages.snapshot(self.flow.chapter(&self.chapter));
        let result = (|| -> std::io::Result<()> {
            let dir = self.statefile.parent().unwrap();
            fs::create_dir_all(dir)?;
            let temp = tempfile::NamedTempFile::new_in(dir)?;
            serde_json::to_writer(temp.as_file(), &self.pos)?;
            temp.persist(&self.statefile)?;
            Ok(())
        })();
        self.pos.layout = None;
        self.save_at = None;
        match result {
            Ok(()) if self.warning.starts_with("Could not save reading position:") => {
                self.warning.clear();
            }
            Err(error) => {
                // A Windows reader of the previous JSON can temporarily deny
                // atomic replacement. Keep the newest position for another try.
                if cfg!(windows) && matches!(error.raw_os_error(), Some(5 | 32 | 33)) {
                    self.save_at = Some(Instant::now() + Duration::from_secs(1));
                }
                self.warning = format!("Could not save reading position: {error}");
            }
            Ok(()) => (),
        }
    }
    fn show_item(&mut self, page: usize, figure: Option<usize>) {
        let display = self.pages.starts.get(page).copied().unwrap_or(0);
        let (offset, marker) = self.flow.source(display);
        self.pos.figure = figure.or(marker);
        self.pos.offset = Some(figure.map_or(offset, |i| self.figure_offsets[i]));
        self.changed();
    }

    fn turn(&mut self, forward: bool, ctx: &egui::Context) {
        self.selection = None;
        match &self.doc {
            Document::Pdf(_) | Document::Comic(_) => {
                let count = self.doc.page_count();
                let pages =
                    visible_pages(self.pos.page, count, self.pos.spread, self.pos.pair_cover);
                if (forward && pages.end == count) || (!forward && pages.start == 0) {
                    return;
                }
                let next = if forward {
                    pages.end
                } else {
                    visible_pages(pages.start - 1, count, self.pos.spread, self.pos.pair_cover)
                        .start
                };
                if next == self.pos.page {
                    return;
                }
                self.pos.page = next;
                if self.pos.continuous {
                    self.pos.scroll[1] = 0.;
                }
                self.load(ctx)
            }
            Document::Epub(e) => {
                let current = self.pos.page;
                if self.chapter.image_only {
                    let figure = self.pos.figure.unwrap_or(0);
                    let next = if forward {
                        figure.checked_add(1)
                    } else {
                        figure.checked_sub(1)
                    };
                    if let Some(i) = next.filter(|i| *i < self.figure_offsets.len()) {
                        self.show_item(current, Some(i));
                        return;
                    }
                }
                let local = if forward {
                    self.pages
                        .starts
                        .get(current + 1)
                        .copied()
                        .filter(|n| *n < self.flow.chapter(&self.chapter).text.len())
                } else {
                    current
                        .checked_sub(1)
                        .and_then(|i| self.pages.starts.get(i).copied())
                };
                let local = local.filter(|_| !self.chapter.image_only);
                if let Some(offset) = local {
                    self.landing = Some(forward);
                    let (source, fig) = self.flow.source(offset);
                    self.pos.figure = fig;
                    self.pos.offset = Some(source);
                    self.pos.page = if forward { current + 1 } else { current - 1 };
                } else if forward && self.pos.chapter + 1 < e.chapters.len() {
                    self.pos.chapter += 1;
                    self.pos.figure = None;
                    self.landing = Some(true);
                    self.pos.offset = Some(0);
                    self.load(ctx);
                } else if !forward && self.pos.chapter > 0 {
                    self.pos.chapter -= 1;
                    self.pos.figure = None;
                    self.landing = Some(false);
                    self.pos.offset = Some(usize::MAX);
                    self.load(ctx);
                    self.pos.offset = Some(self.chapter.text.len());
                } else {
                    if forward {
                        self.pos.offset = Some(self.chapter.text.len());
                        self.changed();
                    }
                    return;
                }
            }
        }
        self.pos.scroll = [0.; 2];
        self.restore = true;
        self.changed()
    }
}
struct Opening {
    path: PathBuf,
    result: mpsc::Receiver<reader_core::Result<Reader>>,
    context: std::sync::Arc<std::sync::OnceLock<egui::Context>>,
}
impl Opening {
    fn start(path: PathBuf) -> Self {
        Self::load(path, Reader::open)
    }

    fn load(
        path: PathBuf,
        read: impl FnOnce(&Path) -> reader_core::Result<Reader>
            + Send
            + std::panic::UnwindSafe
            + 'static,
    ) -> Self {
        let (send, result) = mpsc::channel();
        let context = std::sync::Arc::new(std::sync::OnceLock::<egui::Context>::new());
        let wake = context.clone();
        let file = path.clone();
        std::thread::spawn(move || {
            let opened = std::panic::catch_unwind(|| read(&file))
                .unwrap_or_else(|_| Err("The document loader stopped".into()));
            let _ = send.send(opened);
            if let Some(ctx) = wake.get() {
                ctx.request_repaint();
            }
        });
        Self {
            path,
            result,
            context,
        }
    }
}

// glibc can keep freed decode buffers in worker-thread arenas. Reclaim unused
// pages after a book unload, off the UI thread, coalescing rapid tab changes.
#[cfg(all(target_os = "linux", target_env = "gnu"))]
fn release_unused_heap() {
    static RECLAIM: std::sync::OnceLock<mpsc::SyncSender<()>> = std::sync::OnceLock::new();
    let worker = RECLAIM.get_or_init(|| {
        let (send, recv) = mpsc::sync_channel(1);
        let _ = std::thread::Builder::new()
            .name("reader-memory".into())
            .spawn(move || {
                unsafe extern "C" {
                    fn malloc_trim(pad: usize) -> std::ffi::c_int;
                }
                while recv.recv().is_ok() {
                    // Let the renderer retire textures and skip intermediate books in a burst.
                    while recv.recv_timeout(Duration::from_millis(350)).is_ok() {}

                    // glibc's thread-safe allocator takes a byte count and no pointers.
                    unsafe {
                        malloc_trim(0);
                    }
                }
            });
        send
    });
    let _ = worker.try_send(());
}

struct BookTab {
    state: PathBuf,
    title: String,
    path: PathBuf,
    recent: Option<recent::Book>,
    suspended: Option<SuspendedTab>,
}

// Keep reading state and user-initiated work. Document handles, renderers,
// page images, textures and text layout belong to the visible Reader.
struct SuspendedTab {
    pos: Position,
    retry_save: bool,
    back: Vec<ReturnPlace>,
    selection: Option<Range<usize>>,
    highlight: Option<Range<usize>>,
    fixed_selection: Option<bookmarks::Bookmark>,
    extended: epub_selection::Selection,
    editor: metadata_editor::Editor,
    extract: Option<extract::Extract>,
}
impl SuspendedTab {
    fn from_reader(mut reader: Reader) -> Self {
        reader.save();
        reader.pos.layout = reader.pages.snapshot(reader.flow.chapter(&reader.chapter));
        Self {
            pos: reader.pos,
            retry_save: reader.save_at.is_some()
                || reader
                    .warning
                    .starts_with("Could not save reading position:"),
            back: reader.back,
            selection: reader.selection,
            highlight: reader.highlight,
            fixed_selection: reader.fixed.selected,
            extended: reader.extended,
            editor: reader.metadata_editor,
            extract: reader.extract.pending_work().then_some(reader.extract),
        }
    }

    fn restore(self, reader: &mut Reader) {
        reader.back = self.back;
        reader.selection = self.selection;
        reader.highlight = self.highlight;
        reader.fixed.selected = self.fixed_selection;
        reader.extended = self.extended;
        reader.metadata_editor = self.editor;
        if let Some(extract) = self.extract {
            reader.extract = extract;
        }
        if self.retry_save {
            reader.changed();
        }
    }
}
#[derive(Default)]
struct App {
    tabs: Vec<BookTab>,
    reveal_tab: bool,
    recent_books: Option<Vec<recent::Book>>,
    start_books: Option<(Vec<recent::Book>, Option<String>)>,
    cloud: cloud::Browser,
    opening: Option<Opening>,
    queued: std::collections::VecDeque<PathBuf>,
    reader: Option<Reader>,
    error: String,
    details: bool,
    focus_mode: bool,
    options: options::Options,
    options_open: bool,
    keyboard_help: bool,
    pointer: keyboard::Pointer,
    keyboard_focus: bool,
    page_actions: Option<page_actions::PageActions>,
    focused: bool,
    theme: Theme,
    details_filter: String,
    contents: bool,
    marks_panel: marks_panel::Panel,
    find: find_panel::Panel,
}
impl App {
    fn open(&mut self, path: &Path, ctx: &egui::Context) {
        if let Some(r) = &mut self.reader {
            r.save()
        }
        if self.opening.is_some() {
            self.queued.push_back(path.to_owned());
        } else {
            // The open tabs can identify a moved book even after it has left the recent list.
            let known: Vec<_> = self.tabs.iter().filter_map(|t| t.recent.clone()).collect();
            self.opening = Some(Opening::load(path.to_owned(), move |path| {
                Reader::open_at(path, None, &known)
            }));
        }
        ctx.request_repaint();
    }

    fn park(&mut self) {
        if let Some(reader) = self.reader.take() {
            if let Some(tab) = self
                .tabs
                .iter_mut()
                .find(|tab| tab.state == reader.statefile)
            {
                tab.suspended = Some(SuspendedTab::from_reader(reader));
                #[cfg(all(target_os = "linux", target_env = "gnu"))]
                release_unused_heap();
            }
        }
    }

    fn present(&mut self, mut reader: Reader, ctx: &egui::Context) {
        self.reveal_tab = true;
        self.error.clear();
        if let Some(book) = &reader.recent {
            if let Err(e) = book.remember(reader.statefile.parent().unwrap()) {
                self.error = format!("Could not update recent books: {e}");
            }
        }
        ctx.send_viewport_cmd(egui::ViewportCommand::Title(format!(
            "{} — RustReader",
            reader.title
        )));
        self.theme = reader.style().theme;
        self.theme.apply(ctx);
        reader.restore = true;
        if self.cloud.resume_book.as_ref().is_some_and(|(path,_)| path.canonicalize().ok().as_ref()==Some(&reader.path)) {
            if let Some((_,version))=self.cloud.resume_book.take() {
                if let Err(message)=reader.cloud_handoff(&self.cloud,ctx,&version) {
                    reader.warning=message;
                }
            }
        }
        self.reader = Some(reader);
        // Page-turn keys should reach the newly selected book after Ctrl+Tab.
        ctx.memory_mut(|memory| {
            if let Some(id) = memory.focused() {
                memory.surrender_focus(id);
            }
        });
        self.page_actions = None;
        self.find.reset();
        self.details = false;
        self.details_filter.clear();
        self.marks_panel = Default::default();
        self.contents = false;
    }

    fn select_tab(&mut self, index: usize, ctx: &egui::Context) {
        let tab = &self.tabs[index];
        let Some(suspended) = &tab.suspended else {
            return;
        };
        if self.opening.is_some() {
            return;
        }
        let state = tab.state.clone();
        let pos = suspended.pos.clone();
        let recent = tab.recent.clone();
        self.opening = Some(Opening::load(tab.path.clone(), move |path| {
            let book = recent
                .map(|b| b.current(state.parent().unwrap()))
                .transpose()?;
            let path = book.as_ref().map_or(path, |b| b.path.as_path());
            Reader::open_at(path, Some((&state, pos, book.as_ref())), &[])
        }));
        ctx.request_repaint();
    }
    fn close_tab(&mut self, index: usize, ctx: &egui::Context) {
        if self.tabs[index].suspended.is_none() {
            if let Some(mut reader) = self.reader.take() {
                reader.save();
            }
            self.tabs.remove(index);
            #[cfg(all(target_os = "linux", target_env = "gnu"))]
            release_unused_heap();
            if self.tabs.is_empty() {
                self.start_books = None;
                self.focus_mode = false;
                self.find.reset();
                self.contents = false;
                self.details = false;
                ctx.send_viewport_cmd(egui::ViewportCommand::Title("RustReader".into()));
            } else {
                self.select_tab(index.min(self.tabs.len() - 1), ctx);
            }
        } else {
            self.tabs.remove(index);
        }
    }
    fn reopen_recent(&mut self, book: recent::Book, ctx: &egui::Context) -> Option<PathBuf> {
        let live = self
            .tabs
            .iter()
            .position(|tab| tab.recent.as_ref() == Some(&book));
        if let Some(tab) = live {
            self.select_tab(tab, ctx);
        } else if book.matches(&book.path) {
            return Some(book.path);
        } else if let Some(path) = tinyfiledialogs::open_file_dialog(
            "Locate the renamed book",
            &book.path.to_string_lossy(),
            None,
        ) {
            let path = PathBuf::from(path);
            if book.matches(&path) {
                return Some(path);
            } else {
                self.error = "The selected file has a different identity. Use Open book to open it separately.".into();
            }
        }
        None
    }

    fn show_recent(&mut self) {
        if let Some(dirs) = ProjectDirs::from("", "RustReader", "RustReader") {
            match recent::read(&dirs.data_local_dir().join("positions")) {
                Ok(books) => self.recent_books = Some(books),
                Err(e) => self.error = format!("Could not read recent books: {e}"),
            }
        }
    }

    fn finish_open(&mut self, ctx: &egui::Context) {
        let Some(opening) = &self.opening else { return };
        // Register before polling. A file can finish during graphics startup.
        opening.context.get_or_init(|| ctx.clone());
        let result = match opening.result.try_recv() {
            Err(mpsc::TryRecvError::Empty) => return,
            Err(mpsc::TryRecvError::Disconnected) => Err("The document loader stopped".into()),
            Ok(result) => result,
        };
        let path = self.opening.take().unwrap().path;
        match result {
            Ok(mut r) => {
                if let Document::Epub(e) = &r.doc {
                    let build = e.progress_indexer();
                    let wake = ctx.clone();
                    let (send, recv) = mpsc::channel();
                    r.progress_job = Some(recv);
                    std::thread::spawn(move || {
                        let _ = send.send(build());
                        wake.request_repaint();
                    });
                }
                if bookmarks::directory(&r.statefile).is_dir() {
                    r.marks.refresh(ctx);
                }
                let state = r.statefile.clone();
                self.park();
                if let Some(tab) = self.tabs.iter_mut().find(|tab| tab.state == state) {
                    if let Some(previous) = tab.suspended.take() {
                        if tab
                            .recent
                            .as_ref()
                            .zip(r.recent.as_ref())
                            .is_some_and(|(a, b)| a.same_file(b))
                        {
                            previous.restore(&mut r);
                        }
                    }
                    tab.recent = r.recent.clone();
                    tab.title = r.title.clone();
                    tab.path = r.path.clone();
                } else {
                    self.tabs.push(BookTab {
                        state,
                        title: r.title.clone(),
                        path: r.path.clone(),
                        recent: r.recent.clone(),
                        suspended: None,
                    });
                }
                self.present(r, ctx);
            }
            Err(e) => {
                self.error = format!("{}: {e}", path.display());
                if self.reader.is_none() {
                    self.focus_mode = false;
                    ctx.send_viewport_cmd(egui::ViewportCommand::Title("RustReader".into()));
                }
            }
        }
        if let Some(next) = self.queued.pop_front() {
            self.open(&next, ctx);
        }
    }
}
impl Drop for App {
    fn drop(&mut self) {
        if let Some(r) = &mut self.reader {
            r.save()
        }
    }
}
impl eframe::App for App {
    fn raw_input_hook(&mut self, ctx: &egui::Context, raw: &mut egui::RawInput) {
        for event in &raw.events {
            match event {
                egui::Event::Key { pressed: true, .. } => self.keyboard_focus = true,
                egui::Event::PointerButton { pressed: true, .. } => self.keyboard_focus = false,
                _ => (),
            }
        }
        self.pointer.input(ctx, raw);
    }

    fn update(&mut self, ctx: &egui::Context, _: &mut eframe::Frame) {
        self.finish_open(ctx);
        if let Some(reader) = &mut self.reader {
            reader.poll_exchange(ctx);
        }
        let focused = ctx.input(|i| i.focused);
        if focused && !self.focused {
            self.options = options::Options::load();
            if let Some(reader) = &mut self.reader {
                reader.defaults = ReadingStyle::read(&reader.defaults_file);
                reader.pos.font = reader.style().size;
            }
        }
        self.focused = focused;
        #[cfg(target_os = "macos")]
        for path in macos::pending() {
            if let Some(link) = path.to_str().filter(|s| s.starts_with("rustreader://")) {
                self.cloud.file_link(link.to_owned());
                continue;
            }
            if self.reader.is_none() && self.opening.is_none() {
                self.open(&path, ctx);
            } else if let Err(e) = std::env::current_exe().and_then(|exe| {
                std::process::Command::new(exe)
                    .arg(&path)
                    .spawn()
                    .map(|mut child| {
                        std::thread::spawn(move || child.wait().ok());
                    })
            }) {
                self.error = format!("Could not open {}: {e}", path.display());
            }
        }
        if self.keyboard_focus {
            keyboard::focus_ring(ctx);
        }
        self.pointer.draw(ctx);
        let left_was_open = self.contents
            || self.find.open
            || self.reader.as_ref().is_some_and(|r| r.previews.open);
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
        if self.focus_mode && ctx.input(|i| i.pointer.hover_pos().is_some_and(|p| p.y < 36.)) {
            egui::Area::new("show reading controls".into())
                .anchor(egui::Align2::LEFT_TOP, [8., 4.])
                .order(egui::Order::Foreground)
                .show(ctx, |ui| {
                    if ui.button("Show controls").clicked() {
                        self.focus_mode = false;
                    }
                });
        }
        let mut show_recent = false;
        let mut select_tab = None;
        let mut close_tab = None;
        if !busy && self.opening.is_none() {
            if let Some(active) = self.tabs.iter().position(|t| t.suspended.is_none()) {
                let back = ctx.input_mut(|i| {
                    i.consume_key(
                        egui::Modifiers::CTRL | egui::Modifiers::SHIFT,
                        egui::Key::Tab,
                    )
                });
                if back || ctx.input_mut(|i| i.consume_key(egui::Modifiers::CTRL, egui::Key::Tab)) {
                    select_tab = Some(
                        (active + if back { self.tabs.len() - 1 } else { 1 }) % self.tabs.len(),
                    );
                }
                if ctx.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, egui::Key::W)) {
                    close_tab = Some(active);
                }
            }
        }
        let dropped = ctx.input(|i| {
            i.raw
                .dropped_files
                .iter()
                .filter_map(|file| file.path.clone())
                .collect::<Vec<_>>()
        });
        for path in dropped {
            self.open(&path, ctx);
        }
        let mut open = None;
        let mut picked_books = Vec::new();
        if !self.focus_mode {
            let frame = egui::Frame::side_top_panel(&ctx.style())
                .fill(self.theme.chrome())
                .inner_margin(egui::Margin::symmetric(12, 7));
            egui::TopBottomPanel::top("bar")
                .frame(frame)
                .show(ctx, |ui| {
                    ui.horizontal_wrapped(|ui| {
                        ui.visuals_mut().widgets.inactive.weak_bg_fill = Color32::TRANSPARENT;
                        let mut pick_book = open_shortcut;
                        if self.reader.is_none() {
                            let button = ui.button("Open book…");
                            if focus_toolbar {
                                button.request_focus();
                            }
                            pick_book |= button.clicked();
                            show_recent |= ui.button("Recent books…").clicked();
                            if ui.button("Open from Nextcloud…").clicked() {
                                self.cloud.browse(false);
                            }
                        }
                        if let Some(r) = &mut self.reader {
                            if (ctx.screen_rect().width() > 730. || !r.back.is_empty())
                                && ui
                                    .add_enabled(!r.back.is_empty(), egui::Button::new("Back"))
                                    .on_hover_text("Back to reading position (Alt+Left)")
                                    .clicked()
                            {
                                r.back(ctx);
                            }
                            let epub = matches!(r.doc, Document::Epub(_));
                            let native_pdf =
                                matches!(&r.doc,Document::Pdf(p) if p.engine.is_some());
                            let navigation = ui.menu_button("Navigate", |ui| {
                                if epub || native_pdf {
                                    if ui.selectable_label(self.contents, "Contents").clicked() {
                                        ui.close_menu();
                                        self.contents = !self.contents;
                                        if self.contents {
                                            self.find.open = false;
                                            if r.previews.open {
                                                r.previews.toggle();
                                            }
                                        }
                                    }
                                }
                                if ui
                                    .selectable_label(
                                        self.marks_panel.open,
                                        "Bookmarks, notes & highlights",
                                    )
                                    .on_hover_text(
                                        "Bookmarks, notes and highlights (Ctrl/Cmd+Shift+B)",
                                    )
                                    .clicked()
                                {
                                    ui.close_menu();
                                    self.marks_panel.toggle(r, ctx);
                                    if self.marks_panel.open {
                                        self.details = false;
                                    }
                                }
                                if !epub {
                                    if ui.button("Page thumbnails").clicked() {
                                        r.previews.toggle();
                                        if r.previews.open {
                                            self.find.open = false;
                                            self.contents = false;
                                        }
                                        ui.close_menu();
                                    }
                                }
                            });
                            if focus_toolbar {
                                navigation.response.request_focus();
                            }
                            if !matches!(r.doc, Document::Comic(_))
                                && ui
                                    .selectable_label(self.find.open, "Find")
                                    .on_hover_text("Find in this book (Ctrl/Cmd+F)")
                                    .clicked()
                            {
                                self.find.open = !self.find.open;
                                if self.find.open {
                                    self.contents = false;
                                    if r.previews.open {
                                        r.previews.toggle();
                                    }
                                    focus_find = true;
                                }
                            }
                            ui.separator();
                            if epub {
                                ui.menu_button("View", |ui| r.appearance(ui));
                            } else {
                                ui.menu_button("View", |ui| {
                                    ui.horizontal(|ui| {
                                        for (label, whole) in
                                            [("Fit width", false), ("Fit page", true)]
                                        {
                                            if ui
                                                .selectable_label(
                                                    r.pos.fit && r.pos.fit_page == whole,
                                                    label,
                                                )
                                                .clicked()
                                            {
                                                r.pos.fit = true;
                                                r.pos.fit_page = whole;
                                                r.changed();
                                            }
                                        }
                                    });
                                    let mut percent = 100.
                                        * if r.pos.fit {
                                            r.fixed.fitted_zoom.unwrap_or(r.pos.zoom)
                                        } else {
                                            r.pos.zoom
                                        };
                                    if ui
                                        .add(
                                            egui::Slider::new(&mut percent, 25.0..=400.0)
                                                .suffix("%")
                                                .text("Zoom"),
                                        )
                                        .changed()
                                    {
                                        r.pos.zoom = percent / 100.;
                                        r.pos.fit = false;
                                        r.changed();
                                    }
                                    ui.separator();
                                    for (name, spread, continuous) in [
                                        ("Single page", false, false),
                                        ("Facing pages", true, false),
                                        ("Continuous vertical", false, true),
                                    ] {
                                        if ui
                                            .radio(
                                                r.pos.spread == spread
                                                    && r.pos.continuous == continuous,
                                                name,
                                            )
                                            .clicked()
                                        {
                                            r.pos.spread = spread;
                                            r.pos.continuous = continuous;
                                            r.pos.auto_spread = false;
                                            r.load(ctx);
                                            r.changed();
                                        }
                                    }
                                    let mut crop = r.pos.crop_margins;
                                    ui.checkbox(&mut crop, "Auto-crop margins")
                                        .on_hover_text("Trim the page borders and fit the content to the window width.");
                                    if r.pos.crop_margins && ui.small_button("Show full page").clicked() {
                                        crop = false;
                                    }
                                    if crop != r.pos.crop_margins {
                                        r.pos.crop_margins = crop;
                                        r.pos.fit = true;
                                        r.pos.fit_page = !r.pos.crop_margins;
                                        r.restore = true;
                                        r.pos.scroll = [0.; 2];
                                        r.changed();
                                    }
                                    if r.pos.crop_margins
                                        && ui
                                            .add(
                                                egui::Slider::new(
                                                    &mut r.pos.crop_padding,
                                                    -0.10..=0.25,
                                                )
                                                .text("Margin adjustment"),
                                            )
                                            .changed()
                                    {
                                        r.changed();
                                    }
                                    r.layout_options(ui);
                                    ui.collapsing("Appearance", |ui| r.appearance(ui));
                                });
                            }
                            ui.menu_button("More", |ui| {
                                if ui.button("Open book…").clicked() {
                                    pick_book = true;
                                    ui.close_menu();
                                }
                                if ui.button("Recent books…").clicked() {
                                    show_recent = true;
                                    ui.close_menu();
                                }
                                if ui.add_enabled(!busy && self.opening.is_none(), egui::Button::new("Close book"))
                                    .on_hover_text("Ctrl/Cmd+W").clicked() {
                                    close_tab = self.tabs.iter().position(|tab| tab.suspended.is_none());
                                    ui.close_menu();
                                }
                                if ui.button("Open from Nextcloud…").clicked() {
                                    self.cloud.browse(false);
                                    ui.close_menu();
                                }
                                ui.menu_button("Library reading place", |ui| {
                                    for (label, import) in [("Import reading place…", true), ("Export reading place…", false)] {
                                        if ui.add_enabled(r.exchange_job.is_none(), egui::Button::new(label)).clicked() {
                                            ui.close_menu();
                                            if let Err(message) = r.exchange_file(import, ctx) { r.warning = message; }
                                        }
                                    }
                                    for (label,pull) in [("Pull synced place",true),("Publish current place",false)] {
                                        if ui.add_enabled(r.exchange_job.is_none(),egui::Button::new(label)).clicked(){
                                            ui.close_menu();
                                            if let Err(message)=r.cloud_place(pull,&self.cloud,ctx){r.warning=message;}
                                        }
                                    }
                                    if r.exchange_job.is_none() && r.statefile.with_extension("library-unsent.json").exists() && ui.button("Restore last unsent place").clicked() {
                                        ui.close_menu();
                                        if let Err(message) = r.restore_unsent(ctx) { r.warning = message; }
                                    }
                                    if r.exchange_job.is_none() && ui.button("Forget paired edition…").clicked() {
                                        ui.close_menu();
                                        if tinyfiledialogs::message_box_yes_no("Forget Library pairing", "Remove the pairing for this book? Reading progress will be kept.", tinyfiledialogs::MessageBoxIcon::Question, tinyfiledialogs::YesNo::No) == tinyfiledialogs::YesNo::Yes {
                                            for suffix in ["library-edition.json", "library-sync.json", "library-unsent.json"] {
                                                if let Err(e) = std::fs::remove_file(r.statefile.with_extension(suffix)) {
                                                    if e.kind()!=std::io::ErrorKind::NotFound { r.warning=e.to_string(); }
                                                }
                                            }
                                        }
                                    }
                                    if r.exchange_job.is_some() && ui.button("Cancel edition check").clicked() { r.exchange_job=None; ui.close_menu(); }
                                });
                                if ui.button("Upload edited book to Nextcloud…").clicked() {
                                    self.cloud.browse(true);
                                    ui.close_menu();
                                }
                                if ui.selectable_label(self.details, "Book details").clicked() {
                                    ui.close_menu();
                                    self.details = !self.details;
                                    if self.details {
                                        self.marks_panel.open = false;
                                    }
                                }
                                if epub || native_pdf {
                                    ui.menu_button("Extract content", |ui| {
                                        r.extract.menu(ui, &r.doc, &r.chapter, &r.pos)
                                    });
                                }

                                if !matches!(r.doc, Document::Comic(_))
                                    && ui.button("Page actions").on_hover_text("F7").clicked()
                                {
                                    self.page_actions =
                                        Some(page_actions::PageActions::open(r, ctx));
                                    ui.close_menu();
                                }
                                if ui.button("Reading options").clicked() {
                                    self.options_open = true;
                                    ui.close_menu();
                                }
                                if ui
                                    .button("Hide controls")
                                    .on_hover_text("F9 · Esc to show controls")
                                    .clicked()
                                {
                                    self.focus_mode = true;
                                    ui.close_menu();
                                }
                                if ui
                                    .button("Keyboard shortcuts")
                                    .on_hover_text("F1")
                                    .clicked()
                                {
                                    self.keyboard_help = true;
                                    ui.close_menu();
                                }
                            });
                            if page_shortcut && !matches!(r.doc, Document::Comic(_)) {
                                self.page_actions = Some(page_actions::PageActions::open(r, ctx));
                            }
                            if ui.available_width() > 120. {
                                ui.separator();
                                ui.add(
                                    egui::Label::new(egui::RichText::new(&r.title).strong())
                                        .truncate(),
                                )
                                .on_hover_text(&r.title);
                            }
                        } else if ui.button("Reading options").clicked() {
                            self.options_open = true;
                        }
                        if pick_book {
                            picked_books = tinyfiledialogs::open_file_dialog_multi(
                                "Open book",
                                "",
                                Some((
                                    &[
                                        "*.epub", "*.pdf", "*.EPUB", "*.PDF", "*.cbr", "*.CBR",
                                        "*.cbz", "*.CBZ",
                                    ],
                                    "Books",
                                )),
                            )
                            .unwrap_or_default();
                        }
                    });
                    if self.tabs.len() > 1 || (self.reader.is_none() && !self.tabs.is_empty()) {
                        ui.add_enabled_ui(!busy && self.opening.is_none(), |ui| {
                            egui::ScrollArea::horizontal().id_salt("book-tabs").show(ui, |ui| {
                                ui.horizontal(|ui| {
                                    for (index, tab) in self.tabs.iter().enumerate() {
                                        let selected = ui.selectable_label(tab.suspended.is_none(), &tab.title)
                                            .on_hover_text(tab.path.display().to_string());
                                        if tab.suspended.is_none() && self.reveal_tab {
                                            selected.scroll_to_me(Some(egui::Align::Center));
                                            self.reveal_tab = false;
                                        }
                                        if selected.clicked() {
                                            select_tab = Some(index);
                                        }
                                        if ui.small_button("×").on_hover_text(format!("Close {}", tab.title)).clicked() {
                                            close_tab = Some(index);
                                        }
                                        ui.separator();
                                    }
                                });
                            });
                        });
                    }
                    if let Some(opening) = &self.opening {
                        let path = &opening.path;
                        ui.label(format!(
                            "Opening {}…",
                            path.file_name().unwrap_or_default().to_string_lossy()
                        ));
                    }
                    if !self.error.is_empty() {
                        ui.colored_label(ui.visuals().error_fg_color, &self.error);
                    }
                });
        }
        if self.focus_mode && page_shortcut {
            if let Some(r) = &self.reader {
                if !matches!(r.doc, Document::Comic(_)) {
                    self.page_actions = Some(page_actions::PageActions::open(r, ctx));
                }
            }
        }
        let options_active = self.recent_books.is_some()
            || self.find.dialog()
            || self.options_open
            || self.keyboard_help
            || self.page_actions.is_some()
            || self.reader.as_ref().is_some_and(|r| {
                r.metadata_editor.active() || r.extract.active() || r.extended.reviewing()
            });
        if self.keyboard_help {
            let modal = egui::Modal::new("keyboard help".into()).show(ctx, |ui| {
                ui.set_width((ctx.screen_rect().width() * 0.8).min(450.));
                ui.heading("Keyboard controls");
                ui.label(keyboard::HELP);
                ui.label(keyboard::POINTER_HELP);
                ui.button("Close").clicked()
            });
            if modal.inner || modal.should_close() {
                self.keyboard_help = false;
            }
        }
        if self.options_open
            && self
                .options
                .dialog(ctx, &mut self.error, &mut self.keyboard_help)
        {
            self.options_open = false;
        }
        if let Some(index) = close_tab {
            self.close_tab(index, ctx);
        } else if let Some(index) = select_tab {
            self.select_tab(index, ctx);
        }
        if show_recent {
            self.show_recent();
        }
        if let Some(books) = &self.recent_books {
            let mut selected = None;
            let modal = egui::Modal::new("recent-books".into()).show(ctx, |ui| {
                ui.heading("Recent books");
                if books.is_empty() {
                    ui.label("Books you open will appear here.");
                }
                egui::ScrollArea::vertical()
                    .max_height(ctx.screen_rect().height() * 0.65)
                    .show(ui, |ui| {
                        for book in books {
                            if ui
                                .button(format!("{}\n{}", book.title, book.path.display()))
                                .clicked()
                            {
                                selected = Some(book.clone());
                            }
                        }
                    });
                ui.button("Close").clicked()
            });
            if modal.inner || modal.should_close() || selected.is_some() {
                self.recent_books = None;
            }
            if let Some(book) = selected {
                open = self.reopen_recent(book, ctx);
            }
        }
        for path in picked_books {
            self.open(Path::new(&path), ctx);
        }
        if let Some(path) = self.cloud.show(ctx) {
            open = Some(path);
        }
        if let Some(path) = open {
            self.focus_mode = false;
            self.open(&path, ctx)
        }
        let Some(r) = &mut self.reader else {
            if self.opening.is_some() {
                return;
            }
            let (books, location) = self.start_books.get_or_insert_with(|| {
                let Some(dirs) = ProjectDirs::from("", "RustReader", "RustReader") else {
                    return Default::default();
                };
                let dir = dirs.data_local_dir().join("positions");
                let books = recent::read(&dir).unwrap_or_default();
                let location = books.first().and_then(|b| b.location(&dir));
                (books, location)
            });
            let mut selected = None;
            egui::CentralPanel::default().show(ctx, |ui| {
                ui.vertical_centered(|ui| {
                    ui.add_space(ui.available_height() * 0.12);
                    if let Some((latest, others)) = books.split_first() {
                        ui.heading("Continue reading");
                        if ui
                            .button(&latest.title)
                            .on_hover_text(latest.path.display().to_string())
                            .clicked()
                        {
                            selected = Some(latest.clone());
                        }
                        if let Some(place) = location {
                            ui.label(place.as_str());
                        }
                        if !others.is_empty() {
                            ui.add_space(12.);
                            ui.strong("Recent books");
                            for book in others.iter().take(4) {
                                if ui
                                    .button(&book.title)
                                    .on_hover_text(book.path.display().to_string())
                                    .clicked()
                                {
                                    selected = Some(book.clone());
                                }
                            }
                        }
                    } else {
                        ui.heading("Open or drop an EPUB, PDF, CBZ or CBR");
                    }
                });
            });
            if let Some(path) = selected.and_then(|book| self.reopen_recent(book, ctx)) {
                self.open(&path, ctx);
            }
            return;
        };
        if self
            .page_actions
            .as_mut()
            .is_some_and(|a| a.show(ctx, r, &mut self.marks_panel, self.options.copy_with_source))
        {
            self.page_actions = None;
        }
        if let Document::Pdf(pdf) = &mut r.doc {
            pdf.poll_copy(ctx);
        }
        self.find.copy.poll(ctx, r);
        r.dictionary.show(ctx, &mut self.options);
        match r
            .metadata_editor
            .show(ctx, &r.path, &r.statefile, &mut self.options)
        {
            Ok(Some(path)) => {
                r.changed();
                self.open(&path, ctx);
                return;
            }
            Ok(None) => (),
            Err(e) => r.warning = e,
        }
        if let Err(e) = r.extract.poll(ctx, &r.path, &mut self.options) {
            r.warning = e;
        }
        if std::mem::take(&mut r.extract.draw_region) {
            r.fixed.cancel_selection();
            r.fixed.draw_region = true;
        }
        if let (Document::Pdf(pdf), Some((page, text))) = (&mut r.doc, r.extract.copied.take()) {
            pdf.copy_passage(ctx, page, None, None, &text, self.options.copy_with_source);
        }
        if let Err(e) = r.marks.poll(ctx) {
            r.warning = format!("Could not read bookmarks: {e}");
        }
        if let Some(index) = r.progress_job.as_ref().and_then(|job| job.try_recv().ok()) {
            r.progress = index;
            r.progress_job = None;
        }
        r.orient(ctx);
        let go_to_shortcut = !busy
            && !options_active
            && !matches!(r.doc, Document::Epub(_))
            && ctx.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, egui::Key::G));
        let printed_pages = matches!(&r.doc,Document::Pdf(pdf) if pdf.engine.is_some());
        if go_to_shortcut {
            self.focus_mode = false;
            if printed_pages {
                r.fixed.navigation.open_dialog(r.pos.page);
            }
        }
        if let Some(result) = r.fixed.navigation.destination() {
            match result {
                Ok(Some(dest)) => {
                    r.jump(&Place::Page(dest.page), Vec::new(), ctx);
                    if let Some(point) = dest.point {
                        r.fixed.destination_point(dest.page, point);
                    }
                }
                Ok(None) => (),
                Err(e) => r.warning = e,
            }
        }
        if r.previews.open && !self.focus_mode {
            if let Some(page) = r.previews.show(ctx, &r.doc, &r.path, r.pos.page) {
                r.jump(&Place::Page(page), Vec::new(), ctx);
                r.previews.toggle();
            }
        }
        let add_mark = ctx.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, egui::Key::D));
        let list_marks = ctx.input_mut(|i| {
            i.consume_key(
                egui::Modifiers::COMMAND | egui::Modifiers::SHIFT,
                egui::Key::B,
            )
        });
        if !options_active
            && r.illustrations.expanded.is_none()
            && !self.marks_panel.editing()
            && !r.fixed.navigation.dialog
        {
            if list_marks {
                self.focus_mode = false;
                self.marks_panel.toggle(r, ctx);
                if self.marks_panel.open {
                    self.details = false;
                }
            }
            if add_mark {
                self.marks_panel.add_place(r, r.place());
            }
        }
        // A narrow window has room for the open book and one sidebar. Keep the newly opened one.
        let width = ctx.screen_rect().width();
        if width < 940.
            && (self.find.open || self.contents || r.previews.open)
            && (self.details || self.marks_panel.open)
        {
            if !left_was_open || focus_find || step.is_some() {
                self.details = false;
                self.marks_panel.open = false;
            } else {
                self.find.open = false;
                self.contents = false;
                if r.previews.open {
                    r.previews.toggle();
                }
            }
        }
        let max_side_width = (width * 0.48).clamp(164., 540.);
        self.marks_panel.show(ctx, r, self.focus_mode);
        if self.details && !self.focus_mode {
            r.load_details(ctx);
            egui::SidePanel::right("details")
                .frame(self.theme.side_panel(ctx))
                .default_width(315_f32.min(max_side_width))
                .width_range(160.0..=max_side_width)
                .show(ctx, |ui| {
                    ui.add_space(5.);
                    ui.horizontal(|ui| {
                        ui.heading("Book details");
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui.small_button("Close").clicked() {
                                self.details = false;
                            }
                        });
                    });
                    if matches!(r.doc, Document::Epub(_) | Document::Pdf(_)) {
                        r.extract.metadata_button(ui, &r.path);
                        r.metadata_editor.button(ui, &r.path);
                    }
                    match &r.doc {
                        Document::Pdf(p) if !p.details_loaded => {
                            ui.label("Reading PDF metadata…");
                        }
                        Document::Comic(c) if c.details_pending() => {
                            ui.label("Reading ComicInfo.xml…");
                        }
                        _ => (),
                    }
                    ui.separator();
                    let fields = r.doc.fields();
                    if fields.len() > 6 {
                        metadata_text::singleline(ui, &mut self.details_filter, |field| {
                            field.hint_text("Filter fields")
                        });
                    }
                    let query = metadata_text::display(self.details_filter.trim()).to_lowercase();
                    let matches = |key: &str, value: &str| {
                        query.is_empty()
                            || key.to_lowercase().contains(&query)
                            || value.to_lowercase().contains(&query)
                    };
                    egui::ScrollArea::vertical().show(ui, |ui| {
                        crate::keyboard::scroll_region(ui, "Scroll book details");
                        let mut found = false;
                        for (k, v) in fields {
                            let k = metadata_text::display(k);
                            let v = metadata_text::display(v);
                            if !matches(&k, &v) {
                                continue;
                            }
                            found = true;
                            ui.label(egui::RichText::new(k).small().strong());
                            ui.label(v);
                            ui.add_space(8.)
                        }
                        let path = r.path.to_string_lossy();
                        let file = metadata_text::display(&path);
                        if matches("File", &file) {
                            ui.label(egui::RichText::new("File").small().strong());
                            ui.label(file);
                        } else if !found {
                            ui.label("No matching fields.");
                        }
                    });
                });
        }
        if self.contents {
            if let Document::Pdf(p) = &mut r.doc {
                p.load_contents(ctx);
            }
        }
        self.find.pause(self.focus_mode);
        if (self.contents || self.find.open) && !self.focus_mode {
            let mut to = None;
            let mut fragment = None;
            let mut highlight = None;
            let mut pdf_match = None;
            let mut ocr_match = None;
            let mut select = None;
            if !matches!(r.doc, Document::Comic(_)) {
                egui::SidePanel::left("navigate")
                    .frame(self.theme.side_panel(ctx))
                    .default_width(300_f32.min(max_side_width))
                    .width_range(160.0..=max_side_width)
                    .show(ctx, |ui| {
                        if self.find.open {
                            select = self.find.show(
                                ui,
                                r,
                                self.options.copy_with_source,
                                focus_find,
                                step,
                            );
                        }
                        if let Document::Epub(e) = &r.doc {
                            if self.contents {
                                ui.heading("Contents");
                                let offset = r.pos.offset.unwrap_or(0);
                                let selected = e
                                    .contents
                                    .iter()
                                    .enumerate()
                                    .filter(|(_, entry)| entry.chapter == r.pos.chapter)
                                    .filter_map(|(i, entry)| {
                                        let start = if entry.fragment.is_empty() {
                                            0
                                        } else {
                                            *r.chapter.anchors.get(&entry.fragment)?
                                        };
                                        (start <= offset).then_some((start, i))
                                    })
                                    .max()
                                    .map(|(_, i)| i);
                                egui::ScrollArea::vertical().id_salt("chapters").show_rows(
                                    ui,
                                    ui.spacing().interact_size.y,
                                    e.contents.len(),
                                    |ui, range| {
                                        keyboard::scroll_region(ui, "Scroll contents");
                                        for i in range {
                                            let entry = &e.contents[i];
                                            ui.horizontal(|ui| {
                                                ui.add_space(entry.depth.min(6) as f32 * 10.);
                                                let button = egui::Button::new(&entry.label)
                                                    .selected(selected == Some(i));
                                                if ui
                                                    .add(button.truncate())
                                                    .on_hover_text(&entry.label)
                                                    .clicked()
                                                {
                                                    to = Some((entry.chapter, 0));
                                                    fragment = Some(entry.fragment.clone());
                                                }
                                            });
                                        }
                                    },
                                );
                            }
                        }
                        if let Document::Pdf(p) = &r.doc {
                            if self.contents {
                                ui.heading("Contents");
                                let outline = p.contents.as_deref().unwrap_or_default();
                                if p.contents.is_none() {
                                    ui.spinner();
                                } else if outline.is_empty() {
                                    ui.label("This PDF has no bookmarks.");
                                }
                                egui::ScrollArea::vertical().id_salt("pdf-contents").show(
                                    ui,
                                    |ui| {
                                        keyboard::scroll_region(ui, "Scroll PDF contents");
                                        for (page, label) in outline {
                                            if ui
                                                .selectable_label(*page == r.pos.page, label)
                                                .clicked()
                                            {
                                                to = Some((*page, 0));
                                            }
                                        }
                                    },
                                );
                            }
                        }
                    });
            }
            if let Some((row, number)) = select {
                let hit = &self.find.hits[row];
                self.find.selected_match = select;
                to = Some((hit.section, hit.range.start));
                highlight = Some(hit.range.clone());
                if hit.next_end.is_none() && hit.ocr {
                    if let (Some(page), Some(query)) =
                        (r.extract.ocr_pages.get(hit.section), &self.find.pattern)
                    {
                        ocr_match = query
                            .occurrence(&page.text, hit.range.clone(), number)
                            .map(|range| page.bounds(range));
                    }
                } else if hit.next_end.is_none() {
                    pdf_match = Some((hit.range.clone(), number));
                }
            }
            if let Some((c, p)) = to {
                r.remember();
                r.selection = None;
                r.fixed.clear_match();
                let same_chapter = matches!(r.doc, Document::Epub(_)) && c == r.pos.chapter;
                if matches!(r.doc, Document::Pdf(_)) {
                    r.pos.page = c;
                } else {
                    r.pos.chapter = c;
                    r.pos.figure = None;
                    r.landing = None;
                    r.pos.offset = Some(p);
                    r.pos.page = 0;
                }
                r.pos.scroll = [0.; 2];
                if same_chapter {
                    ctx.request_repaint();
                } else {
                    r.load(ctx);
                }
                if let (Document::Epub(_), Some((row, number)), Some(pattern)) =
                    (&r.doc, select, &self.find.pattern)
                {
                    let matched = pattern
                        .occurrence(&r.chapter.text, self.find.hits[row].range.clone(), number)
                        .unwrap_or_else(|| self.find.hits[row].range.clone());
                    r.pos.offset = Some(matched.start);
                    highlight = Some(matched);
                }
                r.next_highlight = select
                    .and_then(|(row, _)| self.find.hits[row].next_end.map(|end| (c + 1, 0..end)));
                r.highlight = highlight;
                if matches!(r.doc, Document::Pdf(_)) {
                    r.fixed.reveal(c, ocr_match.unwrap_or_default());
                }
                if let (Document::Pdf(pdf), Some((range, number)), Some(query)) =
                    (&r.doc, pdf_match, &self.find.pattern)
                {
                    if let Some(engine) = &pdf.engine {
                        r.fixed
                            .find(engine.clone(), c, query.clone(), range, number, ctx);
                    }
                }
                if let (Document::Pdf(pdf), Some((row, _))) = (&r.doc, select) {
                    let hit = &self.find.hits[row];
                    if let (Some(engine), Some(end)) = (&pdf.engine, hit.next_end) {
                        r.fixed.find_span(
                            engine.clone(),
                            c,
                            hit.range.clone(),
                            end,
                            r.extract.ocr_pages.clone(),
                            ctx,
                        );
                    }
                }
                if let Some(id) = fragment {
                    if id.is_empty() {
                        r.landing = Some(true);
                    } else {
                        r.pos.offset = Some(r.chapter.anchors.get(&id).copied().unwrap_or(0));
                    }
                }
                r.changed()
            }
        }
        if !self.focus_mode {
            let frame = egui::Frame::side_top_panel(&ctx.style())
                .fill(self.theme.chrome())
                .inner_margin(egui::Margin::symmetric(10, 4));
            egui::TopBottomPanel::bottom("footer")
                .frame(frame)
                .show(ctx, |ui| {
                    ui.horizontal_wrapped(|ui| {
                        if ui.button("Previous").clicked() {
                            r.turn(false, ctx)
                        }
                        match &r.doc {
                            Document::Epub(e) => {
                                if let Some(i) = r.pos.figure {
                                    ui.label(format!(
                                        "Illustration {} of {}",
                                        i + 1,
                                        r.chapter.figures.len()
                                    ));
                                }
                                ui.label(format!(
                                    "Chapter {} of {}   ·   Page {}",
                                    r.pos.chapter + 1,
                                    e.chapters.len(),
                                    r.pos.page + 1
                                ));
                                if let Some(p) = reader_core::book_percent(
                                    &r.progress,
                                    r.pos.chapter,
                                    r.pos.offset.unwrap_or(0),
                                    r.chapter.text.len(),
                                ) {
                                    ui.label(format!("{p}% of book")).on_hover_text(
                                        "Estimated from chapter sizes and the current passage",
                                    );
                                }
                            }
                            Document::Pdf(_) | Document::Comic(_) => {
                                let count = r.doc.page_count();
                                let pages = visible_pages(
                                    r.pos.page,
                                    count,
                                    r.pos.spread,
                                    r.pos.pair_cover,
                                );
                                if printed_pages {
                                    let label = if pages.len() == 2 {
                                        format!("{}–{} of {count}", pages.start + 1, pages.end)
                                    } else {
                                        format!("{} of {count}", r.pos.page + 1)
                                    };
                                    if ui
                                        .button(label)
                                        .on_hover_text("Go to page (Ctrl/Cmd+G)")
                                        .clicked()
                                    {
                                        r.fixed.navigation.open_dialog(r.pos.page);
                                    }
                                } else {
                                    let mut n = r.pos.page + 1;
                                    ui.label("Page");
                                    let number = ui.add(
                                        egui::DragValue::new(&mut n)
                                            .range(1..=count)
                                            .update_while_editing(false),
                                    );
                                    if go_to_shortcut && !printed_pages {
                                        use egui::text::{CCursor, CCursorRange};
                                        number.request_focus();
                                        let mut state = egui::TextEdit::load_state(ctx, number.id)
                                            .unwrap_or_default();
                                        state.cursor.set_char_range(Some(CCursorRange::two(
                                            CCursor::new(0),
                                            CCursor::new(n.to_string().len()),
                                        )));
                                        state.store(ctx, number.id);
                                    }
                                    if number.changed() {
                                        r.jump(&Place::Page(n - 1), Vec::new(), ctx);
                                    }
                                    ui.label(if pages.len() == 2 {
                                        format!("({}–{} of {})", pages.start + 1, pages.end, count)
                                    } else {
                                        format!("of {count}")
                                    });
                                }
                                if let Document::Pdf(pdf) = &r.doc {
                                    if let Some(engine) = &pdf.engine {
                                        if let Some(info) = r.fixed.navigation.info(r.pos.page) {
                                            if !info.label.is_empty()
                                                && info.label != (r.pos.page + 1).to_string()
                                            {
                                                ui.label(format!("Printed {}", info.label));
                                            }
                                        }
                                        r.fixed.navigation.show_dialog(ctx, engine);
                                    }
                                }
                            }
                        }
                        if ui.button("Next").clicked() {
                            r.turn(true, ctx)
                        }
                    });
                });
        }
        let selecting = r.extended.active() && !r.extended.reviewing();
        if selecting || r.extract.has_status() || r.fixed.draw_region || !r.warning.is_empty() {
            let frame = egui::Frame::side_top_panel(&ctx.style())
                .fill(self.theme.chrome())
                .inner_margin(egui::Margin::symmetric(10, 4));
            egui::TopBottomPanel::bottom("reader tasks")
                .frame(frame)
                .show(ctx, |ui| {
                    if selecting {
                        ui.horizontal_wrapped(|ui| r.extended.status(ui));
                    }
                    r.extract.status(
                        ui,
                        if matches!(r.doc, Document::Epub(_)) {
                            "chapter"
                        } else {
                            "page"
                        },
                    );
                    if r.fixed.draw_region {
                        ui.horizontal_wrapped(|ui| {
                            ui.label("Drag a rectangle on either page");
                            if ui.button("Cancel selection").clicked() {
                                r.fixed.cancel_selection();
                            }
                        });
                    }
                    if !r.warning.is_empty() {
                        ui.horizontal_wrapped(|ui| {
                            ui.colored_label(ui.visuals().error_fg_color, &r.warning);
                            if let Some(page) = r.fixed.missed_selection {
                                r.extract.recognize_page_images(ui, &r.doc, page, page);
                            }
                            if ui.small_button("Dismiss").clicked() {
                                r.warning.clear();
                            }
                        });
                    }
                });
        }
        if self.theme != r.style().theme {
            self.theme = r.style().theme;
            self.theme.apply(ctx);
        }
        if !options_active
            && r.illustrations.expanded.is_none()
            && !self.marks_panel.editing()
            && !r.fixed.navigation.dialog
        {
            let editing_text = ctx
                .memory(|m| m.focused())
                .is_some_and(|id| egui::TextEdit::load_state(ctx, id).is_some());
            if !editing_text
                && ctx.input_mut(|i| i.consume_key(egui::Modifiers::ALT, egui::Key::ArrowLeft))
            {
                r.back(ctx);
            } else if !ctx.wants_keyboard_input() {
                if !matches!(r.doc, Document::Epub(_)) {
                    use egui::{Key, Modifiers};
                    let delta = ctx.input_mut(|i| {
                        if i.consume_key(Modifiers::NONE, Key::Plus)
                            || i.consume_key(Modifiers::NONE, Key::Equals)
                        {
                            1.
                        } else if i.consume_key(Modifiers::NONE, Key::Minus) {
                            -1.
                        } else {
                            0.
                        }
                    });
                    if delta != 0. {
                        let zoom = if r.pos.fit {
                            r.fixed.fitted_zoom.unwrap_or(r.pos.zoom)
                        } else {
                            r.pos.zoom
                        };
                        let next = (zoom * 1.25_f32.powf(delta)).clamp(0.25, 4.);
                        if (next - zoom) * delta > 0. {
                            r.pos.zoom = next;
                            r.pos.fit = false;
                            r.changed();
                        }
                    }
                    for (key, axis, step) in [
                        (Key::ArrowUp, 1, -64.),
                        (Key::ArrowDown, 1, 64.),
                        (Key::ArrowLeft, 0, -64.),
                        (Key::ArrowRight, 0, 64.),
                    ] {
                        if ctx.input_mut(|i| i.consume_key(Modifiers::SHIFT, key)) {
                            r.pos.scroll[axis] = (r.pos.scroll[axis] + step).max(0.);
                            r.restore = true;
                            r.changed();
                        }
                    }
                }
                let rtl = matches!(r.doc, Document::Comic(_)) && r.pos.rtl;
                let space = !busy
                    && !ctx.memory(|m| m.any_popup_open())
                    && ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Space));
                let turn = ctx.input(|i| {
                    if space || i.key_pressed(egui::Key::PageDown) {
                        Some(true)
                    } else if i.key_pressed(egui::Key::PageUp) {
                        Some(false)
                    } else if i.key_pressed(egui::Key::ArrowRight) {
                        Some(!rtl)
                    } else if i.key_pressed(egui::Key::ArrowLeft) {
                        Some(rtl)
                    } else {
                        None
                    }
                });
                if let Some(forward) = turn {
                    r.turn(forward, ctx);
                }
            }
        }
        let mut selection_bounds = egui::Rect::NOTHING;
        egui::CentralPanel::default().show(ctx, |ui| {
            if ui.rect_contains_pointer(ui.available_rect_before_wrap())
                && !busy
                && !options_active
                && !ctx.memory(|m| m.any_popup_open())
            {
                let extent = if matches!(r.doc, Document::Epub(_)) {
                    Some(0.)
                } else {
                    r.fixed.wheel_extent
                };
                if let Some(forward) = ctx.input_mut(|i| r.wheel.turn(i, r.pos.scroll[1], extent)) {
                    let old_page = r.pos.page;
                    r.turn(forward, ctx);
                    r.fixed.land_at_bottom = !forward && r.pos.page != old_page;
                }
            }
            let width = ui.available_width();
            if let Document::Epub(e) = &r.doc {
                let style = r.style();
                let column = (width.min(702.) - 2. * style.margin).max(1.);
                let resources = e.resources.clone();
                let publisher = style.theme == Theme::Light;
                if let Some(paper) = r.chapter.paper.filter(|_| publisher) {
                    ui.painter()
                        .rect_filled(ui.clip_rect(), 0., passage::color(paper));
                }
                ui.add_space(12.);
                let x = ui.min_rect().left() + (width - column) / 2.;
                let ink = r
                    .chapter
                    .ink
                    .filter(|_| publisher)
                    .map(passage::color)
                    .unwrap_or_else(|| ui.visuals().text_color());
                ui.label(
                    egui::RichText::new(&e.chapters[r.pos.chapter].1)
                        .small()
                        .color(ink),
                );
                ui.add_space(10.);
                let origin = egui::pos2(x, ui.cursor().top());
                let height = (ui.available_height() - 6.).max(1.);
                let font = style.font();
                let mut anchor = r.pos.offset.unwrap_or(0).min(r.chapter.text.len());
                if r.legacy_scroll > 0. {
                    let end = r
                        .chapter
                        .legacy_starts
                        .get(r.pos.page + 1)
                        .copied()
                        .unwrap_or(r.chapter.text.len());
                    let old = &r.chapter.text[anchor..end.max(anchor)];
                    let layout = ui.painter().layout(
                        old.into(),
                        font.clone(),
                        ui.visuals().text_color(),
                        column,
                    );
                    let skipped: usize = layout
                        .rows
                        .iter()
                        .take_while(|row| row.rect.bottom() + 64. <= r.legacy_scroll)
                        .map(|row| row.glyphs.len() + usize::from(row.ends_with_newline))
                        .sum();
                    anchor += old
                        .char_indices()
                        .nth(skipped)
                        .map_or(old.len(), |(i, _)| i);
                    r.legacy_scroll = 0.;
                    r.pos.offset = Some(anchor);
                }
                if r.chapter.image_only {
                    anchor = 0;
                }
                anchor = if let Some(marker) = r.pos.figure.and_then(|i| r.flow.marker(i)) {
                    marker
                } else if r.landing == Some(true) && anchor == 0 {
                    0
                } else {
                    r.flow.after(anchor)
                };
                let page = r.pages.locate(
                    ctx,
                    r.flow.chapter(&r.chapter),
                    &font,
                    egui::vec2(column, height),
                    style.spacing,
                    anchor,
                );
                if r.pos.page != page {
                    r.pos.page = page;
                    ctx.request_repaint();
                }
                if let Some(first) = r.landing.take() {
                    let figure = r.chapter.image_only.then(|| {
                        if first {
                            0
                        } else {
                            r.chapter.figures.len() - 1
                        }
                    });
                    r.show_item(page, figure);
                } else if r.chapter.image_only && r.pos.figure.is_none() {
                    r.pos.figure = Some(0);
                }
                if let (Document::Epub(e), Some(index)) = (&r.doc, r.pos.figure) {
                    if let Some(figure) = r
                        .chapter
                        .figures
                        .get(index)
                        .filter(|_| r.chapter.image_only)
                    {
                        r.illustrations
                            .show(ui, &e.resources, (r.pos.chapter, index), figure);
                        return;
                    }
                }
                let book_layout = r.flow.chapter(&r.chapter);
                let start = r.pages.starts[page];
                let end = r
                    .pages
                    .starts
                    .get(page + 1)
                    .copied()
                    .unwrap_or(book_layout.text.len());
                let end = start + book_layout.text[start..end].trim_end_matches('\n').len();
                let color = r
                    .chapter
                    .ink
                    .filter(|_| publisher)
                    .map(passage::color)
                    .unwrap_or_else(|| ui.visuals().text_color());
                let paint = passage::Paint {
                    ink: color,
                    publisher,
                    image_height: epub_flow::image_height(column, height),
                };
                let galley = ui.painter().layout_job(passage::layout(
                    book_layout,
                    start..end,
                    &font,
                    column,
                    style.spacing,
                    paint,
                ));
                if publisher {
                    passage::backgrounds(
                        ui,
                        book_layout,
                        start..end,
                        &galley,
                        origin,
                        column,
                        r.chapter.paper,
                    );
                }
                let display_range =
                    |range: &Range<usize>| r.flow.after(range.start)..r.flow.before(range.end);
                if let Some(range) = &r.highlight {
                    passage::rectangles(&galley, origin, start, display_range(range), |rect| {
                        ui.painter().rect_filled(
                            rect,
                            1.,
                            if ui.visuals().dark_mode {
                                Color32::from_rgb(105, 80, 20)
                            } else {
                                Color32::from_rgb(255, 220, 125)
                            },
                        );
                    });
                }
                let spine = r.pos.spine.as_deref().unwrap_or_default();
                for mark in &r.marks.entries {
                    if let Some(range) = mark.bookmark.range(spine, &r.chapter.text) {
                        passage::rectangles(
                            &galley,
                            origin,
                            start,
                            display_range(&range),
                            |rect| {
                                ui.painter().rect_filled(
                                    rect,
                                    1.,
                                    if ui.visuals().dark_mode {
                                        Color32::from_rgb(73, 83, 37)
                                    } else {
                                        Color32::from_rgb(220, 232, 157)
                                    },
                                );
                            },
                        );
                    }
                }
                let action = passage::interact(ui, &galley, origin, start, book_layout);
                match &action {
                    Some(passage::Action::Select(range)) => {
                        r.selection = Some(r.flow.source(range.start).0..r.flow.source(range.end).0)
                    }
                    Some(passage::Action::Clear) => r.selection = None,
                    _ => (),
                }
                if let Some(range) = &r.selection {
                    passage::rectangles(&galley, origin, start, display_range(range), |rect| {
                        let visible = rect.intersect(ui.clip_rect());
                        if visible.is_positive() {
                            selection_bounds = selection_bounds.union(visible);
                        }
                        ui.painter()
                            .rect_filled(rect, 1., ui.visuals().selection.bg_fill);
                    });
                }
                for index in r.flow.visible(start, end) {
                    let marker = r.flow.marker(index).unwrap();
                    passage::rectangles(&galley, origin, start, marker..marker + 1, |rect| {
                        let slot = egui::Rect::from_min_size(
                            egui::pos2(x, rect.top()),
                            egui::vec2(column, rect.height()),
                        );
                        r.illustrations.paint(
                            ui,
                            &resources,
                            (r.pos.chapter, index),
                            &r.chapter.figures[index],
                            slot,
                        );
                    });
                }
                ui.painter().galley(origin, galley, color);
                if let Some(passage::Action::Link(link)) = action {
                    r.follow_link(link, ctx);
                }
                return;
            }
            match r.fixed.show(
                ui,
                &r.doc,
                &r.path,
                &mut r.pos,
                &mut r.restore,
                &r.marks,
                &r.extract.ocr_pages,
                &mut selection_bounds,
            ) {
                Ok(true) => r.changed(),
                Ok(false) => (),
                Err(error) => r.warning = error,
            }
        });
        if let Document::Epub(e) = &r.doc {
            r.illustrations
                .preview(ctx, &e.resources, &r.chapter.figures);
        }
        if let (Some((page, bounds)), Document::Pdf(pdf)) = (r.fixed.region.take(), &r.doc) {
            if let Some(engine) = &pdf.engine {
                r.extract.selected_region(ctx, engine, page, bounds);
                ctx.request_repaint();
            }
        }
        if r.fixed.selected.is_some() {
            if let Some(note) = r.fixed.annotate_selection.take() {
                let mark = r.fixed.selected.take().unwrap();
                self.marks_panel.annotate(r, mark, note);
            }
        }
        if let Err(message) = r.extended.poll() {
            r.warning = message;
        }
        if let Some((mark, action)) = r.extended.preview(ctx) {
            match action {
                epub_selection::Action::LinkedNote => r.note_selection = Some(mark),
                epub_selection::Action::Copy => {
                    r.copy_passage(ctx, &mark, self.options.copy_with_source)
                }
                other => {
                    self.marks_panel
                        .annotate(r, mark, other == epub_selection::Action::Note);
                }
            }
        }
        let epub_selection = r
            .selection
            .as_ref()
            .filter(|range| !range.is_empty())
            .and_then(|range| {
                let quote = r.chapter.text.get(range.clone())?;
                if quote.trim().is_empty() {
                    return None;
                }
                Some(Bookmark::quotation(
                    Place::Passage {
                        spine: r.pos.spine.clone()?,
                        offset: range.start,
                        figure: None,
                    },
                    quote.to_owned(),
                ))
            });
        if !options_active
            && r.illustrations.expanded.is_none()
            && !self.marks_panel.editing()
            && !r.fixed.navigation.dialog
        {
            if let Some(mark) = epub_selection.or_else(|| r.fixed.selected.clone()) {
                if self.marks_panel.selection(
                    ctx,
                    r,
                    mark,
                    self.options.copy_with_source,
                    selection_bounds,
                ) {
                    r.selection = None;
                    r.fixed.selected = None;
                }
            }
        }
        if let Some(mark) = r.note_selection.take() {
            if let Err(message) = r.start_linked_note(mark, &self.cloud, ctx) {
                r.warning = message;
            }
        }
        if let Some(dialog) = &mut r.linked_note {
            if let Some(message) = dialog.show(ctx) {
                r.linked_note = None;
                r.warning = message;
            }
        }
        if r.save_at.is_some_and(|deadline| deadline <= Instant::now()) {
            r.save();
        }
        if let Some(deadline) = r.save_at {
            ctx.request_repaint_after(deadline.saturating_duration_since(Instant::now()));
        }
    }
}
fn install_reading_font(ctx: &egui::Context) {
    let mut fonts = egui::FontDefinitions::default();
    let mut family = fonts.families[&egui::FontFamily::Proportional].clone();
    let windows = std::env::var_os("WINDIR")
        .map(PathBuf::from)
        .unwrap_or_default()
        .join("Fonts");
    let mut bold = None;
    let mut sans_bold = None;
    for (directory, regular, strong) in [
        (windows, "georgia.ttf", "georgiab.ttf"),
        (
            PathBuf::from("/System/Library/Fonts/Supplemental"),
            "Georgia.ttf",
            "Georgia Bold.ttf",
        ),
        (
            PathBuf::from("/usr/share/fonts/truetype/liberation2"),
            "LiberationSerif-Regular.ttf",
            "LiberationSerif-Bold.ttf",
        ),
        (
            PathBuf::from("/usr/share/fonts/truetype/liberation"),
            "LiberationSerif-Regular.ttf",
            "LiberationSerif-Bold.ttf",
        ),
        (
            PathBuf::from("/usr/share/fonts/truetype/dejavu"),
            "DejaVuSerif.ttf",
            "DejaVuSerif-Bold.ttf",
        ),
    ] {
        if let Ok(bytes) = fs::read(directory.join(regular)) {
            fonts
                .font_data
                .insert("serif".into(), egui::FontData::from_owned(bytes).into());
            family.insert(0, "serif".into());
            bold = fs::read(directory.join(strong)).ok();
            sans_bold = [
                "segoeuib.ttf",
                "Arial Bold.ttf",
                "LiberationSans-Bold.ttf",
                "DejaVuSans-Bold.ttf",
            ]
            .iter()
            .find_map(|name| fs::read(directory.join(name)).ok());
            break;
        }
    }
    let mut bold_family = family.clone();
    if let Some(bytes) = bold {
        fonts.font_data.insert(
            "serif-bold".into(),
            egui::FontData::from_owned(bytes).into(),
        );
        bold_family.insert(0, "serif-bold".into());
    }
    fonts
        .families
        .insert(egui::FontFamily::Name("Reading bold".into()), bold_family);
    fonts
        .families
        .insert(egui::FontFamily::Name("Reading".into()), family);
    let mut strong_sans = fonts.families[&egui::FontFamily::Proportional].clone();
    if let Some(bytes) = sans_bold {
        fonts
            .font_data
            .insert("sans-bold".into(), egui::FontData::from_owned(bytes).into());
        strong_sans.insert(0, "sans-bold".into());
    }
    fonts
        .families
        .insert(egui::FontFamily::Name("Sans bold".into()), strong_sans);
    pagination::register_fonts(&fonts);
    ctx.set_fonts(fonts)
}
fn main() -> eframe::Result {
    if std::env::args_os().nth(1).as_deref() == Some(std::ffi::OsStr::new("--metadata-json")) {
        if let Err(e) = metadata_report::run() {
            eprintln!("{e}");
            std::process::exit(1);
        }
        return Ok(());
    }
    #[cfg(target_os = "macos")]
    macos::listen();
    let mut args = std::env::args_os().skip(1).peekable();
    let link = args
        .peek()
        .and_then(|s| s.to_str())
        .filter(|s| s.starts_with("rustreader://"))
        .map(str::to_owned);
    if link.is_some() {
        args.next();
        if args.peek().is_some() {
            eprintln!("Open one Nextcloud file link at a time.");
            return Ok(());
        }
    }
    let mut books = args.map(|arg| {
        arg.to_str()
            .filter(|s| s.starts_with("file://"))
            .and_then(|s| url::Url::parse(s).ok()?.to_file_path().ok())
            .unwrap_or_else(|| PathBuf::from(arg))
    });
    let opening = books.next().map(Opening::start);
    let queued = books.collect();
    eframe::run_native(
        "RustReader",
        eframe::NativeOptions {
            viewport: egui::ViewportBuilder::default()
                .with_inner_size([1000., 760.])
                .with_icon(
                    eframe::icon_data::from_png_bytes(include_bytes!(
                        "../packaging/icons/rustreader.png"
                    ))
                    .expect("packaged reader icon"),
                ),
            ..Default::default()
        },
        Box::new(move |cc| {
            #[cfg(target_os = "macos")]
            macos::attach(&cc.egui_ctx);
            install_reading_font(&cc.egui_ctx);
            let mut style = (*cc.egui_ctx.style()).clone();
            style.visuals = egui::Visuals::light();
            style.visuals.panel_fill = Color32::from_rgb(250, 248, 240);
            style.spacing.button_padding = egui::vec2(9., 6.);
            cc.egui_ctx.set_style(style);
            let mut app = App::default();
            if let Some(link) = link {
                app.cloud.file_link(link);
            }
            app.options = options::Options::load();
            app.opening = opening;
            app.queued = queued;
            app.finish_open(&cc.egui_ctx);
            Ok(Box::new(app))
        }),
    )
}

#[cfg(test)]
mod layout_tests {
    use super::*;
    #[test]
    fn old_or_invalid_pagination_hints_keep_the_saved_passage() {
        for geometry in [r#"[500,700,22,1]"#, r#""unrecognized""#] {
            let data = format!(
                r#"{{"spine":"garden.xhtml","offset":971,"figure":4,"font":28,"layout":{{"geometry":{geometry},"signature":2,"starts":[0,10]}}}}"#
            );
            let restored: Position = serde_json::from_str(&data).unwrap();
            assert_eq!(restored.spine.as_deref(), Some("garden.xhtml"));
            assert_eq!(
                (restored.offset, restored.figure, restored.font),
                (Some(971), Some(4), 28.)
            );
            assert_eq!(restored.layout.is_some(), geometry.starts_with('['));
        }
    }

    #[test]
    fn sleeping_tab_drops_its_archive_and_restores_its_view_and_back_history() {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("comic.cbr");
        fs::copy(
            Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/pages.cbr"),
            &path,
        )
        .unwrap();
        let mut reader = Reader::open(&path).unwrap();
        let Document::Comic(comic) = &reader.doc else {
            panic!("expected comic");
        };
        let archive = std::sync::Arc::downgrade(comic);
        let state = reader.statefile.clone();
        let book = reader.recent.clone().unwrap();
        reader.pos.page = 1;
        reader.remember();
        reader.pos.page = 2;
        reader.pos.zoom = 2.5;
        reader.pos.spread = true;
        reader.pos.scroll = [34., 56.];
        let tab = SuspendedTab::from_reader(reader);
        assert!(archive.upgrade().is_none());
        let mut reopened =
            Reader::open_at(&path, Some((&state, tab.pos.clone(), Some(&book))), &[]).unwrap();
        tab.restore(&mut reopened);
        assert_eq!(
            (reopened.pos.page, reopened.pos.zoom, reopened.pos.scroll),
            (2, 2.5, [34., 56.])
        );
        assert!(reopened.pos.spread);
        assert!(matches!(
            reopened.back.last().unwrap().place,
            Place::Page(1)
        ));
    }

    #[test]
    fn comic_history_restores_the_selected_page_and_viewport_in_both_pairings() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/pages.cbr");
        let ctx = egui::Context::default();
        let mut reader = Reader::open(&path).unwrap();
        reader.pos.page = 2;
        reader.pos.spread = true;
        reader.pos.rtl = true;
        reader.pos.zoom = 2.5;
        reader.pos.fit = false;
        reader.pos.scroll = [155., 23.];
        reader.jump(&Place::Page(0), Vec::new(), &ctx);
        reader.pos.pair_cover = true;
        reader.pos.zoom = 1.;
        reader.pos.rtl = false;
        reader.back(&ctx);
        assert!(reader.pos.rtl && reader.pos.spread && !reader.pos.pair_cover);
        assert_eq!(
            (reader.pos.page, reader.pos.zoom, reader.pos.scroll),
            (2, 2.5, [155., 23.])
        );
    }

    #[test]
    fn spreads_keep_a_single_cover_and_include_the_requested_page() {
        assert_eq!(visible_pages(0, 1, true, false), 0..1);
        assert_eq!(visible_pages(0, 4, true, false), 0..1);
        assert_eq!(visible_pages(1, 4, true, false), 1..3);
        assert_eq!(visible_pages(2, 4, true, false), 1..3);
        assert_eq!(visible_pages(3, 4, true, false), 3..4);
        assert_eq!(visible_pages(4, 5, true, false), 3..5);
        assert_eq!(visible_pages(2, 4, false, false), 2..3);
        assert_eq!(visible_pages(0, 4, true, true), 0..2);
        assert_eq!(visible_pages(2, 3, true, true), 2..3);
        let old: Position = serde_json::from_str(r#"{"page":2}"#).unwrap();
        assert!(!old.spread);
    }
}
