use eframe::egui;
use reader_core::{Fields, Result};
use roxmltree::Node;
use std::sync::{mpsc, Arc, Mutex};

pub type Engine = Arc<Mutex<reader_pdf::Document>>;
use std::{
    path::{Path, PathBuf},
    process::Command,
};
pub struct Pdf {
    pub path: PathBuf,
    pub fields: Fields,
    pub count: usize,
    pub details_loaded: bool,
    details_job: Option<mpsc::Receiver<Fields>>,
    contents_job: Option<mpsc::Receiver<Vec<(usize, String)>>>,
    pub engine: Option<Engine>,
    pub contents: Option<Vec<(usize, String)>>,
}
fn run(tool: &str, args: &[&str], path: &Path) -> Result<Vec<u8>> {
    let output = Command::new(tool)
        .args(args)
        .arg(path)
        .output()
        .map_err(|e| {
            format!("Could not run {tool}. Install Poppler and put its tools on PATH. {e}")
        })?;
    if !output.status.success() {
        return Err(String::from_utf8_lossy(&output.stderr).trim().to_owned());
    }
    Ok(output.stdout)
}
impl Pdf {
    pub fn open(path: &Path) -> Result<Self> {
        let library = reader_pdf::desktop_library()?;
        if library.is_file() {
            let file = std::fs::File::open(path).map_err(|e| e.to_string())?;
            let document = reader_pdf::Document::from_file(file, &library)?;
            return Ok(Self {
                path: path.into(),
                count: document.count,
                fields: document.fields.clone(),
                engine: Some(std::sync::Arc::new(std::sync::Mutex::new(document))),
                details_loaded: false,
                details_job: None,
                contents_job: None,
                contents: None,
            });
        }
        let info = run("pdfinfo", &["-enc", "UTF-8"], path)?;
        let fields: Fields = String::from_utf8_lossy(&info)
            .lines()
            .filter_map(|l| l.split_once(':'))
            .map(|(k, v)| (k.to_owned(), v.trim().to_owned()))
            .collect();
        let count = fields
            .iter()
            .find(|(k, _)| k == "Pages")
            .and_then(|(_, v)| v.parse().ok())
            .filter(|&n| n > 0)
            .ok_or("Could not read PDF page count")?;
        Ok(Self {
            path: path.to_owned(),
            fields,
            count,
            details_loaded: false,
            details_job: None,
            contents_job: None,
            engine: None,
            contents: None,
        })
    }
    pub fn load_contents(&mut self, ctx: &egui::Context) {
        if self.contents.is_some() {
            return;
        }
        if let Some(job) = &self.contents_job {
            match job.try_recv() {
                Ok(items) => self.contents = Some(items),
                Err(mpsc::TryRecvError::Disconnected) => self.contents = Some(Vec::new()),
                Err(mpsc::TryRecvError::Empty) => return,
            }
            self.contents_job = None;
        } else {
            let engine = self.engine.clone();
            let ctx = ctx.clone();
            let (send, recv) = mpsc::channel();
            self.contents_job = Some(recv);
            std::thread::spawn(move || {
                let list = engine
                    .as_ref()
                    .and_then(|e| e.lock().ok())
                    .map(|doc| doc.contents().to_vec())
                    .unwrap_or_default();
                let _ = send.send(list);
                ctx.request_repaint();
            });
        }
    }

    pub fn load_details(&mut self, ctx: &egui::Context) {
        if self.details_loaded {
            return;
        }
        if let Some(job) = &self.details_job {
            match job.try_recv() {
                Ok(fields) => self.fields = fields,
                Err(mpsc::TryRecvError::Disconnected) => (),
                Err(mpsc::TryRecvError::Empty) => return,
            }
            self.details_loaded = true;
            self.details_job = None;
        } else {
            let engine = self.engine.clone();
            let path = self.path.clone();
            let mut fields = self.fields.clone();
            let ctx = ctx.clone();
            let (send, recv) = mpsc::channel();
            self.details_job = Some(recv);
            std::thread::spawn(move || {
                if let Some(engine) = engine {
                    let metadata = engine.lock().ok().map(|doc| doc.metadata_reader());
                    if let Some(metadata) = metadata {
                        fields = metadata.read(&fields);
                    }
                } else {
                    Self::poppler_details(&path, &mut fields);
                }
                let _ = send.send(fields);
                ctx.request_repaint();
            });
        }
    }

    fn poppler_details(path: &Path, fields: &mut Fields) {
        if let Ok(extra) = run("pdfinfo", &["-custom", "-enc", "UTF-8"], path) {
            for line in String::from_utf8_lossy(&extra).lines() {
                if let Some((key, value)) = line.split_once(':') {
                    let pair = (key.into(), value.trim().into());
                    if !fields.contains(&pair) {
                        fields.push(pair)
                    }
                }
            }
        }
        if let Ok(bytes) = run("pdfinfo", &["-meta"], path) {
            if let Ok(tree) = roxmltree::Document::parse(&String::from_utf8_lossy(&bytes)) {
                for node in tree.descendants().filter(|n| n.has_tag_name("Description")) {
                    for attr in node.attributes().filter(|a| a.name() != "about") {
                        fields.push((attr.name().into(), attr.value().into()));
                    }
                    for field in node.children().filter(Node::is_element) {
                        let values: Vec<_> = field
                            .descendants()
                            .filter(Node::is_text)
                            .filter_map(|n| n.text())
                            .map(str::trim)
                            .filter(|s| !s.is_empty())
                            .collect();
                        if !values.is_empty() {
                            fields.push((field.tag_name().name().into(), values.join(" · ")))
                        }
                    }
                }
            }
        }
    }
    pub fn render(path: &Path, page: usize) -> Result<eframe::egui::ColorImage> {
        let n = (page + 1).to_string();
        let data = run(
            "pdftoppm",
            &["-f", &n, "-l", &n, "-singlefile", "-scale-to", "2000"],
            path,
        )?;
        // pdftoppm emits binary RGB (P6) by default. Keep the raster lossless
        // without paying PNG compression and decompression costs on every turn.
        let rgb = image::load_from_memory_with_format(&data, image::ImageFormat::Pnm)
            .map_err(|e| e.to_string())?
            .into_rgb8();
        Ok(eframe::egui::ColorImage::from_rgb(
            [rgb.width() as usize, rgb.height() as usize],
            rgb.as_raw(),
        ))
    }
}
