//! Writes down why the process is about to die, then lets it die quickly.
//! Bringing the taskbar back is the guard's job, not that of a broken process.

use std::ffi::c_void;
use std::fmt::{self, Write as _};
use std::sync::atomic::{AtomicPtr, AtomicUsize, Ordering};

use windows::Win32::Foundation::HANDLE;
use windows::Win32::Storage::FileSystem::{
    CreateFileW, FILE_APPEND_DATA, FILE_ATTRIBUTE_NORMAL, FILE_SHARE_READ, FILE_SHARE_WRITE,
    OPEN_ALWAYS, WriteFile,
};
use windows::Win32::System::Diagnostics::Debug::{
    EXCEPTION_POINTERS, RtlCaptureStackBackTrace, SetUnhandledExceptionFilter,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::core::PCWSTR;

use crate::{log, process, wide};

/// Exit code after a panic. The guard writes it into the log.
pub const PANIC_EXIT_CODE: u32 = 101;

/// Opened early: a crashed process may not be able to open files anymore.
static CRASH_FILE: AtomicPtr<c_void> = AtomicPtr::new(std::ptr::null_mut());
/// Where Windows has loaded the program, which is different after each restart
/// of the PC. An address minus this one can be looked up in the program's `.pdb`.
static PROGRAM: AtomicUsize = AtomicUsize::new(0);

pub fn install() {
    std::panic::set_hook(Box::new(|info| {
        log::write(&format!("PANIC: {info}"));
        process::end_current(PANIC_EXIT_CODE);
    }));

    let Some(file) = log::folder().and_then(|f| f.join("crash.txt").to_str().map(wide)) else {
        return;
    };
    // SAFETY: `file` ends with a zero and lives through the call. The handle
    // stays open until the process ends, which is intended.
    if let Ok(handle) = unsafe {
        CreateFileW(
            PCWSTR(file.as_ptr()),
            FILE_APPEND_DATA.0,
            FILE_SHARE_READ | FILE_SHARE_WRITE,
            None,
            OPEN_ALWAYS,
            FILE_ATTRIBUTE_NORMAL,
            None,
        )
    } {
        CRASH_FILE.store(handle.0, Ordering::Release);
    }
    // SAFETY: without a name, this is the program itself, which stays loaded.
    if let Ok(program) = unsafe { GetModuleHandleW(None) } {
        PROGRAM.store(program.0 as usize, Ordering::Release);
    }
    // SAFETY: `on_crash` has the right signature and stays valid for the whole
    // life of the process.
    unsafe { SetUnhandledExceptionFilter(Some(on_crash)) };
}

/// Runs in a broken process: no memory allocation, no locks, no Rust `std` files.
unsafe extern "system" fn on_crash(info: *const EXCEPTION_POINTERS) -> i32 {
    let mut line = StackText { buffer: [0; 160], length: 0 };
    let mut calls = StackText { buffer: [0; 640], length: 0 };
    let mut addresses = [std::ptr::null_mut(); 30];
    let mut code = 0xC000_0005u32;
    // SAFETY: Windows passes a pointer to a valid record. Null is checked anyway.
    unsafe {
        if let Some(record) = info.as_ref().and_then(|i| i.ExceptionRecord.as_ref()) {
            code = record.ExceptionCode.0 as u32;
            let _ = write!(line, "CRASH: code 0x{code:08X} at {:p}", record.ExceptionAddress);
        }
        let _ = write!(line, " in process {}\r\n", std::process::id());
        let file = CRASH_FILE.load(Ordering::Acquire);
        if !file.is_null() {
            let _ = WriteFile(HANDLE(file), Some(&line.buffer[..line.length]), None, None);
            // The line above is safe by now, so this may go wrong. The address
            // alone says little if the program jumped to a wrong place.
            let count = RtlCaptureStackBackTrace(0, &mut addresses, None) as usize;
            let _ = write!(calls, "  program at 0x{:x}, calls:", PROGRAM.load(Ordering::Acquire));
            for address in &addresses[..count.min(addresses.len())] {
                let _ = write!(calls, " {address:p}");
            }
            let _ = write!(calls, "\r\n");
            let _ = WriteFile(HANDLE(file), Some(&calls.buffer[..calls.length]), None, None);
        }
    }
    process::end_current(code)
}

/// Formats into a fixed buffer on the stack and drops what doesn't fit.
struct StackText<const N: usize> {
    buffer: [u8; N],
    length: usize,
}

impl<const N: usize> fmt::Write for StackText<N> {
    fn write_str(&mut self, text: &str) -> fmt::Result {
        let room = self.buffer.len() - self.length;
        let part = &text.as_bytes()[..text.len().min(room)];
        self.buffer[self.length..self.length + part.len()].copy_from_slice(part);
        self.length += part.len();
        Ok(())
    }
}

/// For the tests of the guard: reads from address 0, like a real memory bug.
pub fn crash_on_purpose() {
    // SAFETY: deliberately not sound. The access violation is the point, and
    // only `--fault crash` reaches this.
    unsafe { std::ptr::null::<u32>().read_volatile() };
}
