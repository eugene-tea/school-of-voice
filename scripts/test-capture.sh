#!/bin/bash
# A live test of capture with no voice and no room: synthetic speech goes into a loopback
# audio device, a process of this shell holds that device's input the way a dictation tool
# holds a microphone, and the capture service records alongside it. Passes when one clip is
# kept and it is the sentence that was spoken.
#
# Then the same "tool" stands in for a meeting, twice. What it plays goes to the loopback
# device and not to the Mac's own output, as a call app plays where it was told to: with the
# loopback said to be headphones the meeting has to be recorded while it plays, whatever the Mac's
# own output is, and with it said to be speakers it must not be. Nothing about the Mac's
# sound is changed: the test folder's settings say what the loopback counts as.
#
# Needs a loopback device (BlackHole 2ch by default; LOOPBACK names another), sox, and a
# terminal that has microphone access and is on the allow list (Terminal, iTerm, an editor's
# terminal, Claude). Nothing is played aloud and nothing is recorded from the real microphone:
# the service runs in a folder of its own, set to record from the loopback device only. In
# that folder the block list is empty, so the test also runs while a browser has the
# microphone; what it records is still only the loopback.
#
# Refuses to run while the app itself is running: the app would take this shell's "tool" for
# dictation and record the room through the real microphone.
set -euo pipefail
cd "$(dirname "$0")/.."

DEVICE="${LOOPBACK:-BlackHole 2ch}"
TEXT="The quick brown fox jumps over the lazy dog. I thought the weather was rather thorough this Thursday."
BIN="target/release/school-of-voice"

for tool in sox say sqlite3 python3; do
  command -v "$tool" >/dev/null || { echo "error: $tool is needed" >&2; exit 1; }
done
[ -x "$BIN" ] || { echo "error: $BIN missing; run make build" >&2; exit 1; }
if pgrep -qf "School of Voice.app/Contents/MacOS/school-of-voice"; then
  echo "error: School of Voice is running; quit it first (it would record this test through the real microphone)." >&2
  exit 1
fi
# Before anything of the build is run: whatever command it is, it opens the data folder, and brings
# the database there up to its own schema. In a person's own folder that would lock out the app they have.
WORK="$(mktemp -d)"
CAP=""
trap '[ -n "$CAP" ] && kill "$CAP" 2>/dev/null; rm -rf "$WORK"' EXIT
export SCHOOL_OF_VOICE_HOME="$WORK"

DEVICE_ID="$("$BIN" devices | awk -v d="$DEVICE" '{ line = substr($0, 3); n = index(line, "  ["); if (substr(line, 1, n - 1) == d) { id = substr(line, n + 3); sub(/\]$/, "", id); print id } }')"
[ -n "$DEVICE_ID" ] || { echo "error: no input device \"$DEVICE\" (brew install blackhole-2ch, or set LOOPBACK)" >&2; exit 1; }

# Ends the capture service the way Ctrl-C does, so it keeps what it has.
stop_capture() { kill -INT "$CAP" 2>/dev/null || true; wait "$CAP" 2>/dev/null || true; CAP=""; }

# The folder's settings: the loopback as the input, and the rest as given (JSON).
settings() {
  python3 - "$WORK/coach.db" "$DEVICE_ID" "$1" <<'SETTINGS'
import json, sqlite3, sys
db, device, rest = sys.argv[1:]
value = json.dumps({"input_device": device, **json.loads(rest)})
with sqlite3.connect(db) as conn:
    conn.execute("INSERT INTO settings (key, value) VALUES ('settings', ?1) "
                 "ON CONFLICT (key) DO UPDATE SET value = excluded.value", (value,))
SETTINGS
}

# One spoken sentence with the capture service running; what the service printed goes to $1.
spoken() {
  "$BIN" capture > "$1" 2>&1 & CAP=$!
  sleep 1.5
  # The "tool": opens the input and holds it for 11 s, discarding what it hears.
  sox -q -t coreaudio "$DEVICE" -n trim 0 11 2>/dev/null & TOOL=$!
  sleep 2
  # `say` plays through an output-only path. (A player that opens the device for both
  # directions, as sox does, would itself count as using the microphone.)
  say -a "$DEVICE" "$TEXT"
  wait "$TOOL" || true
  sleep 1.5; stop_capture
  sed "s|$WORK|<test folder>|" "$1"
}

# A first run makes the database.
"$BIN" capture >/dev/null 2>&1 & CAP=$!
sleep 1.5; stop_capture

settings '{"rules": {"block": []}}'
spoken "$WORK/capture.txt"
if ! grep -q "clip 1 kept" "$WORK/capture.txt"; then
  echo "FAILED: no clip was kept. school-of-voice mic shows who holds the microphone and why a moment is not recorded." >&2
  exit 1
fi
"$BIN" export 1 "$WORK/clip.wav" >/dev/null
say -o "$WORK/ref.wav" --data-format=LEI16@16000 "$TEXT"

python3 - "$WORK" <<'PY'
import math, struct, sys, wave

def load(path):
    with wave.open(path) as w:
        assert (w.getframerate(), w.getnchannels(), w.getsampwidth()) == (16000, 1, 2), path
        return [s / 32768 for s in struct.unpack(f"<{w.getnframes()}h", w.readframes(w.getnframes()))]

def contour(x, frame=160):  # loudness every 10 ms
    return [math.sqrt(sum(v * v for v in x[i:i + frame]) / frame) for i in range(0, len(x) - frame, frame)]

def speech(c):  # first and last frame above a twentieth of the loudest
    loud = [i for i, v in enumerate(c) if v > 0.05 * max(c)]
    return loud[0], loud[-1]

def alike(a, b):
    n = min(len(a), len(b)); a, b = a[:n], b[:n]
    ma, mb = sum(a) / n, sum(b) / n
    den = math.sqrt(sum((x - ma) ** 2 for x in a) * sum((y - mb) ** 2 for y in b))
    return sum((x - ma) * (y - mb) for x, y in zip(a, b)) / den if den else 0.0

work = sys.argv[1]
clip, ref = contour(load(f"{work}/clip.wav")), contour(load(f"{work}/ref.wav"))
(c0, c1), (r0, r1) = speech(clip), speech(ref)
best, lag = max((alike(clip[max(0, lag):], ref[max(0, -lag):]), lag) for lag in range(-100, 101))
spoken, expected = (c1 - c0) / 100, (r1 - r0) / 100
print(f"speech in the clip {spoken:.2f} s, in the sentence as spoken {expected:.2f} s")
print(f"loudness contour against the sentence: {best:.3f} (1 is the same), silence kept before it {lag * 10} ms")
ok = abs(spoken - expected) < 0.3 and best > 0.9 and 100 <= lag * 10 <= 300
print("PASSED" if ok else "FAILED: the clip is not the sentence that was spoken")
sys.exit(0 if ok else 1)
PY

# A meeting. Every app is a place for meetings here, this shell's with them, so the "tool"
# is one; what the output it plays on counts as is the one thing that differs between the two.
OUTPUT_ID="${DEVICE_ID#*:}"
meeting() {
  python3 -c 'import json, sys
print(json.dumps({"record_meetings": True, sys.argv[1]: [sys.argv[2]],
                  "rules": {"allow": [], "dictation": [], "block": ["*"], "meetings": ["*"]}}))' "$1" "$OUTPUT_ID"
}

echo; echo "A meeting that plays on what is counted as headphones:"
settings "$(meeting headphones)"
spoken "$WORK/headphones.txt"
if ! grep -q "recording your side of a meeting" "$WORK/headphones.txt" || ! grep -q "clip 2 kept" "$WORK/headphones.txt"; then
  echo "FAILED: a meeting on headphones was not recorded." >&2
  exit 1
fi

echo; echo "A meeting that plays on what is counted as speakers:"
settings "$(meeting speakers)"
spoken "$WORK/speakers.txt"
if ! grep -q "the sound is not on headphones" "$WORK/speakers.txt" || grep -q "kept" "$WORK/speakers.txt"; then
  echo "FAILED: a meeting on speakers was recorded, or was not seen as one." >&2
  exit 1
fi
echo "PASSED"
