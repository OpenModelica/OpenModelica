//! The variable->slot map (`SimVarMap`), scalarization of array variables,
//! array/const groups.

use super::*;
use crate::Codegen::lower::sizes::sim_offset;
use openmodelica_sim_meta::Sz;

/// Byte offset of `time` within `SimData`.
pub(super) const TIME_OFF: u32 = 0;

/// The data the equation-function lowering needs to resolve component
/// references: the cref->slot map and the per-variable start expressions.
#[derive(Clone)]
pub(crate) struct SimVarMap {
    /// Shared with every [`SimCtx`] rather than copied per generated function, so
    /// filled through `Arc::make_mut` (single owner until emission starts).
    pub(crate) vars: Arc<VarTable>,
    pub(super) starts: Arc<KeyTable<StartExps>>,
    /// State cref key -> its start-value slot; when present, `$START.<key>` reads the
    /// slot instead of the inline expression.
    pub(super) start_slots: Arc<KeyTable<StartSlot>>,
    /// Alias cref key -> (target cref key, negation); `$START.<alias>` reads the
    /// target's start, as C does.
    pub(super) start_aliases: Arc<KeyTable<AliasTarget>>,
    /// Finalized array-variable groups (base cref key -> contiguous slot range).
    pub(super) array_groups: Arc<HashMap<String, ArrayGroup>>,
    /// The arrays that are not one contiguous range (see `ScatterGroup`).
    pub(super) scatter_groups: Arc<HashMap<String, ScatterGroup>>,
    /// `varKind = CONST` variables own no `SimData` slot: a reference is the
    /// binding literal, as in C's `varArrayNameValues`. `const_groups` are the
    /// whole constant arrays, `const_acc` their transient accumulator.
    pub(super) consts: Arc<HashMap<String, metamodelica::Ref<DAE::Exp>>>,
    pub(super) const_groups: Arc<HashSet<String>>,
    const_acc: HashMap<String, Vec<(Vec<i32>, metamodelica::Ref<DAE::Exp>, WTy)>>,
    /// External object cref key -> the mangled name of its class's destructor.
    pub(super) extobj_dtors: Arc<HashMap<String, String>>,
    /// Transient accumulator: base cref key -> the scalarized elements seen.
    /// Finalized into `array_groups` / `scatter_groups` at the end of
    /// [`build_var_map`].
    pub(super) array_acc: HashMap<String, Vec<AccElem>>,
    pub(super) terminal_off: SimOff,
    pub(super) initial_off: SimOff,
    /// `SimGenericCall` index -> the shared for-loop body (`generic_loop_calls`).
    pub(super) generic_calls: Arc<HashMap<i32, SimCode::SimGenericCall>>,
    /// `SimCode.checkedDivisors`, as `dumped_exp` keys.
    pub(super) checked_divisors: Arc<HashSet<String>>,
    /// Number of `sample(...)` time events.
    pub(super) n_samples: u32,
    /// `SimData` byte offset of the per-sample `active` flags (`SimLayout`).
    pub(super) sample_active_off: SimOff,
    /// Number of indexed relations (bounds the `relations[]` region).
    pub(super) n_relations: u32,
    /// `SimData` byte offset of the homotopy parameter lambda (`SimLayout`).
    pub(super) lambda_off: SimOff,
    /// `SimData` byte offset of IDA's `cj` (`SimLayout`).
    pub(super) dae_cj_off: SimOff,
    /// `SimData` byte offset of C's `skipStartEquations` flag (`SimLayout`).
    pub(super) skip_start_off: SimOff,
    /// `SimCtx::jacobian`.
    pub(super) jacobian: bool,
}

/// C's `crefStrXml`: the display name `_init.bin` carries into `modelData`'s
/// `info.name`, and with it the result file. `$DER` / `$PRE` qualifiers print as
/// `der(...)` / `pre(...)`, nesting included (`$DER.$DER.x` -> `der(der(x))`).
pub(crate) fn cref_display(cr: &metamodelica::Ref<DAE::ComponentRef>) -> Result<String> {
    let mut s = String::with_capacity(64);
    push_cref_display(cr, !openmodelica_util::Config::modelicaOutput()?, &mut s)?;
    Ok(s)
}

fn push_cref_display(cr: &metamodelica::Ref<DAE::ComponentRef>, brackets: bool, s: &mut String) -> Result<()> {
    use DAE::ComponentRef as C;
    match &**cr {
        C::CREF_QUAL {
            ident, componentRef, ..
        } if &**ident == "$DER" || &**ident == "$PRE" => {
            s.push_str(if &**ident == "$DER" { "der(" } else { "pre(" });
            push_cref_display(componentRef, brackets, s)?;
            s.push(')');
        }
        C::CREF_QUAL {
            ident,
            subscriptLst,
            componentRef,
            ..
        } => {
            push_ident_subs(ident, subscriptLst, brackets, s)?;
            s.push('.');
            push_cref_display(componentRef, brackets, s)?;
        }
        C::CREF_IDENT {
            ident, subscriptLst, ..
        } => push_ident_subs(ident, subscriptLst, brackets, s)?,
        _ => s.push_str(&ComponentReferenceBasics::printComponentRefStr(&cr)?),
    }
    Ok(())
}

/// `printComponentRef2Str`, with constant indices printed without the expression dumper.
fn push_ident_subs(
    ident: &str,
    subs: &metamodelica::List<metamodelica::Ref<DAE::Subscript>>,
    brackets: bool,
    s: &mut String,
) -> Result<()> {
    use std::fmt::Write;
    s.push_str(ident);
    if subs.is_empty() {
        return Ok(());
    }
    s.push_str(if brackets { "[" } else { "_L" });
    for (i, sub) in subs.iter().enumerate() {
        if i > 0 {
            s.push(',');
        }
        let index = match &**sub {
            DAE::Subscript::INDEX { exp } => match &**exp {
                DAE::Exp::ICONST { integer } => Some(*integer),
                _ => None,
            },
            _ => None,
        };
        match index {
            Some(i) => {
                let _ = write!(s, "{i}");
            }
            None => s.push_str(&openmodelica_frontend_dump::ExpressionBasics::printSubscriptStr(&sub)?),
        }
    }
    s.push_str(if brackets { "]" } else { "_R" });
    Ok(())
}

/// An array variable scalarized into `len` consecutive elements spelled
/// `base[i]…`, keyed by its first element's address ([`run_key`]).
pub(super) struct ArrayRun {
    pub(super) base: String,
    pub(super) dims: Vec<u32>,
    pub(super) len: usize,
}

pub(super) type ArrayRuns = HashMap<usize, ArrayRun>;

pub(super) fn run_key(sv: &SimCodeVar::SimVar) -> usize {
    sv as *const SimCodeVar::SimVar as usize
}

/// Expand every whole-array `SimVar` (`--simCodeScalarize=false`) into its
/// row-major scalar element `SimVar`s; already-scalar vars pass through. With
/// `sizes`, an array sized at runtime moves to the [`DynVars`] instead.
pub(super) fn scalarize_sim_vars(
    vars: &SimCodeVar::SimVars,
    mut sizes: Option<&mut SizeParams>,
) -> Result<(SimCodeVar::SimVars, ArrayRuns, DynVars)> {
    let mut runs = ArrayRuns::default();
    let mut dynv = DynVars::default();
    // Already scalarized by NBackend; the element vars still carry the parent's
    // numArrayElement, so re-expanding would duplicate them.
    if openmodelica_util::Flags::getConfigBool(openmodelica_util::Flags::SIM_CODE_SCALARIZE.clone())? {
        return Ok((vars.clone(), runs, dynv));
    }
    let mut out = vars.clone();
    macro_rules! s {
        ($l:ident) => {
            scalarize_var_list(&vars.$l, &mut runs, sizes.as_deref_mut(), None)?
        };
        ($l:ident, $d:ident) => {
            scalarize_var_list(&vars.$l, &mut runs, sizes.as_deref_mut(), Some(&mut dynv.$d))?
        };
    }
    out.stateVars = s!(stateVars, states);
    out.derivativeVars = s!(derivativeVars, ders);
    out.algVars = s!(algVars, algs);
    out.discreteAlgVars = s!(discreteAlgVars, discrete_algs);
    out.realOptimizeConstraintsVars = s!(realOptimizeConstraintsVars);
    out.realOptimizeFinalConstraintsVars = s!(realOptimizeFinalConstraintsVars);
    out.intAlgVars = s!(intAlgVars, int_algs);
    out.boolAlgVars = s!(boolAlgVars, bool_algs);
    out.inputVars = s!(inputVars, inputs);
    out.outputVars = s!(outputVars);
    out.aliasVars = s!(aliasVars, aliases);
    out.intAliasVars = s!(intAliasVars, int_aliases);
    out.boolAliasVars = s!(boolAliasVars, bool_aliases);
    out.paramVars = s!(paramVars, params);
    out.intParamVars = s!(intParamVars, int_params);
    out.boolParamVars = s!(boolParamVars, bool_params);
    out.stringAlgVars = s!(stringAlgVars);
    out.stringParamVars = s!(stringParamVars);
    out.stringAliasVars = s!(stringAliasVars);
    out.extObjVars = s!(extObjVars);
    out.constVars = s!(constVars);
    out.intConstVars = s!(intConstVars);
    out.boolConstVars = s!(boolConstVars);
    out.stringConstVars = s!(stringConstVars);
    Ok((out, runs, dynv))
}

fn scalarize_var_list(
    list: &List<metamodelica::Ref<SimCodeVar::SimVar>>,
    runs: &mut ArrayRuns,
    mut sizes: Option<&mut SizeParams>,
    mut dyn_out: Option<&mut Vec<DynVar>>,
) -> Result<List<metamodelica::Ref<SimCodeVar::SimVar>>> {
    let mut out: Vec<metamodelica::Ref<SimCodeVar::SimVar>> = Vec::new();
    for sv in &**list {
        if let Some(sizes) = sizes.as_deref_mut() {
            let dims = sizes.dims(&sv.type_)?;
            if dims.iter().any(|d| !d.is_const()) {
                let Some(dyn_out) = dyn_out.as_deref_mut() else {
                    record_error(format!(
                        "Codegen: the resizable array `{}` is not supported in this variable category",
                        cref_display(&sv.name)?
                    ));
                    return Err("Codegen: unsupported resizable array");
                };
                dyn_out.push(DynVar { sv: sv.clone(), dims });
                continue;
            }
        }
        let dims = array_dims_of(&sv.numArrayElement)?;
        if dims.is_empty() {
            out.push(sv.clone());
            continue;
        }
        let first = out.len();
        out.extend(sim_var_elements(sv, &dims));
        if let (Some(e), Some(base)) = (out.get(first), run_base(&sv.name)) {
            runs.insert(
                run_key(e),
                ArrayRun {
                    base,
                    len: out.len() - first,
                    dims,
                },
            );
        }
    }
    Ok(out.into_iter().collect::<List<metamodelica::Ref<SimCodeVar::SimVar>>>())
}

/// The row-major scalar elements of the array variable `sv` of shape `dims`.
fn sim_var_elements(sv: &SimCodeVar::SimVar, dims: &[u32]) -> Vec<metamodelica::Ref<SimCodeVar::SimVar>> {
    row_major_indices(dims)
        .into_iter()
        .map(|idx| {
            let mut e = sv.clone();
            e.name = cref_with_indices(&sv.name, &idx);
            e.numArrayElement = metamodelica::nil();
            e.arrayCref = None;
            e.aliasvar = reindex_aliasvar(&sv.aliasvar, &idx);
            e.initialValue = index_attr(&sv.initialValue, &idx);
            e.nominalValue = index_attr(&sv.nominalValue, &idx);
            e.minValue = index_attr(&sv.minValue, &idx);
            e.maxValue = index_attr(&sv.maxValue, &idx);
            metamodelica::Ref::new(e)
        })
        .collect()
}

/// The key the elements of an array variable named `cr` extend with their
/// subscripts, when [`cref_with_indices`] spells them that way.
fn run_base(cr: &metamodelica::Ref<DAE::ComponentRef>) -> Option<String> {
    use DAE::ComponentRef as C;
    let mut node = cr;
    while let C::CREF_QUAL { componentRef, .. } = &**node {
        node = componentRef;
    }
    match &**node {
        C::CREF_IDENT { subscriptLst, .. } if subscriptLst.is_empty() => sim_cref_key(cr).ok(),
        _ => None,
    }
}

/// Parse `numArrayElement` (dimension sizes) to integers; empty for a scalar.
pub(super) fn array_dims_of(nae: &List<ArcStr>) -> Result<Vec<u32>> {
    let mut dims = Vec::new();
    for s in &**nae {
        match s.trim().parse::<u32>() {
            Ok(d) => dims.push(d),
            Err(_) => {
                record_error(format!("Codegen: non-integer array dimension `{s}`"));
                return Err("Codegen: non-integer array dimension");
            }
        }
    }
    Ok(dims)
}

/// All 1-based index tuples of shape `dims`, row-major (last axis fastest).
pub(crate) fn row_major_indices(dims: &[u32]) -> Vec<Vec<i32>> {
    let mut out = vec![Vec::new()];
    for &d in dims {
        let mut next = Vec::with_capacity(out.len() * d as usize);
        for prefix in &out {
            for i in 1..=d as i32 {
                let mut p = prefix.clone();
                p.push(i);
                next.push(p);
            }
        }
        out = next;
    }
    out
}

/// A copy of `cr` with `idx` appended as `INDEX` subscripts on its deepest ident.
pub(super) fn cref_with_indices(
    cr: &metamodelica::Ref<DAE::ComponentRef>,
    idx: &[i32],
) -> metamodelica::Ref<DAE::ComponentRef> {
    use DAE::ComponentRef as C;
    match &**cr {
        C::CREF_IDENT { ident, identType, .. } => {
            let subs: List<metamodelica::Ref<DAE::Subscript>> = idx
                .iter()
                .map(|&i| {
                    metamodelica::Ref::new(DAE::Subscript::INDEX {
                        exp: metamodelica::Ref::new(DAE::Exp::ICONST { integer: i }),
                    })
                })
                .collect();
            metamodelica::Ref::new(C::CREF_IDENT {
                ident: ident.clone(),
                identType: identType.clone(),
                subscriptLst: subs,
            })
        }
        C::CREF_QUAL {
            ident,
            identType,
            subscriptLst,
            componentRef,
        } => metamodelica::Ref::new(C::CREF_QUAL {
            ident: ident.clone(),
            identType: identType.clone(),
            subscriptLst: subscriptLst.clone(),
            componentRef: cref_with_indices(componentRef, idx),
        }),
        _ => cr.clone(),
    }
}

/// Index an optional array-valued attribute (start/nominal/min/max) to element `idx`.
fn index_attr(attr: &Option<metamodelica::Ref<DAE::Exp>>, idx: &[i32]) -> Option<metamodelica::Ref<DAE::Exp>> {
    attr.as_ref().map(|e| index_exp(e, idx))
}

/// Element `idx` of an array expression: literal `ARRAY`/`MATRIX` indexed
/// statically, otherwise a simplified `ASUB` — `x(each start = 1)` arrives as
/// `{1.0 for $i in 1:n}`, which only folds through `simplifyAsub`.
pub(crate) fn index_exp(exp: &metamodelica::Ref<DAE::Exp>, idx: &[i32]) -> metamodelica::Ref<DAE::Exp> {
    use DAE::Exp as E;
    if idx.is_empty() {
        return exp.clone();
    }
    match &**exp {
        E::ARRAY { array, .. } => {
            if let Some(e) = (&**array).into_iter().nth((idx[0] - 1) as usize) {
                return index_exp(e, &idx[1..]);
            }
        }
        E::MATRIX { matrix, .. } if idx.len() >= 2 => {
            if let Some(row) = (&**matrix).into_iter().nth((idx[0] - 1) as usize) {
                if let Some(e) = (&**row).into_iter().nth((idx[1] - 1) as usize) {
                    return index_exp(e, &idx[2..]);
                }
            }
        }
        E::REDUCTION {
            reductionInfo,
            expr,
            iterators,
        } => {
            if let Some(e) = reduction_element(reductionInfo, expr, iterators, idx[0]) {
                return index_exp(&e, &idx[1..]);
            }
        }
        E::CREF { componentRef, ty } => {
            if let Some(cr) = select_cref_element(componentRef, idx) {
                return metamodelica::Ref::new(E::CREF {
                    componentRef: cr,
                    ty: openmodelica_frontend_base::Types::arrayElementType(ty),
                });
            }
        }
        _ => {}
    }
    let sub: List<metamodelica::Ref<DAE::Subscript>> = idx
        .iter()
        .map(|&i| {
            metamodelica::Ref::new(DAE::Subscript::INDEX {
                exp: metamodelica::Ref::new(E::ICONST { integer: i }),
            })
        })
        .collect();
    let asub = metamodelica::Ref::new(E::ASUB {
        exp: exp.clone(),
        sub: sub,
    });
    openmodelica_frontend_base::ExpressionSimplify::simplify1(asub.clone())
        .map(|(e, _)| e)
        .unwrap_or(asub)
}

/// `a[2:n]` indexed by `idx` as `a[idx[0]+1]`, one index per slice or whole
/// dimension, outermost first, without expanding the slice. `None` unless every
/// index is consumed.
fn select_cref_element(
    cr: &metamodelica::Ref<DAE::ComponentRef>,
    idx: &[i32],
) -> Option<metamodelica::Ref<DAE::ComponentRef>> {
    let mut it = idx.iter().copied();
    let (out, changed) = select_cref_subs(cr, &mut it)?;
    (changed && it.next().is_none()).then_some(out)
}

fn select_cref_subs(
    cr: &metamodelica::Ref<DAE::ComponentRef>,
    idx: &mut dyn Iterator<Item = i32>,
) -> Option<(metamodelica::Ref<DAE::ComponentRef>, bool)> {
    use DAE::ComponentRef as C;
    use DAE::Subscript as S;
    let mut changed = false;
    let mut select =
        |subs: &List<metamodelica::Ref<DAE::Subscript>>| -> Option<List<metamodelica::Ref<DAE::Subscript>>> {
            (&**subs)
                .into_iter()
                .map(|sub| {
                    let i = match &**sub {
                        S::INDEX { .. } => return Some(sub.clone()),
                        S::WHOLEDIM => idx.next()?,
                        S::SLICE { exp } => match &**exp {
                            DAE::Exp::RANGE { start, step, .. } => {
                                let step = match step {
                                    Some(s) => const_int_exp(s)?,
                                    None => 1,
                                };
                                const_int_exp(start)?.checked_add(idx.next()?.checked_sub(1)?.checked_mul(step)?)?
                            }
                            _ => return None,
                        },
                        S::WHOLE_NONEXP { .. } => return None,
                    };
                    changed = true;
                    Some(metamodelica::Ref::new(S::INDEX {
                        exp: metamodelica::Ref::new(DAE::Exp::ICONST { integer: i }),
                    }))
                })
                .collect()
        };
    let out = match &**cr {
        C::CREF_IDENT {
            ident,
            identType,
            subscriptLst,
        } => C::CREF_IDENT {
            ident: ident.clone(),
            identType: identType.clone(),
            subscriptLst: select(subscriptLst)?,
        },
        C::CREF_QUAL {
            ident,
            identType,
            subscriptLst,
            componentRef,
        } => {
            let subs = select(subscriptLst)?;
            let (rest, rest_changed) = select_cref_subs(componentRef, idx)?;
            changed |= rest_changed;
            C::CREF_QUAL {
                ident: ident.clone(),
                identType: identType.clone(),
                subscriptLst: subs,
                componentRef: rest,
            }
        }
        _ => return None,
    };
    Some((metamodelica::Ref::new(out), changed))
}

/// Element `i` of `{expr for it in start:step:stop}` without expanding the array.
fn reduction_element(
    info: &DAE::ReductionInfo,
    expr: &metamodelica::Ref<DAE::Exp>,
    iterators: &DAE::ReductionIterators,
    i: i32,
) -> Option<metamodelica::Ref<DAE::Exp>> {
    if !matches!(&*info.path, openmodelica_ast::Absyn::Path::IDENT { name } if name.as_str() == "array") {
        return None;
    }
    let mut iters = lst(iterators);
    let (it, None) = (iters.next()?, iters.next()) else {
        return None;
    };
    if it.guardExp.is_some() {
        return None;
    }
    let DAE::Exp::RANGE { start, step, stop, .. } = &*it.exp else {
        return None;
    };
    let (start, stop) = (const_int_exp(start)?, const_int_exp(stop)?);
    let step = match step {
        Some(s) => const_int_exp(s)?,
        None => 1,
    };
    let v = start.checked_add(i.checked_sub(1)?.checked_mul(step)?)?;
    if i < 1 || step == 0 || (step > 0 && v > stop) || (step < 0 && v < stop) {
        return None;
    }
    if matches!(
        &**expr,
        DAE::Exp::RCONST { .. }
            | DAE::Exp::ICONST { .. }
            | DAE::Exp::BCONST { .. }
            | DAE::Exp::SCONST { .. }
            | DAE::Exp::ENUM_LITERAL { .. }
    ) {
        return Some(expr.clone());
    }
    let body = subst_iterator(expr, &it.id, &metamodelica::Ref::new(DAE::Exp::ICONST { integer: v })).ok()?;
    Some(
        openmodelica_frontend_base::ExpressionSimplify::simplify1(body.clone())
            .map(|(e, _)| e)
            .unwrap_or(body),
    )
}

/// Subscript an alias target by the same `idx`; `NOALIAS` passes through.
fn reindex_aliasvar(av: &SimCodeVar::AliasVariable, idx: &[i32]) -> SimCodeVar::AliasVariable {
    use SimCodeVar::AliasVariable as A;
    match av {
        A::ALIAS { varName } => A::ALIAS {
            varName: cref_with_indices(varName, idx),
        },
        A::NEGATEDALIAS { varName } => A::NEGATEDALIAS {
            varName: cref_with_indices(varName, idx),
        },
        A::NOALIAS => A::NOALIAS,
    }
}

/// Build the cref->slot map and the result-variable list from the model's
/// `SimVars`. The slot offsets follow [`SimLayout`]; the result order matches
/// the C runtime (time, states, state derivatives, real algebraics, then
/// parameters) so the `.mat` reads back identically.
/// The positions in their region of a list's variables of constant size (with
/// the SimVar index of each) and of its runtime-sized arrays, and the size of
/// the list: the constant ones first, or with `c_order` all in the order of
/// their index, as C's `computeVarsIndex` places them.
fn list_positions(statics: impl Iterator<Item = i32>, dyns: &[DynVar], c_order: bool) -> (Vec<Sz>, Vec<Sz>, Sz) {
    let statics: Vec<i32> = statics.collect();
    let (mut static_pos, mut dyn_pos) = (Vec::with_capacity(statics.len()), Vec::with_capacity(dyns.len()));
    let mut pos = Sz::lit(0);
    let (mut j, mut d) = (0, 0);
    while j < statics.len() || d < dyns.len() {
        let take_static = d == dyns.len() || (j < statics.len() && (!c_order || statics[j] < dyns[d].sv.index));
        if take_static {
            static_pos.push(pos.clone());
            pos = pos + Sz::lit(1);
            j += 1;
        } else {
            dyn_pos.push(pos.clone());
            pos = pos + dyns[d].len();
            d += 1;
        }
    }
    (static_pos, dyn_pos, pos)
}

pub(super) fn build_var_map(
    vars: &SimCodeVar::SimVars,
    runs: &ArrayRuns,
    layout: &SimLayout,
    lz: &openmodelica_sim_meta::Layout<Sz>,
    dynv: &DynVars,
    c_order: bool,
) -> Result<SimVarMap> {
    let resizing = crate::Codegen::lower::sizes::is_resizing();
    let at = |base: &Sz, idx: &Sz, stride: i64| sim_offset(&(base.clone() + idx.clone() * stride));
    let mut map = SimVarMap {
        vars: Arc::new(VarTable {
            slots: KeyTable::default(),
            pre: Some(*layout),
        }),
        starts: Arc::default(),
        start_slots: Arc::default(),
        start_aliases: Arc::default(),
        array_groups: Arc::default(),
        scatter_groups: Arc::default(),
        consts: Arc::default(),
        const_groups: Arc::default(),
        const_acc: HashMap::default(),
        extobj_dtors: Arc::default(),
        array_acc: HashMap::default(),
        terminal_off: layout.terminal_off,
        initial_off: layout.initial_off,
        generic_calls: Arc::new(HashMap::default()),
        checked_divisors: Arc::default(),
        n_samples: 0,
        sample_active_off: layout.sample_active_off,
        n_relations: layout.n_rel as u32,
        lambda_off: layout.lambda_off,
        dae_cj_off: layout.dae_cj_off,
        skip_start_off: layout.skip_start_off,
        jacobian: false,
    };

    let states: Vec<&SimCodeVar::SimVar> = svs(&vars.stateVars).collect();
    let ders: Vec<&SimCodeVar::SimVar> = svs(&vars.derivativeVars).collect();

    // The elements of an array variable resolve through one entry per table,
    // registered at the first element: is `elems[0]` one of those elements?
    let mut covered = 0usize;
    let mut in_run = |map: &mut SimVarMap,
                      elems: &[&SimCodeVar::SimVar],
                      off: SimOff,
                      wty: WTy,
                      heap: bool,
                      start_off: Option<SimOff>,
                      pre: SimOff|
     -> bool {
        if covered > 0 {
            covered -= 1;
            return true;
        }
        match runs.get(&run_key(elems[0])).filter(|r| r.len <= elems.len()) {
            Some(run) => {
                register_run(map, layout, run, &elems[..run.len], off, wty, heap, start_off, pre);
                covered = run.len - 1;
                true
            }
            None => false,
        }
    };

    // States | derivatives | real algebraics -> the realVars region (data_2). Each
    // also owns a `start` attribute slot (C's `realVarsData[i].attribute.start`).
    let real_algs = real_alg_vars(vars);
    // Each list: its variables of constant size, then the runtime-sized arrays.
    let mut ridx = Sz::lit(0);
    for (list, dyns) in [
        (&states, dynv.states.clone()),
        (&ders, dynv.ders.clone()),
        (&real_algs, dynv.real_algs()),
    ] {
        let (static_pos, dyn_pos, total) = list_positions(list.iter().map(|sv| sv.index), &dyns, c_order);
        for (j, sv) in list.iter().enumerate() {
            let i = ridx.clone() + static_pos[j].clone();
            let off = at(&lz.real_off, &i, 8)?;
            let start_off = at(&lz.start_off, &i, 8)?;
            let pre = if resizing { at(&lz.pre_real_off, &i, 8)? } else { 0 };
            if !in_run(&mut map, &list[j..], off, WTy::F64, false, Some(start_off), pre) {
                insert_var_pre(&mut map, sv, off, WTy::F64, false, pre)?;
                Arc::make_mut(&mut map.start_slots).insert(sim_cref_key(&sv.name)?, start_off);
            }
        }
        for (dv, pos) in dyns.iter().zip(dyn_pos) {
            let i = ridx.clone() + pos;
            let slot = SimSlot {
                off: at(&lz.real_off, &i, 8)?,
                wty: WTy::F64,
                negate: Neg::None,
                heap: false,
                pre: at(&lz.pre_real_off, &i, 8)?,
            };
            register_dyn(&mut map, dv, slot, Some(at(&lz.start_off, &i, 8)?))?;
        }
        ridx = ridx + total;
    }

    let none: Vec<DynVar> = Vec::new();
    let lists: [(
        &List<metamodelica::Ref<SimCodeVar::SimVar>>,
        &Sz,
        Option<&Sz>,
        &Vec<DynVar>,
        u32,
        bool,
    ); 7] = [
        (&vars.paramVars, &lz.rparam_off, None, &dynv.params, 8, false),
        (
            &vars.intAlgVars,
            &lz.int_off,
            Some(&lz.pre_int_off),
            &dynv.int_algs,
            4,
            false,
        ),
        (&vars.intParamVars, &lz.iparam_off, None, &dynv.int_params, 4, false),
        (
            &vars.boolAlgVars,
            &lz.bool_off,
            Some(&lz.pre_bool_off),
            &dynv.bool_algs,
            4,
            false,
        ),
        (&vars.boolParamVars, &lz.bparam_off, None, &dynv.bool_params, 4, false),
        (&vars.stringAlgVars, &lz.str_off, None, &none, 4, true),
        (&vars.stringParamVars, &lz.sparam_off, None, &none, 4, true),
    ];
    for (list, base_sz, pre_base, dyns, stride, heap) in lists {
        let wty = if stride == 8 { WTy::F64 } else { WTy::I32 };
        let elems: Vec<&SimCodeVar::SimVar> = svs(list).collect();
        let (static_pos, dyn_pos, _) = list_positions(elems.iter().map(|sv| sv.index), dyns, c_order);
        for (k, sv) in elems.iter().enumerate() {
            let off = at(base_sz, &static_pos[k], stride as i64)?;
            let pre = match (resizing, pre_base) {
                (true, Some(p)) => at(p, &static_pos[k], stride as i64)?,
                _ => 0,
            };
            if !in_run(&mut map, &elems[k..], off, wty, heap, None, pre) {
                insert_var_pre(&mut map, sv, off, wty, heap, pre)?;
            }
        }
        for (dv, idx) in dyns.iter().zip(dyn_pos) {
            let pre = match pre_base {
                Some(p) => at(p, &idx, stride as i64)?,
                None => 0,
            };
            let slot = SimSlot {
                off: at(base_sz, &idx, stride as i64)?,
                wty,
                negate: Neg::None,
                heap,
                pre,
            };
            register_dyn(&mut map, dv, slot, None)?;
        }
    }
    // External objects: one i32 pointer-registry handle each. Not heap (no ARC);
    // the constructor (a parameter equation) writes the handle, the destructor
    // frees the native object. No result column.
    for (i, sv) in lst(&vars.extObjVars).enumerate() {
        insert_var(
            &mut map,
            sv,
            layout.eobj_off + SimOff::from(i as u32 * 4),
            WTy::I32,
            false,
        )?;
        Arc::make_mut(&mut map.extobj_dtors).insert(sim_cref_key(&sv.name)?, extobj_destructor_key(sv)?);
    }

    // Compile-time constants: no SimData slot, their value is the binding literal.
    let const_lists = [
        (&vars.constVars, Some(WTy::F64)),
        (&vars.intConstVars, Some(WTy::I32)),
        (&vars.boolConstVars, Some(WTy::I32)),
        (&vars.stringConstVars, None),
    ];
    for sv in const_lists.iter().flat_map(|(l, wty)| lst(l).map(move |sv| (sv, *wty))) {
        let (sv, wty) = sv;
        let key = sim_cref_key(&sv.name)?;
        if let Some(exp) = sv.initialValue.clone() {
            Arc::make_mut(&mut map.consts).insert(key.clone(), exp.clone());
            if let (Some(wty), Some((base, subs))) = (wty, array_element_of(&sv.name)?) {
                map.const_acc.entry(base).or_default().push((subs, exp, wty));
            }
        }
    }

    // Aliases: resolve to the target variable's slot (with negation) so equations
    // and `$START` of an alias read the aliased value.
    // A Boolean negation is logical, any other arithmetic (C's `crefToCStr`).
    let alias_lists = lst(&vars.aliasVars)
        .map(|v| (v, false))
        .chain(lst(&vars.intAliasVars).map(|v| (v, false)))
        .chain(lst(&vars.boolAliasVars).map(|v| (v, true)))
        .chain(lst(&vars.stringAliasVars).map(|v| (v, false)));
    let aliases: Vec<(&SimCodeVar::SimVar, bool)> = alias_lists.map(|(v, b)| (&**v, b)).collect();
    let mut covered = 0usize;
    for (i, &(av, is_bool)) in aliases.iter().enumerate() {
        let (target, negate) = match &av.aliasvar {
            SimCodeVar::AliasVariable::ALIAS { varName } => (varName.clone(), false),
            SimCodeVar::AliasVariable::NEGATEDALIAS { varName } => (varName.clone(), true),
            SimCodeVar::AliasVariable::NOALIAS => continue,
        };
        let tkey = sim_cref_key(&target)?;
        let time_slot = match &*target {
            DAE::ComponentRef::CREF_IDENT {
                ident, subscriptLst, ..
            } if ident.as_str() == "time" && subscriptLst.is_empty() => Some(SimSlot {
                off: SimOff::from(TIME_OFF),
                wty: WTy::F64,
                negate: Neg::None,
                heap: false,
                pre: 0,
            }),
            _ => None,
        };
        let Some(tslot) = map.vars.get(&tkey).or(time_slot) else {
            continue;
        };
        let slot = SimSlot {
            off: tslot.off,
            wty: tslot.wty,
            negate: if negate {
                tslot.negate.toggle(is_bool)
            } else {
                tslot.negate
            },
            heap: tslot.heap,
            pre: tslot.pre,
        };
        let start_neg = if negate { Neg::None.toggle(is_bool) } else { Neg::None };
        let mut in_run = false;
        if covered > 0 {
            covered -= 1;
            in_run = true;
        } else if let Some(run) = runs.get(&run_key(av)).filter(|r| i + r.len <= aliases.len())
            && register_alias_run(&mut map, layout, run, &tkey, slot, start_neg)
        {
            covered = run.len - 1;
            in_run = true;
        }
        if !in_run {
            Arc::make_mut(&mut map.vars).insert(sim_cref_key(&av.name)?, slot);
            Arc::make_mut(&mut map.start_aliases).insert(sim_cref_key(&av.name)?, (tkey.clone(), start_neg));
            // An alias array is assigned as a whole, so it needs a group over the
            // target's slots.
            for g in array_element_keys(&av.name)? {
                map.array_acc.entry(g.base).or_default().push(AccElem {
                    subs: g.subs,
                    pieces: g.pieces,
                    off: slot.off,
                    wty: slot.wty,
                    neg: slot.negate,
                    heap: slot.heap,
                    pre: slot.pre,
                });
            }
        }
    }

    let dyn_aliases = dynv
        .aliases
        .iter()
        .map(|d| (d, false))
        .chain(dynv.int_aliases.iter().map(|d| (d, false)))
        .chain(dynv.bool_aliases.iter().map(|d| (d, true)));
    for (dv, is_bool) in dyn_aliases {
        let (target, negate) = match &dv.sv.aliasvar {
            SimCodeVar::AliasVariable::ALIAS { varName } => (varName, false),
            SimCodeVar::AliasVariable::NEGATEDALIAS { varName } => (varName, true),
            SimCodeVar::AliasVariable::NOALIAS => continue,
        };
        let tkey = sim_cref_key(target)?;
        let Some((tslot, tdims)) = map.vars.slots.dyn_array(&tkey).cloned() else {
            record_error(format!(
                "Codegen: the resizable alias `{}` of `{tkey}` is not supported",
                cref_display(&dv.sv.name)?
            ));
            return Err("Codegen: unsupported resizable alias");
        };
        if tdims != dv.dims {
            return Err("Codegen: resizable alias of an array of another size");
        }
        let slot = SimSlot {
            negate: if negate {
                tslot.negate.toggle(is_bool)
            } else {
                tslot.negate
            },
            ..tslot
        };
        let start_neg = if negate { Neg::None.toggle(is_bool) } else { Neg::None };
        let key = sim_cref_key(&dv.sv.name)?;
        Arc::make_mut(&mut map.vars)
            .slots
            .insert_dyn_array(key.clone(), slot, tdims.clone());
        Arc::make_mut(&mut map.start_aliases).insert_dyn_array(
            key.clone(),
            AliasTarget(tkey, start_neg),
            tdims.clone(),
        );
        add_groups(&mut map, &key, tdims, slot, (slot.pre != 0).then_some(slot.pre))?;
    }

    // `$PRE.x` resolves to the slot mirroring `x`'s (`VarTable::get`); the array
    // groups need theirs, so `pre(x[i])` with a non-constant subscript resolves.
    let pre_groups: Vec<(String, Vec<AccElem>)> = map
        .array_acc
        .iter()
        .filter_map(|(base, elems)| {
            let pre: Option<Vec<_>> = elems
                .iter()
                .map(|e| {
                    let mut pieces = e.pieces.clone();
                    pieces[0].insert_str(0, "$PRE.");
                    Some(AccElem {
                        subs: e.subs.clone(),
                        pieces,
                        off: if e.pre != 0 { e.pre } else { layout.pre_slot_off(e.off)? },
                        wty: e.wty,
                        neg: e.neg,
                        heap: e.heap,
                        pre: 0,
                    })
                })
                .collect();
            Some((format!("$PRE.{base}"), pre?))
        })
        .collect();
    map.array_acc.extend(pre_groups);

    finalize_array_groups(&mut map)?;
    Ok(map)
}

/// Register one variable's slot (by canonical cref key) and its start value. If
/// the variable is a scalarized array element (`base[c1,…,cn]`), also record it
/// under its array base name so a whole-array reference can later be marshalled.
pub(super) fn insert_var(
    map: &mut SimVarMap,
    sv: &SimCodeVar::SimVar,
    off: SimOff,
    wty: WTy,
    heap: bool,
) -> Result<()> {
    insert_var_pre(map, sv, off, wty, heap, 0)
}

/// [`insert_var`] with the `pre()` slot of a resizable model's variable.
pub(super) fn insert_var_pre(
    map: &mut SimVarMap,
    sv: &SimCodeVar::SimVar,
    off: SimOff,
    wty: WTy,
    heap: bool,
    pre: SimOff,
) -> Result<()> {
    let key = sim_cref_key(&sv.name)?;
    Arc::make_mut(&mut map.vars).insert(
        key.clone(),
        SimSlot {
            off: off,
            wty,
            negate: Neg::None,
            heap,
            pre: pre,
        },
    );
    Arc::make_mut(&mut map.starts).insert(key, sv.initialValue.clone());
    for g in array_element_keys(&sv.name)? {
        map.array_acc.entry(g.base).or_default().push(AccElem {
            subs: g.subs,
            pieces: g.pieces,
            off,
            wty,
            neg: Neg::None,
            heap,
            pre,
        });
    }
    Ok(())
}

/// Register a runtime-sized array variable whose element `[1,…]` is at `slot`.
fn register_dyn(map: &mut SimVarMap, dv: &DynVar, slot: SimSlot, start_off: Option<SimOff>) -> Result<()> {
    let key = sim_cref_key(&dv.sv.name)?;
    let dims = dv.dims.clone();
    Arc::make_mut(&mut map.vars)
        .slots
        .insert_dyn_array(key.clone(), slot, dims.clone());
    Arc::make_mut(&mut map.starts).insert_dyn_array(
        key.clone(),
        StartExps(Arc::from([dv.sv.initialValue.clone()])),
        dims.clone(),
    );
    if let Some(s) = start_off {
        Arc::make_mut(&mut map.start_slots).insert_dyn_array(key.clone(), StartSlot(s), dims.clone());
    }
    add_groups(map, &key, dims, slot, (slot.pre != 0).then_some(slot.pre))
}

/// Register an [`ArrayRun`] whole: its element slots start at `off`.
fn register_run(
    map: &mut SimVarMap,
    layout: &SimLayout,
    run: &ArrayRun,
    elems: &[&SimCodeVar::SimVar],
    off: SimOff,
    wty: WTy,
    heap: bool,
    start_off: Option<SimOff>,
    pre: SimOff,
) {
    let slot = SimSlot {
        off,
        wty,
        negate: Neg::None,
        heap,
        pre,
    };
    Arc::make_mut(&mut map.vars)
        .slots
        .insert_array(run.base.clone(), slot, run.dims.clone());
    let starts = StartExps(elems.iter().map(|e| e.initialValue.clone()).collect());
    Arc::make_mut(&mut map.starts).insert_array(run.base.clone(), starts, run.dims.clone());
    if let Some(s) = start_off {
        Arc::make_mut(&mut map.start_slots).insert_array(run.base.clone(), StartSlot(s), run.dims.clone());
    }
    add_run_groups(map, layout, &run.base, &run.dims, slot);
}

/// Register an alias [`ArrayRun`] whose first element aliases `target_key` through
/// `slot`, when the target is a whole array of the same shape. `false` otherwise.
fn register_alias_run(
    map: &mut SimVarMap,
    layout: &SimLayout,
    run: &ArrayRun,
    target_key: &str,
    slot: SimSlot,
    start_neg: Neg,
) -> bool {
    let Some((tbase, idx)) = split_elem_key(target_key) else {
        return false;
    };
    if idx.iter().any(|&i| i != 1) || map.vars.slots.array(tbase).is_none_or(|(_, d)| *d != run.dims) {
        return false;
    }
    let tbase = tbase.to_string();
    Arc::make_mut(&mut map.vars)
        .slots
        .insert_array(run.base.clone(), slot, run.dims.clone());
    Arc::make_mut(&mut map.start_aliases).insert_array(
        run.base.clone(),
        AliasTarget(tbase, start_neg),
        run.dims.clone(),
    );
    add_run_groups(map, layout, &run.base, &run.dims, slot);
    true
}

/// The array groups of a run whose elements are consecutive slots from `first`'s,
/// and those of its `$PRE` mirror.
fn add_run_groups(map: &mut SimVarMap, layout: &SimLayout, base: &str, dims: &[u32], first: SimSlot) {
    let pre = if first.pre != 0 {
        Some(first.pre)
    } else {
        layout.pre_slot_off(first.off)
    };
    let dims = dims.iter().map(|&d| Sz::lit(d as i64)).collect();
    let _ = add_groups(map, base, dims, first, pre);
}

fn add_groups(map: &mut SimVarMap, base: &str, dims: Vec<Sz>, first: SimSlot, pre: Option<SimOff>) -> Result<()> {
    let total = dims.iter().fold(Sz::lit(1), |a, d| a * d.clone());
    let stride = first.wty.bytes();
    let mut add = |key: String, off: SimOff| -> Result<()> {
        let (wty, heap, dims) = (first.wty, first.heap, dims.clone());
        if first.negate == Neg::None {
            let mut key_pieces = vec![key.clone()];
            key_pieces.resize(dims.len() + 1, String::new());
            let group = ArrayGroup {
                base_off: off,
                wty,
                heap,
                dims,
                total: total.clone(),
            };
            Arc::make_mut(&mut map.array_groups).insert(key, group);
        } else {
            // A negated alias of runtime size has no group: an access with a
            // subscript only known at runtime fails as one of an unknown variable.
            let Some(n) = total.as_const() else {
                return Ok(());
            };
            let n = n as u32;
            let dims = dims.iter().map(|d| d.as_const().unwrap_or(0) as u32).collect();
            let elems = (0..n).map(|k| (off + SimOff::from(k * stride), first.negate)).collect();
            Arc::make_mut(&mut map.scatter_groups).insert(key, ScatterGroup { wty, heap, dims, elems });
        }
        Ok(())
    };
    add(base.to_string(), first.off)?;
    if let Some(pre) = pre {
        add(format!("$PRE.{base}"), pre)?;
    }
    Ok(())
}

/// If `cr` is a scalarized array element `base[c1,…,cn]` — the subscripts on the
/// deepest component all constant — its base name and those subscripts.
pub(super) fn array_element_of(cr: &metamodelica::Ref<DAE::ComponentRef>) -> Result<Option<(String, Vec<i32>)>> {
    use DAE::ComponentRef as C;
    let mut base = String::new();
    let mut node: &metamodelica::Ref<DAE::ComponentRef> = cr;
    loop {
        match &**node {
            C::CREF_IDENT {
                ident, subscriptLst, ..
            } => {
                base.push_str(ident);
                if subscriptLst.is_empty() {
                    return Ok(None);
                }
                return Ok(const_int_subscripts(subscriptLst)?.map(|subs| (base, subs)));
            }
            C::CREF_QUAL {
                ident,
                subscriptLst,
                componentRef,
                ..
            } => {
                base.push_str(ident);
                if !crate::Codegen::lower::push_qual_subs(subscriptLst, &mut base) {
                    return Ok(None);
                }
                base.push('.');
                node = componentRef;
            }
            _ => return Ok(None),
        }
    }
}

/// The array groups a scalarized element joins. `b[1].a[2].y` joins `b[1].a`,
/// keyed as `sim_cref_key` spells it, and the flattened `b.a.y`, which is what
/// `b[$i].a[$j].y` resolves through.
pub(super) fn array_element_keys(cr: &metamodelica::Ref<DAE::ComponentRef>) -> Result<Vec<GroupEntry>> {
    let mut out = Vec::new();
    if let Some((base, subs)) = array_element_of(cr)? {
        let mut pieces = vec![base.clone()];
        pieces.resize(subs.len() + 1, String::new());
        out.push(GroupEntry { base, subs, pieces });
    }
    if let Some(e) = flat_array_element_of(cr)? {
        if !out.iter().any(|g| g.base == e.base) {
            out.push(e);
        }
    }
    Ok(out)
}

/// A group membership: its key, the element's index in it, and how the group
/// spells an element key (`ArrayGroup::key_pieces`).
pub(super) struct GroupEntry {
    pub(super) base: String,
    pub(super) subs: Vec<i32>,
    pub(super) pieces: Vec<String>,
}

/// One scalarized element accumulated for an array base: where it sits in the
/// array, how the group spells its key, and where its value lives.
#[derive(Clone)]
pub(super) struct AccElem {
    pub(super) subs: Vec<i32>,
    pub(super) pieces: Vec<String>,
    pub(super) off: SimOff,
    pub(super) wty: WTy,
    pub(super) neg: Neg,
    pub(super) heap: bool,
    /// See [`SimSlot::pre`].
    pub(super) pre: SimOff,
}

/// The name with every subscript stripped, the subscripts outermost-first, and
/// the pieces they sit between. `None` unless an outer component is subscripted.
fn flat_array_element_of(cr: &metamodelica::Ref<DAE::ComponentRef>) -> Result<Option<GroupEntry>> {
    use DAE::ComponentRef as C;
    let mut base = String::new();
    let mut subs = Vec::new();
    let mut pieces = Vec::new();
    let mut piece = String::new();
    let mut qualified_subs = false;
    let mut node: &metamodelica::Ref<DAE::ComponentRef> = cr;
    loop {
        let (ident, subscriptLst, next) = match &**node {
            C::CREF_IDENT {
                ident, subscriptLst, ..
            } => (ident, subscriptLst, None),
            C::CREF_QUAL {
                ident,
                subscriptLst,
                componentRef,
                ..
            } => {
                qualified_subs |= !subscriptLst.is_empty();
                (ident, subscriptLst, Some(componentRef))
            }
            _ => return Ok(None),
        };
        base.push_str(ident);
        piece.push_str(ident);
        match const_int_subscripts(subscriptLst)? {
            Some(s) => {
                for ix in s {
                    subs.push(ix);
                    pieces.push(core::mem::take(&mut piece));
                }
            }
            None => return Ok(None),
        }
        match next {
            Some(n) => {
                base.push('.');
                piece.push('.');
                node = n;
            }
            None => {
                pieces.push(piece);
                return Ok((qualified_subs && !subs.is_empty()).then_some(GroupEntry { base, subs, pieces }));
            }
        }
    }
}

/// Parse a subscript list to constant 1-based integer indices, or `None` if any
/// subscript is not a constant integer / enum / Boolean literal (a slice, `:`,
/// expression).
fn const_int_subscripts(subs: &List<metamodelica::Ref<DAE::Subscript>>) -> Result<Option<Vec<i32>>> {
    let mut out = Vec::new();
    for sub in &**subs {
        match &**sub {
            DAE::Subscript::INDEX { exp } => match crate::Codegen::lower::const_index_value(exp) {
                Some(ix) => out.push(ix),
                None => return Ok(None),
            },
            _ => return Ok(None),
        }
    }
    Ok(Some(out))
}

/// Finalize the accumulated array elements into [`ArrayGroup`]s. For each base:
/// derive the shape from the maximum index per axis, then *verify* that the
/// scalarized elements occupy a contiguous, row-major slot range (offset of
/// element `[i1,…,in]` equals `base_off + rowmajor_index * stride`). If the
/// backend ever lays them out differently, fail loudly rather than silently
/// build a wrong array — there is no heuristic fallback.
///
/// A well-shaped group that is not contiguous becomes a [`ScatterGroup`] instead,
/// which is enough to select one element by a run-time subscript.
pub(super) fn finalize_array_groups(map: &mut SimVarMap) -> Result<()> {
    let acc = std::mem::take(&mut map.array_acc);
    let (groups, scatter) = array_groups_of(acc)?;
    Arc::make_mut(&mut map.array_groups).extend(groups);
    Arc::make_mut(&mut map.scatter_groups).extend(scatter);
    finalize_const_groups(map)
}

/// Of the elements that are in more than one variable list, the last, which is
/// the slot of the scalar variable.
fn last_of_each(elems: Vec<AccElem>) -> Vec<AccElem> {
    let mut last: std::collections::BTreeMap<_, AccElem> = Default::default();
    for e in elems {
        last.insert(e.subs.clone(), e);
    }
    last.into_values().collect()
}

/// The groups of [`finalize_array_groups`] of the elements `acc`.
#[allow(clippy::type_complexity)]
pub(super) fn array_groups_of(
    acc: HashMap<String, Vec<AccElem>>,
) -> Result<(HashMap<String, ArrayGroup>, HashMap<String, ScatterGroup>)> {
    let (mut groups, mut scatter) = (HashMap::default(), HashMap::default());
    for (base, elems) in acc {
        let Some(first) = elems.first() else { continue };
        let rank = first.subs.len();
        // A group that cannot be treated as one whole-array is skipped, not fatal:
        // individual element references still resolve through their own slots, and
        // a genuine whole-array reference fails later as "unknown variable". Only
        // truly malformed shapes (non-positive index) are errors.
        if elems.iter().any(|e| e.subs.len() != rank) {
            continue; // ragged rank (element and its own sub-slice both present)
        }
        // Shape: 1-based max index per axis.
        let mut dims = vec![0u32; rank];
        for e in &elems {
            for (axis, &ix) in e.subs.iter().enumerate() {
                if ix < 1 {
                    record_error(format!(
                        "Codegen: non-positive subscript {ix} for array variable `{base}`"
                    ));
                    return Err("Codegen: non-positive array subscript");
                }
                dims[axis] = dims[axis].max(ix as u32);
            }
        }
        let total: u32 = dims.iter().product();
        let elems = match elems.len() > total as usize {
            true => last_of_each(elems),
            false => elems,
        };
        if total as usize != elems.len() {
            continue; // not all elements present (e.g. a sub-slice is its own variable)
        }
        let first = &elems[0];
        let wty = first.wty;
        let heap = first.heap;
        if elems.iter().any(|e| e.wty != wty || e.heap != heap) {
            continue; // mixed element storage types: not a uniform array
        }
        // Row-major element table. `total == elems.len()` only rules out a hole if
        // no two elements share an index, so an unfilled entry skips the group.
        let mut table = vec![None; total as usize];
        for e in &elems {
            let lin = e
                .subs
                .iter()
                .enumerate()
                .fold(0u32, |lin, (axis, &ix)| lin * dims[axis] + (ix as u32 - 1));
            table[lin as usize] = Some((e.off, e.neg));
        }
        let Some(table) = table.into_iter().collect::<Option<Vec<_>>>() else {
            continue;
        };
        // Contiguous row-major and unnegated? If not (aliased elsewhere, or the
        // elements straddle SimData regions) the array cannot be gathered or
        // assigned as a whole; only a single element resolves.
        let stride = match wty {
            WTy::F64 => 8,
            WTy::I32 => 4,
        };
        let base_off = table[0].0;
        let contiguous = table
            .iter()
            .enumerate()
            .all(|(lin, &(off, neg))| neg == Neg::None && off == base_off + SimOff::from(lin as u32 * stride));
        if !contiguous {
            scatter.insert(
                base,
                ScatterGroup {
                    wty,
                    heap,
                    dims,
                    elems: table,
                },
            );
            continue;
        }
        let dims = dims.iter().map(|&d| Sz::lit(d as i64)).collect();
        groups.insert(
            base,
            ArrayGroup {
                base_off,
                wty,
                heap,
                dims,
                total: Sz::lit(total as i64),
            },
        );
    }
    Ok((groups, scatter))
}

/// [`finalize_array_groups`] for constants, which own no slots: the arrays whose
/// every element is a constant of one type.
fn finalize_const_groups(map: &mut SimVarMap) -> Result<()> {
    let acc = std::mem::take(&mut map.const_acc);
    for (base, elems) in acc {
        let Some(rank) = elems.first().map(|(s, _, _)| s.len()) else {
            continue;
        };
        if elems.iter().any(|(s, _, _)| s.len() != rank) {
            continue; // ragged rank
        }
        if elems.iter().any(|(subs, _, _)| subs.iter().any(|&ix| ix < 1)) {
            continue;
        }
        let mut dims = vec![0u32; rank];
        for (subs, _, _) in &elems {
            for (axis, &ix) in subs.iter().enumerate() {
                dims[axis] = dims[axis].max(ix as u32);
            }
        }
        let total: u32 = dims.iter().product();
        if total as usize != elems.len() {
            continue; // not every element is its own constant
        }
        let wty = elems[0].2;
        if elems.iter().any(|(_, _, w)| *w != wty) {
            continue;
        }
        Arc::make_mut(&mut map.const_groups).insert(base);
    }
    Ok(())
}
