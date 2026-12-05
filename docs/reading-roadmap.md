# Reading experience after 0.2.0

## Desktop work in progress after 0.3.0

| Issue | Available in the development branch | Remaining work |
| --- | --- | --- |
| [#18 · Repeat searches](https://github.com/utrost/RustReader/issues/18) | Find reuses extracted chapter and page text after reopening an EPUB or PDFium-backed PDF. The local cache fills during searches and checks file revision and entry integrity. | Android integration and measurements on the other target systems. |
| [#19 · PDF regions](https://github.com/utrost/RustReader/issues/19) | In **Extract**, choose the page of a spread and **Select rectangular region**. Drag on the preview or edit its four percentage bounds. Copy the rendered image, save a PNG, or copy embedded text with the current source-reference setting. | On-page and Android touch selection. |
| [#20 · Metadata editor](https://github.com/utrost/RustReader/issues/20) | **Book details → Edit metadata** previews a filename from the title, author and year. **Save edited copy** writes the entered title, author, publication year, ISBN and publisher to a new EPUB or PDF. An existing destination is protected. | In-place rename with reading-state migration, month precision and Android document-provider support. |
| [#21 · Scanned PDF text](https://github.com/utrost/RustReader/issues/21) | **Extract → Recognize page text (OCR)** runs local Tesseract for the chosen page in English or German. Copy the recognized text or run Find across embedded text and recognized scan pages. Install Tesseract and the desired language data on the desktop. | Word highlights, recognition of ranges, cancellation, reuse after reopening and Android. |
| [#22 · Multi-page quotations and export](https://github.com/utrost/RustReader/issues/22) | **Extract → Export text range** writes inclusive physical PDF pages or EPUB spine chapters in order. A scanned page contributes its recognized text or an explicit missing-text marker. | Continuous selection across boundaries, a single citation for the selected range and Android export. |

### Local search timings

One optimized Linux x64 run per book, measured from starting Find until the first result batch and until all results arrived. Each second search opened a fresh document handle and reused the first search’s disk cache. The operating system’s file cache remained warm. Document opening and UI painting are outside this measurement.

| Sample | Matches on both runs | First hit, empty cache | First hit, reopened | Full search, empty cache | Full search, reopened |
| --- | ---: | ---: | ---: | ---: | ---: |
| 389-page PDF | 388 | 3.85 ms | 0.15 ms | 643.63 ms | 12.26 ms |
| EPUB | 359 | 1.09 ms | 0.20 ms | 20.06 ms | 4.11 ms |

To repeat with a local book, set `RUSTREADER_SEARCH_BOOK` and `RUSTREADER_SEARCH_TERM` to a file and a term present in it. For PDFs, place the platform PDFium library in `target/release`.

```sh
cargo test --release --bin rustreader reopened_search_timings -- --ignored --nocapture
```

## Highest priorities

1. **Find a passage quickly in the open EPUB or PDF.** Version 0.3.0 searches from the current chapter or page, wraps once, and lets the reader open a match while the search continues. It keeps a bounded in-memory text cache for repeat searches. Plain phrases now cross line breaks and match discretionary word breaks. Optional regular expressions run against the original section text, and selecting a PDF result highlights its matched glyph range.
2. **Take useful content out of the book.** Copy a selected passage with an optional source reference, or save chapter text, page text, original EPUB illustrations and embedded PDF images. A PDF page can also be saved as PNG for charts and scans. The development branch adds region selection and range export.

These priorities concern the open file. Books open directly from their folders, with local reading positions and preferences.

## Earlier reading milestones

| Order | What the reader gains | How to tell it works |
| --- | --- | --- |
| 1. Save a place and get back | Add, name, revisit and remove personal bookmarks in EPUB, PDF, CBZ and CBR. Offer **Back to reading position** after a jump from Contents, Find or a bookmark. Extend the existing EPUB footnote return behavior. | Mark a passage, jump to a reference, then go back in one action. Reopen after changing type size and land on the marked sentence. A marked comic page opens on the correct side of its spread. |
| 2. Make long reading sessions comfortable | Extend EPUB’s **Aa** controls with font family, line spacing and margins. Add light, sepia and dark appearances for desktop and LCD tablets, and retain a high-contrast choice for BOOX. Give desktop readers a keyboard-accessible view that hides the controls. | Set a device default in an English novel, open a German novel, then override the margins for that book. Changing any setting keeps the current passage visible. On BOOX, controls remain distinguishable in grayscale. |
| 3. Work with a passage | Support text selection by mouse or touch, followed by Copy, Highlight and Add note. Start with EPUB. Add PDFs with an embedded text layer once selection follows page coordinates through zoom and rotation. Provide a per-book notes list and Markdown export with title, author and location. | Highlight a German sentence, change type size, and jump back to the same words from its note. Export the quotation and location. Scanned pages and comics can use page bookmarks with a note. |
| 4. Navigate illustrated books and comics | Add an on-demand thumbnail strip for PDFs and comics. Allow single pages in portrait and spreads in landscape as a per-book choice. Add right-to-left comic order and let readers change which pages pair when a scan includes an extra cover. | Find a diagram visually on the 11-inch tablet, rotate it and keep the same page. Open a manga spread, turn forward in reading order, and reopen with the same pairing. Generate thumbnails around the visible part of the strip. |

## Development build

| Milestone | Implemented on desktop and Android |
| --- | --- |
| Save a place and get back | Named per-book bookmarks, individual pages within spreads, and a return stack for Contents, Find, links and saved places. A fixed-layout return restores the zoom and pan as well as the page. |
| Reading comfort | Size, font family, line spacing, margins, light, sepia, dark and high contrast. Device defaults and book overrides retain the EPUB passage. EPUB figures appear within the text, and Light appearance honors publisher text colors and solid backgrounds. Desktop F9 toggles the reading controls. |
| Work with a passage | EPUB mouse and touch selection, embedded PDF text selection, copy, persistent highlights and notes. Page notes work on comics and scanned PDFs. Markdown export includes the available author metadata. Selections span lines within one displayed page. |
| Illustrated books and comics | On-demand page thumbnails, automatic landscape spreads, adjustable first-page pairing and right-to-left comic navigation. The source page number stays stable across these layout changes. |

The [desktop guide](../README.md#reading-tools-in-the-development-build) and [Android guide](../android/README.md#reading-tools-in-the-development-build) describe the controls. Source changes are local to the development build until the next release.

## Nonfiction navigation and book progress

| Feature | Development build |
| --- | --- |
| Internal PDF references and printed page numbers | Click or tap a linked footnote or contents entry, including a reference on the same page. Go to a printed label or an explicit file page. Back restores the source page, zoom and pan. |
| Book-wide EPUB progress | The footer combines chapter navigation with a layout-independent estimate. The reader weights spine entries by the uncompressed size of their chapter files and treats standalone illustrations as single reading stops. It reads sizes in the background without laying out the rest of the book. |

## Backlog

- **English and German word lookup.** Use an installed dictionary where available and open the definition without losing the passage.
- **Accessibility and read-aloud.** Check keyboard and screen-reader access, then add offline EPUB narration with system voices and sentence-level resume.

## What has been checked

The development build passed 43 Rust tests, including five using the bundled PDF engine. The PDF fixtures cover selection on a rotated page, direct and named internal links, and Roman, decimal, duplicate and prefixed page labels.

| Environment | Focused reader checks |
| --- | --- |
| Linux x64 desktop | Created, renamed and removed EPUB bookmarks. Reopened at a saved passage after reflow, returned from a jump, and exported the selected German text and note through Save As. Checked PDF selection, comic thumbnails, cover pairing and right-to-left page turns in a real reader window. |
| Android 15 tablet emulator, x86-64 | Created and reopened a passage note, exported it with the Android document picker, and returned from EPUB and PDF search. Marked the second page of PDF and CBR spreads. Checked thumbnail navigation, rotation, comic reading direction and restoration of a zoomed viewport. |

On Linux and the Android emulator, a printed `1` opened the third file page and `#1` opened the cover. The Android same-page footnote check compared the magnified reading area before the jump and after Back. EPUB progress held across a Linux window resize, an Android rotation and reopening on both systems. Reopening at the end restored 100%.

Clipboard checks on Linux and the Android emulator pasted EPUB and PDF quotations with the option off, with it on, and after reopening the reader. They checked author names, ISBN, chapter titles and printed page labels. The Linux reader also copied each side of a two-page PDF spread and an EPUB passage without publisher page numbers.

Search and extraction checks used short fixtures on Linux x64 and an Android 15 emulator. Searches started in the open section. Files saved through the system pickers included UTF-8 text, a byte-for-byte copy of an EPUB illustration and a nested PDF image whose dimensions and pixel colors matched the source.

Windows x64, Apple silicon macOS and physical BOOX and tablet checks are pending for these changes. Physical checks should include grayscale control contrast on the BOOX and touch selection near the edge of a spread on the tablet. The [device roadmap](https://github.com/utrost/RustReader/issues/4) tracks hardware validation. The [0.2.0 performance report](performance-0.2.0.md) remains the baseline.

Familiar interaction patterns include Kobo’s reading settings, Apple Books’ selectable highlights and notes, and YACReader’s right-to-left comic navigation. [Kobo typography](https://help.kobo.com/hc/en-us/articles/360017639913-Adjust-font-size-and-change-the-font-style-on-your-Kobo-eReader) · [Apple Books annotations](https://support.apple.com/en-asia/guide/books/ibks3975f128/mac) · [YACReader reading modes](https://www.yacreader.com/features)
