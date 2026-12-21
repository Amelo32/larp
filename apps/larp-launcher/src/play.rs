//! Starting the game: `bin\larp.exe run <game> --console <x|s> --execute` with the fork's
//! tuned environment (what the batch launchers set), its output written to `logs\`.

use std::os::windows::process::CommandExt;
use std::process::{Child, Command, Stdio};

use crate::config::{Config, Console, Controls};
use crate::hw::Hardware;
use crate::paths::Paths;

/// The variables the game starts with, by the player's choices and this PC, then the player's
/// own from `env.ini` / `user.env` ([`Paths::user_env`]), which take the place of the launcher's.
pub fn environment(p: &Paths, cfg: &Config, hw: &Hardware) -> Vec<(String, String)> {
    let path = |sub: &std::path::Path| sub.display().to_string();
    let mut env: Vec<(&'static str, String)> = vec![
        ("LARP_CACHE_DIR", path(&p.cache())),
        ("LARP_DATA_DIR", path(&p.game_data())),
        ("LARP_DLSS_PATH", path(&p.bin().join("dlss"))),
        ("LARP_FSR_PATH", path(&p.bin().join("fsr"))),
        ("LARP_SHADER_REPLACE", path(&p.bin().join("shader-replace"))),
        ("LARP_DISPLAY_MODE", "borderless".into()),
        // The fork's picture: no depth of field or heat haze, sharper textures under the
        // upscaler, the fade-in pipelines prepared ahead, frames begun evenly.
        ("LARP_DEPTH_OF_FIELD", "0".into()),
        ("LARP_HEAT_HAZE", "0".into()),
        ("LARP_MIP_BIAS", "auto-soft".into()),
        ("LARP_QUAD_PREWARM", "1".into()),
        ("LARP_EVEN_PACING", "1".into()),
        // The F9 panel's figures to the log every 2 s, for the launcher's live panel.
        ("LARP_PERF_LOG", "1".into()),
        // Pipeline compiling threads: each takes about 0.5 GB while it works.
        (
            "LARP_PRELOAD_THREADS",
            if hw.ram_gb >= 24 && hw.threads >= 12 {
                "high"
            } else {
                "medium"
            }
            .into(),
        ),
    ];
    if cfg.ultrawide_on(hw.display) {
        // VI-Ultrawide by outcome, built into larp.exe (needs Resolution = default).
        env.push(("LARP_ULTRAWIDE", "1".into()));
    }
    if cfg.mods_sdk {
        // The mod SDK: mods from mods\sdk\ (larp's old loader keeps plain mods\).
        env.push(("LARP_MOD_SDK", "1".into()));
    }
    if let Some(dir) = p.game_dir() {
        env.push(("LARP_GAME_DIR", path(&dir)));
    }
    if hw.vendor == crate::hw::Vendor::Nvidia {
        env.push(("LARP_FG_BACKEND", "streamline".into()));
    }
    match cfg.controls {
        Controls::Xbox => {
            env.extend([
                ("LARP_CONTROLS", "pad".into()),
                ("LARP_PROMPTS", "xbox".into()),
                ("LARP_KEYBOARD_DRIVING", "0".into()),
                ("LARP_TRIGGER_LIFT", "0.15".into()),
            ]);
        }
        Controls::PlayStation => {
            env.extend([
                ("LARP_CONTROLS", "pad".into()),
                ("LARP_PROMPTS", "playstation".into()),
                ("LARP_DS_TRIGGERS", "1".into()),
                ("LARP_KEYBOARD_DRIVING", "0".into()),
                ("LARP_TRIGGER_LIFT", "0.15".into()),
            ]);
        }
        Controls::Keyboard => {
            env.extend([
                ("LARP_CONTROLS", "mnk".into()),
                ("LARP_PROMPTS", "keys".into()),
                ("LARP_MOUSE_CAMERA", "direct".into()),
                ("LARP_KEYBOARD_DRIVING", "1".into()),
                ("LARP_VEHICLE_AUTO_CENTER", "0".into()),
            ]);
        }
    }
    let mut env: Vec<(String, String)> = env.into_iter().map(|(k, v)| (k.to_owned(), v)).collect();
    // Each of the player's names once, its last value, in place of the launcher's.
    for (k, v) in p.user_env() {
        env.retain(|(o, _)| *o != k);
        env.push((k, v));
    }
    env
}

/// VI-Ultrawide's output size: `Some` writes `res_x`/`res_y` into `ultrawide\uw-options.ini`
/// (any size, a DSR/DLDSR one included), `None` empties them so its automatic resolution takes
/// the desktop's size. The rest of the file is left as it is (VI-Ultrawide fills in what is missing).
pub fn set_ultrawide_size(p: &Paths, size: Option<(u32, u32)>) {
    set_ultrawide_size_in(&p.root, size)
}

/// [`set_ultrawide_size`] for the install in `root` (LarpCity's or larp-more-better's).
pub fn set_ultrawide_size_in(root: &std::path::Path, size: Option<(u32, u32)>) {
    let ini = root.join("ultrawide").join("uw-options.ini");
    let text = std::fs::read_to_string(&ini).unwrap_or_default();
    let mut lines: Vec<String> = text
        .lines()
        .filter(|l| {
            !l.split_once('=')
                .is_some_and(|(k, _)| matches!(k.trim(), "res_x" | "res_y"))
        })
        .map(str::to_owned)
        .collect();
    match size {
        Some((w, h)) => {
            lines.push(format!("res_x = {w}"));
            lines.push(format!("res_y = {h}"));
        }
        None => {
            lines.push("res_x =".into());
            lines.push("res_y =".into());
        }
    }
    if let Some(dir) = ini.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let _ = std::fs::write(&ini, lines.join("\r\n") + "\r\n");
}

/// Starts the game; returns the child and its log file.
pub fn start(
    p: &Paths,
    cfg: &Config,
    hw: &Hardware,
) -> Result<(Child, std::path::PathBuf), String> {
    let exe = p.game_exe().ok_or("choose the game folder first (Setup)")?;
    if !exe.is_file() {
        return Err(format!(
            "{} not found: check the game folder (Setup)",
            exe.display()
        ));
    }
    if crate::util::process_running("larp.exe") {
        return Err("the game is already running".into());
    }
    for dir in [p.cache(), p.data(), p.game_data(), p.logs(), p.root.join("mods")] {
        let _ = std::fs::create_dir_all(dir);
    }
    let console = match cfg.console {
        Console::SeriesX => "series-x",
        Console::SeriesS => "series-s",
    };
    let log = p.logs().join(format!(
        "larp-launcher-{console}-{}.log",
        crate::util::stamp()
    ));
    let file = std::fs::File::create(&log).map_err(|e| format!("{}: {e}", log.display()))?;
    let err = file.try_clone().map_err(|e| e.to_string())?;
    let mut cmd = Command::new(p.larp_exe());
    cmd.args(["run"])
        .arg(&exe)
        .args(["--console", console, "--execute"]);
    cmd.current_dir(&p.root)
        .stdin(Stdio::null())
        .stdout(Stdio::from(file))
        .stderr(Stdio::from(err))
        .creation_flags(crate::util::CREATE_NO_WINDOW | crate::util::NORMAL_PRIORITY_CLASS);
    for (k, v) in environment(p, cfg, hw) {
        cmd.env(k, v);
    }
    if cfg.ultrawide_on(hw.display) {
        set_ultrawide_size(p, cfg.ultrawide_size);
    }
    let child = cmd
        .spawn()
        .map_err(|e| format!("could not start larp.exe: {e}"))?;
    Ok((child, log))
}


#[cfg(test)]
mod tests {
    use super::*;
    use crate::hw::Vendor;

    fn hw() -> Hardware {
        Hardware {
            gpu: "test".into(),
            vendor: Vendor::Nvidia,
            vram_mb: 16384,
            ram_gb: 32,
            threads: 16,
            cpu: "test".into(),
            display: (2560, 1440),
        }
    }

    fn root(name: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("larp-launcher-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn get<'a>(env: &'a [(String, String)], name: &str) -> Vec<&'a str> {
        env.iter().filter(|(k, _)| k == name).map(|(_, v)| v.as_str()).collect()
    }

    /// Issue 24: the game's cache and data folders set in `env.ini` are the ones it starts with,
    /// not the launcher's own `cache\` and `data\`.
    #[test]
    fn env_ini_folders_and_variables_take_the_place_of_the_launchers() {
        let dir = root("envini");
        std::fs::write(
            dir.join("env.ini"),
            "\u{feff}# my folders\r\n; another comment\r\n[larp]\r\nLARP_CACHE_DIR = \"D:\\Larp Cache\"\r\nlarp_data_dir=E:\\LarpData\r\nPATH=C:\\nope\r\nLARP_PROMPTS=keys\r\n",
        )
        .unwrap();
        let p = Paths { root: dir.clone() };
        let env = environment(&p, &Config::default(), &hw());
        assert_eq!(get(&env, "LARP_CACHE_DIR"), ["\"D:\\Larp Cache\""]);
        assert_eq!(get(&env, "LARP_DATA_DIR"), ["E:\\LarpData"]);
        // A launcher value the file does not name stays; one it names is replaced, once.
        assert_eq!(get(&env, "LARP_DISPLAY_MODE"), ["borderless"]);
        assert_eq!(get(&env, "LARP_PROMPTS"), ["keys"]);
        assert!(get(&env, "PATH").is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Positive control for the test above: no `env.ini`, the install's own folders.
    #[test]
    fn without_env_ini_the_game_uses_the_install_folders() {
        let dir = root("noenv");
        let p = Paths { root: dir.clone() };
        let env = environment(&p, &Config::default(), &hw());
        assert_eq!(get(&env, "LARP_CACHE_DIR"), [dir.join("cache").display().to_string()]);
        assert_eq!(get(&env, "LARP_DATA_DIR"), [dir.join("data").display().to_string()]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// `user.env` is read after `env.ini`: its line wins.
    #[test]
    fn user_env_is_read_after_env_ini() {
        let dir = root("userenv");
        std::fs::write(dir.join("env.ini"), "LARP_DATA_DIR=E:\\One\n").unwrap();
        std::fs::write(dir.join("user.env"), "LARP_DATA_DIR=F:\\Two\n").unwrap();
        let p = Paths { root: dir.clone() };
        let env = environment(&p, &Config::default(), &hw());
        assert_eq!(get(&env, "LARP_DATA_DIR"), ["F:\\Two"]);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
