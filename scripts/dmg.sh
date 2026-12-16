#!/bin/bash
# Builds the installer DMG from an app bundle:
#   scripts/dmg.sh "<path>/School of Voice.app" [NAME.dmg]   -> target/release/NAME.dmg
# Without a name it is School-of-Voice.dmg, the name of a release's DMG: that never changes
# between releases (the version lives in the release tag), so
# .../releases/latest/download/School-of-Voice.dmg always serves the newest. Only
# scripts/release.sh builds under that name; `make dmg` gives another. The volume is named
# "School of Voice".
#
# dmgbuild runs from a private virtualenv under target/ (created on first use, and again
# whenever packaging/dmgbuild-requirements.txt changes), installed from that lock of exact
# versions and their hashes only; it writes the Finder layout directly, so no AppleScript and
# no Automation approval.
set -euo pipefail
cd "$(dirname "$0")/.."

APP="${1:?usage: $0 <app bundle> [NAME.dmg]}"
NAME="${2:-School-of-Voice.dmg}"
[ -d "$APP" ] || { echo "error: $APP missing" >&2; exit 1; }
case "$NAME" in
  */* | "" | .*) echo "error: the DMG's name is a file name, got: $NAME" >&2; exit 1 ;;
  *.dmg) ;;
  *) echo "error: the DMG's name ends in .dmg, got: $NAME" >&2; exit 1 ;;
esac
VERSION="$(/usr/libexec/PlistBuddy -c 'Print :CFBundleShortVersionString' "$APP/Contents/Info.plist")"
OUT_DIR="target/release"
DMG="$OUT_DIR/$NAME"

VENV="target/dmgbuild-venv"
LOCK="packaging/dmgbuild-requirements.txt"
STAMP="$VENV/.lock-sha256"
WANT="$(shasum -a 256 "$LOCK" | cut -d' ' -f1)"
if [ ! -x "$VENV/bin/dmgbuild" ] || [ "$(cat "$STAMP" 2>/dev/null)" != "$WANT" ]; then
  command -v python3 >/dev/null || { echo "error: python3 is needed to build the DMG" >&2; exit 1; }
  rm -rf "$VENV"
  python3 -m venv "$VENV"
  "$VENV/bin/pip" install --quiet --disable-pip-version-check --require-hashes --only-binary :all: -r "$LOCK"
  echo "$WANT" > "$STAMP"
fi

mkdir -p "$OUT_DIR"
# Not left with an earlier build in it, were this one to stop.
rm -f "$DMG"
"$VENV/bin/dmgbuild" -s packaging/dmg_settings.py -D app="$APP" -D root="$PWD" "School of Voice" "$DMG"
echo "Built $DMG (School of Voice $VERSION)"
