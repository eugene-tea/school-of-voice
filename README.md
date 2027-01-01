<p align="center"><img src="docs/assets/app-icon.png" alt="" width="128" height="128"></p>

<h3 align="center">
  <picture>
    <source srcset="docs/assets/name.svg" media="(prefers-color-scheme: light)">
    <img src="docs/assets/name-dark.svg" width="295" height="33" alt="School of Voice">
  </picture>
</h3>

<p align="center">A pronunciation coach for everyday talk at the computer.</p>

<p align="center"><a href="https://github.com/eugene-tea/school-of-voice/releases/latest/download/School-of-Voice.dmg"><b>Download for Mac</b></a>
· free and open source · signed and notarized · Apple silicon, macOS 14.2 or later</p>

### How it works

- **Day.** Work as usual. The app records speech in the background while the microphone is in
  use.
- **Night.** The Mac turns the speech into text and scores every sound. This is heavy work, so
  it runs at 2 AM, when the Mac is not busy.
- **Morning.** The report is ready. It shows which words to practice.

<p align="center">
  <picture>
    <source srcset="docs/assets/summary.png" media="(prefers-color-scheme: light)">
    <img src="docs/assets/summary-dark.png" width="760" alt="The Summary: a week of speech rated day by day, with how it stands against the week before; the words that changed most, each written out in its sounds with a block for every time it was said; and the words to work on in the sidebar.">
  </picture>
  <br>
  <b>Summary.</b> Every morning there is a new score. 100 is the level of a native speaker.
  <br><br>
</p>

<p align="center">
  <picture>
    <source srcset="docs/assets/word.png" media="(prefers-color-scheme: light)">
    <img src="docs/assets/word-dark.png" width="760" alt="A word’s page: the word written out in its sounds with the one to work on marked, how to make that sound, the sentences the word was said in with it underlined where it came out weak, each with a microphone to say it again, and a chart with a strip for every time it was said.">
  </picture>
  <br>
  <b>Word page.</b> One wrong sound can change a word, like <i>ship</i> and <i>sheep</i>.
  This page shows how to fix it.
  <br><br>
</p>

<p align="center">
  <picture>
    <source srcset="docs/assets/practice.png" media="(prefers-color-scheme: light)">
    <img src="docs/assets/practice-dark.png" width="760" alt="The Practice page in the middle of a reading: a large microphone with the rating of the session beside it; a text of eight sentences, of which the first ones are read, each with its rating and its weak words underlined, and the next is half said, its words turned from gray to full ink.">
  </picture>
  <br>
  <b>Practice.</b> Read a text aloud and see the score right away. Choose a tongue twister,
  an everyday phrase or a sentence from the day, or paste any text.
  <br><br>
</p>

### The engines

Two AI models do the work. Both are open source and run on the Mac.

- [Pronunciada](https://pronunciada.dev/) by Moglearn scores the sounds.
- [Whisper](https://github.com/openai/whisper) by OpenAI turns speech into text.

The **Install** button in the app downloads them (1.9 GB).

The app works with English, Spanish, French, German, Italian, Portuguese and Russian.

### What is recorded

- The app records speech when another app uses the microphone, and during practice.
- In online meetings it records only the microphone, and only when headphones are on.
- Private calls are not recorded. This includes FaceTime, WhatsApp, Telegram and other calling
  apps.
- Recording and scoring happen on the Mac. There is no cloud.
- Recordings and transcripts are deleted automatically after a short time.

[The guide](docs/GUIDE.md#what-is-recorded) has more details.

### Build it

With Rust and the Xcode Command Line Tools:

```bash
make cert   # once: a local signing identity, so macOS remembers the microphone grant
make run    # build, sign, launch, and show the log; Ctrl-C quits
make check  # the tests and clippy
```

To learn more, read [Development](docs/DEVELOPMENT.md) and
[How the app is built](docs/ARCHITECTURE.md). [Contributions](.github/CONTRIBUTING.md) are
welcome.

### Learn more

[Website](https://eugene-tea.github.io/school-of-voice/) · [Guide](docs/GUIDE.md) ·
[Changelog](CHANGELOG.md) · [Plan](PLAN.md) · [Accessibility](.github/ACCESSIBILITY.md)

The code is free under the [GNU General Public License](LICENSE), version 3 or later. Please use
a different name and icon for a changed version. The engines have
[their own licenses](docs/GUIDE.md#licenses). © 2026 Eugene T
