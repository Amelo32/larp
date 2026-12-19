//! Pure Frontier run-v1 environment projection. Never modifies the owner's files.
mod v06;
use super::*;
use larp_settings::{
    Value,
    conflicts::solve_mode,
    legacy::{self, Legacy},
    resolve::{Layers, resolve},
    store::Ini,
};

#[derive(Default)]
pub struct Host {
    pub logical: usize,
    pub intel_hybrid: bool,
    pub ram: u64,
    pub free: Option<u64>,
    pub gpu: discover::Hardware,
    pub inherited: Map<String>,
    pub local: Option<PathBuf>,
    pub series_s: bool,
    pub unlocked: bool,
}
impl Host {
    fn environment() -> Self {
        Self {
            local: std::env::var_os("LOCALAPPDATA").map(PathBuf::from),
            inherited: std::env::vars_os()
                .filter_map(|(k, v)| {
                    let k = k.to_str()?.to_ascii_uppercase();
                    if !k.starts_with("LARP_") && k != "MIMALLOC_PURGE_DELAY" {
                        return None;
                    }
                    Some((k, v.into_string().ok()?))
                })
                .collect(),
            ..Default::default()
        }
    }
    pub fn probe(root: &Path, series_s: bool, gpu: discover::Hardware) -> Self {
        Self {
            logical: std::thread::available_parallelism()
                .map(usize::from)
                .unwrap_or(0),
            intel_hybrid: intel_hybrid(),
            ram: gpu.ram_mib,
            free: fs2::available_space(root).ok().map(|b| b >> 30),
            gpu,
            series_s,
            unlocked: root.join("bin/dlss-unlocked").is_dir(),
            ..Self::environment()
        }
    }
}

fn intel_identifier(id: &str) -> bool {
    static INTEL: std::sync::LazyLock<regex::Regex> =
        std::sync::LazyLock::new(|| regex::Regex::new(r"(?i)\bGenuineIntel$").unwrap());
    INTEL.is_match(id)
}

fn mixed_classes(classes: &[u8]) -> bool {
    classes.windows(2).any(|pair| pair[0] != pair[1])
}

pub(crate) fn intel_hybrid() -> bool {
    std::env::var("PROCESSOR_IDENTIFIER").is_ok_and(|id| intel_identifier(&id))
        && mixed_classes(&efficiency_classes())
}

#[cfg(any(windows, test))]
fn parse_classes(mut bytes: &[u8]) -> Vec<u8> {
    let mut classes = Vec::new();
    while !bytes.is_empty() {
        if bytes.len() <= 9 || bytes[..4] != [0; 4] {
            return Vec::new();
        }
        let size = u32::from_le_bytes(bytes[4..8].try_into().unwrap()) as usize;
        if size <= 9 || size > bytes.len() {
            return Vec::new();
        }
        classes.push(bytes[9]);
        bytes = &bytes[size..];
    }
    classes
}

#[cfg(not(windows))]
fn efficiency_classes() -> Vec<u8> {
    Vec::new()
}
#[cfg(windows)]
fn efficiency_classes() -> Vec<u8> {
    use windows::Win32::System::SystemInformation::*;
    unsafe {
        let mut n = 0;
        let _ = GetLogicalProcessorInformationEx(RelationProcessorCore, None, &mut n);
        if n == 0 || n > 1 << 20 {
            return Vec::new();
        }
        let mut data = vec![0u64; (n as usize).div_ceil(8)];
        if GetLogicalProcessorInformationEx(
            RelationProcessorCore,
            Some(data.as_mut_ptr().cast()),
            &mut n,
        )
        .is_err()
            || n as usize > size_of_val(data.as_slice())
        {
            return Vec::new();
        }
        parse_classes(std::slice::from_raw_parts(
            data.as_ptr().cast::<u8>(),
            n as usize,
        ))
    }
}

pub(crate) fn launch_options(ini: &Ini) -> Map<String> {
    let mut options = ini.values("");
    let mut effective = "fast";
    let mut declared = "";
    for line in ini.text().split(['\n', '\r']) {
        if let Some((key, value)) = line.split([';', '#']).next().unwrap().split_once('=')
            && key.trim().eq_ignore_ascii_case("cpu_cores")
        {
            declared = value.trim();
            if ["title", "free", "fast"]
                .iter()
                .any(|v| declared.eq_ignore_ascii_case(v))
            {
                effective = declared;
            }
        }
    }
    let cores = if effective.eq_ignore_ascii_case("fast") {
        declared
    } else {
        effective
    };
    if !cores.is_empty() || options.contains_key("cpu_cores") {
        options.insert("cpu_cores".into(), cores.to_ascii_lowercase());
    }
    options
}

pub(crate) fn core_placement(
    opt: &Map<String>,
    env: &Map<String>,
    out: &mut Map<String>,
    hybrid: bool,
) {
    const KEY: &str = "LARP_CORES";
    if env.contains_key(KEY) {
        return;
    }
    let raw = opt.get("cpu_cores").map_or("", |v| v.trim());
    match raw.to_ascii_lowercase().as_str() {
        value @ ("title" | "free") => {
            out.insert(KEY.into(), value.into());
        }
        "" | "default" | "fast" if hybrid => {
            out.entry(KEY.into()).or_insert_with(|| "free".into());
        }
        _ => {}
    }
}

pub const LOW_RAM: [(&str, &str); 8] = [
    ("LARP_PREWARM_TIER", "essential"),
    ("LARP_KEEP_DRAWN_PIPELINES", "1"),
    ("LARP_KEEP_LASTING_PIPELINES", "0"),
    ("LARP_SHED_DXIL", "1"),
    ("LARP_INFLATE_CACHE_MB", "0"),
    ("LARP_TEX_UPLOAD_BOUND_MB", "64"),
    ("LARP_COPY_SLABS_MB", "64"),
    ("LARP_WC_KEEP", "16"),
];
pub const MEMORY_VARS: [&str; 9] = [
    "LARP_PREWARM_TIER",
    "LARP_KEEP_DRAWN_PIPELINES",
    "LARP_KEEP_LASTING_PIPELINES",
    "LARP_SHED_DXIL",
    "LARP_INFLATE_CACHE_MB",
    "LARP_TEX_UPLOAD_BOUND_MB",
    "LARP_COPY_SLABS_MB",
    "LARP_WC_KEEP",
    "MIMALLOC_PURGE_DELAY",
];
pub fn memory_summary(low_ram: bool, vars: &Map<String>) -> String {
    let values = MEMORY_VARS
        .iter()
        .map(|k| {
            let v = vars
                .get(*k)
                .filter(|v| !v.is_empty())
                .map_or("engine default", String::as_str);
            format!("{k}={v}")
        })
        .collect::<Vec<_>>()
        .join(", ");
    format!(
        "memory mode: {} ({values})",
        if low_ram { "Low RAM" } else { "Auto" }
    )
}
pub fn overrides(ini: &Ini) -> Map<String> {
    ini.text()
        .split(['\r', '\n'])
        .filter_map(|line| {
            let (k, v) = line.split('#').next()?.split_once('=')?;
            let k = k.trim();
            if k.is_empty()
                || !k.bytes().enumerate().all(|(i, b)| {
                    b == b'_' || b.is_ascii_alphabetic() || i > 0 && b.is_ascii_digit()
                })
            {
                return None;
            }
            Some((k.to_ascii_uppercase(), v.trim().into()))
        })
        .collect()
}
pub fn env_file(root: &Path) -> Result<Map<String>> {
    let p = root.join("env.ini");
    clean(&p)?;
    if !p.try_exists()? {
        return Ok(Map::new());
    }
    Ok(overrides(&Ini::decode(&read(&p, 4 << 20)?)?))
}
fn workers(h: &Host, auto: &str) -> usize {
    if auto == "off" {
        8
    } else {
        match h.logical {
            0..=12 => 5,
            13..=15 => 6,
            _ => 8,
        }
    }
}
/// `rr_rt_blend = auto` with Ray Reconstruction: whether Ray Reconstruction gets the raw
/// reflection rays (`LARP_RR_RT_BLEND=0`): when the game traces reflections at the full render
/// size, dense enough for Ray Reconstruction to denoise them itself. That is GI Ultra (unless
/// held at High by `LARP_RT_GI_ULTRA=0`), and GI High too unless
/// `LARP_RT_HIGH_FULL_REFLECTIONS=0`. Below that the game's spatial and temporal filters are
/// kept. Not when `LARP_RR_RT_BLEND` is already given.
fn raw_rays_at_full_size(gi: &str, env: &Map<String>, inherited: &Map<String>) -> bool {
    let given = |k: &str| env.get(k).or_else(|| inherited.get(k)).map(|v| v.trim().to_ascii_lowercase());
    let off = |k: &str| given(k).is_some_and(|v| matches!(v.as_str(), "0" | "off" | "false" | "no"));
    let full = match gi.trim() {
        "ultra" | "3" => !off("LARP_RT_GI_ULTRA") || !off("LARP_RT_HIGH_FULL_REFLECTIONS"),
        "high" | "2" => !off("LARP_RT_HIGH_FULL_REFLECTIONS"),
        _ => false,
    };
    full && given("LARP_RR_RT_BLEND").is_none_or(|v| v.is_empty())
}
pub fn needs_rr_default(upscaler: &str, game: &Map<String>) -> bool {
    upscaler.trim().eq_ignore_ascii_case("dlss-rr")
        && game
            .get("rr_mode")
            .is_none_or(|s| s.trim().is_empty() || s.trim().eq_ignore_ascii_case("default"))
}
fn resolution<'a>(
    choice: &'a str,
    screen: Option<&'a str>,
    series_s: bool,
) -> (Option<&'a str>, Option<&'a str>) {
    let size = match choice {
        "monitor" => screen,
        "default" | "" => None,
        other => Some(other),
    };
    let listed = matches!(
        size,
        Some("3840x2160" | "2560x1440" | "1920x1080" | "1664x936" | "1280x720")
    );
    if listed {
        (None, size)
    } else if series_s {
        (None, None)
    } else {
        (size, None)
    }
}

pub(crate) fn game_seeds(
    choice: &str,
    screen: Option<&str>,
    game: &Map<String>,
    vars: &Map<String>,
) -> Map<String> {
    let mut seeds = Map::new();
    if let (_, Some(size)) = resolution(choice, screen, false)
        && game
            .get("resolution")
            .is_none_or(|v| v.trim().is_empty() || v.trim().eq_ignore_ascii_case("default"))
    {
        seeds.insert("resolution".into(), size.into());
    }
    let upscaler = vars
        .get("LARP_UPSCALER")
        .filter(|s| !s.trim().is_empty())
        .or_else(|| game.get("upscaler"));
    if upscaler.is_some_and(|v| needs_rr_default(v, game)) {
        seeds.insert("rr_mode".into(), "balanced".into());
    }
    seeds
}

pub fn xess_ready(root: &Path) -> bool {
    ["libxess_fg.dll", "libxell.dll"]
        .iter()
        .all(|name| root.join("bin/xess").join(name).is_file())
}
pub fn custom_rate(v: &str) -> bool {
    v.bytes().all(|b| b.is_ascii_digit()) && v.parse::<u16>().is_ok_and(|n| (1..=1000).contains(&n))
}
pub fn validated(l: &Legacy, opt: &Map<String>) -> Result<Map<String>> {
    let mut o = Map::new();
    for (k, [default, pattern]) in &l.plan.options {
        let mut v = default.clone();
        if let Some(raw) = opt.get(k) {
            let raw = raw.to_ascii_lowercase();
            if regex::Regex::new(pattern)
                .with_context(|| format!("option {k}"))?
                .is_match(&raw)
            {
                v = raw
            }
        }
        o.insert(k.clone(), v);
    }
    Ok(o)
}

fn warp_backend<'a>(o: &'a Map<String>, opt: &Map<String>) -> &'a str {
    if o["frame_warp"] == "on" {
        "native"
    } else if opt.contains_key("frame_warp") {
        "off"
    } else if o["reflex2"] == "on" {
        "native"
    } else {
        &o["reflex2"]
    }
}
fn live_xess(xess: bool, warp: &str, env: &Map<String>) -> bool {
    xess && env.get("LARP_XESS_FG").map_or_else(
        || {
            !env.get("LARP_FRAME_WARP")
                .map_or_else(|| warp != "off", |v| v06::warp_enabled(v))
        },
        |v| matches!(v.trim(), "2" | "3" | "4"),
    )
}
fn facts(gpu: &discover::Hardware, xefg: bool, mfg: &v06::Mfg) -> Map<Value> {
    let mut facts = Map::new();
    facts.insert("rtx50".into(), v06::rtx50(gpu).into());
    facts.insert("unlock_verified".into(), mfg.verified.into());
    facts.insert("xefg".into(), xefg.into());
    if let Some(hz) = gpu.refresh {
        facts.insert("hz".into(), hz.into());
    }
    facts
}
pub fn preview(
    root: &Path,
    l: &Legacy,
    opt: &Map<String>,
    game: &Map<String>,
    env: &Map<String>,
    gpu: &discover::Hardware,
) -> Result<(larp_settings::conflicts::Preview, Option<&'static str>)> {
    let o = validated(l, opt)?;
    let mfg = v06::Mfg::detect(
        root,
        &o["mfg_unlocker"],
        env,
        &Host {
            gpu: gpu.clone(),
            ..Host::environment()
        },
    );
    let xess = o["xess_fg"] != "off" && xess_ready(root);
    let facts = facts(gpu, live_xess(xess, warp_backend(&o, opt), env), &mfg);
    let (preview, _) = solve(l, &o, game, env, &facts)?;
    let notice = if preview.findings.iter().any(|id| id == "fg.unlock") {
        Some(if facts["rtx50"] == true {
            "RTX 50 cards have built-in multi frame generation. Turn off MFG Unlocker."
        } else {
            "MFG Unlocker needs an installed DLL. Check the path or turn it off."
        })
    } else if mfg.dual {
        Some(v06::DUAL_WARNING)
    } else {
        None
    };
    Ok((preview, notice))
}
fn solve(
    l: &Legacy,
    o: &Map<String>,
    game: &Map<String>,
    env: &Map<String>,
    facts: &Map<Value>,
) -> Result<(larp_settings::conflicts::Preview, Vec<String>)> {
    let mut warnings = vec![];
    let mut layers = Layers::default();
    for s in &l.catalog.settings {
        let source = if s.owner == "game" { game } else { o };
        if let Some(v) = source.get(&s.key) {
            let v = Value::String(v.to_ascii_lowercase());
            if s.domain.accepts(&v) {
                layers.owner.insert(s.key.clone(), v);
            } else if s.key == "frame_rate" {
                ensure!(custom_rate(v.as_str().unwrap()), "invalid frame_rate")
            }
        }
        if let Some(v) = s.env.as_ref().and_then(|k| env.get(k)) {
            let saved = match (s.key.as_str(), v.as_str()) {
                ("streamline", "native") => "off",
                ("streamline", "streamline") => "on",
                (_, "1") if s.codec == "one_zero" => "on",
                (_, "0") if s.codec == "one_zero" => "off",
                _ => v,
            };
            let val = Value::String(saved.to_ascii_lowercase());
            if s.domain.accepts(&val) {
                layers.env_ini.insert(s.key.clone(), val);
            }
        }
    }
    // Frame Warp owns the native path. The stock Streamline toggle is dormant here.
    if o["frame_warp"] == "on" {
        layers.owner.insert("streamline".into(), "off".into());
    }
    let resolved = resolve(&l.catalog, &layers, facts)?;
    let mut rules = l.rules.clone();
    // A catalog multiplier restriction is not a hardware observation. Defer the
    // combined hardware check until the adapter exposes support or a real limit.
    if !facts.contains_key("supported") && !facts.contains_key("max_multiplier") {
        rules.rules.retain(|r| r.id != "fg.hardware");
        if matches!(
            resolved.effective["frame_generation"].as_str(),
            Some("2x" | "3x" | "4x" | "5x" | "6x")
        ) {
            warnings.push("fg.hardware unknown".into())
        }
    }
    let preview = solve_mode(
        &l.catalog,
        &rules,
        &resolved.effective,
        facts,
        &resolved.pins,
        true,
    )?;
    Ok((preview, warnings))
}
pub(crate) const SHADER_REPLACE: &str = "LARP_SHADER_REPLACE";

pub(crate) fn shader_overrides(
    root: &Path,
    options: &Map<String>,
    env: &Map<String>,
    out: &mut Map<String>,
    warnings: &mut Vec<String>,
) -> Result<()> {
    if env.contains_key(SHADER_REPLACE) || out.contains_key(SHADER_REPLACE) {
        return Ok(());
    }
    let alt = options
        .get("shadow_forms")
        .is_some_and(|v| v.eq_ignore_ascii_case("alt"));
    let mode = options
        .get("shader_replace")
        .map(|v| v.trim().to_ascii_lowercase());
    let mut value = String::from("off");
    if alt {
        let candidate = inside(root, Path::new("bin/shader-replace-alt"))?;
        if candidate.is_dir() {
            value = candidate.to_string_lossy().into_owned();
        } else {
            warnings.push(format!(
                "shadow_forms = alt: no {}; translated shaders are used",
                candidate.display()
            ));
        }
    } else if mode.as_deref() != Some("off") {
        let candidate = inside(root, Path::new("bin/shader-replace"))?;
        let usable = if mode.as_deref() == Some("on") {
            candidate.is_dir()
        } else {
            holds_dxil(&candidate)
        };
        if usable {
            value = candidate.to_string_lossy().into_owned();
        }
    }
    out.insert(SHADER_REPLACE.into(), value);
    Ok(())
}

fn holds_dxil(folder: &Path) -> bool {
    fs::read_dir(folder).is_ok_and(|entries| {
        entries.flatten().any(|e| {
            e.file_type().is_ok_and(|t| t.is_file())
                && e.path()
                    .extension()
                    .is_some_and(|x| x.eq_ignore_ascii_case("dxil"))
        })
    })
}

pub fn scoped_env(
    root: &Path,
    l: &Legacy,
    opt: &Map<String>,
    game: &Map<String>,
    env: &Map<String>,
    h: &Host,
) -> Result<(Map<String>, Vec<String>)> {
    let p = &l.plan;
    let o = validated(l, opt)?;
    let mut out = p.defaults.clone();
    let low_ram = o["low_memory"] == "on";
    if low_ram {
        for (k, v) in LOW_RAM {
            out.insert(k.into(), v.into());
        }
    } else {
        let reduced = (1..=32768).contains(&h.ram);
        if reduced || o["pipeline_hold"] == "drawn" {
            out.insert("LARP_KEEP_LASTING_PIPELINES".into(), "0".into());
        }
        if (22528..=32768).contains(&h.ram) {
            out.insert("LARP_INFLATE_CACHE_MB".into(), "192".into());
        }
    }
    v06::adapter_defaults(&h.gpu, &mut out);
    for key in &p.inherit {
        if let Some(v) = h.inherited.get(key).filter(|s| !s.is_empty()) {
            out.insert(key.clone(), v.clone());
        }
    }
    let path = |v: &str| root.join(v).to_string_lossy().into_owned();
    for (k, v) in &p.paths {
        if k != "LARP_CACHE_DIR" {
            inside(root, Path::new(v))?;
        }
        if k == "LARP_STREAMLINE_DIR" && !root.join(v).join("sl.interposer.dll").is_file() {
            continue;
        }
        if k == "LARP_SHADER_TUNE_JSON" && !root.join(v).is_file() {
            continue;
        }
        out.entry(k.clone()).or_insert_with(|| path(v));
    }
    let mfg = v06::Mfg::detect(root, &o["mfg_unlocker"], env, h);
    let xess = o["xess_fg"] != "off" && xess_ready(root);
    let facts = facts(&h.gpu, live_xess(xess, warp_backend(&o, opt), env), &mfg);
    let mut warnings = {
        let (preview, mut warnings) = solve(l, &o, game, env, &facts)?;
        warnings.extend(preview.findings);
        warnings.extend(preview.blockers);
        warnings
    };
    shader_overrides(root, &o, env, &mut out, &mut warnings)?;
    for row in &p.mapping {
        let raw = o.get(&row.key).context("unknown mapping")?;
        if *raw == row.skip {
            continue;
        }
        let mapped = if row.values.is_empty() {
            raw
        } else if let Some(v) = row.values.get(raw) {
            v
        } else {
            continue;
        };
        out.entry(row.env.clone()).or_insert_with(|| mapped.clone());
    }
    let g = |k: &str| {
        game.get(k)
            .map(|s| s.to_ascii_lowercase())
            .unwrap_or_default()
    };
    let val = |k: &str| o.get(k).map(String::as_str).unwrap_or("");
    let mut set = |k: &str, v: &str| {
        out.insert(format!("LARP_{k}"), v.to_string());
    };
    let pool = val("stream_pool_12g");
    set(
        "STREAM_POOL_12G",
        if !h.series_s
            && (pool == "on" || pool != "off" && h.gpu.dedicated_mib.unwrap_or(0) >= 11000)
        {
            "1"
        } else {
            "0"
        },
    );
    if h.series_s && val("rt_experimental") == "default" {
        set("RT_EXPERIMENTAL", "off")
    }
    let ms = match val("audio_buffer") {
        "low" => 40,
        "medium" => 80,
        "high" => 120,
        v => v.parse::<u32>().unwrap_or(0).min(200),
    };
    if ms > 0 {
        set("AUDIO_DEVICE_MS", &ms.to_string())
    }
    match val("background_fps") {
        "default" | "" => {}
        "off" => set("UNFOCUSED_FPS", "0"),
        v => set("UNFOCUSED_FPS", v),
    }
    if val("frame_pacing") == "static"
        && val("pacing_fps") != "auto"
        && !h.inherited.contains_key("LARP_FRAME_PACING_FPS")
    {
        set("FRAME_PACING_FPS", val("pacing_fps"))
    }
    if let (Some(size), _) = resolution(val("resolution"), h.gpu.resolution.as_deref(), h.series_s)
        && !h
            .inherited
            .get("LARP_RESOLUTION")
            .is_some_and(|v| !v.is_empty())
    {
        set("RESOLUTION", size);
    }
    let mode = |s: &str| match s {
        "on" | "borderless" => Some("borderless"),
        "off" | "windowed" => Some("windowed"),
        _ => None,
    };
    if let Some(v) = mode(&g("borderless"))
        .or_else(|| match val("display_mode") {
            "fullscreen" => Some("fullscreen"),
            v => mode(v),
        })
        .or_else(|| mode(val("borderless")))
    {
        set("DISPLAY_MODE", v)
    }
    if g("upscaler") == "dlss-rr" {
        set("RR_HIT_DISTANCE", "1");
        if !matches!(val("rr_rt_blend"), "auto" | "off") {
            set("RR_RT_BLEND", val("rr_rt_blend"))
        } else if val("rr_rt_blend") == "auto"
            && raw_rays_at_full_size(&g("global_illumination_quality"), env, &h.inherited)
        {
            set("RR_RT_BLEND", "0")
        }
    }
    if xess {
        set("XESS_FG", val("xess_fg"));
        set("XESS_PATH", &path("bin/xess"))
    }
    let warp = warp_backend(&o, opt);
    if warp != "off" {
        set("FRAME_WARP", "on");
        set("FRAME_WARP_BACKEND", warp);
    }
    if let Some(free) = h.free.filter(|n| *n < 64) {
        set("DSTORAGE_CACHE_GB", &free.saturating_sub(10).to_string())
    }
    let purge = h.inherited.get("MIMALLOC_PURGE_DELAY");
    if let Some(v) = purge.map(|v| v.trim()).filter(|v| !v.is_empty()) {
        out.insert("MIMALLOC_PURGE_DELAY".into(), v.into());
    } else if low_ram || (1..=16384).contains(&h.ram) {
        out.insert("MIMALLOC_PURGE_DELAY".into(), "10".into());
    }
    if let Some(tier) = opt
        .get("launcher_prewarm_tier")
        .map(|s| s.to_ascii_lowercase())
        .filter(|s| matches!(s.as_str(), "full" | "essential"))
    {
        out.insert("LARP_PREWARM_TIER".into(), tier);
    }
    v06::options(&o, &mut out, &mfg);
    let mut ids = vec![];
    for id in val("owned_addons").split(',') {
        let id = id.trim().to_ascii_uppercase();
        if !id.is_empty() && id != "NONE" && !ids.contains(&id) {
            ids.push(id)
        }
    }
    if !ids.is_empty() {
        out.entry("LARP_OWNED".into()).or_insert(ids.join(","));
    }
    for (k, v) in env {
        if !l.catalog.settings.iter().any(|s| s.env.as_ref() == Some(k)) {
            warnings.push(format!("uncatalogued override {k}"))
        }
        if v.is_empty() {
            out.remove(k);
        } else {
            out.insert(k.clone(), v.clone());
        }
    }
    if mfg.dual {
        warnings.push(v06::DUAL_WARNING.into());
    }
    core_placement(opt, env, &mut out, h.intel_hybrid);
    v06::finish(root, h, (&o, &mfg), game, env, &mut out, xess);
    const SKIP: &str = "LARP_SKIP_PIPELINES";
    if opt
        .get("launcher_heatwave")
        .is_some_and(|v| v.eq_ignore_ascii_case("off"))
        && !env.get(SKIP).is_some_and(String::is_empty)
    {
        let mut hashes = Vec::new();
        for item in h
            .inherited
            .get(SKIP)
            .into_iter()
            .chain(out.get(SKIP))
            .flat_map(|v| v.split(','))
            .chain(["0ae87df57872cddb", "a9f81cb27f8acf70", "731a39171b568298"])
        {
            let hash = item.trim().to_ascii_lowercase();
            if !hash.is_empty() && !hashes.contains(&hash) {
                hashes.push(hash);
            }
        }
        out.insert(SKIP.into(), hashes.join(","));
    }
    Ok((out, warnings))
}
pub fn matrix() -> Result<()> {
    let l = legacy::load()?;
    ensure!(l.plan.shipped["streamline"] == "on");
    for gen_name in ["default", "dlss", "skodar", "fsr", "mvfg", "ditto"] {
        for fg in ["off", "2x", "3x", "4x"] {
            let game = Map::from([
                ("frame_generator".into(), gen_name.into()),
                ("frame_generation".into(), fg.into()),
            ]);
            let (out, _) = scoped_env(
                Path::new("."),
                &l,
                &l.plan.shipped,
                &game,
                &Map::new(),
                &Host::default(),
            )?;
            ensure!(out.contains_key("LARP_FG_BACKEND") == (gen_name != "skodar"));
        }
    }
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn frame_matrix() {
        matrix().unwrap()
    }
    #[test]
    fn custom_rate_and_workers() {
        assert!(
            custom_rate("75") && custom_rate("1000") && !custom_rate("0") && !custom_rate("1001")
        );
        assert_eq!(workers(&Host::default(), "on"), 5);
    }
}

#[test]
fn option_domains_and_overrides() -> Result<()> {
    let l = legacy::load()?;
    for (k, [_default, pattern]) in &l.plan.options {
        regex::Regex::new(pattern).with_context(|| k.clone())?;
    }
    let d = tempfile::tempdir()?;
    let mut h = Host {
        logical: 12,
        ..Default::default()
    };
    h.gpu.vendor = Some(0x1002);
    h.inherited.insert("LARP_TABLE_MEMO".into(), "9".into());
    h.inherited.insert("LARP_OTHER".into(), "stray".into());
    let env = overrides(&Ini::decode(
        b"Other=x=y\rLARP_FRAME_RATE=165\nFOO=rm\nfoo=\n9bad=1\nLARP_UNKNOWN=works # note",
    )?);
    let (got, warnings) = scoped_env(d.path(), &l, &Map::new(), &Map::new(), &env, &h)?;
    assert_eq!(got["LARP_FRAME_RATE"], "165");
    assert_eq!(got["OTHER"], "x=y");
    assert_eq!(got["LARP_SUBRENDER_WORKERS"], "5");
    assert_eq!(got["LARP_UNKNOWN"], "works");
    assert_eq!(got["LARP_TABLE_MEMO"], "9");
    assert_eq!(got["LARP_RT_OWN_COMPACTION"], "0");
    assert!(
        !got.contains_key("FOO") && !got.contains_key("9BAD") && !got.contains_key("LARP_OTHER")
    );
    assert!(warnings.iter().any(|s| s.contains("LARP_UNKNOWN")));
    Ok(())
}

#[test]
fn rr_gets_raw_reflection_rays_when_reflections_are_full_size() -> Result<()> {
    let l = legacy::load()?;
    let d = tempfile::tempdir()?;
    let blend = |gi: &str, rr_rt_blend: &str, env: &[(&str, &str)]| -> Result<Option<String>> {
        let game = Map::from([
            ("upscaler".into(), "dlss-rr".into()),
            ("global_illumination_quality".into(), gi.into()),
        ]);
        let mut opt = l.plan.shipped.clone();
        opt.insert("rr_rt_blend".into(), rr_rt_blend.into());
        let env: Map<String> = env.iter().map(|(k, v)| ((*k).into(), (*v).into())).collect();
        let (out, _) = scoped_env(d.path(), &l, &opt, &game, &env, &Host::default())?;
        Ok(out.get("LARP_RR_RT_BLEND").cloned())
    };
    assert_eq!(blend("ultra", "auto", &[])?.as_deref(), Some("0"));
    assert_eq!(blend("3", "auto", &[])?.as_deref(), Some("0"));
    assert_eq!(blend("high", "auto", &[])?.as_deref(), Some("0"));
    assert_eq!(blend("high", "auto", &[("LARP_RT_HIGH_FULL_REFLECTIONS", "0")])?, None);
    assert_eq!(blend("medium", "auto", &[])?, None);
    assert_eq!(
        blend("ultra", "auto", &[("LARP_RT_GI_ULTRA", "0"), ("LARP_RT_HIGH_FULL_REFLECTIONS", "0")])?,
        None
    );
    assert_eq!(blend("ultra", "off", &[])?, None);
    assert_eq!(blend("ultra", "0.5", &[])?.as_deref(), Some("0.5"));
    // GI Ultra held at High is still full size while High is.
    assert_eq!(blend("ultra", "auto", &[("LARP_RT_GI_ULTRA", "0")])?.as_deref(), Some("0"));
    // env.ini's own value is kept as given.
    assert_eq!(blend("ultra", "auto", &[("LARP_RR_RT_BLEND", "0.75")])?.as_deref(), Some("0.75"));
    Ok(())
}
