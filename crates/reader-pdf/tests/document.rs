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
    let chart = Document::from_file(
        File::open(root.join("tests/fixtures/region-layout.pdf")).unwrap(),
        &library,
    )
    .unwrap();
    // The stamped annotation overlaps the chart. The other column lies outside the selection.
    for (page, area) in [(0, [0.04, 0.12, 0.48, 0.91]), (1, [0.09, 0.04, 0.88, 0.48])] {
        let quote = chart.region_text(page, area).unwrap();
        assert!(
            quote.contains("Chart caption")
                && quote.contains("First column")
                && !quote.contains("Second column"),
            "{quote:?}"
        );
        for edge in [1024, 4096] {
            let crop = chart.region(page, area, edge).unwrap();
            let size =
                reader_core::extraction::crop::raster_size(chart.page_size(page).unwrap(), edge)
                    .unwrap();
            let [l, t, r, b] = reader_core::extraction::crop::pixels(area, size);
            assert_eq!(
                [crop.width, crop.height],
                [(r - l) as usize, (b - t) as usize]
            );
            assert!(
                crop.rgba.chunks_exact(4).any(|p| p == [255, 0, 255, 255]),
                "Missing annotation on page {page}"
            );
            assert!(
                crop.rgba
                    .chunks_exact(4)
                    .any(|p| p[0] < 10 && p[1] > 100 && p[2] < 80),
                "Missing chart on page {page}"
            );
        }
    }
    // The scan has a real text header and an image of the body on the same page.
    let hybrid = Document::from_file(
        File::open(root.join("tests/fixtures/hybrid-scan.pdf")).unwrap(),
        &library,
    )
    .unwrap();
    let layers = reader_core::ocr::Pages::default();
    let mut recognized=reader_core::ocr::Page::from_hocr(r#"<div class="ocr_page" title="bbox 0 0 100 100"><span class="ocrx_word" title="bbox 20 35 65 55">Garten</span></div>"#,"deu").unwrap();
    recognized.use_for_embedded = Some(true);
    layers.put(0, recognized);
    let embedded = hybrid.search_text(0).unwrap();
    assert_eq!(embedded.trim(), "Survey 01");
    assert_eq!(layers.text(0, embedded.clone()).as_ref(), "Garten");
    assert_eq!(
        hybrid
            .region_passage(0, [0., 0.2, 0.8, 0.8], &layers)
            .unwrap(),
        "Garten"
    );
    let selection = hybrid
        .select_spread((0, [0.25, 0.4]), (0, [0.55, 0.45]), &layers)
        .unwrap()
        .unwrap();
    assert_eq!(selection.first.text, "Garten");
    assert_eq!(selection.first.boxes.len(), 1);
    let mut passage = reader_core::extraction::Passage::default();
    hybrid
        .append_passage_page(&mut passage, 0, &layers)
        .unwrap();
    assert_eq!(passage.text, "Garten");
    layers.set_source(0, false).unwrap();
    assert_eq!(layers.text(0, embedded.clone()).as_ref(), embedded.as_ref());
    assert!(hybrid
        .region_passage(0, [0., 0.2, 0.8, 0.8], &layers)
        .unwrap()
        .trim()
        .is_empty());
    assert_eq!(pdf.count, 3);
    assert_eq!(pdf.resolve_page("2").unwrap(), 1);
    assert!(pdf.resolve_page("missing").is_err());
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
    let edge = |page, term| {
        let [l, t, r, b] = pdf.match_bounds(page, term, 0).unwrap()[0];
        [(l + r) * 0.5, (t + b) * 0.5]
    };
    let a = (0, edge(0, "night"));
    let b = (1, edge(1, "Nordlicht"));
    for (from, to) in [(a, b), (b, a)] {
        let selected = pdf
            .select_spread(from, to, &Default::default())
            .unwrap()
            .unwrap();
        assert_eq!(selected.first_page, 0);
        assert!(selected.first.text.contains("sky"));
        assert!(!selected.first.boxes.is_empty());
        assert!(!selected.second.unwrap().boxes.is_empty());
    }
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
    for (page, word, occurrence) in [(1, "Nordlicht", 0), (2, "comet", 1)] {
        let bounds = pdf.match_bounds(page, word, occurrence).unwrap()[0];
        let [l, t, r, b] = bounds;
        let region = [
            (l - 0.003).max(0.),
            (t - 0.003).max(0.),
            (r + 0.003).min(1.),
            (b + 0.003).min(1.),
        ];
        assert!(pdf
            .region_text(page, region)
            .unwrap()
            .to_lowercase()
            .contains(&word.to_lowercase()));
        let crop = pdf.region(page, region, 2048).unwrap();
        let full = pdf.render(page, 2048).unwrap();
        let (x, y) = (
            (region[0] * full.width as f32).floor() as usize,
            (region[1] * full.height as f32).floor() as usize,
        );
        for row in 0..crop.height {
            let start = 4 * ((row + y) * full.width + x);
            assert_eq!(
                crop.rgba[row * crop.width * 4..(row + 1) * crop.width * 4],
                full.rgba[start..start + crop.width * 4]
            );
        }
        assert!(crop.png().unwrap().starts_with(b"\x89PNG"));
        assert!(pdf.region(page, [0.9, 0.2, 0.1, 0.4], 2048).is_err());
        let (from, to) = if page == 1 {
            (
                [l + (r - l) * 0.02, (t + b) / 2.],
                [r - (r - l) * 0.02, (t + b) / 2.],
            )
        } else {
            (
                [(l + r) / 2., t + (b - t) * 0.02],
                [(l + r) / 2., b - (b - t) * 0.02],
            )
        };
        let selection = pdf.select(page, to, from).unwrap().unwrap();
        assert_eq!(
            selection.text.to_lowercase(),
            word.to_lowercase(),
            "{bounds:?}"
        );
        assert_eq!(selection.boxes, vec![bounds]);
        assert!(pdf.select(page, [0.99, 0.99], from).unwrap().is_none());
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

#[test]
#[ignore = "requires packaging/pdfium.py for this platform"]
fn printed_labels_and_local_links_follow_document_coordinates() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let name = reader_pdf::desktop_library().unwrap();
    let pdf = reader_pdf::Document::from_file(
        std::fs::File::open(root.join("tests/fixtures/references.pdf")).unwrap(),
        &root.join("target/release").join(name.file_name().unwrap()),
    )
    .unwrap();
    for (input, expected) in [
        ("i", 0),
        ("ii", 1),
        ("1", 2),
        (" 2 ", 3),
        ("A-1", 4),
        ("#1", 0),
        ("#6", 5),
        ("6", 5),
    ] {
        assert_eq!(pdf.resolve_page(input).unwrap(), expected);
    }
    for input in ["0", "#7", "iii", ""] {
        assert!(pdf.resolve_page(input).is_err());
    }
    for origin in [0, 2, 3] {
        let info = pdf.page_info(origin).unwrap();
        assert_eq!(info.links.len(), 1);
        let [l, t, r, b] = info.links[0];
        let dest = pdf
            .link_at(origin, [(l + r) / 2., (t + b) / 2.])
            .unwrap()
            .unwrap();
        if origin == 3 {
            assert_eq!(dest.page, 0);
            assert!(dest.point.is_none());
        } else {
            assert_eq!(dest.page, 2);
            let [x, y] = dest.point.unwrap();
            assert!(
                (x - 0.15).abs() < 0.002 && (y - 580. / 700.).abs() < 0.002,
                "{x} {y}"
            );
        }
    }
    assert!(pdf.link_at(0, [0.25, 0.31]).unwrap().is_none());
    assert_eq!(pdf.page_info(4).unwrap().label, "A-1");
}

#[test]
#[ignore = "requires packaging/pdfium.py for this platform"]
fn extracts_nested_pdf_images_at_source_dimensions() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let name = reader_pdf::desktop_library().unwrap();
    let pdf = Document::from_file(
        File::open(root.join("tests/fixtures/extraction.pdf")).unwrap(),
        &root.join("target/release").join(name.file_name().unwrap()),
    )
    .unwrap();
    assert_eq!(pdf.image_sizes(0).unwrap(), [[2, 1], [3, 2]]);
    for (i, (w, h)) in [(2, 1), (3, 2)].into_iter().enumerate() {
        let bytes = pdf.image_png(0, i).unwrap();
        let mut reader = png::Decoder::new(std::io::Cursor::new(bytes))
            .read_info()
            .unwrap();
        let mut decoded = vec![0; reader.output_buffer_size().unwrap()];
        let info = reader.next_frame(&mut decoded).unwrap();
        assert_eq!((info.width, info.height), (w, h));
        let channels = info.color_type.samples();
        if i == 0 {
            assert_eq!(&decoded[..3], &[255, 0, 0]);
            assert_eq!(&decoded[channels..channels + 3], &[0, 0, 255]);
        } else {
            assert_eq!(
                decoded
                    .chunks_exact(channels)
                    .map(|p| p[0])
                    .collect::<Vec<_>>(),
                [0, 31, 255, 255, 63, 0]
            );
        }
    }
    assert!(pdf.image_png(0, 2).is_err());
    let bytes = pdf.page_png(0).unwrap();
    let frame = png::Decoder::new(std::io::Cursor::new(bytes))
        .read_info()
        .unwrap();
    assert_eq!((frame.info().width, frame.info().height), (1536, 2048));
}

#[test]
#[ignore = "requires packaging/pdfium.py for this platform"]
fn search_offsets_highlight_the_chosen_pair_of_lines() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let name = reader_pdf::desktop_library().unwrap();
    let pdf = Document::from_file(
        File::open(root.join("tests/fixtures/search-lines.pdf")).unwrap(),
        &root.join("target/release").join(name.file_name().unwrap()),
    )
    .unwrap();
    let text = pdf.search_text(0).unwrap();
    assert!(text.contains("Sommer\u{ad}zeit"), "{text:?}");
    let starts: Vec<_> = text.match_indices("Winter").map(|(i, _)| i).collect();
    assert_eq!(starts.len(), 2, "{text:?}");
    let mut previous = 0.;
    for (i, digits) in starts.into_iter().zip(["12", "34"]) {
        let j = i + text[i..].find(digits).unwrap() + 2;
        assert!(text[i..j].contains('\n'), "{text:?}");
        let a = text[..i].encode_utf16().count();
        let b = a + text[i..j].encode_utf16().count();
        let boxes = pdf.text_range_bounds(0, a..b).unwrap();
        assert!(boxes.len() >= 2, "{boxes:?}");
        let word_boxes = pdf.text_range_bounds(0, a..a + 6).unwrap();
        let [l, t, r, b] = word_boxes[0];
        let point = [(l + r) * 0.5, (t + b) * 0.5];
        assert_eq!(pdf.select(0, point, point).unwrap().unwrap().text, "Winter");
        assert!(boxes[0][1] > previous);
        previous = boxes.last().unwrap()[1];
    }
}

#[test]
#[ignore = "requires packaging/pdfium.py for this platform"]
fn annotations_export_preserves_original_and_handles_rotated_pages() {
    use reader_pdf::annotations::{self, Annotation};
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let lib = root.join("target/release").join(if cfg!(windows) {
        "pdfium.dll"
    } else if cfg!(target_os = "macos") {
        "libpdfium.dylib"
    } else {
        "libpdfium.so"
    });
    let source = root.join("tests/fixtures/region-layout.pdf");
    let before = std::fs::read(&source).unwrap();
    let doc = Document::from_file(File::open(&source).unwrap(), &lib).unwrap();
    let notes = (0..2)
        .map(|page| {
            let boxes = doc.match_bounds(page, "Chart caption", 0).unwrap();
            assert!(!boxes.is_empty());
            Annotation {
                page,
                boxes,
                contents: format!("Figure on page {}", page + 1),
            }
        })
        .collect::<Vec<_>>();
    let mut output = tempfile::tempfile().unwrap();
    annotations::write(File::open(&source).unwrap(), &lib, &notes, &mut output).unwrap();
    let copy = Document::from_file(output, &lib).unwrap();
    for page in 0..2 {
        assert_eq!(doc.text(page).unwrap(), copy.text(page).unwrap());
        assert_eq!(doc.page_size(page).unwrap(), copy.page_size(page).unwrap());
        let old = doc.render(page, 600).unwrap();
        let new = copy.render(page, 600).unwrap();
        assert!(new.rgba.chunks_exact(4).any(|p| p == [255, 0, 255, 255]));
        assert_ne!(old.rgba, new.rgba);
    }
    assert_eq!(before, std::fs::read(source).unwrap());
}

#[test]
#[ignore = "requires packaging/pdfium.py for this platform"]
fn library_periodical_and_source_metadata_remain_discoverable() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let library = root.join("target/release").join(if cfg!(windows) {
        "pdfium.dll"
    } else if cfg!(target_os = "macos") {
        "libpdfium.dylib"
    } else {
        "libpdfium.so"
    });
    let open = |name| {
        Document::from_file(
            File::open(root.join("tests/fixtures/embedded").join(name)).unwrap(),
            &library,
        )
        .unwrap()
    };
    let edition = open("edition.pdf");
    for (field, value) in [
        ("Printed issue", "Nr. 064"),
        ("Publication", "Neue Zeitschrift"),
        ("Cover date", "März–April"),
        ("Cover date end", "2026-04-30"),
        ("Series position", "2.5"),
        ("Genre", "Reise"),
    ] {
        assert!(
            edition
                .details()
                .iter()
                .any(|(k, v)| k == field && v == value),
            "{field}: {value}"
        );
    }
    let qualified = open("qualified.pdf");
    let record = qualified.metadata_record(false).unwrap();
    let rows = record.embedded_fields();
    for (label, value) in [
        ("dc:title [2]", "Deutscher Titel"),
        ("xml:lang", "de"),
        ("decision", "Accepted by Ada"),
        ("Title", "Earlier Info title"),
        ("CustomReview", "Keep this value"),
    ] {
        assert!(
            rows.iter()
                .any(|(k, v)| k.ends_with(label) && v.contains(value)),
            "{label}: {rows:?}"
        );
    }
}
