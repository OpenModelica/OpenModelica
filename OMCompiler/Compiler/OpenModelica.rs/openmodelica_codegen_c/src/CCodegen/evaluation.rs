//! The functions that evaluate the equations.

use super::prelude::*;

/// Sets `target` to the `EVAL_DAG`. The function is empty if it is not known.
pub(crate) fn eval_dag_function(w: &mut W, signature: &str, target: &str, dag: &Option<U::EvalDag>) -> Result<()> {
    wr!(w; "void ", signature, "\n" "{\n");
    if let Some(dag) = dag {
        let mut args = cat!(dag.dep_index.len() - 1);
        for (name, values) in dag.arrays() {
            if values.is_empty() {
                args.push_str(", NULL");
                continue;
            }
            let list = join(values.iter(), ", ", |value| Ok(istr(*value)))?;
            wr!(w; "  static const int ", name, "[] = {", list, "};\n");
            args.push_str(", ");
            args.push_str(name);
        }
        wr!(w; "  ", target, " = allocEvalDAG(", &args, ");\n");
    }
    w.lit("}");
    Ok(())
}

pub(crate) fn function_xxx_system(w: &mut W, eqs: &List<Ref<Eq>>, name: &str, n: i32, prefix: &str) -> Result<()> {
    let mut chunks = W::buffer();
    let calls = text(|w| {
        equations_call(
            w,
            eqs,
            prefix,
            &SimCodeFunction::contextSimulationNonDiscrete(),
            "data->simulationInfo->evalSelection",
            true,
            &mut chunks,
        )
    })?;
    w.lit("/* forwarded equations */\n");
    w.try_lines(eqs.iter(), |w, eq| {
        wr!(w; equation_forward(eq, prefix, &SimCodeFunction::contextSimulationNonDiscrete())?);
        Ok(())
    })?;
    wr!(w;
        SNL,
        NL,
        &chunks, SNL,
        "static void function", name, "_system", n, "(DATA *data, threadData_t *threadData)\n"
        "{\n",
        in 2 { &calls, SNL },
        "}"
    );
    Ok(())
}

pub(crate) fn function_xxx_systems(
    w: &mut W,
    eqs: &List<List<Ref<Eq>>>,
    name: &str,
    lp: &mut W,
    var_decls: &mut W,
    prefix: &str,
) -> Result<()> {
    let funcs = text(|w| {
        w.try_iter_idx(eqs.iter(), 0, "\n", |w, i0, eq| {
            function_xxx_system(w, eq, name, i0, prefix)
        })
    })?;
    let length = eqs.len();
    match length {
        0 => {
            wr!(lp; "/* no ", name, " systems */");
        }
        1 => {
            wr!(lp; "function", name, "_system0(data, threadData);");
            wr!(w; &funcs);
        }
        _ => {
            var_decls.lit("int id;\n");
            wr!(lp;
                "for (id = 0; id < ", length, "; id++) {\n",
                in 2 { "function", name, "_systems[id](data, threadData);\n" },
                "}"
            );
            wr!(w;
                &funcs, SNL,
                "OMC_DISABLE_OPT\n"
                "static void (*const function", name, "_systems[", length,
                "])(DATA *, threadData_t *threadData) = {\n"
            );
            w.try_indent(2, |w| {
                w.try_iter_idx(eqs.iter(), 0, ",\n", |w, i0, _| {
                    wr!(w; "function", name, "_system", i0);
                    Ok(())
                })?;
                w.soft_nl();
                Ok(())
            })?;
            w.lit("};");
        }
    }
    Ok(())
}

pub(crate) fn equation_names_array_format(
    w: &mut W,
    eq: &Ref<Eq>,
    ctx: &Context,
    name: &str,
    array_index: i32,
    array_eqs: &mut W,
    forward_eqs: &mut W,
    prefix: &str,
) -> Result<()> {
    if let Context::SIMULATION_CONTEXT { genDiscrete: true, .. } = ctx {
        if let Eq::SES_ALGORITHM { statements, .. } = &**eq
            && statements.is_empty()
        {
        } else {
            let ix = equation_index(eq)?;
            wr!(array_eqs; symbol_name(prefix, "eqFunction"), "_", &ix, ",\n");
            wr!(forward_eqs;
                "extern void ", symbol_name(prefix, "eqFunction"), "_", &ix,
                "(DATA* data, threadData_t *threadData);\n"
            );
            let body = cat!("function", name, "_systems[", array_index, "](data);");
            equation_with_profile(w, &ix, &body)?;
        }
    } else {
        if let Eq::SES_ALGORITHM { statements, .. } = &**eq
            && statements.is_empty()
        {
        } else {
            let ix = equation_index(eq)?;
            wr!(array_eqs; symbol_name(prefix, "eqFunction"), "_", &ix, ",\n");
            wr!(forward_eqs;
                "extern void ", symbol_name(prefix, "eqFunction"), "_", &ix,
                "(DATA* data, threadData_t *threadData);\n"
            );
            let body = txt!(
                "// ", symbol_name(prefix, "eqFunction"), "_", &ix, "(data, threadData);\n"
                "function", name, "_systems[", array_index, "](data);"
            );
            equation_with_profile(w, &ix, body.str())?;
        }
    }
    Ok(())
}

pub(crate) fn function_xxx_systems_array_format(
    w: &mut W,
    eqlstlst: &List<List<Ref<Eq>>>,
    name: &str,
    fncalls: &mut W,
    nrfuncs: &mut W,
    prefix: &str,
) -> Result<()> {
    if eqlstlst.is_empty() {
        nrfuncs.lit("0");
        wr!(w;
            "/* no ", name, " systems */\n"
            "static void (**function", name, "_systems)(DATA *,  threadData_t *) = NULL;"
        );
    } else if let Some([x]) = elems(eqlstlst)
        && x.is_empty()
    {
        nrfuncs.lit("0");
        wr!(w;
            "/* no ", name, " systems */\n"
            "static void (**function", name, "_systems)(DATA *,  threadData_t *) = NULL;"
        );
    } else if let Some([eqlst]) = elems(eqlstlst) {
        wr!(nrfuncs; eqlst.len());
        let mut array_eqs = W::buffer();
        let mut forward_eqs = W::buffer();
        fncalls.try_iter_idx(eqlst.iter(), 0, "\n", |w, i0, eq| {
            equation_names_array_format(
                w,
                eq,
                &SimCodeFunction::contextSimulationNonDiscrete(),
                name,
                i0,
                &mut array_eqs,
                &mut forward_eqs,
                prefix,
            )
        })?;
        wr!(w;
            "/* forwarded equations */\n",
            &forward_eqs, SNL,
            "\n"
            "static void (*function", name, "_systems[", &*nrfuncs, "])(DATA *,  threadData_t *) = {\n",
            in 2 { &array_eqs, SNL },
            "};\n"
            "\n"
        );
    } else {
        wr!(w; error(&cat!("TODO more than ODE list in ", name, " systems"))?);
    }
    Ok(())
}

pub(crate) fn function_ode(w: &mut W, derivativ_equations: &List<List<Ref<Eq>>>, prefix: &str) -> Result<()> {
    System::tmpTickReset(0);
    let mut nrfuncs = W::buffer();
    let mut var_decls = W::buffer();
    let mut fncalls = W::buffer();
    let systems = if config_bool(&Flags::PARMODAUTO)? {
        text(|w| function_xxx_systems_array_format(w, derivativ_equations, "ODE", &mut fncalls, &mut nrfuncs, prefix))?
    } else {
        text(|w| function_xxx_systems(w, derivativ_equations, "ODE", &mut fncalls, &mut var_decls, prefix))?
    };
    wr!(w;
        "", SNL,
        &systems, SNL,
        "\n"
        "int ", symbol_name(prefix, "functionODE"), "(DATA *data, threadData_t *threadData)\n"
        "{\n"
        "#if !defined(OMC_MINIMAL_RUNTIME)\n",
        in 2 {
            if Config::profileFunctions()? { "" } else { "if (measure_time_flag) " },
            "rt_tick(SIM_TIMER_FUNCTION_ODE);\n"
        },
        "#endif\n"
        "\n"
    );
    w.try_indent(2, |w| {
        wr!(w;
            &var_decls, SNL,
            "\n"
            "data->simulationInfo->callStatistics.functionODE++;\n"
            "\n",
            symbol_name(prefix, "functionLocalKnownVars"), "(data, threadData);\n"
        );
        if config_bool(&Flags::PARMODAUTO)? {
            w.lit("PM_evaluate_ODE_system(pm_model);");
        } else {
            wr!(w; &fncalls);
        }
        wr!(w; SNL, NL);
        Ok(())
    })?;
    wr!(w;
        "#if !defined(OMC_MINIMAL_RUNTIME)\n",
        in 2 {
            if Config::profileFunctions()? { "" } else { "if (measure_time_flag) " },
            "rt_accumulate(SIM_TIMER_FUNCTION_ODE);\n"
        },
        "#endif\n"
        "\n"
        "  return 0;\n"
        "}"
    );
    Ok(())
}

pub(crate) fn function_algebraic(w: &mut W, algebraic_equations: &List<List<Ref<Eq>>>, prefix: &str) -> Result<()> {
    let mut var_decls = W::buffer();
    let mut fncalls = W::buffer();
    wr!(w;
        @function_xxx_systems(algebraic_equations, "Alg", &mut fncalls, &mut var_decls, prefix), SNL,
        "/* for continuous time variables */\n"
        "int ", symbol_name(prefix, "functionAlgebraics"), "(DATA *data, threadData_t *threadData)\n"
        "{\n",
        in 2 {
            &var_decls, SNL,
            NL
        },
        "#if !defined(OMC_MINIMAL_RUNTIME)\n",
        in 2 {
            if Config::profileFunctions()? { "" } else { "if (measure_time_flag) " },
            "rt_tick(SIM_TIMER_ALGEBRAICS);\n"
        },
        "#endif\n"
        "  data->simulationInfo->callStatistics.functionAlgebraics++;\n"
        "\n",
        in 2 {
            symbol_name(prefix, "function_savePreSynchronous"), "(data, threadData);\n"
            "\n",
            &fncalls, SNL,
            NL
        },
        "#if !defined(OMC_MINIMAL_RUNTIME)\n",
        in 2 {
            if Config::profileFunctions()? { "" } else { "if (measure_time_flag) " },
            "rt_accumulate(SIM_TIMER_ALGEBRAICS);\n"
        },
        "#endif\n"
        "\n"
        "  return 0;\n"
        "}"
    );
    Ok(())
}

pub(crate) fn function_dae(w: &mut W, all_equations_plus_when: &List<Ref<Eq>>, prefix: &str) -> Result<()> {
    let mut chunks = W::buffer();
    let calls = text(|w| {
        equations_call(
            w,
            all_equations_plus_when,
            prefix,
            &SimCodeFunction::contextSimulationDiscrete(),
            "",
            false,
            &mut chunks,
        )
    })?;
    w.try_lines(all_equations_plus_when.iter(), |w, eq| {
        equation_impl(w, None, eq, &SimCodeFunction::contextSimulationDiscrete(), prefix)
    })?;
    wr!(w;
        SNL,
        NL,
        &chunks, SNL,
        "OMC_DISABLE_OPT\n"
        "int ", symbol_name(prefix, "functionDAE"), "(DATA *data, threadData_t *threadData)\n"
        "{\n"
        "  int equationIndexes[1] = {0};\n",
        in 2 { add_roots_temp_array()?, SNL },
        "#if !defined(OMC_MINIMAL_RUNTIME)\n",
        in 2 {
            if Config::profileFunctions()? { "" } else { "if (measure_time_flag) " }, "rt_tick(SIM_TIMER_DAE);\n"
        },
        "#endif\n"
        "\n"
        "  data->simulationInfo->needToIterate = 0;\n"
        "  data->simulationInfo->discreteCall = 1;\n",
        in 2 {
            symbol_name(prefix, "functionLocalKnownVars"), "(data, threadData);\n",
            &calls, SNL,
            "data->simulationInfo->discreteCall = 0;\n"
            "\n"
        },
        "#if !defined(OMC_MINIMAL_RUNTIME)\n",
        in 2 {
            if Config::profileFunctions()? { "" } else { "if (measure_time_flag) " },
            "rt_accumulate(SIM_TIMER_DAE);\n"
        },
        "#endif\n"
        "  return 0;\n"
        "}"
    );
    Ok(())
}

pub(crate) fn function_local_known_vars(w: &mut W, local_known_vars: &List<Ref<Eq>>, prefix: &str) -> Result<()> {
    let mut chunks = W::buffer();
    let calls = text(|w| {
        equations_call(
            w,
            local_known_vars,
            prefix,
            &SimCodeFunction::contextSimulationDiscrete(),
            "",
            true,
            &mut chunks,
        )
    })?;
    w.try_lines(local_known_vars.iter(), |w, eq| {
        equation_impl(w, None, eq, &SimCodeFunction::contextSimulationDiscrete(), prefix)
    })?;
    wr!(w;
        SNL,
        NL,
        &chunks, SNL,
        "int ", symbol_name(prefix, "functionLocalKnownVars"), "(DATA *data, threadData_t *threadData)\n"
        "{\n",
        in 2 {
            &calls, SNL,
            "\n"
            "return 0;\n"
        },
        "}"
    );
    Ok(())
}

/// Writes the equations to `eq_funcs`, or to files if there are more than
/// `equations_per_file`, and the calls of the functions to `w`.
#[allow(clippy::too_many_arguments)]
pub(crate) fn function_equations_multi_files(
    w: &mut W,
    in_eqs: &List<Ref<Eq>>,
    num_eqs: i32,
    equations_per_file: i32,
    file_name_prefix: &str,
    full_path_prefix: &str,
    prefix: &str,
    func_name: &str,
    part_name: &str,
    eq_funcs: &mut W,
    is_static: bool,
    no_opt: bool,
) -> Result<()> {
    System::tmpTickReset(0);
    let mut file = W::buffer();
    for (i0, eqs) in L::balancedPartition(in_eqs.clone(), equations_per_file)?
        .iter()
        .enumerate()
    {
        let name = cat!(prefix, "_", func_name, "_", i0 as i32);
        wr!(eq_funcs; "void ", &name, "(DATA *data, threadData_t *threadData);\n");
        let functions = |w: &mut W| -> Result<()> {
            w.try_lines(eqs.iter(), |w, eq| {
                equation_impl2(
                    w,
                    None,
                    eq,
                    &SimCodeFunction::contextSimulationDiscrete(),
                    prefix,
                    is_static,
                    no_opt,
                )
            })?;
            let mut chunks = W::buffer();
            let calls =
                text(|w| equations_call(w, eqs, prefix, &SimCodeFunction::contextOther(), "", false, &mut chunks))?;
            wr!(w;
                NL,
                &chunks, SNL,
                "OMC_DISABLE_OPT\n"
                "void ", &name, "(DATA *data, threadData_t *threadData)\n"
                "{\n",
                in 2 { &calls, SNL },
                "}"
            );
            Ok(())
        };
        if num_eqs > equations_per_file {
            let mut part = PartFile::new(full_path_prefix, file_name_prefix, part_name)?;
            wr!(part.w;
                @simulation_file_header(file_name_prefix), SNL,
                "#if defined(__cplusplus)\n"
                "extern \"C\" {\n"
                "#endif\n"
            );
            functions(&mut part.w)?;
            wr!(part.w; "\n" "#if defined(__cplusplus)\n" "}\n" "#endif");
            part.write()?;
        } else {
            functions(&mut file)?;
        }
        wr!(w; &name, "(data, threadData);\n");
    }
    eq_funcs.put(&file);
    Ok(())
}
