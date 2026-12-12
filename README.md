# LarpCity fork: tuned for high-end PCs

**LarpCity (latest `main`, past v1.3.1) with the rickster fork's DLSS Ray Reconstruction and zeldapkmn's ray-traced sun shadow fixes.** Settings optimized for **NVIDIA RTX 40 / 50 series or higher with at least 12 GB of VRAM**, focused on image clarity for a cleaner DLSS experience.

> [!IMPORTANT]
> **Two settings must be forced in the NVIDIA App, on `larp.exe`.** Open the NVIDIA App > **Graphics** > **Program settings** > **Add** > pick `Larp\bin\larp.exe`, then set:
> 1. **DLSS Override - Model Presets** > **Custom** > **Frame Generation: Preset B** (leave Super Resolution and Ray Reconstruction on "Use 3D app setting"). larp cannot pick the frame generation preset itself; it has to be forced here.
> 2. **Vertical Sync: On** (not Fast). Frame generation goes through **NVIDIA Streamline**, and without V-Sync its generated frames tear (lines across the picture that look out of sync).
>
> **NVIDIA's files are not included and must be downloaded.** The easy way: **LarpLauncher.exe > Setup > Download** (or `scripts\0-Setup-Required-Files.bat`) once. It downloads them from NVIDIA's official GitHub, checks their signatures and puts each file in the right folder. Without them there is no DLSS, no Ray Reconstruction and no frame generation. To place them by hand, put them here, inside the `Larp` folder:
>
> | Folder | Files | From |
> |---|---|---|
> | `Larp\bin\dlss\` | `nvngx_dlss.dll` (DLSS), `nvngx_dlssd.dll` (Ray Reconstruction), `nvngx_dlssg.dll` (Frame Generation) | [NVIDIA DLSS](https://github.com/NVIDIA/DLSS/releases), folder `lib\Windows_x86_64\rel\` |
> | `Larp\bin\streamline\` | `sl.interposer.dll`, `sl.common.dll`, `sl.dlss_g.dll`, `sl.reflex.dll`, `sl.pcl.dll` | [NVIDIA Streamline](https://github.com/NVIDIA-RTX/Streamline/releases) zip, folder `bin\x64\` |
> | `Larp\bin\D3D12\` | `D3D12Core.dll`, `d3d12SDKLayers.dll` | [DirectX 12 Agility SDK](https://www.nuget.org/packages/Microsoft.Direct3D.D3D12) package, folder `build\native\bin\x64\` |
>
> The rest of the NVIDIA settings are in [the setup below](#this-fork-tuned-for-high-end-pcs-branch-local-131).

<p><img src="docs/screenshots/00-nvidia-app-larp-exe.webp" width="900" alt="NVIDIA App, Program settings for larp.exe: DLSS Override - Model Presets Custom with Frame Generation preset B, Vertical Sync On"></p>

**Download:** [latest release](https://github.com/Amelo32/larp/releases/latest). Extract the FULL zip and start **`LarpLauncher.exe`**: it is the only thing to launch.

## LarpLauncher.exe

| Tab | What it does |
|---|---|
| **Play** | Starts the game with the fork's settings, for a gamepad (Xbox or PlayStation buttons) or keyboard and mouse, Series X or S profile. While the game runs it shows the performance panel and can stay on top |
| **Setup** | Checks everything and fixes it with one click: the game folder, NVIDIA DLSS, Streamline and the DirectX 12 Agility SDK (downloaded from NVIDIA's GitHub and nuget.org, signatures checked), and the NVIDIA shader heap (one Administrator prompt). The NVIDIA App step (frame generation preset B, V-Sync On) is shown as a reminder: it cannot be set from outside |
| **Graphics** | Settings tuned to your card, video memory, processor, RAM and screen, for a steady 30 fps with the clearest picture. It starts from a measured point (an RTX 5080 at 3440x1440 in the city: 67% render size reached 89% GPU busy with drops) and aims conservatively for about 78% GPU busy in the city, which is 61% on that PC, scales the render size by your card's speed and screen, and moves ray-traced shadows, reflections and lighting with the room left. Textures follow your video memory. Each row shows now, tuned and why, and you tick what to apply (your own changes stay unticked). After each session it adjusts the render size by itself, one step at a time, from your city GPU load (the tuned value follows; you can turn this off) |
| **Performance** | The performance advisor: live fps, worst 5%, GPU busy, video memory, longest frame and fps on screen, a 5-minute graph, and which setting to raise or lower for the scene you are in. It only reads the log: no effect on the game |
| **Updates** | **Off by default**, with a warning when you turn it on. Once a day it looks at this fork's latest release. **Install** works only if the release's `SHA256SUMS.txt` is signed with the fork's Ed25519 key (built into the launcher) and the download matches it. Your settings, saves, cache and game folder are never touched, and the replaced files are kept in `backups\` |

The launcher runs at below-normal priority and repaints every 2 s at most (about 0.2% of one CPU core). It starts the game at normal priority. The old batch launchers are in `scripts\` and still work from there.

## The tuned settings (F10 menu)

`Play-TUNED-SeriesX-Gamepad-Xbox.bat` starts with exactly these values (`docs/launchers/profile/settings.ini`). This is every setting it changes from the default. Anything not listed stays at **default**. To set them by hand in another launcher, press **F10** in game.

**Picture and frames**

| F10 setting | Tuned | Default | Why |
|---|---|---|---|
| Upscaler | **DLSS** | DLSS where ready | Needed for Ray Reconstruction and frame generation |
| Upscaler mode | **61%** | 50% | Render size is the biggest clarity gain with Ray Reconstruction. The only setting to adjust for your card (see below) |
| Ray Reconstruction | **on** | off | Cleaner ray-traced reflections and shadows. Needs `nvngx_dlssd.dll` |
| Ray Reconstruction model | **F** | F | NVIDIA's default model |
| Upscaler sharpening | **0.4** | off | Some crispness back after upscaling. Lower it (0.2 to 0.3) if you see halos on edges |
| HDR10 output | **on** | off | Only with Windows HDR on. Set it off on an SDR screen |
| Film grain | **off** | on | Grain fights the denoiser and the upscaler |
| Vignette | **off** | on | Clean picture edges |
| Frame generation | **3x** | off | 30 game fps shown as 90. RTX 40 cards: **2x** |
| Frame generator | **DLSS** | DLSS where it can | Through Streamline (set by the launcher) |
| NVIDIA Reflex | **on** | on | Lower input lag with frame generation |
| Motion blur | **off** | on | Blur smears frame generation and upscaling |
| Sync interval | **1** | 2 | The frame-rate cap paces the frames, not the refresh |
| Frame-rate cap | **30** | 30 | Keep 30. The game clock follows the cap, and 30 leaves room for steady frames |

**Quality, shadows and textures** (the game's own settings)

| F10 setting | Tuned | Default | Why |
|---|---|---|---|
| Lighting quality | **high** | medium | Richer lighting |
| Reflection quality | **high** | low | Sharper reflections on glass and wet roads |
| Ray-traced sun shadows | **medium** | low | Ray-traced sun shadows; medium leaves room for 61% render size. Use **high** if your card is under 80% busy in the city |
| Sun screen-space shadows | **1** | 0 | A little contact shadow; higher adds cost but no visible gain over the ray-traced shadows |
| Screen-space samples | **4** | 2 | Less noisy screen-space reflections and occlusion |
| Texture distance, all | **4** | 1 | Sharp textures much farther away (video memory, not GPU time) |
| Texture upgrades a frame | **40** | 5 | Sharp textures load in faster |
| Texture streaming quality | **high** | medium | Sharper streamed textures |
| Water reflection height | **512** | 256 | Sharper water reflections |
| Weapon texture limit | **ultra** | medium | Sharper guns up close (memory only) |
| Hair memory budget | **ultra** | high | More detailed hair at a distance (memory only) |
| Imposter quality | **high** | medium | Sharper flat stand-ins for far buildings and trees (memory only) |

**Leave at default:** Temporal anti-aliasing (DLSS replaces it; 0 gains nothing) and Sharpening strength (adv.) (the game never reads it).

**16 GB cards** can also set Texture streaming quality **ultra** and Texture distance, high mat. **0.5**. Both use memory only.

**Set by the launcher** (not in F10):

| Variable | Value | What it does |
|---|---|---|
| `LARP_FG_BACKEND` | `streamline` | Frame generation through NVIDIA Streamline (paced by the driver) |
| `LARP_DEPTH_OF_FIELD` | `0` | Depth of field off (it blurs under DLSS) |
| `LARP_HEAT_HAZE` | `0` | Heat haze off (from VODKA): the shimmer the game lays over hot air and the distance, which the upscaler and frame generation smear into blur. The game's own no-haze path is used |
| `LARP_MIP_BIAS` | `auto-soft` | Sharper textures at the render size (NVIDIA App: allow negative LOD bias) |
| `LARP_QUAD_PREWARM` | `1` | Prepares the fade-in pipelines in advance (fewer pop-in hitches) |
| `LARP_EVEN_PACING` | `1` | Frames start evenly spaced, so a late frame is not followed by a rushed one (less frame generation judder) |
| `LARP_PRELOAD_THREADS` | `high` | More threads compile pipelines before the menu |
| `LARP_TRIGGER_LIFT` | `0.15` | Light trigger presses register in vehicles |
| `LARP_DISPLAY_MODE` | `borderless` | Borderless window |

When the fork's profile changes, the tuned launcher replaces `settings-tuned.ini` once and keeps your previous file as `settings-tuned.ini.before-<date>`.

**Performance advisor:** `8-Perf-Advisor.bat` opens a small window beside the game. It shows fps, GPU load, video memory and stutter, and says which of these settings to raise or lower for the scene you are in. It only reads the log and does not slow the game; it needs Python 3. See [tools/perf-advisor](tools/perf-advisor/README.md).

---

# LarpCity (`larp`)

[![CI](https://github.com/larpcity/larp/actions/workflows/ci.yml/badge.svg)](https://github.com/larpcity/larp/actions/workflows/ci.yml)
[![Latest Release](https://img.shields.io/github/v/release/larpcity/larp?label=latest%20stable)](https://github.com/larpcity/larp/releases/latest)
[![License: GPL-3.0-or-later](https://img.shields.io/badge/license-GPL--3.0--or--later-blue.svg)](LICENSE)

**LarpCity** is a modified version of VIctory, a
compatibility layer that runs an Xbox Series title natively on Windows from
files the user supplies. LarpCity is its own project: it is not CNF's original `larp` ("CNF-Larp", the base it started from, see [Credits](#credits-contributors--license)) and not one of the other forks (`larp-amd`, `VIda-LARP`, `larp-amd-linux`, Darner, ...). A current LarpCity build shows `LarpCity vX.Y.Z` after the game's title in the window's title bar (LarpCity releases before v1.2.4 showed `larp NN fps` with no version; a build you compile yourself shows `LarpCity dev`) and writes a `LarpCity ... larp build vX.Y.Z` line to its log at start. The program and its files keep their names: `larp.exe`, the `Larp\` folder, `settings.ini` and every `LARP_*` variable.

**This repository contains no game files, code or assets.** You need your own
copy of the game. It is not affiliated with or endorsed by the game's
developer or publisher.

> **Required NVIDIA files (not included).** This build's DLSS upscaling, Ray Reconstruction and Streamline frame generation need NVIDIA's own DLLs, which larp cannot ship (their licences do not allow it). Get them from NVIDIA and put them here:
>
> | Folder | Files | What needs them | Where to get them |
> |---|---|---|---|
> | `Larp\bin\dlss\` | `nvngx_dlss.dll` | DLSS Super Resolution (upscaling) | [NVIDIA DLSS SDK releases](https://github.com/NVIDIA/DLSS/releases) (`lib\Windows_x86_64\rel\`) |
> | `Larp\bin\dlss\` | `nvngx_dlssd.dll` | DLSS **Ray Reconstruction** (without it, RR stays off and DLSS SR is used) | same |
> | `Larp\bin\dlss\` | `nvngx_dlssg.dll` | DLSS Frame Generation | same |
> | `Larp\bin\streamline\` | `sl.interposer.dll`, `sl.common.dll`, `sl.dlss_g.dll`, `sl.reflex.dll`, `sl.pcl.dll` | Streamline frame generation and Reflex (`LARP_FG_BACKEND=streamline`) | [NVIDIA Streamline 2.14+ releases](https://github.com/NVIDIA-RTX/Streamline/releases) (`bin\x64\`) |
>
> The launchers point larp at these folders (`LARP_DLSS_PATH=bin\dlss`); see [Frame Generation](docs/frame-generation.md) for the Streamline setup.

> **Questions, Saves & Setup Help:** Use **[GitHub Discussions (Q&A)](https://github.com/larpcity/larp/discussions)** or join **[Fluxer](https://fluxer.gg/AIsq2bg7)** (keep **GitHub Issues** for bug reports with `zip-logs`).
>
> **Want to Help Review or Contribute?** Read **[CONTRIBUTING.md](CONTRIBUTING.md)** and check the **[Maintainer & Triage Call (#909)](https://github.com/larpcity/larp/discussions/909)**.
>
> **Radicle P2P Mirror (backup if GitHub is unavailable):** **`rad:z2nvNqdyYH5xcH1zYiBKDdUS7C2cn`** — browse on **[app.radicle.xyz](https://app.radicle.xyz/nodes/iris.radicle.xyz/rad:z2nvNqdyYH5xcH1zYiBKDdUS7C2cn)** or clone directly via `rad clone rad:z2nvNqdyYH5xcH1zYiBKDdUS7C2cn` / `git clone https://iris.radicle.xyz/z2nvNqdyYH5xcH1zYiBKDdUS7C2cn.git`.


## This fork: tuned for high-end PCs (branch `local-131`)

**Made for higher-end setups** (tuned on an RTX 5080 16 GB, 3440x1440, Series X profile). It is LarpCity's latest `main` (past v1.3.1) plus extra fixes, and its in-game settings are tuned for **DLSS with as few artifacts as possible**: DLSS Ray Reconstruction, Streamline frame generation, no depth of field, motion blur, film grain or vignette. Weaker cards should use the LarpCity defaults launcher, or LarpCity itself.

### Setup, in order

1. **Build `larp.exe`** (see [Building from Source](#building-from-source)) and make the usual `Larp\` folder: `larp.exe` and `SDL3.dll` in `Larp\bin\`.
2. Build `LarpLauncher.exe` too (`cargo build --release -p larp-launcher`) and put it in `Larp\`. Copy the `.bat` and `.ps1` files of [`docs/launchers/`](docs/launchers/) into `Larp\scripts\` and the `profile` folder into `Larp\`. From here on, the launcher's Setup tab does steps 3 to 5 for you.
3. **`0-Setup-Required-Files.bat`**: downloads the files larp cannot ship, from the official sources only, checks their signatures and puts them in `bin\` (about 410 MB):
   - NVIDIA **DLSS 310.9.16** (`nvngx_dlss.dll`, `nvngx_dlssd.dll` for Ray Reconstruction, `nvngx_dlssg.dll`) from github.com/NVIDIA/DLSS;
   - NVIDIA **Streamline 2.14.16** (`sl.interposer`, `sl.common`, `sl.dlss_g`, `sl.reflex`, `sl.pcl`) from github.com/NVIDIA-RTX/Streamline. **Streamline is required**: this build's frame generation is paced by Streamline (larp's own pacer is uneven on a busy card);
   - Microsoft **DirectX 12 Agility SDK 1.621.0** (`D3D12Core.dll`, `d3d12SDKLayers.dll`) from nuget.org, so buffer views past 4 GB cannot remove the device. LarpCity tests against 1.620.2: if 1.621.0 gives you new crashes, delete `bin\D3D12` and run the script with `-AgilityVersion 1.620.2`.
4. **`1-Select-Game-Folder.bat`**: pick the folder with `game_scarlett_master.exe`.
5. **`2-Fix-NVIDIA-ShaderHeap-RunAsAdmin.bat`**, once, as Administrator: sets NVIDIA's shader heap to 2048 MiB (prevents Device Lost crashes).
6. **NVIDIA App** > Graphics > Program settings > add `Larp\bin\larp.exe`, and set (**V-Sync On is required**):

| NVIDIA App setting | Value | Why |
|---|---|---|
| **DLSS Override - Model Presets** | **Custom: Frame Generation Preset B** (Super Resolution and Ray Reconstruction: Use 3D app setting) | Required. larp cannot choose the frame generation preset; the driver forces it |
| **Vertical Sync** | **On** (not Fast) | Required. Streamline's generated frames tear without it |
| **Max Frame Rate** | **Off** | The in-game frame-rate cap of 30 holds it. If the game ever runs fast (frames above the cap), set 90 here (30 x 3x; 60 with 2x) |
| **Low Latency Mode** | **Off** | NVIDIA Reflex is on in the game (F10 > Frames) and replaces it |
| **Monitor Technology** | **G-SYNC Compatible** (or G-SYNC) | Smooth when a scene dips below 30 |
| **Power Management Mode** | **Prefer maximum performance** | Steady clocks |
| **Texture Filtering - Negative LOD Bias** | **Allow** | Needed for the sharper textures (`LARP_MIP_BIAS=auto-soft`) |
| **Texture Filtering - Quality** | **Quality** (or High quality) | |
| **Anisotropic Filtering** | **Application-controlled** | The driver override does not apply to DirectX 12 |
| **Image Scaling, RTX HDR, RTX Dynamic Vibrance** | **Off** | No second processing layer on top of DLSS |

7. **HDR:** the tuned profile has **HDR10 output on**. Turn HDR on in Windows, or set **HDR10 output** off in F10 if your screen has no HDR.

### Two launchers

| Launcher | Settings |
|---|---|
| **`Play-TUNED-SeriesX-Gamepad-Xbox.bat`** | Exactly the settings this fork was tuned with: on its first start it copies `profile\settings.ini` (every value is in [the table above](#the-tuned-settings-f10-menu)) to `data\<title>\settings-tuned.ini`. Also sets Streamline, depth of field and heat haze off, sharper textures, even frame pacing, light trigger presses in vehicles. |
| **`Play-LARPCITY-DEFAULTS-SeriesX-Gamepad-Xbox.bat`** | LarpCity's own defaults, kept in `data\<title>\settings-larpcity.ini`; only Streamline pacing is set. |

Both use the same saves. Delete `settings-tuned.ini` to start from the profile again.

### The only setting to change: the upscaler percentage

In the tuned launcher, **keep the frame rate locked at 30** (frame-rate cap 30 in F10) and **change only Upscaler mode** (F10 > Picture; left/right picks, Enter / A applies). Press **F9** for the overlay and find the percentage where the **graphics card is about 90% busy** in normal play. That 10% headroom keeps busy streets, bars and forests (the most complex scenes) at a steady 30. Above 95%, lower the percentage; well under 85%, raise it. Avoid changing it many times in one session (the game can crash on a rebuild).

### What else is in it

- **Ray Reconstruction** with the guides of the bandaid / larp-rr fork (rickestrickster; DropItLikeItsHot's work): G-buffer decode, GPU camera, reflection hit distance and motion, colour before transparency; the game's own reflection denoisers stay on. `LARP_RR_IMPL=ours` switches back to LarpCity's.
- LarpCity `main` past v1.3.1: faster ray-traced shaders, the RTX 50 sun shadow pass, geometry kept in video memory on 14 GB+ cards, shader translator speedups, the Streamline black bars fix.
- **Ray-traced sun shadows (zeldapkmn/larp-RT):** leaves cast leaf-shaped shadows instead of solid blocks, and road markings and tire marks no longer shadow the road under them. Applies above the game's own (low) setting.
- **Heat haze off** (`LARP_HEAT_HAZE=0`, ported from VODKA v0.5.5): sharper distance in hot weather.
- **Even frame pacing** (`LARP_EVEN_PACING=1`) and the **performance advisor** (`8-Perf-Advisor.bat`).
- Picture fixes: depth of field off, native/DLAA smearing fix (#1663), reflection squares fix (#4059), shadow and grass fixes (#4426, #3854), GI-ultra reflections (#5225), faster RT shadow passes (#3765), merged LarpCity fixes.
- Upscaler as a percentage, applied only on Enter / A; the new F10 menu by default; clearer F10 help; yoke and throttle quadrant flight (`flight.example.ini` > `Larp\flight.ini`).
- Found while tuning: in busy streets the number of objects, not the upscaler, limits the card; the game runs fast whenever real frames exceed the frame-rate cap; with the card near 100% busy, frame generation feels slower than its counter.

---

## Documentation Hub

| Guide | What It Covers |
|---|---|
| **[Releases — Which One Do I Download?](docs/releases.md)** | Stable vs AMD channels, FULL vs UPDATE zips, updating without recompiling shaders, verifying SHA-256 |
| **[Setup, Quick Start & Save Migration](docs/setup-and-quickstart.md)** | Required `Larp\` folder structure, `nv-profile`, VRAM presets (`series-s` vs `series-x`), laptop iGPU fix, save transfers, AmericasLauncher, larp Launcher, [MFG Unlocker + Streamline](docs/setup-and-quickstart.md#6-mfg-unlocker-and-streamline-dlss-frame-generation) |
| **[Troubleshooting, Exit Codes & Crash Offsets](docs/troubleshooting-and-crashes.md)** | Instant fixes for `-2005270523`, `-1073741819` (AMD), `-1073740791` (`WaterTarget`), `-2147483645` (`+0x3e42541`, `+0x247af2d`, etc.) |
| **[Controls, Mouse & Keyboard, DualSense & Mods](docs/controls-and-input.md)** | Raw Input mouse capture, default PC action-game keys, custom [`controls.example.ini`](docs/controls.example.ini), native DualSense USB/BT, `mods\` loader |
| **[Community FAQ (Q&A)](docs/faq.md)** | Why RAM/FPS is better (UMA), Ray Tracing & resolution defaults, 5–10 min 8 GB crash fix, Profile Inspector `victory.exe` mistake, building from source |
| **[Frame Generation](docs/frame-generation.md)** | Which generator works on which card, and the OptiScaler + MFG Unlocker setup for RTX 20/30 (2x–6x; method by maraciuca and ProcyonVan) |
| **[CLI & Environment Variables Reference](docs/environment-variables.md)** | Every `larp.exe` command and `LARP_*` environment switch |

---

## <a name="original-stock-source-vs-enhanced-fork"></a>Original Stock Source (CNF) vs. LarpCity

Both the **untouched original `larp` release (`1c2a608`)** and **LarpCity** (our enhanced build, the one this README describes) are preserved in this repository:

| Version | Branch / Release | Direct Source ZIP |
|---|---|---|
| **LarpCity (Recommended)** | [`main`](https://github.com/larpcity/larp/tree/main) / [**Latest Release**](https://github.com/larpcity/larp/releases/latest) | [Download LarpCity Source (.zip)](https://github.com/larpcity/larp/archive/refs/heads/main.zip) |
| **Original Stock `larp` by CNF (`1c2a608`)** | [`stock-original`](https://github.com/larpcity/larp/tree/stock-original) branch / `v1c2a608-stock-original` git tag (archive — not on the Releases page) | [Download Stock Source (.zip)](https://github.com/larpcity/larp/archive/refs/tags/v1c2a608-stock-original.zip) |

---

## 5-Step Quick Start

> **Easiest:** Download the **FULL** zip for your platform: **Windows NVIDIA** users should start with the [**latest Stable release**](https://github.com/larpcity/larp/releases/latest); **Windows AMD Radeon** and **Linux/Proton** users should check the [**Releases page**](https://github.com/larpcity/larp/releases) for their platform's latest build, including pre-releases. See [release channels](docs/releases.md#channels) before choosing a package. The FULL zip is the complete ready-to-run `Larp\` folder (`configure.cmd`, `series-s.cmd`, `series-x.cmd`, `bin\larp.exe`, `bin\dlss\`, `bin\fsr\`, `bin\D3D12\`, `bin\shader-replace\`). This is LarpCity's complete package: no CNF base package or files from another fork are needed. Extract it, run `configure.cmd` once (point it at your own game folder), then `series-x.cmd` / `series-s.cmd`. The smaller **UPDATE** zip is only for people who already have a working `Larp\` folder; use the UPDATE package for the same platform and follow that release's update instructions and shader/pipeline cache notes.

1. **Extract the FULL release zip** (or, if updating, extract the UPDATE zip over your existing `Larp\` folder).
2. **Run `configure.cmd`** and select your unpacked game folder (containing `game_scarlett_master.exe` and `.rpf` files).
3. **NVIDIA GPUs — Set Shader Heap once.** In File Explorer, Shift-right-click the extracted folder containing `configure.cmd` and select **Copy as path**. Open **Windows PowerShell as Administrator**, type `cd -LiteralPath ` (including the space), paste the quoted folder path, and press Enter. From that folder run:
   ```powershell
   .\bin\larp.exe nv-profile --mb 2048
   ```
   Use `--mb 1024` for 8–10 GB VRAM cards. Run `.\bin\larp.exe nv-profile` from the same folder to check the setting.
4. **Laptops / CPUs with Integrated Graphics:** Go to **Windows Settings > System > Display > Graphics**, add `Larp\bin\larp.exe`, and set it to **High Performance** (your dedicated GPU).
5. **Launch via `series-s.cmd`** (recommended for 8–12 GB VRAM) or **`series-x.cmd`** (16 GB+ VRAM). **Wait for the shader compilation counter at the top of the window to reach 100%** — keyboard, mouse, and controller input are intentionally held until compilation finishes!

---

## Fast Self-Diagnosis (Most Common Issues)

*(Full details and register/offset tables in **[docs/troubleshooting-and-crashes.md](docs/troubleshooting-and-crashes.md)**.)*

| Symptom / Error | Cause & Fix |
|---|---|
| **`exit -2005270523`** (`0x887A0005` after loading screen) | **GPU Device Removed.** On NVIDIA, run `& "C:\path\to\Larp\bin\larp.exe" nv-profile --mb 2048` (or `1024`) from **Admin PowerShell**. On 8 GB cards, use `series-s.cmd` and leave `stream_budget` unset in `options.ini` and, if you use F10's new look (Menu style = new), Memory → Memory budgets → Streaming budget = default (automatic — see the [setup guide](docs/setup-and-quickstart.md)'s table; a manual value replaces the automatic one and can never raise the title's budget; not yet measured on 8 GB hardware); on 10 GB cards `stream_budget = 2500` remains the manual starting point; on 12 GB cards use the 12 GB row in the [setup guide](docs/setup-and-quickstart.md) (`3000` when using Series X). |
| **`exit -1073741819`** (`0xC0000005` on **AMD RX 9060 XT / 9070 / 9070 XT**) | If the fault is in **`amdxc64.dll`** during shader compilation, update to the newest **Windows AMD** package from the **AMD Radeon [Test]** pre-release and clear `Larp\cache` before relaunching. See [release channels](docs/releases.md#channels). |
| **`exit -1073740791`** (`WaterTarget: no host copy`) | **Wrong GPU or out of VRAM.** Force `Larp\bin\larp.exe` to **High Performance** in Windows Graphics Settings (fixes laptops/iGPUs), launch `series-s.cmd`, and on 8 GB cards leave `stream_budget` unset in `options.ini` and, if you use F10's new look (Menu style = new), Memory → Memory budgets → Streaming budget = default (automatic — see the [setup guide](docs/setup-and-quickstart.md)'s table; a manual value replaces the automatic one and can never raise the title's budget — on cards under 8 GiB a manual lower value may still be needed, below the automatic value for that card). |
| **`exit -2147483645`** (`+0x3e42541` in `crashes.log` after title screen) | **Missing texture DB file.** Verify `<game_dir>\data\ttdb\graphics\ttdb_graphics.ttpf` (`34,411,776` bytes) exists — incomplete game dumps sometimes omit the `graphics\` subfolder. |
| **`exit -2147483645`** (`+0x247af2d` at `System Init`, Frame 0) | **Custom output resolution assert.** **Fixed in [v4+](https://github.com/larpcity/larp/releases/latest)** (`2560x1440`, `1920x1080`, `1664x936`, `1280x720` now launch cleanly via legacy UI layout + 2 MiB-aligned UI pool sizing). On older builds, delete `resolution = ...` from `settings.ini`. |
| **`Error: no replacement shaders: none of these folders exists`** | You ran `larp.exe` outside the full Larp package. Place `larp.exe` inside **`Larp\bin\`** next to `shader-replace\`, `dlss\`, and `fsr\`, and launch via `series-s.cmd` / `series-x.cmd`. |
| **Keyboard / Mouse / Controller doesn't respond at startup** | Wait for the pipeline compilation bar at the top of the screen to finish! For DualSense/controllers, also **close Steam and DS4Windows** so they don't hijack the controller. |
| **Where is `controls.ini`? / How to transfer Darner saves?** | `controls.ini` is optional — copy [`docs/controls.example.ini`](docs/controls.example.ini) to `Larp\controls.ini` to customize keys. For saves, copy **both** `saves\` and `storage\` into `Larp\data\7952987A\` ([guide](docs/setup-and-quickstart.md#4-migrating-game-saves-darner--victory--foxhound--larp)). |
| **Missing voice audio on phone calls** | **Fixed in [`v2026.12.05-enhanced-v5`](https://github.com/larpcity/larp/releases/latest) and later releases** — ported `DECODE_CONVERT_OPUS` + `CONVERT_PCM` sample-rate conversion (`xapu.dll`) and XMA2 overlap carry/resume (`acphal.dll`). Update `Larp\bin\larp.exe` to the latest release. |

---

## Reporting Bugs (`larp zip-logs`)

If you hit an issue not covered above, generate a log archive. Before sharing, check file names and contents for personal information. The tool masks common Windows and Linux profile paths in text.

```powershell
& "C:\path\to\Larp\bin\larp.exe" zip-logs
```

Attach the generated `Larp\logs\larp-logs-*.zip` along with your GPU, driver version, CPU, RAM, and launcher (`series-s` / `series-x`) in **[GitHub Issues](https://github.com/larpcity/larp/issues)** or our **[Fluxer Community Channel](https://fluxer.gg/AIsq2bg7)**.

For security issues, do **not** open a public issue with exploit details; see **[SECURITY.md](SECURITY.md)** for the private reporting path and download verification.

---

## What's Added in LarpCity

For current changes and shader/pipeline cache impact, read the [release notes](https://github.com/larpcity/larp/releases) for your platform. See the [release guide](docs/releases.md) for channel selection and update instructions.

### Core Built-in Features
- **11-Language UI Localisation (`--lang` / `LARP_LANGUAGE` / `F10` Language Menu):** English, Deutsch, Français, Español, Italiano, Polski, Português (Brasil), Русский, Türkçe, 简体中文, and 繁體中文.
- **Full Mouse & Keyboard + Live `F10 → Controls` Editor (`LARP_CONTROLS=auto|mnk|pad`):** Raw Input mouse look, direct 1:1 camera, world-map mouse, full mouse-button bindings, keyboard driving toggle, and custom `controls.ini`.
- **Native DualSense / DualSense Edge / DualShock 4 HID** (USB & Bluetooth) with rumble, lightbar (`LARP_DS_LIGHTBAR`), adaptive triggers (`LARP_DS_TRIGGERS=1`), and PlayStation / PC keycap prompts (`LARP_PROMPTS=auto|playstation|keys|xbox`).
- **Upscalers & Frame Gen:** DLSS, FSR, DittoSR, MVFG, NVIDIA Streamline FG (`LARP_FG_BACKEND=streamline`, or picked automatically when `LARP_MFG_UNLOCKER=1` and the Streamline files are present), Reflex, HDR10 (`LARP_HDR=1`), live Exposure slider, and `LARP_MFG_UNLOCKER=1`. The multiplier is chosen in the MFG Unlocker menu (Backspace by default), not only in `F10`. Setup: [docs/setup-and-quickstart.md](docs/setup-and-quickstart.md#6-mfg-unlocker-and-streamline-dlss-frame-generation).
- **Built-in Tools:** `larp nv-profile` (auto NVIDIA shader heap without Profile Inspector), `larp zip-logs` (sanitized log packager), startup hardware/driver advisor, `mods\` DLL/ASI loader, and `LARP_TRAINER=1`.

---

### Quick-Reference Controls & Hotkeys

| Key | Action |
|---|---|
| `F10` | Open in-game Settings, Language & live Controls editor |
| `F7` | Toggle First-Person camera view |
| `Backspace` | Open MFG Unlocker multiplier menu (when `LARP_MFG_UNLOCKER=1`) |

### Common Issues & Quick Fixes

- **Game fails to launch (`MSVCP140.dll` / `VCRUNTIME140.dll` missing):** Install the [Visual C++ 2015–2022 x64 Redistributable](https://aka.ms/vs/17/release/vc_redist.x64.exe).
- **Black 3D screen on NVIDIA (`series-s`):** Ensure the `dlss\` folder is present next to `larp.exe` (or set `LARP_UPSCALER=dlss` with `LARP_DLSS_PATH`).
- **Slow cold shader compilation / stutter:** Add a Windows Defender exclusion for your pipeline cache directory (`LARP_PIPELINE_CACHE_DIR`), or use the optional Defender cache exclusion `.bat` included in the release.


## Building from Source

Requirements: Windows 10/11 x64, Rust (`stable`), Visual Studio 2022 C++ Build Tools, and Windows 10/11 SDK (`dxc.exe`).

```powershell
$env:RUSTUP_TOOLCHAIN = 'stable'
cargo test --workspace
cargo build --release -p larp
# Then copy target\release\larp.exe into your Larp\bin\ folder!
```

### Running a source build in place

`cargo build --release -p larp` makes `target\release\larp.exe` and compiles the replacement shaders into `target\shader-replace\`, which `target\release\larp.exe` finds on its own. The other runtime files are redistributable SDK files that are not in this repository; they come with the **FULL** release package. Copying `larp.exe` into a FULL package's `Larp\bin\` (above) gives it all of them. To run `target\release\larp.exe` where it was built, give it each piece:

| Runtime piece | Where `larp.exe` looks | For `target\release\larp.exe` |
|---|---|---|
| Replacement shaders | `LARP_SHADER_REPLACE`, else `shader-replace\` beside `larp.exe`, else the build tree's `target\shader-replace` | Nothing to do: `target\release\larp.exe` finds `target\shader-replace` on its own (#1897). With a custom `CARGO_TARGET_DIR`, set `LARP_SHADER_REPLACE` to that folder's `shader-replace`. Do not point it at `shaders\replace\`: those are the HLSL sources, and every file there is refused. |
| Agility SDK (D3D12 runtime) | `D3D12\D3D12Core.dll` beside `larp.exe` | Copy the package's `bin\D3D12\` folder to `target\release\D3D12\`, or take `D3D12Core.dll` and `d3d12SDKLayers.dll` from `build\native\bin\x64\` of the NuGet package [`Microsoft.Direct3D.D3D12` 1.620.2](https://www.nuget.org/packages/Microsoft.Direct3D.D3D12/1.620.2) (the version `apps/larp/src/agility.rs` asks for). Without it, larp runs on Windows' own D3D12 runtime, logs `D3D12 runtime: asking Windows for SDK version ... (no D3D12\D3D12Core.dll beside larp.exe)`, and byte-offset buffer views are off. |
| DLSS | `LARP_DLSS_PATH`, else `dlss\` beside `larp.exe` | Copy the package's `bin\dlss\` to `target\release\dlss\`, or set `LARP_DLSS_PATH` to it. |
| FSR | `LARP_FSR_PATH`, else `fsr\` beside `larp.exe` | Copy the package's `bin\fsr\` to `target\release\fsr\`, or set `LARP_FSR_PATH` to it. With neither, FSR is unavailable. |
| SDL3 (pads, optional) | `LARP_SDL_PATH`'s folder, else `SDL3.dll` beside `larp.exe` | Not in the release package. If you want it (Switch Pro, 8BitDo and generic pads), take `SDL3.dll` from an official SDL 3.4.x or newer Windows x64 release, as in [controls-and-input.md §3](docs/controls-and-input.md#3-other-controllers-via-sdl3-switch-pro-8bitdo-generic-bluetoothusb-pads). Put it in `target\release\`, or set `LARP_SDL_PATH` to its folder. A DualSense read through SDL gets no adaptive triggers or light bar effects. Without it, larp's own backend reads XInput pads and DualSense / DualShock 4 pads over HID. By default it reads the PlayStation pads only while no XInput pad is connected. `LARP_DUALSENSE=1` reads both kinds, and `LARP_DUALSENSE=0` reads no PlayStation pad. |

`larp.exe` links the Visual C++ runtime dynamically (it imports `MSVCP140.dll` and `VCRUNTIME140.dll`). Copied to a PC without the [Visual C++ 2015-2022 x64 Redistributable](https://aka.ms/vs/17/release/vc_redist.x64.exe), it will not start, so install that there first.

With no DLSS or FSR folder, nothing answers the title's upscaler and its own path runs; on NVIDIA with `series-s` that path can leave the 3D scene black (#81). Give larp the `dlss\` folder (or `LARP_UPSCALER=dlss` with `LARP_DLSS_PATH`) before reporting a black picture from a source build.

A launch from the repository root, in PowerShell:

```powershell
$env:LARP_DLSS_PATH = 'C:\path\to\dlss'      # folder with nvngx_dlss.dll
$env:LARP_UPSCALER  = 'dlss'
& .\target\release\larp.exe run "C:\path\to\game_scarlett_master.exe" --execute --console series-s
```

See **[CONTRIBUTING.md](CONTRIBUTING.md)** for PR rules, CI checks, and how to join our triage/reviewer team.

---

## Credits, Contributors & License

### Upstream Foundations
- **CNF (`larp` commit `1c2a608`, `GPL-3.0-or-later`)** — original `larp` base preserved untouched on the [`stock-original`](https://github.com/larpcity/larp/tree/stock-original) branch.
- **VIctory** by Marvisak and contributors (`GPL-3.0-or-later`); the upstream repository currently answers with a DMCA takedown notice (HTTP 451).
- **[Darner](https://github.com/tyr0nsur/Darner)** and contributors (`GPL-3.0-or-later`) for DualSense HID, button prompts, `nv-profile`, HDR10, exposure, AMD `amdxc64` fixes, phone audio, direct mouse camera, and Z-ROX controller hold.
- **XCL** by ivall and contributors (`GPL-2.0-only`) as behavioral reference; the upstream repository currently answers with a DMCA takedown notice (HTTP 451).

### Community Contributors & Maintainers
Huge thanks to everyone whose PRs, debugging, DRED/RGD captures, and hardware testing made LarpCity possible:
- **Core Reviewers, GPU, Shaders, Memory & Stability:** `@vanya890`, `@ZerefDragnee1l`, `@Kal0s-design`, `@weidana678-star`, `@snakeed`, `@erdtreefaithful`, `@yyc160`, `@kadiratesdev`, `@ambrosia-works`, `@Lakanya`, `@smacket-dev`, `@prikhi`, `@SteamEngineAmur`, `@ExzoTikStyle`, `@unluckiestly`, `@mikakod`, `@az1111mb`, `@HolyRoses`, `@DriifterSelf`, `@Logan1h`, `@iws322112`, `@rtho782`, `@kirksw`, `@talfour`, `@Sans0001010`, `@owsware`, `@Bud-Open`, **Mitto** (`drawn-pipelines.txt` hot-PSO residency design).
- **AMD RDNA Debugging, Live-Quads Breakthrough & Community Forks:** `@Dyll-Dot`, `@Skilletz-ttv`, `@Spo7ty`, `@iceboerg00` (`larp-amd`), `@Bov3rs` (`larp-amd`), `@Zelbrad` (`VIda-LARP`), `@StormicK` (`larp-amd-linux`), `@MrStuffnStuff` (`larp-amd-linux`, repository unavailable (HTTP 404)).
- **Linux / SteamOS / Proton:** `@cadae`, `@r32601366`.
- **Controls, Input, Ultrawide, UI & Localisation:** `@greedtv92`, `@IndianStalker`, `@Kassadd`, `@860776819`, `@Logard0`, `@Lynat1k`, `@Wraithstalker90`, `@H-Bole`, `@Magn-coder`, `@SheppardX`, `@Omnicrash`, `@compl3xity1337`.
- **Fluxer Community Moderators:** **Xinsys** (`Xinsys#6772`) and **NotPecunia** (`9soqko#7988`).

Licensed under **GPL-3.0-or-later**. See [LICENSE](LICENSE).

