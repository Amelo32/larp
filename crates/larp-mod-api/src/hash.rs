//! The title's name hashes.
//!
//! - [`joaat`]: Jenkins one-at-a-time on the lowercase name, the 32-bit
//!   hash of most names (weapons, events, UI states).
//! - [`model_key`]: a model's 64-bit key, the low 64 bits of MurmurHash3
//!   x64_128 (seed 0) of the lowercase model name. Spawning takes these; a
//!   32-bit hash is not a model (ViceHook `docs/SPAWNING.md`, MIT, after
//!   ScriptHook VI's notes).

/// Jenkins one-at-a-time of the lowercase `name`.
pub const fn joaat(name: &str) -> u32 {
    let b = name.as_bytes();
    let mut h: u32 = 0;
    let mut i = 0;
    while i < b.len() {
        h = h.wrapping_add(b[i].to_ascii_lowercase() as u32);
        h = h.wrapping_add(h << 10);
        h ^= h >> 6;
        i += 1;
    }
    h = h.wrapping_add(h << 3);
    h ^= h >> 11;
    h.wrapping_add(h << 15)
}

const fn fmix64(mut k: u64) -> u64 {
    k ^= k >> 33;
    k = k.wrapping_mul(0xff51_afd7_ed55_8ccd);
    k ^= k >> 33;
    k = k.wrapping_mul(0xc4ce_b9fe_1a85_ec53);
    k ^ (k >> 33)
}

/// MurmurHash3 x64_128 of `data` with `seed`: (h1, h2).
pub fn murmur3_x64_128(data: &[u8], seed: u64) -> (u64, u64) {
    const C1: u64 = 0x87c3_7b91_1142_53d5;
    const C2: u64 = 0x4cf5_ad43_2745_937f;
    let (mut h1, mut h2) = (seed, seed);
    let blocks = data.len() / 16;
    for i in 0..blocks {
        let k = |o: usize| u64::from_le_bytes(data[i * 16 + o..i * 16 + o + 8].try_into().unwrap());
        let (mut k1, mut k2) = (k(0), k(8));
        k1 = k1.wrapping_mul(C1).rotate_left(31).wrapping_mul(C2);
        h1 ^= k1;
        h1 = h1
            .rotate_left(27)
            .wrapping_add(h2)
            .wrapping_mul(5)
            .wrapping_add(0x52dc_e729);
        k2 = k2.wrapping_mul(C2).rotate_left(33).wrapping_mul(C1);
        h2 ^= k2;
        h2 = h2
            .rotate_left(31)
            .wrapping_add(h1)
            .wrapping_mul(5)
            .wrapping_add(0x3849_5ab5);
    }
    let tail = &data[blocks * 16..];
    let (mut k1, mut k2) = (0u64, 0u64);
    for (i, &b) in tail.iter().enumerate() {
        if i < 8 {
            k1 |= u64::from(b) << (8 * i);
        } else {
            k2 |= u64::from(b) << (8 * (i - 8));
        }
    }
    if tail.len() > 8 {
        k2 = k2.wrapping_mul(C2).rotate_left(33).wrapping_mul(C1);
        h2 ^= k2;
    }
    if !tail.is_empty() {
        k1 = k1.wrapping_mul(C1).rotate_left(31).wrapping_mul(C2);
        h1 ^= k1;
    }
    let len = data.len() as u64;
    h1 ^= len;
    h2 ^= len;
    h1 = h1.wrapping_add(h2);
    h2 = h2.wrapping_add(h1);
    h1 = fmix64(h1);
    h2 = fmix64(h2);
    h1 = h1.wrapping_add(h2);
    h2 = h2.wrapping_add(h1);
    (h1, h2)
}

/// A model's 64-bit key from its name.
pub fn model_key(name: &str) -> u64 {
    murmur3_x64_128(name.to_ascii_lowercase().as_bytes(), 0).0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn model_keys_match_the_games() {
        // Keys seen in the game (ViceHook docs/SPAWNING.md).
        assert_eq!(model_key("player_story000_00"), 0x6B13_B6B4_3F95_9856);
        assert_eq!(model_key("prop_am_gurney_01a"), 0x69A9_0EE1_8852_48A2);
        assert_eq!(
            model_key("PROP_AM_GURNEY_01A"),
            model_key("prop_am_gurney_01a")
        );
        // Vehicle keys from ViceHook's spawn list (tools/spawnlist.py).
        assert_eq!(model_key("ambulance"), 0x3B06_70BE_A710_2573);
        assert_eq!(model_key("cruiser"), 0xC90B_5928_E300_DA7F);
    }

    #[test]
    fn murmur_matches_the_reference_vectors() {
        assert_eq!(murmur3_x64_128(b"", 0), (0, 0));
        // The reference implementation's output for "hello", seed 0.
        assert_eq!(murmur3_x64_128(b"hello", 0).0, 0xcbd8_a7b3_41bd_9b02);
    }

    #[test]
    fn joaat_matches_known_hashes() {
        // larp's own uses (crates/larp-hle namehash) and the title's unarmed weapon.
        assert_eq!(joaat("weapon_unarmed"), 0xa271_9263);
        assert_eq!(joaat("Default"), 0xe4df_46d5);
    }
}
