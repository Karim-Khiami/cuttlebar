//! What quick settings show about the PC: battery, network, radios, brightness,
//! background programs and notifications. Everything that can wait for a driver
//! or another process runs on two threads here.

use std::sync::mpsc::{Receiver, Sender, channel};
use std::thread;
use std::time::Duration;

use bar_core::quick::{Battery, Connection, Fact, SystemRequest, tidy};
use bar_core::state::Event;
use windows::Networking::Connectivity::{NetworkInformation, NetworkStatusChangedEventHandler};
use windows::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};

use crate::brightness::Brightness;
use crate::com::Com;
use crate::load::Meter;
use crate::notices::Notices;
use crate::radios::RadioSet;
use crate::wifi::{Change, Wifi};
use crate::window::Notifier;
use crate::zones::Zones;
use crate::{background, log, weather};

enum Note {
    Ask(SystemRequest),
    Connection,
    /// New networks may be in the list.
    Networks,
    Radios,
    News,
}

enum Light {
    Read,
    Set(u8),
}

pub struct System {
    worker: Sender<Note>,
    light: Sender<Light>,
    notifier: Notifier,
}

impl System {
    pub fn start(notifier: Notifier) -> Self {
        let (worker, notes) = channel();
        let (light, levels) = channel();
        let (own, facts) = (worker.clone(), notifier.clone());
        thread::spawn(move || {
            if let Err(why) = run(&notes, own, &facts) {
                log::write(&format!("quick settings: {why}"));
            }
        });
        let screen = notifier.clone();
        thread::spawn(move || {
            if let Err(why) = run_light(&levels, &screen) {
                log::write(&format!("brightness: {why}"));
            }
        });
        Self { worker, light, notifier }
    }

    pub fn ask(&self, request: SystemRequest) {
        match request {
            SystemRequest::Brightness(percent) => {
                let _ = self.light.send(Light::Set(percent));
                return;
            }
            SystemRequest::Look => {
                let _ = self.light.send(Light::Read);
            }
            // The network can take long, and this happens twice an hour.
            SystemRequest::Weather(wish) => {
                let notifier = self.notifier.clone();
                thread::spawn(move || {
                    let _com = Com::start_free();
                    notifier.send(Event::Fact(Fact::Weather(weather::ask(&wish))));
                });
                return;
            }
            _ => {}
        }
        let _ = self.worker.send(Note::Ask(request));
    }
}

/// Fast enough for the main thread.
pub fn battery() -> Fact {
    /// Both are documented for `SYSTEM_POWER_STATUS`.
    const NO_BATTERY: u8 = 128;
    const UNKNOWN: u8 = 255;
    let mut status = SYSTEM_POWER_STATUS::default();
    // SAFETY: `status` is valid for writing.
    let known = unsafe { GetSystemPowerStatus(&mut status) }.is_ok();
    let there = known
        && status.BatteryFlag & NO_BATTERY == 0
        && status.BatteryFlag != UNKNOWN
        && status.BatteryLifePercent <= 100;
    Fact::Battery(there.then(|| Battery {
        percent: status.BatteryLifePercent,
        charging: status.ACLineStatus == 1,
        saver: status.SystemStatusFlag == 1,
        minutes: (status.BatteryLifeTime != u32::MAX).then_some(status.BatteryLifeTime / 60),
    }))
}

/// The thread lives as long as the process.
fn run(notes: &Receiver<Note>, own: Sender<Note>, notifier: &Notifier) -> crate::Result<()> {
    let _com = Com::start_free()?;
    let tell = own.clone();
    let listening = NetworkInformation::NetworkStatusChanged(
        &NetworkStatusChangedEventHandler::new(move |_| {
            let _ = tell.send(Note::Connection);
            Ok(())
        }),
    );
    if let Err(e) = listening {
        log::write(&format!("network changes: {e}"));
    }
    let tell = own.clone();
    let wifi = Wifi::open(move |change| {
        let _ = tell.send(match change {
            Change::Connection => Note::Connection,
            Change::Networks => Note::Networks,
        });
    });
    let mut worker = Worker {
        own,
        notifier,
        wifi,
        shows_networks: false,
        radios: None,
        notices: None,
        meter: Meter::default(),
        zones: Zones::default(),
        connection: connection(None),
    };
    worker.connection = connection(worker.wifi.as_ref());
    worker.send(Fact::Connection(worker.connection.clone()));
    while let Ok(first) = notes.recv() {
        // Windows often sends several changes at once.
        if !matches!(first, Note::Ask(_)) {
            thread::sleep(Duration::from_millis(250));
        }
        let (mut connected, mut networks, mut radios, mut news) = (false, false, false, false);
        for note in std::iter::once(first).chain(notes.try_iter()) {
            match note {
                Note::Ask(request) => worker.carry_out(request),
                Note::Connection => connected = true,
                Note::Networks => networks = true,
                Note::Radios => radios = true,
                Note::News => news = true,
            }
        }
        if connected {
            let now = connection(worker.wifi.as_ref());
            if now != worker.connection {
                worker.connection = now.clone();
                worker.send(Fact::Connection(now));
                networks = true;
            }
        }
        if networks && worker.shows_networks {
            worker.show_networks();
        }
        if radios {
            worker.show_radios();
        }
        if news {
            worker.show_news();
        }
    }
    Ok(())
}

struct Worker<'a> {
    own: Sender<Note>,
    notifier: &'a Notifier,
    /// `None` on a PC without Wi-Fi.
    wifi: Option<Wifi>,
    /// The list of networks is on the screen, or was a moment ago.
    shows_networks: bool,
    /// Both are opened when they are needed for the first time, because they
    /// load a part of Windows.
    radios: Option<RadioSet>,
    notices: Option<Notices>,
    meter: Meter,
    zones: Zones,
    connection: Connection,
}

impl Worker<'_> {
    fn send(&self, fact: Fact) {
        self.notifier.send(Event::Fact(fact));
    }

    fn carry_out(&mut self, request: SystemRequest) {
        match request {
            SystemRequest::Look => {
                self.shows_networks = false;
                self.show_radios();
                self.show_devices();
            }
            SystemRequest::Networks => {
                self.shows_networks = true;
                self.show_networks();
                if let Some(wifi) = &self.wifi {
                    // The list comes again when Windows has looked around.
                    wifi.scan();
                }
            }
            SystemRequest::Devices => self.show_devices(),
            SystemRequest::Background => self.send(Fact::Background(background::programs())),
            SystemRequest::Wifi(on) => self.switch(true, on),
            SystemRequest::Bluetooth(on) => self.switch(false, on),
            SystemRequest::Connect(profile) => {
                if let Some(Err(why)) = self.wifi.as_ref().map(|w| w.connect(&profile)) {
                    log::write(&why);
                }
            }
            SystemRequest::End(exe) => {
                background::end(&exe);
                self.send(Fact::Background(background::programs()));
            }
            SystemRequest::News => self.show_news(),
            SystemRequest::Dismiss(ids) => {
                if let Some(notices) = &self.notices {
                    notices.dismiss(&ids);
                }
            }
            SystemRequest::Load => {
                let load = self.meter.read();
                self.send(Fact::Load(load));
            }
            SystemRequest::Zones(names) => {
                let times = self.zones.read(&names);
                self.send(Fact::Zones(times));
            }
            // Other threads do these.
            SystemRequest::Brightness(_) | SystemRequest::Weather(_) => {}
        }
    }

    fn show_networks(&self) {
        let found = self.wifi.as_ref().and_then(Wifi::networks);
        self.send(Fact::Networks(found.map(tidy)));
    }

    fn radios(&mut self) -> &RadioSet {
        self.radios.get_or_insert_with(|| {
            let tell = self.own.clone();
            RadioSet::open(move || {
                let _ = tell.send(Note::Radios);
            })
        })
    }

    fn show_radios(&mut self) {
        let radios = self.radios().state();
        self.send(Fact::Radios(radios));
    }

    fn show_devices(&mut self) {
        let on = self.radios().state().bluetooth == Some(true);
        let devices = if on { crate::radios::devices() } else { vec![] };
        self.send(Fact::Devices(devices));
    }

    fn switch(&mut self, wifi: bool, on: bool) {
        if let Err(why) = self.radios().switch(wifi, on) {
            log::write(&format!("switching a radio: {why}"));
        }
        // The panel shows the switch as moved already, so it needs the truth.
        self.show_radios();
        if !wifi {
            self.show_devices();
        }
    }

    fn show_news(&mut self) {
        if self.notices.is_none() {
            let tell = self.own.clone();
            self.notices = Notices::open(move || {
                let _ = tell.send(Note::News);
            });
        }
        let news = self.notices.as_ref().and_then(Notices::read);
        self.send(Fact::News(news));
    }
}

fn connection(wifi: Option<&Wifi>) -> Connection {
    /// The number of Ethernet in IANA's list of interface types.
    const ETHERNET: u32 = 6;
    let current = wifi.and_then(Wifi::current);
    let Ok(profile) = NetworkInformation::GetInternetConnectionProfile() else {
        // Connected to a network that has no internet.
        return current.map_or(Connection::None, |(name, bars)| Connection::Wifi { name, bars });
    };
    let kind = profile.NetworkAdapter().and_then(|a| a.IanaInterfaceType()).unwrap_or(0);
    match current {
        // A VPN is neither cable nor Wi-Fi, but it runs over one of them.
        Some((name, bars)) if kind != ETHERNET => Connection::Wifi { name, bars },
        _ => Connection::Cable,
    }
}

/// Connects when the panel opens for the first time.
fn run_light(levels: &Receiver<Light>, notifier: &Notifier) -> crate::Result<()> {
    let mut first = levels.recv();
    if first.is_err() {
        return Ok(());
    }
    let _com = Com::start_free()?;
    let screen = match Brightness::open() {
        Ok(screen) => screen,
        Err(why) => {
            notifier.send(Event::Fact(Fact::Brightness(None)));
            return Err(why);
        }
    };
    while let Ok(note) = first {
        // Only the newest place of the slider counts.
        let last = levels.try_iter().last().unwrap_or(note);
        match last {
            Light::Read => notifier.send(Event::Fact(Fact::Brightness(screen.read()))),
            Light::Set(percent) => {
                if let Err(e) = screen.set(percent) {
                    log::write(&format!("brightness {percent}: {e}"));
                }
            }
        }
        first = levels.recv();
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "depends on this PC, prints only numbers"]
    fn reads_what_quick_settings_show() {
        let _com = Com::start_free().unwrap();
        println!("{:?}", battery());
        let wifi = Wifi::open(|_| {});
        let kind = match connection(wifi.as_ref()) {
            Connection::None => "no connection".to_string(),
            Connection::Wifi { bars, .. } => format!("Wi-Fi with {bars} bars"),
            Connection::Cable => "cable".to_string(),
        };
        let networks = wifi.as_ref().and_then(Wifi::networks);
        println!("{kind}, networks: {:?}", networks.map(|n| (n.len(), tidy(n).len())));
        let radios = RadioSet::open(|| {});
        println!("{:?}, {} Bluetooth devices", radios.state(), crate::radios::devices().len());
        println!("{} programs in the background", background::programs().len());
        let notices = Notices::open(|| {});
        let news = notices.as_ref().and_then(Notices::read);
        let (count, with_app) = news
            .map_or((None, 0), |n| (Some(n.len()), n.iter().filter(|n| n.open.is_some()).count()));
        println!("notifications: {count:?}, {with_app} with an app");
        match Brightness::open() {
            Ok(screen) => {
                let now = screen.read();
                println!("brightness: {now:?}");
                // The same value again, so nothing changes on the screen.
                if let Some(now) = now {
                    screen.set(now).unwrap();
                    assert_eq!(screen.read(), Some(now));
                }
            }
            Err(why) => println!("no brightness: {why}"),
        }
    }
}
