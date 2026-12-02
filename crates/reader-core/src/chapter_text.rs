use super::{content, illustration, Chapter, Figure};
use roxmltree::Node;
use std::collections::HashMap;

#[derive(Clone, Copy)]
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
}

impl Builder {
    // Whitespace is collapsed only at block boundaries so adjacent inline
    // elements still join exactly as they did in the legacy reader.
    fn flush(&mut self) {
        let line = self.buffer.split_whitespace().collect::<Vec<_>>().join(" ");
        if !line.is_empty() {
            self.paragraphs.push(line);
        }
        self.buffer.clear();
    }

    fn mark(&self) -> Mark {
        let mut len = 0;
        for word in self.buffer.split_whitespace() {
            len += word.len() + usize::from(len > 0);
        }
        if len > 0 && self.buffer.ends_with(char::is_whitespace) {
            len += 1;
        }
        Mark {
            paragraph: self.paragraphs.len(),
            byte: len,
        }
    }

    fn walk(&mut self, n: Node<'_, '_>, path: &str) {
        if n.is_text() {
            let text = n.text().unwrap_or("");
            if !self.prose
                && !text.trim().is_empty()
                && !n.ancestors().any(|a| a.has_tag_name("svg"))
            {
                self.prose = true;
            }
            self.buffer.push_str(text);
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
                self.buffer.push_str(alt);
            }
        }
        for child in n.children() {
            self.walk(child, path);
        }
        if block {
            self.flush();
        }
    }
}

pub(super) fn parse(body: Node<'_, '_>, path: &str) -> Chapter {
    let mut b = Builder::default();
    b.walk(body, path);
    if !b.buffer.trim().is_empty() {
        b.paragraphs.push(b.buffer);
    }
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
    if !b.figures.is_empty() || !b.anchors.is_empty() {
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
