//! Looking at a window without showing it: its picture, in the light or the dark appearance,
//! and what it hands to VoiceOver. Both serve a review of a change to a window, from a
//! terminal (`school-of-voice window`, `settings`, `about`, `voiceover`).

use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{msg_send, sel};
use objc2_app_kit::{NSAppearance, NSAppearanceNameAqua, NSAppearanceNameDarkAqua, NSBitmapImageFileType, NSWindow};
use objc2_foundation::{NSArray, NSDictionary, NSString};

/// The appearance a picture is drawn in; the Mac's own when none is named.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Appearance {
    Light,
    Dark,
}

impl Appearance {
    /// Takes `--dark` or `--light` out of a subcommand's arguments.
    pub fn take(args: &mut Vec<String>) -> Option<Self> {
        let found = args.iter().position(|arg| arg == "--dark" || arg == "--light")?;
        Some(if args.remove(found) == "--dark" { Self::Dark } else { Self::Light })
    }
}

/// Takes `--height N` or `--width N` out of `args`: a size for the picture, in points.
pub fn take_size(args: &mut Vec<String>, name: &str) -> Result<Option<f64>, String> {
    let Some(found) = args.iter().position(|arg| arg == name) else { return Ok(None) };
    args.remove(found);
    if found >= args.len() {
        return Err(format!("{name} takes a number of points"));
    }
    let size = args.remove(found);
    match size.parse::<f64>() {
        Ok(points) if (200.0..=6000.0).contains(&points) => Ok(Some(points)),
        _ => Err(format!("{name} is 200 to 6000 points, and not {size}")),
    }
}

/// Gives a window that is not on the screen another size for its picture: to have a long page
/// whole, or to see a page in a narrow window, which is no narrower than a person can make it.
pub fn stretch(window: &NSWindow, width: Option<f64>, height: Option<f64>) {
    let mut frame = window.frame();
    frame.size.width = width.map_or(frame.size.width, |width| width.max(window.contentMinSize().width));
    frame.size.height = height.unwrap_or(frame.size.height);
    window.setFrame_display(frame, false);
}

/// Has `window` drawn in `appearance` whatever the Mac is set to.
pub fn dress(window: &NSWindow, appearance: Option<Appearance>) {
    use objc2_app_kit::NSAppearanceCustomization;
    // SAFETY: constants of AppKit.
    let name = match appearance {
        Some(Appearance::Dark) => unsafe { NSAppearanceNameDarkAqua },
        Some(Appearance::Light) => unsafe { NSAppearanceNameAqua },
        None => return,
    };
    window.setAppearance(NSAppearance::appearanceNamed(name).as_deref());
}

/// The window as a PNG: its title bar and toolbar with the content in them. Off screen there
/// is nothing behind a sidebar for its material to work on, so a chosen row is drawn as a
/// black bar; on screen it is the system's grey. A window that is not on screen is not the
/// one in front either, so a button with the accent (`parts::accented`) is drawn grey. A
/// picture is for layout and words; how a button looks is judged on the screen.
pub fn png(window: &NSWindow) -> Option<Vec<u8>> {
    let content = window.contentView()?;
    // SAFETY: the content view is in a window, whose frame view is its superview.
    let frame = unsafe { content.superview() }.unwrap_or(content);
    frame.layoutSubtreeIfNeeded();
    frame.displayIfNeeded();
    let bounds = frame.bounds();
    let rep = frame.bitmapImageRepForCachingDisplayInRect(bounds)?;
    frame.cacheDisplayInRect_toBitmapImageRep(bounds, &rep);
    // SAFETY: PNG takes no properties; an empty dictionary is valid.
    let data = unsafe { rep.representationUsingType_properties(NSBitmapImageFileType::PNG, &NSDictionary::new()) }?;
    Some(data.to_vec())
}

/// One thing VoiceOver stops on.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Element {
    /// How deep in the window it is.
    pub depth: usize,
    /// "AXButton", "AXStaticText".
    pub role: String,
    /// What VoiceOver calls it: its label, else its title.
    pub name: String,
    /// What it holds: a label's words, a switch's state.
    pub value: String,
    /// The sentence VoiceOver adds after a pause.
    pub help: String,
}

impl Element {
    /// A control a person presses or sets that VoiceOver could only call "button".
    pub fn unnamed(&self) -> bool {
        const NAMED: [&str; 12] = [
            "AXButton",
            "AXPopUpButton",
            "AXMenuButton",
            "AXCheckBox",
            "AXSwitch",
            "AXRadioButton",
            "AXTextField",
            "AXSearchField",
            "AXSlider",
            "AXImage",
            "AXDateTimeArea",
            "AXSegmentedControl",
        ];
        // The three buttons of a title bar are named by their kind, which this does not read.
        NAMED.contains(&self.role.as_str()) && self.name.trim().is_empty() && self.depth > 1
    }

    /// The line a terminal shows.
    pub fn line(&self) -> String {
        let mut line = format!("{}{}", "  ".repeat(self.depth), self.role.trim_start_matches("AX"));
        for (text, quote) in [(&self.name, "\""), (&self.value, "'")] {
            if !text.is_empty() {
                line += &format!(" {quote}{}{quote}", short(text));
            }
        }
        if !self.help.is_empty() {
            line += &format!(" ({})", short(&self.help));
        }
        if self.unnamed() {
            line += "   <-- NO NAME";
        }
        line
    }
}

/// One line of a terminal, however long the text.
fn short(text: &str) -> String {
    const MAX: usize = 90;
    let flat = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if flat.chars().count() > MAX { flat.chars().take(MAX - 1).collect::<String>() + "…" } else { flat }
}

fn responds(object: &AnyObject, selector: objc2::runtime::Sel) -> bool {
    // SAFETY: every object answers this.
    unsafe { msg_send![object, respondsToSelector: selector] }
}

/// One of NSAccessibility's getters that answer with an object or nil, as text.
fn string(object: &AnyObject, selector: objc2::runtime::Sel) -> String {
    if !responds(object, selector) {
        return String::new();
    }
    // SAFETY: the selectors passed are NSAccessibility's getters, which return an object or nil.
    let value: Option<Retained<AnyObject>> = unsafe { msg_send![object, performSelector: selector] };
    let Some(value) = value else { return String::new() };
    match value.downcast::<NSString>() {
        Ok(text) => text.to_string(),
        // A number (a switch's state, a gauge's part) or an attributed string.
        Err(other) => {
            // SAFETY: every object has a description.
            let description: Retained<NSString> = unsafe { msg_send![&*other, description] };
            description.to_string()
        }
    }
}

/// What a control was told to be called, when `object` is the cell that stands for it: a
/// button answers VoiceOver through its cell, and the cell with what was set on the button.
/// (Seen from outside the app, with the system's own inspector, 2026-12.)
fn told(object: &AnyObject, selector: objc2::runtime::Sel) -> String {
    if !responds(object, sel!(controlView)) {
        return String::new();
    }
    // SAFETY: NSCell's getter; a view or nil.
    let control: Option<Retained<AnyObject>> = unsafe { msg_send![object, controlView] };
    control.map(|control| string(&control, selector)).unwrap_or_default()
}

fn walk(object: &AnyObject, depth: usize, out: &mut Vec<Element>) {
    // SAFETY: NSAccessibility's own getter, answered by every view, cell and window.
    let is_element: bool =
        responds(object, sel!(isAccessibilityElement)) && unsafe { msg_send![object, isAccessibilityElement] };
    let mut below = depth;
    let role = string(object, sel!(accessibilityRole));
    if is_element {
        let first = |selector| Some(told(object, selector)).filter(|text| !text.is_empty()).unwrap_or_else(|| string(object, selector));
        let label = first(sel!(accessibilityLabel));
        let name = if label.is_empty() { first(sel!(accessibilityTitle)) } else { label };
        out.push(Element {
            depth,
            role: role.clone(),
            name,
            value: string(object, sel!(accessibilityValue)),
            help: first(sel!(accessibilityHelp)),
        });
        below += 1;
    }
    // A scroll bar's arrows and a stepper's are the system's, named by their kind.
    if matches!(role.as_str(), "AXScrollBar" | "AXIncrementor") {
        return;
    }
    // SAFETY: NSAccessibility's own getter; an array of objects or nil.
    let listed: Option<Retained<NSArray<AnyObject>>> =
        if responds(object, sel!(accessibilityChildren)) { unsafe { msg_send![object, accessibilityChildren] } } else { None };
    // A table off screen lists no rows to the getter, nor a row its cells; asked the way an
    // assistive app asks, they answer.
    let children = match listed {
        Some(listed) if !listed.is_empty() => Some(listed),
        _ if responds(object, sel!(accessibilityAttributeValue:)) => {
            let which = if matches!(role.as_str(), "AXTable" | "AXOutline") { "AXRows" } else { "AXChildren" };
            // SAFETY: the informal protocol every view and cell answers; for these attributes
            // an array or nil.
            let asked: Option<Retained<AnyObject>> = unsafe { msg_send![object, accessibilityAttributeValue: &*NSString::from_str(which)] };
            asked.and_then(|asked| asked.downcast::<NSArray>().ok())
        }
        _ => None,
    };
    for child in children.iter().flat_map(|children| children.iter()) {
        walk(&child, below, out);
    }
}

/// Everything VoiceOver stops on in `window`, in its order.
pub fn outline(window: &NSWindow) -> Vec<Element> {
    if let Some(content) = window.contentView() {
        content.layoutSubtreeIfNeeded();
    }
    let mut out = Vec::new();
    walk(window, 0, &mut out);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn element(depth: usize, role: &str, name: &str, value: &str) -> Element {
        Element { depth, role: role.into(), name: name.into(), value: value.into(), help: String::new() }
    }

    #[test]
    fn a_control_without_a_name_is_marked_and_a_label_is_not() {
        assert!(element(3, "AXButton", "", "").unnamed());
        assert!(element(3, "AXPopUpButton", " ", "Tuesday").unnamed(), "what it holds is not what it is");
        assert!(!element(3, "AXButton", "Practice", "").unnamed());
        assert!(!element(3, "AXStaticText", "", "thought").unnamed(), "a label is read by its words");
        assert!(!element(1, "AXButton", "", "").unnamed(), "the title bar's own buttons");
        assert!(element(3, "AXButton", "", "").line().ends_with("NO NAME"));
    }

    #[test]
    fn a_line_shows_the_role_the_name_and_what_it_holds() {
        assert_eq!(element(2, "AXCheckBox", "Show in the Dock", "1").line(), "    CheckBox \"Show in the Dock\" '1'");
        let long = element(0, "AXStaticText", "", &"word ".repeat(40));
        assert!(long.line().chars().count() < 110 && long.line().ends_with("…'"));
    }

    #[test]
    fn the_appearance_is_taken_out_of_the_arguments() {
        let mut args = vec!["file.png".to_string(), "--dark".into(), "2".into()];
        assert_eq!(Appearance::take(&mut args), Some(Appearance::Dark));
        assert_eq!(args, ["file.png", "2"]);
        assert_eq!(Appearance::take(&mut args), None);

        let mut args: Vec<String> = ["out.png", "--height", "1400", "2"].map(String::from).to_vec();
        assert_eq!(take_size(&mut args, "--height"), Ok(Some(1400.0)));
        assert_eq!(args, ["out.png", "2"]);
        assert_eq!(take_size(&mut args, "--height"), Ok(None));
        assert!(take_size(&mut vec!["--height".to_owned()], "--height").is_err());
        assert!(take_size(&mut vec!["--height".to_owned(), "tall".to_owned()], "--height").is_err());
        assert_eq!(take_size(&mut vec!["--width".to_owned(), "680".to_owned()], "--height"), Ok(None), "each by its own name");
    }
}
