// mmtorust-replaces: crefStrNoUnderscore crefStrMatlabSafe dumpVarsShort
// mmtorust-exports: push_fmi_name push_dot_path cref_str escape_c_comments
// mmtorust-exports: residual_column_groups ColumnGroup SystemClocks clock_of_call
// mmtorust-exports: dae_mode_groups DaeModeGroup
// mmtorust-exports: ode_eval_dag jacobian_eval_dag EvalDag
// mmtorust-exports: linear_model_frames LinearModelFrame
// mmtorust-exports: record_init_order default_init_order

use super::*;
use metamodelica::Ref;
use openmodelica_text_writer::{push_int, push_xml};
use std::borrow::Cow;
use std::cell::Cell;
use std::collections::{BTreeMap, HashMap, HashSet};

mod dae_mode_groups;
mod equation_dependencies;
mod eval_dag;
mod linear_model;
mod record_members;
pub use dae_mode_groups::{DaeModeGroup, dae_mode_groups};
pub use eval_dag::{EvalDag, jacobian_eval_dag, ode_eval_dag};
pub use linear_model::{LinearModelFrame, linear_model_frames};
pub use record_members::{default_init_order, record_init_order};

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
/// "_D_" for "$", XML-escaped, and der(x,2) for a second derivative. The other
/// differences are due to the grammar of structured names, see `Names::fmi`.
pub fn push_fmi_name(out: &mut String, cr: &DAE::ComponentRef) -> Result<()> {
    let start = out.len();
    let (mut base, mut order) = (cr, 0);
    while let DAE::ComponentRef::CREF_QUAL {
        ident, componentRef, ..
    } = base
        && ident == "$DER"
    {
        base = componentRef;
        order += 1;
    }
    let higher = order > 1;
    if higher {
        out.push_str("der(");
    }
    let mut names = Names {
        out: std::mem::take(out),
        matlab_safe: false,
        xml: true,
        fmi: true,
    };
    let res = names.cref(if higher { base } else { cr });
    *out = names.out;
    res?;
    if higher {
        out.push(',');
        push_int(out, order);
        out.push(')');
    }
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
    /// Only names of the FMI naming convention "structured": array indices are
    /// integers, and der is the only operator.
    fmi: bool,
}

impl Names {
    fn new(matlab_safe: bool, xml: bool) -> Self {
        Self {
            out: String::new(),
            matlab_safe,
            xml,
            fmi: false,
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
            } if ident.as_str() == "$CLKPRE" => {
                if self.fmi {
                    self.quoted_previous(componentRef)?
                } else {
                    self.call("previous(", "pre_", componentRef)?
                }
            }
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

    /// The quoted identifier 'previous(x)'.
    fn quoted_previous(&mut self, cr: &DAE::ComponentRef) -> Result<()> {
        let mut inner = Names {
            out: String::new(),
            matlab_safe: false,
            xml: false,
            fmi: true,
        };
        inner.cref(cr)?;
        let name = inner.out.replace('\\', "\\\\").replace('\'', "\\'");
        self.text(&["'previous(", &name, ")'"].concat());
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
            E::BCONST { bool } if index && self.fmi => push_int(&mut self.out, i64::from(*bool) + 1),
            E::ENUM_LITERAL { index: i, .. } if index && self.fmi => push_int(&mut self.out, (*i).into()),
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

/// What the variables that a torn system calculates depend on: iteration
/// variables, as bits.
#[derive(Default)]
struct Dependencies {
    scalars: HashMap<String, u32>,
    /// The names of `scalars` without subscripts, and of the records that they
    /// are in.
    arrays: HashSet<String>,
    records: HashSet<String>,
}

impl Dependencies {
    fn define(&mut self, cr: &Ref<DAE::ComponentRef>, mask: u32) -> Result<()> {
        let name = ComponentReferenceBasics::printComponentRefStr(cr)?;
        self.scalars.insert(name.to_string(), mask);
        let whole = ComponentReferenceBasics::printComponentRefStr(&ComponentReference::crefStripSubs(cr)?)?;
        for (at, _) in whole.match_indices('.') {
            self.records.insert(whole[..at].to_string());
        }
        self.arrays.insert(whole.to_string());
        Ok(())
    }

    /// `None` if it is not clear which variables `cr` reads.
    fn of_cref(&self, cr: &Ref<DAE::ComponentRef>, sim_code: &Ref<SimCode::SimCode>) -> Result<Option<u32>> {
        let name = ComponentReferenceBasics::printComponentRefStr(cr)?;
        if let Some(mask) = self.scalars.get(name.as_str()) {
            return Ok(Some(*mask));
        }
        let whole = ComponentReferenceBasics::printComponentRefStr(&ComponentReference::crefStripSubs(cr)?)?;
        let element = !ComponentReferenceBasics::crefSubs(cr)?.is_empty();
        let known = ComponentReference::crefIsScalarWithAllConstSubs(cr)
            && (element || !self.arrays.contains(whole.as_str()))
            && !self.records.contains(whole.as_str())
            && matches!(
                cref2simvar(cr.clone(), sim_code)?.aliasvar,
                SimCodeVar::AliasVariable::NOALIAS
            );
        Ok(known.then_some(0))
    }

    fn of_exp(&self, exp: &Ref<DAE::Exp>, sim_code: &Ref<SimCode::SimCode>) -> Result<Option<u32>> {
        if Expression::isImpure(exp.clone())? {
            return Ok(None);
        }
        let mask = Cell::new(Some(0));
        let visit = |e: Ref<DAE::Exp>, _: i32| -> Result<(Ref<DAE::Exp>, i32)> {
            let read = match &*e {
                DAE::Exp::CREF { componentRef, .. } => self.of_cref(componentRef, sim_code)?,
                DAE::Exp::CALL { path, .. } if matches!(&**path, Absyn::Path::IDENT { name } if name == "der") => None,
                _ => Some(0),
            };
            mask.set(mask.get().zip(read).map(|(a, b)| a | b));
            Ok((e, 0))
        };
        Expression::traverseExpBottomUp(exp.clone(), &visit, 0)?;
        Ok(mask.get())
    }
}

/// The parts of a torn system that depend on the same iteration variables.
#[derive(Default)]
pub struct ColumnGroup {
    /// The iteration variables, as bits.
    pub mask: u32,
    /// The iteration variable itself, if it is the only one.
    pub variable: Option<usize>,
    /// Numbers of the inner equations.
    pub inner: Vec<usize>,
    /// Numbers of the residual equations.
    pub residuals: Vec<usize>,
}

/// The code of `residualFuncColumn` of a torn system without symbolic Jacobian,
/// in a correct order: what an equation reads has a subset of its mask, thus the
/// order is by the number of bits. `None` if the dependencies are not known, or
/// if this saves less than a quarter of the equations that the coloring
/// evaluates.
pub fn residual_column_groups(
    nls: &SimCode::NonlinearSystem,
    sim_code: &Ref<SimCode::SimCode>,
) -> Result<Option<Vec<ColumnGroup>>> {
    use SimCode::SimEqSystem as Eq;
    let n = nls.crefs.iter().count();
    let Some(jacobian) = nls.jacobianMatrix.as_ref().filter(|j| j.columns.is_empty()) else {
        return Ok(None);
    };
    if !(2..=32).contains(&n) {
        return Ok(None);
    }
    let mut known = Dependencies::default();
    let mut groups: BTreeMap<(u32, u32), ColumnGroup> = BTreeMap::new();
    for (i, cr) in nls.crefs.iter().enumerate() {
        let mask = 1 << i;
        known.define(cr, mask)?;
        groups.entry((1, mask)).or_default().variable = Some(i);
    }
    let (mut inner, mut residuals, mut evaluated) = (0, 0, 0);
    let mut rows = vec![0; n];
    for eq in nls.eqs.iter() {
        let (Eq::SES_SIMPLE_ASSIGN { exp, .. } | Eq::SES_RESIDUAL { exp, .. }) = &**eq else {
            return Ok(None);
        };
        let Some(mask) = known.of_exp(exp, sim_code)? else {
            return Ok(None);
        };
        evaluated += mask.count_ones();
        let group = groups.entry((mask.count_ones(), mask)).or_default();
        match &**eq {
            Eq::SES_SIMPLE_ASSIGN { cref, .. } => {
                let real = ComponentReference::crefTypeConsiderSubs(cref)?;
                if !matches!(&*real, DAE::Type::T_REAL { .. }) {
                    return Ok(None);
                }
                known.define(cref, mask)?;
                group.inner.push(inner);
                inner += 1;
            }
            Eq::SES_RESIDUAL { res_index, .. } => {
                let Some(row) = rows.get_mut(*res_index as usize) else {
                    return Ok(None);
                };
                *row = mask;
                group.residuals.push(residuals);
                residuals += 1;
            }
            _ => {}
        }
    }
    // The sparsity pattern comes from the backend and must not have more.
    for (column, column_rows) in jacobian.sparsity.iter() {
        for row in column_rows.iter() {
            if rows.get(*row as usize).is_none_or(|mask| mask >> *column & 1 == 0) {
                return Ok(None);
            }
        }
    }
    if 4 * evaluated as usize > 3 * jacobian.maxColorCols as usize * (inner + residuals) {
        return Ok(None);
    }
    groups.remove(&(0, 0));
    let with_mask = |((_, mask), group)| ColumnGroup { mask, ..group };
    Ok(Some(groups.into_iter().map(with_mask).collect()))
}

/// The base and sub-clock in the arguments of `interval()` or `firstTick()`, from
/// `BackendDAEUtil.addClockIndexes`.
pub fn clock_of_call<'a>(args: impl IntoIterator<Item = &'a Ref<DAE::Exp>>) -> Option<(u32, u32)> {
    let mut args = args.into_iter().map(|arg| match &**arg {
        DAE::Exp::ICONST { integer } => u32::try_from(*integer).ok(),
        _ => None,
    });
    Some((args.next()??, args.next()??))
}

/// The base and sub-clock of the equation systems of the clocked partitions,
/// also of the ones inside other systems, and of their Jacobians.
#[derive(Default)]
pub struct SystemClocks {
    systems: HashMap<i32, (u32, u32)>,
    jacobians: HashMap<ArcStr, (u32, u32)>,
}

impl SystemClocks {
    pub fn new(sim_code: &SimCode::SimCode) -> Self {
        let mut clocks = Self::default();
        for (base, partition) in (0..).zip(sim_code.clockedPartitions.iter()) {
            for (sub, part) in (0..).zip(partition.subPartitions.iter()) {
                clocks.add_equations(&part.equations, (base, sub));
                clocks.add_equations(&part.removedEquations, (base, sub));
            }
        }
        clocks
    }

    pub fn of_system(&self, index: i32) -> Option<(u32, u32)> {
        self.systems.get(&index).copied()
    }

    pub fn of_jacobian(&self, name: &str) -> Option<(u32, u32)> {
        self.jacobians.get(name).copied()
    }

    fn add_equations(&mut self, eqs: &metamodelica::List<Ref<SimCode::SimEqSystem>>, clock: (u32, u32)) {
        for eq in eqs.iter() {
            self.add_equation(eq, clock);
        }
    }

    fn add_equation(&mut self, eq: &SimCode::SimEqSystem, clock: (u32, u32)) {
        use SimCode::SimEqSystem as Eq;
        match eq {
            Eq::SES_LINEAR {
                lSystem,
                alternativeTearing,
                ..
            } => {
                for system in std::iter::once(lSystem).chain(alternativeTearing) {
                    self.systems.insert(system.index, clock);
                    self.add_equations(&system.residual, clock);
                    self.add_jacobian(&system.jacobianMatrix, clock);
                }
            }
            Eq::SES_NONLINEAR {
                nlSystem,
                alternativeTearing,
                ..
            } => {
                for system in std::iter::once(nlSystem).chain(alternativeTearing) {
                    self.systems.insert(system.index, clock);
                    self.add_equations(&system.eqs, clock);
                    self.add_jacobian(&system.jacobianMatrix, clock);
                }
            }
            Eq::SES_MIXED { cont, .. } => self.add_equation(cont, clock),
            Eq::SES_IFEQUATION {
                ifbranches, elsebranch, ..
            } => {
                for (_, eqs) in ifbranches.iter() {
                    self.add_equations(eqs, clock);
                }
                self.add_equations(elsebranch, clock);
            }
            _ => {}
        }
    }

    fn add_jacobian(&mut self, jacobian: &Option<Ref<SimCode::JacobianMatrix>>, clock: (u32, u32)) {
        let Some(jacobian) = jacobian else { return };
        self.jacobians.insert(jacobian.matrixName.clone(), clock);
        for column in jacobian.columns.iter() {
            self.add_equations(&column.columnEqns, clock);
            self.add_equations(&column.constantEqns, clock);
        }
    }
}
