//! Jacobian sparsity patterns and colorings (NLS, linear, the A matrix).

use super::*;
use openmodelica_sim_meta::sym_sparsity::{SymIter, SymPattern, SymRow, SymVar};

/// The algebraic loops of a pattern: their elements are virtual rows and
/// columns from `vbase` on, `vloop` holds the loop of each (-1 for none), as
/// `resolveLoopPairs` takes them.
pub(super) struct Loops {
    pub(super) vbase: usize,
    pub(super) vloop: Vec<i32>,
}

/// C's `initialResizableAnalyticJacobian<M>`, with the equation iterators expanded
/// at build time. A regular whole-array dependency of a whole-array unknown pairs
/// element-wise (`resizableColCountRegular`); everything else is the cross product.
/// With algebraic loops, the virtual positions come after the `n_cols` columns
/// and the `pattern_rows` rows, and the pairs keep them for `resolveLoopPairs`.
pub(super) fn resizable_rows_by_col(
    jm: &SimCode::JacobianMatrix,
    n_cols: usize,
    n_rows: usize,
    pattern_rows: usize,
) -> Option<(Vec<Vec<i32>>, Option<Loops>)> {
    let SimCode::Sparsity::SPARSITY { rows, loops, .. } = &jm.sparsityMatrix else {
        return None;
    };
    let loops: Vec<_> = lst(loops).collect();
    let vbase = (!loops.is_empty()).then(|| n_cols.max(pattern_rows));
    let slots = JacArraySlots::of(jm, vbase)?;
    let (n_virt, (n_rows, n_cols)) = match vbase {
        Some(vbase) => {
            let n: usize =
                openmodelica_codegen_util::SimCodeCodegenUtil::numScalarElems(&lst(&jm.columns).next()?.columnVars)
                    .ok()?
                    .to_string()
                    .parse()
                    .ok()?;
            (n, (vbase + n, vbase + n))
        }
        None => (0, (n_rows, n_cols)),
    };
    let loops = match vbase {
        Some(vbase) => {
            let mut vloop = vec![-1; n_virt];
            for (index, members) in loops.into_iter().enumerate() {
                let mut mark = |c: usize| {
                    if let Some(v) = c.checked_sub(vbase).and_then(|v| vloop.get_mut(v)) {
                        *v = index as i32;
                    }
                };
                for row in lst(members) {
                    let mut solved = lst(&row.solved_crefs);
                    let whole = match (lst(&row.equation_iterators).next(), solved.next(), solved.next()) {
                        (None, Some(sc), None) => all_subs(sc).is_empty().then_some(sc),
                        _ => None,
                    };
                    match whole {
                        Some(sc) => slots
                            .offsets(&BoundCref::new(sc, &[])?)?
                            .into_iter()
                            .for_each(&mut mark),
                        None => expand_row(row, &slots, &mut |_, c| mark(c))?,
                    }
                }
            }
            Some(Loops { vbase, vloop })
        }
        None => None,
    };
    let mut cols: Vec<Vec<i32>> = vec![Vec::new(); n_cols];
    let mut add = |r: usize, c: usize| {
        if r < n_rows && c < n_cols {
            cols[c].push(r as i32);
        }
    };
    for row in lst(rows) {
        expand_row(row, &slots, &mut add)?;
    }
    Some((cols, loops))
}

/// The (row, column) pairs of `row` with its iterators expanded.
fn expand_row(row: &SimCode::SparsityRow, slots: &JacArraySlots, add: &mut dyn FnMut(usize, usize)) -> Option<()> {
    let iters: Vec<&BackendDAE::SimIterator> = lst(&row.equation_iterators).collect();
    let solved: Vec<CrefShape> = lst(&row.solved_crefs).map(CrefShape::new).collect::<Option<_>>()?;
    let deps: Vec<(CrefShape, _, _)> = lst(&row.dependencies)
        .map(|(seed, dep, rep)| Some((CrefShape::new(seed)?, dep, rep)))
        .collect::<Option<_>>()?;
    for_each_iteration(&iters, |flat, bindings| {
        for sc in &solved {
            let sc = sc.bind(bindings)?;
            // A whole looped residual is the loop itself, unless the iterators select its element.
            let iter_row = !bindings.is_empty() && !sc.dims.is_empty() && sc.dims.iter().all(|(_, p)| p.is_all());
            let sc_offs = match iter_row {
                true => vec![slots.base(&sc.cref)? + flat],
                false => slots.offsets(&sc)?,
            };
            let whole_2d = sc.dims.len() == 2 && sc.dims.iter().all(|(_, p)| p.is_all());
            let pairs_regular = sc.whole_1d() || (iter_row && !whole_2d);
            for (seed, dep, rep) in &deps {
                let seed = seed.bind(bindings)?;
                let regular = !**rep && lst(&dep.kinds).next() == Some(&false) && seed.whole_1d() && pairs_regular;
                if regular {
                    let (rb, cb) = (slots.base(&sc.cref)?, slots.base(&seed.cref)?);
                    match bindings.is_empty() {
                        true => (0..sc.first_dim()?).for_each(|k| add(rb + k, cb + k)),
                        false => add(rb + flat, cb + flat),
                    }
                    continue;
                }
                for c in slots.offsets(&seed)? {
                    for &r in &sc_offs {
                        add(r, c);
                    }
                }
            }
        }
        Some(())
    })?;
    Some(())
}

/// `SimVar.index` per array base (the C template's `crefsHT` after `crefStripSubs`)
/// and per single element, which a partially covered array stores on its own
/// (the C template's `simVarExactFromHT`).
struct JacArraySlots {
    base: HashMap<String, usize>,
    exact: HashMap<String, HashMap<Vec<usize>, usize>>,
    /// A cref's subscript-stripped key, by the cref's address: the expansion asks
    /// for the same few crefs once per iteration.
    keys: std::cell::RefCell<HashMap<usize, Option<String>>>,
}

impl JacArraySlots {
    /// With `vbase`, the tmp variables are the virtual ones of the algebraic
    /// loops, from `vbase` on (the C template's `jacobianVarOffset`).
    fn of(jm: &SimCode::JacobianMatrix, vbase: Option<usize>) -> Option<JacArraySlots> {
        let mut base = HashMap::default();
        let mut exact = HashMap::default();
        for sv in lst(&jm.seedVars).cloned().chain(jac_listed_vars(jm)) {
            let Ok(mut index) = usize::try_from(sv.index) else {
                continue;
            };
            if matches!(sv.varKind, BackendDAE::VarKind::JAC_TMP_VAR) {
                index += vbase.unwrap_or(0);
            }
            let stripped = openmodelica_frontend_base::ComponentReference::crefStripSubs(&sv.name).ok()?;
            let key = sim_cref_key(&stripped).ok()?;
            if let Some(positions) = BoundCref::new(&sv.name, &[]).and_then(|b| b.single_positions()) {
                exact
                    .entry(key.clone())
                    .or_insert_with(HashMap::default)
                    .entry(positions)
                    .or_insert(index);
            }
            base.entry(key).or_insert(index);
        }
        Some(JacArraySlots {
            base,
            exact,
            keys: Default::default(),
        })
    }

    fn with_key<R>(&self, cr: &metamodelica::Ref<DAE::ComponentRef>, f: impl FnOnce(&str) -> Option<R>) -> Option<R> {
        let addr = &**cr as *const DAE::ComponentRef as usize;
        let mut keys = self.keys.borrow_mut();
        let key = keys.entry(addr).or_insert_with(|| {
            let stripped = openmodelica_frontend_base::ComponentReference::crefStripSubs(cr).ok()?;
            sim_cref_key(&stripped).ok()
        });
        f(key.as_deref()?)
    }

    fn base(&self, cr: &metamodelica::Ref<DAE::ComponentRef>) -> Option<usize> {
        self.with_key(cr, |k| self.base.get(k).copied())
    }

    fn offsets(&self, cr: &BoundCref) -> Option<Vec<usize>> {
        if let Some(positions) = cr.single_positions() {
            if let Some(index) = self.with_key(&cr.cref, |k| self.exact.get(k)?.get(&positions).copied()) {
                return Some(vec![index]);
            }
        }
        let base = self.base(&cr.cref)?;
        let mut offs = vec![0usize];
        for (dim, positions) in &cr.dims {
            let mut next = Vec::with_capacity(offs.len() * positions.len(*dim));
            for o in &offs {
                match positions {
                    Positions::All => next.extend((0..*dim).map(|p| o * dim + p)),
                    Positions::One(p) => next.push(o * dim + p),
                    Positions::Many(ps) => next.extend(ps.iter().map(|p| o * dim + p)),
                }
            }
            offs = next;
        }
        Some(offs.into_iter().map(|o| base + o).collect())
    }
}

/// The 0-based positions a subscript selects in its dimension.
enum Positions {
    /// A whole dimension.
    All,
    One(usize),
    Many(Vec<usize>),
}

impl Positions {
    fn is_all(&self) -> bool {
        matches!(self, Positions::All)
    }

    fn len(&self, dim: usize) -> usize {
        match self {
            Positions::All => dim,
            Positions::One(_) => 1,
            Positions::Many(ps) => ps.len(),
        }
    }
}

/// A sparsity cref with its iterators bound: per dimension, size and selected
/// positions.
struct BoundCref {
    cref: metamodelica::Ref<DAE::ComponentRef>,
    dims: Vec<(usize, Positions)>,
}

impl BoundCref {
    fn new(cr: &metamodelica::Ref<DAE::ComponentRef>, bindings: &Bindings) -> Option<BoundCref> {
        CrefShape::new(cr)?.bind(bindings)
    }

    /// The element positions if the cref is a single element of an array.
    fn single_positions(&self) -> Option<Vec<usize>> {
        if self.dims.is_empty() {
            return None;
        }
        self.dims
            .iter()
            .map(|(_, p)| match p {
                Positions::One(p) => Some(*p),
                Positions::Many(ps) if ps.len() == 1 => Some(ps[0]),
                _ => None,
            })
            .collect()
    }

    /// C's `crefSubs(cr) == {WHOLEDIM()}`.
    fn whole_1d(&self) -> bool {
        self.dims.len() == 1 && self.dims[0].1.is_all()
    }

    fn first_dim(&self) -> Option<usize> {
        self.dims.first().map(|(d, _)| *d)
    }
}

/// A sparsity cref's dimension sizes and subscripts (`None`: the whole dimension),
/// read once for every iteration to bind.
struct CrefShape<'a> {
    cref: &'a metamodelica::Ref<DAE::ComponentRef>,
    subs: Vec<(usize, Option<&'a DAE::Subscript>)>,
}

impl<'a> CrefShape<'a> {
    fn new(cr: &'a metamodelica::Ref<DAE::ComponentRef>) -> Option<CrefShape<'a>> {
        let mut subs_out = Vec::new();
        let mut part = cr;
        loop {
            let (ty, subs, next) = match &**part {
                DAE::ComponentRef::CREF_IDENT {
                    identType,
                    subscriptLst,
                    ..
                } => (identType, subscriptLst, None),
                DAE::ComponentRef::CREF_QUAL {
                    identType,
                    subscriptLst,
                    componentRef,
                    ..
                } => (identType, subscriptLst, Some(componentRef)),
                _ => return None,
            };
            let part_dims = type_dims(ty)?;
            let subs: Vec<&DAE::Subscript> = lst(subs).map(|s| &**s).collect();
            if subs.len() > part_dims.len() {
                return None;
            }
            for (k, &dim) in part_dims.iter().enumerate() {
                let sub = match subs.get(k) {
                    None | Some(DAE::Subscript::WHOLEDIM) | Some(DAE::Subscript::WHOLE_NONEXP { .. }) => None,
                    Some(s) => Some(*s),
                };
                subs_out.push((dim, sub));
            }
            match next {
                Some(n) => part = n,
                None => break,
            }
        }
        Some(CrefShape {
            cref: cr,
            subs: subs_out,
        })
    }

    fn bind(&self, bindings: &Bindings) -> Option<BoundCref> {
        let mut dims = Vec::with_capacity(self.subs.len());
        for &(dim, sub) in &self.subs {
            let positions = match sub {
                None => Positions::All,
                Some(DAE::Subscript::INDEX { exp }) => match bound_int(exp, bindings).map(|i| usize::try_from(i - 1)) {
                    Some(Ok(p)) => Positions::One(p),
                    Some(Err(_)) => Positions::Many(Vec::new()),
                    // A parameter: it can be any element.
                    None => Positions::Many((0..dim).collect()),
                },
                Some(DAE::Subscript::SLICE { exp }) => Positions::Many(
                    bound_ints(exp, bindings)?
                        .into_iter()
                        .filter_map(|v| usize::try_from(v - 1).ok())
                        .collect(),
                ),
                Some(_) => Positions::All,
            };
            dims.push((dim, positions));
        }
        Some(BoundCref {
            cref: self.cref.clone(),
            dims,
        })
    }
}

thread_local! {
    static PARAM_SIZES: std::cell::RefCell<Option<SizeParams>> = const { std::cell::RefCell::new(None) };
}

/// The sizes [`type_dims`] gives a dimension of a parameter: the parameters'
/// start values, which a model whose arrays are scalarized cannot change.
pub(super) fn set_param_sizes(sizes: Option<SizeParams>) {
    PARAM_SIZES.with(|p| *p.borrow_mut() = sizes);
}

fn param_size(exp: &DAE::Exp) -> Option<usize> {
    PARAM_SIZES.with(|p| {
        let mut p = p.borrow_mut();
        let sizes = p.as_mut()?;
        let sz = sizes.sz_of_exp(exp).ok()?;
        usize::try_from(sz.eval(&sizes.start_values())).ok()
    })
}

pub(super) fn type_dims(ty: &DAE::Type) -> Option<Vec<usize>> {
    let mut out = Vec::new();
    let mut ty = ty;
    while let DAE::Type::T_ARRAY { ty: inner, dims } = ty {
        for d in lst(dims) {
            match &**d {
                DAE::Dimension::DIM_INTEGER { integer } => out.push(usize::try_from(*integer).ok()?),
                DAE::Dimension::DIM_EXP { exp } => out.push(param_size(exp)?),
                _ => return None,
            }
        }
        ty = inner;
    }
    Some(out)
}

fn bound_int(exp: &metamodelica::Ref<DAE::Exp>, bindings: &Bindings) -> Option<i32> {
    affine_int(exp, bindings).or_else(|| const_int_exp(&*bound_exp(exp, bindings)?))
}

/// `exp` evaluated without substituting into it, when it is integer arithmetic
/// on literals, iterators and size parameters.
fn affine_int(exp: &DAE::Exp, bindings: &Bindings) -> Option<i32> {
    use DAE::Operator as O;
    match exp {
        DAE::Exp::ICONST { integer } => Some(*integer),
        DAE::Exp::CREF { componentRef, .. } => {
            let iter = match &**componentRef {
                DAE::ComponentRef::CREF_IDENT {
                    ident, subscriptLst, ..
                } if subscriptLst.is_empty() => bindings.iter().find(|(n, _)| *n == ident.as_str()),
                _ => None,
            };
            match iter {
                Some((_, v)) => const_int_exp(v),
                None => i32::try_from(param_size(exp)?).ok(),
            }
        }
        DAE::Exp::BINARY { exp1, operator, exp2 } => {
            let (a, b) = (affine_int(exp1, bindings)?, affine_int(exp2, bindings)?);
            match operator {
                O::ADD { .. } => a.checked_add(b),
                O::SUB { .. } => a.checked_sub(b),
                O::MUL { .. } => a.checked_mul(b),
                _ => None,
            }
        }
        _ => None,
    }
}

fn bound_ints(exp: &metamodelica::Ref<DAE::Exp>, bindings: &Bindings) -> Option<Vec<i32>> {
    match &*bound_exp(exp, bindings)? {
        DAE::Exp::ARRAY { array, .. } => lst(array).map(|e| const_int_exp(e)).collect(),
        DAE::Exp::RANGE { start, step, stop, .. } => {
            let (start, stop) = (const_int_exp(start)?, const_int_exp(stop)?);
            let step = match step {
                Some(s) => const_int_exp(s)?,
                None => 1,
            };
            if step == 0 {
                return None;
            }
            let mut out = Vec::new();
            let mut v = start;
            while (step > 0 && v <= stop) || (step < 0 && v >= stop) {
                out.push(v);
                v += step;
            }
            Some(out)
        }
        e => const_int_exp(e).map(|v| vec![v]),
    }
}

fn bound_exp(exp: &metamodelica::Ref<DAE::Exp>, bindings: &Bindings) -> Option<metamodelica::Ref<DAE::Exp>> {
    let mut e = exp.clone();
    for (name, value) in bindings {
        e = subst_iterator(&e, name, value).ok()?;
    }
    openmodelica_frontend_base::ExpressionSimplify::simplify1(e)
        .ok()
        .map(|(e, _)| e)
}

/// Iterator name -> value.
type Bindings<'a> = [(&'a str, metamodelica::Ref<DAE::Exp>)];

/// `f` for every iterator combination with its flat index, first iterator least
/// significant (C's `forIteratorBody`).
fn for_each_iteration(
    iters: &[&BackendDAE::SimIterator],
    mut f: impl FnMut(usize, &Bindings) -> Option<()>,
) -> Option<()> {
    let tables: Vec<_> = iters.iter().map(|i| iterator_bindings(i)).collect::<Result<_>>().ok()?;
    let total: usize = tables.iter().map(|(_, values, _)| values.len()).product();
    let mut pos = vec![0usize; tables.len()];
    let mut bindings: Vec<(&str, metamodelica::Ref<DAE::Exp>)> = Vec::new();
    for flat in 0..total {
        bindings.clear();
        for ((name, values, subs), &p) in tables.iter().zip(&pos) {
            bindings.push((name, values[p].clone()));
            for (sub_name, table) in subs {
                bindings.push((sub_name, table.get(p)?.clone()));
            }
        }
        f(flat, &bindings)?;
        for (p, (_, values, _)) in pos.iter_mut().zip(&tables) {
            *p += 1;
            if *p < values.len() {
                break;
            }
            *p = 0;
        }
    }
    Some(())
}

/// The ODE state Jacobian "A", if the backend emitted one at all.
fn jac_a_matrix(sim_code: &SimCode::SimCode) -> Option<&SimCode::JacobianMatrix> {
    lst(&sim_code.jacobianMatrices)
        .find(|j| &*j.matrixName == "A")
        .map(|j| &**j)
}

/// The ODE Jacobian's sparsity of a resizable model, for the runtime to expand
/// once the sizes are known. Rows and columns are the states' positions in the
/// layout: the constant-size states in `stateVars` order, then the runtime-sized;
/// with `c_order` all in `stateVars` order, as C's seed and result vectors.
pub(super) fn sym_jac_a(sim_code: &SimCode::SimCode, sizes: &mut SizeParams, c_order: bool) -> Option<SymPattern> {
    let jm = jac_a_matrix(sim_code)?;
    let mut fixed: Vec<(String, Vec<Sz>)> = Vec::new();
    let mut dynamic: Vec<(String, Vec<Sz>)> = Vec::new();
    for sv in lst(&sim_code.modelInfo.vars.stateVars) {
        let dims = sizes.dims(&sv.type_).ok()?;
        let stripped = strip_all_subs(&sv.name)?;
        let entry = (sim_cref_key(&stripped).ok()?, dims);
        match c_order || entry.1.iter().all(|d| d.is_const()) {
            true => fixed.push(entry),
            false => dynamic.push(entry),
        }
    }
    let (states, n) = sym_vars(fixed.into_iter().chain(dynamic));
    let virt = virtual_vars(jm, &n, sizes)?;
    sym_pattern(&jm.sparsityMatrix, n, (&states, 2), (&states, 1), Some(&virt), sizes)
}

/// The tmp variables of `jm` under their `$VIRT` names, at `n` plus their
/// Jacobian index (C's `jacobianVarOffset` with `_jac_vbase = n`).
fn virtual_vars(jm: &SimCode::JacobianMatrix, n: &Sz, sizes: &mut SizeParams) -> Option<Virtual> {
    use openmodelica_codegen_util::SimCodeCodegenUtil;
    let mut vars = HashMap::default();
    if let Some(table) = jm.crefsHT.as_ref() {
        for sv in jac_listed_vars(jm) {
            if !matches!(sv.varKind, BackendDAE::VarKind::JAC_TMP_VAR) || !is_virtual(&sv.name) {
                continue;
            }
            let index = SimCodeCodegenUtil::jacobianIndexExp(&sv, table.clone()).ok()?;
            let stripped = strip_all_subs(&sv.name)?;
            let key = sim_cref_key(&stripped).ok()?;
            let var = SymVar {
                base: n.clone() + sizes.sz_of_exp(&index).ok()?,
                dims: sizes.dims(&sv.type_).ok()?,
            };
            vars.insert(key, var);
        }
    }
    Some(Virtual {
        vars,
        n: jac_tmp_size(jm, sizes)?,
    })
}

/// The number of elements of the tmp variables of `jm`.
pub(super) fn jac_tmp_size(jm: &SimCode::JacobianMatrix, sizes: &mut SizeParams) -> Option<Sz> {
    let mut total = Sz::lit(0);
    for sv in lst(&jm.columns).flat_map(|c| lst(&c.columnVars)) {
        total = total + sizes.dims(&sv.type_).ok()?.into_iter().fold(Sz::lit(1), |a, d| a * d);
    }
    Some(total)
}

/// The Jacobian of a nonlinear system with runtime-sized unknowns: its sparsity,
/// for the runtime to expand, and where its rows and columns sit, keyed by the
/// crefs without the Jacobian's qualifier.
pub(super) struct SymNlsJac {
    pub(super) pattern: SymPattern,
}

/// Rows are the Jacobian's results in `index` order (the residual rows),
/// columns the `unknowns` in the order of the solver's `x`.
pub(super) fn sym_nls_jac(
    jm: &SimCode::JacobianMatrix,
    unknowns: Vec<(String, Vec<Sz>)>,
    sizes: &mut SizeParams,
) -> Option<SymNlsJac> {
    let mut results: Vec<_> = jac_listed_vars(jm)
        .into_iter()
        .filter(|sv| matches!(sv.varKind, BackendDAE::VarKind::JAC_VAR))
        .collect();
    results.sort_by_key(|sv| sv.index);
    let mut res_vars: Vec<(String, Vec<Sz>)> = Vec::with_capacity(results.len());
    for sv in results {
        let key = unqualified_key(&sv.name)?;
        if res_vars.last().is_none_or(|(k, _)| *k != key) {
            res_vars.push((key, sizes.dims(&sv.type_).ok()?));
        }
    }
    let (res_vars, _) = sym_vars(res_vars);
    let (cols, n) = sym_vars(unknowns);
    let pattern = sym_pattern(&jm.sparsityMatrix, n, (&res_vars, 1), (&cols, 1), None, sizes)?;
    Some(SymNlsJac { pattern })
}

/// `$pDER_X.a[i].b` -> `a.b`.
fn unqualified_key(cr: &metamodelica::Ref<DAE::ComponentRef>) -> Option<String> {
    let var = strip_all_subs(&strip_quals(cr, 1)?)?;
    sim_cref_key(&var).ok()
}

/// The variables laid out one after another, and their total length.
fn sym_vars(vars: impl IntoIterator<Item = (String, Vec<Sz>)>) -> (HashMap<String, SymVar>, Sz) {
    let mut out = HashMap::default();
    let mut at = Sz::lit(0);
    for (key, dims) in vars {
        let len = dims.iter().fold(Sz::lit(1), |a, d| a * d.clone());
        out.insert(key, SymVar { base: at.clone(), dims });
        at = at + len;
    }
    (out, at)
}

/// The virtual variables of the algebraic loops of a Jacobian (`$VIRT.x`), by
/// key, after the `n` rows and columns, and their number.
struct Virtual {
    vars: HashMap<String, SymVar>,
    n: Sz,
}

/// The rows of `sparsity` over the row and column variables, each found by the
/// crefs' name without that many leading qualifiers, and its algebraic loops
/// over `virt`.
fn sym_pattern(
    sparsity: &SimCode::Sparsity,
    n: Sz,
    rows: (&HashMap<String, SymVar>, usize),
    cols: (&HashMap<String, SymVar>, usize),
    virt: Option<&Virtual>,
    sizes: &mut SizeParams,
) -> Option<SymPattern> {
    let SimCode::Sparsity::SPARSITY {
        rows: sparsity_rows,
        loops,
        ..
    } = sparsity
    else {
        return None;
    };
    let loops: Vec<_> = lst(loops).collect();
    if !loops.is_empty() && virt.is_none() {
        return None;
    }
    let mut b = SymBuilder {
        pat: SymPattern {
            n,
            n_virt: virt.map_or(Sz::lit(0), |v| v.n.clone()),
            ..Default::default()
        },
        row_ids: HashMap::default(),
        col_ids: HashMap::default(),
        rows,
        cols,
        virt,
    };
    for row in lst(sparsity_rows) {
        let row = b.row(row, sizes)?;
        b.pat.rows.push(row);
    }
    for members in loops {
        let members = lst(members).map(|row| b.row(row, sizes)).collect::<Option<_>>()?;
        b.pat.loops.push(members);
    }
    Some(b.pat)
}

struct SymBuilder<'a> {
    pat: SymPattern,
    row_ids: HashMap<String, u32>,
    col_ids: HashMap<String, u32>,
    rows: (&'a HashMap<String, SymVar>, usize),
    cols: (&'a HashMap<String, SymVar>, usize),
    virt: Option<&'a Virtual>,
}

impl SymBuilder<'_> {
    fn row(&mut self, row: &SimCode::SparsityRow, sizes: &mut SizeParams) -> Option<SymRow> {
        let mut names = Vec::new();
        let mut iters = Vec::new();
        for it in lst(&row.equation_iterators) {
            let BackendDAE::SimIterator::SIM_ITERATOR_RANGE {
                name,
                start,
                step,
                size,
                sub_iter,
                ..
            } = it
            else {
                return None;
            };
            if lst(sub_iter).next().is_some() {
                return None;
            }
            names.push(cref_display(name).ok()?);
            iters.push(SymIter {
                start: sizes.sz_of_exp(start).ok()?,
                step: const_int_exp(step)? as i64,
                size: sizes.sz_of_exp(size).ok()?,
            });
        }
        let solved = lst(&row.solved_crefs)
            .map(|c| self.sym_ref(c, true, &names, sizes))
            .collect::<Option<_>>()?;
        let deps = lst(&row.dependencies)
            .map(|(seed, dep, rep)| {
                let seed = self.sym_ref(seed, false, &names, sizes)?;
                Some((seed, !*rep && lst(&dep.kinds).next() == Some(&false)))
            })
            .collect::<Option<_>>()?;
        Some(SymRow { iters, solved, deps })
    }

    fn sym_ref(
        &mut self,
        cr: &metamodelica::Ref<DAE::ComponentRef>,
        row: bool,
        names: &[String],
        sizes: &mut SizeParams,
    ) -> Option<openmodelica_sim_meta::sym_sparsity::SymRef> {
        let (vars_by_key, strip) = if row { self.rows } else { self.cols };
        let (ids, vars) = match row {
            true => (&mut self.row_ids, &mut self.pat.rows_vars),
            false => (&mut self.col_ids, &mut self.pat.cols_vars),
        };
        let (var_cref, var) = match self.virt.filter(|_| is_virtual(cr)) {
            Some(virt) => {
                let stripped = strip_all_subs(cr)?;
                let key = sim_cref_key(&stripped).ok()?;
                (cr.clone(), (key.clone(), virt.vars.get(&key)?))
            }
            None => {
                let var_cref = strip_quals(cr, strip)?;
                let stripped = strip_all_subs(&var_cref)?;
                let key = sim_cref_key(&stripped).ok()?;
                let var = vars_by_key.get(&key)?;
                (var_cref, (key, var))
            }
        };
        let (key, var) = var;
        let id = *ids.entry(key).or_insert_with(|| {
            vars.push(var.clone());
            vars.len() as u32 - 1
        });
        let subs = all_subs(&var_cref)
            .into_iter()
            .map(|s| sym_sub(&s, names, sizes))
            .collect::<Option<_>>()?;
        Some(openmodelica_sim_meta::sym_sparsity::SymRef { var: id, subs })
    }
}

/// The backend's virtual variable of an algebraic loop, `$VIRT.x`.
fn is_virtual(cr: &DAE::ComponentRef) -> bool {
    matches!(cr, DAE::ComponentRef::CREF_QUAL { ident, .. } if ident.as_str() == "$VIRT")
}

/// `cr` without its first `n` qualifiers (`$pDER_ODE_JAC.$DER.x` -> `x`).
fn strip_quals(cr: &metamodelica::Ref<DAE::ComponentRef>, n: usize) -> Option<metamodelica::Ref<DAE::ComponentRef>> {
    let mut cr = cr.clone();
    for _ in 0..n {
        cr = match &*cr {
            DAE::ComponentRef::CREF_QUAL { componentRef, .. } => componentRef.clone(),
            _ => return None,
        };
    }
    Some(cr)
}

fn strip_all_subs(cr: &metamodelica::Ref<DAE::ComponentRef>) -> Option<metamodelica::Ref<DAE::ComponentRef>> {
    openmodelica_frontend_base::ComponentReference::crefStripSubs(cr).ok()
}

/// Every subscript of `cr`, outermost component first.
fn all_subs(cr: &metamodelica::Ref<DAE::ComponentRef>) -> Vec<metamodelica::Ref<DAE::Subscript>> {
    let mut out = Vec::new();
    let mut node = cr;
    loop {
        match &**node {
            DAE::ComponentRef::CREF_IDENT { subscriptLst, .. } => {
                out.extend(lst(subscriptLst).cloned());
                return out;
            }
            DAE::ComponentRef::CREF_QUAL {
                subscriptLst,
                componentRef,
                ..
            } => {
                out.extend(lst(subscriptLst).cloned());
                node = componentRef;
            }
            _ => return out,
        }
    }
}

fn sym_sub(
    s: &DAE::Subscript,
    iters: &[String],
    sizes: &mut SizeParams,
) -> Option<openmodelica_sim_meta::sym_sparsity::SymSub> {
    use openmodelica_sim_meta::sym_sparsity::SymSub;
    Some(match s {
        DAE::Subscript::WHOLEDIM | DAE::Subscript::WHOLE_NONEXP { .. } => SymSub::All,
        DAE::Subscript::INDEX { exp } => sym_index(exp, iters, sizes)?,
        DAE::Subscript::SLICE { exp } => match &**exp {
            DAE::Exp::RANGE { start, step, stop, .. } => SymSub::Slice {
                start: affine(start, iters, sizes)?,
                step: step.as_ref().map_or(Some(1), |s| const_int_exp(s))? as i64,
                stop: affine(stop, iters, sizes)?,
            },
            DAE::Exp::ARRAY { .. } => return None,
            exp => sym_index(exp, iters, sizes)?,
        },
    })
}

/// An index: affine in the iterators, or chosen by conditions that are.
fn sym_index(
    exp: &DAE::Exp,
    iters: &[String],
    sizes: &mut SizeParams,
) -> Option<openmodelica_sim_meta::sym_sparsity::SymSub> {
    use openmodelica_sim_meta::sym_sparsity::SymSub;
    match exp {
        DAE::Exp::IFEXP {
            expCond,
            expThen,
            expElse,
        } => Some(SymSub::IndexIf {
            cond: sym_cond(expCond, iters, sizes)?,
            then: Box::new(sym_index(expThen, iters, sizes)?),
            els: Box::new(sym_index(expElse, iters, sizes)?),
        }),
        exp => Some(SymSub::Index(affine(exp, iters, sizes)?)),
    }
}

fn sym_cond(
    exp: &DAE::Exp,
    iters: &[String],
    sizes: &mut SizeParams,
) -> Option<Vec<openmodelica_sim_meta::sym_sparsity::SymRel>> {
    use DAE::Operator as O;
    use openmodelica_sim_meta::sym_sparsity::{RelOp, SymRel};
    match exp {
        DAE::Exp::LBINARY {
            exp1,
            operator: O::AND { .. },
            exp2,
        } => {
            let mut c = sym_cond(exp1, iters, sizes)?;
            c.extend(sym_cond(exp2, iters, sizes)?);
            Some(c)
        }
        DAE::Exp::RELATION {
            exp1, operator, exp2, ..
        } => {
            let op = match operator {
                O::LESS { .. } => RelOp::Lt,
                O::LESSEQ { .. } => RelOp::Le,
                O::GREATER { .. } => RelOp::Gt,
                O::GREATEREQ { .. } => RelOp::Ge,
                O::EQUAL { .. } => RelOp::Eq,
                O::NEQUAL { .. } => RelOp::Ne,
                _ => return None,
            };
            Some(vec![SymRel {
                lhs: affine(exp1, iters, sizes)?,
                op,
                rhs: affine(exp2, iters, sizes)?,
            }])
        }
        _ => None,
    }
}

/// `exp` as a constant plus integer multiples of the loop iterators.
fn affine(
    exp: &DAE::Exp,
    iters: &[String],
    sizes: &mut SizeParams,
) -> Option<openmodelica_sim_meta::sym_sparsity::Affine> {
    use DAE::Operator as O;
    use openmodelica_sim_meta::sym_sparsity::Affine;
    let konst = |c: Sz| Affine {
        c,
        k: vec![0; iters.len()],
    };
    Some(match exp {
        DAE::Exp::CREF { componentRef, .. } => {
            if let DAE::ComponentRef::CREF_IDENT {
                ident, subscriptLst, ..
            } = &**componentRef
                && subscriptLst.is_empty()
                && let Some(i) = iters.iter().position(|n| n == ident.as_str())
            {
                let mut a = konst(Sz::lit(0));
                a.k[i] = 1;
                return Some(a);
            }
            konst(sizes.sz_of_exp(exp).ok()?)
        }
        DAE::Exp::UNARY {
            operator: O::UMINUS { .. },
            exp,
        } => {
            let a = affine(exp, iters, sizes)?;
            Affine {
                c: -a.c,
                k: a.k.iter().map(|k| -k).collect(),
            }
        }
        DAE::Exp::CAST { exp, .. } => affine(exp, iters, sizes)?,
        DAE::Exp::BINARY { exp1, operator, exp2 } => {
            let (a, b) = (affine(exp1, iters, sizes)?, affine(exp2, iters, sizes)?);
            let is_const = |x: &Affine| x.k.iter().all(|&k| k == 0);
            match operator {
                O::ADD { .. } => Affine {
                    c: a.c + b.c,
                    k: a.k.iter().zip(&b.k).map(|(x, y)| x + y).collect(),
                },
                O::SUB { .. } => Affine {
                    c: a.c - b.c,
                    k: a.k.iter().zip(&b.k).map(|(x, y)| x - y).collect(),
                },
                O::MUL { .. } if is_const(&a) => {
                    let f = a.c.as_const()?;
                    Affine {
                        c: b.c * f,
                        k: b.k.iter().map(|k| k * f).collect(),
                    }
                }
                O::MUL { .. } if is_const(&b) => {
                    let f = b.c.as_const()?;
                    Affine {
                        c: a.c * f,
                        k: a.k.iter().map(|k| k * f).collect(),
                    }
                }
                _ if is_const(&a) && is_const(&b) => konst(sizes.sz_of_exp(exp).ok()?),
                _ => return None,
            }
        }
        _ => konst(sizes.sz_of_exp(exp).ok()?),
    })
}
