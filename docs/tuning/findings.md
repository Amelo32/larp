# What each setting costs and brings: findings on the reference PC

Tested on the reference PC: RTX 5080 16 GB, 32 GB RAM, a 3440x1440 screen played through DLDSR at
4587x1920 (1.78x), HDR on, 30 fps base with 3x frame generation (about 90 fps shown). **Look** is what
the player saw; **cost** is the GPU time a real frame took, read from the log with
`LARP_CARD_TIMES=1` (`Play-With-GPU-Times.bat`). One PC and one player's eyes: treat them as a
starting point, not a rule. Newest findings first within each section.

## Output size: DLDSR against the screen's own resolution

| Setup | Render size | Look | Cost |
|---|---|---|---|
| DLDSR 4587x1920, DLSS at 45% | 2064x864 | **Better** than native at 67%: cleaner edges, trees and wires, sharper textures | GPU 24.3 ms a real frame (26 ms in busy scenes) of 33.3 |
| Native 3440x1440, DLSS at 67% | 2305x965 | Softer than DLDSR at 45% | GPU 26.2 ms (29 ms busy) |

- With DLDSR, DLSS rebuilds the picture at the larger size and the driver's DLDSR filter brings it down
  to the screen: that, not the render size, is most of the difference. So keep DLDSR and **lower the
  render percentage** (45% renders fewer pixels than native at 67%).
- What grows with the output size: DLSS upscaling, frame generation (two frames made at 4587x1920 in
  3x), and the game's effects after the upscale (about 2.5 ms). The game's own rendering (lighting,
  shadows, geometry) follows only the render size.

## Upscaler

| Setting | Look | Cost |
|---|---|---|
| DLSS model M (larp's default) | Best at 45% | Upscale 1.64 ms at 45%, 1.91 at 50%, 2.64 at 67% (4587x1920 output) |
| DLSS model K (`LARP_DLSS_PRESET=K`) | Noisier, quickly | Upscale 1.35 ms at 45%: saves 0.3 ms, not seen in the whole frame. **Not worth it** |
| DLSS model L | Not tested | NVIDIA's model for render sizes of about 33% and below; heavier than M |
| Ray Reconstruction on (1.6.3, DLDSR 4587x1920, DLSS 50%) | **Adds nothing** the player sees in play. **Off by default** from 1.6.3-pre.6 (F10 `ray_reconstruction = on` to try it) | About +1.35 ms a frame (measured at 45%, below) |
| Ray Reconstruction on (with the 1.6.1-pre.3 reflection fix) | Earlier verdict: the picture looked clearly better, reflections on the car calm | Upscale 2.99 ms against 1.64 without, both at 45%: **+1.35 ms** |

## Frame generation

| Setting | Look | Cost |
|---|---|---|
| 3x | Smooth 90 fps from 30 | Most of the about 5 ms that runs with the present, at 4587x1920 |
| 2x | Not tested yet | Expected about 2 ms less than 3x (one frame made instead of two); 60 fps shown |
| Frame generation preset B (NVIDIA app override) | Player's choice; not compared yet | larp cannot read it from the log. The override is kept across larp updates (the driver profile matches `larp.exe` at its path); redo it after moving the folder or a clean driver install |
| Moving shadows (`fg_shadow_motion`) | Shadows under moving cars and people no longer drag in generated frames. An earlier version flickered while driving; the current one keeps a pick only where most of its neighbours agree | Small. Needs DLSS upscaling, **not** Ray Reconstruction |
| Moving reflections (`fg_reflection_motion`) | Reflections slide with the street instead of jumping each real frame | Small. Needs **Ray Reconstruction on**; does nothing without it |
| Object separation (`fg_object_separation`) | Aimed at ghosting where wheels meet the road. Tried 10, 40 (Streamline's default), 20 and 5; the player stayed on 20. No clear winner yet | None |
| HUD-less input (automatic, 1.6.1-pre.3) | Speedometer, minimap and prompts kept out of the generated motion | None: the scene layer the game already presents is given as is |

## Reflections

- **Noisy reflections of trees on the car while driving** were mostly larp's: Ray Reconstruction was
  told a reflection stays on the paint of a moving car while it slides across it, and reused the
  wrong history. Fixed in 1.6.1-pre.3; with Ray Reconstruction off the game's own filter is used.
- At **reflection quality low** (the game's value) the game traces reflections at half the render size
  and a quarter of those pixels each frame: thin branches stay grainy. Medium traces more, at a GPU
  cost not measured yet.
- If reflections still look noisy: Ray Reconstruction model **E** (F10, next start) against F.

## Combinations

| Settings | Look | Result |
|---|---|---|
| DLDSR 4587x1920, DLSS 50%, **Ray Reconstruction off**, frame generation 3x, Reflex off, HDR on, reflection quality high, GI medium, ray-traced sun shadows medium, distant-light RT shadows off, imposters high, texture streaming high, texture distance 2, 10 texture upgrades a frame, sharpening 0.2 | **Pretty good for the frame rate** (the player's pick, 1.6.3-pre.5) | 25–30 fps base, 75–90 shown, GPU 87–97% busy; slowest 1% about 18–23 fps in the city |
| **larp-more-better 0.8.1 (fork 1.7.2-pre.2)**, DLDSR 4587x1920, Ray Reconstruction (Beer raw) Performance (render 2288x960), Streamline 3x, FG camera Synced, reflection quality ultra (held for raw reflections), BVH ultra, lighting high, volumetrics high, SSRO 2 samples, water tessellation high, GI high. Then: **volumetrics raymarch unclamped off, volumetrics lighting ultra → high, screen-space sun shadows 3 → 2** (2026-12-22) | **Good**: the player saw no loss | Same spot: 27–28 fps base, GPU 90–96% before; **31.3 fps** (slowest 5 s 29.6), GPU 95% after: about +3 fps for the three together, not measured one by one |
| DLDSR, DLSS 45%, Ray Reconstruction on, reflection quality medium, ray-traced sun shadows medium, moving reflections on, the free texture settings raised | Looks pretty good | **Does not hold 30 fps**: 27–29 fps base, GPU 94–97% busy, 26–28 ms a real frame on the GPU. Next: reflection quality back to the game's value (low), letting Ray Reconstruction clean the fewer rays |

## Where the GPU's time goes (frame generation on)

| Finding | Measured | What follows |
|---|---|---|
| The card is the limit, not the processor | GPU 94–98% busy; the processor waits 0.2 ms a frame for it | Spare processor time cannot take graphics work: every pass reads pictures the card made that frame |
| Frame generation held the next frame | 5.0 ms a frame: the next frame's first lists waited on the card behind frame generation ("not begun, after the present's copy"). On D3D12 Streamline blocks the queue that presents until frame generation is done | Without frame generation (window not in focus) the same scene holds 30 fps at 93%. Fix built: present on a queue of its own (`LARP_SL_PRESENT_QUEUE`, on in the test build) |
| Present on a queue of its own (test build) | Frame generation's hold on the next frame 5.0 → 0.0 ms; the game's thread in Present 3.5 → 0.45 ms; median frame 34.2 → 33.4 ms; slowest 5% 52–65 → 39 ms; GPU 87–94% busy. Average still 28 fps | Kept. The card then idled 3.8 ms a frame while Reflex held the game about 13.5 ms after each present |
| Reflex's sleep off, with the present queue | Card idle 3.3 → 1.3 ms, GPU 96% busy, 28.0 → 28.5 fps. **Input lag the player felt** | Not worth it: the card is full again and the gain is half a frame a second. Leave Reflex on |
| Reflex's sleep off, before the present queue | 28 fps against 29, card idle 2.0 ms against 2.1 | Frame generation's hold hid everything else then |
| The swap chain's Present call | 0.4–0.7 ms on the CPU; no send waited for the graphics queue's lock | Not a limit |
| The game's own async compute | The title sends nothing to its compute queues in play: every pass runs on the graphics queue | Nothing to spread there without changing the game's order of work |
| Copies of the game's CPU-written data | About 2,200 copies, 30 MB a frame on the copy engine; graphics waits behind them 0.7–0.9 ms a frame | Merging neighbouring copies is possible (smaller gain) |
| GPU timing itself (`LARP_CARD_TIMES=1`) | About 0.9 ms a frame | Test launchers only; play without it |
| DLSS model K instead of M | 0.3 ms less upscaling at 45%, noisier | Not worth it |


## Video memory and textures

| Finding | Effect |
|---|---|
| Windows' video memory budget for the game falls from 15.2 GB to about 12.4–13 GB in play | Other programs (browser, overlays, the desktop at DLDSR size) hold about 3 GB of the card |
| larp thinned far textures (blurred) every few minutes on this 16 GB card | Caused by the budget above, not by the game's texture pool (about 3.4 of 6.2 GB) |
| Shared render-target memory (`LARP_ALIAS_SHARE=1`, `scripts\7-Play-Shared-Pool-Test.bat`) | The game's 649 temporary targets in 948 MB instead of 2729 MB; video memory in use 10.5–11 GB instead of about 11.8; far textures thinned once in 30 minutes instead of every few. No visual problem seen |
| With DLDSR at 45%: 10.4 of 13.3 GB in use | About 3 GB free: texture settings (streaming quality, texture distance, hair memory, imposters, people and vehicle textures) use memory, not GPU time. Keep the F9 panel's VRAM under about 12 GB |
| Closing the browser and other programs that use the card | Gives the game back part of those 3 GB |

## Memory (RAM)

- At outputs past 4K the ultrawide support sizes the game's render-target pool before larp does; larp
  used to commit it (about 1.6 GB). From 1.6.1-pre.2 it is reserved only.
- The process commits about 27–28 GB in a long session; RAM in use reached 27 of 31.7 GB with other
  programs open.

## Still to test

One setting at a time from the game's own values, 30 seconds standing and 30 seconds driving at one
spot, cost from the log: reflection quality medium and high, ray-traced sun shadows medium, lighting
high, screen-space samples 4, sun screen-space shadows 3, distant-light ray-traced shadows on, and
frame generation 2x against 3x.

## At the save's spot the card waits on the title, not on larp (2026-12-15)

Same A/B runs as in the translation findings (installed 1.6.3-pre.5 build from `promote-cbv`, bench
settings, 60 fps cap, standing at the save's spot, `LARP_CARD_TIMES=1`). Every 5-second window:

| Measure | Value |
|---|---|
| fps / ms a frame | about 43 / 22.8 |
| card's work a frame | 16.3–16.8 ms; card 76–82% busy |
| "nothing of ours queued" | 5.1 ms a frame: 0.3 ms while larp's submitting thread worked, the rest while the title had not submitted |
| "a submission not yet sent" | 5.15 ms a frame in about 3 stretches, the longest 6.8 ms |
| first draws recorded after a present | about 10 ms; most draws in ms 13–20 |
| larp's `ExecuteCommandLists` handling on the title's thread | 2.05 ms a frame (9 calls) |

So here the frame is set by the title's CPU work: about 5 ms of the card's time a frame is idle, and
shader changes cannot raise fps at this spot (they shorten 16.8 ms of card work that is not the
limit). The card has about 20% to spare: settings that cost card time (render scale, ray-traced
options) are nearly free here and only cost where the card is the limit. The title's own Sleep calls
per frame: Sleep(11) 2.0 calls 22.8 ms, Sleep(14) 1.5 calls 20.8 ms, Sleep(2) 7.5 calls 12.5 ms
(threads added up; which threads are on the frame's critical path is not known yet).

### Record priority and deferred lists at the save's spot (RTX 5080, Ryzen 7 9850X3D 8c/16t, 2026-12-15)

The spot is limited by the title's CPU (section above), so the two existing CPU-side switches were A/B'd against
the default: `LARP_OPT_RECORD_PRIORITY=1` and `LARP_DEFER_LISTS=1`. Installed `bin\larp.exe`,
`LARP_SETTINGS_SET=bench`, 1 warm-up (defer) + 9 runs of 180 s ordered base, prio, defer, defer, prio, base, base,
prio, defer; 5 s windows with the card ≥50% busy.

| run | arm | fps | p99 ms | card ms a frame |
|---|---|---|---|---|
| 2 | default | 40.8 | 27.1 | 18.39 |
| 3 | record priority | 40.0 | 27.5 | 18.37 |
| 4 | deferred lists | 45.4 | 23.5 | 16.65 |
| 5 | deferred lists | 43.9 | 24.3 | 17.24 |
| 6 | record priority | 43.1 | 25.2 | 16.55 |
| 7 | default | 44.7 | 24.4 | 16.98 |
| 8 | default | 45.4 | 24.0 | 16.74 |
| 9 | record priority | 44.0 | 24.8 | 17.20 |
| 10 | deferred lists | 46.2 | 23.6 | 16.52 |

- The first two measured runs after the warm-up are ~4 fps / ~1.5 ms card slower whatever the arm (same in the two
  earlier A/Bs tonight: run 2 was always the slowest). Next time use 2 warm-ups. Leaving runs 2–3 out:
  default 44.7 / 45.4 fps (p99 24.4 / 24.0), deferred lists 45.4 / 43.9 / 46.2 (p99 23.5 / 24.3 / 23.6),
  record priority 43.1 / 44.0 (p99 25.2 / 24.8).
- **Deferred lists:** at most +0.5 fps and −0.5 ms p99, inside the run-to-run spread. Not a clear win here, but no
  loss either; worth a longer run (more cores idle on a 9850X3D than the doc's 3700X case). Note with it on, the
  card's phases are numbered differently in the log (`phase 15: scene`, no `phase 1: lighting`) and the per-program
  card times mostly read 0, so per-program comparisons against it are not meaningful.
- **Record priority:** no gain on this 8-core X3D (−1 fps, +0.8 ms p99, inside noise). The doc's −3.6 ms was a
  Ryzen 7 3700X; this CPU has the headroom already.
- Neither is worth turning on by default for this machine from this data.

## Grass and trees cost (larp-more-better 1.7.3-pre.1, 2026-12-22)

DLDSR 4587x1920, Ray Reconstruction (raw) Performance, Streamline 3x, 30 fps cap; see-through shadows,
grass shadows and tessellation already lowered to medium. Standing in a grass and tree area,
`LARP_CARD_TIMES=1`, 5 s windows: **26–28 fps, 36 ms a frame**, graphics queue 27.4–30.7 ms a frame;
`nvidia-smi` 94% busy (77–99), 240 W; no game thread above 31% of a core (the card is the limit).
Lowering the three shadow/tessellation settings and RR Balanced → Performance did not move fps.

| What ran | ms a frame |
|---|---|
| Grass: mesh df4b2c7798c14c90 + pixel d9fcb8a4425fc59b | **3.52** (0.75 in the city) |
| Grass: mesh a6a6702e5c2a8ba9 + pixel 43fc2af1f70920f1 | 1.41 (0.55 in the city) |
| Trees: mesh 89a622617919c92a + pixel 6539386abadf88c7 / mesh adc5c689b0552cc2 + pixel 64ea0f3428db6a24 | 1.00 / 0.48 |
| mesh c89489afd89ee7f0 + pixel 59b1ba494f18c894 | 0.64 |
| DLSS Ray Reconstruction (output size) | 4.40 |
| Card between lists (idle) | 8.42: title had not sent the next submission 3.92; sent and not begun 3.71; behind the present's copy (frame generation) 2.18 |

Foliage draws are about 7 ms a frame. The shadow and render-scale settings tried do not touch the
grass mesh programs; next: `grass_lod` (grass detail distance) below the game's value.

### Where the grass gaps come from (2026-12-22, same spot and settings)

- **Reflex sleep off** (`LARP_REFLEX_SLEEP=0`): 26.8–28.1 fps (no change); card idle between lists
  8.4 → 5.2–6.4 ms. The title's submit thread then blocked 28.6 ms in the present and 5.4 ms in
  ExecuteCommandLists instead of in Reflex's sleep. Not worth the input lag.
- **Settle tallies** (test build, info-level relay lines with `LARP_CARD_TIMES`, Reflex on): 10
  submissions a frame sent ahead, **0 settles, 0.0 ms waiting for the card**; ExecuteCommandLists
  1.6 ms a frame inside the layer. larp's submission path does not hold the card back.
- With Reflex on the title records nothing for 25 ms after a present, then all draws in ms 25–38 and
  its submissions in ms 33–37; the card runs dry between them ("not yet sent" 3.3 ms, "sent and not
  begun" just in time 3.4 ms).
- The graphics queue's "idle" also covers time the card spends on the present queue: DLSS frame
  generation (3x, 4587x1920) runs there and is not in the graphics queue's times (2.4 ms after the
  present's copy). Earlier: without frame generation the same kind of scene held 30 fps.
- Next, settings not code: frame generation 2x against 3x, and output at the monitor's 3440x1440
  against DLDSR 4587x1920 (Ray Reconstruction 4.3 ms, frame generation, the final pass and NIS all run
  at output size).
