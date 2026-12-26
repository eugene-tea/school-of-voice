//! Alerts that never block: a standard `NSAlert`, shown as a sheet on the window whose
//! action raised it, or as an ordinary window when that window is gone, its answer going to
//! a closure as the index of the button clicked.
//!
//! What the app says in answer to something a person did in a window belongs to that
//! window: a sheet comes down over it, wherever on the screen it is, and not in the middle
//! of the screen over whatever else is there. `beginSheetModalForWindow:completionHandler:`
//! runs no modal loop, so nothing of the app's stops while an alert waits (`runModal` would
//! hold the main run loop's default mode, and with it what the capture service reports).
//! [`place`] chooses: a sheet only while the window is on screen and carries no other sheet
//! of ours (two never stack: the second shows free-standing). A sheet whose window closes
//! ends with its cancel answer.
//!
//! [`keys`] says which button answers Return and which Escape. An alert's only button
//! answers both: AppKit gives a button one key, and Escape set on it would take Return
//! from it, so it keeps Return and a key monitor clicks it on Escape.

use std::cell::RefCell;
use std::ptr::NonNull;
use std::rc::Rc;

use block2::RcBlock;
use objc2::Message;
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, NSObjectProtocol, ProtocolObject};
use objc2_app_kit::{
    NSAlert, NSAlertStyle, NSApplication, NSButton, NSEvent, NSEventMask, NSEventModifierFlags, NSEventType, NSModalResponse,
    NSWindow, NSWindowWillCloseNotification,
};
use objc2_foundation::{MainThreadMarker, NSNotification, NSNotificationCenter, NSOperationQueue, NSPoint, NSString};

use crate::form::{self, ActionTarget};

/// The code a sheet ends with when an alert under the same key replaces it (no answer).
const ENDED_REPLACED: NSModalResponse = -1000; // NSModalResponseStop
/// The code a sheet ends with when its window closes (the cancel answer).
const ENDED_WINDOW_CLOSED: NSModalResponse = -1001; // NSModalResponseAbort
/// `NSAlertFirstButtonReturn`: button `i` ends a sheet with this plus `i`.
const FIRST_BUTTON: NSModalResponse = 1000;

/// The Escape key's code on every keyboard layout.
const ESCAPE_KEY: u16 = 53;

/// The keys that answer a button.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Keys {
    Return,
    Escape,
    /// An alert's only button: there is nothing else for either key to mean.
    Both,
    Neither,
}

/// The keys that answer button `i` of `count`, `cancel` being the one that leaves things
/// as they are and `destructive` the one that takes something away for good. An only
/// button answers both. Of several, the cancel button answers Escape and the first,
/// unless it is that one, Return; the destructive one answers neither, as on the Mac
/// nothing is taken away by a Return typed too soon (AppKit drops the key from it). Where
/// an answer is `to_choose`, none is given by Return.
pub fn keys(count: usize, cancel: Option<usize>, destructive: Option<usize>, to_choose: bool, i: usize) -> Keys {
    if i >= count {
        Keys::Neither
    } else if count == 1 {
        Keys::Both
    } else if cancel == Some(i) {
        Keys::Escape
    } else if i == 0 && destructive != Some(0) && !to_choose {
        Keys::Return
    } else {
        Keys::Neither
    }
}

/// The key equivalent a button answering `keys` is given (`None`: AppKit's own stays). An
/// only button's is Return, which also draws it as the default; its Escape is the key
/// monitor's ([`watch_escape`]).
fn key_equivalent(keys: Keys) -> Option<&'static str> {
    match keys {
        Keys::Return | Keys::Both => Some("\r"),
        Keys::Escape => Some("\u{1b}"),
        Keys::Neither => None,
    }
}

/// A key down that is Escape as a person types it to answer an alert: without ⌘, ⌃ or ⌥
/// (⇧ and Caps Lock do not change it).
fn plain_escape(code: u16, flags: NSEventModifierFlags) -> bool {
    code == ESCAPE_KEY && !flags.intersects(NSEventModifierFlags::Command | NSEventModifierFlags::Control | NSEventModifierFlags::Option)
}

/// Where an alert shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Place {
    /// A sheet on the window the action came from.
    Sheet,
    /// An ordinary alert window, centred on the screen.
    Free,
}

/// Where an alert shows: a sheet when the action came from a window (`from_window`), that
/// window is on screen (`window_up`), and it carries no other sheet of ours (`sheet_up`);
/// free-standing otherwise (a window closed meanwhile, a second alert while a sheet waits).
pub fn place(from_window: bool, window_up: bool, sheet_up: bool) -> Place {
    if from_window && window_up && !sheet_up { Place::Sheet } else { Place::Free }
}

/// The answer a sheet's end code means: the button clicked (Return and Escape click theirs),
/// the cancel button when the window closed under it, nothing when it was replaced.
fn answer(code: NSModalResponse, cancel: Option<usize>) -> Option<usize> {
    match code {
        ENDED_WINDOW_CLOSED => cancel,
        c if c >= FIRST_BUTTON => usize::try_from(c - FIRST_BUTTON).ok(),
        _ => None,
    }
}

/// A sheet's window and the observer of its closing.
struct Sheet {
    parent: Retained<NSWindow>,
    observer: Retained<ProtocolObject<dyn NSObjectProtocol>>,
}

impl Drop for Sheet {
    fn drop(&mut self) {
        // SAFETY: the token came from the default center's addObserverForName.
        unsafe { NSNotificationCenter::defaultCenter().removeObserver(self.observer.as_ref()) };
    }
}

/// One shown alert.
struct Shown {
    id: u64,
    alert: Retained<NSAlert>,
    /// Its only button, which Escape typed in its window clicks.
    escape: Option<Retained<NSButton>>,
    /// The free-standing alert's button target (a sheet's buttons keep the alert's own).
    _target: Option<Retained<ActionTarget>>,
    key: &'static str,
    sheet: Option<Sheet>,
}

thread_local! {
    static SHOWN: RefCell<Vec<Shown>> = const { RefCell::new(Vec::new()) };
    static NEXT: std::cell::Cell<u64> = const { std::cell::Cell::new(1) };
    /// Alerts closed, kept until the main queue's next turn: one closed from its own button
    /// (an alert that shows the next under the same key) is still running that button's
    /// action, whose target must outlive it.
    static CLOSED: RefCell<Vec<Shown>> = const { RefCell::new(Vec::new()) };
    /// The key monitor, there from the first alert with an only button.
    static MONITOR: RefCell<Option<Retained<AnyObject>>> = const { RefCell::new(None) };
}

/// What an alert says and offers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AlertSpec {
    /// Alerts with the same key replace each other (one update alert at a time).
    pub key: &'static str,
    pub title: String,
    pub text: String,
    /// Button titles, the default first.
    pub buttons: Vec<String>,
    /// The button Escape answers, if any.
    pub cancel: Option<usize>,
    /// The button that takes something away for good, if any: macOS marks it.
    pub destructive: Option<usize>,
    /// The answers are of one weight and one has to be chosen: Return gives none.
    pub to_choose: bool,
    /// A warning (caution icon) instead of an informational alert.
    pub warning: bool,
    /// Activate the app (the person asked); false shows it above other windows without
    /// taking the keyboard focus.
    pub activate: bool,
}

/// The alert with its texts and buttons (the one under the same key closed), its only
/// button when Escape is to click it, and its number.
fn make(mtm: MainThreadMarker, spec: &AlertSpec) -> (Retained<NSAlert>, Option<Retained<NSButton>>, u64) {
    close(spec.key);
    let alert = NSAlert::new(mtm);
    alert.setMessageText(&NSString::from_str(&spec.title));
    alert.setInformativeText(&NSString::from_str(&spec.text));
    alert.setAlertStyle(if spec.warning { NSAlertStyle::Warning } else { NSAlertStyle::Informational });
    let mut escape = None;
    for (i, title) in spec.buttons.iter().enumerate() {
        let b = alert.addButtonWithTitle(&NSString::from_str(title));
        let keys = keys(spec.buttons.len(), spec.cancel, spec.destructive, spec.to_choose, i);
        if let Some(key) = key_equivalent(keys) {
            b.setKeyEquivalent(&NSString::from_str(key));
        } else if spec.to_choose {
            // AppKit gives an alert's first button Return by itself.
            b.setKeyEquivalent(&NSString::from_str(""));
        }
        if keys == Keys::Both {
            escape = Some(b.clone());
        }
        if spec.destructive == Some(i) {
            b.setHasDestructiveAction(true);
        }
    }
    if escape.is_some() {
        watch_escape(mtm);
    }
    // Never brought back by macOS's reopen at login.
    alert.window().setRestorable(false);
    let id = NEXT.with(|n| {
        let id = n.get();
        n.set(id + 1);
        id
    });
    (alert, escape, id)
}

/// Has Escape answer an alert's only button from here on: one monitor of the keys typed in
/// this app's own windows, which does nothing until one is typed.
fn watch_escape(mtm: MainThreadMarker) {
    if MONITOR.with(|m| m.borrow().is_some()) {
        return;
    }
    let handler = RcBlock::new(move |event: NonNull<NSEvent>| -> *mut NSEvent {
        // SAFETY: AppKit hands the handler a live event for the length of the call.
        let e = unsafe { event.as_ref() };
        let spent = e.window(mtm).is_some_and(|window| escape_answered(&window, e.keyCode(), e.modifierFlags()));
        if spent { std::ptr::null_mut() } else { event.as_ptr() }
    });
    // SAFETY: the handler returns the event it was given or nil, as the API asks, and runs
    // on the main thread, where the alert list lives.
    let monitor = unsafe { NSEvent::addLocalMonitorForEventsMatchingMask_handler(NSEventMask::KeyDown, &handler) };
    if monitor.is_none() {
        tracing::warn!("alert: no key monitor; Escape does not answer an alert's only button");
    }
    MONITOR.with(|m| *m.borrow_mut() = monitor);
}

/// Clicks the only button of the alert that `window` is, when the key typed in it is a
/// plain Escape; true when it did (the key is then spent).
pub fn escape_answered(window: &NSWindow, code: u16, flags: NSEventModifierFlags) -> bool {
    if !plain_escape(code, flags) {
        return false;
    }
    // Out of the list's borrow before the click: its action may close or show alerts.
    let Some(button) = SHOWN.with(|s| s.borrow().iter().find(|a| std::ptr::eq(&*a.alert.window(), window)).and_then(|a| a.escape.clone()))
    else {
        return false;
    };
    tracing::debug!("alert: Escape answers its only button");
    // SAFETY: a live button of a shown alert; no sender, as a key equivalent's click has.
    unsafe { button.performClick(None) };
    true
}

/// Builds the free-standing alert and its laid-out window, without showing it.
fn build(mtm: MainThreadMarker, spec: AlertSpec, on_button: impl Fn(usize) + 'static) -> Retained<NSWindow> {
    let (alert, escape, id) = make(mtm, &spec);
    let target = ActionTarget::new(mtm, move |tag| {
        // The window goes now; the alert and this target after the click is handled.
        if let Some(w) = SHOWN.with(|s| s.borrow().iter().find(|a| a.id == id).map(|a| a.alert.window())) {
            w.orderOut(None);
        }
        dispatch2::DispatchQueue::main().exec_async(move || drop_where(|a| a.id == id));
        on_button(tag as usize);
    });
    for (i, b) in alert.buttons().iter().enumerate() {
        form::wire(&b, &target, i as isize);
    }
    alert.layout();
    let window = alert.window();
    SHOWN.with(|s| s.borrow_mut().push(Shown { id, alert, escape, _target: Some(target), key: spec.key, sheet: None }));
    window
}

/// The alert as a window laid out and not shown: for a picture of it.
pub fn prepared(mtm: MainThreadMarker, spec: AlertSpec) -> Retained<NSWindow> {
    build(mtm, spec, |_| {})
}

/// The button of `spec`'s alert that answers Return (`escape` false) or Escape, found by
/// giving the key to the alert as built and not shown: first to the key monitor's rule, as
/// a typed key goes, then to the buttons' own keys. It is how `alert-keys` proves [`keys`]
/// against what AppKit does with it.
pub fn typed(mtm: MainThreadMarker, spec: AlertSpec, escape: bool) -> Option<usize> {
    let key = spec.key;
    let clicked = Rc::new(std::cell::Cell::new(None));
    let window = build(mtm, spec, {
        let clicked = clicked.clone();
        move |i| clicked.set(Some(i))
    });
    let (code, characters) = if escape { (ESCAPE_KEY, "\u{1b}") } else { (36, "\r") };
    let characters = NSString::from_str(characters);
    let none = NSEventModifierFlags::empty();
    let event = NSEvent::keyEventWithType_location_modifierFlags_timestamp_windowNumber_context_characters_charactersIgnoringModifiers_isARepeat_keyCode(
        NSEventType::KeyDown,
        NSPoint::new(0.0, 0.0),
        none,
        0.0,
        window.windowNumber(),
        None,
        &characters,
        &characters,
        false,
        code,
    );
    if let Some(event) = event
        && !escape_answered(&window, code, none)
    {
        window.performKeyEquivalent(&event);
    }
    close(key);
    clicked.get()
}

/// Shows an alert in front of every app; `on_button` gets the index of the button clicked.
fn show(mtm: MainThreadMarker, spec: AlertSpec, on_button: impl Fn(usize) + 'static) {
    let activate = spec.activate;
    let window = build(mtm, spec, on_button);
    window.center();
    if activate {
        bring_to_front(mtm, &window);
    } else {
        window.orderFrontRegardless();
    }
}

fn bring_to_front(mtm: MainThreadMarker, window: &NSWindow) {
    #[allow(deprecated)] // An accessory app is not brought forward by the cooperative call.
    NSApplication::sharedApplication(mtm).activateIgnoringOtherApps(true);
    window.makeKeyAndOrderFront(None);
}

/// Shows `spec` on `window` when it can be a sheet there ([`place`]), else free-standing.
pub fn present(mtm: MainThreadMarker, spec: AlertSpec, window: Option<&NSWindow>, on_button: impl Fn(usize) + 'static) {
    // The alert it replaces goes first: a sheet replaced under its key leaves room for this one.
    close(spec.key);
    let up = window.filter(|window| window.isVisible());
    match (place(window.is_some(), up.is_some(), up.is_some_and(has_sheet)), up) {
        (Place::Sheet, Some(window)) => show_sheet(mtm, spec, window, on_button),
        _ => show(mtm, spec, on_button),
    }
}

/// Whether an alert under `key` would be a sheet on `window` now: it is on screen, and
/// carries no sheet of ours but the one the alert replaces.
pub fn has_room(window: &NSWindow, key: &str) -> bool {
    let other = SHOWN.with(|s| s.borrow().iter().any(|a| a.key != key && a.sheet.as_ref().is_some_and(|sh| std::ptr::eq(&*sh.parent, window))));
    window.isVisible() && !other
}

/// Whether `window` carries a sheet of ours.
fn has_sheet(window: &NSWindow) -> bool {
    SHOWN.with(|s| s.borrow().iter().any(|a| a.sheet.as_ref().is_some_and(|sh| std::ptr::eq(&*sh.parent, window))))
}

/// Shows an alert as a sheet on `parent` (brought to the front first when the spec
/// activates); `on_button` gets the index of the button clicked, or the cancel button's
/// when `parent` closes under it. Callers choose with [`place`]: never on a window that
/// carries another sheet of ours.
fn show_sheet(mtm: MainThreadMarker, spec: AlertSpec, parent: &NSWindow, on_button: impl Fn(usize) + 'static) {
    let (alert, escape, id) = make(mtm, &spec);
    let cancel = spec.cancel;
    let on_button = Rc::new(on_button);
    // The alert stays alive as long as AppKit keeps the handler (until the sheet is gone).
    let kept = alert.clone();
    let handler = RcBlock::new(move |code: NSModalResponse| {
        let _alert = &kept;
        let answer = answer(code, cancel);
        tracing::debug!(id, code, ?answer, "alert: sheet ended");
        // Off the list (a replaced one is already); released on the next turn.
        let ended: Vec<Shown> = SHOWN.with(|s| {
            let mut list = s.borrow_mut();
            let (ended, kept): (Vec<Shown>, Vec<Shown>) = list.drain(..).partition(|a| a.id == id);
            *list = kept;
            ended
        });
        release_next_turn(ended);
        if let Some(i) = answer {
            on_button(i);
        }
    });
    let closing = RcBlock::new(move |_note: NonNull<NSNotification>| {
        let Some((parent, sheet)) = SHOWN.with(|s| {
            s.borrow().iter().find(|a| a.id == id).and_then(|a| Some((a.sheet.as_ref()?.parent.clone(), a.alert.window())))
        }) else {
            return;
        };
        tracing::info!(id, "alert: its window closed; the sheet ends with its cancel answer");
        parent.endSheet_returnCode(&sheet, ENDED_WINDOW_CLOSED);
    });
    // SAFETY: a framework name static; the block runs on the main queue only, where the
    // alert list lives; the object is the live parent window.
    let observer = unsafe {
        NSNotificationCenter::defaultCenter().addObserverForName_object_queue_usingBlock(
            Some(NSWindowWillCloseNotification),
            Some(parent.as_ref()),
            Some(&NSOperationQueue::mainQueue()),
            &closing,
        )
    };
    SHOWN.with(|s| {
        s.borrow_mut().push(Shown { id, alert: alert.clone(), escape, _target: None, key: spec.key, sheet: Some(Sheet { parent: parent.retain(), observer }) })
    });
    if spec.activate {
        bring_to_front(mtm, parent);
    }
    alert.beginSheetModalForWindow_completionHandler(parent, Some(&handler));
}

/// Closes the alert shown under `key`, if any (a sheet ends with no answer).
pub fn close(key: &str) {
    drop_where(|a| a.key == key);
}

fn drop_where(pred: impl Fn(&Shown) -> bool) {
    let gone: Vec<Shown> = SHOWN.with(|s| {
        let mut list = s.borrow_mut();
        let (gone, kept): (Vec<Shown>, Vec<Shown>) = list.drain(..).partition(|a| pred(a));
        *list = kept;
        gone
    });
    if gone.is_empty() {
        return;
    }
    for a in &gone {
        match &a.sheet {
            // Outside the list's borrow: the completion handler may run inside the call.
            Some(sheet) => sheet.parent.endSheet_returnCode(&a.alert.window(), ENDED_REPLACED),
            None => a.alert.window().orderOut(None),
        }
    }
    release_next_turn(gone);
}

/// Releases `gone` on the main queue's next turn, never inside a button's own action.
fn release_next_turn(gone: Vec<Shown>) {
    if gone.is_empty() {
        return;
    }
    CLOSED.with(|c| c.borrow_mut().extend(gone));
    dispatch2::DispatchQueue::main().exec_async(|| {
        let _released = CLOSED.with(|c| std::mem::take(&mut *c.borrow_mut()));
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_alert_from_a_window_on_screen_is_a_sheet_on_it() {
        assert_eq!(place(true, true, false), Place::Sheet);
    }

    #[test]
    fn everything_else_stands_free() {
        assert_eq!(place(false, true, false), Place::Free, "nothing to do with the window that is open");
        assert_eq!(place(false, false, false), Place::Free);
        assert_eq!(place(true, false, false), Place::Free, "the window closed before the answer came");
        assert_eq!(place(true, true, true), Place::Free, "a sheet of ours waits there: never two stacked");
        assert_eq!(place(false, true, true), Place::Free);
    }

    #[test]
    fn an_only_button_answers_return_and_escape() {
        assert_eq!(keys(1, Some(0), None, false, 0), Keys::Both, "OK, named as the cancel answer too");
        assert_eq!(keys(1, None, None, false, 0), Keys::Both);
        assert_eq!(keys(1, None, Some(0), false, 0), Keys::Both);
        assert_eq!(key_equivalent(Keys::Both), Some("\r"), "Return is its key, so it is drawn as the default; Escape set on it would take Return away");
    }

    #[test]
    fn of_several_buttons_the_first_answers_return_and_the_cancel_button_escape() {
        let of = |count, cancel, destructive| (0..count).map(|i| keys(count, cancel, destructive, false, i)).collect::<Vec<_>>();
        assert_eq!(of(3, Some(1), None), [Keys::Return, Keys::Escape, Keys::Neither], "Install, Later, Skip This Version");
        assert_eq!(of(2, Some(1), None), [Keys::Return, Keys::Escape], "Download, Cancel");
        assert_eq!(of(2, None, None), [Keys::Return, Keys::Neither]);
        assert_eq!(of(2, Some(0), None), [Keys::Escape, Keys::Neither], "the first button is the cancel one: nothing is done on Return");
        assert_eq!(keys(2, Some(1), None, false, 2), Keys::Neither, "no such button");
        let choice: Vec<Keys> = (0..3).map(|i| keys(3, Some(2), None, true, i)).collect();
        assert_eq!(choice, [Keys::Neither, Keys::Neither, Keys::Escape], "Dictation, Meetings, Cancel: which is the person's to say");
        assert_eq!(key_equivalent(Keys::Return), Some("\r"));
        assert_eq!(key_equivalent(Keys::Escape), Some("\u{1b}"));
        assert_eq!(key_equivalent(Keys::Neither), None);
    }

    #[test]
    fn a_button_that_takes_something_away_is_never_answered_by_return() {
        let of = |count, cancel, destructive| (0..count).map(|i| keys(count, cancel, destructive, false, i)).collect::<Vec<_>>();
        assert_eq!(of(2, Some(1), Some(0)), [Keys::Neither, Keys::Escape], "Clear, Cancel: the history goes only on a click");
        assert_eq!(of(3, Some(2), Some(1)), [Keys::Return, Keys::Neither, Keys::Escape]);
    }

    #[test]
    fn escape_counts_only_as_typed_plain() {
        let none = NSEventModifierFlags::empty();
        assert!(plain_escape(ESCAPE_KEY, none));
        assert!(plain_escape(ESCAPE_KEY, NSEventModifierFlags::Shift | NSEventModifierFlags::CapsLock));
        assert!(!plain_escape(ESCAPE_KEY, NSEventModifierFlags::Command));
        assert!(!plain_escape(ESCAPE_KEY, NSEventModifierFlags::Option));
        assert!(!plain_escape(ESCAPE_KEY, NSEventModifierFlags::Control));
        assert!(!plain_escape(36, none), "Return");
    }

    #[test]
    fn a_sheet_answers_with_its_button_or_its_cancel_when_the_window_closes() {
        assert_eq!(answer(1000, Some(1)), Some(0), "the first button (Return)");
        assert_eq!(answer(1002, Some(1)), Some(2), "the third");
        assert_eq!(answer(1003, None), Some(3), "a fourth counts on from the third");
        assert_eq!(answer(ENDED_WINDOW_CLOSED, Some(1)), Some(1), "Later, when the window closes");
        assert_eq!(answer(ENDED_WINDOW_CLOSED, None), None, "no cancel button: no answer, never the default");
        assert_eq!(answer(ENDED_REPLACED, Some(0)), None, "replaced under its key: no answer");
        assert_eq!(answer(0, Some(0)), None);
    }
}
