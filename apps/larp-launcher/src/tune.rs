//! Settings tuned to this PC, from the tuning baseline (`docs/tuning/baseline.ini`, or a newer
//! one imported in the Updates tab), and the edits to `settings.ini` that apply them.
//!
//! The baseline holds the reference PC's settings (an RTX 5080), the measured point the model
//! scales from (that card's GPU load in the city at a render size), the load the tuning aims for,
//! and each card's speed against the reference. About three quarters of a frame scales with the
//! render size and the rest with the output. The upscaler starts at the baseline's
//! `default_upscale` (50%) and the player picks where to put it: [`refine`] suggests a size from
//! their city play, and a size they take becomes the tuned one ([`plan`]'s `adjusted`). Shadows,
//! reflections and lighting are lowered from the baseline only for a card that cannot hold the
//! target even at the default size; textures follow video memory; the upscaler and frame
//! generation follow the card's family, and Ray Reconstruction stays off.

use crate::advisor::CityVerdict;
use crate::hw::{Hardware, Vendor};

/// The built-in baseline (the repository's at build time).
/// A render size with the DLSS mode it is exactly beside it (`67%` -> `67% (Quality)`), else as
/// it is. The same sizes as the game's `larp_game::settings::UPSCALER_MODE_NAMES`, which the
/// F10 menu shows (the launcher does not link the game's crates).
pub fn render_label(value: &str) -> String {
    let name = match value.trim() {
        "100%" => "DLAA",
        "77%" => "Ultra Quality",
        "67%" => "Quality",
        "58%" => "Balanced",
        "50%" => "Performance",
        "33%" => "Ultra Performance",
        _ => return value.to_owned(),
    };
    format!("{} ({name})", value.trim())
}

/// [`render_label`] of a percentage.
pub fn pct_label(pct: u32) -> String {
    render_label(&format!("{pct}%"))
}

pub const BUILT_IN: &str = include_str!("../../../docs/tuning/baseline.ini");
/// The share of the frame that scales with the render size (the rest with the output).
const RENDER_SHARE: f64 = 0.75;
/// The render sizes the tuning steps through (the game takes 33% to 100% by 1%). Below 50%
/// only for a DSR / DLDSR output, where a lower percentage of a large output still renders as many
/// pixels; never below 38%: under that DLSS has too little to work from.
pub const LADDER: [u32; 16] = [
    38, 40, 42, 45, 48, 50, 53, 55, 58, 61, 63, 65, 67, 71, 77, 85,
];

/// Settings the baseline never carries: the player's or the screen's own.
pub const NOT_FROM_BASELINE: [&str; 6] = [
    "upscaler_mode",
    "upscaler_sharpening",
    "resolution",
    "hdr",
    "hdr_paper_white",
    "exposure",
];

#[derive(Clone, Debug)]
pub struct Baseline {
    pub version: String,
    pub reference_gpu: String,
    pub ref_out_mp: f64,
    pub ref_pct: f64,
    pub ref_busy: f64,
    pub target_busy: f64,
    pub default_upscale: u32,
    pub sharpening: String,
    pub settings: Vec<(String, String)>,
    pub speed: Vec<(String, f64)>,
    /// The fork's Discord webhook for performance reports (empty: not set up).
    pub report_webhook: String,
}

impl Baseline {
    /// Reads a baseline file; refuses one that lacks the model or the settings.
    pub fn parse(text: &str) -> Result<Baseline, String> {
        let mut section = String::new();
        let mut model: Vec<(String, String)> = Vec::new();
        let mut settings = Vec::new();
        let mut speed = Vec::new();
        for line in text.lines() {
            let line = line.trim();
            if line.is_empty() || line.starts_with(';') || line.starts_with('#') {
                continue;
            }
            if line.starts_with('[') && line.ends_with(']') {
                section = line[1..line.len() - 1].trim().to_ascii_lowercase();
                continue;
            }
            let Some((k, v)) = line.split_once('=') else {
                continue;
            };
            let (k, v) = (k.trim().to_owned(), v.trim().to_owned());
            match section.as_str() {
                "model" => model.push((k, v)),
                "settings" => {
                    if k.chars()
                        .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
                        && !NOT_FROM_BASELINE.contains(&k.as_str())
                    {
                        settings.push((k, v));
                    }
                }
                "speed" => {
                    if let Ok(s) = v.parse::<f64>() {
                        if s > 0.0 && s < 10.0 {
                            speed.push((k.to_ascii_uppercase(), s));
                        }
                    }
                }
                _ => {}
            }
        }
        let get = |k: &str| model.iter().find(|(m, _)| m == k).map(|(_, v)| v.clone());
        let num = |k: &str| get(k).and_then(|v| v.trim_end_matches('%').parse::<f64>().ok());
        if get("format").as_deref() != Some("1") {
            return Err("not a tuning baseline (format = 1 missing in [model])".into());
        }
        let (w, h) = get("reference_output")
            .and_then(|v| {
                v.split_once('x').and_then(|(a, b)| {
                    Some((a.trim().parse::<f64>().ok()?, b.trim().parse::<f64>().ok()?))
                })
            })
            .ok_or("reference_output missing")?;
        let ref_pct = num("reference_render").ok_or("reference_render missing")? / 100.0;
        let ref_busy = num("reference_busy").ok_or("reference_busy missing")?;
        let target_busy = num("target_busy").ok_or("target_busy missing")?;
        if settings.is_empty()
            || !(0.3..=1.0).contains(&ref_pct)
            || !(10.0..=100.0).contains(&ref_busy)
            || !(30.0..=95.0).contains(&target_busy)
        {
            return Err("the baseline's model or settings are out of range".into());
        }
        Ok(Baseline {
            version: get("version").unwrap_or_default(),
            reference_gpu: get("reference_gpu").unwrap_or_default(),
            ref_out_mp: w * h / 1e6,
            ref_pct,
            ref_busy,
            target_busy,
            default_upscale: num("default_upscale").map_or(50, |v| v.clamp(33.0, 100.0) as u32),
            sharpening: get("sharpening").unwrap_or_else(|| "0.2".into()),
            settings,
            speed,
            report_webhook: get("report_webhook").unwrap_or_default(),
        })
    }

    pub fn built_in() -> Baseline {
        Baseline::parse(BUILT_IN).expect("the built-in baseline parses")
    }

    fn value(&self, key: &str) -> Option<&str> {
        self.settings
            .iter()
            .find(|(k, _)| k == key)
            .map(|(_, v)| v.as_str())
    }

    /// The card's speed against the reference, by name (laptop parts about 60% of the desktop's).
    pub fn gpu_score(&self, hw: &Hardware) -> Option<f64> {
        let name = hw.gpu.to_ascii_uppercase();
        let score = self
            .speed
            .iter()
            .find(|(tag, _)| name.contains(tag.as_str()))
            .map(|&(_, s)| s)?;
        let laptop = name.contains("LAPTOP") || name.contains("MOBILE") || name.contains("MAX-Q");
        Some(if laptop { score * 0.6 } else { score })
    }

    /// The render size (percent) at which a card of `speed` is `target` busy at `out_mp`.
    fn pct_for(&self, speed: f64, out_mp: f64, quality: f64, target: f64) -> f64 {
        let r = out_mp / self.ref_out_mp;
        let need = target * speed * quality / self.ref_busy;
        let x = (need - (1.0 - RENDER_SHARE) * r) / (RENDER_SHARE * r);
        if x <= 0.0 {
            0.0
        } else {
            self.ref_pct * x.sqrt() * 100.0
        }
    }

    /// The card's speed against the reference that a measured city load gives.
    pub fn speed_from(&self, busy: f64, out_mp: f64, pct: f64, fg_cost: f64) -> Option<f64> {
        if busy <= 1.0 || out_mp <= 0.0 || pct <= 0.0 {
            return None;
        }
        let r = out_mp / self.ref_out_mp;
        let work =
            (1.0 - RENDER_SHARE) * r + RENDER_SHARE * r * (pct / 100.0 / self.ref_pct).powi(2);
        Some(self.ref_busy * work / (busy * fg_cost))
    }
}

/// Frame generation's share of the frame, as the tuning weighs it.
pub fn fg_cost(frame_generation: &str) -> f64 {
    match frame_generation {
        "3x" | "4x" | "5x" | "6x" => 1.0,
        "2x" => 0.97,
        _ => 0.95,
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
    pub notes: Vec<String>,
    /// The GPU speed used, against the reference card (1.0).
    pub score: f64,
    pub resolution: (u32, u32),
    pub upscale: u32,
    /// Whether the render size is one the player took from play (else the default).
    pub adjusted: bool,
    /// The render size the model gives for the target load (shown as a hint).
    pub estimate: u32,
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

/// Why a setting is set as it is, for the table.
fn why(key: &str) -> &'static str {
    match key {
        "frame_rate" => "the steady target: the game's clock follows the cap",
        "sync_interval" => "the cap paces the frames, not the refresh",
        "motion_blur" => "blur smears upscaling and frame generation",
        "film_grain" => "grain fights the denoiser and the upscaler",
        "vignette" => "clean picture edges",
        "rr_preset" => "the newer Ray Reconstruction model: cleaner car reflections in motion",
        "reflex" => "lower input lag",
        "weather_fix" => "the fork's weather fix",
        "rt_local_shadows" => "keep at low: medium or higher makes shadows indoors blocky for now",
        "lighting_quality"
        | "reflection_quality"
        | "rt_directional_shadows"
        | "rt_lod_light_shadows"
        | "ssro_sample_count"
        | "directional_screen_space_shadow_quality" => {
            "from the baseline (lowered only when the card cannot hold 30 fps at the default render size)"
        }
        k if k.starts_with("texture_")
            || k == "hair_gpu_memory_budget"
            || k == "imposter_quality"
            || k == "water_reflection_res_y" =>
        {
            "from the baseline, as the card's video memory allows"
        }
        _ => "from the tuning baseline",
    }
}

/// The settings for this PC from `base`. `adjusted` is a render size the player took from
/// play, which then is the tuned one; else the baseline's default.
/// The start render size for an output: the baseline's default, or for an output larger than
/// the standard size of its shape (a DSR / DLDSR desktop, as VI-Ultrawide outputs at) the
/// percentage that renders about as many pixels as the default does at that standard size. The
/// larger output then comes from DLSS: a sharper picture for a similar render cost, plus the
/// output's own work (post-processing, DLSS, frame generation), which the model counts.
pub fn start_upscale(default_upscale: u32, output: (u32, u32)) -> u32 {
    let shape = resolution_for(output);
    let (out, std) = (
        f64::from(output.0) * f64::from(output.1),
        f64::from(shape.0) * f64::from(shape.1),
    );
    if out <= std * 1.2 {
        return default_upscale;
    }
    let pct = f64::from(default_upscale) * (std / out).sqrt();
    let nearest = LADDER
        .iter()
        .copied()
        .min_by(|a, b| {
            (f64::from(*a) - pct)
                .abs()
                .total_cmp(&(f64::from(*b) - pct).abs())
        })
        .unwrap_or(LADDER[0]);
    nearest.min(default_upscale)
}

/// A render size taken from play at output `from`, for output `to`: the percentage that renders
/// as many pixels at `to` (58% at 3440x1440 is 43% at 4587x1920), so the load the player tuned
/// for stays about the same. Never below the ladder's lowest, never above 100.
pub fn rescale_upscale(pct: u32, from: (u32, u32), to: (u32, u32)) -> u32 {
    let px = |(w, h): (u32, u32)| f64::from(w) * f64::from(h);
    if from == to || px(from) <= 0.0 || px(to) <= 0.0 {
        return pct;
    }
    let scaled = f64::from(pct) * (px(from) / px(to)).sqrt();
    (scaled.round() as u32).clamp(LADDER[0], 100)
}

/// Whether `output` is larger than the standard size of its shape: a DSR / DLDSR desktop.
pub fn is_dsr(output: (u32, u32)) -> bool {
    let shape = resolution_for(output);
    f64::from(output.0) * f64::from(output.1) > f64::from(shape.0) * f64::from(shape.1) * 1.2
}

/// `output`: the game's real output size when known (VI-Ultrawide at the desktop size, a DSR /
/// DLDSR one included), else the standard size that fits the display.
pub fn plan(
    hw: &Hardware,
    base: &Baseline,
    adjusted: Option<u32>,
    output: Option<(u32, u32)>,
) -> Plan {
    let mut p = Plan::default();
    let res = output.unwrap_or_else(|| resolution_for(hw.display));
    let out_mp = f64::from(res.0) * f64::from(res.1) / 1e6;
    let known = base.gpu_score(hw);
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
    let fg = match (hw.vendor, rtx) {
        (Vendor::Nvidia, Some(5)) => "3x",
        (Vendor::Nvidia, Some(4)) => "2x",
        (Vendor::Amd, _) => "2x",
        _ => "off",
    };
    let speed = score * fg_cost(fg);
    let default_upscale = start_upscale(base.default_upscale, res);
    let raw = base.pct_for(speed, out_mp, 1.0, base.target_busy);
    p.estimate = step_down(raw.clamp(f64::from(LADDER[0]), 85.0));
    if is_dsr(res) {
        let shape = resolution_for(res);
        p.notes.push(format!(
            "DSR / DLDSR output {}x{}: {:.1}x the pixels of {}x{}. The render size starts at {default_upscale}% (about the render of {}% at {}x{}), and DLSS makes the larger picture, usually sharper than the standard size at a higher percentage. The output itself costs more (post-processing, DLSS, frame generation): if the card cannot hold it, lowering other settings is worth it.",
            res.0, res.1, f64::from(res.0 * res.1) / f64::from(shape.0 * shape.1), shape.0, shape.1, base.default_upscale, shape.0, shape.1
        ));
    }
    let upscale = adjusted
        .filter(|a| (33..=100).contains(a))
        .unwrap_or(default_upscale);
    p.adjusted = adjusted.is_some();
    p.score = score;
    p.resolution = res;
    p.upscale = upscale;
    // Lower the baseline's quality only when the card cannot hold the target at the default size.
    let short = raw < f64::from(default_upscale);
    let very_short = raw < f64::from(default_upscale) * 0.85;
    let gb = hw.vram_mb as f64 / 1024.0;

    let mut set: Vec<(&'static str, String, String)> = Vec::new();
    let mut put = |key: &'static str, value: &str, why: &str| {
        if let Some(e) = set.iter_mut().find(|e| e.0 == key) {
            e.1 = value.into();
            e.2 = why.into();
        } else {
            set.push((key, value.into(), why.into()));
        }
    };
    put(
        "resolution",
        &format!("{}x{}", res.0, res.1),
        "your display's size (the game's default is 3840x2160 whatever the screen)",
    );
    for (k, v) in &base.settings {
        // Keys live as long as the program: the baseline's are leaked once (a handful of short strings).
        let key: &'static str = Box::leak(k.clone().into_boxed_str());
        put(key, v, why(k));
    }
    put(
        "upscaler_mode",
        &format!("{upscale}%"),
        &if p.adjusted {
            format!(
                "the render size you took from your play (about {:.0}% GPU busy in the city is the aim)",
                base.target_busy
            )
        } else {
            format!(
                "start at {default_upscale}% and pick your own: the Performance tab suggests a size after you play (about {}% fits this PC at {:.0}% GPU busy)",
                p.estimate, base.target_busy
            )
        },
    );
    put(
        "upscaler_sharpening",
        &base.sharpening,
        "a little crispness back after upscaling",
    );
    match (hw.vendor, rtx) {
        (Vendor::Nvidia, Some(_)) => {
            put("upscaler", "dlss", "NVIDIA DLSS");
            put(
                "ray_reconstruction",
                "off",
                "no visible gain in play, and about 1.3 ms a frame",
            );
            put(
                "frame_generation",
                fg,
                match fg {
                    "3x" => "30 game fps shown as 90 (RTX 50)",
                    "2x" => "30 game fps shown as 60 (RTX 40)",
                    _ => "DLSS frame generation needs an RTX 40 or 50 card",
                },
            );
            put(
                "frame_generator",
                if fg == "off" { "default" } else { "dlss" },
                "through NVIDIA Streamline",
            );
        }
        _ => {
            put("upscaler", "fsr", "AMD FSR (DLSS needs an NVIDIA RTX card)");
            put("ray_reconstruction", "off", "NVIDIA only");
            put("rr_preset", "default", "NVIDIA only");
            put("reflex", "default", "NVIDIA only");
            put("frame_generation", fg, "FSR frame generation");
            put(
                "frame_generator",
                if fg == "off" { "default" } else { "fsr" },
                "AMD FSR frame generation",
            );
        }
    }
    if short {
        let why_short = "lowered: this card cannot hold 30 fps with the baseline's quality at the default render size";
        for key in ["reflection_quality", "lighting_quality"] {
            if matches!(base.value(key), Some("high" | "ultra")) {
                put(key, "medium", why_short);
            }
        }
        put("rt_lod_light_shadows", "off", why_short);
        put("rt_local_shadows", "default", why_short);
        if matches!(base.value("ssro_sample_count"), Some("4" | "8")) {
            put("ssro_sample_count", "2", why_short);
        }
    }
    if very_short {
        let why_short = "lowered: this card is well short of 30 fps at the default render size";
        put("rt_directional_shadows", "default", why_short);
        put("ssro_sample_count", "default", why_short);
        put(
            "directional_screen_space_shadow_quality",
            "default",
            why_short,
        );
    }
    // Video memory: the baseline's textures are for 16 GB.
    if gb < 13.5 {
        let why_mem = "lowered for this card's video memory";
        let (tda, streaming, upgrades) = if gb >= 9.0 {
            ("2", "high", "20")
        } else if gb >= 7.0 {
            ("1.5", "medium", "10")
        } else {
            ("1", "default", "5")
        };
        put("texture_distance_all", tda, why_mem);
        put("texture_streaming_quality", streaming, why_mem);
        put("texture_upgrades_a_frame", upgrades, why_mem);
        for key in [
            "texture_distance_high_mat",
            "texture_distance_medium_mat",
            "hair_gpu_memory_budget",
            "imposter_quality",
        ] {
            put(key, "default", why_mem);
        }
        if gb < 9.0 {
            put("water_reflection_res_y", "default", why_mem);
        }
    }
    p.lines = set
        .into_iter()
        .map(|(key, value, why)| Line { key, value, why })
        .collect();
    if known.is_none() {
        p.notes.push(format!("\"{}\" is not in the baseline's speed table: the settings are a guess from its memory. Play a few minutes and use the Performance tab's suggestion.", hw.gpu));
    }
    if very_short {
        p.notes.push(format!("This card is short of a steady 30 fps at {}x{} even at {default_upscale}%: a smaller resolution (1920x1080) helps most.", res.0, res.1));
    }
    if hw.ram_gb > 0 && hw.ram_gb < 16 {
        p.notes.push(format!(
            "{} GB of RAM is below the 16 GB this game needs: expect stutter while it loads.",
            hw.ram_gb
        ));
    }
    p
}

/// A render size suggested from the player's city play at the size set now: one toward the
/// target when the card was over target + 6 busy or dropped frames, or under target - 8.
pub fn refine(
    current_upscale: Option<u32>,
    city: &CityVerdict,
    target: f64,
) -> Option<(u32, String)> {
    let cur = current_upscale?;
    let gpu = city.gpu?;
    if city.secs < crate::advisor::MIN_JUDGE_S {
        return None;
    }
    let est = |pct: u32| {
        gpu * ((1.0 - RENDER_SHARE) + RENDER_SHARE * (f64::from(pct) / f64::from(cur)).powi(2))
    };
    if gpu > target + 6.0 || !city.holds {
        let below: Vec<u32> = LADDER.iter().copied().filter(|&s| s < cur).collect();
        let down = below
            .iter()
            .rev()
            .copied()
            .find(|&s| est(s) <= target + 2.0)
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
    } else if gpu < target - 8.0 && city.holds {
        let up = LADDER
            .iter()
            .copied()
            .filter(|&s| s > cur)
            .take_while(|&s| est(s) <= target)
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
                if !l.trim_start().starts_with(';') {
                    if let Some((_, v)) = lines.iter().find(|(lk, _)| lk == key) {
                        missing.retain(|m| m != key);
                        return format!("{key} = {v}");
                    }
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
    fn the_built_in_baseline_parses_and_leaves_out_the_players_settings() {
        let b = Baseline::built_in();
        assert_eq!(b.default_upscale, 50);
        assert_eq!(b.sharpening, "0.2");
        assert!(
            b.value("upscaler_mode").is_none()
                && b.value("upscaler_sharpening").is_none()
                && b.value("hdr").is_none()
        );
        assert!(Baseline::parse("[settings]\na = 1\n").is_err());
    }

    #[test]
    fn the_reference_pc_gets_the_baseline_with_the_default_render_size() {
        let b = Baseline::built_in();
        let rtx5080 = hw("NVIDIA GeForce RTX 5080", Vendor::Nvidia, 16, (3440, 1440));
        let p = plan(&rtx5080, &b, None, None);
        assert_eq!(value(&p, "resolution"), "3440x1440");
        assert_eq!(value(&p, "upscaler_mode"), "50%");
        assert_eq!(value(&p, "upscaler_sharpening"), "0.2");
        for (k, v) in &b.settings {
            assert_eq!(value(&p, k), v, "{k}");
        }
        assert_eq!(p.estimate, 61);
        // A size the player took is the tuned one.
        let adjusted = plan(&rtx5080, &b, Some(58), None);
        assert_eq!(value(&adjusted, "upscaler_mode"), "58%");
    }

    #[test]
    fn a_dldsr_output_starts_lower_and_counts_the_larger_picture() {
        assert_eq!(start_upscale(50, (3440, 1440)), 50);
        assert_eq!(start_upscale(50, (3840, 2160)), 50);
        assert!(is_dsr((4587, 1920)) && !is_dsr((3440, 1440)));
        // 4587x1920 (DLDSR 1.78x of 3440x1440): about the render of 50% at 3440x1440.
        assert_eq!(start_upscale(50, (4587, 1920)), 38);
        let b = Baseline::built_in();
        let rtx5080 = hw("NVIDIA GeForce RTX 5080", Vendor::Nvidia, 16, (4587, 1920));
        let p = plan(&rtx5080, &b, None, Some((4587, 1920)));
        assert_eq!(p.resolution, (4587, 1920));
        assert_eq!(value(&p, "upscaler_mode"), "38%");
        // The reference card holds it: the baseline's settings stay.
        for (k, v) in &b.settings {
            assert_eq!(value(&p, k), v, "{k}");
        }
        assert!(
            p.notes
                .iter()
                .any(|n| n.starts_with("DSR / DLDSR output 4587x1920"))
        );
        // A slower card at the same output: the larger picture's cost lowers other settings.
        let rtx5070 = hw("NVIDIA GeForce RTX 5070", Vendor::Nvidia, 12, (4587, 1920));
        let slow = plan(&rtx5070, &b, None, Some((4587, 1920)));
        assert_eq!(value(&slow, "rt_local_shadows"), "default");
        assert_eq!(value(&slow, "rt_lod_light_shadows"), "off");
    }

    #[test]
    fn a_render_size_that_is_a_dlss_mode_shows_its_name() {
        // DLSS's ratios: DLAA 1.0, ultra quality 0.77, quality 0.667, balanced 0.58,
        // performance 0.5, ultra performance 0.333.
        assert_eq!(super::render_label("67%"), "67% (Quality)");
        assert_eq!(super::pct_label(58), "58% (Balanced)");
        assert_eq!(super::pct_label(50), "50% (Performance)");
        assert_eq!(super::pct_label(77), "77% (Ultra Quality)");
        assert_eq!(super::pct_label(33), "33% (Ultra Performance)");
        assert_eq!(super::pct_label(100), "100% (DLAA)");
        assert_eq!(super::pct_label(61), "61%");
        assert_eq!(super::render_label("default"), "default");
    }

    #[test]
    fn a_tuned_render_size_keeps_its_pixels_on_another_output() {
        // The same rendered pixels: 58% of 3440x1440 is about the pixels of 43% of 4587x1920 (1.78x the output).
        assert_eq!(rescale_upscale(58, (3440, 1440), (4587, 1920)), 43);
        // Back to the monitor's size, and the reporter's 4K to DLDSR 1.78x.
        assert_eq!(rescale_upscale(44, (4587, 1920), (3440, 1440)), 59);
        assert_eq!(rescale_upscale(50, (3840, 2160), (5120, 2880)), 38);
        // Unchanged output, and the bounds.
        assert_eq!(rescale_upscale(58, (3440, 1440), (3440, 1440)), 58);
        assert_eq!(rescale_upscale(40, (3840, 2160), (7680, 4320)), LADDER[0]);
        assert_eq!(rescale_upscale(90, (3840, 2160), (1920, 1080)), 100);
    }

    #[test]
    fn dsr_desktops_turn_ultrawide_on_by_default() {
        let cfg = crate::config::Config::default();
        // DLDSR sizes the game cannot output itself: on, so VI-Ultrawide outputs them.
        // On a 4K screen (issue #1): 1.78x is 5120x2880, 2.25x 5760x3240; 1.78x of 2560x1600 is 3413x2133.
        for d in [(3413, 1920), (2880, 1620), (4587, 1920), (5160, 2160), (5120, 2880), (5760, 3240), (3413, 2133)] {
            assert!(cfg.ultrawide_on(d), "{d:?}");
        }
        // Standard screens, and DLDSR sizes the game lists (1080p at 1.78x, 1440p at 2.25x): as before.
        for d in [
            (1920, 1080),
            (2560, 1440),
            (3840, 2160),
            (1920, 1200),
            (2560, 1600),
            (3840, 2400),
            (1366, 768),
        ] {
            assert!(!cfg.ultrawide_on(d), "{d:?}");
        }
        assert!(cfg.ultrawide_on((3440, 1440)));
    }

    #[test]
    fn slower_cards_and_smaller_memories_are_lowered() {
        let b = Baseline::built_in();
        let fast = plan(
            &hw("NVIDIA GeForce RTX 4090", Vendor::Nvidia, 24, (2560, 1440)),
            &b,
            None,
            None,
        );
        assert_eq!(value(&fast, "frame_generation"), "2x");
        assert_eq!(
            value(&fast, "rt_directional_shadows"),
            b.value("rt_directional_shadows").unwrap()
        );
        let slow = plan(
            &hw("NVIDIA GeForce RTX 3060", Vendor::Nvidia, 12, (1920, 1080)),
            &b,
            None,
            None,
        );
        assert_eq!(value(&slow, "frame_generation"), "off");
        assert_eq!(value(&slow, "texture_distance_all"), "2");
        // Never raised above the baseline's: high or ultra would be lowered to medium.
        assert!(!matches!(
            value(&slow, "reflection_quality"),
            "high" | "ultra"
        ));
        assert!(!matches!(
            value(&slow, "lighting_quality"),
            "high" | "ultra"
        ));
        assert_eq!(value(&slow, "rt_local_shadows"), "default");
        assert_ne!(value(&slow, "ssro_sample_count"), "4");
        assert_eq!(value(&slow, "rt_lod_light_shadows"), "off");
        let amd = plan(
            &hw("AMD Radeon RX 7800 XT", Vendor::Amd, 16, (2560, 1440)),
            &b,
            None,
            None,
        );
        assert_eq!(value(&amd, "upscaler"), "fsr");
        assert_eq!(value(&amd, "ray_reconstruction"), "off");
        let nvidia = plan(
            &hw("NVIDIA GeForce RTX 5080", Vendor::Nvidia, 16, (2560, 1440)),
            &b,
            None,
            None,
        );
        assert_eq!(value(&nvidia, "ray_reconstruction"), "off");
    }

    #[test]
    fn resolution_follows_the_display() {
        assert_eq!(resolution_for((3440, 1440)), (3440, 1440));
        assert_eq!(resolution_for((2560, 1600)), (2560, 1440));
        assert_eq!(resolution_for((3840, 1600)), (3440, 1440));
        assert_eq!(resolution_for((1366, 768)), (1280, 720));
    }

    #[test]
    fn the_measured_point_reads_back_as_the_reference_speed() {
        let b = Baseline::built_in();
        let speed = b
            .speed_from(89.0, 3440.0 * 1440.0 / 1e6, 67.0, fg_cost("3x"))
            .unwrap();
        assert!((speed - 1.0).abs() < 1e-9);
    }

    #[test]
    fn refine_suggests_toward_the_target() {
        let city = |gpu: f64, holds: bool| CityVerdict {
            secs: 300.0,
            gpu: Some(gpu),
            holds,
        };
        assert_eq!(
            refine(Some(67), &city(89.0, false), 78.0).map(|r| r.0),
            Some(61)
        );
        assert_eq!(
            refine(Some(50), &city(52.0, true), 78.0).map(|r| r.0),
            Some(63)
        );
        assert_eq!(refine(Some(61), &city(76.0, true), 78.0), None);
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
