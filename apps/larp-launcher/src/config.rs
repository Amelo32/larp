//! The launcher's own choices, kept in `data\launcher.ini` as `key = value` lines.

use std::path::Path;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Controls {
    Xbox,
    PlayStation,
    Keyboard,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Console {
    SeriesX,
    SeriesS,
}

/// The game build the Play tab installs and opens. Saves follow the player between them: before
/// one opens, the other's are taken in when they were saved later.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GameBuild {
    /// LarpSandwich, in `LarpSandwich\` beside this folder (the default from 1.6.7 to 1.7.0).
    Sandwich,
    /// larp-more-better (v0.8.1 and later, with the fork's changes), in `LarpMoreBetter\`: the
    /// default since 1.7.1 (a choice saved before stays).
    MoreBetter,
}

#[derive(Clone, Debug)]
pub struct Config {
    pub controls: Controls,
    pub console: Console,
    /// Signed updates from the fork's GitHub releases: off unless the player turns them on.
    pub updates: bool,
    pub last_update_check: u64,
    /// The player says the NVIDIA App settings are made (they cannot be checked from here).
    pub nvidia_app_done: bool,
    /// Keep the window on top while the game runs (the performance panel).
    pub on_top_while_playing: bool,
    /// After each session, move the render size one step toward the target load by itself.
    pub auto_adjust: bool,
    /// The render size corrected from play: the tuned one from then on.
    pub tuned_upscale: Option<u32>,
    /// The game's output when [`Self::tuned_upscale`] was taken: another output rescales it
    /// (`tune::rescale_upscale`). `None` for a size taken before this was kept.
    pub tuned_output: Option<(u32, u32)>,
    /// Stable releases only, or pre-releases too (both signed and checked alike).
    pub channel: crate::update::Channel,
    /// The release installed although it changed the updater's security code: update checks stay
    /// off, and the Updates tab asks to check it, until the player turns them on again.
    pub security_review: Option<String>,
    /// Start the game with the mod SDK (`LARP_MOD_SDK`), which loads `mods\sdk\*.dll`.
    pub mods_sdk: bool,
    /// VI-Ultrawide (`LARP_ULTRAWIDE`): unset = on for a screen wider than 16:9.
    pub ultrawide: Option<bool>,
    /// Send each session's performance report to the fork's Discord (the player agreed).
    pub discord_reports: bool,
    /// VI-Ultrawide's output size; `None`: the desktop's (a DSR/DLDSR mode when one is set).
    pub ultrawide_size: Option<(u32, u32)>,
    /// Send each session's report to GitHub through the GitHub CLI (the player agreed).
    pub github_reports: bool,
    /// Security scan of an update before it is installed (`scan.rs`): on unless turned off.
    pub scan_updates: bool,
    /// Which build Play starts: larp-more-better (`Some(true)`), LarpCity (`Some(false)`), or
    /// unset: larp-more-better when it is installed beside this folder, else LarpCity.
    pub play_more_better: Option<bool>,
    /// larp-more-better: VI-Ultrawide on (`LARP_ULTRAWIDE`), for ultrawide and any size.
    pub mb_ultrawide: bool,
    /// larp-more-better's ultrawide output size; `None`: the desktop's.
    pub mb_ultrawide_size: Option<(u32, u32)>,
    /// larp-more-better's render size as a percentage of the output (33 to 100); `None`: its
    /// own upscaler mode setting.
    pub mb_upscale: Option<u32>,
    /// The game build the Play tab shows (`game_build`).
    pub game: GameBuild,
}

impl Default for Config {
    fn default() -> Self {
        Config {
            controls: Controls::Xbox,
            console: Console::SeriesX,
            updates: false,
            last_update_check: 0,
            nvidia_app_done: false,
            on_top_while_playing: false,
            auto_adjust: false,
            tuned_upscale: None,
            tuned_output: None,
            channel: crate::update::Channel::Stable,
            security_review: None,
            mods_sdk: false,
            ultrawide: None,
            discord_reports: false,
            ultrawide_size: None,
            github_reports: false,
            scan_updates: true,
            play_more_better: None,
            mb_ultrawide: false,
            mb_ultrawide_size: None,
            mb_upscale: None,
            game: GameBuild::MoreBetter,
        }
    }
}

impl Config {
    /// Whether VI-Ultrawide is on: the player's choice, else on for a screen wider than 16:9 and
    /// for a DSR / DLDSR desktop (the game outputs only its own few sizes; VI-Ultrawide any).
    pub fn ultrawide_on(&self, display: (u32, u32)) -> bool {
        self.ultrawide.unwrap_or(
            f64::from(display.0) / f64::from(display.1.max(1)) > 1.9
                || crate::tune::is_dsr(display),
        )
    }

    pub fn load(path: &Path) -> Config {
        let mut c = Config::default();
        let Ok(text) = std::fs::read_to_string(path) else {
            return c;
        };
        for line in text.lines() {
            let Some((k, v)) = line.split_once('=') else {
                continue;
            };
            let (k, v) = (k.trim(), v.trim());
            match k {
                "controls" => {
                    c.controls = match v {
                        "playstation" => Controls::PlayStation,
                        "keyboard" => Controls::Keyboard,
                        _ => Controls::Xbox,
                    }
                }
                "console" => {
                    c.console = if v == "series-s" {
                        Console::SeriesS
                    } else {
                        Console::SeriesX
                    }
                }
                "updates" => c.updates = v == "on",
                "last_update_check" => c.last_update_check = v.parse().unwrap_or(0),
                "nvidia_app_done" => c.nvidia_app_done = v == "yes",
                "on_top_while_playing" => c.on_top_while_playing = v == "yes",
                "auto_adjust" => c.auto_adjust = v == "yes",
                "mods_sdk" => c.mods_sdk = v == "yes",
                "discord_reports" => c.discord_reports = v == "yes",
                "github_reports" => c.github_reports = v == "yes",
                "scan_updates" => c.scan_updates = v != "no",
                "mb_ultrawide" => c.mb_ultrawide = v == "yes",
                "mb_ultrawide_size" => c.mb_ultrawide_size = size(v),
                "mb_upscale" => c.mb_upscale = v.trim_end_matches('%').parse().ok().filter(|p| (33..=100).contains(p)),
                "play_build" => {
                    c.play_more_better = match v {
                        "larp-more-better" => Some(true),
                        "larpcity" => Some(false),
                        _ => None,
                    }
                }
                "game_build" => {
                    c.game = if v == "larpsandwich" { GameBuild::Sandwich } else { GameBuild::MoreBetter }
                }
                "ultrawide_size" => c.ultrawide_size = size(v),
                "tuned_output" => c.tuned_output = size(v),
                "security_review" => {
                    c.security_review = (v != "none" && !v.is_empty()).then(|| v.to_owned())
                }
                "update_channel" => {
                    c.channel = if v == "prerelease" {
                        crate::update::Channel::PreRelease
                    } else {
                        crate::update::Channel::Stable
                    }
                }
                "ultrawide" => {
                    c.ultrawide = match v {
                        "yes" => Some(true),
                        "no" => Some(false),
                        _ => None,
                    }
                }
                "tuned_upscale" => c.tuned_upscale = v.trim_end_matches('%').parse().ok(),
                _ => {}
            }
        }
        c
    }

    pub fn save(&self, path: &Path) {
        let controls = match self.controls {
            Controls::Xbox => "xbox",
            Controls::PlayStation => "playstation",
            Controls::Keyboard => "keyboard",
        };
        let console = match self.console {
            Console::SeriesX => "series-x",
            Console::SeriesS => "series-s",
        };
        let yes = |b: bool| if b { "yes" } else { "no" };
        let text = format!(
            "; LarpLauncher's choices\r\ncontrols = {controls}\r\nconsole = {console}\r\nupdates = {}\r\nlast_update_check = {}\r\nnvidia_app_done = {}\r\non_top_while_playing = {}\r\nauto_adjust = {}\r\ntuned_upscale = {}\r\nmods_sdk = {}\r\nultrawide = {}\r\ndiscord_reports = {}\r\nultrawide_size = {}\r\ngithub_reports = {}\r\nscan_updates = {}\r\ntuned_output = {}\r\nupdate_channel = {}\r\nsecurity_review = {}\r\nplay_build = {}\r\nmb_ultrawide = {}\r\nmb_ultrawide_size = {}\r\nmb_upscale = {}\r\ngame_build = {}\r\n",
            if self.updates { "on" } else { "off" },
            self.last_update_check,
            yes(self.nvidia_app_done),
            yes(self.on_top_while_playing),
            yes(self.auto_adjust),
            self.tuned_upscale
                .map_or("none".to_owned(), |u| format!("{u}%")),
            yes(self.mods_sdk),
            self.ultrawide.map_or("auto", yes),
            yes(self.discord_reports),
            self.ultrawide_size
                .map_or("desktop".to_owned(), |(w, h)| format!("{w}x{h}")),
            yes(self.github_reports),
            yes(self.scan_updates),
            self.tuned_output
                .map_or("none".to_owned(), |(w, h)| format!("{w}x{h}")),
            match self.channel {
                crate::update::Channel::Stable => "stable",
                crate::update::Channel::PreRelease => "prerelease",
            },
            self.security_review.as_deref().unwrap_or("none"),
            match self.play_more_better {
                Some(true) => "larp-more-better",
                Some(false) => "larpcity",
                None => "auto",
            },
            yes(self.mb_ultrawide),
            self.mb_ultrawide_size.map_or("desktop".to_owned(), |(w, h)| format!("{w}x{h}")),
            self.mb_upscale.map_or("own".to_owned(), |p| format!("{p}%")),
            match self.game {
                GameBuild::Sandwich => "larpsandwich",
                GameBuild::MoreBetter => "larp-more-better",
            },
        );
        if let Some(dir) = path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let _ = std::fs::write(path, text);
    }
}

/// A `WxH` size; `None` for anything else (`desktop`, `none`).
fn size(v: &str) -> Option<(u32, u32)> {
    v.split_once('x')
        .and_then(|(a, b)| Some((a.trim().parse().ok()?, b.trim().parse().ok()?)))
}

#[cfg(test)]
mod tuned_output_tests {
    use super::Config;

    #[test]
    fn the_output_of_a_tuned_render_size_is_kept_and_an_old_file_has_none() {
        let dir = std::env::temp_dir().join(format!("larp-launcher-config-{}", std::process::id()));
        let path = dir.join("launcher.ini");
        let mut c = Config::default();
        c.tuned_upscale = Some(58);
        c.tuned_output = Some((3440, 1440));
        c.save(&path);
        let back = Config::load(&path);
        assert_eq!((back.tuned_upscale, back.tuned_output), (Some(58), Some((3440, 1440))));
        // A file from before tuned_output: the size stays, its output is unknown.
        std::fs::write(&path, "tuned_upscale = 58%\r\n").unwrap();
        let old = Config::load(&path);
        assert_eq!((old.tuned_upscale, old.tuned_output), (Some(58), None));
        let _ = std::fs::remove_dir_all(&dir);
    }
}

#[cfg(test)]
mod play_build_tests {
    use super::Config;

    #[test]
    fn the_play_build_choice_is_kept_and_an_old_file_is_automatic() {
        let dir = std::env::temp_dir().join(format!("larp-launcher-build-{}", std::process::id()));
        let path = dir.join("launcher.ini");
        for choice in [Some(true), Some(false), None] {
            let c = Config { play_more_better: choice, ..Config::default() };
            c.save(&path);
            assert_eq!(Config::load(&path).play_more_better, choice);
        }
        std::fs::write(&path, "controls = xbox\r\n").unwrap();
        assert_eq!(Config::load(&path).play_more_better, None);
        let c = Config { mb_ultrawide: true, mb_ultrawide_size: Some((5160, 2160)), mb_upscale: Some(77), ..Config::default() };
        c.save(&path);
        let back = Config::load(&path);
        assert_eq!((back.mb_ultrawide, back.mb_ultrawide_size, back.mb_upscale), (true, Some((5160, 2160)), Some(77)));
        let c = Config { mb_upscale: None, ..Config::default() };
        c.save(&path);
        assert_eq!(Config::load(&path).mb_upscale, None);
        // The game build: kept; a file from before it, or the old LarpCity choice, is larp-more-better.
        for game in [super::GameBuild::MoreBetter, super::GameBuild::Sandwich] {
            Config { game, ..Config::default() }.save(&path);
            assert_eq!(Config::load(&path).game, game);
        }
        std::fs::write(&path, "play_build = larp-more-better\r\n").unwrap();
        let old = Config::load(&path);
        assert_eq!((old.game, old.play_more_better), (super::GameBuild::MoreBetter, Some(true)));
        assert_eq!(Config::default().game, super::GameBuild::MoreBetter);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
