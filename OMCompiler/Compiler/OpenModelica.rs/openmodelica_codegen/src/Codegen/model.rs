//! `build_sim_model`: assembling the model module from the SimCode, plus the
//! compiler-flag readers it needs.

use super::*;

/// The divisors the model checks once, so a division by one needs no guard.
pub(super) fn checked_divisors(sim_code: &SimCode::SimCode) -> Result<Arc<HashSet<String>>> {
    let Some(divisors) = &sim_code.checkedDivisors else {
        return Ok(Arc::default());
    };
    Ok(Arc::new(
        lst(&openmodelica_util::UnorderedSet::toList(divisors.clone()))
            .map(|e| crate::Codegen::lower::dumped_exp(e))
            .collect::<Result<_>>()?,
    ))
}

pub(crate) fn sim_ctx(var_map: &SimVarMap, c_data: Arc<crate::Codegen::lower::c_data::CData>) -> SimCtx {
    SimCtx {
        c_data,
        c_bases: Vec::new(),
        c_context: Default::default(),
        c_clock: None,
        data_local: 0,
        vars: SlotMap::new(var_map.vars.clone()),
        array_groups: crate::Codegen::lower::GroupMap::new(var_map.array_groups.clone()),
        scatter_groups: var_map.scatter_groups.clone(),
        consts: var_map.consts.clone(),
        const_groups: var_map.const_groups.clone(),
        extobj_dtors: var_map.extobj_dtors.clone(),
        terminal_off: var_map.terminal_off,
        initial_off: var_map.initial_off,
        generic_calls: var_map.generic_calls.clone(),
        checked_divisors: var_map.checked_divisors.clone(),
        n_samples: var_map.n_samples,
        sample_active_off: var_map.sample_active_off,
        n_relations: var_map.n_relations,
        lambda_off: var_map.lambda_off,
        dae_cj_off: var_map.dae_cj_off,
        skip_start_off: var_map.skip_start_off,
        when_body: false,
        jacobian: var_map.jacobian,
        sub_clock_off: None,
    }
}
