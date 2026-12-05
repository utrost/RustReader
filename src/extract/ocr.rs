use crate::{
    book::Engine,
    ocr_engine::{Config, Installed},
};
use eframe::egui;
use reader_core::{
    ocr::{Page, Pages},
    Result,
};
use std::{
    io::{Read, Seek, Write},
    process::Stdio,
    sync::{
        atomic::{AtomicBool, AtomicUsize, Ordering},
        mpsc, Arc,
    },
    time::Duration,
};

pub(crate) fn recognize(
    config: &Config,
    bytes: &[u8],
    lang: &str,
    cancel: &AtomicBool,
) -> Result<Page> {
    let mut image = tempfile::NamedTempFile::new().map_err(|e| e.to_string())?;
    image.write_all(bytes).map_err(|e| e.to_string())?;
    let mut output = tempfile::tempfile().map_err(|e| e.to_string())?;
    let mut error = tempfile::tempfile().map_err(|e| e.to_string())?;
    let mut child = config
        .recognize(image.path())?
        .args(["-l", lang, "--psm", "3", "-c", "tessedit_create_hocr=1"])
        .stdout(Stdio::from(output.try_clone().map_err(|e| e.to_string())?))
        .stderr(Stdio::from(error.try_clone().map_err(|e| e.to_string())?))
        .spawn()
        .map_err(|e| {
            format!(
                "Could not start Tesseract. Install Tesseract and the selected language data. {e}"
            )
        })?;
    let status = loop {
        if cancel.load(Ordering::Acquire) {
            let _ = child.kill();
            let _ = child.wait();
            return Err("OCR cancelled".into());
        }
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) => std::thread::sleep(Duration::from_millis(32)),
            Err(e) => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(e.to_string());
            }
        }
    };
    if !status.success() {
        error.rewind().map_err(|e| e.to_string())?;
        let mut message = String::new();
        error
            .take(8192)
            .read_to_string(&mut message)
            .map_err(|e| e.to_string())?;
        return Err(format!("Tesseract ({lang}): {}", message.trim()));
    }
    output.rewind().map_err(|e| e.to_string())?;
    let mut html = String::new();
    output
        .take(16 * 1024 * 1024)
        .read_to_string(&mut html)
        .map_err(|e| e.to_string())?;
    Page::from_hocr(&html, lang)
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Entry {
    Extract,
    MissingPages,
    PageImages,
}

struct Setup {
    engine: Engine,
    count: usize,
    first: usize,
    last: usize,
    language: &'static str,
    review: bool,
    include_embedded: bool,
    probe: Option<Probe>,
}
struct Probe {
    config: Config,
    pending: mpsc::Receiver<Result<Installed>>,
    answer: Option<Result<Installed>>,
}
impl Probe {
    fn new(ctx: &egui::Context, config: Config) -> Self {
        let work = config.clone();
        Self {
            config,
            pending: super::worker(ctx, move || work.inspect()),
            answer: None,
        }
    }
    fn poll(&mut self) {
        if self.answer.is_some() {
            return;
        }
        self.answer = match self.pending.try_recv() {
            Ok(answer) => Some(answer),
            Err(mpsc::TryRecvError::Disconnected) => {
                Some(Err("Language detection stopped.".into()))
            }
            Err(mpsc::TryRecvError::Empty) => None,
        };
    }
}
struct Job {
    cancel: Arc<AtomicBool>,
    current: Arc<AtomicUsize>,
    first: usize,
    last: usize,
    result: mpsc::Receiver<Result<(Option<usize>, String)>>,
}
impl Drop for Job {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Release);
    }
}

#[derive(Default)]
pub(super) struct Recognition {
    setup: Option<Setup>,
    job: Option<Job>,
    message: String,
    language: Option<&'static str>,
}
impl Recognition {
    pub fn running(&self) -> bool {
        self.job.is_some()
    }
    pub fn active(&self) -> bool {
        self.setup.is_some()
    }
    pub fn button(
        &mut self,
        ui: &mut egui::Ui,
        engine: &Engine,
        first: usize,
        last: usize,
        count: usize,
        entry: Entry,
    ) {
        if ui
            .add_enabled(
                self.job.is_none(),
                egui::Button::new(if entry == Entry::PageImages {
                    "Recognize text in page images…"
                } else {
                    "Recognize scanned pages…"
                }),
            )
            .clicked()
        {
            self.setup = Some(Setup {
                engine: engine.clone(),
                count,
                first: first + 1,
                last: last + 1,
                language: self.language.unwrap_or("eng"),
                review: entry == Entry::Extract,
                include_embedded: entry == Entry::PageImages,
                probe: None,
            });
            self.message.clear();
            ui.close_menu();
        }
    }
    fn start(&mut self, ctx: &egui::Context, s: Setup, pages: Pages, config: Config) {
        let cancel = Arc::new(AtomicBool::new(false));
        let running = cancel.clone();
        let current = Arc::new(AtomicUsize::new(s.first));
        let progress = current.clone();
        let wake = ctx.clone();
        let (first, last) = (s.first, s.last);
        let result = super::worker(ctx, move || {
            let mut recognized = 0;
            let mut skipped = 0;
            let mut blank = 0;
            for n in s.first..=s.last {
                if running.load(Ordering::Acquire) {
                    break;
                }
                progress.store(n, Ordering::Release);
                wake.request_repaint();
                let page = n - 1;
                let (image, has_embedded) = {
                    let doc = s.engine.lock().map_err(|e| e.to_string())?;
                    let has_embedded = !doc.search_text(page)?.trim().is_empty();
                    if s.first != s.last
                        && !pages.needs_recognition(
                            page,
                            has_embedded,
                            s.language,
                            s.include_embedded,
                        )
                    {
                        skipped += 1;
                        continue;
                    }
                    (doc.page_png(page)?, has_embedded)
                };
                match recognize(&config, &image, s.language, &running) {
                    Ok(mut result) => {
                        result.use_for_embedded = has_embedded.then(|| {
                            s.include_embedded
                                || pages
                                    .get(page)
                                    .is_some_and(|p| p.use_for_embedded == Some(true))
                        });
                        pages.put(page, result);
                        recognized += 1;
                    }
                    Err(_) if running.load(Ordering::Acquire) => break,
                    Err(e) if e == "OCR found no words on this page." => {
                        blank += 1;
                    }
                    Err(e) => return Err(format!("Page {n}: {e}")),
                }
            }
            let stopped = running.load(Ordering::Acquire);
            let status = if stopped {
                "OCR cancelled"
            } else {
                "OCR complete"
            };
            Ok(((s.review && s.first==s.last && recognized==1).then_some(s.first-1),format!("{status} · {recognized} recognized · {skipped} already searchable · {blank} blank")))
        });
        self.job = Some(Job {
            cancel,
            current,
            first,
            last,
            result,
        });
    }
    pub fn has_status(&self) -> bool {
        self.job.is_some() || !self.message.is_empty()
    }
    pub fn status(&mut self, ui: &mut egui::Ui) {
        if let Some(job) = &self.job {
            ui.spinner();
            super::progress::display(
                ui,
                "OCR",
                "page",
                job.first,
                job.current.load(Ordering::Acquire),
                job.last,
            );
            if ui.button("Cancel OCR").clicked() {
                job.cancel.store(true, Ordering::Release);
            }
        } else if !self.message.is_empty() {
            ui.label(&self.message);
            if ui.small_button("Dismiss").clicked() {
                self.message.clear();
            }
        }
    }
    pub fn poll(
        &mut self,
        ctx: &egui::Context,
        pages: &Pages,
        options: &mut crate::options::Options,
    ) -> Result<Option<usize>> {
        if let Some(result) = self.job.as_ref().and_then(|j| j.result.try_recv().ok()) {
            self.job = None;
            let (page, message) = result?;
            self.message = message;
            return Ok(page);
        }
        if let Some(s) = &mut self.setup {
            let mut start = false;
            let mut cancel = false;
            let modal = egui::Modal::new("recognize scan".into()).show(ctx, |ui| {
                ui.heading("Recognize scanned pages");
                ui.horizontal(|ui| {
                    for (label, v) in [("From", &mut s.first), ("Through", &mut s.last)] {
                        let caption = ui.label(label);
                        ui.add(egui::DragValue::new(v).range(1..=s.count))
                            .labelled_by(caption.id);
                    }
                });
                if s.probe.as_ref().is_none_or(|p|p.config!=options.ocr) {
                    s.probe=Some(Probe::new(ctx,options.ocr.clone()));
                }
                let probe=s.probe.as_mut().unwrap();
                probe.poll();
                let mut recheck=false;
                let installed=probe.answer.as_ref().and_then(|a|a.as_ref().ok());
                if let Some(info)=installed {
                    if !info.supports(s.language) {s.language=if info.english {"eng"}else{"deu"};}
                    if !(info.english && info.german) {
                        let needed=match (info.english,info.german){(true,false)=>"deu.traineddata",(false,true)=>"eng.traineddata",_=>"eng.traineddata or deu.traineddata"};
                        ui.label(format!("To enable the missing language, install {needed} or choose its folder in OCR setup.")).on_hover_text(info.path.display().to_string());
                    }
                } else if let Some(Err(message))=&probe.answer {
                    ui.colored_label(ui.visuals().error_fg_color,message);
                } else {ui.label("Checking installed languages…");}
                ui.horizontal_wrapped(|ui|{
                    ui.label("Language");
                    for (code,label) in [("eng","English"),("deu","German"),("eng+deu","English + German")] {
                        ui.add_enabled_ui(installed.is_some_and(|i|i.supports(code)),|ui|ui.radio_value(&mut s.language,code,label));
                    }
                });
                let available=installed.is_some_and(|i|i.supports(s.language));
                if !available || installed.is_some_and(|i|!(i.english && i.german)) {recheck=ui.small_button("Check again").clicked();}
                if let Err(e)=options.ocr_setup(ui){ui.colored_label(ui.visuals().error_fg_color,e.to_string());}
                let available=available && probe.config==options.ocr && !recheck;
                if recheck {s.probe=None;}
                ui.checkbox(&mut s.include_embedded,"Use OCR on pages with embedded text")
                    .on_hover_text("Use recognized words for Find, selection and export on these pages. Switch back from Extract.");
                if s.last < s.first {
                    ui.label("The end must follow the start.");
                }
                ui.horizontal(|ui| {
                    start = ui
                        .add_enabled(available && s.last >= s.first, egui::Button::new("Recognize"))
                        .clicked();
                    cancel = ui.button("Cancel").clicked();
                });
            });
            if start {
                let setup = self.setup.take().unwrap();
                self.language = Some(setup.language);
                self.start(ctx, setup, pages.clone(), options.ocr.clone());
            } else if cancel || modal.should_close() {
                self.setup = None;
            }
        }
        Ok(None)
    }
}
