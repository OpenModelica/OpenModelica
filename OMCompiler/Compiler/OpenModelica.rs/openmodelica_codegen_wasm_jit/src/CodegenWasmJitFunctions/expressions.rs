//! Expression compilation: `compile_exp`, type inference, unary/binary
//! operators, division guards.

use super::*;

pub(super) fn compile_exp(ctx: &mut FnCtx, exp: &DAE::Exp) -> Result<WTy> {
    use DAE::Exp as E;
    match exp {
        E::ICONST { integer } => {
            ctx.emit(we::Instruction::I32Const(*integer));
            Ok(WTy::I32)
        }
        E::BCONST { bool } => {
            ctx.emit(we::Instruction::I32Const(*bool as i32));
            Ok(WTy::I32)
        }
        E::RCONST { real } => {
            ctx.emit(we::Instruction::F64Const(real.into_inner().into()));
            Ok(WTy::F64)
        }
        E::ENUM_LITERAL { index, .. } => {
            ctx.emit(we::Instruction::I32Const(*index));
            Ok(WTy::I32)
        }
        // The frontend interns constant literals (strings, but also numeric
        // ones) into a shared pool; the wrapper carries the underlying constant
        // expression, which is what we lower.
        E::SHARED_LITERAL { exp, .. } => compile_exp(ctx, exp),
        E::CREF { componentRef, ty } => {
            if let DAE::Type::T_FUNCTION_REFERENCE_FUNC { .. } = &**ty {
                return not_scalar(exp);
            }
            // Simulation mode: model variables (states, derivatives, algebraics,
            // parameters, `time`, `$START`/`$PRE`) live in the shared `SimData`
            // block, not in wasm locals. Resolve those first; `None` means an
            // ordinary local that the normal path below handles.
            if let Some(wty) = compile_sim_cref_read(ctx, componentRef)? {
                return Ok(wty);
            }
            if ctx.native_fn.is_some() && c_records::is_member(ctx, componentRef) {
                return c_records::compile_member(ctx, componentRef);
            }
            if ctx.native_fn.is_some()
                && let Some(wty) = c_arrays::compile_record_element_member(ctx, componentRef)?
            {
                return Ok(wty);
            }
            if ctx.native_fn.is_some()
                && let Some(wty) = c_arrays::compile_cref(ctx, componentRef)?
            {
                return Ok(wty);
            }
            if let Some((v, i)) = flat_field_ref(ctx, componentRef) {
                ctx.emit(we::Instruction::LocalGet(v.locals[i]));
                return Ok(v.fields[i].1.wty());
            }
            let DAE::ComponentRef::CREF_IDENT {
                ident, subscriptLst, ..
            } = &**componentRef
            else {
                return not_scalar(exp);
            };
            let name = ident.to_string();
            if flat_cref(ctx, componentRef).is_some() {
                return not_scalar(exp);
            }
            let (idx, sty) = ctx.locals.get(&name).ok_or_else(|| unknown_variable(&name))?.clone();
            if !subscriptLst.is_empty() || sty.is_heap() {
                return not_scalar(exp);
            }
            ctx.emit(we::Instruction::LocalGet(idx));
            Ok(sty.wty())
        }
        E::CAST { ty, exp: inner } => {
            let target = sig_ty(ty)?;
            if let SigTy::Array { .. } = &target {
                return not_scalar(exp);
            }
            let from = compile_exp(ctx, inner)?;
            let to = target.wty();
            coerce(ctx, from, to);
            Ok(to)
        }
        E::UNARY { operator, exp } => compile_unary(ctx, operator, exp),
        E::LUNARY { operator, exp } => {
            // `not` — the only logical unary.
            let DAE::Operator::NOT { .. } = operator else {
                return Err("CodegenWasmJit: unsupported logical unary operator");
            };
            if matches!(logical_operator_sigty(operator), Some(SigTy::Array { .. })) {
                return not_scalar(exp);
            }
            let w = compile_exp(ctx, exp)?;
            coerce(ctx, w, WTy::I32);
            ctx.emit(we::Instruction::I32Eqz);
            Ok(WTy::I32)
        }
        E::BINARY { exp1, operator, exp2 } => compile_binary(ctx, exp1, operator, exp2),
        E::LBINARY { exp1, operator, exp2 } => {
            if matches!(logical_operator_sigty(operator), Some(SigTy::Array { .. })) {
                return not_scalar(exp);
            }
            compile_bool_operand(ctx, exp1)?;
            compile_bool_operand(ctx, exp2)?;
            match operator {
                DAE::Operator::AND { .. } => ctx.emit(we::Instruction::I32And),
                DAE::Operator::OR { .. } => ctx.emit(we::Instruction::I32Or),
                _other => return Err("CodegenWasmJit: unsupported logical binary operator"),
            }
            Ok(WTy::I32)
        }
        E::RELATION {
            exp1,
            operator,
            exp2,
            index,
            optionExpisASUB,
        } => compile_relation(ctx, exp1, operator, exp2, *index, optionExpisASUB),
        E::IFEXP {
            expCond,
            expThen,
            expElse,
        } => {
            let c = compile_exp(ctx, expCond)?;
            coerce(ctx, c, WTy::I32);
            // Determine the result type from the then-branch; both branches are
            // coerced to it.
            let result_wty = exp_wty_hint(ctx, expThen)?;
            ctx.emit(we::Instruction::If(we::BlockType::Result(result_wty.val())));
            let t = compile_exp(ctx, expThen)?;
            coerce(ctx, t, result_wty);
            ctx.emit(we::Instruction::Else);
            let e = compile_exp(ctx, expElse)?;
            coerce(ctx, e, result_wty);
            ctx.emit(we::Instruction::End);
            Ok(result_wty)
        }
        E::CALL { path, expLst, attr } => {
            let results = compile_call(ctx, path, expLst, attr)?;
            if results.is_empty() {
                return Err("CodegenWasmJit: call to used in expression position returns no value");
            }
            // As a value a call is its first output (`daeExpCall`).
            keep_call_result(ctx, &results, 0)
        }
        // Array subscription `a[i]` (single index into a 1-D array).
        E::ASUB { exp, sub } if ctx.native_fn.is_some() || (!matches!(&**exp, DAE::Exp::CREF { .. })) => {
            c_arrays::compile_asub(ctx, exp, sub)
        }
        // `size(a)` / `size(a, d)`.
        E::SIZE { exp, sz } if ctx.native_fn.is_some() => {
            c_arrays::compile_size(ctx, exp, sz.as_deref())?;
            Ok(WTy::I32)
        }
        // Record field access on an expression result: `f().field`.
        E::RSUB { exp, fieldName, .. } if exp_sigty(exp).is_ok_and(|t| c_records::struct_record(&t).is_some()) => {
            c_records::compile_rsub(ctx, exp, fieldName)
        }
        E::RSUB { exp, fieldName, .. }
            if let Ok(t) = exp_sigty(exp)
                && let Some(fields) = flat_fields(&t)
                && let Some(i) = fields.iter().position(|(n, _)| n.as_str() == fieldName.as_str()) =>
        {
            let fields = fields.clone();
            let vals = compile_flat(ctx, exp, &fields)?;
            ctx.emit(we::Instruction::LocalGet(vals[i]));
            Ok(fields[i].1.wty())
        }
        E::LET { name, binding, body } => compile_let(ctx, exp, name, binding, body),
        E::REDUCTION {
            reductionInfo,
            expr,
            iterators,
        } => compile_reduction(ctx, reductionInfo, expr, iterators),
        // `f(...)[ix]` — pick one value out of a multi-output call's result
        // tuple.
        E::TSUB { exp, ix, .. } => {
            let DAE::Exp::CALL { path, expLst, attr } = &**exp else {
                return Err("CodegenWasmJit: tuple subscript of a non-call expression");
            };
            if let Some(w) = c_runtime::compile_tsub(ctx, path, expLst, attr, *ix)? {
                return Ok(w);
            }
            let results = compile_call(ctx, path, expLst, attr)?;
            let want = (*ix as usize)
                .checked_sub(1)
                .filter(|&i| i < results.len())
                .ok_or("CodegenWasmJit: tuple subscript index out of range")?;
            keep_call_result(ctx, &results, want)
        }
        // MetaModelica boxing around a call through a function reference; our
        // closures pass values unboxed, so both are the identity.
        E::BOX { exp } | E::UNBOX { exp, .. } => compile_exp(ctx, exp),
        other => return Err(unsupported_exp(other)),
    }
}

fn compile_let(ctx: &mut FnCtx, exp: &DAE::Exp, name: &str, binding: &DAE::Exp, body: &DAE::Exp) -> Result<WTy> {
    let sty = exp_sigty(binding)?;
    let is_array = matches!(sty, SigTy::Array { .. });
    // `daeExpLet` of a function: the array once, in a variable.
    if ctx.native_fn.is_some() && c_arrays::value_array(&sty).is_some() {
        let local = c_arrays::compile_array(ctx, binding)?;
        let prev = ctx.locals.insert(name.to_string(), (local, sty));
        let res = compile_exp(ctx, body);
        restore_local(ctx, name, prev);
        return res;
    }
    if (ctx.sim().is_ok() && is_array) || (sty.is_heap() && !is_array) {
        let expanded = openmodelica_frontend_base::Expression::expandLets(metamodelica::Ref::new(exp.clone()))?;
        return compile_exp(ctx, &expanded);
    }
    let w = compile_exp(ctx, binding)?;
    coerce(ctx, w, sty.wty());
    let local = ctx.alloc_temp(sty.vty());
    ctx.emit(we::Instruction::LocalSet(local));
    let prev = ctx.locals.insert(name.to_string(), (local, sty));
    let res = compile_exp(ctx, body);
    match prev {
        Some(v) => ctx.locals.insert(name.to_string(), v),
        None => ctx.locals.remove(name),
    };
    res
}

/// An array, record, String or function value where a scalar is lowered: the
/// lowering reaches those through `c_arrays`, `c_records` and `c_runtime`.
fn not_scalar<T>(exp: &DAE::Exp) -> Result<T> {
    let what = super::errors::dumped_exp(exp).unwrap_or_else(|_| exp_variant_name(exp).to_string());
    crate::CodegenWasmJitFunctions::unsupported(&format!("{what} as a scalar"))
}

/// Note the expression we could not lower for the error message; the `Result`
/// error is a `&'static str`.
fn unsupported_exp(exp: &DAE::Exp) -> &'static str {
    crate::CodegenWasmJitFunctions::note_decline(|| {
        let shown = openmodelica_frontend_dump::ExpressionBasics::printExpStr(metamodelica::Ref::new(exp.clone()))
            .map(|s| s.to_string())
            .unwrap_or_default();
        format!("`{shown}` ({}){}", exp_variant_name(exp), fn_context())
    });
    "CodegenWasmJit: expression not yet supported"
}

/// The `DAE.Exp` constructor name, for diagnostics.
pub(super) fn exp_variant_name(exp: &DAE::Exp) -> &'static str {
    use DAE::Exp as E;
    match exp {
        E::ICONST { .. } => "ICONST",
        E::RCONST { .. } => "RCONST",
        E::SCONST { .. } => "SCONST",
        E::BCONST { .. } => "BCONST",
        E::CLKCONST { .. } => "CLKCONST",
        E::ENUM_LITERAL { .. } => "ENUM_LITERAL",
        E::CREF { .. } => "CREF",
        E::BINARY { .. } => "BINARY",
        E::UNARY { .. } => "UNARY",
        E::LBINARY { .. } => "LBINARY",
        E::LUNARY { .. } => "LUNARY",
        E::RELATION { .. } => "RELATION",
        E::IFEXP { .. } => "IFEXP",
        E::CALL { .. } => "CALL",
        E::RECORD { .. } => "RECORD",
        E::PARTEVALFUNCTION { .. } => "PARTEVALFUNCTION",
        E::ARRAY { .. } => "ARRAY",
        E::MATRIX { .. } => "MATRIX",
        E::RANGE { .. } => "RANGE",
        E::TUPLE { .. } => "TUPLE",
        E::CAST { .. } => "CAST",
        E::ASUB { .. } => "ASUB",
        E::TSUB { .. } => "TSUB",
        E::RSUB { .. } => "RSUB",
        E::LET { .. } => "LET",
        E::SIZE { .. } => "SIZE",
        E::EMPTY { .. } => "EMPTY",
        E::REDUCTION { .. } => "REDUCTION",
        E::METARECORDCALL { .. } => "METARECORDCALL",
        E::BOX { .. } => "BOX",
        E::UNBOX { .. } => "UNBOX",
        E::SHARED_LITERAL { .. } => "SHARED_LITERAL",
    }
}

/// A cheap static guess of an expression's wasm type, used to pick the result
/// type of an `if`-expression block before compiling the branches.
fn exp_wty_hint(ctx: &FnCtx, exp: &DAE::Exp) -> Result<WTy> {
    use DAE::Exp as E;
    Ok(match exp {
        E::RCONST { .. } => WTy::F64,
        E::ICONST { .. }
        | E::BCONST { .. }
        | E::ENUM_LITERAL { .. }
        | E::SCONST { .. }
        | E::RELATION { .. }
        | E::LBINARY { .. }
        | E::LUNARY { .. } => WTy::I32,
        E::CAST { ty, .. } => sig_ty(ty)?.wty(),
        // The CREF carries its (possibly field) type directly — handles a plain
        // local and a `r.field` reference alike.
        E::CREF { ty, .. } => sig_ty(ty)?.wty(),
        // Through `exp_sigty` for its operand fallback: taking the operator's
        // own type made the hint fail on `T_UNKNOWN` operators that
        // `compile_binary` compiles fine.
        E::BINARY { .. } | E::UNARY { .. } => exp_sigty(exp)?.wty(),
        E::IFEXP { expThen, .. } => exp_wty_hint(ctx, expThen)?,
        E::CALL { attr, .. } => match identity_builtin_arg(exp) {
            Some(inner) if sig_ty_quiet(&call_value_ty(&attr.ty)).is_err() => exp_wty_hint(ctx, &inner)?,
            _ => sig_ty(&call_value_ty(&attr.ty))?.wty(),
        },
        E::SHARED_LITERAL { exp, .. } => exp_wty_hint(ctx, exp)?,
        E::LET { body, .. } => exp_wty_hint(ctx, body)?,
        // Array/record pointers and `size(a, d)` are `i32`; an array element's /
        // record field's wasm type comes from its element / field type.
        E::ARRAY { .. } | E::MATRIX { .. } | E::RANGE { .. } | E::SIZE { .. } | E::RECORD { .. } => WTy::I32,
        E::REDUCTION { reductionInfo, .. } => sig_ty(&reductionInfo.exprType)?.wty(),
        E::RSUB { ty, .. } => sig_ty(ty)?.wty(),
        E::TSUB { ty, .. } => sig_ty(ty)?.wty(),
        E::ASUB { .. } => exp_sigty(exp).map(|s| s.wty()).unwrap_or(WTy::I32),
        E::BOX { exp } => exp_wty_hint(ctx, exp)?,
        E::UNBOX { ty, .. } => sig_ty(ty)?.wty(),
        _ => WTy::F64,
    })
}

/// The integer value of a `Real` literal exponent, or `None` if it is not an
/// integral `RCONST` — mirrors the frontend's `Expression.realExpIntLit`, which
/// the C target uses to pick the `real_int_pow` (repeated-multiply) path for
/// scalar integer powers. Matching it exactly keeps the choice (and the output)
/// in lockstep with the C target.
fn real_exp_int_lit(e: &DAE::Exp) -> Option<i32> {
    if let DAE::Exp::RCONST { real } = e {
        let r = real.into_inner();
        let i = r.floor() as i32;
        if r == i as f64 { Some(i) } else { None }
    } else {
        None
    }
}

/// Whether a `Real` literal exponent is exactly `0.5` — mirrors the frontend's
/// `Expression.isHalf`, which the C target uses to lower `x ^ 0.5` to `sqrt`.
fn exp_is_half(e: &DAE::Exp) -> bool {
    matches!(e, DAE::Exp::RCONST { real } if real.into_inner() == 0.5)
}

/// The `SigTy` an arithmetic operator works on / produces. Unlike a bare
/// `WTy` this distinguishes Integer/Boolean and, crucially, String (so `+` on
/// Strings is not an `i32.add`).
fn operator_sigty(op: &DAE::Operator) -> Result<SigTy> {
    use DAE::Operator as O;
    let ty = match op {
        O::ADD { ty } | O::SUB { ty } | O::MUL { ty } | O::DIV { ty } | O::POW { ty, .. } | O::UMINUS { ty } => ty,
        // Scalar/matrix products carry the element (scalar-product) or result
        // (matrix-product) type; `sig_ty` yields the produced value's `SigTy`.
        O::MUL_SCALAR_PRODUCT { ty } | O::MUL_MATRIX_PRODUCT { ty } => ty,
        // Element-wise and array/scalar operators all carry the (array) result
        // type. `sig_ty` turns it into the `SigTy::Array { .. }` value type.
        O::UMINUS_ARR { ty }
        | O::ADD_ARR { ty }
        | O::SUB_ARR { ty }
        | O::MUL_ARR { ty }
        | O::DIV_ARR { ty }
        | O::MUL_ARRAY_SCALAR { ty }
        | O::ADD_ARRAY_SCALAR { ty }
        | O::SUB_SCALAR_ARRAY { ty }
        | O::DIV_ARRAY_SCALAR { ty }
        | O::DIV_SCALAR_ARRAY { ty }
        | O::POW_ARRAY_SCALAR { ty, .. }
        | O::POW_SCALAR_ARRAY { ty, .. }
        | O::POW_ARR { ty }
        | O::POW_ARR2 { ty, .. } => ty,
        _ => return Err("CodegenWasmJit: cannot determine type of operator"),
    };
    sig_ty_quiet(ty)
}

/// The result type of `and`/`or`/`not`: `Bool`, or a Boolean array when the
/// operands are arrays. Only the operator records this — a nested logical
/// operand's own type annotation is just the element type.
fn logical_operator_sigty(op: &DAE::Operator) -> Option<SigTy> {
    use DAE::Operator as O;
    let (O::AND { ty } | O::OR { ty } | O::NOT { ty }) = op else {
        return None;
    };
    sig_ty_quiet(ty).ok()
}

/// The type an operator the frontend left untyped works on: whichever of String,
/// Real or Integer an operand carries, in Modelica's promotion order.
pub(super) fn operand_sigty(e1: &DAE::Exp, e2: &DAE::Exp) -> Result<SigTy> {
    let ops = [exp_sigty(e1).ok(), exp_sigty(e2).ok()];
    for want in [SigTy::Str, SigTy::Real, SigTy::Int] {
        if ops.iter().flatten().any(|s| *s == want) {
            return Ok(want);
        }
    }
    Err("CodegenWasmJit: cannot determine type of operator")
}

/// The value expression an identity builtin wraps. C's `daeExpCall` returns the
/// argument's own expression for these, so the call's type *is* the argument's --
/// which matters where the frontend left the call itself untyped.
fn identity_builtin_arg(exp: &DAE::Exp) -> Option<metamodelica::Ref<DAE::Exp>> {
    let DAE::Exp::CALL { path, expLst, .. } = exp else {
        return None;
    };
    let name = AbsynUtil::pathLastIdent(&path);
    let args: Vec<&metamodelica::Ref<DAE::Exp>> = (&**expLst).into_iter().collect();
    match (name.as_str(), args.len()) {
        ("smooth", 2) => Some(args[1].clone()),
        ("noEvent", 1) | ("$getPart", 1) => Some(args[0].clone()),
        _ => None,
    }
}

/// The type of a call *as a value*: its first output (`daeExpCall`).
fn call_value_ty(ty: &metamodelica::Ref<DAE::Type>) -> metamodelica::Ref<DAE::Type> {
    match &**ty {
        DAE::Type::T_TUPLE { types, .. } => (&**types).into_iter().next().cloned().unwrap_or_else(|| ty.clone()),
        _ => ty.clone(),
    }
}

/// The `SigTy` of an expression, from the DAE type annotations it carries (the
/// component reference's `ty`, a call's result `attr.ty`, a literal's kind, …).
/// Used where the *Modelica* type matters beyond the wasm representation — e.g.
/// dispatching `String(x)` on the argument type, or telling an Integer `i32`
/// from a String pointer `i32`.
pub(super) fn exp_sigty(exp: &DAE::Exp) -> Result<SigTy> {
    use DAE::Exp as E;
    Ok(match exp {
        E::ICONST { .. } | E::ENUM_LITERAL { .. } => SigTy::Int,
        E::BCONST { .. } => SigTy::Bool,
        E::RCONST { .. } => SigTy::Real,
        E::SCONST { .. } => SigTy::Str,
        E::CREF { ty, .. } => sig_ty_quiet(ty)?,
        E::CALL { attr, .. } => match sig_ty_quiet(&call_value_ty(&attr.ty)) {
            Ok(s) => s,
            Err(e) => match identity_builtin_arg(exp) {
                Some(inner) => exp_sigty(&inner)?,
                None => return Err(e),
            },
        },
        E::CAST { ty, .. } => sig_ty_quiet(ty)?,
        // The new frontend leaves some operators `T_UNKNOWN`; read the operands
        // instead, as `compile_binary` does.
        E::BINARY { exp1, operator, exp2 } => match operator_sigty(operator) {
            Ok(s) => s,
            Err(_) => operand_sigty(exp1, exp2)?,
        },
        E::UNARY { operator, exp } => match operator_sigty(operator) {
            Ok(s) => s,
            Err(_) => exp_sigty(exp)?,
        },
        E::LBINARY { operator, .. } | E::LUNARY { operator, .. } => {
            logical_operator_sigty(operator).unwrap_or(SigTy::Bool)
        }
        E::RELATION { .. } => SigTy::Bool,
        E::IFEXP { expThen, .. } => exp_sigty(expThen)?,
        E::SHARED_LITERAL { exp, .. } => exp_sigty(exp)?,
        E::LET { body, .. } => exp_sigty(body)?,
        // Array-valued expressions carry their (array) type directly.
        E::ARRAY { ty, .. } | E::MATRIX { ty, .. } | E::RANGE { ty, .. } => sig_ty_quiet(ty)?,
        // A reduction's result type is its element/fold type.
        E::REDUCTION { reductionInfo, .. } => sig_ty_quiet(&reductionInfo.exprType)?,
        // `a[subs]`: subscripting reduces the rank by the number of subscripts
        // (a full index yields the scalar element).
        E::ASUB { exp, sub } => {
            let SigTy::Array { elem, rank } = exp_sigty(exp)? else {
                return Err("CodegenWasmJit: subscripting a non-array expression");
            };
            // Only an index takes a dimension away; `:` and a slice keep it.
            let n = (&**sub)
                .into_iter()
                .filter(|s| matches!(&***s, DAE::Subscript::INDEX { .. }))
                .count() as u32;
            match rank.checked_sub(n) {
                Some(0) | None => (*elem).clone(),
                Some(left) => SigTy::Array { elem, rank: left },
            }
        }
        // `size(a, d)` is a scalar Integer; `size(a)` is the dimension vector.
        E::SIZE { sz: Some(_), .. } => SigTy::Int,
        E::SIZE { sz: None, .. } => SigTy::Array {
            elem: Arc::new(SigTy::Int),
            rank: 1,
        },
        // A record constructor / field access carry their type directly.
        E::RECORD { ty, .. } | E::RSUB { ty, .. } => sig_ty_quiet(ty)?,
        E::METARECORDCALL { path, .. } => metarecord_sigty(path)?,
        E::TSUB { ty, .. } => sig_ty_quiet(ty)?,
        // A function reference: what the value it produces may be called with.
        E::PARTEVALFUNCTION { ty, .. } => closures::reference_sigty(ty)?,
        E::BOX { exp } => exp_sigty(exp)?,
        E::UNBOX { ty, .. } => sig_ty_quiet(ty)?,
        _other => return Err("CodegenWasmJit: cannot determine type of expression"),
    })
}

fn compile_unary(ctx: &mut FnCtx, op: &DAE::Operator, exp: &DAE::Exp) -> Result<WTy> {
    if let DAE::Operator::UMINUS_ARR { .. } = op {
        return not_scalar(exp);
    }
    let DAE::Operator::UMINUS { ty } = op else {
        return Err("CodegenWasmJit: unsupported unary operator");
    };
    // C's `daeExpUnary` lets the operand's type decide; fall back the same way
    // `compile_binary` does when the frontend left the operator `T_UNKNOWN`.
    let wty = match sig_ty_quiet(ty) {
        Ok(s) => s.wty(),
        Err(_) => exp_sigty(exp)?.wty(),
    };
    let w = compile_exp(ctx, exp)?;
    coerce(ctx, w, wty);
    match wty {
        WTy::F64 => ctx.emit(we::Instruction::F64Neg),
        WTy::I32 => {
            // 0 - x: reorder via a temp so the constant 0 is below x.
            let t = ctx.alloc_temp(WTy::I32);
            ctx.emit(we::Instruction::LocalSet(t));
            ctx.emit(we::Instruction::I32Const(0));
            ctx.emit(we::Instruction::LocalGet(t));
            ctx.emit(we::Instruction::I32Sub);
        }
    }
    Ok(wty)
}

pub(super) fn compile_binary(ctx: &mut FnCtx, e1: &DAE::Exp, op: &DAE::Operator, e2: &DAE::Exp) -> Result<WTy> {
    use DAE::Operator as O;
    // Element-wise array arithmetic (same-shape arrays) and scalar broadcast.
    // Handled before the scalar paths because `operator_sigty` does not classify
    // the array operators.
    match op {
        // The dot product is a scalar; the other array operators make arrays,
        // which `c_arrays` lowers where it reaches them.
        O::MUL_SCALAR_PRODUCT { ty } => {
            return c_arrays::compile_scalar_product(ctx, e1, e2, ty);
        }
        O::ADD_ARR { .. }
        | O::SUB_ARR { .. }
        | O::MUL_ARR { .. }
        | O::DIV_ARR { .. }
        | O::ADD_ARRAY_SCALAR { .. }
        | O::MUL_ARRAY_SCALAR { .. }
        | O::SUB_SCALAR_ARRAY { .. }
        | O::DIV_ARRAY_SCALAR { .. }
        | O::DIV_SCALAR_ARRAY { .. }
        | O::MUL_MATRIX_PRODUCT { .. }
        | O::POW_ARR2 { .. }
        | O::POW_ARRAY_SCALAR { .. }
        | O::POW_SCALAR_ARRAY { .. } => {
            return crate::CodegenWasmJitFunctions::unsupported("an array operator here");
        }
        _ => {}
    }
    // C's `daeExpBinary` reads the operator's own type only to tell a String `+`
    // from arithmetic, and otherwise works off the operands' C types; the new
    // frontend leaves some operators `T_UNKNOWN`, so fall back the same way.
    let sig = match operator_sigty(op) {
        Ok(s) => s,
        Err(_) => operand_sigty(e1, e2).map_err(|e| {
            let show = |x: &DAE::Exp| {
                openmodelica_frontend_dump::ExpressionBasics::printExpStr(metamodelica::Ref::new(x.clone()))
                    .map(|s| s.to_string())
                    .unwrap_or_default()
            };
            crate::CodegenWasmJit::record_error(format!(
                "CodegenWasmJit: untyped binary operator between `{}` and `{}`",
                show(e1),
                show(e2)
            ));
            e
        })?,
    };
    // `c_runtime::emit_string` lowers String `+`.
    if sig == SigTy::Str {
        return crate::CodegenWasmJitFunctions::unsupported("a String operator as a scalar");
    }
    let wty = sig.wty();
    // POW has no wasm instruction. Mirror the C target's scalar-power dispatch
    // exactly: a literal `0.5` exponent is `sqrt` (with a negative-base check),
    // `^2`, `^3` and `^4` are multiplications, any other integer-literal exponent
    // is C's `real_int_pow`, and everything else is the generic `real_pow`
    // (negative-base / odd-root / nan-inf handling).
    // Keeping the same choice as C keeps the output byte-identical.
    if matches!(op, O::POW { .. }) {
        if exp_is_half(e2) {
            // sqrt(base); a negative base is an invalid root.
            let a = compile_exp(ctx, e1)?;
            coerce(ctx, a, WTy::F64);
            let bt = ctx.alloc_temp(WTy::F64);
            ctx.emit(we::Instruction::LocalTee(bt));
            ctx.emit(we::Instruction::F64Const(0.0f64.into()));
            ctx.emit(we::Instruction::F64Lt);
            emit_unlikely_if(ctx, we::BlockType::Empty);
            ctx.emit(we::Instruction::LocalGet(bt));
            ctx.emit(we::Instruction::F64Const(0.5f64.into()));
            c_runtime::emit_invalid_root(ctx);
            ctx.emit(we::Instruction::End);
            ctx.emit(we::Instruction::LocalGet(bt));
            ctx.emit(we::Instruction::F64Sqrt);
            return Ok(WTy::F64);
        }
        if let Some(n @ 2..=4) = real_exp_int_lit(e2) {
            let a = compile_exp(ctx, e1)?;
            coerce(ctx, a, WTy::F64);
            let t = ctx.alloc_temp(WTy::F64);
            ctx.emit(we::Instruction::LocalTee(t));
            ctx.emit(we::Instruction::LocalGet(t));
            ctx.emit(we::Instruction::F64Mul);
            match n {
                3 => {
                    ctx.emit(we::Instruction::LocalGet(t));
                    ctx.emit(we::Instruction::F64Mul);
                }
                4 => {
                    ctx.emit(we::Instruction::LocalTee(t));
                    ctx.emit(we::Instruction::LocalGet(t));
                    ctx.emit(we::Instruction::F64Mul);
                }
                _ => {}
            }
            if wty == WTy::I32 {
                ctx.emit(we::Instruction::I32TruncF64S);
                return Ok(WTy::I32);
            }
            return Ok(WTy::F64);
        }
        if let Some(n) = real_exp_int_lit(e2) {
            let a = compile_exp(ctx, e1)?;
            coerce(ctx, a, WTy::F64);
            c_runtime::emit_real_int_pow(ctx, n);
        } else {
            c_runtime::emit_real_pow(ctx, e1, e2)?;
        }
        // Integer power keeps Integer type in Modelica: truncate back.
        if wty == WTy::I32 {
            ctx.emit(we::Instruction::I32TruncF64S);
            return Ok(WTy::I32);
        }
        return Ok(WTy::F64);
    }
    let a = compile_exp(ctx, e1)?;
    coerce(ctx, a, wty);
    let b = compile_exp(ctx, e2)?;
    coerce(ctx, b, wty);
    // C's `daeExpBinary` guards every division: `FUNCTION_CONTEXT` throws outright,
    // an equation's is `DIVISION_SIM` unless the divisor is checked.
    if matches!(op, O::DIV { .. }) {
        if ctx.native_fn.is_some() {
            let exp = DAE::Exp::BINARY {
                exp1: metamodelica::Ref::new(e1.clone()),
                operator: op.clone(),
                exp2: metamodelica::Ref::new(e2.clone()),
            };
            return c_runtime::emit_function_division(ctx, &exp, wty);
        } else if wty == WTy::F64 && ctx.sim()?.c_context != c_data::CContext::Simulation {
            // A Jacobian does not guard a checked divisor; the other contexts
            // guard every division.
            if ctx.sim()?.c_context != c_data::CContext::Jacobian || !is_checked_divisor(ctx, e2)? {
                return c_runtime::emit_division(ctx, e2);
            }
        } else if wty == WTy::F64 && !is_checked_divisor(ctx, e2)? {
            return match ctx.sim()?.jacobian {
                true => crate::CodegenWasmJitFunctions::unsupported("an unchecked division in a Jacobian"),
                false => c_runtime::emit_div_sim(ctx, e2),
            };
        }
    }
    match (op, wty) {
        (O::ADD { .. }, WTy::F64) => ctx.emit(we::Instruction::F64Add),
        (O::ADD { .. }, WTy::I32) => ctx.emit(we::Instruction::I32Add),
        (O::SUB { .. }, WTy::F64) => ctx.emit(we::Instruction::F64Sub),
        (O::SUB { .. }, WTy::I32) => ctx.emit(we::Instruction::I32Sub),
        (O::MUL { .. }, WTy::F64) => ctx.emit(we::Instruction::F64Mul),
        (O::MUL { .. }, WTy::I32) => ctx.emit(we::Instruction::I32Mul),
        (O::DIV { .. }, WTy::F64) => ctx.emit(we::Instruction::F64Div),
        (O::DIV { .. }, WTy::I32) => ctx.emit(we::Instruction::I32DivS),
        (_other, _) => return Err("CodegenWasmJit: unsupported binary operator"),
    }
    Ok(wty)
}

/// C's `SimCodeCodegenUtil.isCheckedDivisor`.
fn is_checked_divisor(ctx: &FnCtx, e: &DAE::Exp) -> Result<bool> {
    Ok(match e {
        DAE::Exp::RCONST { real } => *real != 0.0,
        DAE::Exp::ICONST { integer } => *integer != 0,
        _ => {
            let divisors = &ctx.sim()?.checked_divisors;
            !divisors.is_empty() && divisors.contains(&dumped_exp(e)?)
        }
    })
}
