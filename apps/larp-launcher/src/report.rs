//! Performance reports: a session's log made into a readable text file (`reports\perf-*.txt`)
//! with the PC, the build, each settings part's results in the city and on foot, the card's
//! speed the model reads from it, and the log's warnings, then a data block for tuning; paths,
//! the user's name and the PC's name are taken out. Each saved report also adds one line per
//! settings part to `reports\history.csv`. Sending: GitHub (an issue through the GitHub CLI, by
//! the player's click) or the fork's Discord (a webhook, automatically after a session when the
//! player turned it on).

use std::path::{Path, PathBuf};

use crate::advisor::{HEAVY_DRAWS, MENU_DRAWS, Sample, Stats, Tail};
use crate::hw::Hardware;
use crate::tune::Baseline;

/// The settings a report shows for each part (the ones the tuning moves or reads).
const KEYS: [&str; 22] = [
    "resolution",
    "frame_rate",
    "upscaler",
    "upscaler_mode",
    "upscaler_sharpening",
    "ray_reconstruction",
    "rr_preset",
    "frame_generation",
    "frame_generator",
    "lighting_quality",
    "reflection_quality",
    "rt_directional_shadows",
    "rt_local_shadows",
    "rt_lod_light_shadows",
    "ssro_sample_count",
    "directional_screen_space_shadow_quality",
    "texture_distance_all",
    "texture_streaming_quality",
    "texture_upgrades_a_frame",
    "imposter_quality",
    "hair_gpu_memory_budget",
    "water_reflection_res_y",
];

/// Paths, the user's name and the PC's name out of a log line.
pub fn scrub(line: &str) -> String {
    let mut out = String::with_capacity(line.len());
    let b = line.as_bytes();
    let mut i = 0;
    while i < b.len() {
        // A drive path (`G:\...`): up to a quote, a bracket, a comma or `; `.
        if i + 2 < b.len()
            && b[i].is_ascii_alphabetic()
            && b[i + 1] == b':'
            && (b[i + 2] == b'\\' || b[i + 2] == b'/')
            && (i == 0 || !b[i - 1].is_ascii_alphanumeric())
        {
            let mut j = i + 3;
            while j < b.len()
                && !matches!(b[j], b'"' | b'\'' | b')' | b',' | b'>' | b'<')
                && !(b[j] == b';' && b.get(j + 1) == Some(&b' '))
            {
                j += 1;
            }
            out.push_str("<path>");
            i = j;
            continue;
        }
        let c = line[i..].chars().next().unwrap_or(' ');
        out.push(c);
        i += c.len_utf8();
    }
    for var in ["USERNAME", "COMPUTERNAME", "USERDOMAIN"] {
        if let Ok(v) = std::env::var(var) {
            if v.len() >= 3 {
                out = replace_ci(&out, &v, &format!("<{}>", var.to_ascii_lowercase()));
            }
        }
    }
    out
}

fn replace_ci(text: &str, what: &str, with: &str) -> String {
    let lower = text.to_lowercase();
    let w = what.to_lowercase();
    let mut out = String::new();
    let mut last = 0;
    for (i, _) in lower.match_indices(&w) {
        if text.is_char_boundary(i) && text.is_char_boundary(i + what.len()) {
            out.push_str(&text[last..i]);
            out.push_str(with);
            last = i + what.len();
        }
    }
    out.push_str(&text[last..]);
    out
}

/// The log's text, decoded (UTF-16 or UTF-8) and without colour codes.
fn read_text(path: &Path) -> String {
    let raw = std::fs::read(path).unwrap_or_default();
    let text = if raw.starts_with(&[0xff, 0xfe]) || raw.get(1) == Some(&0) {
        let units: Vec<u16> = raw
            .chunks_exact(2)
            .map(|c| u16::from_le_bytes([c[0], c[1]]))
            .collect();
        String::from_utf16_lossy(&units)
    } else {
        String::from_utf8_lossy(&raw).into_owned()
    };
    let mut clean = String::with_capacity(text.len());
    let mut chars = text.chars();
    while let Some(c) = chars.next() {
        if c == '\x1b' {
            for d in chars.by_ref() {
                if d.is_ascii_alphabetic() {
                    break;
                }
            }
        } else if c != '\r' {
            clean.push(c);
        }
    }
    clean
}

fn field<'a>(text: &'a str, prefix: &str) -> Option<&'a str> {
    text.lines()
        .find_map(|l| l.strip_prefix(prefix))
        .map(str::trim)
}

pub struct Report {
    pub title: String,
    pub text: String,
    /// Minutes of gameplay in it.
    pub minutes: f64,
    pub csv: Vec<String>,
}

fn value_in(settings: &[(String, String)], title: &[(String, String)], key: &str) -> String {
    settings
        .iter()
        .rev()
        .find(|(k, _)| k == key)
        .map(|(_, v)| v.clone())
        .filter(|v| v != "default")
        .or_else(|| {
            title
                .iter()
                .find(|(k, _)| k == key)
                .map(|(_, v)| format!("{v} (game default)"))
        })
        .unwrap_or_else(|| "default".into())
}

fn stats_line(label: &str, st: &Option<Stats>, hitches: usize) -> String {
    match st {
        None => format!("  {label:<8} -"),
        Some(s) => format!(
            "  {label:<8} {:>5.1} min  avg {:>5.1} fps  worst 5% {:>5.1}  GPU {:>4}  longest frame {:>5}  hitches {}",
            s.secs / 60.0,
            s.avg,
            s.low,
            s.gpu.map_or("-".into(), |g| format!("{g:.0}%")),
            s.longest.map_or("-".into(), |l| format!("{l:.0} ms")),
            hitches
        ),
    }
}

/// The report of the log at `path`.
pub fn build(path: &Path, hw: &Hardware, base: &Baseline, launcher_version: &str) -> Report {
    let tail = Tail::read_file(path);
    let text = read_text(path);
    let driver = text
        .match_indices("driver ")
        .find_map(|(i, _)| {
            text[i + 7..]
                .split_whitespace()
                .next()
                .filter(|d| d.chars().next().is_some_and(|c| c.is_ascii_digit()))
        })
        .unwrap_or("?");
    let larp = field(&text, "larp           ").unwrap_or("?");
    let os = field(&text, "os             ").unwrap_or("?");
    let game_build = field(&text, "build          ")
        .map(|b| b.chars().take(40).collect::<String>())
        .unwrap_or_else(|| "?".into());
    let mut out = String::new();
    let session = path
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();
    let minutes = tail
        .samples
        .iter()
        .filter(|s| s.draws >= MENU_DRAWS)
        .map(|s| s.secs)
        .sum::<f64>()
        / 60.0;
    out += "LarpCity fork performance report (format 1)\n";
    out += "============================================\n";
    out += &format!(
        "PC        {} ({:.0} GB), driver {driver}\n",
        hw.gpu,
        hw.vram_mb as f64 / 1024.0
    );
    out += &format!(
        "          {} ({} threads), {} GB RAM, display {}x{}\n",
        hw.cpu, hw.threads, hw.ram_gb, hw.display.0, hw.display.1
    );
    out += &format!("System    {}\n", scrub(os));
    out += &format!(
        "Build     larp {} | game {} | launcher {} | baseline {}\n",
        scrub(larp),
        game_build,
        launcher_version,
        base.version
    );
    out += &format!(
        "Session   {} ({minutes:.0} min of gameplay)\n",
        scrub(&session)
    );
    if let Some(status) = &tail.mod_status {
        out += &format!("Mod SDK   {status}\n");
    }
    out += "\n";
    let mut csv = Vec::new();
    let mut json_parts = Vec::new();
    let cap_interval = |settings: &[(String, String)]| -> f64 {
        let cap: f64 = value_in(settings, &tail.title, "frame_rate")
            .split_whitespace()
            .next()
            .and_then(|v| v.parse().ok())
            .unwrap_or(30.0);
        1000.0 / cap
    };
    for (n, settings) in tail.segments.iter().enumerate() {
        let samples: Vec<Sample> = tail
            .samples
            .iter()
            .filter(|s| s.seg as usize == n && s.draws >= MENU_DRAWS)
            .copied()
            .collect();
        let secs: f64 = samples.iter().map(|s| s.secs).sum();
        if secs < 30.0 {
            continue;
        }
        let interval = cap_interval(settings);
        let city: Vec<Sample> = samples
            .iter()
            .filter(|s| s.draws >= HEAVY_DRAWS)
            .copied()
            .collect();
        let foot: Vec<Sample> = samples
            .iter()
            .filter(|s| s.draws < HEAVY_DRAWS)
            .copied()
            .collect();
        let hitch = |v: &[Sample]| {
            v.iter()
                .filter(|s| s.longest.is_some_and(|l| l > interval * 1.8))
                .count()
        };
        let (cs, fs) = (Stats::of(&city), Stats::of(&foot));
        let vram = samples.iter().filter_map(|s| s.vram).max_by_key(|v| v.0);
        out += &format!("Part {} ({:.1} min)\n", n + 1, secs / 60.0);
        let shown: Vec<String> = KEYS
            .iter()
            .map(|k| format!("{k}={}", value_in(settings, &tail.title, k)))
            .collect();
        for chunk in shown.chunks(4) {
            out += &format!("  {}\n", chunk.join("  "));
        }
        out += &stats_line("city", &cs, hitch(&city));
        out += "\n";
        out += &stats_line("on foot", &fs, hitch(&foot));
        out += "\n";
        if let Some((u, b)) = vram {
            out += &format!(
                "  video memory, most in use: {:.1} of {:.1} GB\n",
                u as f64 / 1024.0,
                b as f64 / 1024.0
            );
        }
        // The card's speed the model reads from the city load.
        let pct: Option<f64> = value_in(settings, &tail.title, "upscaler_mode")
            .trim_end_matches('%')
            .parse()
            .ok();
        let res = value_in(settings, &tail.title, "resolution");
        let out_mp = res
            .split_once('x')
            .and_then(|(w, h)| {
                Some(
                    w.parse::<f64>().ok()? * h.split_whitespace().next()?.parse::<f64>().ok()?
                        / 1e6,
                )
            })
            .unwrap_or(f64::from(hw.display.0) * f64::from(hw.display.1) / 1e6);
        let fg = value_in(settings, &tail.title, "frame_generation");
        let speed = match (cs.and_then(|c| c.gpu.filter(|_| c.secs >= 60.0)), pct) {
            (Some(busy), Some(pct)) => base.speed_from(
                busy,
                out_mp,
                pct,
                crate::tune::fg_cost(fg.split_whitespace().next().unwrap_or("")),
            ),
            _ => None,
        };
        if let Some(sp) = speed {
            out += &format!(
                "  card speed read from the city: {sp:.2} of the reference ({})\n",
                base.reference_gpu
            );
        }
        out += "\n";
        let num = |o: Option<f64>| o.map_or("".to_owned(), |v| format!("{v:.1}"));
        csv.push(
            [
                session.clone(),
                (n + 1).to_string(),
                hw.gpu.clone(),
                format!("{:.0}", hw.vram_mb as f64 / 1024.0),
                res.clone(),
                value_in(settings, &tail.title, "upscaler_mode"),
                fg.clone(),
                value_in(settings, &tail.title, "rt_directional_shadows"),
                value_in(settings, &tail.title, "reflection_quality"),
                value_in(settings, &tail.title, "lighting_quality"),
                num(cs.map(|c| c.secs / 60.0)),
                num(cs.map(|c| c.avg)),
                num(cs.map(|c| c.low)),
                num(cs.and_then(|c| c.gpu)),
                num(fs.map(|c| c.avg)),
                num(fs.and_then(|c| c.gpu)),
                speed.map_or(String::new(), |s| format!("{s:.2}")),
            ]
            .map(|f| {
                if f.contains(',') {
                    format!("\"{f}\"")
                } else {
                    f
                }
            })
            .join(","),
        );
        let st = |s: &Option<Stats>, h: usize| match s {
            Some(s) => {
                serde_json::json!({"minutes": s.secs / 60.0, "avg": s.avg, "low5": s.low, "gpu": s.gpu, "longest_ms": s.longest, "hitches": h})
            }
            None => serde_json::Value::Null,
        };
        let settings_obj: serde_json::Map<String, serde_json::Value> = KEYS
            .iter()
            .map(|k| {
                (
                    k.to_string(),
                    serde_json::Value::String(value_in(settings, &tail.title, k)),
                )
            })
            .collect();
        json_parts.push(serde_json::json!({
            "settings": settings_obj,
            "city": st(&cs, hitch(&city)),
            "foot": st(&fs, hitch(&foot)),
            "vram_mb": vram.map(|v| v.0),
            "vram_budget_mb": vram.map(|v| v.1),
            "speed_estimate": speed,
        }));
    }
    if json_parts.is_empty() {
        out += "No part of this session has 30 s of gameplay or more.\n\n";
    }
    // Warnings and errors, without paths and names, each once.
    let mut warnings: Vec<String> = Vec::new();
    for l in text
        .lines()
        .filter(|l| l.contains(" WARN ") || l.contains(" ERROR "))
    {
        let msg = scrub(l.splitn(2, "Z ").nth(1).unwrap_or(l))
            .chars()
            .take(220)
            .collect::<String>();
        if !warnings.contains(&msg) {
            warnings.push(msg);
        }
        if warnings.len() >= 25 {
            break;
        }
    }
    out += &format!(
        "Warnings and errors ({}, paths and names removed)\n",
        warnings.len()
    );
    for w in &warnings {
        out += &format!("  {w}\n");
    }
    let data = serde_json::json!({
        "format": "larp-perf-report/1",
        "pc": {"gpu": hw.gpu, "vram_gb": (hw.vram_mb as f64 / 1024.0).round(), "cpu": hw.cpu, "threads": hw.threads, "ram_gb": hw.ram_gb, "display": format!("{}x{}", hw.display.0, hw.display.1), "driver": driver},
        "build": {"larp": scrub(larp), "launcher": launcher_version, "baseline": base.version},
        "minutes": minutes,
        "parts": json_parts,
    });
    out += "\nData (for the tuning model)\n";
    out += &serde_json::to_string(&data).unwrap_or_default();
    out += "\n";
    // One issue per PC (the title has no session in it): later sessions go in as comments.
    let title = format!(
        "[perf-report] {} {}GB · {} · {}x{}",
        hw.gpu.replace("NVIDIA GeForce ", ""),
        (hw.vram_mb as f64 / 1024.0).round(),
        hw.cpu
            .replace(" Processor", "")
            .replace("AMD ", "")
            .replace("Intel(R) Core(TM) ", ""),
        hw.display.0,
        hw.display.1
    );
    Report {
        title,
        text: out,
        minutes,
        csv,
    }
}

pub const CSV_HEADER: &str = "session,part,gpu,vram_gb,resolution,upscaler_mode,frame_generation,rt_sun,reflections,lighting,city_min,city_avg,city_low5,city_gpu,foot_avg,foot_gpu,speed";

/// Saves the report in `dir` (and its lines in `history.csv`); returns the file.
pub fn save(dir: &Path, log: &Path, r: &Report) -> Result<PathBuf, String> {
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let stem = log
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| "session".into());
    let file = dir.join(format!("perf-{stem}.txt"));
    std::fs::write(&file, &r.text).map_err(|e| format!("{}: {e}", file.display()))?;
    let history = dir.join("history.csv");
    let mut csv = std::fs::read_to_string(&history).unwrap_or_else(|_| format!("{CSV_HEADER}\n"));
    for line in &r.csv {
        if !csv.contains(line.as_str()) {
            csv.push_str(line);
            csv.push('\n');
        }
    }
    let _ = std::fs::write(&history, csv);
    Ok(file)
}

/// The GitHub CLI's state: installed, and the account it is logged in with.
pub fn gh_status() -> Result<String, String> {
    let gh = std::path::Path::new("gh");
    let (ok, text) = crate::util::run_hidden(gh, &["auth", "status"])
        .map_err(|_| "the GitHub CLI (gh) is not installed".to_owned())?;
    if !ok {
        return Err("the GitHub CLI is installed but not logged in (run: gh auth login)".into());
    }
    let account = text
        .split("account ")
        .nth(1)
        .and_then(|r| r.split_whitespace().next())
        .unwrap_or("?")
        .to_owned();
    Ok(account)
}

/// Opens an issue with the report in the fork's repository, as the player's GitHub account.
pub fn send_github(file: &Path, title: &str) -> Result<String, String> {
    let gh = std::path::Path::new("gh");
    let file_s = file.display().to_string();
    // The player's own open issue for this PC, if there is one: the report goes in as a comment.
    let search = format!("in:title \"{title}\"");
    let (_, found) = crate::util::run_hidden(
        gh,
        &[
            "issue",
            "list",
            "--repo",
            crate::update::REPO,
            "--author",
            "@me",
            "--state",
            "open",
            "--search",
            &search,
            "--json",
            "number,title",
            "--jq",
            ".[] | \"\\(.number)\t\\(.title)\"",
        ],
    )
    .map_err(|e| format!("gh: {e}"))?;
    let existing = found.lines().find_map(|l| {
        let (n, t) = l.split_once('\t')?;
        (t.trim() == title).then(|| n.trim().to_owned())
    });
    let (ok, text) = match &existing {
        Some(n) => crate::util::run_hidden(
            gh,
            &[
                "issue",
                "comment",
                n,
                "--repo",
                crate::update::REPO,
                "--body-file",
                &file_s,
            ],
        ),
        None => crate::util::run_hidden(
            gh,
            &[
                "issue",
                "create",
                "--repo",
                crate::update::REPO,
                "--title",
                title,
                "--body-file",
                &file_s,
            ],
        ),
    }
    .map_err(|e| format!("gh: {e}"))?;
    if !ok {
        return Err(text.trim().lines().last().unwrap_or("gh failed").to_owned());
    }
    let url = text
        .lines()
        .rev()
        .find(|l| l.starts_with("https://"))
        .unwrap_or(text.trim())
        .to_owned();
    Ok(match existing {
        Some(n) => format!("added to your issue #{n}: {url}"),
        None => format!("issue opened: {url}"),
    })
}

/// Posts the report to the fork's Discord webhook: a short summary and the report as a file.
pub fn send_discord(webhook: &str, file: &Path, r: &Report) -> Result<String, String> {
    if !webhook.starts_with("https://discord.com/api/webhooks/")
        && !webhook.starts_with("https://discordapp.com/api/webhooks/")
    {
        return Err("no Discord webhook is set up for reports".into());
    }
    let boundary = format!("larp-report-{}", crate::util::stamp());
    let summary: String = r.text.lines().take(6).collect::<Vec<_>>().join("\n");
    let payload = serde_json::json!({"content": format!("**{}**\n```\n{}\n```", r.title, summary.chars().take(1500).collect::<String>()), "allowed_mentions": {"parse": []}});
    let name = file
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| "report.txt".into());
    let mut body = Vec::new();
    body.extend_from_slice(format!("--{boundary}\r\nContent-Disposition: form-data; name=\"payload_json\"\r\nContent-Type: application/json\r\n\r\n{payload}\r\n").as_bytes());
    body.extend_from_slice(format!("--{boundary}\r\nContent-Disposition: form-data; name=\"files[0]\"; filename=\"{name}\"\r\nContent-Type: text/plain\r\n\r\n").as_bytes());
    body.extend_from_slice(r.text.as_bytes());
    body.extend_from_slice(format!("\r\n--{boundary}--\r\n").as_bytes());
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_global(Some(std::time::Duration::from_secs(60)))
        .https_only(true)
        .build()
        .into();
    agent
        .post(webhook)
        .header(
            "Content-Type",
            &format!("multipart/form-data; boundary={boundary}"),
        )
        .header("User-Agent", "LarpLauncher")
        .send(&body[..])
        .map_err(|e| format!("Discord: {e}"))?;
    Ok("sent to the fork's Discord".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paths_and_names_are_taken_out() {
        let line = r#"settings       G:\Some Folder\Larp\data\settings.ini: 31 options; lookup "C:\Users\Someone\x.exe")"#;
        let s = scrub(line);
        assert!(!s.contains("Some Folder") && !s.contains("Someone"), "{s}");
        assert!(
            s.contains("<path>: 31 options") || s.contains("<path>"),
            "{s}"
        );
        assert_eq!(
            scrub("no paths here, 3:2 ratio"),
            "no paths here, 3:2 ratio"
        );
    }
}
