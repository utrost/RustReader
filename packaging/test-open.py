"""Verify document opening through the packaged reader on a graphical test host."""
import argparse
import ctypes
from ctypes import wintypes
import hashlib
import json
import os
import platform
import shutil
import signal
import struct
import subprocess
import tempfile
import time
import uuid
import zipfile
import zlib
from pathlib import Path


def make_book(path, spine):
    with zipfile.ZipFile(path, "w") as archive:
        archive.writestr("mimetype", "application/epub+zip")
        archive.writestr("META-INF/container.xml",
                         '<container><rootfiles><rootfile full-path="package.opf"/></rootfiles></container>')
        archive.writestr("package.opf", f"""<package><metadata><title>Winter Reading</title></metadata>
            <manifest><item id="text" href="{spine}" media-type="application/xhtml+xml"/></manifest>
            <spine><itemref idref="text"/></spine></package>""")
        archive.writestr(spine, "<html><body><p>Winter in Köln.</p></body></html>")


def wait_for_position(directory, spine, previous, process):
    deadline = time.monotonic() + 40
    while time.monotonic() < deadline:
        if process and process.poll() is not None:
            raise RuntimeError(f"reader exited before saving the passage ({process.returncode})")
        for record in set(directory.glob("*.json")) - previous:
            try:
                saved = json.loads(record.read_text())
            except (OSError, ValueError):
                continue
            if saved.get("spine") == spine and saved.get("offset") == 0:
                return record
        time.sleep(0.1)
    raise RuntimeError(f"no saved passage for {spine} in {directory}")


def fixed_documents(directory):
    fixtures = Path(__file__).resolve().parents[1] / "tests/fixtures"
    for filename in ("atlas.pdf", "pages.cbr"):
        yield Path(shutil.copyfile(fixtures / filename, directory / filename))
    path = directory / "comic.cbz"
    def chunk(tag, data):
        return struct.pack(">I", len(data)) + tag + data + struct.pack(">I", zlib.crc32(tag + data))
    with zipfile.ZipFile(path, "w") as archive:
        for i, rgb in enumerate(((42, 42, 42), (216, 52, 48), (48, 96, 208)), 1):
            header = struct.pack(">2I5B", 80, 100, 8, 2, 0, 0, 0)
            pixels = (b"\0" + bytes(rgb) * 80) * 100
            archive.writestr(f"{i}.png", b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", header)
                             + chunk(b"IDAT", zlib.compress(pixels)) + chunk(b"IEND", b""))
    yield path


def fixed_record(directory, book):
    canonical = str(book.resolve(strict=True))
    if os.name == "nt":
        # Rust canonicalize uses the Win32 extended-length namespace.
        prefix = '\\\\?\\'
        if not canonical.startswith(prefix):
            if canonical.startswith('\\\\'):
                canonical = 'UNC\\' + canonical[2:]
            canonical = prefix + canonical
    digest = hashlib.sha256(os.fsencode(canonical)).hexdigest()
    return directory / (digest + ".json")


def wait_for_spread(record, process):
    deadline = time.monotonic() + 40
    while time.monotonic() < deadline:
        if process and process.poll() is not None:
            raise RuntimeError(f"reader exited before restoring the spread ({process.returncode})")
        try:
            state = json.loads(record.read_text())
        except (ValueError, OSError):
            continue
        if state["page"] == 1 and state["spread"] and max(state["scroll"]) < 1_000_000:
            return
        time.sleep(0.1)
    raise RuntimeError(f"the spread never restored its scroll position in {record}")


def windows_comic_visible(pid):
    # Read the composited desktop, so an offscreen render cannot pass the test.
    user, gdi = ctypes.windll.user32, ctypes.windll.gdi32
    hwnd = user.GetForegroundWindow()
    owner = wintypes.DWORD()
    user.GetWindowThreadProcessId(hwnd, ctypes.byref(owner))
    if owner.value != pid:
        return False
    bounds = wintypes.RECT()
    origin = wintypes.POINT()
    user.GetClientRect(hwnd, ctypes.byref(bounds))
    user.ClientToScreen(hwnd, ctypes.byref(origin))
    dc = user.GetDC(0)
    try:
        # The middle of each page is clear of the toolbar, footer and gutters.
        for fraction, expected in ((.3, (216, 52, 48)), (.7, (48, 96, 208))):
            pixel = gdi.GetPixel(dc, origin.x + round(bounds.right * fraction),
                                 origin.y + bounds.bottom // 2)
            if pixel < 0 or any(abs(((pixel >> (8*i)) & 255) - c) > 5
                                for i, c in enumerate(expected)):
                return False
        return True
    finally:
        user.ReleaseDC(0, dc)


def bundle_processes(executable):
    """Match the kernel-reported executable path, even when macOS supplies document arguments."""
    libproc = ctypes.CDLL("/usr/lib/libproc.dylib")
    pids = subprocess.check_output(["ps", "-A", "-o", "pid="], text=True)
    found = set()
    for pid in map(int, pids.split()):
        path = ctypes.create_string_buffer(4096)
        if libproc.proc_pidpath(pid, path, len(path)) > 0 and os.fsdecode(path.value) == str(executable):
            found.add(pid)
    return found


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("reader", type=Path, help="path to the packaged executable or .app")
    reader = parser.parse_args().reader.resolve(strict=True)
    system = platform.system()
    with tempfile.TemporaryDirectory() as temp:
        directory = Path(temp)
        env = os.environ.copy()
        if system == "Darwin":
            states = Path.home() / "Library/Application Support/RustReader.RustReader/positions"
        elif system == "Windows":
            states = Path(os.environ["LOCALAPPDATA"]) / "RustReader/RustReader/data/positions"
        else:
            env["XDG_DATA_HOME"] = str(directory / "data")
            states = directory / "data/rustreader/positions"
        if system == "Darwin":
            executable = reader / "Contents/MacOS/rustreader"
            existing = bundle_processes(executable)
        owned_processes = []
        owned_records = []
        def launch(path):
            if system == "Darwin":
                # Launch Services delivers subsequent documents to the running app.
                subprocess.run(["open", "-a", reader, path], check=True)
                return None
            with (directory / (path.name + ".log")).open("wb") as output:
                process = subprocess.Popen([reader, path], env=env,
                                           stdout=output, stderr=subprocess.STDOUT)
            owned_processes.append(process)
            return process

        docs = list(fixed_documents(directory))
        def check_spread(path, lock=False):
            states.mkdir(parents=True, exist_ok=True)
            record = fixed_record(states, path)
            with record.open("x") as stream:
                json.dump({"page": 1, "spread": True, "fit_page": True,
                           "scroll": [1_000_000, 1_000_000]}, stream)
            owned_records.append(record)
            if lock:
                # A normal Windows file handle denies delete sharing, including
                # atomic replacement. Release it after the first autosave.
                with record.open("rb"):
                    process = launch(path)
                    time.sleep(3)
            else:
                process = launch(path)
            try:
                wait_for_spread(record, process)
                if system == "Windows" and path.suffix == ".cbz":
                    deadline = time.monotonic() + 10
                    while not windows_comic_visible(process.pid):
                        if time.monotonic() >= deadline:
                            raise RuntimeError("The red and blue facing pages were not visible")
                        time.sleep(.1)
            except RuntimeError:
                print(f"Last position for {path.name}: {record.read_text()}", flush=True)
                if system == "Windows":
                    print((directory / (path.name + ".log")).read_text(errors="replace"), flush=True)
                    subprocess.run(["powershell", "-NoProfile", "-Command",
                        "Add-Type -AssemblyName System.Windows.Forms,System.Drawing; "
                        "$r=[Windows.Forms.Screen]::PrimaryScreen.Bounds; "
                        "$i=New-Object Drawing.Bitmap($r.Width,$r.Height); "
                        "$g=[Drawing.Graphics]::FromImage($i); "
                        "$g.CopyFromScreen($r.Location,[Drawing.Point]::Empty,$r.Size); "
                        "$i.Save((Join-Path $PWD 'reader-failure.png'),[Drawing.Imaging.ImageFormat]::Png); $g.Dispose(); $i.Dispose()"])
                raise
            print(f"Opened {path.suffix} and restored pages 2–3", flush=True)
            return process

        try:
            if system == "Windows":
                # First exercise the comic as the only open document.
                standalone = directory / "standalone.cbz"
                shutil.copyfile(docs[-1], standalone)
                first = check_spread(standalone, lock=True)
                first.terminate()
                first.wait(timeout=10)
            for index in range(2):
                path = directory / f"Bücher (Winter) {index}.epub"
                spine = f"passage-{uuid.uuid4()}.xhtml"
                make_book(path, spine)
                previous = set(states.glob("*.json"))
                process = launch(path)
                owned_records.append(wait_for_position(states, spine, previous, process))
                print(f"Opened document {index + 1} and saved its EPUB location", flush=True)
            for path in docs:
                check_spread(path, lock=system == "Windows" and path.suffix == ".cbz")
            fixture = Path(__file__).resolve().parents[1] / "tests/fixtures/markdown"
            notes = shutil.copytree(fixture, directory / "illustrated-notes") / "field-notes.md"
            previous = set(states.glob("*.json"))
            process = launch(notes)
            owned_records.append(wait_for_position(states, "document.md", previous, process))
            print("Opened illustrated Markdown and saved its passage", flush=True)
        finally:
            for process in owned_processes:
                if process.poll() is None:
                    process.terminate()
                    process.wait(timeout=10)
            if system == "Darwin":
                for pid in bundle_processes(executable) - existing:
                    try:
                        os.kill(pid, signal.SIGTERM)
                    except ProcessLookupError:
                        pass
            for record in owned_records:
                record.unlink(missing_ok=True)


if __name__ == "__main__":
    main()
