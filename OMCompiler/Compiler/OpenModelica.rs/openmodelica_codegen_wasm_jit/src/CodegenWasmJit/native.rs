//! Native code for the equations of a C or C+Rust model: each equation this can
//! lower becomes `<prefix>_eqFunction_<index>` in an object file
//! `<prefix>_native<k>.o`, and the C templates declare those functions instead
//! of defining them. Where the templates call such equations one after the other,
//! they call one function `<prefix>_eqRun_<n>` instead, which [`finish`] writes
//! to `<prefix>_native_run<k>.o`: the C compiler inlines its equation functions
//! into their callers, and this stands in for that.

use super::*;
use crate::CodegenWasmJitFunctions::c_data::{CData, ERROR_STATE, abi};
use crate::CodegenWasmJitFunctions::{CFn, Op, VTy, mem_arg};

/// An offset no region holds, for what a C model keeps elsewhere.
const NOT_C_DATA: SimOff = (1 << 31) - 8;

/// The equations compiled, and the object files `<fileNamePrefix>_native<k>.o`
/// that hold them.
pub(super) fn compile(sim_code: &SimCode::SimCode, prefix: &str) -> Result<(Vec<i32>, Vec<String>)> {
    STATE.with(|s| s.borrow_mut().take());
    crate::CodegenWasmJitFunctions::set_record_decls(&sim_code.recordDecls)?;
    let mi = &sim_code.modelInfo;
    if has_symbolic_dims(&mi.vars) {
        return Err("CodegenNative: resizable arrays are not lowered");
    }
    let profiling = openmodelica_util::Flags::getConfigString(openmodelica_util::Flags::PROFILING_LEVEL.clone())?;
    if profiling.as_str() != "none" {
        return Err("CodegenNative: profiling is not lowered");
    }
    let (vars, array_runs, dyn_vars) = scalarize_sim_vars(&mi.vars, None)?;
    let _array_dims = ArrayDimsScope::new(&array_runs);
    let counts = openmodelica_sim_meta::LayoutCounts {
        n_states: count(&vars.stateVars) as u32,
        n_real_alg: real_alg_vars(&vars).len() as u32,
        n_real_param: count(&vars.paramVars) as u32,
        n_int_alg: count(&vars.intAlgVars) as u32,
        n_int_param: count(&vars.intParamVars) as u32,
        n_bool_alg: count(&vars.boolAlgVars) as u32,
        n_bool_param: count(&vars.boolParamVars) as u32,
        n_str_alg: count(&vars.stringAlgVars) as u32,
        n_str_param: count(&vars.stringParamVars) as u32,
        n_eobj: count(&vars.extObjVars) as u32,
        ..Default::default()
    };
    let flags = openmodelica_sim_meta::LayoutFlags::default();
    let lz = openmodelica_sim_meta::Layout::<Sz>::build(resizable_counts(&counts, &dyn_vars), flags);
    let l32 = openmodelica_sim_meta::Layout::<u32>::build(counts.clone(), flags);
    let layout = l32.try_map(|v| Ok::<_, &str>(SimOff::from(*v)), |v| Ok(SimOff::from(*v)))?;
    let (var_map, _, _) = build_var_map(&vars, &array_runs, &layout, &lz, &dyn_vars)?;
    check_positions(&vars, &var_map, &l32)?;

    let mut c_data = CData::new(&l32, &counts);
    c_data.functions = lst(&mi.functions)
        .filter_map(|f| crate::CodegenWasmJitFunctions::c_runtime::c_function(f))
        .collect();
    let sim = SimCtx {
        c_data: Some(Arc::new(c_data)),
        terminate_off: NOT_C_DATA,
        terminal_off: NOT_C_DATA,
        term_info_off: NOT_C_DATA,
        nls_fail_off: NOT_C_DATA,
        n_samples: 0,
        sample_active_off: NOT_C_DATA,
        relations_off: NOT_C_DATA,
        rel_fresh_off: NOT_C_DATA,
        stored_rel_off: NOT_C_DATA,
        relations_pre_off: NOT_C_DATA,
        rel_settled_off: NOT_C_DATA,
        rel_outside_off: NOT_C_DATA,
        mark_rel_outside_off: NOT_C_DATA,
        n_relations: mi.varInfo.numRelations.max(0) as u32,
        mathevents_off: NOT_C_DATA,
        n_mathevents: 0,
        lambda_off: NOT_C_DATA,
        skip_start_off: NOT_C_DATA,
        old_real: None,
        zctol_off: NOT_C_DATA,
        zc_pre_off: NOT_C_DATA,
        clock_fire_off: NOT_C_DATA,
        prof: None,
        checked_divisors: checked_divisors(sim_code)?,
        ..sim_ctx(&var_map)
    };

    let mut state = State {
        prefix: prefix.to_string(),
        file_prefix: sim_code.fileNamePrefix.to_string(),
        sim,
        array_runs,
        eqs: HashMap::default(),
        threads: openmodelica_util::Config::noProc()?.max(1) as usize,
    };
    // The lists the C templates emit with `contextSimulationDiscrete`. The start
    // value equations are `contextOther`, which has other relations and divisions.
    let lists = [
        &sim_code.allEquations,
        &sim_code.initialEquations,
        &sim_code.initialEquations_lambda0,
        &sim_code.removedInitialEquations,
        &sim_code.parameterEquations,
        &sim_code.removedEquations,
        &sim_code.algorithmAndEquationAsserts,
    ];
    let mut candidates = Vec::new();
    for eq in lists.into_iter().flat_map(lst) {
        with_nested(eq, &mut candidates);
    }
    let by_name: HashMap<String, FnInfo> = HashMap::default();
    let mut literals = Literals::default();
    let mut seen: HashSet<i32> = HashSet::default();
    let mut declined: Declined = Default::default();
    let mut lowered: HashMap<i32, metamodelica::Ref<SimCode::SimEqSystem>> = HashMap::default();
    let start = std::time::Instant::now();
    let mut lowering = std::time::Duration::ZERO;
    // The lowering reads compiler state that belongs to this thread; only the
    // translation to machine code runs on the workers.
    let mut lower = |eq: &metamodelica::Ref<SimCode::SimEqSystem>| -> Option<Job> {
        let index = match &**eq {
            SimCode::SimEqSystem::SES_SIMPLE_ASSIGN { index, .. } => *index,
            // Other statements wait for the event and start-value rules of an
            // algorithm section.
            SimCode::SimEqSystem::SES_ALGORITHM { index, statements, .. }
                if lst(statements).all(|s| matches!(&**s, DAE::Statement::STMT_ASSERT { .. })) =>
            {
                *index
            }
            _ => return None,
        };
        if !seen.insert(index) {
            return None;
        }
        let t = std::time::Instant::now();
        let mut ctx = FnCtx::new_native(state.sim.clone(), &by_name, &mut literals);
        let job = match lower_one(&mut ctx, eq, index) {
            Ok(()) => {
                let (locals, ops) = ctx.finish_native();
                lowered.insert(index, eq.clone());
                Some(Job {
                    name: format!("{prefix}_eqFunction_{index}"),
                    index: Some(index),
                    locals,
                    ops,
                })
            }
            Err(why) => {
                *declined.entry(why).or_default() += 1;
                None
            }
        };
        lowering += t.elapsed();
        job
    };
    let jobs = candidates.into_iter().filter_map(|eq| lower(eq)).map(Work::Function);
    let made = run_workers(prefix, &format!("{}_native", state.file_prefix), state.threads, jobs)?;
    for (why, n) in made.declined {
        *declined.entry(why).or_default() += n;
    }
    if std::env::var_os("OMC_NATIVE_STATS").is_some() {
        eprintln!(
            "CodegenNative: {prefix}: {} equations compiled, {} objects; {:.2} s wall on {} threads ({:.2} s lowering, {:.2} s compiling)",
            made.done.len(),
            made.objects.len(),
            start.elapsed().as_secs_f64(),
            state.threads,
            lowering.as_secs_f64(),
            made.busy.as_secs_f64(),
        );
        for (why, n) in &declined {
            eprintln!("CodegenNative:   {n} declined: {why}");
        }
    }
    let done: HashSet<i32> = made.done.iter().copied().collect();
    lowered.retain(|index, _| done.contains(index));
    state.eqs = lowered;
    STATE.with(|s| *s.borrow_mut() = Some(state));
    Ok((made.done, made.objects))
}

/// What [`finish`] needs of [`compile`]'s model.
struct State {
    prefix: String,
    file_prefix: String,
    sim: SimCtx,
    array_runs: ArrayRuns,
    /// The equations that are native code.
    eqs: HashMap<i32, metamodelica::Ref<SimCode::SimEqSystem>>,
    threads: usize,
}

thread_local! {
    static STATE: std::cell::RefCell<Option<State>> = const { std::cell::RefCell::new(None) };
}

/// One equation in an equation function: its body, then C's
/// `threadData->lastEquationSolved = index`.
fn lower_one(ctx: &mut FnCtx, eq: &metamodelica::Ref<SimCode::SimEqSystem>, index: i32) -> Result<()> {
    let nested: HashMap<i32, metamodelica::Ref<SimCode::SimEqSystem>> = HashMap::default();
    ctx.eq = index;
    lower_equation_inner(ctx, eq, &nested)?;
    ctx.emit(we::Instruction::LocalGet(1));
    ctx.emit(we::Instruction::I32Const(index));
    ctx.emit(we::Instruction::I32Store(mem_arg(
        core::mem::offset_of!(abi::threadData_t, lastEquationSolved) as u32,
        2,
    )));
    Ok(())
}

/// C's `if (OMC_ERROR_RAISED()) break;` after an equation of a run.
fn emit_error_return(ctx: &mut FnCtx) {
    ctx.emit(we::Instruction::LocalGet(1));
    ctx.emit(we::Instruction::I32Load(mem_arg(ERROR_STATE, 2)));
    ctx.emit(we::Instruction::Nop);
    ctx.emit(we::Instruction::If(we::BlockType::Empty));
    ctx.emit(we::Instruction::Return);
    ctx.emit(we::Instruction::End);
}

/// A call of a function `void callee(DATA*, threadData_t*)`, as the C templates
/// call an equation function.
fn emit_call(ctx: &mut FnCtx, callee: String) {
    ctx.emit(we::Instruction::LocalGet(0));
    ctx.emit(we::Instruction::LocalGet(1));
    ctx.emit(Op::CCall(Arc::new(CFn {
        name: callee.into(),
        params: (&[VTy::Ptr, VTy::Ptr][..]).into(),
        result: None,
    })));
    emit_error_return(ctx);
}

/// Equations in one function of a list whose code is fused, and calls in one
/// function of a list that calls its equation functions.
const FUSED_MAX: usize = 64;
const CALLS_MAX: usize = 256;

/// A function [`finish`] has to make.
enum Spec {
    /// The code of these equations, one after the other.
    Fused(String, Vec<i32>),
    /// Calls of these functions, one after the other.
    Calls(String, Vec<String>),
    Table(String, Vec<String>),
}

/// The object files of the functions the C templates asked for: the runs, and
/// the lists with their tables.
pub(super) fn finish(sim_code: &SimCode::SimCode, prefix: &str) -> Result<Vec<String>> {
    let Some(state) = STATE.with(|s| s.borrow_mut().take()).filter(|s| s.prefix == prefix) else {
        return Ok(Vec::new());
    };
    let eq_fn = |index: &i32| format!("{prefix}_eqFunction_{index}");
    let mut specs: Vec<Spec> = openmodelica_util::System::take_native_runs(prefix)
        .into_iter()
        .enumerate()
        .map(|(n, run)| Spec::Fused(format!("{prefix}_eqRun_{n}"), run))
        .collect();
    for (n, (eqs, fuse, table)) in openmodelica_util::System::take_native_lists(prefix)
        .into_iter()
        .enumerate()
    {
        let name = format!("{prefix}_eqList_{n}");
        let pieces: Vec<&[i32]> = eqs.chunks(if fuse { FUSED_MAX } else { CALLS_MAX }).collect();
        let piece_fn = |k: usize| match pieces.len() {
            1 => name.clone(),
            _ => format!("{name}_{k}"),
        };
        for (k, piece) in pieces.iter().enumerate() {
            specs.push(match fuse {
                true => Spec::Fused(piece_fn(k), piece.to_vec()),
                false => Spec::Calls(piece_fn(k), piece.iter().map(eq_fn).collect()),
            });
        }
        if pieces.len() > 1 {
            specs.push(Spec::Calls(name.clone(), (0..pieces.len()).map(piece_fn).collect()));
        }
        if table {
            specs.push(Spec::Table(format!("{name}_table"), eqs.iter().map(eq_fn).collect()));
        }
    }
    if specs.is_empty() {
        return Ok(Vec::new());
    }
    crate::CodegenWasmJitFunctions::set_record_decls(&sim_code.recordDecls)?;
    let _array_dims = ArrayDimsScope::new(&state.array_runs);
    let by_name: HashMap<String, FnInfo> = HashMap::default();
    let mut literals = Literals::default();
    let start = std::time::Instant::now();
    let n_specs = specs.len();
    let mut make = |spec: Spec| -> Work {
        let (name, body) = match spec {
            Spec::Table(name, functions) => return Work::Table(name, functions),
            Spec::Calls(name, callees) => {
                let mut ctx = FnCtx::new_native(state.sim.clone(), &by_name, &mut literals);
                for callee in callees {
                    emit_call(&mut ctx, callee);
                }
                (name, ctx.finish_native())
            }
            Spec::Fused(name, eqs) => {
                let fused = (|| {
                    let mut ctx = FnCtx::new_native(state.sim.clone(), &by_name, &mut literals);
                    for index in &eqs {
                        let eq = state
                            .eqs
                            .get(index)
                            .ok_or("CodegenNative: a run names an equation that is not native")?;
                        // An assertion keeps "reported once" in its equation function.
                        if !matches!(&**eq, SimCode::SimEqSystem::SES_SIMPLE_ASSIGN { .. }) {
                            emit_call(&mut ctx, eq_fn(index));
                            continue;
                        }
                        let from = ctx.instr_len();
                        lower_one(&mut ctx, eq, *index)?;
                        // Only a call into the runtime raises an error.
                        if ctx.calls_c_since(from) {
                            emit_error_return(&mut ctx);
                        }
                    }
                    Ok::<_, &'static str>(ctx.finish_native())
                })();
                // The templates call the function already: it must exist.
                let body = fused.unwrap_or_else(|_| {
                    let mut ctx = FnCtx::new_native(state.sim.clone(), &by_name, &mut literals);
                    for index in &eqs {
                        emit_call(&mut ctx, eq_fn(index));
                    }
                    ctx.finish_native()
                });
                (name, body)
            }
        };
        Work::Function(Job {
            name,
            index: None,
            locals: body.0,
            ops: body.1,
        })
    };
    let work = specs.into_iter().map(|s| make(s));
    let made = run_workers(
        prefix,
        &format!("{}_native_run", state.file_prefix),
        state.threads,
        work,
    )?;
    if made.declined.values().sum::<usize>() != 0 {
        return Err("CodegenNative: a run function did not compile (internal error)");
    }
    if std::env::var_os("OMC_NATIVE_STATS").is_some() {
        eprintln!(
            "CodegenNative: {prefix}: {n_specs} run and list functions compiled, {} objects; {:.2} s wall ({:.2} s compiling)",
            made.objects.len(),
            start.elapsed().as_secs_f64(),
            made.busy.as_secs_f64(),
        );
    }
    Ok(made.objects)
}

/// `eq` and the equations inside it that the C templates emit as equation
/// functions of their own, in the same context.
fn with_nested<'a>(
    eq: &'a metamodelica::Ref<SimCode::SimEqSystem>,
    out: &mut Vec<&'a metamodelica::Ref<SimCode::SimEqSystem>>,
) {
    use SimCode::SimEqSystem as E;
    out.push(eq);
    match &**eq {
        E::SES_NONLINEAR {
            nlSystem,
            alternativeTearing,
            ..
        } => {
            for inner in lst(&nlSystem.eqs).chain(alternativeTearing.iter().flat_map(|alt| lst(&alt.eqs))) {
                with_nested(inner, out);
            }
        }
        E::SES_MIXED { cont, discEqs, .. } => {
            with_nested(cont, out);
            for inner in lst(discEqs) {
                with_nested(inner, out);
            }
        }
        E::SES_IFEQUATION {
            ifbranches, elsebranch, ..
        } => {
            for inner in lst(ifbranches).flat_map(|(_, eqs)| lst(eqs)).chain(lst(elsebranch)) {
                with_nested(inner, out);
            }
        }
        _ => {}
    }
}

type Declined = std::collections::BTreeMap<&'static str, usize>;

/// Functions sent to a worker at a time.
const BATCH: usize = 64;

/// A lowered function `void name(DATA*, threadData_t*)`.
struct Job {
    name: String,
    /// The equation, for an equation function.
    index: Option<i32>,
    locals: Vec<VTy>,
    ops: Vec<Op>,
}

#[derive(Default)]
struct Compiled {
    /// The equations whose functions compiled.
    done: Vec<i32>,
    declined: Declined,
    /// Time spent in Cranelift and writing the objects.
    busy: std::time::Duration,
    objects: Vec<String>,
}

enum Work {
    Function(Job),
    /// The constant with this name: the addresses of these functions.
    Table(String, Vec<String>),
}

/// Compile `jobs` on `threads` threads, one object file `<file><k>.o` for each.
fn run_workers(prefix: &str, file: &str, threads: usize, jobs: impl Iterator<Item = Work>) -> Result<Compiled> {
    let results: Vec<Result<Compiled>> = if threads == 1 {
        let mut w = Worker::new(prefix, format!("{file}0.o"))?;
        jobs.for_each(|j| w.compile(j));
        vec![w.finish()]
    } else {
        std::thread::scope(|s| {
            let mut senders = Vec::new();
            let mut handles = Vec::new();
            for k in 0..threads {
                let (tx, rx) = std::sync::mpsc::sync_channel::<Vec<Work>>(2);
                senders.push(tx);
                handles.push(s.spawn(move || {
                    let mut w = Worker::new(prefix, format!("{file}{k}.o"))?;
                    for batch in rx {
                        batch.into_iter().for_each(|j| w.compile(j));
                    }
                    w.finish()
                }));
            }
            let mut batch = Vec::with_capacity(BATCH);
            let mut next = 0;
            let mut send = |batch: Vec<Work>| {
                // A worker that failed to start has dropped its receiver.
                let _ = senders[next % threads].send(batch);
                next += 1;
            };
            for job in jobs {
                batch.push(job);
                if batch.len() == BATCH {
                    send(core::mem::replace(&mut batch, Vec::with_capacity(BATCH)));
                }
            }
            if !batch.is_empty() {
                send(batch);
            }
            drop(senders);
            handles
                .into_iter()
                .map(|h| h.join().unwrap_or(Err("CodegenNative: a worker thread failed")))
                .collect()
        })
    };
    let mut all = Compiled::default();
    for r in results {
        let c = r?;
        all.done.extend(c.done);
        all.objects.extend(c.objects);
        all.busy += c.busy;
        for (why, n) in c.declined {
            *all.declined.entry(why).or_default() += n;
        }
    }
    Ok(all)
}

/// Translates functions into one object file.
struct Worker {
    module: clif::NativeModule,
    file: String,
    made: Compiled,
    defined: usize,
}

impl Worker {
    fn new(prefix: &str, file: String) -> Result<Self> {
        Ok(Worker {
            module: clif::NativeModule::new(prefix)?,
            file,
            made: Compiled::default(),
            defined: 0,
        })
    }

    fn compile(&mut self, work: Work) {
        let t = std::time::Instant::now();
        let (defined, index) = match &work {
            Work::Function(job) => (
                self.module
                    .define(&job.name, &[VTy::Ptr, VTy::Ptr], &job.locals, &job.ops),
                job.index,
            ),
            Work::Table(name, functions) => (self.module.define_table(name, functions), None),
        };
        match defined {
            Ok(()) => {
                self.defined += 1;
                self.made.done.extend(index);
            }
            Err(why) => *self.made.declined.entry(why).or_default() += 1,
        }
        self.made.busy += t.elapsed();
    }

    fn finish(mut self) -> Result<Compiled> {
        let t = std::time::Instant::now();
        if self.defined != 0 {
            std::fs::write(&self.file, self.module.finish()?)
                .map_err(|_| "CodegenNative: cannot write the object file")?;
            self.made.objects.push(self.file);
        }
        self.made.busy += t.elapsed();
        Ok(self.made)
    }
}

/// A C model indexes its arrays with `SimVar.index`: the layout must put every
/// variable at that position.
fn check_positions(vars: &SimCodeVar::SimVars, map: &SimVarMap, l: &openmodelica_sim_meta::Layout<u32>) -> Result<()> {
    for (list, base, stride) in [
        (&vars.stateVars, l.real_off, 8),
        (&vars.derivativeVars, l.real_off, 8),
        (&vars.algVars, l.real_off, 8),
        (&vars.discreteAlgVars, l.real_off, 8),
        (&vars.paramVars, l.rparam_off, 8),
        (&vars.intAlgVars, l.int_off, 4),
        (&vars.intParamVars, l.iparam_off, 4),
        (&vars.boolAlgVars, l.bool_off, 4),
        (&vars.boolParamVars, l.bparam_off, 4),
    ] {
        for sv in svs(list) {
            let slot = map.vars.get(&sim_cref_key(&sv.name)?);
            let index = u32::try_from(sv.index).map_err(|_| "CodegenNative: variable without an index")?;
            if slot.map(|s| s.off) != Some(SimOff::from(base + stride * index)) {
                return Err("CodegenNative: the layout and the C variable order differ");
            }
        }
    }
    Ok(())
}
