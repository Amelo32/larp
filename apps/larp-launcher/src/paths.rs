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
    pub fn data(&self) -> PathBuf {
        self.root.join("data")
    }
    pub fn cache(&self) -> PathBuf {
        self.root.join("cache")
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
    pub fn title_data(&self) -> PathBuf {
        self.data().join(TITLE)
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
