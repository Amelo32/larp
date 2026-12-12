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

## 7. Script VM / natives: what was searched and what was found

The master build is stripped: almost no debug strings, no RTTI names for script classes.

Searched:
1. **Native registration by code** (`mov rcx/ecx, hash` + `lea rdx, handler` + `call register`, the GTA V/RDR2 pattern): the most common such call target has 46 sites. **No registration function.**
2. **Static `{hash, handler}` tables** in `.rdata`/`.data` (runs of code pointers at stride 16/24): every long run found is a vtable. **No native table.**
3. **An opcode interpreter** (large dense jump tables, clang-style `lea; movsxd; add; jmp`): the biggest tables (`0x675C594`, 4273 entries in a 60 KB function at `+0x538EDB2`; `0x67558C0`; `0x6765668`, 141 dense cases at `+0x4256594`; `0x6753630`, `0xA6` cases at `+0x61D0E7`) dispatch on object fields, not on bytes fetched from a code stream. **No YSC-style VM loop identified.**

Leads for the next session (string xrefs in code):
- `AMBIENT_SCRIPT_SLOT_%d` (`0x678521A`) used at `+0x196D31A`; `AMBIENT_SCRIPT_SLOT_SMALL_%d` (`0x67852D7`) at `+0x196D39A`.
- `ScriptSaveBlock` (`0x67806E0`) used at `+0x28ADB5B`, `+0x28AF2F0`, `+0x28AFAA5` — the script save system; a likely path to script globals.
- `ScriptStore` (`0x67820C5`) used at `+0x5CD9BAC`.
- `ScriptTimeoutError` (`0x677D2FD`).
- The `scriptevents` state machine (`StateDispatchScriptEvent`) and `uiConditionStore`.

Conclusion: a **native-call bridge is not reachable yet**. The SDK is designed so that one
can be added behind the same `native_call` entry later (it returns `LARP_ERR_UNAVAILABLE`
now). Until then the levers are: direct state reads/writes through the safe memory API,
prologue-checked calls of title functions (the weather fix pattern), pad injection, and
larp's own overlay.

## 8. Not in this tree

The 30 s watchdog at `+0x23CF683` mentioned for the fork is fed by
`larp_loader::watchdog_heartbeat` / `d3d12x::feed_watchdog_at` (`run.rs`); its patch is not
part of `local-131`.
