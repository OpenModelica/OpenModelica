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

/// `terminate(msg)`, shared by `STMT_TERMINATE` and the `when`-body `TERMINATE`.
pub(super) fn emit_terminate(ctx: &mut FnCtx, message: &DAE::Exp, source: &DAE::ElementSource) -> Result<()> {
    c_runtime::emit_terminate(ctx, message, source)
}

/// C's `assertCommon`, shared by `STMT_ASSERT` and the `when`-body `ASSERT`.
pub(super) fn emit_assert(
    ctx: &mut FnCtx,
    cond: &metamodelica::Ref<DAE::Exp>,
    msg: &DAE::Exp,
    level: &DAE::Exp,
    source: &DAE::ElementSource,
) -> Result<()> {
    if ctx.sim.is_some() {
        return c_runtime::emit_assert(ctx, cond, msg, level, source);
    }
    c_runtime::emit_function_assert(ctx, cond, msg, level, source)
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
    Ok(ExpressionBasics::dumpExpStr(metamodelica::Ref::new(e.clone()), arcstr::literal!("\""))?.to_string())
}

/// The C name of `cr`, e.g. `a.b[1,:]`; false when a subscript is not `:` or an
/// integer literal.
pub(super) fn push_dumped_cref(cr: &DAE::ComponentRef, s: &mut String) -> bool {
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
        s.push('[');
        for (i, sub) in subs.iter().enumerate() {
            if i > 0 {
                s.push(',');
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
        s.push(']');
    }
    match rest {
        Some(rest) => {
            s.push('.');
            push_dumped_cref(rest, s)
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
    {
        let format = format!("Model error: Argument of {call} {}%g{}", d.head, d.tail);
        c_runtime::emit_model_error(ctx, &format, t, false)?;
        ctx.emit(I::End);
        ctx.emit(I::LocalGet(t));
        return Ok(());
    }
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
    {
        let format = format!("Model error: Second argument of nthRoot({vstr}, {nstr}) must be > 0, got %d");
        c_runtime::emit_model_error(ctx, &format, nt, true)?;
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
    c_runtime::emit_model_error(ctx, &format!("{first}%g"), vt, false)?;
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
