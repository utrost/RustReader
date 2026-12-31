# Release highlights

**0.13.0 for Android.** Open Markdown documents with formatted text, local images and offline Mermaid diagrams. Use Contents to jump to headings or Find to search the text. Reopening a document restores your passage. [Download the signed Android release](https://github.com/utrost/RustReader/releases/tag/v0.13.0)

**0.11.0.** On desktop, PDF text highlights as you drag the cursor across it. On desktop and Android, select an EPUB or PDF quotation and append it to a linked note in Nextcloud Library after reviewing the citation and return link. This requires an owned, paired book, a compatible Library server and the linked-notes device permission. [Linked-note setup](library-passage.md#send-a-quotation-to-a-linked-note)

**New in 0.10.0.** Browse private lists and shelves in Nextcloud Library, search the current catalogue and download a book for offline reading. After pairing an edition, publish or pull a reading place on Android and desktop. [Reading-place setup](library-passage.md)

On desktop, **Continue reading** opens the most recent book at its saved chapter or page. The start window also lists up to four other recent books. In **Find**, open **Filters** to change the scope or use regular expressions, case matching and whole words. Active filters remain visible when collapsed. Selecting EPUB or PDF text places its actions beside the passage. In **Book details → Edit metadata → Review changes**, choose **Save to open book** or **Save edited copy…** directly from the comparison.

On Android, opening a Find result shows previous and next match controls on the reading page. Tap the count to return to the result list. EPUB pages expose paragraphs, headings and links to TalkBack. **More → Read aloud…** reads EPUB text with an installed offline voice and remembers the current sentence when paused.

**New in 0.8.0.** Open multiple books in desktop tabs. Inactive tabs release their renderers and restore your reading position when selected. **More → Recent books…** remembers ten books on desktop and Android and follows in-app renames. **View → Auto-crop margins** fits PDFs and comics to their content. RustReader now uses AGPL-3.0-only.

**New in 0.7.0.** Save EPUB and PDF metadata to the open book on writable Android storage or desktop. The filename dropdown includes a surname-first format. Sync an edited local copy back to Nextcloud and optionally rename the remote file to match. RustReader checks for server changes and filename collisions.

**New in 0.6.0.** Find a phrase across two PDF pages or adjacent EPUB chapters. Fit a PDF or comic to its printed content, look up a selected word offline, copy a figure with a caption and citation, or export highlights and comments to a new PDF. **More → Open from Nextcloud** browses one remote folder at a time and opens a local copy in your chosen download folder.

**New in 0.5.0.** Open **View → Continuous vertical** to scroll through a PDF or comic with one page below the next. Drag across PDF text on desktop or hold a word on Android to copy, highlight or add a note. **Navigate** groups contents, thumbnails and saved places. **More** contains book details, extraction and settings. The page counter opens page navigation.

Version **0.4.0** adds repeat-search caching, case and whole-word filters, PDF region extraction, local English/German OCR with word highlights, metadata editing and filename previews, and selection and export across page or chapter boundaries. For a PDF page whose header is selectable but whose body is scanned, choose **Recognize text in page images** from an empty Find result. A 389-page PDF returned 517 matches in 839 ms on an already-running Android 15 emulator, with the first match available in 14 ms. Reopening reduced the full search to 32 ms. On a freshly booted emulator, the same search took 4.14 s, with the first match available in 60 ms. These are individual runs. [Search measurements](reading-roadmap.md#local-search-timings)
