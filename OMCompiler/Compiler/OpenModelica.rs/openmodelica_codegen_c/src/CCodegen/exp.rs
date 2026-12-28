//! Expressions.

use super::prelude::*;

pub(crate) fn dimension(d_: &Ref<Dimension>, ctx: &Context, pre: &mut W, d: &mut Decls) -> Result<String> {
    match &**d_ {
        Dimension::DIM_BOOLEAN { .. } => Ok("2".to_string()),
        Dimension::DIM_ENUM { size, .. } => Ok(istr(*size)),
        Dimension::DIM_EXP { exp: e } => dae_exp(e, ctx, pre, d),
        Dimension::DIM_INTEGER { integer } => {
            if *integer == -1 {
                error(
                    "Negeative dimension(unknown dimensions) may not be part of generated code. \
                     This is most likely an error on the part of OpenModelica. \
                     Please submit a detailed bug-report.",
                )
            } else {
                Ok(istr(*integer))
            }
        }
        Dimension::DIM_UNKNOWN { .. } => error(
            "Unknown dimensions may not be part of generated code. \
             This is most likely an error on the part of OpenModelica. \
             Please submit a detailed bug-report.",
        ),
    }
}

/// The divisor in a temporary that is checked for zero, desc describes the division in the error.
pub(crate) fn checked_divisor(
    divisor: &str,
    ty: &str,
    desc: &ArcStr,
    ctx: &Context,
    pre: &mut W,
    d: &mut Decls,
) -> Result<String> {
    let tvar = temp_decl(ty, d)?;
    wr!(pre;
        &tvar, " = ", divisor, ";\n",
        @error_check(ctx), "if (", &tvar, " == 0) {raiseStreamPrint(threadData, \"Division by zero %s\", \"",
        Util::escapeModelicaStringToCString(desc.clone()), "\"); ", @error_check(ctx), "}\n"
    );
    Ok(tvar)
}

pub(crate) fn dae_exp(exp: &Ref<E>, ctx: &Context, pre: &mut W, d: &mut Decls) -> Result<String> {
    let codegen_exp_sanity_check = U::codegenExpSanityCheck(exp.clone(), ctx)?;
    match &*codegen_exp_sanity_check {
        E::ICONST { .. } | E::RCONST { .. } | E::BCONST { .. } | E::ENUM_LITERAL { .. } => dae_exp_simple_literal(exp),
        E::SCONST { string } => dae_exp_sconst(string, d.vars),
        E::CREF { .. } => dae_exp_cref_rhs(&codegen_exp_sanity_check, ctx, pre, d),
        E::BINARY { .. } => dae_exp_binary(&codegen_exp_sanity_check, ctx, pre, d),
        E::UNARY { .. } => dae_exp_unary(&codegen_exp_sanity_check, ctx, pre, d),
        E::LBINARY { .. } => dae_exp_lbinary(&codegen_exp_sanity_check, ctx, pre, d),
        E::LUNARY { .. } => dae_exp_lunary(&codegen_exp_sanity_check, ctx, pre, d),
        E::RELATION { .. } => dae_exp_relation(&codegen_exp_sanity_check, ctx, pre, d),
        E::IFEXP { .. } => dae_exp_if(&codegen_exp_sanity_check, ctx, pre, d),
        E::CALL { .. } => dae_exp_call(&codegen_exp_sanity_check, ctx, pre, d),
        E::RECORD { .. } => dae_exp_record(&codegen_exp_sanity_check, ctx, pre, d),
        E::PARTEVALFUNCTION { .. } => dae_exp_closure(&codegen_exp_sanity_check, ctx, pre, d),
        E::ARRAY { .. } => dae_exp_array(&codegen_exp_sanity_check, ctx, pre, d),
        E::MATRIX { .. } => dae_exp_matrix(&codegen_exp_sanity_check, ctx, pre, d),
        E::RANGE { .. } => dae_exp_range(&codegen_exp_sanity_check, ctx, pre, d),
        E::CAST { .. } => dae_exp_cast(&codegen_exp_sanity_check, ctx, pre, d),
        E::ASUB { .. } => dae_exp_asub(&codegen_exp_sanity_check, ctx, pre, d),
        E::TSUB { .. } => dae_exp_tsub(&codegen_exp_sanity_check, ctx, pre, d),
        E::RSUB { .. } => dae_exp_rsub(&codegen_exp_sanity_check, ctx, pre, d),
        E::LET { .. } => dae_exp_let(&codegen_exp_sanity_check, ctx, pre, d),
        E::SIZE { .. } => dae_exp_size(&codegen_exp_sanity_check, ctx, pre, d),
        E::REDUCTION { .. } => dae_exp_reduction(&codegen_exp_sanity_check, ctx, pre, d),
        E::TUPLE { .. } => dae_exp_tuple(&codegen_exp_sanity_check, ctx, pre, d),
        E::BOX { .. } => dae_exp_box(&codegen_exp_sanity_check, ctx, pre, d),
        E::UNBOX { .. } => dae_exp_unbox(&codegen_exp_sanity_check, ctx, pre, d),
        E::SHARED_LITERAL { .. } => dae_exp_shared_literal(&codegen_exp_sanity_check),
        E::CLKCONST { .. } => Ok(cat!("#error \"", exp_str(&codegen_exp_sanity_check)?, "\"")),
        _ => error(&cat!("Unknown expression: ", exp_str(exp)?)),
    }
}

pub(crate) fn dae_exp_simple_literal(exp: &Ref<E>) -> Result<String> {
    match &**exp {
        E::ICONST { integer } => Ok(cat!("((modelica_integer) ", *integer, ")")),
        E::RCONST { real } => Ok(realString(*real).to_string()),
        E::BCONST { bool } => Ok(bool_str_c(*bool)?.to_string()),
        E::SCONST { string } => Ok(cat!("\"", Util::escapeModelicaStringToCString(string.clone()), "\"")),
        E::ENUM_LITERAL { index, .. } => Ok(istr(*index)),
        _ => error(&cat!("Not a simple literal expression: ", exp_str(exp)?)),
    }
}

pub(crate) fn dae_exp_as_l_value(exp: &Ref<E>, ctx: &Context, pre: &mut W, d: &mut Decls) -> Result<String> {
    let res1 = dae_exp(exp, ctx, pre, d)?;
    if Util::isCIdentifier(ArcStr::from(&*res1)) {
        Ok(res1)
    } else {
        let tmp = temp_decl(&exp_type_from_exp_array_if(exp)?, d)?;
        rc_assign_retain(pre, &exp_type_from_exp_array_if(exp)?, &tmp, &res1)?;
        Ok(tmp)
    }
}

/// Like dae_exp, but also converts the type to external C.
pub(crate) fn dae_external_c_exp(exp: &Ref<E>, ctx: &Context, pre: &mut W, d: &mut Decls) -> Result<String> {
    match &*Expression::r#typeof(exp.clone())? {
        T::T_ARRAY { .. } => {
            let short_type_str = exp_type_short(&Expression::r#typeof(exp.clone())?)?;
            Ok(cat!(
                "(",
                ext_type(&Expression::r#typeof(exp.clone())?, true, true)?,
                ") data_of_",
                &short_type_str,
                "_array(",
                dae_exp(exp, ctx, pre, d)?,
                ")"
            ))
        }
        T::T_STRING { .. } => {
            let mstr = dae_exp(exp, ctx, pre, d)?;
            Ok(cat!("omc_string_data(", &mstr, ")"))
        }
        _ => dae_exp(exp, ctx, pre, d),
    }
}

/// Like dae_exp, but also converts the type to external Fortran.
pub(crate) fn dae_external_f77_exp(exp: &Ref<E>, ctx: &Context, pre: &mut W, d: &mut Decls) -> Result<String> {
    match &*Expression::r#typeof(exp.clone())? {
        T::T_ARRAY { .. } => {
            let short_type_str = exp_type_short(&Expression::r#typeof(exp.clone())?)?;
            Ok(cat!(
                "(",
                ext_type(&Expression::r#typeof(exp.clone())?, true, true)?,
                ") data_of_",
                &short_type_str,
                "_array(",
                dae_exp(exp, ctx, pre, d)?,
                ")"
            ))
        }
        T::T_STRING { .. } => {
            let texp = dae_exp(exp, &SimCodeFunction::contextFunction(), pre, d)?;
            let tvar = temp_decl(&exp_type_from_exp_flag(exp, 8)?, d)?;
            wr!(pre; &tvar, " = omc_string_data(", &texp, ");\n");
            Ok(cat!("&", &tvar))
        }
        _ => {
            let texp = dae_exp(exp, &SimCodeFunction::contextFunction(), pre, d)?;
            let tvar = temp_decl(&exp_type_from_exp_flag(exp, 8)?, d)?;
            wr!(pre; &tvar, " = ", &texp, ";\n");
            Ok(cat!("&", &tvar))
        }
    }
}

pub(crate) fn dae_exp_sconst(string: &ArcStr, var_decls: &mut W) -> Result<String> {
    let escstr = Util::escapeModelicaStringToCString(string.clone());
    match string.len() {
        0 => Ok("(modelica_string) omc_string_empty".to_string()),
        1 => Ok(cat!("(modelica_string) omc_strings_len1[", stringGet(string, 1)?, "]")),
        _ => {
            let tmp = cat!("tmp", System::tmpTick());
            wr!(var_decls;
                "static const OMC_DEFSTRINGLIT(", &tmp, ",", System::unescapedStringLength(escstr.clone()), ",\"",
                &escstr, "\");\n"
            );
            Ok(cat!("OMC_REFSTRINGLIT(", &tmp, ")"))
        }
    }
}

pub(crate) fn temp_decl_tuple(in_type: &Ref<T>, d: &mut Decls) -> Result<String> {
    if let T::T_TUPLE { types, .. } = &**in_type {
        let tmp_var = cat!("tmp", System::tmpTick());
        d.vars.lit("struct {\n");
        d.vars.try_indent(2, |w| {
            w.try_iter_idx(types.iter(), 1, None, |w, i1, ty| {
                wr!(w; exp_type_modelica(ty)?, " c", i1, ";\n");
                Ok(())
            })?;
            w.soft_nl();
            Ok(())
        })?;
        wr!(d.vars; "} ", &tmp_var, ";");
        Ok(tmp_var)
    } else {
        temp_decl(&exp_type_array_if(in_type)?, d)
    }
}

pub(crate) fn dae_exp_tuple(exp: &Ref<E>, ctx: &Context, pre: &mut W, d: &mut Decls) -> Result<String> {
    if let E::TUPLE { PR } = &**exp {
        let tmp_var = temp_decl_tuple(&Expression::r#typeof(exp.clone())?, d)?;
        let tmp = text(|w| {
            w.try_iter_idx(PR.iter(), 1, None, |w, i1, e| {
                wr!(w; &tmp_var, ".c", i1, " = ", dae_exp(e, ctx, pre, d)?, ";\n");
                Ok(())
            })
        })?;
        wr!(pre; &tmp);
        Ok(tmp_var)
    } else {
        Ok(String::new())
    }
}

pub(crate) fn dae_exp_meta_helper_box_start(num_variables: i32) -> Result<String> {
    if num_variables > 20 {
        Ok(cat!("(", num_variables, ", "))
    } else {
        Ok(cat!(num_variables, "("))
    }
}

pub(crate) fn cref_to_m_str(cr: &Ref<Cr>) -> Result<String> {
    match &**cr {
        Cr::CREF_IDENT {
            ident, subscriptLst, ..
        } => Ok(cat!(
            System::unquoteIdentifier(ident.clone()),
            subscripts_to_m_str(subscriptLst)?
        )),
        Cr::CREF_QUAL {
            ident,
            subscriptLst,
            componentRef,
            ..
        } => Ok(cat!(
            System::unquoteIdentifier(ident.clone()),
            subscripts_to_m_str(subscriptLst)?,
            "P",
            cref_to_m_str(componentRef)?
        )),
        _ => Ok("CREF_NOT_IDENT_OR_QUAL".to_string()),
    }
}

pub(crate) fn subscripts_to_m_str(subscripts: &List<Ref<Sub>>) -> Result<String> {
    if subscripts.is_empty() {
        Ok(String::new())
    } else {
        Ok(cat!(
            "lB",
            join(subscripts.iter(), "c", |s| subscript_to_m_str(s))?,
            "rB"
        ))
    }
}

pub(crate) fn subscript_to_m_str(subscript: &Ref<Sub>) -> Result<String> {
    match &**subscript {
        Sub::SLICE { exp } if let E::ICONST { integer: i } = &**exp => Ok(istr(*i)),
        Sub::SLICE { exp } => error(&cat!("Unknown slice ", exp_str(exp)?)),
        Sub::WHOLEDIM { .. } => Ok("WHOLEDIM".to_string()),
        Sub::WHOLE_NONEXP { .. } => Ok("WHOLE_NONEXP".to_string()),
        Sub::INDEX { exp } => match &**exp {
            E::ICONST { integer: i } => Ok(istr(*i)),
            E::BCONST { bool: i } => Ok(istr(*i)),
            E::ENUM_LITERAL { index: i, .. } => Ok(istr(*i)),
            _ => {
                let mut l = Locals::default();
                let mut pre = W::buffer();
                dae_exp(exp, &SimCodeFunction::contextOther(), &mut pre, &mut l.d())
            }
        },
    }
}

pub(crate) fn generate_throw() -> Result<&'static str> {
    Ok("OMC_THROW_INTERNAL()")
}

/// Parenthesizes an operand, or spills it to a temporary when deeply nested.
pub(crate) fn dae_exp_operand(exp: &Ref<E>, exp_text: &str, ty: &Ref<T>, pre: &mut W, d: &mut Decls) -> Result<String> {
    if Expression::isDeeperThan(exp, 64) {
        let tmp = temp_decl(&exp_type_modelica(ty)?, d)?;
        wr!(pre; &tmp, " = ", exp_text, ";\n");
        Ok(tmp)
    } else {
        Ok(cat!("(", exp_text, ")"))
    }
}

/// A Real division by a divisor that the parameter equations check, see
/// SimCodeCodegenUtil.isCheckedDivisor.
pub(crate) fn dae_exp_unchecked_division(
    exp1: &Ref<E>,
    e1: &str,
    exp2: &Ref<E>,
    e2: &str,
    ty: &Ref<T>,
    pre: &mut W,
    d: &mut Decls,
) -> Result<String> {
    let num = dae_exp_operand(exp1, e1, ty, pre, d)?;
    let den = dae_exp_operand(exp2, e2, ty, pre, d)?;
    if let T::T_REAL { .. } = &*Expression::r#typeof(exp2.clone())? {
        Ok(cat!("(", &num, " / ", &den, ")"))
    } else {
        Ok(cat!("(", &num, " / (modelica_real)", &den, ")"))
    }
}

pub(crate) fn dae_exp_binary(exp: &Ref<E>, ctx: &Context, pre: &mut W, d: &mut Decls) -> Result<String> {
    if let E::BINARY { exp1, exp2, operator } = &**exp {
        let e1 = dae_exp(exp1, ctx, pre, d)?;
        let e2 = dae_exp(exp2, ctx, pre, d)?;
        match operator {
            Op::ADD { ty } if let T::T_STRING { .. } = &**ty => {
                let tmp_str = temp_decl("modelica_string", d)?;
                wr!(pre;
                    @rc_release_before("modelica_string", &tmp_str), &tmp_str, " = stringAppend(", &e1, ",", &e2,
                    ");\n"
                );
                Ok(tmp_str)
            }
            Op::ADD { ty } => {
                if Expression::isAtomic(exp2) {
                    Ok(cat!(&e1, " + ", &e2))
                } else {
                    Ok(cat!(&e1, " + ", dae_exp_operand(exp2, &e2, ty, pre, d)?))
                }
            }
            Op::SUB { ty } => {
                if Expression::isAtomic(exp2) {
                    Ok(cat!(&e1, " - ", &e2))
                } else {
                    Ok(cat!(&e1, " - ", dae_exp_operand(exp2, &e2, ty, pre, d)?))
                }
            }
            Op::MUL { ty } => Ok(cat!(
                dae_exp_operand(exp1, &e1, ty, pre, d)?,
                " * ",
                dae_exp_operand(exp2, &e2, ty, pre, d)?
            )),
            Op::DIV { ty } => match ctx {
                Context::FUNCTION_CONTEXT { .. } => {
                    let tvar = checked_divisor(
                        &e2,
                        &exp_type_modelica(ty)?,
                        &ArcStr::from(&*cat!(exp_str(exp)?, " in function context")),
                        ctx,
                        pre,
                        d,
                    )?;
                    Ok(cat!("(", &e1, ") / ", &tvar))
                }
                Context::SIMULATION_CONTEXT { .. } => {
                    if U::isCheckedDivisor(ty, exp2.clone())? {
                        dae_exp_unchecked_division(exp1, &e1, exp2, &e2, ty, pre, d)
                    } else {
                        let e2str = Util::escapeModelicaStringToCString(exp_str(exp2)?);
                        Ok(cat!(
                            "DIVISION_SIM(",
                            &e1,
                            ",",
                            &e2,
                            ",\"",
                            &e2str,
                            "\",equationIndexes)"
                        ))
                    }
                }
                Context::JACOBIAN_CONTEXT { .. } => {
                    if U::isCheckedDivisor(ty, exp2.clone())? {
                        dae_exp_unchecked_division(exp1, &e1, exp2, &e2, ty, pre, d)
                    } else {
                        let e2str = Util::escapeModelicaStringToCString(exp_str(exp2)?);
                        Ok(cat!("DIVISION(", &e1, ",", &e2, ",\"", &e2str, "\")"))
                    }
                }
                _ => {
                    let e2str = Util::escapeModelicaStringToCString(exp_str(exp2)?);
                    Ok(cat!("DIVISION(", &e1, ",", &e2, ",\"", &e2str, "\")"))
                }
            },
            Op::POW { .. } => {
                if Expression::isHalf(exp2) {
                    let tmp = temp_decl(&exp_type_from_exp_modelica(exp1)?, d)?;
                    wr!(pre;
                        &tmp, " = ", &e1, ";\n"
                        "if(", &tmp, " < 0.0) {\n",
                        in 2 {
                            "raiseStreamPrint(threadData, \"%s:%d: Invalid root: (%g)^(%g)\", __FILE__, __LINE__, ",
                            &tmp, ", 0.5);\n"
                        },
                        "}"
                    );
                    Ok(cat!("sqrt(", &tmp, ")"))
                } else {
                    match &Expression::realExpIntLit(exp2) {
                        Some(2) => {
                            let tmp = temp_decl("modelica_real", d)?;
                            wr!(pre; &tmp, " = ", &e1, ";\n");
                            Ok(cat!("(", &tmp, " * ", &tmp, ")"))
                        }
                        Some(3) => {
                            let tmp = temp_decl("modelica_real", d)?;
                            wr!(pre; &tmp, " = ", &e1, ";\n");
                            Ok(cat!("(", &tmp, " * ", &tmp, " * ", &tmp, ")"))
                        }
                        Some(4) => {
                            let tmp = temp_decl("modelica_real", d)?;
                            wr!(pre; &tmp, " = ", &e1, ";\n", &tmp, " *= ", &tmp, ";");
                            Ok(cat!("(", &tmp, " * ", &tmp, ")"))
                        }
                        Some(i) => Ok(cat!("real_int_pow(threadData, ", &e1, ", ", *i, ")")),
                        _ => {
                            let tmp1 = temp_decl("modelica_real", d)?;
                            let tmp2 = temp_decl("modelica_real", d)?;
                            let tmp3 = temp_decl("modelica_real", d)?;
                            wr!(pre;
                                &tmp1, " = ", &e1, ";\n",
                                &tmp2, " = ", &e2, ";\n",
                                &tmp3, " = real_real_pow(", &tmp1, ", ", &tmp2, ");\n"
                                "if(isnan(", &tmp3, ") || isinf(", &tmp3, "))\n"
                                "{\n",
                                in 2 {
                                    "raiseStreamPrint(threadData, \"%s:%d: Invalid root: (%g)^(%g)\", __FILE__, "
                                    "__LINE__, ",
                                    &tmp1, ", ", &tmp2, ");\n"
                                },
                                "}"
                            );
                            Ok(tmp3)
                        }
                    }
                }
            }
            Op::UMINUS { .. } => dae_exp_unary(exp, ctx, pre, d),
            Op::ADD_ARR { ty } => {
                let ty = match &**ty {
                    T::T_ARRAY { ty, .. } if let T::T_INTEGER { .. } = &**ty => "integer_array",
                    T::T_ARRAY { ty, .. } if let T::T_ENUMERATION { .. } = &**ty => "integer_array",
                    _ => "real_array",
                };
                array_size_check(pre, exp, &e1, &e2, ctx)?;
                if U::isInPlaceArrayOp(exp1) {
                    in_place_array(&cat!("add_real_array(&", &e1, ", &", &e2, ", &", &e1, ")"), &e1, pre)
                } else if U::isInPlaceArrayOp(exp2) {
                    in_place_array(&cat!("add_real_array(&", &e1, ", &", &e2, ", &", &e2, ")"), &e2, pre)
                } else {
                    rc_spill_array(ty, &cat!("add_alloc_", ty, "(", &e1, ", ", &e2, ")"), pre, d)
                }
            }
            Op::SUB_ARR { ty } => {
                let ty = match &**ty {
                    T::T_ARRAY { ty, .. } if let T::T_INTEGER { .. } = &**ty => "integer_array",
                    T::T_ARRAY { ty, .. } if let T::T_ENUMERATION { .. } = &**ty => "integer_array",
                    _ => "real_array",
                };
                array_size_check(pre, exp, &e1, &e2, ctx)?;
                if U::isInPlaceArrayOp(exp1) {
                    in_place_array(&cat!("sub_real_array(&", &e1, ", &", &e2, ", &", &e1, ")"), &e1, pre)
                } else if U::isInPlaceArrayOp(exp2) {
                    in_place_array(&cat!("sub_real_array(&", &e1, ", &", &e2, ", &", &e2, ")"), &e2, pre)
                } else {
                    rc_spill_array(ty, &cat!("sub_alloc_", ty, "(", &e1, ", ", &e2, ")"), pre, d)
                }
            }
            Op::MUL_ARR { ty } => {
                let ty = match &**ty {
                    T::T_ARRAY { ty, .. } if let T::T_INTEGER { .. } = &**ty => "integer_array",
                    T::T_ARRAY { ty, .. } if let T::T_ENUMERATION { .. } = &**ty => "integer_array",
                    _ => "real_array",
                };
                array_size_check(pre, exp, &e1, &e2, ctx)?;
                if U::isInPlaceArrayOp(exp1) {
                    in_place_array(&cat!("mul_real_array(&", &e1, ", &", &e2, ", &", &e1, ")"), &e1, pre)
                } else if U::isInPlaceArrayOp(exp2) {
                    in_place_array(&cat!("mul_real_array(&", &e1, ", &", &e2, ", &", &e2, ")"), &e2, pre)
                } else {
                    rc_spill_array(ty, &cat!("mul_alloc_", ty, "(", &e1, ", ", &e2, ")"), pre, d)
                }
            }
            Op::DIV_ARR { ty } => {
                let ty = match &**ty {
                    T::T_ARRAY { ty, .. } if let T::T_INTEGER { .. } = &**ty => "integer_array",
                    T::T_ARRAY { ty, .. } if let T::T_ENUMERATION { .. } = &**ty => "integer_array",
                    _ => "real_array",
                };
                array_size_check(pre, exp, &e1, &e2, ctx)?;
                if U::isInPlaceArrayOp(exp1) {
                    in_place_array(&cat!("div_real_array(&", &e1, ", &", &e2, ", &", &e1, ")"), &e1, pre)
                } else if U::isInPlaceArrayOp(exp2) {
                    in_place_array(&cat!("div_real_array(&", &e1, ", &", &e2, ", &", &e2, ")"), &e2, pre)
                } else {
                    rc_spill_array(ty, &cat!("div_alloc_", ty, "(", &e1, ", ", &e2, ")"), pre, d)
                }
            }
            Op::MUL_ARRAY_SCALAR { ty } => {
                let ty = match &**ty {
                    T::T_ARRAY { ty, .. } if let T::T_INTEGER { .. } = &**ty => "integer_array",
                    T::T_ARRAY { ty, .. } if let T::T_ENUMERATION { .. } = &**ty => "integer_array",
                    _ => "real_array",
                };
                if Expression::isArrayType(&Expression::r#typeof(exp1.clone())?) {
                    if U::isInPlaceArrayOp(exp1) {
                        in_place_array(
                            &cat!("mul_real_array_scalar(&", &e1, ", ", &e2, ", &", &e1, ")"),
                            &e1,
                            pre,
                        )
                    } else {
                        rc_spill_array(ty, &cat!("mul_alloc_", ty, "_scalar(", &e1, ", ", &e2, ")"), pre, d)
                    }
                } else if U::isInPlaceArrayOp(exp2) {
                    in_place_array(
                        &cat!("mul_real_array_scalar(&", &e2, ", ", &e1, ", &", &e2, ")"),
                        &e2,
                        pre,
                    )
                } else {
                    rc_spill_array(ty, &cat!("mul_alloc_", ty, "_scalar(", &e2, ", ", &e1, ")"), pre, d)
                }
            }
            Op::ADD_ARRAY_SCALAR { ty } => {
                let ty = match &**ty {
                    T::T_ARRAY { ty, .. } if let T::T_INTEGER { .. } = &**ty => "integer_array",
                    T::T_ARRAY { ty, .. } if let T::T_ENUMERATION { .. } = &**ty => "integer_array",
                    _ => "real_array",
                };
                if Expression::isArrayType(&Expression::r#typeof(exp1.clone())?) {
                    if U::isInPlaceArrayOp(exp1) {
                        in_place_array(
                            &cat!("add_real_array_scalar(&", &e1, ", ", &e2, ", &", &e1, ")"),
                            &e1,
                            pre,
                        )
                    } else {
                        rc_spill_array(ty, &cat!("add_alloc_", ty, "_scalar(", &e1, ", ", &e2, ")"), pre, d)
                    }
                } else if U::isInPlaceArrayOp(exp2) {
                    in_place_array(
                        &cat!("add_real_array_scalar(&", &e2, ", ", &e1, ", &", &e2, ")"),
                        &e2,
                        pre,
                    )
                } else {
                    rc_spill_array(ty, &cat!("add_alloc_", ty, "_scalar(", &e2, ", ", &e1, ")"), pre, d)
                }
            }
            Op::SUB_SCALAR_ARRAY { ty } => {
                let ty = match &**ty {
                    T::T_ARRAY { ty, .. } if let T::T_INTEGER { .. } = &**ty => "integer_array",
                    T::T_ARRAY { ty, .. } if let T::T_ENUMERATION { .. } = &**ty => "integer_array",
                    _ => "real_array",
                };
                if U::isInPlaceArrayOp(exp2) {
                    in_place_array(
                        &cat!("sub_scalar_real_array(", &e1, ", &", &e2, ", &", &e2, ")"),
                        &e2,
                        pre,
                    )
                } else {
                    rc_spill_array(ty, &cat!("sub_alloc_scalar_", ty, "(", &e1, ", ", &e2, ")"), pre, d)
                }
            }
            Op::MUL_SCALAR_PRODUCT { ty } => {
                let ty = match &**ty {
                    T::T_ARRAY { ty, .. } if let T::T_INTEGER { .. } = &**ty => "integer_scalar",
                    T::T_ARRAY { ty, .. } if let T::T_ENUMERATION { .. } = &**ty => "integer_scalar",
                    T::T_INTEGER { .. } | T::T_ENUMERATION { .. } => "integer_scalar",
                    _ => "real_scalar",
                };
                Ok(cat!("mul_", ty, "_product(", &e1, ", ", &e2, ")"))
            }
            Op::MUL_MATRIX_PRODUCT { ty } => {
                let type_short = match &**ty {
                    T::T_ARRAY { ty, .. } if let T::T_INTEGER { .. } = &**ty => "integer",
                    T::T_ARRAY { ty, .. } if let T::T_ENUMERATION { .. } = &**ty => "integer",
                    _ => "real",
                };
                let ty = cat!(type_short, "_array");
                let res = rc_spill_array(
                    &ty,
                    &cat!("mul_alloc_", type_short, "_matrix_product_smart(", &e1, ", ", &e2, ")"),
                    pre,
                    d,
                )?;
                error_check(pre, ctx)?;
                Ok(res)
            }
            Op::DIV_ARRAY_SCALAR { ty } => {
                let ty = match &**ty {
                    T::T_ARRAY { ty, .. } if let T::T_INTEGER { .. } = &**ty => "integer_array",
                    T::T_ARRAY { ty, .. } if let T::T_ENUMERATION { .. } = &**ty => "integer_array",
                    _ => "real_array",
                };
                let e2str = Util::escapeModelicaStringToCString(exp_str(exp2)?);
                match ctx {
                    Context::FUNCTION_CONTEXT { .. } => {
                        if U::isInPlaceArrayOp(exp1) {
                            in_place_array(
                                &cat!("div_real_array_scalar(&", &e1, ", ", &e2, ", &", &e1, ")"),
                                &e1,
                                pre,
                            )
                        } else {
                            rc_spill_array(ty, &cat!("div_alloc_", ty, "_scalar(", &e1, ", ", &e2, ")"), pre, d)
                        }
                    }
                    Context::SIMULATION_CONTEXT { .. } => {
                        if U::isInPlaceArrayOp(exp1) {
                            in_place_array(
                                &cat!(
                                    "division_real_array_scalar_sim(threadData, &",
                                    &e1,
                                    ", ",
                                    &e2,
                                    ", &",
                                    &e1,
                                    ", \"",
                                    &e2str,
                                    "\", equationIndexes, *omc_noThrowDivZero(data, threadData), \
                                     data->localData[0]->timeValue, initial())"
                                ),
                                &e1,
                                pre,
                            )
                        } else if ty == "real_array" {
                            rc_spill_array(
                                ty,
                                &cat!(
                                    "division_alloc_real_array_scalar_sim(threadData,",
                                    &e1,
                                    ",",
                                    &e2,
                                    ",\"",
                                    &e2str,
                                    "\",equationIndexes,*omc_noThrowDivZero(data, threadData),\
                                     data->localData[0]->timeValue,initial())"
                                ),
                                pre,
                                d,
                            )
                        } else {
                            rc_spill_array(
                                ty,
                                &cat!(
                                    "division_alloc_",
                                    ty,
                                    "_scalar(threadData,",
                                    &e1,
                                    ",",
                                    &e2,
                                    ",\"",
                                    &e2str,
                                    "\")"
                                ),
                                pre,
                                d,
                            )
                        }
                    }
                    _ => {
                        if U::isInPlaceArrayOp(exp1) {
                            in_place_array(
                                &cat!(
                                    "division_real_array_scalar(threadData, &",
                                    &e1,
                                    ", ",
                                    &e2,
                                    ", &",
                                    &e1,
                                    ", \"",
                                    &e2str,
                                    "\")"
                                ),
                                &e1,
                                pre,
                            )
                        } else {
                            rc_spill_array(
                                ty,
                                &cat!(
                                    "division_alloc_",
                                    ty,
                                    "_scalar(threadData,",
                                    &e1,
                                    ",",
                                    &e2,
                                    ",\"",
                                    &e2str,
                                    "\")"
                                ),
                                pre,
                                d,
                            )
                        }
                    }
                }
            }
            Op::DIV_SCALAR_ARRAY { ty } => {
                let ty = match &**ty {
                    T::T_ARRAY { ty, .. } if let T::T_INTEGER { .. } = &**ty => "integer_array",
                    T::T_ARRAY { ty, .. } if let T::T_ENUMERATION { .. } = &**ty => "integer_array",
                    _ => "real_array",
                };
                if U::isInPlaceArrayOp(exp2) {
                    in_place_array(
                        &cat!("div_scalar_real_array(", &e1, ", &", &e2, ", &", &e2, ")"),
                        &e2,
                        pre,
                    )
                } else {
                    rc_spill_array(ty, &cat!("div_alloc_scalar_", ty, "(", &e1, ", ", &e2, ")"), pre, d)
                }
            }
            Op::POW_ARRAY_SCALAR { ty, .. } => {
                let ty = match &**ty {
                    T::T_ARRAY { ty, .. } if let T::T_INTEGER { .. } = &**ty => "integer_array",
                    T::T_ARRAY { ty, .. } if let T::T_ENUMERATION { .. } = &**ty => "integer_array",
                    _ => "real_array",
                };
                rc_spill_array(ty, &cat!("pow_alloc_", ty, "_scalar(", &e1, ", ", &e2, ")"), pre, d)
            }
            Op::POW_SCALAR_ARRAY { .. } => rc_spill_array(
                "real_array",
                &cat!("pow_alloc_scalar_real_array(", &e1, ", ", &e2, ")"),
                pre,
                d,
            ),
            Op::POW_ARR { .. } => error("daeExpBinary:ERR for POW_ARR not implemented"),
            Op::POW_ARR2 { .. } => {
                array_size_check(pre, exp, &e1, &e2, ctx)?;
                rc_spill_array(
                    "real_array",
                    &cat!("pow_alloc_real_array(", &e1, ", ", &e2, ")"),
                    pre,
                    d,
                )
            }
            _ => error("daeExpBinary:ERR"),
        }
    } else {
        Ok(String::new())
    }
}

pub(crate) fn dae_exp_unary(exp: &Ref<E>, ctx: &Context, pre: &mut W, d: &mut Decls) -> Result<String> {
    if let E::UNARY { exp, operator } = &**exp {
        let e = dae_exp(exp, ctx, pre, d)?;
        match operator {
            Op::UMINUS { .. } => {
                if Expression::isAtomic(exp) {
                    Ok(cat!("(-", &e, ")"))
                } else {
                    Ok(cat!("(-(", &e, "))"))
                }
            }
            Op::UMINUS_ARR { ty }
                if let T::T_ARRAY { ty: ty2, .. } = &**ty
                    && let T::T_REAL { .. } = &**ty2 =>
            {
                if U::isInPlaceArrayOp(exp) {
                    in_place_array(&cat!("usub_real_array(&", &e, ")"), &e, pre)
                } else {
                    let var = temp_decl("real_array", d)?;
                    wr!(pre;
                        @rc_release_before("real_array", &var), "usub_alloc_real_array(", &e, ",&", &var, ");\n"
                    );
                    Ok(var)
                }
            }
            Op::UMINUS_ARR { ty }
                if let T::T_ARRAY { ty: ty2, .. } = &**ty
                    && let T::T_INTEGER { .. } = &**ty2 =>
            {
                let var = temp_decl("integer_array", d)?;
                wr!(pre;
                    @rc_release_before("integer_array", &var), "usub_alloc_integer_array(", &e, ",&", &var, ");\n"
                );
                Ok(var)
            }
            Op::UMINUS_ARR { .. } => error("unary minus for non-real arrays not implemented"),
            _ => error("daeExpUnary:ERR"),
        }
    } else {
        Ok(String::new())
    }
}

pub(crate) fn dae_exp_lbinary(exp: &Ref<E>, ctx: &Context, pre: &mut W, d: &mut Decls) -> Result<String> {
    if let E::LBINARY { exp1, exp2, operator } = &**exp {
        let e1 = dae_exp(exp1, ctx, pre, d)?;
        let e2 = dae_exp(exp2, ctx, pre, d)?;
        match operator {
            Op::AND { ty } if let T::T_ARRAY { .. } = &**ty => {
                let var = temp_decl("boolean_array", d)?;
                wr!(pre; "and_boolean_array(&", &e1, ",&", &e2, ",&", &var, ");\n");
                Ok(var)
            }
            Op::AND { .. } => Ok(cat!("(", &e1, " && ", &e2, ")")),
            Op::OR { ty } if let T::T_ARRAY { .. } = &**ty => {
                let var = temp_decl("boolean_array", d)?;
                wr!(pre; "or_boolean_array(&", &e1, ",&", &e2, ",&", &var, ");\n");
                Ok(var)
            }
            Op::OR { .. } => Ok(cat!("(", &e1, " || ", &e2, ")")),
            _ => error("daeExpLbinary:ERR"),
        }
    } else {
        Ok(String::new())
    }
}

pub(crate) fn dae_exp_lunary(exp: &Ref<E>, ctx: &Context, pre: &mut W, d: &mut Decls) -> Result<String> {
    if let E::LUNARY { exp, operator } = &**exp {
        let e = dae_exp(exp, ctx, pre, d)?;
        if let Op::NOT { ty } = operator
            && let T::T_ARRAY { .. } = &**ty
        {
            let var = temp_decl("boolean_array", d)?;
            wr!(pre; "not_boolean_array(", &e, ",&", &var, ");\n");
            Ok(var)
        } else {
            Ok(cat!("(!", &e, ")"))
        }
    } else {
        Ok(String::new())
    }
}

pub(crate) fn dae_exp_relation(exp: &Ref<E>, ctx: &Context, pre: &mut W, d: &mut Decls) -> Result<String> {
    let time_event_relation = U::timeEventRelation(exp.clone())?;
    if let E::RELATION {
        exp1, exp2, operator, ..
    } = &*time_event_relation
    {
        let mut var_decls2 = W::buffer();
        let mut var_frees2 = W::buffer();
        let mut pre_exp2 = W::buffer();
        let sim_rel = dae_exp_relation_sim(
            &time_event_relation,
            ctx,
            &mut pre_exp2,
            &mut Decls::new(&mut var_decls2, &mut var_frees2, d.aux),
        )?;
        if !sim_rel.is_empty() {
            wr!(d.vars; &var_decls2);
            wr!(d.frees; &var_frees2);
            wr!(pre; &pre_exp2);
            Ok(sim_rel)
        } else {
            let e1 = dae_exp(exp1, ctx, pre, d)?;
            let e2 = dae_exp(exp2, ctx, pre, d)?;
            match operator {
                Op::LESS { ty } if let T::T_BOOL { .. } = &**ty => Ok(cat!("(!", &e1, " && ", &e2, ")")),
                Op::LESS { ty } if let T::T_STRING { .. } = &**ty => {
                    Ok(cat!("(stringCompare(", &e1, ", ", &e2, ") < 0)"))
                }
                Op::LESS { ty } if let T::T_INTEGER { .. } = &**ty => Ok(cat!("(", &e1, " < ", &e2, ")")),
                Op::LESS { ty } if let T::T_REAL { .. } = &**ty => Ok(cat!("(", &e1, " < ", &e2, ")")),
                Op::LESS { ty } if let T::T_ENUMERATION { .. } = &**ty => Ok(cat!("(", &e1, " < ", &e2, ")")),
                Op::GREATER { ty } if let T::T_BOOL { .. } = &**ty => Ok(cat!("(", &e1, " && !", &e2, ")")),
                Op::GREATER { ty } if let T::T_STRING { .. } = &**ty => {
                    Ok(cat!("(stringCompare(", &e1, ", ", &e2, ") > 0)"))
                }
                Op::GREATER { ty } if let T::T_INTEGER { .. } = &**ty => Ok(cat!("(", &e1, " > ", &e2, ")")),
                Op::GREATER { ty } if let T::T_REAL { .. } = &**ty => Ok(cat!("(", &e1, " > ", &e2, ")")),
                Op::GREATER { ty } if let T::T_ENUMERATION { .. } = &**ty => Ok(cat!("(", &e1, " > ", &e2, ")")),
                Op::LESSEQ { ty } if let T::T_BOOL { .. } = &**ty => Ok(cat!("(!", &e1, " || ", &e2, ")")),
                Op::LESSEQ { ty } if let T::T_STRING { .. } = &**ty => {
                    Ok(cat!("(stringCompare(", &e1, ", ", &e2, ") <= 0)"))
                }
                Op::LESSEQ { ty } if let T::T_INTEGER { .. } = &**ty => Ok(cat!("(", &e1, " <= ", &e2, ")")),
                Op::LESSEQ { ty } if let T::T_REAL { .. } = &**ty => Ok(cat!("(", &e1, " <= ", &e2, ")")),
                Op::LESSEQ { ty } if let T::T_ENUMERATION { .. } = &**ty => Ok(cat!("(", &e1, " <= ", &e2, ")")),
                Op::GREATEREQ { ty } if let T::T_BOOL { .. } = &**ty => Ok(cat!("(", &e1, " || !", &e2, ")")),
                Op::GREATEREQ { ty } if let T::T_STRING { .. } = &**ty => {
                    Ok(cat!("(stringCompare(", &e1, ", ", &e2, ") >= 0)"))
                }
                Op::GREATEREQ { ty } if let T::T_INTEGER { .. } = &**ty => Ok(cat!("(", &e1, " >= ", &e2, ")")),
                Op::GREATEREQ { ty } if let T::T_REAL { .. } = &**ty => Ok(cat!("(", &e1, " >= ", &e2, ")")),
                Op::GREATEREQ { ty } if let T::T_ENUMERATION { .. } = &**ty => Ok(cat!("(", &e1, " >= ", &e2, ")")),
                Op::EQUAL { ty } if let T::T_BOOL { .. } = &**ty => Ok(cat!("(!", &e1, " == !", &e2, ")")),
                Op::EQUAL { ty } if let T::T_STRING { .. } = &**ty => Ok(cat!("(stringEqual(", &e1, ", ", &e2, "))")),
                Op::EQUAL { ty } if let T::T_INTEGER { .. } = &**ty => Ok(cat!("(", &e1, " == ", &e2, ")")),
                Op::EQUAL { ty } if let T::T_REAL { .. } = &**ty => Ok(cat!("(", &e1, " == ", &e2, ")")),
                Op::EQUAL { ty } if let T::T_ENUMERATION { .. } = &**ty => Ok(cat!("(", &e1, " == ", &e2, ")")),
                Op::EQUAL { ty } if let T::T_ARRAY { .. } = &**ty => Ok(cat!("(", &e1, " == ", &e2, ")")),
                Op::NEQUAL { ty } if let T::T_BOOL { .. } = &**ty => Ok(cat!("(!", &e1, " != !", &e2, ")")),
                Op::NEQUAL { ty } if let T::T_STRING { .. } = &**ty => Ok(cat!("(!stringEqual(", &e1, ", ", &e2, "))")),
                Op::NEQUAL { ty } if let T::T_INTEGER { .. } = &**ty => Ok(cat!("(", &e1, " != ", &e2, ")")),
                Op::NEQUAL { ty } if let T::T_REAL { .. } = &**ty => Ok(cat!("(", &e1, " != ", &e2, ")")),
                Op::NEQUAL { ty } if let T::T_ENUMERATION { .. } = &**ty => Ok(cat!("(", &e1, " != ", &e2, ")")),
                _ => error(&cat!("daeExpRelation ", exp_str(exp)?)),
            }
        }
    } else {
        error("daeExpRelation: Input expression not a DAE.RELATION ")
    }
}

pub(crate) fn dae_exp_relation_sim(exp: &Ref<E>, ctx: &Context, pre: &mut W, d: &mut Decls) -> Result<String> {
    if let E::RELATION {
        operator,
        exp1,
        exp2,
        index,
        optionExpisASUB,
    } = &**exp
    {
        match ctx {
            Context::JACOBIAN_CONTEXT { .. }
            | Context::DAE_MODE_CONTEXT { .. }
            | Context::SIMULATION_CONTEXT { .. } => {
                let rel_f = match operator {
                    Op::LESS { .. } => "Less",
                    Op::LESSEQ { .. } => "LessEq",
                    Op::GREATER { .. } => "Greater",
                    Op::GREATEREQ { .. } => "GreaterEq",
                    _ => "",
                };
                if !rel_f.is_empty() {
                    let e1 = dae_exp(exp1, ctx, pre, d)?;
                    let e2 = dae_exp(exp2, ctx, pre, d)?;
                    let res = temp_decl("modelica_boolean", d)?;
                    if *index == -1 {
                        wr!(pre; &res, " = ", rel_f, "(", &e1, ",", &e2, ");\n");
                        Ok(res)
                    } else {
                        let is_real = !U::isTimeEventRelation(exp)?
                            && Expression::isRealType(&Expression::r#typeof(exp1.clone())?)
                            && Expression::isRealType(&Expression::r#typeof(exp2.clone())?);
                        match optionExpisASUB {
                            None => {
                                if is_real {
                                    let tmp1 = temp_decl("modelica_real", d)?;
                                    let tmp2 = temp_decl("modelica_real", d)?;
                                    let nominal_tmp =
                                        text(|w| dae_exp_nominal_tmp(w, &tmp1, &tmp2, exp1, exp2, ctx, pre, d))?;
                                    wr!(pre;
                                        &nominal_tmp, NL,
                                        "relationhysteresis(data, &", &res, ", ", &e1, ", ", &e2, ", ", &tmp1, ", ",
                                        &tmp2, ", ", *index, ", ", rel_f, ", ", rel_f, "ZC);\n"
                                    );
                                    Ok(res)
                                } else {
                                    wr!(pre;
                                        "relation(data, &", &res, ", ", &e1, ", ", &e2, ", ", *index, ", ", rel_f,
                                        ");\n"
                                    );
                                    Ok(res)
                                }
                            }
                            Some((exp, i, j)) => {
                                let iterator = dae_exp(exp, ctx, pre, d)?;
                                if is_real {
                                    let tmp1 = temp_decl("modelica_real", d)?;
                                    let tmp2 = temp_decl("modelica_real", d)?;
                                    let nominal_tmp =
                                        text(|w| dae_exp_nominal_tmp(w, &tmp1, &tmp2, exp1, exp2, ctx, pre, d))?;
                                    wr!(pre;
                                        &nominal_tmp, NL,
                                        "relationhysteresis(data, &", &res, ", ", &e1, ", ", &e2, ", ", &tmp1, ", ",
                                        &tmp2, ", ", *index, " + (", &iterator, " - ", *i, ")/", *j, ", ", rel_f,
                                        ", ", rel_f, "ZC);\n"
                                    );
                                    Ok(res)
                                } else {
                                    wr!(pre;
                                        "relation(data, &", &res, ", ", &e1, ", ", &e2, ", ", *index, " + (",
                                        &iterator, " - ", *i, ")/", *j, ", ", rel_f, ");\n"
                                    );
                                    Ok(res)
                                }
                            }
                        }
                    }
                } else {
                    Ok(String::new())
                }
            }
            Context::ZEROCROSSINGS_CONTEXT { .. } => {
                let rel_f = match operator {
                    Op::LESS { .. } => "Less",
                    Op::LESSEQ { .. } => "LessEq",
                    Op::GREATER { .. } => "Greater",
                    Op::GREATEREQ { .. } => "GreaterEq",
                    _ => "",
                };
                if !rel_f.is_empty() {
                    let e1 = dae_exp(exp1, ctx, pre, d)?;
                    let e2 = dae_exp(exp2, ctx, pre, d)?;
                    let res = temp_decl("modelica_boolean", d)?;
                    if *index == -1 {
                        wr!(pre; &res, " = ", rel_f, "(", &e1, ",", &e2, ");\n");
                        Ok(res)
                    } else {
                        let is_real = !U::isTimeEventRelation(exp)?
                            && Expression::isRealType(&Expression::r#typeof(exp1.clone())?)
                            && Expression::isRealType(&Expression::r#typeof(exp2.clone())?);
                        match optionExpisASUB {
                            None => {
                                if U::isTimeEventRelation(exp)? {
                                    wr!(pre; &res, " = data->simulationInfo->storedRelations[", *index, "];\n");
                                    Ok(res)
                                } else if is_real {
                                    let tmp1 = temp_decl("modelica_real", d)?;
                                    let tmp2 = temp_decl("modelica_real", d)?;
                                    let nominal_tmp =
                                        text(|w| dae_exp_nominal_tmp(w, &tmp1, &tmp2, exp1, exp2, ctx, pre, d))?;
                                    wr!(pre;
                                        &nominal_tmp, NL,
                                        "relationhysteresisZC(data, &", &res, ", ", &e1, ", ", &e2, ", ", &tmp1,
                                        ", ", &tmp2, ", ", *index, ", ", rel_f, ", ", rel_f, "ZC);\n"
                                    );
                                    Ok(res)
                                } else {
                                    wr!(pre; &res, " = ", rel_f, "(", &e1, ",", &e2, ");\n");
                                    Ok(res)
                                }
                            }
                            Some((exp, i, j)) => {
                                if is_real {
                                    let iterator = dae_exp(exp, ctx, pre, d)?;
                                    let tmp1 = temp_decl("modelica_real", d)?;
                                    let tmp2 = temp_decl("modelica_real", d)?;
                                    let nominal_tmp =
                                        text(|w| dae_exp_nominal_tmp(w, &tmp1, &tmp2, exp1, exp2, ctx, pre, d))?;
                                    wr!(pre;
                                        &nominal_tmp, NL,
                                        "relationhysteresisZC(data, &", &res, ", ", &e1, ", ", &e2, ", ", &tmp1,
                                        ", ", &tmp2, ", ", *index, " + (", &iterator, " - ", *i, ")/", *j, ", ",
                                        rel_f, ", ", rel_f, "ZC);\n"
                                    );
                                    Ok(res)
                                } else {
                                    wr!(pre; &res, " = ", rel_f, "(", &e1, ",", &e2, ");\n");
                                    Ok(res)
                                }
                            }
                        }
                    }
                } else {
                    Ok(String::new())
                }
            }
            _ => Ok(String::new()),
        }
    } else {
        Ok(String::new())
    }
}

pub(crate) fn dae_exp_nominal_tmp(
    w: &mut W,
    tmp1: &str,
    tmp2: &str,
    exp1: &Ref<E>,
    exp2: &Ref<E>,
    ctx: &Context,
    pre: &mut W,
    d: &mut Decls,
) -> Result<()> {
    wr!(w;
        tmp1, " = ", dae_exp(&U::getExpNominal(exp1.clone())?, ctx, pre, d)?, ";\n",
        tmp2, " = ", dae_exp(&U::getExpNominal(exp2.clone())?, ctx, pre, d)?, ";"
    );
    Ok(())
}

pub(crate) fn dae_exp_if(exp: &Ref<E>, ctx: &Context, pre: &mut W, d: &mut Decls) -> Result<String> {
    if let E::IFEXP {
        expCond,
        expThen,
        expElse,
    } = &**exp
    {
        let cond_exp = dae_exp(expCond, ctx, pre, d)?;
        let mut pre_exp_then = W::buffer();
        let e_then = dae_exp(expThen, ctx, &mut pre_exp_then, d)?;
        let mut pre_exp_else = W::buffer();
        let e_else = dae_exp(expElse, ctx, &mut pre_exp_else, d)?;
        // The short form evaluates one branch only if the branches have no pre-expressions.
        let short_if_exp = pre_exp_then.is_empty()
            && pre_exp_else.is_empty()
            && !Expression::isArrayType(&Expression::r#typeof(exp.clone())?)
            && !Expression::isRecordType(&Expression::r#typeof(exp.clone())?);
        if short_if_exp {
            Ok(cat!("(", &cond_exp, "?", &e_then, ":", &e_else, ")"))
        } else {
            let cond_var = temp_decl("modelica_boolean", d)?;
            let res_var = temp_decl_tuple(&Expression::r#typeof(exp.clone())?, d)?;
            wr!(pre;
                &cond_var, " = (modelica_boolean)", &cond_exp, ";\n"
                "if(", &cond_var, ")\n"
                "{\n",
                in 2 {
                    &pre_exp_then, SNL,
                    when (!e_then.is_empty()) {
                        @result_var_assignment(&Expression::r#typeof(exp.clone())?, &res_var, &e_then)
                    },
                    SNL
                },
                "}\n"
                "else\n"
                "{\n",
                in 2 {
                    &pre_exp_else, SNL,
                    when (!e_else.is_empty()) {
                        @result_var_assignment(&Expression::r#typeof(exp.clone())?, &res_var, &e_else)
                    },
                    SNL
                },
                "}\n"
            );
            Ok(res_var)
        }
    } else {
        Ok(String::new())
    }
}

pub(crate) fn result_var_assignment(w: &mut W, ty: &Ref<T>, lhs: &str, rhs: &str) -> Result<()> {
    // The copy takes its own reference, or both sides release the same blocks.
    if let T::T_TUPLE { types, .. } = &**ty {
        w.try_iter_idx(types.iter(), 1, "", |w, i1, t| {
            rc_assign_retain(w, &exp_type_array_if(t)?, &cat!(lhs, ".c", i1), &cat!(rhs, ".c", i1))
        })?;
    } else {
        rc_assign_retain(w, &exp_type_array_if(ty)?, lhs, rhs)?;
    }
    Ok(())
}

pub(crate) fn dae_exp_record(rec: &Ref<E>, ctx: &Context, pre: &mut W, d: &mut Decls) -> Result<String> {
    if let E::RECORD { path, exps, comp, .. } = &**rec {
        let name = temp_decl(&underscore_path(path), d)?;
        // The record is released like any other temporary, so it takes its own reference to what
        // the members are built from.
        let ass = text(|w| {
            for (exp, compn) in L::zip(exps.clone(), comp.clone())?.iter() {
                rc_assign_retain(
                    w,
                    &exp_type_from_exp_array_if(exp)?,
                    &cat!(&name, "._", System::unquoteIdentifier(compn.clone())),
                    &dae_exp(exp, ctx, pre, d)?,
                )?;
            }
            Ok(())
        })?;
        wr!(pre; &ass);
        Ok(name)
    } else {
        Ok(String::new())
    }
}

/// The closure and what it captured are locals of the frame that makes it, and borrow what they
/// hold from it.
pub(crate) fn dae_exp_closure(exp: &Ref<E>, ctx: &Context, pre: &mut W, d: &mut Decls) -> Result<String> {
    match &**exp {
        E::PARTEVALFUNCTION {
            ty, origType, expList, ..
        } if let T::T_FUNCTION_REFERENCE_VAR { functionType } = &**ty
            && let T::T_FUNCTION {
                funcResultType,
                funcArg,
                ..
            } = &**functionType
            && let T::T_FUNCTION_REFERENCE_VAR {
                functionType: function_type,
            } = &**origType
            && let T::T_FUNCTION {
                functionAttributes: attr,
                path: name,
                funcArg: orig_func_arg,
                ..
            } = &**function_type =>
        {
            let func = cat!("closure", System::tmpTickIndex(2), "_", underscore_path(name));
            let ret = function_reference_return_type(funcResultType)?;
            let return2 = if let T::T_NORETCALL { .. } = &**funcResultType {
                ""
            } else {
                "return "
            };
            let mut out_args = W::buffer();
            let out_params = if let T::T_TUPLE { types, .. } = &**funcResultType
                && let ListNode::Cons { head: _, tail: tys } = &**types
            {
                text(|w| {
                    w.try_iter_idx(tys.iter(), 2, None, |w, i1, ty| {
                        wr!(out_args; ", out", i1);
                        wr!(w; ", ", exp_type_array_if(ty)?, " *out", i1);
                        Ok(())
                    })
                })?
                .into_string()
            } else {
                String::new()
            };
            let args = join(orig_func_arg.iter(), "", |it| {
                Ok(cat!(", _", System::unquoteIdentifier(it.name.clone())))
            })?;
            let env = cat!("tmp", System::tmpTick());
            wr!(d.vars; "struct ", &func, "_env ", &env, ";\n");
            let captured = text(|w| {
                w.try_iter_idx(expList.iter(), 1, None, |w, i1, e| {
                    wr!(w; &env, ".f", i1, " = ", dae_exp(e, ctx, pre, d)?, ";\n");
                    Ok(())
                })
            })?;
            wr!(pre;
                &captured,
                when (attr.isFunctionPointer) { &env, ".fn = _", underscore_path(name), ";\n" }
            );
            let clo = cat!("tmp", System::tmpTick());
            wr!(d.vars; "omc_closure ", &clo, ";\n");
            wr!(pre;
                &clo, ".fn = (void*) ", &func, ";\n",
                &clo, ".env = &", &env, ";\n"
            );
            wr!(d.aux; "struct ", &func, "_env {\n");
            d.aux.try_indent(2, |w| {
                w.try_iter_idx(
                    L::setDifference(orig_func_arg.clone(), funcArg)?.iter(),
                    1,
                    "\n",
                    |w, i1, it| {
                        wr!(w; exp_type_array_if(&it.ty)?, " f", i1, ";");
                        Ok(())
                    },
                )?;
                w.soft_nl();
                if attr.isFunctionPointer {
                    w.lit("modelica_fnptr fn;\n");
                } else if expList.is_empty() {
                    w.lit("char unused;\n");
                }
                Ok(())
            })?;
            wr!(d.aux; "};\n" "static ", &ret, " ", &func, "(threadData_t *threadData, void *env");
            for it in funcArg.iter() {
                wr!(d.aux; ", ", exp_type_array_if(&it.ty)?, " _", System::unquoteIdentifier(it.name.clone()));
            }
            wr!(d.aux; &out_params, ")\n" "{\n");
            d.aux.try_indent(2, |w| {
                wr!(w; "struct ", &func, "_env *closure = (struct ", &func, "_env*) env;\n");
                w.try_iter_idx(
                    L::setDifference(orig_func_arg.clone(), funcArg)?.iter(),
                    1,
                    "\n",
                    |w, i1, it| {
                        wr!(w;
                            exp_type_array_if(&it.ty)?, " _", System::unquoteIdentifier(it.name.clone()),
                            " = closure->f", i1, ";"
                        );
                        Ok(())
                    },
                )?;
                w.soft_nl();
                if attr.isFunctionPointer {
                    let tys = text(|w| {
                        for it in orig_func_arg.iter() {
                            wr!(w; ", ", exp_type_array_if(&it.ty)?);
                        }
                        wr!(w; function_reference_output_types(funcResultType)?);
                        Ok(())
                    })?
                    .into_string();
                    wr!(w;
                        "modelica_fnptr fn = closure->fn;\n",
                        return2, "OMC_BOX_FIELD(fn, 2)\n",
                        in 2 {
                            "? ((", &ret, "(*)(threadData_t*, void*", &tys,
                            ")) OMC_BOX_FIELD(fn, 1))(threadData, OMC_BOX_FIELD(fn, 2)", &args, &out_args, ")\n"
                            ": ((", &ret, "(*)(threadData_t*", &tys, ")) OMC_BOX_FIELD(fn, 1))(threadData", &args,
                            &out_args, ");"
                        }
                    );
                } else {
                    wr!(w; return2, "omc_", underscore_path(name), "(threadData", &args, &out_args, ");");
                }
                w.soft_nl();
                Ok(())
            })?;
            d.aux.lit("}");
            Ok(cat!("(modelica_fnptr) &", &clo))
        }
        E::PARTEVALFUNCTION { ty, origType, .. } => error(&cat!(
            "PARTEVALFUNCTION: ",
            exp_str(exp)?,
            ", ty=",
            TypesDump::unparseType(ty.clone())?,
            ", origType=",
            TypesDump::unparseType(origType.clone())?
        )),
        _ => Ok(String::new()),
    }
}

/// Generates homotopy(actual, simplified) that evaluates only the branches lambda selects: actual
/// can be singular where only simplified is used (lambda = 0).
pub(crate) fn dae_exp_homotopy_lambda(
    actual: &Ref<E>,
    simplified: &Ref<E>,
    ctx: &Context,
    pre: &mut W,
    d: &mut Decls,
) -> Result<String> {
    let mut pre_actual = W::buffer();
    let e_actual = dae_exp(actual, ctx, &mut pre_actual, d)?;
    let mut pre_simplified = W::buffer();
    let e_simplified = dae_exp(simplified, ctx, &mut pre_simplified, d)?;
    let t_a = temp_decl("modelica_real", d)?;
    let t_s = temp_decl("modelica_real", d)?;
    let lambda = "data->simulationInfo->lambda";
    wr!(pre;
        &t_a, " = 0.0;\n",
        &t_s, " = 0.0;\n"
        "if(", lambda, " > 0.0)\n"
        "{\n",
        in 2 {
            &pre_actual, SNL,
            &t_a, " = ", &e_actual, ";\n"
        },
        "}\n"
        "if(", lambda, " < 1.0)\n"
        "{\n",
        in 2 {
            &pre_simplified, SNL,
            &t_s, " = ", &e_simplified, ";\n"
        },
        "}\n"
    );
    Ok(cat!(
        "((",
        lambda,
        " >= 1.0) ? ",
        &t_a,
        " : ((",
        lambda,
        " <= 0.0) ? ",
        &t_s,
        " : ",
        lambda,
        " * ",
        &t_a,
        " + (1.0 - ",
        lambda,
        ") * ",
        &t_s,
        "))"
    ))
}

pub(crate) fn dae_exp_box(exp: &Ref<E>, ctx: &Context, pre: &mut W, d: &mut Decls) -> Result<String> {
    if let E::BOX { exp } = &**exp {
        let ty: Str = if Expression::isArrayType(&Expression::r#typeof(exp.clone())?) {
            "modelica_array".into()
        } else {
            exp_type_from_exp_short(exp)?
        };
        let res = dae_exp(exp, ctx, pre, d)?;
        Ok(cat!("omc_mk_", &ty, "(", &res, ")"))
    } else {
        Ok(String::new())
    }
}

pub(crate) fn dae_exp_unbox(exp: &Ref<E>, ctx: &Context, pre: &mut W, d: &mut Decls) -> Result<String> {
    match &**exp {
        E::UNBOX { ty: t, exp }
            if let T::T_COMPLEX {
                complexClassType: State::RECORD { .. },
                ..
            } = &**t =>
        {
            let res = dae_exp(exp, ctx, pre, d)?;
            // A record is boxed field by field, and unbox_record needs the box in a variable.
            let boxed = temp_decl("modelica_metatype", d)?;
            wr!(pre; &boxed, " = ", &res, ";\n");
            unbox_record(&boxed, t, pre, d)
        }
        E::UNBOX { ty, exp } => {
            // An array is boxed with omc_mk_modelica_array, see dae_exp_box.
            let ty: Str = if Expression::isArrayType(ty) {
                "array".into()
            } else {
                exp_type_short(ty)?
            };
            let res = dae_exp(exp, ctx, pre, d)?;
            Ok(cat!("omc_unbox_", &ty, "(", &res, ")"))
        }
        _ => Ok(String::new()),
    }
}

pub(crate) fn dae_exp_shared_literal(exp: &Ref<E>) -> Result<String> {
    if let E::SHARED_LITERAL { index, .. } = &**exp {
        Ok(cat!("_OMC_LIT", *index))
    } else {
        Ok(String::new())
    }
}

pub(crate) fn type_cast_context(ty: &Ref<T>) -> Result<&'static str> {
    match &**ty {
        T::T_INTEGER { .. } | T::T_ENUMERATION { .. } => Ok("(modelica_integer)"),
        T::T_REAL { .. } => Ok("(modelica_real)"),
        T::T_BOOL { .. } => Ok("(modelica_boolean)"),
        _ => Ok(""),
    }
}

pub(crate) fn type_cast_context_int(ty: &Ref<T>) -> Result<&'static str> {
    if let T::T_ENUMERATION { .. } = &**ty {
        Ok("(modelica_integer)")
    } else {
        Ok("")
    }
}
