#!/usr/bin/env bash
# CI runs on a disposable emulator with an ephemeral signing key for both packages.
set -euo pipefail
tmp_dir=$(mktemp -d)
trap 'rm -rf "$tmp_dir"' EXIT
tools="$ANDROID_HOME/build-tools/36.0.0"
keytool -genkeypair -keystore "$tmp_dir/test.jks" -storepass android -keypass android \
    -alias test -keyalg RSA -keysize 2048 -validity 2 -dname "CN=RustReader CI" >/dev/null
for name in RustReader benchmark; do
    "$tools/apksigner" sign --ks "$tmp_dir/test.jks" --ks-pass pass:android \
        --out "$tmp_dir/$name.apk" "android/build/$name-unsigned.apk"
    adb install "$tmp_dir/$name.apk"
done
report=$(adb shell am instrument -w org.rustreader.benchmark/org.rustreader.app.ReaderInteractionCheck)
echo "$report"
grep -q '^INSTRUMENTATION_CODE: -1' <<<"$report"
