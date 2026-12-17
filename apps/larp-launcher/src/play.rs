//! Starting the game: `bin\larp.exe run <game> --console <x|s> --execute` with the fork's
//! tuned environment (what the batch launchers set), its output written to `logs\`.

use std::os::windows::process::CommandExt;
use std::process::{Child, Command, Stdio};

use crate::config::{Config, Console, Controls};
use crate::hw::Hardware;
use crate::paths::Paths;

/// The variables the game starts with, by the player's choices and this PC.
pub fn environment(p: &Paths, cfg: &Config, hw: &Hardware) -> Vec<(&'static str, String)> {
    let path = |sub: &std::path::Path| sub.display().to_string();
    let mut env: Vec<(&'static str, String)> = vec![
        ("LARP_CACHE_DIR", path(&p.cache())),
        ("LARP_DATA_DIR", path(&p.data())),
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

const MB_BEGIN: &str = "# LarpLauncher: begin (written before each Play; change these in LarpLauncher)";
const MB_END: &str = "# LarpLauncher: end";

/// The lines LarpLauncher gives larp-more-better's `env.ini` for `cfg`: VI-Ultrawide on with
/// larp's own resolution taken away (it steps aside for it), and the render size as a part of the
/// output (`LARP_UPSCALER_SCALE`, which larp-more-better reads as 0.33 to 1).
pub fn more_better_env(cfg: &Config) -> Vec<String> {
    let mut lines = Vec::new();
    if cfg.mb_ultrawide {
        lines.push("LARP_ULTRAWIDE = 1".to_owned());
        lines.push("LARP_RESOLUTION =".to_owned());
    }
    if let Some(p) = cfg.mb_upscale {
        lines.push(format!("LARP_UPSCALER_SCALE = {:.2}", f64::from(p.clamp(33, 100)) / 100.0));
    }
    lines
}

/// `text` (an `env.ini`) with LarpLauncher's block replaced by `lines` (none when empty); the
/// player's own lines kept as they are.
pub fn with_managed_block(text: &str, lines: &[String]) -> String {
    let mut out = Vec::new();
    let mut inside = false;
    for l in text.lines() {
        if l.trim() == MB_BEGIN {
            inside = true;
            continue;
        }
        if inside {
            if l.trim() == MB_END {
                inside = false;
            }
            continue;
        }
        out.push(l.to_owned());
    }
    while out.last().is_some_and(|l| l.trim().is_empty()) {
        out.pop();
    }
    if !lines.is_empty() {
        out.push(MB_BEGIN.to_owned());
        out.extend(lines.iter().cloned());
        out.push(MB_END.to_owned());
    }
    if out.is_empty() { String::new() } else { out.join("\r\n") + "\r\n" }
}

/// Before larp-more-better starts from LarpLauncher (its install in `dir`): its `env.ini` block,
/// VI-Ultrawide's size, and with ultrawide on its own `resolution` set to `default` in its game
/// settings (VI-Ultrawide steps aside for any other).
pub fn prepare_more_better(dir: &std::path::Path, cfg: &Config) -> Result<(), String> {
    let env = dir.join("env.ini");
    let text = std::fs::read_to_string(&env).unwrap_or_default();
    std::fs::write(&env, with_managed_block(&text, &more_better_env(cfg))).map_err(|e| format!("{}: {e}", env.display()))?;
    if cfg.mb_ultrawide {
        set_ultrawide_size_in(dir, cfg.mb_ultrawide_size);
        let ini = dir.join("data").join(crate::paths::TITLE).join("settings.ini");
        if let Ok(s) = std::fs::read_to_string(&ini) {
            let changed: Vec<String> = s
                .lines()
                .map(|l| match l.split_once('=') {
                    Some((k, v)) if k.trim() == "resolution" && v.trim() != "default" => "resolution = default".to_owned(),
                    _ => l.to_owned(),
                })
                .collect();
            let changed = changed.join("\r\n") + "\r\n";
            if changed.replace("\r\n", "\n") != s.replace("\r\n", "\n") {
                std::fs::write(&ini, changed).map_err(|e| format!("{}: {e}", ini.display()))?;
            }
        }
    }
    Ok(())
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
    for dir in [p.cache(), p.data(), p.logs(), p.root.join("mods")] {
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
mod more_better_tests {
    use super::*;

    #[test]
    fn the_managed_block_is_replaced_and_the_players_lines_kept() {
        let cfg = Config { mb_ultrawide: true, mb_upscale: Some(77), ..Config::default() };
        let lines = more_better_env(&cfg);
        assert_eq!(lines, ["LARP_ULTRAWIDE = 1", "LARP_RESOLUTION =", "LARP_UPSCALER_SCALE = 0.77"]);
        let first = with_managed_block("# mine\r\nLARP_DLSS_REACTIVE = 1\r\n", &lines);
        assert!(first.starts_with("# mine\r\nLARP_DLSS_REACTIVE = 1\r\n# LarpLauncher: begin"));
        // Written again with other choices: one block, the player's lines untouched.
        let none = more_better_env(&Config::default());
        assert!(none.is_empty());
        let again = with_managed_block(&first, &none);
        assert_eq!(again, "# mine\r\nLARP_DLSS_REACTIVE = 1\r\n");
        let twice = with_managed_block(&with_managed_block(&first, &lines), &lines);
        assert_eq!(twice.matches("LarpLauncher: begin").count(), 1);
    }

    #[test]
    fn ultrawide_sets_larp_more_betters_own_resolution_to_default() {
        let dir = std::env::temp_dir().join(format!("larp-mb-prep-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let data = dir.join("data").join(crate::paths::TITLE);
        std::fs::create_dir_all(&data).unwrap();
        std::fs::write(data.join("settings.ini"), "[picture]\r\nresolution = 3440x1440\r\nupscaler_mode = quality\r\n").unwrap();
        let cfg = Config { mb_ultrawide: true, mb_ultrawide_size: Some((5160, 2160)), ..Config::default() };
        prepare_more_better(&dir, &cfg).unwrap();
        let s = std::fs::read_to_string(data.join("settings.ini")).unwrap();
        assert!(s.contains("resolution = default") && s.contains("upscaler_mode = quality"), "{s}");
        let uw = std::fs::read_to_string(dir.join("ultrawide").join("uw-options.ini")).unwrap();
        assert!(uw.contains("res_x = 5160") && uw.contains("res_y = 2160"), "{uw}");
        assert!(std::fs::read_to_string(dir.join("env.ini")).unwrap().contains("LARP_ULTRAWIDE = 1"));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
