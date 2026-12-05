use reader_core::Epub;
use std::io::Write;

fn reference_book() -> Epub {
    let mut zip = zip::ZipWriter::new(tempfile::tempfile().unwrap());
    for (name, data) in [
        (
            "META-INF/container.xml",
            r#"<container><rootfile full-path="package.opf"/></container>"#,
        ),
        (
            "package.opf",
            r#"<package><manifest><item id="a" href="a.xhtml"/><item id="b" href="b.xhtml"/><item id="n" href="nav.xhtml" properties="nav"/></manifest><spine><itemref idref="a"/><itemref idref="b"/></spine></package>"#,
        ),
        (
            "nav.xhtml",
            r#"<html xmlns:epub="http://www.idpf.org/2007/ops"><nav epub:type="toc"><a href="a.xhtml#trees">Bäume</a><a href="b.xhtml">Ende</a></nav><nav epub:type="page-list"><a href="a.xhtml#v">v</a><a href="b.xhtml#vii">vii</a></nav></html>"#,
        ),
        (
            "a.xhtml",
            r#"<html><body><h1>Anfang</h1><p>Grüße 🥝</p><p id="trees"><span id="v"/>Birken<span role="doc-pagebreak" title="vi"/>wald</p></body></html>"#,
        ),
        (
            "b.xhtml",
            r#"<html><body><p><span role="doc-pagebreak" title="vi"/>Wiese</p><p id="vii">Ufer</p></body></html>"#,
        ),
    ] {
        zip.start_file(name, zip::write::SimpleFileOptions::default())
            .unwrap();
        zip.write_all(data.as_bytes()).unwrap();
    }
    Epub::from_file(zip.finish().unwrap()).unwrap()
}

#[test]
fn print_pages_subsections_and_reflowable_locations_follow_the_selected_text() {
    let book = reference_book();
    let chapter = book.chapter(0).unwrap();
    let birken = chapter.text.find("Birken").unwrap();
    assert_eq!(
        chapter.locations.location(0, 3, Some(1), 1),
        "Anfang · reader p. 1 in chapter · para. 1"
    );
    assert_eq!(
        chapter.locations.location(birken, birken + 6, Some(1), 3),
        "Bäume · p. v"
    );
    assert_eq!(
        chapter.locations.location(birken, birken + 7, Some(1), 3),
        "Bäume · pp. v–vi"
    );
    let last = book.chapter(1).unwrap();
    assert_eq!(last.locations.location(0, 1, None, 1), "Ende · p. vi");
    let ufer = last.text.find("Ufer").unwrap();
    assert_eq!(
        last.locations.location(ufer, ufer + 1, None, 2),
        "Ende · p. vii"
    );
}

#[test]
fn a_backward_selection_keeps_both_chapter_fragments_and_cites_the_printed_pages() {
    use reader_core::extraction::quote::{Endpoint, Offsets, Quotation};
    let book = reference_book();
    let left = book.chapter(0).unwrap().text;
    let right = book.chapter(1).unwrap().text;
    for units in [Offsets::Bytes, Offsets::Utf16] {
        let length = |s: &str| match units {
            Offsets::Bytes => s.len(),
            Offsets::Utf16 => s.encode_utf16().count(),
        };
        let endpoint = |chapter, text: &str, word: &str| {
            let at = text.find(word).unwrap();
            let start = length(&text[..at]);
            Endpoint {
                chapter,
                words: start..start + length(word),
            }
        };
        let quote = Quotation::between(
            &book,
            endpoint(1, &right, "Ufer"),
            endpoint(0, &left, "Birken"),
            units,
            |_| Ok(()),
        )
        .unwrap();
        assert_eq!(quote.text, "Birkenwald\n\nWiese\n\nUfer");
        assert!(
            quote.location.contains("p. v") && quote.location.ends_with("p. vii"),
            "{}",
            quote.location
        );
        assert_eq!(quote.fragments.len(), 2);
        assert_eq!(
            quote.fragments[0].offset,
            length(&left[..left.find("Birken").unwrap()])
        );
        assert_eq!(quote.fragments[1].quote.end, length(&quote.text));
    }
}
