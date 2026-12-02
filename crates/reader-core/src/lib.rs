pub mod comic;
use percent_encoding::percent_decode_str;
use roxmltree::{Document, Node};
use std::{collections::HashMap, fs::File, io::Read, path::Path};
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
        Self::from_file(File::open(path).map_err(|e| e.to_string())?)
    }
    pub fn from_file(file: File) -> Result<Self> {
        let mut archive = ZipArchive::new(file).map_err(|e| e.to_string())?;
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
    pub fn chapter(&mut self, chapter: usize) -> Result<Chapter> {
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
        Ok(Chapter::from_legacy(pages))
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
            epub.chapter(0).unwrap().text.trim(),
            "Ein grünes Blatt.\n\nZwei Bäume."
        );
    }
}

// Keep old passage boundaries solely to translate positions from versions through 0.1.1.
#[derive(Default)]
pub struct Chapter {
    pub text: String,
    pub legacy_starts: Vec<usize>,
}
impl Chapter {
    pub fn from_legacy(parts: Vec<String>) -> Self {
        let mut text = String::new();
        let mut starts = Vec::with_capacity(parts.len());
        for part in parts {
            if !text.is_empty() && !text.ends_with(char::is_whitespace) {
                text.push(' ')
            }
            starts.push(text.len());
            text.push_str(&part);
        }
        text.truncate(text.trim_end().len());
        Self {
            text,
            legacy_starts: starts,
        }
    }
    pub fn legacy_offset(&self, page: usize) -> usize {
        self.legacy_starts
            .get(page)
            .or(self.legacy_starts.last())
            .copied()
            .unwrap_or(0)
    }
}

/// End of the last complete measured line. A tiny viewport still advances one line.
/// Offsets use the caller's text units (UTF-8 bytes or Android UTF-16 indices).
pub fn fitted_end(lines: impl IntoIterator<Item = (usize, f32)>, height: f32) -> usize {
    let mut end = 0;
    for (offset, bottom) in lines {
        if end > 0 && bottom > height {
            break;
        }
        end = offset;
    }
    end
}

#[cfg(test)]
mod pagination_tests {
    use super::*;
    #[test]
    fn exact_fit_and_small_viewports() {
        let lines = [(4, 10.), (11, 20.), (14, 30.)];
        assert_eq!(fitted_end(lines, 20.), 11);
        assert_eq!(fitted_end(lines, 1.), 4);
    }
    #[test]
    fn legacy_offsets_are_unicode_byte_boundaries() {
        let c = Chapter::from_legacy(vec!["Grün".into(), "Öl\n\n".into(), "Öl".into()]);
        assert_eq!(&c.text[c.legacy_offset(1)..], "Öl\n\nÖl");
        assert_eq!(&c.text[c.legacy_offset(2)..], "Öl");
    }
}
