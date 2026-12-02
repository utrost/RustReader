# RustReader

A desktop reader for EPUB, PDF, CBZ and CBR files stored in ordinary folders. Open a file from your file manager, the Open dialog, the command line, or by dropping it into the window. Each computer remembers the passage or PDF page, zoom and scroll offset for each previously opened path. The app reads one book at a time and leaves the book files untouched.

## Install a release

Download the archive for your operating system from [GitHub Releases](https://github.com/utrost/RustReader/releases). Extract it before opening the app.

| System | Package | Launch |
| --- | --- | --- |
| Linux x86-64 | `RustReader-linux-x86_64.tar.gz` | Run `./rustreader` in the extracted folder. Built on Ubuntu 24.04. |
| Windows x86-64 | `RustReader-windows-x86_64.zip` | Open `rustreader.exe`. |
| Mac with Apple silicon | `RustReader-macos-arm64.zip` | Move RustReader.app to Applications. |

EPUB, CBZ and CBR work with the extracted reader. For PDF install the Poppler utilities described below. The Windows executable is unsigned and the macOS app is ad-hoc signed and unnotarized. Your operating system may ask you to approve the first launch.

## Build from source

Install a current stable Rust toolchain and a C++ compiler for the bundled UnRAR decoder. PDF support also requires Poppler’s `pdfinfo` and `pdftoppm` executables on PATH. On Debian/Ubuntu these are in `poppler-utils`, and on macOS Homebrew provides them in `poppler`. On Windows put the folder containing the Poppler executables on PATH.

```sh
cargo build --release --locked
cargo run --release --locked -- "/path/to/book.epub"
```

The executable is `target/release/rustreader` (or `rustreader.exe` on Windows). Run it without arguments to open a window. On Linux the app needs a graphical desktop with OpenGL and uses an available file-dialog helper such as Zenity.

## File-manager integration

- **Linux** — Put the executable on your graphical session’s PATH (for example in `~/.local/bin`). Copy `packaging/rustreader.desktop` to `~/.local/share/applications/`. Select RustReader via **Open With** for each file type. An absolute executable path in the desktop file also works.
- **Windows** — Use **Open with → Choose another app** on each file type and browse to `rustreader.exe`.
- **macOS** — After the release build, run `sh packaging/macos.sh` from the project root and copy `target/release/RustReader.app` to Applications. Use Finder’s **Open With** menu. The local bundle uses an AppleScript launcher for Finder document-open events.

## Comic books and two-page spreads

RustReader reads CBZ (ZIP) and CBR (RAR) comics directly. Pages are ordered naturally by their archive paths, so page 2 precedes page 10. Supported image formats are JPEG, PNG, WebP, GIF (first frame), and BMP. **Book details** displays text fields in an embedded ComicInfo.xml.

Comics and PDFs open in single-page mode by default. Select **Two-page spread** to keep the first page by itself, then display pages 2–3, 4–5 and so on from left to right. Arrow keys move one spread at a time. Entering a page number opens the spread containing it. The reader saves the layout separately for each file.

## EPUB pagination in 0.2.0

EPUB pages fit the available reading area. Changing the window size or type size, or opening Book details, keeps the current text location visible. Next begins at the first unread line. The reader measures the active chapter as needed and saves a spine entry and text offset. Earlier passage records are translated when opened; old scroll offsets are approximate because the original window dimensions were never saved.

The release also includes a signed **Android beta** for ARM64 and x86-64. Open EPUB, PDF, CBZ or CBR files from the system picker. The Android app supports touch pagination, pinch zoom for fixed-layout pages, optional spreads and per-file resume. See [Android installation and build instructions](android/README.md).

## PDF performance in 0.1.1

RustReader passes lossless RGB pixels directly from Poppler to the reader and reuses a visible page when switching to a spread. The raster resolution remains unchanged.

| Operation | Previous mean | 0.1.1 mean | 0.1.1 maximum |
| --- | ---: | ---: | ---: |
| Open | 1,206 ms | 277 ms | 328 ms |
| Jump to page 20 | 1,646 ms | 216 ms | 261 ms |
| Switch to pages 20–21 | 3,093 ms | 215 ms | 255 ms |
| Turn to pages 22–23 | 2,802 ms | 421 ms | 505 ms |
| Reopen the saved spread | 2,910 ms | 518 ms | 598 ms |

Measured on Linux with an Intel Core i5-9500, a virtual display and the OS file cache enabled. Each operation was measured three times on each of five PDFs (182–580 MiB), from the start of the operation to frame preparation. Across the 75 measurements, the mean was 329 ms.

## Reading

Left and right arrow keys move between EPUB pages or PDF pages. EPUB provides chapter navigation, text size, and text search across the open book. Book details shows package metadata including custom EPUB fields. PDF provides direct page selection, zoom, fit-to-width and document information. PDF pages render on demand. Search scans EPUB text when requested.

EPUB display currently supports text, paragraph boundaries and image alternative text. Publisher CSS, inline images, fixed-layout EPUB and DRM are unsupported. PDF pages are rendered images; PDF text selection and search are unavailable. Moving or renaming a file gives it a new reading-position record. Position records are JSON files in the OS local application-data directory under RustReader’s positions folder.

The earlier HTML interaction mockup remains in `index.html`.
