//! delay() and spatialDistribution().

use super::prelude::*;

pub(crate) fn function_store_delayed(w: &mut W, delayed: &SimCode::DelayedExpression, prefix: &str) -> Result<()> {
    let mut l = Locals::default();
    let store_part = text(|w| {
        for (id, (e, d_, delay_max)) in delayed.delayedExps.iter() {
            let mut pre = W::buffer();
            let e_res = dae_exp(
                e,
                &SimCodeFunction::contextSimulationNonDiscrete(),
                &mut pre,
                &mut l.d(),
            )?;
            let delay_exp = dae_exp(
                d_,
                &SimCodeFunction::contextSimulationNonDiscrete(),
                &mut pre,
                &mut l.d(),
            )?;
            let delay_exp_max = dae_exp(
                delay_max,
                &SimCodeFunction::contextSimulationNonDiscrete(),
                &mut pre,
                &mut l.d(),
            )?;
            wr!(w;
                "equationIndexes[1] = ", *id, ";\n",
                &pre, SNL,
                "storeDelayedExpression(data, threadData, ", *id, ", ", &e_res, ", ", &delay_exp, ", ",
                &delay_exp_max, ");\n"
            );
        }
        Ok(())
    })?;
    let store_loops = text(|w| {
        for (idx, (e, d_, delay_max), iters) in delayed.delayedLoops.iter() {
            let mut pre = W::buffer();
            let mut iter_exp = W::buffer();
            let for_head = text(|w| {
                w.try_lines(iters.iter(), |w, it| {
                    for_iterator(
                        w,
                        it,
                        &SimCodeFunction::contextSimulationNonDiscrete(),
                        &mut iter_exp,
                        &mut l.d(),
                        "",
                    )
                })
            })?;
            let id = dae_exp(
                idx,
                &SimCodeFunction::contextSimulationNonDiscrete(),
                &mut pre,
                &mut l.d(),
            )?;
            let e_res = dae_exp(
                e,
                &SimCodeFunction::contextSimulationNonDiscrete(),
                &mut pre,
                &mut l.d(),
            )?;
            let delay_exp = dae_exp(
                d_,
                &SimCodeFunction::contextSimulationNonDiscrete(),
                &mut pre,
                &mut l.d(),
            )?;
            let delay_exp_max = dae_exp(
                delay_max,
                &SimCodeFunction::contextSimulationNonDiscrete(),
                &mut pre,
                &mut l.d(),
            )?;
            wr!(w;
                &iter_exp, SNL,
                &for_head, SNL,
                &pre, SNL,
                "storeDelayedExpression(data, threadData, ", &id, ", ", &e_res, ", ", &delay_exp, ", ",
                &delay_exp_max, ");\n"
            );
            w.try_lines(iters.iter(), |w, _| {
                w.lit("}");
                Ok(())
            })?;
        }
        Ok(())
    })?;
    wr!(w;
        &l.aux, SNL,
        "int ", symbol_name(prefix, "function_storeDelayed"), "(DATA *data, threadData_t *threadData)\n"
        "{\n"
        "  int equationIndexes[2] = {1,-1};\n",
        in 2 {
            &l.vars, SNL,
            &store_part, SNL,
            &store_loops, SNL,
            "\n"
            "_return: OMC_LABEL_UNUSED ;\n",
            &l.frees, SNL,
            "return 0;\n"
        },
        "}"
    );
    Ok(())
}

pub(crate) fn function_store_spatial_distribution(
    w: &mut W,
    spatial_info: &SimCode::SpatialDistributionInfo,
    prefix: &str,
) -> Result<()> {
    let mut l = Locals::default();
    let store_part = text(|w| {
        for it in spatial_info.spatialDistributions.iter() {
            let mut pre = W::buffer();
            let in0_t = dae_exp(
                &it.in0,
                &SimCodeFunction::contextSimulationNonDiscrete(),
                &mut pre,
                &mut l.d(),
            )?;
            let in1_t = dae_exp(
                &it.in1,
                &SimCodeFunction::contextSimulationNonDiscrete(),
                &mut pre,
                &mut l.d(),
            )?;
            let pos_t = dae_exp(
                &it.pos,
                &SimCodeFunction::contextSimulationNonDiscrete(),
                &mut pre,
                &mut l.d(),
            )?;
            let dir_t = dae_exp(
                &it.dir,
                &SimCodeFunction::contextSimulationNonDiscrete(),
                &mut pre,
                &mut l.d(),
            )?;
            let store_stmts = txt!(
                "equationIndexes[1] = ", it.index, ";\n",
                &pre, SNL,
                "storeSpatialDistribution(data, threadData, ", it.index, ", ", &in0_t, ", ", &in1_t, ", ", &pos_t,
                ", ", &dir_t, ");\n",
                @error_check(&SimCodeFunction::contextSimulationNonDiscrete())
            );
            // In an if-branch the operator is guarded by an event. The store needs the same guard,
            // or the buffer changes while the operator is inactive (#16099).
            if let Some(cond) = &it.condition {
                let mut cond_pre_exp = W::buffer();
                let cond_t = dae_exp(
                    cond,
                    &SimCodeFunction::contextSimulationNonDiscrete(),
                    &mut cond_pre_exp,
                    &mut l.d(),
                )?;
                wr!(w;
                    &cond_pre_exp, SNL,
                    "if(", &cond_t, ")\n"
                    "{\n",
                    in 2 { &store_stmts, SNL },
                    "}\n"
                );
            } else {
                wr!(w; &store_stmts, NL);
            }
        }
        Ok(())
    })?;
    wr!(w;
        &l.aux, SNL,
        "int ", symbol_name(prefix, "function_storeSpatialDistribution"), "(DATA *data, threadData_t *threadData)\n"
        "{\n"
        "  int equationIndexes[2] = {1,-1};\n",
        in 2 {
            &l.vars, SNL,
            when (!store_part.is_empty()) { @error_check(&SimCodeFunction::contextSimulationNonDiscrete()) },
            SNL,
            &store_part, SNL,
            "\n"
            "_return: OMC_LABEL_UNUSED ;\n",
            &l.frees, SNL,
            "return ", if store_part.is_empty() { "0" } else { "OMC_ERROR_RAISED() ? -1 : 0" }, ";\n"
        },
        "}"
    );
    Ok(())
}

pub(crate) fn function_init_spatial_distribution(
    w: &mut W,
    spatial_info: &SimCode::SpatialDistributionInfo,
    prefix: &str,
) -> Result<()> {
    let mut l = Locals::default();
    let store_part = text(|w| {
        for it in spatial_info.spatialDistributions.iter() {
            let mut pre = W::buffer();
            let init_pnts_t = dae_exp(
                &it.initPnts,
                &SimCodeFunction::contextSimulationNonDiscrete(),
                &mut pre,
                &mut l.d(),
            )?;
            let init_vals_t = dae_exp(
                &it.initVals,
                &SimCodeFunction::contextSimulationNonDiscrete(),
                &mut pre,
                &mut l.d(),
            )?;
            wr!(w;
                &pre, SNL,
                "initSpatialDistribution(data, threadData, ", it.index, ", &", &init_pnts_t, ", &", &init_vals_t,
                ", ", it.initSize, ");\n"
            );
        }
        Ok(())
    })?;
    wr!(w;
        &l.aux, SNL,
        "int ", symbol_name(prefix, "function_initSpatialDistribution"), "(DATA *data, threadData_t *threadData)\n"
        "{\n",
        in 2 {
            &l.vars, SNL,
            &store_part, SNL,
            "\n"
            "_return: OMC_LABEL_UNUSED ;\n",
            &l.frees, SNL,
            "return 0;\n"
        },
        "}"
    );
    Ok(())
}
