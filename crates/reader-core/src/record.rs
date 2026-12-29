//! Source-preserving document metadata. Occurrence and collection indices are zero-based.
use roxmltree::Node;
use serde::Serialize;
use serde_json::Value;

pub const DC: &str = "http://purl.org/dc/elements/1.1/";
pub const OPF: &str = "http://www.idpf.org/2007/opf";
pub const RDF: &str = "http://www.w3.org/1999/02/22-rdf-syntax-ns#";
pub const XMP: &str = "http://ns.adobe.com/xap/1.0/";
pub const PDF: &str = "http://ns.adobe.com/pdf/1.3/";
pub(crate) const SORTER: &str = "urn:ebook-sorter:metadata:";

#[derive(Clone, Debug, Serialize)]
pub struct Name {
    pub namespace: Option<String>,
    pub local: String,
}
impl Name {
    pub fn new(namespace: Option<&str>, local: &str) -> Self {
        Self {
            namespace: namespace.map(str::to_owned),
            local: local.into(),
        }
    }
    pub fn element(n: Node) -> Self {
        Self::new(n.tag_name().namespace(), n.tag_name().name())
    }
}
#[derive(Clone, Debug, Serialize)]
pub struct Attribute {
    pub field: Name,
    pub value: String,
}
pub fn attributes(n: Node) -> Vec<Attribute> {
    n.attributes()
        .map(|a| Attribute {
            field: Name::new(a.namespace(), a.name()),
            value: a.value().into(),
        })
        .collect()
}
pub fn xml_text(n: Node) -> String {
    n.descendants()
        .filter(Node::is_text)
        .filter_map(|n| n.text())
        .collect()
}
#[derive(Clone, Debug, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Source {
    ComicInfo { member: String },
    Opf { member: String },
    Ncx { package: String, member: String },
    PdfInfo { object: String },
    Xmp { object: String, description: usize },
    EpubFrontMatter { package: String, member: String },
    PdfFrontMatter { page: usize },
}
#[derive(Clone, Debug, Serialize)]
pub struct Item {
    pub value: String,
    pub qualifiers: Vec<Attribute>,
}
#[derive(Clone, Debug, Serialize)]
#[serde(tag = "shape", content = "value", rename_all = "snake_case")]
pub enum Shape {
    Text(String),
    Null,
    Seq(Vec<Item>),
    Bag(Vec<Item>),
    Alt(Vec<Item>),
    Xml(String),
    Resource(Vec<Attribute>),
    PdfName(String),
    PdfObject(String),
    Boolean(bool),
    Integer(i64),
    Real(f64),
}
#[derive(Clone, Debug, Serialize)]
pub struct Target {
    pub id: String,
    pub field: Name,
    pub occurrence: Option<usize>,
}
#[derive(Clone, Debug, Serialize)]
pub struct Occurrence {
    pub source: Source,
    pub field: Name,
    pub value: Shape,
    pub attributes: Vec<Attribute>,
    /// Index of the containing element for hierarchical ComicInfo records.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub parent: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub key: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub xml: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub target: Option<Target>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub json: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}
impl Occurrence {
    pub fn new(source: Source, field: Name, value: Shape) -> Self {
        Self {
            source,
            field,
            value,
            attributes: vec![],
            parent: None,
            key: None,
            xml: None,
            target: None,
            json: None,
            error: None,
        }
    }
    pub fn element(source: Source, n: Node, value: Shape) -> Self {
        let mut o = Self::new(source, Name::element(n), value);
        o.attributes = attributes(n);
        o
    }
    pub(crate) fn attr(&self, ns: Option<&str>, key: &str) -> Option<&str> {
        self.attributes
            .iter()
            .find(|a| a.field.namespace.as_deref() == ns && a.field.local == key)
            .map(|a| a.value.as_str())
    }
}
/// A fingerprint and the metadata read through the same file descriptor.
#[derive(Serialize)]
pub struct Report {
    pub filename: String,
    pub size_bytes: u64,
    pub sha256: String,
    #[serde(flatten)]
    pub record: Record,
}

impl Report {
    pub fn read(
        mut file: std::fs::File,
        filename: String,
        extract: impl FnOnce(std::fs::File) -> crate::Result<Record>,
    ) -> crate::Result<Self> {
        use sha2::{Digest, Sha256};
        use std::io::Seek;
        file.rewind().map_err(|e| e.to_string())?;
        let mut digest = Sha256::new();
        let size_bytes = std::io::copy(&mut file, &mut digest).map_err(|e| e.to_string())?;
        file.rewind().map_err(|e| e.to_string())?;
        Ok(Self {
            filename,
            size_bytes,
            sha256: format!("{:x}", digest.finalize()),
            record: extract(file)?,
        })
    }
}
#[derive(Default, Debug, Serialize)]
pub struct Record {
    pub occurrences: Vec<Occurrence>,
    pub packages: Vec<Package>,
    pub physical_pages: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mimetype: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pdf_version: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub xmp_packet: Option<String>,
    pub trailer_ids: Vec<String>,
    pub diagnostics: Vec<String>,
    pub catalog: Vec<CatalogValue>,
    pub file_history: Vec<CatalogValue>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub apple_display_options: Option<String>,
}
#[derive(Debug, Serialize)]
pub struct Package {
    pub member: String,
    pub attributes: Vec<Attribute>,
    pub primary_identifier: Option<usize>,
    pub covers: Vec<Resource>,
    pub ncx: Option<Resource>,
}
#[derive(Debug, Serialize)]
pub struct Resource {
    pub attributes: Vec<Attribute>,
    pub via: String,
    pub id: String,
    pub href: Option<String>,
    pub member: Option<String>,
}
#[derive(Debug, Serialize)]
pub struct Evidence {
    pub occurrence: usize,
    pub item: Option<usize>,
}
#[derive(Debug, Serialize)]
pub struct CatalogValue {
    pub field: String,
    pub value: String,
    pub evidence: Vec<Evidence>,
}

impl Record {
    pub fn push(&mut self, mut o: Occurrence) -> usize {
        let is_json = match (o.field.namespace.as_deref(), o.field.local.as_str()) {
            (Some(OPF), "meta") => matches!(
                o.key.as_deref(),
                Some(
                    "ebooksorter:bibliography"
                        | "ebooksorter:display-labels"
                        | "ebooksorter:retired-labels"
                        | "calibre:user_metadata"
                        | "calibre:author_link_map"
                )
            ),
            (Some(SORTER), "bibliography" | "displayLabels") => true,
            _ => false,
        };
        if let (true, Shape::Text(s)) = (is_json, &o.value) {
            match serde_json::from_str(s) {
                Ok(v) => o.json = Some(v),
                Err(e) => o.error = Some(e.to_string()),
            }
        }
        let index = self.occurrences.len();
        self.occurrences.push(o);
        index
    }

    pub fn reader_fields(&self) -> crate::Fields {
        self.catalog
            .iter()
            .map(|v| {
                let label = match v.field.as_str() {
                    "printed_issue" => "Printed issue",
                    "cover_date_label" => "Cover date",
                    "cover_date_end" => "Cover date end",
                    "publication" => "Publication",
                    "genre" => "Genre",
                    "series_index" => "Series position",
                    "first_author_sort" => "First author sort",
                    "author_sort" => "Author sort",
                    "lc_classifications" => "LC classification",
                    "dewey_decimal_class" => "Dewey classification",
                    "dnb_subject_groups" => "DNB subject group",
                    other => other,
                };
                (label.into(), v.value.clone())
            })
            .collect()
    }
    pub fn normalize(&mut self) {
        (self.catalog, self.file_history) = crate::catalog::normalize(&self.occurrences);
        crate::front_matter::normalize(self);
    }
}
pub fn combine_fields(mut catalog: crate::Fields, raw: crate::Fields) -> crate::Fields {
    if catalog.is_empty() {
        return raw;
    }
    let has_author = catalog
        .iter()
        .any(|(key, _)| key == "creator" || key == "contributor");
    for (key, value) in raw {
        // Core bibliographic fields above already resolve mirrors, roles and
        // language alternatives. Preserve additional production and vendor fields.
        if matches!(
            key.as_str(),
            "creator" | "Author" | "author" | "contributor"
        ) && has_author
        {
            continue;
        }
        if key.eq_ignore_ascii_case("subject")
            || key.eq_ignore_ascii_case("title")
            || key.eq_ignore_ascii_case("description")
        {
            continue;
        }
        if !catalog
            .iter()
            .any(|(k, v)| k.eq_ignore_ascii_case(&key) && *v == value)
        {
            catalog.push((key, value))
        }
    }
    catalog
}
pub(crate) fn isbn(s: &str) -> Option<String> {
    let s = s.to_ascii_uppercase();
    let s = s
        .strip_prefix("URN:ISBN:")
        .or_else(|| s.strip_prefix("ISBN:"))
        .unwrap_or(&s);
    let digits: String = s
        .chars()
        .filter(|c| *c != '-' && !c.is_whitespace())
        .collect();
    (crate::citation::valid_isbn(&digits)
        && (digits.len() == 10 || digits.starts_with("978") || digits.starts_with("979")))
    .then_some(digits)
}
pub(crate) fn pdf_date(s: &str) -> Option<String> {
    let raw = s.strip_prefix("D:")?;
    let end = raw.bytes().take_while(u8::is_ascii_digit).count();
    let (digits, zone) = raw.split_at(end);
    if !matches!(end, 4 | 6 | 8 | 10 | 12 | 14) {
        return None;
    }
    let mut out = digits[..4].to_owned();
    for (pair, sep) in digits.as_bytes()[4..]
        .as_chunks::<2>()
        .0
        .iter()
        .zip(['-', '-', 'T', ':', ':'])
    {
        out.push(sep);
        out.push_str(std::str::from_utf8(pair).ok()?);
    }
    if zone == "Z" {
        out.push('Z')
    } else if !zone.is_empty() {
        let sign = zone.chars().next()?;
        if !matches!(sign, '+' | '-') {
            return None;
        }
        let offset = zone[1..].replace('\'', "");
        if !matches!(offset.len(), 2 | 4) || !offset.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        out.push(sign);
        out.push_str(&offset[..2]);
        out.push(':');
        out.push_str(offset.get(2..4).unwrap_or("00"));
    }
    Some(out)
}
