//! Sparsity patterns with sizes that are only known at runtime.

use super::prelude::*;

/// Number of rows of a resizable Jacobian. numberOfResultVars counts a dimension that is only
/// known at runtime as 1, then the rows are the elements of the variables the sparsity rows are
/// solved for.
pub(crate) fn resizable_jacobian_rows(
    w: &mut W,
    columns: &List<Ref<SimCode::JacobianColumn>>,
    sparsity: &SimCode::Sparsity,
    ctx: &Context,
) -> Result<()> {
    let n_rows = text(|w| {
        w.try_lines(columns.iter(), |w, it| {
            wr!(w; it.numberOfResultVars);
            Ok(())
        })
    })?;
    if let SimCode::Sparsity::SPARSITY { resizable: true, .. } = sparsity {
        if let Context::JACOBIAN_CONTEXT {
            jacHT: jacHT @ Some(_), ..
        } = ctx
        {
            let jacobian_result_vars = U::jacobianResultVars(sparsity.clone(), jacHT.clone());
            if U::hasSymbolicDims(&jacobian_result_vars)? {
                wr!(w; num_scalar_elems_exp(&jacobian_result_vars)?);
            } else {
                wr!(w; &n_rows);
            }
        } else {
            wr!(w; &n_rows);
        }
    } else {
        wr!(w; &n_rows);
    }
    Ok(())
}

/// Number of scalar elements of the SimVars. A C expression of the structural parameters if a
/// dimension is only known at runtime (resizable arrays), where the parameters can still be
/// changed with -override before the simulation.
pub(crate) fn num_scalar_elems_exp(vars: &List<Ref<SimVar>>) -> Result<String> {
    if U::hasSymbolicDims(vars)? {
        let mut pre = W::buffer();
        let mut l = Locals::default();
        let terms = join(vars.iter(), " + ", |v| {
            Ok(num_scalar_elems_var_exp(v, &mut pre, &mut l.d())?.into_owned())
        })?;
        Ok(cat!("((size_t)(", &terms, "))"))
    } else {
        Ok(istr(U::numScalarElems(vars)?))
    }
}

/// Number of scalar elements of a SimVar as a C expression.
pub(crate) fn num_scalar_elems_var_exp(var: &Ref<SimVar>, pre: &mut W, d: &mut Decls) -> Result<Str> {
    if let T::T_ARRAY { dims, .. } = &*var.type_ {
        Ok(text(|w| {
            w.lit("(");
            w.try_iter(dims.iter(), " * ", |w, d_| {
                wr!(w; "(", dimension(d_, &SimCodeFunction::contextOther(), pre, d)?, ")");
                Ok(())
            })?;
            w.lit(")");
            Ok(())
        })?
        .into_string()
        .into())
    } else {
        Ok("1".into())
    }
}

/// The sparsity pattern from the (col,row) pairs of all rows, see sparsePatternFromPairs.
pub(crate) fn initial_resizable_analytic_jacobians(
    w: &mut W,
    matrixname: &str,
    columns: &List<Ref<SimCode::JacobianColumn>>,
    sparsity: &SimCode::Sparsity,
    n_cols: &str,
    ctx: &Context,
    is_adjoint: bool,
    prefix: &str,
) -> Result<()> {
    match sparsity {
        SimCode::Sparsity::EMPTY { .. } => {
            wr!(w;
                "int ", symbol_name(prefix, "initialResizableAnalyticJacobian"), matrixname,
                "(DATA* data, threadData_t *threadData, JACOBIAN *jacobian)\n"
                "{\n"
                "  return 1;\n"
                "}"
            );
        }
        SimCode::Sparsity::SPARSITY { loops, rows, .. } => {
            let mut pre = W::buffer();
            let mut l = Locals::default();
            let n_cols_bound = if loops.is_empty() { "_jac_nCols" } else { "_jac_nColsV" };
            let fill_code = text(|w| {
                w.try_lines(rows.iter(), |w, row| {
                    resizable_sparsity_row_fill(w, row, n_cols_bound, ctx, &mut pre, &mut l.d(), "")
                })
            })?;
            l.vars.lit("unsigned int local_row_base = 0;\n");
            let size_rows = text(|w| resizable_jacobian_rows(w, columns, sparsity, ctx))?;
            // An adjoint has the pattern in terms of its own variables: its results are the
            // columns.
            let pattern_cols = if is_adjoint {
                size_rows.str().to_string()
            } else {
                n_cols.to_string()
            };
            let pattern_rows = if is_adjoint {
                n_cols.to_string()
            } else {
                size_rows.str().to_string()
            };
            let tmpvars_size = jacobian_column_vars_size(columns)?;
            let constant_eqns = join(columns.iter(), "", |it| {
                if it.constantEqns.is_empty() {
                    Ok("NULL".to_string())
                } else {
                    Ok(cat!(symbol_name(prefix, "functionJac"), matrixname, "_constantEqns"))
                }
            })?;
            let eval_column: Str = if U::jacobianColumnsAreEmpty(columns) {
                "NULL".into()
            } else {
                cat!(symbol_name(prefix, "functionJac"), matrixname, "_column").into()
            };
            let (loop_decls, loop_fill, loop_resolve) =
                resizable_loop_code(loops, &pattern_rows, tmpvars_size.str(), ctx, &mut pre, &mut l)?;
            wr!(w;
                "OMC_DISABLE_OPT\n"
                "int ", symbol_name(prefix, "initialResizableAnalyticJacobian"), matrixname,
                "(DATA* data, threadData_t *threadData, JACOBIAN *jacobian)\n"
                "{\n"
                "  SPARSE_PAIRS _sp_pairs = {0};\n",
                in 2 {
                    "const modelica_integer _jac_nCols = ", n_cols, ";\n",
                    @jacobian_offset_decls(ctx), SNL,
                    &l.vars, SNL,
                    NL,
                    &pre, SNL,
                    &l.aux, SNL,
                    &loop_decls, SNL,
                    "\n"
                    "initJacobian(jacobian, ", &pattern_cols, ", ", &pattern_rows, ", ", &tmpvars_size, ", NULL, ",
                    &eval_column, ", ", &constant_eqns, ", NULL, ", if is_adjoint { "TRUE" } else { "FALSE" },
                    ");\n"
                    "\n",
                    &loop_fill, SNL,
                    &fill_code, SNL,
                    &loop_resolve, SNL,
                    "jacobian->sparsePattern = sparsePatternFromPairs(&_sp_pairs, ", &pattern_cols, ");\n",
                    @jacobian_offset_frees(ctx), SNL,
                    "_return: OMC_LABEL_UNUSED ;\n",
                    &l.frees, SNL,
                    "if (OMC_ERROR_RAISED()) return 1;\n"
                    "\n"
                    "/* Compute coloring at runtime from the actual sparse pattern.\n"
                    " * The WHOLEDIM-based C loops over-approximate array equations as dense\n"
                    " * blocks, so a compile-time coloring (derived from the exact symbolic\n"
                    " * sparsity) would be invalid for the runtime pattern.  Re-deriving it\n"
                    " * here guarantees that no two same-color columns share a non-zero row. */\n"
                    "computeColumnColoring(jacobian->sparsePattern, ", &pattern_rows, ", ", &pattern_cols, ");\n"
                    "\n",
                    when (is_adjoint) {
                        "jacobian->sparsePatternT = cscToCsr(jacobian->sparsePattern, ", &pattern_rows, ");\n"
                        "if (!jacobian->sparsePatternT) return 1;"
                    },
                    SNL,
                    "\n"
                    "return 0;\n"
                },
                "}"
            );
        }
    }
    Ok(())
}

/// The number of scalar column variables, the virtual columns of the algebraic loops.
pub(crate) fn jacobian_column_vars_size(columns: &List<Ref<SimCode::JacobianColumn>>) -> Result<W> {
    text(|w| {
        w.try_lines(columns.iter(), |w, it| {
            wr!(w; num_scalar_elems_exp(&it.columnVars)?);
            Ok(())
        })
    })
}

/// The code for the virtual columns of the algebraic loops, see resolveLoopPairs: the
/// declarations, the marks of the loop elements and the resolution of the pairs. Needs
/// `_jac_nCols`.
pub(crate) fn resizable_loop_code(
    loops: &List<List<SimCode::SparsityRow>>,
    pattern_rows: &str,
    n_virt: &str,
    ctx: &Context,
    pre: &mut W,
    l: &mut Locals,
) -> Result<(W, W, W)> {
    if loops.is_empty() {
        return Ok((W::buffer(), W::buffer(), W::buffer()));
    }
    let decls = txt!(
        "const modelica_integer _jac_nRowsP = ", pattern_rows, ";\n"
        "const modelica_integer _jac_vbase = _jac_nCols > _jac_nRowsP ? _jac_nCols : _jac_nRowsP;\n"
        "const modelica_integer _jac_nVirt = ", n_virt, ";\n"
        "const modelica_integer _jac_nColsV = _jac_vbase + _jac_nVirt;\n"
        "int* _jac_vloop = (int*) malloc((_jac_nVirt > 0 ? _jac_nVirt : 1) * sizeof(int));"
    );
    let fills = text(|w| {
        w.try_iter_idx(loops.iter(), 0, "\n", |w, li, l_| {
            resizable_loop_fill(w, l_, li, ctx, pre, &mut l.d(), "")
        })
    })?;
    let fill = txt!(
        "{ modelica_integer _i; for (_i = 0; _i < _jac_nVirt; _i++) _jac_vloop[_i] = -1; }\n",
        &fills
    );
    let resolve = txt!(
        "resolveLoopPairs(&_sp_pairs, (unsigned int) _jac_nCols, (unsigned int) _jac_nRowsP, (unsigned "
        "int) _jac_vbase, (unsigned int) _jac_nVirt, _jac_vloop);\n"
        "free(_jac_vloop);"
    );
    Ok((decls, fill, resolve))
}

/// Marks the virtual positions of the elements of an algebraic loop with the loop: whole
/// variables directly, other elements by the entries of their rows, see resolveLoopPairs.
pub(crate) fn resizable_loop_fill(
    w: &mut W,
    members: &List<SimCode::SparsityRow>,
    loop_index: i32,
    ctx: &Context,
    pre: &mut W,
    d: &mut Decls,
    sub: &str,
) -> Result<()> {
    let elements = text(|w| {
        w.try_lines(members.iter(), |w, row| {
            if row.equation_iterators.is_empty()
                && let Some([sc]) = elems(&row.solved_crefs)
            {
                if !CRB::crefSubs(sc)?.is_empty() {
                    resizable_sparsity_row_fill(w, row, "_jac_nColsV", ctx, pre, d, sub)?;
                }
                Ok(())
            } else {
                resizable_sparsity_row_fill(w, row, "_jac_nColsV", ctx, pre, d, sub)
            }
        })
    })?;
    let wholes = text(|w| {
        w.try_lines(members.iter(), |w, row| {
            if row.equation_iterators.is_empty()
                && let Some([sc]) = elems(&row.solved_crefs)
            {
                if CRB::crefSubs(sc)?.is_empty() {
                    wr!(w; resizable_loop_var_fill(sc, loop_index, ctx, pre, d)?);
                }
            }
            Ok(())
        })
    })?;
    wr!(w;
        &wholes, SNL,
        when (!elements.is_empty()) {
            &elements, SNL,
            "markLoopPairs(&_sp_pairs, (unsigned int) _jac_vbase, (unsigned int) _jac_nVirt, _jac_vloop, ",
            loop_index, ");"
        }
    );
    Ok(())
}

/// Marks the virtual positions of a variable of an algebraic loop with the loop, see
/// resolveLoopPairs.
pub(crate) fn resizable_loop_var_fill(
    cr: &Ref<Cr>,
    loop_index: i32,
    ctx: &Context,
    pre: &mut W,
    d: &mut Decls,
) -> Result<String> {
    if let Context::JACOBIAN_CONTEXT { jacHT: Some(jacHT), .. } = ctx {
        let sim_var_from_ht = U::simVarFromHT(cr.clone(), jacHT)?;
        Ok(cat!(
            "{ modelica_integer _p = ",
            jacobian_var_position(&sim_var_from_ht, ctx)?,
            ", _e = _p + (",
            dae_exp(
                &U::simVarSizeExp(&sim_var_from_ht)?,
                &SimCodeFunction::contextOther(),
                pre,
                d
            )?,
            "); for (; _p < _e; _p++) _jac_vloop[_p] = ",
            loop_index,
            "; }"
        ))
    } else {
        Ok(String::new())
    }
}

fn all_whole_subs(subs: &List<Ref<Sub>>) -> bool {
    subs.iter().all(|sub| matches!(&**sub, Sub::WHOLEDIM { .. }))
}

/// Product of the sizes of all dimensions.
pub(crate) fn whole_dims_size(
    dims: &List<Ref<Dimension>>,
    ctx: &Context,
    pre: &mut W,
    d: &mut Decls,
) -> Result<String> {
    join(dims.iter(), " * ", |dim| {
        Ok(cat!("(unsigned int)(", dimension(dim, ctx, pre, d)?, ")"))
    })
}

pub(crate) fn resizable_sparsity_row_fill(
    w: &mut W,
    row: &SimCode::SparsityRow,
    n_cols: &str,
    ctx: &Context,
    pre: &mut W,
    d: &mut Decls,
    sub: &str,
) -> Result<()> {
    let compact = text(|w| resizable_scalar_row_fill(w, row, ctx))?;
    if !compact.is_empty() {
        wr!(w; &compact);
    } else {
        resizable_sparsity_row_fill_general(w, row, n_cols, ctx, pre, d, sub)?;
    }
    Ok(())
}

/// A row of scalars at constant positions (SimCodeCodegenUtil.scalarSparsityRow): the rows and
/// columns as tables. One statement per entry makes the code of large scalar systems too big to
/// compile.
pub(crate) fn resizable_scalar_row_fill(w: &mut W, row: &SimCode::SparsityRow, ctx: &Context) -> Result<()> {
    if let Context::JACOBIAN_CONTEXT { jacHT: Some(jacHT), .. } = ctx {
        if let Some((rows, cols)) = &U::scalarSparsityRow(row, jacHT.clone())?
            && !rows.is_empty()
            && !cols.is_empty()
        {
            wr!(w;
                "{ /* ", U::crefStrNoUnderscore(row.equation_name.clone())?.replace("/*", "").replace("*/", ""),
                " fill */\n",
                in 2 {
                    "static const unsigned int _sr[] = {", join(rows.iter(), ", ", |r| Ok(istr(*r)))?, "};\n"
                    "static const unsigned int _sc[] = {", join(cols.iter(), ", ", |c| Ok(istr(*c)))?, "};\n"
                    "unsigned int _r, _c;\n"
                    "for (_r = 0; _r < ", rows.len(), "; _r++)\n",
                    in 2 {
                        "for (_c = 0; _c < ", cols.len(), "; _c++)\n"
                        "  addSparsePair(&_sp_pairs, _sc[_c], _sr[_r]);\n"
                    }
                },
                "}"
            );
        }
    }
    Ok(())
}

/// Add the (col,row) pair of every entry with addSparsePair. Uses resizable_fill_deps_for_row
/// helper to avoid nested iteration over two record fields.
pub(crate) fn resizable_sparsity_row_fill_general(
    w: &mut W,
    row: &SimCode::SparsityRow,
    n_cols: &str,
    ctx: &Context,
    pre: &mut W,
    d: &mut Decls,
    sub: &str,
) -> Result<()> {
    let for_iter = text(|w| {
        w.try_iter_empty(row.equation_iterators.iter(), "\n", |w, it| {
            for_iterator(w, it, ctx, pre, d, sub)
        })
    })?;
    let for_tail = text(|w| {
        w.try_iter_empty(row.equation_iterators.iter(), "\n", |w, _| {
            w.lit("}");
            Ok(())
        })
    })?;
    let body_code = text(|w| {
        w.try_iter_idx(row.solved_crefs.iter(), 0, "\n", |w, k, sc| {
            resizable_fill_deps_for_row(w, row, n_cols, k, sc, ctx, pre, d, sub)
        })
    })?;
    let sc_names = join(row.solved_crefs.iter(), ", ", |sc| {
        Ok(ArcStr::from(
            &*U::crefStrNoUnderscore(sc.clone())?.replace("/*", "").replace("*/", ""),
        ))
    })?;
    if !body_code.is_empty() {
        wr!(w;
            "/* ", U::crefStrNoUnderscore(row.equation_name.clone())?.replace("/*", "").replace("*/", ""), " [",
            &sc_names, "] fill */\n",
            &for_iter, SNL,
            in 2 { &body_code, SNL },
            &for_tail
        );
    }
    Ok(())
}

/// The entries of the solved cref sc (row index k) for all dependencies of the row.
pub(crate) fn resizable_fill_deps_for_row(
    w: &mut W,
    row: &SimCode::SparsityRow,
    n_cols: &str,
    k: i32,
    sc: &Ref<Cr>,
    ctx: &Context,
    pre: &mut W,
    d: &mut Decls,
    sub: &str,
) -> Result<()> {
    // For a row of a whole dimension: uses _wr<k>.
    let deps_whole_dep = text(|w| {
        w.try_lines(row.dependencies.iter(), |w, (seed, dep, rep)| {
            if *rep {
                resizable_col_fill(w, seed, n_cols, &cat!("row_", k), ctx, pre, d)
            } else {
                if dep.kinds.is_empty() {
                    resizable_col_fill(w, seed, n_cols, &cat!("row_", k), ctx, pre, d)
                } else {
                    if listHead(dep.kinds.clone())? {
                        resizable_col_fill(w, seed, n_cols, &cat!("row_", k), ctx, pre, d)
                    } else {
                        let xs = CRB::crefSubs(seed)?;
                        if let Some([x]) = elems(&xs)
                            && let Sub::WHOLEDIM { .. } = &**x
                        {
                            resizable_col_fill_regular(w, seed, n_cols, &cat!("row_", k), k, ctx, pre, d)
                        } else {
                            resizable_col_fill(w, seed, n_cols, &cat!("row_", k), ctx, pre, d)
                        }
                    }
                }
            }
        })
    })?;
    // For a row of a slice, where the column is not _wr<k>.
    let deps_whole_reduced = text(|w| {
        w.try_lines(row.dependencies.iter(), |w, (seed, _, _)| {
            resizable_col_fill(w, seed, n_cols, &cat!("row_", k), ctx, pre, d)
        })
    })?;
    let xs = CRB::crefSubs(sc)?;
    if let Some([x]) = elems(&xs)
        && let Sub::WHOLEDIM { .. } = &**x
    {
        if let Context::JACOBIAN_CONTEXT { jacHT: Some(jacHT), .. } = ctx {
            let sim_var_from_ht = U::simVarFromHT(CR::crefStripSubs(sc)?, jacHT)?;
            if row.equation_iterators.is_empty() {
                let sz = dimension(&listHead(CRB::crefDims(sc)?)?, ctx, pre, d)?;
                wr!(w;
                    "{\n",
                    in 2 {
                        "unsigned int _wr", k, ";\n"
                        "for (_wr", k, " = 0; _wr", k, " < (unsigned int)(", &sz, "); _wr", k, "++) {\n",
                        in 2 {
                            "unsigned int row_", k, " = ", jacobian_var_offset(&sim_var_from_ht, ctx)?, " + _wr", k,
                            ";\n",
                            &deps_whole_dep, SNL
                        },
                        "}\n"
                    },
                    "}"
                );
            } else {
                // The row is sc's own flattened position. A counter would be wrong: one equation
                // can have several rows for the same loop, and their target rows overlap.
                let flat_idx = for_iterators_flat_index(&row.equation_iterators, ctx, pre, d, sub)?;
                wr!(w;
                    "{\n",
                    in 2 {
                        "unsigned int _wr", k, " = (unsigned int)(", &flat_idx, ");\n"
                        "unsigned int row_", k, " = ", jacobian_var_offset(&sim_var_from_ht, ctx)?, " + _wr", k,
                        ";\n",
                        &deps_whole_dep, SNL
                    },
                    "}"
                );
            }
        }
    } else if let Some([x]) = elems(&xs)
        && let Sub::SLICE { exp: slice_exp } = &**x
    {
        if let Context::JACOBIAN_CONTEXT { jacHT: Some(jacHT), .. } = ctx {
            let sim_var_from_ht = U::simVarFromHT(CR::crefStripSubs(sc)?, jacHT)?;
            let slice_arr = dae_exp(slice_exp, ctx, pre, d)?;
            let n_slice = temp_decl("modelica_integer", d)?;
            wr!(pre; &n_slice, " = size_of_dimension_base_array(", &slice_arr, ", 1);\n");
            wr!(w;
                "{\n",
                in 2 {
                    "unsigned int _wr", k, ";\n"
                    "for (_wr", k, " = 0; _wr", k, " < (unsigned int)(", &n_slice, "); _wr", k, "++) {\n",
                    in 2 {
                        "unsigned int row_", k, " = ", jacobian_var_offset(&sim_var_from_ht, ctx)?,
                        " + (unsigned int)(((modelica_integer*)", &slice_arr, ".data)[_wr", k, "] - 1);\n",
                        &deps_whole_reduced, SNL
                    },
                    "}\n"
                },
                "}"
            );
        }
    } else if xs.is_empty() {
        if let Context::JACOBIAN_CONTEXT { jacHT: Some(jacHT), .. } = ctx {
            let sim_var_from_ht = U::simVarFromHT(CR::crefStripSubs(sc)?, jacHT)?;
            let row_expr = jacobian_var_offset(&sim_var_from_ht, ctx)?;
            let fill_code = text(|w| {
                w.try_lines(row.dependencies.iter(), |w, (seed, _, _)| {
                    resizable_col_fill(w, seed, n_cols, &row_expr, ctx, pre, d)
                })
            })?;
            wr!(w; &fill_code);
        }
    } else {
        let xs = CRB::crefSubs(sc)?.reverse();
        if let ListNode::Cons { head: x, tail: rest } = &*xs
            && let Sub::WHOLEDIM { .. } = &**x
            && let Some([x2]) = elems(rest)
            && let Sub::WHOLEDIM { .. } = &**x2
        {
            if let Context::JACOBIAN_CONTEXT { jacHT: Some(jacHT), .. } = ctx {
                let sim_var_from_ht = U::simVarFromHT(CR::crefStripSubs(sc)?, jacHT)?;
                if row.equation_iterators.is_empty() {
                    let sz_inner = dimension(&L::last(&CRB::crefDims(sc)?)?, ctx, pre, d)?;
                    let sz_outer = dimension(&listHead(CRB::crefDims(sc)?)?, ctx, pre, d)?;
                    wr!(w;
                        "{\n",
                        in 2 {
                            "unsigned int _wo", k, ";\n"
                            "for (_wo", k, " = 0; _wo", k, " < (unsigned int)(", &sz_outer, "); _wo", k, "++) {\n",
                            in 2 {
                                "unsigned int _wr", k, ";\n"
                                "for (_wr", k, " = 0; _wr", k, " < (unsigned int)(", &sz_inner, "); _wr", k,
                                "++) {\n",
                                in 2 {
                                    "unsigned int row_", k, " = ", jacobian_var_offset(&sim_var_from_ht, ctx)?,
                                    " + _wo", k, " * (unsigned int)(", &sz_inner, ") + _wr", k, ";\n",
                                    &deps_whole_reduced, SNL
                                },
                                "}\n"
                            },
                            "}\n"
                        },
                        "}"
                    );
                } else {
                    // The outer loops iterate both dimensions already (e.g. $RES_SIM of
                    // NBTearing), so local_row_base would overrun the rows.
                    let flat_idx = for_iterators_flat_index(&row.equation_iterators, ctx, pre, d, sub)?;
                    wr!(w;
                        "{\n",
                        in 2 {
                            "unsigned int _wr", k, " = (unsigned int)(", &flat_idx, ");\n"
                            "unsigned int row_", k, " = ", jacobian_var_offset(&sim_var_from_ht, ctx)?, " + _wr", k,
                            ";\n",
                            &deps_whole_reduced, SNL
                        },
                        "}"
                    );
                }
            }
        } else if let ListNode::Cons {
            head: x,
            tail: outer_rev_subs,
        } = &*xs
            && let Sub::WHOLEDIM { .. } = &**x
        {
            if let Context::JACOBIAN_CONTEXT { jacHT: Some(jacHT), .. } = ctx {
                let sim_var_from_ht = U::simVarFromHT(CR::crefStripSubs(sc)?, jacHT)?;
                if row.equation_iterators.is_empty() {
                    let sz = dimension(&L::last(&CRB::crefDims(sc)?)?, ctx, pre, d)?;
                    wr!(w;
                        "{\n",
                        in 2 {
                            "unsigned int _wr", k, ";\n"
                            "for (_wr", k, " = 0; _wr", k, " < (unsigned int)(", &sz, "); _wr", k, "++) {\n",
                            in 2 {
                                "unsigned int row_", k, " = local_row_base + _wr", k, ";\n",
                                &deps_whole_dep, SNL
                            },
                            "}\n"
                            "local_row_base += (unsigned int)(", &sz, ");\n"
                        },
                        "}"
                    );
                } else {
                    if !all_whole_subs(outer_rev_subs) {
                        let sz = dimension(&L::last(&CRB::crefDims(sc)?)?, ctx, pre, d)?;
                        let mut outer_pre_exp = W::buffer();
                        let outer_off = index_sub_recursive(
                            &L::restOrEmpty(L::restOrEmpty(CRB::crefDims(sc)?)?.reverse())?,
                            outer_rev_subs,
                            ctx,
                            &mut outer_pre_exp,
                            d,
                        )?;
                        wr!(w;
                            "{\n",
                            in 2 {
                                "unsigned int _wr", k, ";\n"
                                "for (_wr", k, " = 0; _wr", k, " < (unsigned int)(", &sz, "); _wr", k, "++) {\n",
                                in 2 {
                                    &outer_pre_exp, SNL,
                                    "unsigned int row_", k, " = ", jacobian_var_offset(&sim_var_from_ht, ctx)?,
                                    " + (unsigned int)(", &outer_off, ") * (unsigned int)(", &sz, ") + _wr", k,
                                    ";\n",
                                    &deps_whole_reduced, SNL
                                },
                                "}\n"
                            },
                            "}"
                        );
                    } else {
                        let flat_idx = for_iterators_flat_index(&row.equation_iterators, ctx, pre, d, sub)?;
                        wr!(w;
                            "{\n",
                            in 2 {
                                "unsigned int _wr", k, " = (unsigned int)(", &flat_idx, ");\n"
                                "unsigned int row_", k, " = ", jacobian_var_offset(&sim_var_from_ht, ctx)?,
                                " + _wr", k, ";\n",
                                &deps_whole_dep, SNL
                            },
                            "}"
                        );
                    }
                }
            }
        } else if let ListNode::Cons { head: x, tail: rest } = &*xs
            && let Sub::INDEX { .. } = &**x
            && let Some([x2]) = elems(rest)
            && let Sub::WHOLEDIM { .. } = &**x2
        {
            if let Context::JACOBIAN_CONTEXT { jacHT: Some(_), .. } = ctx {
                let sz_outer = dimension(&listHead(CRB::crefDims(sc)?)?, ctx, pre, d)?;
                wr!(w;
                    "{\n",
                    in 2 {
                        "unsigned int _wo", k, ";\n"
                        "for (_wo", k, " = 0; _wo", k, " < (unsigned int)(", &sz_outer, "); _wo", k, "++) {\n",
                        in 2 {
                            "unsigned int row_", k, " = local_row_base + _wo", k, ";\n",
                            &deps_whole_reduced, SNL
                        },
                        "}\n"
                        "local_row_base += (unsigned int)(", &sz_outer, ");\n"
                    },
                    "}"
                );
            }
        } else if let ListNode::Cons { head: x, tail: rest } = &*xs
            && let Sub::INDEX { .. } = &**x
            && let Some([x2]) = elems(rest)
            && let Sub::SLICE { exp: outer_slice_exp } = &**x2
        {
            if let Context::JACOBIAN_CONTEXT { jacHT: Some(_), .. } = ctx {
                let slice_arr = dae_exp(outer_slice_exp, ctx, pre, d)?;
                let n_slice = temp_decl("modelica_integer", d)?;
                wr!(pre; &n_slice, " = size_of_dimension_base_array(", &slice_arr, ", 1);\n");
                wr!(w;
                    "{\n",
                    in 2 {
                        "unsigned int _so", k, ";\n"
                        "for (_so", k, " = 0; _so", k, " < (unsigned int)(", &n_slice, "); _so", k, "++) {\n",
                        in 2 {
                            "unsigned int row_", k, " = local_row_base + _so", k, ";\n",
                            &deps_whole_reduced, SNL
                        },
                        "}\n"
                        "local_row_base += (unsigned int)(", &n_slice, ");\n"
                    },
                    "}"
                );
            }
        } else {
            if let Context::JACOBIAN_CONTEXT { jacHT: Some(jacHT), .. } = ctx {
                let sim_var_from_ht = U::simVarFromHT(CR::crefStripSubs(sc)?, jacHT)?;
                let mut offset_pre_exp = W::buffer();
                let row_expr = if CRB::crefLiteralFlatOffset(sc)? > -1 {
                    cat!(
                        jacobian_var_offset(&sim_var_from_ht, ctx)?,
                        " + ",
                        CRB::crefLiteralFlatOffset(sc)?
                    )
                } else {
                    cat!(
                        jacobian_var_offset(&sim_var_from_ht, ctx)?,
                        " + (unsigned int)(",
                        index_sub_recursive(
                            &L::restOrEmpty(CRB::crefDims(sc)?)?.reverse(),
                            &CRB::crefSubs(sc)?.reverse(),
                            ctx,
                            &mut offset_pre_exp,
                            d
                        )?,
                        ")"
                    )
                };
                let fill_code = text(|w| {
                    w.try_lines(row.dependencies.iter(), |w, (seed, _, _)| {
                        resizable_col_fill(w, seed, n_cols, &row_expr, ctx, pre, d)
                    })
                })?;
                wr!(w; &offset_pre_exp, SNL, &fill_code);
            }
        }
    }
    Ok(())
}

/// A REGULAR 1D whole-array seed: emit a single diagonal entry addSparsePair(v.index + _wr<%k%>,
/// row). Only call when dep.kinds=[false] and not rep — the caller is responsible for checking
/// those conditions inline.
pub(crate) fn resizable_col_fill_regular(
    w: &mut W,
    seed: &Ref<Cr>,
    n_cols: &str,
    row_expr: &str,
    k: i32,
    ctx: &Context,
    pre: &mut W,
    d: &mut Decls,
) -> Result<()> {
    if let Context::JACOBIAN_CONTEXT { jacHT: Some(jacHT), .. } = ctx {
        let sim_var_from_ht = U::simVarFromHT(CR::crefStripSubs(seed)?, jacHT)?;
        if sim_var_from_ht.index >= 0 {
            wr!(w;
                "/* ", U::crefStrNoUnderscore(seed.clone())?.replace("/*", "").replace("*/", ""), " */", SNL,
                "addSparsePair(&_sp_pairs, ", jacobian_var_offset(&sim_var_from_ht, ctx)?, " + _wr", k, ", ",
                row_expr, ");"
            );
        }
    } else {
        resizable_col_fill(w, seed, n_cols, row_expr, ctx, pre, d)?;
    }
    Ok(())
}

/// Elements of a partially covered array have their own seed index, use it if the seed is stored
/// exactly.
pub(crate) fn resizable_col_fill(
    w: &mut W,
    seed: &Ref<Cr>,
    n_cols: &str,
    row_expr: &str,
    ctx: &Context,
    pre: &mut W,
    d: &mut Decls,
) -> Result<()> {
    let seed_comment = cat!(
        "/* ",
        U::crefStrNoUnderscore(seed.clone())?
            .replace("/*", "")
            .replace("*/", ""),
        " */"
    );
    if let Context::JACOBIAN_CONTEXT { jacHT: Some(jacHT), .. } = ctx {
        if CRB::crefSubs(seed)?.is_empty() {
            resizable_col_fill_base(w, seed, n_cols, row_expr, ctx, pre, d)
        } else {
            if let Some(ev) = &U::simVarExactFromHT(seed.clone(), jacHT)? {
                wr!(w;
                    &seed_comment, SNL,
                    "if (", jacobian_var_offset(ev, ctx)?, " >= 0 && ", jacobian_var_offset(ev, ctx)?,
                    " < (modelica_integer)(", n_cols, ")) { addSparsePair(&_sp_pairs, ",
                    jacobian_var_offset(ev, ctx)?, ", ", row_expr, "); }"
                );
            } else {
                resizable_col_fill_base(w, seed, n_cols, row_expr, ctx, pre, d)?;
            }
            Ok(())
        }
    } else {
        resizable_col_fill_base(w, seed, n_cols, row_expr, ctx, pre, d)
    }
}

/// Add one entry: addSparsePair(col, row).
pub(crate) fn resizable_col_fill_base(
    w: &mut W,
    seed: &Ref<Cr>,
    n_cols: &str,
    row_expr: &str,
    ctx: &Context,
    pre: &mut W,
    d: &mut Decls,
) -> Result<()> {
    let seed_comment = cat!(
        "/* ",
        U::crefStrNoUnderscore(seed.clone())?
            .replace("/*", "")
            .replace("*/", ""),
        " */"
    );
    if let Context::JACOBIAN_CONTEXT { jacHT: Some(jacHT), .. } = ctx {
        let sim_var_from_ht = U::simVarFromHT(CR::crefStripSubs(seed)?, jacHT)?;
        if sim_var_from_ht.index < 0 {
            let xs = CRB::crefSubs(seed)?.reverse();
            if let Some(x) = xs.iter().next()
                && let Sub::INDEX { .. } = &**x
            {
                let mut offset_pre_exp = W::buffer();
                let offset = index_sub_recursive(
                    &L::restOrEmpty(CRB::crefDims(seed)?)?.reverse(),
                    &CRB::crefSubs(seed)?.reverse(),
                    ctx,
                    &mut offset_pre_exp,
                    d,
                )?;
                wr!(w;
                    &seed_comment, SNL,
                    &offset_pre_exp, SNL,
                    "if ((modelica_integer)(", jacobian_var_offset(&sim_var_from_ht, ctx)?,
                    ") + (modelica_integer)(", &offset, ") >= 0) { addSparsePair(&_sp_pairs, ",
                    jacobian_var_offset(&sim_var_from_ht, ctx)?, " + (", &offset, "), ", row_expr, "); }"
                );
            }
        } else {
            let xs = CRB::crefSubs(seed)?;
            if xs.is_empty() {
                wr!(w;
                    &seed_comment, SNL,
                    "addSparsePair(&_sp_pairs, ", jacobian_var_offset(&sim_var_from_ht, ctx)?, ", ", row_expr, ");"
                );
            } else if let Some([x]) = elems(&xs)
                && let Sub::WHOLEDIM { .. } = &**x
            {
                let sz = dimension(&listHead(CRB::crefDims(seed)?)?, ctx, pre, d)?;
                wr!(w;
                    &seed_comment, SNL,
                    "{\n",
                    in 2 {
                        "unsigned int _wc", sim_var_from_ht.index, ";\n"
                        "for (_wc", sim_var_from_ht.index, " = 0; _wc", sim_var_from_ht.index, " < (unsigned int)(",
                        &sz, "); _wc", sim_var_from_ht.index, "++) {\n",
                        in 2 {
                            "addSparsePair(&_sp_pairs, ", jacobian_var_offset(&sim_var_from_ht, ctx)?, " + _wc",
                            sim_var_from_ht.index, ", ", row_expr, ");\n"
                        },
                        "}\n"
                    },
                    "}"
                );
            } else if let Some([x]) = elems(&xs)
                && let Sub::SLICE { exp: slice_exp } = &**x
            {
                let slice_arr = dae_exp(slice_exp, ctx, pre, d)?;
                let n_slice = temp_decl("modelica_integer", d)?;
                wr!(pre; &n_slice, " = size_of_dimension_base_array(", &slice_arr, ", 1);\n");
                wr!(w;
                    &seed_comment, SNL,
                    "{\n",
                    in 2 {
                        "unsigned int _sc", sim_var_from_ht.index, ";\n"
                        "for (_sc", sim_var_from_ht.index, " = 0; _sc", sim_var_from_ht.index, " < (unsigned int)(",
                        &n_slice, "); _sc", sim_var_from_ht.index, "++) {\n",
                        in 2 {
                            "addSparsePair(&_sp_pairs, ", jacobian_var_offset(&sim_var_from_ht, ctx)?,
                            " + (((modelica_integer*)", &slice_arr, ".data)[_sc", sim_var_from_ht.index, "] - 1), ",
                            row_expr, ");\n"
                        },
                        "}\n"
                    },
                    "}"
                );
            } else if let ListNode::Cons { head: x, tail: rest } = &*xs
                && let Sub::SLICE { exp: outer_slice_exp } = &**x
                && let Some([x2]) = elems(rest)
                && let Sub::WHOLEDIM { .. } = &**x2
            {
                let slice_arr = dae_exp(outer_slice_exp, ctx, pre, d)?;
                let n_slice = temp_decl("modelica_integer", d)?;
                wr!(pre; &n_slice, " = size_of_dimension_base_array(", &slice_arr, ", 1);\n");
                let sz = dimension(&L::last(&CRB::crefDims(seed)?)?, ctx, pre, d)?;
                wr!(w;
                    &seed_comment, SNL,
                    "{\n",
                    in 2 {
                        "unsigned int _so", sim_var_from_ht.index, ";\n"
                        "for (_so", sim_var_from_ht.index, " = 0; _so", sim_var_from_ht.index, " < (unsigned int)(",
                        &n_slice, "); _so", sim_var_from_ht.index, "++) {\n",
                        in 2 {
                            "unsigned int _wo", sim_var_from_ht.index, ";\n"
                            "for (_wo", sim_var_from_ht.index, " = 0; _wo", sim_var_from_ht.index,
                            " < (unsigned int)(", &sz, "); _wo", sim_var_from_ht.index, "++) {\n",
                            in 2 {
                                "addSparsePair(&_sp_pairs, ", jacobian_var_offset(&sim_var_from_ht, ctx)?,
                                " + (((modelica_integer*)", &slice_arr, ".data)[_so", sim_var_from_ht.index,
                                "] - 1) * (unsigned int)(", &sz, ") + _wo", sim_var_from_ht.index, ", ", row_expr,
                                ");\n"
                            },
                            "}\n"
                        },
                        "}\n"
                    },
                    "}"
                );
            } else if let ListNode::Cons { head: x, tail: rest } = &*xs
                && let Sub::WHOLEDIM { .. } = &**x
                && let Some([x2]) = elems(rest)
                && let Sub::WHOLEDIM { .. } = &**x2
            {
                let sz_inner = dimension(&L::last(&CRB::crefDims(seed)?)?, ctx, pre, d)?;
                let sz_outer = dimension(&listHead(CRB::crefDims(seed)?)?, ctx, pre, d)?;
                wr!(w;
                    &seed_comment, SNL,
                    "{\n",
                    in 2 {
                        "unsigned int _wo2", sim_var_from_ht.index, ";\n"
                        "for (_wo2", sim_var_from_ht.index, " = 0; _wo2", sim_var_from_ht.index,
                        " < (unsigned int)(", &sz_outer, "); _wo2", sim_var_from_ht.index, "++) {\n",
                        in 2 {
                            "unsigned int _wc", sim_var_from_ht.index, ";\n"
                            "for (_wc", sim_var_from_ht.index, " = 0; _wc", sim_var_from_ht.index,
                            " < (unsigned int)(", &sz_inner, "); _wc", sim_var_from_ht.index, "++) {\n",
                            in 2 {
                                "addSparsePair(&_sp_pairs, ", jacobian_var_offset(&sim_var_from_ht, ctx)?,
                                " + _wo2", sim_var_from_ht.index, " * (unsigned int)(", &sz_inner, ") + _wc",
                                sim_var_from_ht.index, ", ", row_expr, ");\n"
                            },
                            "}\n"
                        },
                        "}\n"
                    },
                    "}"
                );
            } else if let ListNode::Cons { head: x, tail: rest } = &*xs
                && let Sub::WHOLEDIM { .. } = &**x
                && let ListNode::Cons { head: x2, tail: rest2 } = &**rest
                && let Sub::WHOLEDIM { .. } = &**x2
                && let Some(x3) = rest2.iter().next()
                && let Sub::WHOLEDIM { .. } = &**x3
            {
                if !all_whole_subs(&CRB::crefSubs(seed)?) {
                    wr!(w;
                        error(
                            &cat!(
                                "unsupported mix of whole and other subscripts in seed ",
                                U::crefStrNoUnderscore(seed.clone())?
                            )
                        )?
                    );
                } else {
                    let total = whole_dims_size(&CRB::crefDims(seed)?, ctx, pre, d)?;
                    wr!(w;
                        &seed_comment, SNL,
                        "{\n",
                        in 2 {
                            "unsigned int _wa", sim_var_from_ht.index, ";\n"
                            "for (_wa", sim_var_from_ht.index, " = 0; _wa", sim_var_from_ht.index,
                            " < (unsigned int)(", &total, "); _wa", sim_var_from_ht.index, "++) {\n",
                            in 2 {
                                "addSparsePair(&_sp_pairs, ", jacobian_var_offset(&sim_var_from_ht, ctx)?, " + _wa",
                                sim_var_from_ht.index, ", ", row_expr, ");\n"
                            },
                            "}\n"
                        },
                        "}"
                    );
                }
            } else {
                let xs = CRB::crefSubs(seed)?.reverse();
                if let ListNode::Cons {
                    head: x,
                    tail: outer_rev_subs,
                } = &*xs
                    && let Sub::WHOLEDIM { .. } = &**x
                {
                    let sz = dimension(&L::last(&CRB::crefDims(seed)?)?, ctx, pre, d)?;
                    let mut outer_pre_exp = W::buffer();
                    let outer_off: Str = if outer_rev_subs.is_empty() {
                        "0".into()
                    } else {
                        index_sub_recursive(
                            &L::restOrEmpty(L::restOrEmpty(CRB::crefDims(seed)?)?.reverse())?,
                            outer_rev_subs,
                            ctx,
                            &mut outer_pre_exp,
                            d,
                        )?
                        .into()
                    };
                    let col = temp_decl("modelica_integer", d)?;
                    wr!(w;
                        &seed_comment, SNL,
                        "{\n",
                        in 2 {
                            "unsigned int _wc", sim_var_from_ht.index, ";\n"
                            "for (_wc", sim_var_from_ht.index, " = 0; _wc", sim_var_from_ht.index,
                            " < (unsigned int)(", &sz, "); _wc", sim_var_from_ht.index, "++) {\n",
                            in 2 {
                                &outer_pre_exp, SNL,
                                &col, " = (modelica_integer)(", jacobian_var_offset(&sim_var_from_ht, ctx)?,
                                ") + (", &outer_off, ") * (modelica_integer)(", &sz, ") + (modelica_integer)_wc",
                                sim_var_from_ht.index, ";\n"
                                "if (", &col, " >= 0 && ", &col, " < (modelica_integer)(", n_cols, ")) {\n",
                                in 2 { "addSparsePair(&_sp_pairs, ", &col, ", ", row_expr, ");\n" },
                                "}\n"
                            },
                            "}\n"
                        },
                        "}"
                    );
                } else if let ListNode::Cons { head: x, tail: rest } = &*xs
                    && let Sub::SLICE { exp: slice_exp } = &**x
                    && let Some([x2]) = elems(rest)
                    && let Sub::WHOLEDIM { .. } = &**x2
                {
                    let slice_arr = dae_exp(slice_exp, ctx, pre, d)?;
                    let n_slice = temp_decl("modelica_integer", d)?;
                    wr!(pre; &n_slice, " = size_of_dimension_base_array(", &slice_arr, ", 1);\n");
                    let sz_outer = dimension(&listHead(CRB::crefDims(seed)?)?, ctx, pre, d)?;
                    let sz_inner = dimension(&L::last(&CRB::crefDims(seed)?)?, ctx, pre, d)?;
                    wr!(w;
                        &seed_comment, SNL,
                        "{\n",
                        in 2 {
                            "unsigned int _wo", sim_var_from_ht.index, ", _sc", sim_var_from_ht.index, ";\n"
                            "for (_wo", sim_var_from_ht.index, " = 0; _wo", sim_var_from_ht.index,
                            " < (unsigned int)(", &sz_outer, "); _wo", sim_var_from_ht.index, "++) {\n",
                            in 2 {
                                "for (_sc", sim_var_from_ht.index, " = 0; _sc", sim_var_from_ht.index,
                                " < (unsigned int)(", &n_slice, "); _sc", sim_var_from_ht.index, "++) {\n",
                                in 2 {
                                    "addSparsePair(&_sp_pairs, ", jacobian_var_offset(&sim_var_from_ht, ctx)?,
                                    " + _wo", sim_var_from_ht.index, " * (unsigned int)(", &sz_inner,
                                    ") + (((modelica_integer*)", &slice_arr, ".data)[_sc", sim_var_from_ht.index,
                                    "] - 1), ", row_expr, ");\n"
                                },
                                "}\n"
                            },
                            "}\n"
                        },
                        "}"
                    );
                } else if let ListNode::Cons {
                    head: x,
                    tail: outer_rev_subs,
                } = &*xs
                    && let Sub::SLICE { exp: slice_exp } = &**x
                {
                    let slice_arr = dae_exp(slice_exp, ctx, pre, d)?;
                    let n_slice = temp_decl("modelica_integer", d)?;
                    wr!(pre; &n_slice, " = size_of_dimension_base_array(", &slice_arr, ", 1);\n");
                    let sz = dimension(&L::last(&CRB::crefDims(seed)?)?, ctx, pre, d)?;
                    let mut outer_pre_exp = W::buffer();
                    let outer_off: Str = if outer_rev_subs.is_empty() {
                        "0".into()
                    } else {
                        index_sub_recursive(
                            &L::restOrEmpty(L::restOrEmpty(CRB::crefDims(seed)?)?.reverse())?,
                            outer_rev_subs,
                            ctx,
                            &mut outer_pre_exp,
                            d,
                        )?
                        .into()
                    };
                    wr!(w;
                        &seed_comment, SNL,
                        "{\n",
                        in 2 {
                            "unsigned int _sc", sim_var_from_ht.index, ";\n"
                            "for (_sc", sim_var_from_ht.index, " = 0; _sc", sim_var_from_ht.index,
                            " < (unsigned int)(", &n_slice, "); _sc", sim_var_from_ht.index, "++) {\n",
                            in 2 {
                                &outer_pre_exp, SNL,
                                "addSparsePair(&_sp_pairs, ", jacobian_var_offset(&sim_var_from_ht, ctx)?, " + (",
                                &outer_off, ") * (unsigned int)(", &sz, ") + (((modelica_integer*)", &slice_arr,
                                ".data)[_sc", sim_var_from_ht.index, "] - 1), ", row_expr, ");\n"
                            },
                            "}\n"
                        },
                        "}"
                    );
                } else if let ListNode::Cons { head: x, tail: rest } = &*xs
                    && let Sub::INDEX { exp: inner_index_exp } = &**x
                    && let Some([x2]) = elems(rest)
                    && let Sub::WHOLEDIM { .. } = &**x2
                {
                    let sz_outer = dimension(&listHead(CRB::crefDims(seed)?)?, ctx, pre, d)?;
                    let sz_inner = dimension(&L::last(&CRB::crefDims(seed)?)?, ctx, pre, d)?;
                    let mut inner_pre_exp = W::buffer();
                    let inner_idx = dae_subscript_exp(inner_index_exp, ctx, &mut inner_pre_exp, d)?;
                    wr!(w;
                        &seed_comment, SNL,
                        "{\n",
                        in 2 {
                            "unsigned int _wo", sim_var_from_ht.index, ";\n"
                            "for (_wo", sim_var_from_ht.index, " = 0; _wo", sim_var_from_ht.index,
                            " < (unsigned int)(", &sz_outer, "); _wo", sim_var_from_ht.index, "++) {\n",
                            in 2 {
                                &inner_pre_exp, SNL,
                                "addSparsePair(&_sp_pairs, ", jacobian_var_offset(&sim_var_from_ht, ctx)?, " + _wo",
                                sim_var_from_ht.index, " * (unsigned int)(", &sz_inner, ") + ((", &inner_idx,
                                ") - 1), ", row_expr, ");\n"
                            },
                            "}\n"
                        },
                        "}"
                    );
                } else if let ListNode::Cons { head: x, tail: rest } = &*xs
                    && let Sub::INDEX { exp: inner_index_exp } = &**x
                    && let Some([x2]) = elems(rest)
                    && let Sub::SLICE { exp: outer_slice_exp } = &**x2
                {
                    let slice_arr = dae_exp(outer_slice_exp, ctx, pre, d)?;
                    let n_slice = temp_decl("modelica_integer", d)?;
                    wr!(pre; &n_slice, " = size_of_dimension_base_array(", &slice_arr, ", 1);\n");
                    let sz_inner = dimension(&L::last(&CRB::crefDims(seed)?)?, ctx, pre, d)?;
                    let mut inner_pre_exp = W::buffer();
                    let inner_idx = dae_subscript_exp(inner_index_exp, ctx, &mut inner_pre_exp, d)?;
                    wr!(w;
                        &seed_comment, SNL,
                        "{\n",
                        in 2 {
                            "unsigned int _so", sim_var_from_ht.index, ";\n"
                            "for (_so", sim_var_from_ht.index, " = 0; _so", sim_var_from_ht.index,
                            " < (unsigned int)(", &n_slice, "); _so", sim_var_from_ht.index, "++) {\n",
                            in 2 {
                                &inner_pre_exp, SNL,
                                "addSparsePair(&_sp_pairs, ", jacobian_var_offset(&sim_var_from_ht, ctx)?,
                                " + (((modelica_integer*)", &slice_arr, ".data)[_so", sim_var_from_ht.index,
                                "] - 1) * (unsigned int)(", &sz_inner, ") + ((", &inner_idx, ") - 1), ", row_expr,
                                ");\n"
                            },
                            "}\n"
                        },
                        "}"
                    );
                } else {
                    if index_whole_subs(&CRB::crefSubs(seed)?, false)? {
                        let mut idx_pre = W::buffer();
                        let pairs = text(|w| {
                            index_whole_pairs(
                                w,
                                &CRB::crefDims(seed)?,
                                &CRB::crefSubs(seed)?,
                                "0",
                                0,
                                &jacobian_var_offset(&sim_var_from_ht, ctx)?,
                                row_expr,
                                n_cols,
                                sim_var_from_ht.index,
                                ctx,
                                &mut idx_pre,
                                d,
                            )
                        })?;
                        wr!(w; &seed_comment, SNL, &idx_pre, SNL, &pairs);
                    } else {
                        if CRB::crefLiteralFlatOffset(seed)? > -1 {
                            wr!(w;
                                &seed_comment, SNL,
                                "if ((modelica_integer)(", jacobian_var_offset(&sim_var_from_ht, ctx)?, ") + ",
                                CRB::crefLiteralFlatOffset(seed)?, " < (modelica_integer)(", n_cols,
                                ")) { addSparsePair(&_sp_pairs, ", jacobian_var_offset(&sim_var_from_ht, ctx)?,
                                " + ", CRB::crefLiteralFlatOffset(seed)?, ", ", row_expr, "); }"
                            );
                        } else {
                            if CRB::crefLiteralFlatOffset(seed)? != -1 {
                                let mut offset_pre_exp = W::buffer();
                                let offset = index_sub_recursive(
                                    &L::restOrEmpty(CRB::crefDims(seed)?)?.reverse(),
                                    &CRB::crefSubs(seed)?.reverse(),
                                    ctx,
                                    &mut offset_pre_exp,
                                    d,
                                )?;
                                let col = temp_decl("modelica_integer", d)?;
                                let in_bounds: Str = if CRB::crefDims(seed)?.len() == CRB::crefSubs(seed)?.len() {
                                    index_subs_in_bounds(
                                        &CRB::crefDims(seed)?,
                                        &CRB::crefSubs(seed)?,
                                        ctx,
                                        &mut offset_pre_exp,
                                        d,
                                    )?
                                } else {
                                    "1".into()
                                };
                                wr!(w;
                                    &seed_comment, SNL,
                                    &offset_pre_exp, SNL,
                                    &col, " = (modelica_integer)(", jacobian_var_offset(&sim_var_from_ht, ctx)?,
                                    ") + (", &offset, ");\n"
                                    "if (", &in_bounds, " && ", &col, " >= 0 && ", &col, " < (modelica_integer)(",
                                    n_cols, ")) { addSparsePair(&_sp_pairs, ", &col, ", ", row_expr, "); }"
                                );
                            }
                        }
                    }
                }
            }
        }
    }
    Ok(())
}

/// Whether all subscripts are indices or whole dimensions, with at least one whole (or has_whole).
pub(crate) fn index_whole_subs(subs: &List<Ref<Sub>>, has_whole: bool) -> Result<bool> {
    if subs.is_empty() {
        Ok(has_whole)
    } else if let ListNode::Cons { head: x, tail: rest } = &**subs
        && let Sub::WHOLEDIM { .. } = &**x
    {
        index_whole_subs(rest, true)
    } else if let ListNode::Cons { head: x, tail: rest } = &**subs
        && let Sub::INDEX { .. } = &**x
    {
        index_whole_subs(rest, has_whole)
    } else {
        Ok(false)
    }
}

/// AddSparsePair for all elements of index and whole subscripts, row major from the outermost
/// dimension.
pub(crate) fn index_whole_pairs(
    w: &mut W,
    dims: &List<Ref<Dimension>>,
    subs: &List<Ref<Sub>>,
    offset: &str,
    level: i32,
    base: &str,
    row_expr: &str,
    n_cols: &str,
    var_index: i32,
    ctx: &Context,
    pre: &mut W,
    d: &mut Decls,
) -> Result<()> {
    if subs.is_empty() {
        let col = temp_decl("modelica_integer", d)?;
        wr!(w;
            &col, " = (modelica_integer)(", base, ") + (", offset, ");\n"
            "if (", &col, " >= 0 && ", &col, " < (modelica_integer)(", n_cols, ")) { addSparsePair(&_sp_pairs, ",
            &col, ", ", row_expr, "); }"
        );
    } else if let ListNode::Cons { head: x, tail: rest } = &**subs
        && let Sub::WHOLEDIM { .. } = &**x
    {
        let sz = dimension(&listHead(dims.clone())?, ctx, pre, d)?;
        let w_ = cat!("_wi", var_index, "_", level);
        wr!(w;
            "{\n",
            in 2 {
                "modelica_integer ", &w_, ";\n"
                "for (", &w_, " = 0; ", &w_, " < (modelica_integer)(", &sz, "); ", &w_, "++) {\n",
                in 2 {
                    @index_whole_pairs(
                        &L::restOrEmpty(dims.clone())?, rest,
                        &cat!("(", offset, ") * (modelica_integer)(", &sz, ") + ", &w_), level + 1, base, row_expr,
                        n_cols, var_index, ctx, pre, d
                    ),
                    SNL
                },
                "}\n"
            },
            "}"
        );
    } else if let ListNode::Cons { head: x, tail: rest } = &**subs
        && let Sub::INDEX { exp: idx_exp } = &**x
    {
        let sz = dimension(&listHead(dims.clone())?, ctx, pre, d)?;
        let idx = dae_subscript_exp(idx_exp, ctx, pre, d)?;
        index_whole_pairs(
            w,
            &L::restOrEmpty(dims.clone())?,
            rest,
            &cat!("(", offset, ") * (modelica_integer)(", &sz, ") + ((", &idx, ") - 1)"),
            level,
            base,
            row_expr,
            n_cols,
            var_index,
            ctx,
            pre,
            d,
        )?;
    } else {
        wr!(w; error("indexWholePairs: unexpected subscript")?);
    }
    Ok(())
}

/// C condition: every index subscript is within its dimension.
pub(crate) fn index_subs_in_bounds(
    dims: &List<Ref<Dimension>>,
    subs: &List<Ref<Sub>>,
    ctx: &Context,
    pre: &mut W,
    d: &mut Decls,
) -> Result<Str> {
    if let ListNode::Cons {
        head: sub,
        tail: sub_rest,
    } = &**subs
        && let Sub::INDEX { .. } = &**sub
    {
        let rest = index_subs_in_bounds(&L::restOrEmpty(dims.clone())?, sub_rest, ctx, pre, d)?;
        let dim1 = dimension(&listHead(dims.clone())?, ctx, pre, d)?;
        let sub1 = dae_subscript(sub, ctx, pre, d)?;
        Ok(cat!("(", &sub1, ") >= 1 && (", &sub1, ") <= (", &dim1, ") && ", &rest).into())
    } else if let ListNode::Cons {
        head: _,
        tail: sub_rest,
    } = &**subs
    {
        index_subs_in_bounds(&L::restOrEmpty(dims.clone())?, sub_rest, ctx, pre, d)
    } else {
        Ok("1".into())
    }
}
