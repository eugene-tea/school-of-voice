#!/bin/bash
# Builds the installer DMG from a signed app bundle:
#   scripts/dmg.sh "<path>/School of Voice.app"   -> target/release/School-of-Voice.dmg
# The file name never changes between releases (the version lives in the release tag), so
# .../releases/latest/download/School-of-Voice.dmg always serves the newest. A versioned copy,
# School-of-Voice-<version>.dmg, goes alongside. The volume is named "School of Voice".
#
# dmgbuild runs from a private virtualenv under target/ (created on first use, and again
# whenever packaging/dmgbuild-requirements.txt changes), installed from that lock of exact
# versions and their hashes only; it writes the Finder layout directly, so no AppleScript and
# no Automation approval.
set -euo pipefail
cd "$(dirname "$0")/.."

APP="${1:?usage: $0 <app bundle>}"
[ -d "$APP" ] || { echo "error: $APP missing" >&2; exit 1; }
VERSION="$(/usr/libexec/PlistBuddy -c 'Print :CFBundleShortVersionString' "$APP/Contents/Info.plist")"
OUT_DIR="target/release"
DMG="$OUT_DIR/School-of-Voice.dmg"

VENV="target/dmgbuild-venv"
LOCK="packaging/dmgbuild-requirements.txt"
STAMP="$VENV/.lock-sha256"
WANT="$(shasum -a 256 "$LOCK" | cut -d' ' -f1)"
if [ ! -x "$VENV/bin/dmgbuild" ] || [ "$(cat "$STAMP" 2>/dev/null)" != "$WANT" ]; then
  rm -rf "$VENV"
  python3 -m venv "$VENV"
  "$VENV/bin/pip" install --quiet --disable-pip-version-check --require-hashes --only-binary :all: -r "$LOCK"
  echo "$WANT" > "$STAMP"
fi

mkdir -p "$OUT_DIR"
# Neither name is left with an earlier build in it, were this one to stop.
rm -f "$DMG" "$OUT_DIR/School-of-Voice-$VERSION.dmg"
"$VENV/bin/dmgbuild" -s packaging/dmg_settings.py -D app="$APP" -D root="$PWD" "School of Voice" "$DMG"
cp "$DMG" "$OUT_DIR/School-of-Voice-$VERSION.dmg"
echo "Built $DMG (School of Voice $VERSION; copy: $OUT_DIR/School-of-Voice-$VERSION.dmg)"
