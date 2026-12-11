// mmtorust-replaces: unparseProgramStr unparseClassStr unparseWithin unparseRestrictionStr
// mmtorust-replaces: unparseElementArgStr unparseAnnotation unparseComponentCondition
// mmtorust-replaces: unparseModificationStr unparseEquationStr unparseEquationItemStr
// mmtorust-replaces: unparseAlgorithmStr printExpStr printCodeStr unparseTypeSpec
// mmtorust-replaces: dumpExp dumpLhsExp dumpCref dumpPath dumpPathNoQual dumpTypeSpec
// mmtorust-replaces: dumpSubscripts
//
// Prints Absyn as Modelica source with the layout rules of Tpl: a line is
// indented when it gets its first text, "\r\n" in strings becomes "\n", and
// string literals and comments are not indented (absIndent=0).

use super::*;
use arcstr::ArcStr;
use metamodelica::{List, Ref, Result};
use openmodelica_ast::Absyn;
use openmodelica_tpl::Tpl;
use openmodelica_util::Flags;

pub fn unparseProgramStr(program: Absyn::Program, options: DumpOptions) -> Result<ArcStr> {
    let mut w = W::new(false);
    w.program(&program, &options.fileName)?;
    Ok(w.out.into())
}

pub fn unparseClassStr(cls: Ref<Absyn::Class>) -> Result<ArcStr> {
    let mut w = W::new(false);
    w.class_element(&cls, "", "", "", "", "")?;
    Ok(w.out.into())
}

pub fn unparseWithin(within: Absyn::Within) -> Result<ArcStr> {
    let mut w = W::new(false);
    w.within(&within);
    Ok(w.out.into())
}

pub fn unparseRestrictionStr(restriction: Absyn::Restriction) -> Result<ArcStr> {
    let mut w = W::new(false);
    w.restriction(&restriction);
    Ok(w.out.into())
}

pub fn unparseElementArgStr(arg: Ref<Absyn::ElementArg>) -> Result<ArcStr> {
    let mut w = W::new(false);
    w.elem_arg(&arg)?;
    Ok(w.out.into())
}

pub fn unparseAnnotation(ann: Ref<Absyn::Annotation>) -> Result<ArcStr> {
    let mut w = W::new(false);
    w.annotation(&ann)?;
    Ok(w.out.into())
}

pub fn unparseComponentCondition(cond: Option<Ref<Absyn::Exp>>) -> Result<ArcStr> {
    let mut w = W::new(false);
    w.condition(&cond)?;
    Ok(w.out.into())
}

pub fn unparseModificationStr(modification: Ref<Absyn::Modification>) -> Result<ArcStr> {
    let mut w = W::new(false);
    w.modification(&modification)?;
    Ok(w.out.into())
}

pub fn unparseEquationStr(eq: Ref<Absyn::Equation>) -> Result<ArcStr> {
    let mut w = W::new(false);
    w.equation(&eq)?;
    Ok(w.out.into())
}

pub fn unparseEquationItemStr(eq: Ref<Absyn::EquationItem>) -> Result<ArcStr> {
    let mut w = W::new(false);
    w.eq_item(&eq)?;
    Ok(w.out.into())
}

pub fn unparseAlgorithmStr(alg: Ref<Absyn::AlgorithmItem>) -> Result<ArcStr> {
    let mut w = W::new(false);
    w.alg_item(&alg)?;
    Ok(w.out.into())
}

pub fn printExpStr(exp: Ref<Absyn::Exp>) -> Result<ArcStr> {
    let mut w = W::new(false);
    w.exp(&exp)?;
    Ok(w.out.into())
}

pub fn printCodeStr(code: Ref<Absyn::CodeNode>) -> Result<ArcStr> {
    let mut w = W::new(false);
    w.code(&code)?;
    Ok(w.out.into())
}

pub fn unparseTypeSpec(ts: Ref<Absyn::TypeSpec>) -> Result<ArcStr> {
    let mut w = W::new(false);
    w.typespec(&ts)?;
    Ok(w.out.into())
}

pub fn dumpExp(txt: Tpl::Text, exp: &Ref<Absyn::Exp>) -> Result<Tpl::Text> {
    let mut w = W::for_text()?;
    w.exp(exp)?;
    w.into_text(txt)
}

pub fn dumpLhsExp(txt: Tpl::Text, exp: &Ref<Absyn::Exp>) -> Result<Tpl::Text> {
    let mut w = W::for_text()?;
    w.lhs(exp)?;
    w.into_text(txt)
}

pub fn dumpCref(txt: Tpl::Text, cref: &Ref<Absyn::ComponentRef>) -> Result<Tpl::Text> {
    let mut w = W::for_text()?;
    w.cref(cref)?;
    w.into_text(txt)
}

pub fn dumpPath(txt: Tpl::Text, path: &Ref<Absyn::Path>) -> Result<Tpl::Text> {
    let mut w = W::for_text()?;
    w.path(path);
    w.into_text(txt)
}

pub fn dumpPathNoQual(txt: Tpl::Text, path: &Ref<Absyn::Path>) -> Result<Tpl::Text> {
    let mut w = W::for_text()?;
    w.path(match &**path {
        Absyn::Path::FULLYQUALIFIED { path } => path,
        _ => path,
    });
    w.into_text(txt)
}

pub fn dumpTypeSpec(txt: Tpl::Text, ts: &Ref<Absyn::TypeSpec>) -> Result<Tpl::Text> {
    let mut w = W::for_text()?;
    w.typespec(ts)?;
    w.into_text(txt)
}

pub fn dumpSubscripts(txt: Tpl::Text, subs: &List<Ref<Absyn::Subscript>>) -> Result<Tpl::Text> {
    let mut w = W::for_text()?;
    w.subs(subs)?;
    w.into_text(txt)
}

const SPACES: &str = "                                                                ";

/// A separator token of a Susan iteration.
#[derive(Clone, Copy)]
enum Sep {
    Str(&'static str),
    Nl,
    Line(&'static str),
    Blank,
}

#[derive(Clone, Copy)]
enum ArgSep {
    Comma,
    CommaNl,
}

struct W {
    out: String,
    aind: usize,
    /// At the start of a line: the next text is indented first.
    start: bool,
    /// Where the text that `soft_nl` looks at begins.
    buf: usize,
    /// Byte ranges written with absIndent=0, kept for `into_text`.
    abs: Option<Vec<(usize, usize)>>,
    modelica_output: bool,
}

type R = Result<()>;

impl W {
    fn new(modelica_output: bool) -> W {
        W {
            out: String::new(),
            aind: 0,
            start: true,
            buf: 0,
            abs: None,
            modelica_output,
        }
    }

    fn for_text() -> Result<W> {
        let mut w = W::new(Flags::getConfigBool(Flags::MODELICA_OUTPUT.clone())?);
        w.abs = Some(Vec::new());
        Ok(w)
    }

    /// The output as Tpl text; ranges written with absIndent=0 keep it, so
    /// that the caller's indentation does not apply to them.
    fn into_text(self, mut txt: Tpl::Text) -> Result<Tpl::Text> {
        let mut pos = 0;
        for (a, b) in self.abs.unwrap_or_default() {
            if a > pos {
                txt = Tpl::writeStr(txt, ArcStr::from(&self.out[pos..a]))?;
            }
            txt = Tpl::pushBlock(txt, Ref::new(Tpl::BlockType::BT_ABS_INDENT { width: 0 }))?;
            txt = Tpl::writeStr(txt, ArcStr::from(&self.out[a..b]))?;
            txt = Tpl::popBlock(txt)?;
            pos = b;
        }
        if pos < self.out.len() {
            txt = Tpl::writeStr(txt, ArcStr::from(&self.out[pos..]))?;
        }
        Ok(txt)
    }

    fn spaces(&mut self, mut n: usize) {
        while n > 0 {
            let k = n.min(SPACES.len());
            self.out.push_str(&SPACES[..k]);
            n -= k;
        }
    }

    /// A string token, also an empty one: at the start of a line it writes
    /// the indentation.
    fn text(&mut self, s: &str) {
        if self.start {
            self.spaces(self.aind);
            self.start = false;
        }
        self.out.push_str(s);
    }

    fn lit(&mut self, s: &str) {
        if !s.is_empty() {
            self.text(s);
        }
    }

    fn nl(&mut self) {
        self.out.push('\n');
        self.start = true;
    }

    /// A line token or string list item; `s` ends with a new-line.
    fn line(&mut self, s: &str) {
        if self.start {
            self.spaces(self.aind);
        }
        self.out.push_str(s);
        self.start = true;
    }

    /// Tpl.writeStr: each line of `s` is indented; "\r\n" becomes "\n".
    fn s(&mut self, s: &str) {
        let Some(p) = s.find('\n') else {
            self.lit(s);
            return;
        };
        let mut p = p;
        let mut rest = s;
        loop {
            let seg = &rest[..p];
            self.lit(seg.strip_suffix('\r').unwrap_or(seg));
            self.nl();
            rest = &rest[p + 1..];
            match rest.find('\n') {
                Some(q) => p = q,
                None => break,
            }
        }
        self.lit(rest);
    }

    fn int(&mut self, i: i32) {
        let mut buf = [0u8; 11];
        let mut n = i.unsigned_abs();
        let mut k = buf.len();
        loop {
            k -= 1;
            buf[k] = b'0' + (n % 10) as u8;
            n /= 10;
            if n == 0 {
                break;
            }
        }
        if i < 0 {
            k -= 1;
            buf[k] = b'-';
        }
        self.text(std::str::from_utf8(&buf[k..]).unwrap());
    }

    /// Tpl.softNewLine: a new-line unless the current text is empty or ends
    /// with one.
    fn soft_nl(&mut self) {
        if self.out.len() > self.buf && !self.start {
            self.nl();
        }
    }

    fn snap(&self) -> (usize, bool) {
        (self.out.len(), self.start)
    }

    fn restore(&mut self, (len, start): (usize, bool)) {
        self.out.truncate(len);
        self.start = start;
    }

    /// A block indented by `w`. One that starts inside a line writes its
    /// indentation at once, if it writes anything.
    fn indent(&mut self, w: usize, f: impl FnOnce(&mut Self) -> R) -> R {
        let (aind, buf, mark, mid) = (self.aind, self.buf, self.out.len(), !self.start);
        if mid {
            self.spaces(w);
        }
        self.aind += w;
        self.buf = self.out.len();
        let r = f(self);
        if mid && self.out.len() == self.buf {
            self.out.truncate(mark);
        }
        self.aind = aind;
        self.buf = buf;
        r
    }

    fn abs0(&mut self, f: impl FnOnce(&mut Self) -> R) -> R {
        let (aind, buf, a, at_start) = (self.aind, self.buf, self.out.len(), self.start);
        self.aind = 0;
        self.buf = a;
        let r = f(self);
        self.aind = aind;
        self.buf = buf;
        let b = self.out.len();
        if let Some(v) = &mut self.abs
            && b > a
            && (at_start || self.out[a..b].contains('\n'))
        {
            v.push((a, b));
        }
        r
    }

    fn sep(&mut self, sep: Sep) {
        match sep {
            Sep::Str(s) => self.text(s),
            Sep::Nl => self.nl(),
            Sep::Line(s) => self.line(s),
            Sep::Blank => {
                self.line("\n");
                self.line("\n");
            }
        }
    }

    /// A Susan iteration: an item that writes nothing is left out together
    /// with its separator. `f` gets the number of items written before.
    fn iter<'a, T: Clone + 'a>(
        &mut self,
        items: &'a List<T>,
        sep: Sep,
        mut f: impl FnMut(&mut Self, &'a T, i32) -> R,
    ) -> R {
        let buf = self.buf;
        let mut n = 0;
        for item in items {
            let snap = self.snap();
            if n > 0 {
                self.sep(sep);
            }
            self.buf = self.out.len();
            f(self, item, n)?;
            if self.out.len() == self.buf {
                self.restore(snap);
            } else {
                n += 1;
            }
        }
        self.buf = buf;
        Ok(())
    }

    // ── classes ─────────────────────────────────────────────────────────────

    fn program(&mut self, p: &Absyn::Program, file: &str) -> R {
        if p.classes.is_empty() {
            return Ok(());
        }
        self.within(&p.within_);
        self.iter(&p.classes, Sep::Blank, |w, c, _| {
            w.class_element(c, "", "", "", ";", file)
        })
    }

    fn within(&mut self, within: &Absyn::Within) {
        if let Absyn::Within::WITHIN { path } = within {
            self.text("within ");
            self.path(path);
            self.line(";\n");
            self.line("\n");
        }
    }

    fn class_element(&mut self, cls: &Absyn::Class, redecl: &str, repl: &str, io: &str, sc: &str, file: &str) -> R {
        if !cls.commentsBeforeClass.is_empty() {
            for c in &cls.commentsBeforeClass {
                self.s(c);
            }
            self.nl();
        }
        self.s(redecl);
        if cls.finalPrefix {
            self.text("final ");
        }
        self.s(io);
        self.s(repl);
        if cls.encapsulatedPrefix {
            self.text("encapsulated ");
        }
        if cls.partialPrefix {
            self.text("partial ");
        }
        self.restriction(&cls.restriction);
        self.text(" ");
        self.class_def(&cls.body, &cls.name, &cls.commentsBeforeEnd, file)?;
        self.s(sc);
        if !cls.commentsAfterEnd.is_empty() {
            self.nl();
            for c in &cls.commentsAfterEnd {
                self.s(c);
            }
        }
        Ok(())
    }

    fn restriction(&mut self, r: &Absyn::Restriction) {
        use Absyn::Restriction as Rs;
        let s = match r {
            Rs::R_CLASS => "class",
            Rs::R_OPTIMIZATION => "optimization",
            Rs::R_MODEL => "model",
            Rs::R_RECORD => "record",
            Rs::R_BLOCK => "block",
            Rs::R_CONNECTOR => "connector",
            Rs::R_EXP_CONNECTOR => "expandable connector",
            Rs::R_TYPE => "type",
            Rs::R_PACKAGE => "package",
            Rs::R_FUNCTION { functionRestriction } => {
                use Absyn::FunctionRestriction as F;
                self.lit(match functionRestriction {
                    F::FR_NORMAL_FUNCTION { purity } => purity_str(purity),
                    F::FR_OPERATOR_FUNCTION => "operator ",
                    F::FR_PARALLEL_FUNCTION => "parallel ",
                    F::FR_KERNEL_FUNCTION => "kernel ",
                });
                "function"
            }
            Rs::R_OPERATOR => "operator",
            Rs::R_OPERATOR_RECORD => "operator record",
            Rs::R_ENUMERATION => "enumeration",
            Rs::R_PREDEFINED_INTEGER => "Integer",
            Rs::R_PREDEFINED_REAL => "Real",
            Rs::R_PREDEFINED_STRING => "String",
            Rs::R_PREDEFINED_BOOLEAN => "Boolean",
            Rs::R_PREDEFINED_ENUMERATION => "enumeration(:)",
            Rs::R_PREDEFINED_CLOCK => "",
            Rs::R_UNIONTYPE => "uniontype",
            Rs::R_METARECORD { typeVars, .. } => {
                self.text("metarecord");
                if !typeVars.is_empty() {
                    self.text("<");
                    let _ = self.iter(typeVars, Sep::Str(","), |w, tv, _| {
                        w.s(tv);
                        Ok(())
                    });
                    self.text(">");
                }
                ""
            }
            Rs::R_UNKNOWN => "*unknown*",
        };
        self.lit(s);
    }

    fn class_def(&mut self, cdef: &Absyn::ClassDef, name: &str, comments: &List<ArcStr>, file: &str) -> R {
        use Absyn::ClassDef as C;
        match cdef {
            C::PARTS {
                typeVars,
                classParts,
                ann,
                comment,
                ..
            } => {
                self.s(name);
                if !typeVars.is_empty() {
                    self.text("<");
                    self.iter(typeVars, Sep::Str(", "), |w, tv, _| {
                        w.s(tv);
                        Ok(())
                    })?;
                    self.text(">");
                }
                self.string_comment(comment);
                self.nl();
                self.iter(classParts, Sep::Str(""), |w, p, idx| w.class_part(p, idx, file))?;
                self.soft_nl();
                self.indent(2, |w| w.class_end(ann, comments, false))?;
                self.text("end ");
                self.s(name);
            }
            C::DERIVED {
                typeSpec,
                attributes,
                arguments,
                comment,
            } => {
                self.s(name);
                self.text(" = ");
                self.elem_attr(attributes);
                self.typespec(typeSpec)?;
                if !arguments.is_empty() {
                    self.text("(");
                    self.elem_args(arguments, ArgSep::Comma)?;
                    self.text(")");
                }
                self.comment_opt(comment)?;
                self.strings(comments);
            }
            C::CLASS_EXTENDS {
                baseClassName,
                modifications,
                comment,
                parts,
                ann,
            } => {
                self.text("extends ");
                self.s(baseClassName);
                if !modifications.is_empty() {
                    self.text("(");
                    self.elem_args(modifications, ArgSep::Comma)?;
                    self.text(")");
                }
                self.string_comment(comment);
                self.soft_nl();
                self.indent(2, |w| {
                    w.iter(parts, Sep::Nl, |w, p, idx| w.class_part(p, idx, file))?;
                    w.class_end(ann, comments, true)
                })?;
                self.text("end ");
                self.s(name);
            }
            C::ENUMERATION { enumLiterals, comment } => {
                self.s(name);
                self.text(" = enumeration(");
                match &**enumLiterals {
                    Absyn::EnumDef::ENUMLITERALS { enumLiterals } => {
                        self.iter(enumLiterals, Sep::Str(", "), |w, l, _| {
                            w.s(&l.literal);
                            w.comment_opt(&l.comment)
                        })?;
                    }
                    Absyn::EnumDef::ENUM_COLON => self.text(":"),
                }
                self.text(")");
                self.comment_opt(comment)?;
                self.strings(comments);
            }
            C::OVERLOAD { functionNames, comment } => {
                self.s(name);
                self.text(" = $overload(");
                self.iter(functionNames, Sep::Str(", "), |w, p, _| {
                    w.path(p);
                    Ok(())
                })?;
                self.text(")");
                self.comment_opt(comment)?;
                self.strings(comments);
            }
            C::PDER { functionName, vars, .. } => {
                self.s(name);
                self.text(" = der(");
                self.path(functionName);
                self.text(", ");
                self.iter(vars, Sep::Str(", "), |w, v, _| {
                    w.s(v);
                    Ok(())
                })?;
                self.text(")");
                self.strings(comments);
            }
        }
        Ok(())
    }

    /// The annotations and comments before `end`, in an indented block.
    fn class_end(&mut self, ann: &List<Ref<Absyn::Annotation>>, comments: &List<ArcStr>, soft_first: bool) -> R {
        if soft_first {
            self.soft_nl();
        }
        if !ann.is_empty() {
            let anns: Vec<_> = ann.into_iter().collect();
            for (i, a) in anns.iter().rev().enumerate() {
                if i > 0 {
                    self.line(";\n");
                }
                self.annotation(a)?;
            }
            self.text(";");
        }
        self.soft_nl();
        self.strings(comments);
        self.soft_nl();
        Ok(())
    }

    fn strings(&mut self, l: &List<ArcStr>) {
        for s in l {
            self.s(s);
        }
    }

    fn class_part(&mut self, p: &Absyn::ClassPart, idx: i32, file: &str) -> R {
        use Absyn::ClassPart as P;
        match p {
            P::PUBLIC { contents } => {
                if idx != 0 {
                    self.text("public");
                }
                self.soft_nl();
                self.indent(2, |w| w.element_items(contents, file))
            }
            P::PROTECTED { contents } => {
                self.line("protected\n");
                self.indent(2, |w| w.element_items(contents, file))
            }
            P::CONSTRAINTS { contents } => {
                self.line("constraint\n");
                self.indent(2, |w| w.iter(contents, Sep::Str("; "), |w, e, _| w.exp(e)))
            }
            P::EQUATIONS { contents } => self.eq_section("equation\n", contents),
            P::INITIALEQUATIONS { contents } => self.eq_section("initial equation\n", contents),
            P::ALGORITHMS { contents } => self.alg_section("algorithm\n", contents),
            P::INITIALALGORITHMS { contents } => self.alg_section("initial algorithm\n", contents),
            P::EXTERNAL {
                externalDecl: ed,
                annotation_,
            } => {
                self.nl();
                self.indent(2, |w| {
                    w.text("external ");
                    if let Some(l) = &ed.lang {
                        w.text("\"");
                        w.s(l);
                        w.text("\" ");
                    }
                    if let Some(o) = &ed.output_ {
                        w.cref(o)?;
                        w.text(" = ");
                    }
                    if let Some(f) = &ed.funcName {
                        w.s(f);
                    }
                    if !ed.args.is_empty() {
                        w.text("(");
                        w.iter(&ed.args, Sep::Str(", "), |w, e, _| w.exp(e))?;
                        w.text(")");
                    } else if ed.funcName.as_ref().is_some_and(|f| !f.is_empty()) {
                        w.text("()");
                    }
                    w.annotation_opt_space(&ed.annotation_)?;
                    w.text(";");
                    if let Some(a) = annotation_ {
                        w.indent(1, |w| {
                            w.annotation(a)?;
                            w.text(";");
                            Ok(())
                        })?;
                    }
                    Ok(())
                })
            }
        }
    }

    fn eq_section(&mut self, header: &str, eqs: &List<Ref<Absyn::EquationItem>>) -> R {
        self.line(header);
        self.indent(2, |w| {
            w.eq_items(eqs)?;
            w.nl();
            Ok(())
        })
    }

    fn alg_section(&mut self, header: &str, algs: &List<Ref<Absyn::AlgorithmItem>>) -> R {
        self.line(header);
        self.indent(2, |w| {
            w.alg_items(algs)?;
            w.nl();
            Ok(())
        })
    }

    /// Class definitions are separated from other elements by a blank line.
    fn element_items(&mut self, items: &List<Ref<Absyn::ElementItem>>, file: &str) -> R {
        let mut it = items.into_iter().peekable();
        let (mut first, mut prev_blank) = (true, false);
        while let Some(item) = it.next() {
            let blank = blank_around(item);
            if !first && !prev_blank && blank {
                self.nl();
            }
            self.element_item(item, file)?;
            if blank && it.peek().is_some() {
                self.nl();
            }
            self.nl();
            (first, prev_blank) = (false, blank);
        }
        Ok(())
    }

    fn element_item(&mut self, item: &Absyn::ElementItem, file: &str) -> R {
        match item {
            Absyn::ElementItem::ELEMENTITEM { element } => self.element(element, file),
            Absyn::ElementItem::LEXER_COMMENT { comment } => {
                self.s(comment.trim());
                Ok(())
            }
        }
    }

    fn element(&mut self, el: &Absyn::Element, file: &str) -> R {
        use Absyn::Element as E;
        match el {
            E::ELEMENT {
                finalPrefix,
                redeclareKeywords,
                innerOuter,
                specification,
                info,
                constrainClass,
            } => {
                let classdef = matches!(&**specification, Absyn::ElementSpec::CLASSDEF { .. });
                if !classdef || in_file(info, file) {
                    let (redecl, repl) = redeclare_strs(redeclareKeywords.as_ref());
                    let fin = if *finalPrefix { "final " } else { "" };
                    self.element_spec(specification, fin, redecl, repl, inner_outer_str(innerOuter), file)?;
                    if let Some(cc) = constrainClass {
                        self.constrain_class(cc)?;
                    }
                    self.text(";");
                }
            }
            E::DEFINEUNIT { name, args, .. } => {
                self.text("defineunit ");
                self.s(name);
                if !args.is_empty() {
                    self.text("(");
                    for a in args {
                        self.named_arg(a)?;
                    }
                    self.text(")");
                }
                self.text(";");
            }
            E::TEXT { optName, string, info } => {
                if in_file(info, file) {
                    self.text("/* Absyn.TEXT(SOME(\"");
                    if let Some(n) = optName {
                        self.s(n);
                    }
                    self.text("\"), \"");
                    self.s(string);
                    self.text("\", \"");
                    self.text("SOURCEINFO(\"");
                    self.s(&info.fileName);
                    self.text("\", ");
                    self.text(if info.isReadOnly { "readonly" } else { "writable" });
                    for n in [
                        info.lineNumberStart,
                        info.columnNumberStart,
                        info.lineNumberEnd,
                        info.columnNumberEnd,
                    ] {
                        self.text(", ");
                        self.int(n);
                    }
                    self.text(")\\n");
                    self.text("\"); */");
                }
            }
        }
        Ok(())
    }

    fn element_spec(
        &mut self,
        spec: &Absyn::ElementSpec,
        fin: &str,
        redecl: &str,
        repl: &str,
        io: &str,
        file: &str,
    ) -> R {
        use Absyn::ElementSpec as S;
        match spec {
            S::CLASSDEF { class_, .. } => self.class_element(class_, redecl, repl, io, "", file),
            S::EXTENDS {
                path,
                elementArg,
                annotationOpt,
            } => {
                self.text("extends ");
                self.path(path);
                let snap = self.snap();
                self.text("(");
                let m = self.out.len();
                self.elem_args(elementArg, ArgSep::Comma)?;
                if self.out.len() == m {
                    self.restore(snap);
                } else {
                    self.text(")");
                }
                self.annotation_opt_space(annotationOpt)
            }
            S::COMPONENTS {
                attributes,
                typeSpec,
                components,
            } => {
                self.s(redecl);
                self.s(fin);
                self.s(io);
                self.s(repl);
                self.elem_attr(attributes);
                self.typespec(typeSpec)?;
                self.subs(&attributes.arrayDim)?;
                self.text(" ");
                self.iter(components, Sep::Str(", "), |w, c, _| {
                    w.s(&c.component.name);
                    w.subs(&c.component.arrayDim)?;
                    if let Some(m) = &c.component.modification {
                        w.modification(m)?;
                    }
                    w.condition(&c.condition)?;
                    w.comment_opt(&c.comment)
                })
            }
            S::IMPORT { import_, comment, .. } => {
                self.text("import ");
                self.import(import_);
                self.comment_opt(comment)
            }
        }
    }

    fn import(&mut self, imp: &Absyn::Import) {
        use Absyn::Import as I;
        match imp {
            I::NAMED_IMPORT { name, path } => {
                self.s(name);
                self.text(" = ");
                self.path(path);
            }
            I::QUAL_IMPORT { path } => self.path(path),
            I::UNQUAL_IMPORT { path } => {
                self.path(path);
                self.text(".*");
            }
            I::GROUP_IMPORT { prefix, groups } => {
                self.path(prefix);
                self.text(".{");
                let _ = self.iter(groups, Sep::Str(","), |w, g, _| {
                    match g {
                        Absyn::GroupImport::GROUP_IMPORT_NAME { name } => w.s(name),
                        Absyn::GroupImport::GROUP_IMPORT_RENAME { rename, name } => {
                            w.s(rename);
                            w.text(" = ");
                            w.s(name);
                        }
                    }
                    Ok(())
                });
                self.text("}");
            }
        }
    }

    fn elem_attr(&mut self, a: &Absyn::ElementAttributes) {
        if a.flowPrefix {
            self.text("flow ");
        }
        if a.streamPrefix {
            self.text("stream ");
        }
        self.lit(match a.parallelism {
            Absyn::Parallelism::PARGLOBAL => "parglobal ",
            Absyn::Parallelism::PARLOCAL => "parlocal ",
            Absyn::Parallelism::NON_PARALLEL => "",
        });
        if matches!(a.isField, Absyn::IsField::FIELD) {
            self.text("field ");
        }
        self.lit(match a.variability {
            Absyn::Variability::VAR => "",
            Absyn::Variability::DISCRETE => "discrete ",
            Absyn::Variability::PARAM => "parameter ",
            Absyn::Variability::CONST => "constant ",
        });
        self.lit(match a.direction {
            Absyn::Direction::BIDIR => "",
            Absyn::Direction::INPUT => "input ",
            Absyn::Direction::OUTPUT => "output ",
            Absyn::Direction::INPUT_OUTPUT => "input output ",
        });
    }

    fn constrain_class(&mut self, cc: &Absyn::ConstrainClass) -> R {
        let Absyn::ElementSpec::EXTENDS { path, elementArg, .. } = &*cc.elementSpec else {
            return Ok(());
        };
        self.indent(1, |w| {
            w.text("constrainedby ");
            w.path(path);
            if !elementArg.is_empty() {
                w.text("(");
                w.elem_args(elementArg, ArgSep::Comma)?;
                w.text(")");
            }
            w.comment_opt(&cc.comment)
        })
    }

    fn condition(&mut self, cond: &Option<Ref<Absyn::Exp>>) -> R {
        match cond {
            Some(e) => self.indent(1, |w| {
                w.text("if ");
                w.exp(e)
            }),
            None => Ok(()),
        }
    }

    fn string_comment(&mut self, cmt: &Option<ArcStr>) {
        if let Some(s) = cmt {
            self.text(" ");
            self.text("\"");
            self.s(s);
            self.text("\"");
        }
    }

    fn comment_opt(&mut self, cmt: &Option<Ref<Absyn::Comment>>) -> R {
        if let Some(c) = cmt {
            self.string_comment(&c.comment);
            self.annotation_opt_space(&c.annotation_)?;
        }
        Ok(())
    }

    fn annotation_opt_space(&mut self, ann: &Option<Ref<Absyn::Annotation>>) -> R {
        if let Some(a) = ann {
            self.text(" ");
            self.annotation(a)?;
        }
        Ok(())
    }

    fn annotation(&mut self, ann: &Absyn::Annotation) -> R {
        if ann.elementArgs.is_empty() {
            self.text("annotation()");
            return Ok(());
        }
        self.line("annotation(\n");
        self.indent(2, |w| {
            w.elem_args(&ann.elementArgs, ArgSep::CommaNl)?;
            w.text(")");
            Ok(())
        })
    }

    /// Comments are not separated; the last other argument has no separator.
    fn elem_args(&mut self, args: &List<Ref<Absyn::ElementArg>>, sep: ArgSep) -> R {
        let n = args.into_iter().filter(|a| !is_arg_comment(a)).count();
        let mut i = 0;
        for a in args {
            self.elem_arg(a)?;
            if !is_arg_comment(a) {
                i += 1;
                if i < n {
                    match sep {
                        ArgSep::Comma => self.text(", "),
                        ArgSep::CommaNl => {
                            self.text(",");
                            self.nl();
                        }
                    }
                }
            }
        }
        Ok(())
    }

    fn elem_arg(&mut self, arg: &Absyn::ElementArg) -> R {
        use Absyn::ElementArg as A;
        match arg {
            A::MODIFICATION {
                finalPrefix,
                eachPrefix,
                path,
                modification,
                comment,
                ..
            } => {
                if matches!(eachPrefix, Absyn::Each::EACH) {
                    self.text("each ");
                }
                if *finalPrefix {
                    self.text("final ");
                }
                self.path(path);
                if let Some(m) = modification {
                    self.modification(m)?;
                }
                self.string_comment(comment);
            }
            A::REDECLARATION {
                finalPrefix,
                redeclareKeywords,
                eachPrefix,
                elementSpec,
                constrainClass,
                ..
            } => {
                let (redecl, repl) = redeclare_strs(Some(redeclareKeywords));
                let mut eredecl = String::from(redecl);
                if matches!(eachPrefix, Absyn::Each::EACH) {
                    eredecl.push_str("each ");
                }
                let fin = if *finalPrefix { "final " } else { "" };
                self.element_spec(elementSpec, fin, &eredecl, repl, "", "")?;
                if let Some(cc) = constrainClass {
                    self.constrain_class(cc)?;
                }
            }
            A::ELEMENTARGCOMMENT { comment } => self.abs0(|w| {
                w.text(" ");
                w.s(comment);
                Ok(())
            })?,
            A::INHERITANCEBREAK { .. } => {}
        }
        Ok(())
    }

    fn modification(&mut self, m: &Absyn::Modification) -> R {
        if !m.elementArgLst.is_empty() {
            self.text("(");
            self.elem_args(&m.elementArgLst, ArgSep::Comma)?;
            self.text(")");
        }
        if let Absyn::EqMod::EQMOD { exp, .. } = &*m.eqMod {
            self.text(" = ");
            self.exp(exp)?;
        }
        Ok(())
    }

    // ── equations and algorithms ────────────────────────────────────────────

    fn eq_items(&mut self, eqs: &List<Ref<Absyn::EquationItem>>) -> R {
        self.iter(eqs, Sep::Nl, |w, e, _| w.eq_item(e))
    }

    fn eq_item(&mut self, item: &Absyn::EquationItem) -> R {
        match item {
            Absyn::EquationItem::EQUATIONITEM { equation_, comment, .. } => {
                self.equation(equation_)?;
                self.comment_opt(comment)?;
                self.text(";");
                Ok(())
            }
            Absyn::EquationItem::EQUATIONITEMCOMMENT { comment } => self.abs0(|w| {
                w.s(comment.trim());
                Ok(())
            }),
        }
    }

    fn eq_branch(&mut self, header: &str, cond: &Absyn::Exp, body: &List<Ref<Absyn::EquationItem>>) -> R {
        self.text(header);
        self.text(" ");
        self.exp(cond)?;
        self.line(" then\n");
        self.indent(2, |w| w.eq_items(body))
    }

    /// `else` and its indented body, if the body writes anything.
    fn else_branch(&mut self, body: impl FnOnce(&mut Self) -> R) -> R {
        let snap = self.snap();
        self.line("else\n");
        let m = self.out.len();
        self.indent(2, body)?;
        if self.out.len() == m {
            self.restore(snap);
        }
        Ok(())
    }

    fn equation(&mut self, eq: &Absyn::Equation) -> R {
        use Absyn::Equation as Q;
        match eq {
            Q::EQ_IF {
                ifExp,
                equationTrueItems,
                elseIfBranches,
                equationElseItems,
            } => {
                self.eq_branch("if", ifExp, equationTrueItems)?;
                self.soft_nl();
                self.iter(elseIfBranches, Sep::Nl, |w, (c, b), _| w.eq_branch("elseif", c, b))?;
                self.soft_nl();
                self.else_branch(|w| w.eq_items(equationElseItems))?;
                self.soft_nl();
                self.text("end if");
            }
            Q::EQ_EQUALS { leftSide, rightSide } => {
                self.lhs(leftSide)?;
                self.text(" = ");
                self.exp(rightSide)?;
            }
            Q::EQ_PDE {
                leftSide,
                rightSide,
                domain,
            } => {
                self.lhs(leftSide)?;
                self.text(" = ");
                self.exp(rightSide)?;
                self.text(" indomain ");
                self.cref(domain)?;
            }
            Q::EQ_CONNECT { connector1, connector2 } => {
                self.text("connect(");
                self.cref(connector1)?;
                self.text(", ");
                self.cref(connector2)?;
                self.text(")");
            }
            Q::EQ_FOR {
                iterators,
                forEquations,
            } => {
                self.text("for ");
                self.for_iterators(iterators)?;
                self.line(" loop\n");
                self.indent(2, |w| {
                    w.eq_items(forEquations)?;
                    w.soft_nl();
                    Ok(())
                })?;
                self.text("end for");
            }
            Q::EQ_WHEN_E {
                whenExp,
                whenEquations,
                elseWhenEquations,
            } => {
                self.eq_branch("when", whenExp, whenEquations)?;
                self.soft_nl();
                self.iter(elseWhenEquations, Sep::Nl, |w, (c, b), _| w.eq_branch("elsewhen", c, b))?;
                self.soft_nl();
                self.text("end when");
            }
            Q::EQ_NORETCALL {
                functionName,
                functionArgs,
            } => {
                self.cref(functionName)?;
                self.text("(");
                self.function_args(functionArgs)?;
                self.text(")");
            }
            Q::EQ_FAILURE { equ } => {
                self.text("failure(");
                self.eq_item(equ)?;
                self.text(")");
            }
        }
        Ok(())
    }

    fn alg_items(&mut self, algs: &List<Ref<Absyn::AlgorithmItem>>) -> R {
        self.iter(algs, Sep::Nl, |w, a, _| w.alg_item(a))
    }

    fn alg_item(&mut self, item: &Absyn::AlgorithmItem) -> R {
        match item {
            Absyn::AlgorithmItem::ALGORITHMITEM {
                algorithm_, comment, ..
            } => {
                self.algorithm(algorithm_)?;
                self.comment_opt(comment)?;
                self.text(";");
                Ok(())
            }
            Absyn::AlgorithmItem::ALGORITHMITEMCOMMENT { comment } => self.abs0(|w| {
                w.s(comment.trim());
                Ok(())
            }),
        }
    }

    fn alg_branch(&mut self, header: &str, cond: &Absyn::Exp, body: &List<Ref<Absyn::AlgorithmItem>>, exec: &str) -> R {
        self.text(header);
        self.text(" ");
        self.exp(cond)?;
        self.text(" ");
        self.text(exec);
        self.soft_nl();
        self.indent(2, |w| w.alg_items(body))
    }

    fn alg_loop(&mut self, kw: &str, iterators: &Absyn::ForIterators, body: &List<Ref<Absyn::AlgorithmItem>>) -> R {
        self.text(kw);
        self.text(" ");
        self.for_iterators(iterators)?;
        self.line(" loop\n");
        self.indent(2, |w| {
            w.alg_items(body)?;
            w.soft_nl();
            Ok(())
        })?;
        self.text("end ");
        self.text(kw);
        Ok(())
    }

    fn algorithm(&mut self, alg: &Absyn::Algorithm) -> R {
        use Absyn::Algorithm as A;
        match alg {
            A::ALG_ASSIGN { assignComponent, value } => {
                self.lhs(assignComponent)?;
                self.text(" := ");
                self.exp(value)?;
            }
            A::ALG_IF {
                ifExp,
                trueBranch,
                elseIfAlgorithmBranch,
                elseBranch,
            } => {
                self.alg_branch("if", ifExp, trueBranch, "then")?;
                self.soft_nl();
                self.iter(elseIfAlgorithmBranch, Sep::Nl, |w, (c, b), _| {
                    w.alg_branch("elseif", c, b, "then")
                })?;
                self.soft_nl();
                self.else_branch(|w| w.alg_items(elseBranch))?;
                self.soft_nl();
                self.text("end if");
            }
            A::ALG_FOR { iterators, forBody } => self.alg_loop("for", iterators, forBody)?,
            A::ALG_PARFOR { iterators, parforBody } => self.alg_loop("parfor", iterators, parforBody)?,
            A::ALG_WHILE { boolExpr, whileBody } => {
                self.alg_branch("while", boolExpr, whileBody, "loop")?;
                self.soft_nl();
                self.text("end while");
            }
            A::ALG_WHEN_A {
                boolExpr,
                whenBody,
                elseWhenAlgorithmBranch,
            } => {
                self.alg_branch("when", boolExpr, whenBody, "then")?;
                self.soft_nl();
                self.iter(elseWhenAlgorithmBranch, Sep::Nl, |w, (c, b), _| {
                    w.alg_branch("elsewhen", c, b, "then")
                })?;
                self.soft_nl();
                self.text("end when");
            }
            A::ALG_NORETCALL {
                functionCall,
                functionArgs,
            } => {
                self.cref(functionCall)?;
                self.text("(");
                self.function_args(functionArgs)?;
                self.text(")");
            }
            A::ALG_RETURN => self.text("return"),
            A::ALG_BREAK => self.text("break"),
            A::ALG_CONTINUE => self.text("continue"),
            A::ALG_FAILURE { equ } => {
                self.text("failure(");
                if equ.is_empty() {
                    self.text("...");
                } else {
                    self.alg_items(equ)?;
                }
                self.text(")");
            }
            A::ALG_TRY { body, elseBody } => {
                self.line("try\n");
                self.indent(2, |w| {
                    w.alg_items(body)?;
                    w.soft_nl();
                    Ok(())
                })?;
                self.line("else\n");
                self.indent(2, |w| {
                    w.alg_items(elseBody)?;
                    w.soft_nl();
                    Ok(())
                })?;
                self.text("end try;");
            }
        }
        Ok(())
    }

    // ── expressions ─────────────────────────────────────────────────────────

    fn lhs(&mut self, e: &Absyn::Exp) -> R {
        if let Absyn::Exp::IFEXP { .. } = e {
            self.text("(");
            self.exp(e)?;
            self.text(")");
            Ok(())
        } else {
            self.exp(e)
        }
    }

    fn exp(&mut self, e: &Absyn::Exp) -> R {
        use Absyn::Exp as E;
        match e {
            E::INTEGER { value } => self.int(*value),
            E::REAL { value } => self.s(value),
            E::CREF { componentRef } => self.cref(componentRef)?,
            E::STRING { value } => {
                self.text("\"");
                self.abs0(|w| {
                    w.s(value);
                    Ok(())
                })?;
                self.text("\"");
            }
            E::BOOL { value } => self.text(if *value { "true" } else { "false" }),
            E::BINARY { exp1, op, exp2 } | E::LBINARY { exp1, op, exp2 } | E::RELATION { exp1, op, exp2 } => {
                self.exp(exp1)?;
                self.text(op_str(op));
                self.exp(exp2)?;
            }
            E::UNARY { op, exp } => {
                self.text(op_str(op));
                self.exp(exp)?;
            }
            E::LUNARY { op, exp } => {
                self.text(op_str(op));
                self.text(" ");
                self.exp(exp)?;
            }
            E::IFEXP {
                ifExp,
                trueBranch,
                elseBranch,
                elseIfBranch,
            } => {
                self.text("if ");
                self.exp(ifExp)?;
                self.text(" then ");
                self.exp(trueBranch)?;
                self.iter(elseIfBranch, Sep::Nl, |w, (c, b), _| {
                    w.indent(1, |w| {
                        w.text("elseif ");
                        w.exp(c)?;
                        w.text(" then ");
                        w.exp(b)
                    })
                })?;
                self.text(" else ");
                self.exp(elseBranch)?;
            }
            E::CALL {
                function_,
                functionArgs,
                typeVars,
            } => {
                if let Absyn::ComponentRef::CREF_IDENT { name, .. } = &**function_
                    && name.as_str() == "$array"
                {
                    self.text("{");
                    self.function_args(functionArgs)?;
                    self.text("}");
                    return Ok(());
                }
                self.cref(function_)?;
                if !typeVars.is_empty() {
                    self.text("<");
                    self.iter(typeVars, Sep::Str(", "), |w, p, _| {
                        w.path(p);
                        Ok(())
                    })?;
                    self.text(">");
                }
                self.text("(");
                self.function_args(functionArgs)?;
                self.text(")");
            }
            E::PARTEVALFUNCTION {
                function_,
                functionArgs,
            } => {
                self.text("function ");
                self.cref(function_)?;
                self.text("(");
                self.function_args(functionArgs)?;
                self.text(")");
            }
            E::ARRAY { arrayExp } => {
                self.text("{");
                self.exps(arrayExp)?;
                self.text("}");
            }
            E::MATRIX { matrix } => {
                self.text("[");
                self.iter(matrix, Sep::Str("; "), |w, row, _| w.exps(row))?;
                self.text("]");
            }
            E::RANGE { start, step, stop } => {
                self.exp(start)?;
                self.text(":");
                if let Some(s) = step {
                    self.exp(s)?;
                    self.text(":");
                }
                self.exp(stop)?;
            }
            E::TUPLE { expressions } => {
                self.text("(");
                for (i, e) in expressions.into_iter().enumerate() {
                    if i > 0 {
                        self.text(", ");
                    }
                    let m = self.out.len();
                    self.exp(e)?;
                    if self.out.len() == m {
                        self.text("");
                    }
                }
                self.text(")");
            }
            E::END => self.text("end"),
            E::CODE { code } => {
                self.text("$Code(");
                self.code(code)?;
                self.text(")");
            }
            E::AS { id, exp } => {
                self.s(id);
                self.text(" as ");
                self.exp(exp)?;
            }
            E::CONS { head, rest } => {
                self.exp(head)?;
                self.text(" :: ");
                self.exp(rest)?;
            }
            E::MATCHEXP {
                matchTy,
                inputExp,
                localDecls,
                cases,
                comment,
            } => self.match_exp(matchTy, inputExp, localDecls, cases, comment)?,
            E::LIST { exps } => {
                self.text("{");
                self.exps(exps)?;
                self.text("}");
            }
            E::DOT { exp, index } => {
                self.text("(");
                self.exp(exp)?;
                self.text(").");
                self.exp(index)?;
            }
            E::EXPRESSIONCOMMENT {
                commentsBefore,
                exp,
                commentsAfter,
            } => {
                self.abs0(|w| {
                    w.strings(commentsBefore);
                    Ok(())
                })?;
                self.exp(exp)?;
                self.abs0(|w| {
                    w.strings(commentsAfter);
                    Ok(())
                })?;
            }
            E::SUBSCRIPTED_EXP { exp, subscripts } => {
                self.text("(");
                self.exp(exp)?;
                self.text(")[");
                self.subs(subscripts)?;
                self.text("]");
            }
            E::BREAK => self.text("break"),
            E::UNITFUL_LITERAL { value, unit } => {
                self.exp(value)?;
                self.text("'");
                self.s(unit);
                self.text("'");
            }
        }
        Ok(())
    }

    fn exps(&mut self, l: &List<Ref<Absyn::Exp>>) -> R {
        self.iter(l, Sep::Str(", "), |w, e, _| w.exp(e))
    }

    fn function_args(&mut self, fa: &Absyn::FunctionArgs) -> R {
        match fa {
            Absyn::FunctionArgs::FUNCTIONARGS { args, argNames } => {
                let m = self.out.len();
                self.exps(args)?;
                if self.out.len() > m && !argNames.is_empty() {
                    self.text(", ");
                }
                self.iter(argNames, Sep::Str(", "), |w, a, _| w.named_arg(a))
            }
            Absyn::FunctionArgs::FOR_ITER_FARG {
                exp,
                iterType,
                iterators,
            } => {
                self.exp(exp)?;
                self.text(" ");
                if matches!(iterType, Absyn::ReductionIterType::THREAD) {
                    self.text("threaded ");
                }
                self.text("for ");
                self.for_iterators(iterators)
            }
        }
    }

    fn named_arg(&mut self, a: &Absyn::NamedArg) -> R {
        self.s(&a.argName);
        self.text(" = ");
        self.exp(&a.argValue)
    }

    fn for_iterators(&mut self, iters: &Absyn::ForIterators) -> R {
        self.iter(iters, Sep::Str(", "), |w, i, _| {
            w.s(&i.name);
            if let Some(g) = &i.guardExp {
                w.indent(1, |w| {
                    w.text("guard ");
                    w.exp(g)
                })?;
            }
            if let Some(r) = &i.range {
                w.indent(1, |w| {
                    w.text("in ");
                    w.exp(r)
                })?;
            }
            Ok(())
        })
    }

    fn match_exp(
        &mut self,
        ty: &Absyn::MatchType,
        input: &Absyn::Exp,
        locals: &List<Ref<Absyn::ElementItem>>,
        cases: &List<Ref<Absyn::Case>>,
        comment: &Option<ArcStr>,
    ) -> R {
        let ty = match ty {
            Absyn::MatchType::MATCH => "match",
            Absyn::MatchType::MATCHCONTINUE => "matchcontinue",
        };
        self.text(ty);
        self.text(" ");
        self.exp(input)?;
        self.soft_nl();
        if !locals.is_empty() {
            self.line("  local\n");
            self.indent(4, |w| {
                w.iter(locals, Sep::Nl, |w, d, _| w.element_item(d, ""))?;
                w.soft_nl();
                w.nl();
                Ok(())
            })?;
        }
        self.soft_nl();
        self.indent(2, |w| {
            w.iter(cases, Sep::Blank, |w, c, _| w.match_case(c))?;
            w.string_comment(comment);
            w.soft_nl();
            Ok(())
        })?;
        self.text("end ");
        self.text(ty);
        Ok(())
    }

    fn match_case(&mut self, c: &Absyn::Case) -> R {
        let (class_part, result) = match c {
            Absyn::Case::CASE {
                pattern,
                patternGuard,
                classPart,
                result,
                comment,
                ..
            } => {
                self.text("case ");
                self.exp(pattern)?;
                self.text(" ");
                if let Some(g) = patternGuard {
                    self.text("guard ");
                    self.exp(g)?;
                    self.text(" ");
                }
                self.string_comment(comment);
                (classPart, result)
            }
            Absyn::Case::ELSE {
                classPart,
                result,
                comment,
                ..
            } => {
                self.text("else ");
                self.string_comment(comment);
                (classPart, result)
            }
        };
        let body = match &**class_part {
            Absyn::ClassPart::EQUATIONS { contents } if !contents.is_empty() => {
                self.line("\n");
                self.line("  equation\n");
                self.indent(4, |w| w.eq_items(contents))?;
                true
            }
            Absyn::ClassPart::ALGORITHMS { contents } if !contents.is_empty() => {
                self.line("\n");
                self.line("  algorithm\n");
                self.indent(4, |w| w.alg_items(contents))?;
                true
            }
            _ => false,
        };
        if body {
            self.line("\n");
            self.line("  then\n");
            self.indent(4, |w| w.exp(result))?;
        } else {
            self.text("then ");
            self.exp(result)?;
        }
        self.text(";");
        Ok(())
    }

    fn code(&mut self, c: &Absyn::CodeNode) -> R {
        use Absyn::CodeNode as C;
        match c {
            C::C_TYPENAME { path } => self.path(path),
            C::C_VARIABLENAME { componentRef } => self.cref(componentRef)?,
            C::C_CONSTRAINTSECTION {
                boolean,
                equationItemLst,
            } => {
                if *boolean {
                    self.text("initial ");
                }
                self.line("constraint\n");
                self.indent(2, |w| w.eq_items(equationItemLst))?;
            }
            C::C_EQUATIONSECTION {
                boolean,
                equationItemLst,
            } => {
                if *boolean {
                    self.text("initial ");
                }
                self.line("equation\n");
                self.indent(2, |w| w.eq_items(equationItemLst))?;
            }
            C::C_ALGORITHMSECTION {
                boolean,
                algorithmItemLst,
            } => {
                if *boolean {
                    self.text("initial ");
                }
                self.line("algorithm\n");
                self.indent(2, |w| w.alg_items(algorithmItemLst))?;
            }
            C::C_ELEMENT { element } => self.element(element, "")?,
            C::C_EXPRESSION { exp } => self.exp(exp)?,
            C::C_MODIFICATION { modification } => self.modification(modification)?,
        }
        Ok(())
    }

    fn cref(&mut self, mut c: &Absyn::ComponentRef) -> R {
        use Absyn::ComponentRef as C;
        loop {
            match c {
                C::CREF_QUAL {
                    name,
                    subscripts,
                    componentRef,
                } => {
                    self.s(name);
                    self.subs(subscripts)?;
                    self.text(".");
                    c = componentRef;
                }
                C::CREF_IDENT { name, subscripts } => {
                    self.s(name);
                    return self.subs(subscripts);
                }
                C::CREF_FULLYQUALIFIED { componentRef } => {
                    self.text(".");
                    c = componentRef;
                }
                C::WILD => return Ok(()),
                C::ALLWILD => {
                    self.text("__");
                    return Ok(());
                }
            }
        }
    }

    fn path(&mut self, mut p: &Absyn::Path) {
        loop {
            match p {
                Absyn::Path::FULLYQUALIFIED { path } => {
                    self.text(".");
                    p = path;
                }
                Absyn::Path::QUALIFIED { name, path } => {
                    self.s(name);
                    self.text(if self.modelica_output { "__" } else { "." });
                    p = path;
                }
                Absyn::Path::IDENT { name } => {
                    self.s(name);
                    return;
                }
            }
        }
    }

    fn typespec(&mut self, ts: &Absyn::TypeSpec) -> R {
        let dims = match ts {
            Absyn::TypeSpec::TPATH { path, arrayDim } => {
                self.path(path);
                arrayDim
            }
            Absyn::TypeSpec::TCOMPLEX {
                path,
                typeSpecs,
                arrayDim,
            } => {
                self.path(path);
                self.text("<");
                self.iter(typeSpecs, Sep::Str(", "), |w, t, _| w.typespec(t))?;
                self.text(">");
                arrayDim
            }
        };
        match dims {
            Some(d) => self.subs(d),
            None => Ok(()),
        }
    }

    fn subs(&mut self, subs: &List<Ref<Absyn::Subscript>>) -> R {
        if subs.is_empty() {
            return Ok(());
        }
        self.text("[");
        self.iter(subs, Sep::Str(", "), |w, s, _| match &**s {
            Absyn::Subscript::NOSUB => {
                w.text(":");
                Ok(())
            }
            Absyn::Subscript::SUBSCRIPT { subscript } => w.exp(subscript),
        })?;
        self.text("]");
        Ok(())
    }
}

fn in_file(info: &SourceInfo, file: &str) -> bool {
    file.is_empty() || info.fileName.as_str() == file
}

fn blank_around(item: &Absyn::ElementItem) -> bool {
    let Absyn::ElementItem::ELEMENTITEM { element } = item else {
        return false;
    };
    let Absyn::Element::ELEMENT { specification, .. } = &**element else {
        return false;
    };
    let Absyn::ElementSpec::CLASSDEF { class_, .. } = &**specification else {
        return false;
    };
    matches!(
        &*class_.body,
        Absyn::ClassDef::PARTS { .. } | Absyn::ClassDef::CLASS_EXTENDS { .. }
    )
}

fn is_arg_comment(a: &Absyn::ElementArg) -> bool {
    matches!(a, Absyn::ElementArg::ELEMENTARGCOMMENT { .. })
}

fn redeclare_strs(r: Option<&Absyn::RedeclareKeywords>) -> (&'static str, &'static str) {
    match r {
        Some(Absyn::RedeclareKeywords::REDECLARE) => ("redeclare ", ""),
        Some(Absyn::RedeclareKeywords::REPLACEABLE) => ("", "replaceable "),
        Some(Absyn::RedeclareKeywords::REDECLARE_REPLACEABLE) => ("redeclare ", "replaceable "),
        None => ("", ""),
    }
}

fn inner_outer_str(io: &Absyn::InnerOuter) -> &'static str {
    match io {
        Absyn::InnerOuter::INNER => "inner ",
        Absyn::InnerOuter::OUTER => "outer ",
        Absyn::InnerOuter::INNER_OUTER => "inner outer ",
        Absyn::InnerOuter::NOT_INNER_OUTER => "",
    }
}

fn purity_str(p: &Absyn::FunctionPurity) -> &'static str {
    match p {
        Absyn::FunctionPurity::PURE => "pure ",
        Absyn::FunctionPurity::IMPURE => "impure ",
        Absyn::FunctionPurity::NO_PURITY => "",
    }
}

fn op_str(op: &Absyn::Operator) -> &'static str {
    use Absyn::Operator as O;
    match op {
        O::ADD => " + ",
        O::SUB => " - ",
        O::MUL => "*",
        O::DIV => "/",
        O::POW => "^",
        O::UPLUS => "+",
        O::UMINUS => "-",
        O::ADD_EW => " .+ ",
        O::SUB_EW => " .- ",
        O::MUL_EW => ".*",
        O::DIV_EW => "./",
        O::POW_EW => ".^",
        O::UPLUS_EW => " .+ ",
        O::UMINUS_EW => " .- ",
        O::AND => " and ",
        O::OR => " or ",
        O::NOT => "not",
        O::LESS => " < ",
        O::LESSEQ => " <= ",
        O::GREATER => " > ",
        O::GREATEREQ => " >= ",
        O::EQUAL => " == ",
        O::NEQUAL => " <> ",
    }
}
