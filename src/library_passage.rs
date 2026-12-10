//! Explicit Library passage exchange. Book bytes never leave the device.
use super::{Document, Place, Reader};
use eframe::egui;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::fs::File;
use std::io::{self, Read};
use std::path::Path;
use std::sync::{
    atomic::{AtomicBool, Ordering},
    mpsc, Arc,
};
type Result<T> = std::result::Result<T, String>;
#[derive(Clone, Serialize, Deserialize, PartialEq, Debug)]
struct Edition {
    file: String,
    revision: String,
    sha256: String,
    binding: String,
    bytes: u64,
}
#[derive(Clone, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
enum Point {
    Page {
        page: usize,
    },
    Epub {
        section: usize,
        resource: String,
        quote: String,
    },
}
#[derive(Serialize, Deserialize)]
struct Passage {
    protocol: String,
    version: u8,
    edition: Edition,
    point: Point,
}

fn digest(v: &str) -> bool {
    v.len() == 64
        && v.bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}
fn read<T: serde::de::DeserializeOwned>(p: &Path) -> Result<T> {
    let mut buffer = Vec::new();
    File::open(p)
        .and_then(|f| f.take(8193).read_to_end(&mut buffer))
        .map_err(|e| e.to_string())?;
    if buffer.len() > 8192 {
        return Err("Reading place file exceeds 8 KiB.".into());
    }
    serde_json::from_slice(&buffer).map_err(|_| "Invalid reading place file.".into())
}
fn write<T: Serialize>(path: &Path, data: &T) -> Result<()> {
    let mut f = tempfile::NamedTempFile::new_in(path.parent().ok_or("Missing destination folder")?)
        .map_err(|e| e.to_string())?;
    serde_json::to_writer(&mut f, data).map_err(|e| e.to_string())?;
    f.persist(path).map_err(|e| e.to_string())?;
    Ok(())
}
fn clean(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}
fn offset_of(text: &str, quote: &str) -> Result<usize> {
    if quote.is_empty() || quote.chars().count() > 96 || clean(quote) != quote {
        return Err("Unsupported excerpt.".into());
    }
    // Normalize whitespace and retain byte offsets in the original UTF-8 string.
    let mut normalized = String::new();
    let mut offsets = Vec::new();
    let mut space = false;
    for (i, c) in text.char_indices() {
        if c.is_whitespace() {
            if !space {
                normalized.push(' ');
                offsets.push(i)
            }
            space = true;
        } else {
            space = false;
            normalized.push(c);
            offsets.extend(std::iter::repeat_n(i, c.len_utf8()));
        }
    }
    let i = normalized
        .find(quote)
        .ok_or("Passage absent in this edition.")?;
    let after = i + normalized[i..].chars().next().unwrap().len_utf8();
    if normalized[after..].contains(quote) {
        return Err("This passage occurs more than once.".into());
    }
    Ok(offsets[i])
}
fn resource(path: &str) -> String {
    format!("{:x}", Sha256::digest(path.as_bytes()))
}
pub(super) struct Job {
    rx: mpsc::Receiver<Result<Option<Passage>>>,
    cancel: Arc<AtomicBool>,
}
impl Drop for Job {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Relaxed)
    }
}

impl Reader {
    fn portable_point(&self) -> Result<Point> {
        match self.place() {
            Place::Page(n) => Ok(Point::Page { page: n + 1 }),
            Place::Passage {
                spine,
                offset,
                figure,
            } => {
                if figure.is_some() {
                    return Err("An illustration alone has no text anchor.".into());
                }
                let text = self
                    .chapter
                    .text
                    .get(offset..)
                    .ok_or("Invalid text offset")?;
                let snippet: String = text.chars().take(512).collect();
                let line = clean(snippet.trim_start().lines().next().unwrap_or(""))
                    .chars()
                    .take(96)
                    .collect::<String>()
                    .trim_end()
                    .to_owned();
                let quote = if offset_of(&self.chapter.text, &line).is_ok() {
                    line
                } else {
                    clean(&snippet)
                        .chars()
                        .take(96)
                        .collect::<String>()
                        .trim_end()
                        .to_owned()
                };
                offset_of(&self.chapter.text, &quote)?;
                Ok(Point::Epub {
                    section: self.pos.chapter,
                    resource: resource(&spine),
                    quote,
                })
            }
        }
    }
    fn portable_place(&self, point: &Point) -> Result<Place> {
        match (&self.doc, point) {
            (
                Document::Epub(e),
                Point::Epub {
                    section,
                    resource: id,
                    quote,
                },
            ) => {
                let (spine, _) = e.chapters.get(*section).ok_or("Missing chapter.")?;
                if &resource(spine) != id {
                    return Err("The chapter identity differs.".into());
                }
                let c = e.chapter(*section)?;
                Ok(Place::Passage {
                    spine: spine.clone(),
                    offset: offset_of(&c.text, quote)?,
                    figure: None,
                })
            }
            (Document::Pdf(_) | Document::Comic(_), Point::Page { page })
                if (1..=self.doc.page_count()).contains(page) =>
            {
                Ok(Place::Page(page - 1))
            }
            _ => Err("Location unsupported for this edition.".into()),
        }
    }
    pub(super) fn exchange_file(&mut self, import: bool, ctx: &egui::Context) -> Result<()> {
        if self.exchange_job.is_some() {
            return Err("An edition check is already running.".into());
        }
        let pairing = self.statefile.with_extension("library-edition.json");
        let (passage, output) = if import {
            let Some(name) = tinyfiledialogs::open_file_dialog(
                "Import Library reading place",
                "",
                Some((&["*.json"], "Library reading place")),
            ) else {
                return Ok(());
            };
            let p: Passage = read(Path::new(&name))?;
            if pairing.exists() && read::<Edition>(&pairing)? != p.edition {
                return Err("Different Library file or edition. Remove the pairing before linking another file.".into());
            }
            (p, None)
        } else {
            let edition = read(&pairing)
                .map_err(|_| "First import a reading place from this book in Library.")?;
            let point = self.portable_point()?;
            let Some(name) = tinyfiledialogs::save_file_dialog(
                "Save Library reading place",
                "reading-place.json",
            ) else {
                return Ok(());
            };
            let path = std::path::PathBuf::from(name);
            if path.extension().is_none_or(|e| e != "json")
                || path.canonicalize().ok().as_ref() == Some(&self.path)
            {
                return Err("Choose a separate .json destination.".into());
            }
            (
                Passage {
                    protocol: "library-passage".into(),
                    version: 1,
                    edition,
                    point,
                },
                Some(path),
            )
        };
        let e = &passage.edition;
        if passage.protocol != "library-passage"
            || passage.version != 1
            || !digest(&e.sha256)
            || !digest(&e.revision)
            || !digest(&e.binding)
            || e.file.parse::<u64>().unwrap_or(0) == 0
            || !(1..=2147483648).contains(&e.bytes)
        {
            return Err("Unsupported Library edition or protocol.".into());
        }
        let mut file = File::open(&self.path).map_err(|e| e.to_string())?;
        if !self
            .recent
            .as_ref()
            .is_some_and(|r| r.identifies(crate::file_state::identity(&file).ok().as_deref()))
        {
            return Err("The open book has changed. Reopen it first.".into());
        }
        let cancel = Arc::new(AtomicBool::new(false));
        let stop = cancel.clone();
        let (tx, rx) = mpsc::channel();
        let context = ctx.clone();
        std::thread::spawn(move || {
            let check = || -> Result<Option<Passage>> {
                let meta = file.metadata().map_err(|e| e.to_string())?;
                if meta.len() != passage.edition.bytes {
                    return Err("The local file has a different size.".into());
                }
                let (bytes, hash) = reader_cloud::transfer(&mut file, &mut io::sink(), |_| {
                    !stop.load(Ordering::Relaxed)
                })?;
                if bytes != meta.len()
                    || hash != passage.edition.sha256
                    || file.metadata().and_then(|m| m.modified()).ok() != meta.modified().ok()
                {
                    return Err("The local file differs from the Library edition.".into());
                }
                if let Some(path) = output {
                    write(&path, &passage)?;
                    Ok(None)
                } else {
                    Ok(Some(passage))
                }
            };
            let _ = tx.send(check());
            context.request_repaint();
        });
        self.exchange_job = Some(Job { rx, cancel });
        self.warning = "Verifying the selected edition…".into();
        Ok(())
    }
    pub(super) fn poll_exchange(&mut self, ctx: &egui::Context) {
        let Some(job) = &self.exchange_job else {
            return;
        };
        let result = match job.rx.try_recv() {
            Ok(r) => r,
            Err(mpsc::TryRecvError::Empty) => return,
            Err(_) => Err("Edition check interrupted.".into()),
        };
        self.exchange_job = None;
        self.warning = match result {
            Ok(Some(p)) => match self.portable_place(&p.point).and_then(|place| {
                write(
                    &self.statefile.with_extension("library-edition.json"),
                    &p.edition,
                )?;
                self.jump(&place, Vec::new(), ctx);
                Ok(())
            }) {
                Ok(()) => "Opened the verified Library passage.".into(),
                Err(e) => e,
            },
            Ok(None) => "Reading place exported.".into(),
            Err(e) => e,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    /// Generate a return passage for the paired project's disposable browser test.
    #[test]
    #[ignore = "requires an explicitly exported synthetic Library reading place"]
    fn library_browser_round_trip() {
        let input = std::env::var("LIBRARY_READER_FIXTURE").expect("synthetic EPUB or PDF");
        let exchange = std::env::var("LIBRARY_PASSAGE_FIXTURE").expect("browser reading place");
        let output = std::env::var("LIBRARY_PASSAGE_RETURN").expect("return JSON path");
        let token: Passage = read(Path::new(&exchange)).unwrap();
        let mut f = File::open(&input).unwrap();
        let (size, digest) = reader_cloud::transfer(&mut f, &mut io::sink(), |_| true).unwrap();
        assert_eq!(
            (size, digest),
            (token.edition.bytes, token.edition.sha256.clone())
        );
        let mut book = Reader::open(Path::new(&input)).unwrap();
        let place = book.portable_place(&token.point).unwrap();
        let ctx = egui::Context::default();
        book.jump(&place, Vec::new(), &ctx);
        match &book.doc {
            Document::Epub(e) => {
                let chapter = e.chapters.len() - 1;
                let id = e.chapters[chapter].0.clone();
                book.pos.font = 32.;
                book.jump(
                    &Place::Passage {
                        spine: id,
                        offset: 0,
                        figure: None,
                    },
                    Vec::new(),
                    &ctx,
                );
            }
            _ => book.jump(&Place::Page(book.doc.page_count() - 1), Vec::new(), &ctx),
        }
        let point = book.portable_point().unwrap();
        write(Path::new(&output), &Passage { point, ..token }).unwrap();
    }
    #[test]
    fn matches_utf8_and_reflow() {
        assert_eq!(offset_of("📚\n  Grüße\tfür alle.", "Grüße für"), Ok(7))
    }
    #[test]
    fn rejects_ambiguous() {
        assert!(offset_of("aaa", "aa").is_err());
        assert!(offset_of("a b\na\tb", "a b").is_err())
    }
}
