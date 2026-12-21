//! Linear systems: `initializeLinearSystems`, `solve_linear_system` and the
//! generic dense Jacobian evaluation a torn one needs.
//!
//! Port of `simulation/solver/linearSystem.c` + `linearSolverLapack.c` +
//! `jacobian_util.c`'s `evalJacobian`, over the same `LINEAR_SYSTEM_DATA` the
//! generated code fills. The factorization is `openmodelica_lapack`'s `dgesv`,
//! which is the LAPACK the wasm-jit runtime factors with too, so a system gets
//! the same pivot order and `INFO` on either target.

use core::ffi::{c_int, c_void};

use openmodelica_solvers::{klu, omclog, sysstat};

use crate::abi::*;
use crate::model_data::calloc;

/// `OMC_MATRIX_SPARSE` (simulation_data.h).
const OMC_MATRIX_SPARSE: c_int = 1;

/// `enum EVAL_CONTEXT` (util/context.h), as `openmodelica_nls` numbers them.
pub const CONTEXT_ALGEBRAIC: c_int = openmodelica_nls::CONTEXT_ALGEBRAIC as c_int;
pub const CONTEXT_SYM_JACOBIAN: c_int = openmodelica_nls::CONTEXT_SYM_JACOBIAN as c_int;

/// The scratch one dense system needs between calls, kept where C keeps its
/// solver data.
struct LapackData {
    ipiv: Vec<i32>,
    /// The factored copy of `A`, so the solve can reuse it across the columns of
    /// a symbolic Jacobian evaluation (C's `reuseMatrixJac`).
    lu: Vec<f64>,
    /// The previous iterate, for a `method == 1` (torn) system.
    work: Vec<f64>,
    b: Vec<f64>,
    jac: Vec<f64>,
}

/// C's `DATA_KLU`: the compressed matrix the generated `setA` fills through
/// [`set_a_element_klu`], and the factorization over its pattern.
struct KluData {
    /// CSR of `A` for `method == 0`, CSC of `-J` for a torn system.
    ap: Vec<i32>,
    ai: Vec<i32>,
    ax: Vec<f64>,
    work: Vec<f64>,
    /// Analyzed at the first solve, once the pattern is filled.
    fact: Option<klu::Factorization>,
}

/// A raw pointer, not a borrow of `ls`: the scratch and the system's own arrays
/// are used side by side throughout a solve.
fn solver_data(ls: &LINEAR_SYSTEM_DATA) -> *mut LapackData {
    ls.solverData[0] as *mut LapackData
}

fn klu_data(ls: &LINEAR_SYSTEM_DATA) -> *mut KluData {
    ls.solverData[0] as *mut KluData
}

#[cfg(feature = "fmi")]
/// C's `initializeLinearSystems`: allocate each system's `A`/`b`/attribute
/// arrays, install the element setters the generated `setA`/`setb` call, and let
/// the model fill in its static data.
/// What [`initialize_linear_systems`] allocated per system.
pub fn free_linear_systems(data: *mut DATA) {
    let md = unsafe { &*(*data).modelData };
    let si = unsafe { &mut *(*data).simulationInfo };
    if si.linearSystemData.is_null() {
        return;
    }
    for i in 0..md.nLinearSystems.max(0) as usize {
        let ls = unsafe { &mut *si.linearSystemData.add(i) };
        for p in [
            &mut ls.b,
            &mut ls.x,
            &mut ls.positiveNominal,
            &mut ls.min,
            &mut ls.max,
            &mut ls.A,
        ] {
            unsafe { libc::free(core::mem::replace(p, core::ptr::null_mut()) as *mut c_void) };
        }
        let scratch = core::mem::replace(&mut ls.solverData[0], core::ptr::null_mut());
        if !scratch.is_null() {
            if ls.useSparseSolver != 0 {
                drop(unsafe { Box::from_raw(scratch as *mut KluData) });
            } else {
                drop(unsafe { Box::from_raw(scratch as *mut LapackData) });
            }
        }
    }
}

pub fn initialize_linear_systems(data: *mut DATA, thread_data: *mut threadData_t) {
    let md = unsafe { &*(*data).modelData };
    let si = unsafe { &mut *(*data).simulationInfo };
    // C prints the header whatever the count is; only the loop is conditional.
    omclog::info(omclog::LS, true, "initialize linear system solvers");
    omclog::info!(omclog::LS, false, "{} linear systems", md.nLinearSystems);
    let (ls_flag, lss_flag) = openmodelica_sim_meta::simflags::with_flags(|f| (f.ls.is_some(), f.lss.is_some()));
    if si.lssMethod == LSS_DEFAULT && klu::AVAILABLE {
        si.lssMethod = LSS_KLU;
    }
    for i in 0..md.nLinearSystems as usize {
        let ls = unsafe { &mut *si.linearSystemData.add(i) };
        if let Some(f) = ls.updateSize {
            ls.size = unsafe { f(data, thread_data) } as _;
        }
        let size = ls.size.max(0) as usize;
        ls.totalTime = 0.0;
        ls.failed = 0;
        ls.logActive = 1;
        ls.b = calloc(size.max(1));
        ls.x = match ls.updateSize {
            Some(_) => calloc(size.max(1)),
            None => core::ptr::null_mut(),
        };
        ls.positiveNominal = calloc(size.max(1));
        ls.min = calloc(size.max(1));
        ls.max = calloc(size.max(1));

        if ls.method == 1 {
            let jacobian = unsafe { si.analyticJacobians.add(ls.jacobianIndex.max(0) as usize) };
            let failed = match ls.initialAnalyticalJacobian {
                Some(f) => (unsafe { f(data, thread_data, jacobian) }) != 0,
                None => true,
            };
            if failed {
                ls.jacobianIndex = -1;
                crate::throw(
                    thread_data,
                    &format!(
                        "Failed to initialize the jacobian for torn linear system {}.",
                        ls.equationIndex
                    ),
                );
            }
            let j = unsafe { &*jacobian };
            if j.sizeRows != size || j.sizeCols != size {
                ls.jacobianIndex = -1;
                crate::throw(
                    thread_data,
                    &format!(
                        "Jacobian of torn linear system {} is {}x{}, but the system has size {size}.",
                        ls.equationIndex, j.sizeRows, j.sizeCols
                    ),
                );
            }
            ls.nnz = unsafe { (*j.sparsePattern).nnz } as modelica_integer;
            ls.jacobian = jacobian;
        }

        // `-ls` reaches klu too, so naming a solver can override the format.
        let nnz = ls.nnz.max(0) as usize;
        ls.useSparseSolver = if lss_flag {
            1
        } else if ls_flag {
            0
        } else if let Some(sparse) = openmodelica_solvers::solverflags::lss_override(size, nnz) {
            if sparse {
                let t = openmodelica_solvers::solverflags::sparse_thresholds();
                omclog::info!(
                    omclog::STDOUT,
                    false,
                    "Using sparse solver for linear system {i} ({}),\nbecause density of {:.3} is under threshold of {:.3} or size of {size} exceeds threshold of {}.",
                    ls.equationIndex,
                    nnz as f64 / (size as f64 * size as f64),
                    t.lss_max_density,
                    t.lss_min_size,
                );
            }
            sparse as modelica_boolean
        } else if ls.updateSize.is_some() {
            // a system sized at runtime has its pattern only now
            let t = openmodelica_solvers::solverflags::sparse_thresholds();
            openmodelica_solvers::simflags::SparseThresholds::sparse(size, nnz, t.lss_max_density, t.lss_min_size)
                as modelica_boolean
        } else {
            (ls.matrixFormat == OMC_MATRIX_SPARSE) as modelica_boolean
        };
        if ls.useSparseSolver != 0 && !klu::AVAILABLE {
            omclog::info!(
                omclog::STDOUT,
                false,
                "The simulation runtime does not have access to sparse solvers. Defaulting to a dense linear system solver instead.",
            );
            ls.useSparseSolver = 0;
        }
        ls.setBElement = Some(set_b_element);
        if ls.useSparseSolver != 0 {
            ls.setAElement = Some(set_a_element_klu);
            let scratch = Box::new(KluData {
                ap: vec![0; size + 1],
                ai: vec![0; nnz.max(1)],
                ax: vec![0.0; nnz.max(1)],
                work: vec![0.0; size.max(1)],
                fact: None,
            });
            ls.solverData[0] = Box::into_raw(scratch) as *mut c_void;
        } else {
            ls.setAElement = Some(set_a_element);
            ls.A = calloc((size * size).max(1));
            let scratch = Box::new(LapackData {
                ipiv: vec![0; size.max(1)],
                lu: vec![0.0; (size * size).max(1)],
                work: vec![0.0; size.max(1)],
                b: vec![0.0; size.max(1)],
                jac: vec![0.0; size * size],
            });
            ls.solverData[0] = Box::into_raw(scratch) as *mut c_void;
        }

        crate::support::initialize_static_ls_data(data, thread_data, ls);
    }
    unsafe {
        omc_ls_inline = !(omclog::active(omclog::LS)
            || omclog::active(omclog::LS_V)
            || openmodelica_solvers::sysstat::enabled()) as c_int;
    }
    omclog::close(omclog::LS);
}

/// `solve_linear_system_small` in `linearSystem.h` solves a torn system of size 1
/// itself unless this is 0: the log and the per-system statistics need this path.
#[unsafe(no_mangle)]
pub static mut omc_ls_inline: c_int = 0;

/// `linearSystemData->A[row + col*size] = value`.
unsafe extern "C" fn set_a_element(
    row: c_int,
    col: c_int,
    value: f64,
    _nth: c_int,
    ls: *mut LINEAR_SYSTEM_DATA,
    _td: *mut threadData_t,
) {
    unsafe {
        let size = (*ls).size as usize;
        *(*ls).A.add(row as usize + col as usize * size) = value;
    }
}

unsafe extern "C" fn set_b_element(row: c_int, value: f64, ls: *mut LINEAR_SYSTEM_DATA, _td: *mut threadData_t) {
    unsafe { *(*ls).b.add(row as usize) = value };
}

/// C's `setAElementKlu`: the generated `setA` calls it row by row with `nth`
/// increasing, so `ap[row]` is the first entry of that row.
unsafe extern "C" fn set_a_element_klu(
    row: c_int,
    col: c_int,
    value: f64,
    nth: c_int,
    ls: *mut LINEAR_SYSTEM_DATA,
    _td: *mut threadData_t,
) {
    let d = unsafe { &mut *klu_data(&*ls) };
    if row > 0 && d.ap[row as usize] == 0 {
        d.ap[row as usize] = nth;
    }
    d.ai[nth as usize] = col;
    d.ax[nth as usize] = value;
}

/// What [`eval_jacobian`] reports when the model left through its jump buffer, so
/// the caller can treat the assembly as a voided trial rather than a hard error.
pub const MODEL_THREW: &str = "the model raised an error while evaluating a Jacobian";

/// C's `evalJacobian` (column evaluation): one model call per colour, each
/// filling the columns that colour seeds. `out` is column-major with
/// `min(sizeRows, sizeCols)` rows when `dense`, else the sparse value array.
pub fn eval_jacobian(
    data: *mut DATA,
    thread_data: *mut threadData_t,
    jacobian: *mut JACOBIAN,
    parent: *mut JACOBIAN,
    out: &mut [f64],
    dense: bool,
) -> Result<(), &'static str> {
    let j = unsafe { &mut *jacobian };
    if j.evalRow.is_some() && j.evalColumn.is_some() {
        return Err("a bidirectionally evaluated Jacobian is not served by this runtime yet");
    }
    if j.evalColumn.is_none() && j.evalRow.is_some() {
        return Err("a row-evaluated Jacobian is not served by this runtime yet");
    }
    let stage = crate::support::error_stage::NONLINEARSOLVER;
    if let Some(f) = j.constColEqns
        && !crate::support::protected(thread_data, stage, || {
            unsafe { f(data, thread_data, jacobian, parent) };
        })
    {
        return Err(MODEL_THREW);
    }
    let dense_rows = j.sizeRows.min(j.sizeCols);
    if dense {
        out[..dense_rows * j.sizeCols].fill(0.0);
    }
    if j.sparsePattern.is_null() {
        return Ok(());
    }
    let sp = unsafe { &*j.sparsePattern };
    let Some(eval_column) = j.evalColumn else {
        if !dense {
            out[..sp.nnz as usize].fill(0.0);
        }
        return Ok(());
    };
    for color in 0..sp.maxColors {
        for column in 0..j.sizeCols {
            if unsafe { *sp.colorCols.add(column) } == color + 1 {
                unsafe { *j.seedVars.add(column) = 1.0 };
            }
        }
        if !crate::support::protected(thread_data, stage, || {
            unsafe { eval_column(data, thread_data, jacobian, parent) };
        }) {
            return Err(MODEL_THREW);
        }
        for column in 0..j.sizeCols {
            if unsafe { *sp.colorCols.add(column) } != color + 1 {
                continue;
            }
            let (from, to) = unsafe {
                (
                    *sp.leadindex.add(column) as usize,
                    *sp.leadindex.add(column + 1) as usize,
                )
            };
            for nz in from..to {
                let row = unsafe { *sp.index.add(nz) } as usize;
                let v = unsafe { *j.resultVars.add(row) };
                if !dense {
                    out[nz] = v;
                } else if row < dense_rows {
                    out[column * dense_rows + row] = v;
                }
            }
            unsafe { *j.seedVars.add(column) = 0.0 };
        }
    }
    Ok(())
}

/// C's `solve_linear_system`: the `-ls` ladder over the dense solvers. A sparse
/// `-lss` and `-ls=klu`/`lis` are not served; they are warned about once
/// and factored densely.
/// C's `readFlag`s in `initRuntimeAndSimulation`: `-ls`, `-nls` and `-nlsLS` onto
/// `simulationInfo`, in `simulation_options.h`'s enumerations. The generated code
/// and the C-side solver dispatch read these; the shared solvers read
/// `solverflags`.
pub fn apply_solver_flags(si: &mut SIMULATION_INFO, f: &openmodelica_sim_meta::simflags::SimFlags) {
    use openmodelica_sim_meta::simflags::{Ls, Lss, Nls, NlsLs};
    if let Some(ls) = f.ls {
        si.lsMethod = match ls {
            Ls::Default => LS_DEFAULT,
            Ls::Lapack => LS_LAPACK,
            Ls::Lis => LS_LIS,
            Ls::Klu => LS_KLU,
            Ls::TotalPivot => LS_TOTALPIVOT,
        };
    }
    if let Some(nls) = f.nls {
        si.nlsMethod = match nls {
            Nls::Hybrid => NLS_HYBRID,
            Nls::Kinsol => NLS_KINSOL,
            Nls::KinsolB => NLS_KINSOL_B,
            Nls::Newton => NLS_NEWTON,
            Nls::Mixed => NLS_MIXED,
            Nls::Homotopy => NLS_HOMOTOPY,
        };
    }
    if let Some(lss) = f.lss {
        si.lssMethod = match lss {
            Lss::Default => LSS_DEFAULT,
            Lss::Klu | Lss::Rsparse => LSS_KLU,
            Lss::Lis => LSS_LIS,
        };
    }
    if let Some(ls) = f.nls_ls {
        si.nlsLinearSolver = match ls {
            NlsLs::Default => NLS_LS_DEFAULT,
            NlsLs::TotalPivot => NLS_LS_TOTALPIVOT,
            NlsLs::Lapack => NLS_LS_LAPACK,
            NlsLs::Klu | NlsLs::Rsparse => NLS_LS_KLU,
        };
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn solve_linear_system(
    data: *mut DATA,
    thread_data: *mut threadData_t,
    sys_number: c_int,
    aux_x: *mut f64,
) -> c_int {
    let _solver = crate::parmod::stats_guard();
    let si = unsafe { &mut *(*data).simulationInfo };
    let ls = unsafe { &mut *si.linearSystemData.add(sys_number as usize) };
    let _quiet = crate::support::QuietSystem::new(ls.logActive);
    // C's `rt_ext_tp_tick(&linsys->totalTimeClock)`; `A` and `b` are assembled
    // inside, so the assembly mark is taken there.
    sysstat::begin(
        ls.equationIndex as i32,
        false,
        ls.size.max(0) as u32,
        ls.nnz.max(0) as u32,
    );
    si.noThrowDivZero = 1;
    let method = si.lsMethod;
    let success = if ls.useSparseSolver != 0 {
        if si.lssMethod != LSS_KLU {
            warn_once_unsupported_lss(si.lssMethod);
        }
        solve_klu(data, thread_data, ls, aux_x) as c_int
    } else {
        match method {
            LS_TOTALPIVOT => solve_total_pivot(data, thread_data, ls, sys_number, aux_x) as c_int,
            LS_LAPACK => solve_lapack(data, thread_data, ls, sys_number, aux_x) as c_int,
            LS_DEFAULT => solve_default(data, thread_data, ls, sys_number, aux_x),
            _ => {
                warn_once_unsupported_ls(method);
                solve_default(data, thread_data, ls, sys_number, aux_x)
            }
        }
    };
    sysstat::end([0; 3]);
    ls.solved = success;
    ls.numberOfCall += 1;
    check_linear_solution(data, 1, sys_number)
}

/// C's `LS_DEFAULT` branch: LAPACK, then dynamic tearing's strict set if the
/// system has one, else the total-pivot fallback. `2` is C's "solved by the
/// strict tearing set".
fn solve_default(
    data: *mut DATA,
    thread_data: *mut threadData_t,
    ls: &mut LINEAR_SYSTEM_DATA,
    sys_number: c_int,
    aux_x: *mut f64,
) -> c_int {
    if solve_lapack(data, thread_data, ls, sys_number, aux_x) {
        ls.failed = 0;
        return 1;
    }
    if let Some(strict) = ls.strictTearingFunctionCall {
        omclog::info(
            omclog::DT,
            false,
            "Solving the casual tearing set failed! Now the strict tearing set is used.",
        );
        let ok = unsafe { strict(data, thread_data) } != 0;
        ls.failed = !ok as modelica_boolean;
        return if ok { 2 } else { 0 };
    }
    // C reports the fallback on stdout the first time a system needs it and on
    // LOG_LS from then on, so a system that fails at every step says so once.
    let stream = if ls.failed != 0 {
        omclog::LS
    } else {
        omclog::stdout_of(omclog::LS)
    };
    let time = unsafe { (**(*data).localData).timeValue };
    omclog::warning_with_limit!(
        stream,
        ls.numberOfFailures as u64,
        unsafe { (*(*data).simulationInfo).maxWarnDisplays as u64 },
        "The default linear solver fails, the fallback solver with total pivoting is started at time {time:.6}. That might raise performance issues, for more information use -lv LOG_LS.",
    );
    let ok = solve_total_pivot(data, thread_data, ls, sys_number, aux_x);
    ls.failed = 1;
    ok as c_int
}

/// `-ls=<other>` reaches a solver this runtime does not have; say so once rather
/// than silently factoring densely anyway.
fn warn_once_unsupported_ls(method: c_int) {
    use core::sync::atomic::{AtomicBool, Ordering};
    static WARNED: AtomicBool = AtomicBool::new(false);
    if WARNED.swap(true, Ordering::Relaxed) {
        return;
    }
    let name = match method {
        LS_LIS => "lis",
        LS_KLU => "klu",
        _ => "the requested",
    };
    omclog::info!(
        omclog::LS,
        false,
        "-ls: {name} linear solver is not served by this runtime; using the default.",
    );
}

/// `-lss=<other>`: the same, for the sparse solvers KLU stands in for.
fn warn_once_unsupported_lss(method: c_int) {
    use core::sync::atomic::{AtomicBool, Ordering};
    static WARNED: AtomicBool = AtomicBool::new(false);
    if WARNED.swap(true, Ordering::Relaxed) {
        return;
    }
    let name = match method {
        LSS_LIS => "lis",
        _ => "the requested",
    };
    omclog::info!(
        omclog::LS,
        false,
        "-lss: {name} sparse linear solver is not served by this runtime; using klu.",
    );
}

/// C's `solveKlu` (`linearSolverKlu.c`). A `method == 0` system arrives as the
/// CSR the generated `setA` builds and is solved transposed; a torn one as the
/// CSC of its negated Jacobian.
fn solve_klu(data: *mut DATA, thread_data: *mut threadData_t, ls: &mut LINEAR_SYSTEM_DATA, aux_x: *mut f64) -> bool {
    let si = unsafe { &mut *(*data).simulationInfo };
    let size = ls.size.max(0) as usize;
    let nnz = ls.nnz.max(0) as usize;
    let time = unsafe { (**(*data).localData).timeValue };
    let eq = ls.equationIndex;
    if omclog::active(omclog::LS) {
        omclog::info!(
            omclog::LS,
            false,
            "Start solving Linear System {eq} (size {size}) at time {} with Klu Solver",
            openmodelica_sim_meta::driver::format_g(time, 6),
        );
    }
    let reuse = si.currentContext == CONTEXT_SYM_JACOBIAN && si.currentJacobianEval > 0;
    let d: &mut KluData = unsafe { &mut *klu_data(ls) };
    let b = unsafe { core::slice::from_raw_parts_mut(ls.b, size) };
    if ls.method == 0 {
        if !reuse {
            d.ap[0] = 0;
            if let Some(f) = ls.setA {
                unsafe { f(data, thread_data, ls) };
            }
            d.ap[size] = nnz as i32;
        }
        if let Some(f) = ls.setb {
            unsafe { f(data, thread_data, ls) };
        }
    } else {
        if !reuse {
            if ls.jacobianIndex == -1 {
                crate::throw(thread_data, "jacobian function pointer is invalid");
            }
            // C's `getAnalyticalJacobian` writes `-J` column by column through
            // `setAElement(col, row, ..)`: the pattern's own CSC, negated.
            if let Err(e) = eval_jacobian(data, thread_data, ls.jacobian, ls.parentJacobian, &mut d.ax, false) {
                omclog::warning(omclog::stdout_of(omclog::LS), false, e);
                return false;
            }
            let sp = unsafe { &*(*ls.jacobian).sparsePattern };
            for j in 0..=size {
                d.ap[j] = unsafe { *sp.leadindex.add(j) } as i32;
            }
            for k in 0..nnz {
                d.ai[k] = unsafe { *sp.index.add(k) } as i32;
                d.ax[k] = -d.ax[k];
            }
        }
        d.work
            .copy_from_slice(unsafe { core::slice::from_raw_parts(aux_x, size) });
        residual(data, thread_data, ls, d.work.as_ptr(), b);
    }
    sysstat::mark_assembly_done();
    if omclog::active(omclog::LS_V) {
        omclog::info(omclog::LS_V, true, "Old solution x:");
        log_vars(data, ls, aux_x, 6);
        omclog::close(omclog::LS_V);
        omclog::info!(omclog::LS_V, true, "Matrix A n_rows = {size}");
        for i in 0..size {
            let (lo, hi) = (d.ap[i], d.ap[i + 1]);
            omclog::info!(omclog::LS_V, false, "{i}. Ap => {lo} -> {hi}");
            for k in lo as usize..hi as usize {
                omclog::info!(omclog::LS_V, false, "A[{i},{}] = {}", d.ai[k], omclog::f(d.ax[k], 0, 6));
            }
        }
        omclog::close(omclog::LS_V);
        for (i, v) in b.iter().enumerate() {
            omclog::info!(omclog::LS_V, false, "b[{i}] = {}", omclog::e(*v, 0, 6));
        }
    }

    if d.fact.is_none() {
        d.fact = klu::Factorization::analyze(size, &mut d.ap, &mut d.ai);
    }
    let (solved, status) = match d.fact.as_mut() {
        None => (false, klu::INVALID),
        Some(f) => {
            let factored = reuse || f.factor(&mut d.ap, &mut d.ai, &mut d.ax);
            (
                factored && if ls.method == 1 { f.solve(b) } else { f.tsolve(b) },
                f.status(),
            )
        }
    };
    if !solved {
        ls.numberOfFailures += 1;
        omclog::warning_with_limit!(
            omclog::stdout_of(omclog::LS),
            ls.numberOfFailures as u64,
            si.maxWarnDisplays as u64,
            "Failed to solve linear system of equations (no. {eq}) at time {time:.6}, system status {status}.",
        );
        return false;
    }

    let mut ok = true;
    let mut residual_norm = None;
    if ls.method == 1 {
        for i in 0..size {
            unsafe { *aux_x.add(i) += b[i] };
        }
        residual(data, thread_data, ls, aux_x, &mut d.work);
        let norm = d.work.iter().map(|v| v * v).sum::<f64>().sqrt();
        residual_norm = Some(norm);
        if norm.is_nan() || norm > 1e-4 {
            ls.numberOfFailures += 1;
            omclog::warning_with_limit!(
                omclog::LS,
                ls.numberOfFailures as u64,
                si.maxWarnDisplays as u64,
                "Failed to solve linear system of equations (no. {eq}) at time {time:.6}. Residual norm is {norm:.15}.",
            );
            ok = false;
        }
    } else {
        unsafe { core::ptr::copy_nonoverlapping(b.as_ptr(), aux_x, size) };
    }
    if omclog::active(omclog::LS_V) {
        log_solution(data, ls, residual_norm, aux_x, 6);
    }
    ok
}

/// C's `solveTotalPivot` (`linearSolverTotalPivot.c`): the same `A`/`b`
/// assembly as the LAPACK solver, factored by
/// [`openmodelica_nls::total_pivot_solve_ls`], which is C's
/// `solveSystemWithTotalPivotSearchLS`.
fn solve_total_pivot(
    data: *mut DATA,
    thread_data: *mut threadData_t,
    ls: &mut LINEAR_SYSTEM_DATA,
    _sys_number: c_int,
    aux_x: *mut f64,
) -> bool {
    let size = ls.size.max(0) as usize;
    let time = unsafe { (**(*data).localData).timeValue };
    let eq = ls.equationIndex;
    if omclog::active(omclog::LS) {
        omclog::info!(
            omclog::LS,
            false,
            "Start solving Linear System {eq} (size {size}) at time {} with Total Pivot Solver",
            openmodelica_sim_meta::driver::format_g(time, 6),
        );
    }
    if omclog::active(omclog::LS_V) {
        log_vector_tp("SCALING", unsafe {
            core::slice::from_raw_parts(ls.positiveNominal, size)
        });
        log_vector_tp("Old VALUES", unsafe { core::slice::from_raw_parts(aux_x, size) });
    }
    let mut a = vec![0.0f64; (size * size).max(1)];
    let mut b = vec![0.0f64; size.max(1)];
    if ls.method == 0 {
        unsafe { core::ptr::write_bytes(ls.A, 0, size * size) };
        if let Some(f) = ls.setA {
            unsafe { f(data, thread_data, ls) };
        }
        a[..size * size].copy_from_slice(unsafe { core::slice::from_raw_parts(ls.A, size * size) });
        if let Some(f) = ls.setb {
            unsafe { f(data, thread_data, ls) };
        }
        // C's last column of `Ab` is `-b`, which is what `total_pivot_solve` makes
        // of the right-hand side it is handed.
        b[..size].copy_from_slice(unsafe { core::slice::from_raw_parts(ls.b, size) });
    } else {
        if ls.jacobianIndex == -1 {
            crate::throw(thread_data, "jacobian function pointer is invalid");
        }
        if let Err(e) = eval_jacobian(data, thread_data, ls.jacobian, ls.parentJacobian, &mut a, true) {
            omclog::warning(omclog::stdout_of(omclog::LS), false, e);
            return false;
        }
        // C writes the residual itself into `Ab`'s last column, i.e. the negated
        // right-hand side, where the LAPACK path negates the Jacobian instead.
        residual(data, thread_data, ls, aux_x, &mut b);
        for v in b.iter_mut() {
            *v = -*v;
        }
    }
    sysstat::mark_assembly_done();
    if omclog::active(omclog::LS_V) {
        let ab: Vec<f64> = a[..size * size]
            .iter()
            .copied()
            .chain(b[..size].iter().map(|v| -v))
            .collect();
        omclog::info!(omclog::LS_V, true, "LGS: matrix Ab [{size}x{}-dim]", size + 1);
        for i in 0..size {
            let row: String = (0..=size)
                .map(|j| " ".to_string() + &omclog::g(ab[i + j * size], 12, 4))
                .collect();
            omclog::info(omclog::LS_V, false, &row);
        }
        omclog::close(omclog::LS_V);
    }

    let initial = unsafe { (*(*data).simulationInfo).initial } != 0;
    if !openmodelica_nls::total_pivot_solve_ls(&a, &mut b, size, (!initial).then_some(time)) {
        omclog::warning!(
            omclog::stdout_of(omclog::LS),
            false,
            "Error solving linear system of equations (no. {eq}) at time {time:.6}.",
        );
        return false;
    }
    if omclog::active(omclog::LS_V) {
        log_vector_tp("SOLUTION:", &b[..size]);
    }
    let mut ok = true;
    let mut residual_norm = None;
    if ls.method == 1 {
        // The step is added to the old solution, then the inner equations run at
        // the new point.
        for i in 0..size {
            unsafe { *aux_x.add(i) += b[i] };
        }
        let mut res = vec![0.0f64; size.max(1)];
        residual(data, thread_data, ls, aux_x, &mut res);
        let norm = res[..size].iter().map(|v| v * v).sum::<f64>().sqrt();
        residual_norm = Some(norm);
        if norm.is_nan() {
            ls.numberOfFailures += 1;
            omclog::warning_with_limit!(
                omclog::LS,
                ls.numberOfFailures as u64,
                unsafe { (*(*data).simulationInfo).maxWarnDisplays as u64 },
                "Failed to solve linear system of equations (no. {eq}) at time {time:.6}. Residual norm is {}.",
                omclog::g(norm, 0, 15),
            );
            ok = false;
        }
    } else {
        for i in 0..size {
            unsafe { *aux_x.add(i) = b[i] };
        }
    }
    if omclog::active(omclog::LS_V) {
        log_solution(data, ls, residual_norm, aux_x, 6);
    }
    ok
}

/// One call of the torn system's residual function at `x`.
fn residual(data: *mut DATA, thread_data: *mut threadData_t, ls: &LINEAR_SYSTEM_DATA, x: *const f64, out: &mut [f64]) {
    let Some(f) = ls.residualFunc else {
        crate::throw(thread_data, "the torn linear system has no residual function");
    };
    let flag: c_int = 0;
    let mut user = RESIDUAL_USERDATA::new(data, thread_data);
    unsafe { f(&mut user, x, out.as_mut_ptr(), &flag) };
}

/// C's `_omc_printVector`.
fn log_vector(stream: omclog::Stream, name: &str, v: &[f64]) {
    omclog::info(stream, true, name);
    for (i, x) in v.iter().enumerate() {
        omclog::info!(stream, false, "[{:2}] {}", i + 1, omclog::g(*x, 20, 12));
    }
    omclog::close(stream);
}

/// C's `debugVectorDoubleLS`.
fn log_vector_tp(name: &str, v: &[f64]) {
    omclog::info!(omclog::LS_V, true, "{name} [{}-dim]", v.len());
    let line: String = v
        .iter()
        .map(|x| match *x {
            x if x < -1e300 => " -INF".to_string(),
            x if x > 1e300 => " +INF".to_string(),
            x => " ".to_string() + &omclog::g(x, 16, 8),
        })
        .collect();
    omclog::info(omclog::LS_V, false, &line);
    omclog::close(omclog::LS_V);
}

/// C's `_omc_printMatrix` of a column-major `n`x`n` matrix.
fn log_matrix(stream: omclog::Stream, name: &str, a: &[f64], n: usize) {
    omclog::info(stream, true, name);
    for i in 0..n {
        let row: String = (0..n).map(|j| omclog::g(a[i + j * n], 10, 6) + " ").collect();
        omclog::info(stream, false, &row);
    }
    omclog::close(stream);
}

/// `[i] name = x[i]` for each iteration variable, at `%.<prec>g`.
fn log_vars(data: *mut DATA, ls: &LINEAR_SYSTEM_DATA, x: *const f64, prec: i32) {
    let vars = crate::equation_info::equation_vars(data, ls.equationIndex as u32);
    for i in 0..ls.size.max(0) as usize {
        let name = vars.get(i).map_or("", String::as_str);
        omclog::info!(
            omclog::LS_V,
            false,
            "[{}] {name} = {}",
            i + 1,
            omclog::g(unsafe { *x.add(i) }, 0, prec)
        );
    }
}

/// The solution block the C solvers end with on LOG_LS_V.
fn log_solution(data: *mut DATA, ls: &LINEAR_SYSTEM_DATA, residual_norm: Option<f64>, x: *const f64, prec: i32) {
    match residual_norm {
        Some(n) => omclog::info!(
            omclog::LS_V,
            true,
            "Residual Norm {} of solution x:",
            omclog::g(n, 0, 15)
        ),
        None => omclog::info(omclog::LS_V, true, "Solution x:"),
    }
    let num_var = crate::equation_info::equation_vars(data, ls.equationIndex as u32).len();
    omclog::info!(omclog::LS_V, false, "System {} numVars {num_var}.", ls.equationIndex);
    log_vars(data, ls, x, prec);
    omclog::close(omclog::LS_V);
}

fn solve_lapack(
    data: *mut DATA,
    thread_data: *mut threadData_t,
    ls: &mut LINEAR_SYSTEM_DATA,
    sys_number: c_int,
    aux_x: *mut f64,
) -> bool {
    let si = unsafe { &mut *(*data).simulationInfo };
    let size = ls.size.max(0) as usize;
    let time = unsafe { (**(*data).localData).timeValue };
    let eq = ls.equationIndex;
    if omclog::active(omclog::LS) {
        omclog::info!(
            omclog::LS,
            false,
            "Start solving Linear System {eq} (size {size}) at time {} with Lapack Solver",
            openmodelica_sim_meta::driver::format_g(time, 6),
        );
    }
    // C's `reuseMatrixJac`: inside a symbolic Jacobian's later columns the matrix
    // is unchanged, so the previous factorization is reused.
    let reuse = si.currentContext == CONTEXT_SYM_JACOBIAN && si.currentJacobianEval > 0;
    let mut lapack_err = None;

    // C ends `jacobianTime` where the generated `setA`/`setb` are done.
    sysstat::mark_assembly_done();
    let sd: &mut LapackData = unsafe { &mut *solver_data(ls) };

    if ls.method == 0 {
        if !reuse {
            unsafe { core::ptr::write_bytes(ls.A, 0, size * size) };
            if let Some(f) = ls.setA {
                unsafe { f(data, thread_data, ls) };
            }
        }
        if let Some(f) = ls.setb {
            unsafe { f(data, thread_data, ls) };
        }
        sd.b.copy_from_slice(unsafe { core::slice::from_raw_parts(ls.b, size) });
        if !reuse {
            sd.lu
                .copy_from_slice(unsafe { core::slice::from_raw_parts(ls.A, size * size) });
        }
    } else {
        if !reuse {
            if ls.jacobianIndex == -1 {
                crate::throw(thread_data, "jacobian function pointer is invalid");
            }
            if let Err(e) = eval_jacobian(data, thread_data, ls.jacobian, ls.parentJacobian, &mut sd.jac, true) {
                lapack_err = Some(e);
            }
            // C negates the Jacobian into A (`getAnalyticalJacobianLapack`).
            for (dst, src) in sd.lu.iter_mut().zip(&sd.jac) {
                *dst = -*src;
            }
        }
        // The residual at the current iterate is the right-hand side.
        sd.work
            .copy_from_slice(unsafe { core::slice::from_raw_parts(aux_x, size) });
        sd.b.fill(0.0);
        let flag: c_int = 1;
        let mut user = RESIDUAL_USERDATA::new(data, thread_data);
        let residual = ls.residualFunc;
        match residual {
            Some(f) => unsafe { f(&mut user, sd.work.as_ptr(), sd.b.as_mut_ptr(), &flag) },
            None => lapack_err = Some("the torn linear system has no residual function"),
        }
    }
    if let Some(e) = lapack_err {
        omclog::warning(omclog::stdout_of(omclog::LS), false, e);
        return false;
    }
    if omclog::active(omclog::LS_V) {
        log_vector(omclog::LS_V, "Vector old x", unsafe {
            core::slice::from_raw_parts(aux_x, size)
        });
        log_matrix(omclog::LS_V, "Matrix A", &sd.lu, size);
        log_vector(omclog::LS_V, "Vector b", &sd.b);
    }

    let info = if reuse {
        openmodelica_lapack::lu::dgetrs("N", size, 1, &sd.lu, size, &sd.ipiv, &mut sd.b, size);
        0
    } else {
        openmodelica_lapack::lu::dgesv(size, 1, &mut sd.lu, size, &mut sd.ipiv, &mut sd.b, size)
    };
    if info != 0 {
        ls.numberOfFailures += 1;
        omclog::warning_with_limit!(
            omclog::LS,
            ls.numberOfFailures as u64,
            unsafe { (*(*data).simulationInfo).maxWarnDisplays as u64 },
            "Failed to solve linear system of equations (no. {eq}) at time {time:.6}, system is singular for U[{}, {}].",
            info + 1,
            info + 1,
        );
        if omclog::active(omclog::LS) {
            log_matrix(omclog::LS, "Matrix U", &sd.lu, size);
            log_vector(omclog::LS, "Output vector x", &sd.b);
        }
        return false;
    }

    let mut ok = true;
    let mut residual_norm = None;
    if ls.method == 1 {
        // x = xold + xnew, then re-run the inner equations at the new point.
        for i in 0..size {
            unsafe { *aux_x.add(i) = sd.work[i] + sd.b[i] };
        }
        sd.work.fill(0.0);
        let flag: c_int = 1;
        let mut user = RESIDUAL_USERDATA::new(data, thread_data);
        let residual = ls.residualFunc;
        if let Some(f) = residual {
            unsafe { f(&mut user, aux_x as *const f64, sd.work.as_mut_ptr(), &flag) };
        }
        let norm = sd.work.iter().map(|v| v * v).sum::<f64>().sqrt();
        residual_norm = Some(norm);
        if norm.is_nan() || norm > 1e-4 {
            ls.numberOfFailures += 1;
            omclog::warning_with_limit!(
                omclog::LS,
                ls.numberOfFailures as u64,
                unsafe { (*(*data).simulationInfo).maxWarnDisplays as u64 },
                "Failed to solve linear system of equations (no. {eq}) at time {}. Residual norm is {norm:.15}.",
                openmodelica_sim_meta::driver::format_g(time, 6),
            );
            ok = false;
        }
    } else {
        for i in 0..size {
            unsafe { *aux_x.add(i) = sd.b[i] };
        }
    }
    if omclog::active(omclog::LS_V) {
        log_solution(data, ls, residual_norm, aux_x, 15);
    }
    let _ = sys_number;
    ok
}

/// C's `check_linear_solution` for one system: report and fail the step if it
/// did not solve.
fn check_linear_solution(data: *mut DATA, print: c_int, sys_number: c_int) -> c_int {
    let si = unsafe { &*(*data).simulationInfo };
    let ls = unsafe { &*si.linearSystemData.add(sys_number as usize) };
    if ls.solved != 0 {
        return 0;
    }
    if print != 0 {
        let time = unsafe { (**(*data).localData).timeValue };
        omclog::warning!(
            omclog::stdout_of(omclog::LS),
            false,
            "Solving linear system {} fails at time {}. For more information use -lv LOG_LS.",
            ls.equationIndex,
            openmodelica_sim_meta::driver::format_g(time, 6),
        );
    }
    1
}

/// C's `check_linear_solutions`: whether any linear system failed in this step.
#[unsafe(no_mangle)]
pub extern "C" fn check_linear_solutions(data: *mut DATA, print: c_int) -> c_int {
    let md = unsafe { &*(*data).modelData };
    for i in 0..md.nLinearSystems as c_int {
        if check_linear_solution(data, print, i) != 0 {
            return 1;
        }
    }
    0
}
