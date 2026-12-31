//! Initial equations, parameters and variable attributes.

use super::prelude::*;

pub(crate) fn function_initial_state_sets(w: &mut W, state_sets: &List<SimCode::StateSet>, prefix: &str) -> Result<()> {
    let body = text(|w| {
        w.try_iter_idx(state_sets.iter(), 0, "\n\n", |w, i1, set| {
            let generated_jac = cat!(
                symbol_name(prefix, "functionJac"),
                &set.jacobianMatrix.matrixName,
                "_column"
            );
            let initial_jac = cat!(
                symbol_name(prefix, "initialAnalyticJacobian"),
                &set.jacobianMatrix.matrixName
            );
            let jac_index = set.jacobianMatrix.jacobianIndex;
            let statesvars = text(|w| {
                w.try_iter_idx(set.states.iter(), 0, "\n", |w, i2, s| {
                    wr!(w; "statesetData[", i1, "].states[", i2, "] = &", cref_var_info(s)?, ";");
                    Ok(())
                })
            })?;
            let statescandidatesvars = text(|w| {
                w.try_iter_idx(set.statescandidates.iter(), 0, "\n", |w, i2, cstate| {
                    wr!(w; "statesetData[", i1, "].statescandidates[", i2, "] = &", cref_var_info(cstate)?, ";");
                    Ok(())
                })
            })?;
            wr!(w;
                "statesetData[", i1, "].nCandidates = ", set.nCandidates, ";\n"
                "statesetData[", i1, "].nStates = ", set.nStates, ";\n"
                "statesetData[", i1, "].nDummyStates = ", set.nCandidates, "-", set.nStates, ";\n"
                "statesetData[", i1, "].states = (VAR_INFO**) calloc(", set.nStates, ",sizeof(VAR_INFO));\n",
                &statesvars, SNL,
                "statesetData[", i1, "].statescandidates = (VAR_INFO**) calloc(", set.nCandidates,
                ",sizeof(VAR_INFO));\n",
                &statescandidatesvars, SNL,
                "statesetData[", i1, "].A = &", cref_var_info(&set.crA)?, ";\n"
                "statesetData[", i1, "].rowPivot = (modelica_integer*) calloc(", set.nCandidates, "-", set.nStates,
                ",sizeof(modelica_integer));\n"
                "statesetData[", i1, "].colPivot = (modelica_integer*) calloc(", set.nCandidates,
                ",sizeof(modelica_integer));\n"
                "statesetData[", i1, "].J = (modelica_real*) calloc(", set.nCandidates, "*(", set.nCandidates, "-",
                set.nStates, "),sizeof(modelica_real));\n"
                "statesetData[", i1, "].analyticalJacobianColumn = ", &generated_jac, ";\n"
                "statesetData[", i1, "].initialAnalyticalJacobian = ", &initial_jac, ";\n"
                "statesetData[", i1, "].jacobianIndex = ", jac_index, ";\n"
                "\n"
            );
            Ok(())
        })
    })?;
    wr!(w;
        "/* funtion initialize state sets */\n"
        "void ", symbol_name(prefix, "initializeStateSets"),
        "(int nStateSets, STATE_SET_DATA* statesetData, DATA *data)\n"
        "{\n",
        in 2 { &body, SNL },
        "}"
    );
    Ok(())
}

pub(crate) fn function_update_bound_variable_attributes(
    w: &mut W,
    start_value_equations: &List<Ref<Eq>>,
    nominal_value_equations: &List<Ref<Eq>>,
    min_value_equations: &List<Ref<Eq>>,
    max_value_equations: &List<Ref<Eq>>,
    prefix: &str,
) -> Result<()> {
    w.try_lines(start_value_equations.iter(), |w, eq| {
        if let Eq::SES_SIMPLE_ASSIGN { .. } = &**eq {
            equation_impl2(w, None, eq, &SimCodeFunction::contextOther(), prefix, true, false)?;
        }
        Ok(())
    })?;
    w.soft_nl();
    w.try_lines(nominal_value_equations.iter(), |w, eq| {
        if let Eq::SES_SIMPLE_ASSIGN { .. } = &**eq {
            function_update_bound_variable_attributes_functions(
                w,
                eq,
                "nominal",
                &SimCodeFunction::contextOther(),
                prefix,
                false,
                false,
            )?;
        }
        Ok(())
    })?;
    w.soft_nl();
    w.try_lines(min_value_equations.iter(), |w, eq| {
        if let Eq::SES_SIMPLE_ASSIGN { .. } = &**eq {
            function_update_bound_variable_attributes_functions(
                w,
                eq,
                "min",
                &SimCodeFunction::contextOther(),
                prefix,
                false,
                false,
            )?;
        }
        Ok(())
    })?;
    w.soft_nl();
    w.try_lines(max_value_equations.iter(), |w, eq| {
        if let Eq::SES_SIMPLE_ASSIGN { .. } = &**eq {
            function_update_bound_variable_attributes_functions(
                w,
                eq,
                "max",
                &SimCodeFunction::contextOther(),
                prefix,
                false,
                false,
            )?;
        }
        Ok(())
    })?;
    wr!(w;
        SNL,
        "OMC_DISABLE_OPT\n"
        "int ", symbol_name(prefix, "updateBoundVariableAttributes"), "(DATA *data, threadData_t *threadData)\n"
        "{\n"
        "  /* min ******************************************************** */\n"
        "  infoStreamPrint(OMC_LOG_INIT, 1, \"updating min-values\");\n"
    );
    w.try_indent(2, |w| {
        w.try_lines(min_value_equations.iter(), |w, eq| {
            if let Eq::SES_SIMPLE_ASSIGN { .. } = &**eq {
                wr!(w; equation_call(eq, prefix, &SimCodeFunction::contextOther())?);
            }
            Ok(())
        })?;
        wr!(w;
            SNL,
            "messageClose(OMC_LOG_INIT);\n"
            "\n"
            "/* max ******************************************************** */\n"
            "infoStreamPrint(OMC_LOG_INIT, 1, \"updating max-values\");\n"
        );
        w.try_lines(max_value_equations.iter(), |w, eq| {
            if let Eq::SES_SIMPLE_ASSIGN { .. } = &**eq {
                wr!(w; equation_call(eq, prefix, &SimCodeFunction::contextOther())?);
            }
            Ok(())
        })?;
        wr!(w;
            SNL,
            "messageClose(OMC_LOG_INIT);\n"
            "\n"
            "/* nominal **************************************************** */\n"
            "infoStreamPrint(OMC_LOG_INIT, 1, \"updating nominal-values\");\n"
        );
        w.try_lines(nominal_value_equations.iter(), |w, eq| {
            if let Eq::SES_SIMPLE_ASSIGN { .. } = &**eq {
                wr!(w; equation_call(eq, prefix, &SimCodeFunction::contextOther())?);
            }
            Ok(())
        })?;
        wr!(w;
            SNL,
            "messageClose(OMC_LOG_INIT);\n"
            "\n"
            "/* start ****************************************************** */\n"
            "infoStreamPrint(OMC_LOG_INIT, 1, \"updating primary start-values\");\n"
        );
        w.try_lines(start_value_equations.iter(), |w, eq| {
            if let Eq::SES_SIMPLE_ASSIGN { .. } = &**eq {
                wr!(w; equation_call(eq, prefix, &SimCodeFunction::contextOther())?);
            }
            Ok(())
        })?;
        wr!(w; SNL, "messageClose(OMC_LOG_INIT);\n" "\n" "return 0;\n");
        Ok(())
    })?;
    w.lit("}");
    Ok(())
}

/// The functions of the equations that bind an attribute, e.g. min.
pub(crate) fn function_update_bound_variable_attributes_functions(
    w: &mut W,
    eq: &Ref<Eq>,
    attribute: &str,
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
        Eq::SES_SIMPLE_ASSIGN { .. } => {
            let ix = equation_index(eq)?;
            let mut l = Locals::default();
            let body = text(|w| {
                function_update_bound_variable_attributes_functions_simple_assign(w, eq, attribute, ctx, &mut l.d())
            })?;
            wr!(w;
                "/*\n",
                @dump_eqs(&L::fill(eq.clone(), 1)), SNL,
                "*/\n",
                &omc_no_opt, if is_static { "static " } else { "" }, "void ", symbol_name(prefix, "eqFunction"),
                "_", &ix, "(DATA *data, threadData_t *threadData)\n"
                "{\n",
                in 2 {
                    "const int equationIndexes[2] = {1,", &ix, "};\n",
                    &l.vars, SNL,
                    @equation_with_profile(&ix, body.str()), SNL,
                    "_return: OMC_LABEL_UNUSED ;\n",
                    &l.frees, SNL
                },
                "}\n"
                "\n"
            );
        }
        Eq::SES_SIMPLE_ASSIGN_CONSTRAINTS { .. } => {
            let ix = equation_index(eq)?;
            let mut l2 = Locals::default();
            let body = text(|w| {
                function_update_bound_variable_attributes_functions_simple_assign(w, eq, attribute, ctx, &mut l2.d())
            })?;
            wr!(w;
                "/*\n",
                @dump_eqs(&L::fill(eq.clone(), 1)), SNL,
                "*/\n",
                &omc_no_opt, if is_static { "static " } else { "" }, "void ", symbol_name(prefix, "eqFunction"),
                "_", &ix, "(DATA *data, threadData_t *threadData)\n"
                "{\n",
                in 2 {
                    "const int equationIndexes[2] = {1,", &ix, "};\n",
                    &l2.vars, SNL,
                    @equation_with_profile(&ix, body.str()), SNL,
                    "_return: OMC_LABEL_UNUSED ;\n",
                    &l2.frees, SNL
                },
                "}\n"
                "\n"
            );
        }
        _ => {
            w.lit("NOT IMPLEMENTED EQUATION equation_");
        }
    }
    Ok(())
}

pub(crate) fn function_update_bound_variable_attributes_functions_simple_assign(
    w: &mut W,
    eq: &Ref<Eq>,
    attribute: &str,
    ctx: &Context,
    d: &mut Decls,
) -> Result<()> {
    match &**eq {
        Eq::SES_SIMPLE_ASSIGN { exp, cref: cr, .. } | Eq::SES_SIMPLE_ASSIGN_CONSTRAINTS { exp, cref: cr, .. } => {
            let mut pre = W::buffer();
            let exp_part = dae_exp(exp, ctx, &mut pre, d)?;
            let post_exp = if CR::isStartCref(cr) {
                text(|w| {
                    wr!(w;
                        cref(&CR::popCref(cr.clone()), "")?, " = ", cref(cr, "")?, ";\n",
                        when (is_printable_cref_type(&CR::popCref(cr.clone()))?) {
                            "infoStreamPrint(OMC_LOG_INIT_V, 0, \"updated start value: %s(start=",
                            cref_to_printf_arg(&CR::popCref(cr.clone()))?, ")\",\n",
                            in 2 {
                                cref_var_info(&CR::popCref(cr.clone()))?, ".name,\n"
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
            let ty = cref_ctype_short(cr)?;
            let field: Str = if attribute == "nominal" {
                "positiveNominal".into()
            } else {
                attribute.to_string().into()
            };
            let is_array = Expression::isArrayType(&Expression::r#typeof(exp.clone())?);
            // In scalarized code an array value is for the elements of an array, which have
            // consecutive entries from the one of `cr`, the first element.
            let elements = is_array && U::getSimCode()?.scalarized;
            let (attrs, info, dimension): (Str, Str, Str) = if elements {
                ("v->attribute".into(), "v->info".into(), "v->dimension".into())
            } else {
                (
                    cref_attributes(cr)?,
                    cref_var_info(cr)?.into(),
                    cref_var_dimension(cr)?.into(),
                )
            };
            let attr = cat!(&attrs, ".", &field);
            let len: Str = if is_array && !elements {
                cat!("base_array_nr_of_elements(", &exp_part, ")").into()
            } else {
                "1".into()
            };
            let set_attribute = text(|w| {
                wr!(w;
                    "if (base_array_nr_of_elements(", &attr, ") != ", &len, ") {\n",
                    in 2 {
                        "omc_array_release(&", &attr, ");\n"
                        "simple_alloc_1d_", &ty, "_array(&", &attr, ", ", &len, ");\n"
                    },
                    "}\n"
                );
                if elements {
                    wr!(w; "put_", &ty, "_element(", &ty, "_get(values, k), 0, &", &attr, ");");
                } else if is_array {
                    wr!(w;
                        "copy_", &ty, "_array_data_mem(", &exp_part, ", (modelica_", &ty, "*) ", &attr, ".data);"
                    );
                } else {
                    wr!(w; "put_", &ty, "_element(", &exp_part, ", 0, &", &attr, ");");
                }
                wr!(w;
                    SNL,
                    when (attribute == "nominal") {
                        "normalizeNominal(&", &attrs, ", ", &info, ".name);"
                    }
                );
                Ok(())
            })?;
            let update_eqs = match attribute {
                "nominal" | "min" | "max" => {
                    txt!(
                        &set_attribute, SNL,
                        "\n"
                        "if (omc_useStream[OMC_LOG_INIT_V]) {\n",
                        in 2 {
                            "char ", attribute, "_buffer[2048];\n",
                            &ty, "_vector_to_string(&", &attr, ", ", &dimension,
                            ".numberOfDimensions == 0, ", attribute, "_buffer, 2048);\n"
                            "infoStreamPrint(OMC_LOG_INIT_V, 0, \"%s(", attribute, "=%s)\",\n",
                            in 2 {
                                &info, ".name,\n",
                                attribute, "_buffer);\n"
                            }
                        },
                        "}"
                    )
                }
                _ => txt!(error(&cat!(
                    "Attribute ",
                    attribute,
                    " not handled by functionUpdateBoundVariableAttributesFunctionsSimpleAssign!"
                ))?),
            };
            let update_eqs = if elements {
                let simvar = U::cref2simvar(cr.clone(), &U::getSimCode()?)?;
                txt!(
                    "base_array_t values = ", &exp_part, ";\n"
                    "for (size_t k = 0; k < base_array_nr_of_elements(values); k++) {\n",
                    in 2 {
                        "STATIC_", ty.to_uppercase(), "_DATA *v = &data->modelData->", var_array_name(&simvar)?,
                        "Data[", simvar.index, "] /* ",
                        cref_c_comment(&simvar, &U::crefStrNoUnderscore(simvar.name.clone())?)?, " */ + k;\n",
                        &update_eqs
                    },
                    "\n}"
                )
            } else {
                update_eqs
            };
            wr!(w;
                @modelica_line(&U::eqInfo(eq)?), SNL,
                &pre, SNL,
                &update_eqs, SNL,
                &post_exp, SNL
            );
            end_modelica_line(w)
        }
        _ => Ok(()),
    }
}

pub(crate) fn function_update_bound_parameters(
    w: &mut W,
    simple_parameter_equations: &List<Ref<Eq>>,
    parameter_equations: &List<Ref<Eq>>,
    file_name_prefix_: &str,
    full_path_prefix: &str,
    prefix: &str,
    sc: &Ref<SimCode::SimCode>,
) -> Result<()> {
    let mut eq_funcs = W::buffer();
    let fncalls = text(|w| {
        function_equations_multi_files(
            w,
            parameter_equations,
            parameter_equations.len(),
            config_int(&Flags::EQUATIONS_PER_FILE)?,
            file_name_prefix_,
            full_path_prefix,
            prefix,
            "updateBoundParameters",
            "08bnd",
            &mut eq_funcs,
            false,
            true,
        )
    })?;
    let ext_objs_sub = text(|w| {
        w.try_lines(sc.extObjInfo.vars.iter(), |w, it| {
            if let VarKind::EXTOBJ { fullClassName } = &it.varKind {
                wr!(w;
                    "if (data->simulationInfo->extObjs && ", cref(&it.name, "")?, ") { omc_",
                    underscore_path(fullClassName), "_destructor(threadData,", cref(&it.name, "")?, "); }"
                );
            }
            Ok(())
        })
    })?;
    wr!(w;
        &eq_funcs, SNL,
        "OMC_DISABLE_OPT\n"
        "int ", symbol_name(prefix, "updateBoundParameters"), "(DATA *data, threadData_t *threadData)\n"
        "{\n"
    );
    w.try_indent(2, |w| {
        w.try_lines(
            U::sortSimpleAssignmentBasedOnLhs(simple_parameter_equations.clone())?.iter(),
            |w, it| {
                if let Eq::SES_SIMPLE_ASSIGN { cref: cr, exp, .. } = &**it {
                    wr!(w; cref(cr, "")?, " = ", dae_exp_simple_literal(exp)?, ";\n");
                    let simvar = U::cref2simvar(cr.clone(), sc)?;
                    if let AliasVariable::NOALIAS { .. } = &simvar.aliasvar
                        && let VarKind::PARAM { .. } = &simvar.varKind
                    {
                        wr!(w;
                            "data->modelData->", exp_type_short(&simvar.type_)?, "ParameterData[", simvar.index,
                            "].time_unvarying = 1;"
                        );
                    } else if let AliasVariable::NOALIAS { .. } = &simvar.aliasvar {
                        wr!(w;
                            "data->modelData->", exp_type_short(&simvar.type_)?, "VarsData[", simvar.index,
                            "].time_unvarying = 1;"
                        );
                    } else {
                        wr!(w;
                            error(
                                &cat!(
                                    "Cannot get attributes of alias variable ", U::cref_str(cr)?,
                                    ". Alias variables should have been replaced by the compiler before SimCode"
                                )
                            )?
                        );
                    }
                }
                Ok(())
            },
        )?;
        wr!(w; SNL, &ext_objs_sub, SNL, &fncalls, SNL, "return 0;\n");
        Ok(())
    })?;
    w.lit("}");
    Ok(())
}

/// Evaluates the parameter equations k with eqMask[k] set, see SimCode.ParamDeps.
pub(crate) fn function_update_tunable_parameters(
    w: &mut W,
    param_deps: &SimCode::ParamDeps,
    prefix: &str,
) -> Result<()> {
    let name = symbol_name(prefix, "eqFunction");
    w.try_lines(U::runnableParamDepEqs(param_deps)?.iter(), |w, (_, eq)| {
        wr!(w;
            "extern void ", &name, "_", equation_index_general(eq)?, "(DATA *data, threadData_t *threadData);"
        );
        Ok(())
    })?;
    wr!(w;
        SNL,
        "\n"
        "OMC_DISABLE_OPT\n"
        "int ", symbol_name(prefix, "updateTunableParameters"),
        "(DATA *data, threadData_t *threadData, const unsigned char *eqMask)\n"
        "{\n"
    );
    w.try_indent(2, |w| {
        w.try_lines(U::runnableParamDepEqs(param_deps)?.iter(), |w, (k, eq)| {
            wr!(w;
                "if (eqMask[", *k, "]) { ", &name, "_", equation_index_general(eq)?,
                "(data, threadData); if (OMC_ERROR_RAISED()) return 1; }"
            );
            Ok(())
        })?;
        wr!(w; SNL, "return 0;\n");
        Ok(())
    })?;
    w.lit("}");
    Ok(())
}

pub(crate) fn function_initial_equations(
    w: &mut W,
    inital_equations: &List<Ref<Eq>>,
    num_initial_equations: i32,
    file_name_prefix_: &str,
    full_path_prefix: &str,
    prefix: &str,
) -> Result<()> {
    System::tmpTickReset(0);
    let mut eqfuncs = W::buffer();
    let fncalls = text(|w| {
        function_equations_multi_files(
            w,
            inital_equations,
            num_initial_equations,
            config_int(&Flags::EQUATIONS_PER_FILE)?,
            file_name_prefix_,
            full_path_prefix,
            prefix,
            "functionInitialEquations",
            "06inz",
            &mut eqfuncs,
            false,
            false,
        )
    })?;
    wr!(w;
        &eqfuncs, SNL,
        "\n"
        "int ", symbol_name(prefix, "functionInitialEquations"), "(DATA *data, threadData_t *threadData)\n"
        "{\n"
        "  data->simulationInfo->discreteCall = 1;\n",
        in 2 {
            &fncalls, SNL,
            "data->simulationInfo->discreteCall = 0;\n"
            "\n"
            "return 0;\n"
        },
        "}"
    );
    Ok(())
}

pub(crate) fn function_initial_equations_lambda0(
    w: &mut W,
    inital_equations_lambda0: &List<Ref<Eq>>,
    prefix: &str,
) -> Result<()> {
    if inital_equations_lambda0.is_empty() {
        wr!(w;
            "\n"
            "/* No ", symbol_name(prefix, "functionInitialEquations_lambda0"), " function */\n"
            "\n"
        );
    } else {
        System::tmpTickReset(0);
        let eqfuncs = text(|w| {
            w.try_lines(inital_equations_lambda0.iter(), |w, eq| {
                equation_impl(w, None, eq, &SimCodeFunction::contextSimulationDiscrete(), prefix)
            })
        })?;
        let mut chunks = W::buffer();
        let calls = text(|w| {
            equations_call(
                w,
                inital_equations_lambda0,
                prefix,
                &SimCodeFunction::contextSimulationDiscrete(),
                "",
                false,
                &mut chunks,
            )
        })?;
        wr!(w;
            &eqfuncs, SNL,
            NL,
            &chunks, SNL,
            "int ", symbol_name(prefix, "functionInitialEquations_lambda0"),
            "(DATA *data, threadData_t *threadData)\n"
            "{\n"
            "  data->simulationInfo->discreteCall = 1;\n",
            in 2 {
                &calls, SNL,
                "data->simulationInfo->discreteCall = 0;\n"
                "\n"
                "return 0;\n"
            },
            "}"
        );
    }
    Ok(())
}

pub(crate) fn function_removed_initial_equations_body(
    w: &mut W,
    eq: &Ref<Eq>,
    d: &mut Decls,
    eqs: &mut W,
    prefix: &str,
) -> Result<()> {
    match &**eq {
        Eq::SES_RESIDUAL { exp, index, .. } => {
            if let E::SCONST { .. } = &**exp {
                w.lit("res = 0;");
            } else {
                let mut pre = W::buffer();
                let exp_part = dae_exp(
                    exp,
                    &SimCodeFunction::contextOther(),
                    &mut pre,
                    &mut Decls::new(d.vars, d.frees, eqs),
                )?;
                wr!(w;
                    when (Config::profileAll()?) { "SIM_PROF_TICK_EQ(", *index, ");" },
                    SNL,
                    &pre, "res = ", &exp_part, ";\n",
                    when (Config::profileAll()?) { "SIM_PROF_ACC_EQ(", *index, ");" },
                    SNL,
                    "if(fabs(res) > 1e-5)\n"
                    "{\n",
                    in 2 {
                        "errorStreamPrint(OMC_LOG_INIT, 0, \"The initialization problem is inconsistent due to the "
                        "following equation: 0 != %g = ",
                        exp_str(exp)?, "\", res);\n"
                        "return 1;\n"
                    },
                    "}"
                );
            }
        }
        Eq::SES_FOR_RESIDUAL { .. } => {
            w.lit("case 8");
        }
        _ => {
            equation_impl(eqs, None, eq, &SimCodeFunction::contextSimulationDiscrete(), prefix)?;
            wr!(w; equation_call(eq, prefix, &SimCodeFunction::contextSimulationDiscrete())?);
        }
    }
    Ok(())
}

pub(crate) fn function_removed_initial_equations(
    w: &mut W,
    removed_inital_equations: &List<Ref<Eq>>,
    prefix: &str,
) -> Result<()> {
    let mut l = Locals::default();
    let mut tmp = W::buffer();
    let body = text(|w| {
        w.try_lines(removed_inital_equations.iter(), |w, eq2| {
            function_removed_initial_equations_body(w, eq2, &mut l.d(), &mut tmp, prefix)
        })
    })?;
    wr!(w;
        &tmp, SNL,
        "int ", symbol_name(prefix, "functionRemovedInitialEquations"), "(DATA *data, threadData_t *threadData)\n"
        "{\n"
        "  const int *equationIndexes = NULL;\n"
        "  double res = 0.0;\n",
        in 2 {
            &l.vars, SNL,
            NL,
            &body, SNL,
            "\n"
            "_return: OMC_LABEL_UNUSED ;\n",
            &l.frees, SNL,
            "return 0;\n"
        },
        "}"
    );
    Ok(())
}
