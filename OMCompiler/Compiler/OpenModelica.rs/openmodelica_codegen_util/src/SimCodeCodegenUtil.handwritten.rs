// mmtorust-replaces: crefStrNoUnderscore crefStrMatlabSafe dumpVarsShort

use super::*;
use metamodelica::Ref;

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

fn push_xml(out: &mut String, s: &str) {
    let mut start = 0;
    for (i, b) in s.bytes().enumerate() {
        let entity = match b {
            b'&' => "&amp;",
            b'"' => "&quot;",
            b'<' => "&lt;",
            b'>' => "&gt;",
            b'\n' => "&#10;",
            b'\r' => "&#13;",
            _ => continue,
        };
        out.push_str(&s[start..i]);
        out.push_str(entity);
        start = i + 1;
    }
    out.push_str(&s[start..]);
}

fn push_int(out: &mut String, i: i64) {
    let mut buf = [0u8; 20];
    let mut n = buf.len();
    let mut u = i.unsigned_abs();
    loop {
        n -= 1;
        buf[n] = b'0' + (u % 10) as u8;
        u /= 10;
        if u == 0 {
            break;
        }
    }
    if i < 0 {
        n -= 1;
        buf[n] = b'-';
    }
    out.push_str(std::str::from_utf8(&buf[n..]).unwrap());
}
