//! Which speech is recorded: the allowlist, the blocklist, and the verdict on a moment.
//!
//! The question is asked about the processes that have the microphone open (the holders),
//! not only about the app in front. A call running in the background while an editor is in
//! front is still a call, and the holder says so.
//!
//! A call is never recorded. A meeting is a call with one way out: a person may ask for
//! their own side of it, and gets it only while the sound is on headphones, when the
//! microphone hears nobody else ([`Meetings`]).

use serde::{Deserialize, Serialize};
use sov_platform::MicHolder;

/// Bundle IDs, compared without regard to case. A pattern ending in `*` matches every ID
/// that starts with what is before it (`com.jetbrains.*`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct AppRules {
    /// Speech for these is kept.
    pub allow: Vec<String>,
    /// Dictation that types into whatever app is in front: the system's, and tools that do
    /// the same. Speech for these is kept too, and belongs to the app in front.
    pub dictation: Vec<String>,
    /// While one of these has the microphone, nothing is recorded; nor while one is in front
    /// and the microphone is held by a dictation tool, which would write into it, or by a
    /// process no list names, which may be its call. Wins over the other two.
    pub block: Vec<String>,
    /// Of the blocked apps, the places where meetings are held. There the block gives way
    /// to a person's own side of a meeting, when [`Meetings`] says so. An app for private
    /// calls is not on this list and stays blocked whatever is asked.
    pub meetings: Vec<String>,
}

impl Default for AppRules {
    fn default() -> Self {
        let list = |ids: &[&[&str]]| ids.iter().flat_map(|ids| ids.iter()).map(|id| id.to_string()).collect();
        Self {
            allow: list(&[DEFAULT_ALLOW]),
            dictation: list(&[DEFAULT_DICTATION]),
            block: list(&[CALL_APPS, MEETING_APPS, BROWSERS]),
            meetings: list(&[MEETING_APPS, BROWSERS]),
        }
    }
}

/// Code editors, terminals and Claude.
const DEFAULT_ALLOW: &[&str] = &[
    // Editors
    "com.microsoft.VSCode",
    "com.microsoft.VSCodeInsiders",
    "com.vscodium",
    "com.todesktop.230313mzl4w4u92", // Cursor
    "com.exafunction.windsurf",
    "dev.zed.Zed*",
    "com.jetbrains.*",
    "com.apple.dt.Xcode",
    "com.sublimetext.*",
    "com.panic.Nova",
    // Terminals
    "com.apple.Terminal",
    "com.googlecode.iterm2",
    "com.mitchellh.ghostty",
    "dev.warp.*",
    "net.kovidgoyal.kitty",
    "org.alacritty",
    "com.github.wez.wezterm",
    "co.zeit.hyper",
    // Claude
    "com.anthropic.*",
];

/// The system's dictation (the processes that open the microphone for it) and the dictation
/// tools that type into any app. Which process macOS uses differs between versions:
/// `school-of-voice mic` shows the one on this Mac.
const DEFAULT_DICTATION: &[&str] = &[
    "com.apple.SpeechRecognitionCore.speechrecognitiond",
    "com.apple.inputmethod.ironwood",
    "com.superduper.superwhisper",
    "com.electron.wispr-flow",
    "com.goodsnooze.MacWhisper",
    "com.prakashjoshipax.VoiceInk",
];

/// Private calls, where other people speak. Blocked, always.
const CALL_APPS: &[&str] = &[
    "com.apple.FaceTime",
    "com.apple.avconferenced",
    "com.apple.telephonyutilities.*",
    "com.hnc.Discord*",
    "com.skype.skype",
    "net.whatsapp.WhatsApp",
    "ru.keepcoder.Telegram",
    "org.whispersystems.signal-desktop",
    "com.loom.desktop",
];

/// Meetings at work. Blocked, and a meeting place.
const MEETING_APPS: &[&str] = &[
    "us.zoom.xos",
    "com.microsoft.teams*",
    "com.tinyspeck.slackmacgap",
    "com.cisco.webexmeetingsapp",
    "Cisco-Systems.Spark",
];

/// A call in a browser looks like any other tab. Blocked, and a meeting place: a meeting in
/// a tab is the common case, and a private call in one cannot be told from it.
const BROWSERS: &[&str] = &[
    "com.apple.Safari*",
    "com.google.Chrome*",
    "org.chromium.Chromium",
    "org.mozilla.firefox*",
    "com.microsoft.edgemac*",
    "company.thebrowser.*",
    "com.brave.Browser*",
    "com.operasoftware.Opera*",
    "com.vivaldi.Vivaldi",
    "com.kagi.kagimacOS",
    "app.zen-browser.zen",
    "com.openai.atlas",
    "ai.perplexity.comet",
];

/// What a person calls the apps the lists come with. A pattern that is not here (one put
/// into the stored rules by hand) is shown as it is written.
const NAMES: &[(&str, &str)] = &[
    ("com.microsoft.VSCode", "Visual Studio Code"),
    ("com.microsoft.VSCodeInsiders", "Visual Studio Code"),
    ("com.vscodium", "VSCodium"),
    ("com.todesktop.230313mzl4w4u92", "Cursor"),
    ("com.exafunction.windsurf", "Windsurf"),
    ("dev.zed.Zed*", "Zed"),
    ("com.jetbrains.*", "JetBrains IDEs"),
    ("com.apple.dt.Xcode", "Xcode"),
    ("com.sublimetext.*", "Sublime Text"),
    ("com.panic.Nova", "Nova"),
    ("com.apple.Terminal", "Terminal"),
    ("com.googlecode.iterm2", "iTerm"),
    ("com.mitchellh.ghostty", "Ghostty"),
    ("dev.warp.*", "Warp"),
    ("net.kovidgoyal.kitty", "kitty"),
    ("org.alacritty", "Alacritty"),
    ("com.github.wez.wezterm", "WezTerm"),
    ("co.zeit.hyper", "Hyper"),
    ("com.anthropic.*", "Claude"),
    ("com.apple.SpeechRecognitionCore.speechrecognitiond", "macOS Dictation"),
    ("com.apple.inputmethod.ironwood", "macOS Dictation"),
    ("com.superduper.superwhisper", "Superwhisper"),
    ("com.electron.wispr-flow", "Wispr Flow"),
    ("com.goodsnooze.MacWhisper", "MacWhisper"),
    ("com.prakashjoshipax.VoiceInk", "VoiceInk"),
    ("com.apple.FaceTime", "FaceTime"),
    ("com.apple.avconferenced", "FaceTime"),
    ("com.apple.telephonyutilities.*", "phone calls"),
    ("com.hnc.Discord*", "Discord"),
    ("com.skype.skype", "Skype"),
    ("net.whatsapp.WhatsApp", "WhatsApp"),
    ("ru.keepcoder.Telegram", "Telegram"),
    ("org.whispersystems.signal-desktop", "Signal"),
    ("com.loom.desktop", "Loom"),
    ("us.zoom.xos", "Zoom"),
    ("com.microsoft.teams*", "Microsoft Teams"),
    ("com.tinyspeck.slackmacgap", "Slack"),
    ("com.cisco.webexmeetingsapp", "Webex"),
    ("Cisco-Systems.Spark", "Webex"),
    ("com.apple.Safari*", "Safari"),
    ("com.google.Chrome*", "Chrome"),
    ("org.chromium.Chromium", "Chromium"),
    ("org.mozilla.firefox*", "Firefox"),
    ("com.microsoft.edgemac*", "Microsoft Edge"),
    ("company.thebrowser.*", "Arc"),
    ("com.brave.Browser*", "Brave"),
    ("com.operasoftware.Opera*", "Opera"),
    ("com.vivaldi.Vivaldi", "Vivaldi"),
    ("com.kagi.kagimacOS", "Orion"),
    ("app.zen-browser.zen", "Zen"),
    ("com.openai.atlas", "ChatGPT Atlas"),
    ("ai.perplexity.comet", "Comet"),
];

/// Where a person is recorded and where never, as names to read: what the rules say, for
/// a UI to show. Nobody can agree to being recorded in places they were not told of.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct Places {
    /// Speech is recorded alongside dictation in these.
    pub dictation: Vec<String>,
    /// The dictation tools that type into the app in front: what they hear is recorded
    /// when that app is one of the first list.
    pub tools: Vec<String>,
    /// A person's own side of a meeting is recorded in these, when [`Meetings`] says so.
    pub meetings: Vec<String>,
    /// Nothing is ever recorded while one of these has the microphone.
    pub never: Vec<String>,
}

impl AppRules {
    /// The rules as a person reads them, each app once and in the lists' own order.
    pub fn places(&self) -> Places {
        let names = |patterns: &mut dyn Iterator<Item = &String>| {
            let mut names: Vec<String> = Vec::new();
            for pattern in patterns {
                let name = NAMES.iter().find(|(known, _)| known.eq_ignore_ascii_case(pattern)).map_or(pattern.as_str(), |(_, name)| name);
                if !names.iter().any(|listed| listed == name) {
                    names.push(name.to_owned());
                }
            }
            names
        };
        let is_meeting_place = |pattern: &&String| self.meetings.iter().any(|place| place.eq_ignore_ascii_case(pattern));
        Places {
            dictation: names(&mut self.allow.iter()),
            tools: names(&mut self.dictation.iter()),
            meetings: names(&mut self.meetings.iter()),
            never: names(&mut self.block.iter().filter(|pattern| !is_meeting_place(pattern))),
        }
    }
}

pub fn matches(pattern: &str, id: &str) -> bool {
    match pattern.strip_suffix('*') {
        Some(prefix) => id
            .get(..prefix.len())
            .is_some_and(|head| head.eq_ignore_ascii_case(prefix)),
        None => pattern.eq_ignore_ascii_case(id),
    }
}

/// Whether a person's own side of a meeting may be recorded at a moment.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Meetings {
    /// Not asked for: a meeting is a call like any other.
    Off,
    /// Asked for, and the sound is on speakers: the microphone hears the others too.
    Speakers,
    /// Asked for, and the sound is on headphones: the microphone hears the person alone.
    Headphones,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Verdict {
    /// Nobody else has the microphone open.
    Idle,
    /// Record. `app` is the app the words are for, `trigger` the holder that decided it.
    Record { app: Option<String>, trigger: String },
    /// Record a person's own side of a meeting held in `app`.
    Meeting { app: String, trigger: String },
    /// A blocked app has the microphone or is in front.
    Blocked { by: String },
    /// A meeting whose own side was asked for, with the sound on speakers.
    Speakers { by: String },
    /// Someone has the microphone, and nobody speech is kept for.
    NotAllowed,
}

impl AppRules {
    pub fn allows(&self, id: &str) -> bool {
        self.allow.iter().any(|pattern| matches(pattern, id))
    }

    pub fn is_dictation(&self, id: &str) -> bool {
        self.dictation.iter().any(|pattern| matches(pattern, id))
    }

    pub fn blocks(&self, id: &str) -> bool {
        self.block.iter().any(|pattern| matches(pattern, id))
    }

    pub fn is_meeting_place(&self, id: &str) -> bool {
        self.meetings.iter().any(|pattern| matches(pattern, id))
    }

    /// The verdict on one moment: `holders` have the microphone open, `frontmost` is the app
    /// in front, `meetings` says whether a meeting may be recorded now.
    ///
    /// 1. A blocked holder stops everything. So does a blocked app in front, unless every
    ///    holder is an app of the allowlist or of the blocklist: the app in front has a say
    ///    where the words would be written into it (a dictation tool) and where it may be
    ///    the one on a call (a call whose audio runs in a system daemon no list names). An
    ///    editor's own dictation is the editor's, and a meeting is its place's, wherever
    ///    the person looks meanwhile: a chat opened beside a meeting does not end the
    ///    meeting's recording. A meeting place stops nothing while a meeting may be
    ///    recorded; with the sound on speakers it stops everything like any call, and the
    ///    verdict says that this is why.
    /// 2. Otherwise an allowed holder starts a recording, and the words are for its app.
    /// 3. So does a dictation holder, and the words are for the app in front.
    /// 4. So does a meeting place, while a meeting may be recorded.
    /// 5. A holder nothing could be found out about counts as the app in front.
    /// 6. Every other holder neither starts nor stops anything: a level meter or a voice
    ///    assistant listening for its name must not keep dictation from being recorded.
    pub fn evaluate(&self, holders: &[MicHolder], frontmost: Option<&str>, meetings: Meetings) -> Verdict {
        if holders.is_empty() {
            return Verdict::Idle;
        }
        // A holder that is recorded, or refused, as itself: nothing about it hangs on the
        // app in front. A call app among them is refused as a holder below.
        let its_own = |holder: &MicHolder| holder.ids().any(|id| self.allows(id) || self.blocks(id));
        let front = frontmost.filter(|_| !holders.iter().all(its_own));
        let blocked: Vec<&str> =
            holders.iter().flat_map(MicHolder::ids).chain(front).filter(|id| self.blocks(id)).collect();
        let own_side = |id: &str| meetings != Meetings::Off && self.is_meeting_place(id);
        // A call anywhere comes first: a meeting beside it is not recorded either.
        if let Some(by) = blocked.iter().find(|id| !own_side(id)) {
            return Verdict::Blocked { by: by.to_string() };
        }
        if meetings == Meetings::Speakers
            && let Some(by) = blocked.first()
        {
            return Verdict::Speakers { by: by.to_string() };
        }
        for holder in holders {
            if holder.ids().any(|id| self.allows(id)) {
                return Verdict::Record {
                    app: holder.app_bundle_id.clone().or_else(|| frontmost.map(str::to_string)),
                    trigger: holder.label(),
                };
            }
        }
        for holder in holders {
            if holder.ids().any(|id| self.is_dictation(id)) {
                return Verdict::Record { app: frontmost.map(str::to_string), trigger: holder.label() };
            }
        }
        if meetings == Meetings::Headphones {
            for holder in holders {
                if let Some(id) = holder.ids().find(|id| self.is_meeting_place(id)) {
                    return Verdict::Meeting { app: id.to_string(), trigger: holder.label() };
                }
            }
        }
        if let Some(front) = frontmost
            && self.allows(front)
            && let Some(holder) = holders.iter().find(|h| h.ids().next().is_none())
        {
            return Verdict::Record {
                app: Some(front.to_string()),
                trigger: holder.label(),
            };
        }
        Verdict::NotAllowed
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn app(pid: i32, bundle: &str) -> MicHolder {
        MicHolder {
            pid,
            app_bundle_id: Some(bundle.into()),
            process_bundle_id: Some(bundle.into()),
            executable: None,
        }
    }

    fn helper(pid: i32, app: &str, process: &str) -> MicHolder {
        MicHolder {
            pid,
            app_bundle_id: Some(app.into()),
            process_bundle_id: Some(process.into()),
            executable: None,
        }
    }

    fn daemon(pid: i32, process: &str) -> MicHolder {
        MicHolder {
            pid,
            app_bundle_id: None,
            process_bundle_id: Some(process.into()),
            executable: None,
        }
    }

    fn unknown(pid: i32) -> MicHolder {
        MicHolder { pid, app_bundle_id: None, process_bundle_id: None, executable: Some("rec".into()) }
    }

    const VSCODE: &str = "com.microsoft.VSCode";
    const ZOOM: &str = "us.zoom.xos";

    #[test]
    fn patterns_match_exactly_or_by_prefix_whatever_the_case() {
        assert!(matches("com.apple.Terminal", "com.apple.terminal"));
        assert!(!matches("com.apple.Terminal", "com.apple.TerminalX"));
        assert!(matches("com.jetbrains.*", "com.jetbrains.intellij"));
        assert!(matches("com.google.Chrome*", "com.google.Chrome.canary"));
        assert!(!matches("com.jetbrains.*", "com.jetbrain"));
        assert!(!matches("", "com.apple.Terminal"));
    }

    #[test]
    fn nobody_on_the_microphone_is_idle() {
        assert_eq!(AppRules::default().evaluate(&[], Some(VSCODE), Meetings::Off), Verdict::Idle);
    }

    #[test]
    fn dictation_in_an_allowed_app_is_recorded_for_that_app() {
        let holders = [helper(10, VSCODE, "com.microsoft.VSCode.helper")];
        assert_eq!(
            AppRules::default().evaluate(&holders, Some(VSCODE), Meetings::Off),
            Verdict::Record { app: Some(VSCODE.into()), trigger: VSCODE.into() }
        );
    }

    #[test]
    fn a_call_is_never_recorded_even_with_an_editor_in_front() {
        let rules = AppRules::default();
        assert_eq!(
            rules.evaluate(&[app(20, ZOOM)], Some(VSCODE), Meetings::Off),
            Verdict::Blocked { by: ZOOM.into() }
        );
        // The editor starts dictation while the call goes on: still nothing.
        assert_eq!(
            rules.evaluate(&[helper(10, VSCODE, "com.microsoft.VSCode.helper"), app(20, ZOOM)], Some(VSCODE), Meetings::Off),
            Verdict::Blocked { by: ZOOM.into() }
        );
        assert_eq!(
            rules.evaluate(&[app(21, "com.apple.FaceTime")], Some("com.apple.FaceTime"), Meetings::Off),
            Verdict::Blocked { by: "com.apple.FaceTime".into() }
        );
    }

    #[test]
    fn a_call_whose_audio_runs_in_a_daemon_is_blocked_by_the_app_in_front() {
        let holders = [daemon(30, "com.apple.some-new-call-daemon")];
        assert_eq!(
            AppRules::default().evaluate(&holders, Some("com.apple.FaceTime"), Meetings::Off),
            Verdict::Blocked { by: "com.apple.FaceTime".into() }
        );
        // And with something else in front it starts nothing either.
        assert_eq!(AppRules::default().evaluate(&holders, Some(VSCODE), Meetings::Off), Verdict::NotAllowed);
    }

    #[test]
    fn system_dictation_is_recorded_for_the_app_in_front() {
        let holders = [daemon(50, "com.apple.SpeechRecognitionCore.speechrecognitiond")];
        assert_eq!(
            AppRules::default().evaluate(&holders, Some("com.apple.Notes"), Meetings::Off),
            Verdict::Record {
                app: Some("com.apple.Notes".into()),
                trigger: "com.apple.SpeechRecognitionCore.speechrecognitiond".into()
            }
        );
        // Not into a browser or a chat app, though.
        assert!(matches!(
            AppRules::default().evaluate(&holders, Some("com.tinyspeck.slackmacgap"), Meetings::Off),
            Verdict::Blocked { .. }
        ));
    }

    #[test]
    fn a_dictation_tool_with_an_app_of_its_own_still_writes_for_the_app_in_front() {
        let holders = [app(51, "com.superduper.superwhisper")];
        assert_eq!(
            AppRules::default().evaluate(&holders, Some("com.apple.mail"), Meetings::Off),
            Verdict::Record { app: Some("com.apple.mail".into()), trigger: "com.superduper.superwhisper".into() }
        );
    }

    #[test]
    fn a_tool_nothing_is_known_about_counts_as_the_app_in_front() {
        let rules = AppRules::default();
        assert_eq!(
            rules.evaluate(&[unknown(60)], Some("com.apple.Terminal"), Meetings::Off),
            Verdict::Record { app: Some("com.apple.Terminal".into()), trigger: "rec".into() }
        );
        assert_eq!(rules.evaluate(&[unknown(60)], Some("com.apple.Notes"), Meetings::Off), Verdict::NotAllowed);
        assert_eq!(rules.evaluate(&[unknown(60)], None, Meetings::Off), Verdict::NotAllowed);
    }

    #[test]
    fn an_app_on_neither_list_starts_nothing_and_stops_nothing() {
        let rules = AppRules::default();
        let meter = app(70, "com.example.LevelMeter");
        assert_eq!(rules.evaluate(std::slice::from_ref(&meter), Some(VSCODE), Meetings::Off), Verdict::NotAllowed);
        assert!(matches!(
            rules.evaluate(&[meter, helper(10, VSCODE, "com.microsoft.VSCode.helper")], Some(VSCODE), Meetings::Off),
            Verdict::Record { .. }
        ));
    }

    #[test]
    fn block_wins_over_allow() {
        let rules = AppRules {
            allow: vec!["com.example.*".into()],
            dictation: vec![],
            block: vec!["com.example.Calls".into()],
            meetings: vec![],
        };
        assert!(matches!(rules.evaluate(&[app(1, "com.example.Calls")], None, Meetings::Off), Verdict::Blocked { .. }));
        assert!(matches!(rules.evaluate(&[app(1, "com.example.Editor")], None, Meetings::Off), Verdict::Record { .. }));
    }

    const SAFARI: &str = "com.apple.Safari";
    const FACETIME: &str = "com.apple.FaceTime";

    /// A meeting in a tab of Safari, whose audio runs in a WebKit process that belongs to it.
    fn tab() -> MicHolder {
        helper(41, SAFARI, "com.apple.WebKit.GPU")
    }

    const TELEGRAM: &str = "ru.keepcoder.Telegram";

    #[test]
    fn a_chat_in_front_does_not_end_a_meeting_and_a_call_in_it_does() {
        let rules = AppRules::default();
        // Reading a chat beside a meeting: the meeting is still the browser's.
        assert_eq!(
            rules.evaluate(&[tab()], Some(TELEGRAM), Meetings::Headphones),
            Verdict::Meeting { app: SAFARI.into(), trigger: SAFARI.into() }
        );
        // And an editor's own dictation is the editor's.
        let editor = helper(10, VSCODE, "com.microsoft.VSCode.helper");
        assert_eq!(
            rules.evaluate(std::slice::from_ref(&editor), Some(TELEGRAM), Meetings::Off),
            Verdict::Record { app: Some(VSCODE.into()), trigger: VSCODE.into() }
        );
        let dictation = daemon(50, "com.apple.SpeechRecognitionCore.speechrecognitiond");
        let call_daemon = daemon(30, "com.example.some-call-daemon");
        for meetings in [Meetings::Off, Meetings::Speakers, Meetings::Headphones] {
            let stopped = |holders: &[MicHolder], front: &str| matches!(rules.evaluate(holders, Some(front), meetings), Verdict::Blocked { .. });
            // A call in the chat app: it has the microphone itself, and nothing is recorded,
            // the meeting beside it neither.
            assert!(stopped(&[tab(), app(22, TELEGRAM)], SAFARI));
            // A call whose audio runs in a daemon no list names, the chat app in front: the
            // same, beside a meeting or an editor.
            assert!(stopped(&[tab(), call_daemon.clone()], TELEGRAM));
            assert!(stopped(&[editor.clone(), call_daemon.clone()], TELEGRAM));
            // Dictation that would be typed into the chat is not kept, and while it lasts
            // the meeting beside it is not either.
            assert!(stopped(std::slice::from_ref(&dictation), TELEGRAM));
            assert!(stopped(&[tab(), dictation.clone()], TELEGRAM));
        }
        // On headphones, where the meeting alone would be recorded, it is the chat app that stops it.
        for beside in [app(22, TELEGRAM), call_daemon, dictation] {
            assert_eq!(
                rules.evaluate(&[tab(), beside], Some(TELEGRAM), Meetings::Headphones),
                Verdict::Blocked { by: TELEGRAM.into() }
            );
        }
    }

    #[test]
    fn a_meeting_is_recorded_only_when_asked_for_and_only_on_headphones() {
        let rules = AppRules::default();
        let chrome = helper(40, "com.google.Chrome", "com.google.Chrome.helper");
        for (holder, place) in [(tab(), SAFARI), (chrome, "com.google.Chrome"), (app(20, ZOOM), ZOOM)] {
            let holders = [holder];
            // Not asked for: a call like any other, in front or behind an editor.
            for front in [place, VSCODE] {
                assert_eq!(rules.evaluate(&holders, Some(front), Meetings::Off), Verdict::Blocked { by: place.into() });
            }
            assert_eq!(
                rules.evaluate(&holders, Some(place), Meetings::Speakers),
                Verdict::Speakers { by: place.into() },
                "the microphone would hear the others"
            );
            assert_eq!(
                rules.evaluate(&holders, Some(place), Meetings::Headphones),
                Verdict::Meeting { app: place.into(), trigger: place.into() }
            );
            // With an editor in front the meeting goes on, and so does its recording.
            assert_eq!(
                rules.evaluate(&holders, Some(VSCODE), Meetings::Headphones),
                Verdict::Meeting { app: place.into(), trigger: place.into() }
            );
        }
    }

    #[test]
    fn a_private_call_is_never_recorded_whatever_is_asked() {
        let rules = AppRules::default();
        for meetings in [Meetings::Off, Meetings::Speakers, Meetings::Headphones] {
            assert_eq!(
                rules.evaluate(&[app(21, FACETIME)], Some(FACETIME), meetings),
                Verdict::Blocked { by: FACETIME.into() }
            );
            // Its audio in a daemon the list does not name, the app in front.
            assert_eq!(
                rules.evaluate(&[daemon(30, "com.apple.some-new-call-daemon")], Some(FACETIME), meetings),
                Verdict::Blocked { by: FACETIME.into() }
            );
            // A call beside a meeting: neither is recorded, whichever came first.
            assert!(matches!(
                rules.evaluate(&[tab(), app(21, FACETIME)], Some(SAFARI), meetings),
                Verdict::Blocked { .. }
            ));
            // Nor dictation while the call is on.
            assert_eq!(
                rules.evaluate(&[helper(10, VSCODE, "com.microsoft.VSCode.helper"), app(21, FACETIME)], Some(VSCODE), meetings),
                Verdict::Blocked { by: FACETIME.into() }
            );
        }
    }

    #[test]
    fn every_meeting_place_is_blocked_until_a_meeting_may_be_recorded() {
        let rules = AppRules::default();
        for place in &rules.meetings {
            let id = place.trim_end_matches('*');
            assert!(rules.blocks(id), "{place}");
        }
        // And no app for private calls is a meeting place.
        for call in CALL_APPS {
            assert!(!rules.is_meeting_place(call.trim_end_matches('*')), "{call}");
        }
    }

    #[test]
    fn the_rules_can_be_read_as_names_and_a_private_call_is_among_the_never_recorded() {
        let places = AppRules::default().places();
        // Every app the lists come with has a name a person knows it by.
        for pattern in [DEFAULT_ALLOW, DEFAULT_DICTATION, CALL_APPS, MEETING_APPS, BROWSERS].concat() {
            assert!(NAMES.iter().any(|(known, _)| *known == pattern), "{pattern} has no name");
        }
        let all = [&places.dictation, &places.tools, &places.meetings, &places.never];
        assert!(all.iter().all(|names| names.iter().all(|name| !name.contains('.') && !name.contains('*'))), "{places:?}");
        assert_eq!(places.dictation.iter().filter(|name| *name == "Visual Studio Code").count(), 1, "an app is named once");
        assert_eq!((places.dictation[0].as_str(), places.dictation.last().unwrap().as_str()), ("Visual Studio Code", "Claude"));
        assert_eq!(places.tools[0], "macOS Dictation");

        // The call case: where other people speak is never recorded, and is said to be so;
        // a meeting place is not listed as never, and a private call is no meeting place.
        for call in ["FaceTime", "phone calls", "WhatsApp", "Signal", "Telegram", "Discord"] {
            assert!(places.never.iter().any(|name| name == call), "{call}");
            assert!(!places.meetings.iter().any(|name| name == call), "{call}");
        }
        for place in ["Zoom", "Microsoft Teams", "Slack", "Webex", "Safari", "Chrome"] {
            assert!(places.meetings.iter().any(|name| name == place), "{place}");
            assert!(!places.never.iter().any(|name| name == place), "{place}");
        }

        // What Settings says of them holds: a dictation tool is recorded in an app no list
        // names, and an app no list names that opens the microphone itself is not.
        let rules = AppRules::default();
        let dictated = rules.evaluate(&[app(1, "com.superduper.superwhisper")], Some("com.apple.Notes"), Meetings::Off);
        assert!(matches!(dictated, Verdict::Record { app: Some(ref front), .. } if front == "com.apple.Notes"), "{dictated:?}");
        let unknown = rules.evaluate(&[app(1, "com.example.NewEditor")], Some("com.example.NewEditor"), Meetings::Headphones);
        assert_eq!(unknown, Verdict::NotAllowed);

        // What a person put into the rules by hand is shown as they wrote it.
        let own = AppRules { block: vec!["com.example.Calls".into()], meetings: vec![], ..AppRules::default() };
        assert_eq!(own.places().never, ["com.example.Calls"]);
    }

    #[test]
    fn dictation_beside_a_meeting_follows_the_meeting() {
        let rules = AppRules::default();
        let holders = [helper(10, VSCODE, "com.microsoft.VSCode.helper"), tab()];
        // On headphones the tab stops nothing, and the words are for the editor.
        assert_eq!(
            rules.evaluate(&holders, Some(VSCODE), Meetings::Headphones),
            Verdict::Record { app: Some(VSCODE.into()), trigger: VSCODE.into() }
        );
        assert_eq!(
            rules.evaluate(&holders, Some(VSCODE), Meetings::Speakers),
            Verdict::Speakers { by: SAFARI.into() }
        );
        // Dictation into a page: a browser in front does not hide it while a meeting may be
        // recorded.
        let dictation = [daemon(50, "com.apple.SpeechRecognitionCore.speechrecognitiond")];
        assert_eq!(
            rules.evaluate(&dictation, Some(SAFARI), Meetings::Headphones),
            Verdict::Record {
                app: Some(SAFARI.into()),
                trigger: "com.apple.SpeechRecognitionCore.speechrecognitiond".into()
            }
        );
    }
}
