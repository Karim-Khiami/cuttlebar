//! One encrypted request to a server. Only two files use this: `weather.rs`,
//! after the user has typed a place, and the updates in `crates/shell`, after
//! the user has installed the app and as long as the switch for them is on.

use std::ffi::c_void;

use windows::Win32::Networking::WinHttp::{
    INTERNET_DEFAULT_HTTPS_PORT, WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, WINHTTP_FLAG_SECURE,
    WINHTTP_QUERY_FLAG_NUMBER, WINHTTP_QUERY_STATUS_CODE, WinHttpCloseHandle, WinHttpConnect,
    WinHttpOpen, WinHttpOpenRequest, WinHttpQueryHeaders, WinHttpReadData, WinHttpReceiveResponse,
    WinHttpSendRequest, WinHttpSetTimeouts,
};
use windows::core::{Error, PCWSTR, w};

use crate::{Result, wide};

struct Handle(*mut c_void);

impl Handle {
    fn new(handle: *mut c_void, what: &str) -> Result<Self> {
        if handle.is_null() {
            return Err(format!("{what}: {}", Error::from_thread()));
        }
        Ok(Self(handle))
    }
}

impl Drop for Handle {
    fn drop(&mut self) {
        // SAFETY: the handle is open and closed only here.
        let _ = unsafe { WinHttpCloseHandle(self.0) };
    }
}

/// Fetches a page, without a cookie or a name for this program. An answer with
/// more than `most` bytes is an error. WinHTTP follows the server to another
/// address, but never from an encrypted one to one without encryption.
pub fn get(host: &str, path: &str, most: usize) -> Result<Vec<u8>> {
    /// In milliseconds.
    const PATIENCE: i32 = 10_000;
    let (host, path) = (wide(host), wide(path));
    let mut body = Vec::new();
    // SAFETY: the texts end with a zero and live to the end of the function.
    // The handles are dropped in the right order, the request first. Every
    // buffer is passed on with its real size.
    unsafe {
        let nothing = PCWSTR::null();
        let access = WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY;
        let session = Handle::new(WinHttpOpen(nothing, access, nothing, nothing, 0), "WinHTTP")?;
        let _ = WinHttpSetTimeouts(session.0, PATIENCE, PATIENCE, PATIENCE, PATIENCE);
        let port = INTERNET_DEFAULT_HTTPS_PORT;
        let server = WinHttpConnect(session.0, PCWSTR(host.as_ptr()), port, 0);
        let server = Handle::new(server, "the server")?;
        let request = WinHttpOpenRequest(
            server.0,
            w!("GET"),
            PCWSTR(path.as_ptr()),
            nothing,
            nothing,
            std::ptr::null(),
            WINHTTP_FLAG_SECURE,
        );
        let request = Handle::new(request, "the request")?;
        WinHttpSendRequest(request.0, None, None, 0, 0, 0).map_err(|e| format!("sending: {e}"))?;
        WinHttpReceiveResponse(request.0, std::ptr::null_mut())
            .map_err(|e| format!("no answer: {e}"))?;
        let (mut status, mut size) = (0u32, size_of::<u32>() as u32);
        WinHttpQueryHeaders(
            request.0,
            WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
            nothing,
            Some((&raw mut status).cast()),
            &mut size,
            std::ptr::null_mut(),
        )
        .map_err(|e| format!("the status: {e}"))?;
        if status != 200 {
            return Err(format!("the server says {status}"));
        }
        loop {
            let (mut part, mut read) = ([0u8; 16_384], 0);
            WinHttpReadData(request.0, (&raw mut part).cast(), part.len() as u32, &mut read)
                .map_err(|e| format!("reading: {e}"))?;
            body.extend_from_slice(&part[..(read as usize).min(part.len())]);
            if read == 0 {
                return Ok(body);
            }
            if body.len() > most {
                return Err("the answer is too long".into());
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use bar_core::update::{LARGEST, PAGE, STORE};

    use super::*;

    /// GitHub sends the request for the program on to another server.
    #[test]
    #[ignore = "uses the network"]
    fn the_page_and_the_program_can_be_fetched() {
        let page = get(PAGE, "/tidebar-downloads/", 200_000).unwrap();
        assert!(String::from_utf8_lossy(&page).contains("Tidebar"));
        let latest = "/Karim-Khiami/tidebar-downloads/releases/latest/download/tidebar.exe";
        let program = get(STORE, latest, LARGEST).unwrap();
        assert!(program.starts_with(b"MZ") && program.len() > 1_000_000);
        assert!(get(STORE, latest, 100_000).is_err());
        assert!(get(PAGE, "/tidebar-downloads/nothing", 200_000).unwrap_err().contains("404"));
    }
}
