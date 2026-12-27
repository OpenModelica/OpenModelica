//! The fmi-ls-wasm component interfaces over the FMI 3.0 C API of
//! SimulationRuntime/fmi/export, which `build.rs` compiles.

#![cfg(target_arch = "wasm32")]

extern crate openmodelica_lapack;

use core::ffi::{CStr, c_char, c_int, c_void};
use std::ffi::CString;

use openmodelica_fmi_state_machine::{FOLLOW, fmi3::st};

wit_bindgen::generate!({
    world: "om-fmu",
    path: "../../../Compiler/OpenModelica.rs/openmodelica_fmi3_wasm/wit",
    generate_all,
});

use exports::fmi::fmi3::co_simulation::{
    CoSimulationInstance, DoStepResult, Guest as CsGuest, GuestCoSimulationInstance,
};
use exports::fmi::fmi3::common::Guest as CommonGuest;
use exports::fmi::fmi3::model_exchange::{
    CompletedStepResult, DiscreteStatesInfo, Guest as MeGuest, GuestModelExchangeInstance, IntervalFraction,
    IntervalQualifier, ModelExchangeInstance, Status, VariableDependency,
};
use fmi::fmi3::types::DependencyKind;

type Log = unsafe extern "C" fn(*mut c_void, c_int, *const c_char, *const c_char);

unsafe extern "C" {
    fn fmi3InstantiateModelExchange(
        name: *const c_char,
        token: *const c_char,
        resources: *const c_char,
        visible: bool,
        logging_on: bool,
        env: *mut c_void,
        log: Log,
    ) -> *mut c_void;
    fn fmi3InstantiateCoSimulation(
        name: *const c_char,
        token: *const c_char,
        resources: *const c_char,
        visible: bool,
        logging_on: bool,
        event_mode_used: bool,
        early_return_allowed: bool,
        intermediate_variables: *const u32,
        n_intermediate_variables: usize,
        env: *mut c_void,
        log: Log,
        intermediate_update: *const c_void,
    ) -> *mut c_void;
    fn fmi3FreeInstance(c: *mut c_void);
    fn fmi3SetDebugLogging(c: *mut c_void, on: bool, n: usize, categories: *const *const c_char) -> c_int;
    fn fmi3EnterInitializationMode(
        c: *mut c_void,
        tolerance_defined: bool,
        tolerance: f64,
        start: f64,
        stop_defined: bool,
        stop: f64,
    ) -> c_int;
    fn fmi3UpdateDiscreteStates(
        c: *mut c_void,
        needed: *mut bool,
        terminate: *mut bool,
        nominals: *mut bool,
        values: *mut bool,
        next_defined: *mut bool,
        next: *mut f64,
    ) -> c_int;
    fn fmi3GetBinary(
        c: *mut c_void,
        vr: *const u32,
        n: usize,
        sizes: *mut usize,
        values: *mut *const u8,
        n_values: usize,
    ) -> c_int;
    fn fmi3SetBinary(
        c: *mut c_void,
        vr: *const u32,
        n: usize,
        sizes: *const usize,
        values: *const *const u8,
        n_values: usize,
    ) -> c_int;
    fn fmi3GetClock(c: *mut c_void, vr: *const u32, n: usize, values: *mut bool) -> c_int;
    fn fmi3SetClock(c: *mut c_void, vr: *const u32, n: usize, values: *const bool) -> c_int;
    fn fmi3GetNumberOfVariableDependencies(c: *mut c_void, vr: u32, n: *mut usize) -> c_int;
    fn fmi3GetVariableDependencies(
        c: *mut c_void,
        dependent: u32,
        elements: *mut usize,
        independents: *mut u32,
        independent_elements: *mut usize,
        kinds: *mut c_int,
        n: usize,
    ) -> c_int;
    fn fmi3GetFMUState(c: *mut c_void, state: *mut *mut c_void) -> c_int;
    fn fmi3SetFMUState(c: *mut c_void, state: *mut c_void) -> c_int;
    fn fmi3FreeFMUState(c: *mut c_void, state: *mut *mut c_void) -> c_int;
    fn fmi3SerializedFMUStateSize(c: *mut c_void, state: *mut c_void, size: *mut usize) -> c_int;
    fn fmi3SerializeFMUState(c: *mut c_void, state: *mut c_void, bytes: *mut u8, size: usize) -> c_int;
    fn fmi3DeserializeFMUState(c: *mut c_void, bytes: *const u8, size: usize, state: *mut *mut c_void) -> c_int;
    fn fmi3GetIntervalDecimal(
        c: *mut c_void,
        vr: *const u32,
        n: usize,
        intervals: *mut f64,
        qualifiers: *mut c_int,
    ) -> c_int;
    fn fmi3GetIntervalFraction(
        c: *mut c_void,
        vr: *const u32,
        n: usize,
        counters: *mut u64,
        resolutions: *mut u64,
        qualifiers: *mut c_int,
    ) -> c_int;
    fn fmi3GetShiftDecimal(c: *mut c_void, vr: *const u32, n: usize, shifts: *mut f64) -> c_int;
    fn fmi3GetShiftFraction(
        c: *mut c_void,
        vr: *const u32,
        n: usize,
        counters: *mut u64,
        resolutions: *mut u64,
    ) -> c_int;
    fn fmi3SetIntervalDecimal(c: *mut c_void, vr: *const u32, n: usize, intervals: *const f64) -> c_int;
    fn fmi3SetIntervalFraction(
        c: *mut c_void,
        vr: *const u32,
        n: usize,
        counters: *const u64,
        resolutions: *const u64,
    ) -> c_int;
    fn fmi3SetShiftDecimal(c: *mut c_void, vr: *const u32, n: usize, shifts: *const f64) -> c_int;
    fn fmi3SetShiftFraction(
        c: *mut c_void,
        vr: *const u32,
        n: usize,
        counters: *const u64,
        resolutions: *const u64,
    ) -> c_int;
    fn fmi3GetOutputDerivatives(
        c: *mut c_void,
        vr: *const u32,
        n: usize,
        orders: *const c_int,
        values: *mut f64,
        n_values: usize,
    ) -> c_int;
    fn fmi3SetTime(c: *mut c_void, time: f64) -> c_int;
    fn fmi3SetContinuousStates(c: *mut c_void, states: *const f64, n: usize) -> c_int;
    fn fmi3GetNumberOfEventIndicators(c: *mut c_void, n: *mut usize) -> c_int;
    fn fmi3GetNumberOfContinuousStates(c: *mut c_void, n: *mut usize) -> c_int;
    fn fmi3CompletedIntegratorStep(
        c: *mut c_void,
        no_set_fmu_state_prior: bool,
        enter_event_mode: *mut bool,
        terminate: *mut bool,
    ) -> c_int;
    fn fmi3DoStep(
        c: *mut c_void,
        point: f64,
        step: f64,
        no_set_fmu_state_prior: bool,
        event_handling_needed: *mut bool,
        terminate: *mut bool,
        early_return: *mut bool,
        last_successful_time: *mut f64,
    ) -> c_int;

    // access.c
    fn omc_fmu_n_values(vr: *const u32, n: usize) -> usize;
    fn omc_fmu_n_states() -> usize;
    fn omc_fmu_n_event_indicators() -> usize;
    fn omc_fmu_mode(c: *mut c_void) -> u32;
    fn omc_fmu_set_mode(c: *mut c_void, mode: u32);
    fn omc_fmu_set_input_derivatives(
        c: *mut c_void,
        vr: *const u32,
        n: usize,
        orders: *const c_int,
        values: *const f64,
    ) -> c_int;
}

macro_rules! typed {
    ($($get:ident, $set:ident, $ty:ty;)*) => {
        unsafe extern "C" {$(
            fn $get(c: *mut c_void, vr: *const u32, n: usize, values: *mut $ty, n_values: usize) -> c_int;
            fn $set(c: *mut c_void, vr: *const u32, n: usize, values: *const $ty, n_values: usize) -> c_int;
        )*}
    };
}
typed!(
    fmi3GetFloat32, fmi3SetFloat32, f32;
    fmi3GetFloat64, fmi3SetFloat64, f64;
    fmi3GetInt8, fmi3SetInt8, i8;
    fmi3GetInt16, fmi3SetInt16, i16;
    fmi3GetInt32, fmi3SetInt32, i32;
    fmi3GetInt64, fmi3SetInt64, i64;
    fmi3GetUInt8, fmi3SetUInt8, u8;
    fmi3GetUInt16, fmi3SetUInt16, u16;
    fmi3GetUInt32, fmi3SetUInt32, u32;
    fmi3GetUInt64, fmi3SetUInt64, u64;
    fmi3GetBoolean, fmi3SetBoolean, bool;
    fmi3GetString, fmi3SetString, *const c_char;
);

macro_rules! nullary {
    ($($name:ident)*) => {
        unsafe extern "C" {$(
            fn $name(c: *mut c_void) -> c_int;
        )*}
    };
}
nullary!(
    fmi3ExitInitializationMode fmi3EnterEventMode fmi3Terminate fmi3Reset
    fmi3EnterConfigurationMode fmi3ExitConfigurationMode fmi3EvaluateDiscreteStates
    fmi3EnterStepMode fmi3EnterContinuousTimeMode
);

type Derivative = unsafe extern "C" fn(
    *mut c_void,
    *const u32,
    usize,
    *const u32,
    usize,
    *const f64,
    usize,
    *mut f64,
    usize,
) -> c_int;
unsafe extern "C" {
    fn fmi3GetDirectionalDerivative(
        c: *mut c_void,
        unknowns: *const u32,
        n_unknowns: usize,
        knowns: *const u32,
        n_knowns: usize,
        seed: *const f64,
        n_seed: usize,
        sensitivity: *mut f64,
        n_sensitivity: usize,
    ) -> c_int;
    fn fmi3GetAdjointDerivative(
        c: *mut c_void,
        unknowns: *const u32,
        n_unknowns: usize,
        knowns: *const u32,
        n_knowns: usize,
        seed: *const f64,
        n_seed: usize,
        sensitivity: *mut f64,
        n_sensitivity: usize,
    ) -> c_int;
}

type Vector = unsafe extern "C" fn(*mut c_void, *mut f64, usize) -> c_int;
unsafe extern "C" {
    fn fmi3GetContinuousStateDerivatives(c: *mut c_void, values: *mut f64, n: usize) -> c_int;
    fn fmi3GetEventIndicators(c: *mut c_void, values: *mut f64, n: usize) -> c_int;
    fn fmi3GetContinuousStates(c: *mut c_void, values: *mut f64, n: usize) -> c_int;
    fn fmi3GetNominalsOfContinuousStates(c: *mut c_void, values: *mut f64, n: usize) -> c_int;
}

fn cstr(p: *const c_char) -> String {
    match p.is_null() {
        true => String::new(),
        false => unsafe { CStr::from_ptr(p) }.to_string_lossy().into_owned(),
    }
}

/// `ModelState` of `fmu_model_interface.h` in Model Exchange and Co-Simulation,
/// and the state of [`st`] that it is.
const MODES: &[(u32, u32)] = &[
    (1 << 1, st::INSTANTIATED),
    (1 << 2, st::INIT),
    (1 << 3, st::STEP),
    (1 << 7, st::EVENT),
    (1 << 8, st::CONTINUOUS),
    (1 << 9, st::TERMINATED),
    (1 << 10, st::ERROR),
    (1 << 12, st::CONFIGURATION),
    (1 << 13, st::EVENT),
];
const CS_EVENT_MODE: u32 = 1 << 13;
const ERROR_MODE: u32 = 1 << 10;

fn status(c: c_int) -> Status {
    match c {
        0 => Status::Ok,
        1 => Status::Warning,
        2 => Status::Discard,
        4 => Status::Fatal,
        _ => Status::Error,
    }
}

fn result(c: c_int) -> Result<(), Status> {
    match status(c) {
        Status::Ok | Status::Warning => Ok(()),
        s => Err(s),
    }
}

/// The importer's instance name, for the log callback.
struct LogEnv(String);

unsafe extern "C" fn log_message(env: *mut c_void, s: c_int, category: *const c_char, message: *const c_char) {
    let name = unsafe { (env as *const LogEnv).as_ref() }.map_or("", |e| e.0.as_str());
    fmi::fmi3::callbacks::log_message(name, status(s), &cstr(category), &cstr(message));
}

/// One instance: the C API's component and what its logger points at.
pub struct Inst {
    c: *mut c_void,
    env: *mut LogEnv,
    co_simulation: bool,
}

impl Drop for Inst {
    fn drop(&mut self) {
        unsafe {
            fmi3FreeInstance(self.c);
            drop(Box::from_raw(self.env));
        }
    }
}

fn instantiate(name: String, token: &str, logging_on: bool, kind: Option<(bool, bool)>) -> Option<Inst> {
    let env = Box::into_raw(Box::new(LogEnv(name.clone())));
    let (name, token) = (CString::new(name).ok()?, CString::new(token).ok()?);
    // The loader preopens the FMU's `resources/` as the component's root.
    let resources = c"/";
    let c = unsafe {
        match kind {
            None => fmi3InstantiateModelExchange(
                name.as_ptr(),
                token.as_ptr(),
                resources.as_ptr(),
                false,
                logging_on,
                env as *mut c_void,
                log_message,
            ),
            Some((event_mode_used, early_return_allowed)) => fmi3InstantiateCoSimulation(
                name.as_ptr(),
                token.as_ptr(),
                resources.as_ptr(),
                false,
                logging_on,
                event_mode_used,
                early_return_allowed,
                core::ptr::null(),
                0,
                env as *mut c_void,
                log_message,
                core::ptr::null(),
            ),
        }
    };
    if c.is_null() {
        unsafe { drop(Box::from_raw(env)) };
        return None;
    }
    Some(Inst {
        c,
        env,
        co_simulation: kind.is_some(),
    })
}

type Get<T> = unsafe extern "C" fn(*mut c_void, *const u32, usize, *mut T, usize) -> c_int;

fn get<T: Copy>(inst: &Inst, f: Get<T>, vrs: Vec<u32>, zero: T) -> Result<Vec<T>, Status> {
    let mut values = vec![zero; unsafe { omc_fmu_n_values(vrs.as_ptr(), vrs.len()) }];
    result(unsafe { f(inst.c, vrs.as_ptr(), vrs.len(), values.as_mut_ptr(), values.len()) })?;
    Ok(values)
}

fn vector(inst: &Inst, f: Vector, n: usize) -> Result<Vec<f64>, Status> {
    let mut values = vec![0.0; n];
    result(unsafe { f(inst.c, values.as_mut_ptr(), n) })?;
    Ok(values)
}

fn derivative(
    inst: &Inst,
    f: Derivative,
    (unknowns, knowns): (Vec<u32>, Vec<u32>),
    seed: Vec<f64>,
    n: usize,
) -> Result<Vec<f64>, Status> {
    let mut values = vec![0.0; n];
    result(unsafe {
        f(
            inst.c,
            unknowns.as_ptr(),
            unknowns.len(),
            knowns.as_ptr(),
            knowns.len(),
            seed.as_ptr(),
            seed.len(),
            values.as_mut_ptr(),
            n,
        )
    })?;
    Ok(values)
}

/// The serialized state, whose first word is the mode it was taken in, as [`st`].
fn fmu_state(c: *mut c_void) -> Result<Vec<u8>, Status> {
    let mut state = core::ptr::null_mut();
    result(unsafe { fmi3GetFMUState(c, &mut state) })?;
    let mut size = 0;
    let mut bytes = Vec::new();
    let mut r = unsafe { fmi3SerializedFMUStateSize(c, state, &mut size) };
    if r < 2 {
        bytes.resize(size, 0);
        r = unsafe { fmi3SerializeFMUState(c, state, bytes.as_mut_ptr(), size) };
    }
    unsafe { fmi3FreeFMUState(c, &mut state) };
    result(r)?;
    if let Some(word) = bytes.first_chunk_mut::<4>() {
        let mode = u32::from_le_bytes(*word);
        let mode = MODES.iter().find(|m| m.0 == mode).map_or(st::STEP, |m| m.1);
        *word = mode.to_le_bytes();
    }
    Ok(bytes)
}

/// A mode with [`FOLLOW`] is the one the importer's own state machine is in
/// afterwards (0: no change).
fn set_fmu_state(inst: &Inst, mut bytes: Vec<u8>) -> Status {
    let c = inst.c;
    if let Some(word) = bytes.first_chunk_mut::<4>() {
        let word_mode = u32::from_le_bytes(*word);
        let mode = word_mode & !FOLLOW;
        let mode = MODES
            .iter()
            .find(|m| m.1 == mode && (m.1 != st::EVENT || (m.0 == CS_EVENT_MODE) == inst.co_simulation))
            .map(|m| m.0);
        if word_mode & FOLLOW != 0 && mode.is_some() {
            // C continues in the mode of the state after an error only.
            unsafe { omc_fmu_set_mode(c, ERROR_MODE) };
        }
        *word = mode.unwrap_or_else(|| unsafe { omc_fmu_mode(c) }).to_le_bytes();
    }
    let mut state = core::ptr::null_mut();
    let mut r = unsafe { fmi3DeserializeFMUState(c, bytes.as_ptr(), bytes.len(), &mut state) };
    if r < 2 {
        r = unsafe { fmi3SetFMUState(c, state) };
        unsafe { fmi3FreeFMUState(c, &mut state) };
    }
    status(r)
}

fn qualifier(q: c_int) -> IntervalQualifier {
    match q {
        0 => IntervalQualifier::IntervalNotYetKnown,
        1 => IntervalQualifier::IntervalUnchanged,
        _ => IntervalQualifier::IntervalChanged,
    }
}

/// `fmi3DependencyKind`.
fn dependency_kind(k: c_int) -> DependencyKind {
    match k {
        1 => DependencyKind::Constant,
        2 => DependencyKind::Fixed,
        3 => DependencyKind::Tunable,
        4 => DependencyKind::Discrete,
        _ => DependencyKind::Dependent,
    }
}

fn fractions(counters: Vec<u64>, resolutions: Vec<u64>) -> impl Iterator<Item = IntervalFraction> {
    let pairs = counters.into_iter().zip(resolutions);
    pairs.map(|(counter, resolution)| IntervalFraction { counter, resolution })
}

macro_rules! getters {
    ($($name:ident, $cfn:ident, $ty:ty, $zero:expr;)*) => {$(
        fn $name(&self, value_references: Vec<u32>) -> Result<Vec<$ty>, Status> {
            get(self.inst(), $cfn, value_references, $zero)
        }
    )*};
}

macro_rules! setters {
    ($($name:ident, $cfn:ident, $ty:ty;)*) => {$(
        fn $name(&self, value_references: Vec<u32>, values: Vec<$ty>) -> Status {
            status(unsafe {
                $cfn(self.inst().c, value_references.as_ptr(), value_references.len(), values.as_ptr(), values.len())
            })
        }
    )*};
}

/// The methods both interfaces have.
macro_rules! shared_methods {
    () => {
        fn set_debug_logging(&self, logging_on: bool, categories: Vec<String>) -> Status {
            let cats: Vec<CString> = categories.into_iter().filter_map(|s| CString::new(s).ok()).collect();
            let ptrs: Vec<*const c_char> = cats.iter().map(|s| s.as_ptr()).collect();
            status(unsafe { fmi3SetDebugLogging(self.inst().c, logging_on, ptrs.len(), ptrs.as_ptr()) })
        }

        fn enter_initialization_mode(&self, tolerance: Option<f64>, start_time: f64, stop_time: Option<f64>) -> Status {
            status(unsafe {
                fmi3EnterInitializationMode(
                    self.inst().c,
                    tolerance.is_some(),
                    tolerance.unwrap_or(0.0),
                    start_time,
                    stop_time.is_some(),
                    stop_time.unwrap_or(0.0),
                )
            })
        }

        fn exit_initialization_mode(&self) -> Status {
            status(unsafe { fmi3ExitInitializationMode(self.inst().c) })
        }

        fn enter_event_mode(&self) -> Status {
            status(unsafe { fmi3EnterEventMode(self.inst().c) })
        }

        fn update_discrete_states(&self) -> Result<DiscreteStatesInfo, Status> {
            let mut b = [false; 5];
            let mut next = 0.0;
            let [needed, terminate, nominals, values, defined] = &mut b;
            result(unsafe {
                fmi3UpdateDiscreteStates(self.inst().c, needed, terminate, nominals, values, defined, &mut next)
            })?;
            Ok(DiscreteStatesInfo {
                new_discrete_states_needed: b[0],
                terminate_simulation: b[1],
                nominals_of_continuous_states_changed: b[2],
                values_of_continuous_states_changed: b[3],
                next_event_time_defined: b[4],
                next_event_time: next,
            })
        }

        fn terminate(&self) -> Status {
            status(unsafe { fmi3Terminate(self.inst().c) })
        }

        fn reset(&self) -> Status {
            status(unsafe { fmi3Reset(self.inst().c) })
        }

        fn enter_configuration_mode(&self) -> Status {
            status(unsafe { fmi3EnterConfigurationMode(self.inst().c) })
        }

        fn exit_configuration_mode(&self) -> Status {
            status(unsafe { fmi3ExitConfigurationMode(self.inst().c) })
        }

        getters!(
            get_float32, fmi3GetFloat32, f32, 0.0;
            get_float64, fmi3GetFloat64, f64, 0.0;
            get_int8, fmi3GetInt8, i8, 0;
            get_int16, fmi3GetInt16, i16, 0;
            get_int32, fmi3GetInt32, i32, 0;
            get_int64, fmi3GetInt64, i64, 0;
            get_uint8, fmi3GetUInt8, u8, 0;
            get_uint16, fmi3GetUInt16, u16, 0;
            get_uint32, fmi3GetUInt32, u32, 0;
            get_uint64, fmi3GetUInt64, u64, 0;
            get_boolean, fmi3GetBoolean, bool, false;
        );

        fn get_string(&self, value_references: Vec<u32>) -> Result<Vec<String>, Status> {
            let strings = get(self.inst(), fmi3GetString, value_references, core::ptr::null())?;
            Ok(strings.into_iter().map(cstr).collect())
        }

        fn get_binary(&self, value_references: Vec<u32>) -> Result<Vec<Vec<u8>>, Status> {
            let n = value_references.len();
            let (mut sizes, mut ptrs) = (vec![0usize; n], vec![core::ptr::null::<u8>(); n]);
            result(unsafe {
                fmi3GetBinary(
                    self.inst().c,
                    value_references.as_ptr(),
                    n,
                    sizes.as_mut_ptr(),
                    ptrs.as_mut_ptr(),
                    n,
                )
            })?;
            Ok(ptrs
                .iter()
                .zip(&sizes)
                .map(|(p, s)| unsafe { core::slice::from_raw_parts(*p, *s) }.to_vec())
                .collect())
        }

        fn get_clock(&self, value_references: Vec<u32>) -> Result<Vec<bool>, Status> {
            let mut v = vec![false; value_references.len()];
            result(unsafe {
                fmi3GetClock(self.inst().c, value_references.as_ptr(), value_references.len(), v.as_mut_ptr())
            })?;
            Ok(v)
        }

        setters!(
            set_float32, fmi3SetFloat32, f32;
            set_float64, fmi3SetFloat64, f64;
            set_int8, fmi3SetInt8, i8;
            set_int16, fmi3SetInt16, i16;
            set_int32, fmi3SetInt32, i32;
            set_int64, fmi3SetInt64, i64;
            set_uint8, fmi3SetUInt8, u8;
            set_uint16, fmi3SetUInt16, u16;
            set_uint32, fmi3SetUInt32, u32;
            set_uint64, fmi3SetUInt64, u64;
            set_boolean, fmi3SetBoolean, bool;
        );

        fn set_string(&self, value_references: Vec<u32>, values: Vec<String>) -> Status {
            let cs: Vec<CString> = values.into_iter().map(|s| CString::new(s).unwrap_or_default()).collect();
            let ptrs: Vec<*const c_char> = cs.iter().map(|s| s.as_ptr()).collect();
            status(unsafe {
                fmi3SetString(self.inst().c, value_references.as_ptr(), value_references.len(), ptrs.as_ptr(), ptrs.len())
            })
        }

        fn set_binary(&self, value_references: Vec<u32>, values: Vec<Vec<u8>>) -> Status {
            let sizes: Vec<usize> = values.iter().map(Vec::len).collect();
            let ptrs: Vec<*const u8> = values.iter().map(|v| v.as_ptr()).collect();
            status(unsafe {
                fmi3SetBinary(
                    self.inst().c,
                    value_references.as_ptr(),
                    value_references.len(),
                    sizes.as_ptr(),
                    ptrs.as_ptr(),
                    ptrs.len(),
                )
            })
        }

        fn set_clock(&self, value_references: Vec<u32>, values: Vec<bool>) -> Status {
            status(unsafe { fmi3SetClock(self.inst().c, value_references.as_ptr(), value_references.len(), values.as_ptr()) })
        }

        fn get_number_of_variable_dependencies(&self, vr: u32) -> Result<u64, Status> {
            let mut n = 0usize;
            result(unsafe { fmi3GetNumberOfVariableDependencies(self.inst().c, vr, &mut n) })?;
            Ok(n as u64)
        }

        fn get_variable_dependencies(&self, dependent: u32) -> Result<Vec<VariableDependency>, Status> {
            let c = self.inst().c;
            let mut n = 0usize;
            result(unsafe { fmi3GetNumberOfVariableDependencies(c, dependent, &mut n) })?;
            let (mut elements, mut independents) = (vec![0usize; n], vec![0u32; n]);
            let (mut independent_elements, mut kinds) = (vec![0usize; n], vec![0 as c_int; n]);
            result(unsafe {
                fmi3GetVariableDependencies(
                    c,
                    dependent,
                    elements.as_mut_ptr(),
                    independents.as_mut_ptr(),
                    independent_elements.as_mut_ptr(),
                    kinds.as_mut_ptr(),
                    n,
                )
            })?;
            Ok((0..n)
                .map(|i| VariableDependency {
                    dependent_value_reference: dependent,
                    element_index_of_dependent: elements[i] as u32,
                    independent_value_reference: independents[i],
                    element_index_of_independent: independent_elements[i] as u32,
                    kind: dependency_kind(kinds[i]),
                })
                .collect())
        }

        fn get_fmu_state(&self) -> Result<Vec<u8>, Status> {
            fmu_state(self.inst().c)
        }

        fn set_fmu_state(&self, state: Vec<u8>) -> Status {
            set_fmu_state(self.inst(), state)
        }

        fn get_directional_derivative(&self, unknowns: Vec<u32>, knowns: Vec<u32>, seed: Vec<f64>) -> Result<Vec<f64>, Status> {
            let n = unknowns.len();
            derivative(self.inst(), fmi3GetDirectionalDerivative, (unknowns, knowns), seed, n)
        }

        fn get_adjoint_derivative(&self, unknowns: Vec<u32>, knowns: Vec<u32>, seed: Vec<f64>) -> Result<Vec<f64>, Status> {
            let n = knowns.len();
            derivative(self.inst(), fmi3GetAdjointDerivative, (unknowns, knowns), seed, n)
        }

        fn get_interval_decimal(&self, value_references: Vec<u32>) -> Result<Vec<(f64, IntervalQualifier)>, Status> {
            let n = value_references.len();
            let (mut intervals, mut qualifiers) = (vec![0.0; n], vec![0; n]);
            result(unsafe {
                fmi3GetIntervalDecimal(self.inst().c, value_references.as_ptr(), n, intervals.as_mut_ptr(), qualifiers.as_mut_ptr())
            })?;
            Ok(intervals.into_iter().zip(qualifiers.into_iter().map(qualifier)).collect())
        }

        fn get_interval_fraction(&self, value_references: Vec<u32>) -> Result<Vec<(IntervalFraction, IntervalQualifier)>, Status> {
            let n = value_references.len();
            let (mut counters, mut resolutions, mut qualifiers) = (vec![0; n], vec![0; n], vec![0; n]);
            result(unsafe {
                fmi3GetIntervalFraction(
                    self.inst().c,
                    value_references.as_ptr(),
                    n,
                    counters.as_mut_ptr(),
                    resolutions.as_mut_ptr(),
                    qualifiers.as_mut_ptr(),
                )
            })?;
            Ok(fractions(counters, resolutions).zip(qualifiers.into_iter().map(qualifier)).collect())
        }

        fn get_shift_decimal(&self, value_references: Vec<u32>) -> Result<Vec<f64>, Status> {
            let mut shifts = vec![0.0; value_references.len()];
            result(unsafe {
                fmi3GetShiftDecimal(self.inst().c, value_references.as_ptr(), value_references.len(), shifts.as_mut_ptr())
            })?;
            Ok(shifts)
        }

        fn get_shift_fraction(&self, value_references: Vec<u32>) -> Result<Vec<IntervalFraction>, Status> {
            let n = value_references.len();
            let (mut counters, mut resolutions) = (vec![0; n], vec![0; n]);
            result(unsafe {
                fmi3GetShiftFraction(self.inst().c, value_references.as_ptr(), n, counters.as_mut_ptr(), resolutions.as_mut_ptr())
            })?;
            Ok(fractions(counters, resolutions).collect())
        }

        fn set_interval_decimal(&self, value_references: Vec<u32>, intervals: Vec<f64>) -> Status {
            status(unsafe { fmi3SetIntervalDecimal(self.inst().c, value_references.as_ptr(), value_references.len(), intervals.as_ptr()) })
        }

        fn set_interval_fraction(&self, value_references: Vec<u32>, intervals: Vec<IntervalFraction>) -> Status {
            let (cs, rs): (Vec<u64>, Vec<u64>) = intervals.iter().map(|f| (f.counter, f.resolution)).unzip();
            status(unsafe {
                fmi3SetIntervalFraction(self.inst().c, value_references.as_ptr(), value_references.len(), cs.as_ptr(), rs.as_ptr())
            })
        }

        fn set_shift_decimal(&self, value_references: Vec<u32>, shifts: Vec<f64>) -> Status {
            status(unsafe { fmi3SetShiftDecimal(self.inst().c, value_references.as_ptr(), value_references.len(), shifts.as_ptr()) })
        }

        fn set_shift_fraction(&self, value_references: Vec<u32>, shifts: Vec<IntervalFraction>) -> Status {
            let (cs, rs): (Vec<u64>, Vec<u64>) = shifts.iter().map(|f| (f.counter, f.resolution)).unzip();
            status(unsafe {
                fmi3SetShiftFraction(self.inst().c, value_references.as_ptr(), value_references.len(), cs.as_ptr(), rs.as_ptr())
            })
        }

        fn evaluate_discrete_states(&self) -> Status {
            status(unsafe { fmi3EvaluateDiscreteStates(self.inst().c) })
        }

        fn enter_step_mode(&self) -> Status {
            status(unsafe { fmi3EnterStepMode(self.inst().c) })
        }

        fn get_output_derivatives(&self, requests: Vec<(u32, u32)>) -> Result<Vec<f64>, Status> {
            let (vrs, orders) = split_orders(requests);
            let mut values = vec![0.0; vrs.len()];
            result(unsafe {
                fmi3GetOutputDerivatives(self.inst().c, vrs.as_ptr(), vrs.len(), orders.as_ptr(), values.as_mut_ptr(), values.len())
            })?;
            Ok(values)
        }
    };
}

fn split_orders(requests: Vec<(u32, u32)>) -> (Vec<u32>, Vec<c_int>) {
    requests.into_iter().map(|(vr, order)| (vr, order as c_int)).unzip()
}

pub struct Me(Inst);

impl Me {
    fn inst(&self) -> &Inst {
        &self.0
    }
}

impl GuestModelExchangeInstance for Me {
    fn instantiate_model_exchange(
        instance_name: String,
        instantiation_token: String,
        _resource_path: String,
        _visible: bool,
        logging_on: bool,
    ) -> Option<ModelExchangeInstance> {
        let inst = instantiate(instance_name, &instantiation_token, logging_on, None)?;
        Some(ModelExchangeInstance::new(Me(inst)))
    }

    shared_methods!();

    fn enter_continuous_time_mode(&self) -> Status {
        status(unsafe { fmi3EnterContinuousTimeMode(self.inst().c) })
    }

    fn set_time(&self, time: f64) -> Status {
        status(unsafe { fmi3SetTime(self.inst().c, time) })
    }

    fn set_continuous_states(&self, continuous_states: Vec<f64>) -> Status {
        status(unsafe { fmi3SetContinuousStates(self.inst().c, continuous_states.as_ptr(), continuous_states.len()) })
    }

    fn get_continuous_state_derivatives(&self) -> Result<Vec<f64>, Status> {
        vector(self.inst(), fmi3GetContinuousStateDerivatives, unsafe {
            omc_fmu_n_states()
        })
    }

    fn get_event_indicators(&self) -> Result<Vec<f64>, Status> {
        vector(self.inst(), fmi3GetEventIndicators, unsafe {
            omc_fmu_n_event_indicators()
        })
    }

    fn get_continuous_states(&self) -> Result<Vec<f64>, Status> {
        vector(self.inst(), fmi3GetContinuousStates, unsafe { omc_fmu_n_states() })
    }

    fn get_nominals_of_continuous_states(&self) -> Result<Vec<f64>, Status> {
        vector(self.inst(), fmi3GetNominalsOfContinuousStates, unsafe {
            omc_fmu_n_states()
        })
    }

    fn get_number_of_event_indicators(&self) -> Result<u64, Status> {
        let mut n = 0usize;
        result(unsafe { fmi3GetNumberOfEventIndicators(self.inst().c, &mut n) })?;
        Ok(n as u64)
    }

    fn get_number_of_continuous_states(&self) -> Result<u64, Status> {
        let mut n = 0usize;
        result(unsafe { fmi3GetNumberOfContinuousStates(self.inst().c, &mut n) })?;
        Ok(n as u64)
    }

    fn completed_integrator_step(
        &self,
        no_set_fmu_state_prior_to_current_point: bool,
    ) -> Result<CompletedStepResult, Status> {
        let (mut enter, mut terminate) = (false, false);
        result(unsafe {
            fmi3CompletedIntegratorStep(
                self.inst().c,
                no_set_fmu_state_prior_to_current_point,
                &mut enter,
                &mut terminate,
            )
        })?;
        Ok(CompletedStepResult {
            enter_event_mode: enter,
            terminate_simulation: terminate,
        })
    }
}

pub struct Cs(Inst);

impl Cs {
    fn inst(&self) -> &Inst {
        &self.0
    }
}

impl GuestCoSimulationInstance for Cs {
    fn instantiate_co_simulation(
        instance_name: String,
        instantiation_token: String,
        _resource_path: String,
        _visible: bool,
        logging_on: bool,
        event_mode_used: bool,
        early_return_allowed: bool,
        _required_intermediate_variables: Vec<u32>,
    ) -> Option<CoSimulationInstance> {
        let kind = Some((event_mode_used, early_return_allowed));
        let inst = instantiate(instance_name, &instantiation_token, logging_on, kind)?;
        Some(CoSimulationInstance::new(Cs(inst)))
    }

    shared_methods!();

    fn set_input_derivatives(&self, requests: Vec<(u32, u32)>, values: Vec<f64>) -> Status {
        let (vrs, orders) = split_orders(requests);
        if values.len() != vrs.len() {
            return Status::Error;
        }
        status(unsafe {
            omc_fmu_set_input_derivatives(self.inst().c, vrs.as_ptr(), vrs.len(), orders.as_ptr(), values.as_ptr())
        })
    }

    fn do_step(
        &self,
        current_communication_point: f64,
        communication_step_size: f64,
        no_set_fmu_state_prior_to_current_point: bool,
    ) -> Result<DoStepResult, Status> {
        let (mut event, mut terminate, mut early, mut last) = (false, false, false, 0.0);
        result(unsafe {
            fmi3DoStep(
                self.inst().c,
                current_communication_point,
                communication_step_size,
                no_set_fmu_state_prior_to_current_point,
                &mut event,
                &mut terminate,
                &mut early,
                &mut last,
            )
        })?;
        Ok(DoStepResult {
            last_successful_time: last,
            event_handling_needed: event,
            terminate_simulation: terminate,
            early_return: early,
        })
    }
}

struct Fmu;

impl CommonGuest for Fmu {
    fn get_version() -> String {
        "3.0".to_string()
    }
}

impl MeGuest for Fmu {
    type ModelExchangeInstance = Me;
}

impl CsGuest for Fmu {
    type CoSimulationInstance = Cs;
}

export!(Fmu);
