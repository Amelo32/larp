//! A yield in place of the first `Sleep(1)`s of the title's DirectStorage poll (`+0xe8960`, its
//! `Sleep(1)` at `+0xe898d`; build 1.0.2.1 only), `LARP_DSTORAGE_FAST_WAIT` (on unless `0`,
//! `off`, `false` or `no`). Ported from the LarpCity fork's `title_waits.rs`; its render
//! handoff wait is left out, as larp-more-better keeps that poll on the title's sleep.
//!
//! A `Sleep(1)` costs a millisecond or more on Windows; the loop around it usually needs a few
//! microseconds. Only the call instruction is replaced, after its bytes are checked. A wait
//! that lasts past [`MOST_YIELDS`] yields or [`MOST_YIELDING`] sleeps as the title does, through
//! its own `Sleep` wrapper, so the layer's `Sleep` still counts it by place.

use std::cell::Cell;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

/// The title's `Sleep(u32)` wrapper.
const SLEEP_RVA: usize = 0x92_eca0;

/// `call +0x92eca0` in the DirectStorage poll loop.
const DSTORAGE_SLEEP_SITE: usize = 0xe_898d;
const DSTORAGE_SLEEP_BYTES: [u8; 5] = [0xe8, 0x0e, 0x63, 0x84, 0x00];

/// A call this long after the last starts a new wait.
const NEW_WAIT_GAP: Duration = Duration::from_millis(2);
/// Yields before a wait sleeps.
const MOST_YIELDS: u32 = 8;
/// Time a wait yields before it sleeps.
const MOST_YIELDING: Duration = Duration::from_micros(500);

/// The title image's base, set once before the title runs.
static BASE: AtomicUsize = AtomicUsize::new(0);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Action {
    Yield,
    Sleep,
}

/// One thread's wait at one loop.
#[derive(Clone, Copy, Debug, Default)]
struct Wait {
    began: Option<Instant>,
    last: Option<Instant>,
    yields: u32,
}

impl Wait {
    /// What a call at `now` does.
    fn decide(&mut self, now: Instant) -> Action {
        if self.last.is_none_or(|last| now.saturating_duration_since(last) >= NEW_WAIT_GAP) {
            self.began = Some(now);
            self.yields = 0;
        }
        self.last = Some(now);
        let waited = self.began.map_or(Duration::ZERO, |began| now.saturating_duration_since(began));
        if self.yields < MOST_YIELDS && waited < MOST_YIELDING {
            self.yields += 1;
            Action::Yield
        } else {
            Action::Sleep
        }
    }
}

thread_local! {
    static DSTORAGE: Cell<Wait> = const { Cell::new(Wait { began: None, last: None, yields: 0 }) };
}

fn title_sleep(ms: u32) {
    let at = BASE.load(Ordering::Relaxed) + SLEEP_RVA;
    // SAFETY: the title's `Sleep(u32)` wrapper, whose call bytes `install`
    // checked at both sites before aiming them here.
    let sleep: extern "system" fn(u32) = unsafe { std::mem::transmute(at) };
    sleep(ms);
}

fn wait(state: &'static std::thread::LocalKey<Cell<Wait>>, ms: u32) {
    let action = state.with(|cell| {
        let mut wait = cell.get();
        let action = wait.decide(Instant::now());
        cell.set(wait);
        action
    });
    match action {
        Action::Yield => std::thread::yield_now(),
        Action::Sleep => title_sleep(ms),
    }
}

extern "system" fn dstorage_sleep(ms: u32) {
    wait(&DSTORAGE, ms);
}

/// Aims the DirectStorage poll's `Sleep` call here, on the 1.0.2.1 image at `base` (`hash`).
/// A site whose bytes differ is left as it is, with a warning.
///
/// # Safety
/// `base` is the mapped title image `hash` names, and no title thread runs.
pub unsafe fn install(hash: &str, base: usize) {
    let off = std::env::var("LARP_DSTORAGE_FAST_WAIT")
        .is_ok_and(|v| matches!(v.trim().to_ascii_lowercase().as_str(), "0" | "off" | "false" | "no"));
    if off {
        return;
    }
    if larp_game::KNOWN_BUILDS.first().is_none_or(|b| b.blake3 != hash) {
        tracing::warn!("title fast waits: only for game build 1.0.2.1; left off");
        return;
    }
    BASE.store(base, Ordering::Relaxed);
    // SAFETY: the caller's image; `call_site` checks the 5 bytes first.
    match unsafe { larp_loader::call_site(base + DSTORAGE_SLEEP_SITE, &DSTORAGE_SLEEP_BYTES, dstorage_sleep as *const () as usize) } {
        Ok(()) => tracing::info!("title fast waits: LARP_DSTORAGE_FAST_WAIT at +{DSTORAGE_SLEEP_SITE:#x}"),
        Err(e) => tracing::warn!("title fast waits: LARP_DSTORAGE_FAST_WAIT not placed at +{DSTORAGE_SLEEP_SITE:#x}: {e}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_wait_yields_up_to_its_count_then_sleeps() {
        let t0 = Instant::now();
        let mut wait = Wait::default();
        for i in 0..MOST_YIELDS {
            assert_eq!(wait.decide(t0 + Duration::from_micros(u64::from(i) * 10)), Action::Yield);
        }
        assert_eq!(wait.decide(t0 + Duration::from_micros(u64::from(MOST_YIELDS) * 10)), Action::Sleep);
    }

    #[test]
    fn a_wait_sleeps_once_it_has_yielded_long_enough() {
        let t0 = Instant::now();
        let mut wait = Wait::default();
        assert_eq!(wait.decide(t0), Action::Yield);
        assert_eq!(wait.decide(t0 + MOST_YIELDING), Action::Sleep);
    }

    #[test]
    fn a_call_after_a_gap_starts_a_new_wait() {
        let t0 = Instant::now();
        let mut wait = Wait::default();
        for i in 0..=MOST_YIELDS {
            wait.decide(t0 + Duration::from_micros(u64::from(i)));
        }
        assert_eq!(wait.decide(t0 + Duration::from_micros(u64::from(MOST_YIELDS))), Action::Sleep);
        assert_eq!(wait.decide(t0 + Duration::from_millis(3)), Action::Yield);
    }

    /// Each site's bytes are `call rel32` to the title's `Sleep` wrapper.
    #[test]
    fn the_checked_bytes_call_the_title_sleep() {
        for (site, bytes) in [(DSTORAGE_SLEEP_SITE, DSTORAGE_SLEEP_BYTES)] {
            assert_eq!(bytes[0], 0xe8);
            let rel = i32::from_le_bytes([bytes[1], bytes[2], bytes[3], bytes[4]]);
            assert_eq!((site as i64 + 5 + i64::from(rel)) as usize, SLEEP_RVA);
        }
    }
}
