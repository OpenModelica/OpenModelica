//! Dynamic optimization.

use super::prelude::*;

pub(crate) fn optimization_components(
    w: &mut W,
    class_attributes: &List<DAE::ClassAttributes>,
    sc: &Ref<SimCode::SimCode>,
    prefix: &str,
) -> Result<()> {
    if class_attributes.is_empty() {
        let fail = "omc_no_optimica();\nreturn -1;";
        wr!(w;
            "int ", symbol_name(prefix, "mayer"), "(DATA* data, modelica_real** res,short *i) {\n",
            in 2 { &fail, SNL },
            "}\n"
            "int ", symbol_name(prefix, "lagrange"), "(DATA* data, modelica_real** res, short * i1, short*i2) {\n",
            in 2 { &fail, SNL },
            "}\n"
            "int ", symbol_name(prefix, "getInputVarIndicesInOptimization"),
            "(DATA* data, int* input_var_indices, int* loop_input_indices) {\n",
            in 2 { &fail, SNL },
            "}\n"
            "int ", symbol_name(prefix, "pickUpBoundsForInputsInOptimization"),
            "(DATA* data, modelica_real* min, modelica_real* max, modelica_real*nominal, modelica_boolean "
            "*useNominal, char ** name, modelica_real * start, modelica_real * startTimeOpt) {\n",
            in 2 { &fail, SNL },
            "}\n"
            "int ", symbol_name(prefix, "setInputData"), "(DATA *data) {\n",
            in 2 { &fail, SNL },
            "}\n"
            "int ", symbol_name(prefix, "getTimeGrid"),
            "(DATA *data, modelica_integer * nsi, modelica_integer**idx) {\n",
            in 2 { &fail, SNL },
            "}"
        );
    } else {
        w.try_lines(class_attributes.iter(), |w, class_attribute| {
            optimization_components1(w, class_attribute, sc, prefix)
        })?;
    }
    Ok(())
}

pub(crate) fn optimization_components1(
    w: &mut W,
    class_attribute: &DAE::ClassAttributes,
    sc: &Ref<SimCode::SimCode>,
    prefix: &str,
) -> Result<()> {
    let mut l = Locals::default();
    let mut pre = W::buffer();
    let objective_function = if class_attribute.objetiveE.is_some() {
        let set_mayer_index = if cref_to_index(&CR::createDifferentiatedCrefName(
            &CR::makeUntypedCrefIdent(ArcStr::from(BackendDAE::optimizationMayerTermName)),
            CR::makeUntypedCrefIdent(literal!("dummyVarC")),
            &literal!("C"),
        )?)? != -2
        {
            txt!(
                "*index_Dres = ",
                cref_to_index(
                    &CR::createDifferentiatedCrefName(
                        &CR::makeUntypedCrefIdent(ArcStr::from(BackendDAE::optimizationMayerTermName)),
                        CR::makeUntypedCrefIdent(literal!("dummyVarC")), &literal!("C")
                    )?
                )?,
                ";\n"
                "return 0;"
            )
        } else {
            W::buffer()
        };
        txt!(
            "*res = &",
            cref(
                &CR::makeUntypedCrefIdent(ArcStr::from(BackendDAE::optimizationMayerTermName)),
                ""
            )?,
            ";\n",
            &set_mayer_index
        )
    } else {
        W::buffer()
    };
    let start_time_opt = if let Some(exp) = &class_attribute.startTimeE {
        let start_time_opt_exp = dae_exp(exp, &SimCodeFunction::contextOther(), &mut pre, &mut l.d())?;
        cat!("*startTimeOpt = ", &start_time_opt_exp, ";")
    } else {
        String::new()
    };
    let objective_integrand = if class_attribute.objectiveIntegrandE.is_some() {
        let set_lagrange_index = if cref_to_index(&CR::createDifferentiatedCrefName(
            &CR::makeUntypedCrefIdent(ArcStr::from(BackendDAE::optimizationLagrangeTermName)),
            CR::makeUntypedCrefIdent(literal!("dummyVarB")),
            &literal!("B"),
        )?)? != -2
        {
            txt!(
                "*index_DresB = ",
                cref_to_index(
                    &CR::createDifferentiatedCrefName(
                        &CR::makeUntypedCrefIdent(ArcStr::from(BackendDAE::optimizationLagrangeTermName)),
                        CR::makeUntypedCrefIdent(literal!("dummyVarB")), &literal!("B")
                    )?
                )?,
                ";\n"
                "*index_DresC = ",
                cref_to_index(
                    &CR::createDifferentiatedCrefName(
                        &CR::makeUntypedCrefIdent(ArcStr::from(BackendDAE::optimizationLagrangeTermName)),
                        CR::makeUntypedCrefIdent(literal!("dummyVarC")), &literal!("C")
                    )?
                )?,
                ";\n"
                "return 0;"
            )
        } else {
            W::buffer()
        };
        txt!(
            "*res =  &",
            cref(
                &CR::makeUntypedCrefIdent(ArcStr::from(BackendDAE::optimizationLagrangeTermName)),
                ""
            )?,
            ";\n",
            &set_lagrange_index
        )
    } else {
        W::buffer()
    };
    let set_input = text(|w| {
        w.try_iter_idx(sc.modelInfo.vars.inputVars.iter(), 0, "\n", |w, i0, it| {
            wr!(w; "data->simulationInfo->inputVars[", i0, "] = ", cref(&it.name, "")?, ";");
            Ok(())
        })
    })?;
    let get_tg = text(|w| {
        w.lit("*nsi=(-1 ");
        w.try_iter(sc.modelInfo.vars.paramVars.iter(), " ", |w, it| {
            if let VarKind::OPT_TGRID { .. } = &it.varKind {
                w.lit("+1");
            }
            Ok(())
        })?;
        wr!(w;
            ");\n"
            "*idx = (modelica_integer*) malloc((*nsi+1)*sizeof(modelica_integer));\n"
        );
        w.try_iter_idx(sc.modelInfo.vars.paramVars.iter(), 0, "\n", |w, i0, it| {
            if let VarKind::OPT_TGRID { .. } = &it.varKind {
                wr!(w; "(*idx)[", i0, "] = data->simulationInfo->realParamsIndex[", it.index, "];");
            }
            Ok(())
        })
    })?;
    let input_bounds = text(|w| {
        w.try_iter_idx(sc.modelInfo.vars.inputVars.iter(), 0, "\n", |w, i0, it| {
            if let T::T_REAL { .. } = &*it.type_ {
                let kind = if let VarKind::PARAM { .. } = &it.varKind {
                    "VAR_KIND_PARAMETER"
                } else {
                    "VAR_KIND_VARIABLE"
                };
                wr!(w;
                    "start[", i0,
                    "] = getStartFromScalarIdx(data->simulationInfo, data->modelData, VAR_TYPE_REAL, ", kind, ", ",
                    cref_index_with_comment(&it.name)?, ");\n"
                    "min[", i0, "] = getMinFromScalarIdx(data->simulationInfo, data->modelData, VAR_TYPE_REAL, ",
                    kind, ", ", cref_index_with_comment(&it.name)?, ");\n"
                    "max[", i0, "] = getMaxFromScalarIdx(data->simulationInfo, data->modelData, VAR_TYPE_REAL, ",
                    kind, ", ", cref_index_with_comment(&it.name)?, ");\n"
                    "nominal[", i0, "] = getPositiveNominalFromScalarIdx(data->simulationInfo, data->modelData, ",
                    kind, ", ", cref_index_with_comment(&it.name)?, ");\n"
                    "useNominal[", i0, "] = ", cref_attributes(&it.name)?, ".useNominal;\n"
                    "name[", i0, "] =(char *) ", cref_var_info(&it.name)?, ".name;"
                );
            }
            Ok(())
        })
    })?;
    let input_indices = text(|w| {
        w.try_iter_idx(sc.modelInfo.vars.inputVars.iter(), 0, "\n", |w, i0, it| {
            wr!(w; "input_var_indices[", i0, "] = ", cref_index_with_comment(&it.name)?, ";");
            Ok(())
        })?;
        w.soft_nl();
        w.try_iter_idx(sc.modelInfo.vars.inputVars.iter(), 0, "\n", |w, i0, it| {
            wr!(w; "loop_input_indices[", i0, "] = ");
            if let VarKind::OPT_LOOP_INPUT { replaceExp: cr } = &it.varKind {
                wr!(w; cref_index_with_comment(cr)?);
            } else {
                w.lit("-1");
            }
            w.lit(";");
            Ok(())
        })
    })?;
    wr!(w;
        &l.aux, SNL,
        "/* objectiveFunction */\n"
        "int ", symbol_name(prefix, "mayer"), "(DATA* data, modelica_real** res, short * index_Dres)\n"
        "{\n",
        in 2 {
            &l.vars, SNL,
            &pre, SNL,
            &objective_function, SNL,
            "return  -1;\n"
        },
        "}\n"
        "/* objectiveIntegrand */\n"
        "int ", symbol_name(prefix, "lagrange"),
        "(DATA* data, modelica_real** res, short * index_DresB, short *index_DresC)\n"
        "{\n",
        in 2 {
            "", SNL,
            "", SNL,
            &objective_integrand, SNL,
            "return -1;\n"
        },
        "}\n"
        "\n"
        "/* fill buffer with optimization input indices */\n"
        "int ", symbol_name(prefix, "getInputVarIndicesInOptimization"),
        "(DATA* data, int* input_var_indices, int* loop_input_indices)\n"
        "{\n",
        in 2 {
            &input_indices, SNL,
            "return 0;\n"
        },
        "}\n"
        "\n"
        "/* opt vars  */\n"
        "int ", symbol_name(prefix, "pickUpBoundsForInputsInOptimization"),
        "(DATA* data, modelica_real* min, modelica_real* max, modelica_real*nominal, modelica_boolean *useNominal, "
        "char ** name, modelica_real * start, modelica_real* startTimeOpt)\n"
        "{\n",
        in 2 {
            &input_bounds, SNL,
            "*startTimeOpt = data->simulationInfo->startTime - 1.0;\n",
            &start_time_opt, SNL,
            "return 0;\n"
        },
        "}\n"
        "\n"
        "int ", symbol_name(prefix, "setInputData"), "(DATA *data)\n"
        "{\n",
        in 2 {
            &set_input, SNL,
            "return 0;\n"
        },
        "}\n"
        "int ", symbol_name(prefix, "getTimeGrid"),
        "(DATA *data, modelica_integer * nsi, modelica_integer**idx){\n",
        in 2 {
            &get_tg, SNL,
            "return 0;\n"
        },
        "}"
    );
    Ok(())
}
