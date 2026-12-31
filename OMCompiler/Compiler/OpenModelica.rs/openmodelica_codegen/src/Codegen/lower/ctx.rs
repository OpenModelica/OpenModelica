//! Codegen contexts and descriptors: `FnCtx`, `SimCtx`, `ProfPlan`,
//! attribute targets, array/scatter groups, slots.

use super::*;
use openmodelica_sim_meta::Sz;

/// Per-function compilation state.
pub(crate) struct FnCtx {
    /// ident -> (local index, Modelica type). Inputs are the wasm params
    /// (indices `0..n_params`); outputs and locals follow.
    pub(super) locals: HashMap<String, (u32, SigTy)>,
    /// Wasm types of every non-parameter local (for `Function::new`), in index
    /// order starting at `n_params`.
    pub(super) extra_locals: Vec<VTy>,
    pub(super) n_params: u32,
    /// Resolves a `CALL` to another generated function.
    pub(super) instrs: Vec<Op>,
    /// Number of currently-open structured-control frames (`block`/`loop`/`if`),
    /// maintained automatically by [`FnCtx::emit`]. A relative branch index to a
    /// frame opened at level `L` is `ctrl_depth - L` (see [`FnCtx::branch_to`]).
    pub(super) ctrl_depth: u32,
    /// Whether a call that can raise an error may have run since the error state
    /// was last checked, at the code emitted so far; see [`ErrorChecks`].
    pub(super) checks: ErrorChecks,
    /// The `ctrl_depth` of the break-target block of each enclosing loop,
    /// innermost last.
    pub(super) loops: Vec<u32>,
    /// Where the equation or statement being lowered came from: C reports a model
    /// error at the generated C position, which `-d=gendebugsymbols` rewrites to
    /// this one, and there is no generated C here to name. Rendered only at the
    /// few sites that can raise one ([`emit_src_loc`]).
    pub(super) src_loc: Option<metamodelica::SourceInfo>,
    /// The equation being lowered (C's `equationIndexes`), 0 outside one.
    pub(crate) eq: i32,
    /// Set when lowering *simulation* equations: a
    /// resolver that maps model component references not bound as wasm locals to
    /// slots in the shared `SimData` block. `None` for ordinary function bodies.
    pub(crate) sim: Option<SimCtx>,
    /// The function whose body this is and its scalar inputs, which a failed
    /// assertion reports (C's `FUNCTION_CONTEXT` name and inputs).
    pub(super) assert_fn: Option<(String, Vec<DAE::Exp>)>,
    /// Dynamic tearing: set while lowering the *casual* tearing set's residual, where
    /// a violated `localCon` constraint ends the evaluation (C's
    /// `residualFuncConstraints` returning 1 — see `createLocalConstraints`).
    pub(super) dt_local_cons: bool,
    /// Record variables held as one wasm local per field (see `flat`).
    pub(super) flat: HashMap<String, FlatVar>,
    pub(super) size_locals: sizes::SizeLocals,
    /// The local holding `threadData_t*` in native code.
    pub(crate) thread_data: u32,
    /// Set for a Modelica function with the ABI of `_functions.c`.
    pub(crate) native_fn: Option<c_functions::NativeFn>,
    /// The structs on the stack of native code: zeroed at the start of the
    /// function and released at `_return:`.
    pub(crate) c_slots: Vec<c_arrays::CSlot>,
    /// The level of the block whose end is `_return:` of a native equation.
    pub(crate) c_return: Option<u32>,
}

#[derive(Clone)]
pub(crate) struct FlatVar {
    pub(super) fields: FlatFields,
    pub(super) locals: Vec<u32>,
}

#[derive(Clone)]
pub(crate) struct SimCtx {
    /// The layout of the model's C `DATA`, which parameter 0 points to.
    pub(crate) c_data: Arc<c_data::CData>,
    /// The locals that hold the base of each `DATA` region this function reads.
    pub(crate) c_bases: Vec<(c_data::CRegion, u32)>,
    pub(crate) c_context: c_data::CContext,
    /// The base and sub-clock of the clocked partition being lowered.
    pub(crate) c_clock: Option<(u32, u32)>,
    pub(crate) data_local: u32,
    /// Canonical cref key (`super::sim_cref_key`) -> slot in `SimData`.
    pub(crate) vars: SlotMap,
    /// Canonical cref key of an *array-valued* model variable (the base name with
    /// no final subscript, e.g. `body.R_start.T`) -> the contiguous slot range its
    /// scalarized elements occupy, through which `c_arrays` reads and writes a
    /// whole array.
    pub(crate) array_groups: GroupMap,
    /// The same keys for the arrays that are not one contiguous range; only a
    /// run-time subscript resolves through these (see `ScatterGroup`).
    pub(crate) scatter_groups: Arc<HashMap<String, ScatterGroup>>,
    /// `varKind = CONST` variables own no slot: a reference is the binding
    /// literal, as in C's `varArrayNameValues`.
    pub(crate) consts: Arc<HashMap<String, metamodelica::Ref<DAE::Exp>>>,
    pub(crate) const_groups: Arc<HashSet<String>>,
    /// External object cref key -> the mangled name of its class's destructor.
    pub(crate) extobj_dtors: Arc<HashMap<String, String>>,
    /// `SimData` byte offset of the `terminal()` flag, raised by the driver for
    /// the run's final discrete update.
    pub(crate) terminal_off: SimOff,
    /// `SimData` byte offset of the `initial()` flag, raised by the driver for
    /// the initialization phase.
    pub(crate) initial_off: SimOff,
    /// `SimGenericCall` index -> the shared for-loop body it runs (C's
    /// `sc.generic_loop_calls`).
    pub(crate) generic_calls: Arc<HashMap<i32, SimCode::SimGenericCall>>,
    /// The divisors a parameter equation checks; dividing by one needs no check.
    pub(crate) checked_divisors: Arc<HashSet<String>>,
    /// Number of `sample(...)` time events, bounding the `active` flag region.
    pub(crate) n_samples: u32,
    /// `SimData` byte offset of the per-sample `active` flags.
    pub(crate) sample_active_off: SimOff,
    /// Number of indexed relations.
    pub(crate) n_relations: u32,
    /// `SimData` byte offset of the homotopy parameter lambda (`homotopy(a, s)` =
    /// `s + lambda*(a-s)`).
    pub(crate) lambda_off: SimOff,
    /// `SimData` byte offset of IDA's `cj` (`$DAE_CJ`, f64).
    pub(crate) dae_cj_off: SimOff,
    /// `SimData` byte offset of C's `skipStartEquations` flag (i32).
    pub(crate) skip_start_off: SimOff,
    /// True while lowering a when-body, which runs only at its event: a violated
    /// `assert()` there is never held.
    pub(crate) when_body: bool,
    /// True while lowering a Jacobian, C's `JACOBIAN_CONTEXT`: a division is
    /// `DIVISION`, not `DIVISION_SIM`.
    pub(crate) jacobian: bool,
    /// Sub-clock block of the clocked partition being lowered — C's
    /// `baseClockIndex`/`subClockIndex`, resolved to an address. `None` outside one.
    pub(crate) sub_clock_off: Option<SimOff>,
}

/// The contiguous `SimData` slot range backing one scalarized array model
/// variable. The backend lays an array's scalar elements out consecutively in
/// row-major order; this records the start offset and shape.
#[derive(Clone)]
pub(crate) struct ArrayGroup {
    /// Byte offset of element `[1,1,…]` (row-major first) within `SimData`.
    pub(crate) base_off: SimOff,
    /// Element value type (`F64` for Real, `I32` for Integer/Boolean).
    pub(crate) wty: WTy,
    /// The elements are Strings.
    pub(crate) heap: bool,
    /// Array dimension sizes (row-major, outermost first).
    pub(crate) dims: Vec<Sz>,
    /// Product of `dims` (number of scalar elements).
    pub(crate) total: Sz,
}

/// An array with no [`ArrayGroup`] because its scalarized elements are not one
/// contiguous block: alias elimination pointed them at unrelated slots, or one is
/// a negated alias. A run-time subscript selects between their own offsets.
#[derive(Clone)]
pub(crate) struct ScatterGroup {
    pub(crate) wty: WTy,
    /// See [`ArrayGroup::heap`].
    pub(crate) heap: bool,
    pub(crate) dims: Vec<u32>,
    /// `SimData` byte offset and alias negation of each element, row-major.
    pub(crate) elems: Vec<(SimOff, Neg)>,
}

/// The model's array groups, shadowed by those of a Jacobian's own arrays.
#[derive(Clone, Default)]
pub(crate) struct GroupMap {
    model: Arc<HashMap<String, ArrayGroup>>,
    overlay: Option<Arc<HashMap<String, ArrayGroup>>>,
}

impl GroupMap {
    pub(crate) fn new(model: Arc<HashMap<String, ArrayGroup>>) -> Self {
        GroupMap { model, overlay: None }
    }

    pub(crate) fn with_overlay(&self, overlay: HashMap<String, ArrayGroup>) -> Self {
        let mut both = self.overlay.as_deref().cloned().unwrap_or_default();
        both.extend(overlay);
        GroupMap {
            model: self.model.clone(),
            overlay: Some(Arc::new(both)),
        }
    }

    pub(crate) fn get(&self, key: &str) -> Option<&ArrayGroup> {
        self.overlay
            .as_ref()
            .and_then(|o| o.get(key))
            .or_else(|| self.model.get(key))
    }

    pub(crate) fn contains_key(&self, key: &str) -> bool {
        self.get(key).is_some()
    }
}

/// The model's cref key -> slot map, shadowed by the keys one Jacobian body binds
/// to its own seed and column slots.
#[derive(Clone)]
pub(crate) struct SlotMap {
    model: Arc<VarTable>,
    overlay: Option<Arc<HashMap<String, SimSlot>>>,
}

impl SlotMap {
    pub(crate) fn new(model: Arc<VarTable>) -> Self {
        SlotMap { model, overlay: None }
    }

    pub(crate) fn with_overlay(&self, overlay: Arc<HashMap<String, SimSlot>>) -> Self {
        let overlay = match &self.overlay {
            Some(under) => {
                let mut both = (**under).clone();
                both.extend(overlay.iter().map(|(k, v)| (k.clone(), v.clone())));
                Arc::new(both)
            }
            None => overlay,
        };
        SlotMap {
            model: self.model.clone(),
            overlay: Some(overlay),
        }
    }

    pub(crate) fn get(&self, key: &str) -> Option<SimSlot> {
        self.overlay
            .as_ref()
            .and_then(|o| o.get(key).copied())
            .or_else(|| self.model.get(key))
    }

    pub(crate) fn contains_key(&self, key: &str) -> bool {
        self.get(key).is_some()
    }
}

/// Split an element key `base[i][j]` into `base` and its 1-based indices.
pub(crate) fn split_elem_key(key: &str) -> Option<(&str, Vec<i32>)> {
    let mut rest = key;
    let mut idx = Vec::new();
    while let Some(stem) = rest.strip_suffix(']') {
        let open = stem.rfind('[')?;
        idx.push(stem[open + 1..].parse().ok()?);
        rest = &stem[..open];
    }
    if idx.is_empty() {
        return None;
    }
    idx.reverse();
    Some((rest, idx))
}

/// The row-major position of `idx` in an array shaped `dims`, if in range.
pub(crate) fn row_major_pos(dims: &[u32], idx: &[i32]) -> Option<u32> {
    if dims.len() != idx.len() {
        return None;
    }
    let mut lin = 0u32;
    for (&d, &i) in dims.iter().zip(idx) {
        if i < 1 || i as u32 > d {
            return None;
        }
        lin = lin * d + (i as u32 - 1);
    }
    Some(lin)
}

/// [`row_major_pos`] for runtime sizes; the bounds are not checked.
pub(crate) fn dyn_row_major_pos(dims: &[Sz], idx: &[i32]) -> Option<Sz> {
    if dims.len() != idx.len() || idx.iter().any(|&i| i < 1) {
        return None;
    }
    let mut lin = Sz::lit(0);
    for (d, &i) in dims.iter().zip(idx) {
        lin = lin * d.clone() + Sz::lit(i as i64 - 1);
    }
    Some(lin)
}

/// An array entry of a [`KeyTable`]: the value of its element at row-major `pos`.
/// `suffix` is the element key's subscript part (`[2][1]`).
pub(crate) trait ArrayEntry: Clone {
    type Value: Clone;
    fn element(&self, pos: u32, suffix: &str) -> Option<Self::Value>;
    /// The element of a runtime-sized array at `idx` (1-based), row-major `pos`.
    fn dyn_element(&self, _idx: &[i32], pos: &Sz, suffix: &str) -> Option<Self::Value> {
        self.element(u32::try_from(pos.as_const()?).ok()?, suffix)
    }
}

/// A cref-key table whose array variables are one entry each instead of one per
/// element: `x[3]` resolves through the entry of `x`.
#[derive(Clone)]
pub(crate) struct KeyTable<A: ArrayEntry> {
    scalars: HashMap<String, A::Value>,
    arrays: HashMap<String, (A, Vec<u32>)>,
    dyn_arrays: HashMap<String, (A, Vec<Sz>)>,
}

impl<A: ArrayEntry> Default for KeyTable<A> {
    fn default() -> Self {
        KeyTable {
            scalars: HashMap::default(),
            arrays: HashMap::default(),
            dyn_arrays: HashMap::default(),
        }
    }
}

impl<A: ArrayEntry> KeyTable<A> {
    pub(crate) fn get(&self, key: &str) -> Option<A::Value> {
        if let Some(v) = self.scalars.get(key) {
            return Some(v.clone());
        }
        let (base, idx) = split_elem_key(key)?;
        if let Some((entry, dims)) = self.arrays.get(base) {
            return entry.element(row_major_pos(dims, &idx)?, &key[base.len()..]);
        }
        let (entry, dims) = self.dyn_arrays.get(base)?;
        entry.dyn_element(&idx, &dyn_row_major_pos(dims, &idx)?, &key[base.len()..])
    }

    pub(crate) fn insert_dyn_array(&mut self, base: String, entry: A, dims: Vec<Sz>) {
        self.dyn_arrays.insert(base, (entry, dims));
    }

    pub(crate) fn dyn_array(&self, base: &str) -> Option<&(A, Vec<Sz>)> {
        self.dyn_arrays.get(base)
    }

    pub(crate) fn insert(&mut self, key: String, value: A::Value) {
        self.scalars.insert(key, value);
    }

    pub(crate) fn insert_array(&mut self, base: String, entry: A, dims: Vec<u32>) {
        self.arrays.insert(base, (entry, dims));
    }

    /// The entry of the whole array `base`.
    pub(crate) fn array(&self, base: &str) -> Option<&(A, Vec<u32>)> {
        self.arrays.get(base)
    }
}

impl ArrayEntry for SimSlot {
    type Value = SimSlot;
    fn element(&self, pos: u32, _: &str) -> Option<SimSlot> {
        if sizes::is_dyn(self.off) {
            return self.dyn_element(&[], &Sz::lit(pos as i64), "");
        }
        let stride = self.wty.bytes();
        let pre = if self.pre != 0 {
            self.pre + SimOff::from(pos * stride)
        } else {
            0
        };
        Some(SimSlot {
            off: self.off + SimOff::from(pos * stride),
            pre,
            ..*self
        })
    }
    fn dyn_element(&self, _: &[i32], pos: &Sz, _: &str) -> Option<SimSlot> {
        let stride = self.wty.bytes() as i64;
        let at = |off: SimOff| sizes::sim_offset(&(sizes::off_sz(off) + pos.clone() * stride)).ok();
        let pre = if self.pre != 0 { at(self.pre)? } else { 0 };
        Some(SimSlot {
            off: at(self.off)?,
            pre,
            ..*self
        })
    }
}

/// A start-value slot (the realVars `start` attribute region).
#[derive(Clone, Copy)]
pub(crate) struct StartSlot(pub(crate) SimOff);

impl ArrayEntry for StartSlot {
    type Value = SimOff;
    fn element(&self, pos: u32, _: &str) -> Option<SimOff> {
        Some(self.0 + SimOff::from(pos * 8))
    }
    fn dyn_element(&self, _: &[i32], pos: &Sz, _: &str) -> Option<SimOff> {
        sizes::sim_offset(&(sizes::off_sz(self.0) + pos.clone() * 8)).ok()
    }
}

/// The elements' start expressions, row-major.
#[derive(Clone)]
pub(crate) struct StartExps(pub(crate) Arc<[Option<metamodelica::Ref<DAE::Exp>>]>);

impl ArrayEntry for StartExps {
    type Value = Option<metamodelica::Ref<DAE::Exp>>;
    fn element(&self, pos: u32, _: &str) -> Option<Self::Value> {
        self.0.get(pos as usize).cloned()
    }
    /// A runtime-sized array keeps its one whole-array start expression.
    fn dyn_element(&self, idx: &[i32], _: &Sz, _: &str) -> Option<Self::Value> {
        Some(self.0.first()?.as_ref().map(|e| crate::Codegen::index_exp(e, idx)))
    }
}

/// An alias array's target array key and negation.
#[derive(Clone)]
pub(crate) struct AliasTarget(pub(crate) String, pub(crate) Neg);

impl ArrayEntry for AliasTarget {
    type Value = (String, Neg);
    fn element(&self, _: u32, suffix: &str) -> Option<(String, Neg)> {
        Some((format!("{}{suffix}", self.0), self.1))
    }
}

/// The model's variable slots. `$PRE.<key>` is the slot mirroring `<key>`'s in a
/// region that carries pre-values.
#[derive(Clone, Default)]
pub(crate) struct VarTable {
    pub(crate) slots: KeyTable<SimSlot>,
    pub(crate) pre: Option<openmodelica_sim_meta::Layout<SimOff>>,
}

impl VarTable {
    pub(crate) fn get(&self, key: &str) -> Option<SimSlot> {
        if let Some(s) = self.slots.get(key) {
            return Some(s);
        }
        let live = self.get(key.strip_prefix("$PRE.")?)?;
        if live.pre != 0 {
            return Some(SimSlot {
                off: live.pre,
                pre: 0,
                ..live
            });
        }
        Some(SimSlot {
            off: self.pre.as_ref()?.pre_slot_off(live.off)?,
            ..live
        })
    }

    pub(crate) fn insert(&mut self, key: String, slot: SimSlot) {
        self.slots.insert(key, slot);
    }
}

/// A scalar model variable's location within the `SimData` block.
#[derive(Clone, Copy)]
pub(crate) struct SimSlot {
    /// Byte offset of the value within the `SimData` block.
    pub(crate) off: SimOff,
    /// Value type — `F64` for Real, `I32` for Integer/Boolean/String.
    pub(crate) wty: WTy,
    /// Alias negation: the cref is a negated alias of the variable at `off`, so
    /// a read negates and a write is rejected (aliases are never assigned).
    pub(crate) negate: Neg,
    /// The slot holds a String.
    pub(crate) heap: bool,
    /// The `pre()` slot when it is not the layout's mirror of `off` (a resizable
    /// model's); 0 otherwise.
    pub(crate) pre: SimOff,
}

impl FnCtx {
    /// The simulation context, present whenever a *simulation* equation function
    /// is being lowered (`new_sim`). Absent for ordinary Modelica-function
    /// lowering; reaching a sim-only path without it is an internal error, so it
    /// is surfaced as a `Result` rather than an `unwrap` that would trap the JIT.
    pub(crate) fn sim(&self) -> Result<&SimCtx> {
        self.sim
            .as_ref()
            .ok_or_else(|| "Codegen: sim context missing (internal error)")
    }

    pub(crate) fn set_src_loc(&mut self, info: &metamodelica::SourceInfo) {
        self.src_loc = Some(info.clone());
    }

    /// Instructions emitted so far: where to cut a split equation function.
    pub(crate) fn instr_len(&self) -> usize {
        self.instrs.len()
    }

    /// Whether the instructions from `from` on call a C function.
    pub(crate) fn calls_c_since(&self, from: usize) -> bool {
        self.instrs[from..]
            .iter()
            .any(|op| matches!(op, Op::CCall(_) | Op::CCallPtr(_)))
    }

    /// Whether an error check follows the last C call on every path to here:
    /// after the check, no call and no branch.
    pub(crate) fn checked_since_call(&self) -> bool {
        use we::Instruction as I;
        for (k, op) in self.instrs.iter().enumerate().rev() {
            match op {
                Op::Wasm(I::BrIf(_)) => {
                    return k > 0
                        && matches!(&self.instrs[k - 1], Op::Wasm(I::I32Load(m)) if m.offset == c_data::error_state() as u64);
                }
                Op::CCall(_) | Op::CCallPtr(_) => return false,
                Op::Wasm(
                    I::Block(_)
                    | I::Loop(_)
                    | I::If(_)
                    | I::Else
                    | I::End
                    | I::Br(_)
                    | I::BrTable(..)
                    | I::Return
                    | I::Call(_)
                    | I::CallIndirect { .. }
                    | I::TryTable(..)
                    | I::Try(_),
                ) => return false,
                _ => {}
            }
        }
        false
    }

    pub(crate) fn emit(&mut self, i: impl Into<Op>) {
        let i = i.into();
        self.checks.track(&i);
        // Track structured-control nesting so `break`/`continue` can compute their
        // relative branch depth. `Else` keeps the same frame; `End` closes one.
        match &i {
            Op::Wasm(
                we::Instruction::Block(_)
                | we::Instruction::Loop(_)
                | we::Instruction::If(_)
                | we::Instruction::TryTable(..)
                | we::Instruction::Try(_),
            ) => {
                self.ctrl_depth += 1;
            }
            Op::Wasm(we::Instruction::End) => {
                self.ctrl_depth = self.ctrl_depth.saturating_sub(1);
            }
            _ => {}
        }
        self.instrs.push(i);
    }

    pub(crate) fn ctrl_depth(&self) -> u32 {
        self.ctrl_depth
    }

    /// The code before may have raised an error, as at the start of a function.
    pub(crate) fn assume_unchecked(&mut self) {
        self.checks.unchecked = true;
    }

    /// Emit an unconditional branch to the structured-control frame that was open
    /// at `target_level` (a recorded `ctrl_depth`). `br 0` is the innermost frame.
    pub(super) fn branch_to(&mut self, target_level: u32) {
        let rel = self.ctrl_depth - target_level;
        self.emit(we::Instruction::Br(rel));
    }
    /// Allocate a fresh scratch local of the given type and return its index.
    /// Never reused, so transient uses inside one expression never clobber.
    pub(crate) fn alloc_temp(&mut self, ty: impl Into<VTy>) -> u32 {
        let idx = self.n_params + self.extra_locals.len() as u32;
        self.extra_locals.push(ty.into());
        idx
    }
    /// An equation function of a C model, `(DATA*, threadData_t*)`: `sim.c_data`
    /// is set, and `data_local` is a local no address is ever read from.
    pub(crate) fn new_native(sim: SimCtx) -> Self {
        Self::new_native_params(sim, 2)
    }

    /// [`Self::new_native`] with parameters after `DATA*` and `threadData_t*`.
    pub(crate) fn new_native_params(sim: SimCtx, n_params: u32) -> Self {
        let mut ctx = Self::new_sim_params(sim, n_params);
        let poison = ctx.alloc_temp(WTy::I32);
        if let Some(sim) = ctx.sim.as_mut() {
            sim.data_local = poison;
        }
        ctx
    }

    /// A sim helper taking extra pointer parameters after the `DATA` pointer (wasm
    /// locals `1..n_params`).
    pub(crate) fn new_sim_params(sim: SimCtx, n_params: u32) -> Self {
        FnCtx {
            locals: HashMap::default(),
            extra_locals: Vec::new(),
            n_params, // local 0 = SimData pointer
            instrs: Vec::new(),
            ctrl_depth: 0,
            checks: Default::default(),
            loops: Vec::new(),
            src_loc: None,
            eq: 0,
            // The scratch locals belong to this function, whatever `sim` was cloned from.
            sim: Some(SimCtx {
                c_bases: Vec::new(),
                ..sim
            }),
            assert_fn: None,
            dt_local_cons: false,
            flat: HashMap::default(),
            size_locals: Default::default(),
            thread_data: 1,
            native_fn: None,
            c_slots: Vec::new(),
            c_return: None,
        }
    }

    pub(crate) fn dt_local_cons(&self) -> bool {
        self.dt_local_cons
    }

    /// Open `if (cond)`; `sim_else` starts the next branch, `sim_end_block` closes one.
    pub(crate) fn sim_if_cond(&mut self, cond: &DAE::Exp) -> Result<()> {
        let w = compile_exp(self, cond)?;
        coerce(self, w, WTy::I32);
        self.emit(we::Instruction::If(we::BlockType::Empty));
        Ok(())
    }

    pub(crate) fn sim_else(&mut self) {
        self.emit(we::Instruction::Else);
    }

    pub(crate) fn sim_end_block(&mut self) {
        self.emit(we::Instruction::End);
    }

    /// Push the Boolean value of `cond`.
    pub(crate) fn emit_condition(&mut self, cond: &DAE::Exp) -> Result<()> {
        let w = compile_exp(self, cond)?;
        coerce(self, w, WTy::I32);
        Ok(())
    }

    pub(crate) fn sim_assign(&mut self, lhs: &DAE::Exp, rhs: &DAE::Exp) -> Result<()> {
        compile_assign(self, lhs, rhs)
    }

    /// Lower a list of algorithm statements into this context.
    pub(crate) fn sim_stmts(&mut self, stmts: &List<metamodelica::Ref<DAE::Statement>>) -> Result<()> {
        compile_stmts(self, stmts)
    }

    /// Emit `functionStoreDelayed`: `storeDelayedExpression` per `delay(...)`
    /// expression (C's `function_storeDelayed`).
    pub(crate) fn emit_store_delayed(&mut self, delayed: &SimCode::DelayedExpression) -> Result<()> {
        for (idx, args) in delayed.delayedExps.iter() {
            self.eq = *idx;
            self.emit_store_delay(&DAE::Exp::ICONST { integer: *idx }, args)?;
        }
        for (idx, args, iters) in delayed.delayedLoops.iter() {
            let iters: Vec<_> = iters.iter().collect();
            generic_calls::emit_loops(self, &iters, &mut |ctx, _| ctx.emit_store_delay(idx, args))?;
        }
        Ok(())
    }

    fn emit_store_delay(
        &mut self,
        index: &DAE::Exp,
        (e, d, dmax): &(
            metamodelica::Ref<DAE::Exp>,
            metamodelica::Ref<DAE::Exp>,
            metamodelica::Ref<DAE::Exp>,
        ),
    ) -> Result<()> {
        self.emit(we::Instruction::LocalGet(0));
        self.emit_thread_data();
        let w = compile_exp(self, index)?;
        coerce(self, w, WTy::I32);
        for exp in [e, d, dmax] {
            let w = compile_exp(self, exp)?;
            coerce(self, w, WTy::F64);
        }
        const P: VTy = VTy::Ptr;
        self.emit(Op::CCall(Arc::new(CFn::runtime(
            "storeDelayedExpression",
            &[P, P, VTy::I32, VTy::F64, VTy::F64, VTy::F64],
            None,
        ))));
        Ok(())
    }

    /// Emit `functionStoreSpatialDistribution`: `storeSpatialDistribution` per
    /// `spatialDistribution(...)` operator (C's `function_storeSpatialDistribution`).
    ///
    /// An operator inside an `if`-branch is guarded by the same condition as the
    /// branch: storing while it is inactive would advance a profile the model is not
    /// reading (#16099).
    pub(crate) fn emit_store_spatial(&mut self, spatial: &[SimCode::SpatialDistribution]) -> Result<()> {
        for sd in spatial {
            if let Some(cond) = &sd.condition {
                compile_bool_operand(self, cond)?;
                self.emit(we::Instruction::If(we::BlockType::Empty));
            }
            self.eq = sd.index;
            self.emit(we::Instruction::LocalGet(0));
            self.emit_thread_data();
            self.emit(we::Instruction::I32Const(sd.index));
            for exp in [&sd.in0, &sd.in1, &sd.pos] {
                let w = compile_exp(self, exp)?;
                coerce(self, w, WTy::F64);
            }
            let w = compile_exp(self, &sd.dir)?;
            coerce(self, w, WTy::I32);
            const P: VTy = VTy::Ptr;
            self.emit(Op::CCall(Arc::new(CFn::runtime(
                "storeSpatialDistribution",
                &[P, P, VTy::I32, VTy::F64, VTy::F64, VTy::F64, VTy::I32],
                None,
            ))));
            self.emit_error_check();
            if sd.condition.is_some() {
                self.emit(we::Instruction::End);
            }
        }
        Ok(())
    }

    /// Emit `functionInitSpatialDistribution`: allocate the operators for this run
    /// and fill each from its `initialPoints`/`initialValues` parameter arrays (C's
    /// `allocSpatialDistribution` + `function_initSpatialDistribution`).
    pub(crate) fn emit_init_spatial(
        &mut self,
        _n_spatial: u32,
        spatial: &[SimCode::SpatialDistribution],
    ) -> Result<()> {
        const P: VTy = VTy::Ptr;
        for sd in spatial {
            let points = c_arrays::compile_array(self, &sd.initPnts)?;
            let values = c_arrays::compile_array(self, &sd.initVals)?;
            self.emit(we::Instruction::LocalGet(0));
            self.emit_thread_data();
            self.emit(we::Instruction::I32Const(sd.index));
            self.emit(we::Instruction::LocalGet(points));
            self.emit(we::Instruction::LocalGet(values));
            self.emit(we::Instruction::I32Const(sd.initSize));
            self.emit(Op::CCall(Arc::new(CFn::runtime(
                "initSpatialDistribution",
                &[P, P, VTy::I32, P, P, VTy::I32],
                None,
            ))));
        }
        return Ok(());
    }

    /// Lower a `when {conditions} then whenStmtLst; elseWhen` equation. The body
    /// runs on the rising edge of any condition — `cond && !pre(cond)`, matching
    /// the C target (`equationWhen`) — so it fires once per event and pre-values
    /// must be saved after each step.
    pub(crate) fn sim_when(
        &mut self,
        conditions: &List<metamodelica::Ref<DAE::ComponentRef>>,
        stmts: &List<openmodelica_backend_types::BackendDAE::WhenOperator>,
        else_when: &Option<metamodelica::Ref<openmodelica_simcode_types::SimCode::SimEqSystem>>,
    ) -> Result<()> {
        use we::Instruction as I;
        let conds: Vec<&metamodelica::Ref<DAE::ComponentRef>> = (&**conditions).into_iter().collect();
        // Edge guard: OR of `cond && !pre(cond)`; an empty condition list never
        // fires (C emits `0`).
        if conds.is_empty() {
            self.emit(I::I32Const(0));
        } else {
            // C reads a whole array as its first element (`cref2simvar`).
            let read = |ctx: &mut Self, c: &DAE::ComponentRef| -> Result<Option<WTy>> {
                let group = sim_cref_key(c)
                    .ok()
                    .filter(|k| !ctx.sim().is_ok_and(|s| s.vars.contains_key(k)))
                    .and_then(|k| ctx.sim().ok()?.array_groups.get(&k).cloned())
                    .filter(|g| !g.heap);
                match group {
                    Some(g) => {
                        let rel = ctx.emit_sim_base(g.base_off)?;
                        ctx.emit(match g.wty {
                            WTy::F64 => we::Instruction::F64Load(mem_arg(rel, 3)),
                            WTy::I32 => we::Instruction::I32Load(mem_arg(rel, 2)),
                        });
                        Ok(Some(g.wty))
                    }
                    None => compile_sim_cref_read(ctx, c),
                }
            };
            for (i, c) in conds.iter().enumerate() {
                if read(self, c)?.is_none() {
                    return Err("Codegen: when-condition is not a model variable");
                }
                let pre = pre_cref(c);
                read(self, &pre)?;
                self.emit(I::I32Eqz); // !pre(cond)
                self.emit(I::I32And); // cond && !pre(cond)
                if i > 0 {
                    self.emit(I::I32Or);
                }
            }
        }
        self.emit(I::If(we::BlockType::Empty));
        let outer = self.set_when_body(true);
        for op in &**stmts {
            self.lower_when_op(op)?;
        }
        self.set_when_body(outer);
        if let Some(ew) = else_when {
            self.emit(I::Else);
            match &**ew {
                openmodelica_simcode_types::SimCode::SimEqSystem::SES_WHEN {
                    conditions,
                    whenStmtLst,
                    elseWhen,
                    ..
                } => self.sim_when(conditions, whenStmtLst, elseWhen)?,
                _other => return Err("Codegen: elseWhen is not a SES_WHEN"),
            }
        }
        self.emit(I::End);
        Ok(())
    }

    /// Enter or leave a when-body; returns the previous state.
    pub(super) fn set_when_body(&mut self, on: bool) -> bool {
        self.sim
            .as_mut()
            .is_some_and(|s| core::mem::replace(&mut s.when_body, on))
    }

    fn lower_when_op(&mut self, op: &openmodelica_backend_types::BackendDAE::WhenOperator) -> Result<()> {
        use openmodelica_backend_types::BackendDAE::WhenOperator as W;
        match op {
            W::ASSIGN { left, right, .. } => compile_assign(self, left, right),
            W::REINIT { stateVar, value, .. } => {
                let ty = openmodelica_frontend_base::ComponentReference::crefTypeFull(stateVar)
                    .ok()
                    .filter(|t| matches!(&**t, DAE::Type::T_ARRAY { .. }))
                    .unwrap_or_else(crate::Codegen::t_real);
                let lhs = DAE::Exp::CREF {
                    componentRef: stateVar.clone(),
                    ty,
                };
                compile_assign(self, &lhs, value)?;
                c_runtime::emit_reinit_note(self, stateVar)
            }
            W::TERMINATE { message, source } => emit_terminate(self, message, source),
            W::ASSERT {
                condition,
                message,
                level,
                source,
            } => emit_assert(self, condition, message, level, source),
            W::NORETCALL { exp, .. } => emit_noretcall(self, exp),
        }
    }

    /// The body of a function over a C `DATA`, as `Op`s.
    pub(crate) fn finish_native(mut self) -> (Vec<VTy>, Vec<Op>) {
        self.emit(we::Instruction::End);
        // Checked where the sizes are made: each has a C location.
        let sizes = self.c_size_prologue().unwrap_or_default();
        let mut prologue = c_arrays::slot_prologue(&self.c_slots);
        prologue.extend(self.c_prologue());
        prologue.extend(sizes);
        self.instrs.splice(0..0, prologue);
        (self.extra_locals, self.instrs)
    }
}

/// Which error checks the code needs: the error state can change only in a
/// call, so a check after code that made none since the last one is redundant.
/// Followed through the blocks as [`FnCtx::emit`] emits them.
#[derive(Debug)]
pub(crate) struct ErrorChecks {
    unchecked: bool,
    frames: Vec<CheckFrame>,
}

#[derive(Debug)]
struct CheckFrame {
    entry: bool,
    /// The state at the end of the `then` of an `if` with an `else`.
    then_end: Option<bool>,
    /// The state at a branch to the end of the block.
    branched: bool,
    is_if: bool,
    is_loop: bool,
}

impl Default for ErrorChecks {
    fn default() -> Self {
        ErrorChecks {
            unchecked: true,
            frames: Vec::new(),
        }
    }
}

/// Runtime functions that never raise.
const NO_RAISE: &[&str] = &[
    "omc_array_release",
    "omc_array_retain",
    "omc_rc_release",
    "omc_rc_retain",
    "real_real_pow",
    "memset",
    "memcpy",
    "free",
];

impl ErrorChecks {
    fn track(&mut self, op: &Op) {
        use we::Instruction as I;
        match op {
            Op::CCall(f) if NO_RAISE.contains(&f.name.as_ref()) => {}
            Op::CCall(_) | Op::CCallPtr(_) => self.unchecked = true,
            Op::Wasm(I::Call(index)) if (*index as usize) < super::BUILTINS.len() => {}
            Op::Wasm(I::Call(_) | I::CallIndirect { .. }) => self.unchecked = true,
            Op::Wasm(i @ (I::Block(_) | I::Loop(_) | I::If(_) | I::TryTable(..) | I::Try(_))) => {
                self.frames.push(CheckFrame {
                    entry: self.unchecked,
                    then_end: None,
                    branched: false,
                    is_if: matches!(i, I::If(_)),
                    is_loop: matches!(i, I::Loop(_)),
                });
                // A later iteration starts after the end of this one.
                if matches!(i, I::Loop(_)) {
                    self.unchecked = true;
                }
            }
            Op::Wasm(I::Else) => {
                if let Some(f) = self.frames.last_mut() {
                    f.then_end = Some(self.unchecked);
                    self.unchecked = f.entry;
                }
            }
            Op::Wasm(I::End) => {
                if let Some(f) = self.frames.pop() {
                    self.unchecked |= f.branched || (f.is_if && f.then_end.unwrap_or(f.entry));
                }
            }
            Op::Wasm(I::Br(depth) | I::BrIf(depth)) => {
                let n = self.frames.len();
                if let Some(f) = (*depth as usize)
                    .checked_add(1)
                    .and_then(|d| n.checked_sub(d))
                    .map(|k| &mut self.frames[k])
                    && !f.is_loop
                {
                    f.branched |= self.unchecked;
                }
            }
            _ => {}
        }
    }

    /// Whether the error state needs a check here; the check makes it current.
    pub(crate) fn take(&mut self) -> bool {
        core::mem::replace(&mut self.unchecked, false)
    }
}
