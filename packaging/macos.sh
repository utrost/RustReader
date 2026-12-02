#!/bin/sh
# Build the native reader before invoking this script from the repository root.
set -eu
app=target/release/RustReader.app
osacompile -o "$app" <<'APPLESCRIPT'
on launchReader(argument)
    set reader to POSIX path of (path to resource "rustreader")
    do shell script "PATH=/opt/homebrew/bin:/usr/local/bin:$PATH " & quoted form of reader & " " & argument & " </dev/null >/dev/null 2>&1 &"
end launchReader
on open openedBooks
    repeat with itemRef in openedBooks
        my launchReader(quoted form of POSIX path of itemRef)
    end repeat
end open
on run
    my launchReader("")
end run
APPLESCRIPT
cp target/release/rustreader "$app/Contents/Resources/rustreader"
if [ -f target/release/libpdfium.dylib ]; then
    cp target/release/libpdfium.dylib "$app/Contents/Resources/"
    codesign --force --sign - "$app/Contents/Resources/libpdfium.dylib"
    cp -R target/release/pdfium-notices "$app/Contents/Resources/"
fi
cp -R packaging/notices "$app/Contents/Resources/"
plist="$app/Contents/Info.plist"
version=$(sed -n 's/^version = "\([^"]*\)"/\1/p' Cargo.toml | head -n 1)
test -n "$version"
/usr/bin/plutil -replace CFBundleShortVersionString -string "$version" "$plist"
/usr/bin/plutil -replace CFBundleVersion -string "$version" "$plist"
/usr/libexec/PlistBuddy -c 'Set :CFBundleIdentifier org.rustreader.desktop' "$plist" || /usr/libexec/PlistBuddy -c 'Add :CFBundleIdentifier string org.rustreader.desktop' "$plist"
/usr/libexec/PlistBuddy -c 'Delete :CFBundleDocumentTypes' "$plist" 2>/dev/null || true
/usr/libexec/PlistBuddy -c 'Add :CFBundleDocumentTypes array' -c 'Add :CFBundleDocumentTypes:0 dict' -c 'Add :CFBundleDocumentTypes:0:CFBundleTypeRole string Viewer' -c 'Add :CFBundleDocumentTypes:0:LSItemContentTypes array' -c 'Add :CFBundleDocumentTypes:0:LSItemContentTypes:0 string org.idpf.epub-container' -c 'Add :CFBundleDocumentTypes:0:LSItemContentTypes:1 string com.adobe.pdf' "$plist"
for ext in cbz cbr; do
    case "$ext" in cbz) index=0;; cbr) index=1;; esac
    plistbuddy=/usr/libexec/PlistBuddy
    if [ "$index" = 0 ]; then "$plistbuddy" -c 'Add :UTImportedTypeDeclarations array' "$plist"; fi
    key=":UTImportedTypeDeclarations:$index"
    "$plistbuddy" -c "Add $key dict" -c "Add $key:UTTypeIdentifier string org.rustreader.$ext" -c "Add $key:UTTypeConformsTo array" -c "Add $key:UTTypeConformsTo:0 string public.data" -c "Add $key:UTTypeTagSpecification dict" -c "Add $key:UTTypeTagSpecification:public.filename-extension array" -c "Add $key:UTTypeTagSpecification:public.filename-extension:0 string $ext" -c "Add :CFBundleDocumentTypes:0:LSItemContentTypes:$((index+2)) string org.rustreader.$ext" "$plist"
done
codesign --force --deep --sign - "$app"
