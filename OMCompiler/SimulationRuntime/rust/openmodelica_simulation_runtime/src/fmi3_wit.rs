//! The FMI 3.0 C API of [`super`] as the fmi-ls-wasm component interfaces: a
//! wasm FMU of the C+Rust runtime.

use core::ffi::{c_char, c_int, c_void};
use std::ffi::CString;

use openmodelica_fmi3_wasm::fmi_types as ft;

use super::*;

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

fn status(c: c_int) -> Status {
    match c {
        0 => Status::Ok,
        1 => Status::Warning,
        2 => Status::Discard,
        4 => Status::Fatal,
        _ => Status::Error,
    }
}

fn wit_status(s: ft::Status) -> Status {
    status(code(s))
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
}

impl Drop for Inst {
    fn drop(&mut self) {
        unsafe {
            omc_fmi3FreeInstance(self.c);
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
            None => omc_fmi3InstantiateModelExchange(
                name.as_ptr(),
                token.as_ptr(),
                resources.as_ptr(),
                false,
                logging_on,
                env as *mut c_void,
                Some(log_message),
            ),
            Some((event_mode_used, early_return_allowed)) => omc_fmi3InstantiateCoSimulation(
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
                Some(log_message),
                core::ptr::null_mut(),
            ),
        }
    };
    if c.is_null() {
        unsafe { drop(Box::from_raw(env)) };
        return None;
    }
    Some(Inst { c, env })
}

/// What a getter of `vrs` gives, checked as the C API checks it.
fn get<T>(
    inst: &Inst,
    func: &str,
    mask: u32,
    f: impl FnOnce(&Component, Vec<u32>) -> Result<Vec<T>, ft::Status>,
    vrs: Vec<u32>,
) -> Result<Vec<T>, Status> {
    let Some(c) = in_state(inst.c, func, mask) else {
        return Err(Status::Error);
    };
    if vrs.is_empty() {
        return Ok(Vec::new());
    }
    f(&c, vrs).map_err(wit_status)
}

fn interval_fraction(f: ft::IntervalFraction) -> IntervalFraction {
    IntervalFraction {
        counter: f.counter,
        resolution: f.resolution,
    }
}

fn qualifier(q: ft::IntervalQualifier) -> IntervalQualifier {
    match q {
        ft::IntervalQualifier::IntervalNotYetKnown => IntervalQualifier::IntervalNotYetKnown,
        ft::IntervalQualifier::IntervalUnchanged => IntervalQualifier::IntervalUnchanged,
        ft::IntervalQualifier::IntervalChanged => IntervalQualifier::IntervalChanged,
    }
}

/// `fmi3DependencyKind`.
fn dependency_kind(k: u8) -> DependencyKind {
    match k {
        1 => DependencyKind::Constant,
        2 => DependencyKind::Fixed,
        3 => DependencyKind::Tunable,
        4 => DependencyKind::Discrete,
        _ => DependencyKind::Dependent,
    }
}

macro_rules! getters {
    ($($name:ident, $cname:literal, $method:ident, $ty:ty;)*) => {$(
        fn $name(&self, value_references: Vec<u32>) -> Result<Vec<$ty>, Status> {
            get(self.inst(), $cname, st::GET, |c, v| c.n.inst.$method(v), value_references)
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
            status(unsafe { omc_fmi3SetDebugLogging(self.inst().c, logging_on, ptrs.len(), ptrs.as_ptr()) })
        }

        fn enter_initialization_mode(&self, tolerance: Option<f64>, start_time: f64, stop_time: Option<f64>) -> Status {
            status(unsafe {
                omc_fmi3EnterInitializationMode(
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
            status(unsafe { omc_fmi3ExitInitializationMode(self.inst().c) })
        }

        fn enter_event_mode(&self) -> Status {
            status(unsafe { omc_fmi3EnterEventMode(self.inst().c) })
        }

        fn update_discrete_states(&self) -> Result<DiscreteStatesInfo, Status> {
            let mut b = [false; 5];
            let mut next = 0.0;
            let [needed, terminate, nominals, values, defined] = &mut b;
            result(unsafe {
                omc_fmi3UpdateDiscreteStates(self.inst().c, needed, terminate, nominals, values, defined, &mut next)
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
            status(unsafe { omc_fmi3Terminate(self.inst().c) })
        }

        fn reset(&self) -> Status {
            status(unsafe { omc_fmi3Reset(self.inst().c) })
        }

        fn enter_configuration_mode(&self) -> Status {
            status(unsafe { omc_fmi3EnterConfigurationMode(self.inst().c) })
        }

        fn exit_configuration_mode(&self) -> Status {
            status(unsafe { omc_fmi3ExitConfigurationMode(self.inst().c) })
        }

        getters!(
            get_float32, "fmi3GetFloat32", get_float32, f32;
            get_float64, "fmi3GetFloat64", get_float64, f64;
            get_int8, "fmi3GetInt8", get_int8, i8;
            get_int16, "fmi3GetInt16", get_int16, i16;
            get_int32, "fmi3GetInt32", get_int32, i32;
            get_int64, "fmi3GetInt64", get_int64, i64;
            get_uint8, "fmi3GetUInt8", get_uint8, u8;
            get_uint16, "fmi3GetUInt16", get_uint16, u16;
            get_uint32, "fmi3GetUInt32", get_uint32, u32;
            get_uint64, "fmi3GetUInt64", get_uint64, u64;
            get_boolean, "fmi3GetBoolean", get_boolean, bool;
            get_string, "fmi3GetString", get_string, String;
        );

        fn get_binary(&self, value_references: Vec<u32>) -> Result<Vec<Vec<u8>>, Status> {
            let n = value_references.len();
            let (mut sizes, mut ptrs) = (vec![0usize; n], vec![core::ptr::null::<u8>(); n]);
            result(unsafe {
                omc_fmi3GetBinary(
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
                omc_fmi3GetClock(self.inst().c, value_references.as_ptr(), value_references.len(), v.as_mut_ptr())
            })?;
            Ok(v)
        }

        setters!(
            set_float32, omc_fmi3SetFloat32, f32;
            set_float64, omc_fmi3SetFloat64, f64;
            set_int8, omc_fmi3SetInt8, i8;
            set_int16, omc_fmi3SetInt16, i16;
            set_int32, omc_fmi3SetInt32, i32;
            set_int64, omc_fmi3SetInt64, i64;
            set_uint8, omc_fmi3SetUInt8, u8;
            set_uint16, omc_fmi3SetUInt16, u16;
            set_uint32, omc_fmi3SetUInt32, u32;
            set_uint64, omc_fmi3SetUInt64, u64;
            set_boolean, omc_fmi3SetBoolean, bool;
        );

        fn set_string(&self, value_references: Vec<u32>, values: Vec<String>) -> Status {
            let cs: Vec<CString> = values.into_iter().map(|s| CString::new(s).unwrap_or_default()).collect();
            let ptrs: Vec<*const c_char> = cs.iter().map(|s| s.as_ptr()).collect();
            status(unsafe {
                omc_fmi3SetString(self.inst().c, value_references.as_ptr(), value_references.len(), ptrs.as_ptr(), ptrs.len())
            })
        }

        fn set_binary(&self, value_references: Vec<u32>, values: Vec<Vec<u8>>) -> Status {
            let sizes: Vec<usize> = values.iter().map(Vec::len).collect();
            let ptrs: Vec<*const u8> = values.iter().map(|v| v.as_ptr()).collect();
            status(unsafe {
                omc_fmi3SetBinary(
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
            status(unsafe { omc_fmi3SetClock(self.inst().c, value_references.as_ptr(), value_references.len(), values.as_ptr()) })
        }

        fn get_number_of_variable_dependencies(&self, vr: u32) -> Result<u64, Status> {
            let mut n = 0usize;
            result(unsafe { omc_fmi3GetNumberOfVariableDependencies(self.inst().c, vr, &mut n) })?;
            Ok(n as u64)
        }

        fn get_variable_dependencies(&self, dependent: u32) -> Result<Vec<VariableDependency>, Status> {
            let Some(c) = in_state(self.inst().c, "fmi3GetVariableDependencies", st::GET) else {
                return Err(Status::Error);
            };
            let deps = c.n.inst.get_variable_dependencies(dependent).map_err(wit_status)?;
            Ok(deps
                .into_iter()
                .map(|d| VariableDependency {
                    dependent_value_reference: d.dependent,
                    element_index_of_dependent: d.element as u32,
                    independent_value_reference: d.independent,
                    element_index_of_independent: 0,
                    kind: dependency_kind(d.kind),
                })
                .collect())
        }

        fn get_fmu_state(&self) -> Result<Vec<u8>, Status> {
            let mut state = core::ptr::null_mut();
            result(unsafe { omc_fmi3GetFMUState(self.inst().c, &mut state) })?;
            let bytes = unsafe { (*(state as *const Vec<u8>)).clone() };
            unsafe { omc_fmi3FreeFMUState(self.inst().c, &mut state) };
            Ok(bytes)
        }

        /// A mode with [`openmodelica_fmi_state_machine::FOLLOW`] is the one the
        /// importer's own state machine is in afterwards (0: no change).
        fn set_fmu_state(&self, state: Vec<u8>) -> Status {
            use openmodelica_fmi_state_machine::FOLLOW;
            match state.split_first_chunk::<4>().map(|(m, b)| (u32::from_le_bytes(*m), b)) {
                Some((mode, bytes)) if mode & FOLLOW != 0 => {
                    status(unsafe { set_fmu_state_as(self.inst().c, bytes, mode & !FOLLOW) })
                }
                _ => {
                    let mut boxed = Box::into_raw(Box::new(state)) as *mut c_void;
                    let r = unsafe { omc_fmi3SetFMUState(self.inst().c, boxed) };
                    unsafe { omc_fmi3FreeFMUState(self.inst().c, &mut boxed) };
                    status(r)
                }
            }
        }

        fn get_directional_derivative(&self, unknowns: Vec<u32>, knowns: Vec<u32>, seed: Vec<f64>) -> Result<Vec<f64>, Status> {
            get(self.inst(), "fmi3GetDirectionalDerivative", st::DERIVATIVE, |c, u| c.n.inst.get_directional_derivative(u, knowns, seed), unknowns)
        }

        fn get_adjoint_derivative(&self, unknowns: Vec<u32>, knowns: Vec<u32>, seed: Vec<f64>) -> Result<Vec<f64>, Status> {
            get(self.inst(), "fmi3GetAdjointDerivative", st::DERIVATIVE, |c, u| c.n.inst.get_adjoint_derivative(u, knowns, seed), unknowns)
        }

        fn get_interval_decimal(&self, value_references: Vec<u32>) -> Result<Vec<(f64, IntervalQualifier)>, Status> {
            let v = get(self.inst(), "fmi3GetIntervalDecimal", st::GET_INTERVAL, |c, v| c.n.inst.get_interval_decimal(v), value_references)?;
            Ok(v.into_iter().map(|(d, q)| (d, qualifier(q))).collect())
        }

        fn get_interval_fraction(&self, value_references: Vec<u32>) -> Result<Vec<(IntervalFraction, IntervalQualifier)>, Status> {
            let v = get(self.inst(), "fmi3GetIntervalFraction", st::GET_INTERVAL, |c, v| c.n.inst.get_interval_fraction(v), value_references)?;
            Ok(v.into_iter().map(|(f, q)| (interval_fraction(f), qualifier(q))).collect())
        }

        fn get_shift_decimal(&self, value_references: Vec<u32>) -> Result<Vec<f64>, Status> {
            get(self.inst(), "fmi3GetShiftDecimal", st::INIT, |c, v| c.n.inst.get_shift_decimal(v), value_references)
        }

        fn get_shift_fraction(&self, value_references: Vec<u32>) -> Result<Vec<IntervalFraction>, Status> {
            let v = get(self.inst(), "fmi3GetShiftFraction", st::INIT, |c, v| c.n.inst.get_shift_fraction(v), value_references)?;
            Ok(v.into_iter().map(interval_fraction).collect())
        }

        fn set_interval_decimal(&self, value_references: Vec<u32>, intervals: Vec<f64>) -> Status {
            status(unsafe { omc_fmi3SetIntervalDecimal(self.inst().c, value_references.as_ptr(), value_references.len(), intervals.as_ptr()) })
        }

        fn set_interval_fraction(&self, value_references: Vec<u32>, intervals: Vec<IntervalFraction>) -> Status {
            let (cs, rs): (Vec<u64>, Vec<u64>) = intervals.iter().map(|f| (f.counter, f.resolution)).unzip();
            status(unsafe {
                omc_fmi3SetIntervalFraction(self.inst().c, value_references.as_ptr(), value_references.len(), cs.as_ptr(), rs.as_ptr())
            })
        }

        fn set_shift_decimal(&self, value_references: Vec<u32>, shifts: Vec<f64>) -> Status {
            status(unsafe { omc_fmi3SetShiftDecimal(self.inst().c, value_references.as_ptr(), value_references.len(), shifts.as_ptr()) })
        }

        fn set_shift_fraction(&self, value_references: Vec<u32>, shifts: Vec<IntervalFraction>) -> Status {
            let (cs, rs): (Vec<u64>, Vec<u64>) = shifts.iter().map(|f| (f.counter, f.resolution)).unzip();
            status(unsafe {
                omc_fmi3SetShiftFraction(self.inst().c, value_references.as_ptr(), value_references.len(), cs.as_ptr(), rs.as_ptr())
            })
        }

        fn evaluate_discrete_states(&self) -> Status {
            status(unsafe { omc_fmi3EvaluateDiscreteStates(self.inst().c) })
        }

        fn enter_step_mode(&self) -> Status {
            status(unsafe { omc_fmi3EnterStepMode(self.inst().c) })
        }

        fn get_output_derivatives(&self, requests: Vec<(u32, u32)>) -> Result<Vec<f64>, Status> {
            let Some(c) = in_state(self.inst().c, "fmi3GetOutputDerivatives", st::GET_OUTPUT_DERIVATIVES) else {
                return Err(Status::Error);
            };
            c.n.inst.get_output_derivatives(requests).map_err(wit_status)
        }
    };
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
        status(unsafe { omc_fmi3EnterContinuousTimeMode(self.inst().c) })
    }

    fn set_time(&self, time: f64) -> Status {
        status(unsafe { omc_fmi3SetTime(self.inst().c, time) })
    }

    fn set_continuous_states(&self, continuous_states: Vec<f64>) -> Status {
        status(unsafe {
            omc_fmi3SetContinuousStates(self.inst().c, continuous_states.as_ptr(), continuous_states.len())
        })
    }

    fn get_continuous_state_derivatives(&self) -> Result<Vec<f64>, Status> {
        me_vector(self.inst(), "fmi3GetContinuousStateDerivatives", |c| {
            c.n.inst.get_continuous_state_derivatives()
        })
    }

    fn get_event_indicators(&self) -> Result<Vec<f64>, Status> {
        me_vector(self.inst(), "fmi3GetEventIndicators", |c| {
            c.n.inst.get_event_indicators()
        })
    }

    fn get_continuous_states(&self) -> Result<Vec<f64>, Status> {
        me_vector(self.inst(), "fmi3GetContinuousStates", |c| {
            c.n.inst.get_continuous_states()
        })
    }

    fn get_nominals_of_continuous_states(&self) -> Result<Vec<f64>, Status> {
        me_vector(self.inst(), "fmi3GetNominalsOfContinuousStates", |c| {
            c.n.inst.get_nominals_of_continuous_states()
        })
    }

    fn get_number_of_event_indicators(&self) -> Result<u64, Status> {
        let mut n = 0usize;
        result(unsafe { omc_fmi3GetNumberOfEventIndicators(self.inst().c, &mut n) })?;
        Ok(n as u64)
    }

    fn get_number_of_continuous_states(&self) -> Result<u64, Status> {
        let mut n = 0usize;
        result(unsafe { omc_fmi3GetNumberOfContinuousStates(self.inst().c, &mut n) })?;
        Ok(n as u64)
    }

    fn completed_integrator_step(
        &self,
        no_set_fmu_state_prior_to_current_point: bool,
    ) -> Result<CompletedStepResult, Status> {
        let (mut enter, mut terminate) = (false, false);
        result(unsafe {
            omc_fmi3CompletedIntegratorStep(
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

fn me_vector(
    inst: &Inst,
    func: &str,
    f: impl FnOnce(&Component) -> Result<Vec<f64>, ft::Status>,
) -> Result<Vec<f64>, Status> {
    let Some(c) = in_state_me(inst.c, func, st::ME_INSPECT) else {
        return Err(Status::Error);
    };
    f(&c).map_err(wit_status)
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
        let Some(c) = in_state(self.inst().c, "fmi3SetInputDerivatives", st::SET_REAL) else {
            return Status::Error;
        };
        wit_status(c.n.inst.set_input_derivatives(requests, values))
    }

    fn do_step(
        &self,
        current_communication_point: f64,
        communication_step_size: f64,
        no_set_fmu_state_prior_to_current_point: bool,
    ) -> Result<DoStepResult, Status> {
        let (mut event, mut terminate, mut early, mut last) = (false, false, false, 0.0);
        result(unsafe {
            omc_fmi3DoStep(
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

/// The model's entry for a simulation run, which an FMU never makes.
#[unsafe(no_mangle)]
pub extern "C" fn omc_model_session_start(
    _: c_int,
    _: *mut *mut c_char,
    _: *mut c_void,
    _: c_int,
    _: c_int,
    _: *mut c_void,
    _: *mut c_void,
) -> c_int {
    1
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

/// `external "C"` functions served from a platform library: the native stub's
/// `omc_native_call`, over `om:ext/native`. The stub's arrays are bare pointers,
/// so only scalars, Strings and records cross.
mod natives {
    use std::alloc::{Layout, dealloc};
    use std::cell::RefCell;

    use openmodelica_ext_native_marshal::{self as marshal, Guest, Table, Ty, Value};

    unsafe extern "C" {
        /// `om:ext/native.call` in the canonical ABI, from the bridge module the
        /// export links beside the model.
        fn omc_ext_native_call_raw(index: u32, args: *const Wire, n: u32, ret: *mut Ret);
        fn malloc(n: usize) -> *mut u8;
        fn free(p: *mut u8);
    }

    /// One `value`: a `u8` case, then the payload at offset 8.
    #[repr(C, align(8))]
    struct Wire {
        case: u8,
        payload: u64,
    }

    /// `result<list<value>, string>`.
    #[repr(C, align(4))]
    struct Ret {
        case: u8,
        ptr: u32,
        len: u32,
    }

    struct Memory;

    impl Guest for Memory {
        fn load_i32(&self, addr: u32) -> i32 {
            unsafe { (addr as *const i32).read_unaligned() }
        }
        fn load_f64(&self, addr: u32) -> f64 {
            unsafe { (addr as *const f64).read_unaligned() }
        }
        fn store_i32(&mut self, addr: u32, v: i32) {
            unsafe { (addr as *mut i32).write_unaligned(v) }
        }
        fn store_f64(&mut self, addr: u32, v: f64) {
            unsafe { (addr as *mut f64).write_unaligned(v) }
        }
        fn read(&self, addr: u32, len: u32) -> Vec<u8> {
            unsafe { core::slice::from_raw_parts(addr as *const u8, len as usize) }.to_vec()
        }
        fn write(&mut self, addr: u32, bytes: &[u8]) {
            unsafe { core::ptr::copy_nonoverlapping(bytes.as_ptr(), addr as *mut u8, bytes.len()) }
        }
        fn str_len(&self, handle: u32) -> u32 {
            unsafe { libc_strlen(handle as *const u8) as u32 }
        }
        fn str_data(&self, handle: u32) -> u32 {
            handle
        }
        fn array_total(&self, _: u32) -> u32 {
            0
        }
        fn array_data(&self, handle: u32) -> u32 {
            handle
        }
        fn array_dims(&self, _: u32) -> Vec<u32> {
            Vec::new()
        }
        fn alloc(&mut self, len: u32) -> u32 {
            unsafe { malloc(len.max(1) as usize) as u32 }
        }
        fn free(&mut self, addr: u32) {
            unsafe { free(addr as *mut u8) }
        }
    }

    unsafe fn libc_strlen(p: *const u8) -> usize {
        let mut n = 0;
        while unsafe { *p.add(n) } != 0 {
            n += 1;
        }
        n
    }

    struct State {
        table: Option<(u32, Table)>,
        /// What the previous call handed the stub, which copied it out before
        /// making this one.
        scratch: Vec<u32>,
    }

    thread_local! {
        static STATE: RefCell<State> = const { RefCell::new(State { table: None, scratch: Vec::new() }) };
    }

    /// A C string the stub raises with `ModelicaError`.
    fn message(msg: &str) -> u32 {
        let mut mem = Memory;
        let p = mem.alloc(msg.len() as u32 + 1);
        mem.write(p, msg.as_bytes());
        mem.write(p + msg.len() as u32, &[0]);
        p
    }

    fn to_wire(v: &Value, owned: &mut Vec<Vec<u8>>) -> Wire {
        let mut buffer = |bytes: &[u8]| {
            owned.push(bytes.to_vec());
            let b = owned.last().unwrap();
            b.as_ptr() as u32 as u64 | (b.len() as u64) << 32
        };
        match v {
            Value::Int(i) => Wire {
                case: 0,
                payload: *i as u32 as u64,
            },
            Value::Real(r) => Wire {
                case: 1,
                payload: r.to_bits(),
            },
            Value::Str(s) => Wire {
                case: 2,
                payload: buffer(s.as_bytes()),
            },
            Value::Bytes(b) => Wire {
                case: 3,
                payload: buffer(b),
            },
            Value::Handle(h) => Wire {
                case: 4,
                payload: *h as u64,
            },
            Value::Addr(_) => Wire { case: 3, payload: 0 },
        }
    }

    /// Take a buffer the host allocated with `cabi_realloc`.
    unsafe fn take(ptr: u32, len: u32, align: usize, size: usize) -> Vec<u8> {
        let bytes = unsafe { core::slice::from_raw_parts(ptr as *const u8, len as usize * size) }.to_vec();
        if len > 0 {
            unsafe {
                dealloc(
                    ptr as *mut u8,
                    Layout::from_size_align_unchecked(len as usize * size, align),
                )
            };
        }
        bytes
    }

    fn from_wire(w: &[u8]) -> Value {
        let payload = u64::from_le_bytes(w[8..16].try_into().unwrap());
        let (ptr, len) = (payload as u32, (payload >> 32) as u32);
        match w[0] {
            0 => Value::Int(payload as u32 as i32),
            1 => Value::Real(f64::from_bits(payload)),
            2 => Value::Str(String::from_utf8_lossy(&unsafe { take(ptr, len, 1, 1) }).into_owned()),
            3 => Value::Bytes(unsafe { take(ptr, len, 1, 1) }),
            _ => Value::Handle(payload as u32),
        }
    }

    fn call(index: u32, frame: u32, table: u32, table_len: u32) -> Result<(), String> {
        if index == marshal::USERTAB {
            return Err("a wasm FMU cannot read a table from the `usertab` of a platform library".to_string());
        }
        STATE.with(|state| {
            let mut state = state.borrow_mut();
            let mut mem = Memory;
            for p in state.scratch.drain(..) {
                mem.free(p);
            }
            if state.table.as_ref().is_none_or(|(at, _)| *at != table) {
                let text = mem.read(table, table_len);
                state.table = Some((table, marshal::parse(core::str::from_utf8(&text).unwrap_or(""))?));
            }
            let State { table, scratch } = &mut *state;
            let sig = table
                .as_ref()
                .and_then(|(_, t)| t.fns.get(index as usize))
                .ok_or("native externals: the stub names a function the table does not have")?;
            if sig
                .args
                .iter()
                .any(|a| matches!(a.ty, Ty::Array(_) | Ty::RecordArray(_)))
            {
                return Err(format!(
                    "native externals: `{}` takes an array, which a wasm FMU cannot pass to a platform library",
                    sig.name
                ));
            }
            let args = marshal::gather(sig, frame, &mem)?;
            let mut owned = Vec::new();
            let wire: Vec<Wire> = args.iter().map(|v| to_wire(v, &mut owned)).collect();
            let mut ret = Ret {
                case: 0,
                ptr: 0,
                len: 0,
            };
            unsafe { omc_ext_native_call_raw(index, wire.as_ptr(), wire.len() as u32, &mut ret) };
            if ret.case != 0 {
                let msg = unsafe { take(ret.ptr, ret.len, 1, 1) };
                return Err(String::from_utf8_lossy(&msg).into_owned());
            }
            let list = unsafe { take(ret.ptr, ret.len, 8, 16) };
            let results: Vec<Value> = list.chunks_exact(16).map(from_wire).collect();
            marshal::scatter(sig, frame, &results, &mut mem, scratch)
        })
    }

    /// The native stub's call: 0, or the message of the error the call raised.
    #[unsafe(no_mangle)]
    pub extern "C" fn omc_native_call(index: u32, frame: u32, table: u32, table_len: u32) -> u32 {
        match call(index, frame, table, table_len) {
            Ok(()) => 0,
            Err(e) => message(&e),
        }
    }
}
