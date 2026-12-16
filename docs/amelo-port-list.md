# Fixes from Amelo32's LarpCity build that this VODKA build does not have yet

Made 2026-12-15 against VODKA v0.7.5 (`926b76cb`) from `amelo/merge-upstream` (`fb435e81`, the source of `fork-v1.6.3`): its 216 commits not in `larpcitybackup/larp` `main`, each tried with `git apply --check` (then `--3way`) on this tree. 61 change only documents, release notes or workflows and are left out. VODKA shares no git history with LarpCity, so each is cherry-picked (`git cherry-pick -x <sha>`) and checked here, not merged.

"applies (3-way)" means git found a 3-way merge for every hunk; the result still needs a build and a look. **Shader** marks a change to `crates/larp-shader/` or `shaders/`: it retranslates the shader cache on the first start, which VODKA's release notes otherwise promise not to do, so say so in the release notes of the build that carries it.

## Suggested first batch: standalone fixes that apply

| Commit | Area | Status | Change |
|---|---|---|---|
| `5ec740d2` | larp-core | applies (3-way) | fix(core): keep the build machine's source path out of the binary |
| `43e9faba` | larp-gpu | applies (3-way) | fix(gpu): validate typed buffer formats against host D3D12 support (#4179) |
| `f6cfbccf` | larp-shader (shader) | applies (3-way) | fix(shader/rayquery): clamp negative TMin before ordering check and TraceRayInline (#3586) |
| `bf7b7c4f` | larp-gpu | applies (3-way) | fix(gpu): give DLSS frame generation up when NGX refuses the feature at any size (#3280) (#4418) |
| `8c95eab5` | larp-gpu | applies (3-way) | fix(gpu): warn once when a stream budget set at launch starves streaming (#4320) (#4414) |
| `532dba0d` | larp-gpu | applies (3-way) | perf(gpu): stop pipeline workers compiling the same new shader twice (#4434) |
| `ddcef99c` | larp-shader (shader) | applies (3-way) | fix(shader): honor f16 interpolation destination and modifiers (#4584) |
| `4f4bf517` | larp-gpu | applies (3-way) | fix(gpu): release a stale heap span snapshot on invalidation (#4726) |
| `b6dd72ab` | larp-gpu | applies (3-way) | Clear retired staged descriptors before returning their slots to the heap (#5145) |
| `18d1a60f` | larp-hle | applies (3-way) | fix(hle/xgamesave): a torn manifest no longer displaces the last complete save (#5210) (#5264) |
| `851833eb` | larp | applies (3-way) | fix(mods): read the full winmm.dll host path when it exceeds the 520-unit buffer (#3316) |
| `84fbcede` | larp-hle | applies (3-way) | fix(hle): saturate manifest SizeMB multiplication into storage_bytes (#3327) |
| `e961e9aa` | larp | applies (3-way) | Upscaler off: the title's own upscaler keeps its two thirds (start crash at render scale 1/1) |
| `83e73989` | larp-shader (shader) | applies (3-way) | Local: port larpcity/larp#4426 at 63c9f68: fix(shader): stop the sun shadow's min/max mips being built one texel off on NVIDIA (dark |
| `5e9bda70` | larp-shader (shader) | applies (3-way) | Local: port larpcity/larp#5225 at ec94d2a: fix(shader): reflections at global_illumination_quality ultra |
| `dcba7775` | larp-shader (shader) | applies (3-way) | Shader: keep CS_GenerateShadowMasks* bodies wave-local on Wave32 (from VODKA PR 1850) |

## Everything else in the game code

Opt-in experiments (`LARP_*` switches), tuning defaults and features. Port the ones wanted on VODKA one at a time, one focused change per build, so a regression can be bisected.

| Commit | Area | Status | Change |
|---|---|---|---|
| `06f64de7` | larp-gpu,larp-hle | applies (3-way) | perf(gpu): list calls written down and translated by threads of ours (opt-in) |
| `99aedba4` | larp-gpu | applies (3-way) | feat(gpu): LARP_DEFER_LISTS=auto tries both ways and keeps the faster |
| `ea8cfa4e` | larp-gpu | applies (3-way) | test(gpu): every list method is written down or kept on purpose |
| `8878b37e` | larp-gpu | applies (3-way) | refactor(gpu): the translating thread count is fixed, no LARP_DEFER_THREADS |
| `2bdfddf0` | larp-gpu,larp | applies (3-way) | perf(gpu): a lock per persistent global table while the title rewrites it |
| `649574ff` | larp-gpu | applies (3-way) | perf(gpu): 10 translating threads on CPUs with up to 12 logical ones |
| `07de6b3a` | larp-gpu | applies (3-way) | fix(gpu): a deferred list's AllocateUpload never hands out null |
| `8f3e1279` | larp-gpu | conflicts, port by hand | fix(gpu): auto scores hitches; a refused LARP_DEFER_LISTS is said |
| `5b6af319` | larp-gpu | already in VODKA | fix(gpu): auto retries after 5 s when a trial had nothing to compare |
| `679812f4` | larp-gpu | applies (3-way) | fix(gpu): the deferred lists' stream pool keeps at most 8 MiB |
| `e964ac36` | larp-gpu | applies (3-way) | refactor(gpu): heaps' free-list bookkeeping as a device-free Free type (#4363) |
| `ac0a31f8` | locales,larp-hle | conflicts, port by hand | feat(hle): option to turn the vignette off |
| `2a22a4c6` | locales,larp-hle | conflicts, port by hand | feat(settings): film grain, lens flares, HDR and motion blur switches in F10 and settings.ini (Cache: NONE) |
| `203218d8` | larp,larp-hle | conflicts, port by hand | fix(nvprofile): query the effective NVIDIA profile by executable path |
| `3e29efdb` | larp-gpu | conflicts, port by hand | diag(gpu): a session watch line a minute, and opt-in residency priority for the shared alias pool |
| `0ce1a259` | larp-hle,larp-gpu | conflicts, port by hand | fix(settings): screen effects in F10 and settings.ini only; vignettes restored; one HDR precedence rule |
| `5d4fcd99` | locales,larp-hle | conflicts, port by hand | feat(hle): FOV settings for third and first person, on foot and in a vehicle |
| `a228b4f5` | locales,larp-hle | conflicts, port by hand | feat(settings): optional recommended settings for this PC |
| `7a487cf6` | larp | applies (3-way) | feat(weather): opt-in season that follows the story chapters (VI-Patch Weather fix 3.3) |
| `92add2a5` | larp | conflicts, port by hand | feat(weather): opt-in zero-detour weather fix for 1.0.2.1 (LARP_WEATHER_FIX=1) |
| `58a568f2` | locales,larp-hle | conflicts, port by hand | feat(weather): one verified hook for the title's stuck weather, as the F10 "Weather fix" row (1.0.2.1, off by default) |
| `2b07e5f9` | larp,larp-gpu | conflicts, port by hand | feat(fg): use OptiScaler and MFG Unlocker a user installed, and say why DLSS-G generates nothing (#4478) |
| `5ae22630` | larp | conflicts, port by hand | docs(fg): MFG Unlocker's F10 row is on the Frames tab, under Compatibility mods |
| `cb7c0265` | larp | applies (3-way) | fix(recommend): `larp recommend` reads the shader heap as the start does on this line |
| `314dc6de` | larp-hle | conflicts, port by hand | fix(input): Tab + Q switches the item wheel's panel at the wheel |
| `091ee394` | larp-hle | conflicts, port by hand | fix(input): Classic PC Ctrl is B in non-gameplay vehicle cameras |
| `4ab33032` | larp-hle | conflicts, port by hand | refactor(input): parse the movement keys with key_for, drop key_list (#973 review) |
| `4683f8dc` | larp-hle | conflicts, port by hand | fix(input): mouse buttons on move keys no longer fire their default pad button; share held_f32 (#973 review) |
| `3c47b30b` | larp-gpu | conflicts, port by hand | fix(gpu): keep the shared alias pool's heap at the render targets' priority by default (#4650) |
| `dd88d30d` | larp | conflicts, port by hand | feat(cli): show the CPU model in recommend |
| `b9dc4376` | larp | conflicts, port by hand | fix(hooks): give the title's alias pool the most pages its count holds (#4585) |
| `e1f99ece` | larp-gpu | conflicts, port by hand | larp-gpu: log the process and system commit in the memory lines |
| `9ae6379c` | locales,larp-gpu | conflicts, port by hand | gpu(rr): add DLSS Ray Reconstruction (on by default when nvngx_dlssd.dll is present) |
| `a2e51198` | larp-gpu | conflicts, port by hand | gpu(rr): LARP_RR_PRESET picks the Ray Reconstruction model (D, E or F) |
| `32df9b9c` | larp-shader,larp-gpu (shader) | applies (3-way) | Local: depth of field off by LARP_DEPTH_OF_FIELD=0 (port of larpcity/larp#591's DoF strip) |
| `e3dd7e1a` | larp-gpu | applies (3-way) | Local: split oversized FinalGather dispatches (port of larpcity/larp#1663 at ab4db7a) |
| `00566517` | larp-shader (shader) | applies (3-way) | Local: SSR ray pre-passes wave-wide (port of larpcity/larp#4059 at e96038563a) |
| `f595a109` | larp-hle,larp-game | conflicts, port by hand | Local: upscaler_mode as a percentage, 33% to 100% by 1% (old names still read) |
| `12c59500` | larp-hle,larp-gpu | conflicts, port by hand | Local: F10 row for the Ray Reconstruction model (rr_preset: F, E or D) |
| `925278e9` | larp-hle | conflicts, port by hand | Local: recommended settings read upscaler_mode's percentages (quality is 67%) |
| `0b19bb7a` | locales,larp-hle | conflicts, port by hand | Local: F10 holds a value that rebuilds the picture (upscaler_mode) until Enter |
| `4d7e522c` | larp-shader (shader) | applies (3-way) | perf(shader/opt): add CFG simplification pass (branch pruning, coalescing, trampoline threading) (#3758) |
| `6c5d01b6` | larp-shader (shader) | applies (3-way) | perf(shader/opt): retype bitcast-only float phis and fold float bitcast selects (#3883) |
| `c82db542` | larp-gpu,larp | conflicts, port by hand | perf(hooks): replace +0x4FB0AD0 fence spin with WaitOnAddress (#4477) |
| `14ce5077` | larp-gpu | applies (3-way) | gpu: cache heap_buffers published spans, skip unchanged slots, replace WHOLE map (#4178) |
| `f5d0b3cb` | shaders,larp-shader (shader) | conflicts, port by hand | Local: port larpcity/larp#3854 at 8a09ea1: fix(shader): correct local shadow tile classification and final visibility |
| `b888035e` | larp-gpu | applies (3-way) | Local: port larpcity/larp#2018 at bb1d094: feat(gpu): add opt-in LARP_MIP_BIAS automatic DLSS/FSR texture LOD mip bias |
| `aac59b57` | shaders (shader) | applies (3-way) | Local: port larpcity/larp#3765 at b0f6362: perf(shaders): add RAY_FLAG_SKIP_PROCEDURAL_PRIMITIVES and vectorize trace_shadow_rays loa |
| `85ce4d16` | larp-hle | applies (3-way) | Local: flight sticks (a yoke, a throttle quadrant) fly aircraft from the pilot's seat (flight.ini) |
| `ca1c52dc` | larp-hle | conflicts, port by hand | Local: LARP_TRIGGER_LIFT lifts light trigger presses past the title's dead zone in vehicles |
| `2a066c4b` | larp-gpu,larp | applies (3-way) | Local: ray reconstruction with the larp-rr fork's guides (dlssrr: GPU camera, colour before transparency, hit distance, reflection motion); title reflection denoisers kept; LARP_RR_IMPL=ours for the old path |
| `547297a0` | larp-hle,locales | conflicts, port by hand | Fork profile: ship the tuned settings, new menu by default, clearer setting help |
| `9e0851fd` | larp-hle,larp | conflicts, port by hand | Fork: tuned and LarpCity-default launchers, required-files setup script, high-end README |
| `68ab8ca4` | larp-hle | applies (3-way) | settings: list the HDR nits presets in the variable warning too |
| `4e381f10` | larp-core | conflicts, port by hand | fix(i18n): retry GetUserPreferredUILanguages on buffer growth (#3293) |
| `01a59134` | larp-gpu,larp-hle | conflicts, port by hand | gpu: the frame-generation size warning names a size LARP_RESOLUTION takes (rebuild of #3867) (#5951) |
| `c7dbfd32` | shaders (shader) | conflicts, port by hand | RT sun shadows: leaf alpha and one-sided see-through (zeldapkmn/larp-RT), even frame pacing in the tuned launcher |
| `cfe68e8a` | larp-shader,larp-gpu (shader) | conflicts, port by hand | Heat haze switch (LARP_HEAT_HAZE=0), ported from VODKA v0.5.5 |
| `927e4e49` | larp-hle,larp-mod-api | conflicts, port by hand | Mod SDK: larp-mod-api C ABI, the mod host, and the hello example |
| `bffcf77f` | larp-mod-api,larp-hle | conflicts, port by hand | Mod SDK: every script native, spawning, and the entity layout |
| `3db26d22` | larp-hle | conflicts, port by hand | Mod SDK: LARP_MOD_SDK switch (off by default) and a summary line |
| `d5f8d24a` | larp-ultrawide,larp-launcher | conflicts, port by hand | VI-Ultrawide built in, tuning baseline file, Mods toggle in the launcher |
| `28ed9833` | larp-gpu,tools | conflicts, port by hand | Ports from VODKA: frame generation on 8 GB cards, RR fallback moiré; packaging and launcher fixes |
| `b017de20` | locales | conflicts, port by hand | F10 descriptions: what each setting does and what it costs, marked AI-written |
| `c036fcc4` | locales,larp-launcher | conflicts, port by hand | Ray-traced local shadows: say to keep it at Low (Medium or higher draws indoor shadows blocky) |
| `8b776e32` | larp-ultrawide | applies (3-way) | Ultrawide: auto_res reads the screen's real pixels, not the DPI-scaled size |
| `88ebd1ff` | larp-ultrawide | applies (3-way) | Ultrawide: size the back buffers' pool by 128x128 tiles, not raw pixels |
| `b38c5ee2` | locales,larp-gpu | conflicts, port by hand | Frame generation: moving shadows follow what casts them (opt-in) |
| `be69c49d` | larp | conflicts, port by hand | Safe Mode only when asked for: an unclean exit no longer forces it |
| `7f511065` | locales,larp-gpu | conflicts, port by hand | Frame generation: moving reflections follow the reflected picture (opt-in) |
| `2531ab36` | larp-gpu | conflicts, port by hand | Shadow motion: the farther rings try sixteen directions |
| `2ea96304` | larp-gpu | conflicts, port by hand | Shadow motion: steadier picks while driving |
| `148cdcad` | locales,larp-hle | conflicts, port by hand | Frame generation: object separation option for Streamline (test) |
| `dc9bcafb` | larp-gpu | conflicts, port by hand | Streamline frame generation: tag the colour without the interface |
| `c09f3d56` | larp-ultrawide,larp | applies (3-way) | Capacities hook: reserve the alias pool the ultrawide mod sized |
| `221ed5b3` | larp-gpu | conflicts, port by hand | Streamline HUD-less: the first plane where the interface is a plane of the present |
| `16bcb73d` | larp-gpu | conflicts, port by hand | DLSS-RR specular motion: reflections on moving surfaces follow the reflected picture |
| `44bf2309` | larp-gpu | applies (3-way) | Card times: how long the swap chain's Present holds the submit thread and the graphics queue's lock |
| `971a0121` | larp-gpu | conflicts, port by hand | Streamline frame generation: present on a queue of its own |
| `9304895f` | larp-gpu | applies (3-way) | Staging: LARP_CARD_STAGING=1 puts it in CPU-mapped card memory on native Windows too |
| `d9525226` | larp-gpu | applies (3-way) | Card staging on by default for 1.6.2-pre.1, and its release notes |
| `fdfad24a` | larp-gpu | applies (3-way) | Card times: each render phase with the heaviest things that ran in it |
| `c3b2d8c7` | larp-gpu | applies (3-way) | Fed heap: LARP_FED_DIRECT=1 writes the title's announced ranges straight into CPU-mapped card memory |
| `cbdc0deb` | larp-gpu | applies (3-way) | Fed heap written straight into CPU-mapped card memory by default for 1.6.2-pre.2, and its release notes |
| `cceb74af` | larp-gpu | applies (3-way) | Shader cache: LARP_DUMP_DXIL writes listed programs' translated DXIL to a folder |
| `9b5460f7` | larp-shader,larp-gpu (shader) | applies (3-way) | Native 16-bit narrowing (LARP_NATIVE_F16): fptrunc to half with the console's NaNs, behind a test switch |
| `fc4dad9b` | larp-shader (shader) | applies (3-way) | Guarded runs as branches (LARP_GUARD_BRANCHES): reverse if-conversion behind a test switch |
| `db7f6891` | larp-gpu | applies | Shading rate: log the title's first calls' arguments (still nothing set on the host) |
| `53d2d187` | larp-gpu | applies (3-way) | Variable-rate shading (LARP_VRS): the title's shading-rate calls set on the host list |
| `0b406839` | larp-shader,larp-gpu (shader) | conflicts, port by hand | Read tables' constants through constant buffer views (LARP_CONSTANT_CACHE) |
| `eb9e3de5` | larp-shader,larp-gpu (shader) | applies (3-way) | Constant cache: table lists and computed offsets through constant buffer views |
| `29a8f79e` | larp-shader (shader) | applies (3-way) | Constant cache: declare the lists' raw view wherever the list windows are read |
| `860b15b8` | larp-shader,larp-gpu (shader) | applies (3-way) | Constant cache: read card-written heap bytes through the raw view |
| `ab18f4e8` | larp-shader,larp-gpu (shader) | applies (3-way) | Constant cache: per-lane list reads, card-written host buffers and a host-only bisect switch |
| `0eaf2cad` | larp-shader,larp-gpu (shader) | applies (3-way) | Constant cache: LARP_CONSTANT_CACHE=consts leaves the lists' reads raw |
| `89a9824d` | larp-shader (shader) | applies (3-way) | Constant cache: LARP_CONSTANT_CACHE_SKIP translates listed programs without it |
| `7bae5413` | larp-shader (shader) | applies (3-way) | Constant cache: LARP_CONSTANT_CACHE_SKIP=all keeps only the host's part |
| `39fdf4c5` | larp-shader,larp-gpu (shader) | applies (3-way) | Native 16-bit (on NVIDIA), guarded branches and VRS on by default |
| `e31da4f7` | larp-hle,larp-gpu | conflicts, port by hand | Benchmark route (LARP_BENCH_ROUTE=downtown), from larpcity/larp#6543 |
| `e22e09e1` | larp-shader (shader) | applies (3-way) | Constant cache: LARP_CONSTANT_CACHE_SKIP takes the cache's parts |
| `885c7b21` | larp-gpu | applies (3-way) | VRS off by default again; release notes for 1.6.3-pre.5 |
| `9b0f6dba` | larp-shader (shader) | applies (3-way) | Constant cache: read through a constant buffer view only where its value is used |
| `00d99b73` | locales,larp-launcher | conflicts, port by hand | Ray Reconstruction off by default |
| `812c0ff5` | larp-shader (shader) | applies (3-way) | Shader opt: the console's scalar loads read their place once (pass 1024, opt-in) |
| `614fdbb4` | larp-gpu | conflicts, port by hand | Present queue: drain it before a resize or a new swap chain, and keep the swap chain if it does not drain |
| `3614c26b` | larp-gpu | conflicts, port by hand | Present queue drain: a stuck drain fails at once until the fence moves, a lost device is reported |
| `c191adf4` | larp-shader (shader) | applies (3-way) | Shader opt test: drop an unused variable from the scalar reads test |
| `ca8372ce` | larp-gpu,larp-shader (shader) | conflicts, port by hand | Promoted table CBVs (LARP_PROMOTE_TABLE_CBV), from larpcity/larp#6317 |

## Not for VODKA

LarpCity's own launcher (`apps/larp-launcher`, VODKA has its Tauri launcher in `launcher/`), the fork's packaging and tuning tools. Their ideas may be worth rebuilding in VODKA's launcher, but not by cherry-pick.

- `d0fb8539` Fork release zips: tools/package-fork.ps1 and a release workflow
- `b61961d6` README: NVIDIA App screenshot; FG preset B and V-Sync must be forced on larp.exe; table matches the tuned setup
- `f05b60f2` Tuned profile at 67%, full settings table in the README, performance advisor
- `ba1e84d1` LarpLauncher: one program for setup, tuned settings, play, the advisor and signed updates
- `035ddb63` Conservative tuning (61% on the reference PC) that follows corrections from play
- `be6b4a20` launcher: settings parts in the log reader, card speed from a measured load
- `0e0b19cf` Reports, live F9 panel, zip updates, DLDSR output, NaN guard (from Bad3r)
- `ff9f3456` Reports to GitHub automatically (opt-in), one issue per PC with later reports as comments
- `902442e8` Launcher: import saves from other builds, and a gamepad dead zone tip
- `dd64700c` Baseline 2026-12-12c: cleaner car reflections and less noise around wheels in motion
- `afd2ad55` Baseline 2026-12-12d: distant-light RT shadows on again; reflections high, 4 samples, lighting medium
- `2bd9e6ee` Launcher: Performance tab no longer runs gh on every repaint
- `17420144` Flag unsigned releases and baselines; a release build without the key fails
- `4e965b2b` Launcher: the Play and Updates tabs scroll
- `52cea9ef` Updates write only changed files; releases reuse larp.exe when its code did not change
- `74b8050a` Launcher: security scan of updates before installing (on by default)
- `a9937fd0` Tuning counts DSR / DLDSR output; README: a DLDSR guide
- `74c43f25` DSR / DLDSR desktops turn ultrawide on by default; the desktop size is read live
- `17c71b8a` Launcher test: 4K-based DLDSR desktops (5120x2880, 5760x3240) turn ultrawide on
- `605bf9ed` Launcher: recommend settings on the Play tab; a tuned render size follows the output
- `0f5090a0` Pre-release channel: suffixed tags publish pre-releases; the launcher offers Stable or Pre-release
- `35ad86c7` Launcher: go back to stable from a pre-release
- `10cf8f15` Launcher: restart itself after an update installs
- `6c521225` Launcher: flag an update that changes the updater's security code
- `2070a128` Launcher: the security review for an update zip installed by hand
- `31dcccfd` DLSS mode names beside render sizes; one-click promote of a tested pre-release
- `ef83ab37` Baseline from the reference PC's settings; release descriptions from the repository
- `15c4873a` Baseline 2026-12-12g: the settings played on the reference PC now
- `3432bb8b` Launcher: find and import saves in the old container layout (VIctory, FoxHound, Darner)
- `a8346f05` Launcher: also look for ReVIctory's and VICTORY_DATA_DIR's saves
- `aa49babe` Update scan: a risky script line counts as new only if its action is
