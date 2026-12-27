//! The Wi-Fi networks around this PC, through the WLAN service of Windows.

use std::ffi::c_void;

use bar_core::quick::Network;
use windows::Win32::Foundation::{ERROR_SUCCESS, HANDLE};
use windows::Win32::NetworkManagement::WiFi::{
    L2_NOTIFICATION_DATA, WLAN_API_VERSION_2_0, WLAN_AVAILABLE_NETWORK_CONNECTED,
    WLAN_AVAILABLE_NETWORK_HAS_PROFILE, WLAN_AVAILABLE_NETWORK_LIST, WLAN_CONNECTION_ATTRIBUTES,
    WLAN_CONNECTION_PARAMETERS, WLAN_INTERFACE_INFO_LIST, WLAN_NOTIFICATION_SOURCE_ACM,
    WLAN_NOTIFICATION_SOURCE_MSM, WlanConnect, WlanEnumInterfaces, WlanFreeMemory,
    WlanGetAvailableNetworkList, WlanOpenHandle, WlanQueryInterface, WlanRegisterNotification,
    WlanScan, dot11_BSS_type_any, wlan_connection_mode_profile, wlan_interface_state_connected,
    wlan_intf_opcode_current_connection, wlan_notification_acm_connection_complete,
    wlan_notification_acm_disconnected, wlan_notification_acm_scan_complete,
    wlan_notification_msm_signal_quality_change,
};
use windows::core::{GUID, PCWSTR};

use crate::look::text;
use crate::{Result, log, wide};

pub enum Change {
    /// Another network, or a better or worse signal.
    Connection,
    Networks,
}

/// Open until the process ends.
pub struct Wifi {
    client: HANDLE,
    interface: GUID,
}

type Tell = Box<dyn Fn(Change) + Send + Sync>;

/// Runs on a thread of Windows.
unsafe extern "system" fn changed(data: *mut L2_NOTIFICATION_DATA, context: *mut c_void) {
    // SAFETY: Windows passes a valid structure, and `context` is the box that
    // `open` has leaked, so it is always alive.
    let (data, tell) = unsafe { (&*data, &*context.cast::<Tell>()) };
    let code = data.NotificationCode as i32;
    if data.NotificationSource == WLAN_NOTIFICATION_SOURCE_ACM {
        if code == wlan_notification_acm_scan_complete.0 {
            tell(Change::Networks);
        } else if code == wlan_notification_acm_connection_complete.0
            || code == wlan_notification_acm_disconnected.0
        {
            tell(Change::Connection);
        }
    } else if data.NotificationSource == WLAN_NOTIFICATION_SOURCE_MSM
        && code == wlan_notification_msm_signal_quality_change.0
    {
        tell(Change::Connection);
    }
}

impl Wifi {
    /// `None` without a Wi-Fi card, or if the WLAN service doesn't run.
    pub fn open(tell: impl Fn(Change) + Send + Sync + 'static) -> Option<Self> {
        let (mut version, mut client) = (0, HANDLE::default());
        let mut list: *mut WLAN_INTERFACE_INFO_LIST = std::ptr::null_mut();
        // SAFETY: all results are valid for writing. The list is only read if
        // the call worked, and freed once.
        let interface = unsafe {
            if WlanOpenHandle(WLAN_API_VERSION_2_0, None, &mut version, &mut client) != 0
                || WlanEnumInterfaces(client, None, &mut list) != 0
            {
                return None;
            }
            let first = ((*list).dwNumberOfItems > 0).then(|| (*list).InterfaceInfo[0]);
            WlanFreeMemory(list.cast());
            first?.InterfaceGuid
        };
        let tell: Tell = Box::new(tell);
        let context: &'static Tell = Box::leak(Box::new(tell));
        // SAFETY: the context is never freed, and the function has the right form.
        let code = unsafe {
            WlanRegisterNotification(
                client,
                WLAN_NOTIFICATION_SOURCE_ACM | WLAN_NOTIFICATION_SOURCE_MSM,
                true,
                Some(changed),
                Some((&raw const *context).cast()),
                None,
                None,
            )
        };
        if code != ERROR_SUCCESS.0 {
            log::write(&format!("Wi-Fi changes: error {code}"));
        }
        Some(Self { client, interface })
    }

    /// Name and signal of the network that is connected.
    pub fn current(&self) -> Option<(String, u8)> {
        let (mut size, mut data) = (0, std::ptr::null_mut());
        // SAFETY: Windows fills `data` with this structure for this question.
        // It is copied and then freed once.
        let now = unsafe {
            let code = WlanQueryInterface(
                self.client,
                &self.interface,
                wlan_intf_opcode_current_connection,
                None,
                &mut size,
                &mut data,
                None,
            );
            if code != 0 || (size as usize) < size_of::<WLAN_CONNECTION_ATTRIBUTES>() {
                return None;
            }
            let now = *data.cast::<WLAN_CONNECTION_ATTRIBUTES>();
            WlanFreeMemory(data);
            now
        };
        let link = now.wlanAssociationAttributes;
        let name = ssid(&link.dot11Ssid.ucSSID, link.dot11Ssid.uSSIDLength);
        (now.isState == wlan_interface_state_connected)
            .then(|| (name, bars(link.wlanSignalQuality)))
    }

    /// `None` if Windows doesn't tell, which happens without location access.
    pub fn networks(&self) -> Option<Vec<Network>> {
        let mut list: *mut WLAN_AVAILABLE_NETWORK_LIST = std::ptr::null_mut();
        // SAFETY: the list is only read if the call worked. It holds as many
        // entries as it says, and it is freed once, after the last use.
        unsafe {
            let code =
                WlanGetAvailableNetworkList(self.client, &self.interface, 0, None, &mut list);
            if code != 0 {
                log::write(&format!("reading the networks: error {code}"));
                return None;
            }
            let first = (&raw const (*list).Network).cast();
            let count = (*list).dwNumberOfItems as usize;
            let found: &[windows::Win32::NetworkManagement::WiFi::WLAN_AVAILABLE_NETWORK] =
                std::slice::from_raw_parts(first, count);
            let networks = found
                .iter()
                .map(|n| Network {
                    name: ssid(&n.dot11Ssid.ucSSID, n.dot11Ssid.uSSIDLength),
                    profile: (n.dwFlags & WLAN_AVAILABLE_NETWORK_HAS_PROFILE != 0)
                        .then(|| text(&n.strProfileName)),
                    bars: bars(n.wlanSignalQuality),
                    connected: n.dwFlags & WLAN_AVAILABLE_NETWORK_CONNECTED != 0,
                })
                .collect();
            WlanFreeMemory(list.cast());
            Some(networks)
        }
    }

    /// Takes a few seconds. `Change::Networks` tells when it is done.
    pub fn scan(&self) {
        // SAFETY: the client is open, and all other values are optional.
        let code = unsafe { WlanScan(self.client, &self.interface, None, None, None) };
        if code != 0 {
            log::write(&format!("looking for networks: error {code}"));
        }
    }

    pub fn connect(&self, profile: &str) -> Result<()> {
        let name = wide(profile);
        let wish = WLAN_CONNECTION_PARAMETERS {
            wlanConnectionMode: wlan_connection_mode_profile,
            strProfile: PCWSTR(name.as_ptr()),
            dot11BssType: dot11_BSS_type_any,
            ..Default::default()
        };
        // SAFETY: the name lives through the call. Windows connects later.
        match unsafe { WlanConnect(self.client, &self.interface, &wish, None) } {
            0 => Ok(()),
            code => Err(format!("connecting to a saved network: error {code}")),
        }
    }
}

fn ssid(bytes: &[u8; 32], length: u32) -> String {
    String::from_utf8_lossy(&bytes[..(length as usize).min(32)]).into_owned()
}

/// Windows gives the signal in percent.
fn bars(quality: u32) -> u8 {
    ((quality.min(100) + 12) / 25) as u8
}
