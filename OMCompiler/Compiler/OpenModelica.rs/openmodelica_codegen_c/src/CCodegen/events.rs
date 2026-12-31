//! Zero crossings, relations, samples and time events.

use super::prelude::*;

pub(crate) fn function_init_sample(w: &mut W, time_events: &List<BackendDAE::TimeEvent>, prefix: &str) -> Result<()> {
    let mut l = Locals::default();
    let body = text(|w| {
        for time_event in time_events.iter() {
            if let BackendDAE::TimeEvent::SAMPLE_TIME_EVENT {
                iter,
                index,
                startExp,
                intervalExp,
            } = time_event
            {
                let mut pre = W::buffer();
                let for_head = text(|w| {
                    for_iterators_head(w, iter, &SimCodeFunction::contextZeroCross(), &mut pre, &mut l.d(), "")
                })?;
                let for_body = if let Some(iter) = iter {
                    cat!(
                        "int tmp = ",
                        for_iterators_flat_index(iter, &SimCodeFunction::contextZeroCross(), &mut pre, &mut l.d(), "")?,
                        ";"
                    )
                } else {
                    String::new()
                };
                let for_tail = text(|w| for_iterators_tail(w, iter))?;
                // Iterated samples are stored at base + flattened iteration offset, whatever the
                // order of the loops.
                let base_index = *index;
                let sample_index = if iter.is_some() {
                    cat!(base_index, " + tmp")
                } else {
                    istr(base_index)
                };
                let pos = if iter.is_some() { "sample_base + tmp" } else { "i" };
                let block_head = if iter.is_some() { "{ long sample_base = i;" } else { "" };
                let block_tail = if iter.is_some() { "}" } else { "" };
                let e1 = dae_exp(startExp, &SimCodeFunction::contextOther(), &mut pre, &mut l.d())?;
                let e2 = dae_exp(intervalExp, &SimCodeFunction::contextOther(), &mut pre, &mut l.d())?;
                wr!(w;
                    block_head, SNL,
                    &for_head, SNL,
                    &pre, SNL,
                    &for_body, SNL,
                    "/* sample ", *index, " */\n"
                    "data->modelData->samplesInfo[", pos, "].index = ", &sample_index, ";\n"
                    "data->modelData->samplesInfo[", pos, "].start = ", &e1, ";\n"
                    "data->modelData->samplesInfo[", pos, "].interval = ", &e2,
                    " /* (max real for single time events) */;\n"
                    "i++;\n",
                    &for_tail, SNL,
                    block_tail
                );
            }
        }
        Ok(())
    })?;
    let res = txt!(
        "/* Initializes the raw time events of the simulation using the now\n"
        "   calcualted parameters. */\n"
        "void ", symbol_name(prefix, "function_initSample"), "(DATA *data, threadData_t *threadData)\n"
        "{\n"
        "  long i=0;\n",
        in 2 {
            &l.vars, SNL,
            &body, SNL
        },
        "}"
    );
    wr!(w; &l.aux, SNL, &res);
    Ok(())
}

pub(crate) fn function_zero_crossing(
    w: &mut W,
    zero_crossings: &List<BackendDAE::ZeroCrossing>,
    equations_for_zero_crossings: &List<Ref<Eq>>,
    prefix: &str,
) -> Result<()> {
    let mut l = Locals::default();
    let forward_eqs = text(|w| {
        w.try_lines(equations_for_zero_crossings.iter(), |w, eq| {
            wr!(w; equation_forward(eq, prefix, &SimCodeFunction::contextSimulationNonDiscrete())?);
            Ok(())
        })
    })?;
    let zero_crossings_code = text(|w| zero_crossings_tpl(w, zero_crossings, &mut l.d()))?;
    let mut chunks = W::buffer();
    let calls = text(|w| {
        equations_call(
            w,
            equations_for_zero_crossings,
            prefix,
            &SimCodeFunction::contextZeroCross(),
            "",
            true,
            &mut chunks,
        )
    })?;
    wr!(w;
        "/* forwarded equations */\n",
        &forward_eqs, SNL,
        NL,
        &chunks, SNL,
        "int ", symbol_name(prefix, "function_ZeroCrossingsEquations"), "(DATA *data, threadData_t *threadData)\n"
        "{\n"
        "  data->simulationInfo->callStatistics.functionZeroCrossingsEquations++;\n"
        "\n",
        in 2 {
            &calls, SNL,
            "\n"
            "return 0;\n"
        },
        "}\n"
        "\n"
        "int ", symbol_name(prefix, "function_ZeroCrossings"),
        "(DATA *data, threadData_t *threadData, double *gout)\n"
        "{\n"
        "  const int *equationIndexes = NULL;\n"
        "\n",
        in 2 {
            &l.vars, SNL,
            "modelica_integer current_index = 0;\n"
            "modelica_integer start_index;\n"
            "\n"
        },
        "#if !defined(OMC_MINIMAL_RUNTIME)\n",
        in 2 {
            if Config::profileFunctions()? { "" } else { "if (measure_time_flag) " }, "rt_tick(SIM_TIMER_ZC);\n"
        },
        "#endif\n"
        "  data->simulationInfo->callStatistics.functionZeroCrossings++;\n"
        "\n",
        in 2 {
            &zero_crossings_code, SNL,
            NL
        },
        "#if !defined(OMC_MINIMAL_RUNTIME)\n",
        in 2 {
            if Config::profileFunctions()? { "" } else { "if (measure_time_flag) " },
            "rt_accumulate(SIM_TIMER_ZC);\n"
        },
        "#endif\n"
        "\n"
        "  _return: OMC_LABEL_UNUSED ;\n",
        in 2 {
            &l.frees, SNL,
            "return 0;\n"
        },
        "}"
    );
    Ok(())
}

pub(crate) fn zero_crossings_tpl(
    w: &mut W,
    zero_crossings: &List<BackendDAE::ZeroCrossing>,
    d: &mut Decls,
) -> Result<()> {
    w.try_iter_empty(zero_crossings.iter(), "\n", |w, it| {
        zero_crossing_tpl(w, it.index, &it.relation_, &it.iter, d)
    })
}

pub(crate) fn zero_crossing_tpl(
    w: &mut W,
    index1: i32,
    relation: &Ref<E>,
    iter: &Option<List<SimIterator>>,
    d: &mut Decls,
) -> Result<()> {
    let mut pre = W::buffer();
    let for_head = text(|w| for_iterators_head(w, iter, &SimCodeFunction::contextZeroCross(), &mut pre, d, ""))?;
    let for_body = if let Some(iter) = iter {
        cat!(
            "int tmp = ",
            for_iterators_flat_index(iter, &SimCodeFunction::contextZeroCross(), &mut pre, d, "")?,
            ";"
        )
    } else {
        String::new()
    };
    let tmp = if iter.is_some() { "+tmp" } else { "" };
    let for_tail = text(|w| for_iterators_tail(w, iter))?;
    // The iterator is only a C variable if this zero crossing has a for-loop of its own. The index
    // of an unrolled one is already correct.
    let zc_value = zero_crossing_value(
        index1,
        &U::stripAsubIfNoIter(relation.clone(), iter.is_some()),
        &mut pre,
        d,
    )?;
    if !zc_value.is_empty() {
        wr!(w;
            "start_index = current_index;\n",
            &for_head, SNL,
            &pre, SNL,
            &for_body, SNL,
            "gout[start_index", tmp, "] = ", &zc_value, ";\n"
            "current_index++;\n",
            &for_tail
        );
    }
    Ok(())
}

pub(crate) fn zero_crossing_value(index1: i32, relation: &Ref<E>, pre: &mut W, d: &mut Decls) -> Result<String> {
    match &**relation {
        E::RELATION { .. } | E::LBINARY { .. } | E::LUNARY { .. } => Ok(cat!(
            "(",
            dae_exp(relation, &SimCodeFunction::contextZeroCross(), pre, d)?,
            ") ? 1 : -1"
        )),
        E::CALL { path, expLst, .. }
            if let Path::IDENT { name } = &**path
                && name == "sample"
                && expLst.len() == 3 =>
        {
            Ok(String::new())
        }
        E::CALL { path, expLst, .. }
            if let Path::IDENT { name } = &**path
                && name == "integer"
                && let Some([exp, idx]) = elems(expLst) =>
        {
            let e1 = dae_exp(exp, &SimCodeFunction::contextZeroCross(), pre, d)?;
            let indx = dae_exp(idx, &SimCodeFunction::contextZeroCross(), pre, d)?;
            Ok(cat!(
                "(floor(",
                &e1,
                ") != floor(data->simulationInfo->mathEventsValuePre[",
                &indx,
                "])) ? 1 : -1"
            ))
        }
        E::CALL { path, expLst, .. }
            if let Path::IDENT { name } = &**path
                && name == "floor"
                && let Some([exp, idx]) = elems(expLst) =>
        {
            let e1 = dae_exp(exp, &SimCodeFunction::contextZeroCross(), pre, d)?;
            let indx = dae_exp(idx, &SimCodeFunction::contextZeroCross(), pre, d)?;
            Ok(cat!(
                "(floor(",
                &e1,
                ") != floor(data->simulationInfo->mathEventsValuePre[",
                &indx,
                "])) ? 1 : -1"
            ))
        }
        E::CALL { path, expLst, .. }
            if let Path::IDENT { name } = &**path
                && name == "ceil"
                && let Some([exp, idx]) = elems(expLst) =>
        {
            let e1 = dae_exp(exp, &SimCodeFunction::contextZeroCross(), pre, d)?;
            let indx = dae_exp(idx, &SimCodeFunction::contextZeroCross(), pre, d)?;
            Ok(cat!(
                "(ceil(",
                &e1,
                ") != ceil(data->simulationInfo->mathEventsValuePre[",
                &indx,
                "])) ? 1 : -1"
            ))
        }
        E::CALL { path, expLst, .. }
            if let Path::IDENT { name } = &**path
                && name == "mod"
                && let Some([exp1, exp2, idx]) = elems(expLst) =>
        {
            let e1 = dae_exp(exp1, &SimCodeFunction::contextZeroCross(), pre, d)?;
            let e2 = dae_exp(exp2, &SimCodeFunction::contextZeroCross(), pre, d)?;
            let indx = dae_exp(idx, &SimCodeFunction::contextZeroCross(), pre, d)?;
            let tvar1 = temp_decl("modelica_real", d)?;
            let tvar2 = temp_decl("modelica_real", d)?;
            wr!(pre;
                &tvar1, " = floor((", &e1, ") / (", &e2, "));\n",
                &tvar2, " = floor((data->simulationInfo->mathEventsValuePre[", &indx,
                "]) / (data->simulationInfo->mathEventsValuePre[", &indx, "+1]));\n"
            );
            Ok(cat!("(", &tvar1, " != ", &tvar2, ") ? 1 : -1"))
        }
        E::CALL { path, expLst, .. }
            if let Path::IDENT { name } = &**path
                && name == "div"
                && let Some([exp1, exp2, idx]) = elems(expLst) =>
        {
            let e1 = dae_exp(exp1, &SimCodeFunction::contextZeroCross(), pre, d)?;
            let e2 = dae_exp(exp2, &SimCodeFunction::contextZeroCross(), pre, d)?;
            let indx = dae_exp(idx, &SimCodeFunction::contextZeroCross(), pre, d)?;
            Ok(cat!(
                "(trunc((",
                &e1,
                ")/(",
                &e2,
                ")) != trunc(data->simulationInfo->mathEventsValuePre[",
                &indx,
                "]/data->simulationInfo->mathEventsValuePre[",
                &indx,
                "+1])) ? 1 : -1"
            ))
        }
        _ => error(&cat!(" UNKNOWN ZERO CROSSING for ", index1)),
    }
}

pub(crate) fn function_relations(w: &mut W, relations: &List<BackendDAE::ZeroCrossing>, prefix: &str) -> Result<()> {
    let mut l = Locals::default();
    let relations_code = text(|w| relations_tpl(w, relations, &SimCodeFunction::contextZeroCross(), &mut l.d()))?;
    let relations_code_else = text(|w| relations_tpl(w, relations, &SimCodeFunction::contextOther(), &mut l.d()))?;
    wr!(w;
        &l.aux, SNL,
        "\n"
        "int ", symbol_name(prefix, "function_updateRelations"),
        "(DATA *data, threadData_t *threadData, int evalforZeroCross)\n"
        "{\n"
        "  const int *equationIndexes = NULL;\n"
        "\n",
        in 2 {
            &l.vars, SNL,
            "modelica_integer current_index = 0;\n"
            "modelica_integer start_index;\n"
            "\n"
            "if(evalforZeroCross) {\n",
            in 2 { &relations_code, SNL },
            "} else {\n",
            in 2 { &relations_code_else, SNL },
            "}\n"
            "\n"
            "_return: OMC_LABEL_UNUSED ;\n",
            &l.frees, SNL,
            "return 0;\n"
        },
        "}"
    );
    Ok(())
}

/// The earliest time after the current one at which a relation switches that timeEventTrigger
/// recognizes, or DBL_MAX.
pub(crate) fn function_next_time_event(
    w: &mut W,
    relations: &List<BackendDAE::ZeroCrossing>,
    prefix: &str,
) -> Result<()> {
    let mut l = Locals::default();
    let triggers = text(|w| {
        w.try_lines(relations.iter(), |w, it| {
            if it.iter.is_none() {
                if let Some((trigger, after)) = &U::timeEventTrigger(&it.relation_)? {
                    let mut pre = W::buffer();
                    let e = dae_exp(trigger, &SimCodeFunction::contextOther(), &mut pre, &mut l.d())?;
                    wr!(w; &pre, SNL, "tEvent = ");
                    if *after {
                        wr!(w; "nextafter(", &e, ", DBL_MAX)");
                    } else {
                        wr!(w; &e);
                    }
                    wr!(w; ";\n" "if (tEvent > tNow && tEvent < tNext) tNext = tEvent;");
                }
            }
            Ok(())
        })
    })?;
    wr!(w;
        &l.aux, SNL,
        "double ", symbol_name(prefix, "function_nextTimeEvent"), "(DATA *data, threadData_t *threadData)\n"
        "{\n"
    );
    w.try_indent(2, |w| {
        if !triggers.is_empty() {
            wr!(w;
                &l.vars, SNL,
                "const double tNow = data->localData[0]->timeValue;\n"
                "double tEvent, tNext = DBL_MAX;\n",
                &triggers, SNL,
                &l.frees, SNL,
                "return tNext;"
            );
        } else {
            w.lit("return DBL_MAX;");
        }
        w.soft_nl();
        Ok(())
    })?;
    w.lit("}");
    Ok(())
}

pub(crate) fn relations_tpl(
    w: &mut W,
    relations: &List<BackendDAE::ZeroCrossing>,
    ctx: &Context,
    d: &mut Decls,
) -> Result<()> {
    w.try_iter_empty(relations.iter(), "\n", |w, it| {
        relation_tpl(w, it.index, &it.relation_, &it.iter, ctx, d)
    })
}

pub(crate) fn relation_tpl(
    w: &mut W,
    index1: i32,
    relation: &Ref<E>,
    iter: &Option<List<SimIterator>>,
    ctx: &Context,
    d: &mut Decls,
) -> Result<()> {
    let mut pre = W::buffer();
    let for_head = text(|w| for_iterators_head(w, iter, &SimCodeFunction::contextZeroCross(), &mut pre, d, ""))?;
    let for_body = if let Some(iter) = iter {
        cat!(
            "int tmp = ",
            for_iterators_flat_index(iter, &SimCodeFunction::contextZeroCross(), &mut pre, d, "")?,
            ";"
        )
    } else {
        String::new()
    };
    let tmp = if iter.is_some() { "+tmp" } else { "" };
    let for_tail = text(|w| for_iterators_tail(w, iter))?;
    // See zero_crossing_tpl.
    let strip_asub_if_no_iter = U::stripAsubIfNoIter(relation.clone(), iter.is_some());
    if let E::RELATION { .. } = &*strip_asub_if_no_iter {
        let res = dae_exp(&strip_asub_if_no_iter, ctx, &mut pre, d)?;
        wr!(w;
            "start_index = current_index;\n",
            &for_head, SNL,
            &pre, SNL,
            &for_body, SNL,
            "data->simulationInfo->relations[start_index", tmp, "] = ", &res, ";\n"
            "current_index++;\n",
            &for_tail
        );
    } else {
        wr!(w;
            &for_head, SNL,
            "/* UNKNOWN Relation for ", index1, " */\n"
            "current_index++;\n",
            &for_tail
        );
    }
    Ok(())
}
