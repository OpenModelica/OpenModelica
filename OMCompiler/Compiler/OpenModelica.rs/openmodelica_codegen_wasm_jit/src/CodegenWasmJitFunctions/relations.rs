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
    use DAE::Operator as O;
    let timed = time_event_relation(e1, op, e2, index, asub);
    let (e1, op, e2) = match &timed {
        Some((a, o, b)) => (a, o, b),
        None => (e1, op, e2),
    };
    // String comparisons go through the runtime: equality via `rt_streq`,
    // ordering via `rt_strcmp` (which returns -1/0/1) compared against 0. As for
    // the arithmetic operators, an untyped relation takes its operands' type.
    let sig = match relation_operand_sigty(op) {
        Ok(s) => s,
        Err(_) => operand_sigty(e1, e2)?,
    };
    if sig == SigTy::Str && ctx.c_mode() {
        return c_runtime::emit_string_relation(ctx, e1, op, e2);
    }
    if sig == SigTy::Str {
        match op {
            O::EQUAL { .. } => str_binop(ctx, e1, e2, "rt_streq")?,
            O::NEQUAL { .. } => {
                str_binop(ctx, e1, e2, "rt_streq")?;
                ctx.emit(we::Instruction::I32Eqz);
            }
            O::LESS { .. } | O::LESSEQ { .. } | O::GREATER { .. } | O::GREATEREQ { .. } => {
                str_binop(ctx, e1, e2, "rt_strcmp")?;
                ctx.emit(we::Instruction::I32Const(0));
                ctx.emit(match op {
                    O::LESS { .. } => we::Instruction::I32LtS,
                    O::LESSEQ { .. } => we::Instruction::I32LeS,
                    O::GREATER { .. } => we::Instruction::I32GtS,
                    _ => we::Instruction::I32GeS,
                });
            }
            other => return Err("CodegenWasmJit: unsupported String relation"),
        }
        return Ok(WTy::I32);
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
    if ctx.sim()?.c_data.is_some() {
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
        return match ctx.sim()?.c_context {
            c_data::CContext::Simulation | c_data::CContext::Jacobian => {
                c_runtime::emit_relation(ctx, e1, op, e2, index, dyn_index, time_event)
            }
            c_data::CContext::Other => compile_relation_fresh(ctx, e1, op, e2),
            c_data::CContext::ZeroCrossings => c_runtime::emit_relation_zc(ctx, e1, op, e2, index, time_event),
        };
    }
    compile_relation_indexed(ctx, e1, op, e2, index, asub)
}

/// The held/banded/exact indexed-relation evaluation (integration, event, init modes
/// selected on `rel_fresh`). Callers guarantee the relation is indexed
/// (`0 <= index < n_relations`).
fn compile_relation_indexed(
    ctx: &mut FnCtx,
    e1: &metamodelica::Ref<DAE::Exp>,
    op: &DAE::Operator,
    e2: &metamodelica::Ref<DAE::Exp>,
    index: i32,
    asub: &Option<(metamodelica::Ref<DAE::Exp>, i32, i32)>,
) -> Result<WTy> {
    use DAE::Operator as O;
    let time_event = time_event_trigger(e1, op, e2, index, asub).is_some();
    let real_ineq = operand_type_of_relation(op)? == WTy::F64
        && matches!(
            op,
            O::LESS { .. } | O::LESSEQ { .. } | O::GREATER { .. } | O::GREATEREQ { .. }
        )
        && !time_event;
    // Region bases: `relations[]` (live), `relationsPre[]` (held) and the held
    // snapshot the hysteresis band's direction reads. Element `k` is at
    // `base + k*4`.
    let relations_off = ctx.sim()?.relations_off;
    let pre_off = ctx.sim()?.relations_pre_off;
    let dir_off = ctx.sim()?.stored_rel_off;
    let fresh_off = ctx.sim()?.rel_fresh_off;
    // The slot address `data + eff_index*4`. A relation inside a `for`-loop shares
    // one AST node across iterations, so its effective index is
    // `index + (iterator - i)/j` (C's `daeExpRelationSim`); otherwise it is `index`.
    // The crossing function evaluates the scalarized copies outside that loop, so
    // the iterator does not exist there and it keeps the base `index`, as C does.
    let zc_context = ctx.sim()?.zc_context;
    let slot = ctx.alloc_temp(WTy::I32);
    ctx.emit_sim_elem_begin()?;
    ctx.emit(we::Instruction::I32Const(index));
    if let Some((iter, i, j)) = asub.as_ref().filter(|_| !zc_context) {
        let w = compile_exp(ctx, iter)?;
        coerce(ctx, w, WTy::I32);
        ctx.emit(we::Instruction::I32Const(*i));
        ctx.emit(we::Instruction::I32Sub);
        ctx.emit(we::Instruction::I32Const(*j));
        ctx.emit(we::Instruction::I32DivS);
        ctx.emit(we::Instruction::I32Add); // index + (iterator - i)/j
    }
    ctx.emit(we::Instruction::I32Const(4));
    ctx.emit(we::Instruction::I32Mul);
    ctx.emit_sim_elem_end(slot);
    if zc_context {
        // A time event switches it, so the root function never sees it move.
        if time_event {
            let rel = ctx.emit_sim_elem_base(slot, dir_off)?;
            ctx.emit(we::Instruction::I32Load(mem_arg(rel, 2)));
        } else if real_ineq {
            compile_relation_hyst(ctx, e1, op, e2, slot, dir_off, true)?;
        } else {
            compile_relation_fresh(ctx, e1, op, e2)?;
        }
        return Ok(WTy::I32);
    }
    // Equation context: held / init-fresh / event-fresh selected on `rel_fresh`.
    let rel = ctx.emit_sim_base(fresh_off)?;
    ctx.emit(we::Instruction::I32Load(mem_arg(rel, 2)));
    ctx.emit(we::Instruction::If(we::BlockType::Result(we::ValType::I32)));
    let v = ctx.alloc_temp(WTy::I32);
    if real_ineq {
        // rel_fresh == 2 (init): exact; else (event): hysteretic.
        let rel = ctx.emit_sim_base(fresh_off)?;
        ctx.emit(we::Instruction::I32Load(mem_arg(rel, 2)));
        ctx.emit(we::Instruction::I32Const(2));
        ctx.emit(we::Instruction::I32Eq);
        ctx.emit(we::Instruction::If(we::BlockType::Result(we::ValType::I32)));
        compile_relation_fresh(ctx, e1, op, e2)?;
        ctx.emit(we::Instruction::Else);
        compile_relation_hyst(ctx, e1, op, e2, slot, dir_off, false)?;
        ctx.emit(we::Instruction::End);
    } else {
        compile_relation_fresh(ctx, e1, op, e2)?;
    }
    ctx.emit(we::Instruction::LocalSet(v));
    let rel = ctx.emit_sim_elem_base(slot, relations_off)?; // store relations[eff] = v
    ctx.emit(we::Instruction::LocalGet(v));
    ctx.emit(we::Instruction::I32Store(mem_arg(rel, 2)));
    ctx.emit(we::Instruction::LocalGet(v));
    ctx.emit(we::Instruction::Else);
    let rel = ctx.emit_sim_elem_base(slot, pre_off)?; // held: relationsPre[eff]
    ctx.emit(we::Instruction::I32Load(mem_arg(rel, 2)));
    ctx.emit(we::Instruction::End);
    Ok(WTy::I32)
}

/// Emit a Real inequality with a zero-crossing hysteresis band, leaving an i32
/// boolean on the stack. The comparison boundary is offset by
/// ±`eps = tolZC * (max(|a|,|b|) + max(nominal(a), nominal(b)))` in the direction
/// that resists a flip, using the held relation snapshot (`slot + dir_off`) as the
/// current side: once true the relation stays true until the operand clears the
/// band, and vice versa. `slot` addresses the relation's element (`data + eff*4`);
/// `tolZC` is read from `SimData` (`zctol_off`).
fn compile_relation_hyst(
    ctx: &mut FnCtx,
    e1: &metamodelica::Ref<DAE::Exp>,
    op: &DAE::Operator,
    e2: &metamodelica::Ref<DAE::Exp>,
    slot: u32,
    dir_off: SimOff,
    zc: bool,
) -> Result<()> {
    use we::Instruction as I;
    let zctol_off = ctx.sim()?.zctol_off;
    let relations_off = ctx.sim()?.relations_off;
    let settled_off = ctx.sim()?.rel_settled_off;
    let outside_off = ctx.sim()?.rel_outside_off;
    let mark_off = ctx.sim()?.mark_rel_outside_off;

    let nom = ctx.alloc_temp(WTy::F64);
    emit_relation_nominal(ctx, e1, e2)?;
    ctx.emit(I::LocalSet(nom));

    let a = ctx.alloc_temp(WTy::F64);
    let wa = compile_exp(ctx, e1)?;
    coerce(ctx, wa, WTy::F64);
    ctx.emit(I::LocalSet(a));
    let b = ctx.alloc_temp(WTy::F64);
    let wb = compile_exp(ctx, e2)?;
    coerce(ctx, wb, WTy::F64);
    ctx.emit(I::LocalSet(b));

    // eps = tolZC * (max(|a|,|b|) + nom)
    let eps = ctx.alloc_temp(WTy::F64);
    ctx.emit(I::LocalGet(a));
    ctx.emit(I::F64Abs);
    ctx.emit(I::LocalGet(b));
    ctx.emit(I::F64Abs);
    ctx.emit(I::F64Max);
    ctx.emit(I::LocalGet(nom));
    ctx.emit(I::F64Add);
    let rel = ctx.emit_sim_base(zctol_off)?;
    ctx.emit(I::F64Load(mem_arg(rel, 3)));
    ctx.emit(I::F64Mul);
    ctx.emit(I::LocalSet(eps));

    // diff = a - b
    let diff = ctx.alloc_temp(WTy::F64);
    ctx.emit(I::LocalGet(a));
    ctx.emit(I::LocalGet(b));
    ctx.emit(I::F64Sub);
    ctx.emit(I::LocalSet(diff));

    // The held snapshot (`slot + dir_off`) chooses which band edge applies.
    let [dir, settled, exact, extra, res] = ctx.rel_state_temps()?;
    let rel = ctx.emit_sim_elem_base(slot, dir_off)?;
    ctx.emit(I::I32Load(mem_arg(rel, 2)));
    ctx.emit(I::LocalSet(dir));
    let rel = ctx.emit_sim_elem_base(slot, settled_off)?;
    ctx.emit(I::I32Load(mem_arg(rel, 2)));
    ctx.emit(I::LocalSet(settled));
    // settled == dir && a == b: the operator decides, as in C's relationhysteresis(ZC)
    ctx.emit(I::LocalGet(settled));
    ctx.emit(I::LocalGet(dir));
    ctx.emit(I::I32Eq);
    ctx.emit(I::LocalGet(a));
    ctx.emit(I::LocalGet(b));
    ctx.emit(I::F64Eq);
    ctx.emit(I::I32And);
    ctx.emit(I::LocalSet(exact));

    if zc {
        // Only the full evaluation at an accepted point; a root function may
        // compute the operands differently.
        let mark = extra;
        let rel = ctx.emit_sim_base(mark_off)?;
        ctx.emit(I::I32Load(mem_arg(rel, 2)));
        ctx.emit(I::LocalSet(mark));
        ctx.emit(I::LocalGet(mark));
        ctx.emit(I::LocalGet(exact));
        ctx.emit(I::I32And);
        ctx.emit(I::If(we::BlockType::Result(we::ValType::I32)));
        emit_exact_cmp(ctx, op, a, b)?;
        ctx.emit(I::Else);
        emit_band(ctx, op, diff, eps, dir, false)?;
        ctx.emit(I::End);
        ctx.emit(I::LocalSet(res));
        // A marked evaluation records on which side the operands left the band.
        ctx.emit(I::LocalGet(mark));
        ctx.emit(I::If(we::BlockType::Empty));
        emit_band(ctx, op, diff, eps, dir, true)?;
        ctx.emit(I::LocalGet(dir));
        ctx.emit(I::I32Eq);
        ctx.emit(I::If(we::BlockType::Empty));
        let rel = ctx.emit_sim_elem_base(slot, outside_off)?;
        ctx.emit(I::LocalGet(dir));
        ctx.emit(I::I32Store(mem_arg(rel, 2)));
        ctx.emit(I::End);
        ctx.emit(I::End);
        ctx.emit(I::LocalGet(res));
        return Ok(());
    }

    ctx.emit(I::LocalGet(settled));
    ctx.emit(I::I32Const(RELATION_SWITCHED_EXACTLY));
    ctx.emit(I::I32Eq);
    ctx.emit(I::If(we::BlockType::Result(we::ValType::I32)));
    // A system re-solved after the switch can land exactly on the threshold again.
    let current = extra;
    let rel = ctx.emit_sim_elem_base(slot, relations_off)?;
    ctx.emit(I::I32Load(mem_arg(rel, 2)));
    ctx.emit(I::LocalSet(current));
    emit_band(ctx, op, diff, eps, current, false)?;
    ctx.emit(I::Else);
    ctx.emit(I::LocalGet(exact));
    ctx.emit(I::If(we::BlockType::Result(we::ValType::I32)));
    emit_exact_cmp(ctx, op, a, b)?;
    ctx.emit(I::LocalSet(res));
    ctx.emit(I::LocalGet(res));
    ctx.emit(I::LocalGet(dir));
    ctx.emit(I::I32Ne);
    ctx.emit(I::If(we::BlockType::Empty));
    let rel = ctx.emit_sim_elem_base(slot, settled_off)?;
    ctx.emit(I::I32Const(RELATION_SWITCHED_EXACTLY));
    ctx.emit(I::I32Store(mem_arg(rel, 2)));
    ctx.emit(I::End);
    ctx.emit(I::LocalGet(res));
    ctx.emit(I::Else);
    emit_band(ctx, op, diff, eps, dir, false)?;
    ctx.emit(I::End);
    ctx.emit(I::End);
    Ok(())
}

/// C's `RELATION_SWITCHED_EXACTLY` in `relationsSettled`.
pub(super) const RELATION_SWITCHED_EXACTLY: i32 = -2;

/// Emit the band comparison with the direction in the i32 local `dir`, or its
/// negation when `negate`, leaving an i32 boolean.
fn emit_band(ctx: &mut FnCtx, op: &DAE::Operator, diff: u32, eps: u32, dir: u32, negate: bool) -> Result<()> {
    use we::Instruction as I;
    ctx.emit(I::LocalGet(dir));
    ctx.emit(I::If(we::BlockType::Result(we::ValType::I32)));
    emit_hyst_cmp(ctx, op, diff, eps, !negate)?;
    ctx.emit(I::Else);
    emit_hyst_cmp(ctx, op, diff, eps, negate)?;
    ctx.emit(I::End);
    Ok(())
}

/// Emit `a <op> b` on the f64 locals `a` and `b`, leaving an i32 boolean.
fn emit_exact_cmp(ctx: &mut FnCtx, op: &DAE::Operator, a: u32, b: u32) -> Result<()> {
    use DAE::Operator as O;
    use we::Instruction as I;
    let cmp = match op {
        O::LESS { .. } => I::F64Lt,
        O::LESSEQ { .. } => I::F64Le,
        O::GREATER { .. } => I::F64Gt,
        O::GREATEREQ { .. } => I::F64Ge,
        _ => return Err("CodegenWasmJit: non-inequality in hysteresis path"),
    };
    ctx.emit(I::LocalGet(a));
    ctx.emit(I::LocalGet(b));
    ctx.emit(cmp);
    Ok(())
}

/// Emit `diff <op> (±eps)`, leaving an i32 boolean. `dir` is the current relation
/// value; it selects which side of the band the boundary sits on so the relation
/// resists flipping. On the band edge `dir` decides too, so a band of width zero
/// keeps the current value (C's `LessZC`/`GreaterZC`).
fn emit_hyst_cmp(ctx: &mut FnCtx, op: &DAE::Operator, diff: u32, eps: u32, dir: bool) -> Result<()> {
    use DAE::Operator as O;
    use we::Instruction as I;
    let less = match op {
        O::LESS { .. } | O::LESSEQ { .. } => true,
        O::GREATER { .. } | O::GREATEREQ { .. } => false,
        other => return Err("CodegenWasmJit: non-inequality in hysteresis path"),
    };
    // (comparison, whether the +eps edge applies for this direction).
    let (cmp, plus) = match (less, dir) {
        (true, true) => (I::F64Le, true),
        (true, false) => (I::F64Lt, false),
        (false, true) => (I::F64Ge, false),
        (false, false) => (I::F64Gt, true),
    };
    ctx.emit(I::LocalGet(diff));
    ctx.emit(I::LocalGet(eps));
    if !plus {
        ctx.emit(I::F64Neg);
    }
    ctx.emit(cmp);
    Ok(())
}

/// Leave `max(|nominal(e1)|, |nominal(e2)|)` — the scale term of the hysteresis
/// band — on the stack as an f64, from the same `getExpNominal` derivation C's
/// `daeExpNominalTmp` uses.
fn emit_relation_nominal(
    ctx: &mut FnCtx,
    e1: &metamodelica::Ref<DAE::Exp>,
    e2: &metamodelica::Ref<DAE::Exp>,
) -> Result<()> {
    let n1 = nominal_exp(e1);
    let n2 = nominal_exp(e2);
    match (nominal_const(&n1), nominal_const(&n2)) {
        (Some(c1), Some(c2)) => ctx.emit(we::Instruction::F64Const(c1.max(c2).into())),
        _ => {
            let w1 = compile_exp(ctx, &n1)?;
            coerce(ctx, w1, WTy::F64);
            ctx.emit(we::Instruction::F64Abs);
            let w2 = compile_exp(ctx, &n2)?;
            coerce(ctx, w2, WTy::F64);
            ctx.emit(we::Instruction::F64Abs);
            ctx.emit(we::Instruction::F64Max);
        }
    }
    Ok(())
}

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

fn nominal_const(e: &DAE::Exp) -> Option<f64> {
    match e {
        DAE::Exp::RCONST { real } => Some(real.into_inner().abs()),
        DAE::Exp::ICONST { integer } => Some((*integer as f64).abs()),
        _ => None,
    }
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
        (other, _) => return Err("CodegenWasmJit: unsupported relational operator"),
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
        if ctx.c_mode() {
            return c_closures::emit_call(ctx, name, args);
        }
        return closures::compile_fnptr_call(ctx, name, args);
    }
    let mangled = mangle(path)?;
    if let Some(functions) = ctx.c_function(&mangled) {
        return c_runtime::emit_function_call(ctx, &functions[&mangled], args, &attr.ty);
    }
    if let Some(outs) = compile_flat_call(ctx, &mangled, args)? {
        let results = ctx.by_name[&mangled].sig.results.clone();
        for (vals, r) in outs.iter().zip(&results) {
            match flat_fields(r) {
                Some(fields) => box_flat(ctx, &fields.clone(), vals)?,
                None => ctx.emit(we::Instruction::LocalGet(vals[0])),
            }
        }
        return Ok(results);
    }
    // A call to another generated function. String and array arguments are
    // passed as owned (+1) references, which the callee releases at its scope
    // exit; record arguments are borrowed (see `compile_call_args`).
    if let Some(info) = ctx.by_name.get(&mangled) {
        let params = info.sig.params.clone();
        let results = info.sig.results.clone();
        let index = info.index;
        let argv: Vec<&metamodelica::Ref<DAE::Exp>> = (&**args).into_iter().collect();
        if argv.len() != params.len() {
            return Err("CodegenWasmJit: call argument count mismatch");
        }
        let temps = compile_call_args(ctx, &argv, &params)?;
        // C's `SIM_PROF_TICK_FN` / `SIM_PROF_ACC_FN` around a profiled call.
        let clock = prof_fn_clock(ctx, &mangled);
        emit_prof(ctx, clock, "rt_prof_tick")?;
        ctx.emit(we::Instruction::Call(index));
        emit_prof(ctx, clock, "rt_prof_acc")?;
        release_record_temps(ctx, &temps)?;
        return Ok(results);
    }
    // A call whose result is a record and which is not a generated function is a
    // record constructor `R(v1, …)` (the constructor function itself is not
    // emitted — construction is lowered inline).
    if let Ok(rty @ SigTy::Record { .. }) = sig_ty_quiet(&attr.ty) {
        let clock = prof_fn_clock(ctx, &mangled);
        emit_prof(ctx, clock, "rt_prof_tick")?;
        compile_record_call(ctx, &attr.ty, args)?;
        emit_prof(ctx, clock, "rt_prof_acc")?;
        return Ok(vec![rty]);
    }
    // Otherwise it must be a (builtin) math/string function.
    let name = AbsynUtil::pathLastIdent(&metamodelica::Ref::new(path.clone())).to_string();
    // `print(s)`: write the String to the model's stdout via the host `rt_print`.
    // A void procedure, so it yields no result; the owned handle is released after.
    if ctx.c_mode() {
        let argv: Vec<&metamodelica::Ref<DAE::Exp>> = (&**args).into_iter().collect();
        if let Some(t) = c_arrays::compile_builtin(ctx, &name, &argv)? {
            return Ok(vec![t]);
        }
    }
    if name == "print" {
        let argv: Vec<&metamodelica::Ref<DAE::Exp>> = (&**args).into_iter().collect();
        if argv.len() != 1 {
            return Err("CodegenWasmJit: print expects one argument");
        }
        let w = compile_exp(ctx, argv[0])?;
        if w != WTy::I32 {
            return Err("CodegenWasmJit: print expects a String");
        }
        let t = ctx.alloc_temp(WTy::I32);
        ctx.emit(we::Instruction::LocalSet(t));
        ctx.emit(we::Instruction::LocalGet(t));
        ctx.emit(we::Instruction::Call(env_extra_index("rt_print")?));
        release_temp(ctx, t)?;
        return Ok(Vec::new());
    }
    // The only two-output builtin: the transported profile lives in the runtime, so
    // the tuple is one call for `out0` plus a read-back of that call's `out1`.
    if name == "spatialDistribution" {
        return compile_spatial_distribution(ctx, args).map(|_| vec![SigTy::Real, SigTy::Real]);
    }
    compile_math_builtin(ctx, &name, args, attr).map(|s| vec![s])
}

/// Push the arguments of a call to a generated function. A record parameter is
/// borrowed: a record local is passed as is, and any other record value goes
/// through a temp the caller releases after the call (returned here).
pub(super) fn compile_call_args(
    ctx: &mut FnCtx,
    argv: &[&metamodelica::Ref<DAE::Exp>],
    params: &[SigTy],
) -> Result<Vec<u32>> {
    let mut temps = Vec::new();
    for (a, p) in argv.iter().zip(params.iter()) {
        if matches!(p, SigTy::Record { .. }) {
            if let Some(idx) = record_local(ctx, a) {
                ctx.emit(we::Instruction::LocalGet(idx));
                continue;
            }
            compile_exp(ctx, a)?;
            let t = ctx.alloc_temp(WTy::I32);
            ctx.emit(we::Instruction::LocalTee(t));
            temps.push(t);
            continue;
        }
        let w = compile_exp(ctx, a)?;
        coerce(ctx, w, p.wty());
    }
    Ok(temps)
}

pub(super) fn release_record_temps(ctx: &mut FnCtx, temps: &[u32]) -> Result<()> {
    for t in temps {
        ctx.emit(we::Instruction::LocalGet(*t));
        ctx.emit(we::Instruction::Call(rt_index("rt_record_release")?));
    }
    Ok(())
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
