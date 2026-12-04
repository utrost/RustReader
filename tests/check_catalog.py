"""Exercise the packaged CLI with the three Marsh Atlas metadata encodings."""
import json
from pathlib import Path
import subprocess
import sys
import tempfile
import zipfile
import xml.etree.ElementTree as ET

FIXTURES = Path(__file__).parent / "fixtures" / "catalog"
READER = Path(sys.argv[1]).resolve()


def epub(path, package):
    with zipfile.ZipFile(path, "w") as archive:
        archive.writestr("mimetype", "application/epub+zip")
        archive.writestr("META-INF/container.xml", '<container xmlns="urn:oasis:names:tc:opendocument:xmlns:container"><rootfiles><rootfile full-path="Book/book.opf"/></rootfiles></container>')
        archive.writestr("Book/book.opf", package)
        archive.writestr("Book/page.xhtml", '<html xmlns="http://www.w3.org/1999/xhtml"><body><p>Marsh Atlas</p></body></html>')


def pdf(path, packet):
    packet = packet.encode()
    objects = [
        b"<< /Type /Catalog /Metadata 4 0 R /Pages 2 0 R >>",
        b"<< /Type /Pages /Count 1 /Kids [3 0 R] >>",
        b"<< /Type /Page /Parent 2 0 R /MediaBox [0 0 300 500] /Resources << >> >>",
        f"<< /Type /Metadata /Subtype /XML /Length {len(packet)} >>\nstream\n".encode() + packet + b"\nendstream",
        b"<< /Title (Marsh Atlas) /Subject (A field guide to marsh plants.) /Author (Ada Reed & Leo Fen) /Keywords (Garden shelf, Dewey 580) >>",
    ]
    data = bytearray(b"%PDF-1.6\n")
    offsets = []
    for index, obj in enumerate(objects, 1):
        offsets.append(len(data))
        data.extend(f"{index} 0 obj\n".encode() + obj + b"\nendobj\n")
    offset = len(data)
    data.extend(b"xref\n0 6\n0000000000 65535 f \n")
    for pos in offsets:
        data.extend(f"{pos:010} 00000 n \n".encode())
    data.extend(f"trailer\n<< /Size 6 /Root 1 0 R /Info 5 0 R >>\nstartxref\n{offset}\n%%EOF\n".encode())
    path.write_bytes(data)


def catalog(path):
    record = json.loads(subprocess.check_output([READER, "--metadata-json", path]))
    assert not record["diagnostics"], record["diagnostics"]
    result = {}
    for value in record["catalog"]:
        result.setdefault(value["field"], []).append(value["value"])
    return result, record


def check(path):
    result, record = catalog(path)
    for field, expected in {
        "title": ["Marsh Atlas"], "subtitle": ["Plants at the Waterline"],
        "creator": ["Ada Reed", "Leo Fen"], "series": ["Field Notes"],
        "series_index": ["2.5"], "subject": ["Garden shelf"], "date": ["2024-05"],
        "isbn": ["9780000000002"], "dewey_decimal_class": ["580"],
    }.items():
        assert result.get(field) == expected, (field, result)
    assert "Reed, Ada & Fen, Leo" in result["author_sort"]
    assert "dnb" not in result
    assert any(o.get("json", {}).get("national_catalogs", {}).get("dnb", {}).get("scope") == "work"
               for o in record["occurrences"] if isinstance(o.get("json"), dict))


with tempfile.TemporaryDirectory() as work:
    path = Path(work) / "marsh.epub"
    for version in (2, 3):
        package = (FIXTURES / f"epub{version}.opf").read_text(encoding="utf-8")
        epub(path, package)
        check(path)
    # Position zero and an absent position have different meanings.
    epub(path, package.replace("2.5", "0"))
    assert catalog(path)[0]["series_index"] == ["0"]
    root = ET.fromstring(package)
    metadata = root.find("{http://www.idpf.org/2007/opf}metadata")
    for node in list(metadata):
        if node.get("property") == "group-position":
            metadata.remove(node)
        elif node.get("property") == "ebooksorter:bibliography":
            data = json.loads(node.text)
            del data["series_index"]
            node.text = json.dumps(data)
    epub(path, ET.tostring(root, encoding="utf-8"))
    assert "series_index" not in catalog(path)[0]

    path = Path(work) / "marsh.pdf"
    packet = (FIXTURES / "marsh.xmp").read_text(encoding="utf-8")
    pdf(path, packet)
    check(path)
    root = ET.fromstring(packet)
    desc = root.find(".//{http://www.w3.org/1999/02/22-rdf-syntax-ns#}Description")
    for node in list(desc):
        if node.tag.rsplit("}",1)[-1] in ("isbn", "identifier"):
            desc.remove(node)
        elif node.tag.endswith("}date"):
            node.tag = "{http://purl.org/dc/terms/}issued"
        elif node.tag.endswith("}title"):
            alt = node[0]
            alt[0].text = "Preferred"
            other = ET.Element(alt[0].tag, {"{http://www.w3.org/XML/1998/namespace}lang":"de"})
            other.text = "Sumpfatlas"
            alt.insert(0, other)
    pdf(path, ET.tostring(root, encoding="unicode"))
    result, _ = catalog(path)
    assert result["isbn"] == ["9780000000002"] and result["date"] == ["2024-05"]
    assert result["title"] == ["Preferred"]
print("Marsh Atlas catalog checks passed")
