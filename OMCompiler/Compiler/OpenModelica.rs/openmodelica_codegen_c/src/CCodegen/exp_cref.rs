//! Component references in expressions.

use super::prelude::*;

pub(crate) fn dae_exp_cref_rhs(exp: &Ref<E>, ctx: &Context, pre: &mut W, d: &mut Decls) -> Result<String> {
    match &**exp {
        E::CREF { componentRef: cr, ty } if let T::T_FUNCTION_REFERENCE_FUNC { .. } = &**ty => {
            Ok(cat!("boxvar_", cref_function_name(cr)?))
        }
        E::CREF { componentRef: cr, ty } if let T::T_FUNCTION_REFERENCE_VAR { .. } = &**ty => Ok(cat!(
            "((modelica_fnptr) _",
            System::unquoteIdentifier(U::cref_str(cr)?.into()),
            ")"
        )),
        _ => match ctx {
            Context::FUNCTION_CONTEXT { is_parallel: true, .. } => {
                dae_exp_cref_rhs_fun_context_parallel(exp, ctx, pre, d)
            }
            Context::FUNCTION_CONTEXT { .. } => dae_exp_cref_rhs_fun_context(exp, ctx, pre, d),
            _ => Ok(dae_exp_cref_rhs_sim_context(exp, ctx, pre, d)?.into_owned()),
        },
    }
}

pub(crate) fn const_var_or_dae_exp(
    var: &Ref<DAE::Var>,
    cr: &Ref<Cr>,
    ctx: &Context,
    pre: &mut W,
    d: &mut Decls,
) -> Result<String> {
    if let SCode::Variability::CONST { .. } = &var.attributes.variability
        && let DAE::Binding::EQBOUND { exp, .. } = &*var.binding
    {
        dae_exp(exp, ctx, pre, d)
    } else if let SCode::Variability::CONST { .. } = &var.attributes.variability
        && let DAE::Binding::VALBOUND { .. } = &*var.binding
    {
        error(&cat!(
            "constVarOrDaeExp failed; Constant variable ",
            &var.name,
            " is value bound. Not yet implemented"
        ))
    } else if let SCode::Variability::CONST { .. } = &var.attributes.variability
        && let DAE::Binding::UNBOUND { .. } = &*var.binding
    {
        // The binding of the whole record gave the value.
        if let E::CREF {
            componentRef: field, ..
        } = &*F::makeCrefRecordExp(cr.clone(), var)?
            && let Some(value) = &U::cref2simvar(field.clone(), &U::getSimCode()?)?.initialValue
        {
            return dae_exp(value, ctx, pre, d);
        }
        error(&cat!(
            "constVarOrDaeExp failed; Constant variable ",
            &var.name,
            " has no binding. This indicates a problem in the lowering from Frontend to old Backend"
        ))
    } else {
        dae_exp(&F::makeCrefRecordExp(cr.clone(), var)?, ctx, pre, d)
    }
}

pub(crate) fn dae_exp_cref_rhs_sim_context(ecr: &Ref<E>, ctx: &Context, pre: &mut W, d: &mut Decls) -> Result<Str> {
    match &**ecr {
        E::CREF { componentRef: cr, ty }
            if let T::T_COMPLEX {
                complexClassType: State::EXTERNAL_OBJ { .. },
                ..
            } = &**ty =>
        {
            // An element of a scalarized array of external objects, with an iterator as subscript.
            if CR::crefIsScalarWithVariableSubs(cr) && is_contiguous_array_cref(&CR::crefStripSubs(cr)?, ctx)? {
                let sub = index_subs(
                    &CRB::crefDims(cr)?,
                    &CRB::crefSubs(&CR::crefArrayGetFirstCref(cr)?)?,
                    ctx,
                    pre,
                    d,
                )?;
                context_cref(&CR::crefStripSubs(cr)?, ctx, pre, d, &sub)
            } else {
                context_cref(cr, ctx, pre, d, "")
            }
        }
        E::CREF { componentRef: cr, ty }
            if let T::T_COMPLEX {
                complexClassType: record_state,
                varLst: var_lst,
                ..
            } = &**ty =>
        {
            let vars = join(var_lst.iter(), "", |v| {
                Ok(cat!(", ", const_var_or_dae_exp(v, cr, ctx, pre, d)?))
            })?;
            let record_type_name = underscore_path(&ClassInfUtil::getStateName(record_state));
            let tmp_rec = temp_decl(&record_type_name, d)?;
            wr!(pre; &record_type_name, "_wrap_vars(threadData,", &tmp_rec, &vars, ");\n");
            Ok(tmp_rec.into())
        }
        E::CREF { componentRef: cr, ty } if let T::T_ARRAY { ty: aty, dims } = &**ty => {
            let ty = exp_type_short(aty)?;
            let array_type = cat!(&ty, "_array");
            let wrapper_array = temp_decl(&array_type, d)?;
            if F::crefSubIsScalar(cr)? {
                let dims_len_str = dims.len();
                let dims_values_str = join(dims.iter(), ", ", |dim| {
                    Ok(cat!("(_index_t)", dimension(dim, ctx, pre, d)?))
                })?;
                let t = if CR::isStartCref(cr) && !Expression::hasZeroDimension(dims.clone()) {
                    text(|w| start_array_gather(w, cr, &ty, &wrapper_array, &istr(dims_len_str), &dims_values_str, d))?
                } else {
                    // Workaround for #14470.
                    let array_data: Str = if Expression::hasZeroDimension(dims.clone()) {
                        "NULL".into()
                    } else if config_bool(&Flags::NEW_BACKEND)? {
                        let sub = index_subs(
                            &CRB::crefDims(cr)?,
                            &CRB::crefSubs(&CR::crefArrayGetFirstCref(cr)?)?,
                            ctx,
                            pre,
                            d,
                        )?;
                        let nosubname = context_cref(&CR::crefStripSubs(cr)?, ctx, pre, d, &sub)?;
                        cat!("((modelica_", &ty, "*)&(", &nosubname, "))").into()
                    } else if is_contiguous_array_cref(cr, ctx)? {
                        let nosubname = context_cref(&CR::crefArrayGetFirstCref(cr)?, ctx, pre, d, "")?;
                        cat!("((modelica_", &ty, "*)&(", &nosubname, "))").into()
                    } else {
                        cat!(
                            "((modelica_",
                            &ty,
                            "*)",
                            dae_exp_cref_rhs_array_elems(cr, &ty, ctx, pre, d)?,
                            ".data)"
                        )
                        .into()
                    };
                    text(|w| {
                        array_view(
                            w,
                            &ty,
                            &wrapper_array,
                            &array_data,
                            dims.len(),
                            &dims_values_str,
                            d.vars,
                        )
                    })?
                };
                wr!(pre; &t);
                Ok(wrapper_array.into())
            } else if contiguous_slice(cr, &ty, ctx)? {
                let data = contiguous_slice_data(cr, &ty, ctx, pre, d)?;
                let slice_dims = join(
                    U::contiguousSliceDims(CRB::crefSubs(cr)?, &CRB::crefDims(cr)?)?.iter(),
                    ", ",
                    |d_| Ok(cat!("(_index_t)", contiguous_slice_dim(d_, ctx, pre, d)?)),
                )?;
                array_view(
                    pre,
                    &ty,
                    &wrapper_array,
                    &data,
                    U::contiguousSliceDims(CRB::crefSubs(cr)?, &CRB::crefDims(cr)?)?.len(),
                    &slice_dims,
                    d.vars,
                )?;
                Ok(wrapper_array.into())
            } else {
                let dims_values_str = join(CRB::crefDims(cr)?.iter(), ", ", |dim| {
                    Ok(cat!("(_index_t)", dimension(dim, ctx, pre, d)?))
                })?;
                let arr_data = if is_contiguous_array_cref(&CR::crefStripSubs(cr)?, ctx)? {
                    cat!("&", context_cref(&CR::crefStripSubs(cr)?, ctx, pre, d, "")?)
                } else {
                    cat!(
                        dae_exp_cref_rhs_array_elems(&CR::crefStripSubs(cr)?, &ty, ctx, pre, d)?,
                        ".data"
                    )
                };
                array_view(
                    pre,
                    &ty,
                    &wrapper_array,
                    &cat!("(modelica_", &ty, "*)", &arr_data),
                    CRB::crefDims(cr)?.len(),
                    &dims_values_str,
                    d.vars,
                )?;
                let sliced_array = temp_decl(&array_type, d)?;
                let spec1 = dae_exp_cref_index_spec(&CRB::crefSubs(cr)?, ctx, pre, d)?;
                wr!(pre;
                    @rc_release_before(&array_type, &sliced_array), "index_alloc_", &ty, "_array(&", &wrapper_array,
                    ", &", &spec1, ", &", &sliced_array, ");\n",
                    @error_check(ctx)
                );
                Ok(sliced_array.into())
            }
        }
        E::CREF { componentRef: cr, ty } => {
            if CR::crefIsScalarWithVariableSubs(cr) {
                if is_contiguous_array_cref(&CR::crefStripSubs(cr)?, ctx)? {
                    let sub = index_subs(
                        &CRB::crefDims(cr)?,
                        &CRB::crefSubs(&CR::crefArrayGetFirstCref(cr)?)?,
                        ctx,
                        pre,
                        d,
                    )?;
                    context_cref(&CR::crefStripSubs(cr)?, ctx, pre, d, &sub)
                } else {
                    let ty = exp_type_short(ty)?;
                    let elems_ = dae_exp_cref_rhs_array_elems(&CR::crefStripSubs(cr)?, &ty, ctx, pre, d)?;
                    let flat = index_sub_recursive(
                        &L::restOrEmpty(CRB::crefDims(cr)?)?.reverse(),
                        &CRB::crefSubs(&CR::crefArrayGetFirstCref(cr)?)?.reverse(),
                        ctx,
                        pre,
                        d,
                    )?;
                    Ok(cat!(&ty, "_get(", &elems_, ", ", &flat, ")").into())
                }
            } else if config_bool(&Flags::NEW_BACKEND)? && !config_bool(&Flags::SIM_CODE_SCALARIZE)? {
                // Without scalarization an element is found from the first one with a flattened index,
                // except for a variable of its own as the seed $SEED.n[1].T.
                if is_jacobian_element_var(cr, ctx)? {
                    context_cref(cr, ctx, pre, d, "")
                } else if CRB::crefSubs(&CR::crefArrayGetFirstCref(cr)?)?.is_empty() {
                    context_cref(cr, ctx, pre, d, "")
                } else {
                    let sub = index_subs(
                        &CRB::crefDims(cr)?,
                        &CRB::crefSubs(&CR::crefArrayGetFirstCref(cr)?)?,
                        ctx,
                        pre,
                        d,
                    )?;
                    context_cref(&CR::crefStripSubs(cr)?, ctx, pre, d, &sub)
                }
            } else if CR::crefIsScalarWithAllConstSubs(cr) {
                context_cref(cr, ctx, pre, d, "")
            } else {
                Ok(error(&cat!("daeExpCrefRhsSimContext: UNHANDLED CREF: ", exp_str(ecr)?))?.into())
            }
        }
        _ => Ok("".into()),
    }
}

/// A 1-D array of the elements of array cref cr, for elements that are not consecutive in
/// the variable arrays (a state beside an algebraic, an alias): a static one for constants.
pub(crate) fn dae_exp_cref_rhs_array_elems(
    cr: &Ref<Cr>,
    ty: &str,
    ctx: &Context,
    pre: &mut W,
    d: &mut Decls,
) -> Result<String> {
    let crefs = CR::expandCref(cr, true)?;
    let elems_ = join(crefs.iter(), ", ", |e| {
        Ok(context_cref(e, ctx, pre, d, "")?.into_owned())
    })?;
    if is_constant_array_cref(&crefs)? {
        let name = cat!("_OMC_CONST_ARRAY", System::tmpTick());
        wr!(d.aux;
            "static struct { mmc_uint_t rc; _index_t d[1]; } ", &name, "_dims = {OMC_RC_IMMORTAL, {", crefs.len(),
            "}};\n"
            "static const modelica_", ty, " ", &name, "_data[] = {", &elems_, "};\n"
            "static const ", ty, "_array ", &name, " = {.ndims = 1, .dim_size = ", &name, "_dims.d, .data = (void*)",
            &name, "_data, .flexible = 0, .owns_data = 0};\n"
        );
        return Ok(name);
    }
    let tmp = temp_decl(&cat!(ty, "_array"), d)?;
    wr!(pre;
        @rc_release_before(&cat!(ty, "_array"), &tmp), "array_alloc_scalar_", ty, "_array(&", &tmp, ", ",
        crefs.len(), ", ", &elems_, ");\n"
    );
    Ok(tmp)
}

fn is_constant_array_cref(elements: &List<Ref<Cr>>) -> Result<bool> {
    let sim_code = U::getSimCode()?;
    for cr in elements.iter() {
        let var = U::cref2simvar(cr.clone(), &sim_code)?;
        if !matches!(var.varKind, VarKind::CONST { .. }) || var.initialValue.is_none() {
            return Ok(false);
        }
    }
    Ok(!elements.is_empty())
}

pub(crate) fn dae_exp_cref_rhs_fun_context(ecr: &Ref<E>, ctx: &Context, pre: &mut W, d: &mut Decls) -> Result<String> {
    if let E::CREF { componentRef: cr, ty } = &**ecr {
        if Expression::isArrayType(ty) {
            if F::crefSubIsScalar(cr)? {
                Ok(cat!(type_cast_context_int(ty)?, context_cref(cr, ctx, pre, d, "")?))
            } else if let Context::FUNCTION_CONTEXT { .. } = ctx {
                let arr_name = context_cref(&CR::crefStripSubs(cr)?, ctx, pre, d, "")?;
                let array_type = exp_type_array(ty)?;
                let tmp = temp_decl(&array_type, d)?;
                let spec1 = dae_exp_cref_index_spec(&CRB::crefSubs(cr)?, ctx, pre, d)?;
                wr!(pre;
                    @rc_release_before(&array_type, &tmp), "index_alloc_", &array_type, "(&", &arr_name, ", &",
                    &spec1, ", &", &tmp, ");\n",
                    @error_check(ctx)
                );
                Ok(tmp)
            } else {
                error(&cat!(
                    "daeExpCrefRhsFunContext: Slice in simulation context: ",
                    exp_str(ecr)?
                ))
            }
        } else {
            Ok(cat!(type_cast_context_int(ty)?, context_cref(cr, ctx, pre, d, "")?))
        }
    } else {
        error(&cat!("daeExpCrefRhsFunContext: UNHANDLED EXPRESSION: ", exp_str(ecr)?))
    }
}

pub(crate) fn dae_exp_cref_rhs_fun_context_parallel(
    ecr: &Ref<E>,
    ctx: &Context,
    pre: &mut W,
    d: &mut Decls,
) -> Result<String> {
    if let E::CREF { componentRef: cr, ty } = &**ecr {
        if F::crefIsScalar(cr, ctx)? {
            Ok(cat!(type_cast_context_int(ty)?, context_cref(cr, ctx, pre, d, "")?))
        } else if F::crefSubIsScalar(cr)? {
            let arr_name = context_cref(&CRB::crefStripLastSubs(cr)?, ctx, pre, d, "")?;
            let array_type = exp_type_array(ty)?;
            let subs_len_str = CRB::crefSubs(cr)?.len();
            let subs_values_str = join(CRB::crefSubs(cr)?.iter(), ", ", |it| {
                if let Sub::INDEX { exp } = &**it {
                    dae_subscript_exp(exp, ctx, pre, d)
                } else {
                    Ok(String::new())
                }
            })?;
            Ok(cat!(
                "(*",
                &array_type,
                "_element_addr_c99_",
                subs_len_str,
                "(&",
                &arr_name,
                ", ",
                subs_len_str,
                ", ",
                &subs_values_str,
                "))"
            ))
        } else {
            let arr_name = context_cref(&CRB::crefStripLastSubs(cr)?, ctx, pre, d, "")?;
            let array_type = exp_type_array(ty)?;
            let tmp = temp_decl(&array_type, d)?;
            let spec1 = dae_exp_cref_index_spec(&CRB::crefSubs(cr)?, ctx, pre, d)?;
            wr!(pre;
                "index_alloc_", &array_type, "(&", &arr_name, ", &", &spec1, ", &", &tmp, ");\n",
                @error_check(ctx)
            );
            Ok(tmp)
        }
    } else {
        error(&cat!("daeExpCrefRhsFunContext: UNHANDLED EXPRESSION: ", exp_str(ecr)?))
    }
}

pub(crate) fn dae_exp_cref_lhs(
    exp: &Ref<E>,
    ctx: &Context,
    pre: &mut W,
    d: &mut Decls,
    is_pre: bool,
) -> Result<String> {
    match &**exp {
        E::CREF { componentRef: cr, ty } if let T::T_FUNCTION_REFERENCE_FUNC { .. } = &**ty => {
            Ok(cat!("((modelica_fnptr)boxptr_", cref_function_name(cr)?, ")"))
        }
        E::CREF { componentRef: cr, ty } if let T::T_FUNCTION_REFERENCE_VAR { .. } = &**ty => {
            Ok(cat!("_", System::unquoteIdentifier(U::cref_str(cr)?.into())))
        }
        _ => {
            if let Context::FUNCTION_CONTEXT { .. } = ctx {
                Ok(dae_exp_cref_lhs_fun_context(exp, ctx, pre, d)?.into_owned())
            } else {
                Ok(dae_exp_cref_lhs_sim_context(exp, ctx, pre, d, is_pre)?.into_owned())
            }
        }
    }
}

pub(crate) fn dae_exp_cref_lhs_sim_context(
    ecr: &Ref<E>,
    ctx: &Context,
    pre: &mut W,
    d: &mut Decls,
    is_pre: bool,
) -> Result<Str> {
    match &**ecr {
        E::CREF { componentRef: cr, ty }
            if let T::T_COMPLEX {
                complexClassType: State::EXTERNAL_OBJ { .. },
                ..
            } = &**ty =>
        {
            context_cref_is_pre(cr, ctx, d.aux, is_pre)
        }
        E::CREF { componentRef: cr, ty } if let T::T_COMPLEX { .. } = &**ty => Ok(error(&cat!(
            "daeExpCrefLhsSimContext got record ",
            U::crefStrNoUnderscore(cr.clone())?,
            ". This does not make sense. \
             Assigning to records is handled in a different way in the code generator, \
             and reaching here is probably an error..."
        ))?
        .into()),
        E::CREF { componentRef: cr, ty } if let T::T_ARRAY { ty: aty, dims } = &**ty => {
            let ty = exp_type_short(aty)?;
            let array_type = cat!(&ty, "_array");
            let wrapper_array = temp_decl(&array_type, d)?;
            if F::crefSubIsScalar(cr)? {
                let dims_values_str = join(dims.iter(), ", ", |dim| {
                    Ok(cat!("(_index_t)", dimension(dim, ctx, pre, d)?))
                })?;
                let array_data: Str = if Expression::hasZeroDimension(dims.clone()) {
                    "NULL".into()
                } else if config_bool(&Flags::NEW_BACKEND)? {
                    let sub = index_subs(
                        &CRB::crefDims(cr)?,
                        &CRB::crefSubs(&CR::crefArrayGetFirstCref(cr)?)?,
                        ctx,
                        pre,
                        d,
                    )?;
                    let nosubname = if is_pre {
                        context_cref(&CR::crefPrefixPre(CR::crefStripSubs(cr)?), ctx, pre, d, &sub)?
                    } else {
                        context_cref(&CR::crefStripSubs(cr)?, ctx, pre, d, &sub)?
                    };
                    cat!("((modelica_", &ty, "*)&(", &nosubname, "))").into()
                } else {
                    let first = CR::crefArrayGetFirstCref(cr)?;
                    let element: Str = if CR::crefIsScalarWithVariableSubs(&first) {
                        element_with_variable_subs(&first, ctx, pre, d, is_pre)?.into()
                    } else if is_pre {
                        context_cref(&CR::crefPrefixPre(first), ctx, pre, d, "")?
                    } else {
                        context_cref(&first, ctx, pre, d, "")?
                    };
                    cat!("((modelica_", &ty, "*)&(", &element, "))").into()
                };
                array_view(
                    pre,
                    &ty,
                    &wrapper_array,
                    &array_data,
                    dims.len(),
                    &dims_values_str,
                    d.vars,
                )?;
                Ok(wrapper_array.into())
            } else {
                Ok(error(&cat!(
                    "daeExpCrefLhsSimContext: This should have been handled in indexed assign \
                     and should not have gotten here ",
                    exp_str(ecr)?
                ))?
                .into())
            }
        }
        E::CREF { componentRef: cr, .. } => {
            if CR::crefIsScalarWithAllConstSubs(cr) {
                context_cref_is_pre(cr, ctx, d.aux, is_pre)
            } else if CR::crefIsScalarWithVariableSubs(cr) {
                Ok(element_with_variable_subs(cr, ctx, pre, d, is_pre)?.into())
            } else {
                Ok(error(&cat!("daeExpCrefLhsSimContext: UNHANDLED CREF: ", exp_str(ecr)?))?.into())
            }
        }
        _ => Ok("".into()),
    }
}

/// `(&first)[index]` for an element of a model array, e.g. `r[i].v[1]`.
fn element_with_variable_subs(cr: &Ref<Cr>, ctx: &Context, pre: &mut W, d: &mut Decls, is_pre: bool) -> Result<String> {
    Ok(cat!(
        "(&",
        context_cref_is_pre(&CR::crefStripSubs(cr)?, ctx, d.aux, is_pre)?,
        ")",
        index_subs(
            &CRB::crefDims(cr)?,
            &CRB::crefSubs(&CR::crefArrayGetFirstCref(cr)?)?,
            ctx,
            pre,
            d
        )?
    ))
}

pub(crate) fn index_subs(
    dims: &List<Ref<Dimension>>,
    subs: &List<Ref<Sub>>,
    ctx: &Context,
    pre: &mut W,
    d: &mut Decls,
) -> Result<String> {
    if dims.len() != subs.len() {
        error(&cat!(
            "indexSubs got different number of dimensions(",
            dims.len(),
            ") and subscripts(",
            subs.len(),
            ")"
        ))
    } else {
        Ok(cat!(
            "[",
            index_sub_recursive(
                &L::restOrEmpty(dims.clone())?.reverse(),
                &subs.clone().reverse(),
                ctx,
                pre,
                d
            )?,
            "]"
        ))
    }
}

/// Computes the offset for subscripted dimensions to flattened dimensions. needs to have the last
/// dimension stripped and subscripts and dimensions in reverse order.
pub(crate) fn index_sub_recursive(
    dims: &List<Ref<Dimension>>,
    subs: &List<Ref<Sub>>,
    ctx: &Context,
    pre: &mut W,
    d: &mut Decls,
) -> Result<String> {
    if let Some([sub]) = elems(subs) {
        Ok(cat!(dae_subscript(sub, ctx, pre, d)?, " - 1"))
    } else if let ListNode::Cons {
        head: sub,
        tail: sub_rest,
    } = &**subs
    {
        let recurse = index_sub_recursive(&L::restOrEmpty(dims.clone())?, sub_rest, ctx, pre, d)?;
        let dim1 = dimension(&listHead(dims.clone())?, ctx, pre, d)?;
        let sub1 = dae_subscript(sub, ctx, pre, d)?;
        Ok(cat!("(", &recurse, ") * (", &dim1, ") + (", &sub1, "-1)"))
    } else {
        Ok(String::new())
    }
}

pub(crate) fn dae_exp_cref_lhs_fun_context(ecr: &Ref<E>, ctx: &Context, pre: &mut W, d: &mut Decls) -> Result<Str> {
    match ctx {
        Context::FUNCTION_CONTEXT { is_parallel: true, .. } => {
            dae_exp_cref_lhs_fun_context_par_mod_expl(ecr, ctx, pre, d)
        }
        Context::FUNCTION_CONTEXT { .. } => dae_exp_cref_lhs_fun_context_normal(ecr, ctx, pre, d),
        _ => Ok(error(&cat!(
            "This should have been handled in the new daeExpCrefLhsSimContext function. ",
            exp_str(ecr)?
        ))?
        .into()),
    }
}

pub(crate) fn dae_exp_cref_lhs_fun_context_normal(
    ecr: &Ref<E>,
    ctx: &Context,
    pre: &mut W,
    d: &mut Decls,
) -> Result<Str> {
    if let E::CREF { componentRef: cr, .. } = &**ecr {
        if F::crefIsScalar(cr, ctx)? {
            context_cref(cr, ctx, pre, d, "")
        } else if F::crefSubIsScalar(cr)? {
            context_cref(cr, ctx, pre, d, "")
        } else {
            Ok(error(&cat!(
                "This should have been handled in indexed assign and should not have gotten here. ",
                exp_str(ecr)?
            ))?
            .into())
        }
    } else {
        Ok(error(&cat!(
            "daeExpCrefLhsFunContextNormal: UNHANDLED EXPRESSION:  ",
            exp_str(ecr)?
        ))?
        .into())
    }
}

pub(crate) fn dae_exp_cref_lhs_fun_context_par_mod_expl(
    ecr: &Ref<E>,
    ctx: &Context,
    pre: &mut W,
    d: &mut Decls,
) -> Result<Str> {
    if let E::CREF { componentRef: cr, ty } = &**ecr {
        if F::crefIsScalar(cr, ctx)? {
            context_cref(cr, ctx, pre, d, "")
        } else if F::crefSubIsScalar(cr)? {
            let arr_name = context_cref(&CRB::crefStripLastSubs(cr)?, ctx, pre, d, "")?;
            let array_type = exp_type_array(ty)?;
            let subs_len_str = CRB::crefSubs(cr)?.len();
            let subs_values_str = join(CRB::crefSubs(cr)?.iter(), ", ", |it| {
                if let Sub::INDEX { exp } = &**it {
                    dae_subscript_exp(exp, ctx, pre, d)
                } else {
                    Ok(String::new())
                }
            })?;
            Ok(cat!(
                "(*",
                &array_type,
                "_element_addr_c99_",
                subs_len_str,
                "(&",
                &arr_name,
                ", ",
                subs_len_str,
                ", ",
                &subs_values_str,
                "))"
            )
            .into())
        } else {
            Ok(error(&cat!(
                "This should have been handled in indexed assign and should not have gotten here. ",
                exp_str(ecr)?
            ))?
            .into())
        }
    } else {
        Ok(error(&cat!(
            "daeExpCrefLhsFunContextParModExpl: UNHANDLED EXPRESSION:  ",
            exp_str(ecr)?
        ))?
        .into())
    }
}

/// Generates index lists for crefs involving slices.
pub(crate) fn dae_exp_cref_index_spec(
    subs: &List<Ref<Sub>>,
    ctx: &Context,
    pre: &mut W,
    d: &mut Decls,
) -> Result<String> {
    let nridx_str = subs.len();
    let idx_str = join(subs.iter(), ", ", |sub| match &**sub {
        Sub::INDEX { exp } => {
            let exp_part = dae_exp(exp, ctx, pre, d)?;
            Ok(cat!(
                "(modelica_integer)(0), make_index_array(1, (modelica_integer) ",
                &exp_part,
                "), 'S'"
            ))
        }
        Sub::WHOLEDIM { .. } => Ok("(modelica_integer)(1), (int*)0, 'W'".to_string()),
        Sub::SLICE { exp } => {
            let exp_part = dae_exp(exp, ctx, pre, d)?;
            let tmp = temp_decl("modelica_integer", d)?;
            wr!(pre; &tmp, " = size_of_dimension_base_array(", &exp_part, ", 1);\n");
            Ok(cat!(&tmp, ", integer_array_make_index_array(", &exp_part, "), 'A'"))
        }
        _ => Ok(String::new()),
    })?;
    let tmp = temp_decl("index_spec_t", d)?;
    wr!(pre;
        @rc_release_before("index_spec_t", &tmp), "create_index_spec(&", &tmp, ", ", nridx_str, ", ", &idx_str,
        ");\n"
    );
    Ok(tmp)
}

/// Whether cr is one block of a variable's storage (contiguousSliceStart).
pub(crate) fn contiguous_slice(cr: &Ref<Cr>, ty: &str, ctx: &Context) -> Result<bool> {
    Ok(
        !U::contiguousSliceDims(CRB::crefSubs(cr)?, &CRB::crefDims(cr)?)?.is_empty()
            && ty != "string"
            && is_contiguous_array_cref(&CR::crefStripSubs(cr)?, ctx)?,
    )
}

pub(crate) fn contiguous_slice_dim(d_: &Ref<E>, ctx: &Context, pre: &mut W, d: &mut Decls) -> Result<String> {
    if let E::ICONST { integer } = &**d_ {
        Ok(istr(*integer))
    } else {
        Ok(cat!("(", dae_exp(d_, ctx, pre, d)?, ")"))
    }
}

pub(crate) fn contiguous_slice_data(
    cr: &Ref<Cr>,
    ty: &str,
    ctx: &Context,
    pre: &mut W,
    d: &mut Decls,
) -> Result<String> {
    let base = context_cref(&CR::crefStripSubs(cr)?, ctx, pre, d, "")?;
    let offset = index_sub_recursive(
        &L::restOrEmpty(CRB::crefDims(cr)?)?.reverse(),
        &U::contiguousSliceStart(CRB::crefSubs(cr)?, &CRB::crefDims(cr)?)?.reverse(),
        ctx,
        pre,
        d,
    )?;
    Ok(cat!("(((modelica_", ty, "*)&", &base, ") + (", &offset, "))"))
}

thread_local! {
    static CONTIGUOUS_ARRAYS: std::cell::RefCell<(std::sync::Weak<SimCode::SimCode>, std::collections::HashMap<Ref<Cr>, bool>)> =
        Default::default();
}

/// U::isContiguousArrayCref, which expands the array, remembered per SimCode.
/// Outside a Jacobian the result depends only on the cref.
pub(crate) fn is_contiguous_array_cref(cr: &Ref<Cr>, ctx: &Context) -> Result<bool> {
    if let Context::JACOBIAN_CONTEXT { jacHT: Some(_), .. } = ctx {
        return U::isContiguousArrayCref(cr, ctx);
    }
    let sim_code = U::getSimCode()?;
    let known = CONTIGUOUS_ARRAYS.with_borrow_mut(|(code, map)| {
        if code.as_ptr() != Ref::as_ptr(&sim_code) {
            *code = Ref::downgrade(&sim_code);
            map.clear();
        }
        map.get(cr).copied()
    });
    if let Some(contiguous) = known {
        return Ok(contiguous);
    }
    let contiguous = U::isContiguousArrayCref(cr, ctx)?;
    CONTIGUOUS_ARRAYS.with_borrow_mut(|(_, map)| map.insert(cr.clone(), contiguous));
    Ok(contiguous)
}
