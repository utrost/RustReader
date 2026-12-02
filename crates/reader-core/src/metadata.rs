use crate::{content, Fields};
use roxmltree::Node;
use std::collections::HashMap;

fn value(node: Node<'_, '_>) -> String {
    node.attribute("content")
        .or_else(|| node.attribute("href"))
        .map(str::to_owned)
        .unwrap_or_else(|| content(node))
}

pub(super) fn read(package: Node<'_, '_>) -> Fields {
    let Some(metadata) = package.descendants().find(|n| n.has_tag_name("metadata")) else {
        return Fields::new();
    };
    let mut entries = Vec::new();
    for child in metadata.children().filter(Node::is_element) {
        if matches!(child.tag_name().name(), "dc-metadata" | "x-metadata") {
            entries.extend(child.children().filter(Node::is_element));
        } else {
            entries.push(child);
        }
    }
    let names: HashMap<_, _> = entries
        .iter()
        .filter_map(|&node| {
            let id = node.attribute("id")?;
            let text = value(node);
            Some((
                id,
                if text.chars().count() > 80 {
                    format!("{}…", text.chars().take(80).collect::<String>())
                } else {
                    text
                },
            ))
        })
        .collect();
    let mut fields = Fields::new();
    for node in entries {
        let name = node
            .attribute("property")
            .or_else(|| node.attribute("name"))
            .or_else(|| {
                node.has_tag_name("link")
                    .then(|| node.attribute("rel"))
                    .flatten()
            })
            .unwrap_or(node.tag_name().name());
        let value = value(node);
        if value.is_empty() {
            continue;
        }
        let label = match node.attribute("refines") {
            Some(target) => {
                let subject = target
                    .strip_prefix('#')
                    .and_then(|id| names.get(id))
                    .map(String::as_str)
                    .unwrap_or(target);
                format!("{name} · {subject}")
            }
            None => name.to_owned(),
        };
        fields.push((label.clone(), value.clone()));
        for attr in node.attributes() {
            if matches!(
                attr.name(),
                "id" | "property" | "name" | "content" | "href" | "refines" | "rel"
            ) {
                continue;
            }
            if !attr.value().is_empty() {
                fields.push((
                    format!("{label} · {}", attr.name()),
                    attr.value().to_owned(),
                ));
            }
        }
        if node
            .attribute("id")
            .is_some_and(|id| package.attribute("unique-identifier") == Some(id))
        {
            fields.push(("Primary identifier".into(), value));
        }
    }
    fields
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn keeps_roles_identifiers_links_and_refinements_attached_to_their_subjects() {
        let doc=roxmltree::Document::parse(r##"<package unique-identifier="isbn"><metadata xmlns:opf="urn:opf">
          <dc-metadata><title xml:lang="de">Bäume</title><creator id="author" opf:file-as="Müller, Eva">Eva Müller</creator></dc-metadata>
          <meta refines="#author" property="role" scheme="marc:relators">aut</meta>
          <identifier id="isbn" opf:scheme="ISBN">12345</identifier>
          <link rel="record" href="records/book.xml" media-type="application/xml"/>
          <x-metadata><meta name="calibre:series" content="Botanik"/></x-metadata>
        </metadata></package>"##).unwrap();
        let fields = read(doc.root_element());
        for (k, v) in [
            ("title", "Bäume"),
            ("title · lang", "de"),
            ("creator · file-as", "Müller, Eva"),
            ("role · Eva Müller", "aut"),
            ("Primary identifier", "12345"),
            ("record", "records/book.xml"),
            ("calibre:series", "Botanik"),
        ] {
            assert!(fields.contains(&(k.to_owned(), v.to_owned())), "{fields:?}");
        }
    }
}
