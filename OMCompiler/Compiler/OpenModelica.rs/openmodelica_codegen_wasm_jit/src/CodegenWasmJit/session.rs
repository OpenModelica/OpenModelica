//! The resumable / cancellable simulation session: `sim_start` initializes the
//! model, `sim_advance(budget_ms)` integrates a time-bounded chunk and returns,
//! `sim_free` drops it. A run short enough to finish in one `advance` never yields.

use super::*;

thread_local! {
    /// The last run's model output, for [`last_sim_log`]: `sim_advance` returns
    /// a status code and has no other channel for it.
    static LAST_SIM_LOG: std::cell::RefCell<String> = const { std::cell::RefCell::new(String::new()) };
}

/// The last session run's model output, including a failed run's.
pub fn last_sim_log() -> String {
    LAST_SIM_LOG.with(|c| c.borrow().clone())
}

pub(super) fn set_last_sim_log(log: String) {
    LAST_SIM_LOG.with(|c| *c.borrow_mut() = log);
}

/// Start a resumable run of a model already built by `buildModel`. One session
/// at a time: any prior one is freed.
pub fn sim_start(prefix: &str, result_file: &str, simflags: &str) -> Result<()> {
    sim_free();
    LAST_SIM_LOG.with(|c| c.borrow_mut().clear());
    c_model::session_start(prefix, result_file, simflags).unwrap_or_else(|| {
        record_error(format!("wasm-jit: no compiled model {prefix} (buildModel not run?)"));
        Err("CodegenWasmJit: no compiled model")
    })
}

/// Integrate for about `budget_ms` of wall-clock.
pub fn sim_advance(budget_ms: f64) -> Result<SimStatus> {
    c_model::session_advance(budget_ms).unwrap_or(Err("no active simulation session"))
}

/// Drop the active session. Safe to call with none.
pub fn sim_free() {
    c_model::session_free();
}
