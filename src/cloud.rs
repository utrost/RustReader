use directories::ProjectDirs;
use eframe::egui;
use reader_cloud::{Account, Catalogue, Entry, Publication};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::fs::{self, File};
use std::path::{Path, PathBuf};
use std::sync::{
    atomic::{AtomicBool, AtomicU64, Ordering},
    mpsc, Arc,
};
use tempfile::NamedTempFile;

type Result<T> = std::result::Result<T, String>;
fn err(e: impl std::fmt::Display) -> String {
    e.to_string()
}
fn directory() -> Result<PathBuf> {
    let dir = ProjectDirs::from("", "RustReader", "RustReader")
        .ok_or("Cannot locate settings")?
        .data_local_dir()
        .join("nextcloud");
    fs::create_dir_all(&dir).map_err(err)?;
    Ok(dir)
}
fn save<T: Serialize>(path: &Path, value: &T) -> Result<()> {
    let mut tmp = NamedTempFile::new_in(path.parent().ok_or("Missing directory")?).map_err(err)?;
    serde_json::to_writer(&mut tmp, value).map_err(err)?;
    tmp.persist(path).map_err(err)?;
    Ok(())
}
#[derive(Clone, Default, Deserialize, Serialize)]
struct Settings {
    address: String,
    user: String,
    destination: PathBuf,
    #[serde(default)]
    remember: bool,
}
#[derive(Deserialize, Serialize)]
struct CopyRecord {
    #[serde(default)]
    source: Option<PathBuf>,
    path: PathBuf,
    etag: String,
    digest: String,
}
#[derive(Default)]
struct Progress {
    cancelled: AtomicBool,
    bytes: AtomicU64,
}

fn download(
    account: &Account,
    settings: &Settings,
    entry: &Entry,
    progress: &Progress,
) -> Result<PathBuf> {
    let current = account.refresh(entry)?;
    download_to(&directory()?, settings, &current, progress, |file| {
        account.download(&current, file, |n| {
            progress.bytes.store(n, Ordering::Relaxed);
            !progress.cancelled.load(Ordering::Relaxed)
        })
    })
}
fn record_path(records: &Path, user: &str, entry: &Entry, dest: &Path) -> PathBuf {
    let key = |href: &str| {
        records.join(format!(
            "{:x}",
            Sha256::digest(format!("{}\0{}\0{}", user, href, dest.display()))
        ))
    };
    // Servers can percent-encode a filename differently in a later listing.
    let folder = entry.href.rsplit_once('/').map_or("", |(parent, _)| parent);
    let stable = key(&format!("v2\0{folder}\0{}", entry.name));
    let legacy = key(&entry.href);
    if !stable.exists() && legacy.exists() {
        legacy
    } else {
        stable
    }
}

fn identity_record(records: &Path, settings: &Settings, entry: &Entry, dest: &Path) -> PathBuf {
    let Some(id) = entry.file_id else {
        return record_path(records, &settings.user, entry, dest);
    };
    let scope = serde_json::to_vec(&(
        "file-id",
        settings.address.trim().trim_end_matches('/'),
        &settings.user,
        dest.as_os_str(),
        id,
    ))
    .expect("serializable key");
    records.join(format!("{:x}", Sha256::digest(scope)))
}

fn previous_copy(
    records: &Path,
    settings: &Settings,
    entry: &Entry,
    dest: &Path,
    record: &Path,
) -> Option<CopyRecord> {
    let old = record_path(records, &settings.user, entry, dest);
    let load = |p: &Path| serde_json::from_slice::<CopyRecord>(&fs::read(p).ok()?).ok();
    load(record).or_else(|| {
        if old == record || record.exists() {
            return None;
        }
        load(&old).filter(|c| !entry.etag.is_empty() && c.etag == entry.etag)
    })
}

struct Upload {
    entry: Entry,
    record: PathBuf,
    copy: CopyRecord,
    local: PathBuf,
    rename: bool,
    destination: PathBuf,
    settings: Settings,
}

impl Upload {
    fn prepare(settings: &Settings, entry: Entry) -> Result<Self> {
        let dest = settings.destination.canonicalize().map_err(err)?;
        let records = directory()?;
        let record = identity_record(&records, settings, &entry, &dest);
        let copy = previous_copy(&records, settings, &entry, &dest, &record)
            .ok_or("Download this book to this folder before syncing changes.")?;
        if copy.etag.is_empty() || copy.etag != entry.etag {
            return Err("The remote revision differs from the downloaded copy. Download and review it before syncing.".into());
        }
        let local = copy.source.clone().unwrap_or_else(|| copy.path.clone());
        Ok(Self {
            entry,
            record,
            copy,
            local,
            rename: false,
            destination: dest,
            settings: settings.clone(),
        })
    }

    fn send(self, account: &Account) -> Result<String> {
        let mut snapshot = tempfile::tempfile().map_err(err)?;
        let (size, digest) = reader_cloud::transfer(
            &mut File::open(&self.local).map_err(err)?,
            &mut snapshot,
            |_| true,
        )?;
        if size == 0 {
            return Err("The selected file is empty.".into());
        }
        let local_name = self
            .local
            .file_name()
            .and_then(|s| s.to_str())
            .ok_or("Invalid local filename.")?;
        let rename = self.rename && local_name != self.entry.name;

        let local_path = if self.local.parent() == Some(&self.destination) {
            &self.local
        } else {
            &self.copy.path
        };
        let mut copy = CopyRecord {
            source: Some(self.local.clone()),
            path: local_path.clone(),
            etag: self.copy.etag.clone(),
            digest: digest.clone(),
        };
        use std::io::Seek;
        snapshot.rewind().map_err(err)?;
        let mut record = self.record;
        account.sync_edited(
            &self.entry,
            &self.copy.etag,
            reader_cloud::EditedCopy {
                snapshot: &snapshot,
                downloaded_digest: &self.copy.digest,
                edited_digest: &digest,
                rename_to: rename.then_some(local_name),
            },
            |entry| {
                let next = if entry.href == self.entry.href {
                    record.clone()
                } else {
                    identity_record(
                        record.parent().ok_or("Missing sync directory")?,
                        &self.settings,
                        entry,
                        &self.destination,
                    )
                };
                copy.etag = entry.etag.clone();
                save(&next, &copy)?;
                if next != record {
                    fs::remove_file(&record).map_err(err)?;
                    record = next;
                }
                Ok(())
            },
        )
    }
}
fn download_to(
    records: &Path,
    settings: &Settings,
    entry: &Entry,
    progress: &Progress,
    fetch: impl FnOnce(&mut NamedTempFile) -> Result<String>,
) -> Result<PathBuf> {
    let dest = settings.destination.canonicalize().map_err(err)?;
    let record = identity_record(records, settings, entry, &dest);
    let _lock = crate::file_state::lock_file(record.with_extension("lock")).map_err(err)?;
    let active = || !progress.cancelled.load(Ordering::Relaxed);
    let previous = previous_copy(records, settings, entry, &dest, &record)
        .filter(|copy| copy.path.parent() == Some(dest.as_path()));
    let local_matches = |copy: &CopyRecord| {
        File::open(&copy.path).ok().is_some_and(|mut f| {
            reader_cloud::transfer(&mut f, &mut std::io::sink(), |_| active())
                .is_ok_and(|(_, digest)| digest == copy.digest)
        })
    };
    let store = |copy: &CopyRecord| -> Result<()> {
        save(&record, copy)?;
        let legacy = record_path(records, &settings.user, entry, &dest);
        if legacy != record && legacy.exists() {
            fs::remove_file(legacy).map_err(err)?;
        }
        Ok(())
    };
    if let Some(copy) = previous
        .as_ref()
        .filter(|c| entry.has_strong_revision() && c.etag == entry.etag && local_matches(c))
    {
        if !record.exists() {
            store(copy)?;
        }
        return Ok(copy.path.clone());
    }
    if !active() {
        return Err("Download cancelled.".into());
    }
    let mut tmp = NamedTempFile::new_in(&dest).map_err(err)?;
    let digest = fetch(&mut tmp)?;
    if let Some(mut copy) = previous.filter(|c| c.digest == digest && local_matches(c)) {
        copy.etag = entry.etag.clone();
        store(&copy)?;
        return Ok(copy.path);
    }
    tmp.as_file().sync_all().map_err(err)?;
    let clean = entry
        .name
        .replace(['<', '>', ':', '"', '/', '\\', '|', '?', '*'], "_");
    let (stem, ext) = clean.rsplit_once('.').ok_or("Missing file extension")?;
    let stem = stem.trim_matches([' ', '.']);
    let stem = if stem.is_empty() { "Book" } else { stem };
    let stem = if reader_core::editing::reserved_filename(stem) {
        format!("_{stem}")
    } else {
        stem.to_string()
    };
    for suffix in 0..10000 {
        if !active() {
            return Err("Download cancelled.".into());
        }
        let filename = if suffix == 0 {
            format!("{stem}.{ext}")
        } else {
            format!("{stem} ({suffix}).{ext}")
        };
        let path = dest.join(filename);
        match tmp.persist_noclobber(&path) {
            Ok(_) => {
                store(&CopyRecord {
                    source: None,
                    path: path.clone(),
                    etag: entry.etag.clone(),
                    digest,
                })?;
                return Ok(path);
            }
            Err(e) if e.error.kind() == std::io::ErrorKind::AlreadyExists => tmp = e.file,
            Err(e) => return Err(err(e)),
        }
    }
    Err("Too many files with the same name.".into())
}
type Listing = (Arc<Account>, Vec<String>, Vec<Entry>);
enum Update {
    AddressChecked,
    Catalogue(Catalogue),
    Cover(egui::ColorImage),
    Folder(Listing),
    Book(PathBuf),
    LinkedBook(PathBuf, Arc<Account>),
    Uploaded(String, Option<Vec<Entry>>),
}
#[derive(Default)]
pub struct Browser {
    pub open: bool,
    link: String,
    handoff: bool,
    resume_generation: Option<String>,
    auto_open_link: bool,
    pub resume_book: Option<(PathBuf, String)>,
    loaded: bool,
    syncing: bool,
    address_checked: bool,
    uploading: bool,
    pending: Option<Upload>,
    settings: Settings,
    password: String,
    folder: Option<Listing>,
    catalogue: Vec<Catalogue>,
    publication: Option<Publication>,
    cover: Option<egui::TextureHandle>,
    query: String,
    error: String,
    job: Option<mpsc::Receiver<Result<Update>>>,
    progress: Arc<Progress>,
    transferring: bool,
}
fn split_handoff(link: &str) -> (&str, Option<&str>) {
    if let Some((file, generation)) = link.split_once("#resume=") {
        if generation.len() == 64
            && generation
                .bytes()
                .all(|c| c.is_ascii_digit() || (b'a'..=b'f').contains(&c))
        {
            return (file, Some(generation));
        }
    }
    (link, None)
}

impl Browser {
    pub fn passage_account(&self) -> Result<Arc<Account>> {
        self.folder
            .as_ref()
            .map(|listing| listing.0.clone())
            .ok_or_else(|| "Connect using Open from Nextcloud, then return to the book.".into())
    }

    #[cfg(test)]
    pub(crate) fn connected_fixture(account: Account) -> Self {
        Self {
            folder: Some((Arc::new(account), Vec::new(), Vec::new())),
            ..Default::default()
        }
    }

    pub fn file_link(&mut self, link: String) {
        self.progress.cancelled.store(true, Ordering::Relaxed);
        self.job = None;
        self.transferring = false;
        self.browse(false);
        let (file, generation) = split_handoff(&link);
        self.link = file.to_owned();
        self.resume_generation = generation.map(str::to_owned);
        self.auto_open_link = self.resume_generation.is_some();
        self.handoff = true;
    }

    pub fn browse(&mut self, sync: bool) {
        self.open = true;
        self.handoff = false;
        self.resume_generation = None;
        self.auto_open_link = false;
        self.resume_book = None;
        self.syncing = sync;
        self.catalogue.clear();
        self.publication = None;
        self.cover = None;
        self.query.clear();
        self.pending = None;
        self.error.clear();
    }
    fn start(
        &mut self,
        ctx: &egui::Context,
        transfer: bool,
        run: impl FnOnce(Arc<Progress>) -> Result<Update> + Send + 'static,
    ) {
        self.error.clear();
        self.transferring = transfer;
        let (tx, rx) = mpsc::channel();
        self.job = Some(rx);
        self.progress = Default::default();
        let p = self.progress.clone();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let _ = tx.send(run(p));
            ctx.request_repaint();
        });
    }
    fn connect(&mut self, ctx: &egui::Context) {
        let settings = self.settings.clone();
        let link = self.handoff.then(|| self.link.clone());
        let password = std::mem::take(&mut self.password);
        self.start(ctx, link.is_some(), move |progress| {
            let key = format!(
                "{:x}",
                Sha256::digest(format!("{}\0{}", settings.address.trim(), settings.user))
            );
            let secret = || keyring::Entry::new("RustReader Nextcloud", &key).map_err(err);
            let password_was_saved = password.is_empty();
            let pass = if password_was_saved {
                secret()?
                    .get_password()
                    .map_err(|_| "Enter the Nextcloud app password.".to_string())?
            } else {
                password
            };
            let account = Arc::new(Account::new(&settings.address, &settings.user, &pass)?);
            let result = if let Some(link) = link {
                let entry = account.resolve_link(&link)?;
                Update::LinkedBook(download(&account, &settings, &entry, &progress)?, account)
            } else {
                let root = account.root().to_owned();
                let entries = account.list(&root)?;
                Update::Folder((account, vec![root], entries))
            };
            if progress.cancelled.load(Ordering::Relaxed) {
                return Err("Connection cancelled.".into());
            }
            if settings.remember {
                if !password_was_saved {
                    secret()?.set_password(&pass).map_err(err)?;
                }
            } else if let Ok(entry) = secret() {
                match entry.delete_credential() {
                    Ok(()) | Err(keyring::Error::NoEntry) => {}
                    Err(e) if password_was_saved => return Err(e.to_string()),
                    Err(_) => {}
                }
            }
            save(&directory()?.join("settings.json"), &settings)?;
            Ok(result)
        });
    }

    fn open_connected_link(&mut self, ctx: &egui::Context, account: Arc<Account>) {
        let link = self.link.clone();
        let settings = self.settings.clone();
        self.start(ctx, true, move |progress| {
            let entry = account.resolve_link(&link)?;
            Ok(Update::LinkedBook(
                download(&account, &settings, &entry, &progress)?,
                account,
            ))
        });
    }

    fn catalogue_page(
        &mut self,
        ctx: &egui::Context,
        account: Arc<Account>,
        href: String,
        query: Option<String>,
    ) {
        self.start(ctx, false, move |_| {
            account
                .catalogue(&href, query.as_deref())
                .map(Update::Catalogue)
        });
    }

    fn catalogue_ui(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, account: Arc<Account>) {
        if let Some(item) = &self.publication {
            ui.heading(&item.title);
            if !item.author.is_empty() {
                ui.label(&item.author);
            }
            if let Some(cover) = &self.cover {
                ui.image((cover.id(), cover.size_vec2()));
            } else if let Some(href) = item.cover.clone() {
                if ui.button("Show cover").clicked() {
                    let account = account.clone();
                    self.start(ctx, false, move |_| {
                        let data = account.catalogue_cover(&href)?;
                        let mut reader = image::ImageReader::new(std::io::Cursor::new(data))
                            .with_guessed_format()
                            .map_err(err)?;
                        let mut limits = image::Limits::default();
                        limits.max_image_width = Some(4096);
                        limits.max_image_height = Some(4096);
                        limits.max_alloc = Some(32 * 1024 * 1024);
                        reader.limits(limits);
                        let cover = reader
                            .decode()
                            .map_err(err)?
                            .thumbnail(150, 200)
                            .into_rgba8();
                        Ok(Update::Cover(egui::ColorImage::from_rgba_unmultiplied(
                            [cover.width() as usize, cover.height() as usize],
                            &cover,
                        )))
                    });
                    return;
                }
            }
            if let Some(entry) = item.book.clone() {
                if ui.button("Download and open").clicked() {
                    let settings = self.settings.clone();
                    self.start(ctx, true, move |p| {
                        download_to(&directory()?, &settings, &entry, &p, |out| {
                            account.catalogue_download(&entry.href, out, |n| {
                                p.bytes.store(n, Ordering::Relaxed);
                                !p.cancelled.load(Ordering::Relaxed)
                            })
                        })
                        .map(Update::Book)
                    });
                    return;
                }
            }
            if ui.button("Back to results").clicked() {
                self.publication = None;
                self.cover = None;
                self.error.clear();
            }
            return;
        }
        let page = self.catalogue.last().unwrap();
        ui.heading(&page.title);
        let mut next = None;
        if let Some(search) = &page.search {
            ui.horizontal(|ui| {
                let input = ui
                    .add(egui::TextEdit::singleline(&mut self.query).hint_text("Title or author"));
                if (ui.button("Search").clicked()
                    || (input.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter))))
                    && !self.query.trim().is_empty()
                {
                    next = Some((search.clone(), Some(self.query.clone())));
                }
            });
        }
        egui::ScrollArea::vertical()
            .max_height(ctx.screen_rect().height() * 0.48)
            .show(ui, |ui| {
                if page.entries.is_empty() {
                    ui.label("No matching books or collections.");
                }
                for item in &page.entries {
                    let label = if item.author.is_empty() {
                        item.title.clone()
                    } else {
                        format!("{} · {}", item.title, item.author)
                    };
                    if ui.button(label).clicked() {
                        if item.book.is_some() {
                            self.publication = Some(item.clone());
                            self.cover = None;
                        } else {
                            next = Some((item.href.clone(), None));
                        }
                    }
                }
            });
        if let Some(href) = &page.next {
            if ui.button("Next page").clicked() {
                next = Some((href.clone(), None));
            }
        }
        if ui
            .button(if self.catalogue.len() == 1 {
                "Back to Files"
            } else {
                "Back"
            })
            .clicked()
        {
            self.catalogue.pop();
            self.query.clear();
            self.error.clear();
        } else if let Some((href, q)) = next {
            self.catalogue_page(ctx, account, href, q);
        }
    }

    pub fn show(&mut self, ctx: &egui::Context) -> Option<PathBuf> {
        if !self.open {
            return None;
        }
        if !self.loaded {
            self.loaded = true;
            self.settings = directory()
                .ok()
                .and_then(|d| fs::read(d.join("settings.json")).ok())
                .and_then(|b| serde_json::from_slice(&b).ok())
                .unwrap_or_default();
            if !self.handoff && self.settings.remember && self.settings.destination.is_dir() {
                self.connect(ctx);
            }
        }
        if std::mem::take(&mut self.auto_open_link) {
            if let Some((account, _, _)) = &self.folder {
                self.open_connected_link(ctx, account.clone());
            } else if self.settings.remember && self.settings.destination.is_dir() {
                self.connect(ctx);
            }
        }
        if let Some(result) = self.job.as_ref().and_then(|rx| match rx.try_recv() {
            Ok(r) => Some(r),
            Err(mpsc::TryRecvError::Disconnected) => Some(Err("Transfer stopped.".into())),
            Err(_) => None,
        }) {
            self.job = None;
            self.uploading = false;
            match result {
                Ok(Update::Catalogue(page)) => {
                    self.query.clear();
                    self.catalogue.push(page);
                }
                Ok(Update::Cover(image)) => {
                    self.cover =
                        Some(ctx.load_texture("Library book cover", image, Default::default()))
                }
                Ok(Update::AddressChecked) => self.address_checked = true,
                Ok(Update::Folder(list)) => self.folder = Some(list),
                Ok(Update::Uploaded(message, entries)) => {
                    self.error = message;
                    if let (Some((_, _, current)), Some(updated)) = (&mut self.folder, entries) {
                        *current = updated;
                    }
                }
                Ok(Update::LinkedBook(path, account)) => {
                    let root = account.root().to_owned();
                    self.folder = Some((account, vec![root], Vec::new()));
                    self.resume_book = self
                        .resume_generation
                        .take()
                        .map(|version| (path.clone(), version));
                    self.open = false;
                    return Some(path);
                }
                Ok(Update::Book(path)) => {
                    self.open = false;
                    return Some(path);
                }
                Err(e) => self.error = e,
            }
        }
        let mut close = false;
        let modal = egui::Modal::new("nextcloud".into()).show(ctx, |ui| {
            ui.set_width(410_f32.min(ctx.screen_rect().width() * 0.8));
            ui.heading(if self.syncing {
                "Upload edited book to Nextcloud"
            } else {
                "Open from Nextcloud"
            });
            if self.job.is_some() {
                ui.spinner();
                if self.transferring {
                    ui.label(format!(
                        "Downloading · {} KiB",
                        self.progress.bytes.load(Ordering::Relaxed) / 1024
                    ));
                } else if self.syncing && self.folder.is_some() && self.uploading {
                    ui.label("Uploading edited book…");
                } else {
                    ui.label("Contacting Nextcloud…");
                }
                ctx.request_repaint_after(std::time::Duration::from_millis(150));
            } else if let Some(upload) = &mut self.pending {
                ui.label("Uploads the book file. Reading positions and notes saved in RustReader stay on this device.");
                ui.label(format!("Local file: {}", upload.local.display()));
                ui.label(format!("Replace remote file: {}", upload.entry.href));
                if ui.button("Choose edited file…").clicked() {
                    let ext = upload
                        .entry
                        .name
                        .rsplit_once('.')
                        .map(|(_, e)| e)
                        .unwrap_or("");
                    let filter = format!("*.{ext}");
                    if let Some(path) = tinyfiledialogs::open_file_dialog(
                        "Choose edited book",
                        &upload.local.to_string_lossy(),
                        Some((&[&filter], "Book")),
                    ) {
                        let path = PathBuf::from(path);
                        if path
                            .extension()
                            .is_some_and(|e| e.eq_ignore_ascii_case(ext))
                        {
                            upload.local = path;
                            self.error.clear();
                        } else {
                            self.error = "Choose the same file format as the remote book.".into();
                        }
                    }
                }
                if let Some(name) = upload
                    .local
                    .file_name()
                    .and_then(|s| s.to_str())
                    .filter(|s| *s != upload.entry.name)
                {
                    ui.checkbox(
                        &mut upload.rename,
                        format!("Also rename on Nextcloud to {name}"),
                    );
                } else {
                    upload.rename = false;
                }
                if ui.button("Upload file").clicked() {
                    let (account, parents, _) = self.folder.as_ref().unwrap();
                    let folder = parents.last().unwrap().clone();
                    let account = account.clone();
                    let upload = self.pending.take().unwrap();
                    self.uploading = true;
                    self.start(ctx, false, move |_| {
                        let message = upload.send(&account)?;
                        match account.list(&folder) {
                            Ok(entries) => Ok(Update::Uploaded(message, Some(entries))),
                            Err(err) => Ok(Update::Uploaded(
                                format!("{message} Folder refresh failed: {err}"),
                                None,
                            )),
                        }
                    });
                } else if ui.button("Back to folder").clicked() {
                    self.pending = None;
                }
            } else if !self.catalogue.is_empty() && self.folder.is_some() {
                self.catalogue_ui(ui, ctx, self.folder.as_ref().unwrap().0.clone());
            } else if let Some((account, _, _)) = self.folder.as_ref().filter(|_| self.handoff) {
                ui.label(&self.link);
                ui.label(format!("Account: {}", self.settings.user));
                if ui.button("Open link").clicked() {
                    self.open_connected_link(ctx, account.clone());
                }
                if ui.button("Connection settings").clicked() {
                    self.folder = None;
                    self.address_checked = false;
                }
            } else if let Some((account, parents, entries)) = &self.folder {
                let mut next = None;
                let mut selected = None;
                let mut open_link = false;
                ui.horizontal(|ui| {
                    ui.selectable_value(&mut self.syncing, false, "Open a book");
                    ui.selectable_value(&mut self.syncing, true, "Upload edited book");
                });
                if self.syncing {
                    ui.label("Choose the remote book to update.");
                } else {
                    if ui.button("Browse Library catalogue…").clicked() {
                        self.catalogue_page(ctx, account.clone(), String::new(), None);
                        return;
                    }
                    ui.label("Nextcloud file link");
                    ui.horizontal(|ui| {
                        ui.add(
                            egui::TextEdit::singleline(&mut self.link).hint_text("https://…/f/123"),
                        );
                        open_link = ui
                            .add_enabled(
                                !self.link.trim().is_empty(),
                                egui::Button::new("Open link"),
                            )
                            .clicked();
                    });
                }
                ui.label(parents.last().unwrap());
                if parents.len() > 1 && ui.button("Parent folder").clicked() {
                    next = Some(parents[..parents.len() - 1].to_vec());
                }
                egui::ScrollArea::vertical()
                    .max_height(ctx.screen_rect().height() * 0.48)
                    .show(ui, |ui| {
                        if entries.is_empty() {
                            ui.label("No folders or supported books here.");
                        }
                        for entry in entries {
                            if ui
                                .button(if entry.folder {
                                    format!("{}/", entry.name)
                                } else {
                                    entry.name.clone()
                                })
                                .clicked()
                            {
                                if entry.folder {
                                    let mut path = parents.clone();
                                    path.push(entry.href.clone());
                                    next = Some(path);
                                } else {
                                    selected = Some(entry.clone());
                                }
                            }
                        }
                    });
                let account = account.clone();
                if ui.button("Refresh folder").clicked() {
                    next = Some(parents.clone());
                }
                if ui.button("Connection settings").clicked() {
                    self.folder = None;
                    self.address_checked = false;
                }
                if open_link {
                    self.open_connected_link(ctx, account);
                } else if let Some(path) = next {
                    self.start(ctx, false, move |_| {
                        let data = account.list(path.last().unwrap())?;
                        Ok(Update::Folder((account, path, data)))
                    });
                } else if let Some(entry) = selected {
                    if self.syncing {
                        match Upload::prepare(&self.settings, entry) {
                            Ok(upload) => {
                                self.pending = Some(upload);
                                self.error.clear();
                            }
                            Err(e) => self.error = e,
                        }
                        return;
                    }
                    let settings = self.settings.clone();
                    self.start(ctx, true, move |p| {
                        download(&account, &settings, &entry, &p).map(Update::Book)
                    });
                }
            } else {
                if self.handoff {
                    ui.label(&self.link);
                }
                ui.label("WebDAV URL from Nextcloud Files settings");
                if !self.address_checked {
                    ui.text_edit_singleline(&mut self.settings.address);
                    if ui.button("Check connection").clicked() {
                        let address = self.settings.address.clone();
                        self.start(ctx, false, move |_| {
                            reader_cloud::check_address(&address)?;
                            Ok(Update::AddressChecked)
                        });
                    }
                } else {
                    ui.label(&self.settings.address);
                    if ui.button("Change address").clicked() {
                        self.address_checked = false;
                        self.password.clear();
                    }
                    ui.label("Username");
                    ui.text_edit_singleline(&mut self.settings.user);
                    ui.label("App password (leave empty to use saved password)");
                    ui.add(egui::TextEdit::singleline(&mut self.password).password(true));
                    ui.checkbox(
                        &mut self.settings.remember,
                        "Save password in system credential store",
                    );
                    if ui.button("Choose download folder…").clicked() {
                        if let Some(dir) = tinyfiledialogs::select_folder_dialog(
                            "Download books to",
                            &self.settings.destination.to_string_lossy(),
                        ) {
                            self.settings.destination = dir.into();
                        }
                    }
                    ui.label(self.settings.destination.display().to_string());
                    if ui
                        .add_enabled(
                            self.settings.destination.is_dir(),
                            egui::Button::new(if self.handoff { "Open link" } else { "Connect" }),
                        )
                        .clicked()
                    {
                        self.connect(ctx);
                    }
                }
            }
            if !self.error.is_empty() {
                ui.label(&self.error);
            }
            if self.uploading {
                return;
            }
            close = ui
                .button(if self.job.is_some() {
                    "Cancel"
                } else {
                    "Close"
                })
                .clicked();
        });
        if !self.uploading && (close || modal.should_close()) {
            self.pending = None;
            self.progress.cancelled.store(true, Ordering::Relaxed);
            self.job = None;
            self.password.clear();
            self.open = false;
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    #[test]
    fn handoff_only_accepts_a_full_generation() {
        let version = "0a".repeat(32);
        let file = "rustreader://cloud.example/nc/f/555";
        let input = format!("{file}#resume={version}");
        assert_eq!(split_handoff(&input), (file, Some(version.as_str())));
        for invalid in [
            format!("{file}#resume=1"),
            format!("{file}#resume={version}&x=1"),
        ] {
            assert_eq!(split_handoff(&invalid), (invalid.as_str(), None));
        }
    }

    #[test]
    fn external_link_is_checked_before_browsing_the_account() {
        let mut browser = Browser::default();
        browser.file_link("rustreader://other.invalid/f/123".into());
        browser.settings.address = "https://127.0.0.1:1/remote.php/dav/files/reader/".into();
        browser.settings.user = "reader".into();
        browser.password = "fixture".into();
        browser.connect(&egui::Context::default());
        let result = browser
            .job
            .take()
            .unwrap()
            .recv_timeout(std::time::Duration::from_secs(3))
            .unwrap();
        assert_eq!(
            result.err().as_deref(),
            Some("Choose a file link from the connected Nextcloud server.")
        );
        browser.browse(false);
        assert!(!browser.handoff);
    }

    #[test]
    #[ignore = "run via tests/check_nextcloud_identity.py with isolated reader settings"]
    fn opens_disposable_nextcloud_book() {
        let var = |key| std::env::var(key).unwrap();
        let workspace = PathBuf::from(var("RR_TEST_DESKTOP"));
        let entry: Entry =
            serde_json::from_slice(&fs::read(var("RR_TEST_DAV_ENTRY")).unwrap()).unwrap();
        let settings = Settings {
            address: var("RR_TEST_DAV_SERVER"),
            user: var("RR_TEST_DAV_USER"),
            destination: workspace.join("downloads"),
            ..Default::default()
        };
        let path = download_to(
            &workspace.join("records"),
            &settings,
            &entry,
            &Progress::default(),
            |out| {
                let incoming =
                    std::env::var("RR_TEST_DAV_BYTES").expect("unexpected repeat download");
                let mut input = File::open(incoming).map_err(err)?;
                reader_cloud::transfer(&mut input, out, |_| true).map(|(_, sha)| sha)
            },
        )
        .unwrap();
        let mut reader = crate::Reader::open(&path).unwrap();
        assert_eq!(
            reader.pos.page + 1,
            var("RR_TEST_PAGE").parse::<usize>().unwrap()
        );
        let dir = reader.statefile.parent().unwrap().to_owned();
        reader.recent.as_ref().unwrap().remember(&dir).unwrap();
        assert_eq!(
            crate::recent::read(&dir).unwrap().len(),
            var("RR_TEST_HISTORY").parse::<usize>().unwrap()
        );
        if var("RR_TEST_HISTORY") == "1" && reader.pos.page == 0 {
            assert!(reader.doc.page_count() >= 20);
            reader.pos.page = 19;
            reader.changed();
            reader.save();
            assert_eq!(
                reader.recent.as_ref().unwrap().location(&dir).as_deref(),
                Some("Page 20")
            );
        }
    }

    #[test]
    fn identity_records_follow_moves_and_isolate_replacements_and_accounts() {
        let records = tempfile::tempdir().unwrap();
        let downloads = tempfile::tempdir().unwrap();
        let settings = Settings {
            address: "https://example.test/cloud/remote.php/dav/files/me".into(),
            user: "me".into(),
            destination: downloads.path().into(),
            ..Default::default()
        };
        let mut entry = Entry {
            href: format!("{}/Book.pdf", settings.address),
            name: "Book.pdf".into(),
            file_id: Some(31),
            etag: "\"rev\"".into(),
            bytes: Some(4),
            folder: false,
        };
        let key = |s: &Settings, e: &Entry| identity_record(records.path(), s, e, downloads.path());
        let first = key(&settings, &entry);
        entry.href = format!("{}/Shelf/Renamed.pdf", settings.address);
        entry.name = "Renamed.pdf".into();
        assert_eq!(key(&settings, &entry), first);
        let mut other = settings.clone();
        other.user = "recipient".into();
        assert_ne!(key(&other, &entry), first);
        other = settings.clone();
        other.address = "https://example.test/second/remote.php/dav/files/me".into();
        assert_ne!(key(&other, &entry), first);
        entry.file_id = Some(48);
        assert_ne!(key(&settings, &entry), first);
    }
    #[test]
    fn synced_record_matches_relisted_filename_and_recognizes_old_downloads() {
        let records = tempfile::tempdir().unwrap();
        let downloads = tempfile::tempdir().unwrap();
        let dir = records.path();
        let dest = downloads.path();
        let mut entry = Entry {
            file_id: None,
            href: "https://example.test/books/M%C3%BCller,%20Anna.pdf".into(),
            name: "Müller, Anna.pdf".into(),
            folder: false,
            etag: "".into(),
            bytes: None,
        };
        let moved = record_path(dir, "reader", &entry, dest);
        fs::write(&moved, b"new").unwrap();
        entry.href = "https://example.test/books/M%c3%bcller%2c%20Anna.pdf".into();
        assert_eq!(record_path(dir, "reader", &entry, dest), moved);
        fs::remove_file(moved).unwrap();
        let old = dir.join(format!(
            "{:x}",
            Sha256::digest(format!("reader\0{}\0{}", entry.href, dest.display()))
        ));
        fs::write(&old, b"old").unwrap();
        assert_eq!(record_path(dir, "reader", &entry, dest), old);
    }

    #[test]
    fn keeps_edited_copies_and_reuses_only_verified_downloads() {
        let records = tempfile::tempdir().unwrap();
        let downloads = tempfile::tempdir().unwrap();
        let settings = Settings {
            destination: downloads.path().to_owned(),
            ..Default::default()
        };
        let mut entry = Entry {
            file_id: None,
            href: "https://example.test/a/NUL.pdf".into(),
            name: "NUL.pdf".into(),
            folder: false,
            etag: "\"1\"".into(),
            bytes: Some(4),
        };
        let progress = Progress::default();
        let fetch = |file: &mut NamedTempFile| {
            file.write_all(b"book").unwrap();
            Ok(format!("{:x}", Sha256::digest(b"book")))
        };
        let store =
            |e: &Entry| download_to(records.path(), &settings, e, &progress, fetch).unwrap();
        let first = store(&entry);
        assert_eq!(first.file_name().unwrap(), "_NUL.pdf");
        assert_eq!(
            download_to(records.path(), &settings, &entry, &progress, |_| panic!(
                "Unexpected GET"
            ))
            .unwrap(),
            first
        );
        fs::write(&first, b"user edits").unwrap();
        let second = store(&entry);
        assert_ne!(first, second);
        entry.href = "https://example.test/b/NUL.pdf".into();
        assert_ne!(store(&entry), second);
        entry.etag = "\"2\"".into();
        assert!(
            download_to(records.path(), &settings, &entry, &progress, |file| {
                file.write_all(b"partial").unwrap();
                Err("interrupted".into())
            })
            .is_err()
        );
        assert_eq!(fs::read(&first).unwrap(), b"user edits");
        assert_eq!(fs::read(&second).unwrap(), b"book");
        assert_eq!(fs::read_dir(downloads.path()).unwrap().count(), 3);
    }
}
