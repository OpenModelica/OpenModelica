// mmtorust-replaces: dumpDAEStr
//
// Prints the flat model of instantiateModel with the layout rules of Tpl: a
// line is indented when it gets its first text, and each line of a printed
// string gets the indentation of the current block.

use super::*;
use arcstr::{ArcStr, literal};
use metamodelica::{List, Ref, Result};
use openmodelica_frontend_dump::ExpressionBasics::ExpPrinter;
use openmodelica_frontend_dump::{ClassInfUtil, SCodeDumpTpl};
use openmodelica_tpl::Tpl;
use openmodelica_util::System;

pub fn dumpDAEStr(
    components: List<DAEDumpTypes::compWithSplitElements>,
    functions: DAEDumpTypes::functionList,
) -> Result<ArcStr> {
    let mut w = W::new()?;
    w.iter(&functions.funcs, Sep::Blank, |w, f| w.function(f))?;
    if !w.out.is_empty() {
        w.sep(Sep::Blank);
    }
    w.iter(&components, Sep::Nl, |w, c| w.class(c))?;
    Ok(w.out.into())
}

const SPACES: &str = "                                                                ";

/// A separator token of a Susan iteration.
#[derive(Clone, Copy)]
enum Sep {
    Str(&'static str),
    Nl,
    /// The string list "\n" "\n".
    Blank,
}

/// An entry of a variable's attribute list.
enum Attr<'a> {
    Exp(&'static str, &'a Option<Ref<DAE::Exp>>),
    StateSelect(&'a Option<DAE::StateSelect>),
    Uncertainty(&'a Option<DAE::Uncertainty>),
    Distribution(&'a Option<DAE::Distribution>),
    StartOrigin(&'a Option<DAE::StartOrigin>),
}

type R = Result<()>;

struct W {
    out: String,
    /// The indentation of the lines in the current block.
    aind: usize,
    /// At the start of a line: the next text is indented first.
    start: bool,
    exp_printer: ExpPrinter,
    modelica_output: bool,
    show_annotations: bool,
    show_structural_annotations: bool,
    show_start_origin: bool,
    print_record_types: bool,
}

impl W {
    fn new() -> Result<W> {
        Ok(W {
            out: String::new(),
            aind: 0,
            start: true,
            exp_printer: ExpPrinter::new()?,
            modelica_output: Flags::getConfigBool(Flags::MODELICA_OUTPUT.clone())?,
            show_annotations: Config::showAnnotations()?,
            show_structural_annotations: Config::showStructuralAnnotations()?,
            show_start_origin: Config::showStartOrigin()?,
            print_record_types: Flags::isSet(Flags::PRINT_RECORD_TYPES.clone())?,
        })
    }

    // ── layout ──────────────────────────────────────────────────────────────

    fn spaces(&mut self, mut n: usize) {
        while n > 0 {
            let k = n.min(SPACES.len());
            self.out.push_str(&SPACES[..k]);
            n -= k;
        }
    }

    fn begin(&mut self) {
        if self.start {
            self.spaces(self.aind);
            self.start = false;
        }
    }

    /// Text without new-lines.
    fn text(&mut self, s: &str) {
        if !s.is_empty() {
            self.begin();
            self.out.push_str(s);
        }
    }

    /// Text that ends with a new-line.
    fn line(&mut self, s: &str) {
        self.begin();
        self.out.push_str(s);
        self.start = true;
    }

    fn nl(&mut self) {
        self.out.push('\n');
        self.start = true;
    }

    /// Tpl.softNewLine: a new-line unless the line is empty.
    fn soft_nl(&mut self) {
        if !self.start {
            self.nl();
        }
    }

    /// Tpl.writeStr: each line of `s` is indented; "\r\n" becomes "\n".
    fn s(&mut self, s: &str) {
        let mut rest = s;
        while let Some(p) = rest.find('\n') {
            let seg = &rest[..p];
            self.text(seg.strip_suffix('\r').unwrap_or(seg));
            self.nl();
            rest = &rest[p + 1..];
        }
        self.text(rest);
    }

    /// Text that `f` appends to the output, with the new-lines of
    /// Tpl.writeStr.
    fn append(&mut self, f: impl FnOnce(&mut String) -> R) -> R {
        let snap = self.snap();
        self.begin();
        let from = self.out.len();
        f(&mut self.out)?;
        if self.out.len() == from {
            self.restore(snap);
        } else if self.out.as_bytes()[from..].contains(&b'\n') {
            let text = self.out.split_off(from);
            self.restore(snap);
            self.s(&text);
        }
        Ok(())
    }

    fn int(&mut self, i: i32) {
        self.text(itoa::Buffer::new().format(i));
    }

    fn snap(&self) -> (usize, bool) {
        (self.out.len(), self.start)
    }

    fn restore(&mut self, (len, start): (usize, bool)) {
        self.out.truncate(len);
        self.start = start;
    }

    /// A block indented by `w`. One that starts inside a line writes its
    /// indentation at once, unless it stays empty.
    fn indent(&mut self, w: usize, f: impl FnOnce(&mut Self) -> R) -> R {
        let (aind, mark, mid) = (self.aind, self.out.len(), !self.start);
        if mid {
            self.spaces(w);
        }
        let inner = self.out.len();
        self.aind += w;
        let r = f(self);
        self.aind = aind;
        if mid && self.out.len() == inner {
            self.out.truncate(mark);
        }
        r
    }

    /// Writes `pre`, the text of `f` and `post`, or nothing if `f` writes
    /// nothing.
    fn wrap(&mut self, pre: &str, f: impl FnOnce(&mut Self) -> R, post: &str) -> R {
        let snap = self.snap();
        self.text(pre);
        let mark = self.out.len();
        f(self)?;
        if self.out.len() == mark {
            self.restore(snap);
        } else {
            self.text(post);
        }
        Ok(())
    }

    fn sep(&mut self, sep: Sep) {
        match sep {
            Sep::Str(s) => self.text(s),
            Sep::Nl => self.nl(),
            Sep::Blank => {
                self.line("\n");
                self.line("\n");
            }
        }
    }

    /// A Susan iteration: an item that writes nothing is left out together
    /// with its separator.
    fn iter<'a, T: 'a>(
        &mut self,
        items: impl IntoIterator<Item = &'a T>,
        sep: Sep,
        mut f: impl FnMut(&mut Self, &'a T) -> R,
    ) -> R {
        let mut first = true;
        for item in items {
            let snap = self.snap();
            if !first {
                self.sep(sep);
            }
            let mark = self.out.len();
            f(self, item)?;
            if self.out.len() == mark {
                self.restore(snap);
            } else {
                first = false;
            }
        }
        Ok(())
    }

    /// The indented lines of a block, e.g. the equations of a for-loop.
    fn body<'a, T: 'a>(&mut self, items: impl IntoIterator<Item = &'a T>, f: impl FnMut(&mut Self, &'a T) -> R) -> R {
        self.indent(2, |w| {
            w.iter(items, Sep::Nl, f)?;
            w.soft_nl();
            Ok(())
        })
    }

    // ── names and expressions ──────────────────────────────────────────────

    fn exp(&mut self, exp: &Ref<DAE::Exp>) -> R {
        let printer = self.exp_printer;
        self.append(|out| printer.exp(out, exp))
    }

    fn lhs(&mut self, exp: &Ref<DAE::Exp>) -> R {
        if matches!(**exp, DAE::Exp::IFEXP { .. }) {
            self.text("(");
            self.exp(exp)?;
            self.text(")");
            Ok(())
        } else {
            self.exp(exp)
        }
    }

    fn path(&mut self, path: &Absyn::Path) {
        self.begin();
        self.exp_printer.path(&mut self.out, path);
    }

    fn path_no_qual(&mut self, path: &Absyn::Path) {
        match path {
            Absyn::Path::FULLYQUALIFIED { path } => self.path(path),
            _ => self.path(path),
        }
    }

    fn path_last_ident(&mut self, mut path: &Absyn::Path) {
        loop {
            match path {
                Absyn::Path::FULLYQUALIFIED { path: p } | Absyn::Path::QUALIFIED { path: p, .. } => path = &**p,
                Absyn::Path::IDENT { name } => return self.text(name),
            }
        }
    }

    /// Identifiers cannot contain new-lines, so they are written as text.
    fn cref(&mut self, cref: &DAE::ComponentRef) -> R {
        use DAE::ComponentRef as C;
        match cref {
            C::CREF_QUAL {
                ident,
                subscriptLst,
                componentRef,
                ..
            } => {
                self.text(ident);
                self.subscripts(subscriptLst)?;
                self.text(if self.modelica_output { "__" } else { "." });
                self.cref(componentRef)
            }
            C::CREF_IDENT {
                ident, subscriptLst, ..
            } if ident.as_str() == "$DER" => {
                self.text("der(");
                self.text(ident);
                self.subscripts(subscriptLst)?;
                self.text(")");
                Ok(())
            }
            C::CREF_IDENT {
                ident, subscriptLst, ..
            } => {
                self.text(ident);
                self.subscripts(subscriptLst)
            }
            _ => Ok(()),
        }
    }

    fn subscripts(&mut self, subs: &List<Ref<DAE::Subscript>>) -> R {
        if subs.is_empty() {
            return Ok(());
        }
        if self.modelica_output {
            self.text("_");
            self.iter(subs, Sep::Str("_"), |w, s| w.subscript(s))
        } else {
            self.text("[");
            self.iter(subs, Sep::Str(","), |w, s| w.subscript(s))?;
            self.text("]");
            Ok(())
        }
    }

    fn subscript(&mut self, sub: &DAE::Subscript) -> R {
        match sub {
            DAE::Subscript::WHOLEDIM => {
                self.text(":");
                Ok(())
            }
            DAE::Subscript::SLICE { exp } | DAE::Subscript::INDEX { exp } => self.exp(exp),
            DAE::Subscript::WHOLE_NONEXP { exp } => {
                self.text("1:");
                self.exp(exp)
            }
        }
    }

    fn dimension(&mut self, dim: &DAE::Dimension) -> R {
        match dim {
            DAE::Dimension::DIM_INTEGER { integer } => self.int(*integer),
            DAE::Dimension::DIM_ENUM { enumTypeName, .. } => self.path(enumTypeName),
            DAE::Dimension::DIM_EXP { exp } => self.exp(exp)?,
            DAE::Dimension::DIM_UNKNOWN => self.text(":"),
            DAE::Dimension::DIM_BOOLEAN => {}
        }
        Ok(())
    }

    fn dimensions(&mut self, dims: &List<Ref<DAE::Dimension>>) -> R {
        self.iter(dims, Sep::Str(", "), |w, d| w.dimension(d))
    }

    // ── types ───────────────────────────────────────────────────────────────

    fn ty(&mut self, ty: &DAE::Type) -> R {
        use DAE::Type as T;
        match ty {
            T::T_INTEGER { .. } => self.text("Integer"),
            T::T_REAL { .. } => self.text("Real"),
            T::T_STRING { .. } => self.text("String"),
            T::T_BOOL { .. } => self.text("Boolean"),
            T::T_CLOCK { .. } => self.text("Clock"),
            T::T_ENUMERATION { names, .. } => {
                self.text("enumeration(");
                self.iter(names, Sep::Str(", "), |w, n| {
                    w.text(n);
                    Ok(())
                })?;
                self.text(")");
            }
            T::T_ARRAY { .. } => self.array_type(ty)?,
            T::T_COMPLEX {
                complexClassType: ClassInf::State::RECORD { path },
                ..
            } => self.path_no_qual(path),
            T::T_COMPLEX { complexClassType, .. } => self.path(&ClassInfUtil::getStateName(complexClassType)),
            T::T_SUBTYPE_BASIC { complexType, .. } => self.ty(complexType)?,
            T::T_FUNCTION {
                funcArg,
                funcResultType,
                path,
                ..
            } => {
                self.path(path);
                self.text("<function>(");
                self.iter(funcArg, Sep::Str(", "), |w, a| w.func_arg(a))?;
                self.text(") => ");
                self.ty(funcResultType)?;
            }
            T::T_TUPLE { types, .. } => {
                self.text("(");
                self.iter(types, Sep::Str(", "), |w, t| w.ty(t))?;
                self.text(")");
            }
            T::T_METAPOLYMORPHIC { name } => {
                self.text("polymorphic<");
                self.text(name);
                self.text(">");
            }
            T::T_METABOXED { ty } => {
                self.text("#");
                self.ty(ty)?;
            }
            T::T_NORETCALL => self.text("#T_NORETCALL#"),
            T::T_UNKNOWN => self.text("#T_UNKNOWN#"),
            T::T_ANYTYPE { .. } => self.text("#T_ANYTYPE#"),
            _ => self.text("DAEDumpTpl.dumpType: Not yet implemented"),
        }
        Ok(())
    }

    /// The element type, then the dimensions of all array levels in one
    /// pair of brackets.
    fn array_type(&mut self, ty: &DAE::Type) -> R {
        let mut elem = ty;
        while let DAE::Type::T_ARRAY { ty, .. } = elem {
            elem = &**ty;
        }
        self.ty(elem)?;
        self.wrap(
            "[",
            |w| {
                let mark = w.out.len();
                let mut t = ty;
                while let DAE::Type::T_ARRAY { ty, dims } = t {
                    if w.out.len() > mark {
                        w.text(", ");
                    }
                    w.dimensions(dims)?;
                    t = &**ty;
                }
                Ok(())
            },
            "]",
        )
    }

    /// The attributes of the basic type of `ty`, which come after the name
    /// of a variable.
    fn type_attributes(&mut self, mut ty: &DAE::Type) -> R {
        use DAE::Type as T;
        let vars = loop {
            match ty {
                T::T_INTEGER { varLst }
                | T::T_REAL { varLst }
                | T::T_STRING { varLst }
                | T::T_BOOL { varLst }
                | T::T_CLOCK { varLst } => break varLst,
                T::T_ARRAY { ty: t, .. } | T::T_METABOXED { ty: t } => ty = &**t,
                T::T_SUBTYPE_BASIC { complexType, .. } => ty = &**complexType,
                _ => return Ok(()),
            }
        };
        if vars.is_empty() {
            return Ok(());
        }
        self.text("(");
        self.iter(vars, Sep::Str(", "), |w, v| {
            if let DAE::Binding::EQBOUND { exp, .. } = &*v.binding {
                w.text(&v.name);
                w.text(" = ");
                w.exp(exp)?;
            }
            Ok(())
        })?;
        self.text(")");
        Ok(())
    }

    fn func_arg(&mut self, arg: &DAE::FuncArg) -> R {
        self.ty(&arg.ty)?;
        self.text(" ");
        self.text(match arg.r#const {
            DAE::Const::C_PARAM => "parameter ",
            DAE::Const::C_CONST => "constant ",
            _ => "",
        });
        self.text(parallelism_prefix(&arg.par));
        self.text(&arg.name);
        if let Some(e) = &arg.defaultBinding {
            self.indent(1, |w| {
                w.text(":= ");
                w.exp(e)
            })?;
        }
        Ok(())
    }

    // ── variables ──────────────────────────────────────────────────────────

    fn var(&mut self, el: &DAE::Element, print_dims: bool) -> R {
        let DAE::Element::VAR {
            componentRef,
            kind,
            direction,
            parallelism,
            protection,
            ty,
            binding,
            dims,
            variableAttributesOption: attrs,
            comment,
            ..
        } = el
        else {
            return Ok(());
        };
        self.indent(1, |w| {
            if matches!(protection, DAE::VarVisibility::PROTECTED) {
                w.text(" protected");
            }
            if attrs.as_ref().is_some_and(is_final) {
                w.text(" final");
            }
            w.text(match parallelism {
                DAE::VarParallelism::PARGLOBAL => " parglobal",
                DAE::VarParallelism::PARLOCAL => " parlocal",
                DAE::VarParallelism::NON_PARALLEL => "",
            });
            w.text(match kind {
                DAE::VarKind::CONST => " constant",
                DAE::VarKind::PARAM => " parameter",
                DAE::VarKind::DISCRETE => " discrete",
                DAE::VarKind::VARIABLE => "",
            });
            w.text(match direction {
                DAE::VarDirection::INPUT => " input",
                DAE::VarDirection::OUTPUT => " output",
                DAE::VarDirection::BIDIR => "",
            });
            w.text(" ");
            w.ty(ty)?;
            if print_dims && !dims.is_empty() {
                w.text("[");
                w.dimensions(dims)?;
                w.text("]");
            }
            w.text(" ");
            w.cref(componentRef)?;
            w.type_attributes(ty)?;
            if let Some(attrs) = attrs {
                w.var_attributes(attrs)?;
            }
            if let Some(e) = binding {
                w.indent(1, |w| {
                    w.text("= ");
                    w.exp(e)
                })?;
            }
            w.comment_opt(comment)?;
            w.wrap(" ", |w| w.comment_annotation(comment), "")?;
            w.text(";");
            Ok(())
        })
    }

    fn var_attributes(&mut self, attrs: &DAE::VariableAttributes) -> R {
        use Attr::*;
        use DAE::VariableAttributes as A;
        match attrs {
            A::VAR_ATTR_REAL {
                quantity,
                unit,
                displayUnit,
                min,
                max,
                start,
                fixed,
                nominal,
                stateSelectOption,
                uncertainOption,
                distributionOption,
                startOrigin,
                ..
            } => self.attr_list(&[
                Exp("quantity", quantity),
                Exp("unit", unit),
                Exp("displayUnit", displayUnit),
                Exp("min", min),
                Exp("max", max),
                Exp("start", start),
                Exp("fixed", fixed),
                Exp("nominal", nominal),
                StateSelect(stateSelectOption),
                Uncertainty(uncertainOption),
                Distribution(distributionOption),
                StartOrigin(startOrigin),
            ]),
            A::VAR_ATTR_INT {
                quantity,
                min,
                max,
                start,
                fixed,
                uncertainOption,
                distributionOption,
                startOrigin,
                ..
            } => self.attr_list(&[
                Exp("quantity", quantity),
                Exp("min", min),
                Exp("max", max),
                Exp("start", start),
                Exp("fixed", fixed),
                Uncertainty(uncertainOption),
                Distribution(distributionOption),
                StartOrigin(startOrigin),
            ]),
            A::VAR_ATTR_BOOL {
                quantity,
                start,
                fixed,
                startOrigin,
                ..
            } => self.attr_list(&[
                Exp("quantity", quantity),
                Exp("start", start),
                Exp("fixed", fixed),
                StartOrigin(startOrigin),
            ]),
            A::VAR_ATTR_STRING {
                quantity,
                start,
                startOrigin,
                ..
            } => self.attr_list(&[Exp("quantity", quantity), Exp("start", start), StartOrigin(startOrigin)]),
            A::VAR_ATTR_ENUMERATION {
                quantity,
                min,
                max,
                start,
                fixed,
                startOrigin,
                ..
            } => self.attr_list(&[
                Exp("quantity", quantity),
                Exp("min", min),
                Exp("max", max),
                Exp("start", start),
                Exp("fixed", fixed),
                StartOrigin(startOrigin),
            ]),
            A::VAR_ATTR_CLOCK { .. } => Ok(()),
        }
    }

    fn attr_list(&mut self, attrs: &[Attr]) -> R {
        self.wrap(
            "(",
            |w| {
                let mark = w.out.len();
                for attr in attrs {
                    if !w.shown(attr) {
                        continue;
                    }
                    if w.out.len() > mark {
                        w.text(", ");
                    }
                    w.attr(attr)?;
                }
                Ok(())
            },
            ")",
        )
    }

    fn shown(&self, attr: &Attr) -> bool {
        match attr {
            Attr::Exp(_, e) => e.is_some(),
            Attr::StateSelect(s) => s.is_some(),
            Attr::Uncertainty(u) => u.is_some(),
            Attr::Distribution(d) => d.is_some(),
            Attr::StartOrigin(o) => self.show_start_origin && o.is_some(),
        }
    }

    fn attr(&mut self, attr: &Attr) -> R {
        match attr {
            Attr::Exp(name, Some(e)) => {
                self.text(name);
                self.text(" = ");
                self.exp(e)?;
            }
            Attr::StateSelect(Some(s)) => {
                self.text("stateSelect = ");
                self.text(match s {
                    DAE::StateSelect::NEVER => "StateSelect.never",
                    DAE::StateSelect::AVOID => "StateSelect.avoid",
                    DAE::StateSelect::DEFAULT => "StateSelect.default",
                    DAE::StateSelect::PREFER => "StateSelect.prefer",
                    DAE::StateSelect::ALWAYS => "StateSelect.always",
                });
            }
            Attr::Uncertainty(Some(u)) => {
                self.text("uncertainty = ");
                self.text(match u {
                    DAE::Uncertainty::GIVEN => "Uncertainty.given",
                    DAE::Uncertainty::SOUGHT => "Uncertainty.sought",
                    DAE::Uncertainty::REFINE => "Uncertainty.refine",
                    DAE::Uncertainty::PROPAGATE => "Uncertainty.propagate",
                });
            }
            Attr::Distribution(Some(d)) => {
                self.text("distribution = Distribution(name = ");
                self.exp(&d.name)?;
                self.text(", params = ");
                self.exp(&d.params)?;
                self.text(", paramNames = ");
                self.exp(&d.paramNames)?;
                self.text(")");
            }
            Attr::StartOrigin(Some(origin)) => match origin {
                DAE::StartOrigin::UNDEFINED_ORIGIN => self.text("startOrigin = undefined"),
                DAE::StartOrigin::TYPE_ORIGIN => self.text("startOrigin = type"),
                DAE::StartOrigin::BINDING_ORIGIN => self.text("startOrigin = binding"),
                DAE::StartOrigin::CONFIDENCE { actual, raw } => {
                    self.text("startOrigin = confidence(");
                    self.int(*actual);
                    self.text(", ");
                    self.int(*raw);
                    self.text(")");
                }
                DAE::StartOrigin::TYPE_CONFIDENCE { level } => {
                    self.text("startOrigin = typeConfidence(");
                    self.int(*level);
                    self.text(")");
                }
            },
            _ => {}
        }
        Ok(())
    }

    // ── comments and annotations ───────────────────────────────────────────

    fn comment(&mut self, cmt: &SCode::Comment) -> R {
        if let Some(s) = &cmt.comment {
            self.text(" \"");
            self.append(|out| {
                System::escape_into(out, s, false);
                Ok(())
            })?;
            self.text("\"");
        }
        Ok(())
    }

    fn comment_opt(&mut self, cmt: &Option<Ref<SCode::Comment>>) -> R {
        match cmt {
            Some(c) => self.comment(c),
            None => Ok(()),
        }
    }

    /// The comments of an equation or a statement, and its semicolon.
    fn end(&mut self, source: &DAE::ElementSource) -> R {
        self.iter(&source.comment, Sep::Str(" + "), |w, c| w.comment(c))?;
        self.text(";");
        Ok(())
    }

    fn comment_annotation(&mut self, cmt: &Option<Ref<SCode::Comment>>) -> R {
        match cmt {
            Some(c) => self.comment_annotation_no_opt(c),
            None => Ok(()),
        }
    }

    fn comment_annotation_no_opt(&mut self, cmt: &SCode::Comment) -> R {
        match &cmt.annotation_ {
            Some(ann) => self.annotation(ann),
            None => Ok(()),
        }
    }

    fn annotation(&mut self, ann: &SCode::Annotation) -> R {
        if self.show_annotations {
            self.text("annotation");
            self.modifier(&ann.modification)
        } else if self.show_structural_annotations {
            let m = DAEDumpTypes::filterStructuralMods(ann.modification.clone())?;
            self.wrap("annotation", |w| w.modifier(&m), "")
        } else {
            Ok(())
        }
    }

    /// SCodeDumpTpl prints the modifier as Tpl text. It is rendered after a
    /// placeholder character in a block with the current indentation, so
    /// that it continues the current line and its other lines are indented
    /// as in the template.
    fn modifier(&mut self, m: &Ref<SCode::Mod>) -> R {
        let mut txt = Tpl::writeStr(Tpl::emptyTxt(), literal!("x"))?;
        let block = Tpl::BlockType::BT_ABS_INDENT {
            width: self.aind as i32,
        };
        txt = Tpl::pushBlock(txt, Ref::new(block))?;
        txt = SCodeDumpTpl::dumpModifier(txt, m, &SCodeDump::defaultOptions)?;
        txt = Tpl::popBlock(txt)?;
        let s = Tpl::textString(txt)?;
        if s.len() > 1 {
            self.begin();
            self.out.push_str(&s[1..]);
            self.start = s.ends_with('\n');
        }
        Ok(())
    }

    // ── equations ──────────────────────────────────────────────────────────

    fn class(&mut self, comp: &DAEDumpTypes::compWithSplitElements) -> R {
        let name = if self.modelica_output {
            System::stringReplace(comp.name.clone(), literal!("."), literal!("__"))?
        } else {
            comp.name.clone()
        };
        let elems = &comp.spltElems;
        self.text("class ");
        self.text(&name);
        self.comment_opt(&comp.comment)?;
        self.soft_nl();
        self.iter(&elems.v, Sep::Nl, |w, v| w.var(v, false))?;
        self.soft_nl();
        self.equation_section("initial equation\n", &elems.ie)?;
        self.soft_nl();
        self.iter(&elems.ia, Sep::Nl, |w, a| match &**a {
            DAE::Element::INITIALALGORITHM { algorithm_, .. } => w.algorithm("initial algorithm", algorithm_),
            _ => Ok(()),
        })?;
        self.soft_nl();
        self.equation_section("equation\n", &elems.e)?;
        self.soft_nl();
        self.iter(&elems.a, Sep::Nl, |w, a| match &**a {
            DAE::Element::ALGORITHM { algorithm_, .. } => w.algorithm("algorithm", algorithm_),
            _ => Ok(()),
        })?;
        self.soft_nl();
        self.wrap("  ", |w| w.comment_annotation(&comp.comment), ";")?;
        self.soft_nl();
        self.text("end ");
        self.text(&name);
        self.text(";");
        self.nl();
        Ok(())
    }

    fn equation_section(&mut self, header: &str, eqs: &List<Ref<DAE::Element>>) -> R {
        if eqs.is_empty() {
            return Ok(());
        }
        self.line(header);
        self.indent(2, |w| w.iter(eqs, Sep::Nl, |w, eq| w.equation(eq)))
    }

    fn equation(&mut self, el: &DAE::Element) -> R {
        use DAE::Element as E;
        match el {
            E::EQUATION {
                exp: lhs,
                scalar: rhs,
                source,
            }
            | E::ARRAY_EQUATION {
                exp: lhs,
                array: rhs,
                source,
                ..
            }
            | E::INITIAL_ARRAY_EQUATION {
                exp: lhs,
                array: rhs,
                source,
                ..
            }
            | E::COMPLEX_EQUATION { lhs, rhs, source }
            | E::INITIAL_COMPLEX_EQUATION { lhs, rhs, source, .. }
            | E::INITIALEQUATION {
                exp1: lhs,
                exp2: rhs,
                source,
            } => {
                self.lhs(lhs)?;
                self.text(" = ");
                self.exp(rhs)?;
                self.end(source)
            }
            E::EQUEQUATION { cr1, cr2, source } => {
                self.cref(cr1)?;
                self.text(" = ");
                self.cref(cr2)?;
                self.end(source)
            }
            E::DEFINE {
                componentRef,
                exp,
                source,
            }
            | E::INITIALDEFINE {
                componentRef,
                exp,
                source,
            } => {
                self.cref(componentRef)?;
                self.text(" = ");
                self.exp(exp)?;
                self.end(source)
            }
            E::WHEN_EQUATION { .. } => self.when_equation(el),
            E::FOR_EQUATION {
                iter,
                range,
                equations,
                source,
                ..
            }
            | E::INITIAL_FOR_EQUATION {
                iter,
                range,
                equations,
                source,
                ..
            } => self.for_loop("for", iter, range, equations, |w, e| w.equation(e), source),
            E::IF_EQUATION {
                condition1,
                equations2,
                equations3,
                source,
            }
            | E::INITIAL_IF_EQUATION {
                condition1,
                equations2,
                equations3,
                source,
            } => self.if_equation(condition1, equations2, equations3, source),
            E::ASSERT {
                condition,
                message,
                level,
                source,
            }
            | E::INITIAL_ASSERT {
                condition,
                message,
                level,
                source,
            } => self.assert(condition, message, level, source),
            E::TERMINATE { message, source } | E::INITIAL_TERMINATE { message, source } => {
                self.terminate(message, source)
            }
            E::REINIT {
                componentRef,
                exp,
                source,
            } => {
                self.text("reinit(");
                self.cref(componentRef)?;
                self.text(", ");
                self.exp(exp)?;
                self.text(")");
                self.end(source)
            }
            E::NORETCALL { exp, source } | E::INITIAL_NORETCALL { exp, source } => self.no_ret_call(exp, source),
            _ => {
                self.text("UNKNOWN EQUATION TYPE");
                Ok(())
            }
        }
    }

    fn when_equation(&mut self, el: &DAE::Element) -> R {
        let DAE::Element::WHEN_EQUATION {
            condition,
            equations,
            elsewhen_,
            source,
        } = el
        else {
            return Ok(());
        };
        self.text("when ");
        self.exp(condition)?;
        self.line(" then\n");
        self.body(equations, |w, e| w.equation(e))?;
        match elsewhen_ {
            Some(e) if matches!(**e, DAE::Element::WHEN_EQUATION { .. }) => {
                self.text("else");
                self.when_equation(e)
            }
            _ => {
                self.text("end when");
                self.end(source)
            }
        }
    }

    fn if_equation(
        &mut self,
        conds: &List<Ref<DAE::Exp>>,
        branches: &List<List<Ref<DAE::Element>>>,
        else_branch: &List<Ref<DAE::Element>>,
        source: &DAE::ElementSource,
    ) -> R {
        let mut conds = conds.into_iter();
        let mut branches = branches.into_iter();
        let (Some(cond), Some(branch)) = (conds.next(), branches.next()) else {
            return Ok(());
        };
        self.text("if ");
        self.exp(cond)?;
        self.line(" then\n");
        self.body(branch, |w, e| w.equation(e))?;
        for (cond, branch) in conds.zip(branches) {
            self.text("elseif ");
            self.exp(cond)?;
            self.line(" then\n");
            self.body(branch, |w, e| w.equation(e))?;
        }
        self.soft_nl();
        if !else_branch.is_empty() {
            self.line("else\n");
            self.indent(2, |w| w.iter(else_branch, Sep::Nl, |w, e| w.equation(e)))?;
        }
        self.soft_nl();
        self.text("end if");
        self.end(source)
    }

    /// `<kw> <iter> in <range> loop`, the body, `end <kw>`.
    fn for_loop<T: Clone>(
        &mut self,
        kw: &str,
        iter: &str,
        range: &Ref<DAE::Exp>,
        body: &List<T>,
        f: impl FnMut(&mut Self, &T) -> R,
        source: &DAE::ElementSource,
    ) -> R {
        self.text(kw);
        self.text(" ");
        self.text(iter);
        self.text(" in ");
        self.exp(range)?;
        self.line(" loop\n");
        self.body(body, f)?;
        self.text("end ");
        self.text(kw);
        self.end(source)
    }

    fn assert(
        &mut self,
        cond: &Ref<DAE::Exp>,
        msg: &Ref<DAE::Exp>,
        level: &Ref<DAE::Exp>,
        source: &DAE::ElementSource,
    ) -> R {
        self.text("assert(");
        self.exp(cond)?;
        self.text(", ");
        self.exp(msg)?;
        if matches!(**level, DAE::Exp::ENUM_LITERAL { index: 1, .. }) {
            self.text(", AssertionLevel.warning");
        }
        self.text(")");
        self.end(source)
    }

    fn terminate(&mut self, msg: &Ref<DAE::Exp>, source: &DAE::ElementSource) -> R {
        self.text("terminate(");
        self.exp(msg)?;
        self.text(")");
        self.end(source)
    }

    fn no_ret_call(&mut self, exp: &Ref<DAE::Exp>, source: &DAE::ElementSource) -> R {
        if let DAE::Exp::CALL { attr, .. } = &**exp
            && matches!(attr.tailCall, DAE::TailCall::TAIL { .. })
        {
            self.text("return ");
        }
        self.exp(exp)?;
        self.end(source)
    }

    // ── algorithms ─────────────────────────────────────────────────────────

    fn algorithm(&mut self, header: &str, alg: &DAE::Algorithm) -> R {
        self.text(header);
        self.soft_nl();
        self.indent(2, |w| w.iter(&alg.statementLst, Sep::Nl, |w, s| w.statement(s)))
    }

    fn statement(&mut self, stmt: &DAE::Statement) -> R {
        use DAE::Statement as S;
        match stmt {
            S::STMT_ASSIGN { exp1, exp, source, .. } => {
                self.lhs(exp1)?;
                self.text(" := ");
                self.exp(exp)?;
                self.end(source)
            }
            S::STMT_TUPLE_ASSIGN {
                expExpLst, exp, source, ..
            } => {
                self.text("(");
                self.iter(expExpLst, Sep::Str(", "), |w, e| w.exp(e))?;
                self.text(") := ");
                self.exp(exp)?;
                self.end(source)
            }
            S::STMT_ASSIGN_ARR { lhs, exp, source, .. } => {
                self.exp(lhs)?;
                self.text(" := ");
                self.exp(exp)?;
                self.end(source)
            }
            S::STMT_IF {
                exp,
                statementLst,
                else_,
                source,
            } => {
                self.text("if ");
                self.exp(exp)?;
                self.line(" then\n");
                self.body(statementLst, |w, s| w.statement(s))?;
                self.else_(else_)?;
                self.soft_nl();
                self.text("end if");
                self.end(source)
            }
            S::STMT_FOR {
                iter,
                range,
                statementLst,
                source,
                ..
            } => self.for_loop("for", iter, range, statementLst, |w, s| w.statement(s), source),
            S::STMT_PARFOR {
                iter,
                range,
                statementLst,
                source,
                ..
            } => self.for_loop("parfor", iter, range, statementLst, |w, s| w.statement(s), source),
            S::STMT_WHILE {
                exp,
                statementLst,
                source,
            } => {
                self.text("while ");
                self.exp(exp)?;
                self.line(" loop\n");
                self.body(statementLst, |w, s| w.statement(s))?;
                self.text("end while");
                self.end(source)
            }
            S::STMT_WHEN { .. } => self.when_statement(stmt),
            S::STMT_ASSERT {
                cond,
                msg,
                level,
                source,
            } => self.assert(cond, msg, level, source),
            S::STMT_TERMINATE { msg, source } => self.terminate(msg, source),
            S::STMT_REINIT { var, value, source } => {
                self.text("reinit(");
                self.exp(var)?;
                self.text(", ");
                self.exp(value)?;
                self.text(")");
                self.end(source)
            }
            S::STMT_NORETCALL { exp, source } => self.no_ret_call(exp, source),
            S::STMT_RETURN { .. } => {
                self.text("return;");
                Ok(())
            }
            S::STMT_BREAK { .. } => {
                self.text("break;");
                Ok(())
            }
            S::STMT_CONTINUE { .. } => {
                self.text("continue;");
                Ok(())
            }
            S::STMT_ARRAY_INIT { .. } => error("DAEDumpTypes.dumpStatement: Unknown statement."),
        }
    }

    fn else_(&mut self, else_: &DAE::Else) -> R {
        match else_ {
            DAE::Else::ELSEIF {
                exp,
                statementLst,
                else_,
            } => {
                self.text("elseif ");
                self.exp(exp)?;
                self.line(" then\n");
                self.body(statementLst, |w, s| w.statement(s))?;
                self.else_(else_)
            }
            DAE::Else::ELSE { statementLst } => {
                self.line("else\n");
                self.indent(2, |w| w.iter(statementLst, Sep::Nl, |w, s| w.statement(s)))
            }
            DAE::Else::NOELSE => Ok(()),
        }
    }

    fn when_statement(&mut self, stmt: &DAE::Statement) -> R {
        let DAE::Statement::STMT_WHEN {
            exp,
            statementLst,
            elseWhen,
            source,
            ..
        } = stmt
        else {
            return Ok(());
        };
        self.text("when ");
        self.exp(exp)?;
        self.line(" then\n");
        self.body(statementLst, |w, s| w.statement(s))?;
        match elseWhen {
            Some(s) if matches!(**s, DAE::Statement::STMT_WHEN { .. }) => {
                self.text("else");
                self.when_statement(s)
            }
            _ => {
                self.text("end when");
                self.end(source)
            }
        }
    }

    // ── functions ──────────────────────────────────────────────────────────

    fn function(&mut self, f: &DAE::Function) -> R {
        match f {
            DAE::Function::FUNCTION {
                path,
                functions,
                isImpure,
                comment,
                ..
            } => {
                if *isImpure {
                    self.text("impure ");
                }
                self.text("function ");
                self.path_no_qual(path);
                let mut defs = functions.into_iter();
                if let (Some(DAE::FunctionDefinition::FUNCTION_PARTIAL_DERIVATIVE { .. }), None) =
                    (defs.next(), defs.next())
                {
                    self.text(" = ");
                    self.iter(functions, Sep::Nl, |w, d| w.function_def(d))?;
                    self.comment_opt(comment)?;
                    self.wrap(" ", |w| w.comment_annotation(comment), ";")?;
                    self.text(";");
                } else {
                    self.comment_opt(comment)?;
                    self.soft_nl();
                    self.iter(functions, Sep::Nl, |w, d| w.function_def(d))?;
                    self.soft_nl();
                    self.wrap("  ", |w| w.comment_annotation(comment), ";")?;
                    self.soft_nl();
                    self.text("end ");
                    self.path_no_qual(path);
                    self.text(";");
                }
                Ok(())
            }
            DAE::Function::RECORD_CONSTRUCTOR { path, type_, .. } => {
                if self.print_record_types {
                    self.record_type(type_)
                } else {
                    self.record_constructor(path, type_)
                }
            }
        }
    }

    fn function_def(&mut self, def: &DAE::FunctionDefinition) -> R {
        use DAE::FunctionDefinition as F;
        match def {
            F::FUNCTION_DEF { body } => self.function_body(body),
            F::FUNCTION_EXT { body, externalDecl } => {
                self.function_body(body)?;
                self.nl();
                self.nl();
                self.external_decl(externalDecl)
            }
            F::FUNCTION_PARTIAL_DERIVATIVE {
                derivedFunction,
                derivedVars,
            } => {
                self.text("der(");
                self.path_no_qual(derivedFunction);
                self.text(", ");
                self.iter(derivedVars, Sep::Str(", "), |w, v| {
                    w.text(v);
                    Ok(())
                })?;
                self.text(")");
                Ok(())
            }
            F::FUNCTION_DER_MAPPER { .. } | F::FUNCTION_INVERSE { .. } => Ok(()),
        }
    }

    fn function_body(&mut self, body: &List<Ref<DAE::Element>>) -> R {
        self.iter(body, Sep::Nl, |w, el| match &**el {
            DAE::Element::VAR { .. } => w.var(el, true),
            DAE::Element::INITIALALGORITHM { algorithm_, .. } => w.algorithm("initial algorithm", algorithm_),
            DAE::Element::ALGORITHM { algorithm_, .. } => w.algorithm("algorithm", algorithm_),
            DAE::Element::COMMENT { .. } => Ok(()),
            _ => {
                w.text("Element not found");
                Ok(())
            }
        })?;
        for el in body {
            if let DAE::Element::COMMENT { cmt } = &**el {
                let snap = self.snap();
                self.nl();
                let mark = self.out.len();
                self.comment_annotation_no_opt(cmt)?;
                if self.out.len() == mark {
                    self.restore(snap);
                }
            }
        }
        Ok(())
    }

    fn external_decl(&mut self, decl: &DAE::ExternalDecl) -> R {
        self.indent(2, |w| {
            w.text("external \"");
            w.text(&decl.language);
            w.text("\"");
            w.indent(1, |w| w.wrap("", |w| w.ext_arg(&decl.returnArg), " ="))?;
            if !decl.name.is_empty() {
                w.indent(1, |w| {
                    w.text(&decl.name);
                    w.text("(");
                    w.iter(&decl.args, Sep::Str(", "), |w, a| w.ext_arg(a))?;
                    w.text(")");
                    Ok(())
                })?;
            }
            if let Some(ann) = &decl.ann {
                w.indent(1, |w| w.annotation(ann))?;
            }
            w.text(";");
            Ok(())
        })
    }

    fn ext_arg(&mut self, arg: &DAE::ExtArg) -> R {
        match arg {
            DAE::ExtArg::EXTARG { componentRef, .. } => self.cref(componentRef),
            DAE::ExtArg::EXTARGEXP { exp, .. } => self.exp(exp),
            DAE::ExtArg::EXTARGSIZE { componentRef, exp, .. } => {
                self.text("size(");
                self.cref(componentRef)?;
                self.text(", ");
                self.exp(exp)?;
                self.text(")");
                Ok(())
            }
            DAE::ExtArg::NOEXTARG => Ok(()),
        }
    }

    fn record_constructor(&mut self, path: &Absyn::Path, ty: &DAE::Type) -> R {
        self.text("function ");
        self.path_no_qual(path);
        self.text(" \"Automatically generated record constructor for ");
        self.path_no_qual(path);
        self.line("\"\n");
        self.indent(2, |w| {
            w.record_vars(ty)?;
            w.soft_nl();
            w.text("output ");
            w.path_last_ident(path);
            w.line(" res;\n");
            Ok(())
        })?;
        self.text("end ");
        self.path_no_qual(path);
        self.text(";");
        Ok(())
    }

    fn record_vars(&mut self, ty: &DAE::Type) -> R {
        match ty {
            DAE::Type::T_COMPLEX { varLst, .. } => self.iter(varLst, Sep::Nl, |w, v| w.record_var(v)),
            DAE::Type::T_FUNCTION { funcResultType, .. } => self.record_vars(funcResultType),
            _ => Ok(()),
        }
    }

    fn record_var(&mut self, v: &DAE::Var) -> R {
        let attrs = &v.attributes;
        self.text(if matches!(attrs.direction, Absyn::Direction::INPUT) {
            "input "
        } else if matches!(attrs.visibility, SCode::Visibility::PROTECTED) {
            "protected "
        } else if matches!(attrs.variability, SCode::Variability::CONST) {
            "constant "
        } else {
            "input "
        });
        self.ty(&v.ty)?;
        self.text(" ");
        self.text(&v.name);
        self.type_attributes(&v.ty)?;
        if let DAE::Binding::EQBOUND { exp, .. } = &*v.binding {
            self.indent(1, |w| {
                w.text("= ");
                w.exp(exp)
            })?;
        }
        self.text(";");
        Ok(())
    }

    /// The record of a record constructor, with -d=printRecordTypes.
    fn record_type(&mut self, ty: &DAE::Type) -> R {
        match ty {
            DAE::Type::T_COMPLEX {
                complexClassType,
                varLst,
                ..
            } => {
                let name = ClassInfUtil::getStateName(complexClassType);
                self.text("record ");
                self.path(&name);
                self.soft_nl();
                self.body(varLst, |w, v| w.record_var(v))?;
                self.text("end ");
                self.path(&name);
                self.text(";");
                Ok(())
            }
            DAE::Type::T_FUNCTION { funcResultType, .. } => self.record_type(funcResultType),
            _ => Ok(()),
        }
    }
}

fn is_final(attrs: &DAE::VariableAttributes) -> bool {
    use DAE::VariableAttributes as A;
    matches!(
        attrs,
        A::VAR_ATTR_REAL {
            finalPrefix: Some(true),
            ..
        } | A::VAR_ATTR_INT {
            finalPrefix: Some(true),
            ..
        } | A::VAR_ATTR_BOOL {
            finalPrefix: Some(true),
            ..
        } | A::VAR_ATTR_STRING {
            finalPrefix: Some(true),
            ..
        } | A::VAR_ATTR_ENUMERATION {
            finalPrefix: Some(true),
            ..
        }
    )
}

fn parallelism_prefix(p: &DAE::VarParallelism) -> &'static str {
    match p {
        DAE::VarParallelism::PARGLOBAL => "parglobal ",
        DAE::VarParallelism::PARLOCAL => "parlocal ",
        DAE::VarParallelism::NON_PARALLEL => "",
    }
}

fn error(msg: &'static str) -> R {
    Tpl::addTemplateError(ArcStr::from(msg))?;
    Err(msg)
}
