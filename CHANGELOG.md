# Changelog

What changed, for someone who uses the app. Newest first.

## Unreleased

## 0.0.1 — 2026-12-09

The first release: a menu bar app for Macs with Apple silicon and macOS 14.2 or later,
signed and notarized. It never interrupts: nothing is shown, played or asked while you
work.

- **Recording alongside dictation.** While a code editor, a terminal, Claude or a dictation
  tool has the microphone, School of Voice records too, and stops when the tool does.
  Silence is cut, a recording with no speech in it is not kept, and a clip stays on the Mac
  as an Opus file. A long recording is cut into clips at a pause, not in the middle of a
  word. The app never opens the microphone by itself, except for a practice try.
- **Never the other side of a call.** Nothing is recorded while a call app it knows or a browser has
  the microphone, and dictation typed into one is not kept. Looking at a chat during a
  meeting does not end the meeting's recording. **Record my side of meetings** (on unless turned off)
  records your own microphone in a meeting in a browser, Zoom, Teams, Webex or Slack, and
  only while the sound is on headphones. Private calls (FaceTime, WhatsApp, Signal and the
  like) are never recorded.
- **Scoring at night.** At the hour you set (02:00 at first), or when the Mac next wakes,
  each clip is transcribed on the Mac (Whisper) and each word is scored by one of two
  engines to choose between, Pronunciada and OpenPronounce. A run that starts as the Mac
  wakes waits while you are being recorded, and goes on between your dictations; the two
  engines' models are never in memory together. The engines are downloaded when
  you press **Install**: Whisper, which writes down what you said (1.5 GB), and
  Pronunciada, which scores it (0.4 GB); OpenPronounce is 2.3 GB more. A Whisper model that
  another program already downloaded in the same form is used, and not downloaded again.
  The install needs uv on the Mac. Each number is kept with the engine that gave it: after a change of engine
  the report goes on showing the other one's, under its name, until the new one has its
  own.
- **Seven languages, one at a time.** Settings has the language you practise: English,
  Spanish, French, German, Italian, Portuguese or Russian. Speech in any other language is
  recognised as such and left out, not written down and not scored. Each language has its
  own history, bookmarks and best tries, so choosing another one and coming back loses
  nothing. The Mac's voice models a word in its language, and a practice try is judged on
  that language's own scale. English has both engines and plain names for its sounds; the
  other languages are scored by Pronunciada, and their sounds are shown by their symbols.
- **The report**, a window in the manner of the Dictionary app. Its sidebar has three rows
  that stay in sight (**Summary**, **Bookmarks** and the day) over a list that scrolls,
  which is that day's: the day's weak words, the ones weak most often first, each with how often it came out right
  that week and a dot if you practised it, then the sounds that are habits. A button at its foot scores the clips that
  wait, without waiting for the night. The window opens on the day's page. A word's page marks the sound to work on and has,
  beside the word, what there is to hear of it, as two small buttons: the loudspeaker is the
  Mac's voice, the speaking figure the word out of your own clip.
- **A day's page** is laid out as the Summary is, for one day: the day's score with its
  chart by the hour, and arrows to the day before and the day after. Then the words that
  came out weak on it, each on the Summary's own row: the same words in the same order
  as in the sidebar, with the same number, counted over the week up to the day. Under
  them are the apps the day's speech came from, each with its icon, how long you spoke
  in it and in how many clips; the Summary has the same for its week, month or year, as
  far back as the recordings are kept. Last, the apps that had the microphone and were
  not recorded, each with **Record…** and **Never**.
- **Before the first report**, the window says what has to be in place for one, a line
  each with whether it is and the control that puts it right: the language you practise,
  the microphone, the engines, opening at login, and a first recording, which can be
  scored at once without waiting for the night. Until the microphone is allowed and the
  engines are installed, the window opens with this by itself each time the app starts;
  after that a start shows the menu bar item only. The sidebar has its three rows from the first day, and a place
  with nothing in it yet says so in the middle of the page. After choosing another
  language, the page says that the history of the one before is kept.
- **Practice.** Under **Say it** a word's page lists what you can say: the word alone,
  then each sentence you said it in, each with a microphone before it and, at its end, the
  same loudspeaker and speaking figure as beside the word: the Mac's voice saying the line, and
  the line as you said it. A try at the word is rated
  out of 100 on the spot, as clean, close or not yet, with the sounds it came out weak in
  and how each is made. A try at a sentence says how the word came out in it this time,
  against how it came out in your speech, and marks the other words that came out weak.
  A result opens under its own line, **Hear That Try** plays it back, and the best try of
  the word still kept can be heard beside the word. Whatever is sounding is stopped
  by the button that started it. Practice is never counted in your
  speech.
- **Search** among the words scored and in what was written down of your speech, **back
  and forward** along the pages visited, and **smaller and larger text**. A sentence that
  was found is shown with what you looked for heavier in it, between the sentence before
  it and the one after, which stand back in grey.
- **A sound's page** says how the sound is made and lists your words with it, each of
  which opens its page.
- **Bookmarks**, a page of the words to keep an eye on: a glossary under their first
  letters, each word with how often it came out right in your speech, or one list by that
  number, lowest or highest first.
- **The day's score.** Everything dictated on a day is rated as one number out of 100, on
  the scale of a practice try. **Summary** opens with it as a chart by the week, the month
  or the year, its bars coloured from red to green, and by the hours of one day; a click on a bar
  opens the stretch it stands for, a month of the year down to a day of the week. A
  stretch is counted back from the newest day that has a score and is not cut by the
  calendar: the week is the last seven days on a Monday too, and the month and the year
  are as whole on their first days. The
  number is kept for as long as the history is, so the chart shows whether your speech is
  getting better over months; the hours of a day go with its recordings.
- **Progress over weeks.** A history of each word that gave trouble, was practised or is
  bookmarked: numbers only, no recording and no sentence. Under its chart, **Summary** lists the
  words you said in the same stretch, the ones weak most often first: each with an arrow
  from how often it came out right in the stretch before to how often in this one, and a
  dot if you practised it. A click anywhere on a word's row opens its page, and Back
  returns to the list where you left it. A word's page opens with a chart of the last 30 days: a bar for
  how often the word came out right in each day's speech, with the count over each bar
  while there are few enough ("0 of 7", "1 of 1"), and a dot under the days you practised
  it. Speech is the measure throughout; practice is rated where you make a try
  and is not counted, as a goal or otherwise. The history can be
  turned off and cleared, and a copy can be kept in your own iCloud Drive if you turn that
  on.
- **The menu bar item** is the ring of the app icon's θ, and shows by what is inside it
  whether the app is waiting, recording, paused, or kept from recording by a call. Its menu
  says the same in words, and has the pauses (which Settings can take out), **Open School
  of Voice**, **Settings…**, **Check for Updates…** and **About School of Voice**. **Show in the Dock** adds a Dock
  icon and the app's menus.
- **Updates.** When you open the window the app asks GitHub whether a newer version is
  out, at most once a day and with nothing about you in the request; **Check for updates**
  in Settings turns that off, and **Check for Updates…** in the menu asks at once. A newer
  version is offered in a sheet on the window, with **Install and Relaunch**, **Later**
  and **Skip This Version**; installing downloads it, checks that it is signed by the same
  developer and notarized, and puts it in, and the old version is put back if anything
  fails. It is never installed without the click, and waits for a recording to end.
- **Settings**, a window of four panes: how long recordings are kept, when the day's
  speech is scored, in which language and by which engine, and whether the app opens at
  login; the microphone and meetings; the apps; the history and its copy.
- **The apps you are recorded in**, listed as System Settings lists apps under Privacy:
  the ones on this Mac, each with its icon, a line on how it is recorded (while it has the
  microphone, as your side of meetings on headphones, or never) and a switch. An app the
  list does not know is recorded while it is in front and has the microphone, and is then
  listed turned on, to be turned off there; one that had the microphone behind other apps
  is not recorded, and is listed with how often. Turning on an app
  the list does not know asks whether you dictate in it or talk with other people, and in
  the second case only your own voice is recorded, on headphones. **Add App…** takes any
  app on the Mac, and stays in sight under the list however long that is. What Settings
  asks is asked in a sheet on its window.
- **A week, three at most.** Clips, transcripts, scores and the recordings of best tries
  are deleted after 7 days; Settings can shorten that, or lengthen it to two or three
  weeks. The data folder is kept out of backups.
- **No recording leaves the Mac.** The app goes online only to download the engines, when
  asked, and to ask GitHub whether a newer version is out. The one thing that can leave is the copy of the
  history, numbers and words, and only into your own iCloud Drive.
- **Keyboard and VoiceOver.** The report window's commands are in the menus (⌘F to search,
  ⌘[ and ⌘] back and forward, ⌥⌘[ and ⌥⌘] the earlier and the later day,
  ⌘E Hear It, ⌘R Practice, ⌘D the bookmark, ⌘+ and ⌘- the size of the text).
  Buttons, charts and the numbers of the Summary have names for VoiceOver, and the result
  of a practice try is spoken. The windows follow light and dark, Increase Contrast and
  Reduce Motion. [Accessibility](.github/ACCESSIBILITY.md) says what does not work yet.
