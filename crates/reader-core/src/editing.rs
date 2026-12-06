//! Bibliographic fields shared by the desktop and Android file editors.
use crate::Result;
use roxmltree::{Document, Node};
use std::{
    fs::File,
    io::{Read, Seek, Write},
    ops::Range,
};
use zip::{ZipArchive, ZipWriter};

mod review;
pub use review::Change;
mod terms;
pub use terms::{Term, TermChanges};

pub type Values = [String; 5];
/// One source credit is one name, including any punctuation within it.
/// Existing EPUB roles are retained even when the name changes.
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Credit {
    pub name: String,
    #[serde(default)]
    pub role: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Metadata {
    pub values: Values,
    /// EPUB keeps the primary creator in the Author field. PDF keeps every XMP creator here.
    pub creators: Vec<Credit>,
    pub contributors: Vec<Credit>,
    #[serde(default)]
    pub subjects: Vec<Term>,
    #[serde(default)]
    pub languages: Vec<Term>,
}

impl Metadata {
    pub fn checked(&self, old: &Self, pdf: bool) -> Result<Self> {
        validate(&old.values, &self.values)?;
        TermChanges::new(&old.subjects, &self.subjects, "subject")?;
        TermChanges::new(&old.languages, &self.languages, "language")?;
        if !pdf && !old.languages.is_empty() && self.languages.is_empty() {
            return Err("Keep at least one language in the EPUB package.".into());
        }
        for (original, edited) in [
            (&old.creators, &self.creators),
            (&old.contributors, &self.contributors),
        ] {
            if edited.len() < original.len() {
                return Err("Existing credits must be preserved.".into());
            }
            for (i, person) in edited.iter().enumerate() {
                let prior = original.get(i);
                if prior == Some(person) {
                    continue;
                }
                if person.name.trim().is_empty()
                    || person
                        .name
                        .chars()
                        .any(|c| c.is_control() || matches!(c, '\u{fffe}' | '\u{ffff}'))
                    || person.name.len() > 4096
                {
                    return Err(
                        "Enter a name of up to 4096 bytes for each new or changed credit.".into(),
                    );
                }
                if prior.is_some_and(|p| p.role != person.role)
                    || (prior.is_none()
                        && !(person.role.is_empty()
                            || (!pdf && matches!(person.role.as_str(), "aut" | "edt" | "trl"))))
                {
                    return Err("Unsupported change to a contributor role.".into());
                }
            }
        }
        let mut result = self.clone();
        if pdf {
            let previous = old.creators.first().map(|p| p.name.as_str());
            if let Some(first) = result.creators.first_mut() {
                if previous == Some(old.values[AUTHOR].as_str()) {
                    if first.name == old.values[AUTHOR] {
                        first.name.clone_from(&self.values[AUTHOR]);
                    } else if old.values[AUTHOR] == self.values[AUTHOR] {
                        result.values[AUTHOR].clone_from(&first.name);
                    }
                } else if old.values[AUTHOR].is_empty()
                    && previous.is_none()
                    && result.values[AUTHOR].is_empty()
                {
                    result.values[AUTHOR].clone_from(&first.name);
                }
            } else if old.values[AUTHOR] != self.values[AUTHOR] && !self.values[AUTHOR].is_empty() {
                result.creators.push(Credit {
                    name: self.values[AUTHOR].clone(),
                    role: String::new(),
                });
            }
        } else if self.creators.len() > old.creators.len() && self.values[AUTHOR].trim().is_empty()
        {
            return Err("Enter the primary author before adding another creator.".into());
        }
        Ok(result)
    }

    pub fn verify(&self, expected: &Self) -> Result<()> {
        verify(&self.values, &expected.values)?;
        if self.creators != expected.creators || self.contributors != expected.contributors {
            return Err("The saved contributors could not be verified.".into());
        }
        for (saved, wanted) in [
            (&self.subjects, &expected.subjects),
            (&self.languages, &expected.languages),
        ] {
            if !saved
                .iter()
                .map(|t| &t.value)
                .eq(wanted.iter().map(|t| &t.value))
            {
                return Err("The saved languages or subjects could not be verified.".into());
            }
        }
        Ok(())
    }
}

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
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum FilenameOrder {
    #[default]
    TitleAuthor,
    AuthorTitle,
    Title,
    FamilyNameTitle,
}
impl FilenameOrder {
    pub fn label(self) -> &'static str {
        match self {
            Self::TitleAuthor => "Title - Author (Year)",
            Self::AuthorTitle => "Author - Title (Year)",
            Self::Title => "Title (Year)",
            Self::FamilyNameTitle => "Last name, First name - Title (Year)",
        }
    }
}
pub fn filename(v: &Values, ext: &str, order: FilenameOrder) -> Result<String> {
    filename_with_isbn(v, ext, order, false)
}

pub fn filename_with_isbn(
    v: &Values,
    ext: &str,
    order: FilenameOrder,
    include_isbn: bool,
) -> Result<String> {
    let title = v[TITLE].trim();
    if title.is_empty() {
        return Err("Enter a title to generate a filename.".into());
    }
    let author = v[AUTHOR].trim();
    let name = match order {
        FilenameOrder::FamilyNameTitle if !author.is_empty() => {
            let sorted = author
                .split(';')
                .map(|person| {
                    let person = person.trim();
                    if person.contains(',') {
                        return person.to_owned();
                    }
                    let words: Vec<_> = person.split_whitespace().collect();
                    let mut split = words.len().saturating_sub(1);
                    while split > 1
                        && [
                            "von", "van", "de", "der", "den", "del", "da", "zu", "le", "la", "di",
                            "du",
                        ]
                        .contains(&words[split - 1].to_lowercase().as_str())
                    {
                        split -= 1;
                    }
                    if split == 0 {
                        person.to_owned()
                    } else {
                        format!("{}, {}", words[split..].join(" "), words[..split].join(" "))
                    }
                })
                .collect::<Vec<_>>()
                .join("; ");
            format!("{sorted} - {title}")
        }
        FilenameOrder::TitleAuthor if !author.is_empty() => format!("{title} - {author}"),
        FilenameOrder::AuthorTitle if !author.is_empty() => format!("{author} - {title}"),
        _ => title.into(),
    };
    let mut suffix = publication_date(&v[YEAR])
        .get(..4)
        .map(|year| format!(" ({year})"))
        .unwrap_or_default();
    if include_isbn {
        if let Some(isbn) = crate::record::isbn(v[ISBN].trim()) {
            suffix.push_str(&format!(" [{isbn}]"));
        }
    }
    let mut stem = String::new();
    for c in name.chars() {
        let c = if c.is_control() || "<>:\"/\\|?*".contains(c) {
            '_'
        } else {
            c
        };
        if stem.len() + c.len_utf8() + suffix.len() > 240 {
            break;
        }
        stem.push(c);
    }
    let stem = stem.trim_matches([' ', '.']);
    if stem.is_empty() {
        return Err("The metadata produces an empty filename.".into());
    }
    let reserved = reserved_filename(stem);
    if !["epub", "pdf"].iter().any(|e| ext.eq_ignore_ascii_case(e)) {
        return Err("Unsupported filename extension.".into());
    }
    Ok(format!(
        "{}{stem}{suffix}.{ext}",
        if reserved { "_" } else { "" }
    ))
}

pub fn reserved_filename(stem: &str) -> bool {
    let first = stem.split('.').next().unwrap().trim_end().to_uppercase();
    matches!(
        first.as_str(),
        "CON" | "PRN" | "NUL" | "AUX" | "CONIN$" | "CONOUT$"
    ) || ["COM", "LPT"].iter().any(|p| {
        first.strip_prefix(p).is_some_and(|s| {
            matches!(
                s,
                "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" | "¹" | "²" | "³"
            )
        })
    })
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
fn credit_nodes<'a>(meta: Node<'a, 'a>, tag: &'static str) -> Vec<Node<'a, 'a>> {
    let primary = opf_node(meta, AUTHOR);
    fields(meta, tag)
        .filter(|n| Some(*n) != primary && !n.children().any(|c| c.is_element()))
        .collect()
}
fn epub_credits(meta: Option<Node<'_, '_>>, tag: &'static str) -> Vec<Credit> {
    let Some(meta) = meta else { return Vec::new() };
    credit_nodes(meta, tag)
        .into_iter()
        .map(|n| Credit {
            name: n
                .children()
                .filter(Node::is_text)
                .filter_map(|c| c.text())
                .collect(),
            role: n
                .attribute((OPF, "role"))
                .or_else(|| refines(meta, n, "role"))
                .unwrap_or("")
                .into(),
        })
        .collect()
}

fn insert_fields(xml: &str, root: Node<'_, '_>, fields: &str) -> Result<Patch> {
    if let Some(meta) = root.children().find(|c| {
        c.tag_name().name() == "metadata" && c.tag_name().namespace() == root.tag_name().namespace()
    }) {
        return body(xml, meta, fields, true);
    }
    let prefix = root
        .lookup_prefix(OPF)
        .map(|p| format!("{p}:"))
        .unwrap_or_default();
    let insert = format!("<{prefix}metadata>{fields}</{prefix}metadata>");
    if let Some(child) = root.children().find(Node::is_element) {
        Ok((child.range().start..child.range().start, insert))
    } else {
        body(xml, root, &insert, true)
    }
}

fn change_epub_credits(xml: &mut String, old: &Metadata, new: &Metadata) -> Result<()> {
    if old.creators == new.creators && old.contributors == new.contributors {
        return Ok(());
    }
    let doc = xml_doc(xml)?;
    let root = doc.root_element();
    let meta = metadata(&doc);
    let version3 = root
        .attribute("version")
        .is_some_and(|s| s.starts_with('3'));
    let mut ids: std::collections::HashSet<String> = doc
        .descendants()
        .filter_map(|n| n.attribute("id").map(String::from))
        .collect();
    let mut next = 1;
    let mut patches = Vec::new();
    let mut added = String::new();
    for (tag, before, after) in [
        ("creator", &old.creators, &new.creators),
        ("contributor", &old.contributors, &new.contributors),
    ] {
        let nodes = meta.map(|m| credit_nodes(m, tag)).unwrap_or_default();
        if nodes.len() != before.len() {
            return Err("The EPUB contributor list changed. Reopen the editor.".into());
        }
        for ((n, was), now) in nodes.iter().zip(before).zip(after) {
            if was.name != now.name {
                patches.push(body(xml, *n, &escape(&now.name), false)?);
            }
        }
        for person in &after[before.len()..] {
            let name = escape(&person.name);
            if person.role.is_empty() {
                added.push_str(&format!(r#"<dc:{tag} xmlns:dc="{DC}">{name}</dc:{tag}>"#));
            } else if version3 {
                let id = loop {
                    let id = format!("rustreader-credit-{next}");
                    next += 1;
                    if ids.insert(id.clone()) {
                        break id;
                    }
                };
                added.push_str(&format!(r##"<dc:{tag} xmlns:dc="{DC}" id="{id}">{name}</dc:{tag}><meta xmlns="{OPF}" refines="#{id}" property="role" scheme="marc:relators">{}</meta>"##,escape(&person.role)));
            } else {
                added.push_str(&format!(r#"<dc:{tag} xmlns:dc="{DC}" xmlns:opf="{OPF}" opf:role="{}">{name}</dc:{tag}>"#,escape(&person.role)));
            }
        }
    }
    if !added.is_empty() {
        patches.push(insert_fields(xml, root, &added)?);
    }
    apply(xml, patches);
    Ok(())
}

fn parse_fields(xml: &str) -> Result<(Metadata, bool)> {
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
    Ok((
        Metadata {
            values,
            subjects: terms::epub_read(meta, "subject"),
            languages: terms::epub_read(meta, "language"),
            creators: epub_credits(meta, "creator"),
            contributors: epub_credits(meta, "contributor"),
        },
        isbn_locked,
    ))
}
pub fn epub_fields(file: File) -> Result<(Metadata, bool)> {
    let mut zip = ZipArchive::new(file).map_err(|e| e.to_string())?;
    parse_fields(&package(&mut zip)?.1)
}
pub fn read_epub(file: File) -> Result<Metadata> {
    epub_fields(file).map(|(values, _)| values)
}
pub fn write_epub(
    file: File,
    out: impl Write + Seek,
    before: &Metadata,
    after: &Metadata,
) -> Result<()> {
    let checked = after.checked(before, false)?;
    let (old, new) = (&before.values, &checked.values);
    let mut zip = ZipArchive::new(file).map_err(|e| e.to_string())?;
    let (path, mut xml) = package(&mut zip)?;
    let (observed, isbn_locked) = parse_fields(&xml)?;
    if isbn_locked && old[ISBN] != new[ISBN] {
        return Err("The EPUB package primary identifier must be preserved.".into());
    }
    if &observed != before {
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
            insert_fields(&xml, root, &field)?
        };
        apply(&mut xml, vec![patch]);
    }
    change_epub_credits(&mut xml, before, &checked)?;
    terms::epub_change(&mut xml, "subject", &before.subjects, &checked.subjects)?;
    terms::epub_change(&mut xml, "language", &before.languages, &checked.languages)?;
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
    fn credits_preserve_repeated_people_refinements_and_distinct_roles() {
        for version in ["1.0", "2.0", "3.0"] {
            let mut xml = format!(
                r##"<package xmlns="{OPF}" xmlns:d="{DC}" version="{version}"><metadata><d:creator id="rustreader-credit-1">First</d:creator><d:creator id="extra">Doe, Jane</d:creator><d:contributor id="tool">Format &amp; Co.</d:contributor><meta refines="#tool" property="role">bkp</meta><meta refines="#extra" property="file-as">Prior sort</meta></metadata></package>"##
            );
            let (old, _) = parse_fields(&xml).unwrap();
            assert_eq!(old.creators[0].name, "Doe, Jane");
            assert_eq!(old.contributors[0].role, "bkp");
            let mut edited = old.clone();
            edited.creators[0].name = "Müller & Wolf".into();
            edited.contributors.push(Credit {
                name: "L. Author".into(),
                role: "trl".into(),
            });
            change_epub_credits(&mut xml, &old, &edited).unwrap();
            let (saved, _) = parse_fields(&xml).unwrap();
            assert_eq!(saved, edited);
            assert!(xml.contains("Prior sort"));
            if version == "3.0" {
                assert!(xml.contains("rustreader-credit-2"));
            }
        }
    }

    #[test]
    fn pdf_author_aliases_link_only_when_the_sources_agree() {
        let mut old = Metadata::default();
        old.values[AUTHOR] = "One, Inc.".into();
        old.creators.push(Credit {
            name: "One, Inc.".into(),
            role: String::new(),
        });
        let mut draft = old.clone();
        draft.creators[0].name = "Edited name".into();
        assert_eq!(
            draft.checked(&old, true).unwrap().values[AUTHOR],
            "Edited name"
        );
        old.values[AUTHOR] = "A separate statement".into();
        draft = old.clone();
        draft.values[AUTHOR] = "Other author".into();
        assert_eq!(draft.checked(&old, true).unwrap().creators, old.creators);
    }

    #[test]
    fn surname_first_keeps_name_particles_and_existing_sort_names() {
        let v = [
            "A Book",
            "Ursula K. Le Guin; Ludwig van Beethoven; Montell, Amanda; Cher",
            "2019",
            "",
            "",
        ]
        .map(str::to_string);
        assert_eq!(
            filename(&v, "epub", FilenameOrder::FamilyNameTitle).unwrap(),
            "Le Guin, Ursula K.; van Beethoven, Ludwig; Montell, Amanda; Cher - A Book (2019).epub"
        );
    }

    #[test]
    fn edition_filename_preserves_isbn_and_year_even_when_the_title_is_long() {
        let mut v = Values::default();
        v[TITLE] = "Wälder".repeat(90);
        v[YEAR] = "2024-03".into();
        v[ISBN] = "urn:isbn:978-0-306-40615-7".into();
        let name = filename_with_isbn(&v, "EPUB", FilenameOrder::Title, true).unwrap();
        assert!(name.ends_with(" (2024) [9780306406157].EPUB"));
        assert!(name.len() <= 245);
        v[ISBN] = "0-8044-2957-x".into();
        assert!(filename_with_isbn(&v, "pdf", FilenameOrder::Title, true)
            .unwrap()
            .ends_with("[080442957X].pdf"));
        v[ISBN] = "catalog:42".into();
        assert_eq!(
            filename_with_isbn(&v, "pdf", FilenameOrder::Title, true).unwrap(),
            filename(&v, "pdf", FilenameOrder::Title).unwrap()
        );
    }

    #[test]
    fn filename_order_uses_the_same_year_and_portable_filename_rules() {
        let v = ["A: Book", "J. Author", "2019-05", "", ""].map(str::to_string);
        assert_eq!(
            filename(&v, "pdf", FilenameOrder::TitleAuthor).unwrap(),
            "A_ Book - J. Author (2019).pdf"
        );
        assert_eq!(
            filename(&v, "epub", FilenameOrder::AuthorTitle).unwrap(),
            "J. Author - A_ Book (2019).epub"
        );
        assert_eq!(
            filename(&v, "epub", FilenameOrder::Title).unwrap(),
            "A_ Book (2019).epub"
        );
        let mut v = v;
        v[AUTHOR].clear();
        v[TITLE] = "Ü".repeat(165);
        let name = filename(&v, "epub", FilenameOrder::AuthorTitle).unwrap();
        assert!(name.len() <= 245 && name.ends_with(" (2019).epub"));
        v[TITLE] = "".into();
        assert!(filename(&v, "pdf", FilenameOrder::Title).is_err());
    }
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
