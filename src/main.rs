#![cfg_attr(target_os = "windows", windows_subsystem = "windows")]
mod book;
mod comic;
mod fixed;
mod illustrations;
#[cfg(target_os = "macos")]
mod macos;
mod pagination;
mod passage;
mod search;
use book::Pdf;
use directories::ProjectDirs;
use eframe::egui::{self, Color32};
use pagination::Pages;
use reader_core::comic::Comic;
use reader_core::{Chapter, Epub};
use search::Search;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::ops::Range;
use std::{
    fs,
    path::{Path, PathBuf},
    sync::mpsc,
    time::{Duration, Instant},
};

#[derive(Serialize, Deserialize)]
#[serde(default)]
struct Position {
    chapter: usize,
    spine: Option<String>,
    offset: Option<usize>,
    figure: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    layout: Option<pagination::SavedPages>,
    page: usize,
    font: f32,
    zoom: f32,
    fit: bool,
    fit_page: bool,
    spread: bool,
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
            zoom: 1.,
            fit: true,
            fit_page: false,
            spread: false,
            scroll: [0.; 2],
        }
    }
}
enum Document {
    Epub(Epub),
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
fn visible_pages(page: usize, count: usize, spread: bool) -> Range<usize> {
    let page = page.min(count - 1);
    if !spread || page == 0 {
        return page..page + 1;
    }
    let start = 1 + (page - 1) / 2 * 2;
    start..(start + 2).min(count)
}
struct Reader {
    path: PathBuf,
    doc: Document,
    title: String,
    statefile: PathBuf,
    pos: Position,
    chapter: Chapter,
    back: Vec<(usize, usize, Option<usize>)>,
    highlight: Option<Range<usize>>,
    figure_offsets: Vec<usize>,
    landing: Option<bool>,
    illustrations: illustrations::Illustrations,
    comic_details_started: bool,
    pages: Pages,
    legacy_scroll: f32,
    fixed: fixed::FixedPages,
    restore: bool,
    save_at: Option<Instant>,
    warning: String,
}
impl Reader {
    fn open(path: &Path) -> reader_core::Result<Self> {
        let path = path.canonicalize().map_err(|e| e.to_string())?;
        let hash = Sha256::digest(path.as_os_str().as_encoded_bytes());
        let dirs = ProjectDirs::from("", "RustReader", "RustReader")
            .ok_or("Could not locate application data folder")?;
        let statefile = dirs
            .data_local_dir()
            .join("positions")
            .join(format!("{hash:x}.json"));
        let saved: Option<Position> = fs::read(&statefile)
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok());
        let fresh = saved.is_none();
        let mut pos = saved.unwrap_or_default();
        let doc = match path
            .extension()
            .and_then(|s| s.to_str())
            .unwrap_or("")
            .to_ascii_lowercase()
            .as_str()
        {
            "epub" => Document::Epub(Epub::open(&path)?),
            "pdf" => Document::Pdf(Pdf::open(&path)?),
            "cbr" | "cbz" => Document::Comic(std::sync::Arc::new(Comic::open_cached(
                &path,
                Some(dirs.cache_dir()),
            )?)),
            _ => return Err("Choose an EPUB, PDF, CBZ or CBR file.".into()),
        };
        let fields = doc.fields();
        let title = fields
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case("title"))
            .map(|(_, v)| v.clone())
            .unwrap_or_else(|| {
                path.file_name()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .into()
            });
        pos.font = pos.font.clamp(14., 42.);
        pos.zoom = pos.zoom.clamp(0.25, 4.);
        let mut r = Self {
            path,
            doc,
            title,
            statefile,
            pos,
            chapter: Chapter::default(),
            back: Vec::new(),
            highlight: None,
            figure_offsets: Vec::new(),
            illustrations: Default::default(),
            comic_details_started: false,
            landing: fresh.then_some(true),
            pages: Pages::default(),
            legacy_scroll: 0.,
            fixed: Default::default(),
            restore: true,
            save_at: None,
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
        self.highlight = None;
        match &mut self.doc {
            Document::Epub(e) => {
                self.pos.chapter = self.pos.chapter.min(e.chapters.len() - 1);
                self.chapter = e.chapter(self.pos.chapter).unwrap_or_else(|err| {
                    Chapter::from_legacy(vec![format!("Could not display this chapter: {err}")])
                });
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
        self.back.push((
            self.pos.chapter,
            self.pos.offset.unwrap_or(0),
            self.pos.figure,
        ));
        if self.back.len() > 64 {
            self.back.remove(0);
        }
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

    fn back(&mut self, ctx: &egui::Context) {
        if let Some((chapter, offset, figure)) = self.back.pop() {
            self.pos.chapter = chapter;
            self.pos.offset = Some(offset);
            self.pos.figure = figure;
            self.landing = None;
            self.load(ctx);
            self.changed();
        }
    }

    fn changed(&mut self) {
        self.save_at = Some(Instant::now() + Duration::from_millis(350))
    }
    fn save(&mut self) {
        if self.save_at.is_none() {
            return;
        }
        self.pos.layout = self.pages.snapshot(&self.chapter);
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
    fn page_items(&self, page: usize) -> Vec<Option<usize>> {
        let start = self.pages.starts.get(page).copied().unwrap_or(0);
        let end = self
            .pages
            .starts
            .get(page + 1)
            .copied()
            .unwrap_or(self.chapter.text.len());
        reader_core::page_items(
            &self.figure_offsets,
            start,
            end,
            end >= self.chapter.text.len(),
            self.chapter.image_only,
        )
    }

    fn show_item(&mut self, page: usize, figure: Option<usize>) {
        self.pos.figure = figure;
        self.pos.offset = figure
            .and_then(|i| self.figure_offsets.get(i).copied())
            .or_else(|| self.pages.starts.get(page).copied())
            .or(Some(0));
        self.changed();
    }

    fn turn(&mut self, forward: bool, ctx: &egui::Context) {
        match &self.doc {
            Document::Pdf(_) | Document::Comic(_) => {
                let count = self.doc.page_count();
                let pages = visible_pages(self.pos.page, count, self.pos.spread);
                if (forward && pages.end == count) || (!forward && pages.start == 0) {
                    return;
                }
                let next = if forward {
                    pages.end
                } else {
                    visible_pages(pages.start - 1, count, self.pos.spread).start
                };
                if next == self.pos.page {
                    return;
                }
                self.pos.page = next;
                self.load(ctx)
            }
            Document::Epub(e) => {
                let current = self.pos.page;
                let items = self.page_items(current);
                if let Some(slot) = items.iter().position(|v| *v == self.pos.figure) {
                    let next = if forward {
                        slot.checked_add(1)
                    } else {
                        slot.checked_sub(1)
                    };
                    if let Some(item) = next.and_then(|i| items.get(i)).copied() {
                        self.show_item(current, item);
                        return;
                    }
                }
                let local = if forward {
                    self.pages
                        .starts
                        .get(current + 1)
                        .copied()
                        .filter(|n| *n < self.chapter.text.len())
                } else {
                    current
                        .checked_sub(1)
                        .and_then(|i| self.pages.starts.get(i).copied())
                };
                let local = local.filter(|_| !self.chapter.image_only);
                if let Some(offset) = local {
                    self.landing = Some(forward);
                    self.pos.figure = None;
                    self.pos.offset = Some(offset);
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
                    self.pos.offset = Some(
                        self.chapter
                            .text
                            .char_indices()
                            .last()
                            .map_or(0, |(i, _)| i),
                    );
                } else {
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
        let (send, result) = mpsc::channel();
        let context = std::sync::Arc::new(std::sync::OnceLock::<egui::Context>::new());
        let wake = context.clone();
        let file = path.clone();
        std::thread::spawn(move || {
            let opened = std::panic::catch_unwind(|| Reader::open(&file))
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

#[derive(Default)]
struct App {
    opening: Option<Opening>,
    queued: Option<PathBuf>,
    reader: Option<Reader>,
    error: String,
    details: bool,
    details_filter: String,
    contents: bool,
    find: bool,
    query: String,
    searched: String,
    pattern: Option<regex::Regex>,
    selected_match: Option<(usize, usize)>,
    search: Option<Search>,
    hits: search::Hits,
}
impl App {
    fn open(&mut self, path: &Path, ctx: &egui::Context) {
        if let Some(r) = &mut self.reader {
            r.save()
        }
        if self.opening.is_some() {
            self.queued = Some(path.to_owned());
        } else {
            self.opening = Some(Opening::start(path.to_owned()));
        }
        ctx.request_repaint();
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
        if let Some(next) = self.queued.take() {
            if path != next {
                self.open(&next, ctx);
                return;
            }
        }
        match result {
            Ok(r) => {
                if let Some(previous) = &mut self.reader {
                    previous.save();
                }
                ctx.send_viewport_cmd(egui::ViewportCommand::Title(format!(
                    "{} — RustReader",
                    r.title
                )));
                self.reader = Some(r);
                self.error.clear();
                self.hits.clear();
                self.selected_match = None;
                self.pattern = None;
                self.search = None;
                self.query.clear();
                self.details_filter.clear();
                self.find = false;
                self.contents = false
            }
            Err(e) => self.error = format!("{}: {e}", path.display()),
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
    fn update(&mut self, ctx: &egui::Context, _: &mut eframe::Frame) {
        self.finish_open(ctx);
        #[cfg(target_os = "macos")]
        for path in macos::pending() {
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
        let open_shortcut =
            ctx.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, egui::Key::O));
        let searchable = self
            .reader
            .as_ref()
            .is_some_and(|r| !matches!(r.doc, Document::Comic(_)));
        let mut focus_find =
            searchable && ctx.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, egui::Key::F));
        let mut step = searchable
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
            self.find = true;
            focus_find |= self.hits.is_empty();
        }
        if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            if self.find {
                self.find = false;
                self.search = None;
            } else if self.contents {
                self.contents = false;
            } else {
                self.details = false;
            }
        }
        let mut open = ctx.input(|i| i.raw.dropped_files.first().and_then(|f| f.path.clone()));
        egui::TopBottomPanel::top("bar").show(ctx, |ui| {
            ui.horizontal_wrapped(|ui| {
                if ui.button("Open…").clicked() || open_shortcut {
                    open = tinyfiledialogs::open_file_dialog(
                        "Open book",
                        "",
                        Some((
                            &[
                                "*.epub", "*.pdf", "*.EPUB", "*.PDF", "*.cbr", "*.CBR", "*.cbz",
                                "*.CBZ",
                            ],
                            "Books",
                        )),
                    )
                    .map(PathBuf::from)
                }
                if let Some(r) = &mut self.reader {
                    if matches!(r.doc, Document::Epub(_)) {
                        if !r.back.is_empty()
                            && ui
                                .button("↩ Back")
                                .on_hover_text("Return from link (Alt+Left)")
                                .clicked()
                        {
                            r.back(ctx);
                        }
                        ui.toggle_value(&mut self.contents, "Contents");

                        ui.menu_button("Aa", |ui| {
                            if ui
                                .add(
                                    egui::Slider::new(&mut r.pos.font, 14.0..=42.0)
                                        .text("Text size"),
                                )
                                .changed()
                            {
                                r.changed()
                            }
                        });
                    } else {
                        if let Document::Pdf(p) = &mut r.doc {
                            if p.engine.is_some() {
                                ui.toggle_value(&mut self.contents, "Contents");
                            }
                        }
                        if ui
                            .toggle_value(&mut r.pos.spread, "Two-page spread")
                            .changed()
                        {
                            r.pos.scroll = [0.; 2];
                            r.load(ctx);
                            r.changed()
                        }
                        if ui
                            .selectable_label(r.pos.fit && !r.pos.fit_page, "Fit width")
                            .clicked()
                        {
                            r.pos.fit = true;
                            r.pos.fit_page = false;
                            r.changed()
                        }
                        if ui
                            .selectable_label(r.pos.fit && r.pos.fit_page, "Fit page")
                            .clicked()
                        {
                            r.pos.fit = true;
                            r.pos.fit_page = true;
                            r.changed()
                        }
                        if ui
                            .add(egui::Slider::new(&mut r.pos.zoom, 0.25..=4.0).text("Zoom"))
                            .changed()
                        {
                            r.pos.fit = false;
                            r.changed()
                        }
                    }
                    if !matches!(r.doc, Document::Comic(_))
                        && ui.toggle_value(&mut self.find, "Find").changed()
                    {
                        if self.find {
                            focus_find = true;
                        } else {
                            self.search = None;
                        }
                    }
                    ui.toggle_value(&mut self.details, "Book details");
                    ui.separator();
                    ui.label(&r.title);
                }
            });
            if let Some(opening) = &self.opening {
                let path = self.queued.as_ref().unwrap_or(&opening.path);
                ui.label(format!(
                    "Opening {}…",
                    path.file_name().unwrap_or_default().to_string_lossy()
                ));
            }
            if !self.error.is_empty() {
                ui.colored_label(Color32::DARK_RED, &self.error);
            }
        });
        if let Some(path) = open {
            self.open(&path, ctx)
        }
        let Some(r) = &mut self.reader else {
            egui::CentralPanel::default().show(ctx, |ui| {
                if self.opening.is_none() {
                    ui.centered_and_justified(|ui| {
                        ui.heading("Open or drop an EPUB, PDF, CBZ or CBR")
                    });
                }
            });
            return;
        };
        if self.details {
            match &mut r.doc {
                Document::Pdf(p) => p.load_details(ctx),
                Document::Comic(c) if c.details_pending() && !r.comic_details_started => {
                    r.comic_details_started = true;
                    let book = c.clone();
                    let wake = ctx.clone();
                    std::thread::spawn(move || {
                        book.details();
                        wake.request_repaint();
                    });
                }
                _ => (),
            }
            egui::SidePanel::right("details")
                .default_width(260.)
                .show(ctx, |ui| {
                    ui.heading("Book details");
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
                        ui.add(
                            egui::TextEdit::singleline(&mut self.details_filter)
                                .hint_text("Filter fields"),
                        );
                    }
                    let query = self.details_filter.trim().to_lowercase();
                    let matches = |key: &str, value: &str| {
                        query.is_empty()
                            || key.to_lowercase().contains(&query)
                            || value.to_lowercase().contains(&query)
                    };
                    egui::ScrollArea::vertical().show(ui, |ui| {
                        for (k, v) in fields {
                            if !matches(k, v) {
                                continue;
                            }
                            ui.small(k);
                            ui.label(v);
                            ui.add_space(8.)
                        }
                        let file = r.path.display().to_string();
                        if matches("File", &file) {
                            ui.small("File");
                            ui.label(file);
                        }
                    });
                });
        }
        if self.contents {
            if let Document::Pdf(p) = &mut r.doc {
                p.load_contents(ctx);
            }
        }
        if self.contents || self.find {
            let mut to = None;
            let mut fragment = None;
            let mut highlight = None;
            let mut occurrence = None;
            let mut select = None;
            if !matches!(r.doc, Document::Comic(_)) {
                egui::SidePanel::left("navigate")
                    .default_width(230.)
                    .show(ctx, |ui| {
                        if self.find {
                            ui.heading("Find in book");
                            let input = ui.text_edit_singleline(&mut self.query);
                            if focus_find {
                                input.request_focus();
                            }
                            if ui.button("Search").clicked()
                                || (input.lost_focus()
                                    && ui.input(|i| i.key_pressed(egui::Key::Enter)))
                            {
                                self.hits.clear();
                                self.selected_match = None;
                                self.pattern = None;
                                self.search = None;
                                let term = self.query.trim();
                                if !term.is_empty() {
                                    match regex::RegexBuilder::new(&regex::escape(term))
                                        .case_insensitive(true)
                                        .build()
                                    {
                                        Ok(pattern) => {
                                            self.pattern = Some(pattern.clone());
                                            self.searched = term.to_owned();
                                            r.fixed.clear_match();
                                            self.search = Some(Search::start(
                                                r.path.clone(),
                                                match &r.doc {
                                                    Document::Pdf(p) => {
                                                        search::Source::Pdf(p.engine.clone())
                                                    }
                                                    _ => search::Source::Epub,
                                                },
                                                pattern,
                                                ctx.clone(),
                                            ))
                                        }
                                        Err(err) => r.warning = err.to_string(),
                                    }
                                }
                            }
                            if let Some(rx) = &self.search {
                                loop {
                                    match rx.results.try_recv() {
                                        Ok(Ok(hits)) => self.hits.extend(hits),
                                        Ok(Err(err)) => r.warning = err,
                                        Err(mpsc::TryRecvError::Disconnected) => {
                                            self.search = None;
                                            break;
                                        }
                                        Err(mpsc::TryRecvError::Empty) => break,
                                    }
                                }
                            }
                            if self.search.is_some() {
                                ui.spinner();
                            }
                            let unit = if matches!(r.doc, Document::Pdf(_)) {
                                "matching lines"
                            } else {
                                "matching paragraphs"
                            };
                            ui.label(format!("{} {unit}", self.hits.len()));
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
                            let max_height = if self.contents {
                                ui.available_height() * 0.5
                            } else {
                                ui.available_height()
                            };
                            egui::ScrollArea::vertical()
                                .id_salt("matches")
                                .max_height(max_height)
                                .show_rows(
                                    ui,
                                    ui.spacing().interact_size.y,
                                    self.hits.len(),
                                    |ui, range| {
                                        for index in range {
                                            let hit = &self.hits[index];
                                            let name = &hit.label;
                                            if ui
                                                .add(egui::Button::new(name).truncate())
                                                .on_hover_text(name)
                                                .clicked()
                                            {
                                                select = Some((index, 0));
                                            }
                                        }
                                    },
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
                let hit = &self.hits[row];
                self.selected_match = select;
                to = Some((hit.section, hit.range.start));
                highlight = Some(hit.range.clone());
                occurrence = Some(hit.occurrence + number);
            }
            if let Some((c, p)) = to {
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
                    (&r.doc, select, &self.pattern)
                {
                    let matched = self.hits[row].passage(&r.chapter.text, pattern, number);
                    r.pos.offset = Some(matched.start);
                    highlight = Some(matched);
                }
                r.highlight = highlight;
                if let (Document::Pdf(pdf), Some(number)) = (&r.doc, occurrence) {
                    if let Some(engine) = &pdf.engine {
                        r.fixed
                            .find(engine.clone(), c, self.searched.clone(), number, ctx);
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
        egui::TopBottomPanel::bottom("footer").show(ctx, |ui| {
            ui.horizontal_wrapped(|ui| {
                if ui.button("← Previous").clicked() {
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
                    }
                    Document::Pdf(_) | Document::Comic(_) => {
                        let count = r.doc.page_count();
                        let pages = visible_pages(r.pos.page, count, r.pos.spread);
                        let mut n = r.pos.page + 1;
                        ui.label("Page");
                        if ui
                            .add(egui::DragValue::new(&mut n).range(1..=count))
                            .changed()
                        {
                            r.pos.page = n - 1;
                            r.pos.scroll = [0.; 2];
                            r.load(ctx);
                            r.changed()
                        }
                        ui.label(if pages.len() == 2 {
                            format!("({}–{} of {})", pages.start + 1, pages.end, count)
                        } else {
                            format!("of {count}")
                        });
                    }
                }
                if ui.button("Next →").clicked() {
                    r.turn(true, ctx)
                }
                if !r.warning.is_empty() {
                    ui.colored_label(Color32::DARK_RED, &r.warning);
                }
            });
        });
        if !ctx.wants_keyboard_input() {
            if ctx.input(|i| {
                i.key_pressed(egui::Key::ArrowRight) || i.key_pressed(egui::Key::PageDown)
            }) {
                r.turn(true, ctx)
            }
            if ctx
                .input(|i| i.key_pressed(egui::Key::ArrowLeft) || i.key_pressed(egui::Key::PageUp))
            {
                if ctx.input(|i| i.modifiers.alt) {
                    r.back(ctx);
                } else {
                    r.turn(false, ctx)
                }
            }
        }
        egui::CentralPanel::default().show(ctx, |ui| {
            let width = ui.available_width();
            if let Document::Epub(e) = &r.doc {
                let column = (width - 32.).clamp(1., 670.);
                ui.add_space(12.);
                let x = ui.min_rect().left() + (width - column) / 2.;
                ui.small(&e.chapters[r.pos.chapter].1);
                ui.add_space(10.);
                let origin = egui::pos2(x, ui.cursor().top());
                let height = (ui.available_height() - 6.).max(1.);
                let font = egui::FontId::new(r.pos.font, egui::FontFamily::Name("Reading".into()));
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
                let page = r
                    .pages
                    .locate(ctx, &r.chapter, &font, column, height, anchor);
                if r.pos.page != page {
                    r.pos.page = page;
                    ctx.request_repaint();
                }
                let keys = r.page_items(page);
                if let Some(first) = r.landing.take() {
                    let choice = if first { keys.first() } else { keys.last() };
                    // Explicit turns land at the text page's start, including
                    // a backward turn across a chapter boundary. Restored and
                    // searched passages retain their exact interior offsets.
                    if let Some(item) = choice.copied() {
                        r.show_item(page, item);
                    }
                } else if r.chapter.image_only && r.pos.figure.is_none() {
                    r.pos.figure = Some(0);
                }
                if let (Document::Epub(e), Some(index)) = (&r.doc, r.pos.figure) {
                    if let Some(figure) = r.chapter.figures.get(index) {
                        r.illustrations
                            .show(ui, &e.resources, (r.pos.chapter, index), figure);
                        return;
                    }
                }
                let start = r.pages.starts[page];
                let end = r
                    .pages
                    .starts
                    .get(page + 1)
                    .copied()
                    .unwrap_or(r.chapter.text.len());
                let end = start + r.chapter.text[start..end].trim_end_matches('\n').len();
                let color = ui.visuals().text_color();
                let galley = ui.painter().layout_job(passage::layout(
                    &r.chapter,
                    start..end,
                    &font,
                    column,
                    color,
                ));
                if let Some(range) = &r.highlight {
                    passage::rectangles(&galley, origin, start, range.clone(), |rect| {
                        ui.painter()
                            .rect_filled(rect, 1., Color32::from_rgb(255, 220, 125));
                    });
                }
                let mut follow = None;
                for span in passage::spans(&r.chapter, start..end) {
                    if let Some(link) = span.style.link {
                        passage::rectangles(&galley, origin, start, span.start..span.end, |rect| {
                            let id = ui.make_persistent_id((
                                r.pos.chapter,
                                span.start,
                                rect.top().to_bits(),
                            ));
                            if ui
                                .interact(rect, id, egui::Sense::click())
                                .on_hover_cursor(egui::CursorIcon::PointingHand)
                                .clicked()
                            {
                                follow = Some(link);
                            }
                        });
                    }
                }
                ui.painter().galley(origin, galley, color);
                if let Some(link) = follow {
                    r.follow_link(link, ctx);
                }
                return;
            }
            let visible = visible_pages(r.pos.page, r.doc.page_count(), r.pos.spread);
            match r
                .fixed
                .show(ui, &r.doc, &r.path, visible, &mut r.pos, &mut r.restore)
            {
                Ok(true) => r.changed(),
                Ok(false) => (),
                Err(error) => r.warning = error,
            }
        });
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
    pagination::register_fonts(&fonts);
    ctx.set_fonts(fonts)
}
fn main() -> eframe::Result {
    #[cfg(target_os = "macos")]
    macos::listen();
    let opening = std::env::args_os()
        .nth(1)
        .map(PathBuf::from)
        .map(Opening::start);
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
            app.opening = opening;
            app.finish_open(&cc.egui_ctx);
            Ok(Box::new(app))
        }),
    )
}

#[cfg(test)]
mod layout_tests {
    use super::*;
    #[test]
    fn spreads_keep_a_single_cover_and_include_the_requested_page() {
        assert_eq!(visible_pages(0, 1, true), 0..1);
        assert_eq!(visible_pages(0, 4, true), 0..1);
        assert_eq!(visible_pages(1, 4, true), 1..3);
        assert_eq!(visible_pages(2, 4, true), 1..3);
        assert_eq!(visible_pages(3, 4, true), 3..4);
        assert_eq!(visible_pages(4, 5, true), 3..5);
        assert_eq!(visible_pages(2, 4, false), 2..3);
        let old: Position = serde_json::from_str(r#"{"page":2}"#).unwrap();
        assert!(!old.spread);
    }
}
