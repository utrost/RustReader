"""Verify document opening through the packaged reader on a graphical test host."""
import argparse
import ctypes
import json
import os
import platform
import signal
import subprocess
import tempfile
import time
import uuid
import zipfile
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
        try:
            for index in range(2):
                path = directory / f"Bücher (Winter) {index}.epub"
                spine = f"passage-{uuid.uuid4()}.xhtml"
                make_book(path, spine)
                previous = set(states.glob("*.json"))
                process = None
                if system == "Darwin":
                    # The second event reaches a running application. Both use
                    # Launch Services, just as a Finder double-click would.
                    subprocess.run(["open", "-a", reader, path], check=True)
                else:
                    process = subprocess.Popen([reader, path], env=env)
                    owned_processes.append(process)
                owned_records.append(wait_for_position(states, spine, previous, process))
                print(f"Opened document {index + 1} and saved its EPUB location", flush=True)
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
