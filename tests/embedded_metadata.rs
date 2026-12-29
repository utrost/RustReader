use reader_core::{comic::Comic, epub_record, Epub, Fields};
use std::{
    fs::File,
    path::{Path, PathBuf},
    process::Command,
};

fn fixture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/embedded")
        .join(name)
}

fn row(fields: &Fields, key: &str, value: &str) -> bool {
    fields.iter().any(|(k, v)| k == key && v == value)
}

#[test]
fn library_editions_expose_consistent_summary_and_all_titles() {
    for name in ["edition2.epub", "edition3.epub", "utf16.epub"] {
        let path = fixture(name);
        let book = Epub::open(&path).unwrap();
        for (key, value) in [
            ("Printed issue", "Nr. 064"),
            ("Publication", "Neue Zeitschrift"),
            ("Cover date", "März–April"),
            ("Cover date end", "2026-04-30"),
            ("Series position", "2.5"),
            ("Genre", "Botanik"),
            ("Genre", "Reise"),
            ("creator", "Müller, Eva"),
        ] {
            assert!(row(&book.fields, key, value), "{name}: {key} {value}");
        }
        let record = epub_record(File::open(path).unwrap(), false).unwrap();
        assert!(record.diagnostics.is_empty(), "{:?}", record.diagnostics);
        assert!(row(
            &record.embedded_fields(),
            "Book/book.opf · dc:title",
            "Über den Fluß"
        ));
    }
    let path = fixture("alternate.epub");
    let rows = epub_record(File::open(path).unwrap(), false)
        .unwrap()
        .embedded_fields();
    assert!(row(&rows, "Book/book.opf · dc:title", "Other title in OPF"));
}

#[test]
fn library_comic_details_and_cli_keep_utf16_credits_page_metadata_and_attributes() {
    for name in ["utf16.cbz", "utf16.cbr"] {
        let path = fixture(name);
        let comic = Comic::open(&path).unwrap();
        assert!(row(comic.details(), "Title", "Über den Fluß"));
        for role in [
            "Writer",
            "Penciller",
            "Inker",
            "Colorist",
            "Letterer",
            "CoverArtist",
        ] {
            assert!(row(comic.details(), role, &format!("{role} Person")));
        }
        let rows = comic.metadata_record().embedded_fields();
        assert!(rows.iter().any(|(k, v)| k.contains("Pages")
            && k.ends_with("Page · @Bookmark")
            && v == "Comic page marker"));
        assert!(row(
            &rows,
            "ComicInfo.xml · Extra · @attr",
            "Comic custom attribute"
        ));
        let output = Command::new(env!("CARGO_BIN_EXE_rustreader"))
            .arg("--metadata-json")
            .arg(path)
            .output()
            .unwrap();
        assert!(output.status.success());
        let record: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
        assert_eq!(record["filename"], name);
        assert!(
            record["occurrences"]
                .as_array()
                .unwrap()
                .iter()
                .any(|v| v["source"]["kind"] == "comic_info"
                    && v["value"]["value"] == "Über den Fluß")
        );
    }
}

#[test]
fn invalid_comic_metadata_is_visible_while_the_pages_remain_readable() {
    use std::io::Write;
    let file = tempfile::tempfile().unwrap();
    let mut zip = zip::ZipWriter::new(file);
    zip.start_file("1.png", zip::write::SimpleFileOptions::default())
        .unwrap();
    zip.write_all(b"page bytes").unwrap();
    zip.start_file("ComicInfo.xml", zip::write::SimpleFileOptions::default())
        .unwrap();
    zip.write_all(&[0xfe, 0xff, 0]).unwrap();
    let comic = Comic::from_zip(zip.finish().unwrap()).unwrap();
    assert_eq!(comic.page_bytes(0).unwrap(), b"page bytes");
    assert!(comic
        .details()
        .iter()
        .any(|(k, v)| k == "Metadata error" && v.contains("ComicInfo.xml")));
    assert!(!comic.metadata_record().diagnostics.is_empty());
}
