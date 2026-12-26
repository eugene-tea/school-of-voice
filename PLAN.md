# Plan

What is still to do, in order. [CHANGELOG.md](CHANGELOG.md) has what is done.

The whole loop now runs: capture during the day, the nightly run, the report, practice. What
follows is what is not checked yet, what is rough, and what is not built.

## 1. To be checked by a person at the Mac

Everything below was run on 12-07 with the Mac's own voice through a loopback device, or on
the first four real clips. None of it has been heard by a person yet.

- [ ] **The report window in use.** First use, 12-08: Hear Yourself was far quieter than
      Hear It, and Practice accepted every way of saying "directory". Second use, 12-09:
      words said with an accent that the person could hear got 99 most of the time. All
      three are changed (playback at the voice's level; three grades; the rating shown in
      place of the verdict) and are to be tried again by ear. The window's look was made
      over on 12-09 after the Dictionary app and seen on screen in light and dark, in a
      copy that was not in front. Still open: the window in front and in use by a person,
      at its narrowest, and with VoiceOver.
- [ ] **Saying a sentence again, by a person.** Built on 12-11 and run with the Mac's own
      voice through a loopback device (a right reading came out right, a wrong one weak,
      by both engines). Not tried by a person at a microphone: whether a second and a half
      of silence ends a sentence too soon or too late, whether fifteen words is the right
      length of a line, and whether the verdict on one word in a sentence agrees with the
      ear. A sound page still counts the times weak where a word's page counts the times
      right.
- [ ] **The Summary page, in use.** Built on 12-09 and seen as pictures drawn off screen
      from made-up history, and from a copy of the real one. Not seen by a person: the page
      in front, in dark mode, at its narrowest (the list of words with its arrows), with
      VoiceOver; the arrows after two weeks of real nights, when there is a week before.
- [ ] **Show in the Dock.** macOS reported the app as a Dock app with the setting on at
      launch and as a menu bar app with it off. Not seen: the switch flipped in the
      Settings window (whether the window stays in front and the menus appear at once),
      and the icon's click.
- [ ] **The copy in iCloud Drive.** Tested between two databases and a folder on disk.
      Never run against iCloud Drive itself: whether macOS asks for the folder, what it
      answers when refused, and how long a second Mac waits for the file.
- [ ] **The report window as made over on 12-09, in use.** Run on 12-09 in a copy of the
      app on made-up days, on screen in dark mode, driven through the system's
      accessibility: choosing a word, back, the earlier day, the longer list of words (a switch since removed),
      larger text, a search typed and its results, the bookmark put on from the menu,
      Practice with no engine installed, the About panel and the Settings window all did
      what they should. Still not done by anyone: the
      window's widest and narrowest, the light appearance on screen (seen as pictures
      only), a best try kept and played, Hear It and Hear Yourself by ear from the new
      menu commands.
- [ ] **The day's score, on real nights.** Built on 12-09 and seen on made-up days, as
      pictures in light and dark; its controls and those of the Bookmarks page were pressed
      inside the program, never on screen. Open: what numbers real dictation gets over
      weeks (a rehearsal on a copy of real clips, 12-09: three days at 66 to 74, single
      clips from 46 to 87, a hundred clips rated in a minute), whether a stretch of fifteen
      seconds is rated as steadily as a single word, whether the scale (forty points under
      a fluent voice to 100) and the colours fit them, and how OpenPronounce's ratings of
      long stretches compare. Not built: a click on a bar going to that day, and an average
      by the hour over many days (it would keep hours past the retention, which the rules
      do not allow as they stand).
- [ ] **The Bookmarks page, in use:** with a hundred words, at the largest text sizes, and
      whether the average of every try is the number to show or the latest day's.
- [ ] **Accessibility, by a person.** Reviewed on 12-09 by reading what each window hands
      to VoiceOver (`school-of-voice voiceover`, and the system's own view of the running
      app) and by measuring pictures. Nobody has listened to VoiceOver read it, used
      Voice Control or Full Keyboard Access on it, or looked at it with Increase Contrast
      and Reduce Motion turned on. The announcement of a practice try's result has never
      been heard. [.github/ACCESSIBILITY.md](.github/ACCESSIBILITY.md) lists what is known
      not to work.
- [ ] **The two engines side by side, by a person.** On 12-09 both were run on files: the
      Mac's voice saying words right and as near misses, and words cut out of real clips.
      Not done yet: a person practising the same words with each engine and saying which
      verdicts match what they hear. That is what the choice in Settings is for.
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
- [ ] **The Settings window by hand.** On 12-08 both panes were drawn into pictures and
      looked at (dark mode), and every control was pressed in a window that was not shown:
      each reported its change, the toolbar changed panes, and the rows were built again
      when the sound moved. Not done yet: a person clicking in the window of the running
      app and seeing the setting kept after a restart, light mode, VoiceOver, and Full
      Keyboard Access.
- [ ] **The menu bar glyph in the menu bar.** Its four forms (the ring with bars, a dot,
      a pause's bars or a slash inside) were looked at only as pictures, at the menu
      bar's size beside system symbols. Not seen: in the real menu bar over a light and a
      dark wallpaper, on a display that is not Retina, and with Reduce Transparency on.
- [ ] **A real meeting.** Record my side of meetings was run on 12-08 with a stand-in for
      a meeting through the loopback device (`make test-capture`): recorded with the
      output counted as headphones, not recorded with it counted as speakers. Not done
      yet: a meeting in a browser on a Bluetooth headset, headphones in the Mac's own jack
      (kept apart from the speakers by the jack's source, which could not be read with
      nothing plugged in), and
      whether a browser keeps the microphone while one is muted in the meeting. If it does,
      what is said to someone in the room is recorded too.

## 2. What the first real data left open

- [ ] **The bar of a clean try** (`Scoring::clean_rating`: for English 0.85 and 0.7) comes from one
      voice of the Mac saying some 60 words: it is where the lowest tenth of them began. No
      person's careful tries have been measured against it. Of 17 right words by that
      voice the first engine refused 2 and the second 5; of 18 near misses the first let
      3 pass and the second 1. With version 1.6.0 of the first engine, of 14 wrong words
      by that voice 4 passed as clean ("directly" for "directory", "bet" for "bat", "zis"
      for "this", "wedder" for "weather"), where 1.3.0 let 2 pass ("wedder", and "ship"
      for "sheep"). A week of tries will say where the bars belong.
- [ ] **Neither engine measures an accent word by word.** Both learned from raters of
      learners, who accept an accent they can follow. The first engine gives a whole
      recording a probability that the speaker sounds native (0.07 to 0.38 on the first
      person's clips), which it says is not for ranking learners and which jumps about on
      single words (0.01 for the Mac's own voice saying "these"). Shown per day it could
      be the number that moves as an accent does; not used yet. The
      engine's strictest bar tells a Russian voice's English from native voices' by their
      words (52% weak against 4 to 9%). Whether it tells one person's stronger accent from
      their better one was tried on 2026-12-25 with the same text read both ways by the
      first person: it does not (12 and 10 words of 73 weak, the rating 84 both times). What did was the engine's
      check of two sounds by name (`contrast(against=)`) for the swaps of the person's first
      language: 2 words in the best reading, 11 in the heavy one, 1 of a US voice's and 52
      of a Russian voice's. A list for each pair of languages does not scale. Asked of the
      engine's author: https://github.com/moglearn/pronunciada/issues/24. To be tried
      meanwhile: whether a person's own list can be learned from their week of speech. The
      engine's rating of prosody stood
      further apart than its rating of sounds (83 against 92 and 93, where the other had 85
      against 91), and is not shown.
- [ ] **The app's own scale, with the accent in it.** Next after 0.4.0. One score and no second
      number on any page. **The scale is the app's and the engines are fitted to it:** 100 is a
      typical native speaker talking as people talk, and what 100 is, what the colours are and
      what ten points are worth do not change with an engine, its version or the language.
      Until now a number was the engine's own, where a native reads at 90 and talks at 83,
      which people took for a poor mark. Each `Scoring` gets a fitting: its raw rating to the
      scale, by the same recorded speakers for every engine (natives and learners who
      talk, so that both the top and the slope agree), made again when an engine's version
      changes, with a test that holds the reference speakers to where they were. An engine
      that hears no accent (OpenPronounce gives no nativeness) is fitted with what it has, and
      a language with no reference speakers yet says so and keeps the nearest honest thing.
      For the first engine in English (2026-12-26): accuracy, less up to 15 points as the log
      odds of nativeness fall from 1 to -3 over stretches of six words and more, then 82 is
      100. In meetings, by the app's own path, natives of North America are at 96 to 100, the non-natives
      mostly at 84 to 95; the first person's days at 68 to 81. Green from 95, red under 78. A single
      word is too short to tell an accent by. It is the speaker it hears and not the
      recording: microphone, compression, noise and echo stay within 0.25. Days whose
      recordings are gone have no nativeness to be rated by.
- [ ] **One rule for speech and practice.** Since 0.3.0 practice is held to more than
      speech: its vowels are asked the engine's second question, its words of grammar count
      by that question (ARCHITECTURE.md, "The Practice page is spoken into"). The colours
      are one rule already. Two rules are for now: the maintainer wants one, for the night,
      practice and a single word's try alike, set for each engine, and does not mind that
      earlier numbers change. Wanted first: a way to hear an accent that is worth holding
      speech to (the item above), and how the vowels and the words of grammar fall in fast
      dictation, where a native speaker blurs them too, and in single words. Then: the
      second engine has no strictness and no second question, only a probability for each
      word and sound and what it heard in their place, so its bar is a number to measure;
      clips still kept are scored again; and days whose recordings are gone keep the old
      rule's numbers, so the history is marked, left or cleared where the rule changed.
- [ ] **The second engine and the ends of words.** It hears an s for the z at the end of
      "these" and "those" said by the Mac's voice, and a d for the t of "right": 19 of 24
      z's of the first person's clips were weak by it. Is a final z worth a habit of its
      own in the report, or is it the engine's?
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
      for many learners. Practice counts them where a sound came out as another (none of 440
      sounds in them was called so of five voices of English, 2026-12-25); for speech, count
      them too?
- [ ] **The vowels of speech have only the first question.** The second one failed on the
      Mac's own voice (it called a correct "ship" closer to another vowel), so it is asked
      of consonants only. With the engine's 1.6.0 and whole sentences it called 0 to 3% of
      native voices' vowels another in seven languages, and 29% of a Russian voice's in
      English (2026-12-25), and practice asks it. For speech too, when the engine changes
      next?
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
      it stays open (seen 12-07 and 12-08 with Safari). The menu says so; is that enough?
      With meetings recorded and headphones on, the tab no longer stops dictation.
- [ ] **Meetings on speakers.** Nothing is recorded, because the microphone hears the
      others. A desk with a display's loudspeakers and a close microphone is such a setup,
      and a common one. Two ways in: the system's echo canceller on our own stream, or
      keeping only the stretches where one voice is far above the rest. Either has to be
      shown to leave nobody else in a clip before it is allowed to record.
- [ ] **Speech heard over the speakers.** An agent or an assistant that talks back, on
      speakers, is in the microphone and is scored as the person's own. The way chosen:
      leave out what is heard while another app has sound going out and the sound is on
      speakers (skipping, not the echo canceller, which reshapes the voice that is scored).
      What it rests on is `kAudioProcessPropertyIsRunningOutput`, which needs no
      permission and says that a stream is open, not that it carries sound: five seconds
      of silence played read as playing, and with nothing playing no app had a stream open
      (`school-of-voice sound`). Not known yet: how often an app keeps a stream open while
      silent beside real dictation, which would lose speech without a word. The log has a
      line at each recording's start and end (`sound going out beside a recording`) to
      show it; to be read after some days of use, then built or dropped, and the line
      taken out either way.
- [ ] **Sound over Bluetooth is taken for a headset.** A Bluetooth loudspeaker has to be
      turned off by hand in Settings. The system knows the kind of each Bluetooth device,
      and asking it needs the Bluetooth permission.
- [ ] **A long recording is cut where it reaches five minutes,** in the middle of a word if
      it must be. Rare in dictation; in an hour's meeting it happens a dozen times. Cut at
      a pause.
- [ ] **A day with meetings is far more speech than a day of dictation.** How long the
      nightly run takes then, and whether the report's levels hold when most words come
      from conversation, is not known.
- [ ] A model-based speech detector behind `SpeechDetector`.

## 4. Settings and setup

- [ ] **More in the Settings window.** It has the microphone, retention, the time of the
      nightly run, the scoring engine, the Dock, meetings, whether the output in use is
      headphones, and the history. Still to come: the four lists of apps,
      every output a person has said something about (today only the one in use, while it
      is in use), the transcriber's model, the words to leave out.
- [ ] A shorter retention takes effect at the next purge, up to six hours later. Should it
      ask and purge at once?
- [ ] Launch at login.
- [ ] The first-launch window: what will be downloaded and how big it is, one click. Today
      the report window's Install button does it without showing progress in bytes.
- [ ] Downloads that resume, and "load from a folder" for a Mac that cannot reach Hugging
      Face. (Checksums are there: the lock file's for the packages, the engine's own for its
      model.)
- [ ] A way to remove the engines from the app (today: delete the `engines` folder, or
      `engines/openpronounce` for the second one alone).
- [ ] The install's progress in bytes, and a way to stop it. Today the Settings window and
      the report window name its steps.
- [ ] **The app icon's other appearances.** The icon is a layered Icon Composer document
      as well as an `.icns`. Looked at: the default and the dark icon, as Icon Composer's
      tool and the system draw them. Not checked: the clear and the tinted icons, the icon
      at the Dock's and the Finder's small sizes, and the `.icns` on a macOS before 26.

- [ ] **The engines' update, after a real update of the app.** Seen 2026-12-25 with a
      test build of 0.1.1 (`update-test`), a local disk image of 0.2.0 and a scratch
      folder holding 0.1.1's engines: one click on **Install and Relaunch**, the copy
      replaced itself, the window came back as 0.2.0 and Pronunciada 1.6.0 was in a
      quarter of a minute later, with nothing more asked. Not seen: the same between two
      notarized releases (0.1.1 to 0.2.0 will be the first), the foot of the sidebar
      while it goes on, an update with no network, the night's run bringing it in, and
      an update of the second engine.
- [ ] **A week scored by two versions of an engine.** After an engine's update the kept
      days hold the earlier version's numbers and new nights the later one's. From 1.3.0
      to 1.6.0 that is about a point of rating and two words in a hundred fewer called
      weak, on 6,631 words of real speech scored by both. Scoring the kept clips again
      took a minute and a half for a week; whether an update should do that, and what
      then becomes of the days and the history already written, is undecided.
- [ ] **The engine process could be kept off the network by the system.** Its offline
      switches are the libraries' own, and one library reported its use to Microsoft
      until it was told not to (found 2026-12-25). Scoring ran unchanged inside a sandbox
      profile that denies the network (`sandbox-exec`, which Apple calls deprecated).
      The install would stay outside it.

## 5. The report and practice

- [ ] **The apps a person is recorded in, shown and chosen.** The core has it: a role for
      each app, a person's choices before the built-in lists, and a note of each app that
      had the microphone and was not recorded. To build: an Apps pane in Settings that
      lists the apps on this Mac with their role, as System Settings lists apps under
      Privacy, with a way to add one; the Summary's Day saying which apps the speech came
      from and which had the microphone unrecorded, with the choice there (asking whether
      the person dictates in it or talks with others, which decides headphones only); and
      the setup before the first report naming an unrecorded app.
- [ ] **The languages other than English, with people who learn them.** Spanish, French,
      German, Italian, Portuguese and Russian were checked with the Mac's voices alone:
      clips are transcribed and scored, a native voice's sentences pass, and each has its
      own fluent and clean ratings from 40 single words. Nobody learning one has used it.
      To find out: whether the bars hold for a person's tries, and whether the lists of
      grammar words (`language.rs`) leave out the right ones.
- [ ] **A strong accent may be taken for another language.** The transcriber names the
      language of a clip, and a clip in a language not practised is dropped. German read
      by a French voice was heard as French. To measure with real speech: how often a
      learner's clip is taken for their first language, and whether to accept a clip when
      the practised language is the transcriber's second guess.
- [ ] **Two or three languages at once.** The storage, the nightly run and the engines'
      protocol take a list of languages and keep each apart. What is missing is the
      setting that holds more than one, and a way to choose which language a window shows.
- [ ] **Plain names for the sounds of each language**, as English has ("th as in think",
      and how it is made). Until then a sound of another language is its symbol.
- [ ] **A word as its language writes it.** Words are kept in lower case, which is wrong
      for a German noun, and a French word written onto its article ("l'heure") is kept
      with the article, apart from the same word without it.
- [ ] **Korean, Mandarin and Japanese.** The first engine scores all three. Korean was
      left out because the engine rejected 16 of 40 single words by the Mac's Korean voice
      at their first consonant, and its words change their endings, so one word would be
      many rows. Mandarin and Japanese need packages the lock does not have (Japanese
      about 300 MB), and a way to count words that are not set apart by spaces.

- [ ] Leave a word out from its page ("not a mistake", "never show this word").
- [ ] A word typed into the search field that was never said has no page. It could have
      one (Hear It, Practice, a bookmark), which would make any word practisable.
- [ ] Search looks in the words of one engine and in the transcripts. It does not search
      the history, so a word practised three weeks ago and not said since is not found.
- [ ] The history has no way to drop one word ("never follow this one") short of the
      leave-out list, which hides it without removing its rows.
- [ ] The history's copy with a signed build: an iCloud container of the app's own
      (CloudKit or its key-value store) in place of a file in the person's Drive. It needs
      a Developer ID and a provisioning profile. Then also: two Macs on one day added up,
      which needs each Mac to say which rows are its own.
- [ ] **The Practice page with a person's own voice.** Its path was run on a file (a voice
      of the Mac, which pauses a fifth of a second everywhere, so its stretches ended on
      the long-stretch rule): 34 s of reading came back as two stretches, rated, three
      words underlined. Seen 2026-12-20 with the open microphone and that voice from the
      speakers: lines, the rating and the chart came while it listened. Not seen: whether
      0.7 s is the pause of a person's sentences, and how long after a sentence its line
      appears. The microphone hears the room: with others talking nearby, their words are
      written down and rated as the reader's.
- [ ] A weak word of a line of practice has no way to its page from the keyboard alone:
      a click opens it, and VoiceOver has an action for it, but Full Keyboard Access
      reaches it only by typing the word into the search. Not seen with VoiceOver on: the
      action in its menu.
- [ ] The bars of the Practice page's chart are a minute each. Whether a bar for each
      stretch, some ten seconds, reads better while speaking is to be judged in use: a
      session of 80 s showed one bar until its last stretch.
- [ ] **Reading a text on the Practice page: what is not seen yet.** Built 2026-12-25:
      the page has a list of texts, sets the one chosen, and the engine follows the
      reading a sentence at a time (ARCHITECTURE.md). Seen: recordings of the Mac's voice
      put through it as if read (`school-of-voice read`), a wrong text (nothing kept), a
      reading that runs on, and a live reading through the loopback device from the
      microphone to the kept clips. A person read with the first build of it
      (2026-12-25): at two words a second and without pauses between sentences, the
      page was a second or two behind at each sentence, which is why it now moves on
      before it scores, sets the text still and ends a sentence at a shorter pause. Not
      seen since: whether that is enough for a reader (the log now says what ended each
      sentence), a person's own pauses against the ones that end a sentence (0.35 s,
      1.5 s, the longest), and how the grey and the ink read at arm's length.
      - The rating beside the microphone, set again as each sentence is rated, the rating
        after each sentence read, and the bar in the margin beside the sentence to read
        (2026-12-25) are seen in pictures of the page and in what VoiceOver is given,
        not yet in a live reading: whether the bar is mark enough at the first sentence,
        and whether it moving on half a second behind a reader who does not pause reads
        as lag. In a text longer than the
        window the rating goes out of sight with the microphone as the page follows the
        reader: to be decided with a reader whether it should stay in view, and how. Only a
        weak word has a line, red or orange by how far off it was; a line under every
        word was not built, since an underline here means a weak word that opens its page.
      - A word of a read sentence that the engine did not hear at all (skipped, or
        swallowed) is no evidence of how it is said and is not underlined, and the
        sentence is set in full ink when it is over, so nothing says that the word was
        missed. Five of some five hundred read words on 2026-12-25 were so. Leaving such
        a word grey would say it in the way the page already has.
      - The readings of the six languages other than English were written by the same
        hand and have not been read by anyone fluent in them (their tongue twisters are
        the languages' own). Each of the ninety readings was put through the engine as
        read by a voice of the Mac in its language (2026-12-25): eighty-five were
        followed to the end, all forty-eight of English among them. The five that were
        not are in German, Portuguese (two), Russian and Spanish, where the engine called
        the voice's recording too noisy to judge, or told too few of a sentence's words,
        and a recording cannot read a sentence again. To be
        checked with people: a fluent reader's eye on the texts, and whether those five
        are followed when a person reads them.
      - A reader who wants a sentence again, or to begin further on, has no way to say
        so: the sentence to read is the next one, and one is passed over only after it
        was missed twice. A click on a sentence could make it the one to read.
      - The rating of a sentence is of all that was heard until it ended, which is a
        second or so of the next sentence when the reader does not pause. Whether that
        moves it is not measured.
      - The text is the window's, and gone when it closes: a pasted text is not kept.
        Whether it should be, and for how long, is a question of the retention.
      - Left for later: a model on the Mac writing the text, which would take the
        copying and pasting away.
      - Left out of the classics because they are somebody's text, or may be: the
        Rainbow Passage, "Please call Stella", "Comma Gets a Cure", the Harvard
        sentences, and the line about the rain in Spain.
      - Not chosen as sources: sentences of others' collections (Common Voice is CC0,
        but unconnected sentences read worse than a passage), Wikipedia (its licence
        asks for a credit with every text, and fetching it would be a connection), old
        books (free, and not how anyone speaks now).
- [ ] The same feedback while speaking elsewhere: something in the menu bar that follows
      the last words said in a dictation or a meeting. The machinery is the Practice
      page's (a stretch is scored in a fifth of its length once the engines are loaded,
      so a dictation could be rated about two seconds after it ends). It would undo two
      things decided below (no menu bar change, nothing in real time), so it is a setting
      that is off, and not a blinking light or a colour alone. To be decided after the
      Practice page has been used: whether a signal two seconds late feels live.
- [ ] Practice of a sound: the person's own words with it, one after another.
- [ ] A better voice for Hear It when the Mac has only the compact ones: Kokoro or Piper,
      downloaded like the engines. The engine can check the voice the way it checks a
      learner; a model that scores low on the word should not be played.
- [ ] A notice in the menu when a new report is ready (not a notification: nothing may
      interrupt).

## 6. Release

- [ ] Third-party notices for what the binary is built from (the Rust crates, libopus
      among them), inside the bundle: their licences ask for the notice wherever the
      binary goes.
- [ ] The DMG tried on a Mac that never had the app: Gatekeeper, the microphone question,
      and **Install** on a Mac with nothing on it.
- [ ] `master` as the repository's default branch, with pull requests opened against it
      moved to `dev`, and contributing and security notes: the maintainer's call.
- [ ] **The update, end to end, between two notarized releases.** Run once with a build
      of `--features update-test`, a local disk image of a higher version and a scratch
      data folder (2026-12-25: the check, the download's stand-in, the proof, the swap
      and the window back all went). Still to be seen for real: 0.1.1 taking 0.2.0 from
      GitHub.
- [ ] Stage Manager on the crate too, as a change of its own with its own update test.
- [ ] The Homebrew cask, in the tap.
- [ ] A background for the DMG's window that says what the app will ask for.

## 7. Later

- [ ] Both engines on one try in practice, side by side, in place of changing the setting
      between tries.
- [ ] Tips from a local model through Ollama.
- [ ] The engine's C++ core in place of Python, once it turns text into sounds as well
      (today that part is Python only).

## Decided

- **A history of words is kept, as little of it as shows progress.** A list of the words
  someone says is content, not an anonymous number, so for a while nothing that named a
  word outlived the week. Progress over weeks cannot be shown from a week. What is kept
  now: only words that gave trouble, were practised or were bookmarked; a day and numbers,
  never audio, a sentence, an app or a time; a setting that turns it off; a button that
  clears it.
- **A week by default, three at most.** The retention was seven days and no more. A person
  who wants to look further back can choose two or three weeks; the report's evidence stays
  the week up to the day, so the levels mean what they meant.
- **Nothing reminds, and nothing counts practice.** There is no goal of words to practise
  and no run of days: speech is the measure, and practice is marked where it was done. No
  notification, no badge, no menu bar change: the day is not interrupted.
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
