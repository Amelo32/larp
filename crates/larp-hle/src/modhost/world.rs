//! What the mod host reads from the title: play state, the player and the
//! vehicle they are in, the camera, and entity positions. Build 1.0.2.1
//! only (the caller checks the hash); every read of a pointer the title
//! owns goes through `crate::memcheck`, so a freed object fails a call
//! instead of faulting. Offsets: `docs/mod-sdk/survey.md`.

use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};

use larp_mod_api::abi::{self, Camera, Entity, Vec3};
use larp_mod_api::host::World;
use larp_mod_api::host::calibrate::{self, Calibrator};

use crate::vehicle;

/// An entity's type byte and handle.
const ENTITY_TYPE_AT: u64 = 0x30;
const HANDLE_AT: u64 = 0x9c;
const TYPE_PED: u8 = 3;
const TYPE_VEHICLE: u8 = 2;

/// The image, once the build is known (0: nothing is read).
static BASE: AtomicUsize = AtomicUsize::new(0);
static VIEWPORTS: Mutex<Option<larp_game::hooks::Viewports>> = Mutex::new(None);

/// What the last tick saw: the player's and the vehicle's handle and
/// pointer, and the position calibration.
struct Seen {
    player: Option<(Entity, u64)>,
    vehicle: Option<(Entity, u64)>,
    calibrator: Calibrator,
    logged: bool,
}

static SEEN: Mutex<Seen> = Mutex::new(Seen {
    player: None,
    vehicle: None,
    calibrator: Calibrator::new(),
    logged: false,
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
    let mut s = seen();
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
    s.player = player;
    s.vehicle = vehicle;
    if in_play
        && let Some((_, ptr)) = player
        && s.calibrator.settled().is_none()
    {
        let mut bytes = vec![0u8; calibrate::SPAN];
        // SAFETY: the player entity, checked a ped this tick.
        if unsafe { crate::memcheck::read_bytes(ptr as usize, &mut bytes) }
            && let Some(cam) = camera()
        {
            if let Some(at) = s.calibrator.feed(&bytes, cam.position) {
                tracing::info!(
                    offset = format_args!("{at:#x}"),
                    "mod host: entity position found"
                );
            } else if !s.logged && !s.calibrator.steady().is_empty() {
                s.logged = true;
                tracing::info!(steady = ?s.calibrator.steady(), "mod host: entity position candidates (camera has not moved yet)");
            }
        }
    }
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

/// The entity pointer for `handle`: the player or their vehicle as seen
/// this tick (checked again), or a ped from the ped pool.
fn resolve(handle: Entity) -> Option<u64> {
    let base = base();
    if base == 0 || handle == abi::NO_ENTITY {
        return None;
    }
    let s = seen();
    for (h, ptr) in [s.player, s.vehicle].into_iter().flatten() {
        if h == handle {
            return (read::<u32>(ptr + HANDLE_AT) == Some(handle)).then_some(ptr);
        }
    }
    drop(s);
    // SAFETY: the 1.0.2.1 image; the pool lookup checks the slot's generation.
    unsafe { vehicle::ped_from_pool_ref(base, handle) }
}

pub fn entity_position(handle: Entity) -> Result<Vec3, i32> {
    let Some(at) = seen().calibrator.settled() else {
        return Err(abi::ERR_UNAVAILABLE);
    };
    let ptr = resolve(handle).ok_or(abi::ERR_INVALID)?;
    let [x, y, z] = read::<[f32; 3]>(ptr + at as u64).ok_or(abi::ERR_FAULT)?;
    Ok(Vec3 { x, y, z })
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
