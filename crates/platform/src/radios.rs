//! Switching Wi-Fi and Bluetooth on and off, and the paired Bluetooth devices.

use bar_core::quick::{Device, Radios};
use windows::Devices::Bluetooth::{BluetoothConnectionStatus, BluetoothDevice, BluetoothLEDevice};
use windows::Devices::Enumeration::DeviceInformation;
use windows::Devices::Radios::{Radio, RadioAccessStatus, RadioKind, RadioState};
use windows::Foundation::TypedEventHandler;
use windows::core::HSTRING;

use crate::{Result, log};

#[derive(Default)]
pub struct RadioSet {
    wifi: Option<Radio>,
    bluetooth: Option<Radio>,
}

impl RadioSet {
    /// `tell` is called when one of them was switched, also by someone else.
    pub fn open(tell: impl Fn() + Clone + Send + Sync + 'static) -> Self {
        let find = || -> windows::core::Result<Self> {
            let mut set = Self::default();
            for radio in &Radio::GetRadiosAsync()?.join()? {
                let place = match radio.Kind()? {
                    RadioKind::WiFi => &mut set.wifi,
                    RadioKind::Bluetooth => &mut set.bluetooth,
                    _ => continue,
                };
                let tell = tell.clone();
                radio.StateChanged(&TypedEventHandler::new(move |_, _| {
                    tell();
                    Ok(())
                }))?;
                *place = Some(radio);
            }
            Ok(set)
        };
        find().unwrap_or_else(|e| {
            log::write(&format!("radios: {e}"));
            Self::default()
        })
    }

    pub fn state(&self) -> Radios {
        let on = |radio: &Option<Radio>| {
            let state = radio.as_ref()?.State().ok()?;
            // "Disabled" means a switch on the PC or a rule. We can't change it.
            (state != RadioState::Disabled).then_some(state == RadioState::On)
        };
        Radios { wifi: on(&self.wifi), bluetooth: on(&self.bluetooth) }
    }

    pub fn switch(&self, wifi: bool, on: bool) -> Result<()> {
        let radio = if wifi { &self.wifi } else { &self.bluetooth };
        let Some(radio) = radio else { return Ok(()) };
        let change = || -> windows::core::Result<RadioAccessStatus> {
            let access = Radio::RequestAccessAsync()?.join()?;
            if access != RadioAccessStatus::Allowed {
                return Ok(access);
            }
            radio.SetStateAsync(if on { RadioState::On } else { RadioState::Off })?.join()
        };
        match change() {
            Ok(RadioAccessStatus::Allowed) => Ok(()),
            Ok(status) => Err(format!("Windows didn't allow it ({})", status.0)),
            Err(e) => Err(e.to_string()),
        }
    }
}

/// Paired devices, the connected ones first.
pub fn devices() -> Vec<Device> {
    let find = |filter: windows::core::Result<HSTRING>| -> Vec<String> {
        let found = filter
            .and_then(|f| DeviceInformation::FindAllAsyncAqsFilter(&f)?.join())
            .map(|list| list.into_iter().filter_map(|d| d.Name().ok()).collect::<Vec<_>>());
        found
            .unwrap_or_else(|e| {
                log::write(&format!("Bluetooth devices: {e}"));
                vec![]
            })
            .iter()
            .map(HSTRING::to_string_lossy)
            .filter(|name| !name.trim().is_empty())
            .collect()
    };
    let on = BluetoothConnectionStatus::Connected;
    let mut connected = find(BluetoothDevice::GetDeviceSelectorFromConnectionStatus(on));
    connected.extend(find(BluetoothLEDevice::GetDeviceSelectorFromConnectionStatus(on)));
    let mut names = find(BluetoothDevice::GetDeviceSelectorFromPairingState(true));
    names.extend(find(BluetoothLEDevice::GetDeviceSelectorFromPairingState(true)));
    // Many devices speak both kinds of Bluetooth.
    names.sort();
    names.dedup();
    let mut devices: Vec<Device> = names
        .into_iter()
        .map(|name| Device { connected: connected.contains(&name), name })
        .collect();
    devices.sort_by_key(|d| !d.connected);
    devices
}
