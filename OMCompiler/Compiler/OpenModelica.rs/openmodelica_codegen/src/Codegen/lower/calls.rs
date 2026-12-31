//! Calls: the math builtins, spatialDistribution, math events.

use super::*;

/// `(out0, out1) = spatialDistribution(index, in0, in1, x, positiveVelocity,
/// initialPoints, initialValues)` — the backend's form, with the operator index
/// prepended — leaving both outputs on the stack, first result deepest.
/// `initialPoints`/`initialValues` are only used during initialization
/// (`functionInitSpatialDistribution`), as in C.
pub(super) fn compile_spatial_distribution(ctx: &mut FnCtx, args: &List<metamodelica::Ref<DAE::Exp>>) -> Result<()> {
    use we::Instruction as I;
    let argv: Vec<&metamodelica::Ref<DAE::Exp>> = (&**args).into_iter().collect();
    if argv.len() != 7 {
        return Err("Codegen: `spatialDistribution` expects the backend's 7-argument form");
    }
    let DAE::Exp::ICONST { integer: index } = &**argv[0] else {
        return Err("Codegen: `spatialDistribution` index must be an integer literal");
    };
    {
        // `spatialDistribution(data, threadData, index, x, positiveVelocity, &out1)`.
        ctx.sim()?;
        let out1 = ctx.alloc_temp(VTy::Ptr);
        ctx.emit(Op::CScratch(8));
        ctx.emit(I::LocalSet(out1));
        ctx.emit(I::LocalGet(0));
        ctx.emit_thread_data();
        ctx.emit(I::I32Const(*index));
        let w = compile_exp(ctx, argv[3])?;
        coerce(ctx, w, WTy::F64);
        let w = compile_exp(ctx, argv[4])?;
        coerce(ctx, w, WTy::I32);
        ctx.emit(I::LocalGet(out1));
        const P: VTy = VTy::Ptr;
        ctx.emit(Op::CCall(Arc::new(CFn::runtime(
            "spatialDistribution",
            &[P, P, VTy::I32, VTy::F64, VTy::I32, P],
            Some(VTy::F64),
        ))));
        ctx.emit(I::LocalGet(out1));
        ctx.emit(I::F64Load(mem_arg(0, 3)));
        return Ok(());
    }
}

/// Like [`compile_call`] but for statement position; returns the result types
/// left on the stack (to be released if heap, otherwise dropped).
pub(super) fn compile_call_drop(ctx: &mut FnCtx, exp: &DAE::Exp) -> Result<Vec<SigTy>> {
    let DAE::Exp::CALL { path, expLst, attr } = exp else {
        return Err("Codegen: no-return statement is not a call");
    };
    compile_call(ctx, path, expLst, attr)
}

/// Lower a scalar math builtin. Single-instruction builtins are emitted inline;
/// transcendental ones go through the host imports in [`BUILTINS`].
pub(super) fn compile_math_builtin(
    ctx: &mut FnCtx,
    name: &str,
    args: &List<metamodelica::Ref<DAE::Exp>>,
    attr: &DAE::CallAttributes,
) -> Result<SigTy> {
    let argv: Vec<&metamodelica::Ref<DAE::Exp>> = (&**args).into_iter().collect();

    // `c_arrays::compile_builtin` lowers the array builtins and the one-array
    // forms of `min`/`max`/`sum`/`product`; the two-argument `min`/`max` below.
    if is_array_builtin(name, &argv)? {
        return crate::Codegen::lower::unsupported("an array builtin as a scalar");
    }

    let result_sig = sig_ty_quiet(&attr.ty).unwrap_or(SigTy::Real);
    let result_wty = result_sig.wty();

    // Event forms (trailing index) get held/refresh semantics; plain arities fall
    // through to the value handling below.
    if crate::Codegen::math_event_kind(name, argv.len()).is_some() {
        // C takes the index as an argument, which in a for-loop depends on
        // the iterator.
        return c_runtime::emit_math_event(ctx, name, &argv[..argv.len() - 1], argv[argv.len() - 1], result_wty);
    }

    // Host-imported transcendentals (all operate on and return f64).
    if let Some(bi) = builtin_index(name) {
        let (_, params, _) = BUILTINS[bi as usize];
        if argv.len() != params.len() {
            return Err("Codegen: builtin expects args");
        }
        match math_domain(name) {
            Some(d) => emit_math_domain_guard(ctx, name, argv[0], &d)?,
            None => {
                for (a, p) in argv.iter().zip(params.iter()) {
                    let w = compile_exp(ctx, a)?;
                    coerce(ctx, w, *p);
                }
            }
        }
        ctx.emit(we::Instruction::Call(bi));
        return Ok(SigTy::Real);
    }

    match name {
        "sqrt" => {
            need_args(&argv, 1, name)?;
            // C skips the guard where the argument is provably non-negative.
            let guarded = !Expression::isPositiveOrZero(argv[0].clone())?;
            match math_domain(name).filter(|_| guarded) {
                Some(d) => emit_math_domain_guard(ctx, name, argv[0], &d)?,
                None => {
                    let w = compile_exp(ctx, argv[0])?;
                    coerce(ctx, w, WTy::F64);
                }
            }
            ctx.emit(we::Instruction::F64Sqrt);
            Ok(SigTy::Real)
        }
        "nthRoot" => emit_nth_root(ctx, &argv, name),
        // C's `(modelica_integer)round(r)`: half-*away*-from-zero, which wasm's
        // `nearest` (half-to-even) is not. Left as a Real — C's cast only narrows an
        // already integral value, and the surrounding expression wants the Real.
        "$_round" => {
            need_args(&argv, 1, name)?;
            let w = compile_exp(ctx, argv[0])?;
            coerce(ctx, w, WTy::F64);
            let v = ctx.alloc_temp(WTy::F64);
            ctx.emit(we::Instruction::LocalTee(v));
            ctx.emit(we::Instruction::F64Trunc);
            let t = ctx.alloc_temp(WTy::F64);
            ctx.emit(we::Instruction::LocalTee(t));
            // + copysign(1, v) * (|v - trunc(v)| >= 0.5)
            ctx.emit(we::Instruction::F64Const(1.0f64.into()));
            ctx.emit(we::Instruction::LocalGet(v));
            ctx.emit(we::Instruction::F64Copysign);
            ctx.emit(we::Instruction::LocalGet(v));
            ctx.emit(we::Instruction::LocalGet(t));
            ctx.emit(we::Instruction::F64Sub);
            ctx.emit(we::Instruction::F64Abs);
            ctx.emit(we::Instruction::F64Const(0.5f64.into()));
            ctx.emit(we::Instruction::F64Ge);
            ctx.emit(we::Instruction::F64ConvertI32S);
            ctx.emit(we::Instruction::F64Mul);
            ctx.emit(we::Instruction::F64Add);
            Ok(SigTy::Real)
        }
        "floor" => {
            unary_f64(ctx, &argv, we::Instruction::F64Floor)?;
            Ok(SigTy::Real)
        }
        "ceil" => {
            unary_f64(ctx, &argv, we::Instruction::F64Ceil)?;
            Ok(SigTy::Real)
        }
        // integer(r): largest Integer <= r.
        "integer" => {
            unary_f64(ctx, &argv, we::Instruction::F64Floor)?;
            ctx.emit(we::Instruction::I32TruncSatF64S);
            Ok(SigTy::Int)
        }
        // `Integer(e)` — the ordinal of an enumeration value. Enum values are
        // already stored as their 1-based index (an i32), so this is identity.
        "Integer" => {
            need_args(&argv, 1, name)?;
            let w = compile_exp(ctx, argv[0])?;
            coerce(ctx, w, WTy::I32);
            Ok(SigTy::Int)
        }
        "abs" => {
            need_args(&argv, 1, name)?;
            if result_wty == WTy::F64 {
                let w = compile_exp(ctx, argv[0])?;
                coerce(ctx, w, WTy::F64);
                ctx.emit(we::Instruction::F64Abs);
                Ok(SigTy::Real)
            } else {
                let w = compile_exp(ctx, argv[0])?;
                coerce(ctx, w, WTy::I32);
                let t = ctx.alloc_temp(WTy::I32);
                ctx.emit(we::Instruction::LocalSet(t));
                // select(-x, x, x<0)
                ctx.emit(we::Instruction::I32Const(0));
                ctx.emit(we::Instruction::LocalGet(t));
                ctx.emit(we::Instruction::I32Sub); // -x
                ctx.emit(we::Instruction::LocalGet(t)); // x
                ctx.emit(we::Instruction::LocalGet(t));
                ctx.emit(we::Instruction::I32Const(0));
                ctx.emit(we::Instruction::I32LtS); // x<0
                ctx.emit(we::Instruction::Select);
                Ok(result_sig)
            }
        }
        "max" | "min" => {
            need_args(&argv, 2, name)?;
            if result_wty == WTy::F64 {
                let a = compile_exp(ctx, argv[0])?;
                coerce(ctx, a, WTy::F64);
                let b = compile_exp(ctx, argv[1])?;
                coerce(ctx, b, WTy::F64);
                ctx.emit(if name == "max" {
                    we::Instruction::F64Max
                } else {
                    we::Instruction::F64Min
                });
                Ok(SigTy::Real)
            } else {
                let a = compile_exp(ctx, argv[0])?;
                coerce(ctx, a, WTy::I32);
                let b = compile_exp(ctx, argv[1])?;
                coerce(ctx, b, WTy::I32);
                let tb = ctx.alloc_temp(WTy::I32);
                let ta = ctx.alloc_temp(WTy::I32);
                ctx.emit(we::Instruction::LocalSet(tb));
                ctx.emit(we::Instruction::LocalSet(ta));
                ctx.emit(we::Instruction::LocalGet(ta));
                ctx.emit(we::Instruction::LocalGet(tb));
                ctx.emit(we::Instruction::LocalGet(ta));
                ctx.emit(we::Instruction::LocalGet(tb));
                ctx.emit(if name == "max" {
                    we::Instruction::I32GtS
                } else {
                    we::Instruction::I32LtS
                });
                ctx.emit(we::Instruction::Select);
                Ok(result_sig)
            }
        }
        "div" | "mod" => {
            need_args(&argv, 2, name)?;
            let call = DAE::Exp::CALL {
                path: metamodelica::Ref::new(Absyn::Path::IDENT { name: name.into() }),
                expLst: args.clone(),
                attr: metamodelica::Ref::new(attr.clone()),
            };
            c_runtime::emit_div_mod(ctx, name, &argv, result_wty == WTy::I32, &dumped_exp(&call)?)
        }
        "rem" => Err("Codegen: rem is not lowered for a C model"),
        // div(a,b): integer division truncating toward zero.
        // div(a,b) for Reals: `trunc(a/b)` (truncate toward zero, Real result).
        // The frontend also expands Real `rem` into `a - b*div(a,b)`.
        // rem(a,b): integer remainder truncating toward zero.
        // rem(a,b) for Reals: `a - b*trunc(a/b)` (truncated remainder).
        // mod(a,b): Modelica floored modulo `a - floor(a/b)*b`. Integer goes
        // through the runtime (floored, result takes the divisor's sign);
        // Real is inlined with `floor`.
        // sign(x): -1 / 0 / 1 (Integer), `(x > 0) - (x < 0)`.
        "sign" => {
            need_args(&argv, 1, name)?;
            let w = compile_exp(ctx, argv[0])?;
            coerce(ctx, w, WTy::F64);
            let t = ctx.alloc_temp(WTy::F64);
            ctx.emit(we::Instruction::LocalSet(t));
            ctx.emit(we::Instruction::LocalGet(t));
            ctx.emit(we::Instruction::F64Const(0.0f64.into()));
            ctx.emit(we::Instruction::F64Gt); // (x > 0) -> i32
            ctx.emit(we::Instruction::LocalGet(t));
            ctx.emit(we::Instruction::F64Const(0.0f64.into()));
            ctx.emit(we::Instruction::F64Lt); // (x < 0) -> i32
            ctx.emit(we::Instruction::I32Sub);
            Ok(SigTy::Int)
        }
        // `$_signNoNull(x)` = (x >= 0.0 ? 1.0 : -1.0); a division-guard helper the
        // backend's `ExpressionSolve` emits when solving torn equations.
        "$_signNoNull" => {
            need_args(&argv, 1, name)?;
            ctx.emit(we::Instruction::F64Const(1.0f64.into()));
            ctx.emit(we::Instruction::F64Const((-1.0f64).into()));
            let w = compile_exp(ctx, argv[0])?;
            coerce(ctx, w, WTy::F64);
            ctx.emit(we::Instruction::F64Const(0.0f64.into()));
            ctx.emit(we::Instruction::F64Ge);
            ctx.emit(we::Instruction::Select);
            Ok(SigTy::Real)
        }
        // semiLinear(x, positiveSlope, negativeSlope) = x * (x >= 0 ? ps : ns).
        "semiLinear" => {
            need_args(&argv, 3, name)?;
            let w = compile_exp(ctx, argv[0])?;
            coerce(ctx, w, WTy::F64);
            let t = ctx.alloc_temp(WTy::F64);
            ctx.emit(we::Instruction::LocalSet(t));
            ctx.emit(we::Instruction::LocalGet(t));
            let p = compile_exp(ctx, argv[1])?;
            coerce(ctx, p, WTy::F64);
            let n = compile_exp(ctx, argv[2])?;
            coerce(ctx, n, WTy::F64);
            ctx.emit(we::Instruction::LocalGet(t));
            ctx.emit(we::Instruction::F64Const(0.0f64.into()));
            ctx.emit(we::Instruction::F64Ge);
            ctx.emit(we::Instruction::Select);
            ctx.emit(we::Instruction::F64Mul);
            Ok(SigTy::Real)
        }
        // `c_runtime` lowers the String builtins.
        "intString"
        | "boolString"
        | "realString"
        | "String"
        | "stringAppend"
        | "stringLength"
        | "stringEqual"
        | "substring"
        | "OpenModelica_uriToFilename"
        | "OpenModelica_fmuLoadResource" => crate::Codegen::lower::unsupported("a String builtin as a scalar"),
        // `smooth(p, expr)` and `noEvent(expr)` are smoothness/event annotations
        // that are the identity on the value expression at runtime (the C target
        // likewise just evaluates the expression). The returned `SigTy` is
        // derived from the emitted wasm type so it always matches the stack.
        "smooth" => {
            need_args(&argv, 2, name)?;
            let w = compile_exp(ctx, argv[1])?;
            Ok(if w == WTy::F64 { SigTy::Real } else { SigTy::Int })
        }
        "noEvent" => {
            need_args(&argv, 1, name)?;
            let w = compile_exp(ctx, argv[0])?;
            Ok(if w == WTy::F64 { SigTy::Real } else { SigTy::Int })
        }
        // No homotopy parameter in a function: the trivial implementation.
        "homotopy" if ctx.sim.is_none() => {
            need_args(&argv, 2, name)?;
            let a = compile_exp(ctx, argv[0])?;
            coerce(ctx, a, WTy::F64);
            Ok(SigTy::Real)
        }
        // C's macro, and not interchangeable with the algebraically equal
        // `s + lambda*(a - s)`: that rounds `a - s` to the ulp of the larger operand,
        // quantizing a residual whose simplified branch is much bigger than itself.
        "homotopy" => {
            need_args(&argv, 2, name)?;
            let lambda_off = ctx.sim()?.lambda_off;
            let a = compile_exp(ctx, argv[0])?;
            coerce(ctx, a, WTy::F64);
            let at = ctx.alloc_temp(WTy::F64);
            ctx.emit(we::Instruction::LocalSet(at));
            let s = compile_exp(ctx, argv[1])?;
            coerce(ctx, s, WTy::F64);
            let st = ctx.alloc_temp(WTy::F64);
            ctx.emit(we::Instruction::LocalSet(st));
            let lam = ctx.alloc_temp(WTy::F64);
            let rel = ctx.emit_sim_base(lambda_off)?;
            ctx.emit(we::Instruction::F64Load(mem_arg(rel, 3)));
            ctx.emit(we::Instruction::LocalSet(lam));
            ctx.emit(we::Instruction::LocalGet(st));
            ctx.emit(we::Instruction::F64Const(1.0.into()));
            ctx.emit(we::Instruction::LocalGet(lam));
            ctx.emit(we::Instruction::F64Sub);
            ctx.emit(we::Instruction::F64Mul);
            ctx.emit(we::Instruction::LocalGet(at));
            ctx.emit(we::Instruction::LocalGet(lam));
            ctx.emit(we::Instruction::F64Mul);
            ctx.emit(we::Instruction::F64Add);
            Ok(SigTy::Real)
        }
        // `pre(x)` reads x's pre-value slot (C's `*VarsPre`), populated by
        // savePreValues after each step. In simulation mode the argument is a
        // variable reference; read `$PRE.x`.
        "pre" => {
            need_args(&argv, 1, name)?;
            let DAE::Exp::CREF { componentRef, .. } = &**argv[0] else {
                return Err("Codegen: `pre` expects a variable reference");
            };
            let pre = pre_cref(componentRef);
            match compile_sim_cref_read(ctx, &pre)? {
                Some(WTy::F64) => Ok(SigTy::Real),
                Some(WTy::I32) => Ok(SigTy::Int),
                None => return Err("Codegen: `pre` of a non-model variable"),
            }
        }
        // `sample(index, start, interval)` (the backend's 3-arg internal form,
        // index first): true exactly at the sample's firing times. The driver
        // raises `active[k]` for the firing sample before the discrete update, so
        // this reads that i32 flag. `start`/`interval` are handled by `initSample`
        // and the driver, not evaluated here.
        // delay(index, e, d, delayMax): `e` at `time - d` from buffer `index`.
        // In a for-loop the index depends on the iterators.
        // `delayImpl(data, threadData, index, e, d, delayMax)` in a C model.
        "delay" => {
            need_args(&argv, 4, name)?;
            ctx.sim()?;
            ctx.emit(we::Instruction::LocalGet(0));
            ctx.emit_thread_data();
            let w = compile_exp(ctx, argv[0])?;
            coerce(ctx, w, WTy::I32);
            for a in &argv[1..4] {
                let w = compile_exp(ctx, a)?;
                coerce(ctx, w, WTy::F64);
            }
            ctx.emit(Op::CCall(Arc::new(CFn::runtime(
                "delayImpl",
                &[VTy::Ptr, VTy::Ptr, VTy::I32, VTy::F64, VTy::F64, VTy::F64],
                Some(VTy::F64),
            ))));
            Ok(SigTy::Real)
        }
        "$delayZeroCrossing" | "$spatialDistributionZeroCrossing" => {
            let spatial = name == "$spatialDistributionZeroCrossing";
            need_args(&argv, if spatial { 4 } else { 3 }, name)?;
            ctx.sim()?;
            ctx.emit(we::Instruction::LocalGet(0));
            ctx.emit_thread_data();
            for a in &argv[..2] {
                let w = compile_exp(ctx, a)?;
                coerce(ctx, w, WTy::I32);
            }
            let w = compile_exp(ctx, argv[2])?;
            coerce(ctx, w, WTy::F64);
            const P: VTy = VTy::Ptr;
            let f = if spatial {
                let w = compile_exp(ctx, argv[3])?;
                coerce(ctx, w, WTy::I32);
                CFn::runtime(
                    "spatialDistributionZeroCrossing",
                    &[P, P, VTy::I32, VTy::I32, VTy::F64, VTy::I32],
                    Some(VTy::F64),
                )
            } else {
                CFn::runtime(
                    "delayZeroCrossing",
                    &[P, P, VTy::I32, VTy::I32, VTy::F64],
                    Some(VTy::F64),
                )
            };
            ctx.emit(Op::CCall(Arc::new(f)));
            Ok(SigTy::Real)
        }
        // delayZeroCrossing(index, rindex, d): zeroCrossingsPre[rindex], sign-
        // flipped when a buffered event lies in the (time - d) window.
        // spatialDistributionZeroCrossing(index, rindex, x, positiveVelocity): flips
        // sign each time a stored discontinuity passes the operator's output edge,
        // holding `zeroCrossingsPre[rindex]` while there is none.
        // `terminal()` — C's `simulationInfo->terminal`, true only during the
        // run's final discrete update.
        "terminal" => {
            need_args(&argv, 0, name)?;
            let off = ctx.sim()?.terminal_off;
            let rel = ctx.emit_sim_base(off)?;
            ctx.emit(we::Instruction::I32Load(mem_arg(rel, 2)));
            Ok(SigTy::Bool)
        }
        // `initial()` — C's `simulationInfo->initial`, true for the whole
        // initialization phase.
        "initial" => {
            need_args(&argv, 0, name)?;
            let off = ctx.sim()?.initial_off;
            let rel = ctx.emit_sim_base(off)?;
            ctx.emit(we::Instruction::I32Load(mem_arg(rel, 2)));
            Ok(SigTy::Bool)
        }
        "sample" => {
            need_args(&argv, 3, name)?;
            // C's `samples[index - 1]`: the expression's index is 1-based into
            // the samples array, which the driver fills in `timeEvents` order.
            let DAE::Exp::ICONST { integer } = &**argv[0] else {
                let first = ctx.sim()?.sample_active_off;
                ctx.emit_sim_addr(first)?;
                let w = compile_exp(ctx, argv[0])?;
                coerce(ctx, w, WTy::I32);
                ctx.emit(we::Instruction::I32Const(1));
                ctx.emit(we::Instruction::I32Sub);
                ctx.emit(Op::PtrIndex(4));
                ctx.emit(we::Instruction::I32Load(mem_arg(0, 2)));
                return Ok(SigTy::Bool);
            };
            let n_samples = ctx.sim()?.n_samples;
            let k = u32::try_from(*integer - 1)
                .ok()
                .filter(|k| *k < n_samples)
                .ok_or_else(|| "Codegen: `sample` index out of range")?;
            let off = ctx.sim()?.sample_active_off + SimOff::from(k * 4);
            let rel = ctx.emit_sim_base(off)?;
            ctx.emit(we::Instruction::I32Load(mem_arg(rel, 2)));
            Ok(SigTy::Bool)
        }
        "interval" | "firstTick" if argv.len() <= 2 => {
            super::c_clocks::emit_sub_clock_builtin(ctx, &argv, name == "firstTick")
        }
        "$_clkfire" => {
            need_args(&argv, 1, name)?;
            let DAE::Exp::ICONST { integer } = &**argv[0] else {
                return Err("Codegen: `$_clkfire` index must be an integer literal");
            };
            ctx.emit(we::Instruction::LocalGet(0));
            ctx.emit_thread_data();
            ctx.emit(Op::CLong(*integer - 1));
            emit_sim_time(ctx)?;
            ctx.emit(Op::CCall(Arc::new(CFn::runtime_owned(
                "handleBaseClock",
                &[VTy::Ptr, VTy::Ptr, super::c_clocks::long_vty(), VTy::F64],
                Some(VTy::I32),
            ))));
            Ok(SigTy::Bool)
        }
        // `interval()` and `interval(clk)` alike read the active sub-clock, as C's
        // `daeExpCall` does: the backend already put the reference in that partition.
        "interval" if argv.len() <= 1 => {
            let off = {
                let s = ctx.sim()?;
                sub_clock_off(s, "interval")?
            };
            let rel = ctx.emit_sim_base(off + SimOff::from(clock_field::SUB_PREV_INTERVAL))?;
            ctx.emit(we::Instruction::F64Load(mem_arg(rel, 3)));
            Ok(SigTy::Real)
        }
        "firstTick" if argv.len() <= 1 => {
            let off = {
                let s = ctx.sim()?;
                sub_clock_off(s, "firstTick")?
            };
            let rel = ctx.emit_sim_base(off + SimOff::from(clock_field::SUB_COUNT))?;
            ctx.emit(we::Instruction::I32Load(mem_arg(rel, 2)));
            ctx.emit(we::Instruction::I32Const(1));
            ctx.emit(we::Instruction::I32Eq);
            Ok(SigTy::Bool)
        }
        // C's `crefPrefixPrevious`: the `$CLKPRE.x` variable the partition assigns.
        "previous" => {
            need_args(&argv, 1, name)?;
            let DAE::Exp::CREF { componentRef, .. } = &**argv[0] else {
                return Err("Codegen: `previous` expects a variable reference");
            };
            let prev = clkpre_cref(componentRef);
            match compile_sim_cref_read(ctx, &prev)? {
                Some(WTy::F64) => Ok(SigTy::Real),
                Some(WTy::I32) => Ok(SigTy::Int),
                None => return Err("Codegen: `previous` of a non-model variable"),
            }
        }
        // C's `handleBaseClock(data, threadData, i-1, time)`. The timer list is on
        // the driver's side of the wasm boundary, so raise the clock's flag instead
        // and let the driver fire it when the model call returns.
        // `hold(e)` / `sample(e, clk)` after partitioning: just `e` here.
        "$getPart" => {
            need_args(&argv, 1, name)?;
            let w = compile_exp(ctx, argv[0])?;
            Ok(exp_sigty(argv[0]).unwrap_or(if w == WTy::F64 { SigTy::Real } else { SigTy::Int }))
        }
        // der(cref): an explicit derivative left in an equation. Read the
        // derivative variable's slot ($DER.<cref>), as the C target does.
        "der" => {
            need_args(&argv, 1, name)?;
            let DAE::Exp::CREF { componentRef, .. } = &**argv[0] else {
                return Err("Codegen: der() of a non-reference expression not supported");
            };
            let dcref = der_cref(componentRef);
            match compile_sim_cref_read(ctx, &dcref)? {
                Some(_) => Ok(SigTy::Real),
                None => return Err("Codegen: der() is only supported in simulation mode"),
            }
        }
        other => match declined_external_reason(other) {
            Some(why) => {
                crate::Codegen::record_error(format!("Codegen: external function not lowered: {other} ({why})"));
                Err("Codegen: external function not lowered")
            }
            None => {
                crate::Codegen::record_error(format!("Codegen: builtin function not yet supported: {other}"));
                note_decline(|| other.to_string());
                Err("Codegen: builtin function not yet supported")
            }
        },
    }
}

/// The value of a constant integer expression, e.g. a delay index `2 + 3` of an
/// unrolled for-loop.
pub(crate) fn fold_int(e: &metamodelica::Ref<DAE::Exp>) -> Option<i32> {
    if let DAE::Exp::ICONST { integer } = &**e {
        return Some(*integer);
    }
    let (s, _) = openmodelica_frontend_base::ExpressionSimplify::simplify1(e.clone()).ok()?;
    match &*s {
        DAE::Exp::ICONST { integer } => Some(*integer),
        _ => None,
    }
}
