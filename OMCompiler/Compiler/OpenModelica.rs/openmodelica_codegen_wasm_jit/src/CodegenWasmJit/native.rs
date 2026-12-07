//! Native code for the equations of a C or C+Rust model: each equation this can
//! lower becomes `<prefix>_eqFunction_<index>` in an object file
//! `<prefix>_native<k>.o`, and the C templates declare those functions instead
//! of defining them.

use super::*;
use crate::CodegenWasmJitFunctions::c_data::{CData, abi};
use crate::CodegenWasmJitFunctions::{VTy, mem_arg};

/// An offset no region holds, for what a C model keeps elsewhere.
const NOT_C_DATA: SimOff = (1 << 31) - 8;

/// The equations compiled, and the object files `<fileNamePrefix>_native<k>.o`
/// that hold them.
pub(super) fn compile(sim_code: &SimCode::SimCode, prefix: &str) -> Result<(Vec<i32>, Vec<String>)> {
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
        ..sim_ctx(&var_map)
    };

    let by_name: HashMap<String, FnInfo> = HashMap::default();
    let eq_index: HashMap<i32, metamodelica::Ref<SimCode::SimEqSystem>> = HashMap::default();
    let mut literals = Literals::default();
    let last_eq = core::mem::offset_of!(abi::threadData_t, lastEquationSolved) as u32;
    let lists = [
        &sim_code.allEquations,
        &sim_code.initialEquations,
        &sim_code.initialEquations_lambda0,
        &sim_code.removedInitialEquations,
        &sim_code.parameterEquations,
        &sim_code.removedEquations,
        &sim_code.startValueEquations,
        &sim_code.algorithmAndEquationAsserts,
    ];
    let mut seen: HashSet<i32> = HashSet::default();
    let mut declined: Declined = Default::default();
    // The lowering reads compiler state that belongs to this thread; only the
    // translation to machine code runs on the workers.
    let mut lower = |eq: &metamodelica::Ref<SimCode::SimEqSystem>| -> Option<Job> {
        let index = match &**eq {
            SimCode::SimEqSystem::SES_SIMPLE_ASSIGN { index, .. } => index,
            // Other statements wait for the event and start-value rules of an
            // algorithm section.
            SimCode::SimEqSystem::SES_ALGORITHM { index, statements, .. }
                if lst(statements).all(|s| matches!(&**s, DAE::Statement::STMT_ASSERT { .. })) =>
            {
                index
            }
            _ => return None,
        };
        if !seen.insert(*index) {
            return None;
        }
        let mut ctx = FnCtx::new_native(sim.clone(), &by_name, &mut literals);
        ctx.eq = *index;
        match lower_equation_inner(&mut ctx, eq, &eq_index) {
            Ok(()) => {
                ctx.emit(we::Instruction::LocalGet(1));
                ctx.emit(we::Instruction::I32Const(*index));
                ctx.emit(we::Instruction::I32Store(mem_arg(last_eq, 2)));
                let (locals, ops) = ctx.finish_native();
                Some(Job {
                    index: *index,
                    locals,
                    ops,
                })
            }
            Err(why) => {
                *declined.entry(why).or_default() += 1;
                None
            }
        }
    };
    let jobs = lists.into_iter().flat_map(lst).filter_map(|eq| lower(eq));
    let threads = openmodelica_util::Config::noProc()?.max(1) as usize;
    let file_prefix = sim_code.fileNamePrefix.as_str();
    let results: Vec<Result<Compiled>> = if threads == 1 {
        let mut w = Worker::new(prefix, file_prefix, 0)?;
        jobs.for_each(|j| w.compile(j));
        vec![w.finish()]
    } else {
        std::thread::scope(|s| {
            let mut senders = Vec::new();
            let mut handles = Vec::new();
            for k in 0..threads {
                let (tx, rx) = std::sync::mpsc::sync_channel::<Vec<Job>>(2);
                senders.push(tx);
                handles.push(s.spawn(move || {
                    let mut w = Worker::new(prefix, file_prefix, k)?;
                    for batch in rx {
                        batch.into_iter().for_each(|j| w.compile(j));
                    }
                    w.finish()
                }));
            }
            let mut batch = Vec::with_capacity(BATCH);
            let mut next = 0;
            let mut send = |batch: Vec<Job>| {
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
    let mut done = Vec::new();
    let mut objects = Vec::new();
    for r in results {
        let c = r?;
        done.extend(c.done);
        objects.extend(c.object);
        for (why, n) in c.declined {
            *declined.entry(why).or_default() += n;
        }
    }
    if std::env::var_os("OMC_NATIVE_STATS").is_some() {
        eprintln!(
            "CodegenNative: {prefix}: {} equations compiled, {} objects",
            done.len(),
            objects.len()
        );
        for (why, n) in &declined {
            eprintln!("CodegenNative:   {n} declined: {why}");
        }
    }
    Ok((done, objects))
}

type Declined = std::collections::BTreeMap<&'static str, usize>;

/// Equations sent to a worker at a time.
const BATCH: usize = 64;

/// A lowered equation function.
struct Job {
    index: i32,
    locals: Vec<VTy>,
    ops: Vec<crate::CodegenWasmJitFunctions::Op>,
}

struct Compiled {
    done: Vec<i32>,
    declined: Declined,
    /// The object file written, if it has a function.
    object: Option<String>,
}

/// Translates equation functions into one object file.
struct Worker<'a> {
    module: clif::NativeModule,
    prefix: &'a str,
    file: String,
    done: Vec<i32>,
    declined: Declined,
}

impl<'a> Worker<'a> {
    fn new(prefix: &'a str, file_prefix: &str, k: usize) -> Result<Self> {
        Ok(Worker {
            module: clif::NativeModule::new(prefix)?,
            prefix,
            file: format!("{file_prefix}_native{k}.o"),
            done: Vec::new(),
            declined: Declined::default(),
        })
    }

    fn compile(&mut self, job: Job) {
        let name = format!("{}_eqFunction_{}", self.prefix, job.index);
        match self.module.define(&name, &[VTy::Ptr, VTy::Ptr], &job.locals, &job.ops) {
            Ok(()) => self.done.push(job.index),
            Err(why) => *self.declined.entry(why).or_default() += 1,
        }
    }

    fn finish(self) -> Result<Compiled> {
        let object = match self.done.is_empty() {
            true => None,
            false => {
                std::fs::write(&self.file, self.module.finish()?)
                    .map_err(|_| "CodegenNative: cannot write the object file")?;
                Some(self.file)
            }
        };
        Ok(Compiled {
            done: self.done,
            declined: self.declined,
            object,
        })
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
