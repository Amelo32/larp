# Mod SDK survey: what larp already reaches in the title

Build: Xbox Series 1.0.2.1, BLAKE3 `b99f876b74d4a77f…` (`larp_game::KNOWN_BUILDS[0]`).
All addresses are RVAs from the preferred base `0x140000000` unless marked
otherwise. Nothing here is copied from the game; these are offsets and the
shape of the data at them.

## 1. How code gets into the process today

| Mechanism | Where | Notes |
|---|---|---|
| `.dll`/`.asi` loader | `apps/larp/src/mods.rs` `load_mods` | `<root>\mods`, `<bin>\mods`, `%LOCALAPPDATA%\larp\mods`, top level only, name order, dedup by file name. `LARP_NO_MODS=1` disables. Runs in `main.rs` **before** `run::run` maps the title, so a plain DLL's `DllMain` cannot see the image yet. Handles are dropped (no exports are looked up). |
| ViceHook / ASI hosts | same | `.asi` files beside a loaded `ViceHook.dll` are left to it. |
| `winmm.dll` proxy, MFG unlocker | same | loaded first, by full path. |
| `LARP_HOST_NAME` | `host_name.rs` | main module renamed while mods load (for mods that gate on host exe name). |
| Z-ROX trainer page | `larp-hle/src/modules/gameinput.rs` `menu_share` | `LARP_TRAINER=1` maps a page at `0x5A52_4F58_0000` (magic `ZROX`): host pad buttons out, `menu_open` + `heartbeat` in; while open, D-pad/A/B/LB/RB are held back from the title. The only existing "mod talks to larp" channel. |

## 2. Hooking primitives larp already has

- `larp_loader::detour(addr, expected_entry_bytes, rip_relative, replacement, &ORIGINAL)` — prologue-checked inline detour, refuses on byte mismatch.
- `larp_loader::callhook::{Regs, …}` — call-site hooks with a register frame (`mousehook`, `vehicle`, `weather`).
- Per-build tables in `larp_game::hooks::HOOKS` keyed by the image hash; every hook is skipped on another build.
- `larp_loader::title_tls_index()` + `hooks::title_tls_block()` — the title's static TLS block for code of ours that must act like title code.
- Kernel-checked reads: `weather.rs` copies title tables through `ReadProcessMemory` on our own process so a freed page gives an error instead of a fault. This is the model for a safe mod memory API.

## 3. The game-thread tick (the place mods run)

`frame_game_state_ingame_tick_q(state)` at **`+0x812620`** (prologue `56 48 83 EC 30`),
already detoured by `apps/larp/src/hooks.rs` `ingame_ticking` (for Reflex/Anti-Lag).
It is one frame of the game in play on the title's **update thread**: it runs the
tick's job graph (pads are read inside), updates the game, waits for the render
thread and builds the frame's draws. It is **not** called on loading screens.
This is the right place for a per-frame mod tick: same thread the title mutates
world state on, once per simulated frame, never during loads.

The render thread's frame start is `frame_post_frame_token` at `+0x24844D0`
(also detoured) — not for gameplay work.

## 4. Game state already decoded (from `larp-hle`)

### Play state (`mousehook.rs`, `vehicle.rs`)
| Global | RVA | Meaning |
|---|---|---|
| `UI_FRONTEND_ACTIVE` | `0x9848C01` | byte, front end open |
| `USER_PAUSE` / `MENU_PAUSE` | `0xABBE2E0` / `0xABBE2E1` | bytes |
| `SYS_PAUSE` | `0x7446278` | byte |
| `ENGINE_TIME_MS` | `0xABBEF40` | engine clock |
| `UI_HUD_MGR` | `0x999ABD8` | HUD manager (state names hashed with joaat: `hud_quick_select`, `pause_menu`, `shop_menu`) |
| `MAP_MGR` | `0x74FC260` | world map manager (`mapmouse.rs` has screen↔world and cursor functions) |

`vehicle::in_play(base)` = none of the above set and a local player present.

### Entities (`vehicle.rs`)
- **Local player entity pointer**: `[base + 0xAB56E38]` (u64). Entity layout seen so far:
  `+0x20` archetype/model info, `+0x30` entity type byte (2 vehicle, 3 ped), `+0x9C` the entity's handle.
- **Handle format** (u32): bits 0–16 index (`0x1FFFF` = invalid), bits 17–21 entity type
  (`0x0006_0000` → ped, `0x0004_0000` → vehicle), upper bits a generation that must match the pool's flag word.
- **Ped pool**: `[0xABB6918]` (fallback `[0xABBE7D8]`): `+0` storage, `+8` element size (u32), `+0x28` flags array, `+0x30` occupied mask. Slot valid when `(flag & mask) == mask` and `(flag & 0x07FE0000) == (handle & 0xFFFE0000)`.
- **ECS components** (peds): stride `[0xABBEECC]` (u32), map `[0xABBEED8]` (`*u16`, `0xFFFF` empty), pools `[0xABBEEE8]` (16-byte entries: base, element size). Known component ids: `0x46` alt vehicle, `0x47` vehicle (flags `+0x10` bit `0x20` in vehicle, vehicle pointer `+0x898`), `0x4B` weapon (equipped hash `+0x1714`; unarmed `0xA2719263`).
- **Per-type component registry**: `0xABBF3B0`, stride `0x238` per entity type; `+0x77` the vehicle seat component slot.
- Vehicle model info `[veh+0x20]`: `(u8 [+0x99] & 7) == 5` is a vehicle; `u32 [+0x1DC]` its type (1 plane, 5 heli, 6 blimp).

Not yet known: the entity's world transform offset (GTA V-era RAGE kept it at
`+0x60`/`+0x90`; the archetype at `+0x20` matches that layout, the type byte moved
from `+0x28` to `+0x30`), health, wanted level, money, the vehicle pool.
The first SDK slice calibrates the transform offset in game (§7).

### Camera
- Viewport records `g_frame_viewports_q` at `0xA94BBB0`, `0x730` bytes each, index globals `0xA210D10`/`0xA210D14`; `+0xC0` the camera matrix (rows right, up, back, **position**), `+0x6D0` near/far/fov/aspect (`larp-game` `Viewports`, used by frame generation — proven every frame).
- Camera directors: gameplay `0x99FECE8`, cinematic `0x98C1470`/`0x98C1478`, dominant `0x98C14E8`; render state `+0x258`, paused `+0x25E`.
- Look input `look_pull` `+0xE4E3D0` (`mousehook.rs`) writes heading/pitch deltas.
- FOV, vignette (`fov.rs`, `screenfx.rs`), first person (`firstperson.rs`, `larp_game::hooks::FirstPerson`).

### World
- Weather (`weather.rs`): update `+0x2370F50`, set-cycle-by-hash `+0x2370890` (called by larp under the title's lock `0xAB45E60`), release forced `+0x2370E70`, clock `0xAB5CDC0`, story flags `0x9DF7A28..`. This is the proof that **calling title functions from the update thread works**.
- LOD scale, rain range, streaming — rendering only.

### Script events
`scriptevents.rs`: `StateDispatchScriptEvent` vtable slot `0x62F1010` → `+0x27DD320`; the event hash is at `state+0x20`. Receivers can swallow events. The pause menu entry and Exit Game use it. Useful for UI actions, not a native bridge.

### Settings manager
`hooks.rs` `settings` + `larp_game::settings`: the title's 0x6F8-byte settings block is written live (apply/update/needs-update functions are in the per-build table).

### Saves
`larp-hle/src/modules/xgamesave.rs` implements the save API: containers `SARC…` are the game's save slots, stored under `<data>\<title id>\saves\<user>`. `submit()` (commit) already notifies `weather::saved(name)`. The read path (`read`) sees loads. Mod storage can live beside it in `<data>\<title id>\mods\`.

## 5. Input

`gameinput.rs` `Hub::poll` (a larp thread, every `POLL`) builds `[Option<PadState>; PADS]`
(`buttons` GameInput bits: Menu `0x1`, View `0x2`, A `0x4`, B `0x8`, X `0x10`, Y `0x20`,
Up `0x40`, Down `0x80`, Left `0x100`, Right `0x200`, LB `0x400`, RB `0x800`, LS `0x1000`,
RS `0x2000`; triggers and sticks as `f32`) plus `Vec<KeyState>` (virtual keys, empty without
focus). Existing filters run there in order: trainer hold, trigger lift, flight sticks,
menu blocking. **This is the pad injection point**: a mod filter can read and rewrite the
pad state before the title sees it.

## 6. UI

`larp-gpu/src/overlay.rs`: panels of text (`Panel`/`Row`/`Span`/`Tone`) rasterised on the CPU
when they change and copied into the back buffer at present, in three places: Middle
(F10 settings menu), Corner (performance panel), Top (pipeline progress). Painted
(RGBA) pictures are also supported. Adding places for mod text and notifications is a
small change (`PLACES`, `SLOTS`, `DRAWN`, two position arms). The title's own UI is a Flash/
Scaleform-like movie system (`larp-game/src/prompts.rs` rewrites the button-prompt movie;
`settings/pause.rs` adds a native pause-menu row) — native HUD help text and blips would go
through it later.

## 7. Script VM / natives

**Found** (after the first pass missed them): the natives have no registration table. Each handler opens with
`cmp dword [rcx+10h], 0` (the call context's argument count) and a `js` to a cold block that writes the handler's
own 64-bit id with `mov r64, imm64`; scanning every function of the exception directory for that shape binds
6,820 of the 6,829 natives of 1.0.2.1 by id. Method and figures from ViceHook (MIT); see `CREDITS.md`.

- Call context (24 bytes): `u64* args, u64* results, i32 argc, i32 retc`; arguments and results are 8-byte
  cells, an entity is a 16-byte script reference (two cells) and a vector is two cells (x and y, then z).
- Natives must be called inside a game script thread: many entity flags are keyed by the calling script thread.
  The SDK runs mods inside the `PLAYER_PED_ID` handler (id `0x6471F11FF69D8A77`, called by nearly every script
  every frame), in one elected script thread.
- Names, ids and parameter types: the GTA VI NativeDB of ScriptHook VI (CC BY 4.0, `crates/larp-mod-api/data`).
- Spawning goes through `VI_CREATE_{PED,VEHICLE,OBJECT}_ASYNC`, which return a task; see ViceHook
  `docs/SPAWNING.md` and `larp-hle/src/modhost/spawn.rs`. Model keys are 64-bit (MurmurHash3 x64_128, low half).
- Entities (VIper, GPL-3.0+): the position is packed at `+0x70` (`f32 x rem, f32 y rem, f32 z, i16 cell x,
  i16 cell y`, world = rem + 32 * cell); `Pool* [32]` per entity type at `0xABBE7C0`; script handle to entity
  at `+0x350170`.

Why the first pass missed them: it looked for registration calls, `{hash, handler}` tables and a byte-code
dispatch loop. None exist in this shape.

## 8. Not in this tree

The 30 s watchdog at `+0x23CF683` mentioned for the fork is fed by
`larp_loader::watchdog_heartbeat` / `d3d12x::feed_watchdog_at` (`run.rs`); its patch is not
part of `local-131`.
