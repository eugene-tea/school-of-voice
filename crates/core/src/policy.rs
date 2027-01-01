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
use std::collections::BTreeMap;

use sov_platform::MicHolder;

/// What an app is to the capture.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Role {
    /// While it has the microphone, or is in front and a dictation tool is typing into it or
    /// a process no list names has the microphone, nothing is recorded: other people speak
    /// there. Comes before every other role.
    Never,
    /// A place where meetings are held: like [`Role::Never`], but for a person's own side of
    /// a meeting when [`Meetings`] says so.
    Meeting,
    /// Speech for it is kept.
    Dictation,
    /// Dictation that types into whatever app is in front: the system's, and tools that do
    /// the same. Speech for it is kept too, and belongs to the app in front.
    Tool,
}

/// Which app has which [`Role`]: the lists the app comes with, and before them what a
/// person chose. Only the choices are stored, so a list that a newer build adds to reaches
/// a person who has settings already.
///
/// An app is named by its bundle ID, compared without regard to case. A pattern ending in
/// `*` matches every ID that starts with what is before it (`com.jetbrains.*`).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct AppRules {
    /// What a person chose for an app or a pattern.
    pub choices: BTreeMap<String, Role>,
}

/// Rules as they are stored. Before there were choices, the four lists were stored whole:
/// what such lists have beyond the ones the app comes with was a person's own, and is read
/// as their choices. A role this build does not know is passed over, so that the rest of
/// the settings still load.
#[derive(Deserialize, Default)]
#[serde(default)]
struct StoredRules {
    choices: BTreeMap<String, serde_json::Value>,
    allow: Vec<String>,
    dictation: Vec<String>,
    block: Vec<String>,
    meetings: Option<Vec<String>>,
}

impl<'de> Deserialize<'de> for AppRules {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let stored = StoredRules::deserialize(deserializer)?;
        let mut rules = AppRules::default();
        let listed = |list: &[String], pattern: &str| list.iter().any(|each| each.eq_ignore_ascii_case(pattern));
        for pattern in &stored.block {
            let place = match &stored.meetings {
                Some(meetings) => listed(meetings, pattern),
                None => built_in(pattern) == Some(Role::Meeting),
            };
            rules.choose(pattern, if place { Role::Meeting } else { Role::Never });
        }
        for (list, role) in [(&stored.allow, Role::Dictation), (&stored.dictation, Role::Tool)] {
            for pattern in list.iter().filter(|pattern| !listed(&stored.block, pattern)) {
                rules.choose(pattern, role);
            }
        }
        for (pattern, role) in stored.choices {
            if let Ok(role) = serde_json::from_value(role) {
                rules.choose(&pattern, role);
            }
        }
        Ok(rules)
    }
}

/// Whether `id` is an app for private calls. The one role no choice can change: a person is
/// told that their private calls are never recorded, whatever is turned on, and the people
/// they talk with there were asked nothing.
pub fn is_private_call(id: &str) -> bool {
    CALL_APPS.iter().any(|pattern| matches(pattern, id))
}

/// Whether `id` is an app that has the microphone for calls and for nothing else: one for
/// private calls, or for meetings. A browser has it for much besides.
pub fn is_call_app(id: &str) -> bool {
    is_private_call(id) || MEETING_APPS.iter().any(|pattern| matches(pattern, id))
}

/// The role the lists the app comes with give `id`, an app's bundle ID or one of the lists'
/// own patterns. Where other people speak comes first.
fn built_in(id: &str) -> Option<Role> {
    let among = |list: &[&str]| list.iter().any(|pattern| matches(pattern, id));
    if is_private_call(id) {
        Some(Role::Never)
    } else if among(MEETING_APPS) || among(BROWSERS) {
        Some(Role::Meeting)
    } else if among(DEFAULT_ALLOW) {
        Some(Role::Dictation)
    } else if among(DEFAULT_DICTATION) {
        Some(Role::Tool)
    } else {
        None
    }
}

/// Code editors, terminals and coding agents: what a person talks to, and nobody else does. Their IDs
/// are as their installers have them (Homebrew's casks, 2026-12-26).
const DEFAULT_ALLOW: &[&str] = &[
    // Editors
    "com.microsoft.VSCode",
    "com.microsoft.VSCodeInsiders",
    "com.vscodium",
    "com.todesktop.230313mzl4w4u92", // Cursor
    "com.exafunction.windsurf",
    "com.google.antigravity",
    "dev.zed.Zed*",
    "com.jetbrains.*",
    "com.apple.dt.Xcode",
    "com.sublimetext.*",
    "com.panic.Nova",
    "dev.kiro.desktop",
    "com.trae.app",
    "com.voideditor.Void",
    "co.posit.positron",
    "com.rstudio.desktop",
    "com.google.android.studio",
    "com.macromates.TextMate",
    "com.barebones.bbedit",
    "org.gnu.Emacs",
    "com.neovide.neovide",
    "com.qoder.app",
    "com.tencent.codebuddy",
    "dev.zcode.app",
    "io.lapce",
    "dev.pulsar-edit.pulsar",
    "com.coteditor.CotEditor",
    // Terminals
    "com.apple.Terminal",
    "com.googlecode.iterm2",
    "com.mitchellh.ghostty",
    "dev.warp.*",
    "net.kovidgoyal.kitty",
    "org.alacritty",
    "com.github.wez.wezterm",
    "co.zeit.hyper",
    "org.tabby",
    "com.raphaelamorim.rio",
    "com.cmuxterm.app",
    // Coding agents
    "com.openai.codex",
    "com.anysphere.sand",
    "com.conductor.app",
    "com.electron.factory",
    "ai.factory.desktop",
    "ai.opencode.desktop",
    "com.electron.goose",
    "com.t3tools.t3code",
    "com.nimbalyst.electron",
    "com.anthropic.*",
];

/// The one of those that has the microphone for calls, with the people who write the same
/// code: it is recorded on headphones alone while it has the microphone itself. A dictation tool
/// that types into it is not its own.
const CALLS_INSIDE: &[&str] = &["dev.zed.Zed*"];

/// The system's dictation (the processes that open the microphone for it) and the dictation
/// tools that type into any app. One that is as much a recorder of rooms and meetings
/// (MacWhisper) is not among them: a person says what they use it for. Which process macOS uses differs between versions:
/// `school-of-voice mic` shows the one on this Mac.
const DEFAULT_DICTATION: &[&str] = &[
    "com.apple.SpeechRecognitionCore.speechrecognitiond",
    "com.apple.inputmethod.ironwood",
    "com.superduper.superwhisper",
    "com.electron.wispr-flow",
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
    "com.tdesktop.Telegram",
    "org.telegram.desktop",
    "org.whispersystems.signal-desktop",
    "com.viber.osx",
    "com.tencent.xinWeChat",
    "com.tencent.qq",
    "jp.naver.line.mac",
    "com.kakao.KakaoTalkMac",
    "com.vng.zalo",
    "com.facebook.archon*",
    "com.sindresorhus.caprine",
    "im.riot.app",
    "com.wearezeta.zclient.mac",
    "com.loki-project.messenger-desktop",
    "chat.simplex.app",
    "com.loom.desktop",
];

/// Meetings at work. Blocked, and a meeting place.
const MEETING_APPS: &[&str] = &[
    "us.zoom.xos",
    "com.microsoft.teams*",
    "com.tinyspeck.slackmacgap",
    "com.cisco.webexmeetingsapp",
    "Cisco-Systems.Spark",
    "com.google.chat",
    "org.jitsi.jitsi-meet",
    "com.ringcentral.glip",
    "com.electron.lark",
    "com.larksuite.larkApp",
    "com.alibaba.DingTalkMac",
    "com.tencent.meeting",
    "com.tencent.tencentmeeting",
    "com.amazon.Amazon-Chime",
    "com.logmein.*",
    "Mattermost.Desktop",
    "chat.rocket",
    "com.gather.Gather",
    "app.tuple.app",
    "com.electron.8x8---virtual-office",
    "com.electron.dialpad",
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
    ("com.google.antigravity", "Antigravity"),
    ("dev.zed.Zed*", "Zed"),
    ("com.jetbrains.*", "JetBrains IDEs"),
    ("com.apple.dt.Xcode", "Xcode"),
    ("com.sublimetext.*", "Sublime Text"),
    ("com.panic.Nova", "Nova"),
    ("dev.kiro.desktop", "Kiro"),
    ("com.trae.app", "Trae"),
    ("com.voideditor.Void", "Void"),
    ("co.posit.positron", "Positron"),
    ("com.rstudio.desktop", "RStudio"),
    ("com.google.android.studio", "Android Studio"),
    ("com.macromates.TextMate", "TextMate"),
    ("com.barebones.bbedit", "BBEdit"),
    ("org.gnu.Emacs", "Emacs"),
    ("com.neovide.neovide", "Neovide"),
    ("com.qoder.app", "Qoder"),
    ("com.tencent.codebuddy", "CodeBuddy"),
    ("dev.zcode.app", "ZCode"),
    ("io.lapce", "Lapce"),
    ("dev.pulsar-edit.pulsar", "Pulsar"),
    ("com.coteditor.CotEditor", "CotEditor"),
    ("com.apple.Terminal", "Terminal"),
    ("com.googlecode.iterm2", "iTerm"),
    ("com.mitchellh.ghostty", "Ghostty"),
    ("dev.warp.*", "Warp"),
    ("net.kovidgoyal.kitty", "kitty"),
    ("org.alacritty", "Alacritty"),
    ("com.github.wez.wezterm", "WezTerm"),
    ("co.zeit.hyper", "Hyper"),
    ("org.tabby", "Tabby"),
    ("com.raphaelamorim.rio", "Rio"),
    ("com.cmuxterm.app", "cmux"),
    ("com.openai.codex", "ChatGPT"),
    ("com.anysphere.sand", "Grok Bot"),
    ("com.conductor.app", "Conductor"),
    ("com.electron.factory", "Factory"),
    ("ai.factory.desktop", "Factory"),
    ("ai.opencode.desktop", "OpenCode"),
    ("com.electron.goose", "Goose"),
    ("com.t3tools.t3code", "T3 Code"),
    ("com.nimbalyst.electron", "Nimbalyst"),
    ("com.anthropic.*", "Claude"),
    ("com.apple.SpeechRecognitionCore.speechrecognitiond", "macOS Dictation"),
    ("com.apple.inputmethod.ironwood", "macOS Dictation"),
    ("com.superduper.superwhisper", "Superwhisper"),
    ("com.electron.wispr-flow", "Wispr Flow"),
    ("com.prakashjoshipax.VoiceInk", "VoiceInk"),
    ("com.apple.FaceTime", "FaceTime"),
    ("com.apple.avconferenced", "FaceTime"),
    ("com.apple.telephonyutilities.*", "phone calls"),
    ("com.hnc.Discord*", "Discord"),
    ("com.skype.skype", "Skype"),
    ("net.whatsapp.WhatsApp", "WhatsApp"),
    ("ru.keepcoder.Telegram", "Telegram"),
    ("com.tdesktop.Telegram", "Telegram"),
    ("org.telegram.desktop", "Telegram"),
    ("com.viber.osx", "Viber"),
    ("com.tencent.xinWeChat", "WeChat"),
    ("com.tencent.qq", "QQ"),
    ("jp.naver.line.mac", "LINE"),
    ("com.kakao.KakaoTalkMac", "KakaoTalk"),
    ("com.vng.zalo", "Zalo"),
    ("com.facebook.archon*", "Messenger"),
    ("com.sindresorhus.caprine", "Caprine"),
    ("im.riot.app", "Element"),
    ("com.wearezeta.zclient.mac", "Wire"),
    ("com.loki-project.messenger-desktop", "Session"),
    ("chat.simplex.app", "SimpleX"),
    ("com.google.chat", "Google Chat"),
    ("org.jitsi.jitsi-meet", "Jitsi Meet"),
    ("com.ringcentral.glip", "RingCentral"),
    ("com.electron.lark", "Lark"),
    ("com.larksuite.larkApp", "Lark"),
    ("com.alibaba.DingTalkMac", "DingTalk"),
    ("com.tencent.meeting", "Tencent Meeting"),
    ("com.tencent.tencentmeeting", "VooV Meeting"),
    ("com.amazon.Amazon-Chime", "Amazon Chime"),
    ("com.logmein.*", "GoTo"),
    ("Mattermost.Desktop", "Mattermost"),
    ("chat.rocket", "Rocket"),
    ("com.gather.Gather", "Gather"),
    ("app.tuple.app", "Tuple"),
    ("com.electron.8x8---virtual-office", "8x8 Work"),
    ("com.electron.dialpad", "Dialpad"),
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
    /// The role of the app with bundle ID `id`: what a person chose for it, else what the
    /// lists give it, else none. Of two choices that fit, the one that records less holds,
    /// and none holds for a private call.
    pub fn role(&self, id: &str) -> Option<Role> {
        if is_private_call(id) {
            return Some(Role::Never);
        }
        self.choices.iter().filter(|(pattern, _)| matches(pattern, id)).map(|(_, role)| *role).min().or_else(|| built_in(id))
    }

    /// The role the lists the app comes with give `id`, whatever a person chose.
    pub fn own_role(id: &str) -> Option<Role> {
        built_in(id)
    }

    /// Gives `id` (a bundle ID or a pattern) the role a person chose for it. Choosing what
    /// the lists say anyway keeps nothing, and neither does a choice for a private call.
    pub fn choose(&mut self, id: &str, role: Role) {
        self.forget(id);
        if built_in(id) != Some(role) && !is_private_call(id) {
            self.choices.insert(id.to_owned(), role);
        }
    }

    /// Takes back what a person chose for `id`: the lists decide again.
    pub fn forget(&mut self, id: &str) {
        self.choices.retain(|chosen, _| !chosen.eq_ignore_ascii_case(id));
    }

    /// Every app the rules name with its role: the lists' own, each as a person left it,
    /// then what a person added.
    pub fn listed(&self) -> Vec<(String, Role)> {
        let chosen = |pattern: &str| self.choices.iter().find(|(each, _)| each.eq_ignore_ascii_case(pattern)).map(|(_, role)| *role);
        let own = [DEFAULT_ALLOW, DEFAULT_DICTATION, MEETING_APPS, BROWSERS, CALL_APPS].concat();
        let mut listed: Vec<(String, Role)> =
            own.iter().filter_map(|pattern| Some(((*pattern).to_owned(), chosen(pattern).or_else(|| built_in(pattern))?))).collect();
        let added = self.choices.iter().filter(|(pattern, _)| !own.iter().any(|each| each.eq_ignore_ascii_case(pattern)));
        listed.extend(added.map(|(pattern, role)| (pattern.clone(), *role)));
        listed
    }

    /// The rules as a person reads them, each app once and in the lists' own order.
    pub fn places(&self) -> Places {
        let listed = self.listed();
        let names = |role: Role| {
            let mut names: Vec<String> = Vec::new();
            for (pattern, _) in listed.iter().filter(|(_, each)| *each == role) {
                let name = name_of(pattern).unwrap_or(pattern);
                if !names.iter().any(|known| known == name) {
                    names.push(name.to_owned());
                }
            }
            names
        };
        Places { dictation: names(Role::Dictation), tools: names(Role::Tool), meetings: names(Role::Meeting), never: names(Role::Never) }
    }
}

/// What a person calls an app the lists come with, by its bundle ID or the lists' pattern.
pub fn name_of(id: &str) -> Option<&'static str> {
    NAMES.iter().find(|(pattern, _)| pattern.eq_ignore_ascii_case(id) || matches(pattern, id)).map(|(_, name)| *name)
}

pub fn matches(pattern: &str, id: &str) -> bool {
    match pattern.strip_suffix('*') {
        Some(prefix) => id
            .get(..prefix.len())
            .is_some_and(|head| head.eq_ignore_ascii_case(prefix)),
        None => pattern.eq_ignore_ascii_case(id),
    }
}

/// Whether a person's own side of a meeting may be recorded at a moment, for a window to say.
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
        self.role(id) == Some(Role::Dictation)
    }

    pub fn is_dictation(&self, id: &str) -> bool {
        self.role(id) == Some(Role::Tool)
    }

    pub fn blocks(&self, id: &str) -> bool {
        matches!(self.role(id), Some(Role::Never | Role::Meeting))
    }

    pub fn is_meeting_place(&self, id: &str) -> bool {
        self.role(id) == Some(Role::Meeting)
    }

    /// Whether `holder` is the app `front`, and one no list names and no choice was made
    /// for: a new app a person is talking to.
    fn is_new_in_front(&self, holder: &MicHolder, front: &str) -> bool {
        holder.app_bundle_id.as_deref().is_some_and(|id| id.eq_ignore_ascii_case(front)) && holder.ids().all(|id| self.role(id).is_none())
    }

    /// Whether other people speak in `id` by the app's own lists, whatever a person uses it
    /// for: a browser they dictate into has their calls as well.
    fn has_calls(&self, id: &str) -> bool {
        built_in(id) == Some(Role::Meeting) || CALLS_INSIDE.iter().any(|pattern| matches(pattern, id))
    }

    /// Whether `holder` may have the microphone for a call: any app but the ones a person
    /// dictates in. A process with no app to it is the system's, and listens for its own ends.
    pub fn may_be_call(&self, holder: &MicHolder) -> bool {
        let dictation = |id: &str| matches!(self.role(id), Some(Role::Dictation | Role::Tool)) && !self.has_calls(id);
        holder.ids().any(|id| self.blocks(id)) || (holder.app_bundle_id.is_some() && !holder.ids().any(dictation))
    }

    /// The verdict on one moment: `holders` have the microphone open, `frontmost` is the app
    /// in front, `meetings` says whether a person asked for their own side of them, and
    /// `alone` whether the microphone hears nobody but the person while a holder has it: the
    /// sound is on headphones. Asked with no holder, it is of the system's sound.
    ///
    /// 1. A blocked holder stops everything. So does a blocked app in front, unless every
    ///    holder is an app of the allowlist or of the blocklist: the app in front has a say
    ///    where the words would be written into it (a dictation tool) and where it may be
    ///    the one on a call (a call whose audio runs in a system daemon no list names). An
    ///    editor's own dictation is the editor's, and a meeting is its place's, wherever
    ///    the person looks meanwhile: a chat opened beside a meeting does not end the
    ///    meeting's recording. A meeting place stops nothing while a meeting may be
    ///    recorded; with the sound on speakers it stops everything like any call, and the
    ///    verdict says that this is why. So does a place for meetings that a person said
    ///    they dictate in: which of the two it is doing cannot be told. And so does an app no
    ///    list names that has the microphone and plays something on speakers, which is what a
    ///    call looks like and a level meter does not.
    /// 2. Otherwise an allowed holder starts a recording, and the words are for its app.
    /// 3. So does a dictation holder, and the words are for the app in front.
    /// 4. So does a meeting place, while a meeting may be recorded.
    /// 5. A holder nothing could be found out about counts as the app in front.
    /// 6. An app no list names that is in front and has the microphone itself may be one a
    ///    person talks to, as an editor is, and may be a call app the lists do not know. On
    ///    headphones it is recorded, since nobody else is heard either way. On speakers it
    ///    is not, and is noted, so that the person can say what they use it for. Only in
    ///    front: an app that keeps the microphone open behind the others (a noise canceller,
    ///    a meter) would have the room recorded all day.
    /// 7. Every other holder neither starts nor stops anything: a level meter or a voice
    ///    assistant listening for its name must not keep dictation from being recorded.
    pub fn evaluate(&self, holders: &[MicHolder], frontmost: Option<&str>, meetings: bool, alone: impl Fn(Option<&MicHolder>) -> bool) -> Verdict {
        if holders.is_empty() {
            return Verdict::Idle;
        }
        // A holder that is recorded, or refused, as itself: nothing about it hangs on the
        // app in front. A call app among them is refused as a holder below.
        let its_own = |holder: &MicHolder| holder.ids().any(|id| self.allows(id) || self.blocks(id));
        let front = frontmost.filter(|_| !holders.iter().all(its_own));
        // What a holder stops everything with, or the app in front (no holder).
        let stopped = |id: &str, holder: Option<&MicHolder>| match self.role(id) {
            Some(Role::Never) => Some(Verdict::Blocked { by: id.to_owned() }),
            Some(Role::Meeting) if !meetings => Some(Verdict::Blocked { by: id.to_owned() }),
            Some(Role::Meeting) if !alone(holder) => Some(Verdict::Speakers { by: id.to_owned() }),
            Some(Role::Dictation | Role::Tool) if holder.is_some() && self.has_calls(id) && !alone(holder) => Some(Verdict::Speakers { by: id.to_owned() }),
            _ => None,
        };
        let unknown_call = |holder: &MicHolder| {
            let id = holder.app_bundle_id.as_deref().filter(|_| holder.ids().all(|id| self.role(id).is_none()))?;
            (!holder.outputs.is_empty() && !alone(Some(holder))).then(|| Verdict::Speakers { by: id.to_owned() })
        };
        let mut stops = holders.iter().flat_map(|holder| holder.ids().filter_map(|id| stopped(id, Some(holder))).collect::<Vec<_>>()).collect::<Vec<_>>();
        stops.extend(front.and_then(|front| stopped(front, None)));
        stops.extend(holders.iter().filter_map(unknown_call));
        // A call anywhere comes first: a meeting beside it is not recorded either. And a private
        // one before any other, so that one that begins beside a tab that has had the
        // microphone all day is news.
        let weight = |stop: &Verdict| match stop {
            Verdict::Blocked { by } if self.role(by) == Some(Role::Never) => 0,
            Verdict::Blocked { .. } => 1,
            _ => 2,
        };
        if let Some(call) = stops.into_iter().min_by_key(weight) {
            return call;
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
        for holder in holders {
            // One that is here still may be recorded: it would have stopped everything above.
            if let Some(id) = holder.ids().find(|id| self.is_meeting_place(id)) {
                return Verdict::Meeting { app: id.to_string(), trigger: holder.label() };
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
        if let Some(front) = frontmost
            && let Some(holder) = holders.iter().find(|holder| self.is_new_in_front(holder, front))
            && alone(Some(holder))
        {
            return Verdict::Record { app: Some(front.to_string()), trigger: holder.label() };
        }
        Verdict::NotAllowed
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    impl AppRules {
        /// The verdict with meetings and the system's sound as `meetings` has them, and
        /// every app playing where the system does.
        fn at(&self, holders: &[MicHolder], frontmost: Option<&str>, meetings: Meetings) -> Verdict {
            self.evaluate(holders, frontmost, meetings != Meetings::Off, |_| meetings == Meetings::Headphones)
        }
    }

    fn app(pid: i32, bundle: &str) -> MicHolder {
        MicHolder {
            pid,
            app_bundle_id: Some(bundle.into()),
            process_bundle_id: Some(bundle.into()),
            executable: None,
            outputs: Vec::new(),
        }
    }

    fn helper(pid: i32, app: &str, process: &str) -> MicHolder {
        MicHolder {
            pid,
            app_bundle_id: Some(app.into()),
            process_bundle_id: Some(process.into()),
            executable: None,
            outputs: Vec::new(),
        }
    }

    fn daemon(pid: i32, process: &str) -> MicHolder {
        MicHolder {
            pid,
            app_bundle_id: None,
            process_bundle_id: Some(process.into()),
            executable: None,
            outputs: Vec::new(),
        }
    }

    fn unknown(pid: i32) -> MicHolder {
        MicHolder { pid, app_bundle_id: None, process_bundle_id: None, executable: Some("rec".into()), outputs: Vec::new() }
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
        assert_eq!(AppRules::default().at(&[], Some(VSCODE), Meetings::Off), Verdict::Idle);
    }

    #[test]
    fn dictation_in_an_allowed_app_is_recorded_for_that_app() {
        let holders = [helper(10, VSCODE, "com.microsoft.VSCode.helper")];
        assert_eq!(
            AppRules::default().at(&holders, Some(VSCODE), Meetings::Off),
            Verdict::Record { app: Some(VSCODE.into()), trigger: VSCODE.into() }
        );
    }

    #[test]
    fn antigravity_is_an_editor_and_a_call_beside_it_is_still_not_recorded() {
        const ANTIGRAVITY: &str = "com.google.antigravity";
        let rules = AppRules::default();
        assert_eq!(
            rules.at(&[app(10, ANTIGRAVITY)], Some(ANTIGRAVITY), Meetings::Off),
            Verdict::Record { app: Some(ANTIGRAVITY.into()), trigger: ANTIGRAVITY.into() }
        );
        assert_eq!(rules.at(&[app(10, ANTIGRAVITY), app(20, ZOOM)], Some(ANTIGRAVITY), Meetings::Off), Verdict::Blocked { by: ZOOM.into() });
        assert_eq!(name_of(ANTIGRAVITY), Some("Antigravity"));
    }

    #[test]
    fn a_new_app_is_recorded_on_headphones_and_in_front_and_never_on_speakers_or_beside_a_call() {
        const NEW: &str = "com.example.NewEditor";
        let rules = AppRules::default();
        let recorded = Verdict::Record { app: Some(NEW.into()), trigger: NEW.into() };
        // In front with the microphone, by itself or through a helper of its own, whether
        // meetings are asked for or not.
        for meetings in [true, false] {
            assert_eq!(rules.evaluate(&[app(1, NEW)], Some(NEW), meetings, |_| true), recorded);
            let through_helper = rules.evaluate(&[helper(1, NEW, "com.example.NewEditor.helper")], Some(NEW), meetings, |_| true);
            assert!(matches!(through_helper, Verdict::Record { app: Some(ref app), .. } if app == NEW), "{through_helper:?}");
            // The call case: it may be a call app no list knows, and on speakers the
            // microphone hears the others.
            assert_eq!(rules.evaluate(&[app(1, NEW)], Some(NEW), meetings, |_| false), Verdict::NotAllowed);
        }
        // Behind another app, or with nothing in front, it is the one that listens all day.
        assert_eq!(rules.at(&[app(1, NEW)], Some("com.apple.Notes"), Meetings::Headphones), Verdict::NotAllowed);
        assert_eq!(rules.at(&[app(1, NEW)], None, Meetings::Headphones), Verdict::NotAllowed);
        // A call app with the microphone stops it, as it stops an editor.
        assert_eq!(rules.at(&[app(1, NEW), app(20, ZOOM)], Some(NEW), Meetings::Off), Verdict::Blocked { by: ZOOM.into() });
        assert_eq!(
            rules.at(&[app(1, NEW), app(21, "com.apple.FaceTime")], Some(NEW), Meetings::Headphones),
            Verdict::Blocked { by: "com.apple.FaceTime".into() }
        );
        // A person who said they dictate in it is recorded on speakers too, one who turned it
        // off is not recorded in it, and one who said they talk with others in it is recorded
        // on headphones alone.
        let mut dictates = AppRules::default();
        dictates.choose(NEW, Role::Dictation);
        assert_eq!(dictates.at(&[app(1, NEW)], Some(NEW), Meetings::Speakers), recorded);
        let mut off = AppRules::default();
        off.choose(NEW, Role::Never);
        assert_eq!(off.at(&[app(1, NEW)], Some(NEW), Meetings::Off), Verdict::Blocked { by: NEW.into() });
        let mut talks = AppRules::default();
        talks.choose(NEW, Role::Meeting);
        assert_eq!(talks.at(&[app(1, NEW)], Some(NEW), Meetings::Speakers), Verdict::Speakers { by: NEW.into() });
    }

    #[test]
    fn a_call_in_a_messenger_is_never_recorded_whichever_build_of_it_it_is() {
        let rules = AppRules::default();
        for id in ["ru.keepcoder.Telegram", "com.tdesktop.Telegram", "org.telegram.desktop", "com.viber.osx", "com.tencent.xinWeChat", "jp.naver.line.mac", "im.riot.app"] {
            for meetings in [Meetings::Off, Meetings::Speakers, Meetings::Headphones] {
                assert_eq!(rules.at(&[app(1, id)], Some(id), meetings), Verdict::Blocked { by: id.into() }, "{id} {meetings:?}");
            }
        }
        // A recorder of rooms and meetings is no dictation tool until a person says so.
        let recorder = app(2, "com.goodsnooze.MacWhisper");
        assert_eq!(rules.at(std::slice::from_ref(&recorder), Some("com.apple.Notes"), Meetings::Off), Verdict::NotAllowed);
        assert_eq!(rules.at(&[recorder], Some("com.goodsnooze.MacWhisper"), Meetings::Speakers), Verdict::NotAllowed);
    }

    #[test]
    fn a_browser_a_person_dictates_in_is_still_never_recorded_on_speakers() {
        // Which of the two it is, a dictation or a call, cannot be told: on speakers neither
        // is recorded, and on headphones both may be.
        for id in [SAFARI, "com.google.Chrome", ZOOM] {
            let mut rules = AppRules::default();
            rules.choose(id, Role::Dictation);
            for meetings in [true, false] {
                assert_eq!(rules.evaluate(&[app(1, id)], Some(id), meetings, |_| false), Verdict::Speakers { by: id.into() });
                assert_eq!(rules.evaluate(&[app(1, id)], Some(id), meetings, |_| true), Verdict::Record { app: Some(id.into()), trigger: id.into() });
            }
            // Beside an editor it stops the editor's too: the call is in the room.
            let editor = helper(10, VSCODE, "com.microsoft.VSCode.helper");
            assert_eq!(rules.at(&[editor, app(1, id)], Some(VSCODE), Meetings::Speakers), Verdict::Speakers { by: id.into() });
            // A dictation tool that types into it hears the person alone, and is what the choice is for.
            let tool = daemon(50, "com.apple.SpeechRecognitionCore.speechrecognitiond");
            assert!(matches!(rules.at(&[tool], Some(id), Meetings::Speakers), Verdict::Record { .. }));
        }
    }

    #[test]
    fn a_coding_app_is_recorded_wherever_the_sound_goes_but_for_the_one_with_calls_of_its_own() {
        let rules = AppRules::default();
        let tool = daemon(50, "com.apple.SpeechRecognitionCore.speechrecognitiond");
        for id in ["dev.zed.Zed", "dev.zed.Zed-Preview"] {
            assert_eq!(rules.at(&[app(1, id)], Some(id), Meetings::Speakers), Verdict::Speakers { by: id.into() });
            assert_eq!(rules.at(&[app(1, id)], Some(id), Meetings::Headphones), Verdict::Record { app: Some(id.into()), trigger: id.into() });
            assert!(matches!(rules.at(std::slice::from_ref(&tool), Some(id), Meetings::Speakers), Verdict::Record { .. }), "dictation typed into it is the person's");
        }
        // Every other coding app is talked to by one person, wherever the sound goes.
        for id in ["com.jetbrains.pycharm", "com.openai.codex", "com.anysphere.sand", "dev.kiro.desktop", "com.google.android.studio", "com.cmuxterm.app", "com.anthropic.claudefordesktop"] {
            assert_eq!(rules.at(&[app(1, id)], Some(id), Meetings::Speakers), Verdict::Record { app: Some(id.into()), trigger: id.into() });
            assert!(!rules.may_be_call(&app(1, id)), "{id}");
        }
    }

    #[test]
    fn a_call_in_an_app_no_list_names_stops_a_dictation_beside_it_and_a_level_meter_does_not() {
        let rules = AppRules::default();
        let output = sov_platform::SoundOutput { id: "out".into(), name: "Out".into(), headphones: false, own_speakers: true };
        let (meter, editor) = (app(70, "com.example.Calls"), helper(10, VSCODE, "com.microsoft.VSCode.helper"));
        let call = MicHolder { outputs: vec![output], ..meter.clone() };
        for front in [VSCODE, "com.example.Calls"] {
            assert_eq!(rules.at(&[editor.clone(), call.clone()], Some(front), Meetings::Speakers), Verdict::Speakers { by: "com.example.Calls".into() });
            assert!(matches!(rules.at(&[editor.clone(), call.clone()], Some(front), Meetings::Headphones), Verdict::Record { .. }));
            assert!(matches!(rules.at(&[editor.clone(), meter.clone()], Some(front), Meetings::Speakers), Verdict::Record { .. }));
        }
        // What a person said it is for holds.
        let mut said = AppRules::default();
        said.choose("com.example.Calls", Role::Dictation);
        assert!(matches!(said.at(&[call], Some("com.example.Calls"), Meetings::Speakers), Verdict::Record { .. }));
    }

    #[test]
    fn any_app_but_one_that_is_dictated_in_may_have_the_microphone_for_a_call() {
        let rules = AppRules::default();
        for id in [FACETIME, ZOOM, SAFARI, TELEGRAM, "com.example.Calls", "dev.zed.Zed"] {
            assert!(rules.may_be_call(&app(1, id)), "{id}");
        }
        assert!(rules.may_be_call(&tab()) && rules.may_be_call(&daemon(1, "com.apple.avconferenced")));
        for dictation in [app(1, VSCODE), app(1, "com.superduper.superwhisper"), daemon(1, "com.apple.SpeechRecognitionCore.speechrecognitiond"), daemon(1, "com.apple.corespeechd"), unknown(1)] {
            assert!(!rules.may_be_call(&dictation), "{dictation:?}");
        }
    }

    #[test]
    fn it_is_the_meetings_own_sound_that_has_to_be_on_headphones() {
        let rules = AppRules::default();
        let (meeting, other) = (app(20, ZOOM), app(70, "com.example.LevelMeter"));
        // The meeting plays on speakers, whatever the system's own output is.
        let on_speakers = |holder: Option<&MicHolder>| holder.is_none_or(|holder| holder.pid != 20);
        assert_eq!(rules.evaluate(&[other.clone(), meeting.clone()], Some(ZOOM), true, on_speakers), Verdict::Speakers { by: ZOOM.into() });
        let on_headphones = |holder: Option<&MicHolder>| holder.is_some_and(|holder| holder.pid == 20);
        assert_eq!(rules.evaluate(&[other, meeting], Some(VSCODE), true, on_headphones), Verdict::Meeting { app: ZOOM.into(), trigger: ZOOM.into() });
    }

    #[test]
    fn a_call_is_never_recorded_even_with_an_editor_in_front() {
        let rules = AppRules::default();
        assert_eq!(
            rules.at(&[app(20, ZOOM)], Some(VSCODE), Meetings::Off),
            Verdict::Blocked { by: ZOOM.into() }
        );
        // The editor starts dictation while the call goes on: still nothing.
        assert_eq!(
            rules.at(&[helper(10, VSCODE, "com.microsoft.VSCode.helper"), app(20, ZOOM)], Some(VSCODE), Meetings::Off),
            Verdict::Blocked { by: ZOOM.into() }
        );
        assert_eq!(
            rules.at(&[app(21, "com.apple.FaceTime")], Some("com.apple.FaceTime"), Meetings::Off),
            Verdict::Blocked { by: "com.apple.FaceTime".into() }
        );
    }

    #[test]
    fn a_call_whose_audio_runs_in_a_daemon_is_blocked_by_the_app_in_front() {
        let holders = [daemon(30, "com.apple.some-new-call-daemon")];
        assert_eq!(
            AppRules::default().at(&holders, Some("com.apple.FaceTime"), Meetings::Off),
            Verdict::Blocked { by: "com.apple.FaceTime".into() }
        );
        // And with something else in front it starts nothing either.
        assert_eq!(AppRules::default().at(&holders, Some(VSCODE), Meetings::Off), Verdict::NotAllowed);
    }

    #[test]
    fn system_dictation_is_recorded_for_the_app_in_front() {
        let holders = [daemon(50, "com.apple.SpeechRecognitionCore.speechrecognitiond")];
        assert_eq!(
            AppRules::default().at(&holders, Some("com.apple.Notes"), Meetings::Off),
            Verdict::Record {
                app: Some("com.apple.Notes".into()),
                trigger: "com.apple.SpeechRecognitionCore.speechrecognitiond".into()
            }
        );
        // Not into a browser or a chat app, though.
        assert!(matches!(
            AppRules::default().at(&holders, Some("com.tinyspeck.slackmacgap"), Meetings::Off),
            Verdict::Blocked { .. }
        ));
    }

    #[test]
    fn a_dictation_tool_with_an_app_of_its_own_still_writes_for_the_app_in_front() {
        let holders = [app(51, "com.superduper.superwhisper")];
        assert_eq!(
            AppRules::default().at(&holders, Some("com.apple.mail"), Meetings::Off),
            Verdict::Record { app: Some("com.apple.mail".into()), trigger: "com.superduper.superwhisper".into() }
        );
    }

    #[test]
    fn a_tool_nothing_is_known_about_counts_as_the_app_in_front() {
        let rules = AppRules::default();
        assert_eq!(
            rules.at(&[unknown(60)], Some("com.apple.Terminal"), Meetings::Off),
            Verdict::Record { app: Some("com.apple.Terminal".into()), trigger: "rec".into() }
        );
        assert_eq!(rules.at(&[unknown(60)], Some("com.apple.Notes"), Meetings::Off), Verdict::NotAllowed);
        assert_eq!(rules.at(&[unknown(60)], None, Meetings::Off), Verdict::NotAllowed);
    }

    #[test]
    fn an_app_on_neither_list_starts_nothing_and_stops_nothing() {
        let rules = AppRules::default();
        let meter = app(70, "com.example.LevelMeter");
        assert_eq!(rules.at(std::slice::from_ref(&meter), Some(VSCODE), Meetings::Off), Verdict::NotAllowed);
        assert!(matches!(
            rules.at(&[meter, helper(10, VSCODE, "com.microsoft.VSCode.helper")], Some(VSCODE), Meetings::Off),
            Verdict::Record { .. }
        ));
    }

    #[test]
    fn block_wins_over_allow() {
        let mut rules = AppRules::default();
        rules.choose("com.example.*", Role::Dictation);
        rules.choose("com.example.Calls", Role::Never);
        assert!(matches!(rules.at(&[app(1, "com.example.Calls")], None, Meetings::Off), Verdict::Blocked { .. }));
        assert!(matches!(rules.at(&[app(1, "com.example.Editor")], None, Meetings::Off), Verdict::Record { .. }));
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
            rules.at(&[tab()], Some(TELEGRAM), Meetings::Headphones),
            Verdict::Meeting { app: SAFARI.into(), trigger: SAFARI.into() }
        );
        // And an editor's own dictation is the editor's.
        let editor = helper(10, VSCODE, "com.microsoft.VSCode.helper");
        assert_eq!(
            rules.at(std::slice::from_ref(&editor), Some(TELEGRAM), Meetings::Off),
            Verdict::Record { app: Some(VSCODE.into()), trigger: VSCODE.into() }
        );
        let dictation = daemon(50, "com.apple.SpeechRecognitionCore.speechrecognitiond");
        let call_daemon = daemon(30, "com.example.some-call-daemon");
        for meetings in [Meetings::Off, Meetings::Speakers, Meetings::Headphones] {
            let stopped = |holders: &[MicHolder], front: &str| matches!(rules.at(holders, Some(front), meetings), Verdict::Blocked { .. });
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
                rules.at(&[tab(), beside], Some(TELEGRAM), Meetings::Headphones),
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
                assert_eq!(rules.at(&holders, Some(front), Meetings::Off), Verdict::Blocked { by: place.into() });
            }
            assert_eq!(
                rules.at(&holders, Some(place), Meetings::Speakers),
                Verdict::Speakers { by: place.into() },
                "the microphone would hear the others"
            );
            assert_eq!(
                rules.at(&holders, Some(place), Meetings::Headphones),
                Verdict::Meeting { app: place.into(), trigger: place.into() }
            );
            // With an editor in front the meeting goes on, and so does its recording.
            assert_eq!(
                rules.at(&holders, Some(VSCODE), Meetings::Headphones),
                Verdict::Meeting { app: place.into(), trigger: place.into() }
            );
        }
    }

    #[test]
    fn a_private_call_is_never_recorded_whatever_is_asked() {
        let rules = AppRules::default();
        for meetings in [Meetings::Off, Meetings::Speakers, Meetings::Headphones] {
            assert_eq!(
                rules.at(&[app(21, FACETIME)], Some(FACETIME), meetings),
                Verdict::Blocked { by: FACETIME.into() }
            );
            // Its audio in a daemon the list does not name, the app in front.
            assert_eq!(
                rules.at(&[daemon(30, "com.apple.some-new-call-daemon")], Some(FACETIME), meetings),
                Verdict::Blocked { by: FACETIME.into() }
            );
            // A call beside a meeting: neither is recorded, whichever came first.
            assert!(matches!(
                rules.at(&[tab(), app(21, FACETIME)], Some(SAFARI), meetings),
                Verdict::Blocked { .. }
            ));
            // And it is the private one that is told of, though the tab had the microphone before.
            assert_eq!(rules.at(&[tab(), app(50, FACETIME)], Some(VSCODE), meetings), Verdict::Blocked { by: FACETIME.into() });
            // Nor dictation while the call is on.
            assert_eq!(
                rules.at(&[helper(10, VSCODE, "com.microsoft.VSCode.helper"), app(21, FACETIME)], Some(VSCODE), meetings),
                Verdict::Blocked { by: FACETIME.into() }
            );
        }
    }

    #[test]
    fn every_meeting_place_is_blocked_until_a_meeting_may_be_recorded() {
        let rules = AppRules::default();
        for place in [MEETING_APPS, BROWSERS].concat() {
            let id = place.trim_end_matches('*');
            assert!(rules.blocks(id), "{place}");
        }
        // And no app for private calls is a meeting place.
        for call in CALL_APPS {
            assert!(!rules.is_meeting_place(call.trim_end_matches('*')), "{call}");
        }
    }

    #[test]
    fn a_persons_choice_comes_before_the_lists_and_only_the_choice_is_stored() {
        let mut rules = AppRules::default();
        assert_eq!(serde_json::to_string(&rules).unwrap(), r#"{"choices":{}}"#, "the lists are the app's, not the person's");
        assert_eq!((rules.role("com.microsoft.VSCode"), rules.role("com.example.NewEditor")), (Some(Role::Dictation), None));

        // An app no list names, allowed: recorded as itself. The call case: one the person
        // talks with people in is a meeting place, recorded on headphones and never on speakers.
        rules.choose("com.example.NewEditor", Role::Dictation);
        rules.choose("com.example.Rooms", Role::Meeting);
        let editor = [app(1, "com.example.NewEditor")];
        assert!(matches!(rules.at(&editor, None, Meetings::Off), Verdict::Record { .. }));
        let rooms = [app(1, "com.example.Rooms")];
        assert!(matches!(rules.at(&rooms, None, Meetings::Headphones), Verdict::Meeting { .. }));
        assert!(matches!(rules.at(&rooms, None, Meetings::Speakers), Verdict::Speakers { .. }));
        assert!(matches!(rules.at(&rooms, None, Meetings::Off), Verdict::Blocked { .. }));

        // An app of the lists, turned off: nothing is recorded while it has the microphone.
        rules.choose("com.microsoft.VSCode", Role::Never);
        assert!(matches!(rules.at(&[app(1, "com.microsoft.VSCode")], None, Meetings::Off), Verdict::Blocked { .. }));
        // A private call cannot be chosen into being recorded, by its name or by a pattern
        // it falls under.
        for (id, role) in [("com.apple.FaceTime", Role::Meeting), ("com.apple.*", Role::Dictation)] {
            let mut rules = rules.clone();
            rules.choose(id, role);
            for meetings in [Meetings::Off, Meetings::Speakers, Meetings::Headphones] {
                let verdict = rules.at(&[app(1, "com.apple.FaceTime")], Some("com.apple.FaceTime"), meetings);
                assert_eq!(verdict, Verdict::Blocked { by: "com.apple.FaceTime".into() }, "{id} {meetings:?}");
            }
        }

        // Stored and read back, the choices are as they were; choosing what the lists say keeps nothing.
        let read: AppRules = serde_json::from_str(&serde_json::to_string(&rules).unwrap()).unwrap();
        assert_eq!(read, rules);
        rules.choose("com.microsoft.VSCode", Role::Dictation);
        rules.forget("com.example.rooms");
        assert_eq!(rules.choices.keys().collect::<Vec<_>>(), ["com.example.NewEditor"]);
        // Nor one that an earlier build let a person make and store.
        let stored: AppRules = serde_json::from_str(r#"{"choices":{"com.apple.FaceTime":"meeting","com.hnc.Discord":"dictation"}}"#).unwrap();
        assert_eq!(stored, AppRules::default());

        // Lists stored whole by an earlier build: what equals the app's own is dropped, the
        // rest is the person's. A role a newer build wrote is passed over.
        let old = r#"{"allow":["com.microsoft.VSCode","com.example.Mine"],"dictation":[],"block":["com.apple.FaceTime","us.zoom.xos","com.example.Calls"],"meetings":["us.zoom.xos"]}"#;
        let old: AppRules = serde_json::from_str(old).unwrap();
        assert_eq!(
            old.choices.iter().map(|(id, role)| (id.as_str(), *role)).collect::<Vec<_>>(),
            [("com.example.Calls", Role::Never), ("com.example.Mine", Role::Dictation)]
        );
        let newer: AppRules = serde_json::from_str(r#"{"choices":{"com.example.A":"dictation","com.example.B":"hologram"}}"#).unwrap();
        assert_eq!(newer.choices.len(), 1);

        // Every app the rules name is listed once with its role, the person's last.
        let listed = old.listed();
        assert_eq!(listed.iter().filter(|(id, _)| id == "com.microsoft.VSCode").count(), 1);
        assert_eq!(listed.last(), Some(&("com.example.Mine".to_owned(), Role::Dictation)));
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
        let dictated = rules.at(&[app(1, "com.superduper.superwhisper")], Some("com.apple.Notes"), Meetings::Off);
        assert!(matches!(dictated, Verdict::Record { app: Some(ref front), .. } if front == "com.apple.Notes"), "{dictated:?}");
        let unknown = rules.at(&[app(1, "com.example.NewEditor")], Some("com.apple.Notes"), Meetings::Headphones);
        assert_eq!(unknown, Verdict::NotAllowed);

        // What a person put into the rules by hand is shown as they wrote it.
        let mut own = AppRules::default();
        own.choose("com.example.Calls", Role::Never);
        assert_eq!(own.places().never.last().map(String::as_str), Some("com.example.Calls"));
    }

    #[test]
    fn dictation_beside_a_meeting_follows_the_meeting() {
        let rules = AppRules::default();
        let holders = [helper(10, VSCODE, "com.microsoft.VSCode.helper"), tab()];
        // On headphones the tab stops nothing, and the words are for the editor.
        assert_eq!(
            rules.at(&holders, Some(VSCODE), Meetings::Headphones),
            Verdict::Record { app: Some(VSCODE.into()), trigger: VSCODE.into() }
        );
        assert_eq!(
            rules.at(&holders, Some(VSCODE), Meetings::Speakers),
            Verdict::Speakers { by: SAFARI.into() }
        );
        // Dictation into a page: a browser in front does not hide it while a meeting may be
        // recorded.
        let dictation = [daemon(50, "com.apple.SpeechRecognitionCore.speechrecognitiond")];
        assert_eq!(
            rules.at(&dictation, Some(SAFARI), Meetings::Headphones),
            Verdict::Record {
                app: Some(SAFARI.into()),
                trigger: "com.apple.SpeechRecognitionCore.speechrecognitiond".into()
            }
        );
    }
}
