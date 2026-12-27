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
//!
//! The same watch says where the sound goes: with it on speakers a microphone hears the
//! other side of a call, with it on headphones it does not. The system's own output says so
//! for most ([`sound_output`]). A call app may have an output of its own chosen in it, so
//! each holder is asked for the ones its app plays on ([`with_outputs`]).

use std::collections::HashSet;
use std::ffi::c_void;
use std::ptr::NonNull;
use std::sync::Arc;
use std::sync::mpsc::{self, RecvTimeoutError};
use std::time::Duration;

use objc2_core_audio::{
    AudioObjectAddPropertyListener, AudioObjectGetPropertyData, AudioObjectGetPropertyDataSize,
    AudioObjectHasProperty, AudioObjectID, AudioObjectPropertyAddress, AudioObjectPropertyScope,
    AudioObjectPropertySelector, AudioObjectRemovePropertyListener, kAudioDevicePropertyDataSource,
    kAudioDevicePropertyDeviceIsRunningSomewhere, kAudioDevicePropertyDeviceUID, kAudioDevicePropertyTransportType,
    kAudioAggregateDevicePropertyActiveSubDeviceList, kAudioDevicePropertyStreams, kAudioDeviceTransportTypeAggregate,
    kAudioDeviceTransportTypeAutoAggregate, kAudioDeviceTransportTypeBluetooth, kAudioDeviceTransportTypeBluetoothLE,
    kAudioDeviceTransportTypeBuiltIn, kAudioHardwarePropertyDefaultInputDevice, kAudioHardwarePropertyDefaultOutputDevice,
    kAudioProcessPropertyDevices, kAudioHardwarePropertyProcessObjectList, kAudioObjectPropertyElementMain, kAudioObjectPropertyName,
    kAudioObjectPropertyScopeGlobal, kAudioObjectPropertyScopeInput, kAudioObjectPropertyScopeOutput, kAudioObjectSystemObject,
    kAudioProcessPropertyBundleID, kAudioProcessPropertyIsRunningInput, kAudioProcessPropertyIsRunningOutput,
    kAudioProcessPropertyPID,
};
use objc2_core_foundation::{CFRetained, CFString};
use sov_platform::{MicActivity, MicHolder, MicSink, MicSnapshot, PlatformError, Result, SoundOutput, Subscription};

use crate::process;

const SYSTEM: AudioObjectID = kAudioObjectSystemObject as AudioObjectID;
/// After a change the state is read once more this much later: a device can announce that
/// it started a moment before the process behind it says so.
const SETTLE: Duration = Duration::from_millis(150);

/// What the Mac's own jack reports as its source while something is plugged into it.
const HEADPHONE_JACK: u32 = u32::from_be_bytes(*b"hdpn");
/// What the Mac's own loudspeakers report as their source.
const LOUDSPEAKER: u32 = u32::from_be_bytes(*b"ispk");

fn address_in(selector: AudioObjectPropertySelector, scope: AudioObjectPropertyScope) -> AudioObjectPropertyAddress {
    AudioObjectPropertyAddress { mSelector: selector, mScope: scope, mElement: kAudioObjectPropertyElementMain }
}

fn address(selector: AudioObjectPropertySelector) -> AudioObjectPropertyAddress {
    address_in(selector, kAudioObjectPropertyScopeGlobal)
}

/// A property whose value is one plain `T`.
fn read<T: Copy>(object: AudioObjectID, selector: AudioObjectPropertySelector) -> Option<T> {
    read_in(object, selector, kAudioObjectPropertyScopeGlobal)
}

/// The same, for a property that belongs to one side of a device.
fn read_in<T: Copy>(
    object: AudioObjectID,
    selector: AudioObjectPropertySelector,
    scope: AudioObjectPropertyScope,
) -> Option<T> {
    let address = address_in(selector, scope);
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
    read_list_in(object, selector, kAudioObjectPropertyScopeGlobal)
}

/// The same, for a property that belongs to one side of a device or a process.
fn read_list_in(object: AudioObjectID, selector: AudioObjectPropertySelector, scope: AudioObjectPropertyScope) -> Vec<AudioObjectID> {
    let address = address_in(selector, scope);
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

/// Whether the system knows an output as worn on the ears, from how it is connected. Sound
/// over Bluetooth is taken for a headset, which it nearly always is. Nothing else is: the
/// Mac's own jack is as often a pair of loudspeakers as headphones, and a USB headset
/// looks like USB loudspeakers. A person says so for those, and can say otherwise for a
/// Bluetooth loudspeaker. Taken wrongly for headphones, an output lets a meeting be
/// recorded with the others in it, so what is not known counts as speakers.
fn worn(transport: Option<u32>) -> bool {
    matches!(transport, Some(kind) if kind == kAudioDeviceTransportTypeBluetooth || kind == kAudioDeviceTransportTypeBluetoothLE)
}

/// The name the settings keep an output by. The Mac's own jack is kept apart from the
/// device it belongs to: where the jack and the speakers are one device, what a person
/// said of the headphones in the jack must not hold for the speakers once they are out.
fn output_id(uid: String, transport: Option<u32>, source: Option<u32>) -> String {
    if transport == Some(kAudioDeviceTransportTypeBuiltIn) && source == Some(HEADPHONE_JACK) { format!("{uid}#jack") } else { uid }
}

/// Whether an output is the Mac's own loudspeakers: built in, and its source says that it is
/// the loudspeaker. Anything less certain is left for the person to say.
fn own_speakers(transport: Option<u32>, source: Option<u32>) -> bool {
    transport == Some(kAudioDeviceTransportTypeBuiltIn) && source == Some(LOUDSPEAKER)
}

/// Where the system's sound goes right now.
pub fn sound_output() -> Option<SoundOutput> {
    described(read::<AudioObjectID>(SYSTEM, kAudioHardwarePropertyDefaultOutputDevice).filter(|&id| id != 0)?)
}

/// The outputs a process plays on ([`played_on`]). Of a device put together of others they are
/// its parts that play. One that cannot be read may be anything, and counts as speakers.
fn outputs_of(process: AudioObjectID) -> Vec<SoundOutput> {
    let together = |device: AudioObjectID| {
        let transport = read::<u32>(device, kAudioDevicePropertyTransportType);
        transport == Some(kAudioDeviceTransportTypeAggregate) || transport == Some(kAudioDeviceTransportTypeAutoAggregate)
    };
    let plays = |device: &AudioObjectID| !read_list_in(*device, kAudioDevicePropertyStreams, kAudioObjectPropertyScopeOutput).is_empty();
    let used: Vec<Used> = read_list_in(process, kAudioProcessPropertyDevices, kAudioObjectPropertyScopeOutput)
        .into_iter()
        .flat_map(|device| if together(device) { read_list(device, kAudioAggregateDevicePropertyActiveSubDeviceList) } else { vec![device] })
        .filter(plays)
        .map(|device| Used { device, records: !read_list_in(device, kAudioDevicePropertyStreams, kAudioObjectPropertyScopeInput).is_empty() })
        .collect();
    let system = |selector| read::<AudioObjectID>(SYSTEM, selector).filter(|&id| id != 0);
    let unknown = || SoundOutput { id: "unknown".into(), name: "an output that cannot be read".into(), headphones: false, own_speakers: false };
    played_on(&used, system(kAudioHardwarePropertyDefaultInputDevice), system(kAudioHardwarePropertyDefaultOutputDevice))
        .into_iter()
        .map(|device| described(device).unwrap_or_else(unknown))
        .collect()
}

/// A device a process has in use that can play, and whether it can record as well.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Used {
    device: AudioObjectID,
    records: bool,
}

/// Which of the devices a process has in use it plays on. Core Audio names them all and does not
/// say what each is used for: the microphone of a call is among them when it has a socket
/// for headphones, as many on a USB cable do (seen with a loopback device, 2026-12-26; an app
/// that only listens to such a one is not said to play at all, and is not asked). So
/// of several, one that only plays is what is played on, and one that records too is the
/// microphone. Where all of them do both, it is the Mac's own microphone that is left out,
/// unless the Mac plays on it too. What still cannot be told apart is all played on.
fn played_on(used: &[Used], input: Option<AudioObjectID>, output: Option<AudioObjectID>) -> Vec<AudioObjectID> {
    let only_play: Vec<AudioObjectID> = used.iter().filter(|used| !used.records).map(|used| used.device).collect();
    if !only_play.is_empty() {
        return only_play;
    }
    let all: Vec<AudioObjectID> = used.iter().map(|used| used.device).collect();
    let rest: Vec<AudioObjectID> = all.iter().copied().filter(|device| Some(*device) != input || Some(*device) == output).collect();
    if rest.is_empty() { all } else { rest }
}

/// Gives each holder the outputs its app plays on. An app's sound may come from another
/// process than the one that has the microphone, so every process that plays is asked whose
/// it is.
fn with_outputs(mut holders: Vec<MicHolder>) -> Vec<MicHolder> {
    if holders.is_empty() {
        return holders;
    }
    for object in read_list(SYSTEM, kAudioHardwarePropertyProcessObjectList) {
        if read::<u32>(object, kAudioProcessPropertyIsRunningOutput).is_none_or(|on| on == 0) {
            continue;
        }
        let Some(pid) = read::<i32>(object, kAudioProcessPropertyPID) else { continue };
        let playing = process::describe(pid, read_string(object, kAudioProcessPropertyBundleID));
        let same = |holder: &MicHolder| holder.pid == pid || (playing.app_bundle_id.is_some() && holder.app_bundle_id == playing.app_bundle_id);
        if !holders.iter().any(same) {
            continue;
        }
        let outputs = outputs_of(object);
        for holder in holders.iter_mut().filter(|holder| same(holder)) {
            for output in &outputs {
                if !holder.outputs.contains(output) {
                    holder.outputs.push(output.clone());
                }
            }
        }
    }
    // The system lists processes in no order that holds, and a list in another order is no change.
    holders.iter_mut().for_each(|holder| holder.outputs.sort_by(|a, b| a.id.cmp(&b.id)));
    holders
}

/// An output as the rest of the app knows it.
fn described(device: AudioObjectID) -> Option<SoundOutput> {
    let uid = read_string(device, kAudioDevicePropertyDeviceUID)?;
    let transport = read(device, kAudioDevicePropertyTransportType);
    let source = read_in(device, kAudioDevicePropertyDataSource, kAudioObjectPropertyScopeOutput);
    Some(SoundOutput {
        name: read_string(device, kAudioObjectPropertyName).unwrap_or_else(|| uid.clone()),
        headphones: worn(transport),
        own_speakers: own_speakers(transport, source),
        id: output_id(uid, transport, source),
    })
}

/// The processes with sound going out right now, as the audio system says it of each
/// (`kAudioProcessPropertyIsRunningOutput`), and whether the output the system's sound
/// goes to is running at all. A process counts for as long as it keeps a stream open: the
/// audio system does not say whether the stream carries sound or silence. This process
/// and every other process of this program are left out. Needs no permission.
pub fn playing() -> (Vec<MicHolder>, bool) {
    let me = std::process::id() as i32;
    let own = own_program();
    let mut playing: Vec<MicHolder> = read_list(SYSTEM, kAudioHardwarePropertyProcessObjectList)
        .into_iter()
        .filter(|&object| read::<u32>(object, kAudioProcessPropertyIsRunningOutput).is_some_and(|on| on != 0))
        .filter_map(|object| {
            let pid = read::<i32>(object, kAudioProcessPropertyPID)?;
            (pid != me).then(|| process::describe(pid, read_string(object, kAudioProcessPropertyBundleID)))
        })
        .filter(|holder| !is_own(holder, own.as_deref()))
        .collect();
    playing.sort_by_key(|holder| holder.pid);
    let device = read::<AudioObjectID>(SYSTEM, kAudioHardwarePropertyDefaultOutputDevice).filter(|&id| id != 0);
    let running = device.and_then(|device| read::<u32>(device, kAudioDevicePropertyDeviceIsRunningSomewhere)).is_some_and(|on| on != 0);
    (playing, running)
}

fn snapshot() -> MicSnapshot {
    MicSnapshot { holders: with_outputs(holders()), output: sound_output() }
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
        self.listen_in(object, selector, kAudioObjectPropertyScopeGlobal)
    }

    fn listen_in(
        self,
        object: AudioObjectID,
        selector: AudioObjectPropertySelector,
        scope: AudioObjectPropertyScope,
    ) -> bool {
        let address = address_in(selector, scope);
        // SAFETY: the address outlives the call; the listener and its client data stay valid
        // for the life of the process.
        unsafe { AudioObjectAddPropertyListener(object, NonNull::from(&address), Some(changed), self.0) == 0 }
    }

    fn unlisten(self, object: AudioObjectID, selector: AudioObjectPropertySelector) {
        self.unlisten_in(object, selector, kAudioObjectPropertyScopeGlobal);
    }

    fn unlisten_in(self, object: AudioObjectID, selector: AudioObjectPropertySelector, scope: AudioObjectPropertyScope) {
        let address = address_in(selector, scope);
        // SAFETY: as for `listen_in`. Fails harmlessly for an object that is gone.
        unsafe { AudioObjectRemovePropertyListener(object, NonNull::from(&address), Some(changed), self.0) };
    }
}

/// The listeners in place: one on every process object, one on the default input device,
/// one on the default output device.
#[derive(Default)]
struct Listeners {
    processes: HashSet<AudioObjectID>,
    device: Option<AudioObjectID>,
    /// For what is plugged into it: on a Mac whose jack shares a device with its speakers,
    /// headphones going in or out changes the device's source and not the device.
    output: Option<AudioObjectID>,
    /// While someone has the microphone: the processes asked to say when they begin to play,
    /// stop, or play somewhere else. A call taken off headphones inside the call app moves
    /// nothing else.
    playing: HashSet<AudioObjectID>,
}

/// What a process says of its sound, each with the side of it that is asked.
const PLAYING: [(AudioObjectPropertySelector, AudioObjectPropertyScope); 2] =
    [(kAudioProcessPropertyIsRunningOutput, kAudioObjectPropertyScopeGlobal), (kAudioProcessPropertyDevices, kAudioObjectPropertyScopeOutput)];

impl Listeners {
    /// Listens to what the processes play on while someone has the microphone, and to none of
    /// them else: every sound the Mac makes would wake the watch through the day.
    fn sync_playing(&mut self, client: Client, held: bool) {
        let now: HashSet<AudioObjectID> = if held { read_list(SYSTEM, kAudioHardwarePropertyProcessObjectList).into_iter().collect() } else { HashSet::new() };
        for object in self.playing.difference(&now) {
            PLAYING.iter().for_each(|(selector, scope)| client.unlisten_in(*object, *selector, *scope));
        }
        for object in now.difference(&self.playing) {
            PLAYING.iter().for_each(|(selector, scope)| {
                client.listen_in(*object, *selector, *scope);
            });
        }
        self.playing = now;
    }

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

        let output = read::<AudioObjectID>(SYSTEM, kAudioHardwarePropertyDefaultOutputDevice).filter(|&id| id != 0);
        if output != self.output {
            if let Some(old) = self.output.take() {
                client.unlisten_in(old, kAudioDevicePropertyDataSource, kAudioObjectPropertyScopeOutput);
            }
            self.output = output.filter(|&new| {
                client.listen_in(new, kAudioDevicePropertyDataSource, kAudioObjectPropertyScopeOutput)
            });
        }
    }

    fn clear(&mut self, client: Client) {
        self.sync_playing(client, false);
        for object in self.processes.drain() {
            client.unlisten(object, kAudioProcessPropertyIsRunningInput);
        }
        if let Some(device) = self.device.take() {
            client.unlisten(device, kAudioDevicePropertyDeviceIsRunningSomewhere);
        }
        if let Some(output) = self.output.take() {
            client.unlisten_in(output, kAudioDevicePropertyDataSource, kAudioObjectPropertyScopeOutput);
        }
    }
}

impl MicActivity for MacMicActivity {
    fn snapshot(&self) -> Result<MicSnapshot> {
        Ok(snapshot())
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
        client.listen(SYSTEM, kAudioHardwarePropertyDefaultOutputDevice);

        let thread = std::thread::Builder::new()
            .name("mic-watch".into())
            .spawn(move || {
                let mut listeners = Listeners::default();
                listeners.sync(client);
                let mut last = snapshot();
                listeners.sync_playing(client, !last.holders.is_empty());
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
                    let now = snapshot();
                    listeners.sync_playing(client, !now.holders.is_empty());
                    if now != last {
                        last = now.clone();
                        sink(now);
                    }
                }
                listeners.clear(client);
                client.unlisten(SYSTEM, kAudioHardwarePropertyProcessObjectList);
                client.unlisten(SYSTEM, kAudioHardwarePropertyDefaultInputDevice);
                client.unlisten(SYSTEM, kAudioHardwarePropertyDefaultOutputDevice);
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
            outputs: Vec::new(),
        };
        assert!(is_own(&holder(Some("school-of-voice")), Some("school-of-voice")));
        assert!(!is_own(&holder(Some("sox")), Some("school-of-voice")));
        assert!(!is_own(&holder(None), Some("school-of-voice")));
        assert!(!is_own(&holder(None), None), "an unnamed holder is never taken for ours");
    }

    #[test]
    fn a_call_plays_on_what_only_plays_and_not_on_the_socket_of_its_microphone() {
        const AIRPODS: Used = Used { device: 1, records: true };
        const DISPLAY: Used = Used { device: 2, records: false };
        const MIC_WITH_SOCKET: Used = Used { device: 3, records: true };
        let on = |used: &[Used], input, output| played_on(used, input, output);
        // The call case: into the headset's microphone and out of the display's loudspeakers.
        assert_eq!(on(&[AIRPODS, DISPLAY], Some(1), Some(1)), [2]);
        // Into a USB microphone and out of the headset, both of which do both.
        assert_eq!(on(&[AIRPODS, MIC_WITH_SOCKET], Some(3), Some(1)), [1]);
        // One device for both, a headset or a speakerphone, is what is played on.
        for output in [Some(1), Some(2), None] {
            assert_eq!(on(&[AIRPODS], Some(1), output), [1]);
        }
        // Not to be told apart: all of them are asked, and one that is on speakers is enough.
        assert_eq!(on(&[AIRPODS, MIC_WITH_SOCKET], Some(9), Some(1)), [1, 3]);
        assert!(on(&[], Some(1), Some(1)).is_empty());
    }

    #[test]
    fn only_bluetooth_is_known_as_worn_on_the_ears() {
        assert!(worn(Some(kAudioDeviceTransportTypeBluetooth)));
        assert!(worn(Some(kAudioDeviceTransportTypeBluetoothLE)));
        // The call case: an output taken wrongly for headphones lets a meeting be recorded
        // with the others in it. The Mac's own jack may have loudspeakers on it, and a USB
        // headset and a display's loudspeakers look the same: not known, so not worn.
        assert!(!worn(Some(kAudioDeviceTransportTypeBuiltIn)));
        assert!(!worn(Some(u32::from_be_bytes(*b"usb "))));
        assert!(!worn(Some(u32::from_be_bytes(*b"hdmi"))));
        assert!(!worn(None));
    }

    #[test]
    fn what_is_said_of_the_jack_is_not_said_of_the_speakers_of_the_same_device() {
        let (built_in, speakers) = (Some(kAudioDeviceTransportTypeBuiltIn), Some(LOUDSPEAKER));
        assert_eq!(output_id("BuiltIn".into(), built_in, Some(HEADPHONE_JACK)), "BuiltIn#jack");
        assert_eq!(output_id("BuiltIn".into(), built_in, speakers), "BuiltIn");
        assert_eq!(output_id("BuiltIn".into(), built_in, None), "BuiltIn");
        // Another device keeps its name whatever its source is called.
        assert_eq!(output_id("Headset".into(), Some(u32::from_be_bytes(*b"usb ")), Some(HEADPHONE_JACK)), "Headset");
    }

    #[test]
    fn only_the_macs_own_loudspeakers_are_known_as_that() {
        let built_in = Some(kAudioDeviceTransportTypeBuiltIn);
        assert!(own_speakers(built_in, Some(LOUDSPEAKER)));
        // The jack, a source that is not said, and a loudspeaker of another make are the
        // person's to name.
        assert!(!own_speakers(built_in, Some(HEADPHONE_JACK)) && !own_speakers(built_in, None));
        assert!(!own_speakers(Some(u32::from_be_bytes(*b"usb ")), Some(LOUDSPEAKER)));
    }

    // These read the real audio system (no microphone is opened, no permission is needed).

    #[test]
    fn the_sound_output_has_an_id_and_a_name_when_there_is_one() {
        if let Some(output) = sound_output() {
            assert!(!output.id.is_empty() && !output.name.is_empty());
        }
    }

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
