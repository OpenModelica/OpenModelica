//! The functions of a C model other than its equations and Modelica
//! functions: the system functions, the callbacks, the data setup and `main`.

use super::native::{Field, Job, State, Work, fuse, in_residual, list_specs, spec_work, word_table};
use super::*;
use crate::Codegen::lower::c_data::{CContext, abi, discrete_call, error_state, need_to_iterate};
use crate::Codegen::lower::c_layout::{c_offset, c_size, long_bytes, ptr_size, word_bytes};
use crate::Codegen::lower::{CFn, Op, VTy, mem_arg, note_decline};
use we::Instruction as I;

/// util/rtclock.h.
const SIM_TIMER_ALGEBRAICS: i32 = 10;

/// A function body written operation by operation.
struct Body {
    params: Vec<VTy>,
    locals: Vec<VTy>,
    ops: Vec<Op>,
}

impl Body {
    fn new(params: &[VTy]) -> Self {
        Body {
            params: params.to_vec(),
            locals: Vec::new(),
            ops: Vec::new(),
        }
    }

    /// `(DATA *data, threadData_t *threadData)`.
    fn model() -> Self {
        Self::new(&[VTy::Ptr; 2])
    }

    fn local(&mut self, t: VTy) -> u32 {
        self.locals.push(t);
        (self.params.len() + self.locals.len() - 1) as u32
    }

    fn op(&mut self, op: impl Into<Op>) {
        self.ops.push(op.into());
    }

    fn call(&mut self, name: impl Into<std::borrow::Cow<'static, str>>, params: &[VTy], result: Option<VTy>) {
        self.op(Op::CCall(Arc::new(CFn {
            name: name.into(),
            params: params.to_vec().into(),
            result,
            agg: None,
        })));
    }

    /// `name(data, threadData)`.
    fn call_model(&mut self, name: String) {
        self.op(I::LocalGet(0));
        self.op(I::LocalGet(1));
        self.call(name, &[VTy::Ptr; 2], None);
    }

    /// `OMC_ERROR_RAISED()`.
    fn error_raised(&mut self) {
        self.op(I::LocalGet(1));
        self.op(I::I32Load(mem_arg(error_state(), 2)));
    }

    /// `data->simulationInfo` in a new local.
    fn simulation_info(&mut self) -> u32 {
        let info = self.local(VTy::Ptr);
        self.op(I::LocalGet(0));
        self.op(Op::PtrLoad(c_offset!(abi::DATA, simulationInfo) as u32));
        self.op(I::LocalSet(info));
        info
    }

    /// `if (measure_time_flag) function(timer);`, without the test when
    /// profiling.
    fn timer(&mut self, function: &'static str, timer: i32, result: Option<VTy>) {
        if crate::Codegen::lower::c_layout::is_fmi() {
            return;
        }
        let profiling = crate::Codegen::lower::c_runtime::profiling().functions;
        if !profiling {
            self.op(Op::CSymbol("measure_time_flag"));
            self.op(I::I32Load(mem_arg(0, 2)));
            self.op(I::If(we::BlockType::Empty));
        }
        self.op(I::I32Const(timer));
        self.call(function, &[VTy::I32], result);
        if result.is_some() {
            self.op(I::Drop);
        }
        if !profiling {
            self.op(I::End);
        }
    }

    /// `base->field++` for a `long`.
    fn count(&mut self, base: u32, field: usize) {
        let field = field as u32;
        self.op(I::LocalGet(base));
        self.op(I::LocalGet(base));
        match crate::Codegen::lower::c_layout::long_size() {
            8 => {
                self.op(Op::PtrLoad(field));
                self.op(I::I32Const(1));
                self.op(I::I32Add);
                self.op(Op::PtrStore(field));
            }
            _ => {
                self.op(I::I32Load(mem_arg(field, 2)));
                self.op(I::I32Const(1));
                self.op(I::I32Add);
                self.op(I::I32Store(mem_arg(field, 2)));
            }
        }
    }

    fn job(mut self, name: String, result: Option<VTy>) -> Work {
        self.op(I::End);
        Work::Function(Job {
            name,
            params: self.params,
            result,
            locals: self.locals,
            ops: self.ops,
            agg: None,
        })
    }
}

/// The index in the name of the function the C templates call for `eq`
/// (`equationIndexGeneral`): of a dynamically torn system the casual set.
pub(super) fn general_index(eq: &SimCode::SimEqSystem) -> Option<i32> {
    use SimCode::SimEqSystem as E;
    match eq {
        E::SES_ALIAS { aliasOf, .. } => Some(*aliasOf),
        E::SES_LINEAR {
            alternativeTearing: Some(at),
            ..
        } => Some(at.index),
        E::SES_NONLINEAR {
            alternativeTearing: Some(at),
            ..
        } => Some(at.index),
        other => Some(eq_index_of(other)).filter(|i| *i >= 0),
    }
}

/// Gives `sink` the functions of the model; [`glue_declined`] notes each part
/// that is not lowered.
#[allow(clippy::too_many_arguments)]
pub(super) fn glue(
    sim_code: &SimCode::SimCode,
    prefix: &str,
    guid: &str,
    linearization: &str,
    state: &State,
    done: &HashSet<i32>,
    sink: &mut dyn FnMut(Work),
) {
    let mut work = Sink(sink);
    let eq_fn = |index: i32| format!("{prefix}_eqFunction_{index}");

    // `functionAssertsforCheck`: as the table of bounds in C, an assert that
    // only bounds a Real variable is not called while the variable is inside.
    let asserts: Vec<(i32, Option<(u32, f64, f64)>)> = lst(&sim_code.algorithmAndEquationAsserts)
        .map(|eq| (eq_index_of(eq), assert_bounds(eq, &state.sim)))
        .collect();
    if asserts.iter().all(|(index, _)| done.contains(index)) {
        let mut b = Body::model();
        let (reals, value) = (b.local(VTy::Ptr), b.local(VTy::F64));
        b.op(I::LocalGet(0));
        b.op(Op::PtrLoad(c_offset!(abi::DATA, localData) as u32));
        b.op(Op::PtrLoad(0));
        b.op(Op::PtrLoad(c_offset!(abi::SIMULATION_DATA, realVars) as u32));
        b.op(I::LocalSet(reals));
        for (index, bounds) in &asserts {
            if let Some((position, low, high)) = bounds {
                b.op(I::LocalGet(reals));
                b.op(I::F64Load(mem_arg(8 * position, 3)));
                b.op(I::LocalTee(value));
                b.op(I::F64Const((*low).into()));
                b.op(I::F64Ge);
                b.op(I::LocalGet(value));
                b.op(I::F64Const((*high).into()));
                b.op(I::F64Le);
                b.op(I::I32And);
                b.op(I::I32Eqz);
                b.op(I::Nop);
                b.op(I::If(we::BlockType::Empty));
            }
            b.call_model(eq_fn(*index));
            b.error_raised();
            b.op(I::If(we::BlockType::Empty));
            b.op(I::I32Const(0));
            b.op(I::Return);
            b.op(I::End);
            if bounds.is_some() {
                b.op(I::End);
            }
        }
        b.op(I::I32Const(0));
        work.push(b.job(format!("{prefix}_checkForAsserts"), Some(VTy::I32)));
    } else {
        glue_declined(prefix, "an assert that is not lowered");
    }

    // `functionStoreDelayed`.
    if let Some(job) = part(prefix, "delays", || store_delayed(sim_code, prefix, state)) {
        work.push(job);
    }

    // `functionCallExternalObjectDestructors`.
    if let Some(destructors) = ext_obj_destructors(sim_code) {
        let ext_objs = c_offset!(abi::SIMULATION_INFO, extObjs) as u32;
        let mut b = Body::model();
        let info = b.simulation_info();
        let null = b.local(VTy::Ptr);
        b.op(I::LocalGet(info));
        b.op(Op::PtrLoad(ext_objs));
        b.op(I::I32Eqz);
        b.op(I::I32Eqz);
        b.op(I::If(we::BlockType::Empty));
        emit_destructors(&mut |op| b.op(op), destructors.iter().rev());
        b.op(I::LocalGet(info));
        b.op(Op::PtrLoad(ext_objs));
        b.call("free", &[VTy::Ptr], None);
        b.op(I::LocalGet(info));
        b.op(I::LocalGet(null));
        b.op(Op::PtrStore(ext_objs));
        b.op(I::End);
        work.push(b.job(format!("{prefix}_callExternalObjectDestructors"), None));
    } else {
        glue_declined(prefix, "an external object destructor that is not lowered");
    }

    // `functionInitialStateSets`: `<prefix>_initializeStateSets_all(data,
    // NULL, statesetData, nStateSets)` does the work.
    if let Some(set_work) = state_sets(sim_code, prefix, state) {
        work.extend(set_work);
    } else {
        glue_declined(prefix, "a state set");
    }

    // `functionAlgebraic`.
    let systems: Option<Vec<Vec<i32>>> = lst(&sim_code.algebraicEquations)
        .map(|eqs| lst(eqs).map(|eq| general_index(eq)).collect())
        .collect();
    if let Some(systems) = systems {
        let mut b = Body::model();
        b.timer("rt_tick", SIM_TIMER_ALGEBRAICS, None);
        let info = b.simulation_info();
        b.count(info, c_offset!(abi::SIMULATION_INFO, callStatistics.functionAlgebraics));
        b.call_model(format!("{prefix}_function_savePreSynchronous"));
        for (n, eqs) in systems.iter().enumerate() {
            let name = format!("{prefix}_eqs_algebraics_{n}");
            let fuse = fuse(eqs.len()) && eqs.iter().all(|index| done.contains(index));
            for spec in list_specs(prefix, name.clone(), eqs, fuse) {
                work.push(spec_work(state, prefix, spec));
            }
            work.extend(select_works(&name, &eq_functions(prefix, eqs), 2));
            emit_system(&mut b, info, name);
        }
        b.timer("rt_accumulate", SIM_TIMER_ALGEBRAICS, Some(VTy::F64));
        b.op(I::I32Const(0));
        work.push(b.job(format!("{prefix}_functionAlgebraics"), Some(VTy::I32)));
    } else {
        glue_declined(prefix, "algebraic equations not lowered");
    }

    // `simulationFile_inz` of a model without mixed systems.
    let initial = [
        &sim_code.initialEquations,
        &sim_code.initialEquations_lambda0,
        &sim_code.removedInitialEquations,
    ];
    let removed = removed_initial(sim_code, prefix, state);
    let removed_ok = removed.is_some();
    if sim_code.modelInfo.varInfo.numMixedSystems == 0
        && removed_ok
        && initial.iter().all(|eqs| lst(eqs).all(|eq| is_native(eq, done)))
    {
        for (eqs, name) in [
            (&sim_code.initialEquations, "functionInitialEquations"),
            (&sim_code.initialEquations_lambda0, "functionInitialEquations_lambda0"),
        ] {
            // The C templates define no function for an empty lambda0 system.
            if eqs.is_empty() && name != "functionInitialEquations" {
                continue;
            }
            let list = format!("{prefix}_eqs_{name}");
            for spec in list_specs(prefix, list.clone(), &calls(eqs), false) {
                work.push(spec_work(state, prefix, spec));
            }
            let mut b = Body::model();
            let info = b.simulation_info();
            for (discrete, call) in [(1, true), (0, false)] {
                b.op(I::LocalGet(info));
                b.op(I::I32Const(discrete));
                b.op(I::I32Store(mem_arg(discrete_call(), 2)));
                if call {
                    b.call_model(list.clone());
                }
            }
            b.op(I::I32Const(0));
            work.push(b.job(format!("{prefix}_{name}"), Some(VTy::I32)));
        }
        work.extend(removed);
    } else if sim_code.modelInfo.varInfo.numMixedSystems != 0 {
        glue_declined(prefix, "mixed systems");
    } else if !removed_ok {
        glue_declined(prefix, "a removed initial equation");
    } else {
        glue_declined(prefix, "an initial equation that is not lowered");
    }

    // `simulationFile_bnd`.
    let literal = |eq: &SimCode::SimEqSystem| literal_binding(eq);
    let starts: Vec<i32> = lst(&sim_code.startValueEquations).map(|eq| eq_index_of(eq)).collect();
    let attributes = attribute_equations(sim_code, prefix, state);
    // A tunable parameter can also be an attribute equation.
    let attribute_fns: HashSet<i32> = attributes
        .as_ref()
        .map(|(_, calls)| calls.iter().flatten().copied().collect())
        .unwrap_or_default();
    let has_fn = |index: &i32| done.contains(index) || attribute_fns.contains(index);
    let tunable: Option<Vec<(u32, i32)>> = lst(&sim_code.paramDeps.eqs)
        .enumerate()
        .filter_map(|(k, e)| e.eq.as_ref().map(|eq| (k, eq)))
        .map(|(k, eq)| general_index(eq).filter(has_fn).map(|index| (k as u32, index)))
        .collect();
    let not_native = |eq: &SimCode::SimEqSystem| {
        format!(
            "{} {}",
            super::equations::eq_kind_name(eq),
            general_index(eq).unwrap_or(-1)
        )
    };
    let why = if attributes.is_none() {
        Some("an attribute equation that is not lowered".to_string())
    } else if ext_obj_destructors(sim_code).is_none() {
        Some("an external object destructor that is not lowered".to_string())
    } else if tunable.is_none() {
        let eq = lst(&sim_code.paramDeps.eqs)
            .filter_map(|e| e.eq.as_ref())
            .find(|eq| !general_index(eq).is_some_and(|i| has_fn(&i)));
        Some(format!(
            "a tunable parameter equation that is not lowered ({})",
            eq.map(|eq| not_native(eq)).unwrap_or_default()
        ))
    } else if !starts.iter().all(|index| done.contains(index)) {
        Some("a start value equation that is not lowered".to_string())
    } else if let Some(eq) = lst(&sim_code.parameterEquations).find(|eq| !(literal(eq) || is_native(eq, done))) {
        Some(format!("a parameter equation that is not lowered ({})", not_native(eq)))
    } else {
        None
    };
    if let Some(why) = why {
        glue_declined(prefix, &why);
    } else if let Some(tunable) = tunable {
        if let (Some(parameters), Some((attribute_work, calls))) =
            (bound_parameters(sim_code, prefix, state, &literal), attributes)
        {
            work.extend(parameters);
            work.extend(attribute_work);
            let mut b = Body::model();
            for (message, indices) in ["updating min-values", "updating max-values", "updating nominal-values"]
                .into_iter()
                .zip(&calls)
            {
                b.op(Op::CStr(message.into()));
                b.call("omc_init_message_open", &[VTy::Ptr], None);
                for index in indices {
                    b.call_model(eq_fn(*index));
                }
                b.call("omc_init_message_close", &[], None);
            }
            b.op(Op::CStr("updating primary start-values".into()));
            b.call("omc_init_message_open", &[VTy::Ptr], None);
            for index in &starts {
                b.call_model(eq_fn(*index));
            }
            b.call("omc_init_message_close", &[], None);
            b.op(I::I32Const(0));
            work.push(b.job(format!("{prefix}_updateBoundVariableAttributes"), Some(VTy::I32)));

            let mut b = Body::new(&[VTy::Ptr; 3]);
            for (k, index) in &tunable {
                b.op(I::LocalGet(2));
                b.op(I::I32Load8U(mem_arg(*k, 0)));
                b.op(I::If(we::BlockType::Empty));
                b.call_model(eq_fn(*index));
                b.op(I::LocalGet(1));
                b.op(I::I32Load(mem_arg(error_state(), 2)));
                b.op(I::If(we::BlockType::Empty));
                b.op(I::I32Const(1));
                b.op(I::Return);
                b.op(I::End);
                b.op(I::End);
            }
            b.op(I::I32Const(0));
            work.push(b.job(format!("{prefix}_updateTunableParameters"), Some(VTy::I32)));
        } else {
            let detail = crate::Codegen::lower::take_decline_detail().unwrap_or_default();
            glue_declined(prefix, &format!("a bound parameter that is not lowered {detail}"));
        }
    }

    // `simulationFile_evt`.
    if let Some(events) = events(sim_code, prefix, state, done) {
        work.extend(events);
    } else {
        let in_loop = lst(&sim_code.zeroCrossings)
            .chain(lst(&sim_code.relations))
            .any(|zc| zc.iter.is_some());
        let detail = crate::Codegen::lower::take_decline_detail().unwrap_or_default();
        glue_declined(
            prefix,
            &match in_loop {
                true => "a zero crossing in a for-loop".to_string(),
                false => format!("an event function that is not lowered {detail}"),
            },
        );
    }

    // `simulationFile_nls`.
    let detailed = |what: &str, lower: &mut dyn FnMut() -> Option<Vec<Work>>| {
        let made = lower();
        if made.is_none() {
            let detail = crate::Codegen::lower::take_decline_detail();
            glue_declined(prefix, &detail.unwrap_or_else(|| format!("{what} not lowered")));
        }
        made
    };
    if let Some(systems) = detailed("nonlinear systems", &mut || {
        nonlinear_functions(sim_code, prefix, state, done)
    }) {
        work.extend(systems);
    }

    // `simulationFile_lsy`.
    if let Some(systems) = detailed("linear systems", &mut || {
        linear_functions(sim_code, prefix, state, done)
    }) {
        work.extend(systems);
    }

    // `simulationFile_jac`.
    if let Some(jacobians) = detailed("Jacobians", &mut || jacobian_functions(sim_code, prefix, state)) {
        work.extend(jacobians);
    }

    // `simulationFile`.
    if let Some(main) = part(prefix, "the model data", || {
        model_functions(sim_code, prefix, guid, state, done)
    }) {
        work.extend(main);
    }

    // `optimizationComponents` of a model without an optimization goal.
    if sim_code.classAttributes.is_empty() {
        for (name, params) in [
            ("mayer", 3),
            ("lagrange", 4),
            ("getInputVarIndicesInOptimization", 3),
            ("pickUpBoundsForInputsInOptimization", 8),
            ("setInputData", 1),
            ("getTimeGrid", 3),
        ] {
            let mut b = Body::new(&vec![VTy::Ptr; params]);
            b.call("omc_no_optimica", &[], None);
            b.op(I::I32Const(-1));
            work.push(b.job(format!("{prefix}_{name}"), Some(VTy::I32)));
        }
    } else if let Some(jobs) = part(prefix, "optimization", || optimization_jobs(sim_code, prefix, state)) {
        work.extend(jobs);
    }

    // `simulationFile_lnz`: each function returns the text of the template,
    // or prints its message and returns "". No C code: a build without the C
    // code generator.
    let frames = ["linear_model_frame", "linear_model_datarecovery_frame"].map(|name| {
        let frame = match linearization {
            "" => Some(Frame::Message("Linearization not available in this build.".into())),
            c => linear_model_frame(c, &format!("{prefix}_{name}")),
        };
        frame.map(|f| (name, f))
    });
    if let [Some(a), Some(b)] = frames {
        for (name, frame) in [a, b] {
            let mut b = Body::new(&[]);
            match frame {
                Frame::Text(text) => b.op(Op::CStr(text.as_str().into())),
                Frame::Message(msg) => {
                    b.op(Op::CStr(msg.as_str().into()));
                    b.call("omc_linearization_message", &[VTy::Ptr], Some(VTy::Ptr));
                }
            }
            work.push(b.job(format!("{prefix}_{name}"), Some(VTy::Ptr)));
        }
    } else {
        glue_declined(prefix, "a linear model frame of another form");
    }

    // `simulationFile_syn`.
    if let Some(syn) = part(prefix, "clocked partitions", || {
        synchronous(sim_code, prefix, state, done)
    }) {
        work.extend(syn);
    }

    // `simulationFile_dae`.
    match &sim_code.daeModeData {
        None => {
            let mut b = Body::model();
            b.op(I::I32Const(-1));
            work.push(b.job(format!("{prefix}_initializeDAEmodeData"), Some(VTy::I32)));
        }
        Some(dae) => {
            if let Some(dae) = detailed("DAE mode", &mut || dae_functions(dae, prefix, state, done)) {
                work.extend(dae);
            }
        }
    }

    // `simulationFile_spd`.
    if sim_code.spatialInfo.spatialDistributions.is_empty() {
        for name in ["function_storeSpatialDistribution", "function_initSpatialDistribution"] {
            let mut b = Body::model();
            b.op(I::I32Const(0));
            work.push(b.job(format!("{prefix}_{name}"), Some(VTy::I32)));
        }
    } else if let Some(jobs) = detailed("spatialDistribution", &mut || {
        spatial_functions(sim_code, prefix, state)
    }) {
        work.extend(jobs);
    }
}

/// Where [`glue`] puts the functions of the model.
struct Sink<'s>(&'s mut dyn FnMut(Work));

impl Sink<'_> {
    fn push(&mut self, work: Work) {
        (self.0)(work)
    }

    fn extend(&mut self, work: impl IntoIterator<Item = Work>) {
        work.into_iter().for_each(&mut *self.0)
    }
}

/// Whether the function the C templates define for `eq` is native code, or they
/// define none.
fn is_native(eq: &SimCode::SimEqSystem, done: &HashSet<i32>) -> bool {
    use SimCode::SimEqSystem as E;
    match eq {
        E::SES_ALIAS { .. } | E::SES_RESIDUAL { .. } | E::SES_FOR_RESIDUAL { .. } => true,
        E::SES_ALGORITHM { statements, .. } if statements.is_empty() => true,
        other => general_index(other).is_some_and(|index| done.contains(&index)),
    }
}

/// The equations whose functions `equations_call` calls for `eqs`.
fn calls(eqs: &List<metamodelica::Ref<SimCode::SimEqSystem>>) -> Vec<i32> {
    use SimCode::SimEqSystem as E;
    lst(eqs)
        .filter(|eq| match &***eq {
            E::SES_RESIDUAL { .. } | E::SES_FOR_RESIDUAL { .. } => false,
            E::SES_ALGORITHM { statements, .. } => !statements.is_empty(),
            _ => true,
        })
        .filter_map(|eq| general_index(eq))
        .collect()
}

/// `equations_call` with a selection: the equations of the `EVAL_SELECTION` at
/// `base->field` through `<list>_table`, or all of them with the function
/// `list`. The functions take the first `params` parameters of this one.
fn emit_selection(b: &mut Body, base: u32, field: usize, list: String, params: usize) {
    let word = ptr_size();
    let (selection, left, next) = (b.local(VTy::Ptr), b.local(VTy::Ptr), b.local(VTy::Ptr));
    b.op(I::LocalGet(base));
    b.op(Op::PtrLoad(field as u32));
    b.op(I::LocalTee(selection));
    b.op(I::I32Eqz);
    b.op(I::If(we::BlockType::Empty));
    for local in 0..params {
        b.op(I::LocalGet(local as u32));
    }
    b.call(list.clone(), &vec![VTy::Ptr; params], None);
    b.op(I::Else);
    // `EVAL_SELECTION` (simulation/eval_dep.h): `size_t n; size_t *idx;`.
    b.op(I::LocalGet(selection));
    b.op(Op::PtrLoad(0));
    b.op(I::LocalSet(left));
    b.op(I::LocalGet(selection));
    b.op(Op::PtrLoad(word));
    b.op(I::LocalSet(next));
    b.op(I::Block(we::BlockType::Empty));
    b.op(I::Loop(we::BlockType::Empty));
    b.op(I::LocalGet(left));
    b.op(I::I32Eqz);
    b.op(I::BrIf(1));
    for local in 0..params {
        b.op(I::LocalGet(local as u32));
    }
    // The low word of the `size_t` index.
    b.op(I::LocalGet(next));
    b.op(I::I32Load(mem_arg(0, 2)));
    b.call(format!("{list}_select"), &select_signature(params), None);
    b.error_raised();
    b.op(I::BrIf(1));
    b.op(I::LocalGet(next));
    b.op(I::I32Const(word as i32));
    b.op(I::I32Add);
    b.op(I::LocalSet(next));
    b.op(I::LocalGet(left));
    b.op(I::I32Const(1));
    b.op(I::I32Sub);
    b.op(I::LocalSet(left));
    b.op(I::Br(0));
    b.op(I::End);
    b.op(I::End);
    b.op(I::End);
}

fn eq_functions(prefix: &str, eqs: &[i32]) -> Vec<String> {
    eqs.iter().map(|index| format!("{prefix}_eqFunction_{index}")).collect()
}

/// `params` pointers and the index of the function to call.
fn select_signature(params: usize) -> Vec<VTy> {
    let mut sig = vec![VTy::Ptr; params];
    sig.push(VTy::I32);
    sig
}

/// `<list>_select(params..., k)`: call `functions[k]`, which C calls through a
/// table of their addresses. A decision tree on `k` with direct calls, in parts:
/// wasmtime compiles an entry for every function in a table.
fn select_works(list: &str, functions: &[String], params: usize) -> Vec<Work> {
    const PART: usize = 256;
    fn tree(b: &mut Body, k: u32, scale: usize, lo: usize, hi: usize, leaf: &mut dyn FnMut(&mut Body, usize)) {
        match hi - lo {
            0 => {}
            1 => leaf(b, lo),
            _ => {
                let mid = (lo + hi) / 2;
                b.op(I::LocalGet(k));
                b.op(I::I32Const((mid * scale) as i32));
                b.op(I::I32LtU);
                b.op(I::If(we::BlockType::Empty));
                tree(b, k, scale, lo, mid, leaf);
                b.op(I::Else);
                tree(b, k, scale, mid, hi, leaf);
                b.op(I::End);
            }
        }
    }
    let sig = select_signature(params);
    let k = params as u32;
    let mut work = Vec::new();
    let parts: Vec<&[String]> = functions.chunks(PART).collect();
    for (p, part) in parts.iter().enumerate() {
        let mut b = Body::new(&sig);
        let base = p * PART;
        tree(&mut b, k, 1, base, base + part.len(), &mut |b, i| {
            for l in 0..params {
                b.op(I::LocalGet(l as u32));
            }
            b.call(part[i - base].clone(), &sig[..params], None);
        });
        work.push(b.job(format!("{list}_select_{p}"), None));
    }
    let mut b = Body::new(&sig);
    tree(&mut b, k, PART, 0, parts.len(), &mut |b, p| {
        for l in 0..=params {
            b.op(I::LocalGet(l as u32));
        }
        b.call(format!("{list}_select_{p}"), &sig, None);
    });
    work.push(b.job(format!("{list}_select"), None));
    work
}

/// [`emit_selection`] with `simulationInfo->evalSelection`.
fn emit_system(b: &mut Body, info: u32, list: String) {
    emit_selection(b, info, c_offset!(abi::SIMULATION_INFO, evalSelection), list, 2);
}

/// A parameter equation `updateBoundParameters` sets in place, as C's
/// `selectScalarLiteralAssignments`; it has no equation function.
pub(super) fn literal_binding(eq: &SimCode::SimEqSystem) -> bool {
    match eq {
        SimCode::SimEqSystem::SES_SIMPLE_ASSIGN { exp, .. } => matches!(
            &**exp,
            DAE::Exp::ICONST { .. } | DAE::Exp::RCONST { .. } | DAE::Exp::BCONST { .. } | DAE::Exp::ENUM_LITERAL { .. }
        ),
        _ => false,
    }
}

/// `functionUpdateBoundParameters`: the assignments of literals with
/// `time_unvarying = 1`, then the other parameter equations. `None` when an
/// assignment cannot be lowered.
fn bound_parameters(
    sim_code: &SimCode::SimCode,
    prefix: &str,
    state: &State,
    literal: &dyn Fn(&SimCode::SimEqSystem) -> bool,
) -> Option<Vec<Work>> {
    use crate::Codegen::lower::c_runtime::emit_time_unvarying;
    let mut work = Vec::new();
    let others: Vec<i32> = lst(&sim_code.parameterEquations)
        .filter(|eq| !literal(eq))
        .filter(|eq| !matches!(&***eq, SimCode::SimEqSystem::SES_ALGORITHM { statements, .. } if statements.is_empty()))
        .filter_map(|eq| general_index(eq))
        .collect();
    let list = format!("{prefix}_eqs_updateBoundParameters");
    for spec in list_specs(prefix, list.clone(), &others, false) {
        work.push(spec_work(state, prefix, spec));
    }
    let mut bindings = Vec::new();
    for eq in lst(&sim_code.parameterEquations).filter(|eq| literal(eq)) {
        let SimCode::SimEqSystem::SES_SIMPLE_ASSIGN { cref, exp, .. } = &**eq else {
            return None;
        };
        bindings.push((cref.clone(), exp.clone()));
    }
    let mut main = FnCtx::new_native(state.sim.clone());
    let refs: Vec<(&DAE::ComponentRef, &DAE::Exp)> = bindings.iter().map(|(c, e)| (&**c, &**e)).collect();
    let rest = crate::Codegen::lower::c_runtime::emit_literal_parameters(&mut main, &refs).ok()?;
    let mut parts = Vec::new();
    for (k, chunk) in rest.chunks(super::native::PER_PART).enumerate() {
        let mut ctx = FnCtx::new_native(state.sim.clone());
        for (cref, exp) in chunk.iter().map(|&i| &bindings[i]) {
            let lhs = DAE::Exp::CREF {
                componentRef: cref.clone(),
                ty: t_real(),
            };
            ctx.sim_assign(&lhs, exp).ok()?;
            emit_time_unvarying(&mut ctx, cref).ok()?;
        }
        let (locals, ops) = ctx.finish_native();
        let name = format!("{prefix}_updateBoundParameters_{k}");
        work.push(Work::Function(Job {
            name: name.clone(),
            params: vec![VTy::Ptr; 2],
            result: None,
            locals,
            ops,
            agg: None,
        }));
        parts.push(name);
    }
    let mut ctx = main;
    for name in parts {
        ctx.emit(I::LocalGet(0));
        ctx.emit(I::LocalGet(1));
        ctx.emit(Op::CCall(Arc::new(CFn {
            name: name.into(),
            params: (&[VTy::Ptr, VTy::Ptr][..]).into(),
            result: None,
            agg: None,
        })));
    }
    let destructors = ext_obj_destructors(sim_code)?;
    if !destructors.is_empty() {
        let ext_objs = c_offset!(abi::SIMULATION_INFO, extObjs) as u32;
        ctx.emit(I::LocalGet(0));
        ctx.emit(Op::PtrLoad(c_offset!(abi::DATA, simulationInfo) as u32));
        ctx.emit(Op::PtrLoad(ext_objs));
        ctx.emit(I::I32Eqz);
        ctx.emit(I::I32Eqz);
        ctx.emit(I::If(we::BlockType::Empty));
        emit_destructors(&mut |op| ctx.emit(op), destructors.iter());
        ctx.emit(I::End);
    }
    ctx.emit(I::LocalGet(0));
    ctx.emit(I::LocalGet(1));
    ctx.emit(Op::CCall(Arc::new(CFn {
        name: list.into(),
        params: (&[VTy::Ptr, VTy::Ptr][..]).into(),
        result: None,
        agg: None,
    })));
    ctx.emit(I::I32Const(0));
    let (locals, ops) = ctx.finish_native();
    work.push(Work::Function(Job {
        name: format!("{prefix}_updateBoundParameters"),
        params: vec![VTy::Ptr; 2],
        result: Some(VTy::I32),
        locals,
        ops,
        agg: None,
    }));
    Some(work)
}

/// `functionRemovedInitialEquations`: a residual is checked in the context
/// "other", the other equations are called.
fn removed_initial(sim_code: &SimCode::SimCode, prefix: &str, state: &State) -> Option<Work> {
    use crate::Codegen::lower::c_runtime;
    let sim = SimCtx {
        c_context: CContext::Other,
        ..state.sim.clone()
    };
    let mut ctx = FnCtx::new_native(sim);
    in_return_block(&mut ctx, |ctx| {
        for eq in lst(&sim_code.removedInitialEquations) {
            match &**eq {
                SimCode::SimEqSystem::SES_RESIDUAL { exp, .. } if matches!(&**exp, DAE::Exp::SCONST { .. }) => {}
                SimCode::SimEqSystem::SES_RESIDUAL { exp, .. } => {
                    c_runtime::emit_removed_residual(ctx, exp).ok()?;
                }
                SimCode::SimEqSystem::SES_FOR_RESIDUAL { .. } => return None,
                SimCode::SimEqSystem::SES_ALGORITHM { statements, .. } if statements.is_empty() => {}
                other => {
                    ctx.emit(I::LocalGet(0));
                    ctx.emit(I::LocalGet(1));
                    ctx.emit(Op::CCall(Arc::new(CFn {
                        name: format!("{prefix}_eqFunction_{}", general_index(other)?).into(),
                        params: (&[VTy::Ptr, VTy::Ptr][..]).into(),
                        result: None,
                        agg: None,
                    })));
                }
            }
        }
        Some(())
    })?;
    ctx.emit(I::I32Const(0));
    let (locals, ops) = ctx.finish_native();
    Some(Work::Function(Job {
        name: format!("{prefix}_functionRemovedInitialEquations"),
        params: vec![VTy::Ptr; 2],
        result: Some(VTy::I32),
        locals,
        ops,
        agg: None,
    }))
}

/// `initializeStateSets(nStateSets, statesetData, data)` and the inner
/// function that it calls.
fn state_sets(sim_code: &SimCode::SimCode, prefix: &str, state: &State) -> Option<Vec<Work>> {
    let inner = format!("{prefix}_initializeStateSets_all");
    let mut ctx = FnCtx::new_native_params(state.sim.clone(), 4);
    for (i, set) in lst(&sim_code.stateSets).enumerate() {
        crate::Codegen::lower::c_runtime::emit_state_set(&mut ctx, i as u32, set, prefix).ok()?;
    }
    let (locals, ops) = ctx.finish_native();
    let mut b = Body::new(&[VTy::I32, VTy::Ptr, VTy::Ptr]);
    b.op(I::LocalGet(2));
    b.op(Op::CSize(0));
    b.op(I::LocalGet(1));
    b.op(I::LocalGet(0));
    b.call(inner.clone(), &[VTy::Ptr, VTy::Ptr, VTy::Ptr, VTy::I32], None);
    Some(vec![
        Work::Function(Job {
            name: inner,
            params: vec![VTy::Ptr, VTy::Ptr, VTy::Ptr, VTy::I32],
            result: None,
            locals,
            ops,
            agg: None,
        }),
        b.job(format!("{prefix}_initializeStateSets"), None),
    ])
}

/// `contextDAEmode`: the residual and auxiliary variables of DAE mode are in
/// `daeModeData`. An array variable starts at its index.
pub(super) fn dae_slots(
    dae: &SimCode::DaeModeData,
) -> Result<(
    Arc<HashMap<String, crate::Codegen::lower::SimSlot>>,
    HashMap<String, crate::Codegen::lower::ArrayGroup>,
)> {
    use crate::Codegen::lower::c_data::{DAE_AUX_OFF, DAE_RESIDUAL_OFF};
    use crate::Codegen::lower::{ArrayGroup, Neg, SimSlot, WTy};
    let mut slots = HashMap::default();
    let mut groups = HashMap::default();
    for (list, region) in [(&dae.residualVars, DAE_RESIDUAL_OFF), (&dae.auxiliaryVars, DAE_AUX_OFF)] {
        for sv in lst(list) {
            let index = u32::try_from(sv.index).map_err(|_| "Codegen: DAE mode variable without an index")?;
            let slot = |k: u32| SimSlot {
                off: SimOff::from(region + 8 * (index + k)),
                wty: WTy::F64,
                negate: Neg::None,
                heap: false,
                pre: 0,
            };
            let key = sim_cref_key(&sv.name)?;
            let dims = dae_var_dims(sv)?;
            if dims.is_empty() {
                slots.insert(key, slot(0));
                continue;
            }
            for (k, idx) in super::var_map::row_major_indices(&dims).into_iter().enumerate() {
                let element = super::var_map::cref_with_indices(&sv.name, &idx);
                slots.insert(sim_cref_key(&element)?, slot(k as u32));
            }
            let n: u32 = dims.iter().product();
            groups.insert(
                key,
                ArrayGroup {
                    base_off: slot(0).off,
                    wty: WTy::F64,
                    heap: false,
                    dims: dims.iter().map(|&d| Sz::lit(d as i64)).collect(),
                    total: Sz::lit(n as i64),
                },
            );
        }
    }
    Ok((Arc::new(slots), groups))
}

/// The dimensions of a variable of DAE mode, empty for a scalar.
fn dae_var_dims(sv: &SimCodeVar::SimVar) -> Result<Vec<u32>> {
    if scalarized() && !matches!(&*sv.type_, DAE::Type::T_ARRAY { .. }) {
        return Ok(Vec::new());
    }
    super::var_map::array_dims_of(&sv.numArrayElement)
}

/// The functions of `simulationFile_dae` in DAE mode: the equations of the
/// residuals, `evaluateDAEResiduals` and `initializeDAEmodeData`.
fn dae_functions(dae: &SimCode::DaeModeData, prefix: &str, state: &State, done: &HashSet<i32>) -> Option<Vec<Work>> {
    use super::equations::eq_attr_of;
    use super::native::{emit_model_call, lower_one};
    use crate::Codegen::lower::Neg;
    use abi::DAEMODE_DATA as D;
    use openmodelica_backend_types::BackendDAE::EquationKind;
    let mut work = Vec::new();
    let sim = SimCtx {
        c_context: CContext::Simulation,
        ..state.sim.clone()
    };
    // `equationNames_` of `contextDAEmode`: an equation without attributes
    // keeps the stages of the one before.
    let mut stages = 15;
    let mut equations = Vec::new();
    for eq in lst(&dae.daeEquations).flat_map(|part| lst(part)) {
        if matches!(&**eq, SimCode::SimEqSystem::SES_ALGORITHM { statements, .. } if statements.is_empty()) {
            continue;
        }
        let mut discrete = false;
        if let Some(attr) = eq_attr_of(eq) {
            let ev = &attr.evalStages;
            stages = ev.dynamicEval as i32
                | (ev.algebraicEval as i32) << 1
                | (ev.zerocrossEval as i32) << 2
                | (ev.discreteEval as i32) << 3;
            discrete = matches!(attr.kind, EquationKind::DISCRETE_EQUATION);
        }
        let index = general_index(eq)?;
        let is_done = done.contains(&index);
        // The integrator needs the dynamic stage far more often than the others.
        let inline = !is_done && stages & 1 != 0 && matches!(&**eq, SimCode::SimEqSystem::SES_SIMPLE_ASSIGN { .. });
        equations.push(((stages, discrete), index, inline.then_some(eq)));
        if is_done || inline {
            continue;
        }
        let mut ctx = FnCtx::new_native(sim.clone());
        noted(lower_one(&mut ctx, eq, index))?;
        let (locals, ops) = ctx.finish_native();
        work.push(Work::Function(Job::equation(
            format!("{prefix}_eqFunction_{index}"),
            locals,
            ops,
        )));
    }

    // `evaluateDAEResiduals(data, threadData, currentEvalStage)`, in parts.
    const SIM_TIMER_DAE: i32 = 15;
    const PARAMS: [VTy; 3] = [VTy::Ptr, VTy::Ptr, VTy::I32];
    let part_ops = crate::Codegen::lower::c_systems::split_ops() / 16;
    let mut parts = Vec::new();
    let mut rest = &equations[..];
    while !rest.is_empty() {
        let mut ctx = FnCtx::new_native_params(sim.clone(), PARAMS.len() as u32);
        let not_discrete = ctx.alloc_temp(VTy::I32);
        ctx.emit(I::LocalGet(2));
        ctx.emit(Op::CSymbol("EVAL_DISCRETE"));
        ctx.emit(I::I32Load(mem_arg(0, 2)));
        ctx.emit(I::I32Ne);
        ctx.emit(I::LocalSet(not_discrete));
        // One test for equations with the same stages: most of them are skipped.
        let mut open = None;
        while let [(when, index, inline), tail @ ..] = rest
            && (open.is_none() || ctx.instr_len() < part_ops)
        {
            if open != Some(*when) {
                if open.replace(*when).is_some() {
                    ctx.emit(I::End);
                }
                // `(evalStages & currentEvalStage) && !((currentEvalStage != EVAL_DISCRETE) ? discrete : 0)`
                let (stages, discrete) = *when;
                ctx.emit(I::I32Const(stages));
                ctx.emit(I::LocalGet(2));
                ctx.emit(I::I32And);
                ctx.emit(I::I32Const(0));
                ctx.emit(I::I32Ne);
                if discrete {
                    ctx.emit(I::LocalGet(not_discrete));
                    ctx.emit(I::I32Eqz);
                    ctx.emit(I::I32And);
                }
                ctx.emit(I::If(we::BlockType::Empty));
            }
            match inline {
                Some(eq) => {
                    ctx.assume_unchecked();
                    noted(lower_one(&mut ctx, eq, *index))?;
                }
                None => emit_model_call(&mut ctx, format!("{prefix}_eqFunction_{index}")),
            }
            rest = tail;
        }
        ctx.emit(I::End);
        let (locals, ops) = ctx.finish_native();
        let name = format!("{prefix}_evaluateDAEResiduals_part{}", parts.len());
        parts.push(name.clone());
        work.push(Work::Function(Job {
            params: PARAMS.to_vec(),
            ..Job::equation(name, locals, ops)
        }));
    }
    let mut b = Body::new(&PARAMS);
    let info = b.simulation_info();
    b.count(info, c_offset!(abi::SIMULATION_INFO, callStatistics.functionEvalDAE));
    b.timer("rt_tick", SIM_TIMER_DAE, None);
    for part in parts {
        for param in 0..PARAMS.len() as u32 {
            b.op(I::LocalGet(param));
        }
        b.call(part, &PARAMS, None);
    }
    b.timer("rt_accumulate", SIM_TIMER_DAE, Some(VTy::F64));
    b.op(I::I32Const(0));
    work.push(b.job(format!("{prefix}_evaluateDAEResiduals"), Some(VTy::I32)));

    // `initializeDAEmodeData(data, daeModeData)`.
    let Some(jm) = &dae.sparsityPattern else {
        let mut b = Body::model();
        b.op(I::I32Const(-1));
        work.push(b.job(format!("{prefix}_initializeDAEmodeData"), Some(VTy::I32)));
        return Some(work);
    };
    let resizable = matches!(&jm.sparsityMatrix, SimCode::Sparsity::SPARSITY { .. });
    let mut b = Body::new(&[VTy::Ptr; 2]);
    let count = |list: &List<metamodelica::Ref<SimCodeVar::SimVar>>| {
        lst(list)
            .map(|v| super::nls_jac::sim_var_scalar_count(v))
            .sum::<Option<usize>>()
    };
    let n_res = count(&dae.residualVars)? as i32;
    let n_aux = count(&dae.auxiliaryVars)? as i32;
    // `crefToIndex`: the position of each algebraic unknown in realVars.
    let c = state.sim.c_data.clone();
    let mut alg = Vec::new();
    for v in lst(&dae.algebraicVars) {
        let dims = dae_var_dims(v).ok()?;
        let elements = match dims.is_empty() {
            true => vec![v.name.clone()],
            false => super::var_map::row_major_indices(&dims)
                .iter()
                .map(|idx| super::var_map::cref_with_indices(&v.name, idx))
                .collect(),
        };
        for element in elements {
            let slot = state.sim.vars.get(&sim_cref_key(&element).ok()?)?;
            let (region, rel) = c.resolve(plain_off(slot.off).ok()?).ok()?;
            if region != crate::Codegen::lower::c_data::CRegion::RealVars || slot.negate != Neg::None {
                crate::Codegen::lower::note_decline(|| "DAE mode algebraic unknown outside realVars".to_string());
                return None;
            }
            alg.push((rel / 8) as i32);
        }
    }
    let long = |b: &mut Body, field: usize, value: i32| {
        b.op(I::LocalGet(1));
        b.op(Op::CLong(value));
        b.op(match crate::Codegen::lower::c_layout::long_size() {
            8 => Op::PtrStore(field as u32),
            _ => I::I32Store(mem_arg(field as u32, 2)).into(),
        });
    };
    long(&mut b, c_offset!(D, nResidualVars), n_res);
    long(&mut b, c_offset!(D, nAlgebraicDAEVars), alg.len() as i32);
    long(&mut b, c_offset!(D, nAuxiliaryVars), n_aux);
    let malloc = |b: &mut Body, field: usize, bytes: u32| {
        b.op(I::LocalGet(1));
        b.op(Op::CSize(bytes));
        b.call("malloc", &[VTy::Ptr], Some(VTy::Ptr));
        b.op(Op::PtrStore(field as u32));
    };
    malloc(&mut b, c_offset!(D, residualVars), 8 * n_res as u32);
    malloc(&mut b, c_offset!(D, auxiliaryVars), 8 * n_aux as u32);
    b.op(I::LocalGet(1));
    b.op(Op::CFnAddr(Arc::new(CFn {
        name: format!("{prefix}_evaluateDAEResiduals").into(),
        params: (&[VTy::Ptr, VTy::Ptr, VTy::I32][..]).into(),
        result: Some(VTy::I32),
        agg: None,
    })));
    b.op(Op::PtrStore(c_offset!(D, evaluateDAEResiduals) as u32));
    malloc(&mut b, c_offset!(D, algIndexes), 4 * alg.len() as u32);
    if !alg.is_empty() {
        b.op(I::LocalGet(1));
        b.op(Op::PtrLoad(c_offset!(D, algIndexes) as u32));
        b.op(Op::CInts(alg.clone().into()));
        b.op(Op::CSize(4 * alg.len() as u32));
        b.call("memcpy", &[VTy::Ptr; 3], Some(VTy::Ptr));
        b.op(I::Drop);
    }
    if resizable {
        // `initializeDAEmodeDataResizable`.
        let n_cols = super::nls_jac::jac_seed_scalar_count(jm)?;
        let dims = (n_cols, n_res as usize);
        emit_pattern_from_pairs(&mut b, 1, c_offset!(D, sparsePattern), jm, dims, dims)?;
        b.op(I::LocalGet(1));
        b.op(Op::PtrLoad(c_offset!(D, sparsePattern) as u32));
        b.op(I::I32Const(n_cols as i32));
        b.call("sortSparseColumns", &[VTy::Ptr, VTy::I32], None);
    } else {
        emit_sparse_pattern_alloc(&mut b, 1, c_offset!(D, sparsePattern), jm)?;
    }
    b.op(I::I32Const(0));
    work.push(b.job(format!("{prefix}_initializeDAEmodeData"), Some(VTy::I32)));
    Some(work)
}

/// `body` in the `_return:` block of a C function, then the release of the
/// array temporaries that it made.
fn in_return_block<T>(ctx: &mut FnCtx, body: impl FnOnce(&mut FnCtx) -> Option<T>) -> Option<T> {
    ctx.emit(I::Block(we::BlockType::Empty));
    ctx.c_return = Some(ctx.ctrl_depth());
    let out = body(ctx)?;
    ctx.emit(I::End);
    ctx.c_return = None;
    let slots = ctx.c_slots.clone();
    crate::Codegen::lower::c_arrays::release_slots(ctx, &slots);
    Some(out)
}

/// What a function of `simulationFile_lnz` does.
enum Frame {
    /// `return "<text>";`
    Text(String),
    /// `errorStreamPrint(OMC_LOG_STDOUT, 0, "<msg>"); return "";`
    Message(String),
}

/// The function `name` of the C code `c` of `simulationFile_lnz`.
fn linear_model_frame(c: &str, name: &str) -> Option<Frame> {
    let head = format!("const char *{name}(void)");
    let mut rest = c[c.find(&head)? + head.len()..]
        .trim_start()
        .strip_prefix('{')?
        .trim_start();
    let message = match rest.strip_prefix("errorStreamPrint(OMC_LOG_STDOUT, 0,") {
        Some(after) => {
            let (msg, after) = c_string_literals(after)?;
            rest = after.trim_start().strip_prefix(");")?.trim_start();
            Some(msg)
        }
        None => None,
    };
    let (text, after) = c_string_literals(rest.strip_prefix("return")?)?;
    after.trim_start().strip_prefix(';')?.trim_start().strip_prefix('}')?;
    Some(match message {
        Some(msg) if text.is_empty() => Frame::Message(msg),
        Some(_) => return None,
        None => Frame::Text(text),
    })
}

/// The value of the C string literals at the start of `s`, one after the
/// other, and the text after them.
fn c_string_literals(mut s: &str) -> Option<(String, &str)> {
    let mut out = String::new();
    let mut any = false;
    while let Some(lit) = s.trim_start().strip_prefix('"') {
        any = true;
        let mut chars = lit.char_indices();
        let end = loop {
            match chars.next()? {
                (i, '"') => break i,
                (_, '\\') => match chars.next()?.1 {
                    'n' => out.push('\n'),
                    't' => out.push('\t'),
                    'r' => out.push('\r'),
                    c @ ('"' | '\\' | '\'' | '?') => out.push(c),
                    _ => return None,
                },
                (_, c) => out.push(c),
            }
        };
        s = &lit[end + 1..];
    }
    any.then_some((out, s))
}

/// The value of `r`; its error is noted as the reason of a decline.
fn noted<T>(r: metamodelica::Result<T>) -> Option<T> {
    r.map_err(|e| {
        let detail = crate::Codegen::lower::take_decline_detail();
        note_decline(|| match detail {
            Some(detail) => format!("{e}: {detail}"),
            None => e.to_string(),
        })
    })
    .ok()
}

thread_local! {
    static DECLINED: std::cell::RefCell<Vec<String>> = const { std::cell::RefCell::new(Vec::new()) };
}

/// Why a part of the model is not lowered; with `OMC_NATIVE_STATS=2` also
/// printed.
pub(super) fn glue_declined(prefix: &str, why: &str) {
    if std::env::var("OMC_NATIVE_STATS").is_ok_and(|v| v == "2") {
        eprintln!("Codegen:   {prefix}: declined: {why}");
    }
    DECLINED.with(|d| d.borrow_mut().push(why.to_string()));
}

/// What [`glue_declined`] noted since the last call, each reason once.
pub(super) fn take_declined() -> Vec<String> {
    let mut declined = DECLINED.with(|d| core::mem::take(&mut *d.borrow_mut()));
    let mut seen = HashSet::default();
    declined.retain(|why| seen.insert(why.clone()));
    declined
}

/// What `lower` makes of the part `what` of the model. When it makes nothing
/// and notes no reason, the reason is that `what` is not lowered.
fn part<T>(prefix: &str, what: &str, lower: impl FnOnce() -> Option<T>) -> Option<T> {
    let before = DECLINED.with(|d| d.borrow().len());
    let made = lower();
    if made.is_none() && DECLINED.with(|d| d.borrow().len()) == before {
        glue_declined(prefix, &format!("{what} not lowered"));
    }
    made
}

/// The functions of `simulationFile_syn`, or `None` when an equation of a
/// clocked partition is not lowered.
fn synchronous(sim_code: &SimCode::SimCode, prefix: &str, state: &State, done: &HashSet<i32>) -> Option<Vec<Work>> {
    use crate::Codegen::lower::c_clocks::{self, long_vty};
    let partitions: Vec<&SimCode::ClockedPartition> = lst(&sim_code.clockedPartitions).collect();
    let mut work = Vec::new();
    let mut systems: Vec<Vec<String>> = Vec::new();
    let mut save_pre = Vec::new();
    for (b, partition) in partitions.iter().enumerate() {
        let mut subs = Vec::new();
        for (s, sub) in lst(&partition.subPartitions).enumerate() {
            let eqs: Vec<_> = lst(&sub.equations).chain(lst(&sub.removedEquations)).collect();
            if !eqs.iter().all(|eq| is_native(eq, done)) {
                glue_declined(prefix, "a clocked equation that is not lowered");
                return None;
            }
            let indices: Vec<i32> = eqs
                .iter()
                .filter(|eq| !matches!(&****eq, SimCode::SimEqSystem::SES_ALGORITHM { statements, .. } if statements.is_empty()))
                .filter_map(|eq| general_index(eq))
                .collect();
            let name = format!("{prefix}_eqs_synchronous_{b}_{s}");
            for spec in list_specs(prefix, name.clone(), &indices, false) {
                work.push(spec_work(state, prefix, spec));
            }
            subs.push(name);
            for (var, _) in lst(&sub.vars) {
                if matches!(
                    var.aliasvar,
                    openmodelica_simcode_types::SimCodeVar::AliasVariable::NOALIAS
                ) {
                    save_pre.push(var.clone());
                }
            }
        }
        systems.push(subs);
    }

    let other = || SimCtx {
        c_context: CContext::Other,
        ..state.sim.clone()
    };
    let mut ctx = FnCtx::new_native(other());
    c_clocks::emit_init_synchronous(&mut ctx, &partitions).ok()?;
    let (locals, ops) = ctx.finish_native();
    work.push(Work::Function(Job {
        name: format!("{prefix}_function_initSynchronous"),
        params: vec![VTy::Ptr; 2],
        result: None,
        locals,
        ops,
        agg: None,
    }));

    let mut ctx = FnCtx::new_native_params(other(), 3);
    for (b, partition) in partitions.iter().enumerate() {
        ctx.emit(I::LocalGet(2));
        ctx.emit(Op::CLong(b as i32));
        ctx.emit(I::I32Eq);
        ctx.emit(I::If(we::BlockType::Empty));
        c_clocks::emit_update_partition(&mut ctx, b as u32, &partition.baseClock).ok()?;
        ctx.emit(I::Return);
        ctx.emit(I::End);
    }
    ctx.emit(I::I32Const(0));
    ctx.emit(I::LocalGet(2));
    ctx.emit(Op::CCall(Arc::new(CFn::runtime_owned(
        "omc_unknown_base_partition",
        &[VTy::I32, long_vty()],
        None,
    ))));
    let (locals, ops) = ctx.finish_native();
    work.push(Work::Function(Job {
        name: format!("{prefix}_function_updateSynchronous"),
        params: vec![VTy::Ptr, VTy::Ptr, long_vty()],
        result: None,
        locals,
        ops,
        agg: None,
    }));

    let mut b = Body::new(&[VTy::Ptr, VTy::Ptr, long_vty(), long_vty()]);
    let unknown = |b: &mut Body, kind: i32, idx: u32| {
        b.op(I::I32Const(kind));
        b.op(I::LocalGet(idx));
        b.call("omc_unknown_base_partition", &[VTy::I32, long_vty()], None);
        b.op(I::I32Const(1));
        b.op(I::Return);
    };
    for (base, subs) in systems.iter().enumerate() {
        // `functionSystemsSynchronous` gives a partition without sub-partitions
        // the case 0 of the base clocks.
        let (base, subs) = match subs.is_empty() {
            true => (0, &[][..]),
            false => (base, &subs[..]),
        };
        b.op(I::LocalGet(2));
        b.op(Op::CLong(base as i32));
        b.op(I::I32Eq);
        b.op(I::If(we::BlockType::Empty));
        for (s, name) in subs.iter().enumerate() {
            b.op(I::LocalGet(3));
            b.op(Op::CLong(s as i32));
            b.op(I::I32Eq);
            b.op(I::If(we::BlockType::Empty));
            b.call_model(name.clone());
            b.op(I::I32Const(0));
            b.op(I::Return);
            b.op(I::End);
        }
        if subs.is_empty() {
            b.op(I::I32Const(0));
            b.op(I::Return);
        } else {
            unknown(&mut b, 2, 3);
        }
        b.op(I::End);
    }
    unknown(&mut b, 1, 2);
    b.op(I::I32Const(1));
    work.push(b.job(format!("{prefix}_function_equationsSynchronous"), Some(VTy::I32)));

    let mut ctx = FnCtx::new_native(state.sim.clone());
    for var in &save_pre {
        let ty = var.type_.clone();
        let lhs = DAE::Exp::CREF {
            componentRef: var.name.clone(),
            ty: ty.clone(),
        };
        let rhs = DAE::Exp::CREF {
            componentRef: crate::Codegen::lower::pre_cref(&var.name),
            ty,
        };
        ctx.sim_assign(&lhs, &rhs).ok()?;
    }
    let (locals, ops) = ctx.finish_native();
    work.push(Work::Function(Job {
        name: format!("{prefix}_function_savePreSynchronous"),
        params: vec![VTy::Ptr; 2],
        result: None,
        locals,
        ops,
        agg: None,
    }));
    Some(work)
}

/// `function_storeSpatialDistribution`, which returns
/// `OMC_ERROR_RAISED() ? -1 : 0`, and `function_initSpatialDistribution`.
fn spatial_functions(sim_code: &SimCode::SimCode, prefix: &str, state: &State) -> Option<Vec<Work>> {
    let ops = super::aux_fns::spatial_ops(sim_code);
    let mut work = Vec::new();
    for (name, init) in [
        ("function_storeSpatialDistribution", false),
        ("function_initSpatialDistribution", true),
    ] {
        let mut ctx = FnCtx::new_native(state.sim.clone());
        in_return_block(&mut ctx, |ctx| match init {
            true => ctx.emit_init_spatial(0, &ops).ok(),
            false => ctx.emit_store_spatial(&ops).ok(),
        })?;
        ctx.emit(I::I32Const(0));
        if !init {
            ctx.emit_thread_data();
            ctx.emit(I::I32Load(mem_arg(crate::Codegen::lower::c_data::error_state(), 2)));
            ctx.emit(I::I32Eqz);
            ctx.emit(I::I32Eqz);
            ctx.emit(I::I32Sub);
        }
        let (locals, ops) = ctx.finish_native();
        work.push(Work::Function(Job {
            name: format!("{prefix}_{name}"),
            params: vec![VTy::Ptr; 2],
            result: Some(VTy::I32),
            locals,
            ops,
            agg: None,
        }));
    }
    Some(work)
}

/// `storeDelayedExpression(data, threadData, index, e, delay, delayMax)` for
/// each `delay(...)`.
fn store_delayed(sim_code: &SimCode::SimCode, prefix: &str, state: &State) -> Option<Work> {
    let delayed = super::aux_fns::delayed_exps(sim_code).ok()?;
    let mut ctx = FnCtx::new_native(state.sim.clone());
    in_return_block(&mut ctx, |ctx| ctx.emit_store_delayed(&delayed).ok())?;
    ctx.emit(I::I32Const(0));
    let (locals, ops) = ctx.finish_native();
    Some(Work::Function(Job {
        name: format!("{prefix}_function_storeDelayed"),
        params: vec![VTy::Ptr; 2],
        result: Some(VTy::I32),
        locals,
        ops,
        agg: None,
    }))
}

/// The external objects of the model: the index in `extObjs` and the C name
/// of the destructor of each.
fn ext_obj_destructors(sim_code: &SimCode::SimCode) -> Option<Vec<(u32, String)>> {
    use openmodelica_backend_types::BackendDAE::VarKind;
    let slots: HashMap<String, u32> = svs(&sim_code.modelInfo.vars.extObjVars)
        .enumerate()
        .map(|(i, v)| Some((sim_cref_key(&v.name).ok()?, i as u32)))
        .collect::<Option<_>>()?;
    svs(&sim_code.extObjInfo.vars)
        .map(|v| {
            let VarKind::EXTOBJ { fullClassName } = &v.varKind else {
                return None;
            };
            let mut name = String::from("omc_");
            crate::Codegen::lower::c_runtime::underscore_path(&fullClassName, &mut name);
            Some((*slots.get(&sim_cref_key(&v.name).ok()?)?, format!("{name}_destructor")))
        })
        .collect()
}

/// `if (extObjs[i]) { <destructor>(threadData, extObjs[i]); }` for each.
fn emit_destructors<'d>(emit: &mut dyn FnMut(Op), destructors: impl Iterator<Item = &'d (u32, String)>) {
    let ext_obj = |emit: &mut dyn FnMut(Op), index: u32| {
        emit(I::LocalGet(0).into());
        emit(Op::PtrLoad(c_offset!(abi::DATA, simulationInfo) as u32));
        emit(Op::PtrLoad(c_offset!(abi::SIMULATION_INFO, extObjs) as u32));
        emit(Op::PtrLoad(ptr_size() * index));
    };
    for (index, destructor) in destructors {
        ext_obj(emit, *index);
        emit(I::I32Eqz.into());
        emit(I::I32Eqz.into());
        emit(I::If(we::BlockType::Empty).into());
        emit(I::LocalGet(1).into());
        ext_obj(emit, *index);
        emit(Op::CCall(Arc::new(CFn {
            name: destructor.clone().into(),
            params: (&[VTy::Ptr, VTy::Ptr][..]).into(),
            result: None,
            agg: None,
        })));
        emit(I::End.into());
    }
}

/// The equations of the `min`, `max` and `nominal` attributes, as
/// `functionUpdateBoundVariableAttributesFunctions` writes them in
/// `contextOther`, and their indices in that order; `None` when one is not
/// lowered.
fn attribute_equations(sim_code: &SimCode::SimCode, prefix: &str, state: &State) -> Option<(Vec<Work>, [Vec<i32>; 3])> {
    use crate::Codegen::lower::c_runtime::emit_attribute_assign;
    let mut work = Vec::new();
    let mut calls: [Vec<i32>; 3] = Default::default();
    let lists = [
        (&sim_code.minValueEquations, "min"),
        (&sim_code.maxValueEquations, "max"),
        (&sim_code.nominalValueEquations, "nominal"),
    ];
    for (k, (list, attribute)) in lists.into_iter().enumerate() {
        for eq in lst(list) {
            let SimCode::SimEqSystem::SES_SIMPLE_ASSIGN { index, cref, exp, .. } = &**eq else {
                return None;
            };
            let sim = SimCtx {
                c_context: CContext::Other,
                ..state.sim.clone()
            };
            let mut ctx = FnCtx::new_native(sim);
            ctx.eq = *index;
            in_return_block(&mut ctx, |ctx| emit_attribute_assign(ctx, cref, exp, attribute).ok())?;
            let (locals, ops) = ctx.finish_native();
            work.push(Work::Function(Job::equation(
                format!("{prefix}_eqFunction_{index}"),
                locals,
                ops,
            )));
            calls[k].push(*index);
        }
    }
    Some((work, calls))
}

/// The functions of `simulationFile_evt`, or `None` when one of them is not
/// lowered. Zero crossings in for-loops are not lowered.
fn events(sim_code: &SimCode::SimCode, prefix: &str, state: &State, done: &HashSet<i32>) -> Option<Vec<Work>> {
    use crate::Codegen::lower::c_events;
    use openmodelica_backend_types::BackendDAE;
    use openmodelica_codegen_util::SimCodeCodegenUtil;
    let mut work = Vec::new();
    let pointer_job = |ctx: FnCtx, name: &str, params: Vec<VTy>, result: Option<VTy>| {
        let (locals, ops) = ctx.finish_native();
        Work::Function(Job {
            name: format!("{prefix}_{name}"),
            params,
            result,
            locals,
            ops,
            agg: None,
        })
    };

    let mut samples = Vec::new();
    for event in lst(&sim_code.timeEvents) {
        if let BackendDAE::TimeEvent::SAMPLE_TIME_EVENT {
            index,
            startExp,
            intervalExp,
            iter,
        } = event
        {
            let iters = iter.as_ref().map(|it| lst(it).cloned().collect()).unwrap_or_default();
            samples.push((*index, startExp.clone(), intervalExp.clone(), iters));
        }
    }
    let mut ctx = FnCtx::new_native(state.sim.clone());
    in_return_block(&mut ctx, |ctx| noted(c_events::emit_init_sample(ctx, &samples)))?;
    work.push(pointer_job(ctx, "function_initSample", vec![VTy::Ptr; 2], None));

    // The zero crossings and the relations, one for each iteration of a loop
    // (C's `forIteratorBody`), and whether in a loop.
    type Entry = (metamodelica::Ref<DAE::Exp>, bool);
    fn expand(list: &List<BackendDAE::ZeroCrossing>) -> Option<Vec<Entry>> {
        let mut out = Vec::new();
        for zc in lst(list) {
            if zc.iter.is_none() {
                let exp = SimCodeCodegenUtil::stripAsubIfNoIter(zc.relation_.clone(), false);
                out.push((exp, false));
                continue;
            }
            let exps = super::events::expand_iter_crossing_c(&zc.relation_, &zc.iter).ok()?;
            out.extend(exps.into_iter().map(|exp| (exp, true)));
        }
        Some(out)
    }
    let crossing_entries = expand(&sim_code.zeroCrossings)?;
    let relation_entries = expand(&sim_code.relations)?;
    let crossings: Vec<metamodelica::Ref<DAE::Exp>> = crossing_entries.iter().map(|e| e.0.clone()).collect();
    let relations: Vec<metamodelica::Ref<DAE::Exp>> = relation_entries.iter().map(|e| e.0.clone()).collect();

    // `function_ZeroCrossingsEquations`.
    let eqs: Vec<i32> = lst(&sim_code.equationsForZeroCrossings)
        .map(|eq| general_index(eq))
        .collect::<Option<_>>()?;
    let list = format!("{prefix}_eqs_zeroCrossingsEquations");
    let fuse = fuse(eqs.len()) && eqs.iter().all(|index| done.contains(index));
    for spec in list_specs(prefix, list.clone(), &eqs, fuse) {
        work.push(spec_work(state, prefix, spec));
    }
    let mut b = Body::model();
    let info = b.simulation_info();
    b.count(
        info,
        c_offset!(abi::SIMULATION_INFO, callStatistics.functionZeroCrossingsEquations),
    );
    b.call_model(list);
    b.op(I::I32Const(0));
    work.push(b.job(format!("{prefix}_function_ZeroCrossingsEquations"), Some(VTy::I32)));

    // `function_ZeroCrossings(data, threadData, gout)`.
    let mut pieces = Vec::new();
    if crossings.len() > c_events::ENTRIES_MAX {
        let mut position = 0;
        for (k, piece) in crossings.chunks(c_events::ENTRIES_MAX).enumerate() {
            let mut ctx = FnCtx::new_native_params(state.sim.clone(), 3);
            position = in_return_block(&mut ctx, |ctx| {
                noted(c_events::emit_zero_crossing_values(ctx, piece, position))
            })?;
            let name = format!("function_ZeroCrossings_{k}");
            work.push(pointer_job(ctx, &name, vec![VTy::Ptr; 3], None));
            pieces.push(format!("{prefix}_{name}"));
        }
    }
    let mut ctx = FnCtx::new_native_params(state.sim.clone(), 3);
    in_return_block(&mut ctx, |ctx| {
        noted(c_events::emit_zero_crossings(ctx, &crossings, &pieces))
    })?;
    ctx.emit(I::I32Const(0));
    work.push(pointer_job(
        ctx,
        "function_ZeroCrossings",
        vec![VTy::Ptr; 3],
        Some(VTy::I32),
    ));

    // `function_updateRelations(data, threadData, evalforZeroCross)`.
    let mut pieces = Vec::new();
    if relations.len() > c_events::ENTRIES_MAX {
        for (k, piece) in relations.chunks(c_events::ENTRIES_MAX).enumerate() {
            let first = k * c_events::ENTRIES_MAX;
            let mut names = Vec::new();
            for (context, kind) in [(CContext::ZeroCrossings, "zc"), (CContext::Other, "other")] {
                let mut ctx = FnCtx::new_native_params(state.sim.clone(), 2);
                in_return_block(&mut ctx, |ctx| {
                    noted(c_events::emit_relations(ctx, piece, first, context))
                })?;
                let name = format!("function_updateRelations_{kind}{k}");
                work.push(pointer_job(ctx, &name, vec![VTy::Ptr; 2], None));
                names.push(format!("{prefix}_{name}"));
            }
            let [zero_crossings, other] = <[String; 2]>::try_from(names).ok()?;
            pieces.push((zero_crossings, other));
        }
    }
    let mut ctx = FnCtx::new_native_params(state.sim.clone(), 3);
    in_return_block(&mut ctx, |ctx| {
        noted(c_events::emit_update_relations(ctx, &relations, &pieces))
    })?;
    ctx.emit(I::I32Const(0));
    work.push(pointer_job(
        ctx,
        "function_updateRelations",
        vec![VTy::Ptr, VTy::Ptr, VTy::I32],
        Some(VTy::I32),
    ));

    // `function_nextTimeEvent`.
    let mut triggers = Vec::new();
    for (exp, _) in relation_entries.iter().filter(|e| !e.1) {
        if let Some(trigger) = SimCodeCodegenUtil::timeEventTrigger(exp).ok()? {
            triggers.push(trigger);
        }
    }
    let mut ctx = FnCtx::new_native(state.sim.clone());
    let next = in_return_block(&mut ctx, |ctx| noted(c_events::emit_next_time_event(ctx, &triggers)))?;
    ctx.emit(I::LocalGet(next));
    work.push(pointer_job(
        ctx,
        "function_nextTimeEvent",
        vec![VTy::Ptr; 2],
        Some(VTy::F64),
    ));
    Some(work)
}

/// util/varinfo.h.
pub(super) const VAR_TYPE_REAL: i32 = 1;
pub(super) const VAR_KIND_VARIABLE: i32 = 2;
pub(super) const VAR_KIND_PARAMETER: i32 = 3;

/// The nonlinear systems the C templates emit for `eqs`, the systems inside a
/// system first, a strict tearing set before its casual set.
pub(super) fn nonlinear_systems<'a>(
    eqs: &'a List<metamodelica::Ref<SimCode::SimEqSystem>>,
    out: &mut Vec<&'a metamodelica::Ref<SimCode::NonlinearSystem>>,
) -> Option<()> {
    use SimCode::SimEqSystem as E;
    for eq in lst(eqs) {
        let system = match &**eq {
            E::SES_MIXED { cont, .. } => &**cont,
            other => other,
        };
        if let E::SES_NONLINEAR {
            nlSystem,
            alternativeTearing,
            ..
        } = system
        {
            nonlinear_systems(&nlSystem.eqs, out)?;
            out.push(nlSystem);
            if let Some(at) = alternativeTearing {
                nonlinear_systems(&at.eqs, out)?;
                out.push(at);
            }
        }
    }
    Some(())
}

/// The linear systems of `eqs`, both sets of a dynamically torn one.
pub(super) fn linear_systems(
    eqs: &List<metamodelica::Ref<SimCode::SimEqSystem>>,
) -> Vec<&metamodelica::Ref<SimCode::LinearSystem>> {
    use SimCode::SimEqSystem as E;
    let mut out = Vec::new();
    for eq in lst(eqs) {
        let system = match &**eq {
            E::SES_MIXED { cont, .. } => &**cont,
            other => other,
        };
        if let E::SES_LINEAR {
            lSystem,
            alternativeTearing,
            ..
        } = system
        {
            out.push(lSystem);
            out.extend(alternativeTearing.as_ref());
        }
    }
    out
}

/// `found(strict, casual)` for each dynamically torn nonlinear system in `eqs`.
fn torn_nonlinear(eqs: &List<metamodelica::Ref<SimCode::SimEqSystem>>, found: &mut impl FnMut(i32, i32)) {
    use SimCode::SimEqSystem as E;
    for eq in lst(eqs) {
        let system = match &**eq {
            E::SES_MIXED { cont, .. } => &**cont,
            other => other,
        };
        if let E::SES_NONLINEAR {
            nlSystem,
            alternativeTearing,
            ..
        } = system
        {
            torn_nonlinear(&nlSystem.eqs, found);
            if let Some(at) = alternativeTearing {
                torn_nonlinear(&at.eqs, found);
                found(nlSystem.index, at.index);
            }
        }
    }
}

/// `allocSparsePattern` of the pattern of `jm` into the field at `field` of
/// local `system`, with the lead index, the index and the colors copied in.
fn emit_sparse_pattern_alloc(b: &mut Body, system: u32, field: usize, jm: &SimCode::JacobianMatrix) -> Option<()> {
    let field = field as u32;
    let columns: Vec<Vec<i32>> = lst(&jm.sparsity)
        .map(|(_, rows)| lst(rows).copied().collect())
        .collect();
    let n = columns.len();
    let mut lead = vec![0i32];
    for column in &columns {
        lead.push(lead[lead.len() - 1] + column.len() as i32);
    }
    let index: Vec<i32> = columns.concat();
    let mut colors = vec![0i32; n];
    for (k, columns_of_color) in lst(&jm.coloredCols).enumerate() {
        for column in lst(columns_of_color) {
            *colors.get_mut(usize::try_from(*column).ok()?)? = k as i32 + 1;
        }
    }
    let sp = b.local(VTy::Ptr);
    b.op(I::I32Const(n as i32));
    b.op(I::I32Const(index.len() as i32));
    b.op(I::I32Const(jm.maxColorCols));
    b.call("allocSparsePattern", &[VTy::I32; 3], Some(VTy::Ptr));
    b.op(I::LocalSet(sp));
    b.op(I::LocalGet(system));
    b.op(I::LocalGet(sp));
    b.op(Op::PtrStore(field));
    for (target, values) in [
        (c_offset!(abi::SPARSE_PATTERN, leadindex), lead),
        (c_offset!(abi::SPARSE_PATTERN, index), index),
        (c_offset!(abi::SPARSE_PATTERN, colorCols), colors),
    ] {
        if values.is_empty() {
            continue;
        }
        b.op(I::LocalGet(sp));
        b.op(Op::PtrLoad(target as u32));
        b.op(Op::CSize(4 * values.len() as u32));
        b.op(Op::CInts(values.into()));
        // memcpy(target, values, size)
        let (size, source) = (b.local(VTy::Ptr), b.local(VTy::Ptr));
        b.op(I::LocalSet(source));
        b.op(I::LocalSet(size));
        b.op(I::LocalGet(source));
        b.op(I::LocalGet(size));
        b.call("memcpy", &[VTy::Ptr; 3], Some(VTy::Ptr));
        b.op(I::Drop);
    }
    Some(())
}

/// The functions of `simulationFile_nls` that are not the residual functions:
/// the static data of the systems whose iteration variables are not in the init
/// file, and the table `nonlinearSystemFunctions`. `None` when a system or one of
/// its inner equations is not lowered, or its data is not lowered.
fn nonlinear_functions(
    sim_code: &SimCode::SimCode,
    prefix: &str,
    state: &State,
    done: &HashSet<i32>,
) -> Option<Vec<Work>> {
    use abi::NONLINEAR_SYSTEM_DATA as S;
    use abi::NONLINEAR_SYSTEM_FUNCTIONS as F;
    use openmodelica_codegen_util::SimCodeCodegenUtil;
    let mut systems = Vec::new();
    nonlinear_systems(&sim_code.modelInfo.nonLinearSystems, &mut systems)?;
    // Dynamic tearing: the strict set of each casual set, and the casual set
    // whose equation function holds a strict one.
    let mut strict_of = HashMap::default();
    let mut group_of = HashMap::default();
    torn_nonlinear(&sim_code.modelInfo.nonLinearSystems, &mut |strict, casual| {
        strict_of.insert(casual, strict);
        group_of.insert(strict, casual);
    });
    let mut work = Vec::new();
    let count = usize::try_from(sim_code.modelInfo.varInfo.numNonLinearSystems).ok()?;
    let mut table = FunctionTable::new(count, c_size::<F>());
    for nls in &systems {
        let index = nls.index;
        if !done.contains(group_of.get(&index).unwrap_or(&index)) {
            note_decline(|| format!("nonlinear system {index} is not lowered"));
            return None;
        }
        if let Some(eq) = lst(&nls.eqs).find(|eq| !in_residual(eq) && !is_native(eq, done)) {
            note_decline(|| {
                format!(
                    "an equation of nonlinear system {index} is not lowered: {}",
                    eq_index_of(eq)
                )
            });
            return None;
        }
        let jacobian = nls.jacobianMatrix.as_ref();
        let resizable = jacobian.filter(|jm| matches!(&jm.sparsityMatrix, SimCode::Sparsity::SPARSITY { .. }));
        let crefs: Vec<metamodelica::Ref<DAE::ComponentRef>> = lst(&nls.crefs).cloned().collect();
        let dynamic = has_dynamic_array(state, &crefs);
        let in_file = SimCodeCodegenUtil::nlsStaticDataInInitFile(&nls.crefs, &state.sim_code).ok()?;
        if dynamic {
            let pattern = state.sym_patterns.get(&format!("NLS{index}"));
            work.push(noted(super::native_sparsity::nls_static_job(
                state, index, &crefs, pattern,
            ))?);
            work.push(noted(super::native_sparsity::size_job(
                state,
                format!("updateSizeNLS{index}"),
                &crefs,
            ))?);
        } else if !in_file {
            note_decline(|| format!("nonlinear system {index}: an iteration variable is not in the init file"));
            return None;
        }
        // initializeStaticDataNLS<index>: the runtime's from the init file, then
        // the resizable sparsity pattern.
        if let Some(jm) = resizable.filter(|_| in_file) {
            let mut b = Body::new(&[VTy::Ptr, VTy::Ptr, VTy::Ptr, VTy::I32, VTy::I32]);
            for local in 0..3 {
                b.op(I::LocalGet(local));
            }
            b.op(I::I32Const(0));
            b.op(I::LocalGet(4));
            b.call(
                "initializeStaticNLSData",
                &[VTy::Ptr, VTy::Ptr, VTy::Ptr, VTy::I32, VTy::I32],
                None,
            );
            b.op(I::LocalGet(3));
            b.op(I::If(we::BlockType::Empty));
            let n_cols = super::nls_jac::jac_seed_scalar_count(jm)?;
            let dims = (n_cols, crefs.len());
            emit_pattern_from_pairs(&mut b, 2, c_offset!(S, sparsePattern), jm, dims, dims)?;
            b.op(I::End);
            work.push(b.job(format!("initializeStaticDataNLS{index}"), None));
        }
        let position = usize::try_from(nls.indexNonLinearSystem).ok()?;
        let mut set = |field: usize, name: String, params: Vec<VTy>, result: Option<VTy>| {
            table.set(position, field, name, params, result)
        };
        match strict_of.get(&index) {
            Some(strict) => {
                set(
                    c_offset!(F, residualFuncConstraints),
                    format!("residualFuncConstraints{index}"),
                    ptrs(4),
                    Some(VTy::I32),
                );
                set(
                    c_offset!(F, strictTearingFunctionCall),
                    format!("{prefix}_eqFunction_{strict}"),
                    ptrs(2),
                    Some(VTy::I32),
                );
                set(
                    c_offset!(F, checkConstraints),
                    format!("checkConstraints{index}"),
                    ptrs(2),
                    Some(VTy::I32),
                );
            }
            None => set(
                c_offset!(F, residualFunc),
                format!("residualFunc{index}"),
                ptrs(4),
                None,
            ),
        }
        if !strict_of.contains_key(&index)
            && !group_of.contains_key(&index)
            && SimCodeCodegenUtil::residual_column_groups(nls, &state.sim_code)
                .ok()?
                .is_some()
        {
            set(
                c_offset!(F, residualFuncColumn),
                format!("residualFuncColumn{index}"),
                ptrs(4),
                None,
            );
        }
        set(
            c_offset!(F, getIterationVars),
            format!("getIterationVarsNLS{index}"),
            ptrs(2),
            None,
        );
        if dynamic {
            set(
                c_offset!(F, updateSize),
                format!("updateSizeNLS{index}"),
                ptrs(2),
                Some(VTy::I32),
            );
        }
        if !in_file || resizable.is_some() {
            set(
                c_offset!(F, initializeStaticNLSData),
                format!("initializeStaticDataNLS{index}"),
                vec![VTy::Ptr, VTy::Ptr, VTy::Ptr, VTy::I32, VTy::I32],
                None,
            );
        }
        if !in_file {
            // freeStaticDataNLS<index>(data, threadData, sysData)
            let mut b = Body::new(&[VTy::Ptr; 3]);
            b.op(I::LocalGet(2));
            b.op(Op::PtrLoad(c_offset!(S, sparsePattern) as u32));
            b.call("freeSparsePattern", &[VTy::Ptr], None);
            let null = b.local(VTy::Ptr);
            b.op(I::LocalGet(2));
            b.op(I::LocalGet(null));
            b.op(Op::PtrStore(c_offset!(S, sparsePattern) as u32));
            work.push(b.job(format!("freeStaticDataNLS{index}"), None));
            set(
                c_offset!(F, freeStaticNLSData),
                format!("freeStaticDataNLS{index}"),
                ptrs(3),
                None,
            );
        }
        if let Some(jm) = jacobian.filter(|jm| !jm.columns.is_empty()) {
            let name = &jm.matrixName;
            set(
                c_offset!(F, analyticalJacobianColumn),
                format!("{prefix}_functionJac{name}_column"),
                ptrs(4),
                Some(VTy::I32),
            );
            set(
                c_offset!(F, initialAnalyticalJacobian),
                format!("{prefix}_initialAnalyticJacobian{name}"),
                ptrs(3),
                Some(VTy::I32),
            );
        }
    }
    if count > 0 {
        work.push(table.work(format!("{prefix}_nonlinearSystemFunctions")));
    }
    Some(work)
}

fn ptrs(n: usize) -> Vec<VTy> {
    vec![VTy::Ptr; n]
}

/// A table of functions in C structs of function pointers, one struct per
/// system.
struct FunctionTable {
    slots: usize,
    entries: Vec<Option<Arc<CFn>>>,
}

impl FunctionTable {
    fn new(count: usize, size: usize) -> Self {
        let slots = size / ptr_size() as usize;
        FunctionTable {
            slots,
            entries: vec![None; count * slots],
        }
    }

    fn set(&mut self, position: usize, field: usize, name: String, params: Vec<VTy>, result: Option<VTy>) {
        self.entries[position * self.slots + field / ptr_size() as usize] = Some(Arc::new(CFn {
            name: name.into(),
            params: params.into(),
            result,
            agg: None,
        }));
    }

    fn work(self, name: String) -> Work {
        let entries = self.entries.into_iter().map(|f| f.map(Field::Function)).collect();
        word_table(name, entries)
    }
}

/// Whether an iteration variable is an array of runtime size.
fn has_dynamic_array(state: &State, crefs: &[metamodelica::Ref<DAE::ComponentRef>]) -> bool {
    crefs.iter().any(|cr| {
        sim_cref_key(cr)
            .ok()
            .and_then(|k| state.sim.array_groups.get(&k))
            .is_some_and(|g| g.dims.iter().any(|d| !d.is_const()))
    })
}

/// The functions of `simulationFile_lsy` that are not the residual or the
/// matrix functions: the table `linearSystemFunctions`. `None` when a system or
/// one of its inner equations is not lowered.
fn linear_functions(
    sim_code: &SimCode::SimCode,
    prefix: &str,
    state: &State,
    done: &HashSet<i32>,
) -> Option<Vec<Work>> {
    use SimCode::SimEqSystem as E;
    use abi::LINEAR_SYSTEM_FUNCTIONS as F;
    let mut work = Vec::new();
    let count = usize::try_from(sim_code.modelInfo.varInfo.numLinearSystems).ok()?;
    let mut table = FunctionTable::new(count, c_size::<F>());
    for eq in lst(&sim_code.modelInfo.linearSystems) {
        let system = match &**eq {
            E::SES_MIXED { cont, .. } => &**cont,
            other => other,
        };
        let E::SES_LINEAR {
            lSystem,
            alternativeTearing,
            ..
        } = system
        else {
            continue;
        };
        // Dynamic tearing: the strict set, then the casual set, whose equation
        // function holds both.
        let sets: Vec<(&SimCode::LinearSystem, Option<i32>, i32)> = match alternativeTearing {
            Some(at) => vec![(&**lSystem, None, at.index), (&**at, Some(lSystem.index), at.index)],
            None => vec![(&**lSystem, None, lSystem.index)],
        };
        for (ls, strict, group) in sets {
            let index = ls.index;
            if ls.partOfJac && alternativeTearing.is_none() {
                work.extend(jacobian_linear_residual(sim_code, prefix, state, ls)?);
            } else if !done.contains(&group) || !lst(&ls.residual).all(|eq| in_residual(eq) || is_native(eq, done)) {
                note_decline(|| format!("linear system {index} is not lowered"));
                return None;
            }
            let position = usize::try_from(ls.indexLinearSystem).ok()?;
            let mut set = |field: usize, name: String, params: Vec<VTy>, result: Option<VTy>| {
                table.set(position, field, name, params, result)
            };
            if let Some(strict) = strict {
                set(
                    c_offset!(F, strictTearingFunctionCall),
                    format!("{prefix}_eqFunction_{strict}"),
                    ptrs(2),
                    Some(VTy::I32),
                );
                set(
                    c_offset!(F, checkConstraints),
                    format!("checkConstraints{index}"),
                    ptrs(2),
                    Some(VTy::I32),
                );
            }
            match ls.jacobianMatrix.as_ref() {
                None => {
                    set(c_offset!(F, setA), format!("setLinearMatrixA{index}"), ptrs(3), None);
                    set(c_offset!(F, setb), format!("setLinearVectorb{index}"), ptrs(3), None);
                }
                Some(jm) => {
                    let name = &jm.matrixName;
                    set(
                        c_offset!(F, residualFunc),
                        format!("residualFunc{index}"),
                        ptrs(4),
                        None,
                    );
                    set(
                        c_offset!(F, analyticalJacobianColumn),
                        format!("{prefix}_functionJac{name}_column"),
                        ptrs(4),
                        Some(VTy::I32),
                    );
                    set(
                        c_offset!(F, initialAnalyticalJacobian),
                        format!("{prefix}_initialAnalyticJacobian{name}"),
                        ptrs(3),
                        Some(VTy::I32),
                    );
                }
            }
            let vars: Vec<metamodelica::Ref<DAE::ComponentRef>> = lst(&ls.vars).map(|v| v.name.clone()).collect();
            if has_dynamic_array(state, &vars) {
                let name = format!("updateSizeLS{index}");
                set(c_offset!(F, updateSize), name.clone(), ptrs(2), Some(VTy::I32));
                work.push(noted(super::native_sparsity::size_job(state, name, &vars))?);
            }
        }
    }
    if count > 0 {
        work.push(table.work(format!("{prefix}_linearSystemFunctions")));
    }
    Some(work)
}

/// The context of the equations of a Jacobian: its variables in
/// `jacobian->seedVars`, `tmpVars` and `resultVars` (of an adjoint the
/// `*Adj` ones), as `jacCrefs` of the C templates finds them.
fn jacobian_slots(
    sim: &SimCtx,
    jm: &SimCode::JacobianMatrix,
    parent: Option<&SimCode::JacobianMatrix>,
    state: &State,
) -> Option<SimCtx> {
    use crate::Codegen::lower::c_data::{
        CRegion, JAC_REGION, JAC_RESULT_ADJ_OFF, JAC_RESULT_OFF, JAC_SEED_ADJ_OFF, JAC_SEED_OFF, JAC_TMP_ADJ_OFF,
        JAC_TMP_OFF, PARENT_JAC_RESULT_ADJ_OFF, PARENT_JAC_RESULT_OFF, PARENT_JAC_SEED_ADJ_OFF, PARENT_JAC_SEED_OFF,
        PARENT_JAC_TMP_ADJ_OFF, PARENT_JAC_TMP_OFF, resizable_start,
    };
    let resizable = sim.c_data.is_resizable();
    use crate::Codegen::lower::{ArrayGroup, Neg, SimSlot, WTy};
    use openmodelica_backend_types::BackendDAE::VarKind;
    use openmodelica_codegen_util::SimCodeCodegenUtil;
    use openmodelica_sim_meta::Sz;
    let mut slots = HashMap::default();
    let mut groups = HashMap::default();
    // The scalar elements of each array, which `(&first)[i - 1]` reaches.
    let mut acc: HashMap<String, Vec<super::var_map::AccElem>> = HashMap::default();
    // `cref2simvar` finds a variable of the parent at `parentJacobian`.
    if parent.is_some() && resizable {
        note_decline(|| "a Jacobian in a Jacobian with resizable arrays".to_string());
        return None;
    }
    for (jm, of_parent) in parent.into_iter().map(|p| (p, true)).chain([(jm, false)]) {
        let Some(table) = jm.crefsHT.as_ref() else {
            note_decline(|| format!("jacobian {} without its table", jm.matrixName));
            return None;
        };
        // An adjoint matrix has its variables in the `*Adj` arrays.
        if (jm.isAdjoint && resizable) || (!jm.isAdjoint && jm.matrixName.as_str() == "ADJ") {
            note_decline(|| format!("the variables of the adjoint jacobian {}", jm.matrixName));
            return None;
        }
        // Without scalarization, or from the new backend, the results are only
        // in the table.
        let listed = super::nls_jac::jac_listed_vars(jm);
        let vars = lst(&jm.seedVars)
            .chain(lst(&jm.columns).flat_map(|c| lst(&c.columnVars)))
            .chain(listed.iter());
        for var in vars {
            let Ok(found) = SimCodeCodegenUtil::simVarFromHT(var.name.clone(), table) else {
                note_decline(|| "a Jacobian variable missing from its table".to_string());
                return None;
            };
            let (region, c_region) = match (&found.varKind, of_parent, jm.isAdjoint) {
                (VarKind::JAC_VAR, false, true) => (JAC_RESULT_ADJ_OFF, CRegion::JacResultAdj),
                (VarKind::JAC_TMP_VAR, false, true) => (JAC_TMP_ADJ_OFF, CRegion::JacTmpAdj),
                (VarKind::SEED_VAR, false, true) => (JAC_SEED_ADJ_OFF, CRegion::JacSeedAdj),
                (VarKind::JAC_VAR, false, _) => (JAC_RESULT_OFF, CRegion::JacResult),
                (VarKind::JAC_TMP_VAR, false, _) => (JAC_TMP_OFF, CRegion::JacTmp),
                (VarKind::SEED_VAR, false, _) => (JAC_SEED_OFF, CRegion::JacSeed),
                (VarKind::JAC_VAR, true, true) => (PARENT_JAC_RESULT_ADJ_OFF, CRegion::ParentJacResultAdj),
                (VarKind::JAC_TMP_VAR, true, true) => (PARENT_JAC_TMP_ADJ_OFF, CRegion::ParentJacTmpAdj),
                (VarKind::SEED_VAR, true, true) => (PARENT_JAC_SEED_ADJ_OFF, CRegion::ParentJacSeedAdj),
                (VarKind::JAC_VAR, true, _) => (PARENT_JAC_RESULT_OFF, CRegion::ParentJacResult),
                (VarKind::JAC_TMP_VAR, true, _) => (PARENT_JAC_TMP_OFF, CRegion::ParentJacTmp),
                (VarKind::SEED_VAR, true, _) => (PARENT_JAC_SEED_OFF, CRegion::ParentJacSeed),
                _ => continue,
            };
            let region = if resizable { resizable_start(c_region) } else { region };
            let Ok(key) = sim_cref_key(&var.name) else {
                note_decline(|| "the name of a Jacobian variable".to_string());
                return None;
            };
            // A position or size only known at runtime.
            if let Some((index, dims)) = state.jac_dyn.get(&key) {
                let Ok(off) = crate::Codegen::lower::sizes::sim_offset(&(Sz::lit(region as i64) + index.clone() * 8))
                else {
                    note_decline(|| format!("the position of Jacobian variable {key} at runtime"));
                    return None;
                };
                let slot = SimSlot {
                    off,
                    wty: WTy::F64,
                    negate: Neg::None,
                    heap: false,
                    pre: 0,
                };
                if dims.is_empty() {
                    slots.insert(key, slot);
                    continue;
                }
                let mut key_pieces = vec![key.clone()];
                key_pieces.resize(dims.len() + 1, String::new());
                let total = dims.iter().fold(Sz::lit(1), |a, d| a * d.clone());
                groups.insert(
                    key,
                    ArrayGroup {
                        base_off: off,
                        wty: WTy::F64,
                        heap: false,
                        dims: dims.clone(),
                        total,
                    },
                );
                continue;
            }
            let Ok(index) = SimCodeCodegenUtil::jacobianIndexExp(&found, table.clone()) else {
                note_decline(|| format!("the position of Jacobian variable {key}"));
                return None;
            };
            let DAE::Exp::ICONST { integer } = &*index else {
                note_decline(|| format!("the position of Jacobian variable {key} at runtime"));
                return None;
            };
            let at = 8 * i64::from(*integer);
            // Without scalarization, and for an array the new backend keeps, an
            // array is one variable at the position of its first element.
            let array = !scalarized() || matches!(&*found.type_, DAE::Type::T_ARRAY { .. });
            let dims = match !array {
                true => Vec::new(),
                false => match super::var_map::array_dims_of(&found.numArrayElement) {
                    Ok(dims) => dims,
                    Err(_) => {
                        note_decline(|| format!("the dimensions of Jacobian variable {key}"));
                        return None;
                    }
                },
            };
            let n: u32 = dims.iter().product();
            // The virtual entry of an array that the new backend adds for the
            // lookup of its elements, when the Jacobian does not have the first.
            if dims.is_empty() && at < 0 {
                continue;
            }
            if at + 8 * i64::from(n.max(1)) > i64::from(JAC_REGION) {
                note_decline(|| format!("Jacobian variable {key} at position {integer}"));
                return None;
            }
            let slot = |k: u32| SimSlot {
                off: SimOff::from((i64::from(region) + at) as u32 + 8 * k),
                wty: WTy::F64,
                negate: Neg::None,
                heap: false,
                pre: 0,
            };
            if dims.is_empty() {
                if slots.insert(key, slot(0)).is_none() {
                    for g in super::var_map::array_element_keys(&var.name).ok()? {
                        acc.entry(g.base).or_default().push(super::var_map::AccElem {
                            subs: g.subs,
                            pieces: g.pieces,
                            off: slot(0).off,
                            wty: WTy::F64,
                            neg: Neg::None,
                            heap: false,
                            pre: 0,
                        });
                    }
                }
                continue;
            }
            for (k, idx) in super::var_map::row_major_indices(&dims).into_iter().enumerate() {
                if at + 8 * (k as i64) < 0 {
                    continue;
                }
                let element = super::var_map::cref_with_indices(&var.name, &idx);
                let Ok(element) = sim_cref_key(&element) else {
                    note_decline(|| format!("an element of Jacobian variable {key}"));
                    return None;
                };
                slots.insert(element, slot(k as u32));
            }
            if at < 0 {
                continue;
            }
            groups.insert(
                key,
                ArrayGroup {
                    base_off: slot(0).off,
                    wty: WTy::F64,
                    heap: false,
                    dims: dims.iter().map(|&d| Sz::lit(d as i64)).collect(),
                    total: Sz::lit(n as i64),
                },
            );
        }
    }
    let Ok((elements, _)) = super::var_map::array_groups_of(acc) else {
        note_decline(|| "the arrays of a Jacobian".to_string());
        return None;
    };
    for (base, group) in elements {
        groups.entry(base).or_insert(group);
    }
    Some(SimCtx {
        c_context: CContext::Jacobian,
        c_clock: state.clocks.of_jacobian(&jm.matrixName),
        vars: sim.vars.with_overlay(Arc::new(slots)),
        array_groups: sim.array_groups.with_overlay(groups),
        ..sim.clone()
    })
}

/// The Jacobian whose equations hold the system that `jm` is the Jacobian of.
fn parent_jacobian<'a>(
    sim_code: &'a SimCode::SimCode,
    jm: &SimCode::JacobianMatrix,
) -> Option<&'a SimCode::JacobianMatrix> {
    use SimCode::SimEqSystem as E;
    let of_jm = |eq: &E| {
        match eq {
            E::SES_LINEAR { lSystem, .. } => lSystem.jacobianMatrix.as_ref(),
            E::SES_NONLINEAR { nlSystem, .. } => nlSystem.jacobianMatrix.as_ref(),
            _ => None,
        }
        .is_some_and(|j| j.matrixName == jm.matrixName)
    };
    lst(&sim_code.jacobianMatrices).map(|p| &**p).find(|p| {
        lst(&p.columns)
            .flat_map(|c| lst(&c.columnEqns).chain(lst(&c.constantEqns)))
            .any(|eq| of_jm(eq))
    })
}

/// `residualFunc<index>` of the linear system `ls` of a Jacobian, and the
/// equations that it calls, in the context of the Jacobian that holds it.
fn jacobian_linear_residual(
    sim_code: &SimCode::SimCode,
    prefix: &str,
    state: &State,
    ls: &SimCode::LinearSystem,
) -> Option<Vec<Work>> {
    use super::native::{lower_one, system_parts};
    use crate::Codegen::lower::c_systems;
    let index = ls.index;
    let holds = |jm: &&metamodelica::Ref<SimCode::JacobianMatrix>| {
        lst(&jm.columns)
            .flat_map(|c| lst(&c.columnEqns).chain(lst(&c.constantEqns)))
            .any(|eq| matches!(&**eq, SimCode::SimEqSystem::SES_LINEAR { lSystem, .. } if lSystem.index == index))
    };
    let Some(jm) = lst(&sim_code.jacobianMatrices).find(holds) else {
        note_decline(|| format!("linear system {index} is in no Jacobian"));
        return None;
    };
    let sim = SimCtx {
        generic_calls: super::jacobians::jac_generic_calls(&state.sim.generic_calls, jm),
        ..jacobian_slots(&state.sim, jm, None, state)?
    };
    let job = |ctx: FnCtx, name: String, params: usize| {
        let (locals, ops) = ctx.finish_native();
        Work::Function(Job {
            name,
            params: vec![VTy::Ptr; params],
            result: None,
            locals,
            ops,
            agg: None,
        })
    };
    let mut work = Vec::new();
    // `setLinearMatrixA`/`setLinearVectorb` read the Jacobian at
    // `linearSystemData->parentJacobian`.
    if ls.jacobianMatrix.is_none() {
        let mut entries = Vec::new();
        for (row, col, eq) in lst(&ls.simJac) {
            let SimCode::SimEqSystem::SES_RESIDUAL { exp, .. } = &**eq else {
                note_decline(|| {
                    format!("linear system {index} of a Jacobian has a matrix entry that is not a residual")
                });
                return None;
            };
            entries.push((*row, *col, exp.clone()));
        }
        let beqs: Vec<metamodelica::Ref<DAE::Exp>> = lst(&ls.beqs).cloned().collect();
        for (name, matrix) in [("setLinearMatrixA", true), ("setLinearVectorb", false)] {
            let body = format!("{name}{index}_body");
            let mut ctx = FnCtx::new_native_params(sim.clone(), 4);
            noted(match matrix {
                true => c_systems::emit_ls_matrix(&mut ctx, index, 3, &entries, 0),
                false => c_systems::emit_ls_vector(&mut ctx, index, 3, &beqs, 0),
            })?;
            work.push(job(ctx, body.clone(), 4));
            work.push(Work::Function(Job {
                name: format!("{name}{index}"),
                params: vec![VTy::Ptr; 3],
                result: None,
                locals: Vec::new(),
                ops: c_systems::parent_jacobian_entry(body),
                agg: None,
            }));
        }
        return Some(work);
    }
    let (eqs, residuals) = noted(system_parts(&ls.residual, state.sim.c_data.is_resizable()))?;
    for eq in &eqs {
        let at = eq_index_of(eq);
        let mut ctx = FnCtx::new_native_params(sim.clone(), 4);
        noted(lower_one(&mut ctx, eq, at))?;
        work.push(job(ctx, format!("{prefix}_eqFunction_{at}"), 4));
    }
    let vars: Vec<metamodelica::Ref<DAE::ComponentRef>> = lst(&ls.vars).map(|v| v.name.clone()).collect();
    let body = format!("{prefix}_residualFunc{index}_body");
    let mut split = c_systems::Split::new(body.clone());
    let mut ctx = FnCtx::new_native_params(sim, 5);
    let calls: Vec<String> = eqs
        .iter()
        .map(|eq| format!("{prefix}_eqFunction_{}", eq_index_of(eq)))
        .collect();
    noted(c_systems::emit_residual(
        &mut ctx,
        &mut split,
        index,
        false,
        &vars,
        |ctx, _| c_systems::emit_equation_calls(ctx, &calls),
        &residuals,
    ))?;
    work.extend(Job::split_off(split, 5).map(Work::Function));
    work.push(job(ctx, body.clone(), 5));
    let system = u32::try_from(ls.indexLinearSystem).ok()?;
    work.push(Work::Function(Job {
        name: format!("residualFunc{index}"),
        params: vec![VTy::Ptr; 4],
        result: None,
        locals: Vec::new(),
        ops: c_systems::residual_entry(body, Some(system)),
        agg: None,
    }));
    Some(work)
}

/// The equations of a column of a Jacobian in native code: a function for each
/// equation, and `list`, a function with the code of all of them. `None` for
/// an equation that is not an assignment or is not lowered.
fn jacobian_equations(
    prefix: &str,
    sim: &SimCtx,
    eqs: &[&metamodelica::Ref<SimCode::SimEqSystem>],
    list: &str,
) -> Option<Vec<Work>> {
    use super::native::{emit_error_return, lower_one};
    use crate::Codegen::lower::c_systems;
    let mut work = Vec::new();
    let job = |ctx: FnCtx, name: String| {
        let (locals, ops) = ctx.finish_native();
        Work::Function(Job {
            name,
            params: vec![VTy::Ptr; 4],
            result: None,
            locals,
            ops,
            agg: None,
        })
    };
    let lower = |ctx: &mut FnCtx, eq: &metamodelica::Ref<SimCode::SimEqSystem>| match &**eq {
        SimCode::SimEqSystem::SES_SIMPLE_ASSIGN { index, .. }
        | SimCode::SimEqSystem::SES_ALGORITHM { index, .. }
        | SimCode::SimEqSystem::SES_ARRAY_CALL_ASSIGN { index, .. }
        | SimCode::SimEqSystem::SES_RESIZABLE_ASSIGN { index, .. }
        | SimCode::SimEqSystem::SES_GENERIC_ASSIGN { index, .. }
        | SimCode::SimEqSystem::SES_ENTWINED_ASSIGN { index, .. } => noted(lower_one(ctx, eq, *index)),
        SimCode::SimEqSystem::SES_LINEAR {
            lSystem,
            alternativeTearing: None,
            ..
        } if lSystem.partOfJac => {
            let system = u32::try_from(lSystem.indexLinearSystem).ok()?;
            let vars: Vec<metamodelica::Ref<DAE::ComponentRef>> = lst(&lSystem.vars).map(|v| v.name.clone()).collect();
            noted(c_systems::emit_ls_equation(ctx, lSystem.index, system, &vars, None))
        }
        other => {
            note_decline(|| {
                format!(
                    "an equation of kind {} in a Jacobian",
                    super::equations::eq_kind_name(other)
                )
            });
            None
        }
    };
    // The code of the equations, or calls of their functions.
    let call = |ctx: &mut FnCtx, name: String| {
        for local in 0..4 {
            ctx.emit(we::Instruction::LocalGet(local));
        }
        ctx.emit(Op::CCall(Arc::new(CFn {
            name: name.into(),
            params: (&[VTy::Ptr; 4][..]).into(),
            result: None,
            agg: None,
        })));
        emit_error_return(ctx);
    };
    let mut split = c_systems::Split::new(list.to_string());
    let mut fused = FnCtx::new_native_params(sim.clone(), 4);
    // `lower` noted why an equation is not lowered.
    split
        .emit(
            &mut fused,
            false,
            eqs,
            |_| (),
            |ctx, _, eq| {
                if !fuse(eqs.len()) {
                    call(ctx, format!("{prefix}_eqFunction_{}", eq_index_of(eq)));
                    return Ok(());
                }
                let from = ctx.instr_len();
                lower(ctx, eq).ok_or("")?;
                if ctx.calls_c_since(from) {
                    emit_error_return(ctx);
                }
                Ok(())
            },
        )
        .ok()?;
    work.extend(Job::split_off(split, 4).map(Work::Function));
    work.push(job(fused, list.to_string()));
    for eq in eqs {
        let index = eq_index_of(eq);
        let mut ctx = FnCtx::new_native_params(sim.clone(), 4);
        lower(&mut ctx, eq)?;
        work.push(job(ctx, format!("{prefix}_eqFunction_{index}")));
    }
    Some(work)
}

/// The functions of `simulationFile_jac`: the equations, the column, DAG and
/// initialization functions of each matrix. `None` for a matrix with a
/// resizable pattern, generic calls, more than one column, or an equation that
/// is not lowered.
fn jacobian_functions(sim_code: &SimCode::SimCode, prefix: &str, state: &State) -> Option<Vec<Work>> {
    use abi::JACOBIAN as J;
    use openmodelica_codegen_util::SimCodeCodegenUtil;
    let mut work = Vec::new();
    for jm in lst(&sim_code.jacobianMatrices) {
        let name = &jm.matrixName;
        let columns: Vec<&metamodelica::Ref<SimCode::JacobianColumn>> = lst(&jm.columns).collect();
        if columns.len() > 1 {
            note_decline(|| format!("jacobian {name}: several columns"));
            return None;
        }
        let resizable = matches!(&jm.sparsityMatrix, SimCode::Sparsity::SPARSITY { .. });
        let constant_eqs: Vec<&metamodelica::Ref<SimCode::SimEqSystem>> =
            columns.iter().flat_map(|c| lst(&c.constantEqns)).collect();
        let column_eqs: Vec<&metamodelica::Ref<SimCode::SimEqSystem>> =
            columns.iter().flat_map(|c| lst(&c.columnEqns)).collect();
        let has_equations = !constant_eqs.is_empty() || !column_eqs.is_empty();
        let rows = columns.first().map_or(0, |c| c.numberOfResultVars);
        let trivial = jm.seedVars.is_empty() || (columns.len() == 1 && rows == 0);
        if columns.is_empty() && !jm.seedVars.is_empty() {
            note_decline(|| format!("jacobian {name} has seed variables and no column"));
            return None;
        }

        // `generateMatrix`: without rows or seeds the templates emit no equations.
        if trivial && has_equations {
            note_decline(|| format!("jacobian {name} has equations and no rows"));
            return None;
        }
        let column_list = format!("{prefix}_eqs_jacobian{name}_column");
        let constant_list = format!("{prefix}_eqs_jacobian{name}_constant");
        if has_equations {
            let sim = SimCtx {
                generic_calls: super::jacobians::jac_generic_calls(&state.sim.generic_calls, jm),
                ..jacobian_slots(&state.sim, jm, parent_jacobian(sim_code, jm), state)?
            };
            work.extend(jacobian_equations(prefix, &sim, &column_eqs, &column_list)?);
            work.extend(jacobian_equations(prefix, &sim, &constant_eqs, &constant_list)?);
            let functions: Vec<String> = column_eqs
                .iter()
                .map(|eq| format!("{prefix}_eqFunction_{}", eq_index_of(eq)))
                .collect();
            work.extend(select_works(&column_list, &functions, 4));
        }
        let mut b = Body::new(&[VTy::Ptr; 4]);
        if has_equations {
            emit_selection(&mut b, 2, c_offset!(J, evalSelectionCol), column_list, 4);
        }
        b.op(I::I32Const(0));
        work.push(b.job(format!("{prefix}_functionJac{name}_column"), Some(VTy::I32)));
        let mut b = Body::new(&[VTy::Ptr; 3]);
        if !trivial {
            let mut b2 = Body::new(&[VTy::Ptr; 4]);
            if has_equations {
                for local in 0..4 {
                    b2.op(I::LocalGet(local));
                }
                b2.call(constant_list, &[VTy::Ptr; 4], None);
            }
            b2.op(I::I32Const(0));
            work.push(b2.job(format!("{prefix}_functionJac{name}_constantEqns"), Some(VTy::I32)));
            // buildEvalDAG_Jac(jacobian, data->modelData, n, eqMap)
            let map: Vec<u8> = column_eqs
                .iter()
                .flat_map(|eq| word_bytes(eq_index_of(eq) as i64))
                .collect();
            b.op(I::LocalGet(2));
            b.op(I::LocalGet(0));
            b.op(Op::PtrLoad(c_offset!(abi::DATA, modelData) as u32));
            b.op(Op::CSize(column_eqs.len() as u32));
            b.op(Op::CConst(if map.is_empty() { vec![0u8; 8] } else { map }.into()));
            b.call("buildEvalDAG_Jac", &[VTy::Ptr; 4], None);
        }
        work.push(b.job(format!("{prefix}_Jac{name}_DAG"), None));

        // `initialResizableAnalyticJacobians`: the pairs of the pattern, with
        // the iterators of its rows expanded.
        let resizable_init = format!("{prefix}_initialResizableAnalyticJacobian{name}");
        let mut b = Body::new(&[VTy::Ptr; 3]);
        let tmp_vars = || -> Option<i32> {
            match columns.first() {
                Some(c) => SimCodeCodegenUtil::numScalarElems(&c.columnVars)
                    .ok()?
                    .to_string()
                    .parse()
                    .ok(),
                None => Some(0),
            }
        };
        if jm.isAdjoint && (state.sym_patterns.contains_key(name.as_str()) || state.jac_tmp.contains_key(name.as_str()))
        {
            note_decline(|| format!("jacobian {name}: adjoint with a pattern of runtime size"));
            return None;
        } else if let Some(pat) = state.sym_patterns.get(name.as_str()) {
            let function = |present: bool, what: &str| present.then(|| format!("{prefix}_functionJac{name}_{what}"));
            work.push(noted(super::native_sparsity::init_job(
                state,
                resizable_init.clone(),
                super::native_sparsity::Pairs::Sym(pat),
                &match state.jac_tmp.get(name.as_str()) {
                    Some(t) => t.clone(),
                    None => Sz::lit(tmp_vars()? as i64),
                },
                (
                    function(has_equations, "column"),
                    function(!constant_eqs.is_empty(), "constantEqns"),
                ),
            ))?);
        } else if let Some(tmp) = state.jac_tmp.get(name.as_str()).filter(|_| resizable) {
            // Constant rows and columns, column variables of runtime size.
            let Some(n_cols) = super::nls_jac::jac_seed_scalar_count(jm) else {
                note_decline(|| format!("the sparsity of jacobian {name} at runtime"));
                return None;
            };
            let rows = rows.max(0) as usize;
            let Some((by_col, None)) = super::sparsity::resizable_rows_by_col(jm, n_cols, rows, rows) else {
                note_decline(|| format!("the sparsity of jacobian {name}"));
                return None;
            };
            let pairs = by_col
                .iter()
                .enumerate()
                .flat_map(|(c, rs)| rs.iter().map(move |&r| (c as u32, r as u32)))
                .collect();
            let function = |present: bool, what: &str| present.then(|| format!("{prefix}_functionJac{name}_{what}"));
            work.push(noted(super::native_sparsity::init_job(
                state,
                resizable_init.clone(),
                super::native_sparsity::Pairs::Fixed(pairs, n_cols as u32, rows.max(0) as u32),
                tmp,
                (
                    function(has_equations, "column"),
                    function(!constant_eqs.is_empty(), "constantEqns"),
                ),
            ))?);
        } else if resizable {
            let Some(n_cols) = super::nls_jac::jac_seed_scalar_count(jm) else {
                note_decline(|| format!("the sparsity of jacobian {name} at runtime"));
                return None;
            };
            let Some(tmp_vars) = tmp_vars() else {
                note_decline(|| format!("the size of jacobian {name} at runtime"));
                return None;
            };
            // An adjoint has the pattern of the primal, with rows and columns
            // swapped, and its transpose.
            let (pattern_cols, pattern_rows) = match jm.isAdjoint {
                true => (rows.max(0) as usize, n_cols),
                false => (n_cols, rows.max(0) as usize),
            };
            let null = b.local(VTy::Ptr);
            emit_init_jacobian(
                &mut b,
                (pattern_cols as i32, pattern_rows as i32, tmp_vars, null),
                prefix,
                name,
                (has_equations, !constant_eqs.is_empty()),
                jm.isAdjoint,
            );
            emit_pattern_from_pairs(
                &mut b,
                2,
                c_offset!(J, sparsePattern),
                jm,
                (n_cols, rows.max(0) as usize),
                (pattern_cols, pattern_rows),
            )?;
            if jm.isAdjoint {
                // jacobian->sparsePatternT = cscToCsr(jacobian->sparsePattern, rows)
                b.op(I::LocalGet(2));
                b.op(I::LocalGet(2));
                b.op(Op::PtrLoad(c_offset!(J, sparsePattern) as u32));
                b.op(I::I32Const(pattern_rows as i32));
                b.call("cscToCsr", &[VTy::Ptr, VTy::I32], Some(VTy::Ptr));
                b.op(Op::PtrStore(c_offset!(J, sparsePatternT) as u32));
                b.op(I::LocalGet(2));
                b.op(Op::PtrLoad(c_offset!(J, sparsePatternT) as u32));
                b.op(I::I32Eqz);
                b.op(I::If(we::BlockType::Empty));
                b.op(I::I32Const(1));
                b.op(I::Return);
                b.op(I::End);
            }
            b.op(I::I32Const(0));
            work.push(b.job(resizable_init.clone(), Some(VTy::I32)));
        } else {
            b.op(I::I32Const(1));
            work.push(b.job(resizable_init.clone(), Some(VTy::I32)));
        }

        // `initialAnalyticJacobians`: the pattern is in the init file.
        let pattern = match jm.isAdjoint {
            true => &jm.sparsityT,
            false => &jm.sparsity,
        };
        let mut b = Body::new(&[VTy::Ptr; 3]);
        if resizable {
            for local in 0..3 {
                b.op(I::LocalGet(local));
            }
            b.call(resizable_init, &[VTy::Ptr; 3], Some(VTy::I32));
        } else if pattern.is_empty() {
            let null = b.local(VTy::Ptr);
            for field in [
                c_offset!(J, sparsePattern),
                c_offset!(J, sparsePatternT),
                c_offset!(J, dag),
                c_offset!(J, evalSelectionCol),
                c_offset!(J, evalColumn),
                c_offset!(J, constColEqns),
                c_offset!(J, dagT),
                c_offset!(J, evalSelectionRow),
                c_offset!(J, evalRow),
                c_offset!(J, constRowEqns),
                c_offset!(J, recoverMask),
                c_offset!(J, csrToCscMap),
            ] {
                b.op(I::LocalGet(2));
                b.op(I::LocalGet(null));
                b.op(Op::PtrStore(field as u32));
            }
            b.op(I::I32Const(1));
        } else {
            let column = columns.first()?;
            let tmp_vars: i32 = SimCodeCodegenUtil::numScalarElems(&column.columnVars)
                .ok()?
                .to_string()
                .parse()
                .ok()?;
            let null = b.local(VTy::Ptr);
            emit_init_jacobian(
                &mut b,
                (lst(&jm.seedVars).count() as i32, rows, tmp_vars, null),
                prefix,
                name,
                (has_equations, !constant_eqs.is_empty()),
                jm.isAdjoint,
            );
            // jacobian->sparsePattern = omc_jacobian_sparsity(data, threadData, "<name>")
            b.op(I::LocalGet(2));
            b.op(I::LocalGet(0));
            b.op(I::LocalGet(1));
            b.op(Op::CStr(name.as_str().into()));
            b.call("omc_jacobian_sparsity", &[VTy::Ptr; 3], Some(VTy::Ptr));
            b.op(Op::PtrStore(c_offset!(J, sparsePattern) as u32));
            b.op(I::I32Const(0));
        }
        work.push(b.job(format!("{prefix}_initialAnalyticJacobian{name}"), Some(VTy::I32)));
    }
    Some(work)
}

/// The sparsity pattern of the `SPARSITY` of `jm` into the field at `field`
/// of the struct in local `owner`, as `initialResizableAnalyticJacobians`
/// and `generateResizableSparseData` fill it: the (column, row) pairs of the
/// rows with their iterators expanded, `sparsePatternFromPairs` and
/// `computeColumnColoring`.
fn emit_pattern_from_pairs(
    b: &mut Body,
    owner: u32,
    field: usize,
    jm: &SimCode::JacobianMatrix,
    (n_cols, n_rows): (usize, usize),
    (pattern_cols, pattern_rows): (usize, usize),
) -> Option<()> {
    let Some((by_col, loops)) = super::sparsity::resizable_rows_by_col(jm, n_cols, n_rows, pattern_rows) else {
        note_decline(|| format!("the sparsity of jacobian {} at build time", jm.matrixName));
        return None;
    };
    let (pair_cols, pair_rows): (Vec<u32>, Vec<u32>) = by_col
        .iter()
        .enumerate()
        .flat_map(|(c, rs)| rs.iter().map(move |&r| (c as u32, r as u32)))
        .unzip();
    let pairs = b.local(VTy::Ptr);
    b.op(Op::CScratch(c_size::<abi::SPARSE_PAIRS>() as u32));
    b.op(I::LocalSet(pairs));
    for word in 0..c_size::<abi::SPARSE_PAIRS>() as u32 / ptr_size() {
        b.op(I::LocalGet(pairs));
        b.op(Op::CSize(0));
        b.op(Op::PtrStore(ptr_size() * word));
    }
    if !pair_cols.is_empty() {
        let bytes = |v: &[u32]| v.iter().flat_map(|x| x.to_ne_bytes()).collect::<Vec<u8>>();
        let (cs, rs, k) = (b.local(VTy::Ptr), b.local(VTy::Ptr), b.local(VTy::I32));
        b.op(Op::CConst(bytes(&pair_cols).into()));
        b.op(I::LocalSet(cs));
        b.op(Op::CConst(bytes(&pair_rows).into()));
        b.op(I::LocalSet(rs));
        b.op(I::Block(we::BlockType::Empty));
        b.op(I::Loop(we::BlockType::Empty));
        b.op(I::LocalGet(k));
        b.op(I::I32Const(pair_cols.len() as i32));
        b.op(I::I32Eq);
        b.op(I::BrIf(1));
        b.op(I::LocalGet(pairs));
        for table in [cs, rs] {
            b.op(I::LocalGet(table));
            b.op(I::LocalGet(k));
            b.op(Op::PtrIndex(4));
            b.op(I::I32Load(mem_arg(0, 2)));
        }
        b.call("addSparsePair", &[VTy::Ptr, VTy::I32, VTy::I32], None);
        b.op(I::LocalGet(k));
        b.op(I::I32Const(1));
        b.op(I::I32Add);
        b.op(I::LocalSet(k));
        b.op(I::Br(0));
        b.op(I::End);
        b.op(I::End);
    }
    if let Some(loops) = loops {
        b.op(I::LocalGet(pairs));
        b.op(I::I32Const(n_cols as i32));
        b.op(I::I32Const(pattern_rows as i32));
        b.op(I::I32Const(loops.vbase as i32));
        b.op(I::I32Const(loops.vloop.len() as i32));
        b.op(Op::CInts(loops.vloop.into()));
        b.call(
            "resolveLoopPairs",
            &[VTy::Ptr, VTy::I32, VTy::I32, VTy::I32, VTy::I32, VTy::Ptr],
            None,
        );
    }
    let sp = b.local(VTy::Ptr);
    b.op(I::LocalGet(pairs));
    b.op(I::I32Const(pattern_cols as i32));
    b.call("sparsePatternFromPairs", &[VTy::Ptr, VTy::I32], Some(VTy::Ptr));
    b.op(I::LocalSet(sp));
    b.op(I::LocalGet(owner));
    b.op(I::LocalGet(sp));
    b.op(Op::PtrStore(field as u32));
    b.op(I::LocalGet(sp));
    b.op(I::I32Const(pattern_rows as i32));
    b.op(I::I32Const(pattern_cols as i32));
    b.call("computeColumnColoring", &[VTy::Ptr, VTy::I32, VTy::I32], None);
    Some(())
}

/// `initJacobian(jacobian, sizeCols, sizeRows, sizeTmpVars, NULL, evalColumn,
/// constantEqns, NULL, isAdjoint)`; `null` is a local that holds NULL.
fn emit_init_jacobian(
    b: &mut Body,
    (cols, rows, tmp_vars, null): (i32, i32, i32, u32),
    prefix: &str,
    name: &str,
    (column, constant): (bool, bool),
    adjoint: bool,
) {
    b.op(I::LocalGet(2));
    b.op(I::I32Const(cols));
    b.op(I::I32Const(rows));
    b.op(I::I32Const(tmp_vars));
    b.op(I::LocalGet(null));
    for (present, function) in [(column, "column"), (constant, "constantEqns")] {
        match present {
            true => b.op(function_address(
                format!("{prefix}_functionJac{name}_{function}"),
                vec![VTy::Ptr; 4],
                Some(VTy::I32),
            )),
            false => b.op(I::LocalGet(null)),
        }
    }
    b.op(I::LocalGet(null));
    b.op(I::I32Const(adjoint as i32));
    b.call(
        "initJacobian",
        &[
            VTy::Ptr,
            VTy::I32,
            VTy::I32,
            VTy::I32,
            VTy::Ptr,
            VTy::Ptr,
            VTy::Ptr,
            VTy::Ptr,
            VTy::I32,
        ],
        None,
    );
}

/// Whether SimCode has a variable for each element of an array; else an
/// array is one variable, whose `numArrayElement` are its dimensions.
fn scalarized() -> bool {
    openmodelica_util::Flags::getConfigBool(openmodelica_util::Flags::SIM_CODE_SCALARIZE.clone()).unwrap_or(true)
}

/// util/rtclock.h.
const SIM_TIMER_FUNCTION_ODE: i32 = 8;
const SIM_TIMER_DAE: i32 = 15;
/// util/omc_box.h.
const OMC_ARRAY_TAG: usize = 255;

/// The address of the C function `name`.
fn function_address(name: String, params: Vec<VTy>, result: Option<VTy>) -> Op {
    Op::CFnAddr(Arc::new(CFn {
        name: name.into(),
        params: params.into(),
        result,
        agg: None,
    }))
}

/// `base->field = value` for a field of `size` bytes that holds an integer.
fn store_integer(b: &mut Body, base: u32, field: usize, size: usize, value: i32) {
    b.op(I::LocalGet(base));
    match size {
        8 => {
            b.op(Op::CSize(value as u32));
            b.op(Op::PtrStore(field as u32));
        }
        _ => {
            b.op(I::I32Const(value));
            b.op(I::I32Store(mem_arg(field as u32, 2)));
        }
    }
}

/// The size of a field of a struct, from an accessor.
fn field_size<S, T>(_: fn(&S) -> &T) -> usize {
    core::mem::size_of::<T>()
}

/// The functions of the main file of a model of the C runtime: the functions
/// of the differential-algebraic system, the callbacks, `setupDataStruc` and
/// `main`. `None` for a model with inputs, outputs, data reconciliation, local
/// known variables or an equation that is not lowered.
/// `optimizationComponents1`: what `optimize()` reads of a model with an
/// optimization goal.
fn optimization_jobs(sim_code: &SimCode::SimCode, prefix: &str, state: &State) -> Option<Vec<Work>> {
    use abi::{DATA, SIMULATION_DATA, SIMULATION_INFO};
    use openmodelica_backend_types::BackendDAE::VarKind;
    use openmodelica_codegen_util::SimCodeCodegenUtil;
    use openmodelica_frontend_base::ComponentReference as CR;
    let attrs = lst(&sim_code.classAttributes).next()?;
    let c = state.sim.c_data.clone();
    let sc = metamodelica::Ref::new(sim_code.clone());
    let ident = |n: &str| CR::makeUntypedCrefIdent(ArcStr::from(n));
    let index = |cr| SimCodeCodegenUtil::cref2simvar(cr, &sc).map_or(-2, |v| v.index);
    let diff = |n: &str, x: &str, m: &str| {
        CR::createDifferentiatedCrefName(&ident(n), ident(x), &ArcStr::from(m))
            .ok()
            .map(index)
    };
    // `&data->localData[0]->realVars[i]` of a Real variable.
    let real_addr = |b: &mut Body, cr: &DAE::ComponentRef| -> Option<()> {
        let slot = state.sim.vars.get(&sim_cref_key(cr).ok()?)?;
        let (region, rel) = c.resolve(plain_off(slot.off).ok()?).ok()?;
        if region != crate::Codegen::lower::c_data::CRegion::RealVars || slot.negate != Neg::None {
            return None;
        }
        b.op(I::LocalGet(0));
        b.op(Op::PtrLoad(c_offset!(DATA, localData) as u32));
        b.op(Op::PtrLoad(0));
        b.op(Op::PtrLoad(c_offset!(SIMULATION_DATA, realVars) as u32));
        b.op(I::I32Const(rel as i32));
        b.op(I::I32Add);
        Some(())
    };
    let model = |name: &str| format!("{prefix}_{name}");
    let mut work = Vec::new();
    // `mayer(data, res, index_Dres)`, `lagrange(data, res, index_DresB, index_DresC)`.
    for (name, term, exp, seeds) in [
        (
            "mayer",
            "$OMC$objectMayerTerm",
            &attrs.objetiveE,
            &[("dummyVarC", "C")][..],
        ),
        (
            "lagrange",
            "$OMC$objectLagrangeTerm",
            &attrs.objectiveIntegrandE,
            &[("dummyVarB", "B"), ("dummyVarC", "C")][..],
        ),
    ] {
        let mut b = Body::new(&vec![VTy::Ptr; 2 + seeds.len()]);
        if exp.is_some() {
            b.op(I::LocalGet(1));
            real_addr(&mut b, &ident(term))?;
            b.op(Op::PtrStore(0));
            let indices: Vec<i32> = seeds.iter().map(|(x, m)| diff(term, x, m)).collect::<Option<_>>()?;
            if indices[0] != -2 {
                for (k, i) in indices.iter().enumerate() {
                    b.op(I::LocalGet(2 + k as u32));
                    b.op(I::I32Const(*i));
                    b.op(I::I32Store16(mem_arg(0, 1)));
                }
                b.op(I::I32Const(0));
                b.op(I::Return);
            }
        }
        b.op(I::I32Const(-1));
        work.push(b.job(model(name), Some(VTy::I32)));
    }
    let inputs: Vec<_> = svs(&sim_code.modelInfo.vars.inputVars).collect();
    // `getInputVarIndicesInOptimization(data, input_var_indices, loop_input_indices)`.
    let mut b = Body::new(&[VTy::Ptr; 3]);
    for (i, v) in inputs.iter().enumerate() {
        let looped = match &v.varKind {
            VarKind::OPT_LOOP_INPUT { replaceExp } => index(replaceExp.clone()),
            _ => -1,
        };
        for (arg, value) in [(1, index(v.name.clone())), (2, looped)] {
            b.op(I::LocalGet(arg));
            b.op(I::I32Const(value));
            b.op(I::I32Store(mem_arg(4 * i as u32, 2)));
        }
    }
    b.op(I::I32Const(0));
    work.push(b.job(model("getInputVarIndicesInOptimization"), Some(VTy::I32)));
    // `pickUpBoundsForInputsInOptimization`.
    let reals: Vec<_> = inputs
        .iter()
        .filter(|v| matches!(&*v.type_, DAE::Type::T_REAL { .. }))
        .map(|v| {
            (
                v.name.clone(),
                matches!(v.varKind, VarKind::PARAM),
                index(v.name.clone()) as i64,
            )
        })
        .collect();
    let mut ctx = FnCtx::new_native_params(state.sim.clone(), 8);
    ctx.thread_data = ctx.alloc_temp(VTy::Ptr);
    crate::Codegen::lower::c_runtime::emit_input_bounds(&mut ctx, &reals).ok()?;
    ctx.emit(I::LocalGet(7));
    match &attrs.startTimeE {
        Some(e) => {
            crate::Codegen::lower::c_runtime::emit_real(&mut ctx, e).ok()?;
        }
        None => {
            ctx.emit(I::LocalGet(0));
            ctx.emit(Op::PtrLoad(c_offset!(DATA, simulationInfo) as u32));
            ctx.emit(I::F64Load(mem_arg(c_offset!(SIMULATION_INFO, startTime) as u32, 3)));
            ctx.emit(I::F64Const((-1.0f64).into()));
            ctx.emit(I::F64Add);
        }
    }
    ctx.emit(I::F64Store(mem_arg(0, 3)));
    ctx.emit(I::I32Const(0));
    let (locals, ops) = ctx.finish_native();
    work.push(Work::Function(Job {
        name: model("pickUpBoundsForInputsInOptimization"),
        params: vec![VTy::Ptr; 8],
        result: Some(VTy::I32),
        locals,
        ops,
        agg: None,
    }));
    // `setInputData(data)`: `inputVars[i] = <input>`.
    let mut ctx = FnCtx::new_native_params(state.sim.clone(), 1);
    ctx.thread_data = ctx.alloc_temp(VTy::Ptr);
    for (i, v) in inputs.iter().enumerate() {
        ctx.emit(I::LocalGet(0));
        ctx.emit(Op::PtrLoad(c_offset!(DATA, simulationInfo) as u32));
        ctx.emit(Op::PtrLoad(c_offset!(SIMULATION_INFO, inputVars) as u32));
        let exp = DAE::Exp::CREF {
            componentRef: v.name.clone(),
            ty: v.type_.clone(),
        };
        crate::Codegen::lower::c_runtime::emit_real(&mut ctx, &exp).ok()?;
        ctx.emit(I::F64Store(mem_arg(8 * i as u32, 3)));
    }
    ctx.emit(I::I32Const(0));
    let (locals, ops) = ctx.finish_native();
    work.push(Work::Function(Job {
        name: model("setInputData"),
        params: vec![VTy::Ptr],
        result: Some(VTy::I32),
        locals,
        ops,
        agg: None,
    }));
    // `getTimeGrid(data, nsi, idx)`: the indices of the time-grid parameters.
    let grid: Vec<i32> = svs(&sim_code.modelInfo.vars.paramVars)
        .filter(|v| matches!(v.varKind, VarKind::OPT_TGRID))
        .map(|v| v.index)
        .collect();
    // `modelica_integer` is `int`; an index is the low half of a `size_t`.
    let size_t = crate::Codegen::lower::c_layout::ptr_size();
    let mut b = Body::new(&[VTy::Ptr; 3]);
    b.op(I::LocalGet(1));
    b.op(I::I32Const(grid.len() as i32 - 1));
    b.op(I::I32Store(mem_arg(0, 2)));
    let at = b.local(VTy::Ptr);
    b.op(Op::CSize(grid.len() as u32 * 4));
    b.call("malloc", &[VTy::Ptr], Some(VTy::Ptr));
    b.op(I::LocalSet(at));
    b.op(I::LocalGet(2));
    b.op(I::LocalGet(at));
    b.op(Op::PtrStore(0));
    for (i, index) in grid.iter().enumerate() {
        b.op(I::LocalGet(at));
        b.op(I::LocalGet(0));
        b.op(Op::PtrLoad(c_offset!(DATA, simulationInfo) as u32));
        b.op(Op::PtrLoad(c_offset!(SIMULATION_INFO, realParamsIndex) as u32));
        b.op(I::I32Load(mem_arg(*index as u32 * size_t, 2)));
        b.op(I::I32Store(mem_arg(i as u32 * 4, 2)));
    }
    b.op(I::I32Const(0));
    work.push(b.job(model("getTimeGrid"), Some(VTy::I32)));
    Some(work)
}

fn model_functions(
    sim_code: &SimCode::SimCode,
    prefix: &str,
    guid: &str,
    state: &State,
    done: &HashSet<i32>,
) -> Option<Vec<Work>> {
    use abi::{MODEL_DATA as M, OpenModelicaGeneratedFunctionCallbacks as C};
    use openmodelica_codegen_util::SimCodeCodegenUtil;
    use openmodelica_util::{Config, Flags};
    let mi = &sim_code.modelInfo;
    let info = &mi.varInfo;
    let parmod = Flags::getConfigBool(Flags::PARMODAUTO.clone()).ok()?;
    let why = if parmod && lst(&sim_code.odeEquations).count() > 1 {
        Some("parallel simulation of more than one ODE list")
    } else if svs(&mi.vars.inputVars).any(|v| {
        !matches!(
            v.aliasvar,
            openmodelica_simcode_types::SimCodeVar::AliasVariable::NOALIAS
        )
    }) {
        Some("inputs that are aliases")
    } else if let Some(eq) = lst(&sim_code.allEquations)
        .chain(lst(&sim_code.localKnownVars))
        .find(|eq| !is_native(eq, done))
    {
        glue_declined(
            prefix,
            &format!(
                "an equation that is not lowered ({})",
                super::equations::eq_kind_name(eq)
            ),
        );
        return None;
    } else {
        None
    };
    if let Some(why) = why {
        glue_declined(prefix, why);
        return None;
    }
    let mut work = Vec::new();
    let model = |name: &str| format!("{prefix}_{name}");
    // `functionInput`: the elements of an array input one after the other.
    let numeric = SimCodeCodegenUtil::numericInputVars(mi.vars.inputVars.clone());
    let dyn_inputs = state.sim.c_data.is_resizable() && SimCodeCodegenUtil::hasSymbolicDims(&numeric).unwrap_or(false);
    let mut inputs = Vec::new();
    for v in svs(&numeric).filter(|_| !dyn_inputs) {
        let dims = match scalarized() {
            true => Vec::new(),
            false => super::var_map::array_dims_of(&v.numArrayElement).ok()?,
        };
        if dims.is_empty() {
            inputs.push(crate::Codegen::lower::c_runtime::Input {
                cref: v.name.clone(),
                k: 0,
                count: 1,
                name: None,
            });
            continue;
        }
        let elements = super::var_map::row_major_indices(&dims);
        let count = elements.len() as u32;
        for (k, idx) in elements.into_iter().enumerate() {
            let cref = super::var_map::cref_with_indices(&v.name, &idx);
            let name = Some(super::var_map::cref_display(&cref).ok()?);
            inputs.push(crate::Codegen::lower::c_runtime::Input {
                cref,
                k: k as u32,
                count,
                name,
            });
        }
    }
    if dyn_inputs {
        for (what, name) in [
            (0, "input_function"),
            (1, "input_function_init"),
            (2, "input_function_updateStartValues"),
            (3, "inputNames"),
        ] {
            work.push(noted(super::native_sparsity::dyn_inputs_job(
                state,
                sim_code,
                model(name),
                what,
            ))?);
        }
    } else if info.numInVars as usize != inputs.len() {
        glue_declined(prefix, "inputs of a size that is not known");
        return None;
    }
    for (what, name, params) in [
        (0, "input_function", vec![VTy::Ptr; 2]),
        (1, "input_function_init", vec![VTy::Ptr; 2]),
        (2, "input_function_updateStartValues", vec![VTy::Ptr; 2]),
        (3, "inputNames", vec![VTy::Ptr; 2]),
    ]
    .into_iter()
    .filter(|_| !dyn_inputs)
    {
        let mut ctx = FnCtx::new_native(state.sim.clone());
        crate::Codegen::lower::c_runtime::emit_inputs(&mut ctx, &inputs, what).ok()?;
        ctx.emit(I::I32Const(0));
        let (locals, ops) = ctx.finish_native();
        work.push(Work::Function(Job {
            name: model(name),
            params,
            result: Some(VTy::I32),
            locals,
            ops,
            agg: None,
        }));
    }
    // `functionDataInput`, `functionSetC`, `functionSetB`.
    {
        use crate::Codegen::lower::c_runtime::{emit_var_array, emit_var_names};
        use abi::SIMULATION_INFO as S;
        let names =
            |l: &metamodelica::List<metamodelica::Ref<openmodelica_simcode_types::SimCodeVar::SimVar>>| -> Vec<_> {
                svs(l).map(|v| v.name.clone()).collect()
            };
        let reals =
            |l: &metamodelica::List<metamodelica::Ref<openmodelica_simcode_types::SimCodeVar::SimVar>>| -> Vec<_> {
                svs(l)
                    .filter(|v| matches!(&*v.type_, DAE::Type::T_REAL { .. }))
                    .map(|v| v.name.clone())
                    .collect()
            };
        let v = &mi.vars;
        let arrays = [
            (
                "data_function",
                reals(&v.dataReconinputVars),
                c_offset!(S, datainputVars),
                false,
            ),
            (
                "setc_function",
                reals(&v.dataReconSetcVars),
                c_offset!(S, setcVars),
                true,
            ),
            (
                "setb_function",
                reals(&v.dataReconSetBVars),
                c_offset!(S, setbVars),
                true,
            ),
        ];
        for (name, crefs, array, to_array) in arrays {
            let mut ctx = FnCtx::new_native(state.sim.clone());
            emit_var_array(&mut ctx, &crefs, array as u32, to_array).ok()?;
            ctx.emit(I::I32Const(0));
            let (locals, ops) = ctx.finish_native();
            work.push(Work::Function(Job {
                name: model(name),
                params: vec![VTy::Ptr; 2],
                result: Some(VTy::I32),
                locals,
                ops,
                agg: None,
            }));
        }
        for (name, crefs) in [
            ("dataReconciliationInputNames", names(&v.dataReconinputVars)),
            ("dataReconciliationUnmeasuredVariables", names(&v.dataReconSetBVars)),
        ] {
            let mut ctx = FnCtx::new_native(state.sim.clone());
            emit_var_names(&mut ctx, &crefs).ok()?;
            ctx.emit(I::I32Const(0));
            let (locals, ops) = ctx.finish_native();
            work.push(Work::Function(Job {
                name: model(name),
                params: vec![VTy::Ptr; 2],
                result: Some(VTy::I32),
                locals,
                ops,
                agg: None,
            }));
        }
    }
    let list = format!("{prefix}_eqs_functionLocalKnownVars");
    for spec in list_specs(prefix, list.clone(), &calls(&sim_code.localKnownVars), false) {
        work.push(spec_work(state, prefix, spec));
    }
    let mut b = Body::model();
    b.call_model(list);
    b.op(I::I32Const(0));
    work.push(b.job(model("functionLocalKnownVars"), Some(VTy::I32)));

    // `functionOutput`.
    let outputs: Vec<metamodelica::Ref<DAE::ComponentRef>> = lst(&mi.vars.outputVars)
        .filter(|v| matches!(&*v.type_, DAE::Type::T_REAL { .. }))
        .map(|v| v.name.clone())
        .collect();
    let mut ctx = FnCtx::new_native(state.sim.clone());
    crate::Codegen::lower::c_systems::emit_outputs(&mut ctx, &outputs).ok()?;
    ctx.emit(I::I32Const(0));
    let (locals, ops) = ctx.finish_native();
    work.push(Work::Function(Job {
        name: model("output_function"),
        params: vec![VTy::Ptr; 2],
        result: Some(VTy::I32),
        locals,
        ops,
        agg: None,
    }));

    // `functionDAE`.
    let list = model("eqs_functionDAE");
    for spec in list_specs(prefix, list.clone(), &calls(&sim_code.allEquations), false) {
        work.push(spec_work(state, prefix, spec));
    }
    let mut b = Body::model();
    b.timer("rt_tick", SIM_TIMER_DAE, None);
    let sim_info = b.simulation_info();
    for (field, value) in [(need_to_iterate(), 0), (discrete_call(), 1)] {
        b.op(I::LocalGet(sim_info));
        b.op(I::I32Const(value));
        b.op(I::I32Store(mem_arg(field, 2)));
    }
    b.op(I::LocalGet(0));
    b.op(I::LocalGet(1));
    b.call(model("functionLocalKnownVars"), &[VTy::Ptr; 2], Some(VTy::I32));
    b.op(I::Drop);
    b.call_model(list);
    b.op(I::LocalGet(sim_info));
    b.op(I::I32Const(0));
    b.op(I::I32Store(mem_arg(discrete_call(), 2)));
    b.timer("rt_accumulate", SIM_TIMER_DAE, Some(VTy::F64));
    b.op(I::I32Const(0));
    work.push(b.job(model("functionDAE"), Some(VTy::I32)));

    // `functionODE` and `ODE_DAG`.
    let systems: Vec<Vec<i32>> = lst(&sim_code.odeEquations)
        .map(|eqs| lst(eqs).map(|eq| general_index(eq)).collect::<Option<Vec<i32>>>())
        .collect::<Option<_>>()?;
    let mut b = Body::model();
    b.timer("rt_tick", SIM_TIMER_FUNCTION_ODE, None);
    let sim_info = b.simulation_info();
    b.count(sim_info, c_offset!(abi::SIMULATION_INFO, callStatistics.functionODE));
    b.op(I::LocalGet(0));
    b.op(I::LocalGet(1));
    b.call(model("functionLocalKnownVars"), &[VTy::Ptr; 2], Some(VTy::I32));
    b.op(I::Drop);
    if parmod {
        b.op(Op::CNamed(model("pm_model").as_str().into()));
        b.op(Op::PtrLoad(0));
        b.call("PM_evaluate_ODE_system", &[VTy::Ptr], None);
        work.extend(parmod_work(sim_code, prefix)?);
    }
    for (n, eqs) in systems.iter().enumerate().filter(|_| !parmod) {
        let name = format!("{prefix}_eqs_ODE_{n}");
        let fuse = fuse(eqs.len()) && eqs.iter().all(|index| done.contains(index));
        for spec in list_specs(prefix, name.clone(), eqs, fuse) {
            work.push(spec_work(state, prefix, spec));
        }
        work.extend(select_works(&name, &eq_functions(prefix, eqs), 2));
        emit_system(&mut b, sim_info, name);
    }
    b.timer("rt_accumulate", SIM_TIMER_FUNCTION_ODE, Some(VTy::F64));
    b.op(I::I32Const(0));
    work.push(b.job(model("functionODE"), Some(VTy::I32)));

    let map: Vec<u8> = systems
        .iter()
        .flatten()
        .flat_map(|index| word_bytes(*index as i64))
        .collect();
    let mut b = Body::model();
    b.op(I::LocalGet(0));
    b.op(Op::PtrLoad(c_offset!(abi::DATA, modelData) as u32));
    b.op(Op::CSize(map.len() as u32 / ptr_size()));
    b.op(Op::CConst(if map.is_empty() { vec![0u8; 8] } else { map }.into()));
    b.call("buildEvalDAG_ODE", &[VTy::Ptr; 3], None);
    work.push(b.job(model("ODE_DAG"), None));

    // The callbacks: a constant table, as the C template's initializer.
    let ptrs = |n: usize| vec![VTy::Ptr; n];
    let int = Some(VTy::I32);
    let long = crate::Codegen::lower::c_clocks::long_vty();
    let mut entries: Vec<(usize, String, Vec<VTy>, Option<VTy>)> = vec![
        (
            c_offset!(C, performSimulation),
            "omc_performSimulation".into(),
            ptrs(3),
            int,
        ),
        (
            c_offset!(C, updateContinuousSystem),
            "omc_updateContinuousSystem".into(),
            ptrs(2),
            None,
        ),
        (
            c_offset!(C, callExternalObjectDestructors),
            model("callExternalObjectDestructors"),
            ptrs(2),
            None,
        ),
        (
            c_offset!(C, initializeStateSets),
            model("initializeStateSets"),
            vec![VTy::I32, VTy::Ptr, VTy::Ptr],
            None,
        ),
        (
            c_offset!(C, initializeDAEmodeData),
            model("initializeDAEmodeData"),
            ptrs(2),
            int,
        ),
        (c_offset!(C, getDAG_ODE), model("ODE_DAG"), ptrs(2), None),
        (
            c_offset!(C, updateTunableParameters),
            model("updateTunableParameters"),
            ptrs(3),
            int,
        ),
        (
            c_offset!(C, function_ZeroCrossings),
            model("function_ZeroCrossings"),
            ptrs(3),
            int,
        ),
        (
            c_offset!(C, function_updateRelations),
            model("function_updateRelations"),
            vec![VTy::Ptr, VTy::Ptr, VTy::I32],
            int,
        ),
        (
            c_offset!(C, function_initSample),
            model("function_initSample"),
            ptrs(2),
            None,
        ),
        (c_offset!(C, getDAG_JacA), model("JacA_DAG"), ptrs(3), None),
        (
            c_offset!(C, linear_model_frame),
            model("linear_model_frame"),
            ptrs(0),
            Some(VTy::Ptr),
        ),
        (
            c_offset!(C, linear_model_datarecovery_frame),
            model("linear_model_datarecovery_frame"),
            ptrs(0),
            Some(VTy::Ptr),
        ),
        (c_offset!(C, mayer), model("mayer"), ptrs(3), int),
        (c_offset!(C, lagrange), model("lagrange"), ptrs(4), int),
        (
            c_offset!(C, getInputVarIndicesInOptimization),
            model("getInputVarIndicesInOptimization"),
            ptrs(3),
            int,
        ),
        (
            c_offset!(C, pickUpBoundsForInputsInOptimization),
            model("pickUpBoundsForInputsInOptimization"),
            ptrs(8),
            int,
        ),
        (c_offset!(C, setInputData), model("setInputData"), ptrs(1), int),
        (c_offset!(C, getTimeGrid), model("getTimeGrid"), ptrs(3), int),
        (
            c_offset!(C, function_initSynchronous),
            model("function_initSynchronous"),
            ptrs(2),
            None,
        ),
        (
            c_offset!(C, function_updateSynchronous),
            model("function_updateSynchronous"),
            vec![VTy::Ptr, VTy::Ptr, long],
            None,
        ),
        (
            c_offset!(C, function_equationsSynchronous),
            model("function_equationsSynchronous"),
            vec![VTy::Ptr, VTy::Ptr, long, long],
            int,
        ),
        (c_offset!(C, inputNames), model("inputNames"), ptrs(2), int),
        (
            c_offset!(C, dataReconciliationInputNames),
            model("dataReconciliationInputNames"),
            ptrs(2),
            int,
        ),
        (
            c_offset!(C, dataReconciliationUnmeasuredVariables),
            model("dataReconciliationUnmeasuredVariables"),
            ptrs(2),
            int,
        ),
        (
            c_offset!(C, function_nextTimeEvent),
            model("function_nextTimeEvent"),
            ptrs(2),
            Some(VTy::F64),
        ),
    ];
    for (field, name) in [
        (c_offset!(C, functionODE), "functionODE"),
        (c_offset!(C, functionAlgebraics), "functionAlgebraics"),
        (c_offset!(C, functionDAE), "functionDAE"),
        (c_offset!(C, functionLocalKnownVars), "functionLocalKnownVars"),
        (c_offset!(C, input_function), "input_function"),
        (c_offset!(C, input_function_init), "input_function_init"),
        (
            c_offset!(C, input_function_updateStartValues),
            "input_function_updateStartValues",
        ),
        (c_offset!(C, data_function), "data_function"),
        (c_offset!(C, output_function), "output_function"),
        (c_offset!(C, setc_function), "setc_function"),
        (c_offset!(C, setb_function), "setb_function"),
        (c_offset!(C, function_storeDelayed), "function_storeDelayed"),
        (
            c_offset!(C, function_storeSpatialDistribution),
            "function_storeSpatialDistribution",
        ),
        (
            c_offset!(C, function_initSpatialDistribution),
            "function_initSpatialDistribution",
        ),
        (
            c_offset!(C, updateBoundVariableAttributes),
            "updateBoundVariableAttributes",
        ),
        (c_offset!(C, functionInitialEquations), "functionInitialEquations"),
        (
            c_offset!(C, functionRemovedInitialEquations),
            "functionRemovedInitialEquations",
        ),
        (c_offset!(C, updateBoundParameters), "updateBoundParameters"),
        (c_offset!(C, checkForAsserts), "checkForAsserts"),
        (
            c_offset!(C, function_ZeroCrossingsEquations),
            "function_ZeroCrossingsEquations",
        ),
    ] {
        entries.push((field, model(name), ptrs(2), int));
    }
    if let Some(job) = noted(super::native_sparsity::structural_job(
        state,
        sim_code,
        model("updateStructuralParameters"),
    ))? {
        work.push(job);
        entries.push((
            c_offset!(C, updateStructuralParameters),
            model("updateStructuralParameters"),
            ptrs(2),
            None,
        ));
    }
    if info.numMixedSystems != 0 {
        return None;
    }
    if !sim_code.initialEquations_lambda0.is_empty() {
        let field = c_offset!(C, functionInitialEquations_lambda0);
        entries.push((field, model("functionInitialEquations_lambda0"), ptrs(2), int));
    }
    for (name, initial, column) in [
        (
            "A",
            c_offset!(C, initialAnalyticJacobianA),
            c_offset!(C, functionJacA_column),
        ),
        (
            "ADJ",
            c_offset!(C, initialAnalyticJacobianADJ),
            c_offset!(C, functionJacADJ_column),
        ),
        (
            "B",
            c_offset!(C, initialAnalyticJacobianB),
            c_offset!(C, functionJacB_column),
        ),
        (
            "C",
            c_offset!(C, initialAnalyticJacobianC),
            c_offset!(C, functionJacC_column),
        ),
        (
            "D",
            c_offset!(C, initialAnalyticJacobianD),
            c_offset!(C, functionJacD_column),
        ),
        (
            "F",
            c_offset!(C, initialAnalyticJacobianF),
            c_offset!(C, functionJacF_column),
        ),
        (
            "H",
            c_offset!(C, initialAnalyticJacobianH),
            c_offset!(C, functionJacH_column),
        ),
    ] {
        entries.push((initial, model(&format!("initialAnalyticJacobian{name}")), ptrs(3), int));
        entries.push((column, model(&format!("functionJac{name}_column")), ptrs(4), int));
    }
    let structure = sim_code.modelStructure.as_ref();
    let fmi_der = structure.is_some_and(|s| s.continuousPartialDerivatives.is_some());
    let fmi_der_init = structure.is_some_and(|s| s.initialPartialDerivatives.is_some());
    for (name, present, initial, column) in [
        (
            "FMIDER",
            fmi_der,
            c_offset!(C, initialPartialFMIDER),
            c_offset!(C, functionJacFMIDER_column),
        ),
        (
            "FMIDERINIT",
            fmi_der_init,
            c_offset!(C, initialPartialFMIDERINIT),
            c_offset!(C, functionJacFMIDERINIT_column),
        ),
    ] {
        if present {
            entries.push((initial, model(&format!("initialAnalyticJacobian{name}")), ptrs(3), int));
            entries.push((column, model(&format!("functionJac{name}_column")), ptrs(4), int));
        }
    }
    // The C+Rust runtime of wasm-jit has its own simulation loop, an FMU none.
    if crate::Codegen::lower::c_layout::is_wasm32() || crate::Codegen::lower::c_layout::is_fmi() {
        entries.retain(|(_, name, ..)| name != "omc_performSimulation" && name != "omc_updateContinuousSystem");
    }
    let mut fields: Vec<(usize, Field)> = entries
        .into_iter()
        .map(|(field, name, params, result)| {
            let f = CFn {
                name: name.into(),
                params: params.into(),
                result,
                agg: None,
            };
            (field, Field::Function(Arc::new(f)))
        })
        .collect();
    for (field, count, functions) in [
        (
            c_offset!(C, nonlinearSystemFunctions),
            info.numNonLinearSystems,
            "nonlinearSystemFunctions",
        ),
        (
            c_offset!(C, linearSystemFunctions),
            info.numLinearSystems,
            "linearSystemFunctions",
        ),
    ] {
        if count != 0 {
            fields.push((field, Field::Symbol(model(functions))));
        }
    }
    let jacobian = |name: &str| {
        lst(&sim_code.jacobianMatrices)
            .find(|jm| jm.matrixName.as_str() == name)
            .map(|jm| jm.jacobianIndex)
    };
    let homotopy = match (
        Config::replacedHomotopy().ok()?,
        Config::adaptiveHomotopy().ok()?,
        Config::globalHomotopy().ok()?,
    ) {
        (true, ..) => 4,
        (false, true, true) => 2,
        (false, true, false) => 3,
        (false, false, true) => 1,
        (false, false, false) => 0,
    };
    for (field, value) in [
        (c_offset!(C, homotopyMethod), homotopy),
        (c_offset!(C, INDEX_JAC_A), jacobian("A")? as i32),
        (c_offset!(C, INDEX_JAC_ADJ), jacobian("ADJ")? as i32),
        (c_offset!(C, INDEX_JAC_B), jacobian("B")? as i32),
        (c_offset!(C, INDEX_JAC_C), jacobian("C")? as i32),
        (c_offset!(C, INDEX_JAC_D), jacobian("D")? as i32),
        (c_offset!(C, INDEX_JAC_F), jacobian("F")? as i32),
        (c_offset!(C, INDEX_JAC_H), jacobian("H")? as i32),
        (
            c_offset!(C, INDEX_JAC_FMIDER),
            if fmi_der { jacobian("FMIDER")? as i32 } else { -1 },
        ),
        (
            c_offset!(C, INDEX_JAC_FMIDERINIT),
            if fmi_der_init {
                jacobian("FMIDERINIT")? as i32
            } else {
                -1
            },
        ),
    ] {
        fields.push((field, Field::I32(value)));
    }
    // `fmiAliasIndexTables` of an FMU: the value reference of the variable an
    // alias stands for, `-1 - vr` for a negated alias.
    if SimCodeCodegenUtil::isFMUSimCode(&state.sim_code) {
        use openmodelica_simcode_types::SimCodeVar::AliasVariable as AV;
        for (field, n, aliases) in [
            (
                c_offset!(C, fmiRealAliasIndexes),
                info.numAlgAliasVars,
                &mi.vars.aliasVars,
            ),
            (
                c_offset!(C, fmiIntegerAliasIndexes),
                info.numIntAliasVars,
                &mi.vars.intAliasVars,
            ),
            (
                c_offset!(C, fmiBooleanAliasIndexes),
                info.numBoolAliasVars,
                &mi.vars.boolAliasVars,
            ),
            (
                c_offset!(C, fmiStringAliasIndexes),
                info.numStringAliasVars,
                &mi.vars.stringAliasVars,
            ),
        ] {
            if n <= 0 {
                continue;
            }
            let mut bytes = vec![0u8; 4 * n as usize];
            for (k, v) in svs(aliases).enumerate().take(n as usize) {
                let vr = |cr: &metamodelica::Ref<DAE::ComponentRef>| {
                    SimCodeCodegenUtil::lookupVR(cr.clone(), &state.sim_code).ok()
                };
                let ix = match &v.aliasvar {
                    AV::ALIAS { varName } => vr(varName)?,
                    AV::NEGATEDALIAS { varName } => -1 - vr(varName)?,
                    _ => return None,
                };
                bytes[4 * k..4 * k + 4].copy_from_slice(&ix.to_le_bytes());
            }
            fields.push((field, Field::Bytes(bytes, 4)));
        }
    }
    let callbacks = model("callback");
    work.push(Work::Struct(callbacks.clone(), c_size::<C>(), fields, true));
    // `setupDataStruc`.
    let mut b = Body::model();
    // threadData->simulationData = data;
    // data->callback = &callbacks;
    let word = ptr_size() as usize;
    b.op(I::LocalGet(1));
    b.op(I::LocalGet(0));
    b.op(Op::PtrStore(c_offset!(abi::threadData_t, simulationData) as u32));
    b.op(I::LocalGet(0));
    b.op(Op::CNamed(callbacks.as_str().into()));
    b.op(Op::PtrStore(c_offset!(abi::DATA, callback) as u32));

    // OpenModelica_updateUriMapping with a boxed array of the names and the
    // directories of the classes: `rc`, `ctor`, then the Strings.
    let string_literal = |text: &str| {
        let mut bytes = Vec::with_capacity(2 * word + text.len() + 1);
        bytes.extend_from_slice(&word_bytes(-1));
        bytes.extend_from_slice(&word_bytes(text.len() as i64));
        bytes.extend_from_slice(text.as_bytes());
        bytes.push(0);
        Op::CConst(bytes.into())
    };
    let classes: Vec<(String, String)> = lst(&mi.sortedClasses)
        .map(|class| {
            (
                class.name.to_string(),
                openmodelica_util::System::dirname(class.info.fileName.clone()).to_string(),
            )
        })
        .collect();
    let resources = model("resources");
    work.push(Work::Struct(
        resources.clone(),
        word * (2 + 2 * classes.len()),
        Vec::new(),
        true,
    ));
    let boxed = b.local(VTy::Ptr);
    b.op(Op::CNamed(resources.as_str().into()));
    b.op(I::LocalSet(boxed));
    // Two words that are -1 (immortal) and the constructor of the array.
    let header: Vec<u8> = [-1, ((2 * classes.len()) << 8 | OMC_ARRAY_TAG) as i64]
        .into_iter()
        .flat_map(word_bytes)
        .collect();
    b.op(I::LocalGet(boxed));
    b.op(Op::CConst(header.into()));
    b.op(Op::CSize(2 * word as u32));
    b.call("memcpy", &[VTy::Ptr; 3], Some(VTy::Ptr));
    b.op(I::Drop);
    for (k, text) in classes.iter().flat_map(|(name, dir)| [name, dir]).enumerate() {
        b.op(I::LocalGet(boxed));
        b.op(string_literal(text));
        b.op(I::I32Const(word as i32));
        b.op(I::I32Add);
        b.op(Op::PtrStore(((2 + k) * word) as u32));
    }
    b.op(I::LocalGet(1));
    b.op(I::LocalGet(boxed));
    b.op(I::I32Const(word as i32));
    b.op(I::I32Add);
    b.call("OpenModelica_updateUriMapping", &[VTy::Ptr; 2], None);

    // `populateModelInfo`.
    let model_data = b.local(VTy::Ptr);
    b.op(I::LocalGet(0));
    b.op(Op::PtrLoad(c_offset!(abi::DATA, modelData) as u32));
    b.op(I::LocalSet(model_data));
    let file_prefix = sim_code.fileNamePrefix.as_str();
    let name = openmodelica_frontend_dump::AbsynUtil::pathString(mi.name.clone(), ".".into(), false, false).ok()?;
    for (field, text) in [
        (c_offset!(M, modelName), Some(name.to_string())),
        (c_offset!(M, modelFilePrefix), Some(file_prefix.to_string())),
        (c_offset!(M, modelFileName), Some(mi.fileName.to_string())),
        (c_offset!(M, resultFileName), None),
        (c_offset!(M, modelDir), Some(mi.directory.to_string())),
        (c_offset!(M, modelGUID), Some(format!("{{{guid}}}"))),
        (c_offset!(M, modelDataXml.infoXMLData), None),
    ] {
        b.op(I::LocalGet(model_data));
        match text {
            Some(text) => b.op(Op::CStr(text.as_str().into())),
            None => {
                let null = b.local(VTy::Ptr);
                b.op(I::LocalGet(null));
            }
        }
        b.op(Op::PtrStore(field as u32));
    }
    // The FMU runtime sets `resourcesDir` before the setup, and the wasm module
    // is also an FMU's model. C's `omc_model_main` leaves it unset.
    if !crate::Codegen::lower::c_layout::is_wasm32() && !crate::Codegen::lower::c_layout::is_fmi() {
        let null = b.local(VTy::Ptr);
        b.op(I::LocalGet(model_data));
        b.op(I::LocalGet(null));
        b.op(Op::PtrStore(c_offset!(M, resourcesDir) as u32));
    }
    b.op(I::LocalGet(model_data));
    b.op(Op::CStr(format!("{file_prefix}_info.json").as_str().into()));
    b.call("omc_model_info_file", &[VTy::Ptr, VTy::Ptr], None);
    let ranges: Vec<u8> = lst(&SimCodeCodegenUtil::discreteChangeRanges(&mi.vars).ok()?)
        .flat_map(|v| long_bytes(*v as i64))
        .collect();
    b.op(I::LocalGet(model_data));
    b.op(Op::CConst(if ranges.is_empty() { vec![0u8; 8] } else { ranges }.into()));
    b.op(Op::PtrStore(c_offset!(M, discreteChangeRanges) as u32));
    let language = Flags::getConfigString(Flags::LINEARIZATION_DUMP_LANGUAGE.clone()).ok()?;
    let language = match language.as_str() {
        "none" | "modelica" => 0,
        "matlab" => 1,
        "julia" => 2,
        "python" => 3,
        _ => return None,
    };
    macro_rules! field {
        ($($path:tt)+) => {
            (c_offset!(M, $($path)+), field_size(|m: &M| &m.$($path)+))
        };
    }
    let testsuite = openmodelica_util::Testsuite::isRunning().ok()? as i32;
    for ((field, size), value) in [
        (field!(runTestsuite), testsuite),
        (field!(modelDataXml.modelInfoXmlLength), 0),
        (field!(modelDataXml.nProfileBlocks), 0),
        (field!(linearizationDumpLanguage), language),
    ] {
        store_integer(&mut b, model_data, field, size, value);
    }
    work.push(b.job(model("setupDataStruc"), None));
    if crate::Codegen::lower::c_layout::is_fmi() {
        work.extend(fmu_glue(sim_code, prefix)?);
        work.push(fmu_model(sim_code, guid)?);
        return Some(work);
    }

    // int main(int argc, char **argv); in wasm the run its host continues in
    // steps instead (`omc_model_session_start`).
    let level = openmodelica_util::Flags::getConfigString(openmodelica_util::Flags::PROFILING_LEVEL.clone()).ok()?;
    let p = crate::Codegen::lower::c_runtime::profiling();
    let measure = match (level.as_str() == "blocks+html", p.blocks, p.all) {
        (true, ..) => 5,
        (_, true, _) => 1,
        (_, _, true) => 2,
        _ => 0,
    };
    let wasm = crate::Codegen::lower::c_layout::is_wasm32();
    let (names, callee): (&[&str], _) = match wasm {
        true => (&["omc_session_main"], "omc_model_session_start"),
        // omcDllMain: the entry of the shared library that link.rs makes.
        false => (&["main", "omcDllMain"], "omc_model_main"),
    };
    for name in names {
        let mut b = Body::new(&[VTy::I32, VTy::Ptr]);
        b.op(I::LocalGet(0));
        b.op(I::LocalGet(1));
        b.op(function_address(model("setupDataStruc"), ptrs(2), None));
        b.op(I::I32Const(sim_code.daeModeData.is_some() as i32));
        b.op(I::I32Const(measure));
        match parmod {
            true => {
                b.op(function_address(model("parmodInit"), ptrs(3), None));
                b.op(function_address(model("parmodDone"), Vec::new(), None));
            }
            false => {
                b.op(Op::CSize(0));
                b.op(Op::CSize(0));
            }
        }
        b.call(
            callee,
            &[VTy::I32, VTy::Ptr, VTy::Ptr, VTy::I32, VTy::I32, VTy::Ptr, VTy::Ptr],
            int,
        );
        super::native::export(name);
        work.push(b.job(name.to_string(), int));
    }
    if wasm {
        work.extend(fmu_glue(sim_code, prefix)?);
        work.push(fmu_model(sim_code, guid)?);
    }
    Some(work)
}

/// What `<Model>_FMU.c` gives the FMU runtime of the C+Rust runtime
/// (`FMUExportC.translateModel`), so the same module is an FMU's model.
fn fmu_glue(sim_code: &SimCode::SimCode, prefix: &str) -> Option<Vec<Work>> {
    use openmodelica_codegen_util::SimCodeCodegenUtil;
    let arrays = SimCodeCodegenUtil::fmi3Arrays(&metamodelica::Ref::new(sim_code.clone())).ok()?;
    let (vrs, lens): (Vec<i32>, Vec<i32>) = lst(&arrays).copied().unzip();
    let words = |v: &[i32]| {
        (
            4 * v.len().max(1),
            v.iter().enumerate().map(|(i, x)| (4 * i, Field::I32(*x))).collect(),
        )
    };
    let ((nv, vr_fields), (nl, len_fields)) = (words(&vrs), words(&lens));
    let size = c_size::<abi::threadData_t>() as i32;
    let mut work = vec![
        Work::Struct(
            "omc_fmu_threadDataSize".into(),
            ptr_size() as usize,
            vec![(0, Field::I32(size))],
            false,
        ),
        Work::Struct(
            "omc_fmu3_nArrays".into(),
            4,
            vec![(0, Field::I32(vrs.len() as i32))],
            false,
        ),
        Work::Struct("omc_fmu3_arrayVrs".into(), nv, vr_fields, false),
        Work::Struct("omc_fmu3_arrayLengths".into(), nl, len_fields, false),
    ];
    let mut b = Body::model();
    if sim_code.daeModeData.is_some() {
        b.op(Op::CSymbol("compiledInDAEMode"));
        b.op(I::I32Const(1));
        b.op(I::I32Store(mem_arg(0, 2)));
    }
    b.call_model(format!("{prefix}_setupDataStruc"));
    super::native::export("omc_fmu_setupDataStruc");
    work.push(b.job("omc_fmu_setupDataStruc".to_string(), None));
    Some(work)
}

thread_local! {
    /// `me`, `cs` or `me_cs`: the kind of the FMU that the model is compiled for.
    static FMU_TYPE: std::cell::RefCell<String> = const { std::cell::RefCell::new(String::new()) };
}

/// `f` with the model compiled for an FMU of `fmu_type`.
#[cfg(feature = "native")]
pub(super) fn with_fmu_type<R>(fmu_type: &str, f: impl FnOnce() -> R) -> R {
    struct Restore(String);
    impl Drop for Restore {
        fn drop(&mut self) {
            FMU_TYPE.set(std::mem::take(&mut self.0));
        }
    }
    let _restore = Restore(FMU_TYPE.replace(fmu_type.to_string()));
    f()
}

/// `omc_fmu_model` of `fmi-export/fmu_model.h` (`FMUExportC.translateModel`), all
/// zero for a model that is not an FMU's.
fn fmu_model(sim_code: &SimCode::SimCode, guid: &str) -> Option<Work> {
    use openmodelica_codegen_util::SimCodeCodegenUtil as U;
    // The guid, ten ints, the two state tables, six OMC_FMU_VR_MAPs, setExternalFunction
    // and coSimulation.
    let p = ptr_size() as usize;
    let tables = (p + 40).next_multiple_of(p);
    let map_size = 4usize.next_multiple_of(p) + 2 * p;
    let maps = tables + 2 * p;
    let size = maps + 6 * map_size + 2 * p;
    super::native::export("omc_fmu_model");
    let sc = metamodelica::Ref::new(sim_code.clone());
    if !U::isFMUSimCode(&sc) {
        return Some(Work::Struct("omc_fmu_model".into(), size, Vec::new(), false));
    }
    let mi = &sim_code.modelInfo;
    let vars = &mi.vars;
    if crate::Codegen::lower::c_layout::is_fmi() && U::countDynamicExternalFunctions(&mi.functions) > 0 {
        record_error(format!(
            "Codegen: {} has external functions that the importer sets, which a native FMU does not have yet",
            super::native::model_name(sim_code)
        ));
        return None;
    }
    let n = |l: &metamodelica::List<metamodelica::Ref<SimCodeVar::SimVar>>| U::numScalarElems(l).ok();
    let reals = 2 * n(&vars.stateVars)?
        + n(&vars.discreteAlgVars)?
        + n(&vars.algVars)?
        + n(&vars.paramVars)?
        + n(&vars.aliasVars)?;
    let integers = n(&vars.intAlgVars)? + n(&vars.intParamVars)? + n(&vars.intAliasVars)?;
    let booleans = n(&vars.boolAlgVars)? + n(&vars.boolParamVars)? + n(&vars.boolAliasVars)?;
    let strings = n(&vars.stringAlgVars)? + n(&vars.stringParamVars)? + n(&vars.stringAliasVars)?;
    let words = |v: &[i32]| -> Vec<u8> {
        match v.is_empty() {
            true => vec![0; 4],
            false => v.iter().flat_map(|x| x.to_le_bytes()).collect(),
        }
    };
    let states: Vec<i32> = lst(&U::fmuStateValueReferences(&sc, false).ok()?).copied().collect();
    let derivatives: Vec<i32> = lst(&U::fmuStateValueReferences(&sc, true).ok()?).copied().collect();
    let fmu_type = FMU_TYPE.with_borrow(Clone::clone);
    let fmi3 = fmi_version_is_3()?;
    let vr_maps: [Vec<(i32, i32)>; 6] = [
        lst(&U::fmuRealVariableNumbers(&vars.inputVars, &sc).ok()?)
            .copied()
            .collect(),
        lst(&U::fmuRealVariableNumbers(&vars.outputVars, &sc).ok()?)
            .copied()
            .collect(),
        lst(&U::fmuOutputDerivatives(&sc, &ArcStr::from(fmu_type.as_str())).ok()?)
            .copied()
            .collect(),
        lst(&U::fmuInitialUnknowns(&sc, false).ok()?).copied().collect(),
        lst(&U::fmuInitialUnknowns(&sc, true).ok()?).copied().collect(),
        match fmi3 {
            true => lst(&U::fmi3Arrays(&sc).ok()?).copied().collect(),
            false => Vec::new(),
        },
    ];
    let mut guid_bytes = format!("{{{guid}}}").into_bytes();
    guid_bytes.push(0);
    let mut fields = vec![(0, Field::Bytes(guid_bytes, 1))];
    for (k, count) in [
        states.len() as i32,
        mi.varInfo.numZeroCrossings,
        reals,
        mi.varInfo.numRealInputVars,
        integers,
        booleans,
        strings,
        metamodelica::listLength(vars.extObjVars.clone()) as i32,
        mi.nClocks,
        0,
    ]
    .into_iter()
    .enumerate()
    {
        fields.push((p + 4 * k, Field::I32(count)));
    }
    fields.push((tables, Field::Bytes(words(&states), 4)));
    fields.push((tables + p, Field::Bytes(words(&derivatives), 4)));
    // OMC_FMU_VR_MAP: int size; const unsigned int *vrs; const int *values.
    for (k, map) in vr_maps.iter().enumerate() {
        let at = maps + map_size * k;
        if map.is_empty() {
            continue;
        }
        let (vrs, values): (Vec<i32>, Vec<i32>) = map.iter().copied().unzip();
        fields.push((at, Field::I32(map.len() as i32)));
        fields.push((at + map_size - 2 * p, Field::Bytes(words(&vrs), 4)));
        fields.push((at + map_size - p, Field::Bytes(words(&values), 4)));
    }
    if openmodelica_util::FMI::isFMICSType(&ArcStr::from(fmu_type.as_str()))
        && !openmodelica_util::Config::simCodeRustRuntime().ok()?
    {
        fields.push((maps + 6 * map_size + p, Field::Symbol("omc_fmu_co_simulation".into())));
    }
    Some(Work::Struct("omc_fmu_model".into(), size, fields, false))
}

fn fmi_version_is_3() -> Option<bool> {
    let version = openmodelica_util::Flags::getConfigString(openmodelica_util::Flags::FMI_VERSION.clone()).ok()?;
    Some(version.as_str() != "2.0")
}

/// `--parmodauto`: the `functionODE_systems` table of the ODE equation
/// functions, the ParModelica model in `pm_model`, and the functions that
/// `omc_model_main` calls before and after the simulation.
fn parmod_work(sim_code: &SimCode::SimCode, prefix: &str) -> Option<Vec<Work>> {
    let model = |name: &str| format!("{prefix}_{name}");
    let pm_model = model("pm_model");
    let table = model("functionODE_systems");
    let eqs: Vec<&metamodelica::Ref<SimCode::SimEqSystem>> = lst(&sim_code.odeEquations).flat_map(lst).collect();
    let mut work = vec![Work::Struct(pm_model.clone(), 8, Vec::new(), true)];
    // As the C template: no entry for an empty algorithm, and as many words
    // as equations.
    let mut entries = Vec::with_capacity(eqs.len());
    for eq in &eqs {
        if matches!(&***eq, SimCode::SimEqSystem::SES_ALGORITHM { statements, .. } if statements.is_empty()) {
            continue;
        }
        entries.push(Some(Field::Function(Arc::new(CFn {
            name: format!("{prefix}_eqFunction_{}", general_index(eq)?).into(),
            params: vec![VTy::Ptr; 2].into(),
            result: None,
            agg: None,
        }))));
    }
    entries.resize_with(eqs.len(), || None);
    if !eqs.is_empty() {
        work.push(word_table(table.clone(), entries));
    }
    let mut b = Body::new(&[VTy::Ptr; 3]);
    b.op(Op::CNamed(pm_model.as_str().into()));
    b.op(Op::CStr(sim_code.fileNamePrefix.as_str().into()));
    for param in 0..3 {
        b.op(I::LocalGet(param));
    }
    b.call("PM_Model_create", &[VTy::Ptr; 4], Some(VTy::Ptr));
    b.op(Op::PtrStore(0));
    b.op(Op::CNamed(pm_model.as_str().into()));
    b.op(Op::PtrLoad(0));
    b.op(match eqs.is_empty() {
        true => Op::CSize(0),
        false => Op::CNamed(table.as_str().into()),
    });
    b.call("PM_Model_load_ODE_system", &[VTy::Ptr; 2], None);
    work.push(b.job(model("parmodInit"), None));
    let mut b = Body::new(&[]);
    b.op(Op::CNamed(pm_model.as_str().into()));
    b.op(Op::PtrLoad(0));
    b.call("dump_times", &[VTy::Ptr], None);
    work.push(b.job(model("parmodDone"), None));
    Some(work)
}

/// `assertTableEntry`: for an assert `x >= low`, `x <= high` or both of a Real
/// variable `x`, its position in `realVars` and the bounds.
fn assert_bounds(eq: &SimCode::SimEqSystem, sim: &SimCtx) -> Option<(u32, f64, f64)> {
    use crate::Codegen::lower::c_runtime::real_position;
    let SimCode::SimEqSystem::SES_ALGORITHM { statements, .. } = eq else {
        return None;
    };
    let mut statements = lst(statements);
    let (Some(statement), None) = (statements.next(), statements.next()) else {
        return None;
    };
    let DAE::Statement::STMT_ASSERT { cond, .. } = &**statement else {
        return None;
    };
    let literal = |e: &DAE::Exp| match e {
        DAE::Exp::RCONST { real } => Some(real.0),
        DAE::Exp::UNARY {
            operator: DAE::Operator::UMINUS { .. },
            exp,
        } => match &**exp {
            DAE::Exp::RCONST { real } => Some(-real.0),
            _ => None,
        },
        _ => None,
    };
    // (position, bound, whether the bound is the low one)
    let side = |e: &DAE::Exp| -> Option<(u32, f64, bool)> {
        let DAE::Exp::RELATION {
            exp1,
            operator,
            exp2,
            index: -1,
            ..
        } = e
        else {
            return None;
        };
        let low = match operator {
            DAE::Operator::GREATEREQ { .. } => true,
            DAE::Operator::LESSEQ { .. } => false,
            _ => return None,
        };
        let DAE::Exp::CREF { componentRef, ty } = &**exp1 else {
            return None;
        };
        if !matches!(&**ty, DAE::Type::T_REAL { .. }) {
            return None;
        }
        match real_position(sim, componentRef)? {
            (false, position) => Some((position, literal(exp2)?, low)),
            _ => None,
        }
    };
    match &**cond {
        DAE::Exp::LBINARY {
            exp1,
            operator: DAE::Operator::AND { .. },
            exp2,
        } => match (side(exp1)?, side(exp2)?) {
            ((p1, low, true), (p2, high, false)) if p1 == p2 => Some((p1, low, high)),
            _ => None,
        },
        relation => match side(relation)? {
            (position, low, true) => Some((position, low, f64::INFINITY)),
            (position, high, false) => Some((position, f64::NEG_INFINITY, high)),
        },
    }
}
