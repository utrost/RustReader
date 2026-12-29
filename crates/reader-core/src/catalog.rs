//! Reader-facing values are derived from immutable, source-ordered occurrences.
use crate::record::*;
use serde_json::Value;
use std::collections::{HashMap, HashSet};

const CALIBRE: &str = "http://calibre-ebook.com/xmp-namespace";
const SERIES_INDEX: &str = "http://calibre-ebook.com/xmp-namespace-series-index";
const SCHEME: &str = "http://ns.adobe.com/xmp/Identifier/qual/1.0/";
const XML: &str = "http://www.w3.org/XML/1998/namespace";

fn text(o: &Occurrence) -> Option<&str> {
    if let Shape::Text(s) = &o.value {
        Some(s.trim()).filter(|s| !s.is_empty())
    } else {
        None
    }
}
fn scope(o: &Occurrence) -> &str {
    match &o.source {
        Source::Opf { member } => member,
        _ => "",
    }
}
fn items(o: &Occurrence) -> Vec<(&str, Option<usize>, &[Attribute])> {
    match &o.value {
        Shape::Text(s) => vec![(s, None, &[])],
        Shape::Seq(v) | Shape::Bag(v) | Shape::Alt(v) => v
            .iter()
            .enumerate()
            .map(|(i, item)| (item.value.as_str(), Some(i), item.qualifiers.as_slice()))
            .collect(),
        _ => Vec::new(),
    }
}
fn attr<'a>(attrs: &'a [Attribute], ns: &str, name: &str) -> Option<&'a str> {
    attrs
        .iter()
        .find(|a| a.field.namespace.as_deref() == Some(ns) && a.field.local == name)
        .map(|a| a.value.as_str())
}
fn add(values: &mut Vec<CatalogValue>, key: &str, value: &str, index: usize, item: Option<usize>) {
    let value = value.trim();
    if value.is_empty() {
        return;
    }
    let evidence = Evidence {
        occurrence: index,
        item,
    };
    if let Some(v) = values
        .iter_mut()
        .find(|v| v.field == key && v.value == value)
    {
        if !v
            .evidence
            .iter()
            .any(|e| e.occurrence == index && e.item == item)
        {
            v.evidence.push(evidence)
        }
    } else {
        values.push(CatalogValue {
            field: key.into(),
            value: value.into(),
            evidence: vec![evidence],
        })
    }
}

#[derive(Default)]
struct Labels {
    subjects: HashSet<String>,
    keywords: HashSet<String>,
    retired: HashSet<String>,
    explicit: bool,
    legacy: HashSet<String>,
}
fn strings(value: Option<&Value>) -> impl Iterator<Item = &str> {
    value
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
}
fn filing(d: &str) -> impl Iterator<Item = &str> {
    d.split('|').map(str::trim).filter(|s| {
        let (whole, frac) = s.split_once('.').unwrap_or((s, ""));
        whole.len() == 3
            && whole.bytes().all(|b| b.is_ascii_digit())
            && frac.bytes().all(|b| b.is_ascii_digit())
            && !s.ends_with('.')
    })
}
fn bibliography(o: &Occurrence) -> bool {
    o.key.as_deref() == Some("ebooksorter:bibliography")
        || (o.field.namespace.as_deref() == Some(SORTER) && o.field.local == "bibliography")
}
impl Labels {
    fn read(&mut self, o: &Occurrence, v: &Value) {
        let key = o.key.as_deref().unwrap_or(&o.field.local);
        match key {
            "ebooksorter:display-labels" if v.is_array() => {
                self.explicit = true;
                self.subjects.extend(strings(Some(v)).map(str::to_owned));
            }
            "ebooksorter:retired-labels" => {
                self.retired.extend(strings(Some(v)).map(str::to_owned))
            }
            "displayLabels" if o.field.namespace.as_deref() == Some(SORTER) && v.is_object() => {
                self.explicit = true;
                for (field, set) in [
                    ("subjects", &mut self.subjects),
                    ("keywords", &mut self.keywords),
                    ("retired", &mut self.retired),
                ] {
                    set.extend(strings(v.get(field)).map(str::to_owned));
                }
            }
            _ if bibliography(o) => {
                for (field, prefix) in [
                    ("lc_classifications", "LCC"),
                    ("dnb_subject_groups", "DNB Sachgruppe"),
                ] {
                    self.legacy
                        .extend(strings(v.get(field)).map(|s| format!("{prefix} {s}")));
                }
                for code in strings(v.get("dewey_decimal_class"))
                    .chain(strings(v.get("dewey_number")))
                    .flat_map(filing)
                {
                    self.legacy.insert(format!("Dewey {code}"));
                }
            }
            _ => (),
        }
    }
    fn owned(&self, tag: &str, keywords: bool) -> bool {
        self.retired.contains(tag)
            || if self.explicit {
                if keywords {
                    self.keywords.contains(tag)
                } else {
                    self.subjects.contains(tag)
                }
            } else {
                self.legacy.contains(tag)
            }
    }
}

fn identifier(value: &str, scheme: Option<&str>) -> (String, String) {
    let s = value.trim();
    let mut typed = scheme.unwrap_or("").to_ascii_lowercase();
    let mut body = s;
    if let Some((prefix, rest)) = s.split_once(':') {
        let prefix = prefix.to_ascii_lowercase();
        if prefix == "urn" {
            if let Some((kind, rest)) = rest.split_once(':') {
                if typed.is_empty() {
                    typed = kind.to_ascii_lowercase()
                };
                body = rest
            }
        } else if prefix == typed
            || matches!(
                prefix.as_str(),
                "isbn" | "doi" | "lccn" | "dnb" | "dnb-idn" | "oclc-worldcat" | "oclc-owi"
            )
        {
            if typed.is_empty() {
                typed = prefix
            };
            body = rest;
        }
    }
    if typed.is_empty() || typed == "isbn" {
        if let Some(id) = isbn(body) {
            return ("isbn".into(), id);
        }
    }
    let lower = body.to_ascii_lowercase();
    let doi = [
        "https://doi.org/",
        "http://doi.org/",
        "http://dx.doi.org/",
        "https://dx.doi.org/",
    ]
    .iter()
    .find_map(|p| lower.strip_prefix(p))
    .unwrap_or(&lower);
    if (typed.is_empty() || typed == "doi")
        && doi
            .strip_prefix("10.")
            .and_then(|s| s.split_once('/'))
            .is_some_and(|(reg, suffix)| {
                (4..=9).contains(&reg.len())
                    && reg.bytes().all(|b| b.is_ascii_digit())
                    && !suffix.is_empty()
                    && !suffix.chars().any(char::is_whitespace)
            })
    {
        return ("doi".into(), doi.into());
    }
    let field = match typed.as_str() {
        "dnb" | "dnb-idn" => "dnb",
        "lccn" if ["n", "sh", "sj", "sp"].iter().any(|p| lower.starts_with(p)) => "lc_authorities",
        "lccn" => "lccn",
        "oclc-worldcat" | "oclc-owi"
            if !body.is_empty() && body.bytes().all(|b| b.is_ascii_digit()) =>
        {
            &typed
        }
        _ => return ("identifier".into(), s.into()),
    };
    (field.into(), body.into())
}

pub(super) fn normalize(entries: &[Occurrence]) -> (Vec<CatalogValue>, Vec<CatalogValue>) {
    let mut catalog = Vec::new();
    let mut history = Vec::new();
    let mut refinements = HashMap::<(usize, &str), Vec<&str>>::new();
    let mut labels = HashMap::<&str, Labels>::new();
    for o in entries {
        if let (Some(target), Some(key), Some(s)) = (
            o.target.as_ref().and_then(|t| t.occurrence),
            o.key.as_deref(),
            text(o),
        ) {
            refinements.entry((target, key)).or_default().push(s);
        }
        if let Some(v) = &o.json {
            labels.entry(scope(o)).or_default().read(o, v);
        }
    }
    let refined = |i, key| refinements.get(&(i, key)).and_then(|v| v.first()).copied();
    let mut titles = HashMap::new();
    let mut xmp = HashSet::new();
    let mut subjects = Vec::new();
    for (i, o) in entries
        .iter()
        .enumerate()
        .filter(|(_, o)| o.field.namespace.as_deref() == Some(DC))
    {
        if matches!(o.source, Source::Opf { .. }) && o.field.local == "title" && text(o).is_some() {
            let rank = match refined(i, "title-type") {
                Some("main") => 0,
                None => 1,
                _ => continue,
            };
            let best = titles.entry(scope(o)).or_insert((rank, i));
            if rank < best.0 {
                *best = (rank, i)
            }
        }
        if matches!(o.source, Source::Xmp { .. }) {
            for (s, _, _) in items(o) {
                if !s.trim().is_empty() {
                    xmp.insert(o.field.local.as_str());
                    if o.field.local == "subject" {
                        subjects.push(s.trim())
                    }
                }
            }
        }
    }
    subjects.sort_by_key(|s| std::cmp::Reverse(s.len()));
    for (i, o) in entries.iter().enumerate() {
        let ns = o.field.namespace.as_deref();
        let local = o.field.local.as_str();
        let key = o.key.as_deref().unwrap_or("");
        let target = o.target.as_ref().and_then(|t| t.occurrence);
        let mut insert = |field: &str, s: &str, item| add(&mut catalog, field, s, i, item);
        if bibliography(o) {
            if let Some(v) = &o.json {
                for field in [
                    "series",
                    "genre",
                    "series_index",
                    "subtitle",
                    "author_sort",
                    "first_author_sort",
                    "lc_classifications",
                    "dewey_decimal_class",
                    "dewey_number",
                    "dnb_subject_groups",
                    "lc_authorities",
                    "lccn",
                    "worldcat_records",
                    "worldcat_works",
                ] {
                    let Some(value) = v.get(field) else { continue };
                    let list = match value {
                        Value::Array(a) => a.as_slice(),
                        other => std::slice::from_ref(other),
                    };
                    for child in list {
                        if let Some(s) = child.as_str() {
                            if matches!(field, "dewey_number" | "dewey_decimal_class") {
                                for code in filing(s) {
                                    insert("dewey_decimal_class", code, None)
                                }
                            } else {
                                // Unscoped catalog numbers are context, not edition identifiers.
                                insert(
                                    if field == "lccn" {
                                        "catalog_lccn"
                                    } else {
                                        field
                                    },
                                    s,
                                    None,
                                )
                            }
                        } else if field == "series_index" && child.is_number() {
                            insert(field, &child.to_string(), None)
                        }
                    }
                }
            }
            continue;
        }
        if let Shape::Resource(props) = &o.value {
            if ns == Some(CALIBRE) && local == "series" {
                if let Some(name) = attr(props, RDF, "value") {
                    insert("series", name, None);
                    if let Some(position) = attr(props, SERIES_INDEX, "series_index") {
                        insert("series_index", position, None)
                    }
                }
            }
            continue;
        }
        let field = match (&o.source, ns, local) {
            (Source::Opf { .. }, Some(DC), "title") => {
                if refined(i, "title-type") == Some("subtitle") {
                    "subtitle"
                } else if titles.get(scope(o)).is_some_and(|(_, idx)| *idx == i) {
                    "title"
                } else {
                    continue;
                }
            }
            (Source::Opf { .. }, Some(DC), "creator" | "contributor") => {
                let role = o.attr(Some(OPF), "role").or_else(|| refined(i, "role"));
                let author = role.map_or(local == "creator", |r| {
                    matches!(r, "aut" | "author")
                        || refinements
                            .get(&(i, "role"))
                            .is_some_and(|v| v.contains(&"aut") || v.contains(&"author"))
                });
                if author {
                    if let Some(s) = o.attr(Some(OPF), "file-as") {
                        insert("author_sort", s, None)
                    };
                    "creator"
                } else {
                    "contributor"
                }
            }
            (Source::Opf { .. }, Some(DC), "date") => {
                match o.attr(Some(OPF), "event").unwrap_or("") {
                    "modification" => "modified",
                    "" | "publication" | "published" => "date",
                    _ => continue,
                }
            }
            (Source::Opf { .. }, Some(OPF), "meta") => match (key, target) {
                ("calibre:series", None) => "series",
                ("calibre:series_index" | "library:collectionPosition", None) => "series_index",
                ("calibre:subtitle", None) => "subtitle",
                ("prism:publicationName", None) => "publication",
                ("prism:number", None) => "printed_issue",
                ("library:coverDateLabel", None) => "cover_date_label",
                ("library:coverDateEnd", None) => "cover_date_end",
                ("belongs-to-collection", None)
                    if refined(i, "collection-type") == Some("series") =>
                {
                    "series"
                }
                ("group-position", Some(t))
                    if entries[t].key.as_deref() == Some("belongs-to-collection")
                        && refined(t, "collection-type") == Some("series") =>
                {
                    "series_index"
                }
                ("file-as", Some(t))
                    if entries[t].field.namespace.as_deref() == Some(DC)
                        && entries[t].field.local == "creator" =>
                {
                    "author_sort"
                }
                ("dcterms:modified", None) if o.attr(None, "refines").is_none() => "modified",
                _ => continue,
            },
            (Source::PdfInfo { .. }, None, name) => match name {
                "Title" if !xmp.contains("title") => "title",
                "Author" if !xmp.contains("creator") => "creator",
                "Subject" if !xmp.contains("description") => "description",
                "Keywords" => "keywords",
                "EBX_PUBLISHER" => "publisher",
                "CreationDate" => "created",
                "ModDate" => "modified",
                "Creator" => "creator_tool",
                "Producer" => "producer",
                _ => continue,
            },
            (_, Some(XMP), name) => match name {
                "CreateDate" => "created",
                "ModifyDate" => "modified",
                "MetadataDate" => "metadata_date",
                "CreatorTool" => "creator_tool",
                "Identifier" => "identifier",
                _ => continue,
            },
            (_, Some(CALIBRE), "author_sort") => "author_sort",
            (_, Some("http://purl.org/dc/terms/"), "issued") => "date",
            (_, Some(PDF), "Producer") => "producer",
            (_, Some(PDF), "Keywords") => "keywords",
            (_, Some("http://ns.adobe.com/pdfx/1.3/"), "EBX_PUBLISHER") => "publisher",
            (
                _,
                Some(
                    "http://ns.adobe.com/pdfx/1.3/"
                    | "http://prismstandard.org/namespaces/basic/2.0/",
                ),
                name,
            ) if name.eq_ignore_ascii_case("isbn") || name.eq_ignore_ascii_case("doi") => {
                "identifier"
            }
            (_, Some("http://prismstandard.org/namespaces/basic/2.0/"), "publicationName") => {
                "publication"
            }
            (_, Some("http://prismstandard.org/namespaces/basic/2.0/"), "number") => {
                "printed_issue"
            }
            (_, Some("https://github.com/utrost/Library/ns/metadata/1/"), field) => match field {
                "collectionPosition" => "series_index",
                "coverDateLabel" => "cover_date_label",
                "coverDateEnd" => "cover_date_end",
                "subtitle" => "subtitle",
                _ => continue,
            },
            (_, Some(DC), name) => name,
            _ => continue,
        };
        let values = items(o);
        let alternative = if matches!(field, "title" | "description")
            && matches!(o.value, Shape::Alt(_))
        {
            values
                .iter()
                .find(|(s, _, a)| !s.trim().is_empty() && attr(a, XML, "lang") == Some("x-default"))
                .or_else(|| values.iter().find(|(s, _, _)| !s.trim().is_empty()))
                .and_then(|v| v.1)
        } else {
            None
        };
        for (s, item, attrs) in values {
            if alternative.is_some() && item != alternative {
                continue;
            }
            if matches!(field, "modified" | "created" | "metadata_date") {
                let date = if matches!(o.source, Source::PdfInfo { .. }) {
                    pdf_date(s)
                } else {
                    None
                };
                add(&mut history, field, date.as_deref().unwrap_or(s), i, item);
            } else if field == "identifier" {
                let scheme = attr(attrs, SCHEME, "Scheme")
                    .or_else(|| {
                        if local.eq_ignore_ascii_case("isbn") || local.eq_ignore_ascii_case("doi") {
                            Some(local)
                        } else {
                            None
                        }
                    })
                    .or_else(|| o.attr(Some(OPF), "scheme"))
                    .or_else(|| o.attr(None, "scheme"))
                    .or_else(|| match refined(i, "identifier-type") {
                        Some("02" | "15") => Some("isbn"),
                        Some("06") => Some("doi"),
                        _ => None,
                    });
                let (kind, id) = identifier(s, scheme);
                insert(&kind, &id, item)
            } else if field == "subject" {
                if !labels
                    .get(scope(o))
                    .is_some_and(|l| l.owned(s.trim(), false))
                {
                    insert(field, s, item)
                }
            } else if field == "keywords" && matches!(o.source, Source::PdfInfo { .. }) {
                insert(field, s, item);
                for tag in keyword_tags(s, &subjects) {
                    if !labels.get(scope(o)).is_some_and(|l| l.owned(tag, true)) {
                        insert("subject", tag, item)
                    }
                }
            } else {
                insert(field, s, item)
            }
        }
    }
    (catalog, history)
}

// Match known XMP subjects before splitting the mirrored Info string. A
// literal subject can itself contain a comma.
fn keyword_tags<'a>(raw: &'a str, subjects: &[&str]) -> Vec<&'a str> {
    let sep = if raw.contains(';') { ';' } else { ',' };
    let mut tail = raw.trim();
    let mut result = Vec::new();
    while !tail.is_empty() {
        let len = subjects
            .iter()
            .find(|s| {
                tail.strip_prefix(**s)
                    .is_some_and(|r| r.trim_start().starts_with(sep) || r.is_empty())
            })
            .map(|s| s.len())
            .unwrap_or_else(|| tail.find(sep).unwrap_or(tail.len()));
        let (tag, rest) = tail.split_at(len);
        if !tag.trim().is_empty() {
            result.push(tag.trim())
        }
        tail = rest
            .trim_start()
            .strip_prefix(sep)
            .unwrap_or("")
            .trim_start();
    }
    result
}
