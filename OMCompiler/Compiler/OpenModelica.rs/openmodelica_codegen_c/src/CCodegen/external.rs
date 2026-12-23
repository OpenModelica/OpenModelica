//! Calls of external functions.

use super::prelude::*;

pub(crate) fn ext_fun_def(w: &mut W, func: &Ref<Function>) -> Result<()> {
    if let Function::EXTERNAL_FUNCTION {
        extName,
        language,
        extArgs,
        includes,
        extReturn,
        ..
    } = &**func
    {
        let fn_name = ext_function_name(extName, language)?;
        let fargs_str = ext_fun_def_args(extArgs, language)?;
        let fargs_str_escaped = U::escape_c_comments(&fargs_str);
        let is_builtin = language == "BUILTIN";
        if !includes.is_empty() || is_builtin {
            wr!(w;
                "/*\n"
                " * The function has annotation(Include=...>) or is builtin\n"
                " * the external function definition should be present\n"
                " * in one of these files and have this prototype:\n",
                in 1 {
                    "* extern ", ext_return_type(extReturn)?, " ", &fn_name, "(", &fargs_str_escaped, ");\n"
                    "*/"
                }
            );
        } else {
            wr!(w; "extern ", ext_return_type(extReturn)?, " ", &fn_name, "(", &fargs_str, ");");
        }
    }
    Ok(())
}

pub(crate) fn ext_fun_def_dynamic(w: &mut W, func: &Ref<Function>) -> Result<()> {
    if let Function::EXTERNAL_FUNCTION {
        extName,
        language,
        extArgs,
        extReturn,
        ..
    } = &**func
    {
        let fn_name = ext_function_name(extName, language)?;
        let fargs_str = ext_fun_def_args(extArgs, language)?;
        wr!(w;
            "typedef ", ext_return_type(extReturn)?, " (*ptrT_", &fn_name, ")(", &fargs_str, ");\n"
            "extern ptrT_", &fn_name, " ptr_", &fn_name, ";"
        );
    }
    Ok(())
}

pub(crate) fn ext_fun_def_args(args: &List<Ref<ExtArg>>, language: &str) -> Result<String> {
    match language {
        "BUILTIN" | "C" => join(args.iter(), ", ", |arg| ext_fun_def_arg(arg)),
        "FORTRAN 77" => join(args.iter(), ", ", |arg| Ok(ext_fun_def_arg_f77(arg)?.into_owned())),
        _ => error(&cat!("Unsupported external language: ", language)),
    }
}

pub(crate) fn ext_return_type(ext_arg_: &Ref<ExtArg>) -> Result<String> {
    match &**ext_arg_ {
        ExtArg::SIMEXTARG { type_: ty, .. }
            if let T::T_COMPLEX {
                complexClassType: State::RECORD { .. },
                ..
            } = &**ty =>
        {
            Ok(cat!(exp_type_short(ty)?, "_external"))
        }
        ExtArg::SIMEXTARG { type_, .. } => Ok(ext_type(type_, true, false)?.into_owned()),
        ExtArg::SIMNOEXTARG { .. } => Ok("void".to_string()),
        ExtArg::SIMEXTARGEXP { exp, .. } => error(&cat!(
            "Expression types are unsupported as return arguments ",
            exp_str(exp)?
        )),
        _ => error("Unsupported return argument"),
    }
}

pub(crate) fn ext_type(ty: &Ref<T>, is_input: bool, is_array: bool) -> Result<Str> {
    let s: Str = match &**ty {
        T::T_INTEGER { .. } => "int".into(),
        T::T_REAL { .. } => "double".into(),
        T::T_STRING { .. } => "const char*".into(),
        T::T_BOOL { .. } | T::T_ENUMERATION { .. } => "int".into(),
        T::T_ARRAY { ty, .. } => ext_type(ty, is_input, true)?,
        T::T_COMPLEX {
            complexClassType: State::EXTERNAL_OBJ { .. },
            ..
        } => "void *".into(),
        T::T_COMPLEX {
            complexClassType: State::RECORD { path: rname },
            ..
        } => cat!(underscore_path(rname), "_external").into(),
        T::T_METABOXED { .. } => "modelica_metatype".into(),
        T::T_FUNCTION_REFERENCE_VAR { .. } => "modelica_fnptr".into(),
        _ => error(&cat!("Unknown external C type ", TypesDump::unparseType(ty.clone())?))?.into(),
    };
    if let T::T_ARRAY { .. } = &**ty {
        Ok(s)
    } else if is_input {
        if is_array {
            Ok(text(|w| {
                if s != "const char*" {
                    w.lit("const ");
                }
                wr!(w; &s, "*");
                Ok(())
            })?
            .into_string()
            .into())
        } else {
            Ok(s)
        }
    } else {
        Ok(cat!(&s, "*").into())
    }
}

pub(crate) fn ext_type_f77(ty: &Ref<T>, is_reference: bool) -> Result<Str> {
    let s: Str = match &**ty {
        T::T_INTEGER { .. } => "int".into(),
        T::T_REAL { .. } => "double".into(),
        T::T_STRING { .. } => "char".into(),
        T::T_BOOL { .. } | T::T_ENUMERATION { .. } => "int".into(),
        T::T_ARRAY { ty, .. } => ext_type_f77(ty, true)?,
        T::T_COMPLEX {
            complexClassType: State::EXTERNAL_OBJ { .. },
            ..
        } => "void*".into(),
        T::T_COMPLEX {
            complexClassType: State::RECORD { path: rname },
            ..
        } => underscore_path(rname).into(),
        T::T_METABOXED { .. } => "void*".into(),
        _ => error(&cat!("Unknown external F77 type ", TypesDump::unparseType(ty.clone())?))?.into(),
    };
    if let T::T_ARRAY { .. } = &**ty {
        Ok(s)
    } else if is_reference {
        Ok(cat!(&s, "*").into())
    } else {
        Ok(s)
    }
}

pub(crate) fn ext_fun_def_arg(ext_arg_: &Ref<ExtArg>) -> Result<String> {
    let mut aux_function = W::buffer();
    match &**ext_arg_ {
        ExtArg::SIMEXTARG {
            cref: c,
            isInput: ii,
            type_: ty,
            ..
        } if let T::T_COMPLEX {
            complexClassType: State::RECORD { .. },
            ..
        } = &**ty =>
        {
            let name = context_cref_no_prev_exp(c, &SimCodeFunction::contextFunction(), &mut aux_function)?;
            let type_str = exp_type_short(ty)?;
            Ok(cat!(
                if *ii { "const " } else { "" },
                &type_str,
                "_external* /*",
                &name,
                "*/"
            ))
        }
        ExtArg::SIMEXTARGEXP { type_: ty, .. }
            if let T::T_COMPLEX {
                complexClassType: State::RECORD { .. },
                ..
            } = &**ty =>
        {
            Ok(cat!(exp_type_short(ty)?, "*"))
        }
        ExtArg::SIMEXTARG {
            cref: c,
            outputIndex: 0,
            type_,
            ..
        } if let T::T_COMPLEX {
            complexClassType: State::EXTERNAL_OBJ { .. },
            ..
        } = &**type_ =>
        {
            let name = context_cref_no_prev_exp(c, &SimCodeFunction::contextFunction(), &mut aux_function)?;
            Ok(cat!("void * /*", &name, "*/"))
        }
        ExtArg::SIMEXTARG {
            cref: c,
            isInput: ii,
            isArray: ia,
            type_: t,
            ..
        } => {
            let name = context_cref_no_prev_exp(c, &SimCodeFunction::contextFunction(), &mut aux_function)?;
            Ok(cat!(ext_type(t, *ii, *ia)?, " /*", &name, "*/"))
        }
        ExtArg::SIMEXTARGEXP { type_, .. } => Ok(ext_type(type_, true, false)?.into_owned()),
        ExtArg::SIMEXTARGSIZE { .. } => Ok("size_t".to_string()),
        _ => Ok(String::new()),
    }
}

pub(crate) fn ext_fun_def_arg_f77(ext_arg_: &Ref<ExtArg>) -> Result<Str> {
    let mut aux_function = W::buffer();
    match &**ext_arg_ {
        ExtArg::SIMEXTARG { cref: c, type_: t, .. } => {
            let name = context_cref_no_prev_exp(c, &SimCodeFunction::contextFunction(), &mut aux_function)?;
            Ok(cat!(ext_type_f77(t, true)?, " /*", &name, "*/").into())
        }
        ExtArg::SIMEXTARGEXP { type_, .. } => ext_type_f77(type_, true),
        ExtArg::SIMEXTARGSIZE { .. } => Ok("int *".into()),
        _ => Ok("".into()),
    }
}

pub(crate) fn ext_var_name(cr: &Ref<Cr>) -> Result<String> {
    Ok(cat!(
        "_",
        cref_to_m_str(&CR::appendStringFirstIdent(literal!("_ext"), cr)?)?
    ))
}

pub(crate) fn ext_fun_call(w: &mut W, fun: &Ref<Function>, pre: &mut W, d: &mut Decls) -> Result<()> {
    if let Function::EXTERNAL_FUNCTION { language, .. } = &**fun {
        match language.as_str() {
            "BUILTIN" | "C" => {
                ext_fun_call_c(w, fun, pre, d)?;
            }
            "FORTRAN 77" => {
                ext_fun_call_f77(w, fun, pre, d)?;
            }
            _ => {
                wr!(w; error(&cat!("Unsupported external language: ", language))?);
            }
        }
    }
    Ok(())
}

pub(crate) fn ext_fun_call_c(w: &mut W, fun: &Ref<Function>, pre: &mut W, d: &mut Decls) -> Result<()> {
    if let Function::EXTERNAL_FUNCTION {
        extArgs,
        dynamicLoad,
        extName,
        language,
        info,
        extReturn,
        ..
    } = &**fun
    {
        pre.try_lines(L::union(extArgs, extArgs).iter(), |w, arg| {
            ext_fun_call_vardecl(w, arg, d)
        })?;
        pre.nl();
        let fname = if *dynamicLoad {
            cat!("ptr_", ext_function_name(extName, language)?)
        } else {
            extName.to_string()
        };
        let dynamic_check = if *dynamicLoad {
            txt!(
                "if(", &fname, "==NULL)\n"
                "{\n",
                in 2 {
                    "FILE_INFO info = {", info_args(info)?, "};\n"
                    "omc_terminate(info, \"dynamic external function ", ext_function_name(extName, language)?,
                    " not set!\");\n"
                },
                "} else"
            )
        } else {
            W::buffer()
        };
        // After the declarations, which can set the arguments.
        let args = join(extArgs.iter(), ", ", |arg| ext_arg(arg, pre, d))?;
        let return_assign = if let ExtArg::SIMEXTARG { cref: c, .. } = &**extReturn {
            cat!(ext_var_name(c)?, " = ")
        } else {
            String::new()
        };
        let modelica_error = if extName == "ModelicaError" {
            txt!(
                "FILE_INFO info = {", info_args(info)?, "};\n"
                "omc_assert(threadData, info, \"%s\", ", &args, ");"
            )
        } else {
            W::buffer()
        };
        if let ExtArg::SIMEXTARG { .. } = &**extReturn {
            ext_fun_call_vardecl(w, extReturn, d)?;
        }
        wr!(w; SNL, &dynamic_check, SNL);
        if !modelica_error.is_empty() {
            wr!(w; &modelica_error);
        } else {
            wr!(w; &return_assign, &fname, "(", &args, ");");
        }
        w.soft_nl();
        w.try_lines(extArgs.iter(), |w, arg| ext_fun_call_varcopy(w, arg, d.aux))?;
        w.soft_nl();
        if let ExtArg::SIMEXTARG { .. } = &**extReturn {
            ext_fun_call_varcopy(w, extReturn, d.aux)?;
        }
        w.soft_nl();
        for arg in extArgs.iter() {
            ext_fun_call_free(w, arg, d.aux)?;
        }
    }
    Ok(())
}

/// Drops what ext_arg allocated to hand the external function C89 data. Only the string case
/// allocates: data_of_string_c89_array builds an array of char* out of the counted strings, the
/// others hand over the array's own buffer.
pub(crate) fn ext_fun_call_free(w: &mut W, arg: &Ref<ExtArg>, aux_function: &mut W) -> Result<()> {
    if let ExtArg::SIMEXTARG {
        cref: c,
        isArray: true,
        type_: t,
        ..
    } = &**arg
    {
        if exp_type_short(t)? == "string" {
            let c_var_name = ArcStr::from(
                &*context_cref_no_prev_exp(c, &SimCodeFunction::contextFunction(), aux_function)?.replace(".", "_"),
            );
            wr!(w; "omc_rc_release((void*) ", &c_var_name, "_c89);\n");
        }
    }
    Ok(())
}

pub(crate) fn ext_fun_call_f77(w: &mut W, fun: &Ref<Function>, pre: &mut W, d: &mut Decls) -> Result<()> {
    if let Function::EXTERNAL_FUNCTION {
        extArgs,
        biVars,
        extReturn,
        extName,
        ..
    } = &**fun
    {
        d.vars.lit("/* extFunCallF77: varDecs */\n");
        let var_decs = text(|w| {
            w.try_lines(L::union(extArgs, extArgs).iter(), |w, arg| {
                wr!(w; ext_fun_call_vardecl_f77(arg, d)?);
                Ok(())
            })
        })?;
        d.vars.lit("/* extFunCallF77: biVarDecs */\n");
        pre.lit("/* extFunCallF77: biVarDecs */\n");
        let bi_var_decs = text(|w| {
            w.try_lines(biVars.iter(), |w, arg| {
                wr!(w; ext_fun_call_bi_var_f77(arg, pre, d)?);
                Ok(())
            })
        })?;
        d.vars.lit("/* extFunCallF77: args */\n");
        pre.lit("/* extFunCallF77: args */\n");
        let args = join(extArgs.iter(), ", ", |arg| ext_arg_f77(arg, pre, d))?;
        pre.lit("/* extFunCallF77: end args */\n");
        let return_assign = if let ExtArg::SIMEXTARG { cref: c, .. } = &**extReturn {
            cat!(ext_var_name(c)?, " = ")
        } else {
            String::new()
        };
        wr!(w;
            &var_decs, SNL,
            &bi_var_decs, SNL,
            "/* extFunCallF77: extReturn */\n"
        );
        if let ExtArg::SIMEXTARG { .. } = &**extReturn {
            wr!(w; ext_fun_call_vardecl_f77(extReturn, d)?);
        }
        wr!(w;
            SNL,
            "/* extFunCallF77: CALL */\n",
            &return_assign, extName, "_(", &args, ");\n"
            "/* extFunCallF77: copy args */\n"
        );
        w.try_lines(L::union(extArgs, extArgs).iter(), |w, arg| {
            ext_fun_call_varcopy_f77(w, arg, d.aux)
        })?;
        wr!(w; SNL, "/* extFunCallF77: copy return */\n");
        if let ExtArg::SIMEXTARG { .. } = &**extReturn {
            ext_fun_call_varcopy_f77(w, extReturn, d.aux)?;
        }
    }
    Ok(())
}

pub(crate) fn ext_fun_call_vardecl(w: &mut W, arg: &Ref<ExtArg>, d: &mut Decls) -> Result<()> {
    match &**arg {
        ExtArg::SIMEXTARG {
            isInput: true,
            isArray: true,
            type_: ty,
            cref: c,
            ..
        } => {
            if exp_type_short(ty)? == "integer" {
                let arg_name = context_cref_no_prev_exp(c, &SimCodeFunction::contextFunction(), d.aux)?;
                let c_var_name = cat!(arg_name.replace(".", "_"), "_packed");
                wr!(d.vars; "integer_array ", &c_var_name, rc_zero_init("integer_array")?, ";\n");
                rc_release(d.frees, "integer_array", &c_var_name)?;
                wr!(w; "pack_alloc_integer_array(&", &arg_name, ", &", &c_var_name, ");\n");
            }
        }
        ExtArg::SIMEXTARG {
            isInput: false,
            isArray: true,
            type_: ty,
            cref: c,
            ..
        } => {
            if exp_type_short(ty)? == "string" {
                wr!(w;
                    "fill_string_array(&", context_cref_no_prev_exp(c, &SimCodeFunction::contextFunction(), d.aux)?,
                    ", omc_string_uninitialized);\n"
                );
            }
        }
        ExtArg::SIMEXTARG {
            isInput: true,
            isArray: false,
            type_: ty,
            cref: c,
            ..
        } => match &**ty {
            T::T_STRING { .. } => {}
            T::T_FUNCTION_REFERENCE_VAR { .. } => {
                if let Cr::CREF_IDENT { ident, .. } = &**c {
                    wr!(d.vars; "modelica_fnptr ", ext_var_name(c)?, ";\n");
                    wr!(w;
                        "if (OMC_BOX_FIELD(_", ident, ", 2)) {\n",
                        in 2 { generate_throw()?, " /* The FFI does not allow closures */\n" },
                        "}\n",
                        ext_var_name(c)?, " = ",
                        if flag(&Flags::OMC_RELOCATABLE_FUNCTIONS)? { "*(void**)" } else { "" },
                        "OMC_BOX_FIELD(_", ident, ", 1);"
                    );
                } else {
                    wr!(w;
                        error(
                            &cat!(
                                "Got function pointer that is not a CREF_IDENT: ", U::cref_str(c)?, ", ",
                                TypesDump::unparseType(ty.clone())?
                            )
                        )?
                    );
                }
            }
            _ => {
                let lhs = ext_var_name(c)?;
                let rhs = context_cref_no_prev_exp(c, &SimCodeFunction::contextFunction(), d.aux)?;
                if let T::T_COMPLEX {
                    complexClassType: State::RECORD { .. },
                    ..
                } = &**ty
                {
                    let rec_typename = exp_type_short(ty)?;
                    wr!(d.vars; &rec_typename, "_external ", &lhs, ";\n");
                    wr!(w; &rec_typename, "_copy_to_external(", &rhs, ", ", &lhs, ");");
                } else {
                    wr!(d.vars; ext_type(ty, true, false)?, " ", &lhs, ";\n");
                    wr!(w; &lhs, " = (", ext_type(ty, true, false)?, ") ", &rhs, ";");
                }
            }
        },
        ExtArg::SIMEXTARG {
            outputIndex: oi,
            isArray: false,
            type_: ty,
            cref: c,
            ..
        } => match *oi {
            0 => {}
            _ => {
                if let T::T_COMPLEX {
                    complexClassType: State::RECORD { .. },
                    ..
                } = &**ty
                {
                    wr!(d.vars; exp_type_short(ty)?, "_external ", ext_var_name(c)?, ";\n");
                    wr!(w; "memset(&", ext_var_name(c)?, ", 0, sizeof(", ext_var_name(c)?, "));");
                } else {
                    wr!(d.vars; ext_type(ty, true, false)?, " ", ext_var_name(c)?, ";\n");
                }
            }
        },
        _ => {}
    }
    Ok(())
}

pub(crate) fn ext_fun_call_vardecl_f77(arg: &Ref<ExtArg>, d: &mut Decls) -> Result<String> {
    match &**arg {
        ExtArg::SIMEXTARG {
            isInput: true,
            isArray: true,
            type_: ty,
            cref: c,
            ..
        } => {
            let arr_ty = exp_type_array_if(ty)?;
            wr!(d.vars; &arr_ty, " ", ext_var_name(c)?, rc_zero_init(&arr_ty)?, ";\n");
            rc_release(d.frees, &arr_ty, &ext_var_name(c)?)?;
            Ok(cat!(
                "convert_alloc_",
                exp_type_array(ty)?,
                "_to_f77(&",
                context_cref_no_prev_exp(c, &SimCodeFunction::contextFunction(), d.aux)?,
                ", &",
                ext_var_name(c)?,
                ");"
            ))
        }
        ExtArg::SIMEXTARG {
            outputIndex: oi,
            isArray: ia,
            type_: ty,
            cref: c,
            hasBinding,
            ..
        } => match *oi {
            0 => Ok(String::new()),
            _ => {
                if *ia {
                    let arr_ty = exp_type_array_if(ty)?;
                    wr!(d.vars; &arr_ty, " ", ext_var_name(c)?, rc_zero_init(&arr_ty)?, ";\n");
                    rc_release(d.frees, &arr_ty, &ext_var_name(c)?)?;
                    Ok(cat!(
                        "convert_alloc_",
                        exp_type_array(ty)?,
                        "_to_f77(&",
                        context_cref_no_prev_exp(c, &SimCodeFunction::contextFunction(), d.aux)?,
                        ", &",
                        ext_var_name(c)?,
                        ");"
                    ))
                } else {
                    let default_val = type_default_value(ty)?;
                    let default_exp = if !*hasBinding {
                        if default_val.is_empty() {
                            String::new()
                        } else {
                            cat!(" = ", default_val)
                        }
                    } else {
                        String::new()
                    };
                    wr!(d.vars; ext_type_f77(ty, false)?, " ", ext_var_name(c)?, &default_exp, ";\n");
                    Ok(String::new())
                }
            }
        },
        _ => Ok(String::new()),
    }
}

pub(crate) fn bool_str_c(v: bool) -> Result<&'static str> {
    Ok(if v { "1 /* true */" } else { "0 /* false */" })
}

pub(crate) fn type_default_value(ty: &Ref<T>) -> Result<&'static str> {
    match &**ty {
        T::T_INTEGER { .. } => Ok("0"),
        T::T_REAL { .. } => Ok("0.0"),
        T::T_BOOL { .. } => bool_str_c(false),
        T::T_STRING { .. } => Ok("0"),
        _ => Ok(""),
    }
}

/// Copies a protected array into the Fortran layout.
pub(crate) fn ext_fun_call_bi_var_f77(var: &Ref<Variable>, pre: &mut W, d: &mut Decls) -> Result<&'static str> {
    if let Variable::VARIABLE { instDims, ty, name, .. } = &**var {
        if !instDims.is_empty() {
            let ty = exp_type_array(ty)?;
            wr!(d.vars; var_type(var)?, " ", ext_var_name(name)?, rc_zero_init(&var_type(var)?)?, ";\n");
            rc_release(d.frees, &ty, &ext_var_name(name)?)?;
            wr!(pre;
                "convert_alloc_", &ty, "_to_f77(&",
                context_cref_no_prev_exp(name, &SimCodeFunction::contextFunction(), d.aux)?, ", &",
                ext_var_name(name)?, ");\n"
            );
        }
    }
    Ok("")
}

pub(crate) fn ext_fun_call_varcopy(w: &mut W, arg: &Ref<ExtArg>, aux_function: &mut W) -> Result<()> {
    match &**arg {
        ExtArg::SIMEXTARG { outputIndex: 0, .. } => {}
        ExtArg::SIMEXTARG {
            isArray: true,
            cref: c,
            type_: ty,
            ..
        } if let T::T_ARRAY { ty: ty2, .. } = &**ty
            && let T::T_COMPLEX {
                complexClassType: State::RECORD { .. },
                ..
            } = &**ty2 =>
        {
            let var_name = context_cref_no_prev_exp(c, &SimCodeFunction::contextFunction(), aux_function)?;
            let c_var_name = ArcStr::from(&*var_name.replace(".", "_"));
            let rec_typename = exp_type_short(ty)?;
            wr!(w;
                "for (", &c_var_name, "_i = 0; ", &c_var_name, "_i < base_array_nr_of_elements(", &var_name, "); ",
                &c_var_name, "_i++) {\n",
                in 2 {
                    &rec_typename, "_copy_from_external(", &c_var_name, "_c89[", &c_var_name, "_i], ((",
                    &rec_typename, "*)(", &var_name, ".data))[", &c_var_name, "_i]);\n"
                },
                "}"
            );
        }
        ExtArg::SIMEXTARG {
            isInput,
            isArray: true,
            cref: c,
            type_: ty,
            ..
        } => {
            let var_name = context_cref_no_prev_exp(c, &SimCodeFunction::contextFunction(), aux_function)?;
            match &*exp_type_short(ty)? {
                "integer" => {
                    if *isInput {
                        wr!(w; "unpack_copy_integer_array(&", &var_name, "_packed, &", &var_name, ");");
                    } else {
                        wr!(w; "unpack_integer_array(&", &var_name, ");");
                    }
                }
                "string" => {
                    wr!(w; "unpack_string_array(&", &var_name, ", ", &var_name, "_c89);");
                }
                _ => {}
            }
        }
        ExtArg::SIMEXTARG {
            isArray: false,
            type_: ty,
            cref: c,
            ..
        } if let T::T_COMPLEX {
            complexClassType: State::RECORD { .. },
            ..
        } = &**ty =>
        {
            let rhs = ext_var_name(c)?;
            let lhs = context_cref_no_prev_exp(c, &SimCodeFunction::contextFunction(), aux_function)?;
            wr!(w; exp_type_short(ty)?, "_copy_from_external(", &rhs, ", ", &lhs, ");");
        }
        ExtArg::SIMEXTARG {
            isArray: false,
            type_: ty,
            cref: c,
            ..
        } => {
            let cr = ext_var_name(c)?;
            wr!(w;
                context_cref_no_prev_exp(c, &SimCodeFunction::contextFunction(), aux_function)?, " = (",
                exp_type_modelica(ty)?, ")"
            );
            if let T::T_STRING { .. } = &**ty {
                wr!(w; "omc_string_new(", &cr, ")");
            } else {
                wr!(w; &cr);
            }
            w.lit(";");
        }
        _ => {}
    }
    Ok(())
}

pub(crate) fn ext_fun_call_varcopy_f77(w: &mut W, arg: &Ref<ExtArg>, aux_function: &mut W) -> Result<()> {
    if let ExtArg::SIMEXTARG {
        outputIndex: oi,
        isArray: ai,
        type_: ty,
        cref: c,
        ..
    } = &**arg
    {
        match *oi {
            0 => {}
            _ => {
                let outarg = context_cref_no_prev_exp(c, &SimCodeFunction::contextFunction(), aux_function)?;
                let ext_name = ext_var_name(c)?;
                match *ai {
                    false => {
                        wr!(w; &outarg, " = (", exp_type_modelica(ty)?, ")", &ext_name, ";\n");
                    }
                    true => {
                        wr!(w;
                            @rc_release_before(&exp_type_array(ty)?, &outarg), "convert_alloc_",
                            exp_type_array(ty)?, "_from_f77(&", &ext_name, ", &", &outarg, ");"
                        );
                    }
                }
            }
        }
    }
    Ok(())
}

pub(crate) fn ext_arg(ext_arg_: &Ref<ExtArg>, pre: &mut W, d: &mut Decls) -> Result<String> {
    match &**ext_arg_ {
        // An array of C structs (MLS 3.7, section 12.9.1.3).
        ExtArg::SIMEXTARG {
            cref: c,
            outputIndex: oi,
            isArray: true,
            type_: t,
            ..
        } if let T::T_ARRAY { ty, .. } = &**t
            && let T::T_COMPLEX {
                complexClassType: State::RECORD { .. },
                ..
            } = &**ty =>
        {
            let arg_name = context_cref_no_prev_exp(c, &SimCodeFunction::contextFunction(), d.aux)?;
            let c_var_name = ArcStr::from(&*arg_name.replace(".", "_"));
            let rec_typename = exp_type_short(t)?;
            wr!(d.vars;
                &rec_typename, "_external *", &c_var_name, "_c89;\n"
                "size_t ", &c_var_name, "_i;\n"
            );
            wr!(pre;
                &c_var_name, "_c89 = (", &rec_typename,
                "_external*) omc_alloc_interface.malloc(base_array_nr_of_elements(", &arg_name, ") * sizeof(",
                &rec_typename, "_external));\n"
            );
            match *oi {
                0 => {
                    wr!(pre;
                        "for (", &c_var_name, "_i = 0; ", &c_var_name, "_i < base_array_nr_of_elements(", &arg_name,
                        "); ", &c_var_name, "_i++) {\n",
                        in 2 {
                            &rec_typename, "_copy_to_external(((", &rec_typename, "*)(", &arg_name, ".data))[",
                            &c_var_name, "_i], ", &c_var_name, "_c89[", &c_var_name, "_i]);\n"
                        },
                        "}"
                    );
                }
                _ => {
                    wr!(pre;
                        "memset(", &c_var_name, "_c89, 0, base_array_nr_of_elements(", &arg_name, ") * sizeof(",
                        &rec_typename, "_external));"
                    );
                }
            }
            pre.nl();
            Ok(cat!("(", &rec_typename, "_external_ptr)", &c_var_name, "_c89"))
        }
        ExtArg::SIMEXTARG {
            cref: c,
            isArray: true,
            type_: t,
            isInput,
            ..
        } => {
            let arg_name = context_cref_no_prev_exp(c, &SimCodeFunction::contextFunction(), d.aux)?;
            let c_var_name = ArcStr::from(&*arg_name.replace(".", "_"));
            let c_type = ext_type(t, *isInput, true)?;
            let short_type_str = exp_type_short(t)?;
            wr!(d.vars; &c_type, " ", &c_var_name, "_c89;\n");
            let packed_arg_name: Str = if *isInput {
                if short_type_str == "integer" {
                    cat!(&c_var_name, "_packed").into()
                } else {
                    arg_name.clone()
                }
            } else {
                arg_name.clone()
            };
            wr!(pre; &c_var_name, "_c89 = data_of_", &short_type_str, "_c89_array(", &packed_arg_name, ");\n");
            Ok(cat!(&c_var_name, "_c89"))
        }
        // A protected variable: by pointer, as an output (MLS 3.7, section 12.9.1); a String or
        // external object by value.
        ExtArg::SIMEXTARG {
            cref: c,
            isInput: false,
            outputIndex: 0,
            type_: t,
            ..
        } => {
            let cr = context_cref_no_prev_exp(c, &SimCodeFunction::contextFunction(), d.aux)?;
            match &**t {
                T::T_STRING { .. } => Ok(cat!("omc_string_data(", &cr, ")")),
                T::T_COMPLEX {
                    complexClassType: State::EXTERNAL_OBJ { .. },
                    ..
                } => Ok(cr.into_owned()),
                T::T_COMPLEX {
                    complexClassType: State::RECORD { .. },
                    ..
                } => {
                    wr!(d.vars; exp_type_short(t)?, "_external ", ext_var_name(c)?, ";\n");
                    wr!(pre; exp_type_short(t)?, "_copy_to_external(", &cr, ", ", ext_var_name(c)?, ");\n");
                    Ok(cat!("(", exp_type_short(t)?, "_external_ptr)&", ext_var_name(c)?))
                }
                _ => {
                    let c_type = ext_type(t, true, false)?;
                    wr!(d.vars; &c_type, " ", ext_var_name(c)?, ";\n");
                    wr!(pre; ext_var_name(c)?, " = (", &c_type, ") ", &cr, ";\n");
                    Ok(cat!("&", ext_var_name(c)?))
                }
            }
        }
        ExtArg::SIMEXTARG {
            cref: c,
            outputIndex: 0,
            type_: t,
            ..
        } => match &**t {
            T::T_STRING { .. } => {
                let cr = context_cref_no_prev_exp(c, &SimCodeFunction::contextFunction(), d.aux)?;
                Ok(cat!("omc_string_data(", &cr, ")"))
            }
            T::T_COMPLEX {
                complexClassType: State::RECORD { .. },
                ..
            } => Ok(cat!("(", exp_type_short(t)?, "_external_ptr)&", ext_var_name(c)?)),
            _ => ext_var_name(c),
        },
        ExtArg::SIMEXTARG { cref: c, type_: t, .. } => {
            if let T::T_COMPLEX {
                complexClassType: State::RECORD { .. },
                ..
            } = &**t
            {
                Ok(cat!("(", exp_type_short(t)?, "_external_ptr)&", ext_var_name(c)?))
            } else {
                Ok(cat!("&", ext_var_name(c)?))
            }
        }
        ExtArg::SIMEXTARGEXP { exp, .. } => dae_external_c_exp(exp, &SimCodeFunction::contextFunction(), pre, d),
        ExtArg::SIMEXTARGSIZE { cref: c, exp, .. } => {
            let name = context_cref_no_prev_exp(c, &SimCodeFunction::contextFunction(), d.aux)?;
            let dim = dae_exp(exp, &SimCodeFunction::contextFunction(), pre, d)?;
            Ok(cat!("size_of_dimension_base_array(", &name, ", ", &dim, ")"))
        }
        _ => Ok(String::new()),
    }
}

pub(crate) fn ext_arg_f77(ext_arg_: &Ref<ExtArg>, pre: &mut W, d: &mut Decls) -> Result<String> {
    match &**ext_arg_ {
        // Arrays are converted to the Fortran layout in _ext variables.
        ExtArg::SIMEXTARG {
            cref: c,
            isArray: true,
            type_: t,
            ..
        } => Ok(cat!(
            "data_of_",
            exp_type_short(t)?,
            "_f77_array(",
            ext_var_name(c)?,
            ")"
        )),
        ExtArg::SIMEXTARG {
            cref: c,
            outputIndex: oi,
            type_,
            ..
        } if let T::T_INTEGER { .. } = &**type_ => {
            let suffix = match *oi {
                0 => "",
                _ => "_ext",
            };
            Ok(cat!(
                "(int*) &",
                context_cref_no_prev_exp(
                    &CR::appendStringFirstIdent(ArcStr::from(suffix), c)?,
                    &SimCodeFunction::contextFunction(),
                    d.aux
                )?
            ))
        }
        ExtArg::SIMEXTARG {
            cref: c,
            isInput: false,
            type_,
            ..
        } if let T::T_STRING { .. } = &**type_ => {
            // Writable (MLS 3.7, section 12.9.1): the value may be a shared literal.
            let s = context_cref_no_prev_exp(c, &SimCodeFunction::contextFunction(), d.aux)?;
            wr!(pre;
                "omc_string_move(&", &s, ", omc_string_new_len(omc_string_data(", &s, "), omc_string_len(", &s,
                ")));\n"
            );
            Ok(cat!("(char*)omc_string_data(", &s, ")"))
        }
        ExtArg::SIMEXTARG { cref: c, type_, .. } if let T::T_STRING { .. } = &**type_ => Ok(cat!(
            "(char*)omc_string_data(",
            context_cref_no_prev_exp(c, &SimCodeFunction::contextFunction(), d.aux)?,
            ")"
        )),
        ExtArg::SIMEXTARG {
            cref: c,
            outputIndex: oi,
            ..
        } => {
            let suffix = match *oi {
                0 => "",
                _ => "_ext",
            };
            Ok(cat!(
                "&",
                context_cref_no_prev_exp(
                    &CR::appendStringFirstIdent(ArcStr::from(suffix), c)?,
                    &SimCodeFunction::contextFunction(),
                    d.aux
                )?
            ))
        }
        ExtArg::SIMEXTARGEXP { exp, type_ } if let T::T_STRING { .. } = &**type_ => {
            let texp = dae_exp(exp, &SimCodeFunction::contextFunction(), pre, d)?;
            let tvar = temp_decl(&exp_type_from_exp_flag(exp, 8)?, d)?;
            wr!(pre; &tvar, " = ", &texp, ";\n");
            Ok(cat!("(char*)omc_string_data(", &tvar, ")"))
        }
        ExtArg::SIMEXTARGEXP { exp, .. } => dae_external_f77_exp(exp, &SimCodeFunction::contextFunction(), pre, d),
        ExtArg::SIMEXTARGSIZE { cref: c, exp, .. } => {
            // Fortran only takes references to variables, so the size needs one.
            temp_size_var_name(&mut W::buffer(), c, exp, d.aux)?;
            let size_var = temp_decl("int", d)?;
            let dim = dae_exp(exp, &SimCodeFunction::contextFunction(), pre, d)?;
            wr!(pre;
                &size_var, " = size_of_dimension_base_array(",
                context_cref_no_prev_exp(c, &SimCodeFunction::contextFunction(), d.aux)?, ", ", &dim, ");\n"
            );
            Ok(cat!("&", &size_var))
        }
        _ => Ok(String::new()),
    }
}

pub(crate) fn temp_size_var_name(w: &mut W, c: &Ref<Cr>, indices: &Ref<E>, aux_function: &mut W) -> Result<()> {
    if let E::ICONST { integer } = &**indices {
        wr!(w;
            context_cref_no_prev_exp(c, &SimCodeFunction::contextFunction(), aux_function)?, "_size_", *integer
        );
    } else {
        wr!(w; error("tempSizeVarName:UNHANDLED_EXPRESSION")?);
    }
    Ok(())
}
