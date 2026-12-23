//! Prototypes of functions.

use super::prelude::*;

pub(crate) fn main_top(w: &mut W, main_body: &W, url: &str) -> Result<()> {
    wr!(w;
        "{\n"
        "  OMC_TRY_TOP()\n"
        "\n"
        "  OMC_TRY_STACK()\n"
        "\n",
        in 2 {
            main_body, SNL,
            "\n"
            "OMC_ELSE()\n"
            "rml_execution_failed();\n"
            "fprintf(stderr, \"Stack overflow detected and was not caught.\\nSend us a bug report at ", url,
            "\\n    Include the following trace:\\n\");\n"
            "printStacktraceMessages();\n"
            "fflush(NULL);\n"
            "return 1;\n"
            "OMC_CATCH_STACK()\n"
            "\n"
            "OMC_CATCH_TOP(return rml_execution_failed());\n"
        },
        "}"
    );
    Ok(())
}

pub(crate) fn common_header(w: &mut W) -> Result<()> {
    wr!(w;
        "#include \"util/modelica.h\"\n"
        "#include <stdio.h>\n"
        "#include <stdlib.h>\n"
        "#include <errno.h>\n",
        when (Config::acceptParModelicaGrammar()?) {
            "#include <ParModelica/explicit/openclrt/omc_ocl_interface.h>"
        },
        SNL,
        NL
    );
    Ok(())
}

/// Includes openmodelica.h, because the external code of some libraries, e.g. TILMedia, tests for
/// OpenModelica.
pub(crate) fn external_function_includes(w: &mut W, includes: &List<ArcStr>) -> Result<()> {
    if !includes.is_empty() {
        wr!(w;
            "#ifdef __cplusplus\n"
            "extern \"C\" {\n"
            "#endif\n"
            "#include \"openmodelica.h\"       // Defines OPENMODELICA_H_ for libraries to test if called from "
            "OpenModelica.\n"
            "#include \"ModelicaUtilities.h\"  // Make Modelica C util functions available for external includes.\n"
            "\n"
        );
        w.try_lines(includes.iter(), |w, it| {
            wr!(w; it);
            Ok(())
        })?;
        wr!(w; SNL, "#ifdef __cplusplus\n" "}\n" "#endif\n");
    }
    Ok(())
}

pub(crate) fn function_headers(
    w: &mut W,
    functions: &List<Ref<Function>>,
    is_simulation: bool,
    static_prototypes: &mut W,
) -> Result<()> {
    w.try_iter(functions.iter(), "\n\n", |w, func| {
        function_header(w, func, is_simulation, static_prototypes)
    })
}

pub(crate) fn parallel_function_headers_impl(w: &mut W, functions: &List<Ref<Function>>) -> Result<()> {
    w.try_iter(functions.iter(), "\n\n", |w, func| {
        wr!(w; parallel_function_header(func)?);
        Ok(())
    })
}

pub(crate) fn function_header(
    w: &mut W,
    func: &Ref<Function>,
    is_simulation: bool,
    static_prototypes: &mut W,
) -> Result<()> {
    match &**func {
        Function::FUNCTION {
            name,
            functionArguments,
            outVars,
            visibility,
            ..
        } => {
            wr!(w;
                @function_header_normal(
                    &underscore_path(name), functionArguments, outVars, visibility, false, is_simulation,
                    static_prototypes
                ),
                SNL,
                when (!F::funcHasParallelInOutArrays(func)?) {
                    @function_header_boxed(
                        &underscore_path(name), functionArguments, outVars, F::isBoxedFunction(func), visibility,
                        false, is_simulation, static_prototypes
                    )
                }
            );
        }
        Function::KERNEL_FUNCTION {
            name,
            functionArguments,
            outVars,
            ..
        } => {
            wr!(w;
                function_header_kernel_function_interface(&underscore_path(name), functionArguments, outVars)?
            );
        }
        Function::EXTERNAL_FUNCTION {
            dynamicLoad: true,
            name,
            funArgs,
            outVars,
            visibility,
            ..
        } => {
            wr!(w;
                @function_header_normal(
                    &underscore_path(name), funArgs, outVars, visibility, true, is_simulation, static_prototypes
                ),
                SNL,
                @function_header_boxed(
                    &underscore_path(name), funArgs, outVars, F::isBoxedFunction(func), visibility, true,
                    is_simulation, static_prototypes
                ),
                SNL,
                NL,
                @ext_fun_def_dynamic(func)
            );
        }
        Function::EXTERNAL_FUNCTION {
            name,
            funArgs,
            outVars,
            visibility,
            ..
        } => {
            wr!(w;
                @function_header_normal(
                    &underscore_path(name), funArgs, outVars, visibility, false, is_simulation, static_prototypes
                ),
                SNL,
                @function_header_boxed(
                    &underscore_path(name), funArgs, outVars, F::isBoxedFunction(func), visibility, false,
                    is_simulation, static_prototypes
                ),
                SNL,
                NL,
                @ext_fun_def(func)
            );
        }
        Function::RECORD_CONSTRUCTOR {
            name,
            funArgs,
            visibility,
            ..
        } => {
            let fname = underscore_path(name);
            let fun_args_str = join(funArgs.iter(), "", |var| {
                if let Variable::VARIABLE { name, .. } = &**var {
                    Ok(cat!(", ", var_type(var)?, " omc_", U::cref_str(name)?))
                } else {
                    Ok(String::new())
                }
            })?;
            let vis = if let SCode::Visibility::PUBLIC { .. } = visibility {
                "DLLModelDirection"
            } else {
                ""
            };
            if flag(&Flags::OMC_RELOCATABLE_FUNCTIONS)? {
                wr!(w;
                    "typedef ", &fname, " (*omctd_", &fname, ")(threadData_t *threadData", &fun_args_str, ");\n",
                    vis, SNL,
                    "omctd_", &fname, " omc_", &fname, ";"
                );
            } else {
                wr!(w; vis, SNL, &fname, " omc_", &fname, " (threadData_t *threadData", &fun_args_str, ");");
            }
            wr!(w;
                SNL,
                NL,
                @function_header_boxed(
                    &fname, funArgs, &SimCodeFunction::boxedRecordOutVars, false, visibility, false, is_simulation,
                    static_prototypes
                )
            );
        }
        _ => {}
    }
    Ok(())
}

pub(crate) fn parallel_function_header(func: &Ref<Function>) -> Result<String> {
    if let Function::PARALLEL_FUNCTION {
        name,
        functionArguments,
        outVars,
        ..
    } = &**func
    {
        Ok(cat!(
            function_header_parallel_impl(&underscore_path(name), functionArguments, outVars)?,
            ";"
        ))
    } else {
        Ok(String::new())
    }
}

pub(crate) fn function_header_normal(
    w: &mut W,
    fname: &str,
    fargs: &List<Ref<Variable>>,
    out_vars: &List<Ref<Variable>>,
    visibility: &SCode::Visibility,
    dyn_load: bool,
    is_simulation: bool,
    static_prototypes: &mut W,
) -> Result<()> {
    function_header_impl(
        w,
        fname,
        fargs,
        out_vars,
        false,
        visibility,
        dyn_load,
        is_simulation,
        static_prototypes,
    )
}

pub(crate) fn function_header_boxed(
    w: &mut W,
    fname: &str,
    fargs: &List<Ref<Variable>>,
    out_vars: &List<Ref<Variable>>,
    is_boxed: bool,
    visibility: &SCode::Visibility,
    dyn_load: bool,
    is_simulation: bool,
    static_prototypes: &mut W,
) -> Result<()> {
    let boxvar = txt!(
        "static const OMC_DEFBOXLIT(boxvar_lit_", fname, ",2,0) {(void*) omc_", fname, ",0}};\n"
        "#define boxvar_", fname, " OMC_REFBOXLIT(boxvar_lit_", fname, ")\n"
    );
    if is_boxed {
        wr!(w; "#define boxptr_", fname, " omc_", fname, NL);
    } else {
        function_header_impl(
            w,
            fname,
            fargs,
            out_vars,
            true,
            visibility,
            dyn_load,
            is_simulation,
            static_prototypes,
        )?;
    }
    w.soft_nl();
    if let SCode::Visibility::PROTECTED { .. } = visibility {
        if !(is_simulation || flag(&Flags::OMC_RELOCATABLE_FUNCTIONS)?) {
            wr!(static_prototypes; &boxvar);
        }
        if is_simulation || flag(&Flags::OMC_RELOCATABLE_FUNCTIONS)? {
            wr!(w; &boxvar, " /* boxvar early */");
        }
    } else {
        wr!(w; &boxvar);
    }
    Ok(())
}

pub(crate) fn function_header_impl(
    w: &mut W,
    fname: &str,
    fargs: &List<Ref<Variable>>,
    out_vars: &List<Ref<Variable>>,
    boxed: bool,
    visibility: &SCode::Visibility,
    dynamic_load: bool,
    is_simulation: bool,
    static_prototypes: &mut W,
) -> Result<()> {
    let mut dummy = W::buffer();
    let prototype = text(|w| {
        function_prototype(
            w,
            fname,
            fargs,
            out_vars,
            boxed,
            visibility,
            is_simulation,
            true,
            &mut dummy,
        )
    })?;
    if let SCode::Visibility::PROTECTED { .. } = visibility {
        if is_simulation || flag(&Flags::OMC_RELOCATABLE_FUNCTIONS)? {
            if !dynamic_load {
                wr!(w; &prototype, ";\n");
            }
        } else {
            if !dynamic_load {
                wr!(static_prototypes; &prototype, ";\n");
            }
        }
    } else {
        if !dynamic_load {
            wr!(w; "DLLModelDirection\n", &prototype, ";");
        }
    }
    Ok(())
}

pub(crate) fn function_prototype(
    w: &mut W,
    fname: &str,
    fargs: &List<Ref<Variable>>,
    out_vars: &List<Ref<Variable>>,
    boxed: bool,
    visibility: &SCode::Visibility,
    is_simulation: bool,
    is_prototype: bool,
    after_body: &mut W,
) -> Result<()> {
    let is_static = if !is_simulation {
        if let SCode::Visibility::PROTECTED { .. } = visibility {
            "PROTECTED_FUNCTION_STATIC "
        } else {
            ""
        }
    } else {
        ""
    };
    let fargs_str = if boxed {
        join(fargs.iter(), "", |var| Ok(cat!(", ", fun_arg_boxed_definition(var)?)))?
    } else {
        join(fargs.iter(), "", |var| Ok(cat!(", ", fun_arg_definition(var)?)))?
    };
    let outarg: Str = if let Some(var) = out_vars.iter().next() {
        match &**var {
            Variable::VARIABLE { .. } => {
                if boxed {
                    var_type_boxed(var)?.into()
                } else {
                    var_type(var)?
                }
            }
            Variable::FUNCTION_PTR { .. } => "modelica_fnptr".into(),
        }
    } else {
        "void".into()
    };
    let box_ptr_str = if boxed { "boxptr" } else { "omc" };
    let fn_name = cat!(box_ptr_str, "_", fname);
    let fn_name_impl = if is_prototype {
        fn_name.clone()
    } else {
        cat!(box_ptr_str, "impl_", fname)
    };
    let fn_name_typedef = if flag(&Flags::OMC_RELOCATABLE_FUNCTIONS)? {
        cat!(box_ptr_str, "td_", fname)
    } else {
        fn_name.clone()
    };
    let fn_name_ptr_typedef = if flag(&Flags::OMC_RELOCATABLE_FUNCTIONS)? {
        if is_prototype {
            cat!("(*", &fn_name_typedef, ")")
        } else {
            fn_name_impl.clone()
        }
    } else {
        fn_name.clone()
    };
    let res = if out_vars.is_empty() {
        cat!(
            "void ",
            &fn_name_ptr_typedef,
            "(threadData_t *threadData",
            &fargs_str,
            ")"
        )
    } else {
        let outargs = join(listRest(out_vars.clone())?.iter(), "", |var| {
            Ok(text(|w| {
                w.lit(", ");
                match &**var {
                    Variable::VARIABLE { .. } => {
                        if boxed {
                            wr!(w; var_type_boxed(var)?);
                        } else {
                            wr!(w; var_type(var)?);
                        }
                        wr!(w; " *out", fun_arg_name(var)?);
                    }
                    Variable::FUNCTION_PTR { .. } => {
                        wr!(w; "modelica_fnptr *out", fun_arg_name(var)?);
                    }
                }
                Ok(())
            })?
            .into_string())
        })?;
        cat!(
            &outarg,
            " ",
            &fn_name_ptr_typedef,
            "(threadData_t *threadData",
            &fargs_str,
            &outargs,
            ")"
        )
    };
    if flag(&Flags::OMC_RELOCATABLE_FUNCTIONS)? {
        if is_prototype {
            wr!(w; "typedef ", &res, ";\n", &fn_name_typedef, " ", &fn_name);
        } else {
            wr!(after_body; &fn_name_typedef, " ", &fn_name, " = ", &fn_name_impl, ";");
            wr!(w; &res);
        }
    } else {
        wr!(w; is_static, &res);
    }
    Ok(())
}

pub(crate) fn fun_arg_name(var: &Ref<Variable>) -> Result<Str> {
    let mut aux_function = W::buffer();
    match &**var {
        Variable::VARIABLE { name, .. } => {
            context_cref_no_prev_exp(name, &SimCodeFunction::contextFunction(), &mut aux_function)
        }
        Variable::FUNCTION_PTR { name, .. } => Ok(cat!("_", System::unquoteIdentifier(name.clone())).into()),
    }
}

pub(crate) fn fun_arg_definition(var: &Ref<Variable>) -> Result<String> {
    let mut aux_function = W::buffer();
    match &**var {
        Variable::VARIABLE { name, instDims, .. } => Ok(text(|w| {
            wr!(w;
                var_type(var)?, " ",
                context_cref_no_prev_exp(name, &SimCodeFunction::contextFunction(), &mut aux_function)?
            );
            if !instDims.is_empty() {
                w.lit(" = {0}");
            }
            Ok(())
        })?
        .into_string()),
        Variable::FUNCTION_PTR { name, .. } => Ok(cat!("modelica_fnptr _", System::unquoteIdentifier(name.clone()))),
    }
}

/// A definition for a boxed variable is always of type modelica_metatype, unless it's a function
/// pointer.
pub(crate) fn fun_arg_boxed_definition(var: &Ref<Variable>) -> Result<String> {
    let mut aux_function = W::buffer();
    match &**var {
        Variable::VARIABLE { name, .. } => Ok(cat!(
            "modelica_metatype ",
            context_cref_no_prev_exp(name, &SimCodeFunction::contextFunction(), &mut aux_function)?
        )),
        Variable::FUNCTION_PTR { name, .. } => Ok(cat!("modelica_fnptr _", System::unquoteIdentifier(name.clone()))),
    }
}
