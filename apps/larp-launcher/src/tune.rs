//! Settings tuned to this PC: a steady 30 fps (the frame-rate cap) with the clearest picture
//! the card allows, and the edits to `settings.ini` that apply them.
//!
//! The model starts from a measured point: an RTX 5080 at 3440x1440 in the city, with the
//! upscaler at 67%, ray-traced sun shadows medium, reflections and lighting high, was 89% busy
//! and dropped below 30 fps. About three quarters of the frame scales with the render size and
//! the rest with the output; a card's time scales with its speed against that card
//! ([`gpu_score`]). The render size is the largest that keeps the city at [`TARGET_BUSY`], a
//! conservative load that leaves the heaviest streets room for a steady 30, and what is left
//! over or missing moves the ray-traced shadows, reflections and lighting first. Video memory
//! picks the texture settings, the card's family the upscaler, Ray Reconstruction and frame
//! generation. [`refine`] then corrects the render size from the player's own city play, and
//! the correction becomes the tuned value ([`plan`]'s `adjusted`).

use crate::advisor::CityVerdict;
use crate::hw::{Hardware, Vendor};

/// The measured point: an RTX 5080, 3440x1440 output, 67% render size, 89% busy in the city.
const REF_OUT_MP: f64 = 3440.0 * 1440.0 / 1e6;
const REF_PCT: f64 = 0.67;
const REF_BUSY: f64 = 89.0;
/// The share of the frame that scales with the render size (the rest with the output).
const RENDER_SHARE: f64 = 0.75;
/// The GPU load the tuning aims for in the city: conservative, so the heaviest streets keep a
/// steady 30 fps.
pub const TARGET_BUSY: f64 = 78.0;
pub const LADDER: [u32; 9] = [50, 55, 58, 61, 63, 65, 67, 71, 77];

/// The card's speed against the reference that a measured city load gives (the model of
/// [`pct_for`] the other way): `busy` percent at render size `pct` and output `out_mp`, with
/// quality settings of cost `quality` and frame generation's own cost `fg_cost` taken out.
pub fn speed_from(busy: f64, out_mp: f64, pct: f64, quality: f64, fg_cost: f64) -> Option<f64> {
    if busy <= 1.0 || out_mp <= 0.0 || pct <= 0.0 {
        return None;
    }
    let r = out_mp / REF_OUT_MP;
    let work = (1.0 - RENDER_SHARE) * r + RENDER_SHARE * r * (pct / 100.0 / REF_PCT).powi(2);
    Some(REF_BUSY * work / (busy * quality * fg_cost))
}

/// The cost of a combination of ray-traced sun shadows, reflections and lighting, as the
/// tuning weighs it (1.0: medium, high, high).
pub fn quality_cost(rt: &str, refl: &str, light: &str) -> f64 {
    let rank = |v: &str| match v {
        "low" | "default" | "off" => 0.0_f64,
        "medium" => 1.0,
        "high" => 2.0,
        "ultra" => 3.0,
        _ => 1.0,
    };
    // Each step above the tuned combination costs about 5% of the frame, each below saves it.
    let steps = (rank(rt) - 1.0) + (rank(refl) - 2.0) + (rank(light) - 2.0);
    (1.0_f64 - 0.05 * steps).clamp(0.6, 1.4)
}

/// Frame generation's share of the frame, as the tuning weighs it.
pub fn fg_cost(frame_generation: &str) -> f64 {
    match frame_generation {
        "3x" | "4x" | "5x" | "6x" => 1.0,
        "2x" => 0.97,
        _ => 0.95,
    }
}

/// The render size (percent) at which a card of `speed` (against the reference, frame
/// generation's cost in) is `target` busy at an output of `out_mp`; `quality` above 1 is
/// cheaper quality settings, below 1 dearer.
fn pct_for(speed: f64, out_mp: f64, quality: f64, target: f64) -> f64 {
    let r = out_mp / REF_OUT_MP;
    let need = target * speed * quality / REF_BUSY;
    let x = (need - (1.0 - RENDER_SHARE) * r) / (RENDER_SHARE * r);
    if x <= 0.0 {
        0.0
    } else {
        REF_PCT * x.sqrt() * 100.0
    }
}

#[derive(Clone, Debug)]
pub struct Line {
    pub key: &'static str,
    pub value: String,
    pub why: String,
}

#[derive(Clone, Debug, Default)]
pub struct Plan {
    pub lines: Vec<Line>,
    /// The render size the model gives for this PC, before any correction from play.
    pub estimate: u32,
    /// Whether the tuned render size is a correction from play.
    pub adjusted: bool,
    pub notes: Vec<String>,
    /// The GPU speed used, against an RTX 5080 (1.0).
    pub score: f64,
    pub resolution: (u32, u32),
    pub upscale: u32,
}

/// Speed against an RTX 5080 in this game's load (rasterisation and ray tracing), by name.
/// Laptop parts run at about 60% of the desktop part of the same name.
pub fn gpu_score(hw: &Hardware) -> Option<f64> {
    let name = hw.gpu.to_ascii_uppercase();
    const TABLE: &[(&str, f64)] = &[
        ("5090", 1.50),
        ("4090", 1.35),
        ("5080", 1.00),
        ("4080 SUPER", 0.92),
        ("4080", 0.88),
        ("5070 TI", 0.85),
        ("4070 TI SUPER", 0.75),
        ("3090 TI", 0.70),
        ("4070 TI", 0.68),
        ("5070", 0.65),
        ("3090", 0.62),
        ("3080 TI", 0.60),
        ("4070 SUPER", 0.60),
        ("3080", 0.52),
        ("4070", 0.52),
        ("5060 TI", 0.48),
        ("3070 TI", 0.42),
        ("4060 TI", 0.40),
        ("5060", 0.40),
        ("3070", 0.38),
        ("2080 TI", 0.36),
        ("3060 TI", 0.33),
        ("4060", 0.32),
        ("2080 SUPER", 0.30),
        ("2080", 0.28),
        ("2070 SUPER", 0.27),
        ("3060", 0.26),
        ("2070", 0.24),
        ("2060 SUPER", 0.22),
        ("2060", 0.18),
        ("3050", 0.15),
        ("9070 XT", 0.72),
        ("9070", 0.62),
        ("7900 XTX", 0.72),
        ("7900 XT", 0.62),
        ("7900 GRE", 0.52),
        ("7800 XT", 0.47),
        ("6950 XT", 0.46),
        ("6900 XT", 0.43),
        ("6800 XT", 0.41),
        ("7700 XT", 0.38),
        ("6800", 0.35),
        ("6750 XT", 0.31),
        ("6700 XT", 0.29),
        ("9060 XT", 0.36),
        ("7600", 0.25),
        ("6650 XT", 0.24),
        ("6600 XT", 0.23),
        ("6600", 0.20),
        ("B580", 0.26),
        ("B570", 0.22),
    ];
    let score = TABLE
        .iter()
        .find(|(tag, _)| name.contains(tag))
        .map(|&(_, s)| s)?;
    let laptop = name.contains("LAPTOP") || name.contains("MOBILE") || name.contains("MAX-Q");
    Some(if laptop { score * 0.6 } else { score })
}

/// The output size: the display's when the game has it, else the largest listed one that
/// fits the display with its shape (wide or 16:9).
pub fn resolution_for(display: (u32, u32)) -> (u32, u32) {
    const SIZES: [(u32, u32); 8] = [
        (3840, 2160),
        (5120, 1440),
        (3440, 1440),
        (3840, 1200),
        (2560, 1440),
        (1920, 1080),
        (1664, 936),
        (1280, 720),
    ];
    if SIZES.contains(&display) {
        return display;
    }
    let wide = display.0 as f64 / display.1.max(1) as f64 > 2.0;
    SIZES
        .into_iter()
        .filter(|&(w, h)| w <= display.0 && h <= display.1 && ((w as f64 / h as f64 > 2.0) == wide))
        .max_by_key(|&(w, h)| w * h)
        .unwrap_or((1920, 1080))
}

fn family_rtx(name: &str) -> Option<u32> {
    let up = name.to_ascii_uppercase();
    let rest = &up[up.find("RTX")? + 3..];
    let digits: String = rest
        .trim_start()
        .chars()
        .take_while(char::is_ascii_digit)
        .collect();
    digits.parse::<u32>().ok().map(|n| n / 1000)
}

fn step_down(pct: f64) -> u32 {
    LADDER
        .iter()
        .rev()
        .copied()
        .find(|&s| f64::from(s) <= pct + 0.5)
        .unwrap_or(LADDER[0])
}

/// The settings for this PC. `adjusted` is a render size corrected from the player's own play,
/// which then is the tuned one.
pub fn plan(hw: &Hardware, adjusted: Option<u32>) -> Plan {
    let mut p = Plan::default();
    let mut add = |key: &'static str, value: &str, why: &str| {
        p.lines.push(Line {
            key,
            value: value.into(),
            why: why.into(),
        })
    };
    let res = resolution_for(hw.display);
    let out_mp = f64::from(res.0) * f64::from(res.1) / 1e6;
    let known = gpu_score(hw);
    // Unknown card: guess from its memory (more memory, faster card, roughly).
    let score = known.unwrap_or(match hw.vram_mb {
        0..7000 => 0.18,
        7000..9000 => 0.30,
        9000..13500 => 0.50,
        _ => 0.75,
    });
    let rtx = if hw.vendor == Vendor::Nvidia {
        family_rtx(&hw.gpu)
    } else {
        None
    };
    // Frame generation costs GPU time of its own: 3x a little more than 2x.
    let fg_cost = match rtx {
        Some(5) => 1.0,
        Some(4) => 0.97,
        _ => 0.95,
    };
    let speed = score * fg_cost;
    // The render size at the target load with the tuned quality; the room it leaves (or the
    // shortfall) sets the shadows, reflections and lighting, and the size is worked out again
    // with them.
    let raw = pct_for(speed, out_mp, 1.0, TARGET_BUSY);
    let (rt, refl, light, ssro, dsss, quality) = if raw >= 77.0 {
        ("high", "high", "high", "4", "1", 0.90)
    } else if raw >= 58.0 {
        ("medium", "high", "high", "4", "1", 1.0)
    } else if raw >= 50.0 {
        ("medium", "medium", "medium", "4", "1", 1.15)
    } else {
        ("default", "medium", "medium", "2", "0", 1.30)
    };
    let estimate = step_down(pct_for(speed, out_mp, quality, TARGET_BUSY).clamp(50.0, 77.0));
    let upscale = adjusted
        .filter(|a| (33..=100).contains(a))
        .unwrap_or(estimate);
    p.estimate = estimate;
    p.adjusted = adjusted.is_some_and(|a| a != estimate);
    p.score = score;
    p.resolution = res;
    p.upscale = upscale;

    add(
        "resolution",
        &format!("{}x{}", res.0, res.1),
        "your display's size (the game's default is 3840x2160 whatever the screen)",
    );
    add(
        "frame_rate",
        "30",
        "the steady target: the game's clock follows the cap, and 30 leaves room for steady frames",
    );
    add(
        "sync_interval",
        "1",
        "the cap paces the frames, not the refresh",
    );
    match hw.vendor {
        Vendor::Nvidia if rtx.is_some() => {
            add("upscaler", "dlss", "NVIDIA DLSS");
            let rr = rtx != Some(2);
            add(
                "ray_reconstruction",
                if rr { "on" } else { "off" },
                if rr {
                    "cleaner ray-traced reflections and shadows"
                } else {
                    "costs too much on RTX 20 cards"
                },
            );
            add(
                "rr_preset",
                "F",
                "NVIDIA's default Ray Reconstruction model",
            );
            let fg = match rtx {
                Some(5) => "3x",
                Some(4) => "2x",
                _ => "off",
            };
            add(
                "frame_generation",
                fg,
                match fg {
                    "3x" => "30 game fps shown as 90 (RTX 50)",
                    "2x" => "30 game fps shown as 60 (RTX 40)",
                    _ => "DLSS frame generation needs an RTX 40 or 50 card",
                },
            );
            if fg != "off" {
                add("frame_generator", "dlss", "through NVIDIA Streamline");
            }
            add("reflex", "on", "lower input lag");
        }
        _ => {
            add("upscaler", "fsr", "AMD FSR (DLSS needs an NVIDIA RTX card)");
            add("ray_reconstruction", "off", "NVIDIA only");
            let fg = if hw.vendor == Vendor::Amd {
                "2x"
            } else {
                "off"
            };
            add("frame_generation", fg, "FSR frame generation");
            if fg != "off" {
                add("frame_generator", "fsr", "AMD FSR frame generation");
            }
        }
    }
    add(
        "upscaler_mode",
        &format!("{upscale}%"),
        &if p.adjusted {
            format!(
                "render size adjusted from your play (the estimate for this PC was {estimate}%), for about {TARGET_BUSY:.0}% GPU busy in the city"
            )
        } else {
            format!(
                "render size: the most this card holds at about {TARGET_BUSY:.0}% GPU busy in the city at {}x{} (an estimate; corrected after you play)",
                res.0, res.1
            )
        },
    );
    add(
        "upscaler_sharpening",
        "0.4",
        "some crispness back after upscaling",
    );
    add(
        "rt_directional_shadows",
        rt,
        "ray-traced sun shadows, as the card's room allows",
    );
    add(
        "reflection_quality",
        refl,
        "reflections on glass and wet roads",
    );
    add("lighting_quality", light, "lighting detail");
    add(
        "ssro_sample_count",
        ssro,
        "screen-space reflection and occlusion samples",
    );
    add(
        "directional_screen_space_shadow_quality",
        dsss,
        "contact shadows (ray-traced shadows draw most of them)",
    );
    add(
        "motion_blur",
        "off",
        "blur smears upscaling and frame generation",
    );
    add(
        "film_grain",
        "off",
        "grain fights the denoiser and the upscaler",
    );
    add("vignette", "off", "clean picture edges");
    add(
        "taa",
        "default",
        "DLSS/FSR replaces the game's own anti-aliasing",
    );
    add("sharpen_intensity", "default", "the game never reads it");
    // Video memory: textures (memory, not GPU time).
    let gb = hw.vram_mb as f64 / 1024.0;
    let (tda, streaming, upgrades, water) = if gb >= 13.5 {
        ("4", "high", "40", "512")
    } else if gb >= 9.0 {
        ("2", "high", "40", "512")
    } else if gb >= 7.0 {
        ("1.5", "medium", "20", "default")
    } else {
        ("1", "default", "10", "default")
    };
    add(
        "texture_distance_all",
        tda,
        "sharp textures farther away, as the card's memory allows",
    );
    add(
        "texture_streaming_quality",
        streaming,
        "streamed texture quality, as memory allows",
    );
    add(
        "texture_upgrades_a_frame",
        upgrades,
        "how fast sharp textures load in",
    );
    add(
        "water_reflection_res_y",
        water,
        "water reflection sharpness",
    );
    let mem = |key: &'static str, big: &str| {
        (
            key,
            if gb >= 13.5 {
                big.to_owned()
            } else {
                "default".to_owned()
            },
        )
    };
    for (key, value) in [
        mem("weapon_texture_limit", "ultra"),
        mem("hair_gpu_memory_budget", "ultra"),
        mem("imposter_quality", "high"),
    ] {
        add(key, &value, "memory-only upgrade on 16 GB cards");
    }
    if known.is_none() {
        p.notes.push(format!("\"{}\" is not in the speed table: the settings are a guess from its memory. Play a few minutes and use the Performance tab's suggestion.", hw.gpu));
    }
    if raw < 50.0 {
        p.notes.push(format!(
            "This card is short of a steady 30 fps at {}x{} even at 50%: a smaller resolution (1920x1080) helps most.",
            res.0, res.1
        ));
    }
    if hw.ram_gb > 0 && hw.ram_gb < 16 {
        p.notes.push(format!(
            "{} GB of RAM is below the 16 GB this game needs: expect stutter while it loads.",
            hw.ram_gb
        ));
    }
    p
}

/// A correction of the render size from the player's last city play with these settings: one
/// toward [`TARGET_BUSY`] when the card was over 84% busy or dropped frames, or under 70% busy.
pub fn refine(current_upscale: Option<u32>, city: &CityVerdict) -> Option<(u32, String)> {
    let cur = current_upscale?;
    let gpu = city.gpu?;
    if city.secs < 40.0 {
        return None;
    }
    // ~75% of the frame scales with the render pixels.
    let est = |pct: u32| {
        gpu * ((1.0 - RENDER_SHARE) + RENDER_SHARE * (f64::from(pct) / f64::from(cur)).powi(2))
    };
    if gpu > 84.0 || !city.holds {
        let below: Vec<u32> = LADDER.iter().copied().filter(|&s| s < cur).collect();
        let down = below
            .iter()
            .rev()
            .copied()
            .find(|&s| est(s) <= TARGET_BUSY + 2.0)
            .or_else(|| below.first().copied())?;
        Some((
            down,
            format!(
                "in the city the card was {gpu:.0}% busy{}: {cur}% → {down}% (about {:.0}% busy)",
                if city.holds {
                    ""
                } else {
                    " and dropped below 30 fps"
                },
                est(down)
            ),
        ))
    } else if gpu < 70.0 && city.holds {
        let up = LADDER
            .iter()
            .copied()
            .filter(|&s| s > cur)
            .take_while(|&s| est(s) <= TARGET_BUSY)
            .last()?;
        Some((
            up,
            format!(
                "in the city the card was only {gpu:.0}% busy: {cur}% → {up}% for a sharper picture (about {:.0}% busy)",
                est(up)
            ),
        ))
    } else {
        None
    }
}

// ---------------------------------------------------------------- settings.ini

/// `key = value` of a settings file.
pub fn read_value(text: &str, key: &str) -> Option<String> {
    text.lines().find_map(|l| {
        let (k, v) = l.split_once('=')?;
        (k.trim() == key).then(|| v.trim().to_owned())
    })
}

/// The text with each `key = value` line of `lines` set (keys not in the file are left out:
/// the template has every one).
pub fn set_values(text: &str, lines: &[(String, String)]) -> (String, Vec<String>) {
    let crlf = text.contains("\r\n");
    let mut missing: Vec<String> = lines.iter().map(|(k, _)| k.clone()).collect();
    let out: Vec<String> = text
        .lines()
        .map(|l| {
            if let Some((k, _)) = l.split_once('=') {
                let key = k.trim();
                if !l.trim_start().starts_with(';')
                    && let Some((_, v)) = lines.iter().find(|(lk, _)| lk == key)
                {
                    missing.retain(|m| m != key);
                    return format!("{key} = {v}");
                }
            }
            l.to_owned()
        })
        .collect();
    let nl = if crlf { "\r\n" } else { "\n" };
    (out.join(nl) + nl, missing)
}

/// Applies `lines` to the settings file (made from the profile's template when there is none),
/// keeping a backup of the file as it was. The game must not run.
pub fn apply(paths: &crate::paths::Paths, lines: &[(String, String)]) -> Result<String, String> {
    if crate::util::process_running("larp.exe") {
        return Err("close the game first: it reads settings.ini while it runs".into());
    }
    let file = paths.settings_ini();
    let text = match std::fs::read_to_string(&file) {
        Ok(t) => {
            let backup = file.with_file_name(format!(
                "settings.ini.before-launcher-{}",
                crate::util::stamp()
            ));
            std::fs::write(&backup, &t).map_err(|e| format!("backup: {e}"))?;
            t
        }
        Err(_) => std::fs::read_to_string(paths.profile().join("settings.ini"))
            .map_err(|e| format!("no settings.ini yet and no profile template: {e}"))?,
    };
    let (new, missing) = set_values(&text, lines);
    std::fs::create_dir_all(paths.title_data()).map_err(|e| e.to_string())?;
    std::fs::write(&file, new).map_err(|e| format!("{}: {e}", file.display()))?;
    Ok(if missing.is_empty() {
        format!("{} settings written to {}", lines.len(), file.display())
    } else {
        format!(
            "written; not in the file (left out): {}",
            missing.join(", ")
        )
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hw(gpu: &str, vendor: Vendor, vram_gb: u64, display: (u32, u32)) -> Hardware {
        Hardware {
            gpu: gpu.into(),
            vendor,
            vram_mb: vram_gb * 1024,
            ram_gb: 32,
            threads: 16,
            cpu: String::new(),
            display,
        }
    }

    fn value<'a>(p: &'a Plan, key: &str) -> &'a str {
        &p.lines.iter().find(|l| l.key == key).unwrap().value
    }

    #[test]
    fn the_reference_pc_gets_the_tuned_profile() {
        let rtx5080 = hw("NVIDIA GeForce RTX 5080", Vendor::Nvidia, 16, (3440, 1440));
        let p = plan(&rtx5080, None);
        assert_eq!(value(&p, "resolution"), "3440x1440");
        assert_eq!(value(&p, "upscaler_mode"), "61%");
        assert_eq!(value(&p, "rt_directional_shadows"), "medium");
        assert_eq!(value(&p, "frame_generation"), "3x");
        assert_eq!(value(&p, "texture_distance_all"), "4");
        // A correction from play is the tuned value.
        let adjusted = plan(&rtx5080, Some(58));
        assert_eq!(value(&adjusted, "upscaler_mode"), "58%");
        assert!(adjusted.adjusted && adjusted.estimate == 61);
    }

    #[test]
    fn faster_cards_get_more_and_slower_ones_less() {
        let fast = plan(
            &hw("NVIDIA GeForce RTX 4090", Vendor::Nvidia, 24, (2560, 1440)),
            None,
        );
        assert_eq!(value(&fast, "upscaler_mode"), "77%");
        assert_eq!(value(&fast, "rt_directional_shadows"), "high");
        assert_eq!(value(&fast, "frame_generation"), "2x");
        let slow = plan(
            &hw("NVIDIA GeForce RTX 3060", Vendor::Nvidia, 12, (1920, 1080)),
            None,
        );
        assert_eq!(value(&slow, "frame_generation"), "off");
        assert_eq!(value(&slow, "texture_distance_all"), "2");
        assert!(
            LADDER
                .iter()
                .any(|s| format!("{s}%") == value(&slow, "upscaler_mode"))
        );
        let amd = plan(
            &hw("AMD Radeon RX 7800 XT", Vendor::Amd, 16, (2560, 1440)),
            None,
        );
        assert_eq!(value(&amd, "upscaler"), "fsr");
        assert_eq!(value(&amd, "ray_reconstruction"), "off");
    }

    #[test]
    fn the_measured_point_reads_back_as_the_reference_speed() {
        let out = 3440.0 * 1440.0 / 1e6;
        let speed = speed_from(
            89.0,
            out,
            67.0,
            quality_cost("medium", "high", "high"),
            fg_cost("3x"),
        )
        .unwrap();
        assert!((speed - 1.0).abs() < 1e-9);
        // Half as busy at the same work: twice as fast.
        let fast = speed_from(44.5, out, 67.0, 1.0, 1.0).unwrap();
        assert!((fast - 2.0).abs() < 1e-9);
    }

    #[test]
    fn resolution_follows_the_display() {
        assert_eq!(resolution_for((3440, 1440)), (3440, 1440));
        assert_eq!(resolution_for((2560, 1600)), (2560, 1440));
        assert_eq!(resolution_for((3840, 1600)), (3440, 1440));
        assert_eq!(resolution_for((1366, 768)), (1280, 720));
    }

    #[test]
    fn refine_moves_the_render_size_toward_the_target() {
        let city = |gpu: f64, holds: bool| CityVerdict {
            secs: 120.0,
            gpu: Some(gpu),
            holds,
        };
        // The measured case: 67% was 89% busy with drops.
        assert_eq!(refine(Some(67), &city(89.0, false)).map(|r| r.0), Some(61));
        assert_eq!(refine(Some(67), &city(93.0, false)).map(|r| r.0), Some(58));
        assert_eq!(refine(Some(58), &city(68.0, true)).map(|r| r.0), Some(63));
        assert_eq!(refine(Some(61), &city(76.0, true)), None);
        // A size not on the ladder still moves.
        assert_eq!(refine(Some(62), &city(88.0, true)).map(|r| r.0), Some(58));
    }

    #[test]
    fn values_are_set_in_place_and_comments_kept() {
        let text = "; note\r\nupscaler_mode = 59%\r\n; upscaler_mode = x\r\ntaa = 0\r\n";
        let (out, missing) = set_values(
            text,
            &[
                ("upscaler_mode".into(), "67%".into()),
                ("nope".into(), "1".into()),
            ],
        );
        assert_eq!(
            out,
            "; note\r\nupscaler_mode = 67%\r\n; upscaler_mode = x\r\ntaa = 0\r\n"
        );
        assert_eq!(missing, vec!["nope".to_string()]);
        assert_eq!(read_value(&out, "taa").as_deref(), Some("0"));
    }
}
