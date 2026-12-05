This directory contains otf-pdf-syntax 0.2.0 from crates.io, licensed under Apache-2.0. RustReader uses a local copy to fix classic cross-reference tables split across parser read windows. An incomplete row at the window boundary requests more input. Strict parsing still validates the complete table before metadata editing. This applies to tables in older incremental revisions as well as the active revision.

The changed upstream file is `src/xref.rs`. RustReader's regression uses `tests/fixtures/metadata-index.pdf`. Recheck the upstream parser and remove this copy when a release includes the fix.

The file-backed parser also retains the bytes it has already read when an object
or cross-reference table spans several read windows. Each expansion reads the
new suffix and observes the configured object-size limit.
