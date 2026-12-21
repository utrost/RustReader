# RustReader

RustReader opens EPUBs, PDFs and CBZ/CBR comics directly from your folders on Windows, Apple silicon Macs, Linux and Android. Double-click a book on desktop or open it from your Android file manager. The next time you open it on that device, you return to the same passage or page.

![RustReader on Linux showing search results beside an illustrated German PDF about forest soil](docs/screenshots/pdf-search.png)

*RustReader searching the sample field guide Der Waldboden. Select a result to see it highlighted on the page.*

**0.11.0.** On desktop, PDF text highlights as you drag the cursor across it. On desktop and Android, select an EPUB or PDF quotation and append it to a linked note in Nextcloud Library after reviewing the citation and return link. This requires an owned, paired book, a compatible Library server and the linked-notes device permission. [Linked-note setup](docs/library-passage.md#send-a-quotation-to-a-linked-note)

**New in 0.10.0.** Browse private lists and shelves in Nextcloud Library, search the current catalogue and download a book for offline reading. After pairing an edition, publish or pull a reading place on Android and desktop. [Reading-place setup](docs/library-passage.md)

On desktop, **Continue reading** opens the most recent book at its saved chapter or page. The start window also lists up to four other recent books. In **Find**, open **Filters** to change the scope or use regular expressions, case matching and whole words. Active filters remain visible when collapsed. Selecting EPUB or PDF text places its actions beside the passage. In **Book details → Edit metadata → Review changes**, choose **Save to open book** or **Save edited copy…** directly from the comparison.

On Android, opening a Find result shows previous and next match controls on the reading page. Tap the count to return to the result list. EPUB pages expose paragraphs, headings and links to TalkBack. **More → Read aloud…** reads EPUB text with an installed offline voice and remembers the current sentence when paused.

**New in 0.8.0.** Open multiple books in desktop tabs. Inactive tabs release their renderers and restore your reading position when selected. **More → Recent books…** remembers ten books on desktop and Android and follows in-app renames. **View → Auto-crop margins** fits PDFs and comics to their content. RustReader now uses AGPL-3.0-only.

**New in 0.7.0.** Save EPUB and PDF metadata to the open book on writable Android storage or desktop. The filename dropdown includes a surname-first format. Sync an edited local copy back to Nextcloud and optionally rename the remote file to match. RustReader checks for server changes and filename collisions.

**New in 0.6.0.** Find a phrase across two PDF pages or adjacent EPUB chapters. Fit a PDF or comic to its printed content, look up a selected word offline, copy a figure with a caption and citation, or export highlights and comments to a new PDF. **More → Open from Nextcloud** browses one remote folder at a time and opens a local copy in your chosen download folder.

**New in 0.5.0.** Open **View → Continuous vertical** to scroll through a PDF or comic with one page below the next. Drag across PDF text on desktop or hold a word on Android to copy, highlight or add a note. **Navigate** groups contents, thumbnails and saved places. **More** contains book details, extraction and settings. The page counter opens page navigation.

Version **0.4.0** adds repeat-search caching, case and whole-word filters, PDF region extraction, local English/German OCR with word highlights, metadata editing and filename previews, and selection and export across page or chapter boundaries. For a PDF page whose header is selectable but whose body is scanned, choose **Recognize text in page images** from an empty Find result. A 389-page PDF returned 517 matches in 839 ms on an already-running Android 15 emulator, with the first match available in 14 ms. Reopening reduced the full search to 32 ms. On a freshly booted emulator, the same search took 4.14 s, with the first match available in 60 ms. These are individual runs. [Search measurements](docs/reading-roadmap.md#local-search-timings)

## Install

Download the package for your system from [GitHub Releases](https://github.com/utrost/RustReader/releases/latest). Extract desktop archives before launching. The packages include their PDF engine and comic decoder.

| System | Package | First launch |
| --- | --- | --- |
| Windows 10 or newer, x64 | `RustReader-windows-x86_64.zip` | Open `rustreader.exe` in the extracted folder. |
| Apple silicon Mac, macOS 13 or newer | `RustReader-macos-arm64.zip` | Move RustReader.app to Applications and open it. |
| Linux x86-64, glibc 2.39 or newer | `RustReader-linux-x86_64.tar.gz` | Run `./rustreader` in the extracted folder. Built on Ubuntu 24.04. |
| Android 8.0+ · ARM64 or x86-64 | `RustReader-android.apk` | Open the signed APK and allow installation from the downloading app if prompted. |

The Windows package links the Visual C++ runtime statically. Windows ships an unsigned executable. The Mac app is ad-hoc signed and unnotarized. The operating system may ask you to approve the first launch. Keep the executable, PDF library and notices together.

## Switch books

**More → Recent books…** lists the ten most recently used books on this device. Choose a book to return to its saved place. RustReader records successful opens and keeps this history locally.

On desktop, **Open book…**, dropping files onto the window, or passing several paths on the command line opens books in tabs. Use **Ctrl+Tab** and **Ctrl+Shift+Tab** to switch, and **Ctrl+W** (**⌘W** on Mac) to close the active book. The tab strip appears when a second book opens. Opening a book from the file manager can launch a separate reader window. Android offers the recent list in both the EPUB and fixed-page reader.

Only the visible desktop tab keeps its reader loaded. Switching tabs saves the outgoing passage or page, zoom and scroll position and releases its document and rendering caches. Selecting it again reopens the file in the background. The current book stays visible until the next one opens successfully. Work you started, such as OCR or an export, can keep the resources it needs until it finishes.

Renaming a book from the metadata editor updates its history entry. After a rename in a file manager, open the book at its new location once. Desktop recognizes the same file on the same filesystem. On Android this depends on the identity and access granted by the document provider. If access expires, choose the book again in the system picker. A copy on a different drive or a new provider may have its own reading position.

## Reading and research

- **View → Auto-crop margins** trims PDF and comic borders and fits the result to the screen width in one action. It is called **Fit to content** in v0.7.0. PDFs use already measured, same-size adjacent pages to keep a short column from growing unexpectedly. Comics are cropped one page at a time. Choose **Show full page** to restore the page edges and fit the whole sheet. RustReader remembers the setting for each book.
- **Find** can match a plain-text phrase across a page or chapter boundary. The result shows both locations. Opening it highlights the passage, and **Copy match** uses the source-reference preference. Regular expressions run within each page or chapter.
- **Look up** opens from a selection. Choose an English and a German dictionary separately. Supported local files include StarDict ZIP archives and UTF-8 text with a headword, a tab, and its definition on each line. These files work offline.
- **Copy figure with source** is in PDF region extraction. Select the image on its page, review the nearby caption, then edit the caption and copy. Rich-text clipboard destinations that accept embedded images can receive the image, caption and citation together. Plain-text destinations receive the caption and citation.
- **Save annotated PDF copy** exports saved PDF highlights and notes from **Notes & highlights**. The copy can be opened in another PDF viewer. Your local reading notes and the original book remain available.
- **Open from Nextcloud** uses your personal HTTPS WebDAV URL from Nextcloud's Files settings, your username and an app password. On first setup, **Check connection** verifies that the address accepts WebDAV over trusted HTTPS before you enter credentials or choose a download folder. RustReader lists the current folder and downloads the book you select. Reopening an unchanged download checks its contents before reuse. An edited local copy is preserved when a new one is downloaded. Saved passwords use the OS credential store. The downloaded book opens from your file manager offline.
- **Browse Library catalogue** is available inside **Open from Nextcloud** on Android and desktop. Register the account’s app password for OPDS under **Library → Personal settings → Reading apps**. Browse books, authors, series, genres, private lists or shared shelves. Search inside a list or shelf, or use the catalogue home to search all your books. **Next page** loads more results. Select a publication to see its author, request its cover, or download it. Reopen downloads offline from Recent books or the download folder. Opening through the catalogue checks current access again.
- **Open file link** accepts a Nextcloud internal link ending in `/f/123`. On desktop paste it into **Nextcloud file link** after connecting. On Android choose **Open file link…** in the folder list. From Library book details, choose **Open in RustReader**, check the link and account, and select **Open link**. RustReader requests the selected book directly. On first use, enter the WebDAV account details and choose a download folder.
- RustReader checks access before opening a remote book, even when it already has a local copy. A move or rename on the server keeps the same download, page and history entry when the Nextcloud file ID, revision and local contents match. A replacement at the old location gets a separate entry. Downloads from older RustReader versions gain their file-ID association the next time you open them at their original remote location.
- **Upload edited book to Nextcloud** is a manual action in **More**. Select the original remote book in the same account and download folder. If you renamed or saved a separate copy locally, use **Choose edited file**. Confirm **Upload file** to upload changes. Select **Also rename on Nextcloud** to use the local filename in the same remote folder. RustReader checks the downloaded revision and refuses a conflicting rename. An upload can succeed before a rename is declined. The confirmation result tells you which operation completed. Sync transfers the selected file. Device-local reading positions and notes stay on the device.

## Benchmarks

**Desktop tab memory (0.8.0).** Five PDFs and five EPUBs occupied 2.87 GB on disk, with individual files ranging from 56 to 608 MB. After visiting every tab on Linux x86-64 with software OpenGL, the reader used **244 MiB resident** and held one book file open. The previous tab implementation used **319 MiB** and held all ten open in the same workload. A fresh process showing the final book alone used **133 MiB**. These are end-of-run process RSS readings from `/proc/PID/smaps_rollup`. Peak memory during rendering depends on the page and zoom level.

**0.6.0 PDF checks.** Reopening twelve expensive spreads in a fresh process averaged **375 ms on Linux** (760 ms maximum) and **777 ms on the Android 12 emulator** (960 ms maximum). On first visits, two emulator jumps exceeded two seconds, with a 4.47 s maximum. Complete metadata extraction across 506 PDFs averaged **1.11 ms** with a **17.48 ms** maximum. [Test conditions and distributions](docs/performance-0.6.0.md)

In the **0.2.0 release baseline**, opening a large EPUB averaged **250 ms** on Linux. A PDF averaged **410 ms**, and reopening its saved spread averaged **464 ms**. Each cell below shows **mean / maximum in milliseconds** across five large books per format and three trials per book. Each open and reopen started a new reader process on Ubuntu 24.04 with a Core i5-9500, software graphics and OS file caches enabled.

| Linux reader operation | EPUB (265–503 MiB) | PDF (182–580 MiB) | CBZ (270–747 MiB) |
| --- | ---: | ---: | ---: |
| Open the first reading page | 250 / 512 | 410 / 743 | 400 / 600 |
| Jump to page 20 | — | 281 / 635 | 304 / 658 |
| Show pages 20–21 as a spread | — | 231 / 432 | 160 / 398 |
| Reopen the saved passage or spread | 242 / 542 | 464 / 1,322 | 374 / 679 |

**Search.** A complete common-word EPUB search averaged **52 ms** (117 ms maximum). In the packaged Linux PDF reader, four of the five books contained the search word. Their first selectable result appeared in **104 ms** on average (148 ms maximum). All results appeared in **787 ms** on average (2,063 ms maximum). These baseline measurements used plain-text queries.

**Android.** On an Android 12 x86-64 emulator, opening from a file provider after force-stopping the reader took **1,357 / 1,778 ms** for EPUB, **1,633 / 2,535 ms** for PDF and **1,661 / 2,310 ms** for CBZ (mean / maximum). The [physical BOOX 0.9.0 results](docs/android-device-check.md#physical-boox-results-for-090) cover EPUB, PDF and CBZ. On a physical Lenovo tablet running 0.11.0, a 191 MB scanned PDF reached final resolution in **263 / 377 ms** for the cover and **133.5 / 145.1 ms** for the first jump to pages 20–21, measured from inside the reader process. Across five large PDFs and five large CBZs, all 150 open, jump, spread and resume operations finished within **454 ms**. [Lenovo PDF and comic results](docs/android-device-check.md#physical-lenovo-tablet-results-for-0110). The full report includes running-process measurements and slower cases such as complex PDF spreads and first seeks into solid RAR comics. [0.2.0 benchmark report](docs/performance-0.2.0.md)

## Open from your file manager

- **Windows** — Choose **Open with → Choose another app** on a book, then browse to the extracted executable.
- To enable the **Open in RustReader** browser link on Windows, run `register-nextcloud-links.ps1` from the extracted package. It registers that copy for your Windows user. Rerun the script if you move the executable. The Android app, macOS app and Linux desktop entry declare the link handler. On Linux, select it with `xdg-mime default rustreader.desktop x-scheme-handler/rustreader` after installing the desktop entry.
- **Mac** — Choose **Open With → RustReader** in Finder. To change the default for an extension, use **Get Info → Open with → Change All**.
- **Linux** — Copy the supplied `packaging/rustreader.desktop` to `~/.local/share/applications/`. Point its `Exec` entry to the extracted executable or put a symlink named `rustreader` on your graphical session’s PATH. To install its icon, copy `packaging/icons/rustreader.svg` into `~/.local/share/icons/hicolor/scalable/apps/`. Select RustReader via **Open With**.
- **Android** — Use **Open with RustReader** in a file manager or tap **Open** in RustReader for the system document picker. See the [Android guide](android/README.md).

The desktop app also accepts a dropped file or a path on the command line.

## Read

| | EPUB | PDF | CBZ and CBR |
| --- | --- | --- | --- |
| Navigation | Paged text, adjustable type size, hierarchical contents, footnotes and return links | Page number, embedded bookmarks, fit width, fit page and zoom | Page number, natural filename order, fit width, fit page and zoom |
| Search | Search chapter text and jump to a passage | Search embedded or locally recognized text and highlight the selected match | Metadata filter |
| Book details | Contributors, identifiers, languages, subjects, descriptions, refinements and custom fields | Document information, custom properties and XMP fields | Embedded ComicInfo.xml fields |
| Resume | Chapter, text offset or illustration and type size | Saved page and layout, fitted on open | Saved page and layout, fitted on open |

On desktop, arrows or Page Up and Page Down turn pages. Ctrl+O opens a file and Ctrl+F focuses Find. Use Command on a Mac. Enter runs the search, F3 and Shift+F3 visit the next and previous occurrence, and Escape closes the panel. **Book details** keeps the passage visible and lets you filter long metadata lists. On desktop, accented names such as Müller display and match in the filter whether the book stores the accent separately or as part of the letter. Search results appear as chapters or PDF pages are scanned. For a scanned PDF, use **Recognize scanned pages** to make its text searchable. Android includes English and German language models. Desktop uses a local Tesseract installation.

Choose **View → Facing pages** for a comic or PDF. The cover stands alone, followed by pages 2–3, 4–5 and so on. Jumping to a page opens its spread. Layout is saved separately for each file. If a scan is damaged, its printed page number and the readable facing page remain visible.

EPUB pagination measures the available space. Changing type size or window size keeps your text location visible. The reader supports headings, bold, italics, internal links, and raster and SVG illustrations. Illustrations appear inline, and the light theme can show publisher colors. Fixed-layout EPUB, DRM and complex table layouts are outside this release. Comics support JPEG, PNG, WebP, GIF (first frame) and BMP.

## New in 0.4.0

**Find** searches as you type. Select a phrase in the book and choose **Find in book** to look for it elsewhere. The reader joins words split at line endings before searching. Choose **Entire book** to change the search area to one page, one chapter or a numbered range. Android puts this choice under **Find → Options**. F3 and Shift+F3 step between individual occurrences, including repeated words on the same line. **Clear** empties the query, keeps the filters and returns keyboard focus for the next search. On desktop, the result preview follows the exact occurrence selected with F3. Android labels the last visited result when you reopen Find. On smaller displays, the Android toolbar moves actions that no longer fit into **More**.

Each result has a **Copy** menu. Copy the exact match, its EPUB paragraph or its PDF lines with your source-reference preference. Within Find, **Ctrl/Cmd+Shift+C** copies the current match. The reader stays on the current passage.

Use **Saved** in Find to keep a query with its case, whole-word, regex and page or chapter range settings for this book. Choose an entry to rerun it after reopening the file.

![Desktop Find beside a PDF page, with the selected occurrence highlighted in both the results and the page](docs/screenshots/development-find.png)

**Nextcloud Library reading places.** Exchange a verified EPUB passage or physical page with the Library reader by file or through a registered HTTPS Nextcloud connection. [Exchange instructions and file format](docs/library-passage.md).

**Scanned PDFs.** Find reports pages without searchable text. Choose **Recognize scanned pages** to run English, German or bilingual OCR locally. On desktop, **OCR setup** can locate a Tesseract installation or language-data folder, and the dialog shows which languages are available. Find refreshes when recognition finishes. Open **More → Extract content** to draw a PDF crop. Move its center handle or resize an edge or corner, then copy or save the image. Select text across facing pages or EPUB chapters and add a single source reference when copying.

The crop preview shows the exact output dimensions and remembers the chosen detail (1,024, 2,048 or 4,096 pixels on the full page’s long edge).

**Copy or export a range.** Press **Ctrl/Cmd+Shift+E** and enter the first and last PDF page or EPUB chapter. **Select passage** previews the text and flags any sections without selectable words. Use **Copy entire range** for one quotation with an optional start and end reference, or select a smaller passage. **Save text** exports longer ranges as UTF-8. You can keep reading or cancel while the file is being prepared, including in desktop focus mode.

<img src="docs/screenshots/android-find.png" width="325" alt="Android tablet Find showing a query, match count, snippets and physical page numbers"> <img src="docs/screenshots/android-region.png" width="325" alt="Android tablet PDF crop preview and percentage controls">

**Metadata.** Open **Book details → Edit metadata** to edit bibliographic fields and individual contributor credits. Expand **Languages** or **Subjects** to add, change or remove individual entries. A comma inside a subject stays part of that subject. Choose **Review changes** for a before-and-after list, including any linked PDF author update. The **Filename format** dropdown previews title-first, author-first, surname-first and title-only names. For example, the surname-first pattern produces `Montell, Amanda - Wordslut (2019).epub`. **Save to open book** writes the verified edits to the same EPUB or PDF. On Android this action requires a writable document from the file provider. **Include ISBN when available** appends the checked edition ISBN in brackets. **Copy filename** puts the proposed name and extension on the clipboard for use in your file manager. An untitled scan can receive an author, ISBN or other metadata and be saved as an edited copy. On desktop, **Save edited copy → Save here** writes a new file beside the book. You can edit the proposed name or choose another location. The editor verifies the saved fields by reopening the output. [Feature verification](docs/reading-roadmap.md#rustreader-040)

![Reviewing an EPUB author and publication date side by side before saving, with the original passage still open](docs/screenshots/development-metadata.png)

## Reading tools

The screenshots in this section show the 0.4.0 Linux reader and Android tablet emulator. The menu paths describe 0.5.0.

### Read with a keyboard

Press **F1** for keyboard help. **F6** moves focus between the reading page and the toolbar. Use **Tab** or **Shift+Tab** to move between controls and **Enter** to activate one. On an Android keyboard without function keys, open **More → Page actions** or **More → Keyboard controls**.

| While reading | Keys |
| --- | --- |
| Turn pages | Left / Right, Page Up / Page Down, or Space to advance |
| Select and copy a passage | **F7** opens **Page actions**. On Android choose **Select passage**. Move the caret with arrows, extend the selection with **Shift+arrows**, then press **Ctrl+C** (**Command+C** on Mac). Press **Alt+H** to highlight or **Alt+N** to add a note. |
| Follow a reference or enlarge an EPUB illustration | **F7**, then choose the link or illustration on this page. In a PDF spread, choose either page. |
| Go to a PDF or comic page | **Ctrl+G** (**Command+G** on Mac), enter the page, then confirm. PDFs with the bundled engine also accept printed labels. |
| Zoom or pan a PDF or comic | **+** and **−** zoom. **Shift+arrows** pan. |
| Hide or show controls | **F9** |
| Return after following a link | **Alt+Left** |

On desktop, tab to a scroll area and use arrows or Page Up / Page Down to browse long lists. **F8** also provides precise keyboard control over the pointer, including splitters, scrollbars and drag selections. Arrows move it, Shift+arrows move one logical point at a time, Space clicks, and Enter starts or ends a drag. Page Up / Page Down scroll under the pointer. Esc leaves pointer mode.

### Search a book

- **Find nearby first.** Press Ctrl+F (Command+F on Mac), enter a word or phrase and press Enter. EPUB and bundled-engine PDF searches start with the open chapter or page, continue to the end and wrap to the beginning. Open a result as it appears, or use F3 and Shift+F3. Repeat searches reuse text held in memory while this book is open.
- **Search across lines.** A space in a plain query matches whitespace, including a real line break. Searching for `winter garden` finds “winter” at the end of one line and “garden” on the next. Searching for `Sommerzeit` also finds `Sommer-` followed by `zeit` on the next line. EPUB screen wrapping has no effect on search.
- **Search with a pattern.** In **Find**, enable **Regular expression**. For example, `Kapitel\s+\d+` finds “Kapitel” and a number even on separate lines. Searches are case-insensitive by default. Select **Match case** or **Whole words** in Find (under **Options** on Android). Use `(?-i:ABC)` for exact case within a pattern, `(?m)^` for line starts and `(?s)` to let a dot span lines. Both platforms use Rust regex syntax. Lookaround and backreferences are unsupported. Results require a nonempty match within one EPUB chapter or one PDF page. Find also searches pages you have recognized with OCR.

### Copy passages and extract images

- **Extract content.** Choose **More → Extract content** to save an EPUB chapter or PDF page as UTF-8 text. EPUB illustrations keep their original format, including SVG. In PDFs you can save an individual embedded raster as PNG at its own dimensions, or save the whole page as a PNG with a 2,048-pixel long edge for diagrams and scans. In a spread, choose the source page first. For a short quotation, select text and choose **Copy**.
- **Keep a quotation.** Drag across EPUB text on desktop. On Android, hold a word and drag the selection handles. Choose **Copy**, **Highlight** or **Add note**. On desktop PDFs, drag the text cursor across the passage. The blue highlight follows as you move across lines, including backward. Release and press **Ctrl+C** (**Cmd+C** on Mac) to copy, or choose an action beside the selection. Embedded text can be selected partway through a word. Recognized scans select whole words. On a scan, start recognition from the selection prompt. Notes can also belong to a page in a scan or comic.
- **Copy with source reference.** Enable this in **Options** on desktop or **More → Reading options** on Android. Copy a selection as usual to append the available title, authors, ISBN, chapter or section, and page. The setting is off by default and applies to all books on this device. PDF uses the printed page label when available. EPUB uses publisher page markers or a page list. For unnumbered EPUB passages, the reference gives a paragraph and, when known, the reader page within the chapter.
- **Export notes.** Open **Navigate → Bookmarks, notes & highlights** on desktop or **Navigate → Notes & highlights** on Android. Choose a note to revisit it, or export Markdown with the book title, available authors, quotations and notes. EPUB exports include the chapter and paragraph or illustration. PDF and comic exports use the page number.

![A selected sentence in The Surveyor’s Garden, with chapter contents beside the text and Copy, Highlight and Add note below](docs/screenshots/epub-selection.png)

With **Copy with source reference** enabled, the selection above pastes as follows.

> On the day the surveyor came home, the gate in the orchard wall stood open.
>
> — The Surveyor’s Garden · Eleanor Vale · The gate in the wall · reader p. 1 in chapter · para. 2

<details>
<summary>Show the Android setting for copying with a source reference</summary>

![Android tablet emulator showing Copy with source reference enabled in Reading options](docs/screenshots/android-copy-options.png)

</details>

### Reading comfort and navigation

- **Read illustrated EPUBs.** Images in a text chapter appear between the surrounding passages. Click or tap an image to enlarge it, then return to the same page. Covers and image-only chapters still fill their own reading area.
- **See publisher colors.** The **Light** appearance uses solid page, paragraph and inline backgrounds and text colors from the EPUB’s linked local stylesheets, embedded styles and inline declarations. Sepia, Dark and High contrast use the reader’s palette. Text still reflows, and floats, background images, gradients and complex publisher layouts are unsupported.
- **Save a place.** Press Ctrl+D (Command+D on Mac) or open **Bookmarks**. Give the passage or page a name. On Android use **Navigate → Bookmarks → Add here**. A spread offers a separate bookmark for each page. Choose a saved name to revisit it. **Back** returns to the position before a bookmark, contents entry, search result or page jump. Desktop also supports Alt+Left.
- **Adjust the page.** Open **View** in an EPUB for type size, serif or sans serif, line spacing, margins and appearance. Choose light, sepia, dark or high contrast. Changes apply to the current book. **Set as device defaults** makes them available to other books, and **Use device defaults** clears this book’s overrides. Desktop **F9** hides the controls. Press F9 or Escape to bring them back, or move the pointer to the top edge and choose **Show controls**.
- **Navigate illustrated books.** Use **Navigate → Page thumbnails**. Choose a preview to jump there. Desktop and Android **View** offer automatic landscape spreads and a choice of cover pairing. Comics also support right-to-left reading. Left and right keys follow reading direction, while Page Down always moves forward.
- **Follow PDF references.** Click a linked contents entry or footnote on the page. **Back** restores the original zoom and scroll. **Go to…** (Ctrl+G or Command+G) accepts printed labels such as `xiv` and `A-1`. Printed labels take precedence over file page numbers. Use `#12` to open the twelfth file page. Repeated labels open their first occurrence. These controls use the bundled PDF engine.
- **See EPUB progress.** The footer shows the current chapter and an estimated percentage of the whole book. Longer chapters carry more weight. The percentage follows the saved text position through font changes, resizing and reopening. On the final page, advancing once more records the end of the book.

The roadmap lists the next features and the devices used to verify each change. [Reading experience roadmap](docs/reading-roadmap.md)

## Export book metadata

The shared Marsh Atlas corpus checks metadata edits in EPUB 2, EPUB 3 and PDF. Its integration test follows an edit through a Library rescan and write-back, then reopens the result in RustReader. [Run the round-trip checks](tests/fixtures/catalog/README.md)

Open **Book details → Save metadata JSON** on desktop or Android to export the current EPUB or PDF. The report includes the filename, byte size and SHA-256. Extraction runs on demand. On desktop you can also export one JSON record per line for several files.

```sh
rustreader --metadata-json novel.epub reference.pdf > books.jsonl
rustreader --metadata-json --front-matter novel.epub > novel.json
rustreader --metadata-json --ocr reference.pdf > reference.json
```

Book details resolves main titles, subtitles, ordered authors, author sorts and series positions from EPUB refinements and PDF XMP. It preserves fractional and zero series positions. The catalog reads typed ISBN and DOI entries, keeps personal subjects separate from sorter-owned classifications and retains work-scoped provider links in the bibliography. Original field values remain available in the JSON report.

Each entry in `occurrences` identifies its source. EPUB records preserve OPF and NCX entries, resolved ID references, cover paths and custom JSON. PDF records distinguish Info keys from document XMP and retain explicit nulls, language alternatives, ordered lists and duplicate collection items. The `catalog` and `file_history` lists link each normalized value to its zero-based occurrence index and, where applicable, its collection item. A book with three spellings of its ebook ISBN can therefore show a single ISBN with three source references.

`--front-matter` also examines candidate EPUB spine members and the first eight physical PDF pages for edition statements and credits. `--ocr` additionally uses a locally installed Tesseract for image title pages and PDF pages whose extracted text is empty or contains private-use glyphs. OCR text retains the name of the image or the physical page number for visual review. Unreadable sources and field-level errors appear in the report.

The four-book acceptance check uses the original copies identified by SHA-256 and compares all embedded OPF and XMP properties with independently parsed source XML. It requires Python 3.11+ and Poppler. Add `--ocr` to exercise rendered-page recognition or `--companion report.json` to compare a supplied reference report. [Acceptance check](tests/check_metadata_samples.py)

## Local reading state

Desktop position records are small JSON files keyed by canonical file path. Each book’s bookmarks, highlights and notes live alongside its position in a separate directory. Device reading defaults live in `appearance.json` in the parent directory. The desktop copy preference is stored alongside it in `options.json`. Android keeps per-book marks and device-wide reading options in private app storage. Moving or renaming a book outside RustReader can give it a new record. To retain its position and annotations, rename through **Book details → Edit metadata**. For a long EPUB chapter, the record can also hold up to 8,192 page boundaries. RustReader reuses these when the chapter, fonts and viewport still match. Solid RAR comics may require decompressing all preceding pages on the first jump. Both desktop and Android retain up to 128 MiB of verified comic entries in the app cache for revisits. RustReader migrates 0.1.x EPUB passage records when you open them. Old scroll positions are approximate because the older format did not record the window dimensions.

| Platform | Position directory |
| --- | --- |
| Windows | `%LOCALAPPDATA%\RustReader\RustReader\data\positions` |
| Mac | `~/Library/Application Support/RustReader.RustReader/positions` |
| Linux | `$XDG_DATA_HOME/rustreader/positions` or `~/.local/share/rustreader/positions` |
| Android | Each document has a separate record in private app storage. |

## Build from source

Install current stable Rust, a C/C++ toolchain, CMake and Python 3. NASM enables accelerated JPEG decoding on x64. This software is based in part on the work of the Independent JPEG Group. From the repository root, stage PDFium for your target with `linux-x64`, `win-x64` or `mac-arm64`, then build. The staging script verifies the pinned archive and copies its license notices.

```sh
python3 packaging/pdfium.py linux-x64 target/release
cargo build --release --locked
cargo run --release --locked -- "/path/to/book.epub"
cargo test --release --locked --workspace
cargo test --release --locked -p reader-pdf --test document -- --ignored
```

For a standalone Windows release, set `CARGO_TARGET_X86_64_PC_WINDOWS_MSVC_RUSTFLAGS` to `-C target-feature=+crt-static` and build with `cargo build --release --locked --target x86_64-pc-windows-msvc`. Stage the pinned `pdfium.dll` beside the resulting executable.

On macOS, run `sh packaging/macos.sh` after staging PDFium and building to create `target/release/RustReader.app`. Windows uses Direct3D for its reading window. Linux needs a graphical desktop with OpenGL and uses an available dialog helper such as Zenity. On a minimal Ubuntu X11 installation, install `libxkbcommon-x11-0` for keyboard input. A desktop source build without staged PDFium can use Poppler utilities on PATH for basic PDF rendering.

The initial browser mockup remains in `index.html`. The [roadmap](https://github.com/utrost/RustReader/issues/4) tracks desktop pagination, Android and physical-device validation.

## License

RustReader's original code, documentation and build tools are licensed under the GNU Affero General Public License, version 3 only (AGPL-3.0-only). Third-party libraries, fonts, data and fixtures retain their respective licenses and notices. [Project license](LICENSE) · [Source code](https://github.com/utrost/RustReader)
