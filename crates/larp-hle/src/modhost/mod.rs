//! The mod SDK's host (`docs/mod-sdk/design.md`): loads the DLLs in
//! `mods\sdk\`, hands each the `LarpApi` table (`larp_mod_api::abi`), and
//! runs their callbacks on the title's update thread from the in-game tick
//! (`apps/larp` `hooks.rs` `ingame_ticking`), each under an exception guard
//! that disables a mod that faults instead of letting it end the game.
//!
//! State is split by who touches it: the loaded mods only by the update
//! thread ([`MODS`], locked for the whole tick, never by an API entry); each
//! mod's own record ([`ModState`], behind the `LarpMod*` it is given) by its
//! callbacks; the input snapshot by larp's input thread ([`input`]) and the
//! API; pending events by the save module ([`game_saved`]) and the tick.

mod loader;
mod natives;
mod spawn;
mod world;

use std::ffi::{CStr, CString, c_char, c_void};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};
use std::time::Instant;

use larp_mod_api::abi::{self, Pad, PadOverride};
use larp_mod_api::host::store::Store;
use larp_mod_api::host::{self, KeyEdges, Keys, Line, Notifications, Panel, Pending, Show, World};

/// Pads larp's input hub reads.
pub const PADS: usize = 4;

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// One mod's record: what its `LarpMod*` points at.
pub(crate) struct ModState {
    /// The DLL's file stem: the storage folder and the name in the log.
    id: String,
    lines: Mutex<Vec<Line>>,
    edges: Mutex<KeyEdges>,
    store: Mutex<(Store, f64)>,
    store_path: Option<PathBuf>,
    over: Mutex<PadOverride>,
}

impl ModState {
    fn new(id: &str) -> Self {
        let store_path = DATA_DIR.get().map(|d| d.join(id).join("store.kv"));
        let store = store_path.as_deref().map(Store::load).unwrap_or_default();
        ModState {
            id: id.to_owned(),
            lines: Mutex::new(Vec::new()),
            edges: Mutex::new(KeyEdges::default()),
            store: Mutex::new((store, 0.0)),
            store_path,
            over: Mutex::new(PadOverride::default()),
        }
    }

    fn as_mod(self: &Arc<Self>) -> *mut abi::LarpMod {
        Arc::as_ptr(self).cast_mut().cast()
    }

    /// Writes the storage if it changed, at most once a second unless `now`
    /// is forced (a save of the game, an unload).
    fn save_store(&self, now: f64, force: bool) {
        let Some(path) = &self.store_path else { return };
        let mut store = lock(&self.store);
        if store.0.dirty() && (force || now - store.1 >= 1.0) {
            store.1 = now;
            if let Err(error) = store.0.save(path) {
                tracing::warn!(mod_id = %self.id, %error, "mod host: storage not written");
            }
        }
    }
}

/// The mod for a `LarpMod*` an API entry was given.
///
/// # Safety
/// `me` is null or the pointer the host gave a loaded mod.
unsafe fn state<'a>(me: *mut abi::LarpMod) -> Option<&'a ModState> {
    // SAFETY: the caller's promise; the record lives while the mod is loaded.
    unsafe { me.cast::<ModState>().as_ref() }
}

/// A loaded mod.
pub(crate) struct Loaded {
    state: Arc<ModState>,
    name: String,
    lib: loader::Library,
    desc: abi::ModDesc,
    /// Disabled after a fault: never called again.
    disabled: bool,
}

// SAFETY: a loaded mod's module handle and description pointers name the
// mod's own code and data; they are used only under `MODS`, by one thread
// at a time, and the mod is told its callbacks run on the update thread.
unsafe impl Send for Loaded {}

#[derive(Default)]
struct Input {
    keys: Keys,
    pads: [Option<Pad>; PADS],
}

static INSTALLED: AtomicBool = AtomicBool::new(false);
static IMAGE_SIZE: AtomicU64 = AtomicU64::new(0);
static BUILD_ID: OnceLock<CString> = OnceLock::new();
static START: OnceLock<Instant> = OnceLock::new();
/// `<data>\<title id>\mods`: each mod's storage folder.
static DATA_DIR: OnceLock<PathBuf> = OnceLock::new();
static MODS: Mutex<Vec<Loaded>> = Mutex::new(Vec::new());
static INPUT: Mutex<Input> = Mutex::new(Input {
    keys: Keys::EMPTY,
    pads: [None; PADS],
});
static PENDING: Mutex<Vec<Pending>> = Mutex::new(Vec::new());
static NOTES: Mutex<Notifications> = Mutex::new(Notifications::new());
/// The pad override of every mod together, for the input thread.
static OVERRIDE: Mutex<PadOverride> = Mutex::new(PadOverride::ZERO);

struct TickState {
    world: World,
    last: f64,
    frame: u64,
    panel: Panel,
    next_reload_check: f64,
}

static TICK: Mutex<TickState> = Mutex::new(TickState {
    world: World {
        in_play: false,
        player: 0,
        vehicle: 0,
    },
    last: 0.0,
    frame: 0,
    panel: Panel::new(),
    next_reload_check: 0.0,
});

fn now() -> f64 {
    START.get_or_init(Instant::now).elapsed().as_secs_f64()
}

/// Loads the SDK mods for the title image (`blake3_hex`, `size` bytes at
/// `base`); `data_dir` is the title's data folder (beside its saves). Only
/// on the known build: elsewhere every offset would be wrong, so nothing
/// loads. Call after the hooks are placed and before the title runs.
///
/// # Safety
/// `base` is the mapped title image of `size` bytes; no title thread runs.
pub unsafe fn install(blake3_hex: &str, base: usize, size: usize, data_dir: PathBuf) {
    if std::env::var("LARP_NO_MODS").is_ok_and(|v| v.trim() == "1") {
        summary(Summary::Off("LARP_NO_MODS=1"));
        return;
    }
    let files = loader::files();
    if !larp_core::switch::on(SWITCH) {
        if !files.is_empty() {
            tracing::info!(
                found = files.len(),
                "mod host: {SWITCH} is off: SDK mods not loaded"
            );
        }
        summary(Summary::Off("LARP_MOD_SDK off"));
        return;
    }
    if files.is_empty() {
        summary(Summary::Loaded {
            loaded: 0,
            failed: 0,
            natives: 0,
            script: false,
        });
        return;
    }
    if larp_game::hooks::hooks(blake3_hex).is_none()
        || blake3_hex != larp_game::KNOWN_BUILDS[0].blake3
    {
        tracing::warn!(
            "mod host: unknown build, {} SDK mod(s) not loaded",
            files.len()
        );
        summary(Summary::Off("unknown game build"));
        return;
    }
    let _ = START.get_or_init(Instant::now);
    let _ = BUILD_ID.set(CString::new(blake3_hex).unwrap_or_default());
    let _ = DATA_DIR.set(data_dir);
    IMAGE_SIZE.store(size as u64, Ordering::Release);
    let viewports = larp_game::hooks::hooks(blake3_hex).and_then(|h| h.viewports);
    // SAFETY: the caller's promise.
    unsafe { world::install(base, viewports) };
    // SAFETY: the mapped image, before the title runs.
    let bound = unsafe { natives::bind(base) };
    // SAFETY: as above; the handlers were just bound.
    let script = bound > 0 && unsafe { natives::place_tick() };
    tracing::info!(
        natives = bound,
        script_thread = script,
        "mod host: natives bound"
    );
    let mut mods = lock(&MODS);
    let mut failed = 0;
    for file in files {
        match loader::load(&file) {
            Ok(m) => {
                tracing::info!(mod_name = %m.name, path = %file.display(), "mod host: SDK mod loaded");
                mods.push(m);
            }
            Err(why) => {
                failed += 1;
                tracing::warn!(path = %file.display(), why, "mod host: SDK mod not loaded");
                notify_host(&format!("Mod {} not loaded: {why}", loader::stem(&file)));
            }
        }
    }
    INSTALLED.store(!mods.is_empty(), Ordering::Release);
    summary(Summary::Loaded {
        loaded: mods.len(),
        failed,
        natives: bound,
        script,
    });
}

/// The switch for the whole mod host (off by default): `LarpLauncher`'s
/// Mods checkbox sets it.
pub const SWITCH: &str = "LARP_MOD_SDK";

enum Summary {
    Off(&'static str),
    Loaded {
        loaded: usize,
        failed: usize,
        natives: usize,
        script: bool,
    },
}

/// The one line a launcher reads (stdout, which the launchers log, and the
/// log): `mod sdk        off (<why>)` or
/// `mod sdk        <n> loaded, <m> failed, <k> natives, script thread yes|no`.
fn summary(s: Summary) {
    let line = summary_line(&s);
    println!("mod sdk        {line}");
    tracing::info!("mod host: {line}");
}

fn summary_line(s: &Summary) -> String {
    match s {
        Summary::Off(why) => format!("off ({why})"),
        Summary::Loaded {
            loaded,
            failed,
            natives,
            script,
        } => format!(
            "{loaded} loaded, {failed} failed, {natives} natives, script thread {}",
            if *script { "yes" } else { "no" }
        ),
    }
}

/// A notification from larp itself.
fn notify_host(text: &str) {
    lock(&NOTES).push(text.to_owned(), 6000, now());
}

/// What larp's input thread read this poll: the pads and the keys down.
pub fn input(pads: [Option<Pad>; PADS], keys: impl IntoIterator<Item = u8>) {
    if !INSTALLED.load(Ordering::Acquire) {
        return;
    }
    let mut input = lock(&INPUT);
    input.pads = pads;
    input.keys = Keys::from_codes(keys);
}

/// The mods' pad override (nothing while none is loaded).
pub fn pad_override() -> Option<PadOverride> {
    if !INSTALLED.load(Ordering::Acquire) {
        return None;
    }
    let over = *lock(&OVERRIDE);
    (over != PadOverride::ZERO).then_some(over)
}

/// The title committed a save container (`modules::xgamesave`).
pub fn game_saved(container: &str) {
    if INSTALLED.load(Ordering::Acquire) && container.starts_with("SARC") {
        lock(&PENDING).push(Pending::with_text(abi::EVENT_GAME_SAVED, container));
    }
}

/// The title read a save container.
pub fn game_loaded(container: &str) {
    if INSTALLED.load(Ordering::Acquire) && container.starts_with("SARC") {
        lock(&PENDING).push(Pending::with_text(abi::EVENT_GAME_LOADED, container));
    }
}

/// Calls `f(a, b)` of a mod under the guard: the exception code and address
/// if it faulted.
fn guarded(
    f: unsafe extern "C" fn(*mut c_void, *mut c_void),
    a: *mut c_void,
    b: *mut c_void,
) -> Result<(), (u32, usize)> {
    #[cfg(windows)]
    {
        unsafe extern "C" {
            fn larp_mod_guarded_call(
                f: unsafe extern "C" fn(*mut c_void, *mut c_void),
                a: *mut c_void,
                b: *mut c_void,
                address: *mut *mut c_void,
            ) -> u32;
        }
        let mut address = std::ptr::null_mut();
        // SAFETY: a mod's callback with the arguments it was declared with
        // (one or two pointers; a second one is ignored by a one-argument
        // callback in the x64 convention).
        match unsafe { larp_mod_guarded_call(f, a, b, &mut address) } {
            0 => Ok(()),
            code => Err((code, address as usize)),
        }
    }
    #[cfg(not(windows))]
    {
        // SAFETY: as above, unguarded.
        unsafe { f(a, b) };
        Ok(())
    }
}

/// `desc`'s callbacks as two-pointer functions for [`guarded`].
fn as_call2<A, B>(
    f: unsafe extern "C" fn(*mut c_void, A) -> B,
) -> unsafe extern "C" fn(*mut c_void, *mut c_void) {
    // SAFETY: pointer-sized arguments and an ignored return in the C
    // convention of x64: the same call.
    unsafe {
        std::mem::transmute::<usize, unsafe extern "C" fn(*mut c_void, *mut c_void)>(f as usize)
    }
}

/// Runs `f` under the exception guard (engine calls made for mods).
pub(crate) fn guarded_fn(f: &mut dyn FnMut()) -> Result<(), (u32, usize)> {
    unsafe extern "C" fn run(a: *mut c_void, _: *mut c_void) {
        // SAFETY: `a` is the `&mut dyn FnMut()` below, alive for the call.
        let f = unsafe { &mut *a.cast::<&mut dyn FnMut()>() };
        f();
    }
    let mut f = f;
    guarded(run, (&raw mut f).cast(), std::ptr::null_mut())
}

fn as_call1(
    f: unsafe extern "C" fn(*mut c_void),
) -> unsafe extern "C" fn(*mut c_void, *mut c_void) {
    // SAFETY: as [`as_call2`]; the second argument goes unread.
    unsafe {
        std::mem::transmute::<usize, unsafe extern "C" fn(*mut c_void, *mut c_void)>(f as usize)
    }
}

fn disable(m: &mut Loaded, what: &str, (code, address): (u32, usize)) {
    m.disabled = true;
    let module = loader::module_of(address);
    tracing::error!(
        mod_name = %m.name,
        what,
        code = format_args!("{code:#010x}"),
        address = format_args!("{address:#x}"),
        module,
        "mod host: the mod faulted and is disabled; the game goes on"
    );
    notify_host(&format!(
        "Mod {} crashed ({code:#x}) and was disabled",
        m.name
    ));
}

/// Hands `event` to the mod.
fn deliver(m: &mut Loaded, event: &Pending) {
    let Some(on_event) = m.desc.on_event else {
        return;
    };
    let text = event
        .text
        .as_deref()
        .map(|t| CString::new(t.replace('\0', " ")).unwrap_or_default());
    let raw = abi::Event {
        size: size_of::<abi::Event>() as u32,
        kind: event.kind,
        a: event.a,
        b: event.b,
        text: text.as_ref().map_or(std::ptr::null(), |t| t.as_ptr()),
    };
    if let Err(fault) = guarded(
        as_call2(on_event),
        m.desc.user,
        (&raw const raw).cast_mut().cast(),
    ) {
        disable(m, "event", fault);
    }
}

/// The title's in-game tick (`apps/larp` `hooks.rs` `ingame_ticking`):
/// the mods' frame when it cannot run in a game script thread (natives are
/// then unavailable).
pub fn ingame_frame() {
    if INSTALLED.load(Ordering::Acquire) && !natives::SCRIPT_TICK.load(Ordering::Acquire) {
        natives::with_tick(tick);
    }
}

/// One frame of the mods: in the elected game script thread
/// (`natives::player_ped_id`), else from the in-game tick.
pub(crate) fn tick() {
    if !INSTALLED.load(Ordering::Acquire) {
        return;
    }
    let now = now();
    let mut t = lock(&TICK);
    let world = world::update();
    let mut events = host::changes(&t.world, &world);
    t.world = world;
    events.append(&mut lock(&PENDING));
    let spawned = if natives::SCRIPT_TICK.load(Ordering::Acquire) {
        spawn::poll()
    } else {
        Vec::new()
    };
    let dt = if t.last == 0.0 {
        0.0
    } else {
        (now - t.last) as f32
    };
    t.last = now;
    t.frame += 1;
    let tick = abi::Tick::new(world.in_play, t.frame, dt, now);
    let keys = lock(&INPUT).keys;

    let mut mods = lock(&MODS);
    if now >= t.next_reload_check {
        t.next_reload_check = now + 1.0;
        loader::reload_changed(&mut mods);
    }
    let mut lines: Vec<Line> = Vec::new();
    let mut over = PadOverride::ZERO;
    for m in mods.iter_mut() {
        if m.disabled {
            continue;
        }
        for event in &events {
            deliver(m, event);
        }
        let me = Arc::as_ptr(&m.state) as usize;
        for &(_, request, ok) in spawned.iter().filter(|s| s.0 == me) {
            deliver(
                m,
                &Pending::new(abi::EVENT_SPAWNED, request as u64, u64::from(ok)),
            );
        }
        if m.disabled {
            continue;
        }
        if event_saved(&events) {
            m.state.save_store(now, true);
        }
        lock(&m.state.edges).advance(keys);
        lock(&m.state.lines).clear();
        if let Some(on_tick) = m.desc.on_tick
            && let Err(fault) = guarded(
                as_call2(on_tick),
                m.desc.user,
                (&raw const tick).cast_mut().cast(),
            )
        {
            disable(m, "tick", fault);
            continue;
        }
        m.state.save_store(now, false);
        lines.append(&mut lock(&m.state.lines));
        merge(&mut over, &lock(&m.state.over));
    }
    drop(mods);
    *lock(&OVERRIDE) = over;
    show_panel(t.panel.offer(lines, now));
    let mut notes = lock(&NOTES);
    if notes.advance(now) {
        show_notes(&notes);
    }
}

fn event_saved(events: &[Pending]) -> bool {
    events.iter().any(|e| e.kind == abi::EVENT_GAME_SAVED)
}

/// Every mod's override together: holds and presses add up, the last mod
/// that drives a stick or the triggers has them.
fn merge(all: &mut PadOverride, one: &PadOverride) {
    all.hold |= one.hold;
    all.press |= one.press;
    if one.analog & 1 != 0 {
        (all.left_x, all.left_y) = (one.left_x, one.left_y);
    }
    if one.analog & 2 != 0 {
        (all.right_x, all.right_y) = (one.right_x, one.right_y);
    }
    if one.analog & 4 != 0 {
        (all.left_trigger, all.right_trigger) = (one.left_trigger, one.right_trigger);
    }
    all.analog |= one.analog;
}

fn rgb(c: u32) -> larp_gpu::overlay::Tone {
    larp_gpu::overlay::Tone::Rgb([(c >> 16) as u8, (c >> 8) as u8, c as u8])
}

fn panel_of(
    lines: impl Iterator<Item = (String, larp_gpu::overlay::Tone)>,
) -> larp_gpu::overlay::Panel {
    use larp_gpu::overlay::{Band, Panel, Row, Span};
    let rows: Vec<Row> = lines
        .map(|(text, tone)| Row {
            band: Band::Plain,
            spans: vec![Span {
                column: 0,
                text,
                tone,
            }],
        })
        .collect();
    Panel { columns: 0, rows }.fit(8)
}

fn show_panel(show: Show) {
    match show {
        Show::Keep => {}
        Show::Hide => larp_gpu::overlay::hide_mods(),
        Show::Lines(lines) => {
            larp_gpu::overlay::show_mods(panel_of(lines.into_iter().map(|(t, c)| (t, rgb(c)))))
        }
    }
}

fn show_notes(notes: &Notifications) {
    if notes.is_empty() {
        larp_gpu::overlay::hide_notes();
    } else {
        larp_gpu::overlay::show_notes(panel_of(
            notes
                .texts()
                .map(|t| (t.to_owned(), larp_gpu::overlay::Tone::Text)),
        ));
    }
}

/// A string a mod passed, or `None` for null.
///
/// # Safety
/// `s` is null or NUL-terminated.
unsafe fn text<'a>(s: *const c_char) -> Option<std::borrow::Cow<'a, str>> {
    // SAFETY: the caller's promise.
    (!s.is_null()).then(|| unsafe { CStr::from_ptr(s) }.to_string_lossy())
}

// The `LarpApi` entries. Each checks what it is given; none faults on a
// bad address.

unsafe extern "C" fn api_log(me: *mut abi::LarpMod, level: i32, message: *const c_char) {
    // SAFETY: the mod's own record and string.
    let (who, message) = unsafe {
        (
            state(me).map_or("?", |s| s.id.as_str()),
            text(message).unwrap_or_default(),
        )
    };
    match level {
        abi::LOG_ERROR => tracing::error!(target: "mod", mod_id = who, "{message}"),
        abi::LOG_WARN => tracing::warn!(target: "mod", mod_id = who, "{message}"),
        abi::LOG_INFO => tracing::info!(target: "mod", mod_id = who, "{message}"),
        _ => tracing::debug!(target: "mod", mod_id = who, "{message}"),
    }
}

unsafe extern "C" fn api_key_down(vk: i32) -> i32 {
    lock(&INPUT).keys.down(vk) as i32
}

unsafe extern "C" fn api_key_pressed(me: *mut abi::LarpMod, vk: i32) -> i32 {
    // SAFETY: the mod's own record.
    unsafe { state(me) }.is_some_and(|s| lock(&s.edges).pressed(vk)) as i32
}

unsafe extern "C" fn api_pad(slot: u32, out: *mut Pad) -> i32 {
    let pad = lock(&INPUT).pads.get(slot as usize).copied().flatten();
    match (pad, out.is_null()) {
        (Some(pad), false) => {
            // SAFETY: the mod's buffer for one `Pad`.
            unsafe { out.write_unaligned(pad) };
            abi::OK
        }
        (_, true) => abi::ERR_INVALID,
        (None, false) => abi::ERR_UNAVAILABLE,
    }
}

unsafe extern "C" fn api_pad_override(me: *mut abi::LarpMod, over: *const PadOverride) {
    // SAFETY: the mod's record and its override (or null for none).
    if let Some(s) = unsafe { state(me) } {
        *lock(&s.over) = if over.is_null() {
            PadOverride::ZERO
        } else {
            unsafe { over.read_unaligned() }
        };
    }
}

unsafe extern "C" fn api_text(me: *mut abi::LarpMod, line: *const c_char, rgb: u32) {
    // SAFETY: the mod's record and string.
    if let (Some(s), Some(line)) = unsafe { (state(me), text(line)) } {
        let mut lines = lock(&s.lines);
        if lines.len() < Panel::MOST_LINES {
            lines.push((line.into_owned(), rgb & 0xFF_FFFF));
        }
    }
}

unsafe extern "C" fn api_notify(me: *mut abi::LarpMod, message: *const c_char, millis: u32) {
    // SAFETY: the mod's string.
    if let Some(message) = unsafe { text(message) } {
        let _ = me;
        lock(&NOTES).push(message.into_owned(), millis, now());
    }
}

unsafe extern "C" fn api_image_base() -> usize {
    world::base()
}

unsafe extern "C" fn api_image_size() -> u64 {
    IMAGE_SIZE.load(Ordering::Acquire)
}

unsafe extern "C" fn api_build_id() -> *const c_char {
    BUILD_ID.get().map_or(std::ptr::null(), |id| id.as_ptr())
}

unsafe extern "C" fn api_read(address: usize, out: *mut c_void, len: usize) -> i32 {
    if out.is_null() || len == 0 || len > 1 << 24 {
        return abi::ERR_INVALID;
    }
    // SAFETY: the mod's buffer of `len` bytes; the copy never faults on the
    // source, which the mod vouches for (`memcheck::read_bytes`).
    let ok = unsafe {
        crate::memcheck::read_bytes(
            address,
            std::slice::from_raw_parts_mut(out.cast::<u8>(), len),
        )
    };
    if ok { abi::OK } else { abi::ERR_FAULT }
}

unsafe extern "C" fn api_write(address: usize, data: *const c_void, len: usize) -> i32 {
    if data.is_null() || len == 0 || len > 1 << 24 {
        return abi::ERR_INVALID;
    }
    // SAFETY: the mod's `len` bytes; the destination is the mod's word
    // (`memcheck::write_bytes`); the copy never faults.
    let ok = unsafe {
        crate::memcheck::write_bytes(address, std::slice::from_raw_parts(data.cast::<u8>(), len))
    };
    if ok { abi::OK } else { abi::ERR_FAULT }
}

unsafe extern "C" fn api_title_function(rva: u32, prologue: *const u8, len: usize) -> usize {
    let base = world::base();
    let size = IMAGE_SIZE.load(Ordering::Acquire);
    if base == 0
        || prologue.is_null()
        || !(1..=64).contains(&len)
        || !host::in_image(u64::from(rva), len as u64, size)
    {
        return 0;
    }
    // SAFETY: the mod's `len` bytes.
    let want = unsafe { std::slice::from_raw_parts(prologue, len) };
    let mut have = vec![0u8; len];
    // SAFETY: inside the mapped image.
    let read = unsafe { crate::memcheck::read_bytes(base + rva as usize, &mut have) };
    if read && have == want {
        base + rva as usize
    } else {
        0
    }
}

unsafe extern "C" fn api_player(out: *mut abi::Entity) -> i32 {
    entity_out(world::player(), out)
}

unsafe extern "C" fn api_player_vehicle(out: *mut abi::Entity) -> i32 {
    entity_out(world::player_vehicle(), out)
}

fn entity_out(e: Option<abi::Entity>, out: *mut abi::Entity) -> i32 {
    match (e, out.is_null()) {
        (_, true) => abi::ERR_INVALID,
        (None, false) => abi::ERR_UNAVAILABLE,
        (Some(e), false) => {
            // SAFETY: the mod's buffer for one handle.
            unsafe { out.write_unaligned(e) };
            abi::OK
        }
    }
}

unsafe extern "C" fn api_entity_position(entity: abi::Entity, out: *mut abi::Vec3) -> i32 {
    if out.is_null() {
        return abi::ERR_INVALID;
    }
    match world::entity_position(entity) {
        Ok(p) => {
            // SAFETY: the mod's buffer for one `Vec3`.
            unsafe { out.write_unaligned(p) };
            abi::OK
        }
        Err(e) => e,
    }
}

unsafe extern "C" fn api_camera(out: *mut abi::Camera) -> i32 {
    match (world::camera(), out.is_null()) {
        (_, true) => abi::ERR_INVALID,
        (None, false) => abi::ERR_UNAVAILABLE,
        (Some(c), false) => {
            // SAFETY: the mod's buffer for one `Camera`.
            unsafe { out.write_unaligned(c) };
            abi::OK
        }
    }
}

unsafe extern "C" fn api_storage_get(
    me: *mut abi::LarpMod,
    key: *const c_char,
    out: *mut c_char,
    cap: usize,
) -> i32 {
    // SAFETY: the mod's record and string.
    let (Some(s), Some(key)) = (unsafe { state(me) }, unsafe { text(key) }) else {
        return abi::ERR_INVALID;
    };
    let store = lock(&s.store);
    let Some(value) = store.0.get(&key) else {
        return abi::ERR_INVALID;
    };
    if !out.is_null() && value.len() < cap {
        // SAFETY: the mod's buffer of `cap` bytes; the value and a NUL fit.
        unsafe {
            std::ptr::copy_nonoverlapping(value.as_ptr(), out.cast::<u8>(), value.len());
            out.add(value.len()).write(0);
        }
    }
    value.len() as i32
}

unsafe extern "C" fn api_storage_set(
    me: *mut abi::LarpMod,
    key: *const c_char,
    value: *const c_char,
) -> i32 {
    // SAFETY: the mod's record and strings (a null value deletes).
    let (Some(s), Some(key)) = (unsafe { state(me) }, unsafe { text(key) }) else {
        return abi::ERR_INVALID;
    };
    // SAFETY: as above.
    let value = unsafe { text(value) };
    match lock(&s.store).0.set(&key, value.as_deref()) {
        Ok(()) => abi::OK,
        Err(_) => abi::ERR_INVALID,
    }
}

unsafe extern "C" fn api_native_call(hash: u64, call: *mut abi::NativeCall) -> i32 {
    // SAFETY: the mod's call context.
    let Some(call) = (unsafe { call.as_mut() }) else {
        return abi::ERR_INVALID;
    };
    let n = (call.arg_count as usize).min(32);
    let mut args = call.args;
    let mut ret = [0u64; 16];
    let code = natives::call(hash, &mut args[..n], &mut ret);
    call.results = ret;
    code
}

unsafe extern "C" fn api_native_exists(hash: u64) -> i32 {
    natives::exists(hash) as i32
}

unsafe extern "C" fn api_entity_of_ref(r: *const abi::Ref, out: *mut abi::Entity) -> i32 {
    // SAFETY: the mod's reference.
    let Some(r) = (unsafe { r.as_ref() }) else {
        return abi::ERR_INVALID;
    };
    if !natives::in_tick() {
        return abi::ERR_WRONG_THREAD;
    }
    match world::entity_of_ref(*r) {
        Ok(e) => entity_out(Some(e), out),
        Err(code) => code,
    }
}

unsafe extern "C" fn api_model_key(name: *const c_char) -> u64 {
    // SAFETY: the mod's string.
    unsafe { text(name) }.map_or(0, |n| larp_mod_api::hash::model_key(&n))
}

unsafe extern "C" fn api_spawn(
    me: *mut abi::LarpMod,
    kind: u32,
    model: u64,
    at: *const abi::Vec3,
    heading: f32,
) -> i32 {
    // SAFETY: the mod's position.
    match (unsafe { at.as_ref() }, me.is_null()) {
        (Some(at), false) => spawn::spawn(me as usize, kind, model, *at, heading),
        _ => abi::ERR_INVALID,
    }
}

unsafe extern "C" fn api_give_weapon(
    me: *mut abi::LarpMod,
    ped: *const abi::Ref,
    weapon: u32,
) -> i32 {
    // SAFETY: the mod's reference.
    match (unsafe { ped.as_ref() }, me.is_null()) {
        (Some(ped), false) => spawn::give_weapon(me as usize, *ped, weapon),
        _ => abi::ERR_INVALID,
    }
}

unsafe extern "C" fn api_spawn_result(
    me: *mut abi::LarpMod,
    request: i32,
    out: *mut abi::Ref,
) -> i32 {
    if me.is_null() {
        return abi::ERR_INVALID;
    }
    match spawn::result(me as usize, request) {
        Ok(r) => {
            if !out.is_null() {
                // SAFETY: the mod's buffer for one `Ref`.
                unsafe { out.write_unaligned(r) };
            }
            abi::OK
        }
        Err(code) => code,
    }
}

/// The table every mod is given.
pub(crate) static API: abi::Api = abi::Api {
    abi_version: abi::ABI_VERSION,
    size: size_of::<abi::Api>() as u32,
    log: api_log,
    key_down: api_key_down,
    key_pressed: api_key_pressed,
    pad: api_pad,
    pad_override: api_pad_override,
    text: api_text,
    notify: api_notify,
    image_base: api_image_base,
    image_size: api_image_size,
    build_id: api_build_id,
    read: api_read,
    write: api_write,
    title_function: api_title_function,
    player: api_player,
    player_vehicle: api_player_vehicle,
    entity_position: api_entity_position,
    camera: api_camera,
    storage_get: api_storage_get,
    storage_set: api_storage_set,
    native_call: api_native_call,
    native_exists: api_native_exists,
    entity_of_ref: api_entity_of_ref,
    model_key: api_model_key,
    spawn: api_spawn,
    give_weapon: api_give_weapon,
    spawn_result: api_spawn_result,
};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_summary_line_is_what_the_launcher_reads() {
        assert_eq!(
            summary_line(&Summary::Off("LARP_MOD_SDK off")),
            "off (LARP_MOD_SDK off)"
        );
        let s = Summary::Loaded {
            loaded: 2,
            failed: 1,
            natives: 6820,
            script: true,
        };
        assert_eq!(
            summary_line(&s),
            "2 loaded, 1 failed, 6820 natives, script thread yes"
        );
    }

    #[test]
    fn overrides_merge() {
        let mut all = PadOverride::ZERO;
        merge(
            &mut all,
            &PadOverride {
                hold: abi::pad::A,
                analog: 1,
                left_x: 0.5,
                ..PadOverride::ZERO
            },
        );
        merge(
            &mut all,
            &PadOverride {
                hold: abi::pad::B,
                press: abi::pad::X,
                ..PadOverride::ZERO
            },
        );
        assert_eq!(all.hold, abi::pad::A | abi::pad::B);
        assert_eq!(all.press, abi::pad::X);
        assert_eq!((all.analog, all.left_x), (1, 0.5));
    }

    #[test]
    fn the_api_table_is_complete_and_sized() {
        assert_eq!(API.size as usize, size_of::<abi::Api>());
        assert_eq!(API.abi_version, abi::ABI_VERSION);
    }

    #[test]
    fn storage_entries_round_trip_through_a_record() {
        let s = Arc::new(ModState {
            id: "test".into(),
            lines: Mutex::new(Vec::new()),
            edges: Mutex::new(KeyEdges::default()),
            store: Mutex::new((Store::default(), 0.0)),
            store_path: None,
            over: Mutex::new(PadOverride::ZERO),
        });
        let me = s.as_mod();
        let mut buf = [0 as c_char; 8];
        // SAFETY: a live record and static strings.
        unsafe {
            assert_eq!(
                api_storage_set(me, c"k".as_ptr(), c"value".as_ptr()),
                abi::OK
            );
            assert_eq!(
                api_storage_get(me, c"k".as_ptr(), buf.as_mut_ptr(), buf.len()),
                5
            );
            assert_eq!(CStr::from_ptr(buf.as_ptr()).to_str().unwrap(), "value");
            assert_eq!(
                api_storage_get(me, c"k".as_ptr(), buf.as_mut_ptr(), 3),
                5,
                "length, nothing written"
            );
            assert_eq!(
                api_storage_set(me, c"k".as_ptr(), std::ptr::null()),
                abi::OK
            );
            assert_eq!(
                api_storage_get(me, c"k".as_ptr(), buf.as_mut_ptr(), buf.len()),
                abi::ERR_INVALID
            );
            api_text(me, c"line".as_ptr(), 0x12_345678);
        }
        assert_eq!(lock(&s.lines).as_slice(), [("line".to_owned(), 0x34_5678)]);
    }

    #[test]
    fn a_faulting_mod_call_is_caught() {
        unsafe extern "C" fn bad(_: *mut c_void, _: *mut c_void) {
            // SAFETY: deliberately not: a read of address 8 faults.
            unsafe { std::ptr::read_volatile(std::ptr::without_provenance::<u64>(8)) };
        }
        unsafe extern "C" fn good(a: *mut c_void, _: *mut c_void) {
            // SAFETY: the test's counter.
            unsafe { *a.cast::<u32>() += 1 };
        }
        let mut n = 0u32;
        assert_eq!(
            guarded(good, (&raw mut n).cast(), std::ptr::null_mut()),
            Ok(())
        );
        assert_eq!(n, 1);
        let (code, _) = guarded(bad, std::ptr::null_mut(), std::ptr::null_mut()).unwrap_err();
        assert_eq!(code, 0xC000_0005, "access violation");
    }
}
