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

Put the DLL in `mods\sdk\` (beside larp's `mods\`, i.e. `<larp root>\mods\sdk`,
`<larp bin>\mods\sdk` or `%LOCALAPPDATA%\larp\mods\sdk`). The file name (without `.dll`) is the
mod's storage folder and must be 1-48 of `A-Z a-z 0-9 _ -`. Rebuilding the DLL while the game
runs reloads it within a second. `LARP_NO_MODS=1` turns all mods off.

Storage: `<LARP_DATA_DIR>\<title id>\mods\<file name>\store.kv`.

## Rules for mods

- Callbacks run on the game's update thread: keep them short, never block.
- Don't use F5-F10 (larp's keys).
- A mod that faults is disabled for the session and named in a notification and the log.
- Offsets and title functions are for build 1.0.2.1; the API refuses them on another build.
