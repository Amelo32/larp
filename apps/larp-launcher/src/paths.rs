//! Where everything is: the Larp folder (the launcher's own folder, or its parent when
//! it is started from a subfolder), the game folder (`game-dir.txt`), data, logs.

use std::path::{Path, PathBuf};

/// The title's data folder name (the game's title id).
pub const TITLE: &str = "7952987A";

#[derive(Clone, Debug)]
pub struct Paths {
    pub root: PathBuf,
}

impl Paths {
    pub fn find() -> Paths {
        let exe = std::env::current_exe().ok();
        let dir = exe
            .as_deref()
            .and_then(Path::parent)
            .map(Path::to_owned)
            .unwrap_or_else(|| PathBuf::from("."));
        if let Some(root) = std::env::var_os("LARP_LAUNCHER_ROOT") {
            return Paths {
                root: PathBuf::from(root),
            };
        }
        for candidate in [dir.clone(), dir.join(".."), dir.join("..").join("..")] {
            if candidate.join("bin").join("larp.exe").is_file() {
                return Paths {
                    root: candidate
                        .canonicalize()
                        .map(strip_verbatim)
                        .unwrap_or(candidate),
                };
            }
        }
        Paths { root: dir }
    }

    pub fn bin(&self) -> PathBuf {
        self.root.join("bin")
    }
    pub fn larp_exe(&self) -> PathBuf {
        self.bin().join("larp.exe")
    }
    /// The launcher's own files (`launcher.ini`, the tuning baseline): always `data\`, so the
    /// launcher finds them before it has read `env.ini`.
    pub fn data(&self) -> PathBuf {
        self.root.join("data")
    }
    /// The game's data folder (`LARP_DATA_DIR`): `env.ini`'s, else `data\`.
    pub fn game_data(&self) -> PathBuf {
        self.user_dir("LARP_DATA_DIR").unwrap_or_else(|| self.data())
    }
    /// The game's cache folder (`LARP_CACHE_DIR`): `env.ini`'s, else `cache\`.
    pub fn cache(&self) -> PathBuf {
        self.user_dir("LARP_CACHE_DIR").unwrap_or_else(|| self.root.join("cache"))
    }
    /// The player's own variables, `env.ini` then `user.env` in the Larp folder (a later line
    /// wins). Updates never write these files, so the values stay across updates and resets.
    pub fn user_env(&self) -> Vec<(String, String)> {
        ["env.ini", "user.env"]
            .iter()
            .filter_map(|f| std::fs::read(self.root.join(f)).ok())
            .flat_map(|bytes| parse_env(&String::from_utf8_lossy(&bytes)))
            .collect()
    }
    /// Folder variable `name` from [`Self::user_env`], read as larp.exe reads it (quotes and
    /// spaces dropped, empty as unset); a relative one is under the Larp folder, where the game
    /// starts.
    fn user_dir(&self, name: &str) -> Option<PathBuf> {
        let value = self.user_env().into_iter().rev().find(|(k, _)| k == name)?.1;
        let dir = larp_core::config::env_path_value(std::ffi::OsStr::new(&value))?;
        Some(if dir.is_absolute() { dir } else { self.root.join(dir) })
    }
    pub fn logs(&self) -> PathBuf {
        self.root.join("logs")
    }
    /// The mod SDK's mods (`LARP_MOD_SDK`): `mods\sdk\*.dll`.
    pub fn sdk_mods(&self) -> PathBuf {
        self.root.join("mods").join("sdk")
    }
    /// A tuning baseline imported in the Updates tab (else the built-in one).
    pub fn baseline_file(&self) -> PathBuf {
        self.data().join("tuning-baseline.ini")
    }
    /// Performance reports and their history.
    pub fn reports(&self) -> PathBuf {
        self.root.join("reports")
    }
    pub fn scripts(&self) -> PathBuf {
        self.root.join("scripts")
    }
    pub fn profile(&self) -> PathBuf {
        self.root.join("profile")
    }
    /// The title's saves and `settings.ini`, in the game's data folder.
    pub fn title_data(&self) -> PathBuf {
        self.game_data().join(TITLE)
    }
    pub fn settings_ini(&self) -> PathBuf {
        self.title_data().join("settings.ini")
    }
    pub fn config_file(&self) -> PathBuf {
        self.data().join("launcher.ini")
    }
    pub fn game_dir_file(&self) -> PathBuf {
        self.root.join("game-dir.txt")
    }
    /// The setup script that downloads NVIDIA's and Microsoft's files: in `scripts\`, or
    /// beside the launcher in an older layout.
    pub fn setup_script(&self) -> Option<PathBuf> {
        [
            self.scripts().join("setup-required-files.ps1"),
            self.root.join("setup-required-files.ps1"),
        ]
        .into_iter()
        .find(|p| p.is_file())
    }

    /// The game folder from `game-dir.txt` (as the batch launchers read it).
    pub fn game_dir(&self) -> Option<PathBuf> {
        let text = std::fs::read(self.game_dir_file()).ok()?;
        let text = String::from_utf8_lossy(text.strip_prefix(b"\xef\xbb\xbf").unwrap_or(&text))
            .into_owned();
        let line = text
            .lines()
            .next()?
            .trim()
            .trim_matches('"')
            .trim_end_matches(['\\', '/']);
        (!line.is_empty()).then(|| PathBuf::from(line))
    }

    pub fn set_game_dir(&self, dir: &Path) -> std::io::Result<()> {
        std::fs::write(self.game_dir_file(), format!("{}\r\n", dir.display()))
    }

    pub fn game_exe(&self) -> Option<PathBuf> {
        self.game_dir().map(|d| d.join("game_scarlett_master.exe"))
    }
}

/// `\\?\G:\...` (from `canonicalize`) as `G:\...`.
fn strip_verbatim(p: PathBuf) -> PathBuf {
    let s = p.to_string_lossy();
    match s.strip_prefix(r"\\?\") {
        Some(rest) if !rest.starts_with("UNC\\") => PathBuf::from(rest),
        _ => p,
    }
}

/// `NAME=value` lines of an `env.ini`: only `LARP_*` names (upper-cased, as Windows names are
/// not case-sensitive), `#` / `;` comment lines and `[sections]` skipped, spaces around the name
/// and value dropped.
fn parse_env(text: &str) -> Vec<(String, String)> {
    text.trim_start_matches('\u{feff}')
        .lines()
        .filter_map(|line| {
            let line = line.trim();
            if line.starts_with(['#', ';', '[']) {
                return None;
            }
            let (k, v) = line.split_once('=')?;
            let k = k.trim().to_ascii_uppercase();
            let ok = k.len() > "LARP_".len()
                && k.starts_with("LARP_")
                && k.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_');
            ok.then(|| (k, v.trim().to_owned()))
        })
        .collect()
}

/// What a folder needs to be the game's: the executable and the shader archive.
pub fn game_dir_problem(dir: &Path) -> Option<String> {
    if !dir.join("game_scarlett_master.exe").is_file() {
        return Some("game_scarlett_master.exe is not in this folder".into());
    }
    if !dir.join("shaders.rpf").is_file() {
        return Some("shaders.rpf is missing: the game files look incomplete".into());
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Issue 24: with the data folder moved in `env.ini`, the launcher's tuning (`settings.ini`)
    /// and saves are where the game reads them; the launcher's own `launcher.ini` stays in
    /// `data\`. A relative folder is under the Larp folder, where the game starts.
    #[test]
    fn the_title_data_follows_the_data_folder_in_env_ini() {
        let dir = std::env::temp_dir().join(format!("larp-launcher-paths-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let p = Paths { root: dir.clone() };
        assert_eq!(p.settings_ini(), dir.join("data").join(TITLE).join("settings.ini"));

        std::fs::write(dir.join("env.ini"), "LARP_DATA_DIR=\"E:\\Larp Data\"\nLARP_CACHE_DIR=my-cache\n").unwrap();
        assert_eq!(p.settings_ini(), Path::new(r"E:\Larp Data").join(TITLE).join("settings.ini"));
        assert_eq!(p.cache(), dir.join("my-cache"));
        assert_eq!(p.config_file(), dir.join("data").join("launcher.ini"));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
