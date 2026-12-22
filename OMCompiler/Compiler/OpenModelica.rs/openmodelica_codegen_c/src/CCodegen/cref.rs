//! Names of variables in the C code.

use super::prelude::*;

pub(crate) fn cref_c_comment(v: &Ref<SimVar>, v_name: &str) -> Result<Str> {
    if v.isProtected {
        if config_is(&Flags::OBFUSCATE, "none")? {
            Ok(U::escape_c_comments(v_name).into_owned().into())
        } else {
            Ok("OBFUSCATED".into())
        }
    } else if config_is(&Flags::OBFUSCATE, "full")? {
        Ok("OBFUSCATED".into())
    } else {
        Ok(U::escape_c_comments(v_name).into_owned().into())
    }
}

pub(crate) fn cref_c_comment_with_variability(v: &Ref<SimVar>) -> Result<String> {
    if v.isProtected {
        if config_is(&Flags::OBFUSCATE, "none")? {
            Ok(cat!(
                " /* ",
                U::escape_c_comments(&U::crefStrNoUnderscore(v.name.clone())?),
                " ",
                variability_string(&v.varKind)?,
                " */"
            ))
        } else {
            Ok(String::new())
        }
    } else if !config_is(&Flags::OBFUSCATE, "full")? {
        Ok(cat!(
            " /* ",
            U::escape_c_comments(&U::crefStrNoUnderscore(v.name.clone())?),
            " ",
            variability_string(&v.varKind)?,
            " */"
        ))
    } else {
        Ok(String::new())
    }
}

pub(crate) fn escape_single_quote_ident(ident: &str) -> Result<ArcStr> {
    Ok(ArcStr::from(&*ident.replace("\\'", "\\\\'").replace("'", "\\'")))
}

pub(crate) fn variability_string(var_kind: &VarKind) -> Result<Str> {
    match var_kind {
        VarKind::VARIABLE { .. } => Ok("variable".into()),
        VarKind::STATE {
            derName: None, index, ..
        } => Ok(cat!("STATE(", *index, ")").into()),
        VarKind::STATE {
            derName: Some(dcr),
            index,
            ..
        } => Ok(cat!("STATE(", *index, ",", U::crefStrNoUnderscore(dcr.clone())?, ")").into()),
        VarKind::STATE_DER { .. } => Ok("STATE_DER".into()),
        VarKind::DUMMY_DER { .. } => Ok("DUMMY_DER".into()),
        VarKind::DUMMY_STATE { .. } => Ok("DUMMY_STATE".into()),
        VarKind::CLOCKED_STATE { .. } => Ok("CLOCKED_STATE".into()),
        VarKind::DISCRETE { .. } => Ok("DISCRETE".into()),
        VarKind::PARAM { .. } => Ok("PARAM".into()),
        VarKind::CONST { .. } => Ok("CONST".into()),
        VarKind::EXTOBJ { fullClassName } => Ok(cat!("EXTOBJ: ", dot_path(fullClassName)).into()),
        VarKind::JAC_VAR { .. } => Ok("JACOBIAN_VAR".into()),
        VarKind::JAC_TMP_VAR { .. } => Ok("JACOBIAN_TMP_VAR".into()),
        VarKind::SEED_VAR { .. } => Ok("SEED_VAR".into()),
        VarKind::OPT_CONSTR { .. } => Ok("OPT_CONSTR".into()),
        VarKind::OPT_FCONSTR { .. } => Ok("OPT_FCONSTR".into()),
        VarKind::OPT_INPUT_WITH_DER { .. } => Ok("OPT_INPUT_WITH_DER".into()),
        VarKind::OPT_INPUT_DER { .. } => Ok("OPT_INPUT_DER".into()),
        VarKind::OPT_TGRID { .. } => Ok("OPT_TGRID".into()),
        VarKind::OPT_LOOP_INPUT { .. } => Ok("OPT_LOOP_INPUT".into()),
        VarKind::ALG_STATE { .. } => Ok("ALG_STATE".into()),
        VarKind::DAE_RESIDUAL_VAR { .. } => Ok("DAE_RESIDUAL_VAR".into()),
        VarKind::DAE_AUX_VAR { .. } => Ok("DAE_AUX_VAR".into()),
        VarKind::LOOP_ITERATION { .. } => Ok("LOOP_ITERATION".into()),
        VarKind::LOOP_SOLVED { .. } => Ok("LOOP_SOLVED".into()),
    }
}

pub(crate) fn ext_function_name(name: &str, language: &str) -> Result<String> {
    match language {
        "BUILTIN" | "C" => Ok(name.to_string()),
        "FORTRAN 77" => Ok(cat!(name, "_")),
        _ => error(&cat!("Unsupported external language: ", language)),
    }
}

/// A convenience function to use instead of context_cref when you are sure that your cref will
/// not generate any previous expression or does not need any auxilary variable decalrations. This
/// basically means that the cref is either a path (has no subscripts) or the subscripts are
/// simple expressions that can be generated inline.
pub(crate) fn context_cref_no_prev_exp(cr: &Ref<Cr>, ctx: &Context, aux_function: &mut W) -> Result<Str> {
    let mut pre = W::buffer();
    let mut var_decls = W::buffer();
    let mut var_frees = W::buffer();
    context_cref(
        cr,
        ctx,
        &mut pre,
        &mut Decls::new(&mut var_decls, &mut var_frees, aux_function),
        "",
    )
}

pub(crate) fn context_cref(cr: &Ref<Cr>, ctx: &Context, pre: &mut W, d: &mut Decls, sub: &str) -> Result<Str> {
    match ctx {
        Context::FUNCTION_CONTEXT { .. } => {
            let cur_pref = F::getCurrentCrefPrefix(ctx)?;
            function_context_cref(cr, ctx, &cur_pref, pre, d)
        }
        Context::JACOBIAN_CONTEXT { jacHT: Some(_), .. } => Ok(jac_crefs(cr, ctx, 0, sub)?.into()),
        _ => match &**cr {
            Cr::CREF_IDENT { ident, .. } if ident == "time" => cref(cr, sub),
            Cr::CREF_IDENT { ident, .. } if ident == "$DAE_CJ" => cref(cr, sub),
            Cr::CREF_QUAL { ident, .. } if ident == "$PRE" => cref(cr, sub),
            Cr::CREF_QUAL { ident, .. } if ident == "$START" => cref(cr, sub),
            _ => {
                // var_array_name_values has no buffer for the literal of a String constant.
                // cref2simvar cannot look up the names above.
                let simvar = U::cref2simvar(cr.clone(), &U::getSimCode()?)?;
                if let VarKind::CONST { .. } = &simvar.varKind
                    && let Some(x) = &simvar.initialValue
                    && let E::SCONST { string: str_ } = &**x
                {
                    Ok(string_const_literal(str_, d.aux)?.into())
                } else {
                    cref_of_simvar(cr, &simvar, sub)
                }
            }
        },
    }
}

/// A constant has no storage, so its value is inlined; here that value is an object with a
/// header, and immortal.
pub(crate) fn string_const_literal(str_: &ArcStr, aux_function: &mut W) -> Result<String> {
    let esc = Util::escapeModelicaStringToCString(str_.clone());
    let name = cat!("_OMC_SCONST", System::tmpTick());
    wr!(aux_function;
        "static const OMC_DEFSTRINGLIT(", &name, ",", System::unescapedStringLength(esc.clone()), ",\"", &esc,
        "\");\n"
    );
    Ok(cat!("OMC_REFSTRINGLIT(", &name, ")"))
}

/// Every identifier gets an underscore as prefix.
pub(crate) fn function_context_cref(
    cr: &Ref<Cr>,
    ctx: &Context,
    pref: &str,
    pre: &mut W,
    d: &mut Decls,
) -> Result<Str> {
    match &**cr {
        Cr::CREF_QUAL {
            identType,
            subscriptLst,
            ident,
            componentRef,
        } if let T::T_ARRAY { .. } = &**identType
            && !subscriptLst.is_empty() =>
        {
            let type_name = exp_type_short(identType)?;
            let dims_len_str = subscriptLst.len();
            let dims_values_str = join(subscriptLst.iter(), ", ", |sub| dae_subscript(sub, ctx, pre, d))?;
            let fullname = cat!(pref, "_", System::unquoteIdentifier(ident.clone()));
            let fullname_i = cat!(
                &type_name,
                "_array_get",
                array_get_suffix(identType, subscriptLst)?,
                "(",
                &fullname,
                ", ",
                dims_len_str,
                ", ",
                &dims_values_str,
                ")"
            );
            let newpref = cat!(&fullname_i, ".");
            function_context_cref(componentRef, ctx, &newpref, pre, d)
        }
        Cr::CREF_QUAL {
            identType,
            subscriptLst,
            ident,
            componentRef,
        } if let T::T_ARRAY { .. } = &**identType
            && subscriptLst.is_empty() =>
        {
            // Without subscripts the record array is one array per member, with the component as a
            // prefix.
            let fullname = cat!(pref, "_", System::unquoteIdentifier(ident.clone()));
            let newpref = cat!(&fullname, ".");
            function_context_cref(componentRef, ctx, &newpref, pre, d)
        }
        Cr::CREF_QUAL {
            ident, componentRef, ..
        } => {
            let fullname = cat!(pref, "_", System::unquoteIdentifier(ident.clone()));
            let newpref = cat!(&fullname, ".");
            function_context_cref(componentRef, ctx, &newpref, pre, d)
        }
        Cr::CREF_IDENT {
            identType,
            subscriptLst,
            ident,
        } if let T::T_ARRAY { .. } = &**identType
            && !subscriptLst.is_empty() =>
        {
            let type_name = exp_type_short(identType)?;
            let dims_len_str = subscriptLst.len();
            let dims_values_str = join(subscriptLst.iter(), ", ", |sub| dae_subscript(sub, ctx, pre, d))?;
            let fullname = cat!(pref, "_", System::unquoteIdentifier(ident.clone()));
            Ok(cat!(
                &type_name,
                "_array_get",
                array_get_suffix(identType, subscriptLst)?,
                "(",
                &fullname,
                ", ",
                dims_len_str,
                ", ",
                &dims_values_str,
                ")"
            )
            .into())
        }
        Cr::CREF_IDENT { ident, .. } => Ok(cat!(pref, "_", System::unquoteIdentifier(ident.clone())).into()),
        _ => Ok(error(&cat!(
            "functionContextCref got a cref it does not know how to handle ",
            U::crefStrNoUnderscore(cr.clone())?
        ))?
        .into()),
    }
}

/// The only difference between this and function_context_cref is that this will not prefix the
/// first ident with underscore.
pub(crate) fn function_context_cref_first_ident_no_underscore(
    cr: &Ref<Cr>,
    ctx: &Context,
    pref: &str,
    pre: &mut W,
    d: &mut Decls,
) -> Result<String> {
    match &**cr {
        Cr::CREF_QUAL {
            identType,
            subscriptLst,
            ident,
            componentRef,
        } if let T::T_ARRAY { .. } = &**identType
            && !subscriptLst.is_empty() =>
        {
            let type_name = exp_type_short(identType)?;
            let dims_len_str = subscriptLst.len();
            let dims_values_str = join(subscriptLst.iter(), ", ", |sub| dae_subscript(sub, ctx, pre, d))?;
            let fullname = cat!(pref, System::unquoteIdentifier(ident.clone()));
            let fullname_i = cat!(
                &type_name,
                "_array_get",
                array_get_suffix(identType, subscriptLst)?,
                "(",
                &fullname,
                ", ",
                dims_len_str,
                ", ",
                &dims_values_str,
                ")"
            );
            let newpref = cat!(&fullname_i, ".");
            Ok(function_context_cref(componentRef, ctx, &newpref, pre, d)?.into_owned())
        }
        Cr::CREF_QUAL {
            ident, componentRef, ..
        } => {
            let fullname = cat!(pref, System::unquoteIdentifier(ident.clone()));
            let newpref = cat!(&fullname, ".");
            Ok(function_context_cref(componentRef, ctx, &newpref, pre, d)?.into_owned())
        }
        Cr::CREF_IDENT {
            identType,
            subscriptLst,
            ident,
        } if let T::T_ARRAY { .. } = &**identType
            && !subscriptLst.is_empty() =>
        {
            let type_name = exp_type_short(identType)?;
            let dims_len_str = subscriptLst.len();
            let dims_values_str = join(subscriptLst.iter(), ", ", |sub| dae_subscript(sub, ctx, pre, d))?;
            let fullname = cat!(pref, System::unquoteIdentifier(ident.clone()));
            Ok(cat!(
                &type_name,
                "_array_get",
                array_get_suffix(identType, subscriptLst)?,
                "(",
                &fullname,
                ", ",
                dims_len_str,
                ", ",
                &dims_values_str,
                ")"
            ))
        }
        Cr::CREF_IDENT { ident, .. } => Ok(cat!(pref, System::unquoteIdentifier(ident.clone()))),
        _ => error(&cat!(
            "crefNonSimVar got a cref it does not know how to handle ",
            U::crefStrNoUnderscore(cr.clone())?
        )),
    }
}

pub(crate) fn context_cref_old(cr: &Ref<Cr>, ctx: &Context, aux_function: &mut W, ix: i32) -> Result<String> {
    match ctx {
        Context::FUNCTION_CONTEXT { .. } => {
            if let Cr::CREF_QUAL {
                identType,
                ident,
                componentRef,
                ..
            } = &**cr
                && let T::T_ARRAY { ty, .. } = &**identType
                && let T::T_COMPLEX {
                    complexClassType: record_state,
                    ..
                } = &**ty
            {
                let mut pre = W::buffer();
                let mut var_decls = W::buffer();
                let mut var_frees = W::buffer();
                let rec_name = underscore_path(&ClassInfUtil::getStateName(record_state));
                temp_decl(
                    &cat!(&rec_name, "*"),
                    &mut Decls::new(&mut var_decls, &mut var_frees, aux_function),
                )?;
                let dims_len_str = CRB::crefSubs(cr)?.len();
                let dims_values_str = join(CRB::crefSubs(cr)?.iter(), ", ", |it| {
                    if let Sub::INDEX { exp } = &**it {
                        dae_subscript_exp(
                            exp,
                            ctx,
                            &mut pre,
                            &mut Decls::new(&mut var_decls, &mut var_frees, aux_function),
                        )
                    } else {
                        Ok(String::new())
                    }
                })?;
                Ok(cat!(
                    &rec_name,
                    "_array_get(_",
                    ident,
                    ", ",
                    dims_len_str,
                    ", ",
                    &dims_values_str,
                    ")->",
                    context_cref_no_prev_exp(componentRef, ctx, aux_function)?
                ))
            } else {
                Ok(cat!("_", System::unquoteIdentifier(ArcStr::from(&*U::cref_str(cr)?))))
            }
        }
        Context::JACOBIAN_CONTEXT { jacHT: Some(_), .. } => jac_crefs(cr, ctx, ix, ""),
        _ => Ok(cref_old(cr, ix)?.into_owned()),
    }
}

/// True if the subscripted cr is a variable of the Jacobian on its own, not an element of an
/// array variable.
pub(crate) fn is_jacobian_element_var(cr: &Ref<Cr>, ctx: &Context) -> Result<bool> {
    if let Context::JACOBIAN_CONTEXT { jacHT: Some(jacHT), .. } = ctx {
        Ok(matches!(&U::simVarExactFromHT(cr.clone(), jacHT)?, Some(_)))
    } else {
        Ok(false)
    }
}

/// The position of a Jacobian variable in its seed, tmp or result array, an expression of the
/// structural parameters if a variable before it has a size only known at runtime (resizable
/// arrays), see jacobianIndexExp.
pub(crate) fn jacobian_var_index(var: &Ref<SimVar>, ctx: &Context) -> Result<String> {
    if let Context::JACOBIAN_CONTEXT { jacHT: Some(jacHT), .. } = ctx {
        let jacobian_index_exp = U::jacobianIndexExp(var, jacHT.clone())?;
        if let E::ICONST { integer } = &*jacobian_index_exp {
            Ok(istr(*integer))
        } else {
            let mut pre = W::buffer();
            let mut l = Locals::default();
            Ok(cat!(
                "(",
                dae_exp(
                    &jacobian_index_exp,
                    &SimCodeFunction::contextOther(),
                    &mut pre,
                    &mut l.d()
                )?,
                ")"
            ))
        }
    } else {
        Ok(String::new())
    }
}

/// The column or row of a variable in the resizable sparsity pattern functions. The tmp variables
/// are the virtual variables of algebraic loops, they come after the real columns and rows, see
/// resolveLoopPairs.
pub(crate) fn jacobian_var_offset(var: &Ref<SimVar>, ctx: &Context) -> Result<String> {
    if let VarKind::JAC_TMP_VAR { .. } = &var.varKind {
        Ok(cat!("(_jac_vbase + ", jacobian_var_position(var, ctx)?, ")"))
    } else {
        jacobian_var_position(var, ctx)
    }
}

/// jacobian_var_index for the resizable sparsity pattern functions: runtime positions are read
/// from the arrays of jacobian_offset_decls, spelling out the sum for every entry makes the code
/// quadratic in the number of arrays.
pub(crate) fn jacobian_var_position(var: &Ref<SimVar>, ctx: &Context) -> Result<String> {
    if let Context::JACOBIAN_CONTEXT { jacHT: Some(jacHT), .. } = ctx {
        if let E::ICONST { integer } = &*U::jacobianIndexExp(var, jacHT.clone())? {
            Ok(istr(*integer))
        } else {
            match &var.varKind {
                VarKind::SEED_VAR { .. } => Ok(cat!("_jac_off_seed[", var.index, "]")),
                VarKind::JAC_VAR { .. } => Ok(cat!("_jac_off_res[", var.index, "]")),
                VarKind::JAC_TMP_VAR { .. } => Ok(cat!("_jac_off_tmp[", var.index, "]")),
                _ => jacobian_var_index(var, ctx),
            }
        }
    } else {
        jacobian_var_index(var, ctx)
    }
}

/// Allocates and fills the offset arrays used by jacobian_var_offset.
pub(crate) fn jacobian_offset_decls(w: &mut W, ctx: &Context) -> Result<()> {
    if let Context::JACOBIAN_CONTEXT { jacHT: Some(jacHT), .. } = ctx {
        wr!(w;
            @jacobian_offset_decl(&U::jacobianOffsetVars(jacHT, &literal!("seed"))?, "seed"), SNL,
            @jacobian_offset_decl(&U::jacobianOffsetVars(jacHT, &literal!("res"))?, "res"), SNL,
            @jacobian_offset_decl(&U::jacobianOffsetVars(jacHT, &literal!("tmp"))?, "tmp")
        );
    }
    Ok(())
}

pub(crate) fn jacobian_offset_decl(w: &mut W, vars: &List<Ref<SimVar>>, kind: &str) -> Result<()> {
    if !vars.is_empty() {
        let mut pre = W::buffer();
        let mut l = Locals::default();
        let assigns = text(|w| {
            w.try_lines(vars.iter(), |w, v| {
                wr!(w;
                    "_jac_off_", kind, "[", v.index, "] = _jac_acc; _jac_acc += ",
                    dae_exp(&U::simVarSizeExp(v)?, &SimCodeFunction::contextOther(), &mut pre, &mut l.d())?, ";"
                );
                Ok(())
            })
        })?;
        wr!(w;
            "modelica_integer* _jac_off_", kind, " = (modelica_integer*) malloc(", U::jacobianOffsetSize(vars),
            " * sizeof(modelica_integer));\n"
            "{\n"
            "  modelica_integer _jac_acc = 0;\n",
            in 2 {
                &l.vars, SNL,
                &l.aux, SNL,
                &pre, SNL,
                &assigns, SNL,
                &l.frees, SNL
            },
            "}"
        );
    }
    Ok(())
}

pub(crate) fn jacobian_offset_frees(w: &mut W, ctx: &Context) -> Result<()> {
    if let Context::JACOBIAN_CONTEXT { jacHT: Some(jacHT), .. } = ctx {
        let seed = if U::jacobianOffsetVars(jacHT, &literal!("seed"))?.is_empty() {
            ""
        } else {
            "free(_jac_off_seed);"
        };
        let res = if U::jacobianOffsetVars(jacHT, &literal!("res"))?.is_empty() {
            ""
        } else {
            "free(_jac_off_res);"
        };
        let tmp = if U::jacobianOffsetVars(jacHT, &literal!("tmp"))?.is_empty() {
            ""
        } else {
            "free(_jac_off_tmp);"
        };
        wr!(w; seed, SNL, res, SNL, tmp);
    }
    Ok(())
}

pub(crate) fn jac_crefs(cr: &Ref<Cr>, ctx: &Context, ix: i32, sub: &str) -> Result<String> {
    if let Context::JACOBIAN_CONTEXT {
        name: jac_name,
        jacHT: Some(jacHT),
    } = ctx
    {
        let result_field = if jac_name == "ADJ" {
            "resultVarsAdj"
        } else {
            "resultVars"
        };
        let tmp_field = if jac_name == "ADJ" { "tmpVarsAdj" } else { "tmpVars" };
        let seed_field = if jac_name == "ADJ" { "seedVarsAdj" } else { "seedVars" };
        let sim_var_from_ht = U::simVarFromHT(cr.clone(), jacHT)?;
        if let VarKind::JAC_VAR { .. } = &sim_var_from_ht.varKind {
            if sub.is_empty() {
                Ok(cat!(
                    "jacobian->",
                    result_field,
                    "[",
                    jacobian_var_index(&sim_var_from_ht, ctx)?,
                    "]",
                    cref_c_comment_with_variability(&sim_var_from_ht)?
                ))
            } else {
                Ok(cat!(
                    "(&(jacobian->",
                    result_field,
                    "[",
                    jacobian_var_index(&sim_var_from_ht, ctx)?,
                    "]))",
                    sub,
                    cref_c_comment_with_variability(&sim_var_from_ht)?
                ))
            }
        } else if let VarKind::JAC_TMP_VAR { .. } = &sim_var_from_ht.varKind {
            if sub.is_empty() {
                Ok(cat!(
                    "jacobian->",
                    tmp_field,
                    "[",
                    jacobian_var_index(&sim_var_from_ht, ctx)?,
                    "]",
                    cref_c_comment_with_variability(&sim_var_from_ht)?
                ))
            } else {
                Ok(cat!(
                    "(&(jacobian->",
                    tmp_field,
                    "[",
                    jacobian_var_index(&sim_var_from_ht, ctx)?,
                    "]))",
                    sub,
                    cref_c_comment_with_variability(&sim_var_from_ht)?
                ))
            }
        } else if let VarKind::SEED_VAR { .. } = &sim_var_from_ht.varKind {
            if sub.is_empty() {
                Ok(cat!(
                    "jacobian->",
                    seed_field,
                    "[",
                    jacobian_var_index(&sim_var_from_ht, ctx)?,
                    "]",
                    cref_c_comment_with_variability(&sim_var_from_ht)?
                ))
            } else {
                Ok(cat!(
                    "(&(jacobian->",
                    seed_field,
                    "[",
                    jacobian_var_index(&sim_var_from_ht, ctx)?,
                    "]))",
                    sub,
                    cref_c_comment_with_variability(&sim_var_from_ht)?
                ))
            }
        } else if sim_var_from_ht.index == -2 {
            if sub.is_empty() && U::isJacobianColumnCref(cr) {
                Ok("0.0".to_string())
            } else {
                // A seed with subscripts that is not in the table, e.g. of another Jacobian or
                // with a dynamic subscript: its array has the index, and sub selects the element.
                let sim_var_from_ht = U::simVarFromHT(CR::crefStripSubs(cr)?, jacHT)?;
                if let VarKind::SEED_VAR { .. } = &sim_var_from_ht.varKind {
                    if sub.is_empty() {
                        Ok(cat!(
                            "jacobian->",
                            seed_field,
                            "[",
                            jacobian_var_index(&sim_var_from_ht, ctx)?,
                            "]",
                            cref_c_comment_with_variability(&sim_var_from_ht)?
                        ))
                    } else {
                        Ok(cat!(
                            "(&(jacobian->",
                            seed_field,
                            "[",
                            jacobian_var_index(&sim_var_from_ht, ctx)?,
                            "]))",
                            sub,
                            cref_c_comment_with_variability(&sim_var_from_ht)?
                        ))
                    }
                } else {
                    let sim_var_from_ht =
                        U::simVarFromHT(CR::crefRenameSeedRoot(CR::crefStripSubs(cr)?, jac_name), jacHT)?;
                    if let VarKind::SEED_VAR { .. } = &sim_var_from_ht.varKind {
                        if sub.is_empty() {
                            Ok(cat!(
                                "jacobian->",
                                seed_field,
                                "[",
                                jacobian_var_index(&sim_var_from_ht, ctx)?,
                                "]",
                                cref_c_comment_with_variability(&sim_var_from_ht)?
                            ))
                        } else {
                            Ok(cat!(
                                "(&(jacobian->",
                                seed_field,
                                "[",
                                jacobian_var_index(&sim_var_from_ht, ctx)?,
                                "]))",
                                sub,
                                cref_c_comment_with_variability(&sim_var_from_ht)?
                            ))
                        }
                    } else {
                        Ok(cref_old_sub(cr, ix, sub)?.into_owned())
                    }
                }
            }
        } else {
            Ok(String::new())
        }
    } else {
        Ok(String::new())
    }
}

pub(crate) fn context_cref_is_pre(cr: &Ref<Cr>, ctx: &Context, aux_function: &mut W, is_pre: bool) -> Result<Str> {
    if is_pre {
        cref_pre(cr)
    } else {
        context_cref_no_prev_exp(cr, ctx, aux_function)
    }
}

pub(crate) fn context_iterator_name(name: &ArcStr, ctx: &Context) -> Result<String> {
    if let Context::FUNCTION_CONTEXT { .. } = ctx {
        Ok(cat!("_", System::unquoteIdentifier(name.clone())))
    } else {
        Ok(System::unquoteIdentifier(name.clone()).to_string())
    }
}

pub(crate) fn cref(cr: &Ref<Cr>, sub: &str) -> Result<Str> {
    match &**cr {
        Cr::CREF_IDENT { ident, .. } if ident == "xloc" => Ok(U::cref_str(cr)?.into()),
        Cr::CREF_IDENT { ident, .. } if ident == "time" => Ok("data->localData[0]->timeValue".into()),
        Cr::CREF_IDENT { ident, .. } if ident == "__HOM_LAMBDA" => Ok("data->simulationInfo->lambda".into()),
        Cr::WILD { .. } => Ok("".into()),
        _ => cref_to_c_str(cr, 0, false, false, sub),
    }
}

/// `cref` for a cref whose variable is known.
fn cref_of_simvar(cr: &Ref<Cr>, simvar: &Ref<SimVar>, sub: &str) -> Result<Str> {
    match &**cr {
        Cr::CREF_IDENT { ident, .. } if ident == "xloc" || ident == "__HOM_LAMBDA" => cref(cr, sub),
        Cr::WILD { .. } => cref(cr, sub),
        _ => cref_to_c_str_of(cr, Some(simvar), 0, false, false, sub),
    }
}

pub(crate) fn cref_old(cr: &Ref<Cr>, ix: i32) -> Result<Str> {
    cref_old_sub(cr, ix, "")
}

/// cref_old for a cref whose subscripts the caller already peeled off into &sub.
pub(crate) fn cref_old_sub(cr: &Ref<Cr>, ix: i32, sub: &str) -> Result<Str> {
    match &**cr {
        Cr::CREF_IDENT { ident, .. } if ident == "xloc" => Ok(U::cref_str(cr)?.into()),
        Cr::CREF_IDENT { ident, .. } if ident == "time" => Ok(cat!("data->localData[", ix, "]->timeValue").into()),
        Cr::CREF_IDENT { ident, .. } if ident == "__HOM_LAMBDA" => Ok("data->simulationInfo->lambda".into()),
        Cr::WILD { .. } => Ok("".into()),
        _ => cref_to_c_str(cr, ix, false, false, sub),
    }
}

pub(crate) fn cref_pre(cr: &Ref<Cr>) -> Result<Str> {
    if let Cr::CREF_IDENT { ident, .. } = &**cr
        && ident == "time"
    {
        Ok("data->localData[0]->timeValueOld".into())
    } else {
        cref_to_c_str(cr, 0, true, false, "")
    }
}

/// A cref in simulation context that is no SimVar, e.g. a temporary record that the assignment of
/// a record is expanded with.
pub(crate) fn cref_non_sim_var(cr: &Ref<Cr>) -> Result<String> {
    let mut pre = W::buffer();
    let mut l = Locals::default();
    function_context_cref_first_ident_no_underscore(cr, &SimCodeFunction::contextFunction(), "", &mut pre, &mut l.d())
}

pub(crate) fn cref_to_c_str(cr: &Ref<Cr>, ix: i32, is_pre: bool, is_start: bool, sub: &str) -> Result<Str> {
    cref_to_c_str_of(cr, None, ix, is_pre, is_start, sub)
}

/// `simvar` is the variable of `cr` if the caller has it.
fn cref_to_c_str_of(
    cr: &Ref<Cr>,
    simvar: Option<&Ref<SimVar>>,
    ix: i32,
    is_pre: bool,
    is_start: bool,
    sub: &str,
) -> Result<Str> {
    match &**cr {
        Cr::CREF_IDENT { ident, .. } if ident == "time" => Ok("data->localData[0]->timeValue".into()),
        Cr::CREF_IDENT { ident, .. } if ident == "$DAE_CJ" => Ok("jacobian->dae_cj".into()),
        Cr::CREF_QUAL {
            ident,
            subscriptLst,
            componentRef,
            ..
        } if ident == "$PRE" && subscriptLst.is_empty() => {
            if is_pre {
                Ok(error(&cat!(
                    "Got $PRE for something that is already pre: ",
                    U::crefStrNoUnderscore(cr.clone())?
                ))?
                .into())
            } else {
                cref_to_c_str(componentRef, ix, true, is_start, sub)
            }
        }
        Cr::CREF_QUAL {
            ident, componentRef, ..
        } if ident == "$START" => cref_to_c_str(componentRef, ix, is_pre, true, sub),
        _ => {
            if config_bool(&Flags::NEW_BACKEND)?
                && !config_bool(&Flags::SIM_CODE_SCALARIZE)?
                && CR::crefIsScalarWithAllConstSubs(cr)
                && sub.is_empty()
                && !CRB::crefSubs(&CR::crefArrayGetFirstCref(cr)?)?.is_empty()
                && CRB::crefDims(cr)?.len() == CRB::crefSubs(&CR::crefArrayGetFirstCref(cr)?)?.len()
            {
                // Without scalarization cref2simvar gives the array of an element, so the offset
                // is added.
                let mut pre = W::buffer();
                let mut l = Locals::default();
                let elem_sub = index_subs(
                    &CRB::crefDims(cr)?,
                    &CRB::crefSubs(&CR::crefArrayGetFirstCref(cr)?)?,
                    &SimCodeFunction::contextOther(),
                    &mut pre,
                    &mut l.d(),
                )?;
                cref_to_c_str(&CR::crefStripSubs(cr)?, ix, is_pre, is_start, &elem_sub)
            } else {
                let simvar = match simvar {
                    Some(simvar) => simvar.clone(),
                    None => U::cref2simvar(cr.clone(), &U::getSimCode()?)?,
                };
                if let AliasVariable::ALIAS { varName } = &simvar.aliasvar {
                    cref_to_c_str(varName, ix, is_pre, is_start, sub)
                } else if let AliasVariable::NEGATEDALIAS { varName } = &simvar.aliasvar
                    && let T::T_BOOL { .. } = &*simvar.type_
                {
                    Ok(cat!("!(", cref_to_c_str(varName, ix, is_pre, is_start, sub)?, ")").into())
                } else if let AliasVariable::NEGATEDALIAS { varName } = &simvar.aliasvar {
                    Ok(cat!("-(", cref_to_c_str(varName, ix, is_pre, is_start, sub)?, ")").into())
                } else if let VarKind::JAC_VAR { .. } = &simvar.varKind {
                    let field = if let Some(x) = &simvar.matrixName
                        && x == "ADJ"
                    {
                        "resultVarsAdj"
                    } else {
                        "resultVars"
                    };
                    Ok(cat!(
                        "(",
                        if sub.is_empty() { "" } else { "&" },
                        "parentJacobian->",
                        field,
                        "[",
                        simvar.index,
                        "])",
                        sub,
                        cref_c_comment_with_variability(&simvar)?
                    )
                    .into())
                } else if let VarKind::JAC_TMP_VAR { .. } = &simvar.varKind {
                    let field = if let Some(x) = &simvar.matrixName
                        && x == "ADJ"
                    {
                        "tmpVarsAdj"
                    } else {
                        "tmpVars"
                    };
                    Ok(cat!(
                        "(",
                        if sub.is_empty() { "" } else { "&" },
                        "parentJacobian->",
                        field,
                        "[",
                        simvar.index,
                        "])",
                        sub,
                        cref_c_comment_with_variability(&simvar)?
                    )
                    .into())
                } else if let VarKind::SEED_VAR { .. } = &simvar.varKind {
                    let field = if let Some(x) = &simvar.matrixName
                        && x == "ADJ"
                    {
                        "seedVarsAdj"
                    } else {
                        "seedVars"
                    };
                    Ok(cat!(
                        "(",
                        if sub.is_empty() { "" } else { "&" },
                        "parentJacobian->",
                        field,
                        "[",
                        simvar.index,
                        "])",
                        sub,
                        cref_c_comment_with_variability(&simvar)?
                    )
                    .into())
                } else if let VarKind::DAE_RESIDUAL_VAR { .. } = &simvar.varKind {
                    Ok(cat!(
                        "(",
                        if sub.is_empty() { "" } else { "&" },
                        "data->simulationInfo->daeModeData->residualVars[",
                        simvar.index,
                        "])",
                        sub,
                        cref_c_comment_with_variability(&simvar)?
                    )
                    .into())
                } else if let VarKind::DAE_AUX_VAR { .. } = &simvar.varKind {
                    Ok(cat!(
                        "(",
                        if sub.is_empty() { "" } else { "&" },
                        "data->simulationInfo->daeModeData->auxiliaryVars[",
                        simvar.index,
                        "])",
                        sub,
                        cref_c_comment_with_variability(&simvar)?
                    )
                    .into())
                } else if simvar.index == -2 {
                    let s = if is_pre {
                        cref_non_sim_var(&CR::crefPrefixPre(cr.clone()))?
                    } else {
                        cref_non_sim_var(cr)?
                    };
                    if ix == 0 {
                        Ok(s.into())
                    } else {
                        Ok(cat!("_", &s, "(", ix, ")").into())
                    }
                } else if simvar.index == -1 {
                    Ok(error(&cat!(
                        "crefToCStr got index=-1 for ",
                        variability_string(&simvar.varKind)?,
                        " ",
                        U::crefStrNoUnderscore(simvar.name.clone())?
                    ))?
                    .into())
                } else {
                    Ok(var_array_name_values(&simvar, ix, is_pre, is_start, sub)?.into())
                }
            }
        }
    }
}

pub(crate) fn cref_to_index(cr: &Ref<Cr>) -> Result<i32> {
    let simvar = U::cref2simvar(cr.clone(), &U::getSimCode()?)?;
    Ok(simvar.index)
}

pub(crate) fn context_array_cref(cr: &Ref<Cr>, ctx: &Context) -> Result<Str> {
    if let Context::FUNCTION_CONTEXT { .. } = ctx {
        Ok(cat!("_", array_cref_str(cr)?).into())
    } else {
        cref_to_c_str(cr, 0, false, false, "")
    }
}

pub(crate) fn array_cref_str(cr: &Ref<Cr>) -> Result<String> {
    match &**cr {
        Cr::CREF_IDENT { ident, .. } => Ok(System::unquoteIdentifier(ident.clone()).to_string()),
        Cr::CREF_QUAL {
            ident, componentRef, ..
        } => Ok(cat!(
            System::unquoteIdentifier(ident.clone()),
            "._",
            array_cref_str(componentRef)?
        )),
        _ => Ok("CREF_NOT_IDENT_OR_QUAL".to_string()),
    }
}

pub(crate) fn cref_function_name(cr: &Ref<Cr>) -> Result<String> {
    match &**cr {
        Cr::CREF_IDENT { ident, .. } => Ok(System::unquoteIdentifier(ident.clone()).replace("_", "__")),
        Cr::CREF_QUAL {
            ident, componentRef, ..
        } => Ok(cat!(
            System::unquoteIdentifier(ident.clone()).replace("_", "__"),
            "_",
            cref_function_name(componentRef)?
        )),
        _ => Ok(String::new()),
    }
}
