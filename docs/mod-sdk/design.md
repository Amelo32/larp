# Mod SDK design

Goal: one stable backend that big gameplay mods (a patrol/callouts framework, owning
properties, spawning and driving peds and vehicles, missions, money, prompts and menus)
can be written against, for GTA VI Series 1.0.2.1 run by larp. See `survey.md` for what
the title exposes today.

## Layers

```
 mod (.dll, C ABI)            mods\sdk\<name>.dll          ─┐
   └ Rust helper (guest)      larp-mod-api, feature guest   │ mod side
 ─────────────── C ABI: larp_mod.h / LarpApi v1 ─────────── ┘
 mod host                     larp-hle/src/modhost/        ─┐
   loader, tick, events, storage, overlay text, SEH guard   │ larp side
 game access                  modhost/world.rs (offsets)    │
   hooks: ingame tick, pad poll, save commit/read           ┘
```

- **`crates/larp-mod-api`**: no dependencies. The ABI (`abi.rs`, `#[repr(C)]`) and the C
  header `include/larp_mod.h` (kept in step by a unit test), plus pure logic the host
  uses and tests without the game (`host/`: key edges, events from state changes,
  notification queue, mod panel lines, key/value storage format, name and version
  checks, entity-position calibration), plus a safe Rust wrapper for mod authors
  (`guest`, behind the default `guest` feature: `Api`, the `Mod` trait, `larp_mod!`,
  areas).
- **`larp-hle::modhost`**: loads mods, owns their state, implements every `LarpApi`
  entry, runs their tick on the title's update thread and guards each call.
- **`modhost::world`**: everything that knows offsets, checked against the build hash.
  Mods never need an offset for what the API covers; raw memory remains for the rest.

## Loading

- Folder: `mods\sdk\*.dll` beside larp's other mod folders (`<root>\mods\sdk`,
  `<bin>\mods\sdk`, `%LOCALAPPDATA%\larp\mods\sdk`). The old loader reads only the top
  level of `mods\`, so SDK mods are never loaded twice, and plain ASI mods are untouched.
- When: after every hook is placed and before the title's first instruction (end of
  `run::run`'s setup). Mods therefore see a mapped image from `larp_mod_init` on.
- Each DLL is copied to `%TEMP%\larp-mods\<name>-<n>.dll` and the copy is loaded, so the
  original can be rebuilt while the game runs (**hot reload**: the host checks the
  file's modification time once a second on the tick, calls `on_unload`, frees the copy,
  loads the new one and sends `LARP_EVENT_RELOADED`).
- Entry point exported by the mod:

  ```c
  int32_t larp_mod_init(const LarpApi* api, LarpMod* mod, LarpModDesc* desc);
  ```

  The mod fills `desc` (its ABI version, name, version, `user` pointer and callbacks
  `on_tick`, `on_event`, `on_unload`) and returns `LARP_OK`. A mod built for a newer major
  ABI than the host, or a `desc` too small, is refused with a log line. The whole host is off
  unless `LARP_MOD_SDK` is on (LarpLauncher's Mods checkbox); then one summary line on stdout and in
  the log gives the counts. `LARP_NO_MODS=1`
  disables SDK mods too.

### Why native DLLs first, scripting later

Natives give mods the whole process (needed for "crazy mods"), cost nothing per call and
need no runtime in larp. The cost is safety, handled by the guard below. A scripting layer
(Lua via `mlua`, or WASM via `wasmtime`) is planned as **one SDK mod** that itself uses the
C ABI and exposes it to scripts: hot reload by file, sandboxed, and no change to the host.
Its value is for small content mods (a callout, a property list); big frameworks stay
native.

## The tick

Mods run inside the `PLAYER_PED_ID` native handler (detoured before the title starts), which nearly every game
script calls every frame: once per frame (`GET_FRAME_COUNT`), in one game script thread elected as the one that
calls it on most frames (`GET_ID_OF_THIS_THREAD`; re-elected when it stops). Natives need a script thread, and
many entity flags belong to the script thread that set them, so it is always the same one (ViceHook's method).
If that hook cannot be placed, mods tick from `frame_game_state_ingame_tick_q` (`+0x812620`, the update thread)
without natives. Per tick the host:

1. reads the world snapshot (in play, player handle, player vehicle) and turns changes into events;
2. polls running spawn requests and tells their owners (`SPAWNED`);
3. calls each live mod's `on_event` for pending events, then `on_tick(user, &LarpTick)`;
4. composes the mod panel (at most 10 times a second, only on change) and advances notifications;
5. once a second, checks for rebuilt mod files.

Work in `on_tick` must be short: it is on a game script's path.

## Calling into the game

1. **Natives** (`native_call(id, LarpNativeCall*)`, `native_exists(id)`): all 6,820 bound natives by 64-bit id,
   from a mod's callbacks only. Rust mods get every one as a typed function (`larp_mod_api::natives::<namespace>`,
   generated from the NativeDB); C mods get the ids in `include/larp_natives.h`. A native that faults is caught;
   one that faults three calls in a row is not called again that session.
2. **Spawning** (`spawn(kind, model_key, pos, heading)`, `give_weapon(ped, weapon)`): async requests; the owner
   gets `SPAWNED` and reads the entity reference with `spawn_result`. `model_key(name)` hashes a model name.
3. **Title functions** (`title_function(rva, prologue, len)`): the address only if the function starts with the
   given bytes on the known build.
4. **Memory** (`read`, `write`): never fault (`memcheck`); `image_base`, `image_size`, `build_id`.

## Entities

Two kinds: `LarpEntity`, the title's 32-bit handle (index bits 0–16, type bits 17–21, generation above), resolved
through the per-type pool table with a generation check; and `LarpRef`, the 16-byte script reference natives take
and return. `entity_of_ref` turns a reference into a handle through the game's own lookup. `player`,
`player_vehicle`, `entity_position` (the packed position at `+0x70`) and `camera` work without natives.

## Events

Delivered through `on_event(user, const LarpEvent*)`:

| kind | a / b / text |
|---|---|
| `IN_PLAY_CHANGED` | a = 1 entering play, 0 paused / menu / map |
| `PLAYER_CHANGED` | a = old handle, b = new handle (death and respawn, character switch, load) |
| `VEHICLE_ENTERED` / `VEHICLE_EXITED` | a = vehicle handle |
| `GAME_SAVED` | text = save container name (`SARC…`) |
| `GAME_LOADED` | text = save container the title read: a load, but the load menu's slot details read containers too, so take the last one before play resumes |
| `RELOADED` | sent to a mod after its own hot reload |
| `SPAWNED` | a = request id, b = 1 done, 0 refused (only to the mod that asked) |

Area enter/leave is computed mod-side by the guest helper (`guest::Area`), because each
mod has its own areas; it needs only `entity_position`. Wanted level and death need state
offsets not decoded yet (next steps).

## Storage

Per mod, `<data>\<title id>\mods\<mod name>\store.kv` beside the game's `saves\`: UTF-8
key/value lines with escaping, loaded at init, written atomically (temp file and rename)
when a value changes (at most once a second) and on `GAME_SAVED`. Mod names are checked
(`[A-Za-z0-9_-]`, 1–48 chars) so a name cannot escape the folder. For save-slot-bound data
(an owned house must follow the save it was bought in) a mod keys its values by the
container name it got from `GAME_SAVED`/`GAME_LOADED`.

## UI

- `text(mod, line, rgb)`: adds a line to this tick's **mod panel** (larp's overlay, bottom
  left, new overlay place). Lines persist until the next tick of that mod.
- `notify(mod, text, ms)`: a notification in the top right (new overlay place), up to
  three stacked, oldest dropped first.
- Menus: a guest-side helper (next step) builds a list menu on the mod panel, driven by the
  mod's own key and pad queries; while it is open the mod holds the buttons it uses from
  the game (`pad_override`). The title's own HUD (help text, blips) needs the UI movie
  path (`larp-game` prompts, `settings/pause.rs`) or natives.

## Input

`key_down(vk)`, `key_pressed(mod, vk)` (edge since that mod's last tick), `pad(slot, &pad)`
read the state larp's input hub last polled. `pad_override(mod, &ov)` sets, until replaced,
buttons to hold back from the title and buttons/sticks to force: it is applied in
`gameinput`'s poll beside the trainer hold, so the title never sees a held button. This is
the pad-injection entry.

## Versioning

- `LARP_MOD_ABI_VERSION` = major × 65536 + minor. Both structs start with
  `abi_version` and `size`. Minor versions only **append** fields to `LarpApi`,
  `LarpModDesc`, `LarpTick` and `LarpEvent`; a mod checks `api->size` before using a newer
  entry (`LARP_API_HAS(api, field)`), the host checks `desc->size`.
- A major bump means a new entry point name (`larp_mod_init2`), so old mods are refused
  cleanly instead of misread.
- Build safety: everything offset-based is refused (`LARP_ERR_UNAVAILABLE`) on any build
  but the known hash.

## Keeping mods from crashing the game

- Every call into a mod (`init`, `on_tick`, `on_event`, `on_unload`) goes through a small C
  shim with `__try/__except` (`modhost/guard.c`, built with the host C compiler). A fault
  inside a mod is caught on the update thread, logged with code and address, shown as a
  notification, and the mod is **disabled**; the game continues.
- Rust mods built with `larp_mod!` also catch panics at the FFI boundary.
- Memory helpers never fault (kernel-checked copies). Pointer chasing in `world` reads
  through the same helper.
- A mod can still corrupt game state through `write` or a title call with bad arguments;
  the guard catches the fault where it happens only if it happens inside the mod.

## Roadmap toward the example mods

- **Properties (buy, own, enter)**: position, storage, menu and notifications are there; blips, markers,
  teleport, doors and interiors are natives now (`HUD`, `ENTITY`, `INTERIOR` namespaces). Next: an example mod,
  and checking which of the unnamed natives are the blip and marker ones.
- **Patrol / callouts**: spawning peds and vehicles works through the async creates; tasks, relationship
  groups, wanted level and dispatch are natives. Next: a `Task`/`AI` layer in the guest crate and a callout
  example.
- Later: a Luau or Lua scripting layer as one SDK mod (VISE shows the shape), a native tracer and console
  (ViceHook has both), and the game's own UI movies for HUD text (VIper's scaleform offsets).
