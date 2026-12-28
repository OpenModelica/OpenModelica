//! Bodies of Modelica functions.

use super::prelude::*;

pub(crate) fn function_name(func: &Ref<Function>, dot_path_: bool) -> Result<String> {
    match &**func {
        Function::FUNCTION { name, .. }
        | Function::EXTERNAL_FUNCTION { name, .. }
        | Function::RECORD_CONSTRUCTOR { name, .. } => {
            if dot_path_ {
                Ok(dot_path(name))
            } else {
                Ok(underscore_path(name))
            }
        }
        _ => Ok(String::new()),
    }
}

pub(crate) fn function_bodies(w: &mut W, functions: &List<Ref<Function>>, is_simulation: bool) -> Result<()> {
    w.try_lines(functions.iter(), |w, func| function_body(w, func, is_simulation))
}

pub(crate) fn function_body(w: &mut W, func: &Ref<Function>, is_simulation: bool) -> Result<()> {
    match &**func {
        Function::FUNCTION { .. } => function_body_regular_function(w, func, is_simulation),
        Function::KERNEL_FUNCTION { .. } => function_body_kernel_function_interface(w, func),
        Function::EXTERNAL_FUNCTION { .. } => function_body_external_function(w, func, is_simulation),
        Function::RECORD_CONSTRUCTOR { .. } => function_body_record_constructor(w, func, is_simulation),
        _ => Ok(()),
    }
}

pub(crate) fn function_body_regular_function(w: &mut W, func: &Ref<Function>, is_simulation: bool) -> Result<()> {
    if let Function::FUNCTION {
        name,
        variableDeclarations,
        body,
        functionArguments,
        outVars,
        visibility,
        ..
    } = &**func
    {
        System::tmpTickReset(1);
        System::tmpTickResetIndex(0, 1);
        let fname = underscore_path(name);
        let mut l = Locals::default();
        let mut var_inits = W::buffer();
        for var in variableDeclarations.iter() {
            var_init_local(&mut W::buffer(), var, func, &mut l.d(), &mut var_inits)?;
        }
        let body_part = text(|w| {
            fun_statement(
                w,
                body,
                &F::functionBodyContext(name.clone(), functionArguments)?,
                &mut l.d(),
            )
        })?;
        if let Some(v) = outVars.iter().next() {
            wr!(l.vars; ret_var_type(v)?, " omc_ret_;\n");
        }
        let out_var_assign = text(|w| {
            for var in L::restOrEmpty(outVars.clone())?.iter() {
                var_output(w, var)?;
            }
            Ok(())
        })?;
        let free_constructed_external_objects = text(|w| {
            w.try_lines(variableDeclarations.iter(), |w, it| {
                if let Variable::VARIABLE { ty, name, .. } = &**it
                    && let T::T_COMPLEX {
                        complexClassType: State::EXTERNAL_OBJ { path: path_ext },
                        ..
                    } = &**ty
                {
                    wr!(w;
                        "omc_", underscore_path(path_ext), "_destructor(threadData,",
                        context_cref_no_prev_exp(name, &SimCodeFunction::contextFunction(), &mut l.aux)?, ");"
                    );
                }
                Ok(())
            })
        })?;
        wr!(l.vars; add_roots_temp_array()?);
        // After the other code: it resets the tmp ticks.
        let boxed_fn = if !F::funcHasParallelInOutArrays(func)? {
            text(|w| function_body_boxed(w, func, is_simulation))?
        } else {
            W::buffer()
        };
        let mut after_body = W::buffer();
        let prototype = text(|w| {
            function_prototype(
                w,
                &fname,
                functionArguments,
                outVars,
                false,
                visibility,
                is_simulation,
                false,
                &mut after_body,
            )
        })?;
        wr!(w; &l.aux, SNL);
        if let SCode::Visibility::PUBLIC { .. } = visibility {
            w.lit("DLLModelDirection");
        }
        wr!(w; SNL, &prototype, SNL, "{\n");
        w.try_indent(2, |w| {
            wr!(w;
                &l.vars, SNL,
                when (!is_simulation) { "OMC_SO();\n" },
                &var_inits, SNL,
                &body_part, SNL,
                "_return: OMC_LABEL_UNUSED\n",
                &out_var_assign, SNL,
                &free_constructed_external_objects, SNL
            );
            // Before the frees: they clear the local it is read from.
            if let Some(v) = outVars.iter().next() {
                wr!(w; "omc_ret_ = ", fun_arg_name(v)?, ";\n");
            }
            if let Some(v) = outVars.iter().next() {
                rc_retain_out(w, v)?;
            }
            wr!(w; &l.frees, SNL);
            if !outVars.is_empty() {
                w.lit("return omc_ret_;");
            } else {
                w.lit("return;");
            }
            w.soft_nl();
            Ok(())
        })?;
        wr!(w; "}\n", &after_body, SNL, &boxed_fn);
    }
    Ok(())
}

pub(crate) fn function_body_external_function(w: &mut W, func: &Ref<Function>, is_simulation: bool) -> Result<()> {
    if let Function::EXTERNAL_FUNCTION {
        name,
        outVars,
        variableDeclarations,
        funArgs,
        visibility,
        info,
        dynamicLoad,
        extName,
        language,
        ..
    } = &**func
    {
        System::tmpTickReset(1);
        System::tmpTickResetIndex(0, 1);
        let fname = underscore_path(name);
        let mut pre = W::buffer();
        let mut l = Locals::default();
        let mut output_alloc = W::buffer();
        let call_part = text(|w| ext_fun_call(w, func, &mut pre, &mut l.d()))?;
        for var in variableDeclarations.iter() {
            var_init(var, "", &mut l.d(), &mut output_alloc)?;
        }
        let out_var_assign = text(|w| {
            for var in L::restOrEmpty(outVars.clone())?.iter() {
                var_output(w, var)?;
            }
            Ok(())
        })?;
        if let Some(v) = outVars.iter().next() {
            wr!(l.vars; ret_var_type(v)?, " omc_ret_;\n");
        }
        wr!(l.vars; add_roots_temp_array()?);
        // After the other code: it resets the tmp ticks.
        let boxed_fn = text(|w| function_body_boxed(w, func, is_simulation))?;
        let mut after_body = W::buffer();
        let prototype = text(|w| {
            function_prototype(
                w,
                &fname,
                funArgs,
                outVars,
                false,
                visibility,
                is_simulation,
                false,
                &mut after_body,
            )
        })?;
        let fn_body = text(|w| {
            wr!(w; &l.aux, SNL, &prototype, SNL, "{\n");
            w.try_indent(2, |w| {
                wr!(w;
                    &l.vars, SNL,
                    "jmp_buf omc_ext_jmp_, *omc_ext_old_ = threadData->externalJumpBuffer;\n"
                    "size_t omc_ext_strings_ = omc_external_strings_mark();\n"
                    "int omc_ext_threw_ = 0;\n",
                    @modelica_line(info), SNL,
                    "threadData->externalJumpBuffer = &omc_ext_jmp_;\n"
                    "if (setjmp(omc_ext_jmp_) == 0) {\n",
                    in 2 {
                        &output_alloc, SNL,
                        &pre, SNL,
                        &call_part, SNL,
                        &out_var_assign, SNL
                    },
                    "} else {\n"
                    "  omc_ext_threw_ = 1;\n"
                    "}\n"
                    "_return: OMC_LABEL_UNUSED\n"
                    "threadData->externalJumpBuffer = omc_ext_old_;\n"
                    "omc_external_strings_release(omc_ext_strings_);\n"
                    "if (omc_ext_threw_) {\n"
                    "  OMC_EXTERNAL_ERROR();\n"
                    "}\n"
                );
                // Before the frees: they clear the local it is read from.
                if let Some(v) = outVars.iter().next() {
                    wr!(w; "omc_ret_ = ", fun_arg_name(v)?, ";\n");
                }
                if let Some(v) = outVars.iter().next() {
                    rc_retain_out(w, v)?;
                }
                wr!(w; &l.frees, SNL);
                if let Some([x]) = elems(outVars)
                    && let Variable::VARIABLE { ty, .. } = &**x
                    && let T::T_COMPLEX {
                        complexClassType: State::EXTERNAL_OBJ { path: ext_obj_path },
                        ..
                    } = &**ty
                {
                    wr!(w;
                        "if (!omc_ret_) {\n",
                        in 2 {
                            "FILE_INFO info = {", info_args(info)?, "};\n"
                            "omc_assert(threadData, info, \"The constructor of external object %s failed.\", \"",
                            Util::escapeModelicaStringToCString(ArcStr::from(&*dot_path(ext_obj_path))), "\");\n"
                        },
                        "}"
                    );
                }
                w.soft_nl();
                if !outVars.is_empty() {
                    w.lit("return omc_ret_;");
                } else {
                    w.lit("return;");
                }
                w.soft_nl();
                Ok(())
            })?;
            wr!(w; "}\n", &after_body);
            Ok(())
        })?;
        wr!(w;
            when (*dynamicLoad) {
                "ptrT_", ext_function_name(extName, language)?, " ptr_", ext_function_name(extName, language)?,
                "=NULL;"
            },
            SNL,
            &fn_body, SNL,
            &boxed_fn
        );
    }
    Ok(())
}

pub(crate) fn function_body_record_constructor(w: &mut W, func: &Ref<Function>, is_simulation: bool) -> Result<()> {
    if let Function::RECORD_CONSTRUCTOR {
        name, locals, funArgs, ..
    } = &**func
    {
        System::tmpTickReset(1);
        let mut l = Locals::default();
        let mut var_inits = W::buffer();
        let fname = underscore_path(name);
        let struct_type = fname.clone();
        let struct_var = temp_decl(&struct_type, &mut l.d())?;
        for var in locals.iter() {
            var_init_record(&mut W::buffer(), var, &struct_var, &mut l.d(), &mut var_inits)?;
        }
        let boxed_fn = text(|w| function_body_boxed(w, func, is_simulation))?;
        wr!(l.vars; &struct_type, " omc_ret_;\n");
        wr!(w;
            &l.aux, SNL,
            &fname, " omc", if flag(&Flags::OMC_RELOCATABLE_FUNCTIONS)? { "impl" } else { "" }, "_", &fname,
            "(threadData_t *threadData"
        );
        for it in funArgs.iter() {
            if let Variable::VARIABLE { ty, name, .. } = &**it {
                wr!(w; ", ", exp_type_array_if(ty)?, " omc_", U::cref_str(name)?);
            }
        }
        wr!(w; ")\n" "{\n");
        w.try_indent(2, |w| {
            wr!(w; &l.vars, SNL);
            w.try_iter(funArgs.iter(), "", |w, it| {
                if let Variable::VARIABLE { ty, name, .. } = &**it {
                    rc_assign_retain(
                        w,
                        &exp_type_array_if(ty)?,
                        &cat!(&struct_var, "._", U::cref_str(name)?),
                        &cat!("omc_", U::cref_str(name)?),
                    )?;
                }
                Ok(())
            })?;
            wr!(w;
                SNL,
                "omc_ret_ = ", &struct_var, ";\n",
                @rc_disown(&struct_type, &struct_var), &l.frees, SNL,
                "return omc_ret_;\n"
            );
            Ok(())
        })?;
        wr!(w;
            "}\n",
            when (flag(&Flags::OMC_RELOCATABLE_FUNCTIONS)?) {
                "omctd_", &fname, " omc_", &fname, " = omcimpl_", &fname, ";"
            },
            SNL,
            NL,
            &boxed_fn
        );
    }
    Ok(())
}

pub(crate) fn var_init_record(
    w: &mut W,
    var: &Ref<Variable>,
    prefix: &str,
    d: &mut Decls,
    var_inits: &mut W,
) -> Result<()> {
    match &**var {
        Variable::VARIABLE {
            parallelism: DAE::VarParallelism::NON_PARALLEL { .. },
            name,
            instDims,
            value,
            ty,
            ..
        } => {
            let var_name = cat!(prefix, "._", U::cref_str(name)?);
            init_record_members(var_inits, var, d)?;
            let inst_dims_init = join(instDims.iter(), ", ", |dim| {
                Ok(cat!(
                    "(_index_t)",
                    dimension(
                        dim,
                        &F::appendCurrentCrefPrefix(
                            &SimCodeFunction::contextFunction(),
                            &ArcStr::from(&*cat!(prefix, "."))
                        )?,
                        var_inits,
                        d
                    )?
                ))
            })?;
            if instDims.is_empty() {
                if let Some(exp) = value {
                    let default_value = txt!(
                        &var_name,
                        " = ",
                        dae_exp(
                            exp,
                            &F::appendCurrentCrefPrefix(
                                &SimCodeFunction::contextFunction(),
                                &ArcStr::from(&*cat!(prefix, "."))
                            )?,
                            var_inits,
                            d
                        )?,
                        ";\n"
                    );
                    wr!(var_inits; &default_value);
                    w.lit(" ");
                }
            } else {
                let default_alloc = txt!(
                    array_alloc(
                        &exp_type_short(ty)?,
                        &cat!("&", &var_name),
                        instDims.len(),
                        &inst_dims_init
                    )?,
                    NL
                );
                let default_value = text(|w| {
                    var_alloc_default_value(
                        w,
                        var,
                        &F::appendCurrentCrefPrefix(
                            &SimCodeFunction::contextFunction(),
                            &ArcStr::from(&*cat!(prefix, ".")),
                        )?,
                        &var_name,
                        &default_alloc,
                        d,
                        var_inits,
                    )
                })?;
                wr!(var_inits; &default_value);
            }
        }
        Variable::FUNCTION_PTR { .. } => {}
        _ => {
            wr!(w; error("Unknown local variable type in record")?);
        }
    }
    Ok(())
}

pub(crate) fn function_body_boxed(w: &mut W, func: &Ref<Function>, is_simulation: bool) -> Result<()> {
    match &**func {
        Function::FUNCTION {
            name,
            functionArguments,
            outVars,
            visibility,
            ..
        } => {
            if !F::isBoxedFunction(func) {
                function_body_boxed_impl(w, name, functionArguments, outVars, visibility, is_simulation)?;
            }
        }
        Function::EXTERNAL_FUNCTION {
            name,
            funArgs,
            outVars,
            visibility,
            ..
        } => {
            if !F::isBoxedFunction(func) {
                function_body_boxed_impl(w, name, funArgs, outVars, visibility, is_simulation)?;
            }
        }
        Function::RECORD_CONSTRUCTOR { .. } => {
            box_record_constructor(w, func, is_simulation)?;
        }
        _ => {}
    }
    Ok(())
}

pub(crate) fn function_body_boxed_impl(
    w: &mut W,
    name: &Ref<Path>,
    funargs: &List<Ref<Variable>>,
    outvars: &List<Ref<Variable>>,
    visibility: &SCode::Visibility,
    is_simulation: bool,
) -> Result<()> {
    System::tmpTickReset(1);
    System::tmpTickResetIndex(0, 1);
    let fname = underscore_path(name);
    let mut var_decls = W::buffer();
    let mut var_frees = W::buffer();
    let mut var_box = W::buffer();
    let mut var_unbox = W::buffer();
    let mut aux_function = W::buffer();
    let args = join(funargs.iter(), "", |arg| {
        Ok(cat!(
            ", ",
            fun_arg_unbox(
                arg,
                &mut Decls::new(&mut var_decls, &mut var_frees, &mut aux_function),
                &mut var_box
            )?
        ))
    })?;
    let mut output_alloc_ignore = W::buffer();
    let mut var_frees_ignore = W::buffer();
    let mut aux_function_ignore = W::buffer();
    let outputs = text(|w| {
        w.try_iter_empty(L::restOrEmpty(outvars.clone())?.iter(), None, |w, var| {
            match &**var {
                Variable::VARIABLE { ty, instDims, .. } => {
                    if mmc_constructor_type(&Types::liftTypeWithDims(ty.clone(), instDims.clone())?)? {
                        var_init(
                            var,
                            "",
                            &mut Decls::new(&mut var_decls, &mut var_frees_ignore, &mut aux_function_ignore),
                            &mut output_alloc_ignore,
                        )?;
                        wr!(w; ", &", fun_arg_name(var)?);
                    } else {
                        wr!(w; ", out", fun_arg_name(var)?);
                    }
                }
                Variable::FUNCTION_PTR { .. } => {
                    wr!(w; ", out", fun_arg_name(var)?);
                }
            }
            Ok(())
        })
    })?
    .into_string();
    let mut retvar = W::buffer();
    if outvars.is_empty() {
    } else if let Some(v) = outvars.iter().next()
        && let Variable::VARIABLE { ty, instDims, .. } = &**v
    {
        var_init(
            v,
            "",
            &mut Decls::new(&mut var_decls, &mut var_frees_ignore, &mut aux_function_ignore),
            &mut output_alloc_ignore,
        )?;
        let out = cat!("out", fun_arg_name(v)?);
        fun_arg_box(
            &out,
            &fun_arg_name(v)?,
            "",
            &Types::liftTypeWithDims(ty.clone(), instDims.clone())?,
            &mut var_unbox,
            &mut Decls::new(&mut var_decls, &mut var_frees, &mut aux_function_ignore),
        )?;
        if mmc_constructor_type(&Types::liftTypeWithDims(ty.clone(), instDims.clone())?)? {
            wr!(var_decls; "modelica_metatype ", &out, ";\n");
            wr!(retvar; &out);
        } else {
            wr!(retvar; fun_arg_name(v)?);
        }
    } else if let Some(v) = outvars.iter().next() {
        var_init(
            v,
            "",
            &mut Decls::new(&mut var_decls, &mut var_frees_ignore, &mut aux_function_ignore),
            &mut output_alloc_ignore,
        )?;
        wr!(retvar; fun_arg_name(v)?);
    }
    for var in L::restOrEmpty(outvars.clone())?.iter() {
        if let Variable::VARIABLE { ty, instDims, .. } = &**var {
            let arg = fun_arg_name(var)?;
            fun_arg_box(
                &cat!("*out", &arg),
                &arg,
                &cat!("out", &arg),
                &Types::liftTypeWithDims(ty.clone(), instDims.clone())?,
                &mut var_unbox,
                &mut Decls::new(&mut var_decls, &mut var_frees, &mut aux_function_ignore),
            )?;
        }
    }
    let mut after_body = W::buffer();
    let prototype = text(|w| {
        function_prototype(
            w,
            &fname,
            funargs,
            outvars,
            true,
            visibility,
            is_simulation,
            false,
            &mut after_body,
        )
    })?;
    wr!(w; &aux_function, SNL, &prototype, SNL, "{\n");
    w.try_indent(2, |w| {
        wr!(w; &var_decls, SNL, add_roots_temp_array()?, SNL, &var_box, SNL);
        if let Some(v) = outvars.iter().next() {
            wr!(w; fun_arg_name(v)?, " = ");
        }
        wr!(w;
            "omc_", &fname, "(threadData", &args, &outputs, ");\n",
            &var_unbox, SNL,
            &var_frees, SNL
        );
        if !outvars.is_empty() {
            wr!(w; "return ", &retvar, ";");
        } else {
            w.lit("return;");
        }
        w.soft_nl();
        Ok(())
    })?;
    wr!(w; "}\n", &after_body);
    Ok(())
}

pub(crate) fn box_record_constructor(w: &mut W, func: &Ref<Function>, is_simulation: bool) -> Result<()> {
    let mut aux_function = W::buffer();
    if let Function::RECORD_CONSTRUCTOR {
        name,
        funArgs,
        visibility,
        ..
    } = &**func
    {
        System::tmpTickReset(1);
        let fname = underscore_path(name);
        let fun_args_str = join(funArgs.iter(), "", |var| match &**var {
            Variable::VARIABLE { name, .. } => Ok(cat!(
                ", ",
                context_cref_no_prev_exp(name, &SimCodeFunction::contextFunction(), &mut aux_function)?
            )),
            Variable::FUNCTION_PTR { name, .. } => Ok(cat!(", ", name)),
        })?;
        let start = dae_exp_meta_helper_box_start(F::incrementInt(funArgs.len(), 1))?;
        if !is_simulation {
            if let SCode::Visibility::PROTECTED { .. } = visibility {
                w.lit("PROTECTED_FUNCTION_STATIC ");
            }
        }
        wr!(w;
            "modelica_metatype boxptr", if flag(&Flags::OMC_RELOCATABLE_FUNCTIONS)? { "impl" } else { "" }, "_",
            &fname, "(threadData_t *threadData"
        );
        for var in funArgs.iter() {
            wr!(w; ", ", fun_arg_boxed_definition(var)?);
        }
        wr!(w;
            ")\n"
            "{\n",
            in 2 { "return omc_mk_box", &start, "3, &", &fname, "__desc", &fun_args_str, ");\n" },
            "}\n",
            when (flag(&Flags::OMC_RELOCATABLE_FUNCTIONS)?) {
                "boxptrtd_", &fname, " boxptr_", &fname, " = boxptrimpl_", &fname, ";"
            }
        );
    }
    Ok(())
}

pub(crate) fn fun_arg_unbox(var: &Ref<Variable>, d: &mut Decls, var_box: &mut W) -> Result<String> {
    match &**var {
        Variable::VARIABLE {
            ty,
            parallelism: DAE::VarParallelism::PARGLOBAL { .. },
            ..
        } if let T::T_ARRAY { .. } = &**ty => {
            error("Trying to generate a boxed function with non protected parglobal array.")
        }
        Variable::VARIABLE {
            ty,
            parallelism: DAE::VarParallelism::PARLOCAL { .. },
            ..
        } if let T::T_ARRAY { .. } = &**ty => {
            error("Trying to generate a boxed function with non protected parlocal array.")
        }
        Variable::VARIABLE { name, ty, .. } => {
            let var_name = context_cref_no_prev_exp(name, &SimCodeFunction::contextFunction(), d.aux)?;
            unbox_variable(&var_name, ty, var_box, d)
        }
        Variable::FUNCTION_PTR { name, .. } => Ok(cat!("_", System::unquoteIdentifier(name.clone()))),
    }
}

pub(crate) fn unbox_variable(var_name: &str, var_type_: &Ref<T>, pre: &mut W, d: &mut Decls) -> Result<String> {
    match &**var_type_ {
        T::T_STRING { .. } => Ok(cat!("omc_unbox_string(", var_name, ")")),
        T::T_COMPLEX {
            complexClassType: State::EXTERNAL_OBJ { .. },
            ..
        }
        | T::T_METAPOLYMORPHIC { .. }
        | T::T_METABOXED { .. } => Ok(var_name.to_string()),
        T::T_COMPLEX {
            complexClassType: State::RECORD { .. },
            ..
        } => unbox_record(var_name, var_type_, pre, d),
        T::T_ARRAY { .. } => Ok(cat!("*((base_array_t*)", var_name, ")")),
        _ => {
            let short_type = mmc_type_short(var_type_)?;
            let ty = cat!("modelica_", &short_type);
            let tmp_var = temp_decl(&ty, d)?;
            wr!(pre; &tmp_var, " = omc_unbox_", &short_type, "(", var_name, ");\n");
            Ok(tmp_var)
        }
    }
}

pub(crate) fn unbox_record(record_var: &str, ty: &Ref<T>, pre: &mut W, d: &mut Decls) -> Result<String> {
    if let T::T_COMPLEX {
        complexClassType: State::RECORD { path },
        varLst: vars,
        ..
    } = &**ty
    {
        // The members are read out of the box and not retained, so this record has nothing to
        // release.
        let mut borrowed = W::buffer();
        let tmp_var = temp_decl(&underscore_path(path), &mut Decls::new(d.vars, &mut borrowed, d.aux))?;
        pre.try_iter_idx(vars.iter(), 2, "\n", |w, offset, it| {
            let untag_tmp = temp_decl("modelica_metatype", d)?;
            let mut unbox_buf = W::buffer();
            let unbox_str = unbox_variable(&untag_tmp, &it.ty, &mut unbox_buf, d)?;
            wr!(w;
                &untag_tmp, " = (OMC_BOX_FIELD(", record_var, ", ", offset, "));\n",
                &unbox_buf, SNL,
                &tmp_var, "._", System::unquoteIdentifier(it.name.clone()), " = ", &unbox_str, ";"
            );
            Ok(())
        })?;
        Ok(tmp_var)
    } else {
        Ok(String::new())
    }
}

pub(crate) fn fun_arg_box(
    out_name: &str,
    var_name: &str,
    condition: &str,
    ty: &Ref<T>,
    var_unbox: &mut W,
    d: &mut Decls,
) -> Result<ArcStr> {
    let constructor_type = mmc_constructor_type(ty)?;
    if constructor_type {
        let constructor = mmc_constructor(ty, var_name, var_unbox, d)?;
        if condition.is_empty() {
            wr!(var_unbox; out_name, " = ", &constructor, ";\n");
        } else {
            wr!(var_unbox; "if (", condition, ") { ", out_name, " = ", &constructor, "; }\n");
        }
        Ok(ArcStr::from(out_name))
    } else {
        wr!(var_unbox; "/* skip box ", var_name, "; ", TypesDump::unparseType(ty.clone())?, " */\n");
        Ok(ArcStr::from(var_name))
    }
}

pub(crate) fn mmc_constructor_type(ty: &Ref<T>) -> Result<bool> {
    match &**ty {
        T::T_INTEGER { .. }
        | T::T_BOOL { .. }
        | T::T_REAL { .. }
        | T::T_ENUMERATION { .. }
        | T::T_ARRAY { .. }
        | T::T_COMPLEX {
            complexClassType: State::RECORD { .. },
            ..
        }
        | T::T_STRING { .. } => Ok(true),
        _ => Ok(false),
    }
}

pub(crate) fn mmc_constructor(ty: &Ref<T>, var_name: &str, pre: &mut W, d: &mut Decls) -> Result<String> {
    match &**ty {
        T::T_INTEGER { .. } | T::T_BOOL { .. } => Ok(cat!("omc_mk_icon(", var_name, ")")),
        T::T_REAL { .. } => Ok(cat!("omc_mk_rcon(", var_name, ")")),
        T::T_STRING { .. } => Ok(cat!("omc_mk_string(", var_name, ")")),
        T::T_ENUMERATION { .. } => Ok(cat!("omc_mk_icon(", var_name, ")")),
        T::T_ARRAY { .. } => Ok(cat!("omc_mk_modelica_array(", var_name, ")")),
        T::T_COMPLEX {
            complexClassType: State::RECORD { path },
            varLst: vars,
            ..
        } => {
            let var_count = dae_exp_meta_helper_box_start(F::incrementInt(vars.len(), 1))?;
            let vars_str = join(vars.iter(), "", |it| {
                let tmp = temp_decl("modelica_metatype", d)?;
                let varname = record_member(var_name, &it.name);
                Ok(cat!(", ", fun_arg_box(&tmp, &varname, "", &it.ty, pre, d)?))
            })?;
            Ok(cat!(
                "omc_mk_box",
                &var_count,
                "3, &",
                underscore_path(path),
                "__desc",
                &vars_str,
                ")"
            ))
        }
        T::T_COMPLEX { .. } => Ok(cat!("omc_mk_box(", var_name, ")")),
        _ => Ok(String::new()),
    }
}

/// var_init, except that a small array of constant size (stackArrayLength) is stored on the
/// stack. Array assignments copy, so its data never outlives the function; temporaries may share
/// it, so the dimensions are an immortal reference-counted block.
pub(crate) fn var_init_local(
    w: &mut W,
    var: &Ref<Variable>,
    func: &Ref<Function>,
    d: &mut Decls,
    var_inits: &mut W,
) -> Result<()> {
    if let Variable::VARIABLE {
        name,
        ty,
        instDims,
        value,
        ..
    } = &**var
    {
        let n = U::stackArrayLength(var, func)?;
        if U::stackArrayLength(var, func)? > 0 {
            let var_name = context_cref_no_prev_exp(name, &SimCodeFunction::contextFunction(), d.aux)?;
            let ty = exp_type_short(ty)?;
            wr!(d.vars;
                "modelica_", &ty, " ", &var_name, "_data[", n, "];\n"
                "static struct { mmc_uint_t rc; _index_t d[", instDims.len(), "]; } ", &var_name,
                "_dims = { OMC_RC_IMMORTAL, {"
            );
            d.vars.try_iter(instDims.iter(), ", ", |w, d_| {
                if let Dimension::DIM_INTEGER { integer } = &**d_ {
                    wr!(w; *integer);
                }
                Ok(())
            })?;
            wr!(d.vars;
                "} };\n",
                &ty, "_array ", &var_name, " = {.ndims = ", instDims.len(), ", .dim_size = ", &var_name,
                "_dims.d, .data = ", &var_name, "_data, .flexible = 0, .owns_data = 0};\n"
            );
            if let Some(rhs_exp) = value {
                let mut pre = W::buffer();
                let rhs = dae_exp(rhs_exp, &SimCodeFunction::contextFunction(), &mut pre, d)?;
                wr!(var_inits; &pre, &ty, "_array_copy_data(", &rhs, ", ", &var_name, ");\n");
            } else {
                wr!(var_inits; "memset(", &var_name, "_data, 0, sizeof(", &var_name, "_data));\n");
            }
        } else {
            wr!(w; var_init(var, "", d, var_inits)?);
        }
    } else {
        wr!(w; var_init(var, "", d, var_inits)?);
    }
    Ok(())
}

pub(crate) fn var_init(var: &Ref<Variable>, out_struct: &str, d: &mut Decls, var_inits: &mut W) -> Result<Str> {
    match &**var {
        Variable::VARIABLE {
            parallelism: DAE::VarParallelism::NON_PARALLEL { .. },
            name,
            instDims,
            ty,
            value,
            bind_from_outside,
            kind,
        } => {
            let var_name = context_cref_no_prev_exp(name, &SimCodeFunction::contextFunction(), d.aux)?;
            let type_name_full = var_type(var)?;
            let init_var = match &*type_name_full {
                "modelica_metatype" | "modelica_string" => " = NULL",
                _ => "",
            };
            if out_struct.is_empty() {
                wr!(d.vars; &type_name_full, " ", &var_name);
                if !rc_kind(&type_name_full)?.is_empty() {
                    wr!(d.vars; rc_zero_init(&type_name_full)?);
                } else {
                    wr!(d.vars; init_var);
                }
                d.vars.lit(";\n");
            }
            if out_struct.is_empty() {
                rc_release(d.frees, &type_name_full, &var_name)?;
            }
            if instDims.is_empty() {
                if Expression::isRecordType(ty) {
                    record_var_alloc_init(
                        var_inits,
                        value,
                        name,
                        *bind_from_outside,
                        ty,
                        &SimCodeFunction::contextFunction(),
                        d,
                    )?;
                } else {
                    simple_var_init(
                        var_inits,
                        &type_name_full,
                        value,
                        name,
                        *bind_from_outside,
                        &SimCodeFunction::contextFunction(),
                        d,
                    )?;
                }
            } else {
                array_var_alloc_init(
                    var_inits,
                    name,
                    ty,
                    instDims,
                    value,
                    *bind_from_outside,
                    kind,
                    &SimCodeFunction::contextFunction(),
                    d,
                )?;
            }
            Ok("".into())
        }
        Variable::VARIABLE { .. } => par_var_init(var, d, var_inits),
        Variable::FUNCTION_PTR { name, defaultValue, .. } => {
            wr!(d.vars; "modelica_fnptr _", System::unquoteIdentifier(name.clone()), ";\n");
            let var_init_text = if let Some(exp) = defaultValue {
                let v = dae_exp(exp, &SimCodeFunction::contextFunction(), var_inits, d)?;
                txt!("_", System::unquoteIdentifier(name.clone()), " = ", &v, ";\n")
            } else {
                W::buffer()
            };
            wr!(var_inits; &var_init_text);
            Ok("".into())
        }
    }
}

pub(crate) fn var_alloc_default_value(
    w: &mut W,
    var: &Ref<Variable>,
    ctx: &Context,
    lhs_var_name: &str,
    alloc_no_default: &W,
    d: &mut Decls,
    var_inits: &mut W,
) -> Result<()> {
    if let Variable::VARIABLE { value, ty, name, .. } = &**var {
        match value {
            Some(x) if let E::CREF { componentRef: cr, .. } = &**x => {
                wr!(w;
                    "copy_", exp_type_short(ty)?, "_array(", context_cref(cr, ctx, var_inits, d, "")?, ", &",
                    lhs_var_name, ");\n"
                );
            }
            Some(x)
                if let E::ARRAY { ty, array, scalar } = &**x
                    && let T::T_ARRAY { ty: ty2, .. } = &**ty
                    && let T::T_COMPLEX {
                        complexClassType: record_state,
                        ..
                    } = &**ty2 =>
            {
                wr!(var_inits; alloc_no_default);
                let var_name = context_cref_no_prev_exp(name, ctx, d.aux)?;
                let rec_name = underscore_path(&ClassInfUtil::getStateName(record_state));
                let mut pre = W::buffer();
                let params = text(|w| {
                    w.try_iter_idx(array.iter(), 1, "\n", |w, i1, e| {
                        let prefix: Str = if *scalar {
                            cat!("(", exp_type_from_exp_modelica(e)?, ")").into()
                        } else {
                            "&".into()
                        };
                        wr!(w;
                            &rec_name, "_array_get(", &var_name, ", 1, ", i1, ") = ", &prefix,
                            dae_exp(e, ctx, &mut pre, d)?, ";"
                        );
                        Ok(())
                    })
                })?;
                wr!(w; &pre, SNL, &params);
            }
            // Shared literals are copied: an array output that points to one could be assigned to.
            Some(arr) if let E::SHARED_LITERAL { .. } = &**arr => {
                let array_exp = dae_exp(arr, ctx, var_inits, d)?;
                wr!(w; "copy_", exp_type_short(ty)?, "_array(", &array_exp, ", &", lhs_var_name, ");\n");
            }
            Some(arr) if let E::ARRAY { .. } = &**arr => {
                let array_exp = dae_exp(arr, ctx, var_inits, d)?;
                wr!(w; "copy_", exp_type_short(ty)?, "_array(", &array_exp, ", &", lhs_var_name, ");\n");
            }
            Some(exp) => {
                wr!(w; lhs_var_name, " = ", dae_exp(exp, ctx, var_inits, d)?, ";\n");
            }
            _ => {
                wr!(var_inits; alloc_no_default);
            }
        }
    }
    Ok(())
}

pub(crate) fn var_output(w: &mut W, var: &Ref<Variable>) -> Result<()> {
    match &**var {
        Variable::FUNCTION_PTR { .. } => {
            wr!(w;
                "if (out", fun_arg_name(var)?, ") { *out", fun_arg_name(var)?, " = (modelica_fnptr)",
                fun_arg_name(var)?, "; }\n"
            );
        }
        // Without dim_size the output has unknown dimensions, and the array is copied.
        Variable::VARIABLE { ty, .. } if let T::T_ARRAY { .. } = &**ty => {
            wr!(w;
                "if (out", fun_arg_name(var)?, ") { if (out", fun_arg_name(var)?, "->dim_size == NULL) {copy_",
                exp_type_short(ty)?, "_array(", fun_arg_name(var)?, ", out", fun_arg_name(var)?, ");} else {",
                exp_type_short(ty)?, "_array_copy_data(", fun_arg_name(var)?, ", *out", fun_arg_name(var)?,
                ");} }\n"
            );
        }
        Variable::VARIABLE {
            parallelism: DAE::VarParallelism::PARGLOBAL { .. },
            instDims,
            ty,
            ..
        } => {
            if instDims.is_empty() {
                wr!(w;
                    "if (out", fun_arg_name(var)?, ") { *out", fun_arg_name(var)?, " = ", fun_arg_name(var)?,
                    "; }\n"
                );
            } else {
                wr!(w;
                    "if (out", fun_arg_name(var)?, ") {\n",
                    in 2 {
                        "if (out", fun_arg_name(var)?, "->dim_size == NULL) {\n"
                        "  omc_assert(threadData, omc_dummyFileInfo, \"Unknown size parallel array.\");\n"
                        "}\n"
                        "else {\n",
                        in 2 {
                            exp_type_short(ty)?, "_array_copy_data(", fun_arg_name(var)?, ", *out",
                            fun_arg_name(var)?, ");\n"
                        },
                        "}\n"
                    },
                    "}\n"
                );
            }
        }
        Variable::VARIABLE { ty, instDims, .. }
            if let T::T_STRING { .. } = &**ty
                && instDims.is_empty() =>
        {
            if !rc_kind("modelica_string")?.is_empty() {
                wr!(w;
                    "if (out", fun_arg_name(var)?, ") { omc_string_move(out", fun_arg_name(var)?, ", ",
                    fun_arg_name(var)?, "); omc_string_disown(", fun_arg_name(var)?, "); }\n"
                );
            } else {
                wr!(w;
                    "if (out", fun_arg_name(var)?, ") { *out", fun_arg_name(var)?, " = ", fun_arg_name(var)?,
                    "; }\n"
                );
            }
        }
        Variable::VARIABLE { ty, instDims, .. }
            if let T::T_COMPLEX {
                complexClassType: State::RECORD { .. },
                ..
            } = &**ty
                && instDims.is_empty() =>
        {
            let rec_ty = var_type(var)?;
            if !rc_kind(&rec_ty)?.is_empty() {
                wr!(w;
                    "if (out", fun_arg_name(var)?, ") { ", &rec_ty, "_release((*out", fun_arg_name(var)?,
                    ")); *out", fun_arg_name(var)?, " = ", fun_arg_name(var)?, "; ", &rec_ty, "_disown(",
                    fun_arg_name(var)?, "); }\n"
                );
            } else {
                wr!(w;
                    "if (out", fun_arg_name(var)?, ") { *out", fun_arg_name(var)?, " = ", fun_arg_name(var)?,
                    "; }\n"
                );
            }
        }
        Variable::VARIABLE { instDims, ty, .. } => {
            if instDims.is_empty() {
                wr!(w;
                    "if (out", fun_arg_name(var)?, ") { *out", fun_arg_name(var)?, " = ", fun_arg_name(var)?,
                    "; }\n"
                );
            } else {
                wr!(w;
                    "if (out", fun_arg_name(var)?, ") { if (out", fun_arg_name(var)?, "->dim_size == NULL) {copy_",
                    exp_type_short(ty)?, "_array(", fun_arg_name(var)?, ", out", fun_arg_name(var)?, ");} else {",
                    exp_type_short(ty)?, "_array_copy_data(", fun_arg_name(var)?, ", *out", fun_arg_name(var)?,
                    ");} }\n"
                );
            }
        }
    }
    Ok(())
}

pub(crate) fn init_record_members(w: &mut W, var: &Ref<Variable>, d: &mut Decls) -> Result<()> {
    if let Variable::VARIABLE { ty, name, .. } = &**var
        && let T::T_COMPLEX {
            complexClassType: State::RECORD { .. },
            varLst,
            ..
        } = &**ty
    {
        let mut pre = W::buffer();
        let mut ctor_suffix = W::buffer();
        let var_name = context_cref_no_prev_exp(name, &SimCodeFunction::contextFunction(), d.aux)?;
        let type_name = var_type(var)?;
        let ctor_additional_inputs = text(|w| {
            w.try_iter_empty(varLst.iter().zip(1..), None, |w, (sv, i1)| {
                wr!(w;
                    record_init_outside_bindings(
                        sv, i1, &mut ctor_suffix, &SimCodeFunction::contextFunction(), &mut pre, d
                    )?
                );
                Ok(())
            })
        })?
        .into_string();
        wr!(w;
            &pre, SNL,
            &type_name, &ctor_suffix, "_construct(threadData, ", &var_name, &ctor_additional_inputs, ");\n"
        );
    }
    Ok(())
}
