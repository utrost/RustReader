# Reading experience after 0.2.0

## RustReader 0.6.0

| Reading task | Available on desktop and Android |
| --- | --- |
| Read a tightly cropped page | View offers automatic content bounds, adjustable margins and full-page viewing for PDFs and comics. |
| Find and quote a phrase | A plain-text query can span two consecutive PDF pages or EPUB chapters. The result identifies both sections. |
| Use a figure or a note elsewhere | Copy a figure, caption and citation together. Export local PDF highlights and comments to an annotated copy. |
| Read a bilingual book | Look up selected English and German words using an installed dictionary or local dictionary files. |
| Open a remote book | Browse one Nextcloud folder at a time and download the selected book to a chosen device folder. Local copies retain their reading positions. |

The [performance report](performance-0.6.0.md) covers the 506-PDF metadata comparison and the targeted spread timings. The [device checklist](android-device-check.md) covers the remaining BOOX and tablet checks.

## RustReader 0.5.0

- [PDF selection](https://github.com/utrost/RustReader/issues/24) starts on the page with a mouse drag or a long press. Android offers selection handles and a contextual menu. A missed selection can start offline OCR.
- [Reader navigation](https://github.com/utrost/RustReader/issues/25) groups commands under Navigate, Find, View and More. The PDF page counter opens the page picker.
- [Continuous vertical reading](https://github.com/utrost/RustReader/issues/26) stacks PDF or comic pages in reading order. A bounded window of nearby pages follows the reader through the document. Each file remembers its layout.

## RustReader 0.4.0

| Issue | Desktop and Android features | Verification still due |
| --- | --- | --- |
| [#18 · Repeat searches](https://github.com/utrost/RustReader/issues/18) | Find caches the text of searched EPUB chapters and PDF pages for the current file revision. Search the whole book, one section or an inclusive page or chapter range. F3 wraps within the selected range. Save recurring queries with their filters and scope per book. Copy the original matched text, its EPUB paragraph or its PDF lines directly from a result. Android uses the open descriptor and a local provider identity. Stream-only provider copies use session caching. | Timings on physical Android hardware and other desktop systems. |
| [#19 · PDF regions](https://github.com/utrost/RustReader/issues/19) | Draw on the reading page, drag crop handles, or enter four percentage bounds for either side of a spread. The center handle moves the crop. A focused preview supports arrow-key movement and Shift+arrow resizing. Copy a PNG image, save it, or copy text with the optional source reference. The preview gives exact output dimensions and remembers image detail up to a 4,096-pixel page edge. Recognized words are available on scanned pages. | BOOX and tablet touch checks. |
| [#20 · Metadata editor](https://github.com/utrost/RustReader/issues/20) | **Book details → Edit metadata** previews a filename and saves an edited EPUB or PDF copy. Optional **Review changes** lists changed fields, separate credit sources, additions and removals. Publication dates accept year, month or day precision. Desktop can also replace the open file after verifying the edited fields. Renaming through the editor keeps the book’s position and annotations. On Android the rename action appears for writable documents whose provider supports it. | Physical device checks with additional file providers. |
| [#21 · Scanned PDF text](https://github.com/utrost/RustReader/issues/21) | **Extract → Recognize scanned pages** runs English or German OCR on demand. Choose a page or range, cancel a job, find the recognized words, or copy text with its source. Word positions and text can be reused after reopening. Desktop detects installed Tesseract languages and lets you choose its executable and language-data folder in OCR setup. Android includes both language models for offline use. | Physical device performance and battery measurements. |
| [#22 · Multi-page quotations and export](https://github.com/utrost/RustReader/issues/22) | Choose a PDF page range or EPUB chapter range under **Extract**. Select a passage across boundaries and copy it with a single start/end citation, or stream the inclusive range to a UTF-8 text file. Long exports show the physical section and progress within the selected range. On desktop, progress and cancellation remain available in focus mode. Text exports identify missing text layers. | Physical device selection and clipboard checks. |

On desktop the toolbar keeps Find, Contents, Extract and Book details visible. View holds PDF and comic zoom, spread layout and thumbnails. More holds reading options, page actions and keyboard help. A plain Find query of two or more characters starts after a short pause. Enter also starts one-character and regular-expression searches. Closing Find pauses a running desktop search. Reopening resumes it. Android puts the query, regex switch, count and results in one dialog and keeps the selected result when returning to the book. A tablet emulator check found all 250 occurrences on a single dense PDF page across two result batches.

When a PDF search encounters pages without searchable text, Find offers offline recognition for the affected page range. English, German and bilingual recognition are available. Completing recognition refreshes the open query. The Android emulator and Linux desktop both found two occurrences in a mixed PDF after the image-only page was recognized. A separate fixture has a selectable running header above a scanned body on the same page. Both readers found the body after recognition, switched back to the embedded header on request, and restored the chosen source after reopening. Text export, region copy and selection use the active source.

The metadata editor reads back each saved field, including separate creator and contributor occurrences. Language and subject rows keep each source occurrence separate. Editing one retains its XML qualifiers. PDF subject edits preserve both the Info and XMP keyword strings. Cancelling the Android destination picker reopens the edited form. A comma in a source name stays part of that name. EPUB creators, editors and translators retain their role refinements. PDF Info author and XMP creator entries remain individually inspectable. Matching author entries update together. The filename preview offers title-first, author-first, surname-first and title-only formats and includes the year when available. An optional validated ISBN suffix distinguishes editions, and **Copy filename** copies the current preview. These choices are saved on the device. Desktop flags occupied filenames. **Save edited copy → Save here** places a new file in the book’s folder. The copy name is editable, and Enter confirms it. **Choose location** opens the system file chooser. If an untitled scan has no generated filename, the editor uses the source name with an “edited” suffix. An EPUB ISBN that serves as its package identifier is read-only. Renaming through the editor keeps positions and annotations. On Android the provider determines rename availability and whether the system picker must renew access.

The four privately supplied editions were edited as copies and reopened on Linux. The checks changed subjects and added a language to all four editions, including copies with previously absent fields. For both PDFs, page counts, text and pixels on the first, middle and last pages matched the originals. All non-package members in the two EPUBs retained their sizes and CRCs. On an Android 15 emulator, an edited EPUB saved through the system picker contained the changed editor, an additional translator and the original author entries.

On Linux and the Android 15 emulator, cancelling a 480-chapter EPUB export kept the current passage and left no partial output. A subsequent two-chapter export preserved the chapter order and German text. A keyboard-only check on both systems exported PDF pages 42–48 through the native file chooser and marked the missing text on page 45. On Android, a crop of a rotated two-column PDF pasted into a second app as a 2,159 × 1,804 PNG with its chart annotation intact. Copy text from the same rectangle included the caption and excluded the adjacent column.

Android 12 emulator checks reopened saved Find queries for an EPUB and PDF, including their case filter and scope. A separate app pasted the exact match, an EPUB paragraph and the matching PDF lines, with source references both on and off. The rotated chart crop pasted at the predicted 2,159 × 1,804 pixels. Offline recognition found a German scanned paragraph underneath a selectable header and restored the chosen text layer after reopening. A system-picker check saved edited EPUB and PDF copies and independently read back their languages and subjects. At 150% system text in an 820 × 430 dp landscape window, the range picker accepted numeric keyboard input, rejected reversed bounds and copied pages 44 and 46 with a single citation and a separate missing-text notice for page 45. The bilingual OCR controls remained reachable. In the same landscape configuration, Find accepted a phrase through the software keyboard and supported an immediate second query after clearing. The metadata editor also retained a typed title through review and back. A separate export check hid preparation progress, turned the page, then reopened progress through Extract and cancelled the job. The cancelled export left no new temporary output.

The 0.4.0 feature branch passed 83 Rust workspace tests, five PDFium integration tests, four additional extraction and OCR checks, and one acceptance test covering the four supplied editions. Linux and the Android 12 emulator each saved an author-only edit to an untitled PDF. Independent PDF tools read back the author and compared the page text with the original.

For a short local crop benchmark, run the packaged PDFium timing example with `--crop`. It measures rasterization and PNG encoding separately at all three image sizes.

```sh
cargo run --release -p reader-pdf --example pdf-timings -- target/release/libpdfium.so tests/fixtures/region-layout.pdf --crop 1 2
```

On Linux x64, the 4,096-pixel detail setting took 12.60 ms on the upright chart and 17.36 ms on the rotated chart to rasterize the selected rectangle and encode its PNG. These are one measurement per orientation on the small fixture. Clipboard transfer and display are outside the timing.

### Local search timings

One optimized Linux x64 run per book, measured from starting Find until the first result batch and until all results arrived. Each second search opened a fresh document handle and reused the first search’s disk cache. The operating system’s file cache remained warm. Document opening and UI painting are outside this measurement.

| Sample | Matches on both runs | First hit, empty cache | First hit, reopened | Full search, empty cache | Full search, reopened |
| --- | ---: | ---: | ---: | ---: | ---: |
| 389-page PDF | 388 | 3.85 ms | 0.15 ms | 643.63 ms | 12.26 ms |
| EPUB | 359 | 1.09 ms | 0.20 ms | 20.06 ms | 4.11 ms |

A paired check using the same English term (`language`) and two editions returned identical counts on Linux x64 and the Android 15 x86_64 emulator. Each row represents one empty-cache and one reopened-cache scan. On Android this times the native Find batch calls and result decoding, with a freshly opened handle and an isolated text cache. The EPUB and PDF ran on the same emulator. On Linux this times the desktop Find worker. Opening, painting the result list and navigating to a hit are outside these numbers.

| Platform | Sample | Matches | First hit, empty | First hit, reopened | Full scan, empty | Full scan, reopened |
| --- | --- | ---: | ---: | ---: | ---: | ---: |
| Linux x64 | 389-page PDF | 517 | 9.2 ms | 0.34 ms | 805 ms | 18 ms |
| Android 15 emulator | 389-page PDF | 517 | 60 ms | 1.0 ms | 4,141 ms | 102 ms |
| Linux x64 | EPUB | 359 | 8.9 ms | 1.77 ms | 52 ms | 10 ms |
| Android 15 emulator | EPUB | 359 | 15 ms | 4.8 ms | 1,435 ms | 134 ms |

The emulator's first full PDF scan exceeded two seconds. Its first matching page was available in 60 ms. The same short paired check can run on BOOX and tablet hardware with the 0.4.0 benchmark kit.

PDFium now reuses recently read 64 KiB blocks across absolute seeks, bounded to 512 KiB per reader handle. On the same 389-page PDF, a Linux trace of the paired search counted 2,719 positional file reads before and 39 after. A separate before/after pair on the already-running Android 15 emulator found the same 517 passages. The first match went from 17.3 to 14.3 ms, the full empty-cache search from 1,084 to 839 ms, and the reopened search from 39.9 to 32.0 ms. These are individual runs with a warm OS file cache. The freshly started emulator timings above illustrate the variation.

To repeat with a local book, set `RUSTREADER_SEARCH_BOOK` and `RUSTREADER_SEARCH_TERM` to a file and a term present in it. For PDFs, place the platform PDFium library in `target/release`.

```sh
cargo test --release --bin rustreader reopened_search_timings -- --ignored --nocapture
```

On Linux and the Android 15 tablet emulator, a backward drag from the right PDF page to the left copied the passage in reading order with one source reference covering both pages. The saved highlight reopened on pages 2–3 in a new reader process. A separate Android system-picker test renamed an EPUB, renewed the file grant and reopened the same bookmark from the launcher.

The Android clipboard check used a second app to paste a 25% × 50% region. It decoded a 512 × 1,024 PNG with the expected color. On a rotated page at the 4,096-pixel detail setting, the preview and pasted PNG both measured 2,159 × 1,804 and retained a stamped annotation. On Linux, moving and resizing the crop by mouse and keyboard produced a 1,245 × 1,285 image that exactly matched the preview.

For EPUBs, **Extend selection** and **Finish selection** pick the endpoints directly in the book or through the keyboard page actions. They work across chapter boundaries. The selection preview gives the source location and reports any intervening sections without text. Stored highlights keep separate text ranges for each chapter.

## Highest priorities

1. **Find a passage quickly in the open EPUB or PDF.** Version 0.3.0 searches from the current chapter or page, wraps once, and lets the reader open a match while the search continues. It keeps a bounded in-memory text cache for repeat searches. Plain phrases now cross line breaks and match discretionary word breaks. Optional regular expressions run against the original section text, and selecting a PDF result highlights its matched glyph range.
2. **Take useful content out of the book.** Copy a selected passage with an optional source reference, or save chapter text, page text, original EPUB illustrations and embedded PDF images. A PDF page can also be saved as PNG for charts and scans. Version 0.4.0 adds region selection and range export.

These priorities concern the open file. Books open directly from their folders, with local reading positions and preferences.

## Earlier reading milestones

| Order | What the reader gains | How to tell it works |
| --- | --- | --- |
| 1. Save a place and get back | Add, name, revisit and remove personal bookmarks in EPUB, PDF, CBZ and CBR. Offer **Back to reading position** after a jump from Contents, Find or a bookmark. Extend the existing EPUB footnote return behavior. | Mark a passage, jump to a reference, then go back in one action. Reopen after changing type size and land on the marked sentence. A marked comic page opens on the correct side of its spread. |
| 2. Make long reading sessions comfortable | Extend EPUB’s **Aa** controls with font family, line spacing and margins. Add light, sepia and dark appearances for desktop and LCD tablets, and retain a high-contrast choice for BOOX. Give desktop readers a keyboard-accessible view that hides the controls. | Set a device default in an English novel, open a German novel, then override the margins for that book. Changing any setting keeps the current passage visible. On BOOX, controls remain distinguishable in grayscale. |
| 3. Work with a passage | Support text selection by mouse or touch, followed by Copy, Highlight and Add note. Start with EPUB. Add PDFs with an embedded text layer once selection follows page coordinates through zoom and rotation. Provide a per-book notes list and Markdown export with title, author and location. | Highlight a German sentence, change type size, and jump back to the same words from its note. Export the quotation and location. Scanned pages and comics can use page bookmarks with a note. |
| 4. Navigate illustrated books and comics | Add an on-demand thumbnail strip for PDFs and comics. Allow single pages in portrait and spreads in landscape as a per-book choice. Add right-to-left comic order and let readers change which pages pair when a scan includes an extra cover. | Find a diagram visually on the 11-inch tablet, rotate it and keep the same page. Open a manga spread, turn forward in reading order, and reopen with the same pairing. Generate thumbnails around the visible part of the strip. |

## Earlier desktop and Android features

| Milestone | Implemented on desktop and Android |
| --- | --- |
| Save a place and get back | Named per-book bookmarks, individual pages within spreads, and a return stack for Contents, Find, links and saved places. A fixed-layout return restores the zoom and pan as well as the page. |
| Reading comfort | Size, font family, line spacing, margins, light, sepia, dark and high contrast. Device defaults and book overrides retain the EPUB passage. EPUB figures appear within the text, and Light appearance honors publisher text colors and solid backgrounds. Desktop F9 toggles the reading controls. |
| Work with a passage | EPUB mouse and touch selection, embedded PDF text selection, copy, persistent highlights and notes. Page notes work on comics and scanned PDFs. Markdown export includes the available author metadata. Selections span lines within one displayed page. |
| Illustrated books and comics | On-demand page thumbnails, automatic landscape spreads, adjustable first-page pairing and right-to-left comic navigation. The source page number stays stable across these layout changes. |

The [desktop guide](../README.md#new-in-040) and [Android guide](../android/README.md#reading-tools-in-050) describe the controls.

## Nonfiction navigation and book progress

| Feature | Desktop and Android |
| --- | --- |
| Internal PDF references and printed page numbers | Click or tap a linked footnote or contents entry, including a reference on the same page. Go to a printed label or an explicit file page. Back restores the source page, zoom and pan. |
| Book-wide EPUB progress | The footer combines chapter navigation with a layout-independent estimate. The reader weights spine entries by the uncompressed size of their chapter files and treats standalone illustrations as single reading stops. It reads sizes in the background without laying out the rest of the book. |

## Backlog

- **Accessibility and read-aloud.** Check keyboard and screen-reader access, then add offline EPUB narration with system voices and sentence-level resume.

## Earlier reading-tools verification

The earlier reading-tools build passed 43 Rust tests, including five using the bundled PDF engine. The PDF fixtures cover selection on a rotated page, direct and named internal links, and Roman, decimal, duplicate and prefixed page labels.

| Environment | Focused reader checks |
| --- | --- |
| Linux x64 desktop | Created, renamed and removed EPUB bookmarks. Reopened at a saved passage after reflow, returned from a jump, and exported the selected German text and note through Save As. Checked PDF selection, comic thumbnails, cover pairing and right-to-left page turns in a real reader window. |
| Android 15 tablet emulator, x86-64 | Created and reopened a passage note, exported it with the Android document picker, and returned from EPUB and PDF search. Marked the second page of PDF and CBR spreads. Checked thumbnail navigation, rotation, comic reading direction and restoration of a zoomed viewport. |

On Linux and the Android emulator, a printed `1` opened the third file page and `#1` opened the cover. The Android same-page footnote check compared the magnified reading area before the jump and after Back. EPUB progress held across a Linux window resize, an Android rotation and reopening on both systems. Reopening at the end restored 100%.

Clipboard checks on Linux and the Android emulator pasted EPUB and PDF quotations with the option off, with it on, and after reopening the reader. They checked author names, ISBN, chapter titles and printed page labels. The Linux reader also copied each side of a two-page PDF spread and an EPUB passage without publisher page numbers.

Search and extraction checks used short fixtures on Linux x64 and an Android 15 emulator. Searches started in the open section. Files saved through the system pickers included UTF-8 text, a byte-for-byte copy of an EPUB illustration and a nested PDF image whose dimensions and pixel colors matched the source.

GitHub Actions also opens packaged books on Windows x64 and Linux x64 and uses the Finder document handler on Apple silicon macOS. Manual Windows and Mac interaction checks and physical BOOX and tablet checks remain open. Physical checks should include grayscale control contrast on the BOOX and touch selection near the edge of a spread on the tablet. The [device roadmap](https://github.com/utrost/RustReader/issues/4) tracks hardware validation. The [0.2.0 performance report](performance-0.2.0.md) remains the baseline.

Familiar interaction patterns include Kobo’s reading settings, Apple Books’ selectable highlights and notes, and YACReader’s right-to-left comic navigation. [Kobo typography](https://help.kobo.com/hc/en-us/articles/360017639913-Adjust-font-size-and-change-the-font-style-on-your-Kobo-eReader) · [Apple Books annotations](https://support.apple.com/en-asia/guide/books/ibks3975f128/mac) · [YACReader reading modes](https://www.yacreader.com/features)
