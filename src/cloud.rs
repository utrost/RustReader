use directories::ProjectDirs;
use eframe::egui;
use reader_cloud::{Account, Entry};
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
    download_to(&directory()?, settings, entry, progress, |file| {
        account.download(entry, file, |n| {
            progress.bytes.store(n, Ordering::Relaxed);
            !progress.cancelled.load(Ordering::Relaxed)
        })
    })
}
fn download_to(
    records: &Path,
    settings: &Settings,
    entry: &Entry,
    progress: &Progress,
    fetch: impl FnOnce(&mut NamedTempFile) -> Result<String>,
) -> Result<PathBuf> {
    let dest = settings.destination.canonicalize().map_err(err)?;
    let key = format!(
        "{:x}",
        Sha256::digest(format!(
            "{}\0{}\0{}",
            settings.user,
            entry.href,
            dest.display()
        ))
    );
    let record = records.join(key);
    let active = || !progress.cancelled.load(Ordering::Relaxed);
    if let Some(copy) = fs::read(&record)
        .ok()
        .and_then(|b| serde_json::from_slice::<CopyRecord>(&b).ok())
    {
        if copy.path.parent() == Some(dest.as_path())
            && !entry.etag.is_empty()
            && copy.etag == entry.etag
        {
            if let Ok(mut input) = File::open(&copy.path) {
                if reader_cloud::transfer(&mut input, &mut std::io::sink(), |_| active())
                    .is_ok_and(|(_, hash)| hash == copy.digest)
                {
                    return Ok(copy.path);
                }
            }
        }
    }
    if !active() {
        return Err("Download cancelled.".into());
    }
    let mut tmp = NamedTempFile::new_in(&dest).map_err(err)?;
    let digest = fetch(&mut tmp)?;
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
                save(
                    &record,
                    &CopyRecord {
                        path: path.clone(),
                        etag: entry.etag.clone(),
                        digest,
                    },
                )?;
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
    Folder(Listing),
    Book(PathBuf),
}
#[derive(Default)]
pub struct Browser {
    pub open: bool,
    loaded: bool,
    settings: Settings,
    password: String,
    folder: Option<Listing>,
    error: String,
    job: Option<mpsc::Receiver<Result<Update>>>,
    progress: Arc<Progress>,
    transferring: bool,
}
impl Browser {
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

        let password = std::mem::take(&mut self.password);
        self.start(ctx, false, move |progress| {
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
            let root = account.root().to_owned();
            let entries = account.list(&root)?;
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
            Ok(Update::Folder((account, vec![root], entries)))
        });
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
            if self.settings.remember && self.settings.destination.is_dir() {
                self.connect(ctx);
            }
        }
        if let Some(result) = self.job.as_ref().and_then(|rx| match rx.try_recv() {
            Ok(r) => Some(r),
            Err(mpsc::TryRecvError::Disconnected) => Some(Err("Transfer stopped.".into())),
            Err(_) => None,
        }) {
            self.job = None;
            match result {
                Ok(Update::Folder(list)) => self.folder = Some(list),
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
            ui.heading("Open from Nextcloud");
            if self.job.is_some() {
                ui.spinner();
                if self.transferring {
                    ui.label(format!(
                        "Downloading · {} KiB",
                        self.progress.bytes.load(Ordering::Relaxed) / 1024
                    ));
                } else {
                    ui.label("Reading folder…");
                }
                ctx.request_repaint_after(std::time::Duration::from_millis(150));
            } else if let Some((account, parents, entries)) = &self.folder {
                let mut next = None;
                let mut selected = None;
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
                }
                if let Some(path) = next {
                    self.start(ctx, false, move |_| {
                        let data = account.list(path.last().unwrap())?;
                        Ok(Update::Folder((account, path, data)))
                    });
                } else if let Some(entry) = selected {
                    let settings = self.settings.clone();
                    self.start(ctx, true, move |p| {
                        download(&account, &settings, &entry, &p).map(Update::Book)
                    });
                }
            } else {
                ui.label("WebDAV URL from Nextcloud Files settings");
                ui.text_edit_singleline(&mut self.settings.address);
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
                        egui::Button::new("Connect"),
                    )
                    .clicked()
                {
                    self.connect(ctx);
                }
            }
            if !self.error.is_empty() {
                ui.label(&self.error);
            }
            close = ui
                .button(if self.job.is_some() {
                    "Cancel"
                } else {
                    "Close"
                })
                .clicked();
        });
        if close || modal.should_close() {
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
    fn keeps_edited_copies_and_reuses_only_verified_downloads() {
        let records = tempfile::tempdir().unwrap();
        let downloads = tempfile::tempdir().unwrap();
        let settings = Settings {
            destination: downloads.path().to_owned(),
            ..Default::default()
        };
        let mut entry = Entry {
            href: "https://example.test/a/NUL.pdf".into(),
            name: "NUL.pdf".into(),
            folder: false,
            etag: "1".into(),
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
        entry.etag = "2".into();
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
