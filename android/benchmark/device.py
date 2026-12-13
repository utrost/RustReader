"""Measure local books on one connected Android tablet or e-ink reader."""

import argparse
import base64
import csv
import os
import shutil
import statistics
import subprocess
import sys
from collections import defaultdict
from contextlib import ExitStack, contextmanager
from pathlib import Path


APP = "org.rustreader.app"
RUNNER = "org.rustreader.benchmark"
DIRECTORY = f"/sdcard/Android/data/{APP}/files"
FIXED_OPERATIONS = ("open", "to20", "spread", "turn_spread", "resume")
EPUB_OPERATIONS = ("open", "to20", "reflow", "resume")


def local_book(value):
    path = Path(value)
    if not path.is_file() or path.suffix.lower() not in {".pdf", ".epub", ".cbz", ".cbr"}:
        raise argparse.ArgumentTypeError(f"Expected a local EPUB, PDF, CBZ or CBR file: {value}")
    return path.resolve()


def find_adb():
    binary = shutil.which("adb")
    if binary:
        return binary
    sdk = os.environ.get("ANDROID_HOME") or os.environ.get("ANDROID_SDK_ROOT")
    if sdk:
        path = Path(sdk) / "platform-tools" / ("adb.exe" if os.name == "nt" else "adb")
        if path.is_file():
            return str(path)
    raise RuntimeError("Install Android SDK Platform-Tools and put adb on PATH or set ANDROID_HOME.")


def run(command, **kwargs):
    result = subprocess.run(command, capture_output=True, encoding="utf-8", errors="replace", **kwargs)
    if result.returncode:
        reason = result.stderr.strip() or result.stdout.strip() or f"exit status {result.returncode}"
        raise RuntimeError(reason)
    return result.stdout.strip()


def timings(report, operations, trials=(1, 2, 3)):
    if "INSTRUMENTATION_CODE: -1" not in report:
        raise RuntimeError(report[-2000:] or "Android returned no benchmark result.")
    values = {}
    for line in report.splitlines():
        row = line.removeprefix("INSTRUMENTATION_RESULT: timings=")
        trial, sep, values_text = row.partition(",")
        if not (sep and trial.isascii() and trial.isdigit() and int(trial) in trials):
            continue
        op, _, elapsed = values_text.partition(",")
        ms = float(elapsed)
        key = (int(trial), op)
        if op not in operations or key in values or not 0 <= ms < float("inf"):
            raise RuntimeError(f"Invalid observation: {line}")
        values[key] = ms
    expected = {(t, op) for t in trials for op in operations}
    if set(values) != expected:
        raise RuntimeError("Android did not return the expected trials for every operation.")
    return values


def draw_timings(report, operations, trials):
    paired = [label for op in operations for label in (op, op + "_final")]
    values = timings(report, paired, trials)
    for trial in trials:
        for op in operations:
            if values[trial, op + "_final"] < values[trial, op]:
                raise RuntimeError(f"Final draw preceded readable draw for trial {trial}, {op}.")
    return values


def spread_trial(adb, name, last):
    runner = f"{RUNNER}/{APP}.TabletBenchmark"
    command = [*adb, "shell", "am", "instrument", "-w", "-e", "file", name,
               "-e", "mode", "pdf-spread", "-e", "last", str(last)]
    values = {}
    digests = []
    sizes = []
    for phase, operations in (("open", ("open", "first_jump")), ("resume", ("fresh_process_reopen",))):
        run([*adb, "shell", "am", "force-stop", APP])
        report = run([*command, "-e", "phase", phase, runner])
        values.update(draw_timings(report, operations, (1,)))
        prefix = "INSTRUMENTATION_RESULT: pixels="
        digest = next((line[len(prefix):] for line in report.splitlines() if line.startswith(prefix)), "")
        if len(base64.b64decode(digest, validate=True)) != 32:
            raise RuntimeError("Missing or invalid final PDF pixel digest.")
        digests.append(digest)
        prefix = "INSTRUMENTATION_RESULT: raster_sizes="
        sizes.append(next((line[len(prefix):] for line in report.splitlines()
                           if line.startswith(prefix)), "unknown"))
    if digests[0] != digests[1]:
        raise RuntimeError(f"The final PDF spread changed across process restart ({sizes[0]} → {sizes[1]}).")
    return values


@contextmanager
def device_session(adb):
    lock = f"{DIRECTORY}/.rustreader-device-benchmark"
    run([*adb, "shell", "mkdir", "-p", DIRECTORY])
    try:
        run([*adb, "shell", "mkdir", lock])
    except RuntimeError as err:
        raise RuntimeError(f"Could not start a benchmark session in {lock}. {err}") from err
    try:
        yield
    finally:
        run([*adb, "shell", "rmdir", lock])


def measure_once(adb, book, search, spread):
    extension = book.suffix.lower()
    name = ("search-benchmark" if search is not None else "benchmark") + extension
    remote = f"{DIRECTORY}/{name}"
    # A noclobber creation claims the fixed filename required by the Android
    # runner. Existing fixtures and simultaneous runs must never be overwritten.
    try:
        run([*adb, "shell", f"set -C; : > {remote}"])
    except RuntimeError as err:
        raise RuntimeError(f"Could not reserve {remote}. Existing files are kept. {err}") from err
    try:
        run([*adb, "push", str(book), remote])
        if spread is not None:
            return spread_trial(adb, name, spread)
        if search is not None:
            encoded = base64.urlsafe_b64encode(search.encode("utf-8")).decode("ascii")
            report = run([
                *adb, "shell", "am", "instrument", "-w", "-e", "file", name,
                "-e", "term", encoded, f"{RUNNER}/{APP}.SearchBenchmark",
            ])
            values = timings(report, ("first_empty", "full_empty", "first_reopened", "full_reopened"), (1,))
            for line in report.splitlines():
                if line.startswith("INSTRUMENTATION_RESULT: matches="):
                    print(f"  {int(line.split('=', 1)[1])} matching passages on both runs", flush=True)
            return values
        epub = extension == ".epub"
        suite = "EpubBenchmark" if epub else "TabletBenchmark"
        report = run([
            *adb, "shell", "am", "instrument", "-w",
            "-e", "file", name, f"{RUNNER}/{APP}.{suite}",
        ])
        return timings(report, EPUB_OPERATIONS) if epub else draw_timings(report, FIXED_OPERATIONS, (1, 2, 3))
    finally:
        run([*adb, "shell", "rm", "-f", remote])


def measure(adb, book, search=None, spread=None):
    if spread is None:
        return measure_once(adb, book, search, None)
    values = {}
    for trial in (1, 2, 3):
        # Restage for a new file revision. The reopen within each trial keeps that revision.
        for (_, op), ms in measure_once(adb, book, None, spread).items():
            values[trial, op] = ms
    return values


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "books", type=local_book, nargs="+",
        help="EPUB or PDF of any length for --search, otherwise an EPUB with 20 readable pages or a fixed-layout book with 23+ pages",
    )
    parser.add_argument("--serial", help="adb device serial, required when more than one device is connected")
    parser.add_argument("--csv", type=Path, help="write observations to a new CSV file")
    mode = parser.add_mutually_exclusive_group()
    mode.add_argument("--pdf-spread", type=int, metavar="LAST_PAGE",
                      help="measure a cold PDF open, first jump to a spread ending on this odd physical page, and fresh-process reopen")
    mode.add_argument("--search", metavar="TERM",
                        help="measure first result and full Find in EPUB/PDF with an empty and reopened cache")
    args = parser.parse_args()
    if args.search is not None:
        if not args.search.strip() or len(args.search.encode("utf-8")) > 8192:
            parser.error("--search requires a nonempty term of up to 8 KiB")
        if any(book.suffix.lower() not in {".pdf", ".epub"} for book in args.books):
            parser.error("--search requires EPUB or PDF samples")
    if args.pdf_spread is not None and (args.pdf_spread < 3 or args.pdf_spread % 2 == 0
                                        or any(book.suffix.lower() != ".pdf" for book in args.books)):
        parser.error("--pdf-spread requires PDF files and an odd last page of at least 3")
    adb = [find_adb()]
    if args.serial:
        adb.extend(["-s", args.serial])
    run([*adb, "get-state"])
    for package in (APP, RUNNER):
        if not run([*adb, "shell", "pm", "path", package]).startswith("package:"):
            raise RuntimeError(f"Install the signed {package} APK from the same RustReader release.")
    properties = ("ro.product.model", "ro.build.version.release", "ro.product.cpu.abi")
    model, android, abi = (run([*adb, "shell", "getprop", key]) for key in properties)
    viewport = run([*adb, "shell", "wm", "size"]).splitlines()[-1].split()[-1]
    print(f"{model} · Android {android} · {abi} · {viewport}", flush=True)
    groups = defaultdict(list)
    with device_session(adb), ExitStack() as stack:
        writer = None
        if args.csv:
            stream = stack.enter_context(args.csv.open("x", encoding="utf-8", newline=""))
            writer = csv.writer(stream)
            writer.writerow((
                "model", "android", "abi", "viewport", "format", "sample",
                "trial", "operation", "milliseconds",
            ))
        for index, book in enumerate(args.books, 1):
            fmt = book.suffix[1:].upper()
            print(f"Measuring {fmt} sample {index} of {len(args.books)}", flush=True)
            for (trial, op), ms in measure(adb, book, args.search, args.pdf_spread).items():
                label = op
                if op == "to20":
                    label = "19_page_turns" if fmt == "EPUB" else "jump_to_20"
                if op == "to20_final":
                    label = "jump_to_20_final"
                groups[fmt, label].append(ms)
                if writer:
                    writer.writerow((model, android, abi, viewport, fmt, index, trial, label, ms))
            if writer:
                stream.flush()
    width = max((len(op) for _, op in groups), default=16)
    print(f"\nFormat  {'Operation':{width}}  Trials    Mean ms     Max ms")
    for (fmt, op), values in groups.items():
        print(f"{fmt:6}  {op:{width}}  {len(values):6d} {statistics.mean(values):10.1f} {max(values):10.1f}")


if __name__ == "__main__":
    try:
        main()
    except (OSError, RuntimeError, ValueError) as error:
        sys.exit(str(error))
