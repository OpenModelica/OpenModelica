//! The entry points the generated `main` calls: `_main_initRuntimeAndSimulation`
//! and `_main_SimulationRuntime`.
//!
//! Together they are C's `initRuntimeAndSimulation` + `startNonInteractiveSimulation`:
//! parse the command line, read the init XML, allocate `DATA`, run the shared
//! driver and write the result file.

use core::ffi::{c_char, c_int};

use openmodelica_mat_writer::Precision;
use openmodelica_sim_meta::{SimMeta, driver, omclog, simflags};

use crate::abi::*;
use crate::data::RtData;
use crate::engine::CEngine;
use crate::model_data::{self, InitXml};

/// `simulationInfo->OPENMODELICAHOME`, for the profiling report's stylesheet.
static HOME: std::sync::OnceLock<String> = std::sync::OnceLock::new();

/// What `_main_initRuntimeAndSimulation` prepares and `_main_SimulationRuntime`
/// consumes.
struct Run {
    rt: RtData,
    xml: InitXml,
    prefix: String,
}

/// A simulation executable runs one model on one thread, so the handover is a
/// file-scope value, as it is in the C runtime.
static RUN: RunCell = RunCell(core::cell::UnsafeCell::new(None));
struct RunCell(core::cell::UnsafeCell<Option<Box<Run>>>);
unsafe impl Sync for RunCell {}
impl RunCell {
    fn set(&self, r: Box<Run>) {
        unsafe { *self.0.get() = Some(r) };
    }
    fn take(&self) -> Option<Box<Run>> {
        unsafe { (*self.0.get()).take() }
    }
}

/// `-lv` lines and the model's own `print` share this stream, in call order.
fn log_sink(_stream: omclog::Stream, _ty: omclog::LogType, s: &str) {
    if crate::port::xmltcp() {
        crate::port::log(s);
    } else {
        print_line(s);
    }
}

/// Through C's `stdout` buffer: the generated code, libOpenModelicaRuntimeC and
/// any external function `printf` into it, and a line written through Rust's own
/// handle would overtake everything they have buffered.
fn print_line(s: &str) {
    unsafe extern "C" {
        /// src/shim.c: no libc names that object the same way.
        fn omr_stdout() -> *mut libc::FILE;
    }
    unsafe { libc::fwrite(s.as_ptr().cast(), 1, s.len(), omr_stdout()) };
}

/// A `LOG_SUCCESS` line, past any capture `omclog` has open.
fn success(msg: &str) {
    if !omclog::active(omclog::SUCCESS) {
        return;
    }
    if omclog::is_xml() {
        let element = omclog::xml_element(omclog::INFO, omclog::SUCCESS, false, msg, &[]);
        log_sink(omclog::SUCCESS, omclog::INFO, &element);
    } else {
        print_line(&format!("LOG_SUCCESS       | info    | {msg}\n"));
    }
}

/// C's line at the end of `initializeModel`, naming the homotopy steps it took.
fn init_done() {
    let steps = driver::init_homotopy_steps();
    if steps == 0 {
        success("The initialization finished successfully without homotopy method.");
    } else {
        let local = if driver::init_homotopy_local() { "local " } else { "" };
        success(&format!(
            "The initialization finished successfully with {steps} {local}homotopy steps."
        ));
    }
}

/// C prints this before the external objects are destroyed, so their own output
/// follows it.
fn teardown() {
    success("The simulation finished successfully.");
}

/// The `threadData` of the generated `main`, which holds the class table.
static MAIN_THREAD_DATA: core::sync::atomic::AtomicUsize = core::sync::atomic::AtomicUsize::new(0);

/// C's `OpenModelica_uriToFilename` for a `modelica://` URI, e.g. of `-sx`,
/// against the class table the generated `main` installs.
fn uri_to_filename(uri: &str) -> String {
    unsafe extern "C" {
        /// src/shim.c: null where C asserts.
        fn omr_uri_to_filename(thread_data: *mut threadData_t, uri: *mut core::ffi::c_void) -> *mut core::ffi::c_void;
    }
    if uri.len() >= 11 && uri[..11].eq_ignore_ascii_case("modelica://") {
        let mut td = crate::support::omr_thread_data();
        if td.is_null() {
            // omr_thread_data has no fallback on the main thread outside unix.
            td = MAIN_THREAD_DATA.load(core::sync::atomic::Ordering::Relaxed) as *mut threadData_t;
        }
        if !td.is_null() {
            let path = unsafe { omr_uri_to_filename(td, model_data::mk_scon_persist(uri)) };
            if !path.is_null() {
                return model_data::string_value(path);
            }
        }
        return uri.to_string();
    }
    match uri.strip_prefix("file://") {
        Some(path) => path.to_string(),
        None => uri.to_string(),
    }
}

fn argv_strings(argc: c_int, argv: *mut *mut c_char) -> Vec<String> {
    (0..argc.max(0) as usize)
        .map(|i| unsafe {
            let p = *argv.add(i);
            if p.is_null() {
                String::new()
            } else {
                core::ffi::CStr::from_ptr(p).to_string_lossy().into_owned()
            }
        })
        .collect()
}

/// The `enum _FLAG` entries the generated code and this runtime read out of
/// `omc_flag`/`omc_flagValue`, with the names `options.c` matches them by.
const C_FLAGS: &[(usize, &str)] = &[
    (FLAG_EMIT_PROTECTED, "emit_protected"),
    (FLAG_F, "f"),
    (FLAG_IDAS, "idaSensitivity"),
    (FLAG_IGNORE_HIDERESULT, "ignoreHideResult"),
    (FLAG_IIF, "iif"),
    (FLAG_INPUT_CSV, "csvInput"),
    (FLAG_INPUT_PATH, "inputPath"),
    (FLAG_LV, "lv"),
    (FLAG_MOO_OPTIMIZATION, "moo"),
    (FLAG_NOEMIT, "noemit"),
    (FLAG_OUTPUT_FORMAT, "outputFormat"),
    (FLAG_OUTPUT_PATH, "outputPath"),
    (FLAG_OVERRIDE, "override"),
    (FLAG_OVERRIDE_FILE, "overrideFile"),
    (FLAG_R, "r"),
    (FLAG_S, "s"),
    (FLAG_VARIABLE_FILTER, "variableFilter"),
];

/// C's `checkCommandLineArguments`, for the entries the generated code reads.
fn fill_omc_flags(argv: &[String]) {
    for (ix, name) in C_FLAGS {
        let mut seen = None;
        let mut i = 1;
        while i < argv.len() {
            let a = &argv[i];
            let body = a.strip_prefix("-").unwrap_or(a);
            if body == *name {
                seen = Some(argv.get(i + 1).cloned().unwrap_or_default());
            } else if let Some(v) = body.strip_prefix(&format!("{name}=")) {
                seen = Some(v.to_string());
            }
            i += 1;
        }
        if let Some(value) = seen {
            unsafe {
                crate::support::omc_flag[*ix] = 1;
                crate::support::omc_flagValue[*ix] = model_data::strdup(&value);
            }
        }
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn _main_initRuntimeAndSimulation(
    argc: c_int,
    argv: *mut *mut c_char,
    data: *mut DATA,
    thread_data: *mut threadData_t,
) -> c_int {
    let args = argv_strings(argc, argv);
    crate::support::install_message_hooks();
    driver::set_log_sink(log_sink);
    driver::set_result_file_reader(crate::iif::read_result_values);
    driver::set_log_sink_is_stdout(true);
    driver::set_init_done_hook(init_done);
    driver::set_teardown_hook(teardown);
    driver::set_stats_hook(openmodelica_sim_meta::stats::log_stats);
    MAIN_THREAD_DATA.store(thread_data as usize, core::sync::atomic::Ordering::Relaxed);
    driver::set_uri_resolver(uri_to_filename);
    if let Some(code) = crate::help::serve(&args) {
        std::process::exit(code);
    }
    fill_omc_flags(&args);

    simflags::serve_executable();
    let flags = match simflags::parse(&args) {
        Ok(f) => f,
        Err(e) => {
            omclog::error(omclog::STDOUT, false, &e);
            return 1;
        }
    };
    if let Some(port) = flags.port
        && !crate::port::connect(port, flags.log_xmltcp)
        && flags.log_xmltcp
    {
        omclog::error(
            omclog::STDOUT,
            false,
            "xmltcp log format requires a TCP-port to be passed (and successfully open)",
        );
        return 1;
    }
    // `-abortSlowSimulation`: without this a chattering model runs to the stop time.
    driver::set_abort_slow(flags.abort_slow);
    // `-nls`, `-ls`, `-newton*`, `-hom*`, ... for the shared solvers.
    openmodelica_solvers::solverflags::apply_flags(&flags);
    simflags::set_flags(flags);
    crate::support::publish_log_streams();
    simflags::with_flags(simflags::print_notices);

    let md: &mut MODEL_DATA = unsafe { &mut *(*data).modelData };
    let si: &mut SIMULATION_INFO = unsafe { &mut *(*data).simulationInfo };
    let prefix = cstr(md.modelFilePrefix);

    if simflags::with_flags(|f| f.list_variables) {
        match model_data::read_init_file(md) {
            Ok(file) => {
                let json = simflags::with_flags(|f| file.list_variables(|n| f.override_value(n)));
                print!("{json}");
                let _ = std::io::Write::flush(&mut std::io::stdout());
                std::process::exit(0);
            }
            Err(e) => {
                omclog::error(omclog::STDOUT, false, &e);
                return 1;
            }
        }
    }
    let mut xml = match model_data::load_init(md) {
        Ok(x) => x,
        Err(e) => {
            omclog::error(omclog::STDOUT, false, &e);
            return 1;
        }
    };
    // Before any of the reads below look at a `start`.
    if let Err(e) = simflags::with_flags(|f| model_data::do_override(&mut xml, f)) {
        omclog::error(omclog::STDOUT, false, &e);
        return 1;
    }

    model_data::read_sizes(&xml, md);
    model_data::read_experiment(&xml, si);
    si.OPENMODELICAHOME = model_data::strdup(xml.md("OPENMODELICAHOME"));
    let _ = HOME.set(xml.md("OPENMODELICAHOME").to_string());
    openmodelica_sim_meta::profiling::set_home(|| HOME.get().cloned().filter(|h| !h.is_empty()));
    // `--parmodauto`'s default thread count: the physical cores the process can use.
    openmodelica_sim_meta::parmod::set_default_threads(std::thread::available_parallelism().map_or(0, |n| {
        match crate::parmod::physical_cores() {
            0 => n.get(),
            cores => n.get().min(cores),
        }
    }));
    model_data::read_variables(&xml, md);
    // C's `initializeOutputFilter`: `-variableFilter` else the model's own.
    let filter = flag_value(FLAG_VARIABLE_FILTER).unwrap_or_else(|| cstr(si.variableFilter));
    let output_format = flag_value(FLAG_OUTPUT_FORMAT).unwrap_or_else(|| cstr(si.outputFormat));
    model_data::initialize_output_filter(md, &filter, output_format == "mat");

    crate::nls::install_hooks(data, thread_data, &prefix);
    // The per-system clocks cost two clock reads per solve, so they are only armed
    // where `LOG_STATS_V` will print them (C's `measure_time_flag` equivalent).
    // `-nlsInfo` reports the same per-system totals.
    openmodelica_solvers::sysstat::enable(omclog::active(omclog::STATS_V) || simflags::with_flags(|f| f.nls_info));
    crate::nls::warn_once_unsupported_nls();
    // C's `modelInfoInit` under `+profiling`: the generated code indexes its block
    // clocks past `nProfileBlocks`, which only the equation table knows.
    crate::equation_info::init_profiling(md);
    let Some(rt) = crate::data::initialize(data, thread_data) else {
        return 1;
    };
    si.minStepSize = 4.0 * f64::EPSILON * si.startTime.abs().max(si.stopTime.abs());
    if crate::port::is_open() && output_format != "ia" {
        crate::port::watch(data);
        crate::port::status("Starting", 0.0, si.startTime, 0.0);
    }
    RUN.set(Box::new(Run { rt, xml, prefix }));
    0
}

/// The value `-<name>` was given, if it was.
fn flag_value(ix: usize) -> Option<String> {
    unsafe { (crate::support::omc_flag[ix] != 0).then(|| cstr(crate::support::omc_flagValue[ix])) }
}

fn cstr(p: *const c_char) -> String {
    if p.is_null() {
        String::new()
    } else {
        unsafe { core::ffi::CStr::from_ptr(p) }.to_string_lossy().into_owned()
    }
}

/// C's `_main_SimulationRuntime`: `startNonInteractiveSimulation`, and a model
/// error nothing took ends the run here.
#[unsafe(no_mangle)]
pub extern "C" fn _main_SimulationRuntime(
    argc: c_int,
    argv: *mut *mut c_char,
    data: *mut DATA,
    thread_data: *mut threadData_t,
) -> c_int {
    let mut ret = -1;
    let ok = crate::support::checked(thread_data, || {
        ret = start_non_interactive_simulation(argc, argv, data, thread_data);
    });
    crate::port::close();
    if !ok {
        unsafe { (*(*data).simulationInfo).simulationSuccess = 1 };
        return -1;
    }
    ret
}

/// What `startNonInteractiveSimulation` sets up for the driver. Boxed: the
/// nonlinear solver keeps pointers to `meta` and the engine's data.
struct Prepared {
    engine: CEngine,
    meta: SimMeta,
    path: String,
}

fn start_non_interactive_simulation(
    _argc: c_int,
    _argv: *mut *mut c_char,
    data: *mut DATA,
    _thread_data: *mut threadData_t,
) -> c_int {
    let mut p = match prepare(data) {
        Ok(p) => p,
        Err(rc) => return rc,
    };
    let method = p.meta.method.clone();
    let drove = driver::drive(&mut p.engine, &p.meta, 0, &method, false, false);
    complete(&p, drove, data)
}

fn prepare(data: *mut DATA) -> Result<Box<Prepared>, c_int> {
    let run = match RUN.take() {
        Some(r) => r,
        None => {
            omclog::error(omclog::STDOUT, false, "the simulation runtime was not initialized");
            return Err(-1);
        }
    };
    let Run { rt, xml, prefix } = *run;
    let layout = rt.layout;
    let mut meta = crate::meta::build(data, rt.thread_data, &xml, &layout, &prefix);
    simflags::with_flags(|f| meta.apply_flags(f));
    let si = unsafe { &mut *(*data).simulationInfo };
    (si.startTime, si.stopTime) = (meta.start_time, meta.stop_time);
    if let Some(clock) = simflags::with_flags(|f| f.clock.clone()) {
        select_clock(&clock);
    }

    let mut p = Box::new(Prepared {
        engine: CEngine::new(rt),
        meta,
        path: String::new(),
    });
    // What `-saveInitialGuess_system` writes out from inside a solve.
    crate::nls::set_state_source(&raw const p.meta, &raw const p.engine.rt);
    // The attribute mirrors start from what the XML gave; the generated
    // `updateBoundVariableAttributes` refreshes them during initialization.
    p.engine.sync_attributes();
    p.engine.seed_string_vars();
    if !crate::iif::resolve(&p.meta, &result_path(&p.meta, data)) {
        unsafe { (*(*data).simulationInfo).simulationSuccess = 1 };
        return Err(-1);
    }

    p.path = result_path(&p.meta, data);
    let format = openmodelica_sim_meta::result::format_of(&p.path, &p.meta.output_format);
    if format != "ia" && !openmodelica_sim_meta::result::known(format) {
        omclog::error!(omclog::STDOUT, false, "Unknown output format: {format}");
        unsafe { (*(*data).simulationInfo).simulationSuccess = 1 };
        return Err(-1);
    }
    let precision = simflags::with_flags(|f| {
        if f.single_precision {
            Precision::Single
        } else {
            Precision::Double
        }
    });
    openmodelica_sim_meta::result::file::arm(p.meta.output_keep(None), precision, p.path.clone());
    Ok(p)
}

/// The rest of `startNonInteractiveSimulation`, once the driver is done.
fn complete(p: &Prepared, drove: driver::Result<(driver::RunResult, &'static str)>, data: *mut DATA) -> c_int {
    let meta = &p.meta;
    let path = p.path.clone();
    driver::rt_sync::finish();
    if crate::port::is_open() && meta.output_format != "ia" {
        let (completion, time) = crate::port::position();
        match &drove {
            Ok(_) => crate::port::status("Finished", 1.0, time, 0.0),
            Err(_) => crate::port::status("Simulation aborted", completion, time, 0.0),
        }
    }
    let (result, _label) = match drove {
        Ok(v) => v,
        Err(e) => {
            openmodelica_sim_meta::result::file::finish();
            free_systems();
            // The driver already reported these; a second line here is one C never
            // prints.
            if !matches!(
                e,
                driver::ASSERT_ERR
                    | driver::INIT_FAILED_ERR
                    | driver::SOLVER_FAILED_ERR
                    | driver::CHATTER_ABORT_ERR
                    | driver::RECON_ABORTED_ERR
                    | driver::DAE_MODE_NEEDS_IDA
            ) {
                omclog::error(omclog::STDOUT, false, e);
            }
            // C's statistics step runs whatever `performSimulation` returned.
            if let Some(stats) = driver::take_failed_stats() {
                openmodelica_sim_meta::stats::log_stats(&stats);
            }
            unsafe { (*(*data).simulationInfo).simulationSuccess = 1 };
            // C's `_main_SimulationRuntime` returns -1 for a model error that
            // nothing absorbed.
            return -1;
        }
    };

    if let Some(file) = &result.lin {
        let path = simflags::with_flags(|f| match &f.output_path {
            Some(dir) => format!("{dir}/{}", file.name),
            None => file.name.clone(),
        });
        if let Err(e) = std::fs::write(&path, &file.content) {
            omclog::error!(omclog::STDOUT, false, "Cannot open File {path}: {e}");
            return -1;
        }
        if let Some(lin) = &meta.lin {
            // C names `-outputPath`'s path as given, and otherwise prefixes the
            // working directory.
            let shown = match simflags::with_flags(|f| f.output_path.is_some()) {
                true => path.clone(),
                false => match std::env::current_dir() {
                    Ok(cwd) => format!("{}/{path}", cwd.display()),
                    Err(_) => path.clone(),
                },
            };
            let (msgs, is_error) = openmodelica_sim_meta::linearize::write_notice(lin, file, &shown);
            for msg in &msgs {
                if is_error {
                    omclog::error(omclog::STDOUT, false, msg)
                } else {
                    omclog::info(omclog::STDOUT, false, msg)
                }
            }
        }
    }
    if !openmodelica_sim_meta::result::file::finish() {
        omclog::error!(omclog::STDOUT, false, "cannot write {path}");
        return -1;
    }
    // C's `printModelInfo`, after the result file is closed: its size is reported.
    let size = std::fs::metadata(&path).map(|m| m.len() as i64).unwrap_or(-1);
    openmodelica_sim_meta::profiling::finish(&meta, &path, size);
    unsafe { (*(*data).simulationInfo).simulationSuccess = 0 };
    free_systems();
    0
}

/// C's `freeMixedSystems` / `freeLinearSystems` / `freeNonlinearSystems`, of which
/// only the headers are observable: the solver data is Rust-owned and dropped with
/// the process, as C's is.
fn free_systems() {
    for (stream, what) in [
        (omclog::MIXED, "free mixed system solvers"),
        (omclog::LS_V, "free linear system solvers"),
        (omclog::NLS, "free non-linear system solvers"),
    ] {
        omclog::info(stream, true, what);
        omclog::close(stream);
    }
}

/// `method="optimization"` and `-moo` are not served yet; C's entry point exists
/// so the generated `main` links.
#[unsafe(no_mangle)]
pub extern "C" fn _main_OptimizationRuntime(
    _argc: c_int,
    _argv: *mut *mut c_char,
    _data: *mut DATA,
    _thread_data: *mut threadData_t,
) -> c_int {
    omclog::error(
        omclog::STDOUT,
        false,
        "the Rust simulation runtime does not serve -moo yet; build with --simCodeTarget=C",
    );
    1
}

/// C's `rt_set_clock` for `-clock`.
fn select_clock(name: &str) {
    let timer: Option<fn() -> f64> = match name {
        "RT" => return,
        #[cfg(unix)]
        "CPU" => Some(|| {
            let mut ts = libc::timespec { tv_sec: 0, tv_nsec: 0 };
            unsafe { libc::clock_gettime(libc::CLOCK_PROCESS_CPUTIME_ID, &mut ts) };
            ts.tv_sec as f64 * 1e3 + ts.tv_nsec as f64 * 1e-6
        }),
        // C reports cycles where the other clocks report seconds.
        #[cfg(target_arch = "x86_64")]
        "CYC" => Some(|| unsafe { core::arch::x86_64::_rdtsc() } as f64 * 1e3),
        "CPU" | "CYC" => None,
        _ => {
            omclog::warning!(
                omclog::STDOUT,
                false,
                "[unknown clock-type] got {name}, expected CPU|RT|CYC. Defaulting to RT."
            );
            return;
        }
    };
    match timer {
        Some(f) => openmodelica_sim_meta::rtclock::set_timer(f),
        None => omclog::warning!(
            omclog::STDOUT,
            false,
            "Chosen clock-type: {name} not available for the current platform. Defaulting to real-time."
        ),
    }
}

/// `-r` names the result file, else `modelData`'s `resultFileName`, else
/// `<prefix>_res.<format>`.
fn result_path(meta: &SimMeta, data: *mut DATA) -> String {
    let md: &MODEL_DATA = unsafe { &*(*data).modelData };
    let name = if md.resultFileName.is_null() {
        format!("{}_res.{}", meta.prefix, meta.output_format)
    } else {
        cstr(md.resultFileName)
    };
    simflags::with_flags(|f| f.result_file.clone()).unwrap_or(name)
}
