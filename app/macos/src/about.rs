//! About School of Voice: AppKit's standard About panel with the app's icon, name, version
//! and build, who made it and where the source is. Nothing custom.

use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{AnyThread, Message};
use objc2_app_kit::{
    NSAboutPanelOptionApplicationName, NSAboutPanelOptionApplicationVersion, NSAboutPanelOptionCredits,
    NSAboutPanelOptionVersion, NSApplication, NSColor, NSFont, NSFontAttributeName, NSForegroundColorAttributeName,
    NSLinkAttributeName, NSMutableParagraphStyle, NSParagraphStyleAttributeName, NSTextAlignment, NSWindow,
};
use objc2_foundation::{
    MainThreadMarker, NSAttributedString, NSBundle, NSDictionary, NSMutableAttributedString, NSString, NSURL,
};

/// The copyright line.
pub const COPYRIGHT: &str = "© 2026 Eugene T";

/// Who made it, and where they are found.
pub const AUTHOR: (&str, &str) = ("eugene-tea", "https://github.com/eugene-tea");

/// Where the source is.
pub const REPO_URL: &str = "https://github.com/eugene-tea/school-of-voice";

/// The Info.plist key of the commit the bundle was built from (`scripts/bundle.sh`).
pub const COMMIT_KEY: &str = "SchoolOfVoiceCommit";

/// A string of the bundle's Info.plist. None outside a bundle (`cargo run`, the tests).
pub fn bundle_info(key: &str) -> Option<String> {
    NSBundle::mainBundle()
        .objectForInfoDictionaryKey(&NSString::from_str(key))
        .and_then(|value| value.downcast::<NSString>().ok())
        .map(|text| text.to_string())
        .filter(|text| !text.is_empty())
}

/// The version shown (`CFBundleShortVersionString`, else the crate's) and the build after it
/// in parentheses: the build number (`CFBundleVersion`, when the bundle has one that differs)
/// and the commit (`COMMIT_KEY`), as [`build_label`] joins them.
pub fn versions() -> (String, Option<String>) {
    let version = bundle_info("CFBundleShortVersionString").unwrap_or_else(|| env!("CARGO_PKG_VERSION").to_string());
    let number = bundle_info("CFBundleVersion").filter(|build| *build != version);
    (version, build_label(number, bundle_info(COMMIT_KEY)))
}

/// The build as shown: the build number, then the commit ("212, 7d5d5c664"). The number
/// orders two builds and counts dev's commits; the commit names the source in any clone.
pub fn build_label(number: Option<String>, commit: Option<String>) -> Option<String> {
    match (number, commit) {
        (Some(number), Some(commit)) => Some(format!("{number}, {commit}")),
        (number, commit) => number.or(commit),
    }
}

fn run(text: &str, link: Option<&str>, color: &NSColor) -> Retained<NSAttributedString> {
    let style = NSMutableParagraphStyle::new();
    style.setAlignment(NSTextAlignment::Center);
    let font = NSFont::systemFontOfSize(11.0);
    // SAFETY: AppKit's own attribute names.
    let (k_font, k_color, k_style, k_link) =
        unsafe { (NSFontAttributeName, NSForegroundColorAttributeName, NSParagraphStyleAttributeName, NSLinkAttributeName) };
    let mut keys: Vec<&NSString> = vec![k_font, k_color, k_style];
    let mut values: Vec<Retained<AnyObject>> = vec![font.into(), color.retain().into(), style.into()];
    if let Some(url) = link.and_then(|url| NSURL::URLWithString(&NSString::from_str(url))) {
        keys.push(k_link);
        values.push(url.into());
    }
    let refs: Vec<&AnyObject> = values.iter().map(|value| &**value).collect();
    let attrs = NSDictionary::from_slices(&keys, &refs);
    // SAFETY: valid string and attribute dictionary of AppKit attributes.
    unsafe { NSAttributedString::initWithString_attributes(NSAttributedString::alloc(), &NSString::from_str(text), Some(&attrs)) }
}

/// The notices of the open-source code the app is built from, which `scripts/bundle.sh`
/// puts into the bundle: the file's name without its ending.
const NOTICES: &str = "THIRD-PARTY-LICENSES";

/// The address of the notices in this bundle; none in a build that is no bundle.
fn notices() -> Option<String> {
    let path = NSBundle::mainBundle().pathForResource_ofType(Some(&NSString::from_str(NOTICES)), Some(&NSString::from_str("txt")))?;
    NSURL::fileURLWithPath(&path).absoluteString().map(|address| address.to_string())
}

/// The credits: who made it, "Source code on GitHub", and "Acknowledgements", the notices
/// of what the app is built from and of the engines it installs. The app opens none of
/// them by itself; a click hands the address to the person's browser, or the file to the
/// app that reads text.
pub fn credits() -> Retained<NSAttributedString> {
    let out = NSMutableAttributedString::new();
    let grey = NSColor::secondaryLabelColor();
    out.appendAttributedString(&run("By ", None, &grey));
    out.appendAttributedString(&run(AUTHOR.0, Some(AUTHOR.1), &grey));
    out.appendAttributedString(&run("\n", None, &grey));
    out.appendAttributedString(&run("Source code on GitHub", Some(REPO_URL), &grey));
    if let Some(notices) = notices() {
        out.appendAttributedString(&run(" · ", None, &grey));
        out.appendAttributedString(&run("Acknowledgements", Some(&notices), &grey));
    }
    out.into_super()
}

/// The panel's options.
pub fn options() -> Retained<NSDictionary<NSString, AnyObject>> {
    let (version, build) = versions();
    let credits = credits();
    let name = NSString::from_str("School of Voice");
    let version = NSString::from_str(&version);
    // An empty build hides the parentheses.
    let build = NSString::from_str(&build.unwrap_or_default());
    let copyright = NSString::from_str(COPYRIGHT);
    // SAFETY: AppKit's own option keys; "Copyright" is the documented string key.
    let keys: [&NSString; 5] = unsafe {
        [
            NSAboutPanelOptionApplicationName,
            NSAboutPanelOptionApplicationVersion,
            NSAboutPanelOptionVersion,
            NSAboutPanelOptionCredits,
            objc2_foundation::ns_string!("Copyright"),
        ]
    };
    let values: [&AnyObject; 5] = [&name, &version, &build, &credits, &copyright];
    NSDictionary::from_slices(&keys, &values)
}

/// Shows the About panel in front.
pub fn show(mtm: MainThreadMarker) {
    let app = NSApplication::sharedApplication(mtm);
    #[allow(deprecated)] // An accessory app is not brought forward by the cooperative call.
    app.activateIgnoringOtherApps(true);
    // SAFETY: the dictionary holds the documented keys with values of the documented types.
    unsafe { app.orderFrontStandardAboutPanelWithOptions(&options()) };
}

/// The panel put up, and its window (the one that was not there before): for a picture of
/// it, or for what it hands to VoiceOver (`look.rs`).
pub fn prepared(mtm: MainThreadMarker) -> Option<Retained<NSWindow>> {
    let app = NSApplication::sharedApplication(mtm);
    let before: Vec<usize> = app.windows().iter().map(|window| Retained::as_ptr(&window) as usize).collect();
    // SAFETY: as in `show`.
    unsafe { app.orderFrontStandardAboutPanelWithOptions(&options()) };
    app.windows().iter().find(|window| !before.contains(&(Retained::as_ptr(window) as usize)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_build_shown_is_the_number_then_the_commit() {
        let s = |text: &str| Some(text.to_string());
        assert_eq!(build_label(s("212"), s("7d5d5c664")), s("212, 7d5d5c664"));
        assert_eq!(build_label(s("212"), s("7d5d5c664+")), s("212, 7d5d5c664+"), "a tree that differed from its commit");
        assert_eq!(build_label(s("1"), None), s("1"), "built where there is no git");
        assert_eq!(build_label(None, s("7d5d5c664")), s("7d5d5c664"));
        assert_eq!(build_label(None, None), None, "outside a bundle: no parentheses");
    }
}
