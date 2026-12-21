//! Entwined for-equations.

use super::prelude::*;

/// The first and last iteration of a resizable entwined call at runtime.
pub(crate) fn entwined_range(
    eq: &Ref<Eq>,
    i0: i32,
    start_shift: i32,
    stop_shift: i32,
    ctx: &Context,
    pre: &mut W,
    d: &mut Decls,
) -> Result<String> {
    if let Eq::SES_RESIZABLE_ASSIGN { iters, .. } = &**eq
        && let Some([SimIterator::SIM_ITERATOR_RANGE { start, stop, .. }]) = elems(iters)
    {
        let start = dae_exp(start, ctx, pre, d)?;
        let stop = dae_exp(stop, ctx, pre, d)?;
        Ok(cat!(
            "const modelica_integer s_",
            i0,
            " = ",
            &start,
            ", e_",
            i0,
            " = ",
            &stop,
            ", lo_",
            i0,
            " = s_",
            i0,
            " + ",
            start_shift,
            ", hi_",
            i0,
            " = e_",
            i0,
            " - ",
            stop_shift,
            ";"
        ))
    } else {
        Ok(cat!("/* call ", i0, " is scalar */"))
    }
}

/// Widens the periods k_lo:k_hi to every iteration of call c, the calls check their bounds.
pub(crate) fn entwined_periods(w: &mut W, c: i32, offset: i32, direction: i32) -> Result<()> {
    wr!(w;
        "if(lo_", c, " <= hi_", c, ") {\n",
        in 2 {
            "modelica_integer a_ = (lo_", c, " - (", offset, "))/(", direction, "), b_ = (hi_", c, " - (", offset,
            "))/(", direction, ");\n"
            "if(a_ > b_) { modelica_integer t_ = a_; a_ = b_; b_ = t_; }\n"
            "a_--; b_++;\n"
            "if(k_lo > k_hi) { k_lo = a_; k_hi = b_; }\n"
            "else { if(a_ < k_lo) k_lo = a_; if(b_ > k_hi) k_hi = b_; }\n"
        },
        "}"
    );
    Ok(())
}

/// Calls entry r of the period for period k_ if the iteration exists, with the scalar calls
/// anchored to it.
pub(crate) fn entwined_resizable_call(
    w: &mut W,
    eq: &Ref<Eq>,
    c: i32,
    r: i32,
    offset: i32,
    entw: &Ref<Eq>,
    ctx: &Context,
    d: &mut Decls,
) -> Result<()> {
    if let Eq::SES_ENTWINED_ASSIGN {
        scalar_calls,
        single_calls,
        scalar_entries,
        scalar_positions,
        scalar_after,
        direction,
        ..
    } = &**entw
    {
        if let Eq::SES_RESIZABLE_ASSIGN { call_index, .. } = &**eq {
            let jac = if let Context::JACOBIAN_CONTEXT { .. } = ctx {
                ", jacobian"
            } else {
                ""
            };
            let sub_name = if let Context::JACOBIAN_CONTEXT { name, .. } = ctx {
                cat!("jac_", name, "_")
            } else {
                String::new()
            };
            let single_calls: Vec<_> = single_calls.iter().collect();
            let scalars = || {
                scalar_calls
                    .iter()
                    .zip(scalar_entries.iter())
                    .zip(scalar_positions.iter())
                    .zip(scalar_after.iter())
            };
            let before = text(|w| {
                w.try_lines(scalars(), |w, (((call, entry), pos), after)| {
                    entwined_anchored_call(
                        w,
                        &single_calls[*call as usize],
                        c,
                        r,
                        *entry,
                        *pos,
                        *after,
                        false,
                        ctx,
                        d,
                    )
                })
            })?;
            let after = text(|w| {
                w.try_lines(scalars(), |w, (((call, entry), pos), after)| {
                    entwined_anchored_call(
                        w,
                        &single_calls[*call as usize],
                        c,
                        r,
                        *entry,
                        *pos,
                        *after,
                        true,
                        ctx,
                        d,
                    )
                })
            })?;
            wr!(w;
                "i_ = ", *direction, "*k_ + (", offset, ");\n"
                "if(i_ >= lo_", c, " && i_ <= hi_", c, ") {\n",
                in 2 {
                    &before, SNL,
                    "genericCall_", &sub_name, *call_index, "(data, threadData", jac, ", equationIndexes, i_);\n",
                    &after, SNL
                },
                "}"
            );
        } else {
            wr!(w; error("entwinedResizableCall: unhandled equation type")?);
        }
    } else {
        wr!(w; error("entwinedResizableCall: unhandled equation type")?);
    }
    Ok(())
}

/// A scalar call of an entwined equation if it is anchored before or after entry r for the
/// current iteration.
pub(crate) fn entwined_anchored_call(
    w: &mut W,
    eq: &Ref<Eq>,
    c: i32,
    r: i32,
    entry: i32,
    position: i32,
    after: bool,
    want_after: bool,
    ctx: &Context,
    d: &mut Decls,
) -> Result<()> {
    if entry == r {
        let value = if position < 0 {
            cat!("e_", c, " + (", position + 1, ")")
        } else {
            cat!("s_", c, " + ", position)
        };
        let call = txt!(
            "if(i_ == ", &value, ") {\n",
            in 2 { @entwined_scalar_call(eq, ctx, d), SNL },
            "}"
        );
        if after {
            if want_after {
                wr!(w; &call);
            }
        } else {
            if !want_after {
                wr!(w; &call);
            }
        }
    }
    Ok(())
}

pub(crate) fn entwined_scalar_call(w: &mut W, eq: &Ref<Eq>, ctx: &Context, d: &mut Decls) -> Result<()> {
    match &**eq {
        Eq::SES_SIMPLE_ASSIGN { .. } => equation_simple_assign(w, eq, ctx, d),
        Eq::SES_ARRAY_CALL_ASSIGN { .. } => equation_array_call_assign(w, eq, ctx, d),
        Eq::SES_ALGORITHM { .. } => equation_algorithm(w, eq, ctx, d),
        Eq::SES_WHEN { .. } => equation_when(w, eq, ctx, d),
        _ => {
            wr!(w; error("entwinedScalarCall: unhandled equation type")?);
            Ok(())
        }
    }
}

pub(crate) fn entwined_single_call_indices(eq: &Ref<Eq>) -> Result<String> {
    if let Eq::SES_GENERIC_ASSIGN {
        scal_indices,
        call_index,
        ..
    } = &**eq
    {
        let idx_len = scal_indices.len();
        Ok(cat!(
            "const int idx_lst_",
            *call_index,
            "[",
            idx_len,
            "] = {",
            join(scal_indices.iter(), ", ", |idx| Ok(istr(*idx)))?,
            "};"
        ))
    } else {
        Ok(String::new())
    }
}

pub(crate) fn entwined_single_call(w: &mut W, eq: &Ref<Eq>, i0: i32, ctx: &Context, d: &mut Decls) -> Result<()> {
    match &**eq {
        Eq::SES_GENERIC_ASSIGN { call_index, .. } => {
            let jac = if let Context::JACOBIAN_CONTEXT { .. } = ctx {
                ", jacobian"
            } else {
                ""
            };
            let sub_name = if let Context::JACOBIAN_CONTEXT { name, .. } = ctx {
                cat!("jac_", name, "_")
            } else {
                String::new()
            };
            wr!(w;
                in 2 {
                    "case ", i0, ":\n",
                    in 2 {
                        "genericCall_", &sub_name, *call_index, "(data, threadData", jac,
                        ", equationIndexes, idx_lst_", *call_index, "[call_indices[", i0, "]]);\n"
                        "call_indices[", i0, "]++;\n"
                        "break;"
                    }
                }
            );
        }
        Eq::SES_SIMPLE_ASSIGN { .. } => {
            wr!(w;
                in 2 {
                    "case ", i0, ":\n",
                    in 2 {
                        @equation_simple_assign(eq, ctx, d), SNL,
                        "break;"
                    }
                }
            );
        }
        Eq::SES_ARRAY_CALL_ASSIGN { .. } => {
            wr!(w;
                in 2 {
                    "case ", i0, ":\n",
                    in 2 {
                        @equation_array_call_assign(eq, ctx, d), SNL,
                        "break;"
                    }
                }
            );
        }
        Eq::SES_ALGORITHM { .. } => {
            wr!(w;
                in 2 {
                    "case ", i0, ":\n",
                    in 2 {
                        @equation_algorithm(eq, ctx, d), SNL,
                        "break;"
                    }
                }
            );
        }
        Eq::SES_WHEN { .. } => {
            wr!(w;
                in 2 {
                    "case ", i0, ":\n",
                    in 2 {
                        @equation_when(eq, ctx, d), SNL,
                        "break;"
                    }
                }
            );
        }
        _ => {
            wr!(w; error("entwinedSingleCall: unhandled equation type")?);
        }
    }
    Ok(())
}
