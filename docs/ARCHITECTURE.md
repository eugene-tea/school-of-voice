# How School of Voice is built

## What it does, in one loop

1. **Workday: capture only.** While another app is using the microphone for dictation,
   record alongside it, cut the silence, keep an Opus clip tagged with the app the words
   were for.
2. **Night: process.** Transcribe each clip, drop what the transcriber was unsure of, score
   the rest with a pronunciation engine, delete what is older than the retention (a week).
3. **Morning: optional practice.** A report of the few things worth working on, the person's
   own clip beside the Mac's voice, a new try scored on the spot.

## The rules the code keeps

- **Zero interference.** Nothing is shown, played or asked during the day. Daytime work is
  saving clips and nothing else: no transcription, no scoring, no model in memory. While no
  dictation is going on the app sleeps: it does not poll. The engines run at night at
  background priority, and during the day only when a person asks: for a practice try, on
  the Practice page while its microphone is open, or with the button that scores the clips
  that wait.
- **Delayed review.** All analysis runs at night; practice is optional.
- **Fully local.** Audio, transcripts and sentences never leave the Mac. The network is for
  downloading engines and models (and uv, which installs them), on request, and for nothing
  else: for every run but the install the engine process is told to stay offline, and
  refuses a model that is not on the disk. (That is the engines' own offline switch, not a
  block by the system.) ONNX Runtime, which runs the pronunciation model, would report its
  use to Microsoft from each process that loads it; the script sets `ORT_DISABLE_TELEMETRY`
  before anything is imported, and a test holds that it does for every lock that has the
  library. The one thing that can leave is the history's copy, a file of words and numbers
  that the app writes into the person's iCloud Drive once they turn that on; the app makes
  no connection for it. Apart from the engines that come with a version a person put in
  (below, "The engines"), the one connection no click of the moment asked for is the check
  for a newer version (`updates.rs`): a request to GitHub that names the app and its version
  and nothing else, when the window is opened, at most once a day, unless turned off.
- **Short retention.** Clips, transcripts, word scores, practice attempts and the recordings
  of best tries are deleted after a week (`DEFAULT_RETENTION_DAYS`). A person can shorten
  that, or lengthen it to two or three weeks and no further (`MAX_RETENTION_DAYS`); whatever
  the stored value says, the purge keeps nothing longer. What stays is the history (below):
  numbers, kept until the person clears them. The files are the ground truth: a clip file
  older than the retention goes whether or not the database knows it. Only recordings the
  app wrote go, through no link: a folder of someone's that is linked into the data folder
  is theirs. The purge runs at the start, every six hours, whether something is being
  recorded or not, and at once when less is to be kept; one the database could not finish,
  because another connection was reading, runs again in five minutes. A recording stamped by
  a clock that ran ahead goes a retention from when that shows. The data folder is kept out
  of backups, and deleted rows are overwritten (`secure_delete`), not left in the database
  file's free pages.
- **Other people are not recorded.** Call apps and browsers are blocked by default, by who
  holds the microphone and by what is in front. A person's own side of a meeting is recorded
  unless they turned that off, and only while the sound is on headphones, where the
  microphone hears nobody else.
- **Upstream engines, not forks.** Pronunciation engines are pinned upstream packages behind
  a `Scorer` trait. Their scoring logic is never ported or copied. The one under the AGPL is
  never bundled either: a person downloads it, and it runs as a process of its own.
- **Portable core.** Everything that is the same on every OS is in `crates/core`, written
  against the traits of `crates/platform`. An OS adds implementations of those traits and an
  app of its own with a native UI; it does not touch the core.
- **Lean install.** The app is a few megabytes. Engines and models are downloaded when a
  person asks for them, not shipped.
- **Nothing private in the repo or the log.** No clips, no transcripts. The log says what
  the app did (a clip of so many seconds was kept), never what was said, nor in which app.

## The parts

```
app/macos            the macOS app: AppKit through objc2, and the subcommands
  main.rs              where it starts: the app, a subcommand, or the helper of an update
  status_item.rs       the menu bar item and its menu
  glyph.rs             the menu bar glyph, drawn in code
  icon.rs              the app icon, drawn in code (`make icon` makes its files of it)
  about.rs             the About panel: AppKit's own, with the version and the build
  look.rs              a window as a picture, light or dark, and what it hands to VoiceOver
  app.rs               NSApplication, the capture service's handle, the nightly timer
  report_window.rs     the report window: its state, what it is told to do, practice
  report_window/       list.rs (the sidebar's two tables), page.rs (the page laid out),
                       parts.rs (the pieces both are built of), row.rs (a row that is
                       clicked), weak.rs (the underlined words of a line, which answer the
                       pointer), heard.rs (the marks of an open microphone)
  report_model.rs      what the window says, as plain data and plain words
  chart.rs             a chart: bars, or a strip for each time a word was said, and the blocks
                       of a word's row, drawn from plain data
  dates.rs             a day and a time of day, written in the order of the Mac's region
  settings_window.rs   the Settings window: a toolbar of panes
  form.rs              that window's rows: a title, an explanation, a control
  apps.rs              the apps on this Mac, for that window to list
  names.rs             an app's name, by its bundle ID
  alert.rs             an alert as a sheet on a window, and the keys that answer it
  sound.rs             playing a stretch of a clip; the Mac's voice
  practice.rs          a practice try: record a word or a line, score it
  session.rs           the Practice page's microphone: speech cut at its pauses, each
                       stretch kept and scored while the next is said; or a text on
                       the page followed while it is read
  engines.rs           where the engines are on this Mac, and starting the nightly run
  uv.rs                uv, which installs them: one build of it, downloaded
  history_copy.rs      the history's copy in iCloud Drive
  mic_access.rs        asking for microphone access, and reading whether it was given
  login_item.rs        opening at login: asking macOS for it, and reading whether it is on
  updates.rs           a newer version: when GitHub is asked, what the window says, the install
  log.rs               the log: a file a day
  cli.rs               the subcommands
crates/core          the same on every OS
  capture.rs           the capture service: when to record, and recordings into clips
  policy.rs            the allow, dictation and block lists; the verdict on a moment
  audio/               resample to 16 kHz, find the speech, cut the silence, Opus in Ogg
  engine.rs            the engines as traits; the process that runs them; the install
  nightly.rs           the nightly run: clips to transcripts to scores
  report.rs            a day's scores sorted into levels
  scale.rs             the app's own scale, and an engine's numbers put on it
  search.rs            a word or a phrase among the scores and the transcripts
  session.rs           what is said into the Practice page: clips of the app's own, left
                       out of speech
  reading.rs           a text read aloud on that page: its sentences, where one ends,
                       what of the sound is its own
  readings.rs          the texts that come with the app, and the prompt for another
  history.rs           what outlives the week: a word's days, a day's counts and rating, its
                       hours; the copy, and the other Macs' numbers
  trend.rs             the day's rating by the hour, the week, the month and the year
  tries.rs             the best practice try of a word, as a recording
  sounds.rs            the sounds of English: how each is spelled and made
  language.rs          the languages to practise; whose numbers a number is (`Scoring`)
  db.rs, schema*.sql   coach.db
  paths.rs             where things are in the data folder
  retention.rs         the purge
  settings.rs          what a person can change
crates/platform      what the core needs from an OS, as traits; audio capture on cpal
crates/platform-macos  Core Audio (who has the microphone), NSWorkspace (the app in front)
scoring/             the Python side: the pinned packages and the script that calls them
  openpronounce/       the same for the second scoring engine, apart from the first
scripts/, packaging/ the bundle, signing, the DMG, a release (docs/RELEASING.md)
```

The UI is native to each OS. On macOS it is AppKit driven from Rust, with standard controls,
system fonts and dynamic system colors only. Another OS gets an app of its own beside
`app/macos`, on the same core.

## Capture

### Who has the microphone

The question the capture service asks is "which processes are recording right now", and Core
Audio answers it per process (`kAudioProcessPropertyIsRunningInput` on each of its process
objects, macOS 14.2 and later). The simpler flag on the input device
(`kAudioDevicePropertyDeviceIsRunningSomewhere`) cannot be used: it stays on for as long as
School of Voice itself records alongside a dictation tool, so it never shows the tool
letting go. This process is always left out of the answer. What counts as recording is Core
Audio's call, not ours: a process is a holder when it runs input on a device, which includes
a program that plays through a device with inputs and leaves its input side on.

Each holder is traced back to an app (`platform-macos/src/process.rs`): the app bundle its
executable is inside, else the app of the process macOS holds responsible for it (a tool run
in a terminal is the terminal; a browser's audio process is the browser), else its nearest
ancestor inside an app.

Watching costs nothing while nothing changes. Core Audio calls a listener when a process
starts or stops recording, when a process attaches or goes away, and when the input device
starts or changes; the listener wakes a thread that reads the new state. While a recording
is running the holders are also asked for outright twice a second, in case a notice was
lost: recording past the end of dictation is the one thing that must not happen.

The app in front is asked for when the verdict is taken, and a recording takes it at every
step. While someone has the microphone and nothing is recorded (a call app in front,
dictation into an app it is not kept for), the verdict can change with nothing but the app
in front: for that stretch only, the service has NSWorkspace tell it when another app comes
forward, and takes the verdict again. With nobody on the microphone nothing is watched, and
a person goes from app to app unseen.

The same watch says where the sound goes: the default output device, and whether it is worn
on the ears. A call app can have an output of its own chosen in it, so what counts for a
holder is where its app plays (`kAudioProcessPropertyDevices` of each of the app's processes
with sound going out, `MicHolder::outputs`): every one of them has to be headphones. Of an
app that plays nothing the default output says it. macOS puts a microphone and an output
together into one device for a call that takes the echo out, and of that one the parts that
play are asked. The list has every device the app has open and does not say what for, so a
microphone with a socket for headphones is in it as an output (`mic::played_on`): of
several, the ones that only play are what is played on; where all of them record too, the
Mac's own microphone is left out unless the Mac plays on it. What cannot be told apart, or
cannot be read, counts as played on, and one that is not headphones is enough. While someone
has the microphone the processes are listened to for a change of it, and with nobody on it
they are not, or every sound of the Mac would wake the watch.

One kind is taken for headphones by itself: sound over Bluetooth, which is nearly always a
headset. A USB headset looks like a display's loudspeakers, and the Mac's own jack has
loudspeakers on it as often as headphones, so everything else counts as speakers until a
person says otherwise: an output wrongly taken for headphones would let a meeting be
recorded with the others in it. The Mac's own loudspeakers (built in, with the source
`ispk`) are the one output nobody can say that of (`SoundOutput::own_speakers`). What they
said is kept by the output's ID, in both directions (a Bluetooth loudspeaker can be
unticked); the jack (the output's source is `hdpn`) has an ID apart from its device's, so
that what was said of headphones in it does not hold for the speakers of the same device.
Listeners on the default output and on its source bring a change in at once: headphones
coming off in a meeting end the recording there. Asking Bluetooth what kind of device it is
would settle the loudspeaker case, and needs a permission the app does not ask for.

### The verdict (`policy.rs`)

Four lists of bundle IDs (a pattern ending in `*` matches by prefix):

1. **block** (calls, browsers): a blocked holder stops everything. So does a blocked app in
   front, unless every holder is an app of the allowlist or of the blocklist: the app in
   front has a say where the words would be typed into it (a dictation tool) and where it
   may be the one on a call (audio in a daemon no list names). A chat opened beside a
   meeting does not end the meeting's recording; a call in that chat does, since the chat
   app then has the microphone itself. Wins over the next two.
2. **allow** (editors, terminals, coding agents): an allowed holder starts a recording, and
   the words are for its app, wherever the sound goes: a person talks to these, and nobody
   else does. The one that has calls of its own (Zed, `CALLS_INSIDE`) is recorded on
   headphones alone while it has the microphone itself.
3. **dictation** (the system's dictation, and tools that type into any app): a dictation
   holder starts a recording, and the words are for the app in front.
4. **meetings** (the meeting apps and the browsers, all of them blocked): the places where
   the block can give way to a person's own side of a meeting.

A holder nothing could be found out about counts as the app in front. An app no list names
and no choice was made for is recorded while it is in front, has the microphone itself and
the sound is on headphones. It may be one a person talks to, as an editor is, and it may be
a call app the lists do not know: nobody can list them all. On headphones nobody but the
person is heard either way. On speakers nothing is recorded, and the app is noted, so that
the report and Settings can ask what it is used for: speech that is lost with a word about
it is the lesser wrong. One that plays on speakers while it has the microphone stops
dictation beside it too: that is what a call looks like, and a level meter, which plays
nothing, stops nothing. Behind the others it is not recorded: an app that keeps the
microphone open there (a noise canceller, a meter) would have the room recorded all day. A
call app the lists know has stopped everything before that.

A browser or a meeting app that a person said they dictate in is still where they are
called: while it has the microphone itself it is recorded on headphones alone, as a new app
is, and on speakers it stops everything. What the choice changes is dictation typed into it
by a tool, which hears the person alone. Every other holder neither starts nor stops
anything: a level meter, or a voice assistant listening for its name, must not keep
dictation from being recorded.

Each app has one role (`policy::Role`): dictation, a dictation tool, a meeting place, or
never. The lists the app comes with give the roles, and what a person chose for an app comes
before them (`AppRules::choices`). Only the choices are stored, so a list that a newer build
adds to reaches a person who has settings already. Of two choices that fit an app, the one
that records less holds. An app chosen as a place where the person talks with others is a
meeting place, recorded on headphones only: no choice can have other people recorded on
speakers. An app for private calls has the one role no choice changes
(`policy::is_private_call`): the guide says that they are never recorded, whatever is turned
on.

A new app a person was recorded in, in front and on headphones, is remembered in the
settings (`Settings::met_apps`, its bundle ID and nothing else), so that Settings lists it
under New Apps until the person has chosen: it is how the app is set up, like a choice, and
does not go with the recordings.

An app no list names that has the microphone and is not recorded is noted
(`unrecorded_apps`: its bundle ID, the day, how many times; nothing it heard and no time of
day), so that the report can say that it was not recorded and offer the choice. A system
daemon has no app to name and is not noted. The notes go with the retention.

Settings lists the apps as System Settings lists them under Privacy (`apps.rs`): the apps
found in the folders apps are kept in that have a role, the new ones a person was recorded
in, the ones that were not recorded, and the ones a person made a choice for, each with a
switch. A new app has a choice in its place (`NEW_CHOICES`: on headphones only, as things
stand, or dictation, meetings, never), and an app for private calls has nothing. Helpers
without a place in the Dock are left out. The folders are read when the window is opened or
comes to the front, never while nobody looks. A switch turned on for an app the lists do not
know asks what the person does in it: that decides between dictation and a meeting place.

The lists can be read as names (`AppRules::places`): the apps a person is recorded in with
dictation, the dictation tools, the meeting places, and the apps where nothing ever is
recorded. They are for a UI to show, read and not set (Settings lists the apps this Mac has,
as above): nobody can agree to being recorded in places they were not told of. A pattern
that has no name is shown as it is written.

The verdict takes one more fact, in three states. Meetings are recorded from the first day
(most people speak most in them, and the setup before the first report says so) until the
person turns that off in Settings; settings stored without the choice read as off, so a
newer build switches nobody on. **Off:** the person has turned meetings off, and a meeting
place is a call like any other. **Headphones:** meetings are on, and the sound is on
headphones; a meeting place stops nothing, and as a holder it starts a recording of its own
kind (the menu calls it a meeting, the clip carries the place's bundle ID). **Speakers:**
meetings are on, and the sound is on speakers or nowhere known; a meeting place stops
everything, and the verdict says that this is why, so the menu can. An app for private calls
is on no meetings list: it stops everything in all three states, a meeting beside it
included. Dictation that ends while a meeting goes on ends its clip there, and the meeting
is recorded as a clip of its own; dictation that begins in a meeting joins the recording
there is.

The microphone is opened only once macOS has asked the person for it (`Deps::may_open`):
opening it is what asks, and it would ask over a dictation or a meeting. A dictation that is
going on when they answer is recorded from there.

**The microphone of the practice** is opened by a person and by no verdict, so none ends it
either: it hears the room, and a call that comes in with it. What the capture service says
of the moment closes it (`app::practice_ends`): an app that is never recorded taking the
microphone, a meeting, and a pause. The service also names every app that may be on a call
and says when one begins (`Event::Calls`, `AppRules::may_be_call`), whatever it does itself:
while it is paused it takes no verdict, and beside a tab that has the microphone all day the
status does not change. It is not opened while an app that is for calls and nothing else has
the microphone. With nothing said for five minutes it closes by itself (`session::Quiet`):
somebody left it open. While it is open the menu says so, over whatever the service does,
and a newer version waits.

### From a recording to a clip (`capture.rs`, `audio/`)

While recording, the service wakes ten times a second, takes what the device has (mono `f32`
at the device's rate, through a lock-free ring from the audio thread) and resamples it to 16
kHz. When the verdict stops being "record" it closes the device at once (so a Bluetooth
headset goes back to its better sound), finds the speech, cuts the silence around and inside
it, writes an Opus file and adds a row to `clips`. The log says why the recording ended
(nobody has the microphone, an app that is never recorded, a meeting with the sound on
speakers) and how many apps had the microphone then, and names none of them. A recording
with no speech, or less than the minimum, is dropped. A recording longer than five minutes
is cut into clips of that length at the most. The microphone is opened again for the next
clip, and what is said meanwhile is lost, so in its last fifteen seconds a clip is cut early
at a pause: 400 ms far quieter than the five seconds before them. Only speech that never
pauses that long is cut in the middle of a word.

- **Resampling** is a polyphase windowed-sinc filter that stops everything from the new
  Nyquist frequency up by 80 dB, so sibilants above 8 kHz do not fold back into the band the
  scorer listens to.
- **Speech detection** sits behind a trait (`SpeechDetector`). The detector of this build is
  a level threshold set from the recording itself, which is enough to cut the silence around
  push-to-talk dictation. A model-based one could take its place there.
- **Opus** is libopus transpiled to Rust (`unsafe-libopus`): the same bitstream, with no C
  toolchain in the build on any OS. 32 kb/s, 20 ms frames, in an Ogg container (RFC 7845).

## Languages (`language.rs`)

A number means what it does in one language. "die" said well in German is not "die" said
well in English, and an engine's scale in one language was not measured in another. So a
language is in the key of everything scored or kept, beside the engine. The pair is a
`Scoring`, and it is what the queries of `db.rs`, `history.rs`, `report.rs`, `search.rs` and
`tries.rs` take: nothing reads or writes a score without saying whose it is.

- **A clip's language** is what the transcriber heard in it (`clips.language`, set with its
  transcript). Its words and ratings are that language's. The transcriber is told which
  languages to write down (`Transcriber::transcribe`), names the language of any recording,
  and decodes nothing of one that was not asked for: such a clip is dropped with the code of
  the language as the reason. The scorer is told the language of each recording
  (`Scorer::score`).
- **What stays after the clip** carries the language in its own rows: a word's days, a day's
  counts and rating, the averages by sound, the bookmarks, the best tries. The copy of the
  history has a part for each language.
- **What depends on the language** is asked of `Language` or of `Scoring`, never written for
  English where it is used: the small words of grammar that are no evidence
  (`Language::is_content`), the variety a model voice speaks (`Language::locale`), what an
  engine rates a native speaker of it (`Scoring::native_level`, in `scale.rs`), which
  engines score it (`ScorerKind::scores`). The plain names of sounds (`sounds.rs`) are
  English's; a sound of another language is shown by its symbol until that language has a
  list.

One language is practiced at a time (`Settings::language`). The nightly run and the storage
do not depend on that: the run takes the languages from `Settings::languages` and scores
each clip in its own, so a person with two or three languages needs a setting that holds
them and a way to choose which one a window shows, and nothing underneath.

The list is the languages the first engine scores as it is installed, in which a word is
what stands between two spaces, and in which the engine accepts a fluent voice's single
words. That leaves out Mandarin and Japanese (they need packages the lock does not have, and
have no spaces) and Korean (the engine rejected 16 of 40 single words said by the Mac's
Korean voice, each at its first consonant, where it rejected none of them inside a
sentence).

## The engines (`engine.rs`, `scoring/`)

The transcriber (Whisper, through faster-whisper) and the scorer (Pronunciada) are the
upstream packages as published. `scoring/pyproject.toml` pins one version of each and
`scoring/uv.lock` the version and checksum of everything they pull in. The files of
`scoring/` are compiled into the app; the install writes them into the data folder, has uv
build a Python environment from the lock there (with a Python of its own, so nothing else on
the Mac can change it), and downloads the transcriber's model there (the scorer's comes
inside its package). Deleting the folder removes all of it.

**An engine is updated with the app.** A build trusts only an environment built from its own
lock (`EnginePaths::installed` compares the lock on the disk with the one compiled in), so
an engine never changes alone: a newer one comes with a version of the app that pins it,
measured against the one before (`scripts/engine-compare.py`). An environment of another
lock that an install finished is not "nothing installed" but an update
(`EnginePaths::update`): the two locks are compared package by package, and what comes out
is plain data, the packages that change with their versions and the bytes of the files this
Mac would install (the first scorer's model is inside its package, and is counted with it).
The app words it (`engines.rs`: `Missing::Update`, `update_note`) on the setup page, at the
foot of the sidebar and in Settings. It does not wait for a click: the person who put the
new version in asked for what it comes with, so the app starts the install as it starts
(`report_model::updates_engines_at_launch`), and the nightly run does the same first when it
finds the update still not in (no network at the start). An update that failed half way is
still one: what the environment was before it is kept until the new one is in
(`EnginePaths::unmark`), and nothing half in is ever used. The install is the one a first
install runs, and uv fetches only what differs. Until it is in nothing is scored and the
recordings wait: an engine of another version is never run under thresholds measured for
this one. A first install, and an engine chosen in Settings and not installed, are never
begun without a click.

uv itself is the first thing an install downloads, when the engines' folder has none
(`uv.rs`): one build from uv's releases on GitHub, named in the app by its version and
SHA-256, into `engines/uv/<version>/`. An archive with another checksum is never unpacked,
and a download that fails or stops leaves nothing behind. A newer uv is taken by changing
the version and the checksum together, and the older copy goes when the new one is in. If
GitHub cannot be reached and the Mac has a uv of its own, the install goes on with that one.

Before an install the app looks for the transcriber's model in the caches other programs
keep (`engine::find_whisper`): the one the library would download, from the same publisher
(`engine::whisper_source`), with its weights whole. A model for another transcriber
(whisper.cpp, MLX, Core ML, the original) is the same weights in another form and cannot be
read, and one from another publisher the library does not look at. What is found is copied
into the app's own folder, as a clone where the file system makes them, with the files a
cache keeps elsewhere and links to brought over themselves; the library then fetches only
what the copy lacks. The other program's copy is left alone, and deleting the app's folder
still removes everything the app has.

The app talks to `scoring/sidecar.py` over its standard input and output, a line of JSON
each way. The script calls the two packages and hands back what they return: it judges
nothing. It is started offline unless the install is running, so a missing model is an error
and never a download, and it keeps the models in the app's folder whatever the environment
it was started in names. What a library prints goes to standard error, never into an answer.
An answer says whether a failure is this request's (a recording that cannot be read; the run
goes on) or the setup's (a model or a package that is missing; the run ends, and the clips
wait).

The core sees two traits, `Transcriber` and `Scorer`, and beside them `Speller`, which gives
the sounds of words nobody has said (`history::spell`, below), and `Follower`, which follows
a text while it is read. Another engine, or one that runs in the app's own process, is a new
implementation of a trait.

### Two scorers (`ScorerKind`)

The settings name the scorer: Pronunciada, or OpenPronounce. A person is offered the first
alone (`ScorerKind::OFFERED`): the second hears no accent, does not follow a reading and
scores English only, and with one engine the Settings have no row for a choice. It is kept
working, for its tests, for who chooses it with `school-of-voice engines use openpronounce`
(the row is there then), and for the day another engine is worth offering. The second is
under the AGPL, so it is kept apart in every way. It has a project of its own
(`scoring/openpronounce/`, with its own lock file), an environment of its own
(`engines/openpronounce/` in the data folder, sharing only the Python that uv installed), is
downloaded only when a person has chosen it and asks for the install, and runs only as a
process of its own, started from a script of this repository that speaks the same lines of
JSON. Nothing of it is in the app or in the first install, and a test holds that.

Its script asks for less than the engine offers. By default OpenPronounce compares a
recording with a synthetic reading of the sentence, and its default voice for that is a
service on the network, which would be sent the words that were said: that part is turned
off, and so is its own transcription, which the app has done already. What is left is its
sound recognizer and the models that score what it heard.

Both answer in one shape (`Scored`):

- **A rating** of the whole recording, 0 to 1: how accurately it was said, on the scale of
  the people whose ratings the engine learned from. A native who reads gets about 0.9 from
  the first engine and 0.8 from the second, and one who talks 0.82 and 0.72: it is kept as
  it is, and what a person sees is made of it (below, "The scale").
- **A verdict** on each word and each sound: the probability that a listener (the first
  engine) or a rater (the second) would accept it. It is near 1 for anything that can be
  followed, an accent included.
- From the first engine, for each consonant, the probability that it **came out as itself**
  and not as its nearest twin. From the second, the sound it **heard in place** of one.
- From the first engine, **how native** the recording sounds, a probability. The second has
  no such answer, and rates natives and learners who talk alike (0.59, where chance is 0.5).
  An accent is a part of the score whichever engine is chosen, so with the second chosen the
  first listens for it as well (`Scoring::accent_by`, `ScorerKind::hears_accent`): the run
  scores the clips by both.

Each engine's scores are kept under its name, and the nightly run scores for the engine
chosen every clip of the language practiced that has a transcript and no scores of that
engine: the ones just transcribed, and after a change the ones only the other engine has
scored. Transcripts are made once and serve both. A clip one engine scored and the other
will not judge stays as it is, with a note (`clip_skips`) that the other has looked.

Until the engine chosen has numbers of its own, what is shown is another engine's, under
that engine's name: a day it has not scored (`report::scoring_of`), the standing while it
has no history (`history::load`), a word it has not rated. `ScorerKind::first` gives the
order to look in, and the window says whose numbers they are (`report_model::borrowed`). Two
engines' numbers are never put into one average or one chart.

Measured on 2026-12-09, on twelve clips of the first person to use the app and on a voice of
the Mac (59 single words, then 17 words said right and 18 near misses of them):

- The verdict does not tell an accent from none: the middle word of the person's dictation
  got 0.96 from the first engine, and the second reported 2 words of 213.
- The rating does: single words of the person's got 0.77 in the middle from the first
  engine, the Mac's voice 0.92 (0.87 at its lowest tenth).
- Of the 18 near misses ("sink" for "think", "light" for "right") the first engine let 3
  pass as clean ("this" for "these", "problems" for "problem", "becows" for "because") and
  the second 1 ("virgin" for "version"). Of the 17 right words the first engine refused 2
  and the second 5, all five for a z or a t at the end of the word.
- What the second engine heard in place of a sound was the sound that was said in most of
  the near misses (s for th, w for v, l for r, d for th). It also hears an s for the z at
  the end of "these" said by the Mac's own voice.

## The nightly run (`nightly.rs`)

Each clip goes `captured` → `transcribed` → `scored`, or to `dropped` with its reason, or to
`failed` to be tried again the next night. A run that is stopped loses nothing.

1. **Transcribe.** The clip is unpacked to a WAV file in a folder of the run's own, read by
   the transcriber, and removed. A clip in a language the person does not practice is
   dropped, with nothing of it written down. So is a segment whose words the transcriber
   gave a mean probability under 0.45, or that it marked as silence or as repeating itself:
   the scorer is told what was said by the transcriber, and a wrong word in the transcript
   comes back as a mispronunciation that never happened.
2. **Score.** Segments are handed to the scorer up to fifteen seconds at a time, each cut
   from the clip with a quarter second around it. A stretch the engine itself will not judge
   (too noisy, clipped) is left out. Each word is stored with where it is in the clip, the
   transcriber's confidence in it, and whether the engine knew the word or read it by
   spelling rules.
3. **The day.** Of each day that got new scores its counts, its rating and its averages by
   sound, which stay.

The engine answers two questions with a probability. The first: would a listener accept this
word, this sound? The second, asked of every consonant: did it come out as itself and not as
the sound nearest to it? The first lets a near twin pass ("sink" for "think" scored 0.89 on
12-07); the second does not (0.03). Which sound was said instead is not stored: the engine's
authors measured that guess and found it right half the time.

The run starts by itself at the hour in the settings (02:00). The timer follows the clock on
the wall, so a Mac that slept through the hour starts the run when it wakes. One that was
off, or where the app was not running, has no run for that night: nothing is scored because
something has just started, which is when its person wants the Mac for themselves. The
recordings wait for the next night or for **Score Now**. The engine process of a run that
starts by itself has the priority macOS gives work nobody waits for.

- **One engine process at a time** (`engines::Turns`). The run transcribes every clip that
  waits before it scores one, so the transcriber's process is started at the first clip to
  transcribe and ended before the scorer's is started: the two models, some four gigabytes,
  are never in memory together. A run with nothing to transcribe (the clips wait for another
  engine's scores) starts no transcriber.
- **The run that starts by itself waits while the person is recorded**
  (`engines::wait_while_speaking`). A Mac that wakes to the run wakes because its person sat
  down, and the lowest priority still takes memory and the efficiency cores. Before each
  clip, and before any engine process is started, the run waits for as long as the capture's
  status is a recording or a meeting, or the Practice page's microphone is open; the clip in
  hand is finished. It is woken by the status, not by a timer. A blocked app that has the
  microphone does not hold the run: a browser tab can have it all day. **Score Now** tells a
  waiting run to go on.
- **One recording does not stop the others** (`nightly::Ended`). An engine that goes down on
  a clip (a fault in a library, memory, no answer in half an hour) is started again for the
  next one. If that one is answered, it was the clip: it is set aside for the night and has
  its turn again the next. If the engine goes down twice in a row it is the engine, and the
  run ends with every clip left to be done. Two such recordings in a row look the same,
  once: a clip an engine ended on is noted (`Db::note_engine_ended`), has its turn after all
  the others from then on, and is set aside by itself when it does it again. Only a missing
  model or package is the script's `setup`; what a library raises over one recording is that
  recording's.
- **Quitting ends every process the app started** (`engines::end_all`): an engine in the
  middle of a five-minute clip would otherwise work on for minutes with nobody to answer to,
  and an install would go on for a gigabyte with nothing to show for it. A clip is left as
  it was, for the next run.

## The report (`report.rs`)

A day of dictation is thousands of words, and the engine marks some of any speaker's words
down by chance. The report's work is to keep the list short and in the right order.

- **What counts.** A word is evidence when it was said, the transcriber gave it at least
  0.6, the engine knew it, and it is a word of content: not a number, not one of the small
  words of grammar of its language (fluent speakers shorten those, and the engine hears a
  shortened word as a weak one), not on the person's list of words to leave out. In French
  and Italian a word written onto its article ("l'heure") counts as the word after the
  apostrophe.
- **What is weak.** A word a listener would probably not accept (below 0.5, the bar the
  first engine's authors set), or one with a consonant that came out as another sound. For
  the second engine that is a sound it would not accept and heard as another; what it heard
  most often is kept with the word and with the sound, and shown as the engine's hearing.
- **The levels.** By how often, at the low end of what the count supports (three weak of
  three is 0.75; one of one is 0.5): 1, every time; 2, often; 3, sometimes; 4, once. A sound
  said ten times or more gets a level of its own, and a word takes the level of the sound
  that troubles it: "think" said badly once belongs to the th habit, not to chance.
- **The window.** The evidence is the week up to the day, however much longer a person keeps
  things: the levels are counts over a week. A report puts forward either the words that
  came out weak on its day (`Focus::Day`, what the Summary lists for a day) or every word
  that came out weak in the week (`Focus::Week`, `report::load_week`: the sidebar's list).
  Its words are counted over whole days (`count_whole_days`): the recordings of the week's
  oldest day go one by one as each turns a week old, and the history has that day whole.
- **The order.** An engine marks some of every speaker's words down by chance, so a word
  said often collects weak marks by being said. The words are ranked by the weak times that
  are their own (`report::beyond_usual`: the weak times, less what the person's usual rate
  over all the week's counted words gives a word said as often), the most first
  (`most_to_work_on`), and the first twenty are put forward (`TOP_WORDS`). Those are then
  set out by the share that came out right, the lowest first (`worst_first`): the list is
  read beside each word's share, and an order that number does not explain reads as no
  order. The level is kept with each word and each sound and orders the sounds; the window's
  list of words shows the share and not the level.

The report is worked out from the stored words each time it is shown, so a word added to the
leave-out list is gone from it at once.

## The history (`history.rs`)

A clip lives a week; a word takes longer than that to change. What outlives the week is
numbers, in four tables (these three, and the hours of a day, below), and beside them the
sounds of their words:

- **`word_days`**: a word, a day, an engine. From the day's speech: times said and counted,
  times weak. From the day's practice: the tries, the sum of their ratings, the best, the
  last. A word gets a row for a day when it was weak that day, when it was practiced that
  day, or when it already has a row. A word that never gave trouble and was never practiced
  is never listed, so the table is the words a person works on and not the words they say. A
  word the history follows (one with a row, or a bookmarked one) has a row for each day it
  was said on, among the days the history has taken in whose recordings are still kept
  (`take_in_kept_days`, after a day is scored and at the start): right six times and then
  weak once is six of seven that week, here as in the sidebar's list, which is counted from
  the recordings themselves. Only a day the word has no speech on is written, and no day
  from before the history was cleared. A short form ("Dr.") and a letter by itself are no
  words (`Language::is_shorthand`): kept without its full stop, "dr" is read as "drive".
  They do not count, and one that is in the table already is left out as it is read.
- **`day_totals`**: a day, an engine, the words that counted and how many a listener would
  accept, and the day's rating (below). It names no word, and is kept whether or not a
  history of words is.
- **`progress_stats`**: the averages by sound.

Beside them is **`word_sounds`**: how each word of `word_days` and each bookmarked one is
made of sounds. A word's sounds are read from its recordings while there are any; when they
have gone, and for a bookmarked word that was never said, a list and the word's page have
the ones of this table, with none marked. They are the first engine's dictionary's (`sounds`
of the script), whichever engine scores: after a run has scored what waited, the words that
have no row yet are asked about in one request, which loads no model, and no process starts
where there is no such word. A word the dictionary has not got is kept with no sounds, since
what the engine would guess for it is no help to anyone. The table is of words and says
nothing of the person, and a row goes with its word: when the history is cleared, and with
the purge after a bookmark is taken off (`history::forget_sounds`). The history's copy does
not hold it.

**The day's rating** is the number meant to be looked at years later. An engine rates each
stretch of a clip it scores (up to 15 seconds, read against its transcript) on the scale of
a practice try. The nightly run keeps the clip's rating as two numbers, the sum over its
stretches of rating times words and those words (`clip_ratings`), so that clips add up to an
hour or a day with every word weighing the same. The day's rating is that sum over the day's
clips, kept in `day_totals` (`history::record_rating`) and never replaced by one made of
fewer words: a day's clips go a few at a time once they are a week old, and what is left of
the day must not become the day. The same holds for its counts and its words, when what is
left is scored again (`history::kept_and_counted`). A clip that has scores and no rating is
scored once more at the next run, for its rating: so are, once, the clips the first engine
rated before it was asked how native they sounded (schema 12), which keep the rating they
have until then.

**The hours of a day** (`hour_totals`, `history::record_hours`) are the same two numbers
added up by the hour, with how long the recordings of the hour were. They were made of the
clips each time a day was shown, and were gone with them; the retention is for recordings
and for what was said, and they are neither. They are counted when a day is rated, once at a
start for the days of before, and once more by the purge, before it deletes. A day's hours
are replaced as a whole, and only by ones of as many words: what is left of a day is not the
day, and a Mac that has traveled would count the same clips into other hours. What is said
into the Practice page is kept apart, talk and reading each (`kind`), since they are held to
different natives; no chart shows them over time yet. The history's copy holds them all.

Beside the rating, and in the same way, is kept how native the speech sounded (`native_sum`,
`native_words`): the first engine's probability that a native speaker said a stretch, in log
odds, since the probability is pressed flat near 0 and 1. It is a part of the score and no
number of its own on any page.

**The scale (`scale.rs`)** turns what an engine said into the app's score, in one place and
where it is read. The database keeps the engine's own numbers, so that a new fitting rates
the days that are kept as well. One thing is done before: what a new version of an engine
says differently of how native everybody sounds is taken out as it comes in
(`scale::native_odds`), since a kept day does not tell which version heard it.
`Scoring::score` takes the engine's rating, takes up to 15 points off it as the log odds of
nativeness fall from 1 to -3, and divides by what the engine rates a typical native speaker
(`native_level`), who so is at 100. There are two such levels for each engine and language,
for talking and for words that were given (`Manner`), since natives are rated higher reading
as well. An accent is heard over six words and more; less has the accent of the day or the
session it is in, and a single word none. `scale::grade` gives a score its color: good from
95, poor under 78, by any engine and in any language.

The levels in English are measured on the same people for every engine: natives of North
America and people with another first language in the meetings of the AMI corpus, by the
app's own path (`scripts/fit-scale.py`). What each engine makes of them is in
`scoring/reference.json`, ratings without names or words, and a test holds the natives at
100 and the learners where they are by both. With an engine's next version the script is
run, and it is the level that is mended when the test fails. The accent's share was chosen
on 2026-12-26: natives who talk lose one point by it, the learners eight, and it is the
speaker that is heard and not the recording (a microphone, the app's compression, noise and
an echo move it by a twentieth of that range). It hears more of it in Americans' English
than in Britons', who are at 95 in the middle.

Days from before an accent was listened for have no recordings to ask, and a day all said in
short stretches is too little to tell by. Where they are read they have the person's usual
accent, from every day that says (`history::usual`), and nothing of it is written into them:
a measurement that comes later has nothing to stand against.

`trend.rs` lays the days out as a UI shows them: a day by its hours, a week or a month by
its days, a year by its months, each with the rating of the whole stretch, and whether there
is an earlier and a later stretch to go to, and the newest day that has a rating while the
stretch is not the one that ends with it (`Trend::latest`). A later stretch to go to is one
with a rating: what comes after the newest one is empty until it is scored. A stretch is
counted back from the day it ends with and is not cut by the calendar (`trend::period`):
seven days, a month from the day after the same day a month before, twelve whole months. Cut
by the calendar, each would begin again with a single day in it, and its words would be held
against a whole stretch before. A month up to a month's last day is the calendar's month,
which is what a bar of a year opens. `scale::grade` says where a score stands between poor
and good, which a UI turns into a color. It is one rule for a day, a bar, a sentence and a
sitting, and of the score as it is written, so that the same number never has two colors.

The nightly run writes a day's speech when it saves the day (`report::save_day`); doing a
day again replaces its speech and leaves its practice. A practice try joins its day as it is
made (`history::record_try`). The days scored before there was a history join it at the
app's start (`history::catch_up`), and so does a day with more scored than was counted: the
app ended between the two.

Clearing (`history::clear`) removes every row and keeps the instant it was done beside the
settings. The recordings of the week before are still there, and so may a copy be: without
it what was cleared would come back at the next start, from a copy, or with an engine
scoring an old day again. So what was said before that instant is counted into no day again,
its own day's morning neither (`history::said_since`), and of a copy, which is taken in by
the day, nothing is taken up to that day. What is said and practiced afterwards is history
as before. The copy is written again without what was cleared and says when that was, and
another Mac that reads it clears its own: it would else bring all of it back. A run that
began before the history was turned off asks once more before it writes a word.

Two measures are kept apart: **speech** (weak 2 of 5, by the engine's verdict) and
**practice** (the engine's rating of a try). Each engine has a history of its own, and so
has each language: their numbers are on different scales, and a word of one is not a word of
the other.

Speech is the measure of a word, and the only one the pages chart or rank. From the rows
comes a `Standing`, which is plain data and can be written as JSON
(`school-of-voice progress --json`): every day from the first kept to today as a point (the
day's two counts and its rating), and each word with its days, how often it was said and
came out weak, and the days it was practiced on. `trend::words` makes of it the words of a
stretch against the stretch before. Practice is kept as what was done (a word's row of a day
has the tries and their ratings) and shown as that: a mark on the day. Nothing is worked out
from it, no stage of a word, no goal of a day and no run of days: a word said well for the
microphone is not yet a word said well, and a count of tries rewards trying.

**The copy, and more Macs than one.** Every Mac has a file of its own in the copy's folder
(`history-<id>.json`; the id is made up once and says nothing of the Mac), written from its
own tables alone, whole or not at all, and only when it would say something new.
`history::sync` reads the others' files and keeps what each says beside this Mac's numbers
(`other_word_days`, `other_day_totals`, `other_hour_totals`, by `mac`), a Mac's rows
replaced together when its file has changed; while every file is as long and as old as it
was, none is opened. So no file has two writers, for iCloud Drive to make two versions of,
and nothing is counted twice. Whatever is shown is read from the sum of all
(`history::of_every_mac`, `history::word_days`), and whatever is counted goes into this
Mac's own tables: a day that is scored again is held against what this Mac had of it. A word
one Mac follows is counted on all, or it would come out right less often than it did. A file
that cannot be read, or is of a newer format, is passed over, and what was taken from it
before stays.

The Macs shared one file once (`history.json`), in which the Mac that had heard more of a
day stood for the day. It is merged into this Mac's own numbers as it was before
(`history::merge`) and taken away. Two Macs that had it both have the same days as their
own: a day up to the last one something may have come through that file (`Copy::since`), of
which both have the very same rating, is counted once (`history::Past`).

Bookmarks are one list and not a sum: each is as it was last changed, on whichever Mac. A
Mac that is out of use has them as they were, and a word taken off is remembered as that for
a month only, so the bookmarks of a file a month older than the newest are not read.
Clearing takes the other Macs' files away, after this Mac's file says that it was done and
when; a Mac that reads that clears its own.

The file has a part for each language; one written before there were languages has a single
part and is read as English. A language or an engine the build does not know is passed over.
Every statistic that is kept is in the file, because the data folder is in no backup. The
core knows only a folder; on a Mac the app gives it `School of Voice` in iCloud Drive
(`~/Library/Mobile Documents/com~apple~CloudDocs`), an ordinary folder that macOS carries.
That needs no entitlement, which a build signed with a local certificate could not have. The
copy is brought up to date at the app's start, after a nightly run and when the report
window opens and closes, never on a timer, and only while the setting is on. One at a time
(`history_copy::WRITING`): a copy read before the history was cleared is not written after
it.

## The report window (`report_window.rs`, `report_model.rs`)

In the manner of the Dictionary app: a sidebar, a page beside it, and a toolbar with back
and forward and a search at the trailing edge. The window's title is the page's own, for the
Dock's menu and VoiceOver, and is not drawn: the page has it in large letters.

- **The sidebar** starts with three anchors, each with a symbol of the size Mail's have and
  in the system's face: the summary, practice and the bookmarks. They stay in sight while
  the rest scrolls: the list is one (`rows`), shown in two tables, the anchors' and the one
  in the scroll view, with one selection between them and the arrow keys crossing from one
  to the other. The anchors' table is left to size itself, as the one in the scroll view is,
  inside a view the layout holds in place: a table held to a height by a constraint takes
  its own height back at every step of a resize, and its rows jump. Under them: the words to
  work on, twenty at most, in the report's order, and the sounds that are habits. Both are
  of the week up to the newest day scored (`report::load_week`), whatever stretch the
  Summary is on: the list is what to work from, and it moves a day's worth at a time and not
  with the page looked at. A heading has at its trailing edge what the numbers under it are,
  "Right this week" or, where the sidebar is too narrow for it, "Right"
  (`report_model::heading_days`), and under the pointer which days those are and how the
  rows were chosen. Words, sounds and sentences are the person's own speech and are set in
  the page's serif face. A word and a sound have, small at the trailing edge, how often it
  came out right in that week; a word has its bookmark before the number, and that it was
  practiced in that week is under the pointer and said by VoiceOver. Rows are as high as the
  system makes a sidebar's (`NSTableViewRowSizeStyle::Default`), with small gray headings,
  as in Mail and the Finder.
- **The sidebar's foot** (`report_model::footer`) stays under the list, under a hairline
  that runs from edge to edge. It is empty when there is nothing to do. While clips wait it
  is a line that counts them (**12 recordings**) with **Score Now** beside it; a line too
  long to stand beside its button (`FOOT_BESIDE`) has the button under it. While what the
  engine chosen needs is not installed it is a line that says so and **Install**; while
  either runs it names the step or the clip in hand. A page that asks for the same thing
  itself (the setup, Practice with no engine) leaves the foot empty.
- **A search** puts what it found in the list's place, under the three anchors
  (`search.rs`): the words scored that hold what was typed (the word itself first, then
  those that begin with it, then the most said), and the sentences of the transcripts that
  hold the phrase, the newest first. A word found is looked up in everything still kept
  (`report::find_word`), so it has a page whether or not it was ever weak. A sentence stands
  in its narrow row from the word before the one that holds what was typed
  (`report_model::found_excerpt`), with the whole of it under the pointer and where and when
  it was said on a second line; its page says the app and the time once, under the title,
  since the sentence and the ones around it are of one recording. Nothing older than the
  retention exists to be found.
- **Back and forward** go along the places visited (`report_model::Trail`). A place is the
  day, the search and what was chosen, by what it holds and not by its row, so that it is
  found again after the list changed.
- **The size of the text** is a setting in steps of a tenth, changed from the View menu (⌘+
  and ⌘-) and not from the toolbar, as in Safari and Mail; it scales what is read on the
  page and leaves the sidebar, the charts and the labels alone. macOS gives an app no text
  size of the system's to follow, so the app keeps its own.
- **The window is no wider** than the widest sidebar and the page's column (680 points of
  text): beyond that there would be nothing to show but white. It does not go full screen.
  Within that the page's column is as wide as the page (`Column::add_wide`), and a row of a
  list of words keeps to 680 points (`Column::add_within`), so that a word and its number
  stay together beside a narrow sidebar.
- **The page passes under the toolbar.** Its scroll view reaches to the top of the window
  and draws its own ground; it begins below the toolbar by the inset AppKit gives it from
  the safe area, and what the toolbar's glass shows of it, and how its edge is softened, is
  the system's.
- **A bookmark** (`history::set_bookmark`) is put on from a word's page.
- **The bookmarks** are a page of their own (`history::marked`,
  `report_model::bookmarks_page`): the words from A to Z, or the weakest first, each with
  how often it came out right in the week the sidebar is of, so that a word has one number
  wherever it is shown. From twenty-five words on they are under their first letters
  (`LETTERS_FROM`). The order is a setting. **Practice These Words** opens Practice with a
  reading made of the person's own sentences with those words (`readings::of_bookmarks`): it
  is made of the transcripts still kept each time it is asked for, held while the window is
  open and written nowhere, so it needs no row in the purge; what is read of it is kept as
  any practice is. A word opened from the page is shown with the list still on Bookmarks
  (`Target::Marked`), so that back, or a click on Bookmarks, returns to the words.
- **A list of words is one thing wherever a page has one** (`report_model::WordRow`,
  `page::word_row`; the Summary, the Bookmarks, a sound's page): the word in the serif face
  and its sounds after it with the one to work on marked (`report_window::with_sounds`: from
  the week's list, or from what is still kept of the word); the share of the times it came
  out right, or for a day the times themselves, near its word and in one column
  (`page::NUMBERS`); a block for each time it was said (`chart::TurnsView`), since a share
  says nothing of how many times are behind it; at the row's end what the share is up or
  down from; and the mark of a row that leads somewhere. The blocks are in the order of the
  days (`history::turns`: only a day's counts are kept, so within one the times that came
  out right are first) and are always of one size: they go on to a second line, and more
  than two lines of them are a count. A time that went wrong is a thin outline in a softened
  red (`chart::OUTLINE`, as on a word's chart): the system's red at full strength outweighs
  its green, and an outline reads without color. In a narrow window what the share was gives
  way first, then the sounds, and the word last. The word is a button, for the keyboard and
  VoiceOver, and says the whole row; the row around it (`report_window/row.rs`) takes a
  click anywhere and presses it. Words are in an order the number shows: how far they moved,
  or the one that came out right least often first.
- **The best try** of a word (`tries.rs`) is kept as an Opus file under `tries/`, one for
  each engine and language, replaced when a try beats it, and purged with the retention.

The window is AppKit's split view controller with a sidebar item, so the sidebar's material,
its full height under the title bar and the line beside it are the system's in every
appearance; the list is a table in the source-list style. The page is set as a dictionary
sets an entry: the system's serif face for what is read (the headword heavy, its sounds gray
beside it, a person's own sentences in italics), the plain face for labels, a hairline under
each label, and a column no wider than reads well. A word's page has its sounds with the one
to work on marked, how that sound is made, and the sentences it was said in.

- **A day** is the Summary on its Day: the chart of speech by the hour, for the day the
  stretch ends with. Its rows of words are that day's report's
  (`report_window::day_words_of`, `trend::day_words`): the words that came out weak on the
  day, by that day alone, the one right least often first. They are the history's, which has
  them when the recordings are gone, and the day's report's, which is read from the scored
  words while they are kept, so a day lists its words without a history. The chart has the
  hours from the first with a rating to the last (`hours_shown`), and at least six, so that
  one hour does not stand as wide as a day.
- **Where You Spoke** is under the words of every stretch: the apps the speech came from
  (`Db::sources`, a table of icon, name and time) and, as rows of the same part, the apps
  that had the microphone and were not recorded, each with a button that asks what the
  person uses it for or never to record it (`unrecorded_of`, `settings_window::ask_role`).
  Every stretch has its apps, read from the clips: which app a person spoke in is no part of
  the history, so a stretch longer than the recordings says from which day its apps are
  (`report_model::sources_note`).
- **A place with nothing in it** (`report_model::Empty`) is a symbol, a title and a sentence
  in the middle of the page, with the one button that fills it where there is one
  (`EmptyAction`): Practice with no engine has **Install**, and with no microphone
  **Allow…** (`practice_needs`). The Summary of someone with nothing scored in any language
  is what has to be in place for a first report (`report_model::Setup`, from
  `nothing_scored_page`; `report_window::setup_page`): the language, the microphone, the
  engines, one's side of meetings and opening at login, each a line with the control that
  sets it at its end, or a tick (`StepEnd`). The app does not have macOS ask for the
  microphone at its start while this page is still to be done: the page says what it is for
  and has the button. With the microphone and the engines in place it has a way to the
  Practice page, which rates at once, where the report comes in the morning. The window
  opens by itself at a start of the app while that setup is not done
  (`report_model::opens_at_launch`: the microphone is not allowed or an engine is missing,
  and nothing is scored): a menu bar item alone gives someone who has just opened the app no
  sign of what is left. With both in place, or with anything scored, a start shows the menu
  bar item only: the window then holds a person's words, and only they open it.
- **What can be done with a word is under its name, by name** (`page::word_actions`):
  **Record**, which has the accent, **Mac's Voice** (`AVSpeechSynthesizer` in the language
  practiced: the best voice of its variety, American English, Brazilian Portuguese, the
  person has downloaded, else the system's), **In Your Speech**, which plays the word cut
  out of the clip with 150 ms around it (a single sound is 20 to 40 ms and cannot be
  recognized alone), and **Best Try** while one is kept.
- **Nothing sounds while a microphone of the page is open** (`report_window::hears`): on
  loudspeakers it would be heard, and the Mac's voice judged as the person's. Every button
  that plays is off then, and what the keyboard asks for is refused as well.
- **Everything of the person's own is played at the level of the Mac's voice**
  (`audio/level.rs`): the speech in it is brought to -16 dBFS, where the system's voice was
  measured, by 26 dB at most, and peaks are rounded off. A microphone set for a dictation
  tool gave clips 5 to 10 dB under the voice, and a headset's as low as -42 dBFS. Only what
  is played is changed, never the clip.
- **A try** (`practice.rs`) records the word alone, or one of the sentences under it, ends
  when it is over, and has it scored at once by an engine process that stays for the next
  one. Five minutes after the last try or session the engines go, and with the window at
  once (`report_window::rest_engines`): the transcriber alone, which speaking freely needs,
  holds some 3.7 GB, and a window left open overnight held it until the morning. One timer
  is set as each use ends, and nothing looks at a clock meanwhile. From nothing the scoring
  engine has a word scored in under half a second. The recording is kept in memory, to be
  heard back. One try is on the page at a time, under the line it was a try of
  (`report_model::Spot`).
- **A sentence is said again as the engine is given any speech:** the recording and the text
  it should be. No transcriber runs. The engine rates the line and gives each word a
  verdict; the try shows the verdict on the page's word by what a text that is read is held
  to (`ScoredWord::weakness`), against how the word came out there in speech, and marks the
  other words that came out weak, those of grammar too (`practice::line_verdicts`). The line
  is the sentence around the word, and of a sentence longer than fifteen words the part
  around it, from a comma to a comma where they are near (`report_model::line_of`): a
  transcriber's segment can run to several sentences, and nobody reads forty words back. A
  line is given longer than a word, and a second and a half of silence to end it, so that a
  pause for breath does not.
- **A text on the Practice page is followed while it is read** (`reading.rs`, `readings.rs`;
  `session::start_reading` in the app). The first engine can follow one reading of a known
  text (`Scorer.live`, which its authors call experimental): it is handed the sound as it
  comes and tells a word once the word has been said well; of a word that was not, it says
  nothing until the end, when it scores the whole as it scores any recording. The script has
  three requests for it (`follow`, `hear`, `followed`; `engine::Follower`), the sound going
  over as base64 in the request's line. The text is cut into sentences
  (`reading::sentences`, which also takes out what an assistant's answer brings: headings,
  list marks, emphasis) and read a sentence at a time (`reading::Reading`): nothing is
  handed to the engine before someone speaks, but for half a second of the room; the engine
  is told the sentence with the first four words of the next, so that a reader who goes
  straight on is seen to have done so, and a last word is judged as one with a word after
  it. A sentence ends when its last word is told, or a word of the next one is, or at a
  pause of 0.35 s when all but the last were told and it has been heard for as long as
  saying it takes, or at a pause of 1.5 s whatever was told, or when it has been heard for
  longer than any reading of it would take. That it has ended is said at once
  (`Step::Ending`), and the page moves on: a reader is on the next sentence by then, and
  scoring takes up to half a second. Then the sentence alone is scored against all that was
  heard (with the words ahead in the text they would count as words left out); the engine's
  times for its words say where its sound ends, and what was said after that is the next
  sentence's beginning, handed on at once. A sentence of which fewer than one word in three
  was told was not read, and one the engine would not judge (too much noise, too quiet) is
  not judged: nothing of it is kept, the line beside the microphone says which it was, and
  it is still the one to read; missed a second time it is skipped, so that a sentence the
  engine cannot follow does not hold the reader for good. A sentence read is kept as a
  stretch is (`session::keep_read`): a clip of the app's own, the text in the transcript's
  place (its model named `read`), the scores the engine gave at its end. So the page reads
  it back as it does anything said into it, the retention takes it as it takes any clip, and
  none of it counts as speech. The page (`report_model::ReadLine`) sets the text whole, in
  one size, and it does not move while it is read: a word told, a sentence ended and a
  sentence kept each change the ink of a line where it stands (`page::restyle`), and the
  page is laid out again only when the microphone closes or something has to be told. A
  sentence kept has its own rating after it (a line read back, `session::Line`, has its
  clip's), and the rating of the session, beside the microphone, is set again where it
  stands (`page::set_place`, `report_model::rated_now`). While the microphone is open the
  sentence to read has a bar in the column's margin (`page::now_mark`), a view the column
  does not arrange, so that it comes and goes without moving a line. (The first build
  enlarged the sentence to read and laid the page out at each sentence: a reader who did not
  pause saw the page a second or two behind them.) Closed, the text is in full ink, to be
  looked over; the rows are as tall without their buttons as with them, and the choices that
  wait for the microphone to close keep their room while they are out of sight, so that
  opening it moves nothing. What ended each sentence, how many of its words were told and
  how long scoring took are in the log, never what was read. Where the text comes from never
  involves the network. The page has a bar of three ways to practice (`readings::Way`:
  speaking freely, the readings, a text of one's own), over the microphone, and under the
  microphone what belongs to the way chosen, next to the text it chooses. The way and the
  reading last chosen are settings. The readings are compiled in (ninety, of four kinds, in
  seven languages), and a sound's page leads to the one written for it
  (`readings::for_sound`); a text of one's own is typed or pasted into a text view on the
  page, which the text's sentences take the place of when the microphone opens
  (`Text::writing`). While it is typed only the microphone and the line beside it follow
  (`page::set_ready`): the view being typed in is not rebuilt, so it keeps the keyboard, its
  undo and a half-typed accent. The request for an assistant (`readings::prompt`: the
  language, the week's weak words, the sounds to work on) is shown whole on the page, under
  a button that opens it in place, with the button that puts it on the clipboard beside it
  (`page::request_plate`): the person sees which of their words they carry out, and what is
  copied is what was shown. A text of one's own is the window's and is gone with it.
- **The Practice page is spoken into** (`session.rs` in the app and in the core). Its
  microphone stays open until it is pressed again or the page is left. While it is open five
  marks beside it light with the voice (`report_window/heard.rs` over `practice::heard_now`,
  looked at thirty times a second and only while they are on the page), so that a microphone
  that hears nothing, or little, is seen at once, and four seconds without a voice are said
  beside it. They are the Mac's own (System Settings, Sound: 7 by 15 points) in the system's
  grays; `NSLevelIndicator` draws the framed boxes of an earlier macOS. The level rises
  fast, falls slowly and has to go well past the middle between two marks to change one, so
  that they follow the voice and not its syllables: they are beside a text being read, and a
  meter with an edge that ran to and fro, some 240 points a second, took the eye off the
  words. Nothing moves; a mark fades where it stands, about once a second, and with Reduce
  Motion is lit or not. A ring round the button that swelled with the voice was taken for
  the button's own edge. A try of a word or a sentence has the same marks: a word said alone
  is long enough to light them. What comes in is cut into stretches: at a pause of 0.7 s,
  which is the end of a sentence read aloud and longer than a comma; at a shorter pause the
  longer a stretch gets, down to a breath after 20 s; and at 25 s wherever the person is, as
  the last resort, since a cut inside a word costs the word its score. Each stretch is kept
  as a clip (`sov_core::session::keep`) and transcribed and scored at once by the night's
  own code (`nightly::clip_now`), on a thread of its own while the next stretch is being
  said. With both engines loaded that takes about a fifth of the stretch's length (measured
  2026-12-20: 34 s of speech in 6 s, after 6.5 s to load the two models, once). The page is
  read from what is kept (`session::said`): a line for each stretch, whole, since the
  transcriber cuts its segments in the middle of sentences; the newest first, so that the
  line just said is always in one place; its weak words underlined. What makes a word weak
  goes by how it was said and not by where (`scale::Manner`, `report::judged`), as the
  score's 100 does: a person is held to what natives manage who do the same. What is said
  freely has the one rule of all speech. Of a text that is read, and of a word or a sentence
  tried, more is asked: the aim is `engine::Aim::Native`, which asks the engine's second
  question ("was it this sound or its nearest?") of the vowels too, and a word of grammar is
  evidence, by that second question alone. Measured on 2026-12-26: read aloud, those two
  mark 1 and 1 to 2 of 100 words for natives, 3 and 8 for Russian speakers; talking, 6 and 9
  for natives of North America, 7 and 9 for learners, so that of speech they would say
  nothing. Of single words by the Mac's voices the vowels add 6 of 100 to the American ones'
  and 28 to a Russian one's; a right word is still refused about one time in six, and is
  asked for once more. A clip's manner is in its transcript (`session::manner_of`). A bar on
  the whole word at the strictest the engine takes was tried for a day and taken out: it
  told a native voice from a learner's, and a person's best reading from their heaviest
  accent not at all (`engine::STRICTEST`; its verdict is still kept beside the first,
  `strict` in `word_scores`, null for speech). The line under a word says how far off it was
  (`engine::Weakness`), by its shape and its color (`parts::underline`): solid and red where
  the engine does not accept the word at its default, dotted and orange where it does and a
  sound of it came out as another. The rating is the engine's one for both, which no
  strictness moves, in the color a score has everywhere (`scale::grade`). The lines are a
  log of everything said into the page that is still kept, a row for each sitting, ten
  listed at a time, which opens in place on its lines in the order said
  (`session::sittings`: a new one begins after ten minutes, with another text, and with the
  same text begun again). A sitting goes by its reading's name where its lines are of one of
  the app's, which a sentence that was read is known by, being kept in the text's own words,
  else by the first words said. The one just said is open and the others are closed, until
  the person turns one over (`Practising::turned`). The session's rating, counted since the
  microphone was last opened (`session::Tally`: the engine's ratings of the clips, weighted
  by their words), is at the end of the microphone's row once something is rated
  (`report_model::rated_now`), the same in every way to practice. The day's is under
  **Today** (`report_model::practice_day`), as the Summary sets a day of speech: the average
  over the chart it is the average of, which has a bar for each minute something was said in
  (`session::Minute`: a minute begins with a stretch, so the time between two readings
  leaves no hole) and holds the last sixty of them. A day of one minute has no such part:
  its rating is its sitting's. (One number for both, of the session over a chart of the day,
  and moved over the text while one was read, was not to be told apart.) The rating of the
  last seven days' speech (`week_rating`, the Summary's week), to hold the day against, is
  under the pointer.
- **An underlined word says under the pointer what was off in it, and opens its page:** in a
  line of practice, in what came of a try of a sentence, and, where it is the page's own
  word and there is nowhere to go, in the sentences of a word's page. A line is a label,
  which says nothing of where its words are and has one help for all of its text. So a view
  lies over it (`report_window/weak.rs`) that finds the words by laying the text out again
  as the label's cell draws it (`parts::places_of`), has a note on each, and takes the
  pointer on the ones that lead somewhere: a hand, and a click that opens the page. It has
  to take the pointer to change it: macOS gives a view that lets the press through no say in
  the pointer's shape. A press that moves is a drag, and is given to the label's editor to
  select the text. The `voiceover` subcommand checks that every underlined word is found.
  The word opens under Practice as a word of the Summary's list opens under the Summary
  (`Target::Spoken`), and one named by a try on another word's page stays under that word
  (`Target::OfWord`). Its page is of every time the word is still kept, the line just read
  among them, whatever the week's list has of the word: that list is of speech.
- **The note is the sound's name and no more,** "r as in red": how weak the word was, its
  line says already, and that it can be clicked, the hand. Of a dotted word they are the
  sounds that came out as another, which is what made it weak; of a red one every weak
  sound, or else the stress (`report::off_in`); two at the most, the furthest off first.
  What was said in place of a sound is not told: the engine's guess at that is right half
  the time. VoiceOver has the notes as the line's help.
- **What is said there is a clip of the app's own, and no speech.** A session's clips name
  School of Voice itself as their app (`session::APP`). They are kept, purged and searched
  as any clip is, and that app is what leaves them out of everything that says how a person
  speaks: the report, the days it has, a day's rating and its hours, the history, the apps
  speech came from (`db::SPEECH`, in each of those queries). A night that scores one renews
  no day's report for it. Reading aloud with care would flatter every number it joined; a
  number of practice is shown on the Practice page and nowhere else.
- **A try at a sentence is practice and nothing else.** Reading one's own words back is
  easier than saying them in the middle of something, so the try counts for nothing in
  speech. With a history kept, the day becomes one the word was practiced on
  (`history::note_practice`), which is the mark under it, and so does a sentence read of the
  word's own reading (`report_window::note_practised`); no rating is kept of it, since the
  engine's rating is of the line, and nothing of the line is written anywhere.
- **A try at a word has three grades and no number.** A score has the accent in it, which is
  told from six words up; what is left of it for one word tells nobody apart. Of 4657 words
  of the Speech Accent Archive, each by itself, the middle one of 110 natives was at 96 and
  of 80 Russians at 95; the second engine, on 400 of them, gave 97 and 95 (2026-12-26). For
  a number the page has **Practice These Sentences**: Practice, with a reading made of the
  sentences the page has, in its order, of each the part a try of it asks for
  (`report_model::to_read`), so that what opens is what was seen. It is gone with the
  window, and never named in the settings. A try is *not yet* when the engine would not
  accept the word, *clean* when its score is good (95, near where the lowest tenth of a
  fluent voice's words began) with every sound accepted and every consonant come out as
  itself, and *close* otherwise; a person reads Not yet, Right and Almost. A try that is not
  clean names the sounds the engine would not accept, with what the second engine heard in
  their place, or the lowest sound when it accepted all of them. When the engine doubts the
  recording itself, the try says so. The engine's rating of a try is kept (the history's row
  of the day, the best try) and printed in a terminal, where engines are compared.
- **Under a try, how to make the sounds it came out weak in**
  (`report_model::attempt_advice`): for two sounds at most, each by its name with what an
  engine that names it heard there, unless the page explains the sound already. A try goes
  wrong in another sound than the day's speech did as often as in the same one, and the name
  of a sound alone is no direction.
- **A result opens under its line**, on a plate of its own, and the lines under it move down
  for it: it belongs to the line, and a place kept empty for it under every line would be
  most of the page. It is to be taken in at a glance (`report_model::verdicted`): on one
  line what was off, after a dot in its color, in the serif face and larger than what is
  under it. Of a sentence the line has the page's word and the others that came out weak, by
  name and underlined ("Right this time, but wait was weak", "Still weak: r as in red. Also:
  wait", where the page's word names its sound itself): the sentence printed again under
  "Right this time", with another word underlined in it, read as one taking back the other.
  The whole of it as sentences (`outcome_text`) is VoiceOver's. **This Try** beside it plays
  the try back. The last try stays there, dimmed, while the next one is said, with
  "Listening" and then "Scoring…" over it.
- **One symbol for each thing done, wherever it stands** (`parts::Round`): the loudspeaker
  is the Mac's voice, the speaking figure the person's own recording (two plays side by side
  would not say whose voice each is), the microphone a try. At the end of every line stand
  the speaker and then the figure; a line's speaker says what a try of the line is asked to
  say (`report_model::model_says`). In a line they are symbols without a frame
  (`parts::quiet_button`), since framed they would weigh more than the lines, and all of one
  gray, the microphone too: the accent says where to begin, once on a page. The stop of an
  open one is a white square on red wherever it stands; under a word's name each is a button
  with its name on it. The microphone there, as the Practice page's, has the accent color,
  and is red while it is open. A button that started a sound shows a stop until the sound
  ends and stops it (`report_window::playing_from`); the Mac's voice counts as sounding from
  the moment it is asked, since its synthesizer says it is not speaking until it has begun
  (`sound::Player::is_busy`). While one microphone is open the others wait.
- **No glass in a page.** Glass is the system's for what floats over a page: the toolbar and
  the sidebar. A button set in a page, or on the sidebar, which is glass itself, is a push
  button as it comes, and the one a page is there for has the accent (`parts::accented`).
- **The summary** is a page of the `Standing`. It opens with the chart of speech
  (`report_model::speech` over a `Trend`): a choice of Day, Week, Month and Year, the way to
  the stretch before and after and to the latest, the stretch's rating set large, called
  Pronunciation, over how it stands against the stretch before (`Trend::before`), and bars
  on one scale whatever the stretch (50 to 100), in the system's red, orange or green by
  where the score stands (`chart::graded` of `scale::grade`), with a dashed line at 100,
  called Native. Three colors and no yellow: a bar of system yellow on white is hardly
  there. Up to twelve bars have their value written in their top (`chart::ink_on` picks the
  ink that reads on the bar), where it cuts no line and is plainly the bar's: under the name
  of the day or the hour it read as a second row of the names. Any bar has it under the
  pointer. A slot of fewer than fifty words has their count in place of a bar, or a stub
  where a month's slots are too narrow to write in, and a stretch of so few has no color;
  neither is held against anything (`trend::ENOUGH_TO_GRADE`, `Bar::is_thin`): on few words
  a rating is mostly luck, and the shortest clips rate some ten points over the long ones.
  It counts in the averages as every word does. The minutes of practice are left as they
  are: they are of the same texts, read again. The window opens on the span that holds what
  has come since it was last opened (`trend::span_since` over `Settings::last_look`: the day
  up to a day later, the week up to seven, the month up to thirty-one, else the year), so
  someone who looks every morning opens on the day and someone back after a week on the
  week. A stretch opens ending with the newest day that has a rating, since today's speech
  is rated tonight, and is called by its first and last day unless it is a month or a year
  of the calendar. A bar with a rating is the way into the stretch it stands for
  (`trend::inside`: a month of a year, the week up to a day of a month, a day of a week);
  the whole of its column takes the click (`chart::slot_at`), and the pointer is a hand over
  it. It does what the choice of span and the steps to the period do, which is how the
  keyboard and VoiceOver get there. Then the words of the same stretch (`trend::words`,
  worded by `report_model::words_part`): the ones that moved since the stretch before, the
  furthest first, and when more are asked for every other word of the history said in it.
  The words to work on are the list beside the page, and are not set out a second time.
  Fewer than three times said on either side is a number and no comparison
  (`trend::ENOUGH`). Speech is the only measure on the page. A word opened from the list
  stays under Summary in the sidebar, as one opened from the bookmarks stays under
  Bookmarks.
- **A word's page** is in the order it is used: how often it came out right, what can be
  done with it, the sound to work on and how it is made, which is read before a try, the
  sentences, and last its history (`Page::history`): a chart of its last 30 days with a slot
  for every day up to today, and in it where the word was said a stack of strips, one for
  each time it was said, full where it came out right and an outline where it did not
  (`chart::Bars::Said`), of one size on every word's page; where the busiest day has more
  times than strips fit, the stacks are in proportion to it and each has its number
  (`chart::strips`: a part with one time in it keeps a strip), and under each day it was
  practiced on the sign Practice has in the sidebar, the outline of a microphone. (It was a
  full microphone at first, which is the button that records; then a dot, which is how
  something came out.) (A bar as tall as the share that came out right had no bar at all on
  a day the word went wrong its one time.) The sound to work on leads to its page where it
  is a habit and has one. A word of the history with nothing kept of its speech has its
  name, when it was last said, and the chart. Its sentences are in the order the core gives
  a word's times (`report::focus_word`): the weak ones first, and among them the newest.
  They are of a week, so each has its day beside its time. The count under the word's name
  is of the report's week, which is called "this week" only while it ended today or
  yesterday, the day the night's run scores, and by its last day after that
  (`report_model::week_name`).
- **A day and a time** are written by `dates.rs` and nowhere else: in English, in the order
  and with the clock of the Mac's region (`NSDateFormatter` with a template, for English of
  that region; the system's own locale when the Mac is in English), and by the Gregorian
  calendar, which is the one the weeks and months are cut by. Under test it writes one fixed
  way, so that no test depends on the Mac it runs on; the system's way is tested for regions
  named in the tests.
- **A chart** (`chart.rs`) is a view that draws plain data: a bar for each day that has a
  value, or for a word a strip for each time it was said (`chart::Bars`), and a mark under
  each day that is marked, in a row with its name at the end. It reads without color: the
  foot of a scale of ratings and the level to reach (dashed, with its name) are written as
  numbers, and VoiceOver gets the chart as a sentence. It is drawn in system colors, so
  light and dark are AppKit's. A chart names some of its slots (the days of a week), from
  the newest back, leaving out a name that would run into the one after it, and may color
  each bar by its value; a chart of up to twelve bars has each value written in its bar, so
  the color only repeats a number.
- **A sound's page** lists the words the sound came out weak in as the bookmarks list
  theirs: each a button that opens the word's page, with how often the word came out right
  in the week. A word opened from it is shown with the list still on the sound
  (`Target::OfSound`).

What the window says is decided in `report_model.rs`, as plain data, and tested there; the
window lays it out. `school-of-voice window` draws it into a PNG without showing it.

## The Settings window (`settings_window.rs`, `form.rs`)

In the shape of a Mac app's Settings: a toolbar of panes, one shown at a time, the window
titled after it and as tall as it. A pane is a column of rows: a title and a standard
control at the trailing edge, with a gray line under the title only where it says how things
stand (a meeting now would not be recorded) or what the choice does that its name does not
say. What else there is to know of a control is its help (`Row::help`): under the pointer,
and to VoiceOver.

A pane is one evenly spaced list, or several under small gray headings (`Form::heading`): a
wider gap that no heading names reads as a slip.

- **General:** how the app itself behaves. Whether it opens at login, whether it is in the
  Dock, whether opening the window asks for a newer version, and the version with **Check
  Now**, which asks at once: the one way to ask with the switch off, or with no Dock icon,
  where the app has no menu of its own. What came of it is said in that row (`Checked`).
- **Recording:** what is recorded. The microphone, whether a person's own side of meetings
  is recorded, and while it is, the output that decides it: its name, what would happen to a
  meeting held now, and for one the Mac cannot be sure of whether it is headphones or
  speakers. The Mac's own speakers are known for what they are and offer nothing to say.
- **Apps:** in which apps, in parts by how a person is recorded in them (`Kind`), each with
  its switch. A new app has a choice in its place, and an app for private calls has nothing.
- **Scoring:** how speech is judged. The language, the time of the nightly run, and the
  scoring engine where a command chose another than the one offered. While what the engine
  chosen needs is not installed, a row under it says so and has an Install button; during
  the install the row names each step beside a spinner, and a failure is shown there with
  its reason. The app runs the install (`engines::install_missing`, one at a time whoever
  asks) and the window only shows it.
- **Storage:** what is kept and for how long. Under **Recordings**, the days they are kept
  and a button that shows their folder in the Finder; under **History**, whether a history
  of words is kept, a row that clears it after asking, and whether a copy of it goes to
  iCloud Drive (the row says that iCloud Drive is off, or in red why the last copy failed).

The window writes nothing. It shows `SettingsValues` and reports each change a person makes
as a `Change`. The app makes the change in its own copy of the settings, sends the same
change to the capture service (the one writer, which acts on it at once: a meeting going on
is recorded from there, or no longer), and hands the window fresh values. A switch or a
pop-up is brought up to date in place; the rows are built again only when their words change
(the sound goes to another output, a microphone is plugged in).

- **Opening at login** is macOS's to keep (`login_item.rs`: the app as a login item of
  `SMAppService`), and a person can turn it off in System Settings too. So it is no setting:
  the switch shows what macOS says when the window comes to the front, a click asks macOS,
  and the row says in red when macOS waits for approval or refuses. Started at login the app
  shows what any launch shows: the menu bar item, and no window once the setup is done.
- **Where the sound goes** reaches the window while it is open: the capture service says so
  when it changes (`Event::Output`), on the same notice from Core Audio that it acts on
  itself. Which microphones there are is read when the window comes to the front.
- **A change of the nightly run's time** schedules the run again. A timer cannot be taken
  back, so each scheduling has a number, and a timer that fires with an old one does
  nothing.
- **Without the capture service** nothing can be kept, so every control is off and the pane
  says why.

What is set once is in this window. The menu says what is happening and holds what is done
in the moment: the pauses and the report. `school-of-voice settings` draws the window into a
PNG without showing it.

## Accessibility (`look.rs`, [ACCESSIBILITY.md](../.github/ACCESSIBILITY.md))

- **Names.** A button with words on it is called by them (VoiceOver and Voice Control alike)
  and what it does is its help; a button with a symbol alone is called by what it does. Left
  alone, AppKit calls a button with a symbol by the symbol's own description ("volume
  high"), so every button gets its name set. A decoration (an anchor's symbol, the parts of
  a Summary number) is taken out of what VoiceOver stops on.
- **What arrives by itself is said.** The rating of a practice try comes seconds after the
  button was pressed; the window posts it as an announcement. Nothing is announced while a
  try is being recorded, since the microphone would hear it.
- **The keyboard.** What the report window does most, a menu entry does too
  (`report_window::Command`: search, back and forward, the Summary's earlier, later and
  latest stretch, the size of the text, Hear It, Record, the bookmark), and the entry is
  offered only while the window can do it (`report_window::offer`, through the menu target's
  `validateMenuItem:`). The other buttons are standard controls, reached with Full Keyboard
  Access.
- **Colors** are the system's dynamic ones, resolved when drawn, so light, dark and Increase
  Contrast need no code; the one exception is a number written in a bar, which is black or
  white, whichever reads better on the bar's color as it is drawn then (`chart::ink_on`).
  The gray of a sidebar heading is AppKit's own (it colors a group row itself).
- **Motion.** Two things are animated: the Settings window's change of height, which is
  skipped with Reduce Motion, and the marks of an open microphone, which fade in and out,
  and with Reduce Motion are lit or not.
- **Checking it.** `school-of-voice voiceover` builds a window without showing it and prints
  what VoiceOver would stop on: the kind, the name, what it holds, the help. A control with
  no name is marked and fails the command. For a control that answers through its cell it
  reads the name set on the control, which is what an assistive app is given (compared with
  the system's own view of the running app, 12-09). `--dark` and `--light` on the picture
  subcommands draw a window in either appearance.

## A newer version (`updates.rs`, the `mac-app-updater` crate)

The asking, the download, the proof and the swap are a crate of their own, shared with Stage
Manager, whose code it was: one GET of the repository's `releases/latest` with no cookie, no
cache and a fixed language; the release's `School-of-Voice.dmg` from `github.com` and the
host its downloads redirect to, and from nowhere else; the app on it held to the running
app's own designated requirement (so the microphone's approval carries over), the same
Developer ID team, Gatekeeper's word that it is notarized, and a newer version; then a
helper, this same executable started with `--update-helper` as the app quits, that exchanges
the two bundles, opens the new one and puts the old one back if the new one does not come
up. The release signs the disk image as `<bundle ID>.dmg` and staples the app before the
image is built (`scripts/release.sh`), which is what the proof reads.

What is the app's own is when and where:

- **GitHub is asked when the window is opened**, if the person has **Check for updates** on,
  nothing is known yet and a day has passed since the last answer (`updates::asks`; the time
  is in `.update-checked` in the data folder). **Check for Updates…** in the app's own menu
  opens the window and asks at once, and **Check Now** in Settings asks and answers there;
  the menu bar item's menu keeps to what is used day to day and has neither. There is no
  timer: someone who never opens the window is told nothing, and nothing is asked for them.
- **It is said in a sheet on the window it was asked from** (`alert.rs`, Stage Manager's:
  the standard `NSAlert` begun as a sheet, which runs no modal loop, so the capture service
  goes on reporting while it waits). With that window gone meanwhile, what there is to say
  is held until the app's window is opened again (`updates::present`): it never stands by
  itself over what a person is doing. It never brings the app forward: the answer comes from
  the network when it comes, and an alert that took the keyboard from the app a person is
  dictating into would have its first button pressed by their next Return. One rule gives
  each button its keys (`alert::keys`): the first answers Return and the cancel button
  Escape; a button that takes something away is never Return's, nor is any where one of
  several has to be chosen; an alert's only button answers both, with Return as its own key
  and Escape through a monitor of the keys typed in the app's windows, since AppKit gives a
  button one key. The offer has **Install and Relaunch** (**Download** in a copy that cannot
  replace itself: one in a folder it may not write, or a build that is not the developer's),
  **Later**, which is also Escape and the window closing, and **Skip This Version**
  (`.update-skipped`: the window's own asking then says nothing of that version or an older
  one; asking by hand still does). Any answer is the day's. Nothing newer, and no answer
  from GitHub, are said only to someone who asked. What goes on meanwhile, the download and
  the wait for a recording to end, is a line at the foot of the sidebar (`updates::line`).
- **It goes in on the click, and not under a recording.** The download and the proof run at
  once; a copy that is ready while the capture is recording waits for the status that ends
  it. The app then quits its own way, and the new version opens the window again
  (`.reopen-window`).
- **The helper knows the new version runs** from the lock: the copy that holds it writes its
  process and version into it once it is up (`updates::say_running`).
- **When it did not go in**, the helper's note is said in a sheet the next time the window
  opens.
- **Every sentence is this app's.** The crate words nothing for a person: it says why a copy
  cannot replace itself, what failed while a version was made ready and how the helper left
  things as values, each with a detail for the log, and `updates.rs` has the words for each
  (`refusal_words`, `failure_words`, `note_words`), so they can be said in another language.
  What was downloaded and refused (another developer's, not notarized, not newer) is not
  offered again as a download by hand: the page has the same file.

A build with the `update-test` feature takes a version to offer and a local disk image from
the environment in place of GitHub, and a locally signed copy trusts its own signature
(`docs/DEVELOPMENT.md`). A release is never built with it.

## The menu bar item (`status_item.rs`, `glyph.rs`)

The app is an accessory: the menu bar item and no Dock icon. With **Show in the Dock** on it
takes the regular activation policy instead, at launch and when the switch is flipped, so it
has a Dock icon (a click opens the report, through the delegate's reopen) and its menus
show. The bundle stays `LSUIElement`, so nothing flashes in the Dock at launch for a person
who has it off.

The menu is short: what the app is doing with anything that is wrong under it, **Open School
of Voice**, **Pause** with its three lengths (or **Resume** during one), **Settings…**, out
of the Dock **About School of Voice** (`about.rs`: AppKit's standard panel, with the
version, the build number and the commit from the bundle's Info.plist, two links that a
click hands to the browser, and **Acknowledgements**, which opens the notices of what the
app is built from and of the engines it installs: `THIRD-PARTY-LICENSES.txt` in the bundle,
written by `scripts/licenses.py` at each bundle) and **Quit**. In the Dock the app's own
menus show too (the app menu, File, Edit, View, Word and Window), and About is there, with
**Check for Updates…**, and not in the item's menu. Which entries show is
`status_item::items`, a function of the state.

Four forms in one box, each the ring of the app icon's θ, told apart by the shape inside it:
three level bars while waiting, a dot while recording, the two bars of a pause button while
the person has paused it, a slash while a call or a meeting on speakers keeps it from
recording. The image is a template with no tint in any state, so the menu bar gives it the
color of the items beside it. A tint is not drawn as its color there: red came out black
over a wallpaper that makes the other items white (seen 12-08).

## Threads

- **Main**: AppKit. Owns the menu bar item and the app's state.
- **capture**: the capture service (`sov_core::capture::spawn`). Owns the audio stream,
  which on macOS belongs to the thread that opened it, and is the only writer of the
  settings, and of every clip but those of the Practice page. Told what to do through its
  handle (a channel); tells the main thread what happened through GCD.
- **nightly**, **report-work**: the nightly run, started by the timer or from the report
  window. Writes transcripts and scores through a connection of its own, and holds
  `nightly.lock` so that two runs never overlap.
- **install**: an install asked for in the Settings window, and the update of the engines as
  the app starts (one asked for in the report window runs on **report-work**). One at a
  time, whoever asks.
- **practice-microphone**: one while a session on the Practice page has the microphone open.
  Takes what comes in and hands it to the session's thread (**session**, or **reading** for
  a text that is followed), which waits for the engines: Stop closes the microphone at once,
  however long an engine takes to answer. What is said freely is kept, transcribed and
  scored on **session-scoring**, a stretch at a time.
- **practice**: one per try. Opens the microphone, records a word, has it scored. The window
  takes a result only from the try its page waits for; one left behind is still scored and
  counted.
- **engine-exit**: lets go of an engine's process (at a change of engine, five minutes after
  the last practice, when the window closes), which can take seconds the main thread is not
  to wait.
- **history**, **history copy**, **clear history**, **bookmark**: short-lived, each with a
  connection of its own: taking scored days into the history at the start, bringing the copy
  up to date, clearing, writing a bookmark.
- **engine-answers**: reads the engine process's answers, so that a call can give up on a
  process that hangs.
- **mic-watch**: woken by Core Audio's listeners, reads who holds the microphone, hands
  changes to the capture thread.
- **the audio thread** (Core Audio's): the device's callback. Averages the channels to mono
  and pushes into the ring; no allocation, no locks.
- **signals**: waits for SIGTERM and SIGINT and quits the app the way the menu does.

## Storage

`~/Library/Application Support/School of Voice/` (Application Support, so there is no
file-access prompt): `coach.db`, `clips/YYYY-MM-DD/HHMMSS-mmm.opus`,
`tries/<engine>-<language>/<word>.opus` (the best practice try of a word), `engines/` (the
Python environment and the models) and `work/` (one recording at a time, while an engine
reads it). Folders are 0700, files 0600. The log is
`~/Library/Logs/School of Voice/YYYY-MM-DD.log`. It says when a person was recorded and
names no app and nothing that was said; a day's log goes with the recordings, and after a
week at the most.

| Table | Holds | Kept |
| --- | --- | --- |
| clips | path, start, duration, the app, status | the retention |
| transcripts | text, the segments with their words, times and confidence | the retention |
| word_scores | word, where it is in the clip, score, its sounds, engine | the retention |
| clip_skips | a clip an engine would not judge, and its reason | with the clip |
| clip_ratings | a clip's rating by an engine, as a sum over its words, and the words; how native it sounded, the same way | with the clip |
| practice_attempts | word, rating, the rating before, engine | the retention |
| best_tries | word, engine, rating, the recording's file under `tries/` | the retention |
| bookmarks | word, whether it is marked, the day that changed | until taken off; thirty days more where a copy has to tell another Mac |
| progress_stats | date, sound, average score, count | until cleared |
| day_totals | date, engine, words counted, words accepted, the day's rating as a sum and its words, how native the day sounded the same way | until cleared |
| hour_totals | a day's hour, speech or practice: how long, its words and their rating, how native it sounded | until the person clears the history |
| other_word_days, other_day_totals, other_hour_totals, macs | the same as another Mac of the person's counted it, and when its file was written | until the person clears the history |
| word_days | date, engine, word, said, weak, tries, sum of ratings, best, last | until cleared; written only while a history is kept |
| word_sounds | word, its sounds by the engine's dictionary | as long as the word is in word_days or bookmarked |
| unrecorded_apps | an app that had the microphone and was not recorded: its bundle ID, the day, how many times | the retention |
| settings | the settings as one JSON value; beside it when the history was last cleared, and this Mac's ID in the copy | |

`engine` is in the keys of everything scored, so two engines can score the same day side by
side. A sound's row in `word_scores` holds what the second engine heard in its place, and
goes with the word.

## Calls outside the SDK

One: `responsibility_get_pid_responsible_for_pid`, which tells which app macOS holds
responsible for a process (it is how the system itself decides whose microphone permission
applies). It is looked up by name at run time; without it, attribution falls back to the
process tree.

## Where this differs from the first plan, and why

- **Mic-off detection.** The plan watched the device's "running somewhere" flag. That flag
  never turns off while we record ourselves, so the per-process view is used instead. It
  also made the block list sound: a call in the background is seen as a call even with an
  editor in front.
- **Native UI instead of a web view.** AppKit from Rust, as a menu bar app this small should
  be, and no web runtime in the bundle. Other systems get their own native UI.
- **No `pmset` wake and no launchd job.** The first needs root, and the app runs all day
  anyway: a timer on the wall clock starts the run at its hour, or at the first wake after
  it. On a laptop the run will often happen in the morning, so it runs at background
  priority.
- **Speech detection without a model, for now.** Silero through ONNX Runtime would add about
  20 MB to an app of a few megabytes for a job the level threshold does.
- **OpenPronounce's license.** Its repository says AGPL-3.0 from version 1.0 on, not MIT as
  the plan had it. The GPL, which the app is under, allows the two to be joined, but the
  AGPL's terms would then hold for the whole. So it is an engine the person downloads and
  that runs as a separate process, never bundled or linked into the app. Pronunciada
  (Apache-2.0) stays the default.
- **Per-word statistics are not anonymous.** A list of the words someone says is content.
  The plan kept per-word averages for good. For a while only averages by sound were kept;
  then the person using it asked to see words get better over weeks, which cannot be shown
  from a week. So a history of words is kept after all, cut down to what that needs: only
  the words that gave trouble or were practiced, numbers only, a setting to turn it off, and
  a button to clear it.
- **Transcribing in the engine process, not in the app.** The plan had whisper.cpp built
  into the app. Python is needed for the scorer anyway, so the transcriber runs in the same
  environment: one install, one lock file, and no C++ toolchain in the app's build.
- **The large Whisper model.** The plan had a mid-size one. On the first real clips the
  small model's mishearings came back as mispronunciations. How it stands beside other
  transcribers is in [TRANSCRIBERS.md](TRANSCRIBERS.md).
- **The Mac's voice as the model.** The plan had Kokoro or Piper, a download each. The
  system's voices are there already; a better one is a later choice.
- **Levels, and a second question.** The plan ranked "weakest words". A day has too many low
  scores for a ranking to mean much, so words are sorted by how much evidence there is that
  they are a habit; and the engine's main score alone misses a word said as its near twin.
