//! Function calls.

use super::prelude::*;

/// The statistics of the sub-clock that a call of `interval()` or `firstTick()` reads.
fn sub_clock_stats(args: &List<Ref<E>>) -> String {
    match U::clock_of_call(args.iter()) {
        Some((base, sub)) => cat!(
            "data->simulationInfo->baseClocks[",
            base,
            "].subClocks[",
            sub,
            "].stats"
        ),
        None => "data->simulationInfo->baseClocks[baseClockIndex].subClocks[subClockIndex].stats".to_string(),
    }
}

pub(crate) fn dae_exp_call(call: &Ref<E>, ctx: &Context, pre: &mut W, d: &mut Decls) -> Result<String> {
    match &**call {
        E::CALL { path, expLst, .. }
            if let Path::IDENT { name } = &**path
                && name == "smooth"
                && let Some([e1, e2]) = elems(expLst) =>
        {
            dae_exp(e1, ctx, pre, d)?;
            dae_exp(e2, ctx, pre, d)
        }
        E::CALL { path, expLst, attr }
            if let Path::IDENT { name } = &**path
                && name == "homotopy"
                && let Some([actual, simplified]) = elems(expLst)
                && let T::T_REAL { .. } = &*attr.ty =>
        {
            if let Context::FUNCTION_CONTEXT { .. } = ctx {
                dae_exp(actual, ctx, pre, d)
            } else if flag(&Flags::HOMOTOPY_IN_RESIDUALS)? {
                dae_exp_homotopy_lambda(actual, simplified, ctx, pre, d)
            } else {
                let e_actual = dae_exp(actual, ctx, pre, d)?;
                let e_simplified = dae_exp(simplified, ctx, pre, d)?;
                Ok(cat!("homotopy(", &e_actual, ", ", &e_simplified, ")"))
            }
        }
        E::CALL { path, expLst, .. }
            if let Path::IDENT { name } = &**path
                && name == "der"
                && let Some([x]) = elems(expLst)
                && let E::CREF { componentRef, .. } = &**x =>
        {
            Ok(cref(&CR::crefPrefixDer(componentRef.clone()), "")?.into_owned())
        }
        E::CALL { path, expLst, .. }
            if let Path::IDENT { name } = &**path
                && name == "der"
                && let Some([exp]) = elems(expLst) =>
        {
            error(&cat!("Code generation does not support der(", exp_str(exp)?, ")"))
        }
        E::CALL { path, expLst, .. }
            if let Path::IDENT { name } = &**path
                && name == "pre"
                && let Some([arg]) = elems(expLst) =>
        {
            dae_exp_call_pre(arg, ctx, pre, d)
        }
        E::CALL { path, expLst, .. }
            if let Path::IDENT { name } = &**path
                && name == "interval" =>
        {
            Ok(cat!(sub_clock_stats(expLst), ".previousInterval"))
        }
        E::CALL { path, expLst, .. }
            if let Path::IDENT { name } = &**path
                && name == "previous"
                && let Some([x]) = elems(expLst)
                && let E::CREF { componentRef, .. } = &**x =>
        {
            Ok(cref(&CR::crefPrefixPrevious(componentRef.clone()), "")?.into_owned())
        }
        E::CALL { path, expLst, .. }
            if let Path::IDENT { name } = &**path
                && name == "firstTick" =>
        {
            Ok(cat!("(", sub_clock_stats(expLst), ".count == 1)"))
        }
        E::CALL { path, expLst, .. }
            if let Path::IDENT { name } = &**path
                && name == "$_clkfire"
                && let Some([x]) = elems(expLst)
                && let E::ICONST { integer } = &**x =>
        {
            Ok(cat!(
                "handleBaseClock(data, threadData, ",
                *integer - 1,
                ", data->localData[0]->timeValue)"
            ))
        }
        E::CALL { path, expLst, .. }
            if let Path::IDENT { name } = &**path
                && name == "$_signNoNull"
                && let Some([e1]) = elems(expLst) =>
        {
            let var1 = dae_exp(e1, ctx, pre, d)?;
            Ok(cat!("(", &var1, " >= 0.0 ? 1.0:-1.0)"))
        }
        E::CALL { path, expLst, .. }
            if let Path::IDENT { name } = &**path
                && name == "$_round"
                && let Some([e1]) = elems(expLst) =>
        {
            let var1 = dae_exp(e1, ctx, pre, d)?;
            Ok(cat!("((modelica_integer)round((modelica_real)(", &var1, ")))"))
        }
        E::CALL { path, expLst, .. }
            if let Path::IDENT { name } = &**path
                && name == "edge"
                && let Some([x]) = elems(expLst)
                && let E::CREF { componentRef, .. } = &**x =>
        {
            Ok(cat!(
                "(",
                cref(componentRef, "")?,
                " && !",
                cref_pre(componentRef)?,
                ")"
            ))
        }
        E::CALL { path, expLst, .. }
            if let Path::IDENT { name } = &**path
                && name == "edge"
                && let Some([x]) = elems(expLst)
                && let E::LUNARY { exp, .. } = &**x
                && let E::CREF { componentRef, .. } = &**exp =>
        {
            Ok(cat!(
                "(!",
                cref(componentRef, "")?,
                " && ",
                cref_pre(componentRef)?,
                ")"
            ))
        }
        E::CALL { path, expLst, .. }
            if let Path::IDENT { name } = &**path
                && name == "edge"
                && let Some([exp]) = elems(expLst) =>
        {
            error(&cat!("Code generation does not support edge(", exp_str(exp)?, ")"))
        }
        E::CALL { path, expLst, .. }
            if let Path::IDENT { name } = &**path
                && name == "change"
                && let Some([x]) = elems(expLst)
                && let E::CREF { componentRef, .. } = &**x =>
        {
            Ok(cat!("(", cref(componentRef, "")?, " != ", cref_pre(componentRef)?, ")"))
        }
        E::CALL { path, expLst, .. }
            if let Path::IDENT { name } = &**path
                && name == "change"
                && let Some([exp]) = elems(expLst) =>
        {
            error(&cat!("Code generation does not support change(", exp_str(exp)?, ")"))
        }
        E::CALL { path, expLst, .. }
            if let Path::IDENT { name } = &**path
                && name == "cardinality"
                && let Some([exp]) = elems(expLst) =>
        {
            error(&cat!(
                "Code generation does not support cardinality(",
                exp_str(exp)?,
                "). It should have been handled somewhere else in the compiler."
            ))
        }
        E::CALL { path, expLst, .. }
            if let Path::IDENT { name } = &**path
                && name == "print"
                && let Some([e1]) = elems(expLst) =>
        {
            let var1 = dae_exp(e1, ctx, pre, d)?;
            Ok(cat!("fputs(omc_string_data(", &var1, "),stdout)"))
        }
        E::CALL { path, attr, expLst }
            if let Path::IDENT { name } = &**path
                && name == "max"
                && let T::T_REAL { .. } = &*attr.ty
                && let Some([e1, e2]) = elems(expLst) =>
        {
            let var1 = dae_exp(e1, ctx, pre, d)?;
            let var2 = dae_exp(e2, ctx, pre, d)?;
            Ok(cat!("fmax(", &var1, ",", &var2, ")"))
        }
        E::CALL { path, expLst, .. }
            if let Path::IDENT { name } = &**path
                && name == "max"
                && let Some([e1, e2]) = elems(expLst) =>
        {
            let var1 = dae_exp(e1, ctx, pre, d)?;
            let var2 = dae_exp(e2, ctx, pre, d)?;
            Ok(cat!(
                "modelica_integer_max((modelica_integer)(",
                &var1,
                "),(modelica_integer)(",
                &var2,
                "))"
            ))
        }
        E::CALL { path, attr, expLst }
            if let Path::IDENT { name } = &**path
                && name == "sum"
                && let Some([e]) = elems(expLst) =>
        {
            let arr = dae_exp(e, ctx, pre, d)?;
            let ty_str = exp_type_array(&attr.ty)?;
            Ok(cat!("sum_", &ty_str, "(", &arr, ")"))
        }
        E::CALL { path, attr, expLst }
            if let Path::IDENT { name } = &**path
                && name == "product"
                && let Some([e]) = elems(expLst) =>
        {
            let arr = dae_exp(e, ctx, pre, d)?;
            let ty_str = exp_type_array(&attr.ty)?;
            Ok(cat!("product_", &ty_str, "(", &arr, ")"))
        }
        E::CALL { path, attr, expLst }
            if let Path::IDENT { name } = &**path
                && name == "min"
                && let T::T_REAL { .. } = &*attr.ty
                && let Some([e1, e2]) = elems(expLst) =>
        {
            let var1 = dae_exp(e1, ctx, pre, d)?;
            let var2 = dae_exp(e2, ctx, pre, d)?;
            Ok(cat!("fmin(", &var1, ",", &var2, ")"))
        }
        E::CALL { path, expLst, .. }
            if let Path::IDENT { name } = &**path
                && name == "min"
                && let Some([e1, e2]) = elems(expLst) =>
        {
            let var1 = dae_exp(e1, ctx, pre, d)?;
            let var2 = dae_exp(e2, ctx, pre, d)?;
            Ok(cat!(
                "modelica_integer_min((modelica_integer)(",
                &var1,
                "),(modelica_integer)(",
                &var2,
                "))"
            ))
        }
        E::CALL { path, expLst, attr }
            if let Path::IDENT { name } = &**path
                && name == "abs"
                && let Some([e1]) = elems(expLst)
                && let T::T_INTEGER { .. } = &*attr.ty =>
        {
            let var1 = dae_exp(e1, ctx, pre, d)?;
            Ok(cat!("labs(", &var1, ")"))
        }
        E::CALL { path, expLst, .. }
            if let Path::IDENT { name } = &**path
                && name == "abs"
                && let Some([e1]) = elems(expLst) =>
        {
            let var1 = dae_exp(e1, ctx, pre, d)?;
            Ok(cat!("fabs(", &var1, ")"))
        }
        E::CALL { path, expLst, attr: _ }
            if let Path::IDENT { name } = &**path
                && name == "sqrt"
                && let Some([e1]) = elems(expLst) =>
        {
            let arg_str = dae_exp(e1, ctx, pre, d)?;
            if Expression::isPositiveOrZero(e1.clone())? {
                Ok(cat!("sqrt(", &arg_str, ")"))
            } else {
                let tmp = temp_decl(&exp_type_from_exp_modelica(e1)?, d)?;
                let cstr = exp_str(e1)?;
                wr!(pre;
                    &tmp, " = ", &arg_str, ";\n",
                    @assert_common_var(
                        &cat!(&tmp, " >= 0.0"),
                        &cat!(
                            "\"Model error: Argument of sqrt(", Util::escapeModelicaStringToCString(cstr.clone()),
                            ") was %g should be >= 0\", ", &tmp
                        ),
                        ctx, &Absyn::dummyInfo
                    )
                );
                Ok(cat!("sqrt(", &tmp, ")"))
            }
        }
        E::CALL { path, expLst, attr: _ }
            if let Path::IDENT { name } = &**path
                && name == "nthRoot"
                && let Some([e1, e2]) = elems(expLst) =>
        {
            let v = dae_exp(e1, ctx, pre, d)?;
            let n = dae_exp(e2, ctx, pre, d)?;
            let vtmp = temp_decl(&exp_type_from_exp_modelica(e1)?, d)?;
            let ntmp = temp_decl(&exp_type_from_exp_modelica(e2)?, d)?;
            let vstr = exp_str(e1)?;
            let nstr = exp_str(e2)?;
            wr!(pre;
                &vtmp, " = ", &v, ";\n",
                &ntmp, " = ", &n, ";\n",
                @assert_common_var(
                    &cat!(&ntmp, " > 0.0"),
                    &cat!(
                        "\"Model error: Second argument of nthRoot(",
                        Util::escapeModelicaStringToCString(vstr.clone()), ", ",
                        Util::escapeModelicaStringToCString(nstr.clone()), ") must be > 0, got %d\", ", &ntmp
                    ),
                    ctx, &Absyn::dummyInfo
                ),
                SNL,
                @assert_common_var(
                    &cat!("modelica_integer_mod(", &ntmp, ", 2) != 0 || ", &vtmp, " >= 0.0"),
                    &cat!(
                        "\"Model error: First argument of nthRoot(",
                        Util::escapeModelicaStringToCString(vstr.clone()), ", ",
                        Util::escapeModelicaStringToCString(nstr.clone()),
                        ") must be >= 0 if the second is even, got %g\", ", &vtmp
                    ),
                    ctx, &Absyn::dummyInfo
                )
            );
            Ok(cat!("copysign(pow(fabs(", &vtmp, "), 1.0/", &ntmp, "), ", &vtmp, ")"))
        }
        E::CALL { path, expLst, attr: _ }
            if let Path::IDENT { name } = &**path
                && name == "log"
                && let Some([e1]) = elems(expLst) =>
        {
            let arg_str = dae_exp(e1, ctx, pre, d)?;
            let tmp = temp_decl(&exp_type_from_exp_modelica(e1)?, d)?;
            let cstr = exp_str(e1)?;
            wr!(pre;
                &tmp, " = ", &arg_str, ";\n",
                @assert_common_var(
                    &cat!(&tmp, " > 0.0"),
                    &cat!(
                        "\"Model error: Argument of log(", Util::escapeModelicaStringToCString(cstr.clone()),
                        ") was %g should be > 0\", ", &tmp
                    ),
                    ctx, &Absyn::dummyInfo
                )
            );
            Ok(cat!("log(", &tmp, ")"))
        }
        E::CALL { path, expLst, attr: _ }
            if let Path::IDENT { name } = &**path
                && name == "log10"
                && let Some([e1]) = elems(expLst) =>
        {
            let arg_str = dae_exp(e1, ctx, pre, d)?;
            let tmp = temp_decl(&exp_type_from_exp_modelica(e1)?, d)?;
            let cstr = exp_str(e1)?;
            wr!(pre;
                &tmp, " = ", &arg_str, ";\n",
                @assert_common_var(
                    &cat!(&tmp, " > 0.0"),
                    &cat!(
                        "\"Model error: Argument of log10(", Util::escapeModelicaStringToCString(cstr.clone()),
                        ") was %g should be > 0\", ", &tmp
                    ),
                    ctx, &Absyn::dummyInfo
                )
            );
            Ok(cat!("log10(", &tmp, ")"))
        }
        E::CALL { path, expLst, attr: _ }
            if let Path::IDENT { name } = &**path
                && name == "acos"
                && let Some([e1]) = elems(expLst) =>
        {
            let arg_str = dae_exp(e1, ctx, pre, d)?;
            let tmp = temp_decl("modelica_real", d)?;
            let cstr = exp_str(call)?;
            wr!(pre;
                &tmp, " = ", &arg_str, ";\n",
                @assert_common_var(
                    &cat!(&tmp, " >= -1.0 && ", &tmp, " <= 1.0"),
                    &cat!(
                        "\"Model error: Argument of ", Util::escapeModelicaStringToCString(cstr.clone()),
                        " outside the domain -1.0 <= %g <= 1.0\", ", &tmp
                    ),
                    ctx, &Absyn::dummyInfo
                )
            );
            Ok(cat!("acos(", &tmp, ")"))
        }
        E::CALL { path, expLst, attr: _ }
            if let Path::IDENT { name } = &**path
                && name == "asin"
                && let Some([e1]) = elems(expLst) =>
        {
            let arg_str = dae_exp(e1, ctx, pre, d)?;
            let tmp = temp_decl("modelica_real", d)?;
            let cstr = exp_str(call)?;
            wr!(pre;
                &tmp, " = ", &arg_str, ";\n",
                @assert_common_var(
                    &cat!(&tmp, " >= -1.0 && ", &tmp, " <= 1.0"),
                    &cat!(
                        "\"Model error: Argument of ", Util::escapeModelicaStringToCString(cstr.clone()),
                        " outside the domain -1.0 <= %g <= 1.0\", ", &tmp
                    ),
                    ctx, &Absyn::dummyInfo
                )
            );
            Ok(cat!("asin(", &tmp, ")"))
        }
        E::CALL { path, expLst, attr }
            if let Path::IDENT { name } = &**path
                && name == "mod"
                && let Some([e1, e2, index]) = elems(expLst) =>
        {
            let var1 = dae_exp(e1, ctx, pre, d)?;
            let var2 = dae_exp(e2, ctx, pre, d)?;
            let const_index = dae_exp(index, ctx, pre, d)?;
            if let Context::ZEROCROSSINGS_CONTEXT { .. } = ctx {
                Ok(cat!(exp_type_modelica(&attr.ty)?, "_mod(", &var1, ", ", &var2, ")"))
            } else {
                Ok(cat!(
                    "_event_mod_",
                    exp_type_short(&attr.ty)?,
                    "(",
                    &var1,
                    ", ",
                    &var2,
                    ", ",
                    &const_index,
                    ", data, threadData)"
                ))
            }
        }
        E::CALL { path, expLst, attr }
            if let Path::IDENT { name } = &**path
                && name == "div"
                && let Some([e1, e2, index]) = elems(expLst) =>
        {
            let var1 = dae_exp(e1, ctx, pre, d)?;
            let var2 = dae_exp(e2, ctx, pre, d)?;
            let const_index = dae_exp(index, ctx, pre, d)?;
            if let Context::ZEROCROSSINGS_CONTEXT { .. } = ctx {
                if let T::T_INTEGER { .. } = &*attr.ty {
                    Ok(cat!("modelica_div_integer(", &var1, ",", &var2, ").quot"))
                } else {
                    Ok(cat!("trunc((", &var1, ") / (", &var2, "))"))
                }
            } else {
                Ok(cat!(
                    "_event_div_",
                    exp_type_short(&attr.ty)?,
                    "(",
                    &var1,
                    ", ",
                    &var2,
                    ", ",
                    &const_index,
                    ", data, threadData)"
                ))
            }
        }
        E::CALL { path, expLst, .. }
            if let Path::IDENT { name } = &**path
                && name == "integer"
                && let Some([in_exp, index]) = elems(expLst) =>
        {
            let exp = dae_exp(in_exp, ctx, pre, d)?;
            let const_index = dae_exp(index, ctx, pre, d)?;
            if let Context::ZEROCROSSINGS_CONTEXT { .. } = ctx {
                Ok(cat!("modelica_integer_from_real(floor(", &exp, "))"))
            } else {
                Ok(cat!("(_event_integer(", &exp, ", ", &const_index, ", data))"))
            }
        }
        E::CALL { path, expLst, attr }
            if let Path::IDENT { name } = &**path
                && name == "floor"
                && let Some([in_exp, index]) = elems(expLst) =>
        {
            let exp = dae_exp(in_exp, ctx, pre, d)?;
            let const_index = dae_exp(index, ctx, pre, d)?;
            if let Context::ZEROCROSSINGS_CONTEXT { .. } = ctx {
                Ok(cat!("((", exp_type_modelica(&attr.ty)?, ")floor(", &exp, "))"))
            } else {
                Ok(cat!(
                    "((",
                    exp_type_modelica(&attr.ty)?,
                    ")_event_floor(",
                    &exp,
                    ", ",
                    &const_index,
                    ", data))"
                ))
            }
        }
        E::CALL { path, expLst, attr }
            if let Path::IDENT { name } = &**path
                && name == "ceil"
                && let Some([in_exp, index]) = elems(expLst) =>
        {
            let exp = dae_exp(in_exp, ctx, pre, d)?;
            let const_index = dae_exp(index, ctx, pre, d)?;
            if let Context::ZEROCROSSINGS_CONTEXT { .. } = ctx {
                Ok(cat!("((", exp_type_modelica(&attr.ty)?, ")ceil(", &exp, "))"))
            } else {
                Ok(cat!(
                    "((",
                    exp_type_modelica(&attr.ty)?,
                    ")_event_ceil(",
                    &exp,
                    ", ",
                    &const_index,
                    ", data))"
                ))
            }
        }
        E::CALL { path, expLst, .. }
            if let Path::IDENT { name } = &**path
                && name == "integer"
                && let Some([in_exp]) = elems(expLst) =>
        {
            let exp = dae_exp(in_exp, ctx, pre, d)?;
            if F::isParallelFunctionContext(ctx) {
                Ok(cat!("((modelica_integer)floor(", &exp, "))"))
            } else {
                Ok(cat!("modelica_integer_from_real(floor(", &exp, "))"))
            }
        }
        E::CALL { path, expLst, attr }
            if let Path::IDENT { name } = &**path
                && name == "mod"
                && let Some([e1, e2]) = elems(expLst) =>
        {
            let tp_str = exp_type_modelica(&attr.ty)?;
            let var1 = dae_exp(e1, ctx, pre, d)?;
            let var2 = dae_exp(e2, ctx, pre, d)?;
            let tvar = checked_divisor(&var2, &tp_str, &exp_str(call)?, ctx, pre, d)?;
            Ok(cat!(&tp_str, "_mod(", &var1, ", ", &tvar, ")"))
        }
        E::CALL { path, expLst, .. }
            if let Path::IDENT { name } = &**path
                && name == "mod"
                && let Some([e1, e2]) = elems(expLst) =>
        {
            let var1 = dae_exp(e1, ctx, pre, d)?;
            let var2 = dae_exp(e2, ctx, pre, d)?;
            let tvar = checked_divisor(&var2, "modelica_real", &exp_str(call)?, ctx, pre, d)?;
            Ok(cat!(
                "((",
                &var1,
                ") - floor((",
                &var1,
                ") / (",
                &tvar,
                ")) * (",
                &tvar,
                "))"
            ))
        }
        E::CALL { path, expLst, attr }
            if let Path::IDENT { name } = &**path
                && name == "div"
                && let Some([e1, e2]) = elems(expLst)
                && let T::T_INTEGER { .. } = &*attr.ty =>
        {
            let var1 = dae_exp(e1, ctx, pre, d)?;
            let var2 = dae_exp(e2, ctx, pre, d)?;
            let literal = if let E::ICONST { integer } = &**e2 {
                if *integer != 0 { var2.clone() } else { String::new() }
            } else {
                String::new()
            };
            let tvar = if !literal.is_empty() {
                literal.clone()
            } else {
                checked_divisor(&var2, "modelica_integer", &exp_str(call)?, ctx, pre, d)?
            };
            if F::isParallelFunctionContext(ctx) {
                Ok(cat!("(modelica_integer)((", &var1, ") / ", &tvar, ")"))
            } else {
                Ok(cat!("modelica_div_integer(", &var1, ",", &tvar, ").quot"))
            }
        }
        E::CALL { path, expLst, .. }
            if let Path::IDENT { name } = &**path
                && name == "div"
                && let Some([e1, e2]) = elems(expLst) =>
        {
            let var1 = dae_exp(e1, ctx, pre, d)?;
            let var2 = dae_exp(e2, ctx, pre, d)?;
            let tvar = checked_divisor(&var2, "modelica_real", &exp_str(call)?, ctx, pre, d)?;
            Ok(cat!("trunc((", &var1, ") / (", &tvar, "))"))
        }
        E::CALL { path, expLst, attr }
            if let Path::IDENT { name } = &**path
                && name == "mod"
                && let Some([e1, e2]) = elems(expLst) =>
        {
            let var1 = dae_exp(e1, ctx, pre, d)?;
            let var2 = dae_exp(e2, ctx, pre, d)?;
            Ok(cat!(
                "modelica_mod_",
                exp_type_short(&attr.ty)?,
                "(",
                &var1,
                ",",
                &var2,
                ")"
            ))
        }
        E::CALL { path, attr, expLst }
            if let Path::IDENT { name } = &**path
                && name == "max"
                && let Some([array]) = elems(expLst) =>
        {
            let exp_var = dae_exp(array, ctx, pre, d)?;
            let arr_tp_str = exp_type_array(&attr.ty)?;
            let tvar = temp_decl(&exp_type_modelica(&attr.ty)?, d)?;
            wr!(pre; &tvar, " = max_", &arr_tp_str, "(", &exp_var, ");\n");
            Ok(tvar)
        }
        E::CALL { path, expLst, .. }
            if let Path::IDENT { name } = &**path
                && name == "argmin"
                && let Some([array]) = elems(expLst) =>
        {
            let exp_var = dae_exp(array, ctx, pre, d)?;
            let tvar = temp_decl("modelica_integer", d)?;
            wr!(pre; &tvar, " = argmin_real_array(", &exp_var, ");\n");
            Ok(tvar)
        }
        E::CALL { path, expLst, .. }
            if let Path::IDENT { name } = &**path
                && name == "argmax"
                && let Some([array]) = elems(expLst) =>
        {
            let exp_var = dae_exp(array, ctx, pre, d)?;
            let tvar = temp_decl("modelica_integer", d)?;
            wr!(pre; &tvar, " = argmax_real_array(", &exp_var, ");\n");
            Ok(tvar)
        }
        E::CALL { path, attr, expLst }
            if let Path::IDENT { name } = &**path
                && name == "min"
                && let Some([array]) = elems(expLst) =>
        {
            let exp_var = dae_exp(array, ctx, pre, d)?;
            let arr_tp_str = exp_type_array(&attr.ty)?;
            let tvar = temp_decl(&exp_type_modelica(&attr.ty)?, d)?;
            wr!(pre; &tvar, " = min_", &arr_tp_str, "(", &exp_var, ");\n");
            Ok(tvar)
        }
        E::CALL { path, expLst, attr }
            if let Path::IDENT { name } = &**path
                && name == "fill"
                && let ListNode::Cons { head: val, tail: dims } = &**expLst =>
        {
            let val_exp = dae_exp_as_l_value(val, ctx, pre, d)?;
            let dims_exp = join(dims.iter(), ", ", |dim| dae_exp(dim, ctx, pre, d))?;
            let ty_str = exp_type_array(&attr.ty)?;
            let tvar = temp_decl(&ty_str, d)?;
            wr!(pre;
                @rc_release_before(&ty_str, &tvar), "fill_alloc_", &ty_str, "(&", &tvar, ", ", &val_exp, ", ",
                dims.len(), ", ", &dims_exp, ");\n"
            );
            Ok(tvar)
        }
        E::CALL { path, expLst, attr }
            if let Path::IDENT { name } = &**path
                && name == "vector"
                && let Some([exp]) = elems(expLst) =>
        {
            let tvarc = temp_decl("modelica_integer", d)?;
            let tvardata = temp_decl("void *", d)?;
            let n_elts = temp_decl("modelica_integer", d)?;
            let val = dae_exp_as_l_value(exp, ctx, pre, d)?;
            let sz_elt = cat!("sizeof(", exp_type_modelica(&attr.ty)?, ")");
            let dims = text(|w| {
                w.try_iter_empty(
                    Types::getDimensionSizes(&Expression::r#typeof(exp.clone())?)?
                        .iter()
                        .zip(1..),
                    None,
                    |w, (sz, ix)| {
                        match *sz {
                            0 => {
                                wr!(w;
                                    "if (size_of_dimension_base_array(", &val, ", ", ix, ")>1) ", &tvarc, "++;\n"
                                );
                            }
                            1 => {}
                            _ => {
                                wr!(w; &tvarc, "++;\n");
                            }
                        }
                        Ok(())
                    },
                )
            })?;
            let ty_str = exp_type_array(&attr.ty)?;
            let tvar = temp_decl(&ty_str, d)?;
            wr!(pre;
                in 2 { &tvarc, "=0;\n" },
                &dims, "if (", &tvarc, " > 1) {\n",
                in 2 {
                    "raiseStreamPrint(threadData, \"Called vector with >1 dimensions with size >1: ",
                    Util::escapeModelicaStringToCString(exp_str(exp)?), "\");\n"
                },
                "}\n",
                &n_elts, " = base_array_nr_of_elements(", &val, ");\n",
                &tvardata, " = omc_alloc_interface.malloc(", &sz_elt, "*", &n_elts, ");\n"
                "memcpy(", &tvardata, ", ", &val, ".data, ", &sz_elt, "*", &n_elts, ");\n"
                "simple_alloc_1d_base_array(&", &tvar, ", ", &n_elts, ", ", &tvardata, ");"
            );
            Ok(tvar)
        }
        E::CALL { path, expLst, attr }
            if let Path::IDENT { name } = &**path
                && name == "matrix"
                && let Some([exp]) = elems(expLst) =>
        {
            let val = dae_exp_as_l_value(exp, ctx, pre, d)?;
            let dim = temp_decl("int", d)?;
            let n_elts = temp_decl("modelica_integer", d)?;
            let tvardata = temp_decl("void *", d)?;
            let sz_elt = cat!("sizeof(", exp_type_modelica(&attr.ty)?, ")");
            let ty_str = exp_type_array(&attr.ty)?;
            let tvar = temp_decl(&ty_str, d)?;
            wr!(pre;
                "for (", &dim, " = 3; ", &dim, " <= ", &val, ".ndims; ", &dim, "++) {\n",
                in 2 {
                    "if (size_of_dimension_base_array(", &val, ", ", &dim, ") != 1) {\n",
                    in 2 {
                        "raiseStreamPrint(threadData, \"Invalid dimension %d of argument to matrix, expected "
                        "dimension size 1 but got %d.\", ",
                        &dim, ", (int) size_of_dimension_base_array(", &val, ", ", &dim, "));\n"
                        "break;\n"
                    },
                    "}\n"
                },
                "}\n",
                &n_elts, " = base_array_nr_of_elements(", &val, ");\n",
                &tvardata, " = omc_alloc_interface.malloc(", &sz_elt, "*", &n_elts, ");\n"
                "memcpy(", &tvardata, ", ", &val, ".data, ", &sz_elt, "*", &n_elts, ");\n",
                @rc_release_before(&ty_str, &tvar), "simple_alloc_2d_base_array(&", &tvar,
                ", size_of_dimension_base_array(", &val, ", 1), size_of_dimension_base_array(", &val, ", 2), ",
                &tvardata, ");\n"
            );
            Ok(tvar)
        }
        E::CALL { path, expLst, attr }
            if let Path::IDENT { name } = &**path
                && name == "cat"
                && let ListNode::Cons {
                    head: dim,
                    tail: arrays,
                } = &**expLst =>
        {
            let dim_exp = dae_exp(dim, ctx, pre, d)?;
            let arrays_exp = join(arrays.iter(), ", &", |array| dae_exp_as_l_value(array, ctx, pre, d))?;
            let ty_str = exp_type_array(&attr.ty)?;
            let tvar = temp_decl(&ty_str, d)?;
            wr!(pre;
                @rc_release_before(&ty_str, &tvar), "cat_alloc_", &ty_str, "(", &dim_exp, ", &", &tvar, ", ",
                arrays.len(), ", &", &arrays_exp, ");\n",
                @error_check(ctx)
            );
            Ok(tvar)
        }
        E::CALL { path, expLst, .. }
            if let Path::IDENT { name } = &**path
                && name == "promote"
                && let Some([a, n]) = elems(expLst) =>
        {
            let var1 = dae_exp_as_l_value(a, ctx, pre, d)?;
            let var2 = dae_exp(n, ctx, pre, d)?;
            let arr_tp_str = exp_type_from_exp_array(a)?;
            let tvar = temp_decl(&arr_tp_str, d)?;
            wr!(pre;
                @rc_release_before(&arr_tp_str, &tvar), "promote_alloc_", &arr_tp_str, "(&", &var1, ", ", &var2,
                " - ndims_base_array(&", &var1, "), &", &tvar, ");\n"
            );
            Ok(tvar)
        }
        E::CALL { path, expLst, .. }
            if let Path::IDENT { name } = &**path
                && name == "transpose"
                && let Some([a]) = elems(expLst) =>
        {
            let var1 = dae_exp_as_l_value(a, ctx, pre, d)?;
            let arr_tp_str = exp_type_from_exp_array(a)?;
            let tvar = temp_decl(&arr_tp_str, d)?;
            wr!(pre;
                @rc_release_before(&arr_tp_str, &tvar), "transpose_alloc_", &arr_tp_str, "(&", &var1, ", &", &tvar,
                ");\n"
            );
            Ok(tvar)
        }
        E::CALL { path, expLst, .. }
            if let Path::IDENT { name } = &**path
                && name == "symmetric"
                && let Some([a]) = elems(expLst) =>
        {
            let var1 = dae_exp_as_l_value(a, ctx, pre, d)?;
            let arr_tp_str = exp_type_from_exp_array(a)?;
            let tvar = temp_decl(&arr_tp_str, d)?;
            wr!(pre;
                @rc_release_before(&arr_tp_str, &tvar), "symmetric_alloc_", &arr_tp_str, "(&", &var1, ", &", &tvar,
                ");\n"
            );
            Ok(tvar)
        }
        E::CALL { path, expLst, .. }
            if let Path::IDENT { name } = &**path
                && name == "skew"
                && let Some([a]) = elems(expLst) =>
        {
            let var1 = dae_exp_as_l_value(a, ctx, pre, d)?;
            let arr_tp_str = exp_type_from_exp_array(a)?;
            let tvar = temp_decl(&arr_tp_str, d)?;
            wr!(pre;
                @rc_release_before(&arr_tp_str, &tvar), "skew_", &arr_tp_str, "(&", &var1, ", &", &tvar, ");\n"
            );
            Ok(tvar)
        }
        E::CALL { path, expLst, .. }
            if let Path::IDENT { name } = &**path
                && name == "cross"
                && let Some([v1, v2]) = elems(expLst) =>
        {
            let var1 = dae_exp_as_l_value(v1, ctx, pre, d)?;
            let var2 = dae_exp_as_l_value(v2, ctx, pre, d)?;
            let arr_tp_str = exp_type_from_exp_array(v1)?;
            let tvar = temp_decl(&arr_tp_str, d)?;
            wr!(pre;
                @rc_release_before(&arr_tp_str, &tvar), "cross_alloc_", &arr_tp_str, "(&", &var1, ", &", &var2,
                ", &", &tvar, ");\n"
            );
            Ok(tvar)
        }
        E::CALL { path, expLst, attr }
            if let Path::IDENT { name } = &**path
                && name == "identity"
                && let Some([a]) = elems(expLst) =>
        {
            let var1 = dae_exp_as_l_value(a, ctx, pre, d)?;
            let arr_tp_str = exp_type_array(&attr.ty)?;
            let tvar = temp_decl(&arr_tp_str, d)?;
            wr!(pre;
                @rc_release_before(&arr_tp_str, &tvar), "identity_alloc_", &arr_tp_str, "(", &var1, ", &", &tvar,
                ");\n"
            );
            Ok(tvar)
        }
        E::CALL { path, expLst, .. }
            if let Path::IDENT { name } = &**path
                && name == "diagonal"
                && let Some([a]) = elems(expLst) =>
        {
            let var1 = dae_exp_as_l_value(a, ctx, pre, d)?;
            let arr_tp_str = exp_type_from_exp_array(a)?;
            let tvar = temp_decl(&arr_tp_str, d)?;
            wr!(pre;
                @rc_release_before(&arr_tp_str, &tvar), "diagonal_alloc_", &arr_tp_str, "(&", &var1, ", &", &tvar,
                ");\n"
            );
            Ok(tvar)
        }
        E::CALL { path, expLst, .. }
            if let Path::IDENT { name } = &**path
                && name == "String"
                && let Some([s, format_]) = elems(expLst) =>
        {
            let tvar = temp_decl("modelica_string", d)?;
            let s_exp = dae_exp(s, ctx, pre, d)?;
            let format_exp = dae_exp(format_, ctx, pre, d)?;
            let type_str = exp_type_from_exp_modelica(s)?;
            wr!(pre;
                @rc_release_before("modelica_string", &tvar), &tvar, " = ", &type_str,
                "_to_modelica_string_format(", &s_exp, ", ", &format_exp, ");\n"
            );
            Ok(tvar)
        }
        E::CALL { path, expLst, .. }
            if let Path::IDENT { name } = &**path
                && name == "String"
                && let Some([s, minlen, leftjust]) = elems(expLst) =>
        {
            let tvar = temp_decl("modelica_string", d)?;
            let s_exp = dae_exp(s, ctx, pre, d)?;
            let minlen_exp = dae_exp(minlen, ctx, pre, d)?;
            let leftjust_exp = dae_exp(leftjust, ctx, pre, d)?;
            let enum_str = if let T::T_ENUMERATION { names, .. } = &*Expression::r#typeof(s.clone())? {
                let strs = join(names.iter(), ", ", |s| {
                    Ok(cat!("\"", Util::escapeModelicaStringToCString(s.clone()), "\""))
                })?;
                cat!(", ", temp_decl_array("const char*", &istr(names.len()), &strs, d.vars)?)
            } else {
                String::new()
            };
            let type_str: Str = if !enum_str.is_empty() {
                "enum".into()
            } else {
                exp_type_from_exp_modelica(s)?
            };
            match &*type_str {
                "modelica_real" => {
                    wr!(pre;
                        @rc_release_before("modelica_string", &tvar), &tvar, " = ", &type_str,
                        "_to_modelica_string(", &s_exp, ", ", &minlen_exp, ", ", &leftjust_exp, ", 6);\n"
                    );
                    Ok(tvar)
                }
                "modelica_string" => {
                    wr!(pre; "omc_string_store(&", &tvar, ", ", &s_exp, ");\n");
                    Ok(tvar)
                }
                _ => {
                    wr!(pre;
                        @rc_release_before("modelica_string", &tvar), &tvar, " = ", &type_str,
                        "_to_modelica_string(", &s_exp, &enum_str, ", ", &minlen_exp, ", ", &leftjust_exp, ");\n"
                    );
                    Ok(tvar)
                }
            }
        }
        E::CALL { path, expLst, .. }
            if let Path::IDENT { name } = &**path
                && name == "String"
                && let Some([s, signdig, minlen, leftjust]) = elems(expLst) =>
        {
            let tvar = temp_decl("modelica_string", d)?;
            let s_exp = dae_exp(s, ctx, pre, d)?;
            let minlen_exp = dae_exp(minlen, ctx, pre, d)?;
            let leftjust_exp = dae_exp(leftjust, ctx, pre, d)?;
            let signdig_exp = dae_exp(signdig, ctx, pre, d)?;
            wr!(pre;
                @rc_release_before("modelica_string", &tvar), &tvar, " = modelica_real_to_modelica_string(", &s_exp,
                ", ", &signdig_exp, ", ", &minlen_exp, ", ", &leftjust_exp, ");\n"
            );
            Ok(tvar)
        }
        E::CALL { path, expLst, .. }
            if let Path::IDENT { name } = &**path
                && name == "delay"
                && let Some([idx, e, d_, delay_max]) = elems(expLst) =>
        {
            let tvar = temp_decl("modelica_real", d)?;
            let index = dae_exp(idx, ctx, pre, d)?;
            let var1 = dae_exp(e, ctx, pre, d)?;
            let var2 = dae_exp(d_, ctx, pre, d)?;
            let var3 = dae_exp(delay_max, ctx, pre, d)?;
            wr!(pre;
                &tvar, " = delayImpl(data, threadData, ", &index, ", ", &var1, ", ", &var2, ", ", &var3, ");\n"
            );
            Ok(tvar)
        }
        E::CALL { path, expLst, .. }
            if let Path::IDENT { name } = &**path
                && name == "spatialDistribution"
                && let Some([x, _, _, pos_x, pos_velo]) = elems(expLst)
                && let E::ICONST { integer: index } = &**x =>
        {
            let tvar = temp_decl("modelica_real", d)?;
            let pos_x_t = dae_exp(pos_x, ctx, pre, d)?;
            let dir_t = dae_exp(pos_velo, ctx, pre, d)?;
            wr!(pre;
                &tvar, " = spatialDistribution(data, threadData, ", *index, ", ", &pos_x_t, ", ", &dir_t,
                ", NULL);\n"
            );
            Ok(tvar)
        }
        E::CALL { path, expLst, .. }
            if let Path::IDENT { name } = &**path
                && name == "Integer"
                && let Some([to_be_casted]) = elems(expLst) =>
        {
            let casted_var = dae_exp(to_be_casted, ctx, pre, d)?;
            Ok(cat!("((modelica_integer)(", &casted_var, "))"))
        }
        E::CALL { path, expLst, .. }
            if let Path::IDENT { name } = &**path
                && name == "noEvent"
                && let Some([e1]) = elems(expLst) =>
        {
            dae_exp(e1, ctx, pre, d)
        }
        E::CALL { path, expLst, .. }
            if let Path::IDENT { name } = &**path
                && name == "$getPart"
                && let Some([e1]) = elems(expLst) =>
        {
            dae_exp(e1, ctx, pre, d)
        }
        E::CALL { path, expLst, .. }
            if let Path::IDENT { name } = &**path
                && name == "$stateSelectionSet"
                && let Some(x) = expLst.iter().next()
                && let E::ICONST { integer: set_index } = &**x =>
        {
            Ok(cat!("stateSelectionSet(data, threadData, 1, 1, ", *set_index, ", 0)"))
        }
        E::CALL { path, expLst, .. }
            if let Path::IDENT { name } = &**path
                && name == "$initialStateSelection"
                && let Some(x) = expLst.iter().next()
                && let E::ICONST { integer: set_index } = &**x =>
        {
            Ok(cat!(
                "initialStateSelection(data, threadData, 1, 1, ",
                *set_index,
                ", 0)"
            ))
        }
        E::CALL { path, expLst, .. }
            if let Path::IDENT { name } = &**path
                && name == "sample"
                && let Some([x, _, _]) = elems(expLst)
                && let E::ICONST { integer: index } = &**x =>
        {
            Ok(cat!("data->simulationInfo->samples[", *index - 1, "]"))
        }
        E::CALL { path, expLst, .. }
            if let Path::IDENT { name } = &**path
                && name == "sample"
                && let Some([index, _, _]) = elems(expLst) =>
        {
            let index_t = dae_exp(index, ctx, pre, d)?;
            Ok(cat!("data->simulationInfo->samples[(", &index_t, ") - 1]"))
        }
        E::CALL { path, expLst, .. }
            if let Path::IDENT { name } = &**path
                && name == "$delayZeroCrossing"
                && let Some([idx, ridx, delay]) = elems(expLst) =>
        {
            let index = dae_exp(idx, ctx, pre, d)?;
            let rindex = dae_exp(ridx, ctx, pre, d)?;
            let delay_t = dae_exp(delay, ctx, pre, d)?;
            Ok(cat!(
                "delayZeroCrossing(data, threadData, ",
                &index,
                ", ",
                &rindex,
                ", ",
                &delay_t,
                ")"
            ))
        }
        E::CALL { path, expLst, .. }
            if let Path::IDENT { name } = &**path
                && name == "$spatialDistributionZeroCrossing"
                && let Some([x, x2, x_pos, dir]) = elems(expLst)
                && let E::ICONST { integer: index } = &**x
                && let E::ICONST { integer: rindex } = &**x2 =>
        {
            let x_pos_t = dae_exp(x_pos, ctx, pre, d)?;
            let dir_t = dae_exp(dir, ctx, pre, d)?;
            Ok(cat!(
                "spatialDistributionZeroCrossing(data, threadData, ",
                *index,
                ", ",
                *rindex,
                ", ",
                &x_pos_t,
                ", ",
                &dir_t,
                ")"
            ))
        }
        E::CALL { path, expLst, .. }
            if let Path::IDENT { name } = &**path
                && name == "mmc_get_field"
                && let Some([s1, x]) = elems(expLst)
                && let E::ICONST { integer: i } = &**x =>
        {
            let tvar = temp_decl("modelica_metatype", d)?;
            let exp_part = dae_exp(s1, ctx, pre, d)?;
            wr!(pre; &tvar, " = OMC_BOX_FIELD(", &exp_part, ", ", *i, ");\n");
            Ok(tvar)
        }
        E::CALL { path, expLst, attr }
            if let Path::IDENT { name } = &**path
                && name == "mmc_unbox_record"
                && let Some([s1]) = elems(expLst) =>
        {
            let arg_str = dae_exp(s1, ctx, pre, d)?;
            unbox_record(&arg_str, &attr.ty, pre, d)
        }
        E::CALL { path, .. }
            if let Path::IDENT { name } = &**path
                && name == "threadData" =>
        {
            Ok("threadData".to_string())
        }
        E::CALL { attr, expLst, .. } if let DAE::TailCall::TAIL { vars, .. } = &attr.tailCall => {
            let mut post_exp = W::buffer();
            let tail = text(|w| dae_exp_tail_call(w, expLst, vars, ctx, pre, &mut post_exp, d))?;
            let res = txt!(
                "/* Tail recursive call */\n",
                &tail, &post_exp, "goto _tailrecursive;\n"
                "/* TODO: Make sure any eventual dead code below is never generated */"
            );
            wr!(pre; &res);
            Ok(String::new())
        }
        E::CALL { attr, path, .. } => {
            let additional_outputs = if let T::T_TUPLE { types, .. } = &*attr.ty
                && let ListNode::Cons { head: _, tail: ts } = &**types
            {
                join(L::fill(literal!(", NULL"), ts.len()).iter(), "", |it| Ok(it.clone()))?
            } else {
                String::new()
            };
            let res = dae_exp_call_tuple(call, &additional_outputs, ctx, pre, d)?;
            match ctx {
                Context::FUNCTION_CONTEXT { is_parallel: true, .. } => Ok(res),
                Context::FUNCTION_CONTEXT { .. } => {
                    if attr.builtin {
                        Ok(res)
                    } else {
                        call_spill_and_check(&res, &attr.ty, ctx, pre, d)
                    }
                }
                _ => {
                    if Config::profileFunctions()? && !attr.builtin {
                        let fun_name = underscore_path(path);
                        let mut tvar_ty = W::buffer();
                        let mut tvar = W::buffer();
                        match &*attr.ty {
                            T::T_NORETCALL { .. } => {}
                            T::T_TUPLE { types, .. } if let Some(t) = types.iter().next() => {
                                wr!(tvar_ty; exp_type_array_if(t)?);
                                let tvar2 = temp_decl(&exp_type_array_if(t)?, d)?;
                                wr!(pre;
                                    @rc_release_before(&exp_type_array_if(t)?, &tvar2),
                                    when (Expression::isArrayType(t)) { &tvar2, ".dim_size = 0;\n" }
                                );
                                wr!(tvar; &tvar2);
                            }
                            _ => {
                                wr!(tvar_ty; exp_type_array_if(&attr.ty)?);
                                let tvar2 = temp_decl(&exp_type_array_if(&attr.ty)?, d)?;
                                wr!(pre;
                                    @rc_release_before(&exp_type_array_if(&attr.ty)?, &tvar2),
                                    when (Expression::isArrayType(&attr.ty)) { &tvar2, ".dim_size = 0;\n" }
                                );
                                wr!(tvar; &tvar2);
                            }
                        }
                        wr!(pre; "SIM_PROF_TICK_FN(", &fun_name, "_index);\n");
                        if !tvar.is_empty() {
                            wr!(pre; &tvar, " = ", &res, ";\n", @rc_retain(tvar_ty.str(), tvar.str()));
                        } else {
                            wr!(pre; &res, ";\n");
                        }
                        wr!(pre; "SIM_PROF_ACC_FN(", &fun_name, "_index);\n", @error_check(ctx));
                        Ok(tvar.str().to_string())
                    } else if attr.builtin {
                        Ok(res)
                    } else {
                        call_spill_and_check(&res, &attr.ty, ctx, pre, d)
                    }
                }
            }
        }
        _ => Ok(String::new()),
    }
}

/// A call that raised has no result, and the rest of the statement would read one. A counted
/// result already sits in a temporary that dae_exp_call_tuple checked, and a noretcall leaves
/// nothing to read.
pub(crate) fn call_spill_and_check(
    res: &str,
    ty: &Ref<T>,
    ctx: &Context,
    pre: &mut W,
    d: &mut Decls,
) -> Result<String> {
    if rc_call_result_type(ty)?.is_empty() {
        match &**ty {
            T::T_NORETCALL { .. } => Ok(res.to_string()),
            T::T_TUPLE { types, .. } if let Some(t) = types.iter().next() => {
                if device_call_result()? {
                    Ok(res.to_string())
                } else {
                    let tvar = temp_decl(&exp_type_array_if(t)?, d)?;
                    wr!(pre; &tvar, " = ", res, ";\n", @error_check(ctx));
                    Ok(tvar)
                }
            }
            _ => {
                if device_call_result()? {
                    Ok(res.to_string())
                } else {
                    let tvar = temp_decl(&exp_type_array_if(ty)?, d)?;
                    wr!(pre; &tvar, " = ", res, ";\n", @error_check(ctx));
                    Ok(tvar)
                }
            }
        }
    } else {
        Ok(res.to_string())
    }
}

pub(crate) fn dae_exp_call_tuple(
    call: &Ref<E>,
    additional_outputs: &str,
    ctx: &Context,
    pre: &mut W,
    d: &mut Decls,
) -> Result<String> {
    match &**call {
        E::CALL { path, expLst, .. }
            if let Path::IDENT { name } = &**path
                && name == "spatialDistribution"
                && let Some([x, _, _, pos_x, dir, _, _]) = elems(expLst)
                && let E::ICONST { integer: index } = &**x =>
        {
            let tvar = temp_decl("modelica_real", d)?;
            let pos_x_t = dae_exp(pos_x, ctx, pre, d)?;
            let dir_t = dae_exp(dir, ctx, pre, d)?;
            wr!(pre;
                &tvar, " = spatialDistribution(data, threadData, ", *index, ", ", &pos_x_t, ", ", &dir_t,
                additional_outputs, ");\n"
            );
            Ok(tvar)
        }
        E::CALL { attr, .. } if attr.isFunctionPointerCall => {
            dae_exp_call_function_reference(call, additional_outputs, ctx, pre, d)
        }
        E::CALL { attr, expLst, path } => {
            let arg_str = if attr.builtin || F::isParallelFunctionContext(ctx) {
                join(expLst.iter(), ", ", |exp| dae_exp(exp, ctx, pre, d))?
            } else {
                text(|w| {
                    w.lit("threadData");
                    for exp in expLst.iter() {
                        wr!(w; ", ", dae_exp(exp, ctx, pre, d)?);
                    }
                    Ok(())
                })?
                .into_string()
            };
            let name = cat!(if attr.builtin { "" } else { "omc_" }, underscore_path(path));
            rc_call_result(
                &cat!(&name, "(", &arg_str, additional_outputs, ")"),
                &attr.ty,
                ctx,
                pre,
                d,
            )
        }
        _ => Ok(String::new()),
    }
}

/// A counted result comes back holding a reference the caller owns; as an rvalue nothing would
/// release it, so track it in a temporary.
pub(crate) fn rc_call_result(call_txt: &str, ty: &Ref<T>, ctx: &Context, pre: &mut W, d: &mut Decls) -> Result<String> {
    let res_ty: Str = if !device_call_result()? {
        rc_call_result_type(ty)?
    } else {
        "".into()
    };
    if res_ty.is_empty() {
        Ok(call_txt.to_string())
    } else {
        let tvar = temp_decl(&res_ty, d)?;
        wr!(pre; @rc_release_before(&res_ty, &tvar), &tvar, " = ", call_txt, ";\n", @error_check(ctx));
        Ok(tvar)
    }
}

/// A call through a function value. A closure takes its environment first.
pub(crate) fn dae_exp_call_function_reference(
    call: &Ref<E>,
    additional_outputs: &str,
    ctx: &Context,
    pre: &mut W,
    d: &mut Decls,
) -> Result<String> {
    if let E::CALL { attr, path, expLst } = &**call {
        let n: Str = if let Path::IDENT { name } = &**path {
            context_cref(&CR::makeUntypedCrefIdent(name.clone()), ctx, pre, d, "")?
        } else {
            error(&cat!(
                "We only support function pointer calls where the pointer is a local variable \
                 (not inside any record). Got: ",
                underscore_path(path)
            ))?
            .into()
        };
        let func = cat!("(OMC_BOX_FIELD(", &n, ", 1))");
        let closure = cat!("(OMC_BOX_FIELD(", &n, ", 2))");
        let args = join(expLst.iter(), "", |exp| Ok(cat!(", ", dae_exp(exp, ctx, pre, d)?)))?;
        let ret = function_reference_return_type(&attr.ty)?;
        let tys = text(|w| {
            for e in expLst.iter() {
                wr!(w; ", ", exp_type_from_exp_array_if(e)?);
            }
            wr!(w; function_reference_output_types(&attr.ty)?);
            Ok(())
        })?
        .into_string();
        let call_txt = cat!(
            "(",
            &closure,
            " ? ((",
            &ret,
            "(*)(threadData_t*, void*",
            &tys,
            ")) ",
            &func,
            ")(threadData, ",
            &closure,
            &args,
            additional_outputs,
            ") : ((",
            &ret,
            "(*)(threadData_t*",
            &tys,
            ")) ",
            &func,
            ")(threadData",
            &args,
            additional_outputs,
            "))"
        );
        rc_call_result(&call_txt, &attr.ty, ctx, pre, d)
    } else {
        Ok(String::new())
    }
}

pub(crate) fn function_reference_return_type(ty: &Ref<T>) -> Result<Str> {
    match &**ty {
        T::T_NORETCALL { .. } => Ok("void".into()),
        T::T_TUPLE { types, .. } if let Some(t) = types.iter().next() => exp_type_array_if(t),
        _ => exp_type_array_if(ty),
    }
}

/// The outputs after the first are written through pointers.
pub(crate) fn function_reference_output_types(ty: &Ref<T>) -> Result<String> {
    if let T::T_TUPLE { types, .. } = &**ty
        && let ListNode::Cons { head: _, tail: tys } = &**types
    {
        join(tys.iter(), "", |t| Ok(cat!(", ", exp_type_array_if(t)?, "*")))
    } else {
        Ok(String::new())
    }
}

pub(crate) fn dae_exp_tail_call(
    w: &mut W,
    es: &List<Ref<E>>,
    vs: &List<ArcStr>,
    ctx: &Context,
    pre: &mut W,
    post_exp: &mut W,
    d: &mut Decls,
) -> Result<()> {
    if let ListNode::Cons { head: e, tail: erest } = &**es {
        if let ListNode::Cons { head: v, tail: vrest } = &**vs {
            let exp = dae_exp(e, ctx, pre, d)?;
            if let E::CREF { componentRef: cr, ty } = &**e
                && let T::T_FUNCTION_REFERENCE_VAR { .. } = &**ty
            {
                // _x = _x needs no code.
                if v.as_str() == U::cref_str(cr)?.as_str() {
                    dae_exp_tail_call(w, erest, vrest, ctx, pre, post_exp, d)?;
                } else {
                    wr!(w;
                        "_", System::unquoteIdentifier(v.clone()), " = ", &exp, ";\n",
                        @dae_exp_tail_call(erest, vrest, ctx, pre, post_exp, d)
                    );
                }
            } else {
                // A later argument reads the variable, so it is assigned after all of them.
                if Expression::anyExpHasCrefName(erest, v.clone())? {
                    let tmp = temp_decl(&exp_type_from_exp_modelica(e)?, d)?;
                    wr!(post_exp; "_", System::unquoteIdentifier(v.clone()), " = ", &tmp, ";\n");
                    wr!(w; &tmp, " = ", &exp, ";\n", @dae_exp_tail_call(erest, vrest, ctx, pre, post_exp, d));
                } else {
                    let rest_text = text(|w| dae_exp_tail_call(w, erest, vrest, ctx, pre, post_exp, d))?;
                    let v2 = cat!("_", System::unquoteIdentifier(v.clone()));
                    if v2.as_str() == exp.as_str() {
                        wr!(w; &rest_text);
                    } else {
                        wr!(w; &v2, " = ", &exp, ";\n", &rest_text);
                    }
                }
            }
        }
    }
    Ok(())
}
