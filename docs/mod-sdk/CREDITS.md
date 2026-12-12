# Mod SDK credits

The SDK stands on the published work of the GTA VI modding community. What was taken, from where, and
under which licence:

| Source | Licence | What the SDK takes |
|---|---|---|
| [ViceHook](https://github.com/0x000NULL/vicehook) by Ethan Aldrich | MIT (`crates/larp-mod-api/third-party/LICENSE-vicehook`) | The native binding method (handlers found by the id in their cold block: `larp-mod-api/src/host/natives.rs`), the call context, the `PLAYER_PED_ID` script-thread tick and its thread election, the fault cutoff (`larp-hle/src/modhost/natives.rs`), and spawning and giving weapons through the async create natives (`larp-hle/src/modhost/spawn.rs`, ported from `src/spawn.cpp` and `docs/SPAWNING.md`). Model-key test vectors. |
| [GTA VI NativeDB](https://github.com/modpapi/scripthook-vi) of ScriptHook VI (`nativedb/db/1794606036`, commit 505c54a, as shipped unchanged by ViceHook) | CC BY 4.0 (`crates/larp-mod-api/data/LICENSE-nativedb`) | `data/nativedb-1.0.2.1.json`, unchanged; `src/natives.rs` and `include/larp_natives.h` are generated from it (`tools/gen_natives.py`): names, ids, parameter types, confidence. |
| [ScriptHook VI](https://github.com/modpapi/scripthook-vi) | GPL-3.0-or-later | Its published notes on spawning (task tokens, pinning, model keys), as cited by ViceHook's `docs/SPAWNING.md`. No code. |
| [VIper](https://github.com/viper-community/viper) (`crates/viper-layout`) | GPL-3.0-or-later | The packed entity position at `+0x70` and its 32 m cells, the per-type entity pool table and pool layout, and the script-handle-to-entity lookup (`larp-hle/src/modhost/world.rs`, `larp-mod-api/src/host/position.rs`). |

Read during the research and not used: Kerosene (MIT), VISE (MIT), WorldSmith Trainer VI (GPL-3.0-or-later with an
attribution term, by worldsmithh), the Z-ROX fork (GPL-3.0). If anything is later taken from WorldSmith, its
`NOTICE.md` asks that "worldsmith by worldsmithh" be credited here and in any in-game credits.

None of these projects is affiliated with larp. The SDK contains no game code, data or assets.
