//! Finding where an entity keeps its world position, in game: the title's
//! entity layout is known only in part (`docs/mod-sdk/survey.md` §4).
//!
//! Each tick in play the host reads the player entity's first bytes and the
//! camera's position. A position is a triple of finite floats near the
//! camera (the follow camera is a few metres from the player, more in a
//! vehicle). An offset that is such a triple for [`Calibrator::STEADY`]
//! ticks in a row, while the camera moved, is taken; the conventional
//! RAGE offset ([`PREFERRED`]) wins a tie.

use crate::abi::Vec3;

/// Where RAGE entities kept their position (the matrix at +0x60, its
/// translation row at +0x90), tried first.
pub const PREFERRED: usize = 0x90;
/// How far from the camera a player position may be (metres).
pub const NEAR: f32 = 15.0;
/// Bytes of the entity looked at.
pub const SPAN: usize = 0x400;

fn dist2(a: Vec3, b: Vec3) -> f32 {
    let (dx, dy, dz) = (a.x - b.x, a.y - b.y, a.z - b.z);
    dx * dx + dy * dy + dz * dz
}

/// The offsets in `bytes` (from offset 0x10, 4-aligned) holding a position
/// within [`NEAR`] of `camera`.
pub fn candidates(bytes: &[u8], camera: Vec3) -> Vec<usize> {
    let f = |at: usize| f32::from_le_bytes(bytes[at..at + 4].try_into().unwrap());
    (0x10..bytes.len().saturating_sub(11))
        .step_by(4)
        .filter(|&at| {
            let v = Vec3 {
                x: f(at),
                y: f(at + 4),
                z: f(at + 8),
            };
            let plausible = [v.x, v.y, v.z]
                .iter()
                .all(|c| c.is_finite() && c.abs() < 100_000.0);
            // An exact zero is a neighbouring field (or padding) far more often
            // than a coordinate; and nothing is played within a metre of the
            // map's origin.
            let real = v.x != 0.0 && v.y != 0.0 && v.z != 0.0 && v.x.abs() + v.y.abs() > 1.0;
            plausible && real && dist2(v, camera) <= NEAR * NEAR
        })
        .collect()
}

#[derive(Debug, Default)]
pub struct Calibrator {
    /// Each candidate offset and the ticks in a row it was one.
    runs: Vec<(usize, u32)>,
    first_camera: Option<Vec3>,
    camera_moved: bool,
    settled: Option<usize>,
}

impl Calibrator {
    pub const STEADY: u32 = 30;

    /// A calibrator that has seen nothing (usable in a `static`).
    pub const fn new() -> Self {
        Calibrator {
            runs: Vec::new(),
            first_camera: None,
            camera_moved: false,
            settled: None,
        }
    }

    /// How far the camera must have moved during the run (metres).
    pub const MOVED: f32 = 1.0;

    pub fn settled(&self) -> Option<usize> {
        self.settled
    }

    /// Feeds one tick; returns the offset once settled.
    pub fn feed(&mut self, bytes: &[u8], camera: Vec3) -> Option<usize> {
        if self.settled.is_some() {
            return self.settled;
        }
        let first = *self.first_camera.get_or_insert(camera);
        if dist2(first, camera) >= Self::MOVED * Self::MOVED {
            self.camera_moved = true;
        }
        let now = candidates(bytes, camera);
        self.runs.retain(|(at, _)| now.contains(at));
        for at in now {
            match self.runs.iter_mut().find(|(a, _)| *a == at) {
                Some(run) => run.1 += 1,
                None => self.runs.push((at, 1)),
            }
        }
        if !self.camera_moved {
            return None;
        }
        let steady: Vec<usize> = self
            .runs
            .iter()
            .filter(|(_, n)| *n >= Self::STEADY)
            .map(|(a, _)| *a)
            .collect();
        self.settled = if steady.contains(&PREFERRED) {
            Some(PREFERRED)
        } else {
            steady.into_iter().min()
        };
        self.settled
    }

    /// The offsets steady so far (for the log).
    pub fn steady(&self) -> Vec<usize> {
        self.runs
            .iter()
            .filter(|(_, n)| *n >= Self::STEADY)
            .map(|(a, _)| *a)
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entity(at: usize, p: Vec3) -> Vec<u8> {
        let mut b = vec![0u8; SPAN];
        for (i, c) in [p.x, p.y, p.z].iter().enumerate() {
            b[at + i * 4..at + i * 4 + 4].copy_from_slice(&c.to_le_bytes());
        }
        b
    }

    #[test]
    fn a_position_near_the_camera_is_found() {
        let p = Vec3 {
            x: 1200.5,
            y: -340.0,
            z: 31.0,
        };
        let cam = Vec3 {
            x: 1203.0,
            y: -343.0,
            z: 33.0,
        };
        assert_eq!(candidates(&entity(0x90, p), cam), [0x90]);
        let far = Vec3 {
            x: 0.0,
            y: 0.0,
            z: 500.0,
        };
        assert!(candidates(&entity(0x90, p), far).is_empty());
    }

    #[test]
    fn nan_and_zero_are_not_positions() {
        let mut b = entity(
            0x40,
            Vec3 {
                x: f32::NAN,
                y: 1.0,
                z: 1.0,
            },
        );
        b.extend_from_slice(&[0; 16]);
        assert!(candidates(&b, Vec3::default()).is_empty());
    }

    #[test]
    fn it_settles_on_a_steady_offset_once_the_camera_moved() {
        let mut c = Calibrator::default();
        let mut settled = None;
        for i in 0..Calibrator::STEADY + 5 {
            let p = Vec3 {
                x: 100.0 + i as f32 * 0.2,
                y: 50.0,
                z: 10.0,
            };
            let cam = Vec3 {
                x: p.x - 4.0,
                y: p.y,
                z: p.z + 1.5,
            };
            // A copy of the position at +0x150 too, flickering out every 7th tick.
            let mut b = entity(0x1a0, p);
            if i % 7 != 0 {
                b.copy_within(0x1a0..0x1ac, 0x150);
            }
            settled = c.feed(&b, cam);
            if i + 1 < Calibrator::STEADY {
                assert_eq!(settled, None);
            }
        }
        assert_eq!(settled, Some(0x1a0));
    }

    #[test]
    fn the_rage_offset_wins_a_tie() {
        let mut c = Calibrator::default();
        for i in 0..Calibrator::STEADY {
            let p = Vec3 {
                x: 40.0 + i as f32,
                y: 2.0,
                z: 3.0,
            };
            let mut b = entity(0x90, p);
            b.copy_within(0x90..0x9c, 0x40);
            c.feed(&b, p);
        }
        assert_eq!(c.settled(), Some(PREFERRED));
    }

    #[test]
    fn a_still_camera_settles_nothing() {
        let mut c = Calibrator::default();
        let p = Vec3 {
            x: 512.25,
            y: -1033.5,
            z: 28.75,
        };
        for _ in 0..100 {
            assert_eq!(c.feed(&entity(0x90, p), p), None);
        }
        assert_eq!(c.steady(), [0x90]);
    }
}
