//! Codegen contexts and descriptors: `FnCtx`, `SimCtx`, `Literals`,
//! `ProfPlan`, `NlsJob`, attribute targets, array/scatter/const groups, slots.

use super::*;
use openmodelica_sim_meta::Sz;

/// The module's constant pool: every literal concatenated into the single
/// passive data segment 0, since `memory.init` reads its segment at a source
/// offset. One segment rather than one per literal, which wasm caps at 100000.
#[derive(Default)]
pub(crate) struct Literals {
    blob: Vec<u8>,
    /// `(hash, len)` -> offsets already placed. Keyed by hash so the pool is not
    /// held twice; `intern` still compares before reusing one.
    seen: HashMap<(u64, usize), Vec<u32>>,
}

impl Literals {
    /// Offset of `bytes` within segment 0, appending them if not already there.
    pub(crate) fn intern(&mut self, bytes: &[u8]) -> u32 {
        use core::hash::{Hash, Hasher};
        let mut h = std::collections::hash_map::DefaultHasher::new();
        bytes.hash(&mut h);
        let key = (h.finish(), bytes.len());
        let offsets = self.seen.entry(key).or_default();
        if let Some(&off) = offsets
            .iter()
            .find(|&&o| self.blob[o as usize..][..bytes.len()] == *bytes)
        {
            return off;
        }
        let off = self.blob.len() as u32;
        self.blob.extend_from_slice(bytes);
        offsets.push(off);
        off
    }

    /// Whether nothing was interned. Not "the blob is empty": an empty String
    /// literal adds no bytes but still emits a `memory.init` naming segment 0.
    pub(crate) fn is_empty(&self) -> bool {
        self.seen.is_empty()
    }

    pub(crate) fn blob(&self) -> &[u8] {
        &self.blob
    }
}

/// Per-function compilation state.
pub(crate) struct FnCtx<'a> {
    /// ident -> (local index, Modelica type). Inputs are the wasm params
    /// (indices `0..n_params`); outputs and locals follow.
    pub(super) locals: HashMap<String, (u32, SigTy)>,
    /// Wasm types of every non-parameter local (for `Function::new`), in index
    /// order starting at `n_params`.
    pub(super) extra_locals: Vec<VTy>,
    pub(super) n_params: u32,
    /// Output local indices, pushed (in order) before every `return`.
    pub(super) outputs: Vec<(u32, SigTy)>,
    /// Resolves a `CALL` to another generated function.
    pub(super) by_name: &'a HashMap<String, FnInfo>,
    /// Module-wide constant pool; `intern` gives the offset into data segment 0.
    pub(super) literals: &'a mut Literals,
    pub(super) instrs: Vec<Op>,
    /// Number of currently-open structured-control frames (`block`/`loop`/`if`),
    /// maintained automatically by [`FnCtx::emit`]. A relative branch index to a
    /// frame opened at level `L` is `ctrl_depth - L` (see [`FnCtx::branch_to`]).
    pub(super) ctrl_depth: u32,
    /// Stack of enclosing loops, innermost last: `(break_level, continue_level)`,
    /// the `ctrl_depth` values of the loop's break-target and continue-target
    /// blocks. Drives `break`/`continue` (`STMT_BREAK`/`STMT_CONTINUE`).
    pub(super) loops: Vec<(u32, u32)>,
    /// Heap locals that hold a *borrowed* reference (not owned), so they must be
    /// skipped by `release_heap_locals` — currently the `for x in array` iterator,
    /// which aliases an element of the array that outlives the loop.
    pub(super) borrowed_locals: Vec<u32>,
    /// Record locals still holding the null handle their first assignment
    /// replaces, so that assignment has nothing to release.
    pub(super) null_locals: Vec<u32>,
    /// Scratch pair shared by every [`emit_elem_ptr`] in the body: its sequence is
    /// straight-line, so one pair is enough.
    pub(super) elem_ptr_tmp: Option<(u32, u32)>,
    /// Where the equation or statement being lowered came from: C reports a model
    /// error at the generated C position, which `-d=gendebugsymbols` rewrites to
    /// this one, and there is no generated C here to name. Rendered only at the
    /// few sites that can raise one ([`emit_src_loc`]).
    pub(super) src_loc: Option<metamodelica::SourceInfo>,
    /// The equation being lowered (C's `equationIndexes`), 0 outside one.
    pub(crate) eq: i32,
    /// Set when lowering *simulation* equations (the `CodegenWasmJit` target): a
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
    /// Dynamic tearing: while lowering the casual tearing set itself, the
    /// [`ctrl_depth`](Self::ctrl_depth) of the block a failed solve branches out of,
    /// to hand the component to the strict set instead of reporting it unsolved.
    pub(super) dt_fallback: Option<u32>,
    /// Record variables held as one wasm local per field (see `flat`).
    pub(super) flat: HashMap<String, FlatVar>,
    /// Per output: the name of its [`FlatVar`], if it is one.
    pub(super) flat_outs: Vec<Option<String>>,
    /// Flat outputs are returned field by field (a `$flat` variant), not boxed.
    pub(super) flat_results: bool,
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

/// Resolver for model variables when lowering simulation equations. Component
/// references that are not function-local wasm slots (states, state
/// derivatives, algebraics, parameters, `time`) are read/written through the
/// `SimData` block whose base pointer is held in the wasm local `data_local`
/// (the equation function's first parameter); every variable lives at a
/// compile-time-constant byte offset. See `CodegenWasmJit`.
///
/// The maps are shared (`Arc`) with `SimVarMap`, not copied: one `SimCtx` is built
/// per generated function and a large model has hundreds of them.
/// `+profiling`: which clock each profiled function and equation block ticks —
/// C's `<fn>_index` defines and `profileBlockIndex` (see `prof.rs`).
pub(crate) struct ProfPlan {
    /// C's `measure_time_flag`: bit 1 `blocks`, bit 2 `all`, bit 4 html.
    pub(crate) level: u8,
    pub(crate) n_functions: u32,
    pub(crate) n_blocks: u32,
    /// Mangled function name -> clock.
    pub(crate) fn_index: HashMap<String, u32>,
    /// Equation index -> profile block; the block's clock is `n_functions + block`.
    pub(crate) blocks: HashMap<i32, u32>,
}

impl ProfPlan {
    pub(crate) fn all(&self) -> bool {
        self.level & 2 != 0
    }
    pub(crate) fn block_clock(&self, eq_index: i32) -> Option<u32> {
        self.blocks.get(&eq_index).map(|b| self.n_functions + b)
    }
}

#[derive(Clone)]
pub(crate) struct SimCtx {
    /// wasm local index holding the `SimData` base pointer.
    /// Set when the model data is a C `DATA`: parameter 0 is the `DATA*`, and
    /// `data_local` is a local that never holds an address.
    pub(crate) c_data: Option<Arc<c_data::CData>>,
    /// The locals that hold the base of each `DATA` region this function reads.
    pub(crate) c_bases: Vec<(c_data::CRegion, u32)>,
    pub(crate) c_context: c_data::CContext,
    /// The base and sub-clock of the clocked partition being lowered.
    pub(crate) c_clock: Option<(u32, u32)>,
    pub(crate) data_local: u32,
    /// Canonical cref key (`super::sim_cref_key`) -> slot in `SimData`.
    pub(crate) vars: SlotMap,
    /// Canonical cref key -> its `start` value expression (for `$START.<cref>`),
    /// `None` when the variable has no explicit start (defaults to the type's
    /// zero). Stored separately from `vars` because `$START` reads the start
    /// attribute, not the live value.
    pub(crate) starts: Arc<KeyTable<StartExps>>,
    /// State cref key -> its start-value slot; `$START.<key>` reads the slot when
    /// present, else the inline expression. Empty while building the fill function.
    pub(crate) start_slots: Arc<KeyTable<StartSlot>>,
    /// Alias cref key -> (target cref key, negation) for `$START.<alias>`.
    pub(crate) start_aliases: Arc<KeyTable<AliasTarget>>,
    /// Canonical cref key of an *array-valued* model variable (the base name with
    /// no final subscript, e.g. `body.R_start.T`) -> the contiguous slot range its
    /// scalarized elements occupy. A whole-array reference reads/writes the range
    /// as one runtime array object (gather on read, scatter on assign). See
    /// `compile_sim_cref_read`/`compile_sim_cref_assign`.
    pub(crate) array_groups: Arc<HashMap<String, ArrayGroup>>,
    /// The same keys for the arrays that are not one contiguous range; only a
    /// run-time subscript resolves through these (see `ScatterGroup`).
    pub(crate) scatter_groups: Arc<HashMap<String, ScatterGroup>>,
    /// `varKind = CONST` variables own no slot: a reference is the binding
    /// literal, as in C's `varArrayNameValues`.
    pub(crate) consts: Arc<HashMap<String, metamodelica::Ref<DAE::Exp>>>,
    pub(crate) const_groups: Arc<HashMap<String, ConstGroup>>,
    /// External object cref key -> the mangled name of its class's destructor.
    pub(crate) extobj_dtors: Arc<HashMap<String, String>>,
    /// `SimData` byte offset of the `terminate` flag, written by a fired
    /// `terminate(...)` when-operator (see `lower_when_op`).
    pub(crate) terminate_off: SimOff,
    /// `SimData` byte offset of the `terminal()` flag, raised by the driver for
    /// the run's final discrete update.
    pub(crate) terminal_off: SimOff,
    /// `SimData` byte offset of the `initial()` flag, raised by the driver for
    /// the initialization phase.
    pub(crate) initial_off: SimOff,
    /// `SimData` byte offset of the fired `terminate(...)`'s message + source
    /// position (C's `TermMsg`/`TermInfo`).
    pub(crate) term_info_off: SimOff,
    /// `SimData` byte offset of the nonlinear-solver failure flag, raised by a
    /// non-converging `SES_NONLINEAR` system (`rt_solve_nls`).
    pub(crate) nls_fail_off: SimOff,
    /// `SES_NONLINEAR` system index -> its `rt_solve_nls` job (shared-table slot
    /// + unknown count). Empty when the model has no nonlinear systems.
    pub(crate) nls_jobs: Arc<HashMap<i32, NlsJob>>,
    /// `SimGenericCall` index -> the shared for-loop body it runs (C's
    /// `sc.generic_loop_calls`).
    pub(crate) generic_calls: Arc<HashMap<i32, SimCode::SimGenericCall>>,
    /// The divisors a parameter equation checks; dividing by one needs no check.
    pub(crate) checked_divisors: Arc<HashSet<String>>,
    /// Number of `sample(...)` time events, bounding the `active` flag region.
    pub(crate) n_samples: u32,
    /// `SimData` byte offset of the per-sample `active` flags.
    pub(crate) sample_active_off: SimOff,
    /// `SimData` byte offset of the held relation values (`relations[]`).
    pub(crate) relations_off: SimOff,
    /// `SimData` byte offset of the relation-evaluation-mode flag.
    pub(crate) rel_fresh_off: SimOff,
    /// `SimData` byte offset of the held relation snapshot — the hysteresis
    /// *direction* source, held fixed across an event's discrete update.
    pub(crate) stored_rel_off: SimOff,
    /// `SimData` byte offset of `relationsPre` (held-mode relation values).
    pub(crate) relations_pre_off: SimOff,
    /// `SimData` byte offset of `relationsSettled` (C's settled state per relation).
    pub(crate) rel_settled_off: SimOff,
    /// `SimData` byte offset of `relationsOutside` (marks of a marked evaluation).
    pub(crate) rel_outside_off: SimOff,
    /// `SimData` byte offset of the `markRelationsOutside` flag.
    pub(crate) mark_rel_outside_off: SimOff,
    /// Scratch i32 locals of the hysteresis relation state; no expression is
    /// lowered while they are live, so one set serves every relation in the body.
    pub(crate) rel_state_tmp: Option<[u32; 5]>,
    /// Number of indexed relations.
    pub(crate) n_relations: u32,
    /// `SimData` byte offset of the held math-event values (`mathEventsValuePre`).
    pub(crate) mathevents_off: SimOff,
    /// Number of math-event slots (bounds the `mathEventsValuePre` region).
    pub(crate) n_mathevents: u32,
    /// `SimData` byte offset of the homotopy parameter lambda (`homotopy(a, s)` =
    /// `s + lambda*(a-s)`).
    pub(crate) lambda_off: SimOff,
    /// `SimData` byte offset of C's `skipStartEquations` flag (i32).
    pub(crate) skip_start_off: SimOff,
    /// C's `homotopyMethod` code, handed to `rt_solve_nls`.
    pub(crate) homotopy_method: u8,
    /// True while lowering the `functionZeroCrossings` body: an indexed relation is
    /// then evaluated *fresh* (so a sign change is detectable) rather than held.
    pub(crate) zc_context: bool,
    /// True while lowering a when-body, which runs only at its event: a violated
    /// `assert()` there is never held (`rt_assert_when`).
    pub(crate) when_body: bool,
    /// True while lowering a Jacobian, C's `JACOBIAN_CONTEXT`: a division is
    /// `DIVISION`, not `DIVISION_SIM`.
    pub(crate) jacobian: bool,
    /// `SimData` byte offset of the zero-crossing hysteresis tolerance, written by
    /// the driver at run start from the run's tolerance. Continuous (Real) indexed
    /// relations use a ±`tolZC*(max(|a|,|b|)+max(nom))` band at events and in
    /// `functionZeroCrossings` so a relation stays put within the band — this keeps
    /// a bouncing ball from chattering through the floor near rest.
    pub(crate) zctol_off: SimOff,
    /// C's `data->localData[1]->realVars` as `(one past the live real region, the
    /// mirror's base)`; `None` when no linear system reads it.
    pub(crate) old_real: Option<(SimOff, SimOff, SimOff)>,
    /// `SimData` byte offset of `zeroCrossingsPre` — the previous accepted
    /// g-values, read by the `delayZeroCrossing` builtin in `zc_context`.
    pub(crate) zc_pre_off: SimOff,
    /// `SimData` byte offset of the per-base-clock `$_clkfire` flags.
    pub(crate) clock_fire_off: SimOff,
    /// Sub-clock block of the clocked partition being lowered — C's
    /// `baseClockIndex`/`subClockIndex`, resolved to an address. `None` outside one.
    pub(crate) sub_clock_off: Option<SimOff>,
    /// `+profiling`'s clock plan; `None` for a model translated without it.
    pub(crate) prof: Option<Arc<ProfPlan>>,
}

/// One base clock's `SimData` slots and its parameter-dependent init expressions
/// (see [`FnCtx::emit_init_synchronous`]).
pub(crate) struct ClockInit {
    pub(crate) off: SimOff,
    /// `RATIONAL_CLOCK`'s `resolution`; `None` is C's default of 1.
    pub(crate) resolution: Option<metamodelica::Ref<DAE::Exp>>,
    /// `EVENT_CLOCK`'s `startInterval`, C's initial `stats.previousInterval`.
    pub(crate) start_interval: Option<metamodelica::Ref<DAE::Exp>>,
    pub(crate) sub_offs: Vec<SimOff>,
}

/// What one base clock's arm of `functionUpdateSynchronous` recomputes.
pub(crate) enum ClockUpdate {
    /// `RATIONAL_CLOCK`: `intervalCounter`, and `interval` from it.
    Rational(metamodelica::Ref<DAE::Exp>),
    /// `REAL_CLOCK`: `interval` directly.
    Real(metamodelica::Ref<DAE::Exp>),
    /// `INFERRED_CLOCK`, defaulted to `Clock(1, 1)`.
    Inferred,
    /// An event or solver clock has no interval to recompute.
    Nothing,
}

/// One nonlinear system's `rt_solve_nls` wiring: `k` is the job ordinal (its
/// `residual`/`load` functions occupy shared-table slots `nls_base + 4k` and
/// `nls_base + 4k + 1`), `n` is the number of iteration unknowns, `hist_off` is
/// this system's byte offset into the extrapolation-history block (allocated at
/// `NLS_HIST_GLOBAL` by the module's `start`).
#[derive(Clone, Copy)]
pub(crate) struct NlsJob {
    pub(crate) k: u32,
    pub(crate) n: u32,
    /// C's `NONLINEAR_SYSTEM_DATA::equationIndex`: the number its messages quote.
    pub(crate) eq_index: u32,
    pub(crate) hist_off: SimOff,
    /// Byte offset of this system's `n` nominal magnitudes, followed by their `n`
    /// signs, into the nominal block (`NLS_NOMINAL_GLOBAL`); its `min`/`max` pairs
    /// start at the same offset into the bounds block.
    pub(crate) nominal_off: SimOff,
    /// The system has a symbolic Jacobian: shared-table slot `4k+2` holds an
    /// `nls_jac` callback and `rt_solve_nls` uses `hybrj`.
    pub(crate) has_jac: bool,
    /// C's `NONLINEAR_SYSTEM_DATA::mixedSystem`: the residual branches on discretes.
    pub(crate) mixed: bool,
    /// Nonzero count of the Jacobian's CSC pattern, 0 where there is none.
    pub(crate) nnz: u32,
    /// Byte offset of this system's `colptr`/`rowidx` pattern into the pattern
    /// block (`NLS_PAT_GLOBAL`); only meaningful when `nnz != 0`.
    pub(crate) pat_off: u32,
    /// C's per-system default `nlsMethod` by the density/size rule: `NLS_KINSOL`
    /// (sparse) rather than the dense `NLS_MIXED` ladder. `-nls=` overrides it, and
    /// it also picks the format `nls_jac` writes (CSC vs dense `n×n`).
    pub(crate) sparse_default: bool,
    /// C's `NONLINEAR_SYSTEM_DATA::homotopySupport`.
    pub(crate) homotopy_support: bool,
    /// Dynamic tearing: this is the *casual* tearing set, so shared-table slot
    /// `4k+3` holds the strict set's `solve(sim_data) -> solved` function — C's
    /// `strictTearingFunctionCall`, which `solveNLS` falls back to.
    pub(crate) casual: bool,
    /// A system with runtime-sized unknowns: the size-table entry of `n`, and its
    /// history, nominal and bounds blocks in `SimData` (`hist_off`, `nominal_off`,
    /// `bounds_off`, tagged offsets) rather than in the module's blocks.
    pub(crate) dyn_n: Option<u32>,
    pub(crate) bounds_off: SimOff,
    pub(crate) dyn_pat: Option<DynPattern>,
}

/// The sparsity of a system with runtime-sized unknowns, which the runtime
/// expands before the first solve (`rt_nls_sym_pattern`).
#[derive(Clone, Copy)]
pub(crate) struct DynPattern {
    /// `built: u32 | colptr address: u32 | nnz: u32 | colours: u32 | params: [i64]`
    /// in `SimData`.
    pub(crate) slot: SimOff,
    /// The encoded `SymPattern` in the pattern block.
    pub(crate) sym_off: u32,
    pub(crate) sym_len: u32,
    /// How many size parameters its sizes refer to.
    pub(crate) n_params: u32,
}

/// Per-system solver state for `n` unknowns: the address of the stored solutions
/// and flags, C's `lastTimeSolved`, the residual scaling carried between calls,
/// C's `nlsxExtrapolation`, and C's `latestTimeSolved` + `latestSolution`. Matches
/// `rt_solve_nls`'s layout.
pub(crate) fn nls_hist_bytes(n: u32) -> u32 {
    24 + 24 * n
}

/// Model global holding the base address of the NLS extrapolation-history block
/// (`rt_alloc`ated once by `start`; zeroed, so every system's count starts 0).
pub(crate) const NLS_HIST_GLOBAL: u32 = 1;

/// Model global holding the base address of the NLS nominal block (`n` `f64`
/// per system, filled with codegen-time constants by `start`).
pub(crate) const NLS_NOMINAL_GLOBAL: u32 = 2;

/// Model global holding the base address of the sparse-NLS pattern block
/// (`colptr[n+1]` then `rowidx[nnz]`, `i32`, per sparsely-solved system).
pub(crate) const NLS_PAT_GLOBAL: u32 = 3;

/// Model global holding the base address of the NLS bounds block: the `min`/`max`
/// pair per iteration variable, which the solver constrains its restarts to.
pub(crate) const NLS_BOUNDS_GLOBAL: u32 = 4;

/// A variable attribute the solvers read back at run time.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Attr {
    Nominal,
    Min,
    Max,
    /// `start`, which the optimizer reads for the input variables (C's `u0`).
    Start,
}

/// Byte offsets of one iteration variable in the nonlinear-system blocks: its
/// `min`/`max` pair in the bounds block, its nominal's magnitude and sign in the
/// nominal block.
#[derive(Clone, Copy)]
pub(crate) struct NlsSlot {
    pub(crate) bounds: u32,
    pub(crate) nominal: u32,
    pub(crate) sign: u32,
}

/// Where one variable's attribute lands: its [`NlsSlot`] in each nonlinear system
/// that iterates on it, and the `SimData` nominal slots the integrator scales by (a
/// state's, and in DAE mode an algebraic unknown's).
#[derive(Clone, Default)]
pub(crate) struct AttrTargets {
    pub(crate) nls: Vec<NlsSlot>,
    pub(crate) nom_offs: Vec<SimOff>,
    /// A state's `SimData` `max` slot, which the numeric linearization reads.
    pub(crate) max_offs: Vec<SimOff>,
    /// C's `realVarsData[i].attribute` (`Layout::real_nom_off` and the optimizer's
    /// arrays).
    pub(crate) raw_min_offs: Vec<SimOff>,
    pub(crate) raw_max_offs: Vec<SimOff>,
    pub(crate) raw_nom_offs: Vec<SimOff>,
    pub(crate) start_offs: Vec<SimOff>,
}

/// The [`AttrTargets`] of the variables an attribute equation assigns, the only
/// ones read.
pub(crate) struct AttrTargetMap(HashMap<String, AttrTargets>);

impl AttrTargetMap {
    pub(crate) fn new(keys: impl IntoIterator<Item = String>) -> Self {
        AttrTargetMap(keys.into_iter().map(|k| (k, AttrTargets::default())).collect())
    }

    pub(crate) fn of(&mut self, cr: &DAE::ComponentRef) -> Option<&mut AttrTargets> {
        if self.0.is_empty() {
            return None;
        }
        self.0.get_mut(&sim_cref_key(cr).ok()?)
    }

    pub(crate) fn of_key(&mut self, key: &str) -> Option<&mut AttrTargets> {
        self.0.get_mut(key)
    }

    pub(crate) fn get(&self, key: &str) -> Option<&AttrTargets> {
        self.0.get(key)
    }
}

/// The contiguous `SimData` slot range backing one scalarized array model
/// variable. The backend lays an array's scalar elements out consecutively in
/// row-major order; this records the start offset and shape so a whole-array
/// reference can be marshalled to/from a runtime array object with one bulk copy.
#[derive(Clone)]
pub(crate) struct ArrayGroup {
    /// Byte offset of element `[1,1,…]` (row-major first) within `SimData`.
    pub(crate) base_off: SimOff,
    /// Element value type (`F64` for Real, `I32` for Integer/Boolean).
    pub(crate) wty: WTy,
    /// The elements are heap handles (String), so a read borrows and must retain.
    pub(crate) heap: bool,
    /// Array dimension sizes (row-major, outermost first).
    pub(crate) dims: Vec<Sz>,
    /// Product of `dims` (number of scalar elements).
    pub(crate) total: Sz,
    /// The `dims.len() + 1` pieces an element key is spelled from, one subscript
    /// between each: `["module", ".x", ""]` -> `module[i].x[j]`.
    pub(crate) key_pieces: Vec<String>,
}

impl ArrayGroup {
    /// The cref key of element `idx` (1-based), as `sim_cref_key` spells it.
    pub(crate) fn elem_key(&self, idx: &[i32]) -> String {
        let mut s = String::new();
        for (k, piece) in self.key_pieces.iter().enumerate() {
            s.push_str(piece);
            if let Some(i) = idx.get(k) {
                s.push('[');
                s.push_str(&i.to_string());
                s.push(']');
            }
        }
        s
    }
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

/// A constant array's elements, row-major; it owns no `SimData` slots.
#[derive(Clone)]
pub(crate) struct ConstGroup {
    pub(crate) wty: WTy,
    pub(crate) dims: Vec<u32>,
    pub(crate) values: Vec<metamodelica::Ref<DAE::Exp>>,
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
        Some(
            self.0
                .first()?
                .as_ref()
                .map(|e| crate::CodegenWasmJit::index_exp(e, idx)),
        )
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
    /// Value type — `F64` for Real, `I32` for Integer/Boolean/String handle.
    pub(crate) wty: WTy,
    /// Alias negation: the cref is a negated alias of the variable at `off`, so
    /// a read negates and a write is rejected (aliases are never assigned).
    pub(crate) negate: Neg,
    /// The slot holds a reference-counted heap handle (a String). A read retains;
    /// an assignment releases the previous handle before storing the new (owned)
    /// one. Scalar Real/Integer/Boolean slots are not heap.
    pub(crate) heap: bool,
    /// The `pre()` slot when it is not the layout's mirror of `off` (a resizable
    /// model's); 0 otherwise.
    pub(crate) pre: SimOff,
}

impl<'a> FnCtx<'a> {
    /// The simulation context, present whenever a *simulation* equation function
    /// is being lowered (`new_sim`). Absent for ordinary Modelica-function
    /// lowering; reaching a sim-only path without it is an internal error, so it
    /// is surfaced as a `Result` rather than an `unwrap` that would trap the JIT.
    pub(crate) fn sim(&self) -> Result<&SimCtx> {
        self.sim
            .as_ref()
            .ok_or_else(|| "CodegenWasmJit: sim context missing (internal error)")
    }

    /// Emit `A[n,n] = 1` for each state set's identity selection (C's
    /// `initializeStateSetPivoting`): `offs` are the SimData byte offsets of the
    /// diagonal `$STATESET.A` integer slots. Run once before initialisation so the
    /// dynamic-state-selection `SES_LINEAR`/`SES_NONLINEAR` systems (`set.x = A·q`)
    /// are non-singular; without it `A` stays 0 and the selected-state rows vanish.
    pub(crate) fn emit_stateset_diag_init(&mut self, offs: &[u32]) -> Result<()> {
        for &off in offs {
            let rel = self.emit_sim_base(SimOff::from(off))?;
            self.emit(we::Instruction::I32Const(1));
            self.emit(we::Instruction::I32Store(mem_arg(rel, 2)));
        }
        Ok(())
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
            Op::Wasm(we::Instruction::Call(f)) if Some(*f) == set_dim_index() && self.set_dim_inline() => return,
            _ => {}
        }
        self.instrs.push(i);
    }

    /// `i32.const axis; <push size>; call rt_array_set_dim` as a store into the
    /// dim word, the array handle being below both on the stack.
    fn set_dim_inline(&mut self) -> bool {
        let n = self.instrs.len();
        let (Some(Op::Wasm(we::Instruction::I32Const(axis))), Some(Op::Wasm(size))) =
            (self.instrs.get(n.wrapping_sub(2)), self.instrs.get(n.wrapping_sub(1)))
        else {
            return false;
        };
        let simple = matches!(
            size,
            we::Instruction::LocalGet(_) | we::Instruction::I32Const(_) | we::Instruction::GlobalGet(_)
        );
        if !simple || *axis < 0 {
            return false;
        }
        let off = ARR_DIMS_OFF + *axis as u32 * 4;
        let size = self.instrs.pop().unwrap();
        self.instrs.pop();
        self.instrs.push(size);
        self.instrs.push(we::Instruction::I32Store(mem_arg(off, 2)).into());
        true
    }
    pub(crate) fn ctrl_depth(&self) -> u32 {
        self.ctrl_depth
    }

    pub(crate) fn emit_drop(&mut self) {
        self.emit(we::Instruction::Drop);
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
    pub(super) fn elem_ptr_temps(&mut self) -> (u32, u32) {
        match self.elem_ptr_tmp {
            Some(p) => p,
            None => {
                let p = (self.alloc_temp(WTy::I32), self.alloc_temp(WTy::I32));
                self.elem_ptr_tmp = Some(p);
                p
            }
        }
    }
    pub(super) fn rel_state_temps(&mut self) -> Result<[u32; 5]> {
        if let Some(p) = self.sim()?.rel_state_tmp {
            return Ok(p);
        }
        let p = [(); 5].map(|_| self.alloc_temp(WTy::I32));
        self.sim
            .as_mut()
            .ok_or("CodegenWasmJit: sim context missing (internal error)")?
            .rel_state_tmp = Some(p);
        Ok(p)
    }

    /// Build a context for lowering one *simulation* equation function (see
    /// `CodegenWasmJit`). The function takes the `SimData` base pointer as its
    /// single parameter (wasm local 0); all model variables resolve through
    /// `sim` rather than wasm locals. `by_name` resolves calls to model
    /// functions (Modelica functions used by the equations); `literals` is the
    /// module-wide String-literal pool.
    pub(crate) fn new_sim(sim: SimCtx, by_name: &'a HashMap<String, FnInfo>, literals: &'a mut Literals) -> Self {
        Self::new_sim_params(sim, by_name, literals, 1)
    }

    /// An equation function of a C model, `(DATA*, threadData_t*)`: `sim.c_data`
    /// is set, and `data_local` is a local no address is ever read from.
    pub(crate) fn new_native(sim: SimCtx, by_name: &'a HashMap<String, FnInfo>, literals: &'a mut Literals) -> Self {
        Self::new_native_params(sim, by_name, literals, 2)
    }

    /// [`Self::new_native`] with parameters after `DATA*` and `threadData_t*`.
    pub(crate) fn new_native_params(
        sim: SimCtx,
        by_name: &'a HashMap<String, FnInfo>,
        literals: &'a mut Literals,
        n_params: u32,
    ) -> Self {
        let mut ctx = Self::new_sim_params(sim, by_name, literals, n_params);
        let poison = ctx.alloc_temp(WTy::I32);
        if let Some(sim) = ctx.sim.as_mut() {
            sim.data_local = poison;
        }
        ctx
    }

    /// Like [`new_sim`] but for a sim helper taking extra pointer parameters after
    /// the `SimData` pointer (wasm locals `1..n_params`) — the `rt_solve_nls`
    /// `residual(sim_data, x, r)` / `load(sim_data, x)` callbacks.
    pub(crate) fn new_sim_params(
        sim: SimCtx,
        by_name: &'a HashMap<String, FnInfo>,
        literals: &'a mut Literals,
        n_params: u32,
    ) -> Self {
        FnCtx {
            locals: HashMap::default(),
            extra_locals: Vec::new(),
            n_params, // local 0 = SimData pointer
            outputs: Vec::new(),
            by_name,
            literals,
            instrs: Vec::new(),
            ctrl_depth: 0,
            loops: Vec::new(),
            borrowed_locals: Vec::new(),
            null_locals: Vec::new(),
            elem_ptr_tmp: None,
            src_loc: None,
            eq: 0,
            // The scratch locals belong to this function, whatever `sim` was cloned from.
            sim: Some(SimCtx {
                rel_state_tmp: None,
                c_bases: Vec::new(),
                ..sim
            }),
            assert_fn: None,
            dt_local_cons: false,
            dt_fallback: None,
            flat: HashMap::default(),
            flat_outs: Vec::new(),
            flat_results: false,
            size_locals: Default::default(),
            thread_data: 1,
            native_fn: None,
            c_slots: Vec::new(),
            c_return: None,
        }
    }

    /// Dynamic tearing: whether a violated local constraint must end the evaluation
    /// (the casual set's residual), and the block a failed casual solve escapes to.
    pub(crate) fn set_dt_local_cons(&mut self, on: bool) {
        self.dt_local_cons = on;
    }

    pub(crate) fn dt_local_cons(&self) -> bool {
        self.dt_local_cons
    }

    pub(crate) fn set_dt_fallback(&mut self, level: Option<u32>) {
        self.dt_fallback = level;
    }

    pub(crate) fn dt_fallback(&self) -> Option<u32> {
        self.dt_fallback
    }

    /// Whether the system being lowered is a casual tearing set (C's
    /// `strictTearingFunctionCall != NULL`).
    pub(crate) fn dt_casual(&self) -> bool {
        self.dt_fallback.is_some()
    }

    /// Open `if (stage & mask)` around the next equation, `stage` being the DAE-mode
    /// residual's second parameter; `sim_end_block` closes it.
    pub(crate) fn sim_stage_guard(&mut self, mask: u32) {
        self.emit(we::Instruction::LocalGet(1));
        self.emit(we::Instruction::I32Const(mask as i32));
        self.emit(we::Instruction::I32And);
        self.emit(we::Instruction::If(we::BlockType::Empty));
    }

    /// Open `if (mask[k])` on the byte array the second parameter points at;
    /// `sim_end_block` closes it.
    pub(crate) fn sim_mask_guard(&mut self, k: u32) {
        self.emit(we::Instruction::LocalGet(1));
        self.emit(we::Instruction::I32Load8U(mem_arg(k, 0)));
        self.emit(we::Instruction::If(we::BlockType::Empty));
    }

    /// Open `if (idx == v)` on the second parameter, where C dispatches with a
    /// `switch`; `sim_end_block` closes it.
    pub(crate) fn sim_index_guard(&mut self, v: u32) {
        self.emit(we::Instruction::LocalGet(1));
        self.emit(we::Instruction::I32Const(v as i32));
        self.emit(we::Instruction::I32Eq);
        self.emit(we::Instruction::If(we::BlockType::Empty));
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

    /// Point the clock builtins at sub-clock `off` (a `SimData` byte offset) while
    /// the partition it belongs to is lowered.
    pub(crate) fn set_sub_clock(&mut self, off: Option<SimOff>) {
        if let Some(s) = self.sim.as_mut() {
            s.sub_clock_off = off;
        }
    }

    /// Lower one equation `cref := rhs` into this context.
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

    /// Emit `savePreValues`: `pre := live` for each `(pre_off, live_off, bytes)`
    /// region (via `memory.copy` within `SimData`). Appended to the per-step
    /// function so a `when` edge test sees the previous step's values.
    pub(crate) fn sim_save_pre_values(&mut self, regions: &[(SimOff, SimOff, Sz)]) -> Result<()> {
        for (dst_off, src_off, bytes) in regions {
            if bytes.as_const() == Some(0) {
                continue;
            }
            self.emit_sim_addr(*dst_off)?;
            self.emit_sim_addr(*src_off)?;
            self.emit_size(bytes)?;
            self.emit(we::Instruction::MemoryCopy { src_mem: 0, dst_mem: 0 });
        }
        Ok(())
    }

    /// Emit `initSample`: for each sample `k`, evaluate its `start`/`interval`
    /// expressions (which may reference parameters, so this runs after
    /// `functionParameters`) and store them as f64 into the sample region at
    /// `sample_off + k*16` / `+ k*16 + 8`. The driver reads them back to schedule
    /// the time events. `samples[k] = (startExp, intervalExp)`.
    pub(crate) fn emit_init_sample(
        &mut self,
        samples: &[(metamodelica::Ref<DAE::Exp>, metamodelica::Ref<DAE::Exp>)],
        sample_off: SimOff,
    ) -> Result<()> {
        for (k, (start, interval)) in samples.iter().enumerate() {
            let base = sample_off + SimOff::from(k as u32 * 16);
            for (exp, off) in [(start, base), (interval, base + 8)] {
                let rel = self.emit_sim_base(off)?;
                let w = compile_exp(self, exp)?;
                coerce(self, w, WTy::F64);
                self.emit(we::Instruction::F64Store(mem_arg(rel, 3)));
            }
        }
        Ok(())
    }

    /// Emit `functionInitSynchronous`: C's `function_initSynchronous` minus the
    /// compile-time constants. Called after `functionParameters`, since
    /// `resolution` / `startInterval` may be parameter-dependent.
    pub(crate) fn emit_init_synchronous(&mut self, clocks: &[ClockInit]) -> Result<()> {
        for c in clocks {
            let rel = self.emit_sim_base(c.off + SimOff::from(clock_field::RESOLUTION))?;
            match &c.resolution {
                Some(e) => {
                    let w = compile_exp(self, e)?;
                    coerce(self, w, WTy::I32);
                }
                None => self.emit(we::Instruction::I32Const(1)),
            }
            self.emit(we::Instruction::I32Store(mem_arg(rel, 2)));
            // C's `(CLOCK_STATS){<startInterval>, 0, -1}`.
            let rel = self.emit_sim_base(c.off + SimOff::from(clock_field::PREV_INTERVAL))?;
            match &c.start_interval {
                Some(e) => {
                    let w = compile_exp(self, e)?;
                    coerce(self, w, WTy::F64);
                }
                None => self.emit(we::Instruction::F64Const(0.0.into())),
            }
            self.emit(we::Instruction::F64Store(mem_arg(rel, 3)));
            for (off, v) in [
                (c.off + SimOff::from(clock_field::INTERVAL), -1.0),
                (c.off + SimOff::from(clock_field::LAST_ACTIVATION), -1.0),
            ] {
                let rel = self.emit_sim_base(off)?;
                self.emit(we::Instruction::F64Const(v.into()));
                self.emit(we::Instruction::F64Store(mem_arg(rel, 3)));
            }
            for (off, v) in [
                (c.off + SimOff::from(clock_field::COUNT), 0),
                (c.off + SimOff::from(clock_field::INTERVAL_COUNTER), -1),
            ] {
                let rel = self.emit_sim_base(off)?;
                self.emit(we::Instruction::I32Const(v));
                self.emit(we::Instruction::I32Store(mem_arg(rel, 2)));
            }
            for &sub in &c.sub_offs {
                let rel = self.emit_sim_base(sub + SimOff::from(clock_field::SUB_PREV_INTERVAL))?;
                self.emit(we::Instruction::F64Const(0.0.into()));
                self.emit(we::Instruction::F64Store(mem_arg(rel, 3)));
                let rel = self.emit_sim_base(sub + SimOff::from(clock_field::SUB_LAST_ACTIVATION))?;
                self.emit(we::Instruction::F64Const((-1.0).into()));
                self.emit(we::Instruction::F64Store(mem_arg(rel, 3)));
                let rel = self.emit_sim_base(sub + SimOff::from(clock_field::SUB_COUNT))?;
                self.emit(we::Instruction::I32Const(0));
                self.emit(we::Instruction::I32Store(mem_arg(rel, 2)));
            }
        }
        Ok(())
    }

    /// One base clock's arm of `functionUpdateSynchronous` (C's `updatePartition`):
    /// re-evaluate the clock's interval, which may depend on a variable.
    pub(crate) fn emit_update_synchronous(&mut self, off: SimOff, update: &ClockUpdate) -> Result<()> {
        match update {
            ClockUpdate::Nothing => {}
            ClockUpdate::Rational(counter) => {
                let rel = self.emit_sim_base(off + SimOff::from(clock_field::INTERVAL_COUNTER))?;
                let w = compile_exp(self, counter)?;
                coerce(self, w, WTy::I32);
                self.emit(we::Instruction::I32Store(mem_arg(rel, 2)));
                let interval = self.emit_sim_base(off + SimOff::from(clock_field::INTERVAL))?;
                let rel = self.emit_sim_base(off + SimOff::from(clock_field::INTERVAL_COUNTER))?;
                self.emit(we::Instruction::I32Load(mem_arg(rel, 2)));
                self.emit(we::Instruction::F64ConvertI32S);
                let rel = self.emit_sim_base(off + SimOff::from(clock_field::RESOLUTION))?;
                self.emit(we::Instruction::I32Load(mem_arg(rel, 2)));
                self.emit(we::Instruction::F64ConvertI32S);
                self.emit(we::Instruction::F64Div);
                self.emit(we::Instruction::F64Store(mem_arg(interval, 3)));
            }
            ClockUpdate::Real(interval) => {
                let rel = self.emit_sim_base(off + SimOff::from(clock_field::INTERVAL))?;
                let w = compile_exp(self, interval)?;
                coerce(self, w, WTy::F64);
                self.emit(we::Instruction::F64Store(mem_arg(rel, 3)));
            }
            // C's `INFERRED_CLOCK` default `Clock(intervalCounter=1, resolution=1)`.
            ClockUpdate::Inferred => {
                let rel = self.emit_sim_base(off + SimOff::from(clock_field::INTERVAL_COUNTER))?;
                self.emit(we::Instruction::I32Const(1));
                self.emit(we::Instruction::I32Store(mem_arg(rel, 2)));
                let rel = self.emit_sim_base(off + SimOff::from(clock_field::INTERVAL))?;
                self.emit(we::Instruction::F64Const(1.0.into()));
                self.emit(we::Instruction::F64Store(mem_arg(rel, 3)));
            }
        }
        Ok(())
    }

    /// Emit `functionUpdateBoundVariableAttributes`: the constant `defaults`
    /// (ascending by offset), then the attribute equations, into the slots the
    /// solvers read (C's `updateBoundVariableAttributes` +
    /// `updateStaticDataOfNonlinearSystems`). Stops after the first equation that
    /// takes the body past `budget` instructions; returns how many it emitted.
    pub(crate) fn emit_update_bound_attrs(
        &mut self,
        defaults: &[(SimOff, ConstSlot)],
        dyn_defaults: &[(SimOff, Sz, ConstSlot, u32)],
        attrs: &[(Attr, metamodelica::Ref<DAE::Exp>, AttrTargets, SimOff, Option<SimSlot>)],
        masks: &[Option<u32>],
        budget: usize,
    ) -> Result<usize> {
        emit_const_slots(self, defaults)?;
        for (off, n, v, stride) in dyn_defaults {
            emit_fill_slots(self, *off, n, *v, *stride)?;
        }
        if attrs.is_empty() {
            return Ok(0);
        }
        let (raw, val) = (self.alloc_temp(WTy::F64), self.alloc_temp(WTy::F64));
        for (i, (attr, exp, targets, log_off, var)) in attrs.iter().enumerate() {
            let mask = masks.get(i).copied().flatten();
            if let Some(k) = mask {
                self.sim_mask_guard(k);
            }
            self.emit_bound_attr(*attr, exp, targets, *log_off, *var, raw, val)?;
            if mask.is_some() {
                self.sim_end_block();
            }
            if self.instr_len() >= budget {
                return Ok(i + 1);
            }
        }
        Ok(attrs.len())
    }

    #[allow(clippy::too_many_arguments)]
    fn emit_bound_attr(
        &mut self,
        attr: Attr,
        exp: &metamodelica::Ref<DAE::Exp>,
        targets: &AttrTargets,
        log_off: SimOff,
        var: Option<SimSlot>,
        raw: u32,
        val: u32,
    ) -> Result<()> {
        let w = compile_exp(self, exp)?;
        coerce(self, w, WTy::F64);
        self.emit(we::Instruction::LocalSet(raw));
        // C stores a nominal as `normalizeNominal` splits it: magnitude and sign.
        let stored = if matches!(attr, Attr::Nominal) {
            self.emit(we::Instruction::LocalGet(raw));
            self.emit(we::Instruction::F64Abs);
            self.emit(we::Instruction::LocalTee(val));
            self.emit(we::Instruction::F64Const(1.0f64.into()));
            self.emit(we::Instruction::LocalGet(val));
            self.emit(we::Instruction::F64Const(f64::MIN_POSITIVE.into()));
            self.emit(we::Instruction::F64Ge);
            self.emit(we::Instruction::LocalGet(val));
            self.emit(we::Instruction::F64Const(f64::INFINITY.into()));
            self.emit(we::Instruction::F64Lt);
            self.emit(we::Instruction::I32And);
            self.emit(we::Instruction::Select);
            self.emit(we::Instruction::LocalSet(val));
            val
        } else {
            raw
        };
        // C prints the value from inside this function; the driver reads it here.
        let rel = self.emit_sim_base(log_off)?;
        self.emit(we::Instruction::LocalGet(raw));
        self.emit(we::Instruction::F64Store(mem_arg(rel, 3)));
        if matches!(attr, Attr::Nominal) {
            for off in &targets.nom_offs {
                let rel = self.emit_sim_base(*off)?;
                self.emit(we::Instruction::LocalGet(stored));
                self.emit(we::Instruction::F64Store(mem_arg(rel, 3)));
            }
        }
        if matches!(attr, Attr::Max) {
            for off in &targets.max_offs {
                let rel = self.emit_sim_base(*off)?;
                self.emit(we::Instruction::LocalGet(raw));
                self.emit(we::Instruction::F64Store(mem_arg(rel, 3)));
            }
        }
        let raw_offs: &[SimOff] = match attr {
            Attr::Min => &targets.raw_min_offs,
            Attr::Max => &targets.raw_max_offs,
            Attr::Nominal => &targets.raw_nom_offs,
            Attr::Start => &targets.start_offs,
        };
        for off in raw_offs {
            let rel = self.emit_sim_base(*off)?;
            self.emit(we::Instruction::LocalGet(stored));
            self.emit(we::Instruction::F64Store(mem_arg(rel, 3)));
        }
        // C's `postExp`: `<var> = $START.<var>`, but not for a String, whose slot
        // holds a reference-counted handle.
        if let Some(slot) = var.filter(|s| s.negate == Neg::None && !s.heap) {
            let rel = self.emit_sim_base(slot.off)?;
            self.emit(we::Instruction::LocalGet(raw));
            match slot.wty {
                WTy::F64 => self.emit(we::Instruction::F64Store(mem_arg(rel, 3))),
                _ => {
                    self.emit(we::Instruction::I32TruncSatF64S);
                    self.emit(we::Instruction::I32Store(mem_arg(rel, 2)));
                }
            }
        }
        let (global, offset): (u32, fn(&NlsSlot) -> u32) = match attr {
            Attr::Nominal => (NLS_NOMINAL_GLOBAL, |s| s.nominal),
            Attr::Min => (NLS_BOUNDS_GLOBAL, |s| s.bounds),
            Attr::Max => (NLS_BOUNDS_GLOBAL, |s| s.bounds + 8),
            // Not a solver input; `targets.nls` is empty for a `start`.
            Attr::Start => return Ok(()),
        };
        for slot in &targets.nls {
            self.emit(we::Instruction::GlobalGet(global));
            self.emit(we::Instruction::LocalGet(stored));
            self.emit(we::Instruction::F64Store(mem_arg(offset(slot), 3)));
        }
        if matches!(attr, Attr::Nominal) && !targets.nls.is_empty() {
            self.emit(we::Instruction::F64Const((-1.0f64).into()));
            self.emit(we::Instruction::F64Const(1.0f64.into()));
            self.emit(we::Instruction::LocalGet(raw));
            self.emit(we::Instruction::F64Const(0.0f64.into()));
            self.emit(we::Instruction::F64Lt);
            self.emit(we::Instruction::Select);
            self.emit(we::Instruction::LocalSet(val));
            for slot in &targets.nls {
                self.emit(we::Instruction::GlobalGet(NLS_NOMINAL_GLOBAL));
                self.emit(we::Instruction::LocalGet(val));
                self.emit(we::Instruction::F64Store(mem_arg(slot.sign, 3)));
            }
        }
        Ok(())
    }

    /// Store each real variable's declared `start` value in its start attribute
    /// slot at `off`.
    pub(crate) fn emit_init_start_values(
        &mut self,
        starts: &[(f64, SimOff)],
        fills: &[(SimOff, Sz, f64)],
    ) -> Result<()> {
        let mut stores: Vec<(SimOff, ConstSlot)> = starts.iter().map(|&(v, off)| (off, ConstSlot::f64(v))).collect();
        stores.sort_by_key(|&(off, _)| off);
        emit_const_slots(self, &stores)?;
        for (off, n, v) in fills {
            emit_fill_slots(self, *off, n, ConstSlot::f64(*v), 8)?;
        }
        Ok(())
    }

    /// Emit `functionZeroCrossings`: store each crossing `k`'s g-value as f64 at
    /// `gout + k*8`, `gout` being the second parameter. A `Bool` crossing stores
    /// `expr ? 1 : -1`, as C's `gout[k] = (relation_) ? 1 : -1`.
    pub(crate) fn emit_zero_crossings(
        &mut self,
        crossings: &[crate::CodegenWasmJit::ZcInfo],
        gout_local: u32,
    ) -> Result<()> {
        use crate::CodegenWasmJit::ZcInfo;
        for (k, zc) in crossings.iter().enumerate() {
            self.emit(we::Instruction::LocalGet(gout_local));
            match zc {
                ZcInfo::Bool { expr } => {
                    // `select` picks `1.0` when the condition (top of stack) is
                    // nonzero, else `-1.0`; push both values first, condition last.
                    self.emit(we::Instruction::F64Const(1.0f64.into()));
                    self.emit(we::Instruction::F64Const((-1.0f64).into()));
                    let w = compile_exp(self, expr)?;
                    coerce(self, w, WTy::I32);
                    self.emit(we::Instruction::Select);
                }
                ZcInfo::Math { kind, ops, idx, .. } => {
                    // gout = (test(fresh arg) != test(held pre)) ? 1 : -1.
                    self.emit(we::Instruction::F64Const(1.0f64.into()));
                    self.emit(we::Instruction::F64Const((-1.0f64).into()));
                    emit_math_test_fresh(self, *kind, ops)?;
                    emit_math_test_pre(self, *kind, *idx)?;
                    self.emit(we::Instruction::F64Ne);
                    self.emit(we::Instruction::Select);
                }
            }
            self.emit(we::Instruction::F64Store(mem_arg(k as u32 * 8, 3)));
        }
        Ok(())
    }

    /// Emit `functionUpdateRelations`: store each relation's exact value into
    /// `relations[i]`, C's `function_updateRelations(data, 0)`. No hysteresis band
    /// and no held `relationsPre`, so the event handler can snapshot the result as
    /// the band direction. `None` entries keep their index without a store.
    pub(crate) fn emit_update_relations(
        &mut self,
        relations: &[Option<metamodelica::Ref<DAE::Exp>>],
        relations_off: SimOff,
    ) -> Result<()> {
        if relations.len() > self.sim()?.n_relations as usize {
            return Err("CodegenWasmJit: relations list longer than the relations[] region");
        }
        for (i, rel) in relations.iter().enumerate() {
            let Some(rel) = rel else { continue };
            let DAE::Exp::RELATION {
                exp1,
                operator,
                exp2,
                index,
                optionExpisASUB,
            } = &**rel
            else {
                return Err("CodegenWasmJit: non-relation in the relations list");
            };
            let timed = time_event_relation(exp1, operator, exp2, *index, optionExpisASUB);
            let (exp1, operator, exp2) = match &timed {
                Some((a, o, b)) => (a, o, b),
                None => (exp1, operator, exp2),
            };
            let rel = self.emit_sim_base(relations_off + SimOff::from(i as u32 * 4))?;
            let w = compile_relation_fresh(self, exp1, operator, exp2)?;
            coerce(self, w, WTy::I32);
            self.emit(we::Instruction::I32Store(mem_arg(rel, 2)));
        }
        Ok(())
    }

    /// Emit `functionNextTimeEvent`: replace the time in `SimData` by the earliest
    /// later `trigger` (C's `nextafter(trigger, DBL_MAX)` when flagged), or
    /// `f64::MAX`.
    pub(crate) fn emit_next_time_event(&mut self, triggers: &[(metamodelica::Ref<DAE::Exp>, bool)]) -> Result<()> {
        use we::Instruction as I;
        let now = self.alloc_temp(WTy::F64);
        let next = self.alloc_temp(WTy::F64);
        let te = self.alloc_temp(WTy::F64);
        emit_sim_time(self)?;
        self.emit(I::LocalSet(now));
        self.emit(I::F64Const(f64::MAX.into()));
        self.emit(I::LocalSet(next));
        for (e, after) in triggers {
            let w = compile_exp(self, e)?;
            coerce(self, w, WTy::F64);
            self.emit(I::LocalSet(te));
            if *after {
                self.emit(I::F64Const(f64::from_bits(1).into()));
                self.emit(I::LocalGet(te));
                self.emit(I::I64ReinterpretF64);
                self.emit(I::I64Const(1));
                self.emit(I::I64Const(-1));
                self.emit(I::LocalGet(te));
                self.emit(I::F64Const(0.0.into()));
                self.emit(I::F64Gt);
                self.emit(I::Select);
                self.emit(I::I64Add);
                self.emit(I::F64ReinterpretI64);
                self.emit(I::LocalGet(te));
                self.emit(I::F64Const(0.0.into()));
                self.emit(I::F64Eq);
                self.emit(I::Select);
                self.emit(I::LocalSet(te));
            }
            self.emit(I::LocalGet(te));
            self.emit(I::LocalGet(now));
            self.emit(I::F64Gt);
            self.emit(I::LocalGet(te));
            self.emit(I::LocalGet(next));
            self.emit(I::F64Lt);
            self.emit(I::I32And);
            self.emit(I::If(we::BlockType::Empty));
            self.emit(I::LocalGet(te));
            self.emit(I::LocalSet(next));
            self.emit(I::End);
        }
        let rel = self.emit_sim_base(0)?;
        self.emit(I::LocalGet(next));
        self.emit(I::F64Store(mem_arg(rel, 3)));
        Ok(())
    }

    /// Emit `functionStoreDelayed`: `rt_delay_store(idx, time, e, d, dmax)` per
    /// `delay(...)` expression (C's `function_storeDelayed`).
    pub(crate) fn emit_store_delayed(
        &mut self,
        delayed: &[(
            i32,
            metamodelica::Ref<DAE::Exp>,
            metamodelica::Ref<DAE::Exp>,
            metamodelica::Ref<DAE::Exp>,
        )],
    ) -> Result<()> {
        for (idx, e, d, dmax) in delayed {
            if self.c_mode() {
                self.eq = *idx;
                self.emit(we::Instruction::LocalGet(0));
                self.emit_thread_data();
                self.emit(we::Instruction::I32Const(*idx));
            } else {
                self.emit(we::Instruction::I32Const(*idx));
                emit_sim_time(self)?;
            }
            for exp in [e, d, dmax] {
                let w = compile_exp(self, exp)?;
                coerce(self, w, WTy::F64);
            }
            if self.c_mode() {
                const P: VTy = VTy::Ptr;
                self.emit(Op::CCall(Arc::new(CFn::runtime(
                    "storeDelayedExpression",
                    &[P, P, VTy::I32, VTy::F64, VTy::F64, VTy::F64],
                    None,
                ))));
            } else {
                self.emit(we::Instruction::Call(rt_index("rt_delay_store")?));
            }
        }
        Ok(())
    }

    /// Emit `functionStoreSpatialDistribution`: `rt_spatial_store(idx, time, in0,
    /// in1, x, positiveVelocity, mode)` per `spatialDistribution(...)` operator (C's
    /// `function_storeSpatialDistribution`).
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
            if self.c_mode() {
                self.eq = sd.index;
                self.emit(we::Instruction::LocalGet(0));
                self.emit_thread_data();
                self.emit(we::Instruction::I32Const(sd.index));
            } else {
                self.emit(we::Instruction::I32Const(sd.index));
                emit_sim_time(self)?;
            }
            for exp in [&sd.in0, &sd.in1, &sd.pos] {
                let w = compile_exp(self, exp)?;
                coerce(self, w, WTy::F64);
            }
            let w = compile_exp(self, &sd.dir)?;
            coerce(self, w, WTy::I32);
            if self.c_mode() {
                const P: VTy = VTy::Ptr;
                self.emit(Op::CCall(Arc::new(CFn::runtime(
                    "storeSpatialDistribution",
                    &[P, P, VTy::I32, VTy::F64, VTy::F64, VTy::F64, VTy::I32],
                    None,
                ))));
                self.emit_error_check();
            } else {
                let mode = self.sim()?.rel_fresh_off;
                let rel = self.emit_sim_base(mode)?;
                self.emit(we::Instruction::I32Load(mem_arg(rel, 2)));
                self.emit(we::Instruction::Call(rt_index("rt_spatial_store")?));
            }
            if sd.condition.is_some() {
                self.emit(we::Instruction::End);
            }
        }
        Ok(())
    }

    /// Emit `functionInitSpatialDistribution`: allocate the operators for this run
    /// and fill each from its `initialPoints`/`initialValues` parameter arrays (C's
    /// `allocSpatialDistribution` + `function_initSpatialDistribution`).
    pub(crate) fn emit_init_spatial(&mut self, n_spatial: u32, spatial: &[SimCode::SpatialDistribution]) -> Result<()> {
        if self.c_mode() {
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
        self.emit(we::Instruction::I32Const(n_spatial as i32));
        self.emit(we::Instruction::Call(rt_index("rt_spatial_init")?));
        for sd in spatial {
            // The two array handles are owned here and only borrowed by the runtime,
            // so they go through temps and are released after the call.
            let mut temps = Vec::new();
            for exp in [&sd.initPnts, &sd.initVals] {
                let w = compile_exp(self, exp)?;
                if w != WTy::I32 {
                    return Err("CodegenWasmJit: spatialDistribution initialPoints/initialValues is not an array");
                }
                let t = self.alloc_temp(WTy::I32);
                self.emit(we::Instruction::LocalSet(t));
                temps.push(t);
            }
            self.emit(we::Instruction::I32Const(sd.index));
            for t in &temps {
                self.emit(we::Instruction::LocalGet(*t));
            }
            self.emit(we::Instruction::Call(rt_index("rt_spatial_init_profile")?));
            for t in &temps {
                release_temp_array(self, *t)?;
            }
        }
        Ok(())
    }

    /// Clear the rejected-residual index, so a re-run never reports a stale verdict.
    pub(crate) fn emit_removed_init_reset(&mut self, idx_off: SimOff) -> Result<()> {
        let rel = self.emit_sim_base(idx_off)?;
        self.emit(we::Instruction::I32Const(0));
        self.emit(we::Instruction::I32Store(mem_arg(rel, 2)));
        Ok(())
    }

    /// C's `functionRemovedInitialEquationsBody`: missing zero by more than `1e-5`
    /// leaves the residual and its 1-based index behind for the driver and ends the
    /// function, as C's `return 1` does.
    pub(crate) fn emit_removed_init_residual(
        &mut self,
        index: u32,
        exp: &DAE::Exp,
        res_off: SimOff,
        idx_off: SimOff,
    ) -> Result<()> {
        use we::Instruction as I;
        let res = self.alloc_temp(WTy::F64);
        let w = compile_exp(self, exp)?;
        coerce(self, w, WTy::F64);
        self.emit(I::LocalTee(res));
        self.emit(I::F64Abs);
        self.emit(I::F64Const(1e-5f64.into()));
        self.emit(I::F64Gt);
        self.emit(I::If(we::BlockType::Empty));
        let rel = self.emit_sim_base(res_off)?;
        self.emit(I::LocalGet(res));
        self.emit(I::F64Store(mem_arg(rel, 3)));
        let rel = self.emit_sim_base(idx_off)?;
        self.emit(I::I32Const(index as i32 + 1));
        self.emit(I::I32Store(mem_arg(rel, 2)));
        self.emit(I::Return);
        self.emit(I::End);
        Ok(())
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
            for (i, c) in conds.iter().enumerate() {
                if compile_sim_cref_read(self, c)?.is_none() {
                    return Err("CodegenWasmJit: when-condition is not a model variable");
                }
                let pre = pre_cref(c);
                compile_sim_cref_read(self, &pre)?;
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
                other => return Err("CodegenWasmJit: elseWhen is not a SES_WHEN"),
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
                use openmodelica_frontend_base::ComponentReference as CR;
                // crefTypeFull keeps the dimension of a slice, which C mode
                // assigns as an array.
                let ty = match self.c_mode() {
                    true => CR::crefTypeFull(stateVar),
                    false => CR::crefTypeConsiderSubs(stateVar),
                };
                let ty = ty
                    .ok()
                    .filter(|t| matches!(&**t, DAE::Type::T_ARRAY { .. }))
                    .unwrap_or_else(crate::CodegenWasmJit::t_real);
                let lhs = DAE::Exp::CREF {
                    componentRef: stateVar.clone(),
                    ty,
                };
                compile_assign(self, &lhs, value)?;
                emit_reinit_note(self, stateVar)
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

    /// Finish a hand-assembled (simulation) function body: append the final
    /// `end`, and return its extra-local declarations and instruction stream
    /// ready for `we::Function::new`. The caller has already emitted any
    /// `return`/fall-through value handling appropriate for the function.
    pub(crate) fn finish_sim(mut self) -> (Vec<we::ValType>, Vec<we::Instruction<'static>>) {
        self.emit(we::Instruction::End);
        let prologue = self.size_prologue();
        if !prologue.is_empty() {
            self.instrs.splice(0..0, prologue.into_iter().map(Op::from));
        }
        (
            self.extra_locals.into_iter().map(VTy::val).collect(),
            self.instrs.into_iter().map(Op::wasm).collect(),
        )
    }

    /// [`Self::finish_sim`] for a function over a C `DATA`, as `Op`s.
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

    /// The body as emitted, without [`Self::finish_sim`]'s `end` and size prologue.
    pub(super) fn into_function(self) -> we::Function {
        let mut func = we::Function::new(self.extra_locals.into_iter().map(|t| (1u32, t.val())));
        for op in self.instrs {
            func.instruction(&op.wasm());
        }
        func
    }
}

fn set_dim_index() -> Option<u32> {
    static INDEX: std::sync::OnceLock<Option<u32>> = std::sync::OnceLock::new();
    *INDEX.get_or_init(|| rt_index("rt_array_set_dim").ok())
}

/// Functions split out of an equation body, called through a module table of
/// their own, so a large system's equations neither exceed wasmtime's function
/// body limit nor get compiled once per entry point evaluating them.
struct Outlined {
    types: [u32; 2],
    table: u32,
    fns: Vec<(we::Function, u32)>,
    by_body: HashMap<Vec<u8>, u32>,
}

thread_local! {
    static OUTLINED: std::cell::RefCell<Option<Outlined>> = const { std::cell::RefCell::new(None) };
}

/// Collects outlined functions for table `table` while alive; `types` are the
/// `(SimData*) -> ()` and `(SimData*, i32) -> ()` type indices.
pub(crate) struct OutlineScope;

impl OutlineScope {
    pub(crate) fn begin(types: [u32; 2], table: u32) -> OutlineScope {
        OUTLINED.with(|o| {
            *o.borrow_mut() = Some(Outlined {
                types,
                table,
                fns: Vec::new(),
                by_body: HashMap::default(),
            })
        });
        OutlineScope
    }

    /// The outlined functions and their types, in table slot order; lowering after
    /// this inlines again.
    pub(crate) fn finish(&self) -> Vec<(we::Function, u32)> {
        OUTLINED.with(|o| o.borrow_mut().take().map(|o| o.fns).unwrap_or_default())
    }
}

impl Drop for OutlineScope {
    fn drop(&mut self) {
        OUTLINED.with(|o| *o.borrow_mut() = None);
    }
}

fn outlining() -> bool {
    OUTLINED.with(|o| o.borrow().is_some())
}

const OUTLINE_BUDGET: usize = 4096;

pub(crate) const OUTLINE_MIN_UNITS: usize = 64;

impl FnCtx<'_> {
    /// Lower `n` units (`lower(sub, i)`) into outlined functions and call them from
    /// here, passing local `arg` on as the outlined function's local 1. `false` when
    /// no module is collecting, leaving the caller to lower them inline.
    pub(crate) fn emit_outlined(
        &mut self,
        n: usize,
        arg: Option<u32>,
        mut lower: impl FnMut(&mut FnCtx, usize) -> Result<()>,
    ) -> Result<bool> {
        if !outlining() {
            return Ok(false);
        }
        let data = self.sim()?.data_local;
        let mut sim = self.sim()?.clone();
        sim.data_local = 0;
        let mut i = 0;
        while i < n {
            let n_params = 1 + arg.is_some() as u32;
            let mut sub = FnCtx::new_sim_params(sim.clone(), self.by_name, &mut *self.literals, n_params);
            while i < n {
                lower(&mut sub, i)?;
                i += 1;
                if sub.instr_len() >= OUTLINE_BUDGET {
                    break;
                }
            }
            let (locals, instrs) = sub.finish_sim();
            let mut f = we::Function::new(locals.into_iter().map(|t| (1u32, t)));
            for ins in &instrs {
                f.instruction(ins);
            }
            let (slot, ty, table) =
                outline_fn(f, arg.is_some()).ok_or("CodegenWasmJit: outlined function outside a module")?;
            self.emit(we::Instruction::LocalGet(data));
            if let Some(arg) = arg {
                self.emit(we::Instruction::LocalGet(arg));
            }
            self.emit(we::Instruction::I32Const(slot as i32));
            self.emit(we::Instruction::CallIndirect {
                type_index: ty,
                table_index: table,
            });
        }
        Ok(true)
    }
}

/// `f`'s slot, type and table, reusing an identical body's slot; `None` when no
/// module is collecting.
fn outline_fn(f: we::Function, with_arg: bool) -> Option<(u32, u32, u32)> {
    use wasm_encoder::Encode;
    OUTLINED.with(|o| {
        let mut o = o.borrow_mut();
        let o = o.as_mut()?;
        let ty = o.types[with_arg as usize];
        let mut body = ty.to_le_bytes().to_vec();
        f.encode(&mut body);
        if let Some(&slot) = o.by_body.get(&body) {
            return Some((slot, ty, o.table));
        }
        let slot = o.fns.len() as u32;
        o.fns.push((f, ty));
        o.by_body.insert(body, slot);
        Some((slot, ty, o.table))
    })
}
