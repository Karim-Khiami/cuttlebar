//! The brightness of a laptop's own screen. Windows has it only in WMI, its
//! database about the hardware.

use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, CoCreateInstance, CoSetProxyBlanket, EOAC_NONE, RPC_C_AUTHN_LEVEL_CALL,
    RPC_C_IMP_LEVEL_IMPERSONATE,
};
use windows::Win32::System::Rpc::{RPC_C_AUTHN_WINNT, RPC_C_AUTHZ_NONE};
use windows::Win32::System::Variant::VARIANT;
use windows::Win32::System::Wmi::{
    IWbemClassObject, IWbemLocator, IWbemServices, WBEM_FLAG_FORWARD_ONLY,
    WBEM_FLAG_RETURN_IMMEDIATELY, WBEM_FLAG_RETURN_WBEM_COMPLETE, WbemLocator,
};
use windows::core::{BSTR, PCWSTR, w};

use crate::Result;

pub struct Brightness {
    services: IWbemServices,
    /// The path of the object that belongs to the screen.
    screen: BSTR,
    /// What `WmiSetBrightness` wants to be told.
    wish: IWbemClassObject,
}

/// Milliseconds to wait for an answer from the driver.
const PATIENCE: i32 = 3000;

impl Brightness {
    /// An error on a PC whose screen can't do it, such as a desktop.
    pub fn open() -> Result<Self> {
        Self::connect().map_err(|e| e.to_string())
    }

    fn connect() -> windows::core::Result<Self> {
        let nothing = BSTR::new();
        // SAFETY: COM runs on this thread, and all values live through the calls.
        unsafe {
            let locator: IWbemLocator = CoCreateInstance(&WbemLocator, None, CLSCTX_INPROC_SERVER)?;
            let place = BSTR::from(r"ROOT\WMI");
            let services =
                locator.ConnectServer(&place, &nothing, &nothing, &nothing, 0, &nothing, None)?;
            CoSetProxyBlanket(
                &services,
                RPC_C_AUTHN_WINNT,
                RPC_C_AUTHZ_NONE,
                PCWSTR::null(),
                RPC_C_AUTHN_LEVEL_CALL,
                RPC_C_IMP_LEVEL_IMPERSONATE,
                None,
                EOAC_NONE,
            )?;
            let methods = first(&services, "SELECT * FROM WmiMonitorBrightnessMethods")?;
            let screen = BSTR::try_from(&value(&methods, w!("__PATH"))?)?;
            let mut class = None;
            let name = BSTR::from("WmiMonitorBrightnessMethods");
            let flags = WBEM_FLAG_RETURN_WBEM_COMPLETE;
            services.GetObject(&name, flags, None, Some(&mut class), None)?;
            let class: IWbemClassObject = class.ok_or_else(windows::core::Error::empty)?;
            let (mut wish, mut answer) = (None, None);
            class.GetMethod(w!("WmiSetBrightness"), 0, &mut wish, &mut answer)?;
            let wish = wish.ok_or_else(windows::core::Error::empty)?.SpawnInstance(0)?;
            Ok(Self { services, screen, wish })
        }
    }

    pub fn read(&self) -> Option<u8> {
        let now = first(&self.services, "SELECT * FROM WmiMonitorBrightness").ok()?;
        let level = value(&now, w!("CurrentBrightness")).ok()?;
        u32::try_from(&level).ok().map(|l| l.min(100) as u8)
    }

    pub fn set(&self, percent: u8) -> windows::core::Result<()> {
        // SAFETY: the objects are alive, and the values live through the calls.
        unsafe {
            // WMI wants its 32 bit numbers without a sign as numbers with one.
            self.wish.Put(w!("Timeout"), 0, &VARIANT::from(0i32), 0)?;
            self.wish.Put(w!("Brightness"), 0, &VARIANT::from(percent.min(100)), 0)?;
            self.services.ExecMethod(
                &self.screen,
                &BSTR::from("WmiSetBrightness"),
                WBEM_FLAG_RETURN_WBEM_COMPLETE,
                None,
                &self.wish,
                None,
                None,
            )
        }
    }
}

/// The first answer to a question. A laptop has one screen that can do it.
fn first(services: &IWbemServices, question: &str) -> windows::core::Result<IWbemClassObject> {
    let (language, question) = (BSTR::from("WQL"), BSTR::from(question));
    let flags = WBEM_FLAG_FORWARD_ONLY | WBEM_FLAG_RETURN_IMMEDIATELY;
    let (mut found, mut count) = ([None], 0);
    // SAFETY: the texts and the places for the answer live through the calls.
    unsafe {
        let answers = services.ExecQuery(&language, &question, flags, None)?;
        answers.Next(PATIENCE, &mut found, &mut count).ok()?;
    }
    let [found] = found;
    found.ok_or_else(windows::core::Error::empty)
}

fn value(object: &IWbemClassObject, name: PCWSTR) -> windows::core::Result<VARIANT> {
    let mut value = VARIANT::default();
    // SAFETY: the name is a constant and `value` is valid for writing.
    unsafe { object.Get(name, 0, &mut value, None, None)? };
    Ok(value)
}
