#!/usr/bin/env bash
# Build the test runner separately from the distributable app.
set -euo pipefail
cd "$(dirname "$0")/.."
sdk="$ANDROID_HOME/platforms/android-35/android.jar"
tools="$ANDROID_HOME/build-tools/36.0.0"
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
mkdir -p "$work/app" "$work/test" "$work/dex" build
python3 ocr-assets.py "$work" --classes-only
javac --release 8 -classpath "$sdk:$work/ocr.jar" -d "$work/app" app/src/main/java/org/rustreader/app/*.java
javac --release 8 -classpath "$sdk:$work/app" -d "$work/test" benchmark/*.java
jar cf "$work/test.jar" -C "$work/test" .
jar cf "$work/app.jar" -C "$work/app" .
"$tools/d8" --min-api 26 --lib "$sdk" --classpath "$work/app.jar" --output "$work/dex" "$work/test.jar"
mkdir -p "$work/assets"
cp ../LICENSE "$work/assets/RustReader-AGPL-3.0.txt"
cp ../tests/fixtures/embedded/{utf16.epub,qualified.pdf,utf16.cbr,utf16.cbz} "$work/assets/"
cp ../packaging/notices/RustReader-source.txt "$work/assets/"
"$tools/aapt2" link -A "$work/assets" -I "$sdk" --manifest benchmark/AndroidManifest.xml -o "$work/base.apk"
(cd "$work/dex"; zip -q -0 ../base.apk classes.dex)
"$tools/zipalign" -f -P 16 4 "$work/base.apk" build/benchmark-unsigned.apk
