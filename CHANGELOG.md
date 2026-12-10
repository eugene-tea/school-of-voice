# Changelog

What changed, for someone who uses the app. Newest first.

## Unreleased

- **An app icon:** a dictionary's cover with the sound of "th" written on it between
  slashes, its bar the five level bars of the menu bar item, and a yellow bookmark.
- **The report's sidebar is laid out like the Mac's own.** Two rows that are always there
  come first, each with a symbol: **Summary** (it was called Progress) and the day, named by
  its date. The chooser of the day is on the day's row, and **Show 20 Words** is under the
  day's words, where the day and Top 10 pop-ups in the toolbar were. Words and sounds are
  set in the page's serif face. The window no longer stretches wider than its text.
- **Search**, in the toolbar (⌘F): a word or a phrase, looked for among the words scored and
  in what was written down of your speech, as far back as recordings are kept. Any word
  found has a page with every time you said it; a sentence found can be played with the
  ones around it.
- **Back and forward** along the pages you visited (⌘[ and ⌘]), and **smaller and larger
  text** (⌘- and ⌘+), both in the toolbar as in the Dictionary.
- **Bookmarks.** The bookmark beside a word's name puts the word under **Bookmarks** in the
  sidebar and has it followed in your history from then on, whether or not it gives
  trouble.
- **Hear Best Try.** The best practice try of a word is kept as a recording, to hear again
  and to measure the next try against, and a try says what your best is. Like every
  recording it is deleted with the retention; the next try is then the best again.
- **Recordings can be kept for two or three weeks** (Settings, General). A week is still
  what happens unless you choose otherwise, and three weeks is the longest.
- **The buttons of a word's page are in two rows:** to listen (Hear It, Hear Yourself) and
  to practise (Practice, Hear That Try, Hear Best Try).

- **Progress over weeks.** The app now keeps a history of the words you work on: for each
  word that gave trouble or that you practised, the day, how often it was said and weak in
  your speech, and how its practice went. **Progress**, at the top of the report's sidebar,
  shows today's words against a daily goal, the days in a row on which the goal was met,
  how many words are mastered, getting better or slipping, and charts of the last 30 days:
  the rating in practice, the words practised, and the share of your speech a listener
  would accept. A word's page has **Your history**: its stage, its practice by the day as a
  chart, and whether it came out right in your speech after practice. The sidebar lists
  words to **practise again**. A try that beats every earlier one of the word says so.
  Nothing reminds you; the count is in the report. The history is numbers only (no
  recording, no sentence) and stays until you clear it: Settings, Progress, has the daily
  goal, **Keep a history of words** and **Clear…**. Until now nothing that names a word
  was kept longer than 7 days; recordings, transcripts and sentences still are not.
- **A copy of the history in iCloud Drive, if you ask for it** (Settings, Progress, **Keep a
  copy in iCloud Drive**; off until turned on). One file, `School of Voice/history.json`,
  which another Mac with the app takes in. No recording goes there.
- **Show in the Dock** (Settings, General). With it on the app has a Dock icon that opens
  the report, and its menus show in the menu bar; the menu bar item stays.

- **The report window looks like the Dictionary app.** The list of words is a sidebar of
  the Mac's own kind, grey and the full height of the window. The day and the number of
  words to list are in the toolbar, beside the title and a line that counts the words to
  work on and names the engine that scored them. A word's page is set like a dictionary
  entry: the word heavy and in the serif face with its sounds beside it, what is to be
  read in the serif face, small spaced labels over a hairline for each part, and your own
  sentences in italics with a round play button.
- **A practice try shows a rating, where it showed a verdict.** The number was the engine's
  probability that a listener would accept the word, which is 99 for almost any word that
  can be understood, with an accent or without. It is now the engine's rating of how
  accurately the word was said, on which a fluent voice gets about 90 and the line under
  the try says so. A try is clean from 85 up with every sound in place. The scores kept of
  earlier tries were on the old scale and are gone.
- **A second scoring engine, OpenPronounce, and a choice between the two** (Settings,
  General, **Scoring engine**). It names the sound it heard in place of one it would not
  accept ("th as in think (the engine heard s as in see)") and is strict about the ends of
  words. It is a download of its own, about 2.3 GB: once it is chosen, Settings has an
  **Install** button under it and shows the install's steps, and so does the foot of the
  report window. Each engine keeps its own scores: after a change, the clips still kept are
  scored by the engine chosen at the next run, and the report and practice are that
  engine's. A practice try says which engine judged it.
- When an engine doubts a recording (too short, or not the word asked for), a practice try
  says so and asks for one more.

- **A Settings window** (**Settings…** in the menu, or ⌘, while a window of the app is in
  front), with two panes. General: the microphone, how long recordings are kept (1 to 7
  days), and when the day's speech is scored. Meetings: **Record my side of meetings**,
  **Treat “…” as headphones**, and a line that says what would happen to a meeting held
  now. The menu keeps what is done in the moment: the pauses, the report, the clips.
- **The menu bar item matches the menu bar in every state.** While recording it was tinted
  red, which the menu bar drew as black over a wallpaper that makes the other items white.
  It now takes the colour of the items beside it; recording shows as a dot between two
  bars.
- **Your own side of meetings, if you ask for it.** **Record my side of meetings** in
  Settings (off until turned on) records your microphone during a meeting in a browser,
  Zoom, Teams, Webex or Slack, and only while the sound is on headphones, so that nobody
  else is in the recording. On speakers nothing is recorded, and the menu says why. The
  Mac's headphone jack and Bluetooth headsets are known as headphones; for another device
  (a USB headset) Settings has **Treat “…” as headphones**. Private calls (FaceTime, the
  phone, WhatsApp, Signal and the like) are never recorded.
- **Practice is stricter and says more.** A try gets a score out of 100 and one of three
  grades: clean (80 or more, with every sound in place), close (a listener would follow,
  but something is off) or not yet. The sounds to work on are named and marked, and the
  score of the try before is shown. Before, anything a listener would follow at all was
  accepted, so a careless try passed like a careful one.
- **Hear Yourself is as loud as Hear It.** What the microphone recorded played 5 to 10 dB
  under the Mac's voice; your own words are now played at the voice's level. The clips
  themselves are not changed.
- The report window (**Open Report…** in the menu, or opening the app again), in the manner
  of the Dictionary app: the day's words to work on in a list, sorted into levels, and a
  page for each. A word's page marks the sound to work on, says how it is made, and lists
  the sentences it was said in.
- **Hear It** says the word in the Mac's voice, **Hear Yourself** plays the word cut out of
  your own clip, and the play button of a sentence plays the sentence.
- **Practice** records you saying the word and judges the try at once: accepted or not yet,
  and which sound is still weak. It is the one time the app opens the microphone itself.
- The nightly run starts by itself at 02:00, or when the Mac wakes after that, at
  background priority.
- A word said as its near twin ("sink" for "think") is now caught, in the nightly scores and
  in practice: the engine is also asked whether each consonant came out as itself.
- While School of Voice itself uses the microphone (practice, or one of its commands in a
  terminal), nothing is recorded as dictation.
- The nightly run (`school-of-voice nightly` starts one by hand). Each clip is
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
- Never the other side of a call. While a call app (Zoom, Teams, FaceTime, Slack, Discord
  and others) or a browser has the microphone, or is in front while anything has it,
  nothing is recorded.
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
