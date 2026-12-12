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

The 11-inch tablet still needs a run on the dense photography PDF. Record the device, file provider, display size and cache conditions with the exported CSV.

## Development build checks

On an Android emulator, the on-page match controls wrapped in both directions in an EPUB and advanced and wrapped in a PDF. With TalkBack enabled, an instrumentation check found the heading and paragraph nodes, opened a footnote, and verified accessibility focus on the original link after Back. With network access disabled, the installed English voice resumed a saved sentence after reopening, crossed into the next chapter, and reached the end of the book. The following checks cover the physical-device experience.

- With TalkBack enabled, open an EPUB with headings and a footnote. Swipe through the visible paragraphs, switch TalkBack's reading control to headings, and activate the footnote link. Choose **Back to reading position** and check that focus returns to the source passage. Test again after rotating the device.
- With an offline voice installed for the book's language, turn off network access, choose **More → Read aloud…**, and let the reader cross a page and chapter boundary. Pause mid-sentence through **More**, close the book, and reopen it. Choose **Read aloud… → Resume** and check that the interrupted sentence starts again. **Read from here** should start at the visible passage. Check a book whose language has no installed voice for the setup message.
- In an EPUB and a PDF, find a repeated word and open a match. Use the on-page arrows to wrap from the first match to the last and back. Tap the count to reopen the results at the selected match. Close the match controls and turn a normal page.

## Reporting a result

Include the device model, Android version, RustReader version, document type, and the step where the result differed. A page number and a description of what remained visible are enough for a private book. For e-ink, mention the refresh mode and whether the screen flashed or retained text from the previous page.

## Android default readers

In Android Files, tap the document normally. When Android asks which app to use, select RustReader and **Always**. To change an existing default, open **Settings → Apps → the current reader → Open by default → Clear defaults** (the wording varies). Tap the file again. A file manager's explicit **Open with…** chooser or its own reader assignment can override normal default resolution. Choose its file-type association when it offers one.

We verified the system resolver in Android 12 Files with another EPUB and PDF handler installed. The second EPUB and PDF each opened directly. A cold start restored the second EPUB passage and the selected PDF page. The physical BOOX checks used **Just once**. Its persistent default and hardware keys still need confirmation, as does latency on the 11-inch tablet.

