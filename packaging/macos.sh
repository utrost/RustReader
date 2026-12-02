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
plist="$app/Contents/Info.plist"
/usr/libexec/PlistBuddy -c 'Set :CFBundleIdentifier org.rustreader.desktop' "$plist" || /usr/libexec/PlistBuddy -c 'Add :CFBundleIdentifier string org.rustreader.desktop' "$plist"
/usr/libexec/PlistBuddy -c 'Delete :CFBundleDocumentTypes' "$plist" 2>/dev/null || true
/usr/libexec/PlistBuddy -c 'Add :CFBundleDocumentTypes array' -c 'Add :CFBundleDocumentTypes:0 dict' -c 'Add :CFBundleDocumentTypes:0:CFBundleTypeRole string Viewer' -c 'Add :CFBundleDocumentTypes:0:LSItemContentTypes array' -c 'Add :CFBundleDocumentTypes:0:LSItemContentTypes:0 string org.idpf.epub-container' -c 'Add :CFBundleDocumentTypes:0:LSItemContentTypes:1 string com.adobe.pdf' "$plist"
codesign --force --deep --sign - "$app"
