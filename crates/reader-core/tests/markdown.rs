use reader_core::markdown;
use std::{
    fs::{self, File},
    path::Path,
};

#[test]
fn renders_the_illustrated_document_and_keeps_locations() {
    let path =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/markdown/field-notes.md");
    let book = markdown::open(File::open(&path).unwrap(), &path).unwrap();
    let chapter = book.chapter(0).unwrap();
    assert_eq!(book.fields[0].1, "Harbour notes");
    assert!(chapter.text.ends_with('}'));
    assert_eq!(book.contents[1].fragment, chapter.links[0].fragment);
    assert!(chapter.text[chapter.anchors["watch-list"]..].starts_with("Watch list"));
    assert!(chapter
        .text
        .contains("1. Check the buoy.\n2. Record the weather."));
    assert!(chapter.text.contains("fn watch() {\n    record();\n}"));
    assert!(chapter
        .spans
        .iter()
        .any(|s| s.style.bold && &chapter.text[s.start..s.end] == "signal flag"));
    assert!(chapter
        .spans
        .iter()
        .any(|s| s.style.italic && &chapter.text[s.start..s.end] == "entrance"));
    assert_eq!(book.search_text(0).unwrap().as_ref(), chapter.text);
    assert_eq!(chapter.figures.len(), 2);
    for f in &chapter.figures {
        assert!(chapter.text[f.offset..].starts_with(&f.label));
        assert!(book
            .resources
            .image(&f.path)
            .unwrap()
            .starts_with(b"\x89PNG"));
    }
    let (_, bytes) = book
        .resources
        .original_image(&chapter.figures[1].path)
        .unwrap();
    let svg = String::from_utf8(bytes).unwrap();
    let xml = roxmltree::Document::parse(&svg).unwrap();
    let labels: Vec<_> = xml
        .descendants()
        .filter(|n| n.has_tag_name("text"))
        .flat_map(|n| {
            n.descendants()
                .filter(|n| n.is_text())
                .filter_map(|n| n.text())
        })
        .collect();
    assert!(
        labels.contains(&"Beacon") && labels.contains(&"Harbour"),
        "{labels:?}"
    );
}

#[test]
fn keeps_bad_diagrams_and_missing_images_readable() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("notes.MARKDOWN");
    fs::write(&path,"# Same\n# Same\n![outside](%2e%2e/secret.png) ![missing](images/lost.png) ![remote](https://example.test/a.png)\n\n```mermaid\nunknownKind\nA and B\n```\n\nAfterward.").unwrap();
    let book = markdown::from_file(File::open(&path).unwrap(), "notes", dir.path(), |name| {
        assert_eq!(name, "images/lost.png");
        None
    })
    .unwrap();
    let chapter = book.chapter(0).unwrap();
    assert!(markdown::is_markdown(&path));
    assert_ne!(book.contents[0].fragment, book.contents[1].fragment);
    assert!(chapter.figures.is_empty());
    assert!(chapter.text.contains("Image unavailable: outside"));
    assert!(chapter.text.contains("Mermaid diagram unavailable"));
    assert!(chapter.text.contains("A and B"));
    assert!(chapter.text.contains("Afterward."));
}

#[test]
fn renders_self_contained_sequence_and_image_offline() {
    use base64::Engine;
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("offline.md");
    let flag = include_bytes!("../../../tests/fixtures/markdown/art/Signal flag.svg");
    let encoded = base64::engine::general_purpose::STANDARD.encode(flag);
    fs::write(&path,format!("![Flag](data:image/svg+xml;base64,{encoded})\n\n```mermaid\nsequenceDiagram\nReader->>Archive: Open book\n```")).unwrap();
    let book = markdown::from_file(File::open(&path).unwrap(), "offline", dir.path(), |_| {
        panic!("Unexpected file read")
    })
    .unwrap();
    let chapter = book.chapter(0).unwrap();
    assert_eq!(chapter.figures.len(), 2);
    for figure in &chapter.figures {
        assert!(book
            .resources
            .image(&figure.path)
            .unwrap()
            .starts_with(b"\x89PNG"));
    }
    let (_, bytes) = book
        .resources
        .original_image(&chapter.figures[1].path)
        .unwrap();
    assert!(String::from_utf8(bytes).unwrap().contains("Open book"));
}
