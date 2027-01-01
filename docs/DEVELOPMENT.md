# Development

## Build

Rust and the Xcode Command Line Tools. `rust-toolchain.toml` pins the Rust version; rustup
installs it on the first `cargo` run here. No C toolchain beyond what the Command Line Tools
bring, no cmake, no Node. The engines (the transcriber and the scorer) are not part of the
build: `school-of-voice engines install` puts them into the data folder, downloading
[uv](https://docs.astral.sh/uv/) there first.

```bash
make check    # cargo test + clippy -D warnings
make cert     # once: the local signing identity (login keychain)
make run      # build, bundle, sign, launch through LaunchServices, stream the log
make install  # copy the signed app to ~/Applications
```

`make run` launches the bundle through LaunchServices on purpose: macOS then checks the
microphone grant against School of Voice, not against the terminal. The signing identity is
a stable self-signed one ("School of Voice Local Signing"), never ad-hoc: an ad-hoc
signature changes with every build and macOS forgets the grant. The first signing asks to
use the key once: Always Allow.

A Mac that already has such an identity for another app can use it instead: a `local.mk`
beside the Makefile (not in the repo) with `CERT_NAME := <its name>`.

## The subcommands

The binary is the app when run with no arguments, and a tool otherwise
(`school-of-voice help`). From a build:

```bash
cargo run -p school-of-voice -- mic
```

| | |
|---|---|
| `mic` | Who has the microphone now and on every change, the app in front, where the sound goes and where each holder's own does, and whether that moment would be recorded and why. Records nothing, needs no permission. |
| `sound [SECONDS]` | Which apps have sound going out, watched for `SECONDS` (30): each change, then how much of the time each had a stream open. A stream that carries silence counts. Records nothing, needs no permission. |
| `capture` | Runs the capture service in the terminal and prints what it does. Records under the terminal's microphone permission. |
| `clips [N]` | The newest clips: ID, start, length, status, app, file. |
| `export ID FILE` | A clip as a WAV file. |
| `import FILE WHEN [APP] [DAYS]` | Puts a recording (16 kHz mono WAV) into a test data folder as a clip begun at `WHEN` (`2026-12-07T10:15`, local) in `APP` (a bundle ID), to be scored by `nightly`; `DAYS` sets how long that folder keeps its recordings. Refused without `SCHOOL_OF_VOICE_HOME`: nothing that was never said goes among a person's own clips. |
| `purge` | Removes what is older than the retention, now. |
| `devices` | The input devices, and where the sound goes: its name, its ID (what the settings keep when a person says it is headphones) and whether it counts as headphones. |
| `paths` | Where the data and the logs are. |
| `engines` | Whether the transcriber and the two scoring engines are installed, their versions, and which engine scores; where the engines are an earlier version's, what the update brings and how large it is. `engines install` installs the transcriber and the first engine (about 1.9 GB) from `scoring/uv.lock`; `engines install openpronounce` installs the second (about 2.3 GB) from `scoring/openpronounce/uv.lock`, into a folder of its own beside them. `engines use ENGINE` chooses the one that scores, with the app closed. |
| `nightly` | Transcribes and scores the clips that are waiting, now. `nightly --again` forgets every transcript and score first and does all the clips again: for after the model or an engine changed. |
| `report [DATE]` | What to work on, for the newest day with scores or `DATE`. |
| `progress [ENGINE] [LANGUAGE] [--json]` | Where the person stands over the weeks in the language practiced or named, from the history: how the speech of the week, the month and the year was said, and each word by its speech (the ones weak most often first) with the days it was practiced on. `--json` prints the whole model (`history::Standing`), the same data the Summary page is laid out from. |
| `practice WORD [ENGINE] [LANGUAGE]` | Says `WORD`, records you saying it, prints the verdict and plays the try back. `ENGINE` (`pronunciada`, `openpronounce`) and `LANGUAGE` (`en`, `es`, `fr`, `de`, `it`, `pt`, `ru`) name another than the one chosen in Settings, for this try, in either order. The second engine scores English alone. |
| `score-line FILE WORD LINE [ENGINE] [LANGUAGE]` | Scores a recording as `LINE` said again and prints how `WORD` came out in it, with the other words that came out weak: what a try at a sentence of a word's page does. Nothing is kept. |
| `read FILE TEXT` | Puts a recording through a reading of `TEXT` on the Practice page of a test data folder, as if the text were being read: prints each word as the engine tells it, each sentence as it is kept, and then the sentences with their weak words between brackets. With `-` for `FILE` it listens to the microphone the folder's settings name, for a minute or until the text is read: with the loopback device named there and `say -a "BlackHole 2ch" TEXT` a few seconds later, the whole of a reading runs with nothing heard in the room. |
| `speak FILE` | Puts a recording (16 kHz mono WAV) through the Practice page of a test data folder: cut at its pauses, each stretch kept, transcribed and scored, then printed as the page reads it back, the weak words between brackets. Refused without `SCHOOL_OF_VOICE_HOME`. |
| `score FILE WORD [ENGINE] [LANGUAGE]` | Scores a recording (a 16 kHz mono WAV, the kind `export` writes) as a try of `WORD` and prints the verdict. Nothing is kept. Run once for each engine, it puts the same recording before both. |
| `glyph DIR` | Draws the menu bar glyph's four forms into `DIR` as PNG files, 16 pixels to the point, for looking at them larger than the menu bar shows them. |
| `icon DIR` | Draws the app icon into `DIR` in the sizes of an icon set. `make icon` runs it and makes `packaging/AppIcon.icns`, which is committed and which the bundle carries for systems before macOS 26. |
| `icon-document DIR` | Writes the app icon into `DIR` as an Icon Composer document: `icon.json` and its layers as SVG. `make icon` runs it into `packaging/AppIcon.icon` and compiles that into `packaging/Assets.car` (needs Xcode 26 or later); both are committed. |
| `window FILE [ROW [QUERY]] [--press NAME]… [--scroll N] [--dark\|--light] [--width N] [--height N] [--on-screen\|--show SECONDS]` | Draws the report window into `FILE` as a PNG without showing it (`N` points tall, to have a long page whole; as narrow as 680), on row `ROW` of its list, with `QUERY` searched for, in the appearance named (the Mac's own when none is). `--press` presses the button or the segment of that name first, as a click does, and can be given more than once: only what goes about the window, nothing that records, plays, scores, downloads or writes to the clipboard. `--scroll` shows the page that many points down. `--on-screen` shows the window for a moment and photographs it as the screen draws it; `--show` keeps it on the screen that long and writes its number into `FILE`, for `scripts/picture.sh`. The picture holds a person's own words: keep it out of the repository. |
| `settings FILE [PANE] [--dark\|--light]` | Draws the Settings window into `FILE` as a PNG without showing it, on `PANE` (`general`, `recording`, `apps`, `scoring` or `storage`). The picture names the Mac's microphones and where its sound goes: keep it out of the repository. |
| `about FILE [--dark\|--light]` | Draws the About panel into `FILE` as a PNG. Outside a bundle it shows the crate's version and a plain icon. |
| `alert FILE update\|download\|newest\|unreachable\|failed\|refused\|role\|clear [--dark\|--light]` | Draws an alert into `FILE` as a PNG: one of those about updates, with a made-up newer version, or one of the two questions Settings asks (what a person does in an app, whether to clear the history). In the app each is a sheet on its window. |
| `alert-keys update\|download\|newest\|unreachable\|failed\|refused\|role\|clear` | Says which button Return and Escape each answer in that alert, tried on the alert as AppKit builds it, and fails when a key answers another than the rule gives it (`alert::keys`). An alert's only button answers both; a button that takes something away is not answered by Return. |
| `voiceover report [ROW [QUERY]] [--press NAME]…`, `voiceover settings [PANE]`, `voiceover about` | Prints what the window hands to VoiceOver, a line for each thing it stops on: the kind, the name in double quotes, what it holds in single quotes, the help in brackets. A control without a name is marked `NO NAME` and the command fails. Of the report it also fails when an underlined word that opens its page would not be found by a click on it (on Practice, `voiceover report 1` in a folder that has practice). Run it after a change to a window. The output holds a person's own words. |

## Environment

- `SCHOOL_OF_VOICE_HOME=<folder>`: data in `<folder>`, logs in `<folder>/logs`, and the
  history's copy in `<folder>/copy` in place of iCloud Drive. Use it for every test run, so
  a person's real clips and their iCloud Drive are never touched.
- `SCHOOL_OF_VOICE_ENGINES=<folder>`: the engines are in `<folder>`, so that a test folder
  need not install 1.9 GB of its own.
- `SCHOOL_OF_VOICE_UV=<file>`: the uv binary to install with, in place of the one the app
  downloads into the engines' folder.
- `SCHOOL_OF_VOICE_MUTE=1`: everything is played and said at no volume.
- `SCHOOL_OF_VOICE_NO_PROMPT=1`: the app does not ask for the microphone at launch, does not
  open its window with the setup, and does not bring an earlier version's engines up to
  date.
- `SCHOOL_OF_VOICE_UPDATE_VERSION=<version>` and `SCHOOL_OF_VOICE_UPDATE_DMG=<file>`, read
  only by a build with `--features update-test`: the check offers that version without
  asking GitHub, and the install takes that disk image in place of the download.
- `RUST_LOG=debug`: more in the log.

## Tests

`make check` runs everything that needs no microphone:

- **core**: the schema and its migration, settings, the rules (`policy.rs`), the purge, the
  resampler (level, alignment, what would fold back), the speech detector, Opus round trips,
  and the capture service driven step by step with a fake microphone (`capture.rs`:
  dictation becomes a clip with its details, a call produces none, pauses, long recordings,
  a failing device). The nightly run with a scripted transcriber and scorer (`nightly.rs`: a
  language that is not practiced, one that is, an unsure transcript, a poor recording, a
  long dictation, an engine that is gone, a clip that cannot be read), and the report's
  levels (`report.rs`). No test starts Python or needs the engines.
- **platform-macos**: reads the real audio system's process list (no microphone is opened)
  and traces processes back to apps.
- **app**: the menu's contents and wording for every state, the glyph's geometry, what the
  report window's list and pages say (`report_model.rs`), when a practice word is over, and
  the Settings window: what each control changes in the settings, the microphone list, when
  its rows are built again, and where a row's parts go (`form.rs`).

## A live test without a voice

```bash
make test-capture
```

`scripts/test-capture.sh` checks the whole path through the real audio system with nobody
speaking and nothing heard in the room. Synthetic speech (`say`) goes into a loopback device
(BlackHole 2ch); a process of the shell (`sox`) holds that device's input the way a
dictation tool holds a microphone; the capture service, in a folder of its own and set to
record from the loopback only, records alongside it. The test passes when one clip is kept
and it is the sentence that was spoken: the same length of speech, the same loudness
contour, 200 ms of silence kept before it.

Then the same tool stands in for a meeting, twice. The test folder's settings make every app
a place for meetings and say what the loopback, which the tool plays on, counts as: as
headphones the meeting has to become a clip, as speakers it must not. The Mac's sound is not
touched.

It needs BlackHole and sox (`brew install blackhole-2ch sox`), and a terminal that has
microphone access and is on the allow list. It refuses to run while the app is running: the
app would take the test's "tool" for dictation and record the room.

Two things it taught, worth knowing when testing by hand:

- **A program that only plays can count as using the microphone.** Core Audio marks a
  process as recording when it runs input on a device, and a player that opens a device with
  both outputs and inputs for both directions (sox does) is marked too. `say` and most apps
  play through an output-only path and are not.
- **A tool run from a shell belongs to the app the shell runs in.** `sox` started from
  Claude Code's shell was a holder of `com.anthropic.claude-code`.

## The nightly run and practice, without a voice

With the engines installed, both can be run on the Mac's own voice through the loopback
device, in a folder of their own and muted:

- **Practice:** a folder whose settings name the loopback as the input, then
  `SCHOOL_OF_VOICE_HOME=<folder> SCHOOL_OF_VOICE_ENGINES=<the real engines folder> SCHOOL_OF_VOICE_MUTE=1 school-of-voice practice think`,
  and `say -a "BlackHole 2ch" think` two and a half seconds later. "think" is clean; "sink"
  is only close, and the th is named. "directory" is clean; "tirectory" and "dilectoly" are
  not. "directly" passes for "directory": most of its sounds are the word's.
- **A word from a file,** with no microphone and no loopback:
  `say -o sink.wav --data-format=LEI16@16000 sink`, then
  `school-of-voice score sink.wav think pronunciada` and the same with `openpronounce`. The
  first says Almost and names the th; the second says Almost, names the th and that it heard
  an s.
- **The nightly run** works on whatever clips the folder has: `nightly`, then `report`.
- **Changing the engine:** in a folder that has scored clips, set `"scorer"` in its settings
  to the other engine and run `nightly` again. Nothing is transcribed, every clip is scored
  once more, `report` is the other engine's, and a third `nightly` finds nothing to do.
- **Another language:** set `"language"` in the folder's settings (`"de"`), make clips with
  a voice of that language (`say -v Anna`), and run `nightly`. The German clips are scored
  and an English one is dropped as "another language (en)"; `report` and `progress` are
  German's, and `progress en` still has what English had. A word from a file:
  `school-of-voice score sprechen.wav sprechen de`.

What this taught on 12-07, on the first four real clips:

- **The small Whisper model is not enough.** It heard "Opus" as "operas" and "directory" as
  "director", and those then scored as weak words. large-v3-turbo heard both.
- **Full precision beats 8-bit weights on Apple silicon:** 2.4 times real time against 1.4,
  and a word right that the 8-bit model got wrong.
- **faster-whisper 1.2.1 cannot decode with PyAV 19** (an argument PyAV dropped), so the
  sidecar reads the WAV itself and hands over samples.
- **The engine's main score lets a near twin pass.** "sink" for "think" scored 0.89. Its
  second question (`contrast`) gave 0.03. The second question is asked of every consonant.

And on 12-12, with the Mac's voices in eight languages, 40 single words each:

- **A language has a scale of its own.** The middle rating of a native voice was 0.92 in
  English and 0.84 to 0.88 in Spanish, French, German, Italian, Portuguese and Russian; the
  lowest tenth began at 0.88 in English and at 0.78 to 0.82 in the others. What a native
  gets is set for each language (`Scoring::native_level`).
- **A word judged in the wrong language is judged wrong.** The German voice's "sprechen" was
  91 as German and 75 as English, with three English sounds named to work on.
- **The voice matters for a single word.** The compact Spanish, Italian and Portuguese
  voices had 6 or 7 words of 40 rejected, each at a p, t or k that begins the word; a better
  Spanish voice had none, and the same words inside a sentence had one or none. Korean had
  16 of 40 rejected the same way, with one voice to try, and is not offered.
- **A model cache links to its large files.** The cache of the transcriber's library keeps a
  file of over a gigabyte in a folder of its own beside the models and puts a link in the
  model's folder. A copy of the model's folder alone has a link to nowhere, and the library
  then downloads the file again without a word: on a fast line that takes thirteen seconds
  and looks like a copy that worked. Whether a copy is whole is checked with the network
  off.
- **A voice of one language reading another is heard as its own.** German read by the
  French, Italian, Russian and Korean voices was taken for those languages and dropped. A
  person's accent is far milder than that, but how strong an accent can be before a clip is
  taken for the speaker's first language has not been measured.

And on 12-25, pinning version 1.6.0 of the first engine in place of 1.3.0, both run on the
same recordings:

- **The scale moved up a little, and less for speech than for single words.** The Mac's
  voices, 58 English words and 43 of each other language: the middle rating went from 0.92
  to 0.94 in English and from 0.84–0.89 to 0.87–0.90 in the others, the lowest tenth from
  0.87 to 0.89 and from 0.80–0.81 to 0.82–0.84. Portuguese and Italian gained most, and no
  longer need a line of their own. A week of real speech, 6,631 words scored by both:
  ratings a point higher, 12.5 % of the words weak against 14.7 %.
- **Fewer right words fail.** Of the single words by a native voice, Spanish went from 14
  called weak to 9, Italian from 8 to 1, Portuguese from 17 to 7, Russian from 7 to 4;
  German went from 3 to 5. A single word by a compact voice is still the hard case.
- **A made-up mistake by a voice of the Mac is a poor test.** Of 18 planted ones ("zis" for
  "this", "vindow" for "window") the newer version called 9 weak and the older 13, which
  looked like a loss. On the real speech the second question found a consonant said as its
  twin as often as before (th, w, v, r and l: 223 times by the older version, 227 by the
  newer). A voice told to say "zis" does not say what a learner says.
- **A library can report home.** ONNX Runtime 1.32.0 queued a report of the Mac for
  Microsoft at every start of the script
  (`~/Library/Application Support/Microsoft/ DeveloperTools/.onnxruntime`, written at the
  minute the night's run ended). Found by reading the engine's changelog, not by looking: a
  check of what the engine process writes outside the data folder, run in a scratch home,
  would have shown it.

And on 12-29, pinning version 2.0.0 of the first engine in place of 1.6.0. It listens with
another speech model, and its author warned that it tells natives from learners less well in
one English test (0.774, where it was 0.866; four natives). Both versions, by the app's own
script, on the same 1,108 recordings:

- **The ratings stayed, and the accent moved for everybody.** Natives who read 90.7 (90.2),
  natives in meetings 82.8 (82.8), the first person's eight days within 0.8 of a point of
  what they were. How native it sounds, in log odds, came out 0.6 lower for natives and
  learners alike, which would have taken 2.7 points off each of those days. It is given back
  as it comes in (`scale::native_odds`), and a day is then within a point.
- **It tells people apart as well as it did, by the accent.** Natives from Russians in the
  Speech Accent Archive 0.958 (0.964), in meetings natives from learners without a mistake
  by either; the accuracy alone a little less well, 0.849 (0.873). Among the Russians the
  accent still follows how young they came to an English-speaking country (0.61, 0.62
  before).
- **A word's verdict hangs on the moment a recording begins, by either version.** The same
  samples with 0 to 13 ms of the silence moved from the end to the beginning, 1,956 words:
  the strict verdict on 11 of 100 words changes with it (14 before), the everyday one on 2.
  Of a word by itself it is 23 of 100 (26). Upstream issue 27 is about this.
- **Of the words called weak, three of four are the same ones.** Of 8,155 of the person's
  words 9 of 100 are weak by either.
- **The other languages**, by the Mac's voices: the middle single word a point or so lower
  (0.86 to 0.89), as many called weak, sentences the same.
- **The model comes in the package.** Nothing is fetched when it first runs, and with the
  network denied and an empty home folder it scores and leaves nothing behind. Its memory is
  570 MB (640).

And on 12-30, version 2.1.0 in place of 2.0.0, before 2.0.0 was in a release. It listens a
second time, and a third, to a word whose probability is neither high nor low, and its
aligner no longer loads two models at once, which on a Mac could end the process. Both by
the app's own script, on the same 1,178 recordings:

- **The scale stayed.** Natives in meetings 0.827 by either, none of the 38 people there
  more than 0.8 of a point away; the first person's nine days within 0.2 of a point; how
  native it sounds within 0.04 in log odds, so `scale::native_odds` is as it was. Natives
  from Russians 0.960 (0.958) by the accent, 0.848 (0.849) by the accuracy. The other
  languages the same.
- **The everyday verdict is steadier, the strict one is not.** With the start of a recording
  moved by 0 to 13 ms, the everyday verdict changes on 1.1 of 100 words (2.2), the strict
  one on 12.0 (12.1); of a word by itself on 19.7 (20.1). The second listen is asked for by
  the everyday probability, and a word that is in doubt only by the strict rule is not heard
  again.
- **Somewhat fewer words are very weak in talk,** 2.3 of 100 (2.7), and as many are weak at
  all, 9.2 (9.3).
- **A sentence left in the middle keeps its words.** Of "Please open the window" said for a
  sentence of ten words, 2.0.0 took one word for said and 2.1.0 all four, and the last word
  before the stop is not pulled down.
- **It takes a fifth longer,** 25 times real time where it was 30, on a busy Mac. A reading
  is followed as fast as before, and a sentence is judged in 86 ms (80). Memory is 632 MB
  (615).

## Updating an engine

A newer version of an engine is pinned only after it has been held against the one in use,
in this order:

1. **Read what changed upstream** between the two versions: its changelog, and its notes on
   licenses, on settings and on what it downloads. What a library sends or fetches by itself
   is found there sooner than by looking.
2. **Score the same recordings with both:** `scripts/engine-compare.py OLD NEW` (the Mac's
   voices, made-up words; a few minutes). It prints what a fluent voice's single words rate
   in each language, where their lowest tenth begins, the right words called weak, and what
   each version wrote outside its models folder. Then `scripts/fit-scale.py FOLDER --write`,
   which scores the reference speakers with each engine as the app would (natives and
   learners in meetings, 2.3 GB to download once): `make check` says whether they are where
   they were on the app's scale, and `Scoring::native_level` is set so that they are. How
   native they sound is put on one footing before that, by the shift of the log odds between
   the two versions on the same recordings (`scale::native_odds`, and `SHIFT` in the
   script). For the other languages the level is set from what the first script prints.
3. **Score real speech with both,** in a copy of a data folder with its history copy turned
   off: its numbers, never its words, say what a person will see change (the share of words
   called weak, the ratings, how often a consonant is found said as its twin).
4. **Pin it:** the version in `scoring/pyproject.toml`, then
   `uv lock --upgrade-package NAME` in that folder, so that nothing else moves.
5. **Run the update** as a person's Mac will: a folder with the engines of the last release
   (`engines install` by that release's build), then this build's `engines`, which says what
   comes and how large it is, and the app started on that folder, which brings it in by
   itself. Look at what is left: the environment is built in place, so that one version of
   each package is in it, and `prepare` in the script removes the models nothing opens any
   more. A move to another Python (`.python-version`) is the one thing that leaves the older
   one behind, 72 MB in `engines/python`: it is to be removed in that change.
6. **Say it:** a line in the changelog with what changes in the numbers, and in the release
   notes' first lines the engine and the size of its download (docs/RELEASING.md).

## Made-up speech, for pictures and demonstrations

A picture of the app shows what was said, so pictures for the README, the info page or a
demonstration are made of a data folder of made-up speech, never of a person's own:

```sh
cargo build -p school-of-voice
scripts/demo-data.py target/demo-home
SCHOOL_OF_VOICE_HOME="$PWD/target/demo-home" \
  SCHOOL_OF_VOICE_ENGINES="$HOME/Library/Application Support/School of Voice/engines" make run
```

`scripts/demo-data.py` has one of the Mac's English voices say three weeks of dictation,
with a learner's usual slips written into some words ("sink" for "think"), fewer from week
to week; puts each recording in with `import`; and has the real engines transcribe and score
all of it with `nightly`. What the windows then show is what the engines made of that
speech, but for three things it writes by hand, as the app would have written them: days of
practice for a few words, a few bookmarks, and the rating of each day, which is a learner's,
with a last weekend under the rest (a voice made by a program has no accent and is at 100
every day, and a chart of that shows nothing). It has a short text read into the Practice
page twice, yesterday and a quarter of an hour ago, and leaves some clips of today waiting.
It needs the engines installed, takes some minutes, and empties only a folder it made
itself.

The recordings in that folder are of a system voice. Apple's license for macOS (2F) lets the
system voices be used while running macOS and for a person's own, non-commercial projects,
and for nothing else: a picture of the folder can be shown, and its sound, like that of the
Mac's voice saying a word, is left out of anything published. For a demonstration that is
heard, `--speaker` has a command say the lines in a voice that may be published, a person's
own or one whose license allows it:

```sh
scripts/demo-data.py target/demo-home --speaker 'my-voice -f {lines} --lines -o {folder}'
```

The pictures that are published are taken by `scripts/picture.sh`, which opens a copy of the
app as an app with a place in the Dock, so that the window has the keyboard (a window behind
others has gray buttons and no glass on its toolbar), and photographs it with
`screencapture`:

```sh
make sign
export SCHOOL_OF_VOICE_HOME="$PWD/target/demo-home"
export SCHOOL_OF_VOICE_ENGINES="$HOME/Library/Application Support/School of Voice/engines"
scripts/picture.sh docs/assets/summary.png window 0 --press Week --light --height 788
scripts/picture.sh docs/assets/word.png window 12 --light --height 788
scripts/picture.sh docs/assets/practice.png window 1 read:1:4:5 --light --height 788
```

For the Practice page as it is for a text of one's own, the search argument is `own`, and
`own:TEXT` for the page once `TEXT` was typed into its box (the text goes in by the call the
keyboard makes, so the picture also shows that the page hears of typing). For the page in
the middle of a reading, it takes `read:R:S:W`: the language's reading `R`, at its sentence
`S`, with the first `W` words of that sentence said well, and the sentences before it as
they were last read in the folder (`school-of-voice read` reads them into it):

```sh
school-of-voice window reading.png 1 read:0:3:4 --light
```

For a word's page with the result of a try, it takes `tried:FILE`, a recording (16 kHz mono
WAV) scored as a try of the word, or `said:FILE`, as a try of its first sentence. The engine
chosen scores it and nothing is kept:

```sh
say -o think.wav --data-format=LEI16@16000 think
school-of-voice window tried.png 16 tried:think.wav --light
```

The terminal it is run from needs the permission to record the screen. The pictures of the
README are PNGs 1520 pixels wide (`sips --resampleWidth 1520`), with the shadow under the
window faded out in 36 pixels, so that the words under a picture stand close to it, and the
website's are the same pictures as WebP in full size. On a phone it shows the page without
the sidebar (`docs/assets/phone`), cut from a window of `--width 680 --height 860`. The
accent in a picture is blue, as on most Macs: the copy has that setting for itself. The
third picture of the website is a film (`practice.mp4`, with one for the dark and two for a
phone): the Practice page of a test copy with the loopback device for its microphone, a
Mac's voice reading into it (`say -a "BlackHole 2ch"`), and `screencapture -v` on the
window. It has no sound, since Apple does not allow its voices to be published. The app
itself has to be closed meanwhile: it would take the reading for dictation. The seconds
between the button and the first word are cut out. The film is a rectangle of the screen, so
outside the window's round corners it has the desktop: in the light one that is painted over
with the window's own color.

## Checking the report by hand

- [ ] **Open School of Voice** in the menu shows the Summary, on the stretch that has come
      since the window was last opened (the day the same day or the day after, the week up
      to a week later). The sidebar is Summary, Practice and Bookmarks (each with a symbol),
      then **Words to work on**, twenty at most, the one that comes out right least often
      first, each with its percentage, and **Sounds**, each with its percentage, and can be
      dragged wider. Opening the app again from the Finder shows the same window, on the
      same row.
- [ ] With a list longer than the window, the three places stay in sight while the rest
      scrolls, and the arrow keys go from one part into the other.
- [ ] The words and sounds of the sidebar stay as they are while the Summary goes to another
      stretch, and the headings say, under the pointer, which seven days they are of.
- [ ] With clips that wait, the sidebar's foot counts them (**3 recordings**) with **Score
      Now** beside it on one line, under a hairline that runs from edge to edge; pressed,
      the foot names the clip in hand, and both are gone when none waits. A line too long
      for that (the engines are not installed) has its button under it.
- [ ] The window cannot be dragged wider than the widest sidebar and its column of text, and
      the green button does not take the whole screen. Dragged wider or narrower, the page
      follows and the sidebar keeps its width; a row of a list of words is no wider than 680
      points.
- [ ] **Search** (⌘F): typing puts words and sentences in the sidebar; a sentence whose
      match is not among its first words is shown from the word before it, after "…", with
      the whole sentence under the pointer, and says where and when it was said on a second
      line; a word never weak still has a page with its sentences; a sentence's page names
      the app and the time once, under its title, and plays it with the ones around it;
      clearing the field brings the list back.
- [ ] **Back and forward** (⌘[ and ⌘]) go through the pages visited, across searches, and
      are gray when there is nowhere to go.
- [ ] **Make Text Bigger and Smaller** (⌘+ and ⌘-, in the View menu; the toolbar has no
      control for it) change the page and not the sidebar, and are kept after a quit.
- [ ] The bookmark beside a word's name fills, the word's row in the sidebar gets the mark,
      and the word is on the **Bookmarks** page with the same number as in the sidebar; a
      click on it there opens its page. Taken off, the mark goes and the word leaves that
      page.
- [ ] A word's page: the sound to work on is heavier and underlined in the word's sounds;
      under them **Record**, **Mac's Voice** and **In Your Speech**, and **Best Try** after
      a first try. Each that sounds shows a stop from the moment it is pressed until its
      sound ends, the Mac's voice at its first use too. The sound to work on has a mark that
      leads to its page when it is in the sidebar. No button of the page or of the sidebar's
      foot is glass.
- [ ] A try at the word alone (**Record**, or ⌘R): the button turns to a red Stop, the other
      microphones and all that plays are off, "Listening" and the five marks stand beside it
      and light with the word, the try ends by itself after the word (or at Stop),
      "Scoring…" shows, and the result opens under the buttons: a dot and a word, with no
      number, the sounds that were off, and how each of those is made, for two sounds at
      most. **This Try** beside the result plays the try back. Nothing is recorded as a clip
      meanwhile. **Best Try** plays the best one.
- [ ] A try at a sentence: it ends after a second and a half of silence or at Stop, a pause
      inside the sentence does not end it, and the result opens under the sentence in one
      line: how the word came out, and the other weak words by name and underlined ("Right
      this time, but wait was weak"). Of a stretch of several sentences only the one around
      the word is asked for, and the rest is dimmed. The day gets its mark in the chart; the
      word's rating and best try do not change. `score-line FILE WORD LINE` does the same on
      a recording.
- [ ] (After `engines use openpronounce`, for this one and the next.) With an engine chosen
      that is not installed, Settings shows a row under it with Install; pressed, the row
      names the steps beside a spinner and goes away when the engine is there. With the Mac
      offline the row says in red that uv could not be downloaded and offers Try Again.
- [ ] With the other engine chosen in Settings while the report is open: a day it has not
      scored, the Summary while it has no history and a word it has not rated go on showing
      the first engine's numbers, each with a line that says whose they are; the foot offers
      Install or to score the clips that wait, and the next practice try carries the other
      engine's name.
- [ ] **Summary**, at the top of the sidebar: the chart of speech changes with Day, Week,
      Month and Year, each ending with the newest day that has a score whatever day of the
      week or the month it is, and goes to the stretch before and after (the arrows, or
      **Earlier** and **Later** in the View menu), and **What Changed** under it follows:
      the words that moved since the stretch before, the furthest first, each with the share
      that came out right, a block for each time it was said, and what the share is up or
      down from. **Show More** goes on to the others, the lowest percentage first. On
      **Day** the words are the ones that came out weak on that day. Under them are the apps
      the speech came from and, with **Set Up…**, the apps that had the microphone and were
      not recorded. The pointer over a bar says its day in full. A row is lit under the
      pointer; a click anywhere on it opens the word's page from its top, with Summary still
      chosen in the sidebar, and Back returns to the list where it was left. In dark mode
      nothing is drawn in black on dark.
- [ ] A word that was said or practiced in the last 30 days ends with a chart of them: for
      each day it was said a stack of strips, one for each time, green for the ones that
      came out right and outlined in red for the others, as high on every word's page (a
      word said more than 21 times on a day has 21 at the most, in proportion, and a number
      over every day), and an outline of a microphone under each day it was practiced, in a
      row called **Practiced**, today's appearing with the first try, or with the first
      sentence read after **Practice These Sentences**.
- [ ] A word with more than four sentences has three and **Show 2 More**; **Practice These
      Sentences** opens Practice with all of them, in the page's order.
- [ ] **Practice**: the way and the reading are the ones last chosen, after a quit too. The
      microphone opened and closed moves no line of the text; while it is open the marks
      beside it light with the voice, three or four of the five, and do not flicker with its
      syllables, and after four seconds of silence from the start the line beside it says
      "Nothing heard yet", until something is. Of a text of one's own the box gives way to
      its sentences, and **Edit Text** brings it back with the text in it; with nothing
      written the microphone cannot be pressed.
- [ ] Five minutes after the last try or session the engines are gone
      (`ps -axo rss,command | grep sidecar.py` lists none), the window still open, and the
      next try starts them again. A microphone that is open keeps them.
- [ ] With no engine installed Practice asks for it and has **Install**; the foot of the
      sidebar does not say it a second time.
- [ ] A first start (`SCHOOL_OF_VOICE_HOME` of an empty folder, signed build): macOS does
      not ask for the microphone until **Allow…** is pressed.
- [ ] A sound's page lists the words with it, each with its percentage; a click on one opens
      the word's page with the sound still chosen in the sidebar, and Back returns to the
      sound.
- [ ] The word out of the clip, a sentence played and a try played back are as loud as the
      Mac's voice.
- [ ] ⌘W closes the window, ⌘Q quits, text on the page can be selected and copied.
- [ ] With VoiceOver every button says what it does.

## Checking Settings by hand

- [ ] **Settings…** in the menu opens the window on General; ⌘, does the same while the
      report is in front. The toolbar changes panes, and the window takes each pane's height
      with its top edge where it was.
- [ ] A switch, a pop-up and the time each keep what they were set to after the window is
      closed and opened again, and after the app is quit and opened again.
- [ ] A new time for the nightly run (Scoring): the log says "nightly run scheduled" with
      it.
- [ ] A Bluetooth headset put on while the Recording pane shows: the row under the meetings
      names the headset, its pop-up says Headphones, and the line says a meeting would be
      recorded. Taken off, the row names the Mac's speakers and has no pop-up.
- [ ] The menu bar glyph has the color of the items beside it in all four forms, over a
      light wallpaper and over a dark one.
- [ ] **Show in the Dock**: the icon appears at once and the Settings window stays in front;
      a click on the icon opens the report; turned off, the icon goes and the Settings
      window is still in front. After a quit and a launch the Dock is as it was set. In the
      Dock, About is in the app's menu and not in the menu bar item's; out of it, it is in
      the item's menu.
- [ ] **Open at login** turned on: School of Voice is listed in System Settings, General,
      Login Items & Extensions, and after logging out and in the menu bar item is there with
      no window. Turned off there, the switch is off the next time Settings comes to the
      front.
- [ ] The menu's **Pause** opens on three lengths; while paused it is **Resume**.
- [ ] **Show in Finder** on Storage opens the folder of the clips.
- [ ] **Check Now** on General turns into a spinner, and the row says what came of it; with
      a newer version out, the offer is a sheet on Settings. The menu bar item's menu has no
      entry for it; with the app in the Dock, the app's own menu has **Check for Updates…**,
      whose answer is a sheet on the School of Voice window.
- [ ] The School of Voice window opened with a newer version out and closed at once: nothing
      comes up over other apps, and the offer is there when the window is opened again.
- [ ] **Keep a copy in iCloud Drive**: macOS may ask once for iCloud Drive; then a
      `history-….json` is there in `School of Voice` in the Finder. Refused, the row says in
      red where to allow it. **Clear…** asks first, and with a copy kept removes the files
      too, the other Macs' among them.
- [ ] Two Macs with the copy turned on in one iCloud account, both spoken on during a day:
      after both have scored it, the Summary of that day is the same on both, with the hours
      of both, and there are two files in `School of Voice`.
- [ ] With VoiceOver each control reads its row's title, and what there is to know of it as
      help, which is under the pointer too.

## Checking capture by hand

What the tests cannot cover is the real microphone and real dictation. With a signed build
(`make run`), or `capture` in a terminal:

- [ ] Pressing Dictate in an allow-listed app starts a clip; stopping dictation ends it.
      `clips` shows it; `export` plays back what was said, without the silence around it.
- [ ] A Zoom or FaceTime call produces no clips; the menu says "Not recording while … is in
      use" and the glyph is the ring with a slash in it.
- [ ] With **Record my side of meetings** on (Settings, Recording) and a Bluetooth headset
      on, a meeting in a browser is recorded: the menu says "Recording your side of a
      meeting in …", and the clip has one voice in it.
- [ ] Taking the headset off in the meeting ends the recording; the menu says "Not recording
      in … while the sound is on speakers". Putting it back on starts the next.
- [ ] Headphones in the Mac's own jack are not known by themselves: their row says Speakers
      until **Headphones** is chosen, says Headphones when they are plugged in again, and
      the Mac's own speakers offer no choice.
- [ ] A FaceTime call is not recorded with meetings on and the headset on, and FaceTime has
      no switch in Settings.
- [ ] In a meeting that is being recorded, bringing Telegram (or another call app) to the
      front does not end the recording. Dictating into Telegram is not recorded ("Not
      recording while Telegram is in use"), and going to Notes with the dictation tool still
      listening starts a recording there without the tool being started again.
- [ ] Each clip row has its file, start, length and bundle ID.
- [ ] `purge` deletes a clip file dated more than the retention back (`touch -t`).
- [ ] CPU time does not grow while the microphone is unused (`ps -o time -p <pid>`).
- [ ] The microphone question names School of Voice, and no Python process runs.

`mic` is the first thing to run when a tool is not picked up: it shows the process that
holds the microphone for that tool, which is the ID the lists need. The system's dictation
runs in a process of its own that has changed between macOS versions; the defaults in
`policy.rs` are to be checked against what `mic` shows.

## Layout

See [ARCHITECTURE.md](ARCHITECTURE.md), "The parts".
