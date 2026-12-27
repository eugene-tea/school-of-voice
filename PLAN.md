# Plan

What is still to do, in order. [CHANGELOG.md](CHANGELOG.md) has what is done. Gone over whole on
2026-12-26, after three weeks of use by the first person: what use has answered is taken out,
and what was settled on the way is under [Decided](#decided).

## 1. Before 0.5.0

Three readings of the whole code by fresh eyes are done (2026-12-26), and what they found is mended.

- [ ] **The mends on a second look,** and with a real call: a meeting put on the speakers in Zoom itself while the
      Mac is on headphones, a call in an app no list names, a call that begins during practice. And
      with a USB microphone that has a headphone socket, which macOS names among the outputs of a call.
- [ ] **A few days of use** of the new score, and of a word's page without a number.
- [ ] **A stranger's Mac.** The DMG on a Mac that never had the app: Gatekeeper, the microphone
      question, **Install** with nothing on the disk, the first rating.
- [ ] **An update between two notarized releases,** by its own click: the app replaces itself, the
      window comes back, and newer engines come in after it. Seen with test builds
      (2026-12-25), and with no network never.
- [ ] The pictures of the README and the website taken again: a try has no number now.

## 2. Next: meetings

Meetings are where most people speak most, and the first person's are not recorded: at their
desk the sound is on speakers.

- [ ] **Meetings on speakers.** Nothing is recorded then, because the microphone hears the
      others. Three ways in: the system's echo canceller on our own stream; keeping only the
      stretches where one voice is far above the rest; or knowing the person's own voice and
      keeping nothing else. Each has to be shown to leave nobody else in a clip before it is
      allowed to record.
- [ ] **Speech heard over the speakers.** An assistant that talks back, on speakers, is in the
      microphone and is scored as the person's own. Leaving out what is heard while an app has
      sound going out does not work: nearly nine of ten dictations begin with such a stream open, most
      often the very app that is dictated to (268 of them, 2026-12-19 to 26). Knowing the person's
      voice would answer this too.
- [ ] **A day of meetings may not fit in the night.** Half an hour of speech took an hour and seven
      minutes at the priority the night runs at (2026-12-26), where the transcriber alone, at
      full speed, is 2.4 times faster than speech. Find where the time goes first. The library's Metal backend was twice as fast
      again, and calls itself experimental.
- [ ] A meeting on a Bluetooth headset, and one with headphones in the Mac's own jack; and whether a
      browser keeps the microphone while one is muted. If it does, what is said to someone in
      the room is recorded too.

## 3. Open questions of the score

- [ ] **The engine's next version** has a network of its own for a word said alone. It should catch more
      sounds that are missing or wrong, and it will move where **Right** ends and **Almost** begins
      (`scale::GOOD`, for a word 0.855 of the engine's own rating). Before it is pinned: `scripts/fit-scale.py`, and
      the good and the near-miss words of a Mac's voice.
- [ ] **What an update of an engine does to the days already scored.** Recordings still kept can be scored
      again (a week took a minute and a half), and that is done now when the app itself asks for a new
      number. Whether a new engine should do it, and what then becomes of the days whose
      recordings are gone, is undecided.
- [ ] **The other languages.** English is fitted on people; the other six on the Mac's voices, and nobody who learns one
      has used them. Open for each: natives and learners who talk, with a licence that allows it;
      whether the accent in the score ranks learners at all (in English it does: of 47 Russian speakers who live where it is
      spoken, the earlier they came the more native they sounded, 0.62; the engine's author found it
      no better than chance for French, German and Spanish); the lists of grammar words; the readings, which nobody fluent has
      read; and plain names for the sounds, which are symbols until then.
- [ ] **When a sound is a habit** (`report.rs`: weak in 15% of its times at the low end of what the count supports, and
      said ten times) was a first guess. There are weeks to test it on now.
- [ ] **A word the transcriber mishears** comes back as a mispronunciation that never happened, and one said badly enough
      to be taken for another word is never seen. The large model and the confidence bars leave few; how
      few is not measured.
- [ ] **A strong accent may be taken for another language,** and its clip dropped. Rare so far: of some 250 clips
      of a week, four, none longer than a second. German read by a French voice was heard as French.

## 4. Small, each by itself

- [ ] **Leave a word out** from its page ("not a mistake"). The settings have the list and no
      window shows it. With it, a way to drop a word from the history.
- [ ] **Any word can be practised.** A word typed into the search that was never said has no page, and one
      practised three weeks ago and not said since is not found.
- [ ] An app says of itself what it is (`LSApplicationCategoryType`), and every coding app on the first person's Mac
      says that it is a developer's tool. One that no list names could be taken for one to dictate in by that.
- [ ] A recording is made from the Mac's own microphone, or the one chosen in Settings, where the app that is dictated to
      may use another. macOS says which one it has open, as it says where it plays.
- [ ] A meeting app set to headphones on a cable, which the Mac's own sound does not go to, cannot be told that they are:
      Settings asks of the Mac's output alone.
- [ ] In a reading, a word the engine did not hear at all is set in full ink like the others when its sentence is
      over. Left grey, it would say so.
- [ ] In a reading, a click on a sentence could make it the one to read: again, or from further on.
- [ ] A sound's page could have a reading of the person's own sentences, as a word's page has.
- [ ] A microphone on one input of a two-input interface is recorded 6 dB down, since channels are
      averaged. Take the loudest?
- [ ] A Bluetooth loudspeaker is taken for a headset until Settings are told. Asking the system for its
      kind needs the Bluetooth permission.
- [ ] The engines: a way to stop an install without quitting, its progress in bytes, and a way to remove them from the app
      (today: delete the `engines` folder).
- [ ] The engine's process kept off the network by the system and not by the libraries' own switches. Scoring
      ran unchanged under `sandbox-exec`, which Apple calls deprecated.

## 5. Not yet seen by anyone

- [ ] **Accessibility.** What each window hands to VoiceOver is checked by a command and by tests. Nobody has
      listened to it, or used Voice Control, Full Keyboard Access, Increase Contrast or Reduce Motion.
      [.github/ACCESSIBILITY.md](.github/ACCESSIBILITY.md) lists what is known not to work.
- [ ] **Two Macs and one history.** The copy in iCloud Drive runs on one Mac. How long a second
      waits for the file, and what macOS answers when the folder is refused, is not known.
- [ ] **Who holds the microphone** (`school-of-voice mic` shows it) for the system's dictation, VS Code's speech extension, FaceTime and
      Zoom; and that a recording does not hold AirPods in their call mode after the tool lets go.
- [ ] The icon in its clear and tinted forms, and on a macOS before 26; the menu bar's glyph on a display that is not Retina.

## 6. Later

- [ ] The Homebrew cask, in the tap.
- [ ] A background for the DMG's window that says what the app will ask for.
- [ ] **How the last words came out, in the menu bar,** while speaking elsewhere. A stretch is scored in a
      fifth of its length, so a dictation could be rated about two seconds after it ends. It undoes two
      things decided below, so it is a setting that is off, and never a blinking light or a colour alone.
- [ ] A better voice for **Mac's Voice** when the Mac has only the compact ones, downloaded like the engines.
      The engine can check a voice as it checks a learner.
- [ ] Two or three languages at once. The storage, the night and the engines take a list; the setting and
      the windows take one.
- [ ] A word as its language writes it: a German noun in capitals, a French one apart from its article.
- [ ] Korean, Mandarin and Japanese. The first engine scores them. Korean words change their endings, so
      one would be many rows; the other two need packages the lock does not have, and words that are
      not set apart by spaces.
- [ ] The history's copy in an iCloud container of the app's own.
- [ ] A Mac set up from another by Migration Assistant has the other's name in the copy (`history::this_mac`), and the two write one
      file: neither sees the other. A new name when the hardware is another, with what came along counted as the old Mac's.
- [ ] The engine's C++ core in place of Python, once it turns text into sounds as well (in 1.6.0 it does not).
- [ ] The advice for each sound (`sounds.rs`) read by a teacher.
- [ ] **Words to leave out.** One that keeps coming into **Words to work on** and is of no interest (a product's
      name) could be ignored on its page, and found again under the bookmarks, where a person's own marks
      are: a word is bookmarked or ignored, not both. The core can do it (`Settings::ignore_words`: out of
      the lists, the counts and the underlines, and still found by a search), and no screen offers it. To
      settle: that the day's score does not move by it, and how another Mac hears of it.

## Decided

- **An accent is in the score, and is not heard sound by sound.** A check of every sound against every other was built and
  tried on some seven hundred people. It marks natives too: of 100 words, 6 to 10 of a native's and 15 to 17 of a learner's, scattered over
  all sounds, whatever natives it is taught with. The engine's author came to the same view:
  https://github.com/moglearn/pronunciada/issues/24. A model taught on graded sounds could do it; that is research, and
  nothing here waits for it.
- **A night that was missed is not made up for in the morning.** With the Mac off or restarted at the hour, the recordings
  wait for the next night or for **Score Now**. A run at the start of the app would take the Mac from its person just as they
  begin their day. Asked and answered twice (2026-12-15 and 26). If anything ever does it, it is macOS's own scheduler,
  while the Mac is idle and on power.
- **A word by itself has no number.** Natives and learners get the same there, by both engines. A try says how it came out, and
  the word's sentences are read for a score (2026-12-26).
- **Talk is not held to vowels and small words.** In meetings, natives blur the vowels of 6 words in a hundred and learners of 7, and
  swallow the small words alike (9 and 9). Read aloud the same questions tell them apart, and are asked (`Manner`).
- **One engine is offered.** The second hears no accent, takes a final z for an s, and cannot follow a reading. It is kept in working order and
  measured again when it gets better.
- **A history of words is kept, as little of it as shows progress.** A list of the words
  someone says is content, not an anonymous number, so for a while nothing that named a
  word outlived the week. Progress over weeks cannot be shown from a week. What is kept
  now: only words that gave trouble, were practised or were bookmarked; a day and numbers,
  never audio, a sentence, an app or a time; a setting that turns it off; a button that
  clears it.
- **Statistics are for life.** For a while no hour outlived the recordings, because a year of hours shows when someone works. The retention is there for
  the recordings, which somebody could get at; a time and a score say nothing of what was said, and they are the part worth having years
  later, as a solar panel's or a house's are. So the hours are kept, and so is what practice came to, before there is a chart for it; and every
  copy holds them, in iCloud Drive and wherever else one is ever kept. They are the person's and not a Mac's: several Macs are added up (2026-12-27).
- **A week by default, three at most.** The retention was seven days and no more. A person
  who wants to look further back can choose two or three weeks; the report's evidence stays
  the week up to the day, so the levels mean what they meant.
- **Nothing reminds, and nothing counts practice.** There is no goal of words to practise
  and no run of days: speech is the measure, and practice is marked where it was done. No
  notification, no badge, no menu bar change, not for a new report either: the day is not interrupted.
- **A text of one's own is gone with the window.** So are the sentences of a word put together for a reading. What was read is
  kept as practice is, with the retention.
- **The readings are the app's own, or nobody's.** Left out because they are somebody's text, or may be: the
  Rainbow Passage, "Please call Stella", "Comma Gets a Cure", the Harvard sentences, and the
  line about the rain in Spain. Not used as sources: collections of unconnected sentences,
  Wikipedia (a credit with every text, and a connection to fetch it), old books (not how anyone
  speaks now).
- **The copy is a file in the person's own iCloud Drive, off by default.** It is the one
  thing that leaves the Mac, it is words and numbers, and the app makes no connection for
  it.
- **No `pmset`, no launchd job.** The app is running anyway; a timer on the wall clock
  starts the run at its hour or at the first wake after it.
- **A language is in the key of everything scored or kept.** One language is practised at
  a time, and each has a history of its own. It was built this way before the first
  release, while only one person's data had to be moved: adding a language to the keys
  later would have meant moving everyone's.
- **Out of scope for now:** feedback in real time on speech during the day (a reading on
  the Practice page is followed as it is read, which a person starts), sync or accounts,
  pacing and filler words.
