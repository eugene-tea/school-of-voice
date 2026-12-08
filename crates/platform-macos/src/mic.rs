//! Who has the microphone open, from Core Audio's process objects (macOS 14.2 and later).
//!
//! The audio system keeps an object for every process attached to it, and each says whether
//! that process is recording (`kAudioProcessPropertyIsRunningInput`). That is the question
//! to ask. The device's own "is running somewhere" flag cannot answer it: it stays on for as
//! long as we record alongside a dictation tool, and so never shows the tool letting go.
//!
//! Watching costs nothing while nothing changes: Core Audio calls a listener when a process
//! starts or stops recording, when a process attaches or goes away, and when the input
//! device starts or changes. The listener only wakes a thread, which reads the new state.
//! Reading these properties needs no microphone permission.

use std::collections::HashSet;
use std::ffi::c_void;
use std::ptr::NonNull;
use std::sync::Arc;
use std::sync::mpsc::{self, RecvTimeoutError};
use std::time::Duration;

use objc2_core_audio::{
    AudioObjectAddPropertyListener, AudioObjectGetPropertyData, AudioObjectGetPropertyDataSize,
    AudioObjectHasProperty, AudioObjectID, AudioObjectPropertyAddress, AudioObjectPropertySelector,
    AudioObjectRemovePropertyListener, kAudioDevicePropertyDeviceIsRunningSomewhere,
    kAudioHardwarePropertyDefaultInputDevice, kAudioHardwarePropertyProcessObjectList,
    kAudioObjectPropertyElementMain, kAudioObjectPropertyScopeGlobal, kAudioObjectSystemObject,
    kAudioProcessPropertyBundleID, kAudioProcessPropertyIsRunningInput, kAudioProcessPropertyPID,
};
use objc2_core_foundation::{CFRetained, CFString};
use sov_platform::{MicActivity, MicHolder, MicSink, MicSnapshot, PlatformError, Result, Subscription};

use crate::process;

const SYSTEM: AudioObjectID = kAudioObjectSystemObject as AudioObjectID;
/// After a change the state is read once more this much later: a device can announce that
/// it started a moment before the process behind it says so.
const SETTLE: Duration = Duration::from_millis(150);

fn address(selector: AudioObjectPropertySelector) -> AudioObjectPropertyAddress {
    AudioObjectPropertyAddress {
        mSelector: selector,
        mScope: kAudioObjectPropertyScopeGlobal,
        mElement: kAudioObjectPropertyElementMain,
    }
}

/// A property whose value is one plain `T`.
fn read<T: Copy>(object: AudioObjectID, selector: AudioObjectPropertySelector) -> Option<T> {
    let address = address(selector);
    let mut value = std::mem::MaybeUninit::<T>::zeroed();
    let mut size = size_of::<T>() as u32;
    // SAFETY: the address and size outlive the call; `value` has room for the `size` bytes
    // announced, and Core Audio writes at most that many.
    let status = unsafe {
        AudioObjectGetPropertyData(
            object,
            NonNull::from(&address),
            0,
            std::ptr::null(),
            NonNull::from(&mut size),
            NonNull::from(&mut value).cast(),
        )
    };
    // SAFETY: on success exactly a `T` was written; every `T` used here is valid for any
    // bit pattern (integers and a nullable pointer).
    (status == 0 && size as usize == size_of::<T>()).then(|| unsafe { value.assume_init() })
}

/// A property whose value is a list of object IDs.
fn read_list(object: AudioObjectID, selector: AudioObjectPropertySelector) -> Vec<AudioObjectID> {
    let address = address(selector);
    let mut size = 0u32;
    // SAFETY: the address and `size` outlive the call.
    let status = unsafe {
        AudioObjectGetPropertyDataSize(object, NonNull::from(&address), 0, std::ptr::null(), NonNull::from(&mut size))
    };
    if status != 0 || size == 0 {
        return Vec::new();
    }
    let mut list = vec![0 as AudioObjectID; size as usize / size_of::<AudioObjectID>()];
    let Some(buffer) = NonNull::new(list.as_mut_ptr()) else { return Vec::new() };
    // SAFETY: `list` has room for the `size` bytes announced; the size that comes back says
    // how many were written (the list can shrink between the two calls).
    let status = unsafe {
        AudioObjectGetPropertyData(
            object,
            NonNull::from(&address),
            0,
            std::ptr::null(),
            NonNull::from(&mut size),
            buffer.cast(),
        )
    };
    if status != 0 {
        return Vec::new();
    }
    list.truncate(size as usize / size_of::<AudioObjectID>());
    list
}

/// A property whose value is a string.
fn read_string(object: AudioObjectID, selector: AudioObjectPropertySelector) -> Option<String> {
    let raw = NonNull::new(read::<*mut CFString>(object, selector)?)?;
    // SAFETY: Core Audio hands the string over with a reference the caller owns (the "Get"
    // of a CFString property follows the copy rule), released when `string` drops.
    let string = unsafe { CFRetained::from_raw(raw) };
    Some(string.to_string())
}

/// The file name of this program, for telling its own processes among the holders.
fn own_program() -> Option<String> {
    let path = std::env::current_exe().ok()?;
    Some(path.file_name()?.to_string_lossy().into_owned())
}

/// Whether a holder is this program in another process: a subcommand run in a terminal, or
/// a second copy. Its recording is never dictation, whatever app the terminal is.
fn is_own(holder: &MicHolder, own_program: Option<&str>) -> bool {
    own_program.is_some() && holder.executable.as_deref() == own_program
}

/// The processes recording right now, in a stable order. This process and every other
/// process of this program are left out.
fn holders() -> Vec<MicHolder> {
    let me = std::process::id() as i32;
    let own = own_program();
    let mut holders: Vec<MicHolder> = read_list(SYSTEM, kAudioHardwarePropertyProcessObjectList)
        .into_iter()
        .filter(|&object| read::<u32>(object, kAudioProcessPropertyIsRunningInput).is_some_and(|on| on != 0))
        .filter_map(|object| {
            let pid = read::<i32>(object, kAudioProcessPropertyPID)?;
            (pid != me).then(|| process::describe(pid, read_string(object, kAudioProcessPropertyBundleID)))
        })
        .filter(|holder| !is_own(holder, own.as_deref()))
        .collect();
    holders.sort_by_key(|holder| holder.pid);
    holders
}

#[derive(Debug, Clone, Copy)]
pub struct MacMicActivity(());

impl MacMicActivity {
    pub fn new() -> Result<Self> {
        let address = address(kAudioHardwarePropertyProcessObjectList);
        // SAFETY: the address outlives the call.
        if unsafe { AudioObjectHasProperty(SYSTEM, NonNull::from(&address)) } {
            Ok(Self(()))
        } else {
            Err(PlatformError::Unsupported("the list of processes using the microphone (macOS 14.2 or later)"))
        }
    }
}

enum Wake {
    Changed,
    Stop,
}

/// What the listener is handed: the way to wake the watching thread.
struct Bell(mpsc::Sender<Wake>);

/// The listener. Runs on a Core Audio thread, so it does nothing but ring.
unsafe extern "C-unwind" fn changed(
    _object: AudioObjectID,
    _count: u32,
    _addresses: NonNull<AudioObjectPropertyAddress>,
    client: *mut c_void,
) -> i32 {
    // SAFETY: `client` is the `Bell` given at registration, which is never freed.
    let bell = unsafe { &*client.cast::<Bell>() };
    let _ = bell.0.send(Wake::Changed);
    0
}

/// The `Bell` as Core Audio wants it. Sent to the watching thread, which only passes it on.
#[derive(Clone, Copy)]
struct Client(*mut c_void);
// SAFETY: the pointer is to a `Bell`, which is `Sync`, and is never freed.
unsafe impl Send for Client {}

impl Client {
    fn listen(self, object: AudioObjectID, selector: AudioObjectPropertySelector) -> bool {
        let address = address(selector);
        // SAFETY: the address outlives the call; the listener and its client data stay valid
        // for the life of the process.
        unsafe { AudioObjectAddPropertyListener(object, NonNull::from(&address), Some(changed), self.0) == 0 }
    }

    fn unlisten(self, object: AudioObjectID, selector: AudioObjectPropertySelector) {
        let address = address(selector);
        // SAFETY: as for `listen`. Fails harmlessly for an object that is gone.
        unsafe { AudioObjectRemovePropertyListener(object, NonNull::from(&address), Some(changed), self.0) };
    }
}

/// The listeners in place: one on every process object, one on the default input device.
#[derive(Default)]
struct Listeners {
    processes: HashSet<AudioObjectID>,
    device: Option<AudioObjectID>,
}

impl Listeners {
    /// Brings the listeners in line with the processes and the input device there are now.
    fn sync(&mut self, client: Client) {
        let now: HashSet<AudioObjectID> =
            read_list(SYSTEM, kAudioHardwarePropertyProcessObjectList).into_iter().collect();
        // A process object that went away took its listener with it.
        self.processes.retain(|object| now.contains(object));
        for object in now {
            if !self.processes.contains(&object) && client.listen(object, kAudioProcessPropertyIsRunningInput) {
                self.processes.insert(object);
            }
        }

        let device = read::<AudioObjectID>(SYSTEM, kAudioHardwarePropertyDefaultInputDevice).filter(|&id| id != 0);
        if device != self.device {
            if let Some(old) = self.device.take() {
                client.unlisten(old, kAudioDevicePropertyDeviceIsRunningSomewhere);
            }
            self.device = device.filter(|&new| client.listen(new, kAudioDevicePropertyDeviceIsRunningSomewhere));
        }
    }

    fn clear(&mut self, client: Client) {
        for object in self.processes.drain() {
            client.unlisten(object, kAudioProcessPropertyIsRunningInput);
        }
        if let Some(device) = self.device.take() {
            client.unlisten(device, kAudioDevicePropertyDeviceIsRunningSomewhere);
        }
    }
}

impl MicActivity for MacMicActivity {
    fn snapshot(&self) -> Result<MicSnapshot> {
        Ok(MicSnapshot { holders: holders() })
    }

    fn subscribe(&self, sink: MicSink) -> Result<Subscription> {
        let (tx, rx) = mpsc::channel();
        // Leaked on purpose, once per subscription (the app makes one): Core Audio does not
        // promise that a listener being removed is not still running on its thread, so the
        // data it reads is never freed.
        let client = Client(Arc::into_raw(Arc::new(Bell(tx.clone()))).cast_mut().cast());

        if !client.listen(SYSTEM, kAudioHardwarePropertyProcessObjectList) {
            return Err(PlatformError::Audio("Core Audio refused the listener for its process list".into()));
        }
        client.listen(SYSTEM, kAudioHardwarePropertyDefaultInputDevice);

        let thread = std::thread::Builder::new()
            .name("mic-watch".into())
            .spawn(move || {
                let mut listeners = Listeners::default();
                listeners.sync(client);
                let mut last = MicSnapshot { holders: holders() };
                let mut settled = true;
                loop {
                    let wake = if settled {
                        rx.recv().map_err(|_| RecvTimeoutError::Disconnected)
                    } else {
                        rx.recv_timeout(SETTLE)
                    };
                    match wake {
                        Ok(Wake::Changed) => settled = false,
                        Err(RecvTimeoutError::Timeout) => settled = true,
                        Ok(Wake::Stop) | Err(RecvTimeoutError::Disconnected) => break,
                    }
                    listeners.sync(client);
                    let now = MicSnapshot { holders: holders() };
                    if now != last {
                        last = now.clone();
                        sink(now);
                    }
                }
                listeners.clear(client);
                client.unlisten(SYSTEM, kAudioHardwarePropertyProcessObjectList);
                client.unlisten(SYSTEM, kAudioHardwarePropertyDefaultInputDevice);
            })
            .map_err(|err| PlatformError::Other(format!("mic-watch thread: {err}")))?;

        Ok(Subscription::new(move || {
            let _ = tx.send(Wake::Stop);
            let _ = thread.join();
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn this_program_in_another_process_is_not_a_holder() {
        let holder = |executable: Option<&str>| MicHolder {
            pid: 1,
            app_bundle_id: Some("com.apple.Terminal".into()),
            process_bundle_id: None,
            executable: executable.map(str::to_owned),
        };
        assert!(is_own(&holder(Some("school-of-voice")), Some("school-of-voice")));
        assert!(!is_own(&holder(Some("sox")), Some("school-of-voice")));
        assert!(!is_own(&holder(None), Some("school-of-voice")));
        assert!(!is_own(&holder(None), None), "an unnamed holder is never taken for ours");
    }

    // These read the real audio system (no microphone is opened, no permission is needed).

    #[test]
    fn the_process_list_is_there_and_this_process_is_never_a_holder() {
        let mic = MacMicActivity::new().expect("macOS 14.2 or later");
        let me = std::process::id() as i32;
        let snapshot = mic.snapshot().unwrap();
        assert!(snapshot.holders.iter().all(|holder| holder.pid != me));
        assert!(snapshot.holders.windows(2).all(|pair| pair[0].pid <= pair[1].pid));
    }

    #[test]
    fn a_subscription_starts_and_ends_without_a_change() {
        let mic = MacMicActivity::new().expect("macOS 14.2 or later");
        let subscription = mic.subscribe(Box::new(|_| {})).unwrap();
        drop(subscription);
    }
}
