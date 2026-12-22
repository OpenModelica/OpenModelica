//! The equations as comments in the C code.

use super::prelude::*;

pub(crate) fn file_name_prefix(sc: &Ref<SimCode::SimCode>) -> Result<ArcStr> {
    Ok(sc.fileNamePrefix.clone())
}

pub(crate) fn equation_index(eq: &Ref<Eq>) -> Result<String> {
    match &**eq {
        Eq::SES_RESIDUAL { index, .. }
        | Eq::SES_FOR_RESIDUAL { index, .. }
        | Eq::SES_GENERIC_RESIDUAL { index, .. }
        | Eq::SES_SIMPLE_ASSIGN { index, .. }
        | Eq::SES_SIMPLE_ASSIGN_CONSTRAINTS { index, .. }
        | Eq::SES_ARRAY_CALL_ASSIGN { index, .. }
        | Eq::SES_RESIZABLE_ASSIGN { index, .. }
        | Eq::SES_GENERIC_ASSIGN { index, .. }
        | Eq::SES_ENTWINED_ASSIGN { index, .. }
        | Eq::SES_IFEQUATION { index, .. }
        | Eq::SES_ALGORITHM { index, .. }
        | Eq::SES_INVERSE_ALGORITHM { index, .. } => Ok(istr(*index)),
        Eq::SES_LINEAR { lSystem: ls, .. } => Ok(istr(ls.index)),
        Eq::SES_NONLINEAR { nlSystem: nls, .. } => Ok(istr(nls.index)),
        Eq::SES_MIXED { index, .. }
        | Eq::SES_WHEN { index, .. }
        | Eq::SES_FOR_LOOP { index, .. }
        | Eq::SES_FOR_EQUATION { index, .. } => Ok(istr(*index)),
        Eq::SES_ALIAS { aliasOf, .. } => Ok(istr(*aliasOf)),
    }
}

pub(crate) fn equation_index_alternative_tearing(eq: &Ref<Eq>) -> Result<i32> {
    match &**eq {
        Eq::SES_LINEAR {
            alternativeTearing: Some(at),
            ..
        } => Ok(at.index),
        Eq::SES_NONLINEAR {
            alternativeTearing: Some(at),
            ..
        } => Ok(at.index),
        _ => Ok(0),
    }
}

pub(crate) fn equation_index_general(eq: &Ref<Eq>) -> Result<String> {
    match &**eq {
        Eq::SES_LINEAR {
            alternativeTearing: Some(_),
            ..
        }
        | Eq::SES_NONLINEAR {
            alternativeTearing: Some(_),
            ..
        } => Ok(istr(equation_index_alternative_tearing(eq)?)),
        _ => equation_index(eq),
    }
}

pub(crate) fn dump_eqs(w: &mut W, eqs: &List<Ref<Eq>>) -> Result<()> {
    if config_is(&Flags::OBFUSCATE, "none")? {
        dump_eqs_work(w, eqs)?;
    }
    Ok(())
}

pub(crate) fn dump_eqs_work(w: &mut W, eqs: &List<Ref<Eq>>) -> Result<()> {
    for eq in eqs.iter() {
        match &**eq {
            Eq::SES_RESIDUAL { exp, .. } => {
                wr!(w;
                    "equation index: ", equation_index(eq)?, SNL,
                    "type: RESIDUAL\n",
                    U::escape_c_comments(&exp_str(exp)?)
                );
            }
            Eq::SES_FOR_RESIDUAL { exp, .. } => {
                wr!(w;
                    "equation index: ", equation_index(eq)?, SNL,
                    "type: FOR_RESIDUAL\n",
                    U::escape_c_comments(&exp_str(exp)?)
                );
            }
            Eq::SES_GENERIC_RESIDUAL { exp, .. } => {
                wr!(w;
                    "equation index: ", equation_index(eq)?, SNL,
                    "type: GENERIC_RESIDUAL\n",
                    U::escape_c_comments(&exp_str(exp)?)
                );
            }
            Eq::SES_SIMPLE_ASSIGN { cref: cr, exp, .. } => {
                wr!(w;
                    "equation index: ", equation_index(eq)?, SNL,
                    "type: SIMPLE_ASSIGN\n",
                    U::escape_c_comments(&ExpressionBasics::dumpCrefStr(cr.clone())?), " = ",
                    U::escape_c_comments(&exp_str(exp)?)
                );
            }
            Eq::SES_SIMPLE_ASSIGN_CONSTRAINTS {
                cref: cr, exp, cons, ..
            } => {
                wr!(w;
                    "equation index: ", equation_index(eq)?, SNL,
                    "type: SIMPLE_ASSIGN_CONSTRAINTS\n",
                    U::escape_c_comments(&ExpressionBasics::dumpCrefStr(cr.clone())?), " = ",
                    U::escape_c_comments(&exp_str(exp)?), SNL,
                    "constraints: ", U::escape_c_comments(&dump_constraints(cons)?)
                );
            }
            Eq::SES_ARRAY_CALL_ASSIGN { lhs, exp, .. } if let E::CREF { componentRef, .. } = &**lhs => {
                wr!(w;
                    "equation index: ", equation_index(eq)?, SNL,
                    "type: ARRAY_CALL_ASSIGN\n"
                    "\n",
                    U::escape_c_comments(&ExpressionBasics::dumpCrefStr(componentRef.clone())?), " = ",
                    U::escape_c_comments(&exp_str(exp)?)
                );
            }
            Eq::SES_RESIZABLE_ASSIGN { call_index, .. } => {
                wr!(w;
                    "equation index: ", equation_index(eq)?, SNL,
                    "type: SES_RESIZABLE_ASSIGN call index: ", *call_index
                );
            }
            Eq::SES_GENERIC_ASSIGN { call_index, .. } => {
                wr!(w;
                    "equation index: ", equation_index(eq)?, SNL,
                    "type: SES_GENERIC_ASSIGN call index: ", *call_index
                );
            }
            Eq::SES_ALGORITHM { statements, .. } if statements.is_empty() => {
                w.lit("empty algorithm");
            }
            Eq::SES_ALGORITHM { statements, .. } if !statements.is_empty() => {
                wr!(w;
                    "equation index: ", equation_index(eq)?, SNL,
                    "type: ALGORITHM\n"
                    "\n"
                );
                for stmt in statements.iter() {
                    wr!(w; U::escape_c_comments(&DAEDump::ppStmtStr(stmt.clone(), 2)));
                }
            }
            Eq::SES_INVERSE_ALGORITHM { statements, .. } if !statements.is_empty() => {
                wr!(w;
                    "equation index: ", equation_index(eq)?, SNL,
                    "type: INVERSE ALGORITHM\n"
                    "\n"
                );
                for stmt in statements.iter() {
                    wr!(w; U::escape_c_comments(&DAEDump::ppStmtStr(stmt.clone(), 2)));
                }
            }
            Eq::SES_LINEAR { lSystem: ls, .. } => {
                wr!(w;
                    "equation index: ", equation_index(eq)?, SNL,
                    "type: LINEAR\n"
                    "\n"
                );
                w.try_lines(ls.vars.iter(), |w, it| {
                    wr!(w;
                        "<var>", U::escape_c_comments(&ExpressionBasics::dumpCrefStr(it.name.clone())?), "</var>"
                    );
                    Ok(())
                })?;
                wr!(w; SNL, "<row>\n");
                w.try_indent(2, |w| {
                    w.try_lines(ls.beqs.iter(), |w, exp| {
                        wr!(w; "<cell>", U::escape_c_comments(&exp_str(exp)?), "</cell>");
                        Ok(())
                    })?;
                    w.nl();
                    Ok(())
                })?;
                wr!(w; "</row>\n" "<matrix>\n");
                w.try_indent(2, |w| {
                    for (i1, i2, eq) in ls.simJac.iter() {
                        wr!(w; "<cell row=\"", *i1, "\" col=\"", *i2, "\">\n");
                        w.try_indent(2, |w| {
                            match &**eq {
                                Eq::SES_RESIDUAL { exp, .. }
                                | Eq::SES_FOR_RESIDUAL { exp, .. }
                                | Eq::SES_GENERIC_RESIDUAL { exp, .. } => {
                                    wr!(w; "<residual>", U::escape_c_comments(&exp_str(exp)?), "</residual>");
                                }
                                _ => {}
                            }
                            w.soft_nl();
                            Ok(())
                        })?;
                        w.lit("</cell>");
                    }
                    w.soft_nl();
                    Ok(())
                })?;
                w.lit("</matrix>");
            }
            Eq::SES_NONLINEAR { nlSystem: nls, .. } => {
                wr!(w;
                    "equation index: ", equation_index(eq)?, SNL,
                    "indexNonlinear: ", nls.indexNonLinearSystem, SNL,
                    "type: NONLINEAR\n"
                    "\n"
                    "vars: {"
                );
                w.try_iter(nls.crefs.iter(), ", ", |w, cr| {
                    wr!(w; U::escape_c_comments(&ExpressionBasics::dumpCrefStr(cr.clone())?));
                    Ok(())
                })?;
                wr!(w; "}\n" "eqns: {", join(nls.eqs.iter(), ", ", |eq| equation_index(eq))?, "}");
            }
            Eq::SES_MIXED {
                cont,
                discEqs,
                discVars,
                ..
            } => {
                wr!(w;
                    "equation index: ", equation_index(eq)?, SNL,
                    "type: MIXED\n"
                    "\n",
                    @dump_eqs(&L::fill(cont.clone(), 1)), SNL,
                    @dump_eqs(discEqs), "\n"
                    "\n"
                    "<mixed>\n"
                );
                w.try_indent(2, |w| {
                    wr!(w; "<continuous index=\"", equation_index(cont)?, "\" />\n");
                    w.try_iter(discVars.iter(), ",", |w, it| {
                        wr!(w;
                            "<var>", U::escape_c_comments(&ExpressionBasics::dumpCrefStr(it.name.clone())?),
                            "</var>"
                        );
                        Ok(())
                    })?;
                    w.soft_nl();
                    for eq in discEqs.iter() {
                        wr!(w; "<discrete index=\"", equation_index(eq)?, "\" />");
                    }
                    w.soft_nl();
                    Ok(())
                })?;
                w.lit("</mixed>");
            }
            Eq::SES_WHEN {
                whenStmtLst,
                conditions,
                ..
            } => {
                let body = text(|w| dump_when_ops(w, whenStmtLst))?;
                wr!(w;
                    "equation index: ", equation_index(eq)?, SNL,
                    "type: WHEN\n"
                    "\n"
                    "when {"
                );
                w.try_iter(conditions.iter(), ", ", |w, cond| {
                    wr!(w; U::escape_c_comments(&ExpressionBasics::dumpCrefStr(cond.clone())?));
                    Ok(())
                })?;
                wr!(w;
                    "} then\n",
                    in 2 { &body, SNL },
                    "end when;"
                );
            }
            Eq::SES_IFEQUATION {
                ifbranches, elsebranch, ..
            } => {
                let branches = text(|w| {
                    for (_, eqs) in ifbranches.iter() {
                        dump_eqs(w, eqs)?;
                    }
                    Ok(())
                })?;
                let elsebr = text(|w| dump_eqs(w, elsebranch))?;
                wr!(w;
                    "equation index: ", equation_index(eq)?, SNL,
                    "type: IFEQUATION\n"
                    "\n",
                    &branches, SNL,
                    &elsebr
                );
            }
            Eq::SES_FOR_LOOP {
                iter,
                startIt,
                endIt,
                cref: cr,
                exp,
                ..
            } => {
                let forstatement = txt!(
                    "for ", U::escape_c_comments(&exp_str(iter)?), " in ", U::escape_c_comments(&exp_str(startIt)?),
                    " : ", U::escape_c_comments(&exp_str(endIt)?),
                    in 1 { "loop\n" },
                    in 2 {
                        U::escape_c_comments(&ExpressionBasics::dumpCrefStr(cr.clone())?), " = ",
                        U::escape_c_comments(&exp_str(exp)?), "; "
                    },
                    "end for"
                );
                wr!(w;
                    "equation index: ", equation_index(eq)?, SNL,
                    "type: FOR_LOOP\n",
                    &forstatement
                );
            }
            Eq::SES_FOR_EQUATION {
                iter,
                startIt,
                endIt,
                body,
                ..
            } => {
                let forstatement = txt!(
                    "for ", U::escape_c_comments(&exp_str(iter)?), " in ", U::escape_c_comments(&exp_str(startIt)?),
                    " : ", U::escape_c_comments(&exp_str(endIt)?),
                    in 1 { "loop\n" },
                    in 2 { @dump_eqs(body), ";" },
                    "end for"
                );
                wr!(w;
                    "equation index: ", equation_index(eq)?, SNL,
                    "type: FOR_EQUATION\n",
                    &forstatement
                );
            }
            Eq::SES_ALIAS { aliasOf, .. } => {
                wr!(w;
                    "equation index: ", equation_index(eq)?, SNL,
                    "type: ALIAS\n",
                    in 2 { "alias of ", *aliasOf }
                );
            }
            Eq::SES_ENTWINED_ASSIGN { single_calls, .. } => {
                wr!(w;
                    "equation index: ", equation_index(eq)?, SNL,
                    "type: ENTWINED_ASSIGN\n",
                    in 2 { @dump_eqs(single_calls) }
                );
            }
            _ => {
                w.lit("unknown equation");
            }
        }
    }
    Ok(())
}

pub(crate) fn dump_constraints(cons: &List<DAE::Constraint>) -> Result<String> {
    join(cons.iter(), ", ", |con| match con {
        DAE::Constraint::CONSTRAINT_DT {
            constraint: c,
            localCon: true,
        } => Ok(cat!(exp_str(c)?, " (local)")),
        DAE::Constraint::CONSTRAINT_DT {
            constraint: c,
            localCon: false,
        } => Ok(cat!(exp_str(c)?, " (global)")),
        _ => Ok(String::new()),
    })
}

pub(crate) fn dump_when_ops(w: &mut W, when_ops: &List<WhenOperator>) -> Result<()> {
    if when_ops.is_empty() {
    } else if let ListNode::Cons {
        head: WhenOperator::ASSIGN { left, right, .. },
        tail: rest,
    } = &**when_ops
        && let E::CREF { componentRef, .. } = &**left
    {
        let restbody = text(|w| dump_when_ops(w, rest))?;
        wr!(w;
            ExpressionBasics::dumpCrefStr(componentRef.clone())?, " = ", U::escape_c_comments(&exp_str(right)?),
            ";\n",
            &restbody
        );
    } else if let ListNode::Cons {
        head: WhenOperator::ASSIGN { left, right, .. },
        tail: rest,
    } = &**when_ops
    {
        let restbody = text(|w| dump_when_ops(w, rest))?;
        wr!(w; exp_str(left)?, " = ", U::escape_c_comments(&exp_str(right)?), ";\n", &restbody);
    } else if let ListNode::Cons {
        head: WhenOperator::REINIT { stateVar, value, .. },
        tail: rest,
    } = &**when_ops
    {
        let restbody = text(|w| dump_when_ops(w, rest))?;
        wr!(w;
            "reinit(", ExpressionBasics::dumpCrefStr(stateVar.clone())?, ",  ",
            U::escape_c_comments(&exp_str(value)?), ");\n",
            &restbody
        );
    } else if let ListNode::Cons {
        head:
            WhenOperator::ASSERT {
                condition,
                message,
                level,
                ..
            },
        tail: rest,
    } = &**when_ops
    {
        let restbody = text(|w| dump_when_ops(w, rest))?;
        wr!(w;
            "assert(", U::escape_c_comments(&exp_str(condition)?), ", ", U::escape_c_comments(&exp_str(message)?),
            ", ", U::escape_c_comments(&exp_str(level)?), ");\n",
            &restbody
        );
    } else if let ListNode::Cons {
        head: WhenOperator::TERMINATE { message, .. },
        tail: rest,
    } = &**when_ops
    {
        let restbody = text(|w| dump_when_ops(w, rest))?;
        wr!(w; "terminate(", U::escape_c_comments(&exp_str(message)?), ")%>);\n", &restbody);
    } else if let ListNode::Cons {
        head: WhenOperator::NORETCALL { exp, .. },
        tail: rest,
    } = &**when_ops
    {
        let restbody = text(|w| dump_when_ops(w, rest))?;
        wr!(w; "noReturnCall(", U::escape_c_comments(&exp_str(exp)?), ")%>);\n", &restbody);
    } else {
        wr!(w; error("dumpEqs: Unknown equation")?);
    }
    Ok(())
}

pub(crate) fn dump_eqs_alternative_tearing(w: &mut W, eqs: &List<Ref<Eq>>) -> Result<()> {
    if config_is(&Flags::OBFUSCATE, "none")? {
        dump_eqs_alternative_tearing_work(w, eqs)?;
    }
    Ok(())
}

pub(crate) fn dump_eqs_alternative_tearing_work(w: &mut W, eqs: &List<Ref<Eq>>) -> Result<()> {
    for eq in eqs.iter() {
        match &**eq {
            Eq::SES_LINEAR {
                alternativeTearing: Some(at),
                ..
            } => {
                wr!(w;
                    "equation index: ", equation_index_alternative_tearing(eq)?, SNL,
                    "type: LINEAR\n"
                    "\n"
                );
                w.try_lines(at.vars.iter(), |w, it| {
                    wr!(w; "<var>", ExpressionBasics::dumpCrefStr(it.name.clone())?, "</var>");
                    Ok(())
                })?;
                wr!(w; SNL, "<row>\n");
                w.try_indent(2, |w| {
                    w.try_lines(at.beqs.iter(), |w, exp| {
                        wr!(w; "<cell>", U::escape_c_comments(&exp_str(exp)?), "</cell>");
                        Ok(())
                    })?;
                    w.nl();
                    Ok(())
                })?;
                wr!(w; "</row>\n" "<matrix>\n");
                w.try_indent(2, |w| {
                    for (i1, i2, eq) in at.simJac.iter() {
                        wr!(w; "<cell row=\"", *i1, "\" col=\"", *i2, "\">\n");
                        w.try_indent(2, |w| {
                            match &**eq {
                                Eq::SES_RESIDUAL { exp, .. }
                                | Eq::SES_FOR_RESIDUAL { exp, .. }
                                | Eq::SES_GENERIC_RESIDUAL { exp, .. } => {
                                    wr!(w; "<residual>", U::escape_c_comments(&exp_str(exp)?), "</residual>");
                                }
                                _ => {}
                            }
                            w.soft_nl();
                            Ok(())
                        })?;
                        w.lit("</cell>");
                    }
                    w.soft_nl();
                    Ok(())
                })?;
                wr!(w;
                    "</matrix>\n"
                    "\n"
                    "This is the alternative tearing set with casual solvability rules.\n"
                    "If it fails, this function will call the strict tearing set."
                );
            }
            Eq::SES_NONLINEAR {
                alternativeTearing: Some(at),
                ..
            } => {
                wr!(w;
                    "equation index: ", equation_index_alternative_tearing(eq)?, SNL,
                    "indexNonlinear: ", at.indexNonLinearSystem, SNL,
                    "type: NONLINEAR\n"
                    "\n"
                    "vars: {", join(at.crefs.iter(), ", ", |cr| Ok(ExpressionBasics::dumpCrefStr(cr.clone())?))?,
                    "}\n"
                    "eqns: {", join(at.eqs.iter(), ", ", |eq| equation_index(eq))?, "}\n"
                    "\n"
                    "This is the alternative tearing set with casual solvability rules.\n"
                    "If it fails, this function will call the strict tearing set."
                );
            }
            _ => {
                w.lit("unknown equation");
            }
        }
    }
    Ok(())
}
