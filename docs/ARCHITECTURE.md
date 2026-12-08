# How School of Voice is built

## What it does, in one loop

1. **Workday: capture only.** While another app is using the microphone for dictation, record
   alongside it, cut the silence, keep an Opus clip tagged with the app the words were for.
2. **Night: process.** Transcribe each clip, drop the ones the transcriber was unsure of,
   score the rest with a pronunciation engine, add the day up, delete what is older than
   7 days. *(Not built yet.)*
3. **Morning: optional practice.** A report, the person's own clip beside a reference voice,
   re-record and score on the spot. *(Not built yet.)*

## The rules the code keeps

- **Zero interference.** Nothing is shown, played or asked during the day. Daytime work is
  saving clips and nothing else: no transcription, no scoring, no model in memory. While no
  dictation is going on the app sleeps: it does not poll.
- **Delayed review.** All analysis runs at night; practice is optional.
- **Fully local.** Audio, transcripts and scores never leave the Mac. The network is for
  downloading engines and models, on request, and for nothing else. The capture build opens
  no connection at all.
- **Short retention.** Clips, transcripts, word scores, daily reports and practice attempts
  are deleted after 7 days at most (`sov_core::MAX_RETENTION_DAYS`); settings shorten that,
  never extend it. Only `progress_stats` stays. The files are the ground truth: a clip file
  older than the retention goes whether or not the database knows it. The data folder is
  kept out of backups, and deleted rows are overwritten (`secure_delete`), not left in the
  database file's free pages.
- **Other people are not recorded.** Call apps and browsers are blocked by default, by who
  holds the microphone and by what is in front.
- **Upstream engines, not forks.** Pronunciation engines are pinned upstream packages behind
  a `Scorer` trait. Their scoring logic is never ported or copied.
- **Portable core.** Everything that is the same on every OS is in `crates/core`, written
  against the traits of `crates/platform`. An OS adds implementations of those traits and an
  app of its own with a native UI; it does not touch the core.
- **Lean install.** The app is a few megabytes. Engines and models are downloaded at the
  first launch, not shipped.
- **Nothing private in the repo or the log.** No clips, no transcripts. The log says what
  the app did (a clip of so many seconds, for such an app), never what was said.

## The parts

```
app/macos            the macOS app: AppKit through objc2, and the subcommands
  status_item.rs       the menu bar item and its menu
  glyph.rs             the menu bar glyph, drawn in code
  app.rs               NSApplication, the capture service's handle, events to the menu
  mic_access.rs        asking for microphone access, and reading whether it was given
  cli.rs               mic, capture, clips, export, purge, devices, paths
crates/core          the same on every OS
  capture.rs           the capture service: when to record, and recordings into clips
  policy.rs            the allow, dictation and block lists; the verdict on a moment
  audio/               resample to 16 kHz, find the speech, cut the silence, Opus in Ogg
  db.rs, schema.sql    coach.db
  retention.rs         the purge
  settings.rs          what a person can change
crates/platform      what the core needs from an OS, as traits; audio capture on cpal
crates/platform-macos  Core Audio (who has the microphone), NSWorkspace (the app in front)
```

The UI is native to each OS. On macOS it is AppKit driven from Rust, with standard controls,
system fonts and dynamic system colours only. Another OS gets an app of its own beside
`app/macos`, on the same core.

## Capture

### Who has the microphone

The question the capture service asks is "which processes are recording right now", and
Core Audio answers it per process (`kAudioProcessPropertyIsRunningInput` on each of its
process objects, macOS 14.2 and later). The simpler flag on the input device
(`kAudioDevicePropertyDeviceIsRunningSomewhere`) cannot be used: it stays on for as long as
School of Voice itself records alongside a dictation tool, so it never shows the tool
letting go. This process is always left out of the answer. What counts as recording is
Core Audio's call, not ours: a process is a holder when it runs input on a device, which
includes a program that plays through a device with inputs and leaves its input side on.

Each holder is traced back to an app (`platform-macos/src/process.rs`): the app bundle its
executable is inside, else the app of the process macOS holds responsible for it (a tool run
in a terminal is the terminal; a browser's audio process is the browser), else its nearest
ancestor inside an app.

Watching costs nothing while nothing changes. Core Audio calls a listener when a process
starts or stops recording, when a process attaches or goes away, and when the input device
starts or changes; the listener wakes a thread that reads the new state. While a recording
is running the holders are also asked for outright twice a second, in case a notice was
lost: recording past the end of dictation is the one thing that must not happen.

### The verdict (`policy.rs`)

Three lists of bundle IDs (a pattern ending in `*` matches by prefix):

1. **block** (calls, browsers): a blocked holder, or a blocked app in front while anyone
   holds the microphone, stops everything. Wins over the other two.
2. **allow** (editors, terminals, Claude): an allowed holder starts a recording, and the
   words are for its app.
3. **dictation** (the system's dictation, and tools that type into any app): a dictation
   holder starts a recording, and the words are for the app in front.

A holder nothing could be found out about counts as the app in front. Every other holder
neither starts nor stops anything: a level meter, or a voice assistant listening for its
name, must not keep dictation from being recorded.

### From a recording to a clip (`capture.rs`, `audio/`)

While recording, the service wakes ten times a second, takes what the device has (mono
`f32` at the device's rate, through a lock-free ring from the audio thread) and resamples it
to 16 kHz. When the verdict stops being "record" it closes the device at once (so a
Bluetooth headset goes back to its better sound), finds the speech, cuts the silence around
and inside it, writes an Opus file and adds a row to `clips`. A recording with no speech, or
less than the minimum, is dropped. A recording longer than five minutes is cut into clips of
that length.

- **Resampling** is a polyphase windowed-sinc filter that stops everything from the new
  Nyquist frequency up by 80 dB, so sibilants above 8 kHz do not fold back into the band the
  scorer listens to.
- **Speech detection** sits behind a trait (`SpeechDetector`). The detector of this build is
  a level threshold set from the recording itself, which is enough to cut the silence around
  push-to-talk dictation. A model-based one (Silero) replaces it later; see PLAN.
- **Opus** is libopus transpiled to Rust (`unsafe-libopus`): the same bitstream, with no C
  toolchain in the build on any OS. 32 kb/s, 20 ms frames, in an Ogg container (RFC 7845).

## Threads

- **Main**: AppKit. Owns the menu bar item and the app's state.
- **capture**: the capture service (`sov_core::capture::spawn`). Owns the audio stream, which
  on macOS belongs to the thread that opened it, and is the only writer of `coach.db`. Told
  what to do through its handle (a channel); tells the main thread what happened through
  GCD.
- **mic-watch**: woken by Core Audio's listeners, reads who holds the microphone, hands
  changes to the capture thread.
- **the audio thread** (Core Audio's): the device's callback. Averages the channels to mono
  and pushes into the ring; no allocation, no locks.
- **signals**: waits for SIGTERM and SIGINT and quits the app the way the menu does.

## Storage

`~/Library/Application Support/School of Voice/` (Application Support, so there is no
file-access prompt): `coach.db` and `clips/YYYY-MM-DD/HHMMSS-mmm.opus`. Folders are 0700,
files 0600. The log is `~/Library/Logs/School of Voice/YYYY-MM-DD.log` and is purged with
everything else.

| Table | Holds | Kept |
| --- | --- | --- |
| clips | path, start, duration, the app, status | 7 days |
| transcripts | text, word times, confidence | 7 days |
| word_scores | word, position, score, phoneme details, engine | 7 days |
| daily_reports | overall score, top words, problem sounds, tips, engine | 7 days |
| practice_attempts | word, score, the score before | 7 days |
| progress_stats | date, sound or word, average score, count | for good |
| settings | one JSON value | |

`engine` is in the keys of everything scored, so two engines can score the same day side by
side.

## Calls outside the SDK

One: `responsibility_get_pid_responsible_for_pid`, which tells which app macOS holds
responsible for a process (it is how the system itself decides whose microphone permission
applies). It is looked up by name at run time; without it, attribution falls back to the
process tree.

## Where this differs from the first plan, and why

- **Mic-off detection.** The plan watched the device's "running somewhere" flag. That flag
  never turns off while we record ourselves, so the per-process view is used instead. It
  also made the block list sound: a call in the background is seen as a call even with an
  editor in front.
- **Native UI instead of a web view.** AppKit from Rust, as a menu bar app this small
  should be, and no web runtime in the bundle. Other systems get their own native UI.
- **No `pmset` wake.** It needs root. A launchd calendar job already runs at the next wake
  when the Mac slept through its time, so "02:00 or the next wake" needs nothing more. On a
  laptop the run will often happen in the morning; it must then run at background priority.
- **Speech detection without a model, for now.** Silero through ONNX Runtime would add
  about 20 MB to a 5 MB app for a job the level threshold does. whisper.cpp, which the
  nightly run needs anyway, has Silero built in: that is the plan for it.
- **OpenPronounce's license.** Its repository says AGPL-3.0, not MIT as the plan had it. It
  can still be an optional engine the person downloads and that runs as a separate process,
  but it cannot be bundled or linked into an MIT app. Pronunciada (Apache-2.0) stays the
  default.
- **Per-word statistics are not anonymous.** A list of the words someone says is content.
  The plan keeps per-word averages for good; that needs a decision (see PLAN).
EOF
