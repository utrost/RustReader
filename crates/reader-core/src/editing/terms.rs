use super::{apply, body, escape, fields, insert_fields, metadata, xml_doc, Result, DC};
use roxmltree::Node;

/// The source index identifies one original occurrence even when several have the same text.
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Term {
    pub source: Option<usize>,
    pub value: String,
}

impl Term {
    pub fn from_values(values: impl IntoIterator<Item = String>) -> Vec<Self> {
        values
            .into_iter()
            .enumerate()
            .map(|(index, value)| Self {
                source: Some(index),
                value,
            })
            .collect()
    }
}

pub struct TermChanges<'a> {
    /// One slot per original occurrence. A missing value removes that occurrence.
    pub retained: Vec<Option<&'a str>>,
    pub added: Vec<&'a str>,
}

impl<'a> TermChanges<'a> {
    pub fn new(old: &[Term], new: &'a [Term], tag: &str) -> Result<Self> {
        let mut retained = vec![None; old.len()];
        let mut added = Vec::new();
        let mut previous = None;
        for term in new {
            let value = term.value.as_str();
            if let Some(i) = term.source {
                if i >= old.len() || previous.is_some_and(|last| i <= last) || !added.is_empty() {
                    return Err(format!("The {tag} list changed. Reopen the editor."));
                }
                previous = Some(i);
                retained[i] = Some(value);
                if old[i].value == value {
                    continue;
                }
            } else {
                added.push(value);
            }
            if value.trim().is_empty()
                || value.len() > 4096
                || value
                    .chars()
                    .any(|c| c.is_control() || matches!(c, '\u{fffe}' | '\u{ffff}'))
            {
                return Err(format!(
                    "Enter a {tag} of up to 4096 bytes for each new or changed entry."
                ));
            }
        }
        Ok(Self { retained, added })
    }
}

fn nodes<'a>(meta: Option<Node<'a, 'a>>, tag: &'static str) -> Vec<Node<'a, 'a>> {
    meta.into_iter()
        .flat_map(|m| fields(m, tag))
        .filter(|n| !n.children().any(|c| c.is_element()))
        .collect()
}

pub(super) fn epub_read(meta: Option<Node<'_, '_>>, tag: &'static str) -> Vec<Term> {
    Term::from_values(nodes(meta, tag).into_iter().map(|n| {
        n.children()
            .filter(Node::is_text)
            .filter_map(|c| c.text())
            .collect()
    }))
}

pub(super) fn epub_change(
    xml: &mut String,
    tag: &'static str,
    old: &[Term],
    new: &[Term],
) -> Result<()> {
    if old == new {
        return Ok(());
    }
    let changes = TermChanges::new(old, new, tag)?;
    let doc = xml_doc(xml)?;
    let slots = nodes(metadata(&doc), tag);
    if slots.len() != old.len() {
        return Err(format!("The EPUB {tag} list changed. Reopen the editor."));
    }
    let mut patches = Vec::new();
    for ((node, original), replacement) in slots.into_iter().zip(old).zip(changes.retained) {
        match replacement {
            Some(value) if value != original.value => {
                patches.push(body(xml, node, &escape(value), false)?)
            }
            None => {
                if let Some(id) = node.attribute("id") {
                    let reference = format!("#{id}");
                    if doc.descendants().any(|n| {
                        n.attributes().any(|a| {
                            matches!(a.name(), "refines" | "href") && a.value() == reference
                        })
                    }) {
                        return Err(format!("The EPUB {tag} “{}” is referenced by other metadata. Edit its value to keep the reference.", original.value));
                    }
                }
                patches.push((node.range(), String::new()));
            }
            _ => {}
        }
    }
    if !changes.added.is_empty() {
        let fields = changes
            .added
            .into_iter()
            .map(|s| format!(r#"<dc:{tag} xmlns:dc="{DC}">{}</dc:{tag}>"#, escape(s)))
            .collect::<String>();
        patches.push(insert_fields(xml, doc.root_element(), &fields)?);
    }
    apply(xml, patches);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn edit_terms_by_occurrence_keeps_ids_qualifiers_and_other_fields() {
        let mut xml = format!(
            r##"<package xmlns="http://www.idpf.org/2007/opf" xmlns:d="{DC}"><metadata><d:subject id="s" xml:lang="de">Humor, Satire</d:subject><d:subject>Humor, Satire</d:subject><d:subject>Third</d:subject><d:language>de</d:language><meta refines="#s" property="authority">custom</meta></metadata></package>"##
        );
        let old = epub_read(metadata(&xml_doc(&xml).unwrap()), "subject");
        assert_eq!(old.len(), 3);
        assert!(epub_change(&mut xml, "subject", &old, &old[1..]).is_err());
        let mut edited = vec![
            old[0].clone(),
            old[2].clone(),
            Term {
                source: None,
                value: "Places & people".into(),
            },
        ];
        edited[0].value = "Humor, Geschichte".into();
        epub_change(&mut xml, "subject", &old, &edited).unwrap();
        let doc = xml_doc(&xml).unwrap();
        let meta = metadata(&doc);
        assert_eq!(
            epub_read(meta, "subject")
                .iter()
                .map(|t| t.value.as_str())
                .collect::<Vec<_>>(),
            ["Humor, Geschichte", "Third", "Places & people"]
        );
        assert_eq!(nodes(meta, "subject")[0].attribute("id"), Some("s"));
        assert_eq!(
            nodes(meta, "subject")[0].attribute(("http://www.w3.org/XML/1998/namespace", "lang")),
            Some("de")
        );
        assert_eq!(epub_read(meta, "language")[0].value, "de");
    }
}
