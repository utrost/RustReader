# RustReader 0.2.0 performance

The Linux reader met the one-second mean and two-second maximum goal for each measured PDF and CBZ operation on five large books per format. Android met those targets in the running-process tablet benchmark. Starting a new Android process, scanning all text in a large PDF, and jumping deep into a previously unread solid RAR can take longer. The figures below separate those operations. Final package checks and endurance results accompany the [0.2.0 release](https://github.com/utrost/RustReader/releases/tag/v0.2.0).

## Large books

Tests used local copies of five large EPUBs (265–503 MiB), five PDFs (182–580 MiB) and five CBZs (270–747 MiB). Each operation ran three times per file. The host was an Intel Core i5-9500 with six cores running Ubuntu 24.04. Linux ran the native reader with software graphics in a 1280 × 900 virtual display. Android used x86-64 emulators on the same host. Operating-system file caches stayed enabled. Other builds and emulator workloads were running during parts of the measurements.

Each cell gives **mean / maximum in milliseconds**, across 15 observations. Desktop open and resume started a new reader process. The instrumented desktop app waited for the content or illustration texture to be ready in the actual reader. Android tablet timings ran in an existing process and ended when the expected images were assigned to the reading view. Device-panel refresh adds time on physical hardware.

| Fixed-layout operation | Linux PDF | Linux CBZ | Android 15 tablet PDF | Android 15 tablet CBZ |
| --- | ---: | ---: | ---: | ---: |
| Open first page | 410 / 743 | 400 / 600 | 938 / 1,901 | 870 / 1,294 |
| Jump to page 20 | 281 / 635 | 304 / 658 | 246 / 330 | 138 / 266 |
| Enable pages 20–21 | 231 / 432 | 160 / 398 | 161 / 292 | 151 / 201 |
| Turn to pages 22–23 | 261 / 569 | 214 / 602 | 229 / 292 | 153 / 283 |
| Reopen the saved spread | 464 / 1,322 | 374 / 679 | 842 / 1,576 | 740 / 1,915 |

| EPUB operation | Linux | Android 12 |
| --- | ---: | ---: |
| Open first reading page | 250 / 512 | 905 / 1,506 |
| Turn nineteen visible text or illustration pages | 1,809 / 5,665 | 2,073 / 3,178 |
| Reopen the saved passage | 242 / 542 | 820 / 1,224 |
| Change type size at the saved passage | — | 63 / 148 |
| Complete a common-word search | 52 / 117 | — |
| Complete an absent-word search | 60 / 140 | — |

A separate Android 12 cold-launch test used a file provider in a second process. It force-stopped the reader for every trial and measured from the provider's open request to Android's fully-drawn notification. EPUB averaged 1,357 ms (maximum 1,778), PDF 1,633 ms (2,535), and CBZ 1,661 ms (2,310). The device was configured at 1404 × 1872. Physical BOOX refresh, ghosting, and the speed of a particular tablet's storage need measurements on those devices.

## PDF rendering and search

Across **506 PDFs**, a full pass measured each nominal page at a 984-pixel-wide viewport. It rendered **114,751 pages** at a mean of **30.0 ms**, a 95th percentile of **123.3 ms** and a maximum of **2,760 ms**. Seven page rasters exceeded two seconds. Two additional entries in one damaged PDF could not be decoded. Independent inspection also found missing page-tree objects. The reader keeps the page numbers and continues displaying a readable facing page.

An earlier paired sample of 1,901 pages from those files compared a fixed 2,000-pixel raster with viewport-sized rendering. The mean fell from 115.3 to 66.5 ms and the maximum from 2,671 to 1,203 ms. Bookmark extraction preserved the entry count on all 506 documents while moving the mean from 102 to 16.5 ms and the maximum from 4,453 to 1,379 ms.

One of the slowest pages contained 7,220 gradient objects. On five alternating trials of each mode, a single full-size raster took a median 1,658 ms. With desktop refinement enabled, the reader produced a complete lower-resolution raster at a median **614 ms** and the full 1,408-pixel raster at **2,159 ms**. Both passes share the parsed page. A regression test compares every pixel of the final result against direct rendering. Another page contained 433,611 drawing objects and spent most of its time parsing. It used the single-pass path.

Native text extraction across the full corpus averaged 1.85 ms per readable page. The 95th percentile was 4.39 ms and the maximum was 1,380 ms. On the five large PDFs, four contained the common search word. Their first matches appeared after 1–21 ms and their first complete scans took 1.58–3.41 seconds. One scanned book had no embedded text. Repeating the search in the same open documents took 0–10 ms with the bounded text cache.

The packaged Linux app also searched the five large PDFs through its Find panel. Four had matching text. Across three initial searches per matching file, the first actionable result appeared in **104 ms on average, 148 ms maximum**. The complete result count appeared in **787 ms on average, 2,063 ms maximum**. Repeating the same search completed in **103 ms on average, 194 ms maximum**. Each timing started at the Enter key and ended at the displayed results. All 24 first-result captures showed a matching page label.

### Expensive two-page spreads

Twelve PDFs with expensive single-page rasters were opened at the corresponding two-page spreads. Under concurrent load, each spread was tested three times per build. All values give mean / maximum in milliseconds.

| Operation | Mean / maximum |
| --- | ---: |
| Android 15, reopen activity before bitmap reuse | 2,538 / 8,791 |
| Android 15, reopen activity with bitmap reuse | 972 / 2,170 |
| Linux, jump to spread in running reader | 689 / 3,043 |
| Linux, reopen saved spread in new process | 1,018 / 3,167 |

The Android comparison alternated two builds on a 16 KiB page-size emulator. Reuse requires the same document revision, spread, zoom and viewport in a live process. The Linux checks waited for the final displayed pixels to match the reference spread. The [PDF latency issue](https://github.com/utrost/RustReader/issues/15) tracks the remaining expensive cases.

## Long chapters, illustrations and solid comics

- The EPUB parser read all 18,453 chapters in 309 local books. Comparisons against their earlier text and saved-location fingerprints verified the existing anchors. An illustration audit over 314 EPUB inputs counted 29,746 referenced images, deduplicated within each book. Archive-name recovery resolved four previously missing illustrations. Six references still pointed to absent data or to an HTML error page in place of an image. The five large CBZs contained 1,627 readable comic pages.
- A single 1,716,992-byte chapter reached 3,552 measured boundaries near its 90% location. Four fresh desktop layout contexts took 1.23–3.50 seconds to find the passage from scratch. Restoring the same boundaries from 25,668 bytes of position data took **1.64–1.85 ms**, including deserialization. These are pagination timings. Opening the file and drawing the window add time.
- Android now lays out long chapters in sections divided at paragraph boundaries. An Android 12 cold-open trial on a generated 12,000-paragraph EPUB improved from **2,869–3,701 ms** to **1,470–2,161 ms**. The reading-view test reconstructs every character across the boundaries, checks forward and backward image order, and restores chapter-wide anchors after changing type size.
- A 20,000-document Android state test measured the durable write for one position. The median fell from 36.86 ms in a single shared preferences file to 0.73 ms with a separate record per document.
- To test substantial CBRs, the same 337 scans from the largest CBZ were packed as stored and solid RAR5. Ten sampled page hashes matched the original CBZ bytes in both archives. For solid RAR, a sequence including forward turns, late jumps and revisits averaged **5,431 ms before** and **1,309 ms after** the streaming decoder and verified disk cache. The maximum fell from 17,245 to 7,407 ms. Reopened cached entries took 0.4–4.2 ms to retrieve. These times exclude image decoding.
- On the Android 8 emulator, jumping straight to the unseen final spread of that 750 MiB solid RAR took **40.7 seconds**. Its three subsequent activity reopens, including image decoding, took **1.41–1.92 seconds**. The initial jump must decompress preceding members in a solid archive. Both apps cap the shared comic-entry cache at 128 MiB.

## PDF metadata recovery

Some PDFs render normally but have cross-reference tables that a strict metadata parser cannot read. Opening Book details starts a recovery pass for these files. The panel remains usable while the pass reads the original open file, and page rendering uses a separate worker. Recovery can scan the entire PDF. Book opening and bookmark lookup keep their existing fast paths.

In the 506-PDF corpus, strict index opening succeeded on 163 files. Recovery opened the other 343, including 312 with embedded XMP packets. Across these 343 documents, finding the metadata packet or establishing its absence took 702 ms on average, with a 5,249 ms maximum under concurrent load.

## Reproduce the measurements

Build with the pinned PDF engine as described in the README. The following example emits per-page CSV for a full native PDF pass. Supply the library for the local platform. Omit `--all` for a short sample, or pass printed page numbers such as `1 20 44`. Add `--preview` before the page list to capture the first and final rasters separately.

```sh
cargo run --release --locked -p reader-pdf --example pdf-timings -- \
  target/release/libpdfium.so "/path/to/book.pdf" --all > pages.csv
```

Android's separate instrumentation package measures real navigation, spreads, reflow, touch gestures and resume. It includes a test file provider for opening seekable files and pipes. Test signatures, sample filenames, and commands are in the [Android guide](https://github.com/utrost/RustReader/blob/v0.2.0/android/README.md).

The release candidate exposed 6,262 additional metadata fields across 343 PDFs. The remaining 163 kept their previous field counts. The complete field list took 279 ms on average, with a 3,257 ms maximum. In the packaged interface, nine page turns across three recovery cases reached the reference page in 29–94 ms. Six turns reached the page while the panel still showed its loading indicator.

## Release regression checks

The Windows package check opens a three-page CBZ by itself and again with four earlier document windows open. It holds a normal read handle on the saved position across the first autosave, then releases it. The check verifies that the position is updated and that the red second page and blue third page appear side by side. Windows retries a saved-position replacement when another program temporarily holds the file.

The Android gesture suite replays two short taps whose hardware timestamps are 90 ms apart. It delays delivery of the second tap past the system double-tap timeout, as observed during an extended reading session. The check requires a single zoom on the original page. Separate checks cover single-tap page turns, stationary holds, pinch, and reopening a panned spread.
