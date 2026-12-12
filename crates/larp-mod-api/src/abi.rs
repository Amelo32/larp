//! The C ABI between larp and its SDK mods, mirrored by
//! `include/larp_mod.h` (a test keeps the two in step).
//!
//! Rules (see `docs/mod-sdk/design.md`, Versioning): every struct here
//! starts with its ABI version or size; minor versions only append fields;
//! a major bump renames the entry point.

use std::ffi::{c_char, c_void};

/// `major << 16 | minor`.
pub const ABI_VERSION: u32 = (ABI_MAJOR << 16) | ABI_MINOR;
pub const ABI_MAJOR: u32 = 1;
pub const ABI_MINOR: u32 = 0;

/// The symbol a mod exports (`larp_mod_init`).
pub const ENTRY_POINT: &str = "larp_mod_init";

pub const OK: i32 = 0;
/// A bad argument, or a handle that names no live entity.
pub const ERR_INVALID: i32 = -1;
/// Not available on this build or not found yet (natives, an uncalibrated offset).
pub const ERR_UNAVAILABLE: i32 = -2;
/// The address could not be read or written.
pub const ERR_FAULT: i32 = -3;
/// The caller's buffer is too small.
pub const ERR_TOO_SMALL: i32 = -4;
/// The title is not in play (front end, pause, map, loading).
pub const ERR_NOT_IN_PLAY: i32 = -5;
/// Not done yet (a spawn request); ask again on a later tick.
pub const ERR_PENDING: i32 = -6;
/// Only from a mod's callbacks (natives need the game script thread mods run in).
pub const ERR_WRONG_THREAD: i32 = -7;

pub const LOG_ERROR: i32 = 0;
pub const LOG_WARN: i32 = 1;
pub const LOG_INFO: i32 = 2;
pub const LOG_DEBUG: i32 = 3;

pub const EVENT_IN_PLAY_CHANGED: u32 = 1;
pub const EVENT_PLAYER_CHANGED: u32 = 2;
pub const EVENT_VEHICLE_ENTERED: u32 = 3;
pub const EVENT_VEHICLE_EXITED: u32 = 4;
pub const EVENT_GAME_SAVED: u32 = 5;
pub const EVENT_GAME_LOADED: u32 = 6;
pub const EVENT_RELOADED: u32 = 7;
/// A spawn or give request finished: a = request id, b = 1 done, 0 refused.
pub const EVENT_SPAWNED: u32 = 8;

pub const SPAWN_VEHICLE: u32 = 1;
pub const SPAWN_PED: u32 = 2;
pub const SPAWN_OBJECT: u32 = 3;

/// GameInput pad buttons, as larp's input hub and the title see them.
pub mod pad {
    pub const MENU: u32 = 0x1;
    pub const VIEW: u32 = 0x2;
    pub const A: u32 = 0x4;
    pub const B: u32 = 0x8;
    pub const X: u32 = 0x10;
    pub const Y: u32 = 0x20;
    pub const UP: u32 = 0x40;
    pub const DOWN: u32 = 0x80;
    pub const LEFT: u32 = 0x100;
    pub const RIGHT: u32 = 0x200;
    pub const LEFT_SHOULDER: u32 = 0x400;
    pub const RIGHT_SHOULDER: u32 = 0x800;
    pub const LEFT_STICK: u32 = 0x1000;
    pub const RIGHT_STICK: u32 = 0x2000;
}

/// The title's entity handle (index bits 0-16, type bits 17-21, generation above).
pub type Entity = u32;
/// No entity.
pub const NO_ENTITY: Entity = 0;

/// A script entity reference, as natives take and return them (two cells;
/// all zero is none). Not the same as an [`Entity`] handle:
/// [`Api::entity_of_ref`] turns one into the other.
#[repr(C)]
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub struct Ref {
    pub a: u64,
    pub b: u64,
}

impl Ref {
    pub const NONE: Ref = Ref { a: 0, b: 0 };

    pub fn is_none(&self) -> bool {
        self.a == 0 && self.b == 0
    }
}

/// The host's record of one mod; opaque to the mod.
#[repr(C)]
pub struct LarpMod {
    _private: [u8; 0],
}

#[repr(C)]
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Vec3 {
    pub x: f32,
    pub y: f32,
    pub z: f32,
}

#[repr(C)]
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Camera {
    pub position: Vec3,
    /// Unit vector the camera looks along.
    pub forward: Vec3,
    pub fov_degrees: f32,
}

#[repr(C)]
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Pad {
    pub buttons: u32,
    pub left_trigger: f32,
    pub right_trigger: f32,
    pub left_x: f32,
    pub left_y: f32,
    pub right_x: f32,
    pub right_y: f32,
}

/// What a mod forces on pad 0 until it sets another (all zero: nothing).
#[repr(C)]
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct PadOverride {
    /// Buttons the title does not see while held.
    pub hold: u32,
    /// Buttons the title sees pressed.
    pub press: u32,
    /// Bit 0: `left_x`/`left_y` replace the left stick; bit 1: the right
    /// stick; bit 2: the triggers.
    pub analog: u32,
    pub left_x: f32,
    pub left_y: f32,
    pub right_x: f32,
    pub right_y: f32,
    pub left_trigger: f32,
    pub right_trigger: f32,
}

#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct Tick {
    pub size: u32,
    /// 1 while the title is in play (no front end, pause or map).
    pub in_play: i32,
    /// Ticks since the title started (the host's count).
    pub frame: u64,
    /// Seconds since the last tick.
    pub dt: f32,
    _pad: u32,
    /// Seconds since the host started.
    pub time: f64,
}

impl Tick {
    pub fn new(in_play: bool, frame: u64, dt: f32, time: f64) -> Self {
        Tick {
            size: size_of::<Tick>() as u32,
            in_play: in_play as i32,
            frame,
            dt,
            _pad: 0,
            time,
        }
    }
}

#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct Event {
    pub size: u32,
    pub kind: u32,
    pub a: u64,
    pub b: u64,
    /// NUL-terminated UTF-8 or null; valid during the call only.
    pub text: *const c_char,
}

/// Arguments in and results out of one native call: 8-byte cells (an
/// entity [`Ref`] and a vector take two each; a vector is x and y in the
/// first cell, z in the second).
#[repr(C)]
#[derive(Debug, Clone, Copy, Default)]
pub struct NativeCall {
    pub arg_count: u32,
    pub result_count: u32,
    pub args: [u64; 32],
    pub results: [u64; 16],
}


impl PadOverride {
    /// Nothing forced.
    pub const ZERO: PadOverride = PadOverride {
        hold: 0,
        press: 0,
        analog: 0,
        left_x: 0.0,
        left_y: 0.0,
        right_x: 0.0,
        right_y: 0.0,
        left_trigger: 0.0,
        right_trigger: 0.0,
    };
}

/// What the mod fills in from `larp_mod_init`.
#[repr(C)]
pub struct ModDesc {
    /// [`ABI_VERSION`] the mod was built against.
    pub abi_version: u32,
    /// `size_of::<ModDesc>()` as the mod knows it.
    pub size: u32,
    /// NUL-terminated UTF-8, alive as long as the mod is loaded.
    pub name: *const c_char,
    pub version: *const c_char,
    /// Passed back to every callback.
    pub user: *mut c_void,
    pub on_tick: Option<unsafe extern "C" fn(user: *mut c_void, tick: *const Tick)>,
    pub on_event: Option<unsafe extern "C" fn(user: *mut c_void, event: *const Event)>,
    pub on_unload: Option<unsafe extern "C" fn(user: *mut c_void)>,
}

impl ModDesc {
    /// An empty description, sized for this ABI, as the host hands it over.
    pub fn empty() -> Self {
        ModDesc {
            abi_version: 0,
            size: size_of::<ModDesc>() as u32,
            name: std::ptr::null(),
            version: std::ptr::null(),
            user: std::ptr::null_mut(),
            on_tick: None,
            on_event: None,
            on_unload: None,
        }
    }
}

/// `int32_t larp_mod_init(const LarpApi*, LarpMod*, LarpModDesc*)`.
pub type InitFn =
    unsafe extern "C" fn(api: *const Api, me: *mut LarpMod, desc: *mut ModDesc) -> i32;

/// The host's functions. Append-only within a major version: check
/// `size` before using an entry newer than your minimum ABI.
#[repr(C)]
pub struct Api {
    pub abi_version: u32,
    pub size: u32,

    pub log: unsafe extern "C" fn(me: *mut LarpMod, level: i32, message: *const c_char),

    pub key_down: unsafe extern "C" fn(virtual_key: i32) -> i32,
    pub key_pressed: unsafe extern "C" fn(me: *mut LarpMod, virtual_key: i32) -> i32,
    pub pad: unsafe extern "C" fn(slot: u32, out: *mut Pad) -> i32,
    pub pad_override: unsafe extern "C" fn(me: *mut LarpMod, over: *const PadOverride),

    pub text: unsafe extern "C" fn(me: *mut LarpMod, line: *const c_char, rgb: u32),
    pub notify: unsafe extern "C" fn(me: *mut LarpMod, text: *const c_char, millis: u32),

    pub image_base: unsafe extern "C" fn() -> usize,
    pub image_size: unsafe extern "C" fn() -> u64,
    pub build_id: unsafe extern "C" fn() -> *const c_char,
    pub read: unsafe extern "C" fn(address: usize, out: *mut c_void, len: usize) -> i32,
    pub write: unsafe extern "C" fn(address: usize, data: *const c_void, len: usize) -> i32,
    pub title_function: unsafe extern "C" fn(rva: u32, prologue: *const u8, len: usize) -> usize,

    pub player: unsafe extern "C" fn(out: *mut Entity) -> i32,
    pub player_vehicle: unsafe extern "C" fn(out: *mut Entity) -> i32,
    pub entity_position: unsafe extern "C" fn(entity: Entity, out: *mut Vec3) -> i32,
    pub camera: unsafe extern "C" fn(out: *mut Camera) -> i32,

    pub storage_get: unsafe extern "C" fn(
        me: *mut LarpMod,
        key: *const c_char,
        out: *mut c_char,
        cap: usize,
    ) -> i32,
    pub storage_set:
        unsafe extern "C" fn(me: *mut LarpMod, key: *const c_char, value: *const c_char) -> i32,

    pub native_call: unsafe extern "C" fn(hash: u64, call: *mut NativeCall) -> i32,
    pub native_exists: unsafe extern "C" fn(hash: u64) -> i32,
    pub entity_of_ref: unsafe extern "C" fn(r: *const Ref, out: *mut Entity) -> i32,
    pub model_key: unsafe extern "C" fn(name: *const c_char) -> u64,
    pub spawn: unsafe extern "C" fn(
        me: *mut LarpMod,
        kind: u32,
        model: u64,
        at: *const Vec3,
        heading: f32,
    ) -> i32,
    pub give_weapon: unsafe extern "C" fn(me: *mut LarpMod, ped: *const Ref, weapon: u32) -> i32,
    pub spawn_result: unsafe extern "C" fn(me: *mut LarpMod, request: i32, out: *mut Ref) -> i32,
}

/// The [`Api`] entries in order, as `larp_mod.h` names them (the header test).
pub const API_FIELDS: &[&str] = &[
    "log",
    "key_down",
    "key_pressed",
    "pad",
    "pad_override",
    "text",
    "notify",
    "image_base",
    "image_size",
    "build_id",
    "read",
    "write",
    "title_function",
    "player",
    "player_vehicle",
    "entity_position",
    "camera",
    "storage_get",
    "storage_set",
    "native_call",
    "native_exists",
    "entity_of_ref",
    "model_key",
    "spawn",
    "give_weapon",
    "spawn_result",
];

/// Whether the host can run a mod built for `mod_abi` (same major, any minor:
/// a mod built for a newer minor checks the entries it needs by size).
pub fn compatible(mod_abi: u32) -> bool {
    mod_abi >> 16 == ABI_MAJOR
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn layouts_are_the_headers() {
        // The sizes and offsets `larp_mod.h` promises on x64.
        assert_eq!(size_of::<Vec3>(), 12);
        assert_eq!(size_of::<Camera>(), 28);
        assert_eq!(size_of::<Pad>(), 28);
        assert_eq!(size_of::<PadOverride>(), 36);
        assert_eq!(size_of::<Tick>(), 32);
        assert_eq!(std::mem::offset_of!(Tick, time), 24);
        assert_eq!(size_of::<Event>(), 32);
        assert_eq!(size_of::<NativeCall>(), 8 + 32 * 8 + 16 * 8);
        assert_eq!(size_of::<Ref>(), 16);
        assert_eq!(size_of::<ModDesc>(), 56);
        assert_eq!(size_of::<Api>(), 8 + API_FIELDS.len() * 8);
    }

    #[test]
    fn only_the_same_major_is_compatible() {
        assert!(compatible(ABI_VERSION));
        assert!(compatible((ABI_MAJOR << 16) | 7));
        assert!(!compatible((ABI_MAJOR + 1) << 16));
        assert!(!compatible(0));
    }
}
