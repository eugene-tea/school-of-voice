# Contributing

Pull requests are welcome. They go to `dev`, where the work happens, a commit at a time.
`master` holds one commit per release and shares no history with `dev` (see
[AGENTS.md](../AGENTS.md)). So:

- When you fork, untick **Copy the default branch only** if it is offered, so your fork
  has `dev`.
- Make your branch from `dev`, and open the pull request against `dev`.

A few things keep pull requests easy to take.

**The rules the app keeps.** [AGENTS.md](../AGENTS.md) lists them. The ones a change runs
into most often:

- **Zero interference.** Nothing new shows, plays or asks anything during the day, and
  nothing runs while no dictation is going on.
- **Fully local.** No new network connection. No recording, transcript or sentence leaves
  the data folder.
- **A week, three at most.** Anything derived from what someone said is removed by the
  purge, in the same change that adds it, with a test.
- **Other people are not recorded.** A change to what is recorded comes with a test for
  the call case.

**Building and testing.** [DEVELOPMENT](../docs/DEVELOPMENT.md) covers the build, the
subcommands and the tests; [ARCHITECTURE](../docs/ARCHITECTURE.md) how the code is laid out.
Before a pull request:

- `make check` passes (unit tests and clippy; CI runs the same).
- Test runs use `SCHOOL_OF_VOICE_HOME`, never your real data folder, and nothing of your
  own speech goes into the repository: no clips, transcripts, logs or screenshots.
- A line in [CHANGELOG.md](../CHANGELOG.md) under Unreleased, in plain words a user would
  understand.
- Anything new on screen works with VoiceOver, from the keyboard and without colour
  ([ACCESSIBILITY.md](ACCESSIBILITY.md)); `school-of-voice voiceover` checks the names.

For anything big, open an issue first so we can agree on the shape before you build it.
