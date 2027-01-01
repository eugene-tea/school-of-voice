# School of Voice: the guide

What the app does and how to use it, from the install to the Settings. The
[README](../README.md) is the short version; [how it is built](ARCHITECTURE.md) is for
someone changing the code.

## Install

Download [School-of-Voice.dmg](https://github.com/eugene-tea/school-of-voice/releases/latest/download/School-of-Voice.dmg),
open it and drag the app into Applications. It is signed and notarized. It needs a Mac with
Apple silicon and macOS 14.2 or later.

The transcriber and the scoring engine are a separate download of about 1.9 GB, started
with **Install** in the app. Whisper's model is 1.5 GB of that, and is not downloaded again
when another program has put the same model on the Mac already: the app says so before you
install. Nothing has to be on the Mac beforehand: the install first downloads
[uv](https://docs.astral.sh/uv/), the tool that fetches the rest, and keeps it with the
engines.

When you open the window, the app asks GitHub whether a newer version is out, at most once
a day. The request says nothing about you or your Mac, and **Check for updates** in
Settings turns it off. A newer version is offered in a sheet on that window, with **Install
and Relaunch**, **Later** and **Skip This Version**: the first downloads it from GitHub, checks that it is signed by the same
developer and notarized by Apple, and puts it in place of the old one, which is put back if
anything fails. Nothing is installed without that click, and a version that is ready
while you are being recorded waits for the recording to end. A version may come with a
newer scoring engine. The same click covers it: when the new version starts it brings the
engine up to date by itself, in place of the one before, a download of some hundred megabytes that the foot of the
window names while it goes on. Whisper's model is not downloaded again. If the Mac is
offline then, the night's run tries once more, and **Update** at the foot of the window
and in Settings does it at any time; until it is in, recordings wait to be scored. Every version is also on the
[releases page](https://github.com/eugene-tea/school-of-voice/releases).

## The report

**Open School of Voice** in the menu (or opening the app again) shows the report in the manner
of the Dictionary app: a sidebar of words, and a word's page beside it set like a dictionary entry.

The sidebar starts with three rows that stay in sight while the list under them scrolls:
**Summary** (where you stand, by the day, the week, the month or the year),
**Practice** and **Bookmarks**. Under them are the **words to work on**, twenty at most, and the **sounds**
that are habits. Both are of the seven days up to the newest day scored, whatever stretch
the Summary is on, and each heading says what its numbers are (**Right this week**). Beside
each word and each sound is how often it came out right in those days, and under the pointer, whether you
practised the word in them. While recordings wait to be scored, the foot of the sidebar counts
them (**12 recordings**) beside **Score Now**, which scores them without waiting for
the night. If the Mac was off at that hour they wait for the next night: nothing is scored while you are
starting your day, unless you ask.

The window opens on the Summary, on what has come since you last looked: the day if that
was today or yesterday, the week after up to a week away, then the month, then the year.
Its **Day** shows one day: the score by the hour, once two hours have words enough for one, and the words that came out weak on that
day, each with how often it came out right that day (**0 of 2**). Under the words, whatever the stretch, is where
you spoke: the apps, each with how long, and under them the ones that had the microphone
and were not recorded, each with **Set Up…**, which asks what you use it for: dictation,
meetings, or never record it. The apps go as far back as the
recordings are kept: which app you spoke in is not kept longer than they are.

The toolbar has **back and forward** along the pages you visited and **search**: type a
word or a phrase to find it among the words scored and in what was written down of your
speech, as far back as recordings are kept. A word that is found has a page like any
other, with every time you said it. A sentence that is found is listed from the words
around what you typed, with where and when you said it under it, and its page plays it,
with the ones around it.

A day of dictation is thousands of words, and any scoring engine marks some of a fluent
speaker's words down by chance, so a word said often collects weak marks by being said. The
list is short and chosen by evidence: the words that came out weak more often than your
words usually do, over the last seven days. Of those, the one that came out right least
often is first. A word weak a single time is as likely the engine's doubt as yours.

A word's page says how often the word came out right, and under that has everything that can
be done with it, by name: **Record** takes a try of the word, **Mac's Voice** says it, and
**In Your Speech** plays it as you said it (cut out of your own recording), to hear one against
the other. **Best Try** is there once you have made one, while it is kept. While a try is being recorded, five
marks beside **Listening** show how well the microphone hears you.

A try is judged on the spot: **Right**, **Almost** or **Not yet**, with
the sound that was off (**Almost: the th was weak**). It has no number, because a word by itself is
too short for one ([What a score means](#what-a-score-means)). **This Try**, beside it, plays it back. While a
microphone is open nothing else can be played, since the microphone would hear it. The sound that was off need not be the one your
speech went wrong in: then how to make it is under the line.

Then come **The Sound to Work On**, with how it is made and, when that sound is a habit of
yours, a way to its page; and the **Sentences** you said the word in, the ones it was weak in first and
then the newest, a line said twice in the same words once, each with the app, the day and the time. The word is underlined in the ones it was weak in, and says under the pointer which of its sounds was off. The
microphone before a sentence takes a try of it, which says in one line whether the word came out right
in it this time, which sound was off if it did not, and which other words came out weak (**Right this time, but wait was weak**; **Still weak: r as in red**). Those say the
same under the pointer, and a click opens their pages. Three sentences show, and a button
under them has the others. Of a long stretch only
the sentence around the word is asked for, fifteen words at the most; the rest stands
beside it in grey. After the sentence are the loudspeaker, where the Mac's voice says it,
and the speaking figure, which plays it as you said it. The same two symbols stand wherever
there is something to hear, and while either sounds the button is a stop.

**Practice These Sentences**, at the end of the line over them, goes to Practice with the same sentences to read
aloud, in the same order, with the word in bold. There you get a score out of 100, since
sentences are long enough to hear how you speak. It is there while they have six words or more
between them.

Tries are practice. A word said on purpose is easier than the same word in the middle of a
conversation, so none counts in your speech: a day you tried the word on, or read its sentences, gets the small outline microphone of
**Practice** in the chart, in the row called **Practiced**, and that is all.

The chart, **Times You Said It**, is last on the page and goes back 30 days. Each time you said
the word is a strip over its day: green where it came out right, and a red outline where
it did not. Where you said it more than 21 times in a day, the strips are the day's share of right and wrong, and
each day has its number of times over it. A day under the pointer says its numbers.

A sound's page has the same: how often it came out right, how it is made, and your words
with it, the one that comes out right least often first. **Practice This Sound**
opens a text on the Practice page that leans on it, where there is one.

**Practice** is a page to speak into, in one of three ways: **Speak Freely**, **Readings**
and **Your Text**. Under the bar that chooses between them is the microphone, with what to
do beside it and, once something is rated, the rating of the session at the end of the row.
While the microphone is open five marks beside it show how well it hears you, as the Mac's Sound settings
do: three or four for an everyday voice, one when you are too quiet. If it has heard nothing after a few seconds, the page says so.
The choices that wait for it to close are out of sight. The page opens on the way and the reading you
last used.

With **Speak Freely**, press the microphone and read aloud from a book of your own, or
just talk, for as long as you like; press it again to stop. What you say is written down
and scored while you go on: each stretch appears a moment after the pause that ends it,
the newest first, with the words that came out weak underlined. The line says how far off a word was: solid
and red, a listener would not have taken it for the word; dotted and orange, the word came
across, but not as a native speaker says it. At the end of each line are the loudspeaker, where the Mac's voice says it, and the
speaking figure, which plays it as you said it. An underlined word says under the pointer which of its sounds was off ("r as in red"), two at the most.
A click on it opens that word's page, with every time it is
still kept, the sound that went wrong and a microphone to try it again; Back, or a click
on Practice in the sidebar, returns to the page.

Under **Recent** is what you practiced, the newest first, with a row for each reading or talk: the
reading's name, or the first words of what you said, when it was, how many words came out weak, and its
rating. A click on a row opens it in place, in the order you said it, and closes it again. The same text
read again is a new row, so you see whether it went better.

With **Readings** or **Your Text**, a text is set on the page, whole, and stays where it is
while you read. Press the microphone and read: from that moment a bar in the
margin marks the sentence to read, before you have said a word of it, and it moves on
with you, and what is still to come turns grey. Each word turns to full ink
about half a second after you have said it well, so you see how you are doing while you
still speak, and you can read straight on from one sentence to the next: the page is
on the next sentence as soon as the last word of one is said, or a short pause follows
it. A word that stays grey has no verdict yet: when its sentence is over, the words that
did not come out well are underlined, and the sentence has its own rating beside it, in one column with the others,
with a dot of the colour that number has on a chart. The rating beside the microphone
changes as each sentence is rated. If you say something else, or the recording cannot be judged
(too much noise, too quiet), nothing is kept, the line beside the microphone says so,
and the sentence waits to be read again; if that happens twice it is skipped, and says so. The
microphone closes by itself after the last sentence. Then each sentence can be heard, and
its weak words say what was off in them under the pointer and open their pages where they stand; how many words came out weak is beside the
microphone, and pressing it again reads the text from the start.

**Readings** are the texts that come with the app, in a list over the text, in four
kinds, and over them **Bookmarked Words**, made of your own sentences, while there are any with the words you
bookmarked. **Short Sentences**, eight to a reading, each reading leaning on sounds that
learners of the language find hard (in English: th, w and v, r and l, long and short
vowels, s and sh, the ends of words, word stress, numbers, words that run together, and
more). **Classics**: what a language has handed down for practice, which in English is
the quick brown fox and other pangrams, tongue twisters grouped by sound, and the fable
of the North Wind and the Sun, retold; each other language has its own tongue twisters.
**Everyday**, a paragraph as people talk at work (a standup, a review, asking for help,
saying no, a call with a customer). **Dense**, long words, clusters of consonants and
numbers. English has forty-eight readings, the other languages seven each. All but the
classics were written for the app; the classics are old enough to be nobody's, and the
passages that are somebody's own text are not among them.

**Your Text** is for a text of your own. Type it into the box, or paste it there as you
paste anywhere (⌘V), and press the microphone: the text takes the place of the box, cut into
its sentences, and **Edit Text** brings the box back. A long text is read from its beginning,
which the page says.
**Get a Text from an AI Assistant**, under the box, opens on a request for a text to read. It names
the language, the words your week came out weak on and the sounds you are working on, and you see
all of it before **Copy** puts it on the clipboard. Paste it into any assistant, and what it writes into the box. The app
sends nothing; you carry both. A text of your own lasts as long as the window is
open.

You are held to what a native speaker manages doing the same. When you read a text, or try a
word or a sentence, vowels are checked too for having come out as another sound, and the small
words ("the", "this") count where one of their sounds was another. When you talk, in your day or with
**Speak Freely**, they are not: native speakers blur them as well. The lines are about the
sounds of words; the melody and the rhythm of an accent are in the score alone.

Beside the microphone is the rating of the **session**, out of 100: what you said since you last
pressed the microphone, set large so that you can read it at a glance from a book. When
you press the microphone again it starts over.
Under **Today**, once the day's practice has taken more than a minute, is the average of the
whole day over a chart with a bar for each minute: a reading stands there beside the ones
before it. The chart holds the last hour of
practice at the most; a minute in which nothing was said has no bar, and each bar has its
time under it. The number under the pointer says how many words came out weak and what your
speech this week is rated, to hold it against. Most people
read aloud more carefully than they talk in the middle of work, so expect the reading to
rate higher: the gap is what attention does. The words on the page are the ones the
transcriber heard, so a word said badly enough to be heard as another shows as that other
word.

The lines are a log of your practice: they stay as long as your recordings do, twenty
listed at first and more with **Show More**. What you say there is kept with your
recordings, and a search finds it. It counts for nothing in
your speech: not in the Summary, the words to work on, the charts or the history. The
microphone closes when you leave the page.

The bookmark beside a word's name puts the word on the **Bookmarks** page: a list of
the words you are keeping an eye on, from A to Z or the weakest first, each with its sounds, the
one to work on marked, how often it came out right this week, and a block for each time you said
it, the oldest first, green where it came out right and outlined in red where it did not. At the row's
end is how that is against the week before, where the window has the room. The number is the one
the sidebar has for it. **Practice These Words** goes to Practice with a reading made of your own
sentences, one for each word, the weakest words first; it is made of the recordings still kept,
and a sentence is gone from it when its recording goes. From twenty-five words on
they are under their first letters. A click on a word opens its page. A bookmarked word is followed in
your history from then on, whether or not it gives trouble.

## Progress

Getting a word right takes weeks, and a recording is deleted after one. So the app keeps
numbers: for each word that gave trouble or that you practised, the day, how often you said
it and how often it came out weak, and whether you practised it that day (the tries and
their ratings). A word that gives trouble for the first time, or that you practise or
bookmark, is counted from the days still kept, the times it came out right before
included. No recording and no sentence is part of it.

**Summary**, at the top of the report's sidebar, shows where you stand:

- **Your speech**, the chart the page opens with: how everything you dictated on a day was
  said, as one [score](#what-a-score-means), where 100 is a native speaker. It can be looked at by
  the **day**, the **week**, the **month** or the **year**, and opens on the one that holds
  what has come since you last looked. A week, a month and a year have a bar for each day
  or month, green from 95, orange
  from 78 and red under that, as a score is wherever the app shows one. The line at the top of the chart is a
  native speaker. Over the chart is the average of the stretch and how that stands against the stretch before. Fewer than fifty words say
  little of how you speak: they have no bar, and their count in its place (**21 words**). Each is counted back from the newest day that has a score, and is not
  cut by the calendar: the last seven days, the last month, the last twelve months, so
  that a week is a whole week on a Monday too. The arrows go a whole stretch back and
  forward, and **Latest** goes to the newest day that has a score, from wherever you are
  (not to today, which is scored tonight); it is grey while you are there, and so is the arrow
  where nothing later is scored. **Day** shows one day by the hour, to see whether the morning goes
  better than the evening. A click on a bar goes into it: a month of the year, the week up
  to a day of the month, a day of the week. The day's number is kept until you clear the history, so the
  chart goes back as far as you have used the app, and so are its hours.
- **What Changed**, for the same stretch as the chart: the words that moved furthest since
  the stretch before, each with where it stands, each time you said it, and what it is up or down from. **Show More** goes on to every other word of your history that you
  said in the stretch, the one that came out right least often first. A word said fewer than
  three times on either side has nothing to compare and has its number alone. A click on a
  word's row opens the word's page. On **Day** the words are the ones that came out weak on
  that day. Practice has no number here: a word said well for the microphone is not yet a word
  said well.

Two things are kept and never mixed. Speech is what the nightly run found: the same words,
looked for again in what you really said. Practice is a try you made on purpose, rated on
the spot. Only speech is charted and ranked; of practice the pages show the days you did
it, since a word said well for the microphone is not yet a word said well.

Nothing reminds you of any of it. The count is there when you open the report.

The history stays until you clear it (Settings, Storage, **Clear…**), and you can turn it off. What was cleared stays cleared: what you said until then does not come back from the
recordings still kept or from a copy, and the history begins again with what you say next. Another Mac that keeps the copy
clears its own.

**Keep a copy in iCloud Drive** puts your history and your scores into the folder `School of Voice` there, so that they outlive the Mac. It is off until you
turn it on. **With more than one Mac**, turn it on on each: every Mac has a file of its own in that folder, and what you see on any of them is all of them
together. A day at the office and an evening at home are one day, with the hours of both in its chart; a word said five times on one and
twice on the other was said seven times. Bookmarks are the same on all. A new Mac has everything from the first day, and one you no longer use stays in the sum.
What stays with the Mac it was made on are the recordings, the sentences, the settings and which words are in **Words to work on**: those are the ones you said on that Mac.
The Macs hear of each other when the app starts, after the night's scoring and when you open the window, as soon as iCloud Drive has brought the files. Each needs version 0.5.0 or later.

## The engines

Transcribing is done by Whisper (through faster-whisper, MIT), and scoring by
**[Pronunciada](https://github.com/moglearn/Pronunciada)** (its code Apache-2.0; its speech
models, Ciada, Apache-2.0, and an addition to it made from ZIPA by Zhu et al., CC BY 4.0). It judges whether a listener would take each word and each
sound, and whether a consonant came out as itself or as its nearest twin ("sink" for
"think"). Every number is kept with the name
of the engine that gave it.

Another engine can take its place. For English there is [OpenPronounce](https://github.com/OpenPronounce/OpenPronounce)
(AGPL-3.0 or later), which names the sound it heard in place of one it would not accept. It does not hear
an accent and does not score a text while it is read, so Settings do not offer it. With the app
closed, `school-of-voice engines use openpronounce` (the program is inside the app, under
`Contents/MacOS`) chooses it; Settings then have the choice, and the button that installs it, a
download of 2.3 GB. It is never part of the app or shipped with it, and runs on your Mac as a program of its own.

### Languages

One language is practised at a time, chosen in Settings: English, Spanish, French, German,
Italian, Portuguese or Russian. The transcriber recognises the language of every clip, and
speech in any other language than the one chosen is left out: it is not written down and
not scored. Each language keeps a history of its own, so going from one to another and
back loses nothing.

English is where the app is furthest: each of its sounds has a plain name and a note on how
it is made ("th as in think"). The sounds of the other languages are shown by their
phonetic symbols. They were
checked with the Mac's own voices and not yet with people learning them.

Neither is part of the app. **Install**, in Settings or at the foot of the report's
sidebar, puts the transcriber and Pronunciada, with a Python of their own, into the data
folder from a lock file that pins the version and checksum of every package: Whisper's
model is 1.5 GB, Pronunciada with its Python 0.4 GB. If another program on the Mac has
already downloaded the same Whisper model in the form this transcriber reads, the install
starts from a copy of it and downloads only what is missing.
Everything runs on the Mac. Deleting the `engines` folder in the data
folder removes all of it.

### What a score means

A score is out of 100, and **100 is a typical native speaker** doing what you did: talking, when
it is of your day, or reading, when it is of a text. An accent takes from it. So a score says how
near you are, and as you get nearer it goes up.

The scale is the app's own. It was set with recordings of 25 Americans and Canadians talking in
meetings, nine of ten of whom are at 95 or more, and stays where it is when the scoring engine
gets a new version. People with another first language, in the same meetings, were mostly between 84
and 95. In the other languages it was set with the Mac's own voices, and is less sure.

Under it are two things the engine says of a recording: how accurately the words were said, and
how much it sounds like a native speaker's. The second takes up to fifteen points off the
first. It is told from six words up, so a try at a single word has no score: without the accent, native
speakers and learners get the same there (96 and 95, in a test with 190 people).

What the lists count is something else, **a verdict** on each word: would a listener have taken it? An
accent that listeners follow passes it. A word is right or weak by its verdict, and the score is of how
you sound.

## What is recorded, and what is not

- **Only while another app is using the microphone.** School of Voice never opens the
  microphone by itself. It records alongside a dictation tool and stops when the tool does.
  The exceptions are the microphones you press: the one that takes a practice try, and
  the one of the Practice page, which stays open until you press it again or leave the page.
  A call that begins closes it too, and so do a pause and five minutes with nothing said. While it is open the menu says **Recording your practice**.
- **For apps on its list:** code editors, terminals, coding agents (Claude, ChatGPT, Codex and others), and dictation that types
  into any app (the system's, and tools like it). **An app it does not know** may be one you
  dictate in or one you are called in. Until you say which, it is recorded only while it is in
  front and your sound is on headphones, where nobody but you is heard. On speakers it is not recorded,
  and it is listed under **New Apps** in Settings and on the Summary's **Day**, to be set up. An app that holds the
  microphone in the background is not recorded.
- **Never the other side of a call.** While FaceTime, Zoom, Teams, Slack, Discord or
  another call app it knows has the microphone (Telegram, WhatsApp, Signal, Viber, WeChat, LINE among them), nothing is recorded. Nor is dictation typed into
  one of them, or anything while one is in front and the microphone is held by a process
  the app cannot name. Browsers count as call apps, since a meeting in a browser looks
  like any other tab.
- **Your own side of meetings.** Meetings are where most people speak most, so **Record
  my side of meetings** is on from the first day, the window says so before the first
  report, and Settings turns it off. A meeting in a browser, Zoom, Teams, Webex or Slack
  is recorded from your microphone, and only while the sound is on headphones: the meeting's own
  sound, where you have chosen another output in it than the Mac's. On speakers
  the microphone would hear the others, so nothing is recorded and the menu says why. A
  Bluetooth output is taken for a headset, and the Mac's own speakers for speakers; for
  anything else (a USB headset, headphones on a cable) the output's row in Settings has a
  choice of **Headphones** and **Speakers**, since the Mac cannot tell those apart. Private
  calls (FaceTime, the phone, WhatsApp, Signal and the like) are never recorded, whatever
  is turned on: Settings lists those apps and has no switch for them.
- **Silence is cut.** A recording with no speech in it is not kept at all.
- **A week, unless you choose otherwise.** Clips, their transcripts and scores,
  and the recordings of your best practice tries, are deleted after 7 days. Settings can
  shorten that, or lengthen it to two or three weeks, and no further. A shorter time takes hold at once.
- **What stays longer is numbers.** Averages by sound, and for each day and each hour how long you spoke, how many words
  and how they were rated, in your speech and in practice: when you spoke and how, and never what you said or in which app. These are
  yours to look back on for years, and stay until you clear your history: on this Mac, and in your iCloud Drive if you keep a copy there. And the history of words described under
  [Progress](#progress): a word, a day, how often said and weak, and practice ratings. Only
  words that gave trouble, that you practised or that you bookmarked are in it, with no audio,
  no sentence, no app and no time of day. You can turn it off and clear it.
- **No recording leaves the Mac.** The app itself goes online for two things: downloading
  the engines and their models, once each, when you ask; and asking GitHub whether a newer
  version is out, which carries nothing of you or the Mac and is turned off in Settings
  (a newer version is downloaded only on your click, with the newer engine it may come
  with). The nightly run and practice start
  the engines told to stay offline: a model that is not on the Mac is an error, never a
  download. The data folder is kept out of Time Machine and other backups. The one thing
  that can leave is the history of words, as a file in your own iCloud Drive, and only
  after you turn that on.

Clips are in `~/Library/Application Support/School of Voice`, as Opus files, one folder a day.

## The menu bar item

It is the ring of the app icon's θ, and what is inside the ring says what the app is doing:

| | |
|---|---|
| Three bars | Waiting for dictation |
| A dot | Recording |
| The two bars of a pause button | Paused by you |
| A slash | Not recording: a call is on, or a meeting is on speakers |

It has the colour of the items beside it in every state, light or dark by what is behind
the menu bar.

The menu says the same in words, and has **Open School of Voice**, **Pause** (for an hour,
until tomorrow or until you resume; **Resume** while paused), **Settings…**, **About School
of Voice** and **Quit School of Voice**.

With **Show in the Dock** turned on in Settings the app is in the Dock as well: a click on
its icon opens the window, and **About School of Voice** and **Check for Updates…** are in
the app's own menu, where every app has them. The menu bar item stays either way.

## Settings

**Settings…** in the menu (⌘, while a window of the app is in front) opens a window of
five panes.

- **General:** **Open at login**, **Show in the Dock** and **Check for updates**. The last
  row names the version and has **Check Now**, which asks at once and says beside it what
  came of it; a newer version is offered in a sheet.
- **Recording:** the microphone (the system's default unless you choose one) and **Record
  my side of meetings**. While that is on, the row under it names where the sound goes now
  and says whether a meeting held now would be recorded; for an output the Mac cannot be
  sure of, it has a choice of **Headphones** and **Speakers**.
- **Apps:** the apps on your Mac by how you are recorded in them: dictation, meetings, and
  the private calls that never are. Each but the last has a switch. **Add App…** puts one
  on the list, and asks what you use it for. An app that used the microphone and that nobody has
  decided about comes first, under **New Apps**: it is recorded **Only on Headphones** and in front, and you
  can make it one for dictation or for meetings, or never record it. A browser or a meeting app is recorded
  on headphones only, whatever you choose: you may be called in it.
- **Scoring:** the language you practise, and when the day's speech is
  scored. When the engine is not on the Mac, a row under it says so and has
  **Install**; while an engine is being updated for a new version of the app, the row
  says what comes and how large it is.
- **Storage:** under **Recordings**, how long they are kept (a day to a week, or two or
  three weeks) and **Show in Finder**, which opens their folder; under **History**, **Keep a history of words**, **Keep a copy in iCloud Drive**, and **Clear the history**, which
  asks first.

What a control does beyond its name is said under the pointer, and to VoiceOver.

## Keyboard and accessibility

The report window works from the keyboard: ⌘F searches, ⌘[ and ⌘] go back and forward, ⌥⌘[
and ⌥⌘] take the Summary to the earlier and the later stretch and ⌥⌘L to the latest, ⌘E is
Hear It, ⌘R is Record and then Stop (a try on a word's page, the microphone on the Practice
page), ⌘D puts the bookmark on or takes it off, and ⌘+ and ⌘- make the
page's text bigger and smaller. macOS gives an app no text size of the system's to follow,
so the app keeps its own. With the app in the Dock the same commands are in its menus. The other
buttons (your own recording of the word, the tries, a line's loudspeaker and speaking figure) are standard ones, reached
with Full Keyboard Access or VoiceOver.

The windows read with VoiceOver, follow light and dark, Increase Contrast and Reduce
Motion, and tell nothing by colour alone. [Accessibility](../.github/ACCESSIBILITY.md) says
what works and what does not yet.

## First launch

The window opens with what is to be set up, a line for each: the language, the
**microphone**, the scoring engines, your side of meetings and opening at login. macOS asks for
the microphone when you press **Allow…**, and not before you have read what it is for.
Without it there is nothing to record. The page is there each time the
app starts, until the microphone and the engines are in place; from then on **Try Practice
Now** at its foot is a way to a first rating before the first night. After that a start shows the menu bar item only.
macOS may ask once more, for iCloud Drive, when you turn the copy of the history on.

## Licences

School of Voice is free software under the GNU General Public License, version 3 or later
([LICENSE](../LICENSE)). You may use it, change it and share it; whoever shares it, changed or not,
passes on its source under the same licence. The name School of Voice and the app's icon are not
part of that: a changed version goes by a name and an icon of its own. Versions up to 0.4.0 were
published under the MIT licence and stay under it.

It is built from Rust crates under
permissive licences (MIT, Apache-2.0, BSD, Zlib, Unicode-3.0). Their notices go with the
app: **Acknowledgements** in About School of Voice opens them, the file
`THIRD-PARTY-LICENSES.txt` in the bundle's `Contents/Resources`, written by
`scripts/licenses.py` when the app is bundled.

What **Install** downloads is not part of the app. It comes to your Mac from its own
publishers and stays under their licences:

- **faster-whisper** (MIT), with CTranslate2 (MIT) and OpenAI's Whisper model
  `large-v3-turbo` (MIT), in the copy converted for faster-whisper.
- **Pronunciada** (its code Apache-2.0). It listens with [Ciada](https://github.com/moglearn/ciada)
  (Apache-2.0) and an addition of its own, made from ZIPA by Zhu et al. (CC BY 4.0). Its dictionaries keep their
  own licences: CMUdict for English (Carnegie Mellon University, BSD-style), ipa-dict for
  German, French and Spanish (MIT), and for Italian, Portuguese and Russian data derived
  from Wiktionary (Wiktionary contributors, CC BY-SA 4.0).


They are installed by [uv](https://github.com/astral-sh/uv) (Apache-2.0 or MIT), which
the app downloads from its makers' releases and does not ship either.

The packages each of them depends on come from the Python package index under licences of
their own; `scoring/uv.lock` names every one. Most are
permissive. Some are not: PyAV's wheel carries FFmpeg (GPL), soundfile's carries
libsndfile and soxr is LGPL, and certifi and tqdm are MPL-2.0. None of them is part of the
app or of its download.

Mac, macOS and iCloud are trademarks of Apple Inc. School of Voice is an independent
project, not affiliated with Apple, OpenAI, or the authors of Pronunciada or ZIPA.
