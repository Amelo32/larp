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
mod report;
mod saves;
mod scan;
mod tune;
mod update;
mod util;

use std::io::BufRead;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use eframe::egui::{self, Color32, RichText};

use checks::{Check, Fix, State};
use config::{Config, Console, Controls, GameBuild};

#[derive(Clone, Copy, PartialEq, Eq)]
enum Tab {
    Play,
    Setup,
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

/// This launcher's path as it started: an update moves the running exe aside into backups
/// (`update::extract`), so the path must be taken before, to start the new one in its place.
static OWN_EXE: std::sync::OnceLock<std::path::PathBuf> = std::sync::OnceLock::new();

/// Starts the launcher at its own path again (the updated one) and closes this one; `Err` with
/// the reason when it cannot start, and this one stays open.
fn restart(ctx: &egui::Context) -> Result<(), String> {
    let exe = OWN_EXE.get().ok_or("its path is unknown")?;
    let mut cmd = std::process::Command::new(exe);
    if let Some(dir) = exe.parent() {
        cmd.current_dir(dir);
    }
    cmd.spawn().map_err(|e| format!("{}: {e}", exe.display()))?;
    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
    Ok(())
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
    baseline: tune::Baseline,
    /// Where the baseline came from (built-in, imported, GitHub).
    last_report: Option<(std::path::PathBuf, String)>,
    confirm_github: bool,
    ctx: Option<egui::Context>,
    confirm_discord: bool,
    confirm_github_auto: bool,
    baseline_source: String,
    tab: Tab,
    heap: Arc<Mutex<Option<Check>>>,
    checks: Vec<Check>,
    checks_at: Instant,
    job: Option<Job>,
    message: Option<(bool, String)>,
    child: Option<std::process::Child>,
    child_log: Option<std::path::PathBuf>,
    /// A game build's own launcher, opened from the Play tab (LarpSandwich's or
    /// larp-more-better's): its session is its own, so LarpCity's session report and auto-adjust
    /// do not follow it.
    mb_child: Option<std::process::Child>,
    tail: advisor::Tail,
    report: Option<advisor::Report>,
    polled: Instant,
    settings_text: String,
    settings_at: Instant,
    on_top: bool,
    confirm_updates: bool,
    /// The release whose security changes the player ticked as checked.
    reviewed: Option<String>,
    /// A flagged release being installed: on success, update checks turn off until it is checked.
    installing_flagged: Option<String>,
    /// An update zip chosen by hand, its release and that release's security review (filled by
    /// a thread): installed once the review is clean or the player ticked it as checked.
    zip_pick: Option<(std::path::PathBuf, String, Arc<Mutex<Option<update::Review>>>)>,
    release: Arc<Mutex<Option<Result<update::Release, String>>>>,
    /// The fork's releases to pick from ([`update::releases`]), once listed.
    releases: Arc<Mutex<Option<Result<Vec<update::Release>, String>>>>,
    /// The tag the player picked, and that release once its security review is done.
    picked_tag: Option<String>,
    picked: Arc<Mutex<Option<update::Release>>>,
    /// What the release picker installs: a game build (into [`build_dir`]) or this launcher's
    /// own update (the release's UPDATE zip, into this folder).
    pick: Pick,
    game_running: bool,
    /// Tuned rows the player keeps out of Apply (their own choice stays).
    skip: std::collections::BTreeSet<&'static str>,
    skip_seeded: bool,
    /// The Setup tab's saves: this build's and other builds' found, as text (refreshed now and then).
    saves_view: Option<SavesView>,
    saves_at: Instant,
    /// The GitHub CLI's login, checked in the background at most once a minute: `gh auth status`
    /// starts a process and asks GitHub, far too slow to run on every repaint.
    gh: std::sync::Arc<std::sync::Mutex<Option<Result<String, String>>>>,
    gh_at: Instant,
    /// Saves the player chose to import, waiting for the yes: the folder and what it holds.
    confirm_import: Option<(std::path::PathBuf, String)>,
}

struct SavesView {
    own: String,
    others: Vec<(String, std::path::PathBuf, String)>,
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
        let cfg_game = cfg.game;
        let hw = hw::detect();
        let (baseline, baseline_source) = load_baseline(&paths);
        let plan = plan_for(&hw, &baseline, &cfg);
        let mut app = App {
            paths,
            cfg,
            hw,
            plan,
            baseline,
            baseline_source,
            last_report: None,
            confirm_github: false,
            ctx: Some(ctx.clone()),
            confirm_discord: false,
            confirm_github_auto: false,
            tab: Tab::Play,
            heap: Arc::new(Mutex::new(None)),
            checks: Vec::new(),
            checks_at: long_ago(),
            job: None,
            message: None,
            child: None,
            child_log: None,
            mb_child: None,
            tail: advisor::Tail::default(),
            report: None,
            polled: long_ago(),
            settings_text: String::new(),
            settings_at: long_ago(),
            on_top: false,
            confirm_updates: false,
            reviewed: None,
            installing_flagged: None,
            zip_pick: None,
            release: Arc::new(Mutex::new(None)),
            releases: Arc::new(Mutex::new(None)),
            picked_tag: None,
            picked: Arc::new(Mutex::new(None)),
            // The game build the Play tab shows is the one offered first.
            pick: Pick::Game(cfg_game),
            game_running: false,
            skip: std::collections::BTreeSet::new(),
            skip_seeded: false,
            saves_view: None,
            saves_at: long_ago(),
            gh: Default::default(),
            gh_at: long_ago(),
            confirm_import: None,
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
        let (slot, c, channel) = (self.release.clone(), ctx.clone(), self.cfg.channel);
        let have = update::installed(&self.paths.root);
        *slot.lock().unwrap() = None;
        std::thread::spawn(move || {
            // Any release other than the installed one is compared for the updater's security code.
            let found = update::latest(channel).map(|mut rel| {
                if update::installed_tag(&have).as_deref() != Some(rel.tag.as_str()) {
                    rel.review = Some(update::review(&have, &rel.tag));
                }
                rel
            });
            *slot.lock().unwrap() = Some(found);
            c.request_repaint();
        });
        // A newer signed tuning baseline comes with the daily check.
        if self.job.is_none() {
            let file = self.paths.baseline_file();
            let have = self.baseline.version.clone();
            self.job = Some(Job::spawn(ctx, "Tuning baseline", move |_| {
                fetch_and_keep_baseline(&file, &have, false)
            }));
        }
    }

    fn reload_baseline(&mut self) {
        let (b, source) = load_baseline(&self.paths);
        self.baseline = b;
        self.baseline_source = source;
        self.plan = plan_for(&self.hw, &self.baseline, &self.cfg);
    }

    fn baseline_section(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        ui.group(|ui| {
            ui.label(RichText::new("Tuning baseline").strong());
            ui.label(format!(
                "Version {} ({}), reference {}, aiming at {:.0}% GPU busy in the city; upscaler starts at {}%.",
                if self.baseline.version.is_empty() { "?" } else { &self.baseline.version },
                self.baseline_source,
                self.baseline.reference_gpu,
                self.baseline.target_busy,
                self.baseline.default_upscale
            ));
            ui.label(RichText::new("The settings the Graphics tab starts from and the speed of each card. Newer baselines come from players' performance reports. From GitHub only with the fork's signature; a file you import is used as it is.").weak());
            ui.horizontal(|ui| {
                if ui.add_enabled(self.job.is_none(), egui::Button::new("Get the latest from GitHub")).clicked() {
                    let file = self.paths.baseline_file();
                    let have = self.baseline.version.clone();
                    self.job = Some(Job::spawn(ctx, "Tuning baseline", move |_| fetch_and_keep_baseline(&file, &have, true)));
                }
                if ui.button("Import a file…").clicked() {
                    if let Some(path) = rfd::FileDialog::new().add_filter("Tuning baseline", &["ini", "txt"]).pick_file() {
                        self.message = Some(match std::fs::read_to_string(&path).map_err(|e| e.to_string()).and_then(|t| tune::Baseline::parse(&t).map(|b| (t, b))) {
                            Ok((text, b)) => match std::fs::write(self.paths.baseline_file(), text) {
                                Ok(()) => {
                                    self.reload_baseline();
                                    (true, format!("Tuning baseline {} imported from {}", b.version, path.display()))
                                }
                                Err(e) => (false, e.to_string()),
                            },
                            Err(e) => (false, format!("{}: {e}", path.display())),
                        });
                    }
                }
                if self.paths.baseline_file().is_file() && ui.button("Use the built-in").clicked() {
                    let _ = std::fs::remove_file(self.paths.baseline_file());
                    self.reload_baseline();
                    self.message = Some((true, "Back to the built-in tuning baseline.".into()));
                }
            });
        });
    }

    /// The GitHub CLI's login as last checked (`Err("checking…")` before the first answer); a new
    /// check starts in the background when the last is a minute old.
    fn gh_status(&mut self, ctx: &egui::Context) -> Result<String, String> {
        if self.gh_at.elapsed() > Duration::from_secs(60) {
            self.gh_at = Instant::now();
            let (slot, ctx) = (self.gh.clone(), ctx.clone());
            std::thread::spawn(move || {
                let status = report::gh_status();
                *slot.lock().unwrap() = Some(status);
                ctx.request_repaint();
            });
        }
        self.gh
            .lock()
            .unwrap()
            .clone()
            .unwrap_or_else(|| Err("checking the GitHub CLI…".into()))
    }

    /// Not known to be unusable: before the first check, the send itself says if it fails.
    fn gh_ok(&self) -> bool {
        !matches!(*self.gh.lock().unwrap(), Some(Err(_)))
    }

    fn refresh(&mut self) {
        if self.checks_at.elapsed() > Duration::from_secs(3) {
            // The desktop size, live: setting Windows to a DSR / DLDSR resolution needs no restart.
            let display = hw::display();
            if display != self.hw.display && display.0 > 0 {
                self.hw.display = display;
                self.plan = plan_for(&self.hw, &self.baseline, &self.cfg);
            }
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
            if was_running && !self.game_running && self.child.is_none() && self.mb_child.is_none() {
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
        if let Some(child) = &mut self.mb_child
            && let Ok(Some(status)) = child.try_wait()
        {
            self.message = Some((status.success(), format!("{}'s launcher closed ({status}).", build_name(self.cfg.game))));
            self.mb_child = None;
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
            let updated = matches!(job.title.as_str(), "Update" | "Update from zip") && r.is_ok();
            self.message = Some(match r {
                Ok(s) => (true, format!("{}: {s}", job.title)),
                Err(e) => (false, format!("{}: {e}", job.title)),
            });
            let was_baseline = job.title == "Tuning baseline";
            // An installed update restarts the launcher, so the new one (and its settings model)
            // runs; the game is closed then (install refuses while it runs).
            self.job = None;
            if was_baseline {
                self.reload_baseline();
            }
            let flagged = self.installing_flagged.take();
            if updated && let Some(tag) = flagged {
                self.cfg.updates = false;
                self.cfg.security_review = Some(tag);
            }
            if updated {
                self.cfg.save(&self.paths.config_file());
                let restarted = self.ctx.clone().ok_or_else(|| "no window".to_owned()).and_then(|c| restart(&c));
                if let Err(e) = restarted {
                    self.message = Some((false, format!("Updated, but the launcher could not restart itself ({e}): close it and start LarpLauncher.exe again.")));
                }
            }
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
        tune::refine(Some(now), &self.tail.city(), self.baseline.target_busy)
    }

    /// Rows where the player already chose something other than the game's default are left
    /// unticked at first (once, when settings.ini is first read): a tuning should not undo their
    /// own change unasked. The Play tab's recommendation and Graphics share it.
    fn seed_skip(&mut self) {
        if self.skip_seeded || self.settings_text.is_empty() {
            return;
        }
        for l in &self.plan.lines {
            let now = tune::read_value(&self.settings_text, l.key).unwrap_or_else(|| "default".into());
            if now != l.value && now != "default" && !matches!(l.key, "resolution" | "upscaler" | "frame_generation") {
                self.skip.insert(l.key);
            }
        }
        self.skip_seeded = true;
    }

    /// The ticked rows whose value differs from settings.ini (a missing file is the game's
    /// defaults): what Apply writes, from Graphics or the Play tab.
    fn ticked_changes(&self) -> Vec<(String, String)> {
        self.plan
            .lines
            .iter()
            .filter(|l| {
                let now = tune::read_value(&self.settings_text, l.key).unwrap_or_else(|| "default".into());
                now != l.value && !self.skip.contains(l.key)
            })
            .map(|l| (l.key.to_owned(), l.value.clone()))
            .collect()
    }

    /// The Play tab's recommendation: shown on a first install (the game keeps its own defaults
    /// until the player applies), and when the recommended render size changed for a DSR / DLDSR
    /// output. Apply writes settings.ini, which the game reads when it starts, so not while it
    /// runs; the same settings change in the game (F10).
    fn recommend_panel(&mut self, ui: &mut egui::Ui) {
        let first = !self.paths.settings_ini().is_file();
        let render_now = tune::read_value(&self.settings_text, "upscaler_mode");
        let render_new = format!("{}%", self.plan.upscale);
        let dsr = !first
            && tune::is_dsr(self.plan.resolution)
            && render_now.as_deref() != Some(render_new.as_str());
        if !first && !dsr {
            return;
        }
        self.seed_skip();
        let mut chosen = self.ticked_changes();
        // (the render size is what the DSR output changed: in, even where the player had set their own)
        if dsr && !chosen.iter().any(|c| c.0 == "upscaler_mode") {
            chosen.push(("upscaler_mode".into(), render_new.clone()));
        }
        if chosen.is_empty() {
            return;
        }
        ui.add_space(6.0);
        ui.group(|ui| {
            ui.label(RichText::new("Recommended settings for this PC").strong());
            let (w, h) = self.plan.resolution;
            ui.label(if first {
                format!(
                    "The game starts with its own default settings. The launcher recommends {} changes tuned for this PC (render size {}); Graphics shows each with its reason.",
                    chosen.len(), tune::render_label(&render_new)
                )
            } else {
                format!(
                    "Your output is now a DSR / DLDSR size ({w}x{h}), so the recommendation changed: render size {} to {}, {} changes in all.",
                    tune::render_label(render_now.as_deref().unwrap_or("default")),
                    tune::render_label(&render_new),
                    chosen.len()
                )
            });
            ui.horizontal(|ui| {
                if ui
                    .add_enabled(!self.game_running, egui::Button::new("Apply recommended"))
                    .clicked()
                {
                    self.message = Some(match tune::apply(&self.paths, &chosen) {
                        Ok(s) => (true, s),
                        Err(e) => (false, e),
                    });
                    self.settings_at = long_ago();
                }
            });
            ui.label(
                RichText::new(if self.game_running {
                    "Close the game to apply them here; in the game, F10 changes the same settings."
                } else {
                    "The same settings can also be changed in the game (F10)."
                })
                .weak(),
            );
        });
    }

    /// The warning for a release that changes the updater's security code: which files, by how
    /// many lines, where to read the changes, and the box the player ticks once they did.
    /// Any release of the fork, picked from a list: a pre-release to try, or an older release to
    /// go back to. The picked one is reviewed and installed like any update ([`Self::install_offer`]).
    fn pick_release(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, have: &str) {
        ui.label(RichText::new("Install a specific release").strong());
        ui.label(RichText::new("Any signed release of the fork, newer or older than the installed one: a pre-release to try, or the one that ran best for you. It is checked like any update, and your settings, saves and cache stay. Going to a release with other shaders compiles those pipelines again on the next start.").weak());
        if ui.button("List releases").clicked() {
            let (slot, c) = (self.releases.clone(), ctx.clone());
            *slot.lock().unwrap() = None;
            std::thread::spawn(move || {
                *slot.lock().unwrap() = Some(update::releases());
                c.request_repaint();
            });
        }
        let list = self.releases.lock().unwrap().clone();
        let list = match list {
            None => return,
            Some(Err(e)) => {
                ui.colored_label(RED, e);
                return;
            }
            Some(Ok(list)) => list,
        };
        ui.horizontal(|ui| {
            ui.label("Install:");
            ui.radio_value(&mut self.pick, Pick::Game(GameBuild::MoreBetter), "larp-more-better (the game)");
            ui.radio_value(&mut self.pick, Pick::Game(GameBuild::Sandwich), "LarpSandwich (the game)");
            ui.radio_value(&mut self.pick, Pick::Launcher, "LarpLauncher (this launcher)");
        });
        let game = match self.pick {
            Pick::Game(build) => Some(build),
            Pick::Launcher => None,
        };
        let installed = match game {
            Some(build) => {
                let dir = build_dir(&self.paths.root, build);
                ui.label(RichText::new(format!("{} is a game build this launcher installs, with its own launcher and settings, in {}. It uses the same game folder; its shader cache is its own, so its first start compiles its pipelines. Your saves follow you between the builds.", build_name(build), dir.display())).weak());
                build_tag(&dir)
            }
            None => update::installed_tag(have),
        };
        let list: Vec<update::Release> = list.into_iter().filter(|r| game.is_none_or(|b| has_build(r, b))).collect();
        if let Some(build) = game
            && list.is_empty()
        {
            ui.label(format!("No release of the fork has a {} build yet.", build_name(build)));
            return;
        }
        let mut chosen = self.picked_tag.clone().filter(|t| list.iter().any(|r| &r.tag == t));
        egui::ComboBox::from_label("Release")
            .selected_text(chosen.as_deref().unwrap_or("Choose a release"))
            .show_ui(ui, |ui| {
                for r in &list {
                    let mut label = r.tag.clone();
                    if update::is_pre_release(&r.tag) {
                        label.push_str("  (pre-release)");
                    }
                    if installed.as_deref() == Some(r.tag.as_str()) {
                        label.push_str("  (installed)");
                    }
                    ui.selectable_value(&mut chosen, Some(r.tag.clone()), label);
                }
            });
        if chosen != self.picked_tag {
            self.picked_tag = chosen.clone();
            *self.picked.lock().unwrap() = None;
            if let Some(mut rel) = list.iter().find(|r| Some(&r.tag) == chosen.as_ref()).cloned() {
                let (slot, c, have) = (self.picked.clone(), ctx.clone(), have.to_owned());
                std::thread::spawn(move || {
                    rel.review = Some(update::review(&have, &rel.tag));
                    *slot.lock().unwrap() = Some(rel);
                    c.request_repaint();
                });
            }
        }
        if let Some(build) = game {
            let dir = build_dir(&self.paths.root, build);
            if dir.join(build_exe(build)).is_file() && ui.button(format!("Open {}", build_name(build))).clicked() {
                let _ = std::process::Command::new(dir.join(build_exe(build))).current_dir(&dir).spawn();
            }
        }
        let Some(tag) = chosen else { return };
        if installed.as_deref() == Some(tag.as_str()) {
            ui.label(format!("{tag} is the installed release."));
            return;
        }
        let picked = self.picked.lock().unwrap().clone().filter(|r| r.tag == tag);
        match (picked, game) {
            (None, _) => {
                ui.label(format!("Checking {tag}…"));
            }
            (Some(rel), Some(build)) => self.install_build_offer(ui, ctx, rel, build),
            (Some(rel), None) => self.install_offer(ui, ctx, rel),
        }
    }

    /// [`Self::install_offer`] for a release's game build: the same signature, security review and
    /// scan, installed by [`install_build`], then the other build's saves when they are newer.
    fn install_build_offer(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, rel: update::Release, build: GameBuild) {
        ui.label(RichText::new(&rel.notes).weak());
        if rel.sig_url.is_none() {
            ui.colored_label(RED, RichText::new("⚠ This release is not signed: install refused.").strong());
            return;
        }
        let flagged = rel.review.as_ref().is_none_or(update::Review::needs_review);
        if flagged {
            self.security_review_box(ui, rel.review.as_ref(), &rel.tag);
        }
        let checked = !flagged || self.reviewed.as_deref() == Some(rel.tag.as_str());
        if ui
            .add_enabled(
                self.job.is_none() && !self.game_running && checked,
                egui::Button::new(format!("Install {} (verified)", build_name(build))),
            )
            .clicked()
        {
            let (root, scan, game, larpcity) =
                (self.paths.root.clone(), self.cfg.scan_updates, self.paths.game_dir(), self.paths.title_data());
            self.job = Some(Job::spawn(ctx, build_name(build), move |say| {
                let done = install_build(build, &root, &rel, scan, game.as_deref(), say)?;
                Ok(format!("{done} {}", sync_saves_into(&root, &larpcity, build)))
            }));
        }
    }

    /// A release's notes and its Install button, with every check an update gets: refused
    /// unsigned, held for the player's review where it changes the updater's security code,
    /// installed through [`update::install`] (signature, checksum, scan).
    fn install_offer(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, rel: update::Release) {
        ui.label(RichText::new(&rel.notes).weak());
        if rel.sig_url.is_none() {
            ui.colored_label(
                RED,
                RichText::new(
                    "⚠ This release is not signed: automatic update refused.",
                )
                .strong(),
            );
            ui.label(RichText::new("Since v1.4.2 every release is signed by the fork's GitHub workflow. A release without a signature means that signing was turned off or removed, or the release was not made by that workflow. Do not install it unless the fork's page says why; to install it anyway, download the UPDATE zip from the releases page yourself and use \"Install an update zip…\" (it checks the zip against the release's checksums and flags changes to the updater's security code, but cannot check a signature the release does not have).").weak());
        } else {
            // A release that changes the updater's security code (or that could not
            // be compared) is installed only once the player has checked it.
            let flagged = rel.review.as_ref().is_none_or(update::Review::needs_review);
            if flagged {
                self.security_review_box(ui, rel.review.as_ref(), &rel.tag);
            }
            let checked = !flagged || self.reviewed.as_deref() == Some(rel.tag.as_str());
            if ui
                .add_enabled(
                    self.job.is_none() && !self.game_running && checked,
                    egui::Button::new("Install (verified)"),
                )
                .clicked()
            {
                self.installing_flagged = flagged.then(|| rel.tag.clone());
                let (root, scan) = (self.paths.root.clone(), self.cfg.scan_updates);
                self.job = Some(Job::spawn(ctx, "Update", move |say| {
                    update::install(&root, &rel, scan, say)
                }));
            }
        }
    }

    /// One button for the whole update: `rel`'s LarpSandwich build (where the one beside this folder
    /// is not this release's), its larp-more-better build (where one of v0.8.1 or later is
    /// installed and is not this release's) and, when `launcher`, LarpLauncher's own (the UPDATE
    /// zip), with every check each gets alone: refused unsigned, held for the player's review where
    /// it changes the updater's security code, verified and scanned. The game builds go first (and
    /// the saves after each), then the launcher, which restarts.
    fn update_all_offer(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, rel: update::Release, launcher: bool) {
        let root = self.paths.root.clone();
        let sandwich = rel.sandwich.is_some() && build_tag(&update::sandwich_dir(&root)).as_deref() != Some(rel.tag.as_str());
        let mb_tag = build_tag(&update::more_better_dir(&root));
        let more_better = rel.more_better.is_some()
            && mb_tag.as_deref().is_some_and(more_better_current)
            && mb_tag.as_deref() != Some(rel.tag.as_str());
        let builds: Vec<GameBuild> = [(sandwich, GameBuild::Sandwich), (more_better, GameBuild::MoreBetter)]
            .into_iter()
            .filter_map(|(on, b)| on.then_some(b))
            .collect();
        if builds.is_empty() && !launcher {
            ui.label(format!("Everything is up to date ({}).", rel.tag));
            return;
        }
        let mut what: Vec<String> = builds
            .iter()
            .map(|&b| format!("{} (the game, in {})", build_name(b), build_dir(&root, b).display()))
            .collect();
        if launcher {
            what.push("LarpLauncher".to_owned());
        }
        ui.label(RichText::new(format!("{} updates: {}", rel.tag, what.join(" and "))).strong());
        ui.label(RichText::new(&rel.notes).weak());
        if more_better && !more_better_native(&update::more_better_dir(&root)) {
            ui.colored_label(ORANGE, MORE_BETTER_SETUP);
        }
        if rel.sig_url.is_none() {
            ui.colored_label(RED, RichText::new("⚠ This release is not signed: automatic update refused.").strong());
            return;
        }
        let flagged = launcher && rel.review.as_ref().is_none_or(update::Review::needs_review);
        if flagged {
            self.security_review_box(ui, rel.review.as_ref(), &rel.tag);
        }
        let checked = !flagged || self.reviewed.as_deref() == Some(rel.tag.as_str());
        if ui
            .add_enabled(
                self.job.is_none() && !self.game_running && checked,
                egui::Button::new(RichText::new("Update now (verified)").size(18.0)),
            )
            .clicked()
        {
            self.installing_flagged = flagged.then(|| rel.tag.clone());
            let (scan, gamedir, larpcity) = (self.cfg.scan_updates, self.paths.game_dir(), self.paths.title_data());
            // "Update" restarts the launcher once done; a game-only update does not.
            let title = if launcher { "Update" } else { "Game update" };
            self.job = Some(Job::spawn(ctx, title, move |say| {
                let mut done = Vec::new();
                for build in builds {
                    done.push(install_build(build, &root, &rel, scan, gamedir.as_deref(), say)?);
                    done.push(sync_saves_into(&root, &larpcity, build));
                }
                if launcher {
                    done.push(update::install(&root, &rel, scan, say)?);
                }
                Ok(done.join(" "))
            }));
        }
        ui.label(RichText::new("Your game builds' settings, saves and shader caches stay; the replaced files are kept in backups\\.").weak());
    }

    fn security_review_box(&mut self, ui: &mut egui::Ui, review: Option<&update::Review>, tag: &str) {
        ui.add_space(4.0);
        ui.group(|ui| {
            match review {
                Some(update::Review::Flagged { from, to, files }) => {
                    ui.colored_label(ORANGE, RichText::new("⚠ This update changes the updater's security code").strong());
                    ui.label(format!("Against your {from}, {to} changes:"));
                    for f in files {
                        let what = if f.gone {
                            "REMOVED".to_owned()
                        } else if f.new {
                            format!("new file, {} lines", f.added)
                        } else {
                            format!("+{} / -{} lines", f.added, f.removed)
                        };
                        let line = format!("  {}: {what}", f.path);
                        if f.gone || f.removed > 0 {
                            ui.colored_label(ORANGE, line);
                        } else {
                            ui.label(line);
                        }
                    }
                    ui.hyperlink_to(
                        format!("Read the changes from {from} to {to} on GitHub"),
                        format!("https://github.com/{}/compare/{from}...{to}", update::REPO),
                    );
                }
                Some(update::Review::Unchecked(why)) => {
                    ui.colored_label(ORANGE, RichText::new("⚠ Could not check whether this update changes the updater's security code").strong());
                    ui.label(RichText::new(why).weak());
                    ui.hyperlink_to("The fork's releases on GitHub", format!("https://github.com/{}/releases", update::REPO));
                }
                _ => {
                    ui.label("Checking the updater's security code…");
                }
            }
            ui.label(RichText::new("Before installing, read these changes and make sure they only improve the updater and remove nothing: the signature check, the checksum check, the fork's key and the security scan must all still be there and still be used. If you are not sure, ask on the fork's page. After installing it, update checks stay off until you turn them on again.").weak());
            let mut ok = self.reviewed.as_deref() == Some(tag);
            if ui.checkbox(&mut ok, "I read these changes: they only improve the updater").changed() {
                self.reviewed = ok.then(|| tag.to_owned());
            }
        });
    }

    /// A zip chosen by hand: installed at once when its release leaves the updater's security
    /// code as it is, else after the player ticked that they checked the changes.
    fn zip_pick_panel(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let Some((path, tag, slot)) = self.zip_pick.clone() else {
            return;
        };
        let review = slot.lock().unwrap().clone();
        let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let install = |app: &mut Self, flagged: bool| {
            app.installing_flagged = flagged.then(|| tag.clone());
            app.zip_pick = None;
            let (root, scan, path) = (app.paths.root.clone(), app.cfg.scan_updates, path.clone());
            app.job = Some(Job::spawn(ctx, "Update from zip", move |say| update::install_zip(&root, &path, scan, say)));
        };
        match review {
            None => {
                ui.label(format!("{name}: checking whether {tag} changes the updater's security code…"));
            }
            Some(update::Review::Clean) if self.job.is_none() => install(self, false),
            Some(update::Review::Clean) => {}
            Some(r) => {
                ui.label(RichText::new(&name).strong());
                self.security_review_box(ui, Some(&r), &tag);
                let checked = self.reviewed.as_deref() == Some(tag.as_str());
                ui.horizontal(|ui| {
                    if ui
                        .add_enabled(checked && self.job.is_none() && !self.game_running, egui::Button::new("Install this zip"))
                        .clicked()
                    {
                        install(self, true);
                    }
                    if ui.button("Cancel").clicked() {
                        self.zip_pick = None;
                    }
                });
            }
        }
    }

    /// Sets the render size from play: in settings.ini, and as the tuned value.
    fn set_upscale(&mut self, pct: u32, why: &str) -> Result<String, String> {
        tune::apply(&self.paths, &[("upscaler_mode".into(), format!("{pct}%"))])?;
        self.cfg.tuned_upscale = Some(pct);
        // (the output it was taken at: another output rescales it, `plan_for`)
        self.cfg.tuned_output = Some(self.plan.resolution);
        self.cfg.save(&self.paths.config_file());
        self.plan = plan_for(&self.hw, &self.baseline, &self.cfg);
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
        self.make_report(None, true);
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

    /// The newest log other than one still being written by a running game.
    fn last_session_log(&self) -> Option<std::path::PathBuf> {
        let mut logs: Vec<(std::time::SystemTime, std::path::PathBuf)> =
            std::fs::read_dir(self.paths.logs())
                .ok()?
                .flatten()
                .filter(|e| e.path().extension().is_some_and(|x| x == "log"))
                .filter_map(|e| Some((e.metadata().ok()?.modified().ok()?, e.path())))
                .collect();
        logs.sort();
        let newest = logs.pop()?;
        if self.game_running && logs.last().is_some() {
            return logs.pop().map(|l| l.1);
        }
        Some(newest.1)
    }

    /// Makes (and saves) the report of `log` or the last session; after a session (`auto`) only
    /// for two minutes of gameplay or more, and then sent to Discord when the player agreed.
    fn make_report(&mut self, log: Option<std::path::PathBuf>, auto: bool) {
        let Some(log) = log.or_else(|| self.last_session_log()) else {
            if !auto {
                self.message = Some((false, "No session log yet.".into()));
            }
            return;
        };
        let version = update::installed(&self.paths.root);
        let r = report::build(&log, &self.hw, &self.baseline, &version);
        if auto && r.minutes < 2.0 {
            return;
        }
        match report::save(&self.paths.reports(), &log, &r) {
            Ok(file) => {
                if !auto {
                    self.message = Some((true, format!("Report saved: {}", file.display())));
                }
                if auto && self.cfg.github_reports && self.job.is_none() && self.gh_ok() {
                    let (f, t) = (file.clone(), r.title.clone());
                    if let Some(ctx) = self.ctx.clone() {
                        self.job = Some(Job::spawn(&ctx, "Report to GitHub", move |_| {
                            report::send_github(&f, &t)
                        }));
                    }
                }
                if auto && self.cfg.discord_reports && self.job.is_none() {
                    let (hook, f, rr) = (
                        self.baseline.report_webhook.clone(),
                        file.clone(),
                        report::Report {
                            title: r.title.clone(),
                            text: r.text.clone(),
                            minutes: r.minutes,
                            csv: Vec::new(),
                        },
                    );
                    if let Some(ctx) = self.ctx.clone() {
                        self.job = Some(Job::spawn(&ctx, "Report to Discord", move |_| {
                            report::send_discord(&hook, &f, &rr)
                        }));
                    }
                }
                self.last_report = Some((file, r.title));
            }
            Err(e) => self.message = Some((false, format!("Report not saved: {e}"))),
        }
    }

    fn reports_section(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        ui.group(|ui| {
            ui.label(RichText::new("Performance reports").strong());
            ui.label(RichText::new("A text file per session with your PC, the settings of each part you played and its fps, GPU load, video memory and hitches in the city and on foot, the log's warnings (paths and names removed), and a data block. Kept in reports\\ with a running history.csv. They feed the tuning model, so every kind of PC can get a steady 30 fps at its best picture.").weak());
            ui.horizontal(|ui| {
                if ui.button("Make a report of the last session").clicked() {
                    self.make_report(None, false);
                }
                if ui.button("Open the reports folder").clicked() {
                    let _ = std::fs::create_dir_all(self.paths.reports());
                    util::open(&self.paths.reports().display().to_string());
                }
            });
            if let Some((file, _)) = &self.last_report {
                ui.label(RichText::new(format!("Last report: {}", file.display())).weak().small());
            }
            ui.add_space(4.0);
            let gh = self.gh_status(ctx);
            ui.horizontal(|ui| {
                let can = gh.is_ok() && self.last_report.is_some() && self.job.is_none();
                if ui.add_enabled(can, egui::Button::new("Send the last report to GitHub now…")).clicked() {
                    self.confirm_github = true;
                }
                ui.label(RichText::new(match &gh {
                    Ok(account) => format!("GitHub CLI: logged in as {account}"),
                    Err(e) => format!("{e} (cli.github.com)"),
                }).weak().small());
            });
            let mut gh_auto = self.cfg.github_reports;
            if ui
                .add_enabled(gh.is_ok() || gh_auto, egui::Checkbox::new(&mut gh_auto, "Send each session's report to GitHub automatically (your issue for this PC)"))
                .changed()
            {
                if gh_auto {
                    self.confirm_github_auto = true;
                } else {
                    self.cfg.github_reports = false;
                    self.cfg.save(&self.paths.config_file());
                }
            }
            let hook_set = !self.baseline.report_webhook.is_empty();
            let mut on = self.cfg.discord_reports;
            let resp = ui.add_enabled(hook_set, egui::Checkbox::new(&mut on, "Send each session's report to the fork's Discord automatically"));
            if resp.changed() {
                if on {
                    self.confirm_discord = true;
                } else {
                    self.cfg.discord_reports = false;
                    self.cfg.save(&self.paths.config_file());
                }
            }
            if !hook_set {
                ui.label(RichText::new("(not set up yet: a tuning baseline with the fork's report address turns it on)").weak().small());
            }
        });
        if self.confirm_github {
            let title = self
                .last_report
                .as_ref()
                .map(|r| r.1.clone())
                .unwrap_or_default();
            let modal = egui::Modal::new(egui::Id::unique("github-report")).show(ctx, |ui| {
                ui.set_max_width(460.0);
                ui.heading("Send the report to GitHub?");
                ui.label(format!("The GitHub CLI adds the report to your public issue for this PC in {} (or opens it), under your GitHub account, titled \"{title}\", with the report file as its text: your graphics card, processor, RAM, display size, driver, the settings and the performance numbers of the session, and the log's warnings with paths and names removed. Nothing else is sent. Anyone can read the issue; you can close or delete it on GitHub.", update::REPO));
                ui.horizontal(|ui| {
                    let send = ui.button("Send").clicked();
                    let cancel = ui.button("Cancel").clicked();
                    if send { Some(true) } else if cancel { Some(false) } else { None }
                })
                .inner
            });
            if let Some(yes) = modal.inner {
                self.confirm_github = false;
                if yes {
                    if let Some((file, title)) = self.last_report.clone() {
                        self.job = Some(Job::spawn(ctx, "Report to GitHub", move |_| {
                            report::send_github(&file, &title)
                        }));
                    }
                }
            }
        }
        if self.confirm_github_auto {
            let modal = egui::Modal::new(egui::Id::unique("github-auto")).show(ctx, |ui| {
                ui.set_max_width(460.0);
                ui.heading("Send reports to GitHub automatically?");
                ui.label(format!("After each session of two minutes or more, the launcher uses the GitHub CLI to post that session's report to {} under your GitHub account: the first one opens an issue for this PC, the later ones are added to it as comments. A report holds your graphics card, processor, RAM, display size, driver, the settings and the performance numbers, and the log's warnings with paths and names removed; nothing else. Issues are public: anyone can read them, and you can close or delete them on GitHub. The reports are used to tune the automatic settings for every kind of PC. Turn this off here at any time.", update::REPO));
                ui.horizontal(|ui| {
                    let yes = ui.button("Send them").clicked();
                    let no = ui.button("Keep off").clicked();
                    if yes { Some(true) } else if no { Some(false) } else { None }
                })
                .inner
            });
            if let Some(yes) = modal.inner {
                self.confirm_github_auto = false;
                self.cfg.github_reports = yes;
                self.cfg.save(&self.paths.config_file());
            }
        }
        if self.confirm_discord {
            let modal = egui::Modal::new(egui::Id::unique("discord-report")).show(ctx, |ui| {
                ui.set_max_width(460.0);
                ui.heading("Send reports to the fork's Discord?");
                ui.label("After each session of two minutes or more, the launcher posts that session's report to a channel of the fork's Discord server (through a Discord webhook): your graphics card, processor, RAM, display size, driver, the settings and the performance numbers, and the log's warnings with paths and names removed. Your name, your files and your game data are not sent. Discord sees the connection's internet address, as for any web request. The reports are used to tune the automatic settings for every kind of PC. You can turn this off here at any time.");
                ui.horizontal(|ui| {
                    let yes = ui.button("Send them").clicked();
                    let no = ui.button("Keep off").clicked();
                    if yes { Some(true) } else if no { Some(false) } else { None }
                })
                .inner
            });
            if let Some(yes) = modal.inner {
                self.confirm_discord = false;
                self.cfg.discord_reports = yes;
                self.cfg.save(&self.paths.config_file());
            }
        }
        if let Some((from, what)) = self.confirm_import.clone() {
            let modal = egui::Modal::new(egui::Id::unique("import-saves")).show(ctx, |ui| {
                ui.set_max_width(460.0);
                ui.heading("Import these saves?");
                ui.label(format!("{what}, from {}.", from.display()));
                ui.label(format!("They take the place of this build's saves, with the storage folder beside them (a save needs both). Your current saves and storage are not deleted: they move to {} under the date and time, so you can go back. The other build's folders are only read.", self.paths.game_data().join("save-backups").display()));
                ui.horizontal(|ui| {
                    let yes = ui.add_enabled(!self.game_running, egui::Button::new("Import")).clicked();
                    let no = ui.button("Cancel").clicked();
                    if self.game_running {
                        ui.colored_label(ORANGE, "Close the game first.");
                    }
                    if yes { Some(true) } else if no { Some(false) } else { None }
                })
                .inner
            });
            if let Some(yes) = modal.inner {
                self.confirm_import = None;
                if yes {
                    let to = self.paths.title_data();
                    let backups = self.paths.game_data().join("save-backups");
                    self.saves_at = long_ago();
                    self.job = Some(Job::spawn(ctx, "Import saves", move |say| {
                        say(format!(
                            "Copying the saves and storage from {}",
                            from.display()
                        ));
                        saves::import(&from, &to, &backups, &util::stamp())
                    }));
                }
            }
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
                let (exe, extra) = checks::heap_engine(&self.paths);
                if util::run_elevated(&exe, &checks::heap_args(extra, Some(mb)).join(" ")) {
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
        ui.horizontal(|ui| {
            ui.label(RichText::new("Game build:").strong());
            let before = self.cfg.game;
            ui.radio_value(&mut self.cfg.game, GameBuild::MoreBetter, "larp-more-better");
            ui.radio_value(&mut self.cfg.game, GameBuild::Sandwich, "LarpSandwich");
            if before != self.cfg.game {
                self.cfg.save(&self.paths.config_file());
                self.pick = Pick::Game(self.cfg.game);
            }
        });
        ui.label(RichText::new("Both play the same game folder and each keeps its own settings and shader cache. Your saves follow you: before a build opens, the other's saves are taken in when they were saved later (the ones they replace are kept in its data\\save-backups).").weak());
        ui.separator();
        self.play_build(ui, self.cfg.game);
    }

    /// The Play tab of the LarpCity build in this folder, from before LarpSandwich took its place
    /// (1.6.7): no longer shown, kept for a release while the switch settles.
    #[allow(dead_code)]
    fn tab_play_larpcity(&mut self, ui: &mut egui::Ui) {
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
        if self.cfg.controls != Controls::Keyboard {
            ui.label(
                RichText::new(
                    "Tip for a gamepad: in the game's own controller settings, lower the stick dead zone and set the stick response to linear. The camera and the character then react to a smaller push and follow the stick one to one, which makes the controls feel less delayed.",
                )
                .weak(),
            );
        }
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
            // The last game saved in larp-more-better, when it is newer than this build's.
            let synced = self.sync_saves(false);
            match play::start(&self.paths, &self.cfg, &self.hw) {
                Ok((child, log)) => {
                    self.message = Some((
                        true,
                        format!(
                            "{synced}Started. The first start compiles pipelines at the loading screen (a few minutes). Log: {}",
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
        self.recommend_panel(ui);
        ui.add_space(8.0);
        self.ultrawide_panel(ui);
        ui.add_space(8.0);
        self.mods_panel(ui);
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

    /// The Play tab for a game build: install it (from the newest release with that build the
    /// channel takes, checked as [`install_build`] checks it), or open its own launcher, where its
    /// settings are and whose Play starts the game, after taking in the other build's newer saves.
    fn play_build(&mut self, ui: &mut egui::Ui, build: GameBuild) {
        let dir = build_dir(&self.paths.root, build);
        let name = build_name(build);
        // An older larp-more-better (v0.6.3, from 1.6.4 to 1.6.6) is offered the new one instead.
        let installed = dir.join(build_exe(build)).is_file()
            && (build == GameBuild::Sandwich || build_tag(&dir).as_deref().is_some_and(more_better_current));
        ui.heading(name);
        ui.label(RichText::new(match build {
            GameBuild::Sandwich => format!("MishuMocha's LarpSandwich with the fork's changes (Beer Ray Reconstruction, RTX 50 tuning), in {}.", dir.display()),
            GameBuild::MoreBetter => format!("larp-more-better 0.9.1 (its own launcher, presets and F10 menu) with the fork's smoother Streamline frame generation, in {}.", dir.display()),
        }).weak());
        ui.label(RichText::new(self.hw.summary()).weak());
        if build == GameBuild::MoreBetter && !more_better_native(&dir) {
            ui.colored_label(ORANGE, MORE_BETTER_SETUP);
        }
        ui.add_space(8.0);
        let ctx = ui.ctx().clone();
        if !installed {
            ui.label(if dir.join(build_exe(build)).is_file() {
                format!("An older {name} is in that folder: installing puts the new one over it (its settings and saves stay).")
            } else {
                "Not installed yet.".to_owned()
            });
            if ui
                .add_enabled(self.job.is_none() && !self.game_running, egui::Button::new(RichText::new(format!("Install {name}")).size(18.0)))
                .clicked()
            {
                let (root, scan, channel, game, larpcity) = (
                    self.paths.root.clone(),
                    self.cfg.scan_updates,
                    self.cfg.channel,
                    self.paths.game_dir(),
                    self.paths.title_data(),
                );
                self.job = Some(Job::spawn(&ctx, name, move |say| {
                    say(format!("Finding the newest release with a {name} build…"));
                    let rel = match build {
                        GameBuild::Sandwich => update::latest_sandwich(channel)?,
                        GameBuild::MoreBetter => update::latest_more_better(channel)?,
                    };
                    let done = install_build(build, &root, &rel, scan, game.as_deref(), say)?;
                    Ok(format!("{done} {}", sync_saves_into(&root, &larpcity, build)))
                }));
            }
            ui.label(RichText::new(format!("Downloads the fork's signed {name} build and NVIDIA's DLSS and Streamline files it is made with (copied from an install here where they match), gives it the game folder this launcher found, and takes your newest saves along.")).weak());
        } else {
            let running = self.mb_child.is_some() || self.child.is_some() || self.game_running;
            let label = if running { "Running" } else { "\u{25B6}  Play" };
            if ui
                .add_enabled(!running, egui::Button::new(RichText::new(label).size(22.0)).min_size(egui::vec2(220.0, 48.0)))
                .clicked()
            {
                let synced = sync_saves_into(&self.paths.root, &self.paths.title_data(), build);
                match std::process::Command::new(dir.join(build_exe(build))).current_dir(&dir).spawn() {
                    Ok(child) => {
                        self.mb_child = Some(child);
                        self.message = Some((true, format!("{synced}{name} opened: check your settings there and press its Play. Its first start compiles its shaders.")));
                    }
                    Err(e) => self.message = Some((false, format!("{name} did not open: {e}"))),
                }
            }
            ui.label(RichText::new(format!("Graphics, upscaler, frame generation and controls are set in {name}'s own launcher, which Play opens. Updates come from this launcher's Updates tab.")).weak());
        }
        if let Some(job) = &self.job {
            for l in job.lines.lock().unwrap().iter() {
                ui.label(l);
            }
        }
    }

    /// Before a build starts: the other build's saves when they were saved later
    /// ([`saves::sync_newer`]), into LarpCity (`into_more_better` false) or larp-more-better. The
    /// saves replaced are kept in that build's `data\save-backups`. What was done, as the start of
    /// the message (empty when nothing was).
    fn sync_saves(&self, into_more_better: bool) -> String {
        let mb_data = update::more_better_dir(&self.paths.root).join("data");
        let (larpcity, mb) = (self.paths.title_data(), mb_data.join(paths::TITLE));
        let (own, other, backups, name) = if into_more_better {
            (mb, larpcity, mb_data.join("save-backups"), "LarpCity")
        } else {
            (larpcity, mb, self.paths.game_data().join("save-backups"), "larp-more-better")
        };
        match saves::sync_newer(&own, &other, &backups, &util::stamp()) {
            Ok(Some(done)) => format!("Saves from {name} (saved later): {done} "),
            Ok(None) => String::new(),
            Err(e) => format!("Saves from {name} not taken ({e}); playing with this build's own. "),
        }
    }

    fn ultrawide_panel(&mut self, ui: &mut egui::Ui) {
        ui.group(|ui| {
            let mut on = self.cfg.ultrawide_on(self.hw.display);
            if ui
                .checkbox(&mut on, RichText::new("Ultrawide (VI-Ultrawide by outcome)").strong())
                .on_hover_text("Renders at your desktop's own size (21:9, 32:9, 16:10…, and any DSR / DLDSR size, which the game cannot output by itself) with the HUD, menus, map and loading art laid out for it, and the field of view widened to the real shape. Options (FOV, HUD size, safe zone) are in ultrawide\\uw-options.ini.")
                .changed()
            {
                self.cfg.ultrawide = Some(on);
                self.cfg.save(&self.paths.config_file());
                self.plan = plan_for(&self.hw, &self.baseline, &self.cfg);
            }
            let dsr = tune::is_dsr(self.hw.display);
            if dsr && !on {
                ui.colored_label(
                    ORANGE,
                    format!("Your desktop is a DSR / DLDSR size ({}x{}) the game cannot output by itself: turn Ultrawide on to play at it.", self.hw.display.0, self.hw.display.1),
                );
            } else if dsr && self.cfg.ultrawide_size.is_none() {
                ui.label(RichText::new(format!("DSR / DLDSR desktop found: the game outputs at {}x{}. Keep Windows at this resolution when you start the game (the game takes the desktop's size at start).", self.hw.display.0, self.hw.display.1)).weak());
            }
            if on {
                // The output size: the desktop's (a DSR/DLDSR mode included) or the monitor-shaped game size.
                let desk = self.hw.display;
                let game = tune::resolution_for(desk);
                let cost = |s: (u32, u32)| (f64::from(s.0) * f64::from(s.1)) / (f64::from(game.0) * f64::from(game.1));
                ui.horizontal(|ui| {
                    ui.label("Output:");
                    let label = |s: Option<(u32, u32)>| match s {
                        None => format!("Desktop size {}x{}{}", desk.0, desk.1, if desk != game { format!(" (DSR/DLDSR, about {:.0}% more GPU work than {}x{})", (cost(desk) * 0.85 + 0.15 - 1.0) * 100.0, game.0, game.1) } else { String::new() }),
                        Some((w, h)) => format!("{w}x{h}"),
                    };
                    let before = self.cfg.ultrawide_size;
                    egui::ComboBox::from_id_salt("uw-size").selected_text(label(self.cfg.ultrawide_size)).show_ui(ui, |ui| {
                        ui.selectable_value(&mut self.cfg.ultrawide_size, None, label(None));
                        if game != desk {
                            ui.selectable_value(&mut self.cfg.ultrawide_size, Some(game), format!("{}x{} (monitor shape, lighter)", game.0, game.1));
                        }
                    });
                    if before != self.cfg.ultrawide_size {
                        self.cfg.save(&self.paths.config_file());
                    }
                });
                let res = tune::read_value(&self.settings_text, "resolution").unwrap_or_else(|| "default".into());
                if res != "default" {
                    ui.horizontal(|ui| {
                        ui.colored_label(ORANGE, format!("Resolution is set to {res}: larp's own ultrawide takes over. VI-Ultrawide needs Resolution = default."));
                        if ui.add_enabled(!self.game_running, egui::Button::new("Set it to default")).clicked() {
                            self.message = Some(match tune::apply(&self.paths, &[("resolution".into(), "default".into())]) {
                                Ok(s) => (true, s),
                                Err(e) => (false, e),
                            });
                            self.settings_at = long_ago();
                        }
                    });
                } else {
                    ui.label(RichText::new("On at the next start; the output follows your monitor.").weak());
                }
            }
        });
    }

    fn mods_panel(&mut self, ui: &mut egui::Ui) {
        ui.group(|ui| {
            let mut on = self.cfg.mods_sdk;
            if ui
                .checkbox(&mut on, RichText::new("Mods (mod SDK)").strong())
                .on_hover_text("Starts the game with LARP_MOD_SDK=1: the mod SDK loads every mod in mods\\sdk\\ and runs them in the game's own script thread. Off: no mod loads and nothing of the SDK is placed in the game.")
                .changed()
            {
                self.cfg.mods_sdk = on;
                self.cfg.save(&self.paths.config_file());
            }
            let dir = self.paths.sdk_mods();
            let mods: Vec<String> = std::fs::read_dir(&dir)
                .map(|d| {
                    d.flatten()
                        .filter_map(|e| {
                            let p = e.path();
                            if p.extension().is_some_and(|x| x.eq_ignore_ascii_case("dll")) {
                                p.file_stem().map(|s| s.to_string_lossy().into_owned())
                            } else {
                                None
                            }
                        })
                        .collect()
                })
                .unwrap_or_default();
            ui.label(
                RichText::new(if mods.is_empty() {
                    "No mods in mods\\sdk\\ yet.".to_owned()
                } else {
                    format!("{} mod(s): {}", mods.len(), mods.join(", "))
                })
                .weak(),
            );
            if let Some(status) = &self.tail.mod_status {
                ui.label(RichText::new(format!("Last start: mod SDK {status}")).weak());
            }
            ui.horizontal(|ui| {
                if ui.button("Open the mods folder").clicked() {
                    let _ = std::fs::create_dir_all(&dir);
                    util::open(&dir.display().to_string());
                }
                ui.label(
                    RichText::new("Changes apply at the next start. Only use mods you trust: a mod runs with the game's full access.")
                        .weak()
                        .small(),
                );
            });
        });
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
        ui.separator();
        self.saves_section(ui);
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

    /// Saves from other builds: what this build has, what was found elsewhere, and the import.
    fn saves_section(&mut self, ui: &mut egui::Ui) {
        let own = self.paths.title_data().join("saves");
        if self.job.is_none() && self.saves_at.elapsed() > Duration::from_secs(10) {
            self.saves_at = Instant::now();
            self.saves_view = Some(SavesView {
                own: saves::summary(&own).text(),
                others: saves::other_builds(&self.paths.root, &own)
                    .into_iter()
                    .map(|(label, dir)| {
                        let what = saves::summary(&dir).text();
                        (label, dir, what)
                    })
                    .collect(),
            });
        }
        let can = self.job.is_none() && !self.game_running;
        ui.label(RichText::new("Saves").strong());
        let Some(view) = &self.saves_view else {
            return;
        };
        ui.label(RichText::new(format!("This build: {}.", view.own)).weak());
        let mut chosen = None;
        for (label, dir, what) in &view.others {
            ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    ui.set_max_width(ui.available_width() - 170.0);
                    ui.label(label);
                    ui.label(RichText::new(format!("{what}: {}", dir.display())).weak());
                });
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.add_enabled(can, egui::Button::new("Import…")).clicked() {
                        chosen = Some((dir.clone(), what.clone()));
                    }
                });
            });
        }
        ui.horizontal(|ui| {
            if ui
                .add_enabled(can, egui::Button::new("Import saves from another build…"))
                .on_hover_text("Pick the other build's folder (the one with bin\\larp.exe), its data folder or its saves folder.")
                .clicked()
            {
                if let Some(dir) = rfd::FileDialog::new()
                    .set_title("The other build's folder (or its data or saves folder)")
                    .pick_folder()
                {
                    match saves::find_in(&dir) {
                        Some(found) => {
                            let what = saves::summary(&found).text();
                            chosen = Some((found, what));
                        }
                        None => {
                            self.message = Some((
                                false,
                                format!("No saves found in {} (looked for {}\\saves).", dir.display(), paths::TITLE),
                            ));
                        }
                    }
                }
            }
            if ui.button("Open the saves folder").clicked() {
                let _ = std::fs::create_dir_all(&own);
                util::open(&own.display().to_string());
            }
        });
        if self.game_running {
            ui.label(RichText::new("Close the game to import saves.").weak());
        }
        if let Some(pick) = chosen {
            self.confirm_import = Some(pick);
        }
    }

    /// The Graphics tab of the LarpCity build, from before LarpSandwich took its place: no longer
    /// shown (LarpSandwich's own launcher sets the graphics since 1.6.8).
    #[allow(dead_code)]
    fn tab_graphics(&mut self, ui: &mut egui::Ui) {
        ui.heading("Graphics: tuned to this PC");
        ui.label(RichText::new(self.hw.summary()).weak());
        ui.label(format!(
            "Aim: a steady 30 fps with the clearest picture. Card speed {:.0}% of an RTX 5080 · output {}x{} · render size {}.",
            self.plan.score * 100.0,
            self.plan.resolution.0,
            self.plan.resolution.1,
            tune::pct_label(self.plan.upscale)
        ));
        for n in &self.plan.notes {
            ui.colored_label(ORANGE, n);
        }
        if self.plan.adjusted {
            ui.horizontal(|ui| {
                ui.label(RichText::new(format!(
                    "Render size {} was adjusted from your play (the estimate for this PC is {}).",
                    tune::pct_label(self.plan.upscale), tune::pct_label(self.plan.estimate)
                )).weak());
                if ui.small_button("Use the estimate").clicked() {
                    self.cfg.tuned_upscale = None;
                    self.cfg.tuned_output = None;
                    self.cfg.save(&self.paths.config_file());
                    self.plan = plan_for(&self.hw, &self.baseline, &self.cfg);
                }
            });
        }
        let mut auto = self.cfg.auto_adjust;
        if ui
            .checkbox(&mut auto, format!("Adjust the render size by itself after each session (one step at a time, toward about {:.0}% GPU busy in the city)", self.baseline.target_busy))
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
                        egui::Button::new(format!("Set the upscaler to {}", tune::pct_label(pct))),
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
        self.seed_skip();
        let chosen = self.ticked_changes();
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
                        // (a render size: the DLSS mode it is exactly, beside it)
                        let shown = |v: &str| if l.key == "upscaler_mode" { tune::render_label(v) } else { v.to_owned() };
                        ui.label(shown(&now));
                        ui.label(if now != l.value {
                            RichText::new(shown(&l.value)).color(GREEN).strong()
                        } else {
                            RichText::new(shown(&l.value))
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
        if !self.tail.panel.is_empty() {
            ui.add_space(4.0);
            ui.label(RichText::new("The game's F9 panel (live, the same figures as in game: last second, 1% and 0.1% lows of the last minute)").weak().small());
            egui::Frame::group(ui.style()).show(ui, |ui| {
                for row in &self.tail.panel {
                    ui.monospace(row);
                }
            });
        } else if self.tail.live() {
            ui.label(RichText::new("The game's F9 panel appears here when the game was started from this launcher.").weak().small());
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
        self.baseline_section(ui, ctx);
        ui.add_space(8.0);
        ui.label(RichText::new("Program updates").strong());
        ui.group(|ui| {
            ui.label(RichText::new("Preferred for security: install a zip you downloaded yourself").strong());
            ui.label(RichText::new("Download the UPDATE zip from the fork's GitHub release page, then choose it here. Before writing anything, the launcher checks the file against the SHA-256 checksums that release publishes (and their signature, when the release is signed). A file that does not match is refused. Your settings, saves, cache and game folder are never touched, and the replaced files are kept in backups\\.").weak());
            ui.horizontal(|ui| {
                if ui.button("Open the releases page").clicked() {
                    util::open(&format!("https://github.com/{}/releases", update::REPO));
                }
                if ui.add_enabled(self.job.is_none() && !self.game_running, egui::Button::new("Install an update zip…")).clicked() {
                    if let Some(path) = rfd::FileDialog::new().add_filter("Fork update zip", &["zip"]).pick_file() {
                        let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                        match update::tag_of_zip(&name) {
                            // The release it is checked against is compared for the updater's security code first.
                            Some(tag) => {
                                let slot = Arc::new(Mutex::new(None));
                                let (s, t, c, have) = (slot.clone(), tag.clone(), ctx.clone(), update::installed(&self.paths.root));
                                std::thread::spawn(move || {
                                    *s.lock().unwrap() = Some(update::review(&have, &t));
                                    c.request_repaint();
                                });
                                self.reviewed = None;
                                self.zip_pick = Some((path, tag, slot));
                            }
                            None => {
                                self.message = Some((false, format!("{name}: not a fork UPDATE or FULL zip by its name (larp-fork-v…-windows-nvidia-UPDATE.zip): nothing installed")));
                            }
                        }
                    }
                }
            });
            self.zip_pick_panel(ui, ctx);
        });
        let mut scan = self.cfg.scan_updates;
        if ui
            .checkbox(&mut scan, "Scan updates before installing (recommended)")
            .on_hover_text("Before an update writes anything, the launcher checks every file it would change against your installed copy: programs for new risky Windows functions (network, other processes, the registry, passwords, Defender), hidden API names and data-sending addresses; scripts for downloads, encoded code, admin rights, scheduled tasks, the registry, Defender and the firewall; and file types that run by themselves. A new HIGH finding stops the update. It catches an upstream or fork change trying to be sneaky, not every possible harm.")
            .changed()
        {
            self.cfg.scan_updates = scan;
            self.cfg.save(&self.paths.config_file());
        }
        if !scan {
            ui.colored_label(ORANGE, "Updates are installed without the security scan.");
        }
        ui.add_space(6.0);
        ui.label(RichText::new("Or let the launcher check GitHub itself:").weak());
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
        if let Some(tag) = self.cfg.security_review.clone() {
            ui.add_space(6.0);
            ui.colored_label(ORANGE, RichText::new(format!("⚠ {tag} changed the updater's security code, so update checks were turned off.")).strong());
            ui.label(RichText::new("Check those changes on the fork's GitHub page (the release's source, in the files the warning listed) and make sure they only improve the updater: the signature check, the checksum check, the fork's key and the security scan must all still be there and still be used. Then turn update checks on again above.").weak());
            ui.hyperlink_to("Open the fork's changes on GitHub", format!("https://github.com/{}/commits/{tag}", update::REPO));
        }
        if self.cfg.updates {
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                ui.label("Channel:");
                let before = self.cfg.channel;
                ui.radio_value(&mut self.cfg.channel, update::Channel::Stable, "Stable");
                ui.radio_value(&mut self.cfg.channel, update::Channel::PreRelease, "Pre-release");
                if self.cfg.channel != before {
                    self.cfg.save(&self.paths.config_file());
                    self.check_updates(ctx);
                }
            });
            ui.label(RichText::new(match self.cfg.channel {
                update::Channel::Stable => "Stable: releases tested before they are called stable.",
                update::Channel::PreRelease => "Pre-release: the next version early (larpcity's newest work merged in), for testing. Signed and checked like a stable release, but less tested: it can bring new bugs. A stable release newer than it is offered too. If it gives you trouble, choose Stable: the launcher offers the latest stable release to go back to.",
            }).weak());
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
                    // On Stable with a pre-release installed, the latest stable release is offered
                    // even though it is older: the way back from a pre-release that misbehaves.
                    let back = self.cfg.channel == update::Channel::Stable
                        && update::is_pre_release(&have)
                        && !update::newer(&rel.tag, &have);
                    if back {
                        ui.label(RichText::new(format!("Go back to the stable {}", rel.tag)).strong());
                        ui.label(RichText::new(format!("{have} is a pre-release. Installing {} replaces it with the latest stable release, signed and checked like any update; your settings, saves and cache stay. The pipelines whose shaders differ are compiled again on the next start.", rel.tag)).weak());
                    } else if update::newer(&rel.tag, &have) {
                        ui.label(RichText::new(format!("{} is available", rel.tag)).strong());
                    }
                    let launcher = back || update::newer(&rel.tag, &have);
                    self.update_all_offer(ui, ctx, rel, launcher);
                }
            }
            ui.add_space(8.0);
            self.pick_release(ui, ctx, &have);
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
                    // (turning them on again is the player's word that the flagged release was checked)
                    self.cfg.security_review = None;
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
            // Scrolls: the Play tab is taller than the window at its default size.
            Tab::Play => {
                egui::ScrollArea::vertical()
                    .id_salt("play")
                    .show(ui, |ui| self.tab_play(ui));
            }
            Tab::Setup => self.tab_setup(ui, &ctx),
            Tab::Performance => {
                ui.heading("Performance advisor");
                self.reports_section(ui, &ctx);
                ui.add_space(6.0);
                egui::ScrollArea::vertical().show(ui, |ui| self.performance_panel(ui, false));
            }
            Tab::Updates => {
                egui::ScrollArea::vertical()
                    .id_salt("updates")
                    .show(ui, |ui| self.tab_updates(ui, &ctx));
            }
        });
        // Quiet when idle: a repaint every 2 s for the live numbers, none faster.
        ctx.request_repaint_after(Duration::from_secs(2));
    }
}

/// With VI-Ultrawide on, the resolution is left to it (`default`): larp's own ultrawide output
/// would take over otherwise.
/// What the release picker installs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Pick {
    Game(GameBuild),
    Launcher,
}

/// Where a game build is installed: beside the launcher's folder (`root`).
fn build_dir(root: &std::path::Path, build: GameBuild) -> std::path::PathBuf {
    match build {
        GameBuild::Sandwich => update::sandwich_dir(root),
        GameBuild::MoreBetter => update::more_better_dir(root),
    }
}

fn build_name(build: GameBuild) -> &'static str {
    match build {
        GameBuild::Sandwich => "LarpSandwich",
        GameBuild::MoreBetter => "larp-more-better",
    }
}

/// The build's own launcher, which Play opens.
fn build_exe(build: GameBuild) -> &'static str {
    match build {
        GameBuild::Sandwich => update::SANDWICH_EXE,
        GameBuild::MoreBetter => update::MORE_BETTER_EXE,
    }
}

fn has_build(rel: &update::Release, build: GameBuild) -> bool {
    match build {
        GameBuild::Sandwich => rel.sandwich.is_some(),
        GameBuild::MoreBetter => rel.more_better.is_some(),
    }
}

/// The release a build folder was installed from (its `VERSION.txt`), when this launcher
/// installed it.
fn build_tag(dir: &std::path::Path) -> Option<String> {
    dir.join("VERSION.txt").exists().then(|| update::installed(dir)).as_deref().and_then(update::installed_tag)
}

/// Whether a larp-more-better installed from `tag` is one this launcher offers (v0.8.1 on, since
/// [`update::MORE_BETTER_SINCE`]), not the v0.6.3 of 1.6.4 to 1.6.6.
fn more_better_current(tag: &str) -> bool {
    !update::newer(update::MORE_BETTER_SINCE, tag)
}

/// Whether the larp-more-better in `dir` is v0.9 or later, which its Native Setup prepares.
fn more_better_native(dir: &std::path::Path) -> bool {
    dir.join(update::MORE_BETTER_MANIFEST).is_file()
}

/// Said before v0.9 is installed the first time (its texture packs alone are 62 GB).
const MORE_BETTER_SETUP: &str = "larp-more-better 0.9.1 prepares the game once before it plays (Native Setup, in its own launcher): this takes a while and about 65 GB of free space on its drive. A 0.8.1 install stays playable until that is done.";

fn install_build(
    build: GameBuild,
    root: &std::path::Path,
    rel: &update::Release,
    scan: bool,
    game: Option<&std::path::Path>,
    say: &dyn Fn(String),
) -> Result<String, String> {
    match build {
        GameBuild::Sandwich => update::install_sandwich(root, rel, scan, game, say),
        GameBuild::MoreBetter => update::install_more_better(root, rel, scan, game, say),
    }
}

/// The saves of the LarpCity folder (`larpcity`, its title data) and of the other game build,
/// taken into `into`'s install (beside `root`) when they were saved later
/// ([`saves::sync_newer`]); the ones replaced are kept in that install's `data\\save-backups`.
/// Run after a build is installed or updated and before it opens, so LarpSandwich and
/// larp-more-better play on with the last game saved in either. What was done, as the start of
/// a message (empty when nothing was).
fn sync_saves_into(root: &std::path::Path, larpcity: &std::path::Path, into: GameBuild) -> String {
    let data = build_dir(root, into).join("data");
    let (own, backups) = (data.join(paths::TITLE), data.join("save-backups"));
    let other = match into {
        GameBuild::Sandwich => GameBuild::MoreBetter,
        GameBuild::MoreBetter => GameBuild::Sandwich,
    };
    let other_saves = build_dir(root, other).join("data").join(paths::TITLE);
    let mut said = String::new();
    for (from, name) in [(larpcity, "LarpCity"), (other_saves.as_path(), build_name(other))] {
        match saves::sync_newer(&own, from, &backups, &util::stamp()) {
            Ok(Some(done)) => said.push_str(&format!("Saves from {name} (saved later): {done} ")),
            Ok(None) => {}
            Err(e) => said.push_str(&format!("Saves from {name} not taken ({e}). ")),
        }
    }
    said
}

fn plan_for(hw: &hw::Hardware, base: &tune::Baseline, cfg: &Config) -> tune::Plan {
    // The real output: VI-Ultrawide renders at the chosen size, the desktop's (a DSR / DLDSR one
    // included) unless another is picked; without it the game takes the standard size.
    let output = cfg
        .ultrawide_on(hw.display)
        .then(|| cfg.ultrawide_size.unwrap_or(hw.display));
    // A render size taken from play at another output (a DSR / DLDSR desktop since, or back):
    // the one that renders as many pixels at this output.
    let now = output.unwrap_or_else(|| tune::resolution_for(hw.display));
    let tuned = cfg.tuned_upscale.map(|pct| match cfg.tuned_output {
        Some(from) if from != now => (tune::rescale_upscale(pct, from, now), Some((pct, from))),
        _ => (pct, None),
    });
    let mut plan = tune::plan(hw, base, tuned.map(|t| t.0), output);
    if let Some((pct, Some((was, from)))) = tuned {
        let note = format!(
            "Your render size {was}% was taken at {}x{}; at {}x{} it is {pct}%, which renders as many pixels.",
            from.0, from.1, now.0, now.1
        );
        if let Some(l) = plan.lines.iter_mut().find(|l| l.key == "upscaler_mode") {
            l.why = note.clone();
        }
        plan.notes.push(note);
    }
    if cfg.ultrawide_on(hw.display) {
        if let Some(l) = plan.lines.iter_mut().find(|l| l.key == "resolution") {
            l.value = "default".into();
            l.why = "VI-Ultrawide (Play tab) sets the output at your monitor's size, with the HUD laid out for it".into();
        }
    }
    plan
}

/// The tuning baseline in use: an imported one (`data\\tuning-baseline.ini`) that parses,
/// else the built-in one.
fn load_baseline(p: &paths::Paths) -> (tune::Baseline, String) {
    if let Ok(text) = std::fs::read_to_string(p.baseline_file()) {
        if let Ok(b) = tune::Baseline::parse(&text) {
            return (b, "imported".into());
        }
    }
    (tune::Baseline::built_in(), "built-in".into())
}

/// Fetches the signed baseline and keeps it when it is another version than `have` (or always,
/// when asked by the player).
fn fetch_and_keep_baseline(
    file: &std::path::Path,
    have: &str,
    asked: bool,
) -> Result<String, String> {
    let text = update::fetch_baseline()?;
    let b = tune::Baseline::parse(&text)?;
    if b.version == have && !asked {
        return Ok(format!("{} is the latest", b.version));
    }
    std::fs::write(file, &text).map_err(|e| e.to_string())?;
    Ok(format!(
        "version {} from GitHub (signature checked) is now in use",
        b.version
    ))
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
    let (baseline, source) = load_baseline(&p);
    println!("baseline  {} ({source})", baseline.version);
    let plan = plan_for(&hw, &baseline, &cfg);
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
            &tail.city(),
            baseline.target_busy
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
    if let Ok(exe) = std::env::current_exe() {
        let _ = OWN_EXE.set(exe);
    }
    if let Some(i) = std::env::args().position(|a| a == "--perf-report") {
        // `LarpLauncher --perf-report [log]`: the report of a session (the newest by default).
        let p = paths::Paths::find();
        let log = std::env::args()
            .nth(i + 1)
            .map(std::path::PathBuf::from)
            .or_else(|| {
                let mut logs: Vec<_> = std::fs::read_dir(p.logs())
                    .ok()?
                    .flatten()
                    .filter_map(|e| Some((e.metadata().ok()?.modified().ok()?, e.path())))
                    .collect();
                logs.sort();
                logs.pop().map(|l| l.1)
            });
        if let Some(log) = log {
            let (b, _) = load_baseline(&p);
            print!(
                "{}",
                report::build(&log, &hw::detect(), &b, &update::installed(&p.root)).text
            );
        }
        return Ok(());
    }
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

#[cfg(test)]
mod build_tests {
    use super::*;
    use std::path::{Path, PathBuf};

    /// A save container under a build's (or LarpCity's) title data folder `title`.
    fn save(title: &Path, version: &str, text: &str) {
        let dir = title.join("saves").join(saves::USER).join("cfg").join("Player~1").join(version);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("0"), text).unwrap();
        std::fs::create_dir_all(title.join("storage")).unwrap();
    }

    fn read(title: &Path, version: &str) -> Option<String> {
        std::fs::read_to_string(title.join("saves").join(saves::USER).join("cfg/Player~1").join(version).join("0")).ok()
    }

    /// A folder of the test's own (`name`): the tests run in parallel.
    fn scratch(name: &str) -> (PathBuf, PathBuf) {
        let base = std::env::temp_dir().join(format!("larp-builds-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let root = base.join("Larp");
        std::fs::create_dir_all(&root).unwrap();
        (base, root)
    }

    #[test]
    fn saves_follow_the_player_between_the_two_builds() {
        let (base, root) = scratch("saves");
        let larpcity = root.join("data").join(paths::TITLE);
        let title = |b| build_dir(&root, b).join("data").join(paths::TITLE);
        save(&title(GameBuild::Sandwich), "v1", "played in LarpSandwich");
        // larp-more-better, newly installed with no saves, takes LarpSandwich's.
        let said = sync_saves_into(&root, &larpcity, GameBuild::MoreBetter);
        assert!(said.contains("Saves from LarpSandwich"), "{said}");
        assert_eq!(read(&title(GameBuild::MoreBetter), "v1").as_deref(), Some("played in LarpSandwich"));
        // Nothing bounces back: LarpSandwich's own are as new.
        assert_eq!(sync_saves_into(&root, &larpcity, GameBuild::Sandwich), "");
        // Played on in larp-more-better (saved later): LarpSandwich takes those before it opens,
        // keeping its own in its save-backups.
        std::thread::sleep(std::time::Duration::from_millis(1100));
        save(&title(GameBuild::MoreBetter), "v2", "played in larp-more-better");
        let said = sync_saves_into(&root, &larpcity, GameBuild::Sandwich);
        assert!(said.contains("Saves from larp-more-better"), "{said}");
        assert_eq!(read(&title(GameBuild::Sandwich), "v2").as_deref(), Some("played in larp-more-better"));
        assert!(build_dir(&root, GameBuild::Sandwich).join("data/save-backups").is_dir());
        // larp-more-better already has the newest: nothing taken.
        assert_eq!(sync_saves_into(&root, &larpcity, GameBuild::MoreBetter), "");
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn the_builds_live_beside_the_launcher_and_open_their_own_launchers() {
        let root = Path::new("C:/Games/Larp");
        assert_eq!(build_dir(root, GameBuild::Sandwich), Path::new("C:/Games/LarpSandwich"));
        assert_eq!(build_dir(root, GameBuild::MoreBetter), Path::new("C:/Games/LarpMoreBetter"));
        assert_eq!(build_exe(GameBuild::Sandwich), "LarpSandwich.exe");
        assert_eq!(build_exe(GameBuild::MoreBetter), "larp-launcher.exe");
    }

    #[test]
    fn only_a_larp_more_better_since_its_return_counts_as_current() {
        assert!(more_better_current("fork-v1.7.0-pre.1"));
        assert!(more_better_current("fork-v1.7.0"));
        assert!(more_better_current("fork-v1.8.0-pre.2"));
        // The v0.6.3 installs of 1.6.4 to 1.6.6.
        assert!(!more_better_current("fork-v1.6.6-pre.4"));
        assert!(!more_better_current("fork-v1.6.5"));
        assert!(more_better_current("fork-v1.7.3"), "a v0.8.1 install is offered v0.9.1");
        // A folder this launcher did not install has no tag.
        let (base, root) = scratch("tag");
        assert_eq!(build_tag(&build_dir(&root, GameBuild::MoreBetter)), None);
        let _ = std::fs::remove_dir_all(&base);
    }
}
