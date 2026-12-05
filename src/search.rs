use eframe::egui;
pub use reader_core::ocr::Pages as OcrPages;
use reader_core::search::{excerpt, SearchQuery};
use reader_core::search_cache::SearchCache;
use reader_core::{Epub, Result};
use std::{
    io::{BufRead, BufReader},
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    sync::{
        atomic::{AtomicBool, AtomicUsize, Ordering},
        mpsc, Arc, Condvar, Mutex,
    },
};

pub struct Hit {
    pub next_end: Option<usize>,
    pub preceding: usize,
    pub ocr: bool,
    pub section: usize,
    pub range: std::ops::Range<usize>,
    pub count: usize,
    pub label: String,
    pub snippet: String,
    pub emphasis: std::ops::Range<usize>,
}
// Rows group matches from the same printed line or paragraph. Keyboard find
// still visits individual occurrences, with constant storage per result row.
pub fn step(
    hits: &[Hit],
    current: Option<(usize, usize)>,
    forward: bool,
) -> Option<(usize, usize)> {
    if hits.is_empty() {
        return None;
    }
    match current.filter(|(row, _)| *row < hits.len()) {
        Some((row, number)) if forward && number + 1 < hits[row].count => Some((row, number + 1)),
        Some((row, number)) if !forward && number > 0 => Some((row, number - 1)),
        Some((row, _)) if forward => Some(((row + 1) % hits.len(), 0)),
        None if forward => Some((0, 0)),
        previous => {
            let row = (previous.map_or(0, |p| p.0) + hits.len() - 1) % hits.len();
            Some((row, hits[row].count - 1))
        }
    }
}

pub type Hits = Vec<Hit>;

#[derive(Clone, Copy, Debug, Default)]
pub struct MissingText {
    pub count: usize,
    pub first: usize,
    pub last: usize,
}
impl MissingText {
    fn page(&mut self, n: usize) {
        self.first = if self.count == 0 {
            n
        } else {
            self.first.min(n)
        };
        self.last = self.last.max(n);
        self.count += 1;
    }
}

#[derive(Default)]
struct Cancellation {
    cancelled: AtomicBool,
    pdf: Mutex<Option<Child>>,
    paused: Mutex<bool>,
    wake: Condvar,
    scanned: AtomicUsize,
    missing: Mutex<MissingText>,
}

impl Cancellation {
    fn pause(&self, paused: bool) {
        let mut current = self.paused.lock().unwrap();
        if *current != paused {
            *current = paused;
            if !paused {
                self.wake.notify_all();
            }
        }
    }

    fn active(&self) -> bool {
        let guard = self.paused.lock().unwrap();
        let _guard = self
            .wake
            .wait_while(guard, |paused| {
                *paused && !self.cancelled.load(Ordering::Acquire)
            })
            .unwrap();
        !self.cancelled.load(Ordering::Acquire)
    }
}

pub enum Source {
    Epub(Arc<Epub>),
    Pdf(Option<Arc<Mutex<reader_pdf::Document>>>, OcrPages),
}

fn cached_text(
    cache: Option<&SearchCache>,
    section: usize,
    extract: impl FnOnce() -> Result<Arc<str>>,
) -> Result<Arc<str>> {
    match cache {
        Some(cache) => cache.text(section, extract),
        None => extract(),
    }
}

impl Source {
    pub fn from_reader(reader: &crate::Reader) -> Option<Self> {
        match &reader.doc {
            crate::Document::Epub(book) => Some(Self::Epub(book.clone())),
            crate::Document::Pdf(pdf) => Some(Self::Pdf(
                pdf.engine.clone(),
                reader.extract.ocr_pages.clone(),
            )),
            crate::Document::Comic(_) => None,
        }
    }

    pub fn section_text(
        &self,
        path: &Path,
        section: usize,
        cache: Option<&SearchCache>,
    ) -> Result<Arc<str>> {
        match self {
            Self::Epub(book) => cached_text(cache, section, || book.search_text(section)),
            Self::Pdf(Some(engine), ocr) => {
                let text = cached_text(cache, section, || {
                    engine
                        .lock()
                        .map_err(|e| e.to_string())?
                        .search_text(section)
                })?;
                Ok(ocr.text(section, text))
            }
            Self::Pdf(None, _) => poppler_page(path, section),
        }
    }
}

/// Absolute physical pages or spine chapters. Wrap once inside the chosen range.
#[derive(Clone, Debug)]
pub struct SearchOrder {
    pub current: usize,
    pub range: std::ops::Range<usize>,
}
impl SearchOrder {
    fn ranges(&self, count: usize) -> [std::ops::Range<usize>; 2] {
        let end = self.range.end.min(count);
        let start = self.range.start.min(end);
        let pivot = if (start..end).contains(&self.current) {
            self.current
        } else {
            start
        };
        [pivot..end, start..pivot]
    }
    fn sections(&self, count: usize) -> impl Iterator<Item = usize> {
        self.ranges(count).into_iter().flatten()
    }
}

pub struct Search {
    pub results: mpsc::Receiver<Result<Hits>>,
    cancellation: Arc<Cancellation>,
}

impl Drop for Search {
    fn drop(&mut self) {
        self.cancellation.cancelled.store(true, Ordering::Release);
        self.cancellation.pause(false);
        if let Some(child) = self.cancellation.pdf.lock().unwrap().as_mut() {
            let _ = child.kill();
        }
    }
}

impl Search {
    pub fn pause(&self, paused: bool) {
        self.cancellation.pause(paused);
    }
    pub fn missing_text(&self) -> MissingText {
        *self.cancellation.missing.lock().unwrap()
    }
    pub fn scanned(&self) -> usize {
        self.cancellation.scanned.load(Ordering::Relaxed)
    }

    pub fn start(
        path: PathBuf,
        cache: Option<SearchCache>,
        source: Source,
        order: SearchOrder,
        pattern: SearchQuery,
        ctx: egui::Context,
    ) -> Self {
        let (send, results) = mpsc::sync_channel(16);
        let cancellation = Arc::new(Cancellation::default());
        let task = Arc::clone(&cancellation);
        std::thread::spawn(move || {
            let emit = |hits: Result<Hits>| {
                if !task.active() {
                    return false;
                }
                task.scanned.fetch_add(1, Ordering::Relaxed);
                if hits.as_ref().is_ok_and(Vec::is_empty) {
                    return true;
                }
                let delivered = send.send(hits).is_ok();
                ctx.request_repaint();
                delivered
            };
            let result = match source {
                Source::Pdf(Some(engine), ocr) => search_native_pdf(
                    &engine,
                    &ocr,
                    cache.as_ref(),
                    &order,
                    &pattern,
                    &task.missing,
                    &emit,
                ),
                Source::Pdf(None, _) => {
                    let mut neighbors = Neighbors::default();
                    order
                        .ranges(order.range.end)
                        .into_iter()
                        .filter(|range| !range.is_empty())
                        .take_while(|_| task.active())
                        .try_for_each(|range| {
                            search_pdf(&path, range, &pattern, &task, &mut neighbors, &emit)
                        })
                }
                Source::Epub(book) => search_epub(&book, cache.as_ref(), &order, &pattern, &emit),
            };
            if let Err(e) = result {
                emit(Err(e));
            }
            drop(send);
            ctx.request_repaint();
        });
        Self {
            results,
            cancellation,
        }
    }
}

fn lines(text: &str, index: usize, label: &str, pattern: &SearchQuery) -> Hits {
    let mut hits: Hits = Vec::new();
    let mut line_end = 0;
    for range in pattern.ranges(text, 0) {
        if range.start < line_end {
            hits.last_mut().unwrap().count += 1;
            continue;
        }
        line_end = text[range.start..]
            .find(['\n', '\r'])
            .map_or(text.len(), |i| range.start + i + 1);
        let (snippet, emphasis) = excerpt(text, range.clone());
        hits.push(Hit {
            next_end: None,
            preceding: 0,
            ocr: false,
            section: index,
            range,
            count: 1,
            label: label.to_owned(),
            snippet,
            emphasis,
        });
    }
    hits
}

struct Section {
    index: usize,
    label: String,
    text: Arc<str>,
    ocr: bool,
}

fn boundary(first: &Section, second: &Section, pattern: &SearchQuery, pdf: bool) -> Option<Hit> {
    if first.index.checked_add(1) != Some(second.index) {
        return None;
    }
    let (a, b) = pattern.across(&first.text, &second.text)?;
    let quote = format!(
        "{} {}",
        first.text[a.clone()].trim_end(),
        second.text[b.clone()].trim_start()
    );
    let (snippet, emphasis) = excerpt(&quote, 0..quote.len());
    let label = if pdf {
        format!("Pages {}–{}", first.index + 1, second.index + 1)
    } else {
        format!("{} – {}", first.label, second.label)
    };
    Some(Hit {
        section: first.index,
        preceding: 0,
        ocr: first.ocr,
        range: a,
        next_end: Some(b.end),
        count: 1,
        label,
        snippet,
        emphasis,
    })
}
#[derive(Default)]
struct Neighbors {
    previous: Option<Section>,
    first: Option<Section>,
}
impl Neighbors {
    fn scan(&mut self, section: Section, pattern: &SearchQuery, pdf: bool) -> Hits {
        let mut hits = Vec::new();
        if let Some(hit) = self
            .previous
            .as_ref()
            .and_then(|prev| boundary(prev, &section, pattern, pdf))
        {
            hits.push(hit);
        }
        let mut current = lines(&section.text, section.index, &section.label, pattern);
        for hit in &mut current {
            hit.ocr = section.ocr;
        }
        hits.append(&mut current);
        if let Some(first) = &self.first {
            if let Some(hit) = boundary(&section, first, pattern, pdf) {
                hits.push(hit);
            }
        } else {
            self.first = Some(Section {
                index: section.index,
                label: section.label.clone(),
                text: section.text.clone(),
                ocr: section.ocr,
            });
        }
        self.previous = Some(section);
        hits
    }
}
fn search_epub(
    book: &Epub,
    cache: Option<&SearchCache>,
    order: &SearchOrder,
    pattern: &SearchQuery,
    emit: &impl Fn(Result<Hits>) -> bool,
) -> Result<()> {
    let mut neighbors = Neighbors::default();
    for index in order.sections(book.chapters.len()) {
        let section = cached_text(cache, index, || book.search_text(index)).map(|text| Section {
            index,
            text,
            label: book.chapters[index].1.clone(),
            ocr: false,
        });
        if !emit(section.map(|s| neighbors.scan(s, pattern, false))) {
            break;
        }
    }
    Ok(())
}
fn search_native_pdf(
    engine: &Mutex<reader_pdf::Document>,
    ocr: &OcrPages,
    cache: Option<&SearchCache>,
    order: &SearchOrder,
    pattern: &SearchQuery,
    missing: &Mutex<MissingText>,
    emit: &impl Fn(Result<Hits>) -> bool,
) -> Result<()> {
    let count = engine.lock().map_err(|e| e.to_string())?.count;
    let mut neighbors = Neighbors::default();
    for index in order.sections(count) {
        let section = cached_text(cache, index, || {
            engine.lock().map_err(|e| e.to_string())?.search_text(index)
        })
        .map(|text| {
            let embedded = !text.trim().is_empty();
            let recognized = ocr.active(index, embedded);
            let mut label = format!("Page {}", index + 1);
            let active = recognized.is_some();
            let text = if let Some(page) = recognized {
                label.push_str(" · OCR");
                Arc::from(page.text.as_str())
            } else {
                if !embedded {
                    missing.lock().unwrap().page(index);
                }
                text
            };
            Section {
                index,
                label,
                text,
                ocr: active,
            }
        });
        if !emit(section.map(|s| neighbors.scan(s, pattern, true))) {
            break;
        }
    }
    Ok(())
}

fn poppler(path: &Path, pages: std::ops::Range<usize>) -> Command {
    let mut cmd = Command::new("pdftotext");
    cmd.args(["-enc", "UTF-8", "-eol", "unix", "-q"])
        .arg("-f")
        .arg((pages.start + 1).to_string())
        .arg("-l")
        .arg(pages.end.to_string())
        .arg(path)
        .arg("-");
    cmd
}

pub fn poppler_page(path: &Path, page: usize) -> Result<Arc<str>> {
    let output = poppler(path, page..page + 1)
        .output()
        .map_err(|e| e.to_string())?;
    if !output.status.success() {
        return Err("Poppler could not extract text from this PDF page.".into());
    }
    Ok(String::from_utf8_lossy(
        output
            .stdout
            .strip_suffix(&[0x0c])
            .unwrap_or(&output.stdout),
    )
    .into_owned()
    .into())
}

fn search_pdf(
    path: &Path,
    pages: std::ops::Range<usize>,
    pattern: &SearchQuery,
    cancellation: &Cancellation,
    neighbors: &mut Neighbors,
    emit: &impl Fn(Result<Hits>) -> bool,
) -> Result<()> {
    // Poppler delimits pages with a form feed, including image-only pages.
    // Read one page at a time so results can be used while extraction continues.
    let mut process = poppler(path, pages.clone())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| {
            format!("Could not start pdftotext. Install Poppler and put it on PATH. {e}")
        })?;
    let mut text = BufReader::new(process.stdout.take().unwrap());
    {
        let mut active = cancellation.pdf.lock().unwrap();
        if cancellation.cancelled.load(Ordering::Acquire) {
            let _ = process.kill();
            let _ = process.wait();
            return Ok(());
        }
        *active = Some(process);
    }
    let mut bytes = Vec::new();
    let mut index = pages.start;
    let read = loop {
        bytes.clear();
        match text.read_until(0x0c, &mut bytes) {
            Ok(0) => break Ok(()),
            Ok(_) => {
                let page = bytes.strip_suffix(&[0x0c]).unwrap_or(&bytes);
                let found = neighbors.scan(
                    Section {
                        index,
                        label: format!("Page {}", index + 1),
                        text: Arc::from(String::from_utf8_lossy(page).as_ref()),
                        ocr: false,
                    },
                    pattern,
                    true,
                );
                if !emit(Ok(found)) {
                    break Ok(());
                }
                index += 1;
            }
            Err(e) => break Err(e.to_string()),
        }
    };
    drop(text);
    let mut child = cancellation.pdf.lock().unwrap().take().unwrap();
    if read.is_err() || cancellation.cancelled.load(Ordering::Acquire) {
        let _ = child.kill();
    }
    let status = child.wait().map_err(|e| e.to_string())?;
    read?;
    if !status.success() && !cancellation.cancelled.load(Ordering::Acquire) {
        return Err("Poppler could not extract text from this PDF.".into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    #[ignore = "requires pdftotext on PATH"]
    fn poppler_search_returns_physical_locations_inside_scoped_range() {
        let search = Search::start(
            PathBuf::from("tests/fixtures/atlas.pdf"),
            None,
            Source::Pdf(None, Default::default()),
            SearchOrder {
                current: 2,
                range: 1..3,
            },
            SearchQuery::new(r"Nordlicht|Comet|Atlas", true).unwrap(),
            Default::default(),
        );
        let positions: Vec<_> = search
            .results
            .iter()
            .flat_map(|b| b.unwrap())
            .map(|hit| hit.section)
            .collect();
        assert_eq!(positions, [2, 2, 1]);
        assert_eq!(search.scanned(), 2);
    }

    #[test]
    #[ignore = "requires packaged PDFium and local English and German Tesseract data"]
    fn find_on_scanned_and_embedded_pages() {
        let path = PathBuf::from("tests/fixtures/mixed-scan.pdf");
        let lib = Path::new("target/release")
            .join(reader_pdf::desktop_library().unwrap().file_name().unwrap());
        let doc =
            reader_pdf::Document::from_file(std::fs::File::open(&path).unwrap(), &lib).unwrap();
        assert!(doc.text(0).unwrap().trim().is_empty());
        let png = doc.page_png(0).unwrap();
        let english = crate::metadata_report::recognize(&png, Some("eng"), "3").unwrap();
        assert!(english.contains("The garden is green"), "{english}");
        let german =
            crate::extract::ocr::recognize(&Default::default(), &png, "deu", &Default::default())
                .unwrap();
        assert!(german.text.contains("zwölf große Bäume"), "{}", german.text);
        let ocr = OcrPages::default();
        ocr.put(0, german);
        let source = Source::Pdf(Some(Arc::new(Mutex::new(doc))), ocr);
        let search = Search::start(
            path,
            None,
            source,
            SearchOrder {
                current: 0,
                range: 0..2,
            },
            SearchQuery::new("Garten", false).unwrap(),
            Default::default(),
        );
        let hits: Vec<_> = search
            .results
            .iter()
            .flat_map(|r| r.unwrap())
            .map(|h| (h.section, h.ocr))
            .collect();
        assert_eq!(hits, [(0, true), (1, false)]);
    }

    #[test]
    #[ignore = "set RUSTREADER_SEARCH_BOOK and RUSTREADER_SEARCH_TERM to benchmark a local EPUB or PDF"]
    fn reopened_search_timings() {
        let path = PathBuf::from(std::env::var_os("RUSTREADER_SEARCH_BOOK").unwrap())
            .canonicalize()
            .unwrap();
        let term = std::env::var("RUSTREADER_SEARCH_TERM").unwrap();
        let query = SearchQuery::new(&term, false).unwrap();
        let dir = tempfile::tempdir().unwrap();
        let mut counts = Vec::new();
        for run in ["cold", "reopened"] {
            let cache = SearchCache::open(&path, dir.path()).unwrap();
            let source = if path.extension().unwrap().eq_ignore_ascii_case("pdf") {
                let lib = Path::new("target/release")
                    .join(reader_pdf::desktop_library().unwrap().file_name().unwrap());
                Source::Pdf(
                    Some(Arc::new(Mutex::new(
                        reader_pdf::Document::from_file(std::fs::File::open(&path).unwrap(), &lib)
                            .unwrap(),
                    ))),
                    Default::default(),
                )
            } else {
                Source::Epub(Arc::new(Epub::open(&path).unwrap()))
            };
            let now = std::time::Instant::now();
            let search = Search::start(
                path.clone(),
                Some(cache),
                source,
                SearchOrder {
                    current: 0,
                    range: 0..usize::MAX,
                },
                query.clone(),
                Default::default(),
            );
            let mut first = None;
            let mut count = 0;
            for batch in search.results.iter() {
                let hits = batch.unwrap();
                first.get_or_insert_with(|| now.elapsed());
                count += hits.iter().map(|h| h.count).sum::<usize>();
            }
            println!(
                "{run}: first hit {:?}, full search {:?}, {count} hits",
                first.unwrap(),
                now.elapsed()
            );
            counts.push(count);
        }
        assert_eq!(counts[0], counts[1]);
    }

    #[test]
    fn adjacent_results_obey_scope_and_keep_the_original_text_layer() {
        let pages = ["life cycle", "life cycle. life cycle. life", "cycle"];
        let query = SearchQuery::new("life cycle", false).unwrap();
        let scan = |range| {
            let order = SearchOrder { current: 2, range };
            let mut neighbors = Neighbors::default();
            let mut hits = Vec::new();
            for index in order.sections(pages.len()) {
                hits.extend(neighbors.scan(
                    Section {
                        index,
                        label: format!("Page {}", index + 1),
                        text: pages[index].into(),
                        ocr: index == 1,
                    },
                    &query,
                    true,
                ));
            }
            hits
        };
        let scoped = scan(1..2);
        assert_eq!(scoped.len(), 1);
        assert_eq!(scoped[0].count, 2);
        let full = scan(0..3);
        assert_eq!(full.iter().map(|h| h.count).sum::<usize>(), 4);
        let boundary = full.iter().find(|h| h.next_end.is_some()).unwrap();
        assert_eq!(boundary.label, "Pages 2–3");
        assert!(boundary.ocr);
        assert_eq!(&pages[1][boundary.range.clone()], "life");
        assert_eq!(&pages[2][..boundary.next_end.unwrap()], "cycle");
    }

    #[test]
    fn search_visits_the_open_section_first_and_wraps_once() {
        let order = |current, range: std::ops::Range<usize>, count| {
            SearchOrder { current, range }
                .sections(count)
                .collect::<Vec<_>>()
        };
        assert_eq!(order(2, 0..5, 5), [2, 3, 4, 0, 1]);
        assert_eq!(order(3, 1..5, 5), [3, 4, 1, 2]);
        assert_eq!(order(17, 1..4, 3), [1, 2]);
        assert_eq!(order(17, 0..1, 1), [0]);
        assert!(order(0, 0..0, 0).is_empty());
    }
    #[test]
    fn next_and_previous_visit_repeated_words_in_one_line_and_wrap() {
        let term = SearchQuery::new("grün", false).unwrap();
        let text = "Grün, grün und GRÜN.\nWieder grün.";
        let hits = lines(text, 0, "One", &term);
        let mut selected = None;
        for expected in [(0, 0), (0, 1), (0, 2), (1, 0), (0, 0)] {
            selected = step(&hits, selected, true);
            assert_eq!(selected, Some(expected));
            let (row, number) = expected;
            assert_eq!(
                text[term
                    .occurrence(text, hits[row].range.clone(), number)
                    .unwrap()]
                .to_lowercase(),
                "grün"
            );
        }
        assert_eq!(step(&hits, selected, false), Some((1, 0)));
    }
    #[test]
    fn search_offsets_address_utf8_text_and_preserve_page_numbers() {
        let text = "Frühling\nGroße Bäume blühen.\n";
        let hits = lines(
            text,
            19,
            "Page 20",
            &SearchQuery::new("bäume", false).unwrap(),
        );
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].section, 19);
        assert!(text[hits[0].range.start..].starts_with("Bäume"));
        assert!(hits[0].label.starts_with("Page 20"));
    }
}
