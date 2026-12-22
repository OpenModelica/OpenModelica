//! The equations as comments.

use super::common::*;
use metamodelica::{List, Ref, Result};
use openmodelica_backend_types::BackendDAE;
use openmodelica_frontend_base::DAEDump;
use openmodelica_frontend_dump::ExpressionBasics;
use openmodelica_frontend_types::DAE;
use openmodelica_simcode_types::SimCode::SimEqSystem;
use openmodelica_text_writer::{TextWriter, wr};
use openmodelica_util::Flags;

type W = TextWriter;

/// `/*` becomes `(*` and `*/` becomes `*)`.
fn escape_c_comments(w: &mut W, s: &str) {
    if !s.contains("/*") && !s.contains("*/") {
        w.s(s);
        return;
    }
    w.s(&s.replace("/*", "(*").replace("*/", "*)"));
}

fn esc_exp(w: &mut W, e: &Ref<DAE::Exp>) -> Result<()> {
    escape_c_comments(w, &exp_str(e)?);
    Ok(())
}

fn esc_cref(w: &mut W, cr: &Ref<DAE::ComponentRef>) -> Result<()> {
    escape_c_comments(w, &ExpressionBasics::dumpCrefStr(cr.clone())?);
    Ok(())
}

fn index(w: &mut W, eq: &SimEqSystem) -> Result<()> {
    w.lit("equation index: ");
    w.int(equation_index(eq)?);
    w.soft_nl();
    Ok(())
}

pub(crate) fn dump_eqs<'a>(w: &mut W, eqs: impl IntoIterator<Item = &'a SimEqSystem>) -> Result<()> {
    if Flags::getConfigString(Flags::OBFUSCATE.clone())? != "none" {
        return Ok(());
    }
    for eq in eqs {
        dump_eq(w, eq)?;
    }
    Ok(())
}

fn dump_eqs_list(w: &mut W, eqs: &List<Ref<SimEqSystem>>) -> Result<()> {
    dump_eqs(w, eqs.iter().map(|e| &**e))
}

fn dump_eq(w: &mut W, eq: &SimEqSystem) -> Result<()> {
    use SimEqSystem as S;
    match eq {
        S::SES_RESIDUAL { exp, .. } => {
            index(w, eq)?;
            w.lit("type: RESIDUAL\n");
            esc_exp(w, exp)?;
        }
        S::SES_FOR_RESIDUAL { exp, .. } => {
            index(w, eq)?;
            w.lit("type: FOR_RESIDUAL\n");
            esc_exp(w, exp)?;
        }
        S::SES_GENERIC_RESIDUAL { exp, .. } => {
            index(w, eq)?;
            w.lit("type: GENERIC_RESIDUAL\n");
            esc_exp(w, exp)?;
        }
        S::SES_SIMPLE_ASSIGN { cref, exp, .. } => {
            index(w, eq)?;
            w.lit("type: SIMPLE_ASSIGN\n");
            esc_cref(w, cref)?;
            w.lit(" = ");
            esc_exp(w, exp)?;
        }
        S::SES_SIMPLE_ASSIGN_CONSTRAINTS { cref, exp, cons, .. } => {
            index(w, eq)?;
            w.lit("type: SIMPLE_ASSIGN_CONSTRAINTS\n");
            esc_cref(w, cref)?;
            w.lit(" = ");
            esc_exp(w, exp)?;
            w.soft_nl();
            w.lit("constraints: ");
            let mut c = W::buffer();
            dump_constraints(&mut c, cons)?;
            escape_c_comments(w, &c.into_string());
        }
        S::SES_ARRAY_CALL_ASSIGN { lhs, exp, .. } => {
            let DAE::Exp::CREF { componentRef, .. } = &**lhs else {
                w.lit("unknown equation");
                return Ok(());
            };
            index(w, eq)?;
            w.lit("type: ARRAY_CALL_ASSIGN\n\n");
            esc_cref(w, componentRef)?;
            w.lit(" = ");
            esc_exp(w, exp)?;
        }
        S::SES_RESIZABLE_ASSIGN { call_index, .. } => {
            index(w, eq)?;
            w.lit("type: SES_RESIZABLE_ASSIGN call index: ");
            w.int(*call_index);
        }
        S::SES_GENERIC_ASSIGN { call_index, .. } => {
            index(w, eq)?;
            w.lit("type: SES_GENERIC_ASSIGN call index: ");
            w.int(*call_index);
        }
        S::SES_ALGORITHM { statements, .. } if statements.is_empty() => w.lit("empty algorithm"),
        S::SES_ALGORITHM { statements, .. } | S::SES_INVERSE_ALGORITHM { statements, .. } if !statements.is_empty() => {
            index(w, eq)?;
            w.lit(if matches!(eq, S::SES_ALGORITHM { .. }) {
                "type: ALGORITHM\n\n"
            } else {
                "type: INVERSE ALGORITHM\n\n"
            });
            for s in statements.iter() {
                escape_c_comments(w, &DAEDump::ppStmtStr(s.clone(), 2));
            }
        }
        S::SES_LINEAR { lSystem, .. } => {
            index(w, eq)?;
            w.lit("type: LINEAR\n\n");
            w.try_iter(lSystem.vars.iter(), "\n", |w, v| {
                w.lit("<var>");
                esc_cref(w, &v.name)?;
                w.lit("</var>");
                Ok(())
            })?;
            w.soft_nl();
            w.lit("<row>\n");
            w.indent(2, |w| -> Result<()> {
                w.try_iter(lSystem.beqs.iter(), "\n", |w, e| {
                    w.lit("<cell>");
                    esc_exp(w, e)?;
                    w.lit("</cell>");
                    Ok(())
                })?;
                w.nl();
                Ok(())
            })?;
            w.lit("</row>\n<matrix>\n");
            w.indent(2, |w| -> Result<()> {
                for (i1, i2, e) in lSystem.simJac.iter() {
                    wr!(w; "<cell row=\"", *i1, "\" col=\"", *i2, "\">\n");
                    w.indent(2, |w| -> Result<()> {
                        match &**e {
                            S::SES_RESIDUAL { exp, .. }
                            | S::SES_FOR_RESIDUAL { exp, .. }
                            | S::SES_GENERIC_RESIDUAL { exp, .. } => {
                                w.lit("<residual>");
                                esc_exp(w, exp)?;
                                w.lit("</residual>");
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
        S::SES_NONLINEAR { nlSystem, .. } => {
            index(w, eq)?;
            w.lit("indexNonlinear: ");
            w.int(nlSystem.indexNonLinearSystem);
            w.soft_nl();
            w.lit("type: NONLINEAR\n\nvars: {");
            w.try_iter(nlSystem.crefs.iter(), ", ", |w, cr| esc_cref(w, cr))?;
            w.lit("}\neqns: {");
            w.try_iter(nlSystem.eqs.iter(), ", ", |w, e| {
                w.int(equation_index(e)?);
                Ok(())
            })?;
            w.lit("}");
        }
        S::SES_MIXED {
            cont,
            discEqs,
            discVars,
            ..
        } => {
            index(w, eq)?;
            w.lit("type: MIXED\n\n");
            dump_eqs(w, [&**cont])?;
            w.soft_nl();
            dump_eqs_list(w, discEqs)?;
            w.lit("\n\n<mixed>\n");
            w.indent(2, |w| -> Result<()> {
                w.lit("<continuous index=\"");
                w.int(equation_index(cont)?);
                w.lit("\" />\n");
                w.try_iter(discVars.iter(), ",", |w, v| {
                    w.lit("<var>");
                    esc_cref(w, &v.name)?;
                    w.lit("</var>");
                    Ok(())
                })?;
                w.soft_nl();
                for e in discEqs.iter() {
                    w.lit("<discrete index=\"");
                    w.int(equation_index(e)?);
                    w.lit("\" />");
                }
                w.soft_nl();
                Ok(())
            })?;
            w.lit("</mixed>");
        }
        S::SES_WHEN {
            whenStmtLst,
            conditions,
            ..
        } => {
            let mut body = W::buffer();
            dump_when_ops(&mut body, whenStmtLst.iter())?;
            index(w, eq)?;
            w.lit("type: WHEN\n\nwhen {");
            w.try_iter(conditions.iter(), ", ", |w, c| esc_cref(w, c))?;
            w.lit("} then\n");
            w.indent(2, |w| {
                w.put(&body);
                w.soft_nl();
            });
            w.lit("end when;");
        }
        S::SES_IFEQUATION {
            ifbranches, elsebranch, ..
        } => {
            let mut branches = W::buffer();
            for (_, eqs) in ifbranches.iter() {
                dump_eqs_list(&mut branches, eqs)?;
            }
            let mut elsebr = W::buffer();
            dump_eqs_list(&mut elsebr, elsebranch)?;
            index(w, eq)?;
            w.lit("type: IFEQUATION\n\n");
            w.put(&branches);
            w.soft_nl();
            w.put(&elsebr);
        }
        S::SES_FOR_LOOP {
            iter,
            startIt,
            endIt,
            cref,
            exp,
            ..
        } => {
            let mut f = W::buffer();
            for_head(&mut f, iter, startIt, endIt)?;
            f.indent(2, |f| -> Result<()> {
                esc_cref(f, cref)?;
                f.lit(" = ");
                esc_exp(f, exp)?;
                f.lit("; ");
                Ok(())
            })?;
            f.lit("end for");
            index(w, eq)?;
            w.lit("type: FOR_LOOP\n");
            w.put(&f);
        }
        S::SES_FOR_EQUATION {
            iter,
            startIt,
            endIt,
            body,
            ..
        } => {
            let mut f = W::buffer();
            for_head(&mut f, iter, startIt, endIt)?;
            f.indent(2, |f| -> Result<()> {
                dump_eqs_list(f, body)?;
                f.lit(";");
                Ok(())
            })?;
            f.lit("end for");
            index(w, eq)?;
            w.lit("type: FOR_EQUATION\n");
            w.put(&f);
        }
        S::SES_ALIAS { aliasOf, .. } => {
            index(w, eq)?;
            w.lit("type: ALIAS\n");
            w.indent(2, |w| {
                w.lit("alias of ");
                w.int(*aliasOf);
            });
        }
        S::SES_ENTWINED_ASSIGN { single_calls, .. } => {
            index(w, eq)?;
            w.lit("type: ENTWINED_ASSIGN\n");
            w.indent(2, |w| dump_eqs_list(w, single_calls))?;
        }
        _ => w.lit("unknown equation"),
    }
    Ok(())
}

fn for_head(f: &mut W, iter: &Ref<DAE::Exp>, start: &Ref<DAE::Exp>, end: &Ref<DAE::Exp>) -> Result<()> {
    f.lit("for ");
    esc_exp(f, iter)?;
    f.lit(" in ");
    esc_exp(f, start)?;
    f.lit(" : ");
    esc_exp(f, end)?;
    f.indent(1, |f| {
        f.lit("loop");
        f.nl();
    });
    Ok(())
}

fn dump_constraints(w: &mut W, cons: &List<DAE::Constraint>) -> Result<()> {
    w.try_iter(cons.iter(), ", ", |w, c| {
        if let DAE::Constraint::CONSTRAINT_DT { constraint, localCon } = c {
            w.s(&exp_str(constraint)?);
            w.lit(if *localCon { " (local)" } else { " (global)" });
        }
        Ok(())
    })
}

fn dump_when_ops<'a>(w: &mut W, mut ops: impl Iterator<Item = &'a BackendDAE::WhenOperator>) -> Result<()> {
    use BackendDAE::WhenOperator as O;
    let Some(op) = ops.next() else {
        return Ok(());
    };
    let mut rest = W::buffer();
    dump_when_ops(&mut rest, ops)?;
    match op {
        O::ASSIGN { left, right, .. } => {
            if let DAE::Exp::CREF { componentRef, .. } = &**left {
                w.s(&ExpressionBasics::dumpCrefStr(componentRef.clone())?);
            } else {
                w.s(&exp_str(left)?);
            }
            w.lit(" = ");
            esc_exp(w, right)?;
            w.lit(";\n");
        }
        O::REINIT { stateVar, value, .. } => {
            w.lit("reinit(");
            w.s(&ExpressionBasics::dumpCrefStr(stateVar.clone())?);
            w.lit(",  ");
            esc_exp(w, value)?;
            w.lit(");\n");
        }
        O::ASSERT {
            condition,
            message,
            level,
            ..
        } => {
            w.lit("assert(");
            esc_exp(w, condition)?;
            w.lit(", ");
            esc_exp(w, message)?;
            w.lit(", ");
            esc_exp(w, level)?;
            w.lit(");\n");
        }
        O::TERMINATE { message, .. } => {
            w.lit("terminate(");
            esc_exp(w, message)?;
            w.lit(")%>);\n");
        }
        O::NORETCALL { exp, .. } => {
            w.lit("noReturnCall(");
            esc_exp(w, exp)?;
            w.lit(")%>);\n");
        }
    }
    w.put(&rest);
    Ok(())
}
