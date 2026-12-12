//! Compiling one function: body, locals, outputs, heap release.

use super::*;

pub(crate) fn function_path(f: &SimCodeFunction::Function::Function) -> String {
    use SimCodeFunction::Function::Function as F;
    let path = match f {
        F::FUNCTION { name, .. }
        | F::PARALLEL_FUNCTION { name, .. }
        | F::KERNEL_FUNCTION { name, .. }
        | F::EXTERNAL_FUNCTION { name, .. }
        | F::RECORD_CONSTRUCTOR { name, .. } => name,
    };
    AbsynUtil::pathString(path.clone(), arcstr::literal!("."), true, false)
        .map(|s| s.to_string())
        .unwrap_or_default()
}

/// The scalar Real, Integer and Boolean inputs, as `SimCodeFunctionUtil.functionBodyContext`.
pub(super) fn assert_inputs(
    args: &metamodelica::List<metamodelica::Ref<SimCodeFunction::Variable::Variable>>,
) -> Vec<DAE::Exp> {
    (&**args)
        .into_iter()
        .filter_map(|v| match &**v {
            SimCodeFunction::Variable::Variable::VARIABLE { name, ty, .. }
                if matches!(
                    &**ty,
                    DAE::Type::T_REAL { .. } | DAE::Type::T_INTEGER { .. } | DAE::Type::T_BOOL { .. }
                ) =>
            {
                Some(DAE::Exp::CREF {
                    componentRef: name.clone(),
                    ty: ty.clone(),
                })
            }
            _ => None,
        })
        .collect()
}

/// Whether the first top-level statement that mentions `name` assigns it as a
/// whole without reading it, so nothing can see it before that.
fn assigned_whole_first(stmts: &List<metamodelica::Ref<DAE::Statement>>, name: &str) -> bool {
    for s in &**stmts {
        let (lhs, rhs) = match &**s {
            DAE::Statement::STMT_ASSIGN { exp1, exp, .. } | DAE::Statement::STMT_ASSIGN_ARR { lhs: exp1, exp, .. } => {
                (exp1, exp)
            }
            _ => return false,
        };
        if exp_mentions(rhs, name) {
            return false;
        }
        if let DAE::Exp::CREF { componentRef, .. } = &**lhs
            && let DAE::ComponentRef::CREF_IDENT {
                ident, subscriptLst, ..
            } = &**componentRef
            && ident.as_str() == name
        {
            return subscriptLst.is_empty();
        }
        if exp_mentions(lhs, name) {
            return false;
        }
    }
    false
}

fn exp_mentions(e: &metamodelica::Ref<DAE::Exp>, name: &str) -> bool {
    let name = name.to_string();
    let visit = move |e: metamodelica::Ref<DAE::Exp>, found: i32| -> Result<(metamodelica::Ref<DAE::Exp>, i32)> {
        let hit = match &*e {
            DAE::Exp::CREF { componentRef, .. } => match &**componentRef {
                DAE::ComponentRef::CREF_IDENT { ident, .. } | DAE::ComponentRef::CREF_QUAL { ident, .. } => {
                    ident.as_str() == name
                }
                _ => false,
            },
            _ => false,
        };
        Ok((e, found | hit as i32))
    };
    Expression::traverseExpBottomUp(e.clone(), &visit, 0).map_or(true, |(_, found)| found != 0)
}

/// The wasm local a `VARIABLE` was interned into, if any.
fn var_slot(ctx: &FnCtx, v: &SimCodeFunction::Variable::Variable) -> Option<u32> {
    let (name, _) = var_name_ty(v).ok()?;
    ctx.locals.get(&name).map(|(slot, _)| *slot)
}

/// Initialize one local/output at function entry, in C's `varInit` order:
/// array allocation (unknown `:` dims start at size 0), record default
/// construction (C's `<Rec>_construct`), then the default binding. A
/// `bind_from_outside` variable gets only its allocation; an already-initialized
/// slot is skipped.
pub(super) fn init_var(
    ctx: &mut FnCtx,
    v: &SimCodeFunction::Variable::Variable,
    done: &mut Vec<u32>,
    body: &List<metamodelica::Ref<DAE::Statement>>,
) -> Result<()> {
    let SimCodeFunction::Variable::Variable::VARIABLE {
        name,
        ty,
        value,
        kind: _,
        bind_from_outside,
        ..
    } = v
    else {
        return Ok(());
    };
    let (vname, sty) = var_name_ty(v)?;
    if let Some(fv) = flat_var(ctx, &vname).cloned() {
        if fv.locals[0] < ctx.n_params || done.contains(&fv.locals[0]) {
            return Ok(());
        }
        done.push(fv.locals[0]);
        let lhs = DAE::Exp::CREF {
            componentRef: name.clone(),
            ty: ty.clone(),
        };
        return match value {
            _ if *bind_from_outside => Ok(()),
            Some(val) => compile_assign(ctx, &lhs, val),
            None if assigned_whole_first(body, &vname) => Ok(()),
            None => {
                let (_, vals) = record_default_values(ctx, ty)?;
                for (v, l) in vals.iter().zip(&fv.locals) {
                    ctx.emit(we::Instruction::LocalGet(*v));
                    ctx.emit(we::Instruction::LocalSet(*l));
                }
                Ok(())
            }
        };
    }
    let Some(slot) = var_slot(ctx, v) else { return Ok(()) };
    if done.contains(&slot) {
        return Ok(());
    }
    done.push(slot);
    let _g = PartGuard::new(format!("the declaration of `{vname}`"));
    if *bind_from_outside {
        return Ok(());
    }
    // `c_records` and `c_arrays` declare the ones the C data types hold.
    if matches!(&sty, SigTy::Record { .. })
        || matches!(&sty, SigTy::Array { elem, .. } if matches!(&**elem, SigTy::Record { .. }))
    {
        return crate::CodegenWasmJitFunctions::unsupported("a record variable of this kind");
    }
    if let Some(val) = value {
        let lhs = DAE::Exp::CREF {
            componentRef: name.clone(),
            ty: ty.clone(),
        };
        compile_assign(ctx, &lhs, val)?;
    }
    Ok(())
}

/// The dimension list of an array `VARIABLE`, consistent with [`variable_sigty`]:
/// a `T_ARRAY` `ty` carries the dimensions (flattened across nesting); otherwise
/// they live in `instDims`.
pub(super) fn var_array_dims(
    v: &SimCodeFunction::Variable::Variable,
) -> Result<Vec<metamodelica::Ref<DAE::Dimension>>> {
    let SimCodeFunction::Variable::Variable::VARIABLE { ty, instDims, .. } = v else {
        return Err("CodegenWasmJit: function-pointer variables not supported");
    };
    let from_ty = type_array_dims(ty);
    Ok(if from_ty.is_empty() {
        (&**instDims).into_iter().cloned().collect()
    } else {
        from_ty
    })
}

/// The dimensions carried by a `T_ARRAY` type, flattening nested `T_ARRAY`s
/// (outer dims first). Empty for a non-array type.
pub(super) fn type_array_dims(ty: &DAE::Type) -> Vec<metamodelica::Ref<DAE::Dimension>> {
    match ty {
        DAE::Type::T_ARRAY { ty, dims } => {
            let mut out: Vec<metamodelica::Ref<DAE::Dimension>> = (&**dims).into_iter().cloned().collect();
            out.extend(type_array_dims(ty));
            out
        }
        _ => Vec::new(),
    }
}

/// Emit the `i32` size of one array dimension. An unknown (`:`) dimension is 0
/// (an empty array, resized on first whole-array assignment).
pub(super) fn emit_dim_value(ctx: &mut FnCtx, dim: &DAE::Dimension) -> Result<()> {
    match dim {
        DAE::Dimension::DIM_INTEGER { integer } => ctx.emit(we::Instruction::I32Const(*integer)),
        DAE::Dimension::DIM_BOOLEAN => ctx.emit(we::Instruction::I32Const(2)),
        DAE::Dimension::DIM_ENUM { size, .. } => ctx.emit(we::Instruction::I32Const(*size)),
        DAE::Dimension::DIM_UNKNOWN => ctx.emit(we::Instruction::I32Const(0)),
        DAE::Dimension::DIM_EXP { exp } => {
            let w = compile_exp(ctx, exp)?;
            coerce(ctx, w, WTy::I32);
        }
    }
    Ok(())
}

/// Name and Modelica type of a `VARIABLE` (combining `ty` and `instDims`; see
/// [`variable_sigty`]). The name must be a plain `CREF_IDENT`.
pub(crate) fn var_name_ty(v: &SimCodeFunction::Variable::Variable) -> Result<(String, SigTy)> {
    match v {
        SimCodeFunction::Variable::Variable::VARIABLE { name, ty, instDims, .. } => {
            Ok((cref_ident(name)?, variable_sigty(ty, instDims)?))
        }
        SimCodeFunction::Variable::Variable::FUNCTION_PTR { name, tys, args, .. } => {
            Ok((name.to_string(), closures::function_ptr_sigty(tys, args)?))
        }
    }
}

pub(super) fn cref_ident(cr: &DAE::ComponentRef) -> Result<String> {
    match cr {
        DAE::ComponentRef::CREF_IDENT {
            ident, subscriptLst, ..
        } => {
            if !subscriptLst.is_empty() {
                return Err("CodegenWasmJit: subscripted component reference (arrays not supported)");
            }
            Ok(ident.to_string())
        }
        DAE::ComponentRef::CREF_QUAL { .. } => {
            return Err("CodegenWasmJit: qualified component reference (records not supported)");
        }
        _other => return Err("CodegenWasmJit: unsupported component reference"),
    }
}
