//! Model-variable keys: pre/der/clkpre crefs, `sim_cref_key`, array-ref
//! and slice decomposition.

use super::*;

/// Does `$PRE.<x>` have pre-storage: its own scalar slot, a `$PRE` array group
/// (whole array), or an element of one?
pub(super) fn sim_pre_is_stored(ctx: &FnCtx, cref: &DAE::ComponentRef) -> Result<bool> {
    let sim = ctx.sim()?;
    if let Ok(key) = sim_cref_key(cref) {
        if sim.vars.contains_key(&key) || sim.array_groups.contains_key(&key) || sim.scatter_groups.contains_key(&key) {
            return Ok(true);
        }
    }
    if let Some((base, _)) = array_ref_of(cref)? {
        if sim.array_groups.contains_key(&base) || sim.scatter_groups.contains_key(&base) {
            return Ok(true);
        }
    }
    match sim_array_base_subs(cref)? {
        Some((base, _)) => Ok(sim.array_groups.contains_key(&base) || sim.scatter_groups.contains_key(&base)),
        None => Ok(false),
    }
}

/// The `previous(cr)` component reference: `cr` wrapped in `DAE.previousNamePrefix`,
/// the variable the backend introduced for it (key `$CLKPRE.<cr>`).
pub(super) fn clkpre_cref(cr: &DAE::ComponentRef) -> metamodelica::Ref<DAE::ComponentRef> {
    use DAE::ComponentRef as C;
    let identType = match cr {
        C::CREF_IDENT { identType, .. } | C::CREF_QUAL { identType, .. } => identType.clone(),
        _ => crate::Codegen::t_real(),
    };
    metamodelica::Ref::new(C::CREF_QUAL {
        ident: arcstr::literal!("$CLKPRE"),
        identType,
        subscriptLst: metamodelica::nil(),
        componentRef: metamodelica::Ref::new(cr.clone()),
    })
}

/// Address of the sub-clock block `interval()`/`firstTick()` read.
pub(super) fn sub_clock_off(sim: &SimCtx, name: &str) -> Result<SimOff> {
    sim.sub_clock_off.ok_or_else(|| {
        crate::Codegen::record_error(format!(
            "Codegen: `{name}()` reads the active sub-clock, but the equation is not in a \
             clocked partition{}",
            fn_context()
        ));
        "Codegen: clock builtin outside a clocked partition"
    })
}

/// The `der(cr)` component reference: `cr` wrapped in a `$DER` qualifier, as the
/// backend names the derivative variable (key `$DER.<cr>`).
pub(super) fn der_cref(cr: &DAE::ComponentRef) -> metamodelica::Ref<DAE::ComponentRef> {
    use DAE::ComponentRef as C;
    let identType = match cr {
        C::CREF_IDENT { identType, .. } | C::CREF_QUAL { identType, .. } => identType.clone(),
        _ => crate::Codegen::t_real(),
    };
    metamodelica::Ref::new(C::CREF_QUAL {
        ident: arcstr::literal!("$DER"),
        identType,
        subscriptLst: metamodelica::nil(),
        componentRef: metamodelica::Ref::new(cr.clone()),
    })
}

pub(crate) fn sim_cref_key(cr: &DAE::ComponentRef) -> Result<String> {
    let mut s = String::with_capacity(64);
    sim_cref_key_into(cr, &mut s)?;
    Ok(s)
}

fn sim_cref_key_into(cr: &DAE::ComponentRef, s: &mut String) -> Result<()> {
    use DAE::ComponentRef as C;
    match cr {
        C::CREF_IDENT {
            ident, subscriptLst, ..
        } => {
            s.push_str(ident);
            sim_subs_into(subscriptLst, s)?;
        }
        C::CREF_QUAL {
            ident,
            subscriptLst,
            componentRef,
            ..
        } => {
            s.push_str(ident);
            sim_subs_into(subscriptLst, s)?;
            s.push('.');
            sim_cref_key_into(componentRef, s)?;
        }
        _other => return Err("Codegen: unsupported component reference in simulation"),
    }
    Ok(())
}

/// The key of `cr` in a slot table: as spelled, or, when `contains` has no such
/// key, [`flat_sim_key`]'s.
pub(crate) fn resolve_sim_key(cr: &DAE::ComponentRef, contains: impl Fn(&str) -> bool) -> Result<String> {
    let key = sim_cref_key(cr)?;
    if contains(&key) {
        return Ok(key);
    }
    Ok(flat_sim_key(cr).filter(|k| contains(k)).unwrap_or(key))
}

pub(super) fn sim_var_key(sim: &SimCtx, cr: &DAE::ComponentRef) -> Result<String> {
    resolve_sim_key(cr, |k| sim.vars.contains_key(k))
}

/// Whether the model has a variable or constant `cr`, a scalar or an array.
pub(super) fn has_sim_var(sim: &SimCtx, cr: &DAE::ComponentRef) -> bool {
    let known = |k: &str| {
        sim.vars.contains_key(k)
            || sim.consts.contains_key(k)
            || sim.const_groups.contains(k)
            || sim.array_groups.contains_key(k)
            || sim.scatter_groups.contains_key(k)
    };
    resolve_sim_key(cr, known).is_ok_and(|key| known(&key))
}

/// NBackend names element `[1]` of the array `a[:].b.c` as `a.b.c[1]`, while an
/// equation may spell it `a[1].b.c`: the subscripts moved to the last component.
/// `None` unless an outer component has subscripts, all constant.
pub(crate) fn flat_sim_key(cr: &DAE::ComponentRef) -> Option<String> {
    use DAE::ComponentRef as C;
    let mut key = String::new();
    let mut subs = String::new();
    let mut outer_subs = false;
    let mut node = cr;
    loop {
        let (ident, subscriptLst, next) = match node {
            C::CREF_IDENT {
                ident, subscriptLst, ..
            } => (ident, subscriptLst, None),
            C::CREF_QUAL {
                ident,
                subscriptLst,
                componentRef,
                ..
            } => {
                outer_subs |= !subscriptLst.is_empty();
                (ident, subscriptLst, Some(componentRef))
            }
            _ => return None,
        };
        key.push_str(ident);
        if !push_qual_subs(subscriptLst, &mut subs) {
            return None;
        }
        match next {
            Some(n) => {
                key.push('.');
                node = n;
            }
            None => break,
        }
    }
    outer_subs.then(|| key + &subs)
}

/// [`sim_cref_key`] for the call sites with no fallback left: the decline names
/// the cref.
pub(super) fn sim_cref_key_fatal(cr: &DAE::ComponentRef) -> Result<String> {
    sim_cref_key(cr).map_err(|e| {
        let shown = openmodelica_frontend_dump::ComponentReferenceBasics::printComponentRefStr(
            &metamodelica::Ref::new(cr.clone()),
        )
        .map(|s| s.to_string())
        .unwrap_or_default();
        note_decline(|| shown);
        e
    })
}

fn sim_subs_into(subs: &List<metamodelica::Ref<DAE::Subscript>>, s: &mut String) -> Result<()> {
    for sub in &**subs {
        match &**sub {
            DAE::Subscript::INDEX { exp } => match const_index_value(exp) {
                Some(ix) => push_index(s, ix),
                None => return Err("Codegen: non-constant subscript in simulation cref"),
            },
            _ => return Err("Codegen: unsupported subscript in simulation cref"),
        }
    }
    Ok(())
}

fn push_index(s: &mut String, ix: i32) {
    let mut buf = [0u8; 13];
    let mut i = buf.len() - 1;
    buf[i] = b']';
    let mut n = ix.unsigned_abs();
    loop {
        i -= 1;
        buf[i] = b'0' + (n % 10) as u8;
        n /= 10;
        if n == 0 {
            break;
        }
    }
    if ix < 0 {
        i -= 1;
        buf[i] = b'-';
    }
    i -= 1;
    buf[i] = b'[';
    s.push_str(std::str::from_utf8(&buf[i..]).expect("ASCII digits"));
}

#[derive(Clone, Copy, PartialEq)]
pub(super) enum CrefSubs {
    None,
    ConstIndices,
    Other,
}

/// How `cr` is subscripted: [`array_ref_of`]'s dynamic element and
/// [`sim_slice_of`]'s slice need a subscript that is not a constant index, and
/// every array or slice form needs some subscript.
pub(super) fn cref_subs(cr: &DAE::ComponentRef) -> CrefSubs {
    use DAE::ComponentRef as C;
    let mut out = CrefSubs::None;
    let mut node = cr;
    loop {
        let (subscriptLst, next) = match node {
            C::CREF_IDENT { subscriptLst, .. } => (subscriptLst, None),
            C::CREF_QUAL {
                subscriptLst,
                componentRef,
                ..
            } => (subscriptLst, Some(componentRef)),
            _ => return CrefSubs::Other,
        };
        for sub in &**subscriptLst {
            match &**sub {
                DAE::Subscript::INDEX { exp } if const_index_value(exp).is_some() => out = CrefSubs::ConstIndices,
                _ => return CrefSubs::Other,
            }
        }
        match next {
            Some(n) => node = n,
            None => return out,
        }
    }
}

/// Append an intermediate component's subscripts to an array base key, spelled as
/// [`sim_cref_key`] spells them (`bodybox[1].body.R_start.T`). `false` when a
/// subscript is not a constant index, so there is no static base key.
pub(crate) fn push_qual_subs(subs: &List<metamodelica::Ref<DAE::Subscript>>, s: &mut String) -> bool {
    for sub in &**subs {
        match &**sub {
            DAE::Subscript::INDEX { exp } => match const_index_value(exp) {
                Some(ix) => push_index(s, ix),
                None => return false,
            },
            _ => return false,
        }
    }
    true
}

/// If `exp` is a constant index (`ICONST`/enum literal), its 1-based value.
/// A constant subscript outside the array's range, e.g. the `T[0]` scalarizing
/// `for i in 1:n loop ... T[i-1] ...` leaves in a branch the model never takes. C
/// emits that access too, so it lowers to the run-time error instead of failing the
/// translation. Leaves a value of the element type on the stack.
pub(super) fn emit_sim_const_index_error(ctx: &mut FnCtx, cref: &DAE::ComponentRef, _key: &str) -> Result<Option<WTy>> {
    let Some((base, subs)) = array_ref_of(cref)? else {
        return Ok(None);
    };
    let Some(group) = ctx.sim()?.array_groups.get(&base).cloned() else {
        return Ok(None);
    };
    if subs.len() != group.dims.len() {
        return Ok(None);
    }
    let outside = subs
        .iter()
        .zip(&group.dims)
        .any(|(e, d)| matches!((const_index_value(e), d.as_const()), (Some(i), Some(d)) if i < 1 || i as i64 > d));
    if !outside {
        return Ok(None);
    }
    // C addresses the element from the first one.
    if !group.heap {
        let pointer = is_pointer(ctx, group.base_off)?;
        let wty = emit_sim_array_elem_addr(ctx, &group, &subs)?;
        emit_elem_load(ctx, wty, pointer);
        return Ok(Some(wty));
    }
    crate::Codegen::lower::unsupported("a String element outside its array here")
}

/// A Jacobian column element (`x.$pDER<M>.dummyVar<M>`, also an array element
/// of one) no column equation defines: the backend kept only the elements that
/// depend on the seeds, so the rest are structurally zero, as in C's `jacCrefs`.
pub(super) fn is_jac_column_elem_key(key: &str) -> bool {
    let base = match key.strip_suffix(']').and_then(|stem| stem.rsplit_once('[')) {
        Some((base, _)) => base,
        None => key,
    };
    let Some((qual, last)) = base.rsplit_once('.') else {
        return false;
    };
    last.starts_with("dummyVar") && qual.rsplit('.').next().is_some_and(|m| m.starts_with("$pDER"))
}

/// `b[Boolean]` is indexed `false, true`, but a Boolean subscript expression
/// evaluates to 0/1. C's `daeSubscriptExp` adds the same bias.
pub(crate) const BOOL_SUB_BIAS: i32 = 1;

pub(crate) fn const_index_value(exp: &DAE::Exp) -> Option<i32> {
    match exp {
        DAE::Exp::ICONST { integer } => Some(*integer),
        DAE::Exp::ENUM_LITERAL { index, .. } => Some(*index),
        DAE::Exp::BCONST { bool } => Some(*bool as i32 + BOOL_SUB_BIAS),
        _ => None,
    }
}

/// If `cr` is `base[e1,…,en]` — subscripts on the *final* component — return
/// `(base cref key, subscript index expressions)`. Unlike [`sim_cref_key`], those
/// subscripts need not be constant; this backs the dynamic array-element path
/// (e.g. a `for`-loop iterator index). `None` for a plain scalar or a slice.
pub(crate) fn array_ref_of(cr: &DAE::ComponentRef) -> Result<Option<(String, Vec<metamodelica::Ref<DAE::Exp>>)>> {
    use DAE::ComponentRef as C;
    let mut base = String::new();
    let mut exps = Vec::new();
    let mut node = cr;
    loop {
        let (ident, subscriptLst, next) = match node {
            C::CREF_IDENT {
                ident, subscriptLst, ..
            } => (ident, subscriptLst, None),
            C::CREF_QUAL {
                ident,
                subscriptLst,
                componentRef,
                ..
            } => (ident, subscriptLst, Some(componentRef)),
            _ => return Ok(None),
        };
        base.push_str(ident);
        for sub in &**subscriptLst {
            match &**sub {
                DAE::Subscript::INDEX { exp } => exps.push(exp.clone()),
                _ => return Ok(None), // slice / whole-dim: not an element access
            }
        }
        match next {
            Some(n) => {
                base.push('.');
                node = n;
            }
            None => return Ok(if exps.is_empty() { None } else { Some((base, exps)) }),
        }
    }
}

/// `base[i1,…,ik, :, …, :]` (leading `INDEX` subscripts, then whole dims, on the
/// final component) -> `(base key, leading index exprs)`. Such a selection is a
/// contiguous row-major block. `None` for a scalar, a `SLICE`, or an `INDEX` after
/// a whole dim.
pub(super) fn sim_slice_of(cr: &DAE::ComponentRef) -> Result<Option<(String, Vec<metamodelica::Ref<DAE::Exp>>)>> {
    use DAE::ComponentRef as C;
    let mut base = String::new();
    let mut node = cr;
    loop {
        match node {
            C::CREF_IDENT {
                ident, subscriptLst, ..
            } => {
                base.push_str(ident);
                let mut leading = Vec::new();
                let mut seen_whole = false;
                for sub in &**subscriptLst {
                    match &**sub {
                        DAE::Subscript::INDEX { exp } if !seen_whole => leading.push(exp.clone()),
                        DAE::Subscript::WHOLEDIM | DAE::Subscript::WHOLE_NONEXP { .. } => seen_whole = true,
                        _ => return Ok(None),
                    }
                }
                if !seen_whole {
                    return Ok(None);
                }
                return Ok(Some((base, leading)));
            }
            C::CREF_QUAL {
                ident,
                subscriptLst,
                componentRef,
                ..
            } => {
                base.push_str(ident);
                if !push_qual_subs(subscriptLst, &mut base) {
                    return Ok(None);
                }
                base.push('.');
                node = componentRef;
            }
            _ => return Ok(None),
        }
    }
}

/// [`sim_slice_of`] for a slice indexed on *outer* components: `module[$i].x` is
/// a contiguous run inside the flattened `module.x` group, so every subscript
/// the cref carries is a leading index. `None` unless one of them is qualified.
pub(super) fn flat_sim_slice_of(cr: &DAE::ComponentRef) -> Result<Option<(String, Vec<metamodelica::Ref<DAE::Exp>>)>> {
    use DAE::ComponentRef as C;
    let mut base = String::new();
    let mut leading = Vec::new();
    let mut qualified_subs = false;
    let mut node = cr;
    loop {
        let (ident, subscriptLst, next) = match node {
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
        for sub in &**subscriptLst {
            match &**sub {
                DAE::Subscript::INDEX { exp } => leading.push(exp.clone()),
                DAE::Subscript::WHOLEDIM | DAE::Subscript::WHOLE_NONEXP { .. } if next.is_none() => {}
                _ => return Ok(None),
            }
        }
        match next {
            Some(n) => {
                base.push('.');
                node = n;
            }
            None => return Ok((qualified_subs && !leading.is_empty()).then_some((base, leading))),
        }
    }
}

/// `base[subs]` (subscripts on the final component) -> `(base key, raw subscript
/// list)`. Unlike [`sim_slice_of`], any `INDEX`/`SLICE`/whole mix.
pub(super) fn sim_array_base_subs(
    cr: &DAE::ComponentRef,
) -> Result<Option<(String, List<metamodelica::Ref<DAE::Subscript>>)>> {
    use DAE::ComponentRef as C;
    let mut base = String::new();
    let mut node = cr;
    loop {
        match node {
            C::CREF_IDENT {
                ident, subscriptLst, ..
            } => {
                base.push_str(ident);
                if subscriptLst.is_empty() {
                    return Ok(None);
                }
                return Ok(Some((base, subscriptLst.clone())));
            }
            C::CREF_QUAL {
                ident,
                subscriptLst,
                componentRef,
                ..
            } => {
                base.push_str(ident);
                if !push_qual_subs(subscriptLst, &mut base) {
                    return Ok(None);
                }
                base.push('.');
                node = componentRef;
            }
            _ => return Ok(None),
        }
    }
}

/// [`sim_array_base_subs`] over a flattened group: `module[$i].x[2:3]` selects from
/// `module.x`. `None` unless an outer component is subscripted.
pub(super) fn flat_sim_array_base_subs(
    cr: &DAE::ComponentRef,
) -> Result<Option<(String, List<metamodelica::Ref<DAE::Subscript>>)>> {
    use DAE::ComponentRef as C;
    let mut base = String::new();
    let mut subs: Vec<metamodelica::Ref<DAE::Subscript>> = Vec::new();
    let mut qualified_subs = false;
    let mut node = cr;
    loop {
        let (ident, subscriptLst, next) = match node {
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
        subs.extend((&**subscriptLst).into_iter().cloned());
        match next {
            Some(n) => {
                base.push('.');
                node = n;
            }
            None => {
                return Ok(qualified_subs.then(|| (base, subs.into_iter().collect())));
            }
        }
    }
}

pub(super) fn subs_select_array(subs: &List<metamodelica::Ref<DAE::Subscript>>, group: &ArrayGroup) -> bool {
    let rank = group.dims.len() as u32;
    (&**subs).into_iter().count() as u32 <= rank && !is_scalar_index(subs, rank)
}
