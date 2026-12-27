//! Lock, sleep, sign out, restart and shut down.

use bar_core::search::Session;
use windows::Win32::Foundation::{HANDLE, LPARAM, WPARAM};
use windows::Win32::Security::{
    AdjustTokenPrivileges, LUID_AND_ATTRIBUTES, LookupPrivilegeValueW, SE_PRIVILEGE_ENABLED,
    SE_SHUTDOWN_NAME, TOKEN_ADJUST_PRIVILEGES, TOKEN_PRIVILEGES, TOKEN_QUERY,
};
use windows::Win32::System::Power::{
    GetPwrCapabilities, SYSTEM_POWER_CAPABILITIES, SetSuspendState,
};
use windows::Win32::System::Shutdown::{
    EWX_HYBRID_SHUTDOWN, EWX_LOGOFF, EWX_REBOOT, EWX_RESTARTAPPS, EWX_SHUTDOWN, ExitWindowsEx,
    LockWorkStation, SHTDN_REASON_FLAG_PLANNED,
};
use windows::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};
use windows::Win32::UI::WindowsAndMessaging::{DefWindowProcW, SC_MONITORPOWER, WM_SYSCOMMAND};

use crate::{HWND, Handle, Result};

/// `window` belongs to the calling thread.
pub fn carry_out(session: Session, window: HWND) -> Result<()> {
    // SAFETY: plain values. None of these force programs to close, so an app
    // with unsaved work can still ask.
    unsafe {
        match session {
            Session::Lock => LockWorkStation().map_err(|e| e.to_string()),
            Session::Sleep => sleep(window),
            Session::SignOut => {
                ExitWindowsEx(EWX_LOGOFF, SHTDN_REASON_FLAG_PLANNED).map_err(|e| e.to_string())
            }
            Session::Restart | Session::ShutDown => {
                may_shut_down()?;
                let how = match session {
                    Session::Restart => EWX_REBOOT | EWX_RESTARTAPPS,
                    // The way Windows shuts down by itself: with a fast start.
                    _ => EWX_SHUTDOWN | EWX_HYBRID_SHUTDOWN,
                };
                ExitWindowsEx(how, SHTDN_REASON_FLAG_PLANNED).map_err(|e| e.to_string())
            }
        }
    }
}

/// Newer laptops have no classic sleep. They sleep when the screen goes off.
fn sleep(window: HWND) -> Result<()> {
    let mut can = SYSTEM_POWER_CAPABILITIES::default();
    // SAFETY: `can` is valid for writing. The window belongs to this thread, and
    // 2 is documented as "turn the display off".
    unsafe {
        if GetPwrCapabilities(&mut can) != 0 && can.AoAc != 0 {
            DefWindowProcW(window, WM_SYSCOMMAND, WPARAM(SC_MONITORPOWER as usize), LPARAM(2));
            return Ok(());
        }
    }
    // It returns after waking up, so the bar doesn't wait for it.
    std::thread::spawn(|| {
        // SAFETY: plain values: no hibernation, nothing forced, wake-ups stay on.
        if unsafe { SetSuspendState(0, 0, 0) } == 0 {
            crate::log::write(&format!("sleeping: {}", windows::core::Error::from_thread()));
        }
    });
    Ok(())
}

/// Every user has this right, but a process has to switch it on. It needs no
/// administrator.
fn may_shut_down() -> Result<()> {
    let mut token = HANDLE::default();
    let mut rights = TOKEN_PRIVILEGES {
        PrivilegeCount: 1,
        Privileges: [LUID_AND_ATTRIBUTES {
            Attributes: SE_PRIVILEGE_ENABLED,
            ..Default::default()
        }],
    };
    // SAFETY: all pointers refer to values that live through the calls, and
    // `Handle` closes the token.
    unsafe {
        OpenProcessToken(GetCurrentProcess(), TOKEN_ADJUST_PRIVILEGES | TOKEN_QUERY, &mut token)
            .map_err(|e| format!("own token: {e}"))?;
        let token = Handle::new(token);
        LookupPrivilegeValueW(None, SE_SHUTDOWN_NAME, &mut rights.Privileges[0].Luid)
            .map_err(|e| e.to_string())?;
        AdjustTokenPrivileges(token.raw(), false, Some(&rights), 0, None, None)
            .map_err(|e| format!("the right to shut down: {e}"))
    }
}
