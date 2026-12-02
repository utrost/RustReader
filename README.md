# RustReader

A desktop reader for EPUB and PDF files stored in ordinary folders. Open a file from your file manager, the Open dialog, the command line, or by dropping it into the window. Each computer remembers the passage or PDF page, zoom and scroll offset for each previously opened path. The app reads one book at a time and leaves the book files untouched.

## Install a release

Download the archive for your operating system from [GitHub Releases](https://github.com/utrost/RustReader/releases). Extract it before opening the app.

| System | Package | Launch |
| --- | --- | --- |
| Linux x86-64 | `RustReader-linux-x86_64.tar.gz` | Run `./rustreader` in the extracted folder. Built on Ubuntu 24.04. |
| Windows x86-64 | `RustReader-windows-x86_64.zip` | Open `rustreader.exe`. |
| Mac with Apple silicon | `RustReader-macos-arm64.zip` | Move RustReader.app to Applications. |
| Intel Mac | `RustReader-macos-x86_64.zip` | Move RustReader.app to Applications. |

EPUB works with the extracted reader. For PDF install the Poppler utilities described below. The Windows executable is unsigned and the macOS app is ad-hoc signed and unnotarized. Your operating system may ask you to approve the first launch.

## Build from source

Install a current stable Rust toolchain. PDF support also requires Poppler’s `pdfinfo` and `pdftoppm` executables on PATH. On Debian/Ubuntu these are in `poppler-utils`, and on macOS Homebrew provides them in `poppler`. On Windows put the folder containing the Poppler executables on PATH.

```sh
cargo build --release --locked
cargo run --release --locked -- "/path/to/book.epub"
```

The executable is `target/release/rustreader` (or `rustreader.exe` on Windows). Run it without arguments to open a window. On Linux the app needs a graphical desktop with OpenGL and uses an available file-dialog helper such as Zenity.

## File-manager integration

- **Linux** — Put the executable on your graphical session’s PATH (for example in `~/.local/bin`). Copy `packaging/rustreader.desktop` to `~/.local/share/applications/`. Select RustReader via **Open With** for each file type. An absolute executable path in the desktop file also works.
- **Windows** — Use **Open with → Choose another app** on each file type and browse to `rustreader.exe`.
- **macOS** — After the release build, run `sh packaging/macos.sh` from the project root and copy `target/release/RustReader.app` to Applications. Use Finder’s **Open With** menu. The local bundle uses an AppleScript launcher for Finder document-open events.

## Reading

Left and right arrow keys move between EPUB passages or PDF pages. EPUB provides chapter navigation, text size, and text search across the open book. Book details shows package metadata including custom EPUB fields. PDF provides direct page selection, zoom, fit-to-width and document information. PDF pages render on demand. Search scans EPUB text when requested.

EPUB display currently supports text, paragraph boundaries and image alternative text. Publisher CSS, inline images, fixed-layout EPUB and DRM are unsupported. PDF pages are rendered images; PDF text selection and search are unavailable. Moving or renaming a file gives it a new reading-position record. Position records are JSON files in the OS local application-data directory under RustReader’s positions folder.

The earlier HTML interaction mockup remains in `index.html`.
