//! The safe side of the ABI, for mods written in Rust.
//!
//! ```ignore
//! struct Hello;
//! impl larp_mod_api::guest::Mod for Hello {
//!     fn init(api: &Api) -> Self { api.notify("hello", 3000); Hello }
//!     fn tick(&mut self, api: &Api, _tick: &Tick) { api.text("hi", 0xffffff); }
//! }
//! larp_mod_api::larp_mod!(Hello, name = "hello", version = "0.1.0");
//! ```
//!
//! Every callback is wrapped in `catch_unwind`: a panic is logged and the
//! game goes on (the host additionally disables a mod that faults).

use std::ffi::{CStr, CString, c_char, c_void};
use std::panic::{AssertUnwindSafe, catch_unwind};

use crate::abi::{self, Camera, Entity, Pad, PadOverride, Ref, Tick, Vec3};

/// The host's functions, bound to this mod.
pub struct Api {
    raw: *const abi::Api,
    me: *mut abi::LarpMod,
}

/// Plain data that any bytes are a valid value of, for [`Api::read`].
///
/// # Safety
/// Every bit pattern of `size_of::<Self>()` bytes is a valid `Self`.
pub unsafe trait Plain: Copy + 'static {}
macro_rules! plain {
    ($($t:ty),*) => { $(unsafe impl Plain for $t {})* };
}
plain!(
    u8, u16, u32, u64, usize, i8, i16, i32, i64, isize, f32, f64, Vec3
);
unsafe impl<T: Plain, const N: usize> Plain for [T; N] {}

fn c(text: &str) -> CString {
    CString::new(text).unwrap_or_else(|_| CString::new(text.replace('\0', " ")).unwrap_or_default())
}

impl Api {
    /// # Safety
    /// `raw` is the host's table, alive while the mod is loaded.
    pub unsafe fn new(raw: *const abi::Api, me: *mut abi::LarpMod) -> Self {
        Api { raw, me }
    }

    fn api(&self) -> &abi::Api {
        // SAFETY: the host's table outlives the mod (`new`).
        unsafe { &*self.raw }
    }

    pub fn abi_version(&self) -> u32 {
        self.api().abi_version
    }

    pub fn log(&self, level: i32, message: &str) {
        let m = c(message);
        // SAFETY: a host entry with a NUL-terminated string.
        unsafe { (self.api().log)(self.me, level, m.as_ptr()) }
    }

    pub fn info(&self, message: &str) {
        self.log(abi::LOG_INFO, message);
    }

    pub fn warn(&self, message: &str) {
        self.log(abi::LOG_WARN, message);
    }

    /// A line of this tick's mod panel, in `0xRRGGBB`.
    pub fn text(&self, line: &str, rgb: u32) {
        let l = c(line);
        // SAFETY: as above.
        unsafe { (self.api().text)(self.me, l.as_ptr(), rgb) }
    }

    pub fn notify(&self, text: &str, millis: u32) {
        let t = c(text);
        // SAFETY: as above.
        unsafe { (self.api().notify)(self.me, t.as_ptr(), millis) }
    }

    pub fn key_down(&self, virtual_key: i32) -> bool {
        // SAFETY: a plain host entry.
        unsafe { (self.api().key_down)(virtual_key) != 0 }
    }

    /// Pressed since this mod's last tick.
    pub fn key_pressed(&self, virtual_key: i32) -> bool {
        // SAFETY: a plain host entry.
        unsafe { (self.api().key_pressed)(self.me, virtual_key) != 0 }
    }

    pub fn pad(&self, slot: u32) -> Option<Pad> {
        let mut pad = Pad::default();
        // SAFETY: a host entry writing one `Pad`.
        (unsafe { (self.api().pad)(slot, &mut pad) } == abi::OK).then_some(pad)
    }

    pub fn pad_override(&self, over: &PadOverride) {
        // SAFETY: a host entry reading one `PadOverride`.
        unsafe { (self.api().pad_override)(self.me, over) }
    }

    pub fn image_base(&self) -> usize {
        // SAFETY: a plain host entry.
        unsafe { (self.api().image_base)() }
    }

    pub fn image_size(&self) -> u64 {
        // SAFETY: a plain host entry.
        unsafe { (self.api().image_size)() }
    }

    pub fn build_id(&self) -> String {
        // SAFETY: the host returns a static NUL-terminated string or null.
        unsafe {
            let p = (self.api().build_id)();
            if p.is_null() {
                String::new()
            } else {
                CStr::from_ptr(p).to_string_lossy().into_owned()
            }
        }
    }

    /// A value at `address`, or `None` if it cannot be read (never faults).
    pub fn read<T: Plain>(&self, address: usize) -> Option<T> {
        let mut out = std::mem::MaybeUninit::<T>::uninit();
        // SAFETY: the host writes all of `out` on `OK`; any bytes are a `T`.
        unsafe {
            ((self.api().read)(address, out.as_mut_ptr().cast(), size_of::<T>()) == abi::OK)
                .then(|| out.assume_init())
        }
    }

    /// A value at `title base + rva`.
    pub fn read_title<T: Plain>(&self, rva: usize) -> Option<T> {
        let base = self.image_base();
        if base == 0 {
            None
        } else {
            self.read(base + rva)
        }
    }

    /// Writes `value` at `address`; `false` if it cannot be written. Never
    /// faults, but can break the game like any memory write.
    pub fn write<T: Plain>(&self, address: usize, value: T) -> bool {
        // SAFETY: the host reads `size_of::<T>()` bytes from `value`.
        unsafe {
            (self.api().write)(address, (&raw const value).cast::<c_void>(), size_of::<T>())
                == abi::OK
        }
    }

    /// The address of `title + rva` if it starts with `prologue` on this build.
    pub fn title_function(&self, rva: u32, prologue: &[u8]) -> Option<usize> {
        // SAFETY: the host reads `prologue.len()` bytes.
        let at = unsafe { (self.api().title_function)(rva, prologue.as_ptr(), prologue.len()) };
        (at != 0).then_some(at)
    }

    pub fn player(&self) -> Option<Entity> {
        let mut e = 0;
        // SAFETY: a host entry writing one handle.
        (unsafe { (self.api().player)(&mut e) } == abi::OK).then_some(e)
    }

    pub fn player_vehicle(&self) -> Option<Entity> {
        let mut e = 0;
        // SAFETY: as above.
        (unsafe { (self.api().player_vehicle)(&mut e) } == abi::OK).then_some(e)
    }

    pub fn entity_position(&self, entity: Entity) -> Result<Vec3, i32> {
        let mut v = Vec3::default();
        // SAFETY: a host entry writing one `Vec3`.
        match unsafe { (self.api().entity_position)(entity, &mut v) } {
            abi::OK => Ok(v),
            e => Err(e),
        }
    }

    pub fn camera(&self) -> Option<Camera> {
        let mut cam = Camera::default();
        // SAFETY: a host entry writing one `Camera`.
        (unsafe { (self.api().camera)(&mut cam) } == abi::OK).then_some(cam)
    }

    pub fn storage_get(&self, key: &str) -> Option<String> {
        let k = c(key);
        let mut buf = vec![0u8; 256];
        // The host returns the value's length and writes it (with a NUL)
        // only when it fits: one retry with the right size at most.
        for _ in 0..2 {
            // SAFETY: the host writes at most `cap` bytes, NUL included.
            let n = unsafe {
                (self.api().storage_get)(
                    self.me,
                    k.as_ptr(),
                    buf.as_mut_ptr().cast::<c_char>(),
                    buf.len(),
                )
            };
            if n < 0 {
                return None;
            }
            let n = n as usize;
            if n < buf.len() {
                buf.truncate(n);
                return Some(String::from_utf8_lossy(&buf).into_owned());
            }
            buf.resize(n + 1, 0);
        }
        None
    }

    /// Sets (`Some`) or deletes (`None`) a stored value.
    pub fn storage_set(&self, key: &str, value: Option<&str>) -> bool {
        let k = c(key);
        let v = value.map(c);
        let vp = v.as_ref().map_or(std::ptr::null(), |v| v.as_ptr());
        // SAFETY: NUL-terminated strings or null.
        unsafe { (self.api().storage_set)(self.me, k.as_ptr(), vp) == abi::OK }
    }

    /// Calls a script native by id with raw cells (see [`crate::natives`]
    /// for typed wrappers). Only from callbacks.
    pub fn native(&self, hash: u64, args: &[u64]) -> Result<[u64; 16], i32> {
        crate::call::raw(self.api(), hash, args)
    }

    pub fn native_exists(&self, hash: u64) -> bool {
        // SAFETY: a plain host entry.
        unsafe { (self.api().native_exists)(hash) != 0 }
    }

    /// The handle of the entity a native's reference names.
    pub fn entity_of_ref(&self, r: Ref) -> Option<Entity> {
        let mut e = 0;
        // SAFETY: host entry with one reference in and one handle out.
        (unsafe { (self.api().entity_of_ref)(&r, &mut e) } == abi::OK).then_some(e)
    }

    /// Asks for a vehicle, ped or object (`abi::SPAWN_*`) of `model` (a
    /// [`crate::hash::model_key`]): the request id, then
    /// [`Event::Spawned`] and [`Api::spawn_result`].
    pub fn spawn(&self, kind: u32, model: u64, at: Vec3, heading: f32) -> Result<i32, i32> {
        // SAFETY: host entry reading one `Vec3`.
        match unsafe { (self.api().spawn)(self.me, kind, model, &at, heading) } {
            n if n > 0 => Ok(n),
            e => Err(e),
        }
    }

    /// Gives a weapon (its joaat key) to a ped, as the game's own cheats do.
    pub fn give_weapon(&self, ped: Ref, weapon: u32) -> Result<i32, i32> {
        // SAFETY: host entry reading one `Ref`.
        match unsafe { (self.api().give_weapon)(self.me, &ped, weapon) } {
            n if n > 0 => Ok(n),
            e => Err(e),
        }
    }

    /// What a request made: `Err(ERR_PENDING)` until it is done.
    pub fn spawn_result(&self, request: i32) -> Result<Ref, i32> {
        let mut r = Ref::NONE;
        // SAFETY: host entry writing one `Ref`.
        match unsafe { (self.api().spawn_result)(self.me, request, &mut r) } {
            abi::OK => Ok(r),
            e => Err(e),
        }
    }
}

/// An event, decoded.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Event {
    InPlay(bool),
    PlayerChanged { old: Entity, new: Entity },
    VehicleEntered(Entity),
    VehicleExited(Entity),
    GameSaved(String),
    GameLoaded(String),
    Reloaded,
    Spawned { request: i32, ok: bool },
    Other(u32),
}

impl Event {
    /// # Safety
    /// `text` in `raw` is null or a NUL-terminated string.
    pub unsafe fn decode(raw: &abi::Event) -> Event {
        let text = || {
            if raw.text.is_null() {
                String::new()
            } else {
                // SAFETY: the caller's promise.
                unsafe { CStr::from_ptr(raw.text) }
                    .to_string_lossy()
                    .into_owned()
            }
        };
        match raw.kind {
            abi::EVENT_IN_PLAY_CHANGED => Event::InPlay(raw.a != 0),
            abi::EVENT_PLAYER_CHANGED => Event::PlayerChanged {
                old: raw.a as Entity,
                new: raw.b as Entity,
            },
            abi::EVENT_VEHICLE_ENTERED => Event::VehicleEntered(raw.a as Entity),
            abi::EVENT_VEHICLE_EXITED => Event::VehicleExited(raw.a as Entity),
            abi::EVENT_GAME_SAVED => Event::GameSaved(text()),
            abi::EVENT_GAME_LOADED => Event::GameLoaded(text()),
            abi::EVENT_RELOADED => Event::Reloaded,
            abi::EVENT_SPAWNED => Event::Spawned {
                request: raw.a as i32,
                ok: raw.b != 0,
            },
            other => Event::Other(other),
        }
    }
}

/// A mod.
pub trait Mod: Sized + 'static {
    fn init(api: &Api) -> Self;
    fn tick(&mut self, api: &Api, tick: &Tick);
    fn event(&mut self, _api: &Api, _event: &Event) {}
    fn unload(&mut self, _api: &Api) {}
}

struct State<M> {
    api: Api,
    m: M,
}

fn panicked(api: &Api, what: &str) {
    api.log(abi::LOG_ERROR, &format!("panic in {what}; the mod goes on"));
}

unsafe extern "C" fn on_tick<M: Mod>(user: *mut c_void, tick: *const Tick) {
    // SAFETY: `user` is the `State<M>` made by `init`; the host passes a live tick.
    let (s, tick) = unsafe { (&mut *user.cast::<State<M>>(), &*tick) };
    if catch_unwind(AssertUnwindSafe(|| s.m.tick(&s.api, tick))).is_err() {
        panicked(&s.api, "tick");
    }
}

unsafe extern "C" fn on_event<M: Mod>(user: *mut c_void, event: *const abi::Event) {
    // SAFETY: as above; the host's event text is valid during the call.
    let (s, event) = unsafe { (&mut *user.cast::<State<M>>(), Event::decode(&*event)) };
    if catch_unwind(AssertUnwindSafe(|| s.m.event(&s.api, &event))).is_err() {
        panicked(&s.api, "event");
    }
}

unsafe extern "C" fn on_unload<M: Mod>(user: *mut c_void) {
    // SAFETY: made by `init` with `Box::into_raw`; the host calls this once.
    let mut s = unsafe { Box::from_raw(user.cast::<State<M>>()) };
    let State { api, m } = &mut *s;
    if catch_unwind(AssertUnwindSafe(|| m.unload(api))).is_err() {
        panicked(api, "unload");
    }
}

/// `larp_mod_init` for `M` (what [`larp_mod!`](crate::larp_mod) exports).
///
/// # Safety
/// The host's arguments; `name` and `version` end with a NUL.
pub unsafe fn init<M: Mod>(
    api: *const abi::Api,
    me: *mut abi::LarpMod,
    desc: *mut abi::ModDesc,
    name: &'static str,
    version: &'static str,
) -> i32 {
    if api.is_null() || desc.is_null() || !name.ends_with('\0') || !version.ends_with('\0') {
        return abi::ERR_INVALID;
    }
    // SAFETY: the host's table and record.
    let api = {
        crate::call::set_table(api);
        // SAFETY: the host's table and record.
        unsafe { Api::new(api, me) }
    };
    let Ok(m) = catch_unwind(AssertUnwindSafe(|| M::init(&api))) else {
        panicked(&api, "init");
        return abi::ERR_INVALID;
    };
    let user = Box::into_raw(Box::new(State { api, m }));
    // SAFETY: the host's description, sized at least for ABI 1.0 (it set `size`).
    unsafe {
        let d = &mut *desc;
        d.abi_version = abi::ABI_VERSION;
        d.name = name.as_ptr().cast();
        d.version = version.as_ptr().cast();
        d.user = user.cast();
        d.on_tick = Some(on_tick::<M>);
        d.on_event = Some(on_event::<M>);
        d.on_unload = Some(on_unload::<M>);
    }
    abi::OK
}

/// Exports `larp_mod_init` for a [`Mod`] type.
#[macro_export]
macro_rules! larp_mod {
    ($ty:ty, name = $name:literal, version = $version:literal) => {
        /// The larp mod SDK entry point.
        ///
        /// # Safety
        /// Called by larp's mod host with its own arguments.
        #[unsafe(no_mangle)]
        pub unsafe extern "C" fn larp_mod_init(
            api: *const $crate::abi::Api,
            me: *mut $crate::abi::LarpMod,
            desc: *mut $crate::abi::ModDesc,
        ) -> i32 {
            // SAFETY: forwarded from the host.
            unsafe {
                $crate::guest::init::<$ty>(
                    api,
                    me,
                    desc,
                    concat!($name, "\0"),
                    concat!($version, "\0"),
                )
            }
        }
    };
}

/// A sphere in the world, with a little hysteresis so standing on its edge
/// does not flicker in and out.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Area {
    pub center: Vec3,
    pub radius: f32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Crossing {
    Entered,
    Left,
}

impl Area {
    /// Leaving takes this much more than the radius.
    pub const SLACK: f32 = 1.1;

    fn dist2(&self, p: Vec3) -> f32 {
        let (dx, dy, dz) = (
            p.x - self.center.x,
            p.y - self.center.y,
            p.z - self.center.z,
        );
        dx * dx + dy * dy + dz * dz
    }

    pub fn contains(&self, p: Vec3) -> bool {
        self.dist2(p) <= self.radius * self.radius
    }
}

/// Whether something is inside an [`Area`], and when it crosses.
#[derive(Debug, Default, Clone, Copy)]
pub struct AreaWatch {
    pub inside: bool,
}

impl AreaWatch {
    pub fn update(&mut self, area: &Area, p: Vec3) -> Option<Crossing> {
        let out = area.radius * Area::SLACK;
        if !self.inside && area.contains(p) {
            self.inside = true;
            Some(Crossing::Entered)
        } else if self.inside && area.dist2(p) > out * out {
            self.inside = false;
            Some(Crossing::Left)
        } else {
            None
        }
    }
}

/// A list menu drawn on the mod panel and driven by the mod's own input.
#[derive(Debug, Clone, Default)]
pub struct Menu {
    pub title: String,
    pub items: Vec<String>,
    pub selected: usize,
    pub open: bool,
}

/// What one step of a [`Menu`] did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Choice {
    None,
    Picked(usize),
    Closed,
}

/// The menu's input for one tick.
#[derive(Debug, Clone, Copy, Default)]
pub struct MenuInput {
    pub up: bool,
    pub down: bool,
    pub accept: bool,
    pub back: bool,
}

impl Menu {
    pub fn new(title: &str, items: &[&str]) -> Self {
        Menu {
            title: title.into(),
            items: items.iter().map(|s| (*s).into()).collect(),
            selected: 0,
            open: false,
        }
    }

    pub fn step(&mut self, input: MenuInput) -> Choice {
        if !self.open || self.items.is_empty() {
            return Choice::None;
        }
        let n = self.items.len();
        if input.up {
            self.selected = (self.selected + n - 1) % n;
        }
        if input.down {
            self.selected = (self.selected + 1) % n;
        }
        if input.back {
            self.open = false;
            return Choice::Closed;
        }
        if input.accept {
            return Choice::Picked(self.selected);
        }
        Choice::None
    }

    /// The input from the arrow keys, Enter and Backspace, and the D-pad, A and B.
    pub fn input(api: &Api) -> MenuInput {
        const VK_BACK: i32 = 0x08;
        const VK_RETURN: i32 = 0x0D;
        const VK_UP: i32 = 0x26;
        const VK_DOWN: i32 = 0x28;
        MenuInput {
            up: api.key_pressed(VK_UP),
            down: api.key_pressed(VK_DOWN),
            accept: api.key_pressed(VK_RETURN),
            back: api.key_pressed(VK_BACK),
        }
    }

    /// Lines to draw, the selected one marked.
    pub fn lines(&self) -> Vec<(String, u32)> {
        let mut out = vec![(self.title.clone(), 0xFFD27F)];
        for (i, item) in self.items.iter().enumerate() {
            let mark = if i == self.selected { "> " } else { "  " };
            out.push((
                format!("{mark}{item}"),
                if i == self.selected {
                    0xFFFFFF
                } else {
                    0xA0A8B8
                },
            ));
        }
        out
    }

    /// Draws the menu if it is open.
    pub fn draw(&self, api: &Api) {
        if self.open {
            for (line, rgb) in self.lines() {
                api.text(&line, rgb);
            }
        }
    }

    /// The pad buttons an open menu keeps from the game (D-pad, A, B).
    pub fn held_buttons(&self) -> u32 {
        use abi::pad::*;
        if self.open { UP | DOWN | A | B } else { 0 }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn crossing_an_area_has_slack() {
        let area = Area {
            center: Vec3 {
                x: 0.0,
                y: 0.0,
                z: 0.0,
            },
            radius: 10.0,
        };
        let mut w = AreaWatch::default();
        let at = |x| Vec3 { x, y: 0.0, z: 0.0 };
        assert_eq!(w.update(&area, at(20.0)), None);
        assert_eq!(w.update(&area, at(9.0)), Some(Crossing::Entered));
        assert_eq!(w.update(&area, at(10.5)), None, "inside the slack");
        assert_eq!(w.update(&area, at(11.5)), Some(Crossing::Left));
        assert_eq!(
            w.update(&area, at(10.5)),
            None,
            "not back in until inside the radius"
        );
    }

    #[test]
    fn a_menu_wraps_picks_and_closes() {
        let mut m = Menu::new("Property", &["Buy", "Enter", "Leave"]);
        assert_eq!(
            m.step(MenuInput {
                down: true,
                ..Default::default()
            }),
            Choice::None,
            "closed menus ignore input"
        );
        m.open = true;
        m.step(MenuInput {
            up: true,
            ..Default::default()
        });
        assert_eq!(m.selected, 2);
        m.step(MenuInput {
            down: true,
            ..Default::default()
        });
        assert_eq!(m.selected, 0);
        assert_eq!(
            m.step(MenuInput {
                accept: true,
                ..Default::default()
            }),
            Choice::Picked(0)
        );
        assert_eq!(m.lines()[1].0, "> Buy");
        assert_eq!(m.held_buttons() & abi::pad::A, abi::pad::A);
        assert_eq!(
            m.step(MenuInput {
                back: true,
                ..Default::default()
            }),
            Choice::Closed
        );
        assert!(!m.open);
        assert_eq!(m.held_buttons(), 0);
    }

    #[test]
    fn events_decode() {
        let name = c"SARC0001";
        let raw = |kind, a, b, text: *const c_char| abi::Event {
            size: 32,
            kind,
            a,
            b,
            text,
        };
        // SAFETY: null or static NUL-terminated text.
        unsafe {
            assert_eq!(
                Event::decode(&raw(abi::EVENT_IN_PLAY_CHANGED, 1, 0, std::ptr::null())),
                Event::InPlay(true)
            );
            assert_eq!(
                Event::decode(&raw(abi::EVENT_PLAYER_CHANGED, 5, 6, std::ptr::null())),
                Event::PlayerChanged { old: 5, new: 6 }
            );
            assert_eq!(
                Event::decode(&raw(abi::EVENT_GAME_SAVED, 0, 0, name.as_ptr())),
                Event::GameSaved("SARC0001".into())
            );
            assert_eq!(
                Event::decode(&raw(abi::EVENT_GAME_LOADED, 0, 0, std::ptr::null())),
                Event::GameLoaded(String::new())
            );
            assert_eq!(
                Event::decode(&raw(99, 0, 0, std::ptr::null())),
                Event::Other(99)
            );
        }
    }
}
