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
javac --release 8 -classpath "$sdk" -d "$work/classes" app/src/main/java/org/rustreader/app/*.java
jar cf "$work/classes.jar" -C "$work/classes" .
"$tools/d8" --min-api 26 --lib "$sdk" --output "$work/dex" "$work/classes.jar"
mkdir -p "$work/assets/notices"
cp ../packaging/notices/*.txt "$work/assets/notices/"
"$tools/aapt2" link -A "$work/assets" -I "$sdk" --manifest app/src/main/AndroidManifest.xml -o "$work/base.apk"
cp -R app/build/native-libs/. "$work/lib/"
cp "$work/dex/classes.dex" "$work/"
(cd "$work"; zip -q -0 -r base.apk classes.dex lib)
"$tools/zipalign" -f -P 16 4 "$work/base.apk" build/RustReader-unsigned.apk
