#!/bin/bash
# A picture of one of the app's windows as the screen shows it in use: the window has the
# keyboard, so its buttons have their colours and its toolbar its glass.
#
#   scripts/picture.sh FILE.png window [ROW [QUERY]] [--press NAME]... [--scroll N] [--dark|--light] [--height N]
#   scripts/picture.sh FILE.png settings [PANE] [--dark|--light]
#
# The window is shown by a copy of the app that is opened as an app with a place in the
# Dock (target/picture, made here from target/School of Voice.app of make sign): macOS
# gives the keyboard to such an app when it is opened, and to no menu bar app or program
# started from a shell. The copy shows the window for a few seconds and says its number,
# and `screencapture` takes it from here, so the program to be allowed to record the screen
# is the terminal and never the app. The window takes the keyboard while it shows.
#
# A picture shows what was said: set SCHOOL_OF_VOICE_HOME to a folder of made-up speech
# (scripts/demo-data.py). It is refused without one.
set -euo pipefail
cd "$(dirname "$0")/.."

BUILT="$PWD/target/School of Voice.app"
APP="$PWD/target/picture/School of Voice.app"
ID=dev.eugene.schoolofvoice.picture
[ -x "$BUILT/Contents/MacOS/school-of-voice" ] || { echo "error: $BUILT missing; run make sign" >&2; exit 1; }
[ $# -ge 2 ] || { echo "usage: scripts/picture.sh FILE.png window|settings [what the subcommand takes]" >&2; exit 1; }
[ -n "${SCHOOL_OF_VOICE_HOME:-}" ] || { echo "error: set SCHOOL_OF_VOICE_HOME to a folder of made-up speech; a picture is not taken of a person's own" >&2; exit 1; }
FILE="$1"; WHAT="$2"; shift 2

# The copy, made again when the app was built since: a Dock app, signed for this Mac alone.
if [ ! -x "$APP/Contents/MacOS/school-of-voice" ] || [ "$BUILT/Contents/MacOS/school-of-voice" -nt "$APP/Contents/MacOS/school-of-voice" ]; then
  mkdir -p "$PWD/target/picture"
  rm -rf "$PWD/target/picture/School of Voice.app"
  ditto "$BUILT" "$APP"
  plutil -replace LSUIElement -bool false "$APP/Contents/Info.plist"
  plutil -replace CFBundleIdentifier -string "$ID" "$APP/Contents/Info.plist"
  codesign --force --sign - "$APP" 2>/dev/null
fi

# Blue, the accent a Mac comes with, whatever this one is set to. The copy has an identifier of
# its own, so this is its setting alone.
defaults write "$ID" AppleAccentColor -int 4

NUMBER="$(mktemp -t school-of-voice-window)"
trap 'rm -f "$NUMBER"' EXIT
: > "$NUMBER"
ENV_ARGS=(--env "SCHOOL_OF_VOICE_HOME=$(cd "$SCHOOL_OF_VOICE_HOME" && pwd)" --env SCHOOL_OF_VOICE_NO_PROMPT=1)
[ -z "${SCHOOL_OF_VOICE_ENGINES:-}" ] || ENV_ARGS+=(--env "SCHOOL_OF_VOICE_ENGINES=$SCHOOL_OF_VOICE_ENGINES")
open -n "$APP" "${ENV_ARGS[@]}" --args "$WHAT" "$NUMBER" "$@" --show 3

for _ in $(seq 1 150); do
  [ -s "$NUMBER" ] && break
  /bin/sleep 0.1
done
[ -s "$NUMBER" ] || { echo "error: the window did not show" >&2; exit 1; }
/usr/sbin/screencapture -x "-l$(cat "$NUMBER")" "$FILE" 2>/dev/null && [ -s "$FILE" ] \
  || { echo "error: the screen could not be photographed: it may be locked, or recording it is not allowed for this terminal" >&2; exit 1; }
echo "$FILE"
