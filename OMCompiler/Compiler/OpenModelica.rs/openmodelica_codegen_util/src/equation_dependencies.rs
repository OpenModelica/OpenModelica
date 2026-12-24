//! Which equations use the variables that other equations write.

use super::super::*;
use metamodelica::{List, Ref};
use std::cell::RefCell;
use std::collections::HashMap;

use SimCode::SimEqSystem as Eq;

/// `to` stays after `from`.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(super) struct Edge {
    pub(super) from: usize,
    pub(super) to: usize,
    /// `to` uses a value of `from`.
    pub(super) value: bool,
}

pub(super) struct Dependencies {
    pub(super) writers: Writers,
    pub(super) edges: Vec<Edge>,
}

/// `None` if the variables of an equation are not known.
pub(super) fn dependencies(equations: &[Ref<Eq>], sim_code: &Ref<SimCode::SimCode>) -> Result<Option<Dependencies>> {
    let mut access = Vec::with_capacity(equations.len());
    let mut writers = Writers::default();
    for (i, eq) in equations.iter().enumerate() {
        let mut a = Access::new(sim_code);
        a.equation(eq)?;
        if a.unknown {
            return Ok(None);
        }
        for path in &a.writes {
            writers.insert(path, i);
        }
        access.push(a);
    }

    let mut edges = Vec::new();
    let mut found = Vec::new();
    let mut last_effect = None;
    for (i, a) in access.iter().enumerate() {
        found.clear();
        for path in a.reads.iter().chain(&a.writes) {
            writers.overlapping(path, &mut found);
        }
        found.sort_unstable();
        found.dedup();
        for &writer in &found {
            match writer.cmp(&i) {
                std::cmp::Ordering::Less => edges.push(Edge {
                    from: writer,
                    to: i,
                    value: true,
                }),
                std::cmp::Ordering::Equal => {}
                std::cmp::Ordering::Greater => edges.push(Edge {
                    from: i,
                    to: writer,
                    value: false,
                }),
            }
        }
        if a.effects {
            if let Some(from) = last_effect {
                edges.push(Edge {
                    from,
                    to: i,
                    value: false,
                });
            }
            last_effect = Some(i);
        }
        // Whole arrays that many equations use.
        if edges.len() > 100 * equations.len() {
            return Ok(None);
        }
    }

    edges.sort_unstable();
    Ok(Some(Dependencies { writers, edges }))
}

#[derive(Clone, PartialEq, Eq, Hash)]
pub(super) enum Part {
    Name(ArcStr),
    Index(i32),
}

pub(super) type Path = Vec<Part>;

/// The parts of the name, up to the first subscript that is not constant.
pub(super) fn path_of(mut cr: &Ref<DAE::ComponentRef>) -> Path {
    use DAE::ComponentRef as C;
    let mut path = Vec::new();
    loop {
        let (ident, subs, rest) = match &**cr {
            C::CREF_QUAL {
                ident,
                subscriptLst,
                componentRef,
                ..
            } => (ident, subscriptLst, Some(componentRef)),
            C::CREF_IDENT {
                ident, subscriptLst, ..
            } => (ident, subscriptLst, None),
            _ => return path,
        };
        path.push(Part::Name(ident.clone()));
        for sub in subs.iter() {
            let DAE::Subscript::INDEX { exp } = &**sub else {
                return path;
            };
            match &**exp {
                DAE::Exp::ICONST { integer } => path.push(Part::Index(*integer)),
                DAE::Exp::ENUM_LITERAL { index, .. } => path.push(Part::Index(*index)),
                _ => return path,
            }
        }
        match rest {
            Some(next) => cr = next,
            None => return path,
        }
    }
}

/// The equations that write each variable, as a tree of the parts of the names.
#[derive(Default)]
pub(super) struct Writers {
    equations: Vec<usize>,
    children: HashMap<Part, Writers>,
}

impl Writers {
    fn insert(&mut self, path: &[Part], equation: usize) {
        let mut node = self;
        for part in path {
            node = node.children.entry(part.clone()).or_default();
        }
        node.equations.push(equation);
    }

    /// The equations that write the variable, a part of it, or an array or a
    /// record that it is in.
    pub(super) fn overlapping(&self, path: &[Part], found: &mut Vec<usize>) {
        let mut node = self;
        for part in path {
            found.extend(&node.equations);
            match node.children.get(part) {
                Some(child) => node = child,
                None => return,
            }
        }
        node.all(found);
    }

    fn all(&self, found: &mut Vec<usize>) {
        found.extend(&self.equations);
        for child in self.children.values() {
            child.all(found);
        }
    }
}

/// The variables that an equation reads and writes.
struct Access<'a> {
    sim_code: &'a Ref<SimCode::SimCode>,
    reads: Vec<Path>,
    writes: Vec<Path>,
    /// It does more than write variables.
    effects: bool,
    /// The variables are not known.
    unknown: bool,
}

impl<'a> Access<'a> {
    fn new(sim_code: &'a Ref<SimCode::SimCode>) -> Self {
        Access {
            sim_code,
            reads: Vec::new(),
            writes: Vec::new(),
            effects: false,
            unknown: false,
        }
    }

    fn equations(&mut self, eqs: &List<Ref<Eq>>) -> Result<()> {
        eqs.iter().try_for_each(|eq| self.equation(eq))
    }

    fn equation(&mut self, eq: &Eq) -> Result<()> {
        match eq {
            Eq::SES_RESIDUAL { exp, .. } => self.read(exp)?,
            Eq::SES_SIMPLE_ASSIGN { cref, exp, .. } | Eq::SES_SIMPLE_ASSIGN_CONSTRAINTS { cref, exp, .. } => {
                self.write_cref(cref)?;
                self.read(exp)?;
            }
            Eq::SES_ARRAY_CALL_ASSIGN { lhs, exp, .. } => {
                self.write(lhs)?;
                self.read(exp)?;
            }
            Eq::SES_ALGORITHM { statements, .. } => self.statements(statements)?,
            Eq::SES_LINEAR {
                lSystem,
                alternativeTearing,
                ..
            } => {
                for system in std::iter::once(lSystem).chain(alternativeTearing) {
                    for var in system.vars.iter() {
                        self.write_cref(&var.name)?;
                    }
                    for exp in system.beqs.iter() {
                        self.read(exp)?;
                    }
                    for (_, _, eq) in system.simJac.iter() {
                        self.equation(eq)?;
                    }
                    self.equations(&system.residual)?;
                    self.jacobian(&system.jacobianMatrix)?;
                }
            }
            Eq::SES_NONLINEAR {
                nlSystem,
                alternativeTearing,
                ..
            } => {
                for system in std::iter::once(nlSystem).chain(alternativeTearing) {
                    for cr in system.crefs.iter() {
                        self.write_cref(cr)?;
                    }
                    self.equations(&system.eqs)?;
                    self.jacobian(&system.jacobianMatrix)?;
                }
            }
            Eq::SES_MIXED {
                cont,
                discVars,
                discEqs,
                ..
            } => {
                self.equation(cont)?;
                for var in discVars.iter() {
                    self.write_cref(&var.name)?;
                }
                self.equations(discEqs)?;
            }
            Eq::SES_IFEQUATION {
                ifbranches, elsebranch, ..
            } => {
                for (condition, eqs) in ifbranches.iter() {
                    self.read(condition)?;
                    self.equations(eqs)?;
                }
                self.equations(elsebranch)?;
            }
            Eq::SES_WHEN {
                conditions,
                whenStmtLst,
                elseWhen,
                ..
            } => {
                self.effects = true;
                for cr in conditions.iter() {
                    self.read_cref(cr)?;
                }
                for op in whenStmtLst.iter() {
                    self.when_operator(op)?;
                }
                if let Some(eq) = elseWhen {
                    self.equation(eq)?;
                }
            }
            _ => self.unknown = true,
        }
        Ok(())
    }

    fn jacobian(&mut self, jacobian: &Option<Ref<SimCode::JacobianMatrix>>) -> Result<()> {
        for column in jacobian.iter().flat_map(|jacobian| jacobian.columns.iter()) {
            self.equations(&column.columnEqns)?;
            self.equations(&column.constantEqns)?;
        }
        Ok(())
    }

    fn when_operator(&mut self, op: &BackendDAE::WhenOperator) -> Result<()> {
        use BackendDAE::WhenOperator as W;
        match op {
            W::ASSIGN { left, right, .. } => {
                self.write(left)?;
                self.read(right)
            }
            W::REINIT { stateVar, value, .. } => {
                self.write_cref(stateVar)?;
                self.read(value)
            }
            W::ASSERT {
                condition,
                message,
                level,
                ..
            } => [condition, message, level].iter().try_for_each(|exp| self.read(exp)),
            W::TERMINATE { message, .. } => self.read(message),
            W::NORETCALL { exp, .. } => self.read(exp),
        }
    }

    fn statements(&mut self, statements: &List<Ref<DAE::Statement>>) -> Result<()> {
        statements.iter().try_for_each(|statement| self.statement(statement))
    }

    fn statement(&mut self, statement: &DAE::Statement) -> Result<()> {
        use DAE::Statement as S;
        match statement {
            S::STMT_ASSIGN { exp1: lhs, exp, .. } | S::STMT_ASSIGN_ARR { lhs, exp, .. } => {
                self.write(lhs)?;
                self.read(exp)
            }
            S::STMT_TUPLE_ASSIGN { expExpLst, exp, .. } => {
                for lhs in expExpLst.iter() {
                    self.write(lhs)?;
                }
                self.read(exp)
            }
            S::STMT_IF {
                exp,
                statementLst,
                else_,
                ..
            } => {
                self.read(exp)?;
                self.statements(statementLst)?;
                self.else_branch(else_)
            }
            S::STMT_FOR {
                range: exp,
                statementLst,
                ..
            }
            | S::STMT_WHILE { exp, statementLst, .. } => {
                self.read(exp)?;
                self.statements(statementLst)
            }
            S::STMT_WHEN {
                exp,
                conditions,
                statementLst,
                elseWhen,
                ..
            } => {
                self.effects = true;
                self.read(exp)?;
                for cr in conditions.iter() {
                    self.read_cref(cr)?;
                }
                self.statements(statementLst)?;
                match elseWhen {
                    Some(statement) => self.statement(statement),
                    None => Ok(()),
                }
            }
            S::STMT_ASSERT { cond, msg, level, .. } => {
                self.effects = true;
                [cond, msg, level].iter().try_for_each(|exp| self.read(exp))
            }
            S::STMT_REINIT { var, value, .. } => {
                self.effects = true;
                self.write(var)?;
                self.read(value)
            }
            S::STMT_TERMINATE { msg: exp, .. } | S::STMT_NORETCALL { exp, .. } => {
                self.effects = true;
                self.read(exp)
            }
            S::STMT_RETURN { .. } | S::STMT_BREAK { .. } => Ok(()),
            _ => {
                self.unknown = true;
                Ok(())
            }
        }
    }

    fn else_branch(&mut self, branch: &DAE::Else) -> Result<()> {
        match branch {
            DAE::Else::NOELSE => Ok(()),
            DAE::Else::ELSEIF {
                exp,
                statementLst,
                else_,
            } => {
                self.read(exp)?;
                self.statements(statementLst)?;
                self.else_branch(else_)
            }
            DAE::Else::ELSE { statementLst } => self.statements(statementLst),
        }
    }

    fn write(&mut self, exp: &DAE::Exp) -> Result<()> {
        match exp {
            DAE::Exp::CREF { componentRef, .. } => self.write_cref(componentRef),
            DAE::Exp::ARRAY { array: exps, .. } | DAE::Exp::TUPLE { PR: exps } | DAE::Exp::RECORD { exps, .. } => {
                exps.iter().try_for_each(|exp| self.write(exp))
            }
            _ => {
                self.unknown = true;
                Ok(())
            }
        }
    }

    fn write_cref(&mut self, cr: &Ref<DAE::ComponentRef>) -> Result<()> {
        if matches!(&**cr, DAE::ComponentRef::WILD) {
            return Ok(());
        }
        // Subscripts that are not constant are read.
        for sub in ComponentReferenceBasics::crefSubs(cr)?.iter() {
            if let DAE::Subscript::INDEX { exp } | DAE::Subscript::SLICE { exp } = &**sub {
                self.read(exp)?;
            }
        }
        let mut paths = std::mem::take(&mut self.writes);
        self.variables(cr, &mut paths)?;
        self.writes = paths;
        Ok(())
    }

    fn read(&mut self, exp: &Ref<DAE::Exp>) -> Result<()> {
        self.effects |= Expression::isImpure(exp.clone())?;
        let crefs = RefCell::new(Vec::new());
        let visit = |e: Ref<DAE::Exp>, _: i32| -> Result<(Ref<DAE::Exp>, i32)> {
            match &*e {
                DAE::Exp::CREF { componentRef, .. } => crefs.borrow_mut().push(componentRef.clone()),
                DAE::Exp::CALL { path, expLst, .. } if matches!(&**path, Absyn::Path::IDENT { name } if name == "der") => {
                    for arg in expLst.iter() {
                        if let DAE::Exp::CREF { componentRef, .. } = &**arg {
                            crefs
                                .borrow_mut()
                                .push(ComponentReference::crefPrefixDer(componentRef.clone()));
                        }
                    }
                }
                _ => {}
            }
            Ok((e, 0))
        };
        Expression::traverseExpBottomUp(exp.clone(), &visit, 0)?;
        crefs.into_inner().iter().try_for_each(|cr| self.read_cref(cr))
    }

    fn read_cref(&mut self, cr: &Ref<DAE::ComponentRef>) -> Result<()> {
        let mut paths = std::mem::take(&mut self.reads);
        self.variables(cr, &mut paths)?;
        self.reads = paths;
        Ok(())
    }

    /// The variables that `cr` stands for: elements of arrays and records can be
    /// aliases of other variables.
    fn variables(&mut self, cr: &Ref<DAE::ComponentRef>, paths: &mut Vec<Path>) -> Result<()> {
        paths.push(path_of(cr));
        let scalar = ComponentReference::crefIsScalarWithAllConstSubs(cr);
        let record = !matches!(ComponentReference::crefTypeConsiderSubs(cr).as_deref(), Ok(ty) if !matches!(ty, DAE::Type::T_COMPLEX { .. }));
        if scalar && !record {
            return self.alias(cr, paths);
        }
        let whole = if scalar {
            cr.clone()
        } else {
            ComponentReference::crefStripSubs(cr)?
        };
        match ComponentReference::expandCref(&whole, true) {
            Ok(elements) => elements.iter().try_for_each(|element| self.alias(element, paths)),
            Err(_) => {
                self.unknown = true;
                Ok(())
            }
        }
    }

    fn alias(&self, cr: &Ref<DAE::ComponentRef>, paths: &mut Vec<Path>) -> Result<()> {
        use SimCodeVar::AliasVariable as A;
        if let A::ALIAS { varName } | A::NEGATEDALIAS { varName } = &cref2simvar(cr.clone(), self.sim_code)?.aliasvar {
            paths.push(path_of(varName));
        }
        Ok(())
    }
}
