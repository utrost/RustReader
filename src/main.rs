#![cfg_attr(target_os = "windows", windows_subsystem = "windows")]
mod book;
mod comic;
mod illustrations;
mod pagination;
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
use std::{collections::BTreeMap, ops::Range};
use std::{
    fs,
    path::{Path, PathBuf},
    sync::mpsc::{self, Receiver},
    time::{Duration, Instant},
};

#[derive(Serialize, Deserialize)]
#[serde(default)]
struct Position {
    chapter: usize,
    spine: Option<String>,
    offset: Option<usize>,
    figure: Option<usize>,
    page: usize,
    font: f32,
    zoom: f32,
    fit: bool,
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
            page: 0,
            font: 22.,
            zoom: 1.,
            fit: true,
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
            Self::Comic(c) => &c.fields,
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
type RenderResult = (
    Range<usize>,
    reader_core::Result<Vec<(usize, egui::ColorImage)>>,
);
struct Reader {
    path: PathBuf,
    doc: Document,
    title: String,
    statefile: PathBuf,
    pos: Position,
    chapter: Chapter,
    figure_offsets: Vec<usize>,
    landing: Option<bool>,
    illustrations: illustrations::Illustrations,
    pages: Pages,
    legacy_scroll: f32,
    textures: BTreeMap<usize, egui::TextureHandle>,
    image: Option<Receiver<RenderResult>>,
    restore: bool,
    dirty: Option<Instant>,
    warning: String,
}
impl Reader {
    fn open(path: &Path, ctx: &egui::Context) -> reader_core::Result<Self> {
        let path = path.canonicalize().map_err(|e| e.to_string())?;
        let hash = Sha256::digest(path.as_os_str().as_encoded_bytes());
        let statefile = ProjectDirs::from("", "RustReader", "RustReader")
            .ok_or("Could not locate application data folder")?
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
            "cbr" | "cbz" => Document::Comic(std::sync::Arc::new(Comic::open(&path)?)),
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
            figure_offsets: Vec::new(),
            illustrations: Default::default(),
            landing: fresh.then_some(true),
            pages: Pages::default(),
            legacy_scroll: 0.,
            textures: BTreeMap::new(),
            image: None,
            restore: true,
            dirty: None,
            warning: String::new(),
        };
        if let (Document::Epub(e), Some(spine)) = (&r.doc, &r.pos.spine) {
            if let Some(index) = e.chapters.iter().position(|(id, _)| id == spine) {
                r.pos.chapter = index
            }
        }
        r.load(ctx);
        Ok(r)
    }
    fn load(&mut self, ctx: &egui::Context) {
        self.warning.clear();
        match &mut self.doc {
            Document::Epub(e) => {
                self.pos.chapter = self.pos.chapter.min(e.chapters.len() - 1);
                self.chapter = e.chapter(self.pos.chapter).unwrap_or_else(|err| {
                    Chapter::from_legacy(vec![format!("Could not display this chapter: {err}")])
                });
                self.figure_offsets = self.chapter.figures.iter().map(|f| f.offset).collect();
                self.pos.figure = self.pos.figure.filter(|&i| i < self.figure_offsets.len());
                self.pages = Pages::default();
                if self.pos.offset.is_none() {
                    self.pos.page = self
                        .pos
                        .page
                        .min(self.chapter.legacy_starts.len().saturating_sub(1));
                    self.legacy_scroll = self.pos.scroll[1];
                    self.pos.offset = Some(self.chapter.legacy_offset(self.pos.page));
                    self.dirty = Some(Instant::now());
                }
                self.pos.spine = Some(e.chapters[self.pos.chapter].0.clone());
                self.pos.scroll = [0.; 2];
            }
            Document::Pdf(_) | Document::Comic(_) => {
                let count = self.doc.page_count();
                self.pos.page = self.pos.page.min(count - 1);
                self.restore = true;
                if self.image.is_some() {
                    return;
                }
                let range = visible_pages(self.pos.page, count, self.pos.spread);
                self.textures.retain(|page, _| range.contains(page));
                let missing: Vec<_> = range
                    .clone()
                    .filter(|page| !self.textures.contains_key(page))
                    .collect();
                if missing.is_empty() {
                    return;
                }
                let path = self.path.clone();
                let comic = if let Document::Comic(c) = &self.doc {
                    Some(c.clone())
                } else {
                    None
                };
                let pdf = if let Document::Pdf(p) = &self.doc {
                    p.engine.clone()
                } else {
                    None
                };
                let ctx = ctx.clone();
                let (tx, rx) = mpsc::channel();
                self.image = Some(rx);
                std::thread::spawn(move || {
                    let images = missing
                        .into_iter()
                        .map(|page| {
                            match &comic {
                                Some(c) => comic::render(c, page),
                                None => match &pdf {
                                    Some(engine) => engine
                                        .lock()
                                        .map_err(|e| e.to_string())
                                        .and_then(|doc| doc.render(page, 2000))
                                        .map(|r| {
                                            egui::ColorImage::from_rgba_unmultiplied(
                                                [r.width, r.height],
                                                &r.rgba,
                                            )
                                        }),
                                    None => Pdf::render(&path, page),
                                },
                            }
                            .map(|image| (page, image))
                        })
                        .collect();
                    let _ = tx.send((range, images));
                    ctx.request_repaint()
                });
            }
        }
        self.restore = true;
    }
    fn changed(&mut self) {
        self.dirty = Some(Instant::now())
    }
    fn save(&mut self) {
        if self.dirty.is_none() {
            return;
        }
        let result = (|| -> std::io::Result<()> {
            let dir = self.statefile.parent().unwrap();
            fs::create_dir_all(dir)?;
            let temp = tempfile::NamedTempFile::new_in(dir)?;
            serde_json::to_writer(temp.as_file(), &self.pos)?;
            temp.persist(&self.statefile)?;
            Ok(())
        })();
        if let Err(e) = result {
            self.warning = format!("Could not save reading position: {e}")
        }
        self.dirty = None;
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
#[derive(Default)]
struct App {
    reader: Option<Reader>,
    error: String,
    details: bool,
    contents: bool,
    find: bool,
    query: String,
    search: Option<Search>,
    hits: Vec<(usize, usize, String)>,
}
impl App {
    fn open(&mut self, path: &Path, ctx: &egui::Context) {
        if let Some(r) = &mut self.reader {
            r.save()
        }
        match Reader::open(path, ctx) {
            Ok(r) => {
                ctx.send_viewport_cmd(egui::ViewportCommand::Title(format!(
                    "{} — RustReader",
                    r.title
                )));
                self.reader = Some(r);
                self.error.clear();
                self.hits.clear();
                self.search = None;
                self.query.clear();
                self.find = false;
                self.contents = false
            }
            Err(e) => self.error = format!("{}: {e}", path.display()),
        }
    }
}
impl eframe::App for App {
    fn on_exit(&mut self, _: Option<&eframe::glow::Context>) {
        if let Some(r) = &mut self.reader {
            r.save()
        }
    }
    fn update(&mut self, ctx: &egui::Context, _: &mut eframe::Frame) {
        let mut open = ctx.input(|i| i.raw.dropped_files.first().and_then(|f| f.path.clone()));
        egui::TopBottomPanel::top("bar").show(ctx, |ui| {
            ui.horizontal_wrapped(|ui| {
                if ui.button("Open…").clicked() {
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
                            if p.engine.is_some()
                                && ui.toggle_value(&mut self.contents, "Contents").changed()
                                && self.contents
                            {
                                p.load_contents();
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
                        if ui.selectable_label(r.pos.fit, "Fit width").clicked() {
                            r.pos.fit = true;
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
                        && !self.find
                    {
                        self.search = None;
                    }
                    ui.toggle_value(&mut self.details, "Book details");
                    ui.separator();
                    ui.label(&r.title);
                }
            });
            if !self.error.is_empty() {
                ui.colored_label(Color32::DARK_RED, &self.error);
            }
        });
        if let Some(path) = open {
            self.open(&path, ctx)
        }
        let Some(r) = &mut self.reader else {
            egui::CentralPanel::default().show(ctx, |ui| {
                ui.centered_and_justified(|ui| ui.heading("Open or drop an EPUB, PDF, CBZ or CBR"));
            });
            return;
        };
        if self.details {
            if let Document::Pdf(p) = &mut r.doc {
                p.load_details()
            }
            egui::SidePanel::right("details")
                .default_width(260.)
                .show(ctx, |ui| {
                    ui.heading("Book details");
                    ui.separator();
                    let fields = r.doc.fields();
                    egui::ScrollArea::vertical().show(ui, |ui| {
                        for (k, v) in fields {
                            ui.small(k);
                            ui.label(v);
                            ui.add_space(8.)
                        }
                        ui.small("File");
                        ui.label(r.path.display().to_string());
                    });
                });
        }
        if self.contents || self.find {
            let mut to = None;
            if !matches!(r.doc, Document::Comic(_)) {
                egui::SidePanel::left("navigate")
                    .default_width(230.)
                    .show(ctx, |ui| {
                        if self.find {
                            ui.heading("Find in book");
                            let input = ui.text_edit_singleline(&mut self.query);
                            if ui.button("Search").clicked()
                                || (input.lost_focus()
                                    && ui.input(|i| i.key_pressed(egui::Key::Enter)))
                            {
                                self.hits.clear();
                                self.search = None;
                                let term = self.query.trim();
                                if !term.is_empty() {
                                    match regex::RegexBuilder::new(&regex::escape(term))
                                        .case_insensitive(true)
                                        .build()
                                    {
                                        Ok(pattern) => {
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
                                        for (c, p, name) in &self.hits[range] {
                                            if ui
                                                .add(egui::Button::new(name).truncate())
                                                .on_hover_text(name)
                                                .clicked()
                                            {
                                                to = Some((*c, *p))
                                            }
                                        }
                                    },
                                );
                        }
                        if let Document::Epub(e) = &r.doc {
                            if self.contents {
                                ui.heading("Contents");
                                egui::ScrollArea::vertical()
                                    .id_salt("chapters")
                                    .show(ui, |ui| {
                                        for (i, (_, label)) in e.chapters.iter().enumerate() {
                                            if ui
                                                .selectable_label(i == r.pos.chapter, label)
                                                .clicked()
                                            {
                                                to = Some((i, 0))
                                            }
                                        }
                                    });
                            }
                        }
                        if let Document::Pdf(p) = &r.doc {
                            if self.contents {
                                ui.heading("Contents");
                                let outline = p.contents.as_deref().unwrap_or_default();
                                if outline.is_empty() {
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
            if let Some((c, p)) = to {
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
                r.load(ctx);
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
            if ctx.input(|i| i.key_pressed(egui::Key::ArrowRight)) {
                r.turn(true, ctx)
            }
            if ctx.input(|i| i.key_pressed(egui::Key::ArrowLeft)) {
                r.turn(false, ctx)
            }
        }
        if let Some((page, result)) = r.image.as_ref().and_then(|rx| rx.try_recv().ok()) {
            r.image = None;
            if page != visible_pages(r.pos.page, r.doc.page_count(), r.pos.spread) {
                r.load(ctx)
            } else {
                match result {
                    Ok(images) => {
                        for (page, image) in images {
                            r.textures.insert(
                                page,
                                ctx.load_texture("page", image, egui::TextureOptions::LINEAR),
                            );
                        }
                    }
                    Err(e) => {
                        r.textures.clear();
                        r.warning = e;
                    }
                }
            }
        }
        egui::CentralPanel::default().show(ctx, |ui| {
            let width = ui.available_width();
            if r.image.is_some() {
                ui.spinner();
                return;
            }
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
                    .locate(ctx, &r.chapter.text, &font, column, height, anchor);
                if r.pos.page != page {
                    r.pos.page = page;
                    ctx.request_repaint();
                }
                let keys = r.page_items(page);
                if let Some(first) = r.landing.take() {
                    let choice = if first { keys.first() } else { keys.last() };
                    // Preserve a restored text offset until the user actually turns.
                    if let Some(item) = choice.copied() {
                        r.pos.figure = item;
                        if let Some(index) = item {
                            r.pos.offset = Some(r.figure_offsets[index]);
                        }
                    }
                } else if r.chapter.image_only && r.pos.figure.is_none() {
                    r.pos.figure = Some(0);
                }
                if let Some(index) = r.pos.figure {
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
                let galley = ui.painter().layout(
                    r.chapter.text[start..end].trim_end_matches('\n').into(),
                    font,
                    ui.visuals().text_color(),
                    column,
                );
                ui.painter()
                    .galley(origin, galley, ui.visuals().text_color());
                return;
            }
            let mut scroll = egui::ScrollArea::both().auto_shrink([false, false]);
            if r.restore {
                scroll = scroll.scroll_offset(r.pos.scroll.into());
                r.restore = false
            }
            let area = scroll.show(ui, |ui| {
                let total: f32 = r.textures.values().map(|tex| tex.size_vec2().x).sum();
                if total > 0. {
                    let factor = if r.pos.fit {
                        width / total
                    } else {
                        r.pos.zoom * 0.65
                    };
                    ui.horizontal_top(|ui| {
                        ui.spacing_mut().item_spacing.x = 0.;
                        for tex in r.textures.values() {
                            ui.image((tex.id(), tex.size_vec2() * factor));
                        }
                    });
                }
            });
            let offset = [area.state.offset.x, area.state.offset.y];
            if offset != r.pos.scroll {
                r.pos.scroll = offset;
                r.changed()
            }
        });
        if let Some(t) = r.dirty {
            if t.elapsed() > Duration::from_millis(350) {
                r.save()
            } else {
                ctx.request_repaint_after(Duration::from_millis(360))
            }
        }
    }
}
fn install_reading_font(ctx: &egui::Context) {
    let mut fonts = egui::FontDefinitions::default();
    let mut family = fonts.families[&egui::FontFamily::Proportional].clone();
    let windows = std::env::var_os("WINDIR")
        .map(PathBuf::from)
        .unwrap_or_default()
        .join("Fonts/georgia.ttf");
    for path in [
        windows,
        PathBuf::from("/System/Library/Fonts/Supplemental/Georgia.ttf"),
        PathBuf::from("/usr/share/fonts/truetype/liberation/LiberationSerif-Regular.ttf"),
        PathBuf::from("/usr/share/fonts/truetype/dejavu/DejaVuSerif.ttf"),
    ] {
        if let Ok(bytes) = fs::read(path) {
            fonts
                .font_data
                .insert("serif".into(), egui::FontData::from_owned(bytes).into());
            family.insert(0, "serif".into());
            break;
        }
    }
    fonts
        .families
        .insert(egui::FontFamily::Name("Reading".into()), family);
    ctx.set_fonts(fonts)
}
fn main() -> eframe::Result {
    let input = std::env::args_os().nth(1).map(PathBuf::from);
    eframe::run_native(
        "RustReader",
        eframe::NativeOptions {
            viewport: egui::ViewportBuilder::default().with_inner_size([1000., 760.]),
            ..Default::default()
        },
        Box::new(move |cc| {
            install_reading_font(&cc.egui_ctx);
            let mut style = (*cc.egui_ctx.style()).clone();
            style.visuals = egui::Visuals::light();
            style.visuals.panel_fill = Color32::from_rgb(250, 248, 240);
            style.spacing.button_padding = egui::vec2(9., 6.);
            cc.egui_ctx.set_style(style);
            let mut app = App::default();
            if let Some(path) = input {
                app.open(&path, &cc.egui_ctx)
            }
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
