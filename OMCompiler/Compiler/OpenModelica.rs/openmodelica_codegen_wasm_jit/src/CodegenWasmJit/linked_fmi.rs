//! The FMI 3.0 masters over an unzipped export this omc links itself
//! ([`openmodelica_wasm_jit::c_fmu_host`]): the FMU runtime's C API, every
//! pointer an offset into the one linear memory the model and the runtime share.

use openmodelica_fmi::VarType;
use openmodelica_fmi_driver::api::{
    CompletedStep, DiscreteStates, DoStep, Fmi3, Fmi3CoSimulation, Fmi3ModelExchange, Status,
};
use openmodelica_fmi_driver::{Error, Result};
use openmodelica_wasm_jit::c_fmu_host::FmuHost;
use openmodelica_wasm_jit::dylink_engine::Library;
use wasmtime::TypedFunc;

type Vector = TypedFunc<(u32, u32, u32), i32>;
type Values = TypedFunc<(u32, u32, u32, u32, u32), i32>;

pub struct LinkedInstance {
    fmu: FmuHost,
    /// The `fmi3Instance`.
    c: u32,
    /// Scratch big enough for the widest array a call passes, grown as needed.
    scratch: (u32, u32),
    hot: Hot,
    numeric: std::collections::HashMap<&'static str, Values>,
}

/// The entry points a master calls per step or per evaluation.
struct Hot {
    set_time: TypedFunc<(u32, f64), i32>,
    set_states: Vector,
    get_states: Vector,
    get_derivatives: Vector,
    get_indicators: Vector,
    completed_step: TypedFunc<(u32, i32, u32, u32), i32>,
    do_step: TypedFunc<(u32, f64, f64, i32, u32, u32, u32, u32), i32>,
}

fn load_err(call: &'static str) -> impl Fn(String) -> Error {
    move |e| Error::Load(format!("{call}: {e}"))
}

fn status(call: &'static str, raw: i32) -> Result<()> {
    openmodelica_fmi_driver::api::check(call, raw)
}

impl LinkedInstance {
    /// Link the model and instantiate one of its two interfaces; `cs` holds
    /// Co-Simulation's event mode.
    #[allow(clippy::too_many_arguments)]
    pub fn instantiate(
        model: &[u8],
        libs: Vec<Library>,
        env: Vec<String>,
        natives: Option<&str>,
        root: &str,
        name: &str,
        token: &str,
        logging_on: bool,
        cs: Option<bool>,
    ) -> Result<LinkedInstance> {
        let fmu = FmuHost::load(model, libs, root, env, natives).map_err(Error::Load)?;
        let e = load_err("artifact");
        let hot = Hot {
            set_time: fmu.typed("omc_fmi3SetTime").map_err(&e)?,
            set_states: fmu.typed("omc_fmi3SetContinuousStates").map_err(&e)?,
            get_states: fmu.typed("omc_fmi3GetContinuousStates").map_err(&e)?,
            get_derivatives: fmu.typed("omc_fmi3GetContinuousStateDerivatives").map_err(&e)?,
            get_indicators: fmu.typed("omc_fmi3GetEventIndicators").map_err(&e)?,
            completed_step: fmu.typed("omc_fmi3CompletedIntegratorStep").map_err(&e)?,
            do_step: fmu.typed("omc_fmi3DoStep").map_err(&e)?,
        };
        let mut inst = LinkedInstance {
            fmu,
            c: 0,
            scratch: (0, 0),
            hot,
            numeric: Default::default(),
        };
        let name = inst.c_string(name)?;
        let token = inst.c_string(token)?;
        let resources = inst.c_string(root)?;
        let logger = inst.fmu.logger();
        let (call, c) = match cs {
            None => {
                let f = inst
                    .fmu
                    .typed::<(u32, u32, u32, i32, i32, u32, u32), u32>("omc_fmi3InstantiateModelExchange")
                    .map_err(&e)?;
                let c = inst
                    .fmu
                    .call(&f, (name, token, resources, 0, logging_on as i32, 0, logger))
                    .map_err(load_err("fmi3InstantiateModelExchange"))?;
                ("fmi3InstantiateModelExchange", c)
            }
            Some(event_mode) => {
                let f = inst
                    .fmu
                    .typed::<(u32, u32, u32, i32, i32, i32, i32, u32, u32, u32, u32, u32), u32>(
                        "omc_fmi3InstantiateCoSimulation",
                    )
                    .map_err(&e)?;
                let em = event_mode as i32;
                let c = inst
                    .fmu
                    .call(
                        &f,
                        (name, token, resources, 0, logging_on as i32, em, em, 0, 0, 0, logger, 0),
                    )
                    .map_err(load_err("fmi3InstantiateCoSimulation"))?;
                ("fmi3InstantiateCoSimulation", c)
            }
        };
        if c == 0 {
            return Err(Error::Instantiate {
                call,
                log: inst.take_log(),
            });
        }
        inst.c = c;
        Ok(inst)
    }

    /// What the FMU printed: its simulation log, which C's FMU sends to the
    /// importer's stdout.
    pub fn output(&mut self) -> String {
        self.fmu.output()
    }

    fn c_string(&mut self, s: &str) -> Result<u32> {
        let p = self.fmu.alloc(s.len() as u32 + 1).map_err(load_err("malloc"))?;
        let mut bytes = s.as_bytes().to_vec();
        bytes.push(0);
        self.fmu.write(p, &bytes).map_err(load_err("artifact"))?;
        Ok(p)
    }

    /// Scratch of at least `bytes`, reused between calls.
    fn scratch(&mut self, bytes: u32) -> Result<u32> {
        if self.scratch.1 < bytes {
            let n = bytes.max(256);
            let p = self.fmu.alloc(n).map_err(load_err("malloc"))?;
            self.scratch = (p, n);
        }
        Ok(self.scratch.0)
    }

    fn write(&mut self, at: u32, bytes: &[u8], call: &'static str) -> Result<()> {
        self.fmu.write(at, bytes).map_err(load_err(call))
    }

    fn read(&self, at: u32, out: &mut [u8], call: &'static str) -> Result<()> {
        self.fmu.read(at, out).map_err(load_err(call))
    }

    fn read_f64s(&self, at: u32, out: &mut [f64], call: &'static str) -> Result<()> {
        let mut raw = vec![0u8; out.len() * 8];
        self.read(at, &mut raw, call)?;
        for (o, b) in out.iter_mut().zip(raw.chunks_exact(8)) {
            *o = f64::from_le_bytes(b.try_into().unwrap());
        }
        Ok(())
    }

    fn write_f64s(&mut self, at: u32, values: &[f64], call: &'static str) -> Result<()> {
        let raw: Vec<u8> = values.iter().flat_map(|v| v.to_le_bytes()).collect();
        self.write(at, &raw, call)
    }

    fn flags<const N: usize>(&self, at: u32, call: &'static str) -> Result<[bool; N]> {
        let mut raw = [0u8; N];
        self.read(at, &mut raw, call)?;
        Ok(raw.map(|b| b != 0))
    }

    /// `vrs` and a values buffer, back to back in one scratch block.
    fn vrs_and_values(&mut self, vrs: &[u32], value_bytes: usize, call: &'static str) -> Result<(u32, u32)> {
        let vr_bytes = vrs.len() * 4;
        let base = self.scratch((vr_bytes + value_bytes) as u32 + 16)?;
        let raw: Vec<u8> = vrs.iter().flat_map(|v| v.to_le_bytes()).collect();
        self.write(base, &raw, call)?;
        Ok((base, (base + vr_bytes as u32 + 7) & !7))
    }

    fn nullary(&mut self, name: &'static str, call: &'static str) -> Result<()> {
        let f = self.fmu.typed::<u32, i32>(name).map_err(load_err(call))?;
        let raw = self.fmu.call(&f, self.c).map_err(load_err(call))?;
        status(call, raw)
    }

    fn values(&mut self, name: &'static str, call: &'static str, args: (u32, u32, u32, u32)) -> Result<()> {
        if !self.numeric.contains_key(name) {
            let f = self.fmu.typed(name).map_err(load_err(call))?;
            self.numeric.insert(name, f);
        }
        let f = self.numeric[name].clone();
        let raw = self
            .fmu
            .call(&f, (self.c, args.0, args.1, args.2, args.3))
            .map_err(load_err(call))?;
        status(call, raw)
    }

    fn get_vector(&mut self, f: fn(&Hot) -> &Vector, call: &'static str, out: &mut [f64]) -> Result<()> {
        let p = self.scratch(out.len() as u32 * 8 + 16)?;
        let func = f(&self.hot).clone();
        let raw = self
            .fmu
            .call(&func, (self.c, p, out.len() as u32))
            .map_err(load_err(call))?;
        status(call, raw)?;
        self.read_f64s(p, out, call)
    }

    fn get_count(&mut self, name: &'static str, call: &'static str) -> Result<usize> {
        let p = self.scratch(16)?;
        let f = self.fmu.typed::<(u32, u32), i32>(name).map_err(load_err(call))?;
        let raw = self.fmu.call(&f, (self.c, p)).map_err(load_err(call))?;
        status(call, raw)?;
        let mut w = [0u8; 4];
        self.read(p, &mut w, call)?;
        Ok(u32::from_le_bytes(w) as usize)
    }
}

impl Drop for LinkedInstance {
    fn drop(&mut self) {
        if self.c != 0
            && let Ok(f) = self.fmu.typed::<u32, ()>("omc_fmi3FreeInstance")
        {
            let _ = self.fmu.call(&f, self.c);
        }
    }
}

/// The `fmi3Get*`/`Set*` entry point for a base type, and how wide one value is.
fn numeric_call(ty: VarType, get: bool) -> Option<(&'static str, &'static str, usize)> {
    macro_rules! pick {
        ($get:literal, $set:literal, $w:expr) => {
            if get {
                (concat!("omc_", $get), $get, $w)
            } else {
                (concat!("omc_", $set), $set, $w)
            }
        };
    }
    Some(match ty {
        VarType::Float64 => pick!("fmi3GetFloat64", "fmi3SetFloat64", 8),
        VarType::Float32 => pick!("fmi3GetFloat32", "fmi3SetFloat32", 4),
        VarType::Int8 => pick!("fmi3GetInt8", "fmi3SetInt8", 1),
        VarType::UInt8 => pick!("fmi3GetUInt8", "fmi3SetUInt8", 1),
        VarType::Int16 => pick!("fmi3GetInt16", "fmi3SetInt16", 2),
        VarType::UInt16 => pick!("fmi3GetUInt16", "fmi3SetUInt16", 2),
        VarType::Int32 => pick!("fmi3GetInt32", "fmi3SetInt32", 4),
        VarType::UInt32 => pick!("fmi3GetUInt32", "fmi3SetUInt32", 4),
        VarType::Int64 => pick!("fmi3GetInt64", "fmi3SetInt64", 8),
        VarType::UInt64 => pick!("fmi3GetUInt64", "fmi3SetUInt64", 8),
        // `fmi3Boolean` is C's `bool`.
        VarType::Boolean => pick!("fmi3GetBoolean", "fmi3SetBoolean", 1),
        _ => return None,
    })
}

fn decode(ty: VarType, width: usize, raw: &[u8], out: &mut [f64]) {
    for (o, b) in out.iter_mut().zip(raw.chunks_exact(width)) {
        *o = match ty {
            VarType::Float64 => f64::from_le_bytes(b.try_into().unwrap()),
            VarType::Float32 => f32::from_le_bytes(b.try_into().unwrap()) as f64,
            VarType::Boolean => (b[0] != 0) as u8 as f64,
            VarType::Int8 => b[0] as i8 as f64,
            VarType::UInt8 => b[0] as f64,
            VarType::Int16 => i16::from_le_bytes(b.try_into().unwrap()) as f64,
            VarType::UInt16 => u16::from_le_bytes(b.try_into().unwrap()) as f64,
            VarType::Int32 => i32::from_le_bytes(b.try_into().unwrap()) as f64,
            VarType::UInt32 => u32::from_le_bytes(b.try_into().unwrap()) as f64,
            VarType::Int64 => i64::from_le_bytes(b.try_into().unwrap()) as f64,
            VarType::UInt64 => u64::from_le_bytes(b.try_into().unwrap()) as f64,
            _ => 0.0,
        };
    }
}

fn encode(ty: VarType, values: &[f64], raw: &mut Vec<u8>) {
    for v in values {
        match ty {
            VarType::Float64 => raw.extend_from_slice(&v.to_le_bytes()),
            VarType::Float32 => raw.extend_from_slice(&(*v as f32).to_le_bytes()),
            VarType::Boolean => raw.push((*v != 0.0) as u8),
            VarType::Int8 => raw.push(*v as i8 as u8),
            VarType::UInt8 => raw.push(*v as u8),
            VarType::Int16 => raw.extend_from_slice(&(*v as i16).to_le_bytes()),
            VarType::UInt16 => raw.extend_from_slice(&(*v as u16).to_le_bytes()),
            VarType::Int32 => raw.extend_from_slice(&(*v as i32).to_le_bytes()),
            VarType::UInt32 => raw.extend_from_slice(&(*v as u32).to_le_bytes()),
            VarType::Int64 => raw.extend_from_slice(&(*v as i64).to_le_bytes()),
            VarType::UInt64 => raw.extend_from_slice(&(*v as u64).to_le_bytes()),
            _ => {}
        }
    }
}

impl Fmi3 for LinkedInstance {
    fn get_version(&mut self) -> String {
        "3.0".to_string()
    }

    fn enter_initialization_mode(
        &mut self,
        tolerance: Option<f64>,
        start_time: f64,
        stop_time: Option<f64>,
    ) -> Result<()> {
        let call = "fmi3EnterInitializationMode";
        let f = self
            .fmu
            .typed::<(u32, i32, f64, f64, i32, f64), i32>("omc_fmi3EnterInitializationMode")
            .map_err(load_err(call))?;
        let args = (
            self.c,
            tolerance.is_some() as i32,
            tolerance.unwrap_or(0.0),
            start_time,
            stop_time.is_some() as i32,
            stop_time.unwrap_or(0.0),
        );
        let raw = self.fmu.call(&f, args).map_err(load_err(call))?;
        status(call, raw)
    }

    fn set_debug_logging(&mut self, logging_on: bool, categories: &[&str]) -> Result<()> {
        let call = "fmi3SetDebugLogging";
        let mut ptrs = Vec::with_capacity(categories.len() * 4);
        for c in categories {
            ptrs.extend_from_slice(&self.c_string(c)?.to_le_bytes());
        }
        let array = self.fmu.alloc(ptrs.len() as u32).map_err(load_err(call))?;
        self.write(array, &ptrs, call)?;
        let f = self
            .fmu
            .typed::<(u32, i32, u32, u32), i32>("omc_fmi3SetDebugLogging")
            .map_err(load_err(call))?;
        let raw = self
            .fmu
            .call(&f, (self.c, logging_on as i32, categories.len() as u32, array))
            .map_err(load_err(call))?;
        status(call, raw)
    }

    fn exit_initialization_mode(&mut self) -> Result<()> {
        self.nullary("omc_fmi3ExitInitializationMode", "fmi3ExitInitializationMode")
    }

    fn enter_event_mode(&mut self) -> Result<()> {
        self.nullary("omc_fmi3EnterEventMode", "fmi3EnterEventMode")
    }

    fn update_discrete_states(&mut self) -> Result<DiscreteStates> {
        let call = "fmi3UpdateDiscreteStates";
        let p = self.scratch(32)?;
        let f = self
            .fmu
            .typed::<(u32, u32, u32, u32, u32, u32, u32), i32>("omc_fmi3UpdateDiscreteStates")
            .map_err(load_err(call))?;
        let raw = self
            .fmu
            .call(&f, (self.c, p, p + 1, p + 2, p + 3, p + 4, p + 8))
            .map_err(load_err(call))?;
        status(call, raw)?;
        let [need_update, terminate, nominals_changed, states_changed, defined] = self.flags::<5>(p, call)?;
        let mut time = [0.0];
        self.read_f64s(p + 8, &mut time, call)?;
        Ok(DiscreteStates {
            need_update,
            terminate,
            nominals_changed,
            states_changed,
            next_event_time: defined.then_some(time[0]),
        })
    }

    fn terminate(&mut self) -> Result<()> {
        self.nullary("omc_fmi3Terminate", "fmi3Terminate")
    }

    fn enter_configuration_mode(&mut self) -> Result<()> {
        self.nullary("omc_fmi3EnterConfigurationMode", "fmi3EnterConfigurationMode")
    }

    fn exit_configuration_mode(&mut self) -> Result<()> {
        self.nullary("omc_fmi3ExitConfigurationMode", "fmi3ExitConfigurationMode")
    }

    fn get_numeric(&mut self, ty: VarType, vrs: &[u32], values: &mut [f64]) -> Result<()> {
        let ty = ty.wire();
        let (name, call, width) = numeric_call(ty, true)
            .ok_or_else(|| Error::Unsupported(format!("reading a {} as a number", ty.as_str())))?;
        let (vp, valp) = self.vrs_and_values(vrs, values.len() * width, call)?;
        self.values(name, call, (vp, vrs.len() as u32, valp, values.len() as u32))?;
        let mut raw = vec![0u8; values.len() * width];
        self.read(valp, &mut raw, call)?;
        decode(ty, width, &raw, values);
        Ok(())
    }

    fn set_numeric(&mut self, ty: VarType, vrs: &[u32], values: &[f64]) -> Result<()> {
        let ty = ty.wire();
        let (name, call, width) = numeric_call(ty, false)
            .ok_or_else(|| Error::Unsupported(format!("writing a {} as a number", ty.as_str())))?;
        let (vp, valp) = self.vrs_and_values(vrs, values.len() * width, call)?;
        let mut raw = Vec::with_capacity(values.len() * width);
        encode(ty, values, &mut raw);
        self.write(valp, &raw, call)?;
        self.values(name, call, (vp, vrs.len() as u32, valp, values.len() as u32))
    }

    fn get_string(&mut self, vrs: &[u32]) -> Result<Vec<String>> {
        let call = "fmi3GetString";
        let (vp, valp) = self.vrs_and_values(vrs, vrs.len() * 4, call)?;
        self.values(
            "omc_fmi3GetString",
            call,
            (vp, vrs.len() as u32, valp, vrs.len() as u32),
        )?;
        let mut raw = vec![0u8; vrs.len() * 4];
        self.read(valp, &mut raw, call)?;
        Ok(raw
            .chunks_exact(4)
            .map(|b| self.fmu.c_str(u32::from_le_bytes(b.try_into().unwrap())))
            .collect())
    }

    fn set_string(&mut self, vrs: &[u32], values: &[&str]) -> Result<()> {
        let call = "fmi3SetString";
        let mut ptrs = Vec::with_capacity(values.len() * 4);
        for v in values {
            ptrs.extend_from_slice(&self.c_string(v)?.to_le_bytes());
        }
        let (vp, valp) = self.vrs_and_values(vrs, ptrs.len(), call)?;
        self.write(valp, &ptrs, call)?;
        self.values(
            "omc_fmi3SetString",
            call,
            (vp, vrs.len() as u32, valp, values.len() as u32),
        )
    }

    fn take_log(&mut self) -> Vec<(Status, String, String)> {
        self.fmu
            .take_log()
            .into_iter()
            .map(|(s, category, message)| (Status::from_raw(s), category, message))
            .collect()
    }
}

impl Fmi3ModelExchange for LinkedInstance {
    fn enter_continuous_time_mode(&mut self) -> Result<()> {
        self.nullary("omc_fmi3EnterContinuousTimeMode", "fmi3EnterContinuousTimeMode")
    }

    fn set_time(&mut self, time: f64) -> Result<()> {
        let f = self.hot.set_time.clone();
        let raw = self.fmu.call(&f, (self.c, time)).map_err(load_err("fmi3SetTime"))?;
        status("fmi3SetTime", raw)
    }

    fn set_continuous_states(&mut self, states: &[f64]) -> Result<()> {
        let call = "fmi3SetContinuousStates";
        let p = self.scratch(states.len() as u32 * 8 + 16)?;
        self.write_f64s(p, states, call)?;
        let f = self.hot.set_states.clone();
        let raw = self
            .fmu
            .call(&f, (self.c, p, states.len() as u32))
            .map_err(load_err(call))?;
        status(call, raw)
    }

    fn get_continuous_states(&mut self, states: &mut [f64]) -> Result<()> {
        self.get_vector(|h| &h.get_states, "fmi3GetContinuousStates", states)
    }

    fn get_continuous_state_derivatives(&mut self, ders: &mut [f64]) -> Result<()> {
        self.get_vector(|h| &h.get_derivatives, "fmi3GetContinuousStateDerivatives", ders)
    }

    fn get_event_indicators(&mut self, indicators: &mut [f64]) -> Result<()> {
        self.get_vector(|h| &h.get_indicators, "fmi3GetEventIndicators", indicators)
    }

    fn get_nominals_of_continuous_states(&mut self, nominals: &mut [f64]) -> Result<()> {
        let call = "fmi3GetNominalsOfContinuousStates";
        let p = self.scratch(nominals.len() as u32 * 8 + 16)?;
        let f = self
            .fmu
            .typed::<(u32, u32, u32), i32>("omc_fmi3GetNominalsOfContinuousStates")
            .map_err(load_err(call))?;
        let raw = self
            .fmu
            .call(&f, (self.c, p, nominals.len() as u32))
            .map_err(load_err(call))?;
        status(call, raw)?;
        self.read_f64s(p, nominals, call)
    }

    fn completed_integrator_step(&mut self, no_set_state_prior: bool) -> Result<CompletedStep> {
        let call = "fmi3CompletedIntegratorStep";
        let p = self.scratch(16)?;
        let f = self.hot.completed_step.clone();
        let raw = self
            .fmu
            .call(&f, (self.c, no_set_state_prior as i32, p, p + 1))
            .map_err(load_err(call))?;
        status(call, raw)?;
        let [enter_event_mode, terminate] = self.flags::<2>(p, call)?;
        Ok(CompletedStep {
            enter_event_mode,
            terminate,
        })
    }

    fn get_directional_derivative(
        &mut self,
        unknowns: &[u32],
        knowns: &[u32],
        seed: &[f64],
        sensitivity: &mut [f64],
    ) -> Result<()> {
        let call = "fmi3GetDirectionalDerivative";
        let vr_bytes = (unknowns.len() + knowns.len()) * 4;
        let base = self.scratch((vr_bytes + (seed.len() + sensitivity.len()) * 8) as u32 + 32)?;
        let up = base;
        let kp = up + (unknowns.len() * 4) as u32;
        let sp = (base + vr_bytes as u32 + 7) & !7;
        let op = sp + (seed.len() * 8) as u32;
        let mut raw = Vec::with_capacity(vr_bytes);
        for v in unknowns.iter().chain(knowns) {
            raw.extend_from_slice(&v.to_le_bytes());
        }
        self.write(base, &raw, call)?;
        self.write_f64s(sp, seed, call)?;
        let f = self
            .fmu
            .typed::<(u32, u32, u32, u32, u32, u32, u32, u32, u32), i32>("omc_fmi3GetDirectionalDerivative")
            .map_err(load_err(call))?;
        let args = (
            self.c,
            up,
            unknowns.len() as u32,
            kp,
            knowns.len() as u32,
            sp,
            seed.len() as u32,
            op,
            sensitivity.len() as u32,
        );
        let raw = self.fmu.call(&f, args).map_err(load_err(call))?;
        status(call, raw)?;
        self.read_f64s(op, sensitivity, call)
    }

    fn get_number_of_continuous_states(&mut self) -> Result<usize> {
        self.get_count("omc_fmi3GetNumberOfContinuousStates", "fmi3GetNumberOfContinuousStates")
    }

    fn get_number_of_event_indicators(&mut self) -> Result<usize> {
        self.get_count("omc_fmi3GetNumberOfEventIndicators", "fmi3GetNumberOfEventIndicators")
    }
}

impl Fmi3CoSimulation for LinkedInstance {
    fn enter_step_mode(&mut self) -> Result<()> {
        self.nullary("omc_fmi3EnterStepMode", "fmi3EnterStepMode")
    }

    fn do_step(&mut self, point: f64, size: f64, no_set_state_prior: bool) -> Result<DoStep> {
        let call = "fmi3DoStep";
        let p = self.scratch(32)?;
        let f = self.hot.do_step.clone();
        let raw = self
            .fmu
            .call(
                &f,
                (self.c, point, size, no_set_state_prior as i32, p, p + 1, p + 2, p + 8),
            )
            .map_err(load_err(call))?;
        status(call, raw)?;
        let [event_handling_needed, terminate, early_return] = self.flags::<3>(p, call)?;
        let mut last = [0.0];
        self.read_f64s(p + 8, &mut last, call)?;
        Ok(DoStep {
            event_handling_needed,
            terminate,
            early_return,
            last_successful_time: last[0],
        })
    }
}
