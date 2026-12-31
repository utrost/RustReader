//! Map a local Markdown file into the same paged text, locations and figures as EPUB.
use super::{Chapter, Epub, Figure, Link, Resources, Result, Span, TextStyle, TocEntry};
use pulldown_cmark::{CodeBlockKind, Event, Options, Parser, Tag, TagEnd};
use std::collections::{HashMap, HashSet};
use std::fs::File;
use std::io::{Read, Write};
use std::path::Path;
use zip::{write::SimpleFileOptions, ZipArchive, ZipWriter};

const SECTION: &str = "document.md";
const DOCUMENT_LIMIT: u64 = 8 << 20;
const IMAGE_LIMIT: u64 = 48 << 20;
const ASSET_LIMIT: u64 = 128 << 20;

pub fn is_markdown(path: &Path) -> bool {
    path.extension()
        .and_then(|s| s.to_str())
        .is_some_and(|s| s.eq_ignore_ascii_case("md") || s.eq_ignore_ascii_case("markdown"))
}

pub fn open(file: File, path: &Path) -> Result<Epub> {
    let dir = path
        .parent()
        .filter(|dir| !dir.as_os_str().is_empty())
        .unwrap_or(Path::new("."))
        .canonicalize()
        .map_err(err)?;
    let title = path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("Markdown");
    from_file(file, title, &std::env::temp_dir(), |relative| {
        let candidate = dir.join(relative).canonicalize().ok()?;
        if !candidate.starts_with(&dir) || !candidate.is_file() {
            return None;
        }
        File::open(candidate).ok()
    })
}

fn err(e: impl std::fmt::Display) -> String {
    e.to_string()
}

fn image_path(url: &str) -> Option<String> {
    let decoded = percent_encoding::percent_decode_str(url)
        .decode_utf8()
        .ok()?;
    if decoded.starts_with('/') || decoded.contains(['\\', ':', '\0']) {
        return None;
    }
    let mut parts = Vec::new();
    for part in decoded.split('/') {
        match part {
            "" | "." => (),
            ".." => {
                parts.pop()?;
            }
            p => parts.push(p),
        }
    }
    let name = parts.join("/");
    super::illustration::is_image(&name).then_some(name)
}

struct Assets<F> {
    zip: ZipWriter<File>,
    load: F,
    cache: HashMap<String, Option<String>>,
    count: usize,
    bytes: u64,
}

impl<F: FnMut(&str) -> Option<File>> Assets<F> {
    fn store(&mut self, suffix: &str, data: &[u8]) -> Result<String> {
        self.bytes += data.len() as u64;
        if self.bytes > ASSET_LIMIT {
            return Err("Markdown illustrations exceed 128 MiB".into());
        }
        let name = format!("figure-{}.{}", self.count, suffix);
        self.count += 1;
        self.zip
            .start_file(
                &name,
                SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored),
            )
            .map_err(err)?;
        self.zip.write_all(data).map_err(err)?;
        Ok(name)
    }

    fn image(&mut self, url: &str) -> Result<Option<String>> {
        if url.starts_with("data:image/")
            && url
                .split_once(',')
                .is_some_and(|(header, _)| header.ends_with(";base64"))
        {
            return Ok(Some(url.to_owned()));
        }
        let Some(path) = image_path(url) else {
            return Ok(None);
        };
        if let Some(name) = self.cache.get(&path) {
            return Ok(name.clone());
        }
        let mut bytes = Vec::new();
        let name = match (self.load)(&path) {
            Some(file)
                if file
                    .metadata()
                    .is_ok_and(|m| !m.is_dir() && m.len() <= IMAGE_LIMIT)
                    && (&file)
                        .take(IMAGE_LIMIT + 1)
                        .read_to_end(&mut bytes)
                        .is_ok()
                    && bytes.len() as u64 <= IMAGE_LIMIT =>
            {
                Some(self.store(path.rsplit('.').next().unwrap(), &bytes)?)
            }
            _ => None,
        };
        self.cache.insert(path, name.clone());
        Ok(name)
    }
}

fn append(c: &mut Chapter, text: &str, style: TextStyle) {
    if text.is_empty() {
        return;
    }
    let start = c.text.len();
    c.text.push_str(text);
    if style != TextStyle::default() {
        c.spans.push(Span {
            start,
            end: c.text.len(),
            style,
        });
    }
}
fn line(c: &mut Chapter) {
    if !c.text.is_empty() && !c.text.ends_with('\n') {
        c.text.push('\n');
    }
}
fn paragraph(c: &mut Chapter) {
    line(c);
    if !c.text.is_empty() && !c.text.ends_with("\n\n") {
        c.text.push('\n');
    }
}
fn figure(c: &mut Chapter, path: String, label: String) {
    c.figures.push(Figure {
        path,
        label: label.clone(),
        offset: c.text.len(),
    });
    c.text.push_str(&label);
}
fn slug(label: &str) -> String {
    label
        .to_lowercase()
        .chars()
        .filter_map(|ch| {
            if ch.is_alphanumeric() || matches!(ch, '-' | '_') {
                Some(ch)
            } else if ch.is_whitespace() {
                Some('-')
            } else {
                None
            }
        })
        .collect()
}

pub fn from_file(
    file: File,
    name: &str,
    scratch: &Path,
    load: impl FnMut(&str) -> Option<File>,
) -> Result<Epub> {
    let mut source = String::new();
    file.take(DOCUMENT_LIMIT + 1)
        .read_to_string(&mut source)
        .map_err(err)?;
    if source.len() as u64 > DOCUMENT_LIMIT {
        return Err("Markdown document exceeds 8 MiB".into());
    }
    let mut assets = Assets {
        zip: ZipWriter::new(tempfile::tempfile_in(scratch).map_err(err)?),
        load,
        cache: HashMap::new(),
        count: 0,
        bytes: 0,
    };
    let mut c = Chapter::default();
    let mut contents = Vec::new();
    let mut style = TextStyle::default();
    let mut styles = Vec::new();
    let mut lists = Vec::new();
    let mut title = None;
    let mut heading_start = 0;
    let mut ids = HashSet::new();
    let mut suffixes = HashMap::<String, usize>::new();
    let mut parser = Parser::new_ext(
        source.trim_start_matches('\u{feff}'),
        Options::ENABLE_TABLES | Options::ENABLE_TASKLISTS,
    );
    while let Some(event) = parser.next() {
        match event {
            Event::Start(Tag::CodeBlock(kind)) => {
                let mut code = String::new();
                for e in parser.by_ref() {
                    match e {
                        Event::End(TagEnd::CodeBlock) => break,
                        Event::Text(s) => code.push_str(&s),
                        _ => (),
                    }
                }
                paragraph(&mut c);
                let mut show_code = true;
                if matches!(kind, CodeBlockKind::Fenced(ref info) if info.split_whitespace().next().is_some_and(|s| s.eq_ignore_ascii_case("mermaid")))
                {
                    // Bound layout work per diagram on small devices. Oversized blocks remain readable.
                    let rendered = if code.len() <= 16_384 && code.lines().count() <= 256 {
                        mermaid_svg::render_with(
                            &code,
                            &mermaid_svg::Theme::default_theme()
                                .with_font("DejaVu Sans, Arial, Roboto, sans-serif"),
                        )
                        .ok()
                    } else {
                        None
                    };
                    match rendered {
                        Some(svg) => {
                            let path = assets.store("svg", svg.as_bytes())?;
                            figure(&mut c, path, "Mermaid diagram".into());
                            show_code = false;
                        }
                        None => c.text.push_str("Mermaid diagram unavailable\n"),
                    }
                }
                if show_code {
                    append(
                        &mut c,
                        code.trim_end_matches('\n'),
                        TextStyle {
                            monospace: true,
                            ..style
                        },
                    );
                }
                paragraph(&mut c);
            }
            Event::Start(Tag::Image { dest_url, .. }) => {
                let mut alt = String::new();
                let mut depth = 1;
                for e in parser.by_ref() {
                    match e {
                        Event::Start(Tag::Image { .. }) => depth += 1,
                        Event::End(TagEnd::Image) => {
                            depth -= 1;
                            if depth == 0 {
                                break;
                            }
                        }
                        Event::Text(s) | Event::Code(s) => alt.push_str(&s),
                        _ => (),
                    }
                }
                if alt.is_empty() {
                    alt = "Image".into();
                }
                if let Some(path) = assets.image(&dest_url)? {
                    figure(&mut c, path, alt);
                } else {
                    append(&mut c, &format!("[Image unavailable: {alt}]"), style);
                }
            }
            Event::Start(tag) => {
                styles.push(style);
                match tag {
                    Tag::Heading { level, .. } => {
                        paragraph(&mut c);
                        heading_start = c.text.len();
                        style.heading = level as u8;
                        style.bold = true;
                    }
                    Tag::Strong | Tag::TableHead => style.bold = true,
                    Tag::Emphasis => style.italic = true,
                    Tag::BlockQuote(_) => {
                        paragraph(&mut c);
                        style.italic = true;
                    }
                    Tag::Link { dest_url, .. } => {
                        if let Some(target) = dest_url.strip_prefix('#') {
                            style.link = Some(c.links.len());
                            c.links.push(Link {
                                chapter: 0,
                                fragment: percent_encoding::percent_decode_str(target)
                                    .decode_utf8_lossy()
                                    .into_owned(),
                            });
                        }
                    }
                    Tag::List(start) => lists.push(start),
                    Tag::Item => {
                        line(&mut c);
                        if let Some(Some(n)) = lists.last_mut() {
                            c.text.push_str(&format!("{n}. "));
                            *n = n.saturating_add(1);
                        } else {
                            c.text.push_str("• ");
                        }
                    }
                    _ => (),
                }
            }
            Event::End(tag) => {
                if matches!(tag, TagEnd::Heading(_)) {
                    let label = c.text[heading_start..].to_owned();
                    let base = slug(&label);
                    let mut id = base.clone();
                    while !ids.insert(id.clone()) {
                        let index = suffixes.entry(base.clone()).or_default();
                        *index += 1;
                        id = format!("{base}-{index}");
                    }
                    c.anchors.insert(id.clone(), heading_start);
                    c.headings.push((heading_start, c.text.len()));
                    c.locations.sections.push((heading_start, label.clone()));
                    if style.heading == 1 && title.is_none() {
                        title = Some(label.clone());
                    }
                    contents.push(TocEntry {
                        chapter: 0,
                        fragment: id,
                        label,
                        depth: style.heading.saturating_sub(1) as usize,
                    });
                }
                match tag {
                    TagEnd::List(_) => {
                        lists.pop();
                        line(&mut c);
                    }
                    TagEnd::TableCell => c.text.push_str("  "),
                    TagEnd::TableRow | TagEnd::TableHead | TagEnd::Item => line(&mut c),
                    TagEnd::Paragraph
                    | TagEnd::Heading(_)
                    | TagEnd::BlockQuote(_)
                    | TagEnd::Table => paragraph(&mut c),
                    _ => (),
                }
                style = styles.pop().unwrap_or_default();
            }
            Event::Text(s) | Event::Html(s) | Event::InlineHtml(s) => append(&mut c, &s, style),
            Event::Code(s) => append(
                &mut c,
                &s,
                TextStyle {
                    monospace: true,
                    ..style
                },
            ),
            Event::SoftBreak => c.text.push(' '),
            Event::HardBreak => line(&mut c),
            Event::Rule => {
                paragraph(&mut c);
                c.text.push('―');
                paragraph(&mut c);
            }
            Event::TaskListMarker(done) => c.text.push_str(if done { "☑ " } else { "☐ " }),
            _ => (),
        }
    }
    // Block separators make adjacent paragraphs legible. A final separator can
    // otherwise become an empty last page when the preceding content fills the screen.
    let content_end = c.text.trim_end_matches('\n').len();
    let last_location = c.headings.last().map_or(0, |&(_, end)| end);
    let last_span = c.spans.last().map_or(0, |span| span.end);
    c.text.truncate(content_end.max(last_location).max(last_span));
    if c.text.trim().is_empty() {
        c.text.push_str("[Empty Markdown document]");
    }
    let title = title
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| name.into());
    if contents.is_empty() {
        contents.push(TocEntry {
            chapter: 0,
            fragment: String::new(),
            label: title.clone(),
            depth: 0,
        });
    }
    let archive = ZipArchive::new(assets.zip.finish().map_err(err)?).map_err(err)?;
    Ok(Epub {
        markdown: Some(c),
        search: Default::default(),
        resources: Resources(std::sync::Arc::new(std::sync::Mutex::new(archive))),
        chapters: vec![(SECTION.into(), title.clone())],
        contents,
        spine_index: Default::default(),
        source_targets: Default::default(),
        fields: vec![
            ("Title".into(), title),
            ("Format".into(), "Markdown".into()),
        ],
    })
}
