//! The subcommands: ways to look at what the app does, from a terminal.
//!
//! They use the same data folder as the app (`SCHOOL_OF_VOICE_HOME` moves it). A recording
//! made from a terminal is made under the terminal's microphone permission, not the app's.

use std::process::ExitCode;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use objc2::rc::Retained;
use objc2_app_kit::NSWindow;
use objc2_core_foundation::CFRunLoop;
use objc2_foundation::MainThreadMarker;
use sov_core::capture::{self, Deps, Event, Status};
use sov_core::engine::ScorerKind;
use sov_core::paths::local_time;
use sov_core::policy::Verdict;
use sov_core::{DataPaths, Db, Language, Settings, audio, now_ms, retention};
use sov_platform::cpal_capture::{CpalCapture, input_devices};
use sov_platform::{FrontmostApp, MicActivity, MicSnapshot};
use sov_platform_macos::{MacFrontmost, MacMicActivity, data_dir, log_dir, sound_output};

use crate::look::Appearance;

pub const HELP: &str = "\
School of Voice

  school-of-voice                    run the app (the menu bar item)

Looking at what it does:
  school-of-voice mic                who has the microphone now, and on every change;
                                     says for each moment whether it would be recorded
  school-of-voice sound [SECONDS]    which apps have sound going out, for SECONDS (30): each
                                     change, then how much of the time each had a stream open
  school-of-voice capture            run the capture service here, printing what it does
  school-of-voice clips [N]          the newest N clips (20)
  school-of-voice export ID FILE     write clip ID as a WAV file
  school-of-voice import FILE WHEN [APP] [DAYS]
                                     put a recording (16 kHz mono WAV) into a test data folder
                                     as a clip begun at WHEN (2026-12-07T10:15, local) in APP
                                     (a bundle ID), to be scored by the nightly run; DAYS sets
                                     how long that folder keeps its recordings. Only with
                                     SCHOOL_OF_VOICE_HOME set: never into a person's own data
  school-of-voice purge              remove what is older than the retention, now

The nightly run and the report:
  school-of-voice engines            whether the transcriber and the scoring engines are installed
  school-of-voice engines install    install the transcriber and the first scoring engine into
                                     the data folder (downloads)
  school-of-voice engines install openpronounce
                                     install the second scoring engine beside them
  school-of-voice engines use ENGINE score with ENGINE (pronunciada, openpronounce) from now on;
                                     quit the app first, and open it again after
  school-of-voice nightly            transcribe and score the clips that are waiting, now
  school-of-voice nightly --again    the same for every clip, forgetting earlier results
  school-of-voice report [DATE]      what to work on, for the newest day with scores or DATE
  school-of-voice progress [ENGINE] [LANGUAGE] [--json]
                                     where you stand over the weeks: your speech by the week,
                                     and each word in it; --json is the whole model
  school-of-voice practice WORD [ENGINE] [LANGUAGE]
                                     hear WORD, say it, and have the try scored and played back
  school-of-voice speak FILE         put a recording (16 kHz mono WAV) through the Practice page
                                     of a test data folder, and read it back as the page does
  school-of-voice read FILE TEXT     put a recording through a reading of TEXT on that page:
                                     the words as they are told, then each sentence as kept.
                                     With - for FILE: from the folder's microphone, for a minute
  school-of-voice score FILE WORD [ENGINE] [LANGUAGE]
                                     score a recording (16 kHz mono WAV) as a try of WORD
  school-of-voice score-line FILE WORD LINE [ENGINE] [LANGUAGE]
                                     score a recording as LINE said again, for how WORD came
                                     out in it

The nightly run, the report and practice use the language and the scoring engine chosen in
Settings. ENGINE (pronunciada, openpronounce) and LANGUAGE (en, es, fr, de, it, pt, ru)
name another for a single try; the second engine scores English alone.

Looking closer:
  school-of-voice devices            the input devices, and where the sound goes
  school-of-voice paths              where the data and the logs are
  school-of-voice glyph DIR          draw the menu bar glyph's four forms into DIR, large
  school-of-voice icon DIR           draw the app icon into DIR, in the sizes of an icon set
  school-of-voice icon-document DIR  write the app icon into DIR as an Icon Composer document
  school-of-voice window FILE [ROW [QUERY]] [--press NAME]... [--scroll N] [--dark|--light] [--width N] [--height N] [--on-screen|--show SECONDS]
                                     draw the report window into FILE (PNG), on ROW of its list,
                                     with QUERY searched for, after the buttons called NAME are
                                     pressed; N points wide, or tall, for a long page;
                                     --on-screen shows it for a moment and photographs it, as
                                     the screen draws it; --show keeps it on the screen and
                                     writes its number into FILE, for scripts/picture.sh,
                                     which takes the pictures that are published
  school-of-voice settings FILE [PANE] [--dark|--light]
                                     draw the Settings window into FILE (PNG), on PANE
                                     (general, recording, apps, scoring, storage)
  school-of-voice about FILE [--dark|--light]
                                     draw the About panel into FILE (PNG)
  school-of-voice alert FILE update|download|newest|unreachable|failed|refused|role|clear [--dark|--light]
                                     draw an alert into FILE (PNG): one about updates, or
                                     one of the two questions Settings asks
  school-of-voice alert-keys update|download|newest|unreachable|failed|refused|role|clear
                                     the button Return and Escape each answer in that alert;
                                     fails when a key answers another than it should
  school-of-voice voiceover report [ROW [QUERY]] [--press NAME]... | settings [PANE] | about
                                     what a window hands to VoiceOver: each thing it stops on,
                                     with its kind, its name and what it holds; a control
                                     without a name is marked, and fails the command

SCHOOL_OF_VOICE_HOME=<folder> keeps data and logs in <folder> instead.
";

type Outcome = Result<(), String>;

fn text(err: impl std::fmt::Display) -> String {
    err.to_string()
}

pub fn run(command: &str, args: &[String]) -> ExitCode {
    crate::log::to_stderr();
    let outcome = match command {
        "mic" => mic(),
        "sound" => sound(args),
        "capture" => capture(),
        "clips" => clips(args),
        "export" => export(args),
        "import" => import(args),
        "purge" => purge(),
        "engines" => engines(args),
        "nightly" => nightly(args),
        "report" => report(args),
        "progress" => progress(args),
        "practice" => practice(args),
        "speak" => speak(args),
        "read" => read(args),
        "score" => score(args),
        "score-line" => score_line(args),
        "devices" => devices(),
        "glyph" => glyph(args),
        "icon" => icon(args),
        "icon-document" => icon_document(args),
        "window" => window(args),
        "settings" => settings_window(args),
        "about" => about(args),
        "alert" => alert(args),
        "alert-keys" => alert_keys(args),
        "voiceover" => voiceover(args),
        "paths" => {
            println!("data  {}", data_dir().display());
            println!("logs  {}", log_dir().display());
            Ok(())
        }
        other => Err(format!("unknown command: {other}\n\n{HELP}")),
    };
    match outcome {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            eprintln!("school-of-voice: {message}");
            ExitCode::FAILURE
        }
    }
}

fn clock(at: i64) -> String {
    local_time(at).format("%H:%M:%S").to_string()
}

/// The database, if the app has made one. A subcommand that only reads never creates it.
fn existing_db() -> Result<(DataPaths, Db), String> {
    let paths = DataPaths::new(data_dir());
    if !paths.db().exists() {
        return Err(format!("no data yet in {}", paths.root().display()));
    }
    let db = Db::open(&paths.db()).map_err(text)?;
    Ok((paths, db))
}

fn settings() -> Settings {
    existing_db().ok().and_then(|(_, db)| db.load_settings().ok()).unwrap_or_default()
}

/// Watches which apps have sound going out, for `SECONDS` (30): each change as it comes,
/// then for each app how much of the time it had a stream open. It answers whether "an
/// app is playing" can stand for "the speakers are making sound": it cannot where an app
/// keeps its stream open while silent.
fn sound(args: &[String]) -> Outcome {
    let seconds: u64 = match args {
        [] => 30,
        [seconds] => seconds.parse().map_err(|_| "usage: school-of-voice sound [SECONDS]".to_owned())?,
        _ => return Err("usage: school-of-voice sound [SECONDS]".into()),
    };
    let name = |holder: &sov_platform::MicHolder| {
        holder.app_bundle_id.clone().or_else(|| holder.process_bundle_id.clone()).or_else(|| holder.executable.clone()).unwrap_or_else(|| format!("pid {}", holder.pid))
    };
    let output = sov_platform_macos::sound_output();
    println!(
        "the sound goes to {}",
        output.as_ref().map_or("no output".to_owned(), |output| format!("{} ({})", output.name, if output.headphones { "headphones" } else if output.own_speakers { "the Mac's own speakers" } else { "not known to be headphones" }))
    );
    let mut seen: Vec<(String, u64)> = Vec::new();
    let (mut samples, mut device_on) = (0u64, 0u64);
    let mut last: Option<(Vec<String>, bool)> = None;
    let until = std::time::Instant::now() + std::time::Duration::from_secs(seconds);
    while std::time::Instant::now() < until {
        let (playing, running) = sov_platform_macos::playing();
        let mut names: Vec<String> = playing.iter().map(name).collect();
        names.sort();
        names.dedup();
        samples += 1;
        device_on += u64::from(running);
        for each in &names {
            match seen.iter_mut().find(|(known, _)| known == each) {
                Some((_, count)) => *count += 1,
                None => seen.push((each.clone(), 1)),
            }
        }
        if last.as_ref() != Some(&(names.clone(), running)) {
            let who = if names.is_empty() { "nobody".to_owned() } else { names.join(", ") };
            println!("{}  output {}; a stream open: {who}", clock(now_ms()), if running { "running" } else { "stopped" });
            last = Some((names, running));
        }
        std::thread::sleep(std::time::Duration::from_millis(500));
    }
    println!("over {seconds} s: the output ran {} of 100 of the time", device_on * 100 / samples.max(1));
    seen.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
    for (app, count) in seen {
        println!("  {app}: a stream open {} of 100 of the time", count * 100 / samples.max(1));
    }
    Ok(())
}

fn mic() -> Outcome {
    let mic = MacMicActivity::new().map_err(text)?;
    let settings = settings();
    let show = move |snapshot: MicSnapshot| {
        let now = clock(now_ms());
        let sound = match &snapshot.output {
            Some(output) if settings.is_headphones(output) => format!("{} (headphones)", output.name),
            Some(output) => format!("{} (speakers, or not known to be headphones)", output.name),
            None => "no output".into(),
        };
        if snapshot.holders.is_empty() {
            println!("{now}  nobody has the microphone; the sound goes to {sound}");
            return;
        }
        let front = MacFrontmost.frontmost().and_then(|app| app.bundle_id);
        for holder in &snapshot.holders {
            println!(
                "{now}  {}  [process {}, {}, pid {}]",
                holder.app_bundle_id.as_deref().unwrap_or("no app"),
                holder.process_bundle_id.as_deref().unwrap_or("no bundle ID"),
                holder.executable.as_deref().unwrap_or("?"),
                holder.pid,
            );
            for output in &holder.outputs {
                println!("          plays on {}{}", output.name, if settings.is_headphones(output) { " (headphones)" } else { "" });
            }
        }
        println!("          in front: {}", front.as_deref().unwrap_or("nothing"));
        println!("          sound: {sound}");
        let verdict = match settings.verdict(&snapshot, front.as_deref()) {
            Verdict::Idle => return,
            Verdict::Record { app, trigger } => {
                format!("would record, for {} (because of {trigger})", app.as_deref().unwrap_or("no app"))
            }
            Verdict::Meeting { app, .. } => format!("would record your side of a meeting in {app}"),
            Verdict::Blocked { by } if settings.rules.is_meeting_place(&by) => {
                format!("would not record: {by} is a place for meetings, and recording them is off")
            }
            Verdict::Blocked { by } => format!("would not record: {by} is on the block list"),
            Verdict::Speakers { by } => {
                format!("would not record the meeting in {by}: the sound is not on headphones")
            }
            Verdict::NotAllowed => "would not record: nobody here is on the allow or dictation list (an app no list names is recorded in front, on headphones)".into(),
        };
        println!("          {verdict}");
    };

    println!("Who has the microphone (School of Voice itself is never listed). Start dictation to see it; Ctrl-C ends.");
    show(mic.snapshot().map_err(text)?);
    let _subscription = mic.subscribe(Box::new(show)).map_err(text)?;
    // NSWorkspace learns which app is in front from the main thread's run loop.
    CFRunLoop::run();
    Ok(())
}

static INTERRUPTED: AtomicBool = AtomicBool::new(false);

extern "C" fn interrupted(_signal: libc::c_int) {
    INTERRUPTED.store(true, Ordering::SeqCst);
}

fn describe(event: &Event) -> String {
    match event {
        Event::Status { status: Status::Idle } => "waiting for dictation".into(),
        Event::Status { status: Status::Recording { app } } => {
            format!("recording, for {}", app.as_deref().unwrap_or("no app"))
        }
        Event::Status { status: Status::Paused { until: Some(at) } } => format!("paused until {}", clock(*at)),
        Event::Status { status: Status::Paused { until: None } } => "paused".into(),
        Event::Status { status: Status::Blocked { by } } => format!("not recording: {by} is on the block list"),
        Event::Status { status: Status::Meeting { app } } => format!("recording your side of a meeting in {app}"),
        Event::Status { status: Status::Speakers { by } } => {
            format!("not recording the meeting in {by}: the sound is not on headphones")
        }
        Event::ClipSaved { clip } => format!(
            "clip {} kept: {:.1} s, for {}, {}",
            clip.id,
            clip.duration_ms as f64 / 1000.0,
            clip.bundle_id.as_deref().unwrap_or("no app"),
            clip.path
        ),
        Event::ClipDiscarded { reason, recorded_ms } => {
            format!("recording of {:.1} s not kept: {reason:?}", *recorded_ms as f64 / 1000.0)
        }
        Event::Calls { begun: Some(by), .. } => format!("{by} may be on a call"),
        Event::Calls { begun: None, .. } => "a call may be over".into(),
        Event::Purged { report } => format!("purged {} clips, {} files", report.clips, report.files),
        Event::Output { output: Some(output) } => format!("the sound goes to {}", output.name),
        Event::Output { output: None } => "the sound goes nowhere".into(),
        Event::Problem { message } => format!("problem: {message}"),
    }
}

fn capture() -> Outcome {
    let paths = DataPaths::new(data_dir());
    paths.ensure().map_err(text)?;
    // Two that record would keep everything twice, and the menu's pause would hold for one.
    let _lock = crate::app::lock(&paths).ok_or("School of Voice is running and records already: quit it first")?;
    println!("Capturing into {} (Ctrl-C ends, keeping what is being said).", paths.root().display());
    let handle = capture::spawn(Deps {
        paths,
        mic: Arc::new(MacMicActivity::new().map_err(text)?),
        frontmost: Arc::new(MacFrontmost),
        audio: Box::new(|| Box::new(CpalCapture::new())),
        events: Box::new(|event| println!("{}  {}", clock(now_ms()), describe(&event))),
        // Under the terminal's own permission: whoever runs it is looking.
        may_open: Box::new(|| true),
    })
    .map_err(text)?;

    // SAFETY: the handler only stores into an atomic, which a signal handler may do.
    unsafe { libc::signal(libc::SIGINT, interrupted as extern "C" fn(libc::c_int) as libc::sighandler_t) };
    std::thread::spawn(move || {
        while !INTERRUPTED.load(Ordering::SeqCst) {
            std::thread::sleep(Duration::from_millis(200));
        }
        handle.shutdown();
        std::process::exit(0);
    });
    CFRunLoop::run();
    Ok(())
}

fn clips(args: &[String]) -> Outcome {
    let limit = match args.first() {
        Some(n) => n.parse().map_err(|_| format!("not a number: {n}"))?,
        None => 20,
    };
    let (_, db) = existing_db()?;
    let totals = db.clip_totals().map_err(text)?;
    println!("{} clips, {:.1} min in all", totals.count, totals.duration_ms as f64 / 60_000.0);
    for clip in db.recent_clips(limit).map_err(text)? {
        println!(
            "{:>5}  {}  {:>6.1} s  {:<10}  {}  {}",
            clip.id,
            local_time(clip.started_at).format("%Y-%m-%d %H:%M:%S"),
            clip.duration_ms as f64 / 1000.0,
            clip.status,
            clip.bundle_id.as_deref().unwrap_or("-"),
            clip.path,
        );
    }
    Ok(())
}

fn export(args: &[String]) -> Outcome {
    let [id, file] = args else { return Err("usage: school-of-voice export ID FILE".into()) };
    let id: i64 = id.parse().map_err(|_| format!("not a clip ID: {id}"))?;
    let (paths, db) = existing_db()?;
    let clip = db.clip(id).map_err(text)?.ok_or_else(|| format!("no clip {id}"))?;
    let pcm = audio::opus_ogg::read(&paths.resolve(&clip.path)).map_err(text)?;
    audio::wav::write(std::path::Path::new(file), &pcm).map_err(text)?;
    println!("{file}: {:.1} s", pcm.len() as f64 / f64::from(audio::CLIP_RATE));
    Ok(())
}

/// Puts a recording into a test data folder as a clip that waits to be scored: speech made
/// for a test or a demonstration goes through the same run as a person's own, and what the
/// windows then show is what the engines made of it. Refused without a data folder of the
/// test's own, so nothing that was never said can get among a person's clips.
fn import(args: &[String]) -> Outcome {
    let usage = || "usage: SCHOOL_OF_VOICE_HOME=<folder> school-of-voice import FILE WHEN [APP] [DAYS]".to_owned();
    let (file, when, rest) = match args {
        [file, when, rest @ ..] if rest.len() <= 2 => (file, when, rest),
        _ => return Err(usage()),
    };
    if std::env::var_os("SCHOOL_OF_VOICE_HOME").is_none_or(|home| home.is_empty()) {
        return Err(format!("import is for a test data folder, never a person's own\n{}", usage()));
    }
    let began = chrono::NaiveDateTime::parse_from_str(when, "%Y-%m-%dT%H:%M")
        .ok()
        .and_then(|at| chrono::TimeZone::from_local_datetime(&chrono::Local, &at).earliest())
        .ok_or_else(|| format!("not a time like 2026-12-07T10:15: {when}"))?
        .timestamp_millis();
    let pcm = audio::wav::read(std::path::Path::new(file)).map_err(text)?;
    let paths = DataPaths::new(data_dir());
    paths.ensure().map_err(text)?;
    let db = Db::open(&paths.db()).map_err(text)?;
    if let Some(days) = rest.get(1) {
        let mut settings = db.load_settings().map_err(text)?;
        settings.retention_days = days.parse().map_err(|_| format!("not a number of days: {days}"))?;
        db.save_settings(&settings.sanitized()).map_err(text)?;
    }
    let rel = paths.new_clip_path(began);
    let to = paths.resolve(&rel);
    if let Some(folder) = to.parent() {
        std::fs::create_dir_all(folder).map_err(text)?;
    }
    audio::opus_ogg::write(&to, &pcm).map_err(text)?;
    let app = rest.first().map(String::as_str);
    let duration_ms = pcm.len() as i64 * 1000 / i64::from(audio::CLIP_RATE);
    let id = db
        .insert_clip(&sov_core::db::NewClip { path: &rel, started_at: began, duration_ms, bundle_id: app, frontmost_bundle_id: app, trigger: app })
        .map_err(text)?;
    println!("clip {id}: {rel}, {:.1} s", duration_ms as f64 / 1000.0);
    Ok(())
}

/// Puts a recording through the Practice page: cut at its pauses, each stretch kept,
/// transcribed and scored as it would be while it was said, then read back as the page
/// reads it, with the weak words between brackets.
fn speak(args: &[String]) -> Outcome {
    let usage = || "usage: SCHOOL_OF_VOICE_HOME=<folder> school-of-voice speak FILE   (16 kHz mono WAV)".to_owned();
    let [file] = args else { return Err(usage()) };
    if std::env::var_os("SCHOOL_OF_VOICE_HOME").is_none_or(|home| home.is_empty()) {
        return Err(format!("speak is for a test data folder, never a person's own\n{}", usage()));
    }
    let pcm = audio::wav::read(std::path::Path::new(file)).map_err(text)?;
    let paths = DataPaths::new(data_dir());
    paths.ensure().map_err(text)?;
    let db = Db::open(&paths.db()).map_err(text)?;
    let settings = db.load_settings().map_err(text)?;
    let began = now_ms() - pcm.len() as i64 * 1000 / i64::from(audio::CLIP_RATE);
    let kept = crate::session::of_recording(&pcm, began, &paths, &crate::engines::session(&settings), &settings)?;
    let said = sov_core::session::said(&db, settings.scoring(), sov_core::session::Since::one(began), &settings).map_err(text)?;
    println!("{kept} stretches. {}", crate::report_model::said_summary(&said.session, None));
    // What is read back is the log of all practice kept: the recording's own lines are the last.
    for line in said.lines.iter().filter(|line| line.said_at >= began) {
        let mut text = line.text.clone();
        for weak in line.weak.iter().rev() {
            text.insert(weak.at + weak.long, ']');
            text.insert(weak.at, '[');
        }
        println!("  {text}");
    }
    Ok(())
}

/// Puts a recording through a reading of a text on the Practice page, as if the text were
/// being read: says each word as the engine tells it, and each sentence as it is kept,
/// with the weak words between brackets.
fn read(args: &[String]) -> Outcome {
    let usage = || "usage: SCHOOL_OF_VOICE_HOME=<folder> school-of-voice read FILE TEXT   (16 kHz mono WAV)".to_owned();
    let [file, passage] = args else { return Err(usage()) };
    if std::env::var_os("SCHOOL_OF_VOICE_HOME").is_none_or(|home| home.is_empty()) {
        return Err(format!("read is for a test data folder, never a person's own\n{}", usage()));
    }
    let paths = DataPaths::new(data_dir());
    paths.ensure().map_err(text)?;
    let db = Db::open(&paths.db()).map_err(text)?;
    let settings = db.load_settings().map_err(text)?;
    if !settings.scorer.follows() {
        return Err(format!("{} does not follow a reading", settings.scorer.name()));
    }
    let sentences = sov_core::reading::sentences(passage);
    println!("{} sentences", sentences.len());
    let shown = sentences.clone();
    let say = move |event: crate::session::Event, at_ms: i64| {
        let at = at_ms as f64 / 1000.0;
        match event {
            crate::session::Event::Said { sentence, said } => {
                let words: Vec<&str> = said.iter().map(|place| &shown[sentence][place.clone()]).collect();
                println!("  {at:5.1} s  sentence {}: {} said well: {}", sentence + 1, words.len(), words.join(" "));
            }
            crate::session::Event::Read { sentence, .. } => println!("  {at:5.1} s  sentence {} read and kept", sentence + 1),
            crate::session::Event::Missed { sentence, unclear, next } => {
                println!("  {at:5.1} s  sentence {}: {}", sentence + 1, crate::report_model::missed_note(unclear.as_deref(), next != sentence));
            }
            _ => {}
        }
    };
    let began = if file == "-" { now_ms() } else { 0 };
    let (began, over) = if file == "-" {
        // From the microphone the folder's settings name, as the page would: until the text
        // is read, or for a minute.
        let (told, events) = std::sync::mpsc::channel();
        let session = crate::session::start_reading(
            settings.input_device.clone(),
            DataPaths::new(data_dir()),
            crate::engines::session(&settings),
            settings.clone(),
            crate::session::Shared { transcriber: Default::default(), scorer: Default::default() },
            crate::session::Text { sentences: sentences.clone(), from: 0 },
            move |event| {
                let _ = told.send(event);
            },
        );
        let until = std::time::Instant::now() + std::time::Duration::from_secs(60);
        let mut read = 0;
        loop {
            match events.recv_timeout(std::time::Duration::from_millis(200)) {
                Ok(crate::session::Event::Over(Some(problem))) => return Err(problem),
                Ok(crate::session::Event::Over(None)) => break,
                Ok(event) => {
                    read += usize::from(matches!(event, crate::session::Event::Read { .. }));
                    say(event, now_ms() - began);
                }
                Err(_) if std::time::Instant::now() >= until => session.stop(),
                Err(_) => {}
            }
        }
        (began, read == sentences.len())
    } else {
        let pcm = audio::wav::read(std::path::Path::new(file)).map_err(text)?;
        let began = now_ms() - pcm.len() as i64 * 1000 / i64::from(audio::CLIP_RATE);
        (began, crate::session::reading_of_recording(&pcm, began, &paths, &crate::engines::session(&settings), &settings, sentences, &say)?)
    };
    let said = sov_core::session::said(&db, settings.scoring(), sov_core::session::Since::one(began), &settings).map_err(text)?;
    println!("{} {}", if over { "Read to the end." } else { "Not read to the end." }, crate::report_model::said_summary(&said.session, None));
    // A recording is given a moment of room before its first word, which its first
    // sentence begins in.
    for line in said.lines.iter().filter(|line| line.said_at >= began - 1_000) {
        let mut text = line.text.clone();
        for weak in line.weak.iter().rev() {
            text.insert(weak.at + weak.long, ']');
            text.insert(weak.at, '[');
        }
        println!("  {text}");
    }
    Ok(())
}

fn purge() -> Outcome {
    let (paths, db) = existing_db()?;
    let days = db.load_settings().map_err(text)?.retention_days;
    let now = now_ms();
    let report = retention::purge(&db, &paths, now, days).map_err(text)?;
    let logs = crate::log::purge(&log_dir(), now, days);
    println!(
        "older than {days} days: {} clips, {} files ({} bytes), {} practice attempts; {logs} logs older than {} days",
        report.clips,
        report.files,
        report.bytes,
        report.practice_attempts,
        crate::log::kept_days(days)
    );
    for problem in &report.problems {
        eprintln!("  {problem}");
    }
    Ok(())
}

fn megabytes(bytes: u64) -> String {
    format!("{:.0} MB", bytes as f64 / 1e6)
}

fn engines(args: &[String]) -> Outcome {
    let settings = settings();
    let paths = crate::engines::engine_paths();
    let second = paths.scorer(ScorerKind::OpenPronounce);
    let describe = |installed: &sov_core::engine::Installed| {
        println!("  Pronunciada {} (scoring), its model {}", installed.pronunciada, megabytes(installed.scorer_bytes));
        println!(
            "  faster-whisper {} (transcribing), model \"{}\" {}",
            installed.faster_whisper,
            installed.whisper_model,
            megabytes(installed.whisper_bytes)
        );
        println!("  Python {}", installed.python);
    };
    let describe_second = |installed: &sov_core::engine::InstalledScorer| {
        println!("  OpenPronounce {} (scoring), its model {}", installed.version, megabytes(installed.scorer_bytes));
    };
    match args {
        [] => {
            match crate::engines::installed(&settings) {
                Some(installed) => {
                    println!("Installed in {}", paths.root().display());
                    describe(&installed);
                }
                None => match crate::engines::update(ScorerKind::Pronunciada) {
                    Some(update) => println!(
                        "An earlier version's engines are in {}. {} `school-of-voice engines install` brings it, and the app does by itself when it starts.",
                        paths.root().display(),
                        crate::engines::update_note(Some(&update))
                    ),
                    None => println!("Not installed. `school-of-voice engines install` puts them in {}", paths.root().display()),
                },
            }
            match second.installed_scorer() {
                Some(installed) => {
                    println!("Installed in {}", second.root().display());
                    describe_second(&installed);
                }
                None => println!(
                    "OpenPronounce is not installed. `school-of-voice engines install openpronounce` puts it in {}",
                    second.root().display()
                ),
            }
            println!("Scoring with {}", settings.scorer.name());
            Ok(())
        }
        [choose, engine] if choose == "use" => {
            let scorer = ScorerKind::from_id(engine).ok_or_else(|| format!("not a scoring engine: {engine}"))?;
            if !scorer.scores(settings.language) {
                return Err(format!("{} does not score {}", scorer.name(), settings.language.name()));
            }
            let (_, db) = existing_db()?;
            db.save_settings(&Settings { scorer, ..settings }).map_err(text)?;
            println!("Scoring with {}. The recordings still kept are scored by it at the next run.", scorer.name());
            Ok(())
        }
        [install] if install == "install" => {
            println!("Installing into {}", paths.root().display());
            let uv = crate::uv::ready(paths.root(), &mut |step| println!("... {step}"))?;
            println!("... with {}", uv.display());
            let launch = crate::engines::launch(&settings, false, true);
            let installed =
                sov_core::engine::install(&paths, &uv, &launch, &mut |step| println!("... {step}")).map_err(text)?;
            println!("Installed:");
            describe(&installed);
            Ok(())
        }
        [install, engine] if install == "install" && engine == ScorerKind::OpenPronounce.id() => {
            // The way the windows install it: whatever that engine still needs, the
            // transcriber included.
            let chosen = Settings { scorer: ScorerKind::OpenPronounce, ..settings };
            println!("Installing into {}", second.root().display());
            crate::engines::install_missing(&chosen, true, &mut |step| println!("... {step}"))?;
            println!("Installed:");
            second.installed_scorer().as_ref().map(describe_second).ok_or("the install left nothing behind")?;
            Ok(())
        }
        _ => Err(format!("unknown: engines {}", args.join(" "))),
    }
}

fn nightly(args: &[String]) -> Outcome {
    use sov_core::nightly::Stage;
    match args {
        [] => {}
        [again] if again == "--again" => {
            let (_, mut db) = existing_db()?;
            println!("forgot what was known of {} clips", db.forget_processing().map_err(text)?);
        }
        _ => return Err("usage: school-of-voice nightly [--again]".into()),
    }
    // Ctrl-C lets the clip in hand finish; the rest waits for the next run.
    // SAFETY: the handler only stores into an atomic, which a signal handler may do.
    unsafe { libc::signal(libc::SIGINT, interrupted as extern "C" fn(libc::c_int) as libc::sighandler_t) };
    let mut last = None;
    let summary = crate::engines::run_nightly(false, false, &|| INTERRUPTED.load(Ordering::SeqCst), &mut |progress| {
        if last != Some(progress.stage) {
            last = Some(progress.stage);
            let what = if progress.stage == Stage::Transcribing { "transcribing" } else { "scoring" };
            println!("{}  {what} {} clips", clock(now_ms()), progress.of);
        }
    })?;
    println!(
        "{}  {} transcribed, {} scored ({} words), {} dropped, {} failed{}",
        clock(now_ms()),
        summary.transcribed,
        summary.scored,
        summary.words,
        summary.dropped,
        summary.failed,
        if summary.stopped { ", stopped early" } else { "" },
    );
    Ok(())
}

fn report(args: &[String]) -> Outcome {
    use sov_core::report::{self, STRESS, Trouble};
    use sov_core::sounds;
    let (_, db) = existing_db()?;
    let settings = db.load_settings().map_err(text)?;
    let date = match args.first() {
        Some(date) => date.clone(),
        None => report::latest_date(&db, settings.language)
            .map_err(text)?
            .ok_or_else(|| format!("nothing in {} has been scored yet: school-of-voice nightly", settings.language.name()))?,
    };
    let report = report::load(&db, &date, &settings).map_err(text)?;
    let Some(overall) = report.overall() else {
        println!("{date}: no scored words");
        return Ok(());
    };
    println!(
        "{date}: {} {} words in {} clips, {:.0}% of them clear, scored by {}",
        report.words,
        report.language.name(),
        report.clips,
        overall * 100.0,
        report.engine.name()
    );
    let name = |ipa: &str| if ipa == STRESS { "word stress".to_owned() } else { format!("/{ipa}/, {}", sounds::label(report.language, ipa)) };
    if !report.sounds.is_empty() {
        println!("\nSounds that are habits:");
        for sound in &report.sounds {
            println!(
                "  level {}  {}: weak {} of {} times ({})",
                sound.level,
                name(&sound.ipa),
                sound.weak,
                sound.said,
                sound.words.iter().map(|word| word.word.as_str()).collect::<Vec<_>>().join(", ")
            );
        }
    }
    match report.level {
        None => println!("\nNothing came out weak."),
        Some(level) => {
            println!("\nTo work on first, the one that comes out right least often at the top ({} words came out weak; the lowest level is {level}):", report.focus.len());
            for word in report.top() {
                let trouble = match &word.trouble {
                    Trouble::Sound { ipa, .. } => name(ipa),
                    Trouble::Stress => "the stress".into(),
                    Trouble::Whole => "the word as a whole".into(),
                };
                println!(
                    "  level {}  {:<16} /{}/  weak {} of {}  {}",
                    word.level,
                    word.word,
                    word.phones.join(" "),
                    word.weak,
                    word.said,
                    trouble
                );
            }
        }
    }
    Ok(())
}

fn glyph(args: &[String]) -> Outcome {
    let [dir] = args else { return Err("usage: school-of-voice glyph DIR".into()) };
    let mtm = objc2_foundation::MainThreadMarker::new().ok_or("not on the main thread")?;
    std::fs::create_dir_all(dir).map_err(text)?;
    for glyph in crate::glyph::Glyph::ALL {
        let file = std::path::Path::new(dir).join(format!("{glyph:?}.png").to_lowercase());
        let png = crate::glyph::png(mtm, glyph, 16).ok_or("the glyph could not be drawn")?;
        std::fs::write(&file, png).map_err(text)?;
        println!("{}", file.display());
    }
    Ok(())
}

/// Writes the app icon as the files of an icon set (`make icon` makes the `.icns` of them).
fn icon(args: &[String]) -> Outcome {
    let [dir] = args else { return Err("usage: school-of-voice icon DIR".into()) };
    let mtm = objc2_foundation::MainThreadMarker::new().ok_or("not on the main thread")?;
    std::fs::create_dir_all(dir).map_err(text)?;
    for (name, pixels) in crate::icon::SET {
        let file = std::path::Path::new(dir).join(name);
        let png = crate::icon::png(mtm, pixels).ok_or("the icon could not be drawn")?;
        std::fs::write(&file, png).map_err(text)?;
        println!("{}", file.display());
    }
    Ok(())
}

/// Writes the app icon as an Icon Composer document (`make icon` compiles it).
fn icon_document(args: &[String]) -> Outcome {
    let [dir] = args else { return Err("usage: school-of-voice icon-document DIR".into()) };
    for (name, contents) in crate::icon::document() {
        let file = std::path::Path::new(dir).join(name);
        std::fs::create_dir_all(file.parent().ok_or("no folder")?).map_err(text)?;
        std::fs::write(&file, contents).map_err(text)?;
        println!("{}", file.display());
    }
    Ok(())
}

/// Lets the main thread's run loop turn until `done`, for sound that plays on its own.
fn wait_until(done: impl Fn() -> bool) {
    while !done() {
        // SAFETY: a constant of Core Foundation.
        CFRunLoop::run_in_mode(unsafe { objc2_core_foundation::kCFRunLoopDefaultMode }, 0.1, false);
    }
}

/// Where the person stands over the weeks, in the language and by the engine chosen or
/// named: the history as the report window's Summary reads it.
fn progress(args: &[String]) -> Outcome {
    use sov_core::history;
    use sov_core::paths::local_date;
    let json = args.iter().any(|arg| arg == "--json");
    let (_, db) = existing_db()?;
    let names: Vec<String> = args.iter().filter(|arg| *arg != "--json").cloned().collect();
    let (settings, engine_named) = named(db.load_settings().map_err(text)?, &names)?;
    // An engine that is named is shown by its own numbers, with or without any; else the
    // one chosen, or while it has no history the one that has.
    let today = local_date(now_ms());
    let standing = match engine_named {
        true => history::load_by(&db, &settings, &today, settings.scoring()),
        false => history::load(&db, &settings, &today),
    }
    .map_err(text)?;
    let engine = standing.scoring.scorer;
    if json {
        println!("{}", history::to_json(&standing).map_err(text)?);
        return Ok(());
    }
    let Some(first) = standing.days.first() else {
        println!("{} by {}: nothing is kept yet", standing.scoring.language.name(), engine.name());
        return Ok(());
    };
    println!("{} by {}, kept since {}", standing.scoring.language.name(), engine.name(), first.date);
    // How the speech itself was said: the week, the month and the year up to today.
    if let Ok(today) = chrono::NaiveDate::parse_from_str(&standing.today, "%Y-%m-%d") {
        use sov_core::trend::{Span, trend};
        for (span, name) in [(Span::Week, "week"), (Span::Month, "month"), (Span::Year, "year")] {
            let stretch = trend(span, today, today, &standing.days, &[]);
            if let Some(average) = stretch.average {
                println!("speech in the {name} up to today: {:.0} ({} words on {} days)", average * 100.0, stretch.words, stretch.days);
            }
        }
    }
    // The words by their speech, the ones weak most often first; practice is the days a
    // word was practised on, and counts for nothing.
    let mut words: Vec<&history::WordStanding> = standing.words.iter().collect();
    words.sort_by(|a, b| b.weak.cmp(&a.weak).then(a.said.cmp(&b.said)).then(a.word.cmp(&b.word)));
    println!("\n{:<18} {:>5}  {:<16} practised", "word", "right", "in speech");
    for word in words {
        let right = history::right(word.said, word.weak).map_or_else(|| "-".to_owned(), |right| format!("{:.0}%", right * 100.0));
        let practised = match (word.practised_days, &word.last_practised) {
            (0, _) | (_, None) => String::new(),
            (1, Some(date)) => format!("on {date}"),
            (days, Some(date)) => format!("on {days} days, last {date}"),
        };
        println!("{:<18} {:>5}  {:<16} {practised}", word.word, right, format!("weak {} of {}", word.weak, word.said));
    }
    Ok(())
}

/// `settings` with the scoring engine and the language named on the command line, in
/// either order, where they were; and whether an engine was.
fn named(mut settings: Settings, names: &[String]) -> Result<(Settings, bool), String> {
    let mut engine_named = false;
    for name in names {
        if let Some(scorer) = ScorerKind::from_id(name) {
            settings.scorer = scorer;
            engine_named = true;
        } else if let Some(language) = Language::from_id(name) {
            settings.language = language;
        } else {
            return Err(format!("no engine or language is called {name}: {}", names_known()));
        }
    }
    if !settings.scorer.scores(settings.language) {
        return Err(format!("{} does not score {}", settings.scorer.name(), settings.language.name()));
    }
    Ok((settings, engine_named))
}

/// The settings with the scoring engine and the language named on the command line, for
/// an engine that is installed.
fn settings_with(names: &[String]) -> Result<Settings, String> {
    let (settings, _) = named(settings(), names)?;
    if !crate::engines::scorer_installed(settings.scorer, &settings) {
        let install = match settings.scorer {
            ScorerKind::Pronunciada => "engines install",
            ScorerKind::OpenPronounce => "engines install openpronounce",
        };
        return Err(format!("{} is not installed: school-of-voice {install}", settings.scorer.name()));
    }
    Ok(settings)
}

fn names_known() -> String {
    format!("engines {}; languages {}", ScorerKind::ALL.map(ScorerKind::id).join(", "), Language::ALL.map(Language::id).join(", "))
}

fn print_try(attempt: &crate::practice::Attempt) {
    println!("{}", crate::report_model::attempt_text(attempt));
    println!("The engine's own rating: {:.3}", attempt.rating);
    println!("{}", crate::report_model::attempt_sounds(attempt).0);
}

/// Scores a recording as a try of a word, by the engine chosen or named: the way to put the
/// same recording before both engines.
fn score(args: &[String]) -> Outcome {
    use crate::practice::{self, Outcome as Try};
    let (file, word, names) = match args {
        [file, word, names @ ..] if names.len() <= 2 => (file, word, names),
        _ => return Err(format!("usage: school-of-voice score FILE WORD [ENGINE] [LANGUAGE]   (16 kHz mono WAV; {})", names_known())),
    };
    let settings = settings_with(names)?;
    let paths = DataPaths::new(data_dir());
    paths.ensure().map_err(text)?;
    let pcm = audio::wav::read(std::path::Path::new(file)).map_err(text)?;
    match practice::judge(word, pcm, &paths, &crate::engines::judge(&settings), &Default::default(), false) {
        Try::Scored(attempt) => {
            print_try(&attempt);
            Ok(())
        }
        Try::Said(said) => {
            println!("{}", crate::report_model::said_text(&said));
            Ok(())
        }
        Try::NothingHeard => Err("the engine did not find the word in the recording".into()),
        Try::Failed(why) => Err(why),
    }
}

/// Scores a recording as a line said again, for how a word came out in it: what a try at
/// a sentence of a word's page does, on a file.
fn score_line(args: &[String]) -> Outcome {
    use crate::practice::{self, Outcome as Try};
    let (file, word, line, names) = match args {
        [file, word, line, names @ ..] if names.len() <= 2 => (file, word, line, names),
        _ => {
            return Err(format!("usage: school-of-voice score-line FILE WORD LINE [ENGINE] [LANGUAGE]   (16 kHz mono WAV; {})", names_known()));
        }
    };
    let settings = settings_with(names)?;
    let paths = DataPaths::new(data_dir());
    paths.ensure().map_err(text)?;
    let pcm = audio::wav::read(std::path::Path::new(file)).map_err(text)?;
    let key = sov_core::nightly::word_key(word);
    // The word where it is first written in the line.
    let mark = line
        .match_indices(|c: char| !(c.is_alphanumeric() || c == '\''))
        .map(|(at, _)| at + 1)
        .chain([0])
        .filter_map(|from| {
            let rest = &line[from..];
            let to = rest.find(|c: char| !(c.is_alphanumeric() || c == '\'')).unwrap_or(rest.len());
            (sov_core::nightly::word_key(&rest[..to]) == key).then(|| (line[..from].encode_utf16().count(), rest[..to].encode_utf16().count()))
        })
        .min();
    let asked = practice::Line { text: line.clone(), mark, clip_id: 0, at_ms: 0, was_weak: true };
    match practice::judge_line(word, &asked, pcm, &paths, &crate::engines::judge(&settings), &Default::default(), false) {
        Try::Said(said) => {
            println!("{}", crate::report_model::said_text(&said));
            Ok(())
        }
        Try::Scored(attempt) => {
            print_try(&attempt);
            Ok(())
        }
        Try::NothingHeard => Err("the engine did not find the line in the recording".into()),
        Try::Failed(why) => Err(why),
    }
}

fn practice(args: &[String]) -> Outcome {
    use crate::practice::{self, Outcome as Try};
    let (word, names) = match args {
        [word, names @ ..] if names.len() <= 2 => (word, names),
        _ => return Err(format!("usage: school-of-voice practice WORD [ENGINE] [LANGUAGE]   ({})", names_known())),
    };
    let paths = DataPaths::new(data_dir());
    paths.ensure().map_err(text)?;
    let settings = settings_with(names)?;
    let mut player = crate::sound::Player::new();
    println!("Listen.");
    player.say(word, settings.language);
    wait_until(|| !player.is_busy());

    println!("Now say it: {word}");
    let (tx, rx) = std::sync::mpsc::channel();
    let recording = practice::start(
        practice::Asked::word(word),
        settings.input_device.clone(),
        paths,
        crate::engines::judge(&settings),
        Default::default(),
        move |outcome| {
            let _ = tx.send(outcome);
        },
    );
    let outcome = rx.recv().map_err(text)?;
    drop(recording);
    match outcome {
        Try::Scored(attempt) => {
            print_try(&attempt);
            println!("This is how it sounded:");
            player.play(&attempt.pcm);
            wait_until(|| !player.is_busy());
            Ok(())
        }
        Try::Said(said) => {
            println!("{}", crate::report_model::said_text(&said));
            Ok(())
        }
        Try::NothingHeard => Err("nothing was heard".into()),
        Try::Failed(why) => Err(why),
    }
}

/// The report window built but not shown, on the row and with the search the arguments name.
fn report_window(mtm: MainThreadMarker, args: &[String]) -> Result<Retained<NSWindow>, String> {
    let mut args = args.to_vec();
    let mut presses = Vec::new();
    while let Some(found) = args.iter().position(|arg| arg == "--press") {
        args.remove(found);
        presses.push(if found < args.len() { args.remove(found) } else { return Err("--press takes the name of a button".into()) });
    }
    let down = match args.iter().position(|arg| arg == "--scroll") {
        None => None,
        Some(found) => {
            args.remove(found);
            let points = if found < args.len() { args.remove(found).parse::<f64>().ok() } else { None };
            Some(points.ok_or("--scroll takes a number of points")?)
        }
    };
    let (row, query) = match args.as_slice() {
        [] => (None, None),
        [row] => (Some(row), None),
        [row, query] => (Some(row), Some(query.as_str())),
        _ => return Err("the report window takes a row of its list and, after it, what to search for".into()),
    };
    let row = row.map(|row| row.parse().map_err(|_| format!("not a row: {row}"))).transpose()?;
    let window = crate::report_window::prepared(mtm, row, query).ok_or("the window could not be built")?;
    for name in presses {
        crate::report_window::press(&window, &name)?;
        // What a press leads to is done once the click is over.
        objc2_foundation::NSRunLoop::currentRunLoop().runUntilDate(&objc2_foundation::NSDate::dateWithTimeIntervalSinceNow(0.3));
    }
    if let Some(points) = down {
        crate::report_window::scrolled(points);
    }
    Ok(window)
}

/// The Settings window built but not shown, on the pane the arguments name.
fn settings_pane(mtm: MainThreadMarker, args: &[String]) -> Result<Retained<NSWindow>, String> {
    use crate::settings_window::{Microphone, Outside, Pane, SettingsValues, prepared};
    let pane = match args {
        [] => Pane::default(),
        [pane] => Pane::from_id(pane).ok_or("the panes are general, recording, apps, scoring and storage")?,
        _ => return Err("the Settings window takes one pane: general, audio, apps or progress".into()),
    };
    let microphones = input_devices()
        .unwrap_or_default()
        .into_iter()
        .map(|device| Microphone { id: device.id, name: device.name, is_default: device.is_default })
        .collect();
    let settings = settings();
    let missing = crate::engines::missing(&settings);
    let apps = crate::apps::listed(&settings.rules, &settings.met_apps);
    let whisper_found = crate::engines::found_whisper(&settings).is_some();
    let update = crate::engines::update_of(missing);
    let outside = Outside { missing, drive: crate::history_copy::drive(), apps, whisper_found, update, ..Outside::default() };
    let values = SettingsValues::new(&settings, true, microphones, sound_output().as_ref(), outside);
    Ok(prepared(mtm, values, pane))
}

fn main_thread() -> Result<MainThreadMarker, String> {
    MainThreadMarker::new().ok_or_else(|| "not on the main thread".into())
}

/// Draws `window` into the file the arguments start with, in the appearance they name.
fn draw(args: &[String], usage: &str, window: impl FnOnce(MainThreadMarker, &[String]) -> Result<Retained<NSWindow>, String>) -> Outcome {
    let mut args = args.to_vec();
    let appearance = Appearance::take(&mut args);
    let height = crate::look::take_size(&mut args, "--height")?;
    let width = crate::look::take_size(&mut args, "--width")?;
    let on_screen = args.iter().position(|arg| arg == "--on-screen").map(|found| args.remove(found)).is_some();
    let shown = match args.iter().position(|arg| arg == "--show") {
        Some(found) if found + 1 < args.len() => {
            args.remove(found);
            let seconds = args.remove(found);
            Some(seconds.parse::<f64>().ok().filter(|seconds| (0.0..=60.0).contains(seconds)).ok_or(format!("not a number of seconds up to 60: {seconds}"))?)
        }
        Some(_) => return Err("--show takes a number of seconds".into()),
        None => None,
    };
    let Some((file, rest)) = args.split_first() else { return Err(format!("usage: school-of-voice {usage}")) };
    let mtm = main_thread()?;
    let window = window(mtm, rest)?;
    if width.is_some() || height.is_some() {
        crate::look::stretch(&window, width, height);
    }
    crate::look::dress(&window, appearance);
    if let Some(seconds) = shown {
        return show(mtm, &window, file, seconds);
    }
    if on_screen {
        photograph(mtm, &window, file)?;
    } else {
        let png = crate::look::png(&window).ok_or("the window could not be drawn")?;
        std::fs::write(file, png).map_err(text)?;
    }
    println!("{file}");
    Ok(())
}

/// Puts `window` on the screen as a window in use, for a picture that is to be published:
/// a sidebar's material and its chosen row are the window server's work, which a drawing
/// made off screen does not have (`look::png`), and a window behind others is drawn without
/// the colours of its buttons and without the toolbar's glass. So it asks for the keyboard,
/// which macOS gives to a program opened as an app (`scripts/picture.sh`) and may refuse
/// one started from a shell; a click on the window gives it too, and is waited for a while.
fn put_in_front(mtm: MainThreadMarker, window: &NSWindow) {
    use objc2_app_kit::{NSApplication, NSApplicationActivationPolicy};
    let app = NSApplication::sharedApplication(mtm);
    app.setActivationPolicy(NSApplicationActivationPolicy::Regular);
    app.finishLaunching();
    window.center();
    #[allow(deprecated)] // `activate` alone does not take the keyboard from the app in front.
    app.activateIgnoringOtherApps(true);
    window.makeKeyAndOrderFront(None);
    for _ in 0..40 {
        if window.isKeyWindow() {
            break;
        }
        turn(mtm, 0.25);
    }
    // The window server draws it over the next turns of the run loop.
    turn(mtm, 1.5);
    if !window.isKeyWindow() {
        eprintln!("note: the window was not given the keyboard, and is pictured as a window behind others");
    }
}

/// Lets the window live for `seconds` as it does in the app: it answers the pointer, so that
/// what stands under it can be pictured too.
fn turn(mtm: MainThreadMarker, seconds: f64) {
    use objc2_app_kit::{NSApplication, NSEventMask};
    let app = NSApplication::sharedApplication(mtm);
    let until = objc2_foundation::NSDate::dateWithTimeIntervalSinceNow(seconds);
    // SAFETY: a constant of Foundation.
    let mode = unsafe { objc2_foundation::NSDefaultRunLoopMode };
    while let Some(event) = app.nextEventMatchingMask_untilDate_inMode_dequeue(NSEventMask::Any, Some(&until), mode, true) {
        app.sendEvent(&event);
        if until.timeIntervalSinceNow() <= 0.0 {
            break;
        }
    }
}

/// The window as the screen shows it, taken by macOS's own `screencapture` by its number.
/// That needs the permission to record the screen for the program this was started from;
/// without it the picture is of the desktop behind, or none.
fn photograph(mtm: MainThreadMarker, window: &NSWindow, file: &str) -> Outcome {
    put_in_front(mtm, window);
    let taken = std::process::Command::new("/usr/sbin/screencapture")
        .args(["-x", &format!("-l{}", window.windowNumber()), file])
        .status()
        .map_err(text)?;
    window.orderOut(None);
    if taken.success() && std::path::Path::new(file).is_file() { Ok(()) } else { Err("the screen could not be photographed: it may be locked, or recording it is not allowed for this program".into()) }
}

/// The window on the screen for `seconds`, and its number written into `file` once it is
/// drawn: for a picture taken from outside (`scripts/picture.sh`). The app opened as an
/// app gets the keyboard, and is not the program to be allowed to record the screen.
fn show(mtm: MainThreadMarker, window: &NSWindow, file: &str, seconds: f64) -> Outcome {
    put_in_front(mtm, window);
    std::fs::write(file, window.windowNumber().to_string()).map_err(text)?;
    turn(mtm, seconds);
    window.orderOut(None);
    Ok(())
}

fn window(args: &[String]) -> Outcome {
    draw(args, "window FILE [ROW [QUERY]] [--press NAME]... [--scroll N] [--dark|--light] [--width N] [--height N] [--on-screen|--show SECONDS]", report_window)
}

fn settings_window(args: &[String]) -> Outcome {
    draw(args, "settings FILE [general|recording|apps|scoring|storage] [--dark|--light] [--on-screen|--show SECONDS]", settings_pane)
}

fn about_panel(mtm: MainThreadMarker, args: &[String]) -> Result<Retained<NSWindow>, String> {
    if !args.is_empty() {
        return Err("the About panel takes nothing more".into());
    }
    crate::about::prepared(mtm).ok_or_else(|| "the panel could not be built".into())
}

/// What one of the alerts says and offers, with a made-up newer version.
fn alert_spec(args: &[String]) -> Result<crate::alert::AlertSpec, String> {
    let [which] = args else { return Err(ALERTS.into()) };
    Ok(match which.as_str() {
        "role" => crate::settings_window::role_spec("role", "ChatGPT", false).0,
        "clear" => crate::settings_window::clear_spec(false),
        which => crate::updates::example(which).ok_or(ALERTS)?,
    })
}

/// An alert, built and not shown.
fn alert_window(mtm: MainThreadMarker, args: &[String]) -> Result<Retained<NSWindow>, String> {
    Ok(crate::alert::prepared(mtm, alert_spec(args)?))
}

/// The button each of Return and Escape answers in an alert, tried on the alert as AppKit
/// builds it. Fails when a key answers another button than the rule gives it
/// (`alert::keys`), or none where the rule gives it one.
fn alert_keys(args: &[String]) -> Outcome {
    let spec = alert_spec(args)?;
    let mtm = main_thread()?;
    let mut wrong = Vec::new();
    for (name, escape) in [("Return", false), ("Escape", true)] {
        let button = crate::alert::typed(mtm, spec.clone(), escape);
        println!("{name}  {}", button.map_or("nothing", |i| spec.buttons[i].as_str()));
        let count = spec.buttons.len();
        let meant = (0..count).find(|&i| match crate::alert::keys(count, spec.cancel, spec.destructive, spec.to_choose, i) {
            crate::alert::Keys::Both => true,
            crate::alert::Keys::Return => !escape,
            crate::alert::Keys::Escape => escape,
            crate::alert::Keys::Neither => false,
        });
        if button != meant {
            wrong.push(name);
        }
    }
    if wrong.is_empty() { Ok(()) } else { Err(format!("{} does not answer the button it should", wrong.join(" and "))) }
}

const ALERTS: &str = "which alert: update, download, newest, unreachable, failed, refused, role or clear";

fn alert(args: &[String]) -> Outcome {
    draw(args, "alert FILE update|download|newest|unreachable|failed|refused|role|clear [--dark|--light]", alert_window)
}

fn about(args: &[String]) -> Outcome {
    draw(args, "about FILE [--dark|--light]", about_panel)
}

fn voiceover(args: &[String]) -> Outcome {
    const USAGE: &str = "usage: school-of-voice voiceover report [ROW [QUERY]] [--press NAME]... | settings [PANE] | about";
    let Some((which, rest)) = args.split_first() else { return Err(USAGE.into()) };
    let mtm = main_thread()?;
    let window = match which.as_str() {
        "report" => report_window(mtm, rest)?,
        "settings" => settings_pane(mtm, rest)?,
        "about" => about_panel(mtm, rest)?,
        _ => return Err(USAGE.into()),
    };
    let elements = crate::look::outline(&window);
    for element in &elements {
        println!("{}", element.line());
    }
    // A page's underlined words are the way to their pages, and say what was off in them: a
    // click and the pointer have to find them.
    if which == "report" {
        match crate::report_window::words_a_click_misses(&window) {
            0 => {}
            n => return Err(format!("{n} underlined words would not be found by a click or the pointer on them")),
        }
    }
    match elements.iter().filter(|element| element.unnamed()).count() {
        0 => Ok(()),
        1 => Err("1 control has no name for VoiceOver".into()),
        n => Err(format!("{n} controls have no name for VoiceOver")),
    }
}

fn devices() -> Outcome {
    for device in input_devices().map_err(text)? {
        println!("{} {}  [{}]", if device.is_default { "*" } else { " " }, device.name, device.id);
    }
    // Where the sound goes decides whether a meeting is recorded; its ID is what the
    // settings keep when a person says it is headphones.
    match sound_output() {
        Some(output) => {
            let kind = if settings().is_headphones(&output) { "headphones" } else { "not known to be headphones" };
            println!("sound goes to: {}  [{}]  ({kind})", output.name, output.id);
        }
        None => println!("sound goes to: no output"),
    }
    Ok(())
}
