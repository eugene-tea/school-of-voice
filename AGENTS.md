# Working on School of Voice

Notes for anyone changing this code, people and coding agents alike.

## Where things are

- [README.md](README.md) is the short page a visitor reads first;
  [docs/GUIDE.md](docs/GUIDE.md) is a short page for looking things up: what someone using
  the app needs to know and cannot see on its screens. A change goes into the guide only if
  a person has to be told of it, and into the README only if it belongs in its few
  paragraphs. What a screen does in full is in ARCHITECTURE.
- [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md): how the app is built and the rules the code
  keeps (the parts, the threads, how capture decides, storage and retention, the one call
  outside the SDK).
- [docs/DEVELOPMENT.md](docs/DEVELOPMENT.md): build, the subcommands, the tests, checking
  capture by hand.
- [PLAN.md](PLAN.md): what is still to do, and the open questions.
  [CHANGELOG.md](CHANGELOG.md): what is done.
- [docs/RELEASING.md](docs/RELEASING.md): signing, notarizing and publishing a release.

They are spelled as the app is, in American English.

## Branches

- **`dev`** holds all the work, a commit at a time. Pull requests go to `dev`. CI
  (`make check`) runs on every push to it and on every pull request.
- **`master`** is for releases, and the branch GitHub shows first: one commit per release,
  with dev's files at that release and its CHANGELOG section as the message, tagged `vX.Y.Z`
  (annotated) with a GitHub release and the DMG. It shares no history with `dev`;
  `scripts/master-commit.sh` writes its commits, and between releases can give it a change
  to the repository's own pages (`.github`). Nothing reaches `master`, a tag or a release
  except on the maintainer's word, after they have read the release notes.
- Versions: a change users can notice bumps the minor; a patch is for fixes that change no
  behavior. A patch that cannot wait for the rest of `dev` is released from a branch
  `patch-X.Y.Z`, cut from the released commit, with the fix picked from `dev`
  ([docs/RELEASING.md](docs/RELEASING.md), "A patch").

## Rules

- **Zero interference.** Nothing new may show, play or ask anything during the day, and
  nothing may run while no dictation is going on. No polling while idle. Nothing is scored
  because the app or the Mac has just started: a night that was missed waits for the next
  one or for **Score Now**. A newer version is said in a sheet on the window a person
  opened, never over anything else, and never goes in while they are being recorded. What
  the app says in answer to something done in a window is a sheet on that window
  (`alert.rs`).
- **Fully local.** The app makes no network connection outside the downloads of engines and
  models (uv, the tool that installs them, among them), which a person starts, and the check
  for a newer version: one request to GitHub that carries nothing of the person or the Mac,
  made when they open the window, at most once a day, and not at all once they turn it off.
  A newer version is downloaded only on their click, and that click is for all of it: a
  version comes with the engines it pins, and where an earlier version's are installed it
  brings them up to date when it first starts, without a second question (what differs is
  fetched, never the transcriber's model again). A first install of the engines is always a
  click of its own. No recording, transcript or sentence is ever written outside the data
  folder. The one thing that may be is the history's copy (a file for each of the person's
  Macs, numbers and words), into the person's own iCloud Drive, and only while they have
  turned it on.
- **A week, three at most, for recordings and for what was said.** The retention is there so
  that nobody who gets at the disk finds months of someone's speech on it. Audio, a
  transcript, a sentence, and anything that tells what was said, gets a row in the purge
  (`crates/core/src/retention.rs`) and a test there, in the same change that adds it. It
  goes after a week unless the person chose otherwise, and never stays longer than three
  (`MAX_RETENTION_DAYS`). The history (`crates/core/src/history.rs`) is the one exception,
  and stays one: a word, its language, a day and numbers, never audio, a sentence, an app or
  a time of day; only for words that gave trouble, were practiced or were bookmarked; only
  while the person keeps a history; and cleared by them whole. (The bookmarks are the
  person's own list and are theirs to take off.) Anything new that is to outlive the week
  goes through the history, with a test that clearing takes it.
- **Statistics are for life.** When someone spoke, for how long and how it came out are
  numbers that say nothing of what was said, and are what is worth looking at over years.
  They are not lost to the retention: a day's and an hour's (`day_totals`, `hour_totals`)
  name no word and no app, and are kept whatever is set, until the person clears their
  history. A chart is never taken away because recordings were deleted: whatever it is made
  of is counted before they go. The data folder is in no backup, because of the recordings,
  so the history's copy, and whatever other place a copy is ever kept in, holds every
  statistic there is: a new one goes into it in the change that adds it. A person is one on
  however many Macs they speak: each Mac counts what it heard into its own tables and writes
  only its own file, what the others counted is kept beside it, and what is shown is the sum
  (`history::of_every_mac`), with a test for a day that two of them heard. A new number is
  collected from the day it can be, before there is a chart for it, because what was not
  collected cannot be shown later.
- **Other UIs will follow.** Where a person stands (the report, the history's `Standing`) is
  worked out in `crates/core` as plain data that can be written as JSON; a UI words it and
  lays it out, and decides nothing.
- **The scale is the app's, and engines are fitted to it.** What a person sees (what 100 is,
  the colors, what ten points are worth) is settled by the app and does not change with an
  engine, its version or the language. An engine's own number is kept as it is and turned
  into the app's in one place in the core (`crates/core/src/scale.rs`), by a fitting
  measured on the same recorded speakers for every engine, natives and learners, and never
  where it is shown. A new engine, or a new version of one, is measured on them before it is
  pinned: a person's score may move by a point or two and not from the seventies to the
  eighties. An engine that lacks something the scale needs (OpenPronounce hears no accent)
  has that part measured by another. A person is held to what natives manage who do the
  same, talking or aloud (`Manner`), by the score and by what makes a word weak, and it does
  not matter on which page. A stricter rule is measured on natives doing it before it is
  used.
- **Never one engine only.** People are offered one (`ScorerKind::OFFERED`): Settings and
  the website speak of no choice, and the guide says how to make it by a command. The second
  is kept in working order, in the tests and in use, so that nothing comes to depend on
  there being one: no engine's name, scale or quirk is assumed outside its own part
  (`Scoring`, `ScorerKind`, its script). What one engine can do and another cannot is asked
  of it (`ScorerKind::follows`). When either gets better it is measured again, and may be
  offered again.
- **A number names its language and its engine.** Everything scored or kept is keyed by both
  (`Scoring`, `crates/core/src/language.rs`), and nothing of one language is counted into
  another. What differs between languages (the words of grammar, a fluent voice's rating,
  the voice that models a word) is asked of `Language` or `Scoring`, and never written for
  English where it is used. A new table or query of scores takes a `Scoring`, with a test
  that another language's rows stay out.
- **Other people are not recorded.** A change to the lists or to the verdict
  (`crates/core/src/policy.rs`) comes with a test for the call case.
- **The core stays portable.** `crates/core` reaches the OS only through the traits of
  `crates/platform`. No `cfg(target_os)` in the core.
- **Upstream engines, not forks.** Scoring logic is never ported or copied into this repo.
- **The AGPL engine stays outside.** OpenPronounce is never bundled, linked, or put into the
  first install (`scoring/uv.lock`). It has its own project (`scoring/openpronounce/`), is
  downloaded only when a person asks, and runs only as its own process. It is never asked
  for anything that would send speech or text off the machine.
- **`make check` is clean** before every commit: unit tests and clippy.
- **Nothing private in the repo:** no clips, transcripts, logs or screenshots of someone's
  screen. The log says what the app did, never what was said. Test runs use
  `SCHOOL_OF_VOICE_HOME`, never a person's real data folder.
- **Accessibility:** anything new on screen gets a name for VoiceOver, a way to reach it
  from the keyboard, reads without color, and follows Reduce Motion. After a change to a
  window, `school-of-voice voiceover` lists what VoiceOver is given and fails on a control
  without a name; [.github/ACCESSIBILITY.md](.github/ACCESSIBILITY.md) says what works and
  is kept true.
- **Standard look:** standard controls, system fonts and dynamic system colors only, laid
  out as the Mac's own apps lay them out (the Dictionary, Mail's sidebar). Glass is the
  system's, on what floats over a page (the toolbar, the sidebar): no button set in a page
  or on the sidebar is given it. A page of the report is set as a dictionary sets an entry:
  what is read on it is in the system's serif face (the page's title, a word, a sound, a
  sentence, how a sound is made, what a try came to), and its labels, controls, numbers and
  notes are in the system's plain face, as is every other window.
- **A screen explains itself.** A sentence on a page is the person's words, how a sound is
  made, or how things stand. One that says how to read a mark or what a button does is a
  fault of the mark or the button: mend that (name the line on the line, the button by what
  it does), and what is left to know is the control's help, under the pointer and to
  VoiceOver.
- **Comments say why, not what,** and never what things used to be.
- **CHANGELOG** gets a line under Unreleased for every change a user would notice, in plain
  words.
