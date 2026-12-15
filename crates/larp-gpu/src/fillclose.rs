//! Fills of constant views done at the list's close, on the thread that
//! records it, instead of by the submitting thread at submission.
//! A fill the close does not take stays a step of the submission.
//!
//! A table's constant view, and a root one not on 256 bytes, read their
//! bytes from the list's scratch memory, filled from title memory (`draw.rs`
//! `table_constants`, `root_view`). A fill whose source lies in the
//! transient pool, the one reservation labelled GPU execute-read
//! (`crate::regions::in_execute_read`), is done when the
//! title closes the list (`HostList::close`, at the title's Close or at a
//! cut): the GPU never writes that memory, so no title copy, shader or
//! flight changes it and no step of a submission orders against it; its
//! pages are reused only once the GPU passed the submission that released
//! them; the title's upload functions write a range before they bind it;
//! and what the title hands its callers to write is written by the
//! recording context before it closes the list (the premise; the check
//! below counts it).
//!
//! A root view has no size: its fill takes up to 64 KiB, past the constants
//! into what other contexts may still be recording. No shader of the list
//! reads that tail, so what the close finds there does not matter; the check
//! counts root views that differ apart, since it cannot tell the tail.
//!
//! Not taken: blocks the list handed out to the title
//! (`StepFrom::FillUpload`). Their memory is the layer's, not the transient
//! pool's, and the title may write it as long as it owns it, until it
//! submits the list: nothing says it is done at the close.

#[cfg(feature = "diagnostics")]
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};

use crate::host::StepFrom;

/// Since the last report: fills done at a close and their bytes, their
/// microseconds summed over threads, the closes that did any; fills left
/// to the submission with the source outside the transient pool, and the
/// bytes of those left; fills held for a
/// close that the submission did (no close came); the check's fills
/// compared, different and their bytes that differ (of tables' views), and
/// the root views' that differ.
#[cfg(feature = "diagnostics")]
static COUNTS: [AtomicU64; 12] = [const { AtomicU64::new(0) }; 12];

#[cfg(feature = "diagnostics")]
mod at {
    pub(super) const DONE: usize = 0;
    pub(super) const DONE_BYTES: usize = 1;
    pub(super) const DONE_US: usize = 2;
    pub(super) const CLOSES: usize = 3;
    pub(super) const LEFT_ELSEWHERE: usize = 4;
    pub(super) const LEFT: usize = 5;
    pub(super) const LEFT_BYTES: usize = 6;
    pub(super) const UNCLOSED: usize = 7;
    pub(super) const COMPARED: usize = 8;
    pub(super) const DIFFERENT: usize = 9;
    pub(super) const DIFFERENT_BYTES: usize = 10;
    pub(super) const DIFFERENT_ROOTS: usize = 11;
}

#[cfg(feature = "diagnostics")]
fn add(i: usize, n: u64) {
    COUNTS[i].fetch_add(n, Relaxed);
}

/// A list's fills held for its close: (destination in its scratch memory,
/// source in title memory, bytes); with the check, the bytes each copied
/// and where they are kept.
#[derive(Default)]
pub(crate) struct AtClose {
    fills: Vec<(usize, usize, usize)>,
    /// What made each of `fills`, and the known size of its constants (0 when
    /// none was given, e.g. an unsized root view).
    #[cfg(feature = "diagnostics")]
    from: Vec<(StepFrom, usize)>,
    #[cfg(feature = "diagnostics")]
    kept: Vec<u8>,
    #[cfg(feature = "diagnostics")]
    copied: Vec<Copied>,
}

/// A fill done, for the check.
#[cfg(feature = "diagnostics")]
struct Copied {
    src: usize,
    len: usize,
    /// Known byte size of the constants (`0`: unknown).
    known: usize,
    /// Where its bytes are in [`AtClose`]'s `kept`.
    offset: usize,
    from: StepFrom,
}

impl AtClose {
    /// Whether a fill of `len` bytes from `src` (made by `from`, with the
    /// engine's known constant size `known`, or `0` when unknown for unsized
    /// root views) is held for the close, then held; else it stays a step of
    /// the submission.
    pub(crate) fn hold_sized(&mut self, dst: usize, src: usize, len: usize, known: usize, from: StepFrom) -> bool {
        self.hold_if(dst, src, len, known, from, crate::regions::in_execute_read)
    }

    /// [`AtClose::hold_sized`], with `in_execute_read(source, bytes)` whether the
    /// GPU never writes the source.
    fn hold_if(
        &mut self,
        dst: usize,
        src: usize,
        len: usize,
        known: usize,
        from: StepFrom,
        in_execute_read: impl FnOnce(usize, usize) -> bool,
    ) -> bool {
        #[cfg(not(feature = "diagnostics"))]
        let _ = known;
        match from {
            StepFrom::FillTable | StepFrom::FillRoot => {}
            StepFrom::FillUpload | StepFrom::FillFootprint | StepFrom::CopyRegion | StepFrom::CopyResource => return false,
        }
        if !in_execute_read(src, len) {
            #[cfg(feature = "diagnostics")]
            {
                add(at::LEFT_ELSEWHERE, 1);
                add(at::LEFT, 1);
                add(at::LEFT_BYTES, len as u64);
            }
            return false;
        }
        self.fills.push((dst, src, len));
        #[cfg(feature = "diagnostics")]
        self.from.push((from, known));
        true
    }

    /// The held fills, done now on this thread: at the list's close, or
    /// (`closed` false) by the submission for a list that came to it
    /// without one.
    pub(crate) fn run(&mut self, closed: bool) {
        if self.fills.is_empty() {
            return;
        }
        let _zone = larp_tracy::zone!("list: fills of table constant views at the close");
        #[cfg(feature = "diagnostics")]
        {
            let started = std::time::Instant::now();
            for (&(dst, src, len), &(from, known)) in self.fills.iter().zip(&self.from) {
                // Its source in place where views the runtime mapped show it
                // (`crate::safecopy::read`), as the step at submission reads it.
                let read = crate::safecopy::step();
                // With the check, the bytes are kept for [`Self::check`].
                let offset = self.kept.len();
                self.kept.resize(offset + len, 0);
                crate::host::copy_mapped(self.kept[offset..].as_mut_ptr(), src as *const u8, len, false);
                // SAFETY: `dst` is `len` bytes of the list's scratch memory,
                // which it holds until its reset; `kept` is ours.
                unsafe { std::ptr::copy_nonoverlapping(self.kept[offset..].as_ptr(), dst as *mut u8, len) };
                self.copied.push(Copied { src, len, known, offset, from });
                crate::safecopy::count_step(from, read.how(), len);
                drop(read);
                add(if closed { at::DONE_BYTES } else { at::LEFT_BYTES }, len as u64);
            }
            let n = self.fills.len() as u64;
            if closed {
                add(at::DONE, n);
                add(at::CLOSES, 1);
                add(at::DONE_US, started.elapsed().as_micros() as u64);
            } else {
                add(at::UNCLOSED, n);
                add(at::LEFT, n);
            }
        }
        #[cfg(not(feature = "diagnostics"))]
        {
            let _ = closed;
            // Batch the global lock checks (OWNED, COMMITTED, SPANS, VIEWS) once
            // across the bounding source span instead of acquiring 5 global locks
            // per 256 B–4 KB fill across all recording threads.
            let mut failed: Vec<usize> = Vec::new();
            let batched = if let Some((min_src, span)) = source_bounds(&self.fills) {
                if !crate::regions::touches_taken(min_src, span) {
                    if crate::regions::in_committed_heap(min_src, span) {
                        for (i, &(dst, src, len)) in self.fills.iter().enumerate() {
                            if len > 0 && !crate::safecopy::copy_known(src as *const u8, dst as *mut u8, len) {
                                failed.push(i);
                            }
                        }
                        true
                    } else if let Some(_held) = crate::watch::title_memory_reading_now(min_src, span) {
                        if crate::titleviews::shown(min_src, span) {
                            for (i, &(dst, src, len)) in self.fills.iter().enumerate() {
                                if len > 0 && !crate::safecopy::copy_known(src as *const u8, dst as *mut u8, len) {
                                    failed.push(i);
                                }
                            }
                            true
                        } else {
                            false
                        }
                    } else {
                        false
                    }
                } else {
                    false
                }
            } else {
                true
            };
            // `_held` (title_memory_reading_now) is dropped above before any
            // `copy_mapped` fallback, preserving watch.rs's non-reentrant rule.
            if !batched {
                for &(dst, src, len) in &self.fills {
                    crate::host::copy_mapped(dst as *mut u8, src as *const u8, len, false);
                }
            } else if !failed.is_empty() {
                for i in failed {
                    let (dst, src, len) = self.fills[i];
                    crate::host::copy_mapped(dst as *mut u8, src as *const u8, len, false);
                }
            }
        }
        self.fills.clear();
        #[cfg(feature = "diagnostics")]
        self.from.clear();
    }

    /// Diagnostics builds, at the list's submission: each fill's bytes, kept
    /// at the close, against its source now, which the fill at submission
    /// would copy.
    #[cfg(feature = "diagnostics")]
    pub(crate) fn check(&mut self) {
        if self.copied.is_empty() {
            return;
        }
        static SAID: AtomicU64 = AtomicU64::new(0);
        let mut now: Vec<u8> = Vec::new();
        for &Copied { src, len, known, offset, from } in &self.copied {
            now.clear();
            now.resize(len, 0);
            // Read as the fill at submission reads it.
            let read = crate::safecopy::step();
            crate::host::copy_mapped(now.as_mut_ptr(), src as *const u8, len, false);
            drop(read);
            add(at::COMPARED, 1);
            let then = &self.kept[offset..offset + len];
            if then != now.as_slice() {
                let checked = if from == StepFrom::FillRoot { known.min(len) } else { len };
                if checked == 0 || then[..checked] == now[..checked] {
                    // Only past a sized root view's constants, or an unsized root view.
                    add(at::DIFFERENT_ROOTS, 1);
                    continue;
                }
                let differ = then[..checked].iter().zip(&now[..checked]).filter(|(a, b)| a != b).count();
                let first = then[..checked].iter().zip(&now[..checked]).position(|(a, b)| a != b).unwrap_or(0);
                add(at::DIFFERENT, 1);
                add(at::DIFFERENT_BYTES, differ as u64);
                if SAID.fetch_add(1, Relaxed) < 16 {
                    tracing::warn!(
                        "fills of constant views ({from:?}): one filled at its list's close differs from its source at \
                         submission: {src:#x}+{checked:#x} (of {len:#x}), {differ} bytes, the first at +{first:#x} ({}) (the first 16)",
                        crate::regions::describe(crate::regions::base_of(src))
                    );
                }
            }
        }
        self.kept.clear();
        self.copied.clear();
    }

    /// Whether no fill is held.
    pub(crate) fn is_empty(&self) -> bool {
        self.fills.is_empty()
    }

    /// At the list's reset.
    pub(crate) fn reuse(&mut self) {
        use crate::host::Reuse;
        self.fills.reuse();
        #[cfg(feature = "diagnostics")]
        {
            self.from.reuse();
            self.kept.reuse();
            self.copied.reuse();
        }
    }
}

/// Diagnostics: the report's line, per frame.
#[cfg(feature = "diagnostics")]
pub(crate) fn line(frames: f64) {
    let c: Vec<f64> = COUNTS.iter().map(|c| c.swap(0, Relaxed) as f64).collect();
    let f = |i: usize| c[i] / frames;
    if f(at::DONE) + f(at::LEFT) == 0.0 {
        return;
    }
    let check = format!(
        "; check: {:.0} compared with their source at submission, {:.1} of constant views different ({:.0} bytes), \
         {:.1} of root tails or unsized roots",
        f(at::COMPARED),
        f(at::DIFFERENT),
        f(at::DIFFERENT_BYTES),
        f(at::DIFFERENT_ROOTS)
    );
    tracing::debug!(
        "  fills of constant views per frame: {:.0} done at their list's close ({:.2} MB, {:.2} ms summed over the \
         recording threads, at {:.0} closes); {:.0} left to the submission ({:.2} MB): {:.0} with the source \
         outside the transient pool, {:.0} held for a close that did not come{check}",
        f(at::DONE),
        f(at::DONE_BYTES) / 1e6,
        f(at::DONE_US) / 1e3,
        f(at::CLOSES),
        f(at::LEFT),
        f(at::LEFT_BYTES) / 1e6,
        f(at::LEFT_ELSEWHERE),
        f(at::UNCLOSED),
    );
}

/// The span of title memory the sources of `fills` (`(dst, src, len)`)
/// lie in: its start and length, from the first byte of the lowest to the
/// end of the highest, empty fills left out. None when every fill is
/// empty. The batched checks at the close look at it once for all the
/// fills: a span that touches what they refuse (gaps included) sends every
/// fill the per-fill way, as before.
#[cfg_attr(feature = "diagnostics", allow(dead_code))]
fn source_bounds(fills: &[(usize, usize, usize)]) -> Option<(usize, usize)> {
    let mut min_src = usize::MAX;
    let mut max_end = 0usize;
    for &(_, src, len) in fills {
        if len > 0 {
            min_src = min_src.min(src);
            max_end = max_end.max(src.saturating_add(len));
        }
    }
    (max_end > min_src).then(|| (min_src, max_end - min_src))
}

#[cfg(test)]
mod at_close_tests {
    use super::{AtClose, StepFrom};

    #[test]
    fn the_close_takes_constant_views_in_execute_read_memory_and_nothing_else() {
        for (from, taken) in [
            (StepFrom::FillTable, true),
            (StepFrom::FillRoot, true),
            // The title may write a block it was handed until it submits.
            (StepFrom::FillUpload, false),
            (StepFrom::FillFootprint, false),
            (StepFrom::CopyRegion, false),
            (StepFrom::CopyResource, false),
        ] {
            let mut fills = AtClose::default();
            assert_eq!(fills.hold_if(0x10, 0x2000, 64, 64, from, |_, _| true), taken, "{from:?}");
            assert_eq!(fills.is_empty(), !taken, "{from:?}");
            // Memory the GPU may write stays a step of the submission.
            let mut fills = AtClose::default();
            assert!(!fills.hold_if(0x10, 0x2000, 64, 64, from, |_, _| false), "{from:?}");
            assert!(fills.is_empty(), "{from:?}");
        }
        // The whole range read is asked for, not the view's start.
        let mut fills = AtClose::default();
        fills.hold_if(0x10, 0x2000, 1 << 16, 256, StepFrom::FillRoot, |at, len| {
            assert_eq!((at, len), (0x2000, 1 << 16));
            true
        });
    }

    #[test]
    fn a_held_root_view_gets_the_bytes_at_the_close_once() {
        let (mut table, mut root) = (vec![0x11u8; 256], vec![0x22u8; 4096]);
        let (mut to_table, mut to_root) = (vec![0u8; 256], vec![0u8; 4096]);
        let mut fills = AtClose::default();
        assert!(fills.hold_if(to_table.as_mut_ptr() as usize, table.as_ptr() as usize, 256, 256, StepFrom::FillTable, |_, _| true));
        assert!(fills.hold_if(to_root.as_mut_ptr() as usize, root.as_ptr() as usize, 4096, 256, StepFrom::FillRoot, |_, _| true));
        // Written behind the bind and ahead of the close: the close sees it.
        root[16..32].fill(0x33);
        fills.run(true);
        assert!(fills.is_empty());
        assert_eq!(to_table, table);
        assert_eq!(to_root, root);
        // The submission's call finds nothing left to do.
        table.fill(0x44);
        root.fill(0x44);
        fills.run(false);
        assert_eq!(to_table, [0x11; 256]);
        assert_eq!((to_root[0], to_root[16], to_root[32]), (0x22, 0x33, 0x22));
    }
}

#[cfg(test)]
mod source_bounds_tests {
    use super::source_bounds;

    #[test]
    fn the_span_runs_from_the_lowest_source_to_the_highest_end() {
        assert_eq!(source_bounds(&[]), None);
        assert_eq!(source_bounds(&[(1, 0x5000, 0), (2, 0x9000, 0)]), None);
        assert_eq!(source_bounds(&[(1, 0x5000, 0x100)]), Some((0x5000, 0x100)));
        // Out of order, with a gap and an empty fill outside the others.
        assert_eq!(
            source_bounds(&[(1, 0x8000, 0x40), (2, 0x5000, 0x100), (3, 0x1000, 0), (4, 0x6000, 0x1000)]),
            Some((0x5000, 0x3040))
        );
        // A source at the top of memory does not wrap.
        assert_eq!(source_bounds(&[(1, usize::MAX - 4, 16)]), Some((usize::MAX - 4, 4)));
    }
}
