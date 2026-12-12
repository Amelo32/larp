//! The SDK's example mod. Build it (`cargo build --release -p hello`) and
//! copy `hello.dll` into `mods\sdk\`.
//!
//! - F11 shows or hides its panel: the player's coordinates, health and
//!   wanted level through natives (`GET_ENTITY_COORDS`, `GET_ENTITY_HEALTH`,
//!   `GET_PLAYER_WANTED_LEVEL`), the player's entity handle and vehicle.
//! - Shift+F11 spawns a vehicle five metres ahead (the model named by the
//!   stored `spawn_model`, `ambulance` by default) and tells when it is
//!   there.
//! - Ctrl+F11 clears the wanted level (`CLEAR_PLAYER_WANTED_LEVEL`).
//! - Notifications on start, entering or leaving a vehicle, saving.
//!
//! F5-F10 are larp's own keys.

use larp_mod_api::abi::{self, Tick, Vec3};
use larp_mod_api::guest::{Api, Event, Mod};
use larp_mod_api::natives::{entity, player};

const VK_F11: i32 = 0x7A;
const VK_SHIFT: i32 = 0x10;
const VK_CONTROL: i32 = 0x11;

pub struct Hello {
    shown: bool,
    spawning: Option<i32>,
}

/// The panel's position line.
pub fn position_line(label: &str, p: Vec3) -> String {
    format!("{label} {:>9.2} {:>9.2} {:>8.2}", p.x, p.y, p.z)
}

/// The point `metres` ahead of `p` along the flat part of `forward`.
pub fn ahead(p: Vec3, forward: Vec3, metres: f32) -> Vec3 {
    let len = (forward.x * forward.x + forward.y * forward.y)
        .sqrt()
        .max(1e-3);
    Vec3 {
        x: p.x + forward.x / len * metres,
        y: p.y + forward.y / len * metres,
        z: p.z,
    }
}

impl Hello {
    fn spawn_ahead(&mut self, api: &Api) {
        let model = api
            .storage_get("spawn_model")
            .unwrap_or_else(|| "ambulance".to_owned());
        let Some(cam) = api.camera() else { return };
        let at = player::player_ped_id()
            .and_then(|me| entity::get_entity_coords(me, false))
            .unwrap_or(cam.position);
        let heading = cam.forward.y.atan2(cam.forward.x).to_degrees() - 90.0;
        let key = larp_mod_api::hash::model_key(&model);
        match api.spawn(
            abi::SPAWN_VEHICLE,
            key,
            ahead(at, cam.forward, 5.0),
            heading,
        ) {
            Ok(request) => {
                self.spawning = Some(request);
                api.notify(&format!("Spawning {model}..."), 2000);
            }
            Err(code) => api.notify(&format!("Cannot spawn {model} ({code})"), 3000),
        }
    }
}

impl Mod for Hello {
    fn init(api: &Api) -> Self {
        api.info(&format!("hello: loaded on build {}", api.build_id()));
        api.notify(
            "Hello from the larp mod SDK (F11: panel, Shift+F11: spawn)",
            5000,
        );
        Hello {
            shown: true,
            spawning: None,
        }
    }

    fn tick(&mut self, api: &Api, tick: &Tick) {
        if api.key_pressed(VK_F11) {
            if api.key_down(VK_SHIFT) {
                self.spawn_ahead(api);
            } else if api.key_down(VK_CONTROL) {
                if let Ok(me) = player::player_ped_id()
                    && player::clear_player_wanted_level(me).is_ok()
                {
                    api.notify("Wanted level cleared", 2000);
                }
            } else {
                self.shown = !self.shown;
            }
        }
        if !self.shown || tick.in_play == 0 {
            return;
        }
        api.text("hello (F11)", 0xFFD27F);
        match player::player_ped_id() {
            Ok(me) => {
                if let Ok(p) = entity::get_entity_coords(me, false) {
                    api.text(&position_line("player", p), 0xFFFFFF);
                }
                if let Ok(h) = entity::get_entity_health(me) {
                    api.text(&format!("health {h}"), 0xA0FFA0);
                }
                if let Ok(w) = player::get_player_wanted_level(me) {
                    api.text(&format!("wanted {w}"), 0xFFA0A0);
                }
            }
            Err(code) => {
                // Natives unavailable: the handle's packed position, else the camera.
                let fallback = api.player().and_then(|p| api.entity_position(p).ok());
                match (fallback, api.camera()) {
                    (Some(p), _) => api.text(&position_line("player", p), 0xFFFFFF),
                    (None, Some(cam)) => api.text(&position_line("camera", cam.position), 0xA0C8FF),
                    _ => {}
                }
                api.text(&format!("natives unavailable ({code})"), 0xA0A8B8);
            }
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
            Event::Spawned { request, ok } if self.spawning == Some(*request) => {
                self.spawning = None;
                match (ok, api.spawn_result(*request)) {
                    (true, Ok(r)) => {
                        let handle = api
                            .entity_of_ref(r)
                            .map_or("?".to_owned(), |h| format!("{h:#x}"));
                        api.notify(&format!("Vehicle spawned ({handle})"), 3000);
                    }
                    _ => api.notify("The game refused the spawn", 3000),
                }
            }
            _ => {}
        }
    }
}

larp_mod_api::larp_mod!(Hello, name = "hello", version = "0.2.0");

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

    #[test]
    fn ahead_is_along_the_flat_view() {
        let p = ahead(
            Vec3 {
                x: 1.0,
                y: 2.0,
                z: 3.0,
            },
            Vec3 {
                x: 0.0,
                y: 2.0,
                z: -5.0,
            },
            5.0,
        );
        assert_eq!(
            p,
            Vec3 {
                x: 1.0,
                y: 7.0,
                z: 3.0
            }
        );
    }
}
