//! Zero crossings, relations, `sample()` and clock collection.

use super::*;

/// A math-event builtin's discretizing test (what `mathEventsValuePre` compares).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum MathEventKind {
    /// `integer`/`floor`: `floor`.
    Floor,
    /// `ceil`: `ceil`.
    Ceil,
    /// `div`: `trunc(a/b)`.
    Div,
    /// `mod`: `floor(a/b)`.
    Mod,
}

/// Classify a builtin call as a math event by name and arity. `FindZeroCrossings`
/// appends the `mathEventsValuePre` index to event-context calls
/// (`integer(x)`→`integer(x,idx)`), so the extra argument marks the held form.
pub(crate) fn math_event_kind(name: &str, nargs: usize) -> Option<MathEventKind> {
    match (name, nargs) {
        ("integer", 2) | ("floor", 2) => Some(MathEventKind::Floor),
        ("ceil", 2) => Some(MathEventKind::Ceil),
        ("div", 3) => Some(MathEventKind::Div),
        ("mod", 3) => Some(MathEventKind::Mod),
        _ => None,
    }
}

/// [`expand_iter_crossing`], with the iterator also replaced in the index
/// offset of each relation, as the C data layout needs it.
pub(super) fn expand_iter_crossing_c(
    relation: &metamodelica::Ref<DAE::Exp>,
    iters: &Option<List<openmodelica_backend_types::BackendDAE::SimIterator>>,
) -> Result<Vec<metamodelica::Ref<DAE::Exp>>> {
    expand_crossing(relation, iters, true)
}

fn expand_crossing(
    relation: &metamodelica::Ref<DAE::Exp>,
    iters: &Option<List<openmodelica_backend_types::BackendDAE::SimIterator>>,
    relation_index: bool,
) -> Result<Vec<metamodelica::Ref<DAE::Exp>>> {
    let Some(iters) = iters else {
        return Ok(vec![relation.clone()]);
    };
    let mut out = vec![relation.clone()];
    for iter in lst(iters) {
        let (name, values, sub_iters) = iterator_bindings(iter)?;
        let mut next = Vec::with_capacity(out.len() * values.len());
        for (pos, value) in values.iter().enumerate() {
            for e in &out {
                let mut e = subst_iterator_in(e, &name, value, relation_index)?;
                for (sub_name, table) in &sub_iters {
                    let v = table.get(pos).ok_or("Codegen: dependent iterator range is too short")?;
                    e = subst_iterator_in(&e, sub_name, v, relation_index)?;
                }
                next.push(e);
            }
        }
        out = next;
    }
    Ok(out)
}

/// An iterator's name and per-iteration value, and the same for its dependents.
type IteratorBindings = (
    String,
    Vec<metamodelica::Ref<DAE::Exp>>,
    Vec<(String, Vec<metamodelica::Ref<DAE::Exp>>)>,
);

pub(super) fn iterator_bindings(
    iter: &openmodelica_backend_types::BackendDAE::SimIterator,
) -> Result<IteratorBindings> {
    use openmodelica_backend_types::BackendDAE::SimIterator as S;
    let iconst = |v: i32| metamodelica::Ref::new(DAE::Exp::ICONST { integer: v });
    let (name, sub_iter, values) = match iter {
        S::SIM_ITERATOR_RANGE {
            name,
            start,
            step,
            non_resizable_size,
            sub_iter,
            ..
        } => {
            let (Some(start), Some(step)) = (const_int_exp(start), const_int_exp(step)) else {
                return Err("Codegen: for-loop crossing over a non-constant range");
            };
            let values = (0..*non_resizable_size).map(|k| iconst(start + k * step)).collect();
            (name, sub_iter, values)
        }
        S::SIM_ITERATOR_LIST {
            name,
            lst: values,
            sub_iter,
            ..
        } => (name, sub_iter, (&**values).into_iter().map(|v| iconst(*v)).collect()),
    };
    let mut subs = Vec::new();
    for (sub_name, table) in &**sub_iter {
        subs.push((cref_display(sub_name)?, table.borrow().clone()));
    }
    Ok((cref_display(name)?, values, subs))
}

/// The number of iterations, or `None` if the range is not constant.
pub(super) fn iterator_size(iter: &openmodelica_backend_types::BackendDAE::SimIterator) -> Option<u32> {
    use openmodelica_backend_types::BackendDAE::SimIterator as S;
    let size = match iter {
        S::SIM_ITERATOR_RANGE {
            start,
            step,
            non_resizable_size,
            ..
        } => {
            const_int_exp(start)?;
            const_int_exp(step)?;
            *non_resizable_size
        }
        S::SIM_ITERATOR_LIST { size, .. } => *size,
    };
    u32::try_from(size).ok()
}

pub(super) fn const_int_exp(e: &DAE::Exp) -> Option<i32> {
    match e {
        DAE::Exp::ICONST { integer } => Some(*integer),
        _ => None,
    }
}

/// Replace the bare iterator `name`, including inside cref subscripts.
pub(super) fn subst_iterator(
    exp: &metamodelica::Ref<DAE::Exp>,
    name: &str,
    value: &metamodelica::Ref<DAE::Exp>,
) -> Result<metamodelica::Ref<DAE::Exp>> {
    subst_iterator_in(exp, name, value, false)
}

fn subst_iterator_in(
    exp: &metamodelica::Ref<DAE::Exp>,
    name: &str,
    value: &metamodelica::Ref<DAE::Exp>,
    relation_index: bool,
) -> Result<metamodelica::Ref<DAE::Exp>> {
    let name = name.to_string();
    let value = value.clone();
    fn is_name(e: &DAE::Exp, name: &str) -> bool {
        matches!(e, DAE::Exp::CREF { componentRef, .. } if matches!(&**componentRef,
            DAE::ComponentRef::CREF_IDENT { ident, subscriptLst, .. } if subscriptLst.is_empty() && ident.as_str() == name))
    }
    let replace = move |e: metamodelica::Ref<DAE::Exp>, acc: i32| -> Result<(metamodelica::Ref<DAE::Exp>, i32)> {
        // The iterator of a relation's index offset (`daeExpRelationSim`).
        if let DAE::Exp::RELATION {
            exp1,
            operator,
            exp2,
            index,
            optionExpisASUB: Some((iterator, i, j)),
        } = &*e
            && relation_index
            && is_name(iterator, &name)
        {
            return Ok((
                metamodelica::Ref::new(DAE::Exp::RELATION {
                    exp1: exp1.clone(),
                    operator: operator.clone(),
                    exp2: exp2.clone(),
                    index: *index,
                    optionExpisASUB: Some((value.clone(), *i, *j)),
                }),
                acc,
            ));
        }
        if let DAE::Exp::CREF { componentRef, .. } = &*e {
            if let DAE::ComponentRef::CREF_IDENT {
                ident, subscriptLst, ..
            } = &**componentRef
            {
                if subscriptLst.is_empty() && ident.as_str() == name {
                    return Ok((value.clone(), acc));
                }
            }
        }
        Ok((e, acc))
    };
    openmodelica_frontend_base::Expression::traverseExpBottomUp(exp.clone(), &replace, 0).map(|(e, _)| e)
}

/// The number of the model's `SAMPLE_TIME_EVENT`s. For-loop samples (with an
/// `iter`) expand to several runtime samples and are not handled.
pub(super) fn count_samples(time_events: &List<openmodelica_backend_types::BackendDAE::TimeEvent>) -> Result<u32> {
    use openmodelica_backend_types::BackendDAE::TimeEvent as TE;
    let mut n = 0;
    for te in lst(time_events) {
        if let TE::SAMPLE_TIME_EVENT { iter, .. } = te {
            if iter.is_some() {
                return Err("Codegen: for-loop `sample` (iterator) not yet supported");
            }
            n += 1;
        }
    }
    Ok(n)
}
