//! Arrays, casts, subscripts and lets in expressions.

use super::prelude::*;

pub(crate) fn dae_exp_array(exp: &Ref<E>, ctx: &Context, pre: &mut W, d: &mut Decls) -> Result<String> {
    match &**exp {
        E::ARRAY { array, scalar, ty }
            if let T::T_ARRAY { ty: t, .. } = &**ty
                && let T::T_COMPLEX { .. } = &**t =>
        {
            let array_type_str = exp_type_array(ty)?;
            let array_var = temp_decl(&array_type_str, d)?;
            let rec_name = exp_type_short(t)?;
            wr!(pre;
                @rc_release_before(&array_type_str, &array_var), "omc_array_alloc_1d(&", &array_var, ", ",
                array.len(), ", sizeof(", &rec_name, "));\n"
            );
            let params = text(|w| {
                w.try_iter_idx(array.iter(), 1, "\n", |w, i1, e| {
                    let src = dae_exp(e, ctx, pre, d)?;
                    let elem = cat!(&rec_name, "_array_get(", &array_var, ", 1, ", i1, ")");
                    wr!(w; &elem, " = ", &src, ";\n");
                    rc_retain(w, &rec_name, &elem)
                })
            })?;
            wr!(pre; &params, NL);
            Ok(array_var)
        }
        E::ARRAY { array, ty: arr_ty, .. } if array.is_empty() => {
            let exp_dimensions = Expression::expDimensions(exp)?;
            if exp_dimensions.is_empty() || Expression::hasUnknownDims(&exp_dimensions)? {
                let array_var = temp_decl("base_array_t", d)?;
                wr!(pre;
                    @rc_release_before("base_array_t", &array_var), "simple_alloc_1d_base_array(&", &array_var,
                    ", 0, NULL);\n"
                );
                Ok(array_var)
            } else {
                let array_type_str = exp_type_array(arr_ty)?;
                let array_var = temp_decl(&array_type_str, d)?;
                let dims_str = join(exp_dimensions.iter(), ", ", |d_| {
                    Ok(cat!("(_index_t)", dimension(d_, ctx, pre, d)?))
                })?;
                wr!(pre;
                    @rc_release_before(&array_type_str, &array_var), "alloc_", &array_type_str, "(&", &array_var,
                    ", ", exp_dimensions.len(), ", ", &dims_str, ");\n"
                );
                Ok(array_var)
            }
        }
        E::ARRAY { ty, scalar, array } => {
            let array_type_str = exp_type_array(ty)?;
            let array_var = temp_decl(&array_type_str, d)?;
            let short = if *scalar {
                match &*array_type_str {
                    "real_array" => "real",
                    "integer_array" => "integer",
                    "boolean_array" => "boolean",
                    _ => "",
                }
            } else {
                ""
            };
            if !short.is_empty() {
                let stores = text(|w| {
                    w.try_iter_idx(array.iter(), 0, "\n", |w, i0, e| {
                        wr!(w;
                            "((modelica_", short, "*)", &array_var, ".data)[", i0, "] = (modelica_", short, ")",
                            dae_exp(e, ctx, pre, d)?, ";"
                        );
                        Ok(())
                    })
                })?;
                wr!(pre;
                    @rc_release_before(&array_type_str, &array_var), "omc_array_alloc_1d(&", &array_var, ", ",
                    array.len(), ", sizeof(modelica_", short, "));\n",
                    &stores, NL
                );
                Ok(array_var)
            } else {
                let scalar_prefix = if *scalar { "scalar_" } else { "" };
                let params = join(array.iter(), ", ", |e| {
                    Ok(text(|w| {
                        wr!(w;
                            when (*scalar) { "(", exp_type_from_exp_modelica(e)?, ")" },
                            dae_exp(e, ctx, pre, d)?
                        );
                        Ok(())
                    })?
                    .into_string())
                })?;
                wr!(pre;
                    @rc_release_before(&array_type_str, &array_var), "array_alloc_", scalar_prefix, &array_type_str,
                    "(&", &array_var, ", ", array.len(), if params.is_empty() { "" } else { ", " }, &params, ");\n",
                    when (!*scalar) { @error_check(ctx) }
                );
                Ok(array_var)
            }
        }
        _ => Ok(String::new()),
    }
}

pub(crate) fn dae_exp_matrix(exp: &Ref<E>, ctx: &Context, pre: &mut W, d: &mut Decls) -> Result<String> {
    match &**exp {
        E::MATRIX { matrix, ty, .. }
            if let Some([x]) = elems(matrix)
                && x.is_empty() =>
        {
            let array_type_str = exp_type_array(ty)?;
            let tmp = temp_decl(&array_type_str, d)?;
            wr!(pre; "alloc_", &array_type_str, "(&", &tmp, ", 2, (_index_t)0, (_index_t)1);\n");
            Ok(tmp)
        }
        E::MATRIX { matrix, ty, .. } if matrix.is_empty() => {
            let array_type_str = exp_type_array(ty)?;
            let tmp = temp_decl(&array_type_str, d)?;
            wr!(pre; "alloc_", &array_type_str, "(&", &tmp, ", 2, (_index_t)0, (_index_t)1);\n");
            Ok(tmp)
        }
        E::MATRIX { ty, matrix, .. } => {
            let type_str = exp_type_short(ty)?;
            let array_type_str = exp_type_array(ty)?;
            match &*type_str {
                "real" | "integer" | "boolean" => {
                    let tmp = temp_decl(&array_type_str, d)?;
                    let rows = matrix.len();
                    let cols = listHead(matrix.clone())?.len();
                    let matrix = text(|w| {
                        w.try_iter_idx(matrix.iter(), 0, "\n", |w, i0, row| {
                            let els = text(|w| {
                                w.try_iter_idx(row.iter(), 0, "\n", |w, j0, e| {
                                    let exp_var = dae_exp(e, ctx, pre, d)?;
                                    wr!(w;
                                        "put_", &type_str, "_matrix_element(", &exp_var, ", ", i0, ", ", j0, ", &",
                                        &tmp, ");"
                                    );
                                    Ok(())
                                })
                            })?;
                            wr!(w; &els);
                            Ok(())
                        })
                    })?;
                    wr!(pre;
                        "/* -- start: matrix[", rows, ",", cols, "] -- */\n"
                        "alloc_", &type_str, "_array(&", &tmp, ", 2, (_index_t)", rows, ", (_index_t)", cols,
                        ");\n",
                        &matrix, NL,
                        "/* -- end: matrix[", rows, ",", cols, "] -- */\n"
                    );
                    Ok(tmp)
                }
                _ => {
                    let mut vars2 = W::buffer();
                    let mut promote = W::buffer();
                    let cat_alloc = text(|w| {
                        w.try_lines(matrix.iter(), |w, row| {
                            let tmp = temp_decl(&array_type_str, d)?;
                            let vars = dae_exp_matrix_row(row, &array_type_str, ctx, &mut promote, d)?;
                            wr!(vars2; ", &", &tmp);
                            wr!(w; "cat_alloc_", &array_type_str, "(2, &", &tmp, ", ", row.len(), &vars, ");");
                            Ok(())
                        })
                    })?;
                    wr!(pre; &promote, &cat_alloc, NL);
                    let tmp = temp_decl(&array_type_str, d)?;
                    wr!(pre; "cat_alloc_", &array_type_str, "(1, &", &tmp, ", ", matrix.len(), &vars2, ");\n");
                    Ok(tmp)
                }
            }
        }
        _ => Ok(String::new()),
    }
}

pub(crate) fn dae_exp_matrix_row(
    row: &List<Ref<E>>,
    array_type_str: &str,
    ctx: &Context,
    pre: &mut W,
    d: &mut Decls,
) -> Result<String> {
    let mut var_lst_str = W::buffer();
    let pre_exp2 = text(|w| {
        w.try_lines(row.iter(), |w, e| {
            let exp_var = dae_exp(e, ctx, pre, d)?;
            let tmp = temp_decl(array_type_str, d)?;
            wr!(var_lst_str; ", &", &tmp);
            wr!(w; "promote_scalar_", array_type_str, "(", &exp_var, ", 2, &", &tmp, ");");
            Ok(())
        })?;
        w.nl();
        Ok(())
    })?;
    wr!(pre; &pre_exp2);
    Ok(var_lst_str.str().to_string())
}

pub(crate) fn dae_exp_range(exp: &Ref<E>, ctx: &Context, pre: &mut W, d: &mut Decls) -> Result<String> {
    if let E::RANGE { ty, start, stop, step } = &**exp {
        let ty_str = exp_type_array(ty)?;
        let start_exp = dae_exp(start, ctx, pre, d)?;
        let stop_exp = dae_exp(stop, ctx, pre, d)?;
        let tmp = temp_decl(&ty_str, d)?;
        let step_exp: Str = if let Some(step_exp) = step {
            dae_exp(step_exp, ctx, pre, d)?.into()
        } else {
            "1".into()
        };
        wr!(pre;
            @rc_release_before(&ty_str, &tmp), "create_", &ty_str, "_from_range(&", &tmp, ", ", &start_exp, ", ",
            &step_exp, ", ", &stop_exp, ");\n"
        );
        Ok(tmp)
    } else {
        Ok(String::new())
    }
}

pub(crate) fn dae_exp_cast(exp: &Ref<E>, ctx: &Context, pre: &mut W, d: &mut Decls) -> Result<String> {
    if let E::CAST { exp, ty } = &**exp {
        let exp_var = dae_exp(exp, ctx, pre, d)?;
        cast_exp_str(ty, exp, &exp_var, pre, d)
    } else {
        Ok(String::new())
    }
}

/// Converts expVar, the value of exp, to the type ty.
pub(crate) fn cast_exp_str(ty: &Ref<T>, exp: &Ref<E>, exp_var: &str, pre: &mut W, d: &mut Decls) -> Result<String> {
    match &**ty {
        T::T_INTEGER { .. } | T::T_REAL { .. } | T::T_ENUMERATION { .. } | T::T_BOOL { .. } => {
            Ok(cat!("(", type_cast_context(ty)?, exp_var, ")"))
        }
        T::T_ARRAY { ty, .. } => {
            let array_type_str = exp_type_array(ty)?;
            let tvar = temp_decl(&array_type_str, d)?;
            let tevar = temp_decl(&array_type_str, d)?;
            let to = exp_type_short(ty)?;
            let from = exp_type_from_exp_short(exp)?;
            wr!(pre;
                // The copy needs a reference of its own.
                @rc_release_before(&array_type_str, &tevar), &tevar, " = ", exp_var, ";",
                @rc_array_retain(&array_type_str, &tevar), NL,
                "cast_", &from, "_array_to_", &to, "(&", &tevar, ", &", &tvar, ");\n"
            );
            Ok(tvar)
        }
        T::T_COMPLEX {
            complexClassType: State::RECORD { .. },
            varLst,
            ..
        } => {
            if let T::T_COMPLEX {
                varLst: ty2_var_lst, ..
            } = &*Expression::r#typeof(exp.clone())?
            {
                if varLst.len() == ty2_var_lst.len() {
                    Ok(exp_var.to_string())
                } else {
                    error(&cat!("Cast on record. Revise me. ", exp_str(exp)?))
                }
            } else {
                Ok(cat!(
                    "(",
                    exp_var,
                    ") /* could not cast, using the variable as it is */"
                ))
            }
        }
        _ => Ok(String::new()),
    }
}

pub(crate) fn dae_exp_tsub(in_exp: &Ref<E>, ctx: &Context, pre: &mut W, d: &mut Decls) -> Result<String> {
    match &**in_exp {
        E::TSUB { ix: 1, exp, .. } => dae_exp(exp, ctx, pre, d),
        E::TSUB { exp, ix, .. }
            if let E::CALL { attr, .. } = &**exp
                && let T::T_TUPLE { types: tys, .. } = &*attr.ty =>
        {
            let ty = listGet(tys.clone(), *ix)?;
            let v = temp_decl(&exp_type_array_if(&ty)?, d)?;
            let additional_outputs = text(|w| {
                w.try_iter_idx(L::restOrEmpty(tys.clone())?.iter(), 2, None, |w, i1, _| {
                    if i1 == *ix {
                        wr!(w; ", &", &v);
                    } else {
                        w.lit(", NULL");
                    }
                    Ok(())
                })
            })?
            .into_string();
            if Expression::isArrayType(&ty) {
                wr!(pre; &v, ".dim_size = 0;\n");
            }
            let res = dae_exp_call_tuple(exp, &additional_outputs, ctx, pre, d)?;
            wr!(pre; &res, ";\n");
            Ok(v)
        }
        E::TSUB { .. } => error(&cat!(
            exp_str(in_exp)?,
            ": TSUB only makes sense if the subscripted expression is a function call of tuple type"
        )),
        _ => Ok(String::new()),
    }
}

pub(crate) fn dae_exp_let(exp: &Ref<E>, ctx: &Context, pre: &mut W, d: &mut Decls) -> Result<String> {
    if let E::LET {
        name: let_name,
        binding: let_binding,
        body: let_body,
    } = &**exp
    {
        let ty = exp_type_array_if(&Expression::r#typeof(let_binding.clone())?)?;
        if let Context::FUNCTION_CONTEXT { .. } = ctx {
            match rc_kind(&ty)? {
                "" | "array" => {
                    let var = context_iterator_name(let_name, ctx)?;
                    wr!(d.vars; &ty, " ", &var, rc_zero_init(&ty)?, ";\n");
                    rc_release(d.frees, &ty, &var)?;
                    let b = dae_exp(let_binding, ctx, pre, d)?;
                    wr!(pre;
                        @rc_release_before(&ty, &var), &var, " = ", &b, ";", @rc_array_retain(&ty, &var), NL
                    );
                    dae_exp(let_body, ctx, pre, d)
                }
                _ => dae_exp(&Expression::expandLets(exp.clone())?, ctx, pre, d),
            }
        } else {
            match &*Expression::r#typeof(let_binding.clone())? {
                T::T_REAL { .. } | T::T_INTEGER { .. } | T::T_BOOL { .. } => {
                    // A new name, as one let can be emitted more than once in a function.
                    let name = cat!(let_name, "$", System::tmpTick());
                    let var = context_iterator_name(&ArcStr::from(&*name), ctx)?;
                    wr!(d.vars; &ty, " ", &var, ";\n");
                    let b = dae_exp(let_binding, ctx, pre, d)?;
                    wr!(pre; &var, " = ", &b, ";\n");
                    dae_exp(
                        &Expression::substituteLet(
                            let_name,
                            &Expression::makeCrefExp(
                                CR::makeUntypedCrefIdent(ArcStr::from(&*name)),
                                Expression::r#typeof(let_binding.clone())?,
                            )?,
                            let_body.clone(),
                        )?,
                        ctx,
                        pre,
                        d,
                    )
                }
                _ => dae_exp(&Expression::expandLets(exp.clone())?, ctx, pre, d),
            }
        }
    } else {
        Ok(String::new())
    }
}

pub(crate) fn dae_exp_rsub(in_exp: &Ref<E>, ctx: &Context, pre: &mut W, d: &mut Decls) -> Result<String> {
    match &**in_exp {
        E::RSUB {
            ix: -1, exp, fieldName, ..
        } => Ok(record_member(&dae_exp(exp, ctx, pre, d)?, fieldName)),
        E::RSUB { exp, ix, .. } => {
            let res = dae_exp(exp, ctx, pre, d)?;
            let offset = *ix + 1;
            Ok(cat!("(OMC_BOX_FIELD(", &res, ", ", offset, "))"))
        }
        _ => error(&cat!(exp_str(in_exp)?, ": failed")),
    }
}

pub(crate) fn dae_exp_asub(in_exp: &Ref<E>, ctx: &Context, pre: &mut W, d: &mut Decls) -> Result<String> {
    match &**in_exp {
        E::ASUB { exp, .. } if let E::ASUB { .. } = &**exp => error(&cat!(
            "Nested array subscripting *should* have been handled by the routine creating the asub, \
             but for some reason it was not: ",
            exp_str(exp)?
        )),
        E::ASUB { exp, sub }
            if let E::ARRAY {
                scalar: true, array, ..
            } = &**exp
                && let Some([idx]) = elems(sub) =>
        {
            let res = temp_decl(&exp_type_from_exp_modelica(exp)?, d)?;
            let idx1 = dae_subscript(idx, ctx, pre, d)?;
            let out_of_bounds = cat!(
                "raiseStreamPrint(threadData, \"Index %ld out of bounds [1..",
                array.len(),
                "] for array ",
                Util::escapeModelicaStringToCString(exp_str(exp)?),
                "\", (long) ",
                &idx1,
                ");"
            );
            let expl = text(|w| {
                w.try_iter_idx(array.iter(), 1, "\n", |w, i1, e| {
                    let mut case_var_decls = W::buffer();
                    let mut case_var_frees = W::buffer();
                    let mut case_pre_exp = W::buffer();
                    let v = dae_exp(
                        e,
                        ctx,
                        &mut case_pre_exp,
                        &mut Decls::new(&mut case_var_decls, &mut case_var_frees, d.aux),
                    )?;
                    wr!(w;
                        when (i1 == 1) {
                            "default:\n"
                            "  ", &out_of_bounds, NL
                        },
                        "case ", i1, ": {\n",
                        in 2 {
                            &case_var_decls, SNL,
                            &case_pre_exp, SNL,
                            @rc_assign_retain(&exp_type_from_exp_modelica(exp)?, &res, &v), &case_var_frees, SNL,
                            "break;\n"
                        },
                        "}"
                    );
                    Ok(())
                })
            })?;
            wr!(pre;
                "switch(", &idx1, ")\n"
                "{ /* ASUB */\n",
                &expl, SNL,
                "}\n",
                NL
            );
            Ok(res)
        }
        E::ASUB { exp: range, sub }
            if let E::RANGE {
                ty,
                step: None,
                start,
                stop,
            } = &**range
                && let T::T_ARRAY { ty: ty2, .. } = &**ty
                && let T::T_INTEGER { .. } = &**ty2
                && let Some([idx]) = elems(sub) =>
        {
            let res = temp_decl("modelica_integer", d)?;
            let idx1 = dae_subscript(idx, ctx, pre, d)?;
            let start = dae_exp(start, ctx, pre, d)?;
            let stop = dae_exp(stop, ctx, pre, d)?;
            wr!(pre;
                &res, " = ", &idx1, " + ", &start, " - 1;\n"
                "if (", &res, " > ", &stop, ") {\n",
                in 2 {
                    "raiseStreamPrint(threadData, \"Value %ld out of bounds for range ",
                    Util::escapeModelicaStringToCString(exp_str(range)?), "\", (long) ", &res, ");\n",
                    &res, " = ", &stop, ";\n"
                },
                "}"
            );
            Ok(res)
        }
        E::ASUB { exp: range, sub }
            if let E::RANGE {
                ty,
                step: None,
                start,
                stop,
            } = &**range
                && let T::T_ARRAY { ty: ty2, .. } = &**ty
                && let T::T_REAL { .. } = &**ty2
                && let Some([idx]) = elems(sub) =>
        {
            let res = temp_decl("modelica_real", d)?;
            let idx1 = dae_subscript(idx, ctx, pre, d)?;
            let start = dae_exp(start, ctx, pre, d)?;
            let stop = dae_exp(stop, ctx, pre, d)?;
            wr!(pre;
                &res, " = ", &idx1, " + ", &start, " - 1;\n"
                "if (", &res, " > ", &stop, " + 0.5) {\n",
                in 2 {
                    "raiseStreamPrint(threadData, \"Value %f out of bounds for range ",
                    Util::escapeModelicaStringToCString(exp_str(range)?), "\", ", &res, ");\n",
                    &res, " = ", &stop, ";\n"
                },
                "}"
            );
            Ok(res)
        }
        E::ASUB { exp, sub }
            if let E::RANGE { ty: t, .. } = &**exp
                && let Some([idx]) = elems(sub) =>
        {
            error(&cat!(
                "ASUB_EASY_CASE type:",
                TypesDump::unparseType(t.clone())?,
                " range:",
                exp_str(exp)?,
                " index:",
                ExpressionBasics::dumpSubscriptStr(idx.clone())?
            ))
        }
        E::ASUB { exp: ecr, sub: subs } if let E::CREF { .. } = &**ecr => {
            dae_exp_cref_lhs(&F::buildCrefExpFromSubs(ecr.clone(), subs.clone())?, ctx, pre, d, false)
        }
        E::ASUB { exp: e, sub: indexes } => {
            let exp = dae_exp(e, ctx, pre, d)?;
            let type_short = exp_type_from_exp_short(e)?;
            let ty = Expression::r#typeof(in_exp.clone())?;
            match &*ty {
                T::T_COMPLEX {
                    complexClassType: State::RECORD { .. },
                    ..
                } => {
                    let exp_indexes = join(indexes.iter(), ", ", |index| dae_subscript(index, ctx, pre, d))?;
                    Ok(cat!(
                        &type_short,
                        "_array_get(",
                        &exp,
                        ", ",
                        indexes.len(),
                        ", ",
                        &exp_indexes,
                        ")"
                    ))
                }
                T::T_ARRAY { .. } => {
                    let array_type = exp_type_array(&ty)?;
                    let tmp = temp_decl(&array_type, d)?;
                    let spec =
                        dae_exp_cref_index_spec(&F::padAsubSubscripts(e.clone(), indexes.clone())?, ctx, pre, d)?;
                    wr!(pre;
                        @rc_release_before(&array_type, &tmp), "index_alloc_", &array_type, "(&", &exp, ", &",
                        &spec, ", &", &tmp, ");\n",
                        @error_check(ctx)
                    );
                    Ok(tmp)
                }
                _ => {
                    let exp_indexes = join(indexes.iter(), ", ", |index| {
                        dae_subscript_a_sub_index(index, ctx, pre, d)
                    })?;
                    Ok(text(|w| {
                        wr!(w; &type_short, "_get");
                        let length = indexes.len();
                        match length {
                            1 => {}
                            _ => {
                                wr!(w; "_", length, "D");
                            }
                        }
                        wr!(w; "(", &exp, ", ", &exp_indexes, ")");
                        Ok(())
                    })?
                    .into_string())
                }
            }
        }
        _ => error(&cat!("OTHER_ASUB ", exp_str(in_exp)?)),
    }
}

pub(crate) fn dae_subscript_a_sub_index(sub: &Ref<Sub>, ctx: &Context, pre: &mut W, d: &mut Decls) -> Result<String> {
    if let Sub::INDEX { exp } = &**sub {
        dae_exp_a_sub_index(exp, ctx, pre, d)
    } else {
        dae_subscript(sub, ctx, pre, d)
    }
}

pub(crate) fn dae_exp_a_sub_index(exp: &Ref<E>, ctx: &Context, pre: &mut W, d: &mut Decls) -> Result<String> {
    match &**exp {
        E::ICONST { integer } => Ok(istr(F::incrementInt(*integer, -1))),
        E::ENUM_LITERAL { index, .. } => Ok(istr(F::incrementInt(*index, -1))),
        _ => Ok(cat!("(", dae_exp(exp, ctx, pre, d)?, ")-1")),
    }
}

pub(crate) fn dae_exp_call_pre(exp: &Ref<E>, ctx: &Context, pre: &mut W, d: &mut Decls) -> Result<String> {
    if let E::CREF { .. } = &**exp {
        dae_exp_cref_lhs(exp, ctx, pre, d, true)
    } else {
        error(&cat!("Code generation does not support pre(", exp_str(exp)?, ")"))
    }
}

pub(crate) fn dae_exp_size(exp: &Ref<E>, ctx: &Context, pre: &mut W, d: &mut Decls) -> Result<String> {
    match &**exp {
        E::SIZE { sz: Some(dim), exp } => {
            let exp_part = dae_exp(exp, ctx, pre, d)?;
            let dim_part = dae_exp(dim, ctx, pre, d)?;
            let res_var = temp_decl("modelica_integer", d)?;
            wr!(pre; &res_var, " = size_of_dimension_base_array(", &exp_part, ", ", &dim_part, ");\n");
            Ok(res_var)
        }
        E::SIZE { sz: None, exp } => {
            let exp_part = dae_exp(exp, ctx, pre, d)?;
            let res_var = temp_decl("integer_array", d)?;
            wr!(pre; "sizes_of_dimensions_base_array(&", &exp_part, ", &", &res_var, ");\n");
            Ok(res_var)
        }
        _ => error(&cat!(exp_str(exp)?, " not implemented")),
    }
}

pub(crate) fn dae_subscript(sub: &Ref<Sub>, ctx: &Context, pre: &mut W, d: &mut Decls) -> Result<String> {
    match &**sub {
        Sub::INDEX { exp } => dae_subscript_exp(exp, ctx, pre, d),
        Sub::SLICE { exp } => error(&cat!(
            "non INDEX(_) (i.e., SLICE) subscripts should not reach here. SLICE exp: ",
            exp_str(exp)?
        )),
        Sub::WHOLEDIM { .. } => error("non INDEX(_) (i.e., WHOLEDIM) subscripts should not reach here."),
        _ => error("non INDEX(_) (i.e., unknown) subscripts should not reach here."),
    }
}

pub(crate) fn dae_subscript_exp(exp: &Ref<E>, ctx: &Context, pre: &mut W, d: &mut Decls) -> Result<String> {
    let res = dae_exp(exp, ctx, pre, d)?;
    if exp_type_from_exp_modelica(exp)? == "modelica_boolean" {
        Ok(cat!("(_index_t)(", &res, "+1)"))
    } else {
        Ok(res)
    }
}
