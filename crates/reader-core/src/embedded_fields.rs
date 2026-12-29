//! Searchable source rows for the metadata inspector, independent of catalogue precedence.
use crate::{record::*, Fields};

impl Name {
    fn qualified(&self) -> String {
        match self.namespace.as_deref() {
            None => self.local.clone(),
            Some(ns) => {
                let prefix = match ns {
                    DC => "dc",
                    OPF => "opf",
                    RDF => "rdf",
                    XMP => "xmp",
                    PDF => "pdf",
                    "http://www.w3.org/XML/1998/namespace" => "xml",
                    _ => return format!("{{{ns}}}{}", self.local),
                };
                format!("{prefix}:{}", self.local)
            }
        }
    }
}

impl Source {
    fn label(&self) -> String {
        match self {
            Self::ComicInfo { member } | Self::Opf { member } => member.clone(),
            Self::Ncx { package, member } | Self::EpubFrontMatter { package, member } => {
                format!("{package} · {member}")
            }
            Self::PdfInfo { object } => format!("PDF Info · {object}"),
            Self::Xmp {
                object,
                description,
            } => format!("XMP · {object} · description {}", description),
            Self::PdfFrontMatter { page } => format!("PDF page {page}"),
        }
    }
}

fn attributes(rows: &mut Fields, label: &str, values: &[Attribute]) {
    rows.extend(values.iter().map(|a| {
        (
            format!("{label} · @{}", a.field.qualified()),
            a.value.clone(),
        )
    }));
}

// The JSON schema stores the serialized PDF object bytes as hex, including binary strings.
fn pdf_object(hex: &str) -> String {
    let bytes: Option<Vec<u8>> = hex
        .as_bytes()
        .chunks_exact(2)
        .map(|pair| u8::from_str_radix(std::str::from_utf8(pair).ok()?, 16).ok())
        .collect();
    bytes
        .and_then(|data| String::from_utf8(data).ok())
        .filter(|s| !s.chars().any(|c| c.is_control() && !c.is_whitespace()))
        .unwrap_or_else(|| format!("Hex: {hex}"))
}

impl Record {
    pub fn embedded_fields(&self) -> Fields {
        let mut rows = Fields::new();
        for p in &self.packages {
            attributes(&mut rows, &format!("{} · package", p.member), &p.attributes);
            for resource in p.covers.iter().chain(&p.ncx) {
                attributes(
                    &mut rows,
                    &format!("{} · {}", p.member, resource.id),
                    &resource.attributes,
                );
            }
        }
        for o in &self.occurrences {
            let name = o
                .key
                .as_deref()
                .map(str::to_owned)
                .unwrap_or_else(|| o.field.qualified());
            let label = match o
                .parent
                .and_then(|i| self.occurrences.get(i).map(|p| (i, p)))
            {
                Some((i, p)) if p.parent.is_some() => format!(
                    "{} · {} [{}] · {name}",
                    o.source.label(),
                    p.field.qualified(),
                    i + 1
                ),
                _ => format!("{} · {name}", o.source.label()),
            };
            let value = match &o.value {
                Shape::Text(s) | Shape::PdfName(s) | Shape::Xml(s) => Some(s.clone()),
                Shape::PdfObject(hex) => Some(pdf_object(hex)),
                Shape::Boolean(v) => Some(v.to_string()),
                Shape::Integer(v) => Some(v.to_string()),
                Shape::Real(v) => Some(v.to_string()),
                Shape::Null => Some("null".into()),
                Shape::Seq(items) | Shape::Bag(items) | Shape::Alt(items) => {
                    for (i, item) in items.iter().enumerate() {
                        let key = format!("{label} [{}]", i + 1);
                        rows.push((key.clone(), item.value.clone()));
                        attributes(&mut rows, &key, &item.qualifiers);
                    }
                    items.is_empty().then(|| "[]".into())
                }
                Shape::Resource(props) => {
                    for prop in props {
                        rows.push((
                            format!("{label} · {}", prop.field.qualified()),
                            prop.value.clone(),
                        ));
                    }
                    props.is_empty().then(|| "{}".into())
                }
            };
            if let Some(value) = value {
                rows.push((label.clone(), value));
            }
            attributes(&mut rows, &label, &o.attributes);
            if let Some(xml) = &o.xml {
                rows.push((format!("{label} · XML"), xml.clone()));
            }
            if let Some(error) = &o.error {
                rows.push((format!("{label} · Metadata error"), error.clone()));
            }
        }
        if let Some(mime) = &self.mimetype {
            rows.push(("mimetype".into(), mime.clone()));
        }
        if let Some(xml) = &self.apple_display_options {
            rows.push(("Apple display options".into(), xml.clone()));
        }
        if let Some(version) = &self.pdf_version {
            rows.push(("PDF version".into(), version.clone()));
        }
        for (i, id) in self.trailer_ids.iter().enumerate() {
            rows.push((format!("PDF trailer ID [{}]", i + 1), id.clone()));
        }
        if let Some(count) = self.physical_pages {
            rows.push(("Physical pages".into(), count.to_string()));
        }
        if let Some(packet) = &self.xmp_packet {
            rows.push(("Document XMP packet".into(), packet.clone()));
        }
        rows.extend(
            self.diagnostics
                .iter()
                .map(|msg| ("Metadata error".into(), msg.clone())),
        );
        rows
    }
}
