# Android reading check

Install **RustReader-android.apk** from the [GitHub release](https://github.com/utrost/RustReader/releases/latest). Installing over the previous GitHub release keeps its local settings. The optional benchmark ZIP is for automated timing with a computer. The checks below need only the device and a few of your own books.

## BOOX Go 10.3

1. Open a local EPUB from the BOOX file manager. If prompted, choose **RustReader → Always**. Advance to a distinctive sentence, put the device to sleep, wake it, then close and reopen the same book. Check the sentence, font size and page-turn buttons.
2. Hold an English or German word and choose **Look up**. Choose a local dictionary for each language. Try a word containing an umlaut with Wi-Fi off. Dismiss the definition and check the same passage is visible.
3. Open a different EPUB from the file manager. Record whether it opens directly. If the BOOX file manager uses a different label for the default reader, please include that label.

### Physical BOOX results for 0.9.0

The [BOOX and Nextcloud interoperability report](boox-nextcloud-interop.md) covers Library browsing, Wi-Fi transfers, OPDS, reading positions and notes.

On 10 December 2026, a BOOX Go 10.3 ran the signed release on Android 12, firmware 4.2 (build 0519), at 1860 × 2480. In Android Files, **RustReader → Just once** opened a synthetic German EPUB. After upgrading from 0.8.0, reopening from Files restored the same passage at 17%. The reading text matched the earlier screenshot pixel for pixel. It also matched after tapping forward and back, sleeping and waking the BOOX, and reopening from Files after backgrounding and force-stopping the reader.

**Book details** showed the expected title, author and German language. **Contents** opened chapter two. **Find** located the same word in both chapters, and the on-page arrows cycled back to the original match.

The signed benchmark ran three trials on each of two local, synthetic EPUBs, one English and one German, with 800 numbered paragraphs per book. All six trials preserved the reading anchor across a type-size increase and an activity reopen. Search used one paired trial per book and found both occurrences with each cache state.

| EPUB operation | Mean | Maximum |
| --- | ---: | ---: |
| Open | 438 ms | 459 ms |
| Advance 19 pages in sequence | 511 ms | 568 ms |
| Reflow after increasing type size | 30 ms | 37 ms |
| Reopen at the saved passage | 428 ms | 490 ms |
| Find first match, empty / reopened search cache | 6.6 / 1.4 ms | 7.1 / 1.4 ms |
| Find all matches, empty / reopened search cache | 11.0 / 2.8 ms | 11.4 / 2.9 ms |

Android recorded ten app frames during ten alternating edge taps. The median was 23 ms and the 95th percentile was 25 ms. During a visual check of page turns in *Flusschronik*, the tester reported “this works fine”. The feedback gives no specific observation about flashing or ghosting. The refresh mode and physical settling time remain unknown.

The 0.9.0 benchmark ZIP stops at pages 20–21 in the fixed-layout test. Its runner presses a hidden Find arrow. The corrected runner selected the visible page-turn button and completed three trials each on a simple 24-page PDF and a 24-image CBZ. This run used the release reader code and native libraries in a separately installed test package. The files were local, and each reopen started a new activity in the same process. The PDF and CBZ gesture checks also passed, including pinch zoom, rotation and the final unpaired page. [Benchmark issue](https://github.com/utrost/RustReader/issues/57)

| Fixed-layout operation | PDF mean / max | CBZ mean / max |
| --- | ---: | ---: |
| Open | 363 / 488 ms | 313 / 398 ms |
| Jump to page 20 | 91 / 118 ms | 62 / 96 ms |
| Show pages 20–21 | 72 / 105 ms | 53 / 67 ms |
| Turn to pages 22–23 | 60 / 67 ms | 70 / 84 ms |
| Reopen the saved spread | 316 / 346 ms | 304 / 337 ms |

### Physical BOOX results for 0.8.0

On 7 December 2026, the signed release ran on a BOOX Go 10.3 (Go103), Android 12, firmware 4.2, at 1860 × 2480. After USB installation, Android reported RustReader disabled for the current user. Enabling the installed package made its EPUB activity available in the file chooser.

In Android Files, opening the German sample **Der Apfelgarten** offered RustReader and NeoReader. Choosing **RustReader → Just once** opened the book. Tapping the right and left page edges moved forward and back. The visible passage matched pixel for pixel after sleep/wake and again after closing the app, stopping its process and reopening the EPUB from Files.

The release benchmark ran three trials each on two small synthetic books, one English and one German. It checked that increasing the font size and reopening the book preserved the reading anchor.

| Operation | Mean | Maximum |
| --- | ---: | ---: |
| Open an EPUB | 431 ms | 491 ms |
| Advance 19 pages in sequence | 667 ms | 709 ms |
| Reflow after increasing font size | 23 ms | 26 ms |
| Reopen at the saved passage | 416 ms | 522 ms |

These times measure when the app exposes the updated page. During a visual spot check of page turns in *Der Apfelgarten*, the tester reported no distracting ghosting. Panel refresh latency was not measured.

## 11-inch tablet

1. Open a PDF from Files, choose **RustReader → Always** and turn to a numbered page. Open a different PDF, then reopen the first. In 0.8.0, check the page and zoom. In 0.9.0, check that the saved page opens fitted to the screen. EPUB and PDF have independent defaults.
2. Choose **View → Auto-crop margins** (**Fit to content** in v0.7.0) on a PDF with wide margins. Check that the content fits the width after switching from fit-page or manual zoom. Hold a word, extend the selection, and add a highlight and a note. Switch between a two-page spread and continuous vertical scrolling. Rotate the device and check the highlight still covers the same words. Use **Adjust margins** to bring marginal text back.
3. In **Navigate → Notes & highlights**, export an annotated PDF copy. Open the copy in a second PDF viewer and check the highlight and note. Check a CBZ and a CBR for legible pages, correct spread order and resume.
4. In **More → Open from Nextcloud**, enter your personal WebDAV URL from Nextcloud Files settings and choose **Check connection**. Confirm that a plain HTTP address is rejected before the app asks for credentials or a folder. With a reachable HTTPS address, enter your username and app password. Choose a device folder such as a subfolder of Documents. Download a book from a nested folder, advance a page, then reopen the downloaded file from Files with Wi-Fi off. Reconnect and choose the same remote book again. Check that the device folder still contains a single copy. Use a disposable EPUB or PDF for the write check. Open **Book details → Edit metadata**, change the title, use **Save to open book**, then reopen it. Choose the surname-first filename format and **Rename open file**. In **More → Upload edited book to Nextcloud**, select the original remote book, choose the renamed device file and tick **Also rename on Nextcloud**. Verify the filename and title in Nextcloud Files.
5. For a dense PDF, run `python3 device.py --pdf-spread 21 --csv dense.csv book.pdf` from the 0.11.0 benchmark kit. Compare the paired first-draw and final-resolution times with the delay you see on the physical panel. Compare the first visit with reopening the same spread and zoom after closing the reader.

## Android draw timing verification for 0.11.0

A disposable Android 16 x86-64 emulator at 1200 × 1800 and 240 dpi ran the normal page and spread operations three times each on synthetic 24-page PDF and CBZ books. Each CSV trial contained both draw times for open, jump, enable spread, turn spread and resume. The PDF cold-spread run targeted physical pages 20–21. The reader rendered identical final pixels on the first jump and after each process restart.

| Synthetic PDF, three cold-spread trials | Mean first complete draw | Mean final-resolution draw |
|---|---:|---:|
| Open cover | 559.4 ms | 572.4 ms |
| Jump to pages 20–21 | 43.5 ms | 43.5 ms |
| Reopen pages 20–21 in a fresh process | 505.0 ms | 521.1 ms |

## Physical Lenovo tablet results for 0.11.0

On 13 December 2026 the signed v0.11.0 release ran on a Lenovo TB370FU, Android 15 ARM64, with a 2944 × 1840 landscape display. The cold-spread check used a 191 MB, 322-page scanned photography PDF on internal storage. Each of three trials staged a fresh file revision, opened the cover, jumped to physical pages 20–21 and reopened them in a fresh reader process. Both final page bitmaps matched across every restart.

| Cold-spread operation | First complete draw, mean / max | Final-resolution draw, mean / max |
|---|---:|---:|
| Open cover | 248.8 / 360.7 ms | 263.3 / 376.9 ms |
| Jump to pages 20–21 | 133.5 / 145.1 ms | 133.5 / 145.1 ms |
| Reopen pages 20–21 | 260.0 / 285.6 ms | 274.2 / 301.4 ms |

The benchmark clock starts inside instrumentation just before the activity launch or page command. It excludes process startup before that point, the Files chooser and physical panel refresh. OS disk caches were left in their normal state. A separate three-trial run measured the same PDF, one ZIP comic and one RAR comic. Each cell below gives mean / maximum time to final resolution with the file staged once per format and the reader process reused.

| Operation | PDF (ms) | CBZ (ms) | CBR (ms) |
|---|---:|---:|---:|
| Open cover | 215 / 304 | 154 / 198 | 130 / 156 |
| Jump to page 20 | 98 / 102 | 34 / 35 | 36 / 37 |
| Enable spread 20–21 | 94 / 97 | 30 / 32 | 34 / 44 |
| Turn to spread 22–23 | 167 / 167 | 45 / 53 | 43 / 48 |
| Reopen saved spread | 229 / 253 | 149 / 170 | 131 / 152 |

All 54 measured operations finished within two seconds. [Paired first-draw and final-resolution observations](lenovo-tablet-0.11.0.csv)

Android Files opened the PDF, a production CBZ and a production RAR comic using local document URIs. The RAR source had a CBZ suffix, so its test copy used the CBR extension with the original archive bytes. The two sides of the PDF spread matched physical pages 20 and 21 (printed pages 38–41) against independent reference renders. The tester could read both body text and diagram labels at normal reading distance. In both comics the left and right images matched archive pages 2 and 3 in natural order. Reopening from Files after a force-stop reproduced the same reading-area pixels. The RAR comic had 22 pages, so the benchmark that requires page 23 used a second RAR comic. The PDF and CBZ gesture fixtures also passed wheel, Space, pinch, rotation, cover order and fitted reopen checks. In a follow-up build, Files opened both a RAR labeled CBZ and a ZIP labeled CBR directly. The mislabeled RAR showed the same pages 2–3 before and after a process restart as its correctly labeled copy. Book details matched the title and series in a production ZIP’s ComicInfo.xml under either suffix and the title in the repository’s RAR fixture. The gesture check also passed from landscape with the tablet’s orientation lock enabled and restored that lock after rotating the display. The persistent default-app choice was outside this check.

### Five largest PDFs and five largest ZIP comics

The signed 0.11.0 benchmark on the same Lenovo used five PDFs (191–608 MB) and five CBZs (283–784 MB) from the original benchmark corpus. Each book was staged once on internal storage and run three times with the reader process reused. Each cell gives mean / maximum milliseconds to the final-resolution draw across 15 trials. All 150 operations met the one-second mean and two-second maximum targets. The longest operation was a PDF reopen at 454 ms. Android Files launch and process creation are outside this measurement. [Paired first and final draws by anonymous size rank](lenovo-largest-0.11.0.csv)

| Operation | PDF (ms) | CBZ (ms) |
|---|---:|---:|
| Open cover | 236 / 356 | 183 / 272 |
| Jump to page 20 | 149 / 186 | 70 / 150 |
| Enable spread 20–21 | 145 / 165 | 74 / 154 |
| Turn to spread 22–23 | 272 / 300 | 127 / 298 |
| Reopen saved spread | 381 / 454 | 204 / 383 |

### Dense spreads after 0.11.0

Two PDFs were chosen for their slowest first jumps in the earlier twelve-spread Android emulator run. On the Lenovo, 0.11.0 produced different final bitmap dimensions after a fresh process restart. For example, each page in spread A was 1007 × 1425 pixels after a jump and 1300 × 1840 after reopening. The development build measures the reading area before rendering. Its first visit and fresh-process reopen produced identical final bitmaps in all six paired trials. Sources were restaged between trials and Android's filesystem cache stayed enabled.

| Spread | First jump, mean / max | Fresh reopen with measured viewport only, mean / max | Fresh reopen with larger disk entries, mean / max |
|---|---:|---:|---:|
| A, physical pages 44–45 | 13,988 / 14,067 ms | 14,056 / 14,141 ms | 165 / 175 ms |
| B, physical pages 84–85 | 1,812 / 1,844 ms | 1,934 / 1,942 ms | 179 / 183 ms |

Across the six trials, the cover took 240 ms on average (P95 and maximum 296 ms), the first jump 7,900 ms (P95 and maximum 14,067 ms), and a fresh reopen 172 ms (P95 and maximum 183 ms). P95 uses nearest rank. The first complete and final draws coincided. Three of six first visits exceeded two seconds, all on spread A. Both spreads missed the one-second first-visit mean target. All twelve cover opens and reopens met both targets. [Paired tablet observations](lenovo-dense-spreads.csv)

A separate platform-renderer profile at 600 pixels per page width measured 140 ms to open page 44 and 4,190 ms to draw it. For page 85 those times were 1,252 ms and 257 ms. A direct diagnostic with the bundled PDFium library still took 6.45 s to draw page 44 at the final tablet resolution. First visits to these spreads remain tracked in [issue #15](https://github.com/utrost/RustReader/issues/15).

## Development build checks

On an Android emulator, the on-page match controls wrapped in both directions in an EPUB and advanced and wrapped in a PDF. With TalkBack enabled, an instrumentation check found the heading and paragraph nodes, opened a footnote, and verified accessibility focus on the original link after Back. With network access disabled, the installed English voice resumed a saved sentence after reopening, crossed into the next chapter, and reached the end of the book. The following checks cover the physical-device experience.

- With TalkBack enabled, open an EPUB with headings and a footnote. Swipe through the visible paragraphs, switch TalkBack's reading control to headings, and activate the footnote link. Choose **Back to reading position** and check that focus returns to the source passage. Test again after rotating the device.
- With an offline voice installed for the book's language, turn off network access, choose **More → Read aloud…**, and let the reader cross a page and chapter boundary. Pause mid-sentence through **More**, close the book, and reopen it. Choose **Read aloud… → Resume** and check that the interrupted sentence starts again. **Read from here** should start at the visible passage. Check a book whose language has no installed voice for the setup message.
- In an EPUB and a PDF, find a repeated word and open a match. Use the on-page arrows to wrap from the first match to the last and back. Tap the count to reopen the results at the selected match. Close the match controls and turn a normal page.

## Reporting a result

Include the device model, Android version, RustReader version, document type, and the step where the result differed. A page number and a description of what remained visible are enough for a private book. For e-ink, mention the refresh mode and whether the screen flashed or retained text from the previous page.

## Android default readers

In Android Files, tap the document normally. When Android asks which app to use, select RustReader and **Always**. To change an existing default, open **Settings → Apps → the current reader → Open by default → Clear defaults** (the wording varies). Tap the file again. A file manager's explicit **Open with…** chooser or its own reader assignment can override normal default resolution. Choose its file-type association when it offers one.

We verified the system resolver in Android 12 Files with another EPUB and PDF handler installed. The second EPUB and PDF each opened directly. A cold start restored the second EPUB passage and the selected PDF page. The physical BOOX checks used **Just once**. The BOOX hardware keys and persistent default-app choice still need confirmation. The Lenovo Files checks also used **Just once**.

