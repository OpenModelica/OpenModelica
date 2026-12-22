//! Symbolic Jacobians.

use super::prelude::*;

pub(crate) fn function_analytic_jacobians(
    w: &mut W,
    jacobian_matrices: &List<Ref<SimCode::JacobianMatrix>>,
    prefix: &str,
) -> Result<()> {
    let initialjac_mats = text(|w| {
        w.try_lines(jacobian_matrices.iter(), |w, it| {
            let is_resizable = matches!(&it.sparsityMatrix, SimCode::Sparsity::SPARSITY { .. });
            // The Jacobians of the new backend have a sparsityMatrix. The callback of the runtime
            // is initialAnalyticJacobian, so it needs a wrapper.
            if is_resizable {
                wr!(w;
                    "int ", symbol_name(prefix, "initialAnalyticJacobian"), &it.matrixName,
                    "(DATA* data, threadData_t *threadData, JACOBIAN *jacobian)\n"
                    "{\n",
                    in 2 {
                        "return ", symbol_name(prefix, "initialResizableAnalyticJacobian"), &it.matrixName,
                        "(data, threadData, jacobian);\n"
                    },
                    "}"
                );
                Ok(())
            } else {
                if it.isAdjoint {
                    initial_analytic_jacobians(
                        w,
                        &it.columns,
                        &it.seedVars,
                        &it.matrixName,
                        &it.sparsityT,
                        prefix,
                        it.isAdjoint,
                    )
                } else {
                    initial_analytic_jacobians(
                        w,
                        &it.columns,
                        &it.seedVars,
                        &it.matrixName,
                        &it.sparsity,
                        prefix,
                        it.isAdjoint,
                    )
                }
            }
        })
    })?;
    let resizable_sparsity = text(|w| {
        w.try_lines(jacobian_matrices.iter(), |w, it| {
            initial_resizable_analytic_jacobians(
                w,
                &it.matrixName,
                &it.columns,
                &it.sparsityMatrix,
                &num_scalar_elems_exp(&it.seedVars)?,
                &U::createJacContext(it.matrixName.clone(), it.crefsHT.clone()),
                it.isAdjoint,
                prefix,
            )
        })
    })?;
    let jac_mats = text(|w| {
        w.try_iter(jacobian_matrices.iter(), "\n\n", |w, it| {
            generate_matrix(
                w,
                &it.columns,
                &it.seedVars,
                &it.matrixName,
                it.partitionIndex,
                &it.crefsHT,
                prefix,
            )
        })
    })?;
    let jac_generic_calls = text(|w| {
        w.try_lines(jacobian_matrices.iter(), |w, it| {
            generic_call_bodies(
                w,
                &it.generic_loop_calls,
                &U::createJacContext(it.matrixName.clone(), it.crefsHT.clone()),
            )
        })
    })?;
    wr!(w;
        &jac_mats, SNL,
        NL,
        &resizable_sparsity, SNL,
        NL,
        &initialjac_mats, SNL,
        NL,
        &jac_generic_calls
    );
    Ok(())
}

pub(crate) fn initial_analytic_jacobians(
    w: &mut W,
    jacobian_column: &List<Ref<SimCode::JacobianColumn>>,
    seed_vars: &List<Ref<SimVar>>,
    matrixname: &str,
    sparsepattern: &List<(i32, List<i32>)>,
    prefix: &str,
    is_adjoint: bool,
) -> Result<()> {
    if sparsepattern.is_empty() {
        wr!(w;
            "int ", symbol_name(prefix, "initialAnalyticJacobian"), matrixname,
            "(DATA* data, threadData_t *threadData, JACOBIAN *jacobian)\n"
            "{\n"
            "  jacobian->sparsePattern = NULL;\n"
            "  jacobian->sparsePatternT = NULL;\n"
            "\n"
            "  jacobian->dag = NULL;\n"
            "  jacobian->evalSelectionCol = NULL;\n"
            "  jacobian->evalColumn = NULL;\n"
            "  jacobian->constColEqns = NULL;\n"
            "\n"
            "  jacobian->dagT = NULL;\n"
            "  jacobian->evalSelectionRow = NULL;\n"
            "  jacobian->evalRow = NULL;\n"
            "  jacobian->constRowEqns = NULL;\n"
            "\n"
            "  jacobian->recoverMask = NULL;\n"
            "  jacobian->csrToCscMap = NULL;\n"
            "\n"
            "  return 1;\n"
            "}"
        );
    } else {
        let size_rows = text(|w| {
            w.try_lines(jacobian_column.iter(), |w, it| {
                wr!(w; it.numberOfResultVars);
                Ok(())
            })
        })?;
        let tmpvars_size = text(|w| {
            w.try_lines(jacobian_column.iter(), |w, it| {
                wr!(w; num_scalar_elems_exp(&it.columnVars)?);
                Ok(())
            })
        })?;
        let constant_eqns = join(jacobian_column.iter(), "", |it| {
            if it.constantEqns.is_empty() {
                Ok("NULL".to_string())
            } else {
                Ok(cat!(symbol_name(prefix, "functionJac"), matrixname, "_constantEqns"))
            }
        })?;
        let eval_column: Str = if U::jacobianColumnsAreEmpty(jacobian_column) {
            "NULL".into()
        } else {
            cat!(symbol_name(prefix, "functionJac"), matrixname, "_column").into()
        };
        let size_cols = seed_vars.len();
        wr!(w;
            "int ", symbol_name(prefix, "initialAnalyticJacobian"), matrixname,
            "(DATA* data, threadData_t *threadData, JACOBIAN *jacobian)\n"
            "{\n",
            in 2 {
                "initJacobian(jacobian, ", size_cols, ", ", &size_rows, ", ", &tmpvars_size, ", NULL, ",
                &eval_column, ", ", &constant_eqns, ", NULL, ", if is_adjoint { "TRUE" } else { "FALSE" }, ");\n"
                "jacobian->sparsePattern = omc_jacobian_sparsity(data, threadData, \"", matrixname, "\");\n"
                "return 0;\n"
            },
            "}"
        );
    }
    Ok(())
}

pub(crate) fn generate_matrix(
    w: &mut W,
    jacobian_column: &List<Ref<SimCode::JacobianColumn>>,
    seed_vars: &List<Ref<SimVar>>,
    matrixname: &ArcStr,
    part_idx: i32,
    jac_ht: &Option<(
        Array<List<(Ref<Cr>, i32)>>,
        (i32, i32, Array<Option<(Ref<Cr>, Ref<SimVar>)>>),
        i32,
        (
            HashTableCrefSimVar::FuncHashCref,
            HashTableCrefSimVar::FuncCrefEqual,
            HashTableCrefSimVar::FuncCrefStr,
            HashTableCrefSimVar::FuncExpStr,
        ),
    )>,
    prefix: &str,
) -> Result<()> {
    let n_rows = join(jacobian_column.iter(), "", |it| Ok(istr(it.numberOfResultVars)))?;
    if n_rows == "0" {
        wr!(w;
            "int ", symbol_name(prefix, "functionJac"), matrixname,
            "_column(DATA* data, threadData_t *threadData, JACOBIAN *jacobian, JACOBIAN *parentJacobian)\n"
            "{\n"
            "  return 0;\n"
            "}\n"
            "\n"
            "void ", symbol_name(prefix, "Jac"), matrixname,
            "_DAG(DATA* data, threadData_t* threadData, JACOBIAN* jacobian) { /* empty */ }"
        );
    } else {
        if seed_vars.is_empty() {
            wr!(w;
                "int ", symbol_name(prefix, "functionJac"), matrixname,
                "_column(DATA* data, threadData_t *threadData, JACOBIAN *jacobian, JACOBIAN *parentJacobian)\n"
                "{\n"
                "  return 0;\n"
                "}\n"
                "\n"
                "void ", symbol_name(prefix, "Jac"), matrixname,
                "_DAG(DATA* data, threadData_t* threadData, JACOBIAN* jacobian) { /* empty */ }"
            );
        } else {
            let jac_mats = text(|w| {
                w.try_lines(jacobian_column.iter(), |w, it| {
                    function_jac(
                        w,
                        &it.columnEqns,
                        &it.constantEqns,
                        part_idx,
                        &U::createJacContext(matrixname.clone(), jac_ht.clone()),
                        prefix,
                    )
                })
            })?;
            let jac_dag = text(|w| {
                w.try_lines(jacobian_column.iter(), |w, it| {
                    function_jac_dag(w, &it.columnEqns, matrixname, prefix)
                })
            })?;
            wr!(w; &jac_mats, SNL, NL, &jac_dag);
        }
    }
    Ok(())
}

pub(crate) fn generate_constant_eqns(
    w: &mut W,
    constant_eqns: &List<Ref<Eq>>,
    prefix: &str,
    ctx: &Context,
) -> Result<()> {
    if let Context::JACOBIAN_CONTEXT { name, .. } = ctx {
        let mut chunks = W::buffer();
        let calls = text(|w| equations_call(w, constant_eqns, prefix, ctx, "", false, &mut chunks))?;
        wr!(w;
            &chunks, SNL,
            "OMC_DISABLE_OPT\n"
            "int ", symbol_name(prefix, "functionJac"), name,
            "_constantEqns(DATA* data, threadData_t *threadData, JACOBIAN *jacobian, JACOBIAN *parentJacobian)\n"
            "{\n",
            in 2 {
                "int index = ", symbol_name(prefix, "INDEX_JAC_"), name, ";\n"
                "\n",
                &calls, SNL,
                "\n"
                "return 0;\n"
            },
            "}"
        );
    }
    Ok(())
}

pub(crate) fn function_jac(
    w: &mut W,
    jac_equations: &List<Ref<Eq>>,
    constant_eqns: &List<Ref<Eq>>,
    base_idx: i32,
    ctx: &Context,
    prefix: &str,
) -> Result<()> {
    if let Context::JACOBIAN_CONTEXT { name, .. } = ctx {
        let mut chunks = W::buffer();
        let calls = text(|w| {
            equations_call(
                w,
                jac_equations,
                prefix,
                ctx,
                "jacobian->evalSelectionCol",
                true,
                &mut chunks,
            )
        })?;
        w.lit("/* constant equations */\n");
        w.try_iter_idx(constant_eqns.iter(), 0, "\n", |w, sub_idx, eq| {
            equation_impl(w, base_idx, sub_idx, eq, ctx, prefix)
        })?;
        wr!(w; SNL, "/* dynamic equations */\n");
        w.try_iter_idx(jac_equations.iter(), 0, "\n", |w, sub_idx, eq| {
            equation_impl(w, base_idx, sub_idx, eq, ctx, prefix)
        })?;
        wr!(w;
            SNL,
            NL,
            @generate_constant_eqns(constant_eqns, prefix, ctx), SNL,
            NL,
            &chunks, SNL,
            "int ", symbol_name(prefix, "functionJac"), name,
            "_column(DATA* data, threadData_t *threadData, JACOBIAN *jacobian, JACOBIAN *parentJacobian)\n"
            "{\n",
            in 2 {
                "int index = ", symbol_name(prefix, "INDEX_JAC_"), name, ";\n"
                "\n",
                &calls, SNL,
                "\n"
                "return 0;\n"
            },
            "}"
        );
    }
    Ok(())
}

pub(crate) fn function_jac_dag(w: &mut W, eqs: &List<Ref<Eq>>, name: &str, prefix: &str) -> Result<()> {
    let ixs = join(eqs.iter(), ", ", |eq| equation_index_general(eq))?;
    wr!(w;
        "void ", symbol_name(prefix, "Jac"), name,
        "_DAG(DATA* data, threadData_t* threadData, JACOBIAN* jacobian)\n"
        "{\n"
    );
    w.try_indent(2, |w| {
        w.lit("const size_t eqMap[] = {");
        if !ixs.is_empty() {
            wr!(w; &ixs);
        } else {
            w.lit("0");
        }
        wr!(w;
            "};\n"
            "buildEvalDAG_Jac(jacobian, data->modelData, ", eqs.len(), ", eqMap);\n"
        );
        Ok(())
    })?;
    w.lit("}");
    Ok(())
}

pub(crate) fn gen_spcrs_ptr(
    size_col_ptr: i32,
    sparsepattern: &List<(i32, List<i32>)>,
    const_array_name: &str,
) -> Result<String> {
    let col_ptrindex = join(sparsepattern.iter(), ",", |(_, indexes)| Ok(istr(indexes.len())))?;
    Ok(cat!(
        "const int ",
        const_array_name,
        "[1+",
        size_col_ptr,
        "] = {0,",
        &col_ptrindex,
        "};"
    ))
}

pub(crate) fn gen_spcrs_rows(
    non_zero_elems: i32,
    sparsepattern: &List<(i32, List<i32>)>,
    const_array_name: &str,
) -> Result<String> {
    let rows_index = join(sparsepattern.iter(), ",", |(_, indexes)| {
        join(indexes.iter(), ",", |indexrow| Ok(istr(*indexrow)))
    })?;
    Ok(cat!(
        "const int ",
        const_array_name,
        "[",
        non_zero_elems,
        "] = {",
        &rows_index,
        "};"
    ))
}

pub(crate) fn gen_sp_colors(w: &mut W, color_list: &List<List<i32>>, array_name: &str) -> Result<()> {
    let color_array = text(|w| {
        w.try_iter_idx(color_list.iter(), 0, "\n\n", |w, index0, indices| {
            let length = indices.len();
            let index = index0 + 1;
            let ind_name = cat!("indices_", index);
            wr!(w;
                "/* color ", index, " with ", length, " columns */\n"
                "const int ", &ind_name, "[", length, "] = {",
                join(indices.iter(), ", ", |i_index| Ok(istr(*i_index)))?, "};\n"
                "for(i=0; i<", length, "; i++)\n",
                in 2 { array_name, "[", &ind_name, "[i]] = ", index, ";" }
            );
            Ok(())
        })
    })?;
    wr!(w; &color_array);
    Ok(())
}
