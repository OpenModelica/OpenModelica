//! Relations: indexed (event) relations, hysteresis, nominal scaling.

use super::*;

pub(super) fn compile_relation(
    ctx: &mut FnCtx,
    e1: &metamodelica::Ref<DAE::Exp>,
    op: &DAE::Operator,
    e2: &metamodelica::Ref<DAE::Exp>,
    index: i32,
    asub: &Option<(metamodelica::Ref<DAE::Exp>, i32, i32)>,
) -> Result<WTy> {
    let timed = time_event_relation(e1, op, e2, index, asub);
    let (e1, op, e2) = match &timed {
        Some((a, o, b)) => (a, o, b),
        None => (e1, op, e2),
    };
    // As for the arithmetic operators, an untyped relation takes its operands' type.
    let sig = match relation_operand_sigty(op) {
        Ok(s) => s,
        Err(_) => operand_sigty(e1, e2)?,
    };
    if sig == SigTy::Str {
        return c_runtime::emit_string_relation(ctx, e1, op, e2);
    }
    // An indexed relation is held during continuous integration (`rel_fresh == 0`)
    // and re-evaluated at events/init; the crossing function (`zc_context`) always
    // re-evaluates. A Real inequality gets a hysteresis band (`compile_relation_hyst`)
    // at events and in the crossing function, but stays exact at init (`rel_fresh == 2`)
    // so a start value like `v <= 0` at `v == 0` resolves as written.
    // A clocked partition is C's `contextOther`: plain relations.
    let indexed = matches!(ctx.sim(), Ok(s) if index >= 0 && (index as u32) < s.n_relations
        && s.sub_clock_off.is_none());
    if !indexed {
        return compile_relation_fresh(ctx, e1, op, e2);
    }
    let time_event = time_event_trigger(e1, op, e2, index, asub).is_some();
    // `rel.index + (iterator - i)/j` of a relation in a loop.
    let dyn_index = match asub {
        // A crossing in a loop has one copy per iteration, with the
        // iterator replaced by its value.
        Some((iterator, i, j)) if ctx.sim()?.c_context == c_data::CContext::ZeroCrossings => {
            let DAE::Exp::ICONST { integer } = &**iterator else {
                return Err("CodegenWasmJit: relation in a loop not lowered for the C data layout");
            };
            if time_event {
                return compile_relation_fresh(ctx, e1, op, e2);
            }
            return c_runtime::emit_relation_zc(ctx, e1, op, e2, index + (integer - i) / j, false);
        }
        Some((iterator, i, j)) => {
            let w = compile_exp(ctx, iterator)?;
            coerce(ctx, w, WTy::I32);
            ctx.emit(we::Instruction::I32Const(*i));
            ctx.emit(we::Instruction::I32Sub);
            ctx.emit(we::Instruction::I32Const(*j));
            ctx.emit(we::Instruction::I32DivS);
            ctx.emit(we::Instruction::I32Const(index));
            ctx.emit(we::Instruction::I32Add);
            let local = ctx.alloc_temp(WTy::I32);
            ctx.emit(we::Instruction::LocalSet(local));
            Some(local)
        }
        None => None,
    };
    match ctx.sim()?.c_context {
        c_data::CContext::Simulation | c_data::CContext::Jacobian => {
            c_runtime::emit_relation(ctx, e1, op, e2, index, dyn_index, time_event)
        }
        c_data::CContext::Other => compile_relation_fresh(ctx, e1, op, e2),
        c_data::CContext::ZeroCrossings => c_runtime::emit_relation_zc(ctx, e1, op, e2, index, time_event),
    }
}

/// C's `RELATION_SWITCHED_EXACTLY` in `relationsSettled`.
pub(super) const RELATION_SWITCHED_EXACTLY: i32 = -2;

/// C's `timeEventTrigger`: the `e` of a relation `time >= e` / `time < e` that
/// only switches when time reaches it (or just after it, `true` for `time > e`
/// / `time <= e`), so it needs no hysteresis band.
pub(crate) fn time_event_trigger(
    e1: &metamodelica::Ref<DAE::Exp>,
    op: &DAE::Operator,
    e2: &metamodelica::Ref<DAE::Exp>,
    index: i32,
    asub: &Option<(metamodelica::Ref<DAE::Exp>, i32, i32)>,
) -> Option<(metamodelica::Ref<DAE::Exp>, bool)> {
    let rel = metamodelica::Ref::new(DAE::Exp::RELATION {
        exp1: e1.clone(),
        operator: op.clone(),
        exp2: e2.clone(),
        index,
        optionExpisASUB: asub.clone(),
    });
    openmodelica_codegen_util::SimCodeCodegenUtil::timeEventTrigger(&rel)
        .ok()
        .flatten()
}

/// C's `timeEventRelation`: the operands of a relation scheduled as a time
/// event in the form `time op e` its exact comparison takes.
pub(crate) fn time_event_relation(
    e1: &metamodelica::Ref<DAE::Exp>,
    op: &DAE::Operator,
    e2: &metamodelica::Ref<DAE::Exp>,
    index: i32,
    asub: &Option<(metamodelica::Ref<DAE::Exp>, i32, i32)>,
) -> Option<(metamodelica::Ref<DAE::Exp>, DAE::Operator, metamodelica::Ref<DAE::Exp>)> {
    if index < 0 {
        return None;
    }
    let rel = metamodelica::Ref::new(DAE::Exp::RELATION {
        exp1: e1.clone(),
        operator: op.clone(),
        exp2: e2.clone(),
        index,
        optionExpisASUB: asub.clone(),
    });
    match &*openmodelica_codegen_util::SimCodeCodegenUtil::timeEventRelation(rel).ok()? {
        DAE::Exp::RELATION {
            exp1, operator, exp2, ..
        } => Some((exp1.clone(), operator.clone(), exp2.clone())),
        _ => None,
    }
}

pub(super) fn relation_nominal(e: &metamodelica::Ref<DAE::Exp>) -> metamodelica::Ref<DAE::Exp> {
    nominal_exp(e)
}

pub(super) fn relation_is_real(op: &DAE::Operator) -> Result<bool> {
    Ok(operand_type_of_relation(op)? == WTy::F64)
}

fn nominal_exp(e: &metamodelica::Ref<DAE::Exp>) -> metamodelica::Ref<DAE::Exp> {
    openmodelica_codegen_util::SimCodeCodegenUtil::getExpNominal(e.clone())
        .unwrap_or_else(|_| metamodelica::Ref::new(DAE::Exp::RCONST { real: 1.0.into() }))
}

/// Emit a plain (unheld) relational comparison, leaving an i32 boolean on the
/// stack. The hysteresis wrapper in [`compile_relation`] calls this for the fresh
/// branch; non-indexed relations use it directly.
pub(super) fn compile_relation_fresh(ctx: &mut FnCtx, e1: &DAE::Exp, op: &DAE::Operator, e2: &DAE::Exp) -> Result<WTy> {
    use DAE::Operator as O;
    let operand_wty = operand_type_of_relation(op)?;
    if matches!(relation_operand_sigty(op), Ok(SigTy::Bool)) {
        // C compares Booleans through `!`, so a value outside {0,1} still compares
        // by truth value.
        compile_bool_operand(ctx, e1)?;
        compile_bool_operand(ctx, e2)?;
    } else {
        let a = compile_exp(ctx, e1)?;
        coerce(ctx, a, operand_wty);
        let b = compile_exp(ctx, e2)?;
        coerce(ctx, b, operand_wty);
    }
    let instr = match (op, operand_wty) {
        (O::LESS { .. }, WTy::F64) => we::Instruction::F64Lt,
        (O::LESS { .. }, WTy::I32) => we::Instruction::I32LtS,
        (O::LESSEQ { .. }, WTy::F64) => we::Instruction::F64Le,
        (O::LESSEQ { .. }, WTy::I32) => we::Instruction::I32LeS,
        (O::GREATER { .. }, WTy::F64) => we::Instruction::F64Gt,
        (O::GREATER { .. }, WTy::I32) => we::Instruction::I32GtS,
        (O::GREATEREQ { .. }, WTy::F64) => we::Instruction::F64Ge,
        (O::GREATEREQ { .. }, WTy::I32) => we::Instruction::I32GeS,
        (O::EQUAL { .. }, WTy::F64) => we::Instruction::F64Eq,
        (O::EQUAL { .. }, WTy::I32) => we::Instruction::I32Eq,
        (O::NEQUAL { .. }, WTy::F64) => we::Instruction::F64Ne,
        (O::NEQUAL { .. }, WTy::I32) => we::Instruction::I32Ne,
        (_other, _) => return Err("CodegenWasmJit: unsupported relational operator"),
    };
    ctx.emit(instr);
    Ok(WTy::I32)
}

fn operand_type_of_relation(op: &DAE::Operator) -> Result<WTy> {
    Ok(relation_operand_sigty(op)?.wty())
}

/// Compile a Boolean operand of `and`/`or`/a Boolean relation as a 0/1 i32. C's
/// `!e`/`e && f` take any nonzero as true and an `external "C"` output can be such
/// a value, so the truth value is materialized unless the form already gives it.
pub(super) fn compile_bool_operand(ctx: &mut FnCtx, e: &DAE::Exp) -> Result<()> {
    use DAE::Exp as E;
    let w = compile_exp(ctx, e)?;
    coerce(ctx, w, WTy::I32);
    if !matches!(
        e,
        E::BCONST { .. } | E::RELATION { .. } | E::LBINARY { .. } | E::LUNARY { .. }
    ) {
        ctx.emit(we::Instruction::I32Const(0));
        ctx.emit(we::Instruction::I32Ne);
    }
    Ok(())
}

/// The `SigTy` of a relational operator's operands (distinguishes String, whose
/// comparisons go through the runtime, from numeric ones).
fn relation_operand_sigty(op: &DAE::Operator) -> Result<SigTy> {
    use DAE::Operator as O;
    let ty = match op {
        O::LESS { ty }
        | O::LESSEQ { ty }
        | O::GREATER { ty }
        | O::GREATEREQ { ty }
        | O::EQUAL { ty }
        | O::NEQUAL { ty } => ty,
        _ => return Err("CodegenWasmJit: not a relational operator"),
    };
    sig_ty_quiet(ty)
}

/// Compile a `CALL`, leaving its result value(s) on the stack; returns their
/// types. Resolves to another generated function, an inline math builtin, or a
/// host-imported builtin.
pub(super) fn compile_call(
    ctx: &mut FnCtx,
    path: &Absyn::Path,
    args: &List<metamodelica::Ref<DAE::Exp>>,
    attr: &DAE::CallAttributes,
) -> Result<Vec<SigTy>> {
    // A call through a function-reference variable: `call_indirect` on the
    // closure it holds. C likewise dispatches on the variable, not the path.
    if attr.isFunctionPointerCall {
        let Absyn::Path::IDENT { name } = path else {
            return Err("CodegenWasmJit: function-pointer calls are only supported through a local variable");
        };
        return c_closures::emit_call(ctx, name, args, &attr.ty);
    }
    let mangled = mangle(path)?;
    if let Some(functions) = ctx.c_function(&mangled) {
        return c_runtime::emit_function_call(ctx, &functions[&mangled], args, &attr.ty);
    }
    // `c_records` lowers a record constructor.
    if let Ok(SigTy::Record { .. }) = sig_ty_quiet(&attr.ty) {
        return crate::CodegenWasmJitFunctions::unsupported("a record constructor as a scalar");
    }
    // Otherwise it must be a (builtin) math/string function.
    let name = AbsynUtil::pathLastIdent(&metamodelica::Ref::new(path.clone())).to_string();
    {
        let argv: Vec<&metamodelica::Ref<DAE::Exp>> = (&**args).into_iter().collect();
        if let Some(t) = c_arrays::compile_builtin(ctx, &name, &argv)? {
            return Ok(vec![t]);
        }
    }
    if name == "print" {
        return crate::CodegenWasmJitFunctions::unsupported("print() here");
    }
    // The only two-output builtin: the transported profile lives in the runtime, so
    // the tuple is one call for `out0` plus a read-back of that call's `out1`.
    if name == "spatialDistribution" {
        return compile_spatial_distribution(ctx, args).map(|_| vec![SigTy::Real, SigTy::Real]);
    }
    compile_math_builtin(ctx, &name, args, attr).map(|s| vec![s])
}

/// The wasm local holding `e` when it is a plain reference to a record local of
/// a function body (sim-mode crefs may name model variables instead).
pub(super) fn record_local(ctx: &FnCtx, e: &DAE::Exp) -> Option<u32> {
    if ctx.sim.is_some() {
        return None;
    }
    let DAE::Exp::CREF { componentRef, .. } = e else {
        return None;
    };
    let DAE::ComponentRef::CREF_IDENT {
        ident, subscriptLst, ..
    } = &**componentRef
    else {
        return None;
    };
    if !subscriptLst.is_empty() {
        return None;
    }
    match ctx.locals.get(ident.as_str()) {
        Some((idx, SigTy::Record { .. })) => Some(*idx),
        _ => None,
    }
}
