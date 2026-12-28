//! The volume of the current output device, and of each app that plays sound.
//! Windows tells us about changes, so nothing is polled.

use std::collections::HashMap;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::thread;
use std::time::Duration;

use bar_core::apps::is_program_of;
use bar_core::pill::{SoundRequest, Volume};
use bar_core::quick::{AppSound, Fact};
use bar_core::state::Event;
use windows::Win32::Devices::FunctionDiscovery::PKEY_Device_FriendlyName;
use windows::Win32::Foundation::PROPERTYKEY;
use windows::Win32::Media::Audio::Endpoints::{
    IAudioEndpointVolume, IAudioEndpointVolumeCallback, IAudioEndpointVolumeCallback_Impl,
};
use windows::Win32::Media::Audio::{
    AUDIO_VOLUME_NOTIFICATION_DATA, AudioSessionDisconnectReason, AudioSessionState,
    AudioSessionStateExpired, DEVICE_STATE, EDataFlow, ERole, IAudioSessionControl,
    IAudioSessionControl2, IAudioSessionEvents, IAudioSessionEvents_Impl, IAudioSessionManager2,
    IAudioSessionNotification, IAudioSessionNotification_Impl, IMMDeviceEnumerator,
    IMMNotificationClient, IMMNotificationClient_Impl, ISimpleAudioVolume, MMDeviceEnumerator,
    PlaySoundW, SND_ALIAS, SND_ASYNC, eConsole, eRender,
};
use windows::Win32::System::Com::StructuredStorage::PropVariantToStringAlloc;
use windows::Win32::System::Com::{CLSCTX_ALL, CoCreateInstance, STGM_READ};
use windows::core::{BOOL, GUID, Interface, PCWSTR, Ref, implement, w};

use crate::com::Com;
use crate::window::Notifier;
use crate::{log, open_windows, work};

/// Marks the changes that we made ourselves. The bar knows about them already.
const OURS: GUID = GUID::from_u128(0x5a1b_7c1e_93d4_4f0e_9d53_7c1f_6b0a_2e48);

enum Note {
    Ask(SoundRequest),
    /// The user chose another output device.
    Device,
    /// An app began or stopped to play, or its volume changed.
    Apps,
}

pub struct Audio(Sender<Note>);

impl Audio {
    pub fn start(notifier: Notifier) -> Self {
        let (sender, notes) = channel();
        let own = sender.clone();
        thread::spawn(move || {
            if let Err(why) = run(&notes, own, &notifier) {
                log::write(&format!("sound: {why}"));
            }
        });
        Self(sender)
    }

    pub fn ask(&self, request: SoundRequest) {
        let _ = self.0.send(Note::Ask(request));
    }
}

#[implement(IAudioEndpointVolumeCallback)]
struct OnVolume(Notifier);

impl IAudioEndpointVolumeCallback_Impl for OnVolume_Impl {
    fn OnNotify(&self, data: *mut AUDIO_VOLUME_NOTIFICATION_DATA) -> windows::core::Result<()> {
        // SAFETY: Windows passes a valid structure that lives through the call.
        if let Some(data) = unsafe { data.as_ref() }
            && data.guidEventContext != OURS
        {
            let volume = Volume { level: data.fMasterVolume, muted: data.bMuted.as_bool() };
            self.0.send(Event::Volume { volume, flash: true });
        }
        Ok(())
    }
}

#[implement(IMMNotificationClient)]
struct OnDevice(Sender<Note>);

impl IMMNotificationClient_Impl for OnDevice_Impl {
    fn OnDefaultDeviceChanged(
        &self,
        flow: EDataFlow,
        role: ERole,
        _: &PCWSTR,
    ) -> windows::core::Result<()> {
        if flow == eRender && role == eConsole {
            let _ = self.0.send(Note::Device);
        }
        Ok(())
    }
    fn OnDeviceStateChanged(&self, _: &PCWSTR, _: DEVICE_STATE) -> windows::core::Result<()> {
        Ok(())
    }
    fn OnDeviceAdded(&self, _: &PCWSTR) -> windows::core::Result<()> {
        Ok(())
    }
    fn OnDeviceRemoved(&self, _: &PCWSTR) -> windows::core::Result<()> {
        Ok(())
    }
    fn OnPropertyValueChanged(&self, _: &PCWSTR, _: &PROPERTYKEY) -> windows::core::Result<()> {
        Ok(())
    }
}

#[implement(IAudioSessionNotification)]
struct OnNewApp(Sender<Note>);

impl IAudioSessionNotification_Impl for OnNewApp_Impl {
    fn OnSessionCreated(&self, _: Ref<IAudioSessionControl>) -> windows::core::Result<()> {
        let _ = self.0.send(Note::Apps);
        Ok(())
    }
}

#[implement(IAudioSessionEvents)]
struct OnApp(Sender<Note>);

impl IAudioSessionEvents_Impl for OnApp_Impl {
    fn OnDisplayNameChanged(&self, _: &PCWSTR, _: *const GUID) -> windows::core::Result<()> {
        Ok(())
    }
    fn OnIconPathChanged(&self, _: &PCWSTR, _: *const GUID) -> windows::core::Result<()> {
        Ok(())
    }
    fn OnSimpleVolumeChanged(
        &self,
        _: f32,
        _: BOOL,
        context: *const GUID,
    ) -> windows::core::Result<()> {
        // SAFETY: Windows passes a valid id or nothing.
        if unsafe { context.as_ref() } != Some(&OURS) {
            let _ = self.0.send(Note::Apps);
        }
        Ok(())
    }
    fn OnChannelVolumeChanged(
        &self,
        _: u32,
        _: *const f32,
        _: u32,
        _: *const GUID,
    ) -> windows::core::Result<()> {
        Ok(())
    }
    fn OnGroupingParamChanged(&self, _: *const GUID, _: *const GUID) -> windows::core::Result<()> {
        Ok(())
    }
    fn OnStateChanged(&self, _: AudioSessionState) -> windows::core::Result<()> {
        let _ = self.0.send(Note::Apps);
        Ok(())
    }
    fn OnSessionDisconnected(&self, _: AudioSessionDisconnectReason) -> windows::core::Result<()> {
        let _ = self.0.send(Note::Apps);
        Ok(())
    }
}

/// The apps that play sound, while quick settings are open.
struct Apps {
    manager: IAudioSessionManager2,
    new_app: IAudioSessionNotification,
    events: IAudioSessionEvents,
    output: Option<String>,
    sessions: Vec<Session>,
    /// Reading the name of a program from its file takes a while.
    names: HashMap<String, String>,
}

struct Session {
    control: IAudioSessionControl2,
    volume: ISimpleAudioVolume,
    /// The path of the program, empty for the sounds of Windows.
    exe: String,
}

impl Apps {
    fn watch(devices: &IMMDeviceEnumerator, own: &Sender<Note>) -> windows::core::Result<Self> {
        // SAFETY: COM runs on this thread, and all objects are alive. The name
        // of the device is freed by `take`.
        unsafe {
            let device = devices.GetDefaultAudioEndpoint(eRender, eConsole)?;
            let manager: IAudioSessionManager2 = device.Activate(CLSCTX_ALL, None)?;
            let name = device
                .OpenPropertyStore(STGM_READ)?
                .GetValue(&PKEY_Device_FriendlyName)
                .and_then(|value| PropVariantToStringAlloc(&value));
            let new_app: IAudioSessionNotification = OnNewApp(own.clone()).into();
            manager.RegisterSessionNotification(&new_app)?;
            Ok(Self {
                manager,
                new_app,
                events: OnApp(own.clone()).into(),
                output: name.ok().and_then(|n| work::take(n)),
                sessions: vec![],
                names: HashMap::new(),
            })
        }
    }

    fn forget_sessions(&mut self) {
        for session in self.sessions.drain(..) {
            // SAFETY: the same object that was registered for this session.
            let _ = unsafe { session.control.UnregisterAudioSessionNotification(&self.events) };
        }
    }

    fn read(&mut self) -> windows::core::Result<()> {
        self.forget_sessions();
        // SAFETY: all objects are alive, and the numbers are below the count.
        unsafe {
            let list = self.manager.GetSessionEnumerator()?;
            for index in 0..list.GetCount()? {
                let control: IAudioSessionControl2 = list.GetSession(index)?.cast()?;
                if control.GetState()? == AudioSessionStateExpired {
                    continue;
                }
                let of_windows =
                    control.IsSystemSoundsSession() == windows::Win32::Foundation::S_OK;
                let exe = match of_windows {
                    true => String::new(),
                    false => open_windows::program(control.GetProcessId()?).0,
                };
                if exe.is_empty() && !of_windows {
                    continue;
                }
                let volume = control.cast()?;
                control.RegisterAudioSessionNotification(&self.events)?;
                self.sessions.push(Session { control, volume, exe });
            }
        }
        Ok(())
    }

    /// One line for each program, sorted by name. Windows itself comes last.
    fn fact(&mut self) -> Fact {
        let mut apps: Vec<AppSound> = Vec::new();
        for session in &self.sessions {
            if apps.iter().any(|a| a.exe == session.exe) {
                continue;
            }
            // SAFETY: the session is alive, or answers with an error.
            let volume = unsafe {
                let (level, muted) = (session.volume.GetMasterVolume(), session.volume.GetMute());
                let (Ok(level), Ok(muted)) = (level, muted) else { continue };
                Volume { level, muted: muted.as_bool() }
            };
            let exe = session.exe.clone();
            let name = self.names.entry(exe.clone()).or_insert_with(|| name_of(&exe)).clone();
            apps.push(AppSound { exe, name, volume });
        }
        apps.sort_by_key(|a| (a.exe.is_empty(), a.name.to_lowercase()));
        Fact::Sounds { output: self.output.clone(), apps }
    }

    /// Makes an app louder or quieter. `None` if it has no sound.
    fn turn(&self, programs: &[String], by: f32) -> Option<Volume> {
        let of_app = |s: &&Session| programs.iter().any(|exe| is_program_of(exe, &s.exe));
        let sessions: Vec<_> = self.sessions.iter().filter(of_app).collect();
        // SAFETY: the sessions are alive, or answer with an error. The context is
        // a constant, and Windows copies it.
        unsafe {
            let first = &sessions.first()?.volume;
            let muted = first.GetMute().ok()?.as_bool();
            let old = if muted { 0.0 } else { first.GetMasterVolume().ok()? };
            let level = ((old + by) * 100.0).round().clamp(0.0, 100.0) / 100.0;
            for Session { volume, .. } in sessions {
                volume.SetMasterVolume(level, &OURS).ok()?;
                volume.SetMute(false, &OURS).ok()?;
            }
            Some(Volume { level, muted: false })
        }
    }

    fn change(
        &self,
        exe: &str,
        change: impl Fn(&ISimpleAudioVolume) -> windows::core::Result<()>,
    ) -> windows::core::Result<()> {
        self.sessions.iter().filter(|s| s.exe == exe).try_for_each(|s| change(&s.volume))
    }
}

impl Drop for Apps {
    fn drop(&mut self) {
        self.forget_sessions();
        // SAFETY: the same object that was registered.
        let _ = unsafe { self.manager.UnregisterSessionNotification(&self.new_app) };
    }
}

fn name_of(exe: &str) -> String {
    if exe.is_empty() {
        return "Windows sounds".into();
    }
    work::description(exe).unwrap_or_else(|| {
        let name = std::path::Path::new(exe).file_stem().unwrap_or_default();
        name.to_string_lossy().into_owned()
    })
}

/// The output devices, and the object that Windows calls when one changes.
struct Devices {
    list: IMMDeviceEnumerator,
    /// Unlike the other three listeners here, Windows doesn't count a reference
    /// to this one. It has to stay until it is unregistered.
    listener: IMMNotificationClient,
}

impl Devices {
    fn open(own: Sender<Note>) -> windows::core::Result<Self> {
        let listener: IMMNotificationClient = OnDevice(own).into();
        // SAFETY: COM runs on this thread. `Self` keeps the listener alive, and
        // `drop` unregisters it before it lets go of it.
        unsafe {
            let list: IMMDeviceEnumerator =
                CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
            list.RegisterEndpointNotificationCallback(&listener)?;
            Ok(Self { list, listener })
        }
    }
}

impl Drop for Devices {
    fn drop(&mut self) {
        // SAFETY: the same object that was registered.
        if let Err(e) = unsafe { self.list.UnregisterEndpointNotificationCallback(&self.listener) }
        {
            // Windows may still call it, so its memory must never be used again.
            std::mem::forget(self.listener.clone());
            log::write(&format!("sound devices: {e}"));
        }
    }
}

/// The thread lives as long as the process.
fn run(notes: &Receiver<Note>, own: Sender<Note>, notifier: &Notifier) -> crate::Result<()> {
    let _com = Com::start_free()?;
    let devices = Devices::open(own.clone()).map_err(|e| e.to_string())?;
    let callback: IAudioEndpointVolumeCallback = OnVolume(notifier.clone()).into();
    let mut current = attach(&devices.list, &callback, notifier);
    let mut apps: Option<Apps> = None;
    let show = |apps: &mut Option<Apps>| {
        if let Some(apps) = apps {
            if let Err(e) = apps.read() {
                log::write(&format!("apps with sound: {e}"));
            }
            notifier.send(Event::Fact(apps.fact()));
        }
    };
    let watch = || {
        Apps::watch(&devices.list, &own)
            .map_err(|e| log::write(&format!("apps with sound: {e}")))
            .ok()
    };
    while let Ok(note) = notes.recv() {
        // SAFETY: plain calls on objects that are alive. The context is a
        // constant, and Windows copies it.
        let done = unsafe {
            match (note, &current) {
                (Note::Ask(SoundRequest::WatchApps(on)), _) => {
                    apps = on.then(watch).flatten();
                    show(&mut apps);
                    Ok(())
                }
                (Note::Ask(SoundRequest::AppVolume(exe, level)), _) => {
                    apps.as_ref().map_or(Ok(()), |apps| {
                        apps.change(&exe, |app| {
                            app.SetMasterVolume(level.clamp(0.0, 1.0), &OURS)?;
                            app.SetMute(false, &OURS)
                        })
                    })
                }
                (Note::Ask(SoundRequest::Turn { app, programs, by }), _) => {
                    // Nobody else watches the apps, so this looks only once.
                    let mut once = None;
                    if apps.is_none() {
                        once = watch();
                        if let Some(once) = &mut once {
                            once.read().unwrap_or_else(|e| log::write(&format!("sound: {e}")));
                        }
                    }
                    let found = apps.as_ref().or(once.as_ref());
                    let volume = found.and_then(|apps| apps.turn(&programs, by));
                    notifier.send(Event::AppVolume { app, volume });
                    if apps.is_some() {
                        show(&mut apps);
                    }
                    Ok(())
                }
                (Note::Ask(SoundRequest::AppMute(exe, on)), _) => apps
                    .as_ref()
                    .map_or(Ok(()), |apps| apps.change(&exe, |app| app.SetMute(on, &OURS))),
                (Note::Apps, _) => {
                    // Several changes often come together. Requests in between
                    // are rare, and they are sent again from here.
                    thread::sleep(Duration::from_millis(60));
                    let waiting: Vec<_> = notes.try_iter().collect();
                    waiting.into_iter().filter(|n| !matches!(n, Note::Apps)).for_each(|n| {
                        let _ = own.send(n);
                    });
                    show(&mut apps);
                    Ok(())
                }
                (Note::Ask(SoundRequest::Volume(level)), Some(volume)) => {
                    volume.SetMasterVolumeLevelScalar(level.clamp(0.0, 1.0), &OURS)
                }
                (Note::Ask(SoundRequest::Mute(on)), Some(volume)) => volume.SetMute(on, &OURS),
                (Note::Ask(_), None) => Ok(()),
                (Note::Device, _) => {
                    if let Some(old) = current.take() {
                        let _ = old.UnregisterControlChangeNotify(&callback);
                    }
                    current = attach(&devices.list, &callback, notifier);
                    if apps.is_some() {
                        apps = watch();
                        show(&mut apps);
                    }
                    Ok(())
                }
            }
        };
        if let Err(e) = done {
            log::write(&format!("changing the volume: {e}"));
        }
    }
    Ok(())
}

/// `None` without any output device.
fn attach(
    devices: &IMMDeviceEnumerator,
    callback: &IAudioEndpointVolumeCallback,
    notifier: &Notifier,
) -> Option<IAudioEndpointVolume> {
    // SAFETY: COM runs on this thread, and all objects are alive.
    unsafe {
        let device = devices.GetDefaultAudioEndpoint(eRender, eConsole).ok()?;
        let volume: IAudioEndpointVolume = device.Activate(CLSCTX_ALL, None).ok()?;
        volume.RegisterControlChangeNotify(callback).ok()?;
        let now = Volume {
            level: volume.GetMasterVolumeLevelScalar().ok()?,
            muted: volume.GetMute().ok()?.as_bool(),
        };
        notifier.send(Event::Volume { volume: now, flash: false });
        Some(volume)
    }
}

/// The sound that Windows uses for notifications.
pub fn chime() {
    // SAFETY: the name is a constant. Windows plays it on a thread of its own.
    let _ = unsafe { PlaySoundW(w!("Notification.Default"), None, SND_ALIAS | SND_ASYNC) };
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc::TryRecvError;

    use super::*;

    /// Windows doesn't keep this object alive. If it were gone, the next change
    /// of a device would run whatever is in its memory by then.
    #[test]
    fn the_listener_lives_as_long_as_windows_knows_it() {
        let _com = Com::start_free().unwrap();
        let (own, notes) = channel();
        let devices = Devices::open(own).unwrap();
        // The object has the only sender.
        assert!(matches!(notes.try_recv(), Err(TryRecvError::Empty)), "it is gone already");
        drop(devices);
        assert!(matches!(notes.try_recv(), Err(TryRecvError::Disconnected)), "it is still there");
    }
}
