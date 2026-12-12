//! What the mod host reads from the title: play state, the player and the
//! vehicle they are in, the camera, entity positions, and the entity behind
//! a native's script reference. Build 1.0.2.1 only (the caller checks the
//! hash); every read of a pointer the title owns goes through
//! `crate::memcheck`, so a freed object fails a call instead of faulting.
//!
//! The entity layout, the per-type pools and the script-reference lookup
//! are VIper's (`crates/viper-layout/src/game.rs`, GPL-3.0-or-later,
//! viper-community); offsets: `docs/mod-sdk/survey.md`.

use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};

use larp_mod_api::abi::{self, Camera, Entity, Ref, Vec3};
use larp_mod_api::host::World;
use larp_mod_api::host::position;

use crate::vehicle;

/// An entity's type byte and handle.
const ENTITY_TYPE_AT: u64 = 0x30;
const HANDLE_AT: u64 = 0x9c;
const TYPE_PED: u8 = 3;
const TYPE_VEHICLE: u8 = 2;
/// `Pool* [32]`: each entity type's pool (VIper `ENTITY_TYPE_POOLS`).
const ENTITY_TYPE_POOLS: usize = 0x0ABB_E7C0;
/// `CEntity* ScriptHandle_ToEntity(const Handle16*)` (VIper
/// `SCRIPT_HANDLE_TO_ENTITY`) and its first bytes.
const SCRIPT_HANDLE_TO_ENTITY: usize = 0x0035_0170;
const SCRIPT_HANDLE_TO_ENTITY_CODE: [u8; 10] =
    [0x56, 0x48, 0x83, 0xec, 0x20, 0xe8, 0x56, 0x71, 0x0e, 0x00];

/// The image, once the build is known (0: nothing is read).
static BASE: AtomicUsize = AtomicUsize::new(0);
static VIEWPORTS: Mutex<Option<larp_game::hooks::Viewports>> = Mutex::new(None);

/// What the last tick saw: the player's and the vehicle's handle and pointer.
struct Seen {
    player: Option<(Entity, u64)>,
    vehicle: Option<(Entity, u64)>,
}

static SEEN: Mutex<Seen> = Mutex::new(Seen {
    player: None,
    vehicle: None,
});

fn seen() -> std::sync::MutexGuard<'static, Seen> {
    SEEN.lock().unwrap_or_else(|e| e.into_inner())
}

/// # Safety
/// `base` is the mapped image of build 1.0.2.1.
pub unsafe fn install(base: usize, viewports: Option<larp_game::hooks::Viewports>) {
    // SAFETY: the caller's promise; `vehicle` reads play state from it.
    unsafe { vehicle::know_image(base) };
    *VIEWPORTS.lock().unwrap_or_else(|e| e.into_inner()) = viewports;
    BASE.store(base, Ordering::Release);
}

pub fn base() -> usize {
    BASE.load(Ordering::Acquire)
}

fn read<T: crate::memcheck::Plain>(at: u64) -> Option<T> {
    // SAFETY: title memory (an image global or an object it points at);
    // the watched copy fails instead of faulting on a freed page.
    unsafe { crate::memcheck::read(at as usize) }
}

/// The entity at `ptr` if it is of `kind`, with its handle.
fn entity(ptr: u64, kind: u8) -> Option<(Entity, u64)> {
    if !vehicle::ptr_ok(ptr) || read::<u8>(ptr + ENTITY_TYPE_AT)? != kind {
        return None;
    }
    let handle = read::<u32>(ptr + HANDLE_AT)?;
    (handle != abi::NO_ENTITY).then_some((handle, ptr))
}

/// Reads the world for this tick and keeps what it found for the API.
pub fn update() -> World {
    let base = base();
    if base == 0 {
        return World::default();
    }
    let in_play = vehicle::playing();
    let player =
        read::<u64>((base + vehicle::LOCAL_PLAYER) as u64).and_then(|p| entity(p, TYPE_PED));
    // SAFETY: the 1.0.2.1 image; the player was checked a ped. The
    // function's own reads are pointer-checked (as for keyboard driving).
    let vehicle = player
        .and_then(|(handle, ptr)| unsafe { vehicle::vehicle_ped_is_in(base, ptr, handle) })
        .and_then(|v| entity(v, TYPE_VEHICLE));
    let mut s = seen();
    s.player = player;
    s.vehicle = vehicle;
    World {
        in_play,
        player: player.map_or(0, |p| p.0),
        vehicle: vehicle.map_or(0, |v| v.0),
    }
}

pub fn player() -> Option<Entity> {
    seen().player.map(|p| p.0)
}

pub fn player_vehicle() -> Option<Entity> {
    seen().vehicle.map(|v| v.0)
}

/// The slot `handle` names in its type's pool, generation checked
/// (VIper `pool`: storage +0, stride u32 +8, capacity u32 +0xC, flags
/// pointer +0x28, live mask u32 +0x30; generation bits 17-26).
fn from_pool(base: usize, handle: Entity) -> Option<u64> {
    let index = u64::from(handle & 0x1_FFFF);
    let kind = (handle >> 17) & 0x1f;
    let pool = read::<u64>((base + ENTITY_TYPE_POOLS) as u64 + u64::from(kind) * 8)
        .filter(|&p| vehicle::ptr_ok(p))?;
    let (storage, stride, capacity) = (
        read::<u64>(pool)?,
        read::<u32>(pool + 8)?,
        read::<u32>(pool + 0xC)?,
    );
    let (flags, live) = (read::<u64>(pool + 0x28)?, read::<u32>(pool + 0x30)?);
    if index >= u64::from(capacity) || !(1..=0x4_0000).contains(&stride) || live == 0 {
        return None;
    }
    let flag = read::<u32>(flags + index * 4)?;
    if live & !flag != 0 || (flag & 0x07FE_0000) != (handle & 0x07FE_0000) {
        return None;
    }
    let ptr = storage.checked_add(index * u64::from(stride))?;
    (vehicle::ptr_ok(ptr) && read::<u32>(ptr + HANDLE_AT) == Some(handle)).then_some(ptr)
}

pub fn entity_position(handle: Entity) -> Result<Vec3, i32> {
    let base = base();
    if base == 0 || handle == abi::NO_ENTITY {
        return Err(abi::ERR_INVALID);
    }
    let ptr = from_pool(base, handle).ok_or(abi::ERR_INVALID)?;
    let packed = read::<[u8; 16]>(ptr + position::AT as u64).ok_or(abi::ERR_FAULT)?;
    position::decode(&packed).ok_or(abi::ERR_FAULT)
}

/// The handle of the entity a script reference names, through the game's
/// own lookup (under its handle table's lock; on the mods' script thread).
pub fn entity_of_ref(r: Ref) -> Result<Entity, i32> {
    let base = base();
    if base == 0 || r.is_none() {
        return Err(abi::ERR_INVALID);
    }
    if read::<[u8; 10]>((base + SCRIPT_HANDLE_TO_ENTITY) as u64)
        != Some(SCRIPT_HANDLE_TO_ENTITY_CODE)
    {
        return Err(abi::ERR_UNAVAILABLE);
    }
    let handle16 = [r.a, r.b];
    let mut ptr = 0u64;
    let mut run = || {
        // SAFETY: the game's lookup of a 16-byte script handle, build 1.0.2.1.
        let f: unsafe extern "C" fn(*const [u64; 2]) -> u64 =
            unsafe { std::mem::transmute(base + SCRIPT_HANDLE_TO_ENTITY) };
        ptr = unsafe { f(&handle16) };
    };
    super::guarded_fn(&mut run).map_err(|_| abi::ERR_FAULT)?;
    if !vehicle::ptr_ok(ptr) {
        return Err(abi::ERR_INVALID);
    }
    read::<u32>(ptr + HANDLE_AT)
        .filter(|&h| h != 0)
        .ok_or(abi::ERR_FAULT)
}

/// The game's camera, from the viewport record the frame is drawn with
/// (rows right, up, back and position).
pub fn camera() -> Option<Camera> {
    let base = base() as u64;
    let v = (*VIEWPORTS.lock().unwrap_or_else(|e| e.into_inner()))?;
    if base == 0 {
        return None;
    }
    let index = v
        .index
        .iter()
        .filter_map(|&at| read::<i32>(base + at as u64))
        .find(|i| (0..16).contains(i))?;
    let record = base + v.table as u64 + index as u64 * v.record as u64;
    let m = read::<[[f32; 4]; 4]>(record + v.camera as u64)?;
    let [_, _, fov_degrees, _] = read::<[f32; 4]>(record + v.perspective as u64)?;
    let position = Vec3 {
        x: m[3][0],
        y: m[3][1],
        z: m[3][2],
    };
    let forward = Vec3 {
        x: -m[2][0],
        y: -m[2][1],
        z: -m[2][2],
    };
    let finite = [
        position.x, position.y, position.z, forward.x, forward.y, forward.z,
    ]
    .iter()
    .all(|c| c.is_finite());
    finite.then_some(Camera {
        position,
        forward,
        fov_degrees,
    })
}
