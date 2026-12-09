<h1 align="center">School of Voice</h1>

<p align="center">free and open source · everything stays on the Mac · Apple silicon, macOS 14.2 or later</p>

## What it is

School of Voice is a menu bar app for people who talk to their Mac: dictation in a code
editor, in a terminal, to Claude. During the day it keeps a recording of what you dictate
and, if you ask for it, of your own side of meetings. At night it scores how the words were
pronounced. In the morning there is a short report:
the words worth practising and the sounds that keep coming back. Practice is optional.

It never interrupts. Nothing is shown, played or asked while you work.

## Where it stands

Early, and the whole loop runs: capture during the day, scoring at night, the report, and
practice.

- **Works now:** the menu bar item, recording alongside dictation, the nightly run, the
  report window with playback and practice, the Settings window, and the purge after 7
  days.
- **Not yet:** launch at login, a first-launch setup, and choosing in Settings which apps
  are recorded. [PLAN.md](PLAN.md) has the order, and what has not been checked by a person
  yet.

There is no download yet. It builds from source (below).

## The report

**Open Report…** in the menu (or opening the app again) shows the day in the manner of the
Dictionary app: a list of words on the left, a word's page on the right.

A day of dictation is thousands of words, and any scoring engine marks some of a fluent
speaker's words down by chance. So the list is short and sorted by evidence, in four levels:

| | |
|---|---|
| Level 1, every time | A sound or a word that comes out weak most of the times you say it. One habit fixed here is heard all day. |
| Level 2, often | The same, on less evidence. |
| Level 3, sometimes | Weak at least twice. |
| Level 4, once | A single low score: as likely the engine's doubt as yours. |

You start at the lowest level that has anything in it; the rest waits. A word's page marks
the sound to work on, says how that sound is made, and has three buttons: **Hear It** (the
Mac's voice), **Hear Yourself** (the word cut out of your own clip) and **Practice** (say it
again and have it graded on the spot: a score out of 100, clean, close or not yet, and the
sounds to work on).

## The engines

Transcribing is done by Whisper (through faster-whisper, MIT) and scoring by
[Pronunciada](https://github.com/moglearn/Pronunciada) (Apache-2.0; its speech model, ZIPA,
is CC BY 4.0). They are not part of the app: **Install…** in the report window puts them,
with a Python of their own, into the data folder (about 1.9 GB) from a lock file that pins
the version and checksum of every package. Both run on the Mac. Deleting the `engines`
folder removes them.

## What is recorded, and what is not

- **Only while another app is using the microphone.** School of Voice never opens the
  microphone by itself. It records alongside a dictation tool and stops when the tool does.
  The one exception is the Practice button, which you press.
- **Only for apps on its list:** code editors, terminals, Claude, and dictation that types
  into any app (the system's, and tools like it).
- **Never the other side of a call.** While FaceTime, Zoom, Teams, Slack, Discord or
  another call app has the microphone, or is in front, nothing is recorded. Browsers count
  as call apps, since a meeting in a browser looks like any other tab.
- **Your own side of meetings, if you ask for it.** **Record my side of meetings** in
  Settings is off until you turn it on. With it on, a meeting in a browser, Zoom, Teams,
  Webex or Slack is recorded from your microphone, and only while the sound is on
  headphones. On speakers the microphone would hear the others, so nothing is recorded and
  the menu says why. The Mac knows its own headphone jack and Bluetooth headsets; for
  anything else (a USB headset) Settings has **Treat “…” as headphones**. Private calls
  (FaceTime, the phone, WhatsApp, Signal and the like) are never recorded, whatever is
  turned on.
- **Silence is cut.** A recording with no speech in it is not kept at all.
- **7 days at most.** Clips, their transcripts, scores and reports are deleted after 7
  days. Settings can shorten that, never extend it. What stays longer is averages by sound,
  with no audio, word, sentence, app or time.
- **Nothing leaves the Mac.** The app goes online for one thing: downloading the engines
  and their models, once, when you ask. The nightly run and practice are started with the
  network forbidden. The data folder is kept out of Time Machine and other backups.

Clips are in `~/Library/Application Support/School of Voice`, as Opus files, one folder a day.

## The menu bar item

| | |
|---|---|
| Five bars | Waiting for dictation |
| A dot between two bars | Recording |
| Five dots | Not recording: paused, or a call is on |

It has the colour of the items beside it in every state, light or dark by what is behind
the menu bar.

The menu says the same in words, counts the day's clips, and has **Pause for an Hour**,
**Pause Until Tomorrow**, **Pause**, **Open Report…** and **Settings…**.

## Settings

**Settings…** in the menu (⌘, while a window of the app is in front) opens a window of two
panes.

- **General:** the microphone (the system's default unless you choose one), how long
  recordings are kept (1 to 7 days), and when the day's speech is scored.
- **Meetings:** **Record my side of meetings**, and whether where the sound goes now counts
  as headphones. A line under them says what would happen to a meeting held now.

## First launch

macOS asks once for the **microphone**. Without it there is nothing to record. The app asks
at its first launch, so the question does not come up in the middle of your dictation.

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
- [Plan](PLAN.md): what is still to do
- [Changelog](CHANGELOG.md)

School of Voice is MIT licensed ([LICENSE](LICENSE)).
