//! Copies texts for real, without touching the user's clipboard: Windows has
//! one clipboard per "window station", and this test starts itself again on a
//! new, invisible one.

use std::sync::Mutex;
use std::thread;
use std::time::Duration;

use bar_core::state::Event;
use bar_platform::clips::Listener;
use bar_platform::window::{self, Window};
use windows::Win32::Foundation::{HANDLE, WAIT_OBJECT_0};
use windows::Win32::System::DataExchange::{
    CloseClipboard, EmptyClipboard, OpenClipboard, RegisterClipboardFormatW, SetClipboardData,
};
use windows::Win32::System::Memory::{GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalUnlock};
use windows::Win32::System::StationsAndDesktops::{
    CreateDesktopW, CreateWindowStationW, DESKTOP_CONTROL_FLAGS, GetProcessWindowStation,
    GetUserObjectInformationW, SetProcessWindowStation, UOI_NAME,
};
use windows::Win32::System::Threading::{
    CREATE_NO_WINDOW, CreateProcessW, GetExitCodeProcess, PROCESS_INFORMATION, STARTUPINFOW,
    TerminateProcess, WaitForSingleObject,
};
use windows::core::{PCWSTR, PWSTR, w};

const MARK: &str = "BAR_TEST_ON_ITS_OWN_STATION";
const ALL_RIGHTS: u32 = 0x1000_0000; // GENERIC_ALL

#[test]
fn copied_texts_arrive_and_secrets_do_not() {
    if let Some(report) = std::env::var_os(MARK) {
        // The child has no console, so a problem goes into a file.
        let result = std::panic::catch_unwind(copy_and_listen);
        if let Err(why) = &result {
            let text = why.downcast_ref::<String>().cloned();
            std::fs::write(report, text.unwrap_or_default()).unwrap();
        }
        return assert!(result.is_ok());
    }
    let report = std::env::temp_dir().join(format!("bar-clips-{}", std::process::id()));
    // SAFETY: every text ends with a zero, every buffer is passed with its
    // size, and this is the only test in the process.
    unsafe {
        std::env::set_var(MARK, &report);
        let station = CreateWindowStationW(PCWSTR::null(), 0, ALL_RIGHTS, None).unwrap();
        let old = GetProcessWindowStation().unwrap();
        SetProcessWindowStation(station).unwrap();
        let flags = DESKTOP_CONTROL_FLAGS::default();
        let desktop = CreateDesktopW(w!("Test"), PCWSTR::null(), None, flags, ALL_RIGHTS, None);
        SetProcessWindowStation(old).unwrap();
        let _desktop = desktop.unwrap();

        let mut name = [0u16; 200];
        let place = Some((&raw mut name).cast());
        let size = size_of_val(&name) as u32;
        GetUserObjectInformationW(HANDLE(station.0), UOI_NAME, place, size, None).unwrap();
        let name = String::from_utf16_lossy(&name);
        let mut desktop = wide(&format!("{}\\Test", name.trim_end_matches('\0')));
        let program = std::env::current_exe().unwrap();
        let mut line = wide(&format!("\"{}\" --nocapture", program.display()));
        let start = STARTUPINFOW {
            cb: size_of::<STARTUPINFOW>() as u32,
            lpDesktop: PWSTR(desktop.as_mut_ptr()),
            ..Default::default()
        };
        let mut process = PROCESS_INFORMATION::default();
        CreateProcessW(
            None,
            Some(PWSTR(line.as_mut_ptr())),
            None,
            None,
            false,
            CREATE_NO_WINDOW,
            None,
            None,
            &start,
            &mut process,
        )
        .unwrap();
        let done = WaitForSingleObject(process.hProcess, 20_000) == WAIT_OBJECT_0;
        if !done {
            let _ = TerminateProcess(process.hProcess, 1);
        }
        assert!(done, "the test on the other station doesn't end");
        let mut code = 1;
        GetExitCodeProcess(process.hProcess, &mut code).unwrap();
        let why = std::fs::read_to_string(&report).unwrap_or_default();
        let _ = std::fs::remove_file(&report);
        assert_eq!(code, 0, "on the other station: {why}");
    }
}

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}

fn copy_and_listen() {
    let window = Window::create().unwrap();
    let listener = Listener::start(window.notifier()).unwrap();
    let end = window.notifier();
    thread::spawn(move || {
        copy("one", None);
        wait_for(1);
        copy("secret 1", Some((w!("ExcludeClipboardContentFromMonitorProcessing"), 0)));
        copy("secret 2", Some((w!("CanIncludeInClipboardHistory"), 0)));
        copy("secret 3", Some((w!("Clipboard Viewer Ignore"), 0)));
        copy("two ä", Some((w!("CanIncludeInClipboardHistory"), 1)));
        wait_for(2);
        copy("", None);
        wait_for(3);
        end.send(Event::QuitRequested);
    });
    window::run(|event| {
        match event {
            Event::Clip(text) => SEEN.lock().unwrap().push(text),
            Event::QuitRequested => return false,
            _ => {}
        }
        true
    });
    drop(listener);
    assert_eq!(*SEEN.lock().unwrap(), ["one", "two ä", ""]);
}

static SEEN: Mutex<Vec<String>> = Mutex::new(Vec::new());

/// A busy PC can take a while.
fn wait_for(count: usize) {
    for _ in 0..200 {
        if SEEN.lock().unwrap().len() >= count {
            return;
        }
        thread::sleep(Duration::from_millis(20));
    }
}

/// Like any other program does it, and with one more format if there is one.
fn copy(text: &str, mark: Option<(PCWSTR, u32)>) {
    const UNICODE_TEXT: u32 = 13;
    // SAFETY: the memory is as large as what is copied into it, and it belongs
    // to the clipboard afterwards.
    unsafe {
        // The listener may still be reading the last text.
        while OpenClipboard(None).is_err() {
            thread::sleep(Duration::from_millis(10));
        }
        EmptyClipboard().unwrap();
        let put = |format: u32, bytes: &[u8]| {
            let memory = GlobalAlloc(GMEM_MOVEABLE, bytes.len()).unwrap();
            let start = GlobalLock(memory).cast::<u8>();
            start.copy_from_nonoverlapping(bytes.as_ptr(), bytes.len());
            let _ = GlobalUnlock(memory);
            SetClipboardData(format, Some(HANDLE(memory.0))).unwrap();
        };
        let bytes: Vec<u8> = wide(text).into_iter().flat_map(u16::to_ne_bytes).collect();
        put(UNICODE_TEXT, &bytes);
        if let Some((name, value)) = mark {
            put(RegisterClipboardFormatW(name), &value.to_ne_bytes());
        }
        CloseClipboard().unwrap();
    }
    // Windows tells about several changes in a row only once.
    thread::sleep(Duration::from_millis(250));
}
