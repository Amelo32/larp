# larp-more-better v0.8.0

General-purpose Windows x64 compatibility and translation runtime for Xbox Series (GDK) titles.

[Download for Windows x64](https://github.com/larp-more-better/larp-more-better/releases/download/v0.8.0/LarpMoreBetter-0.8.0.zip) | [Release notes](https://git.gtahub.st/larp-more-better/larp-more-better/releases/tag/v0.8.0) | [GitHub mirror](https://github.com/larp-more-better/larp-more-better/releases/tag/v0.8.0) | [GPL-3.0 corresponding source](https://git.gtahub.st/larp-more-better/larp-more-better/archive/v0.8.0.zip) | [Credits and build lineage](CREDITS.md)

> **No proprietary title files or copyrighted game assets are included.** You must supply your own legally owned Xbox Series (GDK) title directory.

## First install

Extract `LarpMoreBetter-0.8.0.zip` into a fresh folder and open `larp-launcher.exe`. Select your title directory (containing `MicrosoftGame.config` or the title executable), choose a hardware preset and click **Play**. Press **F10** in-game to open settings. The launcher and the F10 menu share `lmb.toml`.

The single ZIP includes the launcher at the top level, both engine builds in `bin/` and a quick-start guide in `README.txt`. The launcher selects `bin/larp-znver5.exe` on AMD Zen 5 and `bin/larp.exe` on other supported x86-64-v3 CPUs.

On NVIDIA GPUs, accept the one-time Windows administrator prompt to set the game's driver shader cache to 2048 MiB. If you decline, you can retry from the launcher.

## Upgrading from v0.7.x or v0.6.x

Extract v0.8.0 into a fresh folder. Open `larp-launcher.exe` and choose **Tools > Import Saves & Settings**, or copy your old `data/` folder into the new install. Shaders rebuild once on first launch. You can remove the old shader cache from **Tools** after checking your saves and settings.

## What's new in v0.8.0

- **Sharper upscaled textures.** The full negative DLSS mip LOD bias and 16x anisotropic filtering are on by default. They keep distant foliage, signs and road textures crisp without a sharpening filter. If fine detail shimmers in motion, set `LARP_TEXTURE_BIAS=nyquist` in the `[overrides]` section of `lmb.toml`.
- **Ray Reconstruction and raw reflections.** Enable **Experimental -> Raw reflections** (`graphics.rr_raw` / `LARP_RR_RAW=1`) to feed raw reflections into DLSS Ray Reconstruction (bypassing the console reflection denoiser). `LARP_SUN_RR` is on by default, and periodic ~45 ms DLSS Super Resolution idle-release hitches under Ray Reconstruction are fixed.
- **Intel XeSS 3.0.2 & unified Frame Generation.** Bundled XeSS 3.0.2 (`bin/xess/`) with Super Resolution and Frame Generation, plus unified **Frame generation backend** (`Auto` default, `DLSS Streamline`, `DLSS NGX`, `FSR`, `XeSS`), **Frame generation multiplier**, and **Latency mode** controls.
- **2 MB Large Pages & system preflight checks.** `larp-launcher.exe` automatically passes `MIMALLOC_ALLOW_LARGE_OS_PAGES=1` on >16 GB RAM systems alongside 2 MiB guest slabs, includes a one-time **Enable 2 MB Large Pages (Admin)** helper, and checks Windows Memory Integrity (HVCI) / VBS and Power Saver settings.
- **Unified settings and hardware presets.** The launcher and F10 use the same `lmb.toml` and five built-in presets while preserving personal settings (key bindings, FOV, performance overlay).
- **DualSense haptics.** PS5 haptic effects play on DualSense over USB and Bluetooth.
- **Fat-LTO + PGO release builds.** Both the portable `x86-64-v3` and AMD Zen 5 executables are built with Fat-LTO and PGO.

## Integrity and credits

`larp-frontier` is the base repository for `larp-more-better` and was built by [CuddlyBlanket](https://git.gtahub.st/cuddlyblanket/larp-frontier) under GPL-3.0-or-later. Additional v0.8.0 credits include **skodar** (NVIDIA Streamline Frame Generation), **Beer** (varied weather & raw reflection RR), **Vodka** (shader optimizations, fixes, KBM preset), **dualsense-ps5-compatibility / DualSense PS5 Parity / SAxense**, **RenoDX (`clshortfuse`)**, and community contributors (`alfredhermesthethird`, `EmanuelErnesto`, `plt-ops`, `Feroz`, `@Phantom`, `moistman7`, `clank`, `reium`, `dabiin`, `pawl`, `zecadinha`).

The archive includes `bin/BUILD.txt` and `bin/SHA256SUMS.txt` for build identity and file verification. See [LICENSE](LICENSE), [CREDITS.md](CREDITS.md) and [THIRD-PARTY.txt](packaging/frontier-launcher/THIRD-PARTY.txt).

Full engine source is at the repository root (`Cargo.toml`, `crates/`, `apps/`) and the Desktop Launcher source is in [launcher/](launcher/).
