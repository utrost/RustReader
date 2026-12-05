use super::{describes, edit, Result, DC, RDF};
use edit::Credit;
use roxmltree::{Attribute, Document, Node};

enum Slot<'a> {
    Element(Node<'a, 'a>),
    Attribute(Attribute<'a, 'a>),
}
impl Slot<'_> {
    fn name(&self) -> String {
        match self {
            Self::Element(n) => n
                .children()
                .filter(Node::is_text)
                .filter_map(|n| n.text())
                .collect(),
            Self::Attribute(a) => a.value().into(),
        }
    }
    fn patch(&self, xml: &str, name: &str) -> Result<edit::Patch> {
        let escaped = edit::escape(name);
        match self {
            Self::Element(n) => edit::body(xml, *n, &escaped, false),
            Self::Attribute(a) => Ok((a.range_value(), escaped)),
        }
    }
}

fn simple(n: Node<'_, '_>) -> bool {
    !n.children().any(|c| c.is_element())
        && n.attribute((RDF, "resource")).is_none()
        && n.attribute((RDF, "parseType")).is_none()
}
fn collection(n: Node<'_, '_>) -> bool {
    n.has_tag_name((RDF, "Seq")) || n.has_tag_name((RDF, "Bag"))
}
fn slots<'a>(doc: &'a Document<'a>, tag: &str) -> Vec<Slot<'a>> {
    let mut result = Vec::new();
    for d in doc.descendants().filter(|n| describes(*n)) {
        if let Some(attr) = d.attribute_node((DC, tag)) {
            result.push(Slot::Attribute(attr));
        }
        for prop in d.children().filter(|n| n.has_tag_name((DC, tag))) {
            if simple(prop) {
                result.push(Slot::Element(prop));
            } else {
                for list in prop.children().filter(|n| collection(*n)) {
                    result.extend(
                        list.children()
                            .filter(|n| n.has_tag_name((RDF, "li")) && simple(*n))
                            .map(Slot::Element),
                    );
                }
            }
        }
    }
    result
}
pub(super) fn read_terms(doc: &Document<'_>, tag: &str) -> Vec<edit::Term> {
    edit::Term::from_values(slots(doc, tag).iter().map(Slot::name))
}

pub(super) fn change_terms(
    xml: &mut String,
    tag: &str,
    old: &[edit::Term],
    new: &[edit::Term],
) -> Result<()> {
    if old == new {
        return Ok(());
    }
    let changes = edit::TermChanges::new(old, new, tag)?;
    let doc = edit::xml_doc(xml)?;
    let sources = slots(&doc, tag);
    if sources.len() != old.len() {
        return Err(format!("The PDF {tag} list changed. Reopen the editor."));
    }
    let mut patches = Vec::new();
    for ((slot, before), after) in sources.iter().zip(old).zip(changes.retained) {
        match after {
            Some(value) if value != before.value => patches.push(slot.patch(xml, value)?),
            None => {
                let range = match slot {
                    Slot::Element(n) => n.range(),
                    Slot::Attribute(a) => a.range(),
                };
                patches.push((range, String::new()));
            }
            _ => {}
        }
    }
    edit::apply(xml, patches);
    if !changes.added.is_empty() {
        append(xml, tag, changes.added.into_iter())?;
    }
    Ok(())
}

pub(super) fn read_credits(doc: &Document<'_>, tag: &str) -> Vec<Credit> {
    slots(doc, tag)
        .into_iter()
        .map(|slot| Credit {
            name: slot.name(),
            role: String::new(),
        })
        .collect()
}

pub(super) fn change_credits(
    xml: &mut String,
    tag: &str,
    old: &[Credit],
    new: &[Credit],
) -> Result<()> {
    if old == new {
        return Ok(());
    }
    let doc = edit::xml_doc(xml)?;
    let sources = slots(&doc, tag);
    if sources.len() != old.len() || new.len() < old.len() {
        return Err("The PDF contributor list changed. Reopen the editor.".into());
    }
    let mut patches = Vec::new();
    for ((slot, before), after) in sources.iter().zip(old).zip(new) {
        if before.name != after.name {
            patches.push(slot.patch(xml, &after.name)?);
        }
    }
    edit::apply(xml, patches);
    if new.len() > old.len() {
        append(xml, tag, new[old.len()..].iter().map(|p| p.name.as_str()))?;
    }
    Ok(())
}

fn append<'a>(xml: &mut String, tag: &str, added: impl Iterator<Item = &'a str>) -> Result<()> {
    let doc = edit::xml_doc(xml)?;
    let rdf = doc
        .descendants()
        .find(|n| n.has_tag_name((RDF, "RDF")))
        .ok_or("Missing RDF in PDF metadata")?;
    let descriptions: Vec<_> = rdf.children().filter(|n| describes(*n)).collect();
    let mut entries = String::new();
    for name in added {
        entries.push_str(&format!(
            r#"<rdf:li xmlns:rdf="{RDF}">{}</rdf:li>"#,
            edit::escape(name)
        ));
    }
    let list = if tag == "creator" { "Seq" } else { "Bag" };
    let field = |inner: &str| {
        format!(
            r#"<dc:{tag} xmlns:dc="{DC}" xmlns:rdf="{RDF}"><rdf:{list}>{inner}</rdf:{list}></dc:{tag}>"#
        )
    };
    for d in descriptions.iter().rev() {
        if let Some(prop) = d.children().rev().find(|n| n.has_tag_name((DC, tag))) {
            if let Some(container) = prop.children().rev().find(|n| collection(*n)) {
                let added = edit::body(xml, container, &entries, true)?;
                edit::apply(xml, vec![added]);
                return Ok(());
            }
            if !simple(prop) || prop.attributes().len() != 0 {
                return Err(format!(
                    "This structured XMP {tag} cannot be extended without changing its qualifiers."
                ));
            }
            // Promote a simple scalar to a collection without changing its original value.
            let previous = edit::escape(&Slot::Element(prop).name());
            let content = format!(
                r#"<rdf:{list} xmlns:rdf="{RDF}"><rdf:li>{previous}</rdf:li>{entries}</rdf:{list}>"#
            );
            let added = edit::body(xml, prop, &content, false)?;
            edit::apply(xml, vec![added]);
            return Ok(());
        }
        if let Some(attr) = d.attribute_node((DC, tag)) {
            let previous = format!(r#"<rdf:li>{}</rdf:li>"#, edit::escape(attr.value()));
            let field = field(&(previous + &entries));
            let added = edit::body(xml, *d, &field, true)?;
            edit::apply(xml, vec![(attr.range(), String::new()), added]);
            return Ok(());
        }
    }
    let field = field(&entries);
    let add = if let Some(d) = descriptions.first() {
        edit::body(xml, *d, &field, true)?
    } else {
        let description =
            format!(r#"<rdf:Description xmlns:rdf="{RDF}" rdf:about="">{field}</rdf:Description>"#);
        edit::body(xml, rdf, &description, true)?
    };
    edit::apply(xml, vec![add]);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    fn person(name: &str) -> Credit {
        Credit {
            name: name.into(),
            role: String::new(),
        }
    }
    #[test]
    fn subject_edits_preserve_item_identity_and_independent_keyword_properties() {
        let mut xml = format!(
            r##"<r:RDF xmlns:r="{RDF}" xmlns:d="{DC}" xmlns:p="http://ns.adobe.com/pdf/1.3/"><r:Description d:language="eng"><d:subject><r:Bag><r:li xml:lang="en">English, social aspects</r:li><r:li>Remove me</r:li><r:li>English, social aspects</r:li></r:Bag></d:subject><p:Keywords>Pages: 257&#10;Date: 2008-06-30</p:Keywords></r:Description></r:RDF>"##
        );
        let old = read_terms(&edit::xml_doc(&xml).unwrap(), "subject");
        let mut keep = vec![
            old[0].clone(),
            old[2].clone(),
            edit::Term {
                source: None,
                value: "Communication & Culture".into(),
            },
        ];
        keep[0].value = "English, history".into();
        change_terms(&mut xml, "subject", &old, &keep).unwrap();
        let lang = read_terms(&edit::xml_doc(&xml).unwrap(), "language");
        let mut more = lang.clone();
        more.push(edit::Term {
            source: None,
            value: "de".into(),
        });
        change_terms(&mut xml, "language", &lang, &more).unwrap();
        let doc = edit::xml_doc(&xml).unwrap();
        assert_eq!(
            read_terms(&doc, "subject")
                .iter()
                .map(|t| t.value.as_str())
                .collect::<Vec<_>>(),
            [
                "English, history",
                "English, social aspects",
                "Communication & Culture"
            ]
        );
        assert_eq!(read_terms(&doc, "language").len(), 2);
        assert!(xml.contains(r#"<r:li xml:lang="en">English, history</r:li>"#));
        assert!(xml.contains("<p:Keywords>Pages: 257&#10;Date: 2008-06-30</p:Keywords>"));
    }

    #[test]
    fn append_and_edit_credits_keep_order_punctuation_and_qualifiers() {
        for (attr, inner) in [
            (
                "",
                r#"<d:creator><r:Seq><r:li xml:lang="de">Ana Luís,R. Otero</r:li></r:Seq></d:creator>"#,
            ),
            ("", "<d:creator>Ana Luís,R. Otero</d:creator>"),
            (r#"d:creator="Ana Luís,R. Otero""#, ""),
        ] {
            let mut xml = format!(
                r#"<r:RDF xmlns:r="{RDF}" xmlns:d="{DC}"><r:Description {attr}>{inner}<d:subject>Original subject</d:subject></r:Description></r:RDF>"#
            );
            let old = read_credits(&edit::xml_doc(&xml).unwrap(), "creator");
            assert_eq!(old, vec![person("Ana Luís,R. Otero")]);
            let new = vec![person("Editorial & Co."), person("L. Meyer")];
            change_credits(&mut xml, "creator", &old, &new).unwrap();
            change_credits(&mut xml, "contributor", &[], &[person("Translator")]).unwrap();
            let doc = edit::xml_doc(&xml).unwrap();
            assert_eq!(read_credits(&doc, "creator"), new);
            assert_eq!(read_credits(&doc, "contributor"), [person("Translator")]);
            assert!(xml.contains("<d:subject>Original subject</d:subject>"));
            if inner.contains("xml:lang") {
                assert!(xml.contains(r#"xml:lang="de""#))
            }
        }
    }
    #[test]
    fn a_structured_credit_and_its_qualifiers_survive_other_edits() {
        let mut xml = format!(
            r#"<r:RDF xmlns:r="{RDF}" xmlns:d="{DC}"><r:Description><d:creator r:parseType="Resource"><r:value>Person</r:value></d:creator></r:Description></r:RDF>"#
        );
        assert!(read_credits(&edit::xml_doc(&xml).unwrap(), "creator").is_empty());
        change_credits(&mut xml, "contributor", &[], &[person("A. Reader")]).unwrap();
        assert!(xml.contains(
            r#"<d:creator r:parseType="Resource"><r:value>Person</r:value></d:creator>"#
        ));
        assert!(change_credits(&mut xml, "creator", &[], &[person("Other")]).is_err());
    }
}
