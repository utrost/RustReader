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
    let first = pdf.search_text(1).unwrap();
    assert!(first.contains("Nordlicht"));
    assert!(std::sync::Arc::ptr_eq(&first, &pdf.search_text(1).unwrap()));
    let [width, height] = pdf.page_size(0).unwrap();
    assert_eq!(width / height, 0.75);
    assert!(pdf.page_size(pdf.count).is_err());
    let boxes = pdf.match_bounds(1, "nordlicht", 0).unwrap();
    let [left, top, right, bottom] = boxes[0];
    assert!(
        (0.05..0.08).contains(&left) && (0.18..0.27).contains(&top),
        "{boxes:?}"
    );
    assert!(left < right && top < bottom);
    assert!(pdf.match_bounds(1, "nordlicht", 1).unwrap().is_empty());
    let image = pdf.render(0, 400).unwrap();
    assert_eq!((image.width, image.height), (300, 400));
    assert!(image.rgba.as_chunks::<4>().0.contains(&[255, 0, 0, 255]));
    let rotated = pdf.render(2, 600).unwrap();
    let first = pdf.match_bounds(2, "comet", 0).unwrap();
    let second = pdf.match_bounds(2, "comet", 1).unwrap();
    assert_ne!(first, second);
    for area in [first[0], second[0]] {
        let [left, top, right, bottom] = area;
        assert!(bottom - top > right - left, "{area:?}");
        let mut ink = 0;
        for y in (top * rotated.height as f32) as usize..(bottom * rotated.height as f32) as usize {
            for x in (left * rotated.width as f32) as usize..(right * rotated.width as f32) as usize
            {
                if rotated.rgba[(y * rotated.width + x) * 4] < 100 {
                    ink += 1;
                }
            }
        }
        assert!(
            ink > 30,
            "The selected occurrence must cover visible glyphs: {area:?}"
        );
    }
    assert!(pdf.text(3).is_err());
}

#[test]
#[ignore = "requires packaging/pdfium.py for this platform"]
fn many_gradient_fills_publish_one_preview_and_the_exact_full_size_raster() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let name = reader_pdf::desktop_library().unwrap();
    let library = root.join("target/release").join(name.file_name().unwrap());
    let book = Document::from_file(
        File::open(root.join("tests/fixtures/gradients.pdf")).unwrap(),
        &library,
    )
    .unwrap();
    let mut preview = None;
    let full = book
        .render_with_preview(0, 1024, |image| preview = Some(image))
        .unwrap();
    let first = preview.expect("complete gradient preview");
    assert_eq!((first.width, first.height), (512, 512));
    assert_ne!(
        &first.rgba[..4],
        &first.rgba[(first.width - 1) * 4..first.width * 4]
    );
    assert_eq!((full.width, full.height), (1024, 1024));
    assert!(full.rgba == book.render(0, 1024).unwrap().rgba);
}
