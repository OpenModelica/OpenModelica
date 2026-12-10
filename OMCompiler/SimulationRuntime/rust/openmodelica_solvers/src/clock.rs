//! The run's wall clock (ms).
//!
//! A host may inject one via [`set_clock`]; a std build otherwise falls back to
//! `Instant`, which WASI reads through `clock_time_get`. Other wasm has no usable
//! `Instant`, so there the hook is required -- unset reads 0, and any finite
//! deadline then fires at once.

use core::sync::atomic::{AtomicUsize, Ordering};

static CLOCK: AtomicUsize = AtomicUsize::new(0);

pub fn set_clock(f: fn() -> f64) {
    CLOCK.store(f as usize, Ordering::Relaxed);
}

pub fn now_ms() -> f64 {
    let p = CLOCK.load(Ordering::Relaxed);
    if p != 0 {
        let f: fn() -> f64 = unsafe { core::mem::transmute(p) };
        return f();
    }
    #[cfg(all(feature = "std", any(not(target_arch = "wasm32"), target_os = "wasi")))]
    {
        use std::time::Instant;
        static START: std::sync::OnceLock<Instant> = std::sync::OnceLock::new();
        return START.get_or_init(Instant::now).elapsed().as_secs_f64() * 1000.0;
    }
    #[cfg(not(all(feature = "std", any(not(target_arch = "wasm32"), target_os = "wasi"))))]
    0.0
}
