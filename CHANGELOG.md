# Changelog

What changed, for someone who uses the app. Newest first.

## Unreleased

- The nightly run, started by hand for now (`school-of-voice nightly`). Each clip is
  transcribed on the Mac (Whisper) and each word is scored by a pronunciation engine
  (Pronunciada): the probability that a listener would accept the word, and each of its
  sounds. Speech in another language, and anything the transcriber was unsure of, is left
  out. Nothing is sent anywhere.
- The report (`school-of-voice report`): the day's weak words sorted into four levels by how
  much evidence there is, from "every time" to "once", so that the few habits worth fixing
  come before the many one-off low scores. A sound that is weak most of the times it is said
  is named as a habit, with the words it was weak in. The small words of grammar (the, to,
  of) are left out, because fluent speakers shorten them too.
- The transcriber and the scoring engine are installed on request into the data folder
  (`school-of-voice engines install`, about 1.9 GB) from a lock file that pins the version
  and checksum of every package. Deleting the folder removes them.
- The menu bar item: five bars while waiting for dictation, a red dot between two bars while
  recording, five dots while paused or while a call is on. Its menu says the same in words
  and counts the day's clips.
- Recording alongside dictation. While an app on the allow list (code editors, terminals,
  Claude) or a dictation tool (the system's, and tools like it) has the microphone open,
  School of Voice records too, and stops when the app does.
- Never during a call. While a call app (Zoom, Teams, FaceTime, Slack, Discord and others) or
  a browser has the microphone, or is in front while anything has it, nothing is recorded.
- Clips: the silence before, after and inside the speech is cut, and what is left is kept as
  an Opus file (mono, 16 kHz) with the app it was for, when it started and how long it is. A
  recording with no speech, or less than 0.4 s of it, is not kept.
- Pause for an Hour, Pause Until Tomorrow, Pause, and Resume. A pause is remembered across a
  restart, and one with an end ends by itself.
- Everything older than 7 days is deleted: at launch, and every six hours while the app
  runs.
- The data folder is readable by its owner alone and is kept out of Time Machine and other
  backups.
- The app asks for the microphone at its first launch. If access is off, the menu says so
  and opens the right page of System Settings.
- Quitting (the menu, a logout, a restart) keeps what is being said at that moment.
