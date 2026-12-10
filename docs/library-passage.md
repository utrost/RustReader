# Exchange a reading place with Nextcloud Library

Open the book in Library, choose **Reading tools → Exchange reading place → Save reading place**, and transfer the small JSON file to the other device. In RustReader open the same original book, choose **More → Import Library reading place** (on desktop, **More → Library reading place → Import reading place**), and select the JSON. After reading, export a new reading place and import it in Library. The preview lets you choose an earlier or later place.

The version 1 document has the protocol name `library-passage`, an edition and a point. The edition contains the decimal Nextcloud file ID, byte size, SHA-256 of the entire original, Library revision and an opaque account and installation binding. RustReader hashes its local file in the background on explicit exchange. The first successful import pairs the book. Later imports must match that pairing. File names do not identify editions.

A fixed-page point records a one-based physical page. A reflowable EPUB point records its zero-based spine section, SHA-256 of the UTF-8 archive path, and an excerpt of up to 96 Unicode characters. Each renderer resolves the excerpt in its own text after accounting for whitespace. A missing or ambiguous passage leaves the book at its current place. An illustration without a text anchor cannot be exchanged.

The selected JSON can contain a quotation. A private synced folder or the Android Nextcloud document picker can transfer it with the user's existing Files permissions. Keep both files when two devices have diverged and choose the intended place explicitly. Revoking Files access prevents further transfers through that account. An already downloaded copy stays on its device. Display settings stay local.
