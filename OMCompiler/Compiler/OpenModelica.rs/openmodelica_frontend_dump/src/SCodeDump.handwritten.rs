// mmtorust-replaces: programStr equationStr printModStr printCommentStr printAnnotationStr
// mmtorust-replaces: restrictionStringPP unparseElementStr
// mmtorust-exports: write_modifier
//
// Prints SCode as Modelica source with the Absyn writer of Dump.handwritten.rs.

use super::*;
use crate::Dump::{AbsynWriter as W, Sep};
use arcstr::ArcStr;
use metamodelica::{List, Ref, Result, realString};
use openmodelica_ast::Absyn;
use openmodelica_frontend_types::SCode;
use openmodelica_util::{Config, Flags, System};

pub fn programStr(program: List<Ref<SCode::Element>>, options: SCodeDumpOptions) -> Result<ArcStr> {
    let o = O::new(&options)?;
    let mut w = writer()?;
    w.sc_elements(&program, false, &o)?;
    Ok(w.out.into())
}

pub fn equationStr(eq: Ref<SCode::Equation>, options: SCodeDumpOptions) -> Result<ArcStr> {
    let o = O::new(&options)?;
    let mut w = writer()?;
    w.sc_equation(&eq, &o)?;
    Ok(w.out.into())
}

pub fn printModStr(m: Ref<SCode::Mod>, options: SCodeDumpOptions) -> Result<ArcStr> {
    let o = O::new(&options)?;
    let mut w = writer()?;
    w.sc_modifier(&m, &o)?;
    Ok(w.out.into())
}

pub fn printCommentStr(cmt: Ref<SCode::Comment>, options: SCodeDumpOptions) -> Result<ArcStr> {
    let o = O::new(&options)?;
    let mut w = writer()?;
    w.sc_comment_str(&cmt.comment, &o);
    Ok(w.out.into())
}

pub fn printAnnotationStr(cmt: Ref<SCode::Comment>, options: SCodeDumpOptions) -> Result<ArcStr> {
    let o = O::new(&options)?;
    let mut w = writer()?;
    w.sc_annotation_opt(&cmt.annotation_, &o)?;
    Ok(w.out.into())
}

pub fn restrictionStringPP(restriction: SCode::Restriction) -> Result<ArcStr> {
    let mut w = W::new(false);
    w.sc_restriction(&restriction);
    Ok(w.out.into())
}

pub fn unparseElementStr(el: Ref<SCode::Element>, options: SCodeDumpOptions) -> Result<ArcStr> {
    let o = O::new(&options)?;
    let mut w = writer()?;
    w.sc_element(&el, "", &o)?;
    Ok(w.out.into())
}

/// Appends a modifier with the default options to `out`, whose lines are
/// indented by `aind`; `start` tells if `out` is at the start of a line.
pub fn write_modifier(
    out: &mut String,
    aind: usize,
    start: &mut bool,
    modelica_output: bool,
    m: &SCode::Mod,
) -> Result<()> {
    let o = O::new(&defaultOptions)?;
    let mut w = W::new(modelica_output);
    w.out = std::mem::take(out);
    w.aind = aind;
    w.start = *start;
    w.buf = w.out.len();
    let r = w.sc_modifier(m, &o);
    *out = w.out;
    *start = w.start;
    r
}

fn writer() -> Result<W> {
    Ok(W::new(Flags::getConfigBool(Flags::MODELICA_OUTPUT.clone())?))
}

struct O<'a> {
    opt: &'a SCodeDumpOptions,
    show_annotations: bool,
}

impl<'a> O<'a> {
    fn new(opt: &'a SCodeDumpOptions) -> Result<O<'a>> {
        Ok(O {
            opt,
            show_annotations: Config::showAnnotations()?,
        })
    }
}

type R = Result<()>;

/// Annotations left out unless --showAnnotations is given.
fn is_hidden_annotation(name: &str) -> bool {
    matches!(
        name,
        "choices"
            | "Documentation"
            | "Dialog"
            | "Diagram"
            | "Icon"
            | "Line"
            | "Placement"
            | "preferredView"
            | "conversion"
            | "defaultComponentName"
            | "revisionId"
            | "uses"
    )
}

fn keep(el: &SCode::Element, o: &SCodeDumpOptions) -> bool {
    use SCode::Element as E;
    let protected = matches!(visibility(el), SCode::Visibility::PROTECTED);
    match el {
        E::IMPORT { .. } => !(protected && o.stripProtectedImports),
        E::CLASS { restriction, .. } => {
            !(protected && o.stripProtectedClasses
                || o.stripMetaRecords && matches!(restriction, SCode::Restriction::R_METARECORD { moved: true, .. }))
        }
        E::COMPONENT { .. } => !(protected && o.stripProtectedComponents),
        _ => true,
    }
}

fn visibility(el: &SCode::Element) -> &SCode::Visibility {
    use SCode::Element as E;
    match el {
        E::IMPORT { visibility, .. } | E::EXTENDS { visibility, .. } | E::DEFINEUNIT { visibility, .. } => visibility,
        E::CLASS { prefixes, .. } | E::COMPONENT { prefixes, .. } => &prefixes.visibility,
    }
}

/// Classes with a body are separated from other elements by a blank line.
fn blank_around(el: &SCode::Element) -> bool {
    let SCode::Element::CLASS { classDef, .. } = el else {
        return false;
    };
    let mut cdef = classDef;
    loop {
        match &**cdef {
            SCode::ClassDef::CLASS_EXTENDS { composition, .. } => cdef = composition,
            SCode::ClassDef::PARTS { .. } => return true,
            _ => return false,
        }
    }
}

fn is_assertion_level_error(e: &Absyn::Exp) -> bool {
    use Absyn::ComponentRef as C;
    let Absyn::Exp::CREF { componentRef } = e else {
        return false;
    };
    let cref = match &**componentRef {
        C::CREF_FULLYQUALIFIED { componentRef } => componentRef,
        _ => componentRef,
    };
    matches!(&**cref, C::CREF_QUAL { name, componentRef, .. }
        if name == "AssertionLevel" && matches!(&**componentRef, C::CREF_IDENT { name, .. } if name == "error"))
}

impl W {
    // ── elements ────────────────────────────────────────────────────────────

    fn sc_elements(&mut self, elements: &List<Ref<SCode::Element>>, indent: bool, o: &O) -> R {
        let n = elements.into_iter().filter(|e| keep(e, o.opt)).count();
        let (mut prev_blank, mut public) = (false, true);
        for (i, el) in elements.into_iter().filter(|e| keep(e, o.opt)).enumerate() {
            let blank = blank_around(el);
            if i > 0 && !prev_blank && blank {
                self.nl();
            }
            let protected = matches!(visibility(el), SCode::Visibility::PROTECTED);
            if protected == public {
                self.line(if protected { "protected\n" } else { "public\n" });
                public = !public;
            }
            prev_blank = blank && i + 1 < n;
            let body = |w: &mut W| {
                w.sc_element(el, "", o)?;
                w.text(";");
                if prev_blank {
                    w.nl();
                }
                w.nl();
                Ok(())
            };
            if indent {
                self.indent(2, body)?;
            } else {
                body(self)?;
            }
        }
        Ok(())
    }

    fn sc_element(&mut self, el: &SCode::Element, each: &str, o: &O) -> R {
        use SCode::Element as E;
        match el {
            E::IMPORT { imp, visibility, .. } => {
                let protected = matches!(visibility, SCode::Visibility::PROTECTED);
                if protected && o.opt.stripProtectedImports {
                    return Ok(());
                }
                self.sc_visibility(visibility);
                self.text("import ");
                self.import(imp);
            }
            E::EXTENDS {
                baseClassPath,
                visibility,
                modifications,
                ann,
                ..
            } => {
                self.sc_visibility(visibility);
                self.text("extends ");
                self.path(baseClassPath);
                self.sc_modifier(modifications, o)?;
                self.sc_annotation_opt(ann, o)?;
            }
            E::CLASS { .. } => self.sc_class(el, each, o)?,
            E::COMPONENT {
                name,
                prefixes,
                attributes,
                typeSpec,
                modifications,
                comment,
                condition,
                ..
            } => {
                self.sc_prefixes(prefixes, each);
                self.sc_attributes(attributes);
                self.typespec(typeSpec)?;
                self.text(" ");
                self.s(name);
                self.subs(&attributes.arrayDims)?;
                if !(o.opt.stripOutputBindings && matches!(attributes.direction, Absyn::Direction::OUTPUT)) {
                    self.sc_modifier(modifications, o)?;
                }
                self.condition(condition)?;
                self.sc_constrain_class(prefixes, o)?;
                self.sc_comment(comment, o)?;
            }
            E::DEFINEUNIT { name, exp, weight, .. } => {
                self.text("defineunit ");
                self.s(name);
                if exp.is_some() || weight.is_some() {
                    self.text("(");
                    if let Some(e) = exp {
                        self.text("exp = \"");
                        self.s(e);
                        self.text("\"");
                    }
                    if let Some(wt) = weight {
                        if exp.is_some() {
                            self.text(", ");
                        }
                        self.text("weight = ");
                        self.s(&realString(*wt));
                    }
                    self.text(")");
                }
            }
        }
        Ok(())
    }

    fn sc_visibility(&mut self, v: &SCode::Visibility) {
        if matches!(v, SCode::Visibility::PROTECTED) {
            self.text("protected ");
        }
    }

    /// After the class header, the lines that string literals continue on
    /// are indented like the class.
    fn sc_class(&mut self, el: &SCode::Element, each: &str, o: &O) -> R {
        let SCode::Element::CLASS {
            name,
            prefixes,
            encapsulatedPrefix,
            partialPrefix,
            restriction,
            classDef,
            cmt,
            ..
        } = el
        else {
            return Ok(());
        };
        self.sc_prefixes(prefixes, each);
        if matches!(encapsulatedPrefix, SCode::Encapsulated::ENCAPSULATED) {
            self.text("encapsulated ");
        }
        if matches!(partialPrefix, SCode::Partial::PARTIAL) {
            self.text("partial ");
        }
        self.sc_restriction(restriction);
        self.text(" ");
        use SCode::ClassDef as C;
        match &**classDef {
            C::CLASS_EXTENDS { modifications, .. } => {
                self.text("extends ");
                self.s(name);
                self.sc_modifier(modifications, o)?;
                self.sc_comment_str(&cmt.comment, o);
            }
            C::PARTS { .. } => {
                self.s(name);
                if let SCode::Restriction::R_UNIONTYPE { typeVars } = restriction
                    && !typeVars.is_empty()
                {
                    self.text("<");
                    self.iter(typeVars, Sep::Str(","), |w, tv, _| {
                        w.s(tv);
                        Ok(())
                    })?;
                    self.text(">");
                }
                self.sc_comment_str(&cmt.comment, o);
            }
            _ => self.s(name),
        }
        let abs_base = self.abs_base;
        self.abs_base = self.aind;
        let r = self.sc_class_footer(name, prefixes, classDef, cmt, o);
        self.abs_base = abs_base;
        r
    }

    fn sc_class_footer(
        &mut self,
        name: &str,
        prefixes: &SCode::Prefixes,
        cdef: &SCode::ClassDef,
        cmt: &SCode::Comment,
        o: &O,
    ) -> R {
        use SCode::ClassDef as C;
        match cdef {
            C::DERIVED { .. } | C::ENUMERATION { .. } => {
                self.sc_class_def(cdef, o)?;
                self.sc_comment_str(&cmt.comment, o);
                self.sc_annotation_opt(&cmt.annotation_, o)?;
                self.sc_constrain_class(prefixes, o)
            }
            C::PDER { .. } => self.sc_class_def(cdef, o),
            _ => {
                let snap = self.snap();
                self.nl();
                let mark = self.out.len();
                self.sc_class_def(cdef, o)?;
                if self.out.len() == mark {
                    self.restore(snap);
                    if self.sc_annotation_opt(&cmt.annotation_, o)? {
                        self.text(";");
                    }
                    self.text(" end ");
                } else {
                    self.soft_nl();
                    let snap = self.snap();
                    self.text(" ");
                    if self.sc_annotation_opt(&cmt.annotation_, o)? {
                        self.text(";");
                    } else {
                        self.restore(snap);
                    }
                    self.soft_nl();
                    self.text("end ");
                }
                self.s(name);
                self.sc_constrain_class(prefixes, o)
            }
        }
    }

    fn sc_class_def(&mut self, cdef: &SCode::ClassDef, o: &O) -> R {
        use SCode::ClassDef as C;
        match cdef {
            C::PARTS {
                elementLst,
                normalEquationLst,
                initialEquationLst,
                normalAlgorithmLst,
                initialAlgorithmLst,
                externalDecl,
                ..
            } => {
                let buf = self.buf;
                self.buf = self.out.len();
                self.sc_elements(elementLst, true, o)?;
                self.soft_nl();
                self.sc_equations(initialEquationLst, "initial equation", o)?;
                self.soft_nl();
                if !o.opt.stripAlgorithmSections {
                    self.sc_algorithm_sections(initialAlgorithmLst, "initial algorithm", o)?;
                }
                self.soft_nl();
                self.sc_equations(normalEquationLst, "equation", o)?;
                self.soft_nl();
                if !o.opt.stripAlgorithmSections {
                    self.sc_algorithm_sections(normalAlgorithmLst, "algorithm", o)?;
                }
                self.soft_nl();
                if let Some(ed) = externalDecl {
                    self.indent(2, |w| w.sc_external_decl(ed, o))?;
                }
                self.buf = buf;
                Ok(())
            }
            C::CLASS_EXTENDS { composition, .. } => self.sc_class_def(composition, o),
            C::DERIVED {
                typeSpec,
                modifications,
                attributes,
            } => self.indent(1, |w| {
                w.text("= ");
                w.sc_attributes(attributes);
                w.typespec(typeSpec)?;
                w.sc_modifier(modifications, o)
            }),
            C::ENUMERATION { enumLst } => self.indent(1, |w| {
                w.text("= enumeration(");
                if enumLst.is_empty() {
                    w.text(":");
                } else {
                    w.iter(enumLst, Sep::Str(", "), |w, e, _| {
                        w.s(&e.literal);
                        w.sc_comment(&e.comment, o)
                    })?;
                }
                w.text(")");
                Ok(())
            }),
            C::PDER {
                functionPath,
                derivedVariables,
            } => self.indent(1, |w| {
                w.text("= der(");
                w.path(functionPath);
                w.text(", ");
                w.iter(derivedVariables, Sep::Str(", "), |w, v, _| {
                    w.s(v);
                    Ok(())
                })?;
                w.text(")");
                Ok(())
            }),
            C::OVERLOAD { pathLst } => self.indent(1, |w| {
                w.text("= overload(");
                w.iter(pathLst, Sep::Str(", "), |w, p, _| {
                    w.path(p);
                    Ok(())
                })?;
                w.text(")");
                Ok(())
            }),
        }
    }

    fn sc_external_decl(&mut self, ed: &SCode::ExternalDecl, o: &O) -> R {
        if o.opt.stripExternalDecl && ed.lang.as_deref() != Some("builtin") {
            return Ok(());
        }
        self.text("external");
        if let Some(lang) = &ed.lang {
            self.indent(1, |w| {
                w.text("\"");
                w.s(lang);
                w.text("\"");
                Ok(())
            })?;
        }
        if let Some(output) = &ed.output_ {
            self.indent(1, |w| {
                w.cref(output)?;
                w.text(" =");
                Ok(())
            })?;
        }
        if let Some(f) = &ed.funcName
            && !f.is_empty()
        {
            self.indent(1, |w| {
                w.s(f);
                w.text("(");
                w.iter(&ed.args, Sep::Str(", "), |w, e, _| w.exp(e))?;
                w.text(")");
                Ok(())
            })?;
        }
        self.sc_annotation_opt(&ed.annotation_, o)?;
        self.text(";");
        Ok(())
    }

    fn sc_prefixes(&mut self, p: &SCode::Prefixes, each: &str) {
        if matches!(p.redeclarePrefix, SCode::Redeclare::REDECLARE) {
            self.text("redeclare ");
        }
        self.lit(each);
        if matches!(p.finalPrefix, SCode::Final::FINAL) {
            self.text("final ");
        }
        self.lit(W::inner_outer_str(&p.innerOuter));
        if matches!(&*p.replaceablePrefix, SCode::Replaceable::REPLACEABLE { .. }) {
            self.text("replaceable ");
        }
    }

    fn sc_constrain_class(&mut self, p: &SCode::Prefixes, o: &O) -> R {
        let SCode::Replaceable::REPLACEABLE { cc: Some(cc) } = &*p.replaceablePrefix else {
            return Ok(());
        };
        self.indent(1, |w| {
            w.text("constrainedby ");
            w.path(&cc.constrainingClass);
            w.sc_modifier(&cc.modifier, o)
        })
    }

    fn sc_attributes(&mut self, a: &SCode::Attributes) {
        self.lit(match a.parallelism {
            SCode::Parallelism::PARGLOBAL => "parglobal ",
            SCode::Parallelism::PARLOCAL => "parlocal ",
            SCode::Parallelism::NON_PARALLEL => "",
        });
        if matches!(a.isField, Absyn::IsField::FIELD) {
            self.text("field ");
        }
        self.lit(match a.variability {
            SCode::Variability::VAR => "",
            SCode::Variability::DISCRETE => "discrete ",
            SCode::Variability::PARAM => "parameter ",
            SCode::Variability::CONST => "constant ",
        });
        self.lit(match a.direction {
            Absyn::Direction::BIDIR => "",
            Absyn::Direction::INPUT => "input ",
            Absyn::Direction::OUTPUT => "output ",
            Absyn::Direction::INPUT_OUTPUT => "input output ",
        });
        self.lit(match a.connectorType {
            SCode::ConnectorType::POTENTIAL => "",
            SCode::ConnectorType::FLOW => "flow ",
            SCode::ConnectorType::STREAM => "stream ",
        });
    }

    fn sc_restriction(&mut self, r: &SCode::Restriction) {
        use SCode::Restriction as Rs;
        let s = match r {
            Rs::R_CLASS => "class",
            Rs::R_OPTIMIZATION => "optimization",
            Rs::R_MODEL => "model",
            Rs::R_RECORD { isOperator: true } => "operator record",
            Rs::R_RECORD { isOperator: false } | Rs::R_METARECORD { .. } => "record",
            Rs::R_OPERATOR => "operator",
            Rs::R_BLOCK => "block",
            Rs::R_CONNECTOR { isExpandable: true } => "expandable connector",
            Rs::R_CONNECTOR { isExpandable: false } => "connector",
            Rs::R_TYPE => "type",
            Rs::R_PACKAGE => "package",
            Rs::R_FUNCTION { functionRestriction } => {
                use SCode::FunctionRestriction as F;
                match functionRestriction {
                    F::FR_NORMAL_FUNCTION { purity } | F::FR_EXTERNAL_FUNCTION { purity } => {
                        self.lit(W::purity_str(purity));
                        "function"
                    }
                    F::FR_OPERATOR_FUNCTION => "operator function",
                    F::FR_RECORD_CONSTRUCTOR => "function",
                    F::FR_PARALLEL_FUNCTION => "parallel function",
                    F::FR_KERNEL_FUNCTION => "parkernel function",
                }
            }
            Rs::R_ENUMERATION => "enumeration",
            Rs::R_PREDEFINED_INTEGER => "IntegerType",
            Rs::R_PREDEFINED_REAL => "RealType",
            Rs::R_PREDEFINED_STRING => "StringType",
            Rs::R_PREDEFINED_BOOLEAN => "BooleanType",
            Rs::R_PREDEFINED_ENUMERATION => "EnumType",
            Rs::R_UNIONTYPE { .. } => "uniontype",
            Rs::R_PREDEFINED_CLOCK => "ClockType",
        };
        self.text(s);
    }

    // ── modifiers, comments, annotations ────────────────────────────────────

    fn sc_modifier(&mut self, m: &SCode::Mod, o: &O) -> R {
        let SCode::Mod::MOD { subModLst, binding, .. } = m else {
            return Ok(());
        };
        if !subModLst.is_empty() {
            self.text("(");
            self.iter(subModLst, Sep::Str(", "), |w, sm, _| w.sc_sub_modifier(sm, o))?;
            self.text(")");
        }
        self.sc_binding(binding)
    }

    fn sc_binding(&mut self, binding: &Option<Ref<Absyn::Exp>>) -> R {
        match binding {
            Some(e) => {
                self.text(" = ");
                self.exp(e)
            }
            None => Ok(()),
        }
    }

    fn sc_sub_modifier(&mut self, sm: &SCode::SubMod, o: &O) -> R {
        match &*sm.r#mod {
            m @ SCode::Mod::MOD { .. } => {
                self.sc_modifier_prefix(m);
                self.s(&sm.ident);
                self.sc_modifier(m, o)
            }
            m @ SCode::Mod::REDECL { .. } => self.sc_redeclare(m, o),
            _ => Ok(()),
        }
    }

    fn sc_annotation_sub_modifier(&mut self, sm: &SCode::SubMod, o: &O) -> R {
        match &*sm.r#mod {
            m @ SCode::Mod::MOD { .. } => {
                if o.show_annotations || !is_hidden_annotation(&sm.ident) {
                    self.sc_modifier_prefix(m);
                    self.s(&sm.ident);
                    self.sc_annotation_modifier(m, o)?;
                }
                Ok(())
            }
            m @ SCode::Mod::REDECL { .. } => self.sc_redeclare(m, o),
            _ => Ok(()),
        }
    }

    fn sc_modifier_prefix(&mut self, m: &SCode::Mod) {
        if let SCode::Mod::MOD {
            finalPrefix,
            eachPrefix,
            ..
        }
        | SCode::Mod::REDECL {
            finalPrefix,
            eachPrefix,
            ..
        } = m
        {
            if matches!(eachPrefix, SCode::Each::EACH) {
                self.text("each ");
            }
            if matches!(finalPrefix, SCode::Final::FINAL) {
                self.text("final ");
            }
        }
    }

    fn sc_redeclare(&mut self, m: &SCode::Mod, o: &O) -> R {
        let SCode::Mod::REDECL {
            eachPrefix, element, ..
        } = m
        else {
            return Ok(());
        };
        let each = if matches!(eachPrefix, SCode::Each::EACH) {
            "each "
        } else {
            ""
        };
        self.sc_element(element, each, o)
    }

    /// The sub-modifiers in parentheses only if any is written.
    fn sc_annotation_modifier(&mut self, m: &SCode::Mod, o: &O) -> R {
        let SCode::Mod::MOD { subModLst, binding, .. } = m else {
            return Ok(());
        };
        let snap = self.snap();
        self.text("(");
        let mark = self.out.len();
        self.iter(subModLst, Sep::Str(", "), |w, sm, _| {
            w.sc_annotation_sub_modifier(sm, o)
        })?;
        if self.out.len() == mark {
            self.restore(snap);
        } else {
            self.text(")");
        }
        self.sc_binding(binding)
    }

    /// Returns whether anything was written.
    fn sc_annotation_opt(&mut self, ann: &Option<Ref<SCode::Annotation>>, o: &O) -> Result<bool> {
        let Some(ann) = ann else {
            return Ok(false);
        };
        let snap = self.snap();
        self.text(" annotation");
        let mark = self.out.len();
        self.sc_annotation_modifier(&ann.modification, o)?;
        if self.out.len() == mark {
            self.restore(snap);
            return Ok(false);
        }
        Ok(true)
    }

    fn sc_comment(&mut self, cmt: &SCode::Comment, o: &O) -> R {
        self.sc_comment_str(&cmt.comment, o);
        self.sc_annotation_opt(&cmt.annotation_, o)?;
        Ok(())
    }

    fn sc_comment_str(&mut self, cmt: &Option<ArcStr>, o: &O) {
        let Some(cmt) = cmt else {
            return;
        };
        if o.opt.stripStringComments {
            return;
        }
        self.text(" \"");
        if cmt.as_bytes().contains(&b'\n') {
            let mut escaped = String::with_capacity(cmt.len());
            System::escape_into(&mut escaped, cmt, false);
            self.s(&escaped);
        } else {
            System::escape_into(&mut self.out, cmt, false);
        }
        self.text("\"");
    }

    // ── equations ───────────────────────────────────────────────────────────

    fn sc_equations(&mut self, eqs: &List<Ref<SCode::Equation>>, label: &str, o: &O) -> R {
        if eqs.is_empty() {
            return Ok(());
        }
        self.text(label);
        self.nl();
        self.indent(2, |w| w.sc_equation_list(eqs, o))
    }

    fn sc_equation_list(&mut self, eqs: &List<Ref<SCode::Equation>>, o: &O) -> R {
        self.iter(eqs, Sep::Nl, |w, e, _| w.sc_equation(e, o))
    }

    /// An indented block of equations that ends with a new-line.
    fn sc_equation_block(&mut self, eqs: &List<Ref<SCode::Equation>>, o: &O) -> R {
        self.indent(2, |w| {
            w.sc_equation_list(eqs, o)?;
            w.soft_nl();
            Ok(())
        })
    }

    fn sc_equation(&mut self, eq: &SCode::Equation, o: &O) -> R {
        use SCode::Equation as Q;
        match eq {
            Q::EQ_IF {
                condition,
                thenBranch,
                elseBranch,
                comment,
                ..
            } => {
                let mut conds = condition.into_iter();
                let mut branches = thenBranch.into_iter();
                let (Some(cond), Some(branch)) = (conds.next(), branches.next()) else {
                    return Ok(());
                };
                self.text("if ");
                self.exp(cond)?;
                self.line(" then\n");
                self.sc_equation_block(branch, o)?;
                for (cond, branch) in conds.zip(branches) {
                    self.text("elseif ");
                    self.exp(cond)?;
                    self.line(" then\n");
                    self.sc_equation_block(branch, o)?;
                }
                self.soft_nl();
                if !elseBranch.is_empty() {
                    self.line("else\n");
                    self.indent(2, |w| w.sc_equation_list(elseBranch, o))?;
                }
                self.soft_nl();
                self.text("end if");
                self.sc_comment(comment, o)?;
            }
            Q::EQ_EQUALS {
                expLeft,
                expRight,
                comment,
                ..
            } => {
                self.lhs(expLeft)?;
                self.text(" = ");
                self.exp(expRight)?;
                self.sc_comment(comment, o)?;
            }
            Q::EQ_PDE {
                expLeft,
                expRight,
                domain,
                comment,
                ..
            } => {
                self.lhs(expLeft)?;
                self.text(" = ");
                self.exp(expRight)?;
                self.text(" indomain ");
                self.cref(domain)?;
                self.sc_comment(comment, o)?;
            }
            Q::EQ_CONNECT {
                crefLeft,
                crefRight,
                comment,
                ..
            } => {
                self.text("connect(");
                self.cref(crefLeft)?;
                self.text(", ");
                self.cref(crefRight)?;
                self.text(")");
                self.sc_comment(comment, o)?;
            }
            Q::EQ_FOR {
                index,
                range,
                eEquationLst,
                comment,
                ..
            } => {
                self.text("for ");
                self.s(index);
                if let Some(range) = range {
                    self.text(" in ");
                    self.exp(range)?;
                }
                self.line(" loop\n");
                self.sc_equation_block(eEquationLst, o)?;
                self.text("end for");
                self.sc_comment(comment, o)?;
            }
            Q::EQ_WHEN {
                condition,
                eEquationLst,
                elseBranches,
                comment,
                ..
            } => {
                self.text("when ");
                self.exp(condition)?;
                self.line(" then\n");
                self.sc_equation_block(eEquationLst, o)?;
                self.iter(elseBranches, Sep::Nl, |w, (cond, body), _| {
                    w.text("elsewhen ");
                    w.exp(cond)?;
                    w.line(" then\n");
                    w.indent(2, |w| w.sc_equation_list(body, o))
                })?;
                self.soft_nl();
                self.text("end when");
                self.sc_comment(comment, o)?;
            }
            Q::EQ_ASSERT {
                condition,
                message,
                level,
                comment,
                ..
            } => {
                self.sc_assert(condition, message, level)?;
                self.sc_comment(comment, o)?;
            }
            Q::EQ_TERMINATE { message, comment, .. } => {
                self.text("terminate(");
                self.exp(message)?;
                self.text(")");
                self.sc_comment(comment, o)?;
            }
            Q::EQ_REINIT {
                cref,
                expReinit,
                comment,
                ..
            } => {
                self.sc_reinit(cref, expReinit)?;
                self.sc_comment(comment, o)?;
            }
            Q::EQ_NORETCALL { exp, comment, .. } => {
                self.exp(exp)?;
                self.sc_comment(comment, o)?;
            }
        }
        self.text(";");
        Ok(())
    }

    fn sc_assert(&mut self, condition: &Absyn::Exp, message: &Absyn::Exp, level: &Absyn::Exp) -> R {
        self.text("assert(");
        self.exp(condition)?;
        self.text(", ");
        self.exp(message)?;
        if !is_assertion_level_error(level) {
            self.text(", ");
            self.exp(level)?;
        }
        self.text(")");
        Ok(())
    }

    fn sc_reinit(&mut self, cref: &Absyn::Exp, value: &Absyn::Exp) -> R {
        self.text("reinit(");
        self.exp(cref)?;
        self.text(", ");
        self.exp(value)?;
        self.text(")");
        Ok(())
    }

    // ── algorithms ──────────────────────────────────────────────────────────

    fn sc_algorithm_sections(&mut self, algs: &List<Ref<SCode::AlgorithmSection>>, label: &str, o: &O) -> R {
        if algs.is_empty() {
            return Ok(());
        }
        self.text(label);
        self.nl();
        self.indent(2, |w| {
            w.iter(algs, Sep::Nl, |w, a, _| w.sc_statements(&a.statements, o))
        })
    }

    fn sc_statements(&mut self, stmts: &List<Ref<SCode::Statement>>, o: &O) -> R {
        self.iter(stmts, Sep::Nl, |w, s, _| w.sc_statement(s, o))
    }

    /// An indented block of statements that ends with a new-line.
    fn sc_statement_block(&mut self, stmts: &List<Ref<SCode::Statement>>, o: &O) -> R {
        self.indent(2, |w| {
            w.sc_statements(stmts, o)?;
            w.soft_nl();
            Ok(())
        })
    }

    fn sc_branches(
        &mut self,
        branches: &List<(Ref<Absyn::Exp>, List<Ref<SCode::Statement>>)>,
        keyword: &str,
        o: &O,
    ) -> R {
        self.iter(branches, Sep::Nl, |w, (cond, body), _| {
            w.text(keyword);
            w.exp(cond)?;
            w.line(" then\n");
            w.indent(2, |w| w.sc_statements(body, o))
        })
    }

    fn sc_statement(&mut self, stmt: &SCode::Statement, o: &O) -> R {
        if self.sc_statement_no_semicolon(stmt, o)? {
            self.text(";");
        }
        Ok(())
    }

    /// Returns whether anything was written.
    fn sc_statement_no_semicolon(&mut self, stmt: &SCode::Statement, o: &O) -> Result<bool> {
        use SCode::Statement as S;
        let comment = match stmt {
            S::ALG_ASSIGN {
                assignComponent,
                value,
                comment,
                ..
            } => {
                self.lhs(assignComponent)?;
                self.text(" := ");
                self.exp(value)?;
                Some(comment)
            }
            S::ALG_IF {
                boolExpr,
                trueBranch,
                elseIfBranch,
                elseBranch,
                comment,
                ..
            } => {
                self.text("if ");
                self.exp(boolExpr)?;
                self.line(" then\n");
                self.sc_statement_block(trueBranch, o)?;
                self.sc_branches(elseIfBranch, "elseif ", o)?;
                self.soft_nl();
                self.line("else\n");
                self.sc_statement_block(elseBranch, o)?;
                self.text("end if");
                Some(comment)
            }
            S::ALG_FOR {
                index,
                range,
                forBody: body,
                comment,
                ..
            }
            | S::ALG_PARFOR {
                index,
                range,
                parforBody: body,
                comment,
                ..
            } => {
                let kw = if matches!(stmt, S::ALG_FOR { .. }) {
                    "for"
                } else {
                    "parfor"
                };
                self.text(kw);
                self.text(" ");
                self.s(index);
                if let Some(range) = range {
                    self.text(" in ");
                    self.exp(range)?;
                }
                self.line(" loop\n");
                self.sc_statement_block(body, o)?;
                self.text("end ");
                self.text(kw);
                Some(comment)
            }
            S::ALG_WHILE {
                boolExpr,
                whileBody,
                comment,
                ..
            } => {
                self.text("while ");
                self.exp(boolExpr)?;
                self.line(" loop\n");
                self.sc_statement_block(whileBody, o)?;
                self.text("end while");
                Some(comment)
            }
            S::ALG_WHEN_A { branches, comment, .. } => {
                let mut it = branches.into_iter();
                let Some((cond, body)) = it.next() else {
                    return Ok(false);
                };
                self.text("when ");
                self.exp(cond)?;
                self.line(" then\n");
                self.sc_statement_block(body, o)?;
                self.sc_branches(&branches.rest()?, "elsewhen ", o)?;
                self.soft_nl();
                self.text("end when");
                Some(comment)
            }
            S::ALG_ASSERT {
                condition,
                message,
                level,
                ..
            } => {
                self.sc_assert(condition, message, level)?;
                None
            }
            S::ALG_TERMINATE { message, .. } => {
                self.text("terminate(");
                self.exp(message)?;
                self.text(")");
                None
            }
            S::ALG_REINIT { cref, newValue, .. } => {
                self.sc_reinit(cref, newValue)?;
                None
            }
            S::ALG_NORETCALL { exp, comment, .. } => {
                self.exp(exp)?;
                Some(comment)
            }
            S::ALG_RETURN { comment, .. } => {
                self.text("return");
                Some(comment)
            }
            S::ALG_BREAK { comment, .. } => {
                self.text("break");
                Some(comment)
            }
            S::ALG_CONTINUE { comment, .. } => {
                self.text("continue");
                Some(comment)
            }
            S::ALG_FAILURE { stmts, comment, .. } => {
                self.text("failure(");
                if stmts.is_empty() {
                    self.text("...");
                } else {
                    self.iter(stmts, Sep::Str("; "), |w, s, _| {
                        w.sc_statement_no_semicolon(s, o)?;
                        Ok(())
                    })?;
                }
                self.text(")");
                Some(comment)
            }
            S::ALG_TRY {
                body,
                elseBody,
                comment,
                ..
            } => {
                self.line("try\n");
                self.sc_statement_block(body, o)?;
                self.line("else\n");
                self.sc_statement_block(elseBody, o)?;
                self.text("end try");
                Some(comment)
            }
        };
        if let Some(c) = comment {
            self.sc_comment(c, o)?;
        }
        Ok(true)
    }
}
