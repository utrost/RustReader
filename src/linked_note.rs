use eframe::egui;
use reader_cloud::Account;
use serde::Deserialize;
use serde_json::{json, Value};
use std::sync::{mpsc, Arc};

#[derive(Deserialize)]
struct Destination {
    id: u64,
    name: Option<String>,
    available: bool,
}
#[derive(Deserialize)]
struct Listing {
    notes: Vec<Destination>,
}
#[derive(Deserialize)]
struct Preview {
    name: String,
    citation: String,
    url: String,
    digest: String,
}
enum Reply {
    Review(Preview),
    Appended,
}

pub(super) struct Dialog {
    account: Arc<Account>,
    file: String,
    revision: String,
    passage: Value,
    text: String,
    notes: Vec<Destination>,
    selected: Option<u64>,
    preview: Option<Preview>,
    pending: Option<mpsc::Receiver<Result<Reply, String>>>,
    error: String,
}

impl Dialog {
    pub fn load(
        account: Arc<Account>,
        file: &str,
        revision: &str,
        passage: Value,
        text: String,
    ) -> Result<Self, String> {
        let response = account.library_notes(file, revision, None)?;
        let mut list: Listing =
            serde_json::from_str(&response).map_err(|_| "Invalid Library note list.")?;
        list.notes.retain(|n| n.available && n.name.is_some());
        Ok(Self {
            account,
            file: file.into(),
            revision: revision.into(),
            passage,
            text,
            notes: list.notes,
            selected: None,
            preview: None,
            pending: None,
            error: String::new(),
        })
    }

    fn request(&mut self, ctx: &egui::Context, note: u64) {
        self.selected = Some(note);
        self.error.clear();
        let digest = self
            .preview
            .as_ref()
            .map(|p| p.digest.as_str())
            .unwrap_or("");
        let append = !digest.is_empty();
        let body = json!({"noteId":note,"text":self.text,"passage":self.passage,"digest":digest})
            .to_string();
        let (account, file, revision, ctx) = (
            self.account.clone(),
            self.file.clone(),
            self.revision.clone(),
            ctx.clone(),
        );
        let (tx, rx) = mpsc::channel();
        self.pending = Some(rx);
        std::thread::spawn(move || {
            let result = account
                .library_notes(&file, &revision, Some(&body))
                .and_then(|s| {
                    if append {
                        let v: Value =
                            serde_json::from_str(&s).map_err(|_| "Invalid confirmation.")?;
                        if v["appended"] != true {
                            return Err("Library did not confirm the append.".into());
                        }
                        Ok(Reply::Appended)
                    } else {
                        let p: Preview =
                            serde_json::from_str(&s).map_err(|_| "Invalid quotation preview.")?;
                        if p.digest.is_empty() {
                            return Err("Missing preview confirmation.".into());
                        }
                        Ok(Reply::Review(p))
                    }
                });
            let _ = tx.send(result);
            ctx.request_repaint();
        });
    }

    pub fn show(&mut self, ctx: &egui::Context) -> Option<String> {
        if let Some(rx) = &self.pending {
            match rx.try_recv() {
                Ok(Ok(Reply::Appended)) => {
                    return Some("Quotation appended to the linked note.".into())
                }
                Ok(Ok(Reply::Review(p))) => {
                    self.preview = Some(p);
                    self.pending = None;
                }
                Ok(Err(e)) => {
                    self.error = e;
                    self.pending = None;
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.error = "The request was interrupted.".into();
                    self.pending = None;
                }
                Err(mpsc::TryRecvError::Empty) => {}
            }
        }
        let mut close = false;
        egui::Modal::new("linked note".into()).show(ctx, |ui| {
            ui.set_max_width(ctx.screen_rect().width().min(560.) * 0.9);
            ui.heading("Send to Library note");
            if self.pending.is_some() {
                ui.spinner();
                ui.label("Contacting Library…");
                return;
            }
            if !self.error.is_empty() {
                ui.label(&self.error);
            }
            if let Some(p) = &self.preview {
                ui.label(format!("Append to {}?", p.name));
                ui.label("Anyone with access to this note can read the addition.");
                egui::ScrollArea::vertical()
                    .max_height(ctx.screen_rect().height() * 0.4)
                    .show(ui, |ui| {
                        ui.label(&self.text);
                        ui.separator();
                        ui.label(&p.citation);
                        ui.label(&p.url);
                    });
                if ui.button("Append").clicked() {
                    if let Some(id) = self.selected {
                        self.request(ctx, id);
                    }
                }
                if ui.button("Choose destination again").clicked() {
                    self.preview = None;
                    self.error.clear();
                }
            } else if self.notes.is_empty() {
                ui.label("Attach a Markdown or text note to this book in Library first.");
            } else {
                ui.label("Choose a linked note to preview the addition.");
                let mut selected = None;
                egui::ScrollArea::vertical()
                    .max_height(ctx.screen_rect().height() * 0.45)
                    .show(ui, |ui| {
                        for note in &self.notes {
                            if ui
                                .push_id(note.id, |ui| {
                                    ui.button(note.name.as_deref().unwrap_or_default())
                                })
                                .inner
                                .clicked()
                            {
                                selected = Some(note.id);
                            }
                        }
                    });
                if let Some(id) = selected {
                    self.request(ctx, id);
                }
            }
            close = ui.button("Cancel").clicked();
        });
        close.then(String::new)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{cloud::Browser, Bookmark, Document, Place, Reader};
    use std::{
        env, fs,
        path::PathBuf,
        thread,
        time::{Duration, Instant},
    };

    #[test]
    #[ignore = "writes to notes in the disposable linked-note fixture"]
    fn reviewed_selections_in_a_disposable_library() {
        let root = PathBuf::from(env::var("RR_TEST_NOTE_FIXTURE").unwrap());
        let listings: Value =
            serde_json::from_slice(&fs::read(root.join("editions.json")).unwrap()).unwrap();
        let cloud = Browser::connected_fixture(
            Account::new(
                &env::var("RR_TEST_SERVER").unwrap(),
                &env::var("RR_TEST_USER").unwrap(),
                &env::var("RR_TEST_PASSWORD").unwrap(),
            )
            .unwrap(),
        );
        let ctx = egui::Context::default();
        for (name, citation) in [("Reader-2.epub", "Section 2"), ("Reader.pdf", "Page 2")] {
            let item = &listings[name];
            let mut reader = Reader::open(&root.join("books").join(name)).unwrap();
            let temp = tempfile::tempdir().unwrap();
            reader.statefile = temp.path().join("position.json");
            fs::write(
                reader.statefile.with_extension("library-edition.json"),
                item["edition"].to_string(),
            )
            .unwrap();
            let mark = match &reader.doc {
                Document::Epub(book) => {
                    let chapter = book.chapter(1).unwrap();
                    let start = chapter.text.find("Passage 17.").unwrap();
                    let end = chapter.text.find("Passage 19.").unwrap();
                    Bookmark::quotation(
                        Place::Passage {
                            spine: book.chapters[1].0.clone(),
                            offset: start,
                            figure: None,
                        },
                        chapter.text[start..end].trim().to_owned(),
                    )
                }
                Document::Pdf(_) => Bookmark::quotation(
                    Place::Page(1),
                    "Lights continue here. Last passage.".into(),
                ),
                _ => panic!("expected EPUB or PDF fixture"),
            };
            for confirm in [false, true] {
                reader
                    .start_linked_note(mark.clone(), &cloud, &ctx)
                    .unwrap();
                let deadline = Instant::now() + Duration::from_secs(30);
                while reader.exchange_job.is_some() {
                    assert!(Instant::now() < deadline);
                    reader.poll_exchange(&ctx);
                    thread::sleep(Duration::from_millis(10));
                }
                let mut dialog = reader.linked_note.take().expect(&reader.warning);
                let id = item["note"]["id"].as_u64().unwrap();
                assert!(dialog.notes.iter().any(|note| note.id == id));
                dialog.request(&ctx, id);
                let wait = |dialog: &mut Dialog| {
                    let deadline = Instant::now() + Duration::from_secs(30);
                    loop {
                        assert!(Instant::now() < deadline);
                        let mut done = None;
                        let _ = ctx.run(Default::default(), |ctx| done = dialog.show(ctx));
                        assert!(dialog.error.is_empty(), "{}", dialog.error);
                        if done.is_some() || dialog.pending.is_none() {
                            return done;
                        }
                        thread::sleep(Duration::from_millis(10));
                    }
                };
                assert!(wait(&mut dialog).is_none());
                let preview = dialog.preview.as_ref().unwrap();
                assert!(
                    preview.citation.contains(citation) && preview.url.contains("#library-place=")
                );
                if confirm {
                    dialog.request(&ctx, id);
                    assert!(wait(&mut dialog).is_some());
                }
            }
        }
    }
}
