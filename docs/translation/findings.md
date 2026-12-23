# Shader translation: findings on the reference PC

Working notes for making larp's translated shaders use an RTX 5080 better. Reference PC: RTX 5080 16 GB,
8-core X3D (single CCD), DLDSR 4587x1920, DLSS 46%, Ray Reconstruction on. Newest findings first in each
section. Rules for changing the translator: `docs/agents/shaders.md` (exact results, `SWITCHES`,
`sources()`, A/B timing, wave32 and wave64).

## LarpSandwich RTX 50 compiler port (2026-12-21)

The RTX 5080 comparison used the 1.6.8 Sandwich engine and the shader-port build
(`c434cc9`). GPU queue timestamps include gaps between command lists. The table
uses the mean of logged windows with at least 3,000 draws per frame.

| Run | Elapsed (s) | Selected windows | Host FPS | Graphics queue (ms/frame) |
| --- | ---: | ---: | ---: | ---: |
| 1.6.8, first | 140 | 13 | 30.3 | 22.36 |
| Port, first | 191 | 13 | 32.1 | 21.67 |
| Port, second | 301 | 6 | 26.4 | 13.82 |
| 1.6.8, second | 196 | 30 | 32.4 | 23.20 |

These runs capture different amounts of gameplay and include frame-generation
changes. The logs do not establish a performance delta. Reported per-shader
rows also vary with the number of calls and only include the largest entries
in each window. The timing run covers the shader port alone.

The port keeps Sandwich's Beer RR shader variants and fog guides. Beer already
passes the current frame's raw reflection rays to RR, including its own
handling of the GI Ultra, glass and water resolves. The v0.8.0 raw-reflection
variant uses a separate runtime selector. Its raw sun-shadow route also has
separate runtime wiring from Sandwich's full-rate RR sun shader. A combined
path needs a visual comparison across GI levels, water, glass and sun shadows.

Cache impact: FULL for translated shaders. The port changes the shared
compiler. Static-view promotion stays disabled because the Sandwich runtime
does not bind the promoted views. This comparison used native NVIDIA wave32;
AMD wave64 and per-program DXIL changes were not measured.

The v0.8.0 release audit found existing Sandwich support for distant-lamp
cube-array handling, DLSS mip bias and 16x anisotropic filtering, large pages,
idle-SR VRAM handling while RR runs, and splitting the oversized scattering
and trail passes. The compiler merge carries the wide lighting tile and water
transmission rules. The prerelease also takes the four-way lighting ordering
change, exact-size DLAA selection and feature reuse checks, and the two
conservative GPU defaults.

The remainder includes distinct runtime and launch integrations: static
views, AVX-512 software occlusion culling, PGO, mesh-dispatch reshaping, the
full live DLSS transition changes, foliage constant caching, the vignette
bilateral-grid override, water-disturber ordering, and AMD/Intel/Wine RT.
The prerelease source also takes the mounted-path normalization and
texture-release changes. Controller/audio/FG fixes were not established as
equivalent. This comparison did not exercise those changes or the wider
v0.8.0 settings and launcher migration.

## larp-more-better v0.8.0 vs LarpSandwich: full engine diff (2026-12-21)

v0.7.0-hotfix2 to v0.8.0 changed 445 files (+207k/-40k lines). By line match
against Sandwich (`tmp-cpu-claude/lmb-audit.tsv`): 79 files already present,
63 partial, 174 missing, 108 new files absent. Most absent lines are opt-in
work: native `sga` recording steps, UMA gutting/reverse VA, persistent TLAS,
async BLAS, lmb's own raw RR chain (`rrraw/*`), hot swap, QA/bench tooling,
settings inbox, varied weather, and the lmb.toml settings/launcher rewrite.

Default-on changes Sandwich lacks, cheapest first:

- Audio: DSP fast path and silence skip on by default; XMA adaptive wait
  (replaces a fixed 2 ms poll); 5.1 Side-to-Back remap for Windows Sonic.
- DualSense: speaker-off fix (#163; the pad-speaker hook is placed even when
  off, and Jack is never sent explicitly); PS5 haptic feel, Bluetooth haptics.
- DirectStorage: 4 KiB tail recovery for short RPF pages (mod physics pages),
  purge-and-retry on ERROR_NO_SYSTEM_RESOURCES.
- Input: LT no longer taken by auto pad pressure (#232); map cursor back to
  the pad on stick input; KBM binding migration (#288/#274, entangled).
- MFG unlocker DLL not loaded on RTX 20/30 (DLSS 0xBAD00004).
- xmem reservation pruning; relay/land threads above normal.
- GPU correctness: root-argument cache invalidated on texture/RT write
  epochs (likely the foliage flicker fix; inferred); view-heap caches keyed
  by `paging_id` (ABA after heap recreation); RR guides kept out of the alias
  pool on RR-capable hosts (likely #305; inferred); FG capture epoch and
  copy pool 8 to 12; water reflection resolve `9a33a94e28209a2f` indirect fix.
- DLSS/RR: preset F gated on driver 580+; RR bias mask and colour sanitize;
  RR exposure contract; history reset after 1 s gaps; SR jitter phases.
- Vignette off: lmb patches the bilateral grid `fd46520032208bed` CB; Sandwich
  only disables the composite vignette.
- Samplers: NVIDIA guide LOD bias curve as auto, aniso rules.
- Larger perf work: AVX-512 software occlusion (larp-recomp; Sandwich's
  recomp config defaults all off), translator thread priority/largest-first,
  sharded texture-event readers, heap pass defer-wait, space4 static views,
  zero-GS rectangles and mesh Z-fold (#4224).
- Water disturber order (needs larp-loader `jmp_site`, `title_tls_block`);
  async game saves (xasync refactor); 16:10 outputs (#238).
- AMD/Intel/Wine only: mesh F16 intrinsic off on AMD, drop RT on unbuilt
  TLAS, NVAPI RT native/elide off on Wine.

Ported to the 1.6.9-pre.1 branch (agent/claude/sandwich-cpu): DSP defaults,
XMA adaptive wait, 5.1 remap, relay/land priority, xmem pruning, map cursor,
DualSense speaker/feel/Bluetooth, DirectStorage short pages and resource
retry, MFG RTX 20/30 guard, #232, AVX-512 occlusion (default on), BLAS
position-copy elision keyed on replacements that bind the pool (Sandwich's
replacements don't, so the copies now go), and the anisotropy rules (not the
new mip bias curve). Skipped as too invasive for this release: view-heap
cache rework, NGX FG capture epochs (Streamline is the default backend),
static views, zero-GS rects, RR mask/exposure, vignette grid, water order.

Sandwich already has: rain fix (set by its launcher's Weather Fix option),
tree quality, NV heap guard (in its launcher), packfile I/O error handling,
RR jitter floor 32, idle SR under RR. Its translator thread count and
DirectStorage staging floor differ on purpose.

Not read: larp-gpu descriptor.rs, descriptor/host.rs, most of host.rs and
list.rs, heaps, barriers, drivercache, gbuffer, cardmem, directslab, pager,
wcheap, monitor, t4, sharpen, shader_cache, slfg, xefg, pieces, shadow,
heapahead; larp-ingame-ui; the lmb settings rewrite. "Inferred" rows rest on
code comments, not lmb's issue text.

## Nsight GPU Trace (RTX 5080, 2 frames in play, 2.3 M shader samples, 1,790 shaders)

Read through Nsight's own MCP server (`ngfx-mcp.exe --transport stdio --profile native`, protocol
2026-07-28 with `io.modelcontextprotocol/*` request metadata; tools `gpu_trace.open_trace`,
`get_shader_catalog`, `get_shader_profile` query `performance` per `shader_index`). Launcher:
`Larp\Nsight-GPU-Trace.bat` (no `--platform`: Qt takes it; `LARP_CACHE_DIR` pointed at `cache-nsight`,
which shares `shaders`, `dstorage`, `images` but holds no pipeline list, else the start-up hold makes
~115,000 pipelines through Nsight's interception at 1-6 a second).

- **Stall mix, all shaders:** Long Scoreboard (memory loads) 40.4%, Wait 17.3%, Selected (issuing)
  12.7%, **No Instructions (instruction cache) 12.6%**, Not Selected 4.1%, Short Scoreboard 4.0%,
  Math throttle 2.7%. The SMs mostly wait; too few warps to hide load latency fits the 200+
  registers a thread PIX showed.
- **Heaviest shaders:** an NVIDIA SDK compute shader (DLSS / Ray Reconstruction) 9.8%; then **mesh
  shaders**: 6.7 + 5.9 + 5.4 + 3.6 + 1.7 + 1.5 + 1.4 = about 26% together, each Long Scoreboard
  35-44% and **No Instructions 13-30%** (large translated mesh programs thrash the instruction
  cache); fragment shaders 3.0%, 1.6%, 1.3% with Long Scoreboard 54-59%.
- The trace holds no SASS (`code_files` empty, `sass_counters.available` false), so register counts
  per shader still need another route.
- **New suspect for the memory waits:** the console reads constants through its scalar cache; larp's
  programs read them as raw buffer loads of the title's heap (`rawBufferLoad`), which on NVIDIA take
  the L1TEX path (Long Scoreboard) instead of the constant cache. Route: give uniform constant reads
  a real constant buffer view where the bytes allow it.

## Why the shaders wait on memory: measured causes and routes (2026-12-14)

Static profile of the 12 heaviest programs' DXIL (`larp translate --list`, `LARP_EMIT_DUMP`, NVIDIA
host, wave32, native 16-bit, guarded branches; `dxc -dumpbin`, counted per instruction).

| program | instr. | selects | buffer reads (same address in all lanes) | list / shift / data reads, distinct | max live values |
|---|---|---|---|---|---|
| shadow cascades be6ce5d8 | 21,812 | 2,640 | 575 (553) | 134/45, 29/9, 408/93 | 197 |
| vehicle livery 19acd330 | 14,612 | 2,222 | 317 (186) | 40/16, 38/14, 239/196 | 172 |
| terrain mesh df4b2c77 | 9,576 | 980 | 306 (287) | 59/39, 25/19, 221/196 | 194 |
| scattering 915ed81e | 7,743 | 770 | 275 (275) | 68/55, 9/6, 195/150 | 236 |
| material masks f0c91b4d | 6,001 | 706 | 128 (122) | 42/35, 8/7, 77/50 | 246 |
| final gather 940c2635 | 5,331 | 597 | 174 (142) | 65/38, 23/7, 76/66 | 116 |
| scattering c7feccae | 4,813 | 535 | 174 (174) | 57/50, 8/6, 108/98 | 195 |

("Max live values": SSA values live at once in program order, a lower bound on the registers the
driver needs before spilling; "distinct": reads of the same value number, i.e. the same address
from the same operands.)

**Three causes, in order of likely weight**

1. **Too few warps to hide the wait (occupancy).** Little's law: the loads a core must keep in
   flight = latency x issue rate. With an L2 hit ~300 cycles and DRAM ~600+, only many warps (or
   many independent loads per warp) hide it. On Blackwell (64 Ki registers per SM, at most 48 warps)
   the warps an SM holds are about 65,536 / (32 x registers per thread): 64 registers -> 32 warps,
   128 -> 16, 168 -> 12, 200 -> 10, 255 -> 8. The heavy programs keep 100-250 values live, so they
   run at 8-16 warps of 48: when those all wait, the SM idles (the 40% Long Scoreboard). SSA
   interference graphs are chordal (Hack and Goos 2006): the registers needed equal the most values
   live at one point, so lowering that maximum is the lever, not a cleverer allocator.
2. **Reads repeated and chained.** A table's resource costs a chain: list word (`t252`) -> shift
   (`t253`) -> data, each waiting on the one before. And the same read is repeated: be6ce5d8 reads
   one 16-byte row of a table's constants (heap view, fixed offset +48) 92 times in 92 of its 731
   blocks, 424 of its 571 buffer reads repeat an earlier one. `FIXED` (`emit/bitcode/opt.rs`) merges
   repeated reads only in programs that store to no buffer: a program that stores may hold a
   writable view over the graphics heap its constants lie in. be6ce5d8 has 7 stores, so nothing
   merges.
3. **Per-pixel work proper** (textures, vertex data): the title's own; only more warps hide it.

The constant cache (`LARP_CONSTANT_CACHE`) aimed at a part of cause 2 and measured slower: the
lighting computes took 1.7-3.7x their time (card times, consts run against the `SKIP=all` run), fps
about the same. Its fallback branches and dword selects grew the programs 15-30%, which works
against cause 1.

**Routes, with what each costs and why it is exact**

- **A. Measure first (one Nsight session):** registers per thread and warps per SM for the 10
  heaviest programs. Confirms or refutes cause 1 before any building.
- **B. Scalar reads read once per program.** On GFX10 the console's scalar loads (`s_load`,
  `s_buffer_load`) go through the scalar data cache, which a program's own vector stores do not
  update: without `s_dcache_inv` (or a `glc` scalar load) a scalar read after a store may return the
  old bytes. So giving every scalar read of the same address the first read's value is a result the
  console itself can give, also in a program that stores. Route: the lowering marks the reads it
  makes for scalar loads; `FIXED` treats those as fixed when the program has no `s_dcache_inv` and
  no `glc` scalar load. be6ce5d8 alone would drop about 400 dependent reads. Needs maintainers'
  agreement that "a value the console may give" meets `docs/agents/shaders.md`.
- **C. The opt-in passes (`HOIST`, `LICM`, `GUARDED`; `LARP_SHADER_OPT=1023`).** Already written and
  exact; off by default. Hoisting trades repeated work for longer live ranges (Briggs, Cooper and
  Torczon 1992 on rematerialization). Measured on the 10 heaviest programs: 1-4% fewer
  instructions, not one buffer read fewer, the most values live at once equal or up to 7 more. A
  small lever: they do not reach the repeated reads, which `FIXED`'s store rule keeps (see B).
- **D. Reverse if-conversion (`LARP_GUARD_BRANCHES`).** 10-15% of the instructions are selects; a
  guarded write keeps the old value alive across the region. The switch exists; it has not been
  timed alone.
- **E. Shorter chains: the shift in the list word.** The raw-view shift (0, 4, 8 or 12 bytes) took
  2 bits of the list word until it moved to `t253`, because a slot rewritten after its word was
  built gave the old shift. Rebuilding the words that name a rewritten slot (or never rewriting a
  slot a live list names) would drop one dependent read per access.
- **F. Resolve descriptors on the CPU at bind time** (yuzu and Ryujinx "constant buffer tracking":
  the translator records where a texture handle comes from, the CPU reads it at draw time and binds
  the real texture). larp builds the lists on the CPU already: for entries a program reads at fixed
  places, the host can pass the final heap index as a root constant. Removes the list read.
- **G. Uniform values kept provably uniform** (divergence analysis: Sampaio et al. 2013; Mesa NIR,
  AMD ACO). NVIDIA keeps values it can prove warp-uniform in uniform registers (UR), off the vector
  register budget. The console's SGPRs are uniform by definition; the lowering mixes them with lane
  values in places (`select`s on lane conditions). Uniform constant-buffer results also land in UR:
  this is the part of the constant cache worth keeping, as reads made once at the top (with B),
  without fallback branches.
- **H. Specialisation per draw** (Dolphin's ubershaders plus specialised shaders; yuzu/Ryujinx;
  partial evaluation, the first Futamura projection). Fold the constant words a draw keeps fixed,
  compile in the background, draw with the generic program until ready. Exact by construction.
  Largest gain on the uber-shaders (19acd330: 2,222 selects), largest cost (variants, cache size).
  Which words to fold: the ones with few distinct values per program in a capture (low entropy).
- **Order:** A, then C and D (switches that exist, two short sessions each), then B (small, exact,
  large on programs like be6ce5d8), then E or F, then G, then H.

## Constant reads (lead for the 40% memory waits)

Loads in the dumped heavy programs, by whether the address is warp-uniform (built from constants,
root constants, `waveReadLaneFirst`, the fixed raw view of title memory `t252` and loads at uniform
addresses): mesh df4b2c77 202 uniform raw / 78 per-lane raw / 37 samples; mesh a6a6702e 174 / 48 /
31; opaque 19acd330 148 / 131 / 29; water 915ed81e 253 / 10 / 40; lighting 940c2635 118 / 23 / 7,
f0c91b4d 114 / 5 / 1, 34fb51b8 99 / 0 / 1; grass ps 24 / 0 / 3. Most loads are the console's scalar
constant reads, emitted as `rawBufferLoad` on `t252`: on NVIDIA the L1TEX path (Long Scoreboard),
not the constant cache.

Design: constant-buffer views over the fed heap in overlapping 64 KB windows every 32 KB (about
5,600 descriptors for 174 MB, made once), and a uniform raw load at byte A as
`cbufferLoadLegacy(window A >> 15, row (A & 0x7FFF) >> 4)` with the dword picked: the same bits.
Open point: ranges the GPU writes (`cards_own`, frame heaps 4 and 5) need the constant cache
invalidated after those writes, or stay on the raw path.

Built (`LARP_CONSTANT_CACHE`, off unless set; part of `SWITCHES`):
- Windows: 16,384 constant buffer views (64 KiB every 32 KiB, 512 MiB) in the last slots before the
  view heap's null slot (983,615..999,998), taken from the staged views' region (262,144 to 245,759
  staged views). Slot 983,614 is a null constant buffer view. Made once with the heap view; only
  the first 5,568 cover the 174 MiB heap, the rest stay null.
- A table's constants in the heap view (word bit 31) at a row the code fixes below 2,048 read
  `cbufferLoadLegacy(window units >> 11, (units & 2047) + row)`; the window index is uniform, so a
  constant view is one handle. Rows past 2,048 and offsets the code computes keep the raw path.
- Constants not in the heap view (a host buffer at 256 bytes, the null view) take two adjacent
  slots: the raw view and a constant buffer view after it; the word carries bit 30
  (`CONSTANTS_TWIN`). A word with neither bit reads a null constant buffer view (zeros).
- Ranges the GPU writes never reach the heap view (only fed, CPU-written bytes do), and the host
  buffers already bind as root constant buffer views the same way, so no new coherence case.
- Replacement shaders take a word as a slot: bit 30 is stripped with the packed shift for them.
- Buffer views in the heap view (`BYTES_IN_HEAP`) read by scalar loads at a fixed offset below
  32 KiB also read through the window; a view outside the heap view takes the raw load on a
  uniform branch.
- Validation, all programs as on the host heap (`LARP_VIEW_LIMIT=999999`, with native 16-bit and
  guarded branches): the same 25,542 validate and the same 152 fail as without the switch.
- Loads per program (raw / constant buffer, before -> after; raw loads left are the fallback branch):
  mesh df4b2c77 280/3 -> 251/126; mesh a6a6702e 222/3 -> 204/113; opaque 19acd330 279/3 -> 272/30;
  water 915ed81e 263/1 -> 113/181; lighting 940c2635 141/1 -> 114/54, f0c91b4d 119/1 -> 100/76,
  34fb51b8 99/1 -> 70/42; tree 659fe9ca 24/2 -> 15/17; mesh 0a2ea81c 94/3 -> 85/28. DXIL grows
  3-10% (the fallback branches). Still raw: the table lists (`t252`, about 60 per mesh program),
  offsets the code computes, per-lane views.
- First game run (build 0b406839, all switches): about 23 minutes on the loading screen
  translating (at most 16 draws a frame), then a GPU hang (TDR, device removed) as the world
  began to draw. No DRED in that run; VRS saw only rate 0x0 with combiners [0, 0]. Not yet
  known whether the constant cache causes it. The installed replacement shaders were older than
  the build's (190 files differed); now installed from the build.
- Added after the upstream merge: the table lists (`t252`) through 128 windows of the scratch
  chunk in the lists' descriptor table (`b256..b383` space1), and constants at computed offsets
  through the heap view's windows. Loads (raw / constant buffer): mesh df4b2c77 217/185 (no
  `t252` raw load left); mesh a6a6702e 175/161; water 915ed81e 44/279; lighting 940c2635 72/119,
  f0c91b4d 66/118, 34fb51b8 17/102. DXIL grows 15-30% (dword selects, fallback branches).
  Validation unchanged. The `larp-shader` GPU tests build their own root signature without the
  windows and fail with the switch on; they pass with it off.
- Second game run (build eb9e3de5): black screen, every pipeline refused. A stage that read its
  lists only through the windows no longer declared `t252`, so the host built no lists' table and
  the root signature lacked `b256..b383` (debug layer: "Shader CBV descriptor range ... is not fully
  bound in root signature"). Fixed in 29a8f79e; `larp translate --pipelines` (offline host now
  has the same table) makes all 25,694 pipelines on the RTX 5080 with the switch on, 14 minutes.
- Third game run (build 29a8f79e, DRED on): first world frames, then a GPU hang (0x887A0005).
  DRED: stopped at command 444 of 920, indirect mesh draws [mesh adc5c689 / pixel 64ea0f34] and
  [mesh 89a62261 / pixel 6539386a]; the title's GPU-driven draws, whose data the card writes in
  the fed heap's frame heaps 4 and 5 (`heapfeed::cards_own`). Likely stale constant-cache reads of
  card-written bytes. Fixed in 860b15b8: heap words for card-written bytes carry `HEAP_RAW_ONLY`
  and keep the raw load (uniform branch); validation and all 25,694 pipelines unchanged.

## Variable-rate shading

F10 `vrs_enabled` sets the game's own flag, but larp drops the game's shading-rate call: console
list method slot 124 (`0x3e0`; `0x3f0`/`0x400` on newer lists) is `ignored_state` in
`crates/larp-gpu/src/list.rs`. The RTX 5080 has VRS tier 2 (per-draw rate, per-primitive rate,
screen-space rate image with 16x16 tiles). Next: log what the game passes, then map it to
`RSSetShadingRate` (and a rate image if it uses one).

Built (`LARP_VRS`, off unless set): slot 124 calls `RSSetShadingRate(rate, combiners)` with the
D3D12 rates (0x0, 0x1, 0x4, 0x5, 0x6, 0x9, 0xa) and combiners 0..4 on tier 2; anything else is left
unset and logged once. The rate is kept in the draw state and set again on a new host list. Not yet
seen in game: the argument layout (rate, pointer to two combiners) is assumed from D3D12.

## Three theoretical routes to a large gain (2026-12-13, from comparable problems)

Whole-run numbers from `larp translate shaders.rpf`: 32.5 M vector instructions, **3.53 M guarded**
(an EXEC guard as `select(old, new)`), 806 k per-lane branches of which 350 k uniform; 26,084 programs.

1. **Recover the console's scalar registers as NVIDIA uniform registers** (divergence / uniformity
   analysis). RDNA keeps per-wave values in SGPRs; Turing+ has a uniform datapath (UR registers) the
   driver uses only for values it can prove warp-uniform. Comparable: LLVM AMDGPU divergence analysis,
   Mesa ACO, Coutinho et al. 2011 (divergence analysis), dxil-spirv's SGPR handling. Route: carry the
   lowering's scalar/vector split into the DXIL so every SGPR-derived value is provably uniform to the
   driver (built only from constants, root constants, uniform loads and wave reductions; no
   per-lane booleans mixed in). Expected: fewer per-thread registers in the 200+ programs, higher
   occupancy. Verify first: Nsight registers per shader and UR usage.
2. **Specialise the uber-shaders per draw** (Dolphin's ubershaders + specialised variants, yuzu /
   Ryujinx state-keyed variants, DXVK spec constants). The heavy G-buffer programs are uber-shaders
   (19acd330: 15k instructions, 2,194 selects) branching on values that are constant for a draw
   (root constants, constant-buffer words). Route: record which such words each draw uses, compile a
   variant with them folded in the background, draw with the generic one until it is ready. Exact by
   construction (the same values, folded). Expected: large on the biggest programs; cost: variant
   count, compile time, cache size.
3. **Reverse if-conversion of EXEC guards** (Warter et al. 1993, 'Reverse If-Conversion'; LLVM
   StructurizeCFG / divergent-branch lowering). A guarded run computes for every lane and keeps old and
   new values; when a whole warp's guard is off it still runs. Route: turn long guarded runs into
   branches (`if (guard)`), so a warp with no active lane skips them and the region's temporaries die
   inside it; and fix the wave-wide exchange form so the tiled shadow programs no longer need lane
   pairs (two lanes a thread). Expected: less executed work where guards are mostly off, half the
   registers in the paired programs.

## Where the card's time goes (larp card times, no frame generation, uncapped, 46%)

About 25.7 ms of graphics-queue work a frame; 34–37 base fps; GPU 94–99% busy.

| Phase | ms | Heaviest programs (ms a frame) |
|---|---|---|
| Lighting | 5.7 | compute 65de113e23fa4fdd 0.26, 34fb51b8a0312e82 0.26, 2dc364df5d3278b8 0.25, 940c2635dc1312f4 0.17, f0c91b4d2578f5bf 0.16 |
| Post effects | 5.6 | DLSS + Ray Reconstruction 3.14 (NVIDIA's), pixel 7c649c422f6208e4 0.64 (final pass, at 4587x1920), NIS 0.30, pixel 98bd9f9ae5f9c7e3 0.22 |
| G-buffer, opaque | 2.1 | pixel 19acd330dacc8f32 0.78, 2af15279e972b948 0.22 |
| Ray-tracing structures | 1.5 | larp's builds 1.06 (genuine: ~340 updates, ~5 builds, 6 top levels a frame; 0 failed updates) |
| Water | 1.5 | compute 915ed81ea580a276 0.38 |
| G-buffer, trees | 1.5 | pixel 64ea0f3428db6a24 0.30, 659fe9cae59dbd88 0.28, 6539386abadf88c7 0.28 |
| G-buffer, grass | 1.3 | mesh df4b2c7798c14c90 + pixel d9fcb8a4425fc59b 0.75; mesh a6a6702e5c2a8ba9 + pixel 43fc2af1f70920f1 0.55 |

These are the translation targets: the game's own programs as larp translated them.

## PIX capture (`Downloads\GPU 1.wpix`, Graphics Queue 1)

- 16,188 draws and dispatches in the frame (6,140 ExecuteIndirect, 5,301 DispatchMesh, 3,665 Dispatch).
- **Registers per thread** (NVIDIA counter `tpc__average_registers_per_thread`), events by bucket:
  under 64: about 3,200; 64–127: about 3,400; 128–191: about 2,600; **192–287: about 2,300**.
  At 128+ registers an SM holds at most about half its warps; at 192+ about a quarter.
- The heaviest real work runs at **13–26% warps active** (occupancy) while busy, with SM throughput
  24–44% and the texture pipe nearly idle (2–4%), FMA 15–26%: consistent with register-limited
  occupancy rather than memory or math limits. Needs the per-shader view to confirm.
- **PIX replay timings are mostly waits:** 552 events show 5–38 ms with the SM under 2%: Graphics
  Queue 1 waiting on another queue in PIX's replay. larp's live card times show both host queues
  waiting on each other 0.0 ms a frame, so this is the replay's ordering, not play.
- The event list export carries no pipeline or shader names, so a register count cannot be tied to
  a program from the CSV alone; PIX's window shows it per event.

## The translator (larp-shader)

- **Native 16-bit narrowing: instruction counts (dumped DXIL, same programs, switch off -> on).** Tree
  659fe9ca 7,338 -> 5,025 (-31.5%, 233 narrowings); grass mesh 0a2ea81c 2,945 -> 2,719 (-7.7%); opaque
  19acd330 / 2af15279 -70 each (-0.5%: 7 narrowings; most of their `UMin` are other uses); lighting
  2dc364df, 940c2635 unchanged (no 16-bit math). In-game A/B of 2026-12-13 inconclusive: the runs were
  at different places and render sizes, and programs without 16-bit math moved as much as those with
  it. An A/B needs the same spot and view, standing still.
- **16-bit chains:** of the tree shader's 233 narrowed halves, 21 are widened straight back, 48 are
  packed into a dword beside another half, 164 are masked and then merged through phis and selects
  before a later read. A widen-of-narrow peephole would reach about 9%; the rest needs registers kept
  as native half pairs across joins (a register-model change). Not next.
- **Legacy multiply:** already narrowed upstream (`legacy_mul`: plain product where a factor is
  proven nonzero-finite or both finite and non-negative, NVIDIA fast path dropping one compare). Little
  exact headroom left. Off the list.

- **Native 16-bit narrowing, verified (2026-12-13).** `f16_hardware_test` (larp-gpu, ignored): an RTX
  5080's `fptrunc float -> half` (SM 6.2 native 16-bit, compiled by dxc 1.8.2502) gives the exact
  path's bits for all 4,278,190,082 non-NaN f32 inputs (normals, denormal halves, overflow to
  infinity, signed zeros); every NaN comes out `0x7FFF` (16,760,830 differ from the console's
  quieted payload). Built as `LARP_NATIVE_F16` (`f16_bits_rne_native`: fptrunc, bitcast, zext, and a
  select for NaNs: about 10 instructions against about 20). Needs flags bit 5 and 23, `SFI0`
  0x40000 and the data layout `i8:8-i16:16-f16:16`. `larp translate --validate shaders.rpf`: the
  same 25,542 programs validate with and without it; the 152 that fail do so the same way both times
  (mesh output over 32768, signature parts, interpolation packing: pre-existing). In-game A/B: to do.
  Not yet checked on AMD.

- **Dumped DXIL of the 17 heaviest programs** (`LARP_DUMP_DXIL`, `Larp\dxil-dump`, disassembled with
  `dxc -dumpbin`). Per program: lines, `legacyF16ToF32` (16-bit widenings), `binary.i32 40` (UMin, one
  per RNE narrowing plus other uses), selects:
  opaque 19acd330 15.3k / 96 / 279 / 2194; opaque 2af15279 16.4k / 122 / 298 / 2283; tree 659fe9ca
  7.7k / 253 / 245 / 348; lighting 65de113e 23.2k / 0 / 74 / 6952; water 915ed81e 8.3k / 17 / 82 / 766;
  final 7c649c42 2.7k / 0 / 33 / 186; grass ps d9fcb8a4 and 43fc2af1 1.3k / 19 / 13 / 149 (small
  programs: their cost is how many pixels they run on, not their code).
- **Lane pairs** (`emit/bitcode/pairs.rs`, rule `LanePairs` in `emit/by_hash/whole.rs`): the tiled
  shadow programs `CS_ShadowRenderTiled*` (65de113e and ten more) run two console lanes per host
  thread: every varying value twice, every lane branch taken by the wave with guarded writes
  (65de113e: 5,646 of 6,952 selects take an `and` guard; 151 `waveAllTrue`). Chosen on purpose:
  the cheaper forms gave 16x16-pixel staircase tiles in local-light shadows on NVIDIA (#391, #2549).
  Not a first target.
- **Legacy multiply** in the G-buffer pixel programs: about 670 selects of the form
  `(a == 0 || b == 0) ? 0 : a * b` (the console's DX9-style multiply), about 5 instructions each.
- **Lane-mask bookkeeping:** about 700 `i1` selects on `icmp ne 0, mask` in 19acd330.
- **Correction to lead #1:** `f16_bits_rne` is already a tuned conversion-free form (a float add
  rounds the mantissa; checked for all 2^32 inputs on an RTX 5070 Ti, `rne_tests`): about 20
  instructions, not 26. The bigger cost is the shape: every 16-bit op widens its inputs and narrows
  its result, so a chain of n half ops does n narrowings. Native 16-bit types (SM 6.2,
  `UseNativeLowPrecision`) would compute the chain in half registers: add, sub, mul, div and sqrt
  of halves rounded once equal f32-then-RNE (24 >= 2*11+2), so those match; FMA, the round-toward-
  zero regions (`round16 == 3`) and NaN payloads need their own proof or keep the emulation.
  Cache impact: FULL for programs with 16-bit math.

- **16-bit float math is emulated in 32-bit, with a costly rounding step (lead #1).** The translator has no
  16-bit types (`emit/shader.rs` `Types`: i1, i32, f32; no `UseNativeLowPrecision` flag). Each console
  16-bit float operation (`v_add_f16`, `v_fma_f16`, the `v_pk_*` packed pairs via `packed16`, `valu16`)
  widens its operands with `legacyF16ToF32`, computes in f32, then narrows the result with
  `f16_narrow` -> `f16_bits_rne` (`emit/lower.rs` ~9223): about **26 integer instructions** per result
  (min/max clamps, shifts, adds, compares, selects) to get round-to-nearest-even bit for bit, because
  D3D lets the host's own `f32tof16` round toward zero (NVIDIA's, AMD's and WARP's do). So one
  16-bit op costs about 30 instructions and several live temporaries instead of 1-3; a packed pair
  about 60. RDNA2 titles use packed halves heavily in lighting and post effects. To measure: count
  the narrowing sequences in the dumped DXIL of the heavy programs.
  - Fix idea A: DXIL SM 6.2 native 16-bit types (`-enable-16bit-types`): `fptrunc float -> half` is
    IEEE round-to-nearest-even, 1-2 instructions. Must be checked bit for bit against `f16_bits_rne`
    for all 2^32 inputs on the GPU (NaN payloads: RDNA2 keeps the payload's top bits, quieted; f32
    denormals read as zero; overflow to infinity) - patch the NaN case with a select if it differs.
  - Fix idea B: compute the op itself in native f16 where that is exact (a single add/mul of two
    halves rounded once equals f32-then-round, 24 bits > 2*11+2); FMA needs care (double rounding).
  - The `round16 == 3` (toward zero) path has its own sequence; the title uses it around 16-bit
    interpolation.

- Output: DXIL SM 6.6. Descriptors through `ResourceDescriptorHeap[]` / `SamplerDescriptorHeap[]`,
  view lists in a raw buffer at `t<SLOT_TABLES>`, constants read as raw bytes of the title's heap.
  Compute that uses cross-lane operations declares the console's wave size (`WaveSize`).
- Clean-up passes (`emit/bitcode/opt.rs`, all exact; which run is `LARP_SHADER_OPT`, part of the
  cache key): DEAD, FOLD (integers only), REUSE, FACTS, LOADS, FIXED, HOIST (descriptor handles),
  LICM.
- **Likely register pressure source (hypothesis, to verify):** the lowering emulates the console's
  64-lane execution mask. Every instruction under the mask writes `select(active, new, old)`, so a
  guarded write keeps the register's old value alive whether anything reads the new one or not
  (opt.rs: "a guarded write reads the register's old value"). FACTS folds the condition inside a
  branch that already tested it, but in long shaders with masked regions the old values may stay
  live across the whole region and push NVIDIA's register allocation toward 200+.
- Other things to check in the heavy programs' DXIL: full 64-bit or 32-bit math where the console
  used 16-bit; every dword of a register computed even when only some are read; wide temporaries
  kept for the console's register layout.

## Getting a shader's translated code

- The shader cache (`Larp\cache\shaders\<2 hex>\<blake3>`) holds entries in larp's `VSH2` encoding
  (older `VSH1`): stage, then the DXIL container (`DXBC` magic), then binding data. Keyed by the
  container's content, not the 64-bit program hash shown in card times; whether an entry also carries
  that hash is being checked (`code_key`).
- `larp.exe translate <paths> --list` translates the game's shader files; `shader-info --disasm`
  lists native instructions. Disassembling DXIL: `dxc.exe -dumpbin` (Windows SDK 10.0.26100, x86).

## Tools on this PC

- PIX 2612.02: replay needs Windows Developer Mode and administrator rights. pixtool's `--counters=`
  must not be quoted (a quoted option is read as `counters=...`); `%` must be `%%` in a `.bat`;
  `--queue-name="Graphics Queue 1"`. Exporting Graphics Queue 2 fails inside PIX (0x8000ffff).
  Script: `Downloads\Export-PIX-Counters.bat`.
- Nsight Graphics 2026.4.1 is downloaded (`Downloads`), not installed: it gives per-shader register
  counts and stall reasons directly.

## Scalar reads once (`LARP_SHADER_OPT=1151`) in play, and an offline profile of all programs (2026-12-15)

Offline, whole game (`larp translate --list --jobs 16` with `LARP_EMIT_DUMP`, 25,758 programs, about
90 s), the 52 largest programs and the known heavy ones profiled from `dxc -dumpbin` (block-level
liveness; a bitcast counts as its own value, so live counts run high):

| passes | instructions | selects | buffer reads | sum of max live values |
|---|---|---|---|---|
| default (127) | 2,122,852 | 299,880 | 71,071 | 12,770 |
| + scalar reads once (1151) | 2,118,153 | 299,857 | 68,918 (-3%) | 12,952 (+1.4%) |
| all (2047) | 2,071,390 (-2.4%) | 270,787 (-10%) | 68,918 | 13,295 (+4%) |

The scalar pass changes only be6ce5d8 (shadow cascades): reads 576 -> 439, most values live 161 -> 183.
Merging repeated reads lengthens the first read's live range: fewer loads, more registers.

In play, standing at the save's spot (installed 1.6.3-pre.5 build from `promote-cbv`, bench settings,
60 fps cap, no frame generation, 180 s a run, A-B-B-A-A-B-B-A, unattended):

| arm | runs | fps (median) | p99 ms | card ms a frame, per run |
|---|---|---|---|---|
| default | 4 | 42.6 | 25.5 | 18.58, 16.82, 17.28, 16.35 |
| scalar reads once | 4 | 42.7 | 25.3 | 16.84, 16.97, 16.36, 16.83 |

**No difference, as expected here:** be6ce5d8 does not run at this spot (absent from every card-time
report). The run measures the noise floor instead: about +-0.5 ms card time between runs of one build
(the first measured run of a series reads high). The card was 76-82% busy at about 43 fps, so the old
85%-busy filter drops every window at this spot; 50% still drops a paused game (about 27%).
To judge this pass, a spot or route where the tiled cascade shadows run is needed.

### All passes (LARP_SHADER_OPT=2047) in play (2026-12-15)

Same save spot and method as the scalar-reads A/B above (installed `bin\larp.exe`, `LARP_SETTINGS_SET=bench`,
1 warm-up + 8 measured runs of 180 s, arms interleaved ABBAABBA, 5 s windows with the card ≥50% busy).
The first 2047 launch re-translated everything (about 16 min).

| arm | runs | fps | p99 ms | card ms a frame | card ms per run |
|---|---|---|---|---|---|
| default (127) | 4 | 42.4 | 25.5 | 16.87 | 18.83, 16.48, 16.94, 16.79 |
| all passes (2047) | 4 | 42.6 | 25.4 | 16.81 | 17.58, 16.69, 16.92, 16.50 |

- Null: −0.06 ms card a frame, well inside the ±0.5 ms run-to-run noise. Offline, 2047 cut instructions 2.4%
  and selects 10% on the 52 picked programs but raised max live values 4%; on the 5080 neither shows in play.
- Per program, the largest moves are ±0.05 ms and go both ways (e.g. 818a9a0e −0.028, 6697dff1 +0.018).
- Takeaway: the driver already does what the extra passes do. Instruction/select counts are not what limits
  the card here; the spot is limited by the title's CPU (see docs/tuning/findings.md).

## Terrain and foliage programs: console against translation (2026-12-23)

- `larp shader-info` on `shaders.rpf`: 26,503 containers, **0 with LLVM bitcode**: the title ships only
  GFX10 code, so translating it is the only route (no high-level DXIL to recompile).
- The heaviest "grass" draws in the grass card times are the **terrain**: mesh `df4b2c7798c14c90` and
  `a6a6702e5c2a8ba9` are `MS_VS_TransformTerrainNormalTint`; their pixel programs (`d9fcb8a4425fc59b`,
  `43fc2af1f70920f1`, `PS_DeferredTexturedStdNC`) are small. Foliage meshes `adc5c689b0552cc2` /
  `89a622617919c92a` are `MS_VS_PropFoliage(Skin)Deferred`.
- Console registers (native record): terrain meshes wave64, **111** and 82 VGPRs; foliage meshes wave64,
  136 and 138; their pixel programs 31–35. All mesh programs and 91% of pixel programs are wave64; median
  VGPRs Ps 36, Ms 45 (p90 112–114).
- Translated for a 32-wide host (`LARP_HOST_MAX_WAVE=32`, `larp translate`, dxc `-dumpbin`): no
  groupshared, no barriers, 3–4 wave ops each; terrain mesh 2,205 DXIL ops (console 22 KB code), 128
  threads, at most 128 vertices and 128 triangles, 7 attribute rows. The translation adds no cross-lane
  emulation here: the cost is the title's own per-vertex work (306 buffer loads, 38 texture reads).
- Still unknown: NVIDIA's register count and occupancy for these programs (needs a PIX capture in the
  grass), and whether the 128/128 mesh output limits cost occupancy on the host.

### PIX capture in the grass (`captures/grass.wpix`, 2026-12-23)

Taken with frame generation off, `LARP_PIX=1`, and `LARP_RT_NVAPI_NATIVE=0` + `LARP_REBAR_FED_HEAP=0`:
with NVAPI shader extensions and the GPU_UPLOAD fed heap on, PIX 2612.15 and 2612.02 both threw inside
the title's `ExecuteCommandLists` (`host.rs` `execute_lists`) at capture and the game aborted. Exported
with pixtool (admin) from "Graphics Queue 0": 52,115 events, frame span 38.5 ms, draws and dispatches
busy 28.2 ms (union of their intervals).

- The terrain, foliage and grass mesh programs run as ExecuteIndirect (3,563 DispatchMesh are small).
  Their groups: about 60–64 registers per thread in the geometry stages and 9–15 in the pixel stage
  (`tpc__average_registers_per_thread_*`; units as PIX reports them), pixel warp launch stalled on
  register allocation 0–10%. **Register allocation does not limit the foliage passes**: the
  "too many registers" reading of the city capture does not hold here.
- The draws that do stall on register allocation (87–95%) are a few full-screen pixel passes, about
  1.7 ms together.
- Per-event warps activity is low (1–5% geometry), so the foliage cost is the work's amount and its
  many small indirect draws, not occupancy.

### VODKA v0.9.0's hand-written replacements against larp-more-better (2026-12-23)

VODKA ships replacements for 110 programs; larp-more-better 1.7.3-pre.1 ships none (`bin\shader-replace`
holds only `MANIFEST.json`). Eight cover programs heavy in the grass frame (final pass `7c649c422f6208e4`,
foliage pixel `43fc2af1f70920f1` / `6539386abadf88c7` / `64ea0f3428db6a24`, lighting compute
`940c2635`, `34fb51b8`, `f0c91b4d`, `2dc364df`). The four pixel ones compile with our build's dxc flags
(8–18 KB, smaller than our translations), but `larp translate` refuses them: they bind the table-slot
lists at raw SRV `t252 space1`, while our translator gives these programs flat-table CBVs in `space3`.
`7c649c42` is left to the native HDR join. Porting means rewriting each against our interface; the
foliage pixel stages are not register-limited in the grass capture, so they are not worth it.
