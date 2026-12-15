<h1 align="center">School of Voice</h1>

<p align="center">free and open source · your recordings stay on the Mac · Apple silicon, macOS 14.2 or later</p>

## What it is

School of Voice is a menu bar app for people who talk to their Mac: dictation in a code
editor, in a terminal, to Claude. During the day it keeps a recording of what you dictate
and of your own side of meetings. At night it scores how the words were
pronounced. In the morning there is a short report: the words worth practising and the
sounds that keep coming back. Practice is optional, and it is not what is counted: the
measure is your real speech. For each word the app keeps, day by day, how often it came out
right, and marks the days you practised it, so you can see whether the practice shows.

It never interrupts. Nothing is shown, played or asked while you work.

## Where it stands

Early, and the whole loop runs: capture during the day, scoring at night, the report, and
practice.

- **Works now:** the menu bar item, recording alongside dictation, the nightly run, the
  report window with playback and practice, two scoring engines to choose between, a
  history of each word with charts, bookmarks, search, the Settings
  window, a Dock icon if you want one, and the purge after a week.
- **Not yet:** recording a meeting held on speakers, and an install of the engines that
  needs nothing else on the Mac (today uv has to be there). [PLAN.md](PLAN.md) has the
  order, and what has not been checked by a person yet.

## Install

Download [School-of-Voice.dmg](https://github.com/eugene-tea/school-of-voice/releases/latest/download/School-of-Voice.dmg),
open it and drag the app into Applications. It is signed and notarized. It needs a Mac with
Apple silicon and macOS 14.2 or later.

The transcriber and the scoring engine are a separate download of about 1.9 GB, started
with **Install** in the app. Whisper's model is 1.5 GB of that, and is not downloaded again
when another program has put the same model on the Mac already: the app says so before you
install. That step needs [uv](https://docs.astral.sh/uv/) on the Mac.

When you open the window, the app asks GitHub whether a newer version is out, at most once
a day. The request says nothing about you or your Mac, and **Check for updates** in
Settings turns it off. A newer version is offered in a sheet on that window, with **Install
and Relaunch**, **Later** and **Skip This Version**: the first downloads it from GitHub, checks that it is signed by the same
developer and notarized by Apple, and puts it in place of the old one, which is put back if
anything fails. Nothing is installed without that click, and a version that is ready
while you are being recorded waits for the recording to end. Every version is also on the
[releases page](https://github.com/eugene-tea/school-of-voice/releases).

## The report

**Open School of Voice** in the menu (or opening the app again) shows the report in the manner
of the Dictionary app: a sidebar of words, and a word's page beside it set like a dictionary entry.

The sidebar starts with two rows that stay in sight while the list under them scrolls:
**Summary** (where you stand, by the day, the week, the month or the year) and
**Bookmarks**. Under them are the **words to work on**, twenty at most, and the **sounds**
that are habits. Both are of the seven days up to the newest day scored, whatever stretch
the Summary is on, and each heading says which days those are under the pointer. Beside
each word is how often it came out right in those days, and a small microphone after it if
you practised it in them. While clips wait to be scored, the foot of the sidebar counts
them (**12 clips to score**) beside **Score Now**, which scores them without waiting for
the night.

The window opens on the Summary, on what has come since you last looked: the day if that
was today or yesterday, the week after up to a week away, then the month, then the year.
Its **Day** shows one day: the score by the hour, the words that came out weak on that
day, each counted over the week up to it, the apps you spoke in, each with how long and in
how many clips, and the apps that had the microphone and were not recorded. The week, the
month and the year list their apps too, as far back as the recordings are kept: which app
you spoke in is not kept longer than they are.

The toolbar has **back and forward** along the pages you visited and **search**: type a
word or a phrase to find it among the words scored and in what was written down of your
speech, as far back as recordings are kept. A word that is found has a page like any
other, with every time you said it. A sentence that is found is listed from the words
around what you typed, and its page plays it, with the ones around it.

A day of dictation is thousands of words, and any scoring engine marks some of a fluent
speaker's words down by chance, so a word said often collects weak marks by being said. The
list is short and chosen by evidence: the words that came out weak more often than your
words usually do, over the last seven days. Of those, the one that came out right least
often is first. A word weak a single time is as likely the engine's doubt as yours.

A word's page has what there is to hear beside the word itself, as two small buttons: the
loudspeaker is the Mac's voice and the speaking figure is yours (the word cut out of your own
clip), to hear one against the other. The same two stand wherever there is something to
hear, and a microphone wherever there is something to say. The
sound to work on is marked in the word's sounds. Then comes **In
your speech**: a chart of the last 30 days, a bar for how often the word came out right in
each day's speech, in percent, and a small microphone under the days you practised it.

**Say it** is everything you can say of the word, one line under another: the word alone,
then each sentence you said it in. A line begins with a microphone, which takes a try of
it, and ends with what there is to hear: the speaker, where the Mac's voice says the line,
and the speaking figure, with the best try of the word that is still kept or the sentence as
you said it. While either sounds, the same button shows a stop and stops it. The result of
a try opens under its own line, with a speaking figure before it that plays the try back.

- A try at **the word alone** is graded on the spot: a rating out of 100, clean, close or
  not yet, the sounds the try came out weak in, and how each of them is made. They need
  not be the sound your speech went wrong in.
- A try at **a sentence** says the sentence again and shows how the word came out in it
  this time, against how it came out when you first said it, with the other words that
  came out weak underlined. Of a long stretch only the sentence around the word is asked
  for, fifteen words at the most; the rest stands beside it in grey.

Both are practice. A sentence read back on purpose is easier than the same words in the
middle of a conversation, so neither counts in your speech: a day you practised on gets
its microphone in the chart, and that is all. How the sound to work on is made is at the foot of the page.

The bookmark beside a word's name puts the word on the **Bookmarks** page: a glossary of
the words you are keeping an eye on, under their first letters as a dictionary has them,
each with how often it came out right in your speech. The same words can be listed by that
number, lowest or highest first. A click on a word opens its page. A bookmarked word is followed in
your history from then on, whether or not it gives trouble.

## Progress

Getting a word right takes weeks, and a recording is deleted after one. So the app keeps
numbers: for each word that gave trouble or that you practised, the day, how often you said
it and how often it came out weak, and whether you practised it that day (the tries and
their ratings). No recording and no sentence is part of it.

**Summary**, at the top of the report's sidebar, shows where you stand:

- **Your speech**, the chart the page opens with: how everything you dictated on a day was
  said, as one number out of 100 on the scale of a practice try. It can be looked at by
  the **day**, the **week**, the **month** or the **year**, and opens on the one that holds
  what has come since you last looked. A week, a month and a year have a bar for each day
  or month, coloured from
  red through yellow to green where a fluent voice is (about 90), with the average of the
  stretch above it. Each is counted back from the newest day that has a score, and is not
  cut by the calendar: the last seven days, the last month, the last twelve months, so
  that a week is a whole week on a Monday too. The arrows go a whole stretch back and
  forward. **Day** shows one day by the hour, to see whether the morning goes
  better than the evening. A click on a bar goes into it: a month of the year, the week up
  to a day of the month, a day of the week. The day's number is kept until you clear the history, so the
  chart goes back as far as you have used the app; the hours of a day go with its
  recordings.
- **Your words**, for the same stretch as the chart: every word of your history that you
  said in it, 20 at a time. The ones put first are those that came out weak more often
  than your words usually do, and what is shown is set out by how often each came out
  right, the lowest first. Each has an arrow from how often it came out right in the
  stretch before (out of 100) to how often in this one, so a word getting better points
  right and one getting worse points left. A word said fewer than three times on either
  side has a ring where it stands and no arrow. A small microphone after a word says you
  practised it in the stretch: where you put your attention, next to what it did. The list
  can also be ordered by how far the words moved. A click on a word's row opens the word's
  page. Practice has no number here: a word said well for the microphone is not yet a word
  said well.

Two things are kept and never mixed. Speech is what the nightly run found: the same words,
looked for again in what you really said. Practice is a try you made on purpose, rated on
the spot. Only speech is charted and ranked; of practice the pages show the days you did
it, since a word said well for the microphone is not yet a word said well.

Nothing reminds you of any of it. The count is there when you open the report.

The history stays until you clear it (Settings, Storage, **Clear…**), and you can turn it
off. **Keep a copy in iCloud Drive** writes it as one file, `School of Voice/history.json`,
so that it outlives the Mac and reaches another; it is off until you turn it on.

## The engines

Transcribing is done by Whisper (through faster-whisper, MIT). Scoring is done by one of two
engines, chosen in Settings:

- **[Pronunciada](https://github.com/moglearn/Pronunciada)** (Apache-2.0; its speech model,
  ZIPA, is CC BY 4.0), the one that is there first. It judges whether a listener would take
  each word and each sound, and whether a consonant came out as itself or as its nearest
  twin ("sink" for "think").
- **[OpenPronounce](https://github.com/OpenPronounce/OpenPronounce)** (AGPL-3.0). It
  recognises the sounds that were said, and names the one it heard in place of a sound it
  would not accept ("th: the engine heard s"). It is strict about the ends of words, with
  fluent speakers too, and its hearing is wrong about one sound in ten by its authors' own
  count.

Each engine keeps its own scores, on its own scale, and every number is kept with the name
of the engine that gave it. After another is chosen, the clips still kept are scored by it
at the next run (or at once, with the button at the foot of the report's sidebar). Until it
has numbers of its own, the report goes on showing the other engine's, and says whose they
are: a day it has not scored yet, the Summary while it has no history, a word it has not
rated. The two are never put into one average or one chart.

### Languages

One language is practised at a time, chosen in Settings: English, Spanish, French, German,
Italian, Portuguese or Russian. The transcriber recognises the language of every clip, and
speech in any other language than the one chosen is left out: it is not written down and
not scored. Each language keeps a history of its own, so going from one to another and
back loses nothing.

English is where the app is furthest. Both engines score it, and each of its sounds has a
plain name and a note on how it is made ("th as in think"). The other languages are scored
by Pronunciada alone, and their sounds are shown by their phonetic symbols. They were
checked with the Mac's own voices and not yet with people learning them.

Neither is part of the app. **Install**, in Settings or at the foot of the report's
sidebar, puts the transcriber and Pronunciada, with a Python of their own, into the data
folder from a lock file that pins the version and checksum of every package: Whisper's
model is 1.5 GB, Pronunciada with its Python 0.4 GB. If another program on the Mac has
already downloaded the same Whisper model in the form this transcriber reads, the install
starts from a copy of it and downloads only what is missing.
OpenPronounce is a second download of about 2.3 GB, offered the same way once it is chosen.
Because it is under the AGPL it is never built into the app or shipped with it: it comes
from the Python package index to your Mac and runs there as a program of its own.
Everything runs on the Mac, and OpenPronounce's own reference voice, which would send your
words to a service on the network, is never used. Deleting the `engines` folder in the data
folder removes all of it.

### What a score means

Both engines learned from people rating learners, and both give two kinds of number.

- **A verdict:** the probability that a listener would accept a word or a sound. It is near
  100% for anything a listener can follow, with an accent or without. The night's report is
  built from verdicts: it lists what a listener would stumble on.
- **A rating:** how accurately a recording was said, out of 100, on the raters' scale. This
  is what a practice try shows. Nobody gets 100: in English a fluent voice gets about 90
  from Pronunciada and about 80 from OpenPronounce, in the other languages about 85, and
  the line under a try says so.

Neither engine measures an accent as such. An accent that listeners follow passes the
verdict and shows in the rating.

## What is recorded, and what is not

- **Only while another app is using the microphone.** School of Voice never opens the
  microphone by itself. It records alongside a dictation tool and stops when the tool does.
  The one exception is the Practice button, which you press.
- **For apps on its list:** code editors, terminals, Claude, and dictation that types
  into any app (the system's, and tools like it). **An app it does not know** is recorded
  while it is in front and has the microphone, since that is you talking to it; it then
  appears in Settings turned on, and can be turned off there. An app that holds the
  microphone in the background is not recorded.
- **Never the other side of a call.** While FaceTime, Zoom, Teams, Slack, Discord or
  another call app it knows has the microphone, nothing is recorded. Nor is dictation typed into
  one of them, or anything while one is in front and the microphone is held by a process
  the app cannot name. Browsers count as call apps, since a meeting in a browser looks
  like any other tab.
- **Your own side of meetings.** Meetings are where most people speak most, so **Record
  my side of meetings** is on from the first day, the window says so before the first
  report, and Settings turns it off. A meeting in a browser, Zoom, Teams, Webex or Slack
  is recorded from your microphone, and only while the sound is on headphones. On speakers the microphone would hear the others, so nothing is recorded and
  the menu says why. A Bluetooth output is taken for a headset; for anything else (a USB
  headset, headphones on a cable) Settings has **Treat “…” as headphones**, since the Mac
  cannot tell those from loudspeakers. Private calls
  (FaceTime, the phone, WhatsApp, Signal and the like) are never recorded, whatever is
  turned on.
- **Silence is cut.** A recording with no speech in it is not kept at all.
- **A week, unless you choose otherwise.** Clips, their transcripts, scores and reports,
  and the recordings of your best practice tries, are deleted after 7 days. Settings can
  shorten that, or lengthen it to two or three weeks, and no further.
- **What stays longer is numbers.** Averages by sound, and each day's counts and its one
  rating, which name no word and no hour; and the history of words described under
  [Progress](#progress): a word, a day, how often said and weak, and practice ratings. Only
  words that gave trouble, that you practised or that you bookmarked are in it. No audio,
  no sentence, no app, no time of day. You can turn it off and clear it.
- **No recording leaves the Mac.** The app itself goes online for two things: downloading
  the engines and their models, once each, when you ask; and asking GitHub whether a newer
  version is out, which carries nothing of you or the Mac and is turned off in Settings
  (a newer version is downloaded only on your click). The nightly run and practice start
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

The menu says the same in words, and has **Pause for an Hour**, **Pause Until Tomorrow**,
**Pause** (and **Resume** while paused), **Open School of Voice**, **Settings…**, **About
School of Voice** and **Quit School of Voice**. If you never pause, **Show Pause in the
menu** in Settings takes the three pauses out; a pause going on can still be ended there.

With **Show in the Dock** turned on in Settings the app is in the Dock as well: a click on
its icon opens the window, and **About School of Voice** and **Check for Updates…** are in
the app's own menu, where every app has them. The menu bar item stays either way.

## Settings

**Settings…** in the menu (⌘, while a window of the app is in front) opens a window of
five panes.

- **General:** **Open at login**, **Show in the Dock**, **Show Pause in the menu** and
  **Check for updates**. The last row names the version and has **Check Now**, which asks
  at once.
- **Recording:** the microphone (the system's default unless you choose one), **Record my
  side of meetings**, and whether where the sound goes now counts as headphones. A line
  under them says what would happen to a meeting held now.
- **Apps:** the apps you are recorded in, each with a switch, and **Add App…**.
- **Scoring:** the language you practise, the scoring engine, and when the day's speech is
  scored. When the engine chosen is not on the Mac, a row under it says so and has
  **Install**.
- **Storage:** under **Recordings**, how long they are kept (a day to a week, or two or
  three weeks) and **Show in Finder**, which opens their folder; under **History**, **Keep
  a history of words**, **Keep a copy in iCloud Drive**, and **Clear…**.

## Keyboard and accessibility

The report window works from the keyboard: ⌘F searches, ⌘[ and ⌘] go back and forward, ⌥⌘[
and ⌥⌘] take the Summary to the earlier and the later stretch, ⌘E is
Hear It, ⌘R is Practice, ⌘D puts the bookmark on or takes it off, and ⌘+ and ⌘- make the
page's text bigger and smaller. macOS gives an app no text size of the system's to follow,
so the app keeps its own. With the app in the Dock the same commands are in its menus. The other
buttons (your own recording of the word, the tries, a line's loudspeaker and speaking figure) are standard ones, reached
with Full Keyboard Access or VoiceOver.

The windows read with VoiceOver, follow light and dark, Increase Contrast and Reduce
Motion, and tell nothing by colour alone. [Accessibility](.github/ACCESSIBILITY.md) says
what works and what does not yet.

## First launch

macOS asks once for the **microphone**. Without it there is nothing to record. The app asks
at its first launch, so the question does not come up in the middle of your dictation.
The window opens with what is left to set up (the microphone, the engines) each time the
app starts, until both are in place. After that a start shows the menu bar item only.
macOS may ask once more, for iCloud Drive, when you turn the copy of the history on.

## Building it

Rust (the version in `rust-toolchain.toml`, installed by rustup on the first build) and the
Xcode Command Line Tools. Installing the engines also needs [uv](https://docs.astral.sh/uv/).

```bash
make cert   # once: a local signing identity, so macOS remembers the microphone grant
make run    # build, sign, launch, and show the log; Ctrl-C quits
make check  # the tests and clippy
```

`school-of-voice mic` shows which apps have the microphone and whether each moment would be
recorded, without recording anything. [docs/DEVELOPMENT.md](docs/DEVELOPMENT.md) has the rest.

## Learn more

- [How it is built](docs/ARCHITECTURE.md): the parts, the threads, and the rules the code keeps
- [Development](docs/DEVELOPMENT.md): build, test, the subcommands, checking it by hand
- [Accessibility](.github/ACCESSIBILITY.md): what works with VoiceOver and the keyboard, and what does not yet
- [Releasing](docs/RELEASING.md): signing, notarizing and publishing a release
- [Plan](PLAN.md): what is still to do
- [Changelog](CHANGELOG.md)

## Licences

School of Voice is MIT licensed ([LICENSE](LICENSE)). It is built from Rust crates under
permissive licences (MIT, Apache-2.0, BSD, Zlib, Unicode-3.0). Their notices go with the
app: `THIRD-PARTY-LICENSES.txt` in the bundle's `Contents/Resources` lists each crate with
its licence, written by `scripts/licenses.py` when the app is bundled.

What **Install** downloads is not part of the app and stays under its authors' licences:
faster-whisper (MIT) with OpenAI's Whisper model (MIT); Pronunciada (Apache-2.0) with its
ZIPA speech model (CC BY 4.0); and, only when you choose it, OpenPronounce (AGPL-3.0 or
later) with the wav2vec2 model it recognises sounds with (Apache-2.0). The packages each of
them depends on come from the Python package index under licences of their own;
`scoring/uv.lock` and `scoring/openpronounce/uv.lock` name every one.
