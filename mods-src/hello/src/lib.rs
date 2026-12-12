//! The SDK's example mod. Build it (`cargo build --release -p hello`) and
//! copy `hello.dll` into `mods\sdk\`. In play it shows the player's
//! coordinates (or the camera's, until the host has found where entities
//! keep theirs), the vehicle the player is in, and a notification on start,
//! on entering or leaving a vehicle, and on each save. F11 toggles the panel (F5-F10 are larp's);
//! the number of times it was toggled is kept in the mod's storage.

use larp_mod_api::abi::{self, Tick, Vec3};
use larp_mod_api::guest::{Api, Event, Mod};

const VK_F11: i32 = 0x7A;

pub struct Hello {
    shown: bool,
    toggles: u32,
}

/// The panel's position line.
pub fn position_line(label: &str, p: Vec3) -> String {
    format!("{label} {:>9.2} {:>9.2} {:>8.2}", p.x, p.y, p.z)
}

impl Mod for Hello {
    fn init(api: &Api) -> Self {
        let toggles = api
            .storage_get("toggles")
            .and_then(|v| v.parse().ok())
            .unwrap_or(0);
        api.info(&format!("hello: loaded on build {}", api.build_id()));
        api.notify("Hello from the larp mod SDK (F11: panel)", 5000);
        Hello {
            shown: true,
            toggles,
        }
    }

    fn tick(&mut self, api: &Api, tick: &Tick) {
        if api.key_pressed(VK_F11) {
            self.shown = !self.shown;
            self.toggles += 1;
            api.storage_set("toggles", Some(&self.toggles.to_string()));
        }
        if !self.shown || tick.in_play == 0 {
            return;
        }
        api.text("hello (F11)", 0xFFD27F);
        match api.player().map(|p| (p, api.entity_position(p))) {
            Some((_, Ok(pos))) => api.text(&position_line("player", pos), 0xFFFFFF),
            Some((_, Err(abi::ERR_UNAVAILABLE))) | None => match api.camera() {
                Some(cam) => api.text(&position_line("camera", cam.position), 0xA0C8FF),
                None => api.text("no position yet", 0xA0A8B8),
            },
            Some((_, Err(code))) => api.text(&format!("position error {code}"), 0xFF8080),
        }
        if let Some(p) = api.player() {
            api.text(&format!("ped    {p:#010x}"), 0xA0A8B8);
        }
        if let Some(v) = api.player_vehicle() {
            api.text(&format!("veh    {v:#010x}"), 0xA0A8B8);
        }
    }

    fn event(&mut self, api: &Api, event: &Event) {
        match event {
            Event::VehicleEntered(v) => api.notify(&format!("Entered vehicle {v:#x}"), 2500),
            Event::VehicleExited(_) => api.notify("Left the vehicle", 2500),
            Event::GameSaved(slot) => api.notify(&format!("Saved ({slot})"), 2500),
            Event::Reloaded => api.notify("hello reloaded", 2500),
            _ => {}
        }
    }
}

larp_mod_api::larp_mod!(Hello, name = "hello", version = "0.1.0");

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_position_line_is_aligned() {
        let line = position_line(
            "player",
            Vec3 {
                x: -1234.5,
                y: 42.0,
                z: 7.25,
            },
        );
        assert_eq!(line, "player  -1234.50     42.00     7.25");
    }
}
