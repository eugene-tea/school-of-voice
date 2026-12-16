#!/bin/bash
# Makes the app icon again (`make icon`), after app/macos/src/icon.rs changed. Needs Xcode 26
# or later; a build does not, as what this writes is committed.
#
#   school-of-voice icon-document -> packaging/AppIcon.icon  Icon Composer document: icon.json + SVG layers
#   actool                        -> packaging/Assets.car    the layered icon macOS 26 and later draw (CFBundleIconName)
#   school-of-voice icon          -> packaging/AppIcon.icns  the bitmaps older systems read (CFBundleIconFile)
#
# The tools are called inside XCODE_DEVELOPER_DIR (default /Applications/Xcode.app/...), never
# through xcode-select.
set -euo pipefail
cd "$(dirname "$0")/.."

DEV="${XCODE_DEVELOPER_DIR:-/Applications/Xcode.app/Contents/Developer}"
ACTOOL="$DEV/usr/bin/actool"
[ -x "$ACTOOL" ] || { echo "error: $ACTOOL missing (Xcode 26 or later needed)" >&2; exit 1; }
# More than one word when make passes it (nice -n 18 cargo).
read -r -a CARGO <<<"${CARGO:-cargo}"

WORK="target/icon"
rm -rf "$WORK" packaging/AppIcon.icon
mkdir -p "$WORK/car"

"${CARGO[@]}" run -q -p school-of-voice -- icon-document packaging/AppIcon.icon >/dev/null
DEVELOPER_DIR="$DEV" "$ACTOOL" packaging/AppIcon.icon --compile "$WORK/car" --app-icon AppIcon \
  --platform macosx --target-device mac --minimum-deployment-target 14.2 \
  --output-partial-info-plist "$WORK/car/partial.plist" \
  --errors --warnings --output-format human-readable-text >"$WORK/actool.log"
grep -q "Assets.car" "$WORK/actool.log" || { cat "$WORK/actool.log" >&2; exit 1; }
cp "$WORK/car/Assets.car" packaging/Assets.car

"${CARGO[@]}" run -q -p school-of-voice -- icon "$WORK/AppIcon.iconset" >/dev/null
iconutil -c icns "$WORK/AppIcon.iconset" -o packaging/AppIcon.icns

echo "Icon: packaging/AppIcon.icon, packaging/Assets.car, packaging/AppIcon.icns"
