//! Runtime simulation flags, parsed from an **argv-shaped** list.
//!
//! One parser for every entry point. A wasip1 standalone module is a WASI command:
//! its command line arrives through `args_sizes_get`/`args_get`, which
//! `std::env::args()` reads. The interactive runtime is instantiated once and
//! simulated many times, so its host hands the same argv over through
//! `rt_sim_set_args`, in the byte layout `args_get` itself writes (the strings
//! NUL-terminated back to back).
//!
//! Names and accepted values follow the C runtime's
//! (`SimulationRuntime/c/util/simulation_options.c`). Every selector is an
//! `Option`: `None` keeps the built-in default.

use crate::fmath;
use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

/// `-s`
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Solver {
    /// Chosen from the model: IDA in DAE mode, otherwise DASSL.
    Auto,
    Dassl,
    Ida,
    Cvode,
    Gbode,
    Euler,
    /// `rungekutta`, `heun` and the others C runs as gbode.
    GbodeShorthand,
    /// `optimize()`'s collocation solver; only selectable where Ipopt is linked.
    Optimization,
}

/// `-nls`. The discriminants are the wire codes [`SimFlags::solver_codes`] hands to
/// the wasm-jit runtime's `rt_set_solvers`, which mirrors them; 0 means unset, so
/// they start at 1 and must not be renumbered.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u32)]
pub enum Nls {
    Hybrid = 1,
    Kinsol = 2,
    Newton = 3,
    Mixed = 4,
    Homotopy = 5,
    /// C's `NLS_KINSOL_B` (`kinsol_b.c`): KINSOL over an explicitly scaled system.
    KinsolB = 6,
}

/// `-nlsLS`, the linear solver inside the nonlinear one. `Rsparse` is wasm-jit's
/// own solver, not a C runtime value.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u32)]
pub enum NlsLs {
    Default = 1,
    TotalPivot = 2,
    Lapack = 3,
    Klu = 4,
    Rsparse = 5,
}

/// `-ls`
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u32)]
pub enum Ls {
    Default = 1,
    Lapack = 2,
    TotalPivot = 3,
    Klu = 4,
    Lis = 6,
}

/// `-lss`. `Rsparse` is wasm-jit's own solver, not a C runtime value.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u32)]
pub enum Lss {
    Default = 1,
    Klu = 2,
    Rsparse = 3,
    Lis = 5,
}

/// `-cvodeLinearMultistepMethod`, the multistep formula CVODE integrates with.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CvodeLmm {
    Adams,
    /// C's default.
    Bdf,
}

/// `-cvodeNonlinearSolverIteration`, how CVODE solves the implicit stage.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CvodeIter {
    FixedPoint,
    Newton,
}

impl CvodeLmm {
    pub fn name(self) -> &'static str {
        match self {
            CvodeLmm::Adams => "CV_ADAMS",
            CvodeLmm::Bdf => "CV_BDF",
        }
    }
    /// `ADAMS_Q_MAX` / `BDF_Q_MAX`.
    pub fn max_order(self) -> i32 {
        match self {
            CvodeLmm::Adams => 12,
            CvodeLmm::Bdf => 5,
        }
    }
}

impl CvodeIter {
    pub fn name(self) -> &'static str {
        match self {
            CvodeIter::FixedPoint => "CV_ITER_FIXED_POINT",
            CvodeIter::Newton => "CV_ITER_NEWTON",
        }
    }
}

/// `cvodeGetConfig`: `-cvodeLinearMultistepMethod` defaults to BDF, and the
/// iteration defaults to the one that suits it.
pub fn cvode_config(f: &SimFlags) -> (CvodeLmm, CvodeIter) {
    let lmm = f.cvode_lmm.unwrap_or(CvodeLmm::Bdf);
    let iter = f.cvode_iter.unwrap_or(match lmm {
        CvodeLmm::Adams => CvodeIter::FixedPoint,
        CvodeLmm::Bdf => CvodeIter::Newton,
    });
    (lmm, iter)
}

/// `-newton`, the damping of the `-nls=newton` iteration. The discriminants are
/// C's `NEWTON_STRATEGY` and the wire code `rt_set_nls_options` carries.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u32)]
pub enum NewtonStrategy {
    Damped = 1,
    /// C's default.
    Damped2 = 2,
    DampedLs = 3,
    DampedBt = 4,
    Pure = 5,
}

/// `-idaLS`, the linear solver IDA's Newton iteration uses.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IdaLs {
    Dense,
    /// C's default.
    Klu,
    Spgmr,
    Spbcg,
    Sptfqmr,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct SimFlags {
    pub solver: Option<Solver>,
    /// C's `read_experiment` overrides, folded into the metadata by
    /// [`SimMeta::apply_flags`](crate::SimMeta::apply_flags).
    pub start_time: Option<f64>,
    pub stop_time: Option<f64>,
    pub tolerance: Option<f64>,
    pub output_format: Option<String>,
    /// `-noemit`: no result file, C's `sim_noemit` (which it treats as `empty`).
    pub noemit: bool,
    /// `-listVariables`: print the variables as JSON instead of simulating.
    pub list_variables: bool,
    /// `-single`: store the `.mat` real data (`data_1`/`data_2`) as 4-byte single
    /// precision (C's `FLAG_SINGLE_PRECISION`). The simulation itself always runs
    /// in double; this only narrows the result file.
    pub single_precision: bool,
    /// `-mat_sync=<n>`: rewrite the `.mat` header (flush a record batch of an
    /// `.arrow`) every `n` emitted rows, so the file is readable during the run.
    pub mat_sync: Option<u32>,
    /// `-outputPath=<dir>`: holds `<prefix>_res.<format>` unless `-r` names a file.
    pub output_path: Option<String>,
    /// `-measureTimePlotFormat=<fmt>`: the `+profiling` plots' gnuplot terminal.
    pub measure_time_plot_format: Option<String>,
    /// `-iit=<t>`: where `-iif`'s result file is read (C's `init_time`, default the
    /// start time).
    pub init_time: Option<f64>,
    /// `-mei`: discrete-update iterations allowed at one event (C's
    /// `maxEventIterations`, default 20).
    pub max_event_iter: Option<u32>,
    /// `-mbi`: bisection steps allowed when locating a state event, 0 = C's own
    /// bound from the bracket width (`maxBisectionIterations`).
    pub max_bisection_iter: Option<u32>,
    /// The `-hom*` tuning of the arc-length homotopy solver (C's `model_help.c`).
    pub hom: HomFlags,
    /// `-newtonFTol` / `-newtonXTol` / `-newtonMaxStepFactor`: C's `newtonFTol`,
    /// `newtonXTol` and `maxStepFactor`, shared by the homotopy Newton and KINSOL.
    pub newton_ftol: Option<f64>,
    pub newton_xtol: Option<f64>,
    pub newton_max_step_factor: Option<f64>,
    pub newton_strategy: Option<NewtonStrategy>,
    /// `-newtonMaxSteps` / `-newtonJacUpdates`: gbode's KINSOL iteration cap and
    /// its four phases' Jacobian reuse (C's `newtonMaxSteps`, `maxJacUpdate`).
    pub newton_max_steps: Option<i32>,
    pub newton_jac_updates: Option<[i32; 4]>,
    /// `-noScaling`: KINSOL's variables and residuals unscaled.
    pub no_scaling: bool,
    /// `-stopAtSystem`: `-nls=experimental-kinsol` fails the run once it has
    /// solved this system.
    pub stop_at_system: Option<i32>,
    /// `-deltaXSolver`: C's `numericalDifferentiationDeltaXsolver`, read through
    /// [`delta_x_solver`].
    pub delta_x_solver: Option<f64>,
    /// `-nlsJacTestATol` / `-nlsJacTestRTol`: what `LOG_NLS_DERIVATIVE_TEST` calls
    /// an anomaly, read through [`jac_test_tolerances`].
    pub nls_jac_test_atol: Option<f64>,
    pub nls_jac_test_rtol: Option<f64>,
    /// `-svdCount` / `-svdSigma` / `-svdTol`: how many of the smallest singular
    /// triplets `LOG_NLS_SVD` computes (0 = the dense decomposition), the
    /// regularization the Jacobi preconditioner adds, and where PRIMME stops
    /// (`||r|| <= tol * ||A||`).
    pub svd_count: Option<i32>,
    pub svd_sigma: Option<f64>,
    pub svd_tol: Option<f64>,
    /// `-saveInitialGuess_system=<file.mat>,<nls index>`: write the state as the
    /// nonlinear system with that index is about to be solved, then stop.
    pub save_initial_guess: Option<(String, i32)>,
    /// `-steadyState` / `-steadyStateTol` (C's default 1e-3), read through
    /// [`steady_state_tol`].
    pub steady_state: bool,
    pub steady_state_tol: Option<f64>,
    /// `-w`: print warnings whose stream is inactive. Carried in
    /// [`log_mask`](Self::log_mask) as [`omclog::SHOW_ALL_WARNINGS`](crate::omclog::SHOW_ALL_WARNINGS).
    pub show_all_warnings: bool,
    /// `-logFormat=xml`, installed by [`set_flags`] (C's `setStreamPrintXML`).
    pub log_xml: bool,
    /// `-logFormat=xmltcp`: the XML log goes to [`port`](Self::port) instead of
    /// stdout. Implies [`log_xml`](Self::log_xml).
    pub log_xmltcp: bool,
    /// `-port`: where the host sends the log and its progress.
    pub port: Option<u16>,
    /// `-f`: the `_init.xml` to read instead of `<prefix>_init.xml`.
    pub init_xml: Option<String>,
    /// `-cpu` / `-steps`: `$cpuTime` / `$solverSteps` columns in the result file.
    pub cpu_time: bool,
    pub solver_steps: bool,
    /// `-clock=RT|CYC|CPU`: what the statistics timers read. An unknown value
    /// falls back to `RT` with a warning, as in C.
    pub clock: Option<String>,
    /// `-rt`: pace the run at this many wall-clock seconds per simulated second
    /// (C's `real_time_sync.scaling`; 0 disables).
    pub real_time: Option<f64>,
    /// `-lv_system=i,j,…`: only these systems' solves log (C's `setLVSystems`).
    pub lv_system: Option<String>,
    /// `-nlsInfo`: per-system CSV files of every nonlinear solve.
    pub nls_info: bool,
    /// `-daeMode`, deprecated in C: `--daeMode` at translation is what selects it.
    pub dae_mode: bool,
    pub nls: Option<Nls>,
    pub nls_ls: Option<NlsLs>,
    pub ls: Option<Ls>,
    pub lss: Option<Lss>,
    /// `-lv` streams, uppercased.
    pub log: Vec<String>,
    /// [`log`](Self::log) through C's `setGlobalVerboseLevel`, so an unrecognized
    /// name fails at parse time as in C and no reader re-derives the implications.
    /// [`parse`] fills it; a default-constructed `SimFlags` has no stream on.
    pub log_mask: crate::omclog::Mask,
    /// `-lvMaxWarn`: C's `maxWarnDisplays`, how often a repeating warning shows.
    pub max_warn: Option<u32>,
    pub abort_slow: bool,
    /// `-alarm`: seconds after which the run is aborted (C's `FLAG_ALARM`, where
    /// it is a `SIGALRM` on the simulation executable). 0 disables it, as in C.
    pub alarm: Option<u32>,
    /// `-ils`: equidistant homotopy steps of the initial solve (C's
    /// `init_lambda_steps`, default 3).
    pub init_lambda_steps: Option<i32>,
    /// `-stepSize`: overrides what `SimMeta::step_size` derives from the model.
    pub step_size: Option<f64>,
    /// `-jacobianNominalFactor`: scales the ODE Jacobian's FD step floor.
    pub jacobian_nominal_factor: Option<f64>,
    /// `-cvodeLinearMultistepMethod` / `-cvodeNonlinearSolverIteration`, read
    /// through [`cvode_config`].
    pub cvode_lmm: Option<CvodeLmm>,
    pub cvode_iter: Option<CvodeIter>,
    /// `-idaLS`
    pub ida_ls: Option<IdaLs>,
    /// `-idaSensitivity`: IDAS forward sensitivities w.r.t. the parameters
    /// `--calculateSensitivities` selected.
    pub ida_sensitivity: bool,
    /// The `IDASet*` tunables (`-idaMaxErrorTestFails`, `-idaMaxNonLinIters`,
    /// `-idaMaxConvFails`, `-idaNonLinConvCoef`).
    pub ida_max_err_test_fails: Option<i32>,
    pub ida_max_nonlin_iters: Option<i32>,
    pub ida_max_conv_fails: Option<i32>,
    pub ida_nonlin_conv_coef: Option<f64>,
    /// `-noSuppressAlg`, which C reads inverted: setting it is what makes C call
    /// `IDASetSuppressAlg(TRUE)`.
    pub ida_no_suppress_alg: bool,
    /// `-maxIntegrationOrder`: caps the BDF order (5 by default).
    pub max_order: Option<i32>,
    /// `-initialStepSize`
    pub initial_step_size: Option<f64>,
    /// `-homotopyOnFirstTry` / `-noHomotopyOnFirstTry`. `None` is C's default,
    /// which sets `FLAG_HOMOTOPY_ON_FIRST_TRY` whenever the model supports
    /// homotopy.
    pub homotopy_on_first_try: Option<bool>,
    /// `-override=name=value,…` unresolved: mapping a name to its `SimData` slot
    /// needs the model, which only the caller has. The value stays the string C
    /// puts in the quantity's `start` attribute; reading it is the variable class's
    /// job, and an unresolvable name still has to be reported.
    pub overrides: Vec<(String, String)>,
    /// C's `overrideStr1`: the raw `-override=` value, which `doOverride` logs.
    pub override_raw: Option<String>,
    /// C's `overrideStr2`: `-overrideFile`'s `(path, lines joined with commas)`.
    pub override_file: Option<(String, String)>,
    /// `-output=a,b,c`: variables printed at the stop time (C's
    /// `outputVariablesAtEnd` / `writeOutputVars`).
    pub output_vars: Vec<String>,
    /// `-r=<file>`: where the result is written, overriding the name derived from
    /// the model.
    pub result_file: Option<String>,
    /// `-iif=<file>`: a result file whose values at the start time seed the start
    /// attributes and parameters (C's `importStartValues`).
    pub init_file: Option<String>,
    /// `-iim=<symbolic|none>`: C's `INIT_INIT_METHOD`.
    pub init_method: InitMethod,
    /// `-jacobian=<method>`; `None` leaves it to C's `setJacobianMethod`.
    pub jacobian: Option<JacobianMethod>,
    /// `-noEquidistantTimeGrid`: emit the integrator's own steps instead of
    /// interpolating onto the output grid.
    pub no_equidistant_grid: bool,
    /// `-noEquidistantOutputFrequency=n`: with the above, emit every n-th step.
    pub no_equidistant_freq: Option<u32>,
    /// `-noEquidistantOutputTime=t`: with the above, emit once `time > k*t`. C's
    /// dassl also caps its step at `t` (`RWORK(2)`, `INFO(7)`).
    pub no_equidistant_time: Option<f64>,
    /// `-maxStepSize=h`: DASKR's `INFO(7)` / `RWORK(2)`.
    pub max_step_size: Option<f64>,
    /// `-maxStepRetries=n`: how often a failed step is retried in a row.
    pub max_step_retries: Option<u32>,
    /// `-minRetryStepSize=h`: no failed step is retried below this step size.
    pub min_retry_step_size: Option<f64>,
    /// `-noEventEmit`: drop the result rows a step that handled an event produces.
    pub no_event_emit: bool,
    /// `-lssMaxDensity` / `-lssMinSize` / `-nlssMaxDensity` / `-nlssMinSize`: given,
    /// they replace the backend's dense/sparse choice for that kind of system.
    pub lss_max_density: Option<f64>,
    pub lss_min_size: Option<i32>,
    pub nlss_max_density: Option<f64>,
    pub nlss_min_size: Option<i32>,
    /// `method="optimization"` (the Ipopt collocation solver): `-optimizerNP=<1|3>`
    /// collocation points per interval, and `-optimizerTimeGrid=<file>` listing the
    /// interval end points instead of an equidistant grid.
    pub optimizer_np: Option<i32>,
    pub optimizer_tgrid: Option<String>,
    /// `-ipopt_init=<const|sim|file>`: where the initial trajectory comes from.
    pub ipopt_init: Option<String>,
    /// `-ipopt_hesse=<BFGS|const|num>`: how Ipopt approximates the Hessian.
    pub ipopt_hesse: Option<String>,
    /// `-ipopt_max_iter=<n>`; C also accepts `<m>e<x>`, so it stays a string.
    pub ipopt_max_iter: Option<String>,
    /// `-ipopt_warm_start=<decade>`: shift `mu_init` and the bound multipliers.
    pub ipopt_warm_start: Option<String>,
    /// `-ls_ipopt=<solver>`: Ipopt's linear solver (`mumps`, `ma27`, …).
    pub ls_ipopt: Option<String>,
    /// `-keepHessian=<n>`: reuse the Hessian for `n` iterations.
    pub keep_hessian: Option<i32>,
    /// `-stateFile=<file>`: `name value` lines overriding start values.
    pub state_file: Option<String>,
    /// `-csvInput=<file>`: external input `time,u…` rows, interpolated for the
    /// optimizer's initial guess (C's `external_input.c`). `-inputPath` is folded
    /// in by [`parse`].
    pub csv_input: Option<String>,
    /// `-inputPath=<dir>`: where the run's *input* files are read from. C also
    /// prefixes the `_init.xml`/`_info.json`/sparsity files, which this runtime
    /// carries in the module, so [`parse`] folds it into the two file flags only.
    pub input_path: Option<String>,
    /// `-reconcile` / `-reconcileBoundaryConditions` / `-reconcileState`: the three
    /// data-reconciliation procedures (VDI 2048 D.1, D.2 and their combination).
    pub reconcile: bool,
    pub reconcile_boundary: bool,
    pub reconcile_state: bool,
    /// `-sx=<file>`: the measurement input file (D.1) / reconciled values (D.2).
    pub recon_sx: Option<String>,
    /// `-cx=<file>`: correlation coefficients (D.1) / reconciled covariance (D.2).
    pub recon_cx: Option<String>,
    /// `-eps=<x>`: the convergence bound on `J*/r`; C's default is `1e-10`.
    pub recon_eps: Option<String>,
    /// `-csvOstep=<file>` / `-optDebugJac=<iter>`: the optimizer's debug dumps.
    pub csv_ostep: Option<String>,
    pub opt_debug_jac: Option<String>,
    /// `-emit_protected`: keep `protected` variables in the result file.
    pub emit_protected: bool,
    /// `-ignoreHideResult`: keep `annotation(HideResult=true)` variables too.
    pub ignore_hide_result: bool,
    /// `-variableFilter=<regex>`: replaces the model's own filter. The caller
    /// compiles it — this crate is `no_std` and has no engine.
    pub variable_filter: Option<String>,
    /// `-noRestart`: keep integrating across an event instead of restarting.
    pub no_restart: bool,
    /// `-noRootFinding`: take the end of the step as the event time.
    pub no_root_finding: bool,
    /// `-lv_time=<start>,<stop>`: C's time-dependent logging window.
    pub lv_time: Option<(f64, f64)>,
    /// `-l=<t>`: linearize at `t`, which also becomes the run's stop time.
    pub linearize: Option<f64>,
    /// `-l_datarec`: also emit the data-recovery matrices `Cz`/`Dz`.
    pub linearize_datarec: bool,
    /// `-deltaXLinearize`: C's `numericalDifferentiationDeltaXlinearize`.
    pub delta_x_linearize: Option<f64>,
    /// `-parmodNumThreads`: C's `PM_Model_create` thread count (0 = the default).
    pub parmod_num_threads: Option<i32>,
    /// `-parmodScheduler`: `level` (default) or `flow`.
    pub parmod_scheduler: Option<String>,
    /// `-parmodClustering`: `default`, `fixed_width_min_height`, `merge_across_levels` or `none`.
    pub parmod_clustering: Option<String>,
    /// `-parmodClustersPerLevel`: the default clustering's clusters per level (default: one for each thread).
    pub parmod_clusters_per_level: Option<i32>,
    /// `-parmodExportTaskGraph=<file>`, `-parmodImportClustering=<file>`,
    /// `-parmodDumpStages=<prefix>`.
    pub parmod_export_taskgraph: Option<String>,
    pub parmod_import_clustering: Option<String>,
    pub parmod_dump_stages: Option<String>,
    /// The `-gb*` flags, `(name, value)`; a value-less one is stored as `""`.
    /// gbode reads these by name the way C reads `omc_flagValue`, so the whole
    /// family does not have to be mirrored as struct fields.
    pub gb: Vec<(String, String)>,
    /// Flags this runtime does not model, kept so a caller can report them.
    pub unknown: Vec<String>,
    /// The argv this was parsed from, so a host forwards the same bytes rather than
    /// re-serializing a parsed form.
    pub argv: Vec<String>,
}

impl SimFlags {
    /// The value of a `-gb*` flag, or `None` when it was not given.
    pub fn gb_flag(&self, name: &str) -> Option<String> {
        self.gb.iter().rev().find(|(n, _)| n == name).map(|(_, v)| v.clone())
    }

    /// The `-override`/`-overrideFile` value of `name`; a later one wins.
    pub fn override_value(&self, name: &str) -> Option<String> {
        self.overrides
            .iter()
            .rev()
            .find(|(n, _)| n == name)
            .map(|(_, v)| v.clone())
    }

    /// Whether a value-less `-gb*` flag was given.
    pub fn gb_toggle(&self, name: &str) -> bool {
        self.gb.iter().any(|(n, _)| n == name)
    }

    pub fn has_log(&self, stream: &str) -> bool {
        crate::omclog::STREAM_NAME
            .iter()
            .position(|n| *n == stream)
            .is_some_and(|i| crate::omclog::mask_has(self.log_mask, i as crate::omclog::Stream))
    }

    /// `(-nls, -nlsLS, -ls, -lss)` as the wire codes the wasm-jit runtime's
    /// `rt_set_solvers` takes (0 = unset). Which solver each code selects is the
    /// runtime's business — it matches on them — so no policy lives here.
    pub fn solver_codes(&self) -> (u32, u32, u32, u32) {
        let code = |v: Option<u32>| v.unwrap_or(0);
        (
            code(self.nls.map(|v| v as u32)),
            code(self.nls_ls.map(|v| v as u32)),
            code(self.ls.map(|v| v as u32)),
            code(self.lss.map(|v| v as u32)),
        )
    }

    /// [`argv`](Self::argv) in the WASI `args_get` layout, for `rt_sim_set_args`.
    pub fn to_wasi_args(&self) -> Vec<u8> {
        let mut b = Vec::new();
        for a in &self.argv {
            b.extend_from_slice(a.as_bytes());
            b.push(0);
        }
        b
    }
}

/// What the runtime can serve, so [`check`] fails an unsupported request at startup
/// rather than running a different solver.
#[derive(Clone, Copy, Debug)]
pub struct Capabilities {
    /// SuiteSparse KLU, which is also IDA's default linear solver.
    pub klu: bool,
    /// SUNDIALS KINSOL, the `-nls=kinsol` nonlinear solver.
    pub kinsol: bool,
    /// Lis, the iterative `-ls=lis`/`-lss=lis`.
    pub lis: bool,
    pub ida: bool,
    pub cvode: bool,
    /// This runtime has a wall clock, so `-alarm` can be honoured.
    pub alarm: bool,
    /// This runtime can compile a regex, so `-variableFilter` can be honoured.
    pub variable_filter: bool,
    /// Ipopt is linked, so `method="optimization"` / `-s=optimization` can run.
    pub optimization: bool,
}

pub const GBODE_DISABLED: &str =
    "integration method gbode is disabled in the Rust simulation runtime; use --simCodeTarget=C instead";
pub const GBODE_SHORTHAND_DISABLED: &str = "this integration method is a shorthand for gbode, which is disabled in the \
     Rust simulation runtime; use --simCodeTarget=C instead";

/// Whether `method` is one of the names C turns into a gbode setup.
pub fn is_gbode_shorthand(method: &str) -> bool {
    SOLVERS
        .iter()
        .any(|(n, s, _)| *n == method && *s == Solver::GbodeShorthand)
}

/// Whether `method` is a value of `-s`.
pub fn is_solver_name(method: &str) -> bool {
    SOLVERS.iter().any(|(n, ..)| *n == method)
}

static CVODE_LINKED: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(cfg!(sundials));

/// Whether CVODE is linked, as the last [`check`] was told.
pub fn cvode_linked() -> bool {
    CVODE_LINKED.load(core::sync::atomic::Ordering::Relaxed)
}

/// Reject flag values this runtime cannot honour.
pub fn check(f: &SimFlags, cap: Capabilities) -> Result<(), String> {
    CVODE_LINKED.store(cap.cvode, core::sync::atomic::Ordering::Relaxed);
    // Each solver library is linked on its own, so each is its own question --
    // the same one `Offer::With*` asks in the tables below.
    for (flag, name, have) in [
        (
            "nls",
            match f.nls {
                Some(Nls::Kinsol) => Some("kinsol"),
                Some(Nls::KinsolB) => Some("experimental-kinsol"),
                _ => None,
            },
            cap.kinsol,
        ),
        ("nlsLS", (f.nls_ls == Some(NlsLs::Klu)).then_some("klu"), cap.klu),
        ("ls", (f.ls == Some(Ls::Klu)).then_some("klu"), cap.klu),
        ("ls", (f.ls == Some(Ls::Lis)).then_some("lis"), cap.lis),
        ("lss", (f.lss == Some(Lss::Klu)).then_some("klu"), cap.klu),
        ("lss", (f.lss == Some(Lss::Lis)).then_some("lis"), cap.lis),
    ] {
        if let (Some(name), false) = (name, have) {
            return Err(format!("-{flag}={name}: this runtime has no {name}"));
        }
    }
    if f.alarm.is_some() && !cap.alarm {
        return Err("-alarm: this runtime has no wall clock".to_string());
    }
    if f.variable_filter.is_some() && !cap.variable_filter {
        return Err("-variableFilter: this runtime has no regex engine".to_string());
    }
    if f.solver == Some(Solver::Gbode) {
        return Err(GBODE_DISABLED.to_string());
    }
    if f.solver == Some(Solver::GbodeShorthand) {
        return Err(GBODE_SHORTHAND_DISABLED.to_string());
    }
    let unsupported = match f.solver {
        Some(Solver::Ida) if !cap.ida => "ida",
        Some(Solver::Cvode) if !cap.cvode => "cvode",
        Some(Solver::Optimization) if !cap.optimization => "optimization",
        _ => return Ok(()),
    };
    let have: Vec<String> = supported(cap)
        .into_iter()
        .find(|(n, _)| *n == "s")
        .map(|(_, v)| v.iter().map(|n| alloc::format!("`{n}`")).collect())
        .unwrap_or_default();
    Err(format!(
        "-s={unsupported}: this runtime supports {} only",
        have.join(", ")
    ))
}

/// The values each solver flag accepts on this build, in menu order. A UI offering
/// only these never builds a command line [`check`] rejects. `default` is left out:
/// omitting a flag selects it.
pub fn supported(cap: Capabilities) -> Vec<(&'static str, Vec<&'static str>)> {
    let mut menu = alloc::vec![
        ("s", offered(SOLVERS, cap)),
        ("nls", offered(NLS_VALUES, cap)),
        ("nlsLS", offered(NLS_LS_VALUES, cap)),
        ("ls", offered(LS_VALUES, cap)),
        ("lss", offered(LSS_VALUES, cap)),
        ("iim", offered(INIT_METHODS, cap)),
    ];
    if cap.ida {
        menu.push(("idaLS", offered(IDA_LS_VALUES, cap)));
    }
    if cap.cvode {
        menu.push(("cvodeLinearMultistepMethod", offered(CVODE_LMM_VALUES, cap)));
        menu.push(("cvodeNonlinearSolverIteration", offered(CVODE_ITER_VALUES, cap)));
    }
    menu
}

/// C's `FLAG_NAME` / `FLAG_TYPE` (`util/simulation_options.c`): every flag the C
/// runtime knows, and whether it takes a value. A name outside it is C's
/// `invalid command line option`; one inside it that [`parse`] does not handle is a
/// flag this runtime cannot honour. Both are errors — ignoring either runs
/// something the caller did not ask for.
const C_FLAGS: &[(&str, bool)] = &[
    ("abortSlowSimulation", false),
    ("alarm", true),
    ("clock", true),
    ("cpu", false),
    ("csvOstep", true),
    ("cvodeNonlinearSolverIteration", true),
    ("cvodeLinearMultistepMethod", true),
    ("cx", true),
    ("daeMode", false),
    ("deltaXLinearize", true),
    ("deltaXSolver", true),
    ("embeddedServer", true),
    ("embeddedServerPort", true),
    ("mat_sync", true),
    ("emit_protected", false),
    ("eps", true),
    ("f", true),
    ("help", true),
    ("homAdaptBend", true),
    ("homBacktraceStrategy", true),
    ("homHEps", true),
    ("homMaxLambdaSteps", true),
    ("homMaxNewtonSteps", true),
    ("homMaxTries", true),
    ("homNegStartDir", false),
    ("homotopyOnFirstTry", false),
    ("noHomotopyOnFirstTry", false),
    ("homTauDecFac", true),
    ("homTauDecFacPredictor", true),
    ("homTauIncFac", true),
    ("homTauIncThreshold", true),
    ("homTauMax", true),
    ("homTauMin", true),
    ("homTauStart", true),
    ("idaMaxErrorTestFails", true),
    ("idaMaxNonLinIters", true),
    ("idaMaxConvFails", true),
    ("idaNonLinConvCoef", true),
    ("idaLS", true),
    ("idaScaling", false),
    ("idaSensitivity", false),
    ("ignoreHideResult", false),
    ("iif", true),
    ("iim", true),
    ("iit", true),
    ("ils", true),
    ("initialStepSize", true),
    ("csvInput", true),
    ("stateFile", true),
    ("inputPath", true),
    ("ipopt_hesse", true),
    ("ipopt_init", true),
    ("ipopt_jac", true),
    ("ipopt_max_iter", true),
    ("ipopt_warm_start", true),
    ("jacobian", true),
    ("jacobianNominalFactor", true),
    ("l", true),
    ("l_datarec", false),
    ("logFormat", true),
    ("ls", true),
    ("ls_ipopt", true),
    ("lss", true),
    ("lssMaxDensity", true),
    ("lssMinSize", true),
    ("listVariables", false),
    ("lv", true),
    ("lvMaxWarn", true),
    ("lv_time", true),
    ("lv_system", true),
    ("mbi", true),
    ("mei", true),
    ("maxIntegrationOrder", true),
    ("maxStepSize", true),
    ("maxStepRetries", true),
    ("minRetryStepSize", true),
    ("measureTimePlotFormat", true),
    ("moo", false),
    ("moo_l2bn_p1_it", true),
    ("moo_l2bn_p2_it", true),
    ("moo_l2bn_p2_lvl", true),
    ("newtonFTol", true),
    ("newtonMaxSteps", true),
    ("newtonMaxStepFactor", true),
    ("newtonXTol", true),
    ("newtonJacUpdates", true),
    ("newton", true),
    ("nls", true),
    ("nlsInfo", false),
    ("nlsLS", true),
    ("nlssMaxDensity", true),
    ("nlssMinSize", true),
    ("nlsJacTestATol", true),
    ("nlsJacTestRTol", true),
    ("noemit", false),
    ("noEquidistantTimeGrid", false),
    ("noEquidistantOutputFrequency", true),
    ("noEquidistantOutputTime", true),
    ("noEventEmit", false),
    ("noRestart", false),
    ("noRootFinding", false),
    ("noScaling", false),
    ("noSuppressAlg", false),
    ("optDebugJac", true),
    ("optimizerNP", true),
    ("optimizerTimeGrid", true),
    ("output", true),
    ("outputFormat", true),
    ("outputPath", true),
    ("override", true),
    ("overrideFile", true),
    ("port", true),
    ("r", true),
    ("reconcile", false),
    ("reconcileBoundaryConditions", false),
    ("reconcileState", false),
    ("gbm", true),
    ("gbctrl", true),
    ("gbctrl_evnt_reinit", false),
    ("gbctrl_filter", true),
    ("gbctrl_fhr", false),
    ("gberr", true),
    ("gbint", true),
    ("gbnls", true),
    ("gbnls_internal_damping", true),
    ("gbnls_internal_jackeep", true),
    ("gbfm", true),
    ("gbfctrl", true),
    ("gbferr", true),
    ("gbfint", true),
    ("gbfnls", true),
    ("gbratio", true),
    ("rt", true),
    ("s", true),
    ("saveInitialGuess_system", true),
    ("single", false),
    ("steps", false),
    ("startTime", true),
    ("steadyState", false),
    ("steadyStateTol", true),
    ("stepSize", true),
    ("stopAtSystem", true),
    ("stopTime", true),
    ("svdCount", true),
    ("svdSigma", true),
    ("svdTol", true),
    ("sx", true),
    ("tolerance", true),
    ("keepHessian", true),
    ("variableFilter", true),
    ("w", false),
    ("parmodNumThreads", true),
    ("parmodScheduler", true),
    ("parmodClustering", true),
    ("parmodClustersPerLevel", true),
    ("parmodExportTaskGraph", true),
    ("parmodImportClustering", true),
    ("parmodDumpStages", true),
];

/// C's `INIT_INIT_METHOD` (`simulation_options.c`).
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum InitMethod {
    /// Solve the initial system.
    #[default]
    Symbolic,
    /// Leave every variable at its start value; C's `IIM_NONE`.
    None,
}

const INIT_METHODS: &[Value<InitMethod>] = &[
    ("none", InitMethod::None, Offer::Always),
    ("symbolic", InitMethod::Symbolic, Offer::Always),
];

/// C's `JACOBIAN_METHOD` (`jacobian_util.h`).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum JacobianMethod {
    ColoredNumJac,
    InternalNumJac,
    ColoredSymJac,
    ColoredSymJacAdj,
    NumJac,
    SymJac,
    BicoloredSymJac,
}

impl JacobianMethod {
    /// C's `JACOBIAN_METHOD_NAME`, the `-jacobian` value.
    pub fn name(self) -> &'static str {
        JACOBIAN_METHODS
            .iter()
            .find(|(_, m, _)| *m == self)
            .map_or("", |(n, _, _)| n)
    }
}

/// C's `JACOBIAN_METHOD_NAME` (`simulation_options.c`).
const JACOBIAN_METHODS: &[Value<JacobianMethod>] = &[
    ("coloredNumerical", JacobianMethod::ColoredNumJac, Offer::Always),
    ("internalNumerical", JacobianMethod::InternalNumJac, Offer::Always),
    ("coloredSymbolical", JacobianMethod::ColoredSymJac, Offer::Always),
    (
        "coloredSymbolicalAdjoint",
        JacobianMethod::ColoredSymJacAdj,
        Offer::Always,
    ),
    ("numerical", JacobianMethod::NumJac, Offer::Always),
    ("symbolical", JacobianMethod::SymJac, Offer::Always),
    ("bicoloredSymbolical", JacobianMethod::BicoloredSymJac, Offer::Always),
];

/// C flags deliberately let through.
const IGNORED_FLAGS: &[&str] = &[];

static EXECUTABLE: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(false);

/// Accept the flags only a simulation executable serves: `-port`,
/// `-logFormat=xmltcp`, `-f`, `-cpu`, `-steps`, `-clock`, `-rt`, `-lv_system` and
/// `-nlsInfo`.
pub fn serve_executable() {
    EXECUTABLE.store(true, core::sync::atomic::Ordering::Relaxed);
}

fn executable_served() -> bool {
    EXECUTABLE.load(core::sync::atomic::Ordering::Relaxed)
}

/// Parse an argv slice (`argv[0]` is the program name and is skipped).
/// `-flag=value` and `-flag value` are both accepted, as in the C runtime.
/// An unrecognized *value* for a recognized flag is an error listing what is
/// accepted; so is a flag this runtime does not implement (see [`C_FLAGS`]).
pub fn parse<S: AsRef<str>>(argv: &[S]) -> Result<SimFlags, String> {
    let mut f = SimFlags {
        argv: argv.iter().map(|a| a.as_ref().to_string()).collect(),
        ..SimFlags::default()
    };
    let mut i = 1;
    while i < argv.len() {
        let arg = argv[i].as_ref();
        i += 1;
        let Some(body) = arg.strip_prefix('-') else { continue };
        let (name, inline) = match body.split_once('=') {
            Some((n, v)) => (n, Some(v)),
            None => (body, None),
        };
        // A value-taking flag may carry it inline or as the next argument.
        let mut value = |name: &str| -> Result<String, String> {
            if let Some(v) = inline {
                return Ok(v.to_string());
            }
            let v = argv.get(i).ok_or_else(|| format!("-{name} needs a value"))?;
            i += 1;
            Ok(v.as_ref().to_string())
        };
        match name {
            "s" | "solver" => f.solver = Some(pick("s", &value(name)?, SOLVERS)?),
            "nls" => f.nls = Some(pick("nls", &value(name)?, NLS_VALUES)?),
            "nlsLS" => f.nls_ls = Some(pick("nlsLS", &value(name)?, NLS_LS_VALUES)?),
            "ls" => f.ls = Some(pick("ls", &value(name)?, LS_VALUES)?),
            "lss" => f.lss = Some(pick("lss", &value(name)?, LSS_VALUES)?),
            "lv" => {
                for s in value(name)?.split(',') {
                    let s = s.trim();
                    if !s.is_empty() {
                        f.log.push(s.to_uppercase());
                    }
                }
            }
            "lvMaxWarn" => {
                f.max_warn = Some(
                    value(name)?
                        .parse::<u32>()
                        .map_err(|_| "-lvMaxWarn takes an integer argument".to_string())?,
                )
            }
            "override" => push_raw_str(f.override_raw.get_or_insert_with(String::new), value(name)?),
            "overrideFile" => {
                let path = value(name)?;
                let joined = read_override_file(&path)?;
                let (paths, lines) = f.override_file.get_or_insert_with(Default::default);
                push_raw_str(paths, path);
                push_raw_str(lines, joined);
            }
            "output" => f.output_vars = split_top_level(&value(name)?),
            "startTime" => f.start_time = Some(real(name, &value(name)?)?),
            "stopTime" => f.stop_time = Some(real(name, &value(name)?)?),
            "tolerance" => f.tolerance = Some(real(name, &value(name)?)?),
            "outputFormat" => f.output_format = Some(output_format(&value(name)?)?),
            "noemit" => f.noemit = true,
            "listVariables" => f.list_variables = true,
            "single" => f.single_precision = true,
            "mat_sync" => f.mat_sync = Some(int(name, &value(name)?)?.max(0) as u32),
            "outputPath" => f.output_path = Some(value(name)?),
            "measureTimePlotFormat" => f.measure_time_plot_format = Some(value(name)?),
            "iit" => f.init_time = Some(real(name, &value(name)?)?),
            "mei" => f.max_event_iter = Some(int(name, &value(name)?)?.max(0) as u32),
            "mbi" => f.max_bisection_iter = Some(int(name, &value(name)?)?.max(0) as u32),
            "homAdaptBend" => f.hom.adapt_bend = Some(real(name, &value(name)?)?),
            "homHEps" => f.hom.h_eps = Some(real(name, &value(name)?)?),
            "homMaxLambdaSteps" => f.hom.max_lambda_steps = Some(int(name, &value(name)?)?.into()),
            "homMaxNewtonSteps" => f.hom.max_newton_steps = Some(int(name, &value(name)?)?.into()),
            "homMaxTries" => f.hom.max_tries = Some(int(name, &value(name)?)?.into()),
            "homTauDecFac" => f.hom.tau_dec = Some(real(name, &value(name)?)?),
            "homTauDecFacPredictor" => f.hom.tau_dec_pred = Some(real(name, &value(name)?)?),
            "homTauIncFac" => f.hom.tau_inc = Some(real(name, &value(name)?)?),
            "homTauIncThreshold" => f.hom.tau_inc_threshold = Some(real(name, &value(name)?)?),
            "homTauMax" => f.hom.tau_max = Some(real(name, &value(name)?)?),
            "homTauMin" => f.hom.tau_min = Some(real(name, &value(name)?)?),
            "homTauStart" => f.hom.tau_start = Some(real(name, &value(name)?)?),
            "homBacktraceStrategy" => {
                let v = value(name)?;
                f.hom.orthogonal_backtrace = match v.as_str() {
                    "fix" => false,
                    "orthogonal" => true,
                    _ => return Err(format!("-homBacktraceStrategy={v}: expected fix or orthogonal")),
                };
            }
            "homNegStartDir" => f.hom.neg_start_dir = true,
            "newtonFTol" => f.newton_ftol = Some(real(name, &value(name)?)?),
            "newtonXTol" => f.newton_xtol = Some(real(name, &value(name)?)?),
            "newtonMaxStepFactor" => f.newton_max_step_factor = Some(real(name, &value(name)?)?),
            "newton" => f.newton_strategy = Some(pick("newton", &value(name)?, NEWTON_STRATEGIES)?),
            "newtonMaxSteps" => f.newton_max_steps = Some(int(name, &value(name)?)?),
            "newtonJacUpdates" => f.newton_jac_updates = Some(jac_updates(&value(name)?)?),
            "noScaling" => f.no_scaling = true,
            "stopAtSystem" => f.stop_at_system = Some(int(name, &value(name)?)?),
            "deltaXSolver" => f.delta_x_solver = Some(real(name, &value(name)?)?),
            "saveInitialGuess_system" => {
                let v = value(name)?;
                let bad = || {
                    "Error: Invalid format for --saveInitialGuess_system flag - Expected: '--saveInitialGuess_system=/path/to/file.mat,nls_index')".to_string()
                };
                let (path, idx) = v.rsplit_once(',').ok_or_else(bad)?;
                let idx: i32 = idx.trim().parse().map_err(|_| bad())?;
                if idx < 0 {
                    return Err(bad());
                }
                f.save_initial_guess = Some((path.to_string(), idx));
            }
            "svdCount" => f.svd_count = Some(int(name, &value(name)?)?),
            "svdSigma" => f.svd_sigma = Some(real(name, &value(name)?)?),
            "svdTol" => f.svd_tol = Some(real(name, &value(name)?)?),
            "nlsJacTestATol" => f.nls_jac_test_atol = Some(real(name, &value(name)?)?),
            "nlsJacTestRTol" => f.nls_jac_test_rtol = Some(real(name, &value(name)?)?),
            "steadyState" => f.steady_state = true,
            "steadyStateTol" => f.steady_state_tol = Some(real(name, &value(name)?)?),
            "w" => f.show_all_warnings = true,
            "daeMode" => f.dae_mode = true,
            "logFormat" => match value(name)?.as_str() {
                "text" => (f.log_xml, f.log_xmltcp) = (false, false),
                "xml" => (f.log_xml, f.log_xmltcp) = (true, false),
                "xmltcp" if executable_served() => (f.log_xml, f.log_xmltcp) = (true, true),
                v => return Err(format!("-logFormat={v}: this runtime writes `text` or `xml` logs")),
            },
            "f" if executable_served() => f.init_xml = Some(value(name)?),
            "cpu" if executable_served() => f.cpu_time = true,
            "steps" if executable_served() => f.solver_steps = true,
            "clock" if executable_served() => f.clock = Some(value(name)?),
            "rt" if executable_served() => f.real_time = Some(real(name, &value(name)?)?),
            "lv_system" if executable_served() => f.lv_system = Some(value(name)?),
            "nlsInfo" if executable_served() => f.nls_info = true,
            "port" if executable_served() => {
                let v = value(name)?;
                f.port = Some(
                    v.trim()
                        .parse()
                        .map_err(|_| format!("-port={v}: expected a TCP port"))?,
                );
            }
            "emit_protected" => f.emit_protected = true,
            "ignoreHideResult" => f.ignore_hide_result = true,
            "variableFilter" => f.variable_filter = Some(value(name)?),
            "r" => f.result_file = Some(value(name)?),
            "iif" => f.init_file = Some(value(name)?),
            // The optimizer's flags (`method="optimization"`).
            "optimizerNP" => f.optimizer_np = Some(int(name, &value(name)?)?),
            "optimizerTimeGrid" => f.optimizer_tgrid = Some(value(name)?),
            "ipopt_init" => f.ipopt_init = Some(value(name)?),
            "ipopt_hesse" => f.ipopt_hesse = Some(value(name)?),
            "ipopt_max_iter" => f.ipopt_max_iter = Some(value(name)?),
            "ipopt_warm_start" => f.ipopt_warm_start = Some(value(name)?),
            "ls_ipopt" => f.ls_ipopt = Some(value(name)?),
            "keepHessian" => f.keep_hessian = Some(int(name, &value(name)?)?),
            "stateFile" => f.state_file = Some(value(name)?),
            "csvInput" => f.csv_input = Some(value(name)?),
            "inputPath" => f.input_path = Some(value(name)?),
            "reconcile" => f.reconcile = true,
            "reconcileBoundaryConditions" => f.reconcile_boundary = true,
            "reconcileState" => f.reconcile_state = true,
            "sx" => f.recon_sx = Some(value(name)?),
            "cx" => f.recon_cx = Some(value(name)?),
            "eps" => f.recon_eps = Some(value(name)?),
            "csvOstep" => f.csv_ostep = Some(value(name)?),
            "optDebugJac" => f.opt_debug_jac = Some(value(name)?),
            // C declares `-ipopt_jac` but never reads it; accept and ignore, as it does.
            "ipopt_jac" => {
                let _ = value(name)?;
            }
            "noEquidistantTimeGrid" => f.no_equidistant_grid = true,
            "noEquidistantOutputFrequency" => {
                f.no_equidistant_freq = Some(
                    value(name)?
                        .parse::<u32>()
                        .map_err(|_| "-noEquidistantOutputFrequency needs an integer".to_string())?,
                )
            }
            "noEventEmit" => f.no_event_emit = true,
            // What it selects is settled by C's `setJacobianMethod`.
            "jacobian" => {
                let v = value(name)?;
                let m = JACOBIAN_METHODS.iter().find(|(n, ..)| *n == v);
                f.jacobian = Some(m.ok_or_else(|| format!("Unknown value `{v}` for flag `-jacobian`"))?.1);
            }
            "lssMaxDensity" => f.lss_max_density = Some(real(name, &value(name)?)?),
            "lssMinSize" => f.lss_min_size = Some(int(name, &value(name)?)?),
            "nlssMaxDensity" => f.nlss_max_density = Some(real(name, &value(name)?)?),
            "nlssMinSize" => f.nlss_min_size = Some(int(name, &value(name)?)?),
            "maxStepSize" => f.max_step_size = Some(real(name, &value(name)?)?),
            "maxStepRetries" => {
                let n = int(name, &value(name)?)?;
                f.max_step_retries =
                    Some(u32::try_from(n).map_err(|_| format!("maximum number of step retries {n} is not allowed"))?);
            }
            "minRetryStepSize" => {
                let h = real(name, &value(name)?)?;
                if !(h > 0.0) {
                    return Err(format!(
                        "minimum step size for retries {} is not allowed",
                        crate::omclog::g(h, 0, 6)
                    ));
                }
                f.min_retry_step_size = Some(h);
            }
            "noEquidistantOutputTime" => {
                f.no_equidistant_time = Some(
                    value(name)?
                        .parse::<f64>()
                        .map_err(|_| "-noEquidistantOutputTime needs a number".to_string())?,
                )
            }
            "iim" => f.init_method = pick("iim", &value(name)?, INIT_METHODS)?,
            "abortSlowSimulation" => f.abort_slow = true,
            "alarm" => {
                let secs = value(name)?
                    .parse::<u32>()
                    .map_err(|_| "-alarm takes an integer argument".to_string())?;
                f.alarm = (secs > 0).then_some(secs);
            }
            "ils" => {
                f.init_lambda_steps = Some(
                    value(name)?
                        .parse::<i32>()
                        .map_err(|_| "-ils needs an integer".to_string())?,
                )
            }
            "stepSize" => {
                f.step_size = Some(
                    value(name)?
                        .parse::<f64>()
                        .map_err(|_| "-stepSize needs a number".to_string())?,
                )
            }
            "jacobianNominalFactor" => {
                f.jacobian_nominal_factor = Some(
                    value(name)?
                        .parse::<f64>()
                        .map_err(|_| "-jacobianNominalFactor needs a number".to_string())?,
                )
            }
            "idaLS" => f.ida_ls = Some(pick("idaLS", &value(name)?, IDA_LS_VALUES)?),
            "cvodeLinearMultistepMethod" => f.cvode_lmm = Some(pick(name, &value(name)?, CVODE_LMM_VALUES)?),
            "cvodeNonlinearSolverIteration" => f.cvode_iter = Some(pick(name, &value(name)?, CVODE_ITER_VALUES)?),
            "idaSensitivity" => f.ida_sensitivity = true,
            "idaMaxErrorTestFails" => f.ida_max_err_test_fails = Some(int(name, &value(name)?)?),
            "idaMaxNonLinIters" => f.ida_max_nonlin_iters = Some(int(name, &value(name)?)?),
            "idaMaxConvFails" => f.ida_max_conv_fails = Some(int(name, &value(name)?)?),
            "idaNonLinConvCoef" => f.ida_nonlin_conv_coef = Some(real(name, &value(name)?)?),
            "noSuppressAlg" => f.ida_no_suppress_alg = true,
            "maxIntegrationOrder" => f.max_order = Some(int(name, &value(name)?)?),
            "initialStepSize" => f.initial_step_size = Some(real(name, &value(name)?)?),
            "homotopyOnFirstTry" => f.homotopy_on_first_try = Some(true),
            "noHomotopyOnFirstTry" => f.homotopy_on_first_try = Some(false),
            "noRestart" => f.no_restart = true,
            "noRootFinding" => f.no_root_finding = true,
            "lv_time" => f.lv_time = Some(lv_time_window(&value(name)?)?),
            "l" => f.linearize = Some(real(name, &value(name)?)?),
            "l_datarec" => f.linearize_datarec = true,
            "deltaXLinearize" => f.delta_x_linearize = Some(real(name, &value(name)?)?),
            "parmodNumThreads" => f.parmod_num_threads = Some(int(name, &value(name)?)?),
            "parmodScheduler" => f.parmod_scheduler = Some(value(name)?),
            "parmodClustering" => f.parmod_clustering = Some(value(name)?),
            "parmodClustersPerLevel" => f.parmod_clusters_per_level = Some(int(name, &value(name)?)?),
            "parmodExportTaskGraph" => f.parmod_export_taskgraph = Some(value(name)?),
            "parmodImportClustering" => f.parmod_import_clustering = Some(value(name)?),
            "parmodDumpStages" => f.parmod_dump_stages = Some(value(name)?),
            // The `-gb*` family is stored by name; gbode validates the values when
            // it is built, so an unused one is still rejected (C ignores it).
            _ if name.starts_with("gb") && C_FLAGS.iter().any(|(n, _)| *n == name) => {
                let takes_value = C_FLAGS.iter().find(|(n, _)| *n == name).is_some_and(|(_, v)| *v);
                let v = if takes_value { value(name)? } else { String::new() };
                f.gb.push((name.to_string(), v));
            }
            _ => {
                let known = C_FLAGS.iter().find(|(n, _)| *n == name);
                if known.is_some_and(|(_, takes_value)| *takes_value) && inline.is_none() {
                    // Consume the separate value, so it is not read as a flag itself.
                    i += 1;
                }
                match known {
                    None => return Err(format!("invalid command line option: {arg}")),
                    Some((n, _)) if !IGNORED_FLAGS.contains(n) => {
                        f.unknown.push(arg.to_string());
                        return Err(format!("-{n}: not implemented by this runtime"));
                    }
                    Some(_) => {}
                }
            }
        }
    }
    if f.log_xmltcp && f.port.is_none() {
        return Err("xmltcp log format requires a TCP-port to be passed (and successfully open)".into());
    }
    // As C joins it at each read site: always for `-csvInput`, and for `-iif` only
    // when the name does not already resolve on its own.
    if let Some(dir) = f.input_path.clone() {
        if let Some(csv) = &f.csv_input {
            f.csv_input = Some(format!("{dir}/{csv}"));
        }
        if let Some(init) = &f.init_file
            && !file_exists(init)
        {
            f.init_file = Some(format!("{dir}/{init}"));
        }
    }
    // C's `doOverride` reads `-override` first, then the file; a later entry for the
    // same name wins.
    for raw in [
        f.override_raw.as_deref(),
        f.override_file.as_ref().map(|(_, j)| j.as_str()),
    ] {
        for item in raw.into_iter().flat_map(split_overrides) {
            if let Some((n, v)) = item.split_once('=') {
                f.overrides.push((n.trim().to_string(), unquote_override(v.trim())?));
            }
        }
    }
    f.log_mask = crate::omclog::mask_from_streams(&f.log)?;
    if f.show_all_warnings {
        f.log_mask |= crate::omclog::SHOW_ALL_WARNINGS;
    }
    Ok(f)
}

/// C's `FLAG_REPEAT_POLICY_COMBINE` for a repeated `-override`/`-overrideFile`.
fn push_raw_str(dst: &mut String, v: String) {
    if !dst.is_empty() {
        dst.push(',');
    }
    dst.push_str(&v);
}

/// C's `-overrideFile` read: every `\n`-terminated line, trimmed, `//`-comments
/// dropped, joined with commas into one `-override` string.
#[cfg(feature = "std")]
fn read_override_file(path: &str) -> Result<String, String> {
    #[cfg(feature = "vfs")]
    let text = openmodelica_wasi::fs::read_to_string(path);
    #[cfg(not(feature = "vfs"))]
    let text = std::fs::read_to_string(path);
    let text = text.map_err(|e| format!("simulation_input.c: could not read overrideFile {path}: {e}"))?;
    let mut out = Vec::new();
    for line in text.split_inclusive('\n').filter(|l| l.ends_with('\n')) {
        let line = line.trim();
        // C's comment test reads both characters whatever the first one is.
        if line.is_empty() || line.starts_with('/') || line.as_bytes().get(1) == Some(&b'/') {
            continue;
        }
        out.push(line);
    }
    Ok(out.join(","))
}

#[cfg(not(feature = "std"))]
fn read_override_file(path: &str) -> Result<String, String> {
    Err(format!("-overrideFile={path}: this runtime has no filesystem"))
}

/// C's `omc_file_exists`. False without a filesystem, so the prefix is applied and
/// the read reports the one path it tried.
#[cfg(feature = "std")]
fn file_exists(path: &str) -> bool {
    std::path::Path::new(path).exists()
}

#[cfg(not(feature = "std"))]
fn file_exists(_path: &str) -> bool {
    false
}

/// C's `initializeResultData` formats. `ia` is C's and would need a writer of
/// its own.
fn output_format(v: &str) -> Result<String, String> {
    match v {
        "mat" | "csv" | "plt" | "arrow" | "empty" => Ok(v.to_string()),
        "ia" => Err(format!(
            "-outputFormat={v}: this runtime writes `mat`/`csv`/`plt`/`arrow` results, or `empty` for none"
        )),
        _ => Err(format!("Unknown output format: {v}")),
    }
}

/// The `-hom*` flags, mirroring the `model_help.c` globals.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct HomFlags {
    pub adapt_bend: Option<f64>,
    pub h_eps: Option<f64>,
    pub max_lambda_steps: Option<i64>,
    pub max_newton_steps: Option<i64>,
    pub max_tries: Option<i64>,
    pub tau_dec: Option<f64>,
    pub tau_dec_pred: Option<f64>,
    pub tau_inc: Option<f64>,
    pub tau_inc_threshold: Option<f64>,
    pub tau_max: Option<f64>,
    pub tau_min: Option<f64>,
    pub tau_start: Option<f64>,
    /// `-homBacktraceStrategy=orthogonal` (C's `homBacktraceStrategy == 2`).
    pub orthogonal_backtrace: bool,
    /// `-homNegStartDir`: start the continuation towards decreasing lambda.
    pub neg_start_dir: bool,
}

/// [`HomFlags`] with C's defaults filled in.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct HomTuning {
    pub adapt_bend: f64,
    pub h_eps: f64,
    pub tau_dec: f64,
    pub tau_dec_pred: f64,
    pub tau_inc: f64,
    pub tau_inc_threshold: f64,
    pub tau_max: f64,
    pub tau_min: f64,
    pub tau_start: f64,
    /// 0 = C's `homMaxLambdaSteps` default, which the solver reads as `size*100`.
    pub max_lambda_steps: u32,
    pub max_newton_steps: u32,
    pub max_tries: u32,
    pub orthogonal_backtrace: bool,
    pub neg_start_dir: bool,
}

pub fn hom_tuning(f: &SimFlags) -> HomTuning {
    HomTuning {
        adapt_bend: f.hom.adapt_bend.unwrap_or(0.5),
        h_eps: f.hom.h_eps.unwrap_or(1e-5),
        tau_dec: f.hom.tau_dec.unwrap_or(10.0),
        tau_dec_pred: f.hom.tau_dec_pred.unwrap_or(2.0),
        tau_inc: f.hom.tau_inc.unwrap_or(2.0),
        tau_inc_threshold: f.hom.tau_inc_threshold.unwrap_or(10.0),
        tau_max: f.hom.tau_max.unwrap_or(10.0),
        tau_min: f.hom.tau_min.unwrap_or(1e-4),
        tau_start: f.hom.tau_start.unwrap_or(0.2),
        max_lambda_steps: f.hom.max_lambda_steps.unwrap_or(0).max(0) as u32,
        max_newton_steps: f.hom.max_newton_steps.unwrap_or(20).max(0) as u32,
        max_tries: f.hom.max_tries.unwrap_or(10).max(0) as u32,
        orthogonal_backtrace: f.hom.orthogonal_backtrace,
        neg_start_dir: f.hom.neg_start_dir,
    }
}

/// `-lssMaxDensity` / `-lssMinSize` / `-nlssMaxDensity` / `-nlssMinSize`.
/// `lss_given` / `nlss_given`: either flag of the pair was given, which replaces
/// the compiler's dense/sparse choice for that kind of system.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SparseThresholds {
    pub lss_max_density: f64,
    pub lss_min_size: i32,
    pub lss_given: bool,
    pub nlss_max_density: f64,
    pub nlss_min_size: i32,
    pub nlss_given: bool,
}

impl SparseThresholds {
    /// C's defaults (`simulation_options.h`), which `SimCodeCodegenUtil.useSparseSolver`
    /// applies too.
    pub const DEFAULT: Self = Self {
        lss_max_density: 0.2,
        lss_min_size: 1000,
        lss_given: false,
        nlss_max_density: 0.1,
        nlss_min_size: 1000,
        nlss_given: false,
    };

    /// Sparse when the density is under `max_density` or the size over `min_size`.
    pub fn sparse(size: usize, nnz: usize, max_density: f64, min_size: i32) -> bool {
        nnz as f64 / (size as f64 * size as f64) < max_density || size as i64 > min_size as i64
    }
}

pub fn sparse_thresholds(f: &SimFlags) -> SparseThresholds {
    let d = SparseThresholds::DEFAULT;
    SparseThresholds {
        lss_max_density: f.lss_max_density.unwrap_or(d.lss_max_density),
        lss_min_size: f.lss_min_size.unwrap_or(d.lss_min_size),
        lss_given: f.lss_max_density.is_some() || f.lss_min_size.is_some(),
        nlss_max_density: f.nlss_max_density.unwrap_or(d.nlss_max_density),
        nlss_min_size: f.nlss_min_size.unwrap_or(d.nlss_min_size),
        nlss_given: f.nlss_max_density.is_some() || f.nlss_min_size.is_some(),
    }
}

/// C's `simulation_runtime.c` startup notices for the flags that move a solver
/// constant, in its order. Rendered by the caller, which owns the run's log.
pub fn notices(f: &SimFlags) -> Vec<(crate::omclog::LogType, String)> {
    let g = |v: f64| crate::format_g(v, 6);
    let ff = |v: f64| crate::omclog::f(v, 0, 6);
    let mut out = Vec::new();
    for (name, v) in [("homAdaptBend", f.hom.adapt_bend), ("homHEps", f.hom.h_eps)] {
        if let Some(v) = v {
            out.push((
                crate::omclog::INFO,
                format!("homotopy parameter {name} changed to {}", ff(v)),
            ));
        }
    }
    for (name, v) in [
        ("homMaxLambdaSteps", f.hom.max_lambda_steps),
        ("homMaxNewtonSteps", f.hom.max_newton_steps),
        ("homMaxTries", f.hom.max_tries),
    ] {
        if let Some(v) = v {
            out.push((crate::omclog::INFO, format!("homotopy parameter {name} changed to {v}")));
        }
    }
    for (name, v) in [
        ("homTauDecreasingFactor", f.hom.tau_dec),
        ("homTauDecreasingFactorPredictor", f.hom.tau_dec_pred),
        ("homTauIncreasingFactor", f.hom.tau_inc),
        ("homTauIncreasingThreshold", f.hom.tau_inc_threshold),
        ("homTauMax", f.hom.tau_max),
        ("homTauMin", f.hom.tau_min),
        ("homTauStart", f.hom.tau_start),
    ] {
        if let Some(v) = v {
            out.push((
                crate::omclog::INFO,
                format!("homotopy parameter {name} changed to {}", ff(v)),
            ));
        }
    }
    for (kind, density, size) in [
        ("linear", f.lss_max_density, f.lss_min_size),
        ("non-linear", f.nlss_max_density, f.nlss_min_size),
    ] {
        if let Some(d) = density {
            out.push((
                crate::omclog::INFO,
                format!("Maximum density for using {kind} sparse solver changed to {}", ff(d)),
            ));
        }
        if let Some(n) = size {
            out.push((
                crate::omclog::INFO,
                format!("Minimum system size for using {kind} sparse solver changed to {n}"),
            ));
        }
    }
    if let Some(v) = f.newton_xtol {
        out.push((
            crate::omclog::INFO,
            format!(
                "Tolerance for updating solution vector in Newton solver changed to {}",
                g(v)
            ),
        ));
    }
    if let Some(v) = f.newton_ftol {
        out.push((
            crate::omclog::INFO,
            format!("Tolerance for accepting accuracy in Newton solver changed to {}", g(v)),
        ));
    }
    if let Some(n) = f.newton_max_steps {
        out.push((
            crate::omclog::INFO,
            format!("Maximum number of Newton steps for GBODE changed to {n}"),
        ));
    }
    if f.newton_max_step_factor.is_some() {
        // C prints `newtonFTol` here, not the factor.
        out.push((
            crate::omclog::INFO,
            format!(
                "Maximum step size factor for a Newton step changed to {}",
                g(newton_tuning(f).0)
            ),
        ));
    }
    if f.dae_mode {
        out.push((
            crate::omclog::WARNING,
            "The daeMode flag is *deprecated*, because it is not needed any more.\nIf a model is \
             compiled in \"DAEmode\" with compiler flag --daeMode, then it simulates automatically \
             in DAE mode."
                .to_string(),
        ));
    }
    if let Some(n) = f.init_lambda_steps {
        out.push((
            crate::omclog::INFO,
            if n <= 0 {
                "Number of lambda steps set to 0. Homotopy is disabled.".to_string()
            } else {
                format!("Number of lambda steps for homotopy approach changed to {n}")
            },
        ));
    }
    if let Some(v) = f.steady_state_tol {
        out.push((
            crate::omclog::INFO,
            format!("Tolerance for steady state detection changed to {}", g(v)),
        ));
    }
    if let Some(n) = f.max_bisection_iter {
        out.push((
            crate::omclog::INFO,
            format!("Maximum number of bisection iterations changed to {n}"),
        ));
    }
    if let Some(n) = f.max_event_iter {
        out.push((
            crate::omclog::INFO,
            format!("Maximum number of event iterations changed to {n}"),
        ));
    }
    out
}

/// [`notices`] through the log, for a caller that renders nothing itself.
pub fn print_notices(f: &SimFlags) {
    for (ty, msg) in notices(f) {
        match ty {
            crate::omclog::WARNING => crate::omclog::warning(crate::omclog::STDOUT, false, &msg),
            _ => crate::omclog::info(crate::omclog::STDOUT, false, &msg),
        }
    }
}

/// The `-steadyState` bound (C's default without `-steadyStateTol`), `None` when
/// the run is not looking for a steady state.
pub fn steady_state_tol(f: &SimFlags) -> Option<f64> {
    f.steady_state.then(|| f.steady_state_tol.unwrap_or(1e-3))
}

/// C's `newtonFTol` / `newtonXTol` / `maxStepFactor` (`model_help.c`), with C's
/// defaults where the flags are absent.
pub fn newton_tuning(f: &SimFlags) -> (f64, f64, f64) {
    (
        f.newton_ftol.unwrap_or(1e-12),
        f.newton_xtol.unwrap_or(1e-12),
        f.newton_max_step_factor.unwrap_or(1e12),
    )
}

/// C's `numericalDifferentiationDeltaXsolver`: `sqrt(DBL_EPSILON)` unless
/// `-deltaXSolver` says otherwise.
pub fn delta_x_solver(f: &SimFlags) -> f64 {
    f.delta_x_solver.unwrap_or(1.4901161193847656e-8)
}

/// `-newton`, `-noScaling` and `-stopAtSystem` as the wire codes
/// `rt_set_nls_options` takes.
pub fn nls_option_codes(f: &SimFlags) -> (u32, u32, i32) {
    (
        f.newton_strategy.map_or(0, |s| s as u32),
        f.no_scaling as u32,
        f.stop_at_system.unwrap_or(-1),
    )
}

/// C's `newtonMaxSteps` and `maxJacUpdate`, with C's defaults.
pub fn gb_kinsol_tuning(f: &SimFlags) -> (u32, [u32; 4]) {
    (
        f.newton_max_steps.unwrap_or(20).max(0) as u32,
        f.newton_jac_updates.unwrap_or([10, 3, 1, 1]).map(|v| v as u32),
    )
}

fn jac_updates(v: &str) -> Result<[i32; 4], String> {
    let mut out = [10, 3, 1, 1];
    let items: Vec<&str> = v.split(',').collect();
    if items.len() > 4 {
        return Err(format!("-newtonJacUpdates={v}: at most 4 entries"));
    }
    for (slot, item) in out.iter_mut().zip(items) {
        *slot = item
            .trim()
            .parse::<i32>()
            .ok()
            .filter(|n| *n >= 0)
            .ok_or_else(|| format!("newtonJacUpdates: takes non-negative integers (got '{v}')"))?;
    }
    Ok(out)
}

/// C's `nlsKinsolDenseDerivativeTest` tolerances: `100 * DBL_EPSILON` and `1e-4`
/// where the flags are absent.
pub fn jac_test_tolerances(f: &SimFlags) -> (f64, f64) {
    (
        f.nls_jac_test_atol.unwrap_or(100.0 * f64::EPSILON),
        f.nls_jac_test_rtol.unwrap_or(1e-4),
    )
}

/// C's `FLAG_SVD_SPARSE_COUNT` / `FLAG_SVD_SPARSE_SIGMA` / `FLAG_SVD_SPARSE_TOL`,
/// with C's defaults.
pub fn svd_params(f: &SimFlags) -> (i32, f64, f64) {
    (
        f.svd_count.unwrap_or(0),
        fmath::fabs(f.svd_sigma.unwrap_or(1e-8)),
        fmath::fabs(f.svd_tol.unwrap_or(1e-8)),
    )
}

/// `-ils` and the tri-state `-homotopyOnFirstTry` for the wasm runtime's
/// `rt_set_homotopy`: 0 unset, 1 on, 2 off.
pub fn homotopy_codes(f: &SimFlags) -> (u32, u32) {
    (
        f.init_lambda_steps.unwrap_or(3).max(0) as u32,
        match f.homotopy_on_first_try {
            None => 0,
            Some(true) => 1,
            Some(false) => 2,
        },
    )
}

/// C's `parseVariableStr`: split on commas outside `[...]`, so `x[1,2]` stays one name.
fn split_top_level(s: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut depth = 0i32;
    let mut cur = String::new();
    for c in s.chars() {
        match c {
            '[' => depth += 1,
            ']' => depth -= 1,
            ',' if depth == 0 => {
                out.push(core::mem::take(&mut cur));
                continue;
            }
            _ => {}
        }
        cur.push(c);
    }
    out.push(cur);
    out.retain(|v| !v.is_empty());
    out
}

/// C's `addOverrides`: [`split_top_level`], and no split in a value in double quotes.
fn split_overrides(s: &str) -> Vec<String> {
    let mut out = Vec::new();
    let (mut depth, mut quoted, mut escaped) = (0i32, false, false);
    let mut cur = String::new();
    for c in s.chars() {
        if quoted {
            if escaped {
                escaped = false;
            } else if c == '\\' {
                escaped = true;
            } else if c == '"' {
                quoted = false;
            }
        } else {
            match c {
                '"' => quoted = true,
                '[' => depth += 1,
                ']' => depth -= 1,
                ',' if depth == 0 => {
                    out.push(core::mem::take(&mut cur));
                    continue;
                }
                _ => {}
            }
        }
        cur.push(c);
    }
    out.push(cur);
    out.retain(|v| !v.is_empty());
    out
}

/// C's `unquoteOverrideValue`: a value in double quotes is a Modelica string literal.
fn unquote_override(v: &str) -> Result<String, String> {
    let Some(body) = v.strip_prefix('"') else {
        return Ok(v.to_string());
    };
    let mut out = String::new();
    let mut chars = body.chars();
    while let Some(c) = chars.next() {
        match c {
            '"' if chars.as_str().is_empty() => return Ok(out),
            '"' => break,
            '\\' => match chars.next() {
                Some('a') => out.push('\x07'),
                Some('b') => out.push('\x08'),
                Some('f') => out.push('\x0c'),
                Some('n') => out.push('\n'),
                Some('r') => out.push('\r'),
                Some('t') => out.push('\t'),
                Some('v') => out.push('\x0b'),
                Some(e) => out.push(e),
                None => break,
            },
            c => out.push(c),
        }
    }
    Err(format!("Invalid string value in override flag: {v}"))
}

fn bad(flag: &str, got: &str, accepted: &str) -> String {
    format!("unrecognized value `{got}` for -{flag} (accepted: {accepted})")
}

fn int(flag: &str, v: &str) -> Result<i32, String> {
    v.parse().map_err(|_| format!("-{flag} needs an integer"))
}

/// C's `setLogTimeWindow` (`simulation_runtime.c`), messages included.
fn lv_time_window(v: &str) -> Result<(f64, f64), String> {
    let bad = || format!("Simulation flag lv_time expects two real numbers, separated by a commas. Got: {v}");
    let (a, b) = v.split_once(',').ok_or_else(bad)?;
    let t0 = a.trim().parse::<f64>().map_err(|_| bad())?;
    let t1 = b.trim().parse::<f64>().map_err(|_| bad())?;
    if t0 > t1 {
        return Err(format!(
            "Simulation flag lv_time expects first number to be smaller then second number. Got: {v}"
        ));
    }
    Ok((t0, t1))
}

fn real(flag: &str, v: &str) -> Result<f64, String> {
    v.parse().map_err(|_| format!("-{flag} needs a number"))
}

/// One accepted value of a solver-selection flag: C's name, what it selects, and
/// whether to offer it.
type Value<T> = (&'static str, T, Offer);

/// Whether [`supported`] may offer a value. [`parse`] accepts every value C accepts
/// regardless, so this only decides what to advertise.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Offer {
    Always,
    WithKlu,
    WithKinsol,
    WithLis,
    WithIda,
    WithCvode,
    WithIpopt,
    /// `default`, an alias of a listed value, or one this runtime substitutes for.
    Never,
}

impl Offer {
    fn available(self, cap: Capabilities) -> bool {
        match self {
            Offer::Always => true,
            Offer::WithKlu => cap.klu,
            Offer::WithKinsol => cap.kinsol,
            Offer::WithLis => cap.lis,
            Offer::WithIda => cap.ida,
            Offer::WithCvode => cap.cvode,
            Offer::WithIpopt => cap.optimization,
            Offer::Never => false,
        }
    }
}

/// `-s`.
const SOLVERS: &[Value<Solver>] = &[
    ("auto", Solver::Auto, Offer::Always),
    ("dassl", Solver::Dassl, Offer::Always),
    ("dasslrt", Solver::Dassl, Offer::Never),
    ("euler", Solver::Euler, Offer::Always),
    ("rungekutta", Solver::GbodeShorthand, Offer::Never),
    ("heun", Solver::GbodeShorthand, Offer::Never),
    ("impeuler", Solver::GbodeShorthand, Offer::Never),
    ("trapezoid", Solver::GbodeShorthand, Offer::Never),
    ("imprungekutta", Solver::GbodeShorthand, Offer::Never),
    ("irksco", Solver::GbodeShorthand, Offer::Never),
    ("rungekuttassc", Solver::GbodeShorthand, Offer::Never),
    ("gbode", Solver::Gbode, Offer::Never),
    ("ida", Solver::Ida, Offer::WithIda),
    ("cvode", Solver::Cvode, Offer::WithCvode),
    ("optimization", Solver::Optimization, Offer::WithIpopt),
];

/// `-nls`. Without the archives `kinsol` runs the runtime's own sparse Newton.
const NLS_VALUES: &[Value<Nls>] = &[
    ("hybrid", Nls::Hybrid, Offer::Always),
    ("kinsol", Nls::Kinsol, Offer::WithKinsol),
    ("experimental-kinsol", Nls::KinsolB, Offer::WithKinsol),
    ("newton", Nls::Newton, Offer::Always),
    ("mixed", Nls::Mixed, Offer::Always),
    ("homotopy", Nls::Homotopy, Offer::Always),
];

/// `-nlsLS`. Only KLU and `rsparse` exist here; C's dense values fall to `rsparse`.
const NLS_LS_VALUES: &[Value<NlsLs>] = &[
    ("default", NlsLs::Default, Offer::Never),
    ("totalpivot", NlsLs::TotalPivot, Offer::Never),
    ("lapack", NlsLs::Lapack, Offer::Never),
    ("rsparse", NlsLs::Rsparse, Offer::Always),
    ("klu", NlsLs::Klu, Offer::WithKlu),
];

/// `-ls`. `lapack` is partial-pivot LU falling back to the total-pivot search,
/// which `totalpivot` goes straight to.
const LS_VALUES: &[Value<Ls>] = &[
    ("default", Ls::Default, Offer::Never),
    ("lapack", Ls::Lapack, Offer::Always),
    ("lis", Ls::Lis, Offer::WithLis),
    ("totalpivot", Ls::TotalPivot, Offer::Always),
    ("klu", Ls::Klu, Offer::WithKlu),
];

/// `-lss`
const LSS_VALUES: &[Value<Lss>] = &[
    ("default", Lss::Default, Offer::Never),
    ("lis", Lss::Lis, Offer::WithLis),
    ("rsparse", Lss::Rsparse, Offer::Always),
    ("klu", Lss::Klu, Offer::WithKlu),
];

const CVODE_LMM_VALUES: &[Value<CvodeLmm>] = &[
    ("CV_BDF", CvodeLmm::Bdf, Offer::Always),
    ("CV_ADAMS", CvodeLmm::Adams, Offer::Always),
];

const CVODE_ITER_VALUES: &[Value<CvodeIter>] = &[
    ("CV_ITER_NEWTON", CvodeIter::Newton, Offer::Always),
    ("CV_ITER_FIXED_POINT", CvodeIter::FixedPoint, Offer::Always),
];

/// C's `NEWTONSTRATEGY_NAME`.
const NEWTON_STRATEGIES: &[Value<NewtonStrategy>] = &[
    ("damped", NewtonStrategy::Damped, Offer::Always),
    ("damped2", NewtonStrategy::Damped2, Offer::Always),
    ("damped_ls", NewtonStrategy::DampedLs, Offer::Always),
    ("damped_bt", NewtonStrategy::DampedBt, Offer::Always),
    ("pure", NewtonStrategy::Pure, Offer::Always),
];

/// `-idaLS`. All five reach a SUNLinearSolver; the whole entry rides on `cap.ida`.
const IDA_LS_VALUES: &[Value<IdaLs>] = &[
    ("klu", IdaLs::Klu, Offer::Always),
    ("dense", IdaLs::Dense, Offer::Always),
    ("spgmr", IdaLs::Spgmr, Offer::Always),
    ("spbcg", IdaLs::Spbcg, Offer::Always),
    ("sptfqmr", IdaLs::Sptfqmr, Offer::Always),
];

/// Every value the parser accepts, offered or not.
fn names<T: Copy>(table: &[Value<T>]) -> Vec<&'static str> {
    table.iter().map(|&(n, ..)| n).collect()
}

/// Look a value up, naming every accepted one on a miss.
fn pick<T: Copy>(flag: &str, v: &str, table: &[Value<T>]) -> Result<T, String> {
    match table.iter().find(|(name, ..)| *name == v) {
        Some(&(_, val, _)) => Ok(val),
        None => Err(bad(flag, v, &names(table).join(", "))),
    }
}

/// The values this build may offer, in table order.
fn offered<T: Copy>(table: &[Value<T>], cap: Capabilities) -> Vec<&'static str> {
    table
        .iter()
        .filter(|&&(.., o)| o.available(cap))
        .map(|&(n, ..)| n)
        .collect()
}

/// Set once per run before the driver starts; read from anywhere, since the NLS/LS
/// entry points take no flag arguments.
mod store {
    use super::SimFlags;

    #[cfg(feature = "std")]
    mod imp {
        use super::SimFlags;
        use core::cell::RefCell;
        std::thread_local! {
            static FLAGS: RefCell<SimFlags> = RefCell::new(SimFlags::default());
        }
        pub fn set(f: SimFlags) {
            FLAGS.with(|c| *c.borrow_mut() = f);
        }
        pub fn get() -> SimFlags {
            FLAGS.with(|c| c.borrow().clone())
        }
        pub fn with<R>(g: impl FnOnce(&SimFlags) -> R) -> R {
            FLAGS.with(|c| g(&c.borrow()))
        }
        pub fn swap(f: &mut SimFlags) {
            FLAGS.with_borrow_mut(|c| core::mem::swap(c, f));
        }
    }

    #[cfg(not(feature = "std"))]
    mod imp {
        use super::SimFlags;
        use core::cell::UnsafeCell;
        // Single-threaded in-wasm runtime, so a plain cell is sound (as in
        // `driver::overrides_store`).
        struct Store(UnsafeCell<Option<SimFlags>>);
        unsafe impl Sync for Store {}
        static STORE: Store = Store(UnsafeCell::new(None));
        pub fn set(f: SimFlags) {
            unsafe { *STORE.0.get() = Some(f) };
        }
        pub fn get() -> SimFlags {
            unsafe { (*STORE.0.get()).clone().unwrap_or_default() }
        }
        pub fn with<R>(g: impl FnOnce(&SimFlags) -> R) -> R {
            match unsafe { &*STORE.0.get() } {
                Some(f) => g(f),
                None => g(&SimFlags::default()),
            }
        }
    }

    #[cfg(feature = "std")]
    pub use imp::swap;
    pub use imp::{get, set, with};
}

/// Exchange with the calling thread's flags.
#[cfg(feature = "std")]
pub fn swap_flags(f: &mut SimFlags) {
    store::swap(f);
}

pub fn set_flags(f: SimFlags) {
    crate::omclog::set_mask(f.log_mask);
    crate::omclog::set_xml(f.log_xml);
    if f.lv_time.is_some() {
        crate::omclog::deactivate();
    }
    store::set(f);
}

/// C's `solverInfo->solverNoEquidistantGrid = TRUE`.
pub fn set_no_equidistant_grid() {
    let mut f = store::get();
    f.no_equidistant_grid = true;
    store::set(f);
}

pub fn flags() -> SimFlags {
    store::get()
}

/// Read the flags in place. [`flags`] clones, and `-override=` carries one `String`
/// per parameter — hundreds on a re-simulation from the web simulator's initial
/// conditions — so a solver hot path must read through this.
pub fn with_flags<R>(f: impl FnOnce(&SimFlags) -> R) -> R {
    store::with(f)
}

/// Split the WASI `args_get` byte layout — NUL-terminated strings back to back —
/// into an argv vector. A trailing unterminated tail is taken as a final argument
/// so a caller that forgot the last NUL loses nothing.
pub fn argv_from_bytes(bytes: &[u8]) -> Vec<String> {
    let mut out = Vec::new();
    for part in bytes.split(|&b| b == 0) {
        if !part.is_empty() {
            out.push(String::from_utf8_lossy(part).into_owned());
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn argv(s: &[&str]) -> Vec<String> {
        core::iter::once("model".to_string())
            .chain(s.iter().map(|x| x.to_string()))
            .collect()
    }

    const NOTHING: Capabilities = Capabilities {
        klu: false,
        kinsol: false,
        lis: false,
        ida: false,
        cvode: false,
        alarm: false,
        variable_filter: false,
        optimization: false,
    };
    const EVERYTHING: Capabilities = Capabilities {
        klu: true,
        kinsol: true,
        lis: true,
        ida: true,
        cvode: true,
        alarm: true,
        variable_filter: true,
        optimization: true,
    };

    #[test]
    fn defaults_are_all_unset() {
        let f = parse(&argv(&[])).expect("empty argv parses");
        assert_eq!(f.solver, None);
        assert_eq!((f.nls, f.nls_ls, f.ls, f.lss), (None, None, None, None));
        assert!(f.log.is_empty() && f.overrides.is_empty() && !f.abort_slow);
        assert!(check(&f, NOTHING).is_ok());
    }

    #[test]
    fn newton_tuning_flags() {
        let f = parse(&argv(&[
            "-newton=damped_ls",
            "-newtonJacUpdates=0,2",
            "-newtonMaxSteps=7",
            "-deltaXSolver=1e-6",
            "-noScaling",
            "-stopAtSystem=12",
        ]))
        .expect("parses");
        assert_eq!(f.newton_strategy, Some(NewtonStrategy::DampedLs));
        assert_eq!(gb_kinsol_tuning(&f), (7, [0, 2, 1, 1]));
        assert_eq!(delta_x_solver(&f), 1e-6);
        assert_eq!(nls_option_codes(&f), (3, 1, 12));
        assert!(parse(&argv(&["-newtonJacUpdates=1,2,3,4,5"])).is_err());
        assert!(parse(&argv(&["-newtonJacUpdates=-1"])).is_err());
        assert!(parse(&argv(&["-newton=fast"])).is_err());
    }

    #[test]
    fn executable_flags_are_refused_elsewhere() {
        for arg in [
            "-cpu",
            "-steps",
            "-clock=CPU",
            "-rt=1",
            "-lv_system=3",
            "-nlsInfo",
            "-f=x.xml",
        ] {
            let e = parse(&argv(&[arg])).expect_err(arg);
            assert!(e.contains("not implemented by this runtime"), "{arg}: {e}");
        }
    }

    #[test]
    fn argv_survives_a_round_trip_through_the_wasi_layout() {
        let f = parse(&argv(&["-nls=newton", "-lv=LOG_STATS"])).expect("parses");
        let back = parse(&argv_from_bytes(&f.to_wasi_args())).expect("re-parses");
        assert_eq!(back, f);
    }

    #[test]
    fn unavailable_solvers_are_rejected_with_the_flag_named() {
        for (arg, needle) in [
            ("-lss=klu", "-lss=klu"),
            ("-ls=klu", "-ls=klu"),
            ("-nlsLS=klu", "-nlsLS=klu"),
            ("-ls=lis", "-ls=lis"),
            ("-lss=lis", "-lss=lis"),
            ("-nls=kinsol", "-nls=kinsol"),
            ("-nls=experimental-kinsol", "-nls=experimental-kinsol"),
            ("-s=ida", "dassl"),
            ("-s=cvode", "dassl"),
            ("-s=gbode", "--simCodeTarget=C instead"),
            ("-s=rungekutta", "--simCodeTarget=C instead"),
            ("-s=irksco", "--simCodeTarget=C instead"),
        ] {
            let f = parse(&argv(&[arg])).expect("parses");
            let e = check(&f, NOTHING).expect_err("must reject");
            assert!(e.contains(needle), "{arg}: {e}");
        }
        // With the capability present the same request is fine, and the rejection
        // of another solver then offers it.
        let f = parse(&argv(&["-lss=klu"])).expect("parses");
        assert!(check(&f, Capabilities { klu: true, ..NOTHING }).is_ok());
        let f = parse(&argv(&["-s=ida"])).expect("parses");
        let e = check(&f, Capabilities { cvode: true, ..NOTHING }).expect_err("must reject");
        assert!(e.contains("`cvode`"), "{e}");
    }

    /// An FMU is linked one solver library at a time, so having one must not imply
    /// another.
    #[test]
    fn each_solver_library_is_gated_on_its_own() {
        for (arg, cap) in [
            ("-lss=klu", Capabilities { klu: true, ..NOTHING }),
            ("-lss=lis", Capabilities { lis: true, ..NOTHING }),
            (
                "-nls=kinsol",
                Capabilities {
                    kinsol: true,
                    ..NOTHING
                },
            ),
        ] {
            let f = parse(&argv(&[arg])).expect("parses");
            assert!(check(&f, cap).is_ok(), "{arg} with its own library");
            // Every other library alone is not enough.
            for other in [
                Capabilities { klu: true, ..NOTHING },
                Capabilities { lis: true, ..NOTHING },
                Capabilities {
                    kinsol: true,
                    ..NOTHING
                },
            ] {
                if check(&f, other).is_ok() {
                    assert_eq!(
                        (other.klu, other.lis, other.kinsol),
                        (cap.klu, cap.lis, cap.kinsol),
                        "{arg} accepted by the wrong library"
                    );
                }
            }
        }
    }

    /// The solvers this runtime carries itself, as opposed to the ones a linked
    /// library provides. `kinsol` is not among them: `NLS_VALUES` offers it only
    /// `WithKinsol`.
    #[test]
    fn selectable_solvers_need_no_capability() {
        for arg in [
            "-nls=hybrid",
            "-nls=newton",
            "-nls=mixed",
            "-nls=homotopy",
            "-lss=rsparse",
            "-s=euler",
            "-s=dassl",
        ] {
            let f = parse(&argv(&[arg])).expect("parses");
            assert!(check(&f, NOTHING).is_ok(), "{arg}");
        }
    }

    // `supported` feeds the web UI's solver menus, so an offered value must survive
    // both the parser and the capability check of the build that offered it.
    #[test]
    fn everything_supported_parses_and_checks() {
        for cap in [NOTHING, EVERYTHING] {
            for (flag, values) in supported(cap) {
                for v in values {
                    let f = parse(&argv(&[&format!("-{flag}={v}")])).expect(&format!("-{flag}={v}"));
                    assert!(check(&f, cap).is_ok(), "-{flag}={v}");
                }
            }
        }
        // KLU and KINSOL come from the archives, so neither shows up above.
        for v in ["klu", "kinsol"] {
            assert!(!supported(NOTHING).iter().any(|(_, vals)| vals.contains(&v)));
        }
    }

    /// The other direction: a value [`check`] rejects must not be offered.
    #[test]
    fn rejected_values_are_never_offered() {
        let all = [
            ("s", names(SOLVERS)),
            ("nls", names(NLS_VALUES)),
            ("nlsLS", names(NLS_LS_VALUES)),
            ("ls", names(LS_VALUES)),
            ("lss", names(LSS_VALUES)),
            ("idaLS", names(IDA_LS_VALUES)),
            ("cvodeLinearMultistepMethod", names(CVODE_LMM_VALUES)),
            ("cvodeNonlinearSolverIteration", names(CVODE_ITER_VALUES)),
        ];
        for cap in [NOTHING, Capabilities { klu: true, ..NOTHING }, EVERYTHING] {
            let menu = supported(cap);
            for (flag, values) in &all {
                for v in values {
                    let f = parse(&argv(&[&format!("-{flag}={v}")])).expect("parses");
                    if check(&f, cap).is_ok() {
                        continue;
                    }
                    let offered = menu.iter().any(|(n, vals)| n == flag && vals.contains(v));
                    assert!(!offered, "-{flag}={v} is offered but rejected");
                }
            }
        }
    }

    // The wire codes the wasm-jit runtime decodes: unset is 0, and the values are
    // fixed. Renumbering here without renumbering `solvers.rs` picks a wrong solver.
    #[test]
    fn solver_codes_are_stable() {
        assert_eq!(parse(&argv(&[])).expect("parses").solver_codes(), (0, 0, 0, 0));
        let f = parse(&argv(&["-nls=kinsol", "-nlsLS=totalpivot", "-ls=klu", "-lss=rsparse"])).expect("parses");
        assert_eq!(f.solver_codes(), (2, 2, 4, 3));
        let f = parse(&argv(&["-ls=lis", "-lss=lis"])).expect("parses");
        assert_eq!(f.solver_codes(), (0, 0, 6, 5));
    }

    #[test]
    fn inline_and_separate_values_agree() {
        let a = parse(&argv(&["-nls=kinsol", "-lss=klu"])).expect("inline");
        let b = parse(&argv(&["-nls", "kinsol", "-lss", "klu"])).expect("separate");
        // `argv` differs by construction; the parsed selectors must not.
        assert_eq!((a.nls, a.lss), (b.nls, b.lss));
        assert_eq!(a.nls, Some(Nls::Kinsol));
        assert_eq!(a.lss, Some(Lss::Klu));
    }

    #[test]
    fn program_name_is_not_a_flag() {
        // argv[0] is skipped even when it looks like one.
        let f = parse(&["-nls=kinsol", "-lss=klu"]).expect("parses");
        assert_eq!(f.nls, None);
        assert_eq!(f.lss, Some(Lss::Klu));
    }

    #[test]
    fn bad_value_is_an_error_listing_the_accepted_ones() {
        let e = parse(&argv(&["-nls=nope"])).expect_err("must reject");
        assert!(e.contains("nope") && e.contains("kinsol"), "{e}");
    }

    #[test]
    fn unimplemented_and_invalid_flags_are_rejected() {
        let e = parse(&argv(&["-noSuchFlag"])).expect_err("must reject");
        assert!(e.contains("invalid command line option"), "{e}");
        let f = parse(&argv(&["-emit_protected", "-lv=LOG_STATS"])).expect("parses");
        assert!(f.emit_protected && f.has_log("LOG_STATS"));
    }

    // The value of a rejected option must not be read as a flag of its own.
    #[test]
    fn the_no_equidistant_grid_family_parses() {
        let f = parse(&argv(&["-noEquidistantTimeGrid", "-noEquidistantOutputFrequency=5"])).expect("parses");
        assert!(f.no_equidistant_grid && f.no_equidistant_freq == Some(5));
        let f = parse(&argv(&["-noEquidistantTimeGrid", "-noEquidistantOutputTime=0.5"])).expect("parses");
        assert_eq!(f.no_equidistant_time, Some(0.5));
    }

    // OMEdit passes `-inputPath=<working directory>` on every run.
    #[test]
    fn input_path_prefixes_the_input_files() {
        let f = parse(&argv(&["-csvInput=u.csv", "-inputPath=/work/M"])).expect("parses");
        assert_eq!(f.input_path.as_deref(), Some("/work/M"));
        assert_eq!(f.csv_input.as_deref(), Some("/work/M/u.csv"));
        // `-iif` names a file that does not resolve on its own, so it is joined too.
        let f = parse(&argv(&["-inputPath=/work/M", "-iif=M_res.mat"])).expect("parses");
        assert_eq!(f.init_file.as_deref(), Some("/work/M/M_res.mat"));
        // Without the flag the names stand as given.
        let f = parse(&argv(&["-csvInput=u.csv", "-iif=M_res.mat"])).expect("parses");
        assert_eq!(f.csv_input.as_deref(), Some("u.csv"));
        assert_eq!(f.init_file.as_deref(), Some("M_res.mat"));
    }

    #[cfg(feature = "std")]
    #[test]
    fn input_path_leaves_an_iif_that_already_resolves() {
        let dir = std::env::temp_dir().join("om_simflags_input_path");
        std::fs::create_dir_all(&dir).expect("temp dir");
        let init = dir.join("seed_res.mat");
        std::fs::write(&init, b"").expect("write");
        let init = init.to_str().expect("utf-8").to_string();
        let f = parse(&argv(&["-inputPath=/work/M", &format!("-iif={init}")])).expect("parses");
        assert_eq!(f.init_file.as_deref(), Some(init.as_str()));
    }

    #[test]
    fn a_rejected_options_value_is_not_read_as_a_flag() {
        let e = parse(&argv(&["-idaScaling", "-lv=LOG_STATS"])).expect_err("must reject");
        assert!(e.contains("idaScaling"), "{e}");
    }

    #[test]
    fn the_optimizer_flags_parse() {
        let f = parse(&argv(&[
            "-optimizerNP=1",
            "-ipopt_init=const",
            "-ipopt_max_iter=1e3",
            "-stateFile",
            "s.csv",
            "-ipopt_jac=NUM",
        ]))
        .expect("parses");
        assert_eq!(f.optimizer_np, Some(1));
        assert_eq!(f.ipopt_init.as_deref(), Some("const"));
        assert_eq!(f.ipopt_max_iter.as_deref(), Some("1e3"));
        assert_eq!(f.state_file.as_deref(), Some("s.csv"));
    }

    #[test]
    fn log_all_implies_every_stream() {
        let f = parse(&argv(&["-lv=LOG_ALL"])).expect("parses");
        assert!(f.has_log("LOG_NLS_V"));
    }

    #[test]
    fn overrides_keep_order_and_skip_junk() {
        let f = parse(&argv(&["-override=a=1,bad,b[1,2]=2.5,c=false"])).expect("parses");
        assert_eq!(
            f.overrides,
            [
                ("a".to_string(), "1".to_string()),
                ("b[1,2]".to_string(), "2.5".to_string()),
                ("c".to_string(), "false".to_string())
            ]
        );
    }

    #[test]
    fn override_values_in_quotes_are_string_literals() {
        let f = parse(&argv(&[r#"-override=s="a,b! \"c\" \\ d\n",t=1"#])).expect("parses");
        assert_eq!(
            f.overrides,
            [
                ("s".to_string(), "a,b! \"c\" \\ d\n".to_string()),
                ("t".to_string(), "1".to_string())
            ]
        );
        assert!(parse(&argv(&[r#"-override=s="a"#])).is_err());
        assert!(parse(&argv(&[r#"-override=s="a"b"#])).is_err());
    }

    #[test]
    fn repeated_gb_flag_keeps_the_last_value() {
        let f = parse(&argv(&["-gbm=rungekuttaSsc", "-gbm", "radauIIA3"])).expect("parses");
        assert_eq!(f.gb_flag("gbm").as_deref(), Some("radauIIA3"));
    }

    #[test]
    fn missing_value_is_an_error() {
        assert!(parse(&argv(&["-nls"])).is_err());
    }

    // What OMEdit always sends (`SimulationDialog::createSimulationOptions`), which
    // has to parse as a whole.
    #[test]
    fn the_omedit_command_line_parses() {
        let f = parse(&argv(&[
            "-startTime=0",
            "-stopTime=1.5",
            "-stepSize=0.002",
            "-tolerance=1e-06",
            "-s=dassl",
            "-outputFormat=mat",
            "-variableFilter=.*",
            "-r=/tmp/M_res.mat",
            "-inputPath=/tmp",
            "-jacobian=coloredNumerical",
            "-w",
        ]))
        .expect("parses");
        assert_eq!((f.start_time, f.stop_time), (Some(0.0), Some(1.5)));
        assert_eq!((f.step_size, f.tolerance), (Some(0.002), Some(1e-6)));
        assert_eq!(f.output_format.as_deref(), Some("mat"));
        assert_eq!(f.result_file.as_deref(), Some("/tmp/M_res.mat"));
        assert_eq!(f.input_path.as_deref(), Some("/tmp"));
        assert!(f.show_all_warnings && f.log_mask & crate::omclog::SHOW_ALL_WARNINGS != 0);
    }

    #[test]
    fn only_the_writable_output_formats_are_accepted() {
        assert_eq!(
            parse(&argv(&["-outputFormat=empty"]))
                .expect("parses")
                .output_format
                .as_deref(),
            Some("empty")
        );
        assert_eq!(
            parse(&argv(&["-outputFormat=csv"]))
                .expect("csv writer")
                .output_format
                .as_deref(),
            Some("csv")
        );
        assert_eq!(
            parse(&argv(&["-outputFormat=plt"]))
                .expect("plt writer")
                .output_format
                .as_deref(),
            Some("plt")
        );
        assert_eq!(
            parse(&argv(&["-outputFormat=arrow"]))
                .expect("arrow writer")
                .output_format
                .as_deref(),
            Some("arrow")
        );
        assert!(
            parse(&argv(&["-outputFormat=ia"]))
                .expect_err("no ia writer")
                .contains("mat")
        );
        assert!(
            parse(&argv(&["-outputFormat=nope"]))
                .expect_err("unknown")
                .contains("Unknown")
        );
        // `-noemit` is C's `sim_noemit`, which it treats exactly as `empty`.
        assert!(parse(&argv(&["-noemit"])).expect("parses").noemit);
    }

    #[test]
    fn the_single_flag_selects_single_precision_output() {
        assert!(!parse(&argv(&[])).expect("parses").single_precision);
        assert!(parse(&argv(&["-single"])).expect("parses").single_precision);
    }

    #[test]
    fn the_solver_tunables_carry_their_values() {
        let f = parse(&argv(&[
            "-mei=7",
            "-mbi=3",
            "-newtonFTol=1e-10",
            "-newtonXTol=1e-9",
            "-newtonMaxStepFactor=1e6",
            "-iit=0.5",
            "-outputPath=/tmp/out",
        ]))
        .expect("parses");
        assert_eq!((f.max_event_iter, f.max_bisection_iter), (Some(7), Some(3)));
        assert_eq!(newton_tuning(&f), (1e-10, 1e-9, 1e6));
        assert_eq!(f.init_time, Some(0.5));
        assert_eq!(f.output_path.as_deref(), Some("/tmp/out"));
        // `-steadyStateTol` alone tunes nothing: `-steadyState` is what arms it.
        assert_eq!(
            steady_state_tol(&parse(&argv(&["-steadyStateTol=1e-5"])).expect("parses")),
            None
        );
        let f = parse(&argv(&["-steadyState", "-steadyStateTol=1e-5"])).expect("parses");
        assert_eq!(steady_state_tol(&f), Some(1e-5));
        assert_eq!(
            steady_state_tol(&parse(&argv(&["-steadyState"])).expect("parses")),
            Some(1e-3)
        );
        // Absent, every tunable is C's default.
        assert_eq!(newton_tuning(&parse(&argv(&[])).expect("parses")), (1e-12, 1e-12, 1e12));
    }

    // C warns about these rather than refusing them, so they must parse.
    #[test]
    fn deprecated_and_unavailable_flags_only_warn() {
        let f = parse(&argv(&["-daeMode", "-logFormat=text"])).expect("parses");
        assert!(f.dae_mode);
        let msgs = notices(&f);
        assert_eq!(msgs.len(), 1);
        assert!(msgs.iter().all(|(ty, _)| *ty == crate::omclog::WARNING));
        assert!(parse(&argv(&["-logFormat=xml"])).expect("parses").log_xml);
        assert!(parse(&argv(&["-logFormat=xmltcp"])).is_err());
    }

    // C's `-alarm=0` disables the alarm rather than setting a zero-second one.
    #[test]
    fn alarm_zero_disables() {
        assert_eq!(parse(&argv(&["-alarm=30"])).expect("parses").alarm, Some(30));
        assert_eq!(parse(&argv(&["-alarm=0"])).expect("parses").alarm, None);
        assert!(parse(&argv(&["-alarm=soon"])).is_err());
    }

    #[test]
    fn wasi_args_layout_round_trips() {
        let bytes = b"model\0-nls=kinsol\0-lv=LOG_STATS\0";
        let a = argv_from_bytes(bytes);
        assert_eq!(a, ["model", "-nls=kinsol", "-lv=LOG_STATS"]);
        assert_eq!(parse(&a).expect("parses").nls, Some(Nls::Kinsol));
        // A missing final NUL must not drop the last argument.
        assert_eq!(argv_from_bytes(b"model\0-nls=newton"), ["model", "-nls=newton"]);
    }
}
