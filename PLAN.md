# Plan

What is still to do, in order. [CHANGELOG.md](CHANGELOG.md) has what is done.

## 1. Capture, checked against real dictation

Built and unit tested. Checked live on 12-07: the app sees Safari's audio process holding
the microphone, traces it to Safari and stays out; idle CPU time did not grow over 12 s; a
second copy leaves; SIGTERM quits cleanly; the data folder is 0700 and out of backups.

Not checked yet, and needs a person at the Mac (docs/DEVELOPMENT.md, "Checking capture by
hand"):

- [ ] A real recording through the microphone, end to end, in the signed build.
- [ ] Which process holds the microphone for the system's dictation on this macOS (`mic`
      shows it); the two IDs in `policy.rs` are from older systems.
- [ ] The same for VS Code's speech extension, Claude Code in a terminal, Claude's app, and
      the dictation tools on the default list.
- [ ] FaceTime and Zoom calls: the holder is named and blocked.
- [ ] How much of the first word is lost between the tool opening the microphone and our
      stream starting.
- [ ] AirPods: that our recording does not hold the headset in its call mode after the
      tool lets go.

Then:

- [ ] The settings window: the three lists, the input device, retention (1 to 7 days), the
      nightly time. Standard controls, a toolbar of panes.
- [ ] Launch at login.
- [ ] A model-based speech detector (Silero, through whisper.cpp) behind `SpeechDetector`.
- [ ] The app icon.

## 2. Setup and downloads

- [ ] The first-launch window: one recommended preset (Pronunciada and a mid-size Whisper
      model), its download size, one click.
- [ ] Downloads that resume and are checked against a checksum, into Application Support.
- [ ] A Python of our own through uv, pinned, apart from the system's.
- [ ] "Load from a folder" for a Mac that cannot reach Hugging Face.

## 3. The nightly run

- [ ] A launchd agent at the nightly time. launchd runs it at the next wake when the Mac
      slept through; no `pmset`. At background priority: on a laptop it will often run in
      the morning.
- [ ] whisper-rs (whisper.cpp, Metal): text, word times, confidence. Needs cmake in the
      build.
- [ ] Drop clips with low confidence, very short ones, noisy ones.
- [ ] The `Scorer` trait and Pronunciada behind it: one batch script a night, clips and
      transcripts in, JSON out. No server, no port, no Python during the day.
- [ ] The day added up: weakest words (ranked by repeated errors across clips), recurring
      problem sounds, an overall score. `progress_stats`.
- [ ] An ignore list for words (project names, jargon).

## 4. The morning report

- [ ] The day: score, words, sounds.
- [ ] Each word: its sentence, app and time, the person's clip, a reference voice (Kokoro or
      Piper).

## 5. Practice

- [ ] Play the reference, play the clip, record again, score at once, compare with the
      attempt before.

## 6. Release

- [ ] OpenPronounce as a second engine (downloaded, run as a separate process; see below).
- [ ] Tips from a local model through Ollama.
- [ ] A progress chart.
- [ ] Third-party notices; a notarized DMG; the Homebrew cask; `master` with one commit per
      release.

## Open questions

- **A transcript as the expected text.** The scorer is told what was said by a transcriber
  that heard the same audio. A word mispronounced badly enough is transcribed as another
  word, and that other word then scores well. So the report will be good at words said
  almost right and blind to the worst ones. Word confidence from the transcriber is itself a
  signal and may belong in the report.
- **Per-word statistics kept for good.** A list of the words someone says is content, not an
  anonymous number. Keep per-sound averages for good and per-word ones for a shorter time?
  Apply the ignore list before anything is stored?
- **OpenPronounce is AGPL-3.0** (its repository, 12-07), not MIT. As an engine the person
  downloads and that runs as its own process it can stay an option; it cannot be bundled.
- **Pronunciada is three weeks old** (created 11-16). The `Scorer` trait is what keeps that
  from mattering; its CLI and model are to be read before the nightly run is built on it.
- **Siri.** If "Hey Siri" keeps the microphone open in a process of its own, that process is
  on neither list and changes nothing. To be seen with `mic` on a Mac that has it on.
- **Out of scope for now:** feedback in real time, sync or accounts, languages other than
  English, pacing and filler words.
