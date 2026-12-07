//! Native code for whole files of a C model. When every function of a file
//! `<prefix><suffix>` of the C templates is native, the templates do not write
//! the file and the makefile does not compile it.

use core::mem::offset_of;

use super::native::{Job, State, Work, list_specs, spec_work};
use super::*;
use crate::CodegenWasmJitFunctions::c_data::{ERROR_STATE, abi};
use crate::CodegenWasmJitFunctions::{CFn, Op, VTy, mem_arg};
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

    /// `if (measure_time_flag) function(timer);`.
    fn timer(&mut self, function: &'static str, timer: i32, result: Option<VTy>) {
        self.op(Op::CSymbol("measure_time_flag"));
        self.op(I::I32Load(mem_arg(0, 2)));
        self.op(I::If(we::BlockType::Empty));
        self.op(I::I32Const(timer));
        self.call(function, &[VTy::I32], result);
        if result.is_some() {
            self.op(I::Drop);
        }
        self.op(I::End);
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
    state: &State,
    done: &HashSet<i32>,
    by_name: &HashMap<String, FnInfo>,
    literals: &mut Literals,
) -> (Vec<Work>, Vec<&'static str>) {
    let mut work = Vec::new();
    let mut files = Vec::new();
    let eq_fn = |index: i32| format!("{prefix}_eqFunction_{index}");

    // `functionAssertsforCheck`. The table of bounds in C only saves the call
    // of an equation function that would find its condition true.
    let asserts: Vec<i32> = lst(&sim_code.algorithmAndEquationAsserts)
        .map(|eq| eq_index_of(eq))
        .collect();
    if asserts.iter().all(|index| done.contains(index)) {
        let mut b = Body::model();
        for index in &asserts {
            b.call_model(eq_fn(*index));
            b.error_raised();
            b.op(I::If(we::BlockType::Empty));
            b.op(I::I32Const(0));
            b.op(I::Return);
            b.op(I::End);
        }
        b.op(I::I32Const(0));
        work.push(b.job(format!("{prefix}_checkForAsserts"), Some(VTy::I32)));
        files.push("_10asr.c");
    }

    // `functionStoreDelayed` of a model without `delay`.
    if sim_code.delayedExps.delayedExps.is_empty() && sim_code.delayedExps.delayedLoops.is_empty() {
        let mut b = Body::model();
        b.op(I::I32Const(0));
        work.push(b.job(format!("{prefix}_function_storeDelayed"), Some(VTy::I32)));
        files.push("_07dly.c");
    }

    // `functionCallExternalObjectDestructors` of a model without external objects.
    if sim_code.extObjInfo.vars.is_empty() {
        let ext_objs = offset_of!(abi::SIMULATION_INFO, extObjs) as u32;
        let mut b = Body::model();
        let info = b.simulation_info();
        let null = b.local(VTy::Ptr);
        b.op(I::LocalGet(info));
        b.op(Op::PtrLoad(ext_objs));
        b.op(I::I32Eqz);
        b.op(I::I32Eqz);
        b.op(I::If(we::BlockType::Empty));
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

    // `functionInitialStateSets` of a model without state sets.
    if sim_code.stateSets.is_empty() {
        let b = Body::new(&[VTy::I32, VTy::Ptr, VTy::Ptr]);
        work.push(b.job(format!("{prefix}_initializeStateSets"), None));
        files.push("_04set.c");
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
    (work, files)
}

/// `equations_call` with a selection: the equations of
/// `simulationInfo->evalSelection` through `<list>_table`, or all of them with
/// the function `list`.
fn emit_system(b: &mut Body, info: u32, list: String) {
    let word = core::mem::size_of::<usize>() as u32;
    let (selection, left, next) = (b.local(VTy::Ptr), b.local(VTy::Ptr), b.local(VTy::Ptr));
    b.op(I::LocalGet(info));
    b.op(Op::PtrLoad(offset_of!(abi::SIMULATION_INFO, evalSelection) as u32));
    b.op(I::LocalTee(selection));
    b.op(I::I32Eqz);
    b.op(I::If(we::BlockType::Empty));
    b.call_model(list.clone());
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
    b.op(I::LocalGet(0));
    b.op(I::LocalGet(1));
    b.op(Op::CNamed(format!("{list}_table").as_str().into()));
    b.op(I::LocalGet(next));
    b.op(Op::PtrLoad(0));
    b.op(Op::PtrIndex(word));
    b.op(Op::PtrLoad(0));
    b.op(Op::CCallPtr(Arc::new(CFn::runtime(
        "eqFunction",
        &[VTy::Ptr, VTy::Ptr],
        None,
    ))));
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
