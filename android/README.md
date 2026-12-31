# RustReader for Android

**More → Recent books…** reopens one of the ten most recently used books on this device. The metadata editor updates the entry after a rename. If a provider moves a document or its permission expires, choose the file again in Android’s picker.

Install the signed APK from [GitHub Releases](https://github.com/utrost/RustReader/releases). It supports Android 8.0+ on ARM64 and x86-64 phones and tablets. Reading, search and saved positions work offline.

## Reading tools

**Open Markdown.** Select a UTF-8 `.md` or `.markdown` document in the file picker. Fenced Mermaid diagrams render offline. For relative image links, choose **More → Choose Markdown image folder…** and grant access to the folder containing the document. Use **Contents** to jump to a heading.

**Find in an EPUB or PDF.** Open a match to see it on the page. Use the arrows beside the match count to move between occurrences, including across chapters or pages. Tap the count to reopen the result list, or tap **×** to dismiss the match controls. The page-turn arrows in the footer still turn pages.

**Navigate an EPUB with TalkBack.** Swipe through the visible paragraphs and links, or choose headings in TalkBack’s reading controls. Activate a footnote link to follow it. **Back to reading position** returns focus to the passage you came from.

**Listen to an EPUB offline.** Choose **More → Read aloud…**. RustReader uses a local voice for the book’s language. If prompted, install a matching voice in the device’s speech settings. Choose **More → Pause reading aloud** to stop. After reopening the book, **Resume** restarts the interrupted sentence and **Read from here** starts at your current reading position. Narration advances into the next chapter and pauses when you leave the reader.

## Android 0.8.0

Install the signed APK and open a book from Files. Choose **RustReader → Always** for EPUB and PDF separately. For testing on a BOOX Go 10.3 or an 11-inch tablet, follow the [device check](../docs/android-device-check.md).

**View → Auto-crop margins** trims the margins of PDFs and comics and fits the result to the screen width. In v0.7.0 the control is called **Fit to content**. Drag to read the rest of a tall page. **Show full page** fits the complete page again. **More → Open from Nextcloud** lets you choose a device folder and browse a personal WebDAV account. From the connected folder, choose **Browse Library catalogue** for shelves, lists and title or author search. Register the app password for OPDS in Library’s **Reading apps** settings. Select **Download and open** to keep an offline copy. **More → Upload edited book to Nextcloud** lets you select the original remote book, choose an edited local copy if needed, and optionally rename the remote file to match. Confirm the displayed name to apply the change. A changed server revision or occupied destination is reported. **Look up** is available on selected words. In PDF region extraction, **Copy figure with source** lets you edit the caption. **Navigate → Notes & highlights → Export** can write a new PDF with standard annotations.

## Reading tools in 0.5.0

Open **View** in a PDF or comic to choose **Single page**, **Facing pages**, or **Continuous vertical**. The check mark shows the active choice. In continuous view, swipe up or down and stop anywhere between two pages. RustReader remembers the page and your offset when you reopen the file. Tap the page counter to jump. **Navigate** contains thumbnails and saved places. **More → Open book** opens a different file.

Tap **Find** in an EPUB or PDF. Choose **Find in book** on selected text to look for the phrase throughout the book. In the keyboard passage selector, **Ctrl+F** does the same. The toolbar keeps **More** visible when the window narrows or the system font grows. Open **More** for actions that no longer fit, including **Navigate** or **View**. Results start with the current chapter or page and wrap through the book. Tap a result to read it and use **Back** to return.

Two or more plain-text characters start a live search after a short pause. One-character and regular-expression queries start with **Search** or Enter. Matches appear beneath the query with the matching words in bold. **F3** and **Shift+F3** open the next or previous match from the reading page or the Find dialog. When you reopen Find, **Current match** identifies the last result you visited. Reopening Find in the same book restores your query and results. Choose **More results** when a common term fills the first 200 rows.

A plain phrase can cross line breaks and find words split by a line-end hyphen. Open **Find → Options** for **Match case**, **Whole words**, or an inclusive range of physical PDF pages or EPUB chapters. **This page** or **This chapter** searches only the current section. F3 wraps within the selected range. Choose **Entire book** to expand the search again. For an advanced query, check **Regular expression** in the Find dialog. For example, `Kapitel\s+\d+` finds a chapter heading and number across whitespace. The search uses the text of one PDF page or EPUB chapter at a time. If Find encounters pages without searchable text, tap **Recognize scanned pages**. The proposed range covers the missing pages found by that search. Choose English, German or both. Find refreshes the same query when recognition finishes. You can also start recognition from **Extract**.

The **Copy** button beside a Find result copies the exact match, its EPUB paragraph or its PDF lines, including a source reference when enabled. Within Find, **Ctrl+Shift+C** copies the current match.

In Find, **Saved → Save current search** keeps the query, filters and section range for this book. Select a saved query to rerun it. Each entry has a **Remove** action.

Choose **More → Extract content** to save chapter or page text, an original EPUB illustration, an embedded PDF image at its source dimensions, or a full PDF page as PNG. In a spread, choose the page first. Android’s file picker lets you choose the destination. Use text selection and **Copy** for a short quotation.

Use **Navigate → Bookmarks** to add, name, revisit or remove a place. In a spread choose the page to mark. **Back** in the footer returns to the passage or viewport you left after a jump. Android’s Back control also works.

In an EPUB, **View** controls type size, font, line spacing, margins and appearance. Changes apply to the open book. **Set as device defaults** applies these choices to books that inherit them. **Use device defaults** clears the current book’s overrides. For a PDF or comic use **More → Reading options → Appearance**. High contrast is the starting appearance on devices identifying themselves as BOOX or Onyx.

Hold a word in an EPUB, then drag either handle to adjust the selection. Choose **Copy**, **Highlight** or **Add note**. In a PDF, hold a word, then lift your finger for the selection handles and actions. Drag a handle to extend the passage. An image-only page offers **Recognize page**. You can also drag across both pages of a spread, in either direction, on embedded or previously recognized text. A saved highlight reappears on both pages. Open **Navigate → Notes & highlights** to revisit or edit a note. **Export** opens Android’s file picker to save Markdown. **Add here** also works on scanned pages and comics.

To quote across EPUB pages, select a word and choose **Extend selection**. Turn pages or open another chapter from Contents. Select the word at the other end and choose **Finish selection**. The preview offers Copy, Highlight and Add note. Keyboard users can choose the endpoints with **F7 → Select passage** and Shift+arrows.

Enable **More → Reading options → Copy with source reference** to append the available title, authors, ISBN and location when copying selected EPUB or PDF text. The preference is off by default and applies across books. EPUB references use publisher page numbers when supplied and otherwise include the chapter and paragraph. PDF references use the selected page’s printed label or file page and the nearest preceding outline heading.

For PDFs and comics, **Navigate → Page thumbnails** opens a visual list at the current page. **View** offers landscape-only spreads and pairing pages 1–2. Comics include right-to-left ordering for manga. Edge taps, swipes and directional keys follow that choice. Page Down and the next-page button still advance through the book.

Tap a linked PDF footnote or contents entry on the page. **Back** restores the previous page, zoom and pan. **Go to** accepts printed labels such as `xiv`, `1` or `A-1`. For an exact file page, enter `#12`. Repeated printed labels open their first occurrence.

The EPUB footer shows chapter progress and an estimated percentage of the whole book. The estimate uses chapter sizes and the current text position, so it survives type changes and rotation. Advancing past the final page records the end.

## Read on an e-ink device

Open an EPUB from a file manager or use **Open** for Android’s document picker. Tap the left or right edge, swipe, or use the arrow buttons to turn. Tap the middle to hide or restore the controls. **View** adjusts type size. **Contents** includes subsections when the book provides them. Follow a footnote and use **Back** to return to its reference.

Under **More → Reading options**, enable high contrast or assign the volume buttons to page turns. RustReader enables high contrast by default for devices reporting BOOX or Onyx as their brand. Page, arrow and optional volume keys work on both reading surfaces. The reader uses static page transitions. The physical screen’s refresh speed and ghosting depend on the BOOX device and its settings.

**More** includes book details and extraction. Use **Find** for text search. Filter a long list of fields, or select a search result to read its passage. For a common word, **More results** continues from the last match in batches of 200. EPUB text chapters show raster and SVG illustrations alongside the surrounding paragraphs. Tap a figure to enlarge it. Covers and image-only chapters use a separate reading area. Choose **Aa → Appearance → Light** to see publisher text and solid background colors. Sepia, Dark and High contrast use the reader palette. Text size or orientation changes retain the reading location. When an entire novel occupies one very long chapter, the footer shows chapter progress as a percentage. RustReader lays out the paragraphs around the passage as you read.

## Read on a tablet

PDFs and comics support pinch or double-tap zoom, panning, fit width, fit page, page jumps and optional cover-first two-page spreads. Book details displays PDF document information and XMP, or embedded ComicInfo.xml fields. The reader recognizes ZIP and RAR comics by their archive headers, including books with exchanged CBZ and CBR extensions. Older PDF indexes can take a few seconds to recover. You can close the panel and keep reading while that work finishes. PDFs with embedded text support progressive search and match highlighting. PDF bookmarks appear in Contents when available. Android’s PdfRenderer draws pages. On Android 8.1 and newer, reopening the same PDF spread can reuse the last two displayed pages while the reader process remains alive. The cache uses up to 8 MiB or one thirty-second of the app heap, whichever is smaller. It checks the source file revision, zoom and viewport and releases the images under memory pressure. Expensive PDF renders can also survive process restarts in a revision- and viewport-specific disk cache (24 MiB per spread, 96 MiB total). Packaged PDFium supplies PDF text and navigation, and the same Rust parsers as desktop handle EPUB and comics.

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

Download the optional device benchmark kit and the reader APK from the same [GitHub release](https://github.com/utrost/RustReader/releases/latest). The kit includes a matching signed instrumentation APK and a Python 3.9+ host script. Enable USB debugging, connect the unlocked device and use Android SDK Platform-Tools. From the extracted kit directory run

```sh
adb install -r /path/to/RustReader-android.apk
adb install -r RustReader-benchmark.apk
python3 device.py --csv tablet.csv /path/to/book.pdf /path/to/comic.cbz
python3 device.py --pdf-spread 21 --csv dense.csv /path/to/dense-book.pdf
python3 device.py --csv boox.csv /path/to/novel.epub
```

With the 0.5.0 reader and its matching benchmark kit, `--search` makes one empty-cache and one reopened-cache scan. It reports the time to the first result and the complete result set, and checks that every location agrees. Choose a term present in each book.

```sh
python3 device.py --search language /path/to/book.pdf /path/to/novel.epub
```

On Windows use `py -3` in place of `python3`. With multiple connected devices, use `adb -s SERIAL install ...` and `device.py --serial SERIAL ...`. The default fixed-layout suite needs at least 23 pages per PDF, CBZ or CBR. Each EPUB needs at least 20 readable pages. The script runs three trials per book, prints means and maxima, and can write observations with the device model, Android version, ABI and viewport. The CSV identifies each book by format and its position in the command line. Staging copies travel over USB before timing begins. The script reserves a temporary filename for each format, preserves existing files and removes its own copies on exit. The Android runner restores the app's previous last-book setting.

If a cable disconnects during a run, reconnect the device and check the reported staging path before retrying. The reserved files are named `benchmark.epub`, `benchmark.pdf`, `benchmark.cbz` or `benchmark.cbr` under the reader's external `files` directory. Once a stopped run's temporary copy is removed, its empty `.rustreader-device-benchmark` directory can be removed with `adb shell rmdir`.

The timings cover opening an activity in an existing reader process, jumping or turning to page 20, changing spread or type size, and reopening the saved location. On EPUB, reaching page 20 means nineteen successive page turns. E-ink panel refresh needs a separate physical measurement.

### Run instrumentation directly

For a source build, run `android/benchmark/package.sh`, sign the test APK with the same key as your reader APK and install both. Start RustReader once, then stage a PDF or CBZ with at least 23 pages in the app-specific files folder. For example

```sh
adb shell mkdir -p /sdcard/Android/data/org.rustreader.app/files
adb push sample.pdf /sdcard/Android/data/org.rustreader.app/files/benchmark.pdf
adb shell am instrument -w -e file benchmark.pdf org.rustreader.benchmark/org.rustreader.app.TabletBenchmark
```

For a short margin check with the benchmark kit, stage `benchmark.pdf`, `benchmark.cbz` or `benchmark.cbr` in the reader’s app-specific files folder. Run `adb shell am instrument -w -e file benchmark.pdf -e mode margin-timing org.rustreader.benchmark/org.rustreader.app.TabletBenchmark` with the matching instrumentation APK installed. The probe times rendering, first crop and cached crop separately for up to three pages. In one Android 12 x86-64 emulator run at a 1080-pixel target width, first-crop times were 1.13–11.36 ms across three synthetic PDF pages, 1.04–1.59 ms across two CBZ pages, and 0.013–0.068 ms across three small CBR pages. Cached crop calls took at most 0.008 ms. These measurements cover the crop calculation after rendering.

The runner resets only the dedicated benchmark document's position. It reports three trials of activity open, jump to page 20, enable pages 20–21, turn to 22–23 and reopen the saved spread. For fixed-layout books, the base operation records the first app draw containing bitmaps for every requested page. Its `_final` row records the draw at the settled viewport resolution for the same gesture, including the reader’s normal memory limits. Both use the same start time. A single-pass render produces equal values. These are app draw times; screen presentation and physical e-ink settling require separate observations.

For a dense PDF, `--pdf-spread 21` targets physical pages 20–21. Choose an odd last page of at least 3. Each of three trials stages a fresh copy, starts a new reader process, opens the cover, jumps to the spread, and reopens the same revision in another fresh process. The runner compares the final bitmap digests across each restart. This controls the reader’s process and file-revision caches; Android may retain filesystem pages. Report device, storage and cache conditions alongside results. BOOX physical refresh latency needs a separate hardware measurement.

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

In 0.9.0, use the same staged EPUB to check that the mouse wheel moves forward and back to the same passage and that **Space** advances one page. The PDF and CBZ gesture check creates its own sample documents. It checks wheel scrolling within a zoomed page, turning at its edges, and reopening the saved page fitted to the screen.

```sh
adb shell am instrument -w -e mode paging org.rustreader.benchmark/org.rustreader.app.EpubBenchmark
adb shell am instrument -w -e mode gestures org.rustreader.benchmark/org.rustreader.app.TabletBenchmark
```

The long-chapter check reconstructs every text character and visits every illustration across paragraph boundaries in an instrumented reading view. It also checks backward turns, reflow and restoring a deep location.

```sh
adb shell am instrument -w -e mode long-layout org.rustreader.benchmark/org.rustreader.app.EpubBenchmark
```

The PDF resume check exercises mixed paper sizes, zoom, viewport changes, same-size file replacement and memory pressure.

```sh
adb shell am instrument -w -e mode pdf-resume org.rustreader.benchmark/org.rustreader.app.TabletBenchmark
```


### Quick Find check on a connected device

Install the reader and its matching benchmark kit, then run either command from the repository root. Each performs one search with an empty text cache and one after reopening. The runner reports the number of matches, the time to the first match and the time to finish. You can substitute a local book and a word it contains.

```sh
python3 android/benchmark/device.py --search Garten tests/fixtures/illustrated.epub
python3 android/benchmark/device.py --search "winter garden" tests/fixtures/search-lines.pdf
```

### Using a hardware keyboard

Press **F6** to switch between the page and the toolbar. Tab visits controls, Left and Right move between toolbar buttons, and Enter activates the focused control. On the page, Left and Right turn pages. Page Down always advances, including in right-to-left comics. **F9** toggles the controls.

In Find, the **×** button clears the query and returns focus to the search field. Search options stay selected. On a short landscape screen the software keyboard can use its own editor. Use the keyboard’s Search action to return to the results.

**Ctrl+Shift+E** opens the range picker for EPUB chapters or PDF pages. Enter the first and last section. Longer exports show the current section and offer **Cancel**. **F7** opens page actions for EPUB and PDF. Choose **Select passage**, use Shift+arrows to select text, then use Ctrl+C or tab to Highlight or Add note. Copy uses your source-reference preference. The same menu lists EPUB illustrations and internal links. PDFs and comics also support **+ / −** to zoom, **Shift+arrows** to pan and **Ctrl+G** to go to a page. For keyboards without function keys, use **More → Page actions** in an EPUB or PDF. **More → Keyboard controls** displays the shortcuts.


## Copy or export a range

Open **Extract → Select or export pages** in a PDF, or **Select or export chapters** in an EPUB. Enter the first and last section. **Select passage** opens the combined text and identifies any sections without selectable words. Choose **Copy entire range** to copy everything shown with a single optional source reference. For a shorter quotation, select its text and choose **Copy**. **Save text** writes the full range to a UTF-8 file. For a longer range, choose **Keep reading** to return to the book during preparation. **Extract → Text preparation progress** reopens the progress and its Cancel action.

## Edit metadata

Open **Book details → Edit metadata**. Expand **Contributors** to edit an individual credit or add a creator or contributor. In an EPUB you can add an editor or translator with its role. Expand **Languages** or **Subjects** to add, change or remove individual entries. Cancelling the system save picker brings you back to your draft. **Filename format** offers title-first, author-first, surname-first and title-only previews. **Save to open book** updates the current EPUB or PDF when Android grants write access. Open the document using the system picker if your file manager provided read-only access. Turn on **Include ISBN when available** to distinguish editions. **Copy filename** copies the exact name and extension, including on read-only providers. **Save edited copy** opens the Android file picker. An untitled scan can receive metadata and use its original filename with an “edited” suffix. A writable provider that supports renaming also offers **Rename open file**. If the provider changes the document URI, select the renamed book when prompted to retain access after a restart.

In **Book details → Edit metadata**, **Review changes** shows previous and new values, including additions, removals and matching PDF author fields that update together. **Back to editing** keeps the draft open.

## Crop a PDF page

Tap **Extract**, choose the physical page if a spread is open, and choose **Select rectangular region**. Drag a rectangle on the page preview or enter its left, top, right and bottom edges as percentages. The preview updates as you type. **Image detail** sets the full page’s long edge to 1,024, 2,048 or 4,096 pixels. The dialog shows the exact PNG size as you adjust the rectangle and remembers your chosen detail for other books. **Draw on page** lets you use the larger reading surface. Choose **Copy image** to paste the crop into another app, **Save PNG** to keep an image file, or **Copy text** for the words inside the rectangle.

<img src="../docs/screenshots/android-region.png" width="370" alt="Android crop dialog with a rectangle around a diagram, editable percentage bounds, and image and text actions">

The separate device benchmark kit includes a clipboard recipient. Launch the recipient after copying a crop or quotation. **Paste RustReader image** shows the PNG and its dimensions. **Paste book passage** displays the text exactly as the other app received it, including any source reference.

```sh
adb shell am start -n org.rustreader.benchmark/org.rustreader.app.PasteImage
```

In the PDF crop preview, drag to draw a new rectangle, move its center handle or resize from any edge or corner. With a hardware keyboard, Tab to the preview and press Enter. Arrow keys move the crop by one percentage point and Shift+arrows resize it. The four percentage fields remain available for exact bounds.

## Offline OCR

Open **Extract content → Recognize scanned pages**, choose the physical page range and select English, German or both. The current page is selected initially. **Keep reading** lets recognition continue while the book is open. Find highlights the recognized words, and saved pages remain searchable after a process restart for the same file revision. Closing the document cancels the job. The app copies the chosen language model to private storage on first use. For a page with a selectable header and a scanned body, turn on **Use OCR on pages with embedded text**. Find, selection and text export use the recognized words on that page. Switch back from **Extract → Use embedded text for this page**. Both text sources stay available when you reopen the same PDF.

The build downloads and checksums Tesseract4Android 4.9.0 and the two fast language models. Runtime OCR works offline. The APK includes the OCR component licenses under `assets/notices`. [OCR engine](https://github.com/adaptech-cz/Tesseract4Android) · [Language models](https://github.com/tesseract-ocr/tessdata_fast)
