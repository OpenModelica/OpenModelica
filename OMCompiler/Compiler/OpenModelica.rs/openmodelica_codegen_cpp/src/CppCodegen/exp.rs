//! The code of expressions.

use super::common::*;
use arcstr::ArcStr;
use metamodelica::{List, Ref, Result};
use openmodelica_ast::Absyn;
use openmodelica_backend_types::BackendDAE;
use openmodelica_codegen_util::SimCodeCodegenUtil as U;
use openmodelica_frontend_base::{ComponentReference, Expression, ExpressionDump, ValuesUtil};
use openmodelica_frontend_dump::{ClassInfUtil, ComponentReferenceBasics, TypesDump};
use openmodelica_frontend_types::{ClassInf, DAE};
use openmodelica_simcode_types::SimCodeFunction::Context;
use openmodelica_simcode_util::SimCodeFunctionUtil as F;
use openmodelica_tpl::Tpl::TextWriter;
use openmodelica_util::{System, Util};
use openmodelica_util_datatypes_basic::List as L;
use std::format;

use DAE::ComponentRef as Cr;
use DAE::Exp as E;
use DAE::Type as T;

type W = TextWriter;

fn type_of(e: &Ref<E>) -> Result<Ref<T>> {
    Expression::r#typeof(e.clone())
}

fn escaped_exp_str(e: &Ref<E>) -> Result<ArcStr> {
    Ok(Util::escapeModelicaStringToCString(exp_str(e)?))
}

fn call_name(path: &Absyn::Path) -> &str {
    match path {
        Absyn::Path::IDENT { name } => name,
        _ => "",
    }
}

fn is_cref(e: &E) -> bool {
    matches!(e, E::CREF { .. })
}

impl Gen<'_> {
    pub fn exp(&mut self, e: &Ref<E>, ctx: &Context, pre: &mut W, decls: &mut W) -> Result<String> {
        Ok(match &**e {
            E::ICONST { integer } => istr(*integer),
            E::RCONST { real } => metamodelica::realString(*real).to_string(),
            E::BCONST { bool } => (if *bool { "true" } else { "false" }).into(),
            E::SCONST { string } => format!("\"{}\"", Util::escapeModelicaStringToCString(string.clone())),
            E::CLKCONST { .. } => return unsupported(format!("Unsupported CLKCONST exp:{}", exp_str(e)?)),
            E::ENUM_LITERAL { index, .. } => istr(*index),
            E::CREF { .. } => self.exp_cref_rhs(e, ctx, pre, decls)?,
            E::CAST { ty, exp } => self.exp_cast(ty, exp, ctx, pre, decls)?,
            E::UNARY { operator, exp } => self.exp_unary(operator, exp, ctx, pre, decls)?,
            E::LBINARY { exp1, operator, exp2 } => {
                let e1 = self.exp(exp1, ctx, pre, decls)?;
                let e2 = self.exp(exp2, ctx, pre, decls)?;
                match operator {
                    DAE::Operator::AND { .. } => format!("({e1} && {e2})"),
                    DAE::Operator::OR { .. } => format!("({e1} || {e2})"),
                    _ => "daeExpLbinary:ERR".into(),
                }
            }
            E::LUNARY { operator, exp } => {
                let e = self.exp(exp, ctx, pre, decls)?;
                match operator {
                    DAE::Operator::NOT { .. } => format!("(!{e})"),
                    _ => String::new(),
                }
            }
            E::BINARY { exp1, operator, exp2 } => self.exp_binary(operator, exp1, exp2, ctx, pre, decls)?,
            E::IFEXP {
                expCond,
                expThen,
                expElse,
            } => self.exp_if(expCond, expThen, expElse, ctx, pre, decls)?,
            E::RELATION { .. } => self.exp_relation(e, ctx, pre, decls)?,
            E::CALL { .. } => self.exp_call(e, ctx, pre, decls)?,
            E::RECORD { path, exps, comp, .. } => self.exp_record(path, exps, comp, ctx, pre, decls)?,
            E::TUPLE { .. } => return unsupported(format!("Unsupported TUPLE exp:{}", exp_str(e)?)),
            E::ASUB { .. } => self.exp_asub(e, ctx, pre, decls)?,
            E::MATRIX { .. } => self.exp_matrix(e, ctx, pre, decls)?,
            E::RANGE { ty, start, step, stop } => self.exp_range(ty, start, step, stop, ctx, pre, decls)?,
            E::TSUB { .. } => self.exp_tsub(e, ctx, pre, decls)?,
            E::REDUCTION { .. } => self.exp_reduction(e, ctx, pre, decls)?,
            E::ARRAY { .. } => self.exp_array(e, ctx, pre, decls)?,
            E::SIZE { exp, sz } => self.exp_size(e, exp, sz, ctx, pre, decls)?,
            E::SHARED_LITERAL { index, .. } => {
                let mut s = String::new();
                push_context_fun_name(&mut s, &format!("_OMC_LIT{index}"), ctx);
                s
            }
            E::PARTEVALFUNCTION { .. } => self.exp_part_eval_function(e, ctx, pre, decls)?,
            E::BOX { exp } => {
                let elty = self.exp_type_from_exp(exp, 1)?;
                let ty = if Expression::isArrayType(&type_of(exp)?) {
                    format!("BaseArray<{elty}>")
                } else {
                    elty
                };
                let res = self.exp(exp, ctx, pre, decls)?;
                format!("/*box {ty}*/{res}")
            }
            E::UNBOX { exp, ty } => {
                let ty = exp_type_short(ty)?;
                let res = self.exp(exp, ctx, pre, decls)?;
                format!("/*unbox {ty}*/{res}")
            }
            E::RSUB { exp, ix, fieldName, .. } => {
                if *ix == -1 {
                    let res = self.exp(exp, ctx, pre, decls)?;
                    format!("{res}.{fieldName}_")
                } else {
                    return unsupported(format!("{}: failed", exp_str(e)?));
                }
            }
            E::LET { .. } => self.exp(&Expression::expandLets(e.clone())?, ctx, pre, decls)?,
            E::METARECORDCALL {
                path, args, fieldNames, ..
            } => self.exp_record(path, args, fieldNames, ctx, pre, decls)?,
            _ => return unsupported(format!("Unknown exp:{}", exp_str(e)?)),
        })
    }

    /// The expressions separated by `sep`; one that gives no code is left
    /// out with its separator.
    pub fn exps<'e>(
        &mut self,
        es: impl IntoIterator<Item = &'e Ref<E>>,
        sep: &str,
        ctx: &Context,
        pre: &mut W,
        decls: &mut W,
    ) -> Result<String> {
        let mut s = String::new();
        push_sep(&mut s, es, sep, |s, e| {
            s.push_str(&self.exp(e, ctx, pre, decls)?);
            Ok(())
        })?;
        Ok(s)
    }

    fn exp_cref_rhs(&mut self, e: &Ref<E>, ctx: &Context, pre: &mut W, decls: &mut W) -> Result<String> {
        let E::CREF { componentRef: cr, ty } = &**e else {
            unreachable!()
        };
        match &**ty {
            T::T_COMPLEX {
                complexClassType: ClassInf::State::RECORD { .. },
                ..
            } => {
                if is_function_context(ctx) {
                    self.exp_cref(false, e, ctx, pre, decls)
                } else {
                    self.exp_record_cref_rhs(ty, cr, ctx, pre, decls)
                }
            }
            T::T_FUNCTION_REFERENCE_FUNC { functionType, .. } => {
                let name = underscore_path(&*ComponentReference::crefToPathIgnoreSubs(cr)?);
                self.function_closure(&name, "", functionType, functionType, ctx)
            }
            T::T_FUNCTION_REFERENCE_VAR { .. } if matches!(&**cr, Cr::CREF_IDENT { .. }) => {
                let Cr::CREF_IDENT { ident, .. } = &**cr else {
                    unreachable!()
                };
                let mut s = String::new();
                push_context_fun_name(&mut s, ident, ctx);
                Ok(s)
            }
            _ => self.exp_cref(false, e, ctx, pre, decls),
        }
    }

    pub fn exp_cref(&mut self, is_lhs: bool, e: &Ref<E>, ctx: &Context, pre: &mut W, decls: &mut W) -> Result<String> {
        let E::CREF { componentRef: cr, ty } = &**e else {
            return Ok(String::new());
        };
        if let T::T_FUNCTION { path, .. } = &**ty {
            return Ok(underscore_path(path));
        }
        let bx = self.exp_cref_rhs_array_box(cr, ty, ctx, pre)?;
        if !bx.is_empty() {
            return Ok(bx);
        }
        if F::crefIsScalar(cr, ctx)? {
            return self.context_cref(cr, ctx);
        }
        let subs = ComponentReferenceBasics::crefSubs(cr)?;
        if subs.len() == ComponentReferenceBasics::crefDims(cr)?.len() && F::crefSubIsScalar(cr)? {
            let arr_name = self.context_cref(&ComponentReferenceBasics::crefStripLastSubs(cr)?, ctx)?;
            let array_type = exp_type_short(ty)?;
            let mut dims = String::new();
            push_sep(&mut dims, subs.iter(), ",", |s, sub| {
                if let DAE::Subscript::INDEX { exp } = &**sub {
                    s.push_str(&self.exp(exp, ctx, pre, decls)?);
                }
                Ok(())
            })?;
            Ok(if array_type == "metatype_array" {
                format!("arrayGet({arr_name},{dims}) /* DAE.CREF */")
            } else {
                format!("{arr_name}({dims})")
            })
        } else {
            let mut arr_name = String::new();
            self.push_context_array_cref(&mut arr_name, cr, ctx);
            let arr_type = if is_lhs { "ArraySlice" } else { "ArraySliceConst" };
            let el_type = exp_type_short(ty)?;
            let slice = self.exp_cref_index_spec(&subs, ctx, pre, decls)?;
            pre.lit(arr_type);
            pre.lit("<");
            pre.s(&el_type);
            pre.lit("> ");
            pre.s(&slice);
            pre.lit("_as(");
            pre.s(&arr_name);
            pre.lit(", ");
            pre.s(&slice);
            pre.lit(");");
            pre.nl();
            Ok(format!("{slice}_as"))
        }
    }

    fn exp_cref_index_spec(
        &mut self,
        subs: &List<Ref<DAE::Subscript>>,
        ctx: &Context,
        pre: &mut W,
        decls: &mut W,
    ) -> Result<String> {
        let tmp_slice = temp_decl("vector<Slice>", decls);
        pre.s(&tmp_slice);
        pre.lit(".clear();");
        pre.nl();
        for sub in subs.iter() {
            let slice = match &**sub {
                DAE::Subscript::INDEX { exp } => self.exp(exp, ctx, pre, decls)?,
                DAE::Subscript::WHOLEDIM => String::new(),
                DAE::Subscript::SLICE { exp } => match &**exp {
                    E::RANGE { start, step, stop, .. } => {
                        let start = self.exp(start, ctx, pre, decls)?;
                        let stop = self.exp(stop, ctx, pre, decls)?;
                        let step = match step {
                            Some(s) => self.exp(s, ctx, pre, decls)?,
                            None => "1".into(),
                        };
                        format!("{start}, {step}, {stop}")
                    }
                    _ => self.exp(exp, ctx, pre, decls)?,
                },
                _ => continue,
            };
            pre.s(&tmp_slice);
            pre.lit(".push_back(Slice(");
            pre.s(&slice);
            pre.lit("));");
            pre.nl();
        }
        Ok(tmp_slice)
    }

    fn exp_cref_rhs_array_box(&mut self, cr: &Ref<Cr>, ty: &Ref<T>, ctx: &Context, pre: &mut W) -> Result<String> {
        use BackendDAE::VarKind as K;
        if is_function_context(ctx) {
            return Ok(String::new());
        }
        let var = U::cref2simvar(cr.clone(), self.sc)?;
        let row_major = match &var.varKind {
            K::DAE_RESIDUAL_VAR => false,
            K::JAC_VAR | K::JAC_TMP_VAR | K::SEED_VAR => true,
            _ => {
                let T::T_ARRAY { ty: aty, dims } = &**ty else {
                    return Ok(String::new());
                };
                let Cr::CREF_QUAL {
                    ident, componentRef, ..
                } = &**cr
                else {
                    return Ok(String::new());
                };
                if ident != "$PRE" {
                    return Ok(String::new());
                }
                let mut arr = String::new();
                self.push_array_cref_cstr(&mut arr, componentRef, ctx);
                let dimstr = check_dimension(dims)?;
                let t = exp_type_short(aty)?;
                pre.lit("StatArrayDim");
                pre.int(dims.len() as i64);
                pre.lit("<");
                pre.s(&t);
                pre.lit(", ");
                pre.s(&dimstr);
                pre.lit("> ");
                pre.s(&arr);
                pre.lit("_pre;\nstd::transform(");
                pre.s(&arr);
                pre.lit(".getData(),\n");
                pre.indent(15, |w| {
                    w.s(&arr);
                    w.lit(".getData() + ");
                    w.s(&arr);
                    w.lit(".getNumElems(),\n");
                    w.s(&arr);
                    w.lit("_pre.getData(),\nPreArray2CArray<");
                    w.s(&t);
                    w.lit(">(_discrete_events));");
                });
                return Ok(format!("{arr}_pre"));
            }
        };
        let mut arrdata = String::new();
        self.push_representation_cref(&mut arrdata, cr, ctx)?;
        self.exp_cref_rhs_array_box2(&arrdata, ty, row_major, pre)
    }

    fn exp_cref_rhs_array_box2(&mut self, array_data: &str, ty: &T, row_major: bool, pre: &mut W) -> Result<String> {
        let T::T_ARRAY { dims, .. } = ty else {
            return Ok(array_data.into());
        };
        let dimstr = check_dimension(dims)?;
        let array_type = if dimstr.is_empty() {
            format!("DynArrayDim{}<{}>", dims.len(), exp_type_short(ty)?)
        } else {
            format!("StatArrayDim{}<{},{dimstr}>", dims.len(), exp_type_short(ty)?)
        };
        let array_var = temp_decl(&array_type, &mut W::buffer());
        let assign = if row_major {
            format!("assignRowMajorData(&{array_data}, {array_var})")
        } else {
            format!("{array_var}.assign(&{array_data})")
        };
        pre.s(&array_type);
        pre.lit(" ");
        pre.s(&array_var);
        pre.lit(";\n");
        pre.s(&assign);
        pre.lit(";");
        pre.nl();
        Ok(array_var)
    }

    fn exp_record_cref_rhs(
        &mut self,
        ty: &T,
        cr: &Ref<Cr>,
        ctx: &Context,
        pre: &mut W,
        decls: &mut W,
    ) -> Result<String> {
        let T::T_COMPLEX {
            complexClassType,
            varLst,
            ..
        } = ty
        else {
            return Ok(String::new());
        };
        let mut vars = String::new();
        push_sep(&mut vars, varLst.iter(), ", ", |s, v| {
            s.push_str(&self.exp(&F::makeCrefRecordExp(cr.clone(), v)?, ctx, pre, decls)?);
            Ok(())
        })?;
        let name = underscore_path(&ClassInfUtil::getStateName(complexClassType));
        let ret_var = temp_decl(&format!("{name}RetType"), decls);
        let mut f = String::new();
        push_context_fun_name(&mut f, &name, ctx);
        pre.s(&f);
        pre.lit("(");
        pre.s(&vars);
        pre.lit(",");
        pre.s(&ret_var);
        pre.lit(");");
        pre.nl();
        Ok(ret_var)
    }

    #[allow(clippy::too_many_arguments)]
    fn exp_range(
        &mut self,
        ty: &T,
        start: &Ref<E>,
        step: &Option<Ref<E>>,
        stop: &Ref<E>,
        ctx: &Context,
        pre: &mut W,
        decls: &mut W,
    ) -> Result<String> {
        let ty_str = exp_type_short(ty)?;
        let start = self.exp(start, ctx, pre, decls)?;
        let stop = self.exp(stop, ctx, pre, decls)?;
        let tmp = temp_decl(&format!("DynArrayDim1<{ty_str}>"), decls);
        let step = match step {
            Some(s) => self.exp(s, ctx, pre, decls)?,
            None => "1".into(),
        };
        pre.lit("int ");
        pre.s(&tmp);
        pre.lit("_num_elems =(");
        pre.s(&stop);
        pre.lit("-");
        pre.s(&start);
        pre.lit(")/");
        pre.s(&step);
        pre.lit("+1;\n");
        pre.s(&tmp);
        pre.lit(".setDims(");
        pre.s(&tmp);
        pre.lit("_num_elems) /*daeExpRange*/;\nfor (int ");
        pre.s(&tmp);
        pre.lit("_i = 1; ");
        pre.s(&tmp);
        pre.lit("_i <= ");
        pre.s(&tmp);
        pre.lit("_num_elems; ");
        pre.s(&tmp);
        pre.lit("_i++)\n");
        pre.indent(2, |w| {
            w.s(&tmp);
            w.lit("(");
            w.s(&tmp);
            w.lit("_i) = ");
            w.s(&start);
            w.lit("+(");
            w.s(&tmp);
            w.lit("_i-1)*");
            w.s(&step);
            w.lit(";");
            w.nl();
        });
        Ok(tmp)
    }

    fn exp_reduction(&mut self, e: &Ref<E>, ctx: &Context, pre: &mut W, decls: &mut W) -> Result<String> {
        let E::REDUCTION {
            reductionInfo: ri,
            expr,
            iterators,
        } = &**e
        else {
            unreachable!()
        };
        let supported = match &ri.iterType {
            Absyn::ReductionIterType::THREAD => true,
            Absyn::ReductionIterType::COMBINE => iterators.len() == 1,
        };
        if !supported {
            return unsupported(format!(
                "Code generation does not support multiple iterators: {}",
                exp_str(e)?
            ));
        }
        let is_array = matches!(&*ri.path, Absyn::Path::IDENT { name } if name == "array");
        let mut tmp_decls = W::buffer();
        let mut body_pre = W::buffer();
        let mut range_pre = W::buffer();
        let arr_index = if is_array {
            temp_decl("int", &mut tmp_decls)
        } else {
            String::new()
        };
        let found_first = if !is_array && ri.defaultValue.is_none() {
            temp_decl("int", &mut tmp_decls)
        } else {
            String::new()
        };
        let res_type = exp_type_array_if(&*type_of(e)?)?;
        let res = self.context_cref(&ComponentReference::makeUntypedCrefIdent(ri.resultName.clone()), ctx)?;
        tmp_decls.s(&res_type);
        tmp_decls.lit(" ");
        tmp_decls.s(&res);
        tmp_decls.lit(";");
        tmp_decls.nl();
        let res_tmp = temp_decl(&res_type, decls);
        let mut pre_default = W::buffer();
        let default_value = match (&ri.defaultValue, is_array) {
            (Some(v), false) => self.exp(
                &ValuesUtil::valueExpNoOriginal(v.clone())?,
                ctx,
                &mut pre_default,
                &mut tmp_decls,
            )?,
            _ => String::new(),
        };
        let body_expr = self.context_cref(&ComponentReference::makeUntypedCrefIdent(ri.foldName.clone()), ctx)?;
        let body_type = exp_type_array_if(&*type_of(expr)?)?;
        let body_work = self.exp(expr, ctx, &mut body_pre, &mut tmp_decls)?;
        tmp_decls.s(&body_type);
        tmp_decls.lit(" ");
        tmp_decls.s(&body_expr);
        tmp_decls.lit(";");
        tmp_decls.nl();
        body_pre.s(&body_expr);
        body_pre.lit(" = ");
        body_pre.s(&body_work);
        body_pre.lit(";");
        body_pre.nl();
        let expr_ty = type_of(expr)?;
        let mut fold = W::buffer();
        if is_array {
            if let T::T_ARRAY { ty, .. } = &*expr_ty {
                let tmp_slice = temp_decl("vector<Slice>", decls);
                fold.s(&tmp_slice);
                fold.lit(".clear();\n");
                fold.s(&tmp_slice);
                fold.lit(".push_back(Slice(");
                fold.s(&arr_index);
                fold.lit("++));\nArraySlice<");
                fold.s(&exp_type_short(ty)?);
                fold.lit(">(");
                fold.s(&res);
                fold.lit(", ");
                fold.s(&tmp_slice);
                fold.lit(").assign(");
                fold.s(&body_expr);
                fold.lit(");");
            } else {
                fold.s(&res);
                fold.lit("(");
                fold.s(&arr_index);
                fold.lit("++) = ");
                fold.s(&body_expr);
                fold.lit(";");
            }
        } else if let Some(f_exp) = &ri.foldExp {
            let mut fold_pre = W::buffer();
            let f = self.exp(f_exp, ctx, &mut fold_pre, &mut tmp_decls)?;
            if !found_first.is_empty() {
                fold.lit("if (");
                fold.s(&found_first);
                fold.lit(")\n{\n");
                fold.indent(2, |w| {
                    w.put(&fold_pre);
                    w.soft_nl();
                    w.s(&res);
                    w.lit(" = ");
                    w.s(&f);
                    w.lit(";\n");
                });
                fold.lit("}\nelse\n{\n");
                fold.indent(2, |w| {
                    w.s(&res);
                    w.lit(" = ");
                    w.s(&body_expr);
                    w.lit(";\n");
                    w.s(&found_first);
                    w.lit(" = 1;\n");
                });
                fold.lit("}");
            } else {
                fold.s(&res);
                fold.lit(" = ");
                fold.s(&f);
                fold.lit(";");
            }
        }
        let end_loop = temp_decl("int", &mut tmp_decls);
        let mut loop_head = W::buffer();
        for iter in iterators.iter() {
            let DAE::ReductionIterator {
                id,
                exp: iexp,
                guardExp,
                ty: ity,
            } = &**iter;
            let ident_type = self.exp_type_from_exp(iexp, 2)?;
            let array_type = format!("DynArrayDim1<{ident_type}>");
            let loop_var = format!("{id}_loopVar");
            let mut guard_pre = W::buffer();
            tmp_decls.s(&array_type);
            tmp_decls.lit(" ");
            tmp_decls.s(&loop_var);
            tmp_decls.lit(";/*testloopvar*/");
            tmp_decls.nl();
            let first_index = temp_decl("int", &mut tmp_decls);
            let range = self.exp(iexp, ctx, &mut range_pre, &mut tmp_decls)?;
            range_pre.s(&loop_var);
            range_pre.lit(" = ");
            range_pre.s(&range);
            range_pre.lit("/*testloopvar2*/;");
            range_pre.nl();
            if !first_index.is_empty() {
                range_pre.s(&first_index);
                range_pre.lit(" = 1;");
                range_pre.nl();
            }
            let guard_cond = match guardExp {
                Some(g) => self.exp(g, ctx, &mut guard_pre, &mut tmp_decls)?,
                None => "1".into(),
            };
            let mut iterator_name = String::new();
            push_ident(&mut iterator_name, id);
            iterator_name.push('_');
            tmp_decls.s(&ident_type);
            tmp_decls.lit(" ");
            tmp_decls.s(&iterator_name);
            tmp_decls.lit(";");
            tmp_decls.nl();
            let mut guard = W::buffer();
            guard.put(&guard_pre);
            guard.soft_nl();
            guard.lit("if(");
            guard.s(&guard_cond);
            guard.lit(") { /* found non-guarded */\n");
            guard.indent(2, |w| {
                w.s(&end_loop);
                w.lit("--;\nbreak;\n");
            });
            guard.lit("}");
            let addr = match &**ity {
                T::T_ARRAY { ty: elty, .. } if matches!(&**elty, T::T_COMPLEX { .. }) => {
                    let T::T_COMPLEX { complexClassType, .. } = &**elty else {
                        unreachable!()
                    };
                    let rec = underscore_path(&ClassInfUtil::getStateName(complexClassType));
                    format!("{rec}_array_get({loop_var}, 1, {first_index}++)")
                }
                _ => format!("{loop_var}( {first_index}++)"),
            };
            loop_head.lit("while(");
            loop_head.s(&first_index);
            loop_head.lit(" <=  ");
            loop_head.s(&loop_var);
            loop_head.lit(".getDim(1)) {\n");
            loop_head.indent(2, |w| {
                w.s(&iterator_name);
                w.lit(" = ");
                w.s(&addr);
                w.lit(";\n");
                w.put(&guard);
                w.soft_nl();
            });
            loop_head.lit("}");
        }
        let mut first_value = W::buffer();
        if is_array {
            let length = temp_decl("int", &mut tmp_decls);
            range_pre.s(&length);
            range_pre.lit(" = 0;");
            range_pre.nl();
            for iter in iterators.iter() {
                let DAE::ReductionIterator { id, .. } = &**iter;
                range_pre.s(&length);
                range_pre.lit(" = max(");
                range_pre.s(&length);
                range_pre.lit(", ");
                range_pre.s(id);
                range_pre.lit("_loopVar.getDim(1));");
                range_pre.nl();
            }
            first_value.s(&arr_index);
            first_value.lit(" = 1;\n");
            if let T::T_ARRAY { dims, .. } = &*expr_ty {
                let dim_vec = temp_decl("std::vector<size_t>", &mut tmp_decls);
                let mut dim_sizes = String::new();
                push_sep(&mut dim_sizes, dims.iter(), "; ", |s, d| {
                    s.push_str(&dim_vec);
                    s.push_str(".push_back(");
                    match &**d {
                        DAE::Dimension::DIM_INTEGER { integer } => push_i(s, *integer),
                        DAE::Dimension::DIM_BOOLEAN => s.push('2'),
                        DAE::Dimension::DIM_ENUM { size, .. } => push_i(s, *size),
                        DAE::Dimension::DIM_EXP { exp } => {
                            s.push_str(&self.exp(exp, ctx, &mut range_pre, &mut tmp_decls)?)
                        }
                        _ => {
                            return unsupported(format!(
                                "array reduction unable to generate code for element of unknown dimension sizes; type {}: {}",
                                TypesDump::unparseType(expr_ty.clone())?,
                                exp_str(expr)?
                            ));
                        }
                    }
                    s.push(')');
                    Ok(())
                })?;
                first_value.s(&dim_vec);
                first_value.lit(".push_back(");
                first_value.s(&length);
                first_value.lit(");\n");
                first_value.s(&dim_sizes);
                first_value.lit(";\n");
                first_value.s(&res);
                first_value.lit(".setDims(");
                first_value.s(&dim_vec);
                first_value.lit(");");
            } else {
                first_value.s(&res);
                first_value.lit(".setDims(");
                first_value.s(&length);
                first_value.lit(");");
            }
        } else if !found_first.is_empty() {
            first_value.s(&found_first);
            first_value.lit(" = 0; /* ");
            first_value.s(&dot_path(&ri.path));
            first_value.lit(" lacks default-value */");
        } else {
            first_value.put(&pre_default);
            first_value.soft_nl();
            first_value.s(&res);
            first_value.lit(" = ");
            first_value.s(&default_value);
            first_value.lit("; /* defaultValue */");
        }
        let n = iterators.len() as i64;
        let mut lp = W::buffer();
        lp.lit("while(1) {\n");
        lp.indent(2, |w| {
            w.s(&end_loop);
            w.lit(" = ");
            w.int(n);
            w.lit(";\n");
            w.put(&loop_head);
            w.soft_nl();
            w.lit("if (");
            w.s(&end_loop);
            w.lit(" == 0) {\n");
            w.indent(2, |w| {
                w.put(&body_pre);
                w.soft_nl();
                w.put(&fold);
                w.soft_nl();
            });
            w.lit("} ");
            if n > 0 {
                w.lit("else if (");
                w.s(&end_loop);
                w.lit(" == ");
                w.int(n);
                w.lit(") {\n");
                w.indent(2, |w| w.lit("break;\n"));
                w.lit("} else {\n");
                w.indent(2, |w| {
                    w.lit("throw ModelicaSimulationError(MODEL_ARRAY_FUNCTION,\"Internal error\");\n")
                });
                w.lit("}");
            }
            w.soft_nl();
        });
        lp.lit("}");
        pre.lit("{\n");
        pre.indent(2, |w| {
            w.put(&tmp_decls);
            w.soft_nl();
            w.put(&range_pre);
            w.soft_nl();
            w.put(&first_value);
            w.soft_nl();
            w.put(&lp);
            w.soft_nl();
            if !found_first.is_empty() {
                w.lit("if (!");
                w.s(&found_first);
                w.lit(") throw ModelicaSimulationError(MODEL_ARRAY_FUNCTION,\"Internal error\");");
            }
            w.soft_nl();
            w.s(&res_tmp);
            w.lit(" = ");
            w.s(&res);
            w.lit(";\n");
        });
        pre.lit("}");
        pre.nl();
        Ok(res_tmp)
    }

    #[allow(clippy::too_many_arguments)]
    fn exp_size(
        &mut self,
        e: &Ref<E>,
        exp: &Ref<E>,
        sz: &Option<Ref<E>>,
        ctx: &Context,
        pre: &mut W,
        decls: &mut W,
    ) -> Result<String> {
        let exp_part = self.exp(exp, ctx, pre, decls)?;
        if let Some(dim) = sz {
            let dim_part = self.exp(dim, ctx, pre, decls)?;
            return Ok(format!("{exp_part}.getDim({dim_part})"));
        }
        let _ = e;
        let tmp = temp_decl("vector<size_t>", decls);
        pre.s(&tmp);
        pre.lit(" = ");
        pre.s(&exp_part);
        pre.lit(".getDims();\nDynArrayDim1<int> ");
        pre.s(&tmp);
        pre.lit("_size(");
        pre.s(&tmp);
        pre.lit(".size());\nfor (size_t ");
        pre.s(&tmp);
        pre.lit("_i = 1; ");
        pre.s(&tmp);
        pre.lit("_i <= ");
        pre.s(&tmp);
        pre.lit(".size(); ");
        pre.s(&tmp);
        pre.lit("_i++)\n");
        pre.indent(2, |w| {
            w.s(&tmp);
            w.lit("_size(");
            w.s(&tmp);
            w.lit("_i) = (int)");
            w.s(&tmp);
            w.lit("[");
            w.s(&tmp);
            w.lit("_i-1];");
            w.nl();
        });
        Ok(format!("{tmp}_size"))
    }

    fn exp_matrix(&mut self, e: &Ref<E>, ctx: &Context, pre: &mut W, decls: &mut W) -> Result<String> {
        let E::MATRIX { ty, matrix, .. } = &**e else {
            unreachable!()
        };
        let first = matrix.iter().next();
        match first {
            None => {}
            Some(row) if row.is_empty() && matrix.len() == 1 => {}
            Some(_) => {
                let array_type = exp_type_short(ty)?;
                let stat_array_dim = exp_type_array_if(ty)?;
                let array_var = temp_decl(&array_type, &mut W::buffer());
                let mut params = String::new();
                push_sep(&mut params, matrix.iter(), ",", |s, row| {
                    s.push_str(&self.exps(row.iter(), ",", ctx, pre, decls)?);
                    Ok(())
                })?;
                pre.lit("//default matrix assign\n");
                pre.s(&stat_array_dim);
                pre.lit(" ");
                pre.s(&array_var);
                pre.lit(";\n");
                pre.s(&array_type);
                pre.lit(" ");
                pre.s(&array_var);
                pre.lit("_data[] = {");
                pre.s(&params);
                pre.lit("};\nassignRowMajorData(");
                pre.s(&array_var);
                pre.lit("_data, ");
                pre.s(&array_var);
                pre.lit(");");
                pre.nl();
                return Ok(array_var);
            }
        }
        let typestr = exp_type_short(ty)?;
        Ok(temp_decl(&format!("DynArrayDim2<{typestr}>"), decls))
    }

    fn exp_array(&mut self, e: &Ref<E>, ctx: &Context, pre: &mut W, decls: &mut W) -> Result<String> {
        let E::ARRAY { ty, scalar, array } = &**e else {
            unreachable!()
        };
        let array_type_str = exp_type_short(ty)?;
        let array_type = exp_type_array_if(ty)?;
        let array_var = temp_decl(&array_type_str, &mut W::buffer());
        if array.is_empty() {
            pre.lit("\n   //tmp array\n");
            pre.indent(3, |w| {
                w.s(&array_type);
                w.s(&array_var);
                w.lit(";");
                w.nl();
            });
        } else if *scalar {
            let params = self.exps(array.iter(), ", ", ctx, pre, decls)?;
            pre.s(&array_type_str);
            pre.lit(" ");
            pre.s(&array_var);
            pre.lit("_data[]={");
            pre.s(&params);
            pre.lit("};\n");
            pre.s(&array_type);
            pre.lit(" ");
            pre.s(&array_var);
            pre.lit("(");
            pre.s(&array_var);
            pre.lit("_data);");
            pre.nl();
        } else {
            decls.s(&array_type);
            decls.lit(" ");
            decls.s(&array_var);
            decls.lit(";");
            decls.nl();
            let n = array.len() as i64;
            let mut create = W::buffer();
            let mut i = 0;
            for el in array.iter() {
                i += 1;
                let sub = self.exp(el, ctx, pre, decls)?;
                if i > 1 {
                    create.nl();
                }
                create.s(&array_var);
                create.lit(".append(");
                create.int(i);
                create.lit(", ");
                create.s(&sub);
                create.lit(",");
                create.int(n);
                create.lit(");");
            }
            pre.indent(2, |w| {
                w.put(&create);
                w.soft_nl();
                w.nl();
            });
        }
        Ok(array_var)
    }

    pub(crate) fn subscript(
        &mut self,
        sub: &DAE::Subscript,
        ctx: &Context,
        pre: &mut W,
        decls: &mut W,
    ) -> Result<String> {
        match sub {
            DAE::Subscript::INDEX { exp } => self.exp(exp, ctx, pre, decls),
            _ => unsupported(
                "non INDEX(_) (i.e., slice) subscripts probably should not reach here. Check indexedAssign template."
                    .into(),
            ),
        }
    }

    pub(crate) fn exp_asub(&mut self, e: &Ref<E>, ctx: &Context, pre: &mut W, decls: &mut W) -> Result<String> {
        let E::ASUB { exp, sub } = &**e else { unreachable!() };
        if self.exp_type_from_exp(e, 1)? == "metatype" {
            if sub.len() != 1 {
                return Ok(String::new());
            }
            let e1 = self.exp(exp, ctx, pre, decls)?;
            let idx = self.subscript(sub.head()?, ctx, pre, decls)?;
            return Ok(format!("arrayGet({e1},{idx}) /* DAE.ASUB */"));
        }
        match &**exp {
            E::ASUB { .. } => unsupported(format!(
                "Nested array subscripting *should* have been handled by the routine creating the asub, but for some reason it was not: {}",
                exp_str(exp)?
            )),
            E::ARRAY {
                scalar: true, array, ..
            } if sub.len() == 1 => {
                let res = temp_decl(&self.exp_type_from_exp(exp, 2)?, decls);
                let idx = self.subscript(sub.head()?, ctx, pre, decls)?;
                let mut expl = W::buffer();
                let mut i = 0;
                for el in array.iter() {
                    i += 1;
                    let mut case_decls = W::buffer();
                    let mut case_pre = W::buffer();
                    let v = self.exp(el, ctx, &mut case_pre, &mut case_decls)?;
                    if i > 1 {
                        expl.nl();
                    }
                    expl.lit("case ");
                    expl.int(i);
                    expl.lit(": {\n");
                    expl.indent(2, |w| {
                        w.put(&case_decls);
                        w.soft_nl();
                        w.put(&case_pre);
                        w.soft_nl();
                        w.s(&res);
                        w.lit(" = ");
                        w.s(&v);
                        w.lit(";\nbreak;\n");
                    });
                    expl.lit("}");
                }
                pre.lit("switch (");
                pre.s(&idx);
                pre.lit(") { /* ASUB */\n");
                pre.put(&expl);
                pre.soft_nl();
                pre.lit("default:\n  assert(NULL == \"index out of bounds\");\n}");
                Ok(res)
            }
            E::CREF { ty, .. } => {
                let arr_name =
                    self.exp_cref_rhs(&F::buildCrefExpFromSubs(exp.clone(), sub.clone())?, ctx, pre, decls)?;
                if is_function_context(ctx) {
                    Ok(arr_name)
                } else {
                    self.array_scalar_rhs(ty, sub, &arr_name, ctx, pre, decls)
                }
            }
            _ => {
                let e1 = self.exp(exp, ctx, pre, decls)?;
                let mut idx = String::new();
                push_sep(&mut idx, sub.iter(), ",", |s, sub| {
                    let r = match &**sub {
                        DAE::Subscript::INDEX { exp } => match &**exp {
                            E::ICONST { integer } => istr(*integer),
                            E::ENUM_LITERAL { index, .. } => istr(*index),
                            _ => self.exp(exp, ctx, pre, decls)?,
                        },
                        _ => self.subscript(sub, ctx, pre, decls)?,
                    };
                    s.push_str(&r);
                    Ok(())
                })?;
                Ok(format!("({e1})({idx})"))
            }
        }
    }

    fn array_scalar_rhs(
        &mut self,
        ty: &T,
        subs: &List<Ref<DAE::Subscript>>,
        arr_name: &str,
        ctx: &Context,
        pre: &mut W,
        decls: &mut W,
    ) -> Result<String> {
        let array_type = exp_type_short(ty)?;
        let mut dims = String::new();
        push_sep(&mut dims, subs.iter(), ",", |s, sub| {
            s.push_str(&self.subscript(sub, ctx, pre, decls)?);
            Ok(())
        })?;
        Ok(if array_type == "metatype_array" {
            format!("arrayGet({arr_name},{dims}) /*arrayScalarRhs*/")
        } else {
            format!("{arr_name}({dims})")
        })
    }

    fn exp_cast(&mut self, ty: &T, exp: &Ref<E>, ctx: &Context, pre: &mut W, decls: &mut W) -> Result<String> {
        let exp_var = self.exp(exp, ctx, pre, decls)?;
        Ok(match ty {
            T::T_INTEGER { .. } | T::T_ENUMERATION { .. } => format!("((int){exp_var})"),
            T::T_REAL { .. } => format!("((double){exp_var})"),
            T::T_BOOL { .. } => format!("((bool){exp_var})"),
            T::T_ARRAY { ty: elty, dims } => {
                let from = self.exp_type_from_exp(exp, 1)?;
                let to = exp_type_short(elty)?;
                let tvar = temp_decl(&exp_type_array_dims(elty, dims)?, decls);
                pre.lit("cast_array<");
                pre.s(&from);
                pre.lit(", ");
                pre.s(&to);
                pre.lit(">(");
                pre.s(&exp_var);
                pre.lit(", ");
                pre.s(&tvar);
                pre.lit(");");
                pre.nl();
                tvar
            }
            T::T_COMPLEX {
                varLst,
                complexClassType: ClassInf::State::RECORD { path },
                ..
            } => {
                let tvar = temp_decl(&format!("{}Type", underscore_path(path)), decls);
                let mut first = true;
                for v in varLst.iter() {
                    if !first {
                        pre.nl();
                    }
                    first = false;
                    pre.s(&tvar);
                    pre.lit(".");
                    pre.s(&v.name);
                    pre.lit("_ = ");
                    pre.s(&exp_var);
                    pre.lit(".");
                    pre.s(&v.name);
                    pre.lit("_;");
                }
                pre.nl();
                tvar
            }
            _ => format!("({exp_var}) /* could not cast, using the variable as it is */"),
        })
    }

    fn exp_record(
        &mut self,
        path: &Absyn::Path,
        exps: &List<Ref<E>>,
        comp: &List<ArcStr>,
        ctx: &Context,
        pre: &mut W,
        decls: &mut W,
    ) -> Result<String> {
        let name = temp_decl(&format!("{}Type", underscore_path(path)), decls);
        let mut ass = W::buffer();
        for (e, c) in exps.iter().zip(comp.iter()) {
            let mut compn = String::new();
            push_cref_str(&mut compn, &ComponentReference::makeUntypedCrefIdent(c.clone()));
            let v = self.exp(e, ctx, pre, decls)?;
            ass.s(&name);
            ass.lit(".");
            ass.s(&compn);
            ass.lit(" = ");
            ass.s(&v);
            ass.lit(";");
            ass.nl();
        }
        pre.put(&ass);
        Ok(name)
    }

    fn exp_call(&mut self, call: &Ref<E>, ctx: &Context, pre: &mut W, decls: &mut W) -> Result<String> {
        let E::CALL { path, expLst, attr } = &**call else {
            unreachable!()
        };
        let name = call_name(path);
        let args: Vec<&Ref<E>> = expLst.iter().collect();
        let call_ty = &attr.ty;
        let cs = context_system(ctx);
        match (name, args.as_slice()) {
            ("edge", [e1]) => {
                let v = self.exp(e1, ctx, pre, decls)?;
                return Ok(format!("_discrete_events.edge({v})"));
            }
            ("pre", [arg]) if is_cref(arg) => {
                let v = self.exp(arg, ctx, pre, decls)?;
                return Ok(format!("_discrete_events->pre({v})"));
            }
            ("previous", [arg]) if is_cref(arg) => {
                let E::CREF { componentRef, .. } = &***arg else {
                    unreachable!()
                };
                let e = Expression::crefExp(ComponentReference::crefPrefixPrevious(componentRef.clone()))?;
                return self.exp(&e, ctx, pre, decls);
            }
            ("firstTick", _) => {
                return Ok(if matches!(ctx, Context::SIMULATION_CONTEXT { .. }) {
                    format!("({cs}_clockStart[clockIndex - 1])")
                } else {
                    format!("({cs}_clockStart[clockIndex - 1] || {cs}_clockSubactive[clockIndex - 1])")
                });
            }
            ("interval", _) => return Ok(format!("{cs}_clockInterval[clockIndex - 1]")),
            ("$_clkfire", [arg]) if matches!(&***arg, E::ICONST { .. }) => {
                let E::ICONST { integer } = &***arg else { unreachable!() };
                let idx = U::absoluteClockIdxForBaseClock(*integer, &U::getClockedPartitions(self.sc))?;
                return Ok(format!(
                    "_time_conditions[{idx} - 1 + {}] = (_simTime > _clockTime[{idx} - 1])",
                    time_event_length(self.sc)
                ));
            }
            ("$getPart", [e1]) => return self.exp(e1, ctx, pre, decls),
            ("sample", [idx, start, interval]) if matches!(&***idx, E::ICONST { .. }) => {
                let E::ICONST { integer } = &***idx else { unreachable!() };
                let mut local_pre = W::buffer();
                self.exp(start, &Context::OTHER_CONTEXT, &mut local_pre, decls)?;
                self.exp(interval, &Context::OTHER_CONTEXT, &mut local_pre, decls)?;
                return Ok(format!("{cs}_time_conditions[{}]", integer - 1));
            }
            ("initial", _) => return Ok(format!("{cs}_initial")),
            ("terminal", _) => return Ok(format!("{cs}_terminal")),
            ("DIVISION", [e1, e2]) => {
                let v1 = self.exp(e1, ctx, pre, decls)?;
                let v2 = self.exp(e2, ctx, pre, decls)?;
                let v3 = escaped_exp_str(e2)?;
                let initial = if is_algloop(ctx) {
                    "!_system->_initial"
                } else {
                    "!_initial"
                };
                return Ok(format!(" division({v1},{v2},{initial},\"{v3}\")"));
            }
            ("sign", [e1]) => return Ok(format!("sgn({})", self.exp(e1, ctx, pre, decls)?)),
            ("DIVISION_ARRAY_SCALAR", [e1, e2]) if matches!(&**call_ty, T::T_ARRAY { .. }) => {
                let T::T_ARRAY { ty: elty, dims } = &**call_ty else {
                    unreachable!()
                };
                let ty = match &**elty {
                    T::T_INTEGER { .. } | T::T_ENUMERATION { .. } => "int",
                    _ => "double",
                };
                let n = dims.len();
                let var = temp_decl(&format!("multi_array<{ty},{n}>"), decls);
                let v1 = self.exp(e1, ctx, pre, decls)?;
                let v2 = self.exp(e2, ctx, pre, decls)?;
                escaped_exp_str(e2)?;
                pre.lit("assign_array(");
                pre.s(&var);
                pre.lit(",divide_array<");
                pre.lit(ty);
                pre.lit(",");
                pre.int(n as i64);
                pre.lit(">(");
                pre.s(&v1);
                pre.lit(", ");
                pre.s(&v2);
                pre.lit("));");
                pre.nl();
                return Ok(var);
            }
            ("der", [arg]) if is_cref(arg) => {
                let E::CREF { componentRef, .. } = &***arg else {
                    unreachable!()
                };
                let v = U::cref2simvar(componentRef.clone(), self.sc)?;
                return Ok(format!("__zDot[{}]", v.index));
            }
            ("print", [e1]) => return Ok(format!("puts({})", self.exp(e1, ctx, pre, decls)?)),
            ("integer", [e1, _]) => return Ok(format!("integer({})", self.exp(e1, ctx, pre, decls)?)),
            ("floor", [e1, _] | [e1]) => return Ok(format!("std::floor({})", self.exp(e1, ctx, pre, decls)?)),
            ("ceil", [e1, _] | [e1]) => return Ok(format!("std::ceil({})", self.exp(e1, ctx, pre, decls)?)),
            ("integer", [e1]) => return Ok(format!("integer({})", self.exp(e1, ctx, pre, decls)?)),
            ("max" | "min", [e1, e2]) => {
                let v1 = self.exp(e1, ctx, pre, decls)?;
                let v2 = self.exp(e2, ctx, pre, decls)?;
                return Ok(format!("{name}({v1},{v2})"));
            }
            ("abs", [e1]) => {
                let v = self.exp(e1, ctx, pre, decls)?;
                return Ok(if matches!(&**call_ty, T::T_INTEGER { .. }) {
                    format!("std::labs({v})")
                } else {
                    format!("std::abs({v})")
                });
            }
            ("sqrt", [e1]) => {
                let arg = self.exps(expLst.iter(), ", ", ctx, pre, decls)?;
                if Expression::isPositiveOrZero((*e1).clone())? {
                    let ret = temp_decl(&exp_type_short(call_ty)?, decls);
                    pre.s(&ret);
                    pre.lit(" = std::sqrt(");
                    pre.s(&arg);
                    pre.lit(");");
                    pre.nl();
                    return Ok(ret);
                }
                let tmp = temp_decl(&self.exp_type_from_exp(e1, 2)?, decls);
                let cstr = Util::escapeModelicaStringToCString(exp_str(e1)?);
                pre.s(&tmp);
                pre.lit(" = ");
                pre.s(&arg);
                pre.lit(";\n");
                let msg = format!("\"Model error: Argument of sqrt({cstr}) should be >= 0\"");
                assert_common_var(pre, &format!("{tmp} >= 0.0"), &msg, ctx);
                return Ok(format!("sqrt({tmp})"));
            }
            (
                "sin" | "cos" | "tan" | "asin" | "acos" | "atan" | "sinh" | "cosh" | "tanh" | "exp" | "log" | "log10",
                [_],
            ) => {
                let arg = self.exps(expLst.iter(), ", ", ctx, pre, decls)?;
                return Ok(format!("std::{}({arg})", underscore_path(path)));
            }
            ("atan2", [_, _]) => {
                let arg = self.exps(expLst.iter(), ", ", ctx, pre, decls)?;
                let ret = temp_decl("double", decls);
                pre.s(&ret);
                pre.lit(" = std::atan2(");
                pre.s(&arg);
                pre.lit(");");
                pre.nl();
                return Ok(ret);
            }
            ("smooth", [e1, e2]) => {
                self.exp(e1, ctx, pre, decls)?;
                return self.exp(e2, ctx, pre, decls);
            }
            ("homotopy", [e1, e2]) => {
                let v1 = self.exp(e1, ctx, pre, decls)?;
                self.exp(e2, ctx, pre, decls)?;
                return Ok(v1);
            }
            ("div", [e1, e2]) if matches!(&**call_ty, T::T_INTEGER { .. }) => {
                let v1 = self.exp(e1, ctx, pre, decls)?;
                let v2 = self.exp(e2, ctx, pre, decls)?;
                return Ok(format!("ldiv({v1},{v2}).quot"));
            }
            ("div", [e1, e2] | [e1, e2, _]) => {
                let v1 = self.exp(e1, ctx, pre, decls)?;
                let v2 = self.exp(e2, ctx, pre, decls)?;
                return Ok(format!("omcpp::trunc({v1}/{v2})"));
            }
            ("mod", [e1, e2, _] | [e1, e2]) => {
                let v1 = self.exp(e1, ctx, pre, decls)?;
                let v2 = self.exp(e2, ctx, pre, decls)?;
                return Ok(format!("modelica_mod_{}({v1},{v2})", exp_type_short(call_ty)?));
            }
            ("semiLinear", [e1, e2, e3]) => {
                let v1 = self.exp(e1, ctx, pre, decls)?;
                let v2 = self.exp(e2, ctx, pre, decls)?;
                let v3 = self.exp(e3, ctx, pre, decls)?;
                return Ok(format!("semiLinear({v1},{v2},{v3})"));
            }
            ("max" | "min", [array]) => {
                let v = self.exp(array, ctx, pre, decls)?;
                let t = exp_type_short(call_ty)?;
                let tvar = temp_decl(&t, decls);
                pre.s(&tvar);
                pre.lit(" = min_max<");
                pre.s(&t);
                pre.lit(">(");
                pre.s(&v);
                pre.lit(if name == "max" { ").second;" } else { ").first;" });
                pre.nl();
                return Ok(tvar);
            }
            ("sum" | "product", [array]) => {
                let v = self.exp(array, ctx, pre, decls)?;
                let t = exp_type_short(call_ty)?;
                return Ok(format!("{name}_array<{t}>({v})"));
            }
            ("vector", [exp]) => {
                let v = self.exp(exp, ctx, pre, decls)?;
                return Ok(match &**call_ty {
                    T::T_ARRAY { ty: elty, .. } => format!(
                        "DynArrayDim1<{}>({v}.getNumElems(), ConstArray({v}).getData())",
                        exp_type_short(elty)?
                    ),
                    _ => format!("StatArrayDim1<{}, 1, true>(&{v})", exp_type_short(call_ty)?),
                });
            }
            ("matrix", [exp]) if matches!(&**call_ty, T::T_ARRAY { .. }) => {
                let T::T_ARRAY { ty: elty, .. } = &**call_ty else {
                    unreachable!()
                };
                let v = self.exp(exp, ctx, pre, decls)?;
                let t = exp_type_short(elty)?;
                let arr = temp_decl1(&format!("const BaseArray<{t}>&"), &v, pre);
                let tvar = temp_decl(&format!("DynArrayDim2<{t}>"), decls);
                pre.lit("for (size_t dim = 3; dim <= ");
                pre.s(&arr);
                pre.lit(".getNumDims(); dim++) {\n");
                pre.indent(2, |w| {
                    w.lit("if (");
                    w.s(&arr);
                    w.lit(".getDim(dim) != 1)\n");
                    w.indent(2, |w| {
                        w.lit("throw ModelicaSimulationError(MODEL_ARRAY_FUNCTION, \"Invalid dimension \" + omcpp::to_string(dim) + \" of argument to matrix, expected dimension size 1 but got \" + omcpp::to_string(");
                        w.s(&arr);
                        w.lit(".getDim(dim)) + \".\");\n");
                    });
                });
                pre.lit("}\n");
                pre.s(&tvar);
                pre.lit(".setDims(");
                pre.s(&arr);
                pre.lit(".getDim(1), ");
                pre.s(&arr);
                pre.lit(".getDim(2));\n");
                pre.s(&tvar);
                pre.lit(".assign(");
                pre.s(&arr);
                pre.lit(".getData());");
                pre.nl();
                return Ok(tvar);
            }
            ("fill", [val, dims @ ..]) => {
                let val = self.exp(val, ctx, pre, decls)?;
                let dims_exp = self.exps(dims.iter().copied(), ",", ctx, pre, decls)?;
                let t = exp_type_short(call_ty)?;
                let tvar = temp_decl(&format!("DynArrayDim{}<{t}>", dims.len()), decls);
                pre.s(&tvar);
                pre.lit(".setDims(");
                pre.s(&dims_exp);
                pre.lit(");");
                pre.nl();
                pre.lit("fill_array<");
                pre.s(&t);
                pre.lit(">(");
                pre.s(&tvar);
                pre.lit(", ");
                pre.s(&val);
                pre.lit(");");
                pre.nl();
                return Ok(tvar);
            }
            ("cat", [dim, a0, arrays @ ..]) => {
                let dim_exp = self.exp(dim, ctx, pre, decls)?;
                let a0_ty = type_of(a0)?;
                let tmp_type = match &*a0_ty {
                    T::T_ARRAY { dims, .. } => format!("DynArrayDim{}<{}>", dims.len(), exp_type_short(&a0_ty)?),
                    _ => "array error".into(),
                };
                let t = exp_type_short(call_ty)?;
                let tvar = temp_decl(&tmp_type, decls);
                let a0str = self.exp(a0, ctx, pre, decls)?;
                let mut list = String::new();
                push_sep(&mut list, arrays.iter(), "\n", |s, a| {
                    let v = self.exp(a, ctx, pre, decls)?;
                    s.push_str(&tvar);
                    s.push_str("_list.push_back(&");
                    s.push_str(&v);
                    s.push_str(");");
                    Ok(())
                })?;
                pre.lit("vector<const BaseArray<");
                pre.s(&t);
                pre.lit(">*> ");
                pre.s(&tvar);
                pre.lit("_list;\n");
                pre.s(&tvar);
                pre.lit("_list.push_back(&");
                pre.s(&a0str);
                pre.lit(");\n");
                pre.s(&list);
                pre.soft_nl();
                pre.lit("cat_array<");
                pre.s(&t);
                pre.lit(">(");
                pre.s(&dim_exp);
                pre.lit(", ");
                pre.s(&tvar);
                pre.lit("_list, ");
                pre.s(&tvar);
                pre.lit(");");
                pre.nl();
                return Ok(tvar);
            }
            ("promote", [a, n]) => {
                let v1 = self.exp(a, ctx, pre, decls)?;
                let v2 = self.exp(n, ctx, pre, decls)?;
                let tmp = temp_decl(&exp_type_array_if(call_ty)?, decls);
                pre.lit("promote_array(");
                pre.s(&v2);
                pre.lit(", ");
                pre.s(&v1);
                pre.lit(", ");
                pre.s(&tmp);
                pre.lit(");");
                pre.nl();
                return Ok(format!("{tmp} "));
            }
            ("transpose", [a]) => {
                let v = self.exp(a, ctx, pre, decls)?;
                let t = self.exp_type_from_exp(a, 1)?;
                let tvar = temp_decl(&self.exp_type_from_exp(a, 4)?, decls);
                pre.lit("transpose_array<");
                pre.s(&t);
                pre.lit(">(");
                pre.s(&v);
                pre.lit(", ");
                pre.s(&tvar);
                pre.lit(");");
                pre.nl();
                return Ok(tvar);
            }
            ("cross", [v1, v2]) if matches!(&**call_ty, T::T_ARRAY { .. }) => {
                let T::T_ARRAY { ty: elty, dims } = &**call_ty else {
                    unreachable!()
                };
                let v1 = self.exp(v1, ctx, pre, decls)?;
                let v2 = self.exp(v2, ctx, pre, decls)?;
                let ty = match &**elty {
                    T::T_INTEGER { .. } | T::T_ENUMERATION { .. } => "int",
                    _ => "double",
                };
                let tvar = temp_decl(&format!("multi_array<{ty},{}>", dims.len()), decls);
                pre.lit("assign_array(");
                pre.s(&tvar);
                pre.lit(",cross_array<");
                pre.lit(ty);
                pre.lit(">(");
                pre.s(&v1);
                pre.lit(",");
                pre.s(&v2);
                pre.lit("));");
                pre.nl();
                return Ok(tvar);
            }
            ("identity", [a]) => {
                let v = self.exp(a, ctx, pre, decls)?;
                let tvar = temp_decl("DynArrayDim2<int>", decls);
                pre.lit("identity_alloc(");
                pre.s(&v);
                pre.lit(", ");
                pre.s(&tvar);
                pre.lit(");");
                pre.nl();
                if matches!(&**call_ty, T::T_ARRAY { ty, .. } if matches!(&**ty, T::T_REAL { .. })) {
                    let rvar = temp_decl("DynArrayDim2<double>", decls);
                    pre.lit("cast_array<int, double>(");
                    pre.s(&tvar);
                    pre.lit(", ");
                    pre.s(&rvar);
                    pre.lit(");");
                    pre.nl();
                    return Ok(rvar);
                }
                return Ok(tvar);
            }
            ("diagonal", [v]) if matches!(&**call_ty, T::T_ARRAY { .. }) => {
                let T::T_ARRAY { ty: elty, .. } = &**call_ty else {
                    unreachable!()
                };
                let v = self.exp(v, ctx, pre, decls)?;
                let tvar = temp_decl(&format!("DynArrayDim2<{}>", exp_type_short(elty)?), decls);
                pre.lit("diagonal_alloc(");
                pre.s(&v);
                pre.lit(", ");
                pre.s(&tvar);
                pre.lit(");");
                pre.nl();
                return Ok(tvar);
            }
            ("rem", [e1, e2]) => {
                let v1 = self.exp(e1, ctx, pre, decls)?;
                let v2 = self.exp(e2, ctx, pre, decls)?;
                let t = self.exp_type_from_exp(e1, 1)?;
                return Ok(format!("modelica_rem_{t}({v1},{v2})"));
            }
            ("String", [s, rest @ ..]) if (1..=3).contains(&rest.len()) => {
                let tvar = if rest.len() == 1 {
                    temp_decl("string", decls)
                } else {
                    temp_decl("string", &mut W::buffer())
                };
                let s_exp = self.exp(s, ctx, pre, decls)?;
                for r in rest {
                    self.exp(r, ctx, pre, decls)?;
                }
                self.exp_type_from_exp(s, 2)?;
                pre.lit("string ");
                pre.s(&tvar);
                pre.lit(" = omcpp::to_string(");
                pre.s(&s_exp);
                pre.lit(");");
                pre.nl();
                return Ok(tvar);
            }
            ("delay", [idx, e, d, delay_max]) => {
                let tvar = temp_decl("double", decls);
                let index = self.exp(idx, ctx, pre, decls)?;
                let v1 = self.exp(e, ctx, pre, decls)?;
                let v2 = self.exp(d, ctx, pre, decls)?;
                let v3 = self.exp(delay_max, ctx, pre, decls)?;
                pre.s(&tvar);
                pre.lit(" = delay(");
                pre.s(&index);
                pre.lit(", ");
                pre.s(&v1);
                pre.lit(",  ");
                pre.s(&v2);
                pre.lit(", ");
                pre.s(&v3);
                pre.lit(");");
                pre.nl();
                return Ok(tvar);
            }
            ("Integer", [e1]) => return Ok(format!("((int){})", self.exp(e1, ctx, pre, decls)?)),
            ("clock", []) => return Ok("mmc_clock()".into()),
            ("noEvent", [e1]) => return self.exp(e1, ctx, pre, decls),
            ("mmc_get_field", [s1, i]) if matches!(&***i, E::ICONST { .. }) => {
                let E::ICONST { integer } = &***i else { unreachable!() };
                let tvar = temp_decl("modelica_metatype", decls);
                let part = self.exp(s1, ctx, pre, decls)?;
                pre.s(&tvar);
                pre.lit(" = MMC_FETCH(MMC_OFFSET(MMC_UNTAGPTR(");
                pre.s(&part);
                pre.lit("), ");
                pre.int(*integer);
                pre.lit("));");
                pre.nl();
                return Ok(tvar);
            }
            _ => {}
        }
        let fun_name = underscore_path(path);
        match &**call_ty {
            T::T_NORETCALL { .. } => {
                let arg = self.exps(expLst.iter(), ", ", ctx, pre, decls)?;
                let mut f = String::new();
                push_context_fun_name(&mut f, &fun_name, ctx);
                pre.s(&f);
                pre.lit("(");
                pre.s(&arg);
                pre.lit(");");
                pre.nl();
                Ok(String::new())
            }
            T::T_ARRAY { .. } => {
                let arg = self.exps(expLst.iter(), ",", ctx, pre, decls)?;
                let ret_var = temp_decl(&format!("{fun_name}RetType"), decls);
                let mut f = String::new();
                push_context_fun_name(&mut f, &fun_name, ctx);
                pre.s(&f);
                pre.lit("(");
                pre.s(&arg);
                if !expLst.is_empty() {
                    pre.lit(",");
                }
                pre.s(&ret_var);
                pre.lit(");");
                pre.nl();
                Ok(ret_var)
            }
            _ if fun_name == "Modelica_Utilities_Files_loadResource" => Ok("\"noName\"".into()),
            _ => {
                let arg = self.exps(expLst.iter(), ", ", ctx, pre, decls)?;
                let ret_var = temp_decl(&format!("{fun_name}RetType"), decls);
                if is_function_context(ctx) {
                    pre.s(&fun_name);
                    pre.lit("(");
                    pre.s(&arg);
                    if !expLst.is_empty() {
                        pre.lit(",");
                    }
                    pre.s(&ret_var);
                } else {
                    let mut f = String::new();
                    push_context_fun_name(&mut f, &fun_name, ctx);
                    pre.s(&f);
                    pre.lit("(");
                    pre.s(&arg);
                    if !expLst.is_empty() {
                        pre.lit(",");
                    }
                    pre.lit(" ");
                    pre.s(&ret_var);
                }
                pre.lit(");");
                pre.nl();
                Ok(ret_var)
            }
        }
    }

    pub fn exp_type_from_exp(&self, e: &Ref<E>, flag: i32) -> Result<String> {
        Ok(match &**e {
            E::ICONST { .. } | E::ENUM_LITERAL { .. } => "int".into(),
            E::RCONST { .. } => "double".into(),
            E::SCONST { .. } => (if flag == 1 { "string" } else { "modelica_string" }).into(),
            E::BCONST { .. } => (if flag == 1 { "bool" } else { "modelica_boolean" }).into(),
            E::BINARY { operator, .. }
            | E::UNARY { operator, .. }
            | E::LBINARY { operator, .. }
            | E::LUNARY { operator, .. }
            | E::RELATION { operator, .. } => exp_type_from_op(operator, flag)?,
            E::IFEXP { expThen, .. } => self.exp_type_from_exp(expThen, flag)?,
            E::CALL { attr, .. } => exp_type_flag(&attr.ty, flag)?,
            E::RECORD { ty, .. }
            | E::ARRAY { ty, .. }
            | E::MATRIX { ty, .. }
            | E::RANGE { ty, .. }
            | E::CAST { ty, .. }
            | E::TSUB { ty, .. }
            | E::CREF { ty, .. } => exp_type_flag(ty, flag)?,
            E::ASUB { .. } | E::REDUCTION { .. } | E::SIZE { .. } => exp_type_flag(&*type_of(e)?, flag)?,
            E::RSUB { ix: -1, ty, .. } => exp_type_flag(ty, flag)?,
            E::METARECORDCALL { .. } | E::RSUB { .. } | E::BOX { .. } => {
                (if flag == 1 { "metatype" } else { "modelica_metatype" }).into()
            }
            E::UNBOX { ty, .. } => exp_type_flag(ty, flag)?,
            E::SHARED_LITERAL { exp, .. } => self.exp_type_from_exp(exp, flag)?,
            _ => return unsupported(format!("expTypeFromExpFlag(flag={flag}):{}", exp_str(e)?)),
        })
    }

    fn exp_binary(
        &mut self,
        op: &DAE::Operator,
        exp1: &Ref<E>,
        exp2: &Ref<E>,
        ctx: &Context,
        pre: &mut W,
        decls: &mut W,
    ) -> Result<String> {
        use DAE::Operator as O;
        let e1 = self.exp(exp1, ctx, pre, decls)?;
        let e2 = self.exp(exp2, ctx, pre, decls)?;
        let mut array_op = |func: &str, ty: &T, swap: bool, pre: &mut W, decls: &mut W| -> Result<String> {
            let T::T_ARRAY { ty: elty, dims } = ty else {
                unreachable!()
            };
            let tvar = temp_decl(&exp_type_array_dims(elty, dims)?, decls);
            pre.lit(func);
            pre.lit("<");
            pre.s(&exp_type_short(elty)?);
            pre.lit(">(");
            let (a, b) = if swap { (&e2, &e1) } else { (&e1, &e2) };
            pre.s(a);
            pre.lit(", ");
            pre.s(b);
            pre.lit(", ");
            pre.s(&tvar);
            pre.lit(");");
            pre.nl();
            Ok(tvar)
        };
        let is_array = |ty: &T| matches!(ty, T::T_ARRAY { .. });
        Ok(match op {
            O::ADD { .. } => format!("({e1} + {e2})"),
            O::SUB { .. } => format!("({e1} - {e2})"),
            O::MUL { .. } => format!("({e1} * {e2})"),
            O::DIV { .. } => {
                let e2str = escaped_exp_str(exp2)?;
                let initial = if is_algloop(ctx) {
                    "!_system->_initial"
                } else {
                    "!_initial"
                };
                format!("division({e1},{e2},{initial},\"{e2str}\")")
            }
            O::POW { .. } => format!("std::pow({e1}, {e2})"),
            O::AND { .. } => format!("({e1} && {e2})"),
            O::OR { .. } => format!("({e1} || {e2})"),
            O::MUL_ARRAY_SCALAR { ty } | O::MUL_MATRIX_PRODUCT { ty } if is_array(ty) => {
                array_op("multiply_array", ty, false, pre, decls)?
            }
            O::DIV_ARRAY_SCALAR { ty } | O::DIV_SCALAR_ARRAY { ty } if is_array(ty) => {
                array_op("divide_array", ty, false, pre, decls)?
            }
            O::UMINUS { .. } => "daeExpBinary:ERR UMINUS not supported".into(),
            O::UMINUS_ARR { .. } => "daeExpBinary:ERR UMINUS_ARR not supported".into(),
            O::ADD_ARR { ty } if is_array(ty) => array_op("add_array", ty, false, pre, decls)?,
            O::SUB_ARR { ty } if is_array(ty) => array_op("subtract_array", ty, false, pre, decls)?,
            O::MUL_ARR { ty } if is_array(ty) => array_op("multiply_array_elem_wise", ty, false, pre, decls)?,
            O::DIV_ARR { ty } if is_array(ty) => array_op("divide_array_elem_wise", ty, false, pre, decls)?,
            O::ADD_ARRAY_SCALAR { ty } if is_array(ty) => {
                let swap = !Expression::isArrayType(&type_of(exp1)?);
                array_op("add_array_scalar", ty, swap, pre, decls)?
            }
            O::SUB_SCALAR_ARRAY { ty } if is_array(ty) => array_op("subtract_array_scalar", ty, true, pre, decls)?,
            O::MUL_SCALAR_PRODUCT { ty } => format!("dot_array<{}>({e1}, {e2})", exp_type_short(ty)?),
            O::POW_ARRAY_SCALAR { ty, .. } if is_array(ty) => {
                let T::T_ARRAY { ty: elty, dims } = &**ty else {
                    unreachable!()
                };
                let tvar = temp_decl(&exp_type_array_dims(elty, dims)?, decls);
                pre.lit("pow_array_scalar(");
                pre.s(&e1);
                pre.lit(", ");
                pre.s(&e2);
                pre.lit(", ");
                pre.s(&tvar);
                pre.lit(");");
                pre.nl();
                tvar
            }
            O::POW_SCALAR_ARRAY { .. } => "daeExpBinary:ERR POW_SCALAR_ARRAY not supported".into(),
            O::POW_ARR { .. } => "daeExpBinary:ERR POW_ARR not supported".into(),
            O::POW_ARR2 { .. } => "daeExpBinary:ERR POW_ARR2 not supported".into(),
            O::NOT { .. } => "daeExpBinary:ERR NOT not supported".into(),
            O::LESS { .. } => "daeExpBinary:ERR LESS not supported".into(),
            O::LESSEQ { .. } => "daeExpBinary:ERR LESSEQ not supported".into(),
            O::GREATER { .. } => "daeExpBinary:ERR GREATER not supported".into(),
            O::GREATEREQ { .. } => "daeExpBinary:ERR GREATEREQ not supported".into(),
            O::EQUAL { .. } => "daeExpBinary:ERR EQUAL not supported".into(),
            O::NEQUAL { .. } => "daeExpBinary:ERR NEQUAL not supported".into(),
            O::USERDEFINED { .. } => "daeExpBinary:ERR POW_ARR not supported".into(),
            _ => format!(
                "daeExpBinary:ERR {} {} {}",
                exp_str(exp1)?,
                ExpressionDump::binopSymbol(op)?,
                exp_str(exp2)?
            ),
        })
    }

    fn exp_unary(
        &mut self,
        op: &DAE::Operator,
        exp: &Ref<E>,
        ctx: &Context,
        pre: &mut W,
        decls: &mut W,
    ) -> Result<String> {
        use DAE::Operator as O;
        let e = self.exp(exp, ctx, pre, decls)?;
        Ok(match op {
            O::UMINUS { .. } => format!("(-{e})"),
            O::UMINUS_ARR { ty } => match &**ty {
                T::T_ARRAY { ty: elty, dims } if matches!(&**elty, T::T_REAL { .. }) => {
                    let mut dimensions = String::new();
                    push_sep(&mut dimensions, dims.iter(), ",", |s, d| {
                        if let DAE::Dimension::DIM_INTEGER { integer } = &**d {
                            push_i(s, *integer);
                        }
                        Ok(())
                    })?;
                    let n = dims.len();
                    let t = if dimensions.is_empty() {
                        format!("DynArrayDim{n}<double>")
                    } else {
                        format!("StatArrayDim{n}<double, {dimensions}>")
                    };
                    let tvar = temp_decl(&t, decls);
                    pre.lit("usub_array<double>(");
                    pre.s(&e);
                    pre.lit(",");
                    pre.s(&tvar);
                    pre.lit(");");
                    pre.nl();
                    tvar
                }
                T::T_ARRAY { ty: elty, dims } if matches!(&**elty, T::T_INTEGER { .. }) => {
                    let tvar = temp_decl(&format!("multi_array<int,{}>/*multi3*/", dims.len()), decls);
                    pre.lit("usub_array<int>(");
                    pre.s(&e);
                    pre.lit(",");
                    pre.s(&tvar);
                    pre.lit(");");
                    pre.nl();
                    tvar
                }
                _ => "unary minus for non-real arrays not implemented".into(),
            },
            _ => "daeExpUnary:ERR".into(),
        })
    }

    fn exp_relation(&mut self, e: &Ref<E>, ctx: &Context, pre: &mut W, decls: &mut W) -> Result<String> {
        use DAE::Operator as O;
        let E::RELATION {
            exp1,
            operator,
            exp2,
            index,
            optionExpisASUB,
        } = &**e
        else {
            unreachable!()
        };
        if optionExpisASUB.is_some() {
            let e1 = self.exp(exp1, ctx, pre, decls)?;
            let e2 = self.exp(exp2, ctx, pre, decls)?;
            let op = match operator {
                O::LESS { .. } => "<",
                O::LESSEQ { .. } => "<=",
                O::GREATER { .. } => ">",
                O::GREATEREQ { .. } => ">=",
                _ => return Ok(String::new()),
            };
            return Ok(if is_algloop(ctx) {
                let sp = if op == ">=" { "  " } else { " " };
                format!("_system->getCondition({index}){sp}&& ({e1} {op} {e2})")
            } else {
                format!("({e1} {op} {e2})")
            });
        }
        let e1 = self.exp(exp1, ctx, pre, decls)?;
        let e2 = self.exp(exp2, ctx, pre, decls)?;
        let ty = match operator {
            O::LESS { ty }
            | O::GREATER { ty }
            | O::LESSEQ { ty }
            | O::GREATEREQ { ty }
            | O::EQUAL { ty }
            | O::NEQUAL { ty } => Some(ty),
            _ => None,
        };
        enum K {
            Bool,
            Str,
            Num,
            Enum,
            Other,
        }
        let k = match ty.map(|t| &**t) {
            Some(T::T_BOOL { .. }) => K::Bool,
            Some(T::T_STRING { .. }) => K::Str,
            Some(T::T_INTEGER { .. } | T::T_REAL { .. }) => K::Num,
            Some(T::T_ENUMERATION { .. }) => K::Enum,
            _ => K::Other,
        };
        let is_eq = matches!(operator, O::EQUAL { .. } | O::NEQUAL { .. });
        if *index != -1 {
            return Ok(match k {
                K::Str if !is_eq => "# string comparison not supported\n".into(),
                K::Bool | K::Num | K::Str => {
                    let cond = if is_algloop(ctx) {
                        "_system->getCondition("
                    } else {
                        "getCondition("
                    };
                    format!("{cond}{index})")
                }
                _ => "daeExpRelationCondition:ERR".into(),
            });
        }
        let sym = match operator {
            O::LESS { .. } => "<",
            O::GREATER { .. } => ">",
            O::LESSEQ { .. } => "<=",
            O::GREATEREQ { .. } => ">=",
            O::EQUAL { .. } => "==",
            O::NEQUAL { .. } => "!=",
            _ => return Ok("daeExpRelation:ERR".into()),
        };
        Ok(match k {
            K::Bool => match operator {
                O::LESS { .. } => format!("(!{e1} && {e2})"),
                O::GREATER { .. } => format!("({e1} && !{e2})"),
                O::LESSEQ { .. } => format!("(!{e1} || {e2})"),
                O::GREATEREQ { .. } => format!("({e1} || !{e2})"),
                O::EQUAL { .. } => format!("((!{e1} && !{e2}) || ({e1} && {e2}))"),
                _ => format!("((!{e1} && {e2}) || ({e1} && !{e2}))"),
            },
            K::Str if !is_eq => "# string comparison not supported\n".into(),
            K::Str | K::Num | K::Enum => format!("({e1} {sym} {e2})"),
            K::Other => "daeExpRelation:ERR".into(),
        })
    }

    #[allow(clippy::too_many_arguments)]
    fn exp_if(
        &mut self,
        cond: &Ref<E>,
        then_: &Ref<E>,
        else_: &Ref<E>,
        ctx: &Context,
        pre: &mut W,
        decls: &mut W,
    ) -> Result<String> {
        let cond_exp = self.exp(cond, ctx, pre, decls)?;
        let mut pre_then = W::buffer();
        let e_then = self.exp(then_, ctx, &mut pre_then, decls)?;
        let mut pre_else = W::buffer();
        let e_else = self.exp(else_, ctx, &mut pre_else, decls)?;
        let res_var = self.exp_type_from_exp_array_if(else_, ctx, pre, decls)?;
        let assign = |w: &mut W, e: &Ref<E>, v: &str| -> Result<()> {
            w.s(&res_var);
            if matches!(&*type_of(e)?, T::T_ARRAY { .. }) {
                w.lit(".assign(");
                w.s(v);
                w.lit(");");
            } else {
                w.lit(" = ");
                w.s(v);
                w.lit(";");
            }
            Ok(())
        };
        pre.lit("if ");
        if cond_exp.starts_with('(') {
            pre.s(&cond_exp);
        } else {
            pre.lit("(");
            pre.s(&cond_exp);
            pre.lit(")");
        }
        pre.lit(" {\n");
        pre.indent(2, |w| -> Result<()> {
            w.put(&pre_then);
            w.soft_nl();
            assign(w, then_, &e_then)?;
            w.soft_nl();
            Ok(())
        })?;
        pre.lit("} else {\n");
        pre.indent(2, |w| -> Result<()> {
            w.put(&pre_else);
            w.soft_nl();
            assign(w, else_, &e_else)?;
            w.soft_nl();
            Ok(())
        })?;
        pre.lit("}");
        pre.nl();
        Ok(res_var)
    }

    fn exp_type_from_exp_array_if(&mut self, e: &Ref<E>, ctx: &Context, pre: &mut W, decls: &mut W) -> Result<String> {
        if let E::ARRAY { ty, array, .. } = &**e {
            let array_type_str = exp_type_short(ty)?;
            let stat_array_dim = exp_type_array_if(ty)?;
            let array_var = temp_decl(&array_type_str, &mut W::buffer());
            self.exps(array.iter(), ", ", ctx, pre, decls)?;
            pre.lit("\n   //tmp array\n");
            pre.indent(3, |w| {
                w.s(&stat_array_dim);
                w.s(&array_var);
                w.lit(";/*testarray6*/");
                w.nl();
            });
            return Ok(array_var);
        }
        let ty = type_of(e)?;
        let res_type = match &*ty {
            T::T_ARRAY { dims, .. } => format!("DynArrayDim{}<{}>", dims.len(), exp_type_short(&ty)?),
            _ => exp_type_flag(&ty, 2)?,
        };
        Ok(temp_decl(&res_type, decls))
    }

    fn exp_tsub(&mut self, e: &Ref<E>, ctx: &Context, pre: &mut W, decls: &mut W) -> Result<String> {
        let E::TSUB { exp, ix, .. } = &**e else { unreachable!() };
        if *ix == 1 {
            let v = self.exp(exp, ctx, pre, decls)?;
            return Ok(format!("get<0>({v}.data)"));
        }
        let E::CALL { path, attr, .. } = &**exp else {
            return unsupported(format!(
                "{}: TSUB only makes sense if the subscripted expression is a function call of tuple type",
                exp_str(e)?
            ));
        };
        if !matches!(&*attr.ty, T::T_TUPLE { .. }) {
            return unsupported(format!(
                "{}: TSUB only makes sense if the subscripted expression is a function call of tuple type",
                exp_str(e)?
            ));
        }
        let ret_var = temp_decl(&format!("{}RetType", underscore_path(path)), decls);
        let res = self.exp_call_tuple(exp, &ret_var, ctx, pre, decls)?;
        pre.s(&res);
        pre.lit(";");
        pre.nl();
        Ok(format!("get<{}>({ret_var}.data)", ix - 1))
    }

    fn exp_call_tuple(
        &mut self,
        call: &Ref<E>,
        outputs: &str,
        ctx: &Context,
        pre: &mut W,
        decls: &mut W,
    ) -> Result<String> {
        let E::CALL { path, expLst, attr } = &**call else {
            return Ok(String::new());
        };
        let arg = self.exps(expLst.iter(), ", ", ctx, pre, decls)?;
        if attr.isFunctionPointerCall {
            let cast1 = self.generate_type_cast(&attr.ty, expLst, true, ctx, pre, decls)?;
            let cast2 = self.generate_type_cast(&attr.ty, expLst, false, ctx, pre, decls)?;
            let name = format!("_{}", underscore_path(path));
            let func = format!("(MMC_FETCH(MMC_OFFSET(MMC_UNTAGPTR({name}), 1)))");
            let closure = format!("(MMC_FETCH(MMC_OFFSET(MMC_UNTAGPTR({name}), 2)))");
            let mut ptr_args = format!("threadData, {closure}");
            for e in expLst.iter() {
                ptr_args.push_str(", ");
                ptr_args.push_str(&self.exp(e, ctx, pre, decls)?);
            }
            Ok(format!(
                "/*Closure?*/{closure} ? ({cast1} {func}) ({ptr_args}{outputs}) : ({cast2} {func}) ({arg}{outputs})"
            ))
        } else {
            let mut f = String::new();
            push_context_fun_name(&mut f, &underscore_path(path), ctx);
            Ok(format!("{f}({arg},{outputs})"))
        }
    }

    fn generate_type_cast(
        &mut self,
        ty: &T,
        es: &List<Ref<E>>,
        is_closure: bool,
        ctx: &Context,
        pre: &mut W,
        decls: &mut W,
    ) -> Result<String> {
        let ret = if matches!(ty, T::T_NORETCALL { .. }) {
            "void"
        } else {
            "modelica_metatype"
        };
        let mut s = format!("({ret}(*)(threadData_t*");
        if is_closure {
            s.push_str(", modelica_metatype");
        }
        for e in es.iter() {
            s.push_str(", ");
            s.push_str(&self.exp_type_from_exp_array_if(e, ctx, pre, decls)?);
        }
        if let T::T_TUPLE { types, .. } = ty {
            for t in types.iter().skip(1) {
                s.push_str(", ");
                s.push_str(&exp_type_array_if(t)?);
            }
        }
        s.push_str("))");
        Ok(s)
    }

    fn exp_part_eval_function(&mut self, e: &Ref<E>, ctx: &Context, pre: &mut W, decls: &mut W) -> Result<String> {
        let E::PARTEVALFUNCTION {
            expList, ty, origType, ..
        } = &**e
        else {
            unreachable!()
        };
        if let (T::T_FUNCTION_REFERENCE_VAR { functionType: t }, T::T_FUNCTION_REFERENCE_VAR { functionType: t_orig }) =
            (&**ty, &**origType)
            && let T::T_FUNCTION { path, .. } = &**t_orig
        {
            let name = underscore_path(path);
            let mut args = String::new();
            for a in expList.iter() {
                args.push_str(", ");
                args.push_str(&self.exp(a, ctx, pre, decls)?);
            }
            return self.function_closure(&name, &args, t, t_orig, ctx);
        }
        unsupported(format!(
            "PARTEVALFUNCTION: {}, ty={}, origType={}",
            exp_str(e)?,
            TypesDump::unparseType(ty.clone())?,
            TypesDump::unparseType(origType.clone())?
        ))
    }

    /// Declares the class of a closure in the declarations.
    fn function_closure(&mut self, name: &str, args: &str, t: &T, t_orig: &T, ctx: &Context) -> Result<String> {
        let (T::T_FUNCTION { funcArg: fargs, .. }, T::T_FUNCTION { funcArg: orig, .. }) = (t, t_orig) else {
            return Ok(String::new());
        };
        let closure = format!("_Closure{}_{name}", System::tmpTickIndex(2));
        let functions = if is_function_context(ctx) { "this" } else { "_functions" };
        let diff = L::setDifference(orig.clone(), fargs)?;
        let mut args_decl = String::new();
        for a in diff.iter() {
            args_decl.push_str(", ");
            args_decl.push_str(&exp_type_unboxed(&a.ty)?);
            args_decl.push(' ');
            args_decl.push_str(&a.name);
        }
        let mut call_decl = String::new();
        for a in fargs.iter() {
            call_decl.push_str(&exp_type_unboxed(&a.ty)?);
            call_decl.push(' ');
            call_decl.push_str(&a.name);
            call_decl.push_str(", ");
        }
        let mut call_orig = String::new();
        for a in orig.iter() {
            call_orig.push_str(&a.name);
            call_orig.push_str(", ");
        }
        let w = &mut self.decl;
        w.lit("\nclass ");
        w.s(&closure);
        w.lit("\n{\n");
        w.indent(2, |w| -> Result<()> {
            w.lit("Functions* _functions;\n");
            for a in diff.iter() {
                w.s(&exp_type_unboxed(&a.ty)?);
                w.lit(" ");
                w.s(&a.name);
                w.lit(";");
                w.nl();
            }
            w.soft_nl();
            Ok(())
        })?;
        w.lit(" public:\n");
        w.indent(2, |w| -> Result<()> {
            w.s(&closure);
            w.lit("(Functions* functions");
            w.s(&args_decl);
            w.lit(")\n  : _functions(functions)\n");
            w.indent(2, |w| {
                for a in diff.iter() {
                    w.lit(", ");
                    w.s(&a.name);
                    w.lit("(");
                    w.s(&a.name);
                    w.lit(")");
                    w.nl();
                }
                w.soft_nl();
            });
            w.lit("{}\nvoid operator()(");
            w.s(&call_decl);
            w.s(name);
            w.lit("RetType &output) {\n");
            w.indent(2, |w| {
                w.lit("_functions->");
                w.s(name);
                w.lit("(");
                w.s(&call_orig);
                w.lit("output);\n");
            });
            w.lit("}\n");
            Ok(())
        })?;
        w.lit("};");
        w.nl();
        Ok(format!("{closure}({functions}{args})"))
    }

    pub fn alg_stmt_tuple_assign(
        &mut self,
        w: &mut W,
        stmt: &DAE::Statement,
        ctx: &Context,
        decls: &mut W,
    ) -> Result<()> {
        let DAE::Statement::STMT_TUPLE_ASSIGN { expExpLst, exp, .. } = stmt else {
            return unsupported("algStmtTupleAssign failed".into());
        };
        let exp = tuple_let_call(exp);
        if !matches!(&**exp, E::CALL { .. }) {
            return unsupported("algStmtTupleAssign failed".into());
        }
        let mut pre = W::buffer();
        let mut crefs = String::new();
        push_sep(&mut crefs, expExpLst.iter(), ", ", |s, e| {
            s.push_str(&exp_str(e)?);
            Ok(())
        })?;
        let marker = format!("({crefs}) = {}", exp_str(exp)?);
        let ret_struct = self.exp(exp, ctx, &mut pre, decls)?;
        let mut lhs = W::buffer();
        for (i, cr) in expExpLst.iter().enumerate() {
            let rhs = format!("get<{i}>({ret_struct}.data)");
            if i > 0 {
                lhs.nl();
            }
            let len = lhs.out.len();
            self.write_lhs_cref(&mut lhs, cr, &rhs, ctx, &mut pre, decls)?;
            if lhs.out.len() == len {
                lhs.begin();
            }
        }
        w.lit("// algStmtTupleAssign: preExp ");
        w.s(&marker);
        w.lit("\n");
        w.put(&pre);
        w.soft_nl();
        w.lit("// algStmtTupleAssign: writeLhsCref\n");
        w.put(&lhs);
        Ok(())
    }

    pub fn write_lhs_cref(
        &mut self,
        w: &mut W,
        e: &Ref<E>,
        rhs: &str,
        ctx: &Context,
        pre: &mut W,
        decls: &mut W,
    ) -> Result<()> {
        use BackendDAE::VarKind as K;
        match &**e {
            E::CREF { componentRef: cr, .. } if matches!(&**cr, Cr::WILD) => {}
            E::CREF { componentRef: cr, ty } if matches!(&**ty, T::T_ARRAY { .. }) => {
                let lhs = self.exp_cref(true, e, ctx, pre, decls)?;
                let var = U::cref2simvar(cr.clone(), self.sc)?;
                if matches!(var.varKind, K::JAC_VAR | K::JAC_TMP_VAR | K::SEED_VAR) {
                    assign_jac_array(w, &lhs, rhs, ty)?;
                } else {
                    w.s(&lhs);
                    w.lit(".assign(");
                    w.s(rhs);
                    w.lit(");");
                }
            }
            E::UNARY { exp: inner, .. } if matches!(&**inner, E::CREF { ty, .. } if matches!(&**ty, T::T_ARRAY { .. })) =>
            {
                let E::CREF { ty: t, .. } = &**inner else {
                    unreachable!()
                };
                let lhs = self.exp_cref(true, inner, ctx, pre, decls)?;
                if matches!(ctx, Context::SIMULATION_CONTEXT { .. }) {
                    let ts = exp_type_short(t)?;
                    w.lit("usub_");
                    w.s(&ts);
                    w.lit("_array(&");
                    w.s(rhs);
                    w.lit(");");
                    w.nl();
                    w.lit("copy_");
                    w.s(&ts);
                    w.lit("_array_data_mem(&");
                    w.s(rhs);
                    w.lit(", &");
                    w.s(&lhs);
                    w.lit(");");
                } else {
                    w.s(&lhs);
                    w.lit(" = -");
                    w.s(rhs);
                    w.lit(";");
                }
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
                if is_function_context(ctx) {
                    let lhs = self.exp_cref(true, e, ctx, pre, decls)?;
                    w.s(&lhs);
                    w.lit(" = ");
                    w.s(rhs);
                    w.lit(";");
                } else {
                    let lhs = self.context_cref(&ComponentReference::crefStripSubs(cr)?, ctx)?;
                    let mut first = true;
                    for v in varLst.iter() {
                        if !first {
                            w.nl();
                        }
                        first = false;
                        w.lit("_");
                        w.s(&lhs);
                        w.lit("P_");
                        w.s(&v.name);
                        w.lit("_ = ");
                        w.s(rhs);
                        w.lit(".");
                        w.s(&v.name);
                        w.lit("_;");
                    }
                }
            }
            E::CREF { .. } => {
                let lhs = self.exp_cref(true, e, ctx, pre, decls)?;
                w.s(&lhs);
                w.lit(" = ");
                w.s(rhs);
                w.lit(";");
            }
            E::UNARY { exp: inner, .. } if is_cref(inner) => {
                let lhs = self.exp_cref(true, inner, ctx, pre, decls)?;
                w.s(&lhs);
                w.lit(" = -");
                w.s(rhs);
                w.lit(";");
            }
            E::ARRAY { array, .. } if array.is_empty() => w.nl(),
            E::ARRAY { ty, array, .. } if matches!(&**ty, T::T_ARRAY { .. }) => {
                let T::T_ARRAY { dims, .. } = &**ty else { unreachable!() };
                let indexes = U::dimsToAllIndexes(dims.clone())?;
                let mut first = true;
                for (lhs, idx) in array.iter().zip(indexes.iter()) {
                    let l = self.exp_cref(true, lhs, ctx, pre, decls)?;
                    let mut index_str = String::new();
                    push_sep(&mut index_str, idx.iter(), ",", |s, i| {
                        push_i(s, *i);
                        Ok(())
                    })?;
                    if !first {
                        w.nl();
                    }
                    first = false;
                    w.s(&l);
                    w.lit(" = (");
                    w.s(rhs);
                    w.lit(")(");
                    w.s(&index_str);
                    w.lit(");");
                }
            }
            E::RECORD { exps, comp, .. } => {
                let mut first = true;
                for (e, c) in exps.iter().zip(comp.iter()) {
                    let l = self.exp_cref(true, e, ctx, pre, decls)?;
                    let mut compn = String::new();
                    push_cref_str(&mut compn, &ComponentReference::makeUntypedCrefIdent(c.clone()));
                    if !first {
                        w.nl();
                    }
                    first = false;
                    w.s(&l);
                    w.lit(" = ");
                    w.s(rhs);
                    w.lit(".");
                    w.s(&compn);
                    w.lit(";");
                }
            }
            E::ASUB { .. } => {
                return unsupported(format!(
                    "writeLhsCref UNHANDLED ASUB (should never be part of a lhs expression): {} = {rhs}",
                    exp_str(e)?
                ));
            }
            _ => return unsupported(format!("writeLhsCref UNHANDLED: {} = {rhs}", exp_str(e)?)),
        }
        Ok(())
    }
}

fn exp_type_from_op(op: &DAE::Operator, flag: i32) -> Result<String> {
    use DAE::Operator as O;
    Ok(match op {
        O::ADD { ty }
        | O::SUB { ty }
        | O::MUL { ty }
        | O::DIV { ty }
        | O::POW { ty, .. }
        | O::UMINUS { ty }
        | O::UMINUS_ARR { ty }
        | O::ADD_ARR { ty }
        | O::SUB_ARR { ty }
        | O::MUL_ARR { ty }
        | O::DIV_ARR { ty }
        | O::MUL_ARRAY_SCALAR { ty }
        | O::ADD_ARRAY_SCALAR { ty }
        | O::SUB_SCALAR_ARRAY { ty }
        | O::MUL_SCALAR_PRODUCT { ty }
        | O::MUL_MATRIX_PRODUCT { ty }
        | O::DIV_ARRAY_SCALAR { ty }
        | O::DIV_SCALAR_ARRAY { ty }
        | O::POW_ARRAY_SCALAR { ty, .. }
        | O::POW_SCALAR_ARRAY { ty, .. }
        | O::POW_ARR { ty, .. }
        | O::POW_ARR2 { ty, .. }
        | O::LESS { ty }
        | O::LESSEQ { ty }
        | O::GREATER { ty }
        | O::GREATEREQ { ty }
        | O::EQUAL { ty }
        | O::NEQUAL { ty } => exp_type_flag(ty, flag)?,
        O::AND { .. } | O::OR { .. } | O::NOT { .. } => (if flag == 1 { "bool" } else { "modelica_boolean" }).into(),
        _ => "expTypeFromOpFlag:ERROR".into(),
    })
}

pub(crate) fn assign_jac_array(w: &mut W, lhs: &str, rhs: &str, ty: &T) -> Result<()> {
    let T::T_ARRAY { ty: elty, dims } = ty else {
        return Ok(());
    };
    let dimstr = list_dims_flat(dims, elty)?;
    let wrapper = format!("tmp{}", System::tmpTick());
    w.lit("/*assign through wrapper array*/\nStatArrayDim");
    w.int(n_dims_flat(dims, elty));
    w.lit("<");
    w.s(&exp_type_short(elty)?);
    w.lit(", ");
    w.s(&dimstr);
    w.lit(", true> ");
    w.s(&wrapper);
    w.lit("(&");
    w.s(lhs);
    w.lit(");\nassignRowMajorData(");
    w.s(rhs);
    w.lit(".getData(), ");
    w.s(&wrapper);
    w.lit(");");
    Ok(())
}

pub(crate) fn assert_common_var(w: &mut W, cond: &str, msg: &str, ctx: &Context) {
    w.lit("if(!(");
    w.s(cond);
    w.lit("))\n{\n");
    match ctx {
        Context::FUNCTION_CONTEXT { is_parallel: true, .. } => {
            w.lit("\n");
            w.indent(2, |w| {
                w.lit("throw ModelicaSimulationError(MODEL_EQ_SYSTEM, \"Common assertion failed\");\n");
            });
            w.lit("\n");
        }
        Context::FUNCTION_CONTEXT { .. } => {
            w.lit("\n");
            w.indent(2, |w| {
                w.lit("throw ModelicaSimulationError(MODEL_EQ_SYSTEM,  ");
                w.s(msg);
                w.lit(");\n");
            });
        }
        _ => {
            w.indent(3, |w| {
                w.lit("//string error_msg = \"The following assertion has been violated %sat time %f\", initial() ? \"during initialization \" : \"\", data->localData[0]->timeValue);\nthrow ModelicaSimulationError(MODEL_EQ_SYSTEM,");
                w.s(msg);
                w.lit(");\n");
            });
        }
    }
    w.lit("}");
}

/// The call of a tuple let, let t = f() in (t[1], Real(t[2])): C++ converts
/// each output when it is assigned.
pub fn tuple_let_call(exp: &Ref<E>) -> &Ref<E> {
    match &**exp {
        E::LET { binding, body, .. } if matches!(&**body, E::TUPLE { .. }) => binding,
        _ => exp,
    }
}
