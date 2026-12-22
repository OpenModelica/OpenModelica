//! `<prefix>_init.xml`, the start values and attributes of the variables.

use super::common::*;
use metamodelica::{Ref, Result};
use openmodelica_backend_types::BackendDAE;
use openmodelica_codegen_util::SimCodeCodegenUtil as U;
use openmodelica_frontend_base::{Expression, Types};
use openmodelica_frontend_types::{ClassInf, DAE};
use openmodelica_simcode_types::SimCodeFunction::Context;
use openmodelica_simcode_types::SimCodeVar::{self, SimVar};
use openmodelica_text_writer::TextWriter;
use openmodelica_util::{Settings, Util};
use std::format;

type W = TextWriter;

pub(crate) fn push_init_val_xml(out: &mut String, e: &DAE::Exp, quotes: &str) -> Result<()> {
    use DAE::Exp as E;
    match e {
        E::ICONST { integer } => push_i(out, *integer),
        E::RCONST { real } => out.push_str(&metamodelica::realString(*real)),
        E::SCONST { string } => {
            out.push_str(quotes);
            openmodelica_text_writer::push_xml(out, string);
            out.push_str(quotes);
        }
        E::BCONST { bool } => out.push_str(if *bool { "true" } else { "false" }),
        E::ARRAY { array, .. } => push_sep(out, array.iter(), " ", |out, e| push_init_val_xml(out, e, quotes))?,
        E::REDUCTION { expr, .. } => {
            if Expression::isSimpleLiteralValue(expr, true)? {
                push_init_val_xml(out, expr, quotes)?;
            }
        }
        E::ENUM_LITERAL { index, .. } => push_i(out, *index),
        _ => {
            return unsupported(format!(
                "initial value of unknown type: {}",
                exp_str(&Ref::new(e.clone()))?
            ));
        }
    }
    Ok(())
}

/// ` name="value"` for a literal, else "".
fn attribute_string(out: &mut String, e: &Ref<DAE::Exp>, name: &str) -> Result<()> {
    use DAE::Exp as E;
    match &**e {
        E::ICONST { .. } | E::RCONST { .. } | E::SCONST { .. } | E::BCONST { .. } | E::ENUM_LITERAL { .. } => {
            out.push(' ');
            out.push_str(name);
            out.push_str("=\"");
            push_init_val_xml(out, e, "")?;
            out.push('"');
        }
        E::ARRAY { array, .. } => {
            if Expression::isSimpleLiteralValue(e, true)? {
                out.push(' ');
                out.push_str(name);
                out.push_str("=\"");
                push_sep(out, array.iter(), " ", |out, e| push_init_val_xml(out, e, "&quot;"))?;
                out.push('"');
            }
        }
        E::REDUCTION { expr, .. } => {
            if Expression::isSimpleLiteralValue(expr, true)? {
                attribute_string(out, expr, name)?;
            }
        }
        _ => {}
    }
    Ok(())
}

fn attribute_option(out: &mut String, e: &Option<Ref<DAE::Exp>>, name: &str) -> Result<()> {
    match e {
        Some(e) => attribute_string(out, e, name),
        None => Ok(()),
    }
}

fn unit_string(out: &mut String, unit: &str, name: &str) {
    if !unit.is_empty() {
        out.push(' ');
        out.push_str(name);
        out.push_str("=\"");
        openmodelica_text_writer::push_xml(out, unit);
        out.push('"');
    }
}

fn bool_str(b: bool) -> &'static str {
    if b { "true" } else { "false" }
}

impl Gen<'_> {
    pub fn model_init_xml_file(&self, complex_start: &mut W) -> Result<String> {
        let sc = &**self.sc;
        let mi = &sc.modelInfo;
        let mut vars = W::buffer();
        self.model_variables_xml(&mut vars, complex_start)?;
        let mut w = W::with_capacity(4096 + vars.out.len());
        w.lit(concat!(
            "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n",
            "<!--Generated with the modifications:  -->\n",
            "<!--Take care about array indices, they are stored in column major layout.-->\n",
            "<ModelDescription modelName=\""
        ));
        w.s(&dot_path(&mi.name));
        w.lit("\" generationTool=\"OpenModelica Compiler ");
        w.s(&Settings::getVersionNr());
        w.lit("\">\n");
        w.indent(2, |w| {
            if let Some(s) = &sc.simulationSettingsOpt {
                w.lit("<DefaultExperiment startTime=\"");
                w.real(s.startTime);
                w.lit("\" stopTime=\"");
                w.real(s.stopTime);
                w.lit("\" stepSize=\"");
                w.real(s.stepSize);
                w.lit("\" tolerance=\"");
                w.real(s.tolerance);
                w.lit("\" solver=\"");
                w.xml(&s.method);
                w.lit("\" outputFormat=\"");
                w.xml(&s.outputFormat);
                w.lit("\" variableFilter=\"");
                w.xml(&s.variableFilter);
                w.lit("\"/>");
            }
            w.soft_nl();
            w.lit("<ModelVariables>\n");
            w.indent(2, |w| {
                w.put(&vars);
                w.soft_nl();
            });
            w.lit("</ModelVariables>\n");
        });
        w.lit("</ModelDescription>");
        Ok(w.out)
    }

    fn model_variables_xml(&self, w: &mut W, complex_start: &mut W) -> Result<()> {
        let v = &self.sc.modelInfo.vars;
        let groups: [&[&metamodelica::List<Ref<SimVar>>]; 4] = [
            &[
                &v.stateVars,
                &v.derivativeVars,
                &v.algVars,
                &v.discreteAlgVars,
                &v.paramVars,
                &v.aliasVars,
            ],
            &[&v.intAlgVars, &v.intParamVars, &v.intAliasVars],
            &[&v.boolAlgVars, &v.boolParamVars, &v.boolAliasVars],
            &[&v.stringAlgVars, &v.stringParamVars, &v.stringAliasVars],
        ];
        for (i, group) in groups.iter().enumerate() {
            if i > 0 {
                w.nl();
            }
            for list in group.iter() {
                w.try_iter_empty(list.iter(), "\n", |w, var| {
                    self.scalar_variable_xml(w, var, complex_start)
                })?;
                w.soft_nl();
            }
        }
        Ok(())
    }

    fn scalar_variable_xml(&self, w: &mut W, var: &Ref<SimVar>, complex_start: &mut W) -> Result<()> {
        if let DAE::Type::T_ARRAY { .. } = &*var.type_ {
            if var.arrayCref.is_some() {
                let code = self.scalar_variable_type(var, &var.type_, complex_start)?;
                w.lit("<ArrayVariable ");
                self.scalar_variable_attribute_xml(w, var)?;
                w.lit(">\n");
                w.indent(2, |w| {
                    w.s(&code);
                    w.soft_nl();
                    w.iter(var.numArrayElement.iter(), "\n", |w, dim| {
                        w.lit("<Dimension start=\"");
                        w.s(dim);
                        w.lit("\"/>");
                    });
                    w.soft_nl();
                });
                w.lit("</ArrayVariable>");
            } else {
                self.scalar_variable_type(var, &Types::arrayElementType(&var.type_), complex_start)?;
                let mut unused = W::buffer();
                let elems = U::getScalarElements(var.clone())?;
                w.try_iter(elems.iter(), "\n", |w, e| self.scalar_variable_xml(w, e, &mut unused))?;
            }
            return Ok(());
        }
        let code = self.scalar_variable_type(var, &var.type_, complex_start)?;
        w.lit("<ScalarVariable ");
        self.scalar_variable_attribute_xml(w, var)?;
        w.lit(">\n");
        w.indent(2, |w| {
            w.s(&code);
            w.soft_nl();
        });
        w.lit("</ScalarVariable>");
        Ok(())
    }

    fn scalar_variable_attribute_xml(&self, w: &mut W, v: &Ref<SimVar>) -> Result<()> {
        use BackendDAE::VarKind as K;
        use SimCodeVar::Causality as C;
        let vr = U::getValueReference(v.clone(), self.sc, true)?;
        let alias = match &v.aliasvar {
            SimCodeVar::AliasVariable::NOALIAS => "noAlias",
            SimCodeVar::AliasVariable::ALIAS { .. } => "alias",
            SimCodeVar::AliasVariable::NEGATEDALIAS { .. } => "negatedAlias",
        };
        let causality = match &v.causality {
            Some(C::NONECAUS) => "none",
            Some(C::OUTPUT) => "output",
            Some(C::INPUT) => "input",
            Some(C::PARAMETER) => "parameter",
            Some(C::CALCULATED_PARAMETER) => "calculatedParameter",
            _ => "local",
        };
        let variability = match &v.varKind {
            K::DISCRETE => "discrete",
            K::PARAM => "parameter",
            K::CONST => "constant",
            _ => "continuous",
        };
        let name = |w: &mut W, cr: &Ref<DAE::ComponentRef>| -> Result<()> {
            let s = Util::escapeModelicaStringToXmlString(U::crefStrNoUnderscore(cr.clone())?)?;
            w.s(&s.replace('$', "_D_"));
            Ok(())
        };
        w.lit("name=\"");
        name(w, &v.name)?;
        w.lit("\" valueReference=\"");
        w.s(&vr);
        w.lit("\" ");
        if !v.comment.is_empty() {
            w.lit("description=\"");
            w.xml(&v.comment);
            w.lit("\"");
        }
        w.lit(" variability=\"");
        w.lit(variability);
        w.lit("\" causality=\"");
        w.lit(causality);
        w.lit("\" alias=\"");
        w.lit(alias);
        w.lit("\" isProtected=\"");
        w.lit(bool_str(v.isProtected));
        w.lit("\" hideResult=\"");
        if let Some(h) = v.hideResult {
            w.lit(bool_str(h));
        }
        w.lit("\" isDiscrete=\"");
        w.lit(bool_str(v.isDiscrete));
        w.lit("\" isValueChangeable=\"");
        w.lit(bool_str(v.isValueChangeable));
        w.lit("\"");
        match &v.aliasvar {
            SimCodeVar::AliasVariable::ALIAS { varName } | SimCodeVar::AliasVariable::NEGATEDALIAS { varName } => {
                w.lit(" aliasVariable=\"");
                name(w, varName)?;
                w.lit("\"");
            }
            _ => {}
        }
        Ok(())
    }

    fn scalar_variable_type(&self, v: &SimVar, ty: &Ref<DAE::Type>, complex_start: &mut W) -> Result<String> {
        use DAE::Type as T;
        let elty = Types::arrayElementType(ty);
        let (tag, kind) = match &*elty {
            T::T_INTEGER { .. } => ("Integer", "Int"),
            T::T_REAL { .. } => ("Real", "Real"),
            T::T_BOOL { .. } => ("Boolean", "Bool"),
            T::T_STRING { .. } => ("String", "String"),
            T::T_ENUMERATION { .. } => ("Integer", "Int"),
            T::T_COMPLEX {
                complexClassType: ClassInf::State::EXTERNAL_OBJ { path },
                ..
            } => {
                let mut s = String::from("<ExternalObject path=\"");
                openmodelica_text_writer::push_xml(&mut s, &dot_path(path));
                s.push_str("\" />");
                return Ok(s);
            }
            _ => {
                return unsupported(format!(
                    "ScalarVariableType: {}",
                    openmodelica_frontend_dump::TypesDump::unparseType(ty.clone())?
                ));
            }
        };
        let mut s = format!("<{tag} ");
        self.start_attribute(&mut s, v, kind, complex_start)?;
        s.push_str(" fixed=\"");
        s.push_str(bool_str(v.isFixed));
        s.push('"');
        match &*elty {
            T::T_INTEGER { .. } => {
                attribute_option(&mut s, &v.minValue, "min")?;
                attribute_option(&mut s, &v.maxValue, "max")?;
            }
            T::T_REAL { .. } => {
                s.push_str(" useNominal=\"");
                s.push_str(bool_str(v.nominalValue.is_some()));
                s.push('"');
                attribute_option(&mut s, &v.nominalValue, "nominal")?;
                attribute_option(&mut s, &v.minValue, "min")?;
                attribute_option(&mut s, &v.maxValue, "max")?;
            }
            _ => {}
        }
        unit_string(&mut s, &v.unit, "unit");
        unit_string(&mut s, &v.displayUnit, "displayUnit");
        s.push_str(" />");
        Ok(s)
    }

    /// A literal start value, or the code that sets it in `complex_start`.
    fn start_attribute(&self, out: &mut String, v: &SimVar, kind: &str, complex_start: &mut W) -> Result<()> {
        let Some(e) = &v.initialValue else {
            return Ok(());
        };
        let len = out.len();
        attribute_string(out, e, "start")?;
        if out.len() > len || !matches!(v.aliasvar, SimCodeVar::AliasVariable::NOALIAS) {
            return Ok(());
        }
        let mut g = self.with_buffers("");
        let mut pre = W::buffer();
        let mut decls = W::buffer();
        let mut cref = String::new();
        g.push_cref1(&mut cref, &v.name, &Context::OTHER_CONTEXT)?;
        let exp = g.exp(e, &Context::OTHER_CONTEXT, &mut pre, &mut decls)?;
        complex_start.put(&decls);
        complex_start.put(&pre);
        complex_start.lit("SystemDefaultImplementation::set");
        complex_start.lit(kind);
        complex_start.lit("StartValue(");
        complex_start.s(&cref);
        complex_start.lit(",");
        complex_start.s(&exp);
        complex_start.lit(");");
        complex_start.nl();
        Ok(())
    }
}
