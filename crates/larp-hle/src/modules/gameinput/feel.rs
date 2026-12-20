//! The PS5 build's haptic feel in the Xbox build 1.0.2.1 (`LARP_DS_PS5_FEEL`,
//! default on; `0` keeps the Xbox build's): the haptics gain the PS5 mixes
//! `PadHaptics` at, the PS5's engine haptics settings per vehicle class, and
//! the PS5's pad-shake motor levels. Every site is compared with the bytes it
//! replaces first; the hooks act as on the PS5 only while a PlayStation pad
//! is open.

use std::sync::atomic::{AtomicUsize, Ordering};

const GAIN_NAME: usize = 0x5ad_0dd4;
const XBOX_GAIN: [u8; 5] = [0xba, 0x1b, 0x18, 0x13, 0xf6];
const PS5_GAIN: [u8; 5] = [0xba, 0x79, 0xf1, 0x2a, 0xe4];

const LOOKUP: usize = 0x83_ca10;
const LOOKUP_ENTRY: [u8; 7] = [0xff, 0xc9, 0x83, 0xf9, 0x04, 0x77, 0x1b];
const FIND: usize = 0x83_ca40;
const CLASSES: u32 = 0x17;
const XBOX_KEYS: [u32; 5] = [0x4e02_24c1, 0xe585_9c7d, 0x27f0_c939, 0x4e02_24c1, 0xfcd1_a8e2];
const PS5_KEYS: [u32; 5] = [0xb021_20b1, 0x95e6_2057, 0x9fee_c5bd, 0, 0x8097_c4c8];

const SHAKE: usize = 0x112_d920;
const SHAKE_ENTRY: [u8; 12] = [0x48, 0x83, 0xec, 0x38, 0xc5, 0xf2, 0x59, 0x05, 0x64, 0xa8, 0x71, 0x05];
const TRACKS: usize = 0x223_4860;
const TRACKS_ENTRY: [u8; 12] = [0x48, 0x83, 0xec, 0x38, 0xc5, 0xf2, 0x59, 0x05, 0x24, 0x39, 0x61, 0x04];
const SUBMIT: usize = 0x112_d9d0;
const SHAKE_MANAGER: usize = 0xab7_78d0;

static BASE: AtomicUsize = AtomicUsize::new(0);

pub(super) fn wanted(raw: Option<&str>) -> bool {
    !raw.map(str::trim).is_some_and(|v| {
        v == "0" || v.eq_ignore_ascii_case("off") || v.eq_ignore_ascii_case("false") || v.eq_ignore_ascii_case("no")
    })
}

fn vehicle_class(class: u32) -> Option<usize> {
    class
        .checked_sub(1)
        .filter(|&i| i <= 4 && CLASSES & (1 << i) != 0)
        .map(|i| i as usize)
}

fn engine_keys(index: usize, playstation: bool) -> impl Iterator<Item = u32> {
    let ps5 = playstation.then_some(PS5_KEYS[index]).filter(|&key| key != 0);
    ps5.into_iter().chain([XBOX_KEYS[index]])
}

fn ps5_shake(v: f32) -> (i32, i32) {
    let level = if v.is_nan() || v < 0.0 {
        1
    } else {
        v.min(1.0).mul_add(254.0, 1.0) as i32
    };
    (level, level)
}

fn xbox_shake(v: f32) -> (i32, i32) {
    let v = if v.is_nan() || v < 0.0 { 0.0 } else { v.min(1.0) };
    if v == 0.0 {
        return (0, 0);
    }
    let light = v.mul_add(249.0, 1.0) as i32;
    let heavy = v.mul_add(160.0, 40.0) as i32;
    if v < 0.2 {
        (0, light)
    } else if v > 0.9 {
        (heavy, 250)
    } else {
        (heavy, light)
    }
}

fn shake_levels(intensity: f32, playstation: bool) -> (i32, i32) {
    if playstation {
        ps5_shake(intensity)
    } else {
        xbox_shake(intensity)
    }
}

fn entry_jump(at: usize, entry_len: usize, to: usize) -> Option<Vec<u8>> {
    let rel = i32::try_from(to as i64 - (at + 5) as i64).ok()?;
    let mut code = vec![0xcc; entry_len.max(5)];
    code[0] = 0xe9;
    code[1..5].copy_from_slice(&rel.to_le_bytes());
    Some(code)
}

fn playstation_open() -> bool {
    super::playstation::connected()
}

extern "system" fn engine_lookup(class: u32) -> usize {
    let Some(index) = vehicle_class(class) else {
        return 0;
    };
    let base = BASE.load(Ordering::Acquire);
    let find: extern "system" fn(u32) -> usize = unsafe { std::mem::transmute(base + FIND) };
    let mut last = 0;
    for key in engine_keys(index, playstation_open()) {
        last = find(key);
        if last != 0 {
            break;
        }
    }
    last
}

fn submit(duration: i32, (heavy, light): (i32, i32), delay: i32) -> usize {
    let base = BASE.load(Ordering::Acquire);
    let submit: extern "system" fn(usize, i32, i32, i32, i32, i32) -> usize =
        unsafe { std::mem::transmute(base + SUBMIT) };
    submit(base + SHAKE_MANAGER, duration, heavy, duration, light, delay)
}

extern "system" fn shake(duration: i32, intensity: f32, delay: i32) -> usize {
    submit(duration, shake_levels(intensity, playstation_open()), delay)
}

extern "system" fn tracks(duration: i32, intensity: f32) -> usize {
    if playstation_open() {
        return 0;
    }
    submit(duration, xbox_shake(intensity), 0)
}

/// Which PS5 feel sites went in.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct Placed {
    pub(super) gain: bool,
    pub(super) engine: bool,
    pub(super) shake: bool,
}

/// Places the PS5 feel in the title image of `size` bytes at `base`.
///
/// # Safety
/// The image is mapped and none of its code runs yet.
#[cfg(windows)]
pub(super) unsafe fn install(base: usize, size: usize) -> Placed {
    let bytes = |at: usize, len: usize| {
        (at + len <= size).then(|| unsafe { std::slice::from_raw_parts((base + at) as *const u8, len) })
    };
    BASE.store(base, Ordering::Release);
    let mut placed = Placed::default();
    if bytes(GAIN_NAME, XBOX_GAIN.len()) == Some(&XBOX_GAIN[..]) {
        placed.gain = unsafe { super::haptics::write_image(base + GAIN_NAME, &PS5_GAIN) };
    }
    let hooks: [(usize, &[u8], usize); 3] = [
        (LOOKUP, &LOOKUP_ENTRY, engine_lookup as extern "system" fn(u32) -> usize as usize),
        (SHAKE, &SHAKE_ENTRY, shake as extern "system" fn(i32, f32, i32) -> usize as usize),
        (TRACKS, &TRACKS_ENTRY, tracks as extern "system" fn(i32, f32) -> usize as usize),
    ];
    let matches = |(at, entry, _): &(usize, &[u8], usize)| bytes(*at, entry.len()) == Some(*entry);
    let engine_ok = matches(&hooks[0]);
    let shake_ok = matches(&hooks[1]) && matches(&hooks[2]);
    if !engine_ok && !shake_ok {
        return placed;
    }
    let page = unsafe { super::haptics::alloc_near(base) } as usize;
    if page == 0 {
        return placed;
    }
    let place = |slot: usize, (at, entry, to): (usize, &[u8], usize)| {
        let relay = page + slot * 16;
        let jump = super::haptics::absolute_jump(to);
        unsafe { std::ptr::copy_nonoverlapping(jump.as_ptr(), relay as *mut u8, jump.len()) };
        entry_jump(base + at, entry.len(), relay)
            .is_some_and(|code| unsafe { super::haptics::write_image(base + at, &code) })
    };
    if engine_ok {
        placed.engine = place(0, hooks[0]);
    }
    if shake_ok {
        placed.shake = place(1, hooks[1]) && place(2, hooks[2]);
    }
    placed
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shake_levels_follow_each_build() {
        assert_eq!(xbox_shake(0.0), (0, 0));
        assert_eq!(xbox_shake(0.02), (0, 5));
        assert_eq!(xbox_shake(0.5), (120, 125));
        assert_eq!(xbox_shake(0.95), (192, 250));
        assert_eq!(xbox_shake(-1.0), (0, 0));
        assert_eq!(ps5_shake(0.02), (6, 6));
        assert_eq!(ps5_shake(0.5), (128, 128));
        assert_eq!(ps5_shake(2.0), (255, 255));
        assert_eq!(ps5_shake(0.0), (1, 1));
        assert_eq!(ps5_shake(f32::NAN), (1, 1));
        assert_eq!(shake_levels(0.5, true), (128, 128));
        assert_eq!(shake_levels(0.5, false), (120, 125));
    }

    #[test]
    fn engine_keys_prefer_the_ps5_settings_only_with_a_playstation_pad() {
        assert_eq!(vehicle_class(0), None);
        assert_eq!(vehicle_class(4), None);
        assert_eq!(vehicle_class(6), None);
        assert_eq!(vehicle_class(1), Some(0));
        assert_eq!(vehicle_class(5), Some(4));
        assert_eq!(engine_keys(0, true).collect::<Vec<_>>(), [0xb021_20b1, 0x4e02_24c1]);
        assert_eq!(engine_keys(0, false).collect::<Vec<_>>(), [0x4e02_24c1]);
        assert_eq!(engine_keys(3, true).collect::<Vec<_>>(), [0x4e02_24c1]);
    }

    #[test]
    fn an_entry_jump_covers_exactly_the_compared_bytes() {
        let code = entry_jump(0x1000, 7, 0x2000).unwrap();
        assert_eq!(code.len(), 7);
        assert_eq!(code[0], 0xe9);
        assert_eq!(i32::from_le_bytes(code[1..5].try_into().unwrap()), 0x2000 - 0x1005);
        assert_eq!(&code[5..], &[0xcc, 0xcc]);
        assert!(entry_jump(0x1000, 12, 0x1000 + (1usize << 33)).is_none());
    }

    #[test]
    fn the_feel_is_on_unless_turned_off() {
        assert!(wanted(None));
        assert!(wanted(Some("1")));
        assert!(!wanted(Some("0")));
        assert!(!wanted(Some(" off ")));
        assert!(!wanted(Some("FALSE")));
    }

    #[cfg(windows)]
    fn image_holding_the_lookup() -> Vec<u8> {
        vec![0x90u8; LOOKUP + 0x100]
    }

    #[cfg(windows)]
    #[test]
    fn install_places_nothing_in_an_image_with_other_code() {
        let mut image = image_holding_the_lookup();
        let placed = unsafe { install(image.as_mut_ptr() as usize, image.len()) };
        assert_eq!(placed, Placed::default());
        assert!(image.iter().all(|&b| b == 0x90));
    }

    #[cfg(windows)]
    #[test]
    fn install_hooks_the_engine_lookup_it_recognizes() {
        let mut image = image_holding_the_lookup();
        image[LOOKUP..LOOKUP + LOOKUP_ENTRY.len()].copy_from_slice(&LOOKUP_ENTRY);
        let base = image.as_mut_ptr() as usize;
        let placed = unsafe { install(base, image.len()) };
        assert_eq!(placed, Placed { engine: true, ..Placed::default() });
        assert_eq!(image[LOOKUP], 0xe9);
        assert_eq!(&image[LOOKUP + 5..LOOKUP + LOOKUP_ENTRY.len()], &[0xcc, 0xcc]);
        let rel = i32::from_le_bytes(image[LOOKUP + 1..LOOKUP + 5].try_into().unwrap());
        let relay = (base + LOOKUP + 5).wrapping_add_signed(rel as isize);
        let jump = unsafe { std::slice::from_raw_parts(relay as *const u8, 14) };
        assert_eq!(&jump[..6], &[0xff, 0x25, 0, 0, 0, 0]);
        assert_eq!(
            usize::from_le_bytes(jump[6..].try_into().unwrap()),
            engine_lookup as extern "system" fn(u32) -> usize as usize
        );
        assert!(image[..LOOKUP].iter().chain(&image[LOOKUP + LOOKUP_ENTRY.len()..]).all(|&b| b == 0x90));
    }
}
