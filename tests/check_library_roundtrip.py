"""Round-trip a synthetic catalog through the RustReader editor and optionally Library."""
import argparse
import base64
import json
import os
from pathlib import Path
import re
import subprocess
import tempfile
import xml.etree.ElementTree as ET
import zipfile

from catalog_corpus import EDITIONS, FIXTURES, generate
from check_metadata_samples import DC, OPF, RDF, attrs, name, source, values

ROOT = Path(__file__).resolve().parents[1]
SORTER = "{urn:ebook-sorter:metadata:}"
LANG = "{http://www.w3.org/XML/1998/namespace}lang"
EXPECTED = json.loads((FIXTURES / "roundtrip.json").read_text(encoding="utf-8"))


def record(reader, path, title, publisher):
    report = json.loads(subprocess.check_output([reader, "--metadata-json", path]))
    assert not report["diagnostics"], report["diagnostics"]
    assert values(report, "title") == [title]
    assert values(report, "publisher") == [publisher]
    assert values(report, "creator") == EXPECTED["authors"]
    assert values(report, "subject") == [EXPECTED["subjects"][0]]
    isbn, = [v for v in report["catalog"] if v["field"] == "isbn"]
    assert isbn["value"] == EXPECTED["isbn"]
    assert len(isbn["evidence"]) == EXPECTED["isbnSources"][path.suffix[1:]]
    bibliography, = [o["json"] for o in report["occurrences"]
                     if o.get("key") == "ebooksorter:bibliography" or name(o["field"]) == SORTER + "bibliography"]
    assert bibliography["national_catalogs"]["dnb"] == EXPECTED["workReference"]
    if path.suffix == ".epub":
        fields = source(report, "opf")
        subjects = [o for o in fields if name(o["field"]) == DC + "subject"]
        assert [o["value"]["value"] for o in subjects] == EXPECTED["subjects"]
        assert attrs(subjects[1]["attributes"])[LANG] == "en"
        credits = []
        for i, o in enumerate(report["occurrences"]):
            if name(o["field"]) == DC + "contributor":
                role = attrs(o["attributes"]).get(OPF + "role")
                if role is None:
                    role, = [p["value"]["value"] for p in fields if p.get("key") == "role"
                             and p["target"]["occurrence"] == i]
                credits.append([o["value"]["value"], role])
        assert credits == EXPECTED["contributors"]
    else:
        info = {o["field"]["local"]: o["value"]["value"] for o in source(report, "pdf_info")}
        assert info["Title"] == title
        assert info["Author"] == EXPECTED["pdfInfoAuthor"]
        assert info["Keywords"] == EXPECTED["pdfInfoKeywords"]
        subjects, = [o["value"]["value"] for o in source(report, "xmp") if name(o["field"]) == DC + "subject"]
        assert [item["value"] for item in subjects] == EXPECTED["subjects"]
        assert attrs(subjects[1]["qualifiers"])[LANG] == "en"


def publication(path):
    if path.suffix == ".epub":
        with zipfile.ZipFile(path) as archive:
            xml = archive.read("Book/book.opf")
            content = {n: archive.read(n) for n in archive.namelist() if n != "Book/book.opf"}
    else:
        xml = subprocess.check_output(["pdfinfo", "-meta", path])
        content = subprocess.check_output(["pdftoppm", "-scale-to", "300", "-singlefile", path])
    return ET.fromstring(xml), content


def semantic_tree(node):
    # XML prefix choices and formatting whitespace can change on serialization.
    return (node.tag, sorted(node.attrib.items()), (node.text or "").strip(),
            [(semantic_tree(child), (child.tail or "").strip()) for child in node])


def compare(original, saved, from_library):
    wanted, pages = publication(original)
    actual, saved_pages = publication(saved)
    assert saved_pages == pages, f"{saved.name}: publication content changed"
    title = EXPECTED["readerTitle"]
    publisher = EXPECTED["libraryPublisher"] if from_library else EXPECTED["publisher"]
    if saved.suffix == ".epub":
        meta = wanted.find(OPF + "metadata")
        meta.find(DC + "title").text = title
        meta.find(DC + "publisher").text = publisher
        modified = OPF + "metadata/" + OPF + "meta[@property='dcterms:modified']"
        if wanted.find(modified) is not None:
            timestamp = actual.findtext(modified)
            assert timestamp and re.fullmatch(r"\d{4}-\d\d-\d\dT\d\d:\d\d:\d\dZ", timestamp)
            wanted.find(modified).text = timestamp
    else:
        def info(path):
            output = subprocess.check_output(["pdfinfo", "-custom", "-enc", "UTF-8", path],
                                             encoding="utf-8")
            return dict((key, value.strip()) for key, value in
                        (line.split(":", 1) for line in output.splitlines()))

        actual_info, expected_info = info(saved), {**info(original), "Title": title}
        assert actual_info == expected_info, (saved.name, actual_info, expected_info)
        wanted.find(".//" + DC + "title/" + RDF + "Alt/" + RDF + "li").text = title
        wanted.find(".//" + DC + "publisher/" + RDF + "Bag/" + RDF + "li").text = publisher
        bib = ".//" + SORTER + "bibliography"
        data = json.loads(wanted.findtext(bib))
        if from_library:
            data["provider_records"] = [EXPECTED["providerRecord"]]
        assert json.loads(actual.findtext(bib)) == data
        # The JSON comparison above covers the entire object including unknown fields.
        wanted.find(bib).text = actual.findtext(bib)
    assert semantic_tree(actual) == semantic_tree(wanted), f"{saved.name}: unrelated XML changed"


def library_writeback(container, directory):
    label = subprocess.check_output(
        ["docker", "inspect", "--format", '{{index .Config.Labels "library.disposable"}}', container], text=True
    ).strip()
    if label != "personal-lists":
        raise ValueError("Use a disposable Nextcloud created by Library's dev-lists-instance.sh")
    run = ["docker", "exec", "-i", "-u", "www-data", "-e", "LIBRARY_DISPOSABLE_FIXTURE=1", container]
    script = subprocess.check_output([*run, "mktemp", "/tmp/rustreader-roundtrip-XXXXXXXX.php"], text=True).strip()
    try:
        # Keep all publication bytes off the host filesystem of the Nextcloud installation.
        subprocess.run([*run, "sh", "-c", 'cat > "$1"', "sh", script],
                       input=Path(__file__).with_name("library_roundtrip.php").read_bytes(), check=True)
        books = {n: {stage: base64.b64encode((directory / stage / n).read_bytes()).decode("ascii")
                     for stage in ("original", "reader")} for n in EDITIONS}
        data = json.dumps({"expected": EXPECTED, "books": books}).encode()
        out = subprocess.check_output([*run, "php", script], input=data)
        saved = json.loads(out)
        assert set(saved) == set(EDITIONS)
        for n in EDITIONS:
            (directory / "library" / n).write_bytes(base64.b64decode(saved[n], validate=True))
    finally:
        subprocess.run([*run, "unlink", script], check=True)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("reader", type=Path, help="built desktop reader, with PDFium staged beside it")
    parser.add_argument("--container", help="disposable Nextcloud container with Library installed")
    parser.add_argument("--release", action="store_true", help="use the release build for the editor test")
    args = parser.parse_args()
    reader = args.reader.resolve()
    with tempfile.TemporaryDirectory() as work:
        directory = Path(work)
        generate(directory / "original")
        (directory / "reader").mkdir()
        (directory / "library").mkdir()
        profile = ["--release"] if args.release else []
        subprocess.run(["cargo", "test", "--locked", *profile, "--bin", "rustreader",
                        "metadata_editor::tests::edit_shared_catalog_editions", "--", "--exact", "--ignored"],
                       cwd=ROOT, env={**os.environ, "RUSTREADER_ROUNDTRIP_DIR": str(directory)}, check=True)
        for n in EDITIONS:
            original, edited = directory / "original" / n, directory / "reader" / n
            record(reader, original, EXPECTED["title"], EXPECTED["publisher"])
            record(reader, edited, EXPECTED["readerTitle"], EXPECTED["publisher"])
            compare(original, edited, False)
            print(f"{n}: RustReader title edit and occurrence preservation passed", flush=True)
        if args.container:
            library_writeback(args.container, directory)
            for n in EDITIONS:
                edited = directory / "library" / n
                record(reader, edited, EXPECTED["readerTitle"], EXPECTED["libraryPublisher"])
                compare(directory / "original" / n, edited, True)
                print(f"{n}: Library curated conflict, publisher write-back and RustReader reopen passed")


if __name__ == "__main__":
    main()
