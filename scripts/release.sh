#!/bin/bash
# `make release`: the public DMG, Developer ID signed and notarized: the app is notarized and
# stapled on its own first, then the DMG that holds it.
#
#   DEVELOPER_ID    the signing identity: "Developer ID Application: Name (TEAMID)" or its SHA-1
#   NOTARY_PROFILE  the notarytool keychain profile (xcrun notarytool store-credentials …)
#   DRY_RUN=1       print the signing and notary commands instead of running them; everything
#                   else (build, bundle, DMG) runs, so the flow can be checked without a
#                   certificate. What a real release refuses, a dry run warns of. Its DMG holds
#                   an unsigned app and is named School-of-Voice-DRY-RUN.dmg: never publish it.
#
#   RELEASE_BRANCH  for a patch: the branch cut from the release it fixes (docs/RELEASING.md,
#                   "A patch"). Unset, the release is of dev.
#
# The release builds exactly the committed tree, at the tip of dev: it refuses uncommitted or
# untracked files, another commit than dev's last, a version that is tagged already or has
# no section in CHANGELOG.md. It builds with --locked (Cargo.lock as committed) and the
# toolchain rust-toolchain.toml pins, and leaves the home folder's name out of the binary.
#
# Output: target/release/School-of-Voice.dmg (the name never changes; the release tag carries
# the version) and a versioned copy beside it. A release that stops halfway leaves neither.
# One-time setup and the upload: docs/RELEASING.md. Local dev builds keep using
# scripts/sign.sh (the self-signed identity); this never does.
set -euo pipefail
cd "$(dirname "$0")/.."

DRY_RUN="${DRY_RUN:-0}"
APP="target/School of Voice.app"
BIN="target/release/school-of-voice"
OUT="target/release"
DMG="$OUT/School-of-Voice.dmg"
APP_ZIP="$OUT/School-of-Voice-notarize.zip"
ENTITLEMENTS="packaging/entitlements.plist"
# scripts/bundle.sh bundles what these name; a release is the bundle above and no other.
unset SOV_APP SOV_BIN

fail() { echo "error: $*" >&2; exit 1; }
refuse() { # what stops a release, and a dry run only says
  if [ "$DRY_RUN" = 1 ]; then echo "warning: $* (a real release stops here)" >&2; else fail "$*"; fi
}
run() { # a step that needs the certificate or Apple's notary service
  if [ "$DRY_RUN" = 1 ]; then printf 'would run:'; printf ' %q' "$@"; echo; else "$@"; fi
}

if [ "$DRY_RUN" != 1 ]; then
  [ -n "${DEVELOPER_ID:-}" ] || fail "DEVELOPER_ID is not set: the \"Developer ID Application: …\" identity (docs/RELEASING.md)"
  [ -n "${NOTARY_PROFILE:-}" ] || fail "NOTARY_PROFILE is not set: the notarytool keychain profile (docs/RELEASING.md)"
  for tool in notarytool stapler; do
    xcrun --find "$tool" >/dev/null 2>&1 || fail "xcrun finds no $tool: Xcode or its Command Line Tools are needed"
  done
  # Read whole before it is searched: a search that ends at its first match would end
  # `security` early, which pipefail reports as a failure.
  IDENTITIES="$(security find-identity -v -p codesigning)"
  MATCHES="$(grep -F -- "$DEVELOPER_ID" <<<"$IDENTITIES" || true)"
  [ -n "$MATCHES" ] || fail "no valid code-signing identity matching \"$DEVELOPER_ID\" in the keychain"
  # Every identity it could mean is a Developer ID: never the local one, never a development one.
  if grep -qvF '"Developer ID Application: ' <<<"$MATCHES"; then
    fail "DEVELOPER_ID must name a \"Developer ID Application: …\" identity (or its SHA-1); \"$DEVELOPER_ID\" matches: $MATCHES"
  fi
fi

DIRTY="$(git status --porcelain --untracked-files=normal)"
if [ -n "$DIRTY" ]; then
  echo "$DIRTY" >&2
  refuse "the tree has uncommitted or untracked files: commit or stash them; a release builds the committed tree only"
fi
# scripts/master-commit.sh gives master dev's files, and the tag names them: they have to be
# the files this DMG is built from.
BRANCH="${RELEASE_BRANCH:-dev}"
if [ "$(git rev-parse HEAD)" != "$(git rev-parse --verify --quiet "refs/heads/$BRANCH" || true)" ]; then
  refuse "this is not the last commit of $BRANCH: master's commit and the tag would be of other files than the DMG"
fi
VERSION="$(sed -n 's/^version = "\(.*\)"$/\1/p' Cargo.toml | sed -n 1p)"
[ -n "$VERSION" ] || fail "Cargo.toml has no version"
if ! grep -qE "^## ${VERSION//./\\.}( |\$)" CHANGELOG.md; then
  refuse "CHANGELOG.md has no section \"## $VERSION\": it is the message of the release's commit on master"
fi
if git rev-parse --verify --quiet "refs/tags/v$VERSION" >/dev/null; then
  refuse "v$VERSION is tagged already: set the next version in Cargo.toml"
fi
IDENTITY="${DEVELOPER_ID:-Developer ID Application: (dry run)}"
PROFILE="${NOTARY_PROFILE:-(dry run)}"
plutil -lint -s "$ENTITLEMENTS"

# Whatever stops the release from here on, no DMG is left that looks like one to publish.
DONE=0
leftovers() { rm -f "$DMG" "$OUT/School-of-Voice-$VERSION.dmg" "$OUT/School-of-Voice-DRY-RUN.dmg" "$APP_ZIP"; }
trap '[ "$DONE" = 1 ] || leftovers' EXIT
leftovers

# A fresh bundle: never re-sign a bundle the local identity signed. The binary does not name
# the home folder, which is an account's name: "~" stands for it in the paths of panic
# messages, and the list of the object files the binary was linked from (full paths, of use
# to a debugger on this Mac only) is left out. Function names stay, for backtraces.
export CARGO_ENCODED_RUSTFLAGS="--remap-path-prefix=$HOME=~"
export CARGO_PROFILE_RELEASE_STRIP=debuginfo
nice -n 18 cargo build --release --locked -p school-of-voice
if grep -qaF -- "$HOME" "$BIN"; then
  fail "$BIN names the home folder ($HOME); it must not be published"
fi
scripts/bundle.sh
BUNDLED="$(/usr/libexec/PlistBuddy -c 'Print :CFBundleShortVersionString' "$APP/Contents/Info.plist")"
[ "$BUNDLED" = "$VERSION" ] || fail "the bundle says version $BUNDLED, Cargo.toml $VERSION"
echo "Releasing School of Voice $VERSION"

# Submits $1 to Apple's notary service and waits; on rejection prints the log and stops.
notarize() {
  local file="$1" json="$OUT/notary-$(basename "$1").json"
  if [ "$DRY_RUN" = 1 ]; then
    run xcrun notarytool submit "$file" --keychain-profile "$PROFILE" --wait --output-format json
    return
  fi
  xcrun notarytool submit "$file" --keychain-profile "$PROFILE" --wait --output-format json | tee "$json"
  local status id
  status="$(python3 -c 'import json,sys; print(json.load(open(sys.argv[1])).get("status",""))' "$json")"
  if [ "$status" != "Accepted" ]; then
    id="$(python3 -c 'import json,sys; print(json.load(open(sys.argv[1])).get("id",""))' "$json")"
    echo "error: notarization of $(basename "$file") ${status:-failed}. The log:" >&2
    [ -n "$id" ] && xcrun notarytool log "$id" --keychain-profile "$PROFILE" >&2
    exit 1
  fi
}

# The app: hardened runtime, secure timestamp, and the one entitlement (the microphone).
run codesign --force --options runtime --timestamp --entitlements "$ENTITLEMENTS" -s "$IDENTITY" "$APP"
run codesign --verify --strict --deep --verbose=2 "$APP"

# Notarize the app itself and staple its ticket to the bundle, so Gatekeeper accepts it
# offline, without asking Apple.
mkdir -p "$OUT"
ditto -c -k --keepParent "$APP" "$APP_ZIP"
notarize "$APP_ZIP"
rm -f "$APP_ZIP"
run xcrun stapler staple "$APP"
run xcrun stapler validate "$APP"

# The DMG holds the stapled app; it is signed, notarized and stapled too.
scripts/dmg.sh "$APP"
run codesign --force --timestamp -i dev.eugene.schoolofvoice.dmg -s "$IDENTITY" "$DMG"
notarize "$DMG"
run xcrun stapler staple "$DMG"
run xcrun stapler validate "$DMG"

# Gatekeeper's view: the DMG as a download, and the app.
run spctl -a -t open --context context:primary-signature -vv "$DMG"
run spctl -a -t exec -vv "$APP"

if [ "$DRY_RUN" = 1 ]; then
  # Under a name of its own: the names of a release are for what was signed and notarized.
  mv "$DMG" "$OUT/School-of-Voice-DRY-RUN.dmg"
  DONE=1
  echo
  echo "DRY RUN: $OUT/School-of-Voice-DRY-RUN.dmg holds an unsigned app and is not notarized; do not publish it."
  exit 0
fi

# The copy for the archive: the same file under a name that says its version.
cp "$DMG" "$OUT/School-of-Voice-$VERSION.dmg"
SHA="$(shasum -a 256 "$DMG" | cut -d' ' -f1)"
DONE=1

echo
echo "Done: $DMG (School of Voice $VERSION, sha256 $SHA)"
echo "Built from $(git rev-parse --short=9 HEAD), the last commit of $BRANCH: master's commit and the tag are of these files (docs/RELEASING.md, step 7)."
