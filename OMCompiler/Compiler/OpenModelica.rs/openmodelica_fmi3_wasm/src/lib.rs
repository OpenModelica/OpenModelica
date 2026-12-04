//! Model-agnostic FMI 3.0 Model-Exchange adapter.
//!
//! Compiled once to a `wasm32-unknown-unknown` dylink side module, then linked
//! (`wit_component::Linker`, see `CodegenWasmJit::link_fmu_component`) with a
//! per-model kernel module into an `fmi:fmi3/model-exchange-fmu` component. It
//! drives the model over the shared `SimData` linear-memory block, calling the
//! model's exported equation functions.
//!
//! Value references are `CodegenFMU3`'s (the same ones in the FMU's
//! `modelDescription.xml`); the emitter embeds the vr -> `SimData` slot table in
//! the metadata blob, since that scheme cannot be derived from the layout.
//!
//! The runtime is linked in only for the shared dlmalloc allocator + `rt_*`
//! primitives + linear memory: one heap for both the model's `rt_alloc` and
//! wit-bindgen's `cabi_realloc`.

#![no_std]
// The FMI C entry points a native host reaches this state machine through are not
// in the tree yet, so what only the wasm component calls is unused there.
#![cfg_attr(not(feature = "wasm"), allow(dead_code))]

extern crate alloc;
// Linked in for its allocator, panic handler, memory and `rt_*` exports, which
// also satisfy the model's `env` imports.
#[cfg(feature = "wasm")]
extern crate openmodelica_codegen_wasm_jit_runtime;

use alloc::string::{String, ToString};
use alloc::vec;
use alloc::vec::Vec;
use core::cell::RefCell;

mod param_deps;
use param_deps::ParamDeps;

#[cfg(feature = "wasm")]
use openmodelica_sim_meta::decode;
use openmodelica_sim_meta::driver::{
    self, EventUpdate, Samples, SimEngine, dae_solve_explicit, eval_stage, event_update, run_initialization,
    set_param_overrides, set_zc_tolerance,
};
#[cfg(feature = "cs")]
use openmodelica_sim_meta::driver::{CsDefer, CsDriver, CsStep};
use openmodelica_sim_meta::{FmiVr, Layout, Neg, REAL_OFF, TIME_OFF, WTy, clock_field, omclog, simflags};

// ── Model kernel imports ─────────────────────────────────────────────────────
// `env` is the dylink convention: the Linker resolves these against the model
// library's exports, and the model's `rt_*` + memory against this adapter's.
#[cfg(feature = "wasm")]
#[link(wasm_import_module = "env")]
unsafe extern "C" {
    // The two-argument entry points, not yet guarded: a failed `assert()` in one of
    // these still traps.
    fn functionZeroCrossings(sim_data: u32, gout: u32);
    fn functionUpdateSynchronous(sim_data: u32, base_idx: u32);
    fn functionEquationsSynchronous(sim_data: u32, idx: u32);
    // `--daeMode`'s residual, exported (empty) by every model so this resolves.
    fn evaluateDAEResiduals(sim_data: u32, eval_stage: u32);
    fn om_meta_ptr() -> u32;
    fn om_meta_len() -> u32;
}

// The rest of the driver's entry points, imported only by the me_cs build, which
// also carries the model's own simulation runtime (`om:sim/simulation`). The
// emitter exports all of them from every model, so the link resolves regardless.
#[cfg(all(feature = "wasm", feature = "me", feature = "cs"))]
#[link(wasm_import_module = "env")]
unsafe extern "C" {
    fn simulate(sim_data: u32, start: f64, stop: f64, n_steps: u32) -> u32;
    #[link_name = "linearJacA$guard"]
    fn linearJacA_guard(sim_data: u32) -> u32;
    #[link_name = "linearJacB$guard"]
    fn linearJacB_guard(sim_data: u32) -> u32;
    #[link_name = "linearJacC$guard"]
    fn linearJacC_guard(sim_data: u32) -> u32;
    #[link_name = "linearJacD$guard"]
    fn linearJacD_guard(sim_data: u32) -> u32;
}

// Each entry point again, wrapped by the emitter in a `try_table` for the model-error
// tag: 1 means a failed `assert()` unwound out of it.
#[cfg(feature = "wasm")]
#[link(wasm_import_module = "env")]
unsafe extern "C" {
    #[link_name = "functionParameters$guard"]
    fn functionParameters_guard(sim_data: u32) -> u32;
    #[link_name = "functionInitStartValues$guard"]
    fn functionInitStartValues_guard(sim_data: u32) -> u32;
    #[link_name = "functionInitialEquations$guard"]
    fn functionInitialEquations_guard(sim_data: u32) -> u32;
    #[link_name = "functionInitialEquations_lambda0$guard"]
    fn functionInitialEquations_lambda0_guard(sim_data: u32) -> u32;
    #[link_name = "functionODE$guard"]
    fn functionODE_guard(sim_data: u32) -> u32;
    #[link_name = "functionAlgebraics$guard"]
    fn functionAlgebraics_guard(sim_data: u32) -> u32;
    #[link_name = "functionOutputs$guard"]
    fn functionOutputs_guard(sim_data: u32) -> u32;
    #[link_name = "functionStateSetJacobians$guard"]
    fn functionStateSetJacobians_guard(sim_data: u32) -> u32;
    #[link_name = "functionZeroCrossingsEquations$guard"]
    fn functionZeroCrossingsEquations_guard(sim_data: u32) -> u32;
    #[link_name = "functionUpdateRelations$guard"]
    fn functionUpdateRelations_guard(sim_data: u32) -> u32;
    #[link_name = "functionNextTimeEvent$guard"]
    fn functionNextTimeEvent_guard(sim_data: u32) -> u32;
    #[link_name = "functionCheckAsserts$guard"]
    fn functionCheckAsserts_guard(sim_data: u32) -> u32;
    #[link_name = "functionStoreDelayed$guard"]
    fn functionStoreDelayed_guard(sim_data: u32) -> u32;
    #[link_name = "functionInitDelay$guard"]
    fn functionInitDelay_guard(sim_data: u32) -> u32;
    #[link_name = "functionStoreSpatialDistribution$guard"]
    fn functionStoreSpatialDistribution_guard(sim_data: u32) -> u32;
    #[link_name = "functionInitSpatialDistribution$guard"]
    fn functionInitSpatialDistribution_guard(sim_data: u32) -> u32;
    #[link_name = "functionUpdateBoundParameters$guard"]
    fn functionUpdateBoundParameters_guard(sim_data: u32) -> u32;
    #[link_name = "functionUpdateTunableParameters$guard"]
    fn functionUpdateTunableParameters_guard(sim_data: u32, mask: u32) -> u32;
    #[link_name = "functionUpdateBoundVariableAttributes$guard"]
    fn functionUpdateBoundVariableAttributes_guard(sim_data: u32) -> u32;
    #[link_name = "functionRemovedInitialEquations$guard"]
    fn functionRemovedInitialEquations_guard(sim_data: u32) -> u32;
    #[link_name = "functionJacA_constantEqns$guard"]
    fn functionJacA_constantEqns_guard(sim_data: u32) -> u32;
    #[link_name = "functionJacA_column$guard"]
    fn functionJacA_column_guard(sim_data: u32) -> u32;
    #[link_name = "initSample$guard"]
    fn initSample_guard(sim_data: u32) -> u32;
    #[link_name = "functionInitSynchronous$guard"]
    fn functionInitSynchronous_guard(sim_data: u32) -> u32;
    #[link_name = "callExternalObjectDestructors$guard"]
    fn callExternalObjectDestructors_guard(sim_data: u32) -> u32;
    #[link_name = "functionDAE$guard"]
    fn functionDAE_guard(sim_data: u32) -> u32;
}

// ── Messages ─────────────────────────────────────────────────────────────────
// Two channels, as C's FMU has: `messageText` prints the `-lv` streams to stdout,
// and the `log-message` callback (`fmi3LogMessage`) carries what
// `fmu3_model_interface.c` sends through `FILTERED_LOG`.

/// The same two streams a native host already has. The crate is `no_std`, so std
/// is named explicitly.
#[cfg(not(feature = "wasm"))]
extern crate std;

#[cfg(not(feature = "wasm"))]
mod stdio {
    use std::io::Write;
    pub fn print(bytes: &[u8]) {
        let mut out = std::io::stdout();
        let _ = out.write_all(bytes);
        let _ = out.flush();
    }
}

/// The FMU's stdout, which for a component is WASI's: `fd_write` on the preview1
/// descriptor, which the adapter `CodegenWasmJit::link_fmu_component` composes in
/// bridges to `wasi:cli/stdout`.
#[cfg(feature = "wasm")]
mod stdio {
    const STDOUT: i32 = 1;
    const STDERR: i32 = 2;

    #[repr(C)]
    struct Ciovec {
        buf: *const u8,
        len: usize,
    }

    #[link(wasm_import_module = "wasi_snapshot_preview1")]
    unsafe extern "C" {
        #[link_name = "fd_write"]
        fn fd_write(fd: i32, iovs: *const Ciovec, iovs_len: usize, nwritten: *mut usize) -> i32;
    }

    fn write(fd: i32, bytes: &[u8]) {
        let mut rest = bytes;
        while !rest.is_empty() {
            let iov = Ciovec {
                buf: rest.as_ptr(),
                len: rest.len(),
            };
            let mut n = 0usize;
            let rc = unsafe { fd_write(fd, &iov, 1, &mut n) };
            if rc != 0 || n == 0 || n > rest.len() {
                return;
            }
            rest = &rest[n..];
        }
    }

    /// C's `printf` + `fflush(NULL)`: written whole and now, so it interleaves
    /// with the importer's own output in the order the two produced it.
    pub fn print(bytes: &[u8]) {
        write(STDOUT, bytes);
    }

    /// The same for fd 2, where C's `omc_assert_fmi` writes a thread-less assertion.
    pub fn stderr(bytes: &[u8]) {
        write(STDERR, bytes);
    }
}

/// C's `logCategoriesNames`, which is also what `CodegenFMU3` declares in
/// `modelDescription.xml`. `logFmi3Call` is unused: the adapter logs no call trace.
const CATEGORIES: [&str; 11] = [
    "logEvents",
    "logSingularLinearSystems",
    "logNonlinearSystems",
    "logDynamicStateSelection",
    "logStatusWarning",
    "logStatusDiscard",
    "logStatusError",
    "logStatusFatal",
    "logStatusPending",
    "logAll",
    "logFmi3Call",
];
const CAT_EVENTS: u32 = 0;
const CAT_NONLINEAR: u32 = 2;
const CAT_WARNING: u32 = 4;
const CAT_ERROR: u32 = 6;
const CAT_ALL: u32 = 9;

struct Logger {
    /// `instanceName`, which the callback reports alongside the message.
    name: String,
    /// Bit per [`CATEGORIES`] index; empty until `loggingOn`.
    cats: u32,
}

static mut LOGGER: Logger = Logger {
    name: String::new(),
    cats: 0,
};

/// The sink is a bare `fn(&str)`, so its context is a static (wasm, single-threaded).
fn logger() -> &'static mut Logger {
    unsafe { &mut *core::ptr::addr_of_mut!(LOGGER) }
}

/// A native host has no WIT callback and no stdout of its own: the FMI C layer
/// installs the importer's logger here at instantiate.
#[cfg(not(feature = "wasm"))]
static mut LOG_HOOK: Option<fn(Status, &str, &str)> = None;

/// Install the logger every `log_raw` below reaches. Called once per process by
/// the C entry points, before any instance exists.
#[cfg(not(feature = "wasm"))]
pub fn set_log_hook(f: fn(Status, &str, &str)) {
    unsafe { LOG_HOOK = Some(f) };
}

#[cfg(not(feature = "wasm"))]
fn log_raw(status: Status, cat: u32, msg: &str) {
    if let Some(f) = unsafe { LOG_HOOK } {
        f(status, CATEGORIES[cat as usize], msg.trim_end_matches('\n'));
    }
}

#[cfg(all(feature = "wasm", not(feature = "capi")))]
fn log_raw(status: Status, cat: u32, msg: &str) {
    let l = logger();
    fmi::fmi3::callbacks::log_message(&l.name, status, CATEGORIES[cat as usize], msg.trim_end_matches('\n'));
}

/// Linked as a core module there is no importer to call back into, so what the
/// component sends through `fmi3LogMessage` goes where its `-lv` streams already
/// go: the FMU's stdout, which the host captures.
#[cfg(all(feature = "wasm", feature = "capi"))]
fn log_raw(status: Status, cat: u32, msg: &str) {
    let _ = status;
    let l = logger();
    stdio::print(
        alloc::format!(
            "{}: {}: {}\n",
            l.name,
            CATEGORIES[cat as usize],
            msg.trim_end_matches('\n')
        )
        .as_bytes(),
    );
}

/// [`Engine::call1`] was asked for a model function this adapter does not import.
const UNKNOWN_MODEL_FN: &str = "fmi3-me: unknown model function";

/// A runtime/driver failure. The FMI status alone tells the importer nothing, and
/// C's FMUs report the reason through the logger, so say it before failing.
///
/// Those three have logged their own reason already (`LOG_ASSERT` / `LOG_INIT` /
/// `model terminate`), as the standalone driver's reporting also assumes.
/// A call that ends on a trap: the `assert()` behind it goes to the logger (C's
/// `omc_assert_fmi`), anything else to [`err_status`].
/// [`event_update`], where `dae` (the DAE metadata of a `--daeMode` model in ODE
/// mode) solves for `x'` and `z` after every pass of the event iteration.
fn event_update_ode(
    e: &mut dyn SimEngine,
    sim_data: u32,
    layout: &Layout,
    samples: Option<&mut Samples>,
    time: f64,
    dae: Option<&openmodelica_sim_meta::DaeInfo>,
) -> driver::Result<EventUpdate> {
    match dae {
        Some(dae) => {
            let mut solve = |e: &mut dyn SimEngine| dae_solve_explicit(e, sim_data, layout, dae);
            driver::event_update_dae(e, sim_data, layout, samples, time, Some(&mut solve))
        }
        None => event_update(e, sim_data, layout, samples, time),
    }
}

fn failed<E: SimEngine>(e: &mut E, sim_data: u32, err: &'static str) -> Status {
    if let Some(pa) = e.take_pending_assert() {
        let (info, cond) = driver::assert_info(e, &pa);
        let time = driver::read_f64(e, sim_data + TIME_OFF).unwrap_or(0.0);
        log_status_error(&driver::assert_logger_text(&info, &cond, time, pa[8] != 0));
        return Status::Error;
    }
    err_status(driver::enrich_trap(e, err))
}

/// C's "Invalid value reference": the reason a getter or setter refuses `vr`.
fn bad_vr(call: &str, vr: u32, what: &str) -> Status {
    err_status(&alloc::format!(
        "{call}: value reference {vr} is not {what} of this FMU"
    ))
}

fn err_status(msg: &str) -> Status {
    if msg != driver::ASSERT_ERR && msg != driver::INIT_FAILED_ERR && msg != driver::SOLVER_FAILED_ERR {
        fmi_log(Status::Error, CAT_ERROR, msg);
    }
    Status::Error
}

/// C's `omc_assert_fmi` for a `ModelicaError`: the logger, at error level.
fn report_ext_error(msg: &str) {
    fmi_log(Status::Error, CAT_ERROR, msg);
}

/// C's `omc_assert_fmi`, for a native host whose runtime raises the assert.
pub fn log_status_error(msg: &str) {
    fmi_log(Status::Error, CAT_ERROR, msg);
}

/// C's `omc_assert_fmi_warning`.
pub fn log_status_warning(msg: &str) {
    fmi_log(Status::Warning, CAT_WARNING, msg);
}

/// C's `omc_assert_fmi` for an assert a solver gets back: debug output.
pub fn log_solver_assert(nonlinear: bool, msg: &str) {
    fmi_log(Status::Ok, if nonlinear { CAT_NONLINEAR } else { CAT_ALL }, msg);
}

/// C's `FILTERED_LOG` / `isCategoryLogged`. FMI 3.0 forbids a call of
/// `logMessage` for a category that is not enabled, also for an error.
fn fmi_log(status: Status, cat: u32, msg: &str) {
    let cats = logger().cats;
    if cats & (1 << cat) != 0 || cats & (1 << CAT_ALL) != 0 {
        log_raw(status, cat, msg);
    }
}

/// The runtime's and driver's log lines. C's `messageText` prints every type with
/// `printf`, so they go to stdout with the stream and type in the header, not to
/// the logger.
fn log_sink(_stream: omclog::Stream, _ty: omclog::LogType, s: &str) {
    stdio::print(s.as_bytes());
}

/// One instance's logging, which [`init_logging`] and `set_debug_logging` leave
/// in the statics. A host driving several instances puts its own back before each
/// call.
#[derive(Clone)]
pub struct LogState {
    name: String,
    cats: u32,
    mask: omclog::Mask,
}

pub fn save_logging() -> LogState {
    let l = logger();
    LogState {
        name: l.name.clone(),
        cats: l.cats,
        mask: omclog::mask(),
    }
}

pub fn restore_logging(s: &LogState) {
    let l = logger();
    if l.name != s.name {
        l.name.clone_from(&s.name);
    }
    l.cats = s.cats;
    if omclog::mask() != s.mask {
        omclog::set_mask(s.mask);
    }
}

/// C's `omcInstantiate`: every category follows `loggingOn` until
/// `set-debug-logging` picks specific ones.
pub fn init_logging(name: String, logging_on: bool) {
    let l = logger();
    l.name = name;
    l.cats = if logging_on { !0 } else { 0 };
    driver::set_log_sink(log_sink);
    driver::set_ext_error_reporter(report_ext_error);
    driver::set_held_assert_reporter(log_status_error);
    driver::set_terminate_reporter(terminate_fmi);
    omclog::set_mask(omclog::FMU_STREAMS);
}

/// C's `omc_terminate_fmi`, which `fmi2Instantiate` installs: the logger, not the
/// driver's `LOG_STDOUT` notice. The importer reports the terminate itself.
fn terminate_fmi(t: &driver::TerminateInfo) {
    fmi_log(
        Status::Ok,
        CAT_EVENTS,
        &alloc::format!("{}:{}: terminate(): {}", t.file, t.span[0], t.msg),
    );
}

/// The runtime `String` behind a handle, empty for the null handle.
#[cfg(feature = "wasm")]
fn rt_string(handle: i32) -> String {
    use openmodelica_codegen_wasm_jit_runtime as rt;
    let h = handle as u32;
    if h == 0 {
        return String::new();
    }
    let len = rt::rt_str_len(h) as usize;
    let bytes = unsafe { core::slice::from_raw_parts(rt::rt_str_data(h) as *const u8, len) };
    String::from_utf8_lossy(bytes).into_owned()
}

/// C's `omc_assert_fmi_common`: the source position, then the message.
#[cfg(feature = "wasm")]
fn assert_message(msg: i32, file: i32, sline: i32) -> String {
    driver::ext_assert_message(&rt_string(file), sline, &rt_string(msg))
}

/// The `assert()`s a driver window suppressed, drained by `take_pending_warnings`.
static mut SUPPRESSED: Vec<[i32; 11]> = Vec::new();

/// The `assert()` behind the model's next trap, laid out as the host's
/// `PendingAssert`. A residual recovers from it silently; the call that ends on it
/// reports it.
static mut PENDING: Option<[i32; 10]> = None;

/// C's FMU logs the violation then `longjmp`s out of the FMI call, which returns
/// `fmi3Error` with the instance usable — so answer that the code must unwind.
/// An equation `assert()` (`cond`) is reported by the call that ends on it, in
/// [`failed`].
#[cfg(feature = "wasm")]
#[unsafe(no_mangle)]
pub extern "C" fn rt_assert(
    msg: i32,
    file: i32,
    sline: i32,
    scol: i32,
    eline: i32,
    ecol: i32,
    read_only: i32,
    cond: i32,
    initial: i32,
    sim_data: i32,
    eq: i32,
) -> i32 {
    assert_failed(
        true, msg, file, sline, scol, eline, ecol, read_only, cond, initial, sim_data, eq,
    )
}

/// `rt_assert` for a when-body, which runs only at its event: never held.
#[cfg(feature = "wasm")]
#[unsafe(no_mangle)]
pub extern "C" fn rt_assert_when(
    msg: i32,
    file: i32,
    sline: i32,
    scol: i32,
    eline: i32,
    ecol: i32,
    read_only: i32,
    cond: i32,
    initial: i32,
    sim_data: i32,
    eq: i32,
) -> i32 {
    assert_failed(
        false, msg, file, sline, scol, eline, ecol, read_only, cond, initial, sim_data, eq,
    )
}

#[cfg(feature = "wasm")]
fn assert_failed(
    holdable: bool,
    msg: i32,
    file: i32,
    sline: i32,
    scol: i32,
    eline: i32,
    ecol: i32,
    read_only: i32,
    cond: i32,
    initial: i32,
    sim_data: i32,
    eq: i32,
) -> i32 {
    if cond != 0 {
        let hold = if holdable {
            driver::assert_hold()
        } else {
            driver::AssertHold::Throw
        };
        match hold {
            driver::AssertHold::Throw => {}
            driver::AssertHold::Record => {
                unsafe {
                    SUPPRESSED.push([
                        driver::ASSERT_SUPPRESSED,
                        cond,
                        msg,
                        file,
                        sline,
                        scol,
                        eline,
                        ecol,
                        read_only,
                        initial,
                        eq,
                    ]);
                }
                return 0;
            }
            driver::AssertHold::Discard => return 0,
        }
        unsafe { PENDING = Some([msg, file, sline, scol, eline, ecol, read_only, cond, initial, eq]) };
        return 1;
    }
    fmi_log(Status::Error, CAT_ERROR, &assert_message(msg, file, sline));
    1
}

/// Warning-level assertion: non-fatal, so continue (C's `omc_assert_fmi_warning`).
#[cfg(feature = "wasm")]
#[unsafe(no_mangle)]
pub extern "C" fn rt_assert_warning(
    _cond: i32,
    msg: i32,
    file: i32,
    sline: i32,
    _scol: i32,
    _eline: i32,
    _ecol: i32,
    _read_only: i32,
    _initial: i32,
    _eq: i32,
) {
    fmi_log(Status::Warning, CAT_WARNING, &assert_message(msg, file, sline));
}

/// The `print` builtin: model output, which C sends to stdout unformatted — not a
/// `-lv` stream.
#[cfg(feature = "wasm")]
#[unsafe(no_mangle)]
pub extern "C" fn rt_print(str: i32) {
    stdio::print(rt_string(str).as_bytes());
}

/// Where the runtime's `omc_assert` writes: it has no WASI of its own.
#[cfg(feature = "wasm")]
#[unsafe(no_mangle)]
pub extern "C" fn rt_stderr_write(ptr: *const u8, len: usize) {
    let bytes = unsafe { core::slice::from_raw_parts(ptr, len) };
    stdio::stderr(bytes);
}

/// Per-row assert formatting: the FMI master steps the model instead of the emitted
/// `simulate` loop that calls this.
#[cfg(feature = "wasm")]
#[unsafe(no_mangle)]
pub extern "C" fn rt_row_asserts(_sim_data: i32, _warn: i32) -> i32 {
    0
}

/// What this component needs of its host beyond [`SimEngine`]: the two things
/// that are the *runtime's* rather than the model's. A wasm component answers
/// with the in-wasm runtime's, a native FMU with its own.
pub trait FmiHost: SimEngine {
    /// Which of the `-s`/`-nls`/... settings this build can actually honour, so a
    /// flag the export baked in but the link left out is rejected rather than
    /// quietly ignored.
    fn sim_capabilities(&self) -> simflags::Capabilities;
    /// Hand the parsed flags to the solvers. Takes `self`, because a native host's
    /// solver settings live in the `SIMULATION_INFO` its engine addresses.
    fn apply_sim_flags(&mut self, flags: &simflags::SimFlags);
    /// Release the model's `SimData` block. A native host owns it elsewhere (the
    /// region map is over `DATA`), so the default does nothing.
    fn free_sim_data(&mut self, _sim_data: u32) {}
    /// What an FMU state needs beyond `SimData`: records the model keeps where
    /// the layout does not reach (the `delay`/`spatialDistribution` histories).
    /// The string variables are here too: a slot holds a handle, not the string.
    fn opaque_state(&mut self, _sim_data: u32, _layout: &openmodelica_sim_meta::Layout) -> Vec<u8> {
        Vec::new()
    }
    /// Whether [`FmiHost::set_opaque_state`] takes `state`; changes nothing.
    fn opaque_state_fits(&mut self, _sim_data: u32, _layout: &openmodelica_sim_meta::Layout, state: &[u8]) -> bool {
        state.is_empty()
    }
    /// [`FmiHost::opaque_state`]'s inverse; `false` for bytes it did not write.
    fn set_opaque_state(&mut self, _sim_data: u32, _layout: &openmodelica_sim_meta::Layout, state: &[u8]) -> bool {
        state.is_empty()
    }
}

// ── SimEngine over the merged module's shared linear memory ──────────────────
#[cfg(feature = "wasm")]
struct Engine;

#[cfg(feature = "wasm")]
impl FmiHost for Engine {
    fn sim_capabilities(&self) -> simflags::Capabilities {
        openmodelica_codegen_wasm_jit_runtime::sim_capabilities()
    }
    fn apply_sim_flags(&mut self, flags: &simflags::SimFlags) {
        openmodelica_codegen_wasm_jit_runtime::apply_sim_flags(flags);
    }
    fn free_sim_data(&mut self, sim_data: u32) {
        openmodelica_codegen_wasm_jit_runtime::rt_free(sim_data);
    }
    /// The string variables' bytes, then the runtime's `delay`/`spatialDistribution`
    /// histories.
    fn opaque_state(&mut self, sim_data: u32, layout: &openmodelica_sim_meta::Layout) -> Vec<u8> {
        use openmodelica_codegen_wasm_jit_runtime as rt;
        let mut out = Vec::new();
        for k in 0..layout.n_str_alg() {
            let h = unsafe { *((sim_data + layout.str_off + 4 * k) as *const u32) };
            let len = if h == 0 { 0 } else { rt::rt_str_len(h) as usize };
            out.extend((len as u64).to_le_bytes());
            if len > 0 {
                out.extend(unsafe { core::slice::from_raw_parts(rt::rt_str_data(h) as *const u8, len) });
            }
        }
        let mut words = Vec::new();
        rt::delay::to_words(&mut words);
        rt::spatial::to_words(&mut words);
        out.extend(words.iter().flat_map(|w| w.to_le_bytes()));
        out
    }
    fn opaque_state_fits(&mut self, _sim_data: u32, layout: &openmodelica_sim_meta::Layout, state: &[u8]) -> bool {
        read_opaque(layout, state).is_some()
    }
    fn set_opaque_state(&mut self, sim_data: u32, layout: &openmodelica_sim_meta::Layout, state: &[u8]) -> bool {
        use openmodelica_codegen_wasm_jit_runtime as rt;
        let Some((strings, delay, spatial)) = read_opaque(layout, state) else {
            return false;
        };
        rt::delay::restore(delay);
        rt::spatial::restore(spatial);
        for (k, s) in strings.into_iter().enumerate() {
            let slot = (sim_data + layout.str_off + 4 * k as u32) as *mut u32;
            let h = rt::rt_str_new(s.len() as u32);
            unsafe {
                core::ptr::copy_nonoverlapping(s.as_ptr(), rt::rt_str_data(h) as *mut u8, s.len());
                rt::rt_release(*slot);
                *slot = h;
            }
        }
        true
    }
}

/// The string variables and histories in `state`, not applied yet; `None` if
/// [`FmiHost::opaque_state`] did not write it for this model.
#[cfg(feature = "wasm")]
#[allow(clippy::type_complexity)]
fn read_opaque<'a>(
    layout: &openmodelica_sim_meta::Layout,
    state: &'a [u8],
) -> Option<(
    Vec<&'a [u8]>,
    Option<openmodelica_sim_meta::delay::DelayState>,
    Option<openmodelica_sim_meta::spatial::SpatialState>,
)> {
    use openmodelica_codegen_wasm_jit_runtime as rt;
    let mut strings = Vec::new();
    let mut at = 0;
    for _ in 0..layout.n_str_alg() {
        let len = u64::from_le_bytes(state.get(at..at + 8)?.try_into().unwrap()) as usize;
        let end = (at + 8).checked_add(len)?;
        strings.push(state.get(at + 8..end)?);
        at = end;
    }
    let rest = &state[at..];
    if rest.len() % 8 != 0 {
        return None;
    }
    let mut words = rest.chunks_exact(8).map(|b| f64::from_le_bytes(b.try_into().unwrap()));
    let delay = rt::delay::from_words(&mut words)?;
    let spatial = rt::spatial::from_words(&mut words)?;
    words.next().is_none().then_some((strings, delay, spatial))
}

#[cfg(feature = "wasm")]
impl SimEngine for Engine {
    fn update_tunable_parameters(&mut self, sim_data: u32, mask: &[u8]) -> driver::Result<()> {
        if unsafe { functionUpdateTunableParameters_guard(sim_data, mask.as_ptr() as u32) } != 0 {
            return Err(driver::ASSERT_ERR);
        }
        Ok(())
    }
    fn read_bytes(&self, addr: u32, buf: &mut [u8]) -> driver::Result<()> {
        let src = unsafe { core::slice::from_raw_parts(addr as *const u8, buf.len()) };
        buf.copy_from_slice(src);
        Ok(())
    }
    fn write_bytes(&mut self, addr: u32, buf: &[u8]) -> driver::Result<()> {
        let dst = unsafe { core::slice::from_raw_parts_mut(addr as *mut u8, buf.len()) };
        dst.copy_from_slice(buf);
        Ok(())
    }
    fn set_string(&mut self, addr: u32, bytes: &[u8]) -> driver::Result<()> {
        openmodelica_codegen_wasm_jit_runtime::set_string_slot(addr, bytes);
        Ok(())
    }
    fn call1_raw(&mut self, name: &str, arg: u32) -> driver::Result<()> {
        let threw = unsafe {
            match name {
                "functionParameters" => functionParameters_guard(arg),
                "functionInitStartValues" => functionInitStartValues_guard(arg),
                "functionInitialEquations" => functionInitialEquations_guard(arg),
                "functionInitialEquations_lambda0" => functionInitialEquations_lambda0_guard(arg),
                "functionODE" => functionODE_guard(arg),
                "functionAlgebraics" => functionAlgebraics_guard(arg),
                "functionOutputs" => functionOutputs_guard(arg),
                "functionStateSetJacobians" => functionStateSetJacobians_guard(arg),
                "functionZeroCrossingsEquations" => functionZeroCrossingsEquations_guard(arg),
                "functionUpdateRelations" => functionUpdateRelations_guard(arg),
                "functionNextTimeEvent" => functionNextTimeEvent_guard(arg),
                "functionCheckAsserts" => functionCheckAsserts_guard(arg),
                "functionStoreDelayed" => functionStoreDelayed_guard(arg),
                "functionInitDelay" => functionInitDelay_guard(arg),
                "functionStoreSpatialDistribution" => functionStoreSpatialDistribution_guard(arg),
                "functionInitSpatialDistribution" => functionInitSpatialDistribution_guard(arg),
                "functionUpdateBoundParameters" => functionUpdateBoundParameters_guard(arg),
                "functionUpdateBoundVariableAttributes" => functionUpdateBoundVariableAttributes_guard(arg),
                "functionRemovedInitialEquations" => functionRemovedInitialEquations_guard(arg),
                "functionJacA_constantEqns" => functionJacA_constantEqns_guard(arg),
                "functionJacA_column" => functionJacA_column_guard(arg),
                "initSample" => initSample_guard(arg),
                "functionInitSynchronous" => functionInitSynchronous_guard(arg),
                "callExternalObjectDestructors" => callExternalObjectDestructors_guard(arg),
                "functionDAE" => functionDAE_guard(arg),
                #[cfg(all(feature = "me", feature = "cs"))]
                "linearJacA" => linearJacA_guard(arg),
                #[cfg(all(feature = "me", feature = "cs"))]
                "linearJacB" => linearJacB_guard(arg),
                #[cfg(all(feature = "me", feature = "cs"))]
                "linearJacC" => linearJacC_guard(arg),
                #[cfg(all(feature = "me", feature = "cs"))]
                "linearJacD" => linearJacD_guard(arg),
                _ => return Err(UNKNOWN_MODEL_FN),
            }
        };
        // The assertion was logged where it fired; the caller turns this into the
        // status the FMI call answers with, leaving the instance usable.
        if threw != 0 {
            return Err(driver::ASSERT_ERR);
        }
        Ok(())
    }

    fn call2_raw(&mut self, name: &str, a: u32, b: u32) -> driver::Result<()> {
        unsafe {
            match name {
                driver::MODEL_FN_ZC => functionZeroCrossings(a, b),
                driver::MODEL_FN_UPDATE_SYNC => functionUpdateSynchronous(a, b),
                driver::MODEL_FN_EQS_SYNC => functionEquationsSynchronous(a, b),
                driver::MODEL_FN_DAE => evaluateDAEResiduals(a, b),
                _ => return Err(UNKNOWN_MODEL_FN),
            }
        }
        Ok(())
    }
    /// A name this adapter does not import is a function the model does not have.
    fn call1_if_present_raw(&mut self, name: &str, arg: u32) -> driver::Result<()> {
        match self.call1_raw(name, arg) {
            Err(UNKNOWN_MODEL_FN) => Ok(()),
            r => r,
        }
    }
    #[cfg(all(feature = "me", feature = "cs"))]
    fn call_simulate(&mut self, s: u32, a: f64, b: f64, n: u32) -> driver::Result<u32> {
        Ok(unsafe { simulate(s, a, b, n) })
    }
    /// The FMI interfaces step the model themselves; only the simulation runtime
    /// the me_cs build carries takes the emitted `simulate` loop.
    #[cfg(not(all(feature = "me", feature = "cs")))]
    fn call_simulate(&mut self, _s: u32, _a: f64, _b: f64, _n: u32) -> driver::Result<u32> {
        Err("fmi3-me: simulate not used")
    }
    fn take_pending_assert(&mut self) -> Option<[i32; 10]> {
        unsafe { PENDING.take() }
    }
    fn take_pending_warnings(&mut self) -> Vec<[i32; 11]> {
        unsafe { core::mem::take(&mut SUPPRESSED) }
    }
    fn take_pending_reinits(&mut self) -> Vec<(u32, f64)> {
        openmodelica_codegen_wasm_jit_runtime::take_reinit_notes()
    }
    fn clean_nls_history(&mut self, time: f64) {
        openmodelica_codegen_wasm_jit_runtime::rt_nls_clean_history(time);
    }
    // The adapter, the runtime and the model kernel share one linear memory.
    fn context_addr(&mut self) -> u32 {
        openmodelica_codegen_wasm_jit_runtime::rt_context_addr()
    }
    fn spatial_history(&mut self, action: openmodelica_sim_meta::driver::SpatialHistory) -> bool {
        openmodelica_codegen_wasm_jit_runtime::spatial::rt_spatial_history(action as u32) != 0
    }

    fn error_stage_addr(&mut self) -> u32 {
        openmodelica_codegen_wasm_jit_runtime::rt_error_stage_addr()
    }
    fn no_throw_div_zero_addr(&mut self) -> u32 {
        openmodelica_codegen_wasm_jit_runtime::rt_no_throw_div_zero_addr()
    }
    // `+profiling`'s clocks: the artifact links the model and the runtime into one
    // module, so they are this module's own.
    fn prof_row(&mut self) -> u32 {
        openmodelica_codegen_wasm_jit_runtime::prof::rt_prof_row()
    }
    fn prof_dump(&mut self) -> u32 {
        openmodelica_codegen_wasm_jit_runtime::prof::rt_prof_dump()
    }
    fn prof_clear(&mut self) {
        openmodelica_codegen_wasm_jit_runtime::prof::rt_prof_clear(0);
    }
    fn prof_init(&mut self, n: u32) {
        openmodelica_codegen_wasm_jit_runtime::prof::rt_prof_init(n);
    }
}

// ── Value references ─────────────────────────────────────────────────────────
/// vr -> `SimData` slot, agreeing with the `modelDescription.xml` `CodegenFMU3`
/// generated for this FMU. The blob carries the table sorted; instantiation
/// expands it into a direct index, the value references being dense.
struct Vrs {
    by_vr: Vec<Option<FmiVr>>,
}

impl Vrs {
    fn new(table: Vec<FmiVr>) -> Self {
        let max = table.last().map_or(0, |e| e.vr as usize);
        let mut by_vr = vec![None; max + 1];
        for e in table {
            by_vr[e.vr as usize] = Some(e);
        }
        Vrs { by_vr }
    }

    /// `None` for a vr with no `SimData` slot (a String, an external object).
    fn resolve(&self, vr: u32) -> Option<FmiVr> {
        *self.by_vr.get(vr as usize)?
    }

    /// Each vr followed by the rest of its array's block.
    fn expand(&self, vrs: &[u32]) -> Vec<u32> {
        let mut out = Vec::with_capacity(vrs.len());
        for &vr in vrs {
            let len = self.resolve(vr).map_or(1, |e| e.len.max(1));
            out.extend(vr..vr + len);
        }
        out
    }
}

// ── Instance state ───────────────────────────────────────────────────────────
/// C's `ModelState`, as far as the component acts on it.
#[derive(Clone, Copy, PartialEq)]
enum Mode {
    Instantiated,
    Init,
    Ready,
    /// Exit-initialization-mode failed: FMI 2.0's error state, FMI 3.0's
    /// Terminated. Only the getters, the FMU state functions and reset remain.
    Failed,
}

/// What one Event Mode update did (see `MeState::run_event_update`).
struct Updated {
    up: EventUpdate,
    next: Option<f64>,
    reselected: bool,
    ticked: bool,
    /// A sample or clock fired: an event whatever the discrete variables did.
    fired: bool,
    /// A tunable parameter changed, and with it maybe a nominal.
    tunable: bool,
}

struct MeState<E: FmiHost + 'static> {
    /// The model this instance drives. A wasm component's is a ZST over its own
    /// linear memory; a native FMU's owns the `DATA` the generated C was handed.
    engine: E,
    sim_data: u32,
    layout: Layout,
    /// The whole metadata blob: the start state comes from it at instantiate, and
    /// CS builds its driver from the solver settings, state sets and sparsity.
    meta: openmodelica_sim_meta::SimMeta,
    /// The DefaultExperiment tolerance; `meta.tolerance` holds the master's.
    exp_tolerance: f64,
    /// Built on exit-initialization-mode, once the model is initialized.
    #[cfg(feature = "cs")]
    cs: Option<CsDriver>,
    /// `eventModeUsed` from instantiation: `do-step` stops at and reports each event
    /// for the master, rather than handling it internally.
    /// FMI's `eventModeUsed`/`earlyReturnAllowed`, folded into who resolves an
    /// event and where the step may stop.
    #[cfg(feature = "cs")]
    defer: openmodelica_sim_meta::driver::CsDefer,
    vrs: Vrs,
    mode: Mode,
    /// C's `model_state_me_continuous_time_mode`.
    continuous_time: bool,
    /// fmi-ls-dae: the `EnableDAEParameter` structural parameter's value reference (0 when
    /// the model has no DAE formulation), whether it is set, and whether the
    /// importer is in Configuration Mode, the only place it may be set.
    dae_enable_vr: u32,
    dae_mode: bool,
    configuring: bool,
    /// Set when the embedded solver has just left consistent derivatives and
    /// algebraic unknowns behind, so the refresh below need not solve for them
    /// again. Only a Co-Simulation step can promise that; any set clears it.
    dae_current: bool,
    /// C's `_need_update`, consumed by `update_if_needed`.
    need_update: bool,
    /// C's `_step_event`: a discrete input changed since the last event update.
    step_event: bool,
    /// `set-input-derivatives`: the first-order derivative of each Real input slot,
    /// which `do-step` extrapolates the input with, as C's `fmi2DoStep` does.
    #[cfg(feature = "cs")]
    input_ders: Vec<(u32, f64)>,
    /// The destructors ran (`fmi3Terminate`); free must not run them again.
    terminated: bool,
    /// Event Mode, where asserts are live.
    event_mode: bool,
    /// A violated `assert()`, held for `completed_integrator_step` to make an event.
    assert_held: bool,
    /// One held violation is logged per continuous-time stretch: the master
    /// evaluates the same point many times and only an event settles it.
    assert_logged: bool,
    /// Every set made before Initialization Mode is left, applied by
    /// `run_initialization`: states as start overrides (see `FmiVr::start_off`),
    /// everything else as parameters. C's `setReal` writes the `start` attribute
    /// in both states, and `fmi2EnterInitializationMode` snapshots the live values
    /// into it, so a set made before Initialization Mode counts too.
    init_overrides: Vec<(u32, WTy, f64)>,
    init_start_overrides: Vec<(u32, WTy, f64)>,
    /// String parameter sets, applied after `run_initialization` so init equations
    /// don't clobber them (cf `init_overrides`).
    init_string_overrides: Vec<(u32, String)>,
    /// The stop time of `fmi3EnterInitializationMode`: a step must not end after it.
    stop_time: Option<f64>,
    /// The ODE Jacobian for the point the model holds, and whether it is still
    /// the point it was assembled at.
    jacobian_cache: Vec<f64>,
    jacobian_valid: bool,
    /// C's `stateSetData`, seeded by the initial solve.
    dss: driver::StateSelection,
    /// Sample schedule, loaded once the model's `initSample` has run.
    samples: Option<Samples>,
    /// Synchronous clocks (C's `initSynchronous`), for a model that has any.
    sync: Option<openmodelica_sim_meta::sync::Sync>,
    tunable: Tunable,
}

/// The parameter dependencies and what the importer set, per slot (see
/// [`param_deps`]). Without dependencies every set is allowed and nothing is
/// updated.
struct Tunable {
    deps: Option<ParamDeps>,
    /// Tunable parameters set since the last update, and what depends on them.
    dirty: Vec<u8>,
    /// Set before Initialization Mode was left.
    set_before_init: Vec<u8>,
    pending: bool,
    /// An update ran that the next event update has not followed yet.
    applied: bool,
}

impl Tunable {
    fn new(meta: &openmodelica_sim_meta::SimMeta) -> Option<Self> {
        let deps = match meta.param_deps.is_empty() {
            true => None,
            false => ParamDeps::parse(&meta.param_deps, param_deps::n_slots(&meta.layout))?,
        };
        let n = deps.as_ref().map_or(0, ParamDeps::n_slots);
        Some(Tunable {
            deps,
            dirty: vec![0; n],
            set_before_init: vec![0; n],
            pending: false,
            applied: false,
        })
    }

    /// Calculate again what the tunable parameters reach, min, max and nominal too.
    fn mark_all_tunable(&mut self) {
        let Some(deps) = &self.deps else {
            return;
        };
        for (s, d) in self.dirty.iter_mut().enumerate() {
            *d = (deps.flags(s as u32) & param_deps::TUNABLE != 0) as u8;
        }
        self.pending = true;
    }

    fn reset(&mut self) {
        self.dirty.fill(0);
        self.set_before_init.fill(0);
        self.pending = false;
        self.applied = false;
    }

    /// The slots that keep their current values in `set_fmu_state`: the ones set
    /// before Initialization Mode was left and what is calculated from them.
    fn kept(&self) -> Option<Vec<u8>> {
        let deps = self.deps.as_ref()?;
        let mut keep = self.set_before_init.clone();
        let mut mask = vec![0u8; deps.n_eqs()];
        deps.select(&mut keep, &mut mask);
        Some(keep)
    }
}

impl<E: FmiHost + 'static> MeState<E> {
    /// C's `invalidState` for its error state.
    fn refuse_failed(&self, call: &str) -> Result<(), Status> {
        if self.mode == Mode::Failed {
            return Err(err_status(&alloc::format!("{call}: not allowed after an error")));
        }
        Ok(())
    }

    /// C's `recordSet`: whether FMI lets the importer set the variable at `off`
    /// now, recording the write for the update and for `set_fmu_state`.
    fn check_set(&mut self, call: &str, vr: u32, off: u32) -> Result<(), Status> {
        use param_deps::{CONTINUOUS, INITIAL_APPROX, INITIAL_EXACT, INPUT, TUNABLE};
        self.refuse_failed(call)?;
        let Some(deps) = &self.tunable.deps else {
            return Ok(());
        };
        let slot = param_deps::slot_of(&self.layout, off);
        let f = slot.map_or(0, |s| deps.flags(s));
        // fmi-ls-dae: the importer solves for the algebraic variables and sets them.
        let dae_unknown = self.dae_mode && slot.is_some_and(|s| s % 8 == 0) && !param_deps::is_param(&self.layout, off);
        // FMI 2.0.1 and later, and FMI 3.0.2: also a continuous-time state may be set in
        // Continuous-Time Mode. The states come first among the Reals.
        let state = off >= REAL_OFF && (off - REAL_OFF) / 8 < self.layout.n_states;
        // FMI 3.0 2.4.7: with Event Mode, only Event Mode changes discrete inputs and
        // tunable parameters.
        #[cfg(feature = "cs")]
        let step_mode = self.defer != CsDefer::None && !self.event_mode;
        #[cfg(not(feature = "cs"))]
        let step_mode = false;
        let ok = match self.mode {
            Mode::Instantiated => f & (INITIAL_EXACT | INITIAL_APPROX | INPUT) != 0,
            Mode::Init => f & (INITIAL_EXACT | INPUT) != 0,
            Mode::Ready if dae_unknown => true,
            Mode::Ready if self.continuous_time => state || (f & INPUT != 0 && f & CONTINUOUS != 0),
            Mode::Ready if step_mode => f & INPUT != 0 && f & CONTINUOUS != 0,
            Mode::Ready => f & (INPUT | TUNABLE) != 0,
            Mode::Failed => false,
        };
        let Some(s) = slot.filter(|_| ok) else {
            return Err(bad_vr(call, vr, "a variable that can be set now"));
        };
        let t = &mut self.tunable;
        if self.mode != Mode::Ready {
            if param_deps::is_param(&self.layout, off) {
                t.set_before_init[s as usize] = 1;
            }
        } else if f & TUNABLE != 0 {
            t.dirty[s as usize] = 1;
            t.pending = true;
        }
        Ok(())
    }

    /// C's `noteStepModeChange`: without Event Mode, a discrete input or tunable
    /// parameter that changes at a communication point is an event the FMU handles,
    /// a changed continuous input is not (FMI 3.0 2.4.7 and 4.1.1). With Event Mode
    /// only Event Mode may change them. This assumes no set during a step: revisit
    /// it if the FMU ever declares `providesIntermediateUpdate="true"`. The discrete
    /// Reals come last.
    fn note_change(&mut self, off: u32) {
        let l = &self.layout;
        let continuous = off >= l.real_off
            && off < l.rparam_off
            && self.meta.soti.checked_reals.get(((off - l.real_off) / 8) as usize) == Some(&false);
        if !continuous {
            self.step_event = true;
        }
    }

    /// C's `applyTunableParameters`: the parameter equations that depend on the
    /// tunable parameters set since the last update. True if any was set.
    fn apply_tunable(&mut self) -> driver::Result<bool> {
        let MeState {
            tunable:
                Tunable {
                    deps: Some(deps),
                    dirty,
                    pending,
                    applied,
                    ..
                },
            ..
        } = self
        else {
            return Ok(false);
        };
        if !core::mem::take(pending) {
            return Ok(false);
        }
        *applied = true;
        let mut mask = vec![0u8; deps.n_eqs()];
        let n = deps.select(dirty, &mut mask);
        dirty.fill(0);
        self.jacobian_valid = false;
        if n > 0 {
            self.engine.update_tunable_parameters(self.sim_data, &mask)?;
        }
        Ok(true)
    }

    /// The time-event schedule outside `SimData`, whichever of the ME state and
    /// the CS driver holds it.
    fn schedule_words(&self) -> Vec<f64> {
        #[cfg(feature = "cs")]
        if let Some(d) = &self.cs {
            return d.schedule_words();
        }
        openmodelica_sim_meta::driver::schedule_words(self.samples.as_ref(), self.sync.as_ref())
    }

    fn set_schedule_words(&mut self, w: &[f64]) -> bool {
        #[cfg(feature = "cs")]
        if let Some(d) = &mut self.cs {
            return d.set_schedule_words(w);
        }
        openmodelica_sim_meta::driver::set_schedule_words(self.samples.as_mut(), self.sync.as_mut(), w)
    }

    fn schedule_words_fit(&self, w: &[f64]) -> bool {
        #[cfg(feature = "cs")]
        if let Some(d) = &self.cs {
            return d.schedule_words_fit(w);
        }
        openmodelica_sim_meta::driver::schedule_words_fit(self.sync.as_ref(), w)
    }

    /// The parts of an FMU state: `SimData`, the engine's opaque bytes and the
    /// schedule. `None`, with nothing changed, if `state` does not fit this
    /// instance.
    fn split_fmu_state<'a>(&mut self, state: &'a [u8]) -> Option<(&'a [u8], &'a [u8], Vec<f64>)> {
        let n = state.len();
        let word = |k: usize| {
            n.checked_sub(24 - 8 * k)
                .and_then(|at| state.get(at..at + 8))
                .map(|b| u64::from_le_bytes(b.try_into().unwrap()) as usize)
        };
        let (n_opaque, n_schedule, flat) = (word(0)?, word(1)?, word(2)?);
        if flat != self.layout.total as usize
            || n_schedule % 8 != 0
            || flat.checked_add(n_opaque)?.checked_add(n_schedule)? != n - 24
        {
            return None;
        }
        let opaque = &state[flat..flat + n_opaque];
        let schedule: Vec<f64> = state[flat + n_opaque..n - 24]
            .chunks_exact(8)
            .map(|b| f64::from_le_bytes(b.try_into().unwrap()))
            .collect();
        let (sim_data, layout) = (self.sim_data, self.layout);
        (self.engine.opaque_state_fits(sim_data, &layout, opaque) && self.schedule_words_fit(&schedule)).then_some((
            &state[..flat],
            opaque,
            schedule,
        ))
    }

    /// The base clock a Clock value reference names: they sit just before `time`'s.
    fn clock_index(&self, vr: u32) -> Option<u32> {
        let time_vr = self
            .vrs
            .by_vr
            .iter()
            .position(|e| e.is_some_and(|e| e.off == TIME_OFF))? as u32;
        let first = time_vr.checked_sub(self.layout.n_base_clocks)?;
        (vr >= first && vr < time_vr).then(|| vr - first)
    }
    fn clock_indices(&self, call: &str, vrs: &[u32]) -> Result<Vec<u32>, Status> {
        vrs.iter()
            .map(|&vr| self.clock_index(vr).ok_or_else(|| bad_vr(call, vr, "a Clock")))
            .collect()
    }
    fn read_f64(&self, off: u32) -> f64 {
        driver::read_f64(&self.engine, self.sim_data + off).unwrap_or(0.0)
    }
    fn write_f64(&mut self, off: u32, v: f64) {
        let e = &mut self.engine;
        let _ = driver::write_f64(&mut *e, self.sim_data + off, v);
    }
    fn read_i32(&self, off: u32) -> i32 {
        driver::read_i32(&self.engine, self.sim_data + off).unwrap_or(0)
    }
    fn write_i32(&mut self, off: u32, v: i32) {
        let e = &mut self.engine;
        let _ = e.write_bytes(self.sim_data + off, &v.to_le_bytes());
    }
    /// Read the runtime `String` referenced by the i32 handle in slot `off`.
    fn read_string(&self, off: u32) -> String {
        self.engine.string_at(self.sim_data + off).unwrap_or_default()
    }
    /// Store `s` as a fresh runtime `String` handle in slot `off`, releasing the
    /// handle it replaces (a no-op on the null handle).
    fn write_string(&mut self, off: u32, s: &str) {
        let (sim_data, bytes) = (self.sim_data, s.as_bytes());
        let _ = self.engine.set_string(sim_data + off, bytes);
    }
    /// C's `fmi2Instantiate`/`fmi2Reset`: the `start` attributes, readable before
    /// the importer leaves Initialization Mode. A failure here is left to the
    /// initial solve, which is where it is reported.
    /// C's `callExternalObjectDestructors`, once: `fmi3Terminate` runs it, else
    /// `fmi3FreeInstance`/`fmi3Reset`.
    fn destruct_external_objects(&mut self) {
        if self.terminated {
            return;
        }
        self.terminated = true;
        let _ = self
            .engine
            .call1_if_present("callExternalObjectDestructors", self.sim_data);
    }

    /// The driver's override store is per process: load this instance's sets, which
    /// a reset has cleared, or the previous run's overrides land in the start values.
    fn seed_start_state(&mut self) {
        set_param_overrides(
            self.init_overrides.clone(),
            self.init_start_overrides.clone(),
            Vec::new(),
        );
        let e = &mut self.engine;
        let _ = driver::seed_start_state(&mut *e, self.sim_data, &self.meta);
    }

    /// `functionOutputs`, not `functionAlgebraics`: a getter runs no discrete update.
    ///
    /// A `--daeMode` model has neither: its continuous equations are the residual
    /// `F(t, x, x', z) = 0`. In DAE mode the importer has set `x'` and `z` and reads
    /// `F` back; in ODE mode the model owes it `x'` and `z`, solved for here.
    fn eval(&mut self) -> driver::Result<()> {
        let e = &mut self.engine;
        if self.layout.compiled_dae_mode {
            if self.layout.dae_mode() && !self.dae_mode && !self.dae_current {
                let dae = self
                    .meta
                    .dae
                    .as_ref()
                    .ok_or("fmi3: DAE-mode model without DAE metadata")?;
                dae_solve_explicit(&mut *e, self.sim_data, &self.layout, dae)?;
            }
            return e.call2(
                driver::MODEL_FN_DAE,
                self.sim_data,
                eval_stage::DYNAMIC | eval_stage::ALGEBRAIC,
            );
        }
        e.call1("functionODE", self.sim_data)?;
        e.call1("functionOutputs", self.sim_data)
    }

    /// `functionODE` for the derivatives and the event indicators: a `--daeMode`
    /// model has no such partial evaluation, so it evaluates whole.
    fn eval_ode(&mut self) -> Result<(), Status> {
        if self.layout.compiled_dae_mode {
            return self.update_if_needed();
        }
        self.evaluate(|m| {
            let sd = m.sim_data;
            m.engine.call1("functionODE", sd)
        })
    }

    /// C's try block around one FMI call: a model error or an unsolved nonlinear
    /// system is the master's to retry in Continuous Time Mode (`fmi3Discard`,
    /// C's `IRES = -1`) and fails the call anywhere else.
    ///
    /// Outside Initialization and Event Mode a violated `assert()` is held instead
    /// (C's `noThrowAsserts`; an FMU cannot tell an accepted point from a trial) and
    /// `completed_integrator_step` asks for Event Mode, which evaluates live: the
    /// event settles it, or it fails there.
    fn evaluate(&mut self, f: impl FnOnce(&mut Self) -> driver::Result<()>) -> Result<(), Status> {
        self.write_i32(self.layout.nls_fail_off, 0);
        let region = self
            .continuous_time
            .then(|| driver::open_fmi_call_region(&mut self.engine));
        let hold = self.mode != Mode::Init && !self.event_mode;
        if hold {
            driver::set_assert_quiet(self.assert_logged);
            driver::open_assert_window();
        }
        let run = f(self);
        if hold {
            driver::set_assert_quiet(false);
            let held = driver::take_suppressed_assert(&mut self.engine, self.sim_data, !self.assert_logged)
                .map_err(err_status)?;
            self.assert_held |= held;
            self.assert_logged |= held;
        }
        let absorbed = region.is_some_and(|save| driver::close_fmi_call_region(&mut self.engine, save));
        let unsolved = driver::take_nls_failure(&mut self.engine, self.sim_data, &self.layout);
        run.map_err(|err| failed(&mut self.engine, self.sim_data, err))?;
        if absorbed || unsolved {
            return Err(if self.continuous_time {
                Status::Discard
            } else {
                Status::Error
            });
        }
        Ok(())
    }

    /// The state a value reference reads, when it is one of the continuous
    /// states (or one of their derivatives): `SimData` keeps the states first
    /// and their derivatives right after.
    fn state_index(&self, vr: u32) -> Option<usize> {
        let off = self.vrs.resolve(vr).filter(|v| v.negate == Neg::None)?.off;
        let i = off.checked_sub(REAL_OFF)? / 8;
        (i < self.layout.n_states).then_some(i as usize)
    }

    fn derivative_index(&self, vr: u32) -> Option<usize> {
        let off = self.vrs.resolve(vr).filter(|v| v.negate == Neg::None)?.off;
        let i = off.checked_sub(REAL_OFF)? / 8;
        (i >= self.layout.n_states && i < 2 * self.layout.n_states).then_some((i - self.layout.n_states) as usize)
    }

    /// The ODE Jacobian at the point the model currently holds, column-major.
    /// Assembled once per point: the states and the time both invalidate it, so
    /// a master asking for one seed after another pays for a single assembly.
    fn jacobian(&mut self, n: usize) -> Result<&[f64], Status> {
        if self.jacobian_valid {
            return Ok(&self.jacobian_cache);
        }
        let jac = self.meta.jac_a.as_ref().ok_or(Status::Error)?;
        if jac.sym.is_none() || jac.n as usize != n {
            return Err(Status::Error);
        }
        self.jacobian_cache.clear();
        self.jacobian_cache.resize(n * n, 0.0);
        let e = &mut self.engine;
        let matrix = &mut self.jacobian_cache;
        driver::eval_sym_jacobian(&mut *e, self.sim_data, jac, 0, true, &mut |row, col, _, v| {
            matrix[col * n + row] = v;
        })
        .map_err(|_| Status::Error)?;
        self.jacobian_valid = true;
        Ok(&self.jacobian_cache)
    }

    /// C's `updateIfNeeded`. In Initialization Mode the update is the initial
    /// solve, with the sets made so far as start values.
    fn update_if_needed(&mut self) -> Result<(), Status> {
        // Instantiated has start values only: nothing is evaluated before
        // initialization, nor after it failed.
        if !self.need_update || matches!(self.mode, Mode::Instantiated | Mode::Failed) {
            return Ok(());
        }
        // The point moved, so a Jacobian assembled at the old one is stale.
        self.jacobian_valid = false;
        if self.mode == Mode::Init {
            if let Err(err) = self.run_init() {
                return Err(failed(&mut self.engine, self.sim_data, err));
            }
        } else {
            self.evaluate(|m| {
                m.apply_tunable()?;
                m.eval()
            })?;
        }
        self.need_update = false;
        Ok(())
    }

    /// The event update at `time`: C's `simulationUpdate` order — the timers, then the
    /// event, then the timers again for an event clock — with the CS driver ordering
    /// its own schedule where it owns one.
    fn run_event_update(&mut self, time: f64) -> driver::Result<Updated> {
        self.step_event = false;
        self.apply_tunable()?;
        let tunable = core::mem::take(&mut self.tunable.applied);
        let (sim_data, layout) = (self.sim_data, self.layout);
        let mut ticked = false;
        #[cfg(feature = "cs")]
        let cs_owns_clocks = self.cs.is_some();
        #[cfg(not(feature = "cs"))]
        let cs_owns_clocks = false;
        if layout.has_spatial_distribution && !cs_owns_clocks {
            self.write_i32(layout.rel_fresh_off, 0);
            self.eval()?;
            driver::commit_spatial(&mut self.engine, sim_data)?;
        }
        let sample_due = self
            .samples
            .as_ref()
            .is_some_and(|s| s.next_time() <= time + driver::SAMPLE_EPS);
        if !cs_owns_clocks
            && self
                .sync
                .as_ref()
                .is_some_and(|s| s.next_time() <= time + openmodelica_sim_meta::sync::SYNC_EPS)
        {
            let mut sync = self.sync.take().expect("checked");
            self.write_i32(layout.rel_fresh_off, 0);
            let r = driver::eval_continuous(&mut self.engine, sim_data, &layout)
                .and_then(|()| driver::fmi_handle_timers(&mut self.engine, &mut sync, &self.meta, sim_data, time));
            self.sync = Some(sync);
            ticked = r?;
        }

        // ODE mode of a `--daeMode` model: `x'` and `z` come from the explicit solve,
        // so every pass of the event iteration ends with one, as C's
        // `fmuDAEModeEventUpdate` (and `ida_event_update` for IDA) has it. A when
        // condition on `z` that the event changes then fires in the same event. In
        // DAE mode the importer owns them.
        let dae_ode = if layout.compiled_dae_mode && layout.dae_mode() && !self.dae_mode {
            self.meta.dae.as_ref()
        } else {
            None
        };

        // The CS driver owns the instance's clock schedule and fires the timers
        // itself, so `fmi_handle_timers` below must not fire them a second time.
        #[cfg(feature = "cs")]
        let (up, clocks_handled, fired) = if let MeState { cs: Some(d), meta, .. } = self {
            // Route through the driver so its sample and clock schedules advance in
            // step with the integrator (see `CsDriver::do_event_update`).
            let due = d.time_event_due(time);
            (d.do_event_update(&mut self.engine, meta, time)?, true, due)
        } else {
            (
                event_update_ode(
                    &mut self.engine,
                    sim_data,
                    &layout,
                    self.samples.as_mut(),
                    time,
                    dae_ode,
                )?,
                false,
                sample_due,
            )
        };
        #[cfg(not(feature = "cs"))]
        let (up, clocks_handled, fired) = (
            event_update_ode(
                &mut self.engine,
                sim_data,
                &layout,
                self.samples.as_mut(),
                time,
                dae_ode,
            )?,
            false,
            sample_due,
        );

        // C's `discreteCall = 0` at the end of `functionDAE`: left in event mode, every
        // later evaluation restores the relations and hides the next crossing.
        self.write_i32(layout.rel_fresh_off, 0);

        // After the discrete update, as `perform_simulation` has it rather than before
        // it as C's FMU export does: the state-set Jacobian is worth no more than the
        // point it is evaluated at.
        let reselected = self.dss.reselect(&mut self.engine, sim_data, &self.meta)?;
        if reselected {
            self.need_update = true;
            self.dae_current = false;
        }

        // The event clocks the update fired; the earliest of the next sample and
        // the next activation.
        let mut next = up.next_event_time;
        if !clocks_handled {
            if let Some(mut sync) = self.sync.take() {
                let r = driver::fmi_handle_timers(&mut self.engine, &mut sync, &self.meta, sim_data, time);
                let tc = sync.next_time();
                self.sync = Some(sync);
                ticked |= r?;
                if tc.is_finite() {
                    next = Some(next.map_or(tc, |n: f64| n.min(tc)));
                }
            }
        }
        if layout.has_spatial_distribution && !cs_owns_clocks {
            self.eval()?;
            driver::commit_spatial(&mut self.engine, sim_data)?;
        }
        Ok(Updated {
            up,
            next,
            reselected,
            ticked,
            fired: fired || ticked,
            tunable,
        })
    }

    /// C's `initialization()` up to the initial system, with the sets made so far:
    /// the bound parameters and variable attributes, without a solve.
    fn seed_bound_values(&mut self) -> Result<(), Status> {
        set_param_overrides(
            self.init_overrides.clone(),
            self.init_start_overrides.clone(),
            Vec::new(),
        );
        let start_time = self.read_f64(TIME_OFF);
        if let Err(err) =
            driver::run_initialization_bound_values(&mut self.engine, self.sim_data, &self.layout, &[], start_time)
        {
            return Err(failed(&mut self.engine, self.sim_data, err));
        }
        Ok(())
    }

    /// C's `initialization()`, repeatable: the overrides stay, so the importer can
    /// keep setting and get a fresh solve each time.
    fn run_init(&mut self) -> driver::Result<()> {
        set_param_overrides(
            self.init_overrides.clone(),
            self.init_start_overrides.clone(),
            Vec::new(),
        );
        let start_time = self.read_f64(TIME_OFF);
        // No `-csvInput` on the FMI path: the importer drives the inputs.
        driver::install_event_dump(&self.meta);
        self.dss = run_initialization(
            &mut self.engine,
            self.sim_data,
            &self.layout,
            &[],
            start_time,
            &self.meta.state_sets,
        )?;
        // C's `initializeModel` runs `initSynchronous` too.
        if !self.meta.clocks.is_empty() {
            let mut sync = openmodelica_sim_meta::sync::Sync::new(&mut self.engine, &self.meta, self.sim_data)?;
            sync.take_fired(&mut self.engine, start_time)?;
            self.sync = Some(sync);
        }
        // After the init equations, so they land in the slots last.
        for (off, val) in core::mem::take(&mut self.init_string_overrides) {
            self.write_string(off, &val);
        }
        Ok(())
    }

    /// C's `setReal` writing the `start` attribute. Last write per slot wins, so a
    /// master iterating an algebraic loop does not grow the list.
    fn record_override(&mut self, off: u32, wty: WTy, val: f64, is_start: bool) {
        let list = if is_start {
            &mut self.init_start_overrides
        } else {
            &mut self.init_overrides
        };
        match list.iter_mut().find(|(o, _, _)| *o == off) {
            Some(e) => e.2 = val,
            None => list.push((off, wty, val)),
        }
    }
}

// ── WIT bindings ────────────────────────────────────────────────────────────
// One crate, three FMU types selected by the `me`/`cs` features: `me` → Model
// Exchange, `cs` → Co-Simulation, both → a single me_cs component. All builds
// share the state, the vr table and the 54 common resource methods.
#[cfg(all(feature = "wasm", feature = "me", not(feature = "cs")))]
wit_bindgen::generate!({
    world: "model-exchange-fmu",
    path: "wit",
    std_feature,
});
#[cfg(all(feature = "wasm", feature = "cs", not(feature = "me")))]
wit_bindgen::generate!({
    world: "co-simulation-fmu",
    path: "wit",
    std_feature,
});
#[cfg(all(feature = "wasm", feature = "me", feature = "cs"))]
wit_bindgen::generate!({
    world: "model-exchange-and-co-simulation-fmu",
    path: "wit",
    std_feature,
    // The OpenModelica interfaces are ours; the FMI ones come from the world's
    // own package.
    with: { "om:sim/simulation@0.1.0": generate, "om:ext/native@0.1.0": generate },
});

#[cfg(all(feature = "wasm", feature = "cs"))]
use exports::fmi::fmi3::co_simulation::{
    CoSimulationInstance, DoStepResult, Guest as CsGuest, GuestCoSimulationInstance,
};
#[cfg(feature = "wasm")]
use exports::fmi::fmi3::common::Guest as CommonGuest;
#[cfg(all(feature = "wasm", feature = "me"))]
use exports::fmi::fmi3::model_exchange::{
    CompletedStepResult, Guest as MeGuest, GuestModelExchangeInstance, ModelExchangeInstance,
};
// The shared types (`use types.{…}` in both interfaces) are one type; import them
// from whichever interface this build exports, preferring model-exchange.
#[cfg(all(feature = "wasm", feature = "cs", not(feature = "me")))]
use exports::fmi::fmi3::co_simulation::{
    DiscreteStatesInfo, IntervalFraction, IntervalQualifier, Status, VariableDependency,
};
#[cfg(all(feature = "wasm", feature = "me"))]
use exports::fmi::fmi3::model_exchange::{
    DiscreteStatesInfo, IntervalFraction, IntervalQualifier, Status, VariableDependency,
};

/// The seven types the state machine names, which a wasm build gets from
/// `wit_bindgen::generate!`. Mirrors `wit/fmi3-types.wit`,
/// `wit/fmi3-model-exchange.wit` and `wit/fmi3-co-simulation.wit`; the FMI C API
/// over this crate converts them to the standard's own enums and out-parameters.
#[cfg(not(feature = "wasm"))]
pub mod fmi_types {
    #[derive(Clone, Copy, PartialEq, Eq, Debug)]
    pub enum Status {
        Ok,
        Warning,
        Discard,
        Error,
        Fatal,
    }

    #[derive(Clone, Copy, PartialEq, Eq, Debug)]
    pub enum IntervalQualifier {
        IntervalNotYetKnown,
        IntervalUnchanged,
        IntervalChanged,
    }

    #[derive(Clone, Copy, Debug)]
    pub struct IntervalFraction {
        pub counter: u64,
        pub resolution: u64,
    }

    #[derive(Clone, Copy, Debug)]
    pub struct VariableDependency {
        pub dependent: u32,
        pub element: u64,
        pub independent: u32,
        pub kind: u8,
    }

    #[derive(Clone, Copy, Debug)]
    pub struct DiscreteStatesInfo {
        pub new_discrete_states_needed: bool,
        pub terminate_simulation: bool,
        pub nominals_of_continuous_states_changed: bool,
        pub values_of_continuous_states_changed: bool,
        pub next_event_time_defined: bool,
        pub next_event_time: f64,
    }

    #[derive(Clone, Copy, Debug)]
    pub struct CompletedStepResult {
        pub enter_event_mode: bool,
        pub terminate_simulation: bool,
    }

    #[derive(Clone, Copy, Debug)]
    pub struct DoStepResult {
        pub last_successful_time: f64,
        pub event_handling_needed: bool,
        pub terminate_simulation: bool,
        pub early_return: bool,
    }
}
#[cfg(not(feature = "wasm"))]
#[allow(unused_imports)]
use fmi_types::{
    CompletedStepResult, DiscreteStatesInfo, DoStepResult, IntervalFraction, IntervalQualifier, Status,
    VariableDependency,
};

/// This crate's own instantiation: the wasm component's engine.
#[cfg(feature = "wasm")]
pub type WasmInstance = Instance<Engine>;

pub struct Instance<E: FmiHost + 'static> {
    st: RefCell<MeState<E>>,
}

impl<E: FmiHost + 'static> Instance<E> {
    /// `fmi3FreeInstance`: the destructors unless `fmi3Terminate` ran them, then
    /// the model's memory.
    pub fn free(self) {
        let mut st = self.st.into_inner();
        st.destruct_external_objects();
        #[cfg(feature = "cs")]
        drop(st.cs.take());
        let sim_data = st.sim_data;
        st.engine.free_sim_data(sim_data);
    }
}

/// Allocate and zero the model's `SimData` and build the instance state. Shared by
/// both worlds' instantiate.
/// The simulation flags the export hard-coded into the metadata. The export linked
/// exactly the libraries these reach, so a rejection here means the two disagree and
/// the instance must not come up quietly using another solver.
fn apply_baked_solver_flags<H: FmiHost>(host: &mut H, flags: &str) -> Option<()> {
    if flags.is_empty() {
        return Some(());
    }
    let argv: Vec<String> = core::iter::once("model".to_string())
        .chain(flags.split_whitespace().map(str::to_string))
        .collect();
    // An FMU writes no result file; `-variableFilter` is the importer's.
    let cap = simflags::Capabilities {
        variable_filter: true,
        ..host.sim_capabilities()
    };
    let parsed = simflags::parse(&argv)
        .and_then(|f| {
            simflags::check(&f, cap)?;
            Ok(f)
        })
        .map_err(|e| omclog::error!(omclog::ASSERT, false, "this FMU was exported with `{flags}`: {e}"))
        .ok()?;
    host.apply_sim_flags(&parsed);
    simflags::print_notices(&parsed);
    let streams = parsed.log_mask & !omclog::ALWAYS_ON;
    simflags::set_flags(parsed);
    omclog::set_mask(omclog::FMU_STREAMS | streams);
    Some(())
}

#[cfg(feature = "wasm")]
fn new_state() -> Option<MeState<Engine>> {
    #[allow(unused_mut)]
    let mut meta = read_meta();
    let layout = meta.layout;
    if layout.total == 0 {
        return None;
    }
    // From the model's own DefaultExperiment, as in C's FMU.
    openmodelica_codegen_wasm_jit_runtime::rt_set_step_size(meta.step_size());
    let mut engine = Engine;
    apply_baked_solver_flags(&mut engine, &meta.fmi_solver_flags)?;
    let sim_data = openmodelica_codegen_wasm_jit_runtime::rt_sim_data_new(layout.total);
    let dae_enable_vr = meta.fmi_dae_enable_vr;
    let dss = driver::StateSelection::new(&meta);
    let tunable = Tunable::new(&meta)?;
    let mut st = MeState {
        engine,
        sim_data,
        layout,
        exp_tolerance: meta.tolerance,
        vrs: Vrs::new(core::mem::take(&mut meta.fmi_vrs)),
        meta,
        dss,
        #[cfg(feature = "cs")]
        cs: None,
        #[cfg(feature = "cs")]
        defer: CsDefer::None,
        mode: Mode::Instantiated,
        continuous_time: false,
        dae_enable_vr,
        dae_mode: false,
        configuring: false,
        dae_current: false,
        need_update: true,
        step_event: false,
        #[cfg(feature = "cs")]
        input_ders: Vec::new(),
        terminated: false,
        event_mode: false,
        assert_held: false,
        assert_logged: false,
        init_overrides: Vec::new(),
        init_start_overrides: Vec::new(),
        init_string_overrides: Vec::new(),
        stop_time: None,
        samples: None,
        sync: None,
        jacobian_cache: Vec::new(),
        jacobian_valid: false,
        tunable,
    };
    st.seed_start_state();
    Some(st)
}

/// The metadata blob the emitter embedded in the model module.
#[cfg(feature = "wasm")]
fn read_meta() -> openmodelica_sim_meta::SimMeta {
    let ptr = unsafe { om_meta_ptr() };
    let len = unsafe { om_meta_len() } as usize;
    let bytes = unsafe { core::slice::from_raw_parts(ptr as *const u8, len) };
    decode(bytes).unwrap_or_default()
}

/// The 54 methods both resources share (`co-simulation-instance` and
/// `model-exchange-instance` declare the same getters/setters and mode
/// transitions). One body, expanded into whichever guest trait this build's world
/// generated.
/// The Model-Exchange half, kept in a macro for the same reason as
/// [`shared_instance_methods`]: the wasm world implements a trait with them, a
/// native FMU calls them on the instance directly.
macro_rules! me_instance_methods {
    // The wasm world expands these into a trait impl, where a visibility
    // qualifier is not allowed; a native host wants them public.
    () => { me_instance_methods!(@vis); };
    (pub) => { me_instance_methods!(@vis pub); };
    (@vis $($vis:tt)?) => {
    $($vis)? fn enter_continuous_time_mode(&self) -> Status {
        let mut st = self.st.borrow_mut();
        if let Err(s) = st.refuse_failed("EnterContinuousTimeMode") {
            return s;
        }
        st.continuous_time = true;
        st.event_mode = false;
        Status::Ok
    }

    $($vis)? fn set_time(&self, time: f64) -> Status {
        let mut st = self.st.borrow_mut();
        if let Err(s) = st.refuse_failed("SetTime") {
            return s;
        }
        st.write_f64(TIME_OFF, time);
        st.need_update = true;
        st.dae_current = false;
        Status::Ok
    }
    $($vis)? fn set_continuous_states(&self, states: Vec<f64>) -> Status {
        let mut st = self.st.borrow_mut();
        if let Err(s) = st.refuse_failed("SetContinuousStates") {
            return s;
        }
        if states.len() != st.layout.n_states as usize {
            return Status::Error;
        }
        for (i, v) in states.into_iter().enumerate() {
            st.write_f64(REAL_OFF + (i as u32) * 8, v);
        }
        st.need_update = true;
        st.dae_current = false;
        Status::Ok
    }

    /// C's `internalGetDerivatives`, which leaves `_need_update` set for the next
    /// getter. In DAE mode the derivatives are the importer's own, set as knowns
    /// of the residuals; in ODE mode a `--daeMode` model solves for them.
    ///
    /// In Continuous Time Mode this is the master's integrator residual, so it
    /// answers `fmi3Discard` -- C's `IRES = -1` -- for a model error (see `evaluate`).
    $($vis)? fn get_continuous_state_derivatives(&self) -> Result<Vec<f64>, Status> {
        let mut st = self.st.borrow_mut();
        if st.need_update && st.mode != Mode::Failed && (!st.dae_mode || st.mode == Mode::Init) {
            st.eval_ode()?;
        }
        let n = st.layout.n_states;
        let base = REAL_OFF + n * 8;
        Ok((0..n).map(|i| st.read_f64(base + i * 8)).collect())
    }
    $($vis)? fn get_event_indicators(&self) -> Result<Vec<f64>, Status> {
        let mut st = self.st.borrow_mut();
        if st.mode == Mode::Failed {
            return Ok((0..st.layout.n_zc).map(|i| st.read_f64(st.layout.zc_off + i * 8)).collect());
        }
        if st.need_update {
            st.eval_ode()?;
            st.need_update = false;
        }
        if st.layout.n_zc == 0 {
            return Ok(Vec::new());
        }
        // C's root callbacks: a crossing may read an algebraic `functionODE` skips.
        st.evaluate(|m| {
            let (sim_data, layout) = (m.sim_data, m.layout);
            driver::eval_zc_equations(&mut m.engine, sim_data, &layout)?;
            m.engine.call2(driver::MODEL_FN_ZC, sim_data, sim_data + layout.zc_off)
        })?;
        Ok((0..st.layout.n_zc).map(|i| st.read_f64(st.layout.zc_off + i * 8)).collect())
    }
    $($vis)? fn get_continuous_states(&self) -> Result<Vec<f64>, Status> {
        let st = self.st.borrow();
        Ok((0..st.layout.n_states).map(|i| st.read_f64(REAL_OFF + i * 8)).collect())
    }
    $($vis)? fn get_nominals_of_continuous_states(&self) -> Result<Vec<f64>, Status> {
        let mut st = self.st.borrow_mut();
        // A nominal attribute may be bound to parameters. In Initialization Mode the
        // initialization, which evaluates such attributes, may not have run yet:
        // evaluate the bound parameters and attributes, which needs no initial solve.
        if st.mode == Mode::Init && st.need_update {
            st.seed_bound_values()?;
        }
        driver::state_nominals(&st.engine, st.sim_data, &st.layout).map_err(err_status)
    }
    $($vis)? fn get_number_of_event_indicators(&self) -> Result<u64, Status> {
        Ok(self.st.borrow().layout.n_zc as u64)
    }
    $($vis)? fn get_number_of_continuous_states(&self) -> Result<u64, Status> {
        Ok(self.st.borrow().layout.n_states as u64)
    }

    /// Must not touch the model state: `functionAlgebraics` would fire the
    /// when-bodies outside Event Mode and save their `pre`, so the following
    /// `update-discrete-states` sees no edge and the `reinit` is lost. Every when
    /// is guarded by a zero-crossing or a sample, so Event Mode is reached anyway.
    $($vis)? fn completed_integrator_step(
        &self,
        _no_set_fmu_state_prior_to_current_point: bool,
    ) -> Result<CompletedStepResult, Status> {
        let mut st = self.st.borrow_mut();
        st.refuse_failed("CompletedIntegratorStep")?;
        // C's `internal_CompletedIntegratorStep`; it leaves `_need_update` set.
        st.evaluate(|m| m.eval())?;
        // The only point the importer gives us to record the accepted step.
        let (sim_data, layout) = (st.sim_data, st.layout);
        driver::store_operators(&mut st.engine, sim_data, &layout).map_err(err_status)?;
        st.need_update = true;
        st.dae_current = false;
        let sim_data = st.sim_data;
        let m = &mut *st;
        let switching = m.dss.would_change(&mut m.engine, sim_data, &m.meta).map_err(err_status)?;
        let assert_held = core::mem::take(&mut m.assert_held);
        Ok(CompletedStepResult {
            enter_event_mode: switching || assert_held,
            terminate_simulation: st.read_i32(st.layout.terminate_off) != 0,
        })
    }
    };
}

/// The Co-Simulation half; see [`me_instance_methods`].
macro_rules! cs_instance_methods {
    // The wasm world expands these into a trait impl, where a visibility
    // qualifier is not allowed; a native host wants them public.
    () => { cs_instance_methods!(@vis); };
    (pub) => { cs_instance_methods!(@vis pub); };
    (@vis $($vis:tt)?) => {
    $($vis)? fn do_step(
        &self,
        current_communication_point: f64,
        communication_step_size: f64,
        _no_set_fmu_state_prior_to_current_point: bool,
    ) -> Result<DoStepResult, Status> {
        let mut st = self.st.borrow_mut();
        st.refuse_failed("DoStep")?;
        if st.mode != Mode::Ready {
            return Err(err_status("DoStep: only allowed after Initialization Mode"));
        }
        let mut target = current_communication_point + communication_step_size;
        if let Some(stop) = st.stop_time.filter(|&stop| target > stop) {
            // The sum of the two arguments can round one ulp past the stop time.
            if target > stop.next_up() {
                return Err(err_status(&alloc::format!(
                    "DoStep: The step from {} with size {} ends {} after the stop time {}.",
                    driver::format_g(current_communication_point, 16),
                    driver::format_g(communication_step_size, 16),
                    driver::format_g(target - stop, 16),
                    driver::format_g(stop, 16)
                )));
            }
            target = stop;
        }
        let (sim_data, t, defer) = (st.sim_data, st.read_f64(TIME_OFF), st.defer);
        let st = &mut *st;
        // Build the driver on first use, over the initialized state at the start
        // point (FMI ran Initialization Mode; the importer may also have set inputs).
        // Event Mode already built it in exit-initialization-mode.
        if st.cs.is_none() {
            match CsDriver::new(&mut st.engine, &st.meta, sim_data, t, st.sync.take()) {
                Ok(d) => st.cs = Some(d),
                Err(e) => return Err(err_status(e)),
            }
        }
        // A tunable parameter or a discrete input changed at the communication point:
        // an event there, which also restarts the integrator.
        if let Err(err) = st.apply_tunable() {
            return Err(failed(&mut st.engine, sim_data, err));
        }
        if st.tunable.applied || st.step_event {
            if let Err(err) = st.run_event_update(t) {
                return Err(failed(&mut st.engine, sim_data, err));
            }
        }
        let inputs: Vec<(u32, f64, f64)> = st.input_ders.iter().map(|&(off, d)| (off, st.read_f64(off), d)).collect();
        let Some(driver) = st.cs.as_mut() else { return Err(Status::Error) };
        st.event_mode = false;
        let outcome = driver.step_to(&mut st.engine, &st.meta, target, defer, &mut st.dss);
        let last = driver.time();
        for (off, u0, d) in inputs {
            st.write_f64(off, u0 + d * (last - t));
        }
        // C's `fmi2DoStep`: the getters now report the new time's values. The step
        // ended on `functionAlgebraics`, so a DAE model's unknowns are current and
        // the refresh must not solve for them a second time.
        st.need_update = true;
        st.dae_current = matches!(&outcome, Ok(CsStep::Reached));
        let eps = target.abs().max(1.0) * 1e-10;
        match outcome {
            Ok(CsStep::Reached) => Ok(DoStepResult {
                last_successful_time: last,
                event_handling_needed: false,
                terminate_simulation: false,
                early_return: false,
            }),
            Ok(CsStep::Event { time }) => Ok(DoStepResult {
                last_successful_time: time,
                event_handling_needed: true,
                terminate_simulation: false,
                early_return: time + eps < target,
            }),
            Ok(CsStep::Terminated) => Ok(DoStepResult {
                last_successful_time: last,
                event_handling_needed: false,
                terminate_simulation: true,
                early_return: false,
            }),
            // C's `retrySimulationStep` got half way and no further. The FMU stands
            // there, and its independent variable says where.
            Ok(CsStep::Discarded) => Err(Status::Discard),
            Err(err) => Err(failed(&mut st.engine, sim_data, err)),
        }
    }

    /// First order only, as C's `fmi2SetRealInputDerivatives`.
    $($vis)? fn set_input_derivatives(&self, requests: Vec<(u32, u32)>, values: Vec<f64>) -> Status {
        let mut st = self.st.borrow_mut();
        if let Err(s) = st.refuse_failed("SetRealInputDerivatives") {
            return s;
        }
        if requests.len() != values.len() {
            return Status::Error;
        }
        for ((vr, order), v) in requests.into_iter().zip(values) {
            match st.vrs.resolve(vr) {
                Some(e) if order == 1 && e.wty == WTy::F64 && !e.is_string => {
                    st.input_ders.retain(|(o, _)| *o != e.off);
                    st.input_ders.push((e.off, v));
                }
                _ => return bad_vr("fmi3SetInputDerivatives", vr, "a Real input with a first-order derivative"),
            }
        }
        st.need_update = true;
        Status::Ok
    }
    };
}

macro_rules! shared_instance_methods {
    // The wasm world expands these into a trait impl, where a visibility
    // qualifier is not allowed; a native host wants them public.
    () => { shared_instance_methods!(@vis); };
    (pub) => { shared_instance_methods!(@vis pub); };
    (@vis $($vis:tt)?) => {

    /// C's `omcSetDebugLogging`: every category off, then the named ones follow
    /// `logging_on`; an unknown name is reported unfiltered, as in C. A category
    /// named like a runtime stream (`LOG_EVENTS`; the export declares them all)
    /// switches that stream instead.
    $($vis)? fn set_debug_logging(&self, logging_on: bool, categories: Vec<String>) -> Status {
        let mut cats = 0u32;
        let mut unknown: Vec<String> = Vec::new();
        let mut streams: Vec<String> = Vec::new();
        let mut fmi_categories = false;
        for c in categories {
            match CATEGORIES.iter().position(|n| *n == c) {
                Some(i) => {
                    fmi_categories = true;
                    if logging_on {
                        cats |= 1 << i;
                    }
                }
                None if omclog::STREAM_NAME.contains(&c.as_str()) => streams.push(c),
                None => unknown.push(c),
            }
        }
        if fmi_categories || streams.is_empty() {
            logger().cats = cats;
        }
        if let Ok(m) = omclog::mask_from_streams(&streams) {
            let m = m & !omclog::ALWAYS_ON;
            let cur = omclog::mask();
            omclog::set_mask(if logging_on { cur | m } else { cur & !m });
        }
        for c in unknown {
            log_raw(
                Status::Warning,
                CAT_ERROR,
                &alloc::format!("logging category '{c}' is not supported by model"),
            );
        }
        Status::Ok
    }

    $($vis)? fn enter_initialization_mode(
        &self,
        tolerance: Option<f64>,
        start_time: f64,
        stop_time: Option<f64>,
    ) -> Status {
        let mut st = self.st.borrow_mut();
        if let Err(s) = st.refuse_failed("EnterInitializationMode") {
            return s;
        }
        st.stop_time = stop_time;
        // The sets made while Instantiated stay: C's `setStartValues` here turns
        // the live values into the `start` attributes the initial solve reads.
        st.mode = Mode::Init;
        st.need_update = true;
        st.dae_current = false;
        st.write_f64(TIME_OFF, start_time);
        // C's `fmi2SetupExperiment`: the integrators read the master's tolerance.
        st.meta.tolerance = tolerance.unwrap_or(st.exp_tolerance);
        let (sim_data, layout, tol) = (st.sim_data, st.layout, st.meta.tolerance);
        match set_zc_tolerance(&mut st.engine, sim_data, &layout, tol) {
            Ok(()) => Status::Ok,
            Err(err) => err_status(err),
        }
    }

    $($vis)? fn exit_initialization_mode(&self) -> Status {
        let mut st = self.st.borrow_mut();
        if st.mode != Mode::Init {
            return err_status("ExitInitializationMode: only allowed in Initialization Mode");
        }
        // Only when something was set since the last solve: a get in Initialization
        // Mode has already run it otherwise.
        if let Err(status) = st.update_if_needed() {
            st.mode = Mode::Failed;
            return status;
        }
        // `run_initialization` has run `initSample`, so the schedule is readable. A
        // relation on `time` is scheduled the same way.
        if st.layout.n_samples > 0 || st.layout.n_zc > 0 {
            let start_time = st.read_f64(TIME_OFF);
            let (sim_data, layout) = (st.sim_data, st.layout);
            match Samples::load(&st.engine, sim_data, &layout, start_time) {
                Ok(s) => st.samples = Some(s),
                Err(err) => {
                    st.mode = Mode::Failed;
                    return err_status(err);
                }
            }
        }
        // The CS driver is built lazily on the first `do-step` (see there): a me_cs
        // component driven in Model Exchange must not pay for — or be perturbed by —
        // a driver it never uses. Event Mode is the exception: the master's first
        // action after init is an event iteration (`update-discrete-states`), which
        // must run through the driver's sample schedule, so build it eagerly.
        #[cfg(feature = "cs")]
        if st.defer != CsDefer::None {
            let (sim_data, t) = (st.sim_data, st.read_f64(TIME_OFF));
            let st = &mut *st;
            match CsDriver::new(&mut st.engine, &st.meta, sim_data, t, st.sync.take()) {
                Ok(d) => st.cs = Some(d),
                Err(err) => {
                    st.mode = Mode::Failed;
                    return err_status(err);
                }
            }
        }
        st.mode = Mode::Ready;
        // Exiting Initialization Mode leaves the instance in Event Mode.
        st.event_mode = true;
        Status::Ok
    }

    $($vis)? fn enter_event_mode(&self) -> Status {
        let mut st = self.st.borrow_mut();
        if let Err(s) = st.refuse_failed("EnterEventMode") {
            return s;
        }
        st.continuous_time = false;
        st.event_mode = true;
        st.assert_held = false;
        Status::Ok
    }

    /// The master has located the event and set time/states; run the discrete
    /// update here. `iterate_discrete` already runs to a fixed point, so one pass
    /// always suffices and `new-discrete-states-needed` stays false.
    ///
    /// C's `simulationUpdate` holds a violated `assert()` over the whole update: one
    /// the event itself raises is forgiven when something did happen at this point,
    /// and fails the call otherwise (`settle_event_asserts`).
    $($vis)? fn update_discrete_states(&self) -> Result<DiscreteStatesInfo, Status> {
        let mut st = self.st.borrow_mut();
        st.refuse_failed("UpdateDiscreteStates")?;
        let (sim_data, layout) = (st.sim_data, st.layout);
        let time = st.read_f64(TIME_OFF);
        let before = match driver::discrete_snapshot(&st.engine, sim_data, &layout) {
            Ok(b) => b,
            Err(err) => return Err(failed(&mut st.engine, sim_data, err)),
        };
        driver::set_assert_quiet(st.assert_logged);
        driver::open_assert_window();
        let updated = st.run_event_update(time);
        driver::set_assert_quiet(false);
        // Copied out: `st.engine` is borrowed by the calls that want this flag.
        let logged = st.assert_logged;
        let settled = match &updated {
            Ok(u) => driver::settle_event_asserts(&mut st.engine, sim_data, &layout, &before, u.fired, !logged),
            Err(_) => driver::take_suppressed_assert(&mut st.engine, sim_data, false).map(|_| false),
        };
        // Settled, so the next violation is a new one to report.
        if !matches!(settled, Ok(false)) {
            st.assert_logged = false;
        }
        let u = match updated {
            Ok(u) => u,
            Err(err) => return Err(failed(&mut st.engine, sim_data, err)),
        };
        if let Err(err) = settled {
            return Err(failed(&mut st.engine, sim_data, err));
        }
        // A `--daeMode` model gets `x'` and `z` only from the explicit solve, which the
        // event update does not run: the next getter solves at the new discrete
        // values, as C's `internalEventUpdate` has it (`_need_update`,
        // `DAE_MODE_CHANGED`). Otherwise it returns the `x'` from before the event.
        if layout.compiled_dae_mode {
            st.need_update = true;
            st.dae_current = false;
        }
        Ok(DiscreteStatesInfo {
            new_discrete_states_needed: false,
            terminate_simulation: u.up.terminate,
            // C's `updateSolverNominals`: a pivoted state set integrates other
            // variables, with other nominals.
            nominals_of_continuous_states_changed: u.reselected || u.tunable,
            values_of_continuous_states_changed: u.up.states_changed || u.ticked || u.reselected,
            next_event_time_defined: u.next.is_some(),
            next_event_time: u.next.unwrap_or(0.0),
        })
    }

    $($vis)? fn terminate(&self) -> Status {
        let mut st = self.st.borrow_mut();
        if let Err(s) = st.refuse_failed("Terminate") {
            return s;
        }
        #[cfg(feature = "cs")]
        if omclog::active(omclog::STATS) {
            if let Some(d) = &st.cs {
                let mut stats = openmodelica_sim_meta::SolveStats::default();
                d.fill_stats(&mut stats);
                stdio::print(openmodelica_sim_meta::stats::log_stats_block(&stats).as_bytes());
            }
        }
        st.destruct_external_objects();
        Status::Ok
    }

    /// Back to the instantiated state: what initialization and the steps after it
    /// built goes with the `SimData` it was built over, or the next run continues
    /// from the last one.
    $($vis)? fn reset(&self) -> Status {
        let mut st = self.st.borrow_mut();
        st.destruct_external_objects();
        unsafe {
            core::ptr::write_bytes(st.sim_data as *mut u8, 0, st.layout.total as usize);
        }
        st.mode = Mode::Instantiated;
        st.continuous_time = false;
        st.dae_mode = false;
        st.configuring = false;
        st.need_update = true;
        st.step_event = false;
        st.terminated = false;
        st.dae_current = false;
        st.init_overrides.clear();
        st.init_start_overrides.clear();
        st.init_string_overrides.clear();
        st.stop_time = None;
        st.tunable.reset();
        st.samples = None;
        st.sync = None;
        #[cfg(feature = "cs")]
        {
            st.cs = None;
            st.input_ders.clear();
        }
        st.seed_start_state();
        Status::Ok
    }

    /// The one structural parameter is `fixed`: Configuration Mode is open from
    /// Instantiated only, not the Reconfiguration Mode a `tunable` one would allow.
    $($vis)? fn enter_configuration_mode(&self) -> Status {
        let mut st = self.st.borrow_mut();
        if st.mode != Mode::Instantiated || st.configuring {
            return err_status("fmi3EnterConfigurationMode: only allowed in the Instantiated state");
        }
        st.configuring = true;
        Status::Ok
    }
    $($vis)? fn exit_configuration_mode(&self) -> Status {
        let mut st = self.st.borrow_mut();
        if !st.configuring {
            return err_status("fmi3ExitConfigurationMode: not in Configuration Mode");
        }
        st.configuring = false;
        Status::Ok
    }

    // ── Getters ───────────────────────────────────────────────────────────────
    $($vis)? fn get_float32(&self, _: Vec<u32>) -> Result<Vec<f32>, Status> {
        Err(Status::Error)
    }
    $($vis)? fn get_float64(&self, vrs: Vec<u32>) -> Result<Vec<f64>, Status> {
        let mut st = self.st.borrow_mut();
        st.update_if_needed()?;
        let vrs = st.vrs.expand(&vrs);
        let mut out = Vec::with_capacity(vrs.len());
        for vr in vrs {
            match st.vrs.resolve(vr) {
                Some(e) if e.wty == WTy::F64 => out.push(e.negate.apply_f64(st.read_f64(e.off))),
                _ => return Err(bad_vr("fmi3GetFloat64", vr, "a Float64 variable")),
            }
        }
        Ok(out)
    }
    $($vis)? fn get_int8(&self, _: Vec<u32>) -> Result<Vec<i8>, Status> {
        Err(Status::Error)
    }
    $($vis)? fn get_int16(&self, _: Vec<u32>) -> Result<Vec<i16>, Status> {
        Err(Status::Error)
    }
    $($vis)? fn get_int32(&self, vrs: Vec<u32>) -> Result<Vec<i32>, Status> {
        let mut st = self.st.borrow_mut();
        st.update_if_needed()?;
        let vrs = st.vrs.expand(&vrs);
        let mut out = Vec::with_capacity(vrs.len());
        for vr in vrs {
            match st.vrs.resolve(vr) {
                Some(e) if e.wty == WTy::I32 && !e.is_string => {
                    out.push(e.negate.apply_i32(st.read_i32(e.off)))
                }
                _ => return Err(bad_vr("fmi3GetInt32", vr, "an Int32 variable")),
            }
        }
        Ok(out)
    }
    // fmi3 accesses `<Enumeration>` vars via Int64; they are `WTy::I32` slots here,
    // so widen/narrow around the i32.
    $($vis)? fn get_int64(&self, vrs: Vec<u32>) -> Result<Vec<i64>, Status> {
        let mut st = self.st.borrow_mut();
        st.update_if_needed()?;
        let vrs = st.vrs.expand(&vrs);
        let mut out = Vec::with_capacity(vrs.len());
        for vr in vrs {
            match st.vrs.resolve(vr) {
                Some(e) if e.wty == WTy::I32 && !e.is_string => {
                    out.push(e.negate.apply_i32(st.read_i32(e.off)) as i64)
                }
                _ => return Err(bad_vr("fmi3GetInt64", vr, "an Int64 variable")),
            }
        }
        Ok(out)
    }
    $($vis)? fn get_uint8(&self, _: Vec<u32>) -> Result<Vec<u8>, Status> {
        Err(Status::Error)
    }
    $($vis)? fn get_uint16(&self, _: Vec<u32>) -> Result<Vec<u16>, Status> {
        Err(Status::Error)
    }
    $($vis)? fn get_uint32(&self, _: Vec<u32>) -> Result<Vec<u32>, Status> {
        Err(Status::Error)
    }
    $($vis)? fn get_uint64(&self, vrs: Vec<u32>) -> Result<Vec<u64>, Status> {
        let mut st = self.st.borrow_mut();
        st.update_if_needed()?;
        let vrs = st.vrs.expand(&vrs);
        let mut out = Vec::with_capacity(vrs.len());
        for vr in vrs {
            match st.vrs.resolve(vr) {
                Some(e) if e.wty == WTy::I32 && !e.is_string => out.push(st.read_i32(e.off) as u64),
                _ => return Err(bad_vr("fmi3GetUInt64", vr, "a UInt64 variable")),
            }
        }
        Ok(out)
    }
    $($vis)? fn get_boolean(&self, vrs: Vec<u32>) -> Result<Vec<bool>, Status> {
        let mut st = self.st.borrow_mut();
        st.update_if_needed()?;
        let vrs = st.vrs.expand(&vrs);
        let mut out = Vec::with_capacity(vrs.len());
        for vr in vrs {
            if vr == st.dae_enable_vr && vr != 0 {
                out.push(st.dae_mode);
                continue;
            }
            match st.vrs.resolve(vr) {
                Some(e) if e.wty == WTy::I32 && !e.is_string => {
                    out.push(e.negate.apply_i32(st.read_i32(e.off)) != 0)
                }
                _ => return Err(bad_vr("fmi3GetBoolean", vr, "a Boolean variable")),
            }
        }
        Ok(out)
    }
    $($vis)? fn get_string(&self, vrs: Vec<u32>) -> Result<Vec<String>, Status> {
        let mut st = self.st.borrow_mut();
        st.update_if_needed()?;
        let vrs = st.vrs.expand(&vrs);
        let mut out = Vec::with_capacity(vrs.len());
        for vr in vrs {
            match st.vrs.resolve(vr) {
                Some(e) if e.is_string => out.push(st.read_string(e.off)),
                _ => return Err(bad_vr("fmi3GetString", vr, "a String variable")),
            }
        }
        Ok(out)
    }
    $($vis)? fn get_binary(&self, _: Vec<u32>) -> Result<Vec<Vec<u8>>, Status> {
        Err(Status::Error)
    }
    /// Active when the clock last ticked at the current time.
    $($vis)? fn get_clock(&self, vrs: Vec<u32>) -> Result<Vec<bool>, Status> {
        let st = self.st.borrow();
        let t = st.read_f64(TIME_OFF);
        Ok(st
            .clock_indices("fmi3GetClock", &vrs)?
            .into_iter()
            .map(|b| {
                let off = st.layout.base_clock_off(b);
                st.read_i32(off + clock_field::COUNT) > 0
                    && (st.read_f64(off + clock_field::LAST_ACTIVATION) - t).abs() <= 1e-10
            })
            .collect())
    }

    // ── Setters ───────────────────────────────────────────────────────────────
    $($vis)? fn set_float32(&self, _: Vec<u32>, _: Vec<f32>) -> Status {
        Status::Error
    }
    $($vis)? fn set_float64(&self, vrs: Vec<u32>, values: Vec<f64>) -> Status {
        let mut st = self.st.borrow_mut();
        let vrs = st.vrs.expand(&vrs);
        if vrs.len() != values.len() {
            return err_status(&alloc::format!("fmi3SetFloat64: {} values for {} value references", values.len(), vrs.len()));
        }
        for (vr, v) in vrs.into_iter().zip(values) {
            match st.vrs.resolve(vr) {
                Some(e) if e.wty == WTy::F64 && e.negate == Neg::None => {
                    if let Err(s) = st.check_set("fmi3SetFloat64", vr, e.off) {
                        return s;
                    }
                    if st.mode == Mode::Ready && st.read_f64(e.off) != v {
                        st.note_change(e.off);
                    }
                    st.write_f64(e.off, v);
                    if st.mode != Mode::Ready {
                        let start = e.start_off != 0;
                        st.record_override(if start { e.start_off } else { e.off }, WTy::F64, v, start);
                    }
                }
                _ => return bad_vr("fmi3SetFloat64", vr, "a settable Float64 variable"),
            }
        }
        st.need_update = true;
        st.dae_current = false;
        Status::Ok
    }
    $($vis)? fn set_int8(&self, _: Vec<u32>, _: Vec<i8>) -> Status {
        Status::Error
    }
    $($vis)? fn set_int16(&self, _: Vec<u32>, _: Vec<i16>) -> Status {
        Status::Error
    }
    $($vis)? fn set_int32(&self, vrs: Vec<u32>, values: Vec<i32>) -> Status {
        let mut st = self.st.borrow_mut();
        let vrs = st.vrs.expand(&vrs);
        if vrs.len() != values.len() {
            return err_status(&alloc::format!("fmi3SetInt32: {} values for {} value references", values.len(), vrs.len()));
        }
        for (vr, v) in vrs.into_iter().zip(values) {
            match st.vrs.resolve(vr) {
                Some(e) if e.wty == WTy::I32 && e.negate == Neg::None && !e.is_string => {
                    if let Err(s) = st.check_set("fmi3SetInt32", vr, e.off) {
                        return s;
                    }
                    if st.mode == Mode::Ready && st.read_i32(e.off) != v {
                        st.note_change(e.off);
                    }
                    st.write_i32(e.off, v);
                    if st.mode != Mode::Ready {
                        st.record_override(e.off, WTy::I32, v as f64, false);
                    }
                }
                _ => return bad_vr("fmi3SetInt32", vr, "a settable Int32 variable"),
            }
        }
        st.need_update = true;
        st.dae_current = false;
        Status::Ok
    }
    $($vis)? fn set_int64(&self, vrs: Vec<u32>, values: Vec<i64>) -> Status {
        let mut st = self.st.borrow_mut();
        let vrs = st.vrs.expand(&vrs);
        if vrs.len() != values.len() {
            return err_status(&alloc::format!("fmi3SetInt64: {} values for {} value references", values.len(), vrs.len()));
        }
        for (vr, v) in vrs.into_iter().zip(values) {
            match st.vrs.resolve(vr) {
                Some(e) if e.wty == WTy::I32 && e.negate == Neg::None && !e.is_string => {
                    if let Err(s) = st.check_set("fmi3SetInt64", vr, e.off) {
                        return s;
                    }
                    if st.mode == Mode::Ready && st.read_i32(e.off) != v as i32 {
                        st.note_change(e.off);
                    }
                    st.write_i32(e.off, v as i32);
                    if st.mode != Mode::Ready {
                        st.record_override(e.off, WTy::I32, v as f64, false);
                    }
                }
                _ => return bad_vr("fmi3SetInt64", vr, "a settable Int64 variable"),
            }
        }
        st.need_update = true;
        st.dae_current = false;
        Status::Ok
    }
    $($vis)? fn set_uint8(&self, _: Vec<u32>, _: Vec<u8>) -> Status {
        Status::Error
    }
    $($vis)? fn set_uint16(&self, _: Vec<u32>, _: Vec<u16>) -> Status {
        Status::Error
    }
    $($vis)? fn set_uint32(&self, _: Vec<u32>, _: Vec<u32>) -> Status {
        Status::Error
    }
    $($vis)? fn set_uint64(&self, vrs: Vec<u32>, values: Vec<u64>) -> Status {
        let mut st = self.st.borrow_mut();
        let vrs = st.vrs.expand(&vrs);
        if vrs.len() != values.len() {
            return err_status(&alloc::format!("fmi3SetUInt64: {} values for {} value references", values.len(), vrs.len()));
        }
        for (vr, v) in vrs.into_iter().zip(values) {
            match st.vrs.resolve(vr) {
                Some(e) if e.wty == WTy::I32 && e.negate == Neg::None && !e.is_string => {
                    if let Err(s) = st.check_set("fmi3SetUInt64", vr, e.off) {
                        return s;
                    }
                    if st.mode == Mode::Ready && st.read_i32(e.off) != v as i32 {
                        st.note_change(e.off);
                    }
                    st.write_i32(e.off, v as i32);
                    if st.mode != Mode::Ready {
                        st.record_override(e.off, WTy::I32, v as f64, false);
                    }
                }
                _ => return bad_vr("fmi3SetUInt64", vr, "a settable UInt64 variable"),
            }
        }
        st.need_update = true;
        st.dae_current = false;
        Status::Ok
    }
    $($vis)? fn set_boolean(&self, vrs: Vec<u32>, values: Vec<bool>) -> Status {
        let mut st = self.st.borrow_mut();
        let vrs = st.vrs.expand(&vrs);
        if vrs.len() != values.len() {
            return err_status(&alloc::format!("fmi3SetBoolean: {} values for {} value references", values.len(), vrs.len()));
        }
        for (vr, v) in vrs.into_iter().zip(values) {
            if vr == st.dae_enable_vr && vr != 0 {
                if !st.configuring {
                    return err_status("fmi-ls-dae: the DAE-mode parameter can only be set in Configuration Mode");
                }
                // A `--daeMode` export with every residual eliminated still declares it.
                st.dae_mode = v;
                continue;
            }
            match st.vrs.resolve(vr) {
                Some(e) if e.wty == WTy::I32 && e.negate == Neg::None && !e.is_string => {
                    if let Err(s) = st.check_set("fmi3SetBoolean", vr, e.off) {
                        return s;
                    }
                    let iv = if v { 1 } else { 0 };
                    if st.mode == Mode::Ready && (st.read_i32(e.off) != 0) != v {
                        st.note_change(e.off);
                    }
                    st.write_i32(e.off, iv);
                    if st.mode != Mode::Ready {
                        st.record_override(e.off, WTy::I32, iv as f64, false);
                    }
                }
                _ => return bad_vr("fmi3SetBoolean", vr, "a settable Boolean variable"),
            }
        }
        st.need_update = true;
        st.dae_current = false;
        Status::Ok
    }
    $($vis)? fn set_string(&self, vrs: Vec<u32>, values: Vec<String>) -> Status {
        let mut st = self.st.borrow_mut();
        let vrs = st.vrs.expand(&vrs);
        if vrs.len() != values.len() {
            return err_status(&alloc::format!("fmi3SetString: {} values for {} value references", values.len(), vrs.len()));
        }
        for (vr, val) in vrs.into_iter().zip(values) {
            match st.vrs.resolve(vr) {
                Some(e) if e.is_string => {
                    if let Err(s) = st.check_set("fmi3SetString", vr, e.off) {
                        return s;
                    }
                    if st.mode == Mode::Ready && st.read_string(e.off) != val {
                        st.note_change(e.off);
                    }
                    st.write_string(e.off, &val);
                    if st.mode != Mode::Ready {
                        st.init_string_overrides.retain(|(o, _)| *o != e.off);
                        st.init_string_overrides.push((e.off, val)); // see the field
                    }
                }
                _ => return bad_vr("fmi3SetString", vr, "a settable String variable"),
            }
        }
        st.need_update = true;
        st.dae_current = false;
        Status::Ok
    }
    $($vis)? fn set_binary(&self, _: Vec<u32>, _: Vec<Vec<u8>>) -> Status {
        Status::Error
    }
    $($vis)? fn set_clock(&self, vrs: Vec<u32>, _: Vec<bool>) -> Status {
        if vrs.is_empty() { Status::Ok } else { Status::Error }
    }

    $($vis)? fn get_number_of_variable_dependencies(&self, _: u32) -> Result<u64, Status> {
        Err(Status::Error)
    }
    $($vis)? fn get_variable_dependencies(&self, _: u32) -> Result<Vec<VariableDependency>, Status> {
        Err(Status::Error)
    }

    /// `SimData`, the engine's [`FmiHost::opaque_state`], then the schedule; the
    /// lengths of those two and of `SimData` close it.
    $($vis)? fn get_fmu_state(&self) -> Result<Vec<u8>, Status> {
        let mut st = self.st.borrow_mut();
        if st.tunable.pending {
            st.need_update = true;
            st.update_if_needed()?;
        }
        // Restoring a state this instance saved restores all its parameters.
        st.tunable.set_before_init.fill(0);
        let flat = st.layout.total as usize;
        let mut bytes = vec![0u8; flat];
        if st.engine.read_bytes(st.sim_data, &mut bytes).is_err() {
            return Err(Status::Error);
        }
        let (sim_data, layout) = (st.sim_data, st.layout);
        let opaque = st.engine.opaque_state(sim_data, &layout);
        let schedule: Vec<u8> = st.schedule_words().iter().flat_map(|w| w.to_le_bytes()).collect();
        bytes.extend_from_slice(&opaque);
        bytes.extend_from_slice(&schedule);
        for n in [opaque.len(), schedule.len(), flat] {
            bytes.extend_from_slice(&(n as u64).to_le_bytes());
        }
        Ok(bytes)
    }
    /// The parameters come from the state, except those set before Initialization
    /// Mode was left and what is calculated from them: an importer sets new ones
    /// on a fresh instance and then restores a state saved earlier (#15216).
    $($vis)? fn set_fmu_state(&self, state: Vec<u8>) -> Status {
        let mut st = self.st.borrow_mut();
        let l = st.layout;
        // Nothing is changed before the whole state is known to fit.
        let Some((sim_bytes, opaque, schedule)) = st.split_fmu_state(&state) else {
            return Status::Error;
        };
        let flat = sim_bytes.len();
        let mut state = sim_bytes.to_vec();
        let sim_data = st.sim_data;
        // The string and external-object slots hold handles, which only the
        // current state owns: the engine puts the saved strings back itself.
        let pre_real = l.pre_real_off.min(flat as u32);
        let mut kept_strings = Vec::new();
        match st.tunable.kept() {
            Some(keep) => {
                let _ = st.engine.read_bytes(sim_data + l.str_off, &mut state[l.str_off as usize..pre_real as usize]);
                for s in (0..keep.len()).filter(|&s| keep[s] != 0) {
                    match param_deps::slot_off(&l, s as u32) {
                        Some((off, _, param_deps::STRING)) => kept_strings.push((off, st.read_string(off))),
                        Some((off, size, _)) => {
                            let _ = st.engine.read_bytes(sim_data + off, &mut state[off as usize..(off + size) as usize]);
                        }
                        None => {}
                    }
                }
            }
            None => {
                for (from, to) in [(l.rparam_off, l.int_off), (l.iparam_off, l.bool_off), (l.bparam_off, pre_real)] {
                    let _ = st.engine.read_bytes(sim_data + from, &mut state[from as usize..to as usize]);
                }
            }
        }
        if st.engine.write_bytes(sim_data, &state).is_err() || !st.engine.set_opaque_state(sim_data, &l, opaque) {
            return Status::Error;
        }
        for (off, v) in kept_strings {
            st.write_string(off, &v);
        }
        st.tunable.mark_all_tunable();
        st.need_update = true;
        if st.mode == Mode::Ready {
            if let Err(s) = st.update_if_needed() {
                return s;
            }
        }
        // As in C's `fmi2SetFMUstate`, the internal solver restarts: its history
        // belongs to the state left behind.
        #[cfg(feature = "cs")]
        if let Some(d) = st.cs.take() {
            let t = st.read_f64(TIME_OFF);
            let st = &mut *st;
            match CsDriver::new(&mut st.engine, &st.meta, sim_data, t, Some(d.into_sync())) {
                Ok(d) => st.cs = Some(d),
                Err(e) => return err_status(e),
            }
        }
        if !st.set_schedule_words(&schedule) {
            return Status::Error;
        }
        Status::Ok
    }

    /// `d(derivatives)/d(states) · seed`, out of the model's symbolic Jacobian.
    ///
    /// Lets an importer integrate the FMU with the Jacobian the model was
    /// compiled with instead of differencing it. Only derivatives with respect
    /// to states are answered — the only block the symbolic Jacobian holds.
    $($vis)? fn get_directional_derivative(
        &self,
        unknowns: Vec<u32>,
        knowns: Vec<u32>,
        seed: Vec<f64>,
    ) -> Result<Vec<f64>, Status> {
        if knowns.len() != seed.len() {
            return Err(Status::Error);
        }
        let mut st = self.st.borrow_mut();
        st.update_if_needed()?;
        let n = st.layout.n_states as usize;
        let rows: Vec<usize> = unknowns.iter().filter_map(|vr| st.derivative_index(*vr)).collect();
        let cols: Vec<usize> = knowns.iter().filter_map(|vr| st.state_index(*vr)).collect();
        if rows.len() != unknowns.len() || cols.len() != knowns.len() {
            return Err(Status::Error);
        }
        let jacobian = st.jacobian(n)?;
        Ok(rows
            .iter()
            .map(|&row| {
                cols.iter()
                    .zip(&seed)
                    .map(|(&col, s)| jacobian[col * n + row] * s)
                    .sum()
            })
            .collect())
    }
    $($vis)? fn get_adjoint_derivative(
        &self,
        _: Vec<u32>,
        _: Vec<u32>,
        _: Vec<f64>,
    ) -> Result<Vec<f64>, Status> {
        Err(Status::Error)
    }

    /// A periodic clock's period; an event clock's last interval once it ticked.
    $($vis)? fn get_interval_decimal(&self, vrs: Vec<u32>) -> Result<Vec<(f64, IntervalQualifier)>, Status> {
        let st = self.st.borrow();
        Ok(st
            .clock_indices("fmi3GetIntervalDecimal", &vrs)?
            .into_iter()
            .map(|b| {
                let off = st.layout.base_clock_off(b);
                if st.meta.clocks[b as usize].is_event_clock {
                    if st.read_i32(off + clock_field::COUNT) > 0 {
                        (st.read_f64(off + clock_field::PREV_INTERVAL), IntervalQualifier::IntervalChanged)
                    } else {
                        (0.0, IntervalQualifier::IntervalNotYetKnown)
                    }
                } else {
                    (st.read_f64(off + clock_field::INTERVAL), IntervalQualifier::IntervalUnchanged)
                }
            })
            .collect())
    }
    $($vis)? fn get_interval_fraction(
        &self,
        vrs: Vec<u32>,
    ) -> Result<Vec<(IntervalFraction, IntervalQualifier)>, Status> {
        let st = self.st.borrow();
        Ok(st
            .clock_indices("fmi3GetIntervalFraction", &vrs)?
            .into_iter()
            .map(|b| {
                let off = st.layout.base_clock_off(b);
                let f = IntervalFraction {
                    counter: st.read_i32(off + clock_field::INTERVAL_COUNTER) as u64,
                    resolution: st.read_i32(off + clock_field::RESOLUTION) as u64,
                };
                (f, IntervalQualifier::IntervalUnchanged)
            })
            .collect())
    }
    // No clock has a shift, and the importer sets none of them.
    $($vis)? fn get_shift_decimal(&self, vrs: Vec<u32>) -> Result<Vec<f64>, Status> {
        if vrs.is_empty() { Ok(Vec::new()) } else { Err(Status::Error) }
    }
    $($vis)? fn get_shift_fraction(&self, vrs: Vec<u32>) -> Result<Vec<IntervalFraction>, Status> {
        if vrs.is_empty() { Ok(Vec::new()) } else { Err(Status::Error) }
    }
    $($vis)? fn set_interval_decimal(&self, vrs: Vec<u32>, _: Vec<f64>) -> Status {
        if vrs.is_empty() { Status::Ok } else { Status::Error }
    }
    $($vis)? fn set_interval_fraction(&self, vrs: Vec<u32>, _: Vec<IntervalFraction>) -> Status {
        if vrs.is_empty() { Status::Ok } else { Status::Error }
    }
    $($vis)? fn set_shift_decimal(&self, vrs: Vec<u32>, _: Vec<f64>) -> Status {
        if vrs.is_empty() { Status::Ok } else { Status::Error }
    }
    $($vis)? fn set_shift_fraction(&self, vrs: Vec<u32>, _: Vec<IntervalFraction>) -> Status {
        if vrs.is_empty() { Status::Ok } else { Status::Error }
    }
    $($vis)? fn evaluate_discrete_states(&self) -> Status {
        match self.st.borrow().refuse_failed("EvaluateDiscreteStates") {
            Ok(()) => Status::Ok,
            Err(s) => s,
        }
    }
    $($vis)? fn enter_step_mode(&self) -> Status {
        let mut st = self.st.borrow_mut();
        if let Err(s) = st.refuse_failed("EnterStepMode") {
            return s;
        }
        st.event_mode = false;
        Status::Ok
    }

    /// C's `fmi2GetRealOutputDerivatives`: `$<name>_der`. C reports the first
    /// derivative whatever order is asked for.
    $($vis)? fn get_output_derivatives(&self, requests: Vec<(u32, u32)>) -> Result<Vec<f64>, Status> {
        let mut st = self.st.borrow_mut();
        st.update_if_needed()?;
        let mut out = Vec::with_capacity(requests.len());
        for (vr, _order) in requests {
            match st.vrs.resolve(vr) {
                Some(e) if e.der_off != 0 => out.push(st.read_f64(e.der_off)),
                _ => {
                    return Err(err_status(
                        "the model has no output derivative for this variable                          (an FMU exported with -d=fmuExperimental has them)",
                    ))
                }
            }
        }
        Ok(out)
    }
    };
}

#[cfg(all(feature = "wasm", feature = "me"))]
impl GuestModelExchangeInstance for Instance<Engine> {
    shared_instance_methods!();
    fn instantiate_model_exchange(
        instance_name: String,
        _instantiation_token: String,
        _resource_path: String,
        _visible: bool,
        logging_on: bool,
    ) -> Option<ModelExchangeInstance> {
        init_logging(instance_name, logging_on);
        // What `OpenModelica_fmuLoadResource` resolves against: the loader preopens
        // the FMU's `resources/` as this component's root, not the host path.
        openmodelica_codegen_wasm_jit_runtime::set_resources_dir("/");
        let st = new_state()?;
        Some(ModelExchangeInstance::new(Instance { st: RefCell::new(st) }))
    }

    me_instance_methods!();
}

#[cfg(feature = "wasm")]
struct Fmu;

#[cfg(feature = "wasm")]
impl CommonGuest for Fmu {
    fn get_version() -> String {
        "3.0".to_string()
    }
}

#[cfg(all(feature = "wasm", feature = "me"))]
impl MeGuest for Fmu {
    type ModelExchangeInstance = Instance<Engine>;
}

#[cfg(all(feature = "wasm", feature = "cs"))]
impl GuestCoSimulationInstance for Instance<Engine> {
    shared_instance_methods!();

    fn instantiate_co_simulation(
        instance_name: String,
        _instantiation_token: String,
        _resource_path: String,
        _visible: bool,
        logging_on: bool,
        event_mode_used: bool,
        early_return_allowed: bool,
        _required_intermediate_variables: Vec<u32>,
    ) -> Option<CoSimulationInstance> {
        init_logging(instance_name, logging_on);
        // What `OpenModelica_fmuLoadResource` resolves against: the loader preopens
        // the FMU's `resources/` as this component's root, not the host path.
        openmodelica_codegen_wasm_jit_runtime::set_resources_dir("/");
        let mut st = new_state()?;
        st.defer = match (event_mode_used, early_return_allowed) {
            (false, _) => CsDefer::None,
            (true, false) => CsDefer::AtTarget,
            (true, true) => CsDefer::Any,
        };
        // C's `fmi2Instantiate` sets the internal solver up here, CS only.
        driver::log_cs_solver_setup(&st.meta);
        Some(CoSimulationInstance::new(Instance { st: RefCell::new(st) }))
    }

    /// Integrate to the communication point, reporting the events the instance's
    /// [`CsDefer`] leaves to the master and resolving the rest.
    cs_instance_methods!();
}

#[cfg(all(feature = "wasm", feature = "cs"))]
impl CsGuest for Fmu {
    type CoSimulationInstance = Instance<Engine>;
}

/// The model's own simulation runtime, exported alongside the FMI interfaces by
/// the me_cs build (the world that declares `om:sim/simulation`).
#[cfg(all(feature = "wasm", feature = "me", feature = "cs"))]
mod sim_run;
// The host serves it in the C-API (linked) build, where the WIT import has no
// canonical-ABI lowering to reach it through.
#[cfg(all(feature = "wasm", feature = "me", feature = "cs", not(feature = "capi")))]
mod native_ext;

/// The same adapter reached as a core module rather than a component, so a host
/// can compile it once and keep the artifact.
#[cfg(all(feature = "wasm", feature = "capi"))]
mod capi;

// The component's exports, which is what pulls in the resource intrinsics: the
// C-API build is linked as a core module and needs none of them.
#[cfg(not(feature = "capi"))]
#[cfg(feature = "wasm")]
export!(Fmu);

/// The FMI surface as inherent methods, so a host that is not the wasm component
/// can use it: a native FMU links this crate and brings its own [`SimEngine`].
///
/// The wasm world keeps its `Guest*` trait impls, which expand the same macros.
/// A generic inherent method is only codegen'd for the engines that call it, so
/// the component pays nothing for this.
impl<E: FmiHost + 'static> Instance<E> {
    /// A host that owns its model: the metadata comes from the exporter rather
    /// than a blob in the module, and `sim_data` is wherever the engine maps the
    /// model's block -- 0 for a C model, whose region map starts there.
    pub fn new(mut engine: E, mut meta: openmodelica_sim_meta::SimMeta, sim_data: u32) -> Option<Self> {
        let layout = meta.layout;
        if layout.total == 0 {
            return None;
        }
        apply_baked_solver_flags(&mut engine, &meta.fmi_solver_flags)?;
        let dae_enable_vr = meta.fmi_dae_enable_vr;
        let dss = driver::StateSelection::new(&meta);
        let tunable = Tunable::new(&meta)?;
        let mut st = MeState {
            engine,
            sim_data,
            layout,
            exp_tolerance: meta.tolerance,
            vrs: Vrs::new(core::mem::take(&mut meta.fmi_vrs)),
            meta,
            dss,
            #[cfg(feature = "cs")]
            cs: None,
            #[cfg(feature = "cs")]
            defer: CsDefer::None,
            mode: Mode::Instantiated,
            continuous_time: false,
            dae_enable_vr,
            dae_mode: false,
            configuring: false,
            dae_current: false,
            need_update: true,
            step_event: false,
            #[cfg(feature = "cs")]
            input_ders: Vec::new(),
            terminated: false,
            event_mode: false,
            assert_held: false,
            assert_logged: false,
            init_overrides: Vec::new(),
            init_start_overrides: Vec::new(),
            init_string_overrides: Vec::new(),
            stop_time: None,
            samples: None,
            sync: None,
            jacobian_cache: Vec::new(),
            jacobian_valid: false,
            tunable,
        };
        st.seed_start_state();
        Some(Instance { st: RefCell::new(st) })
    }

    /// [`Instance::new`] for Co-Simulation, with the internal solver set up as
    /// `instantiate-co-simulation` does.
    #[cfg(feature = "cs")]
    pub fn new_co_simulation(
        engine: E,
        meta: openmodelica_sim_meta::SimMeta,
        sim_data: u32,
        event_mode_used: bool,
        early_return_allowed: bool,
    ) -> Option<Self> {
        let inst = Self::new(engine, meta, sim_data)?;
        {
            let mut st = inst.st.borrow_mut();
            st.defer = match (event_mode_used, early_return_allowed) {
                (false, _) => CsDefer::None,
                (true, false) => CsDefer::AtTarget,
                (true, true) => CsDefer::Any,
            };
            driver::log_cs_solver_setup(&st.meta);
        }
        Some(inst)
    }

    /// Whether the FMU has a structural parameter: only fmi-ls-dae's switch.
    pub fn has_structural_parameters(&self) -> bool {
        self.st.borrow().dae_enable_vr != 0
    }

    /// Whether `vr` is a structural parameter, all Configuration Mode may set.
    pub fn is_structural_parameter(&self, vr: u32) -> bool {
        let st = self.st.borrow();
        vr != 0 && vr == st.dae_enable_vr
    }

    /// C's `fmi3ActivateModelPartition`: the importer owns the schedule, so the
    /// base clock's partition runs at `activation_time` without the timer list.
    pub fn activate_model_partition(&self, clock_vr: u32, activation_time: f64) -> Status {
        let mut st = self.st.borrow_mut();
        let Some(b) = st.clock_index(clock_vr) else {
            return bad_vr("fmi3ActivateModelPartition", clock_vr, "a Clock");
        };
        if let Err(s) = st.update_if_needed() {
            return s;
        }
        let clock = st.meta.clocks[b as usize].clone();
        let off = st.layout.base_clock_off(b);
        st.write_f64(TIME_OFF, activation_time);
        let count = st.read_i32(off + clock_field::COUNT) + 1;
        st.write_i32(off + clock_field::COUNT, count);
        if !clock.is_event_clock {
            let interval = st.read_f64(off + clock_field::INTERVAL);
            st.write_f64(off + clock_field::PREV_INTERVAL, interval);
        } else if count > 1 {
            let last = st.read_f64(off + clock_field::LAST_ACTIVATION);
            st.write_f64(off + clock_field::PREV_INTERVAL, activation_time - last);
        }
        st.write_f64(off + clock_field::LAST_ACTIVATION, activation_time);
        if !clock.sub.is_empty() {
            let s_off = st.layout.sub_clock_off(clock.sub_base);
            let n = st.read_i32(s_off + clock_field::SUB_COUNT) + 1;
            st.write_i32(s_off + clock_field::SUB_COUNT, n);
            let prev = st.read_f64(off + clock_field::PREV_INTERVAL);
            st.write_f64(s_off + clock_field::SUB_PREV_INTERVAL, prev);
            st.write_f64(s_off + clock_field::SUB_LAST_ACTIVATION, activation_time);
        }
        let sim_data = st.sim_data;
        let ran = st.evaluate(|m| {
            m.engine.call2(driver::MODEL_FN_EQS_SYNC, sim_data, clock.sub_base)?;
            if !clock.is_event_clock {
                m.engine.call2(driver::MODEL_FN_UPDATE_SYNC, sim_data, b)?;
            }
            Ok(())
        });
        match ran {
            // The clocked outputs are current; a refresh would overwrite them.
            Ok(()) => {
                st.need_update = false;
                Status::Ok
            }
            Err(s) => s,
        }
    }

    /// The model's time: after `fmi3DoStep`, `lastSuccessfulTime`.
    pub fn time(&self) -> f64 {
        self.st.borrow().read_f64(TIME_OFF)
    }

    /// Whether [`Self::set_fmu_state`] takes `state`; changes nothing.
    pub fn fmu_state_fits(&self, state: &[u8]) -> bool {
        self.st.borrow_mut().split_fmu_state(state).is_some()
    }

    shared_instance_methods!(pub);
    #[cfg(feature = "me")]
    me_instance_methods!(pub);
    #[cfg(feature = "cs")]
    cs_instance_methods!(pub);
}
