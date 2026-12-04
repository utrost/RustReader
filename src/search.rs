use eframe::egui;
use reader_core::search::{excerpt, SearchQuery};
use reader_core::{Epub, Result};
use std::{
    io::{BufRead, BufReader},
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc, Arc, Mutex,
    },
};

pub struct Hit {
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

#[derive(Default)]
struct Cancellation {
    cancelled: AtomicBool,
    pdf: Mutex<Option<Child>>,
}

pub enum Source {
    Epub(Arc<Epub>),
    Pdf(Option<Arc<Mutex<reader_pdf::Document>>>),
}

pub struct Search {
    pub results: mpsc::Receiver<Result<Hits>>,
    cancellation: Arc<Cancellation>,
}

impl Drop for Search {
    fn drop(&mut self) {
        self.cancellation.cancelled.store(true, Ordering::Release);
        if let Some(child) = self.cancellation.pdf.lock().unwrap().as_mut() {
            let _ = child.kill();
        }
    }
}

impl Search {
    pub fn start(
        path: PathBuf,
        source: Source,
        start: usize,
        pattern: SearchQuery,
        ctx: egui::Context,
    ) -> Self {
        let (send, results) = mpsc::channel();
        let cancellation = Arc::new(Cancellation::default());
        let task = Arc::clone(&cancellation);
        std::thread::spawn(move || {
            let emit = |hits: Result<Hits>| {
                if task.cancelled.load(Ordering::Acquire) {
                    return false;
                }
                if hits.as_ref().is_ok_and(Vec::is_empty) {
                    return true;
                }
                let delivered = send.send(hits).is_ok();
                ctx.request_repaint();
                delivered
            };
            let result = match source {
                Source::Pdf(Some(engine)) => search_native_pdf(&engine, start, &pattern, &emit),
                Source::Pdf(None) => search_pdf(&path, &pattern, &task, &emit),
                Source::Epub(book) => search_epub(&book, start, &pattern, &emit),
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

fn reading_order(start: usize, count: usize) -> impl Iterator<Item = usize> {
    let first = start.min(count.saturating_sub(1));
    (first..count).chain(0..first)
}

fn search_epub(
    book: &Epub,
    start: usize,
    pattern: &SearchQuery,
    emit: &impl Fn(Result<Hits>) -> bool,
) -> Result<()> {
    for index in reading_order(start, book.chapters.len()) {
        let hits = book
            .search_text(index)
            .map(|chapter| lines(&chapter, index, &book.chapters[index].1, pattern));
        if !emit(hits) {
            break;
        }
    }
    Ok(())
}

fn search_native_pdf(
    engine: &Mutex<reader_pdf::Document>,
    start: usize,
    pattern: &SearchQuery,
    emit: &impl Fn(Result<Hits>) -> bool,
) -> Result<()> {
    let count = engine.lock().map_err(|e| e.to_string())?.count;
    for index in reading_order(start, count) {
        let text = engine.lock().map_err(|e| e.to_string())?.search_text(index);
        let hits = text.map(|s| lines(&s, index, &format!("Page {}", index + 1), pattern));
        if !emit(hits) {
            break;
        }
    }
    Ok(())
}

fn search_pdf(
    path: &Path,
    pattern: &SearchQuery,
    cancellation: &Cancellation,
    emit: &impl Fn(Result<Hits>) -> bool,
) -> Result<()> {
    // Poppler delimits pages with a form feed, including image-only pages.
    // Read one page at a time so results can be used while extraction continues.
    let mut process = Command::new("pdftotext")
        .args(["-enc", "UTF-8", "-eol", "unix", "-q"])
        .arg(path)
        .arg("-")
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
    let mut index = 0;
    let read = loop {
        bytes.clear();
        match text.read_until(0x0c, &mut bytes) {
            Ok(0) => break Ok(()),
            Ok(_) => {
                let page = bytes.strip_suffix(&[0x0c]).unwrap_or(&bytes);
                let found = lines(
                    &String::from_utf8_lossy(page),
                    index,
                    &format!("Page {}", index + 1),
                    pattern,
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
    fn search_visits_the_open_section_first_and_wraps_once() {
        assert_eq!(reading_order(2, 5).collect::<Vec<_>>(), [2, 3, 4, 0, 1]);
        assert_eq!(reading_order(17, 1).collect::<Vec<_>>(), [0]);
        assert_eq!(reading_order(0, 0).count(), 0);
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
