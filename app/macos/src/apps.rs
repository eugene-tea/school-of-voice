//! The apps on this Mac, for Settings to list the ones a person is recorded in.
//!
//! The rules know apps by bundle ID, and know many more than anyone has. What a person is
//! shown is what they have: the apps in the folders apps are kept in, each with its role,
//! and beside them the apps that had the microphone and were not recorded.

use std::cell::RefCell;
use std::path::{Path, PathBuf};

use objc2::rc::Retained;
use objc2_app_kit::{NSColor, NSImage, NSImageSymbolConfiguration, NSWorkspace};
use objc2_foundation::{NSBundle, NSNumber, NSString};
use sov_core::paths::local_date;
use sov_core::policy::{AppRules, Role};
use sov_core::{DataPaths, Db, now_ms};
use sov_platform_macos::data_dir;

/// An app found on this Mac.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Installed {
    pub bundle_id: String,
    /// As its file is called, without `.app`.
    pub name: String,
    pub path: String,
}

/// An app as Settings lists it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AppRow {
    pub bundle_id: String,
    pub name: String,
    /// Where it is, for its icon; none for an app that is named in a choice and not found.
    pub path: Option<String>,
    /// What it is to the capture; none for an app no list names.
    pub role: Option<Role>,
    /// How many times in the last week it had the microphone and nothing was recorded.
    pub unrecorded: u32,
    /// It is an app no list names that the person was recorded in while it was in front
    /// (`Settings::met_apps`): what puts it on the list, turned on.
    pub recorded: bool,
}

impl AppRow {
    /// Whether anything is recorded while this app has the microphone: by its role, or,
    /// for an app no list names, because it is recorded while it is in front and was.
    pub fn is_on(&self) -> bool {
        match self.role {
            Some(role) => matches!(role, Role::Dictation | Role::Tool | Role::Meeting),
            None => self.recorded,
        }
    }
}

/// The rows of the list: every app found that has a role, was recorded or was not, and
/// every app a person made a choice for, by name.
pub fn rows(rules: &AppRules, installed: &[Installed], unrecorded: &[(String, u32)], recorded: &[String]) -> Vec<AppRow> {
    let times = |id: &str| unrecorded.iter().filter(|(each, _)| each.eq_ignore_ascii_case(id)).map(|(_, times)| *times).sum();
    let was_recorded = |id: &str| recorded.iter().any(|each| each.eq_ignore_ascii_case(id));
    let mut rows: Vec<AppRow> = Vec::new();
    for app in installed {
        let row = AppRow {
            bundle_id: app.bundle_id.clone(),
            name: app.name.clone(),
            path: Some(app.path.clone()),
            role: rules.role(&app.bundle_id),
            unrecorded: times(&app.bundle_id),
            recorded: was_recorded(&app.bundle_id),
        };
        // An app kept in two folders is one app.
        let known = rows.iter().any(|each| each.bundle_id.eq_ignore_ascii_case(&row.bundle_id));
        if !known && (row.role.is_some() || row.unrecorded > 0 || row.recorded) {
            rows.push(row);
        }
    }
    // A choice for an app that is not found stays in sight, so that it can be taken back.
    for (id, role) in rules.choices.iter().filter(|(id, _)| !id.ends_with('*')) {
        if !rows.iter().any(|each| each.bundle_id.eq_ignore_ascii_case(id)) {
            let name = sov_core::policy::name_of(id).unwrap_or(id).to_owned();
            rows.push(AppRow { bundle_id: id.clone(), name, path: None, role: Some(*role), unrecorded: times(id), recorded: was_recorded(id) });
        }
    }
    // An app no list names that had the microphone and is not found (run from a disk
    // image, say) is named by what the system called it, so that the person still hears
    // of it.
    let met = unrecorded.iter().map(|(id, _)| id).chain(recorded);
    for id in met {
        if !rows.iter().any(|each| each.bundle_id.eq_ignore_ascii_case(id)) && rules.role(id).is_none() {
            rows.push(AppRow { bundle_id: id.clone(), name: id.clone(), path: None, role: None, unrecorded: times(id), recorded: was_recorded(id) });
        }
    }
    rows.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()).then(a.bundle_id.cmp(&b.bundle_id)));
    rows
}

/// What a look found: the apps, and the ones not recorded in the last week with how often.
struct Seen {
    installed: Vec<Installed>,
    unrecorded: Vec<(String, u32)>,
}

thread_local! {
    static SEEN: RefCell<Option<Seen>> = const { RefCell::new(None) };
}

/// Looks again at which apps are on this Mac and which were not recorded: when Settings is
/// opened or comes to the front, never while nobody is looking.
pub fn refresh() {
    let unrecorded = unrecorded();
    let mut installed = scan();
    // An app that was not recorded may be kept anywhere: the system knows where.
    for (id, _) in &unrecorded {
        if !installed.iter().any(|app| app.bundle_id.eq_ignore_ascii_case(id))
            && let Some(app) = found(id)
        {
            installed.push(app);
        }
    }
    SEEN.with(|seen| *seen.borrow_mut() = Some(Seen { installed, unrecorded }));
}

/// The list for `rules`, from what the last look found. `met` are the apps no list names
/// that the person was recorded in.
pub fn listed(rules: &AppRules, met: &[String]) -> Vec<AppRow> {
    if SEEN.with(|seen| seen.borrow().is_none()) {
        refresh();
    }
    SEEN.with(|seen| {
        let mut seen = seen.borrow_mut();
        let Some(seen) = seen.as_mut() else { return Vec::new() };
        // One of them may be kept anywhere: the system knows where.
        for id in met {
            if !seen.installed.iter().any(|app| app.bundle_id.eq_ignore_ascii_case(id))
                && let Some(app) = found(id)
            {
                seen.installed.push(app);
            }
        }
        rows(rules, &seen.installed, &seen.unrecorded, met)
    })
}

/// The apps that had the microphone and were not recorded in the last week, from the
/// database, read and closed.
fn unrecorded() -> Vec<(String, u32)> {
    let now = now_ms();
    let (from, to) = (local_date(now - 6 * 86_400_000), local_date(now));
    Db::open(&DataPaths::new(data_dir()).db()).and_then(|db| db.unrecorded(&from, &to)).unwrap_or_default()
}

/// The app at `path`, if it is one with a bundle ID.
pub fn at(path: &Path) -> Option<Installed> {
    bundle_at(path).map(|(app, _)| app)
}

/// The same, with whether it is an app a person opens and sees: one with a place in the
/// Dock. A helper that an app installs beside itself (a URL handler, a login agent) is not.
fn bundle_at(path: &Path) -> Option<(Installed, bool)> {
    path.file_name()?.to_str()?.strip_suffix(".app")?;
    let path = path.to_str()?.to_owned();
    let name = crate::names::file_name(&NSString::from_str(&path));
    let bundle = NSBundle::bundleWithPath(&NSString::from_str(&path))?;
    let bundle_id = bundle.bundleIdentifier()?.to_string();
    let set = |key: &str| {
        bundle.objectForInfoDictionaryKey(&NSString::from_str(key)).is_some_and(|value| {
            let number = value.downcast_ref::<NSNumber>().is_some_and(|number| number.boolValue());
            let text = value.downcast_ref::<NSString>().is_some_and(|text| matches!(text.to_string().as_str(), "1" | "YES" | "true"));
            number || text
        })
    };
    let seen = !set("LSUIElement") && !set("LSBackgroundOnly");
    Some((Installed { bundle_id, name, path }, seen))
}

/// The installed app with this bundle ID, wherever it is kept.
fn found(bundle_id: &str) -> Option<Installed> {
    let url = NSWorkspace::sharedWorkspace().URLForApplicationWithBundleIdentifier(&NSString::from_str(bundle_id))?;
    at(Path::new(&url.path()?.to_string()))
}

/// The apps in the folders apps are kept in, and in the folders one level inside those
/// (Utilities, a suite's own folder).
fn scan() -> Vec<Installed> {
    let mut folders: Vec<PathBuf> = vec!["/Applications".into(), "/System/Applications".into()];
    if let Some(home) = std::env::var_os("HOME") {
        folders.push(Path::new(&home).join("Applications"));
    }
    let mut apps = Vec::new();
    for folder in folders {
        for entry in entries(&folder) {
            match bundle_at(&entry) {
                Some((app, true)) => apps.push(app),
                Some((_, false)) => {}
                None if entry.is_dir() && entry.extension().is_none() => {
                    apps.extend(entries(&entry).iter().filter_map(|inner| bundle_at(inner)).filter(|(_, seen)| *seen).map(|(app, _)| app));
                }
                None => {}
            }
        }
    }
    apps
}

fn entries(folder: &Path) -> Vec<PathBuf> {
    std::fs::read_dir(folder).map(|entries| entries.flatten().map(|entry| entry.path()).collect()).unwrap_or_default()
}

/// The icon of the app at `path`, as the Finder shows it. Of an app that is a link (Safari
/// is, to where the system keeps it) it is the app's own, without a link's arrow.
pub fn icon(path: &str) -> Retained<NSImage> {
    let real = std::fs::canonicalize(path).ok().and_then(|real| real.to_str().map(str::to_owned));
    NSWorkspace::sharedWorkspace().iconForFile(&NSString::from_str(real.as_deref().unwrap_or(path)))
}

/// The icon of the app `bundle_id` names, when it is on this Mac.
pub fn icon_of(bundle_id: &str) -> Option<Retained<NSImage>> {
    let workspace = NSWorkspace::sharedWorkspace();
    let url = workspace.URLForApplicationWithBundleIdentifier(&NSString::from_str(bundle_id))?;
    let path = url.path()?;
    Some(workspace.iconForFile(&path))
}

/// What stands in a list of apps for one that is not on this Mac: an empty outline, in
/// the grey of what is not there.
pub fn no_icon() -> Option<Retained<NSImage>> {
    let outline = NSImage::imageWithSystemSymbolName_accessibilityDescription(&NSString::from_str("app.dashed"), None)?;
    let grey = NSImageSymbolConfiguration::configurationWithHierarchicalColor(&NSColor::tertiaryLabelColor());
    outline.imageWithSymbolConfiguration(&grey)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn app(id: &str, name: &str) -> Installed {
        Installed { bundle_id: id.into(), name: name.into(), path: format!("/Applications/{name}.app") }
    }

    #[test]
    fn the_list_is_the_apps_on_this_mac_that_have_a_role_or_were_not_recorded() {
        let installed = [
            app("us.zoom.xos", "zoom.us"),
            app("com.microsoft.VSCode", "Visual Studio Code"),
            app("com.apple.Notes", "Notes"),
            app("com.openai.chat", "ChatGPT"),
            app("com.apple.FaceTime", "FaceTime"),
            app("com.microsoft.VSCode", "Visual Studio Code"),
        ];
        let mut rules = AppRules::default();
        let rows = self::rows(&rules, &installed, &[("com.openai.chat".into(), 3)], &[]);
        let shown: Vec<(&str, Option<Role>, u32, bool)> =
            rows.iter().map(|row| (row.name.as_str(), row.role, row.unrecorded, row.is_on())).collect();
        // By name; an app nobody has is not listed, nor one with no role that was never seen.
        assert_eq!(
            shown,
            [
                ("ChatGPT", None, 3, false),
                ("FaceTime", Some(Role::Never), 0, false),
                ("Visual Studio Code", Some(Role::Dictation), 0, true),
                ("zoom.us", Some(Role::Meeting), 0, true),
            ]
        );

        // A choice shows at once, and one for an app that is not found stays in sight.
        rules.choose("com.openai.chat", Role::Dictation);
        rules.choose("com.example.Gone", Role::Never);
        let rows = self::rows(&rules, &installed, &[("com.openai.chat".into(), 3)], &[]);
        assert_eq!((rows[0].name.as_str(), rows[0].role, rows[0].is_on()), ("ChatGPT", Some(Role::Dictation), true));
        assert_eq!((rows[1].name.as_str(), rows[1].path.as_deref(), rows[1].role), ("com.example.Gone", None, Some(Role::Never)));
        let unseen = self::rows(&AppRules::default(), &[], &[("com.example.Portable".into(), 2)], &[]);
        assert_eq!((unseen[0].name.as_str(), unseen[0].role, unseen[0].unrecorded), ("com.example.Portable", None, 2));

        // A new app that was recorded in front is listed turned on, so that it can be turned
        // off; a clip of an app the lists know changes nothing about its row.
        let recorded = ["com.example.NewChat".to_owned(), "com.microsoft.VSCode".to_owned()];
        let met = self::rows(&AppRules::default(), &[], &[("com.example.Portable".into(), 2)], &recorded);
        let new = met.iter().find(|row| row.bundle_id == "com.example.NewChat").expect("listed");
        assert_eq!((new.role, new.recorded, new.is_on()), (None, true, true));
        assert!(!met.iter().find(|row| row.bundle_id == "com.example.Portable").unwrap().is_on());
        assert!(!met.iter().any(|row| row.bundle_id == "com.microsoft.VSCode"), "not on this Mac, and no new app");
        let mut off = AppRules::default();
        off.choose("com.example.NewChat", Role::Never);
        let chosen = self::rows(&off, &[], &[], &recorded);
        assert_eq!((chosen[0].role, chosen[0].is_on()), (Some(Role::Never), false), "what the person chose is what counts");
    }
}
