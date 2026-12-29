use reader_core::record::{Name, Occurrence, Record, Report, Shape, Source};
use std::{
    fs::File,
    io::{self, BufWriter, Read, Write},
    path::Path,
};

#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Mode {
    Embedded,
    FrontMatter,
    Ocr,
}

pub(crate) fn read(path: &Path, mode: Mode) -> Result<Report, String> {
    let file = File::open(path).map_err(|e| e.to_string())?;
    let filename = path
        .file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned();
    Report::read(file, filename, |file| extract(file, path, mode))
}

pub(crate) fn extract(file: File, path: &Path, mode: Mode) -> Result<Record, String> {
    let ext = path
        .extension()
        .and_then(|s| s.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    let front = mode != Mode::Embedded;
    let record = match ext.as_str() {
        "epub" => {
            let mut r =
                reader_core::epub_record(file.try_clone().map_err(|e| e.to_string())?, front)?;
            if mode == Mode::Ocr {
                let mut archive = zip::ZipArchive::new(file).map_err(|e| e.to_string())?;
                let mut candidates = Vec::new();
                for o in &r.occurrences {
                    let Source::EpubFrontMatter { package, member } = &o.source else {
                        continue;
                    };
                    let Shape::Text(image) = &o.value else {
                        continue;
                    };
                    if !matches!(o.field.local.as_str(), "img" | "image") {
                        continue;
                    }
                    let image_only = r.occurrences.iter().any(|body| {
                        let same_member=matches!(&body.source,Source::EpubFrontMatter{package:p,member:m} if m==member && p==package);
                        same_member && body.field.local=="body" && matches!(&body.value,Shape::Text(s) if s.trim().is_empty())
                    });
                    if image_only || member.to_lowercase().contains("titlepage") {
                        let candidate = (package.clone(), image.clone());
                        if !candidates.contains(&candidate) {
                            candidates.push(candidate)
                        }
                    }
                }
                for (package, member) in candidates {
                    let image = (|| {
                        let f = archive.by_name(&member).map_err(|e| e.to_string())?;
                        if f.size() > 48 << 20 {
                            return Err("Image exceeds 48 MiB".into());
                        }
                        let mut bytes = Vec::new();
                        f.take((48 << 20) + 1)
                            .read_to_end(&mut bytes)
                            .map_err(|e| e.to_string())?;
                        if bytes.len() > 48 << 20 {
                            return Err("Image exceeds 48 MiB".into());
                        }
                        Ok(bytes)
                    })();
                    ocr(&mut r, Source::EpubFrontMatter { package, member }, image);
                }
                r.normalize();
            }
            r
        }
        "pdf" => {
            let doc = reader_pdf::Document::from_file(file, &reader_pdf::desktop_library()?)?;
            let mut r = doc.metadata_record(front)?;
            if mode == Mode::Ocr {
                let pages: Vec<_> = r
                    .occurrences
                    .iter()
                    .filter_map(|o| match o.source {
                        Source::PdfFrontMatter { page } if o.error.is_some() => Some(page),
                        _ => None,
                    })
                    .collect();
                for page in pages {
                    ocr(
                        &mut r,
                        Source::PdfFrontMatter { page },
                        doc.page_png(page - 1),
                    );
                }
                r.normalize();
            }
            r
        }
        "cbz" | "cbr" | "rar" => {
            if front {
                return Err("Front-matter and OCR reports require an EPUB or PDF".into());
            }
            reader_core::comic::Comic::from_file(file, ext == "cbz", None)?.metadata_record()
        }
        _ => return Err("Expected an EPUB, PDF, CBZ or CBR file".into()),
    };
    Ok(record)
}
fn ocr(record: &mut Record, source: Source, image: Result<Vec<u8>, String>) {
    let psm = if matches!(source, Source::EpubFrontMatter { .. }) {
        "3"
    } else {
        "6"
    };
    let result = image.and_then(|bytes| recognize(&bytes, None, psm));
    let mut field = Occurrence::new(
        source,
        Name::new(None, "ocr_text"),
        Shape::Text(String::new()),
    );
    match result {
        Ok(text) => field.value = Shape::Text(text),
        Err(e) => field.error = Some(e),
    }
    record.push(field);
}
pub fn recognize(bytes: &[u8], language: Option<&str>, psm: &str) -> Result<String, String> {
    let mut file = tempfile::NamedTempFile::new().map_err(|e| e.to_string())?;
    file.write_all(bytes).map_err(|e| e.to_string())?;
    let mut cmd = crate::options::Options::load().ocr.recognize(file.path())?;
    cmd.args(["--psm", psm]);
    if let Some(lang) = language {
        cmd.args(["-l", lang]);
    }
    let output = cmd
        .output()
        .map_err(|e| format!("Could not run Tesseract: {e}"))?;
    if !output.status.success() {
        return Err(String::from_utf8_lossy(&output.stderr).trim().into());
    }
    String::from_utf8(output.stdout).map_err(|e| e.to_string())
}

pub fn run() -> Result<(), String> {
    let mut files = std::env::args_os().skip(2).peekable();
    let mode = match files.peek().and_then(|s| s.to_str()) {
        Some("--front-matter") => {
            files.next();
            Mode::FrontMatter
        }
        Some("--ocr") => {
            files.next();
            Mode::Ocr
        }
        _ => Mode::Embedded,
    };
    if files.peek().is_none() {
        return Err("Usage: rustreader --metadata-json [--front-matter | --ocr] FILE…".into());
    }
    let mut output = BufWriter::new(io::stdout().lock());
    let mut failed = false;
    for file in files {
        let path = Path::new(&file);
        match read(path, mode) {
            Ok(report) => serde_json::to_writer(&mut output, &report).map_err(|e| e.to_string())?,
            Err(e) => {
                failed = true;
                let filename = path.file_name().unwrap_or_default().to_string_lossy();
                let error = serde_json::json!({"filename":filename,"error":e});
                serde_json::to_writer(&mut output, &error).map_err(|e| e.to_string())?;
            }
        }
        writeln!(output).map_err(|e| e.to_string())?;
    }
    output.flush().map_err(|e| e.to_string())?;
    if failed {
        Err("One or more metadata reports failed".into())
    } else {
        Ok(())
    }
}
