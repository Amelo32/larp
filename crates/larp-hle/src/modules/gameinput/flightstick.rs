//! Flight sticks in the pilot's seat: a yoke and a throttle quadrant (or any
//! joystick SDL lists) fly the aircraft through the pad the title reads.
//!
//! SDL's thread (`super::sdl`) opens the joysticks whose names `flight.ini`
//! (beside `controls.ini`) mentions, keeps them out of the pad slots, and
//! writes their axes, buttons and hats into [`DEVICES`] every tick. The poll
//! ([`apply`]) reads them only while the player sits in an aircraft's pilot
//! seat (`crate::vehicle::seat`) and puts them on the first pad the title
//! sees, in the title's aircraft scheme: the left stick pitches and rolls, RT
//! is the throttle (a helicopter's climb), LT the brake or reverse (descend),
//! X and B yaw, L3 the landing gear, RB fires. Elsewhere the sticks do nothing
//! and the pad is untouched.
//!
//! An input is written `<name>:<input>`: `<name>` is a part of the device's
//! name (any case), `<input>` an axis `a1`.., a button `b1`.., or a hat's
//! direction `h1.left` (`.right`, `.up`, `.down`), all counted from 1; a `-`
//! before an axis turns it round (`yoke:-a2`). With `log = on` every button
//! pressed and axis moved is logged with the text to write for it.

use std::path::PathBuf;
use std::sync::{Mutex, OnceLock};

use super::{B, LEFT_STICK, PADS, PadState, RIGHT_SHOULDER, X, lock};

/// A joystick as SDL's thread last read it.
#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct Device {
    pub name: String,
    pub axes: Vec<i16>,
    pub buttons: Vec<bool>,
    pub hats: Vec<u8>,
}

/// The open flight sticks, written by SDL's thread.
pub(super) static DEVICES: Mutex<Vec<Device>> = Mutex::new(Vec::new());

const HAT_UP: u8 = 1;
const HAT_RIGHT: u8 = 2;
const HAT_DOWN: u8 = 4;
const HAT_LEFT: u8 = 8;

#[derive(Clone, Debug, PartialEq)]
enum Kind {
    Axis { invert: bool },
    Button,
    Hat(u8),
}

/// One physical input: which device (a part of its name), which input.
#[derive(Clone, Debug, PartialEq)]
struct Input {
    device: String,
    kind: Kind,
    /// 0-based.
    index: usize,
}

impl Input {
    fn parse(text: &str) -> Option<Input> {
        let text = text.trim();
        if text.is_empty() || text.eq_ignore_ascii_case("none") {
            return None;
        }
        let (device, input) = text.rsplit_once(':')?;
        let device = device.trim().to_ascii_lowercase();
        let mut input = input.trim().to_ascii_lowercase();
        let invert = input.starts_with('-');
        if invert {
            input.remove(0);
        }
        let number = |s: &str| s.parse::<usize>().ok().filter(|&n| n >= 1).map(|n| n - 1);
        let (kind, index) = if let Some(n) = input.strip_prefix('a') {
            (Kind::Axis { invert }, number(n)?)
        } else if let Some(n) = input.strip_prefix('b') {
            (Kind::Button, number(n)?)
        } else if let Some(rest) = input.strip_prefix('h') {
            let (n, dir) = rest.split_once('.')?;
            let dir = match dir {
                "up" => HAT_UP,
                "right" => HAT_RIGHT,
                "down" => HAT_DOWN,
                "left" => HAT_LEFT,
                _ => return None,
            };
            (Kind::Hat(dir), number(n)?)
        } else {
            return None;
        };
        (!device.is_empty()).then_some(Input { device, kind, index })
    }

    fn device<'a>(&self, devices: &'a [Device]) -> Option<&'a Device> {
        devices.iter().find(|d| d.name.to_ascii_lowercase().contains(&self.device))
    }

    /// -1 to 1 for an axis; 0 or 1 for a button or a hat's direction.
    fn stick(&self, devices: &[Device]) -> f32 {
        let Some(d) = self.device(devices) else { return 0.0 };
        match self.kind {
            Kind::Axis { invert } => {
                let v = d.axes.get(self.index).map_or(0.0, |&v| (f32::from(v) / 32767.0).clamp(-1.0, 1.0));
                if invert { -v } else { v }
            }
            Kind::Button => f32::from(u8::from(d.buttons.get(self.index).copied().unwrap_or(false))),
            Kind::Hat(dir) => f32::from(u8::from(d.hats.get(self.index).is_some_and(|h| h & dir != 0))),
        }
    }

    /// 0 to 1: a lever's travel from its back stop, or a button held.
    fn lever(&self, devices: &[Device]) -> f32 {
        let Some(d) = self.device(devices) else { return 0.0 };
        match self.kind {
            Kind::Axis { invert } => {
                let t = d.axes.get(self.index).map_or(0.0, |&v| (f32::from(v) + 32768.0) / 65535.0);
                if invert { 1.0 - t } else { t }
            }
            _ => self.stick(devices),
        }
    }

    fn held(&self, devices: &[Device]) -> bool {
        match self.kind {
            Kind::Axis { .. } => self.stick(devices) > 0.5,
            _ => self.stick(devices) > 0.0,
        }
    }
}

/// `flight.ini`.
#[derive(Clone, Debug)]
struct Config {
    enabled: bool,
    log: bool,
    dead_zone: f32,
    roll: Option<Input>,
    pitch: Option<Input>,
    throttle: Option<Input>,
    brake: Option<Input>,
    yaw_left: Option<Input>,
    yaw_right: Option<Input>,
    gear: Option<Input>,
    fire: Option<Input>,
}

/// The defaults: a yoke's first two axes and its hat, a Bravo's first lever.
const DEFAULTS: &[(&str, &str)] = &[
    ("enabled", "on"),
    ("log", "on"),
    ("dead_zone", "0.04"),
    ("roll", "yoke:a1"),
    ("pitch", "yoke:a2"),
    ("throttle", "bravo:a1"),
    ("brake", "none"),
    ("yaw_left", "yoke:h1.left"),
    ("yaw_right", "yoke:h1.right"),
    ("gear", "none"),
    ("fire", "none"),
];

fn on_off(v: &str) -> bool {
    matches!(v.trim().to_ascii_lowercase().as_str(), "on" | "1" | "true" | "yes")
}

impl Config {
    fn from_text(text: &str) -> Config {
        let mut values: Vec<(String, String)> =
            DEFAULTS.iter().map(|&(k, v)| (k.to_owned(), v.to_owned())).collect();
        for line in text.lines() {
            let line = line.split([';', '#']).next().unwrap_or("").trim();
            let Some((k, v)) = line.split_once('=') else { continue };
            let k = k.trim().to_ascii_lowercase();
            if let Some(slot) = values.iter_mut().find(|(key, _)| *key == k) {
                slot.1 = v.trim().to_owned();
            } else {
                tracing::warn!("flight sticks: flight.ini: unknown key `{k}`, ignored");
            }
        }
        let get = |k: &str| values.iter().find(|(key, _)| key == k).map(|(_, v)| v.as_str()).unwrap_or("");
        let input = |k: &str| {
            let v = get(k);
            let parsed = Input::parse(v);
            if parsed.is_none() && !v.trim().is_empty() && !v.trim().eq_ignore_ascii_case("none") {
                tracing::warn!("flight sticks: flight.ini: `{k} = {v}` is not `<name>:a1`, `:b1` or `:h1.left`, ignored");
            }
            parsed
        };
        Config {
            enabled: on_off(get("enabled")),
            log: on_off(get("log")),
            dead_zone: get("dead_zone").parse::<f32>().unwrap_or(0.04).clamp(0.0, 0.5),
            roll: input("roll"),
            pitch: input("pitch"),
            throttle: input("throttle"),
            brake: input("brake"),
            yaw_left: input("yaw_left"),
            yaw_right: input("yaw_right"),
            gear: input("gear"),
            fire: input("fire"),
        }
    }

    fn inputs(&self) -> impl Iterator<Item = &Input> {
        [&self.roll, &self.pitch, &self.throttle, &self.brake, &self.yaw_left, &self.yaw_right, &self.gear, &self.fire]
            .into_iter()
            .flatten()
    }
}

fn path() -> PathBuf {
    if let Some(p) = std::env::var_os("LARP_FLIGHT_INI").filter(|p| !p.is_empty()) {
        return PathBuf::from(p);
    }
    super::mouse::controls_path().with_file_name("flight.ini")
}

fn config() -> &'static Config {
    static CONFIG: OnceLock<Config> = OnceLock::new();
    CONFIG.get_or_init(|| {
        let path = path();
        let text = std::fs::read_to_string(&path).unwrap_or_default();
        let config = Config::from_text(&text);
        if config.enabled {
            tracing::info!(
                "flight sticks: {} ({}): roll {:?}, pitch {:?}, throttle {:?}",
                path.display(),
                if text.is_empty() { "not there, the defaults" } else { "read" },
                config.roll.as_ref().map(|i| &i.device),
                config.pitch.as_ref().map(|i| &i.device),
                config.throttle.as_ref().map(|i| &i.device),
            );
        }
        config
    })
}

/// Whether flight sticks may be used (`enabled` in `flight.ini`, on by default).
pub fn wanted() -> bool {
    config().enabled
}

/// Whether SDL's thread should open the joystick of this name as a flight
/// stick (and keep it out of the pad slots).
pub(super) fn wants(name: &str) -> bool {
    let c = config();
    let name = name.to_ascii_lowercase();
    c.enabled && c.inputs().any(|i| name.contains(&i.device))
}

/// Logs what changed on a stick since `before`, with the text that names it
/// in `flight.ini` (`log = on`).
pub(super) fn log_changes(before: &Device, now: &Device, logged_axes: &mut Vec<i16>) {
    if !config().log {
        return;
    }
    let short = short_name(&now.name);
    for (i, (&b, &n)) in before.buttons.iter().zip(&now.buttons).enumerate() {
        if n && !b {
            tracing::info!("flight sticks: {}: button pressed, in flight.ini `{short}:b{}`", now.name, i + 1);
        }
    }
    for (i, (&b, &n)) in before.hats.iter().zip(&now.hats).enumerate() {
        if n != b && n != 0 {
            let dir = [(HAT_UP, "up"), (HAT_RIGHT, "right"), (HAT_DOWN, "down"), (HAT_LEFT, "left")]
                .iter()
                .filter(|(bit, _)| n & bit != 0)
                .map(|(_, d)| *d)
                .collect::<Vec<_>>()
                .join("+");
            tracing::info!("flight sticks: {}: hat {dir}, in flight.ini `{short}:h{}.{dir}`", now.name, i + 1);
        }
    }
    logged_axes.resize(now.axes.len(), i16::MIN);
    for (i, &v) in now.axes.iter().enumerate() {
        let last = logged_axes[i];
        if last == i16::MIN {
            logged_axes[i] = v;
            continue;
        }
        if (i32::from(v) - i32::from(last)).abs() > 16384 {
            logged_axes[i] = v;
            tracing::info!(
                "flight sticks: {}: axis moved to {:+.2}, in flight.ini `{short}:a{}`",
                now.name,
                f32::from(v) / 32767.0,
                i + 1
            );
        }
    }
}

/// A word of the device's name to match it by: the configured part it
/// matched, else its first word.
fn short_name(name: &str) -> String {
    let lower = name.to_ascii_lowercase();
    config()
        .inputs()
        .map(|i| i.device.clone())
        .find(|d| lower.contains(d.as_str()))
        .unwrap_or_else(|| lower.split_whitespace().next().unwrap_or("stick").to_owned())
}

/// In the pilot's seat, the flight sticks on the first pad (a pad made in
/// slot 0 when there is none).
pub(super) fn apply(pads: &mut [Option<PadState>; PADS]) {
    let c = config();
    if !c.enabled {
        return;
    }
    let devices = lock(&DEVICES).clone();
    if devices.is_empty() {
        return;
    }
    if crate::vehicle::seat() != crate::vehicle::Seat::AircraftPilot {
        return;
    }
    let slot = pads.iter().position(Option::is_some).unwrap_or(0);
    let pad = pads[slot].get_or_insert_with(PadState::default);
    fly(c, &devices, pad);
}

fn fly(c: &Config, devices: &[Device], pad: &mut PadState) {
    let dead = |v: f32| if v.abs() < c.dead_zone { 0.0 } else { v };
    // The stick pushed further wins, so the pad still flies when the yoke rests.
    let stronger = |pad: f32, stick: f32| if stick.abs() > pad.abs() { stick } else { pad };
    if let Some(i) = &c.roll {
        pad.left_x = stronger(pad.left_x, dead(i.stick(devices)));
    }
    if let Some(i) = &c.pitch {
        // A stick's y is positive down on SDL's side; the pad's is up.
        pad.left_y = stronger(pad.left_y, -dead(i.stick(devices)));
    }
    let lever = |i: &Option<Input>| i.as_ref().map_or(0.0, |i| {
        let t = i.lever(devices);
        if t < c.dead_zone { 0.0 } else { t }
    });
    pad.right_trigger = pad.right_trigger.max(lever(&c.throttle));
    pad.left_trigger = pad.left_trigger.max(lever(&c.brake));
    let held = |i: &Option<Input>| i.as_ref().is_some_and(|i| i.held(devices));
    for (input, bit) in [(&c.yaw_left, X), (&c.yaw_right, B), (&c.gear, LEFT_STICK), (&c.fire, RIGHT_SHOULDER)] {
        if held(input) {
            pad.buttons |= bit;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn yoke(x: i16, y: i16, hat: u8) -> Device {
        Device { name: "TCA YOKE BOEING".into(), axes: vec![x, y], buttons: vec![false; 4], hats: vec![hat] }
    }

    fn bravo(lever: i16, button3: bool) -> Device {
        Device {
            name: "Bravo Throttle Quadrant".into(),
            axes: vec![lever, 0],
            buttons: vec![false, false, button3],
            hats: vec![],
        }
    }

    #[test]
    fn parses_inputs() {
        assert_eq!(
            Input::parse("Yoke:-A2"),
            Some(Input { device: "yoke".into(), kind: Kind::Axis { invert: true }, index: 1 })
        );
        assert_eq!(Input::parse("bravo:b31"), Some(Input { device: "bravo".into(), kind: Kind::Button, index: 30 }));
        assert_eq!(Input::parse("yoke:h1.left"), Some(Input { device: "yoke".into(), kind: Kind::Hat(HAT_LEFT), index: 0 }));
        assert_eq!(Input::parse("none"), None);
        assert_eq!(Input::parse("yoke:a0"), None);
        assert_eq!(Input::parse("yoke:z1"), None);
    }

    #[test]
    fn defaults_fly_a_yoke_and_a_bravo() {
        let c = Config::from_text("");
        let devices = [yoke(32767, 32767, HAT_LEFT), bravo(32767, false)];
        let mut pad = PadState::default();
        fly(&c, &devices, &mut pad);
        assert_eq!(pad.left_x, 1.0);
        // Yoke pulled back: stick back (nose up).
        assert_eq!(pad.left_y, -1.0);
        assert_eq!(pad.right_trigger, 1.0);
        assert_eq!(pad.buttons & X, X);
        assert_eq!(pad.buttons & B, 0);
    }

    #[test]
    fn lever_at_its_back_stop_is_idle_and_the_pad_keeps_its_own() {
        let c = Config::from_text("");
        let devices = [yoke(0, 0, 0), bravo(-32768, false)];
        let mut pad = PadState { left_x: 0.5, right_trigger: 0.3, ..PadState::default() };
        fly(&c, &devices, &mut pad);
        assert_eq!(pad.left_x, 0.5);
        assert_eq!(pad.right_trigger, 0.3);
    }

    #[test]
    fn ini_overrides_and_buttons() {
        let c = Config::from_text("brake = bravo:b3\ngear = bravo:b3 ; same button\npitch = yoke:-a2\n");
        let devices = [yoke(0, 32767, 0), bravo(-32768, true)];
        let mut pad = PadState::default();
        fly(&c, &devices, &mut pad);
        assert_eq!(pad.left_trigger, 1.0);
        assert_eq!(pad.buttons & LEFT_STICK, LEFT_STICK);
        assert_eq!(pad.left_y, 1.0);
    }

    #[test]
    fn missing_device_reads_as_rest() {
        let c = Config::from_text("");
        let mut pad = PadState::default();
        fly(&c, &[], &mut pad);
        assert_eq!(pad, PadState::default());
    }
}
