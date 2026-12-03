# RustReader for Android

Install the signed APK from [GitHub Releases](https://github.com/utrost/RustReader/releases). It supports Android 8.0+ on ARM64 and x86-64 phones and tablets. Reading, search and saved positions work offline.

## Read on an e-ink device

Open an EPUB from a file manager or use **Open** for Android’s document picker. Tap the left or right edge, swipe, or use the arrow buttons to turn. Tap the middle to hide or restore the controls. **Aa** adjusts type size. **Contents** includes subsections when the book provides them. Follow a footnote and use **Back** to return to its reference.

Under **More → Reading options**, enable high contrast or assign the volume buttons to page turns. RustReader enables high contrast by default for devices reporting BOOX or Onyx as their brand. Page, arrow and optional volume keys work on both reading surfaces. The reader uses static page transitions. The physical screen’s refresh speed and ghosting depend on the BOOX device and its settings.

**More** includes book details and text search. Filter a long list of fields, or select a search result to read its passage. For a common word, **More results** continues from the last match in batches of 200. EPUB displays raster and SVG illustrations on separate pages. Text size or orientation changes retain the reading location. When an entire novel occupies one very long chapter, the footer shows chapter progress as a percentage. RustReader lays out the paragraphs around the passage as you read.

## Read on a tablet

PDFs and comics support pinch or double-tap zoom, panning, fit width, fit page, page jumps and optional cover-first two-page spreads. Book details displays PDF document information and XMP, or embedded ComicInfo.xml fields. Older PDF indexes can take a few seconds to recover. You can close the panel and keep reading while that work finishes. PDFs with embedded text support progressive search and match highlighting. PDF bookmarks appear in Contents when available. Android’s PdfRenderer draws pages. On Android 8.1 and newer, reopening the same PDF spread can reuse the last two displayed pages while the reader process remains alive. The cache uses up to 8 MiB or one thirty-second of the app heap, whichever is smaller. It checks the source file revision, zoom and viewport and releases the images under memory pressure. Packaged PDFium supplies PDF text and navigation, and the same Rust parsers as desktop handle EPUB and comics.

The app keeps the page or text anchor for every opened file in private local storage. Seekable documents open directly. For a provider that only supplies a stream, RustReader makes a temporary copy in app cache, limited to 2 GiB. Providers that grant persistent access can be reopened after a restart. If a provider revokes access, select the file again. The [roadmap](https://github.com/utrost/RustReader/issues/4) tracks physical BOOX and tablet testing.

## Build and sign

On a Linux x86-64 build host, install a stable Rust toolchain, JDK 17, zip, Android platform 35, build-tools 36.0.0 and NDK 28.2.13676358. Set `ANDROID_HOME` to the SDK root. From the repository root run

```sh
rustup target add aarch64-linux-android x86_64-linux-android
android/build-native.sh
android/package.sh
```

The independent Android workflow produces the aligned unsigned APK. Sign it using the release keystore outside the repository and verify the resulting APK before distribution.

```sh
"$ANDROID_HOME/build-tools/36.0.0/apksigner" sign --ks "$RUSTREADER_KEYSTORE" --out android/build/RustReader-android.apk android/build/RustReader-unsigned.apk
"$ANDROID_HOME/build-tools/36.0.0/apksigner" verify --verbose android/build/RustReader-android.apk
```

## Run the tablet timing suite

Download the optional [device benchmark kit](https://github.com/utrost/RustReader/releases/download/v0.2.0/RustReader-0.2.0-device-benchmark.zip) and the [reader APK](https://github.com/utrost/RustReader/releases/download/v0.2.0/RustReader-android.apk). The kit includes a matching signed instrumentation APK and a Python 3.9+ host script. Enable USB debugging, connect the unlocked device and use Android SDK Platform-Tools. From the extracted kit directory run

```sh
adb install -r /path/to/RustReader-android.apk
adb install -r RustReader-benchmark.apk
python3 device.py --csv tablet.csv /path/to/book.pdf /path/to/comic.cbz
python3 device.py --csv boox.csv /path/to/novel.epub
```

On Windows use `py -3` in place of `python3`. With multiple connected devices, use `adb -s SERIAL install ...` and `device.py --serial SERIAL ...`. Each PDF, CBZ or CBR needs at least 23 pages. Each EPUB needs at least 20 readable pages. The script runs three trials per book, prints means and maxima, and can write observations with the device model, Android version, ABI and viewport. The CSV identifies each book by format and its position in the command line. Staging copies travel over USB before timing begins. The script reserves a temporary filename for each format, preserves existing files and removes its own copies on exit. The Android runner restores the app's previous last-book setting.

If a cable disconnects during a run, reconnect the device and check the reported staging path before retrying. The reserved files are named `benchmark.epub`, `benchmark.pdf`, `benchmark.cbz` or `benchmark.cbr` under the reader's external `files` directory. Once a stopped run's temporary copy is removed, its empty `.rustreader-device-benchmark` directory can be removed with `adb shell rmdir`.

The timings cover opening an activity in an existing reader process, jumping or turning to page 20, changing spread or type size, and reopening the saved location. On EPUB, reaching page 20 means nineteen successive page turns. E-ink panel refresh needs a separate physical measurement.

### Run instrumentation directly

For a source build, run `android/benchmark/package.sh`, sign the test APK with the same key as your reader APK and install both. Start RustReader once, then stage a PDF or CBZ with at least 23 pages in the app-specific files folder. For example

```sh
adb shell mkdir -p /sdcard/Android/data/org.rustreader.app/files
adb push sample.pdf /sdcard/Android/data/org.rustreader.app/files/benchmark.pdf
adb shell am instrument -w -e file benchmark.pdf org.rustreader.benchmark/org.rustreader.app.TabletBenchmark
```

The runner resets only the dedicated benchmark document's position. It reports three trials of activity open, jump to page 20, enable pages 20–21, turn to 22–23 and reopen the saved spread. Timings end when the expected page images have been assigned to the view. Report device, storage and cache conditions alongside results. BOOX physical refresh latency needs a separate hardware measurement.

For a longer test, stage several books named `benchmark.pdf`, `benchmark-1.pdf`, `benchmark.cbz` or `benchmark-1.cbz` in the same folder. The endurance run changes files, opens and restores spreads, and reports process memory and open file descriptors. The gesture test generates its own small documents and checks page colors, two-finger pinch, rotation and the last unpaired page.

```sh
adb shell am instrument -w -e mode gestures org.rustreader.benchmark/org.rustreader.app.TabletBenchmark
adb shell am instrument -w -e file benchmark.pdf -e mode endurance -e minutes 60 org.rustreader.benchmark/org.rustreader.app.TabletBenchmark
```

For EPUB timings stage `benchmark.epub` with at least twenty readable pages. An endurance run can also cycle through `benchmark-1.epub` to `benchmark-5.epub`. It changes type size and verifies the saved text or illustration anchor after closing and reopening.

```sh
adb shell am instrument -w org.rustreader.benchmark/org.rustreader.app.EpubBenchmark
adb shell am instrument -w -e mode endurance -e minutes 30 org.rustreader.benchmark/org.rustreader.app.EpubBenchmark
```

The long-chapter check reconstructs every text character and visits every illustration across paragraph boundaries in an instrumented reading view. It also checks backward turns, reflow and restoring a deep location.

```sh
adb shell am instrument -w -e mode long-layout org.rustreader.benchmark/org.rustreader.app.EpubBenchmark
```

The PDF resume check exercises mixed paper sizes, zoom, viewport changes, same-size file replacement and memory pressure.

```sh
adb shell am instrument -w -e mode pdf-resume org.rustreader.benchmark/org.rustreader.app.TabletBenchmark
```
