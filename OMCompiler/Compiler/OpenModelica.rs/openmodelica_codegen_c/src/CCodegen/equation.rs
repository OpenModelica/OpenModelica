//! Equations.

use super::prelude::*;

/// Not for a SES_RESIDUAL.
pub(crate) fn equation_impl(
    w: &mut W,
    base_idx: i32,
    sub_idx: i32,
    eq: &Ref<Eq>,
    ctx: &Context,
    prefix: &str,
) -> Result<()> {
    equation_impl2(w, base_idx, sub_idx, eq, ctx, prefix, false, false)
}

/// Not for a SES_RESIDUAL.
pub(crate) fn equation_impl2(
    w: &mut W,
    base_idx: i32,
    sub_idx: i32,
    eq: &Ref<Eq>,
    ctx: &Context,
    prefix: &str,
    is_static: bool,
    no_opt: bool,
) -> Result<()> {
    let omc_no_opt = if no_opt {
        txt!("OMC_DISABLE_OPT\n")
    } else if let Eq::SES_LINEAR { .. } = &**eq {
        txt!("OMC_DISABLE_OPT\n")
    } else {
        W::buffer()
    };
    match &**eq {
        Eq::SES_ALIAS { aliasOf, .. } => {
            wr!(w;
                "extern void ", symbol_name(prefix, "eqFunction"), "_", *aliasOf,
                "(DATA *data, threadData_t *threadData);\n"
            );
        }
        Eq::SES_ALGORITHM { statements, .. } if statements.is_empty() => {}
        _ => {
            let ix = equation_index(eq)?;
            let ix2 = match &**eq {
                Eq::SES_LINEAR {
                    lSystem: _,
                    alternativeTearing: Some(_),
                    ..
                }
                | Eq::SES_NONLINEAR {
                    nlSystem: _,
                    alternativeTearing: Some(_),
                    ..
                } => equation_index_alternative_tearing(eq)?,
                _ => 0,
            };
            let mut l = Locals::default();
            let mut tempeqns2 = W::buffer();
            System::tmpTickResetIndex(0, 1);
            let mut x = W::buffer();
            match &**eq {
                Eq::SES_SIMPLE_ASSIGN { .. } | Eq::SES_SIMPLE_ASSIGN_CONSTRAINTS { .. } => {
                    equation_simple_assign(&mut x, eq, ctx, &mut l.d())?;
                }
                Eq::SES_ARRAY_CALL_ASSIGN { .. } => {
                    equation_array_call_assign(&mut x, eq, ctx, &mut l.d())?;
                }
                Eq::SES_RESIZABLE_ASSIGN { .. } | Eq::SES_GENERIC_ASSIGN { .. } => {
                    equation_generic_assign(&mut x, eq, ctx, &mut l.d(), prefix)?;
                }
                Eq::SES_ENTWINED_ASSIGN { .. } => {
                    equation_entwined_assign(&mut x, eq, ctx, &mut l.d())?;
                }
                Eq::SES_IFEQUATION { .. } => {
                    equation_if_equation_assign(
                        &mut x,
                        eq,
                        ctx,
                        &mut Decls::new(&mut l.vars, &mut l.frees, &mut W::buffer()),
                        &mut l.aux,
                        prefix,
                    )?;
                }
                Eq::SES_ALGORITHM { .. } | Eq::SES_INVERSE_ALGORITHM { .. } => {
                    equation_algorithm(&mut x, eq, ctx, &mut l.d())?;
                }
                Eq::SES_LINEAR { .. } => {
                    equation_linear(&mut x, eq, ctx)?;
                }
                Eq::SES_NONLINEAR { nlSystem: nls, .. } => {
                    l.aux.try_lines(nls.eqs.iter(), |w, eq| {
                        wr!(w;
                            "void ", symbol_name(prefix, "eqFunction"), "_", equation_index(eq)?,
                            "(DATA*, threadData_t*);"
                        );
                        Ok(())
                    })?;
                    equation_nonlinear(&mut x, eq, ctx)?;
                }
                Eq::SES_WHEN { .. } => {
                    equation_when(&mut x, eq, ctx, &mut l.d())?;
                }
                Eq::SES_RESIDUAL { .. } => {
                    x.lit("NOT IMPLEMENTED EQUATION SES_RESIDUAL");
                }
                Eq::SES_FOR_RESIDUAL { .. } => {
                    x.lit("NOT IMPLEMENTED EQUATION SES_FOR_RESIDUAL");
                }
                Eq::SES_GENERIC_RESIDUAL { .. } => {
                    x.lit("NOT IMPLEMENTED EQUATION SES_GENERIC_RESIDUAL");
                }
                Eq::SES_MIXED { .. } => {
                    let mut eqs = W::buffer();
                    let res = text(|w| equation_mixed(w, eq, ctx, &mut eqs, prefix))?;
                    wr!(x; &eqs, &res);
                }
                Eq::SES_FOR_LOOP { .. } => {
                    equation_for_loop(&mut x, eq, ctx, &mut l.d())?;
                }
                _ => {
                    x.lit("NOT IMPLEMENTED EQUATION equation_");
                }
            }
            let mut x2 = W::buffer();
            match &**eq {
                Eq::SES_LINEAR {
                    lSystem: _,
                    alternativeTearing: Some(_),
                    ..
                } => {
                    equation_linear_alternative_tearing(&mut x2, eq, ctx)?;
                }
                Eq::SES_NONLINEAR {
                    nlSystem: _,
                    alternativeTearing: Some(at),
                    ..
                } => {
                    tempeqns2.try_lines(at.eqs.iter(), |w, eq| {
                        wr!(w;
                            "void ", symbol_name(prefix, "eqFunction"), "_", equation_index(eq)?,
                            "(DATA*,threadData_t*);"
                        );
                        Ok(())
                    })?;
                    equation_nonlinear_alternative_tearing(&mut x2, eq)?;
                }
                _ => {}
            }
            wr!(l.vars; add_roots_temp_array()?);
            let base_clock_index = if base_idx >= 0 {
                cat!("const int baseClockIndex = ", base_idx, ";")
            } else {
                String::new()
            };
            let sub_clock_index = if sub_idx >= 0 {
                cat!("const int subClockIndex = ", sub_idx, ";")
            } else {
                String::new()
            };
            match &**eq {
                Eq::SES_LINEAR {
                    lSystem: _,
                    alternativeTearing: Some(_),
                    ..
                }
                | Eq::SES_NONLINEAR {
                    nlSystem: _,
                    alternativeTearing: Some(_),
                    ..
                } => {
                    wr!(w;
                        NL,
                        &l.aux, SNL,
                        "/*\n",
                        @dump_eqs(&L::fill(eq.clone(), 1)), SNL,
                        "*/\n",
                        &omc_no_opt, if is_static { "static " } else { "" }, "int ",
                        symbol_name(prefix, "eqFunction"), "_", &ix, "(DATA *data, threadData_t *threadData)\n"
                        "{\n",
                        in 2 {
                            &base_clock_index, SNL,
                            &sub_clock_index, SNL,
                            "const int equationIndexes[2] = {1,", &ix, "};\n",
                            &l.vars, SNL,
                            @equation_with_profile(&ix, x.str()), SNL,
                            "_return: OMC_LABEL_UNUSED ;\n",
                            &l.frees, SNL
                        },
                        "}\n"
                        "\n",
                        &tempeqns2, SNL,
                        "/*\n",
                        @dump_eqs_alternative_tearing(&L::fill(eq.clone(), 1)), SNL,
                        "*/\n",
                        &omc_no_opt, if is_static { "static " } else { "" }, "void ",
                        symbol_name(prefix, "eqFunction"), "_", ix2, "(DATA *data, threadData_t *threadData)\n"
                        "{\n",
                        in 2 {
                            &base_clock_index, SNL,
                            &sub_clock_index, SNL,
                            "const int equationIndexes[2] = {1,", ix2, "};\n",
                            &l.vars, SNL,
                            @equation_with_profile(&istr(ix2), x2.str()), SNL,
                            "_return: OMC_LABEL_UNUSED ;\n",
                            &l.frees, SNL
                        },
                        "}"
                    );
                }
                _ => {
                    if let Context::JACOBIAN_CONTEXT { .. } = ctx {
                        wr!(w;
                            NL,
                            &l.aux, SNL,
                            "/*\n",
                            @dump_eqs(&L::fill(eq.clone(), 1)), SNL,
                            "*/\n",
                            &omc_no_opt, if is_static { "static " } else { "" }, "void ",
                            symbol_name(prefix, "eqFunction"), "_", &ix,
                            "(DATA *data, threadData_t *threadData, JACOBIAN *jacobian, JACOBIAN *parentJacobian)\n"
                            "{\n",
                            in 2 {
                                &base_clock_index, SNL,
                                &sub_clock_index, SNL,
                                "const int equationIndexes[2] = {1,", &ix, "};\n",
                                &l.vars, SNL,
                                @equation_with_profile(&ix, x.str()), SNL,
                                "_return: OMC_LABEL_UNUSED ;\n",
                                &l.frees, SNL
                            },
                            "}"
                        );
                    } else {
                        wr!(w;
                            NL,
                            &l.aux, SNL,
                            "/*\n",
                            @dump_eqs(&L::fill(eq.clone(), 1)), SNL,
                            "*/\n",
                            &omc_no_opt, if is_static { "static " } else { "" }, "void ",
                            symbol_name(prefix, "eqFunction"), "_", &ix, "(DATA *data, threadData_t *threadData)\n"
                            "{\n",
                            in 2 {
                                &base_clock_index, SNL,
                                &sub_clock_index, SNL,
                                "const int equationIndexes[2] = {1,", &ix, "};\n",
                                &l.vars, SNL,
                                @equation_with_profile(&ix, x.str()), SNL,
                                "_return: OMC_LABEL_UNUSED ;\n",
                                &l.frees, SNL
                            },
                            "}"
                        );
                    }
                }
            }
        }
    }
    Ok(())
}

pub(crate) fn equation_call(eq: &Ref<Eq>, prefix: &str, ctx: &Context) -> Result<String> {
    if let Eq::SES_ALGORITHM { statements, .. } = &**eq
        && statements.is_empty()
    {
        Ok(String::new())
    } else {
        let args = if let Context::JACOBIAN_CONTEXT { .. } = ctx {
            "data, threadData, jacobian, parentJacobian"
        } else {
            "data, threadData"
        };
        Ok(cat!(
            symbol_name(prefix, "eqFunction"),
            "_",
            equation_index_general(eq)?,
            "(",
            args,
            ");"
        ))
    }
}

pub(crate) fn equations_call(
    w: &mut W,
    eqs: &List<Ref<Eq>>,
    prefix: &str,
    ctx: &Context,
    selection: &str,
    optimize: bool,
    chunks: &mut W,
) -> Result<()> {
    if !eqs.is_empty() {
        let name = symbol_name(prefix, "eqFunction");
        let n_funcs = eqs.len();
        let args = if let Context::JACOBIAN_CONTEXT { .. } = ctx {
            "data, threadData, jacobian, parentJacobian"
        } else {
            "data, threadData"
        };
        let args_type = if let Context::JACOBIAN_CONTEXT { .. } = ctx {
            "DATA*, threadData_t*, JACOBIAN*, JACOBIAN*"
        } else {
            "DATA*, threadData_t*"
        };
        let params = if let Context::JACOBIAN_CONTEXT { .. } = ctx {
            "DATA *data, threadData_t *threadData, JACOBIAN *jacobian, JACOBIAN *parentJacobian"
        } else {
            "DATA *data, threadData_t *threadData"
        };
        let calls = text(|w| {
            w.try_lines(L::partition(eqs.clone(), 500)?.iter(), |w, part| {
                let chunk = cat!(symbol_name(prefix, "eqChunk"), "_", System::tmpTickIndex(2));
                wr!(chunks;
                    when (!optimize) { "OMC_DISABLE_OPT\n" },
                    "static void ", &chunk, "(", params, ")\n"
                    "{\n"
                    "  do {\n"
                );
                chunks.try_indent(4, |w| {
                    w.try_lines(part.iter(), |w, eq| {
                        wr!(w;
                            &name, "_", equation_index_general(eq)?, "(", args, "); if (OMC_ERROR_RAISED()) break;"
                        );
                        Ok(())
                    })?;
                    w.soft_nl();
                    Ok(())
                })?;
                wr!(chunks; "  } while (0);\n" "}\n" "\n");
                wr!(w; &chunk, "(", args, "); if (OMC_ERROR_RAISED()) break;");
                Ok(())
            })
        })?;
        let seq = txt!(
            "do {\n",
            in 2 { &calls, SNL },
            "} while (0);"
        );
        if selection.is_empty() {
            wr!(w; &seq);
        } else {
            wr!(w; "if (", selection, ") {\n");
            w.try_indent(2, |w| {
                wr!(w; "static void (*const eqFunctions[", n_funcs, "])(", args_type, ") = {\n");
                w.try_indent(2, |w| {
                    w.try_iter(eqs.iter(), ",\n", |w, eq| {
                        wr!(w; &name, "_", equation_index_general(eq)?);
                        Ok(())
                    })?;
                    w.soft_nl();
                    Ok(())
                })?;
                wr!(w;
                    "};\n"
                    "for (int i = 0; i < ", selection, "->n; i++) {\n",
                    in 2 {
                        "int id = ", selection, "->idx[i];\n"
                        "eqFunctions[id](", args, ");\n"
                        "if (OMC_ERROR_RAISED()) break;\n"
                    },
                    "}\n"
                );
                Ok(())
            })?;
            wr!(w;
                "} else {\n",
                in 2 { &seq, SNL },
                "}"
            );
        }
    }
    Ok(())
}

pub(crate) fn equation_with_profile(w: &mut W, index: &str, body: &str) -> Result<()> {
    wr!(w;
        when (Config::profileAll()?) { "SIM_PROF_TICK_EQ(", index, ");" },
        SNL,
        body, SNL,
        when (Config::profileAll()?) { "SIM_PROF_ACC_EQ(", index, ");" }
    );
    Ok(())
}

pub(crate) fn equation_forward(eq: &Ref<Eq>, prefix: &str) -> Result<String> {
    if let Eq::SES_ALGORITHM { statements, .. } = &**eq
        && statements.is_empty()
    {
        Ok(String::new())
    } else {
        let ix = equation_index_general(eq)?;
        Ok(cat!(
            "extern void ",
            symbol_name(prefix, "eqFunction"),
            "_",
            &ix,
            "(DATA* data, threadData_t *threadData);"
        ))
    }
}

/// The calls of `evaluateDAEResiduals`, with one test for equations that have
/// the same stages: in most evaluations most equations are skipped.
pub(crate) fn dae_mode_calls(w: &mut W, eqs: &List<Ref<Eq>>, prefix: &str) -> Result<()> {
    let mut open: Option<(String, &str)> = None;
    for eq in eqs.iter() {
        if matches!(&**eq, Eq::SES_ALGORITHM { statements, .. } if statements.is_empty()) {
            continue;
        }
        let test = (sim_eq_attr_eval(eq)?, sim_eq_attr_is_discrete_kind(eq)?);
        if open.as_ref() != Some(&test) {
            wr!(w;
                when (open.is_some()) { "}\n" },
                &test.0, SNL,
                "if ((evalStages & currentEvalStage) && !((currentEvalStage!=EVAL_DISCRETE)?(", test.1, "):0)) {\n"
            );
            open = Some(test);
        }
        let ix = equation_index_general(eq)?;
        let body = cat!(symbol_name(prefix, "eqFunction"), "_", &ix, "(data, threadData);");
        wr!(w; in 2 { @equation_with_profile(&ix, &body), SNL });
    }
    wr!(w; when (open.is_some()) { "}\n" });
    Ok(())
}

pub(crate) fn equation_simple_assign(w: &mut W, eq: &Ref<Eq>, ctx: &Context, d: &mut Decls) -> Result<()> {
    match &**eq {
        Eq::SES_SIMPLE_ASSIGN { exp, .. }
            if let E::CALL { path, .. } = &**exp
                && let Path::IDENT { name } = &**path
                && name == "fail" =>
        {
            wr!(w; generate_throw()?, NL);
        }
        Eq::SES_SIMPLE_ASSIGN_CONSTRAINTS { exp, .. }
            if let E::CALL { path, .. } = &**exp
                && let Path::IDENT { name } = &**path
                && name == "fail" =>
        {
            wr!(w; generate_throw()?, NL);
        }
        Eq::SES_SIMPLE_ASSIGN { exp, cref: cr, .. } | Eq::SES_SIMPLE_ASSIGN_CONSTRAINTS { exp, cref: cr, .. } => {
            let mut pre = W::buffer();
            let exp_part = dae_exp(exp, ctx, &mut pre, d)?;
            let post_exp = if CR::isStartCref(cr) {
                let name = if let Cr::CREF_QUAL { componentRef: cr, .. } = &**cr
                    && let Cr::CREF_QUAL { ident, .. } = &**cr
                    && ident == "$PRE"
                {
                    cat!(cref_var_info(&CR::popCref(cr.clone()))?, ".name")
                } else {
                    cat!(cref_var_info(&CR::popCref(cr.clone()))?, ".name")
                };
                text(|w| {
                    if cref_type(cr)? == "modelica_string" {
                        wr!(w;
                            "omc_string_store(&(", cref(&CR::popCref(cr.clone()), "")?, "), ", cref(cr, "")?, ");"
                        );
                    } else {
                        wr!(w; cref(&CR::popCref(cr.clone()), "")?, " = ", cref(cr, "")?, ";");
                    }
                    wr!(w;
                        SNL,
                        when (is_printable_cref_type(&CR::popCref(cr.clone()))?) {
                            "infoStreamPrint(OMC_LOG_INIT_V, 0,\n",
                            in 16 {
                                "\"updated start value: %s(start=", cref_to_printf_arg(&CR::popCref(cr.clone()))?,
                                ")\",\n",
                                &name, ",\n"
                                "(", cref_type(&CR::popCref(cr.clone()))?, ") ",
                                cref(&CR::popCref(cr.clone()), "")?, ");"
                            }
                        }
                    );
                    Ok(())
                })?
            } else {
                W::buffer()
            };
            let lhs = equation_simple_assign_lhs(cr, ctx, &mut pre, d, "")?;
            let assign = if cref_type(cr)? == "modelica_string" {
                cat!("omc_string_store(&(", &lhs, "), ", &exp_part, ");")
            } else {
                cat!(&lhs, " = ", &exp_part, ";")
            };
            let body = txt!(&pre, SNL, &assign, SNL, &post_exp);
            wr!(w;
                @modelica_line(&U::eqInfo(eq)?), SNL,
                @skip_start_equation(cr, &body), SNL,
                @end_modelica_line()
            );
        }
        _ => {}
    }
    Ok(())
}

/// Global homotopy computes the start values only at lambda = 0.
pub(crate) fn skip_start_equation(w: &mut W, cr: &Ref<Cr>, body: &W) -> Result<()> {
    if CR::isStartCref(cr) {
        wr!(w;
            "if (!data->simulationInfo->skipStartEquations) {\n",
            in 2 { body, SNL },
            "}"
        );
    } else {
        wr!(w; body);
    }
    Ok(())
}

/// Without scalarization an array element is found from the first one with a flattened index, as
/// in dae_exp_cref_rhs_sim_context.
pub(crate) fn equation_simple_assign_lhs(
    cr: &Ref<Cr>,
    ctx: &Context,
    pre: &mut W,
    d: &mut Decls,
    sub: &str,
) -> Result<Str> {
    match ctx {
        Context::FUNCTION_CONTEXT { .. } => context_cref(cr, ctx, pre, d, sub),
        Context::JACOBIAN_CONTEXT { .. } => {
            if !config_bool(&Flags::NEW_BACKEND)? || config_bool(&Flags::SIM_CODE_SCALARIZE)? {
                context_cref(cr, ctx, pre, d, sub)
            } else if is_jacobian_element_var(cr, ctx)? {
                context_cref(cr, ctx, pre, d, sub)
            } else if CRB::crefSubs(&CR::crefArrayGetFirstCref(cr)?)?.is_empty() {
                context_cref(cr, ctx, pre, d, sub)
            } else {
                let idx_sub = index_subs(
                    &CRB::crefDims(cr)?,
                    &CRB::crefSubs(&CR::crefArrayGetFirstCref(cr)?)?,
                    ctx,
                    pre,
                    d,
                )?;
                context_cref(&CR::crefStripSubs(cr)?, ctx, pre, d, &idx_sub)
            }
        }
        _ => {
            if config_bool(&Flags::NEW_BACKEND)? && !config_bool(&Flags::SIM_CODE_SCALARIZE)? && !CR::isStartCref(cr) {
                if CRB::crefSubs(&CR::crefArrayGetFirstCref(cr)?)?.is_empty() {
                    context_cref(cr, ctx, pre, d, sub)
                } else {
                    let idx_sub = index_subs(
                        &CRB::crefDims(cr)?,
                        &CRB::crefSubs(&CR::crefArrayGetFirstCref(cr)?)?,
                        ctx,
                        pre,
                        d,
                    )?;
                    context_cref(&CR::crefStripSubs(cr)?, ctx, pre, d, &idx_sub)
                }
            } else {
                context_cref(cr, ctx, pre, d, sub)
            }
        }
    }
}

pub(crate) fn equation_for_loop(w: &mut W, eq: &Ref<Eq>, ctx: &Context, d: &mut Decls) -> Result<()> {
    if let Eq::SES_FOR_LOOP {
        exp,
        cref: cr,
        startIt,
        endIt,
        iter,
        ..
    } = &**eq
    {
        let mut pre = W::buffer();
        let exp_part = dae_exp(exp, ctx, &mut pre, d)?;
        let cref_part = dae_exp(&Expression::crefExp(cr.clone())?, ctx, &mut pre, d)?;
        let start = exp_str(startIt)?;
        let stop = exp_str(endIt)?;
        dae_exp(iter, ctx, &mut pre, d)?;
        wr!(w;
            @modelica_line(&U::eqInfo(eq)?), SNL,
            "modelica_integer  $P", exp_str(iter)?, " = 0; // the iterator\n"
            "// the for-equation\n"
            "for($P", exp_str(iter)?, " = ", &start, "; $P", exp_str(iter)?, " != ", &stop, "+1; $P",
            exp_str(iter)?, "++)\n"
            "{\n",
            in 2 { &cref_part, " += ", &exp_part, ";\n" },
            "}\n",
            @end_modelica_line()
        );
    }
    Ok(())
}

/// `cref_array = call(...)`
pub(crate) fn equation_array_call_assign(w: &mut W, eq: &Ref<Eq>, ctx: &Context, d: &mut Decls) -> Result<()> {
    wr!(w; @modelica_line(&U::eqInfo(eq)?), SNL);
    if let Eq::SES_ARRAY_CALL_ASSIGN { lhs, exp, .. } = &**eq
        && let E::CREF { componentRef, .. } = &**lhs
    {
        let in_place = text(|w| array_assign_in_place(w, lhs, exp, ctx, d))?;
        if !in_place.is_empty() {
            wr!(w; &in_place);
        } else {
            let mut pre = W::buffer();
            let exp_part = dae_exp(exp, ctx, &mut pre, d)?;
            if F::crefSubIsScalar(componentRef)? && CR::isStartCref(componentRef) {
                let scatter =
                    text(|w| start_array_scatter(w, componentRef, &exp_type_from_exp_short(exp)?, &exp_part, d))?;
                let txt_ = txt!(&pre, SNL, &scatter);
                skip_start_equation(w, componentRef, &txt_)?;
            } else {
                if F::crefSubIsScalar(componentRef)? {
                    let lhsstr = dae_exp_cref_lhs(lhs, ctx, &mut pre, d, false)?;
                    match &*exp_type_from_exp_short(exp)? {
                        "boolean" => {
                            wr!(w;
                                &pre, SNL,
                                "if (!OMC_ERROR_RAISED()) boolean_array_copy_data(", &exp_part, ", ", &lhsstr, ");"
                            );
                        }
                        "integer" => {
                            wr!(w;
                                &pre, SNL,
                                "if (!OMC_ERROR_RAISED()) integer_array_copy_data(", &exp_part, ", ", &lhsstr, ");"
                            );
                        }
                        "real" => {
                            wr!(w;
                                &pre, SNL,
                                "if (!OMC_ERROR_RAISED()) real_array_copy_data(", &exp_part, ", ", &lhsstr, ");"
                            );
                        }
                        "string" => {
                            wr!(w;
                                &pre, SNL,
                                "if (!OMC_ERROR_RAISED()) string_array_copy_data(", &exp_part, ", ", &lhsstr, ");"
                            );
                        }
                        _ => {
                            wr!(w;
                                error(&cat!("No runtime support for this sort of array call: ", exp_str(exp)?))?
                            );
                        }
                    }
                } else {
                    let assign = text(|w| alg_stmt_assign_arr_with_rhs_exp_str(w, lhs, &exp_part, ctx, &mut pre, d))?;
                    wr!(w; &pre, SNL, &assign);
                }
            }
        }
    }
    w.soft_nl();
    end_modelica_line(w)
}

/// An array equation with a Real array operation as right-hand side, which writes the result into
/// the variable instead of into a new array that is then copied. Empty for other array equations.
pub(crate) fn array_assign_in_place(w: &mut W, lhs: &Ref<E>, rhs: &Ref<E>, ctx: &Context, d: &mut Decls) -> Result<()> {
    if let Context::SIMULATION_CONTEXT { .. } = ctx {
        if let E::CREF { componentRef: cr, .. } = &**lhs {
            if exp_type_from_exp_short(rhs)? == "real" {
                if F::crefSubIsScalar(cr)? && !CR::isStartCref(cr) {
                    if U::isInPlaceArrayOp(rhs) {
                        let mut pre = W::buffer();
                        let dest = dae_exp_cref_lhs(lhs, ctx, &mut pre, d, false)?;
                        let stmt = text(|w| array_op_into(w, rhs, lhs, &dest, ctx, &mut pre, d))?;
                        wr!(w; &pre, SNL, "if (!OMC_ERROR_RAISED()) ", &stmt);
                    }
                }
            }
        }
    }
    Ok(())
}

/// The statement that writes the Real array operation exp into dest, the array of destExp. The
/// code of the operands goes to preExp. The first array operand that is an operation too is
/// written into dest first.
pub(crate) fn array_op_into(
    w: &mut W,
    exp: &Ref<E>,
    dest_exp: &Ref<E>,
    dest: &str,
    ctx: &Context,
    pre: &mut W,
    d: &mut Decls,
) -> Result<()> {
    let exp_str_ = Util::escapeModelicaStringToCString(exp_str(exp)?);
    match &**exp {
        E::BINARY { operator, exp1, exp2 } => match operator {
            Op::ADD_ARR { .. } | Op::SUB_ARR { .. } | Op::MUL_ARR { .. } | Op::DIV_ARR { .. } => {
                let func = match operator {
                    Op::ADD_ARR { .. } => "add",
                    Op::SUB_ARR { .. } => "sub",
                    Op::MUL_ARR { .. } => "mul",
                    _ => "div",
                };
                let a1 = array_operand(exp1, true, dest_exp, dest, &exp_str_, ctx, pre, d)?;
                let a2 = if U::isInPlaceArrayOp(exp1) {
                    array_operand(exp2, false, dest_exp, dest, &exp_str_, ctx, pre, d)?
                } else {
                    array_operand(exp2, true, dest_exp, dest, &exp_str_, ctx, pre, d)?
                };
                wr!(w; func, "_real_array(&", &a1, ", &", &a2, ", &", dest, ");");
            }
            Op::MUL_ARRAY_SCALAR { .. } | Op::ADD_ARRAY_SCALAR { .. } => {
                let func = if let Op::MUL_ARRAY_SCALAR { .. } = operator {
                    "mul"
                } else {
                    "add"
                };
                if Expression::isArrayType(&Expression::r#typeof(exp1.clone())?) {
                    let a = array_operand(exp1, true, dest_exp, dest, &exp_str_, ctx, pre, d)?;
                    wr!(w;
                        func, "_real_array_scalar(&", &a, ", ", dae_exp(exp2, ctx, pre, d)?, ", &", dest, ");"
                    );
                } else {
                    let sc = dae_exp(exp1, ctx, pre, d)?;
                    let a = array_operand(exp2, true, dest_exp, dest, &exp_str_, ctx, pre, d)?;
                    wr!(w; func, "_real_array_scalar(&", &a, ", ", &sc, ", &", dest, ");");
                }
            }
            Op::SUB_SCALAR_ARRAY { .. } => {
                let sc = dae_exp(exp1, ctx, pre, d)?;
                let a = array_operand(exp2, true, dest_exp, dest, &exp_str_, ctx, pre, d)?;
                wr!(w; "sub_scalar_real_array(", &sc, ", &", &a, ", &", dest, ");");
            }
            Op::DIV_ARRAY_SCALAR { .. } => {
                let a = array_operand(exp1, true, dest_exp, dest, &exp_str_, ctx, pre, d)?;
                let sc = dae_exp(exp2, ctx, pre, d)?;
                let e2str = Util::escapeModelicaStringToCString(exp_str(exp2)?);
                wr!(w;
                    "division_real_array_scalar_sim(threadData, &", &a, ", ", &sc, ", &", dest, ", \"", &e2str,
                    "\", equationIndexes, *omc_noThrowDivZero(data, threadData), "
                    "data->localData[0]->timeValue, initial());"
                );
            }
            Op::DIV_SCALAR_ARRAY { .. } => {
                let sc = dae_exp(exp1, ctx, pre, d)?;
                let a = array_operand(exp2, true, dest_exp, dest, &exp_str_, ctx, pre, d)?;
                wr!(w; "div_scalar_real_array(", &sc, ", &", &a, ", &", dest, ");");
            }
            _ => {}
        },
        E::UNARY { exp: e, .. } => {
            let a = array_operand(e, true, dest_exp, dest, &exp_str_, ctx, pre, d)?;
            let copy = if !U::isInPlaceArrayOp(e) {
                txt!("real_array_copy_data(", &a, ", ", dest, ");\n")
            } else {
                W::buffer()
            };
            wr!(w; &copy, "usub_real_array(&", dest, ");");
        }
        _ => {}
    }
    Ok(())
}

/// An array operand of an operation that is written into dest: dest itself if intoDest and exp is
/// an operation that array_op_into writes into dest first, else the array of exp, which must have
/// the size of dest.
pub(crate) fn array_operand(
    exp: &Ref<E>,
    into_dest: bool,
    dest_exp: &Ref<E>,
    dest: &str,
    exp_str_: &str,
    ctx: &Context,
    pre: &mut W,
    d: &mut Decls,
) -> Result<String> {
    if into_dest && U::isInPlaceArrayOp(exp) {
        let stmt = text(|w| array_op_into(w, exp, dest_exp, dest, ctx, pre, d))?;
        wr!(pre; "if (!OMC_ERROR_RAISED()) ", &stmt, NL);
        Ok(dest.to_string())
    } else {
        let a = dae_exp(exp, ctx, pre, d)?;
        if !Expression::sameArraySize(dest_exp.clone(), exp.clone())? {
            wr!(pre; "check_base_array_same_size(threadData, ", dest, ", ", &a, ", \"", exp_str_, "\");\n");
        }
        Ok(a)
    }
}

/// Like equation_residual with the position in the residual vector as expression.
pub(crate) fn equation_residual_at(
    w: &mut W,
    exp: &Ref<E>,
    d: &mut Decls,
    eq_index: i32,
    res_index: &str,
) -> Result<()> {
    let mut pre = W::buffer();
    let exp_part = dae_exp(exp, &SimCodeFunction::contextSimulationDiscrete(), &mut pre, d)?;
    let assignment = if Expression::isArrayType(&Expression::r#typeof(exp.clone())?) {
        cat!(&pre, "copy_real_array_data_mem(", &exp_part, ", res+", res_index, ");")
    } else {
        cat!(&pre, "res[", res_index, "] = ", &exp_part, ";")
    };
    equation_with_profile(w, &istr(eq_index), &assignment)
}

pub(crate) fn equation_residual(w: &mut W, exp: &Ref<E>, d: &mut Decls, eq_index: i32, res_index: i32) -> Result<()> {
    let mut pre = W::buffer();
    let exp_part = dae_exp(exp, &SimCodeFunction::contextSimulationDiscrete(), &mut pre, d)?;
    let assignment = if Expression::isArrayType(&Expression::r#typeof(exp.clone())?) {
        cat!(&pre, "copy_real_array_data_mem(", &exp_part, ", res+", res_index, ");")
    } else {
        cat!(&pre, "res[", res_index, "] = ", &exp_part, ";")
    };
    equation_with_profile(w, &istr(eq_index), &assignment)
}

pub(crate) fn equation_generic_assign(
    w: &mut W,
    eq: &Ref<Eq>,
    ctx: &Context,
    d: &mut Decls,
    prefix: &str,
) -> Result<()> {
    let jac = if let Context::JACOBIAN_CONTEXT { .. } = ctx {
        ", jacobian"
    } else {
        ""
    };
    let sub_name = if let Context::JACOBIAN_CONTEXT { name, .. } = ctx {
        cat!("jac_", name, "_")
    } else {
        String::new()
    };
    wr!(w; @modelica_line(&U::eqInfo(eq)?), SNL);
    match &**eq {
        Eq::SES_RESIZABLE_ASSIGN { iters, call_index, .. } => {
            let mut pre = W::buffer();
            let for_iter =
                text(|w| w.try_iter_empty(iters.iter(), "\n", |w, it| for_iterator(w, it, ctx, &mut pre, d, "")))?;
            let for_names = text(|w| {
                w.try_iter_empty(iters.iter(), ", ", |w, it| {
                    wr!(w; for_iterator_name(it, &mut pre, d, "")?);
                    Ok(())
                })
            })?
            .into_string();
            let for_tail = text(|w| {
                w.try_iter_empty(iters.iter(), "\n", |w, _| {
                    w.lit("}");
                    Ok(())
                })
            })?;
            wr!(w;
                in 2 {
                    &for_iter, SNL,
                    &pre, SNL,
                    "genericCall_", &sub_name, *call_index, "(data, threadData", jac, ", equationIndexes, ",
                    &for_names, "); /*", symbol_name(prefix, "genericCall"), "*/\n",
                    &for_tail
                }
            );
        }
        Eq::SES_GENERIC_ASSIGN {
            scal_indices,
            call_index,
            ..
        } => {
            let idx_len = scal_indices.len();
            wr!(w;
                "const int idx_lst[", idx_len, "] = {", join(scal_indices.iter(), ", ", |idx| Ok(istr(*idx)))?,
                "};\n"
                "for(int i=0; i<", idx_len, "; i++)\n",
                in 2 {
                    "genericCall_", &sub_name, *call_index, "(data, threadData", jac,
                    ", equationIndexes, idx_lst[i]); /*", symbol_name(prefix, "genericCall"), "*/"
                }
            );
        }
        _ => {}
    }
    w.soft_nl();
    end_modelica_line(w)
}

pub(crate) fn equation_entwined_assign(w: &mut W, eq: &Ref<Eq>, ctx: &Context, d: &mut Decls) -> Result<()> {
    wr!(w; @modelica_line(&U::eqInfo(eq)?), SNL);
    match &**eq {
        Eq::SES_ENTWINED_ASSIGN {
            direction: 0,
            single_calls,
            call_order,
            ..
        } => {
            let call_num = single_calls.len();
            let call_order_len = call_order.len();
            wr!(w;
                "int call_indices[", call_num, "] = {", join(single_calls.iter(), ", ", |_| Ok("0"))?, "};\n"
                "const int call_order[", call_order_len, "] = {",
                join(call_order.iter(), ", ", |idx| Ok(istr(*idx)))?, "};\n"
            );
            w.try_lines(single_calls.iter(), |w, call| {
                wr!(w; entwined_single_call_indices(call)?);
                Ok(())
            })?;
            wr!(w;
                SNL,
                "for(int i=0; i<", call_order_len, "; i++)\n"
                "{\n"
                "  switch(call_order[i])\n"
                "  {\n"
            );
            w.try_indent(2, |w| {
                w.try_iter_idx(single_calls.iter(), 0, "\n", |w, i0, call| {
                    entwined_single_call(w, call, i0, ctx, d)
                })?;
                wr!(w;
                    SNL,
                    "  default:\n",
                    in 4 {
                        "raiseStreamPrint(threadData, \"Call index %d at pos %d unknown for: ",
                        @modelica_line(&U::eqInfo(eq)?), "\", call_order[i], i);\n"
                        "break;\n"
                    },
                    "}\n"
                );
                Ok(())
            })?;
            w.lit("}");
        }
        Eq::SES_ENTWINED_ASSIGN {
            single_calls,
            start_shifts,
            stop_shifts,
            call_order,
            offsets,
            direction,
            ..
        } => {
            let mut pre = W::buffer();
            let ranges = text(|w| {
                let calls = single_calls.iter().zip(start_shifts.iter().zip(stop_shifts.iter()));
                w.try_iter_idx(calls, 0, "\n", |w, i0, (call, (start, stop))| {
                    wr!(w; entwined_range(call, i0, *start, *stop, ctx, &mut pre, d)?);
                    Ok(())
                })
            })?;
            let periods = text(|w| {
                w.try_iter(call_order.iter().zip(offsets.iter()), "\n", |w, (c, offset)| {
                    entwined_periods(w, *c, *offset, *direction)
                })
            })?;
            let single_calls: Vec<_> = single_calls.iter().collect();
            let calls = text(|w| {
                w.try_iter_idx(call_order.iter().zip(offsets.iter()), 0, "\n", |w, i0, (c, offset)| {
                    entwined_resizable_call(w, single_calls[*c as usize], *c, i0, *offset, eq, ctx, d)
                })
            })?;
            wr!(w;
                &pre, SNL,
                &ranges, SNL,
                "modelica_integer k_lo = 0, k_hi = -1, i_;\n",
                &periods, SNL,
                "for(modelica_integer k_ = k_lo; k_ <= k_hi; k_++)\n"
                "{\n",
                in 2 { &calls, SNL },
                "}"
            );
        }
        _ => {}
    }
    w.soft_nl();
    end_modelica_line(w)
}

pub(crate) fn equation_algorithm(w: &mut W, eq: &Ref<Eq>, ctx: &Context, d: &mut Decls) -> Result<()> {
    match &**eq {
        Eq::SES_INVERSE_ALGORITHM {
            insideNonLinearSystem: true,
            statements,
            ..
        }
        | Eq::SES_ALGORITHM { statements, .. } => {
            w.try_lines(statements.iter(), |w, stmt| alg_statement(w, stmt, ctx, d))?;
        }
        Eq::SES_INVERSE_ALGORITHM {
            knownOutputCrefs,
            statements,
            ..
        } => {
            let backup_known = text(|w| {
                w.try_iter_idx(knownOutputCrefs.iter(), 0, "\n", |w, i0, cr| {
                    wr!(d.vars; cref_type(cr)?, " OLD_", i0, ";\n");
                    wr!(w; "OLD_", i0, " = ", cref(cr, "")?, ";");
                    Ok(())
                })
            })?;
            let stmts = text(|w| w.try_lines(statements.iter(), |w, stmt| alg_statement(w, stmt, ctx, d)))?;
            let restore_known_vars = text(|w| {
                w.try_iter_idx(knownOutputCrefs.iter(), 0, "\n", |w, i0, cr| {
                    wr!(w; cref(cr, "")?, " = OLD_", i0, ";");
                    Ok(())
                })
            })?;
            wr!(w;
                "/* backup outputs of the algorithm */\n",
                &backup_known, SNL,
                "/* algrithm it self */\n",
                &stmts, SNL,
                "/* restore outputs of the algorithm */\n",
                &restore_known_vars
            );
        }
        _ => {}
    }
    Ok(())
}

pub(crate) fn equation_when(w: &mut W, eq: &Ref<Eq>, ctx: &Context, d: &mut Decls) -> Result<()> {
    match &**eq {
        Eq::SES_WHEN {
            whenStmtLst,
            conditions,
            elseWhen: None,
            ..
        } => {
            let help_if: Str = if conditions.is_empty() {
                "0".into()
            } else {
                join(conditions.iter(), " || ", |e| {
                    Ok(cat!("(", cref(e, "")?, " && !", cref_pre(e)?, " /* edge */)"))
                })?
                .into()
            };
            let assign = text(|w| when_operators(w, whenStmtLst, ctx, d))?;
            wr!(w;
                "if(", &help_if, ")\n"
                "{\n",
                in 2 {
                    @modelica_line(&U::eqInfo(eq)?), SNL,
                    &assign, SNL,
                    @end_modelica_line(), SNL
                },
                "}"
            );
        }
        Eq::SES_WHEN {
            whenStmtLst,
            conditions,
            elseWhen: Some(else_when_eq),
            ..
        } => {
            let help_if: Str = if conditions.is_empty() {
                "0".into()
            } else {
                join(conditions.iter(), " || ", |e| {
                    Ok(cat!("(", cref(e, "")?, " && !", cref_pre(e)?, " /* edge */)"))
                })?
                .into()
            };
            let assign = text(|w| when_operators(w, whenStmtLst, ctx, d))?;
            let else_when = text(|w| equation_else_when(w, else_when_eq, ctx, d))?;
            wr!(w;
                "if(", &help_if, ")\n"
                "{\n",
                in 2 {
                    @modelica_line(&U::eqInfo(eq)?), SNL,
                    &assign, SNL,
                    @end_modelica_line(), SNL
                },
                "}\n",
                &else_when
            );
        }
        _ => {}
    }
    Ok(())
}

pub(crate) fn equation_else_when(w: &mut W, eq: &Ref<Eq>, ctx: &Context, d: &mut Decls) -> Result<()> {
    match &**eq {
        Eq::SES_WHEN {
            whenStmtLst,
            conditions,
            elseWhen: None,
            ..
        } => {
            let help_if = join(conditions.iter(), " || ", |e| {
                Ok(cat!("(", cref(e, "")?, " && !", cref_pre(e)?, " /* edge */)"))
            })?;
            let assign = text(|w| when_operators(w, whenStmtLst, ctx, d))?;
            if !conditions.is_empty() {
                wr!(w;
                    "else if(", &help_if, ")\n"
                    "{\n",
                    in 2 {
                        @modelica_line(&U::eqInfo(eq)?), SNL,
                        &assign, SNL,
                        @end_modelica_line(), SNL
                    },
                    "}"
                );
            }
        }
        Eq::SES_WHEN {
            whenStmtLst,
            conditions,
            elseWhen: Some(else_when_eq),
            ..
        } => {
            let help_if = join(conditions.iter(), " || ", |e| {
                Ok(cat!("(", cref(e, "")?, " && !", cref_pre(e)?, " /* edge */)"))
            })?;
            let assign = text(|w| when_operators(w, whenStmtLst, ctx, d))?;
            let else_when = text(|w| equation_else_when(w, else_when_eq, ctx, d))?;
            let body = if !conditions.is_empty() {
                txt!(
                    "else if(", &help_if, ")\n"
                    "{\n",
                    in 2 {
                        @modelica_line(&U::eqInfo(eq)?), SNL,
                        &assign, SNL,
                        @end_modelica_line(), SNL
                    },
                    "}"
                )
            } else {
                W::buffer()
            };
            wr!(w; &body, SNL, &else_when);
        }
        _ => {}
    }
    Ok(())
}

pub(crate) fn when_operators(w: &mut W, when_ops: &List<WhenOperator>, ctx: &Context, d: &mut Decls) -> Result<()> {
    let body = text(|w| {
        w.try_lines(when_ops.iter(), |w, when_op| {
            match when_op {
                WhenOperator::ASSIGN { left: lhs, right, .. } if let E::CREF { .. } = &**lhs => {
                    when_assign(w, lhs, &Expression::r#typeof(right.clone())?, right, ctx, d)?;
                }
                WhenOperator::ASSIGN { left, right, .. } if let E::TUPLE { PR: exp_lst } = &**left => {
                    tuple_assign(w, exp_lst, right, ctx, d)?;
                }
                WhenOperator::REINIT { value, stateVar, .. } => {
                    let mut pre = W::buffer();
                    let val = dae_exp(value, &SimCodeFunction::contextSimulationDiscrete(), &mut pre, d)?;
                    let lhs = if let T::T_ARRAY { .. } = &*CR::crefTypeConsiderSubs(stateVar)? {
                        cat!("copy_real_array_data_mem(", &val, ", &", cref(stateVar, "")?, ");")
                    } else {
                        cat!(cref(stateVar, "")?, " = ", &val, ";")
                    };
                    wr!(w;
                        &pre, SNL,
                        &lhs, SNL,
                        "infoStreamPrint(OMC_LOG_EVENTS, 0, \"reinit ", U::crefStrNoUnderscore(stateVar.clone())?,
                        " = ", cref_to_printf_arg(stateVar)?, "\", ", cref(stateVar, "")?, ");\n"
                        "data->simulationInfo->needToIterate = 1;"
                    );
                }
                WhenOperator::TERMINATE { message, source } => {
                    let mut pre = W::buffer();
                    let msg_var = dae_exp(message, &SimCodeFunction::contextSimulationDiscrete(), &mut pre, d)?;
                    wr!(w;
                        &pre, SNL,
                        "FILE_INFO info = {", info_args(&ElementSource::getElementSourceFileInfo(source.clone()))?,
                        "};\n"
                        "omc_terminate(info, \"%s\", omc_string_data(", &msg_var, "));"
                    );
                }
                WhenOperator::ASSERT {
                    source,
                    condition,
                    message,
                    level,
                } => {
                    assert_common(
                        w,
                        condition,
                        &L::fill(message.clone(), 1),
                        level,
                        &SimCodeFunction::contextSimulationWhenBody(),
                        d,
                        &source.info,
                    )?;
                }
                WhenOperator::NORETCALL { exp, .. } => {
                    let mut pre = W::buffer();
                    let exp_part = dae_exp(exp, &SimCodeFunction::contextSimulationDiscrete(), &mut pre, d)?;
                    wr!(w;
                        &pre, SNL,
                        when (!Util::isCIdentifier(ArcStr::from(&*exp_part))) { &exp_part, ";" }
                    );
                }
                _ => {}
            }
            Ok(())
        })
    })?;
    wr!(w; &body);
    Ok(())
}

pub(crate) fn when_assign(
    w: &mut W,
    left: &Ref<E>,
    ty: &Ref<T>,
    right: &Ref<E>,
    ctx: &Context,
    d: &mut Decls,
) -> Result<()> {
    match &**ty {
        T::T_ARRAY { .. } => {
            let mut pre = W::buffer();
            let exp_part = dae_exp(right, ctx, &mut pre, d)?;
            let assign = text(|w| alg_stmt_assign_arr_with_rhs_exp_str(w, left, &exp_part, ctx, &mut pre, d))?;
            wr!(w; &pre, SNL, &assign);
        }
        T::T_COMPLEX {
            complexClassType: State::RECORD { .. },
            ..
        } => {
            if let E::CREF { componentRef: cr, ty } = &**left {
                let mut pre = W::buffer();
                let assign = text(|w| assign_rhs_exp_to_record_cref(w, cr, right, ty, ctx, &mut pre, d))?;
                wr!(w; &pre, SNL, &assign);
            } else {
                wr!(w;
                    error(
                        &cat!(
                            "No runtime support for this record assignment: ", exp_str(left)?, " = ",
                            exp_str(right)?
                        )
                    )?
                );
            }
        }
        T::T_STRING { .. } => {
            let mut pre = W::buffer();
            let var_part = dae_exp(left, ctx, &mut pre, d)?;
            let exp = dae_exp(right, ctx, &mut pre, d)?;
            wr!(w; &pre, SNL, "omc_string_store(&(", &var_part, "), ", &exp, ");");
        }
        _ => {
            let mut pre = W::buffer();
            let var_part = dae_exp(left, ctx, &mut pre, d)?;
            let exp = dae_exp(right, ctx, &mut pre, d)?;
            wr!(w; &pre, SNL, &var_part, " = ", &exp, ";");
        }
    }
    Ok(())
}

pub(crate) fn equation_if_equation_assign(
    w: &mut W,
    eq: &Ref<Eq>,
    ctx: &Context,
    d: &mut Decls,
    eqns_decls: &mut W,
    prefix: &str,
) -> Result<()> {
    if let Eq::SES_IFEQUATION {
        ifbranches, elsebranch, ..
    } = &**eq
    {
        let mut pre = W::buffer();
        let if_equation = text(|w| {
            w.try_iter_idx(ifbranches.iter(), 0, "\n", |w, index0, (e, eqns)| {
                let condition = dae_exp(e, ctx, &mut pre, &mut Decls::new(d.vars, d.frees, eqns_decls))?;
                eqns_decls.try_lines(eqns.iter(), |w, eqn| equation_impl(w, -1, -1, eqn, ctx, prefix))?;
                match index0 {
                    0 => {
                        wr!(w; "if(", &condition, ")");
                    }
                    _ => {
                        wr!(w; "else if(", &condition, ")");
                    }
                }
                wr!(w;
                    SNL,
                    "{\n",
                    in 2 { @equations_call(eqns, prefix, ctx, "", true, eqns_decls), SNL },
                    "}"
                );
                Ok(())
            })
        })?;
        eqns_decls.try_lines(elsebranch.iter(), |w, eqn| equation_impl(w, -1, -1, eqn, ctx, prefix))?;
        wr!(w;
            &pre, SNL,
            &if_equation, "else\n"
            "{\n",
            in 2 { @equations_call(elsebranch, prefix, ctx, "", true, eqns_decls), SNL },
            "}"
        );
    }
    Ok(())
}

pub(crate) fn sim_eq_attr_is_discrete_kind(eq: &Ref<Eq>) -> Result<&'static str> {
    match &**eq {
        Eq::SES_RESIDUAL { eqAttr, .. }
        | Eq::SES_FOR_RESIDUAL { eqAttr, .. }
        | Eq::SES_GENERIC_RESIDUAL { eqAttr, .. }
        | Eq::SES_SIMPLE_ASSIGN { eqAttr, .. }
        | Eq::SES_SIMPLE_ASSIGN_CONSTRAINTS { eqAttr, .. }
        | Eq::SES_ARRAY_CALL_ASSIGN { eqAttr, .. }
        | Eq::SES_RESIZABLE_ASSIGN { eqAttr, .. }
        | Eq::SES_GENERIC_ASSIGN { eqAttr, .. }
        | Eq::SES_ENTWINED_ASSIGN { eqAttr, .. }
        | Eq::SES_IFEQUATION { eqAttr, .. }
        | Eq::SES_ALGORITHM { eqAttr, .. }
        | Eq::SES_LINEAR { eqAttr, .. }
        | Eq::SES_NONLINEAR { eqAttr, .. }
        | Eq::SES_MIXED { eqAttr, .. }
        | Eq::SES_WHEN { eqAttr, .. }
        | Eq::SES_FOR_LOOP { eqAttr, .. } => eq_attribute_is_discrete_kind(eqAttr),
        Eq::SES_ALIAS { .. } => Ok("0"),
        _ => Ok(""),
    }
}

pub(crate) fn eq_attribute_is_discrete_kind(eq_att: &BackendDAE::EquationAttributes) -> Result<&'static str> {
    eq_is_discrete_kind(&eq_att.kind)
}

pub(crate) fn eq_is_discrete_kind(eq_kind: &BackendDAE::EquationKind) -> Result<&'static str> {
    if let BackendDAE::EquationKind::DISCRETE_EQUATION { .. } = eq_kind {
        Ok("1")
    } else {
        Ok("0")
    }
}

pub(crate) fn sim_eq_attr_eval(eq: &Ref<Eq>) -> Result<String> {
    match &**eq {
        Eq::SES_RESIDUAL { eqAttr, .. }
        | Eq::SES_FOR_RESIDUAL { eqAttr, .. }
        | Eq::SES_GENERIC_RESIDUAL { eqAttr, .. }
        | Eq::SES_SIMPLE_ASSIGN { eqAttr, .. }
        | Eq::SES_SIMPLE_ASSIGN_CONSTRAINTS { eqAttr, .. }
        | Eq::SES_ARRAY_CALL_ASSIGN { eqAttr, .. }
        | Eq::SES_RESIZABLE_ASSIGN { eqAttr, .. }
        | Eq::SES_GENERIC_ASSIGN { eqAttr, .. }
        | Eq::SES_ENTWINED_ASSIGN { eqAttr, .. }
        | Eq::SES_IFEQUATION { eqAttr, .. }
        | Eq::SES_ALGORITHM { eqAttr, .. }
        | Eq::SES_LINEAR { eqAttr, .. }
        | Eq::SES_NONLINEAR { eqAttr, .. }
        | Eq::SES_MIXED { eqAttr, .. }
        | Eq::SES_WHEN { eqAttr, .. }
        | Eq::SES_FOR_LOOP { eqAttr, .. } => eq_attributes_eval(eqAttr),
        Eq::SES_ALIAS { .. } => Ok("evalStages = 0+1+2+8;".to_string()),
        _ => Ok(String::new()),
    }
}

pub(crate) fn eq_attributes_eval(eq_att: &BackendDAE::EquationAttributes) -> Result<String> {
    eq_eval(&eq_att.evalStages)
}

pub(crate) fn eq_eval(eq_eval_: &BackendDAE::EvaluationStages) -> Result<String> {
    let dy = if eq_eval_.dynamicEval { "+1" } else { "" };
    let al = if eq_eval_.algebraicEval { "+2" } else { "" };
    let zc = if eq_eval_.zerocrossEval { "+4" } else { "" };
    let di = if eq_eval_.discreteEval { "+8" } else { "" };
    Ok(cat!("evalStages = 0", dy, al, zc, di, ";"))
}
