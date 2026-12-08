# Changelog

What changed, for someone who uses the app. Newest first.

## Unreleased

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
