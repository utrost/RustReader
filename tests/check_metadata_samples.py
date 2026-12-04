"""Check the four private acceptance copies. Requires Python 3 and Poppler pdfinfo."""
import argparse
import hashlib
import json
import re
import subprocess
import xml.etree.ElementTree as ET
import zipfile
from pathlib import Path

OPF = "{http://www.idpf.org/2007/opf}"
DC = "{http://purl.org/dc/elements/1.1/}"
RDF = "{http://www.w3.org/1999/02/22-rdf-syntax-ns#}"
NCX = "{http://www.daisy.org/z3986/2005/ncx/}"
HASHES = {
    "8c968ca4a57bc713a6e17dd980f3fa28058a784a8aafd5404c3f803aacc82672": "Fletcher",
    "ceb4ff7b0d282a3025faf34e5dbda59b32f0e8545309bdf49b0e54bc630dbcff": "Montell",
    "c3a1fc5cbf4279241dbdd381144b97cb73c05838c4aba7749f3e9a2af41409f9": "Morphome",
    "9eeb8cad074da4ea94357a6c5d21305707433413b9e489e2af556c44e92c5168": "Babel",
}


def name(field):
    ns = field["namespace"]
    return ("{" + ns + "}" if ns else "") + field["local"]


def attrs(items):
    return {name(a["field"]): a["value"] for a in items}


def source(report, kind):
    return [o for o in report["occurrences"] if o["source"]["kind"] == kind]


def values(report, key):
    return [v["value"] for v in report["catalog"] if v["field"] == key]


def check_epub(path, report, book):
    montell = book == "Montell"
    package, = report["packages"]
    with zipfile.ZipFile(path) as archive:
        assert archive.read("mimetype").decode() == report["mimetype"] == "application/epub+zip"
        opf = ET.fromstring(archive.read(package["member"]))
        assert attrs(package["attributes"]) == opf.attrib
        fields = source(report, "opf")
        assert len(fields) == (31 if montell else 25)
        for node, o in zip(opf.find(OPF+"metadata"), fields, strict=True):
            assert name(o["field"]) == node.tag and attrs(o["attributes"]) == node.attrib
            expected = node.get("content") if node.get("name") is not None else "".join(node.itertext())
            assert o["value"] == {"shape": "text", "value": expected}
            key = node.get("name", node.get("property"))
            assert o.get("key") == key
            if key in ("calibre:user_metadata", "calibre:author_link_map", "ebooksorter:bibliography"):
                assert o["json"] == json.loads(expected)
            if node.get("refines"):
                target = report["occurrences"][o["target"]["occurrence"]]
                assert "#" + attrs(target["attributes"])["id"] == node.get("refines")
        primary = report["occurrences"][package["primary_identifier"]]
        assert name(primary["field"]) == DC+"identifier" and attrs(primary["attributes"])["id"] == "bookid"
        covers = package["covers"]
        assert len(covers) == (2 if montell else 1)
        for cover in covers:
            manifest = opf.find(OPF+"manifest")
            item = next(n for n in manifest if n.get("id") == cover["id"])
            assert item.attrib == attrs(cover["attributes"])
            assert cover["member"] in archive.namelist()
        ncx = ET.fromstring(archive.read(package["ncx"]["member"]))
        nav = {o["key"]:o["value"]["value"] for o in source(report,"ncx")}
        assert nav.pop("docTitle") == ncx.findtext(NCX+"docTitle/"+NCX+"text")
        assert nav.pop("docAuthor") == ncx.findtext(NCX+"docAuthor/"+NCX+"text")
        assert nav == {n.get("name"):n.get("content") for n in ncx.find(NCX+"head")}
        if not montell:
            assert report["apple_display_options"] == archive.read("META-INF/com.apple.ibooks.display-options.xml").decode()
    if montell:
        assert len([o for o in fields if name(o["field"]) == DC+"identifier"]) == 5
        isbn, = [v for v in report["catalog"] if v["field"] == "isbn"]
        assert isbn["value"] == "9780062868893" and len(isbn["evidence"]) == 3
        assert [o["value"]["value"] for o in fields if o.get("key")=="role"] == ["bkp","aut"]
    else:
        assert len(values(report, "subject")) == 12 and values(report,"language") == ["de"]


def check_pdf(path, report, book):
    babel = book == "Babel"
    assert report["physical_pages"] == (281 if babel else 389)
    assert report["pdf_version"] == "1.6"
    info = source(report,"pdf_info")
    assert len(info) == (9 if babel else 7)
    assert {o["source"]["object"] for o in info} == {"866 0 R" if babel else "5389 0 R"}
    info_values = {name(o["field"]):o["value"] for o in info}
    raw = subprocess.check_output(["pdfinfo","-custom","-rawdates","-enc","UTF-8",path]).decode()
    for key, value in info_values.items():
        if key == "Trapped":
            assert value == {"shape":"null"}
        else:
            assert value["shape"] == "text"
            assert re.search("^"+re.escape(key)+r":[ \t]*"+re.escape(value["value"])+"$", raw, re.M), key

    packet = subprocess.check_output(["pdfinfo","-meta",path])
    rdf = ET.fromstring(packet).find(".//"+RDF+"RDF")
    fields = source(report,"xmp")
    assert len(fields) == (18 if babel else 11)
    assert {o["source"]["object"] for o in fields} == {"905 0 R" if babel else "1446 0 R"}
    descriptions = rdf.findall(RDF+"Description")
    assert len(descriptions) == (4 if babel else 1)
    properties = [(i,n) for i,desc in enumerate(descriptions,1) for n in desc]
    for (desc, node), o in zip(properties, fields, strict=True):
        assert o["source"]["description"] == desc and node.tag == name(o["field"])
        if len(node):
            collection, = node
            shape = collection.tag.removeprefix(RDF).lower()
            assert shape == o["value"]["shape"]
            for li, item in zip(collection, o["value"]["value"], strict=True):
                assert li.text == item["value"] and li.attrib == attrs(item["qualifiers"])
        else:
            assert o["value"] == {"shape":"text","value":node.text}
            if node.tag == "{urn:ebook-sorter:metadata:}bibliography":
                assert o["json"] == json.loads(node.text)
    if not babel:
        assert values(report,"creator") == ["Ana Luís,Ricardo Bermúdez-Otero"]
        assert not values(report,"isbn") and not values(report,"editor")


def check_front(report, book, ocr):
    if book == "Fletcher":
        assert values(report,"first_edition_date") == ["2015-01"]
        assert len(values(report,"subtitle")) == 2
    elif book == "Montell":
        assert values(report,"digital_edition_date") == ["2019-05"]
        assert values(report,"print_isbn") == ["9780062868879"]
        if ocr:
            assert "a feminist guide to taking back the english language" in values(report,"subtitle")
            title = next(o for o in source(report,"epub_front_matter")
                         if o["source"]["member"] == "OEBPS/images/Titlepage.jpg" and o["field"]["local"] == "ocr_text")
            assert "a feminist guide to taking back the english language" in " ".join(title["value"]["value"].lower().split())
    elif book == "Morphome":
        assert [s.casefold() for s in values(report,"editor")] == ["ana r. luís","ricardo bermúdez-otero"]
        assert values(report,"first_edition_date") == (["2016"] if ocr else [])
        assert values(report,"isbn") == (["9780198702108"] if ocr else [])
    else:
        assert values(report,"author") == ["Andrea Moro"]
        assert values(report,"hardcover_isbn") == ["9780262134989"]
        assert values(report,"general_editor") == ["Samuel Jay Keyser"]
        assert values(report,"translator") == ["Ivano Caponigro","Daniel B. Kane"]


def check_companion(report, reference):
    """Compare every embedded occurrence from the companion report."""
    namespaces = {
        "dc": DC, "opf": OPF, "rdf": RDF, "xml": "{http://www.w3.org/XML/1998/namespace}",
        "xmp": "{http://ns.adobe.com/xap/1.0/}", "xap": "{http://ns.adobe.com/xap/1.0/}",
        "xmpMM": "{http://ns.adobe.com/xap/1.0/mm/}", "xapMM": "{http://ns.adobe.com/xap/1.0/mm/}",
        "pdf": "{http://ns.adobe.com/pdf/1.3/}", "pdfx": "{http://ns.adobe.com/pdfx/1.3/}",
        "ebooksorter": "{urn:ebook-sorter:metadata:}",
    }

    def expand(key):
        prefix, colon, local = key.partition(":")
        return namespaces[prefix]+local if colon else key

    assert report["filename"] == reference["filename"] and report["size_bytes"] == reference["size_bytes"]
    if "package_path" in reference:
        package, = report["packages"]
        assert package["member"] == reference["package_path"]
        assert attrs(package["attributes"]) == {expand(k):v for k,v in reference["package_attributes"].items()}
        for entry, o in zip(reference["metadata_fields"], source(report,"opf"), strict=True):
            assert name(o["field"]) == expand(entry["field"])
            assert attrs(o["attributes"]) == {expand(k):v for k,v in entry["attributes"].items()}
            assert o["value"]["value"] == entry["attributes"].get("content",entry["text"])
        assert package["covers"][0]["member"] == reference["cover"]["archive_path"]
        assert package["ncx"]["member"] == reference["navigation"]["path"]
    else:
        assert report["physical_pages"] == reference["physical_pages"]
        info = {o["field"]["local"]:o["value"].get("value") for o in source(report,"pdf_info")}
        assert info == reference["info_fields"]
        for entry, o in zip(reference["xmp_fields"], source(report,"xmp"), strict=True):
            assert name(o["field"]) == expand(entry["field"])
            if "items" in entry:
                assert o["value"]["shape"] == entry["container"].split(":")[1].lower()
                for item, actual in zip(entry["items"], o["value"]["value"], strict=True):
                    assert actual["value"] == item["text"]
                    assert attrs(actual["qualifiers"]) == {expand(k):v for k,v in item["attributes"].items()}
            else:
                assert o["value"]["value"] == entry["text"]


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--reader", type=Path, required=True)
    parser.add_argument("--companion", type=Path, help="Also compare the original JSON entries by SHA-256")
    parser.add_argument("--ocr", action="store_true", help="Also test Tesseract on the rendered images")
    parser.add_argument("books", type=Path, nargs=4)
    args = parser.parse_args()
    companion = {r["sha256"]:r for r in json.loads(args.companion.read_text())} if args.companion else {}
    seen = set()
    for path in args.books:
        with path.open("rb") as f:
            digest = hashlib.file_digest(f,"sha256").hexdigest()
        book = HASHES[digest]
        seen.add(book)
        cmd = [args.reader.resolve(),"--metadata-json"]
        report = json.loads(subprocess.check_output([*cmd,path]))
        assert report["sha256"] == digest and report["size_bytes"] == path.stat().st_size
        assert not report["diagnostics"]
        if digest in companion:
            check_companion(report, companion[digest])
        (check_epub if report["packages"] else check_pdf)(path, report, book)
        for mode in (["--front-matter","--ocr"] if args.ocr else ["--front-matter"]):
            extra = json.loads(subprocess.check_output([*cmd,mode,path]))
            check_front(extra, book, mode=="--ocr")
        print(f"{book}: passed")
    assert seen == set(HASHES.values())
    if args.companion:
        assert set(companion) == set(HASHES), "Companion file must contain the four exact copies"
