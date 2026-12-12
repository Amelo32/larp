//! Spawning vehicles, peds and objects, and giving weapons, for SDK mods.
//!
//! Ported from ViceHook (`src/spawn.cpp` and `docs/SPAWNING.md`, MIT, Ethan
//! Aldrich; built on ScriptHook VI's published notes). The game creates
//! entities through async natives that return a task: each call needs the
//! token the *calling* script program uses for the game's own create task
//! type, and the task must be held strongly (the engine's pin helpers) until
//! it is done, or the script runtime reclaims it. ViceHook waits on a fiber;
//! here a request is polled once a tick and its owner hears of it through
//! `EVENT_SPAWNED`. Build 1.0.2.1 only.

use std::collections::HashMap;
use std::sync::Mutex;

use larp_mod_api::abi::{self, Ref, Vec3};
use larp_mod_api::host::natives::ids;

use super::natives;

/// The engine's strong-handle helpers: `pin(holder, object)`, `unpin(holder)`.
const PIN: usize = 0x381_A110;
const UNPIN: usize = 0x205_D410;
/// Both helpers' first bytes on 1.0.2.1 (`push r15; push r14; push r12;
/// push rsi; push rdi; push rbx; sub rsp, ..`): checked before any call.
const HELPER_CODE: [u8; 12] = [
    0x41, 0x57, 0x41, 0x56, 0x41, 0x54, 0x56, 0x57, 0x53, 0x48, 0x83, 0xec,
];

/// Whether the engine helpers are the ones this was written for.
fn helpers_ok() -> bool {
    [PIN, UNPIN]
        .iter()
        .all(|&rva| read::<[u8; 12]>((base() + rva) as u64) == Some(HELPER_CODE))
}
/// The task types' record hashes (the same in every program; tokens differ).
const OBJECT_TASK: u64 = 0x5A67_CA80_1EB4_3EC7;
const VEHICLE_TASK: u64 = 0xB160_382E_3F59_FF92;
const PED_TASK: u64 = 0x50C4_00F3_3D4A_0D55;
const GIVE_TASK: u64 = 0x8DD8_5191_8FCD_CCA4;
/// Ticks a request may take before it is given up (left pinned: releasing a
/// running task corrupts the heap).
const MOST_TICKS: u32 = 300;
/// `joaat("Default")`, the reason a give carries.
const DEFAULT_REASON: u32 = 0xE4DF_46D5;

struct Request {
    owner: usize,
    holder: [u64; 4],
    gives_entity: bool,
    ticks: u32,
}

/// Running requests and finished ones by (owner, id).
struct Book {
    next: i32,
    running: HashMap<i32, Request>,
    done: HashMap<(usize, i32), Result<Ref, i32>>,
}

static BOOK: Mutex<Option<Book>> = Mutex::new(None);

fn book<R>(f: impl FnOnce(&mut Book) -> R) -> R {
    let mut b = BOOK.lock().unwrap_or_else(|e| e.into_inner());
    f(b.get_or_insert_with(|| Book {
        next: 1,
        running: HashMap::new(),
        done: HashMap::new(),
    }))
}

fn base() -> usize {
    super::world::base()
}

fn read<T: crate::memcheck::Plain>(at: u64) -> Option<T> {
    // SAFETY: the title's script runtime objects; the copy never faults.
    unsafe { crate::memcheck::read(at as usize) }
}

/// The calling thread's block of the title's static TLS.
fn tls_block() -> Option<u64> {
    let index = larp_loader::title_tls_index()?;
    let array: u64;
    // SAFETY: reads the TEB's pointer to this thread's TLS array.
    unsafe {
        std::arch::asm!("mov {}, gs:[0x58]", out(reg) array, options(nostack, readonly, preserves_flags))
    };
    read::<u64>(array + u64::from(index) * 8).filter(|&b| b != 0)
}

/// Calls `title + rva` as `fn(a, b)` under the guard.
fn engine_call(rva: usize, a: *mut u64, b: u64) -> bool {
    let f = base() + rva;
    let mut run = || {
        // SAFETY: an engine helper of build 1.0.2.1 with two pointer-sized arguments.
        let f: unsafe extern "C" fn(*mut u64, u64) = unsafe { std::mem::transmute(f) };
        unsafe { f(a, b) };
    };
    super::guarded_fn(&mut run).is_ok()
}

/// The script program the calling game script thread runs.
fn program() -> Option<u64> {
    let ctx = read::<u64>(tls_block()? + 0x1478).filter(|&c| c != 0)?;
    let f4 = read::<u64>(read::<u64>(ctx)? + 0x20)?;
    let size = super::IMAGE_SIZE.load(std::sync::atomic::Ordering::Acquire);
    let b = base() as u64;
    if !(b..b + size).contains(&f4) {
        return None;
    }
    let mut prog = 0u64;
    let mut run = || {
        // SAFETY: the script context's `program()` method (vtable +0x20).
        let f: unsafe extern "C" fn(u64) -> u64 = unsafe { std::mem::transmute(f4) };
        prog = unsafe { f(ctx) };
    };
    super::guarded_fn(&mut run).ok()?;
    (prog != 0 && read::<u32>(prog + 0x144)? != 0).then_some(prog)
}

/// This program's token for a task type: its type ranges are 24-byte
/// entries `{module, ?, first token, end}` at `program + 0x148` (count at
/// `+0x144`); a module's 136-byte type records are at `[module + 0x30]`.
fn token_for(type_hash: u64) -> Option<u32> {
    let prog = program()?;
    let (count, table) = (read::<u32>(prog + 0x144)?, read::<u64>(prog + 0x148)?);
    for i in 0..u64::from(count.min(64)) {
        let e = table + i * 24;
        let (module, first, end) = (read::<u64>(e)?, read::<u32>(e + 16)?, read::<u32>(e + 20)?);
        let records = read::<u64>(module + 0x30)?;
        for t in first..end.min(first + 65_536) {
            if read::<u64>(records + u64::from(t - first) * 136 + 0x10) == Some(type_hash) {
                return Some(t);
            }
        }
    }
    None
}

/// Where a strong handle points now (the collector moves objects).
fn resolve_strong(handle: u32) -> Option<u64> {
    let ctx = read::<u64>(tls_block()? + 0x1470)?;
    let (slots, stride) = (read::<u64>(ctx + 0x1610)?, read::<u32>(ctx + 0x161C)?);
    let v = read::<u64>(slots + u64::from((handle >> 4) & 0xFF_FFFF) * u64::from(stride))?;
    Some(v & 0x00FF_FFFF_FFFF_FFFF)
}

/// Calls a create native with `cells`, pins the task, books the request.
fn start(owner: usize, native: u64, mut cells: Vec<u64>, gives_entity: bool) -> i32 {
    if !natives::in_tick() {
        return abi::ERR_WRONG_THREAD;
    }
    if !helpers_ok() {
        return abi::ERR_UNAVAILABLE;
    }
    let mut ret = [0u64; 16];
    let code = natives::call(native, &mut cells, &mut ret);
    if code != abi::OK {
        return code;
    }
    let task = ret[0];
    let mut holder = [0u64; 4];
    if task == 0
        || read::<[u64; 8]>(task).is_none()
        || !engine_call(PIN, holder.as_mut_ptr(), task)
        || holder[0] as u32 == 0
    {
        tracing::warn!("mod host: a create native gave no task to hold");
        return abi::ERR_INVALID;
    }
    book(|b| {
        let id = b.next;
        b.next = b.next.wrapping_add(1).max(1);
        b.running.insert(
            id,
            Request {
                owner,
                holder,
                gives_entity,
                ticks: 0,
            },
        );
        id
    })
}

pub(crate) fn spawn(owner: usize, kind: u32, model: u64, at: Vec3, heading: f32) -> i32 {
    if !natives::in_tick() {
        return abi::ERR_WRONG_THREAD;
    }
    let (task, native) = match kind {
        abi::SPAWN_VEHICLE => (VEHICLE_TASK, ids::VI_CREATE_VEHICLE_ASYNC),
        abi::SPAWN_PED => (PED_TASK, ids::VI_CREATE_PED_ASYNC),
        abi::SPAWN_OBJECT => (OBJECT_TASK, ids::VI_CREATE_OBJECT_ASYNC),
        _ => return abi::ERR_INVALID,
    };
    let Some(token) = token_for(task) else {
        tracing::warn!(kind, "mod host: no create task type in this script program");
        return abi::ERR_UNAVAILABLE;
    };
    let pos = [
        u64::from(at.x.to_bits()) | u64::from(at.y.to_bits()) << 32,
        u64::from(at.z.to_bits()),
    ];
    let token = u64::from(token);
    let cells = match kind {
        // The 96-byte block as the game's own calls fill it: model at +0x00,
        // -1 at +0x1C, position at +0x20, heading at +0x30, flags 0x10100 at
        // +0x38, -1.0f at +0x54; then the cancel token (0) and the type token.
        abi::SPAWN_VEHICLE => vec![
            model,
            0,
            0,
            0xFFFF_FFFF_0000_0000,
            pos[0],
            pos[1],
            u64::from(heading.to_bits()),
            0x10100,
            0,
            0,
            0xBF80_0000_0000_0000,
            0,
            0,
            token,
        ],
        // Model, position, heading, true, false, true, (unread), a per-call
        // u64 (0), -15793149, true, two cells {0, a managed object}, token.
        abi::SPAWN_PED => vec![
            model,
            pos[0],
            pos[1],
            u64::from(heading.to_bits()),
            1,
            0,
            1,
            0,
            0,
            u64::from((-15_793_149i32) as u32),
            1,
            0,
            0,
            token,
        ],
        // Model, position, false, true, (unread), false, false, 0, cancel, token.
        _ => vec![model, pos[0], pos[1], 0, 1, 0, 0, 0, 0, 0, token],
    };
    start(owner, native, cells, true)
}

/// Gives one weapon as the game's own weapon cheats do:
/// `VI_GIVE_ITEM_TO_PED_ASYNC(ped, request[48 bytes], cancel, token)` with
/// the weapon key at +0x10, mode 2 at +0x18, -1 at +0x1C, the reason at +0x24.
pub(crate) fn give_weapon(owner: usize, ped: Ref, weapon: u32) -> i32 {
    if !natives::in_tick() {
        return abi::ERR_WRONG_THREAD;
    }
    if weapon == 0 || ped.is_none() {
        return abi::ERR_INVALID;
    }
    let Some(token) = token_for(GIVE_TASK) else {
        return abi::ERR_UNAVAILABLE;
    };
    let mut req = [0u32; 12];
    (req[4], req[6], req[7], req[9]) = (weapon, 2, u32::MAX, DEFAULT_REASON);
    let mut cells = vec![ped.a, ped.b];
    cells.extend(
        req.chunks(2)
            .map(|w| u64::from(w[0]) | u64::from(w[1]) << 32),
    );
    cells.extend([0, u64::from(token)]);
    start(owner, ids::VI_GIVE_ITEM_TO_PED_ASYNC, cells, false)
}

/// Polls every running request (on the script thread, each tick). Returns
/// the finished ones: (owner, request, done).
pub(crate) fn poll() -> Vec<(usize, i32, bool)> {
    let running: Vec<(i32, u32, [u64; 4], bool, usize)> = book(|b| {
        b.running
            .iter_mut()
            .map(|(&id, r)| {
                r.ticks += 1;
                (id, r.ticks, r.holder, r.gives_entity, r.owner)
            })
            .collect()
    });
    let mut finished = Vec::new();
    for (id, ticks, mut holder, gives_entity, owner) in running {
        let q = resolve_strong(holder[0] as u32)
            .filter(|&at| at != 0)
            .and_then(read::<[u64; 8]>);
        let outcome = match q {
            Some(q) if (q[2] >> 16) & 0xff == 5 => {
                // Released only once done: an early release corrupted the heap.
                engine_call(UNPIN, holder.as_mut_ptr(), 0);
                if q[4] != 0 {
                    Some(Err(abi::ERR_INVALID))
                } else if gives_entity {
                    let r = Ref { a: q[5], b: q[6] };
                    Some(if r.is_none() {
                        Err(abi::ERR_INVALID)
                    } else {
                        Ok(r)
                    })
                } else {
                    Some(Ok(Ref::NONE))
                }
            }
            _ if ticks >= MOST_TICKS => {
                tracing::warn!(
                    request = id,
                    "mod host: a spawn request not done after {MOST_TICKS} ticks"
                );
                Some(Err(abi::ERR_UNAVAILABLE))
            }
            _ => None,
        };
        if let Some(result) = outcome {
            finished.push((owner, id, result.is_ok()));
            book(|b| {
                b.running.remove(&id);
                if b.done.len() > 1024 {
                    b.done.clear();
                }
                b.done.insert((owner, id), result);
            });
        }
    }
    finished
}

/// What request `id` of `owner` made.
pub(crate) fn result(owner: usize, id: i32) -> Result<Ref, i32> {
    book(|b| {
        if b.running.get(&id).is_some_and(|r| r.owner == owner) {
            return Err(abi::ERR_PENDING);
        }
        b.done
            .get(&(owner, id))
            .copied()
            .unwrap_or(Err(abi::ERR_INVALID))
    })
}
