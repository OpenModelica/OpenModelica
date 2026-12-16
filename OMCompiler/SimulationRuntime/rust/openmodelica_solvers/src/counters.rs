//! Diagnostic counters the nonlinear ladder keeps, read back by the wasm-jit
//! bench line (`OMC_WASM_SIM_BENCH`, `rt_stat`) and by [`crate::sysstat`], which
//! charges a system the iterations and evaluations made inside it.
//!
//! Indices are an ABI: a wasm host reads them by number.

use core::sync::atomic::Ordering;

use crate::atomic64::AtomicU64;

/// The wasm-jit runtime's allocator, which owns these four and [`STAT_ELEM_PTR`].
pub const STAT_ALLOC: u32 = 0;
pub const STAT_ARRAY_NEW: u32 = 1;
pub const STAT_RECORD_NEW: u32 = 2;
pub const STAT_STR_NEW: u32 = 3;
pub const STAT_NLS_SOLVE: u32 = 4;
pub const STAT_NLS_RES: u32 = 5;
pub const STAT_NLS_JAC: u32 = 6;
pub const STAT_NLS_FAIL: u32 = 7;
pub const STAT_NLS_RETRY: u32 = 8;
pub const STAT_ELEM_PTR: u32 = 9;
pub const STAT_NLS_ITER: u32 = 10;
pub const STAT_NLS_NEWTON_FAIL: u32 = 11;
pub const STAT_NLS_GUESS_HIT: u32 = 12;
pub const STAT_NLS_ACCEPT: u32 = 13;
pub const STAT_NLS_STORE_BACK: u32 = 14;
pub const STAT_NLS_VARY_START: u32 = 15;
pub const STAT_NLS_STALE: u32 = 16;
/// Why `newton_c` (C's `newtonAlgorithm`) gave up, so a run can be compared against
/// C's own fallback count without a rebuild.
pub const STAT_NEWTON_IRREGULAR: u32 = 17;
pub const STAT_NEWTON_LAMBDA: u32 = 18;
pub const STAT_NEWTON_NEGSTEP: u32 = 19;
pub const STAT_NEWTON_MAXITER: u32 = 20;
pub const STAT_NEWTON_STUCK: u32 = 21;
pub const STAT_NEWTON_JAC: u32 = 22;
pub const STAT_NEWTON_SINGULAR: u32 = 23;
/// Not a diagnostic: C's `homotopySteps`, which the driver folds into the
/// initialization success line.
pub const STAT_HOMOTOPY_STEPS: u32 = 24;
/// `rt_free` calls and the bytes either side passed, so a run's live heap is
/// `alloc_bytes - free_bytes`: churn keeps the two close, a leak separates them.
pub const STAT_FREE: u32 = 25;
pub const STAT_ALLOC_BYTES: u32 = 26;
pub const STAT_FREE_BYTES: u32 = 27;
/// Live objects at the end of the run, by reference count: all at 1 means they
/// were simply never released, 2 or more means a retain has no matching release.
pub const STAT_LIVE_RC1: u32 = 28;
pub const STAT_LIVE_RC2: u32 = 29;
pub const STAT_LIVE_RCN: u32 = 30;
pub const STAT_LIVE_MAXRC: u32 = 31;
pub const N_STATS: usize = 32;

/// One thread's counters. Aligned so that two threads' blocks share no cache line.
#[repr(align(128))]
struct Block([AtomicU64; N_STATS]);

impl Block {
    const fn new() -> Block {
        Block([const { AtomicU64::new(0) }; N_STATS])
    }
}

/// The main thread's counters, and what [`stat_set`] writes.
static STATS: Block = Block::new();

/// The counters of the `--parmodauto` worker threads. A counter all threads add to
/// is a cache line all of them write, and the tasks then wait for each other.
#[cfg(feature = "std")]
static WORKERS: std::sync::Mutex<alloc::vec::Vec<&'static Block>> = std::sync::Mutex::new(alloc::vec::Vec::new());

#[cfg(feature = "std")]
std::thread_local! {
    static OWN: core::cell::Cell<Option<&'static Block>> = const { core::cell::Cell::new(None) };
}

/// Give the calling thread its own counters; [`stat`] adds them to the total.
#[cfg(feature = "std")]
pub fn use_thread_counters() {
    if OWN.get().is_none() {
        let b: &'static Block = alloc::boxed::Box::leak(alloc::boxed::Box::new(Block::new()));
        WORKERS.lock().unwrap_or_else(|e| e.into_inner()).push(b);
        OWN.set(Some(b));
    }
}

#[inline]
fn own() -> &'static Block {
    #[cfg(feature = "std")]
    if let Some(b) = OWN.get() {
        return b;
    }
    &STATS
}

fn each_worker(f: impl FnMut(&'static Block)) {
    #[cfg(feature = "std")]
    WORKERS
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .iter()
        .copied()
        .for_each(f);
    #[cfg(not(feature = "std"))]
    let _ = f;
}

#[inline]
pub fn stat_inc(kind: u32) {
    own().0[kind as usize].fetch_add(1, Ordering::Relaxed);
}

#[inline]
pub fn stat_add(kind: u32, n: u64) {
    own().0[kind as usize].fetch_add(n, Ordering::Relaxed);
}

pub fn stat_set(kind: u32, n: u64) {
    each_worker(|b| b.0[kind as usize].store(0, Ordering::Relaxed));
    STATS.0[kind as usize].store(n, Ordering::Relaxed);
}

pub fn stat(kind: u32) -> u64 {
    let Some(c) = STATS.0.get(kind as usize) else {
        return 0;
    };
    let mut total = c.load(Ordering::Relaxed);
    each_worker(|b| total += b.0[kind as usize].load(Ordering::Relaxed));
    total
}

/// Called per run, so the counters are per-run.
pub fn reset() {
    for kind in 0..N_STATS as u32 {
        stat_set(kind, 0);
    }
}

#[cfg(all(test, feature = "std"))]
mod tests {
    use super::*;

    #[test]
    fn a_thread_with_its_own_counters_adds_to_the_total() {
        let before = stat(STAT_HOMOTOPY_STEPS);
        stat_inc(STAT_HOMOTOPY_STEPS);
        std::thread::spawn(|| {
            use_thread_counters();
            stat_add(STAT_HOMOTOPY_STEPS, 4);
        })
        .join()
        .unwrap();
        assert_eq!(stat(STAT_HOMOTOPY_STEPS), before + 5);
        stat_set(STAT_HOMOTOPY_STEPS, 2);
        assert_eq!(stat(STAT_HOMOTOPY_STEPS), 2);
    }
}
