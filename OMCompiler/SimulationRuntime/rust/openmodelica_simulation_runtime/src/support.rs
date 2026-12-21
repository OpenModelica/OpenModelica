//! The globals and small helpers the generated C names directly.
//!
//! Everything here has a counterpart in the C runtime (`model_help.c`,
//! `jacobian_util.c`, `simulation_omc_assert.c`, `options.c`); the behaviour is
//! the C one, so a model compiled against either runtime behaves the same.

use core::ffi::{c_char, c_int, c_uint, c_void};
use core::ptr;

use openmodelica_solvers::omclog;

use crate::abi::*;

// ---------------------------------------------------------------------------
// Globals the generated code writes or reads.
// ---------------------------------------------------------------------------

/// `options.c`: whether each `-flag` was given, and its value. The Rust runtime
/// parses the command line with `openmodelica_solvers::simflags`; these two are
/// filled from that parse so the generated code (`omc_flag[FLAG_MOO_OPTIMIZATION]`)
/// and the jacobian sparsity reader (`-inputPath`) see the same answers.
#[unsafe(no_mangle)]
pub static mut omc_flag: [c_int; FLAG_MAX] = [0; FLAG_MAX];
#[unsafe(no_mangle)]
pub static mut omc_flagValue: [*const c_char; FLAG_MAX] = [ptr::null(); FLAG_MAX];

/// `model_help.c`. The generated equation functions tick the profiling clocks
/// only when this is set.
#[unsafe(no_mangle)]
pub static mut measure_time_flag: c_int = 0;
/// Set by the generated `main` to say how the model was translated.
#[unsafe(no_mangle)]
pub static mut compiledInDAEMode: c_int = 0;
/// `-steadyState`'s tolerance (`model_help.c`), whose default C also sets here.
/// The driver reads the flag itself; this exists because the generated code and
/// the C headers name the global.
#[unsafe(no_mangle)]
pub static mut steadyStateTol: f64 = 1e-3;
/// The zero-crossing hysteresis width the `*ZC` relations use (C's `setZCtol`).
/// Mapped into the layout at `zctol_off`, so the driver sets it directly.
#[unsafe(no_mangle)]
pub static mut tolZC: f64 = 0.0;

/// `simulation_runtime.h`: a fired `terminate(...)`, its message and position.
#[unsafe(no_mangle)]
pub static mut terminationTerminate: c_int = 0;
#[unsafe(no_mangle)]
pub static mut TermMsg: *mut c_char = ptr::null_mut();
#[unsafe(no_mangle)]
pub static mut TermInfo: FILE_INFO = FILE_INFO::dummy();

/// `dassl.c`: 0 while the integrator evaluates the residual, 1 for the evaluation
/// whose results are kept. An external C function may read it.
#[unsafe(no_mangle)]
pub static mut RHSFinalFlag: c_int = 0;
/// `dae_mode.h`: which stage of a step an equation belongs to.
#[unsafe(no_mangle)]
pub static EVAL_DYNAMIC: c_int = 1;
#[unsafe(no_mangle)]
pub static EVAL_ALGEBRAIC: c_int = 2;
#[unsafe(no_mangle)]
pub static EVAL_ZEROCROSS: c_int = 4;
#[unsafe(no_mangle)]
pub static EVAL_DISCRETE: c_int = 8;

/// Byte offsets `src/shim.c` needs into `threadData_t`. Taken from the mirror, so
/// `tests/abi_layout.rs` guards them too.
#[unsafe(no_mangle)]
pub static omr_td_off_mmc_jumper: usize = core::mem::offset_of!(threadData_t, mmc_jumper);
#[unsafe(no_mangle)]
pub static omr_td_off_global_jumper: usize = core::mem::offset_of!(threadData_t, globalJumpBuffer);
#[unsafe(no_mangle)]
pub static omr_td_off_sim_jumper: usize = core::mem::offset_of!(threadData_t, simulationJumpBuffer);
#[unsafe(no_mangle)]
pub static omr_td_off_error_stage: usize = core::mem::offset_of!(threadData_t, currentErrorStage);

/// `gc/omc_gc.h`'s `errorStage`, which decides what an assertion does.
pub mod error_stage {
    pub use crate::abi::{
        ERROR_EVENTHANDLING as EVENTHANDLING, ERROR_EVENTSEARCH as EVENTSEARCH, ERROR_INTEGRATOR as INTEGRATOR,
        ERROR_NONLINEARSOLVER as NONLINEARSOLVER, ERROR_OPTIMIZE as OPTIMIZE, ERROR_SIMULATION as SIMULATION,
    };
}

/// What `src/shim.c` should longjmp to after an assertion was reported.
mod jump {
    pub const NONE: i32 = 0;
    pub const SIMULATION: i32 = 1;
    pub const GLOBAL: i32 = 2;
    /// Raise the error for the caller's check instead of jumping.
    pub const RAISE: i32 = 3;
}

// ---------------------------------------------------------------------------
// Assertions (the Rust half of src/shim.c).
// ---------------------------------------------------------------------------

fn cstr(p: *const c_char) -> String {
    if p.is_null() {
        return String::new();
    }
    unsafe { core::ffi::CStr::from_ptr(p) }.to_string_lossy().into_owned()
}

/// C's `messageText` puts the source position on its own line ahead of the
/// message (`printInfo`'s `[file:l:c-l:c:writable]`); a `\n` in the text makes
/// `omclog` continue with the `|` sub-line headers, exactly as C's recursion does.
fn with_position(info: &FILE_INFO, msg: &str) -> String {
    if info.filename.is_null() || unsafe { *info.filename } == 0 {
        return msg.to_string();
    }
    format!(
        "[{}:{}:{}-{}:{}:{}]\n{msg}",
        cstr(info.filename),
        info.lineStart,
        info.colStart,
        info.lineEnd,
        info.colEnd,
        if info.readonly != 0 { "readonly" } else { "writable" }
    )
}

/// Run `f` at error stage `stage`; `false` = the model raised an error or left
/// through the jump.
///
/// Every model callback called from inside a Rust frame goes through this. A
/// stage that still jumps gets `threadData`'s simulation jump buffer: a `longjmp`
/// past Rust frames would skip the solver's own bookkeeping.
pub(crate) fn protected<F: FnMut()>(thread_data: *mut threadData_t, stage: c_int, mut f: F) -> bool {
    if stage_raises(stage) {
        let td = unsafe { &mut *thread_data };
        let saved = td.currentErrorStage;
        td.currentErrorStage = stage;
        f();
        td.currentErrorStage = saved;
        return !error_raised(thread_data);
    }
    unsafe extern "C" fn trampoline<F: FnMut()>(p: *mut c_void) {
        unsafe { (*(p as *mut F))() }
    }
    let rc = unsafe { omr_protected(trampoline::<F>, &mut f as *mut F as *mut c_void, thread_data, stage) };
    rc != -1 && !error_raised(thread_data)
}

/// C's `OMC_TRY_INTERNAL(globalJumpBuffer)`: run `f` with `threadData`'s global
/// jump buffer pointed here. `false` when it was taken.
pub(crate) fn protected_global<F: FnMut()>(thread_data: *mut threadData_t, mut f: F) -> bool {
    unsafe extern "C" fn trampoline<F: FnMut()>(p: *mut c_void) {
        unsafe { (*(p as *mut F))() }
    }
    let rc = unsafe { omr_protected_global(trampoline::<F>, &mut f as *mut F as *mut c_void, thread_data) };
    rc != -1 && !error_raised(thread_data)
}

/// The stages whose model errors are raised, not jumped (`omr_stage_raises`).
fn stage_raises(stage: c_int) -> bool {
    matches!(
        stage,
        error_stage::SIMULATION | error_stage::INTEGRATOR | error_stage::NONLINEARSOLVER | error_stage::EVENTSEARCH
    )
}

/// Generated code returns a raised error (`OMC_ERROR_RAISE`) rather than
/// jumping, so a completed region may still have failed; consume it here.
pub(crate) fn error_raised(thread_data: *mut threadData_t) -> bool {
    !thread_data.is_null() && unsafe { omc_error_take(thread_data) } != 0
}

// src/shim.c, which owns the two things Rust cannot express.
unsafe extern "C" {
    fn omr_protected(
        thunk: unsafe extern "C" fn(*mut c_void),
        ctx: *mut c_void,
        thread_data: *mut threadData_t,
        stage: c_int,
    ) -> c_int;
    fn omr_protected_global(
        thunk: unsafe extern "C" fn(*mut c_void),
        ctx: *mut c_void,
        thread_data: *mut threadData_t,
    ) -> c_int;
    /// `util/omc_error.h`: whether an error was raised, clearing it. The mirror
    /// stops at `parent`, so the field itself is out of reach here.
    fn omc_error_take(threadData: *mut threadData_t) -> c_int;
    pub(crate) fn omc_error_raise(threadData: *mut threadData_t);
    /// Leave through one of `threadData`'s jump buffers; does not return.
    pub(crate) fn omr_jump(threadData: *mut threadData_t, where_: c_int);
    /// The two entry points the function-pointer globals below are pre-set to.
    #[cfg_attr(shim_trampolines, link_name = "omr_shim_assert_simulation_withEquationIndexes")]
    fn omc_assert_simulation_withEquationIndexes(
        threadData: *mut threadData_t,
        info: FILE_INFO,
        indexes: *const c_int,
        msg: *const c_char,
        ...
    );
    #[cfg_attr(
        shim_trampolines,
        link_name = "omr_shim_assert_warning_simulation_withEquationIndexes"
    )]
    fn omc_assert_warning_simulation_withEquationIndexes(
        info: FILE_INFO,
        indexes: *const c_int,
        msg: *const c_char,
        ...
    );
}

#[cfg(any(unix, target_os = "wasi"))]
unsafe extern "C" {
    static mmc_thread_data_key: libc::pthread_key_t;
}

/// C's `pthread_getspecific(mmc_thread_data_key)` fallback, for the runtime's own
/// `omc_assert(NULL, ...)` calls.
#[unsafe(no_mangle)]
pub extern "C" fn omr_thread_data() -> *mut threadData_t {
    let td = crate::parmod::current_thread_data();
    #[cfg(any(unix, target_os = "wasi"))]
    if td.is_null() {
        return unsafe { libc::pthread_getspecific(mmc_thread_data_key) as *mut threadData_t };
    }
    td
}

/// What an FMU reports: `omc_assert`, `omc_assert_warning`, or an `omc_assert`
/// that a solver gets back and may recover from.
#[derive(Clone, Copy)]
#[cfg_attr(not(feature = "fmi"), allow(dead_code))]
pub enum FmuAssert {
    Error,
    Warning,
    Solver { nonlinear: bool },
}

/// Where an FMU reports an assert, as C's `omc_assert_fmi` does:
/// `passed_thread_data` is whether the caller had one.
pub type FmuAssertReport = fn(kind: FmuAssert, info: &FILE_INFO, text: &str, passed_thread_data: bool);

static mut FMU_ASSERT_REPORT: Option<FmuAssertReport> = None;

#[cfg(feature = "fmi")]
pub fn set_fmu_assert_report(f: FmuAssertReport) {
    unsafe { FMU_ASSERT_REPORT = Some(f) };
}

/// C's `va_omc_assert_simulation_withEquationIndexes`, less the formatting the
/// shim already did: report, and say whether the error stage raises or jumps.
#[unsafe(no_mangle)]
pub extern "C" fn omr_assert_report(
    threadData: *mut threadData_t,
    passed_thread_data: c_int,
    info: *const FILE_INFO,
    text: *const c_char,
) -> c_int {
    let (info, text) = (unsafe { *info }, cstr(text));
    let stage = if threadData.is_null() {
        error_stage::SIMULATION
    } else {
        unsafe { (*threadData).currentErrorStage }
    };
    let quiet = match stage {
        error_stage::NONLINEARSOLVER => !omclog::active(omclog::NLS),
        error_stage::INTEGRATOR => !omclog::active(omclog::SOLVER),
        _ => false,
    };
    match unsafe { FMU_ASSERT_REPORT } {
        Some(report) => {
            let kind = match stage {
                error_stage::NONLINEARSOLVER => FmuAssert::Solver { nonlinear: true },
                error_stage::INTEGRATOR => FmuAssert::Solver { nonlinear: false },
                _ => FmuAssert::Error,
            };
            report(kind, &info, &text, passed_thread_data != 0)
        }
        None if !quiet => omclog::error(omclog::ASSERT, false, &with_position(&info, &text)),
        None => {}
    }
    match stage {
        error_stage::EVENTSEARCH | error_stage::SIMULATION | error_stage::NONLINEARSOLVER | error_stage::INTEGRATOR => {
            jump::RAISE
        }
        error_stage::EVENTHANDLING | error_stage::OPTIMIZE => jump::GLOBAL,
        _ => jump::SIMULATION,
    }
}

/// C's `va_omc_assert_warning_simulation`, likewise already formatted.
#[unsafe(no_mangle)]
pub extern "C" fn omr_assert_warning_report(info: *const FILE_INFO, text: *const c_char) {
    if let Some(report) = unsafe { FMU_ASSERT_REPORT } {
        report(FmuAssert::Warning, unsafe { &*info }, &cstr(text), true);
        return;
    }
    let text = with_position(unsafe { &*info }, &cstr(text));
    omclog::warning(omclog::ASSERT, false, &text);
}

/// C's `omc_terminate_simulation`: record the message; the driver stops at the
/// next output row.
#[unsafe(no_mangle)]
pub extern "C" fn omr_terminate_report(info: *const FILE_INFO, text: *const c_char) {
    set_term_msg(unsafe { *info }, &cstr(text));
}

/// C's `omc_throw_simulation`: an external C function asserted.
#[unsafe(no_mangle)]
pub extern "C" fn omc_throw_simulation(threadData: *mut threadData_t) -> ! {
    set_term_msg(FILE_INFO::dummy(), "Assertion triggered by external C function");
    unsafe { omr_jump(threadData, jump::GLOBAL) };
    unreachable!("omr_jump returned")
}

fn set_term_msg(info: FILE_INFO, text: &str) {
    let c = std::ffi::CString::new(text).unwrap_or_default();
    unsafe {
        if !TermMsg.is_null() {
            libc::free(TermMsg as *mut c_void);
        }
        TermMsg = libc::strdup(c.as_ptr());
        TermInfo = info;
        terminationTerminate = 1;
    }
}

/// `simulation_omc_assert.c`: the two indexed variants are function-pointer
/// globals the generated `main` re-points, pre-set to the simulation versions.
#[unsafe(no_mangle)]
pub static mut omc_assert_withEquationIndexes: unsafe extern "C" fn(
    *mut threadData_t,
    FILE_INFO,
    *const c_int,
    *const c_char,
    ...
) = omc_assert_simulation_withEquationIndexes;

#[unsafe(no_mangle)]
pub static mut omc_assert_warning_withEquationIndexes: unsafe extern "C" fn(
    FILE_INFO,
    *const c_int,
    *const c_char,
    ...
) = omc_assert_warning_simulation_withEquationIndexes;

/// C's `throwPrintsMessage`: `LOG_ASSERT` carries the message, except out of the
/// nonlinear solver, where it follows `LOG_NLS`. The integrator stage does not
/// get that treatment here -- C's failed-algebraic-solve throw is raised there.
fn throw_prints_message(stage: c_int) -> bool {
    if !omclog::active(omclog::ASSERT) {
        return false;
    }
    if stage == error_stage::NONLINEARSOLVER {
        return omclog::active(omclog::NLS);
    }
    true
}

/// C's `throwStreamPrint`: report on `OMC_LOG_ASSERT` and leave through the
/// buffer `getBestJumpBuffer` picks for the stage. Unlike `omc_assert_simulation`
/// the message is a debug one, and `ERROR_OPTIMIZE` takes the simulation buffer.
pub(crate) fn throw_stream(threadData: *mut threadData_t, msg: &str) -> ! {
    if throw_prints_message(current_stage(threadData)) {
        omclog::debug(omclog::ASSERT, false, msg);
    }
    rethrow(threadData)
}

/// C's `raiseStreamPrint`: report as [`throw_stream`] does and raise the error
/// for the caller's check.
pub(crate) fn raise_stream(threadData: *mut threadData_t, msg: &str) {
    if throw_prints_message(current_stage(threadData)) {
        omclog::debug(omclog::ASSERT, false, msg);
    }
    if !threadData.is_null() {
        unsafe { omc_error_raise(threadData) };
    }
}

/// [`throw_stream`] for an error that has already been reported.
pub(crate) fn rethrow(threadData: *mut threadData_t) -> ! {
    let target = match current_stage(threadData) {
        error_stage::EVENTSEARCH
        | error_stage::SIMULATION
        | error_stage::NONLINEARSOLVER
        | error_stage::INTEGRATOR
        | error_stage::OPTIMIZE => jump::SIMULATION,
        _ => jump::GLOBAL,
    };
    unsafe { omr_jump(threadData, target) };
    unreachable!("omr_jump returned")
}

pub(crate) fn current_stage(threadData: *mut threadData_t) -> c_int {
    if threadData.is_null() {
        error_stage::SIMULATION
    } else {
        unsafe { (*threadData).currentErrorStage }
    }
}

/// The shim's last resort: nothing can catch this, so say why and stop.
#[unsafe(no_mangle)]
pub extern "C" fn omr_fatal(msg: *const c_char) {
    omclog::error(omclog::STDOUT, false, &cstr(msg));
    std::process::exit(1);
}

// ---------------------------------------------------------------------------
// Relations (`model_help.c`).
// ---------------------------------------------------------------------------

#[unsafe(no_mangle)]
pub extern "C" fn Less(a: f64, b: f64) -> c_int {
    (a < b) as c_int
}
#[unsafe(no_mangle)]
pub extern "C" fn LessEq(a: f64, b: f64) -> c_int {
    (a <= b) as c_int
}
#[unsafe(no_mangle)]
pub extern "C" fn Greater(a: f64, b: f64) -> c_int {
    (a > b) as c_int
}
#[unsafe(no_mangle)]
pub extern "C" fn GreaterEq(a: f64, b: f64) -> c_int {
    (a >= b) as c_int
}

fn zc_eps(a: f64, b: f64, a_nominal: f64, b_nominal: f64) -> f64 {
    (unsafe { tolZC }) * (a.abs().max(b.abs()) + a_nominal.abs().max(b_nominal.abs()))
}

#[unsafe(no_mangle)]
pub extern "C" fn LessZC(a: f64, b: f64, an: f64, bn: f64, direction: c_int) -> c_int {
    let eps = zc_eps(a, b, an, bn);
    (if direction != 0 { a - b <= eps } else { a - b < -eps }) as c_int
}
#[unsafe(no_mangle)]
pub extern "C" fn GreaterZC(a: f64, b: f64, an: f64, bn: f64, direction: c_int) -> c_int {
    let eps = zc_eps(a, b, an, bn);
    (if direction != 0 { a - b >= -eps } else { a - b > eps }) as c_int
}
#[unsafe(no_mangle)]
pub extern "C" fn LessEqZC(a: f64, b: f64, an: f64, bn: f64, direction: c_int) -> c_int {
    (GreaterZC(a, b, an, bn, (direction == 0) as c_int) == 0) as c_int
}
#[unsafe(no_mangle)]
pub extern "C" fn GreaterEqZC(a: f64, b: f64, an: f64, bn: f64, direction: c_int) -> c_int {
    (LessZC(a, b, an, bn, (direction == 0) as c_int) == 0) as c_int
}

// ---------------------------------------------------------------------------
// Analytic-Jacobian scaffolding (`jacobian_util.c`), called by the generated
// `initialAnalyticJacobian*`.
// ---------------------------------------------------------------------------

/// `calloc` that returns a non-null pointer for a zero-length request, as the C
/// runtime's allocations are always dereferenceable.
fn calloc_bytes(n: usize) -> *mut c_void {
    unsafe { libc::calloc(n.max(1), 1) }
}

#[unsafe(no_mangle)]
pub extern "C" fn initJacobian(
    jacobian: *mut JACOBIAN,
    sizeCols: c_uint,
    sizeRows: c_uint,
    sizeTmpVars: c_uint,
    dag: *mut c_void,
    evalColumn: jacobianColumn_func_ptr,
    constantEqns: jacobianColumn_func_ptr,
    sparsePattern: *mut SPARSE_PATTERN,
    isAdjoint: c_uint,
) {
    let j = unsafe { &mut *jacobian };
    j.sizeCols = sizeCols as usize;
    j.sizeRows = sizeRows as usize;
    if isAdjoint == 1 {
        j.seedVarsAdj = calloc_bytes(sizeRows as usize * 8) as *mut f64;
        j.seedVars = ptr::null_mut();

        j.resultVarsAdj = calloc_bytes(sizeCols as usize * 8) as *mut f64;
        j.resultVars = ptr::null_mut();

        j.sizeTmpVars = 0;
        j.sizeTmpVarsAdj = sizeTmpVars as usize;

        j.tmpVars = ptr::null_mut();
        j.tmpVarsAdj = calloc_bytes(sizeTmpVars as usize * 8) as *mut f64;

        j.dag = ptr::null_mut();
        j.dagT = ptr::null_mut();

        j.evalColumn = None;
        j.evalRow = evalColumn;

        j.constColEqns = None;
        j.constRowEqns = constantEqns;

        j.sparsePattern = ptr::null_mut();
        j.sparsePatternT = sparsePattern;
    } else {
        j.seedVars = calloc_bytes(sizeCols as usize * 8) as *mut f64;
        j.seedVarsAdj = ptr::null_mut();

        j.resultVars = calloc_bytes(sizeRows as usize * 8) as *mut f64;
        j.resultVarsAdj = ptr::null_mut();

        j.sizeTmpVars = sizeTmpVars as usize;
        j.sizeTmpVarsAdj = 0;

        j.tmpVars = calloc_bytes(sizeTmpVars as usize * 8) as *mut f64;
        j.tmpVarsAdj = ptr::null_mut();

        j.dag = dag;
        j.dagT = ptr::null_mut();

        j.evalColumn = evalColumn;
        j.evalRow = None;

        j.constColEqns = constantEqns;
        j.constRowEqns = None;

        j.sparsePattern = sparsePattern;
        j.sparsePatternT = ptr::null_mut();
    }

    j.evalSelectionCol = ptr::null_mut();
    j.evalSelectionRow = ptr::null_mut();
    j.dae_cj = 0.0;
    j.recoverMask = ptr::null_mut();
    j.csrToCscMap = ptr::null_mut();
}

/// C's `initBidirectionalRecovery`: which of the forward (CSC) and adjoint (CSR)
/// nonzeros each direction recovers alone, and each CSR entry's CSC position.
#[unsafe(no_mangle)]
pub extern "C" fn initBidirectionalRecovery(fwd: *mut JACOBIAN) {
    let fwd = unsafe { &mut *fwd };
    let (Some(f), Some(a)) = (unsafe { fwd.sparsePattern.as_ref() }, unsafe {
        fwd.sparsePatternT.as_ref()
    }) else {
        return;
    };
    let nnz = f.nnz as usize;
    fwd.recoverMask = calloc_bytes(nnz) as *mut u8;
    fwd.csrToCscMap = calloc_bytes(nnz * 4) as *mut c_uint;
    let at = |p: *mut c_uint, k: usize| unsafe { *p.add(k) as usize };
    // The nonzeros of one lead index, and the leads they point at.
    let span = |sp: &SPARSE_PATTERN, k: usize| at(sp.leadindex, k)..at(sp.leadindex, k + 1);
    for j in 0..fwd.sizeCols {
        let cj = at(f.colorCols, j);
        for nz in span(f, j) {
            let i = at(f.index, nz);
            let unique = span(a, i).all(|k| {
                let j2 = at(a.index, k);
                j2 == j || at(f.colorCols, j2) != cj
            });
            unsafe { *fwd.recoverMask.add(nz) = unique as u8 };
        }
    }
    for i in 0..fwd.sizeRows {
        let ri = at(a.colorCols, i);
        for nz in span(a, i) {
            let j = at(a.index, nz);
            let unique = span(f, j).all(|k| {
                let i2 = at(f.index, k);
                i2 == i || at(a.colorCols, i2) != ri
            });
            unsafe { *fwd.recoverMask.add(nz) = 2 * unique as u8 };
            let csc = span(f, j).find(|&k| at(f.index, k) == i).unwrap_or(0);
            unsafe { *fwd.csrToCscMap.add(nz) = csc as c_uint };
        }
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn allocSparsePattern(n_leadIndex: c_uint, nnz: c_uint, maxColors: c_uint) -> *mut SPARSE_PATTERN {
    let p = calloc_bytes(core::mem::size_of::<SPARSE_PATTERN>()) as *mut SPARSE_PATTERN;
    let s = unsafe { &mut *p };
    s.nnz = nnz;
    s.leadindex = calloc_bytes((n_leadIndex as usize + 1) * 4) as *mut c_uint;
    s.index = calloc_bytes(nnz as usize * 4) as *mut c_uint;
    s.colorCols = calloc_bytes(n_leadIndex as usize * 4) as *mut c_uint;
    s.maxColors = maxColors;
    s.sizeCols = n_leadIndex;
    p
}

/// C frees the pattern itself as well; every caller nulls its pointer after.
#[unsafe(no_mangle)]
pub extern "C" fn freeSparsePattern(pattern: *mut SPARSE_PATTERN) {
    if pattern.is_null() {
        return;
    }
    unsafe {
        let s = &mut *pattern;
        libc::free(s.leadindex as *mut c_void);
        libc::free(s.index as *mut c_void);
        libc::free(s.colorCols as *mut c_void);
        libc::free(pattern as *mut c_void);
    }
}

unsafe extern "C" {
    // `libOpenModelicaRuntimeC`'s stream table (`util/omc_error.c`), which gates
    // every `infoStreamPrint` the generated model and the remaining C runtime make.
    static mut omc_useStream: [c_int; openmodelica_sim_meta::omclog::N_STREAMS];
    static mut omc_showAllWarnings: c_int;
}

// C's `setGlobalVerboseLevel`, which was in the replaced `libSimulationRuntimeC`:
// mirror the `-lv` selection onto the C side, so a `debugString(OMC_LOG_DT_CONS,
// ...)` in generated code prints exactly when `-lv=LOG_DT_CONS` was given. The two
// tables are the same list in the same order.
unsafe extern "C" {
    static mut messageFunction: MessageFn;
    static mut messageClose: unsafe extern "C" fn(c_int);
    static mut messageCloseWarning: unsafe extern "C" fn(c_int);
}

/// Point `omc_error.c`'s `messageFunction`/`messageClose`/`messageCloseWarning` at
/// `omclog`, so the lines the generated code and libOpenModelicaRuntimeC print
/// share one formatter state (block level, last stream) with the driver's.
pub fn install_message_hooks() {
    unsafe {
        messageFunction = omr_message_text;
        messageClose = omr_message_close;
        messageCloseWarning = omr_message_close_warning;
    }
}

type MessageFn = unsafe extern "C" fn(c_int, c_int, FILE_INFO, c_int, *mut c_char, c_int, *const c_int);

#[cfg(feature = "fmi")]
static mut MESSAGE_NEXT: Option<MessageFn> = None;

/// C's `messageFunctionFMI`: the generated code only prints a held `assert()`.
/// Keep it for the logger in case it fails the call.
#[cfg(feature = "fmi")]
pub fn keep_held_assert_messages() {
    unsafe {
        if messageFunction as usize != held_assert_message as usize {
            MESSAGE_NEXT = Some(messageFunction);
            messageFunction = held_assert_message;
        }
    }
}

#[cfg(feature = "fmi")]
unsafe extern "C" fn held_assert_message(
    ty: c_int,
    stream: c_int,
    info: FILE_INFO,
    indent_next: c_int,
    msg: *mut c_char,
    subline: c_int,
    indexes: *const c_int,
) {
    use openmodelica_sim_meta::driver::{self, AssertHold};
    if omclog::shown(stream as omclog::Stream) == omclog::ASSERT
        && ty == omclog::INFO as c_int
        && driver::assert_hold() == AssertHold::Record
    {
        driver::note_held_assert(driver::ext_assert_message(
            &cstr(info.filename),
            info.lineStart,
            &cstr(msg),
        ));
    }
    if let Some(next) = unsafe { MESSAGE_NEXT } {
        unsafe { next(ty, stream, info, indent_next, msg, subline, indexes) };
    }
}

/// C's `messageText`; its callers have already applied the stream gate.
unsafe extern "C" fn omr_message_text(
    ty: c_int,
    stream: c_int,
    info: FILE_INFO,
    indent_next: c_int,
    msg: *mut c_char,
    _subline: c_int,
    indexes: *const c_int,
) {
    let text = with_position(&info, &cstr(msg));
    // C's equation index list: the count, then the indexes.
    let used = match unsafe { indexes.as_ref() } {
        Some(&n) if n > 0 => unsafe { core::slice::from_raw_parts(indexes.add(1), n as usize) },
        _ => &[],
    };
    omclog::message_text_used(
        ty as omclog::LogType,
        stream as omclog::Stream,
        indent_next != 0,
        &text,
        used,
    );
}

unsafe extern "C" fn omr_message_close(stream: c_int) {
    omclog::close(stream as omclog::Stream);
}

unsafe extern "C" fn omr_message_close_warning(stream: c_int) {
    omclog::close_warning(stream as omclog::Stream);
}

/// C's `deactivateLogging` over the solve of a system `-lv_system` left out.
pub struct QuietSystem(bool);

impl QuietSystem {
    pub fn new(log_active: modelica_boolean) -> Self {
        let quiet = log_active == 0;
        if quiet {
            omclog::deactivate();
            publish_log_streams();
        }
        QuietSystem(quiet)
    }
}

impl Drop for QuietSystem {
    fn drop(&mut self) {
        if self.0 {
            omclog::reactivate();
            publish_log_streams();
        }
    }
}

/// C's `omc_useStream[OMC_LOG_ASSERT]`, which the generated code's held-assert
/// note is printed under.
pub fn set_c_assert_stream(on: bool) {
    unsafe { omc_useStream[openmodelica_sim_meta::omclog::ASSERT as usize] = on as c_int };
}

pub fn publish_log_streams() {
    use openmodelica_sim_meta::omclog;
    for i in 0..omclog::N_STREAMS {
        unsafe { omc_useStream[i] = omclog::active(i as omclog::Stream) as c_int };
    }
    unsafe {
        omc_showAllWarnings = (omclog::mask() & omclog::SHOW_ALL_WARNINGS != 0) as c_int;
    }
}

/// C's `cscToCsr`: the same pattern by row. `colorCols` is left at the
/// allocation's zeros -- the caller only reads `leadindex`/`index`.
#[unsafe(no_mangle)]
pub extern "C" fn cscToCsr(csc: *const SPARSE_PATTERN, nRows: c_uint) -> *mut SPARSE_PATTERN {
    let Some(csc) = (unsafe { csc.as_ref() }) else {
        return ptr::null_mut();
    };
    let (rows, cols, nnz) = (nRows as usize, csc.sizeCols as usize, csc.nnz as usize);
    let ap = unsafe { core::slice::from_raw_parts(csc.leadindex, cols + 1) };
    let ai = unsafe { core::slice::from_raw_parts(csc.index, nnz) };
    if ap[0] != 0 || ap[cols] as usize != nnz || ai.iter().any(|&r| r as usize >= rows) {
        return ptr::null_mut();
    }
    let mut bp = vec![0u32; rows + 1];
    for &r in ai {
        bp[r as usize] += 1;
    }
    let mut cumsum = 0u32;
    for r in 0..rows {
        let n = bp[r];
        bp[r] = cumsum;
        cumsum += n;
    }
    let mut bj = vec![0u32; nnz];
    for col in 0..cols {
        for jj in ap[col] as usize..ap[col + 1] as usize {
            let row = ai[jj] as usize;
            bj[bp[row] as usize] = col as u32;
            bp[row] += 1;
        }
    }
    // Shift the running heads back into row pointers.
    let mut last = 0;
    for slot in bp.iter_mut() {
        core::mem::swap(slot, &mut last);
    }
    let csr = allocSparsePattern(nRows, csc.nnz, 0);
    unsafe {
        let d = &mut *csr;
        core::ptr::copy_nonoverlapping(bp.as_ptr(), d.leadindex, rows + 1);
        core::ptr::copy_nonoverlapping(bj.as_ptr(), d.index, nnz);
    }
    csr
}

/// C's `addSparsePair`: append one entry, `pairs` zeroed before the first call.
#[unsafe(no_mangle)]
pub extern "C" fn addSparsePair(pairs: *mut SPARSE_PAIRS, col: c_uint, row: c_uint) {
    let p = unsafe { &mut *pairs };
    if p.size == p.capacity {
        p.capacity = if p.capacity == 0 { 64 } else { 2 * p.capacity };
        let bytes = p.capacity * core::mem::size_of::<c_uint>();
        p.cols = unsafe { libc::realloc(p.cols as *mut c_void, bytes) } as *mut c_uint;
        p.rows = unsafe { libc::realloc(p.rows as *mut c_void, bytes) } as *mut c_uint;
        if p.cols.is_null() || p.rows.is_null() {
            std::process::abort();
        }
    }
    unsafe {
        *p.cols.add(p.size) = col;
        *p.rows.add(p.size) = row;
    }
    p.size += 1;
}

/// C's `sparsePatternFromPairs`: the CSC pattern of the entries, rows in the
/// order they were added; frees the entries.
#[unsafe(no_mangle)]
pub extern "C" fn sparsePatternFromPairs(pairs: *mut SPARSE_PAIRS, nCols: c_uint) -> *mut SPARSE_PATTERN {
    let p = unsafe { &mut *pairs };
    let cols = nCols as usize;
    let sp = allocSparsePattern(nCols, p.size as c_uint, 0);
    let (pc, pr) = pair_slices(p);
    let mut next = vec![0 as c_uint; cols + 1];
    for &c in pc {
        next[c as usize + 1] += 1;
    }
    for c in 0..cols {
        next[c + 1] += next[c];
    }
    unsafe {
        let d = &mut *sp;
        core::ptr::copy_nonoverlapping(next.as_ptr(), d.leadindex, cols + 1);
        for (&c, &r) in pc.iter().zip(pr) {
            *d.index.add(next[c as usize] as usize) = r;
            next[c as usize] += 1;
        }
        libc::free(p.cols as *mut c_void);
        libc::free(p.rows as *mut c_void);
    }
    *p = SPARSE_PAIRS {
        cols: ptr::null_mut(),
        rows: ptr::null_mut(),
        size: 0,
        capacity: 0,
        ..unsafe { core::mem::zeroed() }
    };
    sp
}

fn pair_slices(p: &SPARSE_PAIRS) -> (&[c_uint], &[c_uint]) {
    if p.size == 0 {
        (&[], &[])
    } else {
        unsafe {
            (
                core::slice::from_raw_parts(p.cols, p.size),
                core::slice::from_raw_parts(p.rows, p.size),
            )
        }
    }
}

/// C's `markLoopPairs`: mark the virtual columns of the entries with the loop
/// and empty the buffer.
#[unsafe(no_mangle)]
pub extern "C" fn markLoopPairs(
    pairs: *mut SPARSE_PAIRS,
    vbase: c_uint,
    nVirt: c_uint,
    vloop: *mut c_int,
    loop_: c_int,
) {
    let p = unsafe { &mut *pairs };
    if nVirt > 0 {
        let vloop = unsafe { core::slice::from_raw_parts_mut(vloop, nVirt as usize) };
        for &col in pair_slices(p).0 {
            if col >= vbase && col - vbase < nVirt {
                vloop[(col - vbase) as usize] = loop_;
            }
        }
    }
    p.size = 0;
}

#[derive(Clone, Copy, PartialEq)]
enum LoopInputsState {
    Open,
    InProgress,
    Resolved,
}

struct LoopInputs {
    cols: Vec<c_uint>,
    state: LoopInputsState,
}

fn loop_find(parent: &mut [c_uint], mut i: c_uint) -> c_uint {
    while parent[i as usize] != i {
        parent[i as usize] = parent[parent[i as usize] as usize];
        i = parent[i as usize];
    }
    i
}

/// The columns of the inputs of the block with the given root: its own columns
/// and the inputs of the blocks of other loops it uses.
fn resolve_loop_inputs(
    root: c_uint,
    direct: &[u64],
    start: &[usize],
    n_cols: c_uint,
    parent: &mut [c_uint],
    inputs: &mut [LoopInputs],
) {
    if inputs[root as usize].state != LoopInputsState::Open {
        return;
    }
    inputs[root as usize].state = LoopInputsState::InProgress;
    let mut cols = Vec::new();
    for &d in &direct[start[root as usize]..start[root as usize + 1]] {
        let enc = d as c_uint;
        if enc >= n_cols {
            let other = loop_find(parent, enc - n_cols);
            resolve_loop_inputs(other, direct, start, n_cols, parent, inputs);
            cols.extend_from_slice(&inputs[other as usize].cols);
        } else {
            cols.push(enc);
        }
    }
    cols.sort_unstable();
    cols.dedup();
    inputs[root as usize] = LoopInputs {
        cols,
        state: LoopInputsState::Resolved,
    };
}

/// C's `resolveLoopPairs`: replace the virtual variables of algebraic loops
/// (indices from `vbase` on) by the inputs of their blocks; the result is
/// sorted by column and row without duplicates.
#[unsafe(no_mangle)]
pub extern "C" fn resolveLoopPairs(
    pairs: *mut SPARSE_PAIRS,
    nCols: c_uint,
    nRows: c_uint,
    vbase: c_uint,
    nVirt: c_uint,
    vloop: *const c_int,
) {
    let nv = nVirt as usize;
    let vloop: &[c_int] = if nv == 0 {
        &[]
    } else {
        unsafe { core::slice::from_raw_parts(vloop, nv) }
    };
    let virt = |i: c_uint| (i >= vbase && i - vbase < nVirt).then(|| (i - vbase) as usize);
    let (pc, pr) = {
        let (c, r) = pair_slices(unsafe { &*pairs });
        (c.to_vec(), r.to_vec())
    };
    let mut parent: Vec<c_uint> = (0..nVirt).collect();

    // blocks: the variables of a loop connected by its equations
    for (&col, &row) in pc.iter().zip(&pr) {
        if let (Some(r), Some(c)) = (virt(row), virt(col)) {
            if vloop[r] >= 0 && vloop[r] == vloop[c] {
                let a = loop_find(&mut parent, r as c_uint);
                let b = loop_find(&mut parent, c as c_uint);
                if a != b {
                    parent[a as usize] = b;
                }
            }
        }
    }

    // direct inputs of the blocks: real columns, or nCols + variable of another loop
    let mut direct = Vec::new();
    for (&col, &row) in pc.iter().zip(&pr) {
        let Some(r) = virt(row).filter(|&r| vloop[r] >= 0) else {
            continue;
        };
        let enc = if col < nCols {
            col
        } else if let Some(c) = virt(col).filter(|&c| vloop[c] >= 0 && vloop[c] != vloop[r]) {
            nCols + c as c_uint
        } else {
            continue;
        };
        direct.push(((loop_find(&mut parent, r as c_uint) as u64) << 32) | enc as u64);
    }
    direct.sort_unstable();
    direct.dedup();
    let mut start = vec![0usize; nv + 1];
    for &d in &direct {
        start[(d >> 32) as usize + 1] += 1;
    }
    for v in 0..nv {
        start[v + 1] += start[v];
    }

    // the real entries, with the variables of loops replaced by the inputs of their blocks
    let mut inputs: Vec<LoopInputs> = (0..nv)
        .map(|_| LoopInputs {
            cols: Vec::new(),
            state: LoopInputsState::Open,
        })
        .collect();
    let mut out = Vec::with_capacity(pc.len());
    for (&col, &row) in pc.iter().zip(&pr) {
        if row >= nRows {
            continue;
        }
        if col < nCols {
            out.push(((col as u64) << 32) | row as u64);
            continue;
        }
        let Some(c) = virt(col).filter(|&c| vloop[c] >= 0) else {
            continue;
        };
        let root = loop_find(&mut parent, c as c_uint);
        resolve_loop_inputs(root, &direct, &start, nCols, &mut parent, &mut inputs);
        out.extend(
            inputs[root as usize]
                .cols
                .iter()
                .map(|&a| ((a as u64) << 32) | row as u64),
        );
    }
    out.sort_unstable();
    out.dedup();

    unsafe { (*pairs).size = 0 };
    for o in out {
        addSparsePair(pairs, (o >> 32) as c_uint, o as c_uint);
    }
}

/// C's `sortUniqueSparsePattern`: the resizable NBackend pattern can have unsorted
/// and duplicate row indices per column, which KLU does not accept.
fn sort_unique_sparse_pattern(sp: &mut SPARSE_PATTERN, cols: usize) {
    let ap = unsafe { core::slice::from_raw_parts_mut(sp.leadindex, cols + 1) };
    let index = unsafe { core::slice::from_raw_parts_mut(sp.index, sp.nnz as usize) };
    let mut out = 0usize;
    for c in 0..cols {
        let (start, end) = (ap[c] as usize, ap[c + 1] as usize);
        index[start..end].sort_unstable();
        ap[c] = out as c_uint;
        for nz in start..end {
            if nz == start || index[nz] != index[nz - 1] {
                index[out] = index[nz];
                out += 1;
            }
        }
    }
    ap[cols] = out as c_uint;
    sp.nnz = out as c_uint;
}

/// C's `computeColumnColoring`: a greedy distance-2 column coloring of the CSC
/// pattern, which the NBackend's resizable Jacobian needs because its runtime
/// pattern over-approximates the symbolic one. Colors are 1-based.
#[unsafe(no_mangle)]
pub extern "C" fn computeColumnColoring(sp: *mut SPARSE_PATTERN, nRows: c_uint, nCols: c_uint) {
    let Some(sp) = (unsafe { sp.as_mut() }) else { return };
    if sp.colorCols.is_null() {
        return;
    }
    let cols = nCols as usize;
    if cols == 0 {
        sp.maxColors = 0;
        return;
    }
    sort_unique_sparse_pattern(sp, cols);
    let color_cols = unsafe { core::slice::from_raw_parts_mut(sp.colorCols, cols) };
    let csr = cscToCsr(sp, nRows);
    if csr.is_null() {
        // C's fallback: one column per color.
        for (c, slot) in color_cols.iter_mut().enumerate() {
            *slot = c as c_uint + 1;
        }
        sp.maxColors = nCols;
        return;
    }
    let rows = nRows as usize;
    let ap = unsafe { core::slice::from_raw_parts(sp.leadindex, cols + 1) };
    let ai = unsafe { core::slice::from_raw_parts(sp.index, sp.nnz as usize) };
    let (bp, bj) = unsafe {
        let d = &*csr;
        (
            core::slice::from_raw_parts(d.leadindex, rows + 1),
            core::slice::from_raw_parts(d.index, d.nnz as usize),
        )
    };
    // `forbidden[k]`: color `k` is taken by a column sharing a row with this one.
    let mut forbidden = vec![false; cols + 2];
    let mut set_colors: Vec<usize> = Vec::with_capacity(cols);
    let mut max_color = 0;
    for c in 0..cols {
        set_colors.clear();
        for nz in ap[c] as usize..ap[c + 1] as usize {
            let row = ai[nz] as usize;
            if row >= rows {
                continue;
            }
            for nz2 in bp[row] as usize..bp[row + 1] as usize {
                let c2 = bj[nz2] as usize;
                if c2 >= c {
                    continue;
                }
                let used = color_cols[c2] as usize;
                if used > 0 && used <= cols && !forbidden[used] {
                    forbidden[used] = true;
                    set_colors.push(used);
                }
            }
        }
        let mut color = 1;
        while color <= cols && forbidden[color] {
            color += 1;
        }
        color_cols[c] = color as c_uint;
        max_color = max_color.max(color as c_uint);
        for &k in &set_colors {
            forbidden[k] = false;
        }
    }
    sp.maxColors = max_color;
    freeSparsePattern(csr);
}

/// C's `sortSparseColumns`: KLU and the pattern printers need each column's row
/// indices ascending, which the NBackend fills in equation order.
#[unsafe(no_mangle)]
pub extern "C" fn sortSparseColumns(sp: *mut SPARSE_PATTERN, nCols: c_uint) {
    let Some(sp) = (unsafe { sp.as_mut() }) else { return };
    let cols = nCols as usize;
    let ap = unsafe { core::slice::from_raw_parts(sp.leadindex, cols + 1) };
    let index = unsafe { core::slice::from_raw_parts_mut(sp.index, sp.nnz as usize) };
    for c in 0..cols {
        let (start, end) = (ap[c] as usize, ap[c + 1] as usize);
        if end > start + 1 {
            index[start..end].sort_unstable();
        }
    }
}

/// The static data of the init file, which C keeps in `modelData->staticData`.
/// One model per process.
static STATIC_DATA: std::sync::Mutex<StaticData> = std::sync::Mutex::new(StaticData::new());

struct StaticData {
    jacobians: Vec<omc_init::Jacobian>,
    nonlinear_systems: Vec<omc_init::NonlinearSystem>,
    linear_systems: Vec<omc_init::LinearSystem>,
    zero_crossings: Vec<omc_init::ZeroCrossing>,
    relations: Vec<String>,
}

impl StaticData {
    const fn new() -> Self {
        StaticData {
            jacobians: Vec::new(),
            nonlinear_systems: Vec::new(),
            linear_systems: Vec::new(),
            zero_crossings: Vec::new(),
            relations: Vec::new(),
        }
    }

    fn jacobian(&self, name: &str) -> Option<&omc_init::Jacobian> {
        let i = self.jacobians.binary_search_by(|j| j.name.as_str().cmp(name)).ok()?;
        Some(&self.jacobians[i])
    }
}

fn static_data() -> std::sync::MutexGuard<'static, StaticData> {
    STATIC_DATA.lock().unwrap_or_else(|e| e.into_inner())
}

/// C's `readStaticModelData`, sorted for the lookups.
pub fn set_static_data(file: &omc_init::InitFile) {
    let mut s = StaticData {
        jacobians: file.jacobians.clone(),
        nonlinear_systems: file.nonlinear_systems.clone(),
        linear_systems: file.linear_systems.clone(),
        zero_crossings: file.zero_crossings.clone(),
        relations: file.relations.clone(),
    };
    s.jacobians.sort_by(|a, b| a.name.cmp(&b.name));
    s.nonlinear_systems.sort_by_key(|n| n.equation_index);
    s.linear_systems.sort_by_key(|l| l.equation_index);
    *static_data() = s;
}

fn find_system<T>(systems: &[T], index: modelica_integer, key: impl Fn(&T) -> u32) -> Option<&T> {
    let i = systems.binary_search_by_key(&(index as u32), key).ok()?;
    Some(&systems[i])
}

/// The zero crossings and the descriptions of the relations, which C gets with
/// `zeroCrossingDescription` and `relationDescription`.
pub fn event_descriptions() -> (Vec<omc_init::ZeroCrossing>, Vec<String>) {
    let s = static_data();
    (s.zero_crossings.clone(), s.relations.clone())
}

/// Unlocks the data first: `throw` does not return.
fn throw_no_static_data(
    s: std::sync::MutexGuard<'static, StaticData>,
    threadData: *mut threadData_t,
    index: modelica_integer,
) -> ! {
    drop(s);
    crate::throw(
        threadData,
        &format!("The init file has no static data of the system {index}."),
    )
}

/// A copy of the sparsity pattern and coloring of the Jacobian `name`.
#[unsafe(no_mangle)]
pub extern "C" fn omc_jacobian_sparsity(
    _data: *mut DATA,
    threadData: *mut threadData_t,
    name: *const c_char,
) -> *mut SPARSE_PATTERN {
    let name = cstr(name);
    let s = static_data();
    let Some(j) = s.jacobian(&name).filter(|j| !j.leadindex.is_empty()) else {
        drop(s);
        crate::throw(
            threadData,
            &format!("The init file has no sparsity pattern of the Jacobian {name}."),
        );
    };
    sparse_pattern(j)
}

fn sparse_pattern(j: &omc_init::Jacobian) -> *mut SPARSE_PATTERN {
    let columns = j.color_cols.len();
    let p = allocSparsePattern(columns as c_uint, j.index.len() as c_uint, j.num_colors);
    unsafe {
        let s = &mut *p;
        core::ptr::copy_nonoverlapping(j.leadindex.as_ptr(), s.leadindex, columns + 1);
        core::ptr::copy_nonoverlapping(j.index.as_ptr(), s.index, j.index.len());
        core::ptr::copy_nonoverlapping(j.color_cols.as_ptr(), s.colorCols, columns);
    }
    p
}

/// A `malloc`ed copy, as the runtime frees the arrays of a `NONLINEAR_PATTERN`.
fn malloc_copy(v: &[u32]) -> *mut c_uint {
    let p = unsafe { libc::malloc(v.len().max(1) * 4) } as *mut c_uint;
    unsafe { core::ptr::copy_nonoverlapping(v.as_ptr(), p, v.len()) };
    p
}

fn nonlinear_pattern(n: &omc_init::NonlinearPattern) -> *mut NONLINEAR_PATTERN {
    let p = unsafe { libc::malloc(core::mem::size_of::<NONLINEAR_PATTERN>()) } as *mut NONLINEAR_PATTERN;
    unsafe {
        p.write(NONLINEAR_PATTERN {
            numberOfVars: (n.index_var.len() - 1) as c_uint,
            numberOfEqns: (n.index_eqn.len() - 1) as c_uint,
            numberOfNonlinear: n.columns.len() as c_uint,
            indexVar: malloc_copy(&n.index_var),
            indexEqn: malloc_copy(&n.index_eqn),
            columns: malloc_copy(&n.columns),
            rows: malloc_copy(&n.rows),
            ..core::mem::zeroed()
        })
    };
    p
}

/// C's `initializeStaticNLSData` (`arrayIndex.c`): the nominal, min and max of
/// the iteration variables, and the patterns of the Jacobian.
#[unsafe(no_mangle)]
pub extern "C" fn initializeStaticNLSData(
    data: *mut DATA,
    threadData: *mut threadData_t,
    sysData: *mut NONLINEAR_SYSTEM_DATA,
    initSparsePattern: modelica_boolean,
    initNonlinearPattern: modelica_boolean,
) {
    let (si, md, sys) = unsafe { (&*(*data).simulationInfo, &*(*data).modelData, &mut *sysData) };
    let s = static_data();
    let Some(nls) = find_system(&s.nonlinear_systems, sys.equationIndex, |n| n.equation_index) else {
        throw_no_static_data(s, threadData, sys.equationIndex);
    };
    for (i, v) in nls.values.chunks_exact(3).enumerate() {
        let (kind, index, element) = (v[0], v[1] as usize, v[2] as usize);
        let (nominal, sign, min, max) = match kind {
            1 | 2 => {
                let k = if kind == 2 {
                    VAR_KIND_PARAMETER
                } else {
                    VAR_KIND_VARIABLE
                };
                let scalar = real_scalar_index(si, k, index, element);
                let r = |pick: fn(&REAL_ATTRIBUTE) -> &real_array, f| real_attribute(si, md, k, scalar, pick, f);
                (
                    r(|a| &a.positiveNominal, 1.0),
                    Some(r(|a| &a.nominalSign, 1.0)),
                    r(|a| &a.min, -f64::MAX),
                    r(|a| &a.max, f64::MAX),
                )
            }
            3 | 4 => {
                let vars = if kind == 4 {
                    md.integerParameterData
                } else {
                    md.integerVarsData
                };
                let a = unsafe { &(*vars.add(index)).attribute };
                let get = |x: &integer_array, f: f64| match x.n_elements() {
                    0 => f,
                    _ => x.elem_at::<modelica_integer>(element, 0) as f64,
                };
                (1.0, None, get(&a.min, -f64::MAX), get(&a.max, f64::MAX))
            }
            _ => (1.0, None, -f64::MAX, f64::MAX),
        };
        unsafe {
            *sys.positiveNominal.add(i) = nominal;
            if let Some(sign) = sign {
                *sys.nominalSign.add(i) = sign;
            }
            *sys.min.add(i) = min;
            *sys.max.add(i) = max;
        }
    }
    let jac = s.jacobian(&nls.jacobian);
    if initSparsePattern != 0 {
        sys.sparsePattern = match jac {
            Some(j) if !j.leadindex.is_empty() => sparse_pattern(j),
            _ => ptr::null_mut(),
        };
    }
    if initNonlinearPattern != 0
        && let Some(n) = jac.and_then(|j| j.nonlinear.as_ref())
    {
        sys.nonlinearPattern = nonlinear_pattern(n);
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn freeStaticNLSData(
    _data: *mut DATA,
    _threadData: *mut threadData_t,
    sysData: *mut NONLINEAR_SYSTEM_DATA,
) {
    let sys = unsafe { &mut *sysData };
    freeSparsePattern(core::mem::replace(&mut sys.sparsePattern, ptr::null_mut()));
}

/// The scalar index of element `element` of the Real variable or parameter
/// `array_index`.
fn real_scalar_index(si: &SIMULATION_INFO, kind: c_int, array_index: usize, element: usize) -> usize {
    let first = if kind == VAR_KIND_PARAMETER {
        si.realParamsIndex
    } else {
        si.realVarsIndex
    };
    unsafe { *first.add(array_index) + element }
}

/// The positions of the systems in the init file must cover all of them.
fn check_positions(threadData: *mut threadData_t, what: &str, set: &[bool]) {
    if let Some(i) = set.iter().position(|s| !s) {
        crate::throw(
            threadData,
            &format!("The init file has no {what} system at position {i}."),
        );
    }
}

/// C's `nonlinearSystemsFromInitFile` (`arrayIndex.c`).
pub fn nonlinear_systems_from_init_file(data: *mut DATA, threadData: *mut threadData_t) {
    let (md, si, cb) = unsafe { (&*(*data).modelData, &*(*data).simulationInfo, &*(*data).callback) };
    let n = md.nNonLinearSystems.max(0) as usize;
    let mut set = vec![false; n];
    let s = static_data();
    if let Some(r) = s.nonlinear_systems.iter().find(|r| r.position as usize >= n) {
        let msg = format!(
            "The init file has nonlinear system {} at position {} of {n}.",
            r.equation_index, r.position
        );
        drop(s);
        crate::throw(threadData, &msg);
    }
    for r in &s.nonlinear_systems {
        let p = r.position as usize;
        let (f, sys) = unsafe {
            (
                &*cb.nonlinearSystemFunctions.add(p),
                &mut *si.nonlinearSystemData.add(p),
            )
        };
        sys.equationIndex = r.equation_index as modelica_integer;
        sys.size = r.size as modelica_integer;
        sys.matrixFormat = r.matrix_format as c_int;
        sys.homotopySupport = (r.flags & 1 != 0) as modelica_boolean;
        sys.mixedSystem = (r.flags & 2 != 0) as modelica_boolean;
        sys.jacobianIndex = r.jacobian_index as modelica_integer;
        sys.residualFunc = f.residualFunc;
        sys.residualFuncConstraints = f.residualFuncConstraints;
        sys.strictTearingFunctionCall = f.strictTearingFunctionCall;
        sys.analyticalJacobianColumn = f.analyticalJacobianColumn;
        sys.initialAnalyticalJacobian = f.initialAnalyticalJacobian;
        sys.initializeStaticNLSData = f.initializeStaticNLSData.or(Some(initializeStaticNLSData));
        sys.freeStaticNLSData = f.freeStaticNLSData.or(Some(freeStaticNLSData));
        sys.getIterationVars = f.getIterationVars;
        sys.checkConstraints = f.checkConstraints;
        sys.updateSize = f.updateSize;
        sys.torn_plus_residual_size = r.equations.len() as modelica_integer;
        let eqs = unsafe { libc::malloc((r.equations.len() + 1) * core::mem::size_of::<c_int>()) } as *mut c_int;
        for (k, &e) in r.equations.iter().enumerate() {
            unsafe { *eqs.add(k) = e as c_int };
        }
        sys.eqn_simcode_indices = eqs;
        set[p] = true;
    }
    drop(s);
    check_positions(threadData, "nonlinear", &set);
}

/// C's `linearSystemsFromInitFile` (`arrayIndex.c`).
pub fn linear_systems_from_init_file(data: *mut DATA, threadData: *mut threadData_t) {
    let (md, si, cb) = unsafe { (&*(*data).modelData, &*(*data).simulationInfo, &*(*data).callback) };
    let n = md.nLinearSystems.max(0) as usize;
    let mut set = vec![false; n];
    let s = static_data();
    if let Some(r) = s.linear_systems.iter().find(|r| r.position as usize >= n) {
        let msg = format!(
            "The init file has linear system {} at position {} of {n}.",
            r.equation_index, r.position
        );
        drop(s);
        crate::throw(threadData, &msg);
    }
    for r in &s.linear_systems {
        let p = r.position as usize;
        let (f, sys) = unsafe { (&*cb.linearSystemFunctions.add(p), &mut *si.linearSystemData.add(p)) };
        sys.equationIndex = r.equation_index as modelica_integer;
        sys.size = r.size as modelica_integer;
        sys.nnz = r.nnz as modelica_integer;
        sys.matrixFormat = r.matrix_format as c_int;
        sys.method = r.method as modelica_integer;
        sys.jacobianIndex = r.jacobian_index as modelica_integer;
        sys.setA = f.setA;
        sys.setb = f.setb;
        sys.residualFunc = f.residualFunc;
        sys.analyticalJacobianColumn = f.analyticalJacobianColumn;
        sys.initialAnalyticalJacobian = f.initialAnalyticalJacobian;
        sys.strictTearingFunctionCall = f.strictTearingFunctionCall;
        sys.checkConstraints = f.checkConstraints;
        sys.updateSize = f.updateSize;
        set[p] = true;
    }
    drop(s);
    check_positions(threadData, "linear", &set);
}

/// C's `initializeStaticLSData` (`arrayIndex.c`).
pub fn initialize_static_ls_data(
    data: *mut DATA,
    threadData: *mut threadData_t,
    linearSystemData: *mut LINEAR_SYSTEM_DATA,
) {
    let (si, md, ls) = unsafe { (&*(*data).simulationInfo, &*(*data).modelData, &mut *linearSystemData) };
    let s = static_data();
    let Some(sys) = find_system(&s.linear_systems, ls.equationIndex, |l| l.equation_index) else {
        throw_no_static_data(s, threadData, ls.equationIndex);
    };
    let mut i = 0;
    for &[_, idx, element, len, kind] in &sys.runs {
        let k = if kind == 2 {
            VAR_KIND_PARAMETER
        } else {
            VAR_KIND_VARIABLE
        };
        // -1: a whole resizable array, its size at runtime
        let len = if len >= 0 {
            len as usize
        } else {
            real_scalar_index(si, k, idx as usize + 1, 0) - real_scalar_index(si, k, idx as usize, 0)
        };
        for j in 0..len {
            let (nominal, min, max) = match kind {
                0 => (1.0, -f64::MAX, f64::MAX),
                _ => {
                    let x = real_scalar_index(si, k, idx as usize, element as usize + j);
                    (
                        real_attribute(si, md, k, x, |a| &a.positiveNominal, 1.0),
                        real_attribute(si, md, k, x, |a| &a.min, -f64::MAX),
                        real_attribute(si, md, k, x, |a| &a.max, f64::MAX),
                    )
                }
            };
            unsafe {
                *ls.positiveNominal.add(i) = nominal;
                *ls.min.add(i) = min;
                *ls.max.add(i) = max;
            }
            i += 1;
        }
    }
}

/// C's `EVAL_DAG` (`eval_dep.c`): which equation solves each variable, and which
/// equations each one reads from. Only the runtime looks inside it, so it is a
/// Rust value behind `modelData->dag` / `JACOBIAN.dag`.
pub struct EvalDag {
    map_var_to_eq: Vec<usize>,
    eq_dep: Vec<Vec<usize>>,
}

/// C's `EVAL_SELECTION`, which the generated `functionODE` reads `n` and `idx` of.
#[repr(C)]
pub struct EVAL_SELECTION {
    pub n: usize,
    pub idx: *mut usize,
    pub dag: *mut c_void,
}

const NO_INDEX: usize = usize::MAX;

/// `buildVarNameHashTable` + the two passes `buildEvalDAG_ODE`/`_Jac` share.
fn build_eval_dag(md: *mut MODEL_DATA, n_vars: usize, n_eqns: usize, ixs: *const usize) -> *mut c_void {
    use std::collections::HashMap;
    use std::collections::hash_map::Entry;
    let md = unsafe { &mut *md };
    // name -> (variable index, solving equation), the first variable of a name.
    let mut table: HashMap<&core::ffi::CStr, (usize, usize)> = HashMap::new();
    for i in 0..md.nVariablesReal.max(0) as usize {
        let info = unsafe { &(*md.realVarsData.add(i)).info };
        let name = unsafe { core::ffi::CStr::from_ptr(info.name) };
        let var = if info.id >= 1000 {
            (info.id - 1000) as usize
        } else {
            NO_INDEX
        };
        if let Entry::Vacant(v) = table.entry(name) {
            v.insert((var, NO_INDEX));
        }
    }
    let ixs = unsafe { core::slice::from_raw_parts(ixs, n_eqns) };
    let cstrs = |p: *const *const c_char, n: c_int| -> Vec<&'static core::ffi::CStr> {
        (0..n.max(0) as usize)
            .map(|j| unsafe { core::ffi::CStr::from_ptr(*p.add(j)) })
            .collect()
    };
    let mut map_var_to_eq = vec![NO_INDEX; n_vars];
    for (i, &ix) in ixs.iter().enumerate() {
        let eq = crate::equation_info::modelInfoGetEquation(&mut md.modelDataXml, ix);
        for name in cstrs(eq.vars, eq.numVar) {
            let Some(entry) = table.get_mut(name) else { continue };
            if entry.0 == NO_INDEX {
                continue;
            }
            if entry.1 != NO_INDEX {
                omclog::error!(
                    omclog::STDOUT,
                    true,
                    "Variable {} is solved in more than one equation.",
                    name.to_string_lossy(),
                );
                omclog::error!(omclog::STDOUT, false, "originally solved in {}, now in {}", entry.1, i);
                omclog::close(omclog::STDOUT);
            } else {
                entry.1 = i;
            }
            if entry.0 < n_vars {
                map_var_to_eq[entry.0] = i;
            }
        }
    }
    let eq_dep = ixs
        .iter()
        .map(|&ix| {
            let eq = crate::equation_info::modelInfoGetEquation(&mut md.modelDataXml, ix);
            cstrs(eq.varsUsed, eq.numVarUsed)
                .iter()
                .map(|u| table.get(u).map_or(NO_INDEX, |e| e.1))
                .collect()
        })
        .collect();
    Box::into_raw(Box::new(EvalDag { map_var_to_eq, eq_dep })) as *mut c_void
}

#[unsafe(no_mangle)]
pub extern "C" fn buildEvalDAG_ODE(modelData: *mut MODEL_DATA, nEqns: usize, ixs: *const usize) {
    let n_vars = unsafe { (*modelData).nVariablesReal.max(0) as usize };
    let dag = build_eval_dag(modelData, n_vars, nEqns, ixs);
    unsafe { (*modelData).dag = dag };
}

#[unsafe(no_mangle)]
pub extern "C" fn buildEvalDAG_Jac(
    jacobian: *mut JACOBIAN,
    modelData: *mut MODEL_DATA,
    nEqns: usize,
    ixs: *const usize,
) {
    let n_vars = unsafe { (*jacobian).sizeRows + (*jacobian).sizeTmpVars };
    let dag = build_eval_dag(modelData, n_vars, nEqns, ixs);
    unsafe { (*jacobian).dag = dag };
}

/// A selection over `modelData->dag`: C's `allocEvalSelection` with the DAG's
/// `select` work array.
pub struct EvalSelection {
    pub sel: Box<EVAL_SELECTION>,
    idx: Vec<usize>,
    select: Vec<bool>,
}

impl EvalSelection {
    pub fn new(dag: *mut c_void) -> Option<Self> {
        let d = unsafe { (dag as *const EvalDag).as_ref()? };
        let mut idx = vec![0usize; d.eq_dep.len()];
        let sel = Box::new(EVAL_SELECTION {
            n: 0,
            idx: idx.as_mut_ptr(),
            dag,
        });
        Some(EvalSelection {
            sel,
            idx,
            select: vec![false; d.eq_dep.len()],
        })
    }

    /// C's `updateEvalSelection`: the equations solving the derivatives of
    /// `fast` (the state indices), then everything they depend on
    /// (`activateEvalDependencies`).
    pub fn select_states(&mut self, fast: &[usize], n_states: usize) {
        let dag = unsafe { &*(self.sel.dag as *const EvalDag) };
        self.select.fill(false);
        for &k in fast {
            let eq = dag.map_var_to_eq.get(k + n_states).copied().unwrap_or(NO_INDEX);
            if eq != NO_INDEX {
                self.select[eq] = true;
            }
        }
        for i in (0..dag.eq_dep.len()).rev() {
            if self.select[i] {
                for &dep in &dag.eq_dep[i] {
                    if dep != NO_INDEX {
                        self.select[dep] = true;
                    }
                }
            }
        }
        let mut n = 0;
        for (i, &on) in self.select.iter().enumerate() {
            if on {
                self.idx[n] = i;
                n += 1;
            }
        }
        self.sel.n = n;
    }
}

// ---------------------------------------------------------------------------
// Event-triggering math functions (`model_help.c`). Their argument is held over
// a continuous step and only refreshed on a discrete call, so `integer(x)` is a
// step function the integrator sees as constant between events.
// ---------------------------------------------------------------------------

/// Whether the model is in a discrete evaluation, where the held values refresh.
fn discrete_call(data: *mut DATA) -> bool {
    let si = unsafe { &*(*data).simulationInfo };
    si.discreteCall != 0 && si.solveContinuous == 0
}

fn math_pre(data: *mut DATA, index: modelica_integer) -> *mut f64 {
    unsafe { (*(*data).simulationInfo).mathEventsValuePre.add(index as usize) }
}

#[unsafe(no_mangle)]
pub extern "C" fn _event_integer(x: f64, index: modelica_integer, data: *mut DATA) -> modelica_integer {
    let slot = math_pre(data, index);
    if discrete_call(data) {
        unsafe { *slot = x.floor() };
    }
    unsafe { *slot as modelica_integer }
}

#[unsafe(no_mangle)]
pub extern "C" fn _event_floor(x: f64, index: modelica_integer, data: *mut DATA) -> f64 {
    let slot = math_pre(data, index);
    if discrete_call(data) {
        unsafe { *slot = x };
    }
    unsafe { *slot }.floor()
}

#[unsafe(no_mangle)]
pub extern "C" fn _event_ceil(x: f64, index: modelica_integer, data: *mut DATA) -> f64 {
    let slot = math_pre(data, index);
    if discrete_call(data) {
        unsafe { *slot = x };
    }
    unsafe { *slot }.ceil()
}

#[unsafe(no_mangle)]
pub extern "C" fn _event_mod_integer(
    x1: modelica_integer,
    x2: modelica_integer,
    index: modelica_integer,
    data: *mut DATA,
    _threadData: *mut threadData_t,
) -> modelica_integer {
    if discrete_call(data) {
        unsafe {
            *math_pre(data, index) = x1 as f64;
            *math_pre(data, index + 1) = x2 as f64;
        }
    }
    let tmp = x1 % x2;
    if (x2 > 0 && tmp < 0) || (x2 < 0 && tmp > 0) {
        tmp + x2
    } else {
        tmp
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn _event_mod_real(
    x1: f64,
    x2: f64,
    index: modelica_integer,
    data: *mut DATA,
    _threadData: *mut threadData_t,
) -> f64 {
    if discrete_call(data) {
        unsafe {
            *math_pre(data, index) = x1;
            *math_pre(data, index + 1) = x2;
        }
    }
    x1 - _event_floor(x1 / x2, index + 2, data) * x2
}

#[unsafe(no_mangle)]
pub extern "C" fn _event_div_integer(
    x1: modelica_integer,
    x2: modelica_integer,
    index: modelica_integer,
    data: *mut DATA,
    threadData: *mut threadData_t,
) -> modelica_integer {
    if discrete_call(data) {
        unsafe {
            *math_pre(data, index) = x1 as f64;
            *math_pre(data, index + 1) = x2 as f64;
        }
    }
    let (v1, v2) = unsafe {
        (
            *math_pre(data, index) as modelica_integer,
            *math_pre(data, index + 1) as modelica_integer,
        )
    };
    if v2 == 0 {
        let time = unsafe { (**(*data).localData).timeValue };
        // C's `%f`, so the message does not turn on the event time's last bits.
        crate::throw(
            threadData,
            &format!("event_div_integer failed at time {time:.6} because x2 is zero!"),
        );
    }
    v1 / v2
}

#[unsafe(no_mangle)]
pub extern "C" fn _event_div_real(
    x1: f64,
    x2: f64,
    index: modelica_integer,
    data: *mut DATA,
    _threadData: *mut threadData_t,
) -> f64 {
    if discrete_call(data) {
        unsafe {
            *math_pre(data, index) = x1;
            *math_pre(data, index + 1) = x2;
        }
    }
    let (v1, v2) = unsafe { (*math_pre(data, index), *math_pre(data, index + 1)) };
    (v1 / v2).trunc()
}

// ---------------------------------------------------------------------------
// Attribute lookup by scalar index (`arrayIndex.c`): the generated code asks for
// the declared `start` / `nominal` / `min` / `max` of a scalarized variable.
// ---------------------------------------------------------------------------

/// `enum var_kind` (util/varinfo.h): only a parameter reads a different array.
const VAR_KIND_VARIABLE: c_int = 2;
const VAR_KIND_PARAMETER: c_int = 3;

/// Which `real_array` attribute of which variable a `(kind, scalar index)` names.
fn real_attribute(
    si: &SIMULATION_INFO,
    md: &MODEL_DATA,
    kind: c_int,
    scalar_idx: usize,
    pick: impl Fn(&REAL_ATTRIBUTE) -> &real_array,
    fallback: f64,
) -> f64 {
    let (rev, data) = match kind {
        VAR_KIND_PARAMETER => (si.realParamsReverseIndex, md.realParameterData),
        _ => (si.realVarsReverseIndex, md.realVarsData),
    };
    unsafe {
        let ix = &*rev.add(scalar_idx);
        pick(&(*data.add(ix.array_idx)).attribute).real_at(ix.dim_idx, fallback)
    }
}

/// `getStartFromScalarIdx` / `getMinFromScalarIdx` / `getMaxFromScalarIdx` take a
/// `var_type` before the kind; the nominal getters do not.
#[unsafe(no_mangle)]
pub extern "C" fn getStartFromScalarIdx(
    simulationInfo: *const SIMULATION_INFO,
    modelData: *const MODEL_DATA,
    _ty: c_int,
    kind: c_int,
    scalar_idx: usize,
) -> f64 {
    real_attribute(
        unsafe { &*simulationInfo },
        unsafe { &*modelData },
        kind,
        scalar_idx,
        |a| &a.start,
        0.0,
    )
}

#[unsafe(no_mangle)]
pub extern "C" fn getMinFromScalarIdx(
    simulationInfo: *const SIMULATION_INFO,
    modelData: *const MODEL_DATA,
    _ty: c_int,
    kind: c_int,
    scalar_idx: usize,
) -> f64 {
    real_attribute(
        unsafe { &*simulationInfo },
        unsafe { &*modelData },
        kind,
        scalar_idx,
        |a| &a.min,
        -f64::MAX,
    )
}

#[unsafe(no_mangle)]
pub extern "C" fn getMaxFromScalarIdx(
    simulationInfo: *const SIMULATION_INFO,
    modelData: *const MODEL_DATA,
    _ty: c_int,
    kind: c_int,
    scalar_idx: usize,
) -> f64 {
    real_attribute(
        unsafe { &*simulationInfo },
        unsafe { &*modelData },
        kind,
        scalar_idx,
        |a| &a.max,
        f64::MAX,
    )
}

#[unsafe(no_mangle)]
pub extern "C" fn getPositiveNominalFromScalarIdx(
    simulationInfo: *const SIMULATION_INFO,
    modelData: *const MODEL_DATA,
    kind: c_int,
    scalar_idx: usize,
) -> f64 {
    real_attribute(
        unsafe { &*simulationInfo },
        unsafe { &*modelData },
        kind,
        scalar_idx,
        |a| &a.positiveNominal,
        1.0,
    )
}

#[unsafe(no_mangle)]
pub extern "C" fn getNominalSignFromScalarIdx(
    simulationInfo: *const SIMULATION_INFO,
    modelData: *const MODEL_DATA,
    kind: c_int,
    scalar_idx: usize,
) -> f64 {
    real_attribute(
        unsafe { &*simulationInfo },
        unsafe { &*modelData },
        kind,
        scalar_idx,
        |a| &a.nominalSign,
        1.0,
    )
}

/// `modelDataXml.fileName` as C's `populateModelInfo` sets it: `name` in the
/// resources of an FMU, whose runtime set `resourcesDir` before the model's
/// setup, else `name` itself.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn omc_model_info_file(md: *mut MODEL_DATA, name: *const c_char) {
    unsafe {
        let md = &mut *md;
        let strdup = omc_alloc_interface_rc.malloc_strdup.expect("omc_alloc_interface_rc");
        md.modelDataXml.fileName = if md.resourcesDir.is_null() {
            strdup(name)
        } else {
            let dir = core::ffi::CStr::from_ptr(md.resourcesDir).to_string_lossy();
            let name = core::ffi::CStr::from_ptr(name).to_string_lossy();
            let path = std::ffi::CString::new(format!("{dir}/{name}")).unwrap_or_default();
            strdup(path.as_ptr())
        } as *const c_char;
    }
}
