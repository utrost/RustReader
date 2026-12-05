# RustReader 0.6.0 performance checks

## PDF spreads

We tested twelve previously identified expensive spreads and the page-20 spread in each of the five largest PDFs. Values are milliseconds. P95 uses the nearest rank, which is the maximum for these sample sizes. The last column counts operations taking more than 2,000 ms.

| System and workload | Operation | Mean | P95 | Maximum | Over 2 s |
| --- | --- | ---: | ---: | ---: | ---: |
| Linux, expensive spreads | Jump to a previously viewed spread | 268 | 439 | 439 | 0/12 |
| Linux, expensive spreads | Reopen in a fresh process | 375 | 760 | 760 | 0/12 |
| Linux, five largest PDFs | Jump to a previously viewed spread | 274 | 331 | 331 | 0/5 |
| Linux, five largest PDFs | Reopen in a fresh process | 280 | 351 | 351 | 0/5 |
| Android 12 emulator, expensive spreads | Open at the beginning | 784 | 1,088 | 1,088 | 0/12 |
| Android 12 emulator, expensive spreads | First jump to the spread | 928 | 4,467 | 4,467 | 2/12 |
| Android 12 emulator, expensive spreads | Reopen in a fresh process | 777 | 960 | 960 | 0/12 |
| Android 12 emulator, five largest PDFs | Open at the beginning | 753 | 807 | 807 | 0/5 |
| Android 12 emulator, five largest PDFs | First jump to the spread | 371 | 431 | 431 | 0/5 |
| Android 12 emulator, five largest PDFs | Reopen in a fresh process | 736 | 784 | 784 | 0/5 |

The Linux reader ran on an Intel Core i5-9500, with a 1,000 × 760 X11 virtual display and warm filesystem caches. A reference render preceded the timed jump and reopen. The harness waited for the expected page and matching page pixels. With 0.5.0 on the same host, the twelve expensive jumps averaged 522 ms (1,889 ms maximum) and reopens averaged 503 ms (1,909 ms maximum). The five largest PDFs averaged 297 ms for the jump and 283 ms for reopening.

The x86-64 Android 12 emulator used a 1,200 × 1,800 display at 180 dpi. Each case used a fresh document revision. The benchmark waited for the complete spread, force-stopped the reader and reopened the same revision. Both page bitmap digests matched across the restart. The two slow first visits took 2.72 s and 4.47 s. On one of these pages the platform renderer spent 1.56 s opening the page and 0.74 s drawing it. On the other it spent 0.15 s opening the page and 3.64 s drawing it. The disk cache helps subsequent visits. Device storage, processor and e-ink refresh latency still need measurements on the physical readers.

## PDF metadata

The same 506 original PDFs were read once per version on the Linux host with local storage and warm filesystem caches. Timing starts after opening the document. Index preparation reads the cross-reference chain. The complete result includes Info fields, XMP and conversion for the details panel.

| Operation | Mean (ms) | P95 (ms) | Maximum (ms) | Over 2 s |
| --- | ---: | ---: | ---: | ---: |
| 0.2.0 complete fields | 88.10 | 387.23 | 1,268.79 | 0/506 |
| 0.6.0 index preparation | 0.93 | 3.82 | 17.35 | 0/506 |
| 0.6.0 complete fields | 1.11 | 4.20 | 17.48 | 0/506 |

All 12,512 displayed key/value rows from 0.2.0 were compared. The structured reader assigns some values different labels, retains original whitespace and preserves RDF collections and the raw XMP packet. All historical values could be located using those representations and whitespace trimming. Compared with 0.5.0, 504 of 506 complete JSON records matched exactly. For the other two, 0.6.0 recovered 22 additional Info occurrences from malformed dictionaries. Both recovery and the original metadata source are recorded.

On the three PDFs selected for their previously slow index recovery, we opened **Book details**, compared the populated panel with its reference image, turned a page with the panel open and checked the saved page. The panel appeared in 21.7, 22.0 and 25.2 ms (23.0 ms mean, 25.2 ms P95 and maximum). These are UI measurements. The table above measures the reader's field extraction.

The [0.2.0 baseline](performance-0.2.0.md) covers opening, navigation, search and restore across EPUB, PDF and comics. The [physical-device checklist](android-device-check.md) covers the BOOX and the 11-inch Android tablet.
