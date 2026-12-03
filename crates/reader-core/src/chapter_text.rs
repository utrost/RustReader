use super::{content, illustration, navigation, Chapter, Figure, Link};
use roxmltree::Node;
use std::collections::HashMap;

#[derive(Clone, Copy, PartialEq, Eq, Default, Debug, Hash)]
pub struct TextStyle {
    pub bold: bool,
    pub italic: bool,
    pub heading: u8,
    pub link: Option<usize>,
}

#[derive(Clone, Debug, Hash)]
pub struct Span {
    pub start: usize,
    pub end: usize,
    pub style: TextStyle,
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct Mark {
    paragraph: usize,
    byte: usize,
}

#[derive(Default)]
struct Builder {
    paragraphs: Vec<String>,
    buffer: String,
    figures: Vec<(Figure, Mark)>,
    anchors: HashMap<String, Mark>,
    prose: bool,
    space: bool,
    links: Vec<Link>,
    spans: Vec<(Mark, Mark, TextStyle)>,
}

impl Builder {
    fn append(&mut self, value: &str, style: TextStyle) {
        let start = self.mark();
        for ch in value.chars() {
            if ch.is_whitespace() {
                self.space = !self.buffer.is_empty();
            } else {
                if self.space {
                    self.buffer.push(' ');
                    self.space = false;
                }
                self.buffer.push(ch);
            }
        }
        let end = self.mark();
        if style != TextStyle::default() && start != end {
            if let Some((_, last_end, last_style)) = self.spans.last_mut() {
                if *last_style == style && *last_end == start {
                    *last_end = end;
                    return;
                }
            }
            self.spans.push((start, end, style));
        }
    }

    fn flush(&mut self) {
        if !self.buffer.is_empty() {
            self.paragraphs.push(std::mem::take(&mut self.buffer));
        }
        self.space = false;
    }

    fn mark(&self) -> Mark {
        Mark {
            paragraph: self.paragraphs.len(),
            byte: self.buffer.len() + usize::from(self.space),
        }
    }

    fn walk(
        &mut self,
        n: Node<'_, '_>,
        path: &str,
        spine: &HashMap<String, usize>,
        mut style: TextStyle,
    ) {
        if n.is_text() {
            let text = n.text().unwrap_or("");
            if !self.prose
                && !text.trim().is_empty()
                && !n.ancestors().any(|a| a.has_tag_name("svg"))
            {
                self.prose = true;
            }
            self.append(text, style);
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
        if block {
            self.flush();
        }
        match tag {
            "em" | "i" | "cite" => style.italic = true,
            "b" | "strong" => style.bold = true,
            "h1" | "h2" | "h3" | "h4" | "h5" | "h6" => {
                style.heading = tag.as_bytes()[1] - b'0';
                style.bold = true;
            }
            "a" => {
                if let Some(link) = n
                    .attribute("href")
                    .and_then(|href| navigation::destination(path, href, spine))
                {
                    style.link = Some(self.links.len());
                    self.links.push(link);
                }
            }
            _ => (),
        }
        let id = n
            .attribute("id")
            .or_else(|| n.attribute(("http://www.w3.org/XML/1998/namespace", "id")))
            .or_else(|| {
                if tag == "a" {
                    n.attribute("name")
                } else {
                    None
                }
            });
        if let Some(id) = id {
            let position = self.mark();
            self.anchors.entry(id.to_owned()).or_insert(position);
        }
        let href = match tag {
            "img" => n.attribute("src"),
            "image" => n
                .attribute("href")
                .or_else(|| n.attribute(("http://www.w3.org/1999/xlink", "href"))),
            "object" if n.attribute("type").is_some_and(|t| t.starts_with("image/")) => {
                n.attribute("data")
            }
            _ => None,
        };
        if let Some(resource) = href.and_then(|h| illustration::image_path(path, h)) {
            let label = n
                .attribute("alt")
                .filter(|s| !s.trim().is_empty())
                .or_else(|| n.attribute("title"))
                .map(str::to_owned)
                .or_else(|| {
                    n.ancestors()
                        .find(|a| a.has_tag_name("figure"))
                        .and_then(|a| a.children().find(|c| c.has_tag_name("figcaption")))
                        .map(content)
                })
                .filter(|s| !s.trim().is_empty())
                .unwrap_or_else(|| format!("Illustration {}", self.figures.len() + 1));
            self.figures.push((
                Figure {
                    path: resource,
                    label,
                    offset: 0,
                },
                self.mark(),
            ));
        }
        if tag == "img" {
            if let Some(alt) = n.attribute("alt") {
                self.append(alt, style);
            }
        }
        for child in n.children() {
            self.walk(child, path, spine, style);
        }
        if block {
            self.flush();
        }
    }
}

pub(super) fn parse(body: Node<'_, '_>, path: &str, spine: &HashMap<String, usize>) -> Chapter {
    let mut b = Builder::default();
    b.walk(body, path, spine, TextStyle::default());
    b.flush();
    let mut pages = Vec::new();
    let mut page = String::new();
    for paragraph in b.paragraphs {
        for word in paragraph.split_whitespace() {
            if page.len() + word.len() > 1150 && !page.is_empty() {
                pages.push(std::mem::take(&mut page));
            }
            if !page.is_empty() && !page.ends_with('\n') {
                page.push(' ');
            }
            page.push_str(word);
        }
        page.push_str("\n\n");
    }
    if !page.trim().is_empty() {
        pages.push(page);
    }
    if pages.is_empty() {
        pages.push("[This chapter contains no readable text.]".into());
    }
    let mut chapter = Chapter::from_legacy(pages);
    chapter.links = b.links;
    if !b.figures.is_empty() || !b.anchors.is_empty() || !b.spans.is_empty() {
        let starts: Vec<_> = std::iter::once(0)
            .chain(chapter.text.match_indices("\n\n").map(|(i, _)| i + 2))
            .collect();
        let offset = |mark: Mark| {
            let start = starts
                .get(mark.paragraph)
                .copied()
                .unwrap_or(chapter.text.len());
            let end = starts
                .get(mark.paragraph + 1)
                .map_or(chapter.text.len(), |i| i.saturating_sub(2));
            (start + mark.byte).min(end)
        };
        chapter.spans = b
            .spans
            .into_iter()
            .filter_map(|(start, end, style)| {
                let start = offset(start);
                let end = offset(end);
                (start < end).then_some(Span { start, end, style })
            })
            .collect();
        for span in chapter.spans.iter().filter(|s| s.style.heading > 0) {
            if let Some((_, end)) = chapter.headings.last_mut() {
                if *end == span.start {
                    *end = span.end;
                    continue;
                }
            }
            chapter.headings.push((span.start, span.end));
        }
        // Include the blank line after the heading when checking a page break.
        for (_, end) in &mut chapter.headings {
            *end = chapter.text.len() - chapter.text[*end..].trim_start().len();
        }
        chapter.anchors = b
            .anchors
            .into_iter()
            .map(|(id, mark)| (id, offset(mark)))
            .collect();
        chapter.image_only = !b.prose && !b.figures.is_empty();
        chapter.figures = b
            .figures
            .into_iter()
            .map(|(mut f, mark)| {
                f.offset = offset(mark);
                f
            })
            .collect();
    }
    chapter
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn inline_styles_and_local_links_share_normalized_unicode_offsets() {
        let source = r##"<body><h2>Winter</h2><p>Die   <strong>grüne <em>Tür</em></strong> <a href="../Text/n.xhtml#fu%C3%9F">[1]</a>.</p><p><a id="r" href="#r">Zurück</a> <a href="https://example.com">Website</a></p></body>"##;
        let xml = roxmltree::Document::parse(source).unwrap();
        let spine = HashMap::from([("Text/b.xhtml".into(), 0), ("Text/n.xhtml".into(), 1)]);
        let chapter = parse(xml.root_element(), "Text/b.xhtml", &spine);
        assert_eq!(
            chapter.text,
            "Winter\n\nDie grüne Tür [1].\n\nZurück Website"
        );
        assert_eq!(chapter.links.len(), 2);
        assert_eq!(chapter.links[0].fragment, "fuß");
        assert_eq!(chapter.links[0].chapter, 1);
        assert_eq!(chapter.links[1].chapter, 0);
        let runs: Vec<_> = chapter
            .spans
            .iter()
            .map(|s| (&chapter.text[s.start..s.end], s.style))
            .collect();
        assert_eq!(runs[0].1.heading, 2);
        assert!(runs.iter().any(|(s, f)| *s == "Tür" && f.bold && f.italic));
        assert!(runs.iter().any(|(s, f)| *s == "[1]" && f.link == Some(0)));
        assert!(chapter.text[chapter.anchors["r"]..].starts_with("Zurück"));
    }
}
