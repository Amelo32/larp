# Windows Launcher Templates (KB+M, Xbox, PlayStation)

Ready-to-use, pure-ASCII `.bat` launchers for the root of a LarpCity `Larp\` runtime folder (next to `bin\`, `controls.ini`, and `data\`).

Each launcher pairs the right input mode (`LARP_CONTROLS`) with matching on-screen button prompts (`LARP_PROMPTS`) and writes timestamped logs under `logs\`. When the game ends with a code other than `0`, the play launchers run `bin\larp.exe zip-logs` and print the path of the zip to attach to a report. The console window of each play launcher is titled `LarpCity - Series S/X (...)`; folder, file and `LARP_*` variable names are unchanged.

## Quick Usage

Copy the `.bat` files from this folder into the root of your `Larp\` folder, then:

Each play launcher leaves `LARP_CACHE_DIR` unset by default so `larp.exe` can place derived caches beside the configured game folder (`<game-dir-name>.larp-cache`, falling back to `%LOCALAPPDATA%\larp\cache` when unavailable or read-only); an inherited explicit `LARP_CACHE_DIR` still wins. Persistent data defaults to the runtime's `data\` folder, while an inherited explicit `LARP_DATA_DIR` still wins.

**Your own folders and variables: `env.ini`.** Put `env.ini` in the `Larp\` folder (beside `bin\`) with one `NAME=value` per line, for example `LARP_CACHE_DIR=D:\Larp\cache` and `LARP_DATA_DIR=D:\Larp\data`. Both the play launchers and `LarpLauncher.exe` read it last, so its values win over theirs and over inherited ones (`user.env` beside it is read after it, for older notes that name that file). Only `LARP_*` lines are used; `#` starts a comment line. Updates and the launcher's own settings never write this file, so the folders stay. In the `.bat` launchers write no spaces around `=`. `LarpLauncher.exe` ignores `LARP_*` variables set in Windows itself and uses the install's `cache\` and `data\` unless `env.ini` names others; with `LARP_DATA_DIR` set there, its tuning (`settings.ini`) and saves are read and written in that folder.

1. **`1-Select-Game-Folder.bat`** — opens a folder picker for the directory containing `game_scarlett_master.exe` and writes `game-dir.txt`.
   - *Creating `game-dir.txt` by hand:* put the full path of the game folder on the first line and save the file as UTF-8 without a BOM (Notepad: **UTF-8**, not *UTF-8 with BOM* or *ANSI*), the same way the folder picker writes it. With another encoding, letters outside English (e.g. Cyrillic) can be misread, and older copies of these launchers reject any path saved with a BOM.
2. **`2-Fix-NVIDIA-ShaderHeap-RunAsAdmin.bat`** *(NVIDIA GPUs only, run once as Administrator)* — sets the NVIDIA driver shader heap (`2048 MiB` for 12 GB+ VRAM or `1024 MiB` for 8–10 GB VRAM) via `larp.exe nv-profile`.
   - *Optional, after one successful normal launch:* **`2b-Optional-Defender-Exclusion-RunAsAdmin.bat`** *(run as Administrator)* - excludes the active pipeline cache folder resolved by `larp.exe config --get pipelines` (honoring `LARP_PIPELINE_CACHE_DIR`, `pipeline_cache_dir` in `settings.ini`, `LARP_CACHE_DIR`, junctions, and read-only fallback) from Windows Defender real-time scanning, or removes that exclusion again. The first start writes about 75,000 small files there; Defender used about 4.5% of all processor time during a measured first compilation, so the gain is a few percent at most.
3. **Launch normally (NOT as Administrator)** using the file that matches your console profile and controller:

| Launcher | Profile | Input Mode | On-Screen Prompts | Notes |
|---|---|---|---|---|
| `3-Play-SeriesS-KBM.bat` / `3-Play-SeriesX-KBM.bat` | Series S / X | `LARP_CONTROLS=mnk` | PC key caps (`LARP_PROMPTS=keys`) | Direct 1:1 mouse (`LARP_MOUSE_CAMERA=direct`), `LARP_KEYBOARD_DRIVING=1`, `LARP_VEHICLE_AUTO_CENTER=0`, uses `controls.ini` |
| `4-Play-SeriesS-Gamepad-Xbox.bat` / `4-Play-SeriesX-Gamepad-Xbox.bat` | Series S / X | `LARP_CONTROLS=pad` | Xbox (`A/B/X/Y`, `LARP_PROMPTS=xbox`) | Pure gamepad mode, mouse cursor stays free |
| `5-Play-SeriesS-Gamepad-PS.bat` / `5-Play-SeriesX-Gamepad-PS.bat` | Series S / X | `LARP_CONTROLS=pad` | PlayStation (`LARP_PROMPTS=playstation`) | Native DualSense / DualShock 4 over USB & Bluetooth (no DS4Windows needed) + `LARP_DS_TRIGGERS=1` adaptive triggers |
| `6-Play-Safe-Mode.bat` | Series S (Safe Mode fallback) | unset (auto) | unset (auto) | Crash recovery: starts normally, then relaunches once with `LARP_SAFE_MODE=1` if the first run exits non-zero. Prints the logs to attach to a report. Safe Mode suppresses larp's mod/MFG loading, not every DLL Windows can load; a `winmm.dll` proxy beside `larp.exe` can still be pulled in by NVIDIA's API. |

To check the retry behaviour without starting the game, run `pwsh -NoProfile -ExecutionPolicy Bypass -File docs/launchers/safe-mode.tests.ps1`. It copies the launcher into a temporary runtime with a mock `bin\larp.exe` and checks a clean exit, a controlled non-zero retry, both attempt logs, and that `cache\pipelines` is unchanged.

## This fork: setup and the two launchers

- **`0-Setup-Required-Files.bat`** (`setup-required-files.ps1`): downloads NVIDIA DLSS 310.9.16, NVIDIA Streamline 2.14.16 and the DirectX 12 Agility SDK 1.621.0 from their official sources, checks each file's signature (NVIDIA Corporation / Microsoft Corporation) and puts them in `bin\dlss`, `bin\streamline` and `bin\D3D12`. Newer files already there are kept. Versions can be changed with `-DlssVersion`, `-StreamlineVersion`, `-AgilityVersion`.
- **`Play-TUNED-SeriesX-Gamepad-Xbox.bat`**: the settings the fork was tuned with. Its first start copies `profile\settings.ini` and `profile\menu_style.ini` to `data\<title>\settings-tuned.ini` / `menu_style-tuned.ini` (`LARP_SETTINGS_SET=tuned`, `LARP_PROFILE_DIR=profile`), and it sets Streamline, depth of field off, `LARP_MIP_BIAS=auto-soft`, `LARP_QUAD_PREWARM=1`, `LARP_TRIGGER_LIFT=0.15`, and `LARP_EVEN_PACING=1` (frames start evenly spaced, so a late frame is not followed by a rushed one that frame generation shows as judder). When the profile changes in a new version of the fork, it replaces `settings-tuned.ini` once and keeps the old one as `settings-tuned.ini.before-<date>`. Every value is listed in the main README.
- **`7-Play-Shared-Pool-Test.bat`**: a test. Starts the launcher with the game's temporary render targets sharing memory as on the console (`LARP_ALIAS_SHARE=1`), about 2 GB less video memory on a 16 GB card, and the GPU's time by pass in the log (`LARP_CARD_TIMES=1`). For a card whose far textures blur when other programs hold part of its memory.
- **`8-Perf-Advisor.bat`**: optional. A small window beside the game that shows fps, GPU load, video memory and stutter, and says which setting to raise or lower for the scene you are in. It only reads the log (`logs\`), so it does not slow the game. Needs Python 3 for Windows.
- **`Play-LARPCITY-DEFAULTS-SeriesX-Gamepad-Xbox.bat`**: LarpCity's defaults in `settings-larpcity.ini`, with Streamline pacing only.
- `flight.example.ini`: the yoke / throttle quadrant map; copy it to `Larp\flight.ini` and edit it.

NVIDIA App settings for `larp.exe`: see the main README (required: DLSS Override - Model Presets with Frame Generation preset B, and V-Sync On).

## Optional: External MFG Unlocker (RTX 20/30)

RTX 40 (Ada) and RTX 50 (Blackwell) GPUs use `larp`'s built-in MFG unlocker (`LARP_MFG_UNLOCKER=1` or `F10` -> **MFG Unlocker**) without any external DLL.

If you use a third-party `MFGUnlocker.dll` or `winmm.dll` (for example on RTX 20/30 alongside NVIDIA Streamline DLLs in `bin\streamline\`):

1. **Auto-discovery (recommended):** Place `MFGUnlocker.dll` or `winmm.dll` in `Larp\mfg\`, `Larp\bin\mfg\`, or `%LOCALAPPDATA%\larp\mfg-unlocker\`, and enable `LARP_MFG_UNLOCKER=1` (or `F10` -> **MFG Unlocker**).
2. **Custom folder via `LARP_MFG_UNLOCKER_DLL`:** If you place the DLL at `Larp\bin\mfg-unlocker\MFGUnlocker.dll`, use a launcher-relative path rather than a hardcoded drive letter:
   - In `user.ps1` in the `Larp` folder (copy `user.example.ps1` to make it; updates keep it, while they replace `bin\launch.ps1`):
     ```powershell
     $env:LARP_MFG_UNLOCKER = '1'
     $env:LARP_MFG_UNLOCKER_DLL = Join-Path $bin 'mfg-unlocker\MFGUnlocker.dll'
     ```
   - In any `.bat` launcher from this folder (before `pushd "%LARP_ROOT%"`):
     ```bat
     set "LARP_MFG_UNLOCKER=1"
     set "LARP_MFG_UNLOCKER_DLL=%LARP_ROOT%\bin\mfg-unlocker\MFGUnlocker.dll"
     ```

> [!NOTE]
> On RTX 20/30, an external unlocker's NGX detours can break DLSS SuperSampling (`0xBAD00004`, `#818`/`#1080`) while Streamline Frame Generation continues to work; see [docs/environment-variables.md](../environment-variables.md) for details.
