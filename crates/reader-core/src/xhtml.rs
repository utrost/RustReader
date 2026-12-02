use roxmltree::{Document, Error, ParsingOptions};
use std::{cell::OnceCell, collections::HashSet, fmt::Write};
use xmlparser::{Token, Tokenizer};

pub(super) struct Xml {
    source: String,
    expanded: OnceCell<String>,
}

impl Xml {
    pub fn new(source: String) -> Self {
        Self {
            source,
            expanded: OnceCell::new(),
        }
    }

    pub fn parse(&self) -> super::Result<Document<'_>> {
        let options = ParsingOptions {
            allow_dtd: true,
            ..Default::default()
        };
        match Document::parse_with_options(&self.source, options) {
            Err(Error::UnknownEntityReference(_, _)) => {
                let expanded = self.expanded.get_or_init(|| expand_entities(&self.source));
                Document::parse_with_options(expanded, options)
            }
            result => result,
        }
        .map_err(|e| e.to_string())
    }
}

// Older XHTML books reference entities in an external DTD. Resolve known
// names locally and respect declarations made inside the book itself.
fn expand_entities(source: &str) -> String {
    let mut expanded = String::with_capacity(source.len());
    let mut copied = 0;
    let mut declared = HashSet::new();
    for token in Tokenizer::from(source) {
        let span = match token {
            Ok(Token::EntityDeclaration { name, .. }) => {
                declared.insert(name.as_str());
                continue;
            }
            Ok(Token::Text { text } | Token::Attribute { value: text, .. }) => text,
            _ => continue,
        };
        for (i, _) in span.as_str().match_indices('&') {
            let tail = &span.as_str()[i + 1..];
            let len = tail
                .bytes()
                .take_while(u8::is_ascii_alphanumeric)
                .take(32)
                .count();
            if len == 0 || tail.as_bytes().get(len) != Some(&b';') {
                continue;
            }
            let name = &tail[..len];
            if matches!(name, "amp" | "apos" | "gt" | "lt" | "quot") || declared.contains(name) {
                continue;
            }
            if let Ok(index) =
                html_escape::NAMED_ENTITIES.binary_search_by_key(&name.as_bytes(), |&(n, _)| n)
            {
                let start = span.start() + i;
                expanded.push_str(&source[copied..start]);
                for c in html_escape::NAMED_ENTITIES[index].1.chars() {
                    write!(&mut expanded, "&#x{:x};", c as u32).unwrap();
                }
                copied = start + len + 2;
            }
        }
    }
    expanded.push_str(&source[copied..]);
    expanded
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn resolves_xhtml_names_only_where_references_are_valid() {
        let input = r#"<!DOCTYPE p [<!ENTITY ndash 'custom'>]><p title="&ldquo;Hi&rdquo;">&ndash;&nbsp;&auml;&amp;nbsp;<![CDATA[&nbsp;]]><!-- &nbsp; --></p>"#;
        let xml = Xml::new(input.into());
        let doc = xml.parse().unwrap();
        let p = doc.root_element();
        assert_eq!(p.attribute("title"), Some("“Hi”"));
        assert_eq!(p.text(), Some("custom\u{a0}ä&nbsp;&nbsp;"));
        assert_eq!(p.last_child().unwrap().text(), Some(" &nbsp; "));
    }

    #[test]
    fn unknown_names_still_report_the_parse_error() {
        assert!(Xml::new("<p>&NoSuchEntity;</p>".into()).parse().is_err());
    }
}
