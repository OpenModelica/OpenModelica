// mmtorust-replaces: crefStrNoUnderscore crefStrMatlabSafe dumpVarsShort
// mmtorust-exports: push_fmi_name push_dot_path cref_str escape_c_comments

use super::*;
use metamodelica::Ref;
use openmodelica_text_writer::{push_int, push_xml};
use std::borrow::Cow;

pub fn crefStrNoUnderscore(cr: Ref<DAE::ComponentRef>) -> Result<ArcStr> {
    let mut names = Names::new(false, false);
    names.cref(&cr)?;
    Ok(names.out.into())
}

pub fn crefStrMatlabSafe(cr: Ref<DAE::ComponentRef>) -> Result<ArcStr> {
    let mut names = Names::new(true, false);
    names.cref(&cr)?;
    Ok(names.out.into())
}

pub fn dumpVarsShort(vars: metamodelica::List<Ref<SimCodeVar::SimVar>>) -> Result<ArcStr> {
    let mut names = Names::new(false, true);
    for (i, var) in vars.iter().enumerate() {
        if i > 0 {
            names.out.push('\n');
        }
        push_int(&mut names.out, i as i64);
        names.out.push_str(": ");
        names.cref(&var.name)?;
    }
    if !names.out.is_empty() {
        names.out.push('\n');
    }
    names.out.push('\n');
    Ok(names.out.into())
}

pub fn push_dot_path(out: &mut String, mut path: &Absyn::Path) {
    loop {
        match path {
            Absyn::Path::QUALIFIED { name, path: p } => {
                out.push_str(name);
                out.push('.');
                path = p;
            }
            Absyn::Path::IDENT { name } => return out.push_str(name),
            Absyn::Path::FULLYQUALIFIED { path: p } => path = p,
        }
    }
}

pub fn escape_c_comments(s: &str) -> Cow<'_, str> {
    if s.as_bytes().contains(&b'*') {
        s.replace("/*", "(*").replace("*/", "*)").into()
    } else {
        s.into()
    }
}

/// The name of a variable with underscores for qualified names: a._b, not a.b.
pub fn cref_str(cr: &DAE::ComponentRef) -> Result<String> {
    let mut out = String::new();
    push_cref_str(&mut out, cr)?;
    Ok(out)
}

fn push_cref_str(out: &mut String, cr: &DAE::ComponentRef) -> Result<()> {
    use DAE::ComponentRef as Cr;
    match cr {
        Cr::CREF_IDENT {
            ident, subscriptLst, ..
        } => {
            out.push_str(&System::unquoteIdentifier(ident.clone()));
            push_subscripts(out, subscriptLst)
        }
        Cr::CREF_QUAL {
            ident,
            subscriptLst,
            componentRef,
            ..
        } => {
            if ident == "$DER" || ident == "$CLKPRE" {
                out.push_str(if ident == "$DER" { "der(" } else { "previous(" });
                push_cref_str(out, componentRef)?;
                out.push(')');
                return Ok(());
            }
            out.push_str(&System::unquoteIdentifier(ident.clone()));
            push_subscripts(out, subscriptLst)?;
            out.push_str("._");
            push_cref_str(out, componentRef)
        }
        _ => {
            out.push_str("CREF_NOT_IDENT_OR_QUAL");
            Ok(())
        }
    }
}

fn push_subscripts(out: &mut String, subscripts: &metamodelica::List<Ref<DAE::Subscript>>) -> Result<()> {
    if subscripts.is_empty() {
        return Ok(());
    }
    out.push('[');
    for (i, sub) in subscripts.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        push_subscript(out, sub)?;
    }
    out.push(']');
    Ok(())
}

fn push_subscript(out: &mut String, subscript: &DAE::Subscript) -> Result<()> {
    use DAE::{Exp, Subscript};
    match subscript {
        Subscript::INDEX { exp } | Subscript::SLICE { exp } => match &**exp {
            Exp::ICONST { integer } => push_int(out, (*integer).into()),
            Exp::BCONST { bool } if matches!(subscript, Subscript::INDEX { .. }) => {
                out.push_str(if *bool { "true" } else { "false" })
            }
            Exp::ENUM_LITERAL { name, .. } if matches!(subscript, Subscript::INDEX { .. }) => push_dot_path(out, name),
            Exp::CREF { .. } if matches!(subscript, Subscript::INDEX { .. }) => {
                out.push_str(&ExpressionBasics::printExpStr(exp.clone())?)
            }
            _ => {
                out.push_str("UNKNOWN_SUBSCRIPT /* ");
                out.push_str(&escape_c_comments(&ExpressionBasics::printExpStr(exp.clone())?));
                out.push_str(" */");
            }
        },
        Subscript::WHOLEDIM => out.push_str("WHOLEDIM"),
        Subscript::WHOLE_NONEXP { .. } => out.push_str("WHOLE_NONEXP"),
    }
    Ok(())
}

/// The name of a variable in modelDescription.xml: crefStrNoUnderscore with
/// "_D_" for "$", XML-escaped.
pub fn push_fmi_name(out: &mut String, cr: &DAE::ComponentRef) -> Result<()> {
    let start = out.len();
    let mut names = Names {
        out: std::mem::take(out),
        matlab_safe: false,
        xml: true,
    };
    let res = names.cref(cr);
    *out = names.out;
    res?;
    if out.as_bytes()[start..].contains(&b'$') {
        let name = out[start..].replace('$', "_D_");
        out.truncate(start);
        out.push_str(&name);
    }
    Ok(())
}

/// crefStrNoUnderscore, or crefStrMatlabSafe if `matlab_safe`. `xml` applies
/// Util.escapeModelicaStringToXmlString to the printed names.
struct Names {
    out: String,
    matlab_safe: bool,
    xml: bool,
}

impl Names {
    fn new(matlab_safe: bool, xml: bool) -> Self {
        Self {
            out: String::new(),
            matlab_safe,
            xml,
        }
    }

    fn text(&mut self, s: &str) {
        if self.xml {
            push_xml(&mut self.out, s);
        } else {
            self.out.push_str(s);
        }
    }

    fn cref(&mut self, cr: &DAE::ComponentRef) -> Result<()> {
        use DAE::ComponentRef as C;
        match cr {
            C::CREF_IDENT {
                ident, subscriptLst, ..
            } => {
                self.text(ident);
                self.subscripts(subscriptLst)?;
            }
            C::CREF_QUAL {
                ident, componentRef, ..
            } if ident.as_str() == "$DER" => self.call("der(", "der_", componentRef)?,
            C::CREF_QUAL {
                ident, componentRef, ..
            } if ident.as_str() == "$CLKPRE" => self.call("previous(", "pre_", componentRef)?,
            C::CREF_QUAL {
                ident,
                subscriptLst,
                componentRef,
                ..
            } => {
                self.text(ident);
                self.subscripts(subscriptLst)?;
                self.out.push(if self.matlab_safe { '_' } else { '.' });
                self.cref(componentRef)?;
            }
            _ => self.out.push_str("CREF_NOT_IDENT_OR_QUAL"),
        }
        Ok(())
    }

    fn call(&mut self, call: &str, matlab_safe: &str, cr: &DAE::ComponentRef) -> Result<()> {
        if self.matlab_safe {
            self.out.push_str(matlab_safe);
            return self.cref(cr);
        }
        self.out.push_str(call);
        self.cref(cr)?;
        self.out.push(')');
        Ok(())
    }

    fn subscripts(&mut self, subs: &metamodelica::List<Ref<DAE::Subscript>>) -> Result<()> {
        if subs.is_empty() {
            return Ok(());
        }
        let (mut sep, close) = if self.matlab_safe { ('(', ')') } else { ('[', ']') };
        for sub in subs.iter() {
            self.out.push(sep);
            sep = ',';
            self.subscript(sub)?;
        }
        self.out.push(close);
        Ok(())
    }

    /// CodegenUtil.subscriptStr.
    fn subscript(&mut self, sub: &DAE::Subscript) -> Result<()> {
        use DAE::Exp as E;
        use DAE::Subscript as S;
        let exp = match sub {
            S::INDEX { exp } | S::SLICE { exp } => exp,
            S::WHOLEDIM => {
                self.out.push_str("WHOLEDIM");
                return Ok(());
            }
            S::WHOLE_NONEXP { .. } => {
                self.out.push_str("WHOLE_NONEXP");
                return Ok(());
            }
        };
        let index = matches!(sub, S::INDEX { .. });
        match &**exp {
            E::ICONST { integer } => push_int(&mut self.out, *integer as i64),
            E::BCONST { bool } if index => self.out.push_str(if *bool { "true" } else { "false" }),
            E::ENUM_LITERAL { name, .. } if index => self.path(name),
            E::CREF { .. } if index => self.text(&ExpressionBasics::printExpStr(exp.clone())?),
            _ => {
                let s = ExpressionBasics::printExpStr(exp.clone())?;
                self.out.push_str("UNKNOWN_SUBSCRIPT /* ");
                self.text(&s.replace("/*", "(*").replace("*/", "*)"));
                self.out.push_str(" */");
            }
        }
        Ok(())
    }

    /// CodegenUtil.dotPath.
    fn path(&mut self, mut p: &Absyn::Path) {
        loop {
            match p {
                Absyn::Path::QUALIFIED { name, path } => {
                    self.text(name);
                    self.out.push('.');
                    p = path;
                }
                Absyn::Path::IDENT { name } => return self.text(name),
                Absyn::Path::FULLYQUALIFIED { path } => p = path,
            }
        }
    }
}
