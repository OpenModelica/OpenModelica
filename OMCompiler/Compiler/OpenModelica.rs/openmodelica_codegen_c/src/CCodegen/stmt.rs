//! Statements of algorithms.

use super::prelude::*;

pub(crate) fn fun_statement(w: &mut W, statement_lst: &List<Ref<S>>, ctx: &Context, d: &mut Decls) -> Result<()> {
    w.try_lines(statement_lst.iter(), |w, stmt| alg_statement(w, stmt, ctx, d))
}

pub(crate) fn alg_statement(w: &mut W, stmt: &Ref<S>, ctx: &Context, d: &mut Decls) -> Result<()> {
    let tmp_tick_index_reserve = System::tmpTickIndexReserve(1, 0);
    let res = match &**stmt {
        S::STMT_ASSIGN { .. } => text(|w| alg_stmt_assign(w, stmt, ctx, d))?,
        S::STMT_ASSIGN_ARR { .. } => text(|w| alg_stmt_assign_arr(w, stmt, ctx, d))?,
        S::STMT_TUPLE_ASSIGN { .. } => text(|w| alg_stmt_tuple_assign(w, stmt, ctx, d))?,
        S::STMT_IF { .. } => text(|w| alg_stmt_if(w, stmt, ctx, d))?,
        S::STMT_FOR { .. } => text(|w| alg_stmt_for(w, stmt, ctx, d))?,
        S::STMT_PARFOR { .. } => text(|w| alg_stmt_par_for_interface(w, stmt, ctx, d))?,
        S::STMT_WHILE { .. } => text(|w| alg_stmt_while(w, stmt, ctx, d))?,
        S::STMT_ASSERT { .. } => text(|w| alg_stmt_assert(w, stmt, ctx, d))?,
        S::STMT_TERMINATE { .. } => text(|w| alg_stmt_terminate(w, stmt, ctx, d))?,
        S::STMT_WHEN { .. } => text(|w| alg_stmt_when(w, stmt, ctx, d))?,
        S::STMT_BREAK { .. } => txt!("break;\n"),
        S::STMT_RETURN { .. } => txt!("goto _return;\n"),
        S::STMT_NORETCALL { .. } => text(|w| alg_stmt_noretcall(w, stmt, ctx, d))?,
        S::STMT_REINIT { .. } => text(|w| alg_stmt_reinit(w, stmt, ctx, d))?,
        _ => txt!(error("ALG_STATEMENT NYI")?),
    };
    System::tmpTickSetIndex(tmp_tick_index_reserve, 1);
    wr!(w;
        @modelica_line(&ElementSource::getElementSourceFileInfo(Algorithm::getStatementSource(stmt)?)), &res, SNL,
        @error_check(ctx)
    );
    end_modelica_line(w)
}

pub(crate) fn alg_stmt_assign(w: &mut W, stmt: &Ref<S>, ctx: &Context, d: &mut Decls) -> Result<()> {
    match &**stmt {
        S::STMT_ASSIGN { exp1, exp: e, .. }
            if let E::CREF { componentRef, .. } = &**exp1
                && let Cr::WILD { .. } = &**componentRef =>
        {
            let mut pre = W::buffer();
            dae_exp(e, ctx, &mut pre, d)?;
            wr!(w; &pre);
        }
        S::STMT_ASSIGN { exp1, .. } if let E::RSUB { .. } = &**exp1 => {
            wr!(w; error(&cat!("Code generation not implemented for lhs assignment ", exp_str(exp1)?))?);
        }
        S::STMT_ASSIGN { exp1, exp, .. }
            if let E::CREF { ty, .. } = &**exp1
                && let T::T_FUNCTION_REFERENCE_VAR { .. } = &**ty =>
        {
            let mut pre = W::buffer();
            let var_part = dae_exp_cref_lhs(exp1, ctx, &mut pre, d, false)?;
            let exp_part = dae_exp(exp, ctx, &mut pre, d)?;
            wr!(w; &pre, SNL, &var_part, " = (modelica_fnptr) ", &exp_part, ";");
        }
        S::STMT_ASSIGN { exp1, exp, .. }
            if let E::CREF { ty, .. } = &**exp1
                && let T::T_FUNCTION_REFERENCE_FUNC { .. } = &**ty =>
        {
            let mut pre = W::buffer();
            let var_part = dae_exp_cref_lhs(exp1, ctx, &mut pre, d, false)?;
            let exp_part = dae_exp(exp, ctx, &mut pre, d)?;
            wr!(w; &pre, SNL, &var_part, " = (modelica_fnptr) ", &exp_part, ";");
        }
        S::STMT_ASSIGN { exp1, exp, .. } if let E::ASUB { .. } = &**exp1 => {
            if exp_type_from_exp_short(exp)? == "string" {
                let mut pre = W::buffer();
                let var_part = dae_exp_asub(exp1, ctx, &mut pre, d)?;
                let exp_part = dae_exp(exp, ctx, &mut pre, d)?;
                wr!(w; &pre, SNL, "omc_string_store(&(", &var_part, "), ", &exp_part, ");");
            } else {
                let mut pre = W::buffer();
                let var_part = dae_exp_asub(exp1, ctx, &mut pre, d)?;
                let exp_part = dae_exp(exp, ctx, &mut pre, d)?;
                wr!(w; &pre, SNL, &var_part, " = ", &exp_part, ";");
            }
        }
        S::STMT_ASSIGN { type_, .. }
            if let T::T_COMPLEX {
                complexClassType: State::RECORD { .. },
                ..
            } = &**type_ =>
        {
            let mut pre = W::buffer();
            let copy_stmt = text(|w| alg_stmt_assign_record(w, stmt, ctx, &mut pre, d))?;
            wr!(w; &pre, SNL, &copy_stmt, ";");
        }
        S::STMT_ASSIGN { exp1, exp, .. }
            if let E::CREF { ty, .. } = &**exp1
                && let T::T_STRING { .. } = &**ty =>
        {
            let mut pre = W::buffer();
            let var_part = dae_exp_cref_lhs(exp1, ctx, &mut pre, d, false)?;
            let exp_part = dae_exp(exp, ctx, &mut pre, d)?;
            wr!(w; &pre, SNL, "omc_string_store(&(", &var_part, "), ", &exp_part, ");");
        }
        S::STMT_ASSIGN { exp1, exp, .. } if let E::CREF { .. } = &**exp1 => {
            let mut pre = W::buffer();
            let var_part = dae_exp_cref_lhs(exp1, ctx, &mut pre, d, false)?;
            let exp_part = dae_exp(exp, ctx, &mut pre, d)?;
            wr!(w; &pre, SNL, &var_part, " = ", &exp_part, ";");
        }
        S::STMT_ASSIGN { type_, exp1, exp, .. } if let T::T_STRING { .. } = &**type_ => {
            let mut pre = W::buffer();
            let exp_part1 = dae_exp(exp1, ctx, &mut pre, d)?;
            let exp_part2 = dae_exp(exp, ctx, &mut pre, d)?;
            wr!(w; &pre, SNL, "omc_string_store(&(", &exp_part1, "), ", &exp_part2, ");");
        }
        S::STMT_ASSIGN { exp1, exp, .. } => {
            let mut pre = W::buffer();
            let exp_part1 = dae_exp(exp1, ctx, &mut pre, d)?;
            let exp_part2 = dae_exp(exp, ctx, &mut pre, d)?;
            wr!(w; &pre, SNL, &exp_part1, " = ", &exp_part2, ";");
        }
        _ => {}
    }
    Ok(())
}

pub(crate) fn alg_stmt_assign_record(
    w: &mut W,
    stmt: &Ref<S>,
    ctx: &Context,
    pre: &mut W,
    d: &mut Decls,
) -> Result<()> {
    match &**stmt {
        S::STMT_ASSIGN {
            exp1, exp, type_: ty, ..
        } if let E::CREF { componentRef, .. } = &**exp1 => {
            assign_rhs_exp_to_record_cref(w, componentRef, exp, ty, ctx, pre, d)?;
        }
        S::STMT_ASSIGN {
            exp1, exp, type_: ty, ..
        } if let E::CALL { .. } = &**exp1
            && let T::T_COMPLEX {
                complexClassType: State::RECORD { .. },
                ..
            } = &**ty =>
        {
            wr!(w;
                error(
                    &cat!(
                        "Left hand side of an assignment is a call expression. ", exp_str(exp1)?, " = ",
                        exp_str(exp)?
                    )
                )?
            );
        }
        S::STMT_ASSIGN { exp1, type_, .. }
            if let E::RECORD { .. } = &**exp1
                && let T::T_COMPLEX {
                    complexClassType: State::RECORD { .. },
                    ..
                } = &**type_ =>
        {
            wr!(w; error(&cat!("Left hand side of an assignment is a record expression. ", exp_str(exp1)?))?);
        }
        S::STMT_ASSIGN { exp1, .. } => {
            wr!(w; error(&cat!("Unhandled record assignment. ", exp_str(exp1)?))?);
        }
        _ => {}
    }
    Ok(())
}

pub(crate) fn assign_rhs_exp_to_record_cref(
    w: &mut W,
    lhs_cref: &Ref<Cr>,
    rhs_exp: &Ref<E>,
    rec_type: &Ref<T>,
    ctx: &Context,
    pre: &mut W,
    d: &mut Decls,
) -> Result<()> {
    if let Context::FUNCTION_CONTEXT { .. } = ctx {
        assign_rhs_exp_to_record_cref_function_context(w, lhs_cref, rhs_exp, rec_type, ctx, pre, d)
    } else {
        assign_rhs_exp_to_record_cref_sim_context(w, lhs_cref, rhs_exp, rec_type, ctx, pre, d)
    }
}

pub(crate) fn assign_rhs_exp_to_record_cref_sim_context(
    w: &mut W,
    lhs_cref: &Ref<Cr>,
    rhs_exp: &Ref<E>,
    rec_type: &Ref<T>,
    ctx: &Context,
    pre: &mut W,
    d: &mut Decls,
) -> Result<()> {
    context_cref(lhs_cref, ctx, pre, d, "")?;
    let rec_typename = exp_type_short(rec_type)?;
    if let E::CREF { componentRef: cr, .. } = &**rhs_exp {
        let rhs_exp_str = context_cref(cr, ctx, pre, d, "")?;
        let assigns = text(|w| {
            for stmt in F::splitRecordAssignmentToMemberAssignments(
                lhs_cref.clone(),
                rec_type.clone(),
                ArcStr::from(&*rhs_exp_str),
            )?
            .iter()
            {
                alg_statement(w, stmt, ctx, d)?;
            }
            Ok(())
        })?;
        wr!(w; &assigns);
    } else {
        let rhs_exp_str = dae_exp(rhs_exp, ctx, pre, d)?;
        let tmp_rec = temp_decl(&rec_typename, d)?;
        let assigns = text(|w| {
            for stmt in F::splitRecordAssignmentToMemberAssignments(
                lhs_cref.clone(),
                rec_type.clone(),
                ArcStr::from(&*tmp_rec),
            )?
            .iter()
            {
                alg_statement(w, stmt, ctx, d)?;
            }
            Ok(())
        })?;
        wr!(w; @rc_assign_retain(&rec_typename, &tmp_rec, &rhs_exp_str), &assigns);
    }
    Ok(())
}

pub(crate) fn assign_rhs_exp_to_record_cref_function_context(
    w: &mut W,
    lhs_cref: &Ref<Cr>,
    rhs_exp: &Ref<E>,
    rec_type: &Ref<T>,
    ctx: &Context,
    pre: &mut W,
    d: &mut Decls,
) -> Result<()> {
    let lhs = context_cref(lhs_cref, ctx, pre, d, "")?;
    let rec_typename = exp_type_short(rec_type)?;
    if let E::CREF { componentRef, .. } = &**rhs_exp {
        let rhs = context_cref(componentRef, ctx, pre, d, "")?;
        wr!(w; &rec_typename, "_copy(", &rhs, ", ", &lhs, ");");
    } else {
        let tmp_rec = temp_decl(&rec_typename, d)?;
        let rhs = dae_exp(rhs_exp, ctx, pre, d)?;
        wr!(w;
            @rc_assign_retain(&rec_typename, &tmp_rec, &rhs), &rec_typename, "_copy(", &tmp_rec, ", ", &lhs, ");"
        );
    }
    Ok(())
}

pub(crate) fn alg_stmt_assign_arr(w: &mut W, stmt: &Ref<S>, ctx: &Context, d: &mut Decls) -> Result<()> {
    match &**stmt {
        S::STMT_ASSIGN_ARR { lhs, exp, type_: t, .. }
            if let E::CREF { componentRef: cr, .. } = &**lhs
                && let E::RANGE { .. } = &**exp =>
        {
            fill_array_from_range(w, exp, cr, ctx, d)?;
        }
        S::STMT_ASSIGN_ARR {
            lhs: lhsexp, exp: e, ..
        } if let E::CREF { .. } = &**lhsexp => {
            let mut pre = W::buffer();
            let exp_part = dae_exp(e, ctx, &mut pre, d)?;
            let assign = text(|w| alg_stmt_assign_arr_with_rhs_exp_str(w, lhsexp, &exp_part, ctx, &mut pre, d))?;
            wr!(w; &pre, SNL, &assign);
        }
        _ => {}
    }
    Ok(())
}

pub(crate) fn alg_stmt_assign_with_rhs_exp_str(
    w: &mut W,
    lhsexp: &Ref<E>,
    rhs_exp_str: &str,
    ctx: &Context,
    pre: &mut W,
    d: &mut Decls,
) -> Result<()> {
    match &**lhsexp {
        E::CREF { componentRef, .. } if let Cr::WILD { .. } = &**componentRef => {
            wr!(w; rhs_exp_str, ";");
        }
        E::CREF { ty, .. } if let T::T_ARRAY { .. } = &**ty => {
            alg_stmt_assign_arr_with_rhs_exp_str(w, lhsexp, rhs_exp_str, ctx, pre, d)?;
        }
        E::CREF { ty, .. }
            if let T::T_COMPLEX {
                complexClassType: State::RECORD { .. },
                ..
            } = &**ty =>
        {
            alg_stmt_assign_record_with_rhs_exp_str(w, lhsexp, rhs_exp_str, ctx, pre, d)?;
        }
        E::CREF { ty, .. } if let T::T_STRING { .. } = &**ty => {
            let lhs_str = dae_exp_cref_lhs(lhsexp, ctx, pre, d, false)?;
            rc_assign_retain(w, "modelica_string", &lhs_str, rhs_exp_str)?;
        }
        E::CREF { .. } => {
            wr!(w; dae_exp_cref_lhs(lhsexp, ctx, pre, d, false)?, " = ", rhs_exp_str, ";");
        }
        E::CALL { expLst, attr, .. }
            if let T::T_COMPLEX {
                varLst,
                complexClassType: State::RECORD { .. },
                ..
            } = &*attr.ty =>
        {
            let tmp = temp_decl(&exp_type_modelica(&attr.ty)?, d)?;
            wr!(w; &*pre, SNL, @rc_assign_retain(&exp_type_modelica(&attr.ty)?, &tmp, rhs_exp_str));
            w.try_iter_idx(varLst.iter(), 1, "\n", |w, i1, it| {
                assign_record_field(
                    w,
                    &listGet(expLst.clone(), i1)?,
                    &it.ty,
                    &record_member(&tmp, &it.name),
                    ctx,
                    pre,
                    d,
                )
            })?;
        }
        E::RECORD { exps: exp_lst, ty, .. }
            if let T::T_COMPLEX {
                varLst,
                complexClassType: State::RECORD { .. },
                ..
            } = &**ty =>
        {
            let tmp = temp_decl(&exp_type_modelica(ty)?, d)?;
            wr!(w; &*pre, SNL, @rc_assign_retain(&exp_type_modelica(ty)?, &tmp, rhs_exp_str));
            w.try_iter_idx(varLst.iter(), 1, "\n", |w, i1, it| {
                assign_record_field(
                    w,
                    &listGet(exp_lst.clone(), i1)?,
                    &it.ty,
                    &record_member(&tmp, &it.name),
                    ctx,
                    pre,
                    d,
                )
            })?;
        }
        _ => {
            wr!(w; error(&cat!("algStmtAssignWithRhsExpStr: Unhandled lhs expression. ", exp_str(lhsexp)?))?);
        }
    }
    Ok(())
}

/// `lhs = rhs`, where `rhs` is a field of a record struct. In the simulation context the fields
/// of a record are variables of the model: the data of an array is copied into them.
fn assign_record_field(
    w: &mut W,
    lhs: &Ref<E>,
    ty: &Ref<T>,
    rhs: &str,
    ctx: &Context,
    pre: &mut W,
    d: &mut Decls,
) -> Result<()> {
    if is_model_aggregate(lhs, ty, ctx) {
        let mut pre = W::buffer();
        let assign = text(|w| alg_stmt_assign_with_rhs_exp_str(w, lhs, rhs, ctx, &mut pre, d))?;
        wr!(w; &pre, SNL, &assign, NL);
        Ok(())
    } else {
        let lhs = dae_exp_cref_lhs(lhs, ctx, pre, d, false)?;
        rc_assign_retain(w, &exp_type_array_if(ty)?, &lhs, rhs)
    }
}

fn assign_record_cref_field(
    w: &mut W,
    cr: &Ref<Cr>,
    name: &ArcStr,
    ty: &Ref<T>,
    rhs: &str,
    ctx: &Context,
    pre: &mut W,
    d: &mut Decls,
) -> Result<()> {
    let field = Expression::makeCrefExp(CR::appendStringCref(name.clone(), cr)?, ty.clone())?;
    if is_model_aggregate(&field, ty, ctx) {
        assign_record_field(w, &field, ty, rhs, ctx, pre, d)
    } else {
        let lhs = record_field_lhs(cr, name, ty, ctx, pre, d)?;
        rc_assign_retain(w, &exp_type_array_if(ty)?, &lhs, rhs)
    }
}

fn is_model_aggregate(lhs: &Ref<E>, ty: &Ref<T>, ctx: &Context) -> bool {
    !matches!(ctx, Context::FUNCTION_CONTEXT { .. })
        && matches!(&**lhs, E::CREF { .. })
        && (matches!(&**ty, T::T_ARRAY { .. })
            || matches!(
                &**ty,
                T::T_COMPLEX {
                    complexClassType: State::RECORD { .. },
                    ..
                }
            ))
}

/// The field of a record variable as lhs. The field of a subscripted record, e.g. `r[i].x` in a
/// for-equation, is an element of the array variable `r.x`.
fn record_field_lhs(
    cr: &Ref<Cr>,
    name: &ArcStr,
    ty: &Ref<T>,
    ctx: &Context,
    pre: &mut W,
    d: &mut Decls,
) -> Result<Str> {
    let field = CR::appendStringCref(name.clone(), cr)?;
    if !CRB::crefSubs(cr)?.is_empty() && !matches!(&**ty, T::T_COMPLEX { .. }) {
        Ok(dae_exp_cref_lhs(&Expression::makeCrefExp(field, ty.clone())?, ctx, pre, d, false)?.into())
    } else {
        context_cref(&field, ctx, pre, d, "")
    }
}

pub(crate) fn alg_stmt_assign_record_with_rhs_exp_str(
    w: &mut W,
    lhsexp: &Ref<E>,
    rhs_exp_str: &str,
    ctx: &Context,
    pre: &mut W,
    d: &mut Decls,
) -> Result<()> {
    if let E::CREF { componentRef: cr, ty } = &**lhsexp
        && let T::T_COMPLEX {
            varLst,
            complexClassType: State::RECORD { .. },
            ..
        } = &**ty
    {
        let tmp = temp_decl(&exp_type_modelica(ty)?, d)?;
        wr!(w; &*pre, SNL, @rc_assign_retain(&exp_type_modelica(ty)?, &tmp, rhs_exp_str));
        w.try_lines(varLst.iter(), |w, it| {
            assign_record_cref_field(w, cr, &it.name, &it.ty, &record_member(&tmp, &it.name), ctx, pre, d)
        })?;
    }
    Ok(())
}

pub(crate) fn alg_stmt_assign_arr_with_rhs_exp_str(
    w: &mut W,
    lhsexp: &Ref<E>,
    rhs_exp_str: &str,
    ctx: &Context,
    pre: &mut W,
    d: &mut Decls,
) -> Result<()> {
    if let E::CREF { componentRef: cr, ty } = &**lhsexp
        && let T::T_ARRAY { .. } = &**ty
    {
        let ty = exp_type_array(ty)?;
        if F::crefSubIsScalar(cr)? {
            let lhs_str = dae_exp_cref_lhs(lhsexp, ctx, pre, d, false)?;
            wr!(w; &ty, "_copy_data(", rhs_exp_str, ", ", &lhs_str, ");");
        } else {
            indexed_assign(w, lhsexp, rhs_exp_str, ctx, pre, d)?;
        }
    }
    Ok(())
}

pub(crate) fn fill_array_from_range(w: &mut W, exp: &Ref<E>, cr: &Ref<Cr>, ctx: &Context, d: &mut Decls) -> Result<()> {
    if let E::RANGE { ty, start, stop, step } = &**exp {
        let mut pre = W::buffer();
        let cr = context_cref(cr, ctx, &mut pre, d, "")?;
        let ty_str = exp_type_array(ty)?;
        let start_exp = dae_exp(start, ctx, &mut pre, d)?;
        let stop_exp = dae_exp(stop, ctx, &mut pre, d)?;
        let step_exp: Str = if let Some(step_exp) = step {
            dae_exp(step_exp, ctx, &mut pre, d)?.into()
        } else {
            "1".into()
        };
        wr!(w;
            &pre, SNL,
            "fill_", &ty_str, "_from_range(&", &cr, ", ", &start_exp, ", ", &step_exp, ", ", &stop_exp, ");\n"
        );
    }
    Ok(())
}

pub(crate) fn indexed_assign(
    w: &mut W,
    lhs: &Ref<E>,
    exp: &str,
    ctx: &Context,
    pre: &mut W,
    d: &mut Decls,
) -> Result<()> {
    if let E::CREF { componentRef: cr, ty } = &**lhs
        && let T::T_ARRAY { ty: aty, .. } = &**ty
    {
        let array_type = exp_type_array(ty)?;
        if let Context::FUNCTION_CONTEXT { .. } = ctx {
            let ispec = dae_exp_cref_index_spec(&CRB::crefSubs(cr)?, ctx, pre, d)?;
            let cr = context_cref(&CRB::crefStripLastSubs(cr)?, ctx, pre, d, "")?;
            wr!(w; "indexed_assign_", &array_type, "(", exp, ", &", &cr, ", &", &ispec, ");");
        } else {
            if contiguous_slice(cr, &exp_type_short(aty)?, ctx)? {
                let ty = exp_type_short(aty)?;
                let data = contiguous_slice_data(cr, &ty, ctx, pre, d)?;
                wr!(w; "simple_array_copy_to(", exp, ", ", &data, ", ");
                w.try_iter(
                    U::contiguousSliceDims(CRB::crefSubs(cr)?, &CRB::crefDims(cr)?)?.iter(),
                    "*",
                    |w, d_| {
                        wr!(w; contiguous_slice_dim(d_, ctx, pre, d)?);
                        Ok(())
                    },
                )?;
                wr!(w; ", sizeof(modelica_", &ty, "));");
            } else {
                let ispec = dae_exp_cref_index_spec(&CRB::crefSubs(cr)?, ctx, pre, d)?;
                let ty = exp_type_short(aty)?;
                let wrapper_array = temp_decl(&array_type, d)?;
                let dims_values_str = join(CRB::crefDims(cr)?.iter(), ", ", |dim| {
                    Ok(cat!("(_index_t)", dimension(dim, ctx, pre, d)?))
                })?;
                let arr_name = context_cref(&CR::crefStripSubs(cr)?, ctx, pre, d, "")?;
                wr!(w;
                    @array_view(
                        &ty, &wrapper_array, &cat!("(modelica_", &ty, "*)&", &arr_name), CRB::crefDims(cr)?.len(),
                        &dims_values_str, d.vars
                    ),
                    SNL,
                    "indexed_assign_", &array_type, "(", exp, ", &", &wrapper_array, ", &", &ispec, ");"
                );
            }
        }
    } else {
        wr!(w; error("indexedAssign simulationContext failed")?);
    }
    Ok(())
}

pub(crate) fn alg_stmt_tuple_assign(w: &mut W, stmt: &Ref<S>, ctx: &Context, d: &mut Decls) -> Result<()> {
    match &**stmt {
        S::STMT_TUPLE_ASSIGN { expExpLst, .. } if expExpLst.len() == 1 => {
            wr!(w; error("A tuple assignment of only one variable is a regular assignment")?);
        }
        S::STMT_TUPLE_ASSIGN { expExpLst, exp, .. } => {
            tuple_assign(w, expExpLst, exp, ctx, d)?;
        }
        _ => {}
    }
    Ok(())
}

/// (lhs1, lhs2, ...) := rhs, where rhs is a call or a tuple let.
pub(crate) fn tuple_assign(w: &mut W, lhs: &List<Ref<E>>, rhs: &Ref<E>, ctx: &Context, d: &mut Decls) -> Result<()> {
    match &**rhs {
        E::CALL { attr, .. } if let T::T_TUPLE { types: ntys, .. } = &*attr.ty => {
            let mut pre = W::buffer();
            let mut post_exp = W::buffer();
            let lhs_crefs = join(listRest(lhs.clone())?.iter(), "", |e| {
                Ok(cat!(
                    " ,",
                    tuple_return_variable_updates(e, ctx, d, &mut pre, &mut post_exp)?
                ))
            })?;
            // The call may assign fewer variables than the function has outputs.
            let lhs_crefs2 = lhs_crefs + &", NULL".repeat(0.max(ntys.len() - lhs.len()) as usize);
            let call = dae_exp_call_tuple(
                &U::unboxFunctionReferenceCall(rhs.clone())?,
                &lhs_crefs2,
                ctx,
                &mut pre,
                d,
            )?;
            let callassign =
                text(|w| alg_stmt_assign_with_rhs_exp_str(w, &listHead(lhs.clone())?, &call, ctx, &mut pre, d))?;
            wr!(w; &pre, SNL, &callassign, SNL, &post_exp);
        }
        E::LET {
            binding: call, body, ..
        } if let E::CALL { attr, .. } = &**call
            && let T::T_TUPLE { types: ntys, .. } = &*attr.ty
            && let E::TUPLE { PR: elts } = &**body =>
        {
            let mut pre = W::buffer();
            let mut post_exp = W::buffer();
            let lhs_outputs = text(|w| {
                w.try_iter_idx(L::restOrEmpty(lhs.clone())?.iter(), 2, None, |w, i1, e| {
                    wr!(w;
                        ", ",
                        tuple_let_output(
                            e, &listGet(elts.clone(), i1)?, &listGet(ntys.clone(), i1)?, ctx, d, &mut pre,
                            &mut post_exp
                        )?
                    );
                    Ok(())
                })
            })?
            .into_string();
            let outputs = lhs_outputs + &", NULL".repeat(0.max(ntys.len() - lhs.len()) as usize);
            let call_str = dae_exp_call_tuple(
                &U::unboxFunctionReferenceCall(call.clone())?,
                &outputs,
                ctx,
                &mut pre,
                d,
            )?;
            let mut conv_pre = W::buffer();
            let conv = tuple_let_conversion(&listHead(elts.clone())?, &call_str, &mut conv_pre, d)?;
            let callassign =
                text(|w| alg_stmt_assign_with_rhs_exp_str(w, &listHead(lhs.clone())?, &conv, ctx, &mut conv_pre, d))?;
            wr!(w; &pre, SNL, &conv_pre, SNL, &callassign, SNL, &post_exp);
        }
        _ => {
            wr!(w; error(&cat!("tupleAssign failed: ", exp_str(rhs)?))?);
        }
    }
    Ok(())
}

/// An output argument of the call in a tuple let. An output that the let converts goes into a
/// temporary, and the converted value into the target.
pub(crate) fn tuple_let_output(
    lhs: &Ref<E>,
    elt: &Ref<E>,
    output_type: &Ref<T>,
    ctx: &Context,
    d: &mut Decls,
    pre: &mut W,
    post_exp: &mut W,
) -> Result<Str> {
    if let E::TSUB { .. } = &**elt {
        Ok(tuple_return_variable_updates(lhs, ctx, d, pre, post_exp)?.into())
    } else if let E::CREF { componentRef, .. } = &**lhs
        && let Cr::WILD { .. } = &**componentRef
    {
        Ok("NULL".into())
    } else {
        let ty = exp_type_array_if(output_type)?;
        let var = temp_decl(&ty, d)?;
        if Expression::isArrayType(output_type) {
            wr!(pre; @rc_release_before(&ty, &var), &var, ".dim_size = NULL;\n");
        }
        let mut conv_pre = W::buffer();
        let conv = tuple_let_conversion(elt, &var, &mut conv_pre, d)?;
        let assign = text(|w| alg_stmt_assign_with_rhs_exp_str(w, lhs, &conv, ctx, &mut conv_pre, d))?;
        wr!(post_exp; &conv_pre, SNL, &assign, SNL, "");
        Ok(cat!("&", &var).into())
    }
}

/// An element of the body of a tuple let, where var is the output of the call.
pub(crate) fn tuple_let_conversion(exp: &Ref<E>, var: &str, pre: &mut W, d: &mut Decls) -> Result<String> {
    match &**exp {
        E::TSUB { .. } => Ok(var.to_string()),
        E::CAST { exp, ty } => {
            let exp_var = tuple_let_conversion(exp, var, pre, d)?;
            cast_exp_str(ty, exp, &exp_var, pre, d)
        }
        _ => error(&cat!("Unsupported conversion of a function output: ", exp_str(exp)?)),
    }
}

pub(crate) fn tuple_return_variable_updates(
    in_exp: &Ref<E>,
    ctx: &Context,
    d: &mut Decls,
    pre: &mut W,
    var_copy: &mut W,
) -> Result<String> {
    match &**in_exp {
        E::CREF { componentRef, .. } if let Cr::WILD { .. } = &**componentRef => Ok("NULL".to_string()),
        E::CREF { componentRef: cr, ty }
            if let T::T_COMPLEX {
                varLst,
                complexClassType: State::RECORD { .. },
                ..
            } = &**ty =>
        {
            let rhs_str = temp_decl(&exp_type_array_if(ty)?, d)?;
            wr!(var_copy; &*pre, SNL);
            var_copy.try_lines(varLst.iter(), |w, it| {
                assign_record_cref_field(w, cr, &it.name, &it.ty, &record_member(&rhs_str, &it.name), ctx, pre, d)
            })?;
            Ok(cat!("&", &rhs_str))
        }
        E::CALL { expLst, attr, .. }
            if let T::T_COMPLEX {
                varLst,
                complexClassType: State::RECORD { .. },
                ..
            } = &*attr.ty =>
        {
            let mut pre = W::buffer();
            let rhs_str = temp_decl(&exp_type_array_if(&attr.ty)?, d)?;
            temp_decl(&exp_type_modelica(&attr.ty)?, d)?;
            wr!(var_copy; &pre, SNL);
            var_copy.try_iter_idx(varLst.iter(), 1, "\n", |w, i1, it| {
                let lhs = listGet(expLst.clone(), i1)?;
                let rhs = record_member(&rhs_str, &it.name);
                if is_model_aggregate(&lhs, &it.ty, ctx) {
                    assign_record_field(w, &lhs, &it.ty, &rhs, ctx, &mut pre, d)
                } else {
                    let re = dae_exp(&lhs, ctx, &mut pre, d)?;
                    rc_assign_retain(w, &exp_type_array_if(&it.ty)?, &re, &rhs)
                }
            })?;
            Ok(cat!("&", &rhs_str))
        }
        E::RECORD { exps: exp_lst, ty, .. } if let T::T_COMPLEX { varLst, .. } = &**ty => {
            let mut pre = W::buffer();
            let rhs_str = temp_decl(&exp_type_array_if(ty)?, d)?;
            temp_decl(&exp_type_modelica(ty)?, d)?;
            wr!(var_copy; &pre, SNL);
            var_copy.try_iter_idx(varLst.iter(), 1, "\n", |w, i1, it| {
                let lhs = listGet(exp_lst.clone(), i1)?;
                let rhs = record_member(&rhs_str, &it.name);
                if is_model_aggregate(&lhs, &it.ty, ctx) {
                    assign_record_field(w, &lhs, &it.ty, &rhs, ctx, &mut pre, d)
                } else {
                    let re = dae_exp(&lhs, ctx, &mut pre, d)?;
                    rc_assign_retain(w, &exp_type_array_if(&it.ty)?, &re, &rhs)
                }
            })?;
            Ok(cat!("&", &rhs_str))
        }
        E::CREF { componentRef: cr, ty } => {
            if F::crefSubIsScalar(cr)? {
                let res = dae_exp_cref_lhs(in_exp, ctx, pre, d, false)?;
                if Types::isArrayWithUnknownDimension(ty) {
                    wr!(pre; &res, ".dim_size = NULL;\n");
                    Ok(cat!("&", &res))
                } else {
                    Ok(cat!("&", &res))
                }
            } else {
                let tmp = temp_decl(&exp_type_array(ty)?, d)?;
                wr!(var_copy; @indexed_assign(in_exp, &tmp, ctx, pre, d), NL);
                Ok(cat!("&", &tmp))
            }
        }
        _ => error(&cat!(
            "tupleReturnVariableUpdates: Unhandled expression. ",
            exp_str(in_exp)?
        )),
    }
}

pub(crate) fn alg_stmt_if(w: &mut W, stmt: &Ref<S>, ctx: &Context, d: &mut Decls) -> Result<()> {
    if let S::STMT_IF {
        exp,
        statementLst,
        else_: els,
        ..
    } = &**stmt
    {
        let mut pre = W::buffer();
        let cond_exp = dae_exp(exp, ctx, &mut pre, d)?;
        wr!(w; &pre, SNL, "if(", &cond_exp, ")\n" "{\n");
        w.try_indent(2, |w| {
            w.try_lines(statementLst.iter(), |w, stmt| alg_statement(w, stmt, ctx, d))?;
            w.soft_nl();
            Ok(())
        })?;
        wr!(w; "}\n", @else_expr(els, ctx, d));
    }
    Ok(())
}

pub(crate) fn alg_stmt_for(w: &mut W, stmt: &Ref<S>, ctx: &Context, d: &mut Decls) -> Result<()> {
    match &**stmt {
        S::STMT_FOR { range, .. } if let E::RANGE { .. } = &**range => alg_stmt_for_range(w, stmt, ctx, d),
        S::STMT_FOR { .. } => alg_stmt_for_generic(w, stmt, ctx, d),
        _ => Ok(()),
    }
}

pub(crate) fn alg_stmt_for_range(w: &mut W, stmt: &Ref<S>, ctx: &Context, d: &mut Decls) -> Result<()> {
    if let S::STMT_FOR {
        range: rng,
        type_,
        iterIsArray,
        statementLst,
        iter,
        sub_iters,
        ..
    } = &**stmt
        && let E::RANGE { .. } = &**rng
    {
        let ident_type = exp_type(type_, *iterIsArray)?;
        let ident_type_short = exp_type_short(type_)?;
        let stmt_str = text(|w| w.try_lines(statementLst.iter(), |w, stmt| alg_statement(w, stmt, ctx, d)))?;
        let iter_name = context_iterator_name(iter, ctx)?;
        let mut pre_exp_si = W::buffer();
        let sub_iter_decls = text(|w| {
            w.try_lines(sub_iters.iter(), |w, si| {
                sub_iterator(w, si, &iter_name, ctx, &mut pre_exp_si, d, "")
            })
        })?;
        alg_stmt_for_range_impl(
            w,
            rng,
            iter,
            &ident_type,
            &ident_type_short,
            &txt!(cat!(&sub_iter_decls, NL, &stmt_str)),
            ctx,
            d,
        )?;
    }
    Ok(())
}

pub(crate) fn alg_stmt_for_range_impl(
    w: &mut W,
    range: &Ref<E>,
    iterator: &ArcStr,
    ty: &str,
    short_type: &str,
    body: &W,
    ctx: &Context,
    d: &mut Decls,
) -> Result<()> {
    if let E::RANGE { start, step, stop, .. } = &**range {
        let iter_name = context_iterator_name(iterator, ctx)?;
        let start_var = temp_decl(ty, d)?;
        let step_var = temp_decl(ty, d)?;
        let stop_var = temp_decl(ty, d)?;
        let mut pre = W::buffer();
        let start_value = dae_exp(start, ctx, &mut pre, d)?;
        let step_value: Str = if let Some(eo) = step {
            dae_exp(eo, ctx, &mut pre, d)?.into()
        } else {
            "1".into()
        };
        let stop_value = dae_exp(stop, ctx, &mut pre, d)?;
        let eqnsindx = if let Context::FUNCTION_CONTEXT { .. } = ctx {
            ""
        } else {
            "equationIndexes, "
        };
        let addional_func_name = if let Context::FUNCTION_CONTEXT { .. } = ctx {
            ""
        } else {
            "_withEquationIndexes"
        };
        let step_check = match &*step_value {
            "1" | "((modelica_integer) 1)" | "((modelica_integer) -1)" => W::buffer(),
            _ => {
                txt!(
                    "if(!", &step_var, ") {\n"
                    "  omc_assert", addional_func_name, "(threadData, omc_dummyFileInfo, ", eqnsindx,
                    "\"assertion range step != 0 failed\");\n"
                    "  ", @error_check(ctx), "} else "
                )
            }
        };
        wr!(w;
            &pre, SNL,
            &start_var, " = ", &start_value, "; ", &step_var, " = ", &step_value, "; ", &stop_var, " = ",
            &stop_value, ";\n",
            &step_check, "if(!(((", &step_var, " > 0) && (", &start_var, " > ", &stop_var, ")) || ((", &step_var,
            " < 0) && (", &start_var, " < ", &stop_var, "))))\n"
            "{\n",
            in 2 {
                ty, " ", &iter_name, ";\n"
                "for(", &iter_name, " = ", &start_value, "; in_range_", short_type, "(", &iter_name, ", ",
                &start_var, ", ", &stop_var, "); ", &iter_name, " += ", &step_var, ")\n"
                "{\n",
                in 2 { body, SNL },
                "}\n"
            },
            "}"
        );
    }
    Ok(())
}

pub(crate) fn alg_stmt_for_generic(w: &mut W, stmt: &Ref<S>, ctx: &Context, d: &mut Decls) -> Result<()> {
    if let S::STMT_FOR {
        type_,
        iterIsArray,
        statementLst,
        range,
        iter,
        ..
    } = &**stmt
    {
        let s = exp_type(type_, *iterIsArray)?;
        let iter_type: Str = match &*s {
            "modelica_string" | "modelica_fnptr" => "modelica_metatype".into(),
            _ => s,
        };
        let array_type = exp_type_array(type_)?;
        let tvar = if iter_type == "modelica_metatype" {
            temp_decl("modelica_metatype", d)?
        } else {
            temp_decl("int", d)?
        };
        let stmt_str = text(|w| w.try_lines(statementLst.iter(), |w, stmt| alg_statement(w, stmt, ctx, d)))?;
        alg_stmt_for_generic_impl(
            w,
            range,
            iter,
            &iter_type,
            &array_type,
            *iterIsArray,
            &stmt_str,
            &tvar,
            ctx,
            d,
        )?;
    }
    Ok(())
}

pub(crate) fn alg_stmt_for_generic_impl(
    w: &mut W,
    exp: &Ref<E>,
    iterator: &ArcStr,
    ty: &str,
    array_type: &str,
    iter_is_array: bool,
    body: &W,
    tvar: &str,
    ctx: &Context,
    d: &mut Decls,
) -> Result<()> {
    let iter_name = context_iterator_name(iterator, ctx)?;
    let ivar = temp_decl(ty, d)?;
    let mut pre = W::buffer();
    let evar = dae_exp(exp, ctx, &mut pre, d)?;
    let stmt_stuff = if iter_is_array {
        cat!("simple_index_alloc_", ty, "1(&", &evar, ", ", tvar, ", &", &ivar, ");")
    } else {
        cat!(&iter_name, " = ", array_type, "_get1(", &evar, ", 1, ", tvar, ");")
    };
    wr!(w;
        &pre, SNL,
        "{\n",
        in 2 {
            ty, " ", &iter_name, ";\n"
            "for(", tvar, " = 1; ", tvar, " <= size_of_dimension_base_array(", &evar, ", 1); ++", tvar, ")\n"
            "{\n",
            in 2 {
                &stmt_stuff, SNL,
                body, SNL
            },
            "}\n"
        },
        "}"
    );
    Ok(())
}

pub(crate) fn alg_stmt_while(w: &mut W, stmt: &Ref<S>, ctx: &Context, d: &mut Decls) -> Result<()> {
    if let S::STMT_WHILE { exp, statementLst, .. } = &**stmt {
        let mut pre = W::buffer();
        let var = dae_exp(exp, ctx, &mut pre, d)?;
        wr!(w; "while(1)\n" "{\n");
        w.try_indent(2, |w| {
            wr!(w; &pre, SNL, "if(!", &var, ") break;\n");
            w.try_lines(statementLst.iter(), |w, stmt| alg_statement(w, stmt, ctx, d))?;
            w.soft_nl();
            Ok(())
        })?;
        w.lit("}");
    }
    Ok(())
}

pub(crate) fn alg_stmt_assert(w: &mut W, stmt: &Ref<S>, ctx: &Context, d: &mut Decls) -> Result<()> {
    if let S::STMT_ASSERT {
        source,
        cond,
        msg,
        level,
    } = &**stmt
    {
        assert_common(w, cond, &L::fill(msg.clone(), 1), level, ctx, d, &source.info)?;
    }
    Ok(())
}

pub(crate) fn alg_stmt_terminate(w: &mut W, stmt: &Ref<S>, ctx: &Context, d: &mut Decls) -> Result<()> {
    if let S::STMT_TERMINATE { msg, source } = &**stmt {
        let mut pre = W::buffer();
        let msg_var = dae_exp(msg, ctx, &mut pre, d)?;
        wr!(w;
            &pre, SNL,
            "{\n",
            in 2 {
                "FILE_INFO info = {", info_args(&ElementSource::getElementSourceFileInfo(source.clone()))?, "};\n"
                "omc_terminate(info, \"%s\", omc_string_data(", &msg_var, "));\n"
            },
            "}"
        );
    }
    Ok(())
}

pub(crate) fn alg_stmt_noretcall(w: &mut W, stmt: &Ref<S>, ctx: &Context, d: &mut Decls) -> Result<()> {
    if let S::STMT_NORETCALL { exp, .. } = &**stmt {
        let mut pre = W::buffer();
        let exp_part = dae_exp(exp, ctx, &mut pre, d)?;
        wr!(w;
            &pre, SNL,
            when (!Util::isCIdentifier(ArcStr::from(&*exp_part))) { &exp_part, ";" }
        );
    }
    Ok(())
}

pub(crate) fn alg_stmt_when(w: &mut W, when: &Ref<S>, ctx: &Context, d: &mut Decls) -> Result<()> {
    let mut sub = W::buffer();
    match ctx {
        Context::DAE_MODE_CONTEXT { .. } | Context::SIMULATION_CONTEXT { .. } => {
            if let S::STMT_WHEN {
                conditions,
                statementLst,
                elseWhen,
                ..
            } = &**when
            {
                let if_conditions: Str = if conditions.is_empty() {
                    "0".into()
                } else {
                    join(conditions.iter(), " || ", |e| {
                        let cond = dae_exp(&Expression::crefExp(e.clone())?, ctx, &mut sub, d)?;
                        let cond_pre = dae_exp(&Expression::crefExp(CR::crefPrefixPre(e.clone()))?, ctx, &mut sub, d)?;
                        Ok(cat!("(", &cond, " && !", &cond_pre, " /* edge */)"))
                    })?
                    .into()
                };
                let statements = text(|w| alg_statements_when_body(w, statementLst, ctx, d))?;
                let else_clause = text(|w| alg_statement_when_else(w, elseWhen, ctx, d))?;
                wr!(w;
                    "if(data->simulationInfo->discreteCall == 1)\n"
                    "{\n",
                    in 2 {
                        "if(", &if_conditions, ")\n"
                        "{\n",
                        in 2 { &statements, SNL },
                        "}\n",
                        &else_clause, SNL
                    },
                    "}"
                );
            }
        }
        _ => {}
    }
    Ok(())
}

pub(crate) fn alg_statements_when_body(
    w: &mut W,
    statements: &List<Ref<S>>,
    ctx: &Context,
    d: &mut Decls,
) -> Result<()> {
    if let Context::SIMULATION_CONTEXT { .. } = ctx {
        w.try_lines(statements.iter(), |w, stmt| {
            alg_statement(w, stmt, &SimCodeFunction::contextSimulationWhenBody(), d)
        })?;
    } else {
        w.try_lines(statements.iter(), |w, stmt| alg_statement(w, stmt, ctx, d))?;
    }
    Ok(())
}

pub(crate) fn alg_statement_when_else(w: &mut W, stmt: &Option<Ref<S>>, ctx: &Context, d: &mut Decls) -> Result<()> {
    let mut sub = W::buffer();
    if let Some(x) = stmt
        && let S::STMT_WHEN {
            conditions,
            statementLst,
            elseWhen,
            ..
        } = &**x
    {
        let else_conditions: Str = if conditions.is_empty() {
            "0".into()
        } else {
            join(conditions.iter(), " || ", |e| {
                let cond = dae_exp(&Expression::crefExp(e.clone())?, ctx, &mut sub, d)?;
                let cond_pre = dae_exp(&Expression::crefExp(CR::crefPrefixPre(e.clone()))?, ctx, &mut sub, d)?;
                Ok(cat!("(", &cond, " && !", &cond_pre, " /* edge */)"))
            })?
            .into()
        };
        let statements = text(|w| {
            w.try_lines(statementLst.iter(), |w, stmt| {
                alg_statement(w, stmt, &SimCodeFunction::contextSimulationWhenBody(), d)
            })
        })?;
        let els = text(|w| alg_statement_when_else(w, elseWhen, ctx, d))?;
        wr!(w;
            "else if(", &else_conditions, ")\n"
            "{\n",
            in 2 { &statements, SNL },
            "}\n",
            &els
        );
    }
    Ok(())
}

pub(crate) fn alg_stmt_reinit(w: &mut W, stmt: &Ref<S>, ctx: &Context, d: &mut Decls) -> Result<()> {
    if let S::STMT_REINIT { var, value, .. } = &**stmt {
        let mut pre = W::buffer();
        let exp_part1 = dae_exp(var, ctx, &mut pre, d)?;
        let exp_part2 = dae_exp(value, ctx, &mut pre, d)?;
        wr!(w;
            &pre, SNL,
            &exp_part1, " = ", &exp_part2, ";\n"
            "infoStreamPrint(OMC_LOG_EVENTS, 0, \"reinit ", &exp_part1, " = %f\", ", &exp_part1, ");\n"
            "data->simulationInfo->needToIterate = 1;"
        );
    }
    Ok(())
}

pub(crate) fn else_expr(w: &mut W, els: &Ref<DAE::Else>, ctx: &Context, d: &mut Decls) -> Result<()> {
    match &**els {
        DAE::Else::NOELSE { .. } => {}
        DAE::Else::ELSEIF {
            exp,
            statementLst,
            else_: els,
        } => {
            let mut pre = W::buffer();
            let cond_exp = dae_exp(exp, ctx, &mut pre, d)?;
            wr!(w; "else\n" "{\n");
            w.try_indent(2, |w| {
                wr!(w; &pre, SNL, "if(", &cond_exp, ")\n" "{\n");
                w.try_indent(2, |w| {
                    w.try_lines(statementLst.iter(), |w, stmt| alg_statement(w, stmt, ctx, d))?;
                    w.soft_nl();
                    Ok(())
                })?;
                wr!(w; "}\n", @else_expr(els, ctx, d), SNL);
                Ok(())
            })?;
            w.lit("}");
        }
        DAE::Else::ELSE { statementLst } => {
            wr!(w; "else\n" "{\n");
            w.try_indent(2, |w| {
                w.try_lines(statementLst.iter(), |w, stmt| alg_statement(w, stmt, ctx, d))?;
                w.soft_nl();
                Ok(())
            })?;
            w.lit("}");
        }
    }
    Ok(())
}
