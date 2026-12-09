# Working on School of Voice

Notes for anyone changing this code, people and coding agents alike.

## Where things are

- [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md): how the app is built and the rules the code
  keeps (the parts, the threads, how capture decides, storage and retention, the one call
  outside the SDK).
- [docs/DEVELOPMENT.md](docs/DEVELOPMENT.md): build, the subcommands, the tests, checking
  capture by hand.
- [PLAN.md](PLAN.md): what is still to do, and the open questions.
  [CHANGELOG.md](CHANGELOG.md): what is done.

## Branches

- **`dev`** holds all the work, a commit at a time. Pull requests go to `dev`. CI
  (`make check`) runs on every push to it and on every pull request.
- **`master`** is for releases: one commit per release, tagged `vX.Y.Z`. It does not exist
  before the first release.

## Rules

- **Zero interference.** Nothing new may show, play or ask anything during the day, and
  nothing may run while no dictation is going on. No polling while idle.
- **Fully local.** No network connection outside the downloads of engines and models, which
  a person starts.
- **Seven days.** Anything derived from what someone said gets a row in the purge
  (`crates/core/src/retention.rs`) and a test there, in the same change that adds it.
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
- **Accessibility:** anything new on screen gets a VoiceOver label, reads without colour,
  and follows Reduce Motion.
- **Standard look:** standard controls, system fonts and dynamic system colours only.
- **Comments say why, not what,** and never what things used to be.
- **CHANGELOG** gets a line under Unreleased for every change a user would notice, in plain
  words.
