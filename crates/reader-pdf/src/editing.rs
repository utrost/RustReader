//! Write an incremental PDF revision, retaining the original page streams and object numbers.
mod xmp_list;

use crate::{input::Input, metadata::text, Result};
use otf_pdf_syntax::{
    serialize::to_bytes, Dict, File as Pdf, Name, ObjId, Object, OpenOptions, PdfString, Stream,
    Strictness,
};
use reader_core::editing::{self as edit, Metadata, AUTHOR, DC, ISBN, PUBLISHER, TITLE, YEAR};
use roxmltree::Node;
use std::{
    fs::File,
    io::{self, Seek, Write},
};

const RDF: &str = "http://www.w3.org/1999/02/22-rdf-syntax-ns#";
const XML: &str = "http://www.w3.org/XML/1998/namespace";
const TAG: [&str; 5] = ["title", "creator", "date", "identifier", "publisher"];
const INFO: [&str; 5] = ["Title", "Author", "Year", "ISBN", "Publisher"];
const EMPTY: &str = r#"<x:xmpmeta xmlns:x="adobe:ns:meta/"><rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#"><rdf:Description rdf:about=""/></rdf:RDF></x:xmpmeta>"#;

fn ioerr(e: impl std::fmt::Display) -> String {
    e.to_string()
}
fn properties(n: Node<'_, '_>, i: usize) -> bool {
    n.has_tag_name((DC, TAG[i])) || (i == ISBN && n.tag_name().name().eq_ignore_ascii_case("isbn"))
}
fn describes(n: Node<'_, '_>) -> bool {
    n.has_tag_name((RDF, "Description"))
        && n.attribute((RDF, "about")).is_none_or(str::is_empty)
        && n.parent().is_some_and(|p| p.has_tag_name((RDF, "RDF")))
}
fn eligible(i: usize, tag: &str, v: &str) -> bool {
    i != ISBN || tag.eq_ignore_ascii_case("isbn") || edit::is_isbn(v) || v.starts_with("urn:isbn:")
}
fn slots<'a>(n: Node<'a, 'a>, i: usize) -> Vec<Node<'a, 'a>> {
    let items: Vec<_> = n
        .children()
        .filter(Node::is_element)
        .flat_map(|seq| seq.children())
        .filter(|v| v.has_tag_name((RDF, "li")))
        .collect();
    if items.is_empty() {
        return eligible(i, n.tag_name().name(), n.text().unwrap_or(""))
            .then_some(n)
            .into_iter()
            .collect();
    }
    let target = if i == TITLE {
        items
            .iter()
            .find(|v| v.attribute((XML, "lang")) == Some("x-default"))
    } else {
        None
    };
    target
        .or_else(|| {
            items
                .iter()
                .find(|v| eligible(i, n.tag_name().name(), v.text().unwrap_or("")))
        })
        .copied()
        .into_iter()
        .collect()
}
fn attr_matches(ns: Option<&str>, name: &str, i: usize) -> bool {
    (ns == Some(DC) && name == TAG[i])
        || (i == ISBN && ns.is_some() && name.eq_ignore_ascii_case("isbn"))
}
struct Data {
    file: Pdf,
    root: ObjId,
    catalog: Dict,
    info: Dict,
    xml: String,
    stream: Dict,
    values: Metadata,
}
impl Data {
    fn open(source: &File) -> Result<Self> {
        let input = Input::new(source.try_clone().map_err(ioerr)?).map_err(ioerr)?;
        let file = Pdf::open(
            input,
            OpenOptions {
                strictness: Strictness::Strict,
                limits: otf_pdf_syntax::Limits {
                    max_decoded_size: 8 << 20,
                    max_object_size: 16 << 20,
                    ..Default::default()
                },
                ..Default::default()
            },
        )
        .map_err(ioerr)?;
        if file.trailer().contains_key(b"Encrypt") || file.was_rebuilt() {
            return Err(
                "Editing requires an unencrypted PDF with a valid cross-reference table.".into(),
            );
        }
        let root = file
            .trailer()
            .get_ref(b"Root")
            .ok_or("Missing PDF catalog")?;
        let catalog = file
            .resolve_dict(&Object::Ref(root))
            .ok_or("Invalid PDF catalog")?;
        if catalog.contains_key(b"Perms")
            || catalog
                .get(b"AcroForm")
                .and_then(|v| file.resolve_dict(v))
                .and_then(|v| v.get_int(b"SigFlags"))
                .unwrap_or(0)
                & 1
                != 0
        {
            return Err("This PDF has signature permissions or a signature field.".into());
        }
        let info = match file.trailer().get(b"Info") {
            Some(v) if *v != Object::Null => file
                .resolve_dict(v)
                .ok_or("Cannot read the PDF information dictionary")?,
            _ => Dict::new(),
        };
        let (xml, stream) = match catalog.get(b"Metadata") {
            Some(v) if *v != Object::Null => {
                let value = file.resolve(v);
                let stream = value.as_stream().ok_or("Cannot read the PDF XMP stream")?;
                let decoded = file.decode_stream(stream).map_err(ioerr)?;
                if !decoded.remaining.is_empty() {
                    return Err("Unsupported PDF XMP encoding.".into());
                }
                let raw = &decoded.data;
                let xml = if raw.starts_with(&[0xfe, 0xff]) || raw.starts_with(&[0xff, 0xfe]) {
                    let utf8 = text(raw);
                    // The packet will be serialized as UTF-8.
                    if utf8.trim_start().starts_with("<?xml") {
                        let end = utf8.find("?>").ok_or("Invalid XMP declaration")?;
                        utf8[end + 2..].to_owned()
                    } else {
                        utf8
                    }
                } else {
                    String::from_utf8(raw.to_vec()).map_err(ioerr)?
                };
                (xml, stream.dict.clone())
            }
            _ => (EMPTY.to_owned(), Dict::new()),
        };
        let doc = edit::xml_doc(&xml)?;
        let values = std::array::from_fn(|i| {
            let entry = info
                .iter()
                .find(|(k, _)| k.as_bytes().eq_ignore_ascii_case(INFO[i].as_bytes()))
                .and_then(|(_, v)| match file.resolve(v) {
                    Object::String(s) => Some(text(&s.bytes)),
                    Object::Int(n) => Some(n.to_string()),
                    _ => None,
                });
            let v = entry
                .filter(|s| !s.trim().is_empty())
                .or_else(|| {
                    doc.descendants().filter(|n| describes(*n)).find_map(|d| {
                        d.children()
                            .filter(|n| properties(*n, i))
                            .flat_map(|n| slots(n, i))
                            .find_map(|n| n.text().map(String::from))
                            .or_else(|| {
                                d.attributes()
                                    .find(|a| {
                                        attr_matches(a.namespace(), a.name(), i)
                                            && eligible(i, a.name(), a.value())
                                    })
                                    .map(|a| a.value().into())
                            })
                    })
                })
                .unwrap_or_default();
            match i {
                YEAR => edit::publication_date(&v).into(),
                ISBN => v.strip_prefix("urn:isbn:").unwrap_or(&v).into(),
                _ => v,
            }
        });
        let values = Metadata {
            values,
            subjects: xmp_list::read_terms(&doc, "subject"),
            languages: xmp_list::read_terms(&doc, "language"),
            creators: xmp_list::read_credits(&doc, "creator"),
            contributors: xmp_list::read_credits(&doc, "contributor"),
        };
        Ok(Self {
            file,
            root,
            catalog,
            info,
            xml,
            stream,
            values,
        })
    }
}
pub fn read_pdf(file: File) -> Result<Metadata> {
    Ok(Data::open(&file)?.values)
}

fn value(i: usize, old: &str, new: &str, identifier: bool) -> String {
    match i {
        YEAR => edit::dated(old, new),
        ISBN if identifier => format!("urn:isbn:{}", edit::isbn_digits(new)),
        _ => new.into(),
    }
}
fn change_xmp(xml: &mut String, i: usize, new: &str) -> Result<()> {
    let doc = edit::xml_doc(xml)?;
    let rdf = doc
        .descendants()
        .find(|n| n.has_tag_name((RDF, "RDF")))
        .ok_or("Could not locate RDF in the PDF XMP packet.")?;
    let mut patches = Vec::new();
    for d in rdf.children().filter(|n| describes(*n)) {
        for a in d.attributes().filter(|a| {
            attr_matches(a.namespace(), a.name(), i) && eligible(i, a.name(), a.value())
        }) {
            patches.push((
                a.range_value(),
                edit::escape(&value(i, a.value(), new, a.name() == "identifier")),
            ));
        }
        for prop in d.children().filter(|n| properties(*n, i)) {
            for n in slots(prop, i) {
                if n.children().any(|c| c.is_element()) {
                    return Err(format!("Unsupported structured XMP {}.", TAG[i]));
                }
                patches.push(edit::body(
                    xml,
                    n,
                    &edit::escape(&value(
                        i,
                        n.text().unwrap_or(""),
                        new,
                        prop.has_tag_name((DC, "identifier")),
                    )),
                    false,
                )?);
            }
        }
    }
    if patches.is_empty() {
        let v = edit::escape(&value(i, "", new, i == ISBN));
        let inner = match i {
            TITLE => format!("<rdf:Alt><rdf:li xml:lang=\"x-default\">{v}</rdf:li></rdf:Alt>"),
            AUTHOR | YEAR => format!("<rdf:Seq><rdf:li>{v}</rdf:li></rdf:Seq>"),
            PUBLISHER => format!("<rdf:Bag><rdf:li>{v}</rdf:li></rdf:Bag>"),
            _ => v,
        };
        let tag = TAG[i];
        // An existing dc:identifier may be a DOI/UUID. Give ISBN its own
        // namespaced property in that case, preserving the original identifier.
        let field = if i == ISBN
            && rdf.children().filter(|n| describes(*n)).any(|d| {
                d.children().any(|n| n.has_tag_name((DC, "identifier")))
                    || d.attribute((DC, "identifier")).is_some()
            }) {
            format!(
                "<pdfx:ISBN xmlns:pdfx=\"http://ns.adobe.com/pdfx/1.3/\">{}</pdfx:ISBN>",
                edit::escape(new)
            )
        } else {
            format!("<dc:{tag} xmlns:dc=\"{DC}\" xmlns:rdf=\"{RDF}\">{inner}</dc:{tag}>")
        };
        if let Some(desc) = rdf.children().find(|n| describes(*n)) {
            patches.push(edit::body(xml, desc, &field, true)?);
        } else {
            patches.push(edit::body(
                xml,
                rdf,
                &format!(
                    "<rdf:Description xmlns:rdf=\"{RDF}\" rdf:about=\"\">{field}</rdf:Description>"
                ),
                true,
            )?);
        }
    }
    edit::apply(xml, patches);
    Ok(())
}
pub fn write_pdf(
    mut source: File,
    mut out: impl Write + Seek,
    before: &Metadata,
    after: &Metadata,
) -> Result<()> {
    let checked = after.checked(before, true)?;
    let (old, new) = (&before.values, &checked.values);
    let Data {
        file,
        root,
        mut catalog,
        mut info,
        mut xml,
        mut stream,
        values,
    } = Data::open(&source)?;
    if &values != before {
        return Err("Book metadata changed. Reopen the editor.".into());
    }
    for i in 0..new.len() {
        if new[i] == old[i] {
            continue;
        }
        let key = info
            .iter()
            .find(|(k, _)| k.as_bytes().eq_ignore_ascii_case(INFO[i].as_bytes()))
            .map(|(k, _)| k.clone())
            .unwrap_or_else(|| Name::from(INFO[i]));
        let bytes = [0xfe, 0xff]
            .into_iter()
            .chain(new[i].encode_utf16().flat_map(u16::to_be_bytes))
            .collect::<Vec<_>>();
        info.insert(key, Object::String(PdfString::hex(bytes)));
        if i != AUTHOR {
            change_xmp(&mut xml, i, &new[i])?;
        }
    }
    xmp_list::change_credits(&mut xml, "creator", &before.creators, &checked.creators)?;
    xmp_list::change_credits(
        &mut xml,
        "contributor",
        &before.contributors,
        &checked.contributors,
    )?;
    xmp_list::change_terms(&mut xml, "subject", &before.subjects, &checked.subjects)?;
    xmp_list::change_terms(&mut xml, "language", &before.languages, &checked.languages)?;
    edit::xml_doc(&xml)?;
    let size = file
        .trailer()
        .get_int(b"Size")
        .and_then(|n| u32::try_from(n).ok())
        .ok_or("Invalid PDF object count")?;
    let first = size.max(
        file.entries()
            .keys()
            .next_back()
            .copied()
            .unwrap_or(0)
            .checked_add(1)
            .ok_or("PDF object count overflow")?,
    );
    let next = first.checked_add(2).ok_or("PDF object count overflow")?;
    let (info_id, xmp_id) = (ObjId::new(first, 0), ObjId::new(first + 1, 0));
    catalog.insert("Metadata", Object::Ref(xmp_id));
    for name in [
        "Length",
        "Filter",
        "DecodeParms",
        "F",
        "FFilter",
        "FDecodeParms",
        "DL",
    ] {
        stream.remove(name.as_bytes());
    }
    stream.insert("Type", Object::Name(Name::from("Metadata")));
    stream.insert("Subtype", Object::Name(Name::from("XML")));
    let prev = file
        .startxref()
        .map_err(ioerr)?
        .ok_or("Missing PDF startxref")?;
    let shift = file.offset_shift().map_err(ioerr)?;
    source.rewind().map_err(ioerr)?;
    io::copy(&mut source, &mut out).map_err(ioerr)?;
    writeln!(out).map_err(ioerr)?;
    let mut rows = Vec::new();
    for (id, object) in [
        (root, Object::Dict(catalog)),
        (info_id, Object::Dict(info)),
        (
            xmp_id,
            Object::Stream(Stream {
                dict: stream,
                raw: xml.into_bytes().into(),
            }),
        ),
    ] {
        let at = out
            .stream_position()
            .map_err(ioerr)?
            .checked_sub(shift)
            .ok_or("Invalid PDF offset shift")?;
        if at > 9_999_999_999 {
            return Err("PDF exceeds the classic cross-reference offset limit.".into());
        }
        rows.push((id, at));
        writeln!(out, "{} {} obj", id.num, id.generation).map_err(ioerr)?;
        out.write_all(&to_bytes(&object)).map_err(ioerr)?;
        writeln!(out, "\nendobj").map_err(ioerr)?;
    }
    let at = out
        .stream_position()
        .map_err(ioerr)?
        .checked_sub(shift)
        .ok_or("Invalid PDF offset shift")?;
    writeln!(out, "xref").map_err(ioerr)?;
    for (id, offset) in rows {
        writeln!(out, "{} 1\n{offset:010} {:05} n ", id.num, id.generation).map_err(ioerr)?;
    }
    let mut trailer = file.trailer().clone();
    for name in [
        "XRefStm",
        "Type",
        "W",
        "Index",
        "Length",
        "Filter",
        "DecodeParms",
    ] {
        trailer.remove(name.as_bytes());
    }
    trailer.insert("Size", i64::from(next));
    trailer.insert("Info", Object::Ref(info_id));
    trailer.insert("Prev", i64::try_from(prev).map_err(ioerr)?);
    writeln!(out, "trailer").map_err(ioerr)?;
    out.write_all(&to_bytes(&Object::Dict(trailer)))
        .map_err(ioerr)?;
    writeln!(out, "\nstartxref\n{at}\n%%EOF").map_err(ioerr)
}
