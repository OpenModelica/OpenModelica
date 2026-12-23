//! Clocked partitions.

use super::prelude::*;

pub(crate) fn function_save_pre_synchronous(
    w: &mut W,
    sub_partitions: &List<SimCode::SubPartition>,
    prefix: &str,
) -> Result<()> {
    let pre_vars = text(|w| {
        w.try_lines(sub_partitions.iter(), |w, sub_partition| {
            function_save_pre_synchronous1(w, sub_partition)
        })
    })?;
    wr!(w;
        "/* %v% = pre(%v%)*/\n"
        "void ", symbol_name(prefix, "function_savePreSynchronous"), "(DATA *data, threadData_t *threadData)\n"
        "{\n",
        in 2 { &pre_vars, SNL },
        "}"
    );
    Ok(())
}

pub(crate) fn function_save_pre_synchronous1(w: &mut W, sub_partition: &SimCode::SubPartition) -> Result<()> {
    function_save_pre_synchronous2(w, &sub_partition.vars)
}

pub(crate) fn function_save_pre_synchronous2(w: &mut W, vars: &List<(Ref<SimVar>, bool)>) -> Result<()> {
    w.try_lines(vars.iter(), |w, var| {
        wr!(w; function_save_pre_synchronous3(var)?);
        Ok(())
    })
}

pub(crate) fn function_save_pre_synchronous3(var: &(Ref<SimVar>, bool)) -> Result<String> {
    let (sim_var, _) = var;
    if let Some(c) = &sim_var.arrayCref
        && let AliasVariable::NOALIAS { .. } = &sim_var.aliasvar
    {
        Ok(cat!(cref(c, "")?, " = ", cref_pre(c)?, ";"))
    } else if let AliasVariable::NOALIAS { .. } = &sim_var.aliasvar {
        Ok(cat!(cref(&sim_var.name, "")?, " = ", cref_pre(&sim_var.name)?, ";"))
    } else {
        Ok(String::new())
    }
}

pub(crate) fn is_event_clock(clock: &Ref<DAE::ClockKind>) -> Result<&'static str> {
    if let DAE::ClockKind::EVENT_CLOCK { .. } = &**clock {
        bool_str_c(true)
    } else {
        bool_str_c(false)
    }
}

pub(crate) fn function_init_synchronous(
    w: &mut W,
    clocked_partitions: &List<SimCode::ClockedPartition>,
    prefix: &str,
) -> Result<()> {
    let body = text(|w| {
        w.try_iter_idx(clocked_partitions.iter(), 0, None, |w, base_clock_idx, partition| {
            let mut l = Locals::default();
            let base_clock_str = text(|w| {
                base_clock_init(
                    w,
                    &partition.baseClock,
                    base_clock_idx,
                    &partition.subPartitions,
                    &mut l.d(),
                )
            })?;
            wr!(w; &l.vars, SNL, &l.aux, SNL, &base_clock_str);
            Ok(())
        })
    })?;
    wr!(w;
        "/* Initializes the clocks of model. */\n"
        "void ", symbol_name(prefix, "function_initSynchronous"), "(DATA *data, threadData_t *threadData)\n"
        "{\n",
        in 2 {
            "data->simulationInfo->baseClocks = (BASECLOCK_DATA*) calloc(", clocked_partitions.len(),
            ", sizeof(BASECLOCK_DATA));\n"
            "\n",
            &body, SNL
        },
        "}"
    );
    Ok(())
}

pub(crate) fn base_clock_init(
    w: &mut W,
    base_clock: &Ref<DAE::ClockKind>,
    base_clock_idx: i32,
    sub_partitions: &List<SimCode::SubPartition>,
    d: &mut Decls,
) -> Result<()> {
    let mut pre = W::buffer();
    let interval_counter: Str = match &**base_clock {
        DAE::ClockKind::RATIONAL_CLOCK { intervalCounter, .. } => {
            if Expression::isConst(intervalCounter.clone())? {
                dae_exp(intervalCounter, &SimCodeFunction::contextOther(), &mut pre, d)?.into()
            } else {
                "-1 /* Interval set in _updateSynchronous */".into()
            }
        }
        DAE::ClockKind::INFERRED_CLOCK { .. } => "1".into(),
        _ => "-1".into(),
    };
    let resolution: Str = if let DAE::ClockKind::RATIONAL_CLOCK { resolution, .. } = &**base_clock {
        dae_exp(resolution, &SimCodeFunction::contextOther(), &mut pre, d)?.into()
    } else {
        "1".into()
    };
    let start_interval: Str = if let DAE::ClockKind::EVENT_CLOCK { startInterval, .. } = &**base_clock {
        dae_exp(startInterval, &SimCodeFunction::contextOther(), &mut pre, d)?.into()
    } else {
        "0".into()
    };
    let interval: Str = match &**base_clock {
        DAE::ClockKind::REAL_CLOCK { interval } => {
            if Expression::isConst(interval.clone())? {
                dae_exp(interval, &SimCodeFunction::contextOther(), &mut pre, d)?.into()
            } else {
                "-1 /* Interval set in _updateSynchronous */".into()
            }
        }
        DAE::ClockKind::INFERRED_CLOCK { .. } => "1".into(),
        _ => "-1".into(),
    };
    let compute_interval = if let DAE::ClockKind::RATIONAL_CLOCK { intervalCounter, .. } = &**base_clock {
        if Expression::isConst(intervalCounter.clone())? {
            cat!(
                "data->simulationInfo->baseClocks[",
                base_clock_idx,
                "].interval = DIVISION((modelica_real)data->simulationInfo->baseClocks[",
                base_clock_idx,
                "].intervalCounter, (modelica_real)data->simulationInfo->baseClocks[",
                base_clock_idx,
                "].resolution, \"base-clock[",
                base_clock_idx,
                "].interval = intervalCounter/resolution\");"
            )
        } else {
            String::new()
        }
    } else {
        String::new()
    };
    let sub_clocks_info = text(|w| {
        w.try_iter_idx(sub_partitions.iter(), 0, "\n", |w, sub_clock_idx, sub_partition| {
            sub_partition_str(w, sub_partition, base_clock_idx, sub_clock_idx)
        })
    })?;
    let warning = if let DAE::ClockKind::INFERRED_CLOCK { .. } = &**base_clock {
        "warningStreamPrint(OMC_LOG_STDOUT, 0, \"Inferred clock, using default clock \
         \\'Clock(intervalCounter=1, resolution=1)\\'\");"
    } else {
        ""
    };
    wr!(w;
        "/* Base-Clock ", base_clock_idx, " */\n",
        warning, SNL,
        "data->simulationInfo->baseClocks[", base_clock_idx, "] = (BASECLOCK_DATA){\n",
        in 2 {
            ".resolution = ", &resolution, ",\n"
            ".intervalCounter = ", &interval_counter, ",\n"
            ".interval = ", &interval, ",\n"
            ".nSubClocks = ", sub_partitions.len(), ",\n"
            ".isEventClock = ", is_event_clock(base_clock)?, ",\n"
            ".stats = (CLOCK_STATS){", &start_interval, ", 0, -1}};\n"
        },
        &compute_interval, SNL,
        "data->simulationInfo->baseClocks[", base_clock_idx, "].subClocks = (SUBCLOCK_DATA*) calloc(",
        sub_partitions.len(), ", sizeof(SUBCLOCK_DATA));\n",
        &sub_clocks_info, SNL,
        NL
    );
    Ok(())
}

pub(crate) fn sub_partition_str(
    w: &mut W,
    sub_partition: &SimCode::SubPartition,
    base_clock_idx: i32,
    sub_clock_idx: i32,
) -> Result<()> {
    if let BackendDAE::SubClock::SUBCLOCK { solver, shift, factor } = &sub_partition.subClock {
        let method_str = if solver.is_none() { "" } else { "External" };
        wr!(w;
            "data->simulationInfo->baseClocks[", base_clock_idx, "].subClocks[", sub_clock_idx,
            "] = (SUBCLOCK_DATA) {\n",
            in 2 {
                ".shift = ", make_c_rational(shift)?, ",\n"
                ".factor = ", make_c_rational(factor)?, ",\n"
                ".solverMethod = \"", method_str, "\",\n"
                ".holdEvents = ", bool_str_c(sub_partition.holdEvents)?, ",\n"
                ".stats = (CLOCK_STATS) {0, 0, -1}};"
            }
        );
    }
    Ok(())
}

pub(crate) fn make_c_rational(rational: &MMath::Rational) -> Result<String> {
    Ok(cat!("makeRATIONAL(", rational.nom, ", ", rational.denom, ")"))
}

pub(crate) fn function_update_synchronous(
    w: &mut W,
    clocked_partitions: &List<SimCode::ClockedPartition>,
    prefix: &str,
) -> Result<()> {
    let mut l = Locals::default();
    let body = text(|w| {
        w.try_iter_idx(clocked_partitions.iter(), 0, "\n", |w, i, partition| {
            let case_body = text(|w| update_partition(w, &partition.baseClock, &mut l.d()))?;
            wr!(w;
                "case ", i, ":\n",
                in 2 {
                    &case_body, SNL,
                    "break;"
                }
            );
            Ok(())
        })
    })?;
    wr!(w;
        &l.aux, SNL,
        "/* Update base-clock. */\n"
        "void ", symbol_name(prefix, "function_updateSynchronous"),
        "(DATA *data, threadData_t *threadData, long base_idx)\n"
        "{\n",
        in 2 {
            &l.vars, SNL,
            "modelica_boolean ret;\n"
            "switch (base_idx) {\n",
            in 2 {
                &body, SNL,
                "default:\n"
                "  raiseStreamPrint(threadData, \"Internal Error: unknown base partition %ld\", base_idx);\n"
                "  break;\n"
            },
            "}\n"
        },
        "}"
    );
    Ok(())
}

pub(crate) fn update_partition(w: &mut W, base_clock: &Ref<DAE::ClockKind>, d: &mut Decls) -> Result<()> {
    let mut pre = W::buffer();
    match &**base_clock {
        DAE::ClockKind::RATIONAL_CLOCK { intervalCounter, .. } => {
            if Expression::isConst(intervalCounter.clone())? {
                w.lit("/* Nothing to do */");
            } else {
                let interval_counter_str = dae_exp(intervalCounter, &SimCodeFunction::contextOther(), &mut pre, d)?;
                wr!(w;
                    &pre, SNL,
                    "data->simulationInfo->baseClocks[base_idx].intervalCounter = ", &interval_counter_str, ";\n"
                    "data->simulationInfo->baseClocks[base_idx].interval = "
                    "DIVISION((modelica_real)data->simulationInfo->baseClocks[base_idx].intervalCounter, "
                    "(modelica_real)data->simulationInfo->baseClocks[base_idx].resolution, "
                    "\"intervalCounter/resolution\");"
                );
            }
        }
        DAE::ClockKind::REAL_CLOCK { interval } => {
            if Expression::isConst(interval.clone())? {
                w.lit("/* Nothing to do */");
            } else {
                let interval = dae_exp(interval, &SimCodeFunction::contextOther(), &mut pre, d)?;
                wr!(w; &pre, SNL, "data->simulationInfo->baseClocks[base_idx].interval = ", &interval, ";");
            }
        }
        DAE::ClockKind::INFERRED_CLOCK { .. }
        | DAE::ClockKind::SOLVER_CLOCK { .. }
        | DAE::ClockKind::EVENT_CLOCK { .. } => {
            w.lit("/* Nothing to do */");
        }
    }
    Ok(())
}

pub(crate) fn function_systems_synchronous_sub_clocks(
    w: &mut W,
    sub_partitions: &List<SimCode::SubPartition>,
    base_idx: i32,
    prefix: &str,
) -> Result<()> {
    let sub_cases = text(|w| {
        w.try_iter_idx(sub_partitions.iter(), 0, "\n", |w, sub_idx, _| {
            let name = cat!("functionEquationsSynchronous_system_", base_idx, "_", sub_idx);
            wr!(w;
                "case ", sub_idx, ":\n",
                in 2 {
                    "ret = ", symbol_name(prefix, &name), "(data, threadData);\n"
                    "break;"
                }
            );
            Ok(())
        })
    })?;
    wr!(w;
        "case ", base_idx, ":\n"
        "  switch (sub_idx) {\n",
        in 4 {
            &sub_cases, SNL,
            "default:\n"
            "  raiseStreamPrint(threadData, \"Internal Error: unknown sub-clock partition %ld\", sub_idx);\n"
            "  ret = 1;\n"
            "  break;\n"
        },
        "  }\n"
        "  break;"
    );
    Ok(())
}

pub(crate) fn function_systems_synchronous(
    w: &mut W,
    clocked_partitions: &List<SimCode::ClockedPartition>,
    prefix: &str,
) -> Result<()> {
    let base_cases = text(|w| {
        w.try_iter_idx(clocked_partitions.iter(), 0, "\n", |w, base_idx, partition| {
            if !partition.subPartitions.is_empty() {
                function_systems_synchronous_sub_clocks(w, &partition.subPartitions, base_idx, prefix)?;
            } else {
                let name = cat!("functionEquationsSynchronous_system_", base_idx, "_0");
                wr!(w;
                    "case ", base_idx, ": // this is a fake function call for CLOCKED_PARTITION(subPartitions = {})\n",
                    in 2 {
                        "ret = ", symbol_name(prefix, &name), "(data, threadData);\n"
                        "break;"
                    }
                );
            }
            Ok(())
        })
    })?;
    let systs = text(|w| {
        w.try_iter_idx(clocked_partitions.iter(), 0, "\n", |w, base_idx, partition| {
            if !partition.subPartitions.is_empty() {
                let func_call = text(|w| {
                    w.try_iter_idx(partition.subPartitions.iter(), 0, "\n", |w, sub_idx, sub_part| {
                        function_equations_synchronous(
                            w,
                            base_idx,
                            sub_idx,
                            &listAppend(sub_part.equations.clone(), sub_part.removedEquations.clone()),
                            prefix,
                        )
                    })
                })?;
                wr!(w; &func_call);
            } else {
                wr!(w;
                    "int ", symbol_name(prefix, &cat!("functionEquationsSynchronous_system_", base_idx, "_0")),
                    "(DATA *data, threadData_t *threadData)\n"
                    "{\n"
                    "  int i;\n"
                    "  // do nothing, this is a fake function for CLOCKED_PARTITION(subPartitions = {})\n"
                    "  return 0;\n"
                    "}"
                );
            }
            Ok(())
        })
    })?;
    wr!(w;
        NL,
        &systs, SNL,
        "\n"
        "/* Clocked systems equations */\n"
        "int ", symbol_name(prefix, "function_equationsSynchronous"),
        "(DATA *data, threadData_t *threadData, long base_idx, long sub_idx)\n"
        "{\n"
        "  int ret;\n"
        "\n"
        "  switch (base_idx) {\n",
        in 4 {
            &base_cases, SNL,
            "default:\n"
            "  raiseStreamPrint(threadData, \"Internal Error: unknown base-clock partition %ld\", base_idx);\n"
            "  ret = 1;\n"
            "  break;\n"
        },
        "  }\n"
        "\n"
        "  return ret;\n"
        "}"
    );
    Ok(())
}

pub(crate) fn function_equations_synchronous(
    w: &mut W,
    base_idx: i32,
    sub_idx: i32,
    equations: &List<Ref<Eq>>,
    prefix: &str,
) -> Result<()> {
    let mut chunks = W::buffer();
    let calls = text(|w| {
        equations_call(
            w,
            equations,
            prefix,
            &SimCodeFunction::contextSimulationDiscrete(),
            "",
            true,
            &mut chunks,
        )
    })?;
    let clock = Some((base_idx as u32, sub_idx as u32));
    w.try_lines(equations.iter(), |w, eq| {
        equation_impl(w, clock, eq, &SimCodeFunction::contextOther(), prefix)
    })?;
    wr!(w;
        SNL,
        NL,
        &chunks, SNL,
        "int ", symbol_name(prefix, &cat!("functionEquationsSynchronous_system_", base_idx, "_", sub_idx)),
        "(DATA *data, threadData_t *threadData)\n"
        "{\n"
        "  int i;\n"
        "\n",
        in 2 {
            add_roots_temp_array()?, SNL,
            NL,
            &calls, SNL,
            "\n"
            "return 0;\n"
        },
        "}"
    );
    Ok(())
}
