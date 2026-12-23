//! Algorithm statements.

use super::common::*;
use super::model::flag;
use metamodelica::{List, Ref, Result, SourceInfo};
use openmodelica_frontend_base::{Algorithm, ComponentReference};
use openmodelica_frontend_dump::ElementSource;
use openmodelica_frontend_types::{ClassInf, DAE};
use openmodelica_simcode_types::SimCodeFunction::Context;
use openmodelica_text_writer::{TextWriter, wr};
use openmodelica_util::{Error, Flags, System};

use DAE::Exp as E;
use DAE::Statement as S;
use DAE::Type as T;

type W = TextWriter;

pub(crate) fn modelica_line(w: &mut W, info: &SourceInfo) -> Result<()> {
    if info.columnNumberStart == 0 {
        w.lit("/* Dummy Line */");
    } else if flag(&Flags::GEN_DEBUG_SYMBOLS)? {
        w.lit("/*#modelicaLine ");
        w.s(&Error::infoStr(info)?);
        w.lit("*/");
    }
    Ok(())
}

pub(crate) fn end_modelica_line(w: &mut W) -> Result<()> {
    if flag(&Flags::GEN_DEBUG_SYMBOLS)? {
        w.lit("/*#endModelicaLine*/");
    }
    Ok(())
}

pub(crate) fn enclose_in_parentheses(w: &mut W, s: &str) {
    if s.starts_with('(') {
        w.s(s);
    } else {
        w.lit("(");
        w.s(s);
        w.lit(")");
    }
}

pub(crate) fn iterator_name(name: &str) -> String {
    format!("{}_", System::unquoteIdentifier(name.into()))
}

pub(crate) fn exp_type(ty: &T, is_array: bool) -> Result<String> {
    if is_array {
        Ok(format!("expType_SimArray0<{}>_NOT_YET", exp_type_short(ty)?))
    } else {
        exp_type_short(ty)
    }
}

impl Gen<'_> {
    pub(crate) fn statements(&mut self, w: &mut W, stmts: &List<Ref<S>>, ctx: &Context, decls: &mut W) -> Result<()> {
        w.try_iter(stmts.iter(), "\n", |w, s| self.statement(w, s, ctx, decls))
    }

    pub(crate) fn statement(&mut self, w: &mut W, stmt: &Ref<S>, ctx: &Context, decls: &mut W) -> Result<()> {
        let mut res = W::buffer();
        let r = &mut res;
        match &**stmt {
            S::STMT_ASSIGN { .. } => self.stmt_assign(r, stmt, ctx, decls)?,
            S::STMT_ASSIGN_ARR { exp, lhs, .. } if matches!(&**lhs, E::CREF { .. }) => {
                let mut pre = W::buffer();
                let exp_part = self.exp(exp, ctx, &mut pre, decls)?;
                let dest = self.exp_cref(true, lhs, ctx, &mut pre, decls)?;
                r.put(&pre);
                r.soft_nl();
                wr!(r; dest, ".assign(", exp_part, ");");
            }
            S::STMT_ASSIGN_ARR { .. } => {}
            S::STMT_TUPLE_ASSIGN { .. } => self.alg_stmt_tuple_assign(r, stmt, ctx, decls)?,
            S::STMT_IF {
                exp,
                statementLst,
                else_,
                ..
            } => {
                let mut pre = W::buffer();
                let cond = self.exp(exp, ctx, &mut pre, decls)?;
                r.put(&pre);
                r.soft_nl();
                r.lit("if ");
                enclose_in_parentheses(r, &cond);
                r.lit(" {\n");
                r.indent(2, |r| -> Result<()> {
                    self.statements(r, statementLst, ctx, decls)?;
                    r.soft_nl();
                    Ok(())
                })?;
                r.lit("}\n");
                self.else_expr(r, else_, ctx, decls)?;
            }
            S::STMT_FOR { range, .. } if matches!(&**range, E::RANGE { .. }) => {
                self.stmt_for_range(r, stmt, ctx, decls)?
            }
            S::STMT_FOR {
                type_,
                iterIsArray,
                statementLst,
                range,
                iter,
                ..
            } => {
                let iter_type = exp_type(type_, *iterIsArray)?;
                let mut body = W::buffer();
                self.statements(&mut body, statementLst, ctx, decls)?;
                let iter_name = iterator_name(iter);
                let mut pre = W::buffer();
                let mut tmp = W::buffer();
                let evar = self.exp(range, ctx, &mut pre, &mut tmp)?;
                r.put(&pre);
                r.soft_nl();
                wr!(r; "FOREACH(", iter_type, " ", iter_name, ", ", evar, ") {\n");
                r.indent(2, |r| {
                    r.put(&body);
                    r.soft_nl();
                });
                r.lit("}");
            }
            S::STMT_WHILE { exp, statementLst, .. } => {
                let mut pre = W::buffer();
                let var = self.exp(exp, ctx, &mut pre, decls)?;
                r.lit("while (1) {\n");
                r.indent(2, |r| -> Result<()> {
                    r.put(&pre);
                    r.soft_nl();
                    wr!(r; "if (!", var, ") break;\n");
                    self.statements(r, statementLst, ctx, decls)?;
                    r.soft_nl();
                    Ok(())
                })?;
                r.lit("}");
            }
            S::STMT_ASSERT {
                source,
                cond,
                msg,
                level,
            } => {
                self.assert_common(r, cond, msg, level, ctx, decls, &source.info)?;
            }
            S::STMT_TERMINATE { msg, .. } => {
                let mut pre = W::buffer();
                self.exp(msg, ctx, &mut pre, decls)?;
                r.put(&pre);
                r.soft_nl();
                r.lit("_terminate=true;");
            }
            S::STMT_WHEN { .. } => {
                if let Context::SIMULATION_CONTEXT { .. } = ctx {
                    self.stmt_when(r, stmt, ctx, decls)?;
                }
            }
            S::STMT_BREAK { .. } => {
                r.lit("break;");
                r.nl();
            }
            S::STMT_CONTINUE { .. } => {
                r.lit("continue;");
                r.nl();
            }
            S::STMT_RETURN { .. } => r.lit("break;/*Todo stmt return*/"),
            S::STMT_NORETCALL { exp, .. } => {
                let mut pre = W::buffer();
                let exp_part = self.exp(exp, ctx, &mut pre, decls)?;
                r.lit("//No retcall\n");
                r.put(&pre);
                r.soft_nl();
                wr!(r; exp_part, ";");
            }
            S::STMT_REINIT { var, value, .. } => {
                let mut pre = W::buffer();
                let e1 = self.exp(var, ctx, &mut pre, decls)?;
                let e2 = self.exp(value, ctx, &mut pre, decls)?;
                wr!(r; "_discrete_events->save(", e1, ",", e1, ");\n");
                r.indent(1, |r| {
                    r.put(&pre);
                    r.soft_nl();
                });
                wr!(r; e1, " = ", e2, ";");
            }
            _ => return unsupported("algStatement: statement not supported by the C++ target".into()),
        }
        let info = ElementSource::getElementSourceFileInfo(Algorithm::getStatementSource(stmt)?);
        modelica_line(w, &info)?;
        w.soft_nl();
        w.put(&res);
        w.soft_nl();
        end_modelica_line(w)
    }

    fn stmt_assign(&mut self, w: &mut W, stmt: &S, ctx: &Context, decls: &mut W) -> Result<()> {
        let S::STMT_ASSIGN { exp1, exp, .. } = stmt else {
            return Ok(());
        };
        let mut pre = W::buffer();
        match &**exp1 {
            E::CREF { componentRef, .. } if matches!(&**componentRef, DAE::ComponentRef::WILD) => {
                self.exp(exp, ctx, &mut pre, decls)?;
                w.put(&pre);
            }
            E::CREF { ty, .. }
                if matches!(
                    &**ty,
                    T::T_FUNCTION_REFERENCE_VAR { .. } | T::T_FUNCTION_REFERENCE_FUNC { .. }
                ) =>
            {
                let var_part = self.exp_cref(true, exp1, ctx, &mut pre, decls)?;
                let exp_part = self.exp(exp, ctx, &mut pre, decls)?;
                w.put(&pre);
                w.soft_nl();
                wr!(w; var_part, " = (modelica_fnptr) ", exp_part, ";");
            }
            E::CREF { componentRef: cr, ty }
                if matches!(
                    &**ty,
                    T::T_COMPLEX {
                        complexClassType: ClassInf::State::RECORD { .. },
                        ..
                    }
                ) =>
            {
                let T::T_COMPLEX { varLst, .. } = &**ty else {
                    unreachable!()
                };
                let rec = self.exp(exp, ctx, &mut pre, decls)?;
                w.put(&pre);
                w.soft_nl();
                w.try_iter(varLst.iter(), "\n", |w, v| {
                    let name = cref_str(&ComponentReference::makeUntypedCrefIdent(v.name.clone()));
                    let field = ComponentReference::appendStringCref(v.name.clone(), cr)?;
                    if let T::T_ARRAY { .. } = &*v.ty {
                        let mut c = String::new();
                        self.push_context_array_cref(&mut c, &field, ctx);
                        wr!(w; c, ".assign(", rec, ".", name, ");");
                    } else {
                        wr!(w; self.context_cref(&field, ctx)?, " = ", rec, ".", name, ";");
                    }
                    Ok(())
                })?;
            }
            E::CALL { expLst, attr, .. }
                if matches!(
                    &*attr.ty,
                    T::T_COMPLEX {
                        complexClassType: ClassInf::State::RECORD { .. },
                        ..
                    }
                ) =>
            {
                let T::T_COMPLEX { varLst, .. } = &*attr.ty else {
                    unreachable!()
                };
                let rec = self.exp(exp, ctx, &mut pre, decls)?;
                w.put(&pre);
                w.soft_nl();
                let mut lhs = expLst.iter();
                w.try_iter(varLst.iter(), "\n", |w, v| {
                    let Some(e) = lhs.next() else {
                        return unsupported("listGet failed in algStmtAssign".into());
                    };
                    let re = self.exp(e, ctx, &mut pre, decls)?;
                    let name = cref_str(&ComponentReference::makeUntypedCrefIdent(v.name.clone()));
                    wr!(w; re, " = ", rec, ".", name, ";");
                    Ok(())
                })?;
            }
            E::CREF { .. } => {
                let var_part = self.exp_cref(true, exp1, ctx, &mut pre, decls)?;
                let exp_part = self.exp(exp, ctx, &mut pre, decls)?;
                w.put(&pre);
                w.soft_nl();
                wr!(w; var_part, " = ", exp_part, ";");
            }
            E::ASUB { exp: arr, sub } => {
                if self.exp_type_from_exp(exp, 1)? == "metatype" {
                    let (Ok(idx), 1) = (sub.head(), sub.len()) else {
                        return Ok(());
                    };
                    let arr1 = self.exp(arr, ctx, &mut pre, decls)?;
                    let idx1 = self.subscript(idx, ctx, &mut pre, decls)?;
                    let val1 = self.exp(exp, ctx, &mut pre, decls)?;
                    w.put(&pre);
                    w.soft_nl();
                    wr!(w; "arrayUpdate(", arr1, ",", idx1, ",", val1, ");");
                } else {
                    let var_part = self.exp_asub(exp1, ctx, &mut pre, decls)?;
                    let exp_part = self.exp(exp, ctx, &mut pre, decls)?;
                    w.put(&pre);
                    w.soft_nl();
                    wr!(w; var_part, " = ", exp_part, ";");
                }
            }
            _ => {
                let e1 = self.exp(exp1, ctx, &mut pre, decls)?;
                let e2 = self.exp(exp, ctx, &mut pre, decls)?;
                w.put(&pre);
                w.soft_nl();
                wr!(w; e1, " = ", e2, ";");
            }
        }
        Ok(())
    }

    fn else_expr(&mut self, w: &mut W, e: &DAE::Else, ctx: &Context, decls: &mut W) -> Result<()> {
        match e {
            DAE::Else::NOELSE => {}
            DAE::Else::ELSEIF {
                exp,
                statementLst,
                else_,
            } => {
                let mut pre = W::buffer();
                let cond = self.exp(exp, ctx, &mut pre, decls)?;
                w.lit("else {\n");
                w.indent(2, |w| -> Result<()> {
                    w.put(&pre);
                    w.soft_nl();
                    w.lit("if ");
                    enclose_in_parentheses(w, &cond);
                    w.lit(" {\n");
                    w.indent(2, |w| -> Result<()> {
                        self.statements(w, statementLst, ctx, decls)?;
                        w.soft_nl();
                        Ok(())
                    })?;
                    w.lit("}\n");
                    self.else_expr(w, else_, ctx, decls)?;
                    w.soft_nl();
                    Ok(())
                })?;
                w.lit("}");
            }
            DAE::Else::ELSE { statementLst } => {
                w.lit("else {\n");
                w.indent(2, |w| -> Result<()> {
                    self.statements(w, statementLst, ctx, decls)?;
                    w.soft_nl();
                    Ok(())
                })?;
                w.lit("}");
            }
        }
        Ok(())
    }

    fn stmt_when(&mut self, w: &mut W, stmt: &S, ctx: &Context, decls: &mut W) -> Result<()> {
        let S::STMT_WHEN {
            conditions,
            statementLst,
            elseWhen,
            ..
        } = stmt
        else {
            return Ok(());
        };
        let help_if = self.when_conditions(conditions, ctx)?;
        let mut stmts = W::buffer();
        self.statements(&mut stmts, statementLst, ctx, decls)?;
        let mut els = W::buffer();
        self.stmt_when_else(&mut els, elseWhen, ctx, decls)?;
        w.lit("if (0");
        w.put(&help_if);
        w.lit(") {\n");
        w.indent(2, |w| {
            w.put(&stmts);
            w.soft_nl();
        });
        w.lit("}\n");
        w.put(&els);
        Ok(())
    }

    fn stmt_when_else(&mut self, w: &mut W, when: &Option<Ref<S>>, ctx: &Context, decls: &mut W) -> Result<()> {
        let Some(when) = when else {
            return Ok(());
        };
        let S::STMT_WHEN {
            conditions,
            statementLst,
            elseWhen,
            ..
        } = &**when
        else {
            return Ok(());
        };
        let cond = self.when_conditions(conditions, ctx)?;
        w.lit("else if (0");
        w.put(&cond);
        w.lit(") {\n");
        let discrete = Context::SIMULATION_CONTEXT {
            genDiscrete: true,
            whenBody: false,
        };
        w.indent(2, |w| -> Result<()> {
            self.statements(w, statementLst, &discrete, decls)?;
            w.soft_nl();
            Ok(())
        })?;
        w.lit("}\n");
        self.stmt_when_else(w, elseWhen, ctx, decls)
    }

    fn stmt_for_range(&mut self, w: &mut W, stmt: &S, ctx: &Context, decls: &mut W) -> Result<()> {
        let S::STMT_FOR {
            range,
            type_,
            iterIsArray,
            statementLst,
            iter,
            ..
        } = stmt
        else {
            return Ok(());
        };
        let E::RANGE { ty, start, step, stop } = &**range else {
            return Ok(());
        };
        exp_type(type_, *iterIsArray)?;
        let mut body = W::buffer();
        self.statements(&mut body, statementLst, ctx, decls)?;
        let ty = exp_type_short(ty)?;
        let iter_var = temp_decl("int", decls);
        let iter_name = iterator_name(iter);
        let start_var = temp_decl(&ty, decls);
        let step_var = temp_decl(&ty, decls);
        let stop_var = temp_decl(&ty, decls);
        let mut pre = W::buffer();
        let start_value = self.exp(start, ctx, &mut pre, decls)?;
        let step_value = match step {
            Some(e) => self.exp(e, ctx, &mut pre, decls)?,
            None => "1".into(),
        };
        let stop_value = self.exp(stop, ctx, &mut pre, decls)?;
        w.put(&pre);
        w.soft_nl();
        wr!(w; start_var, " = ", start_value, "; ", step_var, " = ", step_value, "; ", stop_var, " = ", stop_value,
            ";\nif(!", step_var, ")\n{\n\n\n}\nelse if(!(((", step_var, " > 0) && (", start_var, " > ", stop_var, ")) || ((",
            step_var, " < 0) && (", start_var, " < ", stop_var, "))))\n{\n");
        w.indent(2, |w| {
            wr!(w; ty, " ", iter_name, ";\nint ", iter_var, "_end = ");
            if ty == "int" {
                wr!(w; "(", stop_var, " - ", start_var, ") / ", step_var, ";");
            } else {
                wr!(w; "(int)((", stop_var, " - ", start_var, ") / ", step_var, " + 1e-10);");
            }
            w.soft_nl();
            wr!(w; "for (", iter_var, " = 0; ", iter_var, " <= ", iter_var, "_end; ", iter_var, "++) {\n");
            w.indent(2, |w| {
                wr!(w; iter_name, " = ", start_var, " + ", iter_var, " * ", step_var, ";\n");
                w.put(&body);
                w.soft_nl();
            });
            w.lit("}\n");
        });
        w.lit("}");
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn assert_common(
        &mut self,
        w: &mut W,
        cond: &Ref<E>,
        msg: &Ref<E>,
        level: &Ref<E>,
        ctx: &Context,
        decls: &mut W,
        _info: &SourceInfo,
    ) -> Result<()> {
        let mut pre_cond = W::buffer();
        let mut pre_msg = W::buffer();
        let cond_var = self.exp(cond, ctx, &mut pre_cond, decls)?;
        let msg_var = self.exp(msg, ctx, &mut pre_msg, decls)?;
        let warning = matches!(&**level, E::ENUM_LITERAL { index: 1, .. });
        w.nl();
        if msg_var.is_empty() {
            wr!(w; "if (!", cond_var, ")\n{\n");
            w.indent(2, |w| {
                w.put(&pre_cond);
                w.soft_nl();
                w.put(&pre_msg);
                w.soft_nl();
                w.lit(if warning {
                    "LOGGER_WRITE(\"Assert in model equation\", LC_MODEL, LL_WARNING);"
                } else {
                    "throw ModelicaSimulationError() << error_id(MODEL_EQ_SYSTEM);"
                });
                w.soft_nl();
            });
        } else {
            w.put(&pre_cond);
            w.soft_nl();
            wr!(w; "if (!", cond_var, ")\n{\n");
            w.indent(2, |w| {
                w.put(&pre_msg);
                w.soft_nl();
                if warning {
                    wr!(w; "LOGGER_WRITE(", msg_var, ", LC_MODEL, LL_WARNING);");
                } else {
                    wr!(w; "throw ModelicaSimulationError(MODEL_EQ_SYSTEM, ", msg_var, ");");
                }
                w.soft_nl();
            });
        }
        w.lit("}");
        Ok(())
    }
}
