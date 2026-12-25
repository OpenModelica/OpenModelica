//! Assertions.

use super::prelude::*;

pub(crate) fn info_args(info: &SourceInfo) -> Result<String> {
    Ok(cat!(
        "\"",
        Util::escapeModelicaStringToCString(Testsuite::friendly(info.fileName.clone())?),
        "\",",
        info.lineNumberStart,
        ",",
        info.columnNumberStart,
        ",",
        info.lineNumberEnd,
        ",",
        info.columnNumberEnd,
        ",",
        if info.isReadOnly { "1" } else { "0" }
    ))
}

pub(crate) fn assert_common(
    w: &mut W,
    condition: &Ref<E>,
    messages: &List<Ref<E>>,
    level: &Ref<E>,
    ctx: &Context,
    d: &mut Decls,
    info: &SourceInfo,
) -> Result<()> {
    let mut pre_exp_cond = W::buffer();
    let cond_var = dae_exp(condition, ctx, &mut pre_exp_cond, d)?;
    let mut pre_exp_msg = W::buffer();
    let msg_var = join(messages.iter(), ", ", |message| {
        exp_to_format_string(message, ctx, &mut pre_exp_msg, d)
    })?;
    let addional_func_name = if let Context::FUNCTION_CONTEXT { .. } = ctx {
        ""
    } else {
        "_withEquationIndexes"
    };
    let assert_exp_str = Util::escapeModelicaStringToCString(exp_str(condition)?);
    let mut pre_exp_values = W::buffer();
    let message_only = match ctx {
        Context::FUNCTION_CONTEXT { assert_function, .. } if assert_function.is_empty() => true,
        Context::FUNCTION_CONTEXT { assert_inputs, .. } if assert_inputs.is_empty() => {
            // assert(false, msg) in a function without inputs, such as
            // Modelica.Utilities.Streams.error.
            matches!(&**condition, E::BCONST { bool: false })
        }
        _ => false,
    };
    let value_fmt = if !message_only {
        join(Expression::assertConditionValues(condition.clone())?.iter(), "", |e| {
            Ok(cat!(", ", assert_value_format(e)?))
        })?
    } else {
        String::new()
    };
    let value_args = if !message_only {
        join(Expression::assertConditionValues(condition.clone())?.iter(), "", |e| {
            Ok(cat!(", ", assert_value_arg(e, ctx, &mut pre_exp_values, d)?))
        })?
    } else {
        String::new()
    };
    let info_text_context = cat!(
        "\"The following assertion has been violated %sat time %f\\n(%s", &value_fmt,
        ") --> \\\"%s\\\"\", initial() ? \"during initialization \" : \"\", data->localData[0]->timeValue, "
        "assert_cond",
        &value_args, ", ", &msg_var
    );
    let omc_assert_func = if let E::ENUM_LITERAL { index: 1, .. } = &**level {
        cat!("omc_assert_warning", addional_func_name, "(")
    } else {
        cat!("omc_assert", addional_func_name, "(threadData, ")
    };
    // A violated assert leaves the frame; a warning carries on.
    let rethrow = if let E::ENUM_LITERAL { index: 1, .. } = &**level {
        W::buffer()
    } else {
        txt!(NL, "data->simulationInfo->needToReThrow = 1;")
    };
    let assert_check = if let E::ENUM_LITERAL { index: 1, .. } = &**level {
        W::buffer()
    } else {
        text(|w| error_check(w, ctx))?
    };
    // A when-body runs only at its event, which would excuse a held error.
    let never_held = if let Context::SIMULATION_CONTEXT { whenBody: true, .. } = ctx {
        !matches!(&**level, E::ENUM_LITERAL { index: 1, .. })
    } else {
        false
    };
    // A warning of the end of a step waits for the event location (holdWarnings),
    // except in a when-body, which runs only at its event.
    let hold_warning = matches!(&**level, E::ENUM_LITERAL { index: 1, .. })
        && !matches!(ctx, Context::SIMULATION_CONTEXT { whenBody: true, .. });
    let warning_triggered = temp_decl_zero("static int", d.vars)?;
    let assert_code = if let Context::FUNCTION_CONTEXT {
        assert_function,
        assert_inputs,
        ..
    } = ctx
    {
        if message_only {
            txt!(
                "FILE_INFO info = {",
                info_args(info)?,
                "};\n",
                &omc_assert_func,
                "info, \"%s\", ",
                &msg_var,
                ");\n",
                &assert_check
            )
        } else {
            let fn_fmt =
                ArcStr::from(&*Util::escapeModelicaStringToCString(assert_function.clone()).replace("%", "%%"));
            let input_fmt = join(assert_inputs.iter(), ", ", |e| assert_value_format(e))?;
            let input_args = join(assert_inputs.iter(), "", |e| {
                Ok(cat!(", ", assert_value_arg(e, ctx, &mut pre_exp_values, d)?))
            })?;
            txt!(
                "const char* assert_cond = \"(", &assert_exp_str, ")\";\n"
                "FILE_INFO info = {", info_args(info)?, "};\n",
                &omc_assert_func, "info, \"The following assertion has been violated in function ", &fn_fmt, "(",
                &input_fmt, ")\\n(%s", &value_fmt, ") --> \\\"%s\\\"\"", &input_args, ", assert_cond", &value_args,
                ", ", &msg_var, ");\n",
                &assert_check
            )
        }
    } else if never_held {
        txt!(
            "const char* assert_cond = \"(", &assert_exp_str, ")\";\n"
            "FILE_INFO info = {", info_args(info)?, "};\n",
            &omc_assert_func, "info, equationIndexes, ", &info_text_context, ");\n",
            &assert_check
        )
    } else if hold_warning {
        txt!(
            "const char* assert_cond = \"(", &assert_exp_str, ")\";\n"
            "if (data->simulationInfo->holdWarnings) {\n"
            "  data->simulationInfo->holdWarnings = 2;\n"
            "} else if (data->simulationInfo->noThrowAsserts) {\n",
            in 2 {
                "FILE_INFO info = {", info_args(info)?, "};\n"
                "infoStreamPrintWithEquationIndexes(OMC_LOG_ASSERT, info, 0, equationIndexes, ", &info_text_context,
                ");\n",
                &warning_triggered, " = 1;", SNL
            },
            "} else {\n",
            in 2 {
                "FILE_INFO info = {", info_args(info)?, "};\n",
                &omc_assert_func, "info, equationIndexes, ", &info_text_context, ");\n",
                &warning_triggered, " = 1;", SNL
            },
            "}"
        )
    } else {
        txt!(
            "const char* assert_cond = \"(", &assert_exp_str, ")\";\n"
            "if (data->simulationInfo->noThrowAsserts) {\n",
            in 2 {
                "FILE_INFO info = {", info_args(info)?, "};\n"
                "infoStreamPrintWithEquationIndexes(OMC_LOG_ASSERT, info, 0, equationIndexes, ", &info_text_context,
                ");", &rethrow, SNL
            },
            "} else {\n",
            in 2 {
                "FILE_INFO info = {", info_args(info)?, "};\n",
                &omc_assert_func, "info, equationIndexes, ", &info_text_context, ");\n",
                &assert_check, SNL
            },
            "}"
        )
    };
    let trigger_if = if let E::ENUM_LITERAL { index: 1, .. } = &**level {
        txt!("if(!", &warning_triggered, ")\n")
    } else {
        W::buffer()
    };
    let trigger_var_set = if hold_warning && !matches!(ctx, Context::FUNCTION_CONTEXT { .. }) {
        // The branches above set it when they write the warning.
        W::buffer()
    } else if let E::ENUM_LITERAL { index: 1, .. } = &**level {
        txt!(&warning_triggered, " = 1;\n")
    } else {
        W::buffer()
    };
    wr!(w;
        &trigger_if, SNL,
        "{\n",
        in 2 {
            &pre_exp_cond, SNL,
            "if(!", &cond_var, ")\n"
            "{\n",
            in 2 {
                &pre_exp_msg, SNL,
                &pre_exp_values, SNL,
                "{\n",
                in 2 { &assert_code, SNL },
                "}\n",
                &trigger_var_set, SNL
            },
            "}\n"
        },
        "}\n"
    );
    Ok(())
}

pub(crate) fn assert_value_format(exp: &Ref<E>) -> Result<String> {
    let name = ArcStr::from(&*Util::escapeModelicaStringToCString(exp_str(exp)?).replace("%", "%%"));
    match &*Expression::r#typeof(exp.clone())? {
        T::T_REAL { .. } => Ok(cat!(&name, "=%.16g")),
        T::T_INTEGER { .. } => Ok(cat!(&name, "=\"OMC_INT_FORMAT\"")),
        _ => Ok(cat!(&name, "=%s")),
    }
}

pub(crate) fn assert_value_arg(exp: &Ref<E>, ctx: &Context, pre: &mut W, d: &mut Decls) -> Result<String> {
    let v = dae_exp(exp, ctx, pre, d)?;
    match &*Expression::r#typeof(exp.clone())? {
        T::T_REAL { .. } => Ok(cat!("(double) ", &v)),
        T::T_INTEGER { .. } => Ok(cat!("(modelica_integer) ", &v)),
        _ => Ok(cat!(&v, " ? \"true\" : \"false\"")),
    }
}

pub(crate) fn exp_to_format_string(exp: &Ref<E>, ctx: &Context, pre: &mut W, d: &mut Decls) -> Result<String> {
    Ok(cat!("omc_string_data(", dae_exp(exp, ctx, pre, d)?, ")"))
}

pub(crate) fn assert_common_var(
    w: &mut W,
    cond_var: &str,
    msg_var: &str,
    ctx: &Context,
    info: &SourceInfo,
) -> Result<()> {
    match ctx {
        // OpenCL has no variadic arguments, so the message is a single string.
        Context::FUNCTION_CONTEXT { is_parallel: true, .. } => {
            wr!(w;
                "if(!(", cond_var, "))\n"
                "{\n"
                "  omc_assert(threadData, omc_dummyFileInfo, \"Common assertion failed\");\n"
                "}"
            );
        }
        Context::FUNCTION_CONTEXT { .. } => {
            wr!(w;
                "if(!(", cond_var, "))\n"
                "{\n",
                in 2 {
                    "FILE_INFO info = {", info_args(info)?, "};\n"
                    "omc_assert(threadData, info, ", msg_var, ");\n",
                    @error_check(ctx), SNL
                },
                "}"
            );
        }
        _ => {
            wr!(w;
                "if(!(", cond_var, "))\n"
                "{\n"
                "  if (data->simulationInfo->noThrowAsserts) {\n",
                in 4 {
                    "FILE_INFO info = {", info_args(info)?, "};\n"
                    "infoStreamPrintWithEquationIndexes(OMC_LOG_ASSERT, info, 0, equationIndexes, \"The following "
                    "assertion has been violated %sat time %f\", initial() ? \"during initialization \" : \"\", "
                    "data->localData[0]->timeValue);\n"
                    "data->simulationInfo->needToReThrow = 1;\n"
                },
                "  } else {\n",
                in 4 {
                    "FILE_INFO info = {", info_args(info)?, "};\n"
                    "omc_assert_warning(info, \"The following assertion has been violated %sat time %f\", "
                    "initial() ? \"during initialization \" : \"\", data->localData[0]->timeValue);\n"
                    "raiseStreamPrintWithEquationIndexes(threadData, info, equationIndexes, ", msg_var, ");\n",
                    @error_check(ctx), SNL
                },
                "  }\n"
                "}"
            );
        }
    }
    Ok(())
}

pub(crate) fn function_assertsfor_check(
    w: &mut W,
    alg_and_eq_asserts_equations: &List<Ref<Eq>>,
    prefix: &str,
) -> Result<()> {
    w.try_lines(alg_and_eq_asserts_equations.iter(), |w, eq| {
        equation_impl(w, None, eq, &SimCodeFunction::contextSimulationDiscrete(), prefix)
    })?;
    wr!(w;
        SNL,
        "/* function to check assert after a step is done */\n"
        "int ", symbol_name(prefix, "checkForAsserts"), "(DATA *data, threadData_t *threadData)\n"
        "{\n"
    );
    w.try_indent(2, |w| {
        if !alg_and_eq_asserts_equations.is_empty() {
            wr!(w;
                "static const struct {long var; modelica_real lo, hi; void (*eq)(DATA*, threadData_t*);} asserts[",
                alg_and_eq_asserts_equations.len(), "] = {\n"
            );
            w.try_indent(2, |w| {
                w.try_iter(alg_and_eq_asserts_equations.iter(), ",\n", |w, eq| {
                    wr!(w; assert_table_entry(eq, prefix)?);
                    Ok(())
                })?;
                w.soft_nl();
                Ok(())
            })?;
            wr!(w;
                "};\n"
                "for (int i = 0; i < ", alg_and_eq_asserts_equations.len(), "; i++) {\n"
                "  if (asserts[i].var >= 0) {\n",
                in 4 {
                    "const modelica_real v = data->localData[0]->realVars[",
                    sim_var_index("real", "Vars", "asserts[i].var")?, "];\n"
                    "if (v >= asserts[i].lo && v <= asserts[i].hi) continue;\n"
                },
                "  }\n"
                "  asserts[i].eq(data, threadData);\n"
                "  if (OMC_ERROR_RAISED()) break;\n"
                "}"
            );
        }
        wr!(w; SNL, "\n" "return 0;\n");
        Ok(())
    })?;
    w.lit("}");
    Ok(())
}

/// A checkForAsserts entry; the equation runs whenever the bounds do not hold.
pub(crate) fn assert_table_entry(eq: &Ref<Eq>, prefix: &str) -> Result<String> {
    let func = cat!(symbol_name(prefix, "eqFunction"), "_", equation_index_general(eq)?);
    let bounds = if let Eq::SES_ALGORITHM { statements, .. } = &**eq
        && let Some([x]) = elems(statements)
        && let S::STMT_ASSERT { cond, .. } = &**x
    {
        if !(config_bool(&Flags::NEW_BACKEND)? && !config_bool(&Flags::SIM_CODE_SCALARIZE)?) {
            match &**cond {
                E::RELATION {
                    exp1: e,
                    operator: Op::GREATEREQ { .. },
                    index,
                    exp2,
                    ..
                } if let E::CREF { .. } = &**e => {
                    if *index == -1 {
                        assert_table_bounds(e, &assert_table_literal(exp2)?, "INFINITY")?
                    } else {
                        String::new()
                    }
                }
                E::RELATION {
                    exp1: e,
                    operator: Op::LESSEQ { .. },
                    index,
                    exp2,
                    ..
                } if let E::CREF { .. } = &**e => {
                    if *index == -1 {
                        assert_table_bounds(e, "-INFINITY", &assert_table_literal(exp2)?)?
                    } else {
                        String::new()
                    }
                }
                E::LBINARY {
                    exp1,
                    operator: Op::AND { .. },
                    exp2: exp22,
                } if let E::RELATION {
                    exp1: e1,
                    operator: Op::GREATEREQ { .. },
                    index,
                    exp2,
                    ..
                } = &**exp1
                    && let E::CREF { componentRef, .. } = &**e1
                    && let E::RELATION {
                        exp1: exp12,
                        operator: Op::LESSEQ { .. },
                        index: r2_index,
                        exp2: r2_exp2,
                        ..
                    } = &**exp22
                    && let E::CREF {
                        componentRef: e2_component_ref,
                        ..
                    } = &**exp12 =>
                {
                    if *index == -1
                        && *r2_index == -1
                        && cref_to_index(componentRef)? == cref_to_index(e2_component_ref)?
                    {
                        assert_table_bounds(e1, &assert_table_literal(exp2)?, &assert_table_literal(r2_exp2)?)?
                    } else {
                        String::new()
                    }
                }
                _ => String::new(),
            }
        } else {
            String::new()
        }
    } else {
        String::new()
    };
    if !bounds.is_empty() {
        Ok(cat!("{", &bounds, ", ", &func, "}"))
    } else {
        Ok(cat!("{-1, 0.0, 0.0, ", &func, "}"))
    }
}

/// Var, lo, hi if the assert reads the variable as the table does.
pub(crate) fn assert_table_bounds(e: &Ref<E>, lo: &str, hi: &str) -> Result<String> {
    if !lo.is_empty() && !hi.is_empty() {
        if let E::CREF { ty, componentRef } = &**e
            && let T::T_REAL { .. } = &**ty
        {
            let simvar = U::cref2simvar(componentRef.clone(), &U::getSimCode()?)?;
            if let AliasVariable::NOALIAS { .. } = &simvar.aliasvar {
                let mut pre = W::buffer();
                let mut l = Locals::default();
                let access = context_cref(
                    componentRef,
                    &SimCodeFunction::contextSimulationDiscrete(),
                    &mut pre,
                    &mut l.d(),
                    "",
                )?;
                let table_access = cat!(
                    "(data->localData[0]->realVars[",
                    sim_var_index("real", "Vars", &istr(simvar.index))?,
                    "]"
                );
                if simvar.index > -1 && access.starts_with(&table_access) {
                    Ok(cat!(simvar.index, ", ", lo, ", ", hi))
                } else {
                    Ok(String::new())
                }
            } else {
                Ok(String::new())
            }
        } else {
            Ok(String::new())
        }
    } else {
        Ok(String::new())
    }
}

pub(crate) fn assert_table_literal(e: &Ref<E>) -> Result<String> {
    match &**e {
        E::RCONST { real } => Ok(realString(*real).to_string()),
        E::UNARY {
            operator: Op::UMINUS { .. },
            exp,
        } if let E::RCONST { real: r } = &**exp => Ok(cat!("(-", realString(*r), ")")),
        _ => Ok(String::new()),
    }
}
