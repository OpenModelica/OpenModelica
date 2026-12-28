//! Arrays in a function of `_functions.c`: a local points at a `base_array_t`
//! (openmodelica_types.h), and the code calls the array functions of the C
//! runtime as `CCodegen` does.

use super::c_data::abi;
use super::c_layout::{c_offset, c_size};
use super::*;

pub(crate) fn base_array_size() -> u32 {
    c_size::<abi::base_array_t>() as u32
}

pub(crate) fn dim_size_off() -> u32 {
    c_offset!(abi::base_array_t, dim_size) as u32
}

pub(crate) fn data_off() -> u32 {
    c_offset!(abi::base_array_t, data) as u32
}

fn flexible_off() -> u32 {
    c_offset!(abi::base_array_t, flexible) as u32
}

pub(super) fn owns_data_off() -> u32 {
    c_offset!(abi::base_array_t, owns_data) as u32
}

/// `flexible = owns_data = 0` of the array at `slot`, in whole words: a struct
/// copy that loads them as one word stalls after two smaller stores.
fn clear_flags(ctx: &mut FnCtx, slot: u32) {
    for off in (flexible_off()..base_array_size()).step_by(c_layout::ptr_size() as usize) {
        ctx.emit(we::Instruction::LocalGet(slot));
        ctx.emit(Op::CSize(0));
        ctx.emit(Op::PtrStore(off));
    }
}

/// `sizeof(index_spec_t)`: an `int`, then three pointers.
fn index_spec_size() -> u32 {
    4 * c_layout::ptr_size()
}

const NOT_LOWERED: &str = "Codegen: array expression not lowered";

pub(crate) fn base_array() -> Arc<CAgg> {
    Arc::new(CAgg {
        size: base_array_size(),
        fields: vec![
            (0, VTy::I32),
            (dim_size_off(), VTy::Ptr),
            (data_off(), VTy::Ptr),
            (flexible_off(), VTy::I32),
            (owns_data_off(), VTy::I32),
        ],
    })
}

/// A struct on the stack: the local that points at it, its size, the
/// function that releases what it holds and, for a record, its type.
#[derive(Clone)]
pub(crate) struct CSlot {
    pub(crate) local: u32,
    pub(crate) size: u32,
    pub(crate) release: Option<Arc<str>>,
    pub(crate) record: Option<SigTy>,
}

impl CSlot {
    pub(crate) fn array(local: u32) -> Self {
        Self::array_of(local, &SigTy::Real)
    }

    pub(crate) fn array_of(local: u32, elem: &SigTy) -> Self {
        CSlot {
            local,
            size: base_array_size(),
            release: Some(release_fn(elem).into()),
            record: None,
        }
    }
}

/// The function that releases an array of `elem`.
pub(super) fn release_fn(elem: &SigTy) -> &'static str {
    match elem {
        SigTy::Str => "omc_string_array_release",
        _ => "omc_array_release",
    }
}

/// A C parameter or result: a scalar, or a `base_array_t` by value.
#[derive(Clone, Copy, PartialEq)]
pub(super) enum A {
    I,
    F,
    P,
    Arr,
}

/// A call of the C runtime. An array result goes where the first operand
/// points.
pub(super) fn call(name: impl Into<String>, params: &[A], result: Option<A>) -> Op {
    let vty = |a: &A| match a {
        A::I => VTy::I32,
        A::F => VTy::F64,
        A::P | A::Arr => VTy::Ptr,
    };
    let arr_result = result == Some(A::Arr);
    let mut vtys = Vec::new();
    let mut structs = Vec::new();
    if arr_result {
        vtys.push(VTy::Ptr);
        structs.push(None);
    }
    for p in params {
        vtys.push(vty(p));
        structs.push((*p == A::Arr).then(base_array));
    }
    let by_value = arr_result || structs.iter().any(Option::is_some);
    Op::CCall(Arc::new(CFn {
        name: std::borrow::Cow::Owned(name.into()),
        params: vtys.into(),
        result: result.filter(|r| *r != A::Arr).map(|r| vty(&r)),
        agg: by_value.then(|| {
            Arc::new(CAggSig {
                params: structs,
                result: arr_result.then(base_array),
                ..CAggSig::default()
            })
        }),
    }))
}

/// `real`, `integer` or `boolean`: the C name of an element type.
pub(super) fn short(elem: &SigTy) -> Result<&'static str> {
    match elem {
        SigTy::Real => Ok("real"),
        SigTy::Int => Ok("integer"),
        SigTy::Bool => Ok("boolean"),
        SigTy::Str => Ok("string"),
        _ => Err("Codegen: array of this element type not lowered"),
    }
}

pub(super) fn elem_size(elem: &SigTy) -> u32 {
    if let Some(fields) = flat_fields(elem) {
        return c_runtime::c_struct(fields).size;
    }
    if let Some(l) = c_records::struct_record(elem) {
        return l.size;
    }
    match elem {
        SigTy::Real => 8,
        SigTy::Str => c_layout::ptr_size(),
        _ => 4,
    }
}

/// An array whose elements are scalars.
pub(crate) fn scalar_array(t: &SigTy) -> Option<(&SigTy, u32)> {
    match t {
        SigTy::Array { elem, rank } if matches!(&**elem, SigTy::Real | SigTy::Int | SigTy::Bool) => Some((elem, *rank)),
        _ => None,
    }
}

/// An array of scalars or of Strings.
pub(crate) fn value_array(t: &SigTy) -> Option<(&SigTy, u32)> {
    match t {
        SigTy::Array { elem, rank } if **elem == SigTy::Str => Some((elem, *rank)),
        _ => scalar_array(t),
    }
}

fn elem_of(t: &SigTy) -> Result<SigTy> {
    value_array(t)
        .map(|(e, _)| e.clone())
        .ok_or_else(|| not_lowered("elem_of:115"))
}

/// A zeroed `base_array_t` that `_return:` releases: C's `tempDecl` of an
/// array type.
pub(super) fn array_slot(ctx: &mut FnCtx) -> Result<u32> {
    array_slot_of(ctx, &SigTy::Real)
}

/// [`array_slot`] for an array of `elem`.
pub(super) fn array_slot_of(ctx: &mut FnCtx, elem: &SigTy) -> Result<u32> {
    if ctx.native_fn.is_none() && ctx.c_return.is_none() {
        return Err("Codegen: array outside a function or an equation not lowered");
    }
    let local = ctx.alloc_temp(VTy::Ptr);
    ctx.c_slots.push(CSlot::array_of(local, elem));
    Ok(local)
}

/// A temporary for an array of type `t`, released before it is built over.
pub(super) fn temp_of(ctx: &mut FnCtx, t: &SigTy) -> Result<u32> {
    let elem = elem_of(t)?;
    let slot = array_slot_of(ctx, &elem)?;
    release_of(ctx, slot, &elem);
    Ok(slot)
}

/// `rcReleaseBefore`: what a temporary held goes before it is built over.
fn release(ctx: &mut FnCtx, slot: u32) {
    release_of(ctx, slot, &SigTy::Real);
}

fn release_of(ctx: &mut FnCtx, slot: u32, elem: &SigTy) {
    ctx.emit(we::Instruction::LocalGet(slot));
    ctx.emit(call(release_fn(elem), &[A::P], None));
}

/// The ops that make the array slots, at the start of the function.
pub(crate) fn slot_prologue(slots: &[CSlot]) -> Vec<Op> {
    use we::Instruction as I;
    let mut ops = Vec::new();
    for slot in slots {
        let size = slot.size.next_multiple_of(8);
        ops.push(Op::CScratch(size));
        ops.push(I::LocalSet(slot.local).into());
        for off in (0..size).step_by(c_layout::ptr_size() as usize) {
            ops.push(I::LocalGet(slot.local).into());
            ops.push(Op::CSize(0));
            ops.push(Op::PtrStore(off));
        }
    }
    ops
}

/// The releases of `_return:`.
pub(crate) fn release_slots(ctx: &mut FnCtx, slots: &[CSlot]) {
    for slot in slots {
        let Some(f) = &slot.release else { continue };
        // `<R>_array_release`: `omc_record_array_release(&a, <R>_release_p,
        // sizeof(<R>))`.
        if let Some((elem, _)) = slot.record.as_ref().and_then(struct_record_array) {
            ctx.emit(we::Instruction::LocalGet(slot.local));
            ctx.emit(Op::CFnAddr(Arc::new(CFn {
                name: f.to_string().into(),
                params: (&[VTy::Ptr][..]).into(),
                result: None,
                agg: None,
            })));
            ctx.emit(Op::CSize(elem_size(elem)));
            ctx.emit(call("omc_record_array_release", &[A::P, A::P, A::P], None));
            continue;
        }
        if slot
            .record
            .as_ref()
            .is_some_and(|t| super::c_records::release_inline(ctx, t, slot.local))
        {
            continue;
        }
        ctx.emit(we::Instruction::LocalGet(slot.local));
        ctx.emit(call(f.to_string(), &[A::P], None));
    }
}

/// The slot of an array `t` of struct records `elem`, which `_return:`
/// releases with `<R>_release_p`.
pub(crate) fn record_array_slot(local: u32, t: &SigTy, elem: &SigTy) -> Result<CSlot> {
    Ok(match c_records::trivial(elem)? {
        true => CSlot::array(local),
        false => CSlot {
            local,
            size: base_array_size(),
            release: Some(format!("{}_release_p", c_records::c_type(elem)?).into()),
            record: Some(t.clone()),
        },
    })
}

/// `{r(i) for i in range}` of struct records `elem`: the elements copied in
/// and retained.
fn compile_struct_reduction(
    ctx: &mut FnCtx,
    expr: &DAE::Exp,
    t: &SigTy,
    elem: &SigTy,
    iter: &metamodelica::Ref<DAE::ReductionIterator>,
) -> Result<u32> {
    use we::Instruction as I;
    let size = elem_size(elem);
    let n = iterator_count(ctx, iter)?;
    let dst = ctx.alloc_temp(VTy::Ptr);
    ctx.c_slots.push(record_array_slot(dst, t, elem)?);
    ctx.emit(I::LocalGet(dst));
    ctx.emit(I::LocalGet(n));
    ctx.emit(I::LocalGet(n));
    ctx.emit(Op::CSize(size));
    ctx.emit(call("generic_alloc", &[A::I, A::P], Some(A::P)));
    ctx.emit(call("simple_alloc_1d_base_array", &[A::P, A::I, A::P], None));
    let idx = ctx.alloc_temp(WTy::I32);
    ctx.emit(I::I32Const(0));
    ctx.emit(I::LocalSet(idx));
    super::loops::emit_red_nest(ctx, &[iter], &mut |ctx| {
        let src = c_records::compile_struct(ctx, expr)?;
        let at = ctx.alloc_temp(VTy::Ptr);
        ctx.emit(I::LocalGet(dst));
        ctx.emit(Op::PtrLoad(data_off()));
        ctx.emit(I::LocalGet(idx));
        ctx.emit(Op::PtrIndex(size));
        ctx.emit(I::LocalSet(at));
        c_records::copy_bytes(ctx, src, at, size);
        c_records::emit_rc(ctx, elem, "retain", at)?;
        ctx.emit(I::LocalGet(idx));
        ctx.emit(I::I32Const(1));
        ctx.emit(I::I32Add);
        ctx.emit(I::LocalSet(idx));
        Ok(())
    })?;
    Ok(dst)
}

/// Copy the `base_array_t` at `src` to `dst` and leave `src` without what it
/// held: `omc_ret_ = _y; omc_array_disown(&_y);`.
pub(super) fn move_to(ctx: &mut FnCtx, src: u32, dst: u32) {
    use we::Instruction as I;
    for off in (0..base_array_size()).step_by(c_layout::ptr_size() as usize) {
        ctx.emit(I::LocalGet(dst));
        ctx.emit(I::LocalGet(src));
        ctx.emit(Op::PtrLoad(off));
        ctx.emit(Op::PtrStore(off));
    }
    for off in [dim_size_off(), data_off()] {
        ctx.emit(I::LocalGet(src));
        ctx.emit(Op::CSize(0));
        ctx.emit(Op::PtrStore(off));
    }
    ctx.emit(I::LocalGet(src));
    ctx.emit(I::I32Const(0));
    ctx.emit(I::I32Store(mem_arg(owns_data_off(), 2)));
}

/// `varOutput` of an array output after the first: copy it to where `out`
/// points, if `out` is not NULL.
pub(super) fn store_output(ctx: &mut FnCtx, value: u32, out: u32, t: &SigTy) -> Result<()> {
    use we::Instruction as I;
    if let Some((elem, _)) = record_array(t) {
        let size = elem_size(elem);
        ctx.emit(I::LocalGet(out));
        ctx.emit(I::I32Eqz);
        ctx.emit(I::I32Eqz);
        ctx.emit(I::If(we::BlockType::Empty));
        ctx.emit(I::LocalGet(value));
        ctx.emit(I::LocalGet(out));
        ctx.emit(Op::CSize(size));
        ctx.emit(I::LocalGet(out));
        ctx.emit(Op::PtrLoad(dim_size_off()));
        ctx.emit(I::I32Eqz);
        ctx.emit(I::If(we::BlockType::Empty));
        ctx.emit(call("omc_array_alloc_copy_p", &[A::P, A::P, A::P], None));
        ctx.emit(I::Else);
        ctx.emit(call("omc_array_copy_data_p", &[A::P, A::P, A::P], None));
        ctx.emit(I::End);
        ctx.emit(I::End);
        return Ok(());
    }
    let elem = elem_of(t)?;
    ctx.emit(I::LocalGet(out));
    ctx.emit(I::I32Eqz);
    ctx.emit(I::I32Eqz);
    ctx.emit(I::If(we::BlockType::Empty));
    ctx.emit(I::LocalGet(out));
    ctx.emit(Op::PtrLoad(dim_size_off()));
    ctx.emit(I::I32Eqz);
    ctx.emit(I::If(we::BlockType::Empty));
    ctx.emit(I::LocalGet(value));
    ctx.emit(I::LocalGet(out));
    ctx.emit(call(format!("copy_{}_array", short(&elem)?), &[A::Arr, A::P], None));
    ctx.emit(I::Else);
    copy_data(ctx, value, out, &elem);
    ctx.emit(I::End);
    ctx.emit(I::End);
    Ok(())
}

/// `daeExpCrefIndexSpec`: an `index_spec_t` of `subs` that `_return:`
/// releases.
fn index_spec(ctx: &mut FnCtx, subs: &[metamodelica::Ref<DAE::Subscript>]) -> Result<u32> {
    use DAE::Subscript as S;
    use we::Instruction as I;
    if ctx.native_fn.is_none() && ctx.c_return.is_none() {
        return Err(not_lowered("index_spec"));
    }
    let spec = ctx.alloc_temp(VTy::Ptr);
    ctx.c_slots.push(CSlot {
        local: spec,
        size: index_spec_size(),
        release: Some("omc_index_spec_release".into()),
        record: None,
    });
    ctx.emit(I::LocalGet(spec));
    ctx.emit(call("omc_index_spec_release", &[A::P], None));
    ctx.emit(I::LocalGet(spec));
    ctx.emit(I::I32Const(subs.len() as i32));
    ctx.emit(call("omc_index_spec_alloc", &[A::P, A::I], None));
    let set = || call("omc_index_spec_set", &[A::P, A::I, A::I, A::P, A::I], None);
    for (i, sub) in subs.iter().enumerate() {
        match &**sub {
            S::INDEX { exp } => {
                ctx.emit(I::LocalGet(spec));
                ctx.emit(I::I32Const(i as i32));
                let w = compile_exp(ctx, exp)?;
                coerce(ctx, w, WTy::I32);
                ctx.emit(call("omc_index_spec_set_scalar", &[A::P, A::I, A::I], None));
            }
            S::WHOLEDIM => {
                ctx.emit(I::LocalGet(spec));
                ctx.emit(I::I32Const(i as i32));
                ctx.emit(I::I32Const(1));
                ctx.emit(Op::CSize(0));
                ctx.emit(I::I32Const(i32::from(b'W')));
                ctx.emit(set());
            }
            S::SLICE { exp } => {
                let indices = compile_array(ctx, exp)?;
                ctx.emit(I::LocalGet(spec));
                ctx.emit(I::I32Const(i as i32));
                ctx.emit(I::LocalGet(indices));
                ctx.emit(I::I32Const(1));
                ctx.emit(call("omc_array_size_p", &[A::P, A::I], Some(A::I)));
                ctx.emit(I::LocalGet(indices));
                ctx.emit(call("integer_array_make_index_array", &[A::Arr], Some(A::P)));
                ctx.emit(I::I32Const(i32::from(b'A')));
                ctx.emit(set());
            }
            _ => return Err(not_lowered("index_spec")),
        }
    }
    Ok(spec)
}

/// `index_alloc_<t>_array(&arr, &spec, &tmp)`: the slice `subs` of `arr`.
fn index_alloc(ctx: &mut FnCtx, arr: u32, elem: &SigTy, subs: &[metamodelica::Ref<DAE::Subscript>]) -> Result<u32> {
    if let [sub] = subs
        && let DAE::Subscript::SLICE { exp } = &**sub
        && let DAE::Exp::RANGE {
            start,
            step: None,
            stop,
            ..
        } = &**exp
        && matches!(elem, SigTy::Real | SigTy::Int | SigTy::Bool)
        && (ctx.native_fn.is_some() || ctx.c_return.is_some())
    {
        // `if (!omc_array_slice_range(&arr, start, stop, &tmp, sizeof(elem)))`,
        // then what reports the range.
        let dst = array_slot_of(ctx, elem)?;
        release_of(ctx, dst, elem);
        ctx.emit(we::Instruction::LocalGet(arr));
        for e in [start, stop] {
            let w = compile_exp(ctx, e)?;
            coerce(ctx, w, WTy::I32);
        }
        ctx.emit(we::Instruction::LocalGet(dst));
        ctx.emit(Op::CSize(elem_size(elem)));
        ctx.emit(call(
            "omc_array_slice_range",
            &[A::P, A::I, A::I, A::P, A::P],
            Some(A::I),
        ));
        ctx.emit(we::Instruction::I32Eqz);
        ctx.emit(we::Instruction::If(we::BlockType::Empty));
        index_alloc_spec(ctx, arr, dst, elem, subs)?;
        ctx.emit(we::Instruction::End);
        ctx.emit_error_check();
        return Ok(dst);
    }
    let dst = array_slot_of(ctx, elem)?;
    release_of(ctx, dst, elem);
    index_alloc_spec(ctx, arr, dst, elem, subs)?;
    ctx.emit_error_check();
    Ok(dst)
}

/// `index_alloc_<t>_array(&arr, &spec, &dst)`.
fn index_alloc_spec(
    ctx: &mut FnCtx,
    arr: u32,
    dst: u32,
    elem: &SigTy,
    subs: &[metamodelica::Ref<DAE::Subscript>],
) -> Result<()> {
    let spec = index_spec(ctx, subs)?;
    ctx.emit(we::Instruction::LocalGet(arr));
    ctx.emit(we::Instruction::LocalGet(spec));
    ctx.emit(we::Instruction::LocalGet(dst));
    ctx.emit(call(
        format!("index_alloc_{}_array", short(elem)?),
        &[A::P, A::P, A::P],
        None,
    ));
    Ok(())
}

/// `indexed_assign_<t>_array(src, &arr, &spec)`: `src` into the slice `subs`
/// of `arr`.
fn indexed_assign(
    ctx: &mut FnCtx,
    src: u32,
    arr: u32,
    elem: &SigTy,
    subs: &List<metamodelica::Ref<DAE::Subscript>>,
) -> Result<()> {
    let subs: Vec<_> = (&**subs).into_iter().cloned().collect();
    let spec = index_spec(ctx, &subs)?;
    ctx.emit(we::Instruction::LocalGet(src));
    ctx.emit(we::Instruction::LocalGet(arr));
    ctx.emit(we::Instruction::LocalGet(spec));
    ctx.emit(call(
        format!("indexed_assign_{}_array", short(elem)?),
        &[A::Arr, A::P, A::P],
        None,
    ));
    Ok(())
}

/// `<t>_array_copy_data(src, dst)`.
pub(super) fn copy_data(ctx: &mut FnCtx, src: u32, dst: u32, elem: &SigTy) {
    ctx.emit(we::Instruction::LocalGet(src));
    ctx.emit(we::Instruction::LocalGet(dst));
    if *elem == SigTy::Str {
        ctx.emit(call("omc_string_array_copy_data_p", &[A::P, A::P], None));
        return;
    }
    ctx.emit(Op::CSize(elem_size(elem)));
    ctx.emit(call("omc_array_copy_data_p", &[A::P, A::P, A::P], None));
}

/// `alloc_<t>_array(&a, n, dims...)`.
fn alloc(ctx: &mut FnCtx, slot: u32, elem: &SigTy, dims: &[metamodelica::Ref<DAE::Dimension>]) -> Result<()> {
    let name = match dims.len() {
        1 => "1d",
        2 => "2d",
        n => return alloc_dims(ctx, slot, elem, n, |ctx, k| emit_dim_value(ctx, &dims[k])),
    };
    ctx.emit(we::Instruction::LocalGet(slot));
    for d in dims {
        emit_dim_value(ctx, d)?;
    }
    let params = [A::P, A::I, A::I];
    ctx.emit(call(
        format!("simple_alloc_{name}_{}_array", short(elem)?),
        &params[..1 + dims.len()],
        None,
    ));
    Ok(())
}

/// `alloc_<t>_array(&a, n, dims...)` for `n` dimensions, `size` pushing the
/// size of each.
fn alloc_dims(
    ctx: &mut FnCtx,
    slot: u32,
    elem: &SigTy,
    n: usize,
    mut size: impl FnMut(&mut FnCtx, usize) -> Result<()>,
) -> Result<()> {
    let sizes = ctx.alloc_temp(VTy::Ptr);
    ctx.emit(Op::CScratch(4 * n as u32));
    ctx.emit(we::Instruction::LocalSet(sizes));
    for k in 0..n {
        ctx.emit(we::Instruction::LocalGet(sizes));
        size(ctx, k)?;
        ctx.emit(we::Instruction::I32Store(mem_arg(4 * k as u32, 2)));
    }
    ctx.emit(we::Instruction::LocalGet(slot));
    ctx.emit(we::Instruction::I32Const(n as i32));
    ctx.emit(we::Instruction::LocalGet(sizes));
    ctx.emit(Op::CSize(elem_size(elem)));
    ctx.emit(call("omc_array_alloc_dims", &[A::P, A::I, A::P, A::P], None));
    ctx.emit(we::Instruction::LocalGet(slot));
    ctx.emit(we::Instruction::I32Const(0));
    ctx.emit(we::Instruction::I32Store(mem_arg(flexible_off(), 2)));
    Ok(())
}

/// C's `varInitLocal`: a local of constant size with at most 256 Real,
/// Integer or Boolean elements has its elements on the stack and sizes with an
/// immortal count. Returns the sizes and the local with the elements.
fn stack_array(
    ctx: &mut FnCtx,
    slot: u32,
    elem: &SigTy,
    dims: &[metamodelica::Ref<DAE::Dimension>],
) -> Result<Option<(Vec<i32>, u32)>> {
    use we::Instruction as I;
    if !matches!(elem, SigTy::Real | SigTy::Int | SigTy::Bool) {
        return Ok(None);
    }
    let (mut sizes, mut n) = (Vec::new(), 1u32);
    for d in dims {
        match &**d {
            DAE::Dimension::DIM_INTEGER { integer } if *integer > 0 && *integer <= 256 => {
                sizes.push(*integer as i32);
                n = n.saturating_mul(*integer as u32);
            }
            _ => return Ok(None),
        }
    }
    if n > 256 {
        return Ok(None);
    }
    let data = ctx.alloc_temp(VTy::Ptr);
    ctx.emit(Op::CScratch(n * elem_size(elem)));
    ctx.emit(I::LocalSet(data));
    let word = c_layout::ptr_size();
    let mut bytes = c_layout::word_bytes(-1);
    for d in &sizes {
        bytes.extend_from_slice(&d.to_ne_bytes());
    }
    ctx.emit(I::LocalGet(slot));
    ctx.emit(Op::CSize(sizes.len() as u32));
    ctx.emit(Op::PtrStore(0));
    ctx.emit(I::LocalGet(slot));
    ctx.emit(Op::CConst(bytes.into()));
    ctx.emit(I::I32Const(word as i32));
    ctx.emit(I::I32Add);
    ctx.emit(Op::PtrStore(dim_size_off()));
    ctx.emit(I::LocalGet(slot));
    ctx.emit(I::LocalGet(data));
    ctx.emit(Op::PtrStore(data_off()));
    clear_flags(ctx, slot);
    Ok(Some((sizes, data)))
}

/// `arrayVarAllocInit` of a variable of a function.
pub(super) fn init_var(ctx: &mut FnCtx, v: &SimCodeFunction::Variable::Variable, slot: u32, stack: bool) -> Result<()> {
    let SimCodeFunction::Variable::Variable::VARIABLE {
        ty,
        value,
        bind_from_outside,
        ..
    } = v
    else {
        return Err(not_lowered("init_var:242"));
    };
    if *bind_from_outside {
        return Err(not_lowered("init_var:245"));
    }
    let (_, t) = var_name_ty(v)?;
    let elem = elem_of(&t)?;
    let dims = var_array_dims(v)?;
    let unknown = dims.iter().any(|d| matches!(&**d, DAE::Dimension::DIM_UNKNOWN));
    if stack
        && !unknown
        && let Some(info) = stack_array(ctx, slot, &elem, &dims)?
    {
        match value {
            Some(rhs) => {
                let src = compile_array(ctx, rhs)?;
                copy_data(ctx, src, slot, &elem);
            }
            None => {
                let n: i32 = info.0.iter().product();
                ctx.emit(we::Instruction::LocalGet(info.1));
                ctx.emit(we::Instruction::I32Const(0));
                ctx.emit(Op::CSize(n as u32 * elem_size(&elem)));
                ctx.emit(call("memset", &[A::P, A::I, A::P], Some(A::P)));
                ctx.emit(we::Instruction::Drop);
            }
        }
        if let Some(f) = ctx.native_fn.as_mut() {
            f.fixed_arrays.insert(slot, info);
        }
        return Ok(());
    }
    match (value, unknown) {
        (Some(rhs), true) => {
            let src = compile_array(ctx, rhs)?;
            ctx.emit(we::Instruction::LocalGet(src));
            ctx.emit(we::Instruction::LocalGet(slot));
            if elem == SigTy::Str {
                ctx.emit(call("omc_string_array_alloc_copy_p", &[A::P, A::P], None));
            } else {
                ctx.emit(Op::CSize(elem_size(&elem)));
                ctx.emit(call("omc_array_alloc_copy_p", &[A::P, A::P, A::P], None));
            }
        }
        (Some(rhs), false) => {
            alloc(ctx, slot, &elem, &dims)?;
            let src = compile_array(ctx, rhs)?;
            copy_data(ctx, src, slot, &elem);
        }
        (None, true) => {
            ctx.emit(we::Instruction::LocalGet(slot));
            ctx.emit(we::Instruction::I32Const(dims.len() as i32));
            ctx.emit(call("generic_array_create_flexible", &[A::P, A::I], None));
        }
        (None, false) => alloc(ctx, slot, &elem, &dims)?,
    }
    let _ = ty;
    Ok(())
}

/// Let `local`, an array variable that is never written, point at its constant
/// binding; `false` if it has none.
pub(super) fn borrow_literal(ctx: &mut FnCtx, v: &SimCodeFunction::Variable::Variable, local: u32) -> bool {
    let SimCodeFunction::Variable::Variable::VARIABLE { value: Some(rhs), .. } = v else {
        return false;
    };
    let Some((lit, dims)) = literal_array(rhs) else {
        return false;
    };
    let data = ctx.alloc_temp(VTy::Ptr);
    ctx.emit(Op::CConst(lit.data.clone()));
    ctx.emit(we::Instruction::LocalSet(data));
    ctx.emit(Op::CArray(lit.into()));
    ctx.emit(we::Instruction::LocalSet(local));
    if let Some(f) = ctx.native_fn.as_mut() {
        f.fixed_arrays.insert(local, (dims, data));
    }
    true
}

/// The array value of `e`: a local that points at a `base_array_t`, which a
/// variable or a temporary of the function holds.
pub(super) fn compile_array(ctx: &mut FnCtx, e: &DAE::Exp) -> Result<u32> {
    use DAE::Exp as E;
    use DAE::Operator as O;
    match e {
        E::SHARED_LITERAL { exp, .. } => match literal_array(exp) {
            Some((lit, _)) => {
                let dst = ctx.alloc_temp(VTy::Ptr);
                ctx.emit(Op::CArray(lit.into()));
                ctx.emit(we::Instruction::LocalSet(dst));
                Ok(dst)
            }
            None => compile_array(ctx, exp),
        },
        E::CREF { componentRef, .. } if c_records::is_member(ctx, componentRef) => {
            let (ptr, t, subs) = c_records::member_addr(ctx, componentRef)?;
            let elem = value_array(&t)
                .map(|(e, _)| e.clone())
                .ok_or_else(|| not_lowered("compile_array:288"))?;
            match subs.is_empty() {
                true => Ok(ptr),
                false => index_alloc(ctx, ptr, &elem, &(&*subs).into_iter().cloned().collect::<Vec<_>>()),
            }
        }
        E::CREF { componentRef, .. }
            if ctx.native_fn.is_none()
                && ctx.sim.is_some()
                && matches!(&**componentRef, DAE::ComponentRef::CREF_QUAL { .. }) =>
        {
            compile_sim_array(ctx, componentRef)
        }
        E::CREF { componentRef, .. } => {
            let DAE::ComponentRef::CREF_IDENT {
                ident, subscriptLst, ..
            } = &**componentRef
            else {
                return Err(not_lowered("compile_array:296"));
            };
            match ctx.locals.get(ident.as_str()).cloned() {
                Some((local, t))
                    if subscriptLst.is_empty()
                        && (value_array(&t).is_some()
                            || record_array(&t).is_some()
                            || struct_record_array(&t).is_some()) =>
                {
                    Ok(local)
                }
                Some((local, t)) if value_array(&t).is_some() => {
                    let subs: Vec<_> = (&**subscriptLst).into_iter().cloned().collect();
                    index_alloc(ctx, local, &elem_of(&t)?, &subs)
                }
                None if ctx.native_fn.is_none() && ctx.sim.is_some() => compile_sim_array(ctx, componentRef),
                _ => Err(not_lowered("compile_array:301")),
            }
        }
        E::CALL { path, expLst, attr } if attr.isFunctionPointerCall => {
            let Absyn::Path::IDENT { name } = &**path else {
                return Err(not_lowered("compile_array:function value"));
            };
            let (outs, results) = super::c_closures::emit_call_values(ctx, name, expLst, &attr.ty, &|_| false)?;
            match (outs.first().map(|o| o.as_slice()), results.first()) {
                (Some([slot]), Some(r)) if value_array(r).is_some() || record_array(r).is_some() => Ok(*slot),
                _ => Err(not_lowered("compile_array:function value")),
            }
        }
        E::CALL { path, expLst, attr } if !attr.isFunctionPointerCall && !attr.builtin => {
            let mangled = mangle(path)?;
            let functions = ctx
                .c_function(&mangled)
                .ok_or_else(|| not_lowered("compile_array:306"))?;
            let outs = c_runtime::emit_function_call_values(ctx, &functions[&mangled], expLst, &attr.ty, &|_| false)?;
            match outs.first().map(|o| o.as_slice()) {
                Some([slot])
                    if value_array(&functions[&mangled].results[0]).is_some()
                        || record_array(&functions[&mangled].results[0]).is_some() =>
                {
                    Ok(*slot)
                }
                _ => Err(not_lowered("compile_array:310")),
            }
        }
        E::SIZE { exp, sz: None } => {
            let arr = compile_array(ctx, exp)?;
            let dst = array_slot(ctx)?;
            release(ctx, dst);
            ctx.emit(we::Instruction::LocalGet(arr));
            ctx.emit(we::Instruction::LocalGet(dst));
            ctx.emit(call("sizes_of_dimensions_base_array", &[A::P, A::P], None));
            Ok(dst)
        }
        // `{expr for i in range, ...}`: the last iterator is the outermost
        // dimension, the array filled row-major.
        E::REDUCTION {
            reductionInfo,
            expr,
            iterators,
        } if reductionInfo.foldExp.is_none() => {
            use we::Instruction as I;
            let mut expr = expr;
            let mut iters: Vec<&metamodelica::Ref<DAE::ReductionIterator>> = (&**iterators).into_iter().collect();
            // `{{x for i in a} for j in b}` is `{x for i in a, j in b}`.
            while let E::REDUCTION {
                reductionInfo,
                expr: inner,
                iterators,
            } = &**expr
                && is_array_constructor(reductionInfo)
                && !uses_iterator(iterators, &iters)?
            {
                iters = (&**iterators).into_iter().chain(iters).collect();
                expr = inner;
            }
            if iters.is_empty() || iters.iter().any(|it| it.guardExp.is_some()) {
                return Err(not_lowered("compile_array:reduction"));
            }
            let held: Vec<_> = iters.iter().map(|it| hold_iterator(ctx, it)).collect::<Result<_>>()?;
            let iters: Vec<_> = held.iter().collect();
            let elem = exp_sigty(expr)?;
            if let Some((row_elem, 1)) = scalar_array(&elem)
                && iters.len() == 1
            {
                return compile_array_rows(ctx, expr, &row_elem.clone(), iters[0]);
            }
            if c_records::struct_record(&elem).is_some() && iters.len() == 1 {
                let t = SigTy::Array {
                    elem: Arc::new(elem.clone()),
                    rank: 1,
                };
                return compile_struct_reduction(ctx, expr, &t, &elem, iters[0]);
            }
            if !matches!(elem, SigTy::Real | SigTy::Int | SigTy::Bool | SigTy::Str) {
                return Err(not_lowered("compile_array:reduction"));
            }
            let mut counts = Vec::new();
            for it in &iters {
                counts.push(iterator_count(ctx, it)?);
            }
            let dims: Vec<u32> = counts.iter().rev().copied().collect();
            let dst = array_slot_of(ctx, &elem)?;
            release_of(ctx, dst, &elem);
            match dims.len() {
                n @ (1 | 2) => {
                    ctx.emit(I::LocalGet(dst));
                    for c in &dims {
                        ctx.emit(I::LocalGet(*c));
                    }
                    let params = [A::P, A::I, A::I];
                    ctx.emit(call(
                        format!("simple_alloc_{}d_{}_array", n, short(&elem)?),
                        &params[..1 + n],
                        None,
                    ));
                }
                n => alloc_dims(ctx, dst, &elem, n, |ctx, k| {
                    ctx.emit(I::LocalGet(dims[k]));
                    Ok(())
                })?,
            }
            let idx = ctx.alloc_temp(WTy::I32);
            ctx.emit(I::I32Const(0));
            ctx.emit(I::LocalSet(idx));
            let rev: Vec<&metamodelica::Ref<DAE::ReductionIterator>> = iters.iter().rev().cloned().collect();
            super::loops::emit_red_nest(ctx, &rev, &mut |ctx| {
                if elem == SigTy::Str {
                    let s = c_runtime::emit_string(ctx, expr)?;
                    ctx.emit(I::LocalGet(dst));
                    ctx.emit(Op::PtrLoad(data_off()));
                    ctx.emit(I::LocalGet(idx));
                    ctx.emit(Op::PtrIndex(elem_size(&elem)));
                    ctx.emit(I::LocalGet(s));
                    ctx.emit(Op::PtrStore(0));
                } else {
                    ctx.emit(I::LocalGet(dst));
                    ctx.emit(Op::PtrLoad(data_off()));
                    ctx.emit(I::LocalGet(idx));
                    ctx.emit(Op::PtrIndex(elem_size(&elem)));
                    let w = compile_exp(ctx, expr)?;
                    coerce(ctx, w, elem.wty());
                    ctx.emit(c_runtime::scalar_store(elem.vty(), 0));
                }
                ctx.emit(I::LocalGet(idx));
                ctx.emit(I::I32Const(1));
                ctx.emit(I::I32Add);
                ctx.emit(I::LocalSet(idx));
                Ok(())
            })?;
            Ok(dst)
        }
        E::REDUCTION {
            reductionInfo,
            expr,
            iterators,
        } => {
            let iters: Vec<&metamodelica::Ref<DAE::ReductionIterator>> = (&**iterators).into_iter().collect();
            compile_array_fold(ctx, reductionInfo, expr, &iters)
        }
        // An array member of a record expression.
        E::RSUB { exp, fieldName, .. } => {
            let t = exp_sigty(exp)?;
            let base = c_records::compile_struct(ctx, exp)?;
            let (ptr, ft) = c_records::field(ctx, &t, base, fieldName)?;
            if value_array(&ft).is_none() {
                return Err(not_lowered("compile_array:rsub"));
            }
            Ok(ptr)
        }
        // `padAsubSubscripts`: the dimensions without a subscript are whole.
        E::ASUB { exp, sub } => {
            let t = exp_sigty(exp)?;
            let (elem, rank) = value_array(&t).ok_or_else(|| not_lowered("compile_array:asub"))?;
            let elem = elem.clone();
            let mut subs: Vec<_> = (&**sub).into_iter().cloned().collect();
            while (subs.len() as u32) < rank {
                subs.push(metamodelica::Ref::new(DAE::Subscript::WHOLEDIM));
            }
            let arr = compile_array(ctx, exp)?;
            index_alloc(ctx, arr, &elem, &subs)
        }
        E::TSUB { exp, ix, .. } => {
            let E::CALL { path, expLst, attr } = &**exp else {
                return Err(not_lowered("compile_array:tsub"));
            };
            if attr.isFunctionPointerCall || attr.builtin {
                return Err(not_lowered("compile_array:tsub"));
            }
            let mangled = mangle(path)?;
            let functions = ctx
                .c_function(&mangled)
                .ok_or_else(|| not_lowered("compile_array:tsub"))?;
            let k = usize::try_from(*ix - 1).map_err(|_| NOT_LOWERED)?;
            if functions[&mangled].results.get(k).and_then(value_array).is_none() {
                return Err(not_lowered("compile_array:tsub"));
            }
            let outs = c_runtime::emit_function_call_values(ctx, &functions[&mangled], expLst, &attr.ty, &|j| j == k)?;
            match outs.get(k).map(|o| o.as_slice()) {
                Some([slot]) => Ok(*slot),
                _ => Err(not_lowered("compile_array:tsub")),
            }
        }
        E::CALL { path, expLst, attr }
            if attr.builtin && matches!(&**path, Absyn::Path::IDENT { name } if name.as_str() == "matrix") =>
        {
            let [arg] = (&**expLst).into_iter().collect::<Vec<_>>()[..] else {
                return Err(not_lowered("compile_array:matrix"));
            };
            let elem = elem_of(&exp_sigty(arg)?)?;
            let src = compile_array(ctx, arg)?;
            let dst = array_slot_of(ctx, &elem)?;
            release_of(ctx, dst, &elem);
            ctx.emit_thread_data();
            ctx.emit(we::Instruction::LocalGet(src));
            ctx.emit(Op::CSize(elem_size(&elem)));
            ctx.emit(we::Instruction::LocalGet(dst));
            ctx.emit(call("omc_matrix_alloc", &[A::P, A::P, A::P, A::P], None));
            Ok(dst)
        }
        E::CALL { path, expLst, attr }
            if attr.builtin && matches!(&**path, Absyn::Path::IDENT { name } if name.as_str() == "vector") =>
        {
            let [arg] = (&**expLst).into_iter().collect::<Vec<_>>()[..] else {
                return Err(not_lowered("compile_array:vector"));
            };
            let elem = elem_of(&exp_sigty(arg)?)?;
            if !matches!(elem, SigTy::Real | SigTy::Int | SigTy::Bool) {
                return Err(not_lowered("compile_array:vector"));
            }
            let src = compile_array(ctx, arg)?;
            let dst = array_slot(ctx)?;
            release(ctx, dst);
            ctx.emit_thread_data();
            ctx.emit(we::Instruction::LocalGet(src));
            ctx.emit(we::Instruction::LocalGet(dst));
            ctx.emit(Op::CSize(elem_size(&elem)));
            ctx.emit(Op::CStr(dumped_exp(arg)?.as_str().into()));
            ctx.emit(call("omc_array_vector", &[A::P, A::P, A::P, A::P, A::P], None));
            Ok(dst)
        }
        // `<f>_alloc_<t>_array(&a, [&b,] &tmp)`.
        E::CALL { path, expLst, attr }
            if attr.builtin
                && matches!(&**path, Absyn::Path::IDENT { name }
                    if matches!(name.as_str(), "transpose" | "symmetric" | "diagonal" | "cross")) =>
        {
            let name = AbsynUtil::pathLastIdent(path);
            let args: Vec<&metamodelica::Ref<DAE::Exp>> = (&**expLst).into_iter().collect();
            let elem = elem_of(&exp_sigty(args.first().ok_or(NOT_LOWERED)?)?)?;
            let t = short(&elem)?;
            let exported = match name.as_str() {
                "transpose" => true,
                "cross" => t == "real",
                _ => matches!(t, "real" | "integer"),
            };
            if !exported || args.len() != if name.as_str() == "cross" { 2 } else { 1 } {
                return Err(not_lowered("compile_array:builtin"));
            }
            let srcs = args
                .iter()
                .map(|a| compile_array(ctx, a))
                .collect::<Result<Vec<u32>>>()?;
            let dst = array_slot(ctx)?;
            release(ctx, dst);
            for src in &srcs {
                ctx.emit(we::Instruction::LocalGet(*src));
            }
            ctx.emit(we::Instruction::LocalGet(dst));
            let params = [A::P, A::P, A::P];
            ctx.emit(call(format!("{name}_alloc_{t}_array"), &params[..srcs.len() + 1], None));
            Ok(dst)
        }
        // `promote_alloc_<t>_array(&a, n, &tmp)`.
        E::CALL { path, expLst, attr }
            if attr.builtin && matches!(&**path, Absyn::Path::IDENT { name } if name.as_str() == "promote") =>
        {
            let elem = elem_of(&sig_ty(&attr.ty)?)?;
            let args: Vec<&metamodelica::Ref<DAE::Exp>> = (&**expLst).into_iter().collect();
            let [a, n] = args.as_slice() else {
                return Err(not_lowered("compile_array:promote"));
            };
            let src = compile_array(ctx, a)?;
            let w = compile_exp(ctx, n)?;
            coerce(ctx, w, WTy::I32);
            // The runtime takes the number of dimensions to add.
            ctx.emit(we::Instruction::LocalGet(src));
            ctx.emit(we::Instruction::I32Load(mem_arg(0, 2)));
            ctx.emit(we::Instruction::I32Sub);
            let k = ctx.alloc_temp(WTy::I32);
            ctx.emit(we::Instruction::LocalSet(k));
            let dst = array_slot(ctx)?;
            release(ctx, dst);
            ctx.emit(we::Instruction::LocalGet(src));
            ctx.emit(we::Instruction::LocalGet(k));
            ctx.emit(we::Instruction::LocalGet(dst));
            ctx.emit(call(
                format!("promote_alloc_{}_array", short(&elem)?),
                &[A::P, A::I, A::P],
                None,
            ));
            Ok(dst)
        }
        // `cat_alloc_<t>_array(k, &tmp, n, &a1, ...)`.
        E::CALL { path, expLst, attr }
            if attr.builtin && matches!(&**path, Absyn::Path::IDENT { name } if name.as_str() == "cat") =>
        {
            use we::Instruction as I;
            let elem = elem_of(&sig_ty(&attr.ty)?)?;
            if elem == SigTy::Str {
                return Err(not_lowered("compile_array:cat"));
            }
            let args: Vec<&metamodelica::Ref<DAE::Exp>> = (&**expLst).into_iter().collect();
            let [dim, arrays @ ..] = args.as_slice() else {
                return Err(not_lowered("compile_array:cat"));
            };
            let w = compile_exp(ctx, dim)?;
            coerce(ctx, w, WTy::I32);
            let k = ctx.alloc_temp(WTy::I32);
            ctx.emit(I::LocalSet(k));
            let parts = arrays
                .iter()
                .map(|a| compile_array(ctx, a))
                .collect::<Result<Vec<u32>>>()?;
            let elts = ctx.alloc_temp(VTy::Ptr);
            ctx.emit(Op::CScratch(base_array_size() * parts.len().max(1) as u32));
            ctx.emit(I::LocalSet(elts));
            for (j, part) in parts.iter().enumerate() {
                for off in (0..base_array_size()).step_by(c_layout::ptr_size() as usize) {
                    ctx.emit(I::LocalGet(elts));
                    ctx.emit(I::LocalGet(*part));
                    ctx.emit(Op::PtrLoad(off));
                    ctx.emit(Op::PtrStore(j as u32 * base_array_size() + off));
                }
            }
            let dst = array_slot(ctx)?;
            release(ctx, dst);
            ctx.emit(I::LocalGet(k));
            ctx.emit(I::LocalGet(dst));
            ctx.emit(I::I32Const(parts.len() as i32));
            ctx.emit(I::LocalGet(elts));
            ctx.emit(Op::CSize(elem_size(&elem)));
            ctx.emit(call("omc_array_cat_alloc", &[A::I, A::P, A::I, A::P, A::P], None));
            ctx.emit_error_check();
            Ok(dst)
        }
        E::CALL { path, expLst, attr }
            if attr.builtin
                && matches!(&**path, Absyn::Path::IDENT { name } if matches!(name.as_str(), "fill" | "identity")) =>
        {
            let elem = elem_of(&sig_ty(&attr.ty)?)?;
            let args: Vec<&metamodelica::Ref<DAE::Exp>> = (&**expLst).into_iter().collect();
            let t = short(&elem)?;
            let dst = array_slot_of(ctx, &elem)?;
            if AbsynUtil::pathLastIdent(path).as_str() == "identity" {
                let ([n], "real" | "integer") = (args.as_slice(), t) else {
                    return Err(not_lowered("compile_array:identity"));
                };
                release(ctx, dst);
                let w = compile_exp(ctx, n)?;
                coerce(ctx, w, WTy::I32);
                ctx.emit(we::Instruction::LocalGet(dst));
                ctx.emit(call(format!("identity_alloc_{t}_array"), &[A::I, A::P], None));
                return Ok(dst);
            }
            let [value, dims @ ..] = args.as_slice() else {
                return Err(not_lowered("compile_array:fill"));
            };
            let name = match dims.len() {
                1 => Some("1d"),
                2 => Some("2d"),
                _ => None,
            };
            let v = match elem {
                SigTy::Str => c_runtime::emit_string(ctx, value)?,
                _ => {
                    let w = compile_exp(ctx, value)?;
                    coerce(ctx, w, elem.wty());
                    let v = ctx.alloc_temp(elem.vty());
                    ctx.emit(we::Instruction::LocalSet(v));
                    v
                }
            };
            release_of(ctx, dst, &elem);
            let size = |ctx: &mut FnCtx, k: usize| {
                let w = compile_exp(ctx, dims[k])?;
                coerce(ctx, w, WTy::I32);
                Ok(())
            };
            match name {
                Some(name) => {
                    ctx.emit(we::Instruction::LocalGet(dst));
                    for k in 0..dims.len() {
                        size(ctx, k)?;
                    }
                    let params = [A::P, A::I, A::I];
                    ctx.emit(call(
                        format!("simple_alloc_{name}_{t}_array"),
                        &params[..1 + dims.len()],
                        None,
                    ));
                }
                None => alloc_dims(ctx, dst, &elem, dims.len(), size)?,
            }
            ctx.emit(we::Instruction::LocalGet(dst));
            ctx.emit(we::Instruction::LocalGet(v));
            let a = match elem {
                SigTy::Real => A::F,
                SigTy::Str => A::P,
                _ => A::I,
            };
            ctx.emit(call(format!("fill_{t}_array"), &[A::P, a], None));
            if elem == SigTy::Str {
                c_runtime::release_string(ctx, v);
            }
            Ok(dst)
        }
        E::CAST { ty, exp } => {
            let target = sig_ty(ty)?;
            let source = exp_sigty(exp)?;
            match (scalar_array(&target), scalar_array(&source)) {
                (Some((SigTy::Real, _)), Some((SigTy::Int, _))) => {
                    let src = compile_array(ctx, exp)?;
                    let dst = array_slot(ctx)?;
                    release(ctx, dst);
                    ctx.emit(we::Instruction::LocalGet(src));
                    ctx.emit(we::Instruction::LocalGet(dst));
                    ctx.emit(call("cast_integer_array_to_real", &[A::P, A::P], None));
                    Ok(dst)
                }
                (Some((a, _)), Some((b, _))) if a == b => compile_array(ctx, exp),
                _ => Err(not_lowered("compile_array:327")),
            }
        }
        E::UNARY {
            operator: O::UMINUS_ARR { ty },
            exp,
        } => {
            let elem = match short(&elem_of(&sig_ty(ty)?)?)? {
                "boolean" => return Err(not_lowered("compile_array:335")),
                s => s,
            };
            let src = compile_array(ctx, exp)?;
            let dst = array_slot(ctx)?;
            release(ctx, dst);
            ctx.emit(we::Instruction::LocalGet(src));
            ctx.emit(we::Instruction::LocalGet(dst));
            ctx.emit(call(format!("usub_alloc_{elem}_array"), &[A::Arr, A::P], None));
            Ok(dst)
        }
        E::BINARY { exp1, operator, exp2 } => compile_array_binary(ctx, e, exp1, operator, exp2),
        E::LBINARY { exp1, operator, exp2 } => {
            let name = match operator {
                O::AND { .. } => "and_boolean_array",
                O::OR { .. } => "or_boolean_array",
                _ => return Err(not_lowered("compile_array:lbinary")),
            };
            let (a, b) = (compile_array(ctx, exp1)?, compile_array(ctx, exp2)?);
            let dst = array_slot(ctx)?;
            release(ctx, dst);
            ctx.emit(we::Instruction::LocalGet(a));
            ctx.emit(we::Instruction::LocalGet(b));
            ctx.emit(we::Instruction::LocalGet(dst));
            ctx.emit(call(name, &[A::P, A::P, A::P], None));
            Ok(dst)
        }
        E::LUNARY {
            operator: O::NOT { .. },
            exp,
        } => {
            let src = compile_array(ctx, exp)?;
            let dst = array_slot(ctx)?;
            release(ctx, dst);
            ctx.emit(we::Instruction::LocalGet(src));
            ctx.emit(we::Instruction::LocalGet(dst));
            ctx.emit(call("not_boolean_array", &[A::Arr, A::P], None));
            Ok(dst)
        }
        // A boxed array of a record built from boxed values.
        E::BOX { exp } => compile_array(ctx, exp),
        // A function value returns its array unboxed here.
        E::UNBOX { exp, .. } if matches!(&**exp, E::CALL { attr, .. } if attr.isFunctionPointerCall) => {
            compile_array(ctx, exp)
        }
        E::CALL { .. } if let Some(arg) = identity_builtin_arg(e) => compile_array(ctx, &arg),
        E::CALL { path, expLst, .. }
            if ctx.native_fn.is_none()
                && ctx.sim.is_some()
                && matches!(&**path, Absyn::Path::IDENT { name } if name.as_str() == "pre") =>
        {
            let args: Vec<&metamodelica::Ref<DAE::Exp>> = (&**expLst).into_iter().collect();
            let [arg] = args.as_slice() else {
                return Err(NOT_LOWERED);
            };
            let DAE::Exp::CREF { componentRef, .. } = &***arg else {
                return Err(NOT_LOWERED);
            };
            compile_sim_array(ctx, &pre_cref(componentRef))
        }
        E::LET { name, binding, body } => {
            let sty = exp_sigty(binding)?;
            let local = match &sty {
                SigTy::Real | SigTy::Int | SigTy::Bool => {
                    let w = compile_exp(ctx, binding)?;
                    coerce(ctx, w, sty.wty());
                    let local = ctx.alloc_temp(sty.vty());
                    ctx.emit(we::Instruction::LocalSet(local));
                    local
                }
                t if ctx.native_fn.is_some() && value_array(t).is_some() => compile_array(ctx, binding)?,
                _ => {
                    let expanded =
                        openmodelica_frontend_base::Expression::expandLets(metamodelica::Ref::new(e.clone()))?;
                    return compile_array(ctx, &expanded);
                }
            };
            let prev = ctx.locals.insert(name.to_string(), (local, sty));
            let out = compile_array(ctx, body);
            restore_local(ctx, name, prev);
            out
        }
        // `cond ? a : b`: the array of the branch taken.
        E::IFEXP {
            expCond,
            expThen,
            expElse,
        } => {
            let out = ctx.alloc_temp(VTy::Ptr);
            let c = compile_exp(ctx, expCond)?;
            coerce(ctx, c, WTy::I32);
            ctx.emit(we::Instruction::If(we::BlockType::Empty));
            let a = compile_array(ctx, expThen)?;
            ctx.emit(we::Instruction::LocalGet(a));
            ctx.emit(we::Instruction::LocalSet(out));
            ctx.emit(we::Instruction::Else);
            let b = compile_array(ctx, expElse)?;
            ctx.emit(we::Instruction::LocalGet(b));
            ctx.emit(we::Instruction::LocalSet(out));
            ctx.emit(we::Instruction::End);
            Ok(out)
        }
        // An empty array literal, `fill(0.0, 0, 2)`: its sizes are in its type.
        E::ARRAY { ty, array, .. } if array.is_empty() => {
            let t = sig_ty(ty)?;
            let elem = elem_of(&t)?;
            let dims = match const_dims(ty) {
                Ok(d) => d,
                Err(_) if matches!(t, SigTy::Array { rank: 1, .. }) => vec![0],
                Err(e) => return Err(e),
            };
            let name = match dims.len() {
                1 => "1d",
                2 => "2d",
                _ => return Err(not_lowered("compile_array:empty")),
            };
            let dst = array_slot_of(ctx, &elem)?;
            release_of(ctx, dst, &elem);
            ctx.emit(we::Instruction::LocalGet(dst));
            for d in &dims {
                ctx.emit(we::Instruction::I32Const(*d as i32));
            }
            let params = [A::P, A::I, A::I];
            ctx.emit(call(
                format!("simple_alloc_{name}_{}_array", short(&elem)?),
                &params[..1 + dims.len()],
                None,
            ));
            Ok(dst)
        }
        // The elements copied in and retained, as `<R>_array_get(a, 1, k) = r;
        // <R>_retain(...)`.
        E::ARRAY { ty, array, .. } if struct_record_array(&sig_ty(ty)?).is_some_and(|(_, rank)| rank == 1) => {
            use we::Instruction as I;
            let t = sig_ty(ty)?;
            let (elem, _) = struct_record_array(&t).ok_or(NOT_LOWERED)?;
            let elem = elem.clone();
            let size = elem_size(&elem);
            let items: Vec<&metamodelica::Ref<DAE::Exp>> = (&**array).into_iter().collect();
            if ctx.native_fn.is_none() && ctx.c_return.is_none() {
                return Err("Codegen: array outside a function or an equation not lowered");
            }
            let dst = ctx.alloc_temp(VTy::Ptr);
            ctx.c_slots.push(record_array_slot(dst, &t, &elem)?);
            ctx.emit(I::LocalGet(dst));
            ctx.emit(I::I32Const(items.len() as i32));
            ctx.emit(I::I32Const(items.len() as i32));
            ctx.emit(Op::CSize(size));
            ctx.emit(call("generic_alloc", &[A::I, A::P], Some(A::P)));
            ctx.emit(call("simple_alloc_1d_base_array", &[A::P, A::I, A::P], None));
            for (k, item) in items.iter().enumerate() {
                let src = c_records::compile_struct(ctx, item)?;
                let at = ctx.alloc_temp(VTy::Ptr);
                ctx.emit(I::LocalGet(dst));
                ctx.emit(Op::PtrLoad(data_off()));
                ctx.emit(I::I32Const(k as i32));
                ctx.emit(Op::PtrIndex(size));
                ctx.emit(I::LocalSet(at));
                c_records::copy_bytes(ctx, src, at, size);
                c_records::emit_rc(ctx, &elem, "retain", at)?;
            }
            Ok(dst)
        }
        // `alloc_<R>_array` and the record values of the elements.
        E::ARRAY { ty, array, .. } if record_array(&sig_ty(ty)?).is_some_and(|(_, rank)| rank == 1) => {
            use we::Instruction as I;
            let t = sig_ty(ty)?;
            let (elem, _) = record_array(&t).ok_or(NOT_LOWERED)?;
            let fields = flat_fields(elem).ok_or(NOT_LOWERED)?.clone();
            let layout = c_runtime::c_struct(&fields);
            let items: Vec<&metamodelica::Ref<DAE::Exp>> = (&**array).into_iter().collect();
            let dst = array_slot(ctx)?;
            release(ctx, dst);
            ctx.emit(I::LocalGet(dst));
            ctx.emit(I::I32Const(items.len() as i32));
            ctx.emit(I::I32Const(items.len() as i32));
            ctx.emit(Op::CSize(layout.size));
            ctx.emit(call("generic_alloc", &[A::I, A::P], Some(A::P)));
            ctx.emit(call("simple_alloc_1d_base_array", &[A::P, A::I, A::P], None));
            for (k, item) in items.iter().enumerate() {
                let vals = compile_flat(ctx, item, &fields)?;
                for ((off, vt), v) in layout.fields.iter().zip(&vals) {
                    ctx.emit(I::LocalGet(dst));
                    ctx.emit(Op::PtrLoad(data_off()));
                    ctx.emit(I::LocalGet(*v));
                    ctx.emit(c_runtime::scalar_store(*vt, k as u32 * layout.size + off));
                }
            }
            Ok(dst)
        }
        E::ARRAY { .. } | E::MATRIX { .. } if let Some(dst) = constant_array(ctx, e)? => Ok(dst),
        E::ARRAY {
            ty,
            scalar: true,
            array,
        } => {
            let t = sig_ty(ty)?;
            let (elem, 1) = value_array(&t).ok_or_else(|| not_lowered("compile_array:353"))? else {
                return Err(not_lowered("compile_array:354"));
            };
            let elem = elem.clone();
            let items: Vec<&metamodelica::Ref<DAE::Exp>> = (&**array).into_iter().collect();
            let dst = array_slot_of(ctx, &elem)?;
            release_of(ctx, dst, &elem);
            ctx.emit(we::Instruction::LocalGet(dst));
            ctx.emit(we::Instruction::I32Const(items.len() as i32));
            ctx.emit(call(
                format!("simple_alloc_1d_{}_array", short(&elem)?),
                &[A::P, A::I],
                None,
            ));
            for (k, item) in items.iter().enumerate() {
                // The array takes the reference of a String.
                if elem == SigTy::Str {
                    let v = c_runtime::emit_string(ctx, item)?;
                    ctx.emit(we::Instruction::LocalGet(dst));
                    ctx.emit(Op::PtrLoad(data_off()));
                    ctx.emit(we::Instruction::LocalGet(v));
                    ctx.emit(Op::PtrStore(k as u32 * c_layout::ptr_size()));
                    continue;
                }
                ctx.emit(we::Instruction::LocalGet(dst));
                ctx.emit(Op::PtrLoad(data_off()));
                let w = compile_exp(ctx, item)?;
                coerce(ctx, w, elem.wty());
                ctx.emit(c_runtime::scalar_store(elem.vty(), k as u32 * elem_size(&elem)));
            }
            Ok(dst)
        }
        E::ARRAY {
            ty,
            scalar: false,
            array,
        } if !array.is_empty() => {
            let elem = elem_of(&sig_ty(ty)?)?;
            let items: Vec<&metamodelica::Ref<DAE::Exp>> = (&**array).into_iter().collect();
            let parts = items
                .iter()
                .map(|item| compile_array(ctx, item))
                .collect::<Result<Vec<u32>>>()?;
            // The `base_array_t`s of the parts, side by side.
            let elts = ctx.alloc_temp(VTy::Ptr);
            ctx.emit(Op::CScratch(base_array_size() * parts.len() as u32));
            ctx.emit(we::Instruction::LocalSet(elts));
            for (k, part) in parts.iter().enumerate() {
                for off in (0..base_array_size()).step_by(c_layout::ptr_size() as usize) {
                    ctx.emit(we::Instruction::LocalGet(elts));
                    ctx.emit(we::Instruction::LocalGet(*part));
                    ctx.emit(Op::PtrLoad(off));
                    ctx.emit(Op::PtrStore(k as u32 * base_array_size() + off));
                }
            }
            let dst = array_slot(ctx)?;
            release(ctx, dst);
            ctx.emit(we::Instruction::LocalGet(dst));
            ctx.emit(we::Instruction::I32Const(parts.len() as i32));
            ctx.emit(we::Instruction::LocalGet(elts));
            ctx.emit(Op::CSize(elem_size(&elem)));
            ctx.emit(call("omc_array_alloc_arrays", &[A::P, A::I, A::P, A::P], None));
            ctx.emit_error_check();
            Ok(dst)
        }
        E::MATRIX { ty, matrix, .. } => {
            let elem = elem_of(&sig_ty(ty)?)?;
            let rows: Vec<Vec<metamodelica::Ref<DAE::Exp>>> = (&**matrix)
                .into_iter()
                .map(|r| (&**r).into_iter().cloned().collect())
                .collect();
            let cols = rows.first().map_or(0, |r| r.len());
            // An empty matrix is Real[0, 1], as in `daeExpMatrix`.
            if cols == 0 && rows.len() <= 1 {
                let dst = array_slot(ctx)?;
                release(ctx, dst);
                ctx.emit(we::Instruction::LocalGet(dst));
                ctx.emit(we::Instruction::I32Const(0));
                ctx.emit(we::Instruction::I32Const(1));
                ctx.emit(call(
                    format!("simple_alloc_2d_{}_array", short(&elem)?),
                    &[A::P, A::I, A::I],
                    None,
                ));
                return Ok(dst);
            }
            if rows.is_empty() || cols == 0 || rows.iter().any(|r| r.len() != cols) {
                return Err(not_lowered("compile_array:416"));
            }
            let dst = array_slot(ctx)?;
            release(ctx, dst);
            ctx.emit(we::Instruction::LocalGet(dst));
            ctx.emit(we::Instruction::I32Const(rows.len() as i32));
            ctx.emit(we::Instruction::I32Const(cols as i32));
            ctx.emit(call(
                format!("simple_alloc_2d_{}_array", short(&elem)?),
                &[A::P, A::I, A::I],
                None,
            ));
            for (i, row) in rows.iter().enumerate() {
                for (j, item) in row.iter().enumerate() {
                    ctx.emit(we::Instruction::LocalGet(dst));
                    ctx.emit(Op::PtrLoad(data_off()));
                    let w = compile_exp(ctx, item)?;
                    coerce(ctx, w, elem.wty());
                    ctx.emit(c_runtime::scalar_store(
                        elem.vty(),
                        (i * cols + j) as u32 * elem_size(&elem),
                    ));
                }
            }
            Ok(dst)
        }
        E::RANGE { ty, start, step, stop } => {
            let elem = elem_of(&sig_ty(ty)?)?;
            let (name, w) = match elem {
                SigTy::Real => ("real", WTy::F64),
                SigTy::Int => ("integer", WTy::I32),
                _ => return Err(not_lowered("compile_array:447")),
            };
            let dst = array_slot(ctx)?;
            release(ctx, dst);
            ctx.emit(we::Instruction::LocalGet(dst));
            let v = compile_exp(ctx, start)?;
            coerce(ctx, v, w);
            match step {
                Some(s) => {
                    let v = compile_exp(ctx, s)?;
                    coerce(ctx, v, w);
                }
                None if w == WTy::F64 => ctx.emit(we::Instruction::F64Const(1.0f64.into())),
                None => ctx.emit(we::Instruction::I32Const(1)),
            }
            let v = compile_exp(ctx, stop)?;
            coerce(ctx, v, w);
            let s = if w == WTy::F64 { A::F } else { A::I };
            ctx.emit(call(format!("create_{name}_array_from_range"), &[A::P, s, s, s], None));
            Ok(dst)
        }
        _ => {
            let what = match e {
                E::CALL { path, .. } => format!("call of {}", AbsynUtil::pathLastIdent(path)),
                other => exp_variant_name(other).to_string(),
            };
            note_decline(|| format!("array expression {what}"));
            Err(NOT_LOWERED)
        }
    }
}

fn compile_array_binary(
    ctx: &mut FnCtx,
    e: &DAE::Exp,
    e1: &DAE::Exp,
    op: &DAE::Operator,
    e2: &DAE::Exp,
) -> Result<u32> {
    use DAE::Operator as O;
    let (ty, form) = match op {
        O::ADD_ARR { ty } => (ty, "add_alloc_{t}_array"),
        O::SUB_ARR { ty } => (ty, "sub_alloc_{t}_array"),
        O::MUL_ARR { ty } => (ty, "mul_alloc_{t}_array"),
        O::DIV_ARR { ty } => (ty, "div_alloc_{t}_array"),
        O::MUL_ARRAY_SCALAR { ty } => (ty, "mul_alloc_{t}_array_scalar"),
        O::ADD_ARRAY_SCALAR { ty } => (ty, "add_alloc_{t}_array_scalar"),
        O::SUB_SCALAR_ARRAY { ty } => (ty, "sub_alloc_scalar_{t}_array"),
        O::DIV_ARRAY_SCALAR { ty } => (ty, "division_alloc_{t}_array_scalar"),
        O::DIV_SCALAR_ARRAY { ty } => (ty, "div_alloc_scalar_{t}_array"),
        O::MUL_MATRIX_PRODUCT { ty } => (ty, "mul_alloc_{t}_matrix_product_smart"),
        O::POW_ARRAY_SCALAR { ty, .. } => (ty, "pow_alloc_{t}_array_scalar"),
        O::POW_SCALAR_ARRAY { ty, .. } => (ty, "pow_alloc_scalar_{t}_array"),
        O::POW_ARR2 { ty, .. } => (ty, "pow_alloc_{t}_array"),
        _ => return Err(not_lowered("compile_array_binary:494")),
    };
    let elem = match elem_of(&sig_ty(ty)?)? {
        SigTy::Real => SigTy::Real,
        SigTy::Int => SigTy::Int,
        _ => return Err(not_lowered("compile_array_binary:499")),
    };
    let t = short(&elem)?;
    // The C runtime has no Integer form of these.
    if elem == SigTy::Int && matches!(op, O::DIV_ARR { .. } | O::POW_SCALAR_ARRAY { .. } | O::POW_ARR2 { .. }) {
        return Err(not_lowered("compile_array_binary:509"));
    }
    let name = form.replace("{t}", t);
    let is_array = |x: &DAE::Exp| exp_sigty(x).is_ok_and(|s| scalar_array(&s).is_some());
    // The array operand first for `mul_alloc_<t>_array_scalar` and
    // `add_alloc_<t>_array_scalar`, as the template orders them.
    let (a, b) = match op {
        O::MUL_ARRAY_SCALAR { .. } | O::ADD_ARRAY_SCALAR { .. } if !is_array(e1) => (e2, e1),
        _ => (e1, e2),
    };
    let mut kinds = Vec::new();
    let mut vals = Vec::new();
    for x in [a, b] {
        if is_array(x) {
            vals.push((compile_array(ctx, x)?, true));
            kinds.push(A::Arr);
        } else {
            let w = compile_exp(ctx, x)?;
            coerce(ctx, w, elem.wty());
            let local = ctx.alloc_temp(elem.vty());
            ctx.emit(we::Instruction::LocalSet(local));
            vals.push((local, false));
            kinds.push(if elem == SigTy::Real { A::F } else { A::I });
        }
    }
    // `arraySizeCheck` of an element-wise operation.
    if matches!(
        op,
        O::ADD_ARR { .. } | O::SUB_ARR { .. } | O::MUL_ARR { .. } | O::DIV_ARR { .. } | O::POW_ARR2 { .. }
    ) && !openmodelica_frontend_base::Expression::sameArraySize(
        metamodelica::Ref::new(e1.clone()),
        metamodelica::Ref::new(e2.clone()),
    )? {
        ctx.emit_thread_data();
        ctx.emit(we::Instruction::LocalGet(vals[0].0));
        ctx.emit(we::Instruction::LocalGet(vals[1].0));
        ctx.emit(Op::CStr(dumped_exp(e)?.as_str().into()));
        ctx.emit(call("check_base_array_same_size", &[A::P, A::Arr, A::Arr, A::P], None));
        ctx.emit_error_check();
    }
    let dst = array_slot(ctx)?;
    release(ctx, dst);
    ctx.emit(we::Instruction::LocalGet(dst));
    let division = matches!(op, O::DIV_ARRAY_SCALAR { .. });
    if division {
        ctx.emit_thread_data();
    }
    for (local, _) in &vals {
        ctx.emit(we::Instruction::LocalGet(*local));
    }
    let mut params = Vec::new();
    if division {
        params.push(A::P);
    }
    params.extend(kinds);
    if division {
        ctx.emit(Op::CStr(dumped_exp(e2)?.as_str().into()));
        params.push(A::P);
    }
    // In an equation, the checks of `DIVISION_SIM`, e.g. 0/0 is 0 during
    // initialization.
    let name = match division
        && elem == SigTy::Real
        && ctx.native_fn.is_none()
        && ctx.sim()?.c_context == c_data::CContext::Simulation
        && !ctx.sim()?.jacobian
    {
        true => {
            ctx.emit(Op::CInts([1, ctx.eq].into()));
            ctx.emit_c_base(c_data::CRegion::Info)?;
            ctx.emit(we::Instruction::I32Load(mem_arg(c_data::no_throw_div_zero(), 2)));
            super::sizes::emit_sim_time(ctx)?;
            super::errors::emit_initial_flag(ctx)?;
            params.extend([A::P, A::I, A::F, A::I]);
            format!("{name}_sim")
        }
        false => name,
    };
    ctx.emit(call(name, &params, Some(A::Arr)));
    if matches!(op, O::MUL_MATRIX_PRODUCT { .. }) {
        ctx.emit_error_check();
    }
    Ok(dst)
}

/// `mul_<t>_scalar_product(a, b)`.
pub(super) fn compile_scalar_product(ctx: &mut FnCtx, e1: &DAE::Exp, e2: &DAE::Exp, ty: &DAE::Type) -> Result<WTy> {
    let t = sig_ty(ty)?;
    let elem = scalar_array(&t).map(|(e, _)| e.clone()).unwrap_or(t);
    let (name, r) = match elem {
        SigTy::Real => ("mul_real_scalar_product", A::F),
        SigTy::Int => ("mul_integer_scalar_product", A::I),
        _ => return Err(not_lowered("compile_scalar_product:578")),
    };
    let a = compile_array(ctx, e1)?;
    let b = compile_array(ctx, e2)?;
    ctx.emit(we::Instruction::LocalGet(a));
    ctx.emit(we::Instruction::LocalGet(b));
    ctx.emit(call(name, &[A::Arr, A::Arr], Some(r)));
    Ok(elem.wty())
}

/// Push the address of the element of the array at `arr` that the 1-based
/// `subs` select, as `omc_array_index1`/`omc_array_index2` and
/// `calc_base_index_va` find it: a subscript out of bounds reports with
/// `omc_array_bounds_error` and leaves.
pub(super) fn emit_element_addr(
    ctx: &mut FnCtx,
    arr: u32,
    elem: &SigTy,
    subs: &[metamodelica::Ref<DAE::Exp>],
) -> Result<()> {
    use we::Instruction as I;
    let fixed = ctx.native_fn.as_ref().and_then(|f| f.fixed_arrays.get(&arr)).cloned();
    // Its sizes are constant: constant subscripts need no check.
    if let Some((dims, data)) = &fixed
        && subs.len() == dims.len()
    {
        let mut flat = Some(0i64);
        for (s, d) in subs.iter().zip(dims) {
            flat = match (&**s, flat) {
                (DAE::Exp::ICONST { integer }, Some(f)) if *integer >= 1 && *integer <= *d => {
                    Some(f * *d as i64 + *integer as i64 - 1)
                }
                _ => None,
            };
        }
        if let Some(f) = flat {
            ctx.emit(I::LocalGet(*data));
            ctx.emit(I::I32Const(f as i32));
            ctx.emit(Op::PtrIndex(elem_size(elem)));
            return Ok(());
        }
    }
    let index = ctx.alloc_temp(WTy::I32);
    let sub = ctx.alloc_temp(WTy::I32);
    let dim = ctx.alloc_temp(WTy::I32);
    for (k, s) in subs.iter().enumerate() {
        let size = fixed.as_ref().and_then(|(dims, _)| dims.get(k).copied());
        emit_subscript_index(ctx, s)?;
        ctx.emit(I::I32Const(1));
        ctx.emit(I::I32Sub);
        ctx.emit(I::LocalSet(sub));
        match size {
            Some(size) => ctx.emit(I::I32Const(size)),
            None => {
                ctx.emit(I::LocalGet(arr));
                ctx.emit(Op::PtrLoad(dim_size_off()));
                ctx.emit(I::I32Load(mem_arg(4 * k as u32, 2)));
            }
        }
        ctx.emit(I::LocalSet(dim));
        let in_bounds =
            matches!((&**s, size), (DAE::Exp::ICONST { integer }, Some(size)) if (1..=size).contains(integer));
        if !in_bounds {
            ctx.emit(I::LocalGet(sub));
            ctx.emit(I::LocalGet(dim));
            ctx.emit(I::I32GeU);
            c_runtime::emit_unlikely_if(ctx, we::BlockType::Empty);
            ctx.emit(I::I32Const(k as i32 + 1));
            ctx.emit(I::LocalGet(dim));
            ctx.emit(I::LocalGet(sub));
            ctx.emit(I::I32Const(1));
            ctx.emit(I::I32Add);
            ctx.emit(call("omc_array_bounds_error", &[A::I, A::I, A::I], Some(A::P)));
            ctx.emit(I::Drop);
            ctx.emit_error_check();
            ctx.emit(I::End);
        }
        ctx.emit(I::LocalGet(sub));
        if k > 0 {
            ctx.emit(I::LocalGet(index));
            ctx.emit(I::LocalGet(dim));
            ctx.emit(I::I32Mul);
            ctx.emit(I::I32Add);
        }
        ctx.emit(I::LocalSet(index));
    }
    match &fixed {
        Some((_, data)) => ctx.emit(I::LocalGet(*data)),
        None => {
            ctx.emit(I::LocalGet(arr));
            ctx.emit(Op::PtrLoad(data_off()));
        }
    }
    ctx.emit(I::LocalGet(index));
    ctx.emit(Op::PtrIndex(elem_size(elem)));
    Ok(())
}

/// The element of a variable of the function, if `cref` subscripts every
/// dimension of an array of scalars.
fn element_of(ctx: &FnCtx, cref: &DAE::ComponentRef) -> Option<(u32, SigTy, Vec<metamodelica::Ref<DAE::Exp>>)> {
    let DAE::ComponentRef::CREF_IDENT {
        ident, subscriptLst, ..
    } = cref
    else {
        return None;
    };
    let (local, t) = ctx.locals.get(ident.as_str())?;
    let (elem, rank) = value_array(t)?;
    if subscriptLst.is_empty() || !is_scalar_index(subscriptLst, rank) {
        return None;
    }
    Some((*local, elem.clone(), index_subscripts(subscriptLst, rank).ok()?))
}

/// Read a variable of the function: `None` if it is not an array of scalars.
pub(super) fn compile_cref(ctx: &mut FnCtx, cref: &DAE::ComponentRef) -> Result<Option<WTy>> {
    let DAE::ComponentRef::CREF_IDENT { ident, .. } = cref else {
        return Ok(None);
    };
    if !ctx
        .locals
        .get(ident.as_str())
        .is_some_and(|(_, t)| matches!(t, SigTy::Array { .. }))
    {
        return Ok(None);
    }
    let (arr, elem, subs) = element_of(ctx, cref).ok_or_else(|| not_lowered("compile_cref:680"))?;
    if elem == SigTy::Str {
        return Err(not_lowered("compile_cref:string"));
    }
    emit_element_addr(ctx, arr, &elem, &subs)?;
    ctx.emit(c_runtime::scalar_load(elem.vty(), 0));
    Ok(Some(elem.wty()))
}

/// Push the String that `cref`, an element of a String array of the
/// function, holds: `None` if `cref` is no such element.
pub(super) fn string_element(ctx: &mut FnCtx, cref: &DAE::ComponentRef) -> Result<Option<()>> {
    match element_of(ctx, cref) {
        Some((arr, SigTy::Str, subs)) => {
            emit_element_addr(ctx, arr, &SigTy::Str, &subs)?;
            ctx.emit(Op::PtrLoad(0));
            Ok(Some(()))
        }
        _ => Ok(None),
    }
}

/// Push the String `exp[sub]` of a String array expression.
pub(super) fn string_asub(
    ctx: &mut FnCtx,
    exp: &DAE::Exp,
    sub: &List<metamodelica::Ref<DAE::Subscript>>,
) -> Result<()> {
    let t = exp_sigty(exp)?;
    let Some((SigTy::Str, rank)) = value_array(&t) else {
        return Err(not_lowered("string_asub"));
    };
    if !is_scalar_index(sub, rank) {
        return Err(not_lowered("string_asub"));
    }
    let subs = index_subscripts(sub, rank)?;
    let arr = compile_array(ctx, exp)?;
    emit_element_addr(ctx, arr, &SigTy::Str, &subs)?;
    ctx.emit(Op::PtrLoad(0));
    Ok(())
}

/// An array of records of scalars (`Complex[:]`): a `base_array_t` over the
/// C structs.
pub(crate) fn record_array(t: &SigTy) -> Option<(&SigTy, u32)> {
    match t {
        SigTy::Array { elem, rank } if flat_fields(elem).is_some() => Some((elem, *rank)),
        _ => None,
    }
}

/// An array of records with arrays or Strings, which a function takes as an
/// input and only reads.
pub(crate) fn struct_record_array(t: &SigTy) -> Option<(&SigTy, u32)> {
    match t {
        SigTy::Array { elem, rank } if c_records::struct_record(elem).is_some() => Some((elem, *rank)),
        _ => None,
    }
}

/// `alloc_<R>_array` of a variable of the function: the elements built by
/// `<R>_construct_p`, then the binding copied in: the array `input` if it is
/// bound from outside.
pub(super) fn init_record_array(
    ctx: &mut FnCtx,
    v: &SimCodeFunction::Variable::Variable,
    slot: u32,
    input: Option<u32>,
) -> Result<()> {
    use we::Instruction as I;
    let SimCodeFunction::Variable::Variable::VARIABLE { value, .. } = v else {
        return Err(not_lowered("init_record_array"));
    };
    let (_, t) = var_name_ty(v)?;
    let (elem, _) = record_array(&t)
        .or_else(|| struct_record_array(&t))
        .ok_or(NOT_LOWERED)?;
    let elem = elem.clone();
    let structs = struct_record_array(&t).is_some();
    let size = elem_size(&elem);
    let dims = var_array_dims(v)?;
    if dims.iter().any(|d| matches!(&**d, DAE::Dimension::DIM_UNKNOWN)) {
        let Some(rhs) = value else {
            ctx.emit(I::LocalGet(slot));
            ctx.emit(I::I32Const(dims.len() as i32));
            ctx.emit(call("generic_array_create_flexible", &[A::P, A::I], None));
            return Ok(());
        };
        let src = input.map_or_else(|| compile_array(ctx, rhs), Ok)?;
        if structs {
            return c_records::copy_record_array(ctx, "generic_array_alloc_copy", src, slot, &elem);
        }
        ctx.emit(I::LocalGet(src));
        ctx.emit(I::LocalGet(slot));
        ctx.emit(Op::CSize(size));
        ctx.emit(call("omc_array_alloc_copy_p", &[A::P, A::P, A::P], None));
        return Ok(());
    }
    let name = match dims.len() {
        1 => "1d",
        2 => "2d",
        _ => return Err(not_lowered("init_record_array")),
    };
    let n = ctx.alloc_temp(WTy::I32);
    ctx.emit(I::I32Const(1));
    ctx.emit(I::LocalSet(n));
    let mut sizes = Vec::new();
    for d in &dims {
        emit_dim_value(ctx, d)?;
        let s = ctx.alloc_temp(WTy::I32);
        ctx.emit(I::LocalTee(s));
        ctx.emit(I::LocalGet(n));
        ctx.emit(I::I32Mul);
        ctx.emit(I::LocalSet(n));
        sizes.push(s);
    }
    ctx.emit(I::LocalGet(slot));
    for s in &sizes {
        ctx.emit(I::LocalGet(*s));
    }
    ctx.emit(I::LocalGet(n));
    ctx.emit(Op::CSize(size));
    ctx.emit(call("generic_alloc", &[A::I, A::P], Some(A::P)));
    let params = [A::P, A::I, A::I, A::P];
    let mut ps = params[..1 + sizes.len()].to_vec();
    ps.push(A::P);
    ctx.emit(call(format!("simple_alloc_{name}_base_array"), &ps, None));
    // `<R>_construct_p(threadData, &a[k])` for each element.
    let k = ctx.alloc_temp(WTy::I32);
    ctx.emit(I::I32Const(0));
    ctx.emit(I::LocalSet(k));
    ctx.emit(I::Block(we::BlockType::Empty));
    ctx.emit(I::Loop(we::BlockType::Empty));
    ctx.emit(I::LocalGet(k));
    ctx.emit(I::LocalGet(n));
    ctx.emit(I::I32GeS);
    ctx.emit(I::BrIf(1));
    ctx.emit_thread_data();
    ctx.emit(I::LocalGet(slot));
    ctx.emit(Op::PtrLoad(data_off()));
    ctx.emit(I::LocalGet(k));
    ctx.emit(Op::PtrIndex(size));
    ctx.emit(call(
        format!("{}_construct_p", c_records::c_type(&elem)?),
        &[A::P, A::P],
        None,
    ));
    ctx.emit(I::LocalGet(k));
    ctx.emit(I::I32Const(1));
    ctx.emit(I::I32Add);
    ctx.emit(I::LocalSet(k));
    ctx.emit(I::Br(0));
    ctx.emit(I::End);
    ctx.emit(I::End);
    if let Some(rhs) = value {
        let src = input.map_or_else(|| compile_array(ctx, rhs), Ok)?;
        match structs {
            true => c_records::copy_record_array(ctx, "generic_array_copy_data", src, slot, &elem)?,
            false => copy_data(ctx, src, slot, &elem),
        }
    }
    Ok(())
}

/// The fields of element `a[i, ...]` of a variable of the function that is an
/// array of records of scalars, in new locals; `None` if `cref` is no such
/// element.
pub(super) fn record_element_values(
    ctx: &mut FnCtx,
    cref: &DAE::ComponentRef,
    fields: &FlatFields,
) -> Result<Option<Vec<u32>>> {
    let Some((arr, elem, subs)) = record_element(ctx, cref) else {
        return Ok(None);
    };
    let layout = c_runtime::c_struct(flat_fields(&elem).ok_or(NOT_LOWERED)?);
    if layout.fields.len() != fields.len() {
        return Err(not_lowered("record_element_values"));
    }
    emit_element_addr(ctx, arr, &elem, &subs)?;
    let at = ctx.alloc_temp(VTy::Ptr);
    ctx.emit(we::Instruction::LocalSet(at));
    let mut out = Vec::new();
    for (off, vt) in &layout.fields {
        let v = ctx.alloc_temp(*vt);
        ctx.emit(we::Instruction::LocalGet(at));
        ctx.emit(c_runtime::scalar_load(*vt, *off));
        ctx.emit(we::Instruction::LocalSet(v));
        out.push(v);
    }
    Ok(Some(out))
}

/// The array local, element type and subscripts of `cref` if it is a whole
/// element of an array of records of scalars of the function.
fn record_element(ctx: &FnCtx, cref: &DAE::ComponentRef) -> Option<(u32, SigTy, Vec<metamodelica::Ref<DAE::Exp>>)> {
    let DAE::ComponentRef::CREF_IDENT {
        ident, subscriptLst, ..
    } = cref
    else {
        return None;
    };
    let (local, t) = ctx.locals.get(ident.as_str())?;
    let (elem, rank) = record_array(t)?;
    if subscriptLst.is_empty() || !is_scalar_index(subscriptLst, rank) {
        return None;
    }
    Some((*local, elem.clone(), index_subscripts(subscriptLst, rank).ok()?))
}

/// `R_array_get1(a, 1, i).f` of a variable `a` of the function that is an
/// array of records of scalars; `None` if `cref` is not such a member.
pub(super) fn compile_record_element_member(ctx: &mut FnCtx, cref: &DAE::ComponentRef) -> Result<Option<WTy>> {
    let DAE::ComponentRef::CREF_QUAL {
        ident,
        subscriptLst,
        componentRef,
        ..
    } = cref
    else {
        return Ok(None);
    };
    let Some((arr, t)) = ctx.locals.get(ident.as_str()).cloned() else {
        return Ok(None);
    };
    let Some((elem, rank)) = record_array(&t) else {
        return Ok(None);
    };
    let elem = elem.clone();
    let DAE::ComponentRef::CREF_IDENT {
        ident: field,
        subscriptLst: field_subs,
        ..
    } = &**componentRef
    else {
        return Err(not_lowered("compile_record_element_member"));
    };
    if !field_subs.is_empty() || !is_scalar_index(subscriptLst, rank) {
        return Err(not_lowered("compile_record_element_member"));
    }
    let fields = flat_fields(&elem).ok_or(NOT_LOWERED)?.clone();
    let k = fields
        .iter()
        .position(|(n, _)| n.as_str() == field.as_str())
        .ok_or_else(|| not_lowered("compile_record_element_member"))?;
    let off = c_runtime::c_struct(&fields).fields[k].0;
    let subs = index_subscripts(subscriptLst, rank)?;
    emit_element_addr(ctx, arr, &elem, &subs)?;
    let ft = fields[k].1.clone();
    ctx.emit(c_runtime::scalar_load(ft.vty(), off));
    Ok(Some(ft.wty()))
}

/// `a[i, ...]` of an array expression.
pub(super) fn compile_asub(
    ctx: &mut FnCtx,
    exp: &DAE::Exp,
    sub: &List<metamodelica::Ref<DAE::Subscript>>,
) -> Result<WTy> {
    let t = exp_sigty(exp)?;
    let (elem, rank) = scalar_array(&t).ok_or_else(|| not_lowered("compile_asub:693"))?;
    let elem = elem.clone();
    if !is_scalar_index(sub, rank) {
        note_decline(|| {
            let e = DAE::Exp::ASUB {
                exp: metamodelica::Ref::new(exp.clone()),
                sub: sub.clone(),
            };
            format!("{} as a scalar", dumped_exp(&e).unwrap_or_default())
        });
        return Err(NOT_LOWERED);
    }
    let subs = index_subscripts(sub, rank)?;
    let arr = compile_array(ctx, exp)?;
    emit_unchecked_element_addr(ctx, arr, &elem, &subs)?;
    ctx.emit(c_runtime::scalar_load(elem.vty(), 0));
    Ok(elem.wty())
}

/// The address of an element as `<type>_get`, `<type>_get_2D`, ... find it:
/// the subscripts are not checked.
fn emit_unchecked_element_addr(
    ctx: &mut FnCtx,
    arr: u32,
    elem: &SigTy,
    subs: &[metamodelica::Ref<DAE::Exp>],
) -> Result<()> {
    use we::Instruction as I;
    let index = ctx.alloc_temp(WTy::I32);
    ctx.emit(I::I32Const(0));
    ctx.emit(I::LocalSet(index));
    for (k, s) in subs.iter().enumerate() {
        ctx.emit(I::LocalGet(index));
        ctx.emit(I::LocalGet(arr));
        ctx.emit(Op::PtrLoad(dim_size_off()));
        ctx.emit(I::I32Load(mem_arg(4 * k as u32, 2)));
        ctx.emit(I::I32Mul);
        emit_subscript_index(ctx, s)?;
        ctx.emit(I::I32Const(1));
        ctx.emit(I::I32Sub);
        ctx.emit(I::I32Add);
        ctx.emit(I::LocalSet(index));
    }
    ctx.emit(I::LocalGet(arr));
    ctx.emit(Op::PtrLoad(data_off()));
    ctx.emit(I::LocalGet(index));
    ctx.emit(Op::PtrIndex(elem_size(elem)));
    Ok(())
}

/// `size(a, d)` as `size_of_dimension_base_array`.
pub(super) fn compile_size(ctx: &mut FnCtx, exp: &DAE::Exp, sz: Option<&DAE::Exp>) -> Result<()> {
    let Some(d) = sz else {
        return Err(not_lowered("compile_size:708"));
    };
    let arr = compile_array(ctx, exp)?;
    ctx.emit(we::Instruction::LocalGet(arr));
    let w = compile_exp(ctx, d)?;
    coerce(ctx, w, WTy::I32);
    ctx.emit(call("omc_array_size_p", &[A::P, A::I], Some(A::I)));
    Ok(())
}

/// The builtins that reduce one array to a scalar.
pub(super) fn compile_builtin(
    ctx: &mut FnCtx,
    name: &str,
    args: &[&metamodelica::Ref<DAE::Exp>],
) -> Result<Option<SigTy>> {
    if let ([a], "scalar") = (args, name) {
        let Ok(t) = exp_sigty(a) else { return Ok(None) };
        let Some((elem, _)) = value_array(&t) else {
            return Ok(None);
        };
        let elem = elem.clone();
        let arr = compile_array(ctx, a)?;
        let r = match elem {
            SigTy::Real => A::F,
            SigTy::Str => A::P,
            _ => A::I,
        };
        ctx.emit(we::Instruction::LocalGet(arr));
        ctx.emit(call(format!("scalar_{}_array", short(&elem)?), &[A::P], Some(r)));
        return Ok(Some(elem));
    }
    if let ([a], "argmin" | "argmax") = (args, name) {
        let arr = compile_array(ctx, a)?;
        ctx.emit(we::Instruction::LocalGet(arr));
        ctx.emit(call(format!("{name}_real_array"), &[A::Arr], Some(A::I)));
        return Ok(Some(SigTy::Int));
    }
    let ([a], "sum" | "product" | "min" | "max") = (args, name) else {
        return Ok(None);
    };
    let Ok(t) = exp_sigty(a) else { return Ok(None) };
    let Some((elem, _)) = scalar_array(&t) else {
        return Ok(None);
    };
    let elem = elem.clone();
    let r = match (&elem, name) {
        (SigTy::Real, _) => A::F,
        (SigTy::Int, _) | (SigTy::Bool, "min" | "max") => A::I,
        _ => return Err(not_lowered("compile_builtin:735")),
    };
    let arr = compile_array(ctx, a)?;
    ctx.emit(we::Instruction::LocalGet(arr));
    ctx.emit(call(format!("{name}_{}_array", short(&elem)?), &[A::Arr], Some(r)));
    Ok(Some(elem))
}

/// Assign to a variable of the function that is an array of scalars, or to one
/// of its elements; `false` for another target.
pub(super) fn assign(ctx: &mut FnCtx, cref: &DAE::ComponentRef, rhs: &DAE::Exp) -> Result<bool> {
    let DAE::ComponentRef::CREF_IDENT {
        ident, subscriptLst, ..
    } = cref
    else {
        return Ok(false);
    };
    let Some((local, t)) = ctx.locals.get(ident.as_str()).cloned() else {
        return Ok(false);
    };
    if !matches!(t, SigTy::Array { .. }) {
        return Ok(false);
    }
    // `<R>_array_copy_data(rhs, a)`.
    if struct_record_array(&t).is_some() && subscriptLst.is_empty() {
        let src = compile_array(ctx, rhs)?;
        c_records::copy_member(ctx, &t, src, local)?;
        return Ok(true);
    }
    if let Some((elem, _)) = record_array(&t) {
        let elem = elem.clone();
        if subscriptLst.is_empty() {
            let src = compile_array(ctx, rhs)?;
            copy_data(ctx, src, local, &elem);
            return Ok(true);
        }
        // `R_copy(rhs, a[i])`.
        let (arr, _, subs) = record_element(ctx, cref).ok_or_else(|| not_lowered("assign:record element"))?;
        let fields = flat_fields(&elem).ok_or(NOT_LOWERED)?.clone();
        let vals = compile_flat(ctx, rhs, &fields)?;
        let layout = c_runtime::c_struct(&fields);
        emit_element_addr(ctx, arr, &elem, &subs)?;
        let at = ctx.alloc_temp(VTy::Ptr);
        ctx.emit(we::Instruction::LocalSet(at));
        for ((off, vt), v) in layout.fields.iter().zip(&vals) {
            ctx.emit(we::Instruction::LocalGet(at));
            ctx.emit(we::Instruction::LocalGet(*v));
            ctx.emit(c_runtime::scalar_store(*vt, *off));
        }
        return Ok(true);
    }
    if subscriptLst.is_empty() {
        let elem = elem_of(&t)?;
        // `fillArrayFromRange`.
        if let DAE::Exp::RANGE { start, step, stop, .. } = rhs {
            let (name, w) = match elem {
                SigTy::Real => ("real", WTy::F64),
                SigTy::Int => ("integer", WTy::I32),
                _ => return Err(not_lowered("assign:761")),
            };
            ctx.emit(we::Instruction::LocalGet(local));
            for e in [Some(start), step.as_ref(), Some(stop)] {
                match e {
                    Some(e) => {
                        let v = compile_exp(ctx, e)?;
                        coerce(ctx, v, w);
                    }
                    None if w == WTy::F64 => ctx.emit(we::Instruction::F64Const(1.0f64.into())),
                    None => ctx.emit(we::Instruction::I32Const(1)),
                }
            }
            let a = if w == WTy::F64 { A::F } else { A::I };
            ctx.emit(call(format!("fill_{name}_array_from_range"), &[A::P, a, a, a], None));
            return Ok(true);
        }
        let src = compile_array(ctx, rhs)?;
        copy_data(ctx, src, local, &elem);
        return Ok(true);
    }
    let Some((arr, elem, subs)) = element_of(ctx, cref) else {
        let elem = elem_of(&t)?;
        let src = compile_array(ctx, rhs)?;
        indexed_assign(ctx, src, local, &elem, subscriptLst)?;
        return Ok(true);
    };
    // The element takes the new String and drops the old.
    if elem == SigTy::Str {
        use we::Instruction as I;
        let value = c_runtime::emit_string(ctx, rhs)?;
        let (addr, old) = (ctx.alloc_temp(VTy::Ptr), ctx.alloc_temp(VTy::Ptr));
        emit_element_addr(ctx, arr, &elem, &subs)?;
        ctx.emit(I::LocalTee(addr));
        ctx.emit(Op::PtrLoad(0));
        ctx.emit(I::LocalSet(old));
        ctx.emit(I::LocalGet(addr));
        ctx.emit(I::LocalGet(value));
        ctx.emit(Op::PtrStore(0));
        c_runtime::release_string(ctx, old);
        return Ok(true);
    }
    let w = compile_exp(ctx, rhs)?;
    coerce(ctx, w, elem.wty());
    let value = ctx.alloc_temp(elem.vty());
    ctx.emit(we::Instruction::LocalSet(value));
    emit_element_addr(ctx, arr, &elem, &subs)?;
    ctx.emit(we::Instruction::LocalGet(value));
    ctx.emit(c_runtime::scalar_store(elem.vty(), 0));
    Ok(true)
}

/// A scalar output of a tuple assignment, in `value` of type `wty`, into an
/// element of an array of the function; `false` for another target.
pub(super) fn store_element(ctx: &mut FnCtx, cref: &DAE::ComponentRef, value: u32, wty: WTy) -> Result<bool> {
    let Some((arr, elem, subs)) = element_of(ctx, cref) else {
        return Ok(false);
    };
    if !matches!(elem, SigTy::Real | SigTy::Int | SigTy::Bool) {
        return Ok(false);
    }
    ctx.emit(we::Instruction::LocalGet(value));
    coerce(ctx, wty, elem.wty());
    let v = ctx.alloc_temp(elem.vty());
    ctx.emit(we::Instruction::LocalSet(v));
    emit_element_addr(ctx, arr, &elem, &subs)?;
    ctx.emit(we::Instruction::LocalGet(v));
    ctx.emit(c_runtime::scalar_store(elem.vty(), 0));
    Ok(true)
}

/// Copy the array at `src` into the target of a tuple assignment.
pub(super) fn assign_from(ctx: &mut FnCtx, target: &DAE::Exp, src: u32) -> Result<()> {
    let DAE::Exp::CREF { componentRef, .. } = target else {
        return Err(not_lowered("assign_from:781"));
    };
    let DAE::ComponentRef::CREF_IDENT {
        ident, subscriptLst, ..
    } = &**componentRef
    else {
        return match &**componentRef {
            DAE::ComponentRef::WILD => Ok(()),
            _ if ctx.native_fn.is_none() && ctx.sim.is_some() => sim_copy_into(ctx, componentRef, src),
            _ => Err(not_lowered("assign_from:789")),
        };
    };
    match ctx.locals.get(ident.as_str()).cloned() {
        None if ctx.native_fn.is_none() && ctx.sim.is_some() => sim_copy_into(ctx, componentRef, src),
        Some((local, t)) if subscriptLst.is_empty() && value_array(&t).is_some() => {
            let elem = elem_of(&t)?;
            copy_data(ctx, src, local, &elem);
            Ok(())
        }
        Some((local, t)) if value_array(&t).is_some() => indexed_assign(ctx, src, local, &elem_of(&t)?, subscriptLst),
        _ => Err(not_lowered("assign_from:798")),
    }
}

/// The elements of the model array `cref` in row-major order, its sizes and
/// its element type, if `cref` has no subscripts and the sizes are known.
pub(super) fn sim_elements(
    cref: &DAE::ComponentRef,
) -> Option<(Vec<metamodelica::Ref<DAE::ComponentRef>>, Vec<u32>, SigTy)> {
    if let Some(found) = outer_array_elements(cref) {
        return Some(found);
    }
    if let Some(found) = component_array_elements(cref) {
        return Some(found);
    }
    let (leaf_ty, subs) = cref_leaf(cref)?;
    if !matches!(leaf_ty, DAE::Type::T_ARRAY { .. }) {
        return None;
    }
    // A record field `x[:]` has the size of the variable.
    let full = match const_dims(leaf_ty) {
        Ok(dims) => dims,
        Err(_) if subs.is_empty() => crate::Codegen::model_array_dims(cref)?,
        Err(_) => return None,
    };
    let elem = sig_ty_quiet(array_elem_type(leaf_ty)).ok()?;
    if full.is_empty() || !matches!(elem, SigTy::Real | SigTy::Int | SigTy::Bool | SigTy::Str) {
        return None;
    }
    let axes = axes(&full, subs)?;
    let dims: Vec<u32> = axes.iter().filter(|a| a.whole).map(|a| a.subs.len() as u32).collect();
    if dims.is_empty() {
        return None;
    }
    let elems = axis_products(&axes.iter().collect::<Vec<_>>());
    let elems = elems
        .into_iter()
        .map(|subs| cref_with_leaf_subscripts(cref, subs))
        .collect();
    Some((elems, dims, elem))
}

/// Without scalarization the elements of `p.d` of an array of records `p`
/// are the variables `p.d[k]`, in row-major order of all the dimensions.
fn outer_array_elements(
    cref: &DAE::ComponentRef,
) -> Option<(Vec<metamodelica::Ref<DAE::ComponentRef>>, Vec<u32>, SigTy)> {
    if openmodelica_util::Flags::getConfigBool(openmodelica_util::Flags::SIM_CODE_SCALARIZE.clone()).ok()? {
        return None;
    }
    let mut dims = Vec::new();
    let mut node = cref;
    let leaf_ty = loop {
        match node {
            DAE::ComponentRef::CREF_QUAL {
                identType,
                subscriptLst,
                componentRef,
                ..
            } if subscriptLst.is_empty() => {
                dims.extend(const_dims(identType).ok()?);
                node = componentRef;
            }
            DAE::ComponentRef::CREF_IDENT {
                identType,
                subscriptLst,
                ..
            } if subscriptLst.is_empty() => break identType,
            _ => return None,
        }
    };
    if dims.is_empty() {
        return None;
    }
    dims.extend(const_dims(leaf_ty).ok()?);
    let elem = sig_ty_quiet(array_elem_type(leaf_ty)).ok()?;
    if !matches!(elem, SigTy::Real | SigTy::Int | SigTy::Bool | SigTy::Str) {
        return None;
    }
    let elems = crate::Codegen::row_major_indices(&dims)
        .into_iter()
        .map(|idx| {
            let subs = idx
                .into_iter()
                .map(|i| {
                    metamodelica::Ref::new(DAE::Subscript::INDEX {
                        exp: metamodelica::Ref::new(DAE::Exp::ICONST { integer: i }),
                    })
                })
                .collect();
            cref_with_leaf_subscripts(cref, subs)
        })
        .collect();
    Some((elems, dims, elem))
}

/// With scalarization the elements of `p.d` of an array of components `p`
/// are the variables `p[i].d[j]`, in row-major order of all the dimensions
/// without an index.
fn component_array_elements(
    cref: &DAE::ComponentRef,
) -> Option<(Vec<metamodelica::Ref<DAE::ComponentRef>>, Vec<u32>, SigTy)> {
    // Each component of the path with its axes.
    let mut levels: Vec<(&DAE::ComponentRef, Vec<Axis>)> = Vec::new();
    let mut node = cref;
    let leaf_ty = loop {
        let (ident, ty, subs, rest) = match node {
            DAE::ComponentRef::CREF_QUAL {
                ident,
                identType,
                subscriptLst,
                componentRef,
            } => (ident, identType, subscriptLst, Some(componentRef)),
            DAE::ComponentRef::CREF_IDENT {
                ident,
                identType,
                subscriptLst,
            } => (ident, identType, subscriptLst, None),
            _ => return None,
        };
        // `$PRE.x` has the type of `x`.
        let full = match rest.is_some() && ident.starts_with('$') {
            true => Vec::new(),
            false => const_dims(ty).ok()?,
        };
        levels.push((node, axes(&full, subs)?));
        match rest {
            Some(rest) => node = rest,
            None => break ty,
        }
    };
    let (_, components) = levels.split_last()?;
    if !components.iter().any(|(_, axes)| axes.iter().any(|a| a.whole)) {
        return None;
    }
    let elem = sig_ty_quiet(array_elem_type(leaf_ty)).ok()?;
    if !matches!(elem, SigTy::Real | SigTy::Int | SigTy::Bool | SigTy::Str) {
        return None;
    }
    let all: Vec<&Axis> = levels.iter().flat_map(|(_, axes)| axes).collect();
    let dims: Vec<u32> = all.iter().filter(|a| a.whole).map(|a| a.subs.len() as u32).collect();
    let elems = axis_products(&all)
        .into_iter()
        .map(|subs| {
            let mut subs = subs.into_iter();
            let parts: Vec<List<metamodelica::Ref<DAE::Subscript>>> = levels
                .iter()
                .map(|(_, axes)| subs.by_ref().take(axes.len()).collect())
                .collect();
            let mut built: Option<DAE::ComponentRef> = None;
            for ((level, _), subscriptLst) in levels.iter().zip(parts).rev() {
                built = Some(match (level, built) {
                    (DAE::ComponentRef::CREF_IDENT { ident, identType, .. }, _) => DAE::ComponentRef::CREF_IDENT {
                        ident: ident.clone(),
                        identType: identType.clone(),
                        subscriptLst,
                    },
                    (DAE::ComponentRef::CREF_QUAL { ident, identType, .. }, Some(rest)) => {
                        DAE::ComponentRef::CREF_QUAL {
                            ident: ident.clone(),
                            identType: identType.clone(),
                            subscriptLst,
                            componentRef: metamodelica::Ref::new(rest),
                        }
                    }
                    _ => unreachable!("a qualified component before the leaf"),
                });
            }
            metamodelica::Ref::new(built.expect("a component"))
        })
        .collect();
    Some((elems, dims, elem))
}

/// The subscripts one dimension takes; `whole` if the dimension stays.
struct Axis {
    subs: Vec<metamodelica::Ref<DAE::Subscript>>,
    whole: bool,
}

/// The axes of an array of size `full` with the subscripts `subs`, if they are
/// constant or indices.
fn axes(full: &[u32], subs: &List<metamodelica::Ref<DAE::Subscript>>) -> Option<Vec<Axis>> {
    let subs: Vec<&metamodelica::Ref<DAE::Subscript>> = (&**subs).into_iter().collect();
    if !subs.is_empty() && subs.len() != full.len() {
        return None;
    }
    let index = |i: i32| {
        metamodelica::Ref::new(DAE::Subscript::INDEX {
            exp: metamodelica::Ref::new(DAE::Exp::ICONST { integer: i }),
        })
    };
    full.iter()
        .enumerate()
        .map(|(k, &d)| {
            Some(match subs.get(k).map(|s| &***s) {
                None | Some(DAE::Subscript::WHOLEDIM) => Axis {
                    subs: (1..=d as i32).map(index).collect(),
                    whole: true,
                },
                Some(DAE::Subscript::SLICE { exp }) => Axis {
                    subs: const_index_list(exp)?.into_iter().map(index).collect(),
                    whole: true,
                },
                Some(DAE::Subscript::INDEX { .. }) => Axis {
                    subs: vec![subs[k].clone()],
                    whole: false,
                },
                Some(DAE::Subscript::WHOLE_NONEXP { .. }) => return None,
            })
        })
        .collect()
}

/// One subscript of each axis, in row-major order.
fn axis_products(axes: &[&Axis]) -> Vec<Vec<metamodelica::Ref<DAE::Subscript>>> {
    let mut out: Vec<Vec<metamodelica::Ref<DAE::Subscript>>> = vec![Vec::new()];
    for axis in axes {
        out = out
            .into_iter()
            .flat_map(|prefix| {
                axis.subs.iter().map(move |s| {
                    let mut subs = prefix.clone();
                    subs.push(s.clone());
                    subs
                })
            })
            .collect();
    }
    out
}

/// Where the elements are in `DATA`, if one after the other in one region:
/// the region and the byte offset of the first past its base.
fn sim_contiguous(
    ctx: &FnCtx,
    elems: &[metamodelica::Ref<DAE::ComponentRef>],
    elem: &SigTy,
) -> Result<Option<(c_data::CRegion, u32)>> {
    let sim = ctx.sim()?;
    let c = sim.c_data.clone();
    let mut first = None;
    for (k, e) in elems.iter().enumerate() {
        let Some(slot) = sim_var_key(sim, e).ok().and_then(|key| sim.vars.get(&key)) else {
            return Ok(None);
        };
        if slot.negate != Neg::None || slot.heap {
            return Ok(None);
        }
        let Ok(off) = plain_off(slot.off) else { return Ok(None) };
        let Ok((region, rel)) = c.resolve(off) else {
            return Ok(None);
        };
        match first {
            None => first = Some((region, rel)),
            Some((r0, rel0)) if r0 == region && rel == rel0 + k as u32 * elem_size(elem) => {}
            Some(_) => return Ok(None),
        }
    }
    Ok(first)
}

/// `<t>_array_create(&a, data, n, dims...)` over the contiguous elements.
/// A model array of one block of slots (of runtime size, or one that is not
/// scalarized), whole or with its first dimensions indexed, as an array over
/// its data, and its element type; `None` for another cref.
fn wrap_dyn_sim(ctx: &mut FnCtx, cref: &DAE::ComponentRef) -> Result<Option<(u32, SigTy)>> {
    use we::Instruction as I;
    let Some((leaf_ty, _)) = cref_leaf(cref) else {
        return Ok(None);
    };
    if !matches!(leaf_ty, DAE::Type::T_ARRAY { .. }) {
        return Ok(None);
    }
    let Some((base, subs)) = leading_indices(cref) else {
        return Ok(None);
    };
    let Some(group) = ctx.sim()?.array_groups.get(&base).cloned() else {
        return Ok(None);
    };
    if group.heap || subs.len() >= group.dims.len() {
        return Ok(None);
    }
    let rest = &group.dims[subs.len()..];
    let elem = sig_ty_quiet(array_elem_type(leaf_ty))?;
    let dst = array_slot_of(ctx, &elem)?;
    release_of(ctx, dst, &elem);
    let dims = ctx.alloc_temp(VTy::Ptr);
    ctx.emit(Op::CScratch(4 * rest.len() as u32));
    ctx.emit(I::LocalSet(dims));
    for (k, d) in rest.iter().enumerate() {
        ctx.emit(I::LocalGet(dims));
        ctx.emit_size(d)?;
        ctx.emit(I::I32Store(mem_arg(4 * k as u32, 2)));
    }
    // The first element of the selected part.
    let one = metamodelica::Ref::new(DAE::Exp::ICONST { integer: 1 });
    let first: Vec<_> = subs.into_iter().chain(rest.iter().map(|_| one.clone())).collect();
    ctx.emit(I::LocalGet(dst));
    super::sim_access::emit_sim_array_elem_addr(ctx, &group, &first)?;
    ctx.emit(I::I32Const(rest.len() as i32));
    ctx.emit(I::LocalGet(dims));
    ctx.emit(call("omc_array_wrap", &[A::P, A::P, A::I, A::P], None));
    Ok(Some((dst, elem)))
}

/// The key of the array variable of `cref` and its leading indices: the
/// `INDEX` subscripts of all its components up to the first whole dimension,
/// after which there is none.
fn leading_indices(cref: &DAE::ComponentRef) -> Option<(String, Vec<metamodelica::Ref<DAE::Exp>>)> {
    use DAE::ComponentRef as C;
    let (mut base, mut exps, mut whole) = (String::new(), Vec::new(), false);
    let mut node = cref;
    loop {
        let (ident, subs, next) = match node {
            C::CREF_IDENT {
                ident, subscriptLst, ..
            } => (ident, subscriptLst, None),
            C::CREF_QUAL {
                ident,
                subscriptLst,
                componentRef,
                ..
            } => (ident, subscriptLst, Some(componentRef)),
            _ => return None,
        };
        base.push_str(ident);
        for sub in &**subs {
            match &**sub {
                DAE::Subscript::INDEX { exp } if !whole => exps.push(exp.clone()),
                DAE::Subscript::WHOLEDIM => whole = true,
                _ => return None,
            }
        }
        match next {
            Some(n) => {
                base.push('.');
                node = n;
            }
            None => return Some((base, exps)),
        }
    }
}

/// `$START.x` of a model array of constant size, as C builds it: the start
/// value of each element, `<t>VarsData[first + k].attribute.start.data[0]`.
fn static_start_array(ctx: &mut FnCtx, cref: &DAE::ComponentRef) -> Result<Option<u32>> {
    use we::Instruction as I;
    if !ctx.sim()?.c_data.keys.is_empty() {
        return dyn_start_array(ctx, cref);
    }
    let Some((leaf_ty, _)) = cref_leaf(cref) else {
        return Ok(None);
    };
    let Some(group) = ctx.sim()?.array_groups.get(&sim_cref_key(cref)?).cloned() else {
        return Ok(None);
    };
    let Some(dims) = group.dims.iter().map(|d| d.as_const()).collect::<Option<Vec<i64>>>() else {
        return Ok(None);
    };
    let elem = sig_ty_quiet(array_elem_type(leaf_ty))?;
    if group.heap || !matches!(elem, SigTy::Real | SigTy::Int | SigTy::Bool) {
        return Ok(None);
    }
    let name = match dims.len() {
        1 => "1d",
        2 => "2d",
        _ => return Ok(None),
    };
    let Some((field, size)) = c_runtime::emit_slot_start_field(ctx, group.base_off, group.wty)? else {
        return Ok(None);
    };
    let dst = array_slot_of(ctx, &elem)?;
    release_of(ctx, dst, &elem);
    ctx.emit(I::LocalGet(dst));
    for d in &dims {
        ctx.emit(I::I32Const(*d as i32));
    }
    let params = [A::P, A::I, A::I];
    ctx.emit(call(
        format!("simple_alloc_{name}_{}_array", short(&elem)?),
        &params[..1 + dims.len()],
        None,
    ));
    let (data, k) = (ctx.alloc_temp(VTy::Ptr), ctx.alloc_temp(WTy::I32));
    ctx.emit(I::LocalGet(dst));
    ctx.emit(Op::PtrLoad(data_off()));
    ctx.emit(I::LocalSet(data));
    ctx.emit(I::I32Const(0));
    ctx.emit(I::LocalSet(k));
    let total: i64 = dims.iter().product();
    ctx.emit(I::Block(we::BlockType::Empty));
    ctx.emit(I::Loop(we::BlockType::Empty));
    ctx.emit(I::LocalGet(k));
    ctx.emit(I::I32Const(total as i32));
    ctx.emit(I::I32GeS);
    ctx.emit(I::BrIf(1));
    // `data[k] = *(field + k * size)->data[0]`
    ctx.emit(I::LocalGet(data));
    ctx.emit(I::LocalGet(k));
    ctx.emit(Op::PtrIndex(elem_size(&elem)));
    ctx.emit(I::LocalGet(field));
    ctx.emit(I::LocalGet(k));
    ctx.emit(Op::PtrIndex(size));
    ctx.emit(Op::PtrLoad(0));
    ctx.emit(c_runtime::scalar_load(elem.vty(), 0));
    ctx.emit(c_runtime::scalar_store(elem.vty(), 0));
    ctx.emit(I::LocalGet(k));
    ctx.emit(I::I32Const(1));
    ctx.emit(I::I32Add);
    ctx.emit(I::LocalSet(k));
    ctx.emit(I::Br(0));
    ctx.emit(I::End);
    ctx.emit(I::End);
    Ok(Some(dst))
}

/// `$START.x` of a model array of runtime size, or of any size in a model with
/// resizable arrays: an array of its size with the values of its start
/// attribute, repeated as C repeats them.
fn dyn_start_array(ctx: &mut FnCtx, cref: &DAE::ComponentRef) -> Result<Option<u32>> {
    use we::Instruction as I;
    let Some((leaf_ty, _)) = cref_leaf(cref) else {
        return Ok(None);
    };
    let Some(group) = ctx.sim()?.array_groups.get(&sim_cref_key(cref)?).cloned() else {
        return Ok(None);
    };
    if (group.dims.iter().all(|d| d.is_const()) && ctx.sim()?.c_data.keys.is_empty()) || group.heap {
        return Ok(None);
    }
    let elem = sig_ty_quiet(array_elem_type(leaf_ty))?;
    let size = elem_size(&elem);
    let start = c_runtime::emit_start_array(ctx, cref)?;
    let (dims, n, m, k) = (
        ctx.alloc_temp(VTy::Ptr),
        ctx.alloc_temp(WTy::I32),
        ctx.alloc_temp(WTy::I32),
        ctx.alloc_temp(WTy::I32),
    );
    ctx.emit(Op::CScratch(4 * group.dims.len() as u32));
    ctx.emit(I::LocalSet(dims));
    ctx.emit(I::I32Const(1));
    for (j, d) in group.dims.iter().enumerate() {
        ctx.emit(I::LocalGet(dims));
        ctx.emit_size(d)?;
        ctx.emit(I::I32Store(mem_arg(4 * j as u32, 2)));
        ctx.emit_size(d)?;
        ctx.emit(I::I32Mul);
    }
    ctx.emit(I::LocalSet(n));
    let dst = array_slot_of(ctx, &elem)?;
    release_of(ctx, dst, &elem);
    ctx.emit(I::LocalGet(dst));
    ctx.emit(I::LocalGet(n));
    ctx.emit(Op::CSize(size));
    ctx.emit(call("generic_alloc", &[A::I, A::P], Some(A::P)));
    ctx.emit(I::I32Const(group.dims.len() as i32));
    ctx.emit(I::LocalGet(dims));
    ctx.emit(call("omc_array_wrap", &[A::P, A::P, A::I, A::P], None));
    ctx.emit(I::LocalGet(dst));
    ctx.emit(I::I32Const(1));
    ctx.emit(I::I32Store(mem_arg(owns_data_off(), 2)));
    ctx.emit(I::LocalGet(start));
    ctx.emit(call("omc_array_nr_of_elements_p", &[A::P], Some(A::I)));
    ctx.emit(I::LocalSet(m));
    // `dst[k] = start[k % m]`
    ctx.emit(I::I32Const(0));
    ctx.emit(I::LocalSet(k));
    ctx.emit(I::Block(we::BlockType::Empty));
    ctx.emit(I::Loop(we::BlockType::Empty));
    ctx.emit(I::LocalGet(k));
    ctx.emit(I::LocalGet(n));
    ctx.emit(I::I32GeS);
    ctx.emit(I::LocalGet(m));
    ctx.emit(I::I32Eqz);
    ctx.emit(I::I32Or);
    ctx.emit(I::BrIf(1));
    ctx.emit(I::LocalGet(dst));
    ctx.emit(Op::PtrLoad(data_off()));
    ctx.emit(I::LocalGet(k));
    ctx.emit(Op::PtrIndex(size));
    ctx.emit(I::LocalGet(start));
    ctx.emit(Op::PtrLoad(data_off()));
    ctx.emit(I::LocalGet(k));
    ctx.emit(I::LocalGet(m));
    ctx.emit(I::I32RemU);
    ctx.emit(Op::PtrIndex(size));
    ctx.emit(c_runtime::scalar_load(elem.vty(), 0));
    ctx.emit(c_runtime::scalar_store(elem.vty(), 0));
    ctx.emit(I::LocalGet(k));
    ctx.emit(I::I32Const(1));
    ctx.emit(I::I32Add);
    ctx.emit(I::LocalSet(k));
    ctx.emit(I::Br(0));
    ctx.emit(I::End);
    ctx.emit(I::End);
    Ok(Some(dst))
}

fn wrap_sim(ctx: &mut FnCtx, dst: u32, region: c_data::CRegion, rel: u32, dims: &[u32]) -> Result<()> {
    ctx.emit(we::Instruction::LocalGet(dst));
    ctx.emit_c_base(region)?;
    ctx.emit(we::Instruction::I32Const(rel as i32));
    ctx.emit(we::Instruction::I32Add);
    ctx.emit(we::Instruction::I32Const(dims.len() as i32));
    ctx.emit(Op::CInts(dims.iter().map(|d| *d as i32).collect::<Vec<_>>().into()));
    ctx.emit(call("omc_array_wrap", &[A::P, A::P, A::I, A::P], None));
    Ok(())
}

/// [`compile_sim_array`] of an array whose elements it does not copy one by
/// one: one block of slots, a selection of it, or an array of records.
fn compile_sim_array_whole(ctx: &mut FnCtx, cref: &DAE::ComponentRef) -> Result<u32> {
    if let Some((dst, _)) = wrap_dyn_sim(ctx, cref)? {
        return Ok(dst);
    }
    if let Some(dst) = dyn_gather(ctx, cref)? {
        return Ok(dst);
    }
    if let DAE::ComponentRef::CREF_QUAL {
        ident, componentRef, ..
    } = cref
        && ident.as_str() == "$START"
    {
        if let Some(dst) = dyn_start_array(ctx, componentRef)? {
            return Ok(dst);
        }
    }
    // Subscripts that are not constant: the slice of the whole array, as
    // `index_alloc_<t>_array` with the index spec of the subscripts.
    if let Some((leaf_ty, subs)) = cref_leaf(cref)
        && !subs.is_empty()
        && let Ok(elem) = sig_ty_quiet(array_elem_type(leaf_ty))
        && matches!(elem, SigTy::Real | SigTy::Int | SigTy::Bool)
    {
        let whole = cref_with_leaf_subscripts(cref, Vec::new());
        if sim_elements(&whole).is_some() {
            let arr = compile_sim_array(ctx, &whole)?;
            // The index spec has every dimension; the ones not given are whole.
            let mut subs: Vec<_> = (&**subs).into_iter().cloned().collect();
            let rank = array_rank(leaf_ty).max(subs.len());
            subs.resize(rank, metamodelica::Ref::new(DAE::Subscript::WHOLEDIM));
            return index_alloc(ctx, arr, &elem, &subs);
        }
    }
    compile_sim_record_array(ctx, cref)
}

/// A model array as `daeExpCrefRhsSimContext` passes it: an array over its
/// data when the elements are one after the other, else a copy of them.
pub(super) fn compile_sim_array(ctx: &mut FnCtx, cref: &DAE::ComponentRef) -> Result<u32> {
    // `$START.x` from the start values of the elements, also of an array of
    // components.
    if let DAE::ComponentRef::CREF_QUAL {
        ident, componentRef, ..
    } = cref
        && ident.as_str() == "$START"
        && let Some(dst) = static_start_array(ctx, componentRef)?
    {
        return Ok(dst);
    }
    let Some((elems, dims, elem)) = sim_elements(cref) else {
        return compile_sim_array_whole(ctx, cref);
    };
    let contiguous = sim_contiguous(ctx, &elems, &elem)?;
    if contiguous.is_none() && dims.len() > 2 {
        return compile_sim_array_whole(ctx, cref);
    }
    let dst = array_slot_of(ctx, &elem)?;
    release_of(ctx, dst, &elem);
    if let Some((region, rel)) = contiguous {
        wrap_sim(ctx, dst, region, rel, &dims)?;
        return Ok(dst);
    }
    let name = match dims.len() {
        1 => "1d",
        _ => "2d",
    };
    ctx.emit(we::Instruction::LocalGet(dst));
    for d in &dims {
        ctx.emit(we::Instruction::I32Const(*d as i32));
    }
    let params = [A::P, A::I, A::I];
    ctx.emit(call(
        format!("simple_alloc_{name}_{}_array", short(&elem)?),
        &params[..1 + dims.len()],
        None,
    ));
    for (k, e) in elems.iter().enumerate() {
        if elem == SigTy::Str {
            let s = c_runtime::emit_string(
                ctx,
                &DAE::Exp::CREF {
                    componentRef: e.clone(),
                    ty: metamodelica::Ref::new(DAE::Type::T_STRING {
                        varLst: Default::default(),
                    }),
                },
            )?;
            ctx.emit(we::Instruction::LocalGet(dst));
            ctx.emit(Op::PtrLoad(data_off()));
            ctx.emit(we::Instruction::LocalGet(s));
            ctx.emit(Op::PtrStore(k as u32 * elem_size(&elem)));
            continue;
        }
        ctx.emit(we::Instruction::LocalGet(dst));
        ctx.emit(Op::PtrLoad(data_off()));
        let w = compile_sim_cref_read(ctx, e)?.ok_or_else(|| not_lowered("compile_sim_array:898"))?;
        coerce(ctx, w, elem.wty());
        ctx.emit(c_runtime::scalar_store(elem.vty(), k as u32 * elem_size(&elem)));
    }
    Ok(dst)
}

/// `it` with the array that it takes its values from in a variable.
fn hold_iterator(
    ctx: &mut FnCtx,
    it: &metamodelica::Ref<DAE::ReductionIterator>,
) -> Result<metamodelica::Ref<DAE::ReductionIterator>> {
    if matches!(&*it.exp, DAE::Exp::RANGE { .. }) {
        return Ok(it.clone());
    }
    let t = exp_sigty(&it.exp)?;
    if !matches!(value_array(&t), Some((_, 1))) {
        return Err(not_lowered("compile_array:reduction"));
    }
    let ty = openmodelica_frontend_base::Expression::r#typeof(it.exp.clone())?;
    let arr = compile_array(ctx, &it.exp)?;
    let name = format!("$loopVar{arr}");
    ctx.locals.insert(name.clone(), (arr, t));
    Ok(metamodelica::Ref::new(DAE::ReductionIterator {
        exp: metamodelica::Ref::new(DAE::Exp::CREF {
            componentRef: metamodelica::Ref::new(DAE::ComponentRef::CREF_IDENT {
                ident: name.into(),
                identType: ty.clone(),
                subscriptLst: Default::default(),
            }),
            ty,
        }),
        ..(**it).clone()
    }))
}

/// How many values an iterator of [`hold_iterator`] has.
fn iterator_count(ctx: &mut FnCtx, it: &DAE::ReductionIterator) -> Result<u32> {
    if let DAE::Exp::RANGE { start, step, stop, .. } = &*it.exp {
        return super::loops::emit_range_count(ctx, start, step, stop);
    }
    let arr = compile_array(ctx, &it.exp)?;
    let n = ctx.alloc_temp(WTy::I32);
    ctx.emit(we::Instruction::LocalGet(arr));
    ctx.emit(we::Instruction::I32Const(1));
    ctx.emit(call("omc_array_size_p", &[A::P, A::I], Some(A::I)));
    ctx.emit(we::Instruction::LocalSet(n));
    Ok(n)
}

fn is_array_constructor(info: &DAE::ReductionInfo) -> bool {
    info.foldExp.is_none() && matches!(&*info.path, Absyn::Path::IDENT { name } if name.as_str() == "array")
}

/// Whether the range of one of `inner` uses an iterator of `outer`.
fn uses_iterator(
    inner: &List<metamodelica::Ref<DAE::ReductionIterator>>,
    outer: &[&metamodelica::Ref<DAE::ReductionIterator>],
) -> Result<bool> {
    for it in &**inner {
        for cref in openmodelica_frontend_base::Expression::extractCrefsFromExp(it.exp.clone())?.iter() {
            if let DAE::ComponentRef::CREF_IDENT { ident, .. } = &**cref
                && outer.iter().any(|o| o.id == *ident)
            {
                return Ok(true);
            }
        }
    }
    Ok(false)
}

/// A fold of arrays, `sum(a for i in ...)`: the first value, then `foldExp` of
/// the result and each next value, as `daeExpReduction` with `foundFirst`.
fn compile_array_fold(
    ctx: &mut FnCtx,
    info: &DAE::ReductionInfo,
    expr: &DAE::Exp,
    iters: &[&metamodelica::Ref<DAE::ReductionIterator>],
) -> Result<u32> {
    use we::Instruction as I;
    let fold = info.foldExp.as_ref().ok_or_else(|| not_lowered("compile_array:fold"))?;
    let t = sig_ty(&info.exprType)?;
    let elem = scalar_array(&t)
        .map(|(e, _)| e.clone())
        .ok_or_else(|| not_lowered("compile_array:fold"))?;
    if iters.is_empty() || info.defaultValue.is_some() || iters.iter().any(|it| it.guardExp.is_some()) {
        return Err(not_lowered("compile_array:fold"));
    }
    let res = array_slot(ctx)?;
    release(ctx, res);
    let first = ctx.alloc_temp(WTy::I32);
    ctx.emit(I::I32Const(1));
    ctx.emit(I::LocalSet(first));
    let (res_name, fold_name) = (info.resultName.to_string(), info.foldName.to_string());
    let saved = (ctx.locals.get(&res_name).cloned(), ctx.locals.get(&fold_name).cloned());
    ctx.locals.insert(res_name.clone(), (res, t.clone()));
    let copy = |ctx: &mut FnCtx, src: u32| {
        ctx.emit(I::LocalGet(src));
        ctx.emit(I::LocalGet(res));
        ctx.emit(Op::CSize(elem_size(&elem)));
        ctx.emit(call("omc_array_alloc_copy_p", &[A::P, A::P, A::P], None));
    };
    let out = super::loops::emit_red_nest(ctx, iters, &mut |ctx| {
        let x = compile_array(ctx, expr)?;
        ctx.emit(I::LocalGet(first));
        ctx.emit(I::If(we::BlockType::Empty));
        ctx.emit(I::I32Const(0));
        ctx.emit(I::LocalSet(first));
        copy(ctx, x);
        ctx.emit(I::Else);
        ctx.locals.insert(fold_name.clone(), (x, t.clone()));
        let y = compile_array(ctx, fold)?;
        release(ctx, res);
        copy(ctx, y);
        ctx.emit(I::End);
        Ok(())
    });
    for (name, prev) in [(res_name, saved.0), (fold_name, saved.1)] {
        match prev {
            Some(p) => ctx.locals.insert(name, p),
            None => ctx.locals.remove(&name),
        };
    }
    out?;
    Ok(res)
}

/// `{row for i in range}` of vector rows, as `daeExpReduction` builds it: the
/// matrix sized by the type of the rows, each row assigned with the index
/// spec `[k, :]`.
fn compile_array_rows(
    ctx: &mut FnCtx,
    row: &DAE::Exp,
    elem: &SigTy,
    it: &metamodelica::Ref<DAE::ReductionIterator>,
) -> Result<u32> {
    use we::Instruction as I;
    const ROW: &str = "$reductionRow";
    let row_ty = openmodelica_frontend_base::Expression::r#typeof(metamodelica::Ref::new(row.clone()))?;
    let [width] = &super::function::type_array_dims(&row_ty)[..] else {
        return Err(not_lowered("compile_array:reduction"));
    };
    let count = iterator_count(ctx, it)?;
    let dst = array_slot_of(ctx, elem)?;
    release_of(ctx, dst, elem);
    ctx.emit(I::LocalGet(dst));
    ctx.emit(I::LocalGet(count));
    super::function::emit_dim_value(ctx, width)?;
    ctx.emit(call(
        format!("simple_alloc_2d_{}_array", short(elem)?),
        &[A::P, A::I, A::I],
        None,
    ));
    let k = ctx.alloc_temp(WTy::I32);
    ctx.emit(I::I32Const(0));
    ctx.emit(I::LocalSet(k));
    let prev = ctx.locals.insert(ROW.to_string(), (k, SigTy::Int));
    let subs: List<metamodelica::Ref<DAE::Subscript>> = [
        DAE::Subscript::INDEX {
            exp: metamodelica::Ref::new(DAE::Exp::CREF {
                componentRef: metamodelica::Ref::new(DAE::ComponentRef::CREF_IDENT {
                    ident: ROW.into(),
                    identType: metamodelica::Ref::new(DAE::Type::T_INTEGER {
                        varLst: Default::default(),
                    }),
                    subscriptLst: Default::default(),
                }),
                ty: metamodelica::Ref::new(DAE::Type::T_INTEGER {
                    varLst: Default::default(),
                }),
            }),
        },
        DAE::Subscript::WHOLEDIM,
    ]
    .into_iter()
    .map(metamodelica::Ref::new)
    .collect();
    let its = [it];
    let out = super::loops::emit_red_nest(ctx, &its, &mut |ctx| {
        ctx.emit(I::LocalGet(k));
        ctx.emit(I::I32Const(1));
        ctx.emit(I::I32Add);
        ctx.emit(I::LocalSet(k));
        let src = compile_array(ctx, row)?;
        indexed_assign(ctx, src, dst, elem, &subs)
    });
    restore_local(ctx, ROW, prev);
    out?;
    Ok(dst)
}

/// A model array of records as `daeExpCrefRhsSimContext` passes it: a new
/// array of the records, each built from its variables (`<R>_wrap_vars`).
fn compile_sim_record_array(ctx: &mut FnCtx, cref: &DAE::ComponentRef) -> Result<u32> {
    use we::Instruction as I;
    let unknown = || {
        note_decline(|| {
            let shown = openmodelica_frontend_dump::ComponentReferenceBasics::printComponentRefStr(
                &metamodelica::Ref::new(cref.clone()),
            );
            format!("model array {}", shown.map(|s| s.to_string()).unwrap_or_default())
        });
        NOT_LOWERED
    };
    let (leaf_ty, subs) = cref_leaf(cref).ok_or_else(unknown)?;
    let t = sig_ty_quiet(leaf_ty)?;
    let (elem, 1) = record_array(&t).ok_or_else(unknown)? else {
        return Err(unknown());
    };
    let [n] = const_dims(leaf_ty).map_err(|_| unknown())?[..] else {
        return Err(unknown());
    };
    if !subs.is_empty() {
        return Err(unknown());
    }
    let fields = flat_fields(elem).ok_or(NOT_LOWERED)?.clone();
    let layout = c_runtime::c_struct(&fields);
    let item_ty = metamodelica::Ref::new(array_elem_type(leaf_ty).clone());
    let dst = array_slot(ctx)?;
    release(ctx, dst);
    ctx.emit(I::LocalGet(dst));
    ctx.emit(I::I32Const(n as i32));
    ctx.emit(I::I32Const(n as i32));
    ctx.emit(Op::CSize(layout.size));
    ctx.emit(call("generic_alloc", &[A::I, A::P], Some(A::P)));
    ctx.emit(call("simple_alloc_1d_base_array", &[A::P, A::I, A::P], None));
    for k in 0..n {
        let item = DAE::Exp::CREF {
            componentRef: cref_with_leaf_subs(cref, &[k as i32 + 1]),
            ty: item_ty.clone(),
        };
        let vals = compile_flat(ctx, &item, &fields)?;
        for ((off, vt), v) in layout.fields.iter().zip(&vals) {
            ctx.emit(I::LocalGet(dst));
            ctx.emit(Op::PtrLoad(data_off()));
            ctx.emit(I::LocalGet(*v));
            ctx.emit(c_runtime::scalar_store(*vt, k * layout.size + off));
        }
    }
    Ok(dst)
}

/// `cref = exp` for a model array of a C model, as `equationArrayCallAssign`
/// writes it: the data copied into the elements; `false` if `cref` is not such
/// an array.
pub(super) fn sim_assign(ctx: &mut FnCtx, cref: &DAE::ComponentRef, rhs: &DAE::Exp) -> Result<bool> {
    use we::Instruction as I;
    if let DAE::ComponentRef::CREF_QUAL {
        ident, componentRef, ..
    } = cref
        && ident.as_str() == "$START"
        && start_slice(ctx, componentRef)?.is_some()
    {
        return super::sim_access::compile_sim_cref_assign(ctx, cref, super::sim_access::RhsSource::Exp(rhs));
    }
    let Some((elems, dims, elem)) = sim_elements(cref) else {
        if slice_sim_assign(ctx, cref, rhs)? {
            return Ok(true);
        }
        return dyn_sim_assign(ctx, cref, rhs);
    };
    let contiguous = sim_contiguous(ctx, &elems, &elem)?;
    let src = compile_array(ctx, rhs)?;
    // `if (!OMC_ERROR_RAISED())`
    ctx.emit_thread_data();
    ctx.emit(I::I32Load(mem_arg(c_data::error_state(), 2)));
    ctx.emit(I::I32Eqz);
    ctx.emit(I::If(we::BlockType::Empty));
    store_sim_elements(ctx, src, &elems, &elem, &dims, contiguous)?;
    ctx.emit(I::End);
    Ok(true)
}

/// `cref := rhs` for a slice of a model array with subscripts that are not
/// constant: `indexed_assign_<t>_array` into the whole array.
fn slice_sim_assign(ctx: &mut FnCtx, cref: &DAE::ComponentRef, rhs: &DAE::Exp) -> Result<bool> {
    use we::Instruction as I;
    let Some((leaf_ty, subs)) = cref_leaf(cref) else {
        return Ok(false);
    };
    if subs.is_empty() {
        return Ok(false);
    }
    let whole = cref_with_leaf_subscripts(cref, Vec::new());
    let Some((elems, dims, elem)) = sim_elements(&whole) else {
        return Ok(false);
    };
    if !matches!(elem, SigTy::Real | SigTy::Int | SigTy::Bool) {
        return Ok(false);
    }
    let contiguous = sim_contiguous(ctx, &elems, &elem)?;
    let arr = compile_sim_array(ctx, &whole)?;
    let src = compile_array(ctx, rhs)?;
    ctx.emit_thread_data();
    ctx.emit(I::I32Load(mem_arg(c_data::error_state(), 2)));
    ctx.emit(I::I32Eqz);
    ctx.emit(I::If(we::BlockType::Empty));
    // The index spec has every dimension; the ones not given are whole.
    let mut subs: Vec<_> = (&**subs).into_iter().cloned().collect();
    let rank = array_rank(leaf_ty).max(subs.len());
    subs.resize(rank, metamodelica::Ref::new(DAE::Subscript::WHOLEDIM));
    let subs: List<metamodelica::Ref<DAE::Subscript>> = subs.into_iter().collect();
    indexed_assign(ctx, src, arr, &elem, &subs)?;
    if contiguous.is_none() {
        store_sim_elements(ctx, arr, &elems, &elem, &dims, None)?;
    }
    ctx.emit(I::End);
    Ok(true)
}

/// The model array of `cref`, a Real array of which it indexes the first
/// dimensions and takes the others whole, and those indices.
fn start_slice(
    ctx: &FnCtx,
    cref: &DAE::ComponentRef,
) -> Result<Option<(String, ArrayGroup, Vec<metamodelica::Ref<DAE::Exp>>)>> {
    let Some((base, subs)) = leading_indices(cref) else {
        return Ok(None);
    };
    let Some(group) = ctx.sim()?.array_groups.get(&base).cloned() else {
        return Ok(None);
    };
    let slice = !subs.is_empty() && subs.len() < group.dims.len();
    Ok((!group.heap && group.wty == WTy::F64 && slice).then_some((base, group, subs)))
}

/// `$START.x[i, :] := rhs` of a Real model array, into the start attribute of
/// the first element, which holds the whole array, as C; false for another cref.
pub(super) fn start_slice_assign(ctx: &mut FnCtx, cref: &DAE::ComponentRef, rhs: &DAE::Exp) -> Result<bool> {
    use we::Instruction as I;
    let Some((base, group, subs)) = start_slice(ctx, cref)? else {
        return Ok(false);
    };
    let Some(attr) = c_runtime::emit_slot_start_attr(ctx, &base, group.base_off, group.wty)? else {
        return Ok(false);
    };
    ctx.emit(I::LocalGet(attr));
    ctx.emit_size(&group.total)?;
    ctx.emit(call("real_array_ensure_size", &[A::P, A::I], None));
    let rest = &group.dims[subs.len()..];
    let n = rest
        .iter()
        .fold(openmodelica_sim_meta::Sz::lit(1), |a, d| a * d.clone());
    let one = metamodelica::Ref::new(DAE::Exp::ICONST { integer: 1 });
    let first: Vec<_> = subs.into_iter().chain(rest.iter().map(|_| one.clone())).collect();
    let src = compile_array(ctx, rhs)?;
    ctx.emit(I::LocalGet(src));
    ctx.emit(I::LocalGet(attr));
    ctx.emit(Op::PtrLoad(data_off()));
    super::sim_access::emit_sim_flat_index(ctx, &group.dims, &first)?;
    ctx.emit(Op::PtrIndex(8));
    ctx.emit(Op::CSize(0));
    ctx.emit_size(&n)?;
    ctx.emit(Op::PtrIndex(1));
    ctx.emit(Op::CSize(8));
    ctx.emit(call("simple_array_copy_to", &[A::Arr, A::P, A::P, A::P], None));
    Ok(true)
}

/// `cref := rhs` for a model array of one block of slots; false for another
/// cref.
pub(super) fn dyn_sim_assign(ctx: &mut FnCtx, cref: &DAE::ComponentRef, rhs: &DAE::Exp) -> Result<bool> {
    use we::Instruction as I;
    let Some((dst, elem)) = wrap_dyn_sim(ctx, cref)? else {
        let Some(sel) = dyn_selection(ctx, cref)? else {
            return Ok(false);
        };
        let src = compile_array(ctx, rhs)?;
        ctx.emit_thread_data();
        ctx.emit(I::I32Load(mem_arg(c_data::error_state(), 2)));
        ctx.emit(I::I32Eqz);
        ctx.emit(I::If(we::BlockType::Empty));
        emit_dyn_copy(ctx, &sel, src, false)?;
        ctx.emit(I::End);
        return Ok(true);
    };
    let src = compile_array(ctx, rhs)?;
    ctx.emit_thread_data();
    ctx.emit(I::I32Load(mem_arg(c_data::error_state(), 2)));
    ctx.emit(I::I32Eqz);
    ctx.emit(I::If(we::BlockType::Empty));
    copy_data(ctx, src, dst, &elem);
    ctx.emit(I::End);
    Ok(true)
}

/// What a subscript of a model array of runtime size takes of a dimension.
enum Pick {
    /// The 0-based index in a local.
    Index(u32),
    All,
    /// Locals of the 0-based first index, the step and the count.
    Range {
        first: u32,
        step: u32,
        count: u32,
    },
}

/// A selection of a model array of runtime size that is not one block: the
/// array, and per dimension a local of its size and what it takes.
struct DynSel {
    group: ArrayGroup,
    dims: Vec<(u32, Pick)>,
}

fn array_rank(t: &DAE::Type) -> usize {
    match t {
        DAE::Type::T_ARRAY { ty, dims } => (&**dims).into_iter().count() + array_rank(ty),
        DAE::Type::T_SUBTYPE_BASIC { complexType, .. } => array_rank(complexType),
        _ => 0,
    }
}

/// `cref` as indices, whole dimensions and ranges of a model array of one
/// block of slots, with the values it needs in locals; `None` for another cref.
fn dyn_selection(ctx: &mut FnCtx, cref: &DAE::ComponentRef) -> Result<Option<DynSel>> {
    use DAE::ComponentRef as C;
    use we::Instruction as I;
    enum Sub {
        Index(metamodelica::Ref<DAE::Exp>),
        All,
        Range(
            metamodelica::Ref<DAE::Exp>,
            Option<metamodelica::Ref<DAE::Exp>>,
            metamodelica::Ref<DAE::Exp>,
        ),
    }
    let (mut base, mut subs) = (String::new(), Vec::new());
    let mut node = cref;
    loop {
        let (ident, ty, list, next) = match node {
            C::CREF_IDENT {
                ident,
                identType,
                subscriptLst,
            } => (ident, identType, subscriptLst, None),
            C::CREF_QUAL {
                ident,
                identType,
                subscriptLst,
                componentRef,
            } => (ident, identType, subscriptLst, Some(componentRef)),
            _ => return Ok(None),
        };
        base.push_str(ident);
        let given: Vec<&metamodelica::Ref<DAE::Subscript>> = (&**list).into_iter().collect();
        for k in 0..array_rank(ty).max(given.len()) {
            subs.push(match given.get(k).map(|s| &***s) {
                None | Some(DAE::Subscript::WHOLEDIM) => Sub::All,
                Some(DAE::Subscript::INDEX { exp }) => Sub::Index(exp.clone()),
                Some(DAE::Subscript::SLICE { exp }) => match &**exp {
                    DAE::Exp::RANGE { start, step, stop, .. } => Sub::Range(start.clone(), step.clone(), stop.clone()),
                    _ => return Ok(None),
                },
                _ => return Ok(None),
            });
        }
        match next {
            Some(n) => {
                base.push('.');
                node = n;
            }
            None => break,
        }
    }
    if subs.iter().all(|s| matches!(s, Sub::Index(_))) {
        return Ok(None);
    }
    let Some(group) = ctx.sim()?.array_groups.get(&base).cloned() else {
        return Ok(None);
    };
    if group.heap || group.dims.len() != subs.len() {
        return Ok(None);
    }
    let int = |ctx: &mut FnCtx, e: &DAE::Exp| -> Result<()> {
        let w = compile_exp(ctx, e)?;
        coerce(ctx, w, WTy::I32);
        Ok(())
    };
    let mut dims = Vec::with_capacity(subs.len());
    for (sub, d) in subs.iter().zip(&group.dims) {
        let size = ctx.alloc_temp(WTy::I32);
        ctx.emit_size(d)?;
        ctx.emit(I::LocalSet(size));
        let pick = match sub {
            Sub::All => Pick::All,
            Sub::Index(e) => {
                let l = ctx.alloc_temp(WTy::I32);
                int(ctx, e)?;
                ctx.emit(I::I32Const(1));
                ctx.emit(I::I32Sub);
                ctx.emit(I::LocalSet(l));
                Pick::Index(l)
            }
            Sub::Range(start, step, stop) => {
                let (first, st, count) = (
                    ctx.alloc_temp(WTy::I32),
                    ctx.alloc_temp(WTy::I32),
                    ctx.alloc_temp(WTy::I32),
                );
                int(ctx, start)?;
                ctx.emit(I::LocalSet(first));
                match step {
                    Some(e) => int(ctx, e)?,
                    None => ctx.emit(I::I32Const(1)),
                }
                ctx.emit(I::LocalSet(st));
                // max(0, (stop - start) / step + 1)
                int(ctx, stop)?;
                ctx.emit(I::LocalGet(first));
                ctx.emit(I::I32Sub);
                ctx.emit(I::LocalGet(st));
                ctx.emit(I::I32DivS);
                ctx.emit(I::I32Const(1));
                ctx.emit(I::I32Add);
                ctx.emit(I::LocalTee(count));
                ctx.emit(I::I32Const(0));
                ctx.emit(I::LocalGet(count));
                ctx.emit(I::I32Const(0));
                ctx.emit(I::I32GtS);
                ctx.emit(I::Select);
                ctx.emit(I::LocalSet(count));
                ctx.emit(I::LocalGet(first));
                ctx.emit(I::I32Const(1));
                ctx.emit(I::I32Sub);
                ctx.emit(I::LocalSet(first));
                Pick::Range { first, step: st, count }
            }
        };
        dims.push((size, pick));
    }
    Ok(Some(DynSel { group, dims }))
}

/// A new array of the elements `cref` selects of a model array of one block
/// of slots; `None` for another cref.
fn dyn_gather(ctx: &mut FnCtx, cref: &DAE::ComponentRef) -> Result<Option<u32>> {
    use we::Instruction as I;
    let Some((leaf_ty, _)) = cref_leaf(cref) else {
        return Ok(None);
    };
    let Ok(elem) = sig_ty_quiet(array_elem_type(leaf_ty)) else {
        return Ok(None);
    };
    if !matches!(elem, SigTy::Real | SigTy::Int | SigTy::Bool) {
        return Ok(None);
    }
    let Some(sel) = dyn_selection(ctx, cref)? else {
        return Ok(None);
    };
    let out: Vec<u32> = sel
        .dims
        .iter()
        .filter_map(|(size, pick)| match pick {
            Pick::Index(_) => None,
            Pick::All => Some(*size),
            Pick::Range { count, .. } => Some(*count),
        })
        .collect();
    let (dims, n) = (ctx.alloc_temp(VTy::Ptr), ctx.alloc_temp(WTy::I32));
    ctx.emit(Op::CScratch(4 * out.len() as u32));
    ctx.emit(I::LocalSet(dims));
    ctx.emit(I::I32Const(1));
    for (j, l) in out.iter().enumerate() {
        ctx.emit(I::LocalGet(dims));
        ctx.emit(I::LocalGet(*l));
        ctx.emit(I::I32Store(mem_arg(4 * j as u32, 2)));
        ctx.emit(I::LocalGet(*l));
        ctx.emit(I::I32Mul);
    }
    ctx.emit(I::LocalSet(n));
    let dst = array_slot_of(ctx, &elem)?;
    release_of(ctx, dst, &elem);
    ctx.emit(I::LocalGet(dst));
    ctx.emit(I::LocalGet(n));
    ctx.emit(Op::CSize(elem_size(&elem)));
    ctx.emit(call("generic_alloc", &[A::I, A::P], Some(A::P)));
    ctx.emit(I::I32Const(out.len() as i32));
    ctx.emit(I::LocalGet(dims));
    ctx.emit(call("omc_array_wrap", &[A::P, A::P, A::I, A::P], None));
    ctx.emit(I::LocalGet(dst));
    ctx.emit(I::I32Const(1));
    ctx.emit(I::I32Store(mem_arg(owns_data_off(), 2)));
    emit_dyn_copy(ctx, &sel, dst, true)?;
    Ok(Some(dst))
}

/// Copy between the elements `sel` selects, in row-major order, and the data
/// of the array at local `arr`: into it when `gather`, else from it.
fn emit_dyn_copy(ctx: &mut FnCtx, sel: &DynSel, arr: u32, gather: bool) -> Result<()> {
    use we::Instruction as I;
    let stride = super::sim_access::sim_array_stride(sel.group.wty);
    let (base, k, flat) = (
        ctx.alloc_temp(VTy::Ptr),
        ctx.alloc_temp(WTy::I32),
        ctx.alloc_temp(WTy::I32),
    );
    ctx.emit_sim_addr(sel.group.base_off)?;
    ctx.emit(I::LocalSet(base));
    ctx.emit(I::I32Const(0));
    ctx.emit(I::LocalSet(k));
    ctx.emit(I::I32Const(0));
    ctx.emit(I::LocalSet(flat));
    let vty = match sel.group.wty {
        WTy::F64 => VTy::F64,
        WTy::I32 => VTy::I32,
    };
    let mut body = |ctx: &mut FnCtx, flat: u32| {
        let at = |ctx: &mut FnCtx, model: bool| {
            match model {
                true => {
                    ctx.emit(I::LocalGet(base));
                    ctx.emit(I::LocalGet(flat));
                }
                false => {
                    ctx.emit(I::LocalGet(arr));
                    ctx.emit(Op::PtrLoad(data_off()));
                    ctx.emit(I::LocalGet(k));
                }
            }
            ctx.emit(Op::PtrIndex(stride));
        };
        at(ctx, !gather);
        at(ctx, gather);
        ctx.emit(c_runtime::scalar_load(vty, 0));
        ctx.emit(c_runtime::scalar_store(vty, 0));
        ctx.emit(I::LocalGet(k));
        ctx.emit(I::I32Const(1));
        ctx.emit(I::I32Add);
        ctx.emit(I::LocalSet(k));
    };
    emit_pick_loops(ctx, &sel.dims, flat, &mut body);
    Ok(())
}

/// `body(flat)` for each element the picks select, the last dimension fastest;
/// `outer` holds the row-major position of the dimensions before.
fn emit_pick_loops(ctx: &mut FnCtx, dims: &[(u32, Pick)], outer: u32, body: &mut dyn FnMut(&mut FnCtx, u32)) {
    use we::Instruction as I;
    let Some(((size, pick), rest)) = dims.split_first() else {
        body(ctx, outer);
        return;
    };
    let (pos, flat) = (ctx.alloc_temp(WTy::I32), ctx.alloc_temp(WTy::I32));
    let mut inner = |ctx: &mut FnCtx| {
        ctx.emit(I::LocalGet(outer));
        ctx.emit(I::LocalGet(*size));
        ctx.emit(I::I32Mul);
        ctx.emit(I::LocalGet(pos));
        ctx.emit(I::I32Add);
        ctx.emit(I::LocalSet(flat));
        emit_pick_loops(ctx, rest, flat, body);
    };
    let (count, first_step) = match pick {
        Pick::Index(l) => {
            ctx.emit(I::LocalGet(*l));
            ctx.emit(I::LocalSet(pos));
            inner(ctx);
            return;
        }
        Pick::All => (*size, None),
        Pick::Range { first, step, count } => (*count, Some((*first, *step))),
    };
    let j = ctx.alloc_temp(WTy::I32);
    ctx.emit(I::I32Const(0));
    ctx.emit(I::LocalSet(j));
    ctx.emit(I::Block(we::BlockType::Empty));
    ctx.emit(I::Loop(we::BlockType::Empty));
    ctx.emit(I::LocalGet(j));
    ctx.emit(I::LocalGet(count));
    ctx.emit(I::I32GeS);
    ctx.emit(I::BrIf(1));
    match first_step {
        None => ctx.emit(I::LocalGet(j)),
        Some((first, step)) => {
            ctx.emit(I::LocalGet(first));
            ctx.emit(I::LocalGet(j));
            ctx.emit(I::LocalGet(step));
            ctx.emit(I::I32Mul);
            ctx.emit(I::I32Add);
        }
    }
    ctx.emit(I::LocalSet(pos));
    inner(ctx);
    ctx.emit(I::LocalGet(j));
    ctx.emit(I::I32Const(1));
    ctx.emit(I::I32Add);
    ctx.emit(I::LocalSet(j));
    ctx.emit(I::Br(0));
    ctx.emit(I::End);
    ctx.emit(I::End);
}

/// The data of the array at `src` into the model variables `elems`: copied
/// when they are one after the other, else one at a time.
fn store_sim_elements(
    ctx: &mut FnCtx,
    src: u32,
    elems: &[metamodelica::Ref<DAE::ComponentRef>],
    elem: &SigTy,
    dims: &[u32],
    contiguous: Option<(c_data::CRegion, u32)>,
) -> Result<()> {
    use we::Instruction as I;
    if let Some((region, rel)) = contiguous {
        let dst = array_slot(ctx)?;
        release(ctx, dst);
        wrap_sim(ctx, dst, region, rel, dims)?;
        copy_data(ctx, src, dst, elem);
        return Ok(());
    }
    for (k, e) in elems.iter().enumerate() {
        if *elem == SigTy::Str {
            let value = ctx.alloc_temp(VTy::Ptr);
            ctx.emit(I::LocalGet(src));
            ctx.emit(Op::PtrLoad(data_off()));
            ctx.emit(Op::PtrLoad(k as u32 * elem_size(elem)));
            ctx.emit(I::LocalSet(value));
            if !emit_sim_string_store(ctx, e, value)? {
                return Err(not_lowered("store_sim_elements"));
            }
            continue;
        }
        let value = ctx.alloc_temp(elem.wty());
        ctx.emit(I::LocalGet(src));
        ctx.emit(Op::PtrLoad(data_off()));
        ctx.emit(c_runtime::scalar_load(elem.vty(), k as u32 * elem_size(elem)));
        ctx.emit(I::LocalSet(value));
        let rhs = RhsSource::Temp {
            local: value,
            wty: elem.wty(),
        };
        if !compile_sim_cref_assign(ctx, e, rhs)? {
            return Err(not_lowered("store_sim_elements"));
        }
    }
    Ok(())
}

/// The value of a constant scalar, as the bytes of its C type.
fn constant_bytes(e: &DAE::Exp, elem: &SigTy, out: &mut Vec<u8>) -> bool {
    use DAE::Exp as E;
    match (e, elem) {
        (E::RCONST { real }, SigTy::Real) => out.extend_from_slice(&real.into_inner().to_ne_bytes()),
        (E::ICONST { integer }, SigTy::Real) => out.extend_from_slice(&(*integer as f64).to_ne_bytes()),
        (E::ICONST { integer } | E::ENUM_LITERAL { index: integer, .. }, SigTy::Int) => {
            out.extend_from_slice(&integer.to_ne_bytes())
        }
        (E::BCONST { bool }, SigTy::Bool) => out.extend_from_slice(&(*bool as i32).to_ne_bytes()),
        (E::SHARED_LITERAL { exp, .. }, _) => return constant_bytes(exp, elem, out),
        _ => return false,
    }
    true
}

/// The elements of a constant array in row-major order, and its sizes.
fn constant_elements(e: &DAE::Exp, elem: &SigTy, out: &mut Vec<u8>, dims: &mut Vec<u32>, depth: usize) -> bool {
    use DAE::Exp as E;
    let fits = |dims: &mut Vec<u32>, depth: usize, n: usize| match dims.get(depth) {
        Some(d) => *d as usize == n,
        None => {
            dims.push(n as u32);
            true
        }
    };
    let items: Vec<&metamodelica::Ref<DAE::Exp>> = match e {
        E::ARRAY { array, .. } => (&**array).into_iter().collect(),
        E::MATRIX { matrix, .. } => {
            let rows: Vec<_> = (&**matrix).into_iter().collect();
            return fits(dims, depth, rows.len())
                && rows.iter().all(|r| {
                    let row: Vec<&metamodelica::Ref<DAE::Exp>> = (&***r).into_iter().collect();
                    fits(dims, depth + 1, row.len())
                        && row.iter().all(|i| constant_elements(i, elem, out, dims, depth + 2))
                });
        }
        E::SHARED_LITERAL { exp, .. } => return constant_elements(exp, elem, out, dims, depth),
        _ => return constant_bytes(e, elem, out),
    };
    fits(dims, depth, items.len()) && items.iter().all(|i| constant_elements(i, elem, out, dims, depth + 1))
}

/// An array literal of at least 8 constant elements: allocated as usual, its
/// data copied in from constant bytes instead of stored element by element.
fn constant_array(ctx: &mut FnCtx, e: &DAE::Exp) -> Result<Option<u32>> {
    use we::Instruction as I;
    let Ok(t) = exp_sigty(e) else { return Ok(None) };
    let Some((elem, rank)) = scalar_array(&t) else {
        return Ok(None);
    };
    let elem = elem.clone();
    let (mut bytes, mut dims) = (Vec::new(), Vec::new());
    if rank > 2
        || !constant_elements(e, &elem, &mut bytes, &mut dims, 0)
        || dims.len() as u32 != rank
        || dims.iter().product::<u32>() < 8
    {
        return Ok(None);
    }
    let dst = array_slot_of(ctx, &elem)?;
    release_of(ctx, dst, &elem);
    ctx.emit(I::LocalGet(dst));
    for d in &dims {
        ctx.emit(I::I32Const(*d as i32));
    }
    let params = [A::P, A::I, A::I];
    ctx.emit(call(
        format!("simple_alloc_{}d_{}_array", dims.len(), short(&elem)?),
        &params[..1 + dims.len()],
        None,
    ));
    ctx.emit(I::LocalGet(dst));
    ctx.emit(Op::PtrLoad(data_off()));
    let n = bytes.len() as u32;
    ctx.emit(Op::CConst(bytes.into()));
    ctx.emit(Op::CSize(n));
    ctx.emit(call("memcpy", &[A::P; 3], Some(A::P)));
    ctx.emit(I::Drop);
    Ok(Some(dst))
}

/// The sizes in the type of the array literal `e`, if all are constant.
fn constant_dims(e: &DAE::Exp) -> Option<Vec<u32>> {
    let (DAE::Exp::ARRAY { ty, .. } | DAE::Exp::MATRIX { ty, .. }) = e else {
        return None;
    };
    let (mut ty, mut out) = (ty, Vec::new());
    while let DAE::Type::T_ARRAY { ty: inner, dims } = &**ty {
        for d in &**dims {
            let DAE::Dimension::DIM_INTEGER { integer } = &**d else {
                return None;
            };
            out.push(u32::try_from(*integer).ok()?);
        }
        ty = inner;
    }
    Some(out)
}

/// A constant array as C's `_OMC_LIT`: a `base_array_t` over constant data,
/// with sizes whose count is `OMC_RC_IMMORTAL`; nothing to release. Also
/// returns its sizes.
fn literal_array(e: &DAE::Exp) -> Option<(CArray, Vec<i32>)> {
    let t = exp_sigty(e).ok()?;
    let (elem, rank) = scalar_array(&t)?;
    let (mut data, mut dims) = (Vec::new(), Vec::new());
    if !constant_elements(e, elem, &mut data, &mut dims, 0) {
        return None;
    }
    // The elements of an empty array do not show its other sizes.
    if data.is_empty() {
        dims = constant_dims(e)?;
    }
    if dims.len() as u32 != rank {
        return None;
    }
    let dims: Vec<i32> = dims.into_iter().map(|d| d as i32).collect();
    let mut sizes = c_layout::word_bytes(-1);
    sizes.extend(dims.iter().flat_map(|d| d.to_ne_bytes()));
    let lit = CArray {
        ndims: rank,
        sizes: sizes.into(),
        data: data.into(),
    };
    Some((lit, dims))
}

/// An element of the array at `arr`, for subscripts that select one.
pub(super) fn compile_element(
    ctx: &mut FnCtx,
    arr: u32,
    t: &SigTy,
    subs: &List<metamodelica::Ref<DAE::Subscript>>,
) -> Result<WTy> {
    let (elem, rank) = scalar_array(t).ok_or_else(|| not_lowered("compile_element:989"))?;
    let elem = elem.clone();
    if !is_scalar_index(subs, rank) {
        return Err(not_lowered("compile_element:992"));
    }
    let idx = index_subscripts(subs, rank)?;
    emit_element_addr(ctx, arr, &elem, &idx)?;
    ctx.emit(c_runtime::scalar_load(elem.vty(), 0));
    Ok(elem.wty())
}

/// Store `rhs` in an element of the array at `arr`.
pub(super) fn assign_element(
    ctx: &mut FnCtx,
    arr: u32,
    t: &SigTy,
    subs: &List<metamodelica::Ref<DAE::Subscript>>,
    rhs: &DAE::Exp,
) -> Result<()> {
    let (elem, rank) = scalar_array(t).ok_or_else(|| not_lowered("assign_element:1008"))?;
    let elem = elem.clone();
    if !is_scalar_index(subs, rank) {
        let src = compile_array(ctx, rhs)?;
        return indexed_assign(ctx, src, arr, &elem, subs);
    }
    let idx = index_subscripts(subs, rank)?;
    let w = compile_exp(ctx, rhs)?;
    coerce(ctx, w, elem.wty());
    let value = ctx.alloc_temp(elem.vty());
    ctx.emit(we::Instruction::LocalSet(value));
    emit_element_addr(ctx, arr, &elem, &idx)?;
    ctx.emit(we::Instruction::LocalGet(value));
    ctx.emit(c_runtime::scalar_store(elem.vty(), 0));
    Ok(())
}

/// `<t>_array_copy_data(src, dst)` for arrays of type `t`.
pub(super) fn copy_into(ctx: &mut FnCtx, src: u32, dst: u32, t: &SigTy) -> Result<()> {
    let elem = match record_array(t) {
        Some((e, _)) => e.clone(),
        None => elem_of(t)?,
    };
    copy_data(ctx, src, dst, &elem);
    Ok(())
}

/// Copy the array at `src` into the elements of the model array `cref`.
pub(super) fn sim_copy_into(ctx: &mut FnCtx, cref: &DAE::ComponentRef, src: u32) -> Result<()> {
    let (elems, dims, elem) = sim_elements(cref).ok_or_else(|| not_lowered("sim_copy_into:1034"))?;
    let contiguous = sim_contiguous(ctx, &elems, &elem)?;
    store_sim_elements(ctx, src, &elems, &elem, &dims, contiguous)
}

/// `NOT_LOWERED`, and for the statistics where.
fn not_lowered(site: &'static str) -> &'static str {
    note_decline(|| format!("at {site}"));
    NOT_LOWERED
}
