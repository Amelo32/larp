//! The mod host's logic that needs no game: key edges, events from world
//! changes, notifications, the mod panel, storage format, names, and the
//! entity-position calibration. `larp-hle::modhost` is the glue that feeds
//! these from the title and larp's overlay.

pub mod natives;
pub mod position;
pub mod store;

use std::collections::VecDeque;

use crate::abi;

/// Virtual keys as a bitset (256 keys).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Keys([u64; 4]);

impl Keys {
    pub const EMPTY: Keys = Keys([0; 4]);

    pub fn from_codes(codes: impl IntoIterator<Item = u8>) -> Self {
        let mut keys = Keys::default();
        for code in codes {
            keys.0[usize::from(code >> 6)] |= 1 << (code & 63);
        }
        keys
    }

    pub fn down(&self, vk: i32) -> bool {
        (0..256).contains(&vk) && self.0[(vk >> 6) as usize] & (1 << (vk & 63)) != 0
    }
}

/// One mod's view of key presses: a key is pressed in a tick when it is down
/// now and was not down at that mod's previous tick.
#[derive(Debug, Clone, Default)]
pub struct KeyEdges {
    previous: Keys,
    pressed: Keys,
}

impl KeyEdges {
    /// Called once at the start of the mod's tick with the keys down now.
    pub fn advance(&mut self, now: Keys) {
        for i in 0..4 {
            self.pressed.0[i] = now.0[i] & !self.previous.0[i];
        }
        self.previous = now;
    }

    pub fn pressed(&self, vk: i32) -> bool {
        self.pressed.down(vk)
    }
}

/// What the host reads from the world every tick to raise events.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct World {
    pub in_play: bool,
    pub player: abi::Entity,
    pub vehicle: abi::Entity,
}

/// An event before it is handed to mods.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Pending {
    pub kind: u32,
    pub a: u64,
    pub b: u64,
    pub text: Option<String>,
}

impl Pending {
    pub fn new(kind: u32, a: u64, b: u64) -> Self {
        Pending {
            kind,
            a,
            b,
            text: None,
        }
    }

    pub fn with_text(kind: u32, text: &str) -> Self {
        Pending {
            kind,
            a: 0,
            b: 0,
            text: Some(text.to_owned()),
        }
    }
}

/// The events between two readings of the world, in the order a mod wants
/// them: leaving a vehicle before a change of player, entering one after.
pub fn changes(old: &World, new: &World) -> Vec<Pending> {
    let mut out = Vec::new();
    if old.vehicle != new.vehicle && old.vehicle != abi::NO_ENTITY {
        out.push(Pending::new(
            abi::EVENT_VEHICLE_EXITED,
            u64::from(old.vehicle),
            0,
        ));
    }
    if old.player != new.player {
        out.push(Pending::new(
            abi::EVENT_PLAYER_CHANGED,
            u64::from(old.player),
            u64::from(new.player),
        ));
    }
    if old.vehicle != new.vehicle && new.vehicle != abi::NO_ENTITY {
        out.push(Pending::new(
            abi::EVENT_VEHICLE_ENTERED,
            u64::from(new.vehicle),
            0,
        ));
    }
    if old.in_play != new.in_play {
        out.push(Pending::new(
            abi::EVENT_IN_PLAY_CHANGED,
            u64::from(new.in_play),
            0,
        ));
    }
    out
}

/// Notifications on screen: newest last, at most [`Notifications::MOST`].
#[derive(Debug, Default)]
pub struct Notifications {
    items: VecDeque<(String, f64)>,
    changed: bool,
}

impl Notifications {
    pub const MOST: usize = 3;
    /// The longest a notification may ask to stay.
    pub const LONGEST_MS: u32 = 30_000;

    pub const fn new() -> Self {
        Notifications {
            items: VecDeque::new(),
            changed: false,
        }
    }

    pub fn push(&mut self, text: String, millis: u32, now: f64) {
        let millis = millis.clamp(500, Self::LONGEST_MS);
        if self.items.len() == Self::MOST {
            self.items.pop_front();
        }
        self.items
            .push_back((text, now + f64::from(millis) / 1000.0));
        self.changed = true;
    }

    /// Drops the expired; whether what shows changed since the last call.
    pub fn advance(&mut self, now: f64) -> bool {
        let before = self.items.len();
        self.items.retain(|(_, until)| *until > now);
        let changed = self.changed || self.items.len() != before;
        self.changed = false;
        changed
    }

    pub fn texts(&self) -> impl Iterator<Item = &str> {
        self.items.iter().map(|(t, _)| t.as_str())
    }

    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }
}

/// A line of the mod panel: text and its colour (`0xRRGGBB`).
pub type Line = (String, u32);

/// The mod panel's content and when it may be shown again: no more than
/// [`Panel::PER_SECOND`] times a second, and only when it changed (larp's
/// overlay draws a panel's pixels on each change).
#[derive(Debug, Default)]
pub struct Panel {
    shown: Vec<Line>,
    at: f64,
}

/// What to do with the overlay's mod panel.
#[derive(Debug, PartialEq)]
pub enum Show {
    Keep,
    Hide,
    Lines(Vec<Line>),
}

impl Panel {
    pub const PER_SECOND: f64 = 10.0;
    /// Lines past this are left out.
    pub const MOST_LINES: usize = 24;
    /// Characters past this in a line are cut.
    pub const MOST_CHARS: usize = 96;

    pub const fn new() -> Self {
        Panel {
            shown: Vec::new(),
            at: 0.0,
        }
    }

    pub fn offer(&mut self, mut lines: Vec<Line>, now: f64) -> Show {
        lines.truncate(Self::MOST_LINES);
        for (text, _) in &mut lines {
            if text.chars().count() > Self::MOST_CHARS {
                *text = text.chars().take(Self::MOST_CHARS).collect();
            }
        }
        if lines == self.shown {
            return Show::Keep;
        }
        if lines.is_empty() {
            self.shown.clear();
            return Show::Hide;
        }
        if !self.shown.is_empty() && now - self.at < 1.0 / Self::PER_SECOND {
            return Show::Keep;
        }
        self.shown = lines.clone();
        self.at = now;
        Show::Lines(lines)
    }
}

/// A mod name that is also a safe folder name: 1-48 of `[A-Za-z0-9_-]`.
pub fn valid_name(name: &str) -> bool {
    (1..=48).contains(&name.len())
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}

/// What is wrong with a mod's description, if anything.
pub fn check_desc(abi_version: u32, size: u32, name: Option<&str>) -> Result<(), String> {
    if !abi::compatible(abi_version) {
        return Err(format!(
            "built for SDK ABI {}.{}, larp has {}.{}",
            abi_version >> 16,
            abi_version & 0xffff,
            abi::ABI_MAJOR,
            abi::ABI_MINOR
        ));
    }
    if (size as usize) < size_of::<abi::ModDesc>() {
        return Err(format!(
            "description of {size} bytes, {} expected",
            size_of::<abi::ModDesc>()
        ));
    }
    match name {
        Some(n) if valid_name(n) => Ok(()),
        Some(n) => Err(format!(
            "name {n:?} is not 1-48 letters, digits, '_' or '-'"
        )),
        None => Err("no name".to_owned()),
    }
}

/// Whether `rva..rva+len` lies in an image of `size` bytes.
pub fn in_image(rva: u64, len: u64, size: u64) -> bool {
    len > 0 && rva.checked_add(len).is_some_and(|end| end <= size)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_key_is_pressed_once_per_hold() {
        let mut edges = KeyEdges::default();
        edges.advance(Keys::from_codes([0x75]));
        assert!(edges.pressed(0x75));
        edges.advance(Keys::from_codes([0x75]));
        assert!(!edges.pressed(0x75), "still held is not a new press");
        edges.advance(Keys::default());
        edges.advance(Keys::from_codes([0x75, 0xFF]));
        assert!(edges.pressed(0x75) && edges.pressed(0xFF));
        assert!(!edges.pressed(-1) && !edges.pressed(256));
    }

    #[test]
    fn world_changes_come_in_order() {
        let a = World {
            in_play: true,
            player: 0x6_0001,
            vehicle: 0x4_0002,
        };
        let b = World {
            in_play: true,
            player: 0x6_0003,
            vehicle: 0,
        };
        let events = changes(&a, &b);
        let kinds: Vec<u32> = events.iter().map(|e| e.kind).collect();
        assert_eq!(
            kinds,
            [abi::EVENT_VEHICLE_EXITED, abi::EVENT_PLAYER_CHANGED]
        );
        assert_eq!(events[1].a, 0x6_0001);
        assert_eq!(events[1].b, 0x6_0003);

        let c = World {
            in_play: false,
            player: 0x6_0003,
            vehicle: 0x4_0009,
        };
        let kinds: Vec<u32> = changes(&b, &c).iter().map(|e| e.kind).collect();
        assert_eq!(
            kinds,
            [abi::EVENT_VEHICLE_ENTERED, abi::EVENT_IN_PLAY_CHANGED]
        );
        assert!(changes(&c, &c).is_empty());
    }

    #[test]
    fn notifications_expire_and_keep_the_newest_three() {
        let mut n = Notifications::default();
        for i in 0..4 {
            n.push(format!("n{i}"), 2000, 0.0);
        }
        assert!(n.advance(0.1));
        assert_eq!(n.texts().collect::<Vec<_>>(), ["n1", "n2", "n3"]);
        assert!(!n.advance(1.0), "nothing changed");
        assert!(n.advance(2.5));
        assert!(n.is_empty());
    }

    #[test]
    fn notification_time_is_bounded() {
        let mut n = Notifications::default();
        n.push("x".into(), u32::MAX, 0.0);
        n.advance(0.0);
        assert!(!n.advance(29.0));
        assert!(n.advance(31.0));
    }

    #[test]
    fn the_panel_shows_changes_at_most_ten_times_a_second() {
        let mut p = Panel::default();
        let line = |s: &str| vec![(s.to_owned(), 0xffffff)];
        assert_eq!(p.offer(line("a"), 0.0), Show::Lines(line("a")));
        assert_eq!(p.offer(line("a"), 0.01), Show::Keep);
        assert_eq!(p.offer(line("b"), 0.05), Show::Keep, "too soon");
        assert_eq!(p.offer(line("b"), 0.11), Show::Lines(line("b")));
        assert_eq!(
            p.offer(vec![], 0.12),
            Show::Hide,
            "hiding is never held back"
        );
        assert_eq!(p.offer(vec![], 0.13), Show::Keep);
        assert_eq!(
            p.offer(line("c"), 0.14),
            Show::Lines(line("c")),
            "first show after a hide is at once"
        );
    }

    #[test]
    fn panel_lines_are_bounded() {
        let mut p = Panel::default();
        let lines: Vec<Line> = (0..40).map(|_| ("x".repeat(200), 0)).collect();
        let Show::Lines(shown) = p.offer(lines, 0.0) else {
            panic!()
        };
        assert_eq!(shown.len(), Panel::MOST_LINES);
        assert_eq!(shown[0].0.chars().count(), Panel::MOST_CHARS);
    }

    #[test]
    fn names_cannot_leave_the_folder() {
        assert!(valid_name("hello"));
        assert!(valid_name("Patrol_Callouts-2"));
        for bad in [
            "",
            "..",
            "a/b",
            "a\\b",
            "c:",
            "name with space",
            &"x".repeat(49),
            "é",
        ] {
            assert!(!valid_name(bad), "{bad:?}");
        }
    }

    #[test]
    fn descriptions_are_checked() {
        let size = size_of::<abi::ModDesc>() as u32;
        assert!(check_desc(abi::ABI_VERSION, size, Some("hello")).is_ok());
        assert!(check_desc(2 << 16, size, Some("hello")).is_err());
        assert!(check_desc(abi::ABI_VERSION, size - 8, Some("hello")).is_err());
        assert!(check_desc(abi::ABI_VERSION, size, None).is_err());
        assert!(check_desc(abi::ABI_VERSION, size, Some("../x")).is_err());
    }

    #[test]
    fn image_ranges() {
        assert!(in_image(0, 1, 1));
        assert!(!in_image(0, 0, 1));
        assert!(!in_image(1, 1, 1));
        assert!(!in_image(u64::MAX, 2, u64::MAX));
    }
}
