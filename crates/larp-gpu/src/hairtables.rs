//! Hair colour uploads are read when the copy is recorded, not at submission
//! (grey hair flashes at 30 fps). Ported from VODKA v0.9.0 (skuza/vodka#4932,
//! larpcity/larp#3450; credit @sanleesam, @pedrovl97-netizen, @fromthemoonx,
//! @1tsethan).
//!
//! The title fills two small textures from a buffer every frame. Each character
//! names rows whose positions change as characters come and go. At 30 fps the
//! title can write the next frame's rows into that buffer before the list is
//! submitted, so a copy read at submission pairs this frame's row indices with
//! the next frame's colours, and a character's hair flashes grey.
//!
//! The hair resolve's first descriptor table names the two textures
//! ([`note_with`]); a later upload into either is read at recording
//! (`crate::list::copy_texture_region`). Lists recorded through the deferred
//! front end (`LARP_DEFER_LISTS`, off by default) still read at translation.

use std::sync::Mutex;
use std::sync::atomic::{
    AtomicU64, AtomicUsize,
    Ordering::{Acquire, Relaxed, Release},
};

use crate::descriptor::View;

/// The hair resolve's programs (`CS_ResolveToGBufferTiled_0` to `_7`).
const RESOLVE: [&str; 8] = [
    "1c8165626a581de4",
    "0ccc14877cbec21e",
    "a83a0864ccef9b67",
    "738350c1a01b713a",
    "d240837d597ce9d1",
    "f7fecc64e2b98ed5",
    "0c0380d9ec648626",
    "54bcc8478432ba15",
];
/// Where the resolve's first table (root slot 0) holds the two views, in bytes
/// (views 31 and 32, 32 bytes each).
pub(crate) const VIEWS_AT: [u64; 2] = [31 * 32, 32 * 32];

/// The two textures, as the last resolve named them (0: none yet).
///
/// `holds` stays lock-free on the recording path; `note_with` and `forget`
/// order through `lock` and `forgets`, so a view read just before the title
/// released its texture is never published after `forget` ran.
struct Tables {
    slots: [AtomicUsize; 2],
    forgets: AtomicU64,
    lock: Mutex<()>,
}

static TABLES: Tables = Tables::new();

impl Tables {
    const fn new() -> Tables {
        Tables {
            slots: [const { AtomicUsize::new(0) }; 2],
            forgets: AtomicU64::new(0),
            lock: Mutex::new(()),
        }
    }

    /// Reads the views outside the lock (no lock order with the descriptor
    /// registry) and publishes them only if no release came in between.
    fn note_with(&self, mut read_views: impl FnMut() -> [Option<View>; 2]) {
        for _ in 0..2 {
            let before = self.forgets.load(Acquire);
            let views = read_views();
            let _guard = self.lock.lock().unwrap_or_else(|e| e.into_inner());
            if self.forgets.load(Acquire) != before {
                continue;
            }
            for (table, view) in self.slots.iter().zip(views) {
                if let Some(View::Shader(resource, _)) = view {
                    table.store(resource, Release);
                }
            }
            return;
        }
    }

    fn holds(&self, resource: usize) -> bool {
        resource != 0 && self.slots.iter().any(|t| t.load(Relaxed) == resource)
    }

    /// The title released `resource`: a new object at its address is not a
    /// table until a resolve names it.
    fn forget(&self, resource: usize) {
        let _guard = self.lock.lock().unwrap_or_else(|e| e.into_inner());
        self.forgets.fetch_add(1, Release);
        for table in &self.slots {
            if table.load(Relaxed) == resource {
                table.store(0, Release);
            }
        }
    }
}

/// Whether the program `hash` is one of the hair resolve's.
pub(crate) fn resolves(hash: &str) -> bool {
    RESOLVE.contains(&hash)
}

/// The hair resolve runs with the views `read_views` reads at [`VIEWS_AT`].
pub(crate) fn note_with(read_views: impl FnMut() -> [Option<View>; 2]) {
    TABLES.note_with(read_views);
}

/// The title released the object `resource` (`crate::resource`).
pub(crate) fn forget(resource: usize) {
    if resource != 0 {
        TABLES.forget(resource);
    }
}

/// Only an upload into a known table texture is read at recording. A
/// destination given by a placed footprint is a buffer.
pub(crate) fn read_at_recording(footprint: bool, resource: usize) -> bool {
    let read = !footprint && TABLES.holds(resource);
    if read {
        static LOGGED: std::sync::Once = std::sync::Once::new();
        LOGGED.call_once(|| {
            tracing::info!("hair tables: colour uploads read at recording (VODKA #4932)")
        });
    }
    read
}

#[cfg(test)]
mod tests {
    use super::*;

    impl Tables {
        fn note(&self, views: [Option<View>; 2]) {
            self.note_with(|| views.clone());
        }
    }

    #[test]
    fn only_the_textures_the_last_resolve_named_are_tables() {
        let tables = Tables::new();
        assert!(!tables.holds(0) && !tables.holds(0x10));
        tables.note([
            Some(View::Shader(0x10, None)),
            Some(View::Shader(0x20, None)),
        ]);
        assert!(tables.holds(0x10) && tables.holds(0x20) && !tables.holds(0x30));
        // A missing view, or one of another kind, leaves the known one.
        tables.note([None, Some(View::Constant(0x30, 256))]);
        assert!(tables.holds(0x10) && tables.holds(0x20) && !tables.holds(0x30));
        // Made again by the title: the new one, no longer the old.
        tables.note([Some(View::Shader(0x40, None)), None]);
        assert!(tables.holds(0x40) && !tables.holds(0x10));
    }

    #[test]
    fn a_released_table_is_forgotten_and_only_it() {
        let tables = Tables::new();
        tables.note([
            Some(View::Shader(0x10, None)),
            Some(View::Shader(0x20, None)),
        ]);
        tables.forget(0x10);
        assert!(!tables.holds(0x10) && tables.holds(0x20));
        tables.forget(0x30);
        assert!(tables.holds(0x20));
        tables.note([Some(View::Shader(0x10, None)), None]);
        assert!(tables.holds(0x10) && tables.holds(0x20));
    }

    #[test]
    fn only_a_copy_into_a_table_texture_is_read_at_recording() {
        TABLES.note([
            Some(View::Shader(0x7a10, None)),
            Some(View::Shader(0x7a20, None)),
        ]);
        assert!(read_at_recording(false, 0x7a10) && read_at_recording(false, 0x7a20));
        assert!(!read_at_recording(true, 0x7a10));
        assert!(!read_at_recording(false, 0x7a30) && !read_at_recording(false, 0));
        forget(0x7a10);
        assert!(!read_at_recording(false, 0x7a10) && read_at_recording(false, 0x7a20));
        forget(0x7a20);
    }

    #[test]
    fn a_table_copy_keeps_the_rows_it_had_when_recorded() {
        let mut rows = vec![0x11u8; 64 * 4 * 150];
        let mut upload = vec![0u8; rows.len()];
        crate::host::fill_at_recording(upload.as_mut_ptr(), rows.as_ptr(), rows.len());
        // The title writes the next frame's rows there before the submission.
        rows.fill(0x22);
        assert!(
            upload.iter().all(|&b| b == 0x11),
            "the copy took the next frame's rows"
        );
    }

    #[test]
    fn the_resolve_is_told_by_its_whole_hash() {
        assert!(RESOLVE.iter().all(|h| resolves(h)));
        assert!(!resolves("1c81") && !resolves("") && !resolves("9a33a94e28209a2f"));
    }

    #[test]
    fn a_release_between_lookup_and_publish_is_not_published() {
        let tables = Tables::new();
        let mut live = true;
        let mut calls = 0;
        tables.note_with(|| {
            calls += 1;
            if live {
                live = false;
                tables.forget(0x90);
                [
                    Some(View::Shader(0x90, None)),
                    Some(View::Shader(0xa0, None)),
                ]
            } else {
                [None, Some(View::Shader(0xa0, None))]
            }
        });
        assert_eq!(calls, 2);
        assert!(!tables.holds(0x90) && tables.holds(0xa0));
        // Releases on both tries: nothing is published.
        tables.note_with(|| {
            tables.forget(0xb0);
            [Some(View::Shader(0xb0, None)), None]
        });
        assert!(!tables.holds(0xb0));
    }
}
