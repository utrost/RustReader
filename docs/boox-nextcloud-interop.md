# BOOX and Nextcloud interoperability, 10 December 2026

**With Tailscale active on the BOOX, RustReader browsed Nextcloud over HTTPS, downloaded an EPUB and uploaded an edit made on the reader.** The original Wi-Fi-only test reached Nextcloud over LAN HTTP. KOReader could browse Library and synchronize its reading position on that route. RustReader requires HTTPS.

The physical device was a BOOX Go 10.3, Android 12, firmware 4.2, with Chromium 111. The live server reported Nextcloud 34.0.6 and Library 0.4.0-rc.1. Its deployed reader routes included OPDS and KOReader sync. The account had Nextcloud Text enabled and Notes disabled. Tests used two temporary accounts, two synthetic EPUBs, a 24-page PDF and a CBZ.

## RustReader 0.10.0 release candidate

The physical BOOX ran the Android code from [RustReader #66](https://github.com/utrost/RustReader/pull/66) in a temporary side-by-side installation. The Nextcloud server had the passage routes from [Library #367](https://github.com/utrost/Library/pull/367). The BOOX connected directly over Tailscale HTTPS. The desktop used the same HTTPS address and verified its certificate through a USB-controlled TCP relay on the BOOX. Instrumentation exercised the Android reader activity and native client. The desktop test exercised the reader engine and network client.

| Interaction | Observed result |
| --- | --- |
| Discover and acquire | The BOOX opened the catalogue, entered the private **Reiseliste** list, searched for **Flusschronik**, and downloaded an EPUB matching the paired SHA-256. The root feed took 110 ms on the successful acquisition run. The downloaded book reopened on the BOOX after the disposable Nextcloud account was deleted. |
| Resume after changing type size | The BOOX published the passage beginning **Flussmarke 1.080.**. The desktop opened the downloaded edition at font size 32, pulled the same passage and published chapter two. The BOOX pulled chapter two. |
| Conflicting offline positions | The BOOX tried publishing with its earlier generation. RustReader retained that local place, pulled the desktop position, restored the saved BOOX passage, and published the intentional backward move. Desktop pulled **Flussmarke 1.080.** again. The desktop also recovered its last unsent place after a disconnected publish. |
| Private and replaced editions | A registered share recipient could download the selected EPUB and could not read the owner's passage. After grant revocation the saved acquisition URL failed. Replacing the owner's EPUB invalidated its previous passage revision. Library's version 1 passage exchange is available for owned books. Recipients can read shared acquisitions and keep a local RustReader position. |

On a separate disposable Nextcloud with **250,000 synthetic catalogue entries**, the Rust client received 24 books on the first books page in **638 ms** (one local TLS request, one observation). From the root through a download, the test recorded seven GETs in order: catalogue root, first books page, explicitly requested second page, lists directory, private list, list-scoped search for **Über den Fluss**, and the selected EPUB. It observed zero cover requests. The pages contained distinct books and the download matched the original SHA-256.

## Follow-up with Tailscale on the BOOX

The BOOX reached the live Nextcloud 34.0.6 instance at its advertised tailnet hostname with normal certificate verification. An anonymous WebDAV request received the expected HTTP 401 challenge. USB provided device control only. The test used the Android build from [RustReader #62](https://github.com/utrost/RustReader/pull/62), installed alongside the released app.

| Check | Result |
| --- | --- |
| Browse and download | **Check connection** accepted the personal HTTPS WebDAV address. After sign-in with a temporary app password, RustReader listed the test folder and opened its EPUB. The downloaded file’s SHA-256 matched the source. |
| Edit and upload | In **Book details → Edit metadata**, the tester changed the title and saved the open book. **Upload edited book to Nextcloud** updated the remote EPUB. An independent download matched the edited BOOX file byte for byte and contained the new title. |
| Open a file link | An Android VIEW intent carrying the Nextcloud file ID opened RustReader’s confirmation. The reader returned to the edited book with a single local copy. |
| Protect a newer revision | After a separate client replaced the server file, selecting it for upload showed the revision-conflict message. An independent download confirmed that the newer server bytes survived. |

The temporary Nextcloud account, device folder and test installation were removed after verification.

## Original Wi-Fi-only results

| Workflow | Result on the BOOX |
| --- | --- |
| Library in Chromium | After continuing past Nextcloud’s unsupported-browser warning, the catalogue showed all four publications. The German EPUB opened in Library. After two touch scrolls and reopening, the reader showed the same paragraph at the same scroll offset. Adding a favorite persisted. |
| PDF and CBZ in Chromium | The PDF opened a PDF.js frame, but its script failed with **Invalid regular expression flags**. No page canvas appeared. The CBZ opened the Files sharing sidebar, with no comic page. RustReader displayed the downloaded PDF and turned to page 3 with the USB server route removed. |
| RustReader browsing and file sync | **More → Open from Nextcloud** asked for a local folder and credentials before reporting that the LAN WebDAV URL required HTTPS. The tailnet name did not resolve on the BOOX. The Library details page offered its ordinary Open action on HTTP. Native browsing, the external handoff and native upload could not complete on this network. |
| WebDAV on Wi-Fi | A protocol client running on the BOOX listed the nested folder, wrote and fetched a file, renamed it and deleted it. A stale conditional write returned 412. Additional USB tests verified a matching-revision replacement, rejection of an occupied rename target and a moved file retaining its searchable Nextcloud file ID. |
| OPDS browsing and acquisition | Released KOReader v2026.07.1 ran on the BOOX. Its catalogue client found six navigation entries, listed four books, discovered search and downloaded the German EPUB over Wi-Fi. Its SHA-256 matched the source. Separate on-device requests verified exact bytes for both EPUBs, PDF and CBZ, private-list filtering, empty search results, cover responses and partial downloads. RustReader has no OPDS source selector. |
| Reading-position sync | KOReader opened the acquired EPUB. Three physical-device tap events advanced to paragraph 18 at 7.69%. A peer read the exact locator. After the peer restored the original heading, KOReader pulled it and returned to page 1 of 52. A separate two-writer protocol check returned 409 for a stale push and succeeded after a fresh pull. Library’s web reader retained its own checkpoint. Turning pages in RustReader left that checkpoint unchanged. |
| Notes and highlights | On the BOOX, **Book notes → Create reading note** created a linked Markdown file. Its link opened Nextcloud Text, and an independently fetched copy contained the edit. RustReader’s **Add here** note appeared locally and in its Markdown export. Uploading and attaching that export produced a second linked note. The original Library note did not acquire the RustReader annotation. A separate annotated PDF export kept a standard text annotation on page 3 after a byte-for-byte WebDAV round trip. |
| Sharing and disconnecting | A second account could discover the one-book shared list over OPDS and download its EPUB. The owner’s private lists stayed private. Revoking the grant removed the listing and the old acquisition URL returned 404. A temporary read-only Files share downloaded directly over Wi-Fi and returned 404 after revocation. Disconnecting an OPDS device returned 401 on its feed while its separately authorized WebDAV access still worked. |

The browser and Text interactions used Chromium **on the physical device** through USB forwarding to the live server. KOReader used the LAN. Its client actions were automated with temporary test credentials and a pre-paired edition. The three page turns used Android touch input. A protocol peer supplied the remote checkpoint. RustReader’s note uploads and attachment were exercised as manual file transfers using on-device WebDAV and the Library API. This run did not verify native HTTPS WebDAV upload in RustReader or an unattended annotation sync.

## What to improve first

1. **Check connectivity before asking for credentials and a folder.** The reader can reject an HTTP address immediately. For an unreachable HTTPS name, explain what address needs to work from the device. Keep the HTTPS requirement. [RustReader #60](https://github.com/utrost/RustReader/issues/60)
2. **Make actions say what they transfer.** In RustReader, “Sync changes to Nextcloud” handles an edited file. Readers looking for shelf browsing, a reading position or shared notes need distinct actions and feedback. [Catalogue browsing #39](https://github.com/utrost/RustReader/issues/39), [reading positions #40](https://github.com/utrost/RustReader/issues/40), [book-linked passages #41](https://github.com/utrost/RustReader/issues/41)
3. **Pair a book where the user is already looking at it.** Library’s KOReader setup asks for a publication number from a URL and, for shared books, a grant number from another URL. The eventual sync worked, but these identifiers make setup difficult on e-ink. [Library #364](https://github.com/utrost/Library/issues/364)
4. **Give users a visible fallback for PDF and comics.** EPUB worked after the browser warning. The same Open label for the other formats led to a blank viewer or a file sidebar. Put Download or an available external reader alongside Open. [Library #363](https://github.com/utrost/Library/issues/363)

Two device-specific details affected the test. Android initially reported RustReader disabled, so Files opened the EPUB in NeoReader. Enabling RustReader restored it to the chooser. Play Protect interrupted the first KOReader installation attempt. After the retry, Android Files launched the released client through its normal chooser.
