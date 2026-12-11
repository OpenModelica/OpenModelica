//! The variable->slot map (`SimVarMap`), scalarization of array variables,
//! array/const groups, and the result-variable list.

use super::*;
use crate::CodegenWasmJitFunctions::sizes::{meta_off, sim_offset};
use openmodelica_sim_meta::Sz;

/// Byte offset of `time` within `SimData`.
pub(super) const TIME_OFF: u32 = 0;

/// Byte offset of the first real variable (`realVars[0]`, a state).
pub(super) const REAL_OFF: u32 = 8;

/// The data the equation-function lowering needs to resolve component
/// references: the cref->slot map and the per-variable start expressions.
#[derive(Clone)]
pub(crate) struct SimVarMap {
    /// Shared with every [`SimCtx`] rather than copied per generated function, so
    /// filled through `Arc::make_mut` (single owner until emission starts).
    pub(crate) vars: Arc<VarTable>,
    pub(super) starts: Arc<KeyTable<StartExps>>,
    /// State cref key -> its start-value slot; when present, `$START.<key>` reads the
    /// slot instead of the inline expression.
    pub(super) start_slots: Arc<KeyTable<StartSlot>>,
    /// Alias cref key -> (target cref key, negation); `$START.<alias>` reads the
    /// target's start, as C does.
    pub(super) start_aliases: Arc<KeyTable<AliasTarget>>,
    /// Finalized array-variable groups (base cref key -> contiguous slot range).
    pub(super) array_groups: Arc<HashMap<String, ArrayGroup>>,
    /// The arrays that are not one contiguous range (see `ScatterGroup`).
    pub(super) scatter_groups: Arc<HashMap<String, ScatterGroup>>,
    /// `varKind = CONST` variables own no `SimData` slot: a reference is the
    /// binding literal, as in C's `varArrayNameValues`. `const_groups` is the
    /// `array_groups` counterpart, `const_acc` its transient accumulator.
    pub(super) consts: Arc<HashMap<String, metamodelica::Ref<DAE::Exp>>>,
    pub(super) const_groups: Arc<HashMap<String, ConstGroup>>,
    const_acc: HashMap<String, Vec<(Vec<i32>, metamodelica::Ref<DAE::Exp>, WTy)>>,
    /// External object cref key -> the mangled name of its class's destructor.
    pub(super) extobj_dtors: Arc<HashMap<String, String>>,
    /// Transient accumulator: base cref key -> the scalarized elements seen.
    /// Finalized into `array_groups` / `scatter_groups` at the end of
    /// [`build_var_map`].
    pub(super) array_acc: HashMap<String, Vec<AccElem>>,
    /// `SimData` byte offset of the `terminate` flag (see [`SimLayout`]).
    pub(super) terminate_off: SimOff,
    pub(super) terminal_off: SimOff,
    pub(super) initial_off: SimOff,
    /// `SimData` byte offset of the fired `terminate`'s message + source position.
    pub(super) term_info_off: SimOff,
    /// `SimData` byte offset of the nonlinear-solver failure flag (see [`SimLayout`]).
    pub(super) nls_fail_off: SimOff,
    /// `SES_NONLINEAR` system index -> its `rt_solve_nls` job. Filled by
    /// [`collect_nls_jobs`] before the equation functions are lowered.
    pub(super) nls_jobs: Arc<HashMap<i32, NlsJob>>,
    /// `SimGenericCall` index -> the shared for-loop body (`generic_loop_calls`).
    pub(super) generic_calls: Arc<HashMap<i32, SimCode::SimGenericCall>>,
    /// `SimCode.checkedDivisors`, as `dumped_exp` keys.
    pub(super) checked_divisors: Arc<HashSet<String>>,
    /// Number of `sample(...)` time events (see [`SampleInfo`]).
    pub(super) n_samples: u32,
    /// `SimData` byte offset of the per-sample `active` flags (`SimLayout`).
    pub(super) sample_active_off: SimOff,
    /// `SimData` byte offset of the held relation values (`SimLayout::relations_off`).
    pub(super) relations_off: SimOff,
    /// `SimData` byte offset of the relation-evaluation-mode flag.
    pub(super) rel_fresh_off: SimOff,
    /// `SimData` byte offset of the held relation snapshot (`SimLayout::stored_rel_off`).
    pub(super) stored_rel_off: SimOff,
    /// `SimData` byte offset of `relationsPre` (`SimLayout::relations_pre_off`).
    pub(super) relations_pre_off: SimOff,
    /// `SimData` byte offset of `relationsSettled` (`SimLayout::rel_settled_off`).
    pub(super) rel_settled_off: SimOff,
    /// `SimData` byte offset of `relationsOutside` (`SimLayout::rel_outside_off`).
    pub(super) rel_outside_off: SimOff,
    /// `SimData` byte offset of the mark flag (`SimLayout::mark_rel_outside_off`).
    pub(super) mark_rel_outside_off: SimOff,
    /// Number of indexed relations (bounds the `relations[]` region).
    pub(super) n_relations: u32,
    /// `SimData` byte offset of the held math-event values (`mathEventsValuePre`).
    pub(super) mathevents_off: SimOff,
    /// Number of math-event slots (bounds the `mathEventsValuePre` region).
    pub(super) n_mathevents: u32,
    /// `SimData` byte offset of the homotopy parameter lambda (`SimLayout`).
    pub(super) lambda_off: SimOff,
    /// `SimData` byte offset of C's `skipStartEquations` flag (`SimLayout`).
    pub(super) skip_start_off: SimOff,
    /// C's `homotopyMethod` code (`SimLayout::homotopy_method`).
    pub(super) homotopy_method: u8,
    /// `SimCtx::old_real`.
    pub(super) old_real: Option<(SimOff, SimOff, SimOff)>,
    /// `SimData` byte offset of the zero-crossing hysteresis tolerance (`SimCtx::zctol_off`).
    pub(super) zctol_off: SimOff,
    /// `SimData` byte offset of `zeroCrossingsPre` (`SimLayout::zc_pre_off`).
    pub(super) zc_pre_off: SimOff,
    /// `SimData` byte offset of the `$_clkfire` flags (`SimLayout::clock_fire_off`).
    pub(super) clock_fire_off: SimOff,
    /// Number of `delay(...)` expression buffers (`delayedExps.maxDelayedIndex + 1`).
    pub(super) n_delays: u32,
    /// Number of `spatialDistribution(...)` operators (`spatialInfo.maxIndex + 1`).
    pub(super) n_spatial: u32,
    /// `+profiling`'s clock plan (`SimCtx::prof`).
    pub(super) prof: Option<Arc<ProfPlan>>,
    /// `SimCtx::jacobian`.
    pub(super) jacobian: bool,
}

/// The result variables; an array's elements may be one entry ([`VarArray`]).
#[derive(Default)]
pub(super) struct ResultList {
    pub(super) vars: Vec<ResultVar>,
    pub(super) arrays: Vec<VarArray>,
    /// Per entry of `arrays`: the dims of a runtime-sized one, else empty.
    pub(super) sz_dims: Vec<Vec<Sz>>,
}

impl ResultList {
    /// Every entry its own element, except those sized at runtime.
    pub(super) fn expand(&mut self) {
        let arrays = core::mem::take(&mut self.arrays);
        let sz_dims = core::mem::take(&mut self.sz_dims);
        let (fixed, kept): (Vec<_>, Vec<_>) = arrays.into_iter().zip(sz_dims).partition(|(_, d)| d.is_empty());
        let fixed: Vec<VarArray> = fixed.into_iter().map(|(a, _)| a).collect();
        let vars = core::mem::take(&mut self.vars);
        let mut grown = vec![0u32; vars.len() + 1];
        for a in &fixed {
            grown[a.var as usize + 1] = a.dims.iter().product::<u32>().saturating_sub(1);
        }
        for i in 1..grown.len() {
            grown[i] += grown[i - 1];
        }
        self.vars = expand_var_arrays(vars, &fixed);
        for (mut a, d) in kept {
            a.var += grown[a.var as usize];
            self.arrays.push(a);
            self.sz_dims.push(d);
        }
    }

    /// The entry of a runtime-sized array at `slot`.
    pub(super) fn push_dyn(&mut self, dv: &DynVar, slot: SimSlot, filter_extra: u8) -> Result<()> {
        let ones = vec![1; dv.dims.len()];
        let brackets = !openmodelica_util::Config::modelicaOutput()?;
        let first = cref_display(&cref_with_indices(&dv.sv.name, &ones))?;
        let (name, at) = array_name_template(&first, ones.len(), brackets)
            .ok_or("CodegenWasmJit: cannot name the elements of a resizable array")?;
        let sv = &dv.sv;
        self.arrays.push(VarArray {
            var: self.vars.len() as u32,
            dims: vec![0; ones.len()],
            at,
            brackets,
        });
        self.sz_dims.push(dv.dims.clone());
        self.vars.push(ResultVar {
            name,
            comment: sv.comment.to_string(),
            kind: ResultKind::Param {
                off: meta_off(slot.off)?,
                wty: slot.wty,
                negate: slot.negate,
            },
            unit: sv.unit.to_string(),
            display_unit: sv.displayUnit.to_string(),
            relative_quantity: sv.relativeQuantity,
            ty: var_ty(&sv.type_),
            discrete: sv.isDiscrete,
            filter: filter_bits(sv) | filter_extra,
            unvarying: false,
            enumeration: enumeration_type(&sv.type_),
        });
        Ok(())
    }

    /// Push `first`, the result variable of an array's first element, as the entry
    /// of all `dims` elements; it comes back when its name does not end in that
    /// subscript.
    fn push_array(&mut self, mut first: ResultVar, dims: &[u32], brackets: bool) -> Result<(), ResultVar> {
        let Some((template, at)) = array_name_template(&first.name, dims.len(), brackets) else {
            return Err(first);
        };
        first.name = template;
        self.arrays.push(VarArray {
            var: self.vars.len() as u32,
            dims: dims.to_vec(),
            at,
            brackets,
        });
        self.sz_dims.push(Vec::new());
        self.vars.push(first);
        Ok(())
    }

    /// Push the result variable of an element at `pos` in its run. An array entry
    /// covers the rest of the run, unless it could not be made (`compact`).
    fn push_at(
        &mut self,
        pos: RunPos,
        v: impl FnOnce() -> Result<Option<ResultVar>>,
        compact: &mut bool,
        brackets: bool,
    ) -> Result<()> {
        match pos {
            RunPos::Rest(_) if *compact => {}
            RunPos::First(run) => {
                *compact = match v()? {
                    None => true,
                    Some(first) => match self.push_array(first, &run.dims, brackets) {
                        Ok(()) => true,
                        Err(first) => {
                            self.vars.push(first);
                            false
                        }
                    },
                };
            }
            _ => self.vars.extend(v()?),
        }
        Ok(())
    }
}

/// The name of an array's first element, `rank` subscripts of 1, without them, and
/// the byte position they sat at: what [`VarArray::names`] expands.
pub(super) fn array_name_template(first: &str, rank: usize, brackets: bool) -> Option<(String, u32)> {
    let ones = vec!["1"; rank].join(",");
    let sub = if brackets {
        format!("[{ones}]")
    } else {
        format!("_L{ones}_R")
    };
    let at = first.rfind(&sub)?;
    let mut template = first.to_string();
    template.replace_range(at..at + sub.len(), "");
    Some((template, at as u32))
}

/// Where a variable sits in an [`ArrayRun`].
#[derive(Clone, Copy)]
enum RunPos<'a> {
    Alone,
    First(&'a ArrayRun),
    Rest(&'a ArrayRun),
}

impl RunPos<'_> {
    fn in_run(self) -> bool {
        !matches!(self, RunPos::Alone)
    }
}

/// C's `crefStrXml`: the display name `_init.bin` carries into `modelData`'s
/// `info.name`, and with it the result file. `$DER` / `$PRE` qualifiers print as
/// `der(...)` / `pre(...)`, nesting included (`$DER.$DER.x` -> `der(der(x))`).
pub(crate) fn cref_display(cr: &metamodelica::Ref<DAE::ComponentRef>) -> Result<String> {
    let mut s = String::with_capacity(64);
    push_cref_display(cr, !openmodelica_util::Config::modelicaOutput()?, &mut s)?;
    Ok(s)
}

fn push_cref_display(cr: &metamodelica::Ref<DAE::ComponentRef>, brackets: bool, s: &mut String) -> Result<()> {
    use DAE::ComponentRef as C;
    match &**cr {
        C::CREF_QUAL {
            ident, componentRef, ..
        } if &**ident == "$DER" || &**ident == "$PRE" => {
            s.push_str(if &**ident == "$DER" { "der(" } else { "pre(" });
            push_cref_display(componentRef, brackets, s)?;
            s.push(')');
        }
        C::CREF_QUAL {
            ident,
            subscriptLst,
            componentRef,
            ..
        } => {
            push_ident_subs(ident, subscriptLst, brackets, s)?;
            s.push('.');
            push_cref_display(componentRef, brackets, s)?;
        }
        C::CREF_IDENT {
            ident, subscriptLst, ..
        } => push_ident_subs(ident, subscriptLst, brackets, s)?,
        _ => s.push_str(&ComponentReferenceBasics::printComponentRefStr(&cr)?),
    }
    Ok(())
}

/// `printComponentRef2Str`, with constant indices printed without the expression dumper.
fn push_ident_subs(
    ident: &str,
    subs: &metamodelica::List<metamodelica::Ref<DAE::Subscript>>,
    brackets: bool,
    s: &mut String,
) -> Result<()> {
    use std::fmt::Write;
    s.push_str(ident);
    if subs.is_empty() {
        return Ok(());
    }
    s.push_str(if brackets { "[" } else { "_L" });
    for (i, sub) in subs.iter().enumerate() {
        if i > 0 {
            s.push(',');
        }
        let index = match &**sub {
            DAE::Subscript::INDEX { exp } => match &**exp {
                DAE::Exp::ICONST { integer } => Some(*integer),
                _ => None,
            },
            _ => None,
        };
        match index {
            Some(i) => {
                let _ = write!(s, "{i}");
            }
            None => s.push_str(&openmodelica_frontend_dump::ExpressionBasics::printSubscriptStr(&sub)?),
        }
    }
    s.push_str(if brackets { "]" } else { "_R" });
    Ok(())
}

/// C's `shouldFilterOutput`: protected variables and `HideResult=true`, each
/// switched back on by its own simflag.
fn filter_bits(sv: &SimCodeVar::SimVar) -> u8 {
    let mut f = 0;
    if sv.isProtected {
        f |= var_filter::PROTECTED;
        if sv.isEncrypted {
            f |= var_filter::ENCRYPTED;
        }
    }
    if sv.hideResult == Some(true) {
        f |= var_filter::HIDE_RESULT;
    }
    f
}

/// In the result file with no simflag asked for it — the `-override` reachable set.
fn is_result_output(sv: &SimCodeVar::SimVar) -> bool {
    filter_bits(sv) == 0
}

/// Resolve `simulate(..., variableFilter=)` — C's `initializeOutputFilter`, which
/// filters every name that does not match `^(<filter>)$`. C matches per run; the
/// runtimes have no regex engine, so it is settled here into
/// [`var_filter::FILTERED`], protected variables included (`-emit_protected`
/// can reach them). It walks the variable and *alias* arrays only, so a plain
/// parameter is never filtered.
pub(super) fn apply_variable_filter(results: &mut ResultList, filter: &str) {
    if filter == ".*" || filter.is_empty() {
        return;
    }
    results.expand();
    filter_vars(&mut results.vars, filter);
}

/// [`apply_variable_filter`] on a resizable model's variables, known for a run only.
pub(crate) fn apply_resized_variable_filter(meta: &mut SimMeta) {
    if let Some(filter) = meta
        .resize
        .as_ref()
        .map(|r| r.var_filter.clone())
        .filter(|f| !f.is_empty() && f != ".*")
    {
        filter_vars(&mut meta.vars, &filter);
    }
}

fn filter_vars(result_vars: &mut [ResultVar], filter: &str) {
    let Ok(re) = openmodelica_util::System::Regex::new(&format!("^({filter})$")) else {
        eprintln!("Failed to compile regular expression: {filter}. Defaulting to outputting all variables.");
        return;
    };
    for v in result_vars.iter_mut() {
        let is_param = matches!(v.kind, ResultKind::Param { .. }) && v.filter & var_filter::ALIAS == 0;
        if !matches!(v.kind, ResultKind::Time) && !is_param && !re.is_match(&v.name) {
            v.filter |= var_filter::FILTERED;
        }
    }
}

/// The Modelica type of a variable, through subtype and array wrappers.
fn var_ty(ty: &DAE::Type) -> VarTy {
    match ty {
        DAE::Type::T_INTEGER { .. } | DAE::Type::T_ENUMERATION { .. } => VarTy::Integer,
        DAE::Type::T_BOOL { .. } => VarTy::Boolean,
        DAE::Type::T_STRING { .. } => VarTy::String,
        DAE::Type::T_SUBTYPE_BASIC { complexType, .. } => var_ty(complexType),
        DAE::Type::T_ARRAY { ty, .. } => var_ty(ty),
        _ => VarTy::Real,
    }
}

fn is_boolean_type(ty: &DAE::Type) -> bool {
    match ty {
        DAE::Type::T_BOOL { .. } => true,
        DAE::Type::T_SUBTYPE_BASIC { complexType, .. } => is_boolean_type(complexType),
        DAE::Type::T_ARRAY { ty, .. } => is_boolean_type(ty),
        _ => false,
    }
}

/// Literal names of an enumeration type; the stored value is the 1-based index
/// into these.
fn enumeration_type(ty: &DAE::Type) -> Option<openmodelica_sim_meta::Enumeration> {
    match ty {
        DAE::Type::T_ENUMERATION { path, names, .. } => Some(openmodelica_sim_meta::Enumeration {
            name: openmodelica_frontend_dump::AbsynUtil::pathString(path.clone(), arcstr::literal!("."), false, false)
                .map(|s| s.to_string())
                .unwrap_or_default(),
            literals: lst(names).map(|n| n.to_string()).collect(),
        }),
        DAE::Type::T_SUBTYPE_BASIC { complexType, .. } => enumeration_type(complexType),
        DAE::Type::T_ARRAY { ty, .. } => enumeration_type(ty),
        _ => None,
    }
}

/// Map a display name ([`cref_display`], so a derivative already reads `der(x)`)
/// to the name it carries in the result file, or `None` to drop it. `$`-prefixed
/// names are backend-internal auxiliaries (`$cse*`, `$whenCondition*`, …) and are
/// not output.
/// C's `time_unvarying`: a variable a literal parameter equation assigns is
/// computed once at initialization, so the `.mat` stores it with the parameters
/// (`CodegenC.functionUpdateBoundParameters`, `Expression.isSimpleLiteralValue`).
pub(super) fn mark_unvarying(
    results: &mut ResultList,
    param_eqs: &[metamodelica::Ref<SimCode::SimEqSystem>],
) -> Result<()> {
    let mut literal: HashSet<String> = HashSet::default();
    for eq in param_eqs {
        if let SimCode::SimEqSystem::SES_SIMPLE_ASSIGN { cref, exp, .. } = &**eq
            && matches!(
                &**exp,
                DAE::Exp::ICONST { .. }
                    | DAE::Exp::RCONST { .. }
                    | DAE::Exp::BCONST { .. }
                    | DAE::Exp::ENUM_LITERAL { .. }
            )
        {
            literal.insert(cref_display(cref)?);
        }
    }
    if literal.is_empty() {
        return Ok(());
    }
    let names_element = |a: &VarArray| {
        let name = &results.vars[a.var as usize].name;
        let (head, tail) = name.split_at(a.at as usize);
        literal
            .iter()
            .any(|l| l.len() > name.len() && l.starts_with(head) && l.ends_with(tail))
    };
    if results.arrays.iter().any(names_element) {
        results.expand();
    }
    for v in results.vars.iter_mut() {
        if matches!(v.kind, ResultKind::Column { .. }) && v.filter & var_filter::ALIAS == 0 && literal.contains(&v.name)
        {
            v.unvarying = true;
        }
    }
    Ok(())
}

/// Evaluate a constant variable's binding to a scalar, for the `*ConstVars`
/// lists (which have no SimData slot). Handles the literal forms model constants
/// actually take (numbers, booleans, enums, and unary minus thereof).
pub(crate) fn const_value(exp: &Option<metamodelica::Ref<DAE::Exp>>) -> Option<f64> {
    fn eval(e: &DAE::Exp) -> Option<f64> {
        use DAE::Exp as E;
        match e {
            E::ICONST { integer } => Some(*integer as f64),
            E::RCONST { real } => Some(real.into_inner()),
            E::BCONST { bool } => Some(if *bool { 1.0 } else { 0.0 }),
            E::ENUM_LITERAL { index, .. } => Some(*index as f64),
            E::UNARY {
                operator: DAE::Operator::UMINUS { .. },
                exp,
            } => eval(exp).map(|v| -v),
            E::CAST { exp, .. } => eval(exp),
            _ => None,
        }
    }
    exp.as_ref().and_then(|e| eval(e))
}

/// Classify a `SimData` slot (by byte offset) into how it appears in the result
/// file: a time-variant real reads a result-buffer column; a real/integer/
/// boolean parameter reads `data_1`. Integer/boolean *algebraic* variables (not
/// captured per row) and string variables have no numeric result column.
fn kind_from_slot(off: SimOff, wty: WTy, negate: Neg, heap: bool, layout: &SimLayout) -> Result<Option<ResultKind>> {
    if heap {
        // Strings: the row carries the interned text (`sim_meta::strings`) for an
        // algebraic one; a parameter is read at result-file open.
        if off >= layout.str_off && off < layout.sparam_off {
            return Ok(Some(ResultKind::Column {
                col: layout.str_col0() + ((off - layout.str_off) / 4) as u32,
                negate,
            }));
        }
        if off >= layout.sparam_off && off < layout.eobj_off {
            return Ok(Some(ResultKind::Param {
                off: meta_off(off)?,
                wty,
                negate,
            }));
        }
        return Ok(None);
    }
    if off == SimOff::from(TIME_OFF) {
        return Ok(Some(ResultKind::Column { col: 0, negate }));
    }
    if off >= layout.real_off && off < layout.rparam_off {
        // realVars region (states | derivatives | algebraics) -> data_2 column.
        return Ok(Some(ResultKind::Column {
            col: 1 + ((off - layout.real_off) / 8) as u32,
            negate,
        }));
    }
    // Integer / boolean *algebraic* variables are captured per row (as f64) in
    // the columns after the real part, so a varying one is recorded over time.
    if off >= layout.int_off && off < layout.iparam_off {
        let col = layout.n_reals_row() + ((off - layout.int_off) / 4) as u32;
        return Ok(Some(ResultKind::Column { col, negate }));
    }
    if off >= layout.bool_off && off < layout.bparam_off {
        let col = layout.n_reals_row() + layout.n_int_alg() + ((off - layout.bool_off) / 4) as u32;
        return Ok(Some(ResultKind::Column { col, negate }));
    }
    // Real / integer / boolean *parameters* are time-invariant -> data_1.
    let is_param = (off >= layout.rparam_off && off < layout.int_off)
        || (off >= layout.iparam_off && off < layout.bool_off)
        || (off >= layout.bparam_off && off < layout.str_off);
    if is_param {
        return Ok(Some(ResultKind::Param {
            off: meta_off(off)?,
            wty,
            negate,
        }));
    }
    Ok(None) // string slots
}

/// An array variable scalarized into `len` consecutive elements spelled
/// `base[i]…`, keyed by its first element's address ([`run_key`]).
pub(super) struct ArrayRun {
    pub(super) base: String,
    pub(super) dims: Vec<u32>,
    pub(super) len: usize,
}

pub(super) type ArrayRuns = HashMap<usize, ArrayRun>;

pub(super) fn run_key(sv: &SimCodeVar::SimVar) -> usize {
    sv as *const SimCodeVar::SimVar as usize
}

/// Expand every whole-array `SimVar` (`--simCodeScalarize=false`) into its
/// row-major scalar element `SimVar`s; already-scalar vars pass through. With
/// `sizes`, an array sized at runtime moves to the [`DynVars`] instead.
pub(super) fn scalarize_sim_vars(
    vars: &SimCodeVar::SimVars,
    mut sizes: Option<&mut SizeParams>,
) -> Result<(SimCodeVar::SimVars, ArrayRuns, DynVars)> {
    let mut runs = ArrayRuns::default();
    let mut dynv = DynVars::default();
    // Already scalarized by NBackend; the element vars still carry the parent's
    // numArrayElement, so re-expanding would duplicate them.
    if openmodelica_util::Flags::getConfigBool(openmodelica_util::Flags::SIM_CODE_SCALARIZE.clone())? {
        return Ok((vars.clone(), runs, dynv));
    }
    let mut out = vars.clone();
    macro_rules! s {
        ($l:ident) => {
            scalarize_var_list(&vars.$l, &mut runs, sizes.as_deref_mut(), None)?
        };
        ($l:ident, $d:ident) => {
            scalarize_var_list(&vars.$l, &mut runs, sizes.as_deref_mut(), Some(&mut dynv.$d))?
        };
    }
    out.stateVars = s!(stateVars, states);
    out.derivativeVars = s!(derivativeVars, ders);
    out.algVars = s!(algVars, algs);
    out.discreteAlgVars = s!(discreteAlgVars, discrete_algs);
    out.realOptimizeConstraintsVars = s!(realOptimizeConstraintsVars);
    out.realOptimizeFinalConstraintsVars = s!(realOptimizeFinalConstraintsVars);
    out.intAlgVars = s!(intAlgVars, int_algs);
    out.boolAlgVars = s!(boolAlgVars, bool_algs);
    out.inputVars = s!(inputVars, inputs);
    out.outputVars = s!(outputVars);
    out.aliasVars = s!(aliasVars, aliases);
    out.intAliasVars = s!(intAliasVars, int_aliases);
    out.boolAliasVars = s!(boolAliasVars, bool_aliases);
    out.paramVars = s!(paramVars, params);
    out.intParamVars = s!(intParamVars, int_params);
    out.boolParamVars = s!(boolParamVars, bool_params);
    out.stringAlgVars = s!(stringAlgVars);
    out.stringParamVars = s!(stringParamVars);
    out.stringAliasVars = s!(stringAliasVars);
    out.extObjVars = s!(extObjVars);
    out.constVars = s!(constVars);
    out.intConstVars = s!(intConstVars);
    out.boolConstVars = s!(boolConstVars);
    out.stringConstVars = s!(stringConstVars);
    Ok((out, runs, dynv))
}

fn scalarize_var_list(
    list: &List<metamodelica::Ref<SimCodeVar::SimVar>>,
    runs: &mut ArrayRuns,
    mut sizes: Option<&mut SizeParams>,
    mut dyn_out: Option<&mut Vec<DynVar>>,
) -> Result<List<metamodelica::Ref<SimCodeVar::SimVar>>> {
    let mut out: Vec<metamodelica::Ref<SimCodeVar::SimVar>> = Vec::new();
    for sv in &**list {
        if let Some(sizes) = sizes.as_deref_mut() {
            let dims = sizes.dims(&sv.type_)?;
            if dims.iter().any(|d| !d.is_const()) {
                let Some(dyn_out) = dyn_out.as_deref_mut() else {
                    record_error(format!(
                        "CodegenWasmJit: the resizable array `{}` is not supported in this variable category",
                        cref_display(&sv.name)?
                    ));
                    return Err("CodegenWasmJit: unsupported resizable array");
                };
                dyn_out.push(DynVar { sv: sv.clone(), dims });
                continue;
            }
        }
        let dims = array_dims_of(&sv.numArrayElement)?;
        if dims.is_empty() {
            out.push(sv.clone());
            continue;
        }
        let first = out.len();
        out.extend(sim_var_elements(sv, &dims));
        if let (Some(e), Some(base)) = (out.get(first), run_base(&sv.name)) {
            runs.insert(
                run_key(e),
                ArrayRun {
                    base,
                    len: out.len() - first,
                    dims,
                },
            );
        }
    }
    Ok(out.into_iter().collect::<List<metamodelica::Ref<SimCodeVar::SimVar>>>())
}

/// The row-major scalar elements of the array variable `sv` of shape `dims`.
fn sim_var_elements(sv: &SimCodeVar::SimVar, dims: &[u32]) -> Vec<metamodelica::Ref<SimCodeVar::SimVar>> {
    row_major_indices(dims)
        .into_iter()
        .map(|idx| {
            let mut e = sv.clone();
            e.name = cref_with_indices(&sv.name, &idx);
            e.numArrayElement = metamodelica::nil();
            e.arrayCref = None;
            e.aliasvar = reindex_aliasvar(&sv.aliasvar, &idx);
            e.initialValue = index_attr(&sv.initialValue, &idx);
            e.nominalValue = index_attr(&sv.nominalValue, &idx);
            e.minValue = index_attr(&sv.minValue, &idx);
            e.maxValue = index_attr(&sv.maxValue, &idx);
            metamodelica::Ref::new(e)
        })
        .collect()
}

/// A whole-array Jacobian variable (`--simCodeScalarize=false`) as its elements,
/// numbered from its own index as C lays them out in `tmpVars`/`resultVars`; any
/// other variable, or one sized at runtime, as itself.
pub(super) fn jac_var_elements(
    sv: &metamodelica::Ref<SimCodeVar::SimVar>,
) -> Vec<metamodelica::Ref<SimCodeVar::SimVar>> {
    let whole = matches!(&*sv.type_, DAE::Type::T_ARRAY { .. })
        && run_base(&sv.name).is_some()
        && !openmodelica_util::Flags::getConfigBool(openmodelica_util::Flags::SIM_CODE_SCALARIZE.clone())
            .unwrap_or(true);
    let dims: Option<Vec<u32>> = lst(&sv.numArrayElement).map(|d| d.trim().parse().ok()).collect();
    match dims {
        Some(dims) if whole && !dims.is_empty() => sim_var_elements(sv, &dims)
            .into_iter()
            .zip(sv.index..)
            .map(|(mut e, index)| {
                metamodelica::Ref::make_mut(&mut e).index = index;
                e
            })
            .collect(),
        _ => vec![sv.clone()],
    }
}

/// The key the elements of an array variable named `cr` extend with their
/// subscripts, when [`cref_with_indices`] spells them that way.
fn run_base(cr: &metamodelica::Ref<DAE::ComponentRef>) -> Option<String> {
    use DAE::ComponentRef as C;
    let mut node = cr;
    while let C::CREF_QUAL { componentRef, .. } = &**node {
        node = componentRef;
    }
    match &**node {
        C::CREF_IDENT { subscriptLst, .. } if subscriptLst.is_empty() => sim_cref_key(cr).ok(),
        _ => None,
    }
}

/// Parse `numArrayElement` (dimension sizes) to integers; empty for a scalar.
pub(super) fn array_dims_of(nae: &List<ArcStr>) -> Result<Vec<u32>> {
    let mut dims = Vec::new();
    for s in &**nae {
        match s.trim().parse::<u32>() {
            Ok(d) => dims.push(d),
            Err(_) => {
                record_error(format!("CodegenWasmJit: non-integer array dimension `{s}`"));
                return Err("CodegenWasmJit: non-integer array dimension");
            }
        }
    }
    Ok(dims)
}

/// All 1-based index tuples of shape `dims`, row-major (last axis fastest).
pub(crate) fn row_major_indices(dims: &[u32]) -> Vec<Vec<i32>> {
    let mut out = vec![Vec::new()];
    for &d in dims {
        let mut next = Vec::with_capacity(out.len() * d as usize);
        for prefix in &out {
            for i in 1..=d as i32 {
                let mut p = prefix.clone();
                p.push(i);
                next.push(p);
            }
        }
        out = next;
    }
    out
}

/// A copy of `cr` with `idx` appended as `INDEX` subscripts on its deepest ident.
pub(super) fn cref_with_indices(
    cr: &metamodelica::Ref<DAE::ComponentRef>,
    idx: &[i32],
) -> metamodelica::Ref<DAE::ComponentRef> {
    use DAE::ComponentRef as C;
    match &**cr {
        C::CREF_IDENT { ident, identType, .. } => {
            let subs: List<metamodelica::Ref<DAE::Subscript>> = idx
                .iter()
                .map(|&i| {
                    metamodelica::Ref::new(DAE::Subscript::INDEX {
                        exp: metamodelica::Ref::new(DAE::Exp::ICONST { integer: i }),
                    })
                })
                .collect();
            metamodelica::Ref::new(C::CREF_IDENT {
                ident: ident.clone(),
                identType: identType.clone(),
                subscriptLst: subs,
            })
        }
        C::CREF_QUAL {
            ident,
            identType,
            subscriptLst,
            componentRef,
        } => metamodelica::Ref::new(C::CREF_QUAL {
            ident: ident.clone(),
            identType: identType.clone(),
            subscriptLst: subscriptLst.clone(),
            componentRef: cref_with_indices(componentRef, idx),
        }),
        _ => cr.clone(),
    }
}

/// Index an optional array-valued attribute (start/nominal/min/max) to element `idx`.
fn index_attr(attr: &Option<metamodelica::Ref<DAE::Exp>>, idx: &[i32]) -> Option<metamodelica::Ref<DAE::Exp>> {
    attr.as_ref().map(|e| index_exp(e, idx))
}

/// Element `idx` of an array expression: literal `ARRAY`/`MATRIX` indexed
/// statically, otherwise a simplified `ASUB` — `x(each start = 1)` arrives as
/// `{1.0 for $i in 1:n}`, which only folds through `simplifyAsub`.
pub(crate) fn index_exp(exp: &metamodelica::Ref<DAE::Exp>, idx: &[i32]) -> metamodelica::Ref<DAE::Exp> {
    use DAE::Exp as E;
    if idx.is_empty() {
        return exp.clone();
    }
    match &**exp {
        E::ARRAY { array, .. } => {
            if let Some(e) = (&**array).into_iter().nth((idx[0] - 1) as usize) {
                return index_exp(e, &idx[1..]);
            }
        }
        E::MATRIX { matrix, .. } if idx.len() >= 2 => {
            if let Some(row) = (&**matrix).into_iter().nth((idx[0] - 1) as usize) {
                if let Some(e) = (&**row).into_iter().nth((idx[1] - 1) as usize) {
                    return index_exp(e, &idx[2..]);
                }
            }
        }
        E::REDUCTION {
            reductionInfo,
            expr,
            iterators,
        } => {
            if let Some(e) = reduction_element(reductionInfo, expr, iterators, idx[0]) {
                return index_exp(&e, &idx[1..]);
            }
        }
        E::CREF { componentRef, ty } => {
            if let Some(cr) = select_cref_element(componentRef, idx) {
                return metamodelica::Ref::new(E::CREF {
                    componentRef: cr,
                    ty: openmodelica_frontend_base::Types::arrayElementType(ty),
                });
            }
        }
        _ => {}
    }
    let sub: List<metamodelica::Ref<DAE::Subscript>> = idx
        .iter()
        .map(|&i| {
            metamodelica::Ref::new(DAE::Subscript::INDEX {
                exp: metamodelica::Ref::new(E::ICONST { integer: i }),
            })
        })
        .collect();
    let asub = metamodelica::Ref::new(E::ASUB {
        exp: exp.clone(),
        sub: sub,
    });
    openmodelica_frontend_base::ExpressionSimplify::simplify1(asub.clone())
        .map(|(e, _)| e)
        .unwrap_or(asub)
}

/// `a[2:n]` indexed by `idx` as `a[idx[0]+1]`, one index per slice or whole
/// dimension, outermost first, without expanding the slice. `None` unless every
/// index is consumed.
fn select_cref_element(
    cr: &metamodelica::Ref<DAE::ComponentRef>,
    idx: &[i32],
) -> Option<metamodelica::Ref<DAE::ComponentRef>> {
    let mut it = idx.iter().copied();
    let (out, changed) = select_cref_subs(cr, &mut it)?;
    (changed && it.next().is_none()).then_some(out)
}

fn select_cref_subs(
    cr: &metamodelica::Ref<DAE::ComponentRef>,
    idx: &mut dyn Iterator<Item = i32>,
) -> Option<(metamodelica::Ref<DAE::ComponentRef>, bool)> {
    use DAE::ComponentRef as C;
    use DAE::Subscript as S;
    let mut changed = false;
    let mut select =
        |subs: &List<metamodelica::Ref<DAE::Subscript>>| -> Option<List<metamodelica::Ref<DAE::Subscript>>> {
            (&**subs)
                .into_iter()
                .map(|sub| {
                    let i = match &**sub {
                        S::INDEX { .. } => return Some(sub.clone()),
                        S::WHOLEDIM => idx.next()?,
                        S::SLICE { exp } => match &**exp {
                            DAE::Exp::RANGE { start, step, .. } => {
                                let step = match step {
                                    Some(s) => const_int_exp(s)?,
                                    None => 1,
                                };
                                const_int_exp(start)?.checked_add(idx.next()?.checked_sub(1)?.checked_mul(step)?)?
                            }
                            _ => return None,
                        },
                        S::WHOLE_NONEXP { .. } => return None,
                    };
                    changed = true;
                    Some(metamodelica::Ref::new(S::INDEX {
                        exp: metamodelica::Ref::new(DAE::Exp::ICONST { integer: i }),
                    }))
                })
                .collect()
        };
    let out = match &**cr {
        C::CREF_IDENT {
            ident,
            identType,
            subscriptLst,
        } => C::CREF_IDENT {
            ident: ident.clone(),
            identType: identType.clone(),
            subscriptLst: select(subscriptLst)?,
        },
        C::CREF_QUAL {
            ident,
            identType,
            subscriptLst,
            componentRef,
        } => {
            let subs = select(subscriptLst)?;
            let (rest, rest_changed) = select_cref_subs(componentRef, idx)?;
            changed |= rest_changed;
            C::CREF_QUAL {
                ident: ident.clone(),
                identType: identType.clone(),
                subscriptLst: subs,
                componentRef: rest,
            }
        }
        _ => return None,
    };
    Some((metamodelica::Ref::new(out), changed))
}

/// Element `i` of `{expr for it in start:step:stop}` without expanding the array.
fn reduction_element(
    info: &DAE::ReductionInfo,
    expr: &metamodelica::Ref<DAE::Exp>,
    iterators: &DAE::ReductionIterators,
    i: i32,
) -> Option<metamodelica::Ref<DAE::Exp>> {
    if !matches!(&*info.path, openmodelica_ast::Absyn::Path::IDENT { name } if name.as_str() == "array") {
        return None;
    }
    let mut iters = lst(iterators);
    let (it, None) = (iters.next()?, iters.next()) else {
        return None;
    };
    if it.guardExp.is_some() {
        return None;
    }
    let DAE::Exp::RANGE { start, step, stop, .. } = &*it.exp else {
        return None;
    };
    let (start, stop) = (const_int_exp(start)?, const_int_exp(stop)?);
    let step = match step {
        Some(s) => const_int_exp(s)?,
        None => 1,
    };
    let v = start.checked_add(i.checked_sub(1)?.checked_mul(step)?)?;
    if i < 1 || step == 0 || (step > 0 && v > stop) || (step < 0 && v < stop) {
        return None;
    }
    if matches!(
        &**expr,
        DAE::Exp::RCONST { .. }
            | DAE::Exp::ICONST { .. }
            | DAE::Exp::BCONST { .. }
            | DAE::Exp::SCONST { .. }
            | DAE::Exp::ENUM_LITERAL { .. }
    ) {
        return Some(expr.clone());
    }
    let body = subst_iterator(expr, &it.id, &metamodelica::Ref::new(DAE::Exp::ICONST { integer: v })).ok()?;
    Some(
        openmodelica_frontend_base::ExpressionSimplify::simplify1(body.clone())
            .map(|(e, _)| e)
            .unwrap_or(body),
    )
}

/// Subscript an alias target by the same `idx`; `NOALIAS` passes through.
fn reindex_aliasvar(av: &SimCodeVar::AliasVariable, idx: &[i32]) -> SimCodeVar::AliasVariable {
    use SimCodeVar::AliasVariable as A;
    match av {
        A::ALIAS { varName } => A::ALIAS {
            varName: cref_with_indices(varName, idx),
        },
        A::NEGATEDALIAS { varName } => A::NEGATEDALIAS {
            varName: cref_with_indices(varName, idx),
        },
        A::NOALIAS => A::NOALIAS,
    }
}

/// Append the `$Sensitivities.<par>.<state>` result variables — the layout's
/// sensitivity block, in its order — and return the `SimData` offsets of the
/// parameters they differentiate against (C's `sensitivityParList`, resolved
/// through the `paramVars` order the real-parameter region follows).
pub(super) fn push_sensitivity_vars(
    sens_vars: &[&SimCodeVar::SimVar],
    n_sens_par: usize,
    vars: &SimCodeVar::SimVars,
    layout: &SimLayout,
    result_vars: &mut Vec<ResultVar>,
) -> Result<Vec<u32>> {
    if sens_vars.is_empty() {
        return Ok(Vec::new());
    }
    let params: HashMap<String, SimOff> = lst(&vars.paramVars)
        .enumerate()
        .map(|(k, sv)| {
            Ok((
                cref_display(&sv.name)?,
                layout.rparam_off + SimOff::from((k as u32) * 8),
            ))
        })
        .collect::<Result<_>>()?;
    let mut offs = Vec::with_capacity(n_sens_par);
    for sv in &sens_vars[..n_sens_par] {
        let name = cref_display(&sv.name)?;
        let off = *params
            .get(&name)
            .ok_or("CodegenWasmJit: a sensitivity parameter is not a real parameter of the model")?;
        offs.push(plain_off(off)?);
    }
    for (i, sv) in sens_vars[n_sens_par..].iter().enumerate() {
        result_vars.push(ResultVar {
            name: cref_display(&sv.name)?,
            comment: sv.comment.to_string(),
            kind: ResultKind::Column {
                col: layout.sens_col0() + i as u32,
                negate: Neg::None,
            },
            unit: sv.unit.to_string(),
            display_unit: sv.displayUnit.to_string(),
            relative_quantity: sv.relativeQuantity,
            ty: var_ty(&sv.type_),
            discrete: sv.isDiscrete,
            filter: filter_bits(sv),
            unvarying: false,
            enumeration: None,
        });
    }
    Ok(offs)
}

/// Build the cref->slot map and the result-variable list from the model's
/// `SimVars`. The slot offsets follow [`SimLayout`]; the result order matches
/// the C runtime (time, states, state derivatives, real algebraics, then
/// parameters) so the `.mat` reads back identically.
/// The positions in their region of a list's variables of constant size (with
/// the SimVar index of each) and of its runtime-sized arrays, and the size of
/// the list: the constant ones first, or with `c_order` all in the order of
/// their index, as C's `computeVarsIndex` places them.
fn list_positions(statics: impl Iterator<Item = i32>, dyns: &[DynVar], c_order: bool) -> (Vec<Sz>, Vec<Sz>, Sz) {
    let statics: Vec<i32> = statics.collect();
    let (mut static_pos, mut dyn_pos) = (Vec::with_capacity(statics.len()), Vec::with_capacity(dyns.len()));
    let mut pos = Sz::lit(0);
    let (mut j, mut d) = (0, 0);
    while j < statics.len() || d < dyns.len() {
        let take_static = d == dyns.len() || (j < statics.len() && (!c_order || statics[j] < dyns[d].sv.index));
        if take_static {
            static_pos.push(pos.clone());
            pos = pos + Sz::lit(1);
            j += 1;
        } else {
            dyn_pos.push(pos.clone());
            pos = pos + dyns[d].len();
            d += 1;
        }
    }
    (static_pos, dyn_pos, pos)
}

pub(super) fn build_var_map(
    vars: &SimCodeVar::SimVars,
    runs: &ArrayRuns,
    layout: &SimLayout,
    lz: &openmodelica_sim_meta::Layout<Sz>,
    dynv: &DynVars,
    c_order: bool,
) -> Result<(SimVarMap, ResultList, Vec<EditableParam>)> {
    let resizing = crate::CodegenWasmJitFunctions::sizes::is_resizing();
    let at = |base: &Sz, idx: &Sz, stride: i64| sim_offset(&(base.clone() + idx.clone() * stride));
    let brackets = !openmodelica_util::Config::modelicaOutput()?;
    let mut map = SimVarMap {
        vars: Arc::new(VarTable {
            slots: KeyTable::default(),
            pre: Some(*layout),
        }),
        starts: Arc::default(),
        start_slots: Arc::default(),
        start_aliases: Arc::default(),
        array_groups: Arc::default(),
        scatter_groups: Arc::default(),
        consts: Arc::default(),
        const_groups: Arc::default(),
        const_acc: HashMap::default(),
        extobj_dtors: Arc::default(),
        array_acc: HashMap::default(),
        terminate_off: layout.terminate_off,
        terminal_off: layout.terminal_off,
        initial_off: layout.initial_off,
        term_info_off: layout.term_info_off,
        nls_fail_off: layout.nls_fail_off,
        nls_jobs: Arc::new(HashMap::default()),
        generic_calls: Arc::new(HashMap::default()),
        checked_divisors: Arc::default(),
        n_samples: 0,
        sample_active_off: layout.sample_active_off,
        relations_off: layout.relations_off,
        rel_fresh_off: layout.rel_fresh_off,
        stored_rel_off: layout.stored_rel_off,
        relations_pre_off: layout.relations_pre_off,
        rel_settled_off: layout.rel_settled_off,
        rel_outside_off: layout.rel_outside_off,
        mark_rel_outside_off: layout.mark_rel_outside_off,
        n_relations: layout.n_rel as u32,
        mathevents_off: layout.mathevents_off,
        n_mathevents: layout.n_math as u32,
        lambda_off: layout.lambda_off,
        skip_start_off: layout.skip_start_off,
        homotopy_method: layout.homotopy_method.code(),
        old_real: layout
            .has_old_real
            .then_some((layout.real_off, layout.rparam_off, layout.old_real_off)),
        zctol_off: layout.zctol_off,
        zc_pre_off: layout.zc_pre_off,
        clock_fire_off: layout.clock_fire_off,
        n_delays: 0,
        n_spatial: 0,
        prof: None,
        jacobian: false,
    };
    let mut results = ResultList::default();
    // User-settable parameters (isValueChangeable), collected as they are laid out.
    let mut editable: Vec<EditableParam> = Vec::new();
    // Collected separately: the `push_editable` closure borrows `editable`. Merged below.
    let mut start_editable: Vec<EditableParam> = Vec::new();
    let mut string_editable: Vec<EditableParam> = Vec::new();
    let mut push_editable = |sv: &SimCodeVar::SimVar, name: &str, off: SimOff, wty: WTy| -> Result<()> {
        if sv.isValueChangeable && is_result_output(sv) {
            editable.push(EditableParam {
                name: name.to_string(),
                comment: sv.comment.to_string(),
                unit: sv.unit.to_string(),
                display_unit: sv.displayUnit.to_string(),
                relative_quantity: sv.relativeQuantity,
                off: meta_off(off)?,
                wty,
                is_start: false,
                is_bool: is_boolean_type(&sv.type_),
                is_string: false,
                enum_names: enumeration_type(&sv.type_).map(|e| e.literals).unwrap_or_default(),
            });
        }
        Ok(())
    };

    // time — result signal 0.
    results.vars.push(ResultVar {
        name: "time".to_string(),
        comment: "Simulation time [s]".to_string(),
        unit: "s".to_string(),
        display_unit: String::new(),
        relative_quantity: false,
        ty: VarTy::Real,
        discrete: false,
        kind: ResultKind::Time,
        filter: 0,
        unvarying: false,
        enumeration: None,
    });

    let states: Vec<&SimCodeVar::SimVar> = svs(&vars.stateVars).collect();
    let ders: Vec<&SimCodeVar::SimVar> = svs(&vars.derivativeVars).collect();

    // A primary (non-alias) variable's result signal, carrying why a run would
    // filter it — the overriding flags are not known here.
    let make_result =
        |sv: &SimCodeVar::SimVar, off: SimOff, wty: WTy, heap: bool, name: String| -> Result<Option<ResultVar>> {
            let kind = match resizing {
                true => ResultKind::Param {
                    off: meta_off(off)?,
                    wty,
                    negate: Neg::None,
                },
                false => match kind_from_slot(off, wty, Neg::None, heap, layout)? {
                    Some(kind) => kind,
                    None => return Ok(None),
                },
            };
            Ok(Some(ResultVar {
                name,
                comment: sv.comment.to_string(),
                kind,
                unit: sv.unit.to_string(),
                display_unit: sv.displayUnit.to_string(),
                relative_quantity: sv.relativeQuantity,
                ty: var_ty(&sv.type_),
                discrete: sv.isDiscrete,
                filter: filter_bits(sv),
                unvarying: false,
                enumeration: enumeration_type(&sv.type_),
            }))
        };
    // The elements of an array variable resolve through one entry per table,
    // registered at the first element: is `elems[0]` one of those elements?
    let mut covered = 0usize;
    let mut current: Option<&ArrayRun> = None;
    let mut in_run = |map: &mut SimVarMap,
                      elems: &[&SimCodeVar::SimVar],
                      off: SimOff,
                      wty: WTy,
                      heap: bool,
                      start_off: Option<SimOff>,
                      pre: SimOff|
     -> RunPos {
        if covered > 0 {
            covered -= 1;
            return current.map_or(RunPos::Alone, RunPos::Rest);
        }
        match runs.get(&run_key(elems[0])).filter(|r| r.len <= elems.len()) {
            Some(run) => {
                register_run(map, layout, run, &elems[..run.len], off, wty, heap, start_off, pre);
                covered = run.len - 1;
                current = Some(run);
                RunPos::First(run)
            }
            None => RunPos::Alone,
        }
    };
    let mut compact = false;

    // States | derivatives | real algebraics -> the realVars region (data_2). Each
    // also owns a `start` attribute slot (C's `realVarsData[i].attribute.start`).
    let mut push_start_editable = |sv: &SimCodeVar::SimVar, start_off: SimOff, name: &str| -> Result<()> {
        start_editable.push(EditableParam {
            name: name.to_string(),
            comment: sv.comment.to_string(),
            unit: sv.unit.to_string(),
            display_unit: sv.displayUnit.to_string(),
            relative_quantity: sv.relativeQuantity,
            off: meta_off(start_off)?,
            wty: WTy::F64,
            is_start: true,
            is_bool: is_boolean_type(&sv.type_),
            is_string: false,
            enum_names: enumeration_type(&sv.type_).map(|e| e.literals).unwrap_or_default(),
        });
        Ok(())
    };
    let real_algs = real_alg_vars(vars);
    // Each list: its variables of constant size, then the runtime-sized arrays.
    let mut ridx = Sz::lit(0);
    for (list, dyns) in [
        (&states, dynv.states.clone()),
        (&ders, dynv.ders.clone()),
        (&real_algs, dynv.real_algs()),
    ] {
        let (static_pos, dyn_pos, total) = list_positions(list.iter().map(|sv| sv.index), &dyns, c_order);
        for (j, sv) in list.iter().enumerate() {
            let i = ridx.clone() + static_pos[j].clone();
            let off = at(&lz.real_off, &i, 8)?;
            let start_off = at(&lz.start_off, &i, 8)?;
            let pre = if resizing { at(&lz.pre_real_off, &i, 8)? } else { 0 };
            let pos = in_run(&mut map, &list[j..], off, WTy::F64, false, Some(start_off), pre);
            if !pos.in_run() {
                insert_var_pre(&mut map, sv, off, WTy::F64, false, pre)?;
                Arc::make_mut(&mut map.start_slots).insert(sim_cref_key(&sv.name)?, start_off);
            }
            if sv.isValueChangeable && is_result_output(sv) {
                push_start_editable(sv, start_off, &cref_display(&sv.name)?)?;
            }
            results.push_at(
                pos,
                || make_result(sv, off, WTy::F64, false, cref_display(&sv.name)?),
                &mut compact,
                brackets,
            )?;
        }
        for (dv, pos) in dyns.iter().zip(dyn_pos) {
            let i = ridx.clone() + pos;
            let slot = SimSlot {
                off: at(&lz.real_off, &i, 8)?,
                wty: WTy::F64,
                negate: Neg::None,
                heap: false,
                pre: at(&lz.pre_real_off, &i, 8)?,
            };
            register_dyn(&mut map, dv, slot, Some(at(&lz.start_off, &i, 8)?))?;
            results.push_dyn(dv, slot, 0)?;
        }
        ridx = ridx + total;
    }

    // Real / Integer / Boolean parameters -> data_1. Integer & Boolean algebraic
    // variables get slots (for equation resolution) but no result column yet
    // (they are not captured per row); strings get slots only.
    let none: Vec<DynVar> = Vec::new();
    let lists: [(
        &List<metamodelica::Ref<SimCodeVar::SimVar>>,
        &Sz,
        Option<&Sz>,
        &Vec<DynVar>,
        u32,
        bool,
        bool,
    ); 7] = [
        (&vars.paramVars, &lz.rparam_off, None, &dynv.params, 8, false, true),
        (
            &vars.intAlgVars,
            &lz.int_off,
            Some(&lz.pre_int_off),
            &dynv.int_algs,
            4,
            false,
            false,
        ),
        (
            &vars.intParamVars,
            &lz.iparam_off,
            None,
            &dynv.int_params,
            4,
            false,
            true,
        ),
        (
            &vars.boolAlgVars,
            &lz.bool_off,
            Some(&lz.pre_bool_off),
            &dynv.bool_algs,
            4,
            false,
            false,
        ),
        (
            &vars.boolParamVars,
            &lz.bparam_off,
            None,
            &dynv.bool_params,
            4,
            false,
            true,
        ),
        (&vars.stringAlgVars, &lz.str_off, None, &none, 4, true, false),
        (&vars.stringParamVars, &lz.sparam_off, None, &none, 4, true, false),
    ];
    for (list, base_sz, pre_base, dyns, stride, heap, editable_param) in lists {
        let wty = if stride == 8 { WTy::F64 } else { WTy::I32 };
        let elems: Vec<&SimCodeVar::SimVar> = svs(list).collect();
        let (static_pos, dyn_pos, _) = list_positions(elems.iter().map(|sv| sv.index), dyns, c_order);
        for (k, sv) in elems.iter().enumerate() {
            let off = at(base_sz, &static_pos[k], stride as i64)?;
            let pre = match (resizing, pre_base) {
                (true, Some(p)) => at(p, &static_pos[k], stride as i64)?,
                _ => 0,
            };
            let pos = in_run(&mut map, &elems[k..], off, wty, heap, None, pre);
            if !pos.in_run() {
                insert_var_pre(&mut map, sv, off, wty, heap, pre)?;
            }
            if editable_param && sv.isValueChangeable && is_result_output(sv) {
                push_editable(sv, &cref_display(&sv.name)?, off, wty)?;
            }
            // A discrete or String variable's `start` is metadata; `off` is its live slot.
            let discrete_alg = [&lz.int_off, &lz.bool_off, &lz.str_off]
                .iter()
                .any(|b| std::ptr::eq(*b, base_sz));
            if discrete_alg && sv.isValueChangeable && is_result_output(sv) {
                start_editable.push(EditableParam {
                    name: cref_display(&sv.name)?,
                    comment: sv.comment.to_string(),
                    unit: sv.unit.to_string(),
                    display_unit: sv.displayUnit.to_string(),
                    relative_quantity: sv.relativeQuantity,
                    off: meta_off(off)?,
                    wty,
                    is_start: true,
                    is_bool: is_boolean_type(&sv.type_),
                    is_string: heap,
                    enum_names: enumeration_type(&sv.type_).map(|e| e.literals).unwrap_or_default(),
                });
            }
            // Not a result signal, but `_init.bin` lists it and C's `-override` reaches it.
            if heap && std::ptr::eq(base_sz, &lz.sparam_off) && sv.isValueChangeable && is_result_output(sv) {
                string_editable.push(EditableParam {
                    name: cref_display(&sv.name)?,
                    comment: sv.comment.to_string(),
                    unit: sv.unit.to_string(),
                    display_unit: String::new(),
                    relative_quantity: false,
                    off: meta_off(off)?,
                    wty: WTy::I32,
                    is_start: false,
                    is_bool: false,
                    is_string: true,
                    enum_names: Vec::new(),
                });
            }
            results.push_at(
                pos,
                || make_result(sv, off, wty, heap, cref_display(&sv.name)?),
                &mut compact,
                brackets,
            )?;
        }
        for (dv, idx) in dyns.iter().zip(dyn_pos) {
            let pre = match pre_base {
                Some(p) => at(p, &idx, stride as i64)?,
                None => 0,
            };
            let slot = SimSlot {
                off: at(base_sz, &idx, stride as i64)?,
                wty,
                negate: Neg::None,
                heap,
                pre,
            };
            register_dyn(&mut map, dv, slot, None)?;
            results.push_dyn(dv, slot, 0)?;
        }
    }
    // External objects: one i32 pointer-registry handle each. Not heap (no ARC);
    // the constructor (a parameter equation) writes the handle, the destructor
    // frees the native object. No result column.
    for (i, sv) in lst(&vars.extObjVars).enumerate() {
        insert_var(
            &mut map,
            sv,
            layout.eobj_off + SimOff::from(i as u32 * 4),
            WTy::I32,
            false,
        )?;
        Arc::make_mut(&mut map.extobj_dtors).insert(sim_cref_key(&sv.name)?, extobj_destructor_key(sv)?);
    }

    // Compile-time constants (real / integer / boolean): no SimData slot — their
    // value is the binding literal. Emit each to data_1 (the C runtime keeps them
    // in the result too, e.g. visualization colors). Record their values so a
    // constant's aliases resolve below.
    let mut const_of: HashMap<String, f64> = HashMap::default();
    let const_lists = [
        (&vars.constVars, Some(WTy::F64)),
        (&vars.intConstVars, Some(WTy::I32)),
        (&vars.boolConstVars, Some(WTy::I32)),
        (&vars.stringConstVars, None),
    ];
    for sv in const_lists.iter().flat_map(|(l, wty)| lst(l).map(move |sv| (sv, *wty))) {
        let (sv, wty) = sv;
        let key = sim_cref_key(&sv.name)?;
        if let Some(exp) = sv.initialValue.clone() {
            Arc::make_mut(&mut map.consts).insert(key.clone(), exp.clone());
            if let (Some(wty), Some((base, subs))) = (wty, array_element_of(&sv.name)?) {
                map.const_acc.entry(base).or_default().push((subs, exp, wty));
            }
        }
        let Some(value) = const_value(&sv.initialValue) else {
            continue;
        };
        const_of.insert(key, value);
        results.vars.push(ResultVar {
            name: cref_display(&sv.name)?,
            comment: sv.comment.to_string(),
            kind: ResultKind::Const { value },
            unit: sv.unit.to_string(),
            display_unit: sv.displayUnit.to_string(),
            relative_quantity: sv.relativeQuantity,
            ty: var_ty(&sv.type_),
            discrete: sv.isDiscrete,
            filter: filter_bits(sv),
            unvarying: false,
            enumeration: enumeration_type(&sv.type_),
        });
    }

    // Aliases: resolve to the target variable's slot (with negation) so equations
    // and `$START` of an alias read the aliased value, AND emit the alias as a
    // result signal pointing at the target's data column / parameter (with sign)
    // — the C runtime's `dataInfo` aliasing, so the data is stored once.
    // A Boolean negation is logical, any other arithmetic (C's `crefToCStr`).
    let alias_lists = lst(&vars.aliasVars)
        .map(|v| (v, false))
        .chain(lst(&vars.intAliasVars).map(|v| (v, false)))
        .chain(lst(&vars.boolAliasVars).map(|v| (v, true)))
        .chain(lst(&vars.stringAliasVars).map(|v| (v, false)));
    let aliases: Vec<(&SimCodeVar::SimVar, bool)> = alias_lists.map(|(v, b)| (&**v, b)).collect();
    let mut covered = 0usize;
    for (i, &(av, is_bool)) in aliases.iter().enumerate() {
        let (target, negate) = match &av.aliasvar {
            SimCodeVar::AliasVariable::ALIAS { varName } => (varName.clone(), false),
            SimCodeVar::AliasVariable::NEGATEDALIAS { varName } => (varName.clone(), true),
            SimCodeVar::AliasVariable::NOALIAS => continue,
        };
        let tkey = sim_cref_key(&target)?;
        let time_slot = match &*target {
            DAE::ComponentRef::CREF_IDENT {
                ident, subscriptLst, ..
            } if ident.as_str() == "time" && subscriptLst.is_empty() => Some(SimSlot {
                off: SimOff::from(TIME_OFF),
                wty: WTy::F64,
                negate: Neg::None,
                heap: false,
                pre: 0,
            }),
            _ => None,
        };
        let Some(tslot) = map.vars.get(&tkey).or(time_slot) else {
            // Target has no slot: it may be a compile-time constant.
            if let Some(&cval) = const_of.get(&tkey) {
                let value = if negate {
                    Neg::None.toggle(is_bool).apply_f64(cval)
                } else {
                    cval
                };
                results.vars.push(ResultVar {
                    name: cref_display(&av.name)?,
                    comment: av.comment.to_string(),
                    kind: ResultKind::Const { value },
                    unit: av.unit.to_string(),
                    display_unit: av.displayUnit.to_string(),
                    relative_quantity: av.relativeQuantity,
                    ty: var_ty(&av.type_),
                    discrete: av.isDiscrete,
                    filter: filter_bits(av) | var_filter::ALIAS,
                    unvarying: false,
                    enumeration: enumeration_type(&av.type_),
                });
            }
            continue;
        };
        let slot = SimSlot {
            off: tslot.off,
            wty: tslot.wty,
            negate: if negate {
                tslot.negate.toggle(is_bool)
            } else {
                tslot.negate
            },
            heap: tslot.heap,
            pre: tslot.pre,
        };
        let start_neg = if negate { Neg::None.toggle(is_bool) } else { Neg::None };
        let mut pos = RunPos::Alone;
        if covered > 0 {
            covered -= 1;
            pos = current.map_or(RunPos::Alone, RunPos::Rest);
        } else if let Some(run) = runs.get(&run_key(av)).filter(|r| i + r.len <= aliases.len()) {
            if register_alias_run(&mut map, layout, run, &tkey, slot, start_neg) {
                covered = run.len - 1;
                current = Some(run);
                pos = RunPos::First(run);
            }
        }
        if !pos.in_run() {
            Arc::make_mut(&mut map.vars).insert(sim_cref_key(&av.name)?, slot);
            Arc::make_mut(&mut map.start_aliases).insert(sim_cref_key(&av.name)?, (tkey.clone(), start_neg));
            // An alias array is assigned as a whole, so it needs a group over the
            // target's slots.
            for g in array_element_keys(&av.name)? {
                map.array_acc.entry(g.base).or_default().push(AccElem {
                    subs: g.subs,
                    pieces: g.pieces,
                    off: slot.off,
                    wty: slot.wty,
                    neg: slot.negate,
                    heap: slot.heap,
                    pre: slot.pre,
                });
            }
        }
        let make = || -> Result<Option<ResultVar>> {
            let Some(kind) = kind_from_slot(slot.off, slot.wty, slot.negate, slot.heap, layout)? else {
                return Ok(None);
            };
            Ok(Some(ResultVar {
                name: cref_display(&av.name)?,
                comment: av.comment.to_string(),
                kind,
                unit: av.unit.to_string(),
                display_unit: av.displayUnit.to_string(),
                relative_quantity: av.relativeQuantity,
                ty: var_ty(&av.type_),
                discrete: av.isDiscrete,
                filter: filter_bits(av) | var_filter::ALIAS,
                unvarying: false,
                enumeration: enumeration_type(&av.type_),
            }))
        };
        results.push_at(pos, make, &mut compact, brackets)?;
    }

    let dyn_aliases = dynv
        .aliases
        .iter()
        .map(|d| (d, false))
        .chain(dynv.int_aliases.iter().map(|d| (d, false)))
        .chain(dynv.bool_aliases.iter().map(|d| (d, true)));
    for (dv, is_bool) in dyn_aliases {
        let (target, negate) = match &dv.sv.aliasvar {
            SimCodeVar::AliasVariable::ALIAS { varName } => (varName, false),
            SimCodeVar::AliasVariable::NEGATEDALIAS { varName } => (varName, true),
            SimCodeVar::AliasVariable::NOALIAS => continue,
        };
        let tkey = sim_cref_key(target)?;
        let Some((tslot, tdims)) = map.vars.slots.dyn_array(&tkey).cloned() else {
            record_error(format!(
                "CodegenWasmJit: the resizable alias `{}` of `{tkey}` is not supported",
                cref_display(&dv.sv.name)?
            ));
            return Err("CodegenWasmJit: unsupported resizable alias");
        };
        if tdims != dv.dims {
            return Err("CodegenWasmJit: resizable alias of an array of another size");
        }
        let slot = SimSlot {
            negate: if negate {
                tslot.negate.toggle(is_bool)
            } else {
                tslot.negate
            },
            ..tslot
        };
        let start_neg = if negate { Neg::None.toggle(is_bool) } else { Neg::None };
        let key = sim_cref_key(&dv.sv.name)?;
        Arc::make_mut(&mut map.vars)
            .slots
            .insert_dyn_array(key.clone(), slot, tdims.clone());
        Arc::make_mut(&mut map.start_aliases).insert_dyn_array(
            key.clone(),
            AliasTarget(tkey, start_neg),
            tdims.clone(),
        );
        add_groups(&mut map, &key, tdims, slot, (slot.pre != 0).then_some(slot.pre))?;
        results.push_dyn(dv, slot, var_filter::ALIAS)?;
    }

    // `$PRE.x` resolves to the slot mirroring `x`'s (`VarTable::get`); the array
    // groups need theirs, so `pre(x[i])` with a non-constant subscript resolves.
    let pre_groups: Vec<(String, Vec<AccElem>)> = map
        .array_acc
        .iter()
        .filter_map(|(base, elems)| {
            let pre: Option<Vec<_>> = elems
                .iter()
                .map(|e| {
                    let mut pieces = e.pieces.clone();
                    pieces[0].insert_str(0, "$PRE.");
                    Some(AccElem {
                        subs: e.subs.clone(),
                        pieces,
                        off: if e.pre != 0 { e.pre } else { layout.pre_slot_off(e.off)? },
                        wty: e.wty,
                        neg: e.neg,
                        heap: e.heap,
                        pre: 0,
                    })
                })
                .collect();
            Some((format!("$PRE.{base}"), pre?))
        })
        .collect();
    map.array_acc.extend(pre_groups);

    finalize_array_groups(&mut map)?;
    editable.extend(start_editable);
    editable.extend(string_editable);
    Ok((map, results, editable))
}

/// Register one variable's slot (by canonical cref key) and its start value. If
/// the variable is a scalarized array element (`base[c1,…,cn]`), also record it
/// under its array base name so a whole-array reference can later be marshalled.
pub(super) fn insert_var(
    map: &mut SimVarMap,
    sv: &SimCodeVar::SimVar,
    off: SimOff,
    wty: WTy,
    heap: bool,
) -> Result<()> {
    insert_var_pre(map, sv, off, wty, heap, 0)
}

/// [`insert_var`] with the `pre()` slot of a resizable model's variable.
pub(super) fn insert_var_pre(
    map: &mut SimVarMap,
    sv: &SimCodeVar::SimVar,
    off: SimOff,
    wty: WTy,
    heap: bool,
    pre: SimOff,
) -> Result<()> {
    let key = sim_cref_key(&sv.name)?;
    Arc::make_mut(&mut map.vars).insert(
        key.clone(),
        SimSlot {
            off: off,
            wty,
            negate: Neg::None,
            heap,
            pre: pre,
        },
    );
    Arc::make_mut(&mut map.starts).insert(key, sv.initialValue.clone());
    for g in array_element_keys(&sv.name)? {
        map.array_acc.entry(g.base).or_default().push(AccElem {
            subs: g.subs,
            pieces: g.pieces,
            off,
            wty,
            neg: Neg::None,
            heap,
            pre,
        });
    }
    Ok(())
}

/// Register a runtime-sized array variable whose element `[1,…]` is at `slot`.
fn register_dyn(map: &mut SimVarMap, dv: &DynVar, slot: SimSlot, start_off: Option<SimOff>) -> Result<()> {
    let key = sim_cref_key(&dv.sv.name)?;
    let dims = dv.dims.clone();
    Arc::make_mut(&mut map.vars)
        .slots
        .insert_dyn_array(key.clone(), slot, dims.clone());
    Arc::make_mut(&mut map.starts).insert_dyn_array(
        key.clone(),
        StartExps(Arc::from([dv.sv.initialValue.clone()])),
        dims.clone(),
    );
    if let Some(s) = start_off {
        Arc::make_mut(&mut map.start_slots).insert_dyn_array(key.clone(), StartSlot(s), dims.clone());
    }
    add_groups(map, &key, dims, slot, (slot.pre != 0).then_some(slot.pre))
}

/// Register a Real variable of a runtime-sized system's Jacobian at `off`.
pub(super) fn register_jac_var(map: &mut SimVarMap, key: &str, off: SimOff, dims: &[Sz]) -> Result<()> {
    let slot = SimSlot {
        off,
        wty: WTy::F64,
        negate: Neg::None,
        heap: false,
        pre: 0,
    };
    if dims.is_empty() {
        Arc::make_mut(&mut map.vars).slots.insert(key.to_string(), slot);
        return Ok(());
    }
    Arc::make_mut(&mut map.vars)
        .slots
        .insert_dyn_array(key.to_string(), slot, dims.to_vec());
    add_groups(map, key, dims.to_vec(), slot, None)
}

/// Register an [`ArrayRun`] whole: its element slots start at `off`.
fn register_run(
    map: &mut SimVarMap,
    layout: &SimLayout,
    run: &ArrayRun,
    elems: &[&SimCodeVar::SimVar],
    off: SimOff,
    wty: WTy,
    heap: bool,
    start_off: Option<SimOff>,
    pre: SimOff,
) {
    let slot = SimSlot {
        off,
        wty,
        negate: Neg::None,
        heap,
        pre,
    };
    Arc::make_mut(&mut map.vars)
        .slots
        .insert_array(run.base.clone(), slot, run.dims.clone());
    let starts = StartExps(elems.iter().map(|e| e.initialValue.clone()).collect());
    Arc::make_mut(&mut map.starts).insert_array(run.base.clone(), starts, run.dims.clone());
    if let Some(s) = start_off {
        Arc::make_mut(&mut map.start_slots).insert_array(run.base.clone(), StartSlot(s), run.dims.clone());
    }
    add_run_groups(map, layout, &run.base, &run.dims, slot);
}

/// Register an alias [`ArrayRun`] whose first element aliases `target_key` through
/// `slot`, when the target is a whole array of the same shape. `false` otherwise.
fn register_alias_run(
    map: &mut SimVarMap,
    layout: &SimLayout,
    run: &ArrayRun,
    target_key: &str,
    slot: SimSlot,
    start_neg: Neg,
) -> bool {
    let Some((tbase, idx)) = split_elem_key(target_key) else {
        return false;
    };
    if idx.iter().any(|&i| i != 1) || map.vars.slots.array(tbase).is_none_or(|(_, d)| *d != run.dims) {
        return false;
    }
    let tbase = tbase.to_string();
    Arc::make_mut(&mut map.vars)
        .slots
        .insert_array(run.base.clone(), slot, run.dims.clone());
    Arc::make_mut(&mut map.start_aliases).insert_array(
        run.base.clone(),
        AliasTarget(tbase, start_neg),
        run.dims.clone(),
    );
    add_run_groups(map, layout, &run.base, &run.dims, slot);
    true
}

/// The array groups of a run whose elements are consecutive slots from `first`'s,
/// and those of its `$PRE` mirror.
fn add_run_groups(map: &mut SimVarMap, layout: &SimLayout, base: &str, dims: &[u32], first: SimSlot) {
    let pre = if first.pre != 0 {
        Some(first.pre)
    } else {
        layout.pre_slot_off(first.off)
    };
    let dims = dims.iter().map(|&d| Sz::lit(d as i64)).collect();
    let _ = add_groups(map, base, dims, first, pre);
}

fn add_groups(map: &mut SimVarMap, base: &str, dims: Vec<Sz>, first: SimSlot, pre: Option<SimOff>) -> Result<()> {
    let total = dims.iter().fold(Sz::lit(1), |a, d| a * d.clone());
    let stride = first.wty.bytes();
    let mut add = |key: String, off: SimOff| -> Result<()> {
        let (wty, heap, dims) = (first.wty, first.heap, dims.clone());
        if first.negate == Neg::None {
            let mut key_pieces = vec![key.clone()];
            key_pieces.resize(dims.len() + 1, String::new());
            let group = ArrayGroup {
                base_off: off,
                wty,
                heap,
                dims,
                total: total.clone(),
                key_pieces,
            };
            Arc::make_mut(&mut map.array_groups).insert(key, group);
        } else {
            let n = total
                .as_const()
                .ok_or("CodegenWasmJit: negated alias of a resizable array")? as u32;
            let dims = dims.iter().map(|d| d.as_const().unwrap_or(0) as u32).collect();
            let elems = (0..n).map(|k| (off + SimOff::from(k * stride), first.negate)).collect();
            Arc::make_mut(&mut map.scatter_groups).insert(key, ScatterGroup { wty, heap, dims, elems });
        }
        Ok(())
    };
    add(base.to_string(), first.off)?;
    if let Some(pre) = pre {
        add(format!("$PRE.{base}"), pre)?;
    }
    Ok(())
}

/// If `cr` is a scalarized array element `base[c1,…,cn]` — the subscripts on the
/// deepest component all constant — its base name and those subscripts.
pub(super) fn array_element_of(cr: &metamodelica::Ref<DAE::ComponentRef>) -> Result<Option<(String, Vec<i32>)>> {
    use DAE::ComponentRef as C;
    let mut base = String::new();
    let mut node: &metamodelica::Ref<DAE::ComponentRef> = cr;
    loop {
        match &**node {
            C::CREF_IDENT {
                ident, subscriptLst, ..
            } => {
                base.push_str(ident);
                if subscriptLst.is_empty() {
                    return Ok(None);
                }
                return Ok(const_int_subscripts(subscriptLst)?.map(|subs| (base, subs)));
            }
            C::CREF_QUAL {
                ident,
                subscriptLst,
                componentRef,
                ..
            } => {
                base.push_str(ident);
                if !crate::CodegenWasmJitFunctions::push_qual_subs(subscriptLst, &mut base) {
                    return Ok(None);
                }
                base.push('.');
                node = componentRef;
            }
            _ => return Ok(None),
        }
    }
}

/// The array groups a scalarized element joins. `b[1].a[2].y` joins `b[1].a`,
/// keyed as `sim_cref_key` spells it, and the flattened `b.a.y`, which is what
/// `b[$i].a[$j].y` resolves through.
pub(super) fn array_element_keys(cr: &metamodelica::Ref<DAE::ComponentRef>) -> Result<Vec<GroupEntry>> {
    let mut out = Vec::new();
    if let Some((base, subs)) = array_element_of(cr)? {
        let mut pieces = vec![base.clone()];
        pieces.resize(subs.len() + 1, String::new());
        out.push(GroupEntry { base, subs, pieces });
    }
    if let Some(e) = flat_array_element_of(cr)? {
        if !out.iter().any(|g| g.base == e.base) {
            out.push(e);
        }
    }
    Ok(out)
}

/// A group membership: its key, the element's index in it, and how the group
/// spells an element key (`ArrayGroup::key_pieces`).
pub(super) struct GroupEntry {
    pub(super) base: String,
    pub(super) subs: Vec<i32>,
    pub(super) pieces: Vec<String>,
}

/// One scalarized element accumulated for an array base: where it sits in the
/// array, how the group spells its key, and where its value lives.
#[derive(Clone)]
pub(super) struct AccElem {
    pub(super) subs: Vec<i32>,
    pub(super) pieces: Vec<String>,
    pub(super) off: SimOff,
    pub(super) wty: WTy,
    pub(super) neg: Neg,
    pub(super) heap: bool,
    /// See [`SimSlot::pre`].
    pub(super) pre: SimOff,
}

/// The name with every subscript stripped, the subscripts outermost-first, and
/// the pieces they sit between. `None` unless an outer component is subscripted.
fn flat_array_element_of(cr: &metamodelica::Ref<DAE::ComponentRef>) -> Result<Option<GroupEntry>> {
    use DAE::ComponentRef as C;
    let mut base = String::new();
    let mut subs = Vec::new();
    let mut pieces = Vec::new();
    let mut piece = String::new();
    let mut qualified_subs = false;
    let mut node: &metamodelica::Ref<DAE::ComponentRef> = cr;
    loop {
        let (ident, subscriptLst, next) = match &**node {
            C::CREF_IDENT {
                ident, subscriptLst, ..
            } => (ident, subscriptLst, None),
            C::CREF_QUAL {
                ident,
                subscriptLst,
                componentRef,
                ..
            } => {
                qualified_subs |= !subscriptLst.is_empty();
                (ident, subscriptLst, Some(componentRef))
            }
            _ => return Ok(None),
        };
        base.push_str(ident);
        piece.push_str(ident);
        match const_int_subscripts(subscriptLst)? {
            Some(s) => {
                for ix in s {
                    subs.push(ix);
                    pieces.push(core::mem::take(&mut piece));
                }
            }
            None => return Ok(None),
        }
        match next {
            Some(n) => {
                base.push('.');
                piece.push('.');
                node = n;
            }
            None => {
                pieces.push(piece);
                return Ok((qualified_subs && !subs.is_empty()).then_some(GroupEntry { base, subs, pieces }));
            }
        }
    }
}

/// Parse a subscript list to constant 1-based integer indices, or `None` if any
/// subscript is not a constant integer / enum / Boolean literal (a slice, `:`,
/// expression).
fn const_int_subscripts(subs: &List<metamodelica::Ref<DAE::Subscript>>) -> Result<Option<Vec<i32>>> {
    let mut out = Vec::new();
    for sub in &**subs {
        match &**sub {
            DAE::Subscript::INDEX { exp } => match crate::CodegenWasmJitFunctions::const_index_value(exp) {
                Some(ix) => out.push(ix),
                None => return Ok(None),
            },
            _ => return Ok(None),
        }
    }
    Ok(Some(out))
}

/// Finalize the accumulated array elements into [`ArrayGroup`]s. For each base:
/// derive the shape from the maximum index per axis, then *verify* that the
/// scalarized elements occupy a contiguous, row-major slot range (offset of
/// element `[i1,…,in]` equals `base_off + rowmajor_index * stride`). If the
/// backend ever lays them out differently, fail loudly rather than silently
/// build a wrong array — there is no heuristic fallback.
///
/// A well-shaped group that is not contiguous becomes a [`ScatterGroup`] instead,
/// which is enough to select one element by a run-time subscript.
pub(super) fn finalize_array_groups(map: &mut SimVarMap) -> Result<()> {
    let acc = std::mem::take(&mut map.array_acc);
    for (base, elems) in acc {
        let Some(first) = elems.first() else { continue };
        let rank = first.subs.len();
        // A group that cannot be treated as one whole-array is skipped, not fatal:
        // individual element references still resolve through their own slots, and
        // a genuine whole-array reference fails later as "unknown variable". Only
        // truly malformed shapes (non-positive index) are errors.
        if elems.iter().any(|e| e.subs.len() != rank) {
            continue; // ragged rank (element and its own sub-slice both present)
        }
        // Shape: 1-based max index per axis.
        let mut dims = vec![0u32; rank];
        for e in &elems {
            for (axis, &ix) in e.subs.iter().enumerate() {
                if ix < 1 {
                    record_error(format!(
                        "CodegenWasmJit: non-positive subscript {ix} for array variable `{base}`"
                    ));
                    return Err("CodegenWasmJit: non-positive array subscript");
                }
                dims[axis] = dims[axis].max(ix as u32);
            }
        }
        let total: u32 = dims.iter().product();
        if total as usize != elems.len() {
            continue; // not all elements present (e.g. a sub-slice is its own variable)
        }
        let wty = first.wty;
        let heap = first.heap;
        if elems.iter().any(|e| e.wty != wty || e.heap != heap) {
            continue; // mixed element storage types: not a uniform array
        }
        // Row-major element table. `total == elems.len()` only rules out a hole if
        // no two elements share an index, so an unfilled entry skips the group.
        let mut table = vec![None; total as usize];
        for e in &elems {
            let lin = e
                .subs
                .iter()
                .enumerate()
                .fold(0u32, |lin, (axis, &ix)| lin * dims[axis] + (ix as u32 - 1));
            table[lin as usize] = Some((e.off, e.neg));
        }
        let Some(table) = table.into_iter().collect::<Option<Vec<_>>>() else {
            continue;
        };
        // Contiguous row-major and unnegated? If not (aliased elsewhere, or the
        // elements straddle SimData regions) the array cannot be gathered or
        // assigned as a whole; only a single element resolves.
        let stride = match wty {
            WTy::F64 => 8,
            WTy::I32 => 4,
        };
        let base_off = table[0].0;
        let contiguous = table
            .iter()
            .enumerate()
            .all(|(lin, &(off, neg))| neg == Neg::None && off == base_off + SimOff::from(lin as u32 * stride));
        if !contiguous {
            Arc::make_mut(&mut map.scatter_groups).insert(
                base,
                ScatterGroup {
                    wty,
                    heap,
                    dims,
                    elems: table,
                },
            );
            continue;
        }
        let key_pieces = first.pieces.clone();
        let dims = dims.iter().map(|&d| Sz::lit(d as i64)).collect();
        Arc::make_mut(&mut map.array_groups).insert(
            base,
            ArrayGroup {
                base_off,
                wty,
                heap,
                dims,
                total: Sz::lit(total as i64),
                key_pieces,
            },
        );
    }
    finalize_const_groups(map)
}

/// [`finalize_array_groups`] for constants, which own no slots: the group is the
/// row-major list of its elements' literals.
fn finalize_const_groups(map: &mut SimVarMap) -> Result<()> {
    let acc = std::mem::take(&mut map.const_acc);
    for (base, mut elems) in acc {
        let Some(rank) = elems.first().map(|(s, _, _)| s.len()) else {
            continue;
        };
        if elems.iter().any(|(s, _, _)| s.len() != rank) {
            continue; // ragged rank
        }
        if elems.iter().any(|(subs, _, _)| subs.iter().any(|&ix| ix < 1)) {
            continue;
        }
        let mut dims = vec![0u32; rank];
        for (subs, _, _) in &elems {
            for (axis, &ix) in subs.iter().enumerate() {
                dims[axis] = dims[axis].max(ix as u32);
            }
        }
        let total: u32 = dims.iter().product();
        if total as usize != elems.len() {
            continue; // not every element is its own constant
        }
        let wty = elems[0].2;
        if elems.iter().any(|(_, _, w)| *w != wty) {
            continue;
        }
        elems.sort_by_key(|(subs, _, _)| {
            subs.iter()
                .enumerate()
                .fold(0u32, |lin, (axis, &ix)| lin * dims[axis] + (ix as u32 - 1))
        });
        let values = elems.into_iter().map(|(_, e, _)| e).collect();
        Arc::make_mut(&mut map.const_groups).insert(base, ConstGroup { wty, dims, values });
    }
    Ok(())
}
