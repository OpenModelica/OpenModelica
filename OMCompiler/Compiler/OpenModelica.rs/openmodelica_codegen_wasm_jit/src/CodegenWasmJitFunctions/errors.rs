//! Asserts, terminate, model errors, the initial flag, math domain guards.

use super::*;

std::thread_local! {
    static UNLIKELY_IFS: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// An `if` whose condition almost never holds. The `nop` in front marks it for
/// `add_branch_hints`, so the compiler lays its body out of the hot path.
pub(super) fn emit_unlikely_if(ctx: &mut FnCtx, bt: we::BlockType) {
    UNLIKELY_IFS.with(|c| c.set(true));
    ctx.emit(we::Instruction::Nop);
    ctx.emit(we::Instruction::If(bt));
}

/// Whether an [`emit_unlikely_if`] was emitted since the last call.
pub(crate) fn take_unlikely_ifs() -> bool {
    UNLIKELY_IFS.with(|c| c.replace(false))
}

/// `terminate(msg)`: raise the `SimData` terminate flag, which the drivers poll
/// after each communication point, and fill C's `TermMsg`/`TermInfo` slots.
/// Shared by `STMT_TERMINATE` and the `when`-body `TERMINATE`.
pub(super) fn emit_terminate(ctx: &mut FnCtx, message: &DAE::Exp, source: &DAE::ElementSource) -> Result<()> {
    if ctx.c_mode() {
        return c_runtime::emit_terminate(ctx, message, source);
    }
    let off = ctx.sim()?.terminate_off;
    let info_off = ctx.sim()?.term_info_off;
    let info = &source.info;
    let file = openmodelica_util::Testsuite::friendly(info.fileName.clone())?;
    let rel = ctx.emit_sim_base(info_off)?;
    let mw = compile_exp(ctx, message)?;
    if mw != WTy::I32 {
        return Err("CodegenWasmJit: terminate message is not a String");
    }
    ctx.emit(we::Instruction::I32Store(mem_arg(rel, 2)));
    let rel = ctx.emit_sim_base(info_off + 4)?;
    emit_str_literal(ctx, file.as_bytes())?;
    ctx.emit(we::Instruction::I32Store(mem_arg(rel, 2)));
    let pos = [
        info.lineNumberStart,
        info.columnNumberStart,
        info.lineNumberEnd,
        info.columnNumberEnd,
        info.isReadOnly as i32,
    ];
    for (i, v) in pos.iter().enumerate() {
        let rel = ctx.emit_sim_base(info_off + 8 + SimOff::from(i as u32 * 4))?;
        ctx.emit(we::Instruction::I32Const(*v));
        ctx.emit(we::Instruction::I32Store(mem_arg(rel, 2)));
    }
    let rel = ctx.emit_sim_base(off)?;
    ctx.emit(we::Instruction::I32Const(1));
    ctx.emit(we::Instruction::I32Store(mem_arg(rel, 2)));
    Ok(())
}

/// C's `assertCommon`: `if (!cond) { rt_assert(msg, assert_cond, file, line/col…);
/// unreachable }`, the host formatting the three as `omc_assert` does. A warning-level
/// assert (`AssertionLevel.warning`, `level` enum index 1 — the min/max attribute
/// checks) calls `rt_assert_warning` and continues instead, as C's
/// `omc_assert_warning`, and latches a per-site flag so it reports once — C's
/// `if(!warningTriggered)` around the whole test. Shared by `STMT_ASSERT` and the
/// `when`-body `ASSERT`.
pub(super) fn emit_assert(
    ctx: &mut FnCtx,
    cond: &metamodelica::Ref<DAE::Exp>,
    msg: &DAE::Exp,
    level: &DAE::Exp,
    source: &DAE::ElementSource,
) -> Result<()> {
    if ctx.sim.as_ref().is_some_and(|s| s.c_data.is_some()) {
        return c_runtime::emit_assert(ctx, cond, msg, level, source);
    }
    if ctx.native_fn.is_some() {
        return c_runtime::emit_function_assert(ctx, cond, msg, level, source);
    }
    let is_warning = matches!(level, DAE::Exp::ENUM_LITERAL { index: 1, .. });
    // C's `FUNCTION_CONTEXT` arm gives no condition: a function body puts it in the message.
    let in_function = ctx.sim().is_err();
    let when_body = ctx.sim().is_ok_and(|s| s.when_body);
    let warn_flag = is_warning.then(shared_lits::new_flag);
    if let Some(g) = warn_flag {
        ctx.emit(we::Instruction::GlobalGet(g));
        ctx.emit(we::Instruction::I32Eqz);
        ctx.emit(we::Instruction::If(we::BlockType::Empty));
    }
    let c = compile_exp(ctx, cond)?;
    coerce(ctx, c, WTy::I32);
    ctx.emit(we::Instruction::I32Eqz);
    emit_unlikely_if(ctx, we::BlockType::Empty);
    let info = &source.info;
    let file = openmodelica_util::Testsuite::friendly(info.fileName.clone())?;
    if let Some(g) = warn_flag {
        // The dumped condition (C's `assert_cond`), then the message, then the
        // source position — all consumed by `rt_assert_warning`; execution
        // continues afterwards (no trap).
        if in_function {
            emit_str_literal(ctx, b"")?;
        } else {
            emit_assert_cond(ctx, cond)?;
        }
        let mw = compile_exp(ctx, msg)?; // owned message String handle
        if mw != WTy::I32 {
            return Err("CodegenWasmJit: assert message is not a String");
        }
        if in_function {
            emit_function_assert_text(ctx, cond)?;
        }
        emit_str_literal(ctx, file.as_bytes())?; // file String handle
        ctx.emit(we::Instruction::I32Const(info.lineNumberStart));
        ctx.emit(we::Instruction::I32Const(info.columnNumberStart));
        ctx.emit(we::Instruction::I32Const(info.lineNumberEnd));
        ctx.emit(we::Instruction::I32Const(info.columnNumberEnd));
        ctx.emit(we::Instruction::I32Const(info.isReadOnly as i32));
        emit_initial_flag(ctx)?;
        ctx.emit(we::Instruction::I32Const(ctx.eq));
        ctx.emit(we::Instruction::Call(env_extra_index("rt_assert_warning")?));
        ctx.emit(we::Instruction::I32Const(1));
        ctx.emit(we::Instruction::GlobalSet(g));
        ctx.emit(we::Instruction::End); // if (!cond)
        ctx.emit(we::Instruction::End); // if (!warningTriggered)
        return Ok(());
    }
    // C evaluates the message (`preExpMsg`) once, ahead of either arm.
    let mw = compile_exp(ctx, msg)?; // owned message String handle
    if mw != WTy::I32 {
        return Err("CodegenWasmJit: assert message is not a String");
    }
    if in_function {
        emit_function_assert_text(ctx, cond)?;
    }
    let msg_h = ctx.alloc_temp(WTy::I32);
    ctx.emit(we::Instruction::LocalSet(msg_h));
    let file_h = ctx.alloc_temp(WTy::I32);
    emit_str_literal(ctx, file.as_bytes())?;
    ctx.emit(we::Instruction::LocalSet(file_h));
    // The dumped condition, for the report.
    let cond_h = ctx.alloc_temp(WTy::I32);
    if !in_function {
        emit_assert_cond(ctx, cond)?;
        ctx.emit(we::Instruction::LocalSet(cond_h));
    }
    emit_assert_report(ctx, msg_h, file_h, cond_h, info, in_function, when_body)?;
    ctx.emit(we::Instruction::End);
    Ok(())
}

/// C's `omc_assert(threadData, info, msg)` in a function, for a failure the
/// generated code detects itself.
pub(super) fn emit_function_assert(ctx: &mut FnCtx, msg: &str, info: &metamodelica::SourceInfo) -> Result<()> {
    let file = openmodelica_util::Testsuite::friendly(info.fileName.clone())?;
    let msg_h = ctx.alloc_temp(WTy::I32);
    emit_str_literal(ctx, msg.as_bytes())?;
    ctx.emit(we::Instruction::LocalSet(msg_h));
    let file_h = ctx.alloc_temp(WTy::I32);
    emit_str_literal(ctx, file.as_bytes())?;
    ctx.emit(we::Instruction::LocalSet(file_h));
    let cond_h = ctx.alloc_temp(WTy::I32);
    ctx.emit(we::Instruction::I32Const(0));
    ctx.emit(we::Instruction::LocalSet(cond_h));
    emit_assert_report(ctx, msg_h, file_h, cond_h, info, true, false)
}

/// The failing arm of [`emit_assert`]: report the message, file and condition
/// String handles with `info` and unwind.
fn emit_assert_report(
    ctx: &mut FnCtx,
    msg_h: u32,
    file_h: u32,
    cond_h: u32,
    info: &metamodelica::SourceInfo,
    in_function: bool,
    when_body: bool,
) -> Result<()> {
    // Only one arm runs, and it consumes the Strings; `initial` and `sim_data` follow.
    let report_args = |ctx: &mut FnCtx| -> Result<()> {
        ctx.emit(we::Instruction::LocalGet(msg_h));
        ctx.emit(we::Instruction::LocalGet(file_h));
        ctx.emit(we::Instruction::I32Const(info.lineNumberStart));
        ctx.emit(we::Instruction::I32Const(info.columnNumberStart));
        ctx.emit(we::Instruction::I32Const(info.lineNumberEnd));
        ctx.emit(we::Instruction::I32Const(info.columnNumberEnd));
        ctx.emit(we::Instruction::I32Const(info.isReadOnly as i32));
        ctx.emit(we::Instruction::LocalGet(cond_h));
        Ok(())
    };
    // A residual's own assert is C's `ERROR_NONLINEARSOLVER`: logged where it fires,
    // then unwound into the solver — unless the `noThrowAsserts` window is open,
    // which C checks first; `rt_assert` then records it and the evaluation goes on.
    // C's `FUNCTION_CONTEXT` arm has no such check, so a function's assert throws
    // whatever the window says (a domain guard the solver must back off from).
    ctx.emit(we::Instruction::Call(rt_index("rt_nls_recovering")?));
    if !in_function && !when_body {
        ctx.emit(we::Instruction::Call(rt_index("rt_assert_suppressed")?));
        ctx.emit(we::Instruction::I32Eqz);
        ctx.emit(we::Instruction::I32And);
    }
    emit_unlikely_if(ctx, we::BlockType::Empty);
    report_args(ctx)?;
    emit_initial_flag(ctx)?;
    emit_sim_data_or_zero(ctx);
    ctx.emit(we::Instruction::I32Const(ctx.eq));
    ctx.emit(we::Instruction::Call(rt_index("rt_nls_assert_failed")?));
    release_heap_locals(ctx)?;
    push_outputs(ctx)?;
    ctx.emit(we::Instruction::Return);
    ctx.emit(we::Instruction::End);
    report_args(ctx)?;
    emit_initial_flag(ctx)?;
    emit_sim_data_or_zero(ctx);
    ctx.emit(we::Instruction::I32Const(ctx.eq));
    let report = if when_body { "rt_assert_when" } else { "rt_assert" };
    ctx.emit(we::Instruction::Call(env_extra_index(report)?));
    // Unwind unless the driver took it (suppressed during the event search).
    ctx.emit(we::Instruction::If(we::BlockType::Empty));
    emit_assert_unwind(ctx);
    ctx.emit(we::Instruction::End);
    Ok(())
}

/// A value inserted into an assertion's text literal at byte `at`.
struct AssertValue {
    exp: DAE::Exp,
    at: usize,
    insert: &'static str,
    wty: WTy,
}

/// Append `<sep><e>=` to `text` and note where the value of `e` goes; skipped
/// unless `e` is a Real, Integer or Boolean.
fn push_assert_value(text: &mut String, vals: &mut Vec<AssertValue>, e: &DAE::Exp, sep: &str) -> Result<()> {
    let (insert, wty) = match exp_sigty(e) {
        Ok(SigTy::Real) => ("rt_str_insert_real", WTy::F64),
        Ok(SigTy::Int) => ("rt_str_insert_int", WTy::I32),
        Ok(SigTy::Bool) => ("rt_str_insert_bool", WTy::I32),
        _ => return Ok(()),
    };
    text.push_str(&format!("{sep}{}=", dumped_exp(e)?));
    vals.push(AssertValue {
        exp: e.clone(),
        at: text.len(),
        insert,
        wty,
    });
    Ok(())
}

/// `({cond}), x=, y=` with the values of the variables in the condition.
fn push_assert_cond(text: &mut String, vals: &mut Vec<AssertValue>, cond: &metamodelica::Ref<DAE::Exp>) -> Result<()> {
    text.push_str(&format!("({})", dumped_exp(cond)?));
    for v in Expression::assertConditionValues(cond.clone())?.iter() {
        push_assert_value(text, vals, &v, ", ")?;
    }
    Ok(())
}

/// Insert each value into the owned String on the stack, the last first, so
/// that the offsets before it stay valid.
fn emit_assert_values(ctx: &mut FnCtx, vals: &[AssertValue]) -> Result<()> {
    for v in vals.iter().rev() {
        ctx.emit(we::Instruction::I32Const(v.at as i32));
        let w = compile_exp(ctx, &v.exp)?;
        coerce(ctx, w, v.wty);
        ctx.emit(we::Instruction::Call(rt_index(v.insert)?));
    }
    Ok(())
}

/// C's `assert_cond` followed by the values of the variables in it, as an owned
/// String handle on the stack.
fn emit_assert_cond(ctx: &mut FnCtx, cond: &metamodelica::Ref<DAE::Exp>) -> Result<()> {
    let mut text = String::new();
    let mut vals = Vec::new();
    push_assert_cond(&mut text, &mut vals, cond)?;
    emit_str_literal(ctx, text.as_bytes())?;
    emit_assert_values(ctx, &vals)
}

/// C's `FUNCTION_CONTEXT` message: replaces the owned message String handle on
/// the stack with the text that also names the function, the values of its
/// scalar inputs and the condition with its values. As C, `assert(false, msg)`
/// without inputs to give keeps the message alone.
fn emit_function_assert_text(ctx: &mut FnCtx, cond: &metamodelica::Ref<DAE::Exp>) -> Result<()> {
    let Some((name, inputs)) = ctx.assert_fn.clone() else {
        return Ok(());
    };
    if inputs.is_empty() && matches!(&**cond, DAE::Exp::BCONST { bool: false }) {
        return Ok(());
    }
    let msg_h = ctx.alloc_temp(WTy::I32);
    ctx.emit(we::Instruction::LocalSet(msg_h));
    let mut text = format!("The following assertion has been violated in function {name}(");
    let mut vals = Vec::new();
    for e in &inputs {
        let sep = if vals.is_empty() { "" } else { ", " };
        push_assert_value(&mut text, &mut vals, e, sep)?;
    }
    text.push_str(")\n(");
    push_assert_cond(&mut text, &mut vals, cond)?;
    text.push_str(") --> \"");
    let msg_at = text.len();
    text.push('"');
    emit_str_literal(ctx, text.as_bytes())?;
    ctx.emit(we::Instruction::I32Const(msg_at as i32));
    ctx.emit(we::Instruction::LocalGet(msg_h));
    ctx.emit(we::Instruction::Call(rt_index("rt_str_insert_str")?));
    emit_assert_values(ctx, &vals)
}

/// The running `SimData` pointer, or 0 outside a simulation.
pub(super) fn emit_sim_data_or_zero(ctx: &mut FnCtx) {
    match ctx.sim.as_ref().map(|s| s.data_local) {
        Some(data) => ctx.emit(we::Instruction::LocalGet(data)),
        None => ctx.emit(we::Instruction::I32Const(0)),
    }
}

/// A model error inside a nonlinear-solver residual is recoverable in C
/// (`ERROR_NONLINEARSOLVER` longjmps out and the solver shortens the step): note it
/// and return, leaving the outputs at their entry values.
pub(super) fn emit_nls_recoverable_return(ctx: &mut FnCtx) -> Result<()> {
    ctx.emit(we::Instruction::Call(rt_index("rt_nls_recovering")?));
    emit_unlikely_if(ctx, we::BlockType::Empty);
    ctx.emit(we::Instruction::Call(rt_index("rt_nls_note_assert")?));
    release_heap_locals(ctx)?;
    push_outputs(ctx)?;
    ctx.emit(we::Instruction::Return);
    ctx.emit(we::Instruction::End);
    Ok(())
}

/// C's `assertCommonVar` for a model error whose message String handle is on the
/// stack. Where a solver or the step catches the unwind, the evaluation returns with
/// its outputs untouched, as [`emit_nls_recoverable_return`] does.
fn emit_model_error(ctx: &mut FnCtx) -> Result<()> {
    use we::Instruction as I;
    // C's `FUNCTION_CONTEXT` arm is `omc_assert(threadData, omc_dummyFileInfo, msg)`,
    // which a simulation binds to `omc_assert_simulation` — `emit_assert`'s two arms.
    if ctx.sim.is_none() {
        let msg = ctx.alloc_temp(WTy::I32);
        ctx.emit(I::LocalSet(msg));
        let mut report_args = |ctx: &mut FnCtx| -> Result<()> {
            ctx.emit(I::LocalGet(msg));
            emit_str_literal(ctx, b"")?; // file
            for _ in 0..5 {
                ctx.emit(I::I32Const(0)); // line/col start+end, isReadOnly
            }
            ctx.emit(I::I32Const(0)); // no condition: never suppressed
            emit_initial_flag(ctx)?;
            emit_sim_data_or_zero(ctx);
            ctx.emit(I::I32Const(0));
            Ok(())
        };
        ctx.emit(I::Call(rt_index("rt_nls_recovering")?));
        emit_unlikely_if(ctx, we::BlockType::Empty);
        report_args(ctx)?;
        ctx.emit(I::Call(rt_index("rt_nls_assert_failed")?));
        release_heap_locals(ctx)?;
        push_outputs(ctx)?;
        ctx.emit(I::Return);
        ctx.emit(I::End);
        report_args(ctx)?;
        ctx.emit(I::Call(env_extra_index("rt_assert")?));
        ctx.emit(I::Drop); // a model error is never suppressed
        emit_assert_unwind(ctx);
        return Ok(());
    }
    emit_sim_data_or_zero(ctx);
    emit_initial_flag(ctx)?;
    ctx.emit(I::Call(rt_index("rt_assert_common")?));
    let taken = ctx.alloc_temp(WTy::I32);
    ctx.emit(I::LocalSet(taken));
    ctx.emit(I::LocalGet(taken));
    ctx.emit(I::I32Const(1));
    ctx.emit(I::I32Eq);
    ctx.emit(I::If(we::BlockType::Empty));
    release_heap_locals(ctx)?;
    push_outputs(ctx)?;
    ctx.emit(I::Return);
    ctx.emit(I::End);
    // 2 is C's `noThrowAsserts`: fall through and use the out-of-domain value.
    ctx.emit(I::LocalGet(taken));
    ctx.emit(I::I32Eqz);
    ctx.emit(I::If(we::BlockType::Empty));
    emit_assert_unwind(ctx);
    ctx.emit(I::End);
    Ok(())
}

/// 0 outside a simulation: C's `FUNCTION_CONTEXT` arm prints no header at all.
pub(super) fn emit_initial_flag(ctx: &mut FnCtx) -> Result<()> {
    match ctx.sim.as_ref().map(|s| s.initial_off) {
        Some(off) => {
            let rel = ctx.emit_sim_base(off)?;
            ctx.emit(we::Instruction::I32Load(mem_arg(rel, 2)));
        }
        None => ctx.emit(we::Instruction::I32Const(0)),
    }
    Ok(())
}

/// The dumped source form of `e`, for embedding in an assertion message.
pub(crate) fn dumped_exp(e: &DAE::Exp) -> Result<String> {
    let e = metamodelica::Ref::new(e.clone());
    if !openmodelica_util::Config::typeinfo()? {
        let mut s = String::new();
        if push_dumped_exp(&e, openmodelica_util::Config::modelicaOutput()?, &mut s)? {
            return Ok(s);
        }
    }
    Ok(Tpl::textString(ExpressionDumpTpl::dumpExp(
        Tpl::emptyTxt(),
        &e,
        &arcstr::literal!("\""),
    )?)?
    .to_string())
}

/// `ExpressionDumpTpl.dumpExp` for literals, crefs, scalar arithmetic and calls
/// of those; false for anything else.
fn push_dumped_exp(e: &metamodelica::Ref<DAE::Exp>, modelica_output: bool, s: &mut String) -> Result<bool> {
    use DAE::Exp as E;
    use DAE::Operator as O;
    use std::fmt::Write;
    Ok(match &**e {
        E::ICONST { integer } => {
            let _ = write!(s, "{integer}");
            true
        }
        E::RCONST { real } => {
            s.push_str(&metamodelica::realString(*real));
            true
        }
        E::CREF { componentRef, .. } => push_dumped_cref(componentRef, modelica_output, s),
        E::BINARY { exp1, operator, exp2 } => {
            let op = match operator {
                O::ADD { .. } => " + ",
                O::SUB { .. } => " - ",
                O::MUL { .. } => " * ",
                O::DIV { .. } => " / ",
                O::POW { .. } => " ^ ",
                _ => return Ok(false),
            };
            push_dumped_operand(exp1, e, true, modelica_output, s)? && {
                s.push_str(op);
                push_dumped_operand(exp2, e, false, modelica_output, s)?
            }
        }
        E::UNARY {
            operator: O::UMINUS { .. },
            exp,
        } => {
            s.push('-');
            push_dumped_operand(exp, e, false, modelica_output, s)?
        }
        E::CALL { path, expLst, .. } => {
            match &**path {
                Absyn::Path::FULLYQUALIFIED { path } => push_dumped_path(path, modelica_output, s),
                _ => push_dumped_path(path, modelica_output, s),
            }
            s.push('(');
            for (i, arg) in expLst.iter().enumerate() {
                if i > 0 {
                    s.push_str(", ");
                }
                if !push_dumped_exp(arg, modelica_output, s)? {
                    return Ok(false);
                }
            }
            s.push(')');
            true
        }
        _ => false,
    })
}

/// `ExpressionDumpTpl.dumpOperand`, with `ExpressionBasics.shouldParenthesize`.
fn push_dumped_operand(
    operand: &metamodelica::Ref<DAE::Exp>,
    operation: &metamodelica::Ref<DAE::Exp>,
    lhs: bool,
    modelica_output: bool,
    s: &mut String,
) -> Result<bool> {
    use DAE::Exp as E;
    use DAE::Operator as O;
    use std::cmp::Ordering;
    let paren = match &**operand {
        E::UNARY { .. } => true,
        _ => match openmodelica_frontend_dump::ExpressionBasics::priority(&operand, lhs)?.cmp(
            &openmodelica_frontend_dump::ExpressionBasics::priority(&operation, lhs)?,
        ) {
            Ordering::Greater => true,
            Ordering::Less => false,
            Ordering::Equal => match &**operand {
                E::BINARY { operator, .. } if lhs => matches!(
                    operator,
                    O::POW { .. }
                        | O::POW_ARRAY_SCALAR { .. }
                        | O::POW_SCALAR_ARRAY { .. }
                        | O::POW_ARR { .. }
                        | O::POW_ARR2 { .. }
                ),
                E::BINARY { operator, .. } => !matches!(
                    operator,
                    O::ADD { .. }
                        | O::MUL { .. }
                        | O::ADD_ARR { .. }
                        | O::MUL_ARRAY_SCALAR { .. }
                        | O::ADD_ARRAY_SCALAR { .. }
                ),
                E::LBINARY { .. } => false,
                _ => !lhs,
            },
        },
    };
    if paren {
        s.push('(');
    }
    let ok = push_dumped_exp(operand, modelica_output, s)?;
    if paren {
        s.push(')');
    }
    Ok(ok)
}

/// `AbsynDumpTpl.dumpPath`.
fn push_dumped_path(path: &Absyn::Path, modelica_output: bool, s: &mut String) {
    match path {
        Absyn::Path::FULLYQUALIFIED { path } => {
            s.push('.');
            push_dumped_path(path, modelica_output, s);
        }
        Absyn::Path::QUALIFIED { name, path } => {
            s.push_str(name);
            s.push_str(if modelica_output { "__" } else { "." });
            push_dumped_path(path, modelica_output, s);
        }
        Absyn::Path::IDENT { name } => s.push_str(name),
    }
}

/// `ExpressionDumpTpl.dumpCref` for crefs whose subscripts are all `:` or
/// integer literals; false for anything else.
pub(super) fn push_dumped_cref(cr: &DAE::ComponentRef, modelica_output: bool, s: &mut String) -> bool {
    use DAE::ComponentRef as C;
    use std::fmt::Write;
    let (ident, subs, rest) = match cr {
        C::CREF_IDENT {
            ident, subscriptLst, ..
        } => (ident, subscriptLst, None),
        C::CREF_QUAL {
            ident,
            subscriptLst,
            componentRef,
            ..
        } => (ident, subscriptLst, Some(componentRef)),
        C::WILD => {
            s.push('_');
            return true;
        }
        _ => return false,
    };
    s.push_str(ident);
    if !subs.is_empty() {
        s.push_str(if modelica_output { "_" } else { "[" });
        for (i, sub) in subs.iter().enumerate() {
            if i > 0 {
                s.push(if modelica_output { '_' } else { ',' });
            }
            match &**sub {
                DAE::Subscript::WHOLEDIM => s.push(':'),
                DAE::Subscript::INDEX { exp } => match &**exp {
                    DAE::Exp::ICONST { integer } => {
                        let _ = write!(s, "{integer}");
                    }
                    _ => return false,
                },
                _ => return false,
            }
        }
        if !modelica_output {
            s.push(']');
        }
    }
    match rest {
        Some(rest) => {
            s.push_str(if modelica_output { "__" } else { "." });
            push_dumped_cref(rest, modelica_output, s)
        }
        None => true,
    }
}

/// A math builtin's accepted interval and the message text around the `%g`.
pub(super) struct Domain {
    low: f64,
    low_strict: bool,
    high: Option<f64>,
    head: &'static str,
    tail: &'static str,
}

/// The guard C's `daeExpCall` emits for `name`, `None` where the whole range is valid.
pub(super) fn math_domain(name: &str) -> Option<Domain> {
    match name {
        "asin" | "acos" => Some(Domain {
            low: -1.0,
            low_strict: false,
            high: Some(1.0),
            head: "outside the domain -1.0 <= ",
            tail: " <= 1.0",
        }),
        "log" | "log10" => Some(Domain {
            low: 0.0,
            low_strict: true,
            high: None,
            head: "was ",
            tail: " should be > 0",
        }),
        "sqrt" => Some(Domain {
            low: 0.0,
            low_strict: false,
            high: None,
            head: "was ",
            tail: " should be >= 0",
        }),
        _ => None,
    }
}

/// C's `daeExpCall` guard (`CodegenCFunctions.tpl`): evaluate `arg` into a temp,
/// assert its domain, leave it on the stack for the caller's call.
pub(super) fn emit_math_domain_guard(
    ctx: &mut FnCtx,
    name: &str,
    arg: &metamodelica::Ref<DAE::Exp>,
    d: &Domain,
) -> Result<()> {
    use we::Instruction as I;
    let w = compile_exp(ctx, arg)?;
    coerce(ctx, w, WTy::F64);
    let t = ctx.alloc_temp(WTy::F64);
    ctx.emit(I::LocalTee(t));
    ctx.emit(I::F64Const(d.low.into()));
    ctx.emit(if d.low_strict { I::F64Gt } else { I::F64Ge });
    if let Some(high) = d.high {
        ctx.emit(I::LocalGet(t));
        ctx.emit(I::F64Const(high.into()));
        ctx.emit(I::F64Le);
        ctx.emit(I::I32And);
    }
    ctx.emit(I::I32Eqz);
    emit_unlikely_if(ctx, we::BlockType::Empty);
    let call = format!("{name}({})", dumped_exp(arg)?);
    if ctx.c_mode() {
        let format = format!("Model error: Argument of {call} {}%g{}", d.head, d.tail);
        c_runtime::emit_model_error(ctx, &format, t, false)?;
        ctx.emit(I::End);
        ctx.emit(I::LocalGet(t));
        return Ok(());
    }
    emit_str_literal(ctx, format!("Model error: Argument of {call} {}", d.head).as_bytes())?;
    ctx.emit(I::LocalGet(t));
    ctx.emit(I::I32Const(6)); // significant digits (C's `%g`)
    ctx.emit(I::I32Const(0)); // minimum length
    ctx.emit(I::I32Const(0)); // left justified
    ctx.emit(I::Call(rt_index("rt_real_format")?));
    emit_concat_owned(ctx)?;
    emit_str_literal(ctx, d.tail.as_bytes())?;
    emit_concat_owned(ctx)?;
    emit_model_error(ctx)?;
    ctx.emit(I::End);

    ctx.emit(I::LocalGet(t));
    Ok(())
}

/// `rt_concat` of the two owned Strings on the stack, releasing both.
fn emit_concat_owned(ctx: &mut FnCtx) -> Result<()> {
    let b = ctx.alloc_temp(WTy::I32);
    ctx.emit(we::Instruction::LocalSet(b));
    let a = ctx.alloc_temp(WTy::I32);
    ctx.emit(we::Instruction::LocalTee(a));
    ctx.emit(we::Instruction::LocalGet(b));
    ctx.emit(we::Instruction::Call(rt_index("rt_concat")?));
    release_temp(ctx, a)?;
    release_temp(ctx, b)
}

/// `nthRoot(v, n) = copysign(pow(|v|, 1/n), v)` — the real n-th root,
/// sign-preserving for odd n — guarded by two model-error assertions: n must be
/// > 0, and even n requires v >= 0.
pub(super) fn emit_nth_root(ctx: &mut FnCtx, argv: &[&metamodelica::Ref<DAE::Exp>], name: &str) -> Result<SigTy> {
    need_args(argv, 2, name)?;
    let vw = compile_exp(ctx, argv[0])?;
    coerce(ctx, vw, WTy::F64);
    let vt = ctx.alloc_temp(WTy::F64);
    ctx.emit(we::Instruction::LocalSet(vt));
    let nw = compile_exp(ctx, argv[1])?;
    coerce(ctx, nw, WTy::I32);
    let nt = ctx.alloc_temp(WTy::I32);
    ctx.emit(we::Instruction::LocalSet(nt));

    let (vstr, nstr) = (dumped_exp(argv[0])?, dumped_exp(argv[1])?);

    // assert(n > 0, "…must be > 0, got <n>")
    ctx.emit(we::Instruction::LocalGet(nt));
    ctx.emit(we::Instruction::I32Const(0));
    ctx.emit(we::Instruction::I32GtS);
    ctx.emit(we::Instruction::I32Eqz);
    emit_unlikely_if(ctx, we::BlockType::Empty);
    if ctx.c_mode() {
        let format = format!("Model error: Second argument of nthRoot({vstr}, {nstr}) must be > 0, got %d");
        c_runtime::emit_model_error(ctx, &format, nt, true)?;
    } else {
        emit_str_literal(
            ctx,
            format!("Model error: Second argument of nthRoot({vstr}, {nstr}) must be > 0, got ").as_bytes(),
        )?;
        ctx.emit(we::Instruction::LocalGet(nt));
        ctx.emit(we::Instruction::Call(rt_index("rt_int_string")?));
        emit_concat_owned(ctx)?;
        emit_model_error(ctx)?;
    }
    ctx.emit(we::Instruction::End);

    // assert(mod(n, 2) != 0 or v >= 0, "…must be >= 0 if the second is even, got <v>")
    ctx.emit(we::Instruction::LocalGet(nt));
    ctx.emit(we::Instruction::I32Const(2));
    ctx.emit(we::Instruction::I32RemS);
    ctx.emit(we::Instruction::I32Const(0));
    ctx.emit(we::Instruction::I32Ne);
    ctx.emit(we::Instruction::LocalGet(vt));
    ctx.emit(we::Instruction::F64Const(0.0f64.into()));
    ctx.emit(we::Instruction::F64Ge);
    ctx.emit(we::Instruction::I32Or);
    ctx.emit(we::Instruction::I32Eqz);
    emit_unlikely_if(ctx, we::BlockType::Empty);
    let first =
        format!("Model error: First argument of nthRoot({vstr}, {nstr}) must be >= 0 if the second is even, got ");
    if ctx.c_mode() {
        c_runtime::emit_model_error(ctx, &format!("{first}%g"), vt, false)?;
    } else {
        emit_str_literal(ctx, first.as_bytes())?;
        ctx.emit(we::Instruction::LocalGet(vt));
        ctx.emit(we::Instruction::I32Const(6)); // significant digits
        ctx.emit(we::Instruction::I32Const(0)); // minimum length
        ctx.emit(we::Instruction::I32Const(0)); // left justified
        ctx.emit(we::Instruction::Call(rt_index("rt_real_format")?));
        emit_concat_owned(ctx)?;
        emit_model_error(ctx)?;
    }
    ctx.emit(we::Instruction::End);

    // copysign(pow(|v|, 1/n), v)
    ctx.emit(we::Instruction::LocalGet(vt));
    ctx.emit(we::Instruction::F64Abs);
    ctx.emit(we::Instruction::F64Const(1.0f64.into()));
    ctx.emit(we::Instruction::LocalGet(nt));
    coerce(ctx, WTy::I32, WTy::F64);
    ctx.emit(we::Instruction::F64Div);
    ctx.emit(we::Instruction::Call(
        builtin_index("pow").ok_or("CodegenWasmJit: pow builtin missing")?,
    ));
    ctx.emit(we::Instruction::LocalGet(vt));
    ctx.emit(we::Instruction::F64Copysign);
    Ok(SigTy::Real)
}

/// `DAEUtil.getStatementSource`.
pub(super) fn stmt_source(stmt: &DAE::Statement) -> &metamodelica::Ref<DAE::ElementSource> {
    use DAE::Statement as S;
    match stmt {
        S::STMT_ASSIGN { source, .. }
        | S::STMT_TUPLE_ASSIGN { source, .. }
        | S::STMT_ASSIGN_ARR { source, .. }
        | S::STMT_IF { source, .. }
        | S::STMT_FOR { source, .. }
        | S::STMT_PARFOR { source, .. }
        | S::STMT_WHILE { source, .. }
        | S::STMT_WHEN { source, .. }
        | S::STMT_ASSERT { source, .. }
        | S::STMT_TERMINATE { source, .. }
        | S::STMT_REINIT { source, .. }
        | S::STMT_NORETCALL { source, .. }
        | S::STMT_RETURN { source, .. }
        | S::STMT_BREAK { source, .. }
        | S::STMT_CONTINUE { source, .. }
        | S::STMT_ARRAY_INIT { source, .. } => source,
    }
}
