mod catalog;
mod chapter_text;
pub mod citation;
pub mod comic;
pub mod dictionary;
mod embedded_fields;
mod epub_record;
mod front_matter;
pub mod markdown;
mod metadata;
pub mod record;
pub use epub_record::epub_record;
pub mod editing;
pub mod extraction;
mod navigation;
pub mod ocr;
mod progress;
mod publisher;
pub mod saved_searches;
pub mod search;
pub mod search_cache;
mod search_text;
pub use progress::book_percent;
mod solid;
pub use chapter_text::{Span, TextStyle};
pub use navigation::{Link, TocEntry};
mod illustration;
pub use illustration::{page_items, Figure, Resources};
use percent_encoding::percent_decode_str;
use roxmltree::Node;
use std::{collections::HashMap, fs::File, io::Read, path::Path};
use zip::ZipArchive;

pub type Result<T> = std::result::Result<T, String>;
pub type Fields = Vec<(String, String)>;

mod xhtml;
mod xml_decode;
use xhtml::Xml;

fn content(node: Node<'_, '_>) -> String {
    node.descendants()
        .filter(Node::is_text)
        .filter_map(|n| n.text())
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}
fn entry(zip: &mut ZipArchive<File>, path: &str) -> Result<Xml> {
    let file = zip.by_name(path).map_err(|e| format!("{path}: {e}"))?;
    let mut bytes = Vec::new();
    const LIMIT: u64 = 64 * 1024 * 1024;
    file.take(LIMIT + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| e.to_string())?;
    if bytes.len() as u64 > LIMIT {
        return Err(format!("Chapter exceeds 64 MiB: {path}"));
    }
    Ok(Xml::new(
        xml_decode::decode(bytes).map_err(|e| format!("{path}: {e}"))?,
    ))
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
#[derive(Default)]
struct SearchText {
    bytes: usize,
    chapters: HashMap<usize, std::sync::Arc<str>>,
}

#[derive(Default)]
struct SourceTargets {
    previous_page: Option<String>,
    sections: Vec<(String, String)>,
    pages: Vec<(String, String)>,
}

pub struct Epub {
    markdown: Option<Chapter>,
    search: std::sync::Mutex<SearchText>,
    pub resources: Resources,
    pub chapters: Vec<(String, String)>,
    pub contents: Vec<TocEntry>,
    spine_index: HashMap<String, usize>,
    source_targets: HashMap<usize, SourceTargets>,
    pub fields: Fields,
}
impl Epub {
    pub fn open(path: &Path) -> Result<Self> {
        Self::from_file(File::open(path).map_err(|e| e.to_string())?)
    }
    pub fn from_file(file: File) -> Result<Self> {
        let mut archive = ZipArchive::new(file).map_err(|e| e.to_string())?;
        let container = entry(&mut archive, "META-INF/container.xml")?;
        let container = container.parse()?;
        let package = container
            .descendants()
            .find(|n| n.has_tag_name("rootfile"))
            .and_then(|n| n.attribute("full-path"))
            .ok_or("Missing EPUB package")?;
        let opf = entry(&mut archive, package)?;
        let doc = opf.parse()?;
        let fields = epub_record::reader_fields(
            doc.root_element(),
            package,
            metadata::read(doc.root_element()),
        );
        let mut items = HashMap::new();
        let mut nav = None;
        let mut ncx = None;
        for n in doc.descendants().filter(|n| n.has_tag_name("item")) {
            if let (Some(id), Some(href)) = (n.attribute("id"), n.attribute("href")) {
                let Ok(resolved) = relative(package, href) else {
                    continue;
                };
                if n.attribute("properties")
                    .unwrap_or("")
                    .split_whitespace()
                    .any(|p| p == "nav")
                {
                    nav = Some(resolved.clone());
                } else if n.attribute("media-type") == Some("application/x-dtbncx+xml") {
                    ncx = Some(resolved.clone());
                }
                items.insert(id, resolved);
            }
        }
        let mut chapters: Vec<_> = doc
            .descendants()
            .filter(|n| n.has_tag_name("itemref"))
            .filter_map(|n| items.get(n.attribute("idref")?))
            .map(|path| {
                (
                    path.clone(),
                    path.rsplit('/').next().unwrap_or(path).to_owned(),
                )
            })
            .collect();
        let mut spine_index = HashMap::new();
        for (i, (file, _)) in chapters.iter().enumerate() {
            spine_index.entry(file.clone()).or_insert(i);
        }
        let mut contents = Vec::new();
        let mut printed = Vec::new();
        for path in [nav, ncx].into_iter().flatten() {
            let (toc, pages) = navigation::read(&mut archive, &path, &spine_index);
            if contents.is_empty() {
                contents = toc;
            }
            if printed.is_empty() {
                printed = pages;
            }
            if !contents.is_empty() && !printed.is_empty() {
                break;
            }
        }
        let mut source_targets = HashMap::<_, SourceTargets>::new();
        for entry in &contents {
            source_targets
                .entry(entry.chapter)
                .or_default()
                .sections
                .push((entry.fragment.clone(), entry.label.clone()));
        }
        // A print page can continue past a spine boundary before its next marker.
        let mut last_printed: Option<String> = None;
        let mut by_chapter = printed;
        by_chapter.sort_by_key(|e| e.chapter);
        let mut markers = by_chapter.into_iter().peekable();
        for index in 0..chapters.len() {
            if last_printed.is_some() {
                source_targets.entry(index).or_default().previous_page = last_printed.clone();
            }
            while markers.peek().is_some_and(|e| e.chapter == index) {
                let entry = markers.next().unwrap();
                last_printed = Some(entry.label.clone());
                source_targets
                    .entry(index)
                    .or_default()
                    .pages
                    .push((entry.fragment, entry.label));
            }
        }
        if contents.is_empty() {
            contents = chapters
                .iter()
                .enumerate()
                .map(|(chapter, (_, label))| TocEntry {
                    chapter,
                    label: label.clone(),
                    fragment: String::new(),
                    depth: 0,
                })
                .collect();
        } else {
            // Prefer a whole-chapter label over a subsection in the same spine item.
            let mut labels = HashMap::new();
            for entry in &contents {
                let replace = labels
                    .get(&entry.chapter)
                    .is_none_or(|(has_fragment, _)| *has_fragment && entry.fragment.is_empty());
                if replace {
                    labels.insert(
                        entry.chapter,
                        (!entry.fragment.is_empty(), entry.label.clone()),
                    );
                }
            }
            for (i, (_, label)) in labels {
                chapters[i].1 = label;
            }
        }
        if chapters.is_empty() {
            return Err("EPUB has no readable spine entries".into());
        }
        Ok(Self {
            markdown: None,
            search: Default::default(),
            resources: Resources(std::sync::Arc::new(std::sync::Mutex::new(archive))),
            chapters,
            contents,
            spine_index,
            source_targets,
            fields,
        })
    }
    pub fn search_text(&self, index: usize) -> Result<std::sync::Arc<str>> {
        if let Some(text) = self
            .search
            .lock()
            .map_err(|e| e.to_string())?
            .chapters
            .get(&index)
            .cloned()
        {
            return Ok(text);
        }
        let text: std::sync::Arc<str> = self.read_chapter(index, false)?.text.into();
        let mut stored = self.search.lock().map_err(|e| e.to_string())?;
        if let Some(other) = stored.chapters.get(&index) {
            return Ok(other.clone());
        }
        if stored.chapters.len() < 2048 && stored.bytes + text.len() <= 32 << 20 {
            stored.bytes += text.len();
            stored.chapters.insert(index, text.clone());
        }
        Ok(text)
    }

    pub fn chapter(&self, chapter: usize) -> Result<Chapter> {
        self.read_chapter(chapter, true)
    }

    fn read_chapter(&self, chapter: usize, styled: bool) -> Result<Chapter> {
        let (path, title) = self.chapters.get(chapter).ok_or("Invalid EPUB chapter")?;
        if let Some(chapter) = &self.markdown {
            return Ok(chapter.clone());
        }
        if illustration::is_image(path) {
            let mut chapter = Chapter::from_legacy(vec![title.clone()]);
            chapter.image_only = true;
            chapter.figures.push(Figure {
                path: path.clone(),
                label: title.clone(),
                offset: 0,
            });
            return Ok(chapter);
        }
        let text = entry(
            &mut *self.resources.0.lock().map_err(|e| e.to_string())?,
            path,
        )?;
        let doc = text.parse()?;
        let body = doc
            .descendants()
            .find(|n| n.has_tag_name("body"))
            .ok_or("Chapter has no body")?;
        let css = if styled {
            publisher::sheets(&doc, path, &self.resources)
        } else {
            String::new()
        };
        let mut parsed = chapter_text::parse(body, path, &self.spine_index, &css);
        let fallback = parsed
            .headings
            .first()
            .filter(|(start, _)| *start == 0)
            .and_then(|&(a, b)| parsed.text.get(a..b))
            .map(str::trim)
            .map(str::to_owned)
            .unwrap_or_else(|| format!("Chapter {}", chapter + 1));
        parsed.locations.sections.push((0, fallback));
        if let Some(targets) = self.source_targets.get(&chapter) {
            if let Some(previous) = &targets.previous_page {
                parsed.locations.pages.insert(0, (0, previous.clone()));
            }
            for (targets, labels) in [
                (&targets.sections, &mut parsed.locations.sections),
                (&targets.pages, &mut parsed.locations.pages),
            ] {
                for (fragment, label) in targets {
                    let at = if fragment.is_empty() {
                        Some(0)
                    } else {
                        parsed.anchors.get(fragment).copied()
                    };
                    if let Some(offset) = at {
                        labels.push((offset, label.clone()));
                    }
                }
            }
        }
        parsed.locations.pages.sort_by_key(|entry| entry.0);
        parsed.locations.sections.sort_by_key(|entry| entry.0);
        Ok(parsed)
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
        let epub = Epub::open(temp.path()).unwrap();
        assert!(std::sync::Arc::ptr_eq(
            &epub.search_text(0).unwrap(),
            &epub.search_text(0).unwrap()
        ));
        assert_eq!(epub.chapters[0].1, "Erstes Kapitel");
        assert!(epub.fields.contains(&("custom".into(), "Botanik".into())));
        assert_eq!(
            epub.chapter(0).unwrap().text.trim(),
            "Ein grünes Blatt.\n\nZwei Bäume."
        );
    }
}

// Keep old passage boundaries solely to translate positions from versions through 0.1.1.
#[derive(Default, Clone)]
pub struct Chapter {
    pub paper: Option<u32>,
    pub ink: Option<u32>,
    pub text: String,
    pub legacy_starts: Vec<usize>,
    pub figures: Vec<Figure>,
    pub image_only: bool,
    pub anchors: HashMap<String, usize>,
    pub spans: Vec<Span>,
    pub links: Vec<Link>,
    pub headings: Vec<(usize, usize)>,
    pub locations: citation::ChapterLocations,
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
            ..Default::default()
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

/// Keep a heading with its first line of prose when both can begin on the
/// next page. A heading taller than the viewport must still make progress.
pub fn heading_break(start: usize, candidate: usize, headings: &[(usize, usize)]) -> usize {
    let count = headings.partition_point(|&(begin, _)| begin < candidate);
    if let Some(&(begin, end)) = count.checked_sub(1).and_then(|i| headings.get(i)) {
        if start < begin && candidate <= end {
            return begin;
        }
    }
    candidate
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
    fn headings_travel_with_their_first_line_and_long_headings_advance() {
        let headings = [(10, 25), (50, 60)];
        assert_eq!(heading_break(0, 10, &headings), 10);
        assert_eq!(heading_break(0, 24, &headings), 10);
        assert_eq!(heading_break(0, 25, &headings), 10);
        assert_eq!(heading_break(10, 24, &headings), 24);
        assert_eq!(heading_break(0, 26, &headings), 26);
        assert_eq!(heading_break(40, 55, &headings), 50);
    }
    #[test]
    fn legacy_offsets_are_unicode_byte_boundaries() {
        let c = Chapter::from_legacy(vec!["Grün".into(), "Öl\n\n".into(), "Öl".into()]);
        assert_eq!(&c.text[c.legacy_offset(1)..], "Öl\n\nÖl");
        assert_eq!(&c.text[c.legacy_offset(2)..], "Öl");
    }
}

pub mod passage;
