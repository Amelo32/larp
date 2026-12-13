//! Ultrawide and any-resolution support, built into larp.
//!
//! This is VI-Ultrawide v0.1.11 by outcome (<https://github.com/outcome/VI-Ultrawide>, commit
//! a72b841, MIT License: `LICENSE`), vendored as a library instead of a drop-in `dxgi.dll`, the way
//! VODKA built in v0.1.9: `options`, `patches`, `tiles` and `window` are its code, unchanged apart
//! from where `uw-options.ini` lives ([`sys::dll_dir`] returns the folder given to [`start`]) and
//! the patcher skipping larp.exe's own image. Its `dxgi.dll` proxy, Wine check and test pad are
//! left out. [`start`] does what its `DllMain` did.
//!
//! With larp's own `resolution` set (anything but `default`), larp does the ultrawide output
//! itself and VI-Ultrawide steps aside (upstream v0.1.10): leave it at `default` to use this.
//! Thanks to outcome for the mod.
#![allow(unsafe_code, clippy::all, unused_parens)]
mod options;
mod patches;

pub use patches::{PAGE_POOL_BLOCK, PAGE_POOL_BLOCK_LEN, rewritten_page_pool};
mod sys;
mod tiles;
mod window;

use std::path::PathBuf;

use sys::{SetEnvironmentVariableW, wide};

fn set_env(k: &str, v: &str) {
    unsafe { SetEnvironmentVariableW(wide(k).as_ptr(), wide(v).as_ptr()) };
}

/// What [`start`] did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Started {
    /// The resolution the title is patched for, when one is set (res_x/res_y or auto_res).
    pub res: Option<(u32, u32)>,
    /// True when any memory patch was asked for (and the patcher thread started).
    pub patching: bool,
    /// The options file.
    pub ini: PathBuf,
}

/// Reads `uw-options.ini` in `dir` (created there on first start) and starts the patcher and
/// the borderless watcher it asks for. `game_dir` is the title's folder, for the version check
/// (its `MicrosoftGame.Config`). Call once, before the title is mapped.
pub fn start(dir: PathBuf, game_dir: Option<PathBuf>) -> Started {
    let _ = std::fs::create_dir_all(&dir);
    let _ = sys::DIR.set(dir.clone());
    if let Some(game) = game_dir
        && std::env::var_os("VICTORY_GAME_DIR").is_none()
    {
        set_env("VICTORY_GAME_DIR", &game.to_string_lossy());
    }
    patches::restore_exe();
    let o = options::options();
    if let Some((w, h)) = o.res {
        set_env("VICTORY_DISPLAY_MODE", &format!("{w}x{h}"));
        set_env("VICTORY_NATIVE_1440P", "0");
        set_env("VICTORY_RENDER_1080P", "0");
    }
    if o.disable_upscaling == options::DisableUpscaling::Full {
        for var in ["VICTORY_FSR_4K", "VICTORY_FSR_PATH", "VICTORY_DLSS"] {
            set_env(var, "0");
        }
    }
    if o.disable_upscaling != options::DisableUpscaling::Off {
        set_env("VICTORY_RENDER_SCALE", "1");
    }
    let patching = patches::wanted(&o);
    if patching {
        set_env("VICTORY_NO_UW", "1");
        let o2 = o.clone();
        std::thread::spawn(move || patches::memory_patcher(o2));
    }
    if o.borderless != options::Borderless::Off {
        let (mode, res) = (o.borderless, o.res);
        std::thread::spawn(move || window::borderless_watcher(mode, res));
    }
    Started { res: o.res, patching, ini: dir.join(options::INI_NAME) }
}
