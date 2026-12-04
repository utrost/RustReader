use reader_core::Epub;
use std::io::Write;

#[test]
fn print_pages_subsections_and_reflowable_locations_follow_the_selected_text() {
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
    let book = Epub::from_file(zip.finish().unwrap()).unwrap();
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
