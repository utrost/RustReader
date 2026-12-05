"""Fetch the pinned offline OCR engine and language data for the Android build."""
import hashlib
from pathlib import Path
import shutil
import sys
import tempfile
import urllib.request
import zipfile

ROOT = Path(__file__).resolve().parent
CACHE = ROOT / "build" / "ocr"
MODELS = "https://raw.githubusercontent.com/tesseract-ocr/tessdata_fast/87416418657359cb625c412a48b6e1d6d41c29bd/"
AAR = "https://jitpack.io/cz/adaptech/tesseract4android/tesseract4android/4.9.0/tesseract4android-4.9.0.aar"


def fetch(url, digest):
    CACHE.mkdir(parents=True, exist_ok=True)
    target = CACHE / url.rsplit("/", 1)[1]
    if target.is_file() and hashlib.sha256(target.read_bytes()).hexdigest() == digest:
        return target
    with tempfile.TemporaryDirectory(dir=CACHE) as directory:
        download = Path(directory) / "download"
        with urllib.request.urlopen(url, timeout=90) as response, download.open("wb") as output:
            shutil.copyfileobj(response, output)
        if hashlib.sha256(download.read_bytes()).hexdigest() != digest:
            raise ValueError(f"OCR dependency checksum mismatch for {target.name}")
        download.replace(target)
    return target


def prepare(work, headers_only=False):
    archive = fetch(AAR, "bce5d6413a1a5ae3d7240033fbbc851ba3217d0a08d9769400e17a077f42cb2a")
    with zipfile.ZipFile(archive) as aar:
        (work / "ocr.jar").write_bytes(aar.read("classes.jar"))
        if headers_only:
            return
        for abi in ("arm64-v8a", "x86_64"):
            directory = work / "lib" / abi
            directory.mkdir(parents=True, exist_ok=True)
            for lib in ("libjpeg.so", "libpngx.so", "libleptonica.so", "libtesseract.so"):
                (directory / lib).write_bytes(aar.read(f"jni/{abi}/{lib}"))
    assets = work / "assets" / "tessdata"
    assets.mkdir(parents=True, exist_ok=True)
    for lang, digest in (
        ("eng", "7d4322bd2a7749724879683fc3912cb542f19906c83bcc1a52132556427170b2"),
        ("deu", "19d219bbb6672c869d20a9636c6816a81eb9a71796cb93ebe0cb1530e2cdb22d"),
    ):
        model = fetch(MODELS + lang + ".traineddata", digest)
        shutil.copyfile(model, assets / model.name)


if __name__ == "__main__":
    prepare(Path(sys.argv[1]), "--classes-only" in sys.argv[2:])
