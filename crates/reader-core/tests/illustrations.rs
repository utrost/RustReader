use reader_core::Epub;
use std::path::Path;
#[test]
fn raster_cover_embedded_vector_and_image_spine_are_readable_offline() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/illustrated.epub");
    let book = Epub::open(&path).unwrap();
    let cover = book.chapter(0).unwrap();
    assert!(cover.image_only);
    assert_eq!(cover.figures[0].path, "Book/Images/apple.png");
    assert!(book
        .resources
        .image(&cover.figures[0].path)
        .unwrap()
        .starts_with(b"\x89PNG"));
    let mut zip = zip::ZipArchive::new(std::fs::File::open(&path).unwrap()).unwrap();
    let mut source = Vec::new();
    std::io::Read::read_to_end(
        &mut zip.by_name(&cover.figures[0].path).unwrap(),
        &mut source,
    )
    .unwrap();
    let (ext, bytes) = book
        .resources
        .original_image(&cover.figures[0].path)
        .unwrap();
    assert_eq!(ext, "png");
    assert_eq!(bytes, source);
    let orchard = book.chapter(1).unwrap();
    assert!(!orchard.image_only);
    let branch = book
        .contents
        .iter()
        .find(|e| e.label == "Der Zweig")
        .unwrap();
    assert_eq!((branch.chapter, branch.depth), (1, 1));
    assert!(orchard.text[orchard.anchors[&branch.fragment]..].starts_with("Ein Zweig"));
    let figure = &orchard.figures[0];
    assert_eq!(figure.label, "Apple diagram");
    assert!(orchard.text[figure.offset..].starts_with("Apple diagram"));
    assert!(book
        .resources
        .image(&figure.path)
        .unwrap()
        .starts_with(b"\x89PNG"));
    let diagram = book.chapter(2).unwrap();
    assert!(diagram.image_only);
    assert!(book
        .resources
        .image(&diagram.figures[0].path)
        .unwrap()
        .starts_with(b"\x89PNG"));
}
