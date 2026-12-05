//! Bibliographic fields shared by the desktop and Android file editors.
use crate::Result;
use roxmltree::{Document, Node};
use std::{
    fs::File,
    io::{Read, Seek, Write},
    ops::Range,
};
use zip::{ZipArchive, ZipWriter};

pub type Values = [String; 5];
pub const TITLE: usize = 0;
pub const AUTHOR: usize = 1;
pub const YEAR: usize = 2;
pub const ISBN: usize = 3;
pub const PUBLISHER: usize = 4;
pub const LABELS: [&str; 5] = ["Title", "Author", "Publication date", "ISBN", "Publisher"];
pub const DC: &str = "http://purl.org/dc/elements/1.1/";
const OPF: &str = "http://www.idpf.org/2007/opf";
fn isbn_value(value: &str) -> &str {
    let value = value.trim();
    for prefix in ["urn:isbn:", "isbn:"] {
        if value
            .get(..prefix.len())
            .is_some_and(|s| s.eq_ignore_ascii_case(prefix))
        {
            return &value[prefix.len()..];
        }
    }
    value
}
pub fn isbn_digits(value: &str) -> String {
    isbn_value(value)
        .chars()
        .filter(|c| !c.is_whitespace() && *c != '-')
        .map(|c| c.to_ascii_uppercase())
        .collect()
}
pub fn is_isbn(value: &str) -> bool {
    crate::record::isbn(value.trim()).is_some()
}
/// Precision presented by the bibliographic editor. File history uses separate fields.
pub fn publication_date(value: &str) -> &str {
    let Some(year) = value
        .get(..4)
        .filter(|s| s.bytes().all(|c| c.is_ascii_digit()))
    else {
        return "";
    };
    let Some(month) = value.get(..7).filter(|s| {
        s.as_bytes()[4] == b'-'
            && matches!(
                &s[5..],
                "01" | "02" | "03" | "04" | "05" | "06" | "07" | "08" | "09" | "10" | "11" | "12"
            )
    }) else {
        return year;
    };
    value
        .get(..10)
        .filter(|s| {
            chrono::NaiveDate::parse_from_str(s, "%Y-%m-%d").is_ok() && s.as_bytes()[7] == b'-'
        })
        .unwrap_or(month)
}
pub fn dated(old: &str, new: &str) -> String {
    if new.len() == 10 && publication_date(old).len() == 10 && old.as_bytes().get(10) == Some(&b'T')
    {
        format!("{new}{}", &old[10..])
    } else {
        new.to_owned()
    }
}
pub fn validate(old: &Values, new: &Values) -> Result<()> {
    for (i, s) in new.iter().enumerate().filter(|(i, s)| old[*i] != ***s) {
        if s.trim().is_empty() {
            return Err(format!("Enter a value for {}.", LABELS[i]));
        }
        if s.chars()
            .any(|c| c.is_control() || matches!(c, '\u{fffe}' | '\u{ffff}'))
            || s.len() > 4096
        {
            return Err(format!("Invalid or oversized {}.", LABELS[i]));
        }
        if i == YEAR && publication_date(s) != s {
            return Err("Use YYYY, YYYY-MM or YYYY-MM-DD for the publication date.".into());
        }
        if i == ISBN && !is_isbn(s) {
            return Err("Enter an ISBN-10 or ISBN-13 with a valid check digit.".into());
        }
    }
    Ok(())
}
pub fn verify(saved: &Values, requested: &Values) -> Result<()> {
    for (i, (actual, wanted)) in saved.iter().zip(requested).enumerate() {
        if actual != wanted && !(i == ISBN && isbn_digits(actual) == isbn_digits(wanted)) {
            return Err(format!("The saved {} could not be verified.", LABELS[i]));
        }
    }
    Ok(())
}
pub fn filename(v: &Values, ext: &str) -> Result<String> {
    if v[TITLE].trim().is_empty() {
        return Err("Enter a title to generate a filename.".into());
    }
    let mut name = v[TITLE].trim().to_owned();
    if !v[AUTHOR].trim().is_empty() {
        name.push_str(" - ");
        name.push_str(v[AUTHOR].trim());
    }
    if !v[YEAR].is_empty() {
        name.push_str(&format!(
            " ({})",
            publication_date(&v[YEAR]).get(..4).unwrap_or(&v[YEAR])
        ));
    }
    let mut stem = String::new();
    for c in name.chars() {
        let c = if c.is_control() || "<>:\"/\\|?*".contains(c) {
            '_'
        } else {
            c
        };
        if stem.len() + c.len_utf8() > 240 {
            break;
        }
        stem.push(c);
    }
    let stem = stem.trim_matches([' ', '.']);
    if stem.is_empty() {
        return Err("The metadata produces an empty filename.".into());
    }
    let first = stem.split('.').next().unwrap().trim_end().to_uppercase();
    let reserved = matches!(
        first.as_str(),
        "CON" | "PRN" | "NUL" | "AUX" | "CONIN$" | "CONOUT$"
    ) || ["COM", "LPT"].iter().any(|p| {
        first.strip_prefix(p).is_some_and(|s| {
            matches!(
                s,
                "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" | "¹" | "²" | "³"
            )
        })
    });
    if !["epub", "pdf"].iter().any(|e| ext.eq_ignore_ascii_case(e)) {
        return Err("Unsupported filename extension.".into());
    }
    Ok(format!("{}{stem}.{ext}", if reserved { "_" } else { "" }))
}

pub fn escape(s: &str) -> String {
    html_escape::encode_double_quoted_attribute(s)
        .replace('\'', "&apos;")
        .replace('>', "&gt;")
}
pub type Patch = (Range<usize>, String);
/// Retain the original element name, attributes and namespace declarations, including on empty elements.
pub fn body(xml: &str, node: Node<'_, '_>, value: &str, append: bool) -> Result<Patch> {
    let range = node.range();
    let raw = &xml[range.clone()];
    let mut quote = None;
    let end = raw
        .char_indices()
        .find_map(|(i, c)| {
            if quote == Some(c) {
                quote = None;
            } else if quote.is_none() {
                match c {
                    '\'' | '"' => quote = Some(c),
                    '>' => return Some(i),
                    _ => (),
                }
            }
            None
        })
        .ok_or("Malformed XML start tag")?;
    if raw[..end].ends_with('/') {
        let qname = raw[1..end - 1]
            .split_whitespace()
            .next()
            .ok_or("Missing XML tag name")?;
        return Ok((
            range.start + end - 1..range.end,
            format!(">{value}</{qname}>"),
        ));
    }
    let close = raw.rfind("</").ok_or("Missing XML end tag")? + range.start;
    Ok((
        (if append { close } else { range.start + end + 1 })..close,
        value.to_owned(),
    ))
}
pub fn apply(xml: &mut String, mut patches: Vec<Patch>) {
    patches.sort_by_key(|(r, _)| std::cmp::Reverse(r.start));
    for (range, replacement) in patches {
        xml.replace_range(range, &replacement);
    }
}
pub fn xml_doc(s: &str) -> Result<Document<'_>> {
    Document::parse_with_options(
        s,
        roxmltree::ParsingOptions {
            allow_dtd: true,
            ..Default::default()
        },
    )
    .map_err(|e| e.to_string())
}
fn xml_entry(zip: &mut ZipArchive<File>, name: &str) -> Result<String> {
    let mut data = String::new();
    zip.by_name(name)
        .map_err(|e| e.to_string())?
        .take((8 << 20) + 1)
        .read_to_string(&mut data)
        .map_err(|e| e.to_string())?;
    if data.len() > 8 << 20 {
        return Err("EPUB metadata exceeds 8 MiB.".into());
    }
    Ok(data)
}
fn package(zip: &mut ZipArchive<File>) -> Result<(String, String)> {
    let container = xml_entry(zip, "META-INF/container.xml")?;
    let doc = xml_doc(&container)?;
    let root = doc.root_element();
    let namespace = root.tag_name().namespace();
    if !root.has_tag_name("container")
        || !matches!(
            namespace,
            None | Some("urn:oasis:names:tc:opendocument:xmlns:container")
        )
    {
        return Err("Invalid EPUB container".into());
    }
    let rootfile = |n: &Node<'_, '_>| {
        n.is_element() && n.has_tag_name("rootfile") && n.tag_name().namespace() == namespace
    };
    let path = root
        .children()
        .filter(|n| n.has_tag_name("rootfiles") && n.tag_name().namespace() == namespace)
        .flat_map(|n| n.children())
        .find(rootfile)
        .or_else(|| {
            if namespace.is_none() {
                root.children().find(rootfile)
            } else {
                None
            }
        })
        .and_then(|n| n.attribute("full-path"))
        .ok_or("Missing EPUB package")?;
    Ok((path.into(), xml_entry(zip, path)?))
}
fn metadata<'a>(doc: &'a Document<'_>) -> Option<Node<'a, 'a>> {
    let root = doc.root_element();
    root.children().find(|n| {
        n.has_tag_name("metadata") && n.tag_name().namespace() == root.tag_name().namespace()
    })
}
fn fields<'a>(
    meta: Node<'a, 'a>,
    name: &'static str,
) -> impl Iterator<Item = Node<'a, 'a>> + Clone {
    meta.children().filter(move |n| {
        n.has_tag_name((DC, name))
            || (meta.tag_name().namespace().is_none()
                && n.tag_name().namespace().is_none()
                && n.has_tag_name(name))
    })
}
fn refines<'a>(meta: Node<'a, 'a>, n: Node<'a, 'a>, property: &str) -> Option<&'a str> {
    let id = n.attribute("id")?;
    meta.children()
        .find(|m| {
            m.has_tag_name("meta")
                && m.tag_name().namespace() == meta.tag_name().namespace()
                && m.attribute("property") == Some(property)
                && m.attribute("refines").and_then(|v| v.strip_prefix('#')) == Some(id)
        })
        .and_then(|m| m.text())
}
fn opf_node<'a>(meta: Node<'a, 'a>, i: usize) -> Option<Node<'a, 'a>> {
    let name = ["title", "creator", "date", "identifier", "publisher"][i];
    let entries = fields(meta, name);
    let refines = |n: Node<'a, 'a>, property: &str| refines(meta, n, property);
    if i == TITLE {
        if let Some(n) = entries
            .clone()
            .find(|n| refines(*n, "title-type") == Some("main"))
        {
            return Some(n);
        }
    }
    entries.into_iter().find(|n| match i {
        AUTHOR => n
            .attribute((OPF, "role"))
            .or_else(|| refines(*n, "role"))
            .is_none_or(|v| matches!(v, "aut" | "author")),
        YEAR => n
            .attribute((OPF, "event"))
            .is_none_or(|v| v.is_empty() || v == "publication"),
        ISBN => {
            is_isbn(n.text().unwrap_or(""))
                || n.attribute((OPF, "scheme"))
                    .is_some_and(|v| v.eq_ignore_ascii_case("isbn"))
                || matches!(refines(*n, "identifier-type"), Some("15" | "02"))
        }
        _ => true,
    })
}
fn parse_fields(xml: &str) -> Result<(Values, bool)> {
    let doc = xml_doc(xml)?;
    let meta = metadata(&doc);
    let root = doc.root_element();
    if !root.has_tag_name("package") || !matches!(root.tag_name().namespace(), None | Some(OPF)) {
        return Err("Invalid EPUB package".into());
    }
    let values: Values = std::array::from_fn(|i| {
        let raw = meta
            .and_then(|m| opf_node(m, i))
            .and_then(|n| n.text())
            .unwrap_or("")
            .trim();
        match i {
            YEAR => publication_date(raw).into(),
            ISBN => isbn_value(raw).into(),
            _ => raw.into(),
        }
    });
    let primary = root
        .attribute("unique-identifier")
        .and_then(|id| fields(meta?, "identifier").find(|n| n.attribute("id") == Some(id)));
    let isbn_locked = primary.is_some_and(|p| {
        meta.and_then(|m| opf_node(m, ISBN)) == Some(p)
            || (is_isbn(&values[ISBN])
                && isbn_digits(p.text().unwrap_or("")) == isbn_digits(&values[ISBN]))
    });
    Ok((values, isbn_locked))
}
pub fn epub_fields(file: File) -> Result<(Values, bool)> {
    let mut zip = ZipArchive::new(file).map_err(|e| e.to_string())?;
    parse_fields(&package(&mut zip)?.1)
}
pub fn read_epub(file: File) -> Result<Values> {
    epub_fields(file).map(|(values, _)| values)
}
pub fn write_epub(file: File, out: impl Write + Seek, old: &Values, new: &Values) -> Result<()> {
    validate(old, new)?;
    let mut zip = ZipArchive::new(file).map_err(|e| e.to_string())?;
    let (path, mut xml) = package(&mut zip)?;
    let (observed, isbn_locked) = parse_fields(&xml)?;
    if isbn_locked && old[ISBN] != new[ISBN] {
        return Err("The EPUB package primary identifier must be preserved.".into());
    }
    if &observed != old {
        return Err("Book metadata changed. Reopen the editor.".into());
    }
    if zip.index_for_name("META-INF/signatures.xml").is_some() {
        return Err("This EPUB has a digital signature.".into());
    }
    for i in 0..LABELS.len() {
        if old[i] == new[i] {
            continue;
        }
        let doc = xml_doc(&xml)?;
        let root = doc.root_element();
        let tag = ["title", "creator", "date", "identifier", "publisher"][i];
        let meta = metadata(&doc);
        let patch = if let Some(n) = meta.and_then(|m| opf_node(m, i)) {
            if n.children().any(|c| c.is_element()) {
                return Err(format!("Unsupported structured EPUB {tag}."));
            }
            if i == ISBN {
                let meta = meta.unwrap();
                let mut patches = Vec::new();
                for entry in fields(meta, "identifier").filter(|item| {
                    *item == n
                        || (is_isbn(&old[i])
                            && isbn_digits(item.text().unwrap_or("")) == isbn_digits(&old[i]))
                }) {
                    if entry.children().any(|c| c.is_element()) {
                        return Err("Unsupported structured EPUB identifier.".into());
                    }
                    let source = entry.text().unwrap_or("").trim();
                    let prefix = &source[..source.len() - isbn_value(source).len()];
                    let changed = format!("{prefix}{}", isbn_value(&new[i]));
                    patches.push(body(&xml, entry, &escape(&changed), false)?);
                }
                apply(&mut xml, patches);
                continue;
            }
            let old = n.text().unwrap_or("");
            let value = match i {
                YEAR => dated(old, &new[i]),
                _ => new[i].clone(),
            };
            body(&xml, n, &escape(&value), false)?
        } else {
            let v = if i == ISBN {
                format!("urn:isbn:{}", isbn_digits(&new[i]))
            } else {
                escape(&new[i])
            };
            let field = format!("<dc:{tag} xmlns:dc=\"{DC}\">{v}</dc:{tag}>");
            if let Some(meta) = meta {
                body(&xml, meta, &field, true)?
            } else {
                let prefix = root
                    .lookup_prefix(OPF)
                    .map(|p| format!("{p}:"))
                    .unwrap_or_default();
                let insert = format!("<{prefix}metadata>{field}</{prefix}metadata>");
                if let Some(child) = root.children().find(Node::is_element) {
                    (child.range().start..child.range().start, insert)
                } else {
                    body(&xml, root, &insert, true)?
                }
            }
        };
        apply(&mut xml, vec![patch]);
    }
    let doc = xml_doc(&xml)?;
    if doc
        .root_element()
        .attribute("version")
        .is_some_and(|v| v.starts_with('3'))
    {
        let meta = metadata(&doc).ok_or("Missing EPUB metadata")?;
        let now = chrono::DateTime::<chrono::Utc>::from(std::time::SystemTime::now())
            .format("%Y-%m-%dT%H:%M:%SZ")
            .to_string();
        let patch = if let Some(n) = meta.children().find(|n| {
            n.attribute("property") == Some("dcterms:modified") && n.attribute("refines").is_none()
        }) {
            body(&xml, n, &now, false)?
        } else {
            let prefix = meta
                .lookup_prefix(OPF)
                .map(|p| format!("{p}:"))
                .unwrap_or_default();
            body(
                &xml,
                meta,
                &format!("<{prefix}meta property=\"dcterms:modified\">{now}</{prefix}meta>"),
                true,
            )?
        };
        apply(&mut xml, vec![patch]);
    }
    xml_doc(&xml)?;
    let mut writer = ZipWriter::new(out);
    writer.set_raw_comment(zip.comment().into());
    for idx in 0..zip.len() {
        let file = zip.by_index(idx).map_err(|e| e.to_string())?;
        if file.name() == path {
            writer
                .start_file(&path, file.options())
                .map_err(|e| e.to_string())?;
            writer
                .write_all(xml.as_bytes())
                .map_err(|e| e.to_string())?;
        } else {
            writer.raw_copy_file(file).map_err(|e| e.to_string())?;
        }
    }
    writer.finish().map_err(|e| e.to_string())?;
    Ok(())
}

#[cfg(test)]
mod date_tests {
    use super::*;
    #[test]
    fn publication_precision_is_explicit() {
        for date in ["2019", "2019-05", "2024-02-29"] {
            assert_eq!(publication_date(date), date);
        }
        for date in [
            "2019-13",
            "2023-02-29",
            "2019-00",
            "2019-5",
            "20",
            "2024-üm",
        ] {
            assert_ne!(publication_date(date), date);
        }
        assert_eq!(dated("2024-02-29T11:22:33+01:00", "2019-05"), "2019-05");
        assert_eq!(
            dated("2024-02-29T11:22:33+01:00", "2024-03-01"),
            "2024-03-01T11:22:33+01:00"
        );
    }
}
