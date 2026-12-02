use eframe::egui;
use reader_core::{Epub, Result};
use regex::Regex;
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
    pub occurrence: usize,
    pub label: String,
}
pub type Hits = Vec<Hit>;

#[derive(Default)]
struct Cancellation {
    cancelled: AtomicBool,
    pdf: Mutex<Option<Child>>,
}

pub enum Source {
    Epub,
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
    pub fn start(path: PathBuf, source: Source, pattern: Regex, ctx: egui::Context) -> Self {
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
                Source::Pdf(Some(engine)) => search_native_pdf(&engine, &pattern, &emit),
                Source::Pdf(None) => search_pdf(&path, &pattern, &task, &emit),
                Source::Epub => search_epub(&path, &pattern, &emit),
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

fn lines(text: &str, index: usize, label: &str, pattern: &Regex) -> Hits {
    let mut hits = Vec::new();
    let mut start = 0;
    let mut occurrence = 0;
    for line in text.split_inclusive('\n') {
        let mut matches = pattern.find_iter(line);
        if let Some(found) = matches.next() {
            let snippet: String = line[found.start()..].trim_end().chars().take(55).collect();
            hits.push(Hit {
                section: index,
                range: start + found.start()..start + found.end(),
                occurrence,
                label: format!("{label} · {snippet}"),
            });
            occurrence += 1 + matches.count();
        }
        start += line.len();
    }
    hits
}

fn search_epub(path: &Path, pattern: &Regex, emit: &impl Fn(Result<Hits>) -> bool) -> Result<()> {
    let mut book = Epub::open(path)?;
    for index in 0..book.chapters.len() {
        let hits = book
            .chapter(index)
            .map(|chapter| lines(&chapter.text, index, &book.chapters[index].1, pattern));
        if !emit(hits) {
            break;
        }
    }
    Ok(())
}

fn search_native_pdf(
    engine: &Mutex<reader_pdf::Document>,
    pattern: &Regex,
    emit: &impl Fn(Result<Hits>) -> bool,
) -> Result<()> {
    let count = engine.lock().map_err(|e| e.to_string())?.count;
    for index in 0..count {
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
    pattern: &Regex,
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
    fn search_offsets_address_utf8_text_and_preserve_page_numbers() {
        let text = "Frühling\nGroße Bäume blühen.\n";
        let hits = lines(text, 19, "Page 20", &Regex::new("(?i)bäume").unwrap());
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].section, 19);
        assert!(text[hits[0].range.start..].starts_with("Bäume"));
        assert!(hits[0].label.starts_with("Page 20"));
    }
}
