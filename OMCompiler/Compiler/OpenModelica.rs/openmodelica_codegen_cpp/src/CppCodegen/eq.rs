//! Equations.

use super::common::*;
use super::dump::dump_eqs;
use super::files::{measure_time_end, measure_time_start};
use metamodelica::{List, Ref, Result};
use openmodelica_backend_types::BackendDAE;
use openmodelica_codegen_util::SimCodeCodegenUtil as U;
use openmodelica_frontend_base::{ComponentReference, Expression};
use openmodelica_frontend_dump::ComponentReferenceBasics as CRB;
use openmodelica_frontend_types::DAE;
use openmodelica_simcode_types::SimCode::{self, SimEqSystem};
use openmodelica_simcode_types::SimCodeFunction::Context;
use openmodelica_simcode_types::SimCodeVar;
use openmodelica_simcode_util::SimCodeFunctionUtil as F;
use openmodelica_text_writer::{TextWriter, wr};
use openmodelica_util::{Flags, Util};

use DAE::Exp as E;
use DAE::Type as T;

type W = TextWriter;

pub(crate) const DISCRETE: Context = Context::SIMULATION_CONTEXT {
    genDiscrete: true,
    whenBody: false,
};

fn single_solver() -> Result<bool> {
    Flags::getConfigBool(Flags::SINGLE_INSTANCE_AGLSOLVER.clone())
}

/// The call of the solver of algebraic loop `i`: `args` are the arguments
/// after the loop when one solver instance serves all loops.
fn solve(w: &mut W, single: bool, kind: &str, i: i32, args: &str) {
    if single {
        wr!(w; "_algLoop", kind, "Solver->solve(_algLoop", i, args, ");");
    } else {
        wr!(w; "_algLoop", kind, "Solver", i, "->solve();");
    }
}

fn work_arrays(w: &mut W, single: bool, kind: &str, i: i32) {
    if single {
        wr!(w; "double* algloop", i, "Vars = _algLoop", kind, "Solver->getVariableWorkArray();\n");
        w.indent(19, |w| {
            wr!(w; "bool* conditions0", i, " = _algLoop", kind, "Solver->getConditionsWorkArray();\nbool* conditions1", i,
                " = _algLoop", kind, "Solver->getConditions2WorkArray();");
        });
    } else {
        wr!(w; "double* algloop", i, "Vars = _algLoop", kind, "Solver", i, "->getVariableWorkArray();\n");
        w.indent(19, |w| {
            wr!(w; "bool* conditions0", i, " = _algLoop", kind, "Solver", i, "->getConditionsWorkArray();\n");
        });
        w.indent(18, |w| {
            wr!(w; "bool* conditions1", i, " = _algLoop", kind, "Solver", i, "->getConditions2WorkArray();");
        });
    }
}

fn is_algloop_init(ctx: &Context) -> bool {
    matches!(
        ctx,
        Context::ALGLOOP_CONTEXT {
            genInitialisation: true,
            ..
        }
    )
}

fn start_fixed_exp(var: &SimCodeVar::SimVar) -> String {
    match &var.varKind {
        BackendDAE::VarKind::CLOCKED_STATE { isStartFixed, .. } => format!(
            "if ({}_clockSubactive[clockIndex - 1]) return;",
            if *isStartFixed {
                "_clockStart[clockIndex - 1] || "
            } else {
                ""
            }
        ),
        _ => String::new(),
    }
}

impl Gen<'_> {
    pub(crate) fn equation(&mut self, w: &mut W, eq: &SimEqSystem, ctx: &Context, decls: &mut W) -> Result<()> {
        self.equation_string(w, eq, ctx, decls, false, false)
    }

    pub(crate) fn equation_string(
        &mut self,
        w: &mut W,
        eq: &SimEqSystem,
        ctx: &Context,
        decls: &mut W,
        assign_start: bool,
        overwrite_start: bool,
    ) -> Result<()> {
        use SimEqSystem as S;
        match eq {
            S::SES_SIMPLE_ASSIGN { .. } => {
                self.equation_simple_assign(w, eq, ctx, decls, assign_start, overwrite_start)?
            }
            S::SES_ALGORITHM { statements, .. } | S::SES_INVERSE_ALGORITHM { statements, .. } => {
                self.statements(w, statements, ctx, decls)?;
            }
            S::SES_WHEN { .. } => self.equation_when(w, eq, ctx, decls)?,
            S::SES_ARRAY_CALL_ASSIGN { .. } => self.equation_array_call_assign(w, eq, ctx, decls, assign_start)?,
            S::SES_RESIZABLE_ASSIGN { iters, call_index, .. } => {
                self.equation_resizable_assign(w, iters, *call_index, ctx, decls)?
            }
            S::SES_LINEAR { lSystem, .. } => linear_system(w, lSystem.index, ctx)?,
            S::SES_NONLINEAR { nlSystem, .. } => nonlinear_system(w, nlSystem.index, ctx)?,
            S::SES_MIXED { .. } => {
                w.lit(" throw ModelicaSimulationError(ALGLOOP_EQ_SYSTEM,\"Mixed systems are not supported yet\");");
            }
            _ => {
                return unsupported(format!(
                    "equation {} is not supported by the C++ target",
                    equation_index(eq)?
                ));
            }
        }
        Ok(())
    }

    fn equation_simple_assign(
        &mut self,
        w: &mut W,
        eq: &SimEqSystem,
        ctx: &Context,
        decls: &mut W,
        assign_start: bool,
        overwrite_start: bool,
    ) -> Result<()> {
        let SimEqSystem::SES_SIMPLE_ASSIGN { cref, exp, .. } = eq else {
            return Ok(());
        };
        let start_fixed = start_fixed_exp(&*U::cref2simvar(cref.clone(), self.sc)?);
        let mut pre = W::buffer();
        let exp_part = self.exp(exp, ctx, &mut pre, decls)?;
        match &**cref {
            DAE::ComponentRef::CREF_QUAL {
                ident, componentRef, ..
            } if ident == "$PRE" => {
                let sysderef = if is_algloop(ctx) { "_system->" } else { "" };
                let cr = self.cref(componentRef);
                w.indent(1, |w| {
                    wr!(w; "_discrete_events->save(", sysderef, cr, ",", exp_part, ");\n");
                });
                wr!(w; "//_discrete_events->pre(", cr, ")=", exp_part, ";");
            }
            _ if matches!(&**exp, E::CREF { ty, .. } if matches!(&**ty, T::T_ARRAY { .. })) => {
                let mut cr = String::new();
                self.push_cref1(&mut cr, cref, ctx)?;
                wr!(w; "//Array assign\n", cr, " = ", exp_part, ";");
            }
            _ => {
                let start_type = cref_start_value_type(cref)?;
                let lvalue = self.lhs_cref(cref, ctx, &mut pre, decls)?;
                let assign = if assign_start && start_type != "ExternalObject" {
                    format!(
                        "SystemDefaultImplementation::set{start_type}StartValue({lvalue}, {exp_part}, {});",
                        if overwrite_start { "true" } else { "false" }
                    )
                } else {
                    format!("{lvalue} = {exp_part};")
                };
                if !assign_start {
                    w.s(&start_fixed);
                }
                w.soft_nl();
                w.put(&pre);
                w.soft_nl();
                w.s(&assign);
            }
        }
        Ok(())
    }

    pub(crate) fn lhs_cref(
        &mut self,
        cr: &Ref<DAE::ComponentRef>,
        ctx: &Context,
        pre: &mut W,
        decls: &mut W,
    ) -> Result<String> {
        let mut s = String::new();
        if !F::crefIsScalar(cr, ctx)? && CRB::crefSubs(cr)?.len() == CRB::crefDims(cr)?.len() && F::crefSubIsScalar(cr)?
        {
            s.push_str(&self.context_cref(&CRB::crefStripLastSubs(cr)?, ctx)?);
            s.push('(');
            let mut first = true;
            for sub in CRB::crefSubs(cr)?.iter() {
                if let DAE::Subscript::INDEX { exp } = &**sub {
                    let e = self.exp(exp, ctx, pre, decls)?;
                    if !e.is_empty() {
                        if !first {
                            s.push(',');
                        }
                        first = false;
                        s.push_str(&e);
                    }
                }
            }
            s.push(')');
        } else {
            self.push_cref1(&mut s, cr, ctx)?;
        }
        Ok(s)
    }

    /// The `|| (c && !_discrete_events->pre(c))` terms of when conditions.
    pub(crate) fn when_conditions(&self, conds: &List<Ref<DAE::ComponentRef>>, ctx: &Context) -> Result<W> {
        let mut w = W::buffer();
        for c in conds.iter() {
            let mut cr = String::new();
            self.push_cref1(&mut cr, c, ctx)?;
            w.indent(1, |w| {
                wr!(w; "|| (", cr, " && !_discrete_events->pre(", cr, "))");
            });
        }
        Ok(w)
    }

    fn equation_when(&mut self, w: &mut W, eq: &SimEqSystem, ctx: &Context, decls: &mut W) -> Result<()> {
        let SimEqSystem::SES_WHEN {
            whenStmtLst,
            conditions,
            elseWhen,
            initialCall,
            ..
        } = eq
        else {
            return Ok(());
        };
        let sysderef = if is_algloop(ctx) { "_system->" } else { "" };
        let help_if = self.when_conditions(conditions, ctx)?;
        match elseWhen {
            None => {
                let body = self.when_operators(whenStmtLst, ctx, decls)?;
                let pre_call = self.pre_call(whenStmtLst, ctx, decls)?;
                wr!(w; "if (", sysderef, "_initial)\n{\n");
                w.indent(2, |w| {
                    w.put(&pre_call);
                    w.soft_nl();
                });
                w.lit("}\nelse if (0");
                w.put(&help_if);
                w.lit(")\n{\n");
                w.indent(2, |w| {
                    w.put(&body);
                    w.soft_nl();
                });
                w.lit("}\nelse\n{\n");
                w.indent(2, |w| {
                    w.put(&pre_call);
                    w.soft_nl();
                });
                w.lit("}");
            }
            Some(else_when) => {
                let initial_assign = if *initialCall {
                    self.when_operators(whenStmtLst, ctx, decls)?
                } else {
                    self.pre_call(whenStmtLst, ctx, decls)?
                };
                let body = self.when_operators(whenStmtLst, ctx, decls)?;
                let mut else_txt = W::buffer();
                self.equation_else_when(&mut else_txt, else_when, ctx, decls)?;
                let pre_call = self.pre_call(whenStmtLst, ctx, decls)?;
                wr!(w; "if (", sysderef, "_initial)\n{\n");
                w.indent(2, |w| {
                    w.put(&initial_assign);
                    w.soft_nl();
                });
                w.lit("}\nelse if(0");
                w.put(&help_if);
                w.lit(")\n{\n");
                w.indent(2, |w| {
                    w.put(&body);
                    w.soft_nl();
                });
                w.lit("}\n");
                w.put(&else_txt);
                w.soft_nl();
                w.lit("else\n{\n");
                w.indent(1, |w| {
                    w.put(&pre_call);
                    w.soft_nl();
                });
                w.lit("}");
            }
        }
        Ok(())
    }

    fn equation_else_when(&mut self, w: &mut W, eq: &SimEqSystem, ctx: &Context, decls: &mut W) -> Result<()> {
        let SimEqSystem::SES_WHEN {
            whenStmtLst,
            conditions,
            elseWhen,
            ..
        } = eq
        else {
            return Ok(());
        };
        let help_if = self.when_conditions(conditions, ctx)?;
        let body = self.when_operators(whenStmtLst, ctx, decls)?;
        let mut else_txt = W::buffer();
        if let Some(e) = elseWhen {
            self.equation_else_when(&mut else_txt, e, ctx, decls)?;
        }
        w.lit("else if(0");
        w.put(&help_if);
        w.lit(")\n{\n");
        w.indent(2, |w| {
            w.put(&body);
            w.soft_nl();
        });
        w.lit("}");
        if elseWhen.is_some() {
            w.lit("\n");
            w.put(&else_txt);
        }
        Ok(())
    }

    fn when_operators(&mut self, ops: &List<BackendDAE::WhenOperator>, ctx: &Context, decls: &mut W) -> Result<W> {
        use BackendDAE::WhenOperator as O;
        let mut body = W::buffer();
        body.try_iter(ops.iter(), "\n", |w, op| {
            match op {
                O::ASSIGN { left, right, .. } => {
                    let ty = openmodelica_frontend_base::Expression::r#typeof(right.clone())?;
                    self.when_assign(w, left, &ty, right, ctx, decls)?;
                }
                O::REINIT { value, stateVar, .. } => {
                    let mut pre = W::buffer();
                    let val = self.exp(value, &DISCRETE, &mut pre, decls)?;
                    w.lit("_state_var_reinitialized = true;\n");
                    w.put(&pre);
                    w.soft_nl();
                    let mut cr = String::new();
                    self.push_cref1(&mut cr, stateVar, &Context::OTHER_CONTEXT)?;
                    wr!(w; cr, " = ", val, ";");
                }
                O::TERMINATE { message, .. } => {
                    let mut pre = W::buffer();
                    let msg = self.exp(message, &DISCRETE, &mut pre, decls)?;
                    w.put(&pre);
                    w.soft_nl();
                    wr!(w; "MODELICA_TERMINATE(", msg, ");");
                }
                O::ASSERT {
                    source,
                    condition,
                    message,
                    level,
                } => {
                    self.assert_common(w, condition, message, level, &DISCRETE, decls, &source.info)?;
                }
                O::NORETCALL { exp, .. } => {
                    let mut pre = W::buffer();
                    let e = self.exp(exp, &DISCRETE, &mut pre, decls)?;
                    w.put(&pre);
                    w.soft_nl();
                    if !Util::isCIdentifier(e.as_str().into()) {
                        wr!(w; e, ";");
                    }
                }
            }
            Ok(())
        })?;
        Ok(body)
    }

    fn when_assign(
        &mut self,
        w: &mut W,
        left: &Ref<E>,
        _ty: &T,
        right: &Ref<E>,
        ctx: &Context,
        decls: &mut W,
    ) -> Result<()> {
        match &**left {
            E::CREF { componentRef, .. } => {
                let mut pre = W::buffer();
                let exp = self.exp(right, ctx, &mut pre, decls)?;
                let mut lhs = String::new();
                self.push_cref1(&mut lhs, componentRef, ctx)?;
                w.put(&pre);
                w.soft_nl();
                wr!(w; lhs, " = ", exp, ";");
            }
            E::TUPLE { PR } => {
                let right = super::exp::tuple_let_call(right);
                let mut pre = W::buffer();
                let mut crefs = String::new();
                push_sep(&mut crefs, PR.iter(), ", ", |s, e| {
                    s.push_str(&exp_str(e)?);
                    Ok(())
                })?;
                let marker = format!("({crefs}) = {}", exp_str(right)?);
                let ret_struct = self.exp(right, ctx, &mut pre, decls)?;
                let mut lhs = W::buffer();
                let mut i = 0;
                lhs.try_iter_empty(PR.iter(), "\n", |w, cr| {
                    let rhs = format!("get<{i}>({ret_struct}.data)");
                    i += 1;
                    self.write_lhs_cref(w, cr, &rhs, ctx, &mut pre, decls)
                })?;
                w.lit("// whenAssign: preExp ");
                w.s(&marker);
                w.soft_nl();
                w.put(&pre);
                w.soft_nl();
                w.lit("// whenAssign: writeLhsCref\n");
                w.put(&lhs);
            }
            _ => w.lit("dont know whenAssign lhs-type"),
        }
        Ok(())
    }

    fn pre_call(&mut self, ops: &List<BackendDAE::WhenOperator>, ctx: &Context, decls: &mut W) -> Result<W> {
        let mut body = W::buffer();
        body.try_iter(ops.iter(), "\n", |w, op| {
            match op {
                BackendDAE::WhenOperator::ASSIGN { left, right, .. } => {
                    self.pre_call_exp(w, left, right, ctx, decls)?
                }
                _ => w.lit("; // nothing to do"),
            }
            Ok(())
        })?;
        let mut w = W::buffer();
        w.indent(2, |w| w.put(&body));
        Ok(w)
    }

    fn pre_call_exp(&mut self, w: &mut W, left: &Ref<E>, right: &Ref<E>, ctx: &Context, decls: &mut W) -> Result<()> {
        match &**left {
            E::TUPLE { PR } => w.try_iter(PR.iter(), "\n", |w, e| self.pre_call_exp(w, e, right, ctx, decls))?,
            E::CREF { componentRef: cr, .. } => {
                let mut var = String::new();
                self.push_cref1(&mut var, cr, ctx)?;
                if var.ends_with(')') {
                    wr!(w; var, " = _discrete_events->pre(", var, ");");
                } else {
                    let sv = U::cref2simvar(cr.clone(), self.sc)?;
                    if sv.arrayCref.is_none() {
                        wr!(w; var, " = _discrete_events->pre(", var, ");");
                    } else {
                        let mut loops = String::new();
                        let mut indices = String::new();
                        for (k, num) in sv.numArrayElement.iter().enumerate() {
                            let k = k + 1;
                            if k > 1 {
                                loops.push(' ');
                                indices.push(',');
                            }
                            loops.push_str(&format!("for (int i{k} = 1; i{k} <= {num}; i{k}++)"));
                            indices.push_str(&format!("i{k}"));
                        }
                        w.s(&loops);
                        w.soft_nl();
                        w.indent(2, |w| {
                            wr!(w; var, "(", indices, ") = _discrete_events->pre(", var, "(", indices, "));");
                        });
                    }
                }
            }
            _ => return unsupported(format!("unknown preCallExp {}", exp_str(left)?)),
        }
        Ok(())
    }

    fn equation_array_call_assign(
        &mut self,
        w: &mut W,
        eq: &SimEqSystem,
        ctx: &Context,
        decls: &mut W,
        assign_start: bool,
    ) -> Result<()> {
        let SimEqSystem::SES_ARRAY_CALL_ASSIGN { lhs, exp, .. } = eq else {
            return Ok(());
        };
        let E::CREF {
            componentRef: lhs_cr, ..
        } = &**lhs
        else {
            return Ok(());
        };
        let start_fixed = start_fixed_exp(&*U::cref2simvar(lhs_cr.clone(), self.sc)?);
        let mut pre = W::buffer();
        let exp_part = self.exp(exp, ctx, &mut pre, decls)?;
        if self.exp_type_from_exp(exp, 1)? == "double" {
            if !assign_start {
                w.s(&start_fixed);
            }
            w.soft_nl();
            w.put(&pre);
            w.soft_nl();
            self.assign_der_array(w, ctx, &exp_part, lhs)?;
        } else {
            let mut lhs_str = String::new();
            self.push_cref1(&mut lhs_str, lhs_cr, ctx)?;
            if !assign_start {
                w.s(&start_fixed);
            }
            w.soft_nl();
            w.put(&pre);
            w.soft_nl();
            wr!(w; lhs_str, ".assign(", exp_part, ");");
        }
        Ok(())
    }

    fn assign_der_array(&mut self, w: &mut W, ctx: &Context, arr: &str, lhs: &Ref<E>) -> Result<()> {
        use BackendDAE::VarKind as K;
        let E::CREF { componentRef: c, ty } = &**lhs else {
            return Ok(());
        };
        let mut lhs_str = String::new();
        self.push_cref1(&mut lhs_str, c, ctx)?;
        let var = U::cref2simvar(c.clone(), self.sc)?;
        match var.varKind {
            K::JAC_VAR | K::JAC_TMP_VAR | K::SEED_VAR => super::exp::assign_jac_array(w, &lhs_str, arr, ty)?,
            _ => wr!(w; "/*default array assign*/\n", lhs_str, ".assign(", arr, ");"),
        }
        Ok(())
    }

    fn equation_resizable_assign(
        &mut self,
        w: &mut W,
        iters: &List<BackendDAE::SimIterator>,
        call_index: i32,
        ctx: &Context,
        decls: &mut W,
    ) -> Result<()> {
        let mut pre = W::buffer();
        let mut header = W::buffer();
        header.try_iter(iters.iter(), "\n", |w, it| {
            self.for_iter_header(w, it, ctx, &mut pre, decls)
        })?;
        let mut tail = W::buffer();
        tail.iter(iters.iter(), "\n", |w, _| w.lit("}"));
        let mut body = W::buffer();
        self.resizable_call_body(&mut body, call_index, ctx, decls)?;
        w.put(&pre);
        w.soft_nl();
        w.put(&header);
        w.soft_nl();
        w.put(&body);
        w.soft_nl();
        w.put(&tail);
        Ok(())
    }

    fn for_iter_header(
        &mut self,
        w: &mut W,
        it: &BackendDAE::SimIterator,
        ctx: &Context,
        pre: &mut W,
        decls: &mut W,
    ) -> Result<()> {
        use BackendDAE::SimIterator as I;
        match it {
            I::SIM_ITERATOR_RANGE {
                name,
                start,
                step,
                stop,
                sub_iter,
                ..
            } => {
                let mut iter = String::new();
                self.push_local_cref(&mut iter, name);
                let start = self.exp(start, ctx, pre, decls)?;
                let step = self.exp(step, ctx, pre, decls)?;
                let stop = self.exp(stop, ctx, pre, decls)?;
                let mut subs = W::buffer();
                subs.try_iter(sub_iter.iter(), "\n", |w, si| {
                    self.sub_iter(w, si, &iter, ctx, pre, decls)
                })?;
                wr!(w; "for (modelica_integer ", iter, " = ", start, "; ((", step, ") >= 0 ? ", iter, " <= (", stop, ") : ",
                    iter, " >= (", stop, ")); ", iter, " += (", step, ")) {\n");
                w.indent(2, |w| w.put(&subs));
            }
            I::SIM_ITERATOR_LIST {
                name,
                lst,
                sub_iter,
                size,
            } => {
                let mut iter = String::new();
                self.push_local_cref(&mut iter, name);
                let mut arr = String::new();
                push_sep(&mut arr, lst.iter(), ", ", |s, i| {
                    push_i(s, *i);
                    Ok(())
                })?;
                let mut subs = W::buffer();
                subs.try_iter(sub_iter.iter(), "\n", |w, si| {
                    self.sub_iter(w, si, &iter, ctx, pre, decls)
                })?;
                wr!(w; "static const modelica_integer ", iter, "_lst[", *size, "] = {", arr, "};\nfor (int ", iter, "_i = 0; ",
                    iter, "_i < ", *size, "; ", iter, "_i++) {\n");
                w.indent(2, |w| {
                    wr!(w; "modelica_integer ", iter, " = ", iter, "_lst[", iter, "_i];\n");
                    w.put(&subs);
                });
            }
        }
        Ok(())
    }

    fn sub_iter(
        &mut self,
        w: &mut W,
        (name, range): &(Ref<DAE::ComponentRef>, metamodelica::Array<Ref<E>>),
        parent: &str,
        ctx: &Context,
        pre: &mut W,
        decls: &mut W,
    ) -> Result<()> {
        let mut snm = String::new();
        self.push_local_cref(&mut snm, name);
        let vals: Vec<Ref<E>> = range.borrow().clone();
        let mut svals = String::new();
        let mut first = true;
        for e in &vals {
            let v = self.exp(e, ctx, pre, decls)?;
            if !v.is_empty() {
                if !first {
                    svals.push_str(", ");
                }
                first = false;
                svals.push_str(&v);
            }
        }
        wr!(w; "static const modelica_integer ", snm, "_arr[", vals.len(), "] = {", svals, "};\nmodelica_integer ", snm, " = ",
            snm, "_arr[", parent, "-1];");
        Ok(())
    }

    fn resizable_call_body(&mut self, w: &mut W, call_index: i32, ctx: &Context, decls: &mut W) -> Result<()> {
        let sc = self.sc.clone();
        w.try_iter(sc.generic_loop_calls.iter(), "", |w, call| {
            if let SimCode::SimGenericCall::SINGLE_GENERIC_CALL { index, rhs, lhs, .. } = call
                && *index == call_index
            {
                let mut pre = W::buffer();
                let rhs_part = self.exp(rhs, ctx, &mut pre, decls)?;
                let assign = match &**lhs {
                    E::CREF { ty, .. } if matches!(&**ty, T::T_ARRAY { .. }) => {
                        format!(
                            "{}.assign({rhs_part});",
                            self.exp_cref(true, lhs, ctx, &mut pre, decls)?
                        )
                    }
                    E::CREF { .. } => format!("{} = {rhs_part};", self.exp_cref(true, lhs, ctx, &mut pre, decls)?),
                    _ => format!("{} = {rhs_part};", self.exp(lhs, ctx, &mut pre, decls)?),
                };
                w.put(&pre);
                w.soft_nl();
                w.s(&assign);
            }
            Ok(())
        })
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn equation_function(
        &mut self,
        w: &mut W,
        eq: &SimEqSystem,
        ctx: &Context,
        method: &str,
        class_ext: &str,
        measure: bool,
        assign_start: bool,
        overwrite_start: bool,
        decls_init: &str,
    ) -> Result<()> {
        let idx = equation_index(eq)?;
        let mut decls = W::buffer();
        decls.s(decls_init);
        let mut additional = W::buffer();
        let mut body = W::buffer();
        self.equation_body(
            &mut body,
            eq,
            ctx,
            &mut additional,
            method,
            class_ext,
            measure,
            assign_start,
            overwrite_start,
            &mut decls,
        )?;
        let mut start = W::buffer();
        let mut end = W::buffer();
        if measure {
            let section = format!("evaluate{idx}");
            measure_time_start(
                &mut start,
                "measuredProfileBlockStartValues",
                &section,
                "MEASURETIME_PROFILEBLOCKS",
            )?;
            measure_time_end(
                &mut end,
                "measuredProfileBlockStartValues",
                "measuredProfileBlockEndValues",
                &format!("(*measureTimeProfileBlocksArray)[{}]", idx - 1),
                &section,
                "MEASURETIME_PROFILEBLOCKS",
            )?;
        }
        w.put(&additional);
        w.soft_nl();
        w.lit("/*\n");
        if self.sc.fmuTargetName.is_empty() {
            dump_eqs(w, [eq])?;
        }
        w.soft_nl();
        wr!(w; "*/\nvoid ", self.class_name(), class_ext, "::", method, "_", idx, "()\n{\n");
        w.indent(2, |w| {
            w.put(&decls);
            w.soft_nl();
            if measure {
                w.put(&start);
            }
            w.soft_nl();
            w.put(&body);
            w.soft_nl();
            if measure {
                w.put(&end);
            }
            w.soft_nl();
        });
        w.lit("}");
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    fn equation_body(
        &mut self,
        w: &mut W,
        eq: &SimEqSystem,
        ctx: &Context,
        additional: &mut W,
        method: &str,
        class_ext: &str,
        measure: bool,
        assign_start: bool,
        overwrite_start: bool,
        decls: &mut W,
    ) -> Result<()> {
        use SimEqSystem as S;
        match eq {
            S::SES_SIMPLE_ASSIGN { .. } => {
                self.equation_simple_assign(w, eq, ctx, decls, assign_start, overwrite_start)?
            }
            S::SES_IFEQUATION { .. } => self.equation_if(w, eq, ctx, decls)?,
            S::SES_ALGORITHM { statements, .. } | S::SES_INVERSE_ALGORITHM { statements, .. } => {
                self.statements(w, statements, ctx, decls)?;
            }
            S::SES_WHEN { .. } => self.equation_when(w, eq, ctx, decls)?,
            S::SES_ARRAY_CALL_ASSIGN { .. } => self.equation_array_call_assign(w, eq, ctx, decls, assign_start)?,
            S::SES_RESIZABLE_ASSIGN { iters, call_index, .. } => {
                self.equation_resizable_assign(w, iters, *call_index, ctx, decls)?
            }
            S::SES_LINEAR { lSystem, .. } => linear_or_nonlinear(w, "Linear", lSystem.index, ctx)?,
            S::SES_NONLINEAR { nlSystem, .. } => linear_or_nonlinear(w, "NonLinear", nlSystem.index, ctx)?,
            S::SES_MIXED { cont, .. } => {
                self.equation_function(
                    additional,
                    cont,
                    ctx,
                    method,
                    class_ext,
                    measure,
                    assign_start,
                    overwrite_start,
                    "",
                )?;
                w.lit("throw ModelicaSimulationError(MODEL_ARRAY_FUNCTION,\"Mixed systems are not supported yet\");");
            }
            S::SES_FOR_LOOP {
                cref,
                iter,
                startIt,
                endIt,
                exp,
                ..
            } => {
                let start_fixed = start_fixed_exp(&*U::cref2simvar(cref.clone(), self.sc)?);
                let mut pre = W::buffer();
                let iter_exp = self.exp(iter, ctx, &mut pre, decls)?;
                let start = self.exp(startIt, ctx, &mut pre, decls)?;
                let end = self.exp(endIt, ctx, &mut pre, decls)?;
                let exp_part = self.exp(exp, ctx, &mut pre, decls)?;
                let cref_part = self.exp_cref(true, &Expression::crefExp(cref.clone())?, ctx, &mut pre, decls)?;
                if !assign_start {
                    w.s(&start_fixed);
                }
                w.soft_nl();
                wr!(w; "for (int ", iter_exp, " = ", start, "; ", iter_exp, " <= ", end, "; ", iter_exp, "++) {\n");
                let array = Expression::isArrayType(&ComponentReference::crefTypeFull(cref)?);
                w.indent(2, |w| {
                    w.put(&pre);
                    w.soft_nl();
                    if array {
                        wr!(w; cref_part, ".assign(", exp_part, ");");
                    } else {
                        wr!(w; cref_part, " = ", exp_part, ";");
                    }
                    w.soft_nl();
                });
                w.lit("}");
            }
            S::SES_FOR_EQUATION {
                iter,
                startIt,
                endIt,
                body,
                ..
            } => {
                let mut pre = W::buffer();
                let iter_exp = self.exp(iter, ctx, &mut pre, decls)?;
                let start = self.exp(startIt, ctx, &mut pre, decls)?;
                let end = self.exp(endIt, ctx, &mut pre, decls)?;
                let mut body_part = W::buffer();
                body_part.try_iter(body.iter(), "\n", |w, e| {
                    self.equation_body(
                        w,
                        e,
                        ctx,
                        additional,
                        method,
                        class_ext,
                        measure,
                        assign_start,
                        overwrite_start,
                        decls,
                    )
                })?;
                wr!(w; "for (int ", iter_exp, " = ", start, "; ", iter_exp, " <= ", end, "; ", iter_exp, "++) {\n");
                w.indent(2, |w| {
                    w.put(&pre);
                    w.soft_nl();
                    w.put(&body_part);
                    w.soft_nl();
                });
                w.lit("}");
            }
            S::SES_ALIAS { aliasOf, .. } => {
                let target = U::getSimEqSysForIndex(*aliasOf, &self.sc.initialEquations)?;
                self.equation_body(
                    w,
                    &target,
                    ctx,
                    additional,
                    method,
                    class_ext,
                    measure,
                    assign_start,
                    overwrite_start,
                    decls,
                )?;
            }
            _ => {
                return unsupported(format!(
                    "equation {} is not supported by the C++ target",
                    equation_index(eq)?
                ));
            }
        }
        Ok(())
    }

    fn equation_if(&mut self, w: &mut W, eq: &SimEqSystem, ctx: &Context, decls: &mut W) -> Result<()> {
        let SimEqSystem::SES_IFEQUATION {
            ifbranches, elsebranch, ..
        } = eq
        else {
            return Ok(());
        };
        let mut pre = W::buffer();
        let mut ifs = W::buffer();
        let mut k = 0;
        ifs.try_iter(ifbranches.iter(), "\n", |w, (cond, eqns)| {
            let condition = self.exp(cond, ctx, &mut pre, decls)?;
            let mut eqs = W::buffer();
            eqs.try_iter(eqns.iter(), "\n", |w, e| {
                let mut t = W::buffer();
                self.equation(&mut t, e, ctx, decls)?;
                w.put(&t);
                Ok(())
            })?;
            if k == 0 {
                wr!(w; "if(", condition, ")");
            } else {
                wr!(w; "else if(", condition, ")");
            }
            k += 1;
            w.soft_nl();
            w.lit("{\n");
            w.indent(2, |w| {
                w.put(&eqs);
                w.soft_nl();
            });
            w.lit("}");
            Ok(())
        })?;
        let mut els = W::buffer();
        els.try_iter(elsebranch.iter(), "\n", |w, e| {
            let mut t = W::buffer();
            self.equation(&mut t, e, ctx, decls)?;
            w.put(&t);
            Ok(())
        })?;
        w.put(&pre);
        w.soft_nl();
        w.put(&ifs);
        w.soft_nl();
        w.lit("else\n{\n");
        w.indent(2, |w| {
            w.put(&els);
            w.soft_nl();
        });
        w.lit("}");
        Ok(())
    }
}

fn linear_system(w: &mut W, i: i32, ctx: &Context) -> Result<()> {
    let single = single_solver()?;
    let solve = |w: &mut W, args: &str| solve(w, single, "Linear", i, args);
    if is_algloop_init(ctx) {
        w.lit("try\n{\n\n");
        w.indent(2, |w| {
            wr!(w; "_algLoop", i, concat!(
                "->evaluate();\n",
                "for(int i=0; i<_dimZeroFunc; i++)\n",
                "{\n",
                "  getCondition(i);\n",
                "}\n",
                "IContinuous::UPDATETYPE calltype = _callType;\n",
                "_callType = IContinuous::CONTINUOUS;\n"
            ));
            w.indent(2, |w| {
                solve(w, ",true");
                w.soft_nl();
            });
            w.lit(" _callType = calltype;\n");
        });
        w.lit("}\ncatch (ModelicaSimulationError& ex)\n{\n");
        w.indent(2, |w| {
            wr!(w; "string error = add_error_info(\"Linear solver ", i,
                "\", ex.what(), ex.getErrorID(), _simTime);\nthrow ModelicaSimulationError(ALGLOOP_EQ_SYSTEM, error);\n");
        });
        w.lit("}");
        return Ok(());
    }
    wr!(w; "bool restart", i, " = true;\n\nunsigned int iterations", i, " = 0;\n");
    work_arrays(w, single, "Linear", i);
    w.soft_nl();
    wr!(w; "\n\n\n_algLoop", i, "->getReal(algloop", i, "Vars);\nbool restatDiscrete", i, " = false;\ntry\n  {\n");
    w.indent(5, |w| {
        wr!(w; "_algLoop", i, "->evaluate();\n if( _callType == IContinuous::DISCRETE )\n {\n");
        w.indent(4, |w| {
            wr!(w; "while(restart", i, " && !(iterations", i, "++>500))\n{\n");
            w.indent(2, |w| {
                wr!(w; "getConditions(conditions0", i, ");\n_callType = IContinuous::CONTINUOUS;\n\n");
                w.indent(1, |w| {
                    solve(w, &format!(",(iterations{i}==1)"));
                    w.soft_nl();
                    w.lit("_callType = IContinuous::DISCRETE;\n");
                });
                wr!(w; "for(int i=0;i<_dimZeroFunc;i++)\n{\n  getCondition(i);\n}\ngetConditions(conditions1", i, ");\nrestart",
                    i, " = !std::equal (conditions1", i, ", conditions1", i, "+_dimZeroFunc,conditions0", i, ");\n");
            });
            w.lit("}\n");
        });
        w.lit(" }\n else\n");
        w.indent(5, |w| {
            solve(w, ",true");
            w.soft_nl();
        });
    });
    w.lit("  }\n  catch(ModelicaSimulationError &ex)\n  {\n");
    w.indent(4, |w| {
        wr!(w; "restatDiscrete", i, "=true;\n");
    });
    w.lit("  }\n\n");
    w.indent(2, |w| {
        wr!(w; "if((restart", i, "&& iterations", i, " > 0)|| restatDiscrete", i, concat!(
            ")\n",
            "{\n",
            "      try\n",
            "       {  //workaround: try to solve algoop discrete (evaluate all zero crossing conditions) since we do not have the information which zercrossing contains a algloop var\n",
            "          IContinuous::UPDATETYPE calltype = _callType;\n",
            "         _callType = IContinuous::DISCRETE;\n"
        ));
        w.indent(11, |w| {
            wr!(w; "_algLoop", i, "->setReal(algloop", i, "Vars );\n");
            solve(w, "");
            w.soft_nl();
        });
        w.lit("         _callType = calltype;\n       }\n       catch (ModelicaSimulationError& ex)\n       {\n");
        w.indent(9, |w| {
            wr!(w; "string error = add_error_info(\"Linear solver ", i,
                "\", ex.what(), ex.getErrorID(), _simTime);\nthrow ModelicaSimulationError(ALGLOOP_EQ_SYSTEM,error);\n");
        });
        w.lit("       }\n}");
    });
    Ok(())
}

fn nonlinear_system(w: &mut W, i: i32, ctx: &Context) -> Result<()> {
    let single = single_solver()?;
    let solve = |w: &mut W, args: &str| solve(w, single, "NonLinear", i, args);
    if is_algloop_init(ctx) {
        w.lit("try\n{\n\n");
        w.indent(2, |w| {
            wr!(w; "_algLoop", i, concat!(
                "->evaluate();\n",
                "for(int i=0; i<_dimZeroFunc; i++)\n",
                "{\n",
                "  getCondition(i);\n",
                "}\n",
                "IContinuous::UPDATETYPE calltype = _callType;\n",
                "_callType = IContinuous::CONTINUOUS;\n",
                "\n"
            ));
            w.indent(1, |w| {
                solve(w, ",true");
                w.soft_nl();
                w.nl();
            });
            w.lit("_callType = calltype;\n");
        });
        w.lit("}\ncatch(ModelicaSimulationError& ex)\n{\n");
        w.indent(2, |w| {
            wr!(w; "string error = add_error_info(\"Nonlinear solver ", i,
                "\", ex.what(), ex.getErrorID(), _simTime);\nthrow ModelicaSimulationError(ALGLOOP_EQ_SYSTEM,error);\n");
        });
        w.lit("}");
        return Ok(());
    }
    wr!(w; "bool restart", i, " = true;\n\nunsigned int iterations", i, " = 0;\n");
    work_arrays(w, single, "Linear", i);
    w.soft_nl();
    wr!(w; "_algLoop", i, "->getReal(algloop", i, "Vars);\nbool restatDiscrete", i, " = false;\ntry\n  {\n");
    w.indent(5, |w| {
        wr!(w; "_algLoop", i, "->evaluate();\n if( _callType == IContinuous::DISCRETE )\n {\n");
        w.indent(4, |w| {
            wr!(w; "while(restart", i, " && !(iterations", i, "++>500))\n{\n");
            w.indent(2, |w| {
                wr!(w; "getConditions(conditions0", i, ");\n_callType = IContinuous::CONTINUOUS;\n\n");
                solve(w, &format!(",(iterations{i}==1)"));
                w.soft_nl();
                wr!(w; "\n_callType = IContinuous::DISCRETE;\nfor(int i=0;i<_dimZeroFunc;i++)\n{\n  getCondition(i);\n}\ngetConditions(conditions1",
                    i, ");\nrestart", i, " = !std::equal (_conditions1", i, ", _conditions1", i, "+_dimZeroFunc,_conditions0", i,
                    ");\n");
            });
            w.lit("}\n");
        });
        w.lit(" }\n else\n");
        w.indent(3, |w| {
            solve(w, ",true");
            w.soft_nl();
        });
    });
    w.lit("  }\n  catch(ModelicaSimulationError &ex)\n  {\n");
    w.indent(4, |w| {
        wr!(w; "restatDiscrete", i, "=true;\n");
    });
    w.lit("  }\n\n");
    w.indent(2, |w| {
        wr!(w; "if((restart", i, "&& iterations", i, " > 0)|| restatDiscrete", i, concat!(
            ")\n",
            "{\n",
            "      try\n",
            "       {  //workaround: try to solve algoop discrete (evaluate all zero crossing conditions) since we do not have the information which zercrossing contains a algloop var\n",
            "          IContinuous::UPDATETYPE calltype = _callType;\n",
            "         _callType = IContinuous::DISCRETE;\n"
        ));
        w.indent(11, |w| {
            wr!(w; "_algLoop", i, "->setReal(algloop", i, "Vars );\n");
            solve(w, "");
            w.soft_nl();
        });
        w.lit("         _callType = calltype;\n       }\n       catch(ModelicaSimulationError& ex)\n       {\n");
        w.indent(9, |w| {
            wr!(w; "string error = add_error_info(\"Nonlinear solver ", i,
                "\", ex.what(), ex.getErrorID(), _simTime);\nthrow ModelicaSimulationError(ALGLOOP_EQ_SYSTEM,error);\n");
        });
        w.lit("       }\n}");
    });
    Ok(())
}

fn linear_or_nonlinear(w: &mut W, kind: &str, i: i32, ctx: &Context) -> Result<()> {
    let single = single_solver()?;
    let linear = kind == "Linear";
    let name = if linear { "Linear solver " } else { "Nonlinear solver " };
    let solve = |w: &mut W, args: &str| solve(w, single, kind, i, args);
    if is_algloop_init(ctx) {
        w.lit("try\n{\n\n");
        w.indent(4, |w| {
            wr!(w; "_algLoop", i, concat!(
                "->evaluate();\n",
                "for(int i=0; i<_dimZeroFunc; i++) {\n",
                "    getCondition(i);\n",
                "}\n",
                "IContinuous::UPDATETYPE calltype = _callType;\n",
                "_callType = IContinuous::CONTINUOUS;\n"
            ));
            if linear {
                w.indent(1, |w| {
                    solve(w, ",true");
                    w.soft_nl();
                });
                w.lit("_callType = calltype;\n");
            } else {
                w.lit("\n");
                w.indent(2, |w| {
                    solve(w, ",true");
                    w.soft_nl();
                    w.nl();
                });
            }
        });
        if !linear {
            w.lit("   _callType = calltype;\n");
        }
        w.lit("}\ncatch(ModelicaSimulationError&  ex)\n{\n");
        w.indent(2, |w| {
            wr!(w; "string error = add_error_info(\"", name, i,
                "\", ex.what(), ex.getErrorID(), _simTime);\nthrow ModelicaSimulationError(ALGLOOP_EQ_SYSTEM,error);\n");
        });
        w.lit("}");
        return Ok(());
    }
    wr!(w; "bool restart", i, " = true;\nunsigned int iterations", i, " = 0;\n");
    work_arrays(w, single, kind, i);
    w.soft_nl();
    wr!(w; "_algLoop", i, "->getReal(algloop", i, "Vars );\nbool restatDiscrete", i,
        "= false;\nIContinuous::UPDATETYPE calltype = _callType;\ntry\n{\n if( _callType == IContinuous::DISCRETE )\n    {\n");
    w.indent(8, |w| {
        wr!(w; "_algLoop", i, "->evaluate();\nwhile(restart", i, " && !(iterations", i, "++>500))\n{\n");
        w.indent(4, |w| {
            wr!(w; "getConditions(conditions0", i, ");\n_callType = IContinuous::CONTINUOUS;\n\n");
            w.indent(1, |w| {
                solve(w, &format!(",(iterations{i}==1)"));
                w.soft_nl();
            });
            wr!(w; "_callType = IContinuous::DISCRETE;\nfor(int i=0;i<_dimZeroFunc;i++)\n{\n    getCondition(i);\n}\n\ngetConditions(conditions1",
                i, ");\nrestart", i, " = !std::equal (conditions1", i, ", conditions1", i, "+_dimZeroFunc,conditions0", i, ");\n");
        });
        w.lit("}\n");
    });
    w.lit("    }\n    else\n");
    w.indent(if linear { 8 } else { 5 }, |w| {
        solve(w, ",true");
        w.soft_nl();
        w.nl();
    });
    w.lit("}\ncatch(ModelicaSimulationError &ex)\n{\n");
    w.indent(5, |w| {
        wr!(w; "restatDiscrete", i, "=true;\n");
    });
    wr!(w; "}\n\nif((restart", i, "&& iterations", i, " > 0)|| restatDiscrete", i, concat!(
        ")\n",
        "{\n",
        "    try\n",
        "    {  //workaround: try to solve algoop discrete (evaluate all zero crossing conditions) since we do not have the information which zercrossing contains a algloop var\n",
        "        _callType = IContinuous::DISCRETE;\n"
    ));
    w.indent(8, |w| {
        wr!(w; "_algLoop", i, "->setReal(algloop", i, "Vars );\n");
        if linear {
            w.indent(1, |w| {
                solve(w, "");
                w.soft_nl();
                w.lit("_callType = calltype;\n");
            });
        } else {
            w.lit("\n");
            if single {
                wr!(w; "_algLoopNonLinearSolver->solve(algLoop", i, ");");
            } else {
                solve(w, "");
            }
            w.soft_nl();
            w.lit("_callType = calltype;\n");
        }
    });
    w.lit("    }\n    catch(ModelicaSimulationError& ex)\n    {\n");
    w.indent(6, |w| {
        wr!(w; "string error = add_error_info(\"", name, i,
            "\", ex.what(), ex.getErrorID(), _simTime);\nthrow ModelicaSimulationError(ALGLOOP_EQ_SYSTEM,error);\n");
    });
    w.lit("    }\n}");
    Ok(())
}
