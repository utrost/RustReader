# Marsh Atlas interoperability corpus

These three synthetic editions contain two contributors with the same name and different roles, repeated qualified subjects, ISBN aliases and a custom bibliography. The PDF has independent Info and XMP values. The XML sources and expected catalog values live in this directory. Generate portable copies for either project with `python3 tests/catalog_corpus.py /tmp/marsh-editions`. Choose a directory without existing editions of the same name.

## Run the reader checks

Build the desktop reader and stage PDFium beside it, as described in the project's build instructions. Put Cargo and Poppler's `pdfinfo` and `pdftoppm` on your path. From the repository root, run

```sh
python3 tests/check_library_roundtrip.py target/debug/rustreader
```

For a release build, use `target/release/rustreader --release`. The test uses the same edited-copy writer as the desktop metadata editor. It reopens each output, compares the full package metadata or XMP tree, checks the PDF Info dictionary and compares the EPUB members or rendered PDF page with the original. EPUB 3 permits an updated modification timestamp.

## Include Nextcloud Library

The integration leg was exercised with Nextcloud 34.0.6 and Library 0.4.0-rc.2 (source revision `0a6d60a389eeebf7c7338f985be54756cb3be7ce`). The stock rc.2 package fails the final PDF Info check. All three editions pass with the incremental PDF trailer fix. [Library issue 336](https://github.com/utrost/Library/issues/336)

Use the disposable instance helper in your Library checkout. For example, with a built Library archive containing the fix, run

```sh
export LIBRARY_LISTS_PREFIX=rustreader-roundtrip
export LIBRARY_LISTS_WORK_DIR=/tmp/rustreader-roundtrip-instance
export NC_VERSION=34.0.6
export LIBRARY_TEST_ARCHIVE=/absolute/path/to/library-package.tar.gz
bash ../Library/scripts/dev-lists-instance.sh start
python3 tests/check_library_roundtrip.py target/debug/rustreader --container rustreader-roundtrip-34-0-6
bash ../Library/scripts/dev-lists-instance.sh stop
```

The harness checks the disposable container label and creates a temporary Nextcloud user. It scans the originals, curates the catalog title, uploads the reader edits through Nextcloud's filesystem and verifies that the scanner reports a conflict and retains the curated title. It then changes the embedded publisher through Library and reopens all three books in RustReader. For the PDF, a synthetic reviewed provider receipt exercises the write-back service without contacting a metadata provider. The harness deletes its temporary user when it finishes.
