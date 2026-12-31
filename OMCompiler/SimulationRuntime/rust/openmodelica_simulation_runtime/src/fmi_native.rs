//! What the FMI 2.0 and 3.0 C APIs of a C+Rust FMU share (`fmi2_capi.rs`,
//! `fmi3_capi.rs`): an [`openmodelica_fmi3_wasm::Instance`] over [`CEngine`] and
//! the `DATA` it runs on, built as C's `fmi2Instantiate` builds it.

use core::cell::Cell;
use core::ffi::{c_char, c_int, c_void};
use std::ffi::{CStr, CString};

use openmodelica_fmi3_wasm::Instance;
use openmodelica_fmi3_wasm::fmi_types::Status;
use openmodelica_sim_meta::driver::ThreadState;

use crate::abi::*;
use crate::engine::CEngine;
use crate::support::FmuAssert;

pub(crate) const OK: c_int = 0;
pub(crate) const WARNING: c_int = 1;
pub(crate) const DISCARD: c_int = 2;
pub(crate) const ERROR: c_int = 3;
pub(crate) const FATAL: c_int = 4;

pub(crate) type Fmi2LogCb =
    Option<unsafe extern "C" fn(*mut c_void, *const c_char, c_int, *const c_char, *const c_char, ...)>;
pub(crate) type Fmi3LogCb = Option<unsafe extern "C" fn(*mut c_void, c_int, *const c_char, *const c_char)>;

/// `OMC_FMU_VR_MAP` of `fmi-export/fmu_model.h`.
#[repr(C)]
struct OMC_FMU_VR_MAP {
    size: c_int,
    vrs: *const u32,
    values: *const c_int,
}

/// `OMC_FMU_MODEL` of `fmi-export/fmu_model.h`.
#[repr(C)]
struct OMC_FMU_MODEL {
    guid: *const c_char,
    nStates: c_int,
    nEventIndicators: c_int,
    nReals: c_int,
    nRealInputs: c_int,
    nIntegers: c_int,
    nBooleans: c_int,
    nStrings: c_int,
    nExternalObjects: c_int,
    nClocks: c_int,
    nExternalFunctions: c_int,
    vrStates: *const u32,
    vrStatesDerivatives: *const u32,
    realInputs: OMC_FMU_VR_MAP,
    realOutputs: OMC_FMU_VR_MAP,
    outputDerivatives: OMC_FMU_VR_MAP,
    initialUnknowns: OMC_FMU_VR_MAP,
    initialKnowns: OMC_FMU_VR_MAP,
    arrays: OMC_FMU_VR_MAP,
    setExternalFunction: *const c_void,
    coSimulation: *const c_void,
}

unsafe extern "C" {
    // The generated `<Model>_FMU.c`.
    static omc_fmu_model: OMC_FMU_MODEL;
    static omc_fmu_threadDataSize: usize;
    static omc_fmu3_nArrays: c_int;
    static omc_fmu3_arrayVrs: [u32; 1];
    static omc_fmu3_arrayLengths: [u32; 1];
    fn omc_fmu_setupDataStruc(data: *mut DATA, thread_data: *mut threadData_t);

    // util/omc_fmu_init.h: resources/<prefix>_init.bin of the FMU.
    fn omc_fmu_init_load(model_data: *const MODEL_DATA) -> *mut c_void;
    fn omc_fmu_init_error(init: *const c_void) -> *const c_char;
    fn omc_fmu_init_free(init: *mut c_void);
    fn omc_fmu_init_experiment(init: *const c_void, simulation_info: *mut SIMULATION_INFO);
    fn omc_fmu_init_variables(init: *mut c_void, model_data: *mut MODEL_DATA, start_only: c_int);

    fn mmc_init_nogc();
    static mut omc_assert: *const c_void;
    static mut omc_assert_warning: *const c_void;
    static mut omc_terminate: *const c_void;
    fn omc_assert_simulation();
    fn omc_assert_warning_simulation();
    fn omc_terminate_simulation();
}

#[cfg(unix)]
unsafe extern "C" {
    static mmc_thread_data_key: libc::pthread_key_t;
}

/// The importer's logger.
pub(crate) enum Logger {
    Fmi2 {
        cb: Fmi2LogCb,
        env: *mut c_void,
        name: CString,
    },
    Fmi3 {
        cb: Fmi3LogCb,
        env: *mut c_void,
    },
}

impl Logger {
    pub(crate) fn log(&self, status: c_int, category: &str, message: &str) {
        let (Ok(cat), Ok(msg)) = (CString::new(category), CString::new(message)) else {
            return;
        };
        match self {
            Logger::Fmi2 {
                cb: Some(cb),
                env,
                name,
            } => unsafe { cb(*env, name.as_ptr(), status, cat.as_ptr(), c"%s".as_ptr(), msg.as_ptr()) },
            Logger::Fmi3 { cb: Some(cb), env } => unsafe { cb(*env, status, cat.as_ptr(), msg.as_ptr()) },
            _ => {}
        }
    }
}

std::thread_local! {
    /// Where the state machine's log hook reports to. Every entry point sets it first.
    static CURRENT: Cell<*const Logger> = const { Cell::new(core::ptr::null()) };
}

fn log_hook(status: Status, category: &str, message: &str) {
    if let Some(l) = unsafe { CURRENT.get().as_ref() } {
        l.log(code(status), category, message);
    }
}

/// C's `omc_assert_fmi`: the importer's logger, or stderr when the runtime raised
/// the assert without a `threadData` to find the instance by.
fn report_assert(kind: FmuAssert, info: &FILE_INFO, text: &str, passed_thread_data: bool) {
    let file = cstr(info.filename);
    if matches!(kind, FmuAssert::Error) && !passed_thread_data {
        let pos = format!(
            "[{file}:{}:{}-{}:{}:{}]",
            info.lineStart,
            info.colStart,
            info.lineEnd,
            info.colEnd,
            if info.readonly != 0 { "readonly" } else { "writable" }
        );
        eprintln!("{pos}Modelica Assert: {text}!");
        return;
    }
    let msg = if info.lineStart != 0 {
        format!("{file}:{}: {text}", info.lineStart)
    } else {
        text.to_string()
    };
    match kind {
        FmuAssert::Error => openmodelica_fmi3_wasm::log_status_error(&msg),
        FmuAssert::Warning => openmodelica_fmi3_wasm::log_status_warning(&msg),
        FmuAssert::Solver { nonlinear } => openmodelica_fmi3_wasm::log_solver_assert(nonlinear, &msg),
    }
}

pub(crate) fn code(s: Status) -> c_int {
    match s {
        Status::Ok => OK,
        Status::Warning => WARNING,
        Status::Discard => DISCARD,
        Status::Error => ERROR,
        Status::Fatal => FATAL,
    }
}

pub(crate) fn cstr(p: *const c_char) -> String {
    if p.is_null() {
        String::new()
    } else {
        unsafe { CStr::from_ptr(p) }.to_string_lossy().into_owned()
    }
}

#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Kind {
    ModelExchange,
    CoSimulation {
        event_mode_used: bool,
        early_return_allowed: bool,
    },
    ScheduledExecution,
}

pub(crate) struct Native {
    pub inst: Instance<CEngine>,
    data: *mut DATA,
    thread_data: *mut threadData_t,
    pub logger: Logger,
    log: core::cell::RefCell<openmodelica_fmi3_wasm::LogState>,
    /// The runtime's thread-local state between calls: FMI lets the importer make
    /// each call from another thread.
    thread_state: core::cell::RefCell<ThreadState>,
    depth: Cell<u32>,
    run_state: *mut crate::support::RunState,
    resources: Option<CString>,
    pub kind: Kind,
}

/// A component whose instance has its state on the calling thread until this
/// drops.
pub(crate) struct Entered<'a, C: HasNative>(&'a mut C);

pub(crate) trait HasNative {
    fn native(&self) -> &Native;
}

impl<'a, C: HasNative> Entered<'a, C> {
    pub(crate) fn new(c: &'a mut C) -> Self {
        c.native().enter();
        Entered(c)
    }
}

impl<C: HasNative> core::ops::Deref for Entered<'_, C> {
    type Target = C;
    fn deref(&self) -> &C {
        self.0
    }
}

impl<C: HasNative> core::ops::DerefMut for Entered<'_, C> {
    fn deref_mut(&mut self) -> &mut C {
        self.0
    }
}

impl<C: HasNative> Drop for Entered<'_, C> {
    fn drop(&mut self) {
        self.0.native().leave();
    }
}

impl Native {
    fn enter(&self) {
        let d = self.depth.get();
        if d == 0 {
            self.thread_state.borrow_mut().swap();
        }
        self.depth.set(d + 1);
        self.bind();
    }

    fn leave(&self) {
        let d = self.depth.get() - 1;
        self.depth.set(d);
        if d == 0 {
            self.thread_state.borrow_mut().swap();
        }
    }

    /// Also C's `setThreadData`: an external function finds `threadData` through
    /// the key, and the importer may have driven another instance since.
    fn bind(&self) {
        CURRENT.set(&self.logger);
        crate::support::RUN_STATE.set(self.run_state);
        openmodelica_fmi3_wasm::restore_logging(&self.log.borrow());
        #[cfg(unix)]
        unsafe {
            libc::pthread_setspecific(mmc_thread_data_key, self.thread_data as *const c_void)
        };
    }

    /// `token` is FMI 2.0's GUID, FMI 3.0's instantiation token.
    pub(crate) fn instantiate(
        name: &str,
        token: &str,
        resources: Option<CString>,
        kind: Kind,
        logging_on: bool,
        logger: Logger,
        call: &str,
    ) -> Option<Box<Native>> {
        CURRENT.set(&logger);
        openmodelica_fmi3_wasm::set_log_hook(log_hook);
        openmodelica_fmi3_wasm::init_logging(name.to_string(), logging_on);
        crate::support::set_fmu_assert_report(report_assert);
        crate::support::keep_held_assert_messages();
        crate::support::publish_log_streams();
        let resources = resources.or_else(library_resources);
        let fmi3 = matches!(logger, Logger::Fmi3 { .. });
        let mut thread_state = ThreadState::default();
        thread_state.swap();
        let built = build(resources.as_ref(), kind, Some(token), fmi3);
        thread_state.swap();
        let (inst, data, thread_data) = match built {
            Ok(b) => b,
            Err(msg) => {
                logger.log(ERROR, "logStatusError", &format!("{call}: {msg}"));
                return None;
            }
        };
        let log = core::cell::RefCell::new(openmodelica_fmi3_wasm::save_logging());
        let n = Box::new(Native {
            inst,
            data,
            thread_data,
            logger,
            log,
            thread_state: core::cell::RefCell::new(thread_state),
            depth: Cell::new(0),
            run_state: crate::support::RUN_STATE.get(),
            resources,
            kind,
        });
        n.bind();
        Some(n)
    }

    /// C's `fmi2Reset`: the model set up again from scratch, as instantiate left it.
    /// Called inside the instance's [`Entered`].
    pub(crate) fn reset(&mut self, call: &str) -> c_int {
        let fmi3 = matches!(self.logger, Logger::Fmi3 { .. });
        let mut old_state = ThreadState::default();
        old_state.swap();
        match build(self.resources.as_ref(), self.kind, None, fmi3) {
            Ok((inst, data, thread_data)) => {
                let old = core::mem::replace(&mut self.inst, inst);
                let old_data = core::mem::replace(&mut self.data, data);
                let old_td = core::mem::replace(&mut self.thread_data, thread_data);
                self.run_state = crate::support::RUN_STATE.get();
                old.free();
                release(old_data, old_td);
                self.bind();
                OK
            }
            Err(msg) => {
                old_state.swap();
                self.log(ERROR, "logStatusError", &format!("{call}: {msg}"));
                ERROR
            }
        }
    }

    /// C's `FILTERED_LOG`: the importer's logger, if `category` is enabled.
    pub(crate) fn log(&self, status: c_int, category: &str, message: &str) {
        if openmodelica_fmi3_wasm::category_enabled(category) {
            self.logger.log(status, category, message);
        }
    }

    pub(crate) fn set_debug_logging(&self, logging_on: bool, categories: Vec<String>) -> Status {
        let s = self.inst.set_debug_logging(logging_on, categories);
        *self.log.borrow_mut() = openmodelica_fmi3_wasm::save_logging();
        s
    }

    pub(crate) fn model_data(&self) -> *const MODEL_DATA {
        unsafe { (*self.data).modelData }
    }

    /// An external object's `simulationInfo->extObjs` slot, which FMI 3.0 exports
    /// as a Binary after the Real, Integer, Boolean and String blocks.
    pub(crate) fn ext_obj_slot(&self, vr: u32) -> Option<*mut *mut c_void> {
        let md = unsafe { &*self.model_data() };
        let first = (md.nVariablesReal + md.nParametersReal + md.nAliasReal)
            + (md.nVariablesInteger + md.nParametersInteger + md.nAliasInteger)
            + (md.nVariablesBoolean + md.nParametersBoolean + md.nAliasBoolean)
            + (md.nVariablesString + md.nParametersString + md.nAliasString);
        let i = (vr as i64).checked_sub(first as i64)?;
        (0..md.nExtObjs as i64)
            .contains(&i)
            .then(|| unsafe { (*(*self.data).simulationInfo).extObjs.add(i as usize) })
    }

    pub(crate) fn free(self) {
        self.enter();
        self.inst.free();
        release(self.data, self.thread_data);
        self.thread_state.into_inner().swap();
        CURRENT.set(core::ptr::null());
    }
}

/// `<fmu>/resources` for an importer that names no resource location: this
/// binary is `<fmu>/binaries/<platform>/<model>`.
fn library_resources() -> Option<CString> {
    let lib = library_path()?;
    let fmu = lib.parent()?.parent()?.parent()?;
    CString::new(fmu.join("resources").to_str()?).ok()
}

#[cfg(unix)]
fn library_path() -> Option<std::path::PathBuf> {
    let mut info: libc::Dl_info = unsafe { core::mem::zeroed() };
    if unsafe { libc::dladdr(library_path as *const c_void, &mut info) } == 0 || info.dli_fname.is_null() {
        return None;
    }
    Some(unsafe { CStr::from_ptr(info.dli_fname) }.to_str().ok()?.into())
}

#[cfg(windows)]
fn library_path() -> Option<std::path::PathBuf> {
    use std::os::windows::ffi::OsStringExt;
    unsafe extern "system" {
        fn GetModuleHandleExW(flags: u32, name: *const u16, module: *mut *mut c_void) -> i32;
        fn GetModuleFileNameW(module: *mut c_void, name: *mut u16, size: u32) -> u32;
    }
    const FROM_ADDRESS: u32 = 0x4;
    const UNCHANGED_REFCOUNT: u32 = 0x2;
    let mut module = core::ptr::null_mut();
    let mut buf = [0u16; 32768];
    unsafe {
        if GetModuleHandleExW(
            FROM_ADDRESS | UNCHANGED_REFCOUNT,
            library_path as *const u16,
            &mut module,
        ) == 0
        {
            return None;
        }
        let n = GetModuleFileNameW(module, buf.as_mut_ptr(), buf.len() as u32) as usize;
        (n > 0).then(|| std::ffi::OsString::from_wide(&buf[..n]).into())
    }
}

fn release(data: *mut DATA, thread_data: *mut threadData_t) {
    crate::fmi::deInitializeDataStruc(data);
    // `_init.bin` allocates the variable infos.
    unsafe {
        crate::data::free_var_infos(&mut *(*data).modelData);
    }
    crate::data::free_data_struc(data, thread_data);
}

fn calloc<T>(n: usize) -> *mut T {
    unsafe { libc::calloc(n.max(1), core::mem::size_of::<T>()) as *mut T }
}

/// C's `FMI2CS_initializeSolverData`: `s` in `resources/<model>_flags.json` picks
/// the Co-Simulation solver, CVODE without one if this build has it, else Euler.
fn cs_method(flags: &[(String, String)]) -> String {
    let default = if openmodelica_sim_meta::CVODE { "cvode" } else { "euler" };
    let method = flags.iter().find(|(name, _)| name == "s");
    method.map_or_else(|| default.into(), |(_, value)| value.clone())
}

/// The simulation flags that the ODE solver of an FMU reads, besides `-s`.
const FMU_SOLVER_FLAGS: [&str; 5] = [
    "cvodeLinearMultistepMethod",
    "cvodeNonlinearSolverIteration",
    "initialStepSize",
    "jacobianNominalFactor",
    "maxIntegrationOrder",
];

/// These flags as arguments of a simulation executable.
fn solver_flags(flags: &[(String, String)]) -> String {
    let mut args = Vec::new();
    for (name, value) in flags.iter().filter(|(name, _)| name != "s") {
        if FMU_SOLVER_FLAGS.contains(&name.as_str()) {
            args.push(format!("-{name}={value}"));
        } else {
            openmodelica_fmi3_wasm::log_status_warning(&format!(
                "The FMU does not support the simulation flag {name}."
            ));
        }
    }
    args.join(" ")
}

/// C checks these values when it sets up CVODE.
fn check_cvode_flags(flags: &str) -> Result<(), String> {
    use openmodelica_sim_meta::simflags;
    let argv: Vec<&str> = std::iter::once("model").chain(flags.split_whitespace()).collect();
    let f = simflags::parse(&argv)?;
    let max = simflags::cvode_config(&f).0.max_order();
    if let Some(order) = f.max_order.filter(|q| !(1..=max).contains(q)) {
        return Err(format!(
            "maxIntegrationOrder: {order} is not in the range from 1 to {max}"
        ));
    }
    if let Some(h) = f.initial_step_size.filter(|h| h.is_nan() || *h < DASSL_STEP_EPS) {
        return Err(format!("Selected initial step size {h:e} is too small."));
    }
    Ok(())
}

/// C's `DASSL_STEP_EPS` (`simulation/solver/epsilon.h`).
const DASSL_STEP_EPS: f64 = 1e-13;

/// The names and values in `resources/<model>_flags.json`.
fn read_flags(data: *mut DATA) -> Vec<(String, String)> {
    let md = unsafe { &*(*data).modelData };
    let path = format!("{}/{}_flags.json", cstr(md.resourcesDir), cstr(md.modelFilePrefix));
    let text = std::fs::read_to_string(path).unwrap_or_default();
    let mut tokens = Vec::new();
    let mut rest = text.trim_start_matches('\u{feff}').trim_start_matches(SEPARATORS);
    while !rest.is_empty() {
        let (token, tail) = match rest.strip_prefix('"') {
            Some(quoted) => quoted.split_once('"').unwrap_or((quoted, "")),
            None => rest.split_at(rest.find(&SEPARATORS[1..]).unwrap_or(rest.len())),
        };
        tokens.push(token.to_string());
        rest = tail.trim_start_matches(SEPARATORS);
    }
    tokens.chunks_exact(2).map(|p| (p[0].clone(), p[1].clone())).collect()
}

const SEPARATORS: [char; 8] = [':', '{', '}', ',', ' ', '\t', '\r', '\n'];

type Built = (Instance<CEngine>, *mut DATA, *mut threadData_t);

/// The pairs of `map`, each number moved by `base`.
fn vr_map(map: &OMC_FMU_VR_MAP, base: u32) -> Vec<(u32, u32)> {
    let n = map.size.max(0) as usize;
    if n == 0 || map.vrs.is_null() || map.values.is_null() {
        return Vec::new();
    }
    let (vrs, values) = unsafe {
        (
            core::slice::from_raw_parts(map.vrs, n),
            core::slice::from_raw_parts(map.values, n),
        )
    };
    vrs.iter()
        .zip(values)
        .filter(|&(_, &v)| v >= 0)
        .map(|(&vr, &v)| (vr, base + v as u32))
        .collect()
}

/// The matrices of `fmi*GetDirectionalDerivative`, indexed as in C's
/// `fmu_model_interface.c`: `FMIDER`'s columns are the states then the Real
/// inputs, its rows the state derivatives then the Real outputs.
fn directional_derivatives(engine: &CEngine, meta: &mut openmodelica_sim_meta::SimMeta) {
    let m = unsafe { &*core::ptr::addr_of!(omc_fmu_model) };
    let n = m.nStates.max(0) as u32;
    let states = |vrs: *const u32| -> Vec<(u32, u32)> {
        match vrs.is_null() {
            true => Vec::new(),
            false => (0..n).map(|i| (unsafe { *vrs.add(i as usize) }, i)).collect(),
        }
    };
    let rt = &engine.rt;
    let offs = crate::data::extra(&rt.layout, rt.model()).fmi_der;
    let mut knowns = states(m.vrStates);
    knowns.extend(vr_map(&m.realInputs, n));
    let mut unknowns = states(m.vrStatesDerivatives);
    unknowns.extend(vr_map(&m.realOutputs, n));
    meta.fmi_der = crate::fmi_der::describe(&rt.fmi_der, 0, offs[0], knowns, unknowns);
    meta.fmi_der_init = crate::fmi_der::describe(
        &rt.fmi_der,
        1,
        offs[1],
        vr_map(&m.initialKnowns, 0),
        vr_map(&m.initialUnknowns, 0),
    );
}

/// FMI 3.0 exports a scalarized array as one variable: its first element's value
/// reference, followed by the rest (`SimCodeCodegenUtil.fmi3Arrays`).
fn fmi3_arrays(table: &mut [openmodelica_sim_meta::FmiVr]) {
    let n = unsafe { omc_fmu3_nArrays }.max(0) as usize;
    let (vrs, lens) = unsafe {
        (
            core::slice::from_raw_parts(core::ptr::addr_of!(omc_fmu3_arrayVrs) as *const u32, n),
            core::slice::from_raw_parts(core::ptr::addr_of!(omc_fmu3_arrayLengths) as *const u32, n),
        )
    };
    for (&vr, &len) in vrs.iter().zip(lens) {
        if let Some(e) = table.iter_mut().find(|e| e.vr == vr) {
            e.len = len;
        }
    }
}

/// C's `fmi2Instantiate` up to the solver, then the instance over it.
fn build(resources: Option<&CString>, kind: Kind, token: Option<&str>, fmi3: bool) -> Result<Built, String> {
    let (data, td) = unsafe {
        mmc_init_nogc();
        omc_alloc_interface.init.expect("omc_alloc_interface")();
        let data = calloc::<DATA>(1);
        (*data).modelData = calloc::<MODEL_DATA>(1);
        (*data).simulationInfo = calloc::<SIMULATION_INFO>(1);
        let td = libc::calloc(1, omc_fmu_threadDataSize) as *mut threadData_t;
        (*td).simulationData = data as *mut c_void;
        #[cfg(unix)]
        libc::pthread_setspecific(mmc_thread_data_key, td as *const c_void);
        omc_assert = omc_assert_simulation as *const c_void;
        omc_assert_warning = omc_assert_warning_simulation as *const c_void;
        omc_terminate = omc_terminate_simulation as *const c_void;
        if let Some(r) = resources {
            (*(*data).modelData).resourcesDir = libc::strdup(r.as_ptr());
        }
        (data, td)
    };
    let mut built: Result<Option<Instance<CEngine>>, String> = Ok(None);
    let ok = crate::support::checked(td, || built = setup(data, td, kind, token, fmi3));
    match built {
        Ok(Some(inst)) if ok => Ok((inst, data, td)),
        Err(msg) => Err(msg),
        _ => Err("the model could not be set up.".into()),
    }
}

fn setup(
    data: *mut DATA,
    td: *mut threadData_t,
    kind: Kind,
    token: Option<&str>,
    fmi3: bool,
) -> Result<Option<Instance<CEngine>>, String> {
    unsafe {
        omc_fmu_setupDataStruc(data, td);
        let md = &*(*data).modelData;
        if let Some(token) = token
            && token != cstr(md.modelGUID)
        {
            return Err(format!("Wrong GUID {token}. Expected {}.", cstr(md.modelGUID)));
        }
        let cb = &*(*data).callback;
        let init = omc_fmu_init_load((*data).modelData);
        let error = omc_fmu_init_error(init);
        if !error.is_null() {
            let msg = cstr(error);
            omc_fmu_init_free(init);
            return Err(msg);
        }
        // As omc_fmu_init.c reads it: the file of an FMU has no GUID.
        let path = crate::model_data::init_file_path(md);
        crate::equation_info::set_init_file(&path);
        match omc_init::InitFile::read(&path) {
            Ok(file) => {
                crate::support::set_static_data(&file);
                crate::model_data::read_sizes(&crate::init_bin::convert(file), &mut *(*data).modelData);
            }
            Err(e) => {
                omc_fmu_init_free(init);
                return Err(e);
            }
        }
        let fill = |start_only: c_int| omc_fmu_init_variables(init, (*data).modelData, start_only);
        omc_fmu_init_experiment(init, (*data).simulationInfo);
        crate::fmi::allocModelDataVars((*data).modelData, 0, td);
        crate::fmi::scalarAllocArrayAttributes((*data).modelData);
        fill(1);
        if let Some(f) = cb.updateStructuralParameters {
            f(data, td);
        }
        crate::fmi::calculateAllScalarLength((*data).modelData);
        crate::fmi::initializeDataStruc(data, td);
        crate::fmi::setAllParamsToStart((*data).simulationInfo, (*data).modelData);
        crate::fmi::setAllVarsToStart(*(*data).localData, (*data).simulationInfo, (*data).modelData);
        fill(0);
        omc_fmu_init_free(init);
        crate::fmi::initializeNonlinearSystems(data, td);
        crate::fmi::initializeLinearSystems(data, td);
        crate::fmi::initializeMixedSystems(data, td);
        crate::fmi::initializeStateSetJacobians(data, td);
    }
    let (engine, mut meta) = crate::fmi::engine_and_meta(data, td);
    directional_derivatives(&engine, &mut meta);
    // The FMU of buildModelFMU(version="2.0+3.0") also serves FMI 2.0, which has no arrays.
    // omc_fmu3_nArrays is -1 in a wasm FMU for FMI 2.0, whose interface is the one of FMI 3.0.
    if fmi3 && unsafe { omc_fmu3_nArrays } >= 0 {
        fmi3_arrays(&mut meta.fmi_vrs);
    } else {
        meta.fmi_vrs.iter_mut().for_each(|e| e.len = 1);
    }
    let md = unsafe { &*(*data).modelData };
    let path = format!("{}/{}_paramdeps.bin", cstr(md.resourcesDir), cstr(md.modelFilePrefix));
    meta.param_deps = std::fs::read(&path).map_err(|_| format!("Cannot read {path}."))?;
    let flags = read_flags(data);
    meta.fmi_solver_flags = solver_flags(&flags);
    let inst = match kind {
        Kind::CoSimulation {
            event_mode_used,
            early_return_allowed,
        } => {
            meta.cs_method = cs_method(&flags);
            if meta.cs_method == "cvode" && meta.layout.n_states > 0 {
                check_cvode_flags(&meta.fmi_solver_flags)?;
            }
            Instance::new_co_simulation(engine, meta, 0, event_mode_used, early_return_allowed)
        }
        Kind::ModelExchange | Kind::ScheduledExecution => Instance::new(engine, meta, 0),
    };
    Ok(inst)
}
