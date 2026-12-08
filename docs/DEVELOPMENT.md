# Development

## Build

Rust and the Xcode Command Line Tools. `rust-toolchain.toml` pins the Rust version; rustup
installs it on the first `cargo` run here. No C toolchain beyond what the Command Line Tools
bring, no cmake, no Node.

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

## The subcommands

The binary is the app when run with no arguments, and a tool otherwise
(`school-of-voice help`). From a build:

```bash
cargo run -p school-of-voice -- mic
```

| | |
|---|---|
| `mic` | Who has the microphone now and on every change, the app in front, and whether that moment would be recorded and why. Records nothing, needs no permission. |
| `capture` | Runs the capture service in the terminal and prints what it does. Records under the terminal's microphone permission. |
| `clips [N]` | The newest clips: ID, start, length, status, app, file. |
| `export ID FILE` | A clip as a WAV file. |
| `purge` | Removes what is older than the retention, now. |
| `devices` | The input devices. |
| `paths` | Where the data and the logs are. |
| `glyph DIR` | Draws the menu bar glyph's three forms into `DIR` as PNG files, 16 pixels to the point, for looking at them larger than the menu bar shows them. |

## Environment

- `SCHOOL_OF_VOICE_HOME=<folder>`: data in `<folder>`, logs in `<folder>/logs`. Use it for
  every test run, so a person's real clips are never touched.
- `SCHOOL_OF_VOICE_NO_PROMPT=1`: the app does not ask for the microphone at launch.
- `RUST_LOG=debug`: more in the log.

## Tests

`make check` runs everything that needs no microphone:

- **core**: the schema, settings, the rules (`policy.rs`), the purge, the resampler (level,
  alignment, what would fold back), the speech detector, Opus round trips, and the capture
  service driven step by step with a fake microphone (`capture.rs`: dictation becomes a clip
  with its details, a call produces none, pauses, long recordings, a failing device).
- **platform-macos**: reads the real audio system's process list (no microphone is opened)
  and traces processes back to apps.
- **app**: the menu's contents and wording for every state, and the glyph's geometry.

## Checking capture by hand

What the tests cannot cover is the real microphone and real dictation. With a signed build
(`make run`), or `capture` in a terminal:

- [ ] Pressing Dictate in an allow-listed app starts a clip; stopping dictation ends it.
      `clips` shows it; `export` plays back what was said, without the silence around it.
- [ ] A Zoom or FaceTime call produces no clips; the menu says "Not recording while … is in
      use" and the glyph is five dots.
- [ ] Each clip row has its file, start, length and bundle ID.
- [ ] `purge` deletes a clip file dated more than 7 days back (`touch -t`).
- [ ] CPU time does not grow while the microphone is unused (`ps -o time -p <pid>`).
- [ ] The microphone question names School of Voice, and no Python process runs.

`mic` is the first thing to run when a tool is not picked up: it shows the process that
holds the microphone for that tool, which is the ID the lists need. The system's dictation
runs in a process of its own that has changed between macOS versions; the defaults in
`policy.rs` are to be checked against what `mic` shows.

## Layout

See [ARCHITECTURE.md](ARCHITECTURE.md), "The parts".
