//! The residuals of the DAE mode.

use super::prelude::*;

pub(crate) fn define_sim_var_array(w: &mut W, sim_var: &Ref<SimVar>, array_name: &str) -> Result<()> {
    if let Some(c) = &sim_var.arrayCref
        && let AliasVariable::NOALIAS { .. } = &sim_var.aliasvar
    {
        wr!(w;
            "/* ", U::crefStrNoUnderscore(c.clone())?, " */\n"
            "// #define ", cref(c, "")?, " data->simulationInfo->daeModeData->", array_name, "[", sim_var.index,
            "]\n"
            "\n"
            "/* ", U::crefStrNoUnderscore(sim_var.name.clone())?, " */\n"
            "// #define ", cref(&sim_var.name, "")?, " data->simulationInfo->daeModeData->", array_name, "[",
            sim_var.index, "]\n"
            "\n"
        );
    } else if let AliasVariable::NOALIAS { .. } = &sim_var.aliasvar {
        wr!(w;
            "/* ", U::crefStrNoUnderscore(sim_var.name.clone())?, " */\n"
            "// #define ", cref(&sim_var.name, "")?, " data->simulationInfo->daeModeData->", array_name, "[",
            sim_var.index, "]\n"
            "\n"
        );
    }
    Ok(())
}

pub(crate) fn evaluate_dae_residuals(
    w: &mut W,
    res_equations: &List<List<Ref<Eq>>>,
    file_name_prefix_: &str,
    full_path_prefix: &str,
    prefix: &str,
) -> Result<()> {
    System::tmpTickReset(0);
    let mut eq_funcs = W::buffer();
    let mut eq_calls = W::buffer();
    create_equations_and_calls(
        res_equations,
        &SimCodeFunction::contextDAEmode(),
        file_name_prefix_,
        full_path_prefix,
        prefix,
        &mut eq_calls,
        &mut eq_funcs,
    )?;
    wr!(w;
        "/*residual equations*/\n",
        &eq_funcs, SNL,
        "\n"
        "/* for residuals DAE variables */\n"
        "OMC_DISABLE_OPT\n"
        "int ", symbol_name(prefix, "evaluateDAEResiduals"),
        "(DATA *data, threadData_t *threadData, int currentEvalStage)\n"
        "{\n"
        "  int evalStages;\n"
        "  data->simulationInfo->callStatistics.functionEvalDAE++;\n"
        "\n"
        "#if !defined(OMC_MINIMAL_RUNTIME)\n",
        in 2 {
            if Config::profileFunctions()? { "" } else { "if (measure_time_flag) " }, "rt_tick(SIM_TIMER_DAE);\n"
        },
        "#endif\n"
        "\n",
        in 2 {
            &eq_calls, SNL,
            NL
        },
        "#if !defined(OMC_MINIMAL_RUNTIME)\n",
        in 2 {
            if Config::profileFunctions()? { "" } else { "if (measure_time_flag) " },
            "rt_accumulate(SIM_TIMER_DAE);\n"
        },
        "#endif\n"
        "\n"
        "  return 0;\n"
        "}"
    );
    Ok(())
}

pub(crate) fn gen_var_indexes(vars: &List<Ref<SimVar>>, array_name: &str) -> Result<String> {
    let size = vars.len();
    let var_indexes = join(vars.iter(), ",", |var| Ok(istr(cref_to_index(&var.name)?)))?;
    Ok(cat!("const int ", array_name, "[", size, "] = {", &var_indexes, "};"))
}

pub(crate) fn initialize_dae_mode_data(
    w: &mut W,
    n_res_vars: i32,
    alg_vars: &List<Ref<SimVar>>,
    n_aux_vars: i32,
    sparsepattern: &List<(i32, List<i32>)>,
    color_list: &List<List<i32>>,
    max_color: i32,
    prefix: &str,
) -> Result<()> {
    let n_alg_vars = alg_vars.len();
    let size_cols = sparsepattern.len();
    let size_nnz = L::lengthListElements(L::unzipSecond(sparsepattern));
    let col_ptr = gen_spcrs_ptr(sparsepattern.len(), sparsepattern, "colPtrIndex")?;
    let row_index = gen_spcrs_rows(
        L::lengthListElements(L::unzipSecond(sparsepattern)),
        sparsepattern,
        "rowIndex",
    )?;
    let color_string = text(|w| gen_sp_colors(w, color_list, "daeModeData->sparsePattern->colorCols"))?;
    let alg_indexes = gen_var_indexes(alg_vars, "algIndexes")?;
    wr!(w;
        "/* initialize the daeMode variables */\n"
        "OMC_DISABLE_OPT\n"
        "int ", symbol_name(prefix, "initializeDAEmodeData"), "(DATA* data, DAEMODE_DATA* daeModeData)\n"
        "{\n"
        "  /* sparse patterns */\n",
        in 2 {
            &col_ptr, SNL,
            &row_index, SNL,
            &alg_indexes, SNL,
            "int i = 0;\n"
            "\n"
            "daeModeData->nResidualVars = ", n_res_vars, ";\n"
            "daeModeData->nAlgebraicDAEVars = ", n_alg_vars, ";\n"
            "daeModeData->nAuxiliaryVars = ", n_aux_vars, ";\n"
            "\n"
            "daeModeData->residualVars = (double*) malloc(sizeof(double)*", n_res_vars, ");\n"
            "daeModeData->auxiliaryVars = (double*) malloc(sizeof(double)*", n_aux_vars, ");\n"
            "\n"
            "/* set the function pointer */\n"
            "daeModeData->evaluateDAEResiduals = ", symbol_name(prefix, "evaluateDAEResiduals"), ";\n"
            "\n"
            "/* prepare algebraic indexes */\n"
            "daeModeData->algIndexes = (int*) malloc(sizeof(int)*", n_alg_vars, ");\n"
            "memcpy(daeModeData->algIndexes, algIndexes, ", n_alg_vars, "*sizeof(int));\n"
            "/* intialize sparse pattern */\n"
            "daeModeData->sparsePattern = allocSparsePattern(", size_cols, ", ", size_nnz, ", ", max_color, ");\n"
            "\n"
            "/* write lead index of compressed sparse column */\n"
            "memcpy(daeModeData->sparsePattern->leadindex, colPtrIndex, (1+", size_cols, ")*sizeof(int));\n"
            "/* makek CRS compatible */\n"
            "for(i=2;i<", size_cols, "+1;++i)\n"
            "  daeModeData->sparsePattern->leadindex[i] += daeModeData->sparsePattern->leadindex[i-1];\n"
            "/* call sparse index */\n"
            "memcpy(daeModeData->sparsePattern->index, rowIndex, ", size_nnz, "*sizeof(int));\n"
            "\n"
            "/* write color array */\n",
            &color_string, SNL,
            "return 0;\n"
        },
        "}"
    );
    Ok(())
}

/// With the resizable sparsity pattern of NBackEnd.
pub(crate) fn initialize_dae_mode_data_resizable(
    w: &mut W,
    n_res_vars: &str,
    alg_vars: &List<Ref<SimVar>>,
    n_aux_vars: i32,
    sparsity_matrix: &SimCode::Sparsity,
    columns: &List<Ref<SimCode::JacobianColumn>>,
    n_cols: &str,
    ctx: &Context,
    prefix: &str,
) -> Result<()> {
    if let SimCode::Sparsity::SPARSITY { loops, rows, .. } = sparsity_matrix {
        let mut pre_exp_c = W::buffer();
        let mut l = Locals::default();
        let n_alg_vars = if config_bool(&Flags::SIM_CODE_SCALARIZE)? {
            istr(alg_vars.len())
        } else {
            num_scalar_elems_exp(alg_vars)?
        };
        let alg_indexes = if config_bool(&Flags::SIM_CODE_SCALARIZE)? {
            gen_var_indexes(alg_vars, "algIndexes")?
        } else {
            String::new()
        };
        let alg_indexes_fill = if config_bool(&Flags::SIM_CODE_SCALARIZE)? {
            txt!(
                "memcpy(daeModeData->algIndexes, algIndexes, ",
                &n_alg_vars,
                "*sizeof(int));"
            )
        } else {
            let fill = text(|w| {
                w.try_lines(alg_vars.iter(), |w, v| {
                    wr!(w;
                        "for (_i = 0; _i < ", num_scalar_elems_var_exp(v, &mut pre_exp_c, &mut l.d())?,
                        "; _i++) daeModeData->algIndexes[_k++] = ", real_scalar_index(v)?, " + _i;"
                    );
                    Ok(())
                })
            })?;
            txt!(
                "{\n"
                "  size_t _k = 0, _i;\n",
                in 2 { &fill, SNL },
                "}"
            )
        };
        let n_cols_bound = if loops.is_empty() { "_jac_nCols" } else { "_jac_nColsV" };
        let fill_code = text(|w| {
            w.try_lines(rows.iter(), |w, row| {
                resizable_sparsity_row_fill(w, row, n_cols_bound, ctx, &mut pre_exp_c, &mut l.d(), "")
            })
        })?;
        let (loop_decls, loop_fill, loop_resolve) = resizable_loop_code(
            loops,
            n_res_vars,
            jacobian_column_vars_size(columns)?.str(),
            ctx,
            &mut pre_exp_c,
            &mut l,
        )?;
        l.vars.lit("unsigned int local_row_base = 0;\n");
        wr!(w;
            "/* initialize the daeMode variables */\n"
            "OMC_DISABLE_OPT\n"
            "int ", symbol_name(prefix, "initializeDAEmodeData"), "(DATA* data, DAEMODE_DATA* daeModeData)\n"
            "{\n",
            in 2 {
                &alg_indexes, SNL,
                "SPARSE_PAIRS _sp_pairs = {0};\n"
                "const modelica_integer _jac_nCols = ", n_cols, ";\n",
                @jacobian_offset_decls(ctx), SNL,
                &l.vars, SNL,
                NL,
                &pre_exp_c, SNL,
                &l.aux, SNL,
                &loop_decls, SNL,
                "\n"
                "daeModeData->nResidualVars = ", n_res_vars, ";\n"
                "daeModeData->nAlgebraicDAEVars = ", &n_alg_vars, ";\n"
                "daeModeData->nAuxiliaryVars = ", n_aux_vars, ";\n"
                "\n"
                "daeModeData->residualVars = (double*) malloc(sizeof(double)*", n_res_vars, ");\n"
                "daeModeData->auxiliaryVars = (double*) malloc(sizeof(double)*", n_aux_vars, ");\n"
                "\n"
                "/* set the function pointer */\n"
                "daeModeData->evaluateDAEResiduals = ", symbol_name(prefix, "evaluateDAEResiduals"), ";\n"
                "\n"
                "/* prepare algebraic indexes */\n"
                "daeModeData->algIndexes = (int*) malloc(sizeof(int)*", &n_alg_vars, ");\n",
                &alg_indexes_fill, SNL,
                "\n"
                "/* initialize sparse pattern */\n",
                &loop_fill, SNL,
                &fill_code, SNL,
                &loop_resolve, SNL,
                "daeModeData->sparsePattern = sparsePatternFromPairs(&_sp_pairs, ", n_cols, ");\n",
                @jacobian_offset_frees(ctx), SNL,
                "\n"
                "computeColumnColoring(daeModeData->sparsePattern, ", n_res_vars, ", ", n_cols, ");\n"
                "sortSparseColumns(daeModeData->sparsePattern, ", n_cols, ");\n"
                "\n"
                "_return: OMC_LABEL_UNUSED ;\n",
                &l.frees, SNL,
                "return 0;\n"
            },
            "}"
        );
    } else {
        wr!(w;
            "int ", symbol_name(prefix, "initializeDAEmodeData"),
            "(DATA* data, DAEMODE_DATA* daeModeData){ return -1; }"
        );
    }
    Ok(())
}

/// function_equations_multi_files for the DAE mode: the calls are the names of
/// the functions.
#[allow(clippy::too_many_arguments)]
pub(crate) fn function_dae_mode_equations_multi_files(
    w: &mut W,
    in_eqs: &List<Ref<Eq>>,
    num_eqs: i32,
    equations_per_file: i32,
    ctx: &Context,
    file_name_prefix: &str,
    full_path_prefix: &str,
    prefix: &str,
    part_name: &str,
    eq_funcs: &mut W,
    is_static: bool,
    no_opt: bool,
) -> Result<()> {
    let mut file = W::buffer();
    let mut forward_eqs = W::buffer();
    for eqs in L::balancedPartition(in_eqs.clone(), equations_per_file)?.iter() {
        if num_eqs > equations_per_file {
            let mut part = PartFile::new(full_path_prefix, file_name_prefix, part_name)?;
            wr!(part.w;
                @simulation_file_header(file_name_prefix), SNL,
                "#if defined(__cplusplus)\n"
                "extern \"C\" {\n"
                "#endif\n"
            );
            for eq in eqs.iter() {
                equation_impl2(&mut part.w, -1, -1, eq, ctx, prefix, is_static, no_opt)?;
            }
            wr!(part.w; "\n" "#if defined(__cplusplus)\n" "}\n" "#endif");
            part.write()?;
            wr!(forward_eqs; "\n" "/* --- forward equations --- */\n");
            forward_eqs.try_lines(eqs.iter(), |w, eq| {
                wr!(w; equation_forward(eq, prefix)?);
                Ok(())
            })?;
            wr!(forward_eqs; "\n" "\n");
        } else {
            for eq in eqs.iter() {
                equation_impl2(&mut file, -1, -1, eq, ctx, prefix, is_static, no_opt)?;
            }
        }
        w.try_lines(eqs.iter(), |w, eq| equation_names(w, eq, ctx, prefix))?;
    }
    wr!(eq_funcs; &forward_eqs, &file);
    Ok(())
}

pub(crate) fn create_equations_and_calls(
    systems: &List<List<Ref<Eq>>>,
    ctx: &Context,
    file_name_prefix: &str,
    full_path_prefix: &str,
    prefix: &str,
    eq_calls: &mut W,
    eq_funcs: &mut W,
) -> Result<()> {
    let per_file = config_int(&Flags::EQUATIONS_PER_FILE)?;
    for eqs in systems.iter() {
        let calls = text(|w| {
            function_dae_mode_equations_multi_files(
                w,
                eqs,
                eqs.len(),
                per_file,
                ctx,
                file_name_prefix,
                full_path_prefix,
                prefix,
                "16dae",
                eq_funcs,
                false,
                true,
            )
        })?;
        eq_calls.put(&calls);
    }
    Ok(())
}
