//! LarpLauncher: the one program a player starts. Setup checks with their fixes (game folder,
//! NVIDIA's and Microsoft's files, the driver's shader heap), settings tuned to the PC, Play,
//! the performance advisor while the game runs, and signed updates (off unless turned on).
#![windows_subsystem = "windows"]

mod advisor;
mod checks;
mod config;
mod hw;
mod paths;
mod play;
mod tune;
mod update;
mod util;

use std::io::BufRead;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use eframe::egui::{self, Color32, RichText};

use checks::{Check, Fix, State};
use config::{Config, Console, Controls};

#[derive(Clone, Copy, PartialEq, Eq)]
enum Tab {
    Play,
    Setup,
    Graphics,
    Performance,
    Updates,
}

/// Work done off the window's thread: its lines so far and, once done, its outcome.
struct Job {
    title: String,
    lines: Arc<Mutex<Vec<String>>>,
    done: Arc<Mutex<Option<Result<String, String>>>>,
}

impl Job {
    fn spawn(
        ctx: &egui::Context,
        title: &str,
        work: impl FnOnce(&dyn Fn(String)) -> Result<String, String> + Send + 'static,
    ) -> Job {
        let lines = Arc::new(Mutex::new(Vec::new()));
        let done = Arc::new(Mutex::new(None));
        let (l, d, c) = (lines.clone(), done.clone(), ctx.clone());
        std::thread::spawn(move || {
            let say = |s: String| {
                l.lock().unwrap().push(s);
                c.request_repaint();
            };
            let r = work(&say);
            *d.lock().unwrap() = Some(r);
            c.request_repaint();
        });
        Job {
            title: title.into(),
            lines,
            done,
        }
    }
    fn finished(&self) -> Option<Result<String, String>> {
        self.done.lock().unwrap().clone()
    }
}

const GREEN: Color32 = Color32::from_rgb(123, 216, 143);
const ORANGE: Color32 = Color32::from_rgb(255, 180, 84);
const RED: Color32 = Color32::from_rgb(255, 107, 107);
const GREY: Color32 = Color32::from_rgb(154, 164, 178);

struct App {
    paths: paths::Paths,
    cfg: Config,
    hw: hw::Hardware,
    plan: tune::Plan,
    tab: Tab,
    heap: Arc<Mutex<Option<Check>>>,
    checks: Vec<Check>,
    checks_at: Instant,
    job: Option<Job>,
    message: Option<(bool, String)>,
    child: Option<std::process::Child>,
    child_log: Option<std::path::PathBuf>,
    tail: advisor::Tail,
    report: Option<advisor::Report>,
    polled: Instant,
    settings_text: String,
    settings_at: Instant,
    on_top: bool,
    confirm_updates: bool,
    release: Arc<Mutex<Option<Result<update::Release, String>>>>,
    game_running: bool,
    /// Tuned rows the player keeps out of Apply (their own choice stays).
    skip: std::collections::BTreeSet<&'static str>,
    skip_seeded: bool,
}

fn long_ago() -> Instant {
    Instant::now()
        .checked_sub(Duration::from_secs(600))
        .unwrap_or_else(Instant::now)
}

impl App {
    fn new(ctx: &egui::Context) -> App {
        util::lower_own_priority();
        let paths = paths::Paths::find();
        let cfg = Config::load(&paths.config_file());
        let hw = hw::detect();
        let plan = tune::plan(&hw, cfg.tuned_upscale);
        let mut app = App {
            paths,
            cfg,
            hw,
            plan,
            tab: Tab::Play,
            heap: Arc::new(Mutex::new(None)),
            checks: Vec::new(),
            checks_at: long_ago(),
            job: None,
            message: None,
            child: None,
            child_log: None,
            tail: advisor::Tail::default(),
            report: None,
            polled: long_ago(),
            settings_text: String::new(),
            settings_at: long_ago(),
            on_top: false,
            confirm_updates: false,
            release: Arc::new(Mutex::new(None)),
            game_running: false,
            skip: std::collections::BTreeSet::new(),
            skip_seeded: false,
        };
        app.check_heap(ctx);
        if app.cfg.updates && app.cfg.last_update_check != util::day_number() {
            app.check_updates(ctx);
        }
        app
    }

    fn check_heap(&self, ctx: &egui::Context) {
        if self.hw.vendor != hw::Vendor::Nvidia || !self.paths.larp_exe().is_file() {
            return;
        }
        let (heap, p, c) = (self.heap.clone(), self.paths.clone(), ctx.clone());
        std::thread::spawn(move || {
            *heap.lock().unwrap() = Some(checks::shader_heap(&p));
            c.request_repaint();
        });
    }

    fn check_updates(&mut self, ctx: &egui::Context) {
        self.cfg.last_update_check = util::day_number();
        self.cfg.save(&self.paths.config_file());
        let (slot, c) = (self.release.clone(), ctx.clone());
        *slot.lock().unwrap() = None;
        std::thread::spawn(move || {
            *slot.lock().unwrap() = Some(update::latest());
            c.request_repaint();
        });
    }

    fn refresh(&mut self) {
        if self.checks_at.elapsed() > Duration::from_secs(3) {
            let heap = self.heap.lock().unwrap().clone();
            self.checks = checks::run(
                &self.paths,
                self.hw.vendor == hw::Vendor::Nvidia,
                &heap,
                self.cfg.nvidia_app_done,
            );
            let was_running = self.game_running;
            self.game_running = util::process_running("larp.exe");
            self.checks_at = Instant::now();
            if was_running && !self.game_running && self.child.is_none() {
                self.after_session();
            }
        }
        if self.settings_at.elapsed() > Duration::from_secs(3) {
            self.settings_text =
                std::fs::read_to_string(self.paths.settings_ini()).unwrap_or_default();
            self.settings_at = Instant::now();
        }
        if self.polled.elapsed() > Duration::from_secs(2) {
            self.tail.poll(&self.paths.logs());
            self.report = Some(advisor::judge(&self.tail));
            self.polled = Instant::now();
        }
        if let Some(child) = &mut self.child
            && let Ok(Some(status)) = child.try_wait()
        {
            let log = self
                .child_log
                .as_ref()
                .map(|p| p.display().to_string())
                .unwrap_or_default();
            self.message = Some((
                status.success(),
                format!("The game ended ({status}). Log: {log}"),
            ));
            self.child = None;
            self.game_running = false;
            self.after_session();
        }
        if let Some(job) = &self.job
            && let Some(r) = job.finished()
        {
            self.message = Some(match r {
                Ok(s) => (true, format!("{}: {s}", job.title)),
                Err(e) => (false, format!("{}: {e}", job.title)),
            });
            self.job = None;
            self.checks_at = long_ago();
            self.settings_at = long_ago();
        }
    }

    /// The render size correction from the last city play, if that play was at the render size
    /// set now (so a correction is made once, not again from the same session).
    fn suggestion(&self) -> Option<(u32, String)> {
        let pct = |v: &str| v.trim().trim_end_matches('%').parse::<u32>().ok();
        let now = tune::read_value(&self.settings_text, "upscaler_mode").and_then(|v| pct(&v))?;
        let played = self.tail.setting("upscaler_mode").and_then(pct)?;
        if now != played {
            return None;
        }
        tune::refine(Some(now), &self.tail.city())
    }

    /// Sets the render size from play: in settings.ini, and as the tuned value.
    fn set_upscale(&mut self, pct: u32, why: &str) -> Result<String, String> {
        tune::apply(&self.paths, &[("upscaler_mode".into(), format!("{pct}%"))])?;
        self.cfg.tuned_upscale = Some(pct);
        self.cfg.save(&self.paths.config_file());
        self.plan = tune::plan(&self.hw, self.cfg.tuned_upscale);
        self.settings_text = std::fs::read_to_string(self.paths.settings_ini()).unwrap_or_default();
        Ok(format!(
            "Render size set to {pct}% ({why}); Graphics shows it as the tuned value."
        ))
    }

    /// When the game ends: read the rest of its log and, with automatic adjustment on, move the
    /// render size one step toward the target load.
    fn after_session(&mut self) {
        for _ in 0..8 {
            self.tail.poll(&self.paths.logs());
        }
        self.report = Some(advisor::judge(&self.tail));
        self.settings_text = std::fs::read_to_string(self.paths.settings_ini()).unwrap_or_default();
        if !self.cfg.auto_adjust {
            return;
        }
        if let Some((pct, why)) = self.suggestion() {
            let r = self.set_upscale(pct, &why);
            self.message = Some(match r {
                Ok(s) => (true, format!("Adjusted automatically: {s}")),
                Err(e) => (false, format!("Automatic adjustment not made: {e}")),
            });
        }
    }

    fn blocking_problems(&self) -> Vec<&Check> {
        self.checks
            .iter()
            .filter(|c| c.state == State::Missing && c.fix != Some(Fix::ShaderHeap))
            .collect()
    }

    fn run_fix(&mut self, fix: Fix, ctx: &egui::Context) {
        match fix {
            Fix::PickGameFolder => {
                if let Some(dir) = rfd::FileDialog::new()
                    .set_title("The folder with game_scarlett_master.exe")
                    .pick_folder()
                {
                    self.message = Some(match paths::game_dir_problem(&dir) {
                        Some(problem) => (false, format!("{}: {problem}", dir.display())),
                        None => match self.paths.set_game_dir(&dir) {
                            Ok(()) => (true, format!("Game folder set: {}", dir.display())),
                            Err(e) => (false, format!("game-dir.txt: {e}")),
                        },
                    });
                    self.checks_at = long_ago();
                }
            }
            Fix::DownloadFiles => {
                let Some(script) = self.paths.setup_script() else {
                    self.message = Some((
                        false,
                        "setup-required-files.ps1 is missing (scripts folder)".into(),
                    ));
                    return;
                };
                let root = self.paths.root.clone();
                self.job = Some(Job::spawn(
                    ctx,
                    "Download NVIDIA and DirectX files",
                    move |say| {
                        use std::os::windows::process::CommandExt;
                        let mut child = std::process::Command::new("powershell.exe")
                            .args(["-NoProfile", "-ExecutionPolicy", "Bypass", "-File"])
                            .arg(&script)
                            .arg("-Root")
                            .arg(&root)
                            .stdout(std::process::Stdio::piped())
                            .stderr(std::process::Stdio::piped())
                            .creation_flags(util::CREATE_NO_WINDOW)
                            .spawn()
                            .map_err(|e| e.to_string())?;
                        let err = child.stderr.take();
                        let errs = std::thread::spawn(move || {
                            let mut s = String::new();
                            if let Some(e) = err {
                                for l in std::io::BufReader::new(e).lines().map_while(Result::ok) {
                                    s.push_str(&l);
                                    s.push('\n');
                                }
                            }
                            s
                        });
                        if let Some(out) = child.stdout.take() {
                            for l in std::io::BufReader::new(out).lines().map_while(Result::ok) {
                                say(l);
                            }
                        }
                        let status = child.wait().map_err(|e| e.to_string())?;
                        let errs = errs.join().unwrap_or_default();
                        if status.success() {
                            Ok("done, signatures checked".into())
                        } else {
                            Err(errs.trim().lines().last().unwrap_or("failed").to_owned())
                        }
                    },
                ));
            }
            Fix::ShaderHeap => {
                let mb = if self.hw.vram_mb >= 11 * 1024 {
                    2048
                } else {
                    1024
                };
                if util::run_elevated(&self.paths.larp_exe(), &format!("nv-profile --mb {mb}")) {
                    self.message = Some((
                        true,
                        format!(
                            "Shader heap set to {mb} MiB (approved as Administrator). Checking again…"
                        ),
                    ));
                    let (heap, p, c) = (self.heap.clone(), self.paths.clone(), ctx.clone());
                    std::thread::spawn(move || {
                        std::thread::sleep(Duration::from_secs(4));
                        *heap.lock().unwrap() = Some(checks::shader_heap(&p));
                        c.request_repaint();
                    });
                } else {
                    self.message = Some((
                        false,
                        "The Administrator prompt was declined or failed.".into(),
                    ));
                }
            }
            Fix::NvidiaApp => {
                self.cfg.nvidia_app_done = !self.cfg.nvidia_app_done;
                self.cfg.save(&self.paths.config_file());
                self.checks_at = long_ago();
            }
        }
    }

    // ------------------------------------------------------------------ tabs

    fn tab_play(&mut self, ui: &mut egui::Ui) {
        ui.heading("LarpCity fork");
        ui.label(RichText::new(self.hw.summary()).weak());
        ui.add_space(8.0);
        let problems: Vec<String> = self
            .blocking_problems()
            .iter()
            .map(|c| c.name.to_owned())
            .collect();
        let running = self.child.is_some() || self.game_running;
        ui.horizontal(|ui| {
            ui.label("Controls:");
            let before = self.cfg.controls;
            egui::ComboBox::from_id_salt("controls")
                .selected_text(match self.cfg.controls {
                    Controls::Xbox => "Gamepad (Xbox buttons)",
                    Controls::PlayStation => "Gamepad (PlayStation buttons)",
                    Controls::Keyboard => "Keyboard and mouse",
                })
                .show_ui(ui, |ui| {
                    ui.selectable_value(
                        &mut self.cfg.controls,
                        Controls::Xbox,
                        "Gamepad (Xbox buttons)",
                    );
                    ui.selectable_value(
                        &mut self.cfg.controls,
                        Controls::PlayStation,
                        "Gamepad (PlayStation buttons)",
                    );
                    ui.selectable_value(
                        &mut self.cfg.controls,
                        Controls::Keyboard,
                        "Keyboard and mouse",
                    );
                });
            ui.label("  Profile:");
            let before_console = self.cfg.console;
            egui::ComboBox::from_id_salt("console")
                .selected_text(match self.cfg.console {
                    Console::SeriesX => "Series X (12 GB+ cards)",
                    Console::SeriesS => "Series S (8 GB cards)",
                })
                .show_ui(ui, |ui| {
                    ui.selectable_value(
                        &mut self.cfg.console,
                        Console::SeriesX,
                        "Series X (12 GB+ cards)",
                    );
                    ui.selectable_value(
                        &mut self.cfg.console,
                        Console::SeriesS,
                        "Series S (8 GB cards)",
                    );
                });
            if before != self.cfg.controls || before_console != self.cfg.console {
                self.cfg.save(&self.paths.config_file());
            }
        });
        ui.add_space(10.0);
        let can_play = problems.is_empty() && !running;
        let label = if running { "Game running" } else { "▶  Play" };
        if ui
            .add_enabled(
                can_play,
                egui::Button::new(RichText::new(label).size(22.0))
                    .min_size(egui::vec2(220.0, 48.0)),
            )
            .clicked()
        {
            match play::start(&self.paths, &self.cfg, &self.hw) {
                Ok((child, log)) => {
                    self.message = Some((
                        true,
                        format!(
                            "Started. The first start compiles pipelines at the loading screen (a few minutes). Log: {}",
                            log.display()
                        ),
                    ));
                    self.child = Some(child);
                    self.child_log = Some(log);
                    self.tail = advisor::Tail::default();
                    self.game_running = true;
                }
                Err(e) => self.message = Some((false, e)),
            }
        }
        if !problems.is_empty() {
            ui.colored_label(
                ORANGE,
                format!("Before playing, fix in Setup: {}", problems.join(", ")),
            );
            if ui.button("Open Setup").clicked() {
                self.tab = Tab::Setup;
            }
        }
        if !self.paths.settings_ini().is_file() {
            ui.add_space(6.0);
            ui.colored_label(GREY, "No settings yet: Graphics > Apply sets them for this PC (recommended before the first start).");
        }
        ui.add_space(8.0);
        let mut top = self.cfg.on_top_while_playing;
        if ui
            .checkbox(
                &mut top,
                "Keep this window on top while the game runs (performance panel)",
            )
            .changed()
        {
            self.cfg.on_top_while_playing = top;
            self.cfg.save(&self.paths.config_file());
        }
        if running {
            ui.separator();
            self.performance_panel(ui, true);
        }
    }

    fn tab_setup(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        ui.heading("Setup");
        ui.label(RichText::new(format!("Larp folder: {}", self.paths.root.display())).weak());
        ui.add_space(6.0);
        let mut fix_clicked = None;
        let busy = self.job.is_some();
        for c in &self.checks {
            ui.horizontal(|ui| {
                let (mark, color) = match c.state {
                    State::Ok => ("✔", GREEN),
                    State::Missing => ("✖", RED),
                    State::Info => ("•", ORANGE),
                };
                ui.colored_label(color, RichText::new(mark).size(16.0));
                ui.vertical(|ui| {
                    ui.set_max_width(ui.available_width() - 170.0);
                    ui.label(RichText::new(c.name).strong());
                    ui.label(RichText::new(&c.detail).weak());
                });
                if let Some(fix) = c.fix {
                    let text = match fix {
                        Fix::PickGameFolder => "Choose…",
                        Fix::DownloadFiles if c.state == State::Ok => "Download again",
                        Fix::DownloadFiles => "Download (410 MB)",
                        Fix::ShaderHeap if c.state == State::Ok => "Set again",
                        Fix::ShaderHeap => "Fix (Administrator)",
                        Fix::NvidiaApp if c.state == State::Ok => "Mark as not done",
                        Fix::NvidiaApp => "I did this",
                    };
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.add_enabled(!busy, egui::Button::new(text)).clicked() {
                            fix_clicked = Some(fix);
                        }
                    });
                }
            });
            ui.add_space(4.0);
        }
        if let Some(fix) = fix_clicked {
            self.run_fix(fix, ctx);
        }
        ui.separator();
        ui.horizontal(|ui| {
            if ui.button("Open the Larp folder").clicked() {
                util::open(&self.paths.root.display().to_string());
            }
            if ui.button("NVIDIA App settings (README)").clicked() {
                util::open("https://github.com/Amelo32/larp#readme");
            }
            if ui.button("Check again").clicked() {
                self.checks_at = long_ago();
                self.check_heap(ctx);
            }
        });
        if let Some(job) = &self.job {
            ui.separator();
            ui.label(RichText::new(format!("{}…", job.title)).strong());
            egui::ScrollArea::vertical()
                .max_height(160.0)
                .stick_to_bottom(true)
                .show(ui, |ui| {
                    for l in job.lines.lock().unwrap().iter() {
                        ui.monospace(l);
                    }
                });
        }
    }

    fn tab_graphics(&mut self, ui: &mut egui::Ui) {
        ui.heading("Graphics: tuned to this PC");
        ui.label(RichText::new(self.hw.summary()).weak());
        ui.label(format!(
            "Aim: a steady 30 fps with the clearest picture. Card speed {:.0}% of an RTX 5080 · output {}x{} · render size {}%.",
            self.plan.score * 100.0,
            self.plan.resolution.0,
            self.plan.resolution.1,
            self.plan.upscale
        ));
        for n in &self.plan.notes {
            ui.colored_label(ORANGE, n);
        }
        if self.plan.adjusted {
            ui.horizontal(|ui| {
                ui.label(RichText::new(format!(
                    "Render size {}% was adjusted from your play (the estimate for this PC is {}%).",
                    self.plan.upscale, self.plan.estimate
                )).weak());
                if ui.small_button("Use the estimate").clicked() {
                    self.cfg.tuned_upscale = None;
                    self.cfg.save(&self.paths.config_file());
                    self.plan = tune::plan(&self.hw, None);
                }
            });
        }
        let mut auto = self.cfg.auto_adjust;
        if ui
            .checkbox(&mut auto, format!("Adjust the render size by itself after each session (one step at a time, toward about {:.0}% GPU busy in the city)", tune::TARGET_BUSY))
            .changed()
        {
            self.cfg.auto_adjust = auto;
            self.cfg.save(&self.paths.config_file());
        }
        // The correction from the last city play, when it is not made automatically.
        if let Some((pct, why)) = self.suggestion() {
            ui.add_space(6.0);
            ui.group(|ui| {
                ui.label(RichText::new("From your last play").strong());
                ui.label(&why);
                if ui
                    .add_enabled(
                        !self.game_running,
                        egui::Button::new(format!("Set the upscaler to {pct}%")),
                    )
                    .clicked()
                {
                    let r = self.set_upscale(pct, &why);
                    self.message = Some(match r {
                        Ok(s) => (true, s),
                        Err(e) => (false, e),
                    });
                }
            });
        }
        ui.add_space(6.0);
        let current = |key: &str| {
            tune::read_value(&self.settings_text, key).unwrap_or_else(|| "default".into())
        };
        // Rows where the player already chose something other than the game's default are
        // left unticked at first: a tuning should not undo their own change unasked.
        if !self.skip_seeded && !self.settings_text.is_empty() {
            for l in &self.plan.lines {
                let now = current(l.key);
                if now != l.value
                    && now != "default"
                    && !matches!(
                        l.key,
                        "resolution" | "upscaler_mode" | "upscaler" | "frame_generation"
                    )
                {
                    self.skip.insert(l.key);
                }
            }
            self.skip_seeded = true;
        }
        let chosen: Vec<(String, String)> = self
            .plan
            .lines
            .iter()
            .filter(|l| current(l.key) != l.value && !self.skip.contains(l.key))
            .map(|l| (l.key.to_owned(), l.value.clone()))
            .collect();
        let changes = chosen.len();
        ui.horizontal(|ui| {
            let text = if changes == 0 {
                "Nothing ticked to change".to_owned()
            } else {
                format!("Apply {changes} ticked changes")
            };
            if ui
                .add_enabled(changes > 0 && !self.game_running, egui::Button::new(text))
                .clicked()
            {
                let lines = chosen.clone();
                self.message = Some(match tune::apply(&self.paths, &lines) {
                    Ok(s) => (true, s),
                    Err(e) => (false, e),
                });
                self.settings_at = long_ago();
            }
            if self.game_running {
                ui.label(RichText::new("(close the game to change settings)").weak());
            }
        });
        ui.add_space(4.0);
        egui::ScrollArea::vertical().show(ui, |ui| {
            egui::Grid::new("plan")
                .striped(true)
                .num_columns(5)
                .show(ui, |ui| {
                    for h in ["", "Setting", "Now", "Tuned", "Why"] {
                        ui.label(RichText::new(h).strong());
                    }
                    ui.end_row();
                    for l in &self.plan.lines {
                        let now = tune::read_value(&self.settings_text, l.key)
                            .unwrap_or_else(|| "default".into());
                        if now != l.value {
                            let mut on = !self.skip.contains(l.key);
                            if ui.checkbox(&mut on, "").changed() {
                                if on {
                                    self.skip.remove(l.key);
                                } else {
                                    self.skip.insert(l.key);
                                }
                            }
                        } else {
                            ui.label("");
                        }
                        ui.label(l.key);
                        ui.label(&now);
                        ui.label(if now != l.value {
                            RichText::new(&l.value).color(GREEN).strong()
                        } else {
                            RichText::new(&l.value)
                        });
                        ui.label(RichText::new(&l.why).weak());
                        ui.end_row();
                    }
                });
        });
    }

    fn performance_panel(&self, ui: &mut egui::Ui, compact: bool) {
        let Some(r) = &self.report else { return };
        ui.label(
            RichText::new(if self.tail.live() {
                format!("● {}", r.scene)
            } else {
                "○ game not running (last session)".into()
            })
            .strong(),
        );
        let fg: f64 = match self.tail.setting("frame_generation") {
            Some("2x") => 2.0,
            Some("3x") => 3.0,
            Some("4x") => 4.0,
            _ => 1.0,
        };
        let n = r.now;
        let g = n.and_then(|s| s.gpu);
        let longest = n.and_then(|s| s.longest);
        let cells: [(String, &str, Option<Color32>); 6] = [
            (
                n.map_or("–".into(), |s| format!("{:.1}", s.avg)),
                "game fps",
                n.filter(|s| s.avg < r.cap - 0.7).map(|_| ORANGE),
            ),
            (
                n.map_or("–".into(), |s| format!("{:.1}", s.low)),
                "worst 5%",
                None,
            ),
            (
                g.map_or("–".into(), |g| format!("{g:.0}%")),
                "GPU busy",
                g.and_then(|g| {
                    if g >= 90.0 {
                        Some(RED)
                    } else if g >= 82.0 {
                        Some(ORANGE)
                    } else {
                        None
                    }
                }),
            ),
            (
                self.tail.vram.map_or("–".into(), |(u, b)| {
                    format!("{:.1}/{:.0}", u as f64 / 1024.0, b as f64 / 1024.0)
                }),
                "video memory GB",
                None,
            ),
            (
                longest.map_or("–".into(), |l| format!("{l:.0} ms")),
                "longest frame",
                longest.filter(|&l| l > 1800.0 / r.cap).map(|_| ORANGE),
            ),
            (
                n.map_or("–".into(), |s| format!("{:.0}", s.avg * fg)),
                "on screen",
                None,
            ),
        ];
        egui::Grid::new(if compact { "nums-c" } else { "nums" })
            .num_columns(6)
            .spacing([18.0, 2.0])
            .show(ui, |ui| {
                for (v, label, color) in cells {
                    ui.vertical(|ui| {
                        let t = RichText::new(v).size(20.0).strong();
                        ui.label(match color {
                            Some(c) => t.color(c),
                            None => t,
                        });
                        ui.label(RichText::new(label).weak().small());
                    });
                }
                ui.end_row();
            });
        // The last five minutes: fps against the cap (green) and GPU busy (purple).
        let pts: Vec<advisor::Sample> = {
            let v: Vec<advisor::Sample> = self
                .tail
                .samples
                .iter()
                .filter(|s| s.draws >= advisor::MENU_DRAWS)
                .copied()
                .collect();
            v[v.len().saturating_sub(60)..].to_vec()
        };
        let (rect, _) = ui.allocate_exact_size(
            egui::vec2(ui.available_width(), if compact { 60.0 } else { 90.0 }),
            egui::Sense::hover(),
        );
        let painter = ui.painter_at(rect);
        painter.rect_filled(rect, 4.0, Color32::from_gray(32));
        if pts.len() >= 2 {
            let x = |i: usize| {
                rect.left() + 2.0 + i as f32 * (rect.width() - 4.0) / (pts.len() - 1) as f32
            };
            let y = |v: f64| {
                rect.bottom() - 4.0 - (v.clamp(0.0, 1.1) / 1.1) as f32 * (rect.height() - 8.0)
            };
            let fps: Vec<egui::Pos2> = pts
                .iter()
                .enumerate()
                .map(|(i, s)| egui::pos2(x(i), y(s.fps / r.cap)))
                .collect();
            let gpu: Vec<egui::Pos2> = pts
                .iter()
                .enumerate()
                .map(|(i, s)| egui::pos2(x(i), y(s.busy.unwrap_or(0.0) / 100.0)))
                .collect();
            painter.add(egui::Shape::line(
                gpu,
                egui::Stroke::new(1.5, Color32::from_rgb(199, 146, 234)),
            ));
            painter.add(egui::Shape::line(fps, egui::Stroke::new(2.0, GREEN)));
        }
        ui.label(
            RichText::new("last 5 min of play: green fps against the cap, purple GPU busy")
                .weak()
                .small(),
        );
        ui.add_space(4.0);
        for a in &r.advice {
            let color = match a.level {
                advisor::Level::Bad => RED,
                advisor::Level::Warn => ORANGE,
                advisor::Level::Good => GREEN,
                advisor::Level::Info => GREY,
            };
            ui.colored_label(color, RichText::new(&a.title).strong());
            if !a.detail.is_empty() {
                ui.label(RichText::new(&a.detail).weak());
            }
        }
        if !compact {
            if let Some(p) = &self.tail.path {
                ui.add_space(6.0);
                ui.label(
                    RichText::new(format!("log: {}", p.display()))
                        .weak()
                        .small(),
                );
            }
            ui.label(RichText::new("Change settings in game with F10 (most take effect at once); the advice measures again after each change. It only reads the log: no effect on the game.").weak().small());
        }
    }

    fn tab_updates(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        ui.heading("Updates");
        let have = update::installed(&self.paths.root);
        ui.label(format!(
            "Installed: {}",
            if have.is_empty() { "unknown" } else { &have }
        ));
        let mut on = self.cfg.updates;
        if ui
            .checkbox(
                &mut on,
                "Check the fork's GitHub releases for updates (once a day)",
            )
            .changed()
        {
            if on {
                self.confirm_updates = true;
            } else {
                self.cfg.updates = false;
                self.cfg.save(&self.paths.config_file());
            }
        }
        ui.label(RichText::new("Off by default. An update is installed only when you press Install, and only if it is signed with the fork's key and its checksum matches. Your settings, saves, cache and game folder are never touched, and the replaced files are kept in backups\\.").weak());
        if self.cfg.updates {
            ui.add_space(6.0);
            if ui.button("Check now").clicked() {
                self.check_updates(ctx);
            }
            let rel = self.release.lock().unwrap().clone();
            match rel {
                None => {
                    ui.label("…");
                }
                Some(Err(e)) => {
                    ui.colored_label(RED, e);
                }
                Some(Ok(rel)) => {
                    if update::newer(&rel.tag, &have) {
                        ui.label(RichText::new(format!("{} is available", rel.tag)).strong());
                        ui.label(RichText::new(&rel.notes).weak());
                        if rel.sig_url.is_none() {
                            ui.colored_label(
                                ORANGE,
                                "This release is not signed, so the launcher will not install it.",
                            );
                        } else if ui
                            .add_enabled(
                                self.job.is_none() && !self.game_running,
                                egui::Button::new("Install (verified)"),
                            )
                            .clicked()
                        {
                            let root = self.paths.root.clone();
                            self.job = Some(Job::spawn(ctx, "Update", move |say| {
                                update::install(&root, &rel, say)
                            }));
                        }
                    } else {
                        ui.label(format!("Up to date ({}).", rel.tag));
                    }
                }
            }
            if let Some(job) = &self.job {
                for l in job.lines.lock().unwrap().iter() {
                    ui.label(l);
                }
            }
        }
        if self.confirm_updates {
            let modal = egui::Modal::new(egui::Id::unique("updates-warning")).show(ctx, |ui| {
                ui.set_max_width(440.0);
                ui.heading("Turn on updates?");
                ui.label("The launcher will contact api.github.com once a day to look for a new release of this fork (github.com/Amelo32/larp). Nothing is installed without your click.");
                ui.add_space(4.0);
                ui.label("Before installing, it checks that the release is signed with the fork's key and that the download's checksum matches. Even so, an update changes larp.exe and its shaders: a new version can bring new bugs, and its shader changes recompile part of the pipeline cache on the next start.");
                ui.add_space(8.0);
                let mut answer = None;
                ui.horizontal(|ui| {
                    if ui.button("Turn on").clicked() {
                        answer = Some(true);
                    }
                    if ui.button("Keep off").clicked() {
                        answer = Some(false);
                    }
                });
                answer
            });
            if let Some(yes) = modal.inner {
                self.confirm_updates = false;
                if yes {
                    self.cfg.updates = true;
                    self.cfg.save(&self.paths.config_file());
                    self.check_updates(ctx);
                }
            }
        }
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.refresh();
        let want_top = self.cfg.on_top_while_playing && (self.child.is_some() || self.game_running);
        if want_top != self.on_top {
            ctx.send_viewport_cmd(egui::ViewportCommand::WindowLevel(if want_top {
                egui::WindowLevel::AlwaysOnTop
            } else {
                egui::WindowLevel::Normal
            }));
            self.on_top = want_top;
        }
        let setup_missing = !self.blocking_problems().is_empty();
        egui::Panel::top("tabs").show(ui, |ui| {
            ui.horizontal(|ui| {
                for (tab, name) in [
                    (Tab::Play, "Play"),
                    (Tab::Setup, "Setup"),
                    (Tab::Graphics, "Graphics"),
                    (Tab::Performance, "Performance"),
                    (Tab::Updates, "Updates"),
                ] {
                    let text = if tab == Tab::Setup && setup_missing {
                        RichText::new(format!("{name} !")).color(ORANGE)
                    } else {
                        RichText::new(name)
                    };
                    ui.selectable_value(&mut self.tab, tab, text);
                }
            });
        });
        if let Some((ok, msg)) = self.message.clone() {
            egui::Panel::bottom("message").show(ui, |ui| {
                ui.horizontal(|ui| {
                    if ui.small_button("✖").clicked() {
                        self.message = None;
                    }
                    ui.colored_label(if ok { GREEN } else { RED }, msg);
                });
            });
        }
        egui::CentralPanel::default().show(ui, |ui| match self.tab {
            Tab::Play => self.tab_play(ui),
            Tab::Setup => self.tab_setup(ui, &ctx),
            Tab::Graphics => self.tab_graphics(ui),
            Tab::Performance => {
                ui.heading("Performance advisor");
                egui::ScrollArea::vertical().show(ui, |ui| self.performance_panel(ui, false));
            }
            Tab::Updates => self.tab_updates(ui, &ctx),
        });
        // Quiet when idle: a repaint every 2 s for the live numbers, none faster.
        ctx.request_repaint_after(Duration::from_secs(2));
    }
}

/// `LarpLauncher --report`: what the window would show, as text (for checking a setup).
fn report() {
    let p = paths::Paths::find();
    let cfg = Config::load(&p.config_file());
    let hw = hw::detect();
    println!("root      {}", p.root.display());
    println!("hardware  {}", hw.summary());
    let heap = (hw.vendor == hw::Vendor::Nvidia).then(|| checks::shader_heap(&p));
    for c in checks::run(
        &p,
        hw.vendor == hw::Vendor::Nvidia,
        &heap,
        cfg.nvidia_app_done,
    ) {
        println!("check     {:?}  {}: {}", c.state, c.name, c.detail);
    }
    let plan = tune::plan(&hw, cfg.tuned_upscale);
    println!(
        "tuning    speed {:.2} of an RTX 5080, {}x{}, render {}%",
        plan.score, plan.resolution.0, plan.resolution.1, plan.upscale
    );
    let text = std::fs::read_to_string(p.settings_ini()).unwrap_or_default();
    for l in &plan.lines {
        let now = tune::read_value(&text, l.key).unwrap_or_else(|| "default".into());
        println!(
            "  {} {:<42} {:>10} -> {}",
            if now == l.value { " " } else { "*" },
            l.key,
            now,
            l.value
        );
    }
    for n in &plan.notes {
        println!("  note: {n}");
    }
    let mut tail = advisor::Tail::default();
    for _ in 0..8 {
        tail.poll(&p.logs());
    }
    let r = advisor::judge(&tail);
    println!(
        "advisor   {} ({})",
        r.scene,
        tail.path
            .as_ref()
            .map(|p| p.display().to_string())
            .unwrap_or_default()
    );
    for a in &r.advice {
        println!("  {:?}: {} {}", a.level, a.title, a.detail);
    }
    let up = tune::read_value(&text, "upscaler_mode")
        .and_then(|v| v.trim_end_matches('%').parse::<u32>().ok());
    println!(
        "refine    {:?} (city {:?})",
        tune::refine(
            up.filter(|u| Some(*u)
                == tail
                    .setting("upscaler_mode")
                    .and_then(|v| v.trim_end_matches('%').parse().ok())),
            &tail.city()
        ),
        tail.city()
    );
    println!(
        "env       {:?}",
        play::environment(&p, &cfg, &hw)
            .iter()
            .map(|(k, v)| format!("{k}={v}"))
            .collect::<Vec<_>>()
    );
}

fn main() -> eframe::Result {
    if std::env::args().any(|a| a == "--report") {
        report();
        return Ok(());
    }
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([820.0, 640.0])
            .with_min_inner_size([620.0, 460.0])
            .with_title("LarpLauncher"),
        ..Default::default()
    };
    eframe::run_native(
        "LarpLauncher",
        options,
        Box::new(|cc| Ok(Box::new(App::new(&cc.egui_ctx)))),
    )
}
