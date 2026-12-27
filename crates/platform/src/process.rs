//! Finding, starting, watching and ending processes.

use std::path::{Path, PathBuf};

use bar_core::cli::command_line;
use bar_core::guard::{GuardJob, ProcessIdentity};
use windows::Win32::Foundation::{ERROR_ACCESS_DENIED, FILETIME, HANDLE};
use windows::Win32::Security::{GetTokenInformation, TOKEN_ELEVATION, TOKEN_QUERY, TokenElevation};
use windows::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS,
};
use windows::Win32::System::JobObjects::{
    IsProcessInJob, JOB_OBJECT_LIMIT_BREAKAWAY_OK, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
    JOBOBJECT_BASIC_LIMIT_INFORMATION, JobObjectBasicLimitInformation, QueryInformationJobObject,
};
use windows::Win32::System::Threading::{
    CREATE_BREAKAWAY_FROM_JOB, CREATE_NO_WINDOW, CreateProcessW, GetCurrentProcess,
    GetExitCodeProcess, GetProcessTimes, OpenProcess, OpenProcessToken, PROCESS_ACCESS_RIGHTS,
    PROCESS_CREATION_FLAGS, PROCESS_INFORMATION, PROCESS_NAME_WIN32,
    PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SYNCHRONIZE, PROCESS_TERMINATE,
    QueryFullProcessImageNameW, STARTUPINFOW, TerminateProcess,
};
use windows::core::{BOOL, PCWSTR, PWSTR};

use crate::{Handle, Result, wide};

pub struct Process {
    handle: Handle,
    pub identity: ProcessIdentity,
}

/// Programs with administrator rights don't listen to ones without.
pub(crate) fn is_out_of_reach(pid: u32) -> bool {
    let Some(process) = open(pid, PROCESS_QUERY_LIMITED_INFORMATION) else { return true };
    let mut token = HANDLE::default();
    // SAFETY: the handle has the right that this needs, and `token` is valid for
    // writing.
    if unsafe { OpenProcessToken(process.raw(), TOKEN_QUERY, &mut token) }.is_err() {
        return true; // Not even this may be asked.
    }
    let token = Handle::new(token);
    let mut elevation = TOKEN_ELEVATION::default();
    let (size, mut used) = (size_of::<TOKEN_ELEVATION>() as u32, 0);
    let place = Some((&raw mut elevation).cast());
    // SAFETY: `elevation` is valid for writing and has the size that is passed
    // along.
    let known = unsafe { GetTokenInformation(token.raw(), TokenElevation, place, size, &mut used) };
    known.is_err() || elevation.TokenIsElevated != 0
}

impl Process {
    /// Opens the process only if it is still the same one. Process IDs get reused.
    pub fn open(identity: ProcessIdentity) -> Option<Self> {
        let rights = PROCESS_SYNCHRONIZE | PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_TERMINATE;
        let handle = open(identity.pid, rights)?;
        (created(handle.raw())? == identity.created).then_some(Self { handle, identity })
    }

    /// The process that has this number right now.
    pub fn by_number(pid: u32) -> Option<Self> {
        let created = created(open(pid, PROCESS_QUERY_LIMITED_INFORMATION)?.raw())?;
        Self::open(ProcessIdentity { pid, created })
    }

    pub fn handle(&self) -> &Handle {
        &self.handle
    }

    /// `true` once the process has ended.
    pub fn wait(&self, milliseconds: u32) -> bool {
        self.handle.wait(milliseconds)
    }

    /// Only meaningful after the process has ended.
    pub fn exit_code(&self) -> u32 {
        let mut code = 0;
        // SAFETY: the handle has query rights and `code` is a valid place to write to.
        let _ = unsafe { GetExitCodeProcess(self.handle.raw(), &mut code) };
        code
    }

    /// Ends the process at once. Only used for processes of this app, and for
    /// programs that the user ends in quick settings or in an app's menu.
    pub fn terminate(&self, code: u32) -> Result<()> {
        // SAFETY: the handle has the terminate right.
        unsafe { TerminateProcess(self.handle.raw(), code) }
            .map_err(|e| format!("ending process {}: {e}", self.identity.pid))
    }
}

fn open(pid: u32, rights: PROCESS_ACCESS_RIGHTS) -> Option<Handle> {
    // SAFETY: plain numbers in, a new handle out.
    unsafe { OpenProcess(rights, false, pid) }.ok().map(Handle::new)
}

fn created(process: HANDLE) -> Option<u64> {
    let (mut created, mut other) = (FILETIME::default(), [FILETIME::default(); 3]);
    let [exit, kernel, user] = &mut other;
    // SAFETY: all four pointers are valid for writing.
    unsafe { GetProcessTimes(process, &mut created, exit, kernel, user) }.ok()?;
    Some((created.dwHighDateTime as u64) << 32 | created.dwLowDateTime as u64)
}

/// The identity of the running process.
pub fn current() -> ProcessIdentity {
    // SAFETY: returns a constant that means "this process" and needs no closing.
    let me = unsafe { GetCurrentProcess() };
    let created = created(me).expect("a process can always read its own creation time");
    ProcessIdentity { pid: std::process::id(), created }
}

/// Ends this process right away, without running any more code in it.
pub fn end_current(code: u32) -> ! {
    // SAFETY: ending our own process is always allowed.
    unsafe {
        let _ = TerminateProcess(GetCurrentProcess(), code);
    }
    std::process::abort()
}

/// The innermost job object of this process.
pub fn current_job() -> GuardJob {
    let mut in_job = BOOL(0);
    let mut limits = JOBOBJECT_BASIC_LIMIT_INFORMATION::default();
    // SAFETY: both results are valid for writing, and the size is the size of
    // the struct. A missing job handle means the job of this process.
    let asked = unsafe {
        IsProcessInJob(GetCurrentProcess(), None, &mut in_job).and_then(|()| {
            if !in_job.as_bool() {
                return Ok(());
            }
            QueryInformationJobObject(
                None,
                JobObjectBasicLimitInformation,
                (&raw mut limits).cast(),
                size_of_val(&limits) as u32,
                None,
            )
        })
    };
    match asked {
        Err(_) => GuardJob::Unknown,
        Ok(()) if !in_job.as_bool() => GuardJob::None,
        Ok(()) => GuardJob::Limits {
            leaving_allowed: limits.LimitFlags.contains(JOB_OBJECT_LIMIT_BREAKAWAY_OK),
            ends_with_owner: limits.LimitFlags.contains(JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE),
        },
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Job {
    /// Stay where the parent is.
    Inherit,
    /// Leave the parent's jobs as far as Windows allows it.
    Leave,
}

/// Starts a program that doesn't inherit any of our handles.
pub fn start<S: AsRef<str>>(program: &Path, args: &[S], job: Job) -> Result<Process> {
    let program_text = program.to_str().ok_or("the program path is not valid text")?;
    let line = command_line(program_text, args);
    let folder = program.parent().and_then(Path::to_str).unwrap_or(".");

    let run = |flags: PROCESS_CREATION_FLAGS| {
        let program = wide(program_text);
        let mut line = wide(&line); // Windows may write into this buffer.
        let folder = wide(folder);
        let startup = STARTUPINFOW { cb: size_of::<STARTUPINFOW>() as u32, ..Default::default() };
        let mut info = PROCESS_INFORMATION::default();
        // SAFETY: all strings end with a zero and outlive the call, `line` is
        // writable, and both structs are valid for the duration of the call.
        unsafe {
            CreateProcessW(
                PCWSTR(program.as_ptr()),
                Some(PWSTR(line.as_mut_ptr())),
                None,
                None,
                false,
                flags,
                None,
                PCWSTR(folder.as_ptr()),
                &startup,
                &mut info,
            )
        }
        .map(|()| info)
    };

    let info = match job {
        Job::Inherit => run(CREATE_NO_WINDOW),
        Job::Leave => match run(CREATE_NO_WINDOW | CREATE_BREAKAWAY_FROM_JOB) {
            // The job doesn't allow leaving. Start anyway; the guard reports it.
            Err(e) if e.code() == ERROR_ACCESS_DENIED.to_hresult() => run(CREATE_NO_WINDOW),
            other => other,
        },
    }
    .map_err(|e| format!("starting {program_text}: {e}"))?;

    drop(Handle::new(info.hThread));
    let handle = Handle::new(info.hProcess);
    let created = created(handle.raw()).ok_or("reading the creation time")?;
    Ok(Process { handle, identity: ProcessIdentity { pid: info.dwProcessId, created } })
}

/// Running programs with this file name, with their full path.
pub fn find(exe_name: &str) -> Vec<(Process, PathBuf)> {
    let same = |(_, name): &(u32, String)| name.eq_ignore_ascii_case(exe_name);
    all().into_iter().filter(same).filter_map(|(pid, _)| with_path(pid)).collect()
}

/// The id and file name of every process.
pub fn all() -> Vec<(u32, String)> {
    // SAFETY: plain numbers in, a new handle out.
    let Ok(snapshot) = (unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) }) else {
        return vec![];
    };
    let snapshot = Handle::new(snapshot);
    let mut entry =
        PROCESSENTRY32W { dwSize: size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
    let mut found = Vec::new();
    // SAFETY: the snapshot is open and `entry` has its size filled in.
    let mut more = unsafe { Process32FirstW(snapshot.raw(), &mut entry) }.is_ok();
    while more {
        let end = entry.szExeFile.iter().position(|c| *c == 0).unwrap_or(entry.szExeFile.len());
        let name = String::from_utf16_lossy(&entry.szExeFile[..end]);
        found.push((entry.th32ProcessID, name));
        // SAFETY: as above.
        more = unsafe { Process32NextW(snapshot.raw(), &mut entry) }.is_ok();
    }
    found
}

fn with_path(pid: u32) -> Option<(Process, PathBuf)> {
    // No terminate right: these can be other people's programs.
    let handle = open(pid, PROCESS_SYNCHRONIZE | PROCESS_QUERY_LIMITED_INFORMATION)?;
    let mut buffer = [0u16; 1024];
    let mut length = buffer.len() as u32;
    // SAFETY: `buffer` is writable and `length` holds its size.
    unsafe {
        QueryFullProcessImageNameW(
            handle.raw(),
            PROCESS_NAME_WIN32,
            PWSTR(buffer.as_mut_ptr()),
            &mut length,
        )
    }
    .ok()?;
    let path = PathBuf::from(String::from_utf16(&buffer[..length as usize]).ok()?);
    let identity = ProcessIdentity { pid, created: created(handle.raw())? };
    Some((Process { handle, identity }, path))
}
