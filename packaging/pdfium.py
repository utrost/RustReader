"""Install the pinned PDFium build and its notices into a RustReader package."""
import argparse
import hashlib
from pathlib import Path
import shutil
import tarfile
import tempfile
import urllib.request

VERSION = "chromium/8193"
DIGESTS = {
    "android-arm64": "669a927863bb2b2d827ed928dee7badef7c3ee2d42693a3d6b19d7e170e78768",
    "android-x64": "a3e1089adbd6a2bf7ad2cd33335eb00699bd66ce39568515d1eba037b4c3cfcc",
    "linux-x64": "36c4e0662cd8189e43a67632dc39ed895ff80d68d51213058f17cc2d186845d3",
    "win-x64": "7af887b8d1644395b5b2f536c67e58c8901e6cd5d3ae78b6d1aa94e6cb92017f",
    "mac-arm64": "c300f2e27aa33b08d68ca0170491a0d99197eea932f63b817d57745d0ab22ca0",
}

def install(target, destination, cache):
    name = f"pdfium-{target}.tgz"
    cache.mkdir(parents=True, exist_ok=True)
    archive = cache / name
    if not archive.exists() or hashlib.sha256(archive.read_bytes()).hexdigest() != DIGESTS[target]:
        url = f"https://github.com/bblanchon/pdfium-binaries/releases/download/{VERSION.replace('/', '%2F')}/{name}"
        with tempfile.TemporaryDirectory(dir=cache) as temp:
            path = Path(temp) / name
            with urllib.request.urlopen(url, timeout=90) as response, path.open("wb") as file:
                shutil.copyfileobj(response, file)
            if hashlib.sha256(path.read_bytes()).hexdigest() != DIGESTS[target]:
                raise ValueError(f"Checksum mismatch for {name}")
            path.replace(archive)
    binary = {"win-x64": "bin/pdfium.dll", "mac-arm64": "lib/libpdfium.dylib"}.get(target, "lib/libpdfium.so")
    notices = destination / "pdfium-notices"
    notices.mkdir(parents=True, exist_ok=True)
    with tarfile.open(archive, "r:gz") as package:
        members = [package.getmember(p) for p in (binary, "LICENSE", "VERSION")]
        members.extend(m for m in package.getmembers() if m.isfile() and m.name.startswith("licenses/"))
        if len(members) <= 3:
            raise ValueError("Missing PDFium dependency notices")
        for member in members:
            out = destination if member.name == binary else notices
            path = out / Path(member.name).name
            with package.extractfile(member) as source, path.open("wb") as file:
                shutil.copyfileobj(source, file)

if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("target", choices=DIGESTS)
    parser.add_argument("destination", type=Path)
    parser.add_argument("--cache", type=Path, default=Path("target/pdfium-downloads"))
    args = parser.parse_args()
    install(args.target, args.destination, args.cache)
