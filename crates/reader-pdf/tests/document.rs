use reader_pdf::Document;
use std::{fs::File, path::PathBuf};

#[test]
#[ignore = "requires packaging/pdfium.py for this platform"]
fn bundled_engine_reads_metadata_outline_text_and_color() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let library = root.join("target/release").join(if cfg!(windows) {
        "pdfium.dll"
    } else if cfg!(target_os = "macos") {
        "libpdfium.dylib"
    } else {
        "libpdfium.so"
    });
    let pdf = Document::from_file(
        File::open(root.join("tests/fixtures/atlas.pdf")).unwrap(),
        &library,
    )
    .unwrap();
    assert_eq!(pdf.count, 3);
    for field in [
        ("Shelf", "Astronomy"),
        ("identifier", "urn:rustreader:atlas"),
        ("language", "de · en"),
    ] {
        assert!(
            pdf.details().contains(&(field.0.into(), field.1.into())),
            "{:?}",
            pdf.details()
        );
    }
    assert!(pdf
        .fields
        .contains(&("Title".into(), "Atlas of the Night Sky".into())));
    assert_eq!(pdf.contents(), vec![(1, "Aurora chapter".into())]);
    assert!(pdf.text(1).unwrap().contains("Nordlicht"));
    let [width, height] = pdf.page_size(0).unwrap();
    assert_eq!(width / height, 0.75);
    assert!(pdf.page_size(pdf.count).is_err());
    let image = pdf.render(0, 400).unwrap();
    assert_eq!((image.width, image.height), (300, 400));
    assert!(image.rgba.chunks_exact(4).any(|p| p == [255, 0, 0, 255]));
    assert!(pdf.text(3).is_err());
}
