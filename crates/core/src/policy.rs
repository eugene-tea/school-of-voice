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
    /// While one of these has the microphone, or is in front while anyone has it, nothing is
    /// recorded. Wins over the other two.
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
    /// 1. A blocked holder, or a blocked app in front, stops everything. The second half
    ///    covers calls whose audio runs in a system daemon the list does not name. A meeting
    ///    place stops nothing while a meeting may be recorded; with the sound on speakers it
    ///    stops everything like any call, and the verdict says that this is why.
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
        let blocked: Vec<&str> =
            holders.iter().flat_map(MicHolder::ids).chain(frontmost).filter(|id| self.blocks(id)).collect();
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
    fn a_meeting_in_a_browser_tab_is_blocked_by_default() {
        let holders = [helper(40, "com.google.Chrome", "com.google.Chrome.helper")];
        assert_eq!(
            AppRules::default().evaluate(&holders, Some(VSCODE), Meetings::Off),
            Verdict::Blocked { by: "com.google.Chrome".into() }
        );
        // Safari's audio runs in a WebKit process that belongs to Safari.
        let holders = [helper(41, "com.apple.Safari", "com.apple.WebKit.GPU")];
        assert_eq!(
            AppRules::default().evaluate(&holders, Some("com.apple.Safari"), Meetings::Off),
            Verdict::Blocked { by: "com.apple.Safari".into() }
        );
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

    fn tab() -> MicHolder {
        helper(41, SAFARI, "com.apple.WebKit.GPU")
    }

    #[test]
    fn a_meeting_is_recorded_only_when_asked_for_and_only_on_headphones() {
        let rules = AppRules::default();
        for (holder, place) in [(tab(), SAFARI), (app(20, ZOOM), ZOOM)] {
            let holders = [holder];
            assert_eq!(
                rules.evaluate(&holders, Some(place), Meetings::Off),
                Verdict::Blocked { by: place.into() },
                "not asked for"
            );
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
