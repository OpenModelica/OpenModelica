//! Linear and mixed equation systems.

use super::prelude::*;

pub(crate) fn function_initial_mixed_systems(
    w: &mut W,
    initial_equations: &List<Ref<Eq>>,
    initial_equations_lambda0: &List<Ref<Eq>>,
    parameter_equations: &List<Ref<Eq>>,
    all_equations: &List<Ref<Eq>>,
    jacobian_matrices: &List<Ref<SimCode::JacobianMatrix>>,
    prefix: &str,
) -> Result<()> {
    let initbody = text(|w| function_initial_mixed_systems_temp(w, initial_equations))?;
    let initbody_lambda0 = text(|w| function_initial_mixed_systems_temp(w, initial_equations_lambda0))?;
    let parambody = text(|w| function_initial_mixed_systems_temp(w, parameter_equations))?;
    let body = text(|w| function_initial_mixed_systems_temp(w, all_equations))?;
    let jacobianbody = text(|w| {
        w.try_lines(jacobian_matrices.iter(), |w, it| {
            w.try_lines(it.columns.iter(), |w, it| {
                function_initial_mixed_systems_temp(w, &it.columnEqns)
            })
        })
    })?;
    wr!(w;
        "/* funtion initialize mixed systems */\n"
        "void ", symbol_name(prefix, "initialMixedSystem"),
        "(int nMixedSystems, MIXED_SYSTEM_DATA* mixedSystemData)\n"
        "{\n"
        "  /* initial mixed systems */\n",
        in 2 {
            &initbody, SNL,
            "/* initial_lambda0 mixed systems */\n",
            &initbody_lambda0, SNL,
            "/* parameter mixed systems */\n",
            &parambody, SNL,
            "/* model mixed systems */\n",
            &body, SNL,
            "/* jacobians mixed systems */\n",
            &jacobianbody, SNL
        },
        "}"
    );
    Ok(())
}

pub(crate) fn function_initial_mixed_systems_temp(w: &mut W, all_equations: &List<Ref<Eq>>) -> Result<()> {
    w.try_iter(all_equations.iter(), "\n\n", |w, eqn| {
        if let Eq::SES_MIXED {
            discVars,
            indexMixedSystem,
            index,
            ..
        } = &**eqn
        {
            let size = discVars.len();
            wr!(w;
                "mixedSystemData[", *indexMixedSystem, "].equationIndex = ", *index, ";\n"
                "mixedSystemData[", *indexMixedSystem, "].size = ", size, ";\n"
                "mixedSystemData[", *indexMixedSystem, "].solveContinuousPart = updateContinuousPart", *index, ";\n"
                "mixedSystemData[", *indexMixedSystem, "].updateIterationExps = updateIterationExpMixedSystem",
                *index, ";"
            );
        }
        Ok(())
    })
}

pub(crate) fn function_setup_mixed_systems(
    w: &mut W,
    initial_equations: &List<Ref<Eq>>,
    initial_equations_lambda0: &List<Ref<Eq>>,
    parameter_equations: &List<Ref<Eq>>,
    all_equations: &List<Ref<Eq>>,
    jacobian_matrices: &List<Ref<SimCode::JacobianMatrix>>,
    header: &mut W,
    prefix: &str,
) -> Result<()> {
    let initbody = text(|w| function_setup_mixed_systems_temp(w, initial_equations, header, prefix))?;
    let initbody_lambda0 = text(|w| function_setup_mixed_systems_temp(w, initial_equations_lambda0, header, prefix))?;
    let parambody = text(|w| function_setup_mixed_systems_temp(w, parameter_equations, header, prefix))?;
    let body = text(|w| function_setup_mixed_systems_temp(w, all_equations, header, prefix))?;
    let jacobianbody = text(|w| {
        w.try_lines(jacobian_matrices.iter(), |w, it| {
            w.try_lines(it.columns.iter(), |w, it| {
                function_setup_mixed_systems_temp(w, &it.columnEqns, header, prefix)
            })
        })
    })?;
    wr!(w;
        "/* initial mixed systems */\n",
        &initbody, SNL,
        "/* initial_lambda0 mixed systems */\n",
        &initbody_lambda0, SNL,
        "/* parameter mixed systems */\n",
        &parambody, SNL,
        "/* model mixed systems */\n",
        &body, SNL,
        "/* jacobians mixed systems */\n",
        &jacobianbody
    );
    Ok(())
}

pub(crate) fn function_setup_mixed_systems_temp(
    w: &mut W,
    all_equations: &List<Ref<Eq>>,
    header: &mut W,
    prefix: &str,
) -> Result<()> {
    w.try_iter(all_equations.iter(), "\n\n", |w, eqn| {
        if let Eq::SES_MIXED {
            cont,
            discEqs,
            index,
            indexMixedSystem,
            ..
        } = &**eqn
        {
            let cont_eqs_index = equation_index(cont)?;
            let solved_continuous = match &**cont {
                Eq::SES_LINEAR {
                    lSystem: ls,
                    alternativeTearing: None,
                    ..
                } => txt!(
                    "data->simulationInfo->linearSystemData[",
                    ls.indexLinearSystem,
                    "].solved"
                ),
                Eq::SES_NONLINEAR {
                    nlSystem: nls,
                    alternativeTearing: None,
                    ..
                } => txt!(
                    "data->simulationInfo->nonlinearSystemData[",
                    nls.indexNonLinearSystem,
                    "].solved"
                ),
                Eq::SES_LINEAR {
                    lSystem: ls,
                    alternativeTearing: Some(at),
                    ..
                } => {
                    txt!(
                        in 2 {
                            "data->simulationInfo->linearSystemData[", ls.indexLinearSystem, "].solved'\n"
                            "data->simulationInfo->linearSystemData[", at.indexLinearSystem, "].solved'"
                        }
                    )
                }
                Eq::SES_NONLINEAR {
                    nlSystem: nls,
                    alternativeTearing: Some(at),
                    ..
                } => {
                    txt!(
                        in 2 {
                            "data->simulationInfo->nonlinearSystemData[", nls.indexNonLinearSystem, "].solved\n"
                            "data->simulationInfo->nonlinearSystemData[", at.indexNonLinearSystem, "].solved"
                        }
                    )
                }
                _ => W::buffer(),
            };
            let mut pre_disc = W::buffer();
            let mut l = Locals::default();
            let disc_exp = text(|w| {
                w.try_lines(discEqs.iter(), |w, it| {
                    if let Eq::SES_SIMPLE_ASSIGN { exp, cref: cr, .. } = &**it {
                        let exp_part = dae_exp(
                            exp,
                            &SimCodeFunction::contextSimulationDiscrete(),
                            &mut pre_disc,
                            &mut l.d(),
                        )?;
                        wr!(w; cref(cr, "")?, " = ", &exp_part, ";");
                    }
                    Ok(())
                })
            })?;
            wr!(header;
                "void updateContinuousPart", *index, "(DATA* data);\n"
                "void updateIterationExpMixedSystem", *index, "(DATA* data);\n"
            );
            wr!(w;
                &l.aux, SNL,
                "void updateContinuousPart", *index, "(DATA* data)\n"
                "{\n",
                in 2 {
                    symbol_name(prefix, "eqFunction"), "_", &cont_eqs_index, "(data, threadData);\n"
                    "data->simulationInfo->mixedSystemData[", *indexMixedSystem, "].continuous_solution = ",
                    &solved_continuous, ";\n"
                },
                "}\n"
                "\n"
                "void updateIterationExpMixedSystem", *index, "(DATA* data)\n"
                "{\n",
                in 2 {
                    &l.vars, SNL,
                    NL,
                    &pre_disc, SNL,
                    &disc_exp, SNL
                },
                "}"
            );
        }
        Ok(())
    })
}

/// The functions of the linear systems, by indexLinearSystem. The runtime takes the other fields
/// from the init file (SerializeInitBin.linearSystem).
pub(crate) fn function_initial_linear_systems(
    w: &mut W,
    linear_systems: &List<Ref<Eq>>,
    prefix: &str,
    clocks: &U::SystemClocks,
) -> Result<()> {
    let tempeqns = text(|w| {
        w.try_lines(linear_systems.iter(), |w, eq| {
            if let Eq::SES_LINEAR {
                alternativeTearing: Some(_),
                ..
            } = &**eq
            {
                wr!(w;
                    "int ", symbol_name(prefix, "eqFunction"), "_", equation_index(eq)?,
                    "(DATA* data, threadData_t* threadData);"
                );
            }
            Ok(())
        })
    })?;
    let mut global_constraints_functions = W::buffer();
    let entries = text(|w| {
        function_initial_linear_systems_temp(w, linear_systems, prefix, clocks, &mut global_constraints_functions)
    })?;
    wr!(w;
        "/* Prototypes for the strict sets (Dynamic Tearing) */\n",
        &tempeqns, SNL,
        "\n"
        "/* Global constraints for the casual sets */\n",
        &global_constraints_functions, SNL,
        "const LINEAR_SYSTEM_FUNCTIONS ", symbol_name(prefix, "linearSystemFunctions"), "[] = {\n",
        in 2 { &entries, SNL },
        "};"
    );
    Ok(())
}

pub(crate) fn function_initial_linear_systems_temp(
    w: &mut W,
    linear_systems: &List<Ref<Eq>>,
    prefix: &str,
    clocks: &U::SystemClocks,
    global_constraints_functions: &mut W,
) -> Result<()> {
    w.try_lines(linear_systems.iter(), |w, eqn| match &**eqn {
        Eq::SES_MIXED { cont, .. } => {
            function_initial_linear_systems_temp(w, &L::fill(cont.clone(), 1), prefix, clocks, &mut W::buffer())
        }
        Eq::SES_LINEAR {
            lSystem: ls,
            alternativeTearing: None,
            ..
        } => linear_system_functions(w, ls, 0, prefix),
        Eq::SES_LINEAR {
            lSystem: ls,
            alternativeTearing: Some(at),
            ..
        } => {
            create_global_constraints_function(global_constraints_functions, eqn, clocks)?;
            wr!(w; @linear_system_functions(ls, 0, prefix), SNL);
            linear_system_functions(w, at, ls.index, prefix)
        }
        _ => Ok(()),
    })
}

/// The entry of a linear system in function_initial_linear_systems. indexStrict = 0: no dynamic
/// tearing or strict set, else: casual set and indexStrict is the index of the corresponding
/// strict set.
pub(crate) fn linear_system_functions(
    w: &mut W,
    system: &Ref<SimCode::LinearSystem>,
    index_strict: i32,
    prefix: &str,
) -> Result<()> {
    let strict = if index_strict != 0 {
        txt!(
            "\n"
            ".strictTearingFunctionCall = ", symbol_name(prefix, "eqFunction"), "_", index_strict, ",\n"
            ".checkConstraints = checkConstraints", system.index, ","
        )
    } else {
        W::buffer()
    };
    if let Some(x) = &system.jacobianMatrix {
        wr!(w;
            "[", system.indexLinearSystem, "] = {\n",
            in 2 {
                ".residualFunc = residualFunc", system.index, ",\n"
                ".analyticalJacobianColumn = ", symbol_name(prefix, "functionJac"), &x.matrixName, "_column,\n"
                ".initialAnalyticalJacobian = ", symbol_name(prefix, "initialAnalyticJacobian"), &x.matrixName, ",",
                &strict,
                when (nls_resizable(&U::simVarNames(system.vars.clone()))?) {
                    NL,
                    ".updateSize = updateSizeLS", system.index, ","
                },
                SNL
            },
            "},"
        );
    } else {
        wr!(w;
            "[", system.indexLinearSystem, "] = {\n",
            in 2 {
                ".setA = setLinearMatrixA", system.index, ",\n"
                ".setb = setLinearVectorb", system.index, ",", &strict, SNL
            },
            "},"
        );
    }
    Ok(())
}

pub(crate) fn function_setup_linear_systems(
    w: &mut W,
    linear_systems: &List<Ref<Eq>>,
    prefix: &str,
    clocks: &U::SystemClocks,
) -> Result<()> {
    w.try_iter(linear_systems.iter(), "\n\n", |w, eqn| {
        match &**eqn {
            Eq::SES_MIXED { cont, .. } => {
                function_setup_linear_systems(w, &L::fill(cont.clone(), 1), prefix, clocks)?;
            }
            Eq::SES_LINEAR {
                lSystem: ls,
                alternativeTearing: None,
                ..
            } => {
                let clock = clocks.of_system(ls.index);
                if ls.jacobianMatrix.is_some() {
                    let mut l = Locals::default();
                    let mut aux_function = W::buffer();
                    let mut tmp = W::buffer();
                    let resizable = nls_resizable(&U::simVarNames(ls.vars.clone()))?;
                    let xlocs = if resizable {
                        text(|w| nls_set_iter_vars(w, &U::simVarNames(ls.vars.clone()), "xloc"))?
                    } else {
                        text(|w| linear_system_set_iter_vars(w, &ls.vars, ""))?
                    };
                    let jacobian_name = if let Some(x) = ls.vars.iter().next()
                        && let Some(name) = &x.matrixName
                    {
                        name.clone()
                    } else {
                        literal!("")
                    };
                    let prebody = match ls.partOfJac {
                        true => text(|w| {
                            w.try_lines(ls.residual.iter(), |w, eq2| {
                                function_extra_residuals_pre_body_jacobian(
                                    w,
                                    eq2,
                                    &mut tmp,
                                    prefix,
                                    &jacobian_name,
                                    clock,
                                )
                            })
                        })?,
                        false => text(|w| {
                            w.try_lines(ls.residual.iter(), |w, eq2| {
                                function_extra_residuals_pre_body(w, eq2, &mut tmp, prefix, clock)
                            })
                        })?,
                    };
                    let body = text(|w| system_residuals(w, &ls.residual, resizable, &mut l.d(), &mut aux_function))?;
                    let eqnbody = text(|w| {
                        wr!(w;
                            when (Config::profileSome()?) {
                                "SIM_PROF_ADD_NCALL_EQ(modelInfoGetEquation(&data->modelData->modelDataXml,",
                                ls.index, ").profileBlockIndex,1);"
                            },
                            SNL,
                            &xlocs, SNL,
                            &prebody, SNL,
                            &body
                        );
                        Ok(())
                    })?;
                    wr!(w;
                        &aux_function, SNL,
                        &tmp, SNL,
                        when (resizable) {
                            "/* the size of the system for the actual sizes of the resizable arrays */\n"
                            "int updateSizeLS", ls.index, "(DATA *data, threadData_t *threadData)\n"
                            "{\n",
                            in 2 {
                                "return ",
                                join(
                                    U::simVarNames(ls.vars.clone()).iter(), " + ",
                                    |cr| Ok(nls_count(cr)?.into_owned())
                                )?,
                                ";\n"
                            },
                            "}"
                        },
                        SNL,
                        "\n"
                        "void residualFunc", ls.index,
                        "(RESIDUAL_USERDATA* userData, const double* xloc, double* res, const int* iflag)\n"
                        "{\n"
                        "  DATA *data = userData->data;\n"
                        "  threadData_t *threadData = userData->threadData;\n",
                        in 2 {
                            "const int equationIndexes[2] = {1,", ls.index, "};\n",
                            &clock_indexes(clock), SNL,
                            when (ls.partOfJac) {
                                "JACOBIAN* parentJacobian = data->simulationInfo->linearSystemData[",
                                ls.indexLinearSystem, "].parentJacobian;"
                            },
                            SNL,
                            "JACOBIAN* jacobian = ", if ls.partOfJac { "parentJacobian" } else { "NULL" }, ";\n",
                            &l.vars, SNL,
                            @equation_with_profile(&istr(ls.index), eqnbody.str()), SNL,
                            "_return: OMC_LABEL_UNUSED ;\n",
                            &l.frees, SNL
                        },
                        "}"
                    );
                } else {
                    let mut var_decls = W::buffer();
                    let mut var_frees = W::buffer();
                    let mut aux_function = W::buffer();
                    let matrix_a = text(|w| {
                        w.try_iter_idx(ls.simJac.iter(), 0, "\n", |w, i0, (row, col, eq)| {
                            match &**eq {
                                Eq::SES_RESIDUAL { exp, .. } => {
                                    let mut pre = W::buffer();
                                    let exp_part = dae_exp(
                                        exp,
                                        &SimCodeFunction::contextSimulationDiscrete(),
                                        &mut pre,
                                        &mut Decls::new(&mut var_decls, &mut var_frees, &mut aux_function),
                                    )?;
                                    wr!(w;
                                        &pre, "linearSystemData->setAElement(", *row, ", ", *col, ", ", &exp_part,
                                        ", ", i0, ", linearSystemData, threadData);"
                                    );
                                }
                                Eq::SES_FOR_RESIDUAL { .. } => {
                                    w.lit("case 2");
                                }
                                _ => {}
                            }
                            Ok(())
                        })
                    })?;
                    let mut var_decls2 = W::buffer();
                    let mut var_frees2 = W::buffer();
                    let vectorb = text(|w| {
                        w.try_iter_idx(ls.beqs.iter(), 0, "\n", |w, i0, exp| {
                            let mut pre = W::buffer();
                            let exp_part = dae_exp(
                                exp,
                                &SimCodeFunction::contextSimulationDiscrete(),
                                &mut pre,
                                &mut Decls::new(&mut var_decls2, &mut var_frees2, &mut aux_function),
                            )?;
                            wr!(w;
                                &pre, "linearSystemData->setBElement(", i0, ", ", &exp_part,
                                ", linearSystemData, threadData);"
                            );
                            Ok(())
                        })
                    })?;
                    wr!(w;
                        &aux_function, SNL,
                        "OMC_DISABLE_OPT\n"
                        "void setLinearMatrixA", ls.index,
                        "(DATA* data, threadData_t* threadData, LINEAR_SYSTEM_DATA* linearSystemData)\n"
                        "{\n",
                        in 2 {
                            "const int equationIndexes[2] = {1,", ls.index, "};\n",
                            &clock_indexes(clock), SNL,
                            when (ls.partOfJac) {
                                "JACOBIAN* parentJacobian = linearSystemData->parentJacobian;"
                            },
                            SNL,
                            &var_decls, SNL,
                            @equation_with_profile(&istr(ls.index), matrix_a.str()), SNL,
                            "_return: OMC_LABEL_UNUSED ;\n",
                            &var_frees, SNL
                        },
                        "}\n"
                        "OMC_DISABLE_OPT\n"
                        "void setLinearVectorb", ls.index,
                        "(DATA* data, threadData_t* threadData, LINEAR_SYSTEM_DATA* linearSystemData)\n"
                        "{\n",
                        in 2 {
                            "const int equationIndexes[2] = {1,", ls.index, "};\n",
                            &clock_indexes(clock), SNL,
                            when (ls.partOfJac) {
                                "JACOBIAN* parentJacobian = linearSystemData->parentJacobian;"
                            },
                            SNL,
                            &var_decls2, SNL,
                            @equation_with_profile(&istr(ls.index), vectorb.str()), SNL,
                            "_return: OMC_LABEL_UNUSED ;\n",
                            &var_frees2, SNL
                        },
                        "}"
                    );
                }
            }
            Eq::SES_LINEAR {
                lSystem: ls,
                alternativeTearing: Some(at),
                ..
            } => {
                let clock = clocks.of_system(ls.index);
                if ls.jacobianMatrix.is_some() {
                    let mut l2 = Locals::default();
                    let mut tmp = W::buffer();
                    let xlocs = text(|w| linear_system_set_iter_vars(w, &ls.vars, ""))?;
                    let prebody = text(|w| {
                        w.try_lines(ls.residual.iter(), |w, eq2| {
                            function_extra_residuals_pre_body(w, eq2, &mut tmp, prefix, clock)
                        })
                    })?;
                    let body = text(|w| {
                        w.try_lines(ls.residual.iter(), |w, eq2| {
                            match &**eq2 {
                                Eq::SES_RESIDUAL {
                                    exp, index, res_index, ..
                                } => {
                                    equation_residual(w, exp, &mut l2.d(), *index, *res_index)?;
                                }
                                Eq::SES_FOR_RESIDUAL { .. } => {
                                    w.lit("case 3");
                                }
                                _ => {}
                            }
                            Ok(())
                        })
                    })?;
                    let mut l3 = Locals::default();
                    let mut tmp2 = W::buffer();
                    let xlocs2 = text(|w| linear_system_set_iter_vars(w, &at.vars, ""))?;
                    let prebody2 = text(|w| {
                        w.try_lines(at.residual.iter(), |w, eq2| {
                            function_extra_residuals_pre_body(w, eq2, &mut tmp2, prefix, clock)
                        })
                    })?;
                    let body2 = text(|w| {
                        w.try_lines(at.residual.iter(), |w, eq2| {
                            match &**eq2 {
                                Eq::SES_RESIDUAL {
                                    exp, index, res_index, ..
                                } => {
                                    equation_residual(w, exp, &mut l3.d(), *index, *res_index)?;
                                }
                                Eq::SES_FOR_RESIDUAL { .. } => {
                                    w.lit("case 4");
                                }
                                _ => {}
                            }
                            Ok(())
                        })
                    })?;
                    wr!(w;
                        &l2.aux, SNL,
                        &tmp, SNL,
                        "\n"
                        "void residualFunc", ls.index,
                        "(RESIDUAL_USERDATA* userData, const double* xloc, double* res, const int* iflag)\n"
                        "{\n"
                        "  DATA *data = userData->data;\n"
                        "  threadData_t *threadData = userData->threadData;\n",
                        in 2 {
                            "const int equationIndexes[2] = {1,", ls.index, "};\n",
                            &clock_indexes(clock), SNL,
                            when (ls.partOfJac) {
                                "JACOBIAN* parentJacobian = data->simulationInfo->linearSystemData[",
                                ls.indexLinearSystem, "].parentJacobian;"
                            },
                            SNL,
                            "JACOBIAN* jacobian = NULL;\n",
                            &l2.vars, SNL,
                            when (Config::profileAll()?) { "SIM_PROF_TICK_EQ(", ls.index, ");" },
                            SNL,
                            when (Config::profileSome()?) {
                                "SIM_PROF_ADD_NCALL_EQ(modelInfoGetEquation(&data->modelData->modelDataXml,",
                                ls.index, ").profileBlockIndex,1);"
                            },
                            SNL,
                            &xlocs, SNL,
                            &prebody, SNL,
                            &body, SNL,
                            when (Config::profileAll()?) { "SIM_PROF_ACC_EQ(", ls.index, ");" },
                            SNL,
                            "_return: OMC_LABEL_UNUSED ;\n",
                            &l2.frees, SNL
                        },
                        "}\n"
                        "\n",
                        &l3.aux, SNL,
                        &tmp2, SNL,
                        "\n"
                        "void residualFunc", at.index,
                        "(RESIDUAL_USERDATA* userData, const double* xloc, double* res, const int* iflag)\n"
                        "{\n"
                        "  DATA *data = userData->data;\n"
                        "  threadData_t *threadData = userData->threadData;\n",
                        in 2 {
                            "const int equationIndexes[2] = {1,", at.index, "};\n",
                            &clock_indexes(clock), SNL,
                            when (ls.partOfJac) {
                                "JACOBIAN* parentJacobian = data->simulationInfo->linearSystemData[",
                                ls.indexLinearSystem, "].parentJacobian;"
                            },
                            SNL,
                            "JACOBIAN* jacobian = NULL;\n",
                            &l3.vars, SNL,
                            when (Config::profileAll()?) { "SIM_PROF_TICK_EQ(", at.index, ");" },
                            SNL,
                            when (Config::profileSome()?) {
                                "SIM_PROF_ADD_NCALL_EQ(modelInfoGetEquation(&data->modelData->modelDataXml,",
                                at.index, ").profileBlockIndex,1);"
                            },
                            SNL,
                            &xlocs2, SNL,
                            &prebody2, SNL,
                            &body2, SNL,
                            when (Config::profileAll()?) { "SIM_PROF_ACC_EQ(", at.index, ");" },
                            SNL,
                            "_return: OMC_LABEL_UNUSED ;\n",
                            &l3.frees, SNL
                        },
                        "}"
                    );
                } else {
                    let mut var_decls = W::buffer();
                    let mut var_frees = W::buffer();
                    let mut aux_function = W::buffer();
                    let matrix_a = text(|w| {
                        w.try_iter_idx(ls.simJac.iter(), 0, "\n", |w, i0, (row, col, eq)| {
                            match &**eq {
                                Eq::SES_RESIDUAL { exp, .. } => {
                                    let mut pre = W::buffer();
                                    let exp_part = dae_exp(
                                        exp,
                                        &SimCodeFunction::contextSimulationDiscrete(),
                                        &mut pre,
                                        &mut Decls::new(&mut var_decls, &mut var_frees, &mut aux_function),
                                    )?;
                                    wr!(w;
                                        &pre, "linearSystemData->setAElement(", *row, ", ", *col, ", ", &exp_part,
                                        ", ", i0, ", linearSystemData, threadData);"
                                    );
                                }
                                Eq::SES_FOR_RESIDUAL { .. } => {
                                    w.lit("case 5");
                                }
                                _ => {}
                            }
                            Ok(())
                        })
                    })?;
                    let mut var_decls2 = W::buffer();
                    let mut var_frees2 = W::buffer();
                    let vectorb = text(|w| {
                        w.try_iter_idx(ls.beqs.iter(), 0, "\n", |w, i0, exp| {
                            let mut pre = W::buffer();
                            let exp_part = dae_exp(
                                exp,
                                &SimCodeFunction::contextSimulationDiscrete(),
                                &mut pre,
                                &mut Decls::new(&mut var_decls2, &mut var_frees2, &mut aux_function),
                            )?;
                            wr!(w;
                                &pre, "linearSystemData->setBElement(", i0, ", ", &exp_part,
                                ", linearSystemData, threadData);"
                            );
                            Ok(())
                        })
                    })?;
                    let mut var_decls3 = W::buffer();
                    let mut var_frees3 = W::buffer();
                    let mut aux_function2 = W::buffer();
                    let matrix_a2 = text(|w| {
                        w.try_iter_idx(at.simJac.iter(), 0, "\n", |w, i0, (row, col, eq)| {
                            match &**eq {
                                Eq::SES_RESIDUAL { exp, .. } => {
                                    let mut pre_exp3 = W::buffer();
                                    let exp_part3 = dae_exp(
                                        exp,
                                        &SimCodeFunction::contextSimulationDiscrete(),
                                        &mut pre_exp3,
                                        &mut Decls::new(&mut var_decls3, &mut var_frees3, &mut aux_function2),
                                    )?;
                                    wr!(w;
                                        &pre_exp3, "linearSystemData->setAElement(", *row, ", ", *col, ", ",
                                        &exp_part3, ", ", i0, ", linearSystemData, threadData);"
                                    );
                                }
                                Eq::SES_FOR_RESIDUAL { .. } => {
                                    w.lit("case 6");
                                }
                                _ => {}
                            }
                            Ok(())
                        })
                    })?;
                    let mut var_decls4 = W::buffer();
                    let mut var_frees4 = W::buffer();
                    let vectorb2 = text(|w| {
                        w.try_iter_idx(at.beqs.iter(), 0, "\n", |w, i0, exp| {
                            let mut pre_exp4 = W::buffer();
                            let exp_part4 = dae_exp(
                                exp,
                                &SimCodeFunction::contextSimulationDiscrete(),
                                &mut pre_exp4,
                                &mut Decls::new(&mut var_decls4, &mut var_frees4, &mut aux_function2),
                            )?;
                            wr!(w;
                                &pre_exp4, "linearSystemData->setBElement(", i0, ", ", &exp_part4,
                                ", linearSystemData, threadData);"
                            );
                            Ok(())
                        })
                    })?;
                    wr!(w;
                        &aux_function, SNL,
                        "OMC_DISABLE_OPT\n"
                        "void setLinearMatrixA", ls.index, "(DATA* data, LINEAR_SYSTEM_DATA *linearSystemData)\n"
                        "{\n",
                        in 2 {
                            "const int equationIndexes[2] = {1,", ls.index, "};\n",
                            &clock_indexes(clock), SNL,
                            when (ls.partOfJac) {
                                "JACOBIAN* parentJacobian = linearSystemData->parentJacobian;"
                            },
                            SNL,
                            &var_decls, SNL,
                            &matrix_a, SNL,
                            "_return: OMC_LABEL_UNUSED ;\n",
                            &var_frees, SNL
                        },
                        "}\n"
                        "OMC_DISABLE_OPT\n"
                        "void setLinearVectorb", ls.index, "(DATA* data, LINEAR_SYSTEM_DATA* linearSystemData)\n"
                        "{\n",
                        in 2 {
                            "const int equationIndexes[2] = {1,", ls.index, "};\n",
                            &clock_indexes(clock), SNL,
                            when (ls.partOfJac) {
                                "JACOBIAN* parentJacobian = linearSystemData->parentJacobian;"
                            },
                            SNL,
                            &var_decls2, SNL,
                            &vectorb, SNL,
                            "_return: OMC_LABEL_UNUSED ;\n",
                            &var_frees2, SNL
                        },
                        "}\n"
                        "\n",
                        &aux_function2, SNL,
                        "OMC_DISABLE_OPT\n"
                        "void setLinearMatrixA", at.index, "(DATA* data, LINEAR_SYSTEM_DATA* linearSystemData)\n"
                        "{\n",
                        in 2 {
                            "const int equationIndexes[2] = {1,", at.index, "};\n",
                            &clock_indexes(clock), SNL,
                            when (ls.partOfJac) {
                                "JACOBIAN* parentJacobian = linearSystemData->parentJacobian;"
                            },
                            SNL,
                            &var_decls3, SNL,
                            &matrix_a2, SNL,
                            "_return: OMC_LABEL_UNUSED ;\n",
                            &var_frees3, SNL
                        },
                        "}\n"
                        "OMC_DISABLE_OPT\n"
                        "void setLinearVectorb", at.index, "(DATA* data, LINEAR_SYSTEM_DATA* linearSystemData)\n"
                        "{\n",
                        in 2 {
                            "const int equationIndexes[2] = {1,", at.index, "};\n",
                            &clock_indexes(clock), SNL,
                            when (ls.partOfJac) {
                                "JACOBIAN* parentJacobian = linearSystemData->parentJacobian;"
                            },
                            SNL,
                            &var_decls4, SNL,
                            &vectorb2, SNL,
                            "_return: OMC_LABEL_UNUSED ;\n",
                            &var_frees4, SNL
                        },
                        "}"
                    );
                }
            }
            _ => {}
        }
        Ok(())
    })
}

/// The iteration variables from xloc, runs of consecutive real variables at once.
pub(crate) fn linear_system_set_iter_vars(w: &mut W, vars: &List<Ref<SimVar>>, sub: &str) -> Result<()> {
    w.try_lines(
        U::simVarIndexRuns(vars)?.iter(),
        |w, (pos, idx, len, kind, first_var)| {
            if *kind == 1 {
                if *len > 1 {
                    wr!(w;
                        "memcpy(&data->localData[0]->realVars[", *idx, "], xloc + ", *pos, ", ", *len,
                        " * sizeof(double)); /* ",
                        cref_c_comment(first_var, &U::crefStrNoUnderscore(first_var.name.clone())?)?, " ... */"
                    );
                } else {
                    wr!(w; cref(&first_var.name, sub)?, " = xloc[", *pos, "];");
                }
            } else {
                wr!(w; cref(&first_var.name, sub)?, " = xloc[", *pos, "];");
            }
            Ok(())
        },
    )
}

pub(crate) fn equation_linear(w: &mut W, eq: &Ref<Eq>, ctx: &Context) -> Result<()> {
    if let Eq::SES_LINEAR {
        lSystem: ls,
        alternativeTearing: at,
        ..
    } = &**eq
    {
        let returnval = match at {
            Some(_) => "return 1;",
            None => "",
        };
        let returnval2 = match at {
            Some(_) => "return 0;",
            None => "",
        };
        let mut aux_functions = W::buffer();
        let resizable = nls_resizable(&U::simVarNames(ls.vars.clone()))?;
        wr!(w; "/* Linear equation system */\n" "int retValue;\n");
        if resizable {
            wr!(w;
                "double *aux_x = data->simulationInfo->linearSystemData[", ls.indexLinearSystem, "].x;\n",
                @nls_get_iter_vars(&U::simVarNames(ls.vars.clone()), "aux_x")
            );
        } else {
            wr!(w;
                "double aux_x[", ls.vars.len(), "] = { ",
                join(ls.vars.iter(), ",", |it| context_cref_old(&it.name, ctx, &mut aux_functions, 1))?, " };"
            );
        }
        let solve = if !resizable && ls.vars.len() == 1 {
            "solve_linear_system_small"
        } else {
            "solve_linear_system"
        };
        wr!(w;
            SNL,
            "infoStreamPrint(OMC_LOG_DT, 0, \"Solving linear system ", ls.index,
            " (STRICT TEARING SET if tearing enabled) at time = %18.10e\", data->localData[0]->timeValue);\n",
            when (Config::profileSome()?) {
                "SIM_PROF_TICK_EQ(modelInfoGetEquation(&data->modelData->modelDataXml,", ls.index,
                ").profileBlockIndex);"
            },
            SNL,
            when (ls.partOfJac) {
                "data->simulationInfo->linearSystemData[", ls.indexLinearSystem, "].parentJacobian = jacobian;"
            },
            SNL,
            "\n"
            "retValue = ",
            solve, "(data, threadData, ", ls.indexLinearSystem, ", &aux_x[0]);\n"
            "\n"
            "/* check if solution process was successful */\n"
            "if (retValue > 0){\n",
            in 2 {
                "const int indexes[2] = {1,", ls.index, "};\n"
                "raiseStreamPrintWithEquationIndexes(threadData, omc_dummyFileInfo, indexes, \"Solving linear "
                "system ",
                ls.index,
                " failed at time=%.15g.\\nFor more information please use -lv LOG_LS.\", "
                "data->localData[0]->timeValue);\n"
                "OMC_ERROR_CHECK();\n",
                returnval2, SNL
            },
            "}\n"
            "/* write solution */\n"
        );
        if resizable {
            nls_set_iter_vars(w, &U::simVarNames(ls.vars.clone()), "aux_x")?;
        } else {
            w.try_iter_idx(ls.vars.iter(), 0, "\n", |w, i0, it| {
                wr!(w; context_cref_no_prev_exp(&it.name, ctx, &mut aux_functions)?, " = aux_x[", i0, "];");
                Ok(())
            })?;
        }
        wr!(w;
            SNL,
            when (Config::profileSome()?) {
                "SIM_PROF_ACC_EQ(modelInfoGetEquation(&data->modelData->modelDataXml,", ls.index,
                ").profileBlockIndex);"
            },
            SNL,
            NL,
            returnval
        );
    }
    Ok(())
}

pub(crate) fn equation_linear_alternative_tearing(w: &mut W, eq: &Ref<Eq>, ctx: &Context) -> Result<()> {
    if let Eq::SES_LINEAR {
        lSystem: ls,
        alternativeTearing: Some(at),
        ..
    } = &**eq
    {
        let mut aux_functions = W::buffer();
        wr!(w;
            "/* Linear equation system */\n"
            "int retValue;\n"
            "\n"
            "infoStreamPrint(OMC_LOG_DT, 0, \"Solving linear system ", at.index, " (CASUAL TEARING SET, strict: ",
            ls.index, ") at time = %18.10e\", data->localData[0]->timeValue);\n",
            when (Config::profileSome()?) {
                "SIM_PROF_TICK_EQ(modelInfoGetEquation(&data->modelData->modelDataXml,", at.index,
                ").profileBlockIndex);"
            },
            SNL,
            "if (data->simulationInfo->linearSystemData[", at.indexLinearSystem,
            "].checkConstraints(data, threadData) == 1)\n"
            "{\n"
        );
        w.try_indent(2, |w| {
            wr!(w; "double aux_x[", at.vars.len(), "] = { ");
            w.try_iter(at.vars.iter(), ",", |w, it| {
                wr!(w; context_cref_no_prev_exp(&it.name, ctx, &mut aux_functions)?);
                Ok(())
            })?;
            wr!(w;
                " };\n"
                "retValue = solve_linear_system(data, threadData, ", at.indexLinearSystem, ", &aux_x[0]);\n"
                "/* The casual tearing set found a solution */\n"
                "if (retValue == 0){\n"
                "  /* write solution */\n"
            );
            w.try_indent(2, |w| {
                w.try_iter_idx(at.vars.iter(), 0, "\n", |w, i0, it| {
                    wr!(w; context_cref_no_prev_exp(&it.name, ctx, &mut aux_functions)?, " = aux_x[", i0, "];");
                    Ok(())
                })?;
                wr!(w;
                    SNL,
                    when (Config::profileSome()?) {
                        "SIM_PROF_ACC_EQ(modelInfoGetEquation(&data->modelData->modelDataXml,", at.index,
                        ").profileBlockIndex);"
                    },
                    SNL
                );
                Ok(())
            })?;
            w.lit("}\n");
            Ok(())
        })?;
        wr!(w;
            "}\n"
            "else\n"
            "{\n"
            "  infoStreamPrint(OMC_LOG_DT, 0, \"Constraints of the casual tearing set are violated! Now the strict "
            "tearing set is used.\");\n"
            "  /* Global constraints are violated. Use the strict tearing set now. */\n",
            in 2 {
                "data->simulationInfo->linearSystemData[", at.indexLinearSystem,
                "].strictTearingFunctionCall(data, threadData);\n"
            },
            "}"
        );
    }
    Ok(())
}

pub(crate) fn equation_mixed(
    w: &mut W,
    eq: &Ref<Eq>,
    ctx: &Context,
    tmp: &mut W,
    prefix: &str,
    clock: Clock,
) -> Result<()> {
    if let Eq::SES_MIXED {
        cont,
        index,
        discVars,
        indexMixedSystem,
        ..
    } = &**eq
    {
        equation_impl(tmp, clock, cont, ctx, prefix)?;
        wr!(w;
            "/* Continuous equation part */\n",
            when (Config::profileSome()?) {
                "SIM_PROF_TICK_EQ(modelInfoGetEquation(&data->modelData->modelDataXml,", *index,
                ").profileBlockIndex);"
            },
            SNL
        );
        w.try_iter_idx(discVars.iter(), 0, "\n", |w, i0, it| {
            wr!(w;
                "data->simulationInfo->mixedSystemData[", *indexMixedSystem, "].iterationVarsPtr[", i0,
                "] = (modelica_boolean*)&", cref(&it.name, "")?, ";"
            );
            Ok(())
        })?;
        w.lit(";\n");
        w.try_iter_idx(discVars.iter(), 0, "\n", |w, i0, it| {
            wr!(w;
                "data->simulationInfo->mixedSystemData[", *indexMixedSystem, "].iterationPreVarsPtr[", i0,
                "] = (modelica_boolean*)&", cref_pre(&it.name)?, ";"
            );
            Ok(())
        })?;
        wr!(w;
            ";\n"
            "solve_mixed_system(data, ", *indexMixedSystem, ");\n",
            when (Config::profileSome()?) {
                "SIM_PROF_ACC_EQ(modelInfoGetEquation(&data->modelData->modelDataXml,", *index,
                ").profileBlockIndex);"
            }
        );
    }
    Ok(())
}
