//! Records with String, array or record members: the C struct of the record
//! in memory, and the functions `_records.c` has for it (`<R>_construct_p`,
//! `<R>_copy_p`, and for a record that is not trivial `<R>_release_p`,
//! `<R>_retain_p` and `<R>_disown_p`).

use super::c_arrays::{A, CSlot, call};
use super::*;

const NOT_LOWERED: &str = "CodegenNative: record not lowered";

/// The C struct of a record: its size, its members with their offsets, and its
/// scalar fields for the ABI.
#[derive(Clone)]
pub(crate) struct Layout {
    pub(crate) size: u32,
    pub(crate) align: u32,
    pub(crate) members: Vec<(ArcStr, SigTy, u32)>,
    pub(crate) scalars: Vec<(u32, VTy)>,
}

fn member(t: &SigTy) -> Option<(u32, u32, Vec<(u32, VTy)>)> {
    match t {
        SigTy::Real => Some((8, 8, vec![(0, VTy::F64)])),
        SigTy::Int | SigTy::Bool => Some((4, 4, vec![(0, VTy::I32)])),
        SigTy::Str | SigTy::Ptr => Some((8, 8, vec![(0, VTy::Ptr)])),
        SigTy::Record { .. } => layout(t).map(|l| (l.size, l.align, l.scalars)),
        _ if c_arrays::scalar_array(t).is_some() => {
            Some((c_arrays::BASE_ARRAY_SIZE, 8, c_arrays::base_array().fields.clone()))
        }
        _ => None,
    }
}

pub(crate) fn layout(t: &SigTy) -> Option<Layout> {
    let SigTy::Record { fields, .. } = t else { return None };
    let (mut off, mut align) = (0, 1);
    let mut members = Vec::new();
    let mut scalars = Vec::new();
    for (name, ft) in fields.iter() {
        let (size, a, sc) = member(ft)?;
        off = u32::next_multiple_of(off, a);
        members.push((name.clone(), ft.clone(), off));
        scalars.extend(sc.into_iter().map(|(o, v)| (off + o, v)));
        off += size;
        align = align.max(a);
    }
    if members.is_empty() {
        return None;
    }
    Some(Layout {
        size: off.next_multiple_of(align),
        align,
        members,
        scalars,
    })
}

/// A record that is not flat and whose C struct native code knows.
pub(crate) fn struct_record(t: &SigTy) -> Option<Layout> {
    if flat_fields(t).is_some() {
        return None;
    }
    layout(t)
}

/// The C name of the record type, `underscorePath` of its path.
fn c_type(t: &SigTy) -> Result<String> {
    let SigTy::Record { path, .. } = t else {
        return Err(not_lowered("c_type:69"));
    };
    if path.contains('\'') {
        return Err(not_lowered("c_type:72"));
    }
    Ok(path
        .split('.')
        .map(|p| p.replace('_', "__"))
        .collect::<Vec<_>>()
        .join("_"))
}

fn trivial(t: &SigTy) -> Result<bool> {
    // `SimCodeFunctionUtil.isTrivialRecord`, which `setTrivialRecords` filled.
    let name: ArcStr = c_type(t)?.into();
    Ok(openmodelica_util::Globals::trivialRecords.with(|r| (&*r.borrow()).into_iter().any(|n| *n == name)))
}

/// `<R>_<what>_p(ptr)`, if the record is not trivial.
pub(super) fn emit_rc(ctx: &mut FnCtx, t: &SigTy, what: &str, ptr: u32) -> Result<()> {
    if !trivial(t)? {
        ctx.emit(we::Instruction::LocalGet(ptr));
        ctx.emit(call(format!("{}_{what}_p", c_type(t)?), &[A::P], None));
    }
    Ok(())
}

/// A zeroed struct of the record on the stack, which `_return:` releases.
pub(super) fn record_slot(ctx: &mut FnCtx, t: &SigTy) -> Result<u32> {
    if ctx.native_fn.is_none() && ctx.c_return.is_none() {
        return Err(not_lowered("record_slot:99"));
    }
    let l = layout(t).ok_or_else(|| not_lowered("record_slot:101"))?;
    let local = ctx.alloc_temp(VTy::Ptr);
    let release = match trivial(t)? {
        true => None,
        false => Some(format!("{}_release_p", c_type(t)?).into()),
    };
    ctx.c_slots.push(CSlot {
        local,
        size: l.size,
        release,
    });
    Ok(local)
}

/// `rcReleaseBefore` of a temporary record.
pub(super) fn release_before(ctx: &mut FnCtx, t: &SigTy, ptr: u32) -> Result<()> {
    emit_rc(ctx, t, "release", ptr)
}

/// Copy `size` bytes from `*src` to `*dst`.
pub(super) fn copy_bytes(ctx: &mut FnCtx, src: u32, dst: u32, size: u32) {
    use we::Instruction as I;
    let mut off = 0;
    while off + 8 <= size {
        ctx.emit(I::LocalGet(dst));
        ctx.emit(I::LocalGet(src));
        ctx.emit(Op::PtrLoad(off));
        ctx.emit(Op::PtrStore(off));
        off += 8;
    }
    if off < size {
        ctx.emit(I::LocalGet(dst));
        ctx.emit(I::LocalGet(src));
        ctx.emit(I::I32Load(mem_arg(off, 2)));
        ctx.emit(I::I32Store(mem_arg(off, 2)));
    }
}

/// `omc_ret_ = r; <R>_disown(r);`: the struct to `*dst`, which takes what it
/// holds.
pub(super) fn move_to(ctx: &mut FnCtx, t: &SigTy, src: u32, dst: u32) -> Result<()> {
    let l = layout(t).ok_or_else(|| not_lowered("move_to:142"))?;
    copy_bytes(ctx, src, dst, l.size);
    emit_rc(ctx, t, "disown", src)
}

/// `varOutput` of a record output after the first: `<R>_release(*out); *out =
/// r; <R>_disown(r);` if `out` is not NULL.
pub(super) fn store_output(ctx: &mut FnCtx, t: &SigTy, value: u32, out: u32) -> Result<()> {
    use we::Instruction as I;
    ctx.emit(I::LocalGet(out));
    ctx.emit(I::I32Eqz);
    ctx.emit(I::I32Eqz);
    ctx.emit(I::If(we::BlockType::Empty));
    emit_rc(ctx, t, "release", out)?;
    move_to(ctx, t, value, out)?;
    ctx.emit(I::End);
    Ok(())
}

/// `varInitLocal` of a record variable of a function: `<R>_construct`, then
/// the binding.
pub(super) fn init_var(ctx: &mut FnCtx, v: &SimCodeFunction::Variable::Variable, ptr: u32) -> Result<()> {
    let SimCodeFunction::Variable::Variable::VARIABLE {
        name,
        ty,
        value,
        bind_from_outside,
        ..
    } = v
    else {
        return Err(not_lowered("init_var:172"));
    };
    if *bind_from_outside {
        return Err(not_lowered("init_var:175"));
    }
    let (_, t) = var_name_ty(v)?;
    let path = match &t {
        SigTy::Record { path, .. } => path.clone(),
        _ => return Err(not_lowered("init_var:180")),
    };
    // A member bound from outside makes `<R>_construct_p` take it.
    if record_decl_fields(&path).is_none_or(|d| d.iter().any(|f| f.bind_outside)) {
        return Err(not_lowered("init_var:184"));
    }
    ctx.emit_thread_data();
    ctx.emit(we::Instruction::LocalGet(ptr));
    ctx.emit(call(format!("{}_construct_p", c_type(&t)?), &[A::P, A::P], None));
    if let Some(value) = value {
        let lhs = DAE::Exp::CREF {
            componentRef: name.clone(),
            ty: ty.clone(),
        };
        compile_assign(ctx, &lhs, value)?;
    }
    Ok(())
}

/// The value of a record expression: a local that points at its struct, a
/// variable or a temporary of the function.
pub(super) fn compile_struct(ctx: &mut FnCtx, e: &DAE::Exp) -> Result<u32> {
    use DAE::Exp as E;
    match e {
        E::SHARED_LITERAL { exp, .. } => compile_struct(ctx, exp),
        E::CREF { componentRef, .. } if ctx.native_fn.is_none() => compile_sim_record(ctx, componentRef),
        E::CREF { componentRef, .. } => {
            let (ptr, t, subs) = member_addr(ctx, componentRef)?;
            if !subs.is_empty() || struct_record(&t).is_none() {
                return Err(not_lowered("compile_struct:209"));
            }
            Ok(ptr)
        }
        E::RSUB { exp, fieldName, .. } => {
            let t = exp_sigty(exp)?;
            let base = compile_struct(ctx, exp)?;
            let (ptr, ft) = field(ctx, &t, base, fieldName)?;
            struct_record(&ft).ok_or_else(|| not_lowered("compile_struct:217"))?;
            Ok(ptr)
        }
        E::CALL { path, expLst, attr } if !attr.isFunctionPointerCall && !attr.builtin => {
            let mangled = mangle(path)?;
            let functions = ctx
                .c_function(&mangled)
                .ok_or_else(|| not_lowered("compile_struct:222"))?;
            let outs = c_runtime::emit_function_call_values(ctx, &functions[&mangled], expLst, &attr.ty)?;
            match outs.first().map(|o| o.as_slice()) {
                Some([slot]) if struct_record(&sig_ty_quiet(&attr.ty)?).is_some() => Ok(*slot),
                _ => Err(not_lowered("compile_struct:226")),
            }
        }
        E::RECORD { ty, exps, comp, .. } => compile_record_exp(ctx, ty, exps, comp),
        _ => Err(not_lowered("compile_struct:230")),
    }
}

/// A record expression `R(f1 = e1, ...)` in a temporary, its members retained
/// as `daeExpRecord` does it.
fn compile_record_exp(
    ctx: &mut FnCtx,
    ty: &DAE::Type,
    exps: &List<metamodelica::Ref<DAE::Exp>>,
    comp: &List<ArcStr>,
) -> Result<u32> {
    let t = sig_ty_quiet(ty)?;
    let l = struct_record(&t).ok_or_else(|| not_lowered("compile_record_exp:243"))?;
    let exps: Vec<&metamodelica::Ref<DAE::Exp>> = (&**exps).into_iter().collect();
    let comp: Vec<&ArcStr> = (&**comp).into_iter().collect();
    if exps.len() != l.members.len() || comp.len() != l.members.len() {
        return Err(not_lowered("compile_record_exp:247"));
    }
    let tmp = record_slot(ctx, &t)?;
    release_before(ctx, &t, tmp)?;
    for (name, ft, off) in &l.members {
        let k = comp
            .iter()
            .position(|c| *c == name)
            .ok_or_else(|| not_lowered("compile_record_exp:252"))?;
        let dst = ctx.alloc_temp(VTy::Ptr);
        ctx.emit(we::Instruction::LocalGet(tmp));
        ctx.emit(we::Instruction::I32Const(*off as i32));
        ctx.emit(we::Instruction::I32Add);
        ctx.emit(we::Instruction::LocalSet(dst));
        assign_member(ctx, ft, dst, exps[k], true)?;
    }
    Ok(tmp)
}

/// The address of member `name` of the record of type `t` at `base`.
fn field(ctx: &mut FnCtx, t: &SigTy, base: u32, name: &str) -> Result<(u32, SigTy)> {
    let l = layout(t).ok_or_else(|| not_lowered("field:265"))?;
    let (_, ft, off) = l
        .members
        .iter()
        .find(|(n, ..)| n.as_str() == name)
        .ok_or_else(|| not_lowered("field:266"))?;
    let ptr = ctx.alloc_temp(VTy::Ptr);
    ctx.emit(we::Instruction::LocalGet(base));
    ctx.emit(we::Instruction::I32Const(*off as i32));
    ctx.emit(we::Instruction::I32Add);
    ctx.emit(we::Instruction::LocalSet(ptr));
    Ok((ptr, ft.clone()))
}

/// The address and type of what `cref` names in a struct record variable of
/// the function, and the subscripts of its last part.
fn member_addr(
    ctx: &mut FnCtx,
    cref: &DAE::ComponentRef,
) -> Result<(u32, SigTy, List<metamodelica::Ref<DAE::Subscript>>)> {
    use DAE::ComponentRef as C;
    let (ident, subs, rest) = match cref {
        C::CREF_IDENT {
            ident, subscriptLst, ..
        } => (ident, subscriptLst, None),
        C::CREF_QUAL {
            ident,
            subscriptLst,
            componentRef,
            ..
        } => (ident, subscriptLst, Some(componentRef)),
        _ => return Err(not_lowered("member_addr:292")),
    };
    let (local, t) = ctx
        .locals
        .get(ident.as_str())
        .cloned()
        .ok_or_else(|| not_lowered("member_addr:294"))?;
    let Some(rest) = rest else {
        return Ok((local, t, subs.clone()));
    };
    if !subs.is_empty() || struct_record(&t).is_none() {
        return Err(not_lowered("member_addr:299"));
    }
    let mut base = local;
    let mut ty = t;
    let mut cur: &C = rest;
    loop {
        match cur {
            C::CREF_IDENT {
                ident, subscriptLst, ..
            } => {
                let (ptr, ft) = field(ctx, &ty, base, ident)?;
                return Ok((ptr, ft, subscriptLst.clone()));
            }
            C::CREF_QUAL {
                ident,
                subscriptLst,
                componentRef,
                ..
            } if subscriptLst.is_empty() => {
                let (ptr, ft) = field(ctx, &ty, base, ident)?;
                layout(&ft).ok_or_else(|| not_lowered("member_addr:319"))?;
                base = ptr;
                ty = ft;
                cur = componentRef;
            }
            _ => return Err(not_lowered("member_addr:324")),
        }
    }
}

/// Whether `cref` names a member of a struct record variable of the function.
pub(super) fn is_member(ctx: &FnCtx, cref: &DAE::ComponentRef) -> bool {
    match cref {
        DAE::ComponentRef::CREF_QUAL { ident, .. } => ctx
            .locals
            .get(ident.as_str())
            .is_some_and(|(_, t)| struct_record(t).is_some()),
        _ => false,
    }
}

/// Read a scalar member, or an element of an array member.
pub(super) fn compile_member(ctx: &mut FnCtx, cref: &DAE::ComponentRef) -> Result<WTy> {
    let (ptr, t, subs) = member_addr(ctx, cref)?;
    if subs.is_empty() {
        if !matches!(t, SigTy::Real | SigTy::Int | SigTy::Bool) {
            return Err(not_lowered("compile_member:345"));
        }
        ctx.emit(we::Instruction::LocalGet(ptr));
        ctx.emit(c_runtime::scalar_load(t.vty(), 0));
        return Ok(t.wty());
    }
    c_arrays::compile_element(ctx, ptr, &t, &subs)
}

/// The array member `cref` names, or its String member (an owned reference).
pub(super) fn member_value(ctx: &mut FnCtx, cref: &DAE::ComponentRef) -> Result<(u32, SigTy)> {
    let (ptr, t, subs) = member_addr(ctx, cref)?;
    if !subs.is_empty() {
        return Err(not_lowered("member_value:358"));
    }
    Ok((ptr, t))
}

/// Assign to a struct record variable of the function, or to a member of one;
/// `false` for another target.
pub(super) fn assign(ctx: &mut FnCtx, cref: &DAE::ComponentRef, rhs: &DAE::Exp) -> Result<bool> {
    let whole = matches!(cref, DAE::ComponentRef::CREF_IDENT { ident, .. }
        if ctx.locals.get(ident.as_str()).is_some_and(|(_, t)| struct_record(t).is_some()));
    if !whole && !is_member(ctx, cref) {
        return Ok(false);
    }
    let (ptr, t, subs) = member_addr(ctx, cref)?;
    if !subs.is_empty() {
        c_arrays::assign_element(ctx, ptr, &t, &subs, rhs)?;
        return Ok(true);
    }
    assign_member(ctx, &t, ptr, rhs, false)?;
    Ok(true)
}

/// Store `rhs` in the member of type `t` at `dst`. A fresh member (of a new
/// record) holds nothing yet; else what it held is released or copied over, as
/// `rcAssignRetain` and `<R>_copy` do.
fn assign_member(ctx: &mut FnCtx, t: &SigTy, dst: u32, rhs: &DAE::Exp, fresh: bool) -> Result<()> {
    use we::Instruction as I;
    match t {
        SigTy::Real | SigTy::Int | SigTy::Bool => {
            ctx.emit(I::LocalGet(dst));
            let w = compile_exp(ctx, rhs)?;
            coerce(ctx, w, t.wty());
            ctx.emit(c_runtime::scalar_store(t.vty(), 0));
        }
        SigTy::Str => {
            let value = c_runtime::emit_string(ctx, rhs)?;
            let old = ctx.alloc_temp(VTy::Ptr);
            ctx.emit(I::LocalGet(dst));
            ctx.emit(Op::PtrLoad(0));
            ctx.emit(I::LocalSet(old));
            ctx.emit(I::LocalGet(dst));
            ctx.emit(I::LocalGet(value));
            ctx.emit(Op::PtrStore(0));
            if !fresh {
                c_runtime::release_string(ctx, old);
            }
        }
        _ if c_arrays::scalar_array(t).is_some() => {
            let src = c_arrays::compile_array(ctx, rhs)?;
            match fresh {
                // `omc_array_release(&m); m = a; omc_array_retain(&m);`
                true => {
                    for off in (0..c_arrays::BASE_ARRAY_SIZE).step_by(8) {
                        ctx.emit(I::LocalGet(dst));
                        ctx.emit(I::LocalGet(src));
                        ctx.emit(Op::PtrLoad(off));
                        ctx.emit(Op::PtrStore(off));
                    }
                    ctx.emit(I::LocalGet(dst));
                    ctx.emit(call("omc_array_retain", &[A::P], None));
                }
                false => c_arrays::copy_into(ctx, src, dst, t)?,
            }
        }
        SigTy::Record { .. } if flat_fields(t).is_some() => {
            let fields = flat_fields(t)
                .cloned()
                .ok_or_else(|| not_lowered("assign_member:423"))?;
            let vals = compile_flat(ctx, rhs, &fields)?;
            c_runtime::store_value(ctx, dst, t, &vals);
        }
        SigTy::Record { .. } => {
            let src = compile_struct(ctx, rhs)?;
            if fresh {
                let l = layout(t).ok_or_else(|| not_lowered("assign_member:430"))?;
                copy_bytes(ctx, src, dst, l.size);
                emit_rc(ctx, t, "retain", dst)?;
            } else {
                ctx.emit(I::LocalGet(src));
                ctx.emit(I::LocalGet(dst));
                ctx.emit(call(format!("{}_copy_p", c_type(t)?), &[A::P, A::P], None));
            }
        }
        _ => return Err(not_lowered("assign_member:439")),
    }
    Ok(())
}

/// A scalar member of a record expression (`f(x).p`).
pub(super) fn compile_rsub(ctx: &mut FnCtx, exp: &DAE::Exp, name: &str) -> Result<WTy> {
    let t = exp_sigty(exp)?;
    let base = compile_struct(ctx, exp)?;
    let (ptr, ft) = field(ctx, &t, base, name)?;
    if !matches!(ft, SigTy::Real | SigTy::Int | SigTy::Bool) {
        return Err(not_lowered("compile_rsub:450"));
    }
    ctx.emit(we::Instruction::LocalGet(ptr));
    ctx.emit(c_runtime::scalar_load(ft.vty(), 0));
    Ok(ft.wty())
}

/// The stack struct of a record variable of a function.
pub(super) fn slot(t: &SigTy, local: u32) -> Result<CSlot> {
    let l = layout(t).ok_or_else(|| not_lowered("slot:459"))?;
    Ok(CSlot {
        local,
        size: l.size,
        release: match trivial(t)? {
            true => None,
            false => Some(format!("{}_release_p", c_type(t)?).into()),
        },
    })
}

/// The members of the model record `cref`, with their crefs.
fn sim_members(cref: &DAE::ComponentRef) -> Result<(SigTy, Vec<(SigTy, u32, metamodelica::Ref<DAE::ComponentRef>)>)> {
    let leaf_ty = cref_leaf_value_type(cref)?;
    let t = sig_ty_quiet(&leaf_ty)?;
    let l = layout(&t).ok_or_else(|| not_lowered("sim_members:474"))?;
    let fields = record_fields(&leaf_ty)?.ok_or_else(|| not_lowered("sim_members:475"))?;
    if fields.len() != l.members.len() {
        return Err(not_lowered("sim_members:477"));
    }
    let members = l
        .members
        .iter()
        .zip(&fields)
        .map(|((name, ft, off), f)| {
            let field_cref = cref_append_field(cref, name, f.ty.clone());
            (ft.clone(), *off, field_cref)
        })
        .collect();
    Ok((t, members))
}

/// Fill the struct at `dst` from the variables of the model record `cref`, as
/// `<R>_wrap_vars` does.
fn fill_from_vars(ctx: &mut FnCtx, dst: u32, cref: &DAE::ComponentRef) -> Result<()> {
    use we::Instruction as I;
    let (_, members) = sim_members(cref)?;
    for (ft, off, field_cref) in members {
        let at = ctx.alloc_temp(VTy::Ptr);
        ctx.emit(I::LocalGet(dst));
        ctx.emit(I::I32Const(off as i32));
        ctx.emit(I::I32Add);
        ctx.emit(I::LocalSet(at));
        match &ft {
            SigTy::Real | SigTy::Int | SigTy::Bool => {
                ctx.emit(I::LocalGet(at));
                let w = compile_sim_cref_read(ctx, &field_cref)?.ok_or_else(|| not_lowered("fill_from_vars:505"))?;
                coerce(ctx, w, ft.wty());
                ctx.emit(c_runtime::scalar_store(ft.vty(), 0));
            }
            SigTy::Str => {
                let e = DAE::Exp::CREF {
                    componentRef: field_cref.clone(),
                    ty: metamodelica::Ref::new(DAE::Type::T_STRING {
                        varLst: Default::default(),
                    }),
                };
                let value = c_runtime::emit_string(ctx, &e)?;
                let old = ctx.alloc_temp(VTy::Ptr);
                ctx.emit(I::LocalGet(at));
                ctx.emit(Op::PtrLoad(0));
                ctx.emit(I::LocalSet(old));
                ctx.emit(I::LocalGet(at));
                ctx.emit(I::LocalGet(value));
                ctx.emit(Op::PtrStore(0));
                c_runtime::release_string(ctx, old);
            }
            SigTy::Record { .. } => fill_from_vars(ctx, at, &field_cref)?,
            _ if c_arrays::scalar_array(&ft).is_some() => {
                let arr = c_arrays::compile_sim_array(ctx, &field_cref)?;
                ctx.emit(I::LocalGet(at));
                ctx.emit(call("omc_array_release", &[A::P], None));
                for o in (0..c_arrays::BASE_ARRAY_SIZE).step_by(8) {
                    ctx.emit(I::LocalGet(at));
                    ctx.emit(I::LocalGet(arr));
                    ctx.emit(Op::PtrLoad(o));
                    ctx.emit(Op::PtrStore(o));
                }
                ctx.emit(I::LocalGet(at));
                ctx.emit(call("omc_array_retain", &[A::P], None));
            }
            _ => return Err(not_lowered("fill_from_vars:540")),
        }
    }
    Ok(())
}

/// A model record of a C model in a temporary struct.
fn compile_sim_record(ctx: &mut FnCtx, cref: &DAE::ComponentRef) -> Result<u32> {
    let (t, _) = sim_members(cref)?;
    struct_record(&t).ok_or_else(|| not_lowered("compile_sim_record:549"))?;
    let tmp = record_slot(ctx, &t)?;
    fill_from_vars(ctx, tmp, cref)?;
    Ok(tmp)
}

/// Store the members of the struct at `src` in the variables of the model
/// record `cref`.
fn store_to_vars(ctx: &mut FnCtx, src: u32, cref: &DAE::ComponentRef) -> Result<()> {
    use we::Instruction as I;
    let (_, members) = sim_members(cref)?;
    for (ft, off, field_cref) in members {
        let at = ctx.alloc_temp(VTy::Ptr);
        ctx.emit(I::LocalGet(src));
        ctx.emit(I::I32Const(off as i32));
        ctx.emit(I::I32Add);
        ctx.emit(I::LocalSet(at));
        match &ft {
            SigTy::Real | SigTy::Int | SigTy::Bool => {
                let v = ctx.alloc_temp(ft.vty());
                ctx.emit(I::LocalGet(at));
                ctx.emit(c_runtime::scalar_load(ft.vty(), 0));
                ctx.emit(I::LocalSet(v));
                let rhs = RhsSource::Temp {
                    local: v,
                    wty: ft.wty(),
                };
                if !compile_sim_cref_assign(ctx, &field_cref, rhs)? {
                    return Err(not_lowered("store_to_vars:577"));
                }
            }
            SigTy::Record { .. } => store_to_vars(ctx, at, &field_cref)?,
            _ if c_arrays::scalar_array(&ft).is_some() => c_arrays::sim_copy_into(ctx, &field_cref, at)?,
            _ => return Err(not_lowered("store_to_vars:582")),
        }
    }
    Ok(())
}

/// `cref := rhs` for a model record of a C model: the value, then each member
/// into its variables (`assignRhsExpToRecordCrefSimContext`); `false` if `cref`
/// is not such a record.
pub(super) fn sim_assign(ctx: &mut FnCtx, cref: &DAE::ComponentRef, rhs: &DAE::Exp) -> Result<bool> {
    let Ok(leaf_ty) = cref_leaf_value_type(cref) else {
        return Ok(false);
    };
    let Ok(t) = sig_ty_quiet(&leaf_ty) else {
        return Ok(false);
    };
    if !matches!(t, SigTy::Record { .. }) {
        return Ok(false);
    }
    let src = match flat_fields(&t) {
        // A record of scalars: its fields into a struct.
        Some(fields) => {
            let fields = fields.clone();
            let vals = compile_flat(ctx, rhs, &fields)?;
            let l = layout(&t).ok_or_else(|| not_lowered("sim_assign:606"))?;
            let tmp = ctx.alloc_temp(VTy::Ptr);
            ctx.emit(Op::CScratch(l.size.max(8)));
            ctx.emit(we::Instruction::LocalSet(tmp));
            c_runtime::store_value(ctx, tmp, &t, &vals);
            tmp
        }
        None => compile_struct(ctx, rhs)?,
    };
    store_to_vars(ctx, src, cref)?;
    Ok(true)
}

/// `NOT_LOWERED`, and for the statistics where.
fn not_lowered(site: &'static str) -> &'static str {
    note_decline(|| format!("at {site}"));
    NOT_LOWERED
}
