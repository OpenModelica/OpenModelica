//! Records with String, array or record members: the C struct of the record
//! in memory, and the functions `_records.c` has for it (`<R>_construct_p`,
//! `<R>_copy_p`, and for a record that is not trivial `<R>_release_p`,
//! `<R>_retain_p` and `<R>_disown_p`).

use super::c_arrays::{A, CSlot, call};
use super::*;
use openmodelica_codegen_util::SimCodeCodegenUtil;
use std::collections::HashSet;

const NOT_LOWERED: &str = "Codegen: record not lowered";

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
        SigTy::Str | SigTy::Ptr => Some((c_layout::ptr_size(), c_layout::ptr_size(), vec![(0, VTy::Ptr)])),
        SigTy::Record { .. } => layout(t).map(|l| (l.size, l.align, l.scalars)),
        _ if c_arrays::value_array(t).is_some()
            || c_arrays::record_array(t).is_some()
            || c_arrays::struct_record_array(t).is_some() =>
        {
            Some((
                c_arrays::base_array_size(),
                c_layout::ptr_size(),
                c_arrays::base_array().fields.clone(),
            ))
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

/// The C name of the record type, `AbsynUtil.pathStringUnquoteReplaceDot` of
/// its path, as the record declaration has it.
pub(super) fn c_type(t: &SigTy) -> Result<String> {
    let SigTy::Record { path, .. } = t else {
        return Err(not_lowered("c_type:69"));
    };
    Ok(path_idents(path)
        .into_iter()
        .map(|p| openmodelica_util::System::unquoteIdentifier(p.replace('_', "__").as_str().into()).to_string())
        .collect::<Vec<_>>()
        .join("_"))
}

/// The identifiers of a dotted path. A quoted identifier keeps its dots.
fn path_idents(path: &str) -> Vec<&str> {
    let (mut idents, mut start, mut quoted, mut escaped) = (Vec::new(), 0, false, false);
    for (i, c) in path.char_indices() {
        match c {
            _ if escaped => escaped = false,
            '\\' if quoted => escaped = true,
            '\'' => quoted = !quoted,
            '.' if !quoted => {
                idents.push(&path[start..i]);
                start = i + 1;
            }
            _ => {}
        }
    }
    idents.push(&path[start..]);
    idents
}

pub(super) fn trivial(t: &SigTy) -> Result<bool> {
    // `SimCodeFunctionUtil.isTrivialRecord`, which `setTrivialRecords` filled.
    let name: ArcStr = c_type(t)?.into();
    Ok(openmodelica_util::Globals::trivialRecords.with(|r| (&*r.borrow()).into_iter().any(|n| *n == name)))
}

/// `<R>_<what>_p(ptr)`, if the record is not trivial.
pub(super) fn emit_rc(ctx: &mut FnCtx, t: &SigTy, what: &str, ptr: u32) -> Result<()> {
    if !trivial(t)? && !(what == "release" && release_inline(ctx, t, ptr)) {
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
        record: release.as_ref().map(|_| t.clone()),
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
    let (mut off, word) = (0, c_layout::ptr_size());
    while off + word <= size {
        ctx.emit(I::LocalGet(dst));
        ctx.emit(I::LocalGet(src));
        ctx.emit(Op::PtrLoad(off));
        ctx.emit(Op::PtrStore(off));
        off += word;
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
    emit_construct(ctx, ty, &t, ptr, true)?;
    if let Some(value) = value {
        let lhs = DAE::Exp::CREF {
            componentRef: name.clone(),
            ty: ty.clone(),
        };
        compile_assign(ctx, &lhs, value)?;
    }
    Ok(())
}

/// `<R>_construct(threadData, *ptr)` of the record type `ty` (`t`): with the
/// members of `ty` bound from outside, `<R>_<i>..._construct_p` and their
/// values (`recordInitOutsideBindings`). `declared`: the declaration of `R`
/// is known, without a member bound from outside, which makes
/// `<R>_construct_p` take it.
fn emit_construct(ctx: &mut FnCtx, ty: &DAE::Type, t: &SigTy, ptr: u32, declared: bool) -> Result<()> {
    let path = match t {
        SigTy::Record { path, .. } => path.clone(),
        _ => return Err(not_lowered("init_var:180")),
    };
    if declared && record_decl_fields(&path).is_none_or(|d| d.iter().any(|f| f.bind_outside)) {
        return Err(not_lowered("init_var:184"));
    }
    let mut suffix = String::new();
    let mut outside = Vec::new();
    if let DAE::Type::T_COMPLEX { varLst, .. } = ty {
        for (i, m) in (&**varLst).into_iter().enumerate() {
            if !m.bind_from_outside {
                continue;
            }
            let DAE::Binding::EQBOUND { exp, .. } = &*m.binding else {
                return Err(not_lowered("init_var:outside binding"));
            };
            suffix.push_str(&format!("_{}", i + 1));
            outside.push((exp.clone(), sig_ty_quiet(&m.ty)?));
        }
    }
    ctx.emit_thread_data();
    ctx.emit(we::Instruction::LocalGet(ptr));
    if outside.is_empty() {
        ctx.emit(call(format!("{}_construct_p", c_type(t)?), &[A::P, A::P], None));
        return Ok(());
    }
    let mut in_tys = vec![SigTy::Ptr];
    let mut strings = Vec::new();
    for (e, mt) in &outside {
        c_runtime::push_arg(ctx, e, mt, &mut strings)?;
        in_tys.push(mt.clone());
    }
    let sig = c_runtime::c_signature(format!("{}{suffix}_construct_p", c_type(t)?), &in_tys, &[]);
    ctx.emit(Op::CCall(Arc::new(sig)));
    for s in strings {
        c_runtime::release_string(ctx, s);
    }
    Ok(())
}

/// `<R>_array_get(a, 1, i)` of a record array expression `a`: a local that
/// points at the element.
fn array_element(ctx: &mut FnCtx, a: &DAE::Exp, sub: &List<metamodelica::Ref<DAE::Subscript>>) -> Result<u32> {
    use we::Instruction as I;
    let t = exp_sigty(a)?;
    let (elem, 1) = c_arrays::record_array(&t).ok_or_else(|| not_lowered("compile_struct:asub"))? else {
        return Err(not_lowered("compile_struct:asub"));
    };
    let size = c_arrays::elem_size(elem);
    let [sub] = (&**sub).into_iter().collect::<Vec<_>>()[..] else {
        return Err(not_lowered("compile_struct:asub"));
    };
    let DAE::Subscript::INDEX { exp: index } = &**sub else {
        return Err(not_lowered("compile_struct:asub"));
    };
    let arr = c_arrays::compile_array(ctx, a)?;
    let out = ctx.alloc_temp(VTy::Ptr);
    ctx.emit(I::LocalGet(arr));
    ctx.emit(Op::PtrLoad(c_arrays::data_off()));
    let w = compile_exp(ctx, index)?;
    coerce(ctx, w, WTy::I32);
    ctx.emit(I::I32Const(1));
    ctx.emit(I::I32Sub);
    ctx.emit(Op::PtrIndex(size));
    ctx.emit(I::LocalSet(out));
    Ok(out)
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
            if subs.is_empty() && struct_record(&t).is_some() {
                return Ok(ptr);
            }
            // `d[i]` of an array of records.
            match c_arrays::struct_record_array(&t) {
                Some((elem, rank)) if is_scalar_index(&subs, rank) => {
                    let elem = elem.clone();
                    let idx = index_subscripts(&subs, rank)?;
                    c_arrays::emit_element_addr(ctx, ptr, &elem, &idx)?;
                    let at = ctx.alloc_temp(VTy::Ptr);
                    ctx.emit(we::Instruction::LocalSet(at));
                    Ok(at)
                }
                _ => Err(not_lowered("compile_struct:209")),
            }
        }
        E::RSUB { exp, fieldName, .. } => {
            let t = exp_sigty(exp)?;
            let base = compile_struct(ctx, exp)?;
            let (ptr, ft) = field(ctx, &t, base, fieldName)?;
            struct_record(&ft).ok_or_else(|| not_lowered("compile_struct:217"))?;
            Ok(ptr)
        }
        // A function value returns its record unboxed here.
        E::UNBOX { exp, .. } if matches!(&**exp, E::CALL { attr, .. } if attr.isFunctionPointerCall) => {
            compile_struct(ctx, exp)
        }
        E::CALL { .. } if let Some(arg) = identity_builtin_arg(e) => compile_struct(ctx, &arg),
        E::CALL { path, expLst, attr } if attr.isFunctionPointerCall => {
            let Absyn::Path::IDENT { name } = &**path else {
                return Err(not_lowered("compile_struct:function value"));
            };
            let (outs, results) = super::c_closures::emit_call_values(ctx, name, expLst, &attr.ty, &|_| false)?;
            match (outs.first().map(|o| o.as_slice()), results.first()) {
                (Some([slot]), Some(r)) if struct_record(r).is_some() => Ok(*slot),
                _ => Err(not_lowered("compile_struct:function value")),
            }
        }
        E::CALL { path, expLst, attr } if !attr.isFunctionPointerCall && !attr.builtin => {
            let mangled = mangle(path)?;
            let functions = ctx
                .c_function(&mangled)
                .ok_or_else(|| not_lowered("compile_struct:222"))?;
            let outs = c_runtime::emit_function_call_values(ctx, &functions[&mangled], expLst, &attr.ty, &|_| false)?;
            match outs.first().map(|o| o.as_slice()) {
                Some([slot]) if struct_record(&sig_ty_quiet(&attr.ty)?).is_some() => Ok(*slot),
                _ => Err(not_lowered("compile_struct:226")),
            }
        }
        E::RECORD { ty, exps, comp, .. } => compile_record_exp(ctx, &sig_ty_quiet(ty)?, exps, comp),
        E::METARECORDCALL {
            path, args, fieldNames, ..
        } => compile_record_exp(ctx, &metarecord_sigty(path)?, args, fieldNames),
        E::BOX { exp } => compile_struct(ctx, exp),
        E::UNBOX { exp, .. } if boxed_record_literal(exp) => compile_struct(ctx, exp),
        E::TSUB { exp, ix, .. } if let E::CALL { path, expLst, attr } = &**exp => {
            match c_runtime::tsub_output(ctx, path, expLst, attr, *ix, |r| struct_record(r).is_some())? {
                Some((slot, _)) => Ok(slot[0]),
                None => Err(not_lowered("compile_struct:tsub")),
            }
        }
        // `{r1, r2, ...}[i]`: the record of the element, as the `switch` of
        // `daeExpAsub`.
        E::ASUB { exp, sub } => {
            use we::Instruction as I;
            let array = match &**exp {
                E::SHARED_LITERAL { exp, .. } => exp,
                _ => exp,
            };
            let E::ARRAY { array: items, .. } = &**array else {
                return array_element(ctx, exp, sub);
            };
            let subs: Vec<&metamodelica::Ref<DAE::Subscript>> = (&**sub).into_iter().collect();
            let [sub] = subs.as_slice() else {
                return Err(not_lowered("compile_struct:asub"));
            };
            let DAE::Subscript::INDEX { exp: index } = &***sub else {
                return Err(not_lowered("compile_struct:asub"));
            };
            let items: Vec<&metamodelica::Ref<DAE::Exp>> = (&**items).into_iter().collect();
            let k = ctx.alloc_temp(WTy::I32);
            let w = compile_exp(ctx, index)?;
            coerce(ctx, w, WTy::I32);
            ctx.emit(I::LocalSet(k));
            let out = ctx.alloc_temp(VTy::Ptr);
            for (n, item) in items.iter().enumerate() {
                ctx.emit(I::LocalGet(k));
                ctx.emit(I::I32Const(n as i32 + 1));
                ctx.emit(I::I32Eq);
                ctx.emit(I::If(we::BlockType::Empty));
                let p = compile_struct(ctx, item)?;
                ctx.emit(I::LocalGet(p));
                ctx.emit(I::LocalSet(out));
                ctx.emit(I::Else);
            }
            ctx.emit_thread_data();
            ctx.emit(Op::CStr(dumped_exp(array)?.as_str().into()));
            ctx.emit(I::LocalGet(k));
            ctx.emit(I::I32Const(items.len() as i32));
            ctx.emit(call("omc_index_out_of_bounds", &[A::P, A::P, A::I, A::I], None));
            ctx.emit(Op::CSize(0));
            ctx.emit(I::LocalSet(out));
            for _ in &items {
                ctx.emit(I::End);
            }
            Ok(out)
        }
        // `cond ? a : b`: the record of the branch taken.
        E::IFEXP {
            expCond,
            expThen,
            expElse,
        } => {
            use we::Instruction as I;
            let out = ctx.alloc_temp(VTy::Ptr);
            let c = compile_exp(ctx, expCond)?;
            coerce(ctx, c, WTy::I32);
            ctx.emit(I::If(we::BlockType::Empty));
            let a = compile_struct(ctx, expThen)?;
            ctx.emit(I::LocalGet(a));
            ctx.emit(I::LocalSet(out));
            ctx.emit(I::Else);
            let b = compile_struct(ctx, expElse)?;
            ctx.emit(I::LocalGet(b));
            ctx.emit(I::LocalSet(out));
            ctx.emit(I::End);
            Ok(out)
        }
        other => {
            let why = not_lowered("compile_struct:230");
            note_decline(|| format!("record expression {}", exp_variant_name(other)));
            Err(why)
        }
    }
}

pub(super) fn boxed_record_literal(e: &DAE::Exp) -> bool {
    match e {
        DAE::Exp::SHARED_LITERAL { exp, .. } => boxed_record_literal(exp),
        DAE::Exp::METARECORDCALL { .. } => true,
        _ => false,
    }
}

/// A record expression `R(f1 = e1, ...)` in a temporary, its members retained
/// as `daeExpRecord` does it.
pub(super) fn compile_record_exp(
    ctx: &mut FnCtx,
    t: &SigTy,
    exps: &List<metamodelica::Ref<DAE::Exp>>,
    comp: &List<ArcStr>,
) -> Result<u32> {
    let t = t.clone();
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
pub(super) fn field(ctx: &mut FnCtx, t: &SigTy, base: u32, name: &str) -> Result<(u32, SigTy)> {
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
pub(super) fn member_addr(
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
    let (local, t) = match c_arrays::struct_record_array(&t) {
        // `<R>_array_get(d, 1, i).m` of an array input `d`.
        Some((elem, rank)) if is_scalar_index(subs, rank) => {
            let elem = elem.clone();
            let idx = index_subscripts(subs, rank)?;
            c_arrays::emit_element_addr(ctx, local, &elem, &idx)?;
            let at = ctx.alloc_temp(VTy::Ptr);
            ctx.emit(we::Instruction::LocalSet(at));
            (at, elem)
        }
        _ if !subs.is_empty() || struct_record(&t).is_none() => return Err(not_lowered("member_addr:299")),
        _ => (local, t),
    };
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
            // `m[i].f` of an array of records `m`: the struct of the element.
            C::CREF_QUAL {
                ident,
                subscriptLst,
                componentRef,
                ..
            } => {
                let (ptr, ft) = field(ctx, &ty, base, ident)?;
                let (elem, rank) = c_arrays::record_array(&ft)
                    .or_else(|| c_arrays::struct_record_array(&ft))
                    .ok_or_else(|| not_lowered("member_addr:324"))?;
                if !is_scalar_index(subscriptLst, rank) {
                    return Err(not_lowered("member_addr:324"));
                }
                let elem = elem.clone();
                let subs = index_subscripts(subscriptLst, rank)?;
                c_arrays::emit_element_addr(ctx, ptr, &elem, &subs)?;
                let at = ctx.alloc_temp(VTy::Ptr);
                ctx.emit(we::Instruction::LocalSet(at));
                base = at;
                ty = elem;
                cur = componentRef;
            }
            _ => return Err(not_lowered("member_addr:324")),
        }
    }
}

/// Whether `cref` names a member of a struct record variable of the function,
/// or of an element of an array input.
pub(super) fn is_member(ctx: &FnCtx, cref: &DAE::ComponentRef) -> bool {
    match cref {
        DAE::ComponentRef::CREF_QUAL { ident, .. } => ctx
            .locals
            .get(ident.as_str())
            .is_some_and(|(_, t)| struct_record(t).is_some() || c_arrays::struct_record_array(t).is_some()),
        _ => false,
    }
}

/// Read a scalar member, or an element of an array member.
pub(super) fn compile_member(ctx: &mut FnCtx, cref: &DAE::ComponentRef) -> Result<WTy> {
    let (ptr, t, subs) = member_addr(ctx, cref)?;
    if subs.is_empty() {
        if !matches!(t, SigTy::Real | SigTy::Int | SigTy::Bool | SigTy::Ptr) {
            let shown = openmodelica_frontend_dump::ComponentReferenceBasics::printComponentRefStr(
                &metamodelica::Ref::new(cref.clone()),
            );
            note_decline(|| {
                format!(
                    "record member {} of type {t:?}",
                    shown.map(|s| s.to_string()).unwrap_or_default()
                )
            });
            return Err(NOT_LOWERED);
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
    if subs.is_empty() {
        return Ok((ptr, t));
    }
    // An element of a String array member: the address of its slot.
    match c_arrays::value_array(&t) {
        Some((SigTy::Str, rank)) if is_scalar_index(&subs, rank) => {
            let idx = index_subscripts(&subs, rank)?;
            c_arrays::emit_element_addr(ctx, ptr, &SigTy::Str, &idx)?;
            let at = ctx.alloc_temp(VTy::Ptr);
            ctx.emit(we::Instruction::LocalSet(at));
            Ok((at, SigTy::Str))
        }
        _ => Err(not_lowered("member_value:358")),
    }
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

/// An output of type `r` of a call, in `vals`, into a record variable of the
/// function or a member of one: `false` if the target is neither.
pub(super) fn assign_output(ctx: &mut FnCtx, target: &DAE::Exp, r: &SigTy, vals: &[u32]) -> Result<bool> {
    use we::Instruction as I;
    let DAE::Exp::CREF { componentRef, .. } = target else {
        return Ok(false);
    };
    if struct_record(r).is_some() {
        // A record output nobody takes goes at `_return:` with its slot.
        match &**componentRef {
            DAE::ComponentRef::WILD => return Ok(true),
            DAE::ComponentRef::CREF_IDENT {
                ident, subscriptLst, ..
            } if subscriptLst.is_empty() => {
                if let Some((local, t)) = ctx.locals.get(ident.as_str()).cloned()
                    && struct_record(&t).is_some()
                {
                    ctx.emit(I::LocalGet(vals[0]));
                    ctx.emit(I::LocalGet(local));
                    ctx.emit(call(format!("{}_copy_p", c_type(&t)?), &[A::P, A::P], None));
                    return Ok(true);
                }
            }
            _ => {}
        }
        if ctx.native_fn.is_none() && ctx.sim.is_some() {
            store_to_vars(ctx, vals[0], componentRef)?;
            return Ok(true);
        }
    }
    if !is_member(ctx, componentRef) {
        return Ok(false);
    }
    let (ptr, t, subs) = member_addr(ctx, componentRef)?;
    if !subs.is_empty() {
        return Err(not_lowered("assign_output"));
    }
    match &t {
        SigTy::Real | SigTy::Int | SigTy::Bool => {
            ctx.emit(I::LocalGet(ptr));
            ctx.emit(I::LocalGet(vals[0]));
            ctx.emit(c_runtime::scalar_store(t.vty(), 0));
        }
        SigTy::Str => {
            let old = ctx.alloc_temp(VTy::Ptr);
            ctx.emit(I::LocalGet(ptr));
            ctx.emit(Op::PtrLoad(0));
            ctx.emit(I::LocalSet(old));
            ctx.emit(I::LocalGet(ptr));
            ctx.emit(I::LocalGet(vals[0]));
            ctx.emit(Op::PtrStore(0));
            c_runtime::release_string(ctx, old);
        }
        _ if c_arrays::value_array(&t).is_some() => c_arrays::copy_into(ctx, vals[0], ptr, &t)?,
        _ => return Err(not_lowered("assign_output")),
    }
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
        _ if c_arrays::value_array(t).is_some() || c_arrays::record_array(t).is_some() => {
            let src = c_arrays::compile_array(ctx, rhs)?;
            match fresh {
                // `omc_array_release(&m); m = a; omc_array_retain(&m);`
                true => {
                    for off in (0..c_arrays::base_array_size()).step_by(c_layout::ptr_size() as usize) {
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
        note_decline(|| format!("member {name} of {}", dumped_exp(exp).unwrap_or_default()));
        return Err(NOT_LOWERED);
    }
    ctx.emit(we::Instruction::LocalGet(ptr));
    ctx.emit(c_runtime::scalar_load(ft.vty(), 0));
    Ok(ft.wty())
}

/// The stack struct of a record variable of a function.
pub(super) fn slot(t: &SigTy, local: u32) -> Result<CSlot> {
    let l = layout(t).ok_or_else(|| not_lowered("slot:459"))?;
    let counted = !trivial(t)?;
    Ok(CSlot {
        local,
        size: l.size,
        release: match counted {
            false => None,
            true => Some(format!("{}_release_p", c_type(t)?).into()),
        },
        record: counted.then(|| t.clone()),
    })
}

/// The most members that [`release_inline`] releases.
const INLINE_RELEASES: usize = 8;

/// `<R>_release_p(ptr)` as the releases of its members, as a C compiler
/// inlines it, for a record with a few strings and arrays to release; false
/// for another record, with nothing emitted.
pub(crate) fn release_inline(ctx: &mut FnCtx, t: &SigTy, ptr: u32) -> bool {
    let Some(l) = layout(t) else { return false };
    let counted: Vec<(SigTy, u32)> = l
        .members
        .iter()
        .filter(|(_, ft, _)| !matches!(ft, SigTy::Real | SigTy::Int | SigTy::Bool | SigTy::Ptr))
        .map(|(_, ft, off)| (ft.clone(), *off))
        .collect();
    let simple = |ft: &SigTy| *ft == SigTy::Str || c_arrays::value_array(ft).is_some();
    if counted.len() > INLINE_RELEASES || !counted.iter().all(|(ft, _)| simple(ft)) {
        return false;
    }
    for (ft, off) in counted {
        let at = member_ptr(ctx, ptr, off);
        // Cannot fail for a string or an array.
        let _ = rc_member(ctx, &ft, at, "release");
    }
    true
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

/// A record of scalars, its fields in the locals `vals`, into the variables
/// of the model record `cref`.
pub(super) fn sim_store_flat(ctx: &mut FnCtx, cref: &DAE::ComponentRef, vals: &[u32]) -> Result<()> {
    let (_, members) = sim_members(cref)?;
    if members.len() != vals.len() {
        return Err(not_lowered("sim_store_flat"));
    }
    for ((ft, _, mcref), v) in members.iter().zip(vals) {
        let rhs = RhsSource::Temp {
            local: *v,
            wty: ft.wty(),
        };
        if !compile_sim_cref_assign(ctx, mcref, rhs)? {
            return Err(not_lowered("sim_store_flat"));
        }
    }
    Ok(())
}

/// Fill the struct at `dst` from the variables of the model record `cref`, as
/// `<R>_wrap_vars` does.
fn fill_from_vars(ctx: &mut FnCtx, dst: u32, cref: &DAE::ComponentRef) -> Result<()> {
    use we::Instruction as I;
    let (_, members) = sim_members(cref)?;
    let leaf_ty = cref_leaf_value_type(cref)?;
    for (ft, off, field_cref) in members {
        let at = ctx.alloc_temp(VTy::Ptr);
        ctx.emit(I::LocalGet(dst));
        ctx.emit(I::I32Const(off as i32));
        ctx.emit(I::I32Add);
        ctx.emit(I::LocalSet(at));
        let name = openmodelica_frontend_dump::ComponentReferenceBasics::crefLastIdent(&field_cref)?;
        if let Some(value) = constant_member(&leaf_ty, &name) {
            rc_member(ctx, &ft, at, "release")?;
            assign_member(ctx, &ft, at, &value, true)?;
            continue;
        }
        match &ft {
            SigTy::Real | SigTy::Int | SigTy::Bool | SigTy::Ptr => {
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
            _ if let Some((elem, _)) = c_arrays::value_array(&ft) => {
                let release = c_arrays::release_fn(elem);
                let arr = c_arrays::compile_sim_array(ctx, &field_cref)?;
                ctx.emit(I::LocalGet(at));
                ctx.emit(call(release, &[A::P], None));
                for o in (0..c_arrays::base_array_size()).step_by(c_layout::ptr_size() as usize) {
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
            SigTy::Real | SigTy::Int | SigTy::Bool | SigTy::Ptr => {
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
            // `omc_string_store`: the variable takes a reference of its own.
            SigTy::Str => {
                let (value, old) = (ctx.alloc_temp(VTy::Ptr), ctx.alloc_temp(VTy::Ptr));
                if emit_sim_string_elem_addr(ctx, &field_cref)? {
                    let var = ctx.alloc_temp(VTy::Ptr);
                    ctx.emit(I::LocalSet(var));
                    copy_member(ctx, &ft, at, var)?;
                    continue;
                }
                let off = sim_string_slot(ctx, &field_cref)?.ok_or_else(|| not_lowered("store_to_vars:string"))?;
                ctx.emit(I::LocalGet(at));
                ctx.emit(Op::PtrLoad(0));
                ctx.emit(call("omc_rc_retain", &[A::P], Some(A::P)));
                ctx.emit(I::LocalSet(value));
                let rel = ctx.emit_sim_base(off)?;
                ctx.emit(Op::PtrLoad(rel));
                ctx.emit(I::LocalSet(old));
                let rel = ctx.emit_sim_base(off)?;
                ctx.emit(I::LocalGet(value));
                ctx.emit(Op::PtrStore(rel));
                c_runtime::release_string(ctx, old);
            }
            SigTy::Record { .. } => store_to_vars(ctx, at, &field_cref)?,
            _ if c_arrays::value_array(&ft).is_some() => c_arrays::sim_copy_into(ctx, &field_cref, at)?,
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

/// The paths of the records whose C struct an `Include` annotation defines,
/// with a layout that native code does not know (`setExternalStructs`).
pub(crate) fn include_structs(decls: &List<SimCodeFunction::RecordDeclaration>) -> Result<HashSet<String>> {
    use SimCodeFunction::RecordDeclaration as D;
    let structs: Vec<_> = decls
        .into_iter()
        .filter_map(|d| match d {
            D::RECORD_DECL_FULL {
                defPath,
                externalStruct: Some(s),
                ..
            } => Some((defPath, s)),
            _ => None,
        })
        .collect();
    let defined: HashSet<&str> = structs
        .iter()
        .filter(|(_, s)| s.define)
        .map(|(_, s)| s.tag.as_str())
        .collect();
    let mut included = HashSet::default();
    for (path, s) in structs {
        if !s.tag.is_empty() && !defined.contains(s.tag.as_str()) {
            included.insert(AbsynUtil::pathString(path.clone(), arcstr::literal!("."), true, false)?.to_string());
        }
    }
    Ok(included)
}

/// `recordMemberCopyToFromExternal`, to the struct of the members in
/// declaration order: the code generator defines it so, and the wrapper of
/// a struct an `Include` defines takes it (`external_struct_sources`). It
/// has the layout of the record, with `const char*` for a String.
fn copy_external_member(ctx: &mut FnCtx, t: &SigTy, src: u32, dst: u32, to: bool) -> Result<()> {
    use we::Instruction as I;
    match t {
        SigTy::Real | SigTy::Int | SigTy::Bool => {
            ctx.emit(I::LocalGet(dst));
            ctx.emit(I::LocalGet(src));
            ctx.emit(c_runtime::scalar_load(t.vty(), 0));
            ctx.emit(c_runtime::scalar_store(t.vty(), 0));
        }
        SigTy::Str if to => {
            ctx.emit(I::LocalGet(dst));
            ctx.emit(I::LocalGet(src));
            ctx.emit(Op::PtrLoad(0));
            ctx.emit(I::I32Const(c_layout::ptr_size() as i32));
            ctx.emit(I::I32Add);
            ctx.emit(Op::PtrStore(0));
        }
        SigTy::Str => {
            let chars = ctx.alloc_temp(VTy::Ptr);
            ctx.emit(I::LocalGet(src));
            ctx.emit(Op::PtrLoad(0));
            ctx.emit(I::LocalSet(chars));
            let s = c_runtime::emit_string_from_c(ctx, chars);
            c_runtime::emit_string_move(ctx, dst, s);
        }
        SigTy::Record { .. } => {
            ctx.emit(I::LocalGet(src));
            ctx.emit(I::LocalGet(dst));
            ctx.emit(call(copy_external_fn(t, to)?, &[A::P, A::P], None));
        }
        _ => return Err(not_lowered("copy_external_member")),
    }
    Ok(())
}

pub(super) fn copy_external_fn(t: &SigTy, to: bool) -> Result<String> {
    Ok(format!(
        "{}_copy_{}_external_p",
        c_type(t)?,
        if to { "to" } else { "from" }
    ))
}

/// What a native `_records.c` defines.
#[derive(Default)]
pub(crate) struct RecordFile {
    pub(crate) functions: Vec<c_functions::NativeFunction>,
    /// `<R>__desc__fields`, the names of the members.
    pub(crate) field_tables: Vec<(String, Vec<String>)>,
    /// `<R>__desc = {path, name, fields}`: the symbol, `underscorePath`,
    /// `dotPath` and the symbol of the field names.
    pub(crate) descs: Vec<(String, String, String, String)>,
}

/// `recordsFile`: for each record declaration its description and, for a
/// full declaration, `<R>_construct_p`, `<R>_wrap_vars_p`, `<R>_copy_p` and for
/// a record that is not trivial `<R>_release_p`, `<R>_retain_p` and
/// `<R>_disown_p`.
pub(crate) fn record_file(
    decls: &List<SimCodeFunction::RecordDeclaration>,
    functions: &Arc<HashMap<String, c_runtime::CFunction>>,
) -> Result<RecordFile> {
    use SimCodeFunction::RecordDeclaration as D;
    let mut file = RecordFile::default();
    for d in decls {
        match d {
            D::RECORD_DECL_FULL {
                name,
                variables,
                defPath,
                externalStruct,
                ..
            } => {
                let path = AbsynUtil::pathString(defPath.clone(), arcstr::literal!("."), true, false)?;
                let mut members = Vec::new();
                for v in &**variables {
                    let SimCodeFunction::Variable::Variable::VARIABLE { bind_from_outside, .. } = &**v else {
                        return Err(not_lowered("record_file:member"));
                    };
                    if *bind_from_outside {
                        return Err(not_lowered("record_file:outside binding"));
                    }
                    members.push(var_name_ty(v)?);
                }
                let t = SigTy::Record {
                    path: path.as_str().into(),
                    fields: Arc::new(members.iter().map(|(n, t)| (n.as_str().into(), t.clone())).collect()),
                };
                add_desc(
                    &mut file,
                    defPath,
                    &members.iter().map(|(n, _)| n.clone()).collect::<Vec<_>>(),
                )?;
                let l = layout(&t).ok_or_else(|| not_lowered("record_file:layout"))?;
                // `<R>_construct_p(threadData, ths)`.
                let order = SimCodeCodegenUtil::record_init_order(variables)?;
                let vars: Vec<metamodelica::Ref<SimCodeFunction::Variable::Variable>> =
                    (&**variables).into_iter().cloned().collect();
                record_fn(
                    &mut file,
                    functions,
                    &mut |ctx| {
                        ctx.thread_data = 0;
                        // Members can use each other in a cycle.
                        let ats: Vec<u32> = l.members.iter().map(|(_, _, off)| member_ptr(ctx, 1, *off)).collect();
                        for ((mname, ft, _), at) in l.members.iter().zip(&ats) {
                            register_member(ctx, mname, ft, *at);
                        }
                        for k in &order {
                            let (mname, ft, _) = &l.members[*k];
                            construct_member(ctx, &vars[*k], ft, ats[*k])?;
                            register_member(ctx, mname, ft, ats[*k]);
                        }
                        Ok(())
                    },
                    format!("{name}_construct_p"),
                    vec![VTy::Ptr, VTy::Ptr],
                    None,
                )?;
                // `<R>_wrap_vars_p(threadData, dst, in_<member>...)`.
                let in_tys: Vec<SigTy> = std::iter::once(SigTy::Ptr)
                    .chain(members.iter().map(|(_, t)| t.clone()))
                    .collect();
                let sig = c_runtime::c_signature(format!("{name}_wrap_vars_p"), &in_tys, &[]);
                let counted = !trivial(&t)?;
                record_fn(
                    &mut file,
                    functions,
                    &mut |ctx| {
                        for (k, (_, ft, off)) in l.members.iter().enumerate() {
                            let at = member_ptr(ctx, 1, *off);
                            store_member(ctx, ft, at, 2 + k as u32, counted)?;
                        }
                        Ok(())
                    },
                    format!("{name}_wrap_vars_p"),
                    sig.params.to_vec(),
                    sig.agg.clone(),
                )?;
                // `<R>_copy_p(src, dst)`.
                record_fn(
                    &mut file,
                    functions,
                    &mut |ctx| {
                        for (_, ft, off) in &l.members {
                            let (src, dst) = (member_ptr(ctx, 0, *off), member_ptr(ctx, 1, *off));
                            copy_member(ctx, ft, src, dst)?;
                        }
                        Ok(())
                    },
                    format!("{name}_copy_p"),
                    vec![VTy::Ptr, VTy::Ptr],
                    None,
                )?;
                if counted {
                    for what in ["release", "retain", "disown"] {
                        record_fn(
                            &mut file,
                            functions,
                            &mut |ctx| {
                                for (_, ft, off) in &l.members {
                                    let at = member_ptr(ctx, 0, *off);
                                    rc_member(ctx, ft, at, what)?;
                                }
                                Ok(())
                            },
                            format!("{name}_{what}_p"),
                            vec![VTy::Ptr],
                            None,
                        )?;
                    }
                }
                // `recordCopyExternalDefs`.
                if externalStruct.is_some() {
                    for to in [true, false] {
                        record_fn(
                            &mut file,
                            functions,
                            &mut |ctx| {
                                for (_, ft, off) in &l.members {
                                    let (src, dst) = (member_ptr(ctx, 0, *off), member_ptr(ctx, 1, *off));
                                    copy_external_member(ctx, ft, src, dst, to)?;
                                }
                                Ok(())
                            },
                            copy_external_fn(&t, to)?,
                            vec![VTy::Ptr, VTy::Ptr],
                            None,
                        )?;
                    }
                }
            }
            // `recordConstructorDef` of a constructor that takes the members
            // bound from outside as parameters.
            D::RECORD_DECL_ADD_CONSTRCTOR {
                ctor_name,
                variables,
                defPath,
                ..
            } => {
                let vars: Vec<metamodelica::Ref<SimCodeFunction::Variable::Variable>> =
                    (&**variables).into_iter().cloned().collect();
                let members = vars.iter().map(|v| var_name_ty(v)).collect::<Result<Vec<_>>>()?;
                let path = AbsynUtil::pathString(defPath.clone(), arcstr::literal!("."), true, false)?;
                let t = SigTy::Record {
                    path: path.as_str().into(),
                    fields: Arc::new(members.iter().map(|(n, t)| (n.as_str().into(), t.clone())).collect()),
                };
                let l = layout(&t).ok_or_else(|| not_lowered("record_file:layout"))?;
                let bound = |v: &SimCodeFunction::Variable::Variable| {
                    matches!(
                        v,
                        SimCodeFunction::Variable::Variable::VARIABLE {
                            bind_from_outside: true,
                            ..
                        }
                    )
                };
                let order = SimCodeCodegenUtil::record_init_order(variables)?;
                // The parameter of each member bound from outside.
                let mut inputs = HashMap::default();
                let mut in_tys = vec![SigTy::Ptr];
                for (k, (v, (_, ft))) in vars.iter().zip(&members).enumerate() {
                    if bound(v) {
                        inputs.insert(k, 1 + in_tys.len() as u32);
                        if matches!(ft, SigTy::Func { .. }) {
                            return Err(not_lowered("record_file:bound member"));
                        }
                        in_tys.push(ft.clone());
                    }
                }
                let sig = c_runtime::c_signature(format!("{ctor_name}_construct_p"), &in_tys, &[]);
                record_fn(
                    &mut file,
                    functions,
                    &mut |ctx| {
                        ctx.thread_data = 0;
                        let ats: Vec<u32> = l.members.iter().map(|(_, _, off)| member_ptr(ctx, 1, *off)).collect();
                        for ((mname, ft, _), at) in l.members.iter().zip(&ats) {
                            register_member(ctx, mname, ft, *at);
                        }
                        for m in &order {
                            let (v, (mname, ft, _), at) = (&vars[*m], &l.members[*m], ats[*m]);
                            let Some(&k) = inputs.get(m) else {
                                construct_member(ctx, v, ft, at)?;
                                register_member(ctx, mname, ft, at);
                                continue;
                            };
                            let has_value = matches!(
                                &**v,
                                SimCodeFunction::Variable::Variable::VARIABLE { value: Some(_), .. }
                            );
                            if c_arrays::struct_record_array(ft).is_some() {
                                c_arrays::init_record_array(ctx, v, at, Some(k))?;
                                register_member(ctx, mname, ft, at);
                                continue;
                            }
                            // `<t>_array_alloc_copy(in_m, ths->m)`.
                            if let Some((elem, _)) = c_arrays::value_array(ft).or(c_arrays::record_array(ft)) {
                                if !has_value {
                                    return Err(not_lowered("record_file:bound member"));
                                }
                                ctx.emit(we::Instruction::LocalGet(k));
                                ctx.emit(we::Instruction::LocalGet(at));
                                if *elem == SigTy::Str {
                                    ctx.emit(call("omc_string_array_alloc_copy_p", &[A::P, A::P], None));
                                } else {
                                    ctx.emit(Op::CSize(c_arrays::elem_size(elem)));
                                    ctx.emit(call("omc_array_alloc_copy_p", &[A::P, A::P, A::P], None));
                                }
                                register_member(ctx, mname, ft, at);
                                continue;
                            }
                            // `<R>_construct(threadData, ths->m)`, then `<R>_copy(in_m, ths->m)`.
                            if let SigTy::Record { .. } = ft {
                                ctx.emit_thread_data();
                                ctx.emit(we::Instruction::LocalGet(at));
                                ctx.emit(call(format!("{}_construct_p", c_type(ft)?), &[A::P, A::P], None));
                                copy_member(ctx, ft, k, at)?;
                                register_member(ctx, mname, ft, at);
                                continue;
                            }
                            if *ft == SigTy::Str {
                                ctx.emit(we::Instruction::LocalGet(at));
                                ctx.emit(Op::CSize(0));
                                ctx.emit(Op::PtrStore(0));
                            }
                            if has_value {
                                store_member(ctx, ft, at, k, true)?;
                            }
                            register_member(ctx, mname, ft, at);
                        }
                        Ok(())
                    },
                    format!("{ctor_name}_construct_p"),
                    sig.params.to_vec(),
                    sig.agg.clone(),
                )?;
            }
            D::RECORD_DECL_DEF { path, fieldNames } => {
                let names: Vec<String> = (&**fieldNames).into_iter().map(|n| n.to_string()).collect();
                add_desc(&mut file, path, &names)?;
            }
        }
    }
    Ok(file)
}

/// `recordDefinition`: the description of a record for boxed values.
fn add_desc(file: &mut RecordFile, path: &Absyn::Path, names: &[String]) -> Result<()> {
    let mut enc = String::new();
    c_runtime::underscore_path(path, &mut enc);
    // The C template writes none for this one.
    if enc == "SourceInfo_SOURCEINFO" {
        return Ok(());
    }
    let orig = AbsynUtil::pathString(metamodelica::Ref::new(path.clone()), arcstr::literal!("."), true, false)?;
    let fields = format!("{enc}__desc__fields");
    let names = match names.is_empty() {
        true => vec!["no fields".to_string()],
        false => names.to_vec(),
    };
    file.field_tables.push((fields.clone(), names));
    file.descs.push((format!("{enc}__desc"), enc, orig.to_string(), fields));
    Ok(())
}

/// `recordMemberAllocInit` of a member without a binding from outside.
fn construct_member(ctx: &mut FnCtx, v: &SimCodeFunction::Variable::Variable, t: &SigTy, at: u32) -> Result<()> {
    use we::Instruction as I;
    let SimCodeFunction::Variable::Variable::VARIABLE { value, ty, .. } = v else {
        return Err(not_lowered("construct_member:variable"));
    };
    match t {
        _ if c_arrays::value_array(t).is_some() => c_arrays::init_var(ctx, v, at, false),
        _ if c_arrays::record_array(t).is_some() || c_arrays::struct_record_array(t).is_some() => {
            c_arrays::init_record_array(ctx, v, at, None)
        }
        SigTy::Record { .. } => {
            emit_construct(ctx, ty, t, at, false)?;
            // `recordVarAllocInit`: the binding after the construction.
            if let Some(value) = value {
                assign_member(ctx, t, at, value, false)?;
            }
            Ok(())
        }
        SigTy::Str => {
            // `rcZeroAssign`, then the binding.
            ctx.emit(I::LocalGet(at));
            ctx.emit(Op::CSize(0));
            ctx.emit(Op::PtrStore(0));
            if let Some(value) = value {
                let s = c_runtime::emit_string(ctx, value)?;
                ctx.emit(I::LocalGet(at));
                ctx.emit(I::LocalGet(s));
                ctx.emit(Op::PtrStore(0));
            }
            Ok(())
        }
        // An external object without a binding is set later.
        SigTy::Ptr if value.is_none() => {
            ctx.emit(I::LocalGet(at));
            ctx.emit(Op::CSize(0));
            ctx.emit(Op::PtrStore(0));
            Ok(())
        }
        SigTy::Real | SigTy::Int | SigTy::Bool | SigTy::Ptr => {
            if let Some(value) = value {
                ctx.emit(I::LocalGet(at));
                let w = compile_exp(ctx, value)?;
                coerce(ctx, w, t.wty());
                ctx.emit(c_runtime::scalar_store(t.vty(), 0));
            }
            Ok(())
        }
        _ => Err(not_lowered("construct_member:type")),
    }
}

/// A pointer `off` bytes past the pointer in local `base`, in a new local.
fn member_ptr(ctx: &mut FnCtx, base: u32, off: u32) -> u32 {
    let p = ctx.alloc_temp(VTy::Ptr);
    ctx.emit(we::Instruction::LocalGet(base));
    ctx.emit(we::Instruction::I32Const(off as i32));
    ctx.emit(we::Instruction::I32Add);
    ctx.emit(we::Instruction::LocalSet(p));
    p
}

/// A function of `_records.c` whose body `f` makes, inside a `_return:`
/// block.
#[allow(clippy::too_many_arguments)]
fn record_fn(
    file: &mut RecordFile,
    functions: &Arc<HashMap<String, c_runtime::CFunction>>,
    f: &mut dyn FnMut(&mut FnCtx) -> Result<()>,
    fname: String,
    params: Vec<VTy>,
    agg: Option<Arc<CAggSig>>,
) -> Result<()> {
    let mut ctx = c_functions::native_ctx(
        HashMap::default(),
        Vec::new(),
        params.len() as u32,
        HashMap::default(),
        0,
    );
    ctx.emit(we::Instruction::Block(we::BlockType::Empty));
    ctx.native_fn = Some(c_functions::NativeFn {
        return_level: ctx.ctrl_depth(),
        functions: functions.clone(),
        fixed_arrays: HashMap::default(),
    });
    f(&mut ctx)?;
    ctx.emit(we::Instruction::End);
    let slots = ctx.c_slots.clone();
    c_arrays::release_slots(&mut ctx, &slots);
    let (locals, ops) = ctx.finish_native();
    file.functions.push(c_functions::NativeFunction {
        name: fname,
        params,
        result: None,
        locals,
        ops,
        agg,
    });
    Ok(())
}

/// Make member `name` at `at` readable by the defaults of the members after
/// it, as `ths-><name>` in C.
fn register_member(ctx: &mut FnCtx, name: &str, t: &SigTy, at: u32) {
    use we::Instruction as I;
    if let Some(fields) = flat_fields(t) {
        let fields = fields.clone();
        let locals = c_runtime::load_value(ctx, at, t);
        ctx.flat.insert(name.to_string(), super::FlatVar { fields, locals });
        return;
    }
    let local = match t {
        SigTy::Real | SigTy::Int | SigTy::Bool | SigTy::Str | SigTy::Ptr => {
            let v = ctx.alloc_temp(t.vty());
            ctx.emit(I::LocalGet(at));
            ctx.emit(c_runtime::scalar_load(t.vty(), 0));
            ctx.emit(I::LocalSet(v));
            v
        }
        _ if c_arrays::value_array(t).is_some()
            || struct_record(t).is_some()
            || c_arrays::record_array(t).is_some()
            || c_arrays::struct_record_array(t).is_some() =>
        {
            at
        }
        _ => return,
    };
    ctx.locals.insert(name.to_string(), (local, t.clone()));
}

/// `recordCreateFromVarsDef` of one member: the value in parameter `input`.
fn store_member(ctx: &mut FnCtx, t: &SigTy, at: u32, input: u32, counted: bool) -> Result<()> {
    use we::Instruction as I;
    match t {
        SigTy::Real | SigTy::Int | SigTy::Bool | SigTy::Ptr => {
            ctx.emit(I::LocalGet(at));
            ctx.emit(I::LocalGet(input));
            ctx.emit(c_runtime::scalar_store(t.vty(), 0));
        }
        SigTy::Str => {
            let old = ctx.alloc_temp(VTy::Ptr);
            ctx.emit(I::LocalGet(at));
            ctx.emit(Op::PtrLoad(0));
            ctx.emit(I::LocalSet(old));
            ctx.emit(I::LocalGet(at));
            ctx.emit(I::LocalGet(input));
            ctx.emit(Op::PtrStore(0));
            if counted {
                ctx.emit(I::LocalGet(input));
                ctx.emit(call("omc_rc_retain", &[A::P], Some(A::P)));
                ctx.emit(I::Drop);
                c_runtime::release_string(ctx, old);
            }
        }
        _ => {
            let size = layout(t).map_or(c_arrays::base_array_size(), |l| l.size);
            if counted {
                rc_member(ctx, t, at, "release")?;
            }
            copy_bytes(ctx, input, at, size);
            if counted {
                rc_member(ctx, t, at, "retain")?;
            }
        }
    }
    Ok(())
}

/// `generic_array_copy_data` or `generic_array_alloc_copy` of an array of
/// `elem` with `<R>_copy_p`.
pub(super) fn copy_record_array(
    ctx: &mut FnCtx,
    function: &'static str,
    src: u32,
    dst: u32,
    elem: &SigTy,
) -> Result<()> {
    ctx.emit(we::Instruction::LocalGet(src));
    ctx.emit(we::Instruction::LocalGet(dst));
    ctx.emit(Op::CFnAddr(Arc::new(CFn {
        name: format!("{}_copy_p", c_type(elem)?).into(),
        params: (&[VTy::Ptr, VTy::Ptr][..]).into(),
        result: None,
        agg: None,
    })));
    ctx.emit(Op::CSize(c_arrays::elem_size(elem)));
    ctx.emit(call(function, &[A::Arr, A::P, A::P, A::P], None));
    Ok(())
}

/// `recordMemberCopy`.
pub(super) fn copy_member(ctx: &mut FnCtx, t: &SigTy, src: u32, dst: u32) -> Result<()> {
    use we::Instruction as I;
    match t {
        _ if c_arrays::value_array(t).is_some() => c_arrays::copy_into(ctx, src, dst, t),
        // The elements are structs of scalars.
        _ if let Some((elem, _)) = c_arrays::record_array(t) => {
            c_arrays::copy_data(ctx, src, dst, elem);
            Ok(())
        }
        _ if let Some((elem, _)) = c_arrays::struct_record_array(t) => {
            copy_record_array(ctx, "generic_array_copy_data", src, dst, elem)
        }
        SigTy::Record { .. } => {
            ctx.emit(I::LocalGet(src));
            ctx.emit(I::LocalGet(dst));
            ctx.emit(call(format!("{}_copy_p", c_type(t)?), &[A::P, A::P], None));
            Ok(())
        }
        // `omc_string_store`.
        SigTy::Str => {
            let (old, new) = (ctx.alloc_temp(VTy::Ptr), ctx.alloc_temp(VTy::Ptr));
            ctx.emit(I::LocalGet(src));
            ctx.emit(Op::PtrLoad(0));
            ctx.emit(I::LocalSet(new));
            ctx.emit(I::LocalGet(new));
            ctx.emit(call("omc_rc_retain", &[A::P], Some(A::P)));
            ctx.emit(I::Drop);
            ctx.emit(I::LocalGet(dst));
            ctx.emit(Op::PtrLoad(0));
            ctx.emit(I::LocalSet(old));
            ctx.emit(I::LocalGet(dst));
            ctx.emit(I::LocalGet(new));
            ctx.emit(Op::PtrStore(0));
            c_runtime::release_string(ctx, old);
            Ok(())
        }
        SigTy::Real | SigTy::Int | SigTy::Bool | SigTy::Ptr => {
            ctx.emit(I::LocalGet(dst));
            ctx.emit(I::LocalGet(src));
            ctx.emit(c_runtime::scalar_load(t.vty(), 0));
            ctx.emit(c_runtime::scalar_store(t.vty(), 0));
            Ok(())
        }
        _ => Err(not_lowered("copy_member:type")),
    }
}

/// `rcRelease`, `rcRetain` or `rcDisown` of one member.
fn rc_member(ctx: &mut FnCtx, t: &SigTy, at: u32, what: &str) -> Result<()> {
    use we::Instruction as I;
    match t {
        _ if c_arrays::value_array(t).is_some() || c_arrays::record_array(t).is_some() => match what {
            "disown" => {
                for off in [c_arrays::dim_size_off(), c_arrays::data_off()] {
                    ctx.emit(I::LocalGet(at));
                    ctx.emit(Op::CSize(0));
                    ctx.emit(Op::PtrStore(off));
                }
                ctx.emit(I::LocalGet(at));
                ctx.emit(I::I32Const(0));
                ctx.emit(I::I32Store(mem_arg(c_arrays::owns_data_off(), 2)));
            }
            "release" => {
                let elem = c_arrays::value_array(t).map_or(&SigTy::Real, |(e, _)| e);
                ctx.emit(I::LocalGet(at));
                ctx.emit(call(c_arrays::release_fn(elem), &[A::P], None));
            }
            _ => {
                ctx.emit(I::LocalGet(at));
                ctx.emit(call(format!("omc_array_{what}"), &[A::P], None));
            }
        },
        // `<R>_array_release(a)`: `omc_record_array_release` with `<R>_release_p`.
        _ if let Some((elem, _)) = c_arrays::struct_record_array(t) => match what {
            "release" if !trivial(elem)? => {
                ctx.emit(I::LocalGet(at));
                ctx.emit(Op::CFnAddr(Arc::new(CFn {
                    name: format!("{}_release_p", c_type(elem)?).into(),
                    params: (&[VTy::Ptr][..]).into(),
                    result: None,
                    agg: None,
                })));
                ctx.emit(Op::CSize(c_arrays::elem_size(elem)));
                ctx.emit(call("omc_record_array_release", &[A::P, A::P, A::P], None));
            }
            "disown" => {
                for off in [c_arrays::dim_size_off(), c_arrays::data_off()] {
                    ctx.emit(I::LocalGet(at));
                    ctx.emit(Op::CSize(0));
                    ctx.emit(Op::PtrStore(off));
                }
                ctx.emit(I::LocalGet(at));
                ctx.emit(I::I32Const(0));
                ctx.emit(I::I32Store(mem_arg(c_arrays::owns_data_off(), 2)));
            }
            _ => {
                ctx.emit(I::LocalGet(at));
                ctx.emit(call(format!("omc_array_{what}"), &[A::P], None));
            }
        },
        SigTy::Str => match what {
            // `omc_string_move(&s, NULL)`.
            "release" | "disown" => {
                if what == "release" {
                    let s = ctx.alloc_temp(VTy::Ptr);
                    ctx.emit(I::LocalGet(at));
                    ctx.emit(Op::PtrLoad(0));
                    ctx.emit(I::LocalSet(s));
                    c_runtime::release_string(ctx, s);
                }
                ctx.emit(I::LocalGet(at));
                ctx.emit(Op::CSize(0));
                ctx.emit(Op::PtrStore(0));
            }
            _ => {
                ctx.emit(I::LocalGet(at));
                ctx.emit(Op::PtrLoad(0));
                ctx.emit(call("omc_rc_retain", &[A::P], Some(A::P)));
                ctx.emit(I::Drop);
            }
        },
        SigTy::Record { .. } => emit_rc(ctx, t, what, at)?,
        SigTy::Real | SigTy::Int | SigTy::Bool | SigTy::Ptr => {}
        _ => return Err(not_lowered("rc_member:type")),
    }
    Ok(())
}
