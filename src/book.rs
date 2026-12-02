use percent_encoding::percent_decode_str;
use roxmltree::{Document, Node};
use std::{
    collections::HashMap,
    fs::File,
    io::Read,
    path::{Path, PathBuf},
    process::Command,
};
use zip::ZipArchive;

pub type Result<T> = std::result::Result<T, String>;
pub type Fields = Vec<(String, String)>;

fn xml(text: &str) -> Result<Document<'_>> {
    Document::parse_with_options(
        text,
        roxmltree::ParsingOptions {
            allow_dtd: true,
            ..Default::default()
        },
    )
    .map_err(|e| e.to_string())
}
fn content(node: Node<'_, '_>) -> String {
    node.descendants()
        .filter(Node::is_text)
        .filter_map(|n| n.text())
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}
fn entry(zip: &mut ZipArchive<File>, path: &str) -> Result<String> {
    let file = zip.by_name(path).map_err(|e| format!("{path}: {e}"))?;
    let mut text = String::new();
    const LIMIT: u64 = 64 * 1024 * 1024;
    file.take(LIMIT + 1)
        .read_to_string(&mut text)
        .map_err(|e| e.to_string())?;
    if text.len() as u64 > LIMIT {
        return Err(format!("Chapter exceeds 64 MiB: {path}"));
    }
    Ok(text)
}
fn relative(base: &str, href: &str) -> Result<String> {
    let decoded = percent_decode_str(href.split('#').next().unwrap_or(""))
        .decode_utf8()
        .map_err(|e| e.to_string())?;
    let mut parts: Vec<_> = base.split('/').collect();
    parts.pop();
    for part in decoded.split('/') {
        match part {
            "" | "." => (),
            ".." => {
                parts.pop().ok_or("Invalid parent path in EPUB")?;
            }
            _ => parts.push(part),
        }
    }
    Ok(parts.join("/"))
}
pub struct Epub {
    archive: ZipArchive<File>,
    pub chapters: Vec<(String, String)>,
    pub fields: Fields,
}
impl Epub {
    pub fn open(path: &Path) -> Result<Self> {
        let mut archive = ZipArchive::new(File::open(path).map_err(|e| e.to_string())?)
            .map_err(|e| e.to_string())?;
        let container = entry(&mut archive, "META-INF/container.xml")?;
        let container = xml(&container)?;
        let package = container
            .descendants()
            .find(|n| n.has_tag_name("rootfile"))
            .and_then(|n| n.attribute("full-path"))
            .ok_or("Missing EPUB package")?;
        let opf = entry(&mut archive, package)?;
        let doc = xml(&opf)?;
        let mut fields = Vec::new();
        if let Some(meta) = doc.descendants().find(|n| n.has_tag_name("metadata")) {
            for n in meta.children().filter(Node::is_element) {
                let key = n
                    .attribute("property")
                    .or(n.attribute("name"))
                    .unwrap_or(n.tag_name().name());
                let value = n
                    .attribute("content")
                    .map(str::to_owned)
                    .unwrap_or_else(|| content(n));
                if !value.is_empty() {
                    fields.push((key.into(), value))
                }
            }
        }
        let mut items = HashMap::new();
        let mut navigation = None;
        for n in doc.descendants().filter(|n| n.has_tag_name("item")) {
            if let (Some(id), Some(href)) = (n.attribute("id"), n.attribute("href")) {
                let resolved = relative(package, href)?;
                if n.attribute("properties")
                    .unwrap_or("")
                    .split_whitespace()
                    .any(|p| p == "nav")
                    || n.attribute("media-type") == Some("application/x-dtbncx+xml")
                {
                    navigation = Some(resolved.clone())
                }
                items.insert(id, resolved);
            }
        }
        let mut labels = HashMap::new();
        if let Some(nav) = navigation {
            if let Ok(text) = entry(&mut archive, &nav) {
                if let Ok(tree) = xml(&text) {
                    for n in tree.descendants().filter(Node::is_element) {
                        let link = if n.has_tag_name("a") {
                            n.attribute("href").map(|href| (href, content(n)))
                        } else if n.has_tag_name("navPoint") {
                            n.children()
                                .find(|x| x.has_tag_name("content"))
                                .and_then(|x| x.attribute("src"))
                                .zip(
                                    n.children()
                                        .find(|x| x.has_tag_name("navLabel"))
                                        .map(content),
                                )
                        } else {
                            None
                        };
                        if let Some((href, label)) = link {
                            if let Ok(path) = relative(&nav, href) {
                                labels.entry(path).or_insert(label);
                            }
                        }
                    }
                }
            }
        }
        let chapters: Vec<_> = doc
            .descendants()
            .filter(|n| n.has_tag_name("itemref"))
            .filter_map(|n| items.get(n.attribute("idref")?))
            .map(|path| {
                (
                    path.clone(),
                    labels
                        .get(path)
                        .cloned()
                        .unwrap_or_else(|| path.rsplit('/').next().unwrap_or(path).to_owned()),
                )
            })
            .collect();
        if chapters.is_empty() {
            return Err("EPUB has no readable spine entries".into());
        }
        Ok(Self {
            archive,
            chapters,
            fields,
        })
    }
    pub fn passages(&mut self, chapter: usize) -> Result<Vec<String>> {
        let text = entry(&mut self.archive, &self.chapters[chapter].0)?;
        let doc = xml(&text)?;
        let body = doc
            .descendants()
            .find(|n| n.has_tag_name("body"))
            .ok_or("Chapter has no body")?;
        let mut paragraphs = Vec::new();
        let mut paragraph = String::new();
        fn walk(n: Node<'_, '_>, out: &mut Vec<String>, buf: &mut String) {
            if n.is_text() {
                buf.push_str(n.text().unwrap_or(""));
                return;
            }
            let tag = n.tag_name().name();
            if matches!(tag, "script" | "style") {
                return;
            }
            let block = matches!(
                tag,
                "p" | "div"
                    | "section"
                    | "br"
                    | "li"
                    | "tr"
                    | "blockquote"
                    | "h1"
                    | "h2"
                    | "h3"
                    | "h4"
                    | "h5"
                    | "h6"
            );
            fn flush(out: &mut Vec<String>, buf: &mut String) {
                let line = buf.split_whitespace().collect::<Vec<_>>().join(" ");
                if !line.is_empty() {
                    out.push(line)
                }
                buf.clear()
            }
            if block {
                flush(out, buf)
            }
            if tag == "img" {
                if let Some(alt) = n.attribute("alt") {
                    buf.push_str(alt)
                }
            }
            for child in n.children() {
                walk(child, out, buf)
            }
            if block {
                flush(out, buf)
            }
        }
        walk(body, &mut paragraphs, &mut paragraph);
        if !paragraph.trim().is_empty() {
            paragraphs.push(paragraph)
        }
        let mut pages = Vec::new();
        let mut page = String::new();
        for para in paragraphs {
            for word in para.split_whitespace() {
                if page.len() + word.len() > 1150 && !page.is_empty() {
                    pages.push(std::mem::take(&mut page))
                }
                if !page.is_empty() && !page.ends_with('\n') {
                    page.push(' ')
                }
                page.push_str(word);
            }
            page.push_str("\n\n");
        }
        if !page.trim().is_empty() {
            pages.push(page)
        }
        if pages.is_empty() {
            pages.push("[This chapter contains no readable text.]".into())
        }
        Ok(pages)
    }
}
pub struct Pdf {
    pub path: PathBuf,
    pub fields: Fields,
    pub count: usize,
    details_loaded: bool,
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
        })
    }
    pub fn load_details(&mut self) {
        if self.details_loaded {
            return;
        }
        self.details_loaded = true;
        if let Ok(extra) = run("pdfinfo", &["-custom", "-enc", "UTF-8"], &self.path) {
            for line in String::from_utf8_lossy(&extra).lines() {
                if let Some((key, value)) = line.split_once(':') {
                    let pair = (key.into(), value.trim().into());
                    if !self.fields.contains(&pair) {
                        self.fields.push(pair)
                    }
                }
            }
        }
        if let Ok(bytes) = run("pdfinfo", &["-meta"], &self.path) {
            if let Ok(tree) = xml(&String::from_utf8_lossy(&bytes)) {
                for node in tree.descendants().filter(|n| n.has_tag_name("Description")) {
                    for attr in node.attributes().filter(|a| a.name() != "about") {
                        self.fields.push((attr.name().into(), attr.value().into()));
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
                            self.fields
                                .push((field.tag_name().name().into(), values.join(" · ")))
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

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    #[test]
    fn follows_spine_and_preserves_metadata_and_inline_text() {
        let temp = tempfile::NamedTempFile::new().unwrap();
        let mut archive = zip::ZipWriter::new(temp.reopen().unwrap());
        for (path,text) in [
            ("META-INF/container.xml","<container><rootfile full-path='OPS/book.opf'/></container>"),
            ("OPS/book.opf","<package><metadata><title>Gärten</title><meta name='custom' content='Botanik'/></metadata><manifest><item id='one' href='../Text/Fr%C3%BChling.xhtml'/><item id='nav' properties='nav' href='nav.xhtml'/></manifest><spine><itemref idref='one'/></spine></package>"),
            ("OPS/nav.xhtml","<html><body><nav><a href='../Text/Fr%C3%BChling.xhtml#start'>Erstes Kapitel</a></nav></body></html>"),
            ("Text/Frühling.xhtml","<html><body><p>Ein <em>grünes</em> Blatt.</p><p>Zwei Bäume.</p></body></html>"),
        ]{
            archive.start_file(path,zip::write::SimpleFileOptions::default()).unwrap();
            archive.write_all(text.as_bytes()).unwrap();
        }
        archive.finish().unwrap();
        let mut epub = Epub::open(temp.path()).unwrap();
        assert_eq!(epub.chapters[0].1, "Erstes Kapitel");
        assert!(epub.fields.contains(&("custom".into(), "Botanik".into())));
        assert_eq!(
            epub.passages(0).unwrap()[0].trim(),
            "Ein grünes Blatt.\n\nZwei Bäume."
        );
    }
}
