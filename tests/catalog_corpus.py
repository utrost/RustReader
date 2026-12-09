"""Generate the shared Marsh Atlas EPUB 2, EPUB 3 and PDF editions."""
from pathlib import Path
import sys
import zipfile

FIXTURES = Path(__file__).parent / "fixtures" / "catalog"
EDITIONS = ("marsh-epub2.epub", "marsh-epub3.epub", "marsh.pdf")


def epub(path, package):
    members = {
        "mimetype": "application/epub+zip",
        "META-INF/container.xml": '<container xmlns="urn:oasis:names:tc:opendocument:xmlns:container"><rootfiles><rootfile full-path="Book/book.opf" media-type="application/oebps-package+xml"/></rootfiles></container>',
        "Book/book.opf": package,
        "Book/page.xhtml": '<html xmlns="http://www.w3.org/1999/xhtml"><body><p>Marsh Atlas</p></body></html>',
    }
    with zipfile.ZipFile(path, "w") as archive:
        for name, value in members.items():
            entry = zipfile.ZipInfo(name, (2026, 1, 1, 0, 0, 0))
            entry.create_system = 3
            entry.external_attr = 0o100644 << 16
            archive.writestr(entry, value)


def stream(attributes, data):
    return attributes + f" /Length {len(data)} >>\nstream\n".encode() + data + b"\nendstream"


def pdf(path, packet):
    # The PDF credits and keywords deliberately differ from the XMP collections.
    objects = [
        b"<< /Type /Catalog /Metadata 4 0 R /Pages 2 0 R >>",
        b"<< /Type /Pages /Count 1 /Kids [3 0 R] >>",
        b"<< /Type /Page /Parent 2 0 R /MediaBox [0 0 300 500] /Resources << /Font << /F1 7 0 R >> >> /Contents 6 0 R >>",
        stream(b"<< /Type /Metadata /Subtype /XML", packet.encode()),
        b"<< /Title (Marsh Atlas) /Subject (A field guide to marsh plants.) /Author (Ada Reed & Leo Fen) /Keywords (Garden shelf, Dewey 580) >>",
        stream(b"<<", b"BT /F1 16 Tf 34 420 Td (Marsh Atlas) Tj ET"),
        b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>",
    ]
    data = bytearray(b"%PDF-1.6\n")
    offsets = []
    for index, obj in enumerate(objects, 1):
        offsets.append(len(data))
        data.extend(f"{index} 0 obj\n".encode() + obj + b"\nendobj\n")
    xref = len(data)
    count = len(objects) + 1
    data.extend(f"xref\n0 {count}\n0000000000 65535 f \n".encode())
    for offset in offsets:
        data.extend(f"{offset:010} 00000 n \n".encode())
    data.extend(f"trailer\n<< /Size {count} /Root 1 0 R /Info 5 0 R >>\nstartxref\n{xref}\n%%EOF\n".encode())
    path.write_bytes(data)


def generate(directory):
    directory.mkdir(parents=True, exist_ok=True)
    if any((directory / filename).exists() for filename in EDITIONS):
        raise FileExistsError("Generate the catalog in a directory without Marsh Atlas editions")
    for version, filename in zip((2, 3), EDITIONS):
        epub(directory / filename, (FIXTURES / f"epub{version}.opf").read_text(encoding="utf-8"))
    pdf(directory / EDITIONS[-1], (FIXTURES / "marsh.xmp").read_text(encoding="utf-8"))


if __name__ == "__main__":
    if len(sys.argv) != 2:
        sys.exit("usage: python3 tests/catalog_corpus.py OUTPUT_DIRECTORY")
    generate(Path(sys.argv[1]))
