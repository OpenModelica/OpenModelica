//! Jacobian sparsity patterns and colorings (NLS, linear, the A matrix).

use super::*;
use openmodelica_sim_meta::sym_sparsity::{SymIter, SymPattern, SymRow, SymVar};

/// A nonlinear system's Jacobian sparsity in CSC — `colptr` (`n+1`), `rowidx`
/// (`nnz`) and the column coloring. Columns and rows are positional, as C's
/// `evalJacobian` indexes `seedVars[column]` / `resultVars[row]`.
pub(super) struct NlsJacPattern {
    pub(super) colptr: Vec<i32>,
    pub(super) rowidx: Vec<i32>,
    pub(super) colors: Vec<Vec<u32>>,
}

impl NlsJacPattern {
    pub(super) fn passes_sanity_check(&self, n: usize) -> bool {
        sparsity_sanity_check(&self.colptr, &self.rowidx, self.colptr.len() - 1, n)
    }

    /// C's `colorCols`, 0-based. A column the backend left out of the colouring gets
    /// one of its own.
    pub(super) fn color_of_column(&self, n: usize) -> Vec<i32> {
        let mut of = vec![-1i32; n];
        for (c, cols) in self.colors.iter().enumerate() {
            for &col in cols {
                if let Some(slot) = of.get_mut(col as usize) {
                    *slot = c as i32;
                }
            }
        }
        let mut next = self.colors.len() as i32;
        for slot in of.iter_mut().filter(|s| **s < 0) {
            *slot = next;
            next += 1;
        }
        of
    }

    /// C keeps a pattern that is not `n × n`; no solver here could use one.
    pub(super) fn is_square(&self, n: usize) -> bool {
        self.colptr.len() == n + 1 && self.rowidx.iter().all(|&r| (r as usize) < n)
    }
}

/// The two patterns C can carry, in the order `functionNonLinearResiduals` picks
/// them, minus what C's `sparsitySanityCheck` rejects.
pub(super) fn nls_jac_pattern(jm: &SimCode::JacobianMatrix, n: usize) -> Option<NlsJacPattern> {
    let pat = nls_jac_pattern_raw(jm, n)?;
    (pat.passes_sanity_check(n) && pat.is_square(n)).then_some(pat)
}

/// The pattern as the backend emitted it, before C's sanity check.
pub(super) fn nls_jac_pattern_raw(jm: &SimCode::JacobianMatrix, n: usize) -> Option<NlsJacPattern> {
    match &jm.sparsityMatrix {
        SimCode::Sparsity::SPARSITY { .. } => nls_jac_pattern_resizable(jm, n),
        _ => nls_jac_pattern_static(jm, n),
    }
}

/// C's `sparsitySanityCheck`; `size_cols` is what the pattern was built with,
/// which need not be `n`.
fn sparsity_sanity_check(colptr: &[i32], rowidx: &[i32], size_cols: usize, n: usize) -> bool {
    if n == 0 || rowidx.len() < n {
        return false;
    }
    if (1..size_cols.min(n)).any(|i| colptr[i] == colptr[i - 1]) {
        return false;
    }
    let mut seen = vec![false; n];
    for &r in &rowidx[..colptr[size_cols] as usize] {
        if let Some(s) = seen.get_mut(r as usize) {
            *s = true;
        }
    }
    seen.iter().all(|&s| s)
}

/// C's `generateStaticSparseData`: one `sparsity` entry per column holding its
/// nonzero rows, coloring precomputed in `coloredCols`.
fn nls_jac_pattern_static(jm: &SimCode::JacobianMatrix, n: usize) -> Option<NlsJacPattern> {
    let mut cols: Vec<Vec<i32>> = lst(&jm.sparsity)
        .map(|(_, rows)| lst(rows).copied().collect())
        .collect();
    if cols.iter().flatten().any(|&r| r < 0) {
        return None;
    }
    let (colptr, rowidx) = csc_from_columns(&mut cols)?;
    // A coloring that is not a partition of the columns would drop or double-count
    // entries, so recompute instead of trusting it.
    let colors: Vec<Vec<u32>> = lst(&jm.coloredCols)
        .map(|grp| lst(grp).map(|&c| c as u32).collect())
        .collect();
    let mut seen = vec![false; n];
    let partition = cols.len() == n
        && colors
            .iter()
            .flatten()
            .all(|&c| (c as usize) < n && !core::mem::replace(&mut seen[c as usize], true))
        && seen.iter().all(|&s| s);
    let colors = match (partition, rowidx.iter().all(|&r| (r as usize) < cols.len())) {
        (true, _) => colors,
        (false, true) => computed_coloring(&colptr, &rowidx, cols.len()),
        (false, false) => (0..cols.len() as u32).map(|c| vec![c]).collect(),
    };
    Some(NlsJacPattern { colptr, rowidx, colors })
}

/// C's `initialResizableAnalyticJacobian<M>`, with the equation iterators expanded
/// at build time. A regular whole-array dependency of a whole-array unknown pairs
/// element-wise (`resizableColCountRegular`); everything else is the cross product.
pub(super) fn resizable_rows_by_col(
    jm: &SimCode::JacobianMatrix,
    n_cols: usize,
    n_rows: usize,
) -> Option<Vec<Vec<i32>>> {
    let SimCode::Sparsity::SPARSITY { rows, .. } = &jm.sparsityMatrix else {
        return None;
    };
    let slots = JacArraySlots::of(jm)?;
    let mut cols: Vec<Vec<i32>> = vec![Vec::new(); n_cols];
    let mut add = |r: usize, c: usize| {
        if r < n_rows && c < n_cols {
            cols[c].push(r as i32);
        }
    };
    for row in lst(rows) {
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
    }
    Some(cols)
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
    fn of(jm: &SimCode::JacobianMatrix) -> Option<JacArraySlots> {
        let mut base = HashMap::default();
        let mut exact = HashMap::default();
        for sv in lst(&jm.seedVars).cloned().chain(jac_listed_vars(jm)) {
            let Ok(index) = usize::try_from(sv.index) else { continue };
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
                Some(DAE::Subscript::INDEX { exp }) => match usize::try_from(bound_int(exp, bindings)? - 1) {
                    Ok(p) => Positions::One(p),
                    Err(_) => Positions::Many(Vec::new()),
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

/// While alive, [`type_dims`] sizes a dimension given by Integer parameters
/// from their start values, as a model that is not resizable is laid out.
pub(super) struct ParamSizesScope;

impl ParamSizesScope {
    pub(super) fn new(vars: &SimCodeVar::SimVars) -> Result<ParamSizesScope> {
        let sizes = SizeParams::quiet(vars)?;
        PARAM_SIZES.with(|p| *p.borrow_mut() = Some(sizes));
        Ok(ParamSizesScope)
    }
}

impl Drop for ParamSizesScope {
    fn drop(&mut self) {
        PARAM_SIZES.with(|p| *p.borrow_mut() = None);
    }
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
/// on literals and iterators.
fn affine_int(exp: &DAE::Exp, bindings: &Bindings) -> Option<i32> {
    use DAE::Operator as O;
    match exp {
        DAE::Exp::ICONST { integer } => Some(*integer),
        DAE::Exp::CREF { componentRef, .. } => match &**componentRef {
            DAE::ComponentRef::CREF_IDENT {
                ident, subscriptLst, ..
            } if subscriptLst.is_empty() => const_int_exp(&bindings.iter().find(|(n, _)| *n == ident.as_str())?.1),
            _ => None,
        },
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

/// Built at C's size (`numScalarElems(seedVars)` columns, rows unguarded) so the
/// sanity check sees what C's does.
fn nls_jac_pattern_resizable(jm: &SimCode::JacobianMatrix, _n: usize) -> Option<NlsJacPattern> {
    let n_cols = jac_seed_scalar_count(jm)?;
    let mut cols = resizable_rows_by_col(jm, n_cols, usize::MAX)?;
    let (colptr, rowidx) = csc_from_columns(&mut cols)?;
    let colors = match rowidx.iter().all(|&r| (r as usize) < n_cols) {
        true => computed_coloring(&colptr, &rowidx, n_cols),
        false => (0..n_cols as u32).map(|c| vec![c]).collect(),
    };
    Some(NlsJacPattern { colptr, rowidx, colors })
}

/// Per-column row lists → CSC, sorted and deduplicated. `None` for an all-zero
/// Jacobian.
fn csc_from_columns(cols: &mut [Vec<i32>]) -> Option<(Vec<i32>, Vec<i32>)> {
    let mut colptr = vec![0i32; cols.len() + 1];
    let mut rowidx: Vec<i32> = Vec::new();
    for (c, rows) in cols.iter_mut().enumerate() {
        rows.sort_unstable();
        rows.dedup();
        rowidx.extend_from_slice(rows);
        colptr[c + 1] = rowidx.len() as i32;
    }
    (!rowidx.is_empty()).then_some((colptr, rowidx))
}

/// C's `computeColumnColoring`: one column-equation pass per group of columns
/// sharing no row.
fn computed_coloring(colptr: &[i32], rowidx: &[i32], n: usize) -> Vec<Vec<u32>> {
    let (color_ptr, color_cols) = crate::CodegenWasmJitFunctions::lin_jac_coloring(colptr, rowidx, n);
    (0..color_ptr.len() - 1)
        .map(|c| {
            color_cols[color_ptr[c] as usize..color_ptr[c + 1] as usize]
                .iter()
                .map(|&j| j as u32)
                .collect()
        })
        .collect()
}

/// C's `sparsityNonzeros`: a resizable pattern counts its rows' dependencies
/// unexpanded.
pub(super) fn sparsity_nonzeros(jm: &SimCode::JacobianMatrix) -> Option<usize> {
    if lst(&jm.sparsity).next().is_some() {
        return Some(lst(&jm.sparsity).map(|(_, rows)| count(rows)).sum());
    }
    match &jm.sparsityMatrix {
        SimCode::Sparsity::SPARSITY { rows, .. } => Some(lst(rows).map(|r| count(&r.dependencies)).sum()),
        SimCode::Sparsity::EMPTY => None,
    }
}

/// The nonzero count of a nonlinear system's Jacobian, matching C's
/// `initializeNonlinearSystemData` (`sparsePattern->nnz`).
pub(super) fn nls_system_nnz(nlsystem: &SimCode::NonlinearSystem) -> usize {
    let Some(jm) = nlsystem.jacobianMatrix.as_ref() else {
        return 0;
    };
    let n = nls_crefs(nlsystem).len();
    nls_jac_pattern(jm, n).map_or(0, |p| p.rowidx.len())
}

/// Row coloring for the adjoint evaluation: rows seeded together share no column.
pub(super) fn row_coloring(rows_by_col: &[Vec<u32>], n: usize) -> Vec<Vec<u32>> {
    let mut cols_by_row: Vec<Vec<i32>> = vec![Vec::new(); n];
    for (c, rows) in rows_by_col.iter().enumerate() {
        for &r in rows {
            cols_by_row[r as usize].push(c as i32);
        }
    }
    match csc_from_columns(&mut cols_by_row) {
        Some((colptr, rowidx)) => computed_coloring(&colptr, &rowidx, n),
        None => (0..n as u32).map(|r| vec![r]).collect(),
    }
}

/// The ODE state Jacobian "A", if the backend emitted one at all.
fn jac_a_matrix(sim_code: &SimCode::SimCode) -> Option<&SimCode::JacobianMatrix> {
    lst(&sim_code.jacobianMatrices)
        .find(|j| &*j.matrixName == "A")
        .map(|j| &**j)
}

pub(super) fn build_jac_a_info(sim_code: &SimCode::SimCode, n_states: u32) -> Option<JacAInfo> {
    if n_states == 0 {
        return None;
    }
    let jac = jac_a_matrix(sim_code)?;
    let info = jac_pattern_info(jac, n_states as usize)?;
    if std::env::var("OMC_WASM_SIM_BENCH").is_ok() {
        let nnz: usize = info.rows_by_col.iter().map(|r| r.len()).sum();
        eprintln!("wasm-jit jac-A: n={n_states} colors={} nnz={nnz}", info.colors.len());
    }
    Some(info)
}

/// One Jacobian matrix's `n × n` sparsity + coloring, or `None` when the backend
/// left either out (or produced indices out of range), in which case the caller
/// falls back to a solver-internal numerical Jacobian.
pub(super) fn jac_pattern_info(jac: &SimCode::JacobianMatrix, n: usize) -> Option<JacAInfo> {
    if n == 0 {
        return None;
    }
    let (rows_by_col, colors): (Vec<Vec<u32>>, Vec<Vec<u32>>) = match &jac.sparsityMatrix {
        SimCode::Sparsity::SPARSITY { .. } => {
            if jac_seed_scalar_count(jac)? != n {
                return None;
            }
            let mut cols = resizable_rows_by_col(jac, n, n)?;
            let (colptr, rowidx) = csc_from_columns(&mut cols)?;
            let colors = computed_coloring(&colptr, &rowidx, n);
            (
                cols.iter().map(|c| c.iter().map(|&r| r as u32).collect()).collect(),
                colors,
            )
        }
        _ => {
            // sparsity: positional per column → 0-based nonzero rows (CSC), one entry per
            // column (empty columns carry an empty row list).
            let rows_by_col = lst(&jac.sparsity)
                .map(|(_, rows)| lst(rows).map(|r| *r as u32).collect())
                .collect();
            // coloredCols: each color → its 0-based column indices.
            let colors = lst(&jac.coloredCols)
                .map(|grp| lst(grp).map(|c| *c as u32).collect())
                .collect();
            (rows_by_col, colors)
        }
    };
    if rows_by_col.len() != n
        || colors.is_empty()
        || colors.iter().flatten().any(|&c| c as usize >= n)
        || rows_by_col.iter().flatten().any(|&r| r as usize >= n)
    {
        return None;
    }
    Some(JacAInfo {
        n: n as u32,
        colors,
        rows_by_col,
        sym: None,
    })
}

/// The ODE Jacobian's sparsity of a resizable model, for the runtime to expand
/// once the sizes are known. Rows and columns are the states' positions in the
/// layout: the constant-size states in `stateVars` order, then the runtime-sized;
/// with `c_order` all in `stateVars` order, as C's seed and result vectors.
pub(super) fn sym_jac_a(sim_code: &SimCode::SimCode, sizes: &mut SizeParams, c_order: bool) -> Option<SymPattern> {
    let jm = jac_a_matrix(sim_code)?;
    let SimCode::Sparsity::SPARSITY { rows, .. } = &jm.sparsityMatrix else {
        return None;
    };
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
    sym_pattern(rows, n, (&states, 2), (&states, 1), sizes)
}

/// The Jacobian of a nonlinear system with runtime-sized unknowns: its sparsity,
/// for the runtime to expand, and where its rows and columns sit, keyed by the
/// crefs without the Jacobian's qualifier.
pub(super) struct SymNlsJac {
    pub(super) pattern: SymPattern,
    rows: HashMap<String, SymVar>,
    cols: HashMap<String, SymVar>,
}

/// Rows are the Jacobian's results in `index` order (the residual rows),
/// columns the `unknowns` in the order of the solver's `x`.
pub(super) fn sym_nls_jac(
    jm: &SimCode::JacobianMatrix,
    unknowns: Vec<(String, Vec<Sz>)>,
    sizes: &mut SizeParams,
) -> Option<SymNlsJac> {
    let SimCode::Sparsity::SPARSITY { rows, .. } = &jm.sparsityMatrix else {
        return None;
    };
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
    let pattern = sym_pattern(rows, n, (&res_vars, 1), (&cols, 1), sizes)?;
    Some(SymNlsJac {
        pattern,
        rows: res_vars,
        cols,
    })
}

/// Where a variable of a runtime-sized system's Jacobian lives: in the seed
/// vector or the result vector at that element, or in a region of its own.
pub(super) enum JacPlace {
    Seed(Sz),
    Result(Sz),
    Tmp,
}

/// The variables the Jacobian's equations use, with their places and
/// dimensions; `None` when its equations cannot be lowered.
pub(super) fn sym_nls_jac_vars(
    jm: &metamodelica::Ref<SimCode::JacobianMatrix>,
    jac: &SymNlsJac,
    sizes: &mut SizeParams,
) -> Option<Vec<(String, JacPlace, Vec<Sz>)>> {
    use BackendDAE::VarKind as K;
    if lst(&jm.columns)
        .next()
        .is_none_or(|c| lst(&c.columnEqns).next().is_none())
        || !jac_lowerable(jm)
    {
        return None;
    }
    let mut seen = HashSet::default();
    let mut out = Vec::new();
    for sv in lst(&jm.seedVars).cloned().chain(jac_listed_vars(jm)) {
        let key = sim_cref_key(&sv.name).ok()?;
        if !seen.insert(key.clone()) {
            continue;
        }
        let (place, dims) = match sv.varKind {
            K::SEED_VAR => {
                let v = jac.cols.get(&unqualified_key(&sv.name)?)?;
                (JacPlace::Seed(v.base.clone()), v.dims.clone())
            }
            K::JAC_VAR => {
                let v = jac.rows.get(&unqualified_key(&sv.name)?)?;
                (JacPlace::Result(v.base.clone()), v.dims.clone())
            }
            K::JAC_TMP_VAR => (JacPlace::Tmp, sizes.dims(&sv.type_).ok()?),
            _ => return None,
        };
        out.push((key, place, dims));
    }
    Some(out)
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

/// `rows` over the row and column variables, each found by the crefs' name
/// without that many leading qualifiers.
fn sym_pattern(
    rows: &List<SimCode::SparsityRow>,
    n: Sz,
    (row_vars, row_quals): (&HashMap<String, SymVar>, usize),
    (col_vars, col_quals): (&HashMap<String, SymVar>, usize),
    sizes: &mut SizeParams,
) -> Option<SymPattern> {
    let mut pat = SymPattern {
        n,
        ..Default::default()
    };
    let mut row_ids: HashMap<String, u32> = HashMap::default();
    let mut col_ids: HashMap<String, u32> = HashMap::default();
    for row in lst(rows) {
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
        let mut sym_ref = |cr: &metamodelica::Ref<DAE::ComponentRef>,
                           (vars_by_key, strip): (&HashMap<String, SymVar>, usize),
                           ids: &mut HashMap<String, u32>,
                           vars: &mut Vec<SymVar>| {
            let var_cref = strip_quals(cr, strip)?;
            let stripped = strip_all_subs(&var_cref)?;
            let key = sim_cref_key(&stripped).ok()?;
            let var = vars_by_key.get(&key)?;
            let id = *ids.entry(key).or_insert_with(|| {
                vars.push(var.clone());
                vars.len() as u32 - 1
            });
            let subs = all_subs(&var_cref)
                .into_iter()
                .map(|s| sym_sub(&s, &names, sizes))
                .collect::<Option<_>>()?;
            Some(openmodelica_sim_meta::sym_sparsity::SymRef { var: id, subs })
        };
        let solved = lst(&row.solved_crefs)
            .map(|c| sym_ref(c, (row_vars, row_quals), &mut row_ids, &mut pat.rows_vars))
            .collect::<Option<_>>()?;
        let deps = lst(&row.dependencies)
            .map(|(seed, dep, rep)| {
                let seed = sym_ref(seed, (col_vars, col_quals), &mut col_ids, &mut pat.cols_vars)?;
                Some((seed, !*rep && lst(&dep.kinds).next() == Some(&false)))
            })
            .collect::<Option<_>>()?;
        pat.rows.push(SymRow { iters, solved, deps });
    }
    Some(pat)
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
        DAE::Subscript::INDEX { exp } => SymSub::Index(affine(exp, iters, sizes)?),
        DAE::Subscript::SLICE { exp } => match &**exp {
            DAE::Exp::RANGE { start, step, stop, .. } => SymSub::Slice {
                start: affine(start, iters, sizes)?,
                step: step.as_ref().map_or(Some(1), |s| const_int_exp(s))? as i64,
                stop: affine(stop, iters, sizes)?,
            },
            DAE::Exp::ARRAY { .. } => return None,
            exp => SymSub::Index(affine(exp, iters, sizes)?),
        },
    })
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
