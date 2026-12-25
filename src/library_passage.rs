//! Explicit Library passage exchange. Book bytes never leave the device.
use super::{Document, Place, Reader};
use eframe::egui;
use serde::Serialize;
use sha2::{Digest, Sha256};
use std::fs::File;
use std::io::{self, Read};
use std::path::Path;
use std::sync::{
    atomic::{AtomicU8, Ordering},
    mpsc, Arc,
};
type Result<T> = std::result::Result<T, String>;
use reader_core::passage::{
    conflict, digest, excerpt_at, offset_of, resource, Edition, Passage, Point,
};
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
enum Outcome {
    Note(super::linked_note::Dialog),
    Restore(Point),
    Import(Passage, bool),
    Pull(Passage, String),
    Published,
    Exported,
}

pub(super) fn forget_pairing(state: &Path) -> Result<()> {
    let _lock = crate::file_state::lock(state).map_err(|e| e.to_string())?;
    for suffix in [
        "library-edition.json",
        "library-sync.json",
        "library-unsent.json",
        "library-last-point.json",
    ] {
        match std::fs::remove_file(state.with_extension(suffix)) {
            Ok(()) => (),
            Err(e) if e.kind() == io::ErrorKind::NotFound => (),
            Err(e) => return Err(e.to_string()),
        }
    }
    Ok(())
}

pub(super) struct Job {
    rx: mpsc::Receiver<Result<Outcome>>,
    phase: Arc<AtomicU8>,
}
const VERIFYING: u8 = 0;
const STARTED: u8 = 1;
const CANCELLED: u8 = 2;

impl Job {
    fn cancel_verification(&self) -> bool {
        self.phase
            .compare_exchange(VERIFYING, CANCELLED, Ordering::AcqRel, Ordering::Acquire)
            .is_ok()
    }
}
impl Drop for Job {
    fn drop(&mut self) {
        self.cancel_verification();
    }
}

fn lock_pairing(state: &Path, target: &Edition) -> Result<std::fs::File> {
    let lock = crate::file_state::lock(state).map_err(|e| e.to_string())?;
    if &read::<Edition>(&state.with_extension("library-edition.json"))? != target {
        return Err("The Library pairing changed.".into());
    }
    Ok(lock)
}

fn save_unsent(state: &Path, passage: &Passage) -> Result<()> {
    let _lock = lock_pairing(state, &passage.edition)?;
    write(&state.with_extension("library-unsent.json"), passage)
}

fn save_synced(state: &Path, target: &Edition, point: &Point, generation: &str) -> Result<()> {
    let _lock = lock_pairing(state, target)?;
    write(&state.with_extension("library-last-point.json"), point)?;
    write(
        &state.with_extension("library-sync.json"),
        &(&target.binding, generation),
    )
}

impl Reader {
    #[cfg(test)]
    fn exchange_message(&self) -> &str {
        match &self.library_status {
            Some(Ok(message) | Err(message)) => message,
            None => "",
        }
    }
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
        let phase = Arc::new(AtomicU8::new(VERIFYING));
        let stop = phase.clone();
        let (tx, rx) = mpsc::channel();
        let context = ctx.clone();
        std::thread::spawn(move || {
            let check = || {
                let meta = file.metadata().map_err(|e| e.to_string())?;
                if meta.len() != expected.bytes {
                    return Err("The local file has a different size.".into());
                }
                let (size, digest) = reader_cloud::transfer(&mut file, &mut io::sink(), |_| {
                    stop.load(Ordering::Acquire) == VERIFYING
                })?;
                if size != meta.len()
                    || digest != expected.sha256
                    || file.metadata().and_then(|v| v.modified()).ok() != meta.modified().ok()
                {
                    return Err("The local file differs from the Library edition.".into());
                }
                if stop
                    .compare_exchange(VERIFYING, STARTED, Ordering::AcqRel, Ordering::Acquire)
                    .is_err()
                {
                    return Err("Cancelled.".into());
                }
                action()
            };
            let _ = tx.send(check());
            context.request_repaint();
        });
        self.exchange_job = Some(Job { rx, phase });
        self.library_status = Some(Ok("Verifying the selected edition…".into()));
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
            Ok(Outcome::Note(note))
        })
    }

    pub(super) fn cloud_handoff(
        &mut self,
        cloud: &super::cloud::Browser,
        ctx: &egui::Context,
        version: &str,
    ) -> Result<()> {
        self.sync_place(true, cloud, ctx, Some(version.to_owned()))
    }

    pub(super) fn cloud_place(
        &mut self,
        pull: bool,
        cloud: &super::cloud::Browser,
        ctx: &egui::Context,
    ) -> Result<()> {
        self.sync_place(pull, cloud, ctx, None)
    }

    fn sync_place(
        &mut self,
        pull: bool,
        cloud: &super::cloud::Browser,
        ctx: &egui::Context,
        expected: Option<String>,
    ) -> Result<()> {
        if self.exchange_job.is_some() {
            return Err("A reading-place operation is already running.".into());
        }
        let edition: Edition = read(&self.statefile.with_extension("library-edition.json"))
            .map_err(|_| "First import a reading place from this book in Library.")?;
        let cursor = self.statefile.with_extension("library-sync.json");

        let account = cloud.passage_account();
        let target = edition.clone();
        let baseline = self.statefile.with_extension("library-last-point.json");
        let local = expected
            .as_ref()
            .map(|_| self.portable_point())
            .transpose()?;
        let state = self.statefile.clone();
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
                    save_unsent(&state, passage)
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
            if expected.as_ref().is_some_and(|v| v != generation) {
                return Err("The published place changed. Pull the latest place to review it.".into());
            }
            if let Some(published) = publish {
                save_synced(&state, &target, &published.point, generation)?;
                return Ok(Outcome::Published);
            }
            let value = reply["places"]
                .as_array()
                .and_then(|v| v.first())
                .ok_or("Publish a reading place in Library first.")?;
            let incoming: Passage = serde_json::from_value(value["passage"].clone())
                .map_err(|_| "Invalid Library place.")?;
            if incoming.protocol != "library-passage" || incoming.version != 1 || incoming.edition != target {
                return Err("The paired Library file or revision differs.".into());
            }
            if let Some(point) = local {
                let previous = read::<Point>(&baseline).ok();
                if conflict(&point, previous.as_ref(), &incoming.point) {
                    let message = format!(
                        "Both devices moved. Here: {}. Library: {}. Pull synced place to use Library, or keep reading here.",
                        point.label(), incoming.point.label()
                    );
                    save_unsent(&state, &Passage { point, ..incoming })?;
                    return Err(message);
                }
            }
            Ok(Outcome::Pull(incoming, generation.to_owned()))
        })
    }

    pub(super) fn restore_unsent(&mut self, ctx: &egui::Context) -> Result<()> {
        let edition: Edition = read(&self.statefile.with_extension("library-edition.json"))?;
        let saved: Passage = read(&self.statefile.with_extension("library-unsent.json"))?;
        if saved.edition != edition || saved.protocol != "library-passage" || saved.version != 1 {
            return Err("The unsent place belongs to a different edition.".into());
        }
        self.exchange_work(&edition, ctx, move || Ok(Outcome::Restore(saved.point)))
    }

    pub(super) fn exchange_file(&mut self, import: bool, ctx: &egui::Context) -> Result<()> {
        if self.exchange_job.is_some() {
            return Err("An edition check is already running.".into());
        }
        let pairing = self.statefile.with_extension("library-edition.json");
        let already_paired = pairing.exists();
        let (passage, output) = if import {
            let Some(name) = tinyfiledialogs::open_file_dialog(
                "Import Library reading place",
                "",
                Some((&["*.json"], "Library reading place")),
            ) else {
                return Ok(());
            };
            let p: Passage = read(Path::new(&name))?;
            if already_paired && read::<Edition>(&pairing)? != p.edition {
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
        passage.edition.validate()?;
        if passage.protocol != "library-passage" || passage.version != 1 {
            return Err("Unsupported Library passage protocol.".into());
        }
        let edition = passage.edition.clone();
        self.exchange_work(&edition, ctx, move || {
            if let Some(path) = output {
                write(&path, &passage)?;
                Ok(Outcome::Exported)
            } else {
                Ok(Outcome::Import(passage, already_paired))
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
            let (passage, generation, already_paired) = match outcome {
                Outcome::Note(dialog) => {
                    self.linked_note = Some(dialog);
                    return Ok("Choose a linked note.");
                }
                Outcome::Restore(point) => {
                    let place = self.portable_place(&point)?;
                    self.jump(&place, Vec::new(), ctx);
                    return Ok("Restored your unsent reading place.");
                }
                Outcome::Import(p, already_paired) => (p, None, already_paired),
                Outcome::Pull(p, generation) => (p, Some(generation), true),
                Outcome::Published => return Ok("Reading place published."),
                Outcome::Exported => return Ok("Reading place exported."),
            };
            let place = self.portable_place(&passage.point)?;
            if let Some(generation) = generation {
                save_synced(
                    &self.statefile,
                    &passage.edition,
                    &passage.point,
                    &generation,
                )?;
            } else {
                let _lock = crate::file_state::lock(&self.statefile).map_err(|e| e.to_string())?;
                let pairing = self.statefile.with_extension("library-edition.json");
                if (already_paired || pairing.exists())
                    && read::<Edition>(&pairing)? != passage.edition
                {
                    return Err("The Library pairing changed.".into());
                }
                write(&pairing, &passage.edition)?;
                write(
                    &self.statefile.with_extension("library-last-point.json"),
                    &passage.point,
                )?;
            }
            self.jump(&place, Vec::new(), ctx);
            Ok("Opened the verified Library passage.")
        });
        self.library_status = Some(applied.map(str::to_owned));
    }
}

pub(super) fn menu(
    ui: &mut egui::Ui,
    ctx: &egui::Context,
    r: &mut Reader,
    cloud: &super::cloud::Browser,
) {
    ui.menu_button("Library reading place", |ui| {
        for (label, import) in [
            ("Import reading place…", true),
            ("Export reading place…", false),
        ] {
            if ui
                .add_enabled(r.exchange_job.is_none(), egui::Button::new(label))
                .clicked()
            {
                ui.close_menu();
                if let Err(message) = r.exchange_file(import, ctx) {
                    r.library_status = Some(Err(message));
                }
            }
        }
        for (label, pull) in [
            ("Pull synced place", true),
            ("Publish current place", false),
        ] {
            if ui
                .add_enabled(r.exchange_job.is_none(), egui::Button::new(label))
                .clicked()
            {
                ui.close_menu();
                if let Err(message) = r.cloud_place(pull, cloud, ctx) {
                    r.library_status = Some(Err(message));
                }
            }
        }
        if r.exchange_job.is_none()
            && r.statefile.with_extension("library-unsent.json").exists()
            && ui.button("Restore last unsent place").clicked()
        {
            ui.close_menu();
            if let Err(message) = r.restore_unsent(ctx) {
                r.library_status = Some(Err(message));
            }
        }
        if r.exchange_job.is_none() && ui.button("Forget paired edition…").clicked() {
            ui.close_menu();
            if tinyfiledialogs::message_box_yes_no(
                "Forget Library pairing",
                "Remove the pairing for this book? Reading progress will be kept.",
                tinyfiledialogs::MessageBoxIcon::Question,
                tinyfiledialogs::YesNo::No,
            ) == tinyfiledialogs::YesNo::Yes
            {
                if let Err(message) = forget_pairing(&r.statefile) {
                    r.library_status = Some(Err(message));
                }
            }
        }
        if let Some(job) = &r.exchange_job {
            if job.phase.load(Ordering::Acquire) == VERIFYING
                && ui.button("Cancel edition check").clicked()
                && job.cancel_verification()
            {
                r.exchange_job = None;
                r.library_status = None;
                ui.close_menu();
            }
        }
    });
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
        let env = |name| std::env::var(name).unwrap();
        let server = env("RR_TEST_DAV_SERVER");
        let user = env("RR_TEST_DAV_USER");
        let dav = format!("{server}/remote.php/dav/files/{user}/");
        let account = reader_cloud::Account::new(&dav, &user, &env("RR_TEST_DAV_PASSWORD"))
            .unwrap()
            .with_fixture_certificate(&std::fs::read(env("RR_TEST_DAV_CERT")).unwrap());
        let version = env("RR_TEST_GENERATION");
        let token: Passage = read(Path::new(&env("RR_TEST_PASSAGE"))).unwrap();
        let native = format!(
            "rustreader://{}/f/{}#resume={}",
            server.trim_start_matches("https://"),
            token.edition.file,
            version
        );
        let entry = account
            .resolve_link(native.split('#').next().unwrap())
            .unwrap();
        assert_eq!(
            entry.file_id.map(|n| n.to_string()),
            Some(token.edition.file.clone())
        );
        let mut cloud = super::super::cloud::Browser::connected_fixture(account);
        cloud.file_link(native);
        let mut book = Reader::open(Path::new(&env("RR_TEST_BOOK_FILE"))).unwrap();
        let temp = tempfile::tempdir().unwrap();
        book.statefile = temp.path().join("position.json");
        write(
            &book.statefile.with_extension("library-edition.json"),
            &token.edition,
        )
        .unwrap();
        let original = book.portable_point().unwrap();
        write(
            &book.statefile.with_extension("library-last-point.json"),
            &original,
        )
        .unwrap();
        let ctx = egui::Context::default();
        let wait = |r: &mut Reader| {
            let start = std::time::Instant::now();
            while r.exchange_job.is_some() {
                r.poll_exchange(&ctx);
                assert!(start.elapsed().as_secs() < 40);
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
        };
        book.cloud_handoff(&cloud, &ctx, &"f".repeat(64)).unwrap();
        wait(&mut book);
        assert!(
            book.exchange_message().contains("published place changed"),
            "{}",
            book.warning
        );
        book.cloud_handoff(&cloud, &ctx, &version).unwrap();
        wait(&mut book);
        assert!(
            book.exchange_message()
                .contains("Opened the verified Library passage"),
            "{}",
            book.warning
        );
        let earlier = book.portable_place(&original).unwrap();
        book.jump(&earlier, Vec::new(), &ctx);
        book.cloud_place(false, &cloud, &ctx).unwrap();
        wait(&mut book);
        assert!(
            book.exchange_message().contains("published"),
            "{}",
            book.warning
        );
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
        assert!(
            reader.exchange_message().contains("verified"),
            "{}",
            reader.warning
        );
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
            reader.exchange_message().contains("unsent place was saved"),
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
        assert!(
            reader.exchange_message().contains("unsent"),
            "{}",
            reader.warning
        );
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
            assert!(
                reader.exchange_message().contains("published"),
                "{}",
                reader.warning
            );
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

#[cfg(test)]
mod restore_tests {
    use super::*;
    #[test]
    fn an_acknowledged_publish_finishes_after_the_reader_closes() {
        let path = Path::new("tests/fixtures/illustrated.epub");
        let ctx = egui::Context::default();
        let mut reader = Reader::open(path).unwrap();
        let folder = tempfile::tempdir().unwrap();
        let state = folder.path().join("position.json");
        reader.statefile = state.clone();
        let edition = Edition {
            file: "1".into(),
            revision: "a".repeat(64),
            binding: "b".repeat(64),
            sha256: format!("{:x}", Sha256::digest(std::fs::read(path).unwrap())),
            bytes: std::fs::metadata(path).unwrap().len(),
        };
        write(&state.with_extension("library-edition.json"), &edition).unwrap();
        let (started, wait_started) = mpsc::channel();
        let (ack, wait_ack) = mpsc::channel();
        let (done, wait_done) = mpsc::channel();
        let target = edition.clone();
        let checkpoint = state.clone();
        reader
            .exchange_work(&edition, &ctx, move || {
                started.send(()).unwrap();
                wait_ack
                    .recv_timeout(std::time::Duration::from_secs(5))
                    .unwrap();
                save_synced(&checkpoint, &target, &Point::Page { page: 2 }, "confirmed")?;
                done.send(()).unwrap();
                Ok(Outcome::Published)
            })
            .unwrap();
        wait_started
            .recv_timeout(std::time::Duration::from_secs(5))
            .unwrap();
        assert!(!reader.exchange_job.as_ref().unwrap().cancel_verification());
        drop(reader);
        ack.send(()).unwrap();
        wait_done
            .recv_timeout(std::time::Duration::from_secs(5))
            .unwrap();
        let (_, generation): (String, String) =
            read(&state.with_extension("library-sync.json")).unwrap();
        assert_eq!(generation, "confirmed");
        assert!(
            read::<Point>(&state.with_extension("library-last-point.json")).unwrap()
                == Point::Page { page: 2 }
        );
    }
    #[test]
    fn offline_restore_preserves_published_baseline() {
        let path = Path::new("tests/fixtures/illustrated.epub");
        let ctx = egui::Context::default();
        let mut book = Reader::open(path).unwrap();
        let folder = tempfile::tempdir().unwrap();
        book.statefile = folder.path().join("position.json");
        let Document::Epub(epub) = &book.doc else {
            panic!()
        };
        let spine = epub.chapters[1].0.clone();
        let text = epub.chapter(1).unwrap().text;
        let here = |offset| Place::Passage {
            spine: spine.clone(),
            offset,
            figure: None,
        };
        book.visit(&here(0), &ctx);
        let unsent = book.portable_point().unwrap();
        book.visit(&here(text.find("Ein Zweig").unwrap()), &ctx);
        let published = book.portable_point().unwrap();
        assert!(unsent != published);
        let edition = Edition {
            file: "1".into(),
            revision: "a".repeat(64),
            binding: "b".repeat(64),
            sha256: format!("{:x}", Sha256::digest(std::fs::read(path).unwrap())),
            bytes: std::fs::metadata(path).unwrap().len(),
        };
        let baseline = book.statefile.with_extension("library-last-point.json");
        write(&baseline, &published).unwrap();
        write(
            &book.statefile.with_extension("library-edition.json"),
            &edition,
        )
        .unwrap();
        write(
            &book.statefile.with_extension("library-unsent.json"),
            &Passage {
                edition: edition.clone(),
                point: unsent.clone(),
                version: 1,
                protocol: "library-passage".into(),
            },
        )
        .unwrap();
        book.restore_unsent(&ctx).unwrap();
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(8);
        while book.exchange_job.is_some() {
            assert!(std::time::Instant::now() < deadline);
            book.poll_exchange(&ctx);
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        assert!(book.portable_point().unwrap() == unsent, "{}", book.warning);
        let stored = read::<Point>(&baseline).unwrap();

        assert!(stored == published);
        assert!(conflict(&unsent, Some(&stored), &Point::Page { page: 3 }));
        forget_pairing(&book.statefile).unwrap();
        assert!(!baseline.exists());
        let stale = Passage {
            protocol: "library-passage".into(),
            version: 1,
            edition,
            point: unsent,
        };
        assert!(save_synced(&book.statefile, &stale.edition, &stale.point, "late").is_err());
        assert!(save_unsent(&book.statefile, &stale).is_err());
        assert!(!baseline.exists());
        assert!(!book
            .statefile
            .with_extension("library-unsent.json")
            .exists());
    }
}
