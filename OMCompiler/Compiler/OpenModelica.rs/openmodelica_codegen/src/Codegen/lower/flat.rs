//! Flat records: a record whose fields are all Integer/Real/Boolean is held as
//! one wasm local per field instead of a heap object, the way C passes such a
//! struct by value. A function taking or returning a flat record, and returning
//! nothing but scalars and flat records, also gets a `$flat` variant with those
//! fields as multi-value params/results; each variant is reachable from the other
//! through a boxing wrapper.

use super::*;

pub(crate) type FlatFields = Arc<Vec<(ArcStr, SigTy)>>;

const MAX_FLAT_FIELDS: usize = 16;

pub(crate) fn flat_fields(t: &SigTy) -> Option<&FlatFields> {
    let SigTy::Record { fields, .. } = t else { return None };
    let scalar = |t: &SigTy| matches!(t, SigTy::Int | SigTy::Real | SigTy::Bool);
    (!fields.is_empty() && fields.len() <= MAX_FLAT_FIELDS && fields.iter().all(|(_, t)| scalar(t))).then_some(fields)
}

pub(super) fn field_temps(ctx: &mut FnCtx, fields: &FlatFields) -> Vec<u32> {
    fields.iter().map(|(_, t)| ctx.alloc_temp(t.vty())).collect()
}

fn store_value(ctx: &mut FnCtx, e: &DAE::Exp, t: &SigTy) -> Result<u32> {
    let w = compile_exp(ctx, e)?;
    coerce(ctx, w, t.wty());
    let v = ctx.alloc_temp(t.vty());
    ctx.emit(we::Instruction::LocalSet(v));
    Ok(v)
}

/// The flat variable `name`, unless a local shadows it (see `record_default_values`).
pub(super) fn flat_var<'c>(ctx: &'c FnCtx, name: &str) -> Option<&'c FlatVar> {
    if ctx.locals.contains_key(name) {
        return None;
    }
    ctx.flat.get(name)
}

pub(super) fn flat_var_ref<'c>(ctx: &'c FnCtx, e: &DAE::Exp) -> Option<&'c FlatVar> {
    let DAE::Exp::CREF { componentRef, .. } = e else {
        return None;
    };
    flat_cref(ctx, componentRef)
}

pub(super) fn flat_cref<'c>(ctx: &'c FnCtx, cref: &DAE::ComponentRef) -> Option<&'c FlatVar> {
    let DAE::ComponentRef::CREF_IDENT {
        ident, subscriptLst, ..
    } = cref
    else {
        return None;
    };
    if !subscriptLst.is_empty() {
        return None;
    }
    flat_var(ctx, ident)
}

pub(super) fn flat_field_ref(ctx: &FnCtx, cref: &DAE::ComponentRef) -> Option<(FlatVar, usize)> {
    let DAE::ComponentRef::CREF_QUAL {
        ident,
        subscriptLst,
        componentRef,
        ..
    } = cref
    else {
        return None;
    };
    let DAE::ComponentRef::CREF_IDENT {
        ident: field,
        subscriptLst: fsubs,
        ..
    } = &**componentRef
    else {
        return None;
    };
    if !subscriptLst.is_empty() || !fsubs.is_empty() {
        return None;
    }
    let v = flat_var(ctx, ident)?;
    let i = v.fields.iter().position(|(n, _)| n == field)?;
    Some((v.clone(), i))
}

/// Compile the record value `e` into one fresh local per field of `fields`.
pub(super) fn compile_flat(ctx: &mut FnCtx, e: &DAE::Exp, fields: &FlatFields) -> Result<Vec<u32>> {
    use DAE::Exp as E;
    match e {
        E::SHARED_LITERAL { exp, .. } => return compile_flat(ctx, exp, fields),
        E::UNBOX { exp, .. } if c_records::boxed_record_literal(exp) => return compile_flat(ctx, exp, fields),
        E::RECORD { exps, comp, .. }
        | E::METARECORDCALL {
            args: exps,
            fieldNames: comp,
            ..
        } => {
            let expv: Vec<&metamodelica::Ref<DAE::Exp>> = (&**exps).into_iter().collect();
            let compv: Vec<&ArcStr> = (&**comp).into_iter().collect();
            if expv.len() == fields.len() && compv.len() == fields.len() {
                let mut out = Vec::with_capacity(fields.len());
                for (name, t) in fields.iter() {
                    let pos = compv
                        .iter()
                        .position(|n| *n == name)
                        .ok_or("Codegen: record constructor missing field")?;
                    out.push(store_value(ctx, expv[pos], t)?);
                }
                return Ok(out);
            }
        }
        // A model record of a C model: its member variables.
        E::CREF { componentRef, .. } if ctx.native_fn.is_none() => {
            let leaf_ty = cref_leaf_value_type(componentRef)?;
            let decl = record_fields(&leaf_ty)?.ok_or("Codegen: record not lowered")?;
            let mut out = Vec::with_capacity(fields.len());
            for ((_, t), f) in fields.iter().zip(&decl) {
                let field_cref = cref_append_field(componentRef, &f.name, f.ty.clone());
                let w = match constant_member(ctx, &field_cref, &leaf_ty, &f.name) {
                    Some(value) => compile_exp(ctx, &value)?,
                    None => compile_sim_cref_read(ctx, &field_cref)?.ok_or("Codegen: record not lowered")?,
                };
                coerce(ctx, w, t.wty());
                let v = ctx.alloc_temp(t.vty());
                ctx.emit(we::Instruction::LocalSet(v));
                out.push(v);
            }
            return Ok(out);
        }
        E::CREF { componentRef, .. }
            if ctx.native_fn.is_some()
                && let Some(vals) = c_arrays::record_element_values(ctx, componentRef, fields)? =>
        {
            return Ok(vals);
        }
        // `f(x).m` of a C model: a member of a struct record.
        E::RSUB { exp, fieldName, .. } if c_records::struct_record(&exp_sigty(exp)?).is_some() => {
            let t = exp_sigty(exp)?;
            let base = c_records::compile_struct(ctx, exp)?;
            let (ptr, ft) = c_records::field(ctx, &t, base, fieldName)?;
            if flat_fields(&ft).is_none() {
                return Err("Codegen: record not lowered");
            }
            return Ok(c_runtime::load_value(ctx, ptr, &ft));
        }
        // An element of a record array of a C model: the members of its struct.
        E::ASUB { .. } => return load_struct(ctx, e, fields),
        E::CREF { .. } => {
            if let Some(v) = flat_var_ref(ctx, e).cloned() {
                let out = field_temps(ctx, fields);
                for (src, dst) in v.locals.iter().zip(&out) {
                    ctx.emit(we::Instruction::LocalGet(*src));
                    ctx.emit(we::Instruction::LocalSet(*dst));
                }
                return Ok(out);
            }
            if record_local(ctx, e).is_some() {
                return load_struct(ctx, e, fields);
            }
            // A record member of a struct record variable of the function.
            if let E::CREF { componentRef, .. } = e
                && ctx.native_fn.is_some()
                && c_records::is_member(ctx, componentRef)
            {
                let (ptr, t, subs) = c_records::member_addr(ctx, componentRef)?;
                if subs.is_empty() && flat_fields(&t).is_some() {
                    return Ok(c_runtime::load_value(ctx, ptr, &t));
                }
            }
        }
        E::CALL { .. } if let Some(arg) = identity_builtin_arg(e) => return compile_flat(ctx, &arg, fields),
        E::CALL { path, expLst, attr } if !attr.isFunctionPointerCall => {
            let mangled = mangle(path)?;
            if let Some(functions) = ctx.c_function(&mangled) {
                let outs =
                    c_runtime::emit_function_call_values(ctx, &functions[&mangled], expLst, &attr.ty, &|_| false)?;
                return match outs.into_iter().next() {
                    Some(first) if first.len() == fields.len() => Ok(first),
                    _ => Err("Codegen: flat call result does not match its record type"),
                };
            }
            return Err("Codegen: call of a record function that is not lowered");
        }
        // `daeExpTsub` of a flat record output.
        E::TSUB { exp, ix, .. }
            if let E::CALL { path, expLst, attr } = &**exp
                && let Some((vals, _)) =
                    c_runtime::tsub_output(ctx, path, expLst, attr, *ix, |r| flat_fields(r).is_some())? =>
        {
            if vals.len() != fields.len() {
                return Err("Codegen: tuple subscript of this type not lowered");
            }
            return Ok(vals);
        }
        E::IFEXP {
            expCond,
            expThen,
            expElse,
        } => {
            let c = compile_exp(ctx, expCond)?;
            coerce(ctx, c, WTy::I32);
            let out = field_temps(ctx, fields);
            ctx.emit(we::Instruction::If(we::BlockType::Empty));
            for (k, branch) in [expThen, expElse].into_iter().enumerate() {
                if k == 1 {
                    ctx.emit(we::Instruction::Else);
                }
                let vals = compile_flat(ctx, branch, fields)?;
                for (v, o) in vals.iter().zip(&out) {
                    ctx.emit(we::Instruction::LocalGet(*v));
                    ctx.emit(we::Instruction::LocalSet(*o));
                }
            }
            ctx.emit(we::Instruction::End);
            return Ok(out);
        }
        _ => {}
    }
    crate::Codegen::lower::unsupported("a record value of this form here")
}

/// The members of the C struct `e` is, in new locals.
fn load_struct(ctx: &mut FnCtx, e: &DAE::Exp, fields: &FlatFields) -> Result<Vec<u32>> {
    let ptr = c_records::compile_struct(ctx, e)?;
    let layout = c_runtime::c_struct(fields);
    let mut out = Vec::with_capacity(fields.len());
    for (off, vt) in &layout.fields {
        ctx.emit(we::Instruction::LocalGet(ptr));
        ctx.emit(c_runtime::scalar_load(*vt, *off));
        let v = ctx.alloc_temp(*vt);
        ctx.emit(we::Instruction::LocalSet(v));
        out.push(v);
    }
    Ok(out)
}

pub(super) fn assign_flat(ctx: &mut FnCtx, v: &FlatVar, rhs: &DAE::Exp) -> Result<()> {
    let vals = compile_flat(ctx, rhs, &v.fields)?;
    for (src, dst) in vals.iter().zip(&v.locals) {
        ctx.emit(we::Instruction::LocalGet(*src));
        ctx.emit(we::Instruction::LocalSet(*dst));
    }
    Ok(())
}
