//! Names, types and temporary variables of the C++ code.

use arcstr::ArcStr;
use metamodelica::{List, Ref, Result};
use openmodelica_ast::Absyn;
use openmodelica_codegen_util::SimCodeCodegenUtil as U;
use openmodelica_frontend_dump::{ClassInfUtil, TypesDump};
use openmodelica_frontend_types::{ClassInf, DAE};
use openmodelica_simcode_types::SimCode;
use openmodelica_simcode_types::SimCodeFunction::Context;
use openmodelica_simcode_types::SimCodeVar;
use openmodelica_tpl::Tpl::{TextWriter, push_int};
use openmodelica_util::{Flags, System};
use std::format;

use DAE::ComponentRef as Cr;

/// The model, and the functions and declarations that the code of the
/// expressions adds to the class it is generated for.
pub(crate) struct Gen<'a> {
    pub sc: &'a Ref<SimCode::SimCode>,
    pub scalarize: bool,
    pub funcs: TextWriter,
    pub decl: TextWriter,
    /// The class of the functions in `funcs`.
    pub ns: String,
}

impl<'a> Gen<'a> {
    pub fn new(sc: &'a Ref<SimCode::SimCode>) -> Result<Self> {
        Ok(Gen {
            sc,
            scalarize: Flags::isSet(Flags::NF_SCALARIZE.clone())?,
            funcs: TextWriter::buffer(),
            decl: TextWriter::buffer(),
            ns: String::new(),
        })
    }

    pub fn with_buffers(&self, ns: &str) -> Gen<'a> {
        Gen {
            sc: self.sc,
            scalarize: self.scalarize,
            funcs: TextWriter::buffer(),
            decl: TextWriter::buffer(),
            ns: ns.to_string(),
        }
    }
}

/// Adds an internal error that names the construct and fails the code
/// generation.
#[track_caller]
pub(crate) fn unsupported<T>(msg: String) -> Result<T> {
    let loc = std::panic::Location::caller();
    let _ = openmodelica_util::Error::addInternalError(
        ArcStr::from(msg.as_str()),
        metamodelica::SourceInfo {
            fileName: ArcStr::from(loc.file()),
            isReadOnly: false,
            lineNumberStart: loc.line() as i32,
            columnNumberStart: loc.column() as i32,
            lineNumberEnd: loc.line() as i32,
            columnNumberEnd: loc.column() as i32,
            lastModification: metamodelica::OrderedFloat(0.0),
        },
    );
    Err("C++ code generation failed")
}

pub(crate) fn exp_str(e: &Ref<DAE::Exp>) -> Result<ArcStr> {
    openmodelica_frontend_dump::ExpressionBasics::dumpExpStr(e.clone(), arcstr::literal!("\""))
}

pub(crate) fn push_i(out: &mut String, i: impl Into<i64>) {
    push_int(out, i.into());
}

pub(crate) fn istr(i: impl Into<i64>) -> String {
    let mut s = String::new();
    push_int(&mut s, i.into());
    s
}

pub(crate) fn push_ident(out: &mut String, ident: &ArcStr) {
    if ident.starts_with('\'') || ident.contains('$') {
        out.push_str(&System::unquoteIdentifier(ident.clone()));
    } else {
        out.push_str(ident);
    }
}

fn push_path_ident(out: &mut String, name: &ArcStr) {
    if !name.bytes().any(|b| matches!(b, b'.' | b'_' | b'\'' | b'$')) {
        out.push_str(name);
        return;
    }
    let dots = if name.starts_with('\'') {
        name.to_string()
    } else {
        name.replace('.', "_")
    };
    push_ident(out, &ArcStr::from(dots.replace('_', "__")));
}

pub(crate) fn push_underscore_path(out: &mut String, mut p: &Absyn::Path) {
    loop {
        match p {
            Absyn::Path::QUALIFIED { name, path } => {
                push_path_ident(out, name);
                out.push('_');
                p = path;
            }
            Absyn::Path::IDENT { name } => return push_path_ident(out, name),
            Absyn::Path::FULLYQUALIFIED { path } => p = path,
        }
    }
}

pub(crate) fn underscore_path(p: &Absyn::Path) -> String {
    let mut s = String::new();
    push_underscore_path(&mut s, p);
    s
}

pub(crate) fn push_dot_path(out: &mut String, mut p: &Absyn::Path) {
    loop {
        match p {
            Absyn::Path::QUALIFIED { name, path } => {
                out.push_str(name);
                out.push('.');
                p = path;
            }
            Absyn::Path::IDENT { name } => return out.push_str(name),
            Absyn::Path::FULLYQUALIFIED { path } => p = path,
        }
    }
}

pub(crate) fn dot_path(p: &Absyn::Path) -> String {
    let mut s = String::new();
    push_dot_path(&mut s, p);
    s
}

/// Writes the items with a separator; an item that writes nothing is left
/// out with its separator, as in a template iteration.
pub(crate) fn push_sep<T>(
    out: &mut String,
    items: impl IntoIterator<Item = T>,
    sep: &str,
    mut f: impl FnMut(&mut String, T) -> Result<()>,
) -> Result<()> {
    let mut first = true;
    for item in items {
        let len = out.len();
        if !first {
            out.push_str(sep);
        }
        let start = out.len();
        f(out, item)?;
        if out.len() == start {
            out.truncate(len);
        } else {
            first = false;
        }
    }
    Ok(())
}

pub(crate) fn is_function_context(ctx: &Context) -> bool {
    matches!(ctx, Context::FUNCTION_CONTEXT { .. })
}

pub(crate) fn is_algloop(ctx: &Context) -> bool {
    matches!(
        ctx,
        Context::ALGLOOP_CONTEXT {
            genInitialisation: false,
            ..
        }
    )
}

/// `_system->` in an algebraic loop.
pub(crate) fn context_system(ctx: &Context) -> &'static str {
    if is_algloop(ctx) { "_system->" } else { "" }
}

pub(crate) fn push_context_fun_name(out: &mut String, name: &str, ctx: &Context) {
    if !is_function_context(ctx) {
        out.push_str("_functions->");
    }
    out.push_str(name);
}

impl Gen<'_> {
    pub fn push_cref(&self, out: &mut String, cr: &Cr) {
        match cr {
            Cr::CREF_IDENT { ident, .. } if ident == "time" => out.push_str("_simTime"),
            Cr::WILD => {}
            _ => {
                out.push('_');
                self.push_cref_to_cstr(out, cr);
            }
        }
    }

    pub fn cref(&self, cr: &Cr) -> String {
        let mut s = String::new();
        self.push_cref(&mut s, cr);
        s
    }

    pub fn push_local_cref(&self, out: &mut String, cr: &Cr) {
        match cr {
            Cr::CREF_IDENT { ident, .. } if ident == "time" => out.push_str("_simTime"),
            Cr::CREF_IDENT { ident, .. } if ident == "__HOM_LAMBDA" => out.push_str("1.0"),
            Cr::WILD => {}
            _ => self.push_cref_to_cstr(out, cr),
        }
    }

    pub fn push_cref_to_cstr(&self, out: &mut String, mut cr: &Cr) {
        loop {
            match cr {
                Cr::CREF_IDENT {
                    ident, subscriptLst, ..
                } => {
                    push_ident(out, ident);
                    out.push('_');
                    if self.scalarize && !subscriptLst.is_empty() {
                        out.push('(');
                        self.push_cstr_subscripts(out, subscriptLst, ",");
                        out.push(')');
                    }
                    return;
                }
                Cr::CREF_QUAL {
                    ident,
                    subscriptLst,
                    componentRef,
                    ..
                } => {
                    push_ident(out, ident);
                    if self.scalarize {
                        self.push_cstr_subscripts(out, subscriptLst, "$c");
                    }
                    out.push_str("_P_");
                    cr = componentRef;
                }
                Cr::WILD => return,
                _ => return out.push_str("CREF_NOT_IDENT_OR_QUAL"),
            }
        }
    }

    pub fn cref_to_cstr(&self, cr: &Cr) -> String {
        let mut s = String::new();
        self.push_cref_to_cstr(&mut s, cr);
        s
    }

    fn push_cstr_subscripts(&self, out: &mut String, subs: &List<Ref<DAE::Subscript>>, sep: &str) {
        let _ = push_sep(out, subs.iter(), sep, |out, s| {
            self.push_cstr_subscript(out, s);
            Ok(())
        });
    }

    fn push_cstr_subscript(&self, out: &mut String, s: &DAE::Subscript) {
        use DAE::Exp as E;
        match s {
            DAE::Subscript::SLICE { exp } if matches!(&**exp, E::ICONST { .. }) => {
                if let E::ICONST { integer } = &**exp {
                    push_i(out, *integer);
                }
            }
            DAE::Subscript::WHOLEDIM => out.push_str("WHOLEDIM"),
            DAE::Subscript::INDEX { exp } => match &**exp {
                E::ICONST { integer } => push_i(out, *integer),
                E::ENUM_LITERAL { index, .. } => push_i(out, *index),
                E::CREF { componentRef, .. } => self.push_cref_to_cstr(out, componentRef),
                _ => {}
            },
            _ => out.push_str("UNKNOWN_SUBSCRIPT"),
        }
    }

    pub fn push_cref_to_cstr_for_array(&self, out: &mut String, mut cr: &Cr) {
        loop {
            match cr {
                Cr::CREF_IDENT { ident, .. } => {
                    push_ident(out, ident);
                    return out.push('_');
                }
                Cr::CREF_QUAL {
                    ident,
                    subscriptLst,
                    componentRef,
                    ..
                } => {
                    push_ident(out, ident);
                    if self.scalarize {
                        self.push_cstr_subscripts(out, subscriptLst, "$c");
                    }
                    out.push_str("_P_");
                    cr = componentRef;
                }
                Cr::WILD => return out.push(' '),
                _ => return out.push_str("CREF_NOT_IDENT_OR_QUAL"),
            }
        }
    }

    pub fn push_cref_to_cstr1(&self, out: &mut String, mut cr: &Cr) {
        loop {
            match cr {
                Cr::CREF_IDENT { ident, .. } => {
                    push_ident(out, ident);
                    return out.push('_');
                }
                Cr::CREF_QUAL {
                    ident,
                    subscriptLst,
                    componentRef,
                    ..
                } => {
                    push_ident(out, ident);
                    self.push_cstr_subscripts(out, subscriptLst, "$c");
                    out.push_str("_P_");
                    cr = componentRef;
                }
                Cr::WILD => return out.push(' '),
                _ => return out.push_str("CREF_NOT_IDENT_OR_QUAL"),
            }
        }
    }

    pub fn push_arraycref(&self, out: &mut String, cr: &Cr) {
        match cr {
            Cr::CREF_IDENT { ident, .. } if ident == "xloc" => push_cref_str(out, cr),
            Cr::CREF_IDENT { ident, .. } if ident == "time" => out.push_str("_simTime"),
            Cr::WILD => {}
            _ => {
                out.push('_');
                self.push_cref_to_cstr1(out, cr);
            }
        }
    }

    pub fn arraycref(&self, cr: &Cr) -> String {
        let mut s = String::new();
        self.push_arraycref(&mut s, cr);
        s
    }

    pub fn arraycref2(&self, cr: &Cr) -> (String, Option<usize>) {
        let mut s = String::new();
        match cr {
            Cr::CREF_IDENT { ident, .. } if ident == "xloc" => push_cref_str(&mut s, cr),
            Cr::CREF_IDENT { ident, .. } if ident == "time" => s.push_str("_simTime"),
            Cr::WILD => {}
            _ => {
                s.push('_');
                self.push_cref_to_cstr_for_array(&mut s, cr);
                return (s, last_ident_subs(cr));
            }
        }
        (s, None)
    }

    pub fn push_cref_for_set_variables(&self, out: &mut String, cr: &Cr) {
        if !matches!(cr, Cr::CREF_QUAL { ident, .. } if ident == "$DER") {
            self.push_cref(out, cr);
        }
    }

    pub fn push_array_cref_cstr(&self, out: &mut String, cr: &Cr, ctx: &Context) {
        out.push_str(if is_algloop(ctx) { "_system->_" } else { "_" });
        self.push_cref_to_cstr_for_array(out, cr);
    }

    pub fn push_context_array_cref(&self, out: &mut String, mut cr: &Cr, ctx: &Context) {
        while let Cr::CREF_QUAL {
            ident, componentRef, ..
        } = cr
        {
            if ident != "$START" {
                break;
            }
            cr = componentRef;
        }
        if is_function_context(ctx) {
            push_array_cref_str(out, cr);
        } else {
            self.push_array_cref_cstr(out, cr, ctx);
        }
    }

    pub fn push_context_cref(&self, out: &mut String, cr: &Ref<Cr>, ctx: &Context) -> Result<()> {
        if is_function_context(ctx) {
            push_cref_str(out, cr);
            Ok(())
        } else {
            self.push_cref1(out, cr, ctx)
        }
    }

    pub fn context_cref(&self, cr: &Ref<Cr>, ctx: &Context) -> Result<String> {
        let mut s = String::new();
        self.push_context_cref(&mut s, cr, ctx)?;
        Ok(s)
    }

    pub fn push_cref1(&self, out: &mut String, cr: &Ref<Cr>, ctx: &Context) -> Result<()> {
        match &**cr {
            Cr::CREF_QUAL {
                ident, componentRef, ..
            } if ident == "$PRE" => {
                out.push_str("_discrete_events->pre(");
                self.push_cref1(out, componentRef, ctx)?;
                out.push(')');
                Ok(())
            }
            Cr::CREF_IDENT { ident, .. } if ident == "time" => {
                out.push_str(if is_algloop(ctx) {
                    "_system->_simTime"
                } else {
                    "_simTime"
                });
                Ok(())
            }
            Cr::CREF_QUAL {
                ident, componentRef, ..
            } if ident == "$START" => self.push_representation_cref(out, componentRef, ctx),
            _ => self.push_representation_cref(out, cr, ctx),
        }
    }

    pub fn push_representation_cref(&self, out: &mut String, cr: &Ref<Cr>, ctx: &Context) -> Result<()> {
        if is_function_context(ctx) {
            push_cref_str(out, cr);
            return Ok(());
        }
        use openmodelica_backend_types::BackendDAE::VarKind as K;
        let var = U::cref2simvar(cr.clone(), self.sc)?;
        let jac = |out: &mut String, what: &str| -> Result<()> {
            out.push_str(context_system(ctx));
            out.push('_');
            out.push_str(var.matrixName.as_ref().ok_or("getOption")?);
            out.push_str(what);
            push_i(out, var.index);
            out.push(')');
            Ok(())
        };
        match &var.varKind {
            K::DAE_RESIDUAL_VAR => {
                out.push_str("__daeResidual[");
                push_i(out, var.index);
                out.push(']');
            }
            K::JAC_VAR => jac(out, "jac_y(")?,
            K::JAC_TMP_VAR => jac(out, "jac_tmp(")?,
            K::SEED_VAR => jac(out, "jac_x(")?,
            K::VARIABLE => {
                if var.index == -2 {
                    self.push_local_cref(out, cr);
                } else {
                    match ctx {
                        Context::ALGLOOP_CONTEXT {
                            genInitialisation: false,
                            genJacobian: false,
                        } => {
                            out.push_str("_system->");
                            self.push_cref(out, cr);
                        }
                        Context::ALGLOOP_CONTEXT {
                            genInitialisation: false,
                            genJacobian: true,
                        } => {
                            out.push_str("_system->_");
                            self.push_cref_to_cstr(out, cr);
                        }
                        Context::JACOBIAN_CONTEXT { .. } => {
                            out.push('_');
                            self.push_cref_to_cstr(out, cr);
                        }
                        _ => self.push_cref(out, cr),
                    }
                }
            }
            _ => {
                out.push_str(context_system(ctx));
                self.push_cref(out, cr);
            }
        }
        Ok(())
    }
}

fn last_ident_subs(mut cr: &Cr) -> Option<usize> {
    loop {
        match cr {
            Cr::CREF_IDENT { subscriptLst, .. } => return Some(subscriptLst.len() as usize),
            Cr::CREF_QUAL { componentRef, .. } => cr = componentRef,
            _ => return None,
        }
    }
}

pub(crate) fn push_cref_str(out: &mut String, mut cr: &Cr) {
    loop {
        match cr {
            Cr::CREF_IDENT {
                ident, subscriptLst, ..
            } => {
                if ident == "xloc" {
                    out.push_str("__xd");
                } else if ident == "time" {
                    return out.push_str("_simTime");
                } else {
                    push_ident(out, ident);
                    out.push('_');
                }
                return push_subscripts_str(out, subscriptLst, "(", ")");
            }
            Cr::CREF_QUAL {
                ident,
                subscriptLst,
                componentRef,
                ..
            } => {
                push_ident(out, ident);
                out.push('_');
                push_subscripts_str(out, subscriptLst, "(", ")");
                out.push('.');
                cr = componentRef;
            }
            _ => return out.push_str("CREF_NOT_IDENT_OR_QUAL"),
        }
    }
}

pub(crate) fn cref_str(cr: &Cr) -> String {
    let mut s = String::new();
    push_cref_str(&mut s, cr);
    s
}

fn push_subscripts_str(out: &mut String, subs: &List<Ref<DAE::Subscript>>, open: &str, close: &str) {
    if subs.is_empty() {
        return;
    }
    out.push_str(open);
    let _ = push_sep(out, subs.iter(), ",", |out, s| {
        push_subscript_str(out, s);
        Ok(())
    });
    out.push_str(close);
}

fn push_subscript_str(out: &mut String, s: &DAE::Subscript) {
    use DAE::Exp as E;
    match s {
        DAE::Subscript::SLICE { exp } if matches!(&**exp, E::ICONST { .. }) => {
            if let E::ICONST { integer } = &**exp {
                push_i(out, *integer);
            }
        }
        DAE::Subscript::WHOLEDIM => out.push_str("WHOLEDIM"),
        DAE::Subscript::INDEX { exp } => match &**exp {
            E::ICONST { integer } => push_i(out, *integer),
            E::ENUM_LITERAL { index, .. } => push_i(out, *index),
            E::CREF { componentRef, .. } => push_cref_str(out, componentRef),
            _ => {}
        },
        _ => out.push_str("UNKNOWN_SUBSCRIPT"),
    }
}

pub(crate) fn push_cref_for_write_output(out: &mut String, mut cr: &Cr) {
    let mut close = 0;
    loop {
        match cr {
            Cr::CREF_IDENT {
                ident, subscriptLst, ..
            } => {
                if ident == "xloc" {
                    out.push_str("__xd");
                } else if ident == "time" {
                    out.push_str("_simTime");
                    break;
                } else {
                    push_ident(out, ident);
                }
                push_subscripts_str(out, subscriptLst, "[", "]");
                break;
            }
            Cr::CREF_QUAL {
                ident, componentRef, ..
            } if ident == "$DER" || ident == "$CLKPRE" => {
                out.push_str(if ident == "$DER" { "der(" } else { "previous(" });
                close += 1;
                cr = componentRef;
            }
            Cr::CREF_QUAL {
                ident,
                subscriptLst,
                componentRef,
                ..
            } => {
                push_ident(out, ident);
                push_subscripts_str(out, subscriptLst, "[", "]");
                out.push('.');
                cr = componentRef;
            }
            _ => {
                out.push_str("CREF_NOT_IDENT_OR_QUAL");
                break;
            }
        }
    }
    for _ in 0..close {
        out.push(')');
    }
}

pub(crate) fn push_array_cref_str(out: &mut String, mut cr: &Cr) {
    loop {
        match cr {
            Cr::CREF_IDENT { ident, .. } if ident == "time" => return out.push_str("_simTime"),
            Cr::CREF_IDENT { ident, .. } => {
                push_ident(out, ident);
                return out.push('_');
            }
            Cr::CREF_QUAL {
                ident, componentRef, ..
            } => {
                push_ident(out, ident);
                out.push_str("_.");
                cr = componentRef;
            }
            _ => return out.push_str("CREF_NOT_IDENT_OR_QUAL"),
        }
    }
}

pub(crate) fn cref_start_value_type(mut cr: &Cr) -> Result<String> {
    loop {
        match cr {
            Cr::CREF_IDENT { identType, .. } => {
                let t = exp_type_short(identType)?;
                return Ok(match t.as_str() {
                    "double" => "Real".into(),
                    "int" => "Int".into(),
                    "bool" => "Bool".into(),
                    "string" => "String".into(),
                    "void*" => "ExternalObject".into(),
                    _ => format!("ERROR:crefStartValueType {t} "),
                });
            }
            Cr::CREF_QUAL { componentRef, .. } => cr = componentRef,
            _ => return Ok("crefStartValueType:ERROR".into()),
        }
    }
}

pub(crate) fn push_exp_type_short(out: &mut String, mut ty: &DAE::Type) -> Result<()> {
    use DAE::Type as T;
    loop {
        let s = match ty {
            T::T_INTEGER { .. } | T::T_ENUMERATION { .. } => "int",
            T::T_REAL { .. } => "double",
            T::T_STRING { .. } => "string",
            T::T_BOOL { .. } => "bool",
            T::T_UNKNOWN => "double /*W1*/",
            T::T_ANYTYPE { .. } => "complex2",
            T::T_SUBTYPE_BASIC { complexType, .. } => {
                ty = complexType;
                continue;
            }
            T::T_ARRAY { ty: t, .. } => {
                ty = t;
                continue;
            }
            T::T_COMPLEX {
                complexClassType: ClassInf::State::EXTERNAL_OBJ { .. },
                ..
            } => "void*",
            T::T_COMPLEX { complexClassType, .. } => {
                push_underscore_path(out, &ClassInfUtil::getStateName(complexClassType));
                "Type"
            }
            T::T_METABOXED { .. } => "metatype",
            T::T_FUNCTION { .. } | T::T_FUNCTION_REFERENCE_FUNC { .. } | T::T_FUNCTION_REFERENCE_VAR { .. } => "fnptr",
            _ => {
                out.push_str("expTypeShort:ERROR ");
                out.push_str(&TypesDump::unparseType(Ref::new(ty.clone()))?);
                " "
            }
        };
        out.push_str(s);
        return Ok(());
    }
}

pub(crate) fn exp_type_short(ty: &DAE::Type) -> Result<String> {
    let mut s = String::new();
    push_exp_type_short(&mut s, ty)?;
    Ok(s)
}

fn record_path(ty: &DAE::Type) -> Option<&Ref<Absyn::Path>> {
    match ty {
        DAE::Type::T_COMPLEX {
            complexClassType: ClassInf::State::RECORD { path },
            ..
        } => Some(path),
        _ => None,
    }
}

pub(crate) fn exp_type_flag(ty: &DAE::Type, flag: i32) -> Result<String> {
    use DAE::Type as T;
    let mut s = String::new();
    match flag {
        1 => push_exp_type_short(&mut s, ty)?,
        2 | 9 => match ty {
            T::T_COMPLEX {
                complexClassType: ClassInf::State::EXTERNAL_OBJ { .. },
                ..
            } => push_exp_type_short(&mut s, ty)?,
            T::T_COMPLEX { complexClassType, .. } => {
                if flag == 9 {
                    s.push_str("const ");
                }
                match record_path(ty) {
                    Some(path) => {
                        push_underscore_path(&mut s, path);
                        s.push_str("Type");
                    }
                    None => push_underscore_path(&mut s, &ClassInfUtil::getStateName(complexClassType)),
                }
                if flag == 9 {
                    s.push('&');
                }
            }
            _ => push_exp_type_short(&mut s, ty)?,
        },
        3 => match ty {
            T::T_ARRAY { ty: elty, dims } => return exp_type_array_dims(elty, dims),
            _ => s.push_str("ERROR:expTypeFlag3 no array"),
        },
        4 | 6 => match ty {
            T::T_ARRAY { ty: elty, dims } => return exp_type_array_dims(elty, dims),
            _ => return exp_type_flag(ty, 2),
        },
        5 => match ty {
            T::T_ARRAY { dims, .. } => {
                let dimstr = check_dimension(dims)?;
                s.push_str(if dimstr.is_empty() {
                    "const DynArrayDim"
                } else {
                    "const StatArrayDim"
                });
                push_i(&mut s, dims.len() as i64);
                s.push('<');
                push_exp_type_short(&mut s, ty)?;
                if !dimstr.is_empty() {
                    s.push(',');
                    s.push_str(&dimstr);
                }
                s.push_str(">&");
            }
            _ => return exp_type_flag(ty, 2),
        },
        7 => {
            if let T::T_ARRAY { dims, .. } = ty {
                s.push_str("multi_array<");
                push_exp_type_short(&mut s, ty)?;
                s.push(',');
                push_i(&mut s, dims.len() as i64);
                s.push('>');
            }
        }
        8 => match ty {
            T::T_ARRAY { .. } => {
                s.push_str("const BaseArray<");
                push_exp_type_short(&mut s, ty)?;
                s.push_str(">&");
            }
            _ => return exp_type_flag(ty, 9),
        },
        _ => {}
    }
    Ok(s)
}

pub(crate) fn exp_type_array_if(ty: &DAE::Type) -> Result<String> {
    exp_type_flag(ty, 4)
}

pub(crate) fn exp_type_array_dims(elty: &DAE::Type, dims: &List<Ref<DAE::Dimension>>) -> Result<String> {
    let mut s = String::new();
    let dimstr = list_dims_flat(dims, elty)?;
    s.push_str(if dimstr.is_empty() {
        "DynArrayDim"
    } else {
        "StatArrayDim"
    });
    push_i(&mut s, n_dims_flat(dims, elty));
    s.push('<');
    push_exp_type_short(&mut s, elty)?;
    if !dimstr.is_empty() {
        s.push_str(", ");
        s.push_str(&dimstr);
    }
    s.push('>');
    Ok(s)
}

/// The sizes separated by ",", or "" if one is unknown.
pub(crate) fn check_dimension(dims: &List<Ref<DAE::Dimension>>) -> Result<String> {
    let mut s = String::new();
    for (i, d) in openmodelica_frontend_base::Expression::dimensionsList(dims.clone())
        .iter()
        .enumerate()
    {
        if *d < 0 {
            return Ok(String::new());
        }
        if i > 0 {
            s.push(',');
        }
        push_i(&mut s, *d);
    }
    Ok(s)
}

pub(crate) fn list_dims_flat(dims: &List<Ref<DAE::Dimension>>, elty: &DAE::Type) -> Result<String> {
    let dimstr = check_dimension(dims)?;
    if dimstr.is_empty() {
        return Ok(dimstr);
    }
    match elty {
        DAE::Type::T_ARRAY { dims: subdims, ty } => {
            let sub = list_dims_flat(subdims, ty)?;
            Ok(if sub.is_empty() {
                sub
            } else {
                format!("{dimstr}, {sub}")
            })
        }
        _ => Ok(dimstr),
    }
}

pub(crate) fn n_dims_flat(dims: &List<Ref<DAE::Dimension>>, mut elty: &DAE::Type) -> i64 {
    let mut n = dims.len() as i64;
    while let DAE::Type::T_ARRAY { dims, ty } = elty {
        n += dims.len() as i64;
        elty = ty;
    }
    n
}

/// Declares a temporary in `decls` and returns its name.
pub(crate) fn temp_decl(ty: &str, decls: &mut TextWriter) -> String {
    let mut v = String::from("tmp");
    push_i(&mut v, System::tmpTick());
    decls.s(ty);
    decls.lit(" ");
    decls.s(&v);
    decls.lit(";");
    decls.nl();
    v
}

/// Declares an initialised temporary.
pub(crate) fn temp_decl1(ty: &str, exp: &str, decls: &mut TextWriter) -> String {
    let mut v = String::from("tmp");
    push_i(&mut v, System::tmpTick());
    decls.s(ty);
    decls.lit(" ");
    decls.s(&v);
    decls.lit("(");
    decls.s(exp);
    decls.lit(");");
    decls.nl();
    v
}

pub(crate) fn dimension(g: &Gen, d: &DAE::Dimension, ctx: &Context) -> Result<String> {
    use DAE::Dimension as D;
    Ok(match d {
        D::DIM_BOOLEAN => "2".into(),
        D::DIM_INTEGER { integer } => istr(*integer),
        D::DIM_ENUM { size, .. } => istr(*size),
        D::DIM_EXP { exp } => dimension_exp(g, exp, ctx)?,
        D::DIM_UNKNOWN => "-1".into(),
    })
}

pub(crate) fn dimension_exp(g: &Gen, e: &Ref<DAE::Exp>, ctx: &Context) -> Result<String> {
    Ok(match &**e {
        DAE::Exp::CREF { componentRef, .. } => {
            if is_function_context(ctx) {
                System::unquoteIdentifier(ArcStr::from(cref_str(componentRef))).to_string()
            } else {
                g.cref(componentRef)
            }
        }
        _ => format!("/* fehler dimensionExp: INVALID_DIMENSION {}*/", exp_str(e)?),
    })
}

pub(crate) fn exp_type_unboxed(t: &Ref<DAE::Type>) -> Result<String> {
    match &**t {
        DAE::Type::T_METABOXED { .. } => exp_type_flag(&openmodelica_frontend_base::Types::unboxedType(t.clone()), 8),
        _ => exp_type_flag(t, 8),
    }
}

pub(crate) fn zero_cross_length(sc: &SimCode::SimCode) -> i32 {
    sc.zeroCrossings.len() as i32 - sc.modelInfo.varInfo.numTimeEvents
}

pub(crate) fn time_event_length(sc: &SimCode::SimCode) -> i32 {
    sc.modelInfo.varInfo.numTimeEvents
}

pub(crate) fn last_ident(mut p: &Absyn::Path) -> &ArcStr {
    loop {
        match p {
            Absyn::Path::QUALIFIED { path, .. } | Absyn::Path::FULLYQUALIFIED { path } => p = path,
            Absyn::Path::IDENT { name } => return name,
        }
    }
}

pub(crate) fn equation_index(eq: &SimCode::SimEqSystem) -> Result<i32> {
    use SimCode::SimEqSystem as S;
    Ok(match eq {
        S::SES_RESIDUAL { index, .. }
        | S::SES_FOR_RESIDUAL { index, .. }
        | S::SES_GENERIC_RESIDUAL { index, .. }
        | S::SES_SIMPLE_ASSIGN { index, .. }
        | S::SES_SIMPLE_ASSIGN_CONSTRAINTS { index, .. }
        | S::SES_ARRAY_CALL_ASSIGN { index, .. }
        | S::SES_RESIZABLE_ASSIGN { index, .. }
        | S::SES_GENERIC_ASSIGN { index, .. }
        | S::SES_ENTWINED_ASSIGN { index, .. }
        | S::SES_IFEQUATION { index, .. }
        | S::SES_ALGORITHM { index, .. }
        | S::SES_INVERSE_ALGORITHM { index, .. }
        | S::SES_MIXED { index, .. }
        | S::SES_WHEN { index, .. }
        | S::SES_FOR_LOOP { index, .. }
        | S::SES_FOR_EQUATION { index, .. } => *index,
        S::SES_LINEAR { lSystem, .. } => lSystem.index,
        S::SES_NONLINEAR { nlSystem, .. } => nlSystem.index,
        S::SES_ALIAS { aliasOf, .. } => *aliasOf,
        #[allow(unreachable_patterns)]
        _ => return unsupported("equationIndex failed".into()),
    })
}

/// A value of `wr!`.
pub(crate) trait Put {
    fn put_to(&self, w: &mut TextWriter);
}

impl Put for str {
    fn put_to(&self, w: &mut TextWriter) {
        w.s(self);
    }
}

impl Put for String {
    fn put_to(&self, w: &mut TextWriter) {
        w.s(self);
    }
}

impl Put for ArcStr {
    fn put_to(&self, w: &mut TextWriter) {
        w.s(self);
    }
}

impl Put for i32 {
    fn put_to(&self, w: &mut TextWriter) {
        w.int(*self);
    }
}

impl Put for i64 {
    fn put_to(&self, w: &mut TextWriter) {
        w.int(*self);
    }
}

impl Put for usize {
    fn put_to(&self, w: &mut TextWriter) {
        w.int(*self as i64);
    }
}

impl<T: Put + ?Sized> Put for &T {
    fn put_to(&self, w: &mut TextWriter) {
        (**self).put_to(w);
    }
}
