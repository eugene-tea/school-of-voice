#!/bin/bash
# Signs a bundle with the stable local identity, found by SHA-1. Never ad-hoc: an ad-hoc
# signature changes every build and macOS forgets the microphone grant.
set -euo pipefail
cd "$(dirname "$0")/.."

BUNDLE="${1:?usage: $0 <bundle>}"
NAME="${CERT_NAME:-School of Voice Local Signing}"
[ -d "$BUNDLE" ] || { echo "error: $BUNDLE missing; run make bundle" >&2; exit 1; }

# Not -v: the self-signed identity is listed as CSSMERR_TP_NOT_TRUSTED, which is fine. The
# list is read whole before it is searched: a search that ends at its first match would end
# `security` early, which pipefail reports as a failure.
IDENTITIES="$(security find-identity -p codesigning)"
SHA="$(awk -v n="\"$NAME\"" 'index($0, n) && !found { print $2; found = 1 }' <<<"$IDENTITIES")"
if [ -z "$SHA" ]; then
  echo "error: code-signing identity \"$NAME\" not found in the keychain." >&2
  echo "       Create it once with scripts/make-cert.sh (make cert), then run make again." >&2
  exit 1
fi

# A new key needs one approval: if macOS asks to let codesign use the key, choose "Always
# Allow" (until then codesign waits on that dialog).
echo "Signing $BUNDLE (if macOS asks to use the \"$NAME\" key: Always Allow)"
codesign --force --options runtime --timestamp=none \
  --entitlements packaging/entitlements.plist -s "$SHA" "$BUNDLE" &
CS=$!
# Unattended runs must not wait forever on the keychain dialog.
for _ in $(seq 1 "$(( ${SIGN_TIMEOUT:-300} * 2 ))"); do
  kill -0 "$CS" 2>/dev/null || break
  sleep 0.5
done
if kill -0 "$CS" 2>/dev/null; then
  kill "$CS" 2>/dev/null
  echo "error: codesign waited ${SIGN_TIMEOUT:-300} s for keychain approval of \"$NAME\"." >&2
  echo "       Approve it once (Always Allow), then run make again." >&2
  exit 1
fi
wait "$CS" || exit 1
echo "Signed $BUNDLE with \"$NAME\" ($SHA)"
