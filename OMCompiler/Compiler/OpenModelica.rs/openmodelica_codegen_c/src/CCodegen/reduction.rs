//! Reductions.

use super::prelude::*;

pub(crate) fn dae_exp_reduction(exp: &Ref<E>, ctx: &Context, pre: &mut W, d: &mut Decls) -> Result<String> {
    match &**exp {
        E::REDUCTION {
            reductionInfo: ri,
            iterators,
            expr,
        } if let Absyn::ReductionIterType::THREAD { .. } = &ri.iterType => {
            let mut tmp_var_decls = W::buffer();
            let mut tmp_var_frees = W::buffer();
            let mut body_exp_pre = W::buffer();
            let mut range_exp_pre = W::buffer();
            let array_type_result = exp_type_from_exp_array(exp)?;
            let arr_index = if let Path::IDENT { name } = &*ri.path
                && name == "array"
            {
                temp_decl(
                    "modelica_integer",
                    &mut Decls::new(&mut tmp_var_decls, &mut tmp_var_frees, d.aux),
                )?
            } else {
                String::new()
            };
            let found_first = if let Path::IDENT { name } = &*ri.path
                && name == "array"
            {
                String::new()
            } else if ri.defaultValue.is_none() {
                temp_decl(
                    "modelica_integer",
                    &mut Decls::new(&mut tmp_var_decls, &mut tmp_var_frees, d.aux),
                )?
            } else {
                String::new()
            };
            let res_type = exp_type_array_if(&Expression::r#typeof(exp.clone())?)?;
            let res = context_cref(&CR::makeUntypedCrefIdent(ri.resultName.clone()), ctx, pre, d, "")?;
            wr!(tmp_var_decls; &res_type, " ", &res, ";\n");
            let res_tmp = temp_decl(&res_type, d)?;
            let mut pre_default = W::buffer();
            let default_value = if let Path::IDENT { name } = &*ri.path
                && name == "array"
            {
                String::new()
            } else if let Some(v) = &ri.defaultValue {
                dae_exp(
                    &ValuesUtil::valueExp(v.clone(), None)?,
                    ctx,
                    &mut pre_default,
                    &mut Decls::new(&mut tmp_var_decls, &mut tmp_var_frees, d.aux),
                )?
            } else {
                String::new()
            };
            let reduction_body_expr = context_cref(&CR::makeUntypedCrefIdent(ri.foldName.clone()), ctx, pre, d, "")?;
            let body_expr_type = exp_type_array_if(&Expression::r#typeof(expr.clone())?)?;
            let reduction_body_expr_work = dae_exp(
                expr,
                ctx,
                &mut body_exp_pre,
                &mut Decls::new(&mut tmp_var_decls, &mut tmp_var_frees, d.aux),
            )?;
            wr!(tmp_var_decls; &body_expr_type, " ", &reduction_body_expr, ";\n");
            wr!(body_exp_pre; &reduction_body_expr, " = ", &reduction_body_expr_work, ";\n");
            let fold_exp = if let Path::IDENT { name } = &*ri.path
                && name == "array"
            {
                match &*Expression::r#typeof(expr.clone())? {
                    T::T_COMPLEX {
                        complexClassType: record_state,
                        ..
                    } => {
                        let rec_name = underscore_path(&ClassInfUtil::getStateName(record_state));
                        let elem = cat!(&rec_name, "_array_get(", &res, ", 1, ", &arr_index, ")");
                        txt!(
                            &elem, " = ", &reduction_body_expr, ";\n",
                            @rc_retain(&body_expr_type, &elem), &arr_index, "++;"
                        )
                    }
                    T::T_ARRAY { dims, ty } => {
                        let tmp = temp_decl("index_spec_t", d)?;
                        let nridx_str = 1 + dims.len();
                        let idx_str = join(dims.iter(), "", |_| Ok(", (modelica_integer)(1), (int*)0, 'W'"))?;
                        txt!(
                            @rc_release_before("index_spec_t", &tmp), "create_index_spec(&", &tmp, ", ", nridx_str,
                            ", (modelica_integer)(0), make_index_array(1, (modelica_integer) ", &arr_index,
                            "++), 'S'", &idx_str, ");\n"
                            "indexed_assign_", exp_type_array(ty)?, "(", &reduction_body_expr, ", &", &res, ", &",
                            &tmp, ");"
                        )
                    }
                    _ => {
                        txt!(
                            &array_type_result, "_get1(", &res, ", 1, ", &arr_index, ") = ", &reduction_body_expr,
                            ";\n",
                            @rc_retain(
                                &body_expr_type,
                                &cat!(&array_type_result, "_get1(", &res, ", 1, ", &arr_index, ")")
                            ),
                            &arr_index, "++;"
                        )
                    }
                }
            } else if let Some(f_exp) = &ri.foldExp {
                // The fold reads the accumulator, which owns its value.
                let mut fold_exp_pre = W::buffer();
                let f_exp_str = dae_exp(
                    f_exp,
                    ctx,
                    &mut fold_exp_pre,
                    &mut Decls::new(&mut tmp_var_decls, &mut tmp_var_frees, d.aux),
                )?;
                if !found_first.is_empty() {
                    txt!(
                        "if (", &found_first, ")\n"
                        "{\n",
                        in 2 {
                            &fold_exp_pre, SNL,
                            @rc_assign_retain(&res_type, &res, &f_exp_str), SNL
                        },
                        "}\n"
                        "else\n"
                        "{\n",
                        in 2 {
                            &res, " = ", &reduction_body_expr, ";\n",
                            @rc_retain(&res_type, &res), &found_first, " = 1;\n"
                        },
                        "}"
                    )
                } else {
                    txt!(&fold_exp_pre, SNL, @rc_assign_retain(&res_type, &res, &f_exp_str))
                }
            } else {
                W::buffer()
            };
            let end_loop = temp_decl(
                "modelica_integer",
                &mut Decls::new(&mut tmp_var_decls, &mut tmp_var_frees, d.aux),
            )?;
            let mut loop_head_iter = W::buffer();
            for it in iterators.iter() {
                let ident_type = exp_type_from_exp_modelica(&it.exp)?;
                let array_type = exp_type_from_exp_array(&it.exp)?;
                let iterator_name = context_iterator_name(&it.id, ctx)?;
                let loop_var = if let E::RANGE { .. } = &*it.exp {
                    iterator_name.clone()
                } else {
                    cat!(&iterator_name, "_loopVar")
                };
                let step_var = if let E::RANGE { .. } = &*it.exp {
                    temp_decl(
                        &ident_type,
                        &mut Decls::new(&mut tmp_var_decls, &mut tmp_var_frees, d.aux),
                    )?
                } else {
                    String::new()
                };
                let stop_var = if let E::RANGE { .. } = &*it.exp {
                    temp_decl(
                        &ident_type,
                        &mut Decls::new(&mut tmp_var_decls, &mut tmp_var_frees, d.aux),
                    )?
                } else {
                    String::new()
                };
                let mut guard_exp_pre = W::buffer();
                if !matches!(&*it.exp, E::RANGE { .. }) {
                    wr!(tmp_var_decls; &array_type, " ", &loop_var, ";\n");
                }
                let first_index = if let E::RANGE { .. } = &*it.exp {
                    String::new()
                } else {
                    temp_decl(
                        "modelica_integer",
                        &mut Decls::new(&mut tmp_var_decls, &mut tmp_var_frees, d.aux),
                    )?
                };
                let range_exp_step: Str = match &*it.exp {
                    E::RANGE { step: None, .. } => "1 /* Range step-value */".into(),
                    E::RANGE { step: Some(step), .. } => cat!(
                        dae_exp(
                            step,
                            ctx,
                            &mut range_exp_pre,
                            &mut Decls::new(&mut tmp_var_decls, &mut tmp_var_frees, d.aux)
                        )?,
                        " /* Range step-value */"
                    )
                    .into(),
                    _ => "".into(),
                };
                let range_exp_stop = if let E::RANGE { stop, .. } = &*it.exp {
                    cat!(
                        dae_exp(
                            stop,
                            ctx,
                            &mut range_exp_pre,
                            &mut Decls::new(&mut tmp_var_decls, &mut tmp_var_frees, d.aux)
                        )?,
                        " /* Range stop-value */"
                    )
                } else {
                    String::new()
                };
                let range_exp = if let E::RANGE { start, .. } = &*it.exp {
                    cat!(
                        dae_exp(
                            start,
                            ctx,
                            &mut range_exp_pre,
                            &mut Decls::new(&mut tmp_var_decls, &mut tmp_var_frees, d.aux)
                        )?,
                        " /* Range start-value */"
                    )
                } else {
                    dae_exp(
                        &it.exp,
                        ctx,
                        &mut range_exp_pre,
                        &mut Decls::new(&mut tmp_var_decls, &mut tmp_var_frees, d.aux),
                    )?
                };
                wr!(range_exp_pre;
                    when (!range_exp_step.is_empty()) { &step_var, " = ", &range_exp_step, ";\n" },
                    when (!range_exp_stop.is_empty()) { &stop_var, " = ", &range_exp_stop, ";\n" },
                    &loop_var, " = ", &range_exp, ";\n"
                );
                if !range_exp_stop.is_empty() {
                    let check = txt!(
                        "if (", &step_var, " == 0) {\n"
                        "  omc_assert(threadData, omc_dummyFileInfo, \"Range with a step of zero.\");\n",
                        @error_check(ctx), SNL,
                        "}\n"
                    );
                    match &*it.exp {
                        E::RANGE { step: Some(x), .. } if let E::ICONST { integer: 0 } = &**x => {
                            wr!(range_exp_pre; &check);
                        }
                        E::RANGE { step: None, .. } => {}
                        E::RANGE { step: Some(x), .. } if let E::ICONST { .. } = &**x => {}
                        _ => {
                            wr!(range_exp_pre; &check);
                        }
                    }
                }
                let is_array_with_length =
                    !range_exp_stop.is_empty() && matches!(&*ri.path, Path::IDENT { name } if name == "array");
                if is_array_with_length {
                    wr!(tmp_var_decls; "modelica_integer ", &iterator_name, "_length;\n");
                }
                if !matches!(&*it.exp, E::RANGE { .. }) {
                    if !first_index.is_empty() {
                        wr!(range_exp_pre; &first_index, " = 1;\n");
                    }
                }
                let guard_cond = if let Some(grd) = &it.guardExp {
                    dae_exp(
                        grd,
                        ctx,
                        &mut guard_exp_pre,
                        &mut Decls::new(&mut tmp_var_decls, &mut tmp_var_frees, d.aux),
                    )?
                } else {
                    String::new()
                };
                wr!(tmp_var_decls; &ident_type, " ", &iterator_name, ";\n");
                if is_array_with_length {
                    wr!(range_exp_pre; &iterator_name, "_length = ((", &stop_var, "-");
                    if !first_index.is_empty() {
                        wr!(range_exp_pre; &first_index);
                    } else {
                        wr!(range_exp_pre; &iterator_name);
                    }
                    wr!(range_exp_pre; ")/", &step_var, ")+1;\n");
                }
                if let E::RANGE { .. } = &*it.exp {
                    wr!(range_exp_pre; &iterator_name, " = (", &range_exp, ")-", &step_var, ";\n");
                }
                let guard_exp = txt!(
                    &guard_exp_pre, SNL,
                    "if (", &guard_cond, ") {\n",
                    in 2 {
                        &end_loop, "--;\n"
                        "break;\n"
                    },
                    "}"
                );
                if let E::RANGE { .. } = &*it.exp {
                    wr!(loop_head_iter;
                        if guard_cond.is_empty() { "if" } else { "while" }, " (", &step_var, " > 0 ? ",
                        &iterator_name, "+", &step_var, " <= ", &stop_var, " : ", &iterator_name, "+", &step_var,
                        " >= ", &stop_var, ") {\n"
                    );
                    loop_head_iter.try_indent(2, |w| {
                        wr!(w; &iterator_name, " += ", &step_var, ";\n");
                        if guard_cond.is_empty() {
                            wr!(w; &end_loop, "--;");
                        } else {
                            wr!(w; &guard_exp);
                        }
                        w.soft_nl();
                        Ok(())
                    })?;
                    loop_head_iter.lit("}");
                } else {
                    let addr = if let T::T_ARRAY { ty, .. } = &*it.ty
                        && let T::T_COMPLEX {
                            complexClassType: record_state,
                            ..
                        } = &**ty
                    {
                        cat!(
                            underscore_path(&ClassInfUtil::getStateName(record_state)),
                            "_array_get(",
                            &loop_var,
                            ", 1, ",
                            &first_index,
                            ")"
                        )
                    } else {
                        cat!(&array_type, "_get1(", &loop_var, ", 1, ", &first_index, ")")
                    };
                    if guard_cond.is_empty() {
                        wr!(loop_head_iter;
                            "if(", &first_index, " <= size_of_dimension_base_array(", &loop_var, ", 1)) {\n",
                            in 2 {
                                &iterator_name, " = ", &addr, ";\n",
                                &first_index, "++;\n",
                                &end_loop, "--;\n"
                            },
                            "}"
                        );
                    } else {
                        wr!(loop_head_iter;
                            "while(", &first_index, " <= size_of_dimension_base_array(", &loop_var, ", 1)) {\n",
                            in 2 {
                                &iterator_name, " = ", &addr, ";\n",
                                &first_index, "++;\n",
                                &guard_exp, SNL
                            },
                            "}"
                        );
                    }
                }
            }
            let mut first_value = W::buffer();
            if let Path::IDENT { name } = &*ri.path
                && name == "array"
            {
                let length = temp_decl(
                    "modelica_integer",
                    &mut Decls::new(&mut tmp_var_decls, &mut tmp_var_frees, d.aux),
                )?;
                wr!(range_exp_pre; &length, " = 0;\n");
                for it in iterators.iter() {
                    let iterator_name = context_iterator_name(&it.id, ctx)?;
                    let loop_var = cat!(&iterator_name, "_loopVar");
                    wr!(range_exp_pre; &length, " = modelica_integer_max(", &length, ",");
                    if let E::RANGE { .. } = &*it.exp {
                        wr!(range_exp_pre; &iterator_name, "_length");
                    } else {
                        wr!(range_exp_pre; "size_of_dimension_base_array(", &loop_var, ", 1)");
                    }
                    range_exp_pre.lit(");\n");
                }
                wr!(first_value; &arr_index, " = 1;\n");
                match &*Expression::r#typeof(expr.clone())? {
                    T::T_COMPLEX {
                        complexClassType: record_state,
                        ..
                    } => {
                        let rec_name = underscore_path(&ClassInfUtil::getStateName(record_state));
                        wr!(first_value;
                            "alloc_", &rec_name, "_array(&", &res, ", 1, (_index_t)", &length, ");"
                        );
                    }
                    T::T_ARRAY { dims, .. } => {
                        let dim_sizes = join(dims.iter(), "", |dim| match &**dim {
                            Dimension::DIM_INTEGER { integer } => Ok(cat!(", (_index_t)", *integer)),
                            Dimension::DIM_BOOLEAN { .. } => Ok(", (_index_t)2".to_string()),
                            Dimension::DIM_ENUM { size, .. } => Ok(cat!(", (_index_t)", *size)),
                            Dimension::DIM_EXP { exp: e } => Ok(cat!(
                                ", (_index_t)",
                                dae_exp(
                                    e,
                                    ctx,
                                    &mut range_exp_pre,
                                    &mut Decls::new(&mut tmp_var_decls, &mut tmp_var_frees, d.aux)
                                )?
                            )),
                            _ => error(&cat!(
                                "array reduction unable to generate code for element of unknown dimension sizes; type ",
                                TypesDump::unparseType(Expression::r#typeof(expr.clone())?)?,
                                ": ",
                                exp_str(expr)?
                            )),
                        })?;
                        wr!(first_value;
                            "alloc_", &array_type_result, "(&", &res, ", ", 1 + dims.len(), ", ", &length,
                            &dim_sizes, ");"
                        );
                    }
                    _ => {
                        wr!(first_value; "simple_alloc_1d_", &array_type_result, "(&", &res, ",", &length, ");");
                    }
                }
            } else {
                if !found_first.is_empty() {
                    wr!(first_value; &found_first, " = 0; /* ", dot_path(&ri.path), " lacks default-value */");
                } else {
                    wr!(first_value;
                        &pre_default, SNL,
                        &res, " = ", &default_value, "; /* defaultValue */\n",
                        @rc_retain(&res_type, &res)
                    );
                }
            }
            let lp = text(|w| {
                w.lit("while(1) {\n");
                w.try_indent(2, |w| {
                    wr!(w;
                        &end_loop, " = ", iterators.len(), ";\n",
                        &loop_head_iter, SNL,
                        "if (", &end_loop, " == 0) {\n",
                        in 2 {
                            &body_exp_pre, SNL,
                            &fold_exp, SNL
                        },
                        "} "
                    );
                    if !iterators.is_empty() {
                        wr!(w;
                            "else if (", &end_loop, " == ", iterators.len(), ") {\n"
                            "  break;\n"
                            "} else {\n",
                            in 2 { generate_throw()?, ";\n" },
                            "}"
                        );
                    }
                    w.soft_nl();
                    Ok(())
                })?;
                w.lit("}");
                Ok(())
            })?;
            wr!(pre;
                "{\n",
                in 2 {
                    &tmp_var_decls, SNL,
                    &range_exp_pre, SNL,
                    &first_value, SNL,
                    &lp, SNL,
                    when (!found_first.is_empty()) { "if (!", &found_first, ") ", generate_throw()?, ";" },
                    SNL,
                    @rc_release_before(&res_type, &res_tmp), &res_tmp, " = ", &res, ";\n",
                    &tmp_var_frees, SNL
                },
                "}\n"
            );
            Ok(res_tmp)
        }
        E::REDUCTION {
            reductionInfo: ri,
            iterators,
            expr,
        } if let Absyn::ReductionIterType::COMBINE { .. } = &ri.iterType
            && iterators.len() == 1 =>
        {
            let mut tmp_var_decls = W::buffer();
            let mut tmp_var_frees = W::buffer();
            let mut body_exp_pre = W::buffer();
            let mut range_exp_pre = W::buffer();
            let array_type_result = exp_type_from_exp_array(exp)?;
            let arr_index = if let Path::IDENT { name } = &*ri.path
                && name == "array"
            {
                temp_decl(
                    "modelica_integer",
                    &mut Decls::new(&mut tmp_var_decls, &mut tmp_var_frees, d.aux),
                )?
            } else {
                String::new()
            };
            let found_first = if let Path::IDENT { name } = &*ri.path
                && name == "array"
            {
                String::new()
            } else if ri.defaultValue.is_none() {
                temp_decl(
                    "modelica_integer",
                    &mut Decls::new(&mut tmp_var_decls, &mut tmp_var_frees, d.aux),
                )?
            } else {
                String::new()
            };
            let res_type = exp_type_array_if(&Expression::r#typeof(exp.clone())?)?;
            let res = context_cref(&CR::makeUntypedCrefIdent(ri.resultName.clone()), ctx, pre, d, "")?;
            wr!(tmp_var_decls; &res_type, " ", &res, ";\n");
            let res_tmp = temp_decl(&res_type, d)?;
            let mut pre_default = W::buffer();
            let default_value = if let Path::IDENT { name } = &*ri.path
                && name == "array"
            {
                String::new()
            } else if let Some(v) = &ri.defaultValue {
                dae_exp(
                    &ValuesUtil::valueExp(v.clone(), None)?,
                    ctx,
                    &mut pre_default,
                    &mut Decls::new(&mut tmp_var_decls, &mut tmp_var_frees, d.aux),
                )?
            } else {
                String::new()
            };
            let reduction_body_expr = context_cref(&CR::makeUntypedCrefIdent(ri.foldName.clone()), ctx, pre, d, "")?;
            let body_expr_type = exp_type_array_if(&Expression::r#typeof(expr.clone())?)?;
            let reduction_body_expr_work = dae_exp(
                expr,
                ctx,
                &mut body_exp_pre,
                &mut Decls::new(&mut tmp_var_decls, &mut tmp_var_frees, d.aux),
            )?;
            wr!(tmp_var_decls; &body_expr_type, " ", &reduction_body_expr, ";\n");
            wr!(body_exp_pre; &reduction_body_expr, " = ", &reduction_body_expr_work, ";\n");
            let fold_exp = if let Path::IDENT { name } = &*ri.path
                && name == "array"
            {
                match &*Expression::r#typeof(expr.clone())? {
                    T::T_COMPLEX {
                        complexClassType: record_state,
                        ..
                    } => {
                        let rec_name = underscore_path(&ClassInfUtil::getStateName(record_state));
                        let elem = cat!(&rec_name, "_array_get(", &res, ", 1, ", &arr_index, ")");
                        txt!(
                            &elem, " = ", &reduction_body_expr, ";\n",
                            @rc_retain(&body_expr_type, &elem), &arr_index, "++;"
                        )
                    }
                    T::T_ARRAY { dims, ty } => {
                        let tmp = temp_decl("index_spec_t", d)?;
                        let nridx_str = 1 + dims.len();
                        let idx_str = join(dims.iter(), "", |_| Ok(", (modelica_integer)(1), (int*)0, 'W'"))?;
                        txt!(
                            @rc_release_before("index_spec_t", &tmp), "create_index_spec(&", &tmp, ", ", nridx_str,
                            ", (modelica_integer)(0), make_index_array(1, (modelica_integer) ", &arr_index,
                            "++), 'S'", &idx_str, ");\n"
                            "indexed_assign_", exp_type_array(ty)?, "(", &reduction_body_expr, ", &", &res, ", &",
                            &tmp, ");"
                        )
                    }
                    _ => {
                        txt!(
                            &array_type_result, "_get1(", &res, ", 1, ", &arr_index, ") = ", &reduction_body_expr,
                            ";\n",
                            @rc_retain(
                                &body_expr_type,
                                &cat!(&array_type_result, "_get1(", &res, ", 1, ", &arr_index, ")")
                            ),
                            &arr_index, "++;"
                        )
                    }
                }
            } else if let Some(f_exp) = &ri.foldExp {
                // The fold reads the accumulator, which owns its value.
                let mut fold_exp_pre = W::buffer();
                let f_exp_str = dae_exp(
                    f_exp,
                    ctx,
                    &mut fold_exp_pre,
                    &mut Decls::new(&mut tmp_var_decls, &mut tmp_var_frees, d.aux),
                )?;
                if !found_first.is_empty() {
                    txt!(
                        "if (", &found_first, ")\n"
                        "{\n",
                        in 2 {
                            &fold_exp_pre, SNL,
                            @rc_assign_retain(&res_type, &res, &f_exp_str), SNL
                        },
                        "}\n"
                        "else\n"
                        "{\n",
                        in 2 {
                            &res, " = ", &reduction_body_expr, ";\n",
                            @rc_retain(&res_type, &res), &found_first, " = 1;\n"
                        },
                        "}"
                    )
                } else {
                    txt!(&fold_exp_pre, SNL, @rc_assign_retain(&res_type, &res, &f_exp_str))
                }
            } else {
                W::buffer()
            };
            let end_loop = temp_decl(
                "modelica_integer",
                &mut Decls::new(&mut tmp_var_decls, &mut tmp_var_frees, d.aux),
            )?;
            let mut loop_head_iter = W::buffer();
            for it in iterators.iter() {
                let ident_type = exp_type_from_exp_modelica(&it.exp)?;
                let array_type = exp_type_from_exp_array(&it.exp)?;
                let iterator_name = context_iterator_name(&it.id, ctx)?;
                let loop_var = if let E::RANGE { .. } = &*it.exp {
                    iterator_name.clone()
                } else {
                    cat!(&iterator_name, "_loopVar")
                };
                let step_var = if let E::RANGE { .. } = &*it.exp {
                    temp_decl(
                        &ident_type,
                        &mut Decls::new(&mut tmp_var_decls, &mut tmp_var_frees, d.aux),
                    )?
                } else {
                    String::new()
                };
                let stop_var = if let E::RANGE { .. } = &*it.exp {
                    temp_decl(
                        &ident_type,
                        &mut Decls::new(&mut tmp_var_decls, &mut tmp_var_frees, d.aux),
                    )?
                } else {
                    String::new()
                };
                let mut guard_exp_pre = W::buffer();
                if !matches!(&*it.exp, E::RANGE { .. }) {
                    wr!(tmp_var_decls; &array_type, " ", &loop_var, ";\n");
                }
                let first_index = if let E::RANGE { .. } = &*it.exp {
                    String::new()
                } else {
                    temp_decl(
                        "modelica_integer",
                        &mut Decls::new(&mut tmp_var_decls, &mut tmp_var_frees, d.aux),
                    )?
                };
                let range_exp_step: Str = match &*it.exp {
                    E::RANGE { step: None, .. } => "1 /* Range step-value */".into(),
                    E::RANGE { step: Some(step), .. } => cat!(
                        dae_exp(
                            step,
                            ctx,
                            &mut range_exp_pre,
                            &mut Decls::new(&mut tmp_var_decls, &mut tmp_var_frees, d.aux)
                        )?,
                        " /* Range step-value */"
                    )
                    .into(),
                    _ => "".into(),
                };
                let range_exp_stop = if let E::RANGE { stop, .. } = &*it.exp {
                    cat!(
                        dae_exp(
                            stop,
                            ctx,
                            &mut range_exp_pre,
                            &mut Decls::new(&mut tmp_var_decls, &mut tmp_var_frees, d.aux)
                        )?,
                        " /* Range stop-value */"
                    )
                } else {
                    String::new()
                };
                let range_exp = if let E::RANGE { start, .. } = &*it.exp {
                    cat!(
                        dae_exp(
                            start,
                            ctx,
                            &mut range_exp_pre,
                            &mut Decls::new(&mut tmp_var_decls, &mut tmp_var_frees, d.aux)
                        )?,
                        " /* Range start-value */"
                    )
                } else {
                    dae_exp(
                        &it.exp,
                        ctx,
                        &mut range_exp_pre,
                        &mut Decls::new(&mut tmp_var_decls, &mut tmp_var_frees, d.aux),
                    )?
                };
                wr!(range_exp_pre;
                    when (!range_exp_step.is_empty()) { &step_var, " = ", &range_exp_step, ";\n" },
                    when (!range_exp_stop.is_empty()) { &stop_var, " = ", &range_exp_stop, ";\n" },
                    &loop_var, " = ", &range_exp, ";\n"
                );
                if !range_exp_stop.is_empty() {
                    let check = txt!(
                        "if (", &step_var, " == 0) {\n"
                        "  omc_assert(threadData, omc_dummyFileInfo, \"Range with a step of zero.\");\n",
                        @error_check(ctx), SNL,
                        "}\n"
                    );
                    match &*it.exp {
                        E::RANGE { step: Some(x), .. } if let E::ICONST { integer: 0 } = &**x => {
                            wr!(range_exp_pre; &check);
                        }
                        E::RANGE { step: None, .. } => {}
                        E::RANGE { step: Some(x), .. } if let E::ICONST { .. } = &**x => {}
                        _ => {
                            wr!(range_exp_pre; &check);
                        }
                    }
                }
                let is_array_with_length =
                    !range_exp_stop.is_empty() && matches!(&*ri.path, Path::IDENT { name } if name == "array");
                if is_array_with_length {
                    wr!(tmp_var_decls; "modelica_integer ", &iterator_name, "_length;\n");
                }
                if !matches!(&*it.exp, E::RANGE { .. }) {
                    if !first_index.is_empty() {
                        wr!(range_exp_pre; &first_index, " = 1;\n");
                    }
                }
                let guard_cond = if let Some(grd) = &it.guardExp {
                    dae_exp(
                        grd,
                        ctx,
                        &mut guard_exp_pre,
                        &mut Decls::new(&mut tmp_var_decls, &mut tmp_var_frees, d.aux),
                    )?
                } else {
                    String::new()
                };
                wr!(tmp_var_decls; &ident_type, " ", &iterator_name, ";\n");
                if is_array_with_length {
                    wr!(range_exp_pre; &iterator_name, "_length = ((", &stop_var, "-");
                    if !first_index.is_empty() {
                        wr!(range_exp_pre; &first_index);
                    } else {
                        wr!(range_exp_pre; &iterator_name);
                    }
                    wr!(range_exp_pre; ")/", &step_var, ")+1;\n");
                }
                if let E::RANGE { .. } = &*it.exp {
                    wr!(range_exp_pre; &iterator_name, " = (", &range_exp, ")-", &step_var, ";\n");
                }
                let guard_exp = txt!(
                    &guard_exp_pre, SNL,
                    "if (", &guard_cond, ") {\n",
                    in 2 {
                        &end_loop, "--;\n"
                        "break;\n"
                    },
                    "}"
                );
                if let E::RANGE { .. } = &*it.exp {
                    wr!(loop_head_iter;
                        if guard_cond.is_empty() { "if" } else { "while" }, " (", &step_var, " > 0 ? ",
                        &iterator_name, "+", &step_var, " <= ", &stop_var, " : ", &iterator_name, "+", &step_var,
                        " >= ", &stop_var, ") {\n"
                    );
                    loop_head_iter.try_indent(2, |w| {
                        wr!(w; &iterator_name, " += ", &step_var, ";\n");
                        if guard_cond.is_empty() {
                            wr!(w; &end_loop, "--;");
                        } else {
                            wr!(w; &guard_exp);
                        }
                        w.soft_nl();
                        Ok(())
                    })?;
                    loop_head_iter.lit("}");
                } else {
                    let addr = if let T::T_ARRAY { ty, .. } = &*it.ty
                        && let T::T_COMPLEX {
                            complexClassType: record_state,
                            ..
                        } = &**ty
                    {
                        cat!(
                            underscore_path(&ClassInfUtil::getStateName(record_state)),
                            "_array_get(",
                            &loop_var,
                            ", 1, ",
                            &first_index,
                            ")"
                        )
                    } else {
                        cat!(&array_type, "_get1(", &loop_var, ", 1, ", &first_index, ")")
                    };
                    if guard_cond.is_empty() {
                        wr!(loop_head_iter;
                            "if(", &first_index, " <= size_of_dimension_base_array(", &loop_var, ", 1)) {\n",
                            in 2 {
                                &iterator_name, " = ", &addr, ";\n",
                                &first_index, "++;\n",
                                &end_loop, "--;\n"
                            },
                            "}"
                        );
                    } else {
                        wr!(loop_head_iter;
                            "while(", &first_index, " <= size_of_dimension_base_array(", &loop_var, ", 1)) {\n",
                            in 2 {
                                &iterator_name, " = ", &addr, ";\n",
                                &first_index, "++;\n",
                                &guard_exp, SNL
                            },
                            "}"
                        );
                    }
                }
            }
            let mut first_value = W::buffer();
            if let Path::IDENT { name } = &*ri.path
                && name == "array"
            {
                let length = temp_decl(
                    "modelica_integer",
                    &mut Decls::new(&mut tmp_var_decls, &mut tmp_var_frees, d.aux),
                )?;
                wr!(range_exp_pre; &length, " = 0;\n");
                for it in iterators.iter() {
                    let iterator_name = context_iterator_name(&it.id, ctx)?;
                    let loop_var = cat!(&iterator_name, "_loopVar");
                    wr!(range_exp_pre; &length, " = modelica_integer_max(", &length, ",");
                    if let E::RANGE { .. } = &*it.exp {
                        wr!(range_exp_pre; &iterator_name, "_length");
                    } else {
                        wr!(range_exp_pre; "size_of_dimension_base_array(", &loop_var, ", 1)");
                    }
                    range_exp_pre.lit(");\n");
                }
                wr!(first_value; &arr_index, " = 1;\n");
                match &*Expression::r#typeof(expr.clone())? {
                    T::T_COMPLEX {
                        complexClassType: record_state,
                        ..
                    } => {
                        let rec_name = underscore_path(&ClassInfUtil::getStateName(record_state));
                        wr!(first_value;
                            "alloc_", &rec_name, "_array(&", &res, ", 1, (_index_t)", &length, ");"
                        );
                    }
                    T::T_ARRAY { dims, .. } => {
                        let dim_sizes = join(dims.iter(), "", |dim| match &**dim {
                            Dimension::DIM_INTEGER { integer } => Ok(cat!(", (_index_t)", *integer)),
                            Dimension::DIM_BOOLEAN { .. } => Ok(", (_index_t)2".to_string()),
                            Dimension::DIM_ENUM { size, .. } => Ok(cat!(", (_index_t)", *size)),
                            Dimension::DIM_EXP { exp: e } => Ok(cat!(
                                ", (_index_t)",
                                dae_exp(
                                    e,
                                    ctx,
                                    &mut range_exp_pre,
                                    &mut Decls::new(&mut tmp_var_decls, &mut tmp_var_frees, d.aux)
                                )?
                            )),
                            _ => error(&cat!(
                                "array reduction unable to generate code for element of unknown dimension sizes; type ",
                                TypesDump::unparseType(Expression::r#typeof(expr.clone())?)?,
                                ": ",
                                exp_str(expr)?
                            )),
                        })?;
                        wr!(first_value;
                            "alloc_", &array_type_result, "(&", &res, ", ", 1 + dims.len(), ", ", &length,
                            &dim_sizes, ");"
                        );
                    }
                    _ => {
                        wr!(first_value; "simple_alloc_1d_", &array_type_result, "(&", &res, ",", &length, ");");
                    }
                }
            } else {
                if !found_first.is_empty() {
                    wr!(first_value; &found_first, " = 0; /* ", dot_path(&ri.path), " lacks default-value */");
                } else {
                    wr!(first_value;
                        &pre_default, SNL,
                        &res, " = ", &default_value, "; /* defaultValue */\n",
                        @rc_retain(&res_type, &res)
                    );
                }
            }
            let lp = text(|w| {
                w.lit("while(1) {\n");
                w.try_indent(2, |w| {
                    wr!(w;
                        &end_loop, " = ", iterators.len(), ";\n",
                        &loop_head_iter, SNL,
                        "if (", &end_loop, " == 0) {\n",
                        in 2 {
                            &body_exp_pre, SNL,
                            &fold_exp, SNL
                        },
                        "} "
                    );
                    if !iterators.is_empty() {
                        wr!(w;
                            "else if (", &end_loop, " == ", iterators.len(), ") {\n"
                            "  break;\n"
                            "} else {\n",
                            in 2 { generate_throw()?, ";\n" },
                            "}"
                        );
                    }
                    w.soft_nl();
                    Ok(())
                })?;
                w.lit("}");
                Ok(())
            })?;
            wr!(pre;
                "{\n",
                in 2 {
                    &tmp_var_decls, SNL,
                    &range_exp_pre, SNL,
                    &first_value, SNL,
                    &lp, SNL,
                    when (!found_first.is_empty()) { "if (!", &found_first, ") ", generate_throw()?, ";" },
                    SNL,
                    @rc_release_before(&res_type, &res_tmp), &res_tmp, " = ", &res, ";\n",
                    &tmp_var_frees, SNL
                },
                "}\n"
            );
            Ok(res_tmp)
        }
        _ => error(&cat!(
            "Code generation does not support multiple iterators: ",
            exp_str(exp)?
        )),
    }
}
