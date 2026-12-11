//! Nonlinear systems: parts, jobs, nominal map, the residual/Jacobian
//! functions (`build_nls_fns`) and start-value emission.

use super::*;

thread_local! {
    static ARRAY_DIMS: std::cell::RefCell<HashMap<String, Vec<u32>>> = std::cell::RefCell::new(HashMap::default());
}

/// The shapes of the array variables [`scalarize_sim_vars`] expanded, for
/// [`nls_crefs`], while alive.
pub(super) struct ArrayDimsScope;

impl ArrayDimsScope {
    pub(super) fn new(runs: &ArrayRuns) -> ArrayDimsScope {
        ARRAY_DIMS.with(|d| *d.borrow_mut() = runs.values().map(|r| (r.base.clone(), r.dims.clone())).collect());
        ArrayDimsScope
    }
}

impl ArrayDimsScope {
    /// Also the arrays whose elements are scalar variables, from the
    /// `numArrayElement` that each element keeps.
    pub(super) fn add_elements(&self, vars: &SimCodeVar::SimVars) {
        ARRAY_DIMS.with(|d| {
            let mut d = d.borrow_mut();
            for list in super::resizable::all_var_lists(vars) {
                for sv in lst(list) {
                    // `numArrayElement` also has the dimensions of the arrays
                    // of the prefix: the last ones are the variable's.
                    let mut node = &sv.name;
                    while let DAE::ComponentRef::CREF_QUAL { componentRef, .. } = &**node {
                        node = componentRef;
                    }
                    let DAE::ComponentRef::CREF_IDENT { subscriptLst, .. } = &**node else {
                        continue;
                    };
                    let n = lst(subscriptLst).count();
                    let Some(all) = lst(&sv.numArrayElement)
                        .map(|s| s.trim().parse::<u32>().ok())
                        .collect::<Option<Vec<u32>>>()
                    else {
                        continue;
                    };
                    if n == 0 || all.len() < n {
                        continue;
                    }
                    let dims = all[all.len() - n..].to_vec();
                    let Ok(base) = openmodelica_frontend_dump::ComponentReferenceBasics::crefStripLastSubs(&sv.name)
                    else {
                        continue;
                    };
                    if let Ok(key) = sim_cref_key(&base) {
                        d.entry(key).or_insert(dims);
                    }
                }
            }
        });
    }
}

impl Drop for ArrayDimsScope {
    fn drop(&mut self) {
        ARRAY_DIMS.with(|d| d.borrow_mut().clear());
    }
}

/// The dimensions of the array variable `cr`, if [`ArrayDimsScope`] has them.
pub(crate) fn model_array_dims(cr: &DAE::ComponentRef) -> Option<Vec<u32>> {
    let key = sim_cref_key(cr).ok()?;
    ARRAY_DIMS.with(|d| d.borrow().get(&key).cloned())
}

/// The scalar unknowns of a nonlinear system: a whole array of constant size
/// stands for its elements, as C's `getNumElems` counts them.
pub(crate) fn nls_crefs(nls: &SimCode::NonlinearSystem) -> Vec<metamodelica::Ref<DAE::ComponentRef>> {
    let mut out = Vec::new();
    for cr in lst(&nls.crefs) {
        let dims = sim_cref_key(cr)
            .ok()
            .and_then(|k| ARRAY_DIMS.with(|d| d.borrow().get(&k).cloned()));
        match dims {
            Some(dims) => out.extend(row_major_indices(&dims).iter().map(|idx| cref_with_indices(cr, idx))),
            None => out.push(cr.clone()),
        }
    }
    out
}

/// Partition a nonlinear system's equations into the inner (torn) constraint
/// equations and the `SES_RESIDUAL` residual expressions, and its iteration
/// unknowns. Shared by [`collect_nls_jobs`] (which counts unknowns) and
/// [`build_nls_fns`] (which emits the callbacks).
pub(super) fn nls_parts(
    nlsystem: &SimCode::NonlinearSystem,
) -> Result<(
    Vec<metamodelica::Ref<SimCode::SimEqSystem>>,
    NlsResiduals,
    Vec<metamodelica::Ref<DAE::ComponentRef>>,
)> {
    use SimCode::SimEqSystem as E;
    let mut inner: Vec<metamodelica::Ref<SimCode::SimEqSystem>> = Vec::new();
    let mut residuals: Vec<NlsResidual> = Vec::new();
    for e in lst(&nlsystem.eqs) {
        match &**e {
            E::SES_RESIDUAL { exp, res_index, .. } => {
                residuals.push(match exp_array_rows(exp) {
                    Some(rows) => NlsResidual::Array {
                        exp: exp.clone(),
                        res_index: *res_index,
                        rows,
                    },
                    None => NlsResidual::Scalar {
                        exp: exp.clone(),
                        res_index: *res_index,
                    },
                });
            }
            E::SES_FOR_RESIDUAL {
                iterators,
                exp,
                res_index,
                ..
            } => {
                residuals.push(NlsResidual::For {
                    iterators: lst(iterators).cloned().collect(),
                    exp: exp.clone(),
                    res_index: *res_index,
                });
            }
            E::SES_GENERIC_RESIDUAL {
                iterators,
                scal_indices,
                exp,
                res_index,
                ..
            } => {
                residuals.push(NlsResidual::Generic {
                    iterators: lst(iterators).cloned().collect(),
                    scal_indices: lst(scal_indices).copied().collect(),
                    exp: exp.clone(),
                    res_index: *res_index,
                });
            }
            _ => inner.push(e.clone()),
        }
    }
    let iter_vars = nls_crefs(nlsystem);
    if residuals.is_empty() {
        // An inverse algorithm is the system's lone equation and its own residual.
        if let [e] = inner.as_slice() {
            if let E::SES_INVERSE_ALGORITHM { knownOutputCrefs, .. } = &**e {
                let known = lst(knownOutputCrefs).cloned().collect();
                return Ok((inner, NlsResiduals::InverseAlgorithm(known), iter_vars));
            }
        }
        // No unknowns either: the system is its inner equations, evaluated once.
        if iter_vars.is_empty() {
            return Ok((inner, NlsResiduals::Explicit(residuals), iter_vars));
        }
        return Err("CodegenWasmJit: SES_NONLINEAR has no residual equations");
    }
    // Only checkable when every residual's row count is static. An adaptive
    // approach appends `__HOM_LAMBDA` without a residual: the arc-length
    // condition closes it.
    let extra = usize::from(is_homotopy_lambda(iter_vars.last()));
    let rows = residuals.iter().try_fold(0usize, |acc, r| r.rows().map(|n| acc + n));
    if rows.is_some_and(|rows| iter_vars.len() != rows + extra) {
        return Err("CodegenWasmJit: SES_NONLINEAR unknown/residual count mismatch");
    }
    Ok((inner, NlsResiduals::Explicit(residuals), iter_vars))
}

/// The element count of an array-typed expression; `None` for a scalar.
pub(super) fn exp_array_rows(exp: &metamodelica::Ref<DAE::Exp>) -> Option<usize> {
    let ty = openmodelica_frontend_base::Expression::r#typeof(exp.clone()).ok()?;
    let dims = type_dims(&ty)?;
    (!dims.is_empty()).then(|| dims.iter().product())
}

/// Dynamic tearing: each casual tearing set's equation index -> its strict set's.
pub(super) fn nls_strict_map(eq_lists: &[&[metamodelica::Ref<SimCode::SimEqSystem>]]) -> HashMap<i32, i32> {
    use SimCode::SimEqSystem as E;
    let mut out = HashMap::default();
    for list in eq_lists {
        for e in *list {
            if let E::SES_NONLINEAR {
                nlSystem,
                alternativeTearing: Some(at),
                ..
            } = &**e
            {
                out.insert(at.index, nlSystem.index);
            }
        }
    }
    out
}

/// The `__HOM_LAMBDA` unknown `generateHomotopyComponents` appends under an
/// adaptive approach. C maps the cref to `simulationInfo->lambda`.
pub(super) fn is_homotopy_lambda(cr: Option<&metamodelica::Ref<DAE::ComponentRef>>) -> bool {
    matches!(cr.map(|c| &**c),
        Some(DAE::ComponentRef::CREF_IDENT { ident, subscriptLst, .. })
            if subscriptLst.is_empty()
                && ident.as_str() == openmodelica_backend_types::BackendDAE::homotopyLambda)
}

/// Scan the compiled equation lists for `SES_NONLINEAR` systems (deduplicated by
/// index, in first-seen order) and assign each an `rt_solve_nls` job. Returns the
/// ordered systems (for [`build_nls_fns`]) and the index -> job map, which is
/// threaded to the equation lowering via `SimVarMap`/`SimCtx`.
pub(super) fn collect_nls_jobs(
    eq_lists: &[&[metamodelica::Ref<SimCode::SimEqSystem>]],
    nominal_of: &HashMap<String, (f64, f64, f64, f64)>,
    attr_targets: &mut AttrTargetMap,
    dyn_scratch: &mut DynScratch,
    mut sizes: Option<&mut SizeParams>,
) -> (
    Vec<metamodelica::Ref<SimCode::NonlinearSystem>>,
    HashMap<i32, NlsJob>,
    u32,
    Vec<f64>,
    Vec<f64>,
    Vec<i32>,
    Vec<String>,
) {
    use SimCode::SimEqSystem as E;
    let mut systems: Vec<metamodelica::Ref<SimCode::NonlinearSystem>> = Vec::new();
    // Numbered and ordered by `indexNonLinearSystem`, as C's `sysNum` loop is.
    let mut warnings: Vec<(i32, String)> = Vec::new();
    let mut jobs: HashMap<i32, NlsJob> = HashMap::default();
    let mut hist_off = 0u32;
    let mut nominal_off = 0u32;
    let mut pat_off = 0u32;
    // Concatenated `colptr[n+1] | rowidx[nnz]` of every sparsely-solved system, in
    // system order; the module `start` writes them into the pattern block.
    let mut patterns: Vec<i32> = Vec::new();
    // Per system its nominal magnitudes, then their signs, in system order; the
    // module `start` writes them into the nominal block, and each job's
    // `nominal_off` indexes into it.
    let mut nominals: Vec<f64> = Vec::new();
    // `min`/`max` pairs alongside them, in the same order.
    let mut bounds: Vec<f64> = Vec::new();
    for list in eq_lists {
        for e in *list {
            // A dynamically torn component registers both sets: the strict one (whose
            // function the casual set falls back to) and the casual one.
            let both: Vec<(&metamodelica::Ref<SimCode::NonlinearSystem>, bool)> = match &**e {
                E::SES_NONLINEAR {
                    nlSystem,
                    alternativeTearing: Some(at),
                    ..
                } => {
                    vec![(nlSystem, false), (at, true)]
                }
                E::SES_NONLINEAR { nlSystem, .. } => vec![(nlSystem, false)],
                _ => Vec::new(),
            };
            for (nlSystem, casual) in both {
                if jobs.contains_key(&nlSystem.index) {
                    continue;
                }
                if let Some(job) = dyn_scratch.nls_job(
                    nlSystem,
                    systems.len() as u32,
                    casual,
                    sizes.as_deref_mut(),
                    &mut patterns,
                    &mut pat_off,
                ) {
                    jobs.insert(nlSystem.index, job);
                    systems.push(nlSystem.clone());
                    continue;
                }
                let n = nls_crefs(nlSystem).len() as u32;
                let mut has_jac = nls_jac_usable(nlSystem);
                // C's `initializeNonlinearSystemData` shape check.
                if let Some((rows, cols)) = nls_jac_dims(nlSystem) {
                    let size = n as usize;
                    if rows != size - nls_lambda_extra(nlSystem) as usize || cols != size {
                        warnings.push((
                            nlSystem.indexNonLinearSystem,
                            format!(
                                "Analytic Jacobian of non-linear system {} is {rows}x{cols}, but the system \
                             has {size} iteration variables. This indicates that something went wrong \
                             during Jacobian generation. Using a numeric Jacobian instead.",
                                nlSystem.indexNonLinearSystem
                            ),
                        ));
                        has_jac = false;
                    }
                }
                let mixed = nlSystem.mixedSystem;
                // The pattern goes in whenever it exists: C's density/size rule only
                // picks the *default* solver (kinsol+KLU vs the dense ladder), while
                // `-nls=kinsol` hands every patterned system to KINSOL.
                // C builds the pattern from the `JAC_MATRIX` alone — an empty column
                // list still carries one — then checks it.
                let raw_pat = nlSystem
                    .jacobianMatrix
                    .as_ref()
                    .and_then(|jm| nls_jac_pattern_raw(jm, n as usize));
                let pat = raw_pat.filter(|p| {
                    p.passes_sanity_check(n as usize) || {
                        warnings.push((
                            nlSystem.indexNonLinearSystem,
                            format!(
                                "Sparsity pattern for non-linear system {} is not regular. This indicates \
                             that something went wrong during sparsity pattern generation. Removing \
                             sparsity pattern and disabling NLS scaling.",
                                nlSystem.indexNonLinearSystem
                            ),
                        ));
                        false
                    }
                });
                let pat = pat.filter(|p| p.is_square(n as usize));
                let nnz = pat.as_ref().map_or(0, |p| p.rowidx.len() as u32);
                let sparse_default = nnz != 0 && nls_use_sparse(n as usize, nnz as usize);
                if std::env::var("OMC_WASM_SIM_BENCH").is_ok() {
                    eprintln!(
                        "wasm-jit nls {}: n={n} nnz={} jac={has_jac} mixed={mixed} sparse={} colors={}",
                        nlSystem.index,
                        nls_system_nnz(nlSystem),
                        sparse_default,
                        pat.as_ref().map_or(0, |p| p.colors.len()),
                    );
                }
                if let Some(p) = &pat {
                    patterns.extend_from_slice(&p.colptr);
                    patterns.extend_from_slice(&p.rowidx);
                    patterns.extend_from_slice(&p.color_of_column(n as usize));
                }
                jobs.insert(
                    nlSystem.index,
                    NlsJob {
                        k: systems.len() as u32,
                        n,
                        eq_index: nlSystem.index as u32,
                        hist_off: SimOff::from(hist_off),
                        nominal_off: SimOff::from(nominal_off),
                        has_jac,
                        mixed,
                        nnz,
                        pat_off,
                        sparse_default,
                        homotopy_support: nlSystem.homotopySupport,
                        casual,
                        dyn_n: None,
                        bounds_off: 0,
                        dyn_pat: None,
                    },
                );
                if nnz != 0 {
                    pat_off += 4 * (2 * n + 1 + nnz);
                }
                hist_off += crate::CodegenWasmJitFunctions::nls_hist_bytes(n);
                let mut signs: Vec<f64> = Vec::new();
                for (i, cr) in nls_crefs(nlSystem).iter().enumerate() {
                    let key = resolve_sim_key(cr, |k| nominal_of.contains_key(k)).ok();
                    let (nom, sign, lo, hi) = key.as_ref().and_then(|k| nominal_of.get(k).copied()).unwrap_or((
                        1.0,
                        1.0,
                        -f64::MAX,
                        f64::MAX,
                    ));
                    if let Some(t) = key.and_then(|k| attr_targets.of_key(&k)) {
                        let i = i as u32;
                        t.nls.push(NlsSlot {
                            bounds: 8 * bounds.len() as u32,
                            nominal: nominal_off + 8 * i,
                            sign: nominal_off + 8 * (n + i),
                        });
                    }
                    nominals.push(nom);
                    signs.push(sign);
                    bounds.push(lo);
                    bounds.push(hi);
                }
                nominals.extend(signs);
                nominal_off += 16 * n;
                systems.push(nlSystem.clone());
            }
        }
    }
    warnings.sort_by_key(|(k, _)| *k);
    (
        systems,
        jobs,
        hist_off,
        nominals,
        bounds,
        patterns,
        warnings.into_iter().map(|(_, w)| w).collect(),
    )
}

/// The optimizer's Jacobian entry points, in emission order: for B, C and D the
/// seed-independent equations and then one column. Matched by
/// `OptJac::{const_fn, column_fn}`.
pub(crate) const OPT_JAC_FNS: [&str; 6] = [
    "optJacB_const",
    "optJacB",
    "optJacC_const",
    "optJacC",
    "optJacD_const",
    "optJacD",
];

/// The real variables after the states and their derivatives, in C's
/// `realVars` order: the algebraics, then the discrete ones, then an
/// `optimization` model's path and final constraint variables (C's
/// `nVariablesReal` counts those last, which is what the optimizer's
/// `index_con = nReal - (nc + ncf)` relies on).
pub(super) fn real_alg_vars(vars: &SimCodeVar::SimVars) -> Vec<&SimCodeVar::SimVar> {
    svs(&vars.algVars)
        .chain(svs(&vars.discreteAlgVars))
        .chain(svs(&vars.realOptimizeConstraintsVars))
        .chain(svs(&vars.realOptimizeFinalConstraintsVars))
        .collect()
}

/// The keys the nonlinear systems' iteration variables may be spelled with.
pub(super) fn nls_iteration_keys(eq_lists: &[&[metamodelica::Ref<SimCode::SimEqSystem>]]) -> HashSet<String> {
    let mut keys = HashSet::default();
    for e in eq_lists.iter().flat_map(|l| l.iter()) {
        let SimCode::SimEqSystem::SES_NONLINEAR {
            nlSystem,
            alternativeTearing,
            ..
        } = &**e
        else {
            continue;
        };
        for sys in std::iter::once(nlSystem).chain(alternativeTearing.as_ref()) {
            for cr in &nls_crefs(sys) {
                keys.extend(sim_cref_key(cr).ok());
                keys.extend(flat_sim_key(cr));
            }
        }
    }
    keys
}

/// Map each scalar Real (and Integer) variable's cref key to its `(positive nominal,
/// nominal sign, min, max)` attributes, defaulting to `(1.0, 1.0, -inf, +inf)` where
/// unset or non-constant.
pub(super) fn build_nls_nominal_map(
    vars: &SimCodeVar::SimVars,
    wanted: &HashSet<String>,
) -> HashMap<String, (f64, f64, f64, f64)> {
    let mut map = HashMap::default();
    if wanted.is_empty() {
        return map;
    }
    // `derivativeVars`: a `$DER.x` iteration variable otherwise scales at nominal 1.
    let all = lst(&vars.stateVars)
        .chain(lst(&vars.derivativeVars))
        .chain(lst(&vars.algVars))
        .chain(lst(&vars.discreteAlgVars))
        .chain(lst(&vars.intAlgVars))
        .chain(lst(&vars.paramVars))
        .chain(lst(&vars.aliasVars));
    for sv in all {
        if let Some(key) = sim_cref_key(&sv.name).ok().filter(|k| wanted.contains(k)) {
            let nom = const_value(&sv.nominalValue).unwrap_or(1.0);
            let lo = const_value(&sv.minValue).unwrap_or(-f64::MAX);
            let hi = const_value(&sv.maxValue).unwrap_or(f64::MAX);
            map.entry(key)
                .or_insert((positive_nominal(nom), nominal_sign(nom), lo, hi));
        }
    }
    map
}

/// `global = rt_alloc(len)`, filled from the constant pool.
fn emit_const_block(f: &mut we::Function, literals: &mut Literals, bytes: &[u8], global: u32) {
    use we::Instruction as I;
    if bytes.is_empty() {
        return;
    }
    let off = literals.intern(bytes);
    f.instruction(&I::I32Const(bytes.len() as i32));
    f.instruction(&I::Call(rt_index("rt_alloc").expect("rt_alloc is a runtime builtin")));
    f.instruction(&I::GlobalSet(global));
    f.instruction(&I::GlobalGet(global));
    f.instruction(&I::I32Const(off as i32));
    f.instruction(&I::I32Const(bytes.len() as i32));
    f.instruction(&I::MemoryInit { mem: 0, data_index: 0 });
}

/// Per-system scratch offsets for the analytic-Jacobian `nls_jac` callback: the
/// seed slots (one per differentiation column) and the column-result slots (one
/// per residual row). Both live in the `nls_jac_off` region, registered as var
/// slots so the Jacobian `columnEqns` resolve their `$SEED.*`/`$pDER.*` crefs.
pub(super) struct NlsJacInfo {
    pub(super) seed_offs: Vec<u32>,
    pub(super) result_offs: Vec<u32>,
    /// This system's own seed/column slots. The new backend names every system's
    /// Jacobian variables after the *same* matrix (`$SEED_ALG_LS_JAC_1.u`,
    /// `$pDER_ALG_LS_JAC_1.$RES_SIM_0`, ...), so the shared cref map only keeps the
    /// last system that registered them; lowering a Jacobian body binds these back.
    pub(super) slots: Arc<HashMap<String, SimSlot>>,
}

/// The nonlinear-solver part of the module `start`: grow the shared
/// `rt.__indirect_function_table` by `4 * n` slots, record the base (the old
/// size) in the `nls_base` global, then write each system's `residual`/`load`
/// function references into `base + 4k` / `base + 4k + 1`
/// (`fn_indices[k] = (residual, load, jac, strict)`). `rt_solve_nls` reads these
/// indices back via the global (see `emit_solve_nls_call`). Also `rt_alloc`s the
/// extrapolation-history block (`hist_bytes`) into `NLS_HIST_GLOBAL`.
pub(super) fn emit_nls_start(
    f: &mut we::Function,
    fn_indices: &[(u32, u32, Option<u32>, Option<u32>)],
    hist_bytes: u32,
    sizes: &[u32],
    nominals: &[f64],
    bounds: &[f64],
    patterns: &[i32],
    literals: &mut Literals,
) {
    use crate::CodegenWasmJitFunctions::{NLS_BOUNDS_GLOBAL, NLS_NOMINAL_GLOBAL, NLS_PAT_GLOBAL};
    use we::Instruction as I;
    // history block (zeroed by rt_alloc, so every system's count starts 0).
    if hist_bytes > 0 {
        f.instruction(&I::I32Const(hist_bytes as i32));
        f.instruction(&I::Call(rt_index("rt_alloc").expect("rt_alloc is a runtime builtin")));
        f.instruction(&I::GlobalSet(NLS_HIST_GLOBAL));
    }
    // Hand each system's slice of it to the runtime's roster.
    let mut hist_off = 0u32;
    for (k, n) in sizes.iter().enumerate() {
        f.instruction(&I::I32Const(k as i32));
        f.instruction(&I::GlobalGet(NLS_HIST_GLOBAL));
        f.instruction(&I::I32Const(hist_off as i32));
        f.instruction(&I::I32Add);
        f.instruction(&I::I32Const(*n as i32));
        f.instruction(&I::Call(
            rt_index("rt_nls_register").expect("rt_nls_register is a runtime builtin"),
        ));
        hist_off += crate::CodegenWasmJitFunctions::nls_hist_bytes(*n);
    }
    // Per iteration variable its nominal and `min`/`max`; the patterns are indexed
    // by `pat_off`.
    let nominal_bytes: Vec<u8> = nominals.iter().flat_map(|v| v.to_le_bytes()).collect();
    emit_const_block(f, literals, &nominal_bytes, NLS_NOMINAL_GLOBAL);
    let bound_bytes: Vec<u8> = bounds.iter().flat_map(|v| v.to_le_bytes()).collect();
    emit_const_block(f, literals, &bound_bytes, NLS_BOUNDS_GLOBAL);
    let pattern_bytes: Vec<u8> = patterns.iter().flat_map(|v| v.to_le_bytes()).collect();
    emit_const_block(f, literals, &pattern_bytes, NLS_PAT_GLOBAL);
    // base = table.grow(null, 4n) — returns the old size (the growable table's max
    // is unbounded, so this cannot fail here). Four slots per system:
    // `4k`=residual, `4k+1`=load, `4k+2`=jac, `4k+3`=the strict tearing set's solve
    // (the last two left null where the system has neither).
    f.instruction(&I::RefNull(we::HeapType::FUNC));
    f.instruction(&I::I32Const((4 * fn_indices.len()) as i32));
    f.instruction(&I::TableGrow(0));
    f.instruction(&I::GlobalSet(NLS_BASE_GLOBAL));
    fn set_slot(f: &mut we::Function, off: i32, idx: u32) {
        use we::Instruction as I;
        f.instruction(&I::GlobalGet(NLS_BASE_GLOBAL));
        f.instruction(&I::I32Const(off));
        f.instruction(&I::I32Add);
        f.instruction(&I::RefFunc(idx));
        f.instruction(&I::TableSet(0));
    }
    for (k, (res_idx, load_idx, jac_idx, strict_idx)) in fn_indices.iter().enumerate() {
        let base_off = (4 * k) as i32;
        set_slot(f, base_off, *res_idx);
        set_slot(f, base_off + 1, *load_idx);
        if let Some(jac_idx) = jac_idx {
            set_slot(f, base_off + 2, *jac_idx);
        }
        if let Some(strict_idx) = strict_idx {
            set_slot(f, base_off + 3, *strict_idx);
        }
    }
}

/// The runtime-sized nonlinear systems' history, nominal and bounds blocks: a
/// region after the layout's end (`base`), sized `size`, whose defaults `fills`
/// writes.
pub(crate) struct DynScratch {
    /// Each runtime-sized real array by key, with its dimensions.
    pub(crate) dims: HashMap<String, Vec<Sz>>,
    pub(crate) base: Sz,
    pub(crate) size: Sz,
    pub(crate) fills: Vec<(SimOff, Sz, ConstSlot, u32)>,
    /// The analytic Jacobians of the runtime-sized systems, by system index.
    pub(crate) jacs: HashMap<i32, DynJac>,
}

/// The workspace of a runtime-sized system's analytic Jacobian.
pub(crate) struct DynJac {
    pub(crate) seeds: SimOff,
    pub(crate) results: SimOff,
    /// Each variable of the Jacobian's equations by key, where it starts and its
    /// dimensions.
    pub(crate) vars: Vec<(String, SimOff, Vec<Sz>)>,
}

impl DynScratch {
    pub(crate) fn new(dynv: &DynVars, base: Sz) -> Result<DynScratch> {
        let mut dims = HashMap::default();
        for dv in dynv.states.iter().chain(&dynv.ders).chain(&dynv.real_algs()) {
            dims.insert(sim_cref_key(&dv.sv.name)?, dv.dims.clone());
        }
        Ok(DynScratch {
            dims,
            base,
            size: Sz::lit(0),
            fills: Vec::new(),
            jacs: HashMap::default(),
        })
    }

    fn take(&mut self, bytes: Sz) -> Option<SimOff> {
        crate::CodegenWasmJitFunctions::sizes::sim_offset(&self.take_sz(bytes)).ok()
    }

    fn take_sz(&mut self, bytes: Sz) -> Sz {
        let at = self.base.clone() + self.size.clone();
        self.size = self.size.clone() + bytes;
        at
    }

    /// The job of a system whose unknowns include a runtime-sized array. Where
    /// the runtime can expand its sparsity, it is solved over it, with the
    /// analytic Jacobian where that lowers.
    #[allow(clippy::too_many_arguments)]
    fn nls_job(
        &mut self,
        nls: &SimCode::NonlinearSystem,
        k: u32,
        casual: bool,
        sizes: Option<&mut SizeParams>,
        patterns: &mut Vec<i32>,
        pat_off: &mut u32,
    ) -> Option<NlsJob> {
        let mut unknowns: Vec<(Option<String>, Vec<Sz>)> = nls_crefs(nls)
            .iter()
            .map(|cr| {
                let key = sim_cref_key(cr).ok();
                let dims = key.as_ref().and_then(|k| self.dims.get(k).cloned()).unwrap_or_default();
                (key, dims)
            })
            .collect();
        // The solver's `x`: the scalars, then the arrays (`build_nls_fns`).
        unknowns.sort_by_key(|(_, dims)| !dims.is_empty());
        let n = unknowns.iter().fold(Sz::lit(0), |n, (_, dims)| {
            n + dims.iter().fold(Sz::lit(1), |a, d| a * d.clone())
        });
        if n.is_const() {
            return None;
        }
        // `nls_hist_bytes`.
        let hist_off = self.take(Sz::lit(24) + n.clone() * 24)?;
        let nominal_off = self.take(n.clone() * 16)?;
        let bounds_off = self.take(n.clone() * 16)?;
        // The magnitudes and then the signs, all 1.
        self.fills.push((nominal_off, n.clone() * 2, ConstSlot::f64(1.0), 8));
        self.fills.push((bounds_off, n.clone(), ConstSlot::f64(-f64::MAX), 16));
        self.fills
            .push((bounds_off + 8, n.clone(), ConstSlot::f64(f64::MAX), 16));
        let sym = sizes.zip(nls.jacobianMatrix.as_ref()).and_then(|(sizes, jm)| {
            let unknowns = unknowns
                .into_iter()
                .map(|(k, d)| Some((k?, d)))
                .collect::<Option<Vec<_>>>()?;
            let jac = sym_nls_jac(jm, unknowns, sizes)?;
            let vars = sym_nls_jac_vars(jm, &jac, sizes);
            Some((jac.pattern, vars, sizes.params.len() as u32))
        });
        let (dyn_pat, jac) = match sym {
            Some((pat, vars, n_params)) => {
                let mut bytes = Vec::new();
                openmodelica_sim_meta::sym_sparsity::put(&mut bytes, &Some(pat));
                let sym_len = bytes.len() as u32;
                bytes.resize(bytes.len().next_multiple_of(4), 0);
                patterns.extend(
                    bytes
                        .chunks_exact(4)
                        .map(|w| i32::from_le_bytes([w[0], w[1], w[2], w[3]])),
                );
                let sym_off = *pat_off;
                *pat_off += bytes.len() as u32;
                let slot = self.take(Sz::lit(16 + 8 * n_params as i64))?;
                let jac = vars.and_then(|vars| self.jac_workspace(&n, vars));
                (
                    Some(DynPattern {
                        slot,
                        sym_off,
                        sym_len,
                        n_params,
                    }),
                    jac,
                )
            }
            None => (None, None),
        };
        let has_jac = jac.is_some();
        if let Some(jac) = jac {
            self.jacs.insert(nls.index, jac);
        }
        Some(NlsJob {
            k,
            n: 0,
            eq_index: nls.index as u32,
            hist_off,
            nominal_off,
            has_jac,
            mixed: nls.mixedSystem,
            nnz: 0,
            pat_off: 0,
            sparse_default: has_jac,
            homotopy_support: nls.homotopySupport,
            casual,
            dyn_n: Some(crate::CodegenWasmJitFunctions::sizes::size_entry(&n).ok()?),
            bounds_off,
            dyn_pat,
        })
    }

    /// The seed and result vectors of `n` elements, and a region for each other
    /// variable.
    fn jac_workspace(&mut self, n: &Sz, vars: Vec<(String, JacPlace, Vec<Sz>)>) -> Option<DynJac> {
        use crate::CodegenWasmJitFunctions::sizes::sim_offset;
        let seeds = self.take_sz(n.clone() * 8);
        let results = self.take_sz(n.clone() * 8);
        let mut out = Vec::with_capacity(vars.len());
        for (key, place, dims) in vars {
            let at = match place {
                JacPlace::Seed(base) => seeds.clone() + base * 8,
                JacPlace::Result(base) => results.clone() + base * 8,
                JacPlace::Tmp => self.take_sz(dims.iter().fold(Sz::lit(8), |a, d| a * d.clone())),
            };
            out.push((key, sim_offset(&at).ok()?, dims));
        }
        Some(DynJac {
            seeds: sim_offset(&seeds).ok()?,
            results: sim_offset(&results).ok()?,
            vars: out,
        })
    }
}
