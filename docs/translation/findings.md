# Shader translation: findings on the reference PC

Working notes for making larp's translated shaders use an RTX 5080 better. Reference PC: RTX 5080 16 GB,
8-core X3D (single CCD), DLDSR 4587x1920, DLSS 46%, Ray Reconstruction on. Newest findings first in each
section. Rules for changing the translator: `docs/agents/shaders.md` (exact results, `SWITCHES`,
`sources()`, A/B timing, wave32 and wave64).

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
