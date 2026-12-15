#!/bin/bash
# Launches target/School of Voice.app through LaunchServices (so macOS checks the microphone
# grant against the bundle, not the terminal) and streams today's log from this run's first
# line. Ctrl-C quits the app with SIGTERM, which it treats as Quit: what is being said is
# kept. Only ever the copy this script started.
#
# Passed through to the app when set: RUST_LOG, SCHOOL_OF_VOICE_HOME (data and logs in that
# folder), SCHOOL_OF_VOICE_NO_PROMPT (no question about the microphone at launch),
# SCHOOL_OF_VOICE_ENGINES (the engines are in that folder) and SCHOOL_OF_VOICE_MUTE.
set -uo pipefail
cd "$(dirname "$0")/.."

APP="$PWD/target/School of Voice.app"
BIN="$APP/Contents/MacOS/school-of-voice"
[ -x "$BIN" ] || { echo "error: $APP missing; run make sign" >&2; exit 1; }

if [ -n "${SCHOOL_OF_VOICE_HOME:-}" ]; then
  mkdir -p "$SCHOOL_OF_VOICE_HOME"
  SCHOOL_OF_VOICE_HOME="$(cd "$SCHOOL_OF_VOICE_HOME" && pwd)"
  export SCHOOL_OF_VOICE_HOME
  LOG_DIR="$SCHOOL_OF_VOICE_HOME/logs"
else
  LOG_DIR="$HOME/Library/Logs/School of Voice"
fi
LOG="$LOG_DIR/$(date +%Y-%m-%d).log"
mkdir -p "$LOG_DIR"
touch "$LOG"

# The pid of the process running exactly this bundle's executable, if any.
app_pid() {
  ps -axo pid=,command= | awk -v p="$BIN" '{ pid = $1; sub(/^ *[0-9]+ /, ""); if ($0 == p) print pid }' | tail -n 1
}

if [ -n "$(app_pid)" ]; then
  echo "School of Voice is already running from $APP; quit it first (its menu, Quit)." >&2
  exit 1
fi

ENV_ARGS=()
for var in RUST_LOG SCHOOL_OF_VOICE_HOME SCHOOL_OF_VOICE_NO_PROMPT SCHOOL_OF_VOICE_ENGINES SCHOOL_OF_VOICE_MUTE; do
  if [ -n "${!var+x}" ]; then ENV_ARGS+=(--env "$var=${!var}"); fi
done

START_LINES="$(wc -l < "$LOG" | tr -d ' ')"
open -n "$APP" ${ENV_ARGS[@]+"${ENV_ARGS[@]}"} || exit 1

PID=""
for _ in $(seq 1 50); do
  PID="$(app_pid)"
  [ -n "$PID" ] && break
  sleep 0.1
done
if [ -z "$PID" ]; then
  echo "School of Voice did not start; the end of today's log ($LOG) follows." >&2
  tail -n 40 "$LOG" >&2
  exit 1
fi

tail -n +"$((START_LINES + 1))" -F "$LOG" &
TAIL=$!
trap 'kill -TERM "$PID" 2>/dev/null; sleep 0.5; kill "$TAIL" 2>/dev/null; exit 0' INT TERM

while kill -0 "$PID" 2>/dev/null; do sleep 0.5; done
kill "$TAIL" 2>/dev/null
echo "School of Voice exited."
