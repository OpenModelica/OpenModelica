//! Where the simulation variables and their attributes are stored.

use super::prelude::*;

/// Like cref but with cast if type is integer.
pub(crate) fn cref_short_type(cr: &Ref<Cr>) -> Result<Str> {
    match &**cr {
        Cr::CREF_IDENT { identType, .. } => exp_type_short(identType),
        Cr::CREF_QUAL { componentRef, .. } => cref_short_type(componentRef),
        _ => Ok("crefType:ERROR".into()),
    }
}

pub(crate) fn var_array_name_values(
    var: &Ref<SimVar>,
    ix: i32,
    is_pre: bool,
    is_start: bool,
    sub: &str,
) -> Result<String> {
    let arr = if sub.is_empty() { "" } else { "&" };
    if let VarKind::CONST { .. } = &var.varKind
        && let Some(value) = &var.initialValue
    {
        let c_comment = cref_c_comment_with_variability(var)?;
        Ok(cat!(dae_exp_simple_literal(value)?, &c_comment))
    } else if let VarKind::PARAM { .. } = &var.varKind {
        let c_comment = cref_c_comment_with_variability(var)?;
        let ty = cref_short_type(&var.name)?;
        Ok(cat!(
            "(",
            arr,
            "data->simulationInfo->",
            &ty,
            "Parameter[",
            sim_var_index(&ty, "Params", &istr(var.index))?,
            "]",
            &c_comment,
            ")",
            sub
        ))
    } else if let VarKind::OPT_TGRID { .. } = &var.varKind {
        let c_comment = cref_c_comment_with_variability(var)?;
        let ty = cref_short_type(&var.name)?;
        Ok(cat!(
            "(",
            arr,
            "data->simulationInfo->",
            &ty,
            "Parameter[",
            sim_var_index(&ty, "Params", &istr(var.index))?,
            "]",
            &c_comment,
            ")",
            sub
        ))
    } else if let VarKind::EXTOBJ { .. } = &var.varKind {
        Ok(cat!("(", arr, "data->simulationInfo->extObjs[", var.index, "])", sub))
    } else {
        let c_comment = cref_c_comment_with_variability(var)?;
        let ty = cref_short_type(&var.name)?;
        if is_start {
            match &*ty {
                "real" | "integer" | "boolean" | "string" => {
                    let attr = var_attributes(var, "")?;
                    // The start attribute of an array variable is an array, or one value for all
                    // elements (each). The address of the chosen element keeps the expression an
                    // lvalue: $START crefs may appear in real_array_create(&tmp, &<expr>, ...).
                    if sub.is_empty() {
                        Ok(cat!("((modelica_", &ty, " *)(", &attr, ".start.data))[0]"))
                    } else if U::getSimCode()?.scalarized {
                        // scalarized: every element has its own attributes
                        Ok(cat!(
                            "((modelica_",
                            &ty,
                            " *)(",
                            var_attributes(var, sub)?,
                            ".start.data))[0]"
                        ))
                    } else {
                        Ok(cat!(
                            "(*(base_array_nr_of_elements(",
                            &attr,
                            ".start) == 1 ? &((modelica_",
                            &ty,
                            " *)(",
                            &attr,
                            ".start.data))[0] : &((modelica_",
                            &ty,
                            " *)(",
                            &attr,
                            ".start.data))",
                            sub,
                            "))"
                        ))
                    }
                }
                _ => Ok(cat!(var_attributes(var, sub)?, ".start")),
            }
        } else if is_pre {
            Ok(cat!(
                "(",
                arr,
                "data->simulationInfo->",
                &ty,
                "VarsPre[",
                sim_var_index(&ty, "Vars", &istr(var.index))?,
                "]",
                &c_comment,
                ")",
                sub
            ))
        } else {
            Ok(cat!(
                "(",
                arr,
                "data->localData[",
                ix,
                "]->",
                &ty,
                "Vars[",
                sim_var_index(&ty, "Vars", &istr(var.index))?,
                "]",
                &c_comment,
                ")",
                sub
            ))
        }
    }
}

/// Where a variable starts in its values array. Scalarized code has only scalar variables, so the
/// index maps are the identity there.
pub(crate) fn sim_var_index(ty: &str, kind: &str, index: &str) -> Result<String> {
    let sim_code = U::getSimCode()?;
    if sim_code.scalarized {
        Ok(index.to_string())
    } else {
        Ok(cat!("data->simulationInfo->", ty, kind, "Index[", index, "]"))
    }
}

pub(crate) fn var_array_name(var: &Ref<SimVar>) -> Result<String> {
    if let VarKind::PARAM { .. } = &var.varKind {
        Ok(cat!(cref_short_type(&var.name)?, "Parameter"))
    } else {
        Ok(cat!(cref_short_type(&var.name)?, "Vars"))
    }
}

pub(crate) fn cref_var_info(cr: &Ref<Cr>) -> Result<String> {
    let simvar = U::cref2simvar(cr.clone(), &U::getSimCode()?)?;
    if simvar.index < 0 {
        error(&cat!(
            "crefVarInfo got negative index=",
            simvar.index,
            " for ",
            U::cref_str(&simvar.name)?
        ))
    } else {
        Ok(cat!(
            "data->modelData->",
            var_array_name(&simvar)?,
            "Data[",
            simvar.index,
            "] /* ",
            cref_c_comment(&simvar, &U::crefStrNoUnderscore(simvar.name.clone())?)?,
            " */ .info"
        ))
    }
}

pub(crate) fn cref_var_dimension(cr: &Ref<Cr>) -> Result<String> {
    let simvar = U::cref2simvar(cr.clone(), &U::getSimCode()?)?;
    if simvar.index < 0 {
        error(&cat!(
            "crefVarDimension got negative index=",
            simvar.index,
            " for ",
            U::cref_str(&simvar.name)?
        ))
    } else {
        Ok(cat!(
            "data->modelData->",
            var_array_name(&simvar)?,
            "Data[",
            simvar.index,
            "] /* ",
            cref_c_comment(&simvar, &U::crefStrNoUnderscore(simvar.name.clone())?)?,
            " */ .dimension"
        ))
    }
}

/// var_kind enum constant matching this var.
pub(crate) fn ls_var_kind(var: &Ref<SimVar>) -> Result<&'static str> {
    if let VarKind::PARAM { .. } = &var.varKind {
        Ok("VAR_KIND_PARAMETER")
    } else {
        Ok("VAR_KIND_VARIABLE")
    }
}

pub(crate) fn cref_index_with_comment(cr: &Ref<Cr>) -> Result<Str> {
    let simvar = U::cref2simvar(CR::crefRemovePrePrefix(cr.clone()), &U::getSimCode()?)?;
    match simvar.index {
        -1 => cref_index_with_comment(&CR::crefRemovePrePrefix(simvar.name.clone())),
        _ => Ok(cat!(
            simvar.index,
            " /* ",
            cref_c_comment(&simvar, &U::crefStrNoUnderscore(simvar.name.clone())?)?,
            " */"
        )
        .into()),
    }
}

pub(crate) fn var_attributes(var: &Ref<SimVar>, sub: &str) -> Result<Str> {
    let arr = if sub.is_empty() { "" } else { "&" };
    match var.index {
        -1 => cref_attributes(&var.name),
        _ => Ok(cat!(
            "(",
            arr,
            "data->modelData->",
            var_array_name(var)?,
            "Data[",
            var.index,
            "]",
            cref_c_comment_with_variability(var)?,
            ")",
            sub,
            ".attribute "
        )
        .into()),
    }
}

pub(crate) fn cref_attributes(cr: &Ref<Cr>) -> Result<Str> {
    let simvar = U::cref2simvar(CR::crefRemovePrePrefix(cr.clone()), &U::getSimCode()?)?;
    if simvar.index == -1
        && let VarKind::JAC_VAR { .. } = &simvar.varKind
    {
        Ok("dummyREAL_ATTRIBUTE".into())
    } else {
        if simvar.index < 0 {
            Ok(error(&cat!(
                "varAttributes got negative index=",
                simvar.index,
                " for ",
                U::cref_str(&simvar.name)?
            ))?
            .into())
        } else {
            Ok(cat!(
                "data->modelData->",
                var_array_name(&simvar)?,
                "Data[",
                simvar.index,
                "] /* ",
                cref_c_comment(&simvar, &U::crefStrNoUnderscore(simvar.name.clone())?)?,
                " */ .attribute"
            )
            .into())
        }
    }
}

pub(crate) fn cref_to_printf_arg(cr: &Ref<Cr>) -> Result<Str> {
    match &*cref_type(cr)? {
        "modelica_real" => Ok("%g".into()),
        "modelica_integer" => Ok("\"OMC_INT_FORMAT\"".into()),
        "modelica_boolean" => Ok("%d".into()),
        "modelica_string" => Ok("%s".into()),
        _ => Ok(error(&cat!("Do not know what printf argument to give ", U::cref_str(cr)?))?.into()),
    }
}

/// Whether cref_to_printf_arg and cref_var_info can print cr. An external object has neither a
/// format nor a variable in modelData.
pub(crate) fn is_printable_cref_type(cr: &Ref<Cr>) -> Result<bool> {
    Ok(matches!(
        &*cref_type(cr)?,
        "modelica_real" | "modelica_integer" | "modelica_boolean" | "modelica_string"
    ))
}

/// Like cref but with cast if type is integer.
pub(crate) fn cref_type(cr: &Ref<Cr>) -> Result<Str> {
    match &**cr {
        Cr::CREF_IDENT { identType, .. } => exp_type_modelica(identType),
        Cr::CREF_QUAL { componentRef, .. } => cref_type(componentRef),
        _ => Ok("crefType:ERROR".into()),
    }
}

/// Like cref but with cast if type is integer.
pub(crate) fn cref_ctype_short(cr: &Ref<Cr>) -> Result<Str> {
    match &**cr {
        Cr::CREF_IDENT { identType, .. } => exp_type_short(identType),
        Cr::CREF_QUAL { componentRef, .. } => cref_ctype_short(componentRef),
        _ => Ok("crefType:ERROR".into()),
    }
}
