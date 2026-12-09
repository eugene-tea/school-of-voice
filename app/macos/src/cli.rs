//! The subcommands: ways to look at what the app does, from a terminal.
//!
//! They use the same data folder as the app (`SCHOOL_OF_VOICE_HOME` moves it). A recording
//! made from a terminal is made under the terminal's microphone permission, not the app's.

use std::process::ExitCode;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use objc2_core_foundation::CFRunLoop;
use sov_core::capture::{self, Deps, Event, Status};
use sov_core::paths::local_time;
use sov_core::policy::Verdict;
use sov_core::{DataPaths, Db, Settings, audio, now_ms, retention};
use sov_platform::cpal_capture::{CpalCapture, input_devices};
use sov_platform::{FrontmostApp, MicActivity, MicSnapshot};
use sov_platform_macos::{MacFrontmost, MacMicActivity, data_dir, log_dir, sound_output};

pub const HELP: &str = "\
School of Voice

  school-of-voice                    run the app (the menu bar item)

Looking at what it does:
  school-of-voice mic                who has the microphone now, and on every change;
                                     says for each moment whether it would be recorded
  school-of-voice capture            run the capture service here, printing what it does
  school-of-voice clips [N]          the newest N clips (20)
  school-of-voice export ID FILE     write clip ID as a WAV file
  school-of-voice purge              remove what is older than the retention, now

The nightly run and the report:
  school-of-voice engines            whether the transcriber and the scoring engine are installed
  school-of-voice engines install    install them into the data folder (downloads; needs uv)
  school-of-voice nightly            transcribe and score the clips that are waiting, now
  school-of-voice nightly --again    the same for every clip, forgetting earlier results
  school-of-voice report [DATE]      what to work on, for the newest day with scores or DATE
  school-of-voice practice WORD      hear WORD, say it, and have the try scored and played back

Looking closer:
  school-of-voice devices            the input devices, and where the sound goes
  school-of-voice paths              where the data and the logs are
  school-of-voice glyph DIR          draw the menu bar glyph's three forms into DIR, large
  school-of-voice window FILE [ROW]  draw the report window into FILE (PNG), on ROW of its list
  school-of-voice settings FILE [PANE]
                                     draw the Settings window into FILE (PNG), on PANE
                                     (general, meetings)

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
        "capture" => capture(),
        "clips" => clips(args),
        "export" => export(args),
        "purge" => purge(),
        "engines" => engines(args),
        "nightly" => nightly(args),
        "report" => report(args),
        "practice" => practice(args),
        "devices" => devices(),
        "glyph" => glyph(args),
        "window" => window(args),
        "settings" => settings_window(args),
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

fn mic() -> Outcome {
    let mic = MacMicActivity::new().map_err(text)?;
    let settings = settings();
    let show = move |snapshot: MicSnapshot| {
        let now = clock(now_ms());
        let meetings = settings.meetings(snapshot.output.as_ref());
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
        }
        println!("          in front: {}", front.as_deref().unwrap_or("nothing"));
        println!("          sound: {sound}");
        let verdict = match settings.rules.evaluate(&snapshot.holders, front.as_deref(), meetings) {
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
            Verdict::NotAllowed => "would not record: nobody here is on the allow or dictation list".into(),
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
        Event::Purged { report } => format!("purged {} clips, {} files", report.clips, report.files),
        Event::Output { output: Some(output) } => format!("the sound goes to {}", output.name),
        Event::Output { output: None } => "the sound goes nowhere".into(),
        Event::Problem { message } => format!("problem: {message}"),
    }
}

fn capture() -> Outcome {
    let paths = DataPaths::new(data_dir());
    println!("Capturing into {} (Ctrl-C ends, keeping what is being said).", paths.root().display());
    let handle = capture::spawn(Deps {
        paths,
        mic: Arc::new(MacMicActivity::new().map_err(text)?),
        frontmost: Arc::new(MacFrontmost),
        audio: Box::new(|| Box::new(CpalCapture::new())),
        events: Box::new(|event| println!("{}  {}", clock(now_ms()), describe(&event))),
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

fn purge() -> Outcome {
    let (paths, db) = existing_db()?;
    let days = db.load_settings().map_err(text)?.retention_days;
    let now = now_ms();
    let report = retention::purge(&db, &paths, now, days).map_err(text)?;
    let logs = retention::purge_files_older_than(&log_dir(), retention::cutoff(now, days));
    println!(
        "older than {days} days: {} clips, {} files ({} bytes), {} reports, {} practice attempts, {logs} logs",
        report.clips, report.files, report.bytes, report.daily_reports, report.practice_attempts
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
    match args.first().map(String::as_str) {
        None => {
            match crate::engines::installed(&settings) {
                Some(installed) => {
                    println!("Installed in {}", paths.root().display());
                    describe(&installed);
                }
                None => println!("Not installed. `school-of-voice engines install` puts them in {}", paths.root().display()),
            }
            Ok(())
        }
        Some("install") => {
            let uv = crate::engines::find_uv().ok_or(
                "uv is needed to install the engines and was not found (https://docs.astral.sh/uv/; \
                 SCHOOL_OF_VOICE_UV names it)",
            )?;
            println!("Installing into {} with {}", paths.root().display(), uv.display());
            let launch = crate::engines::launch(&settings, false, true);
            let installed =
                sov_core::engine::install(&paths, &uv, &launch, &mut |step| println!("... {step}")).map_err(text)?;
            println!("Installed:");
            describe(&installed);
            Ok(())
        }
        Some(other) => Err(format!("unknown: engines {other}")),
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
        None => report::latest_date(&db).map_err(text)?.ok_or("nothing has been scored yet: school-of-voice nightly")?,
    };
    let report = report::load(&db, &date, &settings).map_err(text)?;
    let Some(overall) = report.overall() else {
        println!("{date}: no scored words");
        return Ok(());
    };
    println!(
        "{date}: {} words in {} clips, {:.0}% of them clear",
        report.words,
        report.clips,
        overall * 100.0
    );
    let name = |ipa: &str| if ipa == STRESS { "word stress".to_owned() } else { format!("/{ipa}/, {}", sounds::label(ipa)) };
    if !report.sounds.is_empty() {
        println!("\nSounds that are habits:");
        for sound in &report.sounds {
            println!(
                "  level {}  {}: weak {} of {} times ({})",
                sound.level,
                name(&sound.ipa),
                sound.weak,
                sound.said,
                sound.words.join(", ")
            );
        }
    }
    match report.level {
        None => println!("\nNothing came out weak."),
        Some(level) => {
            println!("\nTo work on, level {level} first ({} words came out weak):", report.focus.len());
            for word in report.top(settings.report_words as usize) {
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

/// Lets the main thread's run loop turn until `done`, for sound that plays on its own.
fn wait_until(done: impl Fn() -> bool) {
    while !done() {
        CFRunLoop::run_in_mode(unsafe { objc2_core_foundation::kCFRunLoopDefaultMode }, 0.1, false);
    }
}

fn practice(args: &[String]) -> Outcome {
    use crate::practice::{self, Outcome as Try};
    let [word] = args else { return Err("usage: school-of-voice practice WORD".into()) };
    let paths = DataPaths::new(data_dir());
    paths.ensure().map_err(text)?;
    let settings = settings();
    if crate::engines::installed(&settings).is_none() {
        return Err("the engines are not installed: school-of-voice engines install".into());
    }
    let mut player = crate::sound::Player::new();
    println!("Listen.");
    player.say(word);
    wait_until(|| !player.is_busy());

    println!("Now say it: {word}");
    let (tx, rx) = std::sync::mpsc::channel();
    let recording = practice::start(
        word.clone(),
        settings.input_device.clone(),
        paths,
        crate::engines::engine_paths(),
        crate::engines::launch(&settings, false, false),
        Default::default(),
        move |outcome| {
            let _ = tx.send(outcome);
        },
    );
    let outcome = rx.recv().map_err(text)?;
    drop(recording);
    match outcome {
        Try::Scored(attempt) => {
            println!("{}", crate::report_model::attempt_text(&attempt));
            println!("{}", crate::report_model::attempt_sounds(&attempt).0);
            println!("This is how it sounded:");
            player.play(&attempt.pcm);
            wait_until(|| !player.is_busy());
            Ok(())
        }
        Try::NothingHeard => Err("nothing was heard".into()),
        Try::Failed(why) => Err(why),
    }
}

fn window(args: &[String]) -> Outcome {
    let (file, row) = match args {
        [file] => (file, None),
        [file, row] => (file, Some(row.parse().map_err(|_| format!("not a row: {row}"))?)),
        _ => return Err("usage: school-of-voice window FILE [ROW]".into()),
    };
    let mtm = objc2_foundation::MainThreadMarker::new().ok_or("not on the main thread")?;
    let png = crate::report_window::picture(mtm, row).ok_or("the window could not be drawn")?;
    std::fs::write(file, png).map_err(text)?;
    println!("{file}");
    Ok(())
}

fn settings_window(args: &[String]) -> Outcome {
    use crate::settings_window::{Microphone, Pane, SettingsValues, picture};
    const USAGE: &str = "usage: school-of-voice settings FILE [general|meetings]";
    let (file, pane) = match args {
        [file] => (file, Pane::default()),
        [file, pane] => (file, Pane::from_id(pane).ok_or(USAGE)?),
        _ => return Err(USAGE.into()),
    };
    let mtm = objc2_foundation::MainThreadMarker::new().ok_or("not on the main thread")?;
    let microphones = input_devices()
        .unwrap_or_default()
        .into_iter()
        .map(|device| Microphone { id: device.id, name: device.name, is_default: device.is_default })
        .collect();
    let values = SettingsValues::new(&settings(), true, microphones, sound_output().as_ref());
    let png = picture(mtm, values, pane).ok_or("the window could not be drawn")?;
    std::fs::write(file, png).map_err(text)?;
    println!("{file}");
    Ok(())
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
