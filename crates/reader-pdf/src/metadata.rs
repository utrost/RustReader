use crate::input::Input;
use otf_pdf_syntax::{File, Limits, Object, OpenOptions, Strictness};
use std::sync::{Arc, OnceLock};

type Fields = Vec<(String, String)>;

fn add(fields: &mut Fields, name: &str, value: &str) {
    let v = value.trim();
    if !v.is_empty()
        && !fields
            .iter()
            .any(|(k, s)| k.eq_ignore_ascii_case(name) && s == v)
    {
        fields.push((name.into(), v.into()));
    }
}

// PDF text strings can carry UTF-16, UTF-8 (PDF 2.0), or PDFDocEncoding.
pub(crate) fn text(bytes: &[u8]) -> String {
    if bytes.starts_with(&[0xfe, 0xff]) || bytes.starts_with(&[0xff, 0xfe]) {
        let little = bytes[0] == 0xff;
        let words = bytes[2..].as_chunks::<2>().0.iter().map(|&pair| {
            if little {
                u16::from_le_bytes(pair)
            } else {
                u16::from_be_bytes(pair)
            }
        });
        return char::decode_utf16(words)
            .map(|c| c.unwrap_or(char::REPLACEMENT_CHARACTER))
            .collect();
    }
    if let Some(utf8) = bytes.strip_prefix(&[0xef, 0xbb, 0xbf]) {
        return String::from_utf8_lossy(utf8).into_owned();
    }
    bytes
        .iter()
        .map(|&b| match b {
            0x18..=0x1f => "˘ˇˆ˙˝˛˚˜".chars().nth((b - 0x18) as usize).unwrap(),
            0x80..=0x9e => "•†‡…—–ƒ⁄‹›−‰„“”‘’‚™ﬁﬂŁŒŠŸŽıłœšž"
                .chars()
                .nth((b - 0x80) as usize)
                .unwrap(),
            0xa0 => '€',
            0x7f | 0x9f | 0xad => char::REPLACEMENT_CHARACTER,
            _ => char::from(b),
        })
        .collect()
}

fn info_value(object: &Object) -> Option<String> {
    match object {
        Object::String(s) => Some(text(&s.bytes)),
        Object::Name(n) => Some(String::from_utf8_lossy(n.as_bytes()).into_owned()),
        Object::Bool(b) => Some(b.to_string()),
        Object::Int(n) => Some(n.to_string()),
        Object::Real(n) => Some(n.to_string()),
        _ => None,
    }
}

pub struct MetadataReader {
    source: Arc<Input>,
    syntax: OnceLock<Option<File>>,
    repaired: OnceLock<Option<File>>,
}

impl MetadataReader {
    pub(crate) fn new(source: Arc<Input>) -> Self {
        Self {
            source,
            syntax: OnceLock::new(),
            repaired: OnceLock::new(),
        }
    }

    pub(crate) fn syntax(&self) -> Option<&File> {
        self.syntax
            .get_or_init(|| open(Arc::clone(&self.source), Strictness::Strict))
            .as_ref()
    }

    fn metadata_file(&self) -> Option<&File> {
        self.syntax().or_else(|| {
            self.repaired
                .get_or_init(|| open(Arc::clone(&self.source), Strictness::Lenient))
                .as_ref()
        })
    }

    /// Prepare the metadata index on the caller's worker thread. Subsequent metadata
    /// inspection and export reuse its resolved cross-reference chain.
    pub fn prepare(&self) -> bool {
        self.metadata_file().is_some()
    }

    pub(crate) fn record(&self) -> Result<reader_core::record::Record, String> {
        self.metadata_file()
            .map(crate::record::embedded)
            .ok_or_else(|| "Could not read the PDF cross-reference table".into())
    }

    pub fn read(&self, common: &[(String, String)]) -> Vec<(String, String)> {
        load(self.metadata_file(), common)
    }
}

fn open(source: Arc<Input>, strictness: Strictness) -> Option<File> {
    let options = OpenOptions {
        strictness,
        limits: Limits {
            max_decoded_size: 8 << 20,
            max_object_size: 8 << 20,
            ..Default::default()
        },
        ..Default::default()
    };
    File::open(source, options).ok()
}

pub(crate) fn load(file: Option<&File>, common: &[(String, String)]) -> Fields {
    let mut fields = common.to_vec();
    let Some(file) = file else { return fields };
    if let Some(header) = file.header() {
        add(&mut fields, "PDF version", &header.version.to_string());
    }
    add(
        &mut fields,
        "Encrypted",
        if file.security().is_some() {
            "yes"
        } else {
            "no"
        },
    );
    let record = crate::record::embedded(file);
    let catalog_fields = record.reader_fields();
    for o in record.occurrences {
        use reader_core::record::{Shape, Source, PDF};
        let label = match o.source {
            Source::Xmp { .. } if o.field.namespace.as_deref() == Some(PDF) => {
                format!("pdf:{}", o.field.local)
            }
            _ => o.field.local,
        };
        let value = match o.value {
            Shape::Text(s) | Shape::PdfName(s) | Shape::Xml(s) => s,
            Shape::Null => "null".into(),
            Shape::Seq(items) | Shape::Bag(items) | Shape::Alt(items) => items
                .into_iter()
                .map(|item| item.value)
                .collect::<Vec<_>>()
                .join(" · "),
            Shape::Integer(n) => n.to_string(),
            Shape::Real(n) => n.to_string(),
            Shape::Boolean(b) => b.to_string(),
            Shape::PdfObject(_) | Shape::Resource(_) => continue,
        };
        if value.is_empty() {
            fields.push((label, value));
        } else {
            add(&mut fields, &label, &value);
        }
    }
    for (id, label) in record
        .trailer_ids
        .iter()
        .zip(["Document ID", "Revision ID"])
    {
        add(&mut fields, label, id);
    }
    let Some(catalog) = file
        .trailer()
        .get(b"Root")
        .and_then(|o| file.resolve_dict(o))
    else {
        return fields;
    };
    if let Some(version) = catalog.get_name(b"Version") {
        fields.retain(|(k, _)| k != "PDF version");
        add(
            &mut fields,
            "PDF version",
            &String::from_utf8_lossy(version),
        );
    }
    if let Some(mark) = catalog.get(b"MarkInfo").and_then(|o| file.resolve_dict(o)) {
        if let Some(marked) = mark.get(b"Marked").and_then(Object::as_bool) {
            add(&mut fields, "Tagged", if marked { "yes" } else { "no" });
        }
    }
    if let Some(lang) = catalog
        .get(b"Lang")
        .and_then(|o| info_value(&file.resolve(o)))
    {
        add(&mut fields, "Language", &lang);
    }
    reader_core::record::combine_fields(catalog_fields, fields)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn decodes_pdf_strings_including_accented_and_supplementary_characters() {
        assert_eq!(text(&[0xfe, 0xff, 0xd8, 0x3c, 0xdf, 0x31]), "🌱");
        assert_eq!(text(&[b'G', 0xe4, b'r', b't', b'e', b'n', 0x84]), "Gärten—");
        assert_eq!(text(&[0x9e]), "ž");
    }
}

#[cfg(test)]
mod recovery_tests {
    use super::*;
    #[test]
    fn large_classic_cross_reference_tables_preserve_custom_info_and_xmp() {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../tests/fixtures/metadata-index.pdf");
        let reader = MetadataReader::new(Input::new(std::fs::File::open(path).unwrap()).unwrap());
        assert!(
            reader.syntax().is_some(),
            "A valid classic xref must open in strict mode"
        );
        let fields = reader.read(&[]);
        assert!(fields.contains(&("Shelf".into(), "Astronomy".into())));
        assert!(fields.contains(&("identifier".into(), "urn:rustreader:atlas".into())));
    }
}
