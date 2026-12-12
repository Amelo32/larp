//! The title's script natives, found without an address table, and the
//! choice of the game script thread mods run in.
//!
//! Method from ViceHook (`src/core.cpp`, MIT, Ethan Aldrich): every native
//! handler opens with `cmp dword [rcx+10h], 0` (the context's argument
//! count) and a `js` to a cold block that, for a negative count, writes the
//! handler's own 64-bit id with `mov r64, imm64`. Reading that id back from
//! each function the exception directory lists binds the natives by id
//! (6,820 of the 6,829 handlers of 1.0.2.1).

use std::collections::HashMap;

/// A native handler: its 64-bit id and the function's bounds (RVAs).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Handler {
    pub begin: u32,
    pub end: u32,
}

/// Finds the handlers among `functions` (the exception directory's
/// `(begin, end)` RVAs) in `text`, the bytes of the code section that starts
/// at RVA `text_rva`. An id found twice is left out: never bound to the
/// wrong handler.
pub fn scan(
    text: &[u8],
    text_rva: u32,
    functions: impl Iterator<Item = (u32, u32)>,
) -> HashMap<u64, Handler> {
    let t1 = text_rva as usize + text.len();
    let at = |rva: usize| {
        rva.checked_sub(text_rva as usize)
            .filter(|o| *o < text.len())
    };
    let mut found: HashMap<u64, Handler> = HashMap::new();
    let mut twice: Vec<u64> = Vec::new();
    for (begin, end) in functions {
        let (b, e) = (begin as usize, end as usize);
        if b < text_rva as usize || e > t1 || e < b + 0x10 {
            continue;
        }
        let Some(f) = at(b) else { continue };
        let len = (e - b).min(0x50);
        let code = &text[f..f + len.min(text.len() - f)];
        let Some(o) = code.windows(4).position(|w| w == [0x83, 0x79, 0x10, 0x00]) else {
            continue;
        };
        // The `js` (short or near) within the next bytes.
        let mut target = None;
        let mut k = o + 4;
        while k < (o + 16).min(code.len()) {
            if code[k] == 0x78 && k + 1 < code.len() {
                target = Some((b + k + 2).wrapping_add_signed(code[k + 1] as i8 as isize));
                break;
            }
            if code[k] == 0x0f && k + 5 < code.len() && code[k + 1] == 0x88 {
                let d = i32::from_le_bytes(code[k + 2..k + 6].try_into().unwrap());
                target = Some((b + k + 6).wrapping_add_signed(d as isize));
                break;
            }
            k += 1;
        }
        let Some(cold) = target.and_then(at) else {
            continue;
        };
        if cold + 24 > text.len() {
            continue;
        }
        let blk = &text[cold..cold + 24];
        let Some(m) =
            (0..14).find(|&k| matches!(blk[k], 0x48 | 0x49) && (0xb8..=0xbf).contains(&blk[k + 1]))
        else {
            continue;
        };
        let id = u64::from_le_bytes(blk[m + 2..m + 10].try_into().unwrap());
        if twice.contains(&id) {
            continue;
        }
        if found.insert(id, Handler { begin, end }).is_some() {
            found.remove(&id);
            twice.push(id);
        }
    }
    found
}

/// The ids of natives the host itself uses.
pub mod ids {
    /// `PLAYER_PED_ID`: called by nearly every game script every frame; its
    /// handler is where mods' frame runs.
    pub const PLAYER_PED_ID: u64 = 0x6471_F11F_F69D_8A77;
    pub const GET_FRAME_COUNT: u64 = 0x030E_FF3E_8820_56A7;
    pub const GET_ID_OF_THIS_THREAD: u64 = 0x9410_969F_AAAD_A3CB;
    pub const GET_ENTITY_COORDS: u64 = 0x6C66_0BB2_5792_A0F9;
    pub const VI_CREATE_PED_ASYNC: u64 = 0x84FA_C91E_D5FE_7B56;
    pub const VI_CREATE_VEHICLE_ASYNC: u64 = 0xE964_9529_58DE_F7B3;
    pub const VI_CREATE_OBJECT_ASYNC: u64 = 0xB5D9_3148_0F97_5EE7;
    pub const VI_GIVE_ITEM_TO_PED_ASYNC: u64 = 0xF6B9_0B9A_3B4F_8493;
}

/// Which game script thread mods run in. Many entity flags (invisible,
/// invincible, ignored by police) are keyed by the calling script thread, so
/// mods always run inside the same one: the thread that called
/// `PLAYER_PED_ID` on most frames over [`Election::FRAMES`] frames; another
/// is elected once it is not seen for [`Election::LOST`] frames.
#[derive(Debug, Default)]
pub struct Election {
    chosen: Option<i64>,
    chosen_seen: i64,
    started: Option<i64>,
    /// (thread, frames seen, last frame seen)
    seen: Vec<(i64, i64, i64)>,
    last_frame: Option<i64>,
}

/// What [`Election::offer`] decided.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Verdict {
    /// Run mods now (first call of a new frame in the chosen thread).
    Run,
    Skip,
    /// A thread was just chosen (and this call runs mods).
    Chosen(i64),
    /// The chosen thread was lost; electing again.
    Lost(i64),
}

impl Election {
    pub const FRAMES: i64 = 60;
    pub const LOST: i64 = 90;

    pub const fn new() -> Self {
        Election {
            chosen: None,
            chosen_seen: 0,
            started: None,
            seen: Vec::new(),
            last_frame: None,
        }
    }

    pub fn chosen(&self) -> Option<i64> {
        self.chosen
    }

    /// A call of `PLAYER_PED_ID` in script thread `thread` during `frame`.
    pub fn offer(&mut self, frame: i64, thread: i64) -> Verdict {
        if thread <= 0 || self.last_frame == Some(frame) {
            return Verdict::Skip;
        }
        if let Some(c) = self.chosen {
            if thread == c {
                self.chosen_seen = frame;
                self.last_frame = Some(frame);
                return Verdict::Run;
            }
            if frame - self.chosen_seen < Self::LOST {
                return Verdict::Skip;
            }
            self.chosen = None;
            self.started = None;
            return Verdict::Lost(c);
        }
        let started = *self.started.get_or_insert_with(|| {
            self.seen.clear();
            frame
        });
        match self.seen.iter_mut().find(|s| s.0 == thread) {
            None => self.seen.push((thread, 1, frame)),
            Some(s) if s.2 != frame => {
                s.1 += 1;
                s.2 = frame;
            }
            Some(_) => {}
        }
        if frame - started < Self::FRAMES {
            return Verdict::Skip;
        }
        let best = self
            .seen
            .iter()
            .max_by(|x, y| x.1.cmp(&y.1).then(y.0.cmp(&x.0)))
            .map(|s| s.0);
        let Some(best) = best else {
            return Verdict::Skip;
        };
        self.chosen = Some(best);
        self.chosen_seen = frame;
        if best == thread {
            self.last_frame = Some(frame);
            Verdict::Chosen(best)
        } else {
            Verdict::Skip
        }
    }
}

/// Natives that fault [`Faults::CUTOFF`] calls in a row are not called
/// again: each fault is caught, but the game is left mid-call (ViceHook
/// issue 9: hundreds of them made the game assert).
#[derive(Debug, Default)]
pub struct Faults {
    runs: HashMap<u64, u32>,
}

impl Faults {
    pub const CUTOFF: u32 = 3;

    pub fn allowed(&self, id: u64) -> bool {
        self.runs.get(&id).is_none_or(|&n| n < Self::CUTOFF)
    }

    /// Records a call's outcome; true when this fault reached the cutoff.
    pub fn record(&mut self, id: u64, faulted: bool) -> bool {
        let run = self.runs.entry(id).or_insert(0);
        *run = if faulted { *run + 1 } else { 0 };
        faulted && *run == Self::CUTOFF
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A handler at `at` in a fake `.text` (RVA 0x1000) whose cold block at
    /// `cold` writes `id`; `near` picks the `js rel32` form.
    fn handler(text: &mut [u8], at: usize, cold: usize, id: u64, near: bool) {
        let mut code = vec![0x56, 0x48, 0x83, 0xec, 0x20, 0x83, 0x79, 0x10, 0x00];
        let after = at + code.len() + if near { 6 } else { 2 };
        if near {
            code.extend([0x0f, 0x88]);
            code.extend(((cold as i64 - after as i64) as i32).to_le_bytes());
        } else {
            code.extend([0x78, (cold as i64 - after as i64) as i8 as u8]);
        }
        text[at..at + code.len()].copy_from_slice(&code);
        let mut blk = vec![0x48, 0x89, 0xc8, 0x48, 0xb8];
        blk.extend(id.to_le_bytes());
        text[cold..cold + blk.len()].copy_from_slice(&blk);
    }

    #[test]
    fn handlers_are_bound_by_the_id_in_their_cold_block() {
        let mut text = vec![0xccu8; 0x1000];
        handler(&mut text, 0x100, 0x140, 0x6471_F11F_F69D_8A77, false);
        handler(&mut text, 0x200, 0x800, 0x030E_FF3E_8820_56A7, true);
        let funcs = [(0x1100, 0x1160), (0x1200, 0x1260), (0x1300, 0x1360)];
        let found = scan(&text, 0x1000, funcs.into_iter());
        assert_eq!(found.len(), 2);
        assert_eq!(
            found[&ids::PLAYER_PED_ID],
            Handler {
                begin: 0x1100,
                end: 0x1160
            }
        );
        assert_eq!(found[&ids::GET_FRAME_COUNT].begin, 0x1200);
    }

    #[test]
    fn an_id_found_twice_is_never_bound() {
        let mut text = vec![0xccu8; 0x1000];
        handler(&mut text, 0x100, 0x140, 7, false);
        handler(&mut text, 0x200, 0x240, 7, false);
        handler(&mut text, 0x300, 0x340, 7, false);
        let funcs = [(0x1100, 0x1160), (0x1200, 0x1260), (0x1300, 0x1360)];
        assert!(scan(&text, 0x1000, funcs.into_iter()).is_empty());
    }

    #[test]
    fn functions_outside_the_code_are_skipped() {
        let text = vec![0u8; 0x100];
        assert!(
            scan(
                &text,
                0x1000,
                [(0x10, 0x40), (0x1080, 0x2000), (0x1000, 0x1004)].into_iter()
            )
            .is_empty()
        );
    }

    #[test]
    fn the_busiest_thread_is_elected_and_runs_once_a_frame() {
        let mut e = Election::new();
        for frame in 0..=Election::FRAMES {
            // Thread 5 calls every frame, thread 9 every other frame.
            if frame % 2 == 0 {
                assert_ne!(e.offer(frame, 9), Verdict::Run);
            }
            e.offer(frame, 5);
        }
        assert_eq!(e.chosen(), Some(5));
        assert_eq!(e.offer(100, 5), Verdict::Run);
        assert_eq!(e.offer(100, 5), Verdict::Skip, "once a frame");
        assert_eq!(e.offer(101, 9), Verdict::Skip, "not the chosen thread");
    }

    #[test]
    fn a_lost_thread_is_replaced() {
        let mut e = Election::new();
        for frame in 0..=Election::FRAMES {
            e.offer(frame, 5);
        }
        assert_eq!(e.chosen(), Some(5));
        let later = Election::FRAMES + Election::LOST + 1;
        assert_eq!(e.offer(later, 9), Verdict::Lost(5));
        let mut chosen = None;
        for frame in later + 1..=later + 1 + Election::FRAMES {
            if let Verdict::Chosen(t) = e.offer(frame, 9) {
                chosen = Some(t);
            }
        }
        assert_eq!(chosen, Some(9));
    }

    #[test]
    fn a_native_that_keeps_faulting_is_cut_off() {
        let mut f = Faults::default();
        assert!(!f.record(1, true));
        assert!(!f.record(1, false), "a good call resets the run");
        assert!(!f.record(1, true));
        assert!(!f.record(1, true));
        assert!(f.allowed(1));
        assert!(f.record(1, true));
        assert!(!f.allowed(1));
        assert!(f.allowed(2));
    }
}
