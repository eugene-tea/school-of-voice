#!/bin/bash
# Assembles target/School of Voice.app from target/release/school-of-voice.
# SOV_APP and SOV_BIN bundle another binary elsewhere; SOV_APP must end in
# "/School of Voice.app".
set -euo pipefail
cd "$(dirname "$0")/.."

VERSION="$(sed -n 's/^version = "\(.*\)"$/\1/p' Cargo.toml | sed -n 1p)"
[ -n "$VERSION" ] || { echo "error: Cargo.toml has no version" >&2; exit 1; }
# The build number (CFBundleVersion): the commit count, which only grows; the version itself
# (CFBundleShortVersionString) comes from Cargo.toml.
BUILD="$(git rev-list --count HEAD 2>/dev/null || echo 1)"
# The commit built (SchoolOfVoiceCommit). A "+" after it: tracked files differed from the
# commit. Left out where there is no git.
COMMIT="$(git rev-parse --short=9 HEAD 2>/dev/null || true)"
if [ -n "$COMMIT" ] && [ -n "$(git status --porcelain --untracked-files=no 2>/dev/null)" ]; then
  COMMIT="$COMMIT+"
fi

APP="${SOV_APP:-target/School of Voice.app}"
BIN="${SOV_BIN:-target/release/school-of-voice}"
# It is replaced whole (rm -rf): only ever a School of Voice bundle.
case "$APP" in
  "School of Voice.app" | */"School of Voice.app") ;;
  *) echo "error: SOV_APP must end in /School of Voice.app, got: $APP" >&2; exit 1 ;;
esac
[ -x "$BIN" ] || { echo "error: $BIN missing; run make build" >&2; exit 1; }

# A bundle that is not whole is not left to be signed or launched.
DONE=0
trap '[ "$DONE" = 1 ] || rm -rf "$APP"' EXIT
rm -rf "$APP"
mkdir -p "$APP/Contents/MacOS" "$APP/Contents/Resources"
cp "$BIN" "$APP/Contents/MacOS/school-of-voice"
# The icon (make icon): Assets.car holds the layered one macOS 26 and later draw
# (CFBundleIconName), AppIcon.icns the bitmaps older systems read (CFBundleIconFile).
cp packaging/Assets.car packaging/AppIcon.icns "$APP/Contents/Resources/"
# The notices of the open-source code the binary is linked from go wherever it goes, as
# their licences ask. Made from Cargo.lock each time, so never of another build.
/usr/bin/python3 scripts/licenses.py "$APP/Contents/Resources/THIRD-PARTY-LICENSES.txt" >/dev/null

# LSUIElement: a menu bar item, no Dock icon, until the app puts itself in the Dock because
# its Settings say so. LSMinimumSystemVersion 14.2: the first macOS that says which process
# is using the microphone (crates/platform-macos/src/mic.rs). NSMicrophoneUsageDescription is
# the sentence macOS shows when it asks for the microphone, NSFileProviderDomainUsageDescription
# the one for iCloud Drive, which is asked for only once a person turns the history's copy on.
cat > "$APP/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
	<key>CFBundleIdentifier</key>
	<string>dev.eugene.schoolofvoice</string>
	<key>CFBundleName</key>
	<string>School of Voice</string>
	<key>CFBundleDisplayName</key>
	<string>School of Voice</string>
	<key>CFBundleExecutable</key>
	<string>school-of-voice</string>
	<key>CFBundleIconFile</key>
	<string>AppIcon</string>
	<key>CFBundleIconName</key>
	<string>AppIcon</string>
	<key>CFBundlePackageType</key>
	<string>APPL</string>
	<key>CFBundleInfoDictionaryVersion</key>
	<string>6.0</string>
	<key>CFBundleShortVersionString</key>
	<string>$VERSION</string>
	<key>CFBundleVersion</key>
	<string>$BUILD</string>
	<key>LSMinimumSystemVersion</key>
	<string>14.2</string>
	<key>LSApplicationCategoryType</key>
	<string>public.app-category.education</string>
	<key>NSHumanReadableCopyright</key>
	<string>© 2026 Eugene T</string>
	<key>LSUIElement</key>
	<true/>
	<key>NSHighResolutionCapable</key>
	<true/>
	<key>NSPrincipalClass</key>
	<string>NSApplication</string>
	<key>NSMicrophoneUsageDescription</key>
	<string>School of Voice records what you dictate to other apps and, unless you turn that off, your own side of meetings while you wear headphones, so it can score your pronunciation overnight. The recordings stay on this Mac and are deleted after 7 days, or after as long as you choose, three weeks at most.</string>
	<key>NSFileProviderDomainUsageDescription</key>
	<string>School of Voice keeps a copy of your word history in iCloud Drive, because you turned that on in its Settings. No recording goes there.</string>
$( [ -n "$COMMIT" ] && printf '\t<key>SchoolOfVoiceCommit</key>\n\t<string>%s</string>' "$COMMIT" )
</dict>
</plist>
PLIST
plutil -lint -s "$APP/Contents/Info.plist"
DONE=1
echo "Bundled $APP ($VERSION, build $BUILD${COMMIT:+, $COMMIT})"
