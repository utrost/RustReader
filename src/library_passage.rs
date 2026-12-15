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
#[derive(Clone, Serialize, Deserialize, PartialEq)]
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
impl Point {
    fn label(&self) -> String {
        match self { Self::Page{page}=>format!("page {page}"), Self::Epub{section,quote,..}=>format!("section {} · {quote}",section+1) }
    }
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
fn excerpt_at(chapter: &str, offset: usize) -> Result<String> {
    let text = chapter.get(offset..).ok_or("Invalid text offset")?;
    let snippet: String = text.chars().take(512).collect();
    let line = clean(snippet.trim_start().lines().next().unwrap_or(""))
        .chars()
        .take(96)
        .collect::<String>()
        .trim_end()
        .to_owned();
    let quote = if offset_of(chapter, &line).is_ok() {
        line
    } else {
        clean(&snippet)
            .chars()
            .take(96)
            .collect::<String>()
            .trim_end()
            .to_owned()
    };
    offset_of(chapter, &quote)?;
    Ok(quote)
}

struct Outcome {
    note: Option<super::linked_note::Dialog>,
    imported: Option<Passage>,
    cursor: Option<(std::path::PathBuf, (String, String))>,
}

pub(super) struct Job {
    rx: mpsc::Receiver<Result<Outcome>>,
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
                let quote = excerpt_at(&self.chapter.text, offset)?;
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
    fn exchange_work(
        &mut self,
        edition: &Edition,
        ctx: &egui::Context,
        action: impl FnOnce() -> Result<Outcome> + Send + 'static,
    ) -> Result<()> {
        let expected = edition.clone();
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
            let check = || {
                let meta = file.metadata().map_err(|e| e.to_string())?;
                if meta.len() != expected.bytes {
                    return Err("The local file has a different size.".into());
                }
                let (size, digest) = reader_cloud::transfer(&mut file, &mut io::sink(), |_| {
                    !stop.load(Ordering::Relaxed)
                })?;
                if size != meta.len()
                    || digest != expected.sha256
                    || file.metadata().and_then(|v| v.modified()).ok() != meta.modified().ok()
                {
                    return Err("The local file differs from the Library edition.".into());
                }
                if stop.load(Ordering::Relaxed) {
                    return Err("Cancelled.".into());
                }
                action()
            };
            let _ = tx.send(check());
            context.request_repaint();
        });
        self.exchange_job = Some(Job { rx, cancel });
        self.warning = "Verifying the selected edition…".into();
        Ok(())
    }

    pub(super) fn start_linked_note(
        &mut self,
        mark: super::Bookmark,
        cloud: &super::cloud::Browser,
        ctx: &egui::Context,
    ) -> Result<()> {
        if self.exchange_job.is_some() || self.linked_note.is_some() {
            return Err("Finish the current Library action first.".into());
        }
        if mark.quote.trim().is_empty() || mark.quote.len() > 24000 {
            return Err("Select a quotation of up to 24,000 UTF-8 bytes.".into());
        }
        let edition: Edition = read(&self.statefile.with_extension("library-edition.json"))
            .map_err(|_| "First import a reading place from this book in Library.")?;
        let account = cloud.passage_account()?;
        let point = match (&self.doc, mark.place) {
            (Document::Pdf(_), Place::Page(n)) => Point::Page { page: n + 1 },
            (Document::Epub(book), Place::Passage { spine, offset, .. }) => {
                let section = book
                    .chapters
                    .iter()
                    .position(|(id, _)| id == &spine)
                    .ok_or("Missing chapter.")?;
                let quote = if section == self.pos.chapter {
                    excerpt_at(&self.chapter.text, offset)?
                } else {
                    excerpt_at(&book.chapter(section)?.text, offset)?
                };
                Point::Epub {
                    section,
                    resource: resource(&spine),
                    quote,
                }
            }
            _ => return Err("Select text in an EPUB or PDF.".into()),
        };
        let passage = Passage {
            protocol: "library-passage".into(),
            version: 1,
            edition: edition.clone(),
            point,
        };
        self.exchange_work(&edition, ctx, move || {
            let note = super::linked_note::Dialog::load(
                account,
                &passage.edition.file,
                &passage.edition.revision,
                serde_json::to_value(&passage).map_err(|e| e.to_string())?,
                mark.quote,
            )?;
            Ok(Outcome {
                note: Some(note),
                imported: None,
                cursor: None,
            })
        })
    }

    pub(super) fn cloud_handoff(&mut self, cloud:&super::cloud::Browser, ctx:&egui::Context, version:&str) -> Result<()> {
        self.sync_place(true,cloud,ctx,Some(version.to_owned()))
    }

    pub(super) fn cloud_place(
        &mut self,
        pull: bool,
        cloud: &super::cloud::Browser,
        ctx: &egui::Context,
    ) -> Result<()> {
        self.sync_place(pull,cloud,ctx,None)
    }

    fn sync_place(&mut self,pull:bool,cloud:&super::cloud::Browser,ctx:&egui::Context,expected:Option<String>) -> Result<()> {
        if self.exchange_job.is_some() {
            return Err("A reading-place operation is already running.".into());
        }
        let edition: Edition = read(&self.statefile.with_extension("library-edition.json"))
            .map_err(|_| "First import a reading place from this book in Library.")?;
        let cursor = self.statefile.with_extension("library-sync.json");
        let unsent = self.statefile.with_extension("library-unsent.json");
        let account = cloud.passage_account();
        let target = edition.clone();
        let baseline = self.statefile.with_extension("library-last-point.json");
        let local = self.portable_point();
        let publish = if pull {
            None
        } else {
            Some(Passage {
                protocol: "library-passage".into(),
                version: 1,
                edition: edition.clone(),
                point: self.portable_point()?,
            })
        };
        self.exchange_work(&edition, ctx, move || {
            let payload = publish.as_ref().map(|p| {
                let previous = read::<(String, String)>(&cursor)
                    .ok()
                    .filter(|v| v.0 == target.binding)
                    .map(|v| v.1)
                    .unwrap_or_else(|| format!("{:x}", Sha256::digest([])));
                serde_json::json!({"generation":previous,"passage":p}).to_string()
            });
            let request = account.and_then(|client| {
                client.library_passage(&target.file, &target.revision, payload.as_deref())
            });
            let body = match (request, publish.as_ref()) {
                (Err(error), Some(passage)) => {
                    write(&unsent, passage)
                        .map_err(|e| format!("{error} Could not save the unsent place: {e}"))?;
                    return Err(format!(
                        "{error} Your unsent place was saved on this device."
                    ));
                }
                (response, _) => response?,
            };
            let reply: serde_json::Value =
                serde_json::from_str(&body).map_err(|_| "Invalid Library response.")?;
            if reply["protocol"] != "library-passage" || reply["version"] != 1 {
                return Err("Unsupported Library passage protocol.".into());
            }
            let generation = reply["generation"]
                .as_str()
                .filter(|s| digest(s))
                .ok_or("Missing Library generation.")?;
            if expected.as_ref().is_some_and(|v| v!=generation) {
                return Err("The published place changed. Pull the latest place to review it.".into());
            }
            let imported = if pull {
                let value = reply["places"]
                    .as_array()
                    .and_then(|v| v.first())
                    .ok_or("Publish a reading place in Library first.")?;
                let p: Passage = serde_json::from_value(value["passage"].clone())
                    .map_err(|_| "Invalid Library place.")?;
                if p.protocol != "library-passage" || p.version != 1 || p.edition != target {
                    return Err("The paired Library file or revision differs.".into());
                }
                if expected.is_some() {
                    let old=read::<Point>(&baseline).ok();
                    {
                        let local=local.as_ref().map_err(|_| "Cannot compare the current local passage. Use Pull synced place to choose explicitly.")?;
                        if local!=&p.point && old.as_ref()!=Some(local) {
                            write(&unsent,&Passage{protocol:"library-passage".into(),version:1,edition:target.clone(),point:local.clone()})?;
                            return Err(format!("Both devices moved. Here: {}. Library: {}. Pull synced place to use Library, or keep reading here.",local.label(),p.point.label()));
                        }
                    }
                }
                Some(p)
            } else {
                if let Some(sent)=&publish { write(&baseline,&sent.point)?; }
                None
            };
            Ok(Outcome {
                note: None,
                imported,
                cursor: Some((cursor, (target.binding, generation.to_owned()))),
            })
        })
    }

    pub(super) fn restore_unsent(&mut self, ctx: &egui::Context) -> Result<()> {
        let edition: Edition = read(&self.statefile.with_extension("library-edition.json"))?;
        let saved: Passage = read(&self.statefile.with_extension("library-unsent.json"))?;
        if saved.edition != edition || saved.protocol != "library-passage" || saved.version != 1 {
            return Err("The unsent place belongs to a different edition.".into());
        }
        self.exchange_work(&edition, ctx, move || {
            Ok(Outcome {
                note: None,
                imported: Some(saved),
                cursor: None,
            })
        })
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
        let edition = passage.edition.clone();
        self.exchange_work(&edition, ctx, move || {
            if let Some(path) = output {
                write(&path, &passage)?;
                Ok(Outcome {
                    note: None,
                    imported: None,
                    cursor: None,
                })
            } else {
                Ok(Outcome {
                    note: None,
                    imported: Some(passage),
                    cursor: None,
                })
            }
        })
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
        let applied = result.and_then(|outcome| {
            if let Some(dialog) = outcome.note {
                self.linked_note = Some(dialog);
                return Ok("Choose a linked note.");
            }
            let synced = outcome.cursor.is_some();
            let message = if let Some(p) = outcome.imported {
                let place = self.portable_place(&p.point)?;
                write(
                    &self.statefile.with_extension("library-edition.json"),
                    &p.edition,
                )?;
                write(&self.statefile.with_extension("library-last-point.json"),&p.point)?;
                self.jump(&place, Vec::new(), ctx);
                "Opened the verified Library passage."
            } else if synced {
                "Reading place published."
            } else {
                "Reading place exported."
            };
            if let Some((path, cursor)) = outcome.cursor {
                write(&path, &cursor)?;
            }
            Ok(message)
        });
        self.warning = applied.map(str::to_owned).unwrap_or_else(|e| e);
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
    #[ignore = "requires a generated owned book and a registered temporary Library device"]
    fn handoff_round_trip() {
        let env=|name| std::env::var(name).unwrap();
        let server=env("RR_TEST_DAV_SERVER");
        let user=env("RR_TEST_DAV_USER");
        let dav=format!("{server}/remote.php/dav/files/{user}/");
        let account=reader_cloud::Account::new(&dav,&user,&env("RR_TEST_DAV_PASSWORD")).unwrap()
            .with_fixture_certificate(&std::fs::read(env("RR_TEST_DAV_CERT")).unwrap());
        let version=env("RR_TEST_GENERATION");
        let token:Passage=read(Path::new(&env("RR_TEST_PASSAGE"))).unwrap();
        let native=format!("rustreader://{}/f/{}#resume={}",server.trim_start_matches("https://"),token.edition.file,version);
        let entry=account.resolve_link(native.split('#').next().unwrap()).unwrap();
        assert_eq!(entry.file_id.map(|n|n.to_string()),Some(token.edition.file.clone()));
        let mut cloud=super::super::cloud::Browser::connected_fixture(account);
        cloud.file_link(native);
        let mut book=Reader::open(Path::new(&env("RR_TEST_BOOK_FILE"))).unwrap();
        let temp=tempfile::tempdir().unwrap();
        book.statefile=temp.path().join("position.json");
        write(&book.statefile.with_extension("library-edition.json"),&token.edition).unwrap();
        let original=book.portable_point().unwrap();
        write(&book.statefile.with_extension("library-last-point.json"),&original).unwrap();
        let ctx=egui::Context::default();
        let wait=|r:&mut Reader| {
            let start=std::time::Instant::now();
            while r.exchange_job.is_some() {
                r.poll_exchange(&ctx);
                assert!(start.elapsed().as_secs()<40);
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
        };
        book.cloud_handoff(&cloud,&ctx,&"f".repeat(64)).unwrap();
        wait(&mut book);
        assert!(book.warning.contains("published place changed"),"{}",book.warning);
        book.cloud_handoff(&cloud,&ctx,&version).unwrap();
        wait(&mut book);
        assert!(book.warning.contains("Opened the verified Library passage"),"{}",book.warning);
        let earlier=book.portable_place(&original).unwrap();
        book.jump(&earlier,Vec::new(),&ctx);
        book.cloud_place(false,&cloud,&ctx).unwrap();
        wait(&mut book);
        assert!(book.warning.contains("published"),"{}",book.warning);
    }

    #[test]
    #[ignore = "requires a disposable cross-device OPDS and passage fixture"]
    fn device_catalogue_and_passage() {
        let env = |name| std::env::var(name).unwrap();
        let account = reader_cloud::Account::new(
            &env("RR_TEST_DAV_SERVER"),
            &env("RR_TEST_DAV_USER"),
            &env("RR_TEST_DAV_PASSWORD"),
        )
        .unwrap();
        let row = |page: &reader_cloud::Catalogue, title: &str| {
            page.entries
                .iter()
                .find(|row| row.title.contains(title))
                .unwrap()
                .clone()
        };
        let root = account.catalogue("", None).unwrap();
        let lists = account.catalogue(&row(&root, "Lists").href, None).unwrap();
        let list = account
            .catalogue(&row(&lists, &env("RR_TEST_LIST")).href, None)
            .unwrap();
        let matches = account
            .catalogue(list.search.as_ref().unwrap(), Some(&env("RR_TEST_BOOK")))
            .unwrap();
        let book = row(&matches, &env("RR_TEST_BOOK"));
        let local = tempfile::Builder::new().suffix(".epub").tempfile().unwrap();
        let mut file = local.reopen().unwrap();
        let hash = account
            .catalogue_download(&book.href, &mut file, |_| true)
            .unwrap();
        let pairing: Passage = read(Path::new(&env("LIBRARY_PASSAGE_FIXTURE"))).unwrap();
        assert_eq!(hash, pairing.edition.sha256);
        let mut reader = Reader::open(local.path()).unwrap();
        let state = tempfile::tempdir().unwrap();
        reader.statefile = state.path().join("position.json");
        write(
            &reader.statefile.with_extension("library-edition.json"),
            &pairing.edition,
        )
        .unwrap();
        let cloud = super::super::cloud::Browser::connected_fixture(account);
        let ctx = egui::Context::default();
        let wait = |reader: &mut Reader| {
            let start = std::time::Instant::now();
            while reader.exchange_job.is_some() {
                reader.poll_exchange(&ctx);
                assert!(start.elapsed().as_secs() < 60, "{}", reader.warning);
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
        };
        reader.pos.font = 32.;
        reader.cloud_place(true, &cloud, &ctx).unwrap();
        wait(&mut reader);
        assert!(reader.warning.contains("verified"), "{}", reader.warning);
        let Point::Epub { section, quote, .. } = reader.portable_point().unwrap() else {
            panic!("expected EPUB")
        };
        assert_eq!(section, 0);
        assert!(quote.starts_with(&env("RR_TEST_QUOTE")), "{quote}");
        assert_eq!(reader.pos.font, 32.);
        reader
            .cloud_place(false, &super::super::cloud::Browser::default(), &ctx)
            .unwrap();
        wait(&mut reader);
        assert!(
            reader.warning.contains("unsent place was saved"),
            "{}",
            reader.warning
        );
        let Document::Epub(e) = &reader.doc else {
            unreachable!()
        };
        let other = e.chapters.last().unwrap().0.clone();
        reader.jump(
            &Place::Passage {
                spine: other,
                offset: 0,
                figure: None,
            },
            Vec::new(),
            &ctx,
        );
        reader.restore_unsent(&ctx).unwrap();
        wait(&mut reader);
        assert!(reader.warning.contains("verified"), "{}", reader.warning);
        let Point::Epub {
            quote: restored, ..
        } = reader.portable_point().unwrap()
        else {
            unreachable!()
        };
        assert_eq!(restored, quote);
        if std::env::var_os("RR_TEST_PUBLISH_RETURN").is_some() {
            let Document::Epub(e) = &reader.doc else {
                unreachable!()
            };
            let spine = e.chapters.last().unwrap().0.clone();
            reader.jump(
                &Place::Passage {
                    spine,
                    offset: 0,
                    figure: None,
                },
                Vec::new(),
                &ctx,
            );
            reader.cloud_place(false, &cloud, &ctx).unwrap();
            wait(&mut reader);
            assert!(reader.warning.contains("published"), "{}", reader.warning);
        }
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
