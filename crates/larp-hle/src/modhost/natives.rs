//! Script natives for SDK mods: the handlers bound by id in the mapped
//! title (`larp_mod_api::host::natives::scan`), a guarded call, and the
//! mods' frame run inside a game script thread.
//!
//! Method from ViceHook (`src/core.cpp`, MIT, Ethan Aldrich): the handlers
//! are found by the id each writes in its cold block; mods tick inside the
//! `PLAYER_PED_ID` handler, which nearly every game script calls every
//! frame, pinned to one elected script thread, because many entity flags
//! are keyed by the calling script thread.

use std::cell::Cell;
use std::collections::HashMap;
use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Mutex, OnceLock};

use larp_mod_api::abi;
use larp_mod_api::host::natives::{self as found, Election, Faults, Verdict, ids};

/// The game's native call context (24 bytes).
#[repr(C)]
struct Context {
    args: *mut u64,
    ret: *mut u64,
    argc: i32,
    retc: i32,
}

type Handler = unsafe extern "C" fn(*mut Context);

/// Each bound native: its handler's address and end.
static HANDLERS: OnceLock<HashMap<u64, (usize, usize)>> = OnceLock::new();
static ORIGINAL_PLAYER_PED_ID: AtomicUsize = AtomicUsize::new(0);
/// The mods' frame runs in a game script thread (the hook is placed).
pub(crate) static SCRIPT_TICK: AtomicBool = AtomicBool::new(false);
static TICKING: AtomicBool = AtomicBool::new(false);
static ELECTION: Mutex<Election> = Mutex::new(Election::new());
static FAULTS: Mutex<Option<Faults>> = Mutex::new(None);

thread_local! {
    /// Set while mods' callbacks run on this thread: natives may be called.
    static IN_TICK: Cell<bool> = const { Cell::new(false) };
}

pub(crate) fn in_tick() -> bool {
    IN_TICK.with(Cell::get)
}

/// Runs `f` with natives allowed on this thread.
pub(crate) fn with_tick(f: impl FnOnce()) {
    IN_TICK.with(|t| t.set(true));
    f();
    IN_TICK.with(|t| t.set(false));
}

fn u16_at(b: usize) -> u16 {
    // SAFETY: the mapped image's headers (the caller's promise in `bind`).
    unsafe { (b as *const u16).read_unaligned() }
}

fn u32_at(b: usize) -> u32 {
    // SAFETY: as above.
    unsafe { (b as *const u32).read_unaligned() }
}

/// Binds the natives of the image at `base`. Returns how many.
///
/// # Safety
/// `base` is the mapped title image (headers, `.text` and `.pdata` readable).
pub(crate) unsafe fn bind(base: usize) -> usize {
    let pe = base + u32_at(base + 0x3c) as usize;
    let sections = u16_at(pe + 6) as usize;
    let optional = pe + 24;
    let first = optional + u16_at(pe + 20) as usize;
    // The exception directory: data directory 3 of a PE32+ optional header.
    let (pdata, pdata_size) = (
        u32_at(optional + 112 + 3 * 8) as usize,
        u32_at(optional + 112 + 3 * 8 + 4) as usize,
    );
    let text = (0..sections).map(|i| first + i * 40).find(|&s| {
        // SAFETY: a section header of the image.
        unsafe { std::slice::from_raw_parts(s as *const u8, 6) == b".text\0" }
    });
    let Some(text) = text else { return 0 };
    let (text_size, text_rva) = (u32_at(text + 8) as usize, u32_at(text + 12));
    // SAFETY: the mapped image's code and exception directory.
    let (code, functions) = unsafe {
        (
            std::slice::from_raw_parts((base + text_rva as usize) as *const u8, text_size),
            std::slice::from_raw_parts((base + pdata) as *const [u32; 3], pdata_size / 12),
        )
    };
    let map = found::scan(code, text_rva, functions.iter().map(|f| (f[0], f[1])));
    let n = map.len();
    let _ = HANDLERS.set(
        map.into_iter()
            .map(|(id, h)| (id, (base + h.begin as usize, base + h.end as usize)))
            .collect(),
    );
    *FAULTS.lock().unwrap_or_else(|e| e.into_inner()) = Some(Faults::default());
    n
}

pub(crate) fn exists(id: u64) -> bool {
    HANDLERS.get().is_some_and(|h| h.contains_key(&id))
}

/// Calls `handler` with the cells in `args`, results into `ret`, under the guard.
fn invoke(handler: usize, args: &mut [u64], ret: &mut [u64; 16]) -> Result<(), (u32, usize)> {
    let mut ctx = Context {
        args: args.as_mut_ptr(),
        ret: ret.as_mut_ptr(),
        argc: args.len() as i32,
        retc: 4,
    };
    // SAFETY: a native handler takes its context alone (`Handler`), one pointer.
    let f = unsafe { std::mem::transmute::<usize, unsafe extern "C" fn(*mut c_void)>(handler) };
    super::guarded(
        super::as_call1(f),
        (&raw mut ctx).cast(),
        std::ptr::null_mut(),
    )
}

/// A native call for a mod: only on the thread mods' callbacks run on.
pub(crate) fn call(id: u64, args: &mut [u64], ret: &mut [u64; 16]) -> i32 {
    *ret = [0; 16];
    if !in_tick() || !SCRIPT_TICK.load(Ordering::Acquire) {
        return abi::ERR_WRONG_THREAD;
    }
    let Some(&(handler, _)) = HANDLERS.get().and_then(|h| h.get(&id)) else {
        return abi::ERR_UNAVAILABLE;
    };
    let mut faults = FAULTS.lock().unwrap_or_else(|e| e.into_inner());
    let Some(f) = faults.as_mut() else {
        return abi::ERR_UNAVAILABLE;
    };
    if !f.allowed(id) {
        return abi::ERR_UNAVAILABLE;
    }
    drop(faults);
    let result = invoke(handler, args, ret);
    let faulted = result.is_err();
    if let Err((code, at)) = result {
        *ret = [0; 16];
        tracing::warn!(
            native = format_args!("{id:#018x}"),
            code = format_args!("{code:#x}"),
            at = format_args!("{at:#x}"),
            "mod host: a native faulted"
        );
    }
    let mut faults = FAULTS.lock().unwrap_or_else(|e| e.into_inner());
    if faults.as_mut().is_some_and(|f| f.record(id, faulted)) {
        tracing::warn!(
            native = format_args!("{id:#018x}"),
            "mod host: native faulted {} calls in a row: not called again",
            Faults::CUTOFF
        );
    }
    if faulted { abi::ERR_FAULT } else { abi::OK }
}

/// A host-side native call (no arguments) returning an int, unguarded by
/// the mod checks: the hook's own bookkeeping.
fn int_of(id: u64) -> Option<i64> {
    let &(handler, _) = HANDLERS.get()?.get(&id)?;
    let mut ret = [0u64; 16];
    invoke(handler, &mut [], &mut ret).ok()?;
    Some(i64::from(ret[0] as u32 as i32))
}

/// In place of the `PLAYER_PED_ID` handler: once a frame, in the elected
/// script thread, the mods' frame; then the native as it was.
unsafe extern "C" fn player_ped_id(ctx: *mut Context) {
    // SAFETY: the game passes its live context.
    let real_call = unsafe { ctx.as_ref() }.is_some_and(|c| c.argc >= 0);
    if real_call
        && TICKING
            .compare_exchange(false, true, Ordering::Acquire, Ordering::Relaxed)
            .is_ok()
    {
        if let (Some(frame), Some(thread)) = (
            int_of(ids::GET_FRAME_COUNT),
            int_of(ids::GET_ID_OF_THIS_THREAD),
        ) {
            let verdict = ELECTION
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .offer(frame, thread);
            match verdict {
                Verdict::Run => with_tick(super::tick),
                Verdict::Chosen(t) => {
                    tracing::info!(thread = t, "mod host: mods run in game script thread {t}");
                    with_tick(super::tick);
                }
                Verdict::Lost(t) => tracing::info!(
                    thread = t,
                    "mod host: script thread {t} stopped; electing another"
                ),
                Verdict::Skip => {}
            }
        }
        TICKING.store(false, Ordering::Release);
    }
    // SAFETY: the handler as it was, with the game's context.
    let original: Handler = unsafe {
        std::mem::transmute::<usize, Handler>(ORIGINAL_PLAYER_PED_ID.load(Ordering::Acquire))
    };
    unsafe { original(ctx) };
}

/// Places the script-thread tick. False if `PLAYER_PED_ID` is not bound
/// or its handler cannot be detoured (mods then tick from the in-game tick,
/// without natives).
///
/// # Safety
/// The title has not started; the handlers were bound in its image.
pub(crate) unsafe fn place_tick() -> bool {
    let Some(&(begin, end)) = HANDLERS.get().and_then(|h| h.get(&ids::PLAYER_PED_ID)) else {
        return false;
    };
    let needed = [ids::GET_FRAME_COUNT, ids::GET_ID_OF_THIS_THREAD];
    if !needed.iter().all(|&id| exists(id)) {
        return false;
    }
    // SAFETY: a whole function of the mapped image, before any title code runs.
    match unsafe {
        larp_loader::detour_found(
            begin,
            end,
            player_ped_id as *const () as usize,
            &ORIGINAL_PLAYER_PED_ID,
        )
    } {
        Ok(()) => {
            SCRIPT_TICK.store(true, Ordering::Release);
            true
        }
        Err(error) => {
            tracing::warn!(%error, "mod host: PLAYER_PED_ID not hooked; mods tick without natives");
            false
        }
    }
}
