//! A memory dump of the process when an exception nobody handles is about
//! to end it, next to the crash log, so a crash can be studied in a
//! debugger (WinDbg, Visual Studio) and not from its registers alone.
//!
//! `LARP_CRASH_DUMP`:
//! - unset or `small` (the default): threads and their stacks, the memory
//!   their registers and stacks point at, the modules' data sections (the
//!   title's globals among them) and the address space's layout. About
//!   250 MB on 1.0.2.1 in the world.
//! - `full`: all of the process's memory, as large as the process (often
//!   over 10 GB).
//! - `0`: none.
//!
//! The dump is written from outside the process. `MiniDumpWriteDump`
//! called on its own process stops the other threads while it reads them,
//! and it needs locks of the process (the loader's, the process heap's) as
//! it goes: when one of the stopped threads held one, the dump never ended,
//! nothing was resumed, and the faulting thread's bounded wait could not
//! end it either, as that thread was stopped too (a crash at the title's
//! streaming check left the game frozen for minutes with a 0-byte
//! `.dmp.part`). Microsoft's documentation of the function says to call it
//! from another process wherever possible for that reason. So:
//!
//! - A thread of its own, `larp-crash-dump`, is made when the crash log is
//!   set up ([`prepare`]) and parked until a crash wakes it, along with
//!   what the helper needs that can be known then (this program's path,
//!   the folder). At crash time the faulting thread only copies the
//!   exception, wakes it and waits a bounded time ([`Kind::fault_wait_ms`]):
//!   it starts no thread, allocates nothing and takes no lock it can wait on.
//!   The dump thread's stack is committed as it starts ([`precommit_stack`]):
//!   a crash at the system's commit limit could not grow it page by page.
//! - That thread starts the helper, this same program with a subcommand
//!   (`larp crash-dump kind=… pid=… thread=… pointers=… out=…`, see
//!   [`crash_dump_helper`]), with no handles inherited, and waits for it a
//!   bounded time. The helper opens the crashed process, reads the
//!   exception through pointers to a copy the dump thread made for it
//!   ([`Handed`]: the faulting thread's own are gone once its wait ends,
//!   which can be before the helper reads them) and writes the dump.
//!   Nothing of ours is stopped while the helper starts, so a lock another
//!   thread holds is let go; while the dump is written all of our threads
//!   may be stopped, and the helper needs none of our locks.
//! - The helper serves only another instance of this same program (by its
//!   full path), never this process or any other program's.
//! - The helper gives up after [`Kind::wait_ms`] and then ends the crashed
//!   process itself, with the exception's code: if it was the one keeping
//!   our threads stopped, none of them could end it. It starts no dump it
//!   could not end that way: without a handle to end the crashed process
//!   with, or a thread to keep the limit, it fails before it stops anything.
//!
//! The dump is written as `….dmp.part` and named `….dmp` only once the helper
//! ended saying it is whole ([`settle`]), so a process ended while writing
//! (the title's watchdog, during a long `full` dump) leaves no cut-off file
//! that looks like a dump. The newest [`KEEP`] completed dumps are kept.
//! Interrupted writes can leave parts behind, and so does a dump the helper
//! said is whole whose file could not be looked at. Then the faulting thread goes
//! on to the title's filter and the system's end of the process, as it did
//! before.
//!
//! The dump is written inside the process, by the parked thread, as before
//! this was moved out, when `LARP_CRASH_DUMP_INSIDE=1` asks for it, under
//! Wine (its `MiniDumpWriteDump` of another process is not known to work
//! there), or when the helper cannot be started. That way keeps the risk
//! described above: a dump that never ends can hang the process. Chosen
//! from the start (the switch, Wine), it also keeps the faulting thread's
//! wait as it was before there was a helper ([`Kind::fault_wait_ms`]).

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::{Mutex, OnceLock};

use windows_sys::Win32::Foundation::{
    CloseHandle, ERROR_ACCESS_DENIED, ERROR_INVALID_PARAMETER, ERROR_TIMEOUT, GetLastError, HANDLE, WAIT_OBJECT_0,
    WAIT_TIMEOUT,
};

use windows_sys::Win32::System::Diagnostics::Debug::{
    CONTEXT, EXCEPTION_POINTERS, EXCEPTION_RECORD, MINIDUMP_EXCEPTION_INFORMATION, MINIDUMP_TYPE, MiniDumpWithDataSegs,
    MiniDumpWithFullMemory, MiniDumpWithFullMemoryInfo, MiniDumpWithHandleData,
    MiniDumpWithIndirectlyReferencedMemory, MiniDumpWithThreadInfo, MiniDumpWithUnloadedModules,
    MiniDumpWriteDump, ReadProcessMemory,
};
use windows_sys::Win32::System::Threading::{
    CREATE_NO_WINDOW, CreateEventW, CreateProcessW, GetCurrentProcess, GetCurrentProcessId, GetCurrentThreadId,
    GetExitCodeProcess, INFINITE, OpenProcess, PROCESS_DUP_HANDLE, PROCESS_INFORMATION, PROCESS_QUERY_INFORMATION,
    PROCESS_NAME_WIN32, PROCESS_TERMINATE, PROCESS_VM_READ, QueryFullProcessImageNameW, STARTUPINFOW, SetEvent, SetThreadStackGuarantee, TerminateProcess, WaitForSingleObject,
};

/// Dumps kept in the folder; the oldest beyond these are deleted.
const KEEP: usize = 3;
/// The file names' start, to find our dumps among other files.
const PREFIX: &str = "crash-";
/// A dump being written, until it is whole.
const PART: &str = ".part";
/// The dump thread's stack.
const STACK: usize = 1 << 20;
/// The helper's subcommand (`apps/larp`'s `crash-dump`).
const SUBCOMMAND: &str = "crash-dump";
/// How much longer than the helper's own limit the dump thread waits for
/// the helper, and the faulting thread for the dump thread: each gives the
/// one it waits for time to end on its own first.
const HELPER_SLACK_MS: u32 = 30 * 1000;
const FAULT_SLACK_MS: u32 = 60 * 1000;
/// The dump thread's stack committed as it starts, well inside [`STACK`]:
/// what `MiniDumpWriteDump` and the file calls around it use, with room.
const PRECOMMIT_STACK: usize = 512 << 10;
/// The host's page: the step [`precommit_stack`] touches the stack in.
const STACK_PAGE: usize = 4096;
/// The stack kept for the dump thread's own stack-overflow handling.
const STACK_GUARANTEE: u32 = 64 << 10;

/// What `LARP_CRASH_DUMP` asks for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Kind {
    Off,
    Small,
    Full,
}

impl Kind {
    /// From the variable's value; anything unknown is the default.
    pub(crate) fn parse(value: Option<&str>) -> Kind {
        match value.map(str::trim).map(str::to_ascii_lowercase).as_deref() {
            Some("0" | "off" | "none") => Kind::Off,
            Some("full") => Kind::Full,
            _ => Kind::Small,
        }
    }

    /// How long a dump may take: a `small` one took seconds on a real
    /// crash, a `full` one of a large process minutes; a lock the crash left
    /// held is never freed, so neither waits forever. The helper's limit.
    fn wait_ms(self) -> u32 {
        match self {
            Kind::Full => 20 * 60 * 1000,
            _ => 2 * 60 * 1000,
        }
    }

    /// How long the faulting thread waits for the dump thread. With a
    /// helper (`outside`), longer than the dump thread waits for the
    /// helper, so that each ends on its own first. With the dump written in
    /// the process from the start (`LARP_CRASH_DUMP_INSIDE`, Wine) nobody
    /// waits for anybody else, and the wait is what it was before there was
    /// a helper: the dump's own limit. (A helper that did not start leaves
    /// the longer wait: that dump, written in the process after all, is
    /// given a minute more than those.)
    fn fault_wait_ms(self, outside: bool) -> u32 {
        if outside { self.wait_ms() + FAULT_SLACK_MS } else { self.wait_ms() }
    }

    /// The word the helper's command line gives it in.
    fn word(self) -> &'static str {
        match self {
            Kind::Full => "full",
            _ => "small",
        }
    }

    fn from_env() -> Kind {
        Kind::parse(std::env::var("LARP_CRASH_DUMP").ok().as_deref())
    }

    fn flags(self) -> MINIDUMP_TYPE {
        let common = MiniDumpWithThreadInfo
            | MiniDumpWithUnloadedModules
            | MiniDumpWithHandleData
            | MiniDumpWithFullMemoryInfo;
        match self {
            Kind::Full => common | MiniDumpWithFullMemory,
            _ => common | MiniDumpWithDataSegs | MiniDumpWithIndirectlyReferencedMemory,
        }
    }
}

/// A Win32 event, auto-reset; never closed (it lives for the process).
#[derive(Clone, Copy)]
struct Event(HANDLE);
// SAFETY: an event handle may be used from any thread.
unsafe impl Send for Event {}
// SAFETY: as above.
unsafe impl Sync for Event {}

impl Event {
    fn new() -> Result<Event, String> {
        // SAFETY: no name, no security attributes: a fresh unnamed event.
        let handle = unsafe { CreateEventW(std::ptr::null(), 0, 0, std::ptr::null()) };
        if handle.is_null() {
            return Err(format!("CreateEventW: {}", std::io::Error::last_os_error()));
        }
        Ok(Event(handle))
    }

    fn set(self) {
        // SAFETY: our own live event.
        unsafe { SetEvent(self.0) };
    }

    /// Waits at most `ms` for it to be set.
    fn wait(self, ms: u32) -> Waited {
        // SAFETY: as above.
        let returned = unsafe { WaitForSingleObject(self.0, ms) };
        waited(returned, last_error())
    }
}

/// How a wait ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Waited {
    /// What was waited for happened within the time.
    Done,
    /// The time ran out first.
    Expired,
    /// The wait itself failed, with this Windows error. Nothing is known
    /// then of what was waited for, least of all that its time ran out.
    Failed(u32),
}

/// What `WaitForSingleObject` returned, read. `error` is the thread's last
/// error after the call; it counts only when the wait failed.
fn waited(returned: u32, error: u32) -> Waited {
    match returned {
        WAIT_OBJECT_0 => Waited::Done,
        WAIT_TIMEOUT => Waited::Expired,
        // `WAIT_FAILED`: an event or a process gives nothing else.
        _ => Waited::Failed(error),
    }
}

/// The filter may return before the worker runs. Keep only the primary
/// exception and fixed-size context, never pointers into the filter's stack,
/// not even as a number for the helper: the faulting thread's wait can end
/// before the dump thread takes the request, or while the helper is at work.
#[derive(Default)]
struct Snapshot {
    thread: u32,
    present: bool,
    record: EXCEPTION_RECORD,
    context: CONTEXT,
}

// SAFETY: the chain is detached before publication. ExceptionAddress is
// diagnostic data only. No raw pointer is dereferenced across threads.
unsafe impl Send for Snapshot {}

/// What the helper reads out of this process: the exception's pair of
/// pointers and the two records they point at, copies of the faulting
/// thread's. Each helper is given one of its own, never freed and never
/// written again, so that what it reads is the exception whichever wait
/// ends first and whatever is asked of the dump thread next, for as long
/// as this process lives. (The faulting thread's wait and the helper's
/// limit start at different times: a helper slow to start is still at work
/// when the faulting thread has gone on and its stack is used again.)
#[repr(C)]
struct Handed {
    pointers: EXCEPTION_POINTERS,
    record: EXCEPTION_RECORD,
    context: CONTEXT,
}

impl Snapshot {
    /// The address in this process of the exception's pointers for a
    /// helper ([`Handed`]), or 0 if there was no exception. Allocates: for
    /// the dump thread, not the faulting one.
    fn hand_over(&self) -> usize {
        if !self.present {
            return 0;
        }
        let handed = Box::leak(Box::new(Handed {
            pointers: EXCEPTION_POINTERS { ExceptionRecord: std::ptr::null_mut(), ContextRecord: std::ptr::null_mut() },
            record: self.record,
            context: self.context,
        }));
        // Only once it is where it stays: it points into itself.
        handed.pointers = EXCEPTION_POINTERS {
            ExceptionRecord: &raw mut handed.record,
            ContextRecord: &raw mut handed.context,
        };
        &raw const handed.pointers as usize
    }
}

/// How the dump thread starts the helper: what is known before a crash.
struct Helper {
    /// The program, NUL-terminated (`lpApplicationName`).
    program: Vec<u16>,
    /// The command line up to the subcommand: the quoted program (and, in
    /// the tests, the test harness's words).
    lead: String,
}

impl Helper {
    /// This program, unless `LARP_CRASH_DUMP_INSIDE=1` or Wine keeps the
    /// dump inside the process (see the module's documentation).
    fn choose() -> Option<Helper> {
        if larp_core::switch::on("LARP_CRASH_DUMP_INSIDE") || larp_core::wine::on_wine() {
            return None;
        }
        let exe = std::env::current_exe().ok()?;
        let mut lead = String::new();
        quote(exe.to_str()?, &mut lead);
        Some(Helper::new(&exe, lead))
    }

    fn new(program: &Path, lead: String) -> Helper {
        use std::os::windows::ffi::OsStrExt;
        Helper { program: program.as_os_str().encode_wide().chain([0]).collect(), lead }
    }

    /// Has the helper write the dump of the exception at `pointers` (an
    /// address in this process, or 0) on thread `thread` into `folder` and
    /// waits for it a bounded time. The outer error: the helper did not
    /// start (the dump is then written in this process).
    fn dump(&self, folder: &Path, kind: Kind, thread: u32, pointers: usize) -> Result<Result<(PathBuf, u64), String>, String> {
        // SAFETY: no arguments.
        let pid = unsafe { GetCurrentProcessId() };
        let (path, part) = names(folder, now(), pid);
        let out = part.to_str().ok_or("the dump folder's path is not Unicode")?;
        let line = command_line(&self.lead, kind, pid, thread, pointers, out);
        let mut line: Vec<u16> = line.encode_utf16().chain([0]).collect();
        // SAFETY: plain data, for which all zeros is a value.
        let mut startup: STARTUPINFOW = unsafe { std::mem::zeroed() };
        startup.cb = size_of::<STARTUPINFOW>() as u32;
        // SAFETY: as above.
        let mut started: PROCESS_INFORMATION = unsafe { std::mem::zeroed() };
        // SAFETY: a NUL-terminated program and a writable NUL-terminated
        // command line; no handle is inherited, the environment and the
        // folder are this process's.
        let ok = unsafe {
            CreateProcessW(
                self.program.as_ptr(),
                line.as_mut_ptr(),
                std::ptr::null(),
                std::ptr::null(),
                0,
                CREATE_NO_WINDOW,
                std::ptr::null(),
                std::ptr::null(),
                &startup,
                &mut started,
            )
        } != 0;
        if !ok {
            return Err(format!("CreateProcessW: {}", std::io::Error::last_os_error()));
        }
        let limit = kind.wait_ms() + HELPER_SLACK_MS;
        // SAFETY: the handles CreateProcessW gave, each closed once.
        let ended = unsafe {
            CloseHandle(started.hThread);
            let returned = WaitForSingleObject(started.hProcess, limit);
            let ended = Ended::of(waited(returned, last_error()), || {
                let mut code = 0;
                if GetExitCodeProcess(started.hProcess, &mut code) != 0 { Ok(code) } else { Err(last_error()) }
            });
            CloseHandle(started.hProcess);
            ended
        };
        let size = std::fs::metadata(&part).map(|m| m.len());
        Ok(apply(settle(ended, size, limit / 1000), &part, &path, folder))
    }
}

/// Does to the helper's `part` in `folder` what [`settle`] decided: the
/// dump (`path`) and its size, or why there is none.
fn apply(settled: Settle, part: &Path, path: &Path, folder: &Path) -> Result<(PathBuf, u64), String> {
    match settled {
        Settle::Rename(size) => std::fs::rename(part, path)
            .map_err(|e| format!("{} to {}: {e}", part.display(), path.display()))
            .map(|()| {
                prune(folder, KEEP);
                (path.to_path_buf(), size)
            }),
        Settle::Remove(why) => {
            let _ = std::fs::remove_file(part);
            Err(why)
        }
        Settle::Leave(why) => Err(why),
        Settle::Keep(why) => Err(format!("{why}; kept as {}", part.display())),
    }
}

/// What the dump thread knows of the helper once it waited for it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Ended {
    /// It ended, with this exit code.
    Exit(u32),
    /// It was still running when the wait's time ran out.
    Running,
    /// Not known: the wait, or reading the exit code, failed, with this
    /// Windows error. That is not a dump that took too long.
    Unknown(u32),
}

impl Ended {
    /// From how the wait for the helper's process ended and, only if it
    /// ended, what reading its exit code gives (the code, or the Windows
    /// error).
    fn of(waited: Waited, exit_code: impl FnOnce() -> Result<u32, u32>) -> Ended {
        match waited {
            Waited::Done => match exit_code() {
                Ok(code) => Ended::Exit(code),
                Err(error) => Ended::Unknown(error),
            },
            Waited::Expired => Ended::Running,
            Waited::Failed(error) => Ended::Unknown(error),
        }
    }
}

/// What becomes of the helper's `.part` once it was waited for.
#[derive(Debug, PartialEq, Eq)]
enum Settle {
    /// Whole: named `.dmp` (its size).
    Rename(u64),
    /// Not whole: deleted, and why.
    Remove(String),
    /// The helper may still be writing it: left alone, and why.
    Leave(String),
    /// The helper said it is whole, but the file could not be looked at:
    /// kept under its `.part` name (it may well be a dump), and why.
    Keep(String),
}

/// The `.part` is a dump only when the helper ended saying so (exit code
/// 0) and left a file with something in it. `ended`: what is known of the
/// helper after a wait of `waited_s`; `size`: the part's size, or why it
/// could not be read. Only "no such file" means there is none: any other
/// error says nothing of the file (a lookup can fail for a moment under a
/// scanner or on a network drive), and a dump of hundreds of megabytes is
/// not deleted on it.
fn settle(ended: Ended, size: std::io::Result<u64>, waited_s: u32) -> Settle {
    match (ended, size) {
        (Ended::Running, _) => Settle::Leave(format!(
            "the dump was not written within {waited_s} s; its helper was left to finish if it can"
        )),
        (Ended::Unknown(error), _) => Settle::Leave(format!(
            "the dump's helper could not be waited for: {}; it and its file were left as they are",
            std::io::Error::from_raw_os_error(error as i32)
        )),
        (Ended::Exit(0), Ok(size)) if size > 0 => Settle::Rename(size),
        (Ended::Exit(0), Ok(_)) => Settle::Remove("the dump's helper ended without a file".into()),
        (Ended::Exit(0), Err(e)) if e.kind() == std::io::ErrorKind::NotFound => {
            Settle::Remove("the dump's helper ended without a file".into())
        }
        (Ended::Exit(0), Err(e)) => Settle::Keep(format!(
            "the dump's helper ended saying the dump is whole, but its file could not be looked at ({e})"
        )),
        (Ended::Exit(code), _) => Settle::Remove(format!(
            "the dump's helper failed: {} ({code:#x})",
            std::io::Error::from_raw_os_error(code as i32)
        )),
    }
}

/// `arg` as one word of a Windows command line (the rules programs built
/// with Microsoft's C runtime, and Rust's, split by), appended to `out`.
fn quote(arg: &str, out: &mut String) {
    if !arg.is_empty() && !arg.contains([' ', '\t', '"']) {
        out.push_str(arg);
        return;
    }
    out.push('"');
    let mut backslashes = 0;
    for c in arg.chars() {
        if c == '\\' {
            backslashes += 1;
            continue;
        }
        let doubled = if c == '"' { 2 * backslashes + 1 } else { backslashes };
        out.extend(std::iter::repeat_n('\\', doubled));
        out.push(c);
        backslashes = 0;
    }
    out.extend(std::iter::repeat_n('\\', 2 * backslashes));
    out.push('"');
}

/// The helper's command line: `lead`, the subcommand, and its words.
fn command_line(lead: &str, kind: Kind, pid: u32, thread: u32, pointers: usize, out: &str) -> String {
    let mut line = format!(
        "{lead} {SUBCOMMAND} kind={} pid={pid} thread={thread} pointers={pointers:#x} ",
        kind.word()
    );
    quote(&format!("out={out}"), &mut line);
    line
}

/// What the helper is asked to do.
#[derive(Debug, PartialEq, Eq)]
struct Request {
    kind: Kind,
    pid: u32,
    thread: u32,
    /// The crashed process's `EXCEPTION_POINTERS`, or 0.
    pointers: usize,
    out: PathBuf,
}

/// The helper's words (after the subcommand), as [`command_line`] writes them.
fn parse_request(words: &[OsString]) -> Result<Request, String> {
    let (mut kind, mut pid, mut thread, mut pointers, mut out) = (None, None, None, None, None);
    for word in words {
        let word = word.to_str().ok_or_else(|| format!("{word:?} is not Unicode"))?;
        let (key, value) = word.split_once('=').ok_or_else(|| format!("{word:?} is not key=value"))?;
        let bad = |e: std::num::ParseIntError| format!("{word:?}: {e}");
        match key {
            "kind" => {
                kind = Some(match value {
                    "small" => Kind::Small,
                    "full" => Kind::Full,
                    _ => return Err(format!("{word:?}: small or full")),
                })
            }
            "pid" => pid = Some(value.parse::<u32>().map_err(bad)?),
            "thread" => thread = Some(value.parse::<u32>().map_err(bad)?),
            "pointers" => {
                let hex = value.strip_prefix("0x").ok_or_else(|| format!("{word:?}: not 0x…"))?;
                pointers = Some(usize::from_str_radix(hex, 16).map_err(bad)?);
            }
            // The file is created or emptied: only ever one of ours.
            "out" if value.ends_with(&format!(".dmp{PART}")) => out = Some(PathBuf::from(value)),
            _ => return Err(format!("{word:?} is not asked for")),
        }
    }
    let missing = |what: &str| format!("no {what}=");
    Ok(Request {
        kind: kind.ok_or_else(|| missing("kind"))?,
        pid: pid.ok_or_else(|| missing("pid"))?,
        thread: thread.ok_or_else(|| missing("thread"))?,
        pointers: pointers.ok_or_else(|| missing("pointers"))?,
        out: out.ok_or_else(|| missing("out"))?,
    })
}

/// `larp crash-dump …` (hidden): writes the dump a crashed larp process
/// asked for ([`command_line`]'s words, after the subcommand). The exit
/// code is 0 for a whole dump, else the Windows error (an `HRESULT` for
/// `MiniDumpWriteDump`'s own failures; past its limit, [`expiry_code`]'s).
/// Loads nothing of the game.
pub fn crash_dump_helper(words: &[OsString]) -> i32 {
    match parse_request(words) {
        // SAFETY: a request as the crashed process wrote it.
        Ok(request) => unsafe { dump_process(&request) as i32 },
        Err(why) => {
            eprintln!("larp {SUBCOMMAND}: {why}");
            ERROR_INVALID_PARAMETER as i32
        }
    }
}

/// A process handle, to end the crashed process from the helper's deadline.
struct Owned(HANDLE);
// SAFETY: a process handle may be used from any thread.
unsafe impl Send for Owned {}

/// Writes the dump `request` asks for from this, another, process; 0 or
/// the Windows error.
///
/// # Safety
/// `request.pointers` is 0 or the address of the exception's pointers in
/// the process `request.pid` (they are read from there, not here).
unsafe fn dump_process(request: &Request) -> u32 {
    use std::os::windows::io::AsRawHandle;
    // SAFETY: no arguments.
    if request.pid == unsafe { GetCurrentProcessId() } {
        return ERROR_ACCESS_DENIED;
    }
    // SAFETY: plain calls; a null handle is checked.
    let process = unsafe {
        OpenProcess(PROCESS_QUERY_INFORMATION | PROCESS_VM_READ | PROCESS_DUP_HANDLE, 0, request.pid)
    };
    if process.is_null() {
        return last_error();
    }
    // Only another instance of this program is served: the helper reads
    // and may end the process it is given, which must not be just any.
    // SAFETY: `process` has PROCESS_QUERY_INFORMATION.
    let theirs = unsafe { image_path(process) };
    let ours = std::env::current_exe().ok();
    if !same_program(theirs.as_deref(), ours.as_deref()) {
        // SAFETY: our handle, closed once.
        unsafe { CloseHandle(process) };
        return ERROR_ACCESS_DENIED;
    }
    // The deadline: past it, the crashed process is ended, with its
    // exception's code (the end it was on its way to), and so is this one.
    // Its threads may be stopped by the dump that is not ending, and then
    // nothing but this can end it. So with no way to end it no dump is
    // started: ending only this process would leave it stopped for good.
    // SAFETY: as above; a null handle is checked.
    let stop = Owned(unsafe { OpenProcess(PROCESS_TERMINATE, 0, request.pid) });
    if stop.0.is_null() {
        let error = last_error();
        // SAFETY: our handle, closed once.
        unsafe { CloseHandle(process) };
        return error.max(1);
    }
    // SAFETY: `process` may read the crashed process's memory.
    let code = unsafe { exception_code(process, request.pointers) }.unwrap_or(ERROR_TIMEOUT);
    // The deadline's thread waits on a channel, a wait that cannot fail.
    // This end is dropped when the dump ended, or when this function
    // returns any other way; only a wait that ran its whole time is the
    // deadline passed ([`expired`]).
    let (written, dump) = std::sync::mpsc::channel::<()>();
    let limit = std::time::Duration::from_millis(request.kind.wait_ms().into());
    let deadline = std::thread::Builder::new().name("larp-dump-deadline".into()).spawn(move || {
        let stop = stop;
        if expired(dump.recv_timeout(limit)) {
            // SAFETY: our own handle, not null; then this process.
            unsafe {
                let stopped = if TerminateProcess(stop.0, code) != 0 { Ok(()) } else { Err(last_error()) };
                TerminateProcess(GetCurrentProcess(), expiry_code(stopped));
            }
        }
    });
    if let Err(e) = deadline {
        // No thread to keep the deadline: no dump either.
        // SAFETY: our handle, closed once.
        unsafe { CloseHandle(process) };
        return e.raw_os_error().map_or(1, |e| (e as u32).max(1));
    }
    let file = match std::fs::File::create(&request.out) {
        Ok(file) => file,
        Err(e) => return e.raw_os_error().map_or(1, |e| e as u32),
    };
    let exception = MINIDUMP_EXCEPTION_INFORMATION {
        ThreadId: request.thread,
        ExceptionPointers: request.pointers as *mut EXCEPTION_POINTERS,
        // The pointers are the crashed process's, read from there.
        ClientPointers: 1,
    };
    // SAFETY: a handle with the access the function asks for, an open
    // file, and the exception's pointers in the dumped process, which the
    // caller vouches for.
    let ok = unsafe {
        MiniDumpWriteDump(
            process,
            request.pid,
            file.as_raw_handle(),
            request.kind.flags(),
            if request.pointers == 0 { std::ptr::null() } else { &exception },
            std::ptr::null(),
            std::ptr::null(),
        )
    } != 0;
    let error = last_error();
    // The dump ended: the deadline's thread stands down.
    drop(written);
    drop(file);
    // SAFETY: our handle, closed once.
    unsafe { CloseHandle(process) };
    if ok {
        0
    } else {
        let _ = std::fs::remove_file(&request.out);
        error.max(1)
    }
}

/// Whether the wait of the helper's deadline ran its whole time. Only then
/// are the crashed process and the helper ended: a wait that ended any
/// other way (the dump ended, or the function writing it returned without
/// saying so) is not a dump that took too long.
fn expired(waited: Result<(), std::sync::mpsc::RecvTimeoutError>) -> bool {
    matches!(waited, Err(std::sync::mpsc::RecvTimeoutError::Timeout))
}

/// The helper's exit code once its deadline passed: `ERROR_TIMEOUT` when
/// it ended the crashed process, else the Windows error of ending it (a
/// process already on its way out refuses with `ERROR_ACCESS_DENIED`). A
/// crashed process that still runs then logs that error, and not a timeout
/// that would have ended it.
fn expiry_code(stopped: Result<(), u32>) -> u32 {
    match stopped {
        Ok(()) => ERROR_TIMEOUT,
        Err(error) => error.max(1),
    }
}

/// The full path of `process`'s program.
///
/// # Safety
/// `process` has `PROCESS_QUERY_INFORMATION` (or the limited form).
unsafe fn image_path(process: HANDLE) -> Option<PathBuf> {
    use std::os::windows::ffi::OsStringExt;
    let mut buf = vec![0u16; 32 * 1024];
    let mut len = buf.len() as u32;
    // SAFETY: a buffer of `len` units, its length passed in and out.
    let ok = unsafe { QueryFullProcessImageNameW(process, PROCESS_NAME_WIN32, buf.as_mut_ptr(), &mut len) } != 0;
    (ok && len > 0).then(|| PathBuf::from(OsString::from_wide(&buf[..(len as usize).min(buf.len())])))
}

/// Whether two programs' full paths name the same file: compared as they
/// are, ignoring case (no canonicalizing, which fails on some drives).
/// An unknown path is never the same.
fn same_program(theirs: Option<&Path>, ours: Option<&Path>) -> bool {
    match (theirs.and_then(Path::to_str), ours.and_then(Path::to_str)) {
        (Some(a), Some(b)) => !a.is_empty() && a.to_lowercase() == b.to_lowercase(),
        _ => false,
    }
}

/// The calling thread's last Windows error.
fn last_error() -> u32 {
    // SAFETY: no arguments.
    unsafe { GetLastError() }
}

/// The code of the exception whose pointers are at `pointers` in `process`.
///
/// # Safety
/// `process` has `PROCESS_VM_READ`.
unsafe fn exception_code(process: HANDLE, pointers: usize) -> Option<u32> {
    /// Reads a `T` at `at` of `process`.
    unsafe fn read<T>(process: HANDLE, at: usize) -> Option<T> {
        let mut value = std::mem::MaybeUninit::<T>::uninit();
        let mut got = 0;
        // SAFETY: reads into our own buffer of `T`'s size; a short read is refused.
        let ok = unsafe {
            ReadProcessMemory(process, at as *const _, value.as_mut_ptr().cast(), size_of::<T>(), &mut got)
        } != 0;
        // SAFETY: all of `T` was read, and `T` here is plain data.
        (ok && got == size_of::<T>()).then(|| unsafe { value.assume_init() })
    }
    if pointers == 0 {
        return None;
    }
    // SAFETY: plain data, read from the other process.
    let pair: EXCEPTION_POINTERS = unsafe { read(process, pointers) }?;
    // SAFETY: as above.
    let record: EXCEPTION_RECORD = unsafe { read(process, pair.ExceptionRecord as usize) }?;
    Some(record.ExceptionCode as u32)
}

/// The parked dump thread and what passes between it and the faulting one.
struct Worker {
    kind: Kind,
    /// Whether a helper was chosen to write the dump from outside.
    outside: bool,
    /// Set by the faulting thread: write the dump.
    ask: Event,
    /// Set by the dump thread: written, or not.
    done: Event,
    request: Mutex<Snapshot>,
    result: Mutex<Option<Result<(PathBuf, u64), String>>>,
}

impl Worker {
    fn new(kind: Kind) -> Result<Self, String> {
        Ok(Self {
            kind,
            outside: false,
            ask: Event::new()?,
            done: Event::new()?,
            request: Mutex::default(),
            result: Mutex::new(None),
        })
    }

    /// Makes the dump thread for `folder`, parked until [`Worker::dump_outcome`];
    /// it has `helper` write the dump, or writes it itself if there is none
    /// or it does not start. Never freed: it lives for the process.
    fn start(folder: PathBuf, kind: Kind, helper: Option<Helper>) -> Result<&'static Worker, String> {
        let worker: &'static Worker =
            Box::leak(Box::new(Worker { outside: helper.is_some(), ..Worker::new(kind)? }));
        std::thread::Builder::new()
            .name("larp-crash-dump".into())
            .stack_size(STACK)
            .spawn(move || {
                guarantee_stack();
                precommit_stack();
                loop {
                    if worker.ask.wait(INFINITE) != Waited::Done {
                        return;
                    }
                    let mut saved = worker.take_request();
                    let outside = helper.as_ref().map(|h| h.dump(&folder, worker.kind, saved.thread, saved.hand_over()));
                    let result = match outside {
                        Some(Ok(result)) => result,
                        not_started => {
                            let pointers = EXCEPTION_POINTERS {
                                ExceptionRecord: &mut saved.record,
                                ContextRecord: &mut saved.context,
                            };
                            let info = if saved.present { &raw const pointers } else { std::ptr::null() };
                            // SAFETY: both records and the pointer pair live on this
                            // worker's stack until the synchronous dump call returns.
                            let result = unsafe { write_to(&folder, worker.kind, saved.thread, info) };
                            match not_started {
                                Some(Err(why)) => result.map_err(|e| format!("{e} (written in the process: no helper: {why})")),
                                _ => result,
                            }
                        }
                    };
                    *worker.result.lock().unwrap_or_else(|e| e.into_inner()) = Some(result);
                    worker.done.set();
                }
            })
            .map_err(|e| format!("no thread for the dump: {e}"))?;
        Ok(worker)
    }

    fn take_request(&self) -> Snapshot {
        std::mem::take(&mut *self.request.lock().unwrap_or_else(|e| e.into_inner()))
    }

    /// Outcome of one dump attempt: written, timed out (the worker is still
    /// running and left to finish if it can), or failed outright.
    ///
    /// # Safety
    /// `info` and both records are null or readable until this returns.
    unsafe fn dump_outcome(&self, thread: u32, info: *const EXCEPTION_POINTERS, wait_ms: u32) -> DumpOutcome {
        // SAFETY: forwarded from the caller.
        if let Err(why) = unsafe { self.post(thread, info) } {
            return DumpOutcome::Failed(why);
        }
        self.collect(wait_ms)
    }

    /// The first half of [`Worker::dump_outcome`]: copies the exception and
    /// wakes the dump thread. Nothing of `info` is kept but the copy.
    ///
    /// # Safety
    /// `info` and both records are null or readable until this returns.
    unsafe fn post(&self, thread: u32, info: *const EXCEPTION_POINTERS) -> Result<(), String> {
        {
            let mut saved = self.request.try_lock().map_err(|_| "dump request busy")?;
            saved.thread = thread;
            // SAFETY: the caller keeps the exception and records readable
            // during this copy. No borrowed data survives the lock release.
            if let Some(pair) = unsafe { info.as_ref() }
                && !pair.ExceptionRecord.is_null() && !pair.ContextRecord.is_null()
            {
                // SAFETY: both non-null records are valid by the contract above.
                unsafe {
                    saved.record = *pair.ExceptionRecord;
                    saved.context = *pair.ContextRecord;
                }
                saved.record.ExceptionRecord = std::ptr::null_mut();
                // The optional x64 XSTATE area follows CONTEXT and was not copied.
                #[cfg(target_arch = "x86_64")]
                { saved.context.ContextFlags &= !0x40; }
                saved.present = true;
            }
        }
        self.ask.set();
        Ok(())
    }

    /// The second half of [`Worker::dump_outcome`]: waits for the dump
    /// thread at most `wait_ms`. The dump thread and its helper may still be
    /// at work when this gives up; they hold nothing of the faulting
    /// thread's.
    fn collect(&self, wait_ms: u32) -> DumpOutcome {
        match self.done.wait(wait_ms) {
            Waited::Done => {}
            Waited::Expired => {
                return DumpOutcome::TimedOut(format!(
                    "the dump was not written within {} s (a lock the crash left held?); left to finish if it can",
                    wait_ms / 1000
                ));
            }
            // Not waited for, so not known to have ended either: as above.
            Waited::Failed(error) => {
                return DumpOutcome::TimedOut(format!(
                    "the wait for the dump failed: {}; left to finish if it can",
                    std::io::Error::from_raw_os_error(error as i32)
                ));
            }
        }
        match self.result
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .take()
        {
            Some(Ok((path, size))) => DumpOutcome::Written(path, size),
            Some(Err(why)) => DumpOutcome::Failed(why),
            None => DumpOutcome::Failed("the dump's thread gave no result".into()),
        }
    }

    /// Has the dump thread write the dump of exception `info` on thread
    /// `thread`, and waits for it at most `wait_ms`.
    ///
    /// # Safety
    /// `info` and both records are null or readable until this returns.
    #[cfg(test)]
    unsafe fn dump(&self, thread: u32, info: *const EXCEPTION_POINTERS, wait_ms: u32) -> Result<(PathBuf, u64), String> {
        // SAFETY: forwarded from the caller.
        unsafe { self.dump_outcome(thread, info, wait_ms) }.into_result()
    }
}

/// What [`Worker::dump_outcome`] ended in.
enum DumpOutcome {
    Written(PathBuf, u64),
    /// The wait ended while the worker was still running; keep the gate in
    /// progress so a second fault does not call it failed.
    TimedOut(String),
    Failed(String),
}

#[cfg(test)]
impl DumpOutcome {
    /// The file and its size, or why there is none (for either reason).
    fn into_result(self) -> Result<(PathBuf, u64), String> {
        match self {
            DumpOutcome::Written(path, size) => Ok((path, size)),
            DumpOutcome::TimedOut(why) | DumpOutcome::Failed(why) => Err(why),
        }
    }
}

/// Raises the stack this thread keeps for its own stack-overflow handling
/// to [`STACK_GUARANTEE`]. Best effort: without it the dump is still tried.
fn guarantee_stack() {
    let mut guarantee = STACK_GUARANTEE;
    // SAFETY: the calling thread's own guarantee, through a writable u32.
    if unsafe { SetThreadStackGuarantee(&mut guarantee) } == 0 {
        tracing::warn!(
            guarantee_kib = STACK_GUARANTEE >> 10,
            error = %std::io::Error::last_os_error(),
            "crash dump: the dump thread's stack guarantee could not be raised; a dump is still tried"
        );
    }
}

/// Commits [`PRECOMMIT_STACK`] bytes of the calling thread's stack below
/// the caller's frame. A thread's stack is committed a page at a time as it
/// grows, through its guard page; at the system's commit limit that growth
/// fails, and the thread dies of a stack overflow. Touched once while commit
/// is plentiful, the pages stay committed for the thread's life.
///
/// One frame of [`STACK_PAGE`] bytes a call, each touched before the next
/// call goes deeper, so no page is skipped past the guard page whatever the
/// compiler's stack probes do.
#[inline(never)]
fn precommit_stack() {
    touch_stack(PRECOMMIT_STACK / STACK_PAGE);
}

#[inline(never)]
fn touch_stack(pages: usize) {
    let mut page = [0u8; STACK_PAGE];
    std::hint::black_box(&mut page);
    if pages > 1 {
        touch_stack(pages - 1);
    }
    // Read after the call, so the frame is live across it and the call is
    // not made a jump.
    std::hint::black_box(&page);
}

/// Whether a dump was tried, and how it ended: once per process.
struct DumpGate(AtomicU8);

impl DumpGate {
    const IDLE: u8 = 0;
    const ATTEMPTING: u8 = 1;
    const WRITTEN: u8 = 2;
    const FAILED: u8 = 3;

    const fn new() -> DumpGate {
        DumpGate(AtomicU8::new(Self::IDLE))
    }

    /// Takes the one attempt, or says why there is none: one is under way
    /// (perhaps on a thread that faulted again), or one ended.
    fn try_begin(&self) -> Result<(), &'static str> {
        // AcqRel on success: pairs with the Release in `finish` and in
        // another taker's success; Acquire on failure, to read how the
        // other attempt ended.
        match self.0.compare_exchange(Self::IDLE, Self::ATTEMPTING, Ordering::AcqRel, Ordering::Acquire) {
            Ok(_) => Ok(()),
            Err(Self::ATTEMPTING) => Err("a dump attempt is already in progress (the dump thread may have failed)"),
            Err(Self::WRITTEN) => Err("one already written by this process"),
            Err(_) => Err("a previous dump attempt by this process failed"),
        }
    }

    /// Ends the attempt [`DumpGate::try_begin`] took: written if `ok`.
    fn finish(&self, ok: bool) {
        // Release: pairs with the Acquire of a later `try_begin`.
        self.0.store(if ok { Self::WRITTEN } else { Self::FAILED }, Ordering::Release);
    }
}

/// The dump thread, or why there is none.
static WORKER: OnceLock<Result<&'static Worker, String>> = OnceLock::new();

/// Makes the dump thread, parked, for dumps into `folder`, as
/// `LARP_CRASH_DUMP` says; call once, before title code runs.
pub(crate) fn prepare(folder: &Path) {
    WORKER.get_or_init(|| match Kind::from_env() {
        Kind::Off => Err("off (LARP_CRASH_DUMP=0)".into()),
        kind => Worker::start(folder.to_path_buf(), kind, Helper::choose()),
    });
}

/// Writes a dump for the exception `info` on the thread [`prepare`] made,
/// once per process (a second fault while dumping, or the title's filter
/// after ours, writes none). Returns the file and its size, or why there is
/// none.
///
/// # Safety
/// `info` is null or comes from the system, for an exception being
/// dispatched on this thread.
pub(crate) unsafe fn write(info: *const EXCEPTION_POINTERS) -> Result<(PathBuf, u64), String> {
    static GATE: DumpGate = DumpGate::new();
    let worker = match WORKER.get() {
        Some(Ok(worker)) => *worker,
        Some(Err(why)) => return Err(why.clone()),
        None => return Err("no crash log set up".into()),
    };
    GATE.try_begin()?;
    // The dump names the faulting thread: this one.
    // SAFETY: no arguments.
    let thread = unsafe { GetCurrentThreadId() };
    // SAFETY: forwarded from the caller; the exception is being dispatched
    // on this thread, and `dump_outcome` keeps only its own copy of it.
    match unsafe { worker.dump_outcome(thread, info, worker.kind.fault_wait_ms(worker.outside)) } {
        DumpOutcome::Written(path, size) => {
            GATE.finish(true);
            Ok((path, size))
        }
        DumpOutcome::TimedOut(why) => {
            // The dump thread (and its helper) is still at work; leave the
            // gate in ATTEMPTING so a second fault sees "in progress"
            // rather than "failed".
            Err(why)
        }
        DumpOutcome::Failed(why) => {
            GATE.finish(false);
            Err(why)
        }
    }
}

/// Seconds since 1970, for the dump's name.
fn now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

/// The dump's name in `folder`, and its name while being written.
fn names(folder: &Path, now: u64, pid: u32) -> (PathBuf, PathBuf) {
    (
        folder.join(format!("{PREFIX}{now}-{pid}.dmp")),
        folder.join(format!("{PREFIX}{now}-{pid}.dmp{PART}")),
    )
}

/// Writes the dump of exception `info` on thread `thread` into `folder`,
/// from inside this process.
///
/// # Safety
/// See [`write`]; `info`, if not null, stays valid while this runs.
unsafe fn write_to(
    folder: &Path,
    kind: Kind,
    thread: u32,
    info: *const EXCEPTION_POINTERS,
) -> Result<(PathBuf, u64), String> {
    use std::os::windows::io::AsRawHandle;
    // SAFETY: no arguments.
    let pid = unsafe { GetCurrentProcessId() };
    let (path, part) = names(folder, now(), pid);
    let file = std::fs::File::create(&part).map_err(|e| format!("{}: {e}", part.display()))?;
    let exception = MINIDUMP_EXCEPTION_INFORMATION {
        ThreadId: thread,
        ExceptionPointers: info.cast_mut(),
        ClientPointers: 0,
    };
    // SAFETY: our own process and an open file; the exception's pointers
    // are in this process (ClientPointers 0) and live while this runs.
    let ok = unsafe {
        MiniDumpWriteDump(
            GetCurrentProcess(),
            pid,
            file.as_raw_handle(),
            kind.flags(),
            if info.is_null() { std::ptr::null() } else { &exception },
            std::ptr::null(),
            std::ptr::null(),
        )
    } != 0;
    if !ok {
        let error = std::io::Error::last_os_error();
        drop(file);
        let _ = std::fs::remove_file(&part);
        return Err(format!("MiniDumpWriteDump: {error}"));
    }
    let size = file.metadata().map_or(0, |m| m.len());
    drop(file);
    std::fs::rename(&part, &path).map_err(|e| format!("{} to {}: {e}", part.display(), path.display()))?;
    prune(folder, KEEP);
    Ok((path, size))
}

/// Deletes all but the newest `keep` of our dumps in `folder` (by name,
/// which starts with the time). Another process may still be writing a part.
fn prune(folder: &Path, keep: usize) {
    let Ok(entries) = std::fs::read_dir(folder) else { return };
    let mut dumps: Vec<(u64, PathBuf)> = entries
        .filter_map(Result::ok)
        .filter_map(|e| {
            let name = e.file_name().into_string().ok()?;
            let stem = name.strip_prefix(PREFIX)?;
            let (time, pid) = stem.strip_suffix(".dmp")?.split_once('-')?;
            let time = time.parse::<u64>().ok()?;
            pid.parse::<u32>().ok()?;
            Some((time, e.path()))
        })
        .collect();
    dumps.sort();
    let excess = dumps.len().saturating_sub(keep);
    for (_, path) in dumps.into_iter().take(excess) {
        let _ = std::fs::remove_file(path);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // A lock around DbgHelp cannot stop other tests from unmapping memory
    // while MiniDumpWriteDump reads it (ERROR_PARTIAL_COPY). Give each real
    // dump its own process with only the selected test running.
    fn ran_in_child() -> bool {
        const CHILD: &str = "DUMP_TEST_CHILD";
        let thread = std::thread::current();
        let name = thread.name().expect("named test thread");
        if std::env::var(CHILD).as_deref() == Ok(name) {
            return false;
        }
        let output = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", name, "--test-threads=1"])
            .env(CHILD, name)
            .output()
            .unwrap();
        let stdout = String::from_utf8_lossy(&output.stdout);
        assert!(
            output.status.success() && stdout.contains("1 passed"),
            "{name}: {stdout}\n{}",
            String::from_utf8_lossy(&output.stderr)
        );
        true
    }

    #[test]
    fn the_gate_takes_one_attempt_and_says_how_the_last_ended() {
        let gate = DumpGate::new();
        assert_eq!(gate.try_begin(), Ok(()));
        // Under way: never said as written.
        let busy = gate.try_begin().unwrap_err();
        assert!(busy.contains("already in progress"), "{busy}");
        assert!(!busy.contains("written"), "{busy}");
        gate.finish(true);
        assert_eq!(gate.try_begin(), Err("one already written by this process"));
        // Asked again, still written: the state does not move.
        assert_eq!(gate.try_begin(), Err("one already written by this process"));
    }

    #[test]
    fn a_failed_attempt_is_never_said_as_written() {
        let gate = DumpGate::new();
        assert_eq!(gate.try_begin(), Ok(()));
        gate.finish(false);
        let why = gate.try_begin().unwrap_err();
        assert_eq!(why, "a previous dump attempt by this process failed");
        assert!(!why.contains("written"), "{why}");
    }

    /// Whether every page from `depth` bytes below `top` (a local's address
    /// in the caller's frame) up to `top` is committed.
    fn committed_below(top: usize, depth: usize) -> bool {
        use windows_sys::Win32::System::Memory::{MEM_COMMIT, MEMORY_BASIC_INFORMATION, VirtualQuery};
        let mut at = (top - depth) & !(STACK_PAGE - 1);
        while at < top {
            // SAFETY: a zeroed MEMORY_BASIC_INFORMATION is valid.
            let mut info: MEMORY_BASIC_INFORMATION = unsafe { std::mem::zeroed() };
            // SAFETY: reads the address space's bookkeeping, not `at`.
            if unsafe { VirtualQuery(at as *const _, &mut info, size_of_val(&info)) } == 0 || info.State != MEM_COMMIT {
                return false;
            }
            at = info.BaseAddress as usize + info.RegionSize;
        }
        true
    }

    #[test]
    fn a_fresh_thread_has_its_stack_committed_after_precommit() {
        // 384 KiB: inside the 512 KiB touched, with room for the frames
        // between this one and the first page touched.
        const DEPTH: usize = 384 << 10;
        let committed = |precommit: bool| {
            std::thread::Builder::new()
                .stack_size(STACK)
                .spawn(move || {
                    if precommit {
                        precommit_stack();
                    }
                    let top = 0u8;
                    committed_below(std::hint::black_box(&raw const top) as usize, DEPTH)
                })
                .unwrap()
                .join()
                .unwrap()
        };
        // Precondition: on native Windows a fresh thread commits its stack as
        // it grows, so that far below is reserved only. Platforms that commit
        // the whole stack up front (such as Wine) cannot exercise precommit.
        if committed(false) {
            eprintln!("skipping precommit_stack control: host commits fresh thread stacks up front");
            return;
        }
        assert!(committed(true), "precommit_stack left the stack below uncommitted");
    }

    #[test]
    fn kinds() {
        assert_eq!(Kind::parse(None), Kind::Small);
        assert_eq!(Kind::parse(Some("small")), Kind::Small);
        assert_eq!(Kind::parse(Some(" FULL ")), Kind::Full);
        assert_eq!(Kind::parse(Some("0")), Kind::Off);
        assert_eq!(Kind::parse(Some("off")), Kind::Off);
        assert_eq!(Kind::parse(Some("what")), Kind::Small);
    }

    /// Each waits longer than the one it waits for; with no helper chosen
    /// the faulting thread waits as long as it did before there was one.
    #[test]
    fn wait_budgets() {
        for (kind, limit) in [(Kind::Small, 2 * 60 * 1000), (Kind::Full, 20 * 60 * 1000)] {
            assert_eq!(kind.wait_ms(), limit);
            assert_eq!(kind.fault_wait_ms(false), limit);
            // The helper, then the dump thread, then the faulting thread.
            let dump_thread = limit + HELPER_SLACK_MS;
            assert!(limit < dump_thread && dump_thread < kind.fault_wait_ms(true));
            assert_eq!(kind.fault_wait_ms(true), limit + 60 * 1000);
        }
        let helper = Helper::new(Path::new("larp.exe"), String::new());
        assert!(Worker::start(PathBuf::new(), Kind::Small, Some(helper)).unwrap().outside);
        assert!(!Worker::start(PathBuf::new(), Kind::Small, None).unwrap().outside);
    }

    fn folder(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("larp-dump-test-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    /// A small dump of this test process, with no exception: a real
    /// minidump file ("MDMP").
    #[test]
    fn writes_a_minidump() {
        if ran_in_child() {
            return;
        }
        let dir = folder("write");
        // SAFETY: no exception pointers.
        let (path, size) = unsafe { write_to(&dir, Kind::Small, GetCurrentThreadId(), std::ptr::null()) }.unwrap();
        let bytes = std::fs::read(&path).unwrap();
        assert_eq!(&bytes[..4], b"MDMP");
        assert_eq!(size, bytes.len() as u64);
        assert_eq!(path.extension().unwrap(), "dmp");
        // Named whole: no part left.
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 1);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// On the parked thread, naming this one, as often as asked.
    #[test]
    fn writes_on_its_own_thread() {
        if ran_in_child() {
            return;
        }
        let dir = folder("thread");
        let worker = Worker::start(dir.clone(), Kind::Small, None).unwrap();
        for _ in 0..2 {
            // SAFETY: no exception pointers.
            let (path, _) = unsafe { worker.dump(GetCurrentThreadId(), std::ptr::null(), 60_000) }.unwrap();
            assert_eq!(&std::fs::read(&path).unwrap()[..4], b"MDMP");
            std::fs::remove_file(path).unwrap();
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn delayed_worker_owns_exception_after_timeout() {
        let worker = Worker::new(Kind::Small).unwrap();
        {
            let mut nested = EXCEPTION_RECORD::default();
            let mut record = EXCEPTION_RECORD {
                ExceptionCode: -42,
                ExceptionRecord: &mut nested,
                ..Default::default()
            };
            let mut context = CONTEXT { Rip: 123, ContextFlags: 0x100041, ..Default::default() };
            let info = EXCEPTION_POINTERS { ExceptionRecord: &mut record, ContextRecord: &mut context };
            // SAFETY: the pair and both records are live until dump returns.
            assert!(unsafe { worker.dump(7, &info, 0) }.unwrap_err().contains("not written within"));
        }
        // Start the reader only after all of the filter's locals are gone.
        std::thread::spawn(move || {
            assert_eq!(worker.ask.wait(0), Waited::Done);
            let saved = worker.take_request();
            assert!(saved.present);
            assert_eq!(saved.thread, 7);
            assert_eq!(saved.record.ExceptionCode, -42);
            assert!(saved.record.ExceptionRecord.is_null());
            assert_eq!(saved.context.Rip, 123);
            assert_eq!(saved.context.ContextFlags, 0x100001);
        }).join().unwrap();
    }

    /// What a helper given `pointers` reads in this process, the way it
    /// reads it (from outside): the exception's code and where it was.
    fn read_as_helper(pointers: usize) -> (u32, u64) {
        // SAFETY: this process may read its own memory; `pointers` is a
        // `Handed`'s, which is never freed.
        unsafe {
            let code = exception_code(GetCurrentProcess(), pointers).expect("readable pointers");
            let pair = &*(pointers as *const EXCEPTION_POINTERS);
            (code, (*pair.ContextRecord).Rip)
        }
    }

    /// Posts an exception with `code` at `rip` as a filter would, from
    /// records of its own that are written over and gone when this returns.
    /// Returns where its pointers were.
    fn post_and_leave(worker: &Worker, code: u32, rip: u64) -> usize {
        let mut record = EXCEPTION_RECORD { ExceptionCode: code as i32, ..Default::default() };
        let mut context = CONTEXT { Rip: rip, ..Default::default() };
        let info = EXCEPTION_POINTERS { ExceptionRecord: &mut record, ContextRecord: &mut context };
        // SAFETY: the pair and both records are live until post returns.
        unsafe { worker.post(7, &info) }.unwrap();
        record.ExceptionCode = 0x0bad_0bad;
        context.Rip = 0x0bad_0bad;
        std::hint::black_box((&record, &context));
        &raw const info as usize
    }

    /// The faulting thread's wait ended before the dump thread took the
    /// request (it woke late): what the helper is then pointed at is still
    /// the exception, not the filter's stack.
    #[test]
    fn helper_input_survives_a_late_dequeue() {
        let worker = Worker::new(Kind::Small).unwrap();
        let filters = post_and_leave(&worker, 0xC000_0005, 123);
        assert!(worker.collect(0).into_result().unwrap_err().contains("not written within"));
        // Only now does the dump thread take the request.
        assert_eq!(worker.ask.wait(0), Waited::Done);
        let pointers = worker.take_request().hand_over();
        assert_ne!(pointers, filters);
        assert_eq!(read_as_helper(pointers), (0xC000_0005, 123));
    }

    /// The faulting thread's wait ended while the helper was at work, and
    /// the dump thread was asked again meanwhile: the first helper's input
    /// is as it was given.
    #[test]
    fn helper_input_survives_a_timeout_during_work() {
        let worker = Worker::new(Kind::Small).unwrap();
        let filters = post_and_leave(&worker, 0xC000_0005, 123);
        assert_eq!(worker.ask.wait(0), Waited::Done);
        let first = worker.take_request().hand_over();
        // The helper is at work on `first` when the wait ends.
        assert!(worker.collect(0).into_result().unwrap_err().contains("not written within"));
        post_and_leave(&worker, 0x8000_0003, 456);
        assert_eq!(worker.ask.wait(0), Waited::Done);
        let second = worker.take_request().hand_over();
        assert!(first != filters && first != second);
        assert_eq!(read_as_helper(first), (0xC000_0005, 123));
        assert_eq!(read_as_helper(second), (0x8000_0003, 456));
    }

    /// No exception, nothing to point a helper at.
    #[test]
    fn no_exception_hands_over_nothing() {
        assert_eq!(Snapshot::default().hand_over(), 0);
    }

    /// A dump not done in time: the faulting thread goes on, and the dump
    /// thread still finishes and names its file.
    #[test]
    fn waits_a_bounded_time() {
        if ran_in_child() {
            return;
        }
        let dir = folder("bounded");
        let worker = Worker::start(dir.clone(), Kind::Small, None).unwrap();
        // The worker must publish its result before signaling done.
        let gate = worker.result.lock().unwrap();
        // SAFETY: no exception pointers.
        let waited = unsafe { worker.dump(GetCurrentThreadId(), std::ptr::null(), 0) };
        assert!(waited.unwrap_err().contains("not written within 0 s"));
        drop(gate);
        assert_eq!(worker.done.wait(60_000), Waited::Done);
        let names: Vec<String> = std::fs::read_dir(&dir)
            .unwrap()
            .map(|e| e.unwrap().file_name().into_string().unwrap())
            .collect();
        assert!(names.len() == 1 && names[0].ends_with(".dmp"), "{names:?}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn prune_preserves_live_writer_part() {
        const PARENT: &str = "DUMP_TEST_PARENT_PID";
        if let Ok(pid) = std::env::var(PARENT) {
            let pid = pid.parse::<u32>().unwrap();
            prune(&std::env::temp_dir().join(format!("larp-dump-test-active-{pid}")), 0);
            return;
        }

        let dir = folder("active");
        let pid = std::process::id();
        let part = dir.join(format!("{PREFIX}10-{pid}.dmp{PART}"));
        let writer = std::fs::File::create(&part).unwrap();
        let old = dir.join(format!("{PREFIX}5-{pid}.dmp"));
        std::fs::write(&old, b"x").unwrap();
        let status = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "crash_dump::tests::prune_preserves_live_writer_part"])
            .env(PARENT, pid.to_string())
            .status()
            .unwrap();
        assert!(status.success());
        assert!(!old.exists(), "child did not prune the completed dump");
        drop(writer);
        std::fs::rename(part, dir.join(format!("{PREFIX}10-{pid}.dmp"))).unwrap();
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn keeps_the_newest() {
        let dir = folder("prune");
        for t in [10, 30, 20, 40] {
            std::fs::write(dir.join(format!("{PREFIX}{t}-1.dmp")), b"x").unwrap();
        }
        std::fs::write(dir.join("other.dmp"), b"x").unwrap();
        std::fs::write(dir.join("crash-notes.part"), b"x").unwrap();
        prune(&dir, 2);
        let mut left: Vec<_> = std::fs::read_dir(&dir)
            .unwrap()
            .map(|e| e.unwrap().file_name().into_string().unwrap())
            .collect();
        left.sort();
        assert_eq!(left, ["crash-30-1.dmp", "crash-40-1.dmp", "crash-notes.part", "other.dmp"]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The helper's command line, word by word, and its words read back.
    #[test]
    fn command_line_round_trip() {
        let mut lead = String::new();
        quote(r"C:\Games\My Larp\larp.exe", &mut lead);
        let line = command_line(&lead, Kind::Full, 4892, 18284, 0x6c_5e8f_e0a0, r"F:\a b\crash-7-4892.dmp.part");
        assert_eq!(
            line,
            r#""C:\Games\My Larp\larp.exe" crash-dump kind=full pid=4892 thread=18284 pointers=0x6c5e8fe0a0 "out=F:\a b\crash-7-4892.dmp.part""#
        );
        let words: Vec<OsString> = ["kind=full", "pid=4892", "thread=18284", "pointers=0x6c5e8fe0a0", r"out=F:\a b\crash-7-4892.dmp.part"]
            .map(OsString::from)
            .into();
        assert_eq!(
            parse_request(&words),
            Ok(Request {
                kind: Kind::Full,
                pid: 4892,
                thread: 18284,
                pointers: 0x6c_5e8f_e0a0,
                out: PathBuf::from(r"F:\a b\crash-7-4892.dmp.part"),
            })
        );
        let words: Vec<OsString> = ["kind=small", "pid=1", "thread=2", "pointers=0x0", r"out=x.dmp.part"].map(OsString::from).into();
        assert_eq!(parse_request(&words).unwrap().pointers, 0);
    }

    #[test]
    fn quoting_follows_the_runtime_rules() {
        let q = |arg: &str| {
            let mut out = String::new();
            quote(arg, &mut out);
            out
        };
        assert_eq!(q(r"C:\larp\larp.exe"), r"C:\larp\larp.exe");
        assert_eq!(q("a b"), r#""a b""#);
        assert_eq!(q(""), r#""""#);
        // Backslashes before the closing quote, or a quote, are doubled.
        assert_eq!(q(r"C:\my dir\"), r#""C:\my dir\\""#);
        assert_eq!(q(r#"a\"b"#), r#""a\\\"b""#);
    }

    #[test]
    fn requests_that_are_not_whole_are_refused() {
        let parse = |words: &[&str]| parse_request(&words.iter().map(OsString::from).collect::<Vec<_>>());
        let good = ["kind=small", "pid=1", "thread=2", "pointers=0x10", "out=c.dmp.part"];
        assert!(parse(&good).is_ok());
        for at in 0..good.len() {
            let mut fewer = good.to_vec();
            fewer.remove(at);
            assert!(parse(&fewer).is_err(), "{fewer:?}");
        }
        for wrong in ["kind=off", "pid=x", "thread=-1", "pointers=10", "pointers=0xzz", "out=c.dmp", "out=notes.txt", "what=1", "pid"] {
            let mut words = good.to_vec();
            words.push(wrong);
            assert!(parse(&words).is_err(), "{wrong}");
        }
    }

    /// A part becomes a dump only when the helper ended saying it is whole.
    #[test]
    fn named_a_dump_only_when_whole() {
        let none = || -> std::io::Result<u64> { Err(std::io::ErrorKind::NotFound.into()) };
        assert_eq!(settle(Ended::Exit(0), Ok(250 << 20), 150), Settle::Rename(250 << 20));
        assert_eq!(settle(Ended::Exit(0), Ok(0), 150), Settle::Remove("the dump's helper ended without a file".into()));
        assert_eq!(settle(Ended::Exit(0), none(), 150), Settle::Remove("the dump's helper ended without a file".into()));
        let Settle::Remove(why) = settle(Ended::Exit(0x8007_0005), Ok(4096), 150) else { panic!() };
        assert!(why.starts_with("the dump's helper failed") && why.ends_with("(0x80070005)"), "{why}");
        let Settle::Leave(why) = settle(Ended::Running, Ok(4096), 150) else { panic!() };
        assert!(why.contains("not written within 150 s"), "{why}");
        assert_eq!(settle(Ended::Running, none(), 150), Settle::Leave(why));
    }

    /// The helper said the dump is whole and the file could not be looked
    /// at just then (not: is not there). It is kept, and the reason given
    /// is the error, not a missing or empty file.
    #[test]
    fn a_part_that_could_not_be_looked_at_is_kept() {
        // A sharing violation, as a scanner holding the file gives.
        let busy = || -> std::io::Result<u64> { Err(std::io::Error::from_raw_os_error(32)) };
        let Settle::Keep(why) = settle(Ended::Exit(0), busy(), 150) else { panic!() };
        assert!(why.contains("could not be looked at") && why.contains("os error 32"), "{why}");
        assert!(!why.contains("without a file"), "{why}");
        // A helper that failed left no dump, whatever the lookup says.
        assert!(matches!(settle(Ended::Exit(5), busy(), 150), Settle::Remove(_)));

        // On disk: the part stays, and the log line says where it is.
        let dir = folder("kept");
        let (path, part) = names(&dir, 1, 2);
        std::fs::write(&part, b"MDMP").unwrap();
        let why = apply(settle(Ended::Exit(0), busy(), 150), &part, &path, &dir).unwrap_err();
        assert!(part.exists() && !path.exists());
        assert!(why.ends_with(&format!("kept as {}", part.display())), "{why}");
        // An empty one is deleted, as before, and a whole one named.
        std::fs::write(&part, b"").unwrap();
        let why = apply(settle(Ended::Exit(0), Ok(0), 150), &part, &path, &dir).unwrap_err();
        assert!(!part.exists() && why.contains("without a file"), "{why}");
        std::fs::write(&part, b"MDMP").unwrap();
        assert_eq!(apply(settle(Ended::Exit(0), Ok(4), 150), &part, &path, &dir), Ok((path.clone(), 4)));
        assert!(!part.exists() && path.exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A wait that failed is not one whose time ran out, whoever waits:
    /// the read of `WaitForSingleObject`, the dump thread on its helper,
    /// the faulting thread on the dump thread.
    #[test]
    fn a_failed_wait_is_not_a_timeout() {
        use windows_sys::Win32::Foundation::{ERROR_INVALID_HANDLE, WAIT_FAILED};
        assert_eq!(waited(WAIT_OBJECT_0, ERROR_INVALID_HANDLE), Waited::Done);
        assert_eq!(waited(WAIT_TIMEOUT, ERROR_INVALID_HANDLE), Waited::Expired);
        assert_eq!(waited(WAIT_FAILED, ERROR_INVALID_HANDLE), Waited::Failed(ERROR_INVALID_HANDLE));
        // A real one: no handle at all, however long the wait may be.
        let broken = Event(std::ptr::null_mut());
        assert_eq!(broken.wait(150_000), Waited::Failed(ERROR_INVALID_HANDLE));

        // The dump thread: the helper's exit code is read only once it
        // ended, and neither failure is "not written within 150 s".
        let unread = || -> Result<u32, u32> { panic!("the exit code of a helper not known to have ended") };
        assert_eq!(Ended::of(Waited::Expired, unread), Ended::Running);
        assert_eq!(Ended::of(Waited::Failed(ERROR_INVALID_HANDLE), unread), Ended::Unknown(ERROR_INVALID_HANDLE));
        assert_eq!(Ended::of(Waited::Done, || Ok(0)), Ended::Exit(0));
        assert_eq!(Ended::of(Waited::Done, || Err(ERROR_ACCESS_DENIED)), Ended::Unknown(ERROR_ACCESS_DENIED));
        for size in [Ok(250 << 20), Ok(0), Err(std::io::Error::from(std::io::ErrorKind::NotFound))] {
            let Settle::Leave(why) = settle(Ended::Unknown(ERROR_INVALID_HANDLE), size, 150) else { panic!() };
            assert!(why.contains("could not be waited for") && !why.contains("150 s"), "{why}");
        }

        // The faulting thread.
        let worker = Worker { done: broken, ..Worker::new(Kind::Small).unwrap() };
        let why = worker.collect(180_000).into_result().unwrap_err();
        assert!(why.contains("the wait for the dump failed") && !why.contains("180 s"), "{why}");
    }

    /// The helper's deadline has passed only when its wait ran its whole
    /// time, and its exit code says whether it could end the crashed
    /// process.
    #[test]
    fn deadline_passes_only_by_time() {
        use std::time::Duration;
        let (written, dump) = std::sync::mpsc::channel::<()>();
        // Still writing when the time is up.
        assert!(expired(dump.recv_timeout(Duration::ZERO)));
        // The dump ended, said or (the writer gone) not: never an expiry,
        // however long the limit.
        written.send(()).unwrap();
        assert!(!expired(dump.recv_timeout(Duration::from_secs(20 * 60))));
        drop(written);
        assert!(!expired(dump.recv_timeout(Duration::from_secs(20 * 60))));

        assert_eq!(expiry_code(Ok(())), ERROR_TIMEOUT);
        assert_eq!(expiry_code(Err(ERROR_ACCESS_DENIED)), ERROR_ACCESS_DENIED);
        assert_eq!(expiry_code(Err(0)), 1);
    }

    /// The thread and code of a minidump's exception stream.
    fn exception_in(bytes: &[u8]) -> Option<(u32, u32)> {
        let at = |i: usize| bytes.get(i..i + 4).map(|b| u32::from_le_bytes(b.try_into().unwrap()));
        let (streams, directory) = (at(8)? as usize, at(12)? as usize);
        (0..streams).find_map(|i| {
            let entry = directory + i * 12;
            // ExceptionStream: ThreadId, alignment, then the record's code.
            (at(entry)? == 6).then(|| at(entry + 8)).flatten().and_then(|rva| Some((at(rva as usize)?, at(rva as usize + 8)?)))
        })
    }

    /// An exception made on this thread's stack, as the system gives one
    /// to a filter: a breakpoint at this point.
    struct Made {
        record: EXCEPTION_RECORD,
        context: crate::crash::Aligned16,
    }

    impl Made {
        fn new() -> Box<Made> {
            let mut made = Box::new(Made {
                record: EXCEPTION_RECORD { ExceptionCode: 0x8000_0003_u32 as i32, ..Default::default() },
                context: crate::crash::Aligned16(CONTEXT::default()),
            });
            // SAFETY: an aligned context of our own.
            unsafe { windows_sys::Win32::System::Diagnostics::Debug::RtlCaptureContext(&mut made.context.0) };
            made.record.ExceptionAddress = made.context.0.Rip as *mut _;
            made
        }

        fn pointers(&mut self) -> EXCEPTION_POINTERS {
            EXCEPTION_POINTERS { ExceptionRecord: &mut self.record, ContextRecord: &mut self.context.0 }
        }
    }

    /// For [`writes_a_dump_from_outside`]: a process to dump, with an
    /// exception whose pointers it says on its output.
    #[test]
    fn idle_child() {
        if std::env::var_os("DUMP_IDLE_CHILD").is_none() {
            return;
        }
        let mut made = Made::new();
        let info = made.pointers();
        // SAFETY: no arguments.
        println!("pointers {:#x} thread {}", &raw const info as usize, unsafe { GetCurrentThreadId() });
        std::io::Write::flush(&mut std::io::stdout()).unwrap();
        std::thread::sleep(std::time::Duration::from_secs(120));
        std::hint::black_box(&info);
    }

    /// The helper's work, from this process on another: a dump with the
    /// other's exception, read through its pointers there.
    #[test]
    fn writes_a_dump_from_outside() {
        use std::io::BufRead;
        let mut child = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "crash_dump::tests::idle_child", "--nocapture", "--test-threads=1"])
            .env("DUMP_IDLE_CHILD", "1")
            .stdout(std::process::Stdio::piped())
            .spawn()
            .unwrap();
        let said = std::io::BufReader::new(child.stdout.take().unwrap())
            .lines()
            .map_while(Result::ok)
            // (After the harness's `test … ... ` on the same line.)
            .find_map(|l| l.find("pointers ").map(|at| l[at..].to_owned()))
            .expect("the child says its pointers");
        let words: Vec<&str> = said.split_whitespace().collect();
        let pointers = usize::from_str_radix(words[1].trim_start_matches("0x"), 16).unwrap();
        let thread: u32 = words[3].parse().unwrap();
        let dir = folder("outside");
        let out = dir.join(format!("{PREFIX}1-{}.dmp{PART}", child.id()));
        let request = Request { kind: Kind::Small, pid: child.id(), thread, pointers, out: out.clone() };
        // SAFETY: the child's own pointers, live while it sleeps.
        let code = unsafe { dump_process(&request) };
        let _ = child.kill();
        let _ = child.wait();
        assert_eq!(code, 0);
        let bytes = std::fs::read(&out).unwrap();
        assert_eq!(&bytes[..4], b"MDMP");
        assert_eq!(exception_in(&bytes), Some((thread, 0x8000_0003)));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Another program's process, or this one, is refused: nothing is
    /// written and nothing ended.
    #[test]
    fn serves_only_another_instance_of_this_program() {
        let mut other = std::process::Command::new("ping")
            .args(["-n", "30", "127.0.0.1"])
            .stdout(std::process::Stdio::null())
            .spawn()
            .unwrap();
        let dir = folder("refused");
        for pid in [other.id(), std::process::id()] {
            let out = dir.join(format!("{PREFIX}1-{pid}.dmp{PART}"));
            let request = Request { kind: Kind::Small, pid, thread: 0, pointers: 0, out: out.clone() };
            // SAFETY: no pointers.
            assert_eq!(unsafe { dump_process(&request) }, ERROR_ACCESS_DENIED, "{pid}");
            assert!(!out.exists());
        }
        assert!(other.try_wait().unwrap().is_none(), "the other program was ended");
        let _ = other.kill();
        let _ = other.wait();
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 0);
        let _ = std::fs::remove_dir_all(&dir);
        assert!(same_program(Some(Path::new(r"C:\Larp\BIN\larp.exe")), Some(Path::new(r"c:\larp\bin\LARP.EXE"))));
        assert!(!same_program(Some(Path::new(r"C:\Windows\System32\PING.EXE")), Some(Path::new(r"C:\Larp\larp.exe"))));
        assert!(!same_program(None, Some(Path::new(r"C:\Larp\larp.exe"))));
    }

    /// For [`writes_through_the_helper`]: this test binary as the helper,
    /// given the words after the subcommand (other tests' runs pass none).
    #[test]
    fn as_helper() {
        let words: Vec<OsString> = std::env::args_os().collect();
        if let Some(at) = words.iter().position(|w| w == SUBCOMMAND) {
            std::process::exit(crash_dump_helper(&words[at + 1..]));
        }
    }

    /// The whole way: the parked thread starts the helper (this test
    /// binary), which dumps this process from outside, exception and all,
    /// and the part is named a dump.
    #[test]
    fn writes_through_the_helper() {
        if ran_in_child() {
            return;
        }
        let dir = folder("helper");
        let exe = std::env::current_exe().unwrap();
        let mut lead = String::new();
        quote(exe.to_str().unwrap(), &mut lead);
        lead.push_str(" --exact crash_dump::tests::as_helper --test-threads=1");
        let worker = Worker::start(dir.clone(), Kind::Small, Some(Helper::new(&exe, lead))).unwrap();
        let mut made = Made::new();
        let info = made.pointers();
        // SAFETY: the pointers and both records live until `dump` returns.
        let (path, size) = unsafe { worker.dump(GetCurrentThreadId(), &info, 60_000) }.unwrap();
        let bytes = std::fs::read(&path).unwrap();
        assert_eq!(&bytes[..4], b"MDMP");
        assert_eq!(size, bytes.len() as u64);
        // SAFETY: no arguments.
        assert_eq!(exception_in(&bytes), Some((unsafe { GetCurrentThreadId() }, 0x8000_0003)));
        // Named whole: no part left.
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 1);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
