<p align="center"><img src="docs/assets/app-icon.png" alt="" width="128" height="128"></p>

<h1 align="center">School of Voice</h1>

<p align="center">
  <a href="https://github.com/eugene-tea/school-of-voice/releases/latest"><img src="https://img.shields.io/github/v/release/eugene-tea/school-of-voice?logo=github&label=release" alt="Latest release"></a>
  <img src="https://img.shields.io/badge/macOS-14.2%2B-lightgrey?logo=apple" alt="macOS 14.2 or later">
</p>

<p align="center"><a href="https://github.com/eugene-tea/school-of-voice/releases/latest/download/School-of-Voice.dmg"><b>Download for Mac</b></a>
· free and open source · signed and notarized · Apple silicon, macOS 14.2 or later</p>

## What it is

School of Voice is a pronunciation coach for the speech you already do at your computer:
dictation in a code editor, in a terminal, to an assistant, and your own side of meetings.
During the day it keeps a recording of what you say. At night it writes it down and scores
how each word and each sound came out. In the morning it lists the words worth practising.

<p align="center">
  <picture>
    <source srcset="docs/assets/summary.png" media="(prefers-color-scheme: light)">
    <img src="docs/assets/summary-dark.png" width="760" alt="The Summary: a week of speech rated day by day, with how it stands against the week before; the words that changed most, each written out in its sounds with a block for every time it was said; and the words to work on in the sidebar.">
  </picture>
</p>

- **The words to work on**, from your last seven days, the one that comes out right least
  often first, and the sounds that keep coming back.
- **A page for each word**, set like a dictionary entry: its sounds, how to make the one
  that came out weak, and the sentences you said it in.
- **Hear and say.** Your own recording beside a model voice, and a microphone button that
  says at once how a try came out.
- **A page to read aloud from.** Choose a reading or paste a text of your own: each word
  lights up a moment after you have said it well, and the ones that did not come out are
  underlined when the sentence is over. Or just talk, and what you say is written down and
  scored as you go.
- **Whether practice shows.** A chart for each word of how often it came out right in your
  speech, day by day, with the days you practised marked. What counts is your real speech,
  not the practice.
- **Seven languages**, one at a time: English, Spanish, French, German, Italian,
  Portuguese and Russian. English is the furthest along.

It never interrupts. Nothing is shown, played or asked while you work.

A word’s page, with its sounds, how to make the one that came out weak, and the sentences you
said it in:

<p align="center">
  <picture>
    <source srcset="docs/assets/word.png" media="(prefers-color-scheme: light)">
    <img src="docs/assets/word-dark.png" width="760" alt="A word’s page: the word written out in its sounds with the one to work on marked, how to make that sound, the sentences the word was said in with it underlined where it came out weak, each with a microphone to say it again, and a chart with a strip for every time it was said.">
  </picture>
</p>

A text read aloud on the Practice page, scored while it is read:

<p align="center">
  <picture>
    <source srcset="docs/assets/practice.png" media="(prefers-color-scheme: light)">
    <img src="docs/assets/practice-dark.png" width="760" alt="The Practice page in the middle of a reading: a large microphone with the rating of the session beside it; a text of eight sentences, of which the first ones are read, each with its rating and its weak words underlined, and the next is half said, its words turned from grey to full ink.">
  </picture>
</p>

## What is recorded

- Only while another app is using the microphone: the app never opens it by itself, except
  for practice you start.
- Never the other side of a call. A meeting is recorded from your microphone alone, and
  only while the sound is on headphones. Private calls are never recorded, and an app it does
  not know is recorded on headphones only until you say what you use it for.
- Recordings are deleted after a week (three at most, if you choose). What stays longer is
  numbers: when you spoke, for how long and how it was rated; and of a word, the day, how often it was said and
  how often it came out weak.
- Everything is scored on the Mac. No recording, transcript or sentence leaves it.

The app goes online for two things: the engines' download, which you start, and a daily
check for a new version on GitHub, which Settings turns off.

## The engines

The transcriber is Whisper. The main scoring engine is
[Pronunciada](https://github.com/moglearn/Pronunciada). Neither is part of the app: **Install** in the app downloads them, about
1.9 GB, of which Whisper's 1.5 GB is skipped when its model is on the Mac already. Nothing has to be on the Mac beforehand.

The app is not tied to one engine. For English,
[OpenPronounce](https://github.com/OpenPronounce/OpenPronounce) can score instead. It is not
offered in Settings, since it does not hear an accent or score a text while it is read; to try it, quit the app and
run

```sh
"/Applications/School of Voice.app/Contents/MacOS/school-of-voice" engines use openpronounce
```

then open the app again: Settings now have the choice of engine and the button that installs
it (2.3 GB).

## First launch

The window opens with what is to be set up. macOS asks for the **microphone** when you press
**Allow…** there, and not before. After that a start shows the menu bar item only.

## Building it

Rust (the version in `rust-toolchain.toml`, installed by rustup on the first build) and the
Xcode Command Line Tools.

```bash
make cert   # once: a local signing identity, so macOS remembers the microphone grant
make run    # build, sign, launch, and show the log; Ctrl-C quits
make check  # the tests and clippy
```

`school-of-voice mic` shows which apps have the microphone and whether each moment would be
recorded, without recording anything. [docs/DEVELOPMENT.md](docs/DEVELOPMENT.md) has the rest.

## Learn more

- [Info page](https://eugene-tea.github.io/school-of-voice/)
- [The guide](docs/GUIDE.md): install, the report, practice, what is recorded, Settings, the licences of the engines
- [Accessibility](.github/ACCESSIBILITY.md): VoiceOver, the keyboard, and what is missing
- [How it is built](docs/ARCHITECTURE.md): the parts, the threads, and the rules the code keeps
- [Development](docs/DEVELOPMENT.md): build, test, the subcommands, checking it by hand
- [Notes for people and coding agents changing the code](AGENTS.md)
- [Releasing](docs/RELEASING.md) · [Plan](PLAN.md) · [Changelog](CHANGELOG.md)

Copyright © 2026 Eugene T. School of Voice is free software under the GNU General Public License,
version 3 or later ([LICENSE](LICENSE)): use it, change it and share it, and what you share stays open
under the same licence. The name School of Voice and the app's icon are not part of that: a changed
version goes by a name and an icon of its own. The crates it is built from are under
permissive licences, and their notices go with the app. The engines and their models stay
under their authors' licences, which [the guide](docs/GUIDE.md#licences) lists.
