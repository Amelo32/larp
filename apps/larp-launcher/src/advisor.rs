//! The performance advisor: follows the newest larp log (only what was added since the last
//! read) and says which setting to raise or lower for the scene being played. It reads the
//! lines the game writes anyway, about every 5 s of play: fps, frame times, GPU busy, draws a
//! frame (city or on foot), objects left out for a missing pipeline, video memory, and every
//! setting change made in F10.

use std::collections::VecDeque;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

pub const MENU_DRAWS: u32 = 1000;
pub const HEAVY_DRAWS: u32 = 7000;
/// Seconds of play a verdict is made from (the most recent ones).
const WINDOW_S: f64 = 300.0;
const CITY_S: f64 = 300.0;
/// Seconds of play after a start or a setting change before any verdict: fps take minutes to
/// settle (streaming, pipelines). Samples are recorded from the start all the same.
pub const MIN_JUDGE_S: f64 = 240.0;
const SETTLE_S: f64 = 10.0;
/// Samples older than this (log time) no longer count: a problem that has not come back in this
/// long drops its advice.
const MAX_AGE_S: f64 = 900.0;

#[derive(Clone, Copy, Debug, Default)]
pub struct Sample {
    /// Log time in seconds (from the day's start; only differences are used).
    pub t: f64,
    pub secs: f64,
    pub fps: f64,
    pub draws: u32,
    pub busy: Option<f64>,
    pub dropped: u32,
    pub making: u32,
    pub longest: Option<f64>,
    /// The settings part it belongs to ([`Tail::segments`]).
    pub seg: u32,
    /// Video memory in use and the budget, MB, as last logged.
    pub vram: Option<(u64, u64)>,
}

#[derive(Default)]
pub struct Tail {
    pub path: Option<PathBuf>,
    offset: u64,
    utf16: Option<bool>,
    carry: Vec<u8>,
    text: String,
    record: Option<String>,
    pub settings: Vec<(String, String)>,
    pub title: Vec<(String, String)>,
    pub changes: Vec<(f64, String, String)>,
    pub changed_t: Option<f64>,
    pub samples: VecDeque<Sample>,
    last_t: Option<f64>,
    longest: Option<f64>,
    pub vram: Option<(u64, u64)>,
    pub last_seen: Option<std::time::Instant>,
    /// The settings as each part of the session began: a part starts at the game's start and
    /// at every change made in F10.
    pub segments: Vec<Vec<(String, String)>>,
    /// The mod SDK's summary line of this run ("off (…)" or "N loaded, M failed, …").
    pub mod_status: Option<String>,
    /// The game's F9 panel as larp last logged it (`LARP_PERF_LOG`): its rows.
    pub panel: Vec<String>,
    /// Samples kept (0: the live advisor's 3000; a report keeps them all).
    limit: usize,
}

fn stamp_secs(rec: &str) -> Option<f64> {
    // 2026-12-11T23:46:30.240040Z
    let b = rec.as_bytes();
    if b.len() < 19 || b[4] != b'-' || b[10] != b'T' {
        return None;
    }
    let num = |a: usize, n: usize| rec.get(a..a + n)?.parse::<f64>().ok();
    let day = num(8, 2)?;
    let mut s = day * 86400.0 + num(11, 2)? * 3600.0 + num(14, 2)? * 60.0 + num(17, 2)?;
    if b.get(19) == Some(&b'.') {
        let frac: String = rec[20..].chars().take_while(char::is_ascii_digit).collect();
        if let Ok(f) = format!("0.{frac}").parse::<f64>() {
            s += f;
        }
    }
    Some(s)
}

fn after<'a>(rec: &'a str, tag: &str) -> Option<&'a str> {
    rec.find(tag).map(|i| &rec[i + tag.len()..])
}

fn num_before(rec: &str, tag: &str) -> Option<f64> {
    let i = rec.find(tag)?;
    let head = rec[..i].trim_end();
    let start = head
        .rfind(|c: char| !(c.is_ascii_digit() || c == '.'))
        .map_or(0, |j| j + 1);
    head[start..].parse().ok()
}

fn first_num(s: &str) -> Option<f64> {
    let s = s.trim_start();
    let end = s
        .find(|c: char| !(c.is_ascii_digit() || c == '.'))
        .unwrap_or(s.len());
    s[..end].parse().ok()
}

fn parse_options(s: &str) -> Vec<(String, String)> {
    s.split(", ")
        .filter_map(|part| {
            let (k, v) = part.split_once('=')?;
            Some((
                k.trim().to_owned(),
                v.split_whitespace().next().unwrap_or("").to_owned(),
            ))
        })
        .collect()
}

impl Tail {
    pub fn setting(&self, key: &str) -> Option<&str> {
        let set = self
            .settings
            .iter()
            .rev()
            .find(|(k, _)| k == key)
            .map(|(_, v)| v.as_str());
        match set {
            Some(v) if v != "default" => Some(v),
            _ => self
                .title
                .iter()
                .find(|(k, _)| k == key)
                .map(|(_, v)| v.as_str()),
        }
    }

    pub fn live(&self) -> bool {
        self.last_seen.is_some_and(|t| t.elapsed().as_secs() < 20)
    }

    /// A whole log, every sample kept (for a report).
    pub fn read_file(path: &Path) -> Tail {
        let mut t = Tail {
            path: Some(path.to_owned()),
            limit: usize::MAX,
            ..Tail::default()
        };
        loop {
            let before = t.offset;
            t.read_more();
            if t.offset == before {
                break;
            }
        }
        if let Some(rec) = t.record.take() {
            t.handle(&rec);
        }
        t
    }

    /// Reads what was added to the newest log in `dir` (switching to a newer log by itself).
    pub fn poll(&mut self, dir: &Path) {
        let newest = std::fs::read_dir(dir).ok().and_then(|d| {
            d.flatten()
                .filter(|e| e.path().extension().is_some_and(|x| x == "log"))
                .filter_map(|e| Some((e.metadata().ok()?.modified().ok()?, e.path())))
                .max()
                .map(|(_, p)| p)
        });
        if newest != self.path {
            *self = Tail {
                path: newest,
                ..Tail::default()
            };
        }
        self.read_more();
    }

    fn read_more(&mut self) {
        let Some(path) = self.path.clone() else {
            return;
        };
        let Ok(mut f) = std::fs::File::open(&path) else {
            return;
        };
        let size = f.metadata().map(|m| m.len()).unwrap_or(0);
        if size < self.offset {
            *self = Tail {
                path: Some(path),
                limit: self.limit,
                ..Tail::default()
            };
            return;
        }
        if size == self.offset {
            return;
        }
        let first = self.offset == 0;
        let mut data = std::mem::take(&mut self.carry);
        if f.seek(SeekFrom::Start(self.offset)).is_err() {
            return;
        }
        let mut chunk = Vec::new();
        let _ = f.take(8 << 20).read_to_end(&mut chunk);
        self.offset += chunk.len() as u64;
        data.extend_from_slice(&chunk);
        if self.utf16.is_none() {
            self.utf16 = Some(data.starts_with(&[0xff, 0xfe]) || data.get(1) == Some(&0));
            if data.starts_with(&[0xff, 0xfe]) {
                data.drain(..2);
            }
        }
        let text = if self.utf16 == Some(true) {
            let cut = data.len() - data.len() % 2;
            self.carry = data[cut..].to_vec();
            let units: Vec<u16> = data[..cut]
                .chunks_exact(2)
                .map(|c| u16::from_le_bytes([c[0], c[1]]))
                .collect();
            String::from_utf16_lossy(&units)
        } else {
            let cut = data.iter().rposition(|&b| b == b'\n').map_or(0, |i| i + 1);
            self.carry = data[cut..].to_vec();
            String::from_utf8_lossy(&data[..cut]).into_owned()
        };
        // Colour codes out.
        let mut clean = String::with_capacity(text.len());
        let mut chars = text.chars().peekable();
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
        self.text.push_str(&clean);
        let mut lines: Vec<String> = self.text.split('\n').map(str::to_owned).collect();
        self.text = lines.pop().unwrap_or_default();
        for line in lines {
            if stamp_secs(&line).is_some() {
                if let Some(rec) = self.record.take() {
                    self.handle(&rec);
                }
                self.record = Some(line);
            } else if let Some(rec) = &mut self.record {
                rec.push(' ');
                rec.push_str(line.trim());
            }
        }
        // New lines since the last read, or a log written to in the last 20 s: the game runs.
        let fresh = || {
            std::fs::metadata(&path)
                .and_then(|m| m.modified())
                .is_ok_and(|t| t.elapsed().map(|e| e.as_secs() < 20).unwrap_or(false))
        };
        if !first || fresh() {
            self.last_seen = Some(std::time::Instant::now());
        }
    }

    fn handle(&mut self, rec: &str) {
        let Some(t) = stamp_secs(rec) else { return };
        if rec.contains("settings")
            && let Some(opts) = after(rec, " options set: ")
        {
            self.settings = parse_options(opts);
            self.changed_t = Some(t);
            self.last_t = None;
            self.segments.push(self.settings.clone());
            return;
        }
        if let Some(p) = after(rec, "perf panel: ") {
            self.panel = p
                .split(" | ")
                .map(|r| r.trim().to_owned())
                .filter(|r| !r.is_empty())
                .collect();
            return;
        }
        if let Some(rest) = after(rec, "mod sdk ") {
            let rest = rest.trim_start();
            let end = if rest.starts_with("off") {
                rest.find(')').map_or(rest.len(), |i| i + 1)
            } else {
                rest.find("script thread ").map_or(rest.len(), |i| {
                    let tail = &rest[i + 14..];
                    i + 14
                        + tail
                            .find(|c: char| !c.is_ascii_alphabetic())
                            .unwrap_or(tail.len())
                })
            };
            self.mod_status = Some(rest[..end].to_owned());
        }
        if let Some(opts) = after(rec, "the title's own values: ") {
            self.title = parse_options(opts);
            return;
        }
        if let Some(rest) = after(rec, "menu: ") {
            if let Some((key, rest)) = rest.split_once(' ')
                && let Some((_, rest)) = rest.split_once(" -> ")
                && !rec.contains("at the next start")
                && key
                    .chars()
                    .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
            {
                let new = rest.split(", ").next().unwrap_or("").to_owned();
                self.settings.push((key.to_owned(), new.clone()));
                self.changes.push((t, key.to_owned(), new));
                self.changed_t = Some(t);
                self.segments.push(self.settings.clone());
            }
            return;
        }
        if rec.contains("times between presents") {
            self.longest = after(rec, "longest ").and_then(first_num);
            return;
        }
        if rec.contains("card memory") {
            if let (Some(used), Some(budget)) = (
                after(rec, "the card's own in use ").and_then(first_num),
                after(rec, " MB of a budget of ").and_then(first_num),
            ) {
                self.vram = Some((used as u64, budget as u64));
            }
            return;
        }
        if !rec.contains("larp_gpu::host:") || !rec.contains(" fps, ") {
            return;
        }
        let Some(fps) = num_before(rec, " fps, ") else {
            return;
        };
        let secs = match self.last_t {
            None => 5.0,
            Some(l) => (t - l).clamp(0.5, 10.0),
        };
        self.last_t = Some(t);
        let draws = num_before(rec, " draws/frame").unwrap_or(0.0) as u32;
        let busy = after(rec, "card about ").and_then(first_num);
        let dropped = after(rec, "dropped per frame: ")
            .and_then(first_num)
            .unwrap_or(0.0) as u32;
        let making = after(rec, "without a host pipeline (")
            .and_then(first_num)
            .unwrap_or(0.0) as u32;
        self.samples.push_back(Sample {
            t,
            secs,
            fps,
            draws,
            busy,
            dropped,
            making,
            longest: self.longest.take(),
            seg: self.segments.len().saturating_sub(1) as u32,
            vram: self.vram,
        });
        let limit = if self.limit == 0 { 3000 } else { self.limit };
        while self.samples.len() > limit {
            self.samples.pop_front();
        }
    }

    /// Gameplay samples of the last `seconds` of play since the last setting change (settled).
    pub fn window(&self, seconds: f64, keep: impl Fn(&Sample) -> bool) -> Vec<Sample> {
        let since = self.changed_t.map(|t| t + SETTLE_S);
        let oldest = self.samples.back().map_or(f64::MIN, |s| s.t - MAX_AGE_S);
        let mut out = Vec::new();
        let mut total = 0.0;
        for s in self.samples.iter().rev() {
            if since.is_some_and(|since| s.t < since) || s.t < oldest {
                break;
            }
            if s.draws < MENU_DRAWS || !keep(s) {
                continue;
            }
            out.push(*s);
            total += s.secs;
            if total >= seconds {
                break;
            }
        }
        out.reverse();
        out
    }

    /// The last `seconds` of log time, without the 20 s after a load or a menu.
    fn recent(&self, seconds: f64) -> Vec<Sample> {
        let Some(end) = self.samples.back().map(|s| s.t) else {
            return Vec::new();
        };
        let mut calm_from: Option<f64> = None;
        let mut out = Vec::new();
        for s in &self.samples {
            if s.draws < MENU_DRAWS {
                calm_from = Some(s.t + 20.0);
                continue;
            }
            if s.t >= end - seconds && calm_from.is_none_or(|c| s.t >= c) {
                out.push(*s);
            }
        }
        out
    }

    pub fn cap(&self) -> f64 {
        self.setting("frame_rate")
            .and_then(|v| v.parse().ok())
            .unwrap_or(30.0)
    }

    /// The city verdict the tuner refines the render size from.
    pub fn city(&self) -> CityVerdict {
        let heavy = self.window(CITY_S, |s| s.draws >= HEAVY_DRAWS);
        let st = Stats::of(&heavy);
        let cap = self.cap();
        match st {
            Some(st) => CityVerdict {
                secs: st.secs,
                gpu: st.gpu,
                holds: st.avg >= cap - 0.7 && st.low >= cap - 2.0,
            },
            None => CityVerdict {
                secs: 0.0,
                gpu: None,
                holds: true,
            },
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CityVerdict {
    pub secs: f64,
    pub gpu: Option<f64>,
    pub holds: bool,
}

#[derive(Clone, Copy, Debug)]
pub struct Stats {
    pub secs: f64,
    pub avg: f64,
    pub low: f64,
    pub gpu: Option<f64>,
    pub longest: Option<f64>,
}

impl Stats {
    pub fn of(samples: &[Sample]) -> Option<Stats> {
        let secs: f64 = samples.iter().map(|s| s.secs).sum();
        if secs <= 0.0 {
            return None;
        }
        let avg = samples.iter().map(|s| s.secs * s.fps).sum::<f64>() / secs;
        let mut fps: Vec<f64> = samples.iter().map(|s| s.fps).collect();
        fps.sort_by(f64::total_cmp);
        let low = if fps.len() >= 5 {
            fps[(fps.len() * 5 / 100).saturating_sub(1)]
        } else {
            fps[0]
        };
        let busy: Vec<&Sample> = samples.iter().filter(|s| s.busy.is_some()).collect();
        let bsecs: f64 = busy.iter().map(|s| s.secs).sum();
        let gpu = (bsecs > 0.0).then(|| {
            busy.iter()
                .map(|s| s.secs * s.busy.unwrap_or(0.0))
                .sum::<f64>()
                / bsecs
        });
        let longest = samples.iter().filter_map(|s| s.longest).reduce(f64::max);
        Some(Stats {
            secs,
            avg,
            low,
            gpu,
            longest,
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Level {
    Bad,
    Warn,
    Good,
    Info,
}

#[derive(Clone, Debug)]
pub struct Advice {
    pub level: Level,
    pub title: String,
    pub detail: String,
}

fn adv(level: Level, title: impl Into<String>, detail: impl Into<String>) -> Advice {
    Advice {
        level,
        title: title.into(),
        detail: detail.into(),
    }
}

const QUALITY: [&str; 4] = ["low", "medium", "high", "ultra"];

/// Ladders of the settings the advice moves, and their F10 names.
fn ladder(key: &str) -> Option<(&'static [&'static str], &'static str)> {
    Some(match key {
        "upscaler_mode" => (
            &[
                "50%", "55%", "58%", "61%", "63%", "65%", "67%", "71%", "77%",
            ],
            "Upscaler mode",
        ),
        "frame_generation" => (&["off", "2x", "3x", "4x"], "Frame generation"),
        "rt_directional_shadows" => (&QUALITY, "Ray-traced sun shadows"),
        "reflection_quality" => (&QUALITY, "Reflection quality"),
        "lighting_quality" => (&QUALITY, "Lighting quality"),
        "texture_streaming_quality" => (&QUALITY, "Texture streaming quality"),
        "directional_screen_space_shadow_quality" => {
            (&["0", "1", "2", "3"], "Sun screen-space shadows")
        }
        "ssro_sample_count" => (&["1", "2", "4", "8"], "Screen-space samples"),
        "texture_distance_all" => (
            &["0.25", "0.5", "0.75", "1", "1.5", "2", "4"],
            "Texture distance, all",
        ),
        _ => return None,
    })
}

fn norm(key: &str, v: &str) -> String {
    let v = v.trim().to_ascii_lowercase();
    if key == "upscaler_mode" {
        let named = match v.as_str() {
            "native" => "100%",
            "ultra quality" => "77%",
            "quality" => "67%",
            "balanced" => "58%",
            "performance" => "50%",
            _ => "",
        };
        if !named.is_empty() {
            return named.into();
        }
        if let Ok(f) = v.trim_end_matches('%').parse::<f64>() {
            let f = if f <= 1.0 { f * 100.0 } else { f };
            return format!("{}%", f.round());
        }
    }
    v
}

fn position(key: &str, v: &str) -> Option<f64> {
    let (lad, _) = ladder(key)?;
    let v = norm(key, v);
    if let Some(i) = lad.iter().position(|x| *x == v) {
        return Some(i as f64);
    }
    if key == "upscaler_mode" {
        let f: f64 = v.trim_end_matches('%').parse().ok()?;
        let i = lad
            .iter()
            .position(|x| x.trim_end_matches('%').parse::<f64>().unwrap_or(0.0) > f)
            .unwrap_or(lad.len());
        return Some(i as f64 - 0.5);
    }
    None
}

fn step(key: &str, v: &str, up: bool) -> Option<&'static str> {
    let (lad, _) = ladder(key)?;
    let p = position(key, v)?;
    let i = if up { p.floor() + 1.0 } else { p.ceil() - 1.0 };
    (i >= 0.0 && (i as usize) < lad.len()).then(|| lad[i as usize])
}

const LOWER: [(&str, &str, &str); 7] = [
    (
        "directional_screen_space_shadow_quality",
        "0",
        "the ray-traced sun shadows already draw these",
    ),
    (
        "ssro_sample_count",
        "2",
        "small loss in screen-space reflections and occlusion",
    ),
    (
        "rt_directional_shadows",
        "medium",
        "fewer rays a pixel; Ray Reconstruction hides most of the noise",
    ),
    ("lighting_quality", "medium", "slightly flatter lighting"),
    (
        "reflection_quality",
        "medium",
        "softer reflections on glass and wet roads",
    ),
    (
        "frame_generation",
        "2x",
        "frame generation itself takes GPU time",
    ),
    (
        "upscaler_mode",
        "50%",
        "the last resort: it costs the most clarity",
    ),
];
const RAISE: [(&str, &str, &str); 4] = [
    (
        "upscaler_mode",
        "71%",
        "render size is the biggest clarity gain",
    ),
    ("rt_directional_shadows", "high", "cleaner sun shadows"),
    ("reflection_quality", "high", "sharper reflections"),
    ("lighting_quality", "high", "richer lighting"),
];

fn line(t: &Tail, key: &str, target: &str) -> String {
    let (_, name) = ladder(key).unwrap_or((&[], ""));
    format!(
        "{name}: {} → {target}",
        t.setting(key)
            .map(|v| norm(key, v))
            .unwrap_or_else(|| "?".into())
    )
}

fn upscale_est(busy: f64, old: &str, new: &str) -> Option<f64> {
    let a: f64 = norm("upscaler_mode", old)
        .trim_end_matches('%')
        .parse()
        .ok()?;
    let b: f64 = new.trim_end_matches('%').parse().ok()?;
    Some(busy * (0.25 + 0.75 * (b / a).powi(2)))
}

pub struct Report {
    pub scene: &'static str,
    pub now: Option<Stats>,
    pub cap: f64,
    pub advice: Vec<Advice>,
}

pub fn judge(t: &Tail) -> Report {
    let cap = t.cap();
    let interval = 1000.0 / cap;
    let now15 = t.window(15.0, |_| true);
    let scene = if now15.is_empty() {
        "menu / loading"
    } else if now15.iter().map(|s| s.draws as f64).sum::<f64>() / now15.len() as f64
        >= HEAVY_DRAWS as f64
    {
        "city / driving"
    } else {
        "on foot / quiet"
    };
    let now = Stats::of(&t.window(20.0, |_| true));
    let mut out = Vec::new();
    let win = t.window(WINDOW_S, |_| true);
    let all = Stats::of(&win);
    let heavy = Stats::of(&t.window(CITY_S, |s| s.draws >= HEAVY_DRAWS));
    if win.is_empty() {
        out.push(adv(Level::Info, "Waiting for gameplay", "Advice starts after 4 minutes of play, so fps can settle (menus, loading and the 10 s after a setting change are not counted). Everything is recorded from the start."));
        return Report {
            scene,
            now,
            cap,
            advice: out,
        };
    }
    let city = heavy.filter(|h| h.secs >= MIN_JUDGE_S);
    let judged = city.or(all.filter(|a| a.secs >= MIN_JUDGE_S));
    let where_ = if city.is_some() {
        "in the city"
    } else {
        "so far"
    };
    match judged {
        None => out.push(adv(
            Level::Info,
            format!(
                "Settling… {:.1} of {:.0} min of play recorded",
                all.map_or(0.0, |a| a.secs) / 60.0,
                MIN_JUDGE_S / 60.0
            ),
            "Play normally; drive through the city for the most useful advice.",
        )),
        Some(st) => {
            let gpu = st.gpu.unwrap_or(0.0);
            let holds = st.avg >= cap - 0.7 && st.low >= cap - 2.0;
            if !holds && gpu >= 88.0 {
                out.push(adv(
                    Level::Bad,
                    format!("The card cannot hold {cap:.0} fps {where_}"),
                    format!(
                        "Average {:.1}, worst 5% {:.1}, GPU {gpu:.0}% busy. Lower one setting:",
                        st.avg, st.low
                    ),
                ));
                let mut n = 0;
                for (key, floor, why) in LOWER {
                    let Some(cur) = t.setting(key) else { continue };
                    let (Some(p), Some(pf)) = (position(key, cur), position(key, floor)) else {
                        continue;
                    };
                    if p <= pf {
                        continue;
                    }
                    let Some(target) = step(key, cur, false) else {
                        continue;
                    };
                    let mut why = why.to_owned();
                    if key == "upscaler_mode"
                        && let Some(e) = upscale_est(gpu, cur, target)
                    {
                        why += &format!(" (GPU about {e:.0}%)");
                    }
                    out.push(adv(
                        if n == 0 { Level::Bad } else { Level::Warn },
                        line(t, key, target),
                        why,
                    ));
                    n += 1;
                    if n == 2 {
                        break;
                    }
                }
            } else if !holds && gpu < 75.0 {
                out.push(adv(Level::Warn, format!("Below {cap:.0} fps {where_}, but the card is only {gpu:.0}% busy"), "The game's own thread or streaming is the limit, not graphics: lowering graphics settings will not help much."));
            } else if holds && gpu <= 80.0 && city.is_none() {
                out.push(adv(Level::Good, format!("Steady {cap:.0} fps so far, GPU {gpu:.0}% busy"), "Drive through the city for a minute before raising anything: it is the heaviest place."));
            } else if holds && gpu <= 80.0 {
                out.push(adv(
                    Level::Good,
                    format!("Room to spare {where_}: GPU {gpu:.0}% busy at a steady {cap:.0} fps"),
                    "Raise one setting, then play a minute in the city again:",
                ));
                let mut n = 0;
                for (key, ceil, why) in RAISE {
                    let Some(cur) = t.setting(key) else { continue };
                    let (Some(p), Some(pc)) = (position(key, cur), position(key, ceil)) else {
                        continue;
                    };
                    if p >= pc {
                        continue;
                    }
                    let Some(target) = step(key, cur, true) else {
                        continue;
                    };
                    let mut why = why.to_owned();
                    if key == "upscaler_mode" {
                        match upscale_est(gpu, cur, target) {
                            Some(e) if e <= 90.0 => why += &format!(" (GPU about {e:.0}%)"),
                            _ => continue,
                        }
                    }
                    out.push(adv(
                        if n == 0 { Level::Good } else { Level::Info },
                        line(t, key, target),
                        why,
                    ));
                    n += 1;
                    if n == 2 {
                        break;
                    }
                }
            } else if holds {
                out.push(adv(
                    Level::Good,
                    format!("Steady {cap:.0} fps {where_}, GPU {gpu:.0}% busy"),
                    "Balanced: no change needed.",
                ));
            } else {
                out.push(adv(
                    Level::Warn,
                    format!("Some drops {where_}"),
                    format!("Average {:.1}, worst 5% {:.1}.", st.avg, st.low),
                ));
            }
        }
    }
    let recent = t.recent(60.0);
    let spikes: Vec<&Sample> = recent
        .iter()
        .filter(|s| s.longest.is_some_and(|l| l > interval * 1.8))
        .collect();
    if spikes.len() >= 2 {
        let worst = spikes.iter().filter_map(|s| s.longest).fold(0.0, f64::max);
        let making = recent.iter().map(|s| s.making).max().unwrap_or(0);
        out.push(adv(
            Level::Warn,
            format!("Hitches: {} in the last minute (worst {worst:.0} ms)", spikes.len()),
            if making > 0 {
                format!("{making} pipelines are still being compiled: this settles by itself in a new area.")
            } else {
                "Not shader compiling, so most likely streaming. Texture upgrades a frame 40 → 20 spreads texture loading over more frames.".into()
            },
        ));
    }
    if recent.iter().any(|s| s.dropped > 0) {
        out.push(adv(
            Level::Info,
            "Some objects were skipped for a missing pipeline",
            "They pop in once compiled.",
        ));
    }
    if let Some((used, budget)) = t.vram {
        let share = used as f64 / budget.max(1) as f64;
        if share >= 0.93 {
            out.push(adv(Level::Bad, format!("Video memory nearly full: {:.1} of {:.1} GB", used as f64 / 1024.0, budget as f64 / 1024.0), "Full memory causes stutter and blurry textures: lower Texture distance, all or Texture streaming quality."));
        } else if share <= 0.78 && all.is_some_and(|a| a.secs >= 120.0) {
            out.push(adv(Level::Info, format!("{:.1} GB of video memory free", (budget - used) as f64 / 1024.0), "Memory-only upgrades cost almost no fps: Texture streaming quality ultra, Weapon texture limit ultra, Imposter quality high."));
        }
    }
    Report {
        scene,
        now,
        cap,
        advice: out,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_log_is_read_into_samples_and_judged() {
        let dir = std::env::temp_dir().join(format!("larp-advisor-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut log = String::from(
            "2026-12-11T23:33:37.0Z  INFO larp: settings       x\\settings.ini: 30 of 116 options set: frame_rate=30, upscaler_mode=59%, rt_directional_shadows=high, reflection_quality=high, lighting_quality=high, directional_screen_space_shadow_quality=2, ssro_sample_count=4\n",
        );
        for i in 0..60 {
            let s = 10 + i * 5;
            log += &format!(
                "2026-12-11T23:{:02}:{:02}.1Z  INFO larp_gpu::host: times between presents over 150  frames: shortest 32.5 ms, median 33.3, 95th percentile 33.7, 99th 33.9, longest 34.0; change\n",
                34 + s / 60,
                s % 60
            );
            log += &format!(
                "2026-12-11T23:{:02}:{:02}.2Z  INFO larp_gpu::host: 28.5 fps, 35.1 ms/frame (2.8 ms  preparing: copies), 9000 draws/frame; dropped per frame: 0 without a host pipeline (0 being made), 0 indirect executions; the card about 95% busy\n",
                34 + s / 60,
                s % 60
            );
            log += &format!(
                "2026-12-11T23:{:02}:{:02}.3Z  INFO larp_gpu::host:   card memory, the system's count:  the card's own in use 11000 MB of a budget of 15000 MB, the PC's\n",
                34 + s / 60,
                s % 60
            );
        }
        std::fs::write(dir.join("a.log"), log).unwrap();
        let mut t = Tail::default();
        t.poll(&dir);
        assert_eq!(t.samples.len(), 60); // the last record (a memory line) waits for the next one
        assert_eq!(t.vram, Some((11000, 15000)));
        let r = judge(&t);
        assert_eq!(r.scene, "city / driving");
        assert_eq!(r.advice[0].level, Level::Bad);
        assert!(
            r.advice[1]
                .title
                .starts_with("Sun screen-space shadows: 2 → 1"),
            "{:?}",
            r.advice
        );
        let city = t.city();
        assert!(!city.holds && city.gpu.unwrap() > 94.0);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
