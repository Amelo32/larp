# larp mod SDK

Native mods for GTA VI (Series 1.0.2.1) run by larp. Start with `design.md`; what the title
exposes and how it was found is in `survey.md`.

## Writing a mod in Rust

```toml
# Cargo.toml
[lib]
crate-type = ["cdylib"]

[dependencies]
larp-mod-api = { path = "<larp>/crates/larp-mod-api" }
```

```rust
use larp_mod_api::abi::Tick;
use larp_mod_api::guest::{Api, Event, Mod};

struct MyMod;

impl Mod for MyMod {
    fn init(api: &Api) -> Self {
        api.notify("my mod loaded", 3000);
        MyMod
    }
    fn tick(&mut self, api: &Api, tick: &Tick) {
        if tick.in_play != 0 {
            api.text("hello", 0xFFFFFF);
        }
    }
    fn event(&mut self, api: &Api, event: &Event) {
        if let Event::GameSaved(slot) = event {
            api.storage_set("last_save", Some(slot));
        }
    }
}

larp_mod_api::larp_mod!(MyMod, name = "my_mod", version = "0.1.0");
```

`mods-src/hello` is a complete example (`cargo build --release -p hello`).

### Natives

Every native of 1.0.2.1 is a function in `larp_mod_api::natives::<namespace>` (from the NativeDB; see
`CREDITS.md`). Call them only from `tick`/`event`:

```rust
use larp_mod_api::natives::{entity, player};

let me = player::player_ped_id()?;            // a 16-byte script reference (Ref)
let pos = entity::get_entity_coords(me, false)?;
player::clear_player_wanted_level(me)?;
```

Only `verified-*` names were checked against the game; `unnamed` natives are `n_0x<id>`. Raw calls:
`api.native(id, &cells)` or `larp_mod_api::native!(id, args...)`.

### Spawning

```rust
let key = larp_mod_api::hash::model_key("ambulance");
let request = api.spawn(abi::SPAWN_VEHICLE, key, pos, heading)?;
// later: Event::Spawned { request, ok } and api.spawn_result(request) -> Ref
```

Helpers in `guest`: `Area`/`AreaWatch` (enter and leave a sphere), `Menu` (a list menu on
the mod panel, arrow keys / Enter / Backspace, with the pad buttons it holds from the game).

## Writing a mod in C or C++

Include `crates/larp-mod-api/include/larp_mod.h` and export `larp_mod_init`:

```c
#include "larp_mod.h"

static const LarpApi* api;

static void on_tick(void* user, const LarpTick* tick) {
    (void)user;
    if (tick->in_play) api->text((LarpMod*)user, "hello from C", 0xFFFFFF);
}

LARP_EXPORT int32_t larp_mod_init(const LarpApi* a, LarpMod* mod, LarpModDesc* desc) {
    api = a;
    desc->abi_version = LARP_MOD_ABI_VERSION;
    desc->name = "hello_c";
    desc->version = "0.1.0";
    desc->user = mod; /* any pointer; here the host's record, for api->text */
    desc->on_tick = on_tick;
    api->notify(mod, "hello_c loaded", 3000);
    return LARP_OK;
}
```

## Installing

Put the DLL in **`<Larp folder>\mods\sdk\`** (the folder `LarpLauncher.exe` and `bin\` are in; the launcher
lists it). larp also looks in `<bin>\mods\sdk` and `%LOCALAPPDATA%\larp\mods\sdk`. Not in `mods\` itself: larp's
plain loader loads every DLL there at start. The file name (without `.dll`) is the
mod's storage folder and must be 1-48 of `A-Z a-z 0-9 _ -`. Rebuilding the DLL while the game
runs reloads it within a second.

**Turn the SDK on** with `LARP_MOD_SDK=1` (LarpLauncher's Mods checkbox sets it); it is off by default.
`LARP_NO_MODS=1` turns all mods off. larp prints one summary line (also in the log):
`mod sdk        2 loaded, 0 failed, 6820 natives, script thread yes`, or `mod sdk        off (...)`.

Storage: `<LARP_DATA_DIR>\<title id>\mods\<file name>\store.kv`.

## Rules for mods

- Callbacks run inside a game script thread, once a frame: keep them short, never block.
- Don't use F5-F10 (larp's keys).
- Natives, spawning and `entity_of_ref` work only from callbacks (`LARP_ERR_WRONG_THREAD` elsewhere).
- A mod that faults is disabled for the session and named in a notification and the log.
- Offsets and title functions are for build 1.0.2.1; the API refuses them on another build.
