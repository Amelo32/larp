//! An entity's world position, as the title packs it at `entity + 0x70`:
//! `f32 x remainder, f32 y remainder, f32 z, i16 cell x, i16 cell y`, the
//! world being `remainder + 32 * cell` (VIper `viper-layout`
//! `entity::POSITION`, GPL-3.0-or-later).

use crate::abi::Vec3;

/// Where an entity keeps its packed position.
pub const AT: usize = 0x70;
/// Metres per cell.
pub const CELL: f32 = 32.0;

/// The world position in the 16 packed bytes.
pub fn decode(b: &[u8; 16]) -> Option<Vec3> {
    let f = |o: usize| f32::from_le_bytes(b[o..o + 4].try_into().unwrap());
    let c = |o: usize| f32::from(i16::from_le_bytes(b[o..o + 2].try_into().unwrap()));
    let v = Vec3 {
        x: f(0) + CELL * c(12),
        y: f(4) + CELL * c(14),
        z: f(8),
    };
    [v.x, v.y, v.z]
        .iter()
        .all(|c| c.is_finite() && c.abs() < 1.0e6)
        .then_some(v)
}

/// The 16 packed bytes for a world position (for tests and writers).
pub fn encode(p: Vec3) -> [u8; 16] {
    let cx = (p.x / CELL).floor() as i16;
    let cy = (p.y / CELL).floor() as i16;
    let mut b = [0u8; 16];
    b[0..4].copy_from_slice(&(p.x - CELL * f32::from(cx)).to_le_bytes());
    b[4..8].copy_from_slice(&(p.y - CELL * f32::from(cy)).to_le_bytes());
    b[8..12].copy_from_slice(&p.z.to_le_bytes());
    b[12..14].copy_from_slice(&cx.to_le_bytes());
    b[14..16].copy_from_slice(&cy.to_le_bytes());
    b
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cells_and_remainders_make_the_world_position() {
        let mut b = [0u8; 16];
        b[0..4].copy_from_slice(&5.5f32.to_le_bytes());
        b[4..8].copy_from_slice(&(-3.25f32).to_le_bytes());
        b[8..12].copy_from_slice(&31.0f32.to_le_bytes());
        b[12..14].copy_from_slice(&(-40i16).to_le_bytes());
        b[14..16].copy_from_slice(&12i16.to_le_bytes());
        assert_eq!(
            decode(&b),
            Some(Vec3 {
                x: 5.5 - 1280.0,
                y: -3.25 + 384.0,
                z: 31.0
            })
        );
    }

    #[test]
    fn a_position_round_trips() {
        let p = Vec3 {
            x: -1234.5,
            y: 4321.25,
            z: 12.0,
        };
        let back = decode(&encode(p)).unwrap();
        assert!((back.x - p.x).abs() < 1e-3 && (back.y - p.y).abs() < 1e-3 && back.z == p.z);
    }

    #[test]
    fn garbage_is_no_position() {
        let mut b = [0u8; 16];
        b[0..4].copy_from_slice(&f32::NAN.to_le_bytes());
        assert_eq!(decode(&b), None);
    }
}
