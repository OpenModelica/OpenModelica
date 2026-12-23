//! Sparsity patterns of nonlinear systems.

use super::prelude::*;

pub(crate) fn generate_static_empty_sparse_data(w: &mut W, index_name: &str, system_type: &str) -> Result<()> {
    wr!(w;
        "void initializeSparsePattern", index_name, "(", system_type, "* inSysData)\n"
        "{\n"
        "  /* no sparsity pattern available */\n"
        "  inSysData->sparsePattern = NULL;\n"
        "}"
    );
    Ok(())
}

pub(crate) fn generate_resizable_empty_sparse_data(w: &mut W, index_name: &str, system_type: &str) -> Result<()> {
    wr!(w;
        "void initializeResizableSparsityPattern", index_name, "(", system_type,
        "* inSysData, threadData_t *threadData, DATA* data)\n"
        "{\n"
        "  /* no sparsity pattern available */\n"
        "  inSysData->sparsePattern = NULL;\n"
        "}"
    );
    Ok(())
}

pub(crate) fn generate_resizable_sparse_data(
    w: &mut W,
    index_name: &str,
    system_type: &str,
    sparsity: &SimCode::Sparsity,
    n_cols: &str,
    ctx: &Context,
) -> Result<()> {
    match sparsity {
        SimCode::Sparsity::EMPTY { .. } => {
            wr!(w;
                "\n"
                "void initializeResizableSparsityPattern", index_name, "(", system_type,
                "* inSysData, threadData_t *threadData, DATA* data)\n"
                "{\n"
                "  inSysData->sparsePattern = NULL;\n"
                "}"
            );
        }
        SimCode::Sparsity::SPARSITY { rows, .. } => {
            let mut pre = W::buffer();
            let mut l = Locals::default();
            let fill_code = text(|w| {
                w.try_lines(rows.iter(), |w, row| {
                    resizable_sparsity_row_fill(w, row, n_cols, ctx, &mut pre, &mut l.d(), "")
                })
            })?;
            l.vars.lit("unsigned int local_row_base = 0;\n");
            wr!(w;
                "\n"
                "OMC_DISABLE_OPT\n"
                "void initializeResizableSparsityPattern", index_name, "(", system_type,
                "* inSysData, threadData_t *threadData, DATA* data)\n"
                "{\n"
                "  SPARSE_PAIRS _sp_pairs = {0};\n",
                in 2 {
                    @jacobian_offset_decls(ctx), SNL,
                    &l.vars, SNL,
                    NL,
                    &pre, SNL,
                    &l.aux, SNL,
                    NL,
                    &fill_code, SNL,
                    "inSysData->sparsePattern = sparsePatternFromPairs(&_sp_pairs, ", n_cols, ");\n",
                    @jacobian_offset_frees(ctx), SNL,
                    "_return: OMC_LABEL_UNUSED ;\n",
                    &l.frees, SNL,
                    "if (OMC_ERROR_RAISED()) return;\n"
                    "\n"
                    "/* Compute coloring at runtime from the actual pattern (see "
                    "initialResizableAnalyticJacobians).\n"
                    " * nRows = inSysData->size (NLS equation count); nCols = number of seed directions. */\n"
                    "computeColumnColoring(inSysData->sparsePattern, inSysData->size, ", n_cols, ");\n"
                },
                "}\n"
                "\n"
                "void freeResizableSparsityPattern", index_name, "(", system_type, "* inSysData)\n"
                "{\n"
                "  if (inSysData->sparsePattern) {\n"
                "    freeSparsePattern(inSysData->sparsePattern);\n"
                "    inSysData->sparsePattern = NULL;\n"
                "  }\n"
                "}"
            );
        }
    }
    Ok(())
}

pub(crate) fn generate_static_sparse_data(
    w: &mut W,
    index_name: &str,
    system_type: &str,
    sparsepattern: &List<(i32, List<i32>)>,
    color_list: &List<List<i32>>,
    max_color: i32,
) -> Result<()> {
    if sparsepattern.is_empty() {
        generate_static_empty_sparse_data(w, index_name, system_type)?;
    } else {
        let sp_size_index = L::lengthListElements(L::unzipSecond(sparsepattern));
        let sizeleadindex = sparsepattern.len();
        let col_ptr = gen_spcrs_ptr(sparsepattern.len(), sparsepattern, "colPtrIndex")?;
        let row_index = gen_spcrs_rows(
            L::lengthListElements(L::unzipSecond(sparsepattern)),
            sparsepattern,
            "rowIndex",
        )?;
        let color_string = text(|w| gen_sp_colors(w, color_list, "inSysData->sparsePattern->colorCols"))?;
        wr!(w;
            "\n"
            "OMC_DISABLE_OPT\n"
            "void initializeSparsePattern", index_name, "(", system_type, "* inSysData)\n"
            "{\n"
            "  int i=0;\n",
            in 2 {
                &col_ptr, SNL,
                &row_index, SNL,
                "inSysData->sparsePattern = allocSparsePattern(", sizeleadindex, ", ", sp_size_index, ", ",
                max_color, ");\n"
                "\n"
                "/* write lead index of compressed sparse column */\n"
                "memcpy(inSysData->sparsePattern->leadindex, colPtrIndex, (", sizeleadindex,
                "+1)*sizeof(unsigned int));\n"
                "\n"
                "for(i=2;i<", sizeleadindex, "+1;++i)\n"
                "  inSysData->sparsePattern->leadindex[i] += inSysData->sparsePattern->leadindex[i-1];\n"
                "\n"
                "/* call sparse index */\n"
                "memcpy(inSysData->sparsePattern->index, rowIndex, ", sp_size_index, "*sizeof(unsigned int));\n"
                "\n"
                "/* write color array */\n",
                &color_string, SNL
            },
            "}"
        );
    }
    Ok(())
}

pub(crate) fn generate_static_empty_nonlinear_data(w: &mut W, index_name: &str, system_type: &str) -> Result<()> {
    wr!(w;
        "void initializeNonlinearPattern", index_name, "(", system_type, "* inSysData)\n"
        "{\n"
        "  /* no nonlinear pattern available */\n"
        "}"
    );
    Ok(())
}

pub(crate) fn generate_static_nonlinear_data(
    w: &mut W,
    index_name: &str,
    system_type: &str,
    nonlinearpattern: &List<(i32, List<i32>)>,
    nonlinearpattern_t: &List<(i32, List<i32>)>,
) -> Result<()> {
    if nonlinearpattern.is_empty() {
        generate_static_empty_nonlinear_data(w, index_name, system_type)?;
    } else {
        let number_vars = nonlinearpattern.len();
        let number_eqns = nonlinearpattern_t.len();
        let number_nonlinear = L::lengthListElements(L::unzipSecond(nonlinearpattern));
        let index_var = gen_spcrs_ptr(nonlinearpattern.len(), nonlinearpattern, "index_var")?;
        let index_eqn = gen_spcrs_ptr(nonlinearpattern_t.len(), nonlinearpattern_t, "index_eqn")?;
        let columns = gen_spcrs_rows(
            L::lengthListElements(L::unzipSecond(nonlinearpattern)),
            nonlinearpattern,
            "columns",
        )?;
        let rows = gen_spcrs_rows(
            L::lengthListElements(L::unzipSecond(nonlinearpattern_t)),
            nonlinearpattern_t,
            "rows",
        )?;
        wr!(w;
            "OMC_DISABLE_OPT\n"
            "void initializeNonlinearPattern", index_name, "(", system_type, "* inSysData)\n"
            "{\n"
            "  int i=0;\n"
            "  inSysData->nonlinearPattern = (NONLINEAR_PATTERN*) malloc(sizeof(NONLINEAR_PATTERN));\n",
            in 2 {
                "inSysData->nonlinearPattern->numberOfVars = ", number_vars, ";\n"
                "inSysData->nonlinearPattern->numberOfEqns = ", number_eqns, ";\n"
                "inSysData->nonlinearPattern->numberOfNonlinear = ", number_nonlinear, ";\n"
                "inSysData->nonlinearPattern->indexVar = (unsigned int*) malloc((", number_vars,
                "+1)*sizeof(unsigned int));\n"
                "inSysData->nonlinearPattern->indexEqn = (unsigned int*) malloc((", number_eqns,
                "+1)*sizeof(unsigned int));\n"
                "inSysData->nonlinearPattern->columns = (unsigned int*) malloc(", number_nonlinear,
                "*sizeof(unsigned int));\n"
                "inSysData->nonlinearPattern->rows = (unsigned int*) malloc(", number_nonlinear,
                "*sizeof(unsigned int));\n"
                "/* initialize and accumulate index vectors */\n",
                &index_var, SNL,
                &index_eqn, SNL,
                "memcpy(inSysData->nonlinearPattern->indexVar, index_var, (", number_vars,
                "+1)*sizeof(unsigned int));\n"
                "memcpy(inSysData->nonlinearPattern->indexEqn, index_eqn, (", number_eqns,
                "+1)*sizeof(unsigned int));\n"
                "for(i=2;i<", number_vars, "+1;++i)\n"
                "  inSysData->nonlinearPattern->indexVar[i] += inSysData->nonlinearPattern->indexVar[i-1];\n"
                "for(i=2;i<", number_eqns, "+1;++i)\n"
                "  inSysData->nonlinearPattern->indexEqn[i] += inSysData->nonlinearPattern->indexEqn[i-1];\n"
                "/* initialize columns and rows */\n",
                &columns, SNL,
                &rows, SNL,
                "memcpy(inSysData->nonlinearPattern->columns, columns, ", number_nonlinear,
                "*sizeof(unsigned int));\n"
                "memcpy(inSysData->nonlinearPattern->rows, rows, ", number_nonlinear, "*sizeof(unsigned int));\n"
            },
            "}"
        );
    }
    Ok(())
}
