//! Local EPUB styles that the paginated text renderers can represent.
use crate::{relative, Resources, TextStyle};
use roxmltree::Node;
use simplecss::{
    AttributeOperator, Declaration, DeclarationTokenizer, Element, PseudoClass, StyleSheet,
};
use std::io::Read;

struct Html<'a, 'input>(Node<'a, 'input>);
impl Element for Html<'_, '_> {
    fn parent_element(&self) -> Option<Self> {
        self.0.parent_element().map(Self)
    }
    fn prev_sibling_element(&self) -> Option<Self> {
        self.0.prev_sibling_element().map(Self)
    }
    fn has_local_name(&self, name: &str) -> bool {
        self.0.tag_name().name().eq_ignore_ascii_case(name)
    }
    fn attribute_matches(&self, name: &str, op: AttributeOperator<'_>) -> bool {
        self.0.attribute(name).is_some_and(|s| op.matches(s))
    }
    fn pseudo_class_matches(&self, class: PseudoClass<'_>) -> bool {
        match class {
            PseudoClass::FirstChild => self.0.prev_sibling_element().is_none(),
            PseudoClass::Link => self.0.has_tag_name("a") && self.0.has_attribute("href"),
            _ => false,
        }
    }
}

pub(super) fn sheets(doc: &roxmltree::Document<'_>, path: &str, resources: &Resources) -> String {
    const LIMIT: usize = 2 << 20;
    let mut css = String::new();
    for node in doc.descendants().filter(Node::is_element) {
        if node
            .attribute("media")
            .is_some_and(|m| !matches!(m.trim(), "" | "all" | "screen"))
        {
            continue;
        }
        let remaining = LIMIT.saturating_sub(css.len() + 1);
        if remaining == 0 {
            break;
        }
        if node.has_tag_name("style") {
            if let Some(text) = node.text().filter(|s| s.len() <= remaining) {
                css.push_str(text);
                css.push('\n');
            }
        } else if node.has_tag_name("link")
            && node
                .attribute("rel")
                .unwrap_or("")
                .split_ascii_whitespace()
                .any(|r| r.eq_ignore_ascii_case("stylesheet"))
        {
            let Some(href) = node
                .attribute("href")
                .filter(|h| !h.contains(':') && !h.starts_with('/'))
            else {
                continue;
            };
            let Ok(member) = relative(path, href) else {
                continue;
            };
            let Ok(mut archive) = resources.0.lock() else {
                continue;
            };
            if let Ok(file) = archive.by_name(&member) {
                if file.size() <= remaining as u64 {
                    let mut text = String::new();
                    if file
                        .take(remaining as u64 + 1)
                        .read_to_string(&mut text)
                        .is_ok()
                        && text.len() <= remaining
                    {
                        css.push_str(&text);
                        css.push('\n');
                    }
                }
            };
        }
    }
    css
}

pub(super) fn apply(n: Node<'_, '_>, sheet: &StyleSheet<'_>, style: &mut TextStyle) {
    fn color(value: &str) -> Option<u32> {
        let c = value.trim().parse::<svgtypes::Color>().ok()?;
        Some(u32::from_be_bytes([c.alpha, c.red, c.green, c.blue]))
    }
    fn set(d: Declaration<'_>, s: &mut TextStyle, backdrop: Option<u32>) {
        match d.name {
            "color" => {
                if let Some(c) = color(d.value) {
                    s.ink = Some(c);
                }
            }
            "background" | "background-color" => {
                if let Some(c) = color(d.value) {
                    s.paper = if c >> 24 == 0 { backdrop } else { Some(c) };
                }
            }
            "font-style" if matches!(d.value, "normal" | "italic" | "oblique") => {
                s.italic = d.value != "normal"
            }
            "font-weight"
                if matches!(
                    d.value,
                    "bold" | "normal" | "400" | "600" | "700" | "800" | "900"
                ) =>
            {
                s.bold = !matches!(d.value, "400" | "normal")
            }
            _ => (),
        }
    }
    let backdrop = style.paper;
    let mut important = Vec::new();
    let mut apply = |d: Declaration<'_>| {
        if d.important {
            important.push((d.name.to_owned(), d.value.to_owned()));
        } else {
            set(d, style, backdrop);
        }
    };
    for rule in &sheet.rules {
        if rule.selector.matches(&Html(n)) {
            for &d in &rule.declarations {
                apply(d);
            }
        }
    }
    for d in DeclarationTokenizer::from(n.attribute("style").unwrap_or("")) {
        apply(d);
    }
    for (name, value) in &important {
        set(
            Declaration {
                name,
                value,
                important: true,
            },
            style,
            backdrop,
        );
    }
}
