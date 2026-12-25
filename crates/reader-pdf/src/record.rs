use crate::{metadata::text, Document, Result};
use otf_pdf_syntax::{File, Object};
use reader_core::record::*;
use roxmltree::Node;

impl Document {
    pub fn metadata_record(&self, front_matter: bool) -> Result<Record> {
        let mut record = self.metadata_reader().record()?;
        record.physical_pages = Some(self.count);
        if front_matter {
            for index in 0..self.count.min(8) {
                match self.text(index) {
                    Ok(s) => {
                        let needs_review = s.trim().is_empty() || s.chars().any(private_use);
                        let mut o = Occurrence::new(
                            Source::PdfFrontMatter { page: index + 1 },
                            Name::new(None, "page_text"),
                            Shape::Text(s),
                        );
                        if needs_review {
                            o.error = Some(
                                "Verify the rendered page or use OCR before interpreting this text"
                                    .into(),
                            );
                        }
                        record.push(o);
                    }
                    Err(e) => record
                        .diagnostics
                        .push(format!("Physical page {}: {e}", index + 1)),
                }
            }
            record.normalize();
        }
        Ok(record)
    }
}
fn private_use(c: char) -> bool {
    matches!(c,'\u{e000}'..='\u{f8ff}' | '\u{f0000}'..='\u{ffffd}' | '\u{100000}'..='\u{10fffd}')
}

fn resolved(file: &File, obj: &Object) -> Result<Object> {
    match obj {
        Object::Ref(id) => file
            .get(*id)
            .map(|p| (*p).clone())
            .map_err(|e| e.to_string()),
        _ => Ok(obj.clone()),
    }
}
fn location(o: &Object, path: &str) -> String {
    match o {
        Object::Ref(id) => id.to_string(),
        _ => path.into(),
    }
}
fn name(bytes: &[u8]) -> String {
    // #xx is the PDF spelling for a non-UTF-8 name byte.
    match std::str::from_utf8(bytes) {
        Ok(s) => s.into(),
        Err(_) => bytes.iter().map(|b| format!("#{b:02X}")).collect(),
    }
}
fn pdf_shape(obj: &Object) -> Shape {
    match obj {
        Object::Null => Shape::Null,
        Object::String(s) => Shape::Text(text(&s.bytes)),
        Object::Name(n) => Shape::PdfName(name(n.as_bytes())),
        Object::Bool(b) => Shape::Boolean(*b),
        Object::Int(n) => Shape::Integer(*n),
        Object::Real(n) => Shape::Real(*n),
        _ => Shape::PdfObject(
            otf_pdf_syntax::serialize::to_bytes(obj)
                .iter()
                .map(|b| format!("{b:02x}"))
                .collect(),
        ),
    }
}
pub(super) fn embedded<'a>(file: &'a File, repair: impl FnOnce() -> Option<&'a File>) -> Record {
    let mut r = Record {
        pdf_version: file.header().map(|h| h.version.to_string()),
        ..Record::default()
    };
    let trailer = file.trailer();
    if let Some(ids) = trailer.get_array(b"ID") {
        for id in ids.iter().filter_map(Object::as_string) {
            r.trailer_ids
                .push(id.iter().map(|b| format!("{b:02x}")).collect())
        }
    }
    if let Some(info) = trailer.get(b"Info") {
        let source = Source::PdfInfo {
            object: location(info, "/Info"),
        };
        let dictionary = |reader: &'a File| reader.resolve_dict(info).map(|dict| (reader, dict));
        let found = dictionary(file).or_else(|| {
            let Object::Ref(expected) = info else { return None };
            let recovered = repair()?;
            // A rebuilt index must identify the same active Info object.
            if std::ptr::eq(file, recovered)
                || !matches!(recovered.trailer().get(b"Info"), Some(Object::Ref(id)) if id == expected)
            {
                return None;
            }
            dictionary(recovered)
        });
        match found {
            Some((reader, dict)) => {
                if !std::ptr::eq(reader, file) {
                    r.diagnostics
                        .push("Recovered malformed PDF Info dictionary".into());
                }
                for (k, v) in dict.iter() {
                    let key = name(k.as_bytes());
                    let mut o =
                        Occurrence::new(source.clone(), Name::new(None, &key), pdf_shape(v));
                    match resolved(reader, v) {
                        Ok(v) => o.value = pdf_shape(&v),
                        Err(e) => o.error = Some(e),
                    }
                    r.push(o);
                }
            }
            _ => r.diagnostics.push("Unreadable PDF Info dictionary".into()),
        }
    }
    if let Err(e) = read_packet(file, &mut r) {
        r.diagnostics.push(format!("Document XMP: {e}"))
    }
    r.normalize();
    r
}
fn read_packet(file: &File, r: &mut Record) -> Result<()> {
    let catalog = file
        .trailer()
        .get(b"Root")
        .and_then(|o| file.resolve_dict(o))
        .ok_or("Unreadable catalog")?;
    if let Some(version) = catalog.get_name(b"Version") {
        r.pdf_version = Some(name(version));
    }
    let Some(metadata) = catalog.get(b"Metadata") else {
        return Ok(());
    };
    let packet = resolved(file, metadata)?;
    let stream = packet.as_stream().ok_or("Metadata is not a stream")?;
    let bytes = file.decode_stream(stream).map_err(|e| e.to_string())?;
    if !bytes.remaining.is_empty() {
        return Err("Unsupported metadata stream filters".into());
    }
    let bytes = &bytes.data;
    let xml = if bytes.starts_with(&[0xfe, 0xff]) || bytes.starts_with(&[0xff, 0xfe]) {
        text(bytes)
    } else {
        std::str::from_utf8(bytes)
            .map_err(|e| e.to_string())?
            .to_owned()
    };
    let result = read_rdf(r, &xml, &location(metadata, "/Root/Metadata"));
    r.xmp_packet = Some(xml);
    result
}

fn read_rdf(r: &mut Record, packet: &str, object: &str) -> Result<()> {
    let doc = roxmltree::Document::parse(packet).map_err(|e| e.to_string())?;
    let rdf = doc
        .descendants()
        .find(|n| n.has_tag_name((RDF, "RDF")))
        .ok_or("Missing rdf:RDF")?;
    for (index, desc) in rdf
        .children()
        .filter(|n| n.has_tag_name((RDF, "Description")))
        .enumerate()
    {
        let source = Source::Xmp {
            object: object.into(),
            description: index + 1,
        };
        for a in desc.attributes().filter(|a| {
            !matches!(
                a.namespace(),
                Some(RDF) | Some("http://www.w3.org/XML/1998/namespace")
            )
        }) {
            r.push(Occurrence::new(
                source.clone(),
                Name::new(a.namespace(), a.name()),
                Shape::Text(a.value().into()),
            ));
        }
        for n in desc.children().filter(Node::is_element) {
            r.push(Occurrence::element(source.clone(), n, rdf_value(n)));
        }
    }
    Ok(())
}
fn rdf_value(n: Node) -> Shape {
    let raw = || Shape::Xml(n.document().input_text()[n.range()].into());
    if n.attribute((RDF, "parseType")) == Some("Resource") {
        return resource_fields(n).map(Shape::Resource).unwrap_or_else(raw);
    }
    let mut children = n.children().filter(Node::is_element);
    let Some(container) = children.next() else {
        return if n.attributes().any(|a| a.namespace() == Some(RDF)) {
            raw()
        } else {
            Shape::Text(xml_text(n))
        };
    };
    if children.next().is_some() || container.tag_name().namespace() != Some(RDF) {
        return raw();
    }
    let mut items = Vec::new();
    for li in container.children().filter(Node::is_element) {
        if !li.has_tag_name((RDF, "li")) {
            return raw();
        }
        let mut qualifiers = attributes(li);
        let value = if li.attribute((RDF, "parseType")) == Some("Resource") {
            let Some(mut properties) = resource_fields(li) else {
                return raw();
            };
            let Some(index) = properties.iter().position(|p| {
                p.field.namespace.as_deref() == Some(RDF) && p.field.local == "value"
            }) else {
                return raw();
            };
            let value = properties.remove(index).value;
            qualifiers.extend(properties);
            value
        } else if li.children().any(|c| c.is_element())
            || li.attributes().any(|a| a.namespace() == Some(RDF))
        {
            return raw();
        } else {
            xml_text(li)
        };
        items.push(Item { value, qualifiers });
    }
    match container.tag_name().name() {
        "Seq" => Shape::Seq(items),
        "Bag" => Shape::Bag(items),
        "Alt" => Shape::Alt(items),
        _ => raw(),
    }
}

fn resource_fields(n: Node) -> Option<Vec<Attribute>> {
    n.children()
        .filter(Node::is_element)
        .map(|child| {
            if child.children().any(|n| n.is_element()) || child.attributes().len() != 0 {
                return None;
            }
            Some(Attribute {
                field: Name::element(child),
                value: xml_text(child),
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{fmt::Write, sync::Arc};

    fn document(info: &str, packet: &str) -> File {
        let objects = [
            "<< /Type /Catalog /Metadata 3 0 R >>".to_owned(),
            info.into(),
            format!(
                "<< /Length {} >>\nstream\n{packet}\nendstream",
                packet.len()
            ),
        ];
        let mut pdf = String::from("%PDF-1.6\n");
        let mut offsets = Vec::new();
        for (index, object) in objects.iter().enumerate() {
            offsets.push(pdf.len());
            writeln!(pdf, "{} 0 obj\n{object}\nendobj", index + 1).unwrap();
        }
        let xref = pdf.len();
        pdf.push_str("xref\n0 4\n0000000000 65535 f \n");
        for offset in offsets {
            writeln!(pdf, "{offset:010} 00000 n ").unwrap();
        }
        writeln!(
            pdf,
            "trailer\n<< /Size 4 /Root 1 0 R /Info 2 0 R >>\nstartxref\n{xref}\n%%EOF"
        )
        .unwrap();
        File::open(Arc::new(pdf.into_bytes()), Default::default()).unwrap()
    }

    #[test]
    fn unreadable_sources_are_independent() {
        let info = embedded(
            &document("<< /Empty () /Trapped null >>", "<broken"),
            || None,
        );
        assert_eq!(info.occurrences.len(), 2);
        assert!(matches!(info.occurrences[0].value,Shape::Text(ref s) if s.is_empty()));
        assert!(matches!(info.occurrences[1].value, Shape::Null));
        assert_eq!(info.diagnostics.len(), 1);

        let xml = format!(
            r#"<r:RDF xmlns:r="{RDF}" xmlns:d="{DC}"><r:Description d:title="short"><d:subject><r:Bag><r:li xml:lang="de">A</r:li><r:li>A</r:li></r:Bag></d:subject><d:relation><r:Description d:title="nested"/></d:relation></r:Description></r:RDF>"#
        );
        let xmp = embedded(&document("false", &xml), || None);
        assert_eq!(xmp.diagnostics.len(), 1);
        assert_eq!(xmp.occurrences.len(), 3);
        assert!(matches!(xmp.occurrences[0].value,Shape::Text(ref s) if s=="short"));
        let Shape::Bag(items) = &xmp.occurrences[1].value else {
            panic!("missing bag")
        };
        assert_eq!(items.len(), 2);
        assert_eq!(items[0].qualifiers[0].value, "de");
        assert!(matches!(xmp.occurrences[2].value,Shape::Xml(ref s) if s.contains("nested")));
    }
}
