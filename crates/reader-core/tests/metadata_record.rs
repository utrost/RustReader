use reader_core::{epub_record, record::Shape};
use std::io::Write;
use zip::{write::SimpleFileOptions, ZipWriter};

#[test]
fn packages_scope_ids_and_retain_invalid_json_and_unresolved_references() {
    let source = tempfile::tempfile().unwrap();
    let mut zip = ZipWriter::new(source);
    let mut member = |path: &str, xml: &str| {
        zip.start_file(path, SimpleFileOptions::default()).unwrap();
        zip.write_all(xml.as_bytes()).unwrap();
    };
    member(
        "META-INF/container.xml",
        r#"<container xmlns="urn:oasis:names:tc:opendocument:xmlns:container"><rootfiles><rootfile full-path="a.opf"/><rootfile full-path="b.opf"/></rootfiles></container>"#,
    );
    for (path, title) in [("a.opf", "One"), ("b.opf", "Two")] {
        member(
            path,
            &format!(
                r##"<package xmlns="http://www.idpf.org/2007/opf" xmlns:d="http://purl.org/dc/elements/1.1/" xmlns:x="urn:other" unique-identifier="bookid"><metadata>
        <meta property="file-as" refines="#later">Sort</meta>
        <meta name="ebooksorter:bibliography" content="bad json"/>
        <meta property="role" refines="#absent">aut</meta>
        <d:title id="later">{title}</d:title>
        <x:identifier>9780062868893</x:identifier><d:identifier id="bookid">uuid:unchanged</d:identifier>
        <meta property="calibre:user_metadata">null</meta>
        </metadata></package>"##
            ),
        );
    }
    let record = epub_record(zip.finish().unwrap(), false).unwrap();
    assert_eq!(record.packages.len(), 2);
    for (package, base) in record.packages.iter().zip([0, 7]) {
        assert_eq!(package.primary_identifier, Some(base + 5));
        assert_eq!(
            record.occurrences[base].target.as_ref().unwrap().occurrence,
            Some(base + 3)
        );
        let bad = &record.occurrences[base + 1];
        assert!(bad.error.is_some() && matches!(&bad.value,Shape::Text(s) if s=="bad json"));
        assert!(record.occurrences[base + 2]
            .error
            .as_ref()
            .unwrap()
            .contains("#absent"));
        assert_eq!(
            record.occurrences[base + 6].json,
            Some(serde_json::Value::Null)
        );
    }
    assert!(record.catalog.iter().all(|v| v.field != "isbn"));
}

#[test]
fn editable_isbn_cannot_replace_the_package_identifier() {
    use reader_core::editing::{read_epub, write_epub, ISBN, TITLE};
    let mut zip = ZipWriter::new(tempfile::tempfile().unwrap());
    for (name, data) in [
        (
            "META-INF/container.xml",
            r#"<container xmlns="urn:oasis:names:tc:opendocument:xmlns:container"><rootfiles><rootfile full-path="package.opf"/></rootfiles></container>"#,
        ),
        (
            "package.opf",
            r#"<package xmlns="http://www.idpf.org/2007/opf" xmlns:dc="http://purl.org/dc/elements/1.1/" unique-identifier="bookid"><metadata><dc:title>Original</dc:title><dc:identifier>isbn:9783843709743</dc:identifier><dc:identifier id="bookid">9783843709743</dc:identifier></metadata></package>"#,
        ),
    ] {
        zip.start_file(name, SimpleFileOptions::default()).unwrap();
        zip.write_all(data.as_bytes()).unwrap();
    }
    let file = zip.finish().unwrap();
    let old = read_epub(file.try_clone().unwrap()).unwrap();
    let mut edited = old.clone();
    edited.values[ISBN] = "9780062868893".into();
    let error = write_epub(
        file.try_clone().unwrap(),
        tempfile::tempfile().unwrap(),
        &old,
        &edited,
    )
    .unwrap_err();
    assert!(error.contains("primary identifier"));
    edited = old.clone();
    edited.values[TITLE] = "Revised".into();
    let mut out = tempfile::tempfile().unwrap();
    write_epub(file, &mut out, &old, &edited).unwrap();
    let rec = epub_record(out, false).unwrap();
    let target = rec.packages[0].primary_identifier.unwrap();
    assert!(matches!(&rec.occurrences[target].value,Shape::Text(s) if s=="9783843709743"));
}
