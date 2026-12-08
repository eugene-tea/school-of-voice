# Plan

What is still to do, in order. [CHANGELOG.md](CHANGELOG.md) has what is done.

The whole loop now runs: capture during the day, the nightly run, the report, practice. What
follows is what is not checked yet, what is rough, and what is not built.

## 1. To be checked by a person at the Mac

Everything below was run on 12-07 with the Mac's own voice through a loopback device, or on
the first four real clips. None of it has been heard by a person yet.

- [ ] **The report window in use.** First use, 12-08: Hear Yourself was far quieter than
      Hear It, and Practice accepted every way of saying "directory". Both are changed
      (playback at the voice's level; three grades and a higher bar) and both are to be
      tried again by ear. Still open: the window with VoiceOver and in light mode.
- [ ] **The nightly run by itself.** It started on its own at 02:01 on 12-08 with nothing
      waiting. Not seen yet: a morning with the day's clips scored, and nothing felt while
      it ran.
- [ ] Which process holds the microphone for the system's dictation on this macOS (`mic`
      shows it); the two IDs in `policy.rs` are from older systems.
- [ ] The same for VS Code's speech extension, Claude Code's own voice input, and the
      dictation tools on the default list.
- [ ] FaceTime and Zoom calls: the holder is named and blocked.
- [ ] AirPods: that our recording does not hold the headset in its call mode after the
      tool lets go.

## 2. What the first real data left open

- [ ] **The bar of a clean try** (`practice.rs`: 0.8) comes from one word and one person:
      careful 0.97, careless 0.61 to 0.77. Said right by the Mac's best voice, 5 words of
      46 fell under it, and 7 with the check of each sound. Said wrong on purpose,
      "directly" reached 0.79 through the loopback. A week of tries will say where it
      belongs, and whether the night's bar (0.5) lets too much pass as well.
- [ ] **The same recording scores differently by the path it took:** "dilectoly" for
      "directory" was 0.15 from a file and 0.63 through the loopback device. How much a
      score moves between two tries by the same person is still not measured.
- [ ] **The bars of the levels** (`report.rs`: a habit is a sound weak in at least 15% of
      its occurrences, at the low end of what the count supports, and said ten times) are
      first guesses. Four clips cannot test them; a week of dictation can.
- [ ] **How often the engine marks a fluent speaker down.** Its authors give 2.7% of a native
      speaker's words below 0.6. On the first clips the second question (did a consonant
      come out as itself) flagged 11 of 187 consonants, 8 of them in the small words of
      grammar that are left out anyway, and the other 3 in words the first question had
      already marked. Too little to call it.
- [ ] **The small words of grammar are no evidence at all** (the, to, of: fluent speakers
      shorten them). That also drops the th of "the" and "this", where the th habit lives
      for many learners. Count their consonants after all?
- [ ] **Vowels have only the first question.** The second one failed on the Mac's own voice
      (it called a correct "ship" closer to another vowel), so it is asked of consonants
      only. "Ship" said as "sheep" was still caught, by the first.
- [ ] **A transcript as the expected text.** A word the transcriber mishears comes back as a
      mispronunciation that never happened. The large model and the confidence bars removed
      every case in the first clips ("Opus" as "operas" with the small model). A word
      mispronounced badly enough to be heard as another word is still invisible.
- [ ] **Speed.** 2.4 times real time on the CPU at full precision. The library's Metal
      backend was 5.5 times and calls itself experimental; to be tried for a week before it
      is trusted with the night.
- [ ] **The advice for each sound** (`sounds.rs`) was written for this app and has not been
      read by a teacher.

## 3. Capture

- [ ] Start sooner. Most of the 180 ms is opening the audio stream; a stream kept built and
      unstarted would leave only the start. In the first real clips a person took longer
      than that to start speaking, so nothing was lost; to be measured on a USB microphone.
- [ ] Channels are averaged to mono, so a microphone on one input of a two-input interface
      is recorded 6 dB down. Take the loudest channel instead?
- [ ] A browser tab that keeps the microphone open blocks every recording for as long as
      it stays open (seen 12-07 with Safari). The menu says so; is that enough?
- [ ] A model-based speech detector behind `SpeechDetector`.

## 4. Settings and setup

- [ ] The settings window: the three lists of apps, the input device, retention (1 to 7
      days), the nightly hour, the transcriber's model, the words to leave out. Standard
      controls, a toolbar of panes.
- [ ] Launch at login.
- [ ] The first-launch window: what will be downloaded and how big it is, one click. Today
      the report window's Install button does it without showing progress in bytes.
- [ ] uv downloaded by the app (today it must be on the Mac already).
- [ ] Downloads that resume, and "load from a folder" for a Mac that cannot reach Hugging
      Face. (Checksums are there: the lock file's for the packages, the engine's own for its
      model.)
- [ ] A way to remove the engines from the app (today: delete the `engines` folder).
- [ ] The app icon.

## 5. The report and practice

- [ ] Leave a word out from its page ("not a mistake", "never show this word").
- [ ] A word's history across the week on its page, and a sound's.
- [ ] Practice of a sound: the person's own words with it, one after another.
- [ ] A better voice for Hear It when the Mac has only the compact ones: Kokoro or Piper,
      downloaded like the engines. The engine can check the voice the way it checks a
      learner; a model that scores low on the word should not be played.
- [ ] A progress chart from the averages by sound that are kept for good.
- [ ] A notice in the menu when a new report is ready (not a notification: nothing may
      interrupt).

## 6. Release

- [ ] OpenPronounce as a second engine (downloaded, run as a separate process; AGPL-3.0, so
      never bundled).
- [ ] Tips from a local model through Ollama.
- [ ] Third-party notices; a notarized DMG; the Homebrew cask; `master` with one commit per
      release.
- [ ] The engine's C++ core in place of Python, once it turns text into sounds as well
      (today that part is Python only).

## Decided

- **Nothing kept for good names a word.** Averages by sound stay; per-word statistics go
  with the week. A list of the words someone says is content, not an anonymous number.
- **No `pmset`, no launchd job.** The app is running anyway; a timer on the wall clock
  starts the run at its hour or at the first wake after it.
- **Out of scope for now:** feedback in real time, sync or accounts, languages other than
  English, pacing and filler words.
