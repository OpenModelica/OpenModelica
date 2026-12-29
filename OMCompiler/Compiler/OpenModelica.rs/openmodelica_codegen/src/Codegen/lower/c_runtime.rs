//! What the lowering emits for a C model where a wasm model calls its own
//! runtime: the calls and macros of the C simulation runtime.

use super::c_data::{
    CRegion, discrete_call, initial, need_to_iterate, need_to_rethrow, no_throw_asserts, no_throw_div_zero,
    solve_continuous,
};
use super::*;
use crate::Codegen::lower::c_layout::{c_offset, c_size};

const ZC_PARAMS: &[VTy] = &[VTy::F64, VTy::F64, VTy::F64, VTy::F64, VTy::I32];

fn div_sim_slow() -> Op {
    const PARAMS: &[VTy] = &[
        VTy::Ptr,
        VTy::F64,
        VTy::F64,
        VTy::Ptr,
        VTy::Ptr,
        VTy::I32,
        VTy::F64,
        VTy::I32,
    ];
    Op::CCall(Arc::new(CFn::runtime("__OMC_DIV_SIM_SLOW", PARAMS, Some(VTy::F64))))
}

/// `DIVISION_SIM` (util/division.h), with `a` and `b` on the stack.
pub(super) fn emit_div_sim(ctx: &mut FnCtx, e2: &DAE::Exp) -> Result<WTy> {
    use we::Instruction as I;
    let (ta, tb, res) = (
        ctx.alloc_temp(WTy::F64),
        ctx.alloc_temp(WTy::F64),
        ctx.alloc_temp(WTy::F64),
    );
    ctx.emit(I::LocalSet(tb));
    ctx.emit(I::LocalSet(ta));
    ctx.emit(I::LocalGet(ta));
    ctx.emit(I::LocalGet(tb));
    ctx.emit(I::F64Div);
    // `res - res != 0` is `!isfinite(res)`.
    ctx.emit(I::LocalTee(res));
    ctx.emit(I::LocalGet(res));
    ctx.emit(I::F64Sub);
    ctx.emit(I::F64Const(0.0f64.into()));
    ctx.emit(I::F64Ne);
    emit_unlikely_if(ctx, we::BlockType::Result(we::ValType::F64));
    ctx.emit_thread_data();
    ctx.emit(I::LocalGet(ta));
    ctx.emit(I::LocalGet(tb));
    ctx.emit(Op::CStr(dumped_exp(e2)?.as_str().into()));
    ctx.emit(Op::CInts([1, ctx.eq].into()));
    ctx.emit_c_base(CRegion::Info)?;
    ctx.emit(I::I32Load(mem_arg(no_throw_div_zero(), 2)));
    emit_sim_time(ctx)?;
    emit_initial_flag(ctx)?;
    ctx.emit(div_sim_slow());
    ctx.emit(I::Else);
    ctx.emit(I::LocalGet(res));
    ctx.emit(I::End);
    Ok(WTy::F64)
}

fn info_field(ctx: &mut FnCtx, field: u32) -> Result<()> {
    ctx.emit_c_base(CRegion::Info)?;
    ctx.emit(we::Instruction::I32Load(mem_arg(field, 2)));
    Ok(())
}

/// `discreteCall == 0 || solveContinuous`: a relation keeps its value.
fn emit_held(ctx: &mut FnCtx) -> Result<()> {
    use we::Instruction as I;
    info_field(ctx, discrete_call())?;
    ctx.emit(I::I32Eqz);
    info_field(ctx, solve_continuous())?;
    ctx.emit(I::I32Const(0));
    ctx.emit(I::I32Ne);
    ctx.emit(I::I32Or);
    Ok(())
}

/// The address of the entry of a relation in `region`. The relation of a loop
/// has the index in the local `dyn_index`.
fn emit_relation_addr(ctx: &mut FnCtx, region: CRegion, index: i32, dyn_index: Option<u32>) -> Result<we::MemArg> {
    ctx.emit_c_base(region)?;
    Ok(match dyn_index {
        Some(local) => {
            ctx.emit(we::Instruction::LocalGet(local));
            ctx.emit(Op::PtrIndex(4));
            mem_arg(0, 2)
        }
        None => mem_arg(index as u32 * 4, 2),
    })
}

/// `relation` and `relationhysteresis` (simulation/solver/model_help.h) for the
/// relation `index` of an equation.
pub(super) fn emit_relation(
    ctx: &mut FnCtx,
    e1: &metamodelica::Ref<DAE::Exp>,
    op: &DAE::Operator,
    e2: &metamodelica::Ref<DAE::Exp>,
    index: i32,
    dyn_index: Option<u32>,
    time_event: bool,
) -> Result<WTy> {
    use DAE::Operator as O;
    use we::Instruction as I;
    let (cmp, zc) = match op {
        O::LESS { .. } => (I::F64Lt, "LessZC"),
        O::LESSEQ { .. } => (I::F64Le, "LessEqZC"),
        O::GREATER { .. } => (I::F64Gt, "GreaterZC"),
        O::GREATEREQ { .. } => (I::F64Ge, "GreaterEqZC"),
        _ => return compile_relation_fresh(ctx, e1, op, e2),
    };
    let zc = Arc::new(CFn::runtime(zc, ZC_PARAMS, Some(VTy::I32)));
    let real = relation_is_real(op)? && !time_event;
    let addr = |ctx: &mut FnCtx, region: CRegion| emit_relation_addr(ctx, region, index, dyn_index);
    let (a, b, res) = (
        ctx.alloc_temp(WTy::F64),
        ctx.alloc_temp(WTy::F64),
        ctx.alloc_temp(WTy::I32),
    );
    for (e, t) in [(e1, a), (e2, b)] {
        let w = compile_exp(ctx, e)?;
        coerce(ctx, w, WTy::F64);
        ctx.emit(I::LocalSet(t));
    }
    let fresh = |ctx: &mut FnCtx| {
        ctx.emit(I::LocalGet(a));
        ctx.emit(I::LocalGet(b));
        ctx.emit(cmp.clone());
        ctx.emit(I::LocalSet(res));
    };
    let store = |ctx: &mut FnCtx| -> Result<()> {
        let at = addr(ctx, CRegion::Relations)?;
        ctx.emit(I::LocalGet(res));
        ctx.emit(I::I32Store(at));
        Ok(())
    };
    let load = |ctx: &mut FnCtx, region: CRegion, to: u32| -> Result<()> {
        let at = addr(ctx, region)?;
        ctx.emit(I::I32Load(at));
        ctx.emit(I::LocalSet(to));
        Ok(())
    };
    if !real {
        info_field(ctx, initial())?;
        emit_held(ctx)?;
        ctx.emit(I::I32Eqz);
        ctx.emit(I::I32Or);
        ctx.emit(I::If(we::BlockType::Empty));
        fresh(ctx);
        store(ctx)?;
        ctx.emit(I::Else);
        load(ctx, CRegion::RelationsPre, res)?;
        ctx.emit(I::End);
        ctx.emit(I::LocalGet(res));
        return Ok(WTy::I32);
    }
    info_field(ctx, initial())?;
    ctx.emit(I::If(we::BlockType::Empty));
    fresh(ctx);
    store(ctx)?;
    ctx.emit(I::Else);
    emit_held(ctx)?;
    ctx.emit(I::If(we::BlockType::Empty));
    load(ctx, CRegion::RelationsPre, res)?;
    ctx.emit(I::Else);
    let (direction, settled) = (ctx.alloc_temp(WTy::I32), ctx.alloc_temp(WTy::I32));
    let (n1, n2) = (ctx.alloc_temp(WTy::F64), ctx.alloc_temp(WTy::F64));
    load(ctx, CRegion::StoredRelations, direction)?;
    load(ctx, CRegion::RelationsSettled, settled)?;
    for (e, t) in [(e1, n1), (e2, n2)] {
        let w = compile_exp(ctx, &relation_nominal(e))?;
        coerce(ctx, w, WTy::F64);
        ctx.emit(I::LocalSet(t));
    }
    let banded = |ctx: &mut FnCtx| {
        for t in [a, b, n1, n2] {
            ctx.emit(I::LocalGet(t));
        }
    };
    ctx.emit(I::LocalGet(settled));
    ctx.emit(I::I32Const(RELATION_SWITCHED_EXACTLY));
    ctx.emit(I::I32Eq);
    ctx.emit(I::If(we::BlockType::Empty));
    banded(ctx);
    let at = addr(ctx, CRegion::Relations)?;
    ctx.emit(I::I32Load(at));
    ctx.emit(Op::CCall(zc.clone()));
    ctx.emit(I::LocalSet(res));
    ctx.emit(I::Else);
    ctx.emit(I::LocalGet(settled));
    ctx.emit(I::LocalGet(direction));
    ctx.emit(I::I32Eq);
    ctx.emit(I::LocalGet(a));
    ctx.emit(I::LocalGet(b));
    ctx.emit(I::F64Eq);
    ctx.emit(I::I32And);
    ctx.emit(I::If(we::BlockType::Empty));
    fresh(ctx);
    ctx.emit(I::LocalGet(res));
    ctx.emit(I::LocalGet(direction));
    ctx.emit(I::I32Ne);
    ctx.emit(I::If(we::BlockType::Empty));
    let at = addr(ctx, CRegion::RelationsSettled)?;
    ctx.emit(I::I32Const(RELATION_SWITCHED_EXACTLY));
    ctx.emit(I::I32Store(at));
    ctx.emit(I::End);
    ctx.emit(I::Else);
    banded(ctx);
    ctx.emit(I::LocalGet(direction));
    ctx.emit(Op::CCall(zc.clone()));
    ctx.emit(I::LocalSet(res));
    ctx.emit(I::End);
    ctx.emit(I::End);
    store(ctx)?;
    ctx.emit(I::End);
    ctx.emit(I::End);
    ctx.emit(I::LocalGet(res));
    Ok(WTy::I32)
}

/// A generated Modelica function that native code can call: its inputs and
/// outputs are scalars and records of scalars.
pub(crate) struct CFunction {
    pub(super) name: String,
    pub(super) call: Arc<CFn>,
    pub(super) params: Vec<SigTy>,
    pub(super) results: Vec<SigTy>,
    /// A record constructor, whose result is the record of the call.
    pub(super) constructor: bool,
    /// The position in `modelInfo.functions`, `<f>_index` of the templates.
    pub(crate) index: i32,
}

/// `--profiling`: `Config.profileFunctions`, `profileSome` and `profileAll`.
#[derive(Clone, Copy, Default)]
pub(crate) struct Profiling {
    pub(crate) functions: bool,
    pub(crate) blocks: bool,
    pub(crate) all: bool,
}

pub(crate) fn profiling() -> Profiling {
    // The timers of an FMU's minimal runtime are empty inline functions.
    if crate::Codegen::lower::c_layout::is_fmi() {
        return Profiling::default();
    }
    let level = openmodelica_util::Flags::getConfigString(openmodelica_util::Flags::PROFILING_LEVEL.clone())
        .map(|l| l.to_string())
        .unwrap_or_default();
    Profiling {
        functions: level != "none",
        blocks: level.starts_with("blocks"),
        all: level == "all",
    }
}

/// util/rtclock.h.
const SIM_TIMER_FIRST_FUNCTION: i32 = 16;

/// `SIM_PROF_TICK_FN(ix)` or `SIM_PROF_ACC_FN(ix)`.
pub(crate) fn emit_profile_function(ctx: &mut FnCtx, tick: bool, ix: i32) {
    ctx.emit(we::Instruction::I32Const(ix + SIM_TIMER_FIRST_FUNCTION));
    emit_rt_timer(ctx, tick);
}

fn emit_rt_timer(ctx: &mut FnCtx, tick: bool) {
    match tick {
        true => ctx.emit(runtime_call("rt_tick", &[VTy::I32], None)),
        false => {
            ctx.emit(runtime_call("rt_accumulate", &[VTy::I32], Some(VTy::F64)));
            ctx.emit(we::Instruction::Drop);
        }
    }
}

/// `SIM_PROF_TICK_EQ`, `SIM_PROF_ACC_EQ` or, with `ncall`,
/// `SIM_PROF_ADD_NCALL_EQ` of the profile clock that `index` pushes.
pub(crate) fn emit_profile_equation(
    ctx: &mut FnCtx,
    tick: bool,
    ncall: Option<i32>,
    index: impl FnOnce(&mut FnCtx) -> Result<()>,
) -> Result<()> {
    use super::c_data::abi::{DATA, MODEL_DATA};
    use we::Instruction as I;
    index(ctx)?;
    ctx.emit(I::I32Const(SIM_TIMER_FIRST_FUNCTION));
    ctx.emit(I::I32Add);
    ctx.emit(I::LocalGet(0));
    ctx.emit(Op::PtrLoad(c_offset!(DATA, modelData) as u32));
    ctx.emit(I::I32Load(mem_arg(
        c_offset!(MODEL_DATA, modelDataXml.nFunctions) as u32,
        2,
    )));
    ctx.emit(I::I32Add);
    match ncall {
        Some(n) => {
            ctx.emit(I::I32Const(n));
            ctx.emit(runtime_call("rt_add_ncall", &[VTy::I32, VTy::I32], None));
        }
        None => emit_rt_timer(ctx, tick),
    }
    Ok(())
}

/// `modelInfoGetEquation(&data->modelData->modelDataXml, eq).profileBlockIndex`.
pub(crate) fn emit_profile_block(ctx: &mut FnCtx, eq: i32) -> Result<()> {
    use super::c_data::abi::{DATA, EQUATION_INFO as E, MODEL_DATA};
    use we::Instruction as I;
    let info = ctx.alloc_temp(VTy::Ptr);
    ctx.emit(Op::CScratch(c_size::<E>() as u32));
    ctx.emit(I::LocalTee(info));
    ctx.emit(I::LocalGet(0));
    ctx.emit(Op::PtrLoad(c_offset!(DATA, modelData) as u32));
    ctx.emit(I::I32Const(c_offset!(MODEL_DATA, modelDataXml) as i32));
    ctx.emit(I::I32Add);
    ctx.emit(Op::CSize(u32::try_from(eq).map_err(|_| "Codegen: equation index")?));
    let ints = [
        c_offset!(E, id),
        c_offset!(E, section),
        c_offset!(E, profileBlockIndex),
        c_offset!(E, parent),
        c_offset!(E, numVar),
    ];
    let mut fields: Vec<(u32, VTy)> = ints.iter().map(|o| (*o as u32, VTy::I32)).collect();
    fields.push((c_offset!(E, vars) as u32, VTy::Ptr));
    fields.sort_by_key(|(o, _)| *o);
    ctx.emit(Op::CCall(Arc::new(CFn {
        name: "modelInfoGetEquation".into(),
        params: vec![VTy::Ptr; 3].into(),
        result: None,
        agg: Some(Arc::new(CAggSig {
            params: vec![None, None, None],
            result: Some(Arc::new(CAgg {
                size: c_size::<E>() as u32,
                fields,
            })),
            ..CAggSig::default()
        })),
    })));
    ctx.emit(I::LocalGet(info));
    ctx.emit(I::I32Load(mem_arg(c_offset!(E, profileBlockIndex) as u32, 2)));
    Ok(())
}

/// `underscorePath` of the C templates.
pub(crate) fn underscore_path(path: &Absyn::Path, out: &mut String) {
    let ident = |name: &ArcStr, out: &mut String| {
        let dots = match name.starts_with('\'') {
            true => name.to_string(),
            false => name.replace('.', "_"),
        };
        out.push_str(&openmodelica_util::System::unquoteIdentifier(
            dots.replace('_', "__").into(),
        ));
    };
    match path {
        Absyn::Path::QUALIFIED { name, path } => {
            ident(name, out);
            out.push('_');
            underscore_path(path, out);
        }
        Absyn::Path::IDENT { name } => ident(name, out),
        Absyn::Path::FULLYQUALIFIED { path } => underscore_path(path, out),
    }
}

/// The C struct of a record of scalars.
pub(crate) fn c_struct(fields: &FlatFields) -> CAgg {
    let (mut off, mut align) = (0, 1);
    let mut out = Vec::with_capacity(fields.len());
    for (_, t) in fields.iter() {
        let (size, a) = match t.vty() {
            VTy::F64 => (8, 8),
            VTy::Ptr => (c_layout::ptr_size(), c_layout::ptr_size()),
            VTy::I32 => (4, 4),
        };
        off = u32::next_multiple_of(off, a);
        out.push((off, t.vty()));
        off += size;
        align = align.max(a);
    }
    CAgg {
        size: off.next_multiple_of(align),
        fields: out,
    }
}

fn c_struct_of(t: &SigTy) -> Option<Arc<CAgg>> {
    if c_arrays::value_array(t).is_some()
        || c_arrays::record_array(t).is_some()
        || c_arrays::struct_record_array(t).is_some()
    {
        return Some(c_arrays::base_array());
    }
    if let Some(f) = flat_fields(t) {
        return Some(Arc::new(c_struct(f)));
    }
    c_records::struct_record(t).map(|l| {
        Arc::new(CAgg {
            size: l.size,
            fields: l.scalars,
        })
    })
}

/// The signature of a function of `_functions.c`: a record result returns by
/// value (through parameter 0), then `threadData`, the inputs and pointers to
/// the outputs after the first. Only native code calls these functions, so an
/// array or record input is a pointer to the caller's: an input is not
/// written to.
pub(crate) fn c_signature(name: String, params: &[SigTy], results: &[SigTy]) -> CFn {
    let result_struct = results.first().and_then(c_struct_of);
    let mut vtys = Vec::new();
    let mut structs = Vec::new();
    if result_struct.is_some() {
        vtys.push(VTy::Ptr);
        structs.push(None);
    }
    vtys.push(VTy::Ptr);
    structs.push(None);
    for p in params {
        vtys.push(p.vty());
        structs.push(None);
    }
    for _ in results.iter().skip(1) {
        vtys.push(VTy::Ptr);
        structs.push(None);
    }
    let by_value = result_struct.is_some() || structs.iter().any(Option::is_some);
    CFn {
        name: name.into(),
        params: vtys.into(),
        result: match result_struct {
            Some(_) => None,
            None => results.first().map(|r| r.vty()),
        },
        agg: by_value.then(|| {
            Arc::new(CAggSig {
                params: structs,
                result: result_struct,
                ..CAggSig::default()
            })
        }),
    }
}

/// `f`'s key for [`compile_call`] and how to call its C function `omc_<name>`.
pub(crate) fn c_function(f: &SimCodeFunction::Function::Function) -> Option<(String, CFunction)> {
    let (key, name, params, results) = c_function_sig(f)?;
    let constructor = matches!(f, SimCodeFunction::Function::Function::RECORD_CONSTRUCTOR { .. });
    let call = Arc::new(c_signature(name.clone(), &params, &results));
    Some((
        key,
        CFunction {
            name,
            call,
            params,
            results,
            constructor,
            index: -1,
        },
    ))
}

/// Whether native code passes a value of this type: a scalar or a record of
/// scalars.
/// [`c_value`], or an array that an input of a function only passes.
pub(crate) fn c_param(t: &SigTy) -> bool {
    c_value(t) || c_arrays::struct_record_array(t).is_some()
}

pub(crate) fn c_value(t: &SigTy) -> bool {
    matches!(t, SigTy::Real | SigTy::Int | SigTy::Bool | SigTy::Ptr | SigTy::Str)
        || flat_fields(t).is_some()
        || c_arrays::value_array(t).is_some()
        || c_records::struct_record(t).is_some()
        || c_closures::lowered(t)
        || c_arrays::record_array(t).is_some()
}

/// `f`'s key for [`compile_call`], its C name, and the types of its inputs and
/// outputs (none for a record constructor), if native code passes them all.
pub(crate) fn c_function_sig(
    f: &SimCodeFunction::Function::Function,
) -> Option<(String, String, Vec<SigTy>, Vec<SigTy>)> {
    use SimCodeFunction::Function::Function as F;
    let (name, inputs, outputs) = match f {
        F::FUNCTION {
            name,
            functionArguments,
            outVars,
            ..
        } => (name, functionArguments, Some(outVars)),
        F::EXTERNAL_FUNCTION {
            name, funArgs, outVars, ..
        } => (name, funArgs, Some(outVars)),
        F::RECORD_CONSTRUCTOR { name, funArgs, .. } => (name, funArgs, None),
        _ => return None,
    };
    let params = var_sigtys(inputs).ok()?;
    let results = match outputs {
        Some(o) => var_sigtys(o).ok()?,
        None => Vec::new(),
    };
    if !params.iter().all(c_param) || !results.iter().all(c_value) {
        return None;
    }
    let mut c_name = String::from("omc_");
    underscore_path(name, &mut c_name);
    Some((mangle(name).ok()?, c_name, params, results))
}

/// Push argument `a` of a C call whose parameter has type `p`. A String goes
/// to `strings` too, to be released after the call.
pub(super) fn push_arg(ctx: &mut FnCtx, a: &DAE::Exp, p: &SigTy, strings: &mut Vec<u32>) -> Result<()> {
    if *p == SigTy::Str {
        let (s, owned) = borrow_string(ctx, a)?;
        ctx.emit(we::Instruction::LocalGet(s));
        strings.extend(owned.then_some(s));
        return Ok(());
    }
    if matches!(p, SigTy::Func { .. }) {
        let clo = c_closures::emit_value(ctx, a)?;
        ctx.emit(we::Instruction::LocalGet(clo));
        return Ok(());
    }
    if c_arrays::value_array(p).is_some()
        || c_arrays::record_array(p).is_some()
        || c_arrays::struct_record_array(p).is_some()
    {
        let arr = c_arrays::compile_array(ctx, a)?;
        ctx.emit(we::Instruction::LocalGet(arr));
        return Ok(());
    }
    if c_records::struct_record(p).is_some() {
        let rec = c_records::compile_struct(ctx, a)?;
        ctx.emit(we::Instruction::LocalGet(rec));
        return Ok(());
    }
    match flat_fields(p) {
        Some(fields) => emit_struct_arg(ctx, a, &fields.clone())?,
        None => {
            let w = compile_exp(ctx, a)?;
            coerce(ctx, w, p.wty());
        }
    }
    Ok(())
}

/// Store the record value `e` in a new C struct on the stack; push its address.
fn emit_struct_arg(ctx: &mut FnCtx, e: &DAE::Exp, fields: &FlatFields) -> Result<()> {
    let layout = c_struct(fields);
    let vals = compile_flat(ctx, e, fields)?;
    let slot = ctx.alloc_temp(VTy::Ptr);
    ctx.emit(Op::CScratch(layout.size.max(8)));
    ctx.emit(we::Instruction::LocalSet(slot));
    for ((off, t), v) in layout.fields.iter().zip(&vals) {
        ctx.emit(we::Instruction::LocalGet(slot));
        ctx.emit(we::Instruction::LocalGet(*v));
        ctx.emit(scalar_store(*t, *off));
    }
    ctx.emit(we::Instruction::LocalGet(slot));
    Ok(())
}

pub(super) fn scalar_store(t: VTy, off: u32) -> Op {
    match t {
        VTy::F64 => we::Instruction::F64Store(mem_arg(off, 3)).into(),
        VTy::I32 => we::Instruction::I32Store(mem_arg(off, 2)).into(),
        VTy::Ptr => Op::PtrStore(off),
    }
}

pub(super) fn scalar_load(t: VTy, off: u32) -> Op {
    match t {
        VTy::F64 => we::Instruction::F64Load(mem_arg(off, 3)).into(),
        VTy::I32 => we::Instruction::I32Load(mem_arg(off, 2)).into(),
        VTy::Ptr => Op::PtrLoad(off),
    }
}

/// Load the value of type `t` at the address in local `addr` into new locals:
/// one, or one per field of a record.
pub(super) fn load_value(ctx: &mut FnCtx, addr: u32, t: &SigTy) -> Vec<u32> {
    let fields: Vec<(u32, VTy)> = match flat_fields(t) {
        Some(f) => c_struct(f).fields,
        None => vec![(0, t.vty())],
    };
    fields
        .into_iter()
        .map(|(off, vt)| {
            let local = ctx.alloc_temp(vt);
            ctx.emit(we::Instruction::LocalGet(addr));
            ctx.emit(scalar_load(vt, off));
            ctx.emit(we::Instruction::LocalSet(local));
            local
        })
        .collect()
}

/// Store the value in `vals` (one local, or one per field of a record) of type
/// `t` at the address in local `addr`.
pub(super) fn store_value(ctx: &mut FnCtx, addr: u32, t: &SigTy, vals: &[u32]) {
    let fields: Vec<(u32, VTy)> = match flat_fields(t) {
        Some(f) => c_struct(f).fields,
        None => vec![(0, t.vty())],
    };
    for ((off, vt), v) in fields.into_iter().zip(vals) {
        ctx.emit(we::Instruction::LocalGet(addr));
        ctx.emit(we::Instruction::LocalGet(*v));
        ctx.emit(scalar_store(vt, off));
    }
}

/// A call of a generated Modelica function: the outputs in new locals, one per
/// scalar and one per field of a record. `ty` is the type of the call. An output
/// after the first that is not `used` passes as NULL and has no locals.
pub(super) fn emit_function_call_values(
    ctx: &mut FnCtx,
    f: &CFunction,
    args: &List<metamodelica::Ref<DAE::Exp>>,
    ty: &DAE::Type,
    used: &dyn Fn(usize) -> bool,
) -> Result<Vec<Vec<u32>>> {
    emit_call_values(ctx, f, args, ty, None, used)
}

/// [`emit_function_call_values`], or with `through` a call of the closure in
/// that local, whose function has the signature of `f`.
pub(super) fn emit_call_values(
    ctx: &mut FnCtx,
    f: &CFunction,
    args: &List<metamodelica::Ref<DAE::Exp>>,
    ty: &DAE::Type,
    through: Option<u32>,
    used: &dyn Fn(usize) -> bool,
) -> Result<Vec<Vec<u32>>> {
    let argv: Vec<&metamodelica::Ref<DAE::Exp>> = (&**args).into_iter().collect();
    if argv.len() != f.params.len() {
        return Err("Codegen: call argument count mismatch");
    }
    let (results, call) = match f.constructor {
        false => (f.results.clone(), f.call.clone()),
        true => {
            let r = sig_ty_quiet(ty)?;
            let results = vec![r];
            let call = Arc::new(c_signature(f.name.clone(), &f.params, &results));
            (results, call)
        }
    };
    if !results.iter().all(c_value) {
        return Err("Codegen: call of a function with an output that is not lowered");
    }
    // The struct result, then the outputs after the first, in stack slots.
    let size = |t: &SigTy| flat_fields(t).map_or(8, |f| c_struct(f).size.max(8));
    let mut slots = Vec::new();
    for (k, r) in results.iter().enumerate() {
        if k > 0 && !used(k) {
            let null = ctx.alloc_temp(VTy::Ptr);
            ctx.emit(Op::CSize(0));
            ctx.emit(we::Instruction::LocalSet(null));
            slots.push((k, null));
            continue;
        }
        // An array in a `base_array_t` that `_return:` releases.
        if c_records::struct_record(r).is_some() {
            let slot = c_records::record_slot(ctx, r)?;
            c_records::release_before(ctx, r, slot)?;
            slots.push((k, slot));
        } else if c_arrays::value_array(r).is_some() {
            let slot = c_arrays::temp_of(ctx, r)?;
            slots.push((k, slot));
        } else if c_arrays::record_array(r).is_some() {
            let slot = c_arrays::array_slot(ctx)?;
            ctx.emit(we::Instruction::LocalGet(slot));
            ctx.emit(c_arrays::call("omc_array_release", &[c_arrays::A::P], None));
            slots.push((k, slot));
        } else if k > 0 || flat_fields(r).is_some() {
            let slot = ctx.alloc_temp(VTy::Ptr);
            ctx.emit(Op::CScratch(size(r)));
            ctx.emit(we::Instruction::LocalSet(slot));
            // The callee releases the String the output held.
            if *r == SigTy::Str {
                ctx.emit(we::Instruction::LocalGet(slot));
                ctx.emit(Op::CSize(0));
                ctx.emit(Op::PtrStore(0));
            }
            slots.push((k, slot));
        }
    }
    let dest = slots.first().filter(|(k, _)| *k == 0).map(|(_, s)| *s);
    let mut strings = Vec::new();
    let out_ptrs = slots.iter().filter(|(k, _)| *k > 0).map(|(_, s)| *s);
    if let Some(clo) = through {
        let mut vals = Vec::new();
        for (a, p) in argv.iter().zip(&f.params) {
            push_arg(ctx, a, p, &mut strings)?;
            let t = ctx.alloc_temp(p.vty());
            ctx.emit(we::Instruction::LocalSet(t));
            vals.push(t);
        }
        vals.extend(out_ptrs);
        c_closures::emit_indirect(ctx, clo, &call, dest, &vals);
    } else {
        if let Some(d) = dest {
            ctx.emit(we::Instruction::LocalGet(d));
        }
        ctx.emit_thread_data();
        for (a, p) in argv.iter().zip(&f.params) {
            push_arg(ctx, a, p, &mut strings)?;
        }
        for slot in out_ptrs {
            ctx.emit(we::Instruction::LocalGet(slot));
        }
        // `SIM_PROF_TICK_FN` and `SIM_PROF_ACC_FN` around a call of an equation.
        let profiled = ctx.native_fn.is_none() && f.index >= 0 && profiling().functions;
        if profiled {
            emit_profile_function(ctx, true, f.index);
        }
        ctx.emit(Op::CCall(call));
        if profiled {
            emit_profile_function(ctx, false, f.index);
        }
    }
    // C's `callSpillAndCheck`.
    let first = match (results.first(), dest) {
        (Some(r), None) => {
            let t = ctx.alloc_temp(r.vty());
            ctx.emit(we::Instruction::LocalSet(t));
            Some(t)
        }
        _ => None,
    };
    for s in strings {
        release_string(ctx, s);
    }
    ctx.emit_error_check();
    let mut outs = Vec::with_capacity(results.len());
    for (k, r) in results.iter().enumerate() {
        match (k, first) {
            (0, Some(t)) => outs.push(vec![t]),
            _ if k > 0 && !used(k) => outs.push(Vec::new()),
            _ => {
                let slot = slots
                    .iter()
                    .find(|(j, _)| *j == k)
                    .map(|(_, s)| *s)
                    .ok_or("Codegen: output slot missing (internal error)")?;
                match c_arrays::value_array(r).is_some()
                    || c_arrays::record_array(r).is_some()
                    || c_records::struct_record(r).is_some()
                {
                    true => outs.push(vec![slot]),
                    false => outs.push(load_value(ctx, slot, r)),
                }
            }
        }
    }
    Ok(outs)
}

/// A call of a generated Modelica function as a scalar value: its first output,
/// if it has one, is left on the stack.
pub(super) fn emit_function_call(
    ctx: &mut FnCtx,
    f: &CFunction,
    args: &List<metamodelica::Ref<DAE::Exp>>,
    ty: &DAE::Type,
) -> Result<Vec<SigTy>> {
    let result = f.results.first();
    if f.constructor
        || result.is_some_and(|r| !matches!(r, SigTy::Real | SigTy::Int | SigTy::Bool | SigTy::Ptr | SigTy::Str))
    {
        return Err("Codegen: a record value is not lowered here");
    }
    for v in emit_function_call_values(ctx, f, args, ty, &|_| false)?
        .into_iter()
        .flatten()
    {
        ctx.emit(we::Instruction::LocalGet(v));
    }
    Ok(result.cloned().into_iter().collect())
}

/// A call of a generated function as a statement: an array or record output
/// stays in its slot until `_return:`, a String output is released; `false`
/// if `exp` calls no such function.
pub(super) fn emit_noretcall(ctx: &mut FnCtx, exp: &DAE::Exp) -> Result<bool> {
    let DAE::Exp::CALL { path, expLst, attr } = exp else {
        return Ok(false);
    };
    // `fputs(omc_string_data(s), stdout)`.
    if attr.builtin
        && matches!(&**path, Absyn::Path::IDENT { name } if name.as_str() == "print")
        && let [s] = (&**expLst).into_iter().collect::<Vec<_>>().as_slice()
    {
        let s = emit_string(ctx, s)?;
        ctx.emit(we::Instruction::LocalGet(s));
        ctx.emit(we::Instruction::I32Const(c_layout::ptr_size() as i32));
        ctx.emit(we::Instruction::I32Add);
        ctx.emit(runtime_call("omc_print", &[VTy::Ptr], None));
        release_string(ctx, s);
        return Ok(true);
    }
    if attr.builtin {
        return Ok(false);
    }
    let Some((outs, results)) = emit_tuple_call(ctx, path, expLst, attr, &|_| false)? else {
        return Ok(false);
    };
    if results.first() == Some(&SigTy::Str) {
        release_string(ctx, outs[0][0]);
    }
    Ok(true)
}

/// `daeExpTsub`: output `ix` of a call of a generated function, a scalar;
/// `None` if the function is not one of the C functions.
pub(super) fn compile_tsub(
    ctx: &mut FnCtx,
    path: &Absyn::Path,
    args: &List<metamodelica::Ref<DAE::Exp>>,
    attr: &DAE::CallAttributes,
    ix: i32,
) -> Result<Option<WTy>> {
    let scalar = |r: &SigTy| matches!(r, SigTy::Real | SigTy::Int | SigTy::Bool);
    let Some((locals, r)) = tsub_output(ctx, path, args, attr, ix, scalar)? else {
        return Ok(None);
    };
    ctx.emit(we::Instruction::LocalGet(locals[0]));
    Ok(Some(r.wty()))
}

/// The outputs of a call of a generated function or of a function value, as
/// [`emit_function_call_values`] gives them, and their types; `None` for others.
pub(super) fn emit_tuple_call(
    ctx: &mut FnCtx,
    path: &Absyn::Path,
    args: &List<metamodelica::Ref<DAE::Exp>>,
    attr: &DAE::CallAttributes,
    used: &dyn Fn(usize) -> bool,
) -> Result<Option<(Vec<Vec<u32>>, Vec<SigTy>)>> {
    if attr.isFunctionPointerCall {
        let Absyn::Path::IDENT { name } = path else {
            return Err("Codegen: call of a function value not lowered");
        };
        return c_closures::emit_call_values(ctx, name, args, &attr.ty, used).map(Some);
    }
    let mangled = mangle(path)?;
    let Some(functions) = ctx.c_function(&mangled) else {
        return Ok(None);
    };
    let f = &functions[&mangled];
    let outs = emit_function_call_values(ctx, f, args, &attr.ty, used)?;
    Ok(Some((outs, f.results.clone())))
}

/// Output `ix` of a call whose type `accept` takes, in locals (one per field
/// of a flat record); a String first output that is dropped is released.
/// `None` if the function is not lowered.
pub(super) fn tsub_output(
    ctx: &mut FnCtx,
    path: &Absyn::Path,
    args: &List<metamodelica::Ref<DAE::Exp>>,
    attr: &DAE::CallAttributes,
    ix: i32,
    accept: impl Fn(&SigTy) -> bool,
) -> Result<Option<(Vec<u32>, SigTy)>> {
    if attr.builtin {
        return Ok(None);
    }
    let k = usize::try_from(ix - 1).map_err(|_| "Codegen: tuple subscript out of range")?;
    let Some((outs, results)) = emit_tuple_call(ctx, path, args, attr, &|j| j == k)? else {
        return Ok(None);
    };
    let r = results.get(k).cloned().ok_or("Codegen: tuple subscript out of range")?;
    if !accept(&r) {
        return Err("Codegen: tuple subscript of this type not lowered");
    }
    if k > 0 && results[0] == SigTy::Str {
        release_string(ctx, outs[0][0]);
    }
    Ok(Some((outs[k].clone(), r)))
}

/// An `if` whose condition almost never holds: the `nop` in front marks it, as
/// `errors::emit_unlikely_if` does for a wasm module.
pub(super) fn emit_unlikely_if(ctx: &mut FnCtx, bt: we::BlockType) {
    ctx.emit(we::Instruction::Nop);
    ctx.emit(we::Instruction::If(bt));
}

fn runtime_call(name: &'static str, params: &'static [VTy], result: Option<VTy>) -> Op {
    Op::CCall(Arc::new(CFn::runtime(name, params, result)))
}

pub(super) fn release_string(ctx: &mut FnCtx, s: u32) {
    ctx.emit(we::Instruction::LocalGet(s));
    ctx.emit(runtime_call("omc_rc_release", &[VTy::Ptr], None));
}

/// `omc_string_new(chars ? chars : "")`.
pub(crate) fn emit_string_from_c(ctx: &mut FnCtx, chars: u32) -> u32 {
    use we::Instruction as I;
    let s = ctx.alloc_temp(VTy::Ptr);
    ctx.emit(I::LocalGet(chars));
    ctx.emit(I::I32Eqz);
    ctx.emit(I::If(we::BlockType::Empty));
    emit_string_literal(ctx, "");
    ctx.emit(I::LocalSet(s));
    ctx.emit(I::Else);
    ctx.emit(I::LocalGet(chars));
    ctx.emit(runtime_call("omc_string_new", &[VTy::Ptr], Some(VTy::Ptr)));
    ctx.emit(I::LocalSet(s));
    ctx.emit(I::End);
    s
}

/// `omc_string_move(slot, s)` of a new string `s`.
pub(crate) fn emit_string_move(ctx: &mut FnCtx, slot: u32, s: u32) {
    use we::Instruction as I;
    let old = ctx.alloc_temp(VTy::Ptr);
    ctx.emit(I::LocalGet(slot));
    ctx.emit(Op::PtrLoad(0));
    ctx.emit(I::LocalSet(old));
    ctx.emit(I::LocalGet(slot));
    ctx.emit(I::LocalGet(s));
    ctx.emit(Op::PtrStore(0));
    release_string(ctx, old);
}

/// The address of a string literal (`OMC_DEFSTRINGLIT`, util/omc_string.h): a
/// count that is never written, the length and the bytes.
fn emit_string_literal(ctx: &mut FnCtx, text: &str) {
    let word = c_layout::ptr_size() as usize;
    let mut bytes = Vec::with_capacity(2 * word + text.len() + 1);
    bytes.extend_from_slice(&c_layout::word_bytes(-1));
    bytes.extend_from_slice(&c_layout::word_bytes(text.len() as i64));
    bytes.extend_from_slice(text.as_bytes());
    bytes.push(0);
    ctx.emit(Op::CConst(bytes.into()));
    ctx.emit(we::Instruction::I32Const(word as i32));
    ctx.emit(we::Instruction::I32Add);
}

/// Push the start value of the String variable `var` of a C model
/// (`attribute.start.data[0]` of its static data), or its value at the last
/// event (`simulationInfo->stringVarsPre`; a parameter is its own).
fn emit_string_attribute(ctx: &mut FnCtx, start: bool, var: &DAE::ComponentRef) -> Result<()> {
    use super::c_data::abi::{DATA, MODEL_DATA, SIMULATION_INFO, STATIC_STRING_DATA};

    const NOT_LOWERED: &str = "Codegen: start or pre value of this String variable not lowered";
    let off = sim_string_slot(ctx, var)?.ok_or(NOT_LOWERED)?;
    let c = ctx.sim()?.c_data.clone();
    let (region, rel) = c.resolve(plain_off(off)?)?;
    let word = c_layout::ptr_size();
    let (data, info) = match (region, start) {
        (CRegion::StringVars, true) => (c_offset!(MODEL_DATA, stringVarsData), None),
        (CRegion::StringParameter, true) => (c_offset!(MODEL_DATA, stringParameterData), None),
        (CRegion::StringVars, false) => (0, Some(c_offset!(SIMULATION_INFO, stringVarsPre))),
        (CRegion::StringParameter, false) => (0, None),
        _ => return Err(NOT_LOWERED),
    };
    match (start, info) {
        (true, _) => {
            ctx.emit(we::Instruction::LocalGet(0));
            ctx.emit(Op::PtrLoad(c_offset!(DATA, modelData) as u32));
            ctx.emit(Op::PtrLoad(data as u32));
            let element = rel / word * c_size::<STATIC_STRING_DATA>() as u32;
            ctx.emit(Op::PtrLoad(
                element + c_offset!(STATIC_STRING_DATA, attribute.start.data) as u32,
            ));
            ctx.emit(Op::PtrLoad(0));
        }
        (false, Some(pre)) => {
            ctx.emit(we::Instruction::LocalGet(0));
            ctx.emit(Op::PtrLoad(c_offset!(DATA, simulationInfo) as u32));
            ctx.emit(Op::PtrLoad(pre as u32));
            ctx.emit(Op::PtrLoad(rel));
        }
        (false, None) => {
            let rel = ctx.emit_sim_base(off)?;
            ctx.emit(Op::PtrLoad(rel));
        }
    }
    Ok(())
}

const STRING_NOT_LOWERED: &str = "Codegen: String expression not lowered for a C model";

/// Push the `modelica_string` that the variable `e` holds, without a
/// reference; false if `e` is not a String variable.
fn emit_string_variable(ctx: &mut FnCtx, e: &DAE::Exp) -> Result<bool> {
    use we::Instruction as I;
    match e {
        // A String variable of a function or a for-iterator.
        DAE::Exp::CREF { componentRef, .. }
            if let DAE::ComponentRef::CREF_IDENT {
                ident, subscriptLst, ..
            } = &**componentRef
                && subscriptLst.is_empty()
                && let Some(&(local, SigTy::Str)) = ctx.locals.get(ident.as_str()) =>
        {
            ctx.emit(I::LocalGet(local));
        }
        // An element of a String array of a function.
        DAE::Exp::CREF { componentRef, .. }
            if ctx.native_fn.is_some() && c_arrays::string_element(ctx, componentRef)?.is_some() => {}
        DAE::Exp::ASUB { exp, sub }
            if exp_sigty(exp).is_ok_and(|t| c_arrays::value_array(&t).is_some_and(|(e, _)| *e == SigTy::Str)) =>
        {
            c_arrays::string_asub(ctx, exp, sub)?;
        }
        DAE::Exp::CALL { path, expLst, .. } if matches!(&**path, Absyn::Path::IDENT { name } if name.as_str() == "scalar") =>
        {
            let argv: Vec<&metamodelica::Ref<DAE::Exp>> = (&**expLst).into_iter().collect();
            if c_arrays::compile_builtin(ctx, "scalar", &argv)? != Some(SigTy::Str) {
                return Err(STRING_NOT_LOWERED);
            }
        }
        // A String member of a record variable of a function.
        DAE::Exp::CREF { componentRef, .. } if ctx.native_fn.is_some() && c_records::is_member(ctx, componentRef) => {
            let (ptr, SigTy::Str) = c_records::member_value(ctx, componentRef)? else {
                return Err(STRING_NOT_LOWERED);
            };
            ctx.emit(I::LocalGet(ptr));
            ctx.emit(Op::PtrLoad(0));
        }
        // `$START.s` and `$PRE.s` of a String variable of a C model.
        DAE::Exp::CREF { componentRef, .. }
            if ctx.native_fn.is_none()
                && let DAE::ComponentRef::CREF_QUAL {
                    ident,
                    componentRef: var,
                    ..
                } = &**componentRef
                && matches!(ident.as_str(), "$START" | "$PRE") =>
        {
            emit_string_attribute(ctx, ident.as_str() == "$START", var)?;
        }
        // `pre(s)` of a String variable of a C model.
        DAE::Exp::CALL { path, expLst, attr }
            if ctx.native_fn.is_none()
                && attr.builtin
                && matches!(&**path, Absyn::Path::IDENT { name } if name.as_str() == "pre")
                && let [arg] = (&**expLst).into_iter().collect::<Vec<_>>()[..]
                && let DAE::Exp::CREF { componentRef, .. } = &**arg =>
        {
            emit_string_attribute(ctx, false, componentRef)?;
        }
        // A String variable of a C model.
        DAE::Exp::CREF { componentRef, .. } if ctx.native_fn.is_none() => {
            if string_constant(ctx, e)?.is_some() {
                return Ok(false);
            }
            match sim_string_slot(ctx, componentRef)? {
                Some(off) => {
                    let rel = ctx.emit_sim_base(off)?;
                    ctx.emit(Op::PtrLoad(rel));
                }
                None if emit_sim_string_elem_addr(ctx, componentRef)? => ctx.emit(Op::PtrLoad(0)),
                None => {
                    note_decline(|| format!("String variable {}", dumped_exp(e).unwrap_or_default()));
                    return Err(STRING_NOT_LOWERED);
                }
            }
        }
        DAE::Exp::SHARED_LITERAL { exp, .. } | DAE::Exp::BOX { exp } => return emit_string_variable(ctx, exp),
        _ => return Ok(false),
    }
    Ok(true)
}

/// The String constant of a C model that `e` names: its binding, as C's
/// `varArrayNameValues`.
fn string_constant(ctx: &FnCtx, e: &DAE::Exp) -> Result<Option<metamodelica::Ref<DAE::Exp>>> {
    let DAE::Exp::CREF { componentRef, .. } = e else {
        return Ok(None);
    };
    if ctx.native_fn.is_some() {
        return Ok(None);
    }
    let sim = ctx.sim()?;
    Ok(sim_var_key(sim, componentRef)
        .ok()
        .filter(|key| !sim.vars.contains_key(key))
        .and_then(|key| sim.consts.get(&key).cloned()))
}

/// The String `e` in a new local for the statement, and whether that holds a
/// reference of its own to release.
pub(super) fn borrow_string(ctx: &mut FnCtx, e: &DAE::Exp) -> Result<(u32, bool)> {
    match string_literal(e) {
        Some(text) => emit_string_literal(ctx, text),
        None if emit_string_variable(ctx, e)? => {}
        None => match string_constant(ctx, e)? {
            Some(exp) => return borrow_string(ctx, &exp),
            None => return Ok((emit_string(ctx, e)?, true)),
        },
    }
    let out = ctx.alloc_temp(VTy::Ptr);
    ctx.emit(we::Instruction::LocalSet(out));
    Ok((out, false))
}

fn string_literal(e: &DAE::Exp) -> Option<&str> {
    match e {
        DAE::Exp::SCONST { string } => Some(string),
        DAE::Exp::SHARED_LITERAL { exp, .. } | DAE::Exp::BOX { exp } => string_literal(exp),
        _ => None,
    }
}

/// A String expression as an owned `modelica_string` in a new local.
pub(super) fn emit_string(ctx: &mut FnCtx, e: &DAE::Exp) -> Result<u32> {
    use we::Instruction as I;
    let out = ctx.alloc_temp(VTy::Ptr);
    if emit_string_variable(ctx, e)? {
        ctx.emit(runtime_call("omc_rc_retain", &[VTy::Ptr], Some(VTy::Ptr)));
        ctx.emit(I::LocalSet(out));
        return Ok(out);
    }
    if let Some(exp) = string_constant(ctx, e)? {
        return emit_string(ctx, &exp);
    }
    match e {
        // The macros of util/utility.h and simulation/omc_simulation_util.h.
        DAE::Exp::CALL { path, expLst, attr }
            if attr.builtin
                && let Absyn::Path::IDENT { name } = &**path
                && matches!(
                    name.as_str(),
                    "OpenModelica_uriToFilename" | "OpenModelica_fmuLoadResource"
                ) =>
        {
            let args: Vec<&metamodelica::Ref<DAE::Exp>> = (&**expLst).into_iter().collect();
            let [uri] = args[..] else {
                return Err(STRING_NOT_LOWERED);
            };
            let s = emit_string(ctx, uri)?;
            ctx.emit_thread_data();
            ctx.emit(I::LocalGet(s));
            if name.as_str() == "OpenModelica_uriToFilename" {
                ctx.emit(Op::CSize(0));
                ctx.emit(runtime_call(
                    "OpenModelica_uriToFilename_impl",
                    &[VTy::Ptr; 3],
                    Some(VTy::Ptr),
                ));
            } else {
                ctx.emit(runtime_call(
                    "OpenModelica_fmuLoadResource",
                    &[VTy::Ptr; 2],
                    Some(VTy::Ptr),
                ));
            }
            ctx.emit(I::LocalSet(out));
            release_string(ctx, s);
            return Ok(out);
        }
        DAE::Exp::CALL { path, expLst, attr } if !attr.isFunctionPointerCall && !attr.builtin => {
            let mangled = mangle(path)?;
            let Some(functions) = ctx.c_function(&mangled) else {
                note_decline(|| format!("String result of {mangled}, which is not lowered"));
                return Err(STRING_NOT_LOWERED);
            };
            let f = &functions[&mangled];
            if f.results.first() != Some(&SigTy::Str) {
                return Err(STRING_NOT_LOWERED);
            }
            let outs = emit_function_call_values(ctx, f, expLst, &attr.ty, &|_| false)?;
            return Ok(outs[0][0]);
        }
        DAE::Exp::IFEXP {
            expCond,
            expThen,
            expElse,
        } => {
            let c = compile_exp(ctx, expCond)?;
            coerce(ctx, c, WTy::I32);
            ctx.emit(I::If(we::BlockType::Empty));
            let t = emit_string(ctx, expThen)?;
            ctx.emit(I::LocalGet(t));
            ctx.emit(I::LocalSet(out));
            ctx.emit(I::Else);
            let e = emit_string(ctx, expElse)?;
            ctx.emit(I::LocalGet(e));
            ctx.emit(I::LocalSet(out));
            ctx.emit(I::End);
            return Ok(out);
        }
        DAE::Exp::TSUB { exp, ix, .. } if let DAE::Exp::CALL { path, expLst, attr } = &**exp => {
            let string = |r: &SigTy| *r == SigTy::Str;
            return match tsub_output(ctx, path, expLst, attr, *ix, string)? {
                Some((locals, _)) => Ok(locals[0]),
                None => Err(STRING_NOT_LOWERED),
            };
        }
        DAE::Exp::SCONST { string } => emit_string_literal(ctx, string),
        DAE::Exp::SHARED_LITERAL { exp, .. } | DAE::Exp::BOX { exp } => return emit_string(ctx, exp),
        DAE::Exp::BINARY {
            exp1,
            operator: DAE::Operator::ADD { .. },
            exp2,
        } => {
            let args = [borrow_string(ctx, exp1)?, borrow_string(ctx, exp2)?];
            for (s, _) in args {
                ctx.emit(I::LocalGet(s));
            }
            ctx.emit(runtime_call("stringAppend", &[VTy::Ptr, VTy::Ptr], Some(VTy::Ptr)));
            ctx.emit(I::LocalSet(out));
            for (s, _) in args.into_iter().filter(|(_, own)| *own) {
                release_string(ctx, s);
            }
            return Ok(out);
        }
        DAE::Exp::CALL { path, expLst, .. } if matches!(&**path, Absyn::Path::IDENT { name } if name.as_str() == "String") =>
        {
            let argv: Vec<&metamodelica::Ref<DAE::Exp>> = (&**expLst).into_iter().collect();
            let scalar = |ctx: &mut FnCtx, e: &DAE::Exp, to: WTy| -> Result<()> {
                let w = compile_exp(ctx, e)?;
                coerce(ctx, w, to);
                Ok(())
            };
            let value = exp_sigty(argv.first().ok_or(STRING_NOT_LOWERED)?)?;
            match (&value, argv.as_slice()) {
                (SigTy::Real | SigTy::Int, [v, format]) => {
                    scalar(ctx, v, value.wty())?;
                    let f = emit_string(ctx, format)?;
                    ctx.emit(I::LocalGet(f));
                    ctx.emit(match value {
                        SigTy::Real => runtime_call(
                            "modelica_real_to_modelica_string_format",
                            &[VTy::F64, VTy::Ptr],
                            Some(VTy::Ptr),
                        ),
                        _ => runtime_call(
                            "modelica_integer_to_modelica_string_format",
                            &[VTy::I32, VTy::Ptr],
                            Some(VTy::Ptr),
                        ),
                    });
                    ctx.emit(I::LocalSet(out));
                    release_string(ctx, f);
                    return Ok(out);
                }
                (SigTy::Real, [v, min_len, left]) => {
                    scalar(ctx, v, WTy::F64)?;
                    scalar(ctx, min_len, WTy::I32)?;
                    scalar(ctx, left, WTy::I32)?;
                    ctx.emit(I::I32Const(6));
                    ctx.emit(runtime_call(
                        "modelica_real_to_modelica_string",
                        &[VTy::F64, VTy::I32, VTy::I32, VTy::I32],
                        Some(VTy::Ptr),
                    ));
                }
                (SigTy::Int | SigTy::Bool, [v, min_len, left]) if !exp_is_enumeration(v) => {
                    scalar(ctx, v, WTy::I32)?;
                    scalar(ctx, min_len, WTy::I32)?;
                    scalar(ctx, left, WTy::I32)?;
                    ctx.emit(runtime_call(
                        match value {
                            SigTy::Int => "modelica_integer_to_modelica_string",
                            _ => "modelica_boolean_to_modelica_string",
                        },
                        &[VTy::I32, VTy::I32, VTy::I32],
                        Some(VTy::Ptr),
                    ));
                }
                (SigTy::Real, [v, digits, min_len, left]) => {
                    scalar(ctx, v, WTy::F64)?;
                    scalar(ctx, digits, WTy::I32)?;
                    scalar(ctx, min_len, WTy::I32)?;
                    scalar(ctx, left, WTy::I32)?;
                    ctx.emit(runtime_call(
                        "modelica_real_to_modelica_string",
                        &[VTy::F64, VTy::I32, VTy::I32, VTy::I32],
                        Some(VTy::Ptr),
                    ));
                }
                // `enum_to_modelica_string(v, {"a", ...}, minLength, leftJustified)`.
                (SigTy::Int, [v, min_len, left]) if let Some(names) = super::strings::exp_enum_names(v) => {
                    let table = ctx.alloc_temp(VTy::Ptr);
                    ctx.emit(Op::CScratch(c_layout::ptr_size() * names.len() as u32));
                    ctx.emit(I::LocalSet(table));
                    for (k, name) in names.iter().enumerate() {
                        ctx.emit(I::LocalGet(table));
                        ctx.emit(Op::CStr(name.as_str().into()));
                        ctx.emit(Op::PtrStore(c_layout::ptr_size() * k as u32));
                    }
                    scalar(ctx, v, WTy::I32)?;
                    ctx.emit(I::LocalGet(table));
                    scalar(ctx, min_len, WTy::I32)?;
                    scalar(ctx, left, WTy::I32)?;
                    ctx.emit(runtime_call(
                        "enum_to_modelica_string",
                        &[VTy::I32, VTy::Ptr, VTy::I32, VTy::I32],
                        Some(VTy::Ptr),
                    ));
                }
                _ => {
                    note_decline(|| format!("String() of {}", dumped_exp(e).unwrap_or_default()));
                    return Err("Codegen: String() of these arguments not lowered for a C model");
                }
            }
        }
        other => {
            note_decline(|| format!("String expression {}", dumped_exp(other).unwrap_or_default()));
            return Err(STRING_NOT_LOWERED);
        }
    }
    ctx.emit(I::LocalSet(out));
    Ok(out)
}

static ASSERT_SITES: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

/// `assertCommon` of the C templates in an equation: the message goes through
/// `omc_assert(threadData, omc_dummyFileInfo, msg)` in a function, else with
/// the equation indexes, then `OMC_ERROR_CHECK`.
pub(super) fn emit_assert_message(ctx: &mut FnCtx, msg: &str) -> Result<()> {
    ctx.emit_thread_data();
    match ctx.native_fn.is_some() {
        true => {
            ctx.emit(Op::CSize(0));
            ctx.emit(Op::CSize(0));
        }
        false => {
            ctx.emit(Op::CSymbol("omc_assert_withEquationIndexes"));
            ctx.emit(Op::PtrLoad(0));
            ctx.emit(Op::CInts([1, ctx.eq].into()));
        }
    }
    ctx.emit(Op::CStr(msg.into()));
    ctx.emit(runtime_call("omc_assert_message", &[VTy::Ptr; 4], None));
    ctx.emit_error_check();
    Ok(())
}

/// `omc_assert_equation` (util/omc_error.h).
pub(super) fn emit_assert(
    ctx: &mut FnCtx,
    cond: &metamodelica::Ref<DAE::Exp>,
    msg: &DAE::Exp,
    level: &DAE::Exp,
    source: &DAE::ElementSource,
) -> Result<()> {
    use we::Instruction as I;
    let warning = matches!(level, DAE::Exp::ENUM_LITERAL { index: 1, .. });
    let never_held = ctx.sim()?.when_body && !warning;
    let triggered = warning.then(|| ASSERT_SITES.fetch_add(1, std::sync::atomic::Ordering::Relaxed));
    if let Some(n) = triggered {
        ctx.emit(Op::CStatic(n));
        ctx.emit(I::I32Load(mem_arg(0, 2)));
        ctx.emit(I::I32Eqz);
        ctx.emit(I::If(we::BlockType::Empty));
    }
    let c = compile_exp(ctx, cond)?;
    coerce(ctx, c, WTy::I32);
    ctx.emit(I::I32Eqz);
    emit_unlikely_if(ctx, we::BlockType::Empty);
    let message = emit_string(ctx, msg)?;
    // `<name>=<format>` per value of the condition, and the values as doubles.
    let mut format = String::new();
    let mut values = Vec::new();
    let condition_values = Expression::assertConditionValues(cond.clone())?;
    for v in condition_values.iter() {
        let conversion = match exp_sigty(&v) {
            Ok(SigTy::Real) => "%.16g",
            Ok(SigTy::Int) => "%d",
            _ => "%s",
        };
        format.push_str(&format!(", {}={conversion}", dumped_exp(&v)?.replace('%', "%%")));
        values.push(v);
    }
    let scratch = ctx.alloc_temp(VTy::Ptr);
    ctx.emit(Op::CScratch(8 * values.len().max(1) as u32));
    ctx.emit(I::LocalSet(scratch));
    for (k, v) in values.iter().enumerate() {
        ctx.emit(I::LocalGet(scratch));
        let w = compile_exp(ctx, v)?;
        coerce(ctx, w, WTy::F64);
        ctx.emit(I::F64Store(mem_arg(8 * k as u32, 3)));
    }
    let info = &source.info;
    let file = openmodelica_util::Testsuite::friendly(info.fileName.clone())?;
    ctx.emit_thread_data();
    ctx.emit(Op::CStr(file.as_str().into()));
    for n in [
        info.lineNumberStart,
        info.columnNumberStart,
        info.lineNumberEnd,
        info.columnNumberEnd,
        info.isReadOnly as i32,
    ] {
        ctx.emit(I::I32Const(n));
    }
    ctx.emit(Op::CInts([1, ctx.eq].into()));
    ctx.emit(I::I32Const(warning as i32 | (never_held as i32) << 1));
    ctx.emit(Op::CSymbol(match warning {
        true => "omc_assert_warning_withEquationIndexes",
        false => "omc_assert_withEquationIndexes",
    }));
    ctx.emit(Op::PtrLoad(0));
    info_field(ctx, no_throw_asserts())?;
    ctx.emit_c_base(CRegion::Info)?;
    ctx.emit(I::I32Const(need_to_rethrow() as i32));
    ctx.emit(I::I32Add);
    emit_initial_flag(ctx)?;
    emit_sim_time(ctx)?;
    ctx.emit(Op::CStr(format!("({})", dumped_exp(cond)?).as_str().into()));
    ctx.emit(Op::CStr(format.as_str().into()));
    ctx.emit(I::LocalGet(scratch));
    // `omc_string_data`: the bytes follow the length.
    ctx.emit(I::LocalGet(message));
    ctx.emit(I::I32Const(c_layout::ptr_size() as i32));
    ctx.emit(I::I32Add);
    const PARAMS: &[VTy] = &[
        VTy::Ptr,
        VTy::Ptr,
        VTy::I32,
        VTy::I32,
        VTy::I32,
        VTy::I32,
        VTy::I32,
        VTy::Ptr,
        VTy::I32,
        VTy::Ptr,
        VTy::I32,
        VTy::Ptr,
        VTy::I32,
        VTy::F64,
        VTy::Ptr,
        VTy::Ptr,
        VTy::Ptr,
        VTy::Ptr,
    ];
    ctx.emit(runtime_call("omc_assert_equation", PARAMS, None));
    release_string(ctx, message);
    match triggered {
        Some(n) => {
            ctx.emit(Op::CStatic(n));
            ctx.emit(I::I32Const(1));
            ctx.emit(I::I32Store(mem_arg(0, 2)));
        }
        // A violated assert leaves the equation, as `OMC_ERROR_CHECK` does.
        None => ctx.emit_error_check(),
    }
    ctx.emit(I::End);
    if triggered.is_some() {
        ctx.emit(I::End);
    }
    Ok(())
}

fn emit_error_check(ctx: &mut FnCtx) {
    ctx.emit_error_check();
}

/// The `FUNCTION_CONTEXT` arm of `assertCommon`.
pub(super) fn emit_function_assert(
    ctx: &mut FnCtx,
    cond: &metamodelica::Ref<DAE::Exp>,
    msg: &DAE::Exp,
    level: &DAE::Exp,
    source: &DAE::ElementSource,
) -> Result<()> {
    use we::Instruction as I;
    let warning = matches!(level, DAE::Exp::ENUM_LITERAL { index: 1, .. });
    let triggered = warning.then(|| ASSERT_SITES.fetch_add(1, std::sync::atomic::Ordering::Relaxed));
    if let Some(n) = triggered {
        ctx.emit(Op::CStatic(n));
        ctx.emit(I::I32Load(mem_arg(0, 2)));
        ctx.emit(I::I32Eqz);
        ctx.emit(I::If(we::BlockType::Empty));
    }
    let c = compile_exp(ctx, cond)?;
    coerce(ctx, c, WTy::I32);
    ctx.emit(I::I32Eqz);
    emit_unlikely_if(ctx, we::BlockType::Empty);
    let message = emit_string(ctx, msg)?;
    let (name, inputs) = ctx.assert_fn.clone().unwrap_or_default();
    let message_only = inputs.is_empty() && matches!(&**cond, DAE::Exp::BCONST { bool: false });
    let format = |e: &DAE::Exp, head: &str| -> Result<String> {
        let conversion = match exp_sigty(e)? {
            SigTy::Real => "%.16g",
            SigTy::Int => "%d",
            _ => "%s",
        };
        Ok(format!("{head}{}={conversion}", dumped_exp(e)?.replace('%', "%%")))
    };
    let (mut head, mut value_format) = (String::new(), String::new());
    let mut values: Vec<DAE::Exp> = Vec::new();
    if !message_only {
        head = format!(
            "The following assertion has been violated in function {}(",
            name.replace('%', "%%")
        );
        for (k, e) in inputs.iter().enumerate() {
            head.push_str(&format(e, if k == 0 { "" } else { ", " })?);
            values.push(e.clone());
        }
        head.push_str(")\n(");
        for v in Expression::assertConditionValues(cond.clone())?.iter() {
            value_format.push_str(&format(v, ", ")?);
            values.push((**v).clone());
        }
    }
    let scratch = ctx.alloc_temp(VTy::Ptr);
    ctx.emit(Op::CScratch(8 * values.len().max(1) as u32));
    ctx.emit(I::LocalSet(scratch));
    for (k, v) in values.iter().enumerate() {
        ctx.emit(I::LocalGet(scratch));
        let w = compile_exp(ctx, v)?;
        coerce(ctx, w, WTy::F64);
        ctx.emit(I::F64Store(mem_arg(8 * k as u32, 3)));
    }
    let info = &source.info;
    let file = openmodelica_util::Testsuite::friendly(info.fileName.clone())?;
    ctx.emit_thread_data();
    ctx.emit(Op::CStr(file.as_str().into()));
    for n in [
        info.lineNumberStart,
        info.columnNumberStart,
        info.lineNumberEnd,
        info.columnNumberEnd,
        info.isReadOnly as i32,
    ] {
        ctx.emit(I::I32Const(n));
    }
    ctx.emit(I::I32Const(warning as i32));
    match message_only {
        true => ctx.emit(Op::CSize(0)),
        false => ctx.emit(Op::CStr(head.as_str().into())),
    }
    ctx.emit(Op::CStr(format!("({})", dumped_exp(cond)?).as_str().into()));
    ctx.emit(Op::CStr(value_format.as_str().into()));
    ctx.emit(I::LocalGet(scratch));
    ctx.emit(I::LocalGet(message));
    ctx.emit(I::I32Const(c_layout::ptr_size() as i32));
    ctx.emit(I::I32Add);
    const PARAMS: &[VTy] = &[
        VTy::Ptr,
        VTy::Ptr,
        VTy::I32,
        VTy::I32,
        VTy::I32,
        VTy::I32,
        VTy::I32,
        VTy::I32,
        VTy::Ptr,
        VTy::Ptr,
        VTy::Ptr,
        VTy::Ptr,
        VTy::Ptr,
    ];
    ctx.emit(runtime_call("omc_assert_in_function", PARAMS, None));
    release_string(ctx, message);
    match triggered {
        Some(n) => {
            ctx.emit(Op::CStatic(n));
            ctx.emit(I::I32Const(1));
            ctx.emit(I::I32Store(mem_arg(0, 2)));
        }
        None => ctx.emit_error_check(),
    }
    ctx.emit(I::End);
    if triggered.is_some() {
        ctx.emit(I::End);
    }
    Ok(())
}

/// The simulation arm of `assertCommonVar`, for a violated condition: `format`
/// has one conversion, for the value in local `value`.
pub(super) fn emit_model_error(ctx: &mut FnCtx, format: &str, value: u32, integer: bool) -> Result<()> {
    use we::Instruction as I;
    if ctx.native_fn.is_some() {
        ctx.emit_thread_data();
        ctx.emit(Op::CStr(format.into()));
        ctx.emit(I::I32Const(integer as i32));
        ctx.emit(I::LocalGet(value));
        if integer {
            ctx.emit(I::F64ConvertI32S);
        }
        const PARAMS: &[VTy] = &[VTy::Ptr, VTy::Ptr, VTy::I32, VTy::F64];
        ctx.emit(runtime_call("omc_assert_value", PARAMS, None));
        emit_error_check(ctx);
        return Ok(());
    }
    ctx.emit_thread_data();
    ctx.emit(Op::CInts([1, ctx.eq].into()));
    ctx.emit(Op::CSymbol("omc_assert_warning"));
    ctx.emit(Op::PtrLoad(0));
    info_field(ctx, no_throw_asserts())?;
    ctx.emit_c_base(CRegion::Info)?;
    ctx.emit(I::I32Const(need_to_rethrow() as i32));
    ctx.emit(I::I32Add);
    emit_initial_flag(ctx)?;
    emit_sim_time(ctx)?;
    ctx.emit(Op::CStr(format.into()));
    ctx.emit(I::I32Const(integer as i32));
    ctx.emit(I::LocalGet(value));
    if integer {
        ctx.emit(I::F64ConvertI32S);
    }
    const PARAMS: &[VTy] = &[
        VTy::Ptr,
        VTy::Ptr,
        VTy::Ptr,
        VTy::I32,
        VTy::Ptr,
        VTy::I32,
        VTy::F64,
        VTy::Ptr,
        VTy::I32,
        VTy::F64,
    ];
    ctx.emit(runtime_call("omc_assert_model_error", PARAMS, None));
    emit_error_check(ctx);
    Ok(())
}

/// `raiseStreamPrint(threadData, "%s:%d: Invalid root: (%g)^(%g)", ...)` for the
/// base and the exponent on the stack; the place is the equation's.
pub(super) fn emit_invalid_root(ctx: &mut FnCtx) {
    use we::Instruction as I;
    let (base, exponent) = (ctx.alloc_temp(WTy::F64), ctx.alloc_temp(WTy::F64));
    ctx.emit(I::LocalSet(exponent));
    ctx.emit(I::LocalSet(base));
    let (file, line) = match &ctx.src_loc {
        Some(i) => (
            openmodelica_util::Testsuite::friendly(i.fileName.clone()).unwrap_or_else(|_| i.fileName.clone()),
            i.lineNumberStart,
        ),
        None => (Default::default(), 0),
    };
    ctx.emit_thread_data();
    ctx.emit(Op::CStr(file.as_str().into()));
    ctx.emit(I::I32Const(line));
    ctx.emit(I::LocalGet(base));
    ctx.emit(I::LocalGet(exponent));
    const PARAMS: &[VTy] = &[VTy::Ptr, VTy::Ptr, VTy::I32, VTy::F64, VTy::F64];
    ctx.emit(runtime_call("omc_invalid_root", PARAMS, None));
}

/// The multiplications of `real_int_pow`, in its order, for the base on the
/// stack. The function itself reports the error of a negative power of 0.
pub(super) fn emit_real_int_pow(ctx: &mut FnCtx, n: i32) {
    use we::Instruction as I;
    let (power, result) = (ctx.alloc_temp(WTy::F64), ctx.alloc_temp(WTy::F64));
    ctx.emit(I::LocalSet(power));
    if n < 0 {
        ctx.emit(I::LocalGet(power));
        ctx.emit(I::F64Const(0.0f64.into()));
        ctx.emit(I::F64Eq);
        emit_unlikely_if(ctx, we::BlockType::Empty);
        ctx.emit_thread_data();
        ctx.emit(I::LocalGet(power));
        ctx.emit(I::I32Const(n));
        const PARAMS: &[VTy] = &[VTy::Ptr, VTy::F64, VTy::I32];
        ctx.emit(runtime_call("real_int_pow", PARAMS, Some(VTy::F64)));
        ctx.emit(I::Drop);
        ctx.emit(I::End);
    }
    let bits = n.unsigned_abs();
    let first = bits.trailing_zeros();
    for bit in 0..u32::BITS - bits.leading_zeros() {
        if bit > 0 {
            ctx.emit(I::LocalGet(power));
            ctx.emit(I::LocalGet(power));
            ctx.emit(I::F64Mul);
            ctx.emit(I::LocalSet(power));
        }
        if bits >> bit & 1 != 0 {
            ctx.emit(I::LocalGet(power));
            if bit > first {
                ctx.emit(I::LocalGet(result));
                ctx.emit(I::F64Mul);
            }
            ctx.emit(I::LocalSet(result));
        }
    }
    if n <= 0 {
        ctx.emit(I::F64Const(1.0f64.into()));
    }
    if n != 0 {
        ctx.emit(I::LocalGet(result));
    }
    if n < 0 {
        ctx.emit(I::F64Div);
    }
}

/// The general power of `daeExpBinary`: `real_real_pow`, and an invalid root
/// for a result that is not finite.
pub(super) fn emit_real_pow(ctx: &mut FnCtx, e1: &DAE::Exp, e2: &DAE::Exp) -> Result<()> {
    use we::Instruction as I;
    let (base, exponent, r) = (
        ctx.alloc_temp(WTy::F64),
        ctx.alloc_temp(WTy::F64),
        ctx.alloc_temp(WTy::F64),
    );
    let a = compile_exp(ctx, e1)?;
    coerce(ctx, a, WTy::F64);
    ctx.emit(I::LocalSet(base));
    let b = compile_exp(ctx, e2)?;
    coerce(ctx, b, WTy::F64);
    ctx.emit(I::LocalSet(exponent));
    ctx.emit(I::LocalGet(base));
    ctx.emit(I::LocalGet(exponent));
    ctx.emit(runtime_call("real_real_pow", &[VTy::F64, VTy::F64], Some(VTy::F64)));
    ctx.emit(I::LocalTee(r));
    ctx.emit(I::LocalGet(r));
    ctx.emit(I::F64Sub);
    ctx.emit(I::F64Const(0.0f64.into()));
    ctx.emit(I::F64Ne);
    emit_unlikely_if(ctx, we::BlockType::Empty);
    ctx.emit(I::LocalGet(base));
    ctx.emit(I::LocalGet(exponent));
    emit_invalid_root(ctx);
    ctx.emit(I::End);
    ctx.emit(I::LocalGet(r));
    Ok(())
}

/// The `_event_*` functions (simulation/solver/model_help.h) of a math builtin
/// that makes events.
pub(super) fn emit_math_event(
    ctx: &mut FnCtx,
    name: &str,
    ops: &[&metamodelica::Ref<DAE::Exp>],
    idx: &DAE::Exp,
    result_wty: WTy,
) -> Result<SigTy> {
    use we::Instruction as I;
    let push_idx = |ctx: &mut FnCtx| -> Result<()> {
        let w = compile_exp(ctx, idx)?;
        coerce(ctx, w, WTy::I32);
        Ok(())
    };
    // The zero-crossing functions take the value as it is now.
    if ctx.sim()?.c_context == super::c_data::CContext::ZeroCrossings {
        return match name {
            "integer" | "floor" | "ceil" => {
                let w = compile_exp(ctx, ops[0])?;
                coerce(ctx, w, WTy::F64);
                ctx.emit(if name == "ceil" { I::F64Ceil } else { I::F64Floor });
                Ok(match name {
                    "integer" => {
                        ctx.emit(I::I32TruncSatF64S);
                        SigTy::Int
                    }
                    _ => SigTy::Real,
                })
            }
            // `<type>_mod(a, b)`, `modelica_div_integer(a, b).quot`, `trunc(a / b)`.
            "div" | "mod" => {
                let int = result_wty == WTy::I32;
                let wt = if int { WTy::I32 } else { WTy::F64 };
                let (ta, tb) = (ctx.alloc_temp(wt), ctx.alloc_temp(wt));
                for (op, t) in [(ops[0], ta), (ops[1], tb)] {
                    let w = compile_exp(ctx, op)?;
                    coerce(ctx, w, wt);
                    ctx.emit(I::LocalSet(t));
                }
                emit_div_mod_value(ctx, name, int, ta, tb);
                Ok(if int { SigTy::Int } else { SigTy::Real })
            }
            _ => Err("Codegen: not a math-event builtin"),
        };
    }
    match name {
        "integer" | "floor" | "ceil" => {
            let w = compile_exp(ctx, ops[0])?;
            coerce(ctx, w, WTy::F64);
            push_idx(ctx)?;
            ctx.emit(I::LocalGet(0));
            const PARAMS: &[VTy] = &[VTy::F64, VTy::I32, VTy::Ptr];
            Ok(match name {
                "integer" => {
                    ctx.emit(runtime_call("_event_integer", PARAMS, Some(VTy::I32)));
                    SigTy::Int
                }
                "floor" => {
                    ctx.emit(runtime_call("_event_floor", PARAMS, Some(VTy::F64)));
                    SigTy::Real
                }
                _ => {
                    ctx.emit(runtime_call("_event_ceil", PARAMS, Some(VTy::F64)));
                    SigTy::Real
                }
            })
        }
        "div" | "mod" => {
            let int = result_wty == WTy::I32;
            let wt = if int { WTy::I32 } else { WTy::F64 };
            for op in &ops[..2] {
                let w = compile_exp(ctx, op)?;
                coerce(ctx, w, wt);
            }
            push_idx(ctx)?;
            ctx.emit(I::LocalGet(0));
            ctx.emit_thread_data();
            const INT: &[VTy] = &[VTy::I32, VTy::I32, VTy::I32, VTy::Ptr, VTy::Ptr];
            const REAL: &[VTy] = &[VTy::F64, VTy::F64, VTy::I32, VTy::Ptr, VTy::Ptr];
            ctx.emit(match (name, int) {
                ("div", true) => runtime_call("_event_div_integer", INT, Some(VTy::I32)),
                ("div", false) => runtime_call("_event_div_real", REAL, Some(VTy::F64)),
                (_, true) => runtime_call("_event_mod_integer", INT, Some(VTy::I32)),
                (_, false) => runtime_call("_event_mod_real", REAL, Some(VTy::F64)),
            });
            Ok(if int { SigTy::Int } else { SigTy::Real })
        }
        _ => Err("Codegen: not a math-event builtin"),
    }
}

/// `omc_terminate(info, "%s", omc_string_data(msg))`.
pub(super) fn emit_terminate(ctx: &mut FnCtx, message: &DAE::Exp, source: &DAE::ElementSource) -> Result<()> {
    use we::Instruction as I;
    let msg = emit_string(ctx, message)?;
    let info = &source.info;
    let file = openmodelica_util::Testsuite::friendly(info.fileName.clone())?;
    ctx.emit(Op::CSymbol("omc_terminate"));
    ctx.emit(Op::PtrLoad(0));
    ctx.emit(Op::CStr(file.as_str().into()));
    for n in [
        info.lineNumberStart,
        info.columnNumberStart,
        info.lineNumberEnd,
        info.columnNumberEnd,
        info.isReadOnly as i32,
    ] {
        ctx.emit(I::I32Const(n));
    }
    ctx.emit(I::LocalGet(msg));
    ctx.emit(I::I32Const(c_layout::ptr_size() as i32));
    ctx.emit(I::I32Add);
    const PARAMS: &[VTy] = &[
        VTy::Ptr,
        VTy::Ptr,
        VTy::I32,
        VTy::I32,
        VTy::I32,
        VTy::I32,
        VTy::I32,
        VTy::Ptr,
    ];
    ctx.emit(runtime_call("omc_terminate_message", PARAMS, None));
    release_string(ctx, msg);
    Ok(())
}

/// What the C templates emit after the assignment of a `reinit`: the log line
/// and `needToIterate`. A slice has no value in the line.
pub(super) fn emit_reinit_note(ctx: &mut FnCtx, state: &DAE::ComponentRef) -> Result<()> {
    use we::Instruction as I;
    const NOT_LOWERED: &str = "Codegen: reinit of this variable is not lowered for a C model";
    let state_ref = metamodelica::Ref::new(state.clone());
    if only_index_subscripts(state) {
        let name = openmodelica_codegen_util::SimCodeCodegenUtil::crefStrNoUnderscore(state_ref.clone())?;
        ctx.emit(Op::CStr(
            format!("reinit {} = %g", name.replace('%', "%%")).as_str().into(),
        ));
        // `cref(stateVar)` of an array is its first element.
        let first = match super::c_arrays::sim_elements(state).and_then(|(elems, ..)| elems.into_iter().next()) {
            Some(first) => first,
            None => openmodelica_frontend_base::ComponentReference::crefArrayGetFirstCref(&state_ref)
                .map_err(|_| NOT_LOWERED)?,
        };
        match compile_sim_cref_read(ctx, &first)? {
            Some(WTy::F64) => {}
            _ => return Err("Codegen: reinit of a variable that is not a Real"),
        }
    } else {
        let name = openmodelica_frontend_dump::ComponentReferenceBasics::printComponentRefStr(&state_ref)?;
        ctx.emit(Op::CStr(format!("reinit {}", name.replace('%', "%%")).as_str().into()));
        ctx.emit(I::F64Const(0.0f64.into()));
    }
    ctx.emit(runtime_call("omc_reinit_message", &[VTy::Ptr, VTy::F64], None));
    ctx.emit_c_base(CRegion::Info)?;
    ctx.emit(I::I32Const(1));
    ctx.emit(I::I32Store(mem_arg(need_to_iterate(), 2)));
    Ok(())
}

fn only_index_subscripts(cr: &DAE::ComponentRef) -> bool {
    use DAE::ComponentRef as C;
    let (subs, rest) = match cr {
        C::CREF_IDENT { subscriptLst, .. } => (subscriptLst, None),
        C::CREF_QUAL {
            subscriptLst,
            componentRef,
            ..
        } => (subscriptLst, Some(componentRef)),
        _ => return true,
    };
    subs.iter().all(|s| matches!(&**s, DAE::Subscript::INDEX { .. })) && rest.is_none_or(|r| only_index_subscripts(r))
}

/// `discreteCall == 1`, the guard of a when-statement.
pub(super) fn emit_discrete_call(ctx: &mut FnCtx) -> Result<()> {
    info_field(ctx, discrete_call())?;
    ctx.emit(we::Instruction::I32Const(1));
    ctx.emit(we::Instruction::I32Eq);
    Ok(())
}

/// The `FUNCTION_CONTEXT` arm of `daeExpBinary` for a division whose operands
/// are on the stack.
pub(super) fn emit_function_division(ctx: &mut FnCtx, exp: &DAE::Exp, wty: WTy) -> Result<WTy> {
    let divisor = ctx.alloc_temp(wty);
    ctx.emit(we::Instruction::LocalSet(divisor));
    emit_error_check(ctx);
    emit_checked_divisor(ctx, divisor, wty, &format!("{} in function context", dumped_exp(exp)?));
    ctx.emit(we::Instruction::LocalGet(divisor));
    ctx.emit(match wty {
        WTy::F64 => we::Instruction::F64Div,
        WTy::I32 => we::Instruction::I32DivS,
    });
    Ok(wty)
}

/// `checkedDivisor`: a zero in local `divisor` raises "Division by zero".
fn emit_checked_divisor(ctx: &mut FnCtx, divisor: u32, wty: WTy, desc: &str) {
    use we::Instruction as I;
    ctx.emit(I::LocalGet(divisor));
    if wty == WTy::F64 {
        ctx.emit(I::F64Const(0.0f64.into()));
        ctx.emit(I::F64Eq);
    } else {
        ctx.emit(I::I32Eqz);
    }
    emit_unlikely_if(ctx, we::BlockType::Empty);
    ctx.emit_thread_data();
    ctx.emit(Op::CStr(desc.into()));
    ctx.emit(runtime_call("omc_division_by_zero", &[VTy::Ptr, VTy::Ptr], None));
    emit_error_check(ctx);
    ctx.emit(I::End);
}

/// `div(a, b)` and `mod(a, b)` without an event, as `daeExpCall` emits them.
pub(super) fn emit_div_mod(
    ctx: &mut FnCtx,
    name: &str,
    argv: &[&metamodelica::Ref<DAE::Exp>],
    int: bool,
    desc: &str,
) -> Result<SigTy> {
    use we::Instruction as I;
    let wt = if int { WTy::I32 } else { WTy::F64 };
    let (ta, tb) = (ctx.alloc_temp(wt), ctx.alloc_temp(wt));
    let a = compile_exp(ctx, argv[0])?;
    coerce(ctx, a, wt);
    ctx.emit(I::LocalSet(ta));
    let b = compile_exp(ctx, argv[1])?;
    coerce(ctx, b, wt);
    ctx.emit(I::LocalSet(tb));
    emit_checked_divisor(ctx, tb, wt, desc);
    emit_div_mod_value(ctx, name, int, ta, tb);
    Ok(if int { SigTy::Int } else { SigTy::Real })
}

/// Where the static data of a variable is: the value type, and the offsets in
/// the array of static data (`modelData->realVarsData`, ...) of its name, of
/// the data of its start value and of `time_unvarying`.
struct StaticData {
    wty: WTy,
    /// `real`, `integer` or `boolean`.
    short: &'static str,
    /// The offset of the entry in the array.
    element: u32,
    info: u32,
    name: u32,
    start: u32,
    /// The offset of `attribute.start`, the element of an array without
    /// scalarization, and the bytes of a value.
    start_array: u32,
    elem: Option<u32>,
    /// A local with the element, for an index only known at runtime.
    elem_at: Option<u32>,
    stride: u32,
    time_unvarying: u32,
    /// The bytes of an entry of the static data.
    size: u32,
}

/// The address of the start value, from the array of static data on the
/// stack. An element `k` is `start.data[k]`, or `start.data[0]` if the start
/// attribute holds one value for all elements (`crefToCStr`).
fn emit_start_addr(ctx: &mut FnCtx, sd: &StaticData) {
    use we::Instruction as I;
    let k = match (sd.elem_at, sd.elem) {
        (Some(l), _) => I::LocalGet(l),
        (None, Some(k)) => I::I32Const(k as i32),
        (None, None) => {
            ctx.emit(Op::PtrLoad(sd.start));
            return;
        }
    };
    let array = ctx.alloc_temp(VTy::Ptr);
    ctx.emit(I::LocalSet(array));
    ctx.emit(I::LocalGet(array));
    ctx.emit(Op::PtrLoad(sd.start));
    ctx.emit(I::LocalGet(array));
    ctx.emit(I::I32Const(sd.start_array as i32));
    ctx.emit(I::I32Add);
    ctx.emit(super::c_arrays::call(
        "omc_array_nr_of_elements_p",
        &[super::c_arrays::A::P],
        Some(super::c_arrays::A::I),
    ));
    ctx.emit(I::I32Const(1));
    ctx.emit(I::I32Ne);
    ctx.emit(k);
    ctx.emit(I::I32Mul);
    ctx.emit(Op::PtrIndex(sd.stride));
}

/// The start attribute of the array variable `cref`: the `base_array_t` in its
/// static data.
pub(crate) fn emit_start_array(ctx: &mut FnCtx, cref: &DAE::ComponentRef) -> Result<u32> {
    let sd = emit_static_data(ctx, cref)?;
    ctx.emit(we::Instruction::I32Const(sd.start_array as i32));
    ctx.emit(we::Instruction::I32Add);
    let l = ctx.alloc_temp(VTy::Ptr);
    ctx.emit(we::Instruction::LocalSet(l));
    Ok(l)
}

/// The static data of the variable `cref`; pushes the array it is in.
fn emit_static_data(ctx: &mut FnCtx, cref: &DAE::ComponentRef) -> Result<StaticData> {
    const NOT_LOWERED: &str = "Codegen: static data of this variable is not lowered for a C model";
    let c = ctx.sim()?.c_data.clone();
    // An element of an array of runtime size: the element at runtime.
    let mut elem_at = None;
    let key = match sim_var_key(ctx.sim()?, cref) {
        Ok(key) if c.keys.contains_key(&key) || c.keys.is_empty() => key,
        found => {
            let array = super::sim_keys::array_ref_of(cref)?.and_then(|(base, subs)| {
                let group = ctx.sim().ok()?.array_groups.get(&base).cloned()?;
                (group.dims.len() == subs.len() && (c.keys.is_empty() || c.keys.contains_key(&base)))
                    .then_some((base, subs, group))
            });
            match array {
                None => found.inspect_err(|_| {
                    note_decline(|| {
                        let shown = openmodelica_frontend_dump::ComponentReferenceBasics::printComponentRefStr(
                            &metamodelica::Ref::new(cref.clone()),
                        );
                        format!("static data of {}", shown.map(|s| s.to_string()).unwrap_or_default())
                    })
                })?,
                Some((base, subs, group)) => {
                    let l = ctx.alloc_temp(WTy::I32);
                    super::sim_access::emit_sim_flat_index(ctx, &group.dims, &subs)?;
                    ctx.emit(we::Instruction::LocalSet(l));
                    // Without resizable arrays the start values of all elements are in
                    // the static data of the first one, as in C. Scalarized, every
                    // element has its own static data.
                    if c.keys.is_empty() {
                        let (region, rel) = c.resolve(plain_off(group.base_off)?)?;
                        if c.entries.is_empty() {
                            let sd = static_data_at(ctx, group.wty, region, None, rel, None)?;
                            ctx.emit(we::Instruction::LocalGet(l));
                            ctx.emit(Op::PtrIndex(sd.size));
                            return Ok(sd);
                        }
                        return static_data_at(ctx, group.wty, region, None, rel, Some(l));
                    }
                    elem_at = Some(l);
                    base
                }
            }
        }
    };
    // The entry and element from the key, or else the byte offset in the region.
    let (wty, region, located, rel) = match c.keys.get(&key) {
        Some(&(region, entry, elem)) => {
            let wty = match region {
                CRegion::RealVars | CRegion::RealParameter => WTy::F64,
                _ => WTy::I32,
            };
            (wty, region, Some((entry, elem)), 0)
        }
        None => {
            let Some(slot) = ctx.sim()?.vars.get(&key) else {
                note_decline(|| format!("static data of {key}"));
                return Err(NOT_LOWERED);
            };
            if slot.heap || slot.negate != Neg::None {
                note_decline(|| format!("static data of {key}"));
                return Err(NOT_LOWERED);
            }
            let (region, rel) = c.resolve(plain_off(slot.off)?)?;
            (slot.wty, region, None, rel)
        }
    };
    static_data_at(ctx, wty, region, located, rel, elem_at)
}

/// The static data of the slot `off` of a variable of type `wty`; pushes the
/// array it is in.
fn emit_static_data_of_slot(ctx: &mut FnCtx, off: SimOff, wty: WTy) -> Result<StaticData> {
    let (region, rel) = ctx.sim()?.c_data.clone().resolve(plain_off(off)?)?;
    static_data_at(ctx, wty, region, None, rel, None)
}

fn static_data_at(
    ctx: &mut FnCtx,
    wty: WTy,
    region: CRegion,
    located: Option<(u32, Option<u32>)>,
    rel: u32,
    elem_at: Option<u32>,
) -> Result<StaticData> {
    use super::c_data::abi::{DATA, MODEL_DATA, STATIC_BOOLEAN_DATA, STATIC_INTEGER_DATA, STATIC_REAL_DATA};
    const NOT_LOWERED: &str = "Codegen: static data of this variable is not lowered for a C model";
    let c = ctx.sim()?.c_data.clone();
    // (size, name, start, start data, time_unvarying, bytes of a value)
    let real = (
        c_size::<STATIC_REAL_DATA>(),
        c_offset!(STATIC_REAL_DATA, info.name),
        c_offset!(STATIC_REAL_DATA, attribute.start),
        c_offset!(STATIC_REAL_DATA, attribute.start.data),
        c_offset!(STATIC_REAL_DATA, time_unvarying),
        8,
    );
    let integer = (
        c_size::<STATIC_INTEGER_DATA>(),
        c_offset!(STATIC_INTEGER_DATA, info.name),
        c_offset!(STATIC_INTEGER_DATA, attribute.start),
        c_offset!(STATIC_INTEGER_DATA, attribute.start.data),
        c_offset!(STATIC_INTEGER_DATA, time_unvarying),
        4,
    );
    let boolean = (
        c_size::<STATIC_BOOLEAN_DATA>(),
        c_offset!(STATIC_BOOLEAN_DATA, info.name),
        c_offset!(STATIC_BOOLEAN_DATA, attribute.start),
        c_offset!(STATIC_BOOLEAN_DATA, attribute.start.data),
        c_offset!(STATIC_BOOLEAN_DATA, time_unvarying),
        4,
    );
    // The value at the last event has the static data of its variable.
    let region = match region {
        CRegion::RealVarsPre => CRegion::RealVars,
        CRegion::IntegerVarsPre => CRegion::IntegerVars,
        CRegion::BooleanVarsPre => CRegion::BooleanVars,
        other => other,
    };
    let info = match region {
        CRegion::RealVars | CRegion::RealParameter => c_offset!(STATIC_REAL_DATA, info),
        CRegion::IntegerVars | CRegion::IntegerParameter => c_offset!(STATIC_INTEGER_DATA, info),
        _ => c_offset!(STATIC_BOOLEAN_DATA, info),
    };
    let (array, short, (size, name, start_array, start, time_unvarying, stride)) = match region {
        CRegion::RealVars => (c_offset!(MODEL_DATA, realVarsData), "real", real),
        CRegion::RealParameter => (c_offset!(MODEL_DATA, realParameterData), "real", real),
        CRegion::IntegerVars => (c_offset!(MODEL_DATA, integerVarsData), "integer", integer),
        CRegion::IntegerParameter => (c_offset!(MODEL_DATA, integerParameterData), "integer", integer),
        CRegion::BooleanVars => (c_offset!(MODEL_DATA, booleanVarsData), "boolean", boolean),
        CRegion::BooleanParameter => (c_offset!(MODEL_DATA, booleanParameterData), "boolean", boolean),
        other => {
            note_decline(|| format!("static data in region {other:?}"));
            return Err(NOT_LOWERED);
        }
    };
    ctx.emit(we::Instruction::LocalGet(0));
    ctx.emit(Op::PtrLoad(c_offset!(DATA, modelData) as u32));
    ctx.emit(Op::PtrLoad(array as u32));
    let (entry, elem) = located.unwrap_or_else(|| {
        let pos = rel / stride;
        c.entries.get(&(region, pos)).copied().unwrap_or((pos, None))
    });
    let element = entry * size as u32;
    Ok(StaticData {
        wty,
        short,
        element,
        info: element + info as u32,
        name: element + name as u32,
        start: element + start as u32,
        start_array: element + start_array as u32,
        elem,
        elem_at,
        stride,
        time_unvarying: element + time_unvarying as u32,
        size: size as u32,
    })
}

/// The address of `attribute.start`, an array, in the static data of the
/// variable `key` at slot `off`, in a new local; `None` for an element of a
/// variable that is not scalarized.
pub(crate) fn emit_slot_start_attr(ctx: &mut FnCtx, key: &str, off: SimOff, wty: WTy) -> Result<Option<u32>> {
    let located = ctx.sim()?.c_data.keys.get(key).copied();
    let sd = match located {
        Some((region, entry, elem)) => static_data_at(ctx, wty, region, Some((entry, elem)), 0, None)?,
        None => emit_static_data_of_slot(ctx, off, wty)?,
    };
    if sd.elem.is_some() {
        ctx.emit(we::Instruction::Drop);
        return Ok(None);
    }
    ctx.emit(we::Instruction::I32Const(sd.start_array as i32));
    ctx.emit(we::Instruction::I32Add);
    let l = ctx.alloc_temp(VTy::Ptr);
    ctx.emit(we::Instruction::LocalSet(l));
    Ok(Some(l))
}

/// The address of `attribute.start.data` in the static data of the slot `off`,
/// in a new local, and the bytes of an entry of the static data; `None` for an
/// element of a variable that is not scalarized.
pub(crate) fn emit_slot_start_field(ctx: &mut FnCtx, off: SimOff, wty: WTy) -> Result<Option<(u32, u32)>> {
    let sd = emit_static_data_of_slot(ctx, off, wty)?;
    if sd.elem.is_some() {
        ctx.emit(we::Instruction::Drop);
        return Ok(None);
    }
    ctx.emit(we::Instruction::I32Const(sd.start as i32));
    ctx.emit(we::Instruction::I32Add);
    let l = ctx.alloc_temp(VTy::Ptr);
    ctx.emit(we::Instruction::LocalSet(l));
    Ok(Some((l, sd.size)))
}

/// `functionInitialStateSets` for state set `i`, with `data` in local 0, the
/// `STATE_SET_DATA` array in local 2 and `nStateSets` in local 3.
pub(crate) fn emit_state_set(
    ctx: &mut FnCtx,
    i: u32,
    set: &openmodelica_simcode_types::SimCode::StateSet,
    prefix: &str,
) -> Result<()> {
    use super::c_arrays::{A, call};
    use super::c_data::abi::{STATE_SET_DATA as S, VAR_INFO, modelica_integer, modelica_real};
    use core::mem::size_of;
    use we::Instruction as I;
    let at = i * c_size::<S>() as u32;
    let field = |f: usize| at + f as u32;
    let (nc, ns) = (set.nCandidates, set.nStates);
    for (off, v) in [
        (c_offset!(S, nCandidates), nc),
        (c_offset!(S, nStates), ns),
        (c_offset!(S, nDummyStates), nc - ns),
        (c_offset!(S, jacobianIndex), set.jacobianMatrix.jacobianIndex),
    ] {
        ctx.emit(I::LocalGet(2));
        ctx.emit(I::I32Const(v));
        ctx.emit(I::I32Store(mem_arg(field(off), 2)));
    }
    let calloc = |ctx: &mut FnCtx, off: usize, n: i32, size: usize| {
        ctx.emit(I::LocalGet(2));
        ctx.emit(Op::CSize(n.max(0) as u32));
        ctx.emit(Op::CSize(size as u32));
        ctx.emit(call("calloc", &[A::P, A::P], Some(A::P)));
        ctx.emit(Op::PtrStore(field(off)));
    };
    let var_info = |ctx: &mut FnCtx, cref: &DAE::ComponentRef| -> Result<()> {
        let sd = emit_static_data(ctx, cref)?;
        ctx.emit(I::I32Const(sd.info as i32));
        ctx.emit(I::I32Add);
        Ok(())
    };
    for (off, n, crefs) in [
        (c_offset!(S, states), ns, &set.states),
        (c_offset!(S, statescandidates), nc, &set.statescandidates),
    ] {
        calloc(ctx, off, n, c_size::<VAR_INFO>());
        for (k, cref) in (&**crefs).into_iter().enumerate() {
            ctx.emit(I::LocalGet(2));
            ctx.emit(Op::PtrLoad(field(off)));
            var_info(ctx, cref)?;
            ctx.emit(Op::PtrStore(c_layout::ptr_size() * k as u32));
        }
    }
    ctx.emit(I::LocalGet(2));
    var_info(ctx, &set.crA)?;
    ctx.emit(Op::PtrStore(field(c_offset!(S, A))));
    calloc(ctx, c_offset!(S, rowPivot), nc - ns, size_of::<modelica_integer>());
    calloc(ctx, c_offset!(S, colPivot), nc, size_of::<modelica_integer>());
    calloc(ctx, c_offset!(S, J), nc * (nc - ns), size_of::<modelica_real>());
    let name = &set.jacobianMatrix.matrixName;
    for (off, f, n) in [
        (
            c_offset!(S, analyticalJacobianColumn),
            format!("{prefix}_functionJac{name}_column"),
            4,
        ),
        (
            c_offset!(S, initialAnalyticalJacobian),
            format!("{prefix}_initialAnalyticJacobian{name}"),
            3,
        ),
    ] {
        ctx.emit(I::LocalGet(2));
        ctx.emit(Op::CFnAddr(Arc::new(CFn {
            name: f.into(),
            params: vec![VTy::Ptr; n].into(),
            result: Some(VTy::I32),
            agg: None,
        })));
        ctx.emit(Op::PtrStore(field(off)));
    }
    Ok(())
}

/// `functionRemovedInitialEquationsBody` of a residual: `res = exp`, and
/// `return 1` with a message when `fabs(res) > 1e-5`.
pub(crate) fn emit_removed_residual(ctx: &mut FnCtx, exp: &DAE::Exp) -> Result<()> {
    use we::Instruction as I;
    let res = ctx.alloc_temp(WTy::F64);
    let w = compile_exp(ctx, exp)?;
    coerce(ctx, w, WTy::F64);
    ctx.emit(I::LocalSet(res));
    ctx.emit(I::LocalGet(res));
    ctx.emit(I::F64Abs);
    ctx.emit(I::F64Const(1e-5f64.into()));
    ctx.emit(I::F64Gt);
    ctx.emit(I::If(we::BlockType::Empty));
    ctx.emit(I::LocalGet(res));
    ctx.emit(Op::CStr(dumped_exp(exp)?.as_str().into()));
    ctx.emit(runtime_call(
        "omc_inconsistent_initial_equation",
        &[VTy::F64, VTy::Ptr],
        None,
    ));
    ctx.emit(I::I32Const(1));
    ctx.emit(I::Return);
    ctx.emit(I::End);
    Ok(())
}

/// The functions of `functionInput` for scalar inputs `crefs`: the body of
/// `input_function`, `input_function_init`, `input_function_updateStartValues`
/// or `inputNames` (`what` 0 to 3).
/// An input of `functionInput`, or element `k` of an array input of `count`
/// elements, which has its name of its own.
pub(crate) struct Input {
    pub(crate) cref: metamodelica::Ref<DAE::ComponentRef>,
    pub(crate) k: u32,
    pub(crate) count: u32,
    pub(crate) name: Option<String>,
}

pub(crate) fn emit_inputs(ctx: &mut FnCtx, inputs_of: &[Input], what: u32) -> Result<()> {
    use super::c_arrays::{A, call};
    use super::c_data::abi::{DATA, SIMULATION_INFO};
    use we::Instruction as I;
    let inputs = ctx.alloc_temp(VTy::Ptr);
    if what != 3 {
        ctx.emit(I::LocalGet(0));
        ctx.emit(Op::PtrLoad(c_offset!(DATA, simulationInfo) as u32));
        ctx.emit(Op::PtrLoad(c_offset!(SIMULATION_INFO, inputVars) as u32));
        ctx.emit(I::LocalSet(inputs));
    }
    for (i, input) in inputs_of.iter().enumerate() {
        let cref = &input.cref;
        let at = 8 * i as u32;
        match what {
            // `cref = inputVars[i]`.
            0 => {
                let value = ctx.alloc_temp(WTy::F64);
                ctx.emit(I::LocalGet(inputs));
                ctx.emit(I::F64Load(mem_arg(at, 3)));
                ctx.emit(I::LocalSet(value));
                let rhs = RhsSource::Temp {
                    local: value,
                    wty: WTy::F64,
                };
                if !compile_sim_cref_assign(ctx, cref, rhs)? {
                    return Err("Codegen: input is not a model variable");
                }
            }
            // `inputVars[i] = <t>_get(start, 0)`.
            1 => {
                ctx.emit(I::LocalGet(inputs));
                let w = emit_start_read(ctx, cref)?;
                coerce(ctx, w, WTy::F64);
                ctx.emit(I::F64Store(mem_arg(at, 3)));
            }
            // `<t>_array_ensure_size(&start, count); put_<t>_element(inputVars[i], k, &start)`.
            2 => {
                let sd = emit_static_data(ctx, cref)?;
                let start = ctx.alloc_temp(VTy::Ptr);
                ctx.emit(I::I32Const(sd.start_array as i32));
                ctx.emit(I::I32Add);
                ctx.emit(I::LocalSet(start));
                if input.k == 0 {
                    ctx.emit(I::LocalGet(start));
                    ctx.emit(I::I32Const(input.count as i32));
                    ctx.emit(call(format!("{}_array_ensure_size", sd.short), &[A::P, A::I], None));
                }
                ctx.emit(I::LocalGet(inputs));
                ctx.emit(I::F64Load(mem_arg(at, 3)));
                let value = match sd.short {
                    "real" => A::F,
                    _ => {
                        ctx.emit(I::I32TruncSatF64S);
                        A::I
                    }
                };
                ctx.emit(I::I32Const(input.k as i32));
                ctx.emit(I::LocalGet(start));
                ctx.emit(call(format!("put_{}_element", sd.short), &[value, A::I, A::P], None));
            }
            _ if input.name.is_some() => {
                ctx.emit(I::LocalGet(1));
                ctx.emit(Op::CStr(input.name.as_deref().unwrap_or_default().into()));
                ctx.emit(Op::PtrStore(super::c_layout::ptr_size() * i as u32));
            }
            // `names[i] = <t>VarsData[index].info.name`.
            _ => {
                ctx.emit(I::LocalGet(1));
                let sd = emit_static_data(ctx, cref)?;
                ctx.emit(Op::PtrLoad(sd.name));
                ctx.emit(Op::PtrStore(super::c_layout::ptr_size() * i as u32));
            }
        }
    }
    Ok(())
}

/// `names[i] = <t>VarsData[index].info.name` for each of `crefs`, the second
/// parameter being `names`.
pub(crate) fn emit_var_names(ctx: &mut FnCtx, crefs: &[metamodelica::Ref<DAE::ComponentRef>]) -> Result<()> {
    use we::Instruction as I;
    for (i, cref) in crefs.iter().enumerate() {
        ctx.emit(I::LocalGet(1));
        let sd = emit_static_data(ctx, cref)?;
        ctx.emit(Op::PtrLoad(sd.name));
        ctx.emit(Op::PtrStore(super::c_layout::ptr_size() * i as u32));
    }
    Ok(())
}

/// `simulationInfo-><array>[i] = cref` for each of `crefs` when `to_array`, else
/// `cref = simulationInfo-><array>[i]`; `array` is the field's offset.
pub(crate) fn emit_var_array(
    ctx: &mut FnCtx,
    crefs: &[metamodelica::Ref<DAE::ComponentRef>],
    array: u32,
    to_array: bool,
) -> Result<()> {
    use super::c_data::abi::DATA;
    use we::Instruction as I;
    for (i, cref) in crefs.iter().enumerate() {
        let at = 8 * i as u32;
        ctx.emit(I::LocalGet(0));
        ctx.emit(Op::PtrLoad(c_offset!(DATA, simulationInfo) as u32));
        ctx.emit(Op::PtrLoad(array));
        if to_array {
            emit_real(
                ctx,
                &DAE::Exp::CREF {
                    componentRef: cref.clone(),
                    ty: metamodelica::Ref::new(DAE::Type::T_REAL {
                        varLst: List::default(),
                    }),
                },
            )?;
            ctx.emit(I::F64Store(mem_arg(at, 3)));
        } else {
            let value = ctx.alloc_temp(WTy::F64);
            ctx.emit(I::F64Load(mem_arg(at, 3)));
            ctx.emit(I::LocalSet(value));
            let rhs = RhsSource::Temp {
                local: value,
                wty: WTy::F64,
            };
            if !compile_sim_cref_assign(ctx, cref, rhs)? {
                return Err("Codegen: a data reconciliation variable is not a model variable");
            }
        }
    }
    Ok(())
}

/// Push `exp` as a Real.
pub(crate) fn emit_real(ctx: &mut FnCtx, exp: &DAE::Exp) -> Result<()> {
    let w = compile_exp(ctx, exp)?;
    coerce(ctx, w, WTy::F64);
    Ok(())
}

/// The inputs part of `pickUpBoundsForInputsInOptimization(data, min, max,
/// nominal, useNominal, name, start, startTimeOpt)`: each `(cref, parameter,
/// index)` is a Real input.
pub(crate) fn emit_input_bounds(
    ctx: &mut FnCtx,
    inputs: &[(metamodelica::Ref<DAE::ComponentRef>, bool, i64)],
) -> Result<()> {
    use super::c_data::abi::{DATA, STATIC_REAL_DATA};
    use we::Instruction as I;
    const VAR_TYPE_REAL: i32 = 1;
    const VAR_KIND_VARIABLE: i32 = 2;
    const VAR_KIND_PARAMETER: i32 = 3;
    for (i, (cref, param, index)) in inputs.iter().enumerate() {
        let kind = if *param { VAR_KIND_PARAMETER } else { VAR_KIND_VARIABLE };
        let at = 8 * i as u32;
        for (out, f, typed) in [
            (6, "getStartFromScalarIdx", true),
            (1, "getMinFromScalarIdx", true),
            (2, "getMaxFromScalarIdx", true),
            (3, "getPositiveNominalFromScalarIdx", false),
        ] {
            ctx.emit(I::LocalGet(out));
            ctx.emit(I::LocalGet(0));
            ctx.emit(Op::PtrLoad(c_offset!(DATA, simulationInfo) as u32));
            ctx.emit(I::LocalGet(0));
            ctx.emit(Op::PtrLoad(c_offset!(DATA, modelData) as u32));
            let mut params = vec![VTy::Ptr, VTy::Ptr];
            if typed {
                ctx.emit(I::I32Const(VAR_TYPE_REAL));
                params.push(VTy::I32);
            }
            ctx.emit(I::I32Const(kind));
            ctx.emit(Op::CLong(*index as i32));
            params.extend([VTy::I32, VTy::Ptr]);
            ctx.emit(Op::CCall(Arc::new(CFn {
                name: f.into(),
                params: params.into(),
                result: Some(VTy::F64),
                agg: None,
            })));
            ctx.emit(I::F64Store(mem_arg(at, 3)));
        }
        ctx.emit(I::LocalGet(4));
        let sd = emit_static_data(ctx, cref)?;
        ctx.emit(I::I32Load(mem_arg(
            sd.element + c_offset!(STATIC_REAL_DATA, attribute.useNominal) as u32,
            2,
        )));
        ctx.emit(I::I32Store(mem_arg(4 * i as u32, 2)));
        ctx.emit(I::LocalGet(5));
        let sd = emit_static_data(ctx, cref)?;
        ctx.emit(Op::PtrLoad(sd.name));
        ctx.emit(Op::PtrStore(super::c_layout::ptr_size() * i as u32));
    }
    Ok(())
}

/// `$START.cref := rhs` of `equationSimpleAssign`: the start value, the
/// variable, and the log line.
pub(super) fn emit_start_assign(ctx: &mut FnCtx, cref: &DAE::ComponentRef, rhs: RhsSource) -> Result<bool> {
    use we::Instruction as I;
    let sd = emit_static_data(ctx, cref)?;
    let (wty, name) = (sd.wty, sd.name);
    let array = ctx.alloc_temp(VTy::Ptr);
    ctx.emit(I::LocalSet(array));
    let w = rhs.push(ctx)?;
    coerce(ctx, w, wty);
    let value = ctx.alloc_temp(wty);
    ctx.emit(I::LocalSet(value));
    ctx.emit(I::LocalGet(array));
    emit_start_addr(ctx, &sd);
    ctx.emit(I::LocalGet(value));
    ctx.emit(match wty {
        WTy::F64 => I::F64Store(mem_arg(0, 3)),
        _ => I::I32Store(mem_arg(0, 2)),
    });
    if !compile_sim_cref_assign(ctx, cref, RhsSource::Temp { local: value, wty })? {
        return Err("Codegen: start value of a variable that is not assigned");
    }
    ctx.emit(I::LocalGet(array));
    ctx.emit(Op::PtrLoad(name));
    ctx.emit(I::LocalGet(value));
    ctx.emit(match wty {
        WTy::F64 => runtime_call("omc_start_message_real", &[VTy::Ptr, VTy::F64], None),
        _ => runtime_call("omc_start_message_integer", &[VTy::Ptr, VTy::I32], None),
    });
    Ok(true)
}

/// The value of `$START.cref`.
pub(super) fn emit_start_read(ctx: &mut FnCtx, cref: &DAE::ComponentRef) -> Result<WTy> {
    use we::Instruction as I;
    let sd = emit_static_data(ctx, cref)?;
    let wty = sd.wty;
    emit_start_addr(ctx, &sd);
    ctx.emit(match wty {
        WTy::F64 => I::F64Load(mem_arg(0, 3)),
        _ => I::I32Load(mem_arg(0, 2)),
    });
    Ok(wty)
}

/// The `DIVISION` macro (util/division.h) of the contexts other than the
/// simulation context, with `a` and `b` on the stack.
pub(super) fn emit_division(ctx: &mut FnCtx, e2: &DAE::Exp) -> Result<WTy> {
    emit_division_msg(ctx, dumped_exp(e2)?.as_str())
}

/// [`emit_division`] with the message `msg`.
pub(super) fn emit_division_msg(ctx: &mut FnCtx, msg: &str) -> Result<WTy> {
    use we::Instruction as I;
    let (ta, tb) = (ctx.alloc_temp(WTy::F64), ctx.alloc_temp(WTy::F64));
    ctx.emit(I::LocalSet(tb));
    ctx.emit(I::LocalSet(ta));
    ctx.emit(I::LocalGet(ta));
    ctx.emit(I::LocalGet(tb));
    ctx.emit(I::F64Const(0.0f64.into()));
    ctx.emit(I::F64Eq);
    emit_unlikely_if(ctx, we::BlockType::Result(we::ValType::F64));
    let (file, line) = match &ctx.src_loc {
        Some(i) => (
            openmodelica_util::Testsuite::friendly(i.fileName.clone()).unwrap_or_else(|_| i.fileName.clone()),
            i.lineNumberStart,
        ),
        None => (Default::default(), 0),
    };
    ctx.emit_thread_data();
    ctx.emit(I::LocalGet(tb));
    ctx.emit(Op::CStr(msg.into()));
    emit_sim_time(ctx)?;
    ctx.emit(Op::CStr(file.as_str().into()));
    ctx.emit(Op::CLong(line));
    // `noThrowDivZero ? 1 : 0`.
    info_field(ctx, no_throw_div_zero())?;
    ctx.emit(I::I32Const(0));
    ctx.emit(I::I32Ne);
    let long = match crate::Codegen::lower::c_layout::long_size() {
        8 => VTy::Ptr,
        _ => VTy::I32,
    };
    ctx.emit(Op::CCall(Arc::new(CFn {
        name: "division_error_time".into(),
        params: vec![VTy::Ptr, VTy::F64, VTy::Ptr, VTy::F64, VTy::Ptr, long, VTy::I32].into(),
        result: Some(VTy::F64),
        agg: None,
    })));
    ctx.emit(I::Else);
    ctx.emit(I::LocalGet(tb));
    ctx.emit(I::End);
    ctx.emit(I::F64Div);
    Ok(WTy::F64)
}

/// A relation in a zero-crossing function: `relationhysteresisZC`
/// (simulation/solver/model_help.h) for Reals, the stored value for a time
/// event.
pub(super) fn emit_relation_zc(
    ctx: &mut FnCtx,
    e1: &metamodelica::Ref<DAE::Exp>,
    op: &DAE::Operator,
    e2: &metamodelica::Ref<DAE::Exp>,
    index: i32,
    dyn_index: Option<u32>,
    time_event: bool,
) -> Result<WTy> {
    use super::c_data::mark_relations_outside;
    use DAE::Operator as O;
    use we::Instruction as I;
    let (cmp, zc) = match op {
        O::LESS { .. } => (I::F64Lt, "LessZC"),
        O::LESSEQ { .. } => (I::F64Le, "LessEqZC"),
        O::GREATER { .. } => (I::F64Gt, "GreaterZC"),
        O::GREATEREQ { .. } => (I::F64Ge, "GreaterEqZC"),
        _ => return compile_relation_fresh(ctx, e1, op, e2),
    };
    let addr = |ctx: &mut FnCtx, region: CRegion| emit_relation_addr(ctx, region, index, dyn_index);
    if time_event {
        let at = addr(ctx, CRegion::StoredRelations)?;
        ctx.emit(I::I32Load(at));
        return Ok(WTy::I32);
    }
    if !relation_is_real(op)? {
        return compile_relation_fresh(ctx, e1, op, e2);
    }
    let zc = Arc::new(CFn::runtime(zc, ZC_PARAMS, Some(VTy::I32)));
    let (a, b, n1, n2) = (
        ctx.alloc_temp(WTy::F64),
        ctx.alloc_temp(WTy::F64),
        ctx.alloc_temp(WTy::F64),
        ctx.alloc_temp(WTy::F64),
    );
    let (direction, mark, res) = (
        ctx.alloc_temp(WTy::I32),
        ctx.alloc_temp(WTy::I32),
        ctx.alloc_temp(WTy::I32),
    );
    for (e, t) in [(e1, n1), (e2, n2)] {
        let w = compile_exp(ctx, &relation_nominal(e))?;
        coerce(ctx, w, WTy::F64);
        ctx.emit(I::LocalSet(t));
    }
    for (e, t) in [(e1, a), (e2, b)] {
        let w = compile_exp(ctx, e)?;
        coerce(ctx, w, WTy::F64);
        ctx.emit(I::LocalSet(t));
    }
    let at = addr(ctx, CRegion::StoredRelations)?;
    ctx.emit(I::I32Load(at));
    ctx.emit(I::LocalSet(direction));
    info_field(ctx, mark_relations_outside())?;
    ctx.emit(I::I32Const(0));
    ctx.emit(I::I32Ne);
    ctx.emit(I::LocalSet(mark));
    let banded = |ctx: &mut FnCtx| {
        for t in [a, b, n1, n2] {
            ctx.emit(I::LocalGet(t));
        }
    };
    // mark && relationsSettled[index] == direction && a == b
    ctx.emit(I::LocalGet(mark));
    let at = addr(ctx, CRegion::RelationsSettled)?;
    ctx.emit(I::I32Load(at));
    ctx.emit(I::LocalGet(direction));
    ctx.emit(I::I32Eq);
    ctx.emit(I::I32And);
    ctx.emit(I::LocalGet(a));
    ctx.emit(I::LocalGet(b));
    ctx.emit(I::F64Eq);
    ctx.emit(I::I32And);
    ctx.emit(I::If(we::BlockType::Empty));
    ctx.emit(I::LocalGet(a));
    ctx.emit(I::LocalGet(b));
    ctx.emit(cmp);
    ctx.emit(I::LocalSet(res));
    ctx.emit(I::Else);
    banded(ctx);
    ctx.emit(I::LocalGet(direction));
    ctx.emit(Op::CCall(zc.clone()));
    ctx.emit(I::LocalSet(res));
    ctx.emit(I::End);
    // if (mark && op_zc(..., !direction) == direction) relationsOutside[index] = direction;
    ctx.emit(I::LocalGet(mark));
    ctx.emit(I::If(we::BlockType::Empty));
    banded(ctx);
    ctx.emit(I::LocalGet(direction));
    ctx.emit(I::I32Eqz);
    ctx.emit(Op::CCall(zc));
    ctx.emit(I::LocalGet(direction));
    ctx.emit(I::I32Eq);
    ctx.emit(I::If(we::BlockType::Empty));
    let at = addr(ctx, CRegion::RelationsOutside)?;
    ctx.emit(I::LocalGet(direction));
    ctx.emit(I::I32Store(at));
    ctx.emit(I::End);
    ctx.emit(I::End);
    ctx.emit(I::LocalGet(res));
    Ok(WTy::I32)
}

/// `<type>ParameterData[i].time_unvarying = 1` (or `VarsData`) for the
/// variable `cref`.
pub(crate) fn emit_time_unvarying(ctx: &mut FnCtx, cref: &DAE::ComponentRef) -> Result<()> {
    let data = emit_static_data(ctx, cref)?;
    ctx.emit(we::Instruction::I32Const(1));
    ctx.emit(we::Instruction::I32Store(mem_arg(data.time_unvarying, 2)));
    Ok(())
}

/// For a scalar Real variable or parameter `cref`: whether it is a parameter,
/// and its index in `realVars` or `realParameter`.
pub(crate) fn real_position(sim: &SimCtx, cref: &DAE::ComponentRef) -> Option<(bool, u32)> {
    let slot = sim.vars.get(&sim_var_key(sim, cref).ok()?)?;
    if slot.heap || slot.negate != Neg::None || slot.wty != WTy::F64 {
        return None;
    }
    match sim.c_data.resolve(plain_off(slot.off).ok()?).ok()? {
        (CRegion::RealVars, rel) => Some((false, rel / 8)),
        (CRegion::RealParameter, rel) => Some((true, rel / 8)),
        _ => None,
    }
}

/// For a scalar parameter `cref`: its region and its index there.
fn parameter_position(sim: &SimCtx, cref: &DAE::ComponentRef) -> Option<(CRegion, u32)> {
    let slot = sim.vars.get(&sim_var_key(sim, cref).ok()?)?;
    if slot.heap || slot.negate != Neg::None {
        return None;
    }
    match sim.c_data.resolve(plain_off(slot.off).ok()?).ok()? {
        (CRegion::RealParameter, rel) => Some((CRegion::RealParameter, rel / 8)),
        (r @ (CRegion::IntegerParameter | CRegion::BooleanParameter), rel) => Some((r, rel / 4)),
        _ => None,
    }
}

/// `updateBoundParameters`' `<kind>Parameter[i] = v;
/// <kind>ParameterData[i].time_unvarying = 1;` for the literal bindings of
/// parameters among `bindings`: per kind, constant tables of the indices and
/// the values, and a loop. Returns the positions in `bindings` it leaves.
pub(crate) fn emit_literal_parameters(
    ctx: &mut FnCtx,
    bindings: &[(&DAE::ComponentRef, &DAE::Exp)],
) -> Result<Vec<usize>> {
    use super::c_data::abi::{DATA, MODEL_DATA, STATIC_BOOLEAN_DATA, STATIC_INTEGER_DATA, STATIC_REAL_DATA};
    use DAE::Exp as E;
    use we::Instruction as I;
    let mut rest = Vec::new();
    let mut tables: [(Vec<i32>, Vec<u8>); 3] = Default::default();
    for (k, (cref, exp)) in bindings.iter().enumerate() {
        let value = match (parameter_position(ctx.sim()?, cref), exp) {
            (Some((CRegion::RealParameter, i)), E::RCONST { real }) => {
                Some((0, i, real.into_inner().to_le_bytes().to_vec()))
            }
            (Some((CRegion::RealParameter, i)), E::ICONST { integer }) => {
                Some((0, i, (*integer as f64).to_le_bytes().to_vec()))
            }
            (Some((CRegion::IntegerParameter, i)), E::ICONST { integer } | E::ENUM_LITERAL { index: integer, .. }) => {
                Some((1, i, integer.to_le_bytes().to_vec()))
            }
            (Some((CRegion::BooleanParameter, i)), E::BCONST { bool }) => {
                Some((2, i, (*bool as i32).to_le_bytes().to_vec()))
            }
            _ => None,
        };
        match value {
            Some((kind, i, bytes)) => {
                tables[kind].0.push(i as i32);
                tables[kind].1.extend(bytes);
            }
            None => rest.push(k),
        }
    }
    let kinds = [
        (
            CRegion::RealParameter,
            8,
            c_offset!(MODEL_DATA, realParameterData),
            c_size::<STATIC_REAL_DATA>(),
            c_offset!(STATIC_REAL_DATA, time_unvarying),
        ),
        (
            CRegion::IntegerParameter,
            4,
            c_offset!(MODEL_DATA, integerParameterData),
            c_size::<STATIC_INTEGER_DATA>(),
            c_offset!(STATIC_INTEGER_DATA, time_unvarying),
        ),
        (
            CRegion::BooleanParameter,
            4,
            c_offset!(MODEL_DATA, booleanParameterData),
            c_size::<STATIC_BOOLEAN_DATA>(),
            c_offset!(STATIC_BOOLEAN_DATA, time_unvarying),
        ),
    ];
    for ((region, width, statics, size, time_unvarying), (indices, values)) in kinds.into_iter().zip(tables) {
        if indices.is_empty() {
            continue;
        }
        let (vals, data, i) = (
            ctx.alloc_temp(VTy::Ptr),
            ctx.alloc_temp(VTy::Ptr),
            ctx.alloc_temp(VTy::I32),
        );
        ctx.emit(I::LocalGet(region.root()));
        for off in region.chain() {
            ctx.emit(Op::PtrLoad(off));
        }
        ctx.emit(I::LocalSet(vals));
        ctx.emit(I::LocalGet(0));
        ctx.emit(Op::PtrLoad(c_offset!(DATA, modelData) as u32));
        ctx.emit(Op::PtrLoad(statics as u32));
        ctx.emit(I::LocalSet(data));
        let values: Arc<[u8]> = values.into();
        super::c_systems::emit_count_loop(ctx, indices.len(), |ctx, k| {
            super::c_systems::emit_int_at(ctx, &indices, k);
            ctx.emit(I::LocalSet(i));
            ctx.emit(I::LocalGet(vals));
            ctx.emit(I::LocalGet(i));
            ctx.emit(Op::PtrIndex(width));
            ctx.emit(Op::CConst(values.clone()));
            ctx.emit(I::LocalGet(k));
            ctx.emit(Op::PtrIndex(width));
            match width {
                8 => {
                    ctx.emit(I::F64Load(mem_arg(0, 3)));
                    ctx.emit(I::F64Store(mem_arg(0, 3)));
                }
                _ => {
                    ctx.emit(I::I32Load(mem_arg(0, 2)));
                    ctx.emit(I::I32Store(mem_arg(0, 2)));
                }
            }
            ctx.emit(I::LocalGet(data));
            ctx.emit(I::LocalGet(i));
            ctx.emit(Op::PtrIndex(size as u32));
            ctx.emit(I::I32Const(1));
            ctx.emit(I::I32Store(mem_arg(time_unvarying as u32, 2)));
        });
    }
    Ok(rest)
}

/// `div` or `mod` of the values in the locals `ta` and `tb`: the truncated
/// quotient, or the remainder with the sign of the divisor.
fn emit_div_mod_value(ctx: &mut FnCtx, name: &str, int: bool, ta: u32, tb: u32) {
    use we::Instruction as I;
    ctx.emit(I::LocalGet(ta));
    match (name, int) {
        ("div", true) => {
            ctx.emit(I::LocalGet(tb));
            ctx.emit(I::I32DivS);
        }
        ("div", false) => {
            ctx.emit(I::LocalGet(tb));
            ctx.emit(I::F64Div);
            ctx.emit(I::F64Trunc);
        }
        // `modelica_integer_mod`: the result has the sign of the divisor.
        (_, true) => {
            let res = ctx.alloc_temp(WTy::I32);
            ctx.emit(I::LocalGet(tb));
            ctx.emit(I::I32RemS);
            ctx.emit(I::LocalTee(res));
            ctx.emit(I::LocalGet(tb));
            ctx.emit(I::I32Add);
            ctx.emit(I::LocalGet(res));
            // The signs differ and the remainder is not zero.
            ctx.emit(I::LocalGet(res));
            ctx.emit(I::LocalGet(tb));
            ctx.emit(I::I32Xor);
            ctx.emit(I::I32Const(0));
            ctx.emit(I::I32LtS);
            ctx.emit(I::LocalGet(res));
            ctx.emit(I::I32Const(0));
            ctx.emit(I::I32Ne);
            ctx.emit(I::I32And);
            ctx.emit(I::Select);
        }
        (_, false) => {
            ctx.emit(I::LocalGet(ta));
            ctx.emit(I::LocalGet(tb));
            ctx.emit(I::F64Div);
            ctx.emit(I::F64Floor);
            ctx.emit(I::LocalGet(tb));
            ctx.emit(I::F64Mul);
            ctx.emit(I::F64Sub);
        }
    }
}

/// A relation of two Strings, as `daeExpRelation` writes it.
pub(super) fn emit_string_relation(ctx: &mut FnCtx, e1: &DAE::Exp, op: &DAE::Operator, e2: &DAE::Exp) -> Result<WTy> {
    use DAE::Operator as O;
    use we::Instruction as I;
    let ((a, own_a), (b, own_b)) = (borrow_string(ctx, e1)?, borrow_string(ctx, e2)?);
    let compare = |ctx: &mut FnCtx| {
        ctx.emit(I::LocalGet(a));
        ctx.emit(I::LocalGet(b));
        ctx.emit(runtime_call("stringCompare", &[VTy::Ptr, VTy::Ptr], Some(VTy::I32)));
    };
    match op {
        // `stringEqual`: the lengths, then the bytes.
        O::EQUAL { .. } | O::NEQUAL { .. } => {
            ctx.emit(I::LocalGet(a));
            ctx.emit(I::I32Load(mem_arg(0, 2)));
            ctx.emit(I::LocalGet(b));
            ctx.emit(I::I32Load(mem_arg(0, 2)));
            ctx.emit(I::I32Eq);
            ctx.emit(I::If(we::BlockType::Result(we::ValType::I32)));
            compare(ctx);
            ctx.emit(I::I32Eqz);
            ctx.emit(I::Else);
            ctx.emit(I::I32Const(0));
            ctx.emit(I::End);
            if matches!(op, O::NEQUAL { .. }) {
                ctx.emit(I::I32Eqz);
            }
        }
        O::LESS { .. } | O::LESSEQ { .. } | O::GREATER { .. } | O::GREATEREQ { .. } => {
            compare(ctx);
            ctx.emit(I::I32Const(0));
            ctx.emit(match op {
                O::LESS { .. } => I::I32LtS,
                O::LESSEQ { .. } => I::I32LeS,
                O::GREATER { .. } => I::I32GtS,
                _ => I::I32GeS,
            });
        }
        _ => return Err("Codegen: String relation not lowered"),
    }
    let owned = [(a, own_a), (b, own_b)];
    if owned.iter().any(|(_, own)| *own) {
        let r = ctx.alloc_temp(WTy::I32);
        ctx.emit(I::LocalSet(r));
        for (s, _) in owned.into_iter().filter(|(_, own)| *own) {
            release_string(ctx, s);
        }
        ctx.emit(I::LocalGet(r));
    }
    Ok(WTy::I32)
}

/// Store the owned String in `value` into the variable `target` of a function,
/// releasing what it held; `_` drops it.
pub(super) fn store_string(ctx: &mut FnCtx, target: &DAE::Exp, value: u32) -> Result<()> {
    use we::Instruction as I;
    let DAE::Exp::CREF { componentRef, .. } = target else {
        return Err("Codegen: String into this target not lowered");
    };
    if matches!(&**componentRef, DAE::ComponentRef::WILD) {
        release_string(ctx, value);
        return Ok(());
    }
    // `omc_string_store(&<var>, value)` of a String variable of the model.
    if ctx.native_fn.is_none() && super::sim_access::emit_sim_string_store(ctx, componentRef, value)? {
        release_string(ctx, value);
        return Ok(());
    }
    let name = cref_ident(componentRef)?;
    let Some((local, SigTy::Str)) = ctx.locals.get(&name).cloned() else {
        return Err("Codegen: String into this target not lowered");
    };
    let old = ctx.alloc_temp(VTy::Ptr);
    ctx.emit(I::LocalGet(local));
    ctx.emit(I::LocalSet(old));
    ctx.emit(I::LocalGet(value));
    ctx.emit(I::LocalSet(local));
    release_string(ctx, old);
    Ok(())
}

/// `functionUpdateBoundVariableAttributesFunctionsSimpleAssign`: the value of
/// the `min`, `max` or `nominal` attribute of the variable `cref`, which an
/// array expression sets per element and a scalar one for all. In scalarized
/// code an array expression is for the elements of an array, which have
/// consecutive entries from the one of `cref`, the first element.
pub(crate) fn emit_attribute_assign(
    ctx: &mut FnCtx,
    cref: &DAE::ComponentRef,
    exp: &DAE::Exp,
    attribute: &str,
    scalarized: bool,
) -> Result<()> {
    use super::c_arrays::{A, call};
    use super::c_data::abi::{DATA, MODEL_DATA, STATIC_INTEGER_DATA, STATIC_REAL_DATA};
    use we::Instruction as I;
    const NOT_LOWERED: &str = "Codegen: attribute equation not lowered";
    // An attribute of a whole array is in the entry of its first element.
    let first = super::c_arrays::sim_elements(cref).and_then(|(elems, ..)| elems.into_iter().next());
    let cref = first.as_deref().unwrap_or(cref);
    let off = {
        let sim = ctx.sim()?;
        let slot = sim.vars.get(&sim_var_key(sim, cref)?).ok_or(NOT_LOWERED)?;
        if slot.heap || slot.negate != Neg::None {
            return Err(NOT_LOWERED);
        }
        slot.off
    };
    let c = ctx.sim()?.c_data.clone();
    let (region, rel) = c.resolve(plain_off(off)?)?;
    let real = |field: usize| (c_size::<STATIC_REAL_DATA>(), field);
    let (array, (size, field), stride, ty) = match (region, attribute) {
        (CRegion::RealVars | CRegion::RealParameter, _) => {
            let field = match attribute {
                "min" => c_offset!(STATIC_REAL_DATA, attribute.min),
                "max" => c_offset!(STATIC_REAL_DATA, attribute.max),
                "nominal" => c_offset!(STATIC_REAL_DATA, attribute.positiveNominal),
                _ => return Err(NOT_LOWERED),
            };
            let array = match region {
                CRegion::RealVars => c_offset!(MODEL_DATA, realVarsData),
                _ => c_offset!(MODEL_DATA, realParameterData),
            };
            (array, real(field), 8, "real")
        }
        (CRegion::IntegerVars | CRegion::IntegerParameter, "min" | "max") => {
            let field = match attribute {
                "min" => c_offset!(STATIC_INTEGER_DATA, attribute.min),
                _ => c_offset!(STATIC_INTEGER_DATA, attribute.max),
            };
            let array = match region {
                CRegion::IntegerVars => c_offset!(MODEL_DATA, integerVarsData),
                _ => c_offset!(MODEL_DATA, integerParameterData),
            };
            (array, (c_size::<STATIC_INTEGER_DATA>(), field), 4, "integer")
        }
        _ => return Err(NOT_LOWERED),
    };
    let integer = ty == "integer";
    let (name_off, dims_off, attrs_off) = match integer {
        false => (
            c_offset!(STATIC_REAL_DATA, info.name),
            c_offset!(STATIC_REAL_DATA, dimension.numberOfDimensions),
            c_offset!(STATIC_REAL_DATA, attribute),
        ),
        true => (
            c_offset!(STATIC_INTEGER_DATA, info.name),
            c_offset!(STATIC_INTEGER_DATA, dimension.numberOfDimensions),
            c_offset!(STATIC_INTEGER_DATA, attribute),
        ),
    };
    let data = ctx.alloc_temp(VTy::Ptr);
    ctx.emit(I::LocalGet(0));
    ctx.emit(Op::PtrLoad(c_offset!(DATA, modelData) as u32));
    ctx.emit(Op::PtrLoad(array as u32));
    let pos = rel / stride;
    let entry = c.entries.get(&(region, pos)).map_or(pos, |e| e.0);
    ctx.emit(I::I32Const((entry * size as u32) as i32));
    ctx.emit(I::I32Add);
    ctx.emit(I::LocalSet(data));
    let attr = ctx.alloc_temp(VTy::Ptr);
    ctx.emit(I::LocalGet(data));
    ctx.emit(I::I32Const(field as i32));
    ctx.emit(I::I32Add);
    ctx.emit(I::LocalSet(attr));
    let elem = if integer { SigTy::Int } else { SigTy::Real };
    let kind = if integer { A::I } else { A::F };
    let is_array = exp_sigty(exp).is_ok_and(|t| super::c_arrays::scalar_array(&t).is_some());
    let len = ctx.alloc_temp(WTy::I32);
    // The attribute of `data` gets `len` elements.
    let resize = |ctx: &mut FnCtx| {
        ctx.emit(I::LocalGet(attr));
        ctx.emit(call("omc_array_nr_of_elements_p", &[A::P], Some(A::I)));
        ctx.emit(I::LocalGet(len));
        ctx.emit(I::I32Ne);
        ctx.emit(I::If(we::BlockType::Empty));
        ctx.emit(I::LocalGet(attr));
        ctx.emit(call("omc_array_release", &[A::P], None));
        ctx.emit(I::LocalGet(attr));
        ctx.emit(I::LocalGet(len));
        ctx.emit(call(format!("simple_alloc_1d_{ty}_array"), &[A::P, A::I], None));
        ctx.emit(I::End);
    };
    let finish = |ctx: &mut FnCtx| {
        if attribute == "nominal" {
            ctx.emit(I::LocalGet(data));
            ctx.emit(I::I32Const(attrs_off as i32));
            ctx.emit(I::I32Add);
            ctx.emit(I::LocalGet(data));
            ctx.emit(Op::PtrLoad(name_off as u32));
            ctx.emit(call("normalizeNominal", &[A::P, A::P], None));
        }
        ctx.emit(Op::CStr(attribute.into()));
        ctx.emit(I::LocalGet(attr));
        ctx.emit(I::I32Const(integer as i32));
        // `numberOfDimensions == 0`, a size_t.
        ctx.emit(I::LocalGet(data));
        ctx.emit(Op::PtrLoad(dims_off as u32));
        ctx.emit(I::I32Eqz);
        ctx.emit(I::LocalGet(data));
        ctx.emit(Op::PtrLoad(name_off as u32));
        ctx.emit(call("omc_attribute_message", &[A::P, A::P, A::I, A::I, A::P], None));
    };
    if scalarized && is_array {
        let arr = super::c_arrays::compile_array(ctx, exp)?;
        let (n, k, first) = (
            ctx.alloc_temp(WTy::I32),
            ctx.alloc_temp(WTy::I32),
            ctx.alloc_temp(VTy::Ptr),
        );
        ctx.emit(I::LocalGet(arr));
        ctx.emit(call("omc_array_nr_of_elements_p", &[A::P], Some(A::I)));
        ctx.emit(I::LocalSet(n));
        ctx.emit(I::LocalGet(data));
        ctx.emit(I::LocalSet(first));
        ctx.emit(I::I32Const(1));
        ctx.emit(I::LocalSet(len));
        ctx.emit(I::I32Const(0));
        ctx.emit(I::LocalSet(k));
        ctx.emit(I::Block(we::BlockType::Empty));
        ctx.emit(I::Loop(we::BlockType::Empty));
        ctx.emit(I::LocalGet(k));
        ctx.emit(I::LocalGet(n));
        ctx.emit(I::I32GeS);
        ctx.emit(I::BrIf(1));
        ctx.emit(I::LocalGet(first));
        ctx.emit(I::LocalGet(k));
        ctx.emit(Op::PtrIndex(size as u32));
        ctx.emit(I::LocalSet(data));
        ctx.emit(I::LocalGet(data));
        ctx.emit(I::I32Const(field as i32));
        ctx.emit(I::I32Add);
        ctx.emit(I::LocalSet(attr));
        resize(ctx);
        ctx.emit(I::LocalGet(arr));
        ctx.emit(Op::PtrLoad(c_arrays::data_off()));
        ctx.emit(I::LocalGet(k));
        ctx.emit(Op::PtrIndex(c_arrays::elem_size(&elem)));
        ctx.emit(scalar_load(elem.vty(), 0));
        ctx.emit(I::I32Const(0));
        ctx.emit(I::LocalGet(attr));
        ctx.emit(call(format!("put_{ty}_element"), &[kind, A::I, A::P], None));
        finish(ctx);
        ctx.emit(I::LocalGet(k));
        ctx.emit(I::I32Const(1));
        ctx.emit(I::I32Add);
        ctx.emit(I::LocalSet(k));
        ctx.emit(I::Br(0));
        ctx.emit(I::End);
        ctx.emit(I::End);
        return Ok(());
    }
    let (value, scalar) = match is_array {
        true => {
            let arr = super::c_arrays::compile_array(ctx, exp)?;
            ctx.emit(I::LocalGet(arr));
            ctx.emit(call("omc_array_nr_of_elements_p", &[A::P], Some(A::I)));
            ctx.emit(I::LocalSet(len));
            (arr, None)
        }
        false => {
            let w = compile_exp(ctx, exp)?;
            coerce(ctx, w, elem.wty());
            let v = ctx.alloc_temp(elem.vty());
            ctx.emit(I::LocalSet(v));
            ctx.emit(I::I32Const(1));
            ctx.emit(I::LocalSet(len));
            (v, Some(v))
        }
    };
    resize(ctx);
    match scalar {
        Some(v) => {
            ctx.emit(I::LocalGet(v));
            ctx.emit(I::I32Const(0));
            ctx.emit(I::LocalGet(attr));
            ctx.emit(call(format!("put_{ty}_element"), &[kind, A::I, A::P], None));
        }
        None => {
            ctx.emit(I::LocalGet(value));
            ctx.emit(I::LocalGet(attr));
            ctx.emit(Op::PtrLoad(c_arrays::data_off()));
            ctx.emit(call(format!("copy_{ty}_array_data_mem"), &[A::Arr, A::P], None));
        }
    }
    finish(ctx);
    Ok(())
}
