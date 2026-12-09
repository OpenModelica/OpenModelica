//! Native code for whole files of a C model. When every function of a file
//! `<prefix><suffix>` of the C templates is native, the templates do not write
//! the file and the makefile does not compile it.

use core::mem::offset_of;

use super::native::{Job, State, Work, list_specs, spec_work};
use super::*;
use crate::CodegenWasmJitFunctions::c_data::{CContext, DISCRETE_CALL, ERROR_STATE, NEED_TO_ITERATE, abi};
use crate::CodegenWasmJitFunctions::{CFn, Op, VTy, mem_arg, note_decline};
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
        self.op(I::I32Load(mem_arg(ERROR_STATE, 2)));
    }

    /// `data->simulationInfo` in a new local.
    fn simulation_info(&mut self) -> u32 {
        let info = self.local(VTy::Ptr);
        self.op(I::LocalGet(0));
        self.op(Op::PtrLoad(offset_of!(abi::DATA, simulationInfo) as u32));
        self.op(I::LocalSet(info));
        info
    }

    /// `if (measure_time_flag) function(timer);`, without the test when
    /// profiling.
    fn timer(&mut self, function: &'static str, timer: i32, result: Option<VTy>) {
        let profiling = crate::CodegenWasmJitFunctions::c_runtime::profiling().functions;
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
        match core::mem::size_of::<core::ffi::c_long>() {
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
/// (`equationIndexGeneral`), or `None` for a dynamically torn system.
fn general_index(eq: &SimCode::SimEqSystem) -> Option<i32> {
    use SimCode::SimEqSystem as E;
    match eq {
        E::SES_ALIAS { aliasOf, .. } => Some(*aliasOf),
        E::SES_LINEAR {
            alternativeTearing: Some(_),
            ..
        }
        | E::SES_NONLINEAR {
            alternativeTearing: Some(_),
            ..
        } => None,
        other => Some(eq_index_of(other)).filter(|i| *i >= 0),
    }
}

/// The functions of the files that can be native as a whole, and the suffixes
/// of those files.
pub(super) fn glue(
    sim_code: &SimCode::SimCode,
    prefix: &str,
    guid: &str,
    linearization: &str,
    state: &State,
    done: &HashSet<i32>,
    by_name: &HashMap<String, FnInfo>,
    literals: &mut Literals,
) -> (Vec<Work>, Vec<&'static str>) {
    let mut work = Vec::new();
    let mut files = Vec::new();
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
        b.op(Op::PtrLoad(offset_of!(abi::DATA, localData) as u32));
        b.op(Op::PtrLoad(0));
        b.op(Op::PtrLoad(offset_of!(abi::SIMULATION_DATA, realVars) as u32));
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
        files.push("_10asr.c");
    }

    // `functionStoreDelayed`.
    if let Some(job) = store_delayed(sim_code, prefix, state, by_name, literals) {
        work.push(job);
        files.push("_07dly.c");
    }

    // `functionCallExternalObjectDestructors`.
    if let Some(destructors) = ext_obj_destructors(sim_code) {
        let ext_objs = offset_of!(abi::SIMULATION_INFO, extObjs) as u32;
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
        files.push("_01exo.c");
    }

    // `functionInitialStateSets`: `<prefix>_native_initializeStateSets(data,
    // NULL, statesetData, nStateSets)` does the work.
    if let Some(set_work) = state_sets(sim_code, prefix, state, by_name, literals) {
        work.extend(set_work);
        files.push("_04set.c");
    } else {
        glue_declined(prefix, "_04set.c", "a state set");
    }

    // `functionAlgebraic`.
    let systems: Option<Vec<Vec<i32>>> = lst(&sim_code.algebraicEquations)
        .map(|eqs| lst(eqs).map(|eq| general_index(eq)).collect())
        .collect();
    if let Some(systems) = systems {
        let mut b = Body::model();
        b.timer("rt_tick", SIM_TIMER_ALGEBRAICS, None);
        let info = b.simulation_info();
        b.count(
            info,
            offset_of!(abi::SIMULATION_INFO, callStatistics.functionAlgebraics),
        );
        b.call_model(format!("{prefix}_function_savePreSynchronous"));
        for (n, eqs) in systems.iter().enumerate() {
            let name = format!("{prefix}_nativeAlg_{n}");
            let fuse = eqs.iter().all(|index| done.contains(index));
            for spec in list_specs(prefix, name.clone(), eqs, fuse, true) {
                work.push(spec_work(state, by_name, literals, prefix, spec));
            }
            emit_system(&mut b, info, name);
        }
        b.timer("rt_accumulate", SIM_TIMER_ALGEBRAICS, Some(VTy::F64));
        b.op(I::I32Const(0));
        work.push(b.job(format!("{prefix}_functionAlgebraics"), Some(VTy::I32)));
        files.push("_09alg.c");
    }

    // `simulationFile_inz` of a model without mixed systems.
    let initial = [
        &sim_code.initialEquations,
        &sim_code.initialEquations_lambda0,
        &sim_code.removedInitialEquations,
    ];
    let removed = removed_initial(sim_code, prefix, state, by_name, literals);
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
            let list = format!("{prefix}_native_{name}");
            for spec in list_specs(prefix, list.clone(), &calls(eqs), false, false) {
                work.push(spec_work(state, by_name, literals, prefix, spec));
            }
            let mut b = Body::model();
            let info = b.simulation_info();
            for (discrete, call) in [(1, true), (0, false)] {
                b.op(I::LocalGet(info));
                b.op(I::I32Const(discrete));
                b.op(I::I32Store(mem_arg(DISCRETE_CALL, 2)));
                if call {
                    b.call_model(list.clone());
                }
            }
            b.op(I::I32Const(0));
            work.push(b.job(format!("{prefix}_{name}"), Some(VTy::I32)));
        }
        work.extend(removed);
        files.push("_06inz.c");
    } else if sim_code.modelInfo.varInfo.numMixedSystems != 0 {
        glue_declined(prefix, "_06inz.c", "mixed systems");
    } else if !removed_ok {
        glue_declined(prefix, "_06inz.c", "a removed initial equation");
    } else {
        glue_declined(prefix, "_06inz.c", "an initial equation that is not native");
    }

    // `simulationFile_bnd`.
    let literal = |eq: &SimCode::SimEqSystem| match eq {
        SimCode::SimEqSystem::SES_SIMPLE_ASSIGN { exp, .. } => matches!(
            &**exp,
            DAE::Exp::ICONST { .. } | DAE::Exp::RCONST { .. } | DAE::Exp::BCONST { .. } | DAE::Exp::ENUM_LITERAL { .. }
        ),
        _ => false,
    };
    let starts: Vec<i32> = lst(&sim_code.startValueEquations).map(|eq| eq_index_of(eq)).collect();
    let attributes = attribute_equations(sim_code, prefix, state, by_name, literals);
    let tunable: Option<Vec<(u32, i32)>> = lst(&sim_code.paramDeps.eqs)
        .enumerate()
        .filter_map(|(k, e)| e.eq.as_ref().map(|eq| (k, eq)))
        .map(|(k, eq)| {
            general_index(eq)
                .filter(|index| done.contains(index))
                .map(|index| (k as u32, index))
        })
        .collect();
    if attributes.is_some()
        && ext_obj_destructors(sim_code).is_some()
        && let Some(tunable) = tunable
        && starts.iter().all(|index| done.contains(index))
        && lst(&sim_code.parameterEquations).all(|eq| literal(eq) || is_native(eq, done))
    {
        if let (Some(parameters), Some((attribute_work, calls))) = (
            bound_parameters(sim_code, prefix, state, by_name, literals, &literal),
            attributes,
        ) {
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
                b.op(I::I32Load(mem_arg(ERROR_STATE, 2)));
                b.op(I::If(we::BlockType::Empty));
                b.op(I::I32Const(1));
                b.op(I::Return);
                b.op(I::End);
                b.op(I::End);
            }
            b.op(I::I32Const(0));
            work.push(b.job(format!("{prefix}_updateTunableParameters"), Some(VTy::I32)));
            files.push("_08bnd.c");
        }
    }

    // `simulationFile_evt`.
    if let Some(events) = events(sim_code, prefix, state, done, by_name, literals) {
        work.extend(events);
        files.push("_05evt.c");
    } else {
        let in_loop = lst(&sim_code.zeroCrossings)
            .chain(lst(&sim_code.relations))
            .any(|zc| zc.iter.is_some());
        let detail = crate::CodegenWasmJitFunctions::take_decline_detail().unwrap_or_default();
        glue_declined(
            prefix,
            "_05evt.c",
            &match in_loop {
                true => "a zero crossing in a for-loop".to_string(),
                false => format!("an event function that is not lowered {detail}"),
            },
        );
    }

    // `simulationFile_nls`.
    let declined = |file: &str| {
        let detail = crate::CodegenWasmJitFunctions::take_decline_detail();
        glue_declined(prefix, file, detail.as_deref().unwrap_or("not lowered"));
    };
    if let Some(systems) = nonlinear_file(sim_code, prefix, state, done) {
        work.extend(systems);
        files.push("_02nls.c");
    } else {
        declined("_02nls.c");
    }

    // `simulationFile_lsy`.
    if let Some(systems) = linear_file(sim_code, prefix, state, done, by_name, literals) {
        work.extend(systems);
        files.push("_03lsy.c");
    } else {
        declined("_03lsy.c");
    }

    // `simulationFile_jac`.
    if let Some(jacobians) = jacobian_file(sim_code, prefix, state, by_name, literals) {
        work.extend(jacobians);
        files.push("_12jac.c");
    } else {
        declined("_12jac.c");
    }

    // The files that have no code: the mixed systems of a model without them,
    // the functions and records of a model without functions. The templates
    // still write them; the makefile does not compile them.
    if sim_code.modelInfo.varInfo.numMixedSystems == 0 {
        files.push("_11mix.c");
    }
    if sim_code.modelInfo.functions.is_empty()
        && sim_code.recordDecls.is_empty()
        && sim_code.literals.is_empty()
        && sim_code.generic_loop_calls.is_empty()
        && sim_code.externalFunctionIncludes.is_empty()
    {
        files.push("_functions.c");
        files.push("_records.c");
    }

    // `simulationFile`, the main file.
    if let Some(main) = main_file(sim_code, prefix, guid, state, done, by_name, literals) {
        work.extend(main);
        files.push(".c");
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
            b.op(I::I32Const(0));
            work.push(b.job(format!("{prefix}_{name}"), Some(VTy::I32)));
        }
        files.push("_13opt.c");
    }

    // `simulationFile_lnz`: each function returns the text of the template,
    // or prints its message and returns "".
    let frames = ["linear_model_frame", "linear_model_datarecovery_frame"]
        .map(|name| linear_model_frame(linearization, &format!("{prefix}_{name}")).map(|f| (name, f)));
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
        files.push("_14lnz.c");
    } else {
        glue_declined(prefix, "_14lnz.c", "a linear model frame of another form");
    }

    // `simulationFile_syn`.
    if let Some(syn) = synchronous(sim_code, prefix, state, done, by_name, literals) {
        work.extend(syn);
        files.push("_15syn.c");
    }

    // `simulationFile_dae`.
    match &sim_code.daeModeData {
        None => {
            let mut b = Body::model();
            b.op(I::I32Const(-1));
            work.push(b.job(format!("{prefix}_initializeDAEmodeData"), Some(VTy::I32)));
            files.push("_16dae.c");
        }
        Some(dae) => match dae_file(dae, prefix, state, done, by_name, literals) {
            Some(dae) => {
                work.extend(dae);
                files.push("_16dae.c");
            }
            None => {
                let detail = crate::CodegenWasmJitFunctions::take_decline_detail();
                glue_declined(prefix, "_16dae.c", detail.as_deref().unwrap_or("DAE mode not lowered"));
            }
        },
    }

    // `simulationFile_spd`.
    if sim_code.spatialInfo.spatialDistributions.is_empty() {
        for name in ["function_storeSpatialDistribution", "function_initSpatialDistribution"] {
            let mut b = Body::model();
            b.op(I::I32Const(0));
            work.push(b.job(format!("{prefix}_{name}"), Some(VTy::I32)));
        }
        files.push("_18spd.c");
    } else {
        match spatial_functions(sim_code, prefix, state, by_name, literals) {
            Some(jobs) => {
                work.extend(jobs);
                files.push("_18spd.c");
            }
            None => {
                let detail = crate::CodegenWasmJitFunctions::take_decline_detail();
                glue_declined(
                    prefix,
                    "_18spd.c",
                    detail.as_deref().unwrap_or("spatialDistribution not lowered"),
                );
            }
        }
    }
    (work, files)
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
    let word = core::mem::size_of::<usize>() as u32;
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
    b.op(Op::CNamed(format!("{list}_table").as_str().into()));
    b.op(I::LocalGet(next));
    b.op(Op::PtrLoad(0));
    b.op(Op::PtrIndex(word));
    b.op(Op::PtrLoad(0));
    b.op(Op::CCallPtr(Arc::new(CFn {
        name: "eqFunction".into(),
        params: vec![VTy::Ptr; params].into(),
        result: None,
        agg: None,
    })));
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

/// [`emit_selection`] with `simulationInfo->evalSelection`.
fn emit_system(b: &mut Body, info: u32, list: String) {
    emit_selection(b, info, offset_of!(abi::SIMULATION_INFO, evalSelection), list, 2);
}

/// `functionUpdateBoundParameters`: the assignments of literals with
/// `time_unvarying = 1`, then the other parameter equations. `None` when an
/// assignment cannot be lowered.
fn bound_parameters(
    sim_code: &SimCode::SimCode,
    prefix: &str,
    state: &State,
    by_name: &HashMap<String, FnInfo>,
    literals: &mut Literals,
    literal: &dyn Fn(&SimCode::SimEqSystem) -> bool,
) -> Option<Vec<Work>> {
    use crate::CodegenWasmJitFunctions::c_runtime::emit_time_unvarying;
    let mut work = Vec::new();
    let others: Vec<i32> = lst(&sim_code.parameterEquations)
        .filter(|eq| !literal(eq))
        .filter(|eq| !matches!(&***eq, SimCode::SimEqSystem::SES_ALGORITHM { statements, .. } if statements.is_empty()))
        .filter_map(|eq| general_index(eq))
        .collect();
    let list = format!("{prefix}_native_updateBoundParameters");
    for spec in list_specs(prefix, list.clone(), &others, false, false) {
        work.push(spec_work(state, by_name, literals, prefix, spec));
    }
    let mut ctx = FnCtx::new_native(state.sim.clone(), by_name, literals);
    for eq in lst(&sim_code.parameterEquations).filter(|eq| literal(eq)) {
        let SimCode::SimEqSystem::SES_SIMPLE_ASSIGN { cref, exp, .. } = &**eq else {
            return None;
        };
        let lhs = DAE::Exp::CREF {
            componentRef: cref.clone(),
            ty: t_real(),
        };
        ctx.sim_assign(&lhs, exp).ok()?;
        emit_time_unvarying(&mut ctx, cref).ok()?;
    }
    let destructors = ext_obj_destructors(sim_code)?;
    if !destructors.is_empty() {
        let ext_objs = offset_of!(abi::SIMULATION_INFO, extObjs) as u32;
        ctx.emit(I::LocalGet(0));
        ctx.emit(Op::PtrLoad(offset_of!(abi::DATA, simulationInfo) as u32));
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
fn removed_initial(
    sim_code: &SimCode::SimCode,
    prefix: &str,
    state: &State,
    by_name: &HashMap<String, FnInfo>,
    literals: &mut Literals,
) -> Option<Work> {
    use crate::CodegenWasmJitFunctions::c_runtime;
    let sim = SimCtx {
        c_context: CContext::Other,
        ..state.sim.clone()
    };
    let mut ctx = FnCtx::new_native(sim, by_name, literals);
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

/// `initializeStateSets(nStateSets, statesetData, data)` and the native
/// function that it calls.
fn state_sets(
    sim_code: &SimCode::SimCode,
    prefix: &str,
    state: &State,
    by_name: &HashMap<String, FnInfo>,
    literals: &mut Literals,
) -> Option<Vec<Work>> {
    let inner = format!("{prefix}_native_initializeStateSets");
    let mut ctx = FnCtx::new_native_params(state.sim.clone(), by_name, literals, 4);
    for (i, set) in lst(&sim_code.stateSets).enumerate() {
        crate::CodegenWasmJitFunctions::c_runtime::emit_state_set(&mut ctx, i as u32, set, prefix).ok()?;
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
/// `daeModeData`.
pub(super) fn dae_slots(
    dae: &SimCode::DaeModeData,
) -> Result<Arc<HashMap<String, crate::CodegenWasmJitFunctions::SimSlot>>> {
    use crate::CodegenWasmJitFunctions::c_data::{DAE_AUX_OFF, DAE_RESIDUAL_OFF};
    use crate::CodegenWasmJitFunctions::{Neg, SimSlot, WTy};
    let mut slots = HashMap::default();
    for (list, region) in [(&dae.residualVars, DAE_RESIDUAL_OFF), (&dae.auxiliaryVars, DAE_AUX_OFF)] {
        for sv in lst(list) {
            let index = u32::try_from(sv.index).map_err(|_| "CodegenNative: DAE mode variable without an index")?;
            let slot = SimSlot {
                off: SimOff::from(region + 8 * index),
                wty: WTy::F64,
                negate: Neg::None,
                heap: false,
                pre: 0,
            };
            slots.insert(sim_cref_key(&sv.name)?, slot);
        }
    }
    Ok(Arc::new(slots))
}

/// The functions of `simulationFile_dae` in DAE mode: the equations of the
/// residuals, `evaluateDAEResiduals` and `initializeDAEmodeData`.
fn dae_file(
    dae: &SimCode::DaeModeData,
    prefix: &str,
    state: &State,
    done: &HashSet<i32>,
    by_name: &HashMap<String, FnInfo>,
    literals: &mut Literals,
) -> Option<Vec<Work>> {
    use super::equations::eq_attr_of;
    use super::native::lower_one;
    use crate::CodegenWasmJitFunctions::Neg;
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
    let mut calls = Vec::new();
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
        calls.push((index, stages, discrete));
        if done.contains(&index) {
            continue;
        }
        let mut ctx = FnCtx::new_native(sim.clone(), by_name, literals);
        noted(lower_one(&mut ctx, eq, index))?;
        let (locals, ops) = ctx.finish_native();
        work.push(Work::Function(Job::equation(
            format!("{prefix}_eqFunction_{index}"),
            locals,
            ops,
        )));
    }

    // `evaluateDAEResiduals(data, threadData, currentEvalStage)`.
    const SIM_TIMER_DAE: i32 = 15;
    let mut b = Body::new(&[VTy::Ptr, VTy::Ptr, VTy::I32]);
    let info = b.simulation_info();
    b.count(info, offset_of!(abi::SIMULATION_INFO, callStatistics.functionEvalDAE));
    b.timer("rt_tick", SIM_TIMER_DAE, None);
    let not_discrete = b.local(VTy::I32);
    b.op(I::LocalGet(2));
    b.op(Op::CSymbol("EVAL_DISCRETE"));
    b.op(I::I32Load(mem_arg(0, 2)));
    b.op(I::I32Ne);
    b.op(I::LocalSet(not_discrete));
    for (index, stages, discrete) in calls {
        // `(evalStages & currentEvalStage) && !((currentEvalStage != EVAL_DISCRETE) ? discrete : 0)`
        b.op(I::I32Const(stages));
        b.op(I::LocalGet(2));
        b.op(I::I32And);
        b.op(I::I32Const(0));
        b.op(I::I32Ne);
        if discrete {
            b.op(I::LocalGet(not_discrete));
            b.op(I::I32Eqz);
            b.op(I::I32And);
        }
        b.op(I::If(we::BlockType::Empty));
        b.call_model(format!("{prefix}_eqFunction_{index}"));
        b.op(I::LocalGet(1));
        b.op(I::I32Const(index));
        b.op(I::I32Store(mem_arg(
            offset_of!(abi::threadData_t, lastEquationSolved) as u32,
            2,
        )));
        b.op(I::End);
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
    if matches!(&jm.sparsityMatrix, SimCode::Sparsity::SPARSITY { .. }) {
        crate::CodegenWasmJitFunctions::note_decline(|| "DAE mode with a resizable sparsity pattern".to_string());
        return None;
    }
    let mut b = Body::new(&[VTy::Ptr; 2]);
    let n_res = lst(&dae.residualVars).count() as i32;
    let n_aux = lst(&dae.auxiliaryVars).count() as i32;
    // `crefToIndex`: the position of each algebraic unknown in realVars.
    let c = state.sim.c_data.clone()?;
    let mut alg = Vec::new();
    for v in lst(&dae.algebraicVars) {
        let slot = state.sim.vars.get(&sim_cref_key(&v.name).ok()?)?;
        let (region, rel) = c.resolve(plain_off(slot.off).ok()?).ok()?;
        if region != crate::CodegenWasmJitFunctions::c_data::CRegion::RealVars || slot.negate != Neg::None {
            crate::CodegenWasmJitFunctions::note_decline(|| "DAE mode algebraic unknown outside realVars".to_string());
            return None;
        }
        alg.push((rel / 8) as i32);
    }
    let long = |b: &mut Body, field: usize, value: i32| {
        b.op(I::LocalGet(1));
        b.op(Op::CLong(value));
        b.op(match core::mem::size_of::<core::ffi::c_long>() {
            8 => Op::PtrStore(field as u32),
            _ => I::I32Store(mem_arg(field as u32, 2)).into(),
        });
    };
    long(&mut b, offset_of!(D, nResidualVars), n_res);
    long(&mut b, offset_of!(D, nAlgebraicDAEVars), alg.len() as i32);
    long(&mut b, offset_of!(D, nAuxiliaryVars), n_aux);
    let malloc = |b: &mut Body, field: usize, bytes: u32| {
        b.op(I::LocalGet(1));
        b.op(Op::CSize(bytes));
        b.call("malloc", &[VTy::Ptr], Some(VTy::Ptr));
        b.op(Op::PtrStore(field as u32));
    };
    malloc(&mut b, offset_of!(D, residualVars), 8 * n_res as u32);
    malloc(&mut b, offset_of!(D, auxiliaryVars), 8 * n_aux as u32);
    b.op(I::LocalGet(1));
    b.op(Op::CFnAddr(Arc::new(CFn {
        name: format!("{prefix}_evaluateDAEResiduals").into(),
        params: (&[VTy::Ptr, VTy::Ptr, VTy::I32][..]).into(),
        result: Some(VTy::I32),
        agg: None,
    })));
    b.op(Op::PtrStore(offset_of!(D, evaluateDAEResiduals) as u32));
    malloc(&mut b, offset_of!(D, algIndexes), 4 * alg.len() as u32);
    if !alg.is_empty() {
        b.op(I::LocalGet(1));
        b.op(Op::PtrLoad(offset_of!(D, algIndexes) as u32));
        b.op(Op::CInts(alg.clone().into()));
        b.op(Op::CSize(4 * alg.len() as u32));
        b.call("memcpy", &[VTy::Ptr; 3], Some(VTy::Ptr));
        b.op(I::Drop);
    }
    emit_sparse_pattern_alloc(&mut b, 1, offset_of!(D, sparsePattern), jm)?;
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
    crate::CodegenWasmJitFunctions::c_arrays::release_slots(ctx, &slots);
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
    let head = format!("const char *{name}()");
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
        let detail = crate::CodegenWasmJitFunctions::take_decline_detail();
        note_decline(|| match detail {
            Some(detail) => format!("{e}: {detail}"),
            None => e.to_string(),
        })
    })
    .ok()
}

thread_local! {
    static DECLINED_FILES: std::cell::RefCell<Vec<(String, String)>> = const { std::cell::RefCell::new(Vec::new()) };
}

/// Why a file of the C templates is not native; with `OMC_NATIVE_STATS=2`
/// also printed.
pub(super) fn glue_declined(prefix: &str, file: &str, why: &str) {
    if std::env::var("OMC_NATIVE_STATS").is_ok_and(|v| v == "2") {
        eprintln!("CodegenNative:   file declined: {prefix}{file}: {why}");
    }
    DECLINED_FILES.with(|d| d.borrow_mut().push((file.to_string(), why.to_string())));
}

/// The files that [`glue_declined`] noted since the last call, and why.
pub(super) fn take_declined_files() -> Vec<(String, String)> {
    DECLINED_FILES.with(|d| core::mem::take(&mut *d.borrow_mut()))
}

/// The functions of `simulationFile_syn`, or `None` when an equation of a
/// clocked partition is not native.
fn synchronous(
    sim_code: &SimCode::SimCode,
    prefix: &str,
    state: &State,
    done: &HashSet<i32>,
    by_name: &HashMap<String, FnInfo>,
    literals: &mut Literals,
) -> Option<Vec<Work>> {
    use crate::CodegenWasmJitFunctions::c_clocks::{self, LONG};
    let partitions: Vec<&SimCode::ClockedPartition> = lst(&sim_code.clockedPartitions).collect();
    let mut work = Vec::new();
    let mut systems: Vec<Vec<String>> = Vec::new();
    let mut save_pre = Vec::new();
    for (b, partition) in partitions.iter().enumerate() {
        let mut subs = Vec::new();
        for (s, sub) in lst(&partition.subPartitions).enumerate() {
            let eqs: Vec<_> = lst(&sub.equations).chain(lst(&sub.removedEquations)).collect();
            if !eqs.iter().all(|eq| is_native(eq, done)) {
                glue_declined(prefix, "_15syn.c", "a clocked equation that is not native");
                return None;
            }
            let indices: Vec<i32> = eqs
                .iter()
                .filter(|eq| !matches!(&****eq, SimCode::SimEqSystem::SES_ALGORITHM { statements, .. } if statements.is_empty()))
                .filter_map(|eq| general_index(eq))
                .collect();
            let name = format!("{prefix}_nativeSynchronous_{b}_{s}");
            for spec in list_specs(prefix, name.clone(), &indices, false, false) {
                work.push(spec_work(state, by_name, literals, prefix, spec));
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
    let mut ctx = FnCtx::new_native(other(), by_name, literals);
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

    let mut ctx = FnCtx::new_native_params(other(), by_name, literals, 3);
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
    ctx.emit(Op::CCall(Arc::new(CFn::runtime(
        "omc_unknown_base_partition",
        &[VTy::I32, LONG],
        None,
    ))));
    let (locals, ops) = ctx.finish_native();
    work.push(Work::Function(Job {
        name: format!("{prefix}_function_updateSynchronous"),
        params: vec![VTy::Ptr, VTy::Ptr, LONG],
        result: None,
        locals,
        ops,
        agg: None,
    }));

    let mut b = Body::new(&[VTy::Ptr, VTy::Ptr, LONG, LONG]);
    let unknown = |b: &mut Body, kind: i32, idx: u32| {
        b.op(I::I32Const(kind));
        b.op(I::LocalGet(idx));
        b.call("omc_unknown_base_partition", &[VTy::I32, LONG], None);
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

    let mut ctx = FnCtx::new_native(state.sim.clone(), by_name, literals);
    for var in &save_pre {
        let ty = var.type_.clone();
        let lhs = DAE::Exp::CREF {
            componentRef: var.name.clone(),
            ty: ty.clone(),
        };
        let rhs = DAE::Exp::CREF {
            componentRef: crate::CodegenWasmJitFunctions::pre_cref(&var.name),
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
fn spatial_functions(
    sim_code: &SimCode::SimCode,
    prefix: &str,
    state: &State,
    by_name: &HashMap<String, FnInfo>,
    literals: &mut Literals,
) -> Option<Vec<Work>> {
    let ops = super::aux_fns::spatial_ops(sim_code);
    let mut work = Vec::new();
    for (name, init) in [
        ("function_storeSpatialDistribution", false),
        ("function_initSpatialDistribution", true),
    ] {
        let mut ctx = FnCtx::new_native(state.sim.clone(), by_name, literals);
        in_return_block(&mut ctx, |ctx| match init {
            true => ctx.emit_init_spatial(0, &ops).ok(),
            false => ctx.emit_store_spatial(&ops).ok(),
        })?;
        ctx.emit(I::I32Const(0));
        if !init {
            ctx.emit_thread_data();
            ctx.emit(I::I32Load(mem_arg(
                crate::CodegenWasmJitFunctions::c_data::ERROR_STATE,
                2,
            )));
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
fn store_delayed(
    sim_code: &SimCode::SimCode,
    prefix: &str,
    state: &State,
    by_name: &HashMap<String, FnInfo>,
    literals: &mut Literals,
) -> Option<Work> {
    let delayed = super::aux_fns::delayed_exps(sim_code).ok()?;
    let mut ctx = FnCtx::new_native(state.sim.clone(), by_name, literals);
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
            crate::CodegenWasmJitFunctions::c_runtime::underscore_path(&fullClassName, &mut name);
            Some((*slots.get(&sim_cref_key(&v.name).ok()?)?, format!("{name}_destructor")))
        })
        .collect()
}

/// `if (extObjs[i]) { <destructor>(threadData, extObjs[i]); }` for each.
fn emit_destructors<'d>(emit: &mut dyn FnMut(Op), destructors: impl Iterator<Item = &'d (u32, String)>) {
    let ext_obj = |emit: &mut dyn FnMut(Op), index: u32| {
        emit(I::LocalGet(0).into());
        emit(Op::PtrLoad(offset_of!(abi::DATA, simulationInfo) as u32));
        emit(Op::PtrLoad(offset_of!(abi::SIMULATION_INFO, extObjs) as u32));
        emit(Op::PtrLoad(8 * index));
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
fn attribute_equations(
    sim_code: &SimCode::SimCode,
    prefix: &str,
    state: &State,
    by_name: &HashMap<String, FnInfo>,
    literals: &mut Literals,
) -> Option<(Vec<Work>, [Vec<i32>; 3])> {
    use crate::CodegenWasmJitFunctions::c_runtime::emit_attribute_assign;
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
            let mut ctx = FnCtx::new_native(sim, by_name, literals);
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
fn events(
    sim_code: &SimCode::SimCode,
    prefix: &str,
    state: &State,
    done: &HashSet<i32>,
    by_name: &HashMap<String, FnInfo>,
    literals: &mut Literals,
) -> Option<Vec<Work>> {
    use super::native::Pointee;
    use crate::CodegenWasmJitFunctions::{c_events, dumped_exp};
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
    let mut ctx = FnCtx::new_native(state.sim.clone(), by_name, literals);
    in_return_block(&mut ctx, |ctx| noted(c_events::emit_init_sample(ctx, &samples)))?;
    work.push(pointer_job(ctx, "function_initSample", vec![VTy::Ptr; 2], None));

    // The zero crossings and the relations with their descriptions, one for
    // each iteration of a loop (C's `forIteratorBody`), and whether in a loop.
    type Entry<'a> = (metamodelica::Ref<DAE::Exp>, String, &'a BackendDAE::ZeroCrossing, bool);
    fn expand(list: &List<BackendDAE::ZeroCrossing>) -> Option<Vec<Entry<'_>>> {
        let mut out = Vec::new();
        for zc in lst(list) {
            if zc.iter.is_none() {
                let exp = SimCodeCodegenUtil::stripAsubIfNoIter(zc.relation_.clone(), false);
                let text = dumped_exp(&exp).ok()?;
                out.push((exp, text, zc, false));
                continue;
            }
            let text = dumped_exp(&zc.relation_).ok()?;
            let exps = super::events::expand_iter_crossing_c(&zc.relation_, &zc.iter).ok()?;
            for (k, exp) in exps.into_iter().enumerate() {
                out.push((exp, format!("[{}] {text}", k + 1), zc, true));
            }
        }
        Some(out)
    }
    let crossing_entries = expand(&sim_code.zeroCrossings)?;
    let relation_entries = expand(&sim_code.relations)?;
    let crossings: Vec<metamodelica::Ref<DAE::Exp>> = crossing_entries.iter().map(|e| e.0.clone()).collect();
    let relations: Vec<metamodelica::Ref<DAE::Exp>> = relation_entries.iter().map(|e| e.0.clone()).collect();

    // `const char *zeroCrossingDescription(int i, int **out_EquationIndexes)`.
    let mut b = Body::new(&[VTy::I32, VTy::Ptr]);
    if crossings.is_empty() {
        let null = b.local(VTy::Ptr);
        b.op(I::LocalGet(1));
        b.op(I::LocalGet(null));
        b.op(Op::PtrStore(0));
        b.op(Op::CStr("empty".into()));
    } else {
        let (texts, equations) = (
            format!("{prefix}_native_zeroCrossingTexts"),
            format!("{prefix}_native_zeroCrossingEquations"),
        );
        let mut text = Vec::new();
        let mut occur = Vec::new();
        for (_, desc, zc, _) in &crossing_entries {
            text.push(Pointee::Str(desc.clone()));
            let eqs: Vec<i32> = lst(&zc.occurEquLst).copied().collect();
            occur.push(Pointee::Ints(core::iter::once(eqs.len() as i32).chain(eqs).collect()));
        }
        work.push(Work::Pointers(texts.clone(), text));
        work.push(Work::Pointers(equations.clone(), occur));
        let word = core::mem::size_of::<usize>() as u32;
        b.op(I::LocalGet(1));
        b.op(Op::CNamed(equations.as_str().into()));
        b.op(I::LocalGet(0));
        b.op(Op::PtrIndex(word));
        b.op(Op::PtrLoad(0));
        b.op(Op::PtrStore(0));
        b.op(Op::CNamed(texts.as_str().into()));
        b.op(I::LocalGet(0));
        b.op(Op::PtrIndex(word));
        b.op(Op::PtrLoad(0));
    }
    work.push(b.job(format!("{prefix}_zeroCrossingDescription"), Some(VTy::Ptr)));

    // `function_ZeroCrossingsEquations`.
    let eqs: Vec<i32> = lst(&sim_code.equationsForZeroCrossings)
        .map(|eq| general_index(eq))
        .collect::<Option<_>>()?;
    let list = format!("{prefix}_native_zeroCrossingsEquations");
    let fuse = eqs.iter().all(|index| done.contains(index));
    for spec in list_specs(prefix, list.clone(), &eqs, fuse, false) {
        work.push(spec_work(state, by_name, literals, prefix, spec));
    }
    let mut b = Body::model();
    let info = b.simulation_info();
    b.count(
        info,
        offset_of!(abi::SIMULATION_INFO, callStatistics.functionZeroCrossingsEquations),
    );
    b.call_model(list);
    b.op(I::I32Const(0));
    work.push(b.job(format!("{prefix}_function_ZeroCrossingsEquations"), Some(VTy::I32)));

    // `function_ZeroCrossings(data, threadData, gout)`.
    let mut pieces = Vec::new();
    if crossings.len() > c_events::ENTRIES_MAX {
        let mut position = 0;
        for (k, piece) in crossings.chunks(c_events::ENTRIES_MAX).enumerate() {
            let mut ctx = FnCtx::new_native_params(state.sim.clone(), by_name, literals, 3);
            position = in_return_block(&mut ctx, |ctx| {
                noted(c_events::emit_zero_crossing_values(ctx, piece, position))
            })?;
            let name = format!("function_ZeroCrossings_{k}");
            work.push(pointer_job(ctx, &name, vec![VTy::Ptr; 3], None));
            pieces.push(format!("{prefix}_{name}"));
        }
    }
    let mut ctx = FnCtx::new_native_params(state.sim.clone(), by_name, literals, 3);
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

    // `const char *relationDescription(int i)`.
    let mut b = Body::new(&[VTy::I32]);
    if relations.is_empty() {
        b.op(Op::CStr("empty".into()));
    } else {
        let texts = format!("{prefix}_native_relationTexts");
        let mut text = Vec::new();
        for (_, desc, ..) in &relation_entries {
            text.push(Pointee::Str(desc.clone()));
        }
        work.push(Work::Pointers(texts.clone(), text));
        b.op(Op::CNamed(texts.as_str().into()));
        b.op(I::LocalGet(0));
        b.op(Op::PtrIndex(core::mem::size_of::<usize>() as u32));
        b.op(Op::PtrLoad(0));
    }
    work.push(b.job(format!("{prefix}_relationDescription"), Some(VTy::Ptr)));

    // `function_updateRelations(data, threadData, evalforZeroCross)`.
    let mut pieces = Vec::new();
    if relations.len() > c_events::ENTRIES_MAX {
        for (k, piece) in relations.chunks(c_events::ENTRIES_MAX).enumerate() {
            let first = k * c_events::ENTRIES_MAX;
            let mut names = Vec::new();
            for (context, kind) in [(CContext::ZeroCrossings, "zc"), (CContext::Other, "other")] {
                let mut ctx = FnCtx::new_native_params(state.sim.clone(), by_name, literals, 2);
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
    let mut ctx = FnCtx::new_native_params(state.sim.clone(), by_name, literals, 3);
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
    for (exp, ..) in relation_entries.iter().filter(|e| !e.3) {
        if let Some(trigger) = SimCodeCodegenUtil::timeEventTrigger(exp).ok()? {
            triggers.push(trigger);
        }
    }
    let mut ctx = FnCtx::new_native(state.sim.clone(), by_name, literals);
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
/// system first; `None` for a dynamically torn system.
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
            if alternativeTearing.is_some() {
                note_decline(|| format!("nonlinear system {} with dynamic tearing", nlSystem.index));
                return None;
            }
            nonlinear_systems(&nlSystem.eqs, out)?;
            out.push(nlSystem);
        }
    }
    Some(())
}

/// `sysData->sparsePattern` of `initializeSparsePattern<name>`: `sysData` is
/// local `system`, of a struct with the pattern at `field`. The index vectors
/// and the colors are computed here and copied.
fn emit_sparse_pattern(
    b: &mut Body,
    system: u32,
    field: usize,
    jacobian: Option<&SimCode::JacobianMatrix>,
) -> Option<()> {
    let pattern = jacobian.filter(|jm| !jm.sparsity.is_empty());
    let Some(jm) = pattern else {
        let field = field as u32;
        let null = b.local(VTy::Ptr);
        b.op(I::LocalGet(system));
        b.op(I::LocalGet(null));
        b.op(Op::PtrStore(field));
        return Some(());
    };
    emit_sparse_pattern_alloc(b, system, field, jm)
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
        (offset_of!(abi::SPARSE_PATTERN, leadindex), lead),
        (offset_of!(abi::SPARSE_PATTERN, index), index),
        (offset_of!(abi::SPARSE_PATTERN, colorCols), colors),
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

/// `initializeNonlinearPattern<name>`: `sysData->nonlinearPattern`, with
/// `sysData` in local `system` and the pattern at `field`. The index vectors
/// are added up here, where the C code copies the counts first.
fn emit_nonlinear_pattern(b: &mut Body, system: u32, field: usize, jm: &SimCode::JacobianMatrix) {
    use abi::NONLINEAR_PATTERN as P;
    let lists = |pattern: &List<(i32, List<i32>)>| -> Vec<Vec<i32>> {
        lst(pattern).map(|(_, values)| lst(values).copied().collect()).collect()
    };
    let (by_eqn, by_var) = (lists(&jm.nonlinear), lists(&jm.nonlinearT));
    let (vars, eqns) = (by_var.len(), by_eqn.len());
    let nonlinear: usize = by_eqn.iter().map(Vec::len).sum();
    // Both index vectors start from the counts of the transposed pattern.
    let index = |len: usize| -> Vec<i32> {
        let mut out: Vec<i32> = core::iter::once(0)
            .chain(by_var.iter().map(|v| v.len() as i32))
            .chain(core::iter::repeat(0))
            .take(len + 1)
            .collect();
        for i in 2..out.len() {
            out[i] += out[i - 1];
        }
        out
    };
    let fit = |mut values: Vec<i32>| {
        values.resize(nonlinear, 0);
        values
    };
    let pattern = b.local(VTy::Ptr);
    b.op(Op::CSize(core::mem::size_of::<P>() as u32));
    b.call("malloc", &[VTy::Ptr], Some(VTy::Ptr));
    b.op(I::LocalSet(pattern));
    b.op(I::LocalGet(system));
    b.op(I::LocalGet(pattern));
    b.op(Op::PtrStore(field as u32));
    for (at, value) in [
        (offset_of!(P, numberOfVars), vars),
        (offset_of!(P, numberOfEqns), eqns),
        (offset_of!(P, numberOfNonlinear), nonlinear),
    ] {
        b.op(I::LocalGet(pattern));
        b.op(I::I32Const(value as i32));
        b.op(I::I32Store(mem_arg(at as u32, 2)));
    }
    for (at, values) in [
        (offset_of!(P, indexVar), index(vars)),
        (offset_of!(P, indexEqn), index(eqns)),
        (offset_of!(P, columns), fit(by_var.concat())),
        (offset_of!(P, rows), fit(by_eqn.concat())),
    ] {
        let target = b.local(VTy::Ptr);
        b.op(Op::CSize(4 * values.len() as u32));
        b.call("malloc", &[VTy::Ptr], Some(VTy::Ptr));
        b.op(I::LocalSet(target));
        b.op(I::LocalGet(pattern));
        b.op(I::LocalGet(target));
        b.op(Op::PtrStore(at as u32));
        if !values.is_empty() {
            b.op(I::LocalGet(target));
            b.op(Op::CInts(values.clone().into()));
            b.op(Op::CSize(4 * values.len() as u32));
            b.call("memcpy", &[VTy::Ptr; 3], Some(VTy::Ptr));
            b.op(I::Drop);
        }
    }
}

/// The functions of `simulationFile_nls` that are not the residual functions:
/// the static data of each system and `initialNonLinearSystem`. `None` when a
/// system or one of its inner equations is not native, or its data is not
/// lowered.
fn nonlinear_file(sim_code: &SimCode::SimCode, prefix: &str, state: &State, done: &HashSet<i32>) -> Option<Vec<Work>> {
    use crate::CodegenWasmJitFunctions::c_runtime::real_position;
    use abi::NONLINEAR_SYSTEM_DATA as S;
    use openmodelica_codegen_util::SimCodeCodegenUtil;
    let mut systems = Vec::new();
    nonlinear_systems(&sim_code.modelInfo.nonLinearSystems, &mut systems)?;
    let mut work = Vec::new();
    let size = core::mem::size_of::<S>() as u32;
    let null_fn = |b: &mut Body, base: u32, field: usize| {
        let null = b.local(VTy::Ptr);
        b.op(I::LocalGet(base));
        b.op(I::LocalGet(null));
        b.op(Op::PtrStore(field as u32));
    };
    // `initialNonLinearSystem(int nNonLinearSystems, NONLINEAR_SYSTEM_DATA*)`.
    let mut table = Body::new(&[VTy::I32, VTy::Ptr]);
    for nls in &systems {
        let index = nls.index;
        if !done.contains(&index) {
            note_decline(|| format!("nonlinear system {index} is not native"));
            return None;
        }
        if let Some(eq) = lst(&nls.eqs).find(|eq| !is_native(eq, done)) {
            note_decline(|| {
                format!(
                    "an equation of nonlinear system {index} is not native: {}",
                    eq_index_of(eq)
                )
            });
            return None;
        }
        let jacobian = nls.jacobianMatrix.as_ref();
        let resizable = jacobian.filter(|jm| matches!(&jm.sparsityMatrix, SimCode::Sparsity::SPARSITY { .. }));
        let crefs: Vec<&metamodelica::Ref<DAE::ComponentRef>> = lst(&nls.crefs).collect();

        let dynamic = crefs.iter().any(|cr| {
            sim_cref_key(cr)
                .ok()
                .and_then(|k| state.sim.array_groups.get(&k))
                .is_some_and(|g| g.dims.iter().any(|d| !d.is_const()))
        });
        if dynamic {
            let crefs: Vec<metamodelica::Ref<DAE::ComponentRef>> = crefs.iter().map(|c| (*c).clone()).collect();
            let pattern = state.sym_patterns.get(&format!("NLS{index}"));
            work.push(noted(super::native_sparsity::nls_static_job(
                state, index, &crefs, pattern,
            ))?);
            work.push(noted(super::native_sparsity::nls_size_job(state, index, &crefs))?);
        }
        // initializeStaticDataNLS<index>(data, threadData, sysData,
        // initSparsePattern, initNonlinearPattern)
        let mut b = Body::new(&[VTy::Ptr, VTy::Ptr, VTy::Ptr, VTy::I32, VTy::I32]);
        let (info, model) = (b.simulation_info(), b.local(VTy::Ptr));
        b.op(I::LocalGet(0));
        b.op(Op::PtrLoad(offset_of!(abi::DATA, modelData) as u32));
        b.op(I::LocalSet(model));
        // In a model with resizable arrays the positions are only known at runtime.
        let runtime_positions = !dynamic && state.sim.c_data.as_ref().is_some_and(|c| c.is_resizable());
        if runtime_positions {
            let attributes = format!("initializeStaticDataNLS{index}_attributes");
            let crefs: Vec<metamodelica::Ref<DAE::ComponentRef>> = crefs.iter().map(|c| (*c).clone()).collect();
            work.push(noted(super::native_sparsity::nls_attributes_job(
                state,
                attributes.clone(),
                &crefs,
            ))?);
            for local in 0..3 {
                b.op(I::LocalGet(local));
            }
            b.call(attributes, &[VTy::Ptr; 3], None);
        }
        for (k, cref) in crefs.iter().enumerate().filter(|_| !dynamic && !runtime_positions) {
            // `cref2simvar(crefRemovePrePrefix(cr))` of `generateStaticInitialData`.
            let stripped = openmodelica_frontend_base::ComponentReference::crefRemovePrePrefix((*cref).clone());
            let cref = &stripped;
            let Some((parameter, position)) = real_position(&state.sim, cref) else {
                // An Integer, else the defaults (a Boolean, `$START.x`).
                let integer = crate::CodegenWasmJitFunctions::c_runtime::integer_position(&state.sim, cref);
                b.op(I::LocalGet(2));
                b.op(Op::PtrLoad(offset_of!(S, positiveNominal) as u32));
                b.op(I::F64Const(1.0.into()));
                b.op(I::F64Store(mem_arg(8 * k as u32, 3)));
                for (field, attribute, bound) in [
                    (
                        offset_of!(S, min),
                        offset_of!(abi::STATIC_INTEGER_DATA, attribute.min.data),
                        f64::MIN,
                    ),
                    (
                        offset_of!(S, max),
                        offset_of!(abi::STATIC_INTEGER_DATA, attribute.max.data),
                        f64::MAX,
                    ),
                ] {
                    b.op(I::LocalGet(2));
                    b.op(Op::PtrLoad(field as u32));
                    match integer {
                        // `integer_get(<attributes>.min, 0)`.
                        Some((parameter, at)) => {
                            let table = match parameter {
                                true => offset_of!(abi::MODEL_DATA, integerParameterData),
                                false => offset_of!(abi::MODEL_DATA, integerVarsData),
                            };
                            b.op(I::LocalGet(model));
                            b.op(Op::PtrLoad(table as u32));
                            b.op(Op::PtrLoad(
                                at * core::mem::size_of::<abi::STATIC_INTEGER_DATA>() as u32 + attribute as u32,
                            ));
                            b.op(I::I32Load(mem_arg(0, 2)));
                            b.op(I::F64ConvertI32S);
                        }
                        None => b.op(I::F64Const(bound.into())),
                    }
                    b.op(I::F64Store(mem_arg(8 * k as u32, 3)));
                }
                continue;
            };
            let kind = if parameter {
                VAR_KIND_PARAMETER
            } else {
                VAR_KIND_VARIABLE
            };
            for (field, getter, typed) in [
                (offset_of!(S, positiveNominal), "getPositiveNominalFromScalarIdx", false),
                (offset_of!(S, nominalSign), "getNominalSignFromScalarIdx", false),
                (offset_of!(S, min), "getMinFromScalarIdx", true),
                (offset_of!(S, max), "getMaxFromScalarIdx", true),
            ] {
                b.op(I::LocalGet(2));
                b.op(Op::PtrLoad(field as u32));
                b.op(I::LocalGet(info));
                b.op(I::LocalGet(model));
                if typed {
                    b.op(I::I32Const(VAR_TYPE_REAL));
                }
                b.op(I::I32Const(kind));
                b.op(Op::CSize(position));
                match typed {
                    true => b.call(
                        getter,
                        &[VTy::Ptr, VTy::Ptr, VTy::I32, VTy::I32, VTy::Ptr],
                        Some(VTy::F64),
                    ),
                    false => b.call(getter, &[VTy::Ptr, VTy::Ptr, VTy::I32, VTy::Ptr], Some(VTy::F64)),
                }
                b.op(I::F64Store(mem_arg(8 * k as u32, 3)));
            }
        }
        b.op(I::LocalGet(3));
        b.op(I::If(we::BlockType::Empty));
        match (dynamic, resizable) {
            (true, _) => {}
            // `initializeResizableSparsityPattern<NLS>`.
            (false, Some(jm)) => {
                let n_cols = super::nls_jac::jac_seed_scalar_count(jm)?;
                emit_pattern_from_pairs(&mut b, 2, offset_of!(S, sparsePattern), jm, n_cols, crefs.len())?
            }
            (false, None) => emit_sparse_pattern(&mut b, 2, offset_of!(S, sparsePattern), jacobian.map(|jm| &**jm))?,
        }
        b.op(I::End);
        if let Some(jm) = jacobian.filter(|jm| !dynamic && !jm.nonlinear.is_empty()) {
            b.op(I::LocalGet(4));
            b.op(I::If(we::BlockType::Empty));
            emit_nonlinear_pattern(&mut b, 2, offset_of!(S, nonlinearPattern), jm);
            b.op(I::End);
        }
        if !dynamic {
            work.push(b.job(format!("initializeStaticDataNLS{index}"), None));
        }

        // freeStaticDataNLS<index>(data, threadData, sysData)
        let mut b = Body::new(&[VTy::Ptr; 3]);
        b.op(I::LocalGet(2));
        b.op(Op::PtrLoad(offset_of!(S, sparsePattern) as u32));
        b.call("freeSparsePattern", &[VTy::Ptr], None);
        null_fn(&mut b, 2, offset_of!(S, sparsePattern));
        work.push(b.job(format!("freeStaticDataNLS{index}"), None));

        // The entry of `initialNonLinearSystem`.
        let system = table.local(VTy::Ptr);
        table.op(I::LocalGet(1));
        table.op(Op::CSize(u32::try_from(nls.indexNonLinearSystem).ok()?));
        table.op(Op::PtrIndex(size));
        table.op(I::LocalSet(system));
        let format = SimCodeCodegenUtil::nonlinearSystemMatrixFormat(nls).ok()?;
        let format = match format.as_str() {
            "OMC_MATRIX_DENSE" => 0,
            "OMC_MATRIX_SPARSE" => 1,
            _ => return None,
        };
        let inner = lst(&nls.eqs).count() as i32;
        let columns = jacobian.filter(|jm| !jm.columns.is_empty());
        for (field, value) in [
            (offset_of!(S, equationIndex), index),
            (offset_of!(S, size), crefs.len() as i32),
            (offset_of!(S, matrixFormat), format),
            (offset_of!(S, homotopySupport), nls.homotopySupport as i32),
            (offset_of!(S, mixedSystem), nls.mixedSystem as i32),
            (offset_of!(S, jacobianIndex), columns.map_or(-1, |jm| jm.jacobianIndex)),
            (offset_of!(S, torn_plus_residual_size), inner),
        ] {
            table.op(I::LocalGet(system));
            table.op(I::I32Const(value));
            table.op(I::I32Store(mem_arg(field as u32, 2)));
        }
        let mut function = |table: &mut Body, field: usize, name: String, params: usize, result: Option<VTy>| {
            table.op(I::LocalGet(system));
            table.op(Op::CFnAddr(Arc::new(CFn {
                name: name.into(),
                params: vec![VTy::Ptr; params].into(),
                result,
                agg: None,
            })));
            table.op(Op::PtrStore(field as u32));
        };
        function(
            &mut table,
            offset_of!(S, residualFunc),
            format!("residualFunc{index}"),
            4,
            None,
        );
        function(
            &mut table,
            offset_of!(S, getIterationVars),
            format!("getIterationVarsNLS{index}"),
            2,
            None,
        );
        if dynamic {
            function(
                &mut table,
                offset_of!(S, updateSize),
                format!("updateSizeNLS{index}"),
                2,
                Some(VTy::I32),
            );
        }
        table.op(I::LocalGet(system));
        table.op(Op::CFnAddr(Arc::new(CFn {
            name: format!("initializeStaticDataNLS{index}").into(),
            params: vec![VTy::Ptr, VTy::Ptr, VTy::Ptr, VTy::I32, VTy::I32].into(),
            result: None,
            agg: None,
        })));
        table.op(Op::PtrStore(offset_of!(S, initializeStaticNLSData) as u32));
        function(
            &mut table,
            offset_of!(S, freeStaticNLSData),
            format!("freeStaticDataNLS{index}"),
            3,
            None,
        );
        match columns {
            Some(jm) => {
                let name = &jm.matrixName;
                function(
                    &mut table,
                    offset_of!(S, analyticalJacobianColumn),
                    format!("{prefix}_functionJac{name}_column"),
                    4,
                    Some(VTy::I32),
                );
                function(
                    &mut table,
                    offset_of!(S, initialAnalyticalJacobian),
                    format!("{prefix}_initialAnalyticJacobian{name}"),
                    3,
                    Some(VTy::I32),
                );
            }
            None => {
                null_fn(&mut table, system, offset_of!(S, analyticalJacobianColumn));
                null_fn(&mut table, system, offset_of!(S, initialAnalyticalJacobian));
            }
        }
        null_fn(&mut table, system, offset_of!(S, strictTearingFunctionCall));
        null_fn(&mut table, system, offset_of!(S, checkConstraints));
        // eqn_simcode_indices = malloc(n * sizeof(int)), a copy of the indices.
        let indices: Vec<i32> = lst(&nls.eqs).map(|eq| eq_index_of(eq)).collect();
        let copy = table.local(VTy::Ptr);
        table.op(Op::CSize(4 * indices.len() as u32));
        table.call("malloc", &[VTy::Ptr], Some(VTy::Ptr));
        table.op(I::LocalSet(copy));
        table.op(I::LocalGet(system));
        table.op(I::LocalGet(copy));
        table.op(Op::PtrStore(offset_of!(S, eqn_simcode_indices) as u32));
        if !indices.is_empty() {
            table.op(I::LocalGet(copy));
            table.op(Op::CInts(indices.clone().into()));
            table.op(Op::CSize(4 * indices.len() as u32));
            table.call("memcpy", &[VTy::Ptr; 3], Some(VTy::Ptr));
            table.op(I::Drop);
        }
    }
    // The C templates define the function only for a model with systems.
    if sim_code.modelInfo.varInfo.numNonLinearSystems > 0 {
        work.push(table.job(format!("{prefix}_initialNonLinearSystem"), None));
    }
    Some(work)
}

/// The functions of `simulationFile_lsy` that are not the residual or the
/// matrix functions: the static data of each system and `initialLinearSystem`.
/// `None` when a system or one of its inner equations is not native.
fn linear_file(
    sim_code: &SimCode::SimCode,
    prefix: &str,
    state: &State,
    done: &HashSet<i32>,
    by_name: &HashMap<String, FnInfo>,
    literals: &mut Literals,
) -> Option<Vec<Work>> {
    use SimCode::SimEqSystem as E;
    use abi::LINEAR_SYSTEM_DATA as S;
    use openmodelica_codegen_util::SimCodeCodegenUtil;
    let mut work = Vec::new();
    let size = core::mem::size_of::<S>() as u32;
    // `initialLinearSystem(int nLinearSystems, LINEAR_SYSTEM_DATA*)`.
    let mut table = Body::new(&[VTy::I32, VTy::Ptr]);
    for eq in lst(&sim_code.modelInfo.linearSystems) {
        let system = match &**eq {
            E::SES_MIXED { cont, .. } => &**cont,
            other => other,
        };
        let E::SES_LINEAR {
            lSystem: ls,
            alternativeTearing,
            ..
        } = system
        else {
            continue;
        };
        let index = ls.index;
        if ls.partOfJac && alternativeTearing.is_none() {
            work.extend(jacobian_linear_residual(
                sim_code, prefix, state, by_name, literals, ls,
            )?);
        } else if alternativeTearing.is_some()
            || !done.contains(&index)
            || !lst(&ls.residual).all(|eq| is_native(eq, done))
        {
            note_decline(|| match alternativeTearing.is_some() {
                true => format!("linear system {index} with dynamic tearing"),
                false => format!("linear system {index} is not native"),
            });
            return None;
        }

        // initializeStaticLSData<index>(data, threadData, linearSystemData,
        // initSparsePattern): the runs of `simVarIndexRuns`, one variable at a time.
        let mut b = Body::new(&[VTy::Ptr, VTy::Ptr, VTy::Ptr, VTy::I32]);
        let (info, model) = (b.simulation_info(), b.local(VTy::Ptr));
        b.op(I::LocalGet(0));
        b.op(Op::PtrLoad(offset_of!(abi::DATA, modelData) as u32));
        b.op(I::LocalSet(model));
        for (position, first, length, kind, _) in lst(&SimCodeCodegenUtil::simVarIndexRuns(&ls.vars).ok()?) {
            for k in 0..*length {
                let at = 8 * u32::try_from(position + k).ok()?;
                let fields = [
                    (
                        offset_of!(S, positiveNominal),
                        "getPositiveNominalFromScalarIdx",
                        false,
                        1.0,
                    ),
                    (offset_of!(S, min), "getMinFromScalarIdx", true, -f64::MAX),
                    (offset_of!(S, max), "getMaxFromScalarIdx", true, f64::MAX),
                ];
                for (field, getter, typed, default) in fields {
                    b.op(I::LocalGet(2));
                    b.op(Op::PtrLoad(field as u32));
                    if *kind == 0 {
                        b.op(I::F64Const(default.into()));
                    } else {
                        b.op(I::LocalGet(info));
                        b.op(I::LocalGet(model));
                        if typed {
                            b.op(I::I32Const(VAR_TYPE_REAL));
                        }
                        b.op(I::I32Const(if *kind == 2 {
                            VAR_KIND_PARAMETER
                        } else {
                            VAR_KIND_VARIABLE
                        }));
                        b.op(Op::CSize(u32::try_from(first + k).ok()?));
                        match typed {
                            true => b.call(
                                getter,
                                &[VTy::Ptr, VTy::Ptr, VTy::I32, VTy::I32, VTy::Ptr],
                                Some(VTy::F64),
                            ),
                            false => b.call(getter, &[VTy::Ptr, VTy::Ptr, VTy::I32, VTy::Ptr], Some(VTy::F64)),
                        }
                    }
                    b.op(I::F64Store(mem_arg(at, 3)));
                }
            }
        }
        work.push(b.job(format!("initializeStaticLSData{index}"), None));

        // The entry of `initialLinearSystem`.
        let entry = table.local(VTy::Ptr);
        table.op(I::LocalGet(1));
        table.op(Op::CSize(u32::try_from(ls.indexLinearSystem).ok()?));
        table.op(Op::PtrIndex(size));
        table.op(I::LocalSet(entry));
        let format = match SimCodeCodegenUtil::linearSystemMatrixFormat(ls).ok()?.as_str() {
            "OMC_MATRIX_DENSE" => 0,
            "OMC_MATRIX_SPARSE" => 1,
            _ => return None,
        };
        let jacobian = ls.jacobianMatrix.as_ref();
        let mut ints = vec![
            (offset_of!(S, equationIndex), index),
            (offset_of!(S, size), lst(&ls.vars).count() as i32),
            (offset_of!(S, nnz), lst(&ls.simJac).count() as i32),
            (offset_of!(S, matrixFormat), format),
            (offset_of!(S, method), jacobian.is_some() as i32),
        ];
        if let Some(jm) = jacobian {
            ints.push((offset_of!(S, jacobianIndex), jm.jacobianIndex));
        }
        for (field, value) in ints {
            table.op(I::LocalGet(entry));
            table.op(I::I32Const(value));
            table.op(I::I32Store(mem_arg(field as u32, 2)));
        }
        let function = |table: &mut Body, field: usize, name: Option<String>, params: Vec<VTy>, result: Option<VTy>| {
            table.op(I::LocalGet(entry));
            match name {
                Some(name) => table.op(Op::CFnAddr(Arc::new(CFn {
                    name: name.into(),
                    params: params.into(),
                    result,
                    agg: None,
                }))),
                None => {
                    let null = table.local(VTy::Ptr);
                    table.op(I::LocalGet(null));
                }
            }
            table.op(Op::PtrStore(field as u32));
        };
        let ptrs = |n: usize| vec![VTy::Ptr; n];
        function(
            &mut table,
            offset_of!(S, strictTearingFunctionCall),
            None,
            ptrs(2),
            None,
        );
        match jacobian {
            None => {
                function(
                    &mut table,
                    offset_of!(S, setA),
                    Some(format!("setLinearMatrixA{index}")),
                    ptrs(3),
                    None,
                );
                function(
                    &mut table,
                    offset_of!(S, setb),
                    Some(format!("setLinearVectorb{index}")),
                    ptrs(3),
                    None,
                );
            }
            Some(jm) => {
                let name = &jm.matrixName;
                function(
                    &mut table,
                    offset_of!(S, residualFunc),
                    Some(format!("residualFunc{index}")),
                    ptrs(4),
                    None,
                );
                function(
                    &mut table,
                    offset_of!(S, analyticalJacobianColumn),
                    Some(format!("{prefix}_functionJac{name}_column")),
                    ptrs(4),
                    Some(VTy::I32),
                );
                function(
                    &mut table,
                    offset_of!(S, initialAnalyticalJacobian),
                    Some(format!("{prefix}_initialAnalyticJacobian{name}")),
                    ptrs(3),
                    Some(VTy::I32),
                );
                function(&mut table, offset_of!(S, setA), None, ptrs(3), None);
                function(&mut table, offset_of!(S, setb), None, ptrs(3), None);
            }
        }
        function(
            &mut table,
            offset_of!(S, initializeStaticLSData),
            Some(format!("initializeStaticLSData{index}")),
            vec![VTy::Ptr, VTy::Ptr, VTy::Ptr, VTy::I32],
            None,
        );
    }
    // The C templates define the function only for a model with systems.
    if sim_code.modelInfo.varInfo.numLinearSystems > 0 {
        work.push(table.job(format!("{prefix}_initialLinearSystem"), None));
    }
    Some(work)
}

/// The context of the equations of a Jacobian: its variables in
/// `jacobian->seedVars`, `tmpVars` and `resultVars`, as `jacCrefs` of the C
/// templates finds them.
fn jacobian_slots(
    sim: &SimCtx,
    jm: &SimCode::JacobianMatrix,
    parent: Option<&SimCode::JacobianMatrix>,
    state: &State,
) -> Option<SimCtx> {
    use crate::CodegenWasmJitFunctions::c_data::{
        CRegion, JAC_REGION, JAC_RESULT_OFF, JAC_SEED_OFF, JAC_TMP_OFF, PARENT_JAC_RESULT_OFF, PARENT_JAC_SEED_OFF,
        PARENT_JAC_TMP_OFF, resizable_start,
    };
    let resizable = sim.c_data.as_ref().is_some_and(|c| c.is_resizable());
    use crate::CodegenWasmJitFunctions::{ArrayGroup, Neg, SimSlot, WTy};
    use openmodelica_backend_types::BackendDAE::VarKind;
    use openmodelica_codegen_util::SimCodeCodegenUtil;
    use openmodelica_sim_meta::Sz;
    let mut slots = HashMap::default();
    let mut groups = (*sim.array_groups).clone();
    // `cref2simvar` finds a variable of the parent at `parentJacobian`.
    if parent.is_some() && resizable {
        note_decline(|| "a Jacobian in a Jacobian with resizable arrays".to_string());
        return None;
    }
    for (jm, of_parent) in parent.into_iter().map(|p| (p, true)).chain([(jm, false)]) {
        let table = jm.crefsHT.as_ref()?;
        // The matrix `ADJ` has its variables in other arrays.
        if jm.isAdjoint || jm.matrixName.as_str() == "ADJ" {
            return None;
        }
        // Without scalarization the results are only in the table.
        let listed = match scalarized() {
            true => Vec::new(),
            false => super::nls_jac::jac_listed_vars(jm),
        };
        let vars = lst(&jm.seedVars)
            .chain(lst(&jm.columns).flat_map(|c| lst(&c.columnVars)))
            .chain(listed.iter());
        for var in vars {
            let Ok(found) = SimCodeCodegenUtil::simVarFromHT(var.name.clone(), table) else {
                note_decline(|| "a Jacobian variable missing from its table".to_string());
                return None;
            };
            let (region, c_region) = match (&found.varKind, of_parent) {
                (VarKind::JAC_VAR, false) => (JAC_RESULT_OFF, CRegion::JacResult),
                (VarKind::JAC_TMP_VAR, false) => (JAC_TMP_OFF, CRegion::JacTmp),
                (VarKind::SEED_VAR, false) => (JAC_SEED_OFF, CRegion::JacSeed),
                (VarKind::JAC_VAR, true) => (PARENT_JAC_RESULT_OFF, CRegion::ParentJacResult),
                (VarKind::JAC_TMP_VAR, true) => (PARENT_JAC_TMP_OFF, CRegion::ParentJacTmp),
                (VarKind::SEED_VAR, true) => (PARENT_JAC_SEED_OFF, CRegion::ParentJacSeed),
                _ => continue,
            };
            let region = if resizable { resizable_start(c_region) } else { region };
            let key = sim_cref_key(&var.name).ok()?;
            // A position or size only known at runtime.
            if let Some((index, dims)) = state.jac_dyn.get(&key) {
                let off =
                    crate::CodegenWasmJitFunctions::sizes::sim_offset(&(Sz::lit(region as i64) + index.clone() * 8))
                        .ok()?;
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
                        key_pieces,
                    },
                );
                continue;
            }
            let index = SimCodeCodegenUtil::jacobianIndexExp(&found, table.clone()).ok()?;
            let DAE::Exp::ICONST { integer } = &*index else {
                note_decline(|| format!("the position of Jacobian variable {key} at runtime"));
                return None;
            };
            let at = 8 * u32::try_from(*integer).ok()?;
            // Without scalarization an array is one variable at the position of
            // its first element.
            let dims = match scalarized() {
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
            if at + 8 * n.max(1) > JAC_REGION {
                return None;
            }
            let slot = |k: u32| SimSlot {
                off: SimOff::from(region + at + 8 * k),
                wty: WTy::F64,
                negate: Neg::None,
                heap: false,
                pre: 0,
            };
            if dims.is_empty() {
                slots.insert(key, slot(0));
                continue;
            }
            for (k, idx) in super::var_map::row_major_indices(&dims).into_iter().enumerate() {
                let element = super::var_map::cref_with_indices(&var.name, &idx);
                slots.insert(sim_cref_key(&element).ok()?, slot(k as u32));
            }
            let mut key_pieces = vec![key.clone()];
            key_pieces.resize(dims.len() + 1, String::new());
            groups.insert(
                key,
                ArrayGroup {
                    base_off: SimOff::from(region + at),
                    wty: WTy::F64,
                    heap: false,
                    dims: dims.iter().map(|&d| Sz::lit(d as i64)).collect(),
                    total: Sz::lit(n as i64),
                    key_pieces,
                },
            );
        }
    }
    Some(SimCtx {
        c_context: CContext::Jacobian,
        vars: sim.vars.with_overlay(Arc::new(slots)),
        array_groups: Arc::new(groups),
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
    by_name: &HashMap<String, FnInfo>,
    literals: &mut Literals,
    ls: &SimCode::LinearSystem,
) -> Option<Vec<Work>> {
    use super::native::{lower_one, system_parts};
    use crate::CodegenWasmJitFunctions::c_systems;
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
    let sim = jacobian_slots(&state.sim, jm, None, state)?;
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
            let mut ctx = FnCtx::new_native_params(sim.clone(), by_name, literals, 4);
            noted(match matrix {
                true => c_systems::emit_ls_matrix(&mut ctx, index, 3, &entries),
                false => c_systems::emit_ls_vector(&mut ctx, index, 3, &beqs),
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
    for eq in lst(&ls.residual) {
        if let SimCode::SimEqSystem::SES_SIMPLE_ASSIGN { index, .. } = &**eq {
            let mut ctx = FnCtx::new_native_params(sim.clone(), by_name, literals, 4);
            noted(lower_one(&mut ctx, eq, *index))?;
            work.push(job(ctx, format!("{prefix}_eqFunction_{index}"), 4));
        }
    }
    let (eqs, residuals) = noted(system_parts(
        &ls.residual,
        state.sim.c_data.as_ref().is_some_and(|c| c.is_resizable()),
    ))?;
    if eqs.len() != work.len() {
        note_decline(|| format!("linear system {index} of a Jacobian calls an equation that is not lowered"));
        return None;
    }
    let vars: Vec<metamodelica::Ref<DAE::ComponentRef>> = lst(&ls.vars).map(|v| v.name.clone()).collect();
    let body = format!("{prefix}_residualFunc{index}_body");
    let mut ctx = FnCtx::new_native_params(sim, by_name, literals, 5);
    let calls: Vec<String> = eqs
        .iter()
        .map(|eq| format!("{prefix}_eqFunction_{}", eq_index_of(eq)))
        .collect();
    noted(c_systems::emit_residual(
        &mut ctx,
        index,
        false,
        &vars,
        |ctx| c_systems::emit_equation_calls(ctx, &calls),
        &residuals,
    ))?;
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
    by_name: &HashMap<String, FnInfo>,
    literals: &mut Literals,
    eqs: &[&metamodelica::Ref<SimCode::SimEqSystem>],
    list: &str,
) -> Option<Vec<Work>> {
    use super::native::{emit_error_return, lower_one};
    use crate::CodegenWasmJitFunctions::c_systems;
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
            noted(c_systems::emit_ls_equation(ctx, lSystem.index, system, &vars))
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
    let mut fused = FnCtx::new_native_params(sim.clone(), by_name, literals, 4);
    for eq in eqs {
        let from = fused.instr_len();
        lower(&mut fused, eq)?;
        if fused.calls_c_since(from) {
            emit_error_return(&mut fused);
        }
    }
    work.push(job(fused, list.to_string()));
    for eq in eqs {
        let index = eq_index_of(eq);
        let mut ctx = FnCtx::new_native_params(sim.clone(), by_name, literals, 4);
        lower(&mut ctx, eq)?;
        work.push(job(ctx, format!("{prefix}_eqFunction_{index}")));
    }
    Some(work)
}

/// The functions of `simulationFile_jac`: the equations, the column, DAG and
/// initialization functions of each matrix. `None` for a matrix with a
/// resizable pattern, generic calls, more than one column, or an equation that
/// is not lowered.
fn jacobian_file(
    sim_code: &SimCode::SimCode,
    prefix: &str,
    state: &State,
    by_name: &HashMap<String, FnInfo>,
    literals: &mut Literals,
) -> Option<Vec<Work>> {
    use abi::JACOBIAN as J;
    use openmodelica_codegen_util::SimCodeCodegenUtil;
    let mut work = Vec::new();
    let file_prefix = &sim_code.fileNamePrefix;
    for jm in lst(&sim_code.jacobianMatrices) {
        let name = &jm.matrixName;
        let columns: Vec<&metamodelica::Ref<SimCode::JacobianColumn>> = lst(&jm.columns).collect();
        if columns.len() > 1 {
            note_decline(|| format!("jacobian {name}: several columns"));
            return None;
        }
        let resizable = matches!(&jm.sparsityMatrix, SimCode::Sparsity::SPARSITY { .. });
        if resizable && jm.isAdjoint {
            note_decline(|| format!("jacobian {name}: adjoint with a resizable pattern"));
            return None;
        }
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
        let column_list = format!("{prefix}_nativeJac{name}_column");
        let constant_list = format!("{prefix}_nativeJac{name}_constant");
        if has_equations {
            let sim = SimCtx {
                generic_calls: super::jacobians::jac_generic_calls(&state.sim.generic_calls, jm),
                ..jacobian_slots(&state.sim, jm, parent_jacobian(sim_code, jm), state)?
            };
            work.extend(jacobian_equations(
                prefix,
                &sim,
                by_name,
                literals,
                &column_eqs,
                &column_list,
            )?);
            work.extend(jacobian_equations(
                prefix,
                &sim,
                by_name,
                literals,
                &constant_eqs,
                &constant_list,
            )?);
            let functions = column_eqs
                .iter()
                .map(|eq| format!("{prefix}_eqFunction_{}", eq_index_of(eq)))
                .collect();
            work.push(Work::Table(format!("{column_list}_table"), functions, 4));
        }
        let mut b = Body::new(&[VTy::Ptr; 4]);
        if has_equations {
            emit_selection(&mut b, 2, offset_of!(J, evalSelectionCol), column_list, 4);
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
                .flat_map(|eq| (eq_index_of(eq) as usize).to_ne_bytes())
                .collect();
            b.op(I::LocalGet(2));
            b.op(I::LocalGet(0));
            b.op(Op::PtrLoad(offset_of!(abi::DATA, modelData) as u32));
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
        if let Some(pat) = state.sym_patterns.get(name.as_str()) {
            let function = |present: bool, what: &str| present.then(|| format!("{prefix}_functionJac{name}_{what}"));
            work.push(noted(super::native_sparsity::init_job(
                state,
                by_name,
                literals,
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
            let Some(by_col) = super::sparsity::resizable_rows_by_col(jm, n_cols, rows.max(0) as usize) else {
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
                by_name,
                literals,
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
            let null = b.local(VTy::Ptr);
            emit_init_jacobian(
                &mut b,
                (n_cols as i32, rows, tmp_vars, null),
                prefix,
                name,
                (has_equations, !constant_eqs.is_empty()),
                false,
            );
            emit_pattern_from_pairs(
                &mut b,
                2,
                offset_of!(J, sparsePattern),
                jm,
                n_cols,
                rows.max(0) as usize,
            )?;
            b.op(I::I32Const(0));
            work.push(b.job(resizable_init.clone(), Some(VTy::I32)));
        } else {
            b.op(I::I32Const(1));
            work.push(b.job(resizable_init.clone(), Some(VTy::I32)));
        }

        // `initialAnalyticJacobians`: an adjoint matrix has the transposed
        // pattern and the colors of the rows.
        let (pattern, colors, max_color) = match jm.isAdjoint {
            true => (&jm.sparsityT, &jm.coloredRows, lst(&jm.coloredRows).count() as i32),
            false => (&jm.sparsity, &jm.coloredCols, jm.maxColorCols),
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
                offset_of!(J, sparsePattern),
                offset_of!(J, sparsePatternT),
                offset_of!(J, dag),
                offset_of!(J, evalSelectionCol),
                offset_of!(J, evalColumn),
                offset_of!(J, constColEqns),
                offset_of!(J, dagT),
                offset_of!(J, evalSelectionRow),
                offset_of!(J, evalRow),
                offset_of!(J, constRowEqns),
                offset_of!(J, recoverMask),
                offset_of!(J, csrToCscMap),
            ] {
                b.op(I::LocalGet(2));
                b.op(I::LocalGet(null));
                b.op(Op::PtrStore(field as u32));
            }
            b.op(I::I32Const(1));
        } else {
            let column = columns.first()?;
            let lead = lst(pattern).count() as u32;
            let nnz: u32 = lst(pattern).map(|(_, rows)| lst(rows).count() as u32).sum();
            let tmp_vars: i32 = SimCodeCodegenUtil::numScalarElems(&column.columnVars)
                .ok()?
                .to_string()
                .parse()
                .ok()?;
            let (file, null, sp) = (b.local(VTy::Ptr), b.local(VTy::Ptr), b.local(VTy::Ptr));
            b.op(I::LocalGet(0));
            b.op(I::LocalGet(1));
            b.op(Op::CStr(format!("{file_prefix}_Jac{name}.bin").as_str().into()));
            b.call("openSparsePatternFile", &[VTy::Ptr; 3], Some(VTy::Ptr));
            b.op(I::LocalSet(file));
            emit_init_jacobian(
                &mut b,
                (lst(&jm.seedVars).count() as i32, rows, tmp_vars, null),
                prefix,
                name,
                (has_equations, !constant_eqs.is_empty()),
                jm.isAdjoint,
            );
            b.op(I::I32Const(lead as i32));
            b.op(I::I32Const(nnz as i32));
            b.op(I::I32Const(max_color));
            b.call("allocSparsePattern", &[VTy::I32; 3], Some(VTy::Ptr));
            b.op(I::LocalSet(sp));
            b.op(I::LocalGet(2));
            b.op(I::LocalGet(sp));
            b.op(Op::PtrStore(offset_of!(J, sparsePattern) as u32));
            for (rows_list, field, count) in [
                (0, offset_of!(abi::SPARSE_PATTERN, leadindex), lead + 1),
                (1, offset_of!(abi::SPARSE_PATTERN, index), nnz),
            ] {
                // omc_sparse_pattern_check(threadData, rows, count,
                //   omc_fread(target, sizeof(unsigned int), count, pFile, FALSE))
                b.op(I::LocalGet(1));
                b.op(I::I32Const(rows_list));
                b.op(Op::CSize(count));
                b.op(I::LocalGet(sp));
                b.op(Op::PtrLoad(field as u32));
                b.op(Op::CSize(4));
                b.op(Op::CSize(count));
                b.op(I::LocalGet(file));
                b.op(I::I32Const(0));
                b.call(
                    "omc_fread",
                    &[VTy::Ptr, VTy::Ptr, VTy::Ptr, VTy::Ptr, VTy::I32],
                    Some(VTy::Ptr),
                );
                b.call(
                    "omc_sparse_pattern_check",
                    &[VTy::Ptr, VTy::I32, VTy::Ptr, VTy::Ptr],
                    None,
                );
            }
            for (k, indices) in lst(colors).enumerate() {
                b.op(I::LocalGet(1));
                b.op(I::LocalGet(file));
                b.op(I::LocalGet(sp));
                b.op(Op::PtrLoad(offset_of!(abi::SPARSE_PATTERN, colorCols) as u32));
                b.op(I::I32Const(k as i32 + 1));
                b.op(I::I32Const(lst(indices).count() as i32));
                b.op(I::I32Const(lead as i32));
                b.call(
                    "readSparsePatternColor",
                    &[VTy::Ptr, VTy::Ptr, VTy::Ptr, VTy::I32, VTy::I32, VTy::I32],
                    None,
                );
            }
            b.op(I::LocalGet(file));
            b.call("omc_fclose", &[VTy::Ptr], Some(VTy::I32));
            b.op(I::Drop);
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
    n_cols: usize,
    n_rows: usize,
) -> Option<()> {
    let by_col = super::sparsity::resizable_rows_by_col(jm, n_cols, n_rows)?;
    let (pair_cols, pair_rows): (Vec<u32>, Vec<u32>) = by_col
        .iter()
        .enumerate()
        .flat_map(|(c, rs)| rs.iter().map(move |&r| (c as u32, r as u32)))
        .unzip();
    let pairs = b.local(VTy::Ptr);
    b.op(Op::CScratch(core::mem::size_of::<abi::SPARSE_PAIRS>() as u32));
    b.op(I::LocalSet(pairs));
    for word in 0..(core::mem::size_of::<abi::SPARSE_PAIRS>() / 8) as u32 {
        b.op(I::LocalGet(pairs));
        b.op(Op::CSize(0));
        b.op(Op::PtrStore(8 * word));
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
    let sp = b.local(VTy::Ptr);
    b.op(I::LocalGet(pairs));
    b.op(I::I32Const(n_cols as i32));
    b.call("sparsePatternFromPairs", &[VTy::Ptr, VTy::I32], Some(VTy::Ptr));
    b.op(I::LocalSet(sp));
    b.op(I::LocalGet(owner));
    b.op(I::LocalGet(sp));
    b.op(Op::PtrStore(field as u32));
    b.op(I::LocalGet(sp));
    b.op(I::I32Const(n_rows as i32));
    b.op(I::I32Const(n_cols as i32));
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
            b.op(Op::CLong(value));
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
/// known variables or an equation that is not native.
fn main_file(
    sim_code: &SimCode::SimCode,
    prefix: &str,
    guid: &str,
    state: &State,
    done: &HashSet<i32>,
    by_name: &HashMap<String, FnInfo>,
    literals: &mut Literals,
) -> Option<Vec<Work>> {
    use abi::{MODEL_DATA as M, OpenModelicaGeneratedFunctionCallbacks as C};
    use openmodelica_codegen_util::SimCodeCodegenUtil;
    use openmodelica_util::{Config, Flags};
    let mi = &sim_code.modelInfo;
    let info = &mi.varInfo;
    let flag = |f: &openmodelica_util::Flags::DebugFlag| Flags::isSet(f.clone()).unwrap_or(true);
    let why = if flag(&Flags::HPCOM) || Flags::getConfigBool(Flags::PARMODAUTO.clone()).ok()? {
        Some("parallel simulation")
    } else if svs(&mi.vars.inputVars).any(|v| {
        !matches!(
            v.aliasvar,
            openmodelica_simcode_types::SimCodeVar::AliasVariable::NOALIAS
        )
    }) {
        Some("inputs that are aliases")
    } else if info.numSetcVars != 0
        || info.numSetbVars != 0
        || info.numDataReconVars != 0
        || info.numRelatedBoundaryConditions != 0
    {
        Some("data reconciliation")
    } else if !sim_code.localKnownVars.is_empty() {
        Some("local known variables")
    } else if sim_code.modelStructure.is_some() {
        Some("FMI model structure")
    } else if let Some(eq) = lst(&sim_code.allEquations).find(|eq| !is_native(eq, done)) {
        glue_declined(
            prefix,
            ".c",
            &format!(
                "an equation that is not native ({})",
                super::equations::eq_kind_name(eq)
            ),
        );
        return None;
    } else {
        None
    };
    if let Some(why) = why {
        glue_declined(prefix, ".c", why);
        return None;
    }
    let mut work = Vec::new();
    let model = |name: &str| format!("{prefix}_{name}");
    // `functionInput`: the elements of an array input one after the other.
    let dyn_inputs = state.sim.c_data.as_ref().is_some_and(|c| c.is_resizable())
        && SimCodeCodegenUtil::hasSymbolicDims(&mi.vars.inputVars).unwrap_or(false);
    let mut inputs = Vec::new();
    for v in svs(&mi.vars.inputVars).filter(|_| !dyn_inputs) {
        let dims = match scalarized() {
            true => Vec::new(),
            false => super::var_map::array_dims_of(&v.numArrayElement).ok()?,
        };
        if dims.is_empty() {
            inputs.push(crate::CodegenWasmJitFunctions::c_runtime::Input {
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
            inputs.push(crate::CodegenWasmJitFunctions::c_runtime::Input {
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
        glue_declined(prefix, ".c", "inputs of a size that is not known");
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
        let mut ctx = FnCtx::new_native(state.sim.clone(), by_name, literals);
        crate::CodegenWasmJitFunctions::c_runtime::emit_inputs(&mut ctx, &inputs, what).ok()?;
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
    for name in [
        "data_function",
        "dataReconciliationInputNames",
        "dataReconciliationUnmeasuredVariables",
        "setc_function",
        "setb_function",
        "functionLocalKnownVars",
    ] {
        let mut b = Body::model();
        b.op(I::I32Const(0));
        work.push(b.job(model(name), Some(VTy::I32)));
    }

    // `functionOutput`.
    let outputs: Vec<metamodelica::Ref<DAE::ComponentRef>> = lst(&mi.vars.outputVars)
        .filter(|v| matches!(&*v.type_, DAE::Type::T_REAL { .. }))
        .map(|v| v.name.clone())
        .collect();
    let mut ctx = FnCtx::new_native(state.sim.clone(), by_name, literals);
    crate::CodegenWasmJitFunctions::c_systems::emit_outputs(&mut ctx, &outputs).ok()?;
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
    let list = model("native_functionDAE");
    for spec in list_specs(prefix, list.clone(), &calls(&sim_code.allEquations), false, false) {
        work.push(spec_work(state, by_name, literals, prefix, spec));
    }
    let mut b = Body::model();
    b.timer("rt_tick", SIM_TIMER_DAE, None);
    let sim_info = b.simulation_info();
    for (field, value) in [(NEED_TO_ITERATE, 0), (DISCRETE_CALL, 1)] {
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
    b.op(I::I32Store(mem_arg(DISCRETE_CALL, 2)));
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
    b.count(sim_info, offset_of!(abi::SIMULATION_INFO, callStatistics.functionODE));
    b.op(I::LocalGet(0));
    b.op(I::LocalGet(1));
    b.call(model("functionLocalKnownVars"), &[VTy::Ptr; 2], Some(VTy::I32));
    b.op(I::Drop);
    for (n, eqs) in systems.iter().enumerate() {
        let name = format!("{prefix}_nativeODE_{n}");
        let fuse = eqs.iter().all(|index| done.contains(index));
        for spec in list_specs(prefix, name.clone(), eqs, fuse, true) {
            work.push(spec_work(state, by_name, literals, prefix, spec));
        }
        emit_system(&mut b, sim_info, name);
    }
    b.timer("rt_accumulate", SIM_TIMER_FUNCTION_ODE, Some(VTy::F64));
    b.op(I::I32Const(0));
    work.push(b.job(model("functionODE"), Some(VTy::I32)));

    let map: Vec<u8> = systems
        .iter()
        .flatten()
        .flat_map(|index| (*index as usize).to_ne_bytes())
        .collect();
    let mut b = Body::model();
    b.op(I::LocalGet(0));
    b.op(Op::PtrLoad(offset_of!(abi::DATA, modelData) as u32));
    b.op(Op::CSize((map.len() / 8) as u32));
    b.op(Op::CConst(if map.is_empty() { vec![0u8; 8] } else { map }.into()));
    b.call("buildEvalDAG_ODE", &[VTy::Ptr; 3], None);
    work.push(b.job(model("ODE_DAG"), None));

    // `setupDataStruc`: the callbacks first. Their table starts as zero, so
    // only the entries that are not NULL or 0 are stored.
    let callbacks = model("native_callback");
    work.push(Work::Zeroed(callbacks.clone(), core::mem::size_of::<C>()));
    let mut b = Body::model();
    let table = b.local(VTy::Ptr);
    b.op(Op::CNamed(callbacks.as_str().into()));
    b.op(I::LocalSet(table));
    let ptrs = |n: usize| vec![VTy::Ptr; n];
    let int = Some(VTy::I32);
    let mut entries: Vec<(usize, String, Vec<VTy>, Option<VTy>)> = vec![
        (
            offset_of!(C, performSimulation),
            "omc_performSimulation".into(),
            ptrs(3),
            int,
        ),
        (
            offset_of!(C, updateContinuousSystem),
            "omc_updateContinuousSystem".into(),
            ptrs(2),
            None,
        ),
        (
            offset_of!(C, callExternalObjectDestructors),
            model("callExternalObjectDestructors"),
            ptrs(2),
            None,
        ),
        (
            offset_of!(C, initializeStateSets),
            model("initializeStateSets"),
            vec![VTy::I32, VTy::Ptr, VTy::Ptr],
            None,
        ),
        (
            offset_of!(C, initializeDAEmodeData),
            model("initializeDAEmodeData"),
            ptrs(2),
            int,
        ),
        (offset_of!(C, getDAG_ODE), model("ODE_DAG"), ptrs(2), None),
        (
            offset_of!(C, updateTunableParameters),
            model("updateTunableParameters"),
            ptrs(3),
            int,
        ),
        (
            offset_of!(C, function_ZeroCrossings),
            model("function_ZeroCrossings"),
            ptrs(3),
            int,
        ),
        (
            offset_of!(C, function_updateRelations),
            model("function_updateRelations"),
            vec![VTy::Ptr, VTy::Ptr, VTy::I32],
            int,
        ),
        (
            offset_of!(C, zeroCrossingDescription),
            model("zeroCrossingDescription"),
            vec![VTy::I32, VTy::Ptr],
            Some(VTy::Ptr),
        ),
        (
            offset_of!(C, relationDescription),
            model("relationDescription"),
            vec![VTy::I32],
            Some(VTy::Ptr),
        ),
        (
            offset_of!(C, function_initSample),
            model("function_initSample"),
            ptrs(2),
            None,
        ),
        (offset_of!(C, getDAG_JacA), model("JacA_DAG"), ptrs(3), None),
        (
            offset_of!(C, linear_model_frame),
            model("linear_model_frame"),
            ptrs(0),
            Some(VTy::Ptr),
        ),
        (
            offset_of!(C, linear_model_datarecovery_frame),
            model("linear_model_datarecovery_frame"),
            ptrs(0),
            Some(VTy::Ptr),
        ),
        (offset_of!(C, mayer), model("mayer"), ptrs(3), int),
        (offset_of!(C, lagrange), model("lagrange"), ptrs(4), int),
        (
            offset_of!(C, getInputVarIndicesInOptimization),
            model("getInputVarIndicesInOptimization"),
            ptrs(3),
            int,
        ),
        (
            offset_of!(C, pickUpBoundsForInputsInOptimization),
            model("pickUpBoundsForInputsInOptimization"),
            ptrs(8),
            int,
        ),
        (offset_of!(C, setInputData), model("setInputData"), ptrs(1), int),
        (offset_of!(C, getTimeGrid), model("getTimeGrid"), ptrs(3), int),
        (
            offset_of!(C, function_initSynchronous),
            model("function_initSynchronous"),
            ptrs(2),
            None,
        ),
        (
            offset_of!(C, function_updateSynchronous),
            model("function_updateSynchronous"),
            ptrs(3),
            None,
        ),
        (
            offset_of!(C, function_equationsSynchronous),
            model("function_equationsSynchronous"),
            ptrs(4),
            int,
        ),
        (offset_of!(C, inputNames), model("inputNames"), ptrs(2), int),
        (
            offset_of!(C, dataReconciliationInputNames),
            model("dataReconciliationInputNames"),
            ptrs(2),
            int,
        ),
        (
            offset_of!(C, dataReconciliationUnmeasuredVariables),
            model("dataReconciliationUnmeasuredVariables"),
            ptrs(2),
            int,
        ),
        (
            offset_of!(C, function_nextTimeEvent),
            model("function_nextTimeEvent"),
            ptrs(2),
            Some(VTy::F64),
        ),
    ];
    for (field, name) in [
        (offset_of!(C, functionODE), "functionODE"),
        (offset_of!(C, functionAlgebraics), "functionAlgebraics"),
        (offset_of!(C, functionDAE), "functionDAE"),
        (offset_of!(C, functionLocalKnownVars), "functionLocalKnownVars"),
        (offset_of!(C, input_function), "input_function"),
        (offset_of!(C, input_function_init), "input_function_init"),
        (
            offset_of!(C, input_function_updateStartValues),
            "input_function_updateStartValues",
        ),
        (offset_of!(C, data_function), "data_function"),
        (offset_of!(C, output_function), "output_function"),
        (offset_of!(C, setc_function), "setc_function"),
        (offset_of!(C, setb_function), "setb_function"),
        (offset_of!(C, function_storeDelayed), "function_storeDelayed"),
        (
            offset_of!(C, function_storeSpatialDistribution),
            "function_storeSpatialDistribution",
        ),
        (
            offset_of!(C, function_initSpatialDistribution),
            "function_initSpatialDistribution",
        ),
        (
            offset_of!(C, updateBoundVariableAttributes),
            "updateBoundVariableAttributes",
        ),
        (offset_of!(C, functionInitialEquations), "functionInitialEquations"),
        (
            offset_of!(C, functionRemovedInitialEquations),
            "functionRemovedInitialEquations",
        ),
        (offset_of!(C, updateBoundParameters), "updateBoundParameters"),
        (offset_of!(C, checkForAsserts), "checkForAsserts"),
        (
            offset_of!(C, function_ZeroCrossingsEquations),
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
            offset_of!(C, updateStructuralParameters),
            model("updateStructuralParameters"),
            ptrs(2),
            None,
        ));
    }
    if info.numNonLinearSystems != 0 {
        let field = offset_of!(C, initialNonLinearSystem);
        entries.push((field, model("initialNonLinearSystem"), vec![VTy::I32, VTy::Ptr], None));
    }
    if info.numLinearSystems != 0 {
        let field = offset_of!(C, initialLinearSystem);
        entries.push((field, model("initialLinearSystem"), vec![VTy::I32, VTy::Ptr], None));
    }
    if info.numMixedSystems != 0 {
        return None;
    }
    if !sim_code.initialEquations_lambda0.is_empty() {
        let field = offset_of!(C, functionInitialEquations_lambda0);
        entries.push((field, model("functionInitialEquations_lambda0"), ptrs(2), int));
    }
    for (name, initial, column) in [
        (
            "A",
            offset_of!(C, initialAnalyticJacobianA),
            offset_of!(C, functionJacA_column),
        ),
        (
            "ADJ",
            offset_of!(C, initialAnalyticJacobianADJ),
            offset_of!(C, functionJacADJ_column),
        ),
        (
            "B",
            offset_of!(C, initialAnalyticJacobianB),
            offset_of!(C, functionJacB_column),
        ),
        (
            "C",
            offset_of!(C, initialAnalyticJacobianC),
            offset_of!(C, functionJacC_column),
        ),
        (
            "D",
            offset_of!(C, initialAnalyticJacobianD),
            offset_of!(C, functionJacD_column),
        ),
        (
            "F",
            offset_of!(C, initialAnalyticJacobianF),
            offset_of!(C, functionJacF_column),
        ),
        (
            "H",
            offset_of!(C, initialAnalyticJacobianH),
            offset_of!(C, functionJacH_column),
        ),
    ] {
        entries.push((initial, model(&format!("initialAnalyticJacobian{name}")), ptrs(3), int));
        entries.push((column, model(&format!("functionJac{name}_column")), ptrs(4), int));
    }
    for (field, name, params, result) in entries {
        b.op(I::LocalGet(table));
        b.op(function_address(name, params, result));
        b.op(Op::PtrStore(field as u32));
    }
    // The index of each Jacobian is its position in the list of the model.
    let jacobian = |name: &str| lst(&sim_code.jacobianMatrices).position(|jm| jm.matrixName.as_str() == name);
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
        (offset_of!(C, homotopyMethod), homotopy),
        (offset_of!(C, INDEX_JAC_A), jacobian("A")? as i32),
        (offset_of!(C, INDEX_JAC_ADJ), jacobian("ADJ")? as i32),
        (offset_of!(C, INDEX_JAC_B), jacobian("B")? as i32),
        (offset_of!(C, INDEX_JAC_C), jacobian("C")? as i32),
        (offset_of!(C, INDEX_JAC_D), jacobian("D")? as i32),
        (offset_of!(C, INDEX_JAC_F), jacobian("F")? as i32),
        (offset_of!(C, INDEX_JAC_H), jacobian("H")? as i32),
        (offset_of!(C, INDEX_JAC_FMIDER), -1),
        (offset_of!(C, INDEX_JAC_FMIDERINIT), -1),
    ] {
        b.op(I::LocalGet(table));
        b.op(I::I32Const(value));
        b.op(I::I32Store(mem_arg(field as u32, 2)));
    }
    // threadData->localRoots[LOCAL_ROOT_SIMULATION_DATA] = data;
    // data->callback = &callbacks;
    let word = core::mem::size_of::<usize>();
    b.op(I::LocalGet(1));
    b.op(I::LocalGet(0));
    b.op(Op::PtrStore(
        (offset_of!(abi::threadData_t, localRoots) + word * abi::LOCAL_ROOT_SIMULATION_DATA) as u32,
    ));
    b.op(I::LocalGet(0));
    b.op(I::LocalGet(table));
    b.op(Op::PtrStore(offset_of!(abi::DATA, callback) as u32));

    // OpenModelica_updateUriMapping with a boxed array of the names and the
    // directories of the classes: `rc`, `ctor`, then the Strings.
    let string_literal = |text: &str| {
        let mut bytes = Vec::with_capacity(2 * word + text.len() + 1);
        bytes.extend_from_slice(&usize::MAX.to_ne_bytes());
        bytes.extend_from_slice(&text.len().to_ne_bytes());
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
    let resources = model("native_resources");
    work.push(Work::Zeroed(resources.clone(), word * (2 + 2 * classes.len())));
    let boxed = b.local(VTy::Ptr);
    b.op(Op::CNamed(resources.as_str().into()));
    b.op(I::LocalSet(boxed));
    // Two words that are -1 (immortal) and the constructor of the array.
    let header: Vec<u8> = [usize::MAX, (2 * classes.len()) << 8 | OMC_ARRAY_TAG]
        .iter()
        .flat_map(|w| w.to_ne_bytes())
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
    b.op(Op::PtrLoad(offset_of!(abi::DATA, modelData) as u32));
    b.op(I::LocalSet(model_data));
    let file_prefix = sim_code.fileNamePrefix.as_str();
    let name = openmodelica_frontend_dump::AbsynUtil::pathString(mi.name.clone(), ".".into(), false, false).ok()?;
    for (field, text) in [
        (offset_of!(M, modelName), Some(name.to_string())),
        (offset_of!(M, modelFilePrefix), Some(file_prefix.to_string())),
        (offset_of!(M, modelFileName), Some(mi.fileName.to_string())),
        (offset_of!(M, resultFileName), None),
        (offset_of!(M, modelDir), Some(mi.directory.to_string())),
        (offset_of!(M, modelGUID), Some(format!("{{{guid}}}"))),
        (offset_of!(M, initXMLData), None),
        (offset_of!(M, modelDataXml.infoXMLData), None),
        (offset_of!(M, resourcesDir), None),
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
    b.op(I::LocalGet(model_data));
    // `GC_strdup`: the fifth function of `omc_alloc_interface_rc` (gc/omc_gc.h).
    b.op(Op::CStr(format!("{file_prefix}_info.json").as_str().into()));
    b.op(Op::CSymbol("omc_alloc_interface_rc"));
    b.op(Op::PtrLoad(4 * word as u32));
    b.op(Op::CCallPtr(Arc::new(CFn::runtime(
        "malloc_strdup",
        &[VTy::Ptr],
        Some(VTy::Ptr),
    ))));
    b.op(Op::PtrStore(offset_of!(M, modelDataXml.fileName) as u32));
    let ranges: Vec<u8> = lst(&SimCodeCodegenUtil::discreteChangeRanges(&mi.vars).ok()?)
        .flat_map(|v| (*v as core::ffi::c_long).to_ne_bytes())
        .collect();
    b.op(I::LocalGet(model_data));
    b.op(Op::CConst(if ranges.is_empty() { vec![0u8; 8] } else { ranges }.into()));
    b.op(Op::PtrStore(offset_of!(M, discreteChangeRanges) as u32));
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
            (offset_of!(M, $($path)+), field_size(|m: &M| &m.$($path)+))
        };
    }
    let testsuite = openmodelica_util::Testsuite::isRunning().ok()? as i32;
    let functions = lst(&mi.functions).count() as i32;
    for ((field, size), value) in [
        (field!(runTestsuite), testsuite),
        (field!(nStatesArray), info.numStateVars),
        (field!(nDiscreteRealArray), info.numDiscreteReal),
        (
            field!(nVariablesRealArray),
            SimCodeCodegenUtil::nVariablesReal(info.clone()),
        ),
        (field!(nVariablesIntegerArray), info.numIntAlgVars),
        (field!(nVariablesBooleanArray), info.numBoolAlgVars),
        (field!(nVariablesStringArray), info.numStringAlgVars),
        (field!(nParametersRealArray), info.numParams),
        (field!(nParametersIntegerArray), info.numIntParams),
        (field!(nParametersBooleanArray), info.numBoolParams),
        (field!(nParametersStringArray), info.numStringParamVars),
        (field!(nParametersReal), info.numParams),
        (field!(nParametersInteger), info.numIntParams),
        (field!(nParametersBoolean), info.numBoolParams),
        (field!(nParametersString), info.numStringParamVars),
        (field!(nAliasRealArray), info.numAlgAliasVars),
        (field!(nAliasIntegerArray), info.numIntAliasVars),
        (field!(nAliasBooleanArray), info.numBoolAliasVars),
        (field!(nAliasStringArray), info.numStringAliasVars),
        (field!(nInputVars), info.numInVars),
        (field!(nOutputVars), info.numOutVars),
        (field!(nZeroCrossings), info.numZeroCrossings),
        (field!(nSamples), info.numTimeEvents),
        (field!(nRelations), info.numRelations),
        (field!(nMathEvents), info.numMathEventFunctions),
        (field!(nExtObjs), info.numExternalObjects),
        (field!(modelDataXml.modelInfoXmlLength), 0),
        (field!(modelDataXml.nFunctions), functions),
        (field!(modelDataXml.nProfileBlocks), 0),
        (field!(modelDataXml.nEquations), info.numEquations),
        (field!(nMixedSystems), info.numMixedSystems),
        (field!(nLinearSystems), info.numLinearSystems),
        (field!(nNonLinearSystems), info.numNonLinearSystems),
        (field!(nStateSets), info.numStateSets),
        (field!(nJacobians), info.numJacobians),
        (field!(nOptimizeConstraints), info.numOptimizeConstraints),
        (field!(nOptimizeFinalConstraints), info.numOptimizeFinalConstraints),
        (field!(nDelayExpressions), sim_code.delayedExps.maxDelayedIndex),
        (field!(nBaseClocks), mi.nClocks),
        (field!(nSpatialDistributions), mi.nSpatialDistributions),
        (field!(nSensitivityVars), lst(&mi.vars.sensitivityVars).count() as i32),
        (field!(nSensitivityParamVars), info.numSensitivityParameters),
        (field!(nSetcVars), info.numSetcVars),
        (field!(ndataReconVars), info.numDataReconVars),
        (field!(nSetbVars), info.numSetbVars),
        (field!(nRelatedBoundaryConditions), info.numRelatedBoundaryConditions),
        (field!(linearizationDumpLanguage), language),
    ] {
        store_integer(&mut b, model_data, field, size, value);
    }
    work.push(b.job(model("setupDataStruc"), None));

    // int main(int argc, char **argv)
    let mut b = Body::new(&[VTy::I32, VTy::Ptr]);
    let level = openmodelica_util::Flags::getConfigString(openmodelica_util::Flags::PROFILING_LEVEL.clone()).ok()?;
    let p = crate::CodegenWasmJitFunctions::c_runtime::profiling();
    let measure = match (level.as_str() == "blocks+html", p.blocks, p.all) {
        (true, ..) => 5,
        (_, true, _) => 1,
        (_, _, true) => 2,
        _ => 0,
    };
    b.op(I::LocalGet(0));
    b.op(I::LocalGet(1));
    b.op(function_address(model("setupDataStruc"), ptrs(2), None));
    b.op(I::I32Const(sim_code.daeModeData.is_some() as i32));
    b.op(I::I32Const(measure));
    b.call(
        "omc_model_main",
        &[VTy::I32, VTy::Ptr, VTy::Ptr, VTy::I32, VTy::I32],
        int,
    );
    work.push(b.job("main".to_string(), int));
    Some(work)
}

/// `assertTableEntry`: for an assert `x >= low`, `x <= high` or both of a Real
/// variable `x`, its position in `realVars` and the bounds.
fn assert_bounds(eq: &SimCode::SimEqSystem, sim: &SimCtx) -> Option<(u32, f64, f64)> {
    use crate::CodegenWasmJitFunctions::c_runtime::real_position;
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
