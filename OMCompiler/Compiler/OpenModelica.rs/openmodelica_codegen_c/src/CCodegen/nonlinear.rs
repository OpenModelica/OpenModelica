//! Nonlinear equation systems.

use super::prelude::*;

/// The functions of the nonlinear systems, by indexNonLinearSystem. The runtime takes the other
/// fields from the init file (SerializeInitBin.nonlinearSystem).
pub(crate) fn function_initial_non_linear_systems(
    w: &mut W,
    nonlinear_systems: &List<Ref<Eq>>,
    prefix: &str,
    clocks: &U::SystemClocks,
) -> Result<()> {
    let tempeqns = text(|w| {
        w.try_lines(nonlinear_systems.iter(), |w, eq| {
            if let Eq::SES_NONLINEAR {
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
        function_initial_non_linear_systems_temp(
            w,
            nonlinear_systems,
            prefix,
            clocks,
            &mut global_constraints_functions,
        )
    })?;
    wr!(w;
        "/* Prototypes for the strict sets (Dynamic Tearing) */\n",
        &tempeqns, SNL,
        "\n"
        "/* Global constraints for the casual sets */\n",
        &global_constraints_functions, SNL,
        "const NONLINEAR_SYSTEM_FUNCTIONS ", symbol_name(prefix, "nonlinearSystemFunctions"), "[] = {\n",
        in 2 { &entries, SNL },
        "};"
    );
    Ok(())
}

pub(crate) fn function_initial_non_linear_systems_temp(
    w: &mut W,
    nonlinear_systems: &List<Ref<Eq>>,
    model_prefix_name: &str,
    clocks: &U::SystemClocks,
    global_constraints_functions: &mut W,
) -> Result<()> {
    w.try_lines(nonlinear_systems.iter(), |w, eqn| match &**eqn {
        Eq::SES_MIXED { cont, .. } => function_initial_non_linear_systems_temp(
            w,
            &L::fill(cont.clone(), 1),
            model_prefix_name,
            clocks,
            global_constraints_functions,
        ),
        Eq::SES_NONLINEAR {
            nlSystem: nls,
            alternativeTearing: None,
            ..
        } => generate_non_linear_system_data(w, nls, 0, model_prefix_name, clocks),
        Eq::SES_NONLINEAR {
            nlSystem: nls,
            alternativeTearing: Some(at),
            ..
        } => {
            create_global_constraints_function(global_constraints_functions, eqn, clocks)?;
            wr!(w; @generate_non_linear_system_data(nls, 0, model_prefix_name, clocks), SNL);
            generate_non_linear_system_data(w, at, nls.index, model_prefix_name, clocks)
        }
        _ => Ok(()),
    })
}

/// The entry of a nonlinear system in function_initial_non_linear_systems, with the systems
/// inside it. indexStrict = 0: no dynamic tearing or strict set, else: casual set and indexStrict
/// is the index of the corresponding strict set.
pub(crate) fn generate_non_linear_system_data(
    w: &mut W,
    system: &Ref<SimCode::NonlinearSystem>,
    index_strict: i32,
    model_prefix_name: &str,
    clocks: &U::SystemClocks,
) -> Result<()> {
    let jacobian = match &system.jacobianMatrix {
        Some(x) if x.columns.is_empty() => W::buffer(),
        Some(x) if let SimCode::Sparsity::SPARSITY { .. } = &x.sparsityMatrix => {
            txt!(
                "\n"
                ".analyticalJacobianColumn = ", symbol_name(model_prefix_name, "functionJac"), &x.matrixName,
                "_column,\n"
                ".initialAnalyticalJacobian = ", symbol_name(model_prefix_name, "initialResizableAnalyticJacobian"),
                &x.matrixName, ","
            )
        }
        Some(x) => {
            txt!(
                "\n"
                ".analyticalJacobianColumn = ", symbol_name(model_prefix_name, "functionJac"), &x.matrixName,
                "_column,\n"
                ".initialAnalyticalJacobian = ", symbol_name(model_prefix_name, "initialAnalyticJacobian"),
                &x.matrixName, ","
            )
        }
        _ => W::buffer(),
    };
    let resizable_pattern = index_strict == 0
        && matches!(&system.jacobianMatrix, Some(x) if matches!(&x.sparsityMatrix, SimCode::Sparsity::SPARSITY { .. }));
    let static_data = if U::nlsStaticDataInInitFile(&system.crefs, &U::getSimCode()?)? {
        if resizable_pattern {
            txt!("\n" ".initializeStaticNLSData = initializeStaticDataNLS", system.index, ",")
        } else {
            W::buffer()
        }
    } else {
        txt!(
            "\n"
            ".initializeStaticNLSData = initializeStaticDataNLS", system.index, ",\n"
            ".freeStaticNLSData = freeStaticDataNLS", system.index, ","
        )
    };
    let casual = if index_strict != 0 {
        txt!(
            "\n"
            ".strictTearingFunctionCall = ", symbol_name(model_prefix_name, "eqFunction"), "_", index_strict, ",\n"
            ".checkConstraints = checkConstraints", system.index, ","
        )
    } else {
        W::buffer()
    };
    wr!(w;
        @function_initial_non_linear_systems_temp(&system.eqs, model_prefix_name, clocks, &mut W::buffer()), SNL,
        "[", system.indexNonLinearSystem, "] = {\n"
    );
    w.try_indent(2, |w| {
        if index_strict == 0 {
            wr!(w; ".residualFunc = residualFunc", system.index, ",");
            if U::residual_column_groups(system, &U::getSimCode()?)?.is_some() {
                wr!(w; "\n.residualFuncColumn = residualFuncColumn", system.index, ",");
            }
        } else {
            wr!(w; ".residualFuncConstraints = residualFuncConstraints", system.index, ",");
        }
        wr!(w;
            &jacobian, &static_data, &casual, SNL,
            ".getIterationVars = getIterationVarsNLS", system.index, ",",
            when (nls_resizable(&system.crefs)?) {
                NL,
                ".updateSize = updateSizeNLS", system.index, ","
            },
            SNL
        );
        Ok(())
    })?;
    w.lit("},");
    Ok(())
}

/// Creates a function which is called before each evaluation of the casual set to make sure that
/// the constraints are not violated.
pub(crate) fn create_global_constraints_function(w: &mut W, system: &Ref<Eq>, clocks: &U::SystemClocks) -> Result<()> {
    match &**system {
        Eq::SES_NONLINEAR {
            alternativeTearing: Some(at),
            ..
        } => {
            let constraints = text(|w| create_global_constraints(w, &at.eqs))?;
            wr!(w;
                "int checkConstraints", at.index, "(DATA *data, threadData_t *threadData)\n"
                "{\n",
                in 2 {
                    "const int equationIndexes[2] = {1,", at.index, "};\n",
                    &clock_indexes(clocks.of_system(at.index)), SNL,
                    @equation_with_profile(&istr(at.index), constraints.str()), SNL,
                    "return 1;\n"
                },
                "}\n"
                "\n"
            );
        }
        Eq::SES_LINEAR {
            alternativeTearing: Some(at),
            ..
        } => {
            let constraints = text(|w| create_global_constraints(w, &at.residual))?;
            wr!(w;
                "int checkConstraints", at.index, "(DATA *data, threadData_t *threadData)\n"
                "{\n",
                in 2 {
                    "const int equationIndexes[2] = {1,", at.index, "};\n",
                    &clock_indexes(clocks.of_system(at.index)), SNL,
                    @equation_with_profile(&istr(at.index), constraints.str()), SNL,
                    "return 1;\n"
                },
                "}\n"
                "\n"
            );
        }
        _ => {}
    }
    Ok(())
}

pub(crate) fn create_global_constraints(w: &mut W, inner_eqns: &List<Ref<Eq>>) -> Result<()> {
    w.try_lines(inner_eqns.iter(), |w, inner_eqn| {
        if let Eq::SES_SIMPLE_ASSIGN_CONSTRAINTS { cons, .. } = &**inner_eqn {
            w.try_lines(cons.iter(), |w, con| {
                if let DAE::Constraint::CONSTRAINT_DT {
                    constraint: c,
                    localCon,
                } = con
                {
                    let mut pre = W::buffer();
                    let mut l = Locals::default();
                    let condition = dae_exp(c, &SimCodeFunction::contextSimulationDiscrete(), &mut pre, &mut l.d())?;
                    wr!(w;
                        &l.vars, SNL,
                        &l.aux, SNL,
                        &pre, SNL,
                        "if (!", &condition, "){\n",
                        in 2 {
                            "debugString(OMC_LOG_DT_CONS, \"The following ",
                            if *localCon { "local" } else { "global" }, " constraint is violated:\\n",
                            exp_str(c)?, "\");\n"
                            "return 0;\n"
                        },
                        "}"
                    );
                }
                Ok(())
            })?;
        }
        Ok(())
    })
}

pub(crate) fn function_extra_residuals_pre_body(
    w: &mut W,
    eq: &Ref<Eq>,
    eqs: &mut W,
    prefix: &str,
    clock: Clock,
) -> Result<()> {
    System::tmpTickReset(0);
    if !is_residual(eq) {
        equation_impl(eqs, clock, eq, &SimCodeFunction::contextSimulationDiscrete(), prefix)?;
        function_extra_residuals_call(w, eq, prefix)?;
    }
    Ok(())
}

pub(crate) fn is_residual(eq: &Ref<Eq>) -> bool {
    matches!(
        &**eq,
        Eq::SES_RESIDUAL { .. } | Eq::SES_FOR_RESIDUAL { .. } | Eq::SES_GENERIC_RESIDUAL { .. }
    )
}

/// The call of an inner equation of a system, see function_extra_residuals_pre_body.
fn function_extra_residuals_call(w: &mut W, eq: &Ref<Eq>, prefix: &str) -> Result<()> {
    if !is_residual(eq) {
        wr!(w;
            "/* local constraints */\n",
            @create_local_constraints(eq), SNL,
            equation_call(eq, prefix, &SimCodeFunction::contextSimulationDiscrete())?, SNL,
            @error_check(&SimCodeFunction::contextSimulationDiscrete())
        );
    }
    Ok(())
}

pub(crate) fn function_extra_residuals_pre_body_jacobian(
    w: &mut W,
    eq: &Ref<Eq>,
    eqs: &mut W,
    prefix: &str,
    jacobian_name: &ArcStr,
    clock: Clock,
) -> Result<()> {
    System::tmpTickReset(0);
    if let Context::JACOBIAN_CONTEXT { jacHT, .. } = &SimCodeFunction::contextJacobian() {
        match &**eq {
            Eq::SES_RESIDUAL { .. } | Eq::SES_FOR_RESIDUAL { .. } | Eq::SES_GENERIC_RESIDUAL { .. } => {}
            _ => {
                equation_impl(
                    eqs,
                    clock,
                    eq,
                    &U::createJacContext(jacobian_name.clone(), jacHT.clone()),
                    prefix,
                )?;
                wr!(w;
                    "/* local constraints */\n",
                    @create_local_constraints(eq), SNL,
                    equation_call(eq, prefix, &U::createJacContext(jacobian_name.clone(), jacHT.clone()))?, SNL,
                    @error_check(&SimCodeFunction::contextJacobian())
                );
            }
        }
    }
    Ok(())
}

pub(crate) fn create_local_constraints(w: &mut W, eq: &Ref<Eq>) -> Result<()> {
    if let Eq::SES_SIMPLE_ASSIGN_CONSTRAINTS { cons, .. } = &**eq {
        w.try_lines(cons.iter(), |w, con| {
            if let DAE::Constraint::CONSTRAINT_DT {
                constraint: c,
                localCon: true,
            } = con
            {
                let mut pre = W::buffer();
                let mut l = Locals::default();
                let condition = dae_exp(c, &SimCodeFunction::contextSimulationDiscrete(), &mut pre, &mut l.d())?;
                wr!(w;
                    &l.vars, SNL,
                    &l.aux, SNL,
                    &pre, SNL,
                    "if (!", &condition, "){\n",
                    in 2 {
                        "debugString(OMC_LOG_DT_CONS, \"The following local constraint is violated:\\n",
                        exp_str(c)?, "\");\n"
                        "debugString(OMC_LOG_DT, \"Local constraints of the casual tearing set are violated! Let's "
                        "fail...\");\n"
                        "return 1;\n"
                    },
                    "}"
                );
            }
            Ok(())
        })?;
    }
    Ok(())
}

/// Prototypes of the functions of `system` that the systems array refers to. `which_set` is 1 for
/// the casual tearing set.
pub(crate) fn get_nls_prototypes(w: &mut W, system: &SimCode::NonlinearSystem, which_set: i32) -> Result<()> {
    let index = system.index;
    if which_set == 0 {
        wr!(w; "void residualFunc", index,
            "(RESIDUAL_USERDATA* userData, const double* xloc, double* res, const int* iflag);\n");
        if U::residual_column_groups(system, &U::getSimCode()?)?.is_some() {
            wr!(w; "void residualFuncColumn", index,
                "(RESIDUAL_USERDATA* userData, const double* xloc, double* res, const int* column);\n");
        }
    } else {
        wr!(w; "int residualFuncConstraints", index,
            "(RESIDUAL_USERDATA* userData, const double* xloc, double* res, const int* iflag);\n");
    }
    wr!(w;
        "void initializeStaticDataNLS", index,
        "(DATA* data, threadData_t *threadData, NONLINEAR_SYSTEM_DATA *inSystemData, modelica_boolean "
        "initSparsePattern, modelica_boolean initNonlinearPattern);\n"
        "void freeStaticDataNLS", index,
        "(DATA* data, threadData_t *threadData, NONLINEAR_SYSTEM_DATA *inSystemData);\n"
        "void getIterationVarsNLS", index, "(DATA* data, double *array);\n"
        "int updateSizeNLS", index, "(DATA *data, threadData_t *threadData);"
    );
    Ok(())
}

pub(crate) fn function_non_linear_residuals(
    w: &mut W,
    nonlinear_systems: &List<Ref<Eq>>,
    prefix: &str,
    clocks: &U::SystemClocks,
    prototypes: &mut W,
    full_path_prefix: &str,
    file_name_prefix: &str,
) -> Result<()> {
    w.try_iter(nonlinear_systems.iter(), "\n\n", |w, eqn| {
        System::tmpTickReset(0);
        match &**eqn {
            Eq::SES_MIXED { cont, .. } => {
                function_non_linear_residuals(
                    w,
                    &L::fill(cont.clone(), 1),
                    prefix,
                    clocks,
                    prototypes,
                    full_path_prefix,
                    file_name_prefix,
                )?;
            }
            Eq::SES_NONLINEAR {
                nlSystem: nls,
                alternativeTearing: None,
                ..
            } if let Some(x) = &nls.jacobianMatrix => {
                let residual_function = text(|w| {
                    generate_non_linear_residual_function(w, nls, prefix, 0, clocks, full_path_prefix, file_name_prefix)
                })?;
                let index_name = cat!("NLS", nls.index);
                let use_resizable = matches!(&x.sparsityMatrix, SimCode::Sparsity::SPARSITY { .. });
                let in_file = U::nlsStaticDataInInitFile(&nls.crefs, &U::getSimCode()?)?;
                let new_sparsity = text(|w| {
                    generate_resizable_sparse_data(
                        w,
                        &index_name,
                        "NONLINEAR_SYSTEM_DATA",
                        &x.sparsityMatrix,
                        &num_scalar_elems_exp(&x.seedVars)?,
                        &U::createJacContext(x.matrixName.clone(), x.crefsHT.clone()),
                    )
                })?;
                let sparse_data = if !in_file {
                    text(|w| {
                        generate_static_sparse_data(
                            w,
                            &index_name,
                            "NONLINEAR_SYSTEM_DATA",
                            &x.sparsity,
                            &x.coloredCols,
                            x.maxColorCols,
                        )
                    })?
                } else {
                    W::buffer()
                };
                let nonlinear_data = if !in_file {
                    text(|w| {
                        generate_static_nonlinear_data(
                            w,
                            &index_name,
                            "NONLINEAR_SYSTEM_DATA",
                            &x.nonlinear,
                            &x.nonlinearT,
                        )
                    })?
                } else {
                    W::buffer()
                };
                let body_static_data = text(|w| nls_static_data(w, &nls.crefs, &index_name, use_resizable))?;
                let update_iteration_vars = text(|w| get_iteration_vars(w, &nls.crefs, &index_name))?;
                get_nls_prototypes(prototypes, nls, 0)?;
                wr!(w;
                    &residual_function, SNL,
                    &new_sparsity, SNL,
                    &sparse_data, SNL,
                    &nonlinear_data, SNL,
                    &body_static_data, SNL,
                    &update_iteration_vars
                );
            }
            Eq::SES_NONLINEAR {
                nlSystem: nls,
                alternativeTearing: None,
                ..
            } => {
                let residual_function = text(|w| {
                    generate_non_linear_residual_function(w, nls, prefix, 0, clocks, full_path_prefix, file_name_prefix)
                })?;
                let index_name = cat!("NLS", nls.index);
                let in_file = U::nlsStaticDataInInitFile(&nls.crefs, &U::getSimCode()?)?;
                let new_sparsity =
                    text(|w| generate_resizable_empty_sparse_data(w, &index_name, "NONLINEAR_SYSTEM_DATA"))?;
                let sparse_data = if !in_file {
                    text(|w| generate_static_empty_sparse_data(w, &index_name, "NONLINEAR_SYSTEM_DATA"))?
                } else {
                    W::buffer()
                };
                let nonlinear_data = if !in_file {
                    text(|w| generate_static_empty_nonlinear_data(w, &index_name, "NONLINEAR_SYSTEM_DATA"))?
                } else {
                    W::buffer()
                };
                let body_static_data = text(|w| nls_static_data(w, &nls.crefs, &index_name, false))?;
                let update_iteration_vars = text(|w| get_iteration_vars(w, &nls.crefs, &index_name))?;
                get_nls_prototypes(prototypes, nls, 0)?;
                wr!(w;
                    &residual_function, SNL,
                    &new_sparsity, SNL,
                    &sparse_data, SNL,
                    &nonlinear_data, SNL,
                    &body_static_data, SNL,
                    &update_iteration_vars
                );
            }
            Eq::SES_NONLINEAR {
                nlSystem: nls,
                alternativeTearing: Some(at),
                ..
            } if let Some(x) = &nls.jacobianMatrix
                && let Some(_) = &at.jacobianMatrix =>
            {
                let residual_function = text(|w| {
                    generate_non_linear_residual_function(w, nls, prefix, 0, clocks, full_path_prefix, file_name_prefix)
                })?;
                let index_name = cat!("NLS", nls.index);
                let new_sparsity = text(|w| {
                    generate_resizable_sparse_data(
                        w,
                        &index_name,
                        "NONLINEAR_SYSTEM_DATA",
                        &x.sparsityMatrix,
                        &num_scalar_elems_exp(&x.seedVars)?,
                        &U::createJacContext(x.matrixName.clone(), x.crefsHT.clone()),
                    )
                })?;
                let in_file = U::nlsStaticDataInInitFile(&nls.crefs, &U::getSimCode()?)?;
                let sparse_data = if !in_file {
                    text(|w| {
                        generate_static_sparse_data(
                            w,
                            &index_name,
                            "NONLINEAR_SYSTEM_DATA",
                            &x.sparsity,
                            &x.coloredCols,
                            x.maxColorCols,
                        )
                    })?
                } else {
                    W::buffer()
                };
                let nonlinear_data = if !in_file {
                    text(|w| {
                        generate_static_nonlinear_data(
                            w,
                            &index_name,
                            "NONLINEAR_SYSTEM_DATA",
                            &x.nonlinear,
                            &x.nonlinearT,
                        )
                    })?
                } else {
                    W::buffer()
                };
                let use_resizable = matches!(&x.sparsityMatrix, SimCode::Sparsity::SPARSITY { .. });
                let body_static_data = text(|w| nls_static_data(w, &nls.crefs, &index_name, use_resizable))?;
                let update_iteration_vars = text(|w| get_iteration_vars(w, &nls.crefs, &index_name))?;
                let residual_function_casual = text(|w| {
                    generate_non_linear_residual_function(w, at, prefix, 1, clocks, full_path_prefix, file_name_prefix)
                })?;
                let index_name = cat!("NLS", at.index);
                let in_file_casual = U::nlsStaticDataInInitFile(&at.crefs, &U::getSimCode()?)?;
                let sparse_data_casual = if !in_file_casual {
                    text(|w| {
                        generate_static_sparse_data(
                            w,
                            &index_name,
                            "NONLINEAR_SYSTEM_DATA",
                            &x.sparsity,
                            &x.coloredCols,
                            x.maxColorCols,
                        )
                    })?
                } else {
                    W::buffer()
                };
                let nonlinear_data_casual = if !in_file_casual {
                    text(|w| {
                        generate_static_nonlinear_data(
                            w,
                            &index_name,
                            "NONLINEAR_SYSTEM_DATA",
                            &x.nonlinear,
                            &x.nonlinearT,
                        )
                    })?
                } else {
                    W::buffer()
                };
                let body_static_data_casual = text(|w| nls_static_data(w, &at.crefs, &index_name, false))?;
                let update_iteration_vars_casual = text(|w| get_iteration_vars(w, &at.crefs, &index_name))?;
                get_nls_prototypes(prototypes, nls, 0)?;
                get_nls_prototypes(prototypes, at, 1)?;
                wr!(w;
                    "/* start residuals for dynamic tearing sets */\n"
                    "/* strict tearing set */\n",
                    &residual_function, SNL,
                    &new_sparsity, SNL,
                    &sparse_data, SNL,
                    &nonlinear_data, SNL,
                    &body_static_data, SNL,
                    &update_iteration_vars, SNL,
                    "/* casual tearing set */\n",
                    &residual_function_casual, SNL,
                    &sparse_data_casual, SNL,
                    &nonlinear_data_casual, SNL,
                    &body_static_data_casual, SNL,
                    &update_iteration_vars_casual, SNL,
                    "/* end residuals for dynamic tearing sets */"
                );
            }
            Eq::SES_NONLINEAR {
                nlSystem: nls,
                alternativeTearing: Some(at),
                ..
            } => {
                let residual_function = text(|w| {
                    generate_non_linear_residual_function(w, nls, prefix, 0, clocks, full_path_prefix, file_name_prefix)
                })?;
                let index_name = cat!("NLS", nls.index);
                let in_file = U::nlsStaticDataInInitFile(&nls.crefs, &U::getSimCode()?)?;
                let new_sparsity =
                    text(|w| generate_resizable_empty_sparse_data(w, &index_name, "NONLINEAR_SYSTEM_DATA"))?;
                let sparse_data = if !in_file {
                    text(|w| generate_static_empty_sparse_data(w, &index_name, "NONLINEAR_SYSTEM_DATA"))?
                } else {
                    W::buffer()
                };
                let body_static_data = text(|w| nls_static_data(w, &nls.crefs, &index_name, false))?;
                let update_iteration_vars = text(|w| get_iteration_vars(w, &nls.crefs, &index_name))?;
                let residual_function_casual = text(|w| {
                    generate_non_linear_residual_function(w, at, prefix, 1, clocks, full_path_prefix, file_name_prefix)
                })?;
                let index_name = cat!("NLS", at.index);
                let in_file_casual = U::nlsStaticDataInInitFile(&at.crefs, &U::getSimCode()?)?;
                let sparse_data_casual = if !in_file_casual {
                    text(|w| generate_static_empty_sparse_data(w, &index_name, "NONLINEAR_SYSTEM_DATA"))?
                } else {
                    W::buffer()
                };
                let body_static_data_casual = text(|w| nls_static_data(w, &at.crefs, &index_name, false))?;
                let update_iteration_vars_casual = text(|w| get_iteration_vars(w, &at.crefs, &index_name))?;
                get_nls_prototypes(prototypes, nls, 0)?;
                get_nls_prototypes(prototypes, at, 1)?;
                wr!(w;
                    "/* start residuals for dynamic tearing sets */\n"
                    "/* strict tearing set */\n",
                    &residual_function, SNL,
                    &new_sparsity, SNL,
                    &sparse_data, SNL,
                    &body_static_data, SNL,
                    &update_iteration_vars, SNL,
                    "/* casual tearing set */\n",
                    &residual_function_casual, SNL,
                    &sparse_data_casual, SNL,
                    &body_static_data_casual, SNL,
                    &update_iteration_vars_casual, SNL,
                    "/* end residuals for dynamic tearing sets */"
                );
            }
            _ => {}
        }
        Ok(())
    })
}

/// InitializeStaticData<indexName> and freeStaticData<indexName> if the init file does not have
/// the iteration variables. If it has them, only for a resizable sparsity pattern a function that
/// adds it to what the runtime reads.
pub(crate) fn nls_static_data(
    w: &mut W,
    crefs: &List<Ref<Cr>>,
    index_name: &str,
    use_resizable_sparsity: bool,
) -> Result<()> {
    if U::nlsStaticDataInInitFile(crefs, &U::getSimCode()?)? {
        if use_resizable_sparsity {
            wr!(w;
                "\n"
                "OMC_DISABLE_OPT\n"
                "void initializeStaticData", index_name,
                "(DATA* data, threadData_t *threadData, NONLINEAR_SYSTEM_DATA *sysData, modelica_boolean "
                "initSparsePattern, modelica_boolean initNonlinearPattern)\n"
                "{\n"
                "  initializeStaticNLSData(data, threadData, sysData, 0, initNonlinearPattern);\n"
                "  if (initSparsePattern) {\n",
                in 4 { "initializeResizableSparsityPattern", index_name, "(sysData, threadData, data);\n" },
                "  }\n"
                "}"
            );
        }
    } else {
        generate_static_initial_data(w, crefs, index_name, use_resizable_sparsity)?;
    }
    Ok(())
}

pub(crate) fn system_residuals(
    w: &mut W,
    eqs: &List<Ref<Eq>>,
    resizable: bool,
    d: &mut Decls,
    inner_eqns: &mut W,
) -> Result<()> {
    w.try_iter_idx(eqs.iter(), 0, "\n", |w, i0, eq2| {
        match &**eq2 {
            Eq::SES_RESIDUAL {
                exp, index, res_index, ..
            } => {
                if resizable {
                    equation_residual_at(
                        w,
                        exp,
                        &mut Decls::new(d.vars, d.frees, inner_eqns),
                        *index,
                        &residual_offset(eqs, i0)?,
                    )?;
                } else {
                    equation_residual(w, exp, &mut Decls::new(d.vars, d.frees, inner_eqns), *index, *res_index)?;
                }
            }
            Eq::SES_FOR_RESIDUAL {
                res_index,
                exp,
                iterators,
                index,
                ..
            } => {
                let mut pre = W::buffer();
                let mut aux_function = W::buffer();
                let res_off = if resizable {
                    residual_offset(eqs, i0)?
                } else {
                    istr(*res_index)
                };
                let exp_part = dae_exp(
                    exp,
                    &SimCodeFunction::contextSimulationDiscrete(),
                    &mut pre,
                    &mut Decls::new(d.vars, d.frees, inner_eqns),
                )?;
                let for_part = text(|w| {
                    w.try_lines(iterators.iter(), |w, it| {
                        if let SimIterator::SIM_ITERATOR_RANGE {
                            name,
                            start,
                            stop,
                            step,
                            sub_iter,
                            ..
                        } = it
                        {
                            let iter = context_cref(
                                name,
                                &SimCodeFunction::contextOther(),
                                &mut pre,
                                &mut Decls::new(d.vars, d.frees, &mut aux_function),
                                "",
                            )?;
                            let start = dae_exp(
                                start,
                                &SimCodeFunction::contextSimulationDiscrete(),
                                &mut pre,
                                &mut Decls::new(d.vars, d.frees, &mut aux_function),
                            )?;
                            let stop = dae_exp(
                                stop,
                                &SimCodeFunction::contextSimulationDiscrete(),
                                &mut pre,
                                &mut Decls::new(d.vars, d.frees, &mut aux_function),
                            )?;
                            let step = dae_exp(
                                step,
                                &SimCodeFunction::contextSimulationDiscrete(),
                                &mut pre,
                                &mut Decls::new(d.vars, d.frees, &mut aux_function),
                            )?;
                            let sub_iter = text(|w| {
                                w.try_lines(sub_iter.iter(), |w, sub_i| {
                                    sub_iterator(
                                        w,
                                        sub_i,
                                        &iter,
                                        &SimCodeFunction::contextSimulationDiscrete(),
                                        &mut pre,
                                        &mut Decls::new(d.vars, d.frees, &mut aux_function),
                                        "",
                                    )
                                })
                            })?;
                            wr!(w;
                                "for(int ", &iter, "=", &start, "; (", &step, ") > 0 ? ", &iter, " <= (", &stop,
                                ") : ", &iter, " >= (", &stop, "); ", &iter, "+=", &step, "){\n",
                                &sub_iter
                            );
                        }
                        Ok(())
                    })
                })?;
                let end_for_part = join(iterators.iter(), "", |_| Ok("}"))?;
                // The flattened position: a sum of the offsets of nested iterators is not unique.
                let index_shift = text(|w| {
                    w.try_iter(iterators.iter(), "", |w, iterator| {
                        wr!(w;
                            for_iterator_body(
                                iterator, &SimCodeFunction::contextSimulationDiscrete(), &mut pre,
                                &mut Decls::new(d.vars, d.frees, &mut aux_function), ""
                            )?
                        );
                        Ok(())
                    })?;
                    wr!(w; "0", join(iterators.iter(), "", |_| Ok(")"))?);
                    Ok(())
                })?
                .into_string();
                let assignment = if Expression::isArrayType(&Expression::r#typeof(exp.clone())?) {
                    cat!(
                        &pre,
                        "copy_real_array_data_mem(",
                        &exp_part,
                        ", res+",
                        &res_off,
                        "+(",
                        &index_shift,
                        "));"
                    )
                } else {
                    cat!(&pre, "res[", &res_off, "+(", &index_shift, ")] = ", &exp_part, ";")
                };
                wr!(w;
                    when (Config::profileAll()?) { "SIM_PROF_TICK_EQ(", *index, ");" },
                    SNL,
                    &for_part, SNL,
                    &assignment, SNL,
                    &end_for_part, SNL,
                    when (Config::profileAll()?) { "SIM_PROF_ACC_EQ(", *index, ");" }
                );
            }
            Eq::SES_GENERIC_RESIDUAL {
                scal_indices,
                exp,
                iterators,
                res_index,
                ..
            } => {
                let mut pre = W::buffer();
                let mut aux_function = W::buffer();
                let idx_len = scal_indices.len();
                let exp_part = dae_exp(
                    exp,
                    &SimCodeFunction::contextSimulationDiscrete(),
                    &mut pre,
                    &mut Decls::new(d.vars, d.frees, inner_eqns),
                )?;
                let iter = text(|w| {
                    w.try_lines(iterators.iter(), |w, it| {
                        if let SimIterator::SIM_ITERATOR_RANGE {
                            name,
                            start,
                            stop,
                            step,
                            sub_iter,
                            ..
                        } = it
                        {
                            let iter = context_cref(
                                name,
                                &SimCodeFunction::contextOther(),
                                &mut pre,
                                &mut Decls::new(d.vars, d.frees, &mut aux_function),
                                "",
                            )?;
                            let start = dae_exp(
                                start,
                                &SimCodeFunction::contextSimulationDiscrete(),
                                &mut pre,
                                &mut Decls::new(d.vars, d.frees, &mut aux_function),
                            )?;
                            let stop = dae_exp(
                                stop,
                                &SimCodeFunction::contextSimulationDiscrete(),
                                &mut pre,
                                &mut Decls::new(d.vars, d.frees, &mut aux_function),
                            )?;
                            let step = dae_exp(
                                step,
                                &SimCodeFunction::contextSimulationDiscrete(),
                                &mut pre,
                                &mut Decls::new(d.vars, d.frees, &mut aux_function),
                            )?;
                            let sub_iter = text(|w| {
                                w.try_lines(sub_iter.iter(), |w, sub_i| {
                                    sub_iterator(
                                        w,
                                        sub_i,
                                        &iter,
                                        &SimCodeFunction::contextSimulationDiscrete(),
                                        &mut pre,
                                        &mut Decls::new(d.vars, d.frees, &mut aux_function),
                                        "",
                                    )
                                })
                            })?;
                            wr!(w;
                                "const int ", &iter, "_size = ((", &stop, ") - (", &start, ")) / (", &step,
                                ") + 1;\n"
                                "int ", &iter, "_loc = tmp % ", &iter, "_size;\n"
                                "int ", &iter, " = (", &step, ") * ", &iter, "_loc + (", &start, ");\n"
                                "tmp /= ", &iter, "_size;\n",
                                &sub_iter
                            );
                        }
                        Ok(())
                    })
                })?;
                let assignment = if Expression::isArrayType(&Expression::r#typeof(exp.clone())?) {
                    cat!(
                        &pre,
                        "copy_real_array_data_mem(",
                        &exp_part,
                        ", res+",
                        *res_index,
                        "+i_);"
                    )
                } else {
                    cat!(&pre, "res[", *res_index, "+i_] = ", &exp_part, ";")
                };
                wr!(w;
                    "const int idx_lst_", *res_index, "[", idx_len, "] = {",
                    join(scal_indices.iter(), ", ", |idx| Ok(istr(*idx)))?, "};\n"
                    "for(int i_=0; i_<", idx_len, "; i_++)\n"
                    "{\n",
                    in 2 {
                        "int tmp = idx_lst_", *res_index, "[i_];\n",
                        &iter, SNL,
                        &assignment, SNL
                    },
                    "}"
                );
            }
            _ => {}
        }
        Ok(())
    })
}

/// which_set: 0 is the strict set, 1 the casual set.
pub(crate) fn generate_non_linear_residual_function(
    w: &mut W,
    system: &Ref<SimCode::NonlinearSystem>,
    prefix: &str,
    which_set: i32,
    clocks: &U::SystemClocks,
    full_path_prefix: &str,
    file_name_prefix: &str,
) -> Result<()> {
    let clock = clocks.of_system(system.index);
    System::tmpTickReset(0);
    let mut l = Locals::default();
    let mut inner_eqns = W::buffer();
    let mut dummy_prototypes = W::buffer();
    let inner_nls_systems = text(|w| {
        function_non_linear_residuals(
            w,
            &system.eqs,
            prefix,
            clocks,
            &mut dummy_prototypes,
            full_path_prefix,
            file_name_prefix,
        )
    })?;
    let backup_outputs = if let ListNode::Cons { head: x, tail: rest } = &*system.eqs
        && let Eq::SES_INVERSE_ALGORITHM { knownOutputCrefs, .. } = &**x
        && rest.is_empty()
    {
        let body = text(|w| {
            w.try_iter_idx(knownOutputCrefs.iter(), 0, "\n", |w, i0, cr| {
                wr!(l.vars; cref_type(cr)?, " OLD_", i0, ";\n");
                wr!(w; "OLD_", i0, " = ", cref(cr, "")?, ";");
                Ok(())
            })
        })?;
        txt!("/* backup outputs of the algorithm */\n", &body)
    } else {
        W::buffer()
    };
    let restore_known_outputs = if let ListNode::Cons { head: x, tail: rest } = &*system.eqs
        && let Eq::SES_INVERSE_ALGORITHM { knownOutputCrefs, .. } = &**x
        && rest.is_empty()
    {
        let body = text(|w| {
            w.try_iter_idx(knownOutputCrefs.iter(), 0, "\n", |w, i0, cr| {
                wr!(w; cref(cr, "")?, " = OLD_", i0, ";");
                Ok(())
            })
        })?;
        txt!("/* restore previously known outputs of the algorithm */\n", &body)
    } else {
        W::buffer()
    };
    let resizable = nls_resizable(&system.crefs)?;
    let xlocs = if resizable {
        text(|w| nls_set_iter_vars(w, &system.crefs, "xloc"))?
    } else {
        text(|w| {
            w.try_iter_idx(system.crefs.iter(), 0, "\n", |w, i0, cr| {
                wr!(w; cref(cr, "")?, " = xloc[", i0, "];");
                Ok(())
            })
        })?
    };
    let nls_size = if resizable {
        cat!(
            "data->simulationInfo->nonlinearSystemData[",
            system.indexNonLinearSystem,
            "].size"
        )
    } else {
        istr(system.crefs.len())
    };
    // in other files the compiler can not inline the inner equations into the residual function
    let split = system.eqs.len() > config_int(&Flags::EQUATIONS_PER_FILE)?;
    let prebody = text(|w| {
        w.try_lines(system.eqs.iter(), |w, eq2| {
            if split {
                function_extra_residuals_call(w, eq2, prefix)
            } else {
                function_extra_residuals_pre_body(w, eq2, &mut inner_eqns, prefix, clock)
            }
        })
    })?;
    if split {
        equations_part_files(
            &mut inner_eqns,
            &system.eqs,
            clock,
            &SimCodeFunction::contextSimulationDiscrete(),
            prefix,
            full_path_prefix,
            file_name_prefix,
            "02nls",
        )?;
    }
    let body = if let ListNode::Cons { head: x, tail: rest } = &*system.eqs
        && let Eq::SES_INVERSE_ALGORITHM { knownOutputCrefs, .. } = &**x
        && rest.is_empty()
    {
        let init = text(|w| {
            w.try_iter_idx(system.crefs.iter(), 0, "\n", |w, i0, _| {
                wr!(w; "res[", i0, "] = 0;");
                Ok(())
            })
        })?;
        let known = text(|w| {
            w.try_iter_idx(knownOutputCrefs.iter(), 0, "\n", |w, i0, cr| {
                wr!(w;
                    "res[(int)fmod(", i0, ", ", system.crefs.len(), ")] += pow(OLD_", i0, " - ", cref(cr, "")?,
                    ", 2);"
                );
                Ok(())
            })
        })?;
        txt!(&init, SNL, &known)
    } else {
        text(|w| system_residuals(w, &system.eqs, resizable, &mut l.d(), &mut inner_eqns))?
    };
    let residual_function_header = if which_set == 0 {
        cat!(
            "void residualFunc",
            system.index,
            "(RESIDUAL_USERDATA* userData, const double* xloc, double* res, const int* iflag)"
        )
    } else {
        cat!(
            "int residualFuncConstraints",
            system.index,
            "(RESIDUAL_USERDATA* userData, const double* xloc, double* res, const int* iflag)"
        )
    };
    let return_value = if which_set == 1 { "return 0;" } else { "" };
    wr!(w;
        &inner_nls_systems, SNL,
        "\n"
        "/* inner equations */\n",
        &inner_eqns, SNL,
        NL,
        when (resizable) {
            when (which_set == 0) {
                "/* the size of the system for the actual sizes of the resizable arrays */\n"
                "int updateSizeNLS", system.index, "(DATA *data, threadData_t *threadData)\n"
                "{\n",
                in 2 {
                    "return ", join(system.crefs.iter(), " + ", |cr| Ok(nls_count(cr)?.into_owned()))?, ";\n"
                },
                "}"
            }
        },
        SNL,
        NL,
        &residual_function_header, SNL,
        "{\n"
        "  DATA *data = userData->data;\n"
        "  threadData_t *threadData = userData->threadData;\n"
    );
    w.try_indent(2, |w| {
        wr!(w;
            "const int equationIndexes[2] = {1,", system.index, "};\n"
            "int i,j;\n",
            &clock_indexes(clock), SNL,
            &l.vars, SNL,
            when (Config::profileAll()?) { "SIM_PROF_TICK_EQ(", system.index, ");" },
            SNL,
            when (Config::profileSome()?) {
                "SIM_PROF_ADD_NCALL_EQ(modelInfoGetEquation(&data->modelData->modelDataXml,", system.index,
                ").profileBlockIndex,1);"
            },
            SNL,
            "/* iteration variables */\n"
            "for (i=0; i<", &nls_size, "; i++) {\n"
            "  if (!isfinite(xloc[i])) {\n"
        );
        w.try_indent(4, |w| {
            if resizable {
                wr!(w;
                    "errorStreamPrint(OMC_LOG_NLS, 0, \"residualFunc", system.index,
                    ": Iteration variable %d is %g.\", i, xloc[i]);"
                );
            } else {
                wr!(w;
                    "errorStreamPrint(OMC_LOG_NLS, 0, \"residualFunc", system.index,
                    ": Iteration variable `%s` is %g.\",\n",
                    in 2 {
                        "modelInfoGetEquation(&data->modelData->modelDataXml, ", system.index,
                        ").vars[i], xloc[i]);"
                    }
                );
            }
            wr!(w;
                SNL,
                "for (j=0; j<", &nls_size, "; j++) {\n"
                "  res[j] = NAN;\n"
                "}\n"
                "raiseStreamPrintWithEquationIndexes(threadData, omc_dummyFileInfo, equationIndexes, \"residualFunc",
                system.index,
                " failed at time=%.15g.\\nFor more information please use -lv LOG_NLS.\", "
                "data->localData[0]->timeValue);\n"
                "OMC_ERROR_CHECK();\n"
            );
            Ok(())
        })?;
        wr!(w;
            "  }\n"
            "}\n",
            &xlocs, SNL,
            "/* backup outputs */\n",
            &backup_outputs, SNL,
            "/* pre body */\n",
            &prebody, SNL,
            "/* body */\n",
            &body, SNL,
            "/* restore known outputs */\n",
            &restore_known_outputs, SNL,
            when (Config::profileAll()?) { "SIM_PROF_ACC_EQ(", system.index, ");" },
            SNL,
            "_return: OMC_LABEL_UNUSED ;\n",
            &l.frees, SNL,
            return_value, SNL
        );
        Ok(())
    })?;
    w.lit("}");
    if which_set == 0 {
        residual_column_function(w, system, prefix, clock)?;
    }
    Ok(())
}

/// `residualFuncColumn` of a system that has it. The inner equations are the
/// functions of the residual function.
fn residual_column_function(w: &mut W, system: &SimCode::NonlinearSystem, prefix: &str, clock: Clock) -> Result<()> {
    let Some(groups) = U::residual_column_groups(system, &U::getSimCode()?)? else {
        return Ok(());
    };
    let ctx = SimCodeFunction::contextSimulationDiscrete();
    let crefs: Vec<_> = system.crefs.iter().collect();
    let (mut inner, mut residuals) = (Vec::new(), Vec::new());
    for eq in system.eqs.iter() {
        match &**eq {
            Eq::SES_SIMPLE_ASSIGN { cref, .. } => inner.push((eq, cref)),
            Eq::SES_RESIDUAL {
                exp, index, res_index, ..
            } => residuals.push((exp, *index, *res_index)),
            _ => {}
        }
    }
    let mut l = Locals::default();
    let mut restore = W::buffer();
    let mut saved = 0;
    let body = text(|w| {
        for group in &groups {
            let test = std::format!("if (bit & 0x{:x}u) {{\n", group.mask);
            wr!(w; &test);
            wr!(restore; &test);
            w.try_indent(2, |w| {
                let assigned = group.variable.iter().map(|i| crefs[*i]);
                for cr in assigned.chain(group.inner.iter().map(|k| inner[*k].1)) {
                    let name = cref(cr, "")?;
                    wr!(w; "old[", saved, "] = ", &name, ";\n");
                    wr!(restore; "  ", &name, " = old[", saved, "];\n");
                    saved += 1;
                }
                if let Some(i) = group.variable {
                    wr!(w; cref(crefs[i], "")?, " = xloc[", i, "];\n");
                }
                for k in &group.inner {
                    wr!(w; equation_call(inner[*k].0, prefix, &ctx)?, "\n", @error_check(&ctx), SNL);
                }
                for k in &group.residuals {
                    let (exp, index, res_index) = residuals[*k];
                    equation_residual(w, exp, &mut l.d(), index, res_index)?;
                    wr!(w; SNL);
                }
                Ok(())
            })?;
            wr!(w; "}\n");
            wr!(restore; "}\n");
        }
        Ok(())
    })?;
    wr!(w;
        "\n\n",
        &l.aux, SNL,
        "void residualFuncColumn", system.index,
        "(RESIDUAL_USERDATA* userData, const double* xloc, double* res, const int* column)\n"
        "{\n",
        in 2 {
            "DATA *data = userData->data;\n"
            "threadData_t *threadData = userData->threadData;\n"
            "const int equationIndexes[2] = {1,", system.index, "};\n",
            &clock_indexes(clock), SNL,
            "const unsigned int bit = 1u << *column;\n"
            "modelica_real old[", saved, "];\n",
            &l.vars, SNL,
            &body, SNL,
            &restore, SNL,
            "_return: OMC_LABEL_UNUSED ;\n",
            &l.frees, SNL
        },
        "}"
    );
    Ok(())
}

/// Nominal, min and max of an element of a non-scalarized real array, by its scalar index.
pub(crate) fn static_array_element_data(w: &mut W, cr: &Ref<Cr>) -> Result<()> {
    let sim_code = U::getSimCode()?;
    if !sim_code.scalarized {
        if CR::crefIsScalarWithAllConstSubs(cr)
            && !CRB::crefSubs(&CR::crefArrayGetFirstCref(cr)?)?.is_empty()
            && CRB::crefDims(cr)?.len() == CRB::crefSubs(&CR::crefArrayGetFirstCref(cr)?)?.len()
        {
            let simvar = U::cref2simvar(CR::crefStripSubs(cr)?, &U::getSimCode()?)?;
            match &*simvar.type_ {
                T::T_REAL { .. } => {
                    if simvar.index >= 0 {
                        let kind = if let VarKind::PARAM { .. } = &simvar.varKind {
                            "VAR_KIND_PARAMETER"
                        } else {
                            "VAR_KIND_VARIABLE"
                        };
                        let values = if let VarKind::PARAM { .. } = &simvar.varKind {
                            "Params"
                        } else {
                            "Vars"
                        };
                        let mut pre = W::buffer();
                        let mut l = Locals::default();
                        let offset = index_sub_recursive(
                            &L::restOrEmpty(CRB::crefDims(cr)?)?.reverse(),
                            &CRB::crefSubs(&CR::crefArrayGetFirstCref(cr)?)?.reverse(),
                            &SimCodeFunction::contextOther(),
                            &mut pre,
                            &mut l.d(),
                        )?;
                        let idx = cat!(
                            sim_var_index("real", values, &istr(simvar.index))?,
                            " + (",
                            &offset,
                            ")"
                        );
                        wr!(w;
                            "sysData->positiveNominal[i] = getPositiveNominalFromScalarIdx(data->simulationInfo, "
                            "data->modelData, ",
                            kind, ", ", &idx, ");\n"
                            "sysData->nominalSign[i] = getNominalSignFromScalarIdx(data->simulationInfo, "
                            "data->modelData, ",
                            kind, ", ", &idx, ");\n"
                            "sysData->min[i]     = getMinFromScalarIdx(data->simulationInfo, data->modelData, "
                            "VAR_TYPE_REAL, ",
                            kind, ", ", &idx, ");\n"
                            "sysData->max[i++]   = getMaxFromScalarIdx(data->simulationInfo, data->modelData, "
                            "VAR_TYPE_REAL, ",
                            kind, ", ", &idx, ");"
                        );
                    }
                }
                T::T_ARRAY { ty, .. } if let T::T_REAL { .. } = &**ty => {
                    if simvar.index >= 0 {
                        let kind = if let VarKind::PARAM { .. } = &simvar.varKind {
                            "VAR_KIND_PARAMETER"
                        } else {
                            "VAR_KIND_VARIABLE"
                        };
                        let values = if let VarKind::PARAM { .. } = &simvar.varKind {
                            "Params"
                        } else {
                            "Vars"
                        };
                        let mut pre = W::buffer();
                        let mut l2 = Locals::default();
                        let offset = index_sub_recursive(
                            &L::restOrEmpty(CRB::crefDims(cr)?)?.reverse(),
                            &CRB::crefSubs(&CR::crefArrayGetFirstCref(cr)?)?.reverse(),
                            &SimCodeFunction::contextOther(),
                            &mut pre,
                            &mut l2.d(),
                        )?;
                        let idx = cat!(
                            sim_var_index("real", values, &istr(simvar.index))?,
                            " + (",
                            &offset,
                            ")"
                        );
                        wr!(w;
                            "sysData->positiveNominal[i] = getPositiveNominalFromScalarIdx(data->simulationInfo, "
                            "data->modelData, ",
                            kind, ", ", &idx, ");\n"
                            "sysData->nominalSign[i] = getNominalSignFromScalarIdx(data->simulationInfo, "
                            "data->modelData, ",
                            kind, ", ", &idx, ");\n"
                            "sysData->min[i]     = getMinFromScalarIdx(data->simulationInfo, data->modelData, "
                            "VAR_TYPE_REAL, ",
                            kind, ", ", &idx, ");\n"
                            "sysData->max[i++]   = getMaxFromScalarIdx(data->simulationInfo, data->modelData, "
                            "VAR_TYPE_REAL, ",
                            kind, ", ", &idx, ");"
                        );
                    }
                }
                _ => {}
            }
        }
    }
    Ok(())
}

pub(crate) fn generate_static_initial_data(
    w: &mut W,
    crefs: &List<Ref<Cr>>,
    index_name: &str,
    use_resizable_sparsity: bool,
) -> Result<()> {
    let body_static_data = text(|w| {
        w.try_lines(crefs.iter(), |w, cr| {
            let c_comment = cat!("/* static nls data for ", U::crefStrNoUnderscore(cr.clone())?, " */");
            if nls_resizable_cref(cr)? {
                let simvar = U::cref2simvar(CR::crefRemovePrePrefix(cr.clone()), &U::getSimCode()?)?;
                match &*simvar.type_ {
                    T::T_REAL { .. } => {
                        let kind = ls_var_kind(&simvar)?;
                        let first = real_scalar_index(&simvar)?;
                        wr!(w;
                            &c_comment, SNL,
                            "for (k_ = 0; k_ < ", nls_count(cr)?, "; k_++) {\n",
                            in 2 {
                                "sysData->positiveNominal[i] = "
                                "getPositiveNominalFromScalarIdx(data->simulationInfo, data->modelData, ",
                                kind, ", ", &first, " + k_);\n"
                                "sysData->nominalSign[i] = getNominalSignFromScalarIdx(data->simulationInfo, "
                                "data->modelData, ",
                                kind, ", ", &first, " + k_);\n"
                                "sysData->min[i]     = getMinFromScalarIdx(data->simulationInfo, data->modelData, "
                                "VAR_TYPE_REAL, ",
                                kind, ", ", &first, " + k_);\n"
                                "sysData->max[i++]   = getMaxFromScalarIdx(data->simulationInfo, data->modelData, "
                                "VAR_TYPE_REAL, ",
                                kind, ", ", &first, " + k_);\n"
                            },
                            "}"
                        );
                    }
                    T::T_ARRAY { ty, .. } if let T::T_REAL { .. } = &**ty => {
                        let kind = ls_var_kind(&simvar)?;
                        let first = real_scalar_index(&simvar)?;
                        wr!(w;
                            &c_comment, SNL,
                            "for (k_ = 0; k_ < ", nls_count(cr)?, "; k_++) {\n",
                            in 2 {
                                "sysData->positiveNominal[i] = "
                                "getPositiveNominalFromScalarIdx(data->simulationInfo, data->modelData, ",
                                kind, ", ", &first, " + k_);\n"
                                "sysData->nominalSign[i] = getNominalSignFromScalarIdx(data->simulationInfo, "
                                "data->modelData, ",
                                kind, ", ", &first, " + k_);\n"
                                "sysData->min[i]     = getMinFromScalarIdx(data->simulationInfo, data->modelData, "
                                "VAR_TYPE_REAL, ",
                                kind, ", ", &first, " + k_);\n"
                                "sysData->max[i++]   = getMaxFromScalarIdx(data->simulationInfo, data->modelData, "
                                "VAR_TYPE_REAL, ",
                                kind, ", ", &first, " + k_);\n"
                            },
                            "}"
                        );
                    }
                    _ => {
                        wr!(w;
                            &c_comment, SNL,
                            "for (k_ = 0; k_ < ", nls_count(cr)?, "; k_++) {\n"
                            "  sysData->positiveNominal[i] = 1.0;\n"
                            "  sysData->min[i]     = -DBL_MAX;\n"
                            "  sysData->max[i++]   = DBL_MAX;\n"
                            "}"
                        );
                    }
                }
            } else {
                let simvar = U::cref2simvar(CR::crefRemovePrePrefix(cr.clone()), &U::getSimCode()?)?;
                match &*simvar.type_ {
                    T::T_REAL { .. } => {
                        let kind = if let VarKind::PARAM { .. } = &simvar.varKind {
                            "VAR_KIND_PARAMETER"
                        } else {
                            "VAR_KIND_VARIABLE"
                        };
                        let elem_data = text(|w| static_array_element_data(w, cr))?;
                        if !elem_data.is_empty() {
                            wr!(w; &c_comment, SNL, &elem_data);
                        } else {
                            if simvar.index < 0 {
                                wr!(w;
                                    &c_comment, SNL,
                                    "/* Use default scaling/bounds for unresolved temporary indices (e.g. "
                                    "symbolic-adjoint loop vars). */\n"
                                    "sysData->positiveNominal[i] = 1.0;\n"
                                    "sysData->min[i]     = -DBL_MAX;\n"
                                    "sysData->max[i++]   = DBL_MAX;"
                                );
                            } else {
                                let values = if let VarKind::PARAM { .. } = &simvar.varKind {
                                    "Params"
                                } else {
                                    "Vars"
                                };
                                let idx = sim_var_index("real", values, &istr(simvar.index))?;
                                wr!(w;
                                    &c_comment, SNL,
                                    "sysData->positiveNominal[i] = "
                                    "getPositiveNominalFromScalarIdx(data->simulationInfo, data->modelData, ",
                                    kind, ", ", &idx, ");\n"
                                    "sysData->nominalSign[i] = getNominalSignFromScalarIdx(data->simulationInfo, "
                                    "data->modelData, ",
                                    kind, ", ", &idx, ");\n"
                                    "sysData->min[i]     = getMinFromScalarIdx(data->simulationInfo, "
                                    "data->modelData, VAR_TYPE_REAL, ",
                                    kind, ", ", &idx, ");\n"
                                    "sysData->max[i++]   = getMaxFromScalarIdx(data->simulationInfo, "
                                    "data->modelData, VAR_TYPE_REAL, ",
                                    kind, ", ", &idx, ");"
                                );
                            }
                        }
                    }
                    T::T_INTEGER { .. } => {
                        wr!(w;
                            &c_comment, SNL,
                            "sysData->positiveNominal[i] = 1.0;\n"
                            "sysData->min[i]     = integer_get(", cref_attributes(cr)?, ".min, 0);\n"
                            "sysData->max[i++]   = integer_get(", cref_attributes(cr)?, ".max, 0);"
                        );
                    }
                    _ => {
                        let elem_data = text(|w| static_array_element_data(w, cr))?;
                        if !elem_data.is_empty() {
                            wr!(w; &c_comment, SNL, &elem_data);
                        } else {
                            wr!(w;
                                &c_comment, SNL,
                                "sysData->positiveNominal[i] = 1.0;\n"
                                "sysData->min[i]     = -DBL_MAX;\n"
                                "sysData->max[i++]   = DBL_MAX;"
                            );
                        }
                    }
                }
            }
            Ok(())
        })
    })?;
    let sparsity_init_call = if !use_resizable_sparsity {
        cat!("initializeSparsePattern", index_name, "(sysData);")
    } else {
        cat!(
            "initializeResizableSparsityPattern",
            index_name,
            "(sysData, threadData, data);"
        )
    };
    wr!(w;
        "\n"
        "OMC_DISABLE_OPT\n"
        "void initializeStaticData", index_name,
        "(DATA* data, threadData_t *threadData, NONLINEAR_SYSTEM_DATA *sysData, modelica_boolean "
        "initSparsePattern, modelica_boolean initNonlinearPattern)\n"
        "{\n"
        "  int i=0, k_=0;\n",
        in 2 {
            &body_static_data, SNL,
            "/* initial sparse pattern */\n"
            "if (initSparsePattern) {\n",
            in 2 { &sparsity_init_call, SNL },
            "}\n"
            "if (initNonlinearPattern) {\n",
            in 2 { "initializeNonlinearPattern", index_name, "(sysData);\n" },
            "}\n"
        },
        "}\n"
        "\n"
        "OMC_DISABLE_OPT\n"
        "void freeStaticData", index_name,
        "(DATA* data, threadData_t *threadData, NONLINEAR_SYSTEM_DATA *sysData)\n"
        "{\n"
        "  freeSparsePattern(sysData->sparsePattern);\n"
        "  sysData->sparsePattern = NULL;\n"
        "}"
    );
    Ok(())
}

/// Whether an iteration variable of an algebraic loop is a whole resizable array.
pub(crate) fn nls_resizable(crefs: &List<Ref<Cr>>) -> Result<bool> {
    any(crefs.iter(), |cr| {
        U::isWholeResizableArray(cr, &U::cref2simvar(cr.clone(), &U::getSimCode()?)?)
    })
}

/// The scalar index of the first element of a real variable at runtime.
pub(crate) fn real_scalar_index(var: &Ref<SimVar>) -> Result<String> {
    if let VarKind::PARAM { .. } = &var.varKind {
        Ok(cat!("data->simulationInfo->realParamsIndex[", var.index, "]"))
    } else {
        Ok(cat!("data->simulationInfo->realVarsIndex[", var.index, "]"))
    }
}

pub(crate) fn nls_resizable_cref(cr: &Ref<Cr>) -> Result<bool> {
    let simvar = U::cref2simvar(cr.clone(), &U::getSimCode()?)?;
    Ok(U::isWholeResizableArray(cr, &simvar)?)
}

/// The number of scalar iteration variables of cr at runtime.
pub(crate) fn nls_count(cr: &Ref<Cr>) -> Result<Str> {
    let simvar = U::cref2simvar(cr.clone(), &U::getSimCode()?)?;
    if U::isWholeResizableArray(cr, &simvar)? {
        let mut pre = W::buffer();
        let mut l = Locals::default();
        Ok(cat!(
            "(",
            dae_exp(
                &U::simVarSizeExp(&simvar)?,
                &SimCodeFunction::contextSimulationNonDiscrete(),
                &mut pre,
                &mut l.d()
            )?,
            ")"
        )
        .into())
    } else {
        Ok("1".into())
    }
}

/// The iteration variables from the vector src, whole resizable arrays element by element.
pub(crate) fn nls_set_iter_vars(w: &mut W, crefs: &List<Ref<Cr>>, src: &str) -> Result<()> {
    let body = text(|w| {
        w.try_lines(crefs.iter(), |w, cr| {
            let simvar = U::cref2simvar(cr.clone(), &U::getSimCode()?)?;
            if U::isWholeResizableArray(cr, &simvar)? {
                wr!(w;
                    "for (k_ = 0; k_ < ", nls_count(cr)?, "; k_++) ", input_value(&simvar, "k_")?, " = ", src,
                    "[o_++];"
                );
            } else {
                wr!(w; cref(cr, "")?, " = ", src, "[o_++];");
            }
            Ok(())
        })
    })?;
    wr!(w;
        "{\n"
        "  int o_ = 0, k_ = 0;\n",
        in 2 { &body, SNL },
        "}"
    );
    Ok(())
}

/// The iteration variables into the vector dst, whole resizable arrays element by element.
pub(crate) fn nls_get_iter_vars(w: &mut W, crefs: &List<Ref<Cr>>, dst: &str) -> Result<()> {
    let body = text(|w| {
        w.try_lines(crefs.iter(), |w, cr| {
            let simvar = U::cref2simvar(cr.clone(), &U::getSimCode()?)?;
            if U::isWholeResizableArray(cr, &simvar)? {
                wr!(w;
                    "for (k_ = 0; k_ < ", nls_count(cr)?, "; k_++) ", dst, "[o_++] = ", input_value(&simvar, "k_")?,
                    ";"
                );
            } else {
                wr!(w; dst, "[o_++] = ", cref(cr, "")?, ";");
            }
            Ok(())
        })
    })?;
    wr!(w;
        "{\n"
        "  int o_ = 0, k_ = 0;\n",
        in 2 { &body, SNL },
        "}"
    );
    Ok(())
}

/// The position of the i0-th equation of an algebraic loop in its residual vector at runtime.
pub(crate) fn residual_offset(eqs: &List<Ref<Eq>>, i0: i32) -> Result<String> {
    let mut pre = W::buffer();
    let mut l = Locals::default();
    Ok(cat!(
        "(",
        dae_exp(
            &U::residualOffsetExp(eqs, i0)?,
            &SimCodeFunction::contextSimulationNonDiscrete(),
            &mut pre,
            &mut l.d()
        )?,
        ")"
    ))
}

pub(crate) fn get_iteration_vars(w: &mut W, crefs: &List<Ref<Cr>>, index_name: &str) -> Result<()> {
    let vars = if nls_resizable(crefs)? {
        text(|w| nls_get_iter_vars(w, crefs, "array"))?
    } else {
        text(|w| {
            w.try_iter_idx(crefs.iter(), 0, "\n", |w, i0, cr| {
                wr!(w; "array[", i0, "] = ", cref(cr, "")?, ";");
                Ok(())
            })
        })?
    };
    wr!(w;
        "\n"
        "OMC_DISABLE_OPT\n"
        "void getIterationVars", index_name, "(DATA* data, double *array)\n"
        "{\n",
        in 2 { &vars, SNL },
        "}"
    );
    Ok(())
}

pub(crate) fn equation_nonlinear(w: &mut W, eq: &Ref<Eq>, ctx: &Context) -> Result<()> {
    if let Eq::SES_NONLINEAR {
        nlSystem: nls,
        alternativeTearing: at,
        ..
    } = &**eq
    {
        wr!(w;
            "int retValue;\n"
            "infoStreamPrint(OMC_LOG_DT, 0, \"Solving nonlinear system ", nls.index,
            " (STRICT TEARING SET if tearing enabled) at time = %18.10e\", data->localData[0]->timeValue);\n",
            when (Config::profileSome()?) {
                "SIM_PROF_TICK_EQ(modelInfoGetEquation(&data->modelData->modelDataXml,", nls.index,
                ").profileBlockIndex);\n"
                "SIM_PROF_ADD_NCALL_EQ(modelInfoGetEquation(&data->modelData->modelDataXml,", nls.index,
                ").profileBlockIndex,-1);"
            },
            SNL,
            "/* get old value */\n"
        );
        if nls_resizable(&nls.crefs)? {
            nls_get_iter_vars(
                w,
                &nls.crefs,
                &cat!(
                    "data->simulationInfo->nonlinearSystemData[",
                    nls.indexNonLinearSystem,
                    "].nlsxOld"
                ),
            )?;
        } else {
            w.try_iter_idx(nls.crefs.iter(), 0, "\n", |w, i0, name| {
                let mut aux_function = W::buffer();
                let start = context_cref_no_prev_exp(name, ctx, &mut aux_function)?;
                wr!(w;
                    "data->simulationInfo->nonlinearSystemData[", nls.indexNonLinearSystem, "].nlsxOld[", i0,
                    "] = ", &start, ";"
                );
                Ok(())
            })?;
        }
        wr!(w;
            SNL,
            "retValue = solve_nonlinear_system(data, threadData, ", nls.indexNonLinearSystem, ");\n"
            "/* check if solution process was successful */\n"
            "if (retValue > 0){\n"
        );
        w.try_indent(2, |w| {
            wr!(w;
                "const int indexes[2] = {1,", nls.index, "};\n"
                "raiseStreamPrintWithEquationIndexes(threadData, omc_dummyFileInfo, indexes, \"Solving non-linear "
                "system ",
                nls.index,
                " failed at time=%.15g.\\nFor more information please use -lv LOG_NLS.\", "
                "data->localData[0]->timeValue);\n"
                "OMC_ERROR_CHECK();\n"
            );
            if at.is_some() {
                w.lit("return 0;");
            }
            w.soft_nl();
            Ok(())
        })?;
        wr!(w; "}\n" "/* write solution */\n");
        if nls_resizable(&nls.crefs)? {
            nls_set_iter_vars(
                w,
                &nls.crefs,
                &cat!(
                    "data->simulationInfo->nonlinearSystemData[",
                    nls.indexNonLinearSystem,
                    "].nlsx"
                ),
            )?;
        } else {
            w.try_iter_idx(nls.crefs.iter(), 0, "\n", |w, i0, name| {
                let mut aux_function = W::buffer();
                wr!(w;
                    context_cref_no_prev_exp(name, ctx, &mut aux_function)?,
                    " = data->simulationInfo->nonlinearSystemData[", nls.indexNonLinearSystem, "].nlsx[", i0, "];"
                );
                Ok(())
            })?;
        }
        wr!(w;
            SNL,
            when (Config::profileSome()?) {
                "SIM_PROF_ACC_EQ(modelInfoGetEquation(&data->modelData->modelDataXml,", nls.index,
                ").profileBlockIndex);"
            },
            SNL
        );
        if at.is_some() {
            w.lit("return 1;");
        }
    }
    Ok(())
}

pub(crate) fn equation_nonlinear_alternative_tearing(w: &mut W, eq: &Ref<Eq>) -> Result<()> {
    if let Eq::SES_NONLINEAR {
        nlSystem: nls,
        alternativeTearing: Some(at),
        ..
    } = &**eq
    {
        wr!(w;
            "int retValue;\n"
            "infoStreamPrint(OMC_LOG_DT, 0, \"Solving nonlinear system ", at.index,
            " (CASUAL TEARING SET, strict: ", nls.index, ") at time = %18.10e\", data->localData[0]->timeValue);\n",
            when (Config::profileSome()?) {
                "SIM_PROF_TICK_EQ(modelInfoGetEquation(&data->modelData->modelDataXml,", at.index,
                ").profileBlockIndex);\n"
                "SIM_PROF_ADD_NCALL_EQ(modelInfoGetEquation(&data->modelData->modelDataXml,", at.index,
                ").profileBlockIndex,-1);"
            },
            SNL,
            "\n"
            "if (data->simulationInfo->nonlinearSystemData[", at.indexNonLinearSystem,
            "].checkConstraints(data, threadData) == 1)\n"
            "{\n"
            "  /* get old value */\n"
        );
        w.try_indent(2, |w| {
            w.try_iter_idx(at.crefs.iter(), 0, "\n", |w, i0, name| {
                let start = cref(name, "")?;
                wr!(w;
                    "data->simulationInfo->nonlinearSystemData[", at.indexNonLinearSystem, "].nlsxOld[", i0, "] = ",
                    &start, ";"
                );
                Ok(())
            })?;
            wr!(w;
                SNL,
                "retValue = solve_nonlinear_system(data, threadData, ", at.indexNonLinearSystem, ");\n"
                "/* The casual tearing set found a solution */\n"
                "if (retValue == 0){\n"
                "  /* write solution */\n"
            );
            w.try_indent(2, |w| {
                w.try_iter_idx(at.crefs.iter(), 0, "\n", |w, i0, name| {
                    wr!(w;
                        cref(name, "")?, " = data->simulationInfo->nonlinearSystemData[", at.indexNonLinearSystem,
                        "].nlsx[", i0, "];"
                    );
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
                "data->simulationInfo->nonlinearSystemData[", at.indexNonLinearSystem,
                "].strictTearingFunctionCall(data, threadData);\n"
            },
            "}"
        );
    }
    Ok(())
}

pub(crate) fn function_non_linear_residuals_multi_file(
    w: &mut W,
    systems: &List<Ref<Eq>>,
    equations_per_file: i32,
    full_path_prefix: &str,
    file_name_prefix: &str,
    part_name: &str,
    prefix: &str,
    clocks: &U::SystemClocks,
) -> Result<()> {
    let parts = U::unbalancedEqSystemPartition(U::selectNLEqSys(systems.clone())?, equations_per_file)?;
    if parts.is_empty() {
        return Ok(());
    }
    let mut prototypes = W::buffer();
    if let Some([eqs]) = elems(&parts) {
        return function_non_linear_residuals(
            w,
            eqs,
            prefix,
            clocks,
            &mut prototypes,
            full_path_prefix,
            file_name_prefix,
        );
    }
    for eqs in parts.iter() {
        let mut file = PartFile::new(full_path_prefix, file_name_prefix, part_name)?;
        let path = file.path.clone();
        wr!(file.w;
            "/* Non Linear Systems ", path, " */\n",
            @simulation_file_header(file_name_prefix), SNL,
            "#include \"", file_name_prefix, "_12jac.h\"\n"
            "#include \"simulation/arrayIndex.h\"\n"
            "\n"
            "#if defined(__cplusplus)\n"
            "extern \"C\" {\n"
            "#endif\n",
            @function_non_linear_residuals(eqs, prefix, clocks, &mut prototypes, full_path_prefix, file_name_prefix), SNL,
            "#if defined(__cplusplus)\n"
            "}\n"
            "#endif\n",
            NL
        );
        file.write()?;
    }
    w.put(&prototypes);
    Ok(())
}
