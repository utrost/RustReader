#!/bin/sh
# Build the native reader and stage its pinned PDFium before packaging.
set -eu
release=target/release
stage=$(mktemp -d "$release/.mac-package.XXXXXX")
trap 'rm -rf "$stage"' EXIT
app="$stage/RustReader.app"
contents="$app/Contents"
mkdir -p "$contents/MacOS" "$contents/Frameworks" "$contents/Resources"
cp "$release/rustreader" "$contents/MacOS/"
cp "$release/libpdfium.dylib" "$contents/Frameworks/"
cp -R "$release/pdfium-notices" packaging/notices "$contents/Resources/"
cp LICENSE README.md "$contents/Resources/"
cp -R docs "$contents/Resources/"
cp packaging/icons/rustreader.icns "$contents/Resources/"
cp packaging/Info.plist "$contents/Info.plist"
version=$(sed -n 's/^version = "\([^"]*\)"/\1/p' Cargo.toml | head -n 1)
test -n "$version"
/usr/bin/plutil -replace CFBundleShortVersionString -string "$version" "$contents/Info.plist"
/usr/bin/plutil -replace CFBundleVersion -string "$version" "$contents/Info.plist"
codesign --force --sign - "$contents/Frameworks/libpdfium.dylib"
codesign --force --sign - "$app"
codesign --verify --deep --strict "$app"
if [ -e "$release/RustReader.app" ]; then
    mv "$release/RustReader.app" "$stage/previous.app"
fi
mv "$app" "$release/RustReader.app"
