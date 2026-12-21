//! Parallel functions, kernels and parfor loops.

use super::prelude::*;

pub(crate) fn function_headers_par_modelica(
    w: &mut W,
    file_prefix: &ArcStr,
    functions: &List<Ref<Function>>,
) -> Result<()> {
    wr!(w;
        "#ifndef ", System::makeC89Identifier(file_prefix.clone()), "__H\n"
        "#define ", System::makeC89Identifier(file_prefix.clone()), "__H\n"
        "//#include \"helper.cl\"\n"
        "\n",
        @parallel_function_headers_impl(functions), SNL,
        "\n"
        "#endif\n"
        "\n",
        NL
    );
    Ok(())
}

pub(crate) fn function_header_parallel_impl(
    fname: &str,
    fargs: &List<Ref<Variable>>,
    out_vars: &List<Ref<Variable>>,
) -> Result<String> {
    let mut fargs_str = W::buffer();
    wr!(fargs_str; join(fargs.iter(), ", ", |var| fun_arg_definition_kernel_function_interface(var))?);
    if out_vars.is_empty() {
        Ok(cat!("void omc_", fname, "(", &fargs_str, ")"))
    } else if let ListNode::Cons { head: fvar, tail: rest } = &**out_vars {
        let rettype = var_type(fvar)?;
        if !rest.is_empty() {
            wr!(fargs_str;
                ", ", join(rest.iter(), ", ", |var| tuple_outfun_arg_definition_kernel_function_interface(var))?
            );
        }
        Ok(cat!(&rettype, " omc_", fname, "(", &fargs_str, ")"))
    } else {
        error("functionHeaderParallelImpl failed")
    }
}

pub(crate) fn function_header_kernel_function_interface(
    fname: &str,
    fargs: &List<Ref<Variable>>,
    out_vars: &List<Ref<Variable>>,
) -> Result<String> {
    Ok(cat!(
        function_header_kernel_function_interface_prototype(fname, fargs, out_vars)?,
        ";"
    ))
}

pub(crate) fn function_header_kernel_function_interface_prototype(
    fname: &str,
    fargs: &List<Ref<Variable>>,
    out_vars: &List<Ref<Variable>>,
) -> Result<String> {
    let mut fargs_str = W::buffer();
    fargs_str.lit("threadData_t *threadData");
    if !fargs.is_empty() {
        wr!(fargs_str; ", ", join(fargs.iter(), ", ", |var| fun_arg_definition_kernel_function_interface(var))?);
    }
    if out_vars.is_empty() {
        Ok(cat!("void omc_", fname, "(", &fargs_str, ")"))
    } else if let ListNode::Cons { head: fvar, tail: rest } = &**out_vars {
        let rettype = var_type(fvar)?;
        if !rest.is_empty() {
            wr!(fargs_str;
                ", ", join(rest.iter(), ", ", |var| tuple_outfun_arg_definition_kernel_function_interface(var))?
            );
        }
        Ok(cat!(&rettype, " omc_", fname, "(", &fargs_str, ")"))
    } else {
        error("functionHeaderKernelFunctionInterfacePrototype failed")
    }
}

pub(crate) fn fun_arg_definition_kernel_function_interface(var: &Ref<Variable>) -> Result<String> {
    if let Variable::VARIABLE { .. } = &**var {
        Ok(cat!(var_type(var)?, " ", fun_arg_name(var)?))
    } else {
        error("funArgDefinitionKernelFunctionInterface : unsupported function argument type")
    }
}

pub(crate) fn tuple_outfun_arg_definition_kernel_function_interface(var: &Ref<Variable>) -> Result<String> {
    if let Variable::VARIABLE { .. } = &**var {
        Ok(cat!(var_type(var)?, " *out", fun_arg_name(var)?))
    } else {
        error("tupleOutfunArgDefinitionKernelFunctionInterface : unsupported function argument type")
    }
}

pub(crate) fn fun_arg_definition_kernel_function_body(w: &mut W, var: &Ref<Variable>) -> Result<()> {
    let mut aux_function = W::buffer();
    match &**var {
        Variable::VARIABLE {
            ty,
            parallelism: DAE::VarParallelism::PARGLOBAL { .. },
            name,
            ..
        } if let T::T_ARRAY { .. } = &**ty => {
            let var_name =
                context_cref_no_prev_exp(name, &SimCodeFunction::contextParallelFunction(), &mut aux_function)?;
            wr!(w;
                "__global modelica_", exp_type_short(ty)?, "* data_", &var_name, ",\n"
                "    __global modelica_integer* info_", &var_name
            );
        }
        Variable::VARIABLE {
            ty,
            parallelism: DAE::VarParallelism::PARLOCAL { .. },
            name,
            ..
        } if let T::T_ARRAY { .. } = &**ty => {
            let var_name =
                context_cref_no_prev_exp(name, &SimCodeFunction::contextParallelFunction(), &mut aux_function)?;
            wr!(w;
                "__local modelica_", exp_type_short(ty)?, "* data_", &var_name, ",\n"
                "    __local modelica_integer* info_", &var_name
            );
        }
        Variable::VARIABLE {
            name,
            instDims,
            ty,
            parallelism,
            ..
        } => {
            let var_name =
                context_cref_no_prev_exp(name, &SimCodeFunction::contextParallelFunction(), &mut aux_function)?;
            if instDims.is_empty() {
                wr!(w; "modelica_", exp_type_short(ty)?, " ", &var_name);
            } else {
                match parallelism {
                    DAE::VarParallelism::PARGLOBAL { .. } => {
                        wr!(w;
                            "__global modelica_", exp_type_short(ty)?, "* data_", &var_name, ",\n"
                            "    __global modelica_integer* info_", &var_name
                        );
                    }
                    DAE::VarParallelism::PARLOCAL { .. } => {
                        wr!(w;
                            "__local modelica_", exp_type_short(ty)?, "* data_", &var_name, ",\n"
                            "    __local modelica_integer* info_", &var_name
                        );
                    }
                    _ => {}
                }
            }
        }
        _ => {
            w.lit("#error Unknown variable type in as function argument funArgDefinitionKernelFunctionBody\n");
        }
    }
    Ok(())
}

pub(crate) fn fun_arg_definition_kernel_function_body2(var: &Ref<Variable>, par_arg_list: &mut W) -> Result<bool> {
    let mut aux_function = W::buffer();
    match &**var {
        Variable::VARIABLE { ty, name, .. } if let T::T_ARRAY { .. } = &**ty => {
            let var_name =
                context_cref_no_prev_exp(name, &SimCodeFunction::contextParallelFunction(), &mut aux_function)?;
            wr!(par_arg_list;
                ",\n"
                "    __global modelica_", exp_type_short(ty)?, "* data_", &var_name, ",\n"
                "    __global modelica_integer* info_", &var_name
            );
            Ok(false)
        }
        Variable::VARIABLE { name, instDims, ty, .. } => {
            let var_name =
                context_cref_no_prev_exp(name, &SimCodeFunction::contextParallelFunction(), &mut aux_function)?;
            if instDims.is_empty() {
                wr!(par_arg_list; ",\n" "    modelica_", exp_type_short(ty)?, " ", &var_name);
                Ok(false)
            } else {
                wr!(par_arg_list;
                    ",\n"
                    "    __global modelica_", exp_type_short(ty)?, "* data_", &var_name, ",\n"
                    "    __global modelica_integer* info_", &var_name
                );
                Ok(true)
            }
        }
        _ => {
            wr!(par_arg_list;
                in 4 {
                    "#error Unknown variable type in as function argument funArgDefinitionKernelFunctionBody2\n"
                }
            );
            Ok(false)
        }
    }
}

pub(crate) fn par_fun_arg_definition_from_looptuple_var(w: &mut W, tuple_var: &(Ref<Cr>, SourceInfo)) -> Result<()> {
    match tuple_var {
        (cr, _)
            if let Cr::CREF_IDENT { identType, .. } = &**cr
                && let T::T_ARRAY { .. } = &**identType =>
        {
            let var_name = context_array_cref(cr, &SimCodeFunction::contextParallelFunction())?;
            match &**identType {
                T::T_ARRAY { ty, .. } if let T::T_INTEGER { .. } = &**ty => {
                    wr!(w;
                        "__global modelica_integer* data_", &var_name, ",\n"
                        "__global modelica_integer* info_", &var_name
                    );
                }
                T::T_ARRAY { ty, .. } if let T::T_REAL { .. } = &**ty => {
                    wr!(w;
                        "__global modelica_real* data_", &var_name, ",\n"
                        "__global modelica_integer* info_", &var_name
                    );
                }
                _ => {
                    w.lit("Error in parFunArgDefinitionFromLooptupleVar");
                }
            }
        }
        (cr, _) if let Cr::CREF_IDENT { identType, .. } = &**cr => {
            let var_name = context_array_cref(cr, &SimCodeFunction::contextParallelFunction())?;
            match &**identType {
                T::T_INTEGER { .. } => {
                    wr!(w; "modelica_integer ", &var_name);
                }
                T::T_REAL { .. } => {
                    wr!(w; "modelica_real ", &var_name);
                }
                _ => {
                    w.lit("Tempalte error in parFunArgDefinitionFromLooptupleVar");
                }
            }
        }
        _ => {}
    }
    Ok(())
}

pub(crate) fn reconstruct_kernel_arrays_from_looptuple_vars(
    tuple_var: &(Ref<Cr>, SourceInfo),
    reconstructed_arrs: &mut W,
) -> Result<bool> {
    if let (cr, _) = tuple_var
        && let Cr::CREF_IDENT { identType, .. } = &**cr
        && let T::T_ARRAY { .. } = &**identType
    {
        let var_name = context_array_cref(cr, &SimCodeFunction::contextParallelFunction())?;
        match &**identType {
            T::T_ARRAY { ty, .. } if let T::T_INTEGER { .. } = &**ty => {
                wr!(reconstructed_arrs;
                    "integer_array ", &var_name, "; \n",
                    &var_name, ".data = data_", &var_name, "; \n",
                    &var_name, ".ndims = info_", &var_name, "[0]; \n",
                    &var_name, ".dim_size = info_", &var_name, " + 1; \n"
                );
            }
            T::T_ARRAY { ty, .. } if let T::T_REAL { .. } = &**ty => {
                wr!(reconstructed_arrs;
                    "real_array ", &var_name, "; \n",
                    &var_name, ".data = data_", &var_name, "; \n",
                    &var_name, ".ndims = info_", &var_name, "[0]; \n",
                    &var_name, ".dim_size = info_", &var_name, " + 1; \n"
                );
            }
            _ => {
                reconstructed_arrs.lit("#wiered variable in kerenl reconstruction of arrays\n");
            }
        }
    }
    Ok(false)
}

pub(crate) fn reconstruct_kernel_arrays(var: &Ref<Variable>, reconstructed_arrs: &mut W) -> Result<bool> {
    let mut aux_function = W::buffer();
    match &**var {
        Variable::VARIABLE {
            ty,
            parallelism: DAE::VarParallelism::PARGLOBAL { .. },
            name,
            ..
        } if let T::T_ARRAY { .. } = &**ty => {
            let var_name =
                context_cref_no_prev_exp(name, &SimCodeFunction::contextParallelFunction(), &mut aux_function)?;
            wr!(reconstructed_arrs;
                exp_type_short(ty)?, "_array ", &var_name, "; \n",
                &var_name, ".data = data_", &var_name, "; \n",
                &var_name, ".ndims = info_", &var_name, "[0]; \n",
                &var_name, ".dim_size = info_", &var_name, " + 1; \n"
            );
            Ok(false)
        }
        Variable::VARIABLE {
            ty,
            parallelism: DAE::VarParallelism::PARLOCAL { .. },
            name,
            ..
        } if let T::T_ARRAY { .. } = &**ty => {
            let var_name =
                context_cref_no_prev_exp(name, &SimCodeFunction::contextParallelFunction(), &mut aux_function)?;
            wr!(reconstructed_arrs;
                "local_", exp_type_short(ty)?, "_array ", &var_name, "; \n",
                &var_name, ".data = data_", &var_name, "; \n",
                &var_name, ".ndims = info_", &var_name, "[0]; \n",
                &var_name, ".dim_size = info_", &var_name, " + 1; \n"
            );
            Ok(false)
        }
        Variable::VARIABLE { name, instDims, ty, .. } => {
            let var_name =
                context_cref_no_prev_exp(name, &SimCodeFunction::contextParallelFunction(), &mut aux_function)?;
            if instDims.is_empty() {
                Ok(false)
            } else {
                wr!(reconstructed_arrs;
                    exp_type_short(ty)?, "_array ", &var_name, "; \n",
                    &var_name, ".data = data_", &var_name, "; \n",
                    &var_name, ".ndims = info_", &var_name, "[0]; \n",
                    &var_name, ".dim_size = info_", &var_name, " + 1; \n"
                );
                Ok(true)
            }
        }
        _ => {
            reconstructed_arrs.lit("#wiered variable in kerenl reconstruction of arrays\n");
            Ok(false)
        }
    }
}

pub(crate) fn function_bodies_par_modelica(w: &mut W, functions: &List<Ref<Function>>) -> Result<()> {
    w.try_lines(functions.iter(), |w, func| function_body_par_modelica(w, func))
}

pub(crate) fn function_body_par_modelica(w: &mut W, func: &Ref<Function>) -> Result<()> {
    match &**func {
        Function::FUNCTION { .. } => extract_parfor_bodies(w, func),
        Function::KERNEL_FUNCTION { .. } => function_body_kernel_function(w, func),
        Function::PARALLEL_FUNCTION { .. } => function_body_parallel_function(w, func),
        _ => Ok(()),
    }
}

pub(crate) fn extract_parfor_bodies(w: &mut W, func: &Ref<Function>) -> Result<()> {
    if let Function::FUNCTION { body, .. } = &**func {
        System::tmpTickResetIndex(0, 1);
        let mut l = Locals::default();
        let body_part = text(|w| extract_par_fors(w, body, &mut l.d()))?;
        wr!(w; &l.aux, SNL, &body_part);
    }
    Ok(())
}

pub(crate) fn function_body_kernel_function(w: &mut W, func: &Ref<Function>) -> Result<()> {
    if let Function::KERNEL_FUNCTION {
        name,
        variableDeclarations,
        functionArguments,
        outVars,
        body,
        ..
    } = &**func
    {
        System::tmpTickReset(1);
        System::tmpTickResetIndex(0, 1);
        let fname = underscore_path(name);
        let mut l = Locals::default();
        let mut var_inits = W::buffer();
        for var in variableDeclarations.iter() {
            var_init(var, "", &mut l.d(), &mut var_inits)?;
        }
        let mut arg_str = W::buffer();
        arg_str.try_iter(functionArguments.iter(), ",\n    ", |w, var| {
            fun_arg_definition_kernel_function_body(w, var)
        })?;
        for var in outVars.iter() {
            fun_arg_definition_kernel_function_body2(var, &mut arg_str)?;
        }
        let mut reconstruced_arrays = W::buffer();
        for var in functionArguments.iter() {
            reconstruct_kernel_arrays(var, &mut reconstruced_arrays)?;
        }
        for var in outVars.iter() {
            reconstruct_kernel_arrays(var, &mut reconstruced_arrays)?;
        }
        let body_part = text(|w| par_modelicafun_statement(w, body, &mut l.d()))?;
        wr!(l.vars; add_roots_temp_array()?);
        wr!(w;
            &l.aux, SNL,
            "\n"
            "__kernel void omc_", &fname, "(\n",
            in 2 { "\t\t", &arg_str, ")\n" },
            "{\n"
            "  /* functionBodyKernelFunction: Reconstruct Arrays */\n",
            in 2 {
                &reconstruced_arrays, SNL,
                "\n"
                "/* functionBodyKernelFunction: locals */\n",
                &l.vars, SNL,
                "\n"
                "/* functionBodyKernelFunction: var inits */\n",
                &var_inits, SNL,
                "/* functionBodyKernelFunction: body */\n",
                &body_part, SNL,
                "\n"
                "/* Free GPU/OpenCL CPU memory */\n",
                &l.frees, SNL
            },
            "}\n"
            "\n"
        );
    }
    Ok(())
}

pub(crate) fn function_body_parallel_function(w: &mut W, func: &Ref<Function>) -> Result<()> {
    if let Function::PARALLEL_FUNCTION {
        name,
        variableDeclarations,
        body,
        outVars,
        functionArguments,
        ..
    } = &**func
    {
        System::tmpTickReset(1);
        System::tmpTickResetIndex(0, 1);
        let fname = underscore_path(name);
        let mut l = Locals::default();
        let mut var_inits = W::buffer();
        for var in variableDeclarations.iter() {
            var_init(var, "", &mut l.d(), &mut var_inits)?;
        }
        let body_part = text(|w| par_modelicafun_statement(w, body, &mut l.d()))?;
        let out_var_assign = text(|w| {
            for var in L::restOrEmpty(outVars.clone())?.iter() {
                var_output(w, var)?;
            }
            Ok(())
        })?;
        wr!(l.vars; add_roots_temp_array()?);
        wr!(w;
            &l.aux, SNL,
            function_header_parallel_impl(&fname, functionArguments, outVars)?, SNL,
            "{\n"
        );
        w.try_indent(2, |w| {
            wr!(w;
                &l.vars, SNL,
                NL,
                &var_inits, SNL,
                NL,
                &body_part, SNL,
                NL,
                &out_var_assign, SNL,
                NL
            );
            if let Some(v) = outVars.iter().next() {
                wr!(w; "return ", fun_arg_name(v)?, ";");
            } else {
                w.lit("return;");
            }
            w.soft_nl();
            Ok(())
        })?;
        w.lit(" }");
    }
    Ok(())
}

pub(crate) fn function_body_kernel_function_interface(w: &mut W, func: &Ref<Function>) -> Result<()> {
    if let Function::KERNEL_FUNCTION {
        name,
        variableDeclarations,
        outVars,
        functionArguments,
        ..
    } = &**func
    {
        System::tmpTickReset(1);
        System::tmpTickResetIndex(0, 1);
        let fname = underscore_path(name);
        let mut l = Locals::default();
        let mut var_inits = W::buffer();
        for var in variableDeclarations.iter() {
            var_init(var, "", &mut l.d(), &mut var_inits)?;
        }
        for var in outVars.iter() {
            var_init(var, "", &mut l.d(), &mut var_inits)?;
        }
        let out_var_assign = text(|w| {
            for var in L::restOrEmpty(outVars.clone())?.iter() {
                var_output(w, var)?;
            }
            Ok(())
        })?;
        let cl_kernel_var = temp_decl("cl_kernel", &mut l.d())?;
        let kernel_arg_number = cat!(&fname, "_arg_nr");
        let mut kernel_arg_sets = W::buffer();
        for var in functionArguments.iter() {
            set_kernel_arg_ith(var, &cl_kernel_var, &kernel_arg_number, &mut kernel_arg_sets)?;
        }
        for var in outVars.iter() {
            set_kernel_arg_ith(var, &cl_kernel_var, &kernel_arg_number, &mut kernel_arg_sets)?;
        }
        wr!(w;
            NL,
            function_header_kernel_function_interface_prototype(&fname, functionArguments, outVars)?, SNL,
            "{\n"
            "  // declerations\n"
        );
        w.try_indent(2, |w| {
            wr!(w;
                &l.vars, SNL,
                "// inits\n",
                &var_inits, SNL,
                "\n"
                "/* functionBodyKernelFunctionInterface : ", &fname, " Kernel creation and execution */\n"
                "int ", &kernel_arg_number, " = 0;\n",
                &cl_kernel_var, " = ocl_create_kernel(omc_ocl_program, \"omc_", &fname, "\");\n",
                &kernel_arg_sets, SNL,
                "ocl_execute_kernel(", &cl_kernel_var, ");\n"
                "clReleaseKernel(", &cl_kernel_var, ");\n"
                "/*functionBodyKernelFunctionInterface : ", &fname, " kernel execution ends here.*/\n"
                "\n"
                "// outvar assign\n",
                &out_var_assign, SNL,
                "\n"
                "//varfree\n"
                "/*\n",
                &l.frees, SNL,
                "*/\n"
                "\n"
                "// return\n"
            );
            if let Some(var) = outVars.iter().next() {
                wr!(w; "return ", fun_arg_name(var)?, ";");
            } else {
                w.lit("return;");
            }
            w.soft_nl();
            Ok(())
        })?;
        wr!(w; "}\n" "\n");
    }
    Ok(())
}

pub(crate) fn set_kernel_arg_ith(
    var: &Ref<Variable>,
    kernel_name: &str,
    arg_nr: &str,
    par_var_list: &mut W,
) -> Result<bool> {
    let mut aux_function = W::buffer();
    match &**var {
        Variable::VARIABLE {
            ty,
            parallelism: DAE::VarParallelism::PARGLOBAL { .. },
            name,
            ..
        } if let T::T_ARRAY { .. } = &**ty => {
            let var_name = context_cref_no_prev_exp(name, &SimCodeFunction::contextFunction(), &mut aux_function)?;
            wr!(par_var_list;
                "ocl_set_kernel_arg(", kernel_name, ", ", arg_nr, ", ", &var_name, ".data); ++", arg_nr, "; \n"
                "ocl_set_kernel_arg(", kernel_name, ", ", arg_nr, ", ", &var_name, ".info_dev); ++", arg_nr, "; \n"
            );
        }
        Variable::VARIABLE {
            ty,
            parallelism: DAE::VarParallelism::PARLOCAL { .. },
            name,
            ..
        } if let T::T_ARRAY { .. } = &**ty => {
            let var_name = context_cref_no_prev_exp(name, &SimCodeFunction::contextFunction(), &mut aux_function)?;
            wr!(par_var_list;
                "ocl_set_local_kernel_arg(", kernel_name, ", ", arg_nr, ", sizeof(modelica_", exp_type_short(ty)?,
                ") * device_array_nr_of_elements(&", &var_name, ")); ++", arg_nr, "; \n"
                "ocl_set_local_kernel_arg(", kernel_name, ", ", arg_nr, ", sizeof(modelica_integer) * (", &var_name,
                ".ndims+1)*sizeof(modelica_integer)); ++", arg_nr, "; \n"
            );
        }
        Variable::VARIABLE { name, instDims, .. } => {
            let var_name = context_cref_no_prev_exp(name, &SimCodeFunction::contextFunction(), &mut aux_function)?;
            if instDims.is_empty() {
                wr!(par_var_list;
                    "ocl_set_kernel_arg(", kernel_name, ", ", arg_nr, ", ", &var_name, "); ++", arg_nr, "; \n"
                );
            } else {
                wr!(par_var_list;
                    "ocl_set_kernel_arg(", kernel_name, ", ", arg_nr, ", ", &var_name, ".data); ++", arg_nr, "; \n"
                    "ocl_set_kernel_arg(", kernel_name, ", ", arg_nr, ", ", &var_name, ".info_dev); ++", arg_nr,
                    "; \n"
                );
            }
        }
        _ => {}
    }
    Ok(false)
}

pub(crate) fn set_kernel_arg_form_tuple_loop_vars_ith(
    tuple_var: &(Ref<Cr>, SourceInfo),
    kernel_name: &str,
    arg_nr: &str,
    par_var_list: &mut W,
    ctx: &Context,
) -> Result<bool> {
    match tuple_var {
        (cr, _)
            if let Cr::CREF_IDENT { identType, .. } = &**cr
                && let T::T_ARRAY { .. } = &**identType =>
        {
            let var_name = context_array_cref(cr, ctx)?;
            wr!(par_var_list;
                "ocl_set_kernel_arg(", kernel_name, ", ", arg_nr, ", ", &var_name, ".data); ++", arg_nr, "; \n"
                "ocl_set_kernel_arg(", kernel_name, ", ", arg_nr, ", ", &var_name, ".info_dev); ++", arg_nr, "; \n"
            );
        }
        (cr, _) if let Cr::CREF_IDENT { .. } = &**cr => {
            let var_name = context_array_cref(cr, ctx)?;
            wr!(par_var_list;
                "ocl_set_kernel_arg(", kernel_name, ", ", arg_nr, ", ", &var_name, "); ++", arg_nr, "; \n"
            );
        }
        _ => {}
    }
    Ok(false)
}

pub(crate) fn par_var_init(var: &Ref<Variable>, d: &mut Decls, var_inits: &mut W) -> Result<Str> {
    match &**var {
        Variable::VARIABLE {
            parallelism: DAE::VarParallelism::PARGLOBAL { .. },
            name,
            instDims,
            value,
            ty,
            ..
        } => {
            let var_name = context_cref_no_prev_exp(name, &SimCodeFunction::contextFunction(), d.aux)?;
            let inst_dims_init = join(instDims.iter(), ", ", |dim| {
                Ok(cat!(
                    "(_index_t)",
                    dimension(dim, &SimCodeFunction::contextFunction(), var_inits, d)?
                ))
            })?;
            if instDims.is_empty() {
                if let Some(exp) = value {
                    wr!(d.vars; var_type(var)?, " ", &var_name, ";\n");
                    let default_value = txt!(
                        context_cref_no_prev_exp(name, &SimCodeFunction::contextFunction(), d.aux)?,
                        " = ",
                        dae_exp(exp, &SimCodeFunction::contextFunction(), var_inits, d)?,
                        ";\n"
                    );
                    wr!(var_inits; &default_value);
                    Ok(" ".into())
                } else {
                    wr!(d.vars; var_type(var)?, " ", &var_name, ";\n");
                    Ok("".into())
                }
            } else {
                wr!(d.vars; "device_", exp_type_short(ty)?, "_array ", &var_name, ";\n");
                let default_alloc = txt!(
                    "omc_device_array_alloc_dims(&",
                    &var_name,
                    ", ",
                    instDims.len(),
                    ", (const _index_t[]){",
                    &inst_dims_init,
                    "}, sizeof(modelica_",
                    exp_type_short(ty)?,
                    "));\n"
                );
                let default_value = text(|w| {
                    var_alloc_default_value(
                        w,
                        var,
                        &SimCodeFunction::contextFunction(),
                        &var_name,
                        &default_alloc,
                        d,
                        var_inits,
                    )
                })?;
                wr!(var_inits; &default_value);
                Ok("".into())
            }
        }
        Variable::VARIABLE {
            parallelism: DAE::VarParallelism::PARLOCAL { .. },
            name,
            instDims,
            value,
            ty,
            ..
        } => {
            let var_name = context_cref_no_prev_exp(name, &SimCodeFunction::contextFunction(), d.aux)?;
            let inst_dims_init = join(instDims.iter(), ", ", |dim| {
                Ok(cat!(
                    "(_index_t)",
                    dimension(dim, &SimCodeFunction::contextFunction(), var_inits, d)?
                ))
            })?;
            if instDims.is_empty() {
                if let Some(exp) = value {
                    wr!(d.vars; var_type(var)?, " ", &var_name, ";\n");
                    let default_value = txt!(
                        context_cref_no_prev_exp(name, &SimCodeFunction::contextFunction(), d.aux)?,
                        " = ",
                        dae_exp(exp, &SimCodeFunction::contextFunction(), var_inits, d)?,
                        ";\n"
                    );
                    wr!(var_inits; &default_value);
                    Ok(" ".into())
                } else {
                    wr!(d.vars; var_type(var)?, " ", &var_name, ";\n");
                    Ok("".into())
                }
            } else {
                wr!(d.vars; "device_local_", exp_type_short(ty)?, "_array ", &var_name, ";\n");
                let default_alloc = txt!(
                    "omc_device_local_array_alloc_dims(&",
                    &var_name,
                    ", ",
                    instDims.len(),
                    ", (const _index_t[]){",
                    &inst_dims_init,
                    "});\n"
                );
                let default_value = text(|w| {
                    var_alloc_default_value(
                        w,
                        var,
                        &SimCodeFunction::contextFunction(),
                        &var_name,
                        &default_alloc,
                        d,
                        var_inits,
                    )
                })?;
                wr!(var_inits; &default_value);
                Ok("".into())
            }
        }
        _ => {
            d.vars.lit("#error Unknown parallel variable type\n");
            Ok(error("parVarInit:error Unknown parallel variable type")?.into())
        }
    }
}

pub(crate) fn par_modelicafun_statement(w: &mut W, statement_lst: &List<Ref<S>>, d: &mut Decls) -> Result<()> {
    w.try_lines(statement_lst.iter(), |w, stmt| {
        alg_statement(w, stmt, &SimCodeFunction::contextParallelFunction(), d)
    })
}

pub(crate) fn extract_par_fors(w: &mut W, statement_lst: &List<Ref<S>>, d: &mut Decls) -> Result<()> {
    w.try_lines(statement_lst.iter(), |w, stmt| extract_par_fors_impl(w, stmt, d))
}

pub(crate) fn extract_par_fors_impl(w: &mut W, stmt: &Ref<S>, d: &mut Decls) -> Result<()> {
    if let S::STMT_PARFOR { .. } = &**stmt {
        alg_stmt_par_for_body(w, stmt, &SimCodeFunction::contextParallelFunction(), d)?;
    }
    Ok(())
}

pub(crate) fn alg_stmt_par_for_body(w: &mut W, stmt: &Ref<S>, ctx: &Context, d: &mut Decls) -> Result<()> {
    match &**stmt {
        S::STMT_PARFOR { range, .. } if let E::RANGE { .. } = &**range => {
            alg_stmt_par_for_range_body(w, stmt, ctx, d.aux)
        }
        S::STMT_PARFOR { .. } => alg_stmt_for_generic(w, stmt, ctx, d),
        _ => Ok(()),
    }
}

pub(crate) fn alg_stmt_par_for_range_body(w: &mut W, stmt: &Ref<S>, ctx: &Context, aux_function: &mut W) -> Result<()> {
    if let S::STMT_PARFOR {
        range,
        iter,
        statementLst,
        loopPrlVars,
        ..
    } = &**stmt
        && let E::RANGE { .. } = &**range
    {
        let iter_name = context_iterator_name(iter, ctx)?;
        let parfor_kernel_name = cat!("parfor_", System::tmpTickIndex(20));
        let mut loop_var_decls = W::buffer();
        let mut loop_var_frees = W::buffer();
        let body = text(|w| {
            w.try_lines(statementLst.iter(), |w, stmt| {
                alg_statement(
                    w,
                    stmt,
                    ctx,
                    &mut Decls::new(&mut loop_var_decls, &mut loop_var_frees, aux_function),
                )
            })
        })?;
        let mut reconstruced_arrays = W::buffer();
        for var in loopPrlVars.iter() {
            reconstruct_kernel_arrays_from_looptuple_vars(var, &mut reconstruced_arrays)?;
        }
        let arg_str = text(|w| {
            w.try_iter(loopPrlVars.iter(), ",\n", |w, var| {
                par_fun_arg_definition_from_looptuple_var(w, var)
            })
        })?;
        wr!(w;
            "\n"
            "__kernel void ", &parfor_kernel_name, "(\n"
            "      modelica_integer loop_start,\n"
            "      modelica_integer loop_step,\n"
            "      modelica_integer loop_end,\n",
            in 6 { &arg_str, ")\n" },
            "{\n"
            "  /* algStmtParForRangeBody : Thread managment for parfor loops */\n"
            "  modelica_integer inner_start = (get_global_id(0) * loop_step) + (loop_start);\n"
            "  modelica_integer stride = get_global_size(0) * loop_step;\n"
            "\n",
            in 2 {
                "for(modelica_integer ", &iter_name, " = (modelica_integer) inner_start; in_range_integer(",
                &iter_name, ", loop_start, loop_end); ", &iter_name, " += stride)\n"
                "{\n"
                "  /* algStmtParForRangeBody : Reconstruct Arrays */\n",
                in 2 {
                    &reconstruced_arrays, SNL,
                    "\n"
                    "/* algStmtParForRangeBody : locals */\n",
                    &loop_var_decls, SNL,
                    NL,
                    &body, SNL
                },
                "}\n"
            },
            "}"
        );
    }
    Ok(())
}

pub(crate) fn alg_stmt_par_for_interface(w: &mut W, stmt: &Ref<S>, ctx: &Context, d: &mut Decls) -> Result<()> {
    match &**stmt {
        S::STMT_PARFOR { range, .. } if let E::RANGE { .. } = &**range => {
            alg_stmt_par_for_range_interface(w, stmt, ctx, d)
        }
        S::STMT_PARFOR { .. } => alg_stmt_for_generic(w, stmt, ctx, d),
        _ => Ok(()),
    }
}

pub(crate) fn alg_stmt_par_for_range_interface(w: &mut W, stmt: &Ref<S>, ctx: &Context, d: &mut Decls) -> Result<()> {
    if let S::STMT_PARFOR {
        range: rng,
        type_,
        iterIsArray,
        statementLst,
        loopPrlVars,
        ..
    } = &**stmt
        && let E::RANGE { .. } = &**rng
    {
        let ident_type = exp_type(type_, *iterIsArray)?;
        for stmt in statementLst.iter() {
            alg_statement(&mut W::buffer(), stmt, ctx, d)?;
        }
        alg_stmt_par_for_range_interface_impl(w, rng, &ident_type, loopPrlVars, ctx, d)?;
    }
    Ok(())
}

pub(crate) fn alg_stmt_par_for_range_interface_impl(
    w: &mut W,
    range: &Ref<E>,
    ty: &str,
    loop_prl_vars: &List<(Ref<Cr>, SourceInfo)>,
    ctx: &Context,
    d: &mut Decls,
) -> Result<()> {
    if let E::RANGE { start, step, stop, .. } = &**range {
        let start_var = temp_decl(ty, d)?;
        let step_var = temp_decl(ty, d)?;
        let stop_var = temp_decl(ty, d)?;
        let mut pre = W::buffer();
        let start_value = dae_exp(start, ctx, &mut pre, d)?;
        let step_value: Str = if let Some(eo) = step {
            dae_exp(eo, ctx, &mut pre, d)?.into()
        } else {
            "(modelica_integer)1".into()
        };
        let stop_value = dae_exp(stop, ctx, &mut pre, d)?;
        let cl_kernel_var = temp_decl("cl_kernel", d)?;
        let parfor_kernel_name = cat!("parfor_", System::tmpTickIndex(20));
        let ker_arg_nr = cat!(&parfor_kernel_name, "_arg_nr");
        let mut kernel_arg_sets = W::buffer();
        for var_tuple in loop_prl_vars.iter() {
            set_kernel_arg_form_tuple_loop_vars_ith(var_tuple, &cl_kernel_var, &ker_arg_nr, &mut kernel_arg_sets, ctx)?;
        }
        wr!(w;
            &pre, SNL,
            &start_var, " = ", &start_value, "; ", &step_var, " = ", &step_value, "; ", &stop_var, " = ",
            &stop_value, ";\n"
            "{\n",
            in 2 {
                &cl_kernel_var, " = ocl_create_kernel(omc_ocl_program, \"", &parfor_kernel_name, "\");\n"
                "int ", &ker_arg_nr, " = 0;\n"
                "\n"
                "ocl_set_kernel_arg(", &cl_kernel_var, ", ", &ker_arg_nr, ", ", &start_var, "); ++", &ker_arg_nr,
                "; \n"
                "ocl_set_kernel_arg(", &cl_kernel_var, ", ", &ker_arg_nr, ", ", &step_var, "); ++", &ker_arg_nr,
                "; \n"
                "ocl_set_kernel_arg(", &cl_kernel_var, ", ", &ker_arg_nr, ", ", &stop_var, "); ++", &ker_arg_nr,
                "; \n"
                "\n",
                &kernel_arg_sets, SNL,
                "\n"
                "ocl_execute_kernel(", &cl_kernel_var, ");\n"
                "clReleaseKernel(", &cl_kernel_var, ");\n"
            },
            "}"
        );
    }
    Ok(())
}

pub(crate) fn sub_iterator(
    w: &mut W,
    iter: &(Ref<Cr>, Array<Ref<E>>),
    parent_iter: &str,
    ctx: &Context,
    pre: &mut W,
    d: &mut Decls,
    sub: &str,
) -> Result<()> {
    let (name, range) = iter;
    let ty = cat!("modelica_", cref_short_type(name)?);
    let name = context_cref(name, &SimCodeFunction::contextOther(), pre, d, sub)?;
    let range2 = join(arrayList(range.clone()).iter(), ", ", |elem| dae_exp(elem, ctx, pre, d))?;
    let size = arrayLength(range.clone());
    wr!(w;
        "static const ", &ty, " ", &name, "_arr[", size, "] = {", &range2, "};\n",
        &ty, " ", &name, " = ", &name, "_arr[", parent_iter, "-1];"
    );

    Ok(())
}

/// ParModelica's parallel functions return a device array, which no temporary declared from the
/// Modelica type can hold, so a call result is left in place.
pub(crate) fn device_call_result() -> Result<bool> {
    Ok(Config::acceptParModelicaGrammar()?)
}

pub(crate) fn simulation_par_modelica_kernels_file(
    w: &mut W,
    file_prefix: &ArcStr,
    functions: &List<Ref<Function>>,
) -> Result<()> {
    System::tmpTickResetIndex(0, 20);
    wr!(w;
        "#include <ParModelica/explicit/openclrt/OCLRuntimeUtil.cl>\n"
        "\n"
        "// ParModelica Parallel Function headers.\n",
        @function_headers_par_modelica(file_prefix, functions), SNL,
        "\n"
        "// Headers finish here.\n"
        "\n",
        @function_bodies_par_modelica(functions), SNL,
        "\n"
        "\n"
    );
    Ok(())
}
