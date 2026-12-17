//! `LARP_FEED_SHARDS`: the fed heap's announcements on per-thread queues
//! instead of under the feed's one lock (`crate::heapfeed`), on the copy
//! queue path only (not with `LARP_FED_DIRECT`'s card memory the CPU maps,
//! where nothing is queued).
//!
//! Each announcing thread has its own queue (a [`Shard`]) behind its own
//! lock, which only that thread and the submitter take. A piece of up to
//! [`SUB_MOST`] bytes is cut from the thread's current *chunk*, [`CHUNK`]
//! bytes cut from the feed's arenas (one take of the feed's lock per chunk,
//! not per announcement). A bigger piece is cut from the feed's staging
//! under the feed's lock. Then, under the thread's own lock, the piece takes
//! the next number of one process-wide sequence ([`SEQ`]), its bytes are
//! taken from title memory, and it joins the thread's queue.
//!
//! **The order kept.** Under the feed's one lock a range's bytes are taken
//! and its copy queued in one section, so copies reach the card in the order
//! their bytes were taken and the last copy of a byte holds the newest bytes
//! taken. Here the sequence number stands for that order. A piece is
//! numbered before its bytes are taken, so the highest-numbered piece over a
//! byte took its bytes after every lower number was given out: after the
//! title's last write of that byte that an announcement followed (taking
//! the bytes first and the number after would let a slow piece that took
//! old bytes be numbered after a quick one that took new bytes). The
//! submitter ([`drain`], under the feed's lock) reads the sequence first
//! (the *cutoff*), takes from every queue the pieces numbered below it, puts
//! each into its number's place in the run since the last cutoff, and sends
//! them in number order after the feed's own queue. A piece numbered below
//! the cutoff is always found: it was numbered and queued in one section of
//! its queue's lock. So each submission sends the next unbroken run of
//! numbers.
//!
//! **What a mistake would look like.** A copy applied out of order puts older
//! bytes over newer ones in the card's heap (stale constants, a wrong
//! material, an object where it was a frame before); a lost piece leaves
//! bytes stale until the title writes them again; a piece whose upload memory
//! is reused before its copy runs sends other bytes. `LARP_FEED_SHARDS_CHECK`
//! checks every submission's run (none lost, none twice, none out of order)
//! and, in one piece of [`CHECK_EVERY`], that its upload memory still holds
//! at the submission what it held when taken. The check only reads and logs.
//!
//! **Lock order**: the feed's lock, then [`DRAIN`], then the registry of
//! queues ([`SHARDS`]), then one queue's lock. An announcing thread never
//! holds its queue's lock while it takes the feed's.
//!
//! **Memory.** Chunks are pieces of the feed's own arenas. A thread's open
//! chunk keeps its arena from reuse until the chunk is closed: when it is
//! full, or at the first submission that finds the thread idle since the one
//! before. So at most one partly used [`CHUNK`] per announcing thread is held
//! back beyond what the feed's arenas hold.

use std::cell::RefCell;
use std::collections::VecDeque;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};

use windows::Win32::Graphics::Direct3D12::ID3D12Resource;

use super::{
    COUNTS_LEN, DIRECT_FED, Event, Feed, QUEUED, QUEUED_BYTES, Queued, RANGE, REFUSED, count, no_upload_memory, outside, take,
};
use crate::staging::{Made, Piece};

/// Bytes a chunk takes from the feed's arenas.
const CHUNK: u64 = 64 << 10;
/// The largest piece cut from a chunk; a bigger one is cut from the feed's
/// staging.
const SUB_MOST: usize = 16 << 10;
/// Upload memory offsets of pieces cut from a chunk: copies' source offsets
/// stay aligned as the feed's own cuts are.
const PIECE_ALIGN: u64 = 16;
/// With the check: one piece in this many has its bytes hashed at its
/// taking and at its submission.
const CHECK_EVERY: u64 = 16;
/// With the check: the bytes of a piece hashed, at most.
const CHECK_BYTES: usize = 4096;

/// `LARP_FEED_SHARDS` (default on; `0` for the feed's one lock): announcements
/// on the copy queue path go on per-thread queues sent in the order of one
/// sequence (this module). Refused in a diagnostics build with
/// `LARP_HEAP_CHECK=1`, whose model of the heap is kept under the feed's
/// lock. Read once. The switch goes once it has run on Windows NVIDIA,
/// Windows AMD and Linux without a difference from the check.
pub(super) fn on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = larp_core::switch::asked("LARP_FEED_SHARDS").unwrap_or(true);
        #[cfg(feature = "diagnostics")]
        if on && super::check_on() {
            tracing::warn!("LARP_FEED_SHARDS is refused with LARP_HEAP_CHECK=1: the feed's one lock is kept");
            return false;
        }
        if on {
            tracing::info!(
                "LARP_FEED_SHARDS: the fed heap's announcements go on per-thread queues, sent in the order of one sequence \
                 (check {})",
                if check() { "on" } else { "off" }
            );
        }
        on
    })
}

/// `LARP_FEED_SHARDS_CHECK` (default off): with [`on`], every submission's
/// run of numbers is checked and sampled pieces' bytes are hashed (logs
/// only). Read once.
fn check() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| larp_core::switch::on("LARP_FEED_SHARDS_CHECK"))
}

/// What hands out the numbers ([`SEQ`]); also a loom atomic in the tests.
trait Sequence {
    /// The next number.
    fn next(&self) -> u64;
    /// The first number not yet handed out.
    fn cutoff(&self) -> u64;
}

impl Sequence for AtomicU64 {
    fn next(&self) -> u64 {
        // AcqRel: pairs with the other announcing threads' `next`, so a piece
        // numbered after another reads title memory as of at least that
        // one's numbering (and the title writes the announcement followed).
        self.fetch_add(1, Ordering::AcqRel)
    }

    fn cutoff(&self) -> u64 {
        // Relaxed: the queue's lock orders the pieces. If the drain locks a
        // queue before a thread numbers a piece there, this load happened
        // before that `next` and reads a value at or below its number.
        self.load(Ordering::Relaxed)
    }
}

/// The order the pieces' numbers are handed out in, across all threads.
static SEQ: AtomicU64 = AtomicU64::new(0);

/// A thread's queue of numbered items, drained by number ([`Lane::take_before`]).
struct Lane<T> {
    items: VecDeque<(u64, T)>,
}

impl<T> Lane<T> {
    const fn new() -> Lane<T> {
        Lane { items: VecDeque::new() }
    }

    /// Queues the item `make` builds with the next number of `seq` (it takes
    /// the piece's bytes): numbered, built and queued in one section of the
    /// lane's lock, the caller's.
    fn push_with(&mut self, seq: &impl Sequence, make: impl FnOnce(u64) -> T) -> u64 {
        let n = seq.next();
        let item = make(n);
        self.items.push_back((n, item));
        n
    }

    /// The items numbered below `cutoff`, in order (a lane's numbers rise:
    /// one lock numbers and queues them in turn), each handed to `f`.
    fn take_before(&mut self, cutoff: u64, mut f: impl FnMut(u64, T)) {
        while self.items.front().is_some_and(|(n, _)| *n < cutoff) {
            if let Some((n, item)) = self.items.pop_front() {
                f(n, item);
            }
        }
    }
}

/// A chunk of upload memory a thread cuts its small pieces from.
struct Chunk {
    id: u64,
    /// The feed's arena it was cut from, its buffer, and where it begins in it.
    arena: usize,
    buffer: ID3D12Resource,
    offset: u64,
    /// Where the CPU writes it: the address of the buffer's mapping at
    /// `offset`, mapped while the arena lives, which this chunk keeps.
    data: usize,
    used: u64,
    /// Pieces cut from it and not yet taken by a submission.
    pending: u32,
    /// The highest submission that took a piece of it.
    max_number: u64,
}

/// A sampled piece's upload memory and its bytes' hash at its taking.
struct Sampled {
    data: usize,
    bytes: usize,
    hash: u64,
}

/// A piece queued.
struct Pending {
    queued: Queued,
    /// The chunk it was cut from, if any (else it was cut from the feed's staging).
    chunk: Option<u64>,
    /// With the check, one piece in [`CHECK_EVERY`].
    sampled: Option<Sampled>,
}

/// A thread's queue.
struct Shard {
    lane: Lane<Pending>,
    chunk: Option<Chunk>,
    /// Chunks full or replaced, with pieces not yet taken by a submission.
    closed: Vec<Chunk>,
    /// Whether a piece was cut since the last drain (an idle thread's chunk is closed).
    cut_since_drain: bool,
    /// The feed's counts made here, added to the feed's at each drain.
    counts: [u64; COUNTS_LEN],
    next_chunk: u64,
}

impl Shard {
    const fn new() -> Shard {
        Shard { lane: Lane::new(), chunk: None, closed: Vec::new(), cut_since_drain: false, counts: [0; COUNTS_LEN], next_chunk: 0 }
    }

    /// Title bytes at `src` into upload memory at `data` (`len` bytes, the
    /// piece's own), numbered and queued as copy `queued`.
    fn queue(&mut self, src: usize, data: usize, queued: Queued, chunk: Option<u64>, event: Event) {
        let len = queued.len;
        self.counts[2 * event as usize] += 1;
        self.counts[2 * event as usize + 1] += len;
        self.cut_since_drain = true;
        let checking = check();
        self.lane.push_with(&SEQ, |n| {
            take(src, data as *mut u8, len as usize);
            let sampled = (checking && n % CHECK_EVERY == 0).then(|| {
                let bytes = (len as usize).min(CHECK_BYTES);
                // SAFETY: `data` is the piece's mapped upload memory, `len`
                // bytes, just written by this thread; its buffer lives while
                // the piece is queued.
                Sampled { data, bytes, hash: hash(unsafe { std::slice::from_raw_parts(data as *const u8, bytes) }) }
            });
            Pending { queued, chunk, sampled }
        });
    }
}

fn lock_shard(shard: &Mutex<Shard>) -> MutexGuard<'_, Shard> {
    shard.lock().unwrap_or_else(|e| e.into_inner())
}

/// A piece of chunk `id` (the thread's open one or a closed one) was taken
/// by submission `number`.
fn chunk_taken(chunk: &mut Option<Chunk>, closed: &mut [Chunk], id: u64, number: u64) {
    if let Some(c) = chunk.iter_mut().chain(closed.iter_mut()).find(|c| c.id == id) {
        c.pending = c.pending.saturating_sub(1);
        c.max_number = c.max_number.max(number);
    }
}

/// Every thread's queue, for the drain. Queues are only ever added, and
/// [`SHARDS_MADE`] says how many there are, so the drain copies the list only
/// when it grew.
static SHARDS: Mutex<Vec<Arc<Mutex<Shard>>>> = Mutex::new(Vec::new());
static SHARDS_MADE: AtomicU64 = AtomicU64::new(0);

/// Adds a queue to the list.
fn register(shard: &Arc<Mutex<Shard>>) {
    let mut all = SHARDS.lock().unwrap_or_else(|e| e.into_inner());
    all.push(shard.clone());
    // Release: pairs with the Acquire load in `drain`, which then copies the list.
    SHARDS_MADE.store(all.len() as u64, Ordering::Release);
}

thread_local! {
    static MINE: Arc<Mutex<Shard>> = {
        let shard = Arc::new(Mutex::new(Shard::new()));
        register(&shard);
        shard
    };
    /// The card's own ranges as this thread last read them, and their generation.
    static CARDS_HERE: RefCell<(u64, Arc<Vec<(usize, usize)>>)> = RefCell::new((0, Arc::new(Vec::new())));
}

/// The card's own ranges (`heapfeed::cards_own`), and their generation: an
/// announcement reads its thread's copy, and the shared one only when the
/// generation moved (once a frame flip), so reads share no written line.
static CARDS: Mutex<Option<Arc<Vec<(usize, usize)>>>> = Mutex::new(None);
static CARDS_GENERATION: AtomicU64 = AtomicU64::new(0);

/// The card's own ranges are now `joined` (sorted and apart).
pub(super) fn cards_own(joined: &[(usize, usize)]) {
    if !on() {
        return;
    }
    *CARDS.lock().unwrap_or_else(|e| e.into_inner()) = Some(Arc::new(joined.to_vec()));
    // Release: pairs with the Acquire load in `with_cards`; the ranges are read
    // under `CARDS`' lock all the same.
    CARDS_GENERATION.fetch_add(1, Ordering::Release);
}

fn with_cards<R>(f: impl FnOnce(&[(usize, usize)]) -> R) -> R {
    let read = || CARDS.lock().unwrap_or_else(|e| e.into_inner()).clone().unwrap_or_default();
    let generation = CARDS_GENERATION.load(Ordering::Acquire);
    let mut f = Some(f);
    let here = CARDS_HERE.try_with(|here| {
        let mut here = here.borrow_mut();
        if here.0 != generation {
            here.0 = generation;
            here.1 = read();
        }
        f.take().map(|f| f(&here.1))
    });
    if let Ok(Some(r)) = here {
        return r;
    }
    // The thread is ending (its copy is gone): read the shared one.
    let f = f.expect("`f` is taken only where the thread's copy is read");
    f(&read())
}

/// The queue of threads whose own queue is gone (a thread ending that still
/// announces). Its pieces are numbered like any other's, so the order holds.
fn spare() -> &'static Arc<Mutex<Shard>> {
    static SPARE: OnceLock<Arc<Mutex<Shard>>> = OnceLock::new();
    SPARE.get_or_init(|| {
        let shard = Arc::new(Mutex::new(Shard::new()));
        register(&shard);
        shard
    })
}

/// In place of the feed's locked path in `heapfeed::written`, with the
/// switch on: `false` before the card buffer is made (the locked path drops
/// it and counts it) and when the card buffer is written directly
/// (`heapfeed::DIRECT_FED`, the locked path writes it), `true` once the
/// announcement was handled here. Several threads may share the spare queue
/// ([`spare`]): every step on a queue is under its lock.
pub(super) fn written(address: usize, len: usize, event: Event) -> bool {
    let (start, stop) = (RANGE[0].load(Ordering::Acquire) as usize, RANGE[1].load(Ordering::Acquire) as usize);
    // Relaxed: `DIRECT_FED` is stored before the Acquire-loaded `RANGE[1]`'s
    // Release store in `heapfeed::fill`, and never changes after.
    if stop == 0 || DIRECT_FED.load(Ordering::Relaxed) {
        return false;
    }
    let (from, to) = (address.max(start), address.saturating_add(len).min(stop));
    if from >= to {
        return true;
    }
    let pieces = with_cards(|cards| outside(from, to, cards));
    let announce = |shard: &Mutex<Shard>| {
        let mut kept = 0;
        for &(a, b) in pieces.iter() {
            if !piece(shard, start, a, b, event) {
                no_upload_memory();
                return;
            }
            kept += b - a;
        }
        if kept < to - from {
            let mut s = lock_shard(shard);
            s.counts[REFUSED] += 1;
            s.counts[REFUSED + 1] += (to - from - kept) as u64;
        }
    };
    if MINE.try_with(|shard| announce(shard)).is_err() {
        announce(spare());
    }
    super::try_early(QUEUED_BYTES.load(Ordering::Relaxed), crate::host::heap_early);
    true
}

/// Title bytes `[a, b)` of the heap (which begins at `start`) taken and
/// queued on `shard`; `false` if no upload memory could be had.
fn piece(shard: &Mutex<Shard>, start: usize, a: usize, b: usize, event: Event) -> bool {
    let len = b - a;
    let at = (a - start) as u64;
    if len > SUB_MOST {
        // Cut under the feed's lock; numbered, taken and queued under the
        // queue's (the piece is this thread's alone until it is queued).
        let Some(p) = cut(len as u64) else { return false };
        let queued = Queued::new(p.buffer, p.offset, p.arena, at, len as u64);
        lock_shard(shard).queue(a, p.data as usize, queued, None, event);
        published(len as u64);
        return true;
    }
    let need = (len as u64).max(1).next_multiple_of(PIECE_ALIGN);
    loop {
        {
            let mut s = lock_shard(shard);
            if let Some(c) = s.chunk.as_mut()
                && CHUNK - c.used >= need
            {
                let from = c.used;
                c.used += need;
                c.pending += 1;
                // `from + len <= CHUNK`: inside the chunk's mapped upload
                // memory, written only under its shard's lock, here.
                let data = c.data + from as usize;
                let queued = Queued::new(c.buffer.clone(), c.offset + from, Some(c.arena), at, len as u64);
                let id = c.id;
                s.queue(a, data, queued, Some(id), event);
                drop(s);
                published(len as u64);
                return true;
            }
            if let Some(full) = s.chunk.take() {
                s.closed.push(full);
            }
        }
        // A new chunk, with the shard's lock let go (lock order: feed, then shard).
        let Some(p) = cut(CHUNK) else { return false };
        let Some(arena) = p.arena else {
            // A chunk is far below the size that gets a buffer of its own:
            // not reached, and the buffer is let go once no submission can use it.
            crate::host::retire(p.buffer);
            return false;
        };
        let mut s = lock_shard(shard);
        let id = s.next_chunk;
        s.next_chunk += 1;
        // A chunk still there (the spare queue's, put by another thread) is
        // closed: its pieces are sent as numbered, and its arena goes back
        // once they are.
        let chunk = Chunk { id, arena, buffer: p.buffer, offset: p.offset, data: p.data as usize, used: 0, pending: 0, max_number: 0 };
        if let Some(old) = s.chunk.replace(chunk) {
            s.closed.push(old);
        }
    }
}

/// A piece of `len` bytes was queued: the submitter is told, and the bytes
/// count toward an early send (`heapfeed::try_early`).
fn published(len: u64) {
    QUEUED_BYTES.fetch_add(len, Ordering::Relaxed);
    // Release: pairs with the Acquire load in `heapfeed::queued`.
    QUEUED.store(true, Ordering::Release);
}

/// `len` bytes of upload memory cut from the feed's staging under its lock,
/// memory made with the lock let go where it has to be (as `heapfeed::written`
/// does).
fn cut(len: u64) -> Option<Piece> {
    let mut made: Option<Made> = None;
    loop {
        let mut feed = super::feed();
        match feed.staging.cut_from(len, &mut made) {
            Ok(p) => {
                drop(feed);
                drop(made);
                return Some(p);
            }
            Err(want) => {
                drop(feed);
                drop(made.take());
                made = Some(want.make()?);
            }
        }
    }
}

/// One submission's run of numbers, `[from, cutoff)`: each piece is put
/// straight into its number's place (no sort: the numbers drained are
/// exactly that run). The places are kept from one drain to the next.
struct Run<T> {
    /// The first number of the next run (the last cutoff).
    from: u64,
    places: Vec<Option<T>>,
    /// Pieces whose number was outside the run or whose place was taken
    /// (never, while the order holds): sent after the run, and said.
    stray: Vec<(u64, T)>,
}

impl<T> Run<T> {
    const fn new() -> Run<T> {
        Run { from: 0, places: Vec::new(), stray: Vec::new() }
    }

    /// A run up to `cutoff` begins.
    fn begin(&mut self, cutoff: u64) {
        self.places.clear();
        self.places.resize_with(cutoff.saturating_sub(self.from) as usize, || None);
        self.stray.clear();
    }

    fn place(&mut self, n: u64, item: T) {
        if n >= self.from
            && let Some(slot) = self.places.get_mut((n - self.from) as usize)
            && slot.is_none()
        {
            *slot = Some(item);
            return;
        }
        self.stray.push((n, item));
    }

    /// The run's pieces handed to `f` in number order, then any stray ones;
    /// the next run begins at `cutoff`. Back: places left empty (numbers
    /// missing) and stray pieces.
    fn finish(&mut self, cutoff: u64, mut f: impl FnMut(u64, T)) -> (u64, u64) {
        let mut missing = 0;
        let from = self.from;
        for (i, slot) in self.places.drain(..).enumerate() {
            match slot {
                Some(item) => f(from + i as u64, item),
                None => missing += 1,
            }
        }
        let stray = self.stray.len() as u64;
        for (n, item) in self.stray.drain(..) {
            f(n, item);
        }
        self.from = cutoff;
        (missing, stray)
    }
}

/// What the drain keeps between submissions: the run, and its copy of the
/// list of queues.
struct Drain {
    run: Run<Pending>,
    shards: Vec<Arc<Mutex<Shard>>>,
}

static DRAIN: Mutex<Drain> = Mutex::new(Drain { run: Run::new(), shards: Vec::new() });

/// The submitter, under the feed's lock (`feed`), after the feed's own queue
/// was taken into `queued` for submission `number`: every queue's pieces
/// numbered below the cutoff, in number order, after the feed's.
pub(super) fn drain(feed: &mut Feed, queued: &mut Vec<Queued>, number: u64) {
    if !on() {
        return;
    }
    let mut guard = DRAIN.lock().unwrap_or_else(|e| e.into_inner());
    let Drain { run, shards } = &mut *guard;
    let cutoff = SEQ.cutoff();
    // Acquire: pairs with the Release store in `register`.
    if SHARDS_MADE.load(Ordering::Acquire) as usize != shards.len() {
        shards.clone_from(&SHARDS.lock().unwrap_or_else(|e| e.into_inner()));
    }
    run.begin(cutoff);
    let mut left = false;
    for shard in shards.iter() {
        let mut s = lock_shard(shard);
        let Shard { lane, chunk, closed, cut_since_drain, counts, .. } = &mut *s;
        lane.take_before(cutoff, |n, p| {
            match p.chunk {
                Some(id) => chunk_taken(chunk, closed, id, number),
                None => feed.staging.taken(p.queued.arena, number),
            }
            run.place(n, p);
        });
        left |= !lane.items.is_empty();
        // Chunks done with go back to their arenas, as one cut of the feed's does when taken.
        closed.retain(|c| {
            if c.pending > 0 {
                return true;
            }
            feed.staging.taken(Some(c.arena), c.max_number);
            false
        });
        if !*cut_since_drain
            && chunk.as_ref().is_some_and(|c| c.pending == 0)
            && let Some(c) = chunk.take()
        {
            feed.staging.taken(Some(c.arena), c.max_number);
        }
        *cut_since_drain = false;
        for (i, n) in counts.iter_mut().enumerate() {
            if *n > 0 {
                count(i, *n);
                *n = 0;
            }
        }
    }
    let from = run.from;
    queued.reserve(run.places.len());
    let checking = check();
    let mut hashed = Vec::new();
    let (missing, stray) = run.finish(cutoff, |n, p| {
        if checking && let Some(Sampled { data, bytes, hash: then }) = p.sampled {
            // SAFETY: the piece's upload memory, which no submission has
            // taken yet: its arena or buffer of its own is alive (the queued
            // copy holds the buffer).
            let now = hash(unsafe { std::slice::from_raw_parts(data as *const u8, bytes) });
            hashed.push(Hashed { n, at: p.queued.at, len: p.queued.len, held: now == then });
        }
        queued.push(p.queued);
    });
    drop(guard);
    if missing + stray > 0 {
        static SAID: std::sync::Once = std::sync::Once::new();
        SAID.call_once(|| {
            tracing::warn!(
                "LARP_FEED_SHARDS: a submission's run {from}..{cutoff} had {missing} numbers missing and {stray} out of \
                 place (said once; the order of the fed heap's copies may be wrong)"
            )
        });
    }
    if checking {
        checked(from, cutoff, (missing, stray), &hashed);
    }
    if left {
        // Release: pairs with the Acquire load in `heapfeed::queued`.
        QUEUED.store(true, Ordering::Release);
    }
}

/// FNV-1a, 64 bits.
fn hash(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0xcbf2_9ce4_8422_2325u64, |h, &b| (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3))
}

/// A sampled piece at its submission: its number, heap offset and bytes, and
/// whether its upload memory held the bytes taken.
struct Hashed {
    n: u64,
    at: u64,
    len: u64,
    held: bool,
}

/// With the check: one submission's run `[from, cutoff)`, its numbers
/// missing and out of place, and the sampled pieces.
fn checked(from: u64, cutoff: u64, (missing, stray): (u64, u64), hashed: &[Hashed]) {
    /// The submissions and pieces checked, the differences, and when the
    /// last summary was said.
    struct State {
        submissions: u64,
        pieces: u64,
        hashed: u64,
        wrong: u64,
        said: Option<std::time::Instant>,
    }
    static STATE: Mutex<State> = Mutex::new(State { submissions: 0, pieces: 0, hashed: 0, wrong: 0, said: None });
    let mut st = STATE.lock().unwrap_or_else(|e| e.into_inner());
    st.submissions += 1;
    st.pieces += (cutoff - from - missing) + stray;
    let say = |st: &mut State, what: std::fmt::Arguments<'_>| {
        st.wrong += 1;
        if st.wrong <= 8 {
            tracing::warn!("LARP_FEED_SHARDS_CHECK: {what} (the first 8 are said)");
        }
    };
    if missing + stray > 0 {
        say(&mut st, format_args!("a submission's run of numbers {from}..{cutoff}: {missing} missing, {stray} out of place"));
    }
    for h in hashed {
        st.hashed += 1;
        if !h.held {
            say(
                &mut st,
                format_args!(
                    "piece {} (heap offset {:#x}, {} bytes): its upload memory changed between its taking and its \
                     submission",
                    h.n, h.at, h.len
                ),
            );
        }
    }
    let now = std::time::Instant::now();
    if st.said.is_none_or(|t| now.duration_since(t).as_secs() >= 1) {
        st.said = Some(now);
        tracing::info!(
            "LARP_FEED_SHARDS_CHECK: {} submissions, {} pieces sent, {} pieces' bytes hashed, {} differences so far",
            st.submissions,
            st.pieces,
            st.hashed,
            st.wrong
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicBool;

    impl Sequence for loom::sync::atomic::AtomicU64 {
        fn next(&self) -> u64 {
            self.fetch_add(1, loom::sync::atomic::Ordering::AcqRel)
        }

        fn cutoff(&self) -> u64 {
            self.load(loom::sync::atomic::Ordering::Relaxed)
        }
    }

    #[test]
    fn a_lane_takes_only_below_the_cutoff_in_order() {
        let seq = AtomicU64::new(0);
        let mut lane = Lane::new();
        for i in 0..5u32 {
            lane.push_with(&seq, |_| i);
        }
        let mut got = Vec::new();
        lane.take_before(3, |n, i| got.push((n, i)));
        assert_eq!(got, vec![(0, 0), (1, 1), (2, 2)]);
        assert_eq!(lane.items.len(), 2);
        lane.take_before(10, |n, i| got.push((n, i)));
        assert_eq!(got, vec![(0, 0), (1, 1), (2, 2), (3, 3), (4, 4)]);
    }

    #[test]
    fn a_run_puts_pieces_in_number_order_and_says_what_is_wrong() {
        let mut run = Run::new();
        run.begin(4);
        for n in [2, 0, 3, 1] {
            run.place(n, n * 10);
        }
        let mut got = Vec::new();
        assert_eq!(run.finish(4, |n, v| got.push((n, v))), (0, 0));
        assert_eq!(got, vec![(0, 0), (1, 10), (2, 20), (3, 30)]);
        // The next run begins at the last cutoff; a gap, a repeat and a late
        // number are said, and the pieces are still all handed on.
        run.begin(8);
        for n in [4, 6, 6, 2] {
            run.place(n, n);
        }
        got.clear();
        assert_eq!(run.finish(8, |n, v| got.push((n, v))), (2, 2));
        assert_eq!(got, vec![(4, 4), (6, 6), (6, 6), (2, 2)]);
        // An empty run.
        run.begin(8);
        assert_eq!(run.finish(8, |_, _: u64| panic!("an empty run hands nothing on")), (0, 0));
        assert_eq!(run.from, 8);
    }

    #[test]
    fn hashes_are_fnv1a() {
        // FNV-1a's published offset basis and its value for "a".
        assert_eq!(hash(b""), 0xcbf2_9ce4_8422_2325);
        assert_eq!(hash(b"a"), 0xaf63_dc4c_8601_ec8c);
        assert_ne!(hash(b"abc"), hash(b"abd"));
    }

    /// Two threads announce on their own lanes while a submitter drains once
    /// with the cutoff rule, then once more after they end. Under every
    /// interleaving loom finds, each drain is the next unbroken run of numbers.
    #[test]
    fn loom_every_drain_is_the_next_unbroken_run() {
        loom::model(|| {
            use loom::sync::atomic::AtomicU64;
            use loom::sync::{Arc, Mutex};
            let seq = Arc::new(AtomicU64::new(0));
            let lanes: Arc<[Mutex<Lane<()>>; 2]> = Arc::new([Mutex::new(Lane::new()), Mutex::new(Lane::new())]);
            let writers: Vec<_> = (0..2)
                .map(|t| {
                    let (seq, lanes) = (seq.clone(), lanes.clone());
                    loom::thread::spawn(move || {
                        for _ in 0..2 {
                            lanes[t].lock().unwrap().push_with(&*seq, |_| ());
                        }
                    })
                })
                .collect();
            let drain = |run: &mut Run<()>, sent: &mut Vec<u64>| {
                let cutoff = seq.cutoff();
                run.begin(cutoff);
                for lane in lanes.iter() {
                    lane.lock().unwrap().take_before(cutoff, |n, ()| run.place(n, ()));
                }
                let wrong = run.finish(cutoff, |n, ()| sent.push(n));
                assert_eq!(wrong, (0, 0), "a drain up to {cutoff} missed or misplaced a number");
            };
            let mut run = Run::new();
            let mut sent = Vec::new();
            drain(&mut run, &mut sent);
            for w in writers {
                w.join().unwrap();
            }
            drain(&mut run, &mut sent);
            assert_eq!(sent, vec![0, 1, 2, 3]);
        });
    }

    /// One thread announces a byte the title wrote before; another writes it
    /// anew and then announces it. Applied in number order, the copies leave
    /// the title's last value on the card, whichever thread was numbered last
    /// (a piece numbered after its bytes were taken could leave the old one).
    #[test]
    fn loom_the_last_numbered_piece_holds_the_last_announced_bytes() {
        loom::model(|| {
            use loom::sync::atomic::{AtomicU64, Ordering::Relaxed};
            use loom::sync::{Arc, Mutex};
            let seq = Arc::new(AtomicU64::new(0));
            let title = Arc::new(AtomicU64::new(1));
            let lanes: Arc<[Mutex<Lane<u64>>; 2]> = Arc::new([Mutex::new(Lane::new()), Mutex::new(Lane::new())]);
            let old = {
                let (seq, title, lanes) = (seq.clone(), title.clone(), lanes.clone());
                loom::thread::spawn(move || {
                    lanes[0].lock().unwrap().push_with(&*seq, |_| title.load(Relaxed));
                })
            };
            let new = {
                let (seq, title, lanes) = (seq.clone(), title.clone(), lanes.clone());
                loom::thread::spawn(move || {
                    title.store(2, Relaxed);
                    lanes[1].lock().unwrap().push_with(&*seq, |_| title.load(Relaxed));
                })
            };
            old.join().unwrap();
            new.join().unwrap();
            let mut run = Run::new();
            let cutoff = seq.cutoff();
            run.begin(cutoff);
            for lane in lanes.iter() {
                lane.lock().unwrap().take_before(cutoff, |n, v| run.place(n, v));
            }
            let mut card = 0;
            assert_eq!(run.finish(cutoff, |_, v| card = v), (0, 0));
            assert_eq!(card, 2, "the card ends with a value older than the title's last announced write");
        });
    }

    /// Eight threads announce writes of one shared set of cells on their own
    /// lanes while a submitter drains with the cutoff rule. Each submission
    /// must be the next unbroken run of numbers, and applying every
    /// submission in turn must leave each cell with the value of its last
    /// write in the threads' own order.
    #[test]
    fn concurrent_lanes_drain_in_one_unbroken_order() {
        const THREADS: usize = 8;
        const EACH: u32 = 4000;
        const CELLS: usize = 16;
        let seq = Arc::new(AtomicU64::new(0));
        let lanes: Arc<Vec<Mutex<Lane<(usize, u64)>>>> = Arc::new((0..THREADS).map(|_| Mutex::new(Lane::new())).collect());
        // The cells' "title memory": each write is made under the cell's lock
        // and announced before the lock is let go, so writes of a cell are
        // ordered as the title orders them.
        let cells: Arc<Vec<Mutex<u64>>> = Arc::new((0..CELLS).map(|_| Mutex::new(0)).collect());
        let done = Arc::new(AtomicBool::new(false));
        let writers: Vec<_> = (0..THREADS)
            .map(|t| {
                let (seq, lanes, cells) = (seq.clone(), lanes.clone(), cells.clone());
                std::thread::spawn(move || {
                    for i in 0..EACH {
                        let cell = (i as usize * 7 + t) % CELLS;
                        let mut c = cells[cell].lock().unwrap();
                        *c += 1;
                        let value = *c;
                        lanes[t].lock().unwrap().push_with(&*seq, |_| (cell, value));
                        drop(c);
                    }
                })
            })
            .collect();
        let submitter = {
            let (seq, lanes, done) = (seq.clone(), lanes.clone(), done.clone());
            std::thread::spawn(move || {
                let mut card = [0u64; CELLS];
                let mut run = Run::new();
                let mut last = None;
                loop {
                    // SeqCst: pairs with the SeqCst store after the writers
                    // join, so a drain that sees it sees every piece.
                    let finishing = done.load(Ordering::SeqCst);
                    let cutoff = seq.cutoff();
                    run.begin(cutoff);
                    for lane in lanes.iter() {
                        lane.lock().unwrap().take_before(cutoff, |n, item| run.place(n, item));
                    }
                    let wrong = run.finish(cutoff, |n, (cell, value): (usize, u64)| {
                        // One unbroken order across runs.
                        assert_eq!(last.map_or(0, |l: u64| l + 1), n);
                        last = Some(n);
                        // In order: a cell's values only rise.
                        assert!(value > card[cell], "cell {cell}: {value} after {}", card[cell]);
                        card[cell] = value;
                    });
                    assert_eq!(wrong, (0, 0));
                    if finishing {
                        return (card, run.from);
                    }
                    std::thread::yield_now();
                }
            })
        };
        for w in writers {
            w.join().unwrap();
        }
        done.store(true, Ordering::SeqCst);
        let (card, sent) = submitter.join().unwrap();
        assert_eq!(sent, u64::from(EACH) * THREADS as u64);
        for (i, c) in cells.iter().enumerate() {
            assert_eq!(card[i], *c.lock().unwrap(), "cell {i}");
        }
    }
}
