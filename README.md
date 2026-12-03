# RustReader

Open an EPUB, PDF, CBZ or CBR from the folder where you keep it. RustReader remembers where you stopped in each book on that device. Opening a book reads that file and its small position record. Your folder structure and book metadata stay intact.

## Install

Download the package for your system from [GitHub Releases](https://github.com/utrost/RustReader/releases). Extract desktop archives before launching. The packages include their PDF engine and comic decoder.

| System | Package | First launch |
| --- | --- | --- |
| Windows 10 or newer, x64 | `RustReader-windows-x86_64.zip` | Open `rustreader.exe` in the extracted folder. |
| Apple silicon Mac, macOS 13 or newer | `RustReader-macos-arm64.zip` | Move RustReader.app to Applications and open it. |
| Linux x86-64, glibc 2.39 or newer | `RustReader-linux-x86_64.tar.gz` | Run `./rustreader` in the extracted folder. Built on Ubuntu 24.04. |
| Android 8.0+ · ARM64 or x86-64 | `RustReader-android.apk` | Open the signed APK and allow installation from the downloading app if prompted. |

The Windows package links the Visual C++ runtime statically. Windows ships an unsigned executable. The Mac app is ad-hoc signed and unnotarized. The operating system may ask you to approve the first launch. Keep the executable, PDF library and notices together.

## Open from your file manager

- **Windows** — Choose **Open with → Choose another app** on a book, then browse to the extracted executable.
- **Mac** — Choose **Open With → RustReader** in Finder. To change the default for an extension, use **Get Info → Open with → Change All**.
- **Linux** — Copy the supplied `packaging/rustreader.desktop` to `~/.local/share/applications/`. Point its `Exec` entry to the extracted executable or put a symlink named `rustreader` on your graphical session’s PATH. To install its icon, copy `packaging/icons/rustreader.svg` into `~/.local/share/icons/hicolor/scalable/apps/`. Select RustReader via **Open With**.
- **Android** — Use **Open with RustReader** in a file manager or tap **Open** in RustReader for the system document picker. See the [Android guide](https://github.com/utrost/RustReader/blob/v0.2.0/android/README.md).

The desktop app also accepts a dropped file or a path on the command line.

## Read

| | EPUB | PDF | CBZ and CBR |
| --- | --- | --- | --- |
| Navigation | Paged text, adjustable type size, hierarchical contents, footnotes and return links | Page number, embedded bookmarks, fit width, fit page and zoom | Page number, natural filename order, fit width, fit page and zoom |
| Search | Search chapter text and jump to a passage | Search embedded text and highlight the selected match | Metadata filter |
| Book details | Contributors, identifiers, languages, subjects, descriptions, refinements and custom fields | Document information, custom properties and XMP fields | Embedded ComicInfo.xml fields |
| Resume | Chapter, text offset or illustration and type size | Page, spread, zoom, fit and scroll | Page, spread, zoom, fit and scroll |

On desktop, arrows or Page Up and Page Down turn pages. Ctrl+O opens a file and Ctrl+F focuses Find. Use Command on a Mac. Enter runs the search, F3 and Shift+F3 visit the next and previous occurrence, and Escape closes the panel. **Book details** keeps the passage visible and lets you filter long metadata lists. Search results appear as chapters or PDF pages are scanned. Scanned PDFs require an existing text layer for text search.

Choose **Two-page spread** for a comic or PDF. The cover stands alone, followed by pages 2–3, 4–5 and so on. Jumping to a page opens its spread. Layout is saved separately for each file. If a scan is damaged, its printed page number and the readable facing page remain visible.

EPUB pagination measures the available space. Changing type size or window size keeps your text location visible. The reader supports headings, bold, italics, internal links, and raster and SVG illustrations. Illustrations get their own reading area. Publisher CSS, fixed-layout EPUB, DRM and complex table layouts are outside this release. Comics support JPEG, PNG, WebP, GIF (first frame) and BMP.

The [0.2.0 performance report](docs/performance-0.2.0.md) covers large books, searches, cold Android launches and solid RAR seeks.

## Local reading state

Desktop position records are small JSON files keyed by canonical file path. Moving or renaming a book gives it a new record. For a long EPUB chapter, the record can also hold up to 8,192 page boundaries. RustReader reuses these when the chapter, fonts and viewport still match. Solid RAR comics may require decompressing all preceding pages on the first jump. Both desktop and Android retain up to 128 MiB of verified comic entries in the app cache for revisits. RustReader migrates 0.1.x EPUB passage records when you open them. Old scroll positions are approximate because the older format did not record the window dimensions.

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
