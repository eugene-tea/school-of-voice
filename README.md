<h1 align="center">School of Voice</h1>

<p align="center">free and open source · everything stays on the Mac · Apple silicon, macOS 14.2 or later</p>

## What it is

School of Voice is a menu bar app for people who talk to their Mac: dictation in a code
editor, in a terminal, to Claude. During the day it keeps a recording of what you dictate.
At night it scores how the words were pronounced. In the morning there is a short report:
the words worth practising and the sounds that keep coming back. Practice is optional.

It never interrupts. Nothing is shown, played or asked while you work.

## Where it stands

Early. The first part works: capture.

- **Works now:** the menu bar item, recording alongside dictation, the lists of apps,
  pausing, clips on disk, and the purge after 7 days.
- **Next:** the nightly run (transcribe, score), the morning report, practice. [PLAN.md](PLAN.md)
  has the order.

There is no download yet. It builds from source (below).

## What is recorded, and what is not

- **Only while another app is using the microphone.** School of Voice never opens the
  microphone by itself. It records alongside a dictation tool and stops when the tool does.
- **Only for apps on its list:** code editors, terminals, Claude, and dictation that types
  into any app (the system's, and tools like it).
- **Never during a call.** While Zoom, Teams, FaceTime, Slack, Discord or another call app
  has the microphone, or is in front, nothing is recorded. Browsers are off as well, since a
  meeting in a browser looks like any other tab.
- **Silence is cut.** A recording with no speech in it is not kept at all.
- **7 days at most.** Clips, and later their transcripts, scores and reports, are deleted
  after 7 days. Settings can shorten that, never extend it. What stays longer is averages by
  sound and by word, with no audio, sentence, app or time.
- **Nothing leaves the Mac.** This build opens no network connection. Later builds will go
  online for one thing: downloading the scoring engine and its models, once, when asked.
  The data folder is kept out of Time Machine and other backups.

Clips are in `~/Library/Application Support/School of Voice`, as Opus files, one folder a day.

## The menu bar item

| | |
|---|---|
| Five bars | Waiting for dictation |
| A red dot between two bars | Recording |
| Five dots | Not recording: paused, or a call is on |

The menu says the same in words, counts the day's clips, and has **Pause for an Hour**,
**Pause Until Tomorrow** and **Pause**.

## First launch

macOS asks once for the **microphone**. Without it there is nothing to record. The app asks
at its first launch, so the question does not come up in the middle of your dictation.

## Building it

Rust (the version in `rust-toolchain.toml`, installed by rustup on the first build) and the
Xcode Command Line Tools. Nothing else.

```bash
make cert   # once: a local signing identity, so macOS remembers the microphone grant
make run    # build, sign, launch, and show the log; Ctrl-C quits
make check  # the tests and clippy
```

`school-of-voice mic` shows which apps have the microphone and whether each moment would be
recorded, without recording anything. [docs/DEVELOPMENT.md](docs/DEVELOPMENT.md) has the rest.

## Learn more

- [How it is built](docs/ARCHITECTURE.md): the parts, the threads, and the rules the code keeps
- [Development](docs/DEVELOPMENT.md): build, test, the subcommands, checking capture by hand
- [Plan](PLAN.md): what is still to do
- [Changelog](CHANGELOG.md)

School of Voice is MIT licensed ([LICENSE](LICENSE)).
