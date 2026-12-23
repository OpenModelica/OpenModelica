//! The model variables in the main model files and the layout of
//! resizable arrays.

use super::common::*;
use arcstr::ArcStr;
use metamodelica::{List, Ref, Result};
use openmodelica_backend_types::BackendDAE;
use openmodelica_codegen_util::SimCodeCodegenUtil as U;
use openmodelica_frontend_types::{ClassInf, DAE};
use openmodelica_simcode_types::SimCodeVar::SimVar;
use openmodelica_text_writer::{TextWriter, wr};
use openmodelica_util::Util;
use openmodelica_util_datatypes_basic::List as L;

type W = TextWriter;
type Cr = DAE::ComponentRef;

pub(crate) fn variable_type(t: &DAE::Type) -> &'static str {
    use DAE::Type as T;
    match t {
        T::T_REAL { .. } => "double",
        T::T_STRING { .. } => "string",
        T::T_INTEGER { .. } | T::T_ENUMERATION { .. } => "int",
        T::T_BOOL { .. } => "bool",
        T::T_COMPLEX {
            complexClassType: ClassInf::State::EXTERNAL_OBJ { .. },
            ..
        } => "void*",
        _ => "",
    }
}

pub(crate) fn array_num_elements(mut cr: &Cr, array: &List<ArcStr>) -> Result<String> {
    loop {
        match cr {
            Cr::CREF_IDENT {
                ident, subscriptLst, ..
            } => {
                if subscriptLst.is_empty() {
                    return Ok(format!("{ident}_NO_SUBS/*hier1*/"));
                }
                let last = L::lastN(array.clone(), subscriptLst.len())?;
                return Ok(last.iter().map(|s| s.as_str()).collect::<Vec<_>>().join(","));
            }
            Cr::CREF_QUAL { componentRef, .. } => cr = componentRef,
            _ => return Ok("CREF_NOT_IDENT_OR_QUAL".into()),
        }
    }
}

fn dim_exp(g: &Gen, e: &Ref<DAE::Exp>) -> Result<String> {
    use DAE::Exp as E;
    use DAE::Operator as O;
    Ok(match &**e {
        E::ICONST { integer } => istr(*integer),
        E::CREF { componentRef, .. } => g.cref(componentRef),
        E::BINARY { exp1, operator, exp2 } => {
            let op = match operator {
                O::ADD { .. } => "+",
                O::SUB { .. } => "-",
                O::MUL { .. } => "*",
                O::DIV { .. } => "/",
                _ => return unsupported(format!("the dimension {} of a resizable array", exp_str(e)?)),
            };
            format!("({} {op} {})", dim_exp(g, exp1)?, dim_exp(g, exp2)?)
        }
        E::UNARY { operator, exp } if matches!(operator, O::UMINUS { .. }) => format!("(-{})", dim_exp(g, exp)?),
        E::CAST { exp, .. } => dim_exp(g, exp)?,
        _ => return unsupported(format!("the dimension {} of a resizable array", exp_str(e)?)),
    })
}

fn dim_size(g: &Gen, d: &DAE::Dimension) -> Result<String> {
    use DAE::Dimension as D;
    Ok(match d {
        D::DIM_INTEGER { integer } => istr(*integer),
        D::DIM_BOOLEAN => "2".into(),
        D::DIM_ENUM { size, .. } => istr(*size),
        D::DIM_EXP { exp } => format!("(size_t){}", dim_exp(g, exp)?),
        D::DIM_UNKNOWN => return unsupported("an unknown dimension of a resizable array".to_string()),
    })
}

fn dim_sizes(g: &Gen, v: &Ref<SimVar>, sep: &str) -> Result<String> {
    let mut parts = Vec::new();
    for d in U::simVarDims(v).iter() {
        parts.push(dim_size(g, d)?);
    }
    Ok(parts.join(sep))
}

const SECTIONS: [(&str, &str, &str, bool); 15] = [
    ("StateVars", "initStateVars", "Real", true),
    ("DerivativeVars", "initDerivativeVars", "Real", true),
    ("AlgVars", "initAlgVars", "Real", true),
    ("DiscreteAlgVars", "initDiscreteAlgVars", "Real", true),
    ("IntAlgVars", "initIntAlgVars", "Int", false),
    ("BoolAlgVars", "initBoolAlgVars", "Bool", false),
    ("StringAlgVars", "initStringAlgVars", "String", false),
    ("ParameterRealVars", "initParameterRealVars", "Real", false),
    ("ParameterIntVars", "initParameterIntVars", "Int", false),
    ("ParameterBoolVars", "initParameterBoolVars", "Bool", false),
    ("ParameterStringVars", "initParameterStringVars", "String", false),
    ("AliasRealVars", "initAliasRealVars", "Real", false),
    ("AliasIntVars", "initAliasIntVars", "Int", false),
    ("AliasBoolVars", "initAliasBoolVars", "Bool", false),
    ("AliasStringVars", "initAliasStringVars", "String", false),
];

impl Gen<'_> {
    fn undefined_index(&self, ty: &str) -> ArcStr {
        let [real, int, boolean, string, _] = self.var_counts();
        let n = match ty {
            "Real" => real,
            "Int" => int,
            "Bool" => boolean,
            _ => string,
        };
        ArcStr::from(format!("{n} - 1"))
    }

    /// Adds to the constructor initializers `ctor` and the declarations.
    pub(crate) fn member_variable_initialize(&mut self, ctor: &mut W) -> Result<W> {
        let sc = self.sc;
        let vars = &sc.modelInfo.vars;
        let lists = [
            &vars.stateVars,
            &vars.derivativeVars,
            &vars.algVars,
            &vars.discreteAlgVars,
            &vars.intAlgVars,
            &vars.boolAlgVars,
            &vars.stringAlgVars,
            &vars.paramVars,
            &vars.intParamVars,
            &vars.boolParamVars,
            &vars.stringParamVars,
            &vars.aliasVars,
            &vars.intAliasVars,
            &vars.boolAliasVars,
            &vars.stringAliasVars,
        ];
        let class = self.class_name().to_string();
        let der_shift = if U::hasResizableVars(&sc.modelInfo) {
            "_derShift + "
        } else {
            ""
        };
        let debug = super::model::flag(&openmodelica_util::Flags::GEN_DEBUG_SYMBOLS)?;
        let mut w = W::buffer();
        let mut decl = std::mem::replace(&mut self.decl, W::buffer());
        for (k, ((comment, func, ty, blank), list)) in SECTIONS.iter().zip(lists).enumerate() {
            if k > 0 {
                w.lit("}\n\n");
            }
            wr!(&mut w; "//", *comment, "\n");
            let undef = self.undefined_index(ty);
            let mut calls = W::buffer();
            let parts: Vec<Ref<SimVar>> = list.iter().cloned().collect();
            w.try_iter(parts.chunks(100).enumerate(), "\n", |w, (i, part)| {
                calls.indent(2, |c| {
                    wr!(c; *func, "_", i, "();");
                    c.nl();
                });
                wr!(&mut decl; "void ", *func, "_", i, "();");
                decl.nl();
                wr!(w; "void ", class, "::", *func, "_", i, "()\n{\n");
                w.indent(2, |w| -> Result<()> {
                    w.try_iter(part.iter(), "\n", |w, v| {
                        self.member_variable_initialize2(w, v, &undef, debug, ty, ctor, der_shift)
                    })?;
                    w.soft_nl();
                    Ok(())
                })?;
                w.lit("}");
                Ok(())
            })?;
            w.soft_nl();
            if *blank {
                w.nl();
            }
            wr!(&mut w; "void ", class, "::", *func, "()\n{\n");
            w.indent(2, |w| {
                w.put(&calls);
                w.soft_nl();
            });
        }
        w.lit("}");
        self.decl = decl;
        Ok(w)
    }

    #[allow(clippy::too_many_arguments)]
    fn member_variable_initialize2(
        &self,
        w: &mut W,
        v: &Ref<SimVar>,
        undef: &ArcStr,
        debug: bool,
        ty: &str,
        ctor: &mut W,
        der_shift: &str,
    ) -> Result<()> {
        let sc = self.sc;
        let mapping = &sc.varToArrayIndexMapping;
        let head = || U::getVarIndexHeadByMapping(mapping, v.name.clone(), true, undef.clone());
        if v.numArrayElement.is_empty() && v.arrayCref.is_none() {
            if matches!(&*v.name, Cr::CREF_IDENT { subscriptLst, .. } if !subscriptLst.is_empty()) {
                return Ok(());
            }
            if debug {
                let index = head()?;
                wr!(ctor; ",", self.cref(&v.name), "(getSimVars()->init", ty, "Var(", index, "))");
                ctor.nl();
            }
            return Ok(());
        }
        if let DAE::Type::T_ARRAY { .. } = &*v.type_ {
            let (name, _) = self.arraycref2(&v.name);
            if openmodelica_simcode_util::SimCodeUtilShared::isResizableSimVar(v)? {
                wr!(w; name, ".init(&_pointerTo", ty, "Vars[_off", name, "], {", dim_sizes(self, v, ", ")?, "});");
            } else {
                let index = head()?;
                let shift = if matches!(v.varKind, BackendDAE::VarKind::STATE_DER) {
                    der_shift
                } else {
                    ""
                };
                wr!(w; name, ".init(&_pointerTo", ty, "Vars[", shift, index, "]);");
            }
            return Ok(());
        }
        let (name, dims) = self.arraycref2(&v.name);
        if v.arrayCref.is_some() && matches!(&*v.name, Cr::CREF_IDENT { .. } | Cr::CREF_QUAL { .. }) {
            let type_string = variable_type(&v.type_);
            let num_elem = array_num_elements(&v.name, &v.numArrayElement)?;
            if dims == Some(0) {
                if debug {
                    wr!(ctor; ",", name, "(getSimVars()->init", ty, "Var(", head()?, "))");
                }
                return Ok(());
            }
            let size = Util::mulStringDelimit2Int(ArcStr::from(num_elem), arcstr::literal!(","))?;
            if U::isVarIndexListConsecutive(mapping, v.name.clone())? {
                wr!(w; name, ".init(&_pointerTo", ty, "Vars[", head()?, "]);");
            } else {
                let indices = U::getVarIndexListByMapping(mapping, v.name.clone(), true, undef.clone())?;
                let indices: Vec<&str> = indices.iter().map(|s| s.as_str()).collect();
                let dims = dims.map(|d| d.to_string()).unwrap_or_default();
                wr!(w; type_string, "* ", name, "_ref_data[", size, "];\ngetSimVars()->init", ty, "AliasArray(LIST_OF ", indices.join(" LIST_SEP "),
                    " LIST_END, ", name, "_ref_data);\n", name, " = RefArrayDim", dims, "<", type_string, ", ",
                    array_num_elements(&v.name, &v.numArrayElement)?, ">(", name, "_ref_data);");
            }
            return Ok(());
        }
        if !v.numArrayElement.is_empty() && dims == Some(0) && debug {
            wr!(ctor; ",", name, "(getSimVars()->init", ty, "Var(", head()?, "))");
        }
        Ok(())
    }

    pub(crate) fn resize_variables_function(&self, w: &mut W) -> Result<()> {
        let mi = &self.sc.modelInfo;
        let vars = &mi.vars;
        let class = self.class_name();
        let fixed_real = U::resizableFixedSize(mi, 1)?;
        let fixed_states = openmodelica_simcode_util::SimCodeUtilShared::resizableFixedStates(mi)?;
        let fixed_der_start = fixed_real + mi.varInfo.numStateVars;
        let cat =
            |ls: &[&List<Ref<SimVar>>]| -> Vec<Ref<SimVar>> { ls.iter().flat_map(|l| l.iter().cloned()).collect() };
        wr!(w; "void ", class, "::resizeVariables()\n{\n  size_t off;\n  // states, the resizable ones after those with fixed sizes\n");
        w.indent(2, |w| -> Result<()> {
            wr!(w; "off = ", fixed_real, " + ", fixed_states, ";\n");
            self.resizable_offsets(w, vars.stateVars.iter())?;
            w.soft_nl();
            wr!(w; "size_t dimZ = off - ", fixed_real, ";\n_derShift = (int)dimZ - ", mi.varInfo.numStateVars,
                ";\n// derivatives in the same order\noff = ", fixed_real, " + dimZ + ", fixed_states, ";\n");
            self.resizable_offsets(w, vars.derivativeVars.iter())?;
            w.soft_nl();
            wr!(w; "// other resizable arrays\noff = ", fixed_real, " + 2 * dimZ;\n");
            self.resizable_offsets(w, cat(&[&vars.algVars, &vars.discreteAlgVars, &vars.paramVars, &vars.constVars]).iter())?;
            w.soft_nl();
            wr!(w; "size_t dimReal = off;\noff = ", U::resizableFixedSize(mi, 2)?, ";\n");
            self.resizable_offsets(w, cat(&[&vars.intAlgVars, &vars.intParamVars, &vars.intConstVars]).iter())?;
            w.soft_nl();
            wr!(w; "size_t dimInt = off;\noff = ", U::resizableFixedSize(mi, 3)?, ";\n");
            self.resizable_offsets(w, cat(&[&vars.boolAlgVars, &vars.boolParamVars, &vars.boolConstVars]).iter())?;
            w.soft_nl();
            wr!(w; "size_t dimBool = off;\noff = ", U::resizableFixedSize(mi, 4)?, ";\n");
            self.resizable_offsets(w, cat(&[&vars.stringAlgVars, &vars.stringParamVars, &vars.stringConstVars]).iter())?;
            w.soft_nl();
            wr!(w; "size_t dimString = off;\n\ngetSimVars()->resize(dimReal, dimInt, dimBool, dimString, dimReal + dimInt + dimBool, dimZ, ",
                fixed_real, concat!(
                    ");\n",
                    "_pointerToRealVars = getSimVars()->getRealVarsVector();\n",
                    "_pointerToIntVars = getSimVars()->getIntVarsVector();\n",
                    "_pointerToBoolVars = getSimVars()->getBoolVarsVector();\n",
                    "_pointerToStringVars = getSimVars()->getStringVarsVector();\n",
                    "__z = getSimVars()->getStateVector();\n",
                    "__zDot = getSimVars()->getDerStateVector();\n",
                    "_dimContinuousStates = (int)dimZ;\n",
                    "_dimRHS = (int)dimZ;\n",
                    "_dimReal = (int)dimReal;\n",
                    "_dimInteger = (int)dimInt;\n",
                    "_dimBoolean = (int)dimBool;\n",
                    "_dimString = (int)dimString;\n",
                    "// the start values are stored by address\n",
                    "clearStartValues();\n",
                    "\n",
                    "initStateVars();\n",
                    "initDerivativeVars();\n",
                    "initAlgVars();\n",
                    "initDiscreteAlgVars();\n",
                    "initIntAlgVars();\n",
                    "initBoolAlgVars();\n",
                    "initStringAlgVars();\n",
                    "initParameterRealVars();\n",
                    "initParameterIntVars();\n",
                    "initParameterBoolVars();\n",
                    "initParameterStringVars();\n",
                    "initAliasRealVars();\n",
                    "initAliasIntVars();\n",
                    "initAliasBoolVars();\n",
                    "initAliasStringVars();\n"
                ));
            Ok(())
        })?;
        wr!(w; "}\n\nbool ", class,
            "::getVariableLayout(char type, int ref, int& pos, std::vector<int>& dims) const\n{\n  switch (type)\n  {\n    case 'r':\n      switch (ref)\n      {\n");
        let cases = |w: &mut W, ls: Vec<Ref<SimVar>>| -> Result<()> {
            w.indent(8, |w| -> Result<()> {
                self.resizable_layout_cases(w, ls.iter())?;
                w.soft_nl();
                Ok(())
            })
        };
        cases(
            w,
            cat(&[
                &vars.stateVars,
                &vars.derivativeVars,
                &vars.algVars,
                &vars.discreteAlgVars,
                &vars.paramVars,
                &vars.constVars,
            ]),
        )?;
        w.lit("      }\n      // derivatives with fixed sizes move with the number of states, their sizes are those of the init xml\n");
        w.indent(6, |w| {
            wr!(w; "if (ref >= ", fixed_der_start, " && ref < ", fixed_der_start, " + ", fixed_states,
                ")\n{\n  pos = ref + _derShift;\n  return true;\n}\nreturn false;\n");
        });
        w.lit("    case 'i':\n      switch (ref)\n      {\n");
        cases(w, cat(&[&vars.intAlgVars, &vars.intParamVars, &vars.intConstVars]))?;
        w.lit("      }\n      return false;\n    case 'b':\n      switch (ref)\n      {\n");
        cases(w, cat(&[&vars.boolAlgVars, &vars.boolParamVars, &vars.boolConstVars]))?;
        w.lit("      }\n      return false;\n    case 's':\n      switch (ref)\n      {\n");
        cases(
            w,
            cat(&[&vars.stringAlgVars, &vars.stringParamVars, &vars.stringConstVars]),
        )?;
        w.lit("      }\n      return false;\n  }\n  return false;\n}");
        Ok(())
    }

    fn resizable_offsets<'v>(&self, w: &mut W, vars: impl Iterator<Item = &'v Ref<SimVar>>) -> Result<()> {
        w.try_iter(vars, "\n", |w, v| {
            if openmodelica_simcode_util::SimCodeUtilShared::isResizableSimVar(v)? {
                let (name, _) = self.arraycref2(&v.name);
                wr!(w; "_off", name, " = off; off += (", dim_sizes(self, v, " * ")?, ");");
            }
            Ok(())
        })
    }

    fn resizable_layout_cases<'v>(&self, w: &mut W, vars: impl Iterator<Item = &'v Ref<SimVar>>) -> Result<()> {
        let mapping = &self.sc.varToArrayIndexMapping;
        w.try_iter(vars, "\n", |w, v| {
            if openmodelica_simcode_util::SimCodeUtilShared::isResizableSimVar(v)? {
                let (name, _) = self.arraycref2(&v.name);
                let index = U::getVarIndexHeadByMapping(mapping, v.name.clone(), true, arcstr::literal!("-1"))?;
                wr!(w; "case ", index, ": { pos = (int)_off", name, "; std::vector<size_t> d = ", name,
                    ".getDims(); dims.assign(d.begin(), d.end()); return true; }");
            }
            Ok(())
        })
    }
}

const DEFINE_SECTIONS: [(&str, &str); 16] = [
    ("state vars", "Real"),
    ("derivative vars", "Real"),
    ("real algvars", "Real"),
    ("discrete algvars", "Real"),
    ("int algvars", "Int"),
    ("bool algvars", "Bool"),
    ("string algvars", "String"),
    ("parameter real vars", "Real"),
    ("parameter int vars", "Int"),
    ("parameter bool vars", "Bool"),
    ("string parameter variables", "String"),
    ("alias real vars", "Real"),
    ("alias int vars", "Int"),
    ("alias bool vars", "Bool"),
    ("string alias variables", "String"),
    ("external variables", "Real"),
];

impl Gen<'_> {
    pub(crate) fn member_variable_define(&self) -> Result<String> {
        let sc = self.sc;
        let vars = &sc.modelInfo.vars;
        let lists = [
            &vars.stateVars,
            &vars.derivativeVars,
            &vars.algVars,
            &vars.discreteAlgVars,
            &vars.intAlgVars,
            &vars.boolAlgVars,
            &vars.stringAlgVars,
            &vars.paramVars,
            &vars.intParamVars,
            &vars.boolParamVars,
            &vars.stringParamVars,
            &vars.aliasVars,
            &vars.intAliasVars,
            &vars.boolAliasVars,
            &vars.stringAliasVars,
            &vars.extObjVars,
        ];
        let der_shift = if U::hasResizableVars(&sc.modelInfo) {
            "_derShift + "
        } else {
            ""
        };
        let debug = super::model::flag(&openmodelica_util::Flags::GEN_DEBUG_SYMBOLS)?;
        let mut w = W::with_capacity(1 << 14);
        for (k, ((comment, ty), list)) in DEFINE_SECTIONS.iter().zip(lists).enumerate() {
            if k > 0 {
                w.soft_nl();
            }
            wr!(&mut w; "/*", *comment, "*/\n");
            let undef = self.undefined_index(ty);
            let by_ref = k < 15;
            w.try_iter(list.iter(), "\n", |w, v| {
                self.member_variable_define2(w, v, &undef, debug, ty, by_ref, der_shift)
            })?;
        }
        Ok(w.into_string())
    }

    #[allow(clippy::too_many_arguments)]
    fn member_variable_define2(
        &self,
        w: &mut W,
        v: &Ref<SimVar>,
        undef: &ArcStr,
        debug: bool,
        ty: &str,
        by_ref: bool,
        der_shift: &str,
    ) -> Result<()> {
        let mapping = &self.sc.varToArrayIndexMapping;
        let head = || U::getVarIndexHeadByMapping(mapping, v.name.clone(), true, undef.clone());
        let amp = if by_ref { "&" } else { "" };
        if v.numArrayElement.is_empty() && v.arrayCref.is_none() {
            if matches!(&*v.name, Cr::CREF_IDENT { subscriptLst, .. } if !subscriptLst.is_empty()) {
                return Ok(());
            }
            let name = self.cref(&v.name);
            if debug {
                wr!(w; variable_type(&v.type_), amp, " ", name, ";");
            } else if by_ref {
                let index = head()?;
                let shift = if matches!(v.varKind, BackendDAE::VarKind::STATE_DER) {
                    der_shift
                } else {
                    ""
                };
                wr!(w; "#define ", name, " _pointerTo", ty, "Vars[", shift, index, "]");
            } else {
                wr!(w; variable_type(&v.type_), " ", name, ";");
            }
            return Ok(());
        }
        if let DAE::Type::T_ARRAY { .. } = &*v.type_ {
            let (name, _) = self.arraycref2(&v.name);
            let type_string = exp_type_short(&v.type_)?;
            let n = v.numArrayElement.len();
            if by_ref && openmodelica_simcode_util::SimCodeUtilShared::isResizableSimVar(v)? {
                let index = head()?;
                wr!(w; "RefDynArray<", type_string, ", ", n, "> ", name, ";\nsize_t _off", name, " = ", index, ";");
            } else {
                let dims: Vec<&str> = v.numArrayElement.iter().map(|s| s.as_str()).collect();
                wr!(w; "StatArrayDim", n, "<", type_string, ", ", dims.join(","), ", ", if by_ref { "true" } else { "false" }, "> ", name, ";");
            }
            return Ok(());
        }
        let (name, dims) = self.arraycref2(&v.name);
        let type_string = variable_type(&v.type_);
        if v.arrayCref.is_some() && matches!(&*v.name, Cr::CREF_IDENT { .. } | Cr::CREF_QUAL { .. }) {
            let extent = array_num_elements(&v.name, &v.numArrayElement)?;
            if dims == Some(0) {
                if debug {
                    wr!(w; type_string, amp, " ", name, ";");
                } else if by_ref {
                    wr!(w; "#define ", name, " _pointerTo", ty, "Vars[", head()?, "]");
                } else {
                    wr!(w; type_string, " ", name, ";");
                }
                return Ok(());
            }
            let dims = dims.map(|d| d.to_string()).unwrap_or_default();
            if U::isVarIndexListConsecutive(mapping, v.name.clone())? {
                wr!(w; "StatArrayDim", dims, "<", type_string, ", ", extent, ", ", if by_ref { "true" } else { "false" }, "> ", name, ";");
            } else {
                wr!(w; "RefArrayDim", dims, "<", type_string, ", ", extent, "> ", name, ";");
            }
            return Ok(());
        }
        if !v.numArrayElement.is_empty() && dims == Some(0) {
            if debug {
                wr!(w; type_string, amp, " ", name, ";");
            } else if by_ref {
                wr!(w; "#define ", name, " _pointerTo", ty, "Vars[", head()?, "]");
            } else {
                wr!(w; type_string, " ", name, ";");
            }
        }
        Ok(())
    }
}
