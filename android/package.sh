#!/usr/bin/env bash
# Package the JNI libraries and Activity from an existing native build.
set -euo pipefail
cd "$(dirname "$0")"
: "${ANDROID_HOME:?Set ANDROID_HOME to the Android SDK}"
sdk="$ANDROID_HOME/platforms/android-35/android.jar"
tools="$ANDROID_HOME/build-tools/36.0.0"
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
mkdir -p "$work/classes" "$work/dex" "$work/lib" build
python3 ocr-assets.py "$work"
javac --release 8 -classpath "$sdk:$work/ocr.jar" -d "$work/classes" app/src/main/java/org/rustreader/app/*.java
jar cf "$work/classes.jar" -C "$work/classes" .
"$tools/d8" --min-api 26 --lib "$sdk" --output "$work/dex" "$work/classes.jar" "$work/ocr.jar"
mkdir -p "$work/assets/notices"
cp ../LICENSE "$work/assets/notices/RustReader-AGPL-3.0.txt"
cp notices/*.txt ../packaging/notices/*.txt "$work/assets/notices/"
cp -R ../packaging/notices/libjpeg-turbo "$work/assets/notices/"
cp -R app/build/native-libs/. "$work/lib/"
for pair in 'android-arm64 arm64-v8a' 'android-x64 x86_64'; do
    read -r target abi <<< "$pair"
    python3 ../packaging/pdfium.py "$target" "build/pdfium/$abi" --cache ../target/pdfium-downloads
    cp "build/pdfium/$abi/libpdfium.so" "$work/lib/$abi/"
done
cp -R build/pdfium/arm64-v8a/pdfium-notices "$work/assets/"
mkdir -p "$work/res/drawable-nodpi"
cp ../packaging/icons/rustreader.png "$work/res/drawable-nodpi/"
"$tools/aapt2" compile --dir "$work/res" -o "$work/icons.zip"
"$tools/aapt2" link "$work/icons.zip" -A "$work/assets" -I "$sdk" --manifest app/src/main/AndroidManifest.xml -o "$work/base.apk"
cp "$work/dex/classes.dex" "$work/"
(cd "$work"; zip -q -0 -r base.apk classes.dex lib)
"$tools/zipalign" -f -P 16 4 "$work/base.apk" build/RustReader-unsigned.apk
