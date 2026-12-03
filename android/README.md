# RustReader for Android

Install the signed APK from [GitHub Releases](https://github.com/utrost/RustReader/releases). It supports Android 8.0+ on ARM64 and x86-64 phones and tablets. Reading, search and saved positions work offline.

## Read on an e-ink device

Open an EPUB from a file manager or use **Open** for Android’s document picker. Tap the left or right edge, swipe, or use the arrow buttons to turn. Tap the middle to hide or restore the controls. **Aa** adjusts type size. **Contents** includes subsections when the book provides them. Follow a footnote and use **Back** to return to its reference.

Under **More → Reading options**, enable high contrast or assign the volume buttons to page turns. RustReader enables high contrast by default for devices reporting BOOX or Onyx as their brand. Page, arrow and optional volume keys work on both reading surfaces. The reader uses static page transitions. The physical screen’s refresh speed and ghosting depend on the BOOX device and its settings.

**More** includes book details and text search. Filter a long list of fields, or select a search result to read its passage. For a common word, **More results** continues from the last match in batches of 200. EPUB displays raster and SVG illustrations on separate pages. Text size or orientation changes retain the reading location. When an entire novel occupies one very long chapter, the footer shows chapter progress as a percentage. RustReader lays out the paragraphs around the passage as you read.

## Read on a tablet

PDFs and comics support pinch or double-tap zoom, panning, fit width, fit page, page jumps and optional cover-first two-page spreads. Book details displays PDF document information and XMP, or embedded ComicInfo.xml fields. PDFs with embedded text support progressive search and match highlighting. PDF bookmarks appear in Contents when available. Android’s PdfRenderer draws pages. Packaged PDFium supplies PDF text and navigation, and the same Rust parsers as desktop handle EPUB and comics.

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

The separate instrumentation APK measures the installed reader in a running Android process. Build it with `android/benchmark/package.sh`, sign it with the same key as the app and install both APKs on the test device. Start RustReader once, then stage a PDF or CBZ with at least 23 pages in the app-specific files folder. For example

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
