# RustReader for Android

The 0.2.0 Android beta runs on Android 8.0 and newer with an ARM64 or x86-64 ABI. Install the signed APK from the GitHub release. The reader works offline.

Use **Open** to choose a book or use **Open with RustReader** from a file manager. Tap the left or right side of the text, swipe horizontally, or use the arrow buttons. **Aa** adjusts the type size. **Contents** jumps between chapters. **More** opens metadata and text search.

Reading positions stay on this device. PDF and comic pages support pinch zoom, panning, fit width, direct page jumps and cover-first two-page spreads. Book details shows the archive metadata for comics and the filename and page count for PDFs. The app retains access when the document provider grants persistent permission. If the provider revokes access, select the book again. Seekable documents open directly; a stream-only provider uses a temporary app-cache copy (up to 2 GiB).

The APK includes the shared EPUB and comic readers and uses Android PdfRenderer for PDFs. EPUB rendering supports text and image descriptions. CBZ and CBR pages display in natural filename order. Physical BOOX refresh and ghosting measurements and Android tablet benchmarks are tracked on the [roadmap](https://github.com/utrost/RustReader/issues/4).

## Build and sign

On a Linux x86-64 build host, install a stable Rust toolchain, JDK 17, zip, Android platform 35, build-tools 36.0.0 and NDK 28.2.13676358. Set `ANDROID_HOME` to the SDK root. From the repository root run

```sh
rustup target add aarch64-linux-android x86_64-linux-android
android/build-native.sh
android/package.sh
```

The independent Android workflow produces the aligned unsigned APK. Sign it using the release keystore outside the repository and verify the resulting APK before distribution.

```sh
"$ANDROID_HOME/build-tools/36.0.0/apksigner" sign --ks "$RUSTREADER_KEYSTORE" --out android/build/RustReader-android.apk android/build/RustReader-unsigned.apk
"$ANDROID_HOME/build-tools/36.0.0/apksigner" verify --verbose android/build/RustReader-android.apk
```

## Run the tablet timing suite

The separate instrumentation APK measures the installed reader in a running Android process. Build it with `android/benchmark/package.sh`, sign it with the same key as the app and install both APKs on the test device. Start RustReader once, then stage a PDF or CBZ with at least 23 pages in the app-specific files folder. For example:

```sh
adb shell mkdir -p /sdcard/Android/data/org.rustreader.app/files
adb push sample.pdf /sdcard/Android/data/org.rustreader.app/files/benchmark.pdf
adb shell am instrument -w -e file benchmark.pdf org.rustreader.benchmark/org.rustreader.app.TabletBenchmark
```

The runner resets only the dedicated benchmark document's position. It reports three trials of activity open, jump to page 20, enable pages 20–21, turn to 22–23 and reopen the saved spread. Timings end when the expected page images have been assigned to the view. Report device, storage and cache conditions alongside results. BOOX physical refresh latency needs a separate hardware measurement.
