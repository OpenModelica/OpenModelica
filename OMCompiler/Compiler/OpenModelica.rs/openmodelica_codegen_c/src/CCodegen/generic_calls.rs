//! Functions of for-equations.

use super::prelude::*;

pub(crate) fn generic_call_bodies(w: &mut W, generic_calls: &List<SimGenericCall>, ctx: &Context) -> Result<()> {
    let jac = if let Context::JACOBIAN_CONTEXT { .. } = ctx {
        ", JACOBIAN *jacobian"
    } else {
        ""
    };
    let sub_name = if let Context::JACOBIAN_CONTEXT { name, .. } = ctx {
        cat!("jac_", name, "_")
    } else {
        String::new()
    };
    w.try_iter(generic_calls.iter(), "\n\n", |w, call| {
        let comment = U::simGenericCallString(call)?;
        let comment = U::escape_c_comments(&comment);
        let mut pre = W::buffer();
        let mut l = Locals::default();
        match call {
            SimGenericCall::SINGLE_GENERIC_CALL {
                lhs,
                rhs,
                resizable,
                iters,
                index,
            } => {
                let body = text(|w| generic_call_lhs_rhs(w, lhs, rhs, ctx, &mut pre, &mut l.d()))?;
                let iter = if *resizable {
                    text(|w| {
                        w.try_lines(iters.iter(), |w, iter| {
                            resizable_iterator(w, iter, ctx, &mut pre, &mut l.d(), "")
                        })
                    })?
                } else {
                    text(|w| {
                        w.try_lines(iters.iter(), |w, iter| {
                            generic_iterator(w, iter, ctx, &mut pre, &mut l.d(), "")
                        })
                    })?
                };
                let idx: Str = if *resizable {
                    text(|w| {
                        w.try_iter_empty(iters.iter(), ", ", |w, it| {
                            wr!(w; "modelica_integer ", for_iterator_name(it, &mut pre, &mut l.d(), "")?);
                            Ok(())
                        })
                    })?
                    .into_string()
                    .into()
                } else {
                    "int idx".into()
                };
                let idx_copy = if *resizable { "" } else { "int tmp = idx;" };
                wr!(w;
                    "/*\n",
                    &comment, SNL,
                    "*/\n",
                    &l.aux, SNL,
                    "void genericCall_", &sub_name, *index, "(DATA *data, threadData_t *threadData", jac,
                    ", const int equationIndexes[2], ", &idx, ")\n"
                    "{\n"
                );
                w.try_indent(2, |w| {
                    if let E::CREF { componentRef: cr, .. } = &**lhs {
                        wr!(w;
                            when (CR::isStartCref(cr)) {
                                "if (data->simulationInfo->skipStartEquations) return;"
                            }
                        );
                    }
                    wr!(w;
                        SNL,
                        idx_copy, SNL,
                        &l.vars, SNL,
                        &iter, SNL,
                        &pre, SNL,
                        &body, ";\n"
                        "_return: OMC_LABEL_UNUSED ;\n",
                        &l.frees, SNL
                    );
                    Ok(())
                })?;
                w.lit("}");
            }
            SimGenericCall::IF_GENERIC_CALL {
                resizable,
                iters,
                branches,
                index,
            }
            | SimGenericCall::WHEN_GENERIC_CALL {
                resizable,
                iters,
                branches,
                index,
            } => {
                let iter = if *resizable {
                    text(|w| {
                        w.try_lines(iters.iter(), |w, iter| {
                            resizable_iterator(w, iter, ctx, &mut pre, &mut l.d(), "")
                        })
                    })?
                } else {
                    text(|w| {
                        w.try_lines(iters.iter(), |w, iter| {
                            generic_iterator(w, iter, ctx, &mut pre, &mut l.d(), "")
                        })
                    })?
                };
                let branches = text(|w| {
                    w.try_iter(branches.iter(), " else ", |w, branch| {
                        generic_branch(w, branch, ctx, &mut pre, &mut l.d())
                    })
                })?;
                let idx: Str = if *resizable {
                    text(|w| {
                        w.try_iter_empty(iters.iter(), ", ", |w, it| {
                            wr!(w; "modelica_integer ", for_iterator_name(it, &mut pre, &mut l.d(), "")?);
                            Ok(())
                        })
                    })?
                    .into_string()
                    .into()
                } else {
                    "int idx".into()
                };
                let idx_copy = if *resizable { "" } else { "int tmp = idx;" };
                wr!(w;
                    "/*\n",
                    &comment, SNL,
                    "*/\n",
                    &l.aux, SNL,
                    "void genericCall_", &sub_name, *index, "(DATA *data, threadData_t *threadData", jac,
                    ", const int equationIndexes[2], ", &idx, ")\n"
                    "{\n",
                    in 2 {
                        idx_copy, SNL,
                        &l.vars, SNL,
                        &iter, SNL,
                        &pre, SNL,
                        &branches, SNL,
                        "_return: OMC_LABEL_UNUSED ;\n",
                        &l.frees, SNL
                    },
                    "}"
                );
            }
        }
        Ok(())
    })
}

pub(crate) fn generic_call_lhs_rhs(
    w: &mut W,
    lhs: &Ref<E>,
    rhs: &Ref<E>,
    ctx: &Context,
    pre: &mut W,
    d: &mut Decls,
) -> Result<()> {
    match &**lhs {
        E::CREF { componentRef: cr, ty } if let T::T_ARRAY { .. } = &**ty => {
            let rhs = dae_exp(rhs, ctx, pre, d)?;
            let start = if CR::isStartCref(cr) {
                text(|w| {
                    alg_stmt_assign_arr_with_rhs_exp_str(
                        w,
                        &Expression::makeCrefExp(CR::popCref(cr.clone()), CR::crefTypeFull(cr)?)?,
                        &rhs,
                        ctx,
                        pre,
                        d,
                    )
                })?
            } else {
                W::buffer()
            };
            if CR::isStartCref(cr) {
                wr!(pre; start_array_ensure_size(cr)?, NL);
            }
            wr!(w; @alg_stmt_assign_arr_with_rhs_exp_str(lhs, &rhs, ctx, pre, d), SNL, &start);
        }
        E::CREF { componentRef: cr, .. } => {
            let lhs = dae_exp(lhs, ctx, pre, d)?;
            let rhs2 = dae_exp(rhs, ctx, pre, d)?;
            let start = if CR::isStartCref(cr) {
                text(|w| {
                    generic_call_lhs_rhs(
                        w,
                        &Expression::makeCrefExp(CR::popCref(cr.clone()), CR::crefTypeFull(cr)?)?,
                        rhs,
                        ctx,
                        pre,
                        d,
                    )
                })?
            } else {
                W::buffer()
            };
            wr!(w; &lhs, " = ", &rhs2, ";\n", &start);
        }
        _ => {
            let lhs = dae_exp(lhs, ctx, pre, d)?;
            let rhs = dae_exp(rhs, ctx, pre, d)?;
            wr!(w; &lhs, " = ", &rhs, ";");
        }
    }
    Ok(())
}

pub(crate) fn generic_branch(
    w: &mut W,
    branch: &SimCode::SimBranch,
    ctx: &Context,
    pre: &mut W,
    d: &mut Decls,
) -> Result<()> {
    match branch {
        SimCode::SimBranch::SIM_BRANCH { condition, body } => {
            let condition = if let Some(cond) = condition {
                cat!("if(", dae_exp(cond, ctx, pre, d)?, ")")
            } else {
                String::new()
            };
            let body = text(|w| {
                w.try_lines(body.iter(), |w, (lhs, rhs)| {
                    let mut body_pre = W::buffer();
                    let lhs = dae_exp(lhs, ctx, &mut body_pre, d)?;
                    let rhs = dae_exp(rhs, ctx, &mut body_pre, d)?;
                    wr!(w; &body_pre, SNL, &lhs, " = ", &rhs, ";");
                    Ok(())
                })
            })?;
            wr!(w;
                &condition, "{\n",
                in 2 { &body, SNL },
                "}"
            );
        }
        SimCode::SimBranch::SIM_BRANCH_STMT { condition, body } => {
            let condition = if let Some(cond) = condition {
                cat!("if(", dae_exp(cond, ctx, pre, d)?, ")")
            } else {
                String::new()
            };
            let body = text(|w| w.try_lines(body.iter(), |w, stmt| alg_statement(w, stmt, ctx, d)))?;
            wr!(w;
                &condition, "{\n",
                in 2 { &body, SNL },
                "}"
            );
        }
    }
    Ok(())
}

pub(crate) fn generic_iterator(
    w: &mut W,
    iter: &SimIterator,
    ctx: &Context,
    pre: &mut W,
    d: &mut Decls,
    sub: &str,
) -> Result<()> {
    match iter {
        SimIterator::SIM_ITERATOR_RANGE {
            name,
            start,
            step,
            size,
            sub_iter,
            ..
        } => {
            let iter = context_cref(name, &SimCodeFunction::contextOther(), pre, d, sub)?;
            let start = dae_exp(start, ctx, pre, d)?;
            let step = dae_exp(step, ctx, pre, d)?;
            let size = dae_exp(size, ctx, pre, d)?;
            let sub_iter = text(|w| {
                w.try_lines(sub_iter.iter(), |w, sub_i| {
                    sub_iterator(w, sub_i, &iter, ctx, pre, d, sub)
                })
            })?;
            wr!(w;
                "int ", &iter, "_loc = tmp % (", &size, ");\n"
                "int ", &iter, " = (", &step, ") * ", &iter, "_loc + (", &start, ");\n"
                "tmp /= (", &size, ");\n",
                &sub_iter
            );
        }
        SimIterator::SIM_ITERATOR_LIST {
            name,
            sub_iter,
            lst,
            size,
        } => {
            let iter = context_cref(name, &SimCodeFunction::contextOther(), pre, d, sub)?;
            let sub_iter = text(|w| {
                w.try_lines(sub_iter.iter(), |w, sub_i| {
                    sub_iterator(w, sub_i, &iter, ctx, pre, d, sub)
                })
            })?;
            let arr = join(lst.iter(), ", ", |elem| Ok(istr(*elem)))?;
            wr!(w;
                "static const int ", &iter, "_lst[", *size, "] = {", &arr, "};\n"
                "int ", &iter, "_loc = tmp % ", *size, ";\n"
                "int ", &iter, " = ", &iter, "_lst[", &iter, "_loc];\n"
                "tmp /= ", *size, ";\n",
                &sub_iter
            );
        }
    }
    Ok(())
}

pub(crate) fn resizable_iterator(
    w: &mut W,
    iter: &SimIterator,
    ctx: &Context,
    pre: &mut W,
    d: &mut Decls,
    sub: &str,
) -> Result<()> {
    match iter {
        SimIterator::SIM_ITERATOR_RANGE { name, sub_iter, .. }
        | SimIterator::SIM_ITERATOR_LIST { name, sub_iter, .. } => {
            let iter = context_cref(name, &SimCodeFunction::contextOther(), pre, d, sub)?;
            let sub_iter = text(|w| {
                w.try_lines(sub_iter.iter(), |w, sub_i| {
                    sub_iterator(w, sub_i, &iter, ctx, pre, d, sub)
                })
            })?;
            wr!(w; &sub_iter);
        }
    }
    Ok(())
}

pub(crate) fn for_iterator(
    w: &mut W,
    iter: &SimIterator,
    ctx: &Context,
    pre: &mut W,
    d: &mut Decls,
    sub: &str,
) -> Result<()> {
    match iter {
        SimIterator::SIM_ITERATOR_RANGE {
            name,
            start,
            step,
            stop,
            sub_iter,
            ..
        } => {
            let iter = context_cref(name, &SimCodeFunction::contextOther(), pre, d, sub)?;
            let start = dae_exp(start, ctx, pre, d)?;
            let step = dae_exp(step, ctx, pre, d)?;
            let stop = dae_exp(stop, ctx, pre, d)?;
            let sub_iter_decls =
                text(|w| w.try_lines(sub_iter.iter(), |w, si| sub_iterator(w, si, &iter, ctx, pre, d, sub)))?;
            wr!(w;
                "for(modelica_integer ", &iter, "=", &start, "; (", &step, ") > 0 ? ", &iter, " <= (", &stop,
                ") : ", &iter, " >= (", &stop, "); ", &iter, "+=", &step, "){\n",
                when (!sub_iter_decls.is_empty()) { &sub_iter_decls }
            );
        }
        SimIterator::SIM_ITERATOR_LIST {
            name,
            lst,
            sub_iter,
            size,
        } => {
            let iter = context_cref(name, &SimCodeFunction::contextOther(), pre, d, sub)?;
            let arr = join(lst.iter(), ", ", |elem| Ok(istr(*elem)))?;
            let sub_iter_decls = text(|w| {
                w.try_lines(sub_iter.iter(), |w, si| {
                    sub_iterator(w, si, &cat!(&iter, "_+1"), ctx, pre, d, sub)
                })
            })?;
            wr!(w;
                "static const int ", &iter, "_lst[", *size, "] = {", &arr, "};\n"
                "for(int ", &iter, "_=0; ", &iter, "_<", *size, "; ", &iter, "_++){\n",
                in 2 { "modelica_integer ", &iter, " = ", &iter, "_lst[", &iter, "_];\n" },
                when (!sub_iter_decls.is_empty()) { &sub_iter_decls }
            );
        }
    }
    Ok(())
}

/// The heads of nested for-loops, empty without iterators.
pub(crate) fn for_iterators_head(
    w: &mut W,
    iter: &Option<List<SimIterator>>,
    ctx: &Context,
    pre: &mut W,
    d: &mut Decls,
    sub: &str,
) -> Result<()> {
    if let Some(iters) = iter {
        w.try_iter_empty(iters.iter(), "\n", |w, it| for_iterator(w, it, ctx, pre, d, sub))?;
    }
    Ok(())
}

/// The closing braces of nested for-loops, empty without iterators.
pub(crate) fn for_iterators_tail(w: &mut W, iter: &Option<List<SimIterator>>) -> Result<()> {
    if let Some(iters) = iter {
        w.try_iter_empty(iters.iter(), "\n", |w, _| {
            w.lit("}");
            Ok(())
        })?;
    }
    Ok(())
}

/// The flattened index of the current iteration of nested for-loops.
pub(crate) fn for_iterators_flat_index(
    iters: &List<SimIterator>,
    ctx: &Context,
    pre: &mut W,
    d: &mut Decls,
    sub: &str,
) -> Result<String> {
    Ok(cat!(
        join(iters.iter(), "", |it| for_iterator_body(it, ctx, pre, d, sub))?,
        "0",
        join(iters.iter(), "", |_| Ok(")"))?
    ))
}

pub(crate) fn for_iterator_body(
    iter: &SimIterator,
    ctx: &Context,
    pre: &mut W,
    d: &mut Decls,
    sub: &str,
) -> Result<String> {
    match iter {
        SimIterator::SIM_ITERATOR_RANGE {
            name,
            start,
            step,
            size,
            ..
        } => {
            let iter = context_cref(name, &SimCodeFunction::contextOther(), pre, d, sub)?;
            let start = dae_exp(start, ctx, pre, d)?;
            let step = dae_exp(step, ctx, pre, d)?;
            let size = dae_exp(size, ctx, pre, d)?;
            Ok(cat!("(", &iter, "-(", &start, "))/(", &step, ")+(", &size, ")*("))
        }
        SimIterator::SIM_ITERATOR_LIST { name, size, .. } => Ok(cat!(
            context_cref(name, &SimCodeFunction::contextOther(), pre, d, sub)?,
            "_+",
            *size,
            "*("
        )),
    }
}

pub(crate) fn for_iterator_name(iter: &SimIterator, pre: &mut W, d: &mut Decls, sub: &str) -> Result<Str> {
    match iter {
        SimIterator::SIM_ITERATOR_RANGE { name, .. } | SimIterator::SIM_ITERATOR_LIST { name, .. } => {
            context_cref(name, &SimCodeFunction::contextOther(), pre, d, sub)
        }
    }
}

pub(crate) fn generic_call_headers(w: &mut W, generic_calls: &List<SimGenericCall>, ctx: &Context) -> Result<()> {
    let jac = if let Context::JACOBIAN_CONTEXT { .. } = ctx {
        ", JACOBIAN *jacobian"
    } else {
        ""
    };
    let sub_name = if let Context::JACOBIAN_CONTEXT { name, .. } = ctx {
        cat!("jac_", name, "_")
    } else {
        String::new()
    };
    w.try_iter(generic_calls.iter(), "\n\n", |w, call| {
        match call {
            SimGenericCall::SINGLE_GENERIC_CALL {
                resizable,
                iters,
                index,
                ..
            } => {
                let mut pre = W::buffer();
                let mut l = Locals::default();
                let idx: Str = if *resizable {
                    text(|w| {
                        w.try_iter_empty(iters.iter(), ", ", |w, it| {
                            wr!(w; "modelica_integer ", for_iterator_name(it, &mut pre, &mut l.d(), "")?);
                            Ok(())
                        })
                    })?
                    .into_string()
                    .into()
                } else {
                    "int idx".into()
                };
                wr!(w;
                    "void genericCall_", &sub_name, *index, "(DATA *data, threadData_t *threadData", jac,
                    ", const int equationIndexes[2], ", &idx, ");"
                );
            }
            SimGenericCall::IF_GENERIC_CALL {
                resizable,
                iters,
                index,
                ..
            } => {
                let mut pre = W::buffer();
                let mut l2 = Locals::default();
                let idx: Str = if *resizable {
                    text(|w| {
                        w.try_iter_empty(iters.iter(), ", ", |w, it| {
                            wr!(w; "modelica_integer ", for_iterator_name(it, &mut pre, &mut l2.d(), "")?);
                            Ok(())
                        })
                    })?
                    .into_string()
                    .into()
                } else {
                    "int idx".into()
                };
                wr!(w;
                    "void genericCall_", &sub_name, *index, "(DATA *data, threadData_t *threadData", jac,
                    ", const int equationIndexes[2], ", &idx, ");"
                );
            }
            SimGenericCall::WHEN_GENERIC_CALL {
                resizable,
                iters,
                index,
                ..
            } => {
                let mut pre = W::buffer();
                let mut l3 = Locals::default();
                let idx: Str = if *resizable {
                    text(|w| {
                        w.try_iter_empty(iters.iter(), ", ", |w, it| {
                            wr!(w; "modelica_integer ", for_iterator_name(it, &mut pre, &mut l3.d(), "")?);
                            Ok(())
                        })
                    })?
                    .into_string()
                    .into()
                } else {
                    "int idx".into()
                };
                wr!(w;
                    "void genericCall_", &sub_name, *index, "(DATA *data, threadData_t *threadData", jac,
                    ", const int equationIndexes[2], ", &idx, ");"
                );
            }
        }
        Ok(())
    })
}
