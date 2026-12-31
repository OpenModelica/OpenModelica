//! What ends a run on the C runtime before its stop time: `-alarm` and a cancel.
//! Both hosts look at them between two steps.

use std::cell::Cell;

thread_local! {
    /// On the monotonic clock, in ns.
    static ALARM: Cell<Option<u64>> = const { Cell::new(None) };
}

/// `alarm` for the runtime module: 0 cancels it.
pub(crate) fn set_alarm(seconds: u32) -> u32 {
    let after = seconds as u64 * 1_000_000_000;
    ALARM.set((seconds > 0).then(|| openmodelica_wasi::monotonic_nanos() + after));
    0
}

/// End a run that is not over when its alarm has passed.
pub(crate) fn check_alarm(status: &mut i32, output: &mut String) {
    let passed = |at| openmodelica_wasi::monotonic_nanos() >= at;
    if *status == 0 && ALARM.get().is_some_and(passed) {
        output.push_str(&format!(
            "LOG_ERROR         | error   | {}\n",
            openmodelica_sim_meta::driver::ALARM_ABORT_ERR
        ));
        *status = -1;
    }
}

/// Call `advance` with a budget in ms until the run is over.
pub(crate) fn run_to_end(mut advance: impl FnMut(f64) -> i32) -> Result<(), String> {
    const BUDGET_MS: f64 = 100.0;
    while advance(BUDGET_MS) == 0 {
        if metamodelica::cancel::check_cancel() {
            return Err("the simulation was cancelled".to_string());
        }
    }
    Ok(())
}
