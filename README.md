# LarpSandwich, installed and updated by LarpLauncher

**From 1.6.7 the fork's game build is [LarpSandwich](https://github.com/MishuMocha/LarpSandwich)** (MishuMocha's build of larp-more-better) **with the fork's fixes on top.** `LarpLauncher.exe` installs it, keeps it up to date from this repository's signed releases, and moves your saves into it. It no longer offers the LarpCity or larp-more-better builds; existing folders of those are left alone. Made for **NVIDIA RTX PCs**. No game files are included.

## Setup in three steps

1. **Download** the [latest release](https://github.com/Amelo32/larp/releases) (1.6.7 is a pre-release: turn on the Pre-release channel in the launcher's Updates tab, or pick it on the releases page). Extract the **FULL** zip and start **`LarpLauncher.exe`**.
2. **Play tab > Install LarpSandwich.** It downloads the signed LarpSandwich build into a `LarpSandwich` folder beside `Larp`, adds NVIDIA DLSS 310.9.16 and Streamline 2.14.16 from NVIDIA's own downloads (or copies them from your install where they match), gives it the game folder the launcher found, and copies in your saves from LarpCity or larp-more-better.
3. **Play** opens LarpSandwich's own launcher: graphics, upscaler, frame generation and controls are set there, and its Play starts the game. The first start compiles the shaders and takes a while.

**Updates:** the Updates tab offers each new LarpSandwich build first, then LarpLauncher's own update. Your LarpSandwich settings, saves and shader cache stay. Every update is checked against the release's signed checksums before anything is written.

**Saves:** after every LarpSandwich install or update, and before it opens, saves from the LarpCity folder or an older larp-more-better install are copied in when they were saved later than LarpSandwich's own. The ones they replace are kept in `LarpSandwich\data\save-backups`.

## NVIDIA App: two settings to force (do this once)

> [!IMPORTANT]
> **Force these in the NVIDIA App on both of LarpSandwich's engines.** The launcher starts `larp-znver5.exe` on Zen 5 processors and `larp.exe` on every other one, so add both. NVIDIA App > **Graphics** > **Program settings** > **Add** > pick `LarpSandwich\bin\larp.exe` (then again for `LarpSandwich\bin\larp-znver5.exe`), and set for each:
> 1. **DLSS Override - Model Presets** > **Custom** > **Frame Generation: Preset B** (leave Super Resolution and Ray Reconstruction on "Use 3D app setting"). The game cannot pick the frame generation preset itself; it has to be forced here.
> 2. **Vertical Sync: On** (not Fast). Frame generation goes through **NVIDIA Streamline**, and without V-Sync its generated frames tear (lines across the picture that look out of sync).

<p><img src="docs/screenshots/00-nvidia-app-larp-exe.webp" width="900" alt="NVIDIA App, Program settings for larp.exe: DLSS Override - Model Presets Custom with Frame Generation preset B, Vertical Sync On"></p>

## DLDSR: a sharper picture

1. NVIDIA App > Graphics > **Global Settings** > **DSR - Factors**: under **DL Scaling** tick **1.78** and **2.25** (on a 3440x1440 monitor: 4587x1920 and 5160x2160), leave every **Legacy Scaling** factor unticked, and set **DSR Smoothness 33**. These are the tested settings: play at 1.78x; 2.25x is there to try if your card has room.

   ![NVIDIA App, Global Settings: DSR - Factors 1.78x and 2.25x, Smoothness 33%](https://raw.githubusercontent.com/Amelo32/larp/local-131/docs/images/dldsr-nvidia-app-global-settings.png)

   ![DSR - Factors: DL Scaling 1.78 and 2.25 ticked, Legacy Scaling unticked, DSR Smoothness 33](https://raw.githubusercontent.com/Amelo32/larp/local-131/docs/images/dldsr-factors.png)

2. Windows > Settings > Display > **Display resolution**: **set your desktop to the DLDSR resolution** (for example **4587x1920** on a 3440x1440 monitor, 3413x1920 on a 2560x1440 one). The game takes the desktop's size when it starts.
3. LarpSandwich's launcher > **Resolution** > **desktop**: the game then outputs at your Windows resolution, the DLDSR one included (the size itself is listed there too). Keep Windows at that resolution whenever you press Play.

**It is expensive**, but often the better picture: a **higher output resolution with a lower DLSS mode** (Balanced or Performance) usually looks sharper and steadier than the monitor's own size at Quality. It is **worth turning other settings down for it** (reflections, lighting, ray-traced shadows) if your card cannot hold your frame rate.

## What the fork adds to LarpSandwich

- **Ray Reconstruction done properly:** light through volumetric fog no longer breaks into a grid in motion (the colour before and after the fog goes to RR separately), the surface guides come only from the pass that drew the frame, and car reflections keep a little of the game's own history so they are less noisy.
- **Full-resolution reflections at GI High**, not only at GI Ultra.
- **Frame pacing** from LarpCity for capped frame rates, and Streamline frame generation on its own present queue.
- **A Zen 5 build** (`larp-znver5.exe`), picked automatically on Zen 5 CPUs.
- **Settings that stay:** LarpSandwich's launcher keeps your settings between starts, settings shown as "(clamped)" in F10 have switches, texture streaming Ultra is kept, and DSR / DLDSR output at your desktop size works.
- **Defaults as larp-more-better had them:** the game's own Series X quality levels, DLSS Super Resolution Quality (model K), 2x DLSS frame generation, Reflex Boost, 16x anisotropic filtering and the weather fix. Cards with 8 GB or less start on LarpSandwich's 6 GB / 8 GB presets.

LarpSandwich's source with these changes is attached to each release (GPL-3.0-or-later). Release notes: [`tools/release-notes`](tools/release-notes) and the [releases page](https://github.com/Amelo32/larp/releases).

---

## Reference: LarpLauncher and the LarpCity build (until 1.6.6)

The sections below describe LarpLauncher's other tabs and the LarpCity build this fork shipped until 1.6.6. They are kept for reference: the tuning notes there apply to that build, not to LarpSandwich, whose own launcher sets those things. The NVIDIA App and DLDSR steps for LarpSandwich are above.

## LarpLauncher.exe

`LarpLauncher.exe` is the one program to start. It sets the game up, tunes it to your PC, starts it, watches its performance, and updates it. It runs at below-normal priority and repaints every 2 s at most (about 0.2% of one CPU core); the game itself starts at normal priority. The old batch launchers are in `scripts\` and still work from there. The version it shows comes from `VERSION.txt` beside it, which the release zips and **Install an update zip…** write.

### Play

- **Controls:** gamepad (Xbox or PlayStation buttons) or keyboard and mouse. **Profile:** Series X (12 GB+ cards) or Series S (8 GB cards).
- **Gamepad tip:** in the game's own controller settings, lower the stick dead zone and set the stick response to linear. The camera and the character then react to a smaller push and follow the stick one to one, so the controls feel less delayed.
- **Ultrawide:** [VI-Ultrawide](https://github.com/outcome/VI-Ultrawide) v0.1.11 by outcome is built in (MIT; its licence and credits are in `licenses\VI-Ultrawide`). It is on for wide screens (21:9, 32:9, 16:10…): the game renders at your screen's real shape, with the HUD, menus, map and loading art laid out for it and the field of view widened. It needs **Resolution = default** in the game settings; the launcher offers to set it. The output can be your desktop's size (so NVIDIA DSR / DLDSR work) or your monitor's. Options (FOV, HUD size, safe zone) are in `ultrawide\uw-options.ini`.
- **Mods (very experimental, off by default):** turns on the fork's mod SDK (`LARP_MOD_SDK=1`), which loads the mods in `mods\sdk\` and runs them in the game's own script thread. Off, no mod loads and nothing of the SDK is placed in the game. It has not been tested carefully yet: leave it off unless you want to test it. See [docs/mod-sdk](docs/mod-sdk/README.md).
- While the game runs, the launcher shows the performance panel and can stay on top of the game.

### Setup

- **Checks and one-click fixes:** the game folder; NVIDIA DLSS, Streamline and the DirectX 12 Agility SDK (downloaded from NVIDIA's GitHub and nuget.org, signatures checked, about 410 MB); the NVIDIA shader heap (one Administrator prompt). The NVIDIA App step (frame generation preset B, V-Sync On) is shown as a reminder: it cannot be set from outside.
- **Saves:** shows how many saves this build has and when you last saved, and imports saves from another build:
  - Other builds are found by themselves: builds in folders beside your `Larp` folder, and the default data folders of LarpCity (`%LOCALAPPDATA%\larp`), Darner and VIctory / FoxHound. **Import saves from another build…** takes any build's folder, its data folder or its saves folder.
  - An import copies the saves **and** the `storage` folder beside them: a save needs both, so a build without `storage` is refused. Saves made under another player id are filed under this build's, so the game sees them.
  - Your current saves and storage are not deleted: they move to `data\save-backups\<date-time>\`. The other build's folders are only read. Close the game first.

### Graphics

- Settings tuned to your card, video memory, processor, RAM and screen from the **tuning baseline** ([`docs/tuning/baseline.ini`](docs/tuning/baseline.ini), the settings of an RTX 5080 16 GB at 3440x1440; [the table below](#the-tuned-settings-game-settings-menu) lists them), for a steady 30 fps with the clearest picture. Every other card goes up or down from that one PC.
- **Render size:** the upscaler starts at **50%** and you pick your own; the tab suggests a percentage after you play. The model starts from a measured point (on the RTX 5080 in the city, 67% render size reached 89% GPU busy, with drops) and aims for about **78% GPU busy in the city**, scaled by your card's speed and screen. After each session it can adjust the render size by itself, one step at a time, from your city GPU load (you can turn this off).
- **DSR / DLDSR:** with ultrawide at the desktop size, the model sizes for the real output (a DLDSR desktop such as 4587x1920 included): the render size starts lower (38% there, never below 38%), and the larger output's cost is counted, so a card that cannot hold it gets other settings lowered. See [DLDSR](#dldsr-a-sharper-picture-optional-costs-gpu).
- **Slower cards** get the heavy settings lowered automatically: reflections and lighting to medium, distant-light shadows off and fewer screen-space samples when the card cannot hold 30 fps; ray-traced sun shadows, screen-space samples and sun screen-space shadows back to the game's defaults when it is well short. Textures follow your video memory.
- Each row shows the current value, the tuned value and why; you tick what to apply, and your own changes stay unticked.
- **Ray-traced local shadows stay at Low:** Medium or higher currently makes shadows indoors blocky. The in-game settings say so too.

### Performance

- **The performance advisor:** live fps, worst 5%, GPU busy, video memory, longest frame and fps on screen, a 5-minute graph, and which setting to raise or lower for the scene you are in. It waits 4 minutes before judging, and drops advice that no longer applies. It only reads the log: no effect on the game.
- **The game's F9 panel, live:** the tab mirrors the game's double-F9 performance panel (`LARP_PERF_LOG`).
- **Reports:** a text file per session in `reports\` (your PC, the settings of each part you played, its fps, GPU load, video memory and hitches in the city and on foot, the log's warnings) with a running `history.csv`. Paths and names are removed. They feed the tuning model.
- **Sending reports (optional):** to a GitHub issue through the GitHub CLI, by hand or automatically (opt-in, after asking: one issue per PC, later reports as comments; issues are public). To a Discord channel only when a webhook is set up. Nothing is sent unless you turn it on.

### Updates

- **Scan updates before installing (on by default):** before an update writes anything, the launcher checks every file it would change against your installed copy: programs and DLLs for new risky Windows functions (network, other processes, the registry, passwords, Defender), hidden API names and data-sending addresses; scripts for downloads, encoded code, admin rights, scheduled tasks, the registry, Defender and the firewall; and file types that run by themselves. A new HIGH finding stops the update. It is ported from the fork's source scanner, and it catches an upstream or fork change trying to be sneaky, not every possible harm.
- **Install an update zip…** (the preferred way): pick an UPDATE zip you downloaded from the releases page. The launcher checks it against that release's published SHA-256 checksums before installing it.
- **Automatic updates: off by default**, with a warning when you turn them on. Once a day the launcher looks at this fork's latest release, and installs it only when the release's `SHA256SUMS.txt` is signed with the fork's Ed25519 key (built into the launcher) and the download matches it. Pre-releases are never offered.
- **Tuning baseline:** fetch a newer signed baseline from GitHub, import one from a file, or go back to the built-in one.
- Updates never touch your settings, saves, cache or game folder, and the files they replace are kept in `backups\`.

## The tuned settings (game settings menu)

`Play-TUNED-SeriesX-Gamepad-Xbox.bat` starts with exactly these values (`docs/launchers/profile/settings.ini`). This is every setting it changes from the default. Anything not listed stays at **default**. To set them by hand in another launcher, open the settings in game: **LARP Settings in the game's pause menu** (gamepad or mouse), or **F10** at any time.

These are the settings of the **tuning baseline** ([`docs/tuning/baseline.ini`](docs/tuning/baseline.ini)), tuned on an RTX 5080 16 GB at 3440x1440. LarpLauncher's Graphics tab starts from them and lowers what a smaller card or memory cannot hold; the tuned launcher uses them as they are. The upscaler starts at **50%**: pick your own percentage in F10 (the Performance tab suggests one after you play), and keep the GPU at about 78% busy in the city. Your screen's own settings (resolution, HDR, exposure) are not part of the baseline. What each setting costs and brings on that PC, as tested so far: [`docs/tuning/findings.md`](docs/tuning/findings.md). Default = the game's own value, or LarpCity's for the layer's options.

| settings.ini key | Tuned | Default |
|---|---|---|
| `upscaler_mode` | **50%** to start, then your pick | 50% |
| `upscaler_sharpening` | **0.2** | off |
| `frame_rate` | **30** | 30 |
| `upscaler` | **dlss** | DLSS where ready |
| `weather_fix` | **on** | off |
| `rr_preset` | **E** | F |
| `frame_generation` | **3x** | off |
| `frame_generator` | **dlss** | DLSS where it can |
| `reflex` | **on** | on |
| `motion_blur` | **off** | on |
| `sync_interval` | **1** | 2 |
| `ray_reconstruction` | **on** | off |
| `film_grain` | **off** | on |
| `vignette` | **off** | on |
| `lighting_quality` | **default** | medium |
| `reflection_quality` | **default** | low |
| `directional_screen_space_shadow_quality` | **default** | 0 |
| `hair_gpu_memory_budget` | **default** | high |
| `object_detail_distance` | **default** | 1 |
| `texture_distance_all` | **default** | 1 |
| `texture_distance_high_mat` | **default** | 0.25 |
| `texture_distance_medium_mat` | **default** | 0.5 |
| `texture_upgrades_a_frame` | **20** | 5 |
| `texture_streaming_quality` | **high** | medium |
| `rt_directional_shadows` | **medium** | low |
| `rt_local_shadows` | **default** | low |
| `rt_lod_light_shadows` | **default** | off |
| `ssro_sample_count` | **default** | 2 |
| `imposter_quality` | **default** | medium |
| `volumetrics_raymarch_resolution_unclamped` | **default** | off |
| `water_reflection_res_x` | **default** | 512 |
| `water_reflection_res_y` | **default** | 256 |
| `texture_level_bias` | **default** | 0 |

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

### DLDSR: a sharper picture (optional, costs GPU)

**What it is:** NVIDIA's DLDSR (Deep Learning Dynamic Super Resolution) lets Windows and the game use a resolution **larger than your monitor's**, then shrinks the picture to your screen with an AI filter. The result is sharper, with less shimmer on fine detail (wires, fences, foliage, car edges). With this fork it pairs with DLSS: DLSS builds the large picture from a low render size, and DLDSR shrinks it to your screen.

**Set it up (once):**
1. **NVIDIA App** > Graphics > **Global Settings** > **DSR - Factors** (edit). Under **DL Scaling**, tick **1.78** and **2.25** (on a 3440x1440 monitor: 4587x1920 and 5160x2160); leave every **Legacy Scaling** factor unticked. Set **Smoothness 33%**. These are the settings this fork is tested with. 1.78x is the one to play at; 2.25x is there to try if your card has room. In the older NVIDIA Control Panel: Manage 3D settings > Global Settings > DSR - Factors.

   ![NVIDIA App, Global Settings: DSR - Factors 1.78x and 2.25x, Smoothness 33%](docs/images/dldsr-nvidia-app-global-settings.png)

   ![DSR - Factors: DL Scaling 1.78 (4587x1920) and 2.25 (5160x2160) ticked, every Legacy Scaling factor unticked, DSR Smoothness 33](docs/images/dldsr-factors.png)

2. **Windows** Settings > System > Display > **Display resolution**: **set your desktop to the DLDSR resolution**, for example **4587x1920** on a 3440x1440 monitor (1.78x) or 3413x1920 on a 2560x1440 one. This step is required: the game takes the desktop's size when it starts, so Windows must be at the DLDSR resolution before you press Play (you can set it back afterwards). If the DL factors are missing, your monitor's connection may not support DSR.
3. **LarpLauncher** > Play > **Ultrawide** on, Output: **Desktop size** (the default). The game can only output a few sizes by itself, so VI-Ultrawide is what outputs the DLDSR size, **on any screen, 16:9 too**. The launcher turns Ultrawide on by itself when your desktop is a DLDSR size the game cannot output (3413x1920, 2880x1620, 4587x1920, 5160x2160…) and says so in the Play tab; it notices a changed desktop resolution within a few seconds. Without Ultrawide, only DLDSR sizes in the game's own list work (2560x1440 from a 1080p monitor at 1.78x, 3840x2160 from a 1440p one at 2.25x). The game then outputs at the DLDSR size, and the Graphics tab sees it: the render size starts lower (**38%** at 4587x1920, about the same render as 50% at 3440x1440) and the model counts the larger output's cost.

**It is expensive.** The render size can stay about the same, but everything done on the output (DLSS itself, post-processing, frame generation, the HUD) works on 1.78x the pixels, so the card is clearly busier than at your monitor's own size.

**But it is often the better picture:** a **higher output resolution with a lower render percentage** usually looks sharper and steadier than the monitor's own resolution at a higher percentage, for a similar render cost. It is **worth turning other settings down for it** (reflections, lighting, ray-traced sun shadows, distant-light shadows) if your card cannot hold 30 fps at the DLDSR size. The launcher never goes below **38%**: under that DLSS has too little to work from.

7. **HDR:** the tuned profile has **HDR10 output on**. Turn HDR on in Windows, or set **HDR10 output** off in F10 if your screen has no HDR.

### Two launchers

| Launcher | Settings |
|---|---|
| **`Play-TUNED-SeriesX-Gamepad-Xbox.bat`** | Exactly the settings this fork was tuned with: on its first start it copies `profile\settings.ini` (every value is in [the table above](#the-tuned-settings-game-settings-menu)) to `data\<title>\settings-tuned.ini`. Also sets Streamline, depth of field and heat haze off, sharper textures, even frame pacing, light trigger presses in vehicles. |
| **`Play-LARPCITY-DEFAULTS-SeriesX-Gamepad-Xbox.bat`** | LarpCity's own defaults, kept in `data\<title>\settings-larpcity.ini`; only Streamline pacing is set. |

Both use the same saves. Delete `settings-tuned.ini` to start from the profile again.

### Why a 30 fps cap, and the best graphics on top of it

This fork caps the game at **30 fps** and spends the rest of the card on picture quality. That is on purpose, and it comes from measuring real sessions (RTX 5080, 3440x1440, December 2026):

- **Part of every frame belongs to larp's translation, whatever your settings.** larp is not the game running natively: it translates everything the console would do into PC DirectX 12, and **every object the game draws carries extra work on the graphics card from that translation**. Every bottle, sign, chair, car and person is a separate object. Measured: **about 1.3 ms per frame for every 1,000 objects**, and this cost does **not** change with the render size, the upscaler or the picture settings. A real Xbox handles 10,000 objects easily because the game was built for it; through larp, each one costs much more.

  | Scene | Objects drawn per frame | fps (uncapped) | Graphics card busy |
  |---|---|---|---|
  | Quiet interiors, empty streets | ~1,500–3,000 | 50–58 | 95–98% |
  | Average | ~5,000 | 40–45 | 99% |
  | A busy bar, driving through the city | ~9,000–12,000 | 29–35 | 99–100% |

- **So 60 fps cannot be held in the busy places, on any settings.** In the bar (~9,400 objects), about **12 ms of a 29 ms frame** went to the object count alone. The other ~17 ms is what settings change (resolution, lighting, ray tracing). Even halving that leaves about 40 fps there, never 60. A faster card shortens both parts, but the object part never goes away; it shrinks only as larp itself gets faster.
- **The processor is not the limit.** It needed only **about 3 ms per frame** in that bar: the graphics card works the whole time. A faster CPU, or CPU-side optimisations, do not help.
- **An uneven frame rate feels worse than a low steady one.** Without a cap the game jumps between 30 and 55 as you move from street to interior, and frame generation paces those uneven frames badly. A locked 30 (33.3 ms every frame, measured steady at 33–34 ms) is smoother.
- **The game's clock follows the cap.** Frames above the cap make the whole game run fast (driving, walking and physics), which we hit while tuning. A steady 30 is the speed the console game was made for.
- **Frame generation makes 30 look smooth:** DLSS frame generation shows 30 real frames as 90 (3x, RTX 50) or 60 (2x, RTX 40), with NVIDIA Reflex keeping the input delay down.

**Therefore: cap at 30 and turn the graphics up.** The busy places hold about 30 whatever you lower, so lowering settings buys almost nothing there. Once the frame rate is locked at 30, the rest of each 33.3 ms frame is free for picture quality: ray-traced shadows and reflections, Ray Reconstruction, a higher render percentage or a DLDSR output. That is what the tuning does. It aims at about **78% GPU busy in the city at 30 fps**, which keeps room for the heaviest streets, and puts the rest into the picture instead of into frames the game cannot keep anyway. The only settings that reduce the per-object cost are the ones that draw the scene again (sun shadow quality, ray-traced local shadows), and even those give a few fps, not a doubling.

### The only setting to change: the upscaler percentage

**Keep the frame rate locked at 30** (frame-rate cap 30 in F10) and **change only Upscaler mode** (F10 > Picture; left/right picks, Enter / A applies). Press **F9** for the overlay and find the percentage where the **graphics card is about 78% busy in the city**. That headroom keeps busy streets, bars and forests (the most complex scenes) at a steady 30. Above about 85%, lower the percentage; well under 70%, raise it. LarpLauncher's Performance tab suggests the percentage for you after you play. Avoid changing it many times in one session (the game can crash on a rebuild).

### What else is in it

- **Ray Reconstruction** with the guides of the bandaid / larp-rr fork (rickestrickster; DropItLikeItsHot's work): G-buffer decode, GPU camera, reflection hit distance and motion, colour before transparency; the game's own reflection denoisers stay on. `LARP_RR_IMPL=ours` switches back to LarpCity's.
- LarpCity `main` past v1.3.1: faster ray-traced shaders, the RTX 50 sun shadow pass, geometry kept in video memory on 14 GB+ cards, shader translator speedups, the Streamline black bars fix.
- **Ray-traced sun shadows (zeldapkmn/larp-RT):** leaves cast leaf-shaped shadows instead of solid blocks, and road markings and tire marks no longer shadow the road under them. Applies above the game's own (low) setting.
- **Heat haze off** (`LARP_HEAT_HAZE=0`, ported from VODKA v0.5.5): sharper distance in hot weather.
- **Even frame pacing** (`LARP_EVEN_PACING=1`) and the **performance advisor** (`8-Perf-Advisor.bat`).
- Picture fixes: depth of field off, native/DLAA smearing fix (#1663), reflection squares fix (#4059), shadow and grass fixes (#4426, #3854), GI-ultra reflections (#5225), faster RT shadow passes (#3765), merged LarpCity fixes.
- Upscaler as a percentage, applied only on Enter / A; the new F10 menu by default; clearer F10 help; yoke and throttle quadrant flight (`flight.example.ini` > `Larp\flight.ini`).
- **New in v1.4:** VI-Ultrawide built in; the mod SDK behind the launcher's Mods option (very experimental); the tuning baseline with the reference RTX 5080 settings; per-session performance reports; the live F9 panel in the launcher; **Install an update zip…** with checksum checks; save import from other builds; frame generation no longer switching itself off on 8 GB cards past about 7 GB, and the Ray Reconstruction fallback moiré fix (both from VODKA); a guard against NaN / Inf camera and motion values before DLSS and frame generation (from Bad3r); F10 descriptions that say what each setting does and costs (GPU, video memory, CPU), marked as AI-written.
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

1. **Extract the FULL release zip** for a first install. For an existing installation, follow the [UPDATE steps](docs/releases.md#updating-without-recompiling-shaders).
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

For Linux/Proton, run `./linux/run.sh --zip-logs` from the extracted Linux package root instead. Do not invoke `bin/larp.exe zip-logs` directly: the wrapper sets the Wine paths and writable Pressure Vessel mounts needed for collection.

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
| `F10` | Open in-game Settings, Language & live Controls editor (also **LARP Settings** in the game's pause menu, with a gamepad) |
| `F7` | Toggle First-Person camera view |
| `Backspace` | Open MFG Unlocker multiplier menu (when `LARP_MFG_UNLOCKER=1`) |

### Common Issues & Quick Fixes

- **Game fails to launch (`MSVCP140.dll` / `VCRUNTIME140.dll` missing):** Install the [Visual C++ 2015–2022 x64 Redistributable](https://aka.ms/vs/17/release/vc_redist.x64.exe).
- **Black 3D screen on NVIDIA (`series-s`):** Ensure the `dlss\` folder is present next to `larp.exe` (or set `LARP_UPSCALER=dlss` with `LARP_DLSS_PATH`).
- **Slow cold shader compilation / stutter:** Add a Windows Defender exclusion for your pipeline cache directory (`LARP_PIPELINE_CACHE_DIR`), or use the optional Defender cache exclusion `.bat` included in the release.


## Building from Source

Requirements: Windows 10/11 x64, Rust through [rustup](https://rustup.rs) (it installs the version pinned in `rust-toolchain.toml`), Visual Studio 2022 C++ Build Tools, and Windows 10/11 SDK (`dxc.exe`).

```powershell
cargo test --workspace
cargo build --release -p larp
# Then copy target\release\larp.exe into your Larp\bin\ folder!
```

### Building for a CPU without AVX-512

rustc targets generic x86-64 by default. If your build picks up host-native codegen instead — for example `$env:RUSTFLAGS = '-C target-cpu=native'`, or the same in a user-level `.cargo\config.toml` — the `.exe` uses every instruction of the CPU that builds it. Built that way on a CPU with AVX-512 (Ryzen 7000 and newer, Intel 11th-gen desktop), it stops on an AVX2-only CPU with `0xC000001D` (invalid instruction) before it writes a log. Pin the AVX2 baseline when the build must also start on those CPUs:

```powershell
$previous = $env:RUSTFLAGS
$env:RUSTFLAGS = "$previous -C target-cpu=x86-64-v3"
cargo build --release -p larp
$env:RUSTFLAGS = $previous
```

Cargo reads `CARGO_ENCODED_RUSTFLAGS` in preference to `RUSTFLAGS`, so if you already set it, append the flag there instead. Each Cargo-encoded argument is separated by the unit separator `0x1f` (`[char]0x1f` in PowerShell), and `-C` and its value are two arguments:

```powershell
$sep = [char]0x1f
$baseline = "-C${sep}target-cpu=x86-64-v3"
$previousEncoded = $env:CARGO_ENCODED_RUSTFLAGS
$env:CARGO_ENCODED_RUSTFLAGS =
    if ($previousEncoded) { "$previousEncoded$sep$baseline" } else { $baseline }
cargo build --release -p larp
$env:CARGO_ENCODED_RUSTFLAGS = $previousEncoded
```

`x86-64-v3` is a stricter baseline than AVX2 alone: rustc enables BMI1, F16C, LZCNT, MOVBE, POPCNT, CMPXCHG16B, XSAVE and the SSE4.x family on top of AVX2, BMI2 and FMA ([the full baseline](https://en.wikipedia.org/wiki/X86-64#Microarchitecture_levels)). Every Intel CPU from Haswell (2013) and every AMD CPU from Excavator (2015) has the whole baseline. Changing the rustc flags changes Cargo's fingerprints, so the next build without them recompiles the workspace.

One consequence of setting either variable (the manual recipes above and the script below all do): Cargo gives `CARGO_ENCODED_RUSTFLAGS` precedence over `RUSTFLAGS`, and either over `build.rustflags` set in a config file. While one of the variables is set, rustflags from config files — this repo's `.cargo\config.toml` or a user-level one, including linker arguments and `--cfg` flags — therefore do not reach rustc for those builds. Flags already in the variables themselves are preserved (the baseline is appended to them) and both variables are restored afterwards; a flag that lives only in a config file must be moved into `RUSTFLAGS` (or the encoded variable) for such a build, or it applies again only from the next build without them.

Target overrides in those variables do not combine cleanly with the appended baseline. A `-C target-feature` that enables a feature above x86-64-v3 survives it — `rustc --print cfg -C target-feature=+avx512f -C target-cpu=x86-64-v3` still reports `avx512f` — so the artifact would require AVX-512 and stop with `0xC000001D` on CPUs without it, the very failure this section prevents. A negation (`-C target-feature=-avx2`) drops a baseline feature, and a caller `-C target-cpu` is replaced by the appended baseline. Remove target-feature and target-cpu overrides from the variables when the artifact must run on every v3 CPU.

`tools\build-windows-x86-64-v3.ps1` does the same for `larp.exe` and the diagnostics build, for Intel and AMD CPUs alike:

```powershell
powershell -NoProfile -ExecutionPolicy Bypass -File tools\build-windows-x86-64-v3.ps1
```

It writes `target\x86-64-v3\larp.exe` and `larp-diag.exe`, and keeps the caller's `RUSTFLAGS`. Copy them into `Larp\bin\`.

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

