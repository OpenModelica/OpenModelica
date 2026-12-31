//! The model for `--simCodeTarget=cranelift` and `C.new`: the equations,
//! functions and glue of a model with the ABI of the C target, as object files
//! for cranelift and as C source files for `C.new`. Each equation is
//! `<prefix>_eqFunction_<index>` in `<prefix>_eqs<k>.o` or `.c`.

use super::*;
use crate::Codegen::lower::c_data::{
    CContext, CData, CRegion, LAMBDA_OFF, SAMPLES_OFF, SKIP_START_OFF, TERMINAL_OFF, abi, error_state,
};
use crate::Codegen::lower::c_layout::c_offset;
use crate::Codegen::lower::c_systems::Split;
use crate::Codegen::lower::{CAggSig, CFn, Op, VTy, mem_arg};
use openmodelica_codegen_util::SimCodeCodegenUtil::SystemClocks;

/// A field of `Work::Struct`.
pub(crate) enum Field {
    /// The address of a C function.
    Function(std::sync::Arc<CFn>),
    /// The address of the data of a symbol.
    Symbol(String),
    /// The address of constant bytes with this alignment.
    Bytes(Vec<u8>, u64),
    I32(i32),
}

/// A function `result name(params)` with its other locals and its body.
pub(crate) struct Def<'a> {
    pub(crate) name: &'a str,
    pub(crate) params: &'a [VTy],
    pub(crate) result: Option<VTy>,
    pub(crate) locals: &'a [VTy],
    pub(crate) ops: &'a [Op],
    pub(crate) agg: Option<&'a CAggSig>,
}

thread_local! {
    /// What the last [`compile`] spent compiling on this thread, with one thread.
    static COMPILED_HERE: std::cell::Cell<std::time::Duration> = const { std::cell::Cell::new(std::time::Duration::ZERO) };
    /// The module of a model compiled for wasm-jit.
    static WASM: std::cell::RefCell<Option<super::wasm_obj::WasmModule>> = const { std::cell::RefCell::new(None) };
    /// The backend of [`Target::Native`], [`Target::Llvm`] or [`Target::C`].
    static NATIVE_TARGET: std::cell::Cell<Target> = const { std::cell::Cell::new(Target::Wasm) };
    /// The files the last [`compile`] could not write.
    static UNWRITTEN: std::cell::RefCell<Vec<String>> = const { std::cell::RefCell::new(Vec::new()) };
}

/// The time the last [`compile`] spent compiling on the thread that lowers, once.
pub(super) fn take_compiled_here() -> std::time::Duration {
    COMPILED_HERE.take()
}

/// [`take_compiled_here`] without taking it.
pub(super) fn compiled_here() -> std::time::Duration {
    COMPILED_HERE.get()
}

/// What the code is compiled to.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Target {
    /// Object files for `--simCodeTarget=cranelift`.
    #[cfg(feature = "native")]
    Native,
    /// C source files for `--simCodeTarget=C.new`.
    #[cfg(feature = "native")]
    C,
    /// Object files for `--simCodeTarget=llvm`.
    #[cfg(feature = "native")]
    Llvm,
    /// One wasm module for wasm-jit.
    Wasm,
}

impl Target {
    /// The value of `--simCodeTarget`.
    fn flag(self) -> &'static str {
        match self {
            #[cfg(feature = "native")]
            Target::Native => "cranelift",
            #[cfg(feature = "native")]
            Target::C => "C.new",
            #[cfg(feature = "native")]
            Target::Llvm => "llvm",
            Target::Wasm => "wasm-jit",
        }
    }
}

/// The model compiled for `target`. What is not lowered is an error at its
/// place in the Modelica source.
pub(super) fn compile(
    sim_code: &metamodelica::Ref<SimCode::SimCode>,
    prefix: &str,
    guid: &str,
    target: Target,
) -> Result<Native> {
    let id: ArcStr = "Codegen".into();
    UNWRITTEN.take();
    openmodelica_error::ErrorExt::setCheckpoint(id.clone());
    let done = compile_target(sim_code, prefix, guid, target);
    openmodelica_error::ErrorExt::rollBack(id);
    let unwritten = UNWRITTEN.take();
    let missing = match done {
        Ok(native) if native.missing.is_empty() => return Ok(native),
        Ok(native) => native.missing,
        Err(_) if !unwritten.is_empty() => unwritten
            .iter()
            .map(|f| Missing::part(&format!("cannot write {f}")))
            .collect(),
        Err(e) => vec![Missing::part(&decline_key(e))],
    };
    report_missing(target.flag(), &model_name(sim_code), &missing);
    Err("Codegen: the model is not compiled")
}

fn compile_target(
    sim_code: &metamodelica::Ref<SimCode::SimCode>,
    prefix: &str,
    guid: &str,
    target: Target,
) -> Result<Native> {
    use crate::Codegen::lower::c_layout;
    match target {
        #[cfg(feature = "native")]
        Target::Native | Target::C | Target::Llvm => {
            let old = NATIVE_TARGET.replace(target);
            let made = compile_for(sim_code, prefix, guid);
            NATIVE_TARGET.set(old);
            made
        }
        Target::Wasm => {
            WASM.set(Some(super::wasm_obj::WasmModule::new()));
            let made = c_layout::with_target(&c_layout::WASM32_LAYOUTS, || compile_for(sim_code, prefix, guid));
            let module = WASM.take();
            let mut native = made?;
            native.wasm = Some(module.ok_or("Codegen: no module (internal error)")?.finish()?);
            Ok(native)
        }
    }
}

fn compile_for(sim_code: &metamodelica::Ref<SimCode::SimCode>, prefix: &str, guid: &str) -> Result<Native> {
    COMPILED_HERE.set(std::time::Duration::ZERO);
    crate::Codegen::lower::set_record_decls(&sim_code.recordDecls)?;
    super::native_glue::take_declined();
    let mi = &sim_code.modelInfo;
    let resizable = has_symbolic_dims(&mi.vars);
    if resizable && sim_code.scalarized {
        return Err("Codegen: resizable arrays are not lowered with scalarization");
    }
    let sizes = resizable.then(crate::Codegen::lower::sizes::SizeScope::begin);
    let fixed = (!resizable).then(|| SizeParams::new(&mi.vars)).transpose()?;
    super::sparsity::set_param_sizes(fixed.map(SizeParams::quiet));
    let mut size_params = resizable.then(|| SizeParams::new(&mi.vars)).transpose()?;
    let (vars, array_runs, dyn_vars) = scalarize_sim_vars(&mi.vars, size_params.as_mut())?;
    let array_dims = ArrayDimsScope::new(&array_runs);
    array_dims.add_elements(&vars);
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
    let mut lz = openmodelica_sim_meta::Layout::<Sz>::build(resizable_counts(&counts, &dyn_vars), flags);
    if resizable {
        use crate::Codegen::lower::c_data::resizable_start;
        for (off, region) in [
            (&mut lz.real_off, CRegion::RealVars),
            (&mut lz.rparam_off, CRegion::RealParameter),
            (&mut lz.int_off, CRegion::IntegerVars),
            (&mut lz.iparam_off, CRegion::IntegerParameter),
            (&mut lz.bool_off, CRegion::BooleanVars),
            (&mut lz.bparam_off, CRegion::BooleanParameter),
            (&mut lz.pre_real_off, CRegion::RealVarsPre),
            (&mut lz.pre_int_off, CRegion::IntegerVarsPre),
            (&mut lz.pre_bool_off, CRegion::BooleanVarsPre),
            (&mut lz.str_off, CRegion::StringVars),
            (&mut lz.sparam_off, CRegion::StringParameter),
            (&mut lz.eobj_off, CRegion::ExtObjs),
        ] {
            *off = Sz::lit(resizable_start(region) as i64);
        }
    }
    let l32 = openmodelica_sim_meta::Layout::<u32>::build(counts.clone(), flags);
    let layout = l32.try_map(|v| Ok::<_, &str>(SimOff::from(*v)), |v| Ok(SimOff::from(*v)))?;
    let mut var_map = build_var_map(&vars, &array_runs, &layout, &lz, &dyn_vars, true)?;
    var_map.generic_calls = Arc::new(
        lst(&sim_code.generic_loop_calls)
            .map(|c| (super::equations::generic_call_index(c), c.clone()))
            .collect(),
    );
    let entries = match resizable {
        false => check_positions(&vars, &var_map, &l32, sim_code.scalarized)?,
        true => HashMap::default(),
    };

    let n_samples = count_samples(&sim_code.timeEvents)?;
    let mut c_data = CData::new(&l32, &counts, n_samples);
    c_data.entries = entries;
    // Made before the locations of the size parameters: it can add some.
    let mut sym_patterns: HashMap<String, openmodelica_sim_meta::sym_sparsity::SymPattern> = size_params
        .as_mut()
        .and_then(|sp| super::sparsity::sym_jac_a(sim_code, sp, true))
        .map(|p| ("A".to_string(), p))
        .into_iter()
        .collect();
    let (mut jac_dyn, mut jac_tmp) = (HashMap::default(), HashMap::default());
    if let Some(sp) = size_params.as_mut() {
        nls_sym_patterns(sim_code, sp, &mut sym_patterns);
        (jac_dyn, jac_tmp) = jacobian_positions(sim_code, sp);
    }
    if let Some(params) = &size_params {
        c_data.set_resizable();
        c_data.keys = static_keys(&vars, &dyn_vars)?;
        for (key, param) in params.keys.iter().zip(&params.params) {
            let derived = (!param.start.is_const()).then(|| param.start.clone());
            let entry = match c_data.keys.get(key) {
                Some(&(CRegion::IntegerParameter, entry, None)) => entry,
                _ => return Err("Codegen: a size parameter is not an Integer parameter"),
            };
            c_data.size_params.push((entry, derived));
        }
        size_params_acyclic(&c_data.size_params)?;
    }
    c_data.functions = Arc::new(
        lst(&mi.functions)
            .enumerate()
            .filter_map(|(i, f)| {
                let (key, mut cf) = crate::Codegen::lower::c_runtime::c_function(f)?;
                cf.index = i as i32;
                Some((key, cf))
            })
            .collect(),
    );
    let sim = SimCtx {
        terminal_off: TERMINAL_OFF.into(),
        n_samples,
        sample_active_off: SAMPLES_OFF.into(),
        n_relations: mi.varInfo.numRelations.max(0) as u32,
        lambda_off: LAMBDA_OFF.into(),
        skip_start_off: SKIP_START_OFF.into(),
        checked_divisors: checked_divisors(sim_code)?,
        ..sim_ctx(&var_map, Arc::new(c_data))
    };
    let sim = match &sim_code.daeModeData {
        Some(dae) => {
            let (slots, groups) = super::native_glue::dae_slots(dae)?;
            SimCtx {
                vars: sim.vars.with_overlay(slots),
                array_groups: sim.array_groups.with_overlay(groups),
                ..sim
            }
        }
        None => sim,
    };

    let mut state = State {
        sim_code: sim_code.clone(),
        prefix: prefix.to_string(),
        file_prefix: sim_code.fileNamePrefix.to_string(),
        sim,
        eqs: HashMap::default(),
        // The omc of the browser has no threads.
        threads: match cfg!(target_arch = "wasm32") {
            true => 1,
            false => openmodelica_util::Config::noProc()?.max(1) as usize,
        },
        _sizes: sizes,
        clocks: SystemClocks::new(sim_code),
        sym_patterns,
        jac_dyn,
        jac_tmp,
    };
    // The lists the C templates emit with `contextSimulationDiscrete`. The start
    // value equations are `contextOther`, which has other relations and divisions.
    let lists = [
        &sim_code.allEquations,
        &sim_code.initialEquations,
        &sim_code.initialEquations_lambda0,
        &sim_code.removedInitialEquations,
        &sim_code.removedEquations,
        &sim_code.algorithmAndEquationAsserts,
        &sim_code.localKnownVars,
    ];
    let mut nested = Vec::new();
    for eq in lists.into_iter().flat_map(lst) {
        with_nested(eq, &mut nested);
    }
    for eq in lst(&sim_code.parameterEquations).filter(|eq| !super::native_glue::literal_binding(eq)) {
        with_nested(eq, &mut nested);
    }
    // `dae_functions` lowers the other equations of DAE mode.
    let dae = sim_code.daeModeData.iter().flat_map(|dae| lst(&dae.daeEquations));
    for eq in dae.flat_map(lst) {
        use SimCode::SimEqSystem as E;
        if matches!(
            &**eq,
            E::SES_NONLINEAR { .. } | E::SES_LINEAR { .. } | E::SES_MIXED { .. } | E::SES_IFEQUATION { .. }
        ) {
            with_nested(eq, &mut nested);
        }
    }
    // `functionEquationsSynchronous` emits the equations of the clocked
    // partitions with `contextOther`.
    let mut clocked = Vec::new();
    for (b, partition) in lst(&sim_code.clockedPartitions).enumerate() {
        for (s, sub) in lst(&partition.subPartitions).enumerate() {
            let mut eqs = Vec::new();
            for eq in lst(&sub.equations).chain(lst(&sub.removedEquations)) {
                with_nested(eq, &mut eqs);
            }
            clocked.extend(
                eqs.into_iter()
                    .map(|eq| (eq, CContext::Other, Some((b as u32, s as u32)))),
            );
        }
    }
    let candidates = nested
        .into_iter()
        .map(|eq| (eq, CContext::Simulation, None))
        .chain(lst(&sim_code.startValueEquations).map(|eq| (eq, CContext::Other, None)))
        .chain(clocked);
    let once = if has_once() {
        run_once(sim_code)
    } else {
        HashSet::default()
    };
    let mut seen: HashSet<i32> = HashSet::default();
    let mut declined: Declined = Default::default();
    let mut eq_missing = Vec::new();
    let mut lowered: HashMap<i32, metamodelica::Ref<SimCode::SimEqSystem>> = HashMap::default();
    let mut sent: HashMap<i32, metamodelica::Ref<SimCode::SimEqSystem>> = HashMap::default();
    let start = openmodelica_wasi::Instant::now();
    let mut lowering = std::time::Duration::ZERO;
    // The lowering reads compiler state that belongs to this thread; only the
    // translation to machine code runs on the workers.
    let mut lower =
        |eq: &metamodelica::Ref<SimCode::SimEqSystem>, context: CContext, clock: Option<(u32, u32)>| -> Option<Work> {
            use SimCode::SimEqSystem as E;
            let index = match &**eq {
                // In another context only the assignments are lowered, in a
                // clocked partition also algorithms, array calls, loops,
                // when-equations and systems.
                other
                    if context != CContext::Simulation
                        && !matches!(other, E::SES_SIMPLE_ASSIGN { .. })
                        && !system_part(other)
                        && !(clock.is_some()
                            && matches!(
                                other,
                                E::SES_ALGORITHM { .. }
                                    | E::SES_ARRAY_CALL_ASSIGN { .. }
                                    | E::SES_RESIZABLE_ASSIGN { .. }
                                    | E::SES_GENERIC_ASSIGN { .. }
                                    | E::SES_IFEQUATION { .. }
                                    | E::SES_WHEN { .. }
                                    | E::SES_NONLINEAR { .. }
                                    | E::SES_LINEAR { .. }
                            )) =>
                {
                    let why = format!("kind {} outside the simulation context", eq_kind_name(other));
                    eq_missing.push(Missing::equation(eq, &why));
                    *declined.entry(why).or_default() += 1;
                    return None;
                }
                E::SES_SIMPLE_ASSIGN { index, .. }
                | E::SES_IFEQUATION { index, .. }
                | E::SES_ARRAY_CALL_ASSIGN { index, .. }
                | E::SES_WHEN { index, .. }
                | E::SES_INVERSE_ALGORITHM { index, .. }
                | E::SES_RESIZABLE_ASSIGN { index, .. }
                | E::SES_GENERIC_ASSIGN { index, .. }
                | E::SES_ENTWINED_ASSIGN { index, .. } => *index,
                // The C templates emit nothing for an empty algorithm.
                E::SES_ALGORITHM { index, statements, .. } if !statements.is_empty() => *index,
                E::SES_NONLINEAR {
                    nlSystem,
                    alternativeTearing: None,
                    ..
                } => nlSystem.index,
                // `equationIndexGeneral`: the casual set, which calls the strict one.
                E::SES_NONLINEAR {
                    alternativeTearing: Some(at),
                    ..
                } => at.index,
                E::SES_SIMPLE_ASSIGN_CONSTRAINTS { index, .. } => *index,
                E::SES_LINEAR {
                    lSystem,
                    alternativeTearing: None,
                    ..
                } => lSystem.index,
                E::SES_LINEAR {
                    alternativeTearing: Some(at),
                    ..
                } => at.index,
                other if system_part(other) => return None,
                other => {
                    let why = format!("kind {}", eq_kind_name(other));
                    eq_missing.push(Missing::equation(eq, &why));
                    *declined.entry(why).or_default() += 1;
                    return None;
                }
            };
            if !seen.insert(index) {
                return None;
            }
            let t = openmodelica_wasi::Instant::now();
            // The equations of a system in a clocked partition have its clock.
            let system_sim = || SimCtx {
                c_clock: clock,
                ..state.sim.clone()
            };
            let made = match &**eq {
                E::SES_NONLINEAR {
                    nlSystem,
                    alternativeTearing: Some(at),
                    ..
                } => lower_nonlinear(&system_sim(), prefix, nlSystem, Torn::Strict)
                    .and_then(|mut jobs| {
                        let casual = Torn::Casual(nlSystem.index);
                        jobs.extend(lower_nonlinear(&system_sim(), prefix, at, casual)?);
                        Ok(jobs)
                    })
                    .map(|jobs| Work::Group(index, with_closures(jobs))),
                E::SES_NONLINEAR { nlSystem, .. } => lower_nonlinear(&system_sim(), prefix, nlSystem, Torn::No)
                    .and_then(|mut jobs| {
                        jobs.extend(lower_residual_column(&system_sim(), prefix, nlSystem, &state.sim_code)?);
                        Ok(jobs)
                    })
                    .map(|jobs| Work::Group(index, with_closures(jobs))),
                E::SES_LINEAR {
                    lSystem,
                    alternativeTearing: Some(at),
                    ..
                } => lower_linear(&system_sim(), prefix, lSystem, Torn::Strict)
                    .and_then(|mut jobs| {
                        jobs.extend(lower_linear(&system_sim(), prefix, at, Torn::Casual(lSystem.index))?);
                        Ok(jobs)
                    })
                    .map(|jobs| Work::Group(index, with_closures(jobs))),
                E::SES_LINEAR { lSystem, .. } => lower_linear(&system_sim(), prefix, lSystem, Torn::No)
                    .map(|jobs| Work::Group(index, with_closures(jobs))),
                _ => {
                    let sim = SimCtx {
                        c_context: context,
                        c_clock: clock,
                        ..state.sim.clone()
                    };
                    let mut ctx = FnCtx::new_native(sim);
                    let lowered = match &**eq {
                        E::SES_IFEQUATION { .. } => lower_if_equation(&mut ctx, prefix, eq, index),
                        _ => lower_one(&mut ctx, eq, index),
                    };
                    let closures = with_closures(Vec::new());
                    lowered.map(|()| {
                        let (locals, ops) = ctx.finish_native();
                        let mut jobs = vec![Job::equation(format!("{prefix}_eqFunction_{index}"), locals, ops)];
                        jobs.extend(closures);
                        Work::Group(index, jobs)
                    })
                }
            };
            lowering += t.elapsed();
            match made {
                Ok(work) => {
                    sent.insert(index, eq.clone());
                    // Fused call sequences are in the simulation context.
                    if context == CContext::Simulation {
                        lowered.insert(index, eq.clone());
                    }
                    Some(match work {
                        Work::Group(_, jobs) if once.contains(&index) && jobs.iter().all(|job| !job.has_loop()) => {
                            Work::Once(index, jobs)
                        }
                        work => work,
                    })
                }
                Err(why) => {
                    let why = decline_key(why);
                    eq_missing.push(Missing::equation(eq, &why));
                    *declined.entry(why).or_default() += 1;
                    None
                }
            }
        };
    let jobs = candidates.filter_map(|(eq, context, clock)| lower(eq, context, clock));
    let made = run_workers(prefix, &format!("{}_eqs", state.file_prefix), state.threads, jobs)?;
    for (why, n) in made.declined {
        eq_missing.push(Missing::part(&why));
        *declined.entry(why).or_default() += n;
    }
    for (index, why) in made.failed {
        eq_missing.push(match sent.get(&index) {
            Some(eq) => Missing::equation(eq, &why),
            None => Missing::part(&why),
        });
        *declined.entry(why).or_default() += 1;
    }
    if std::env::var_os("OMC_NATIVE_STATS").is_some() {
        eprintln!(
            "Codegen: {prefix}: {} equations compiled, {} objects; {:.2} s wall on {} threads ({:.2} s lowering, {:.2} s compiling)",
            made.done.len(),
            made.objects.len(),
            start.elapsed().as_secs_f64(),
            state.threads,
            lowering.as_secs_f64(),
            made.busy.as_secs_f64(),
        );
        for (why, n) in &declined {
            eprintln!("Codegen:   {n} declined: {why}");
        }
    }
    let done: HashSet<i32> = made.done.iter().copied().collect();
    lowered.retain(|index, _| done.contains(index));
    state.eqs = lowered;
    let mut native = Native {
        objects: made.objects,
        missing: Vec::new(),
        wasm: None,
        include_unit: None,
    };
    let (unit_text, unit) = include_unit(sim_code)?;
    match unit_text {
        Some(text) if WASM.with_borrow(Option::is_some) => native.include_unit = Some(text),
        Some(text) => {
            let file = format!("{}_includes.c", state.file_prefix);
            openmodelica_wasi::fs::write(&file, text.as_bytes())
                .map_err(|_| "Codegen: cannot write the unit of the Include code")?;
            native.objects.push(file);
        }
        None => {}
    }
    let (objects, fn_missing) = native_functions(sim_code, &state, &unit)?;
    native.objects.extend(objects);
    if let Some(objects) = native_records(sim_code, &state)? {
        native.objects.extend(objects);
    }
    let glue = run_workers_with(prefix, &format!("{}_model", state.file_prefix), state.threads, |sink| {
        super::native_glue::glue(sim_code, prefix, guid, &state, &done, sink);
        with_closures(Vec::new())
            .into_iter()
            .for_each(|f| sink(Work::Function(f)));
    })?;
    if glue.declined.values().sum::<usize>() != 0 || !glue.failed.is_empty() {
        if std::env::var_os("OMC_NATIVE_STATS").is_some() {
            for why in glue.declined.keys().chain(glue.failed.iter().map(|(_, why)| why)) {
                eprintln!("Codegen:   failed: {why}");
            }
        }
        return Err("Codegen: a function of the model did not compile (internal error)");
    }
    native.objects.extend(glue.objects);
    native.missing = missing_parts(eq_missing, fn_missing);
    Ok(native)
}

/// Whether [`Work::Once`] saves time: with -O3 everything is optimized.
fn has_once() -> bool {
    #[cfg(feature = "llvm")]
    return matches!(NATIVE_TARGET.get(), Target::Llvm) && (1..=2).contains(&super::machine::current().opt);
    #[cfg(not(feature = "llvm"))]
    false
}

/// `work`, a function of the model that only the initialization calls.
pub(super) fn once_work(work: Work) -> Work {
    match work {
        Work::Function(job) if has_once() && !job.has_loop() => Work::Once(0, vec![job]),
        work => work,
    }
}

/// The equations that only the initialization calls, outside of the equation
/// systems: LLVM optimizes them for longer than they run.
fn run_once(sim_code: &SimCode::SimCode) -> HashSet<i32> {
    use super::native_glue::general_index;
    use SimCode::SimEqSystem as E;
    let mut once: HashSet<i32> = [
        &sim_code.initialEquations,
        &sim_code.initialEquations_lambda0,
        &sim_code.removedInitialEquations,
        &sim_code.parameterEquations,
        &sim_code.startValueEquations,
    ]
    .into_iter()
    .flat_map(lst)
    .filter(|eq| {
        !matches!(
            &***eq,
            E::SES_NONLINEAR { .. } | E::SES_LINEAR { .. } | E::SES_MIXED { .. }
        )
    })
    .filter_map(|eq| general_index(eq))
    .collect();
    let dae = sim_code.daeModeData.iter().flat_map(|dae| lst(&dae.daeEquations));
    let clocked = lst(&sim_code.clockedPartitions)
        .flat_map(|partition| lst(&partition.subPartitions))
        .flat_map(|sub| [&sub.equations, &sub.removedEquations]);
    let simulation = [
        &sim_code.allEquations,
        &sim_code.removedEquations,
        &sim_code.algorithmAndEquationAsserts,
        &sim_code.localKnownVars,
    ];
    let lists = simulation
        .into_iter()
        .chain(lst(&sim_code.odeEquations))
        .chain(lst(&sim_code.algebraicEquations))
        .chain(dae)
        .chain(clocked);
    // An alias there can call an equation of the initialization.
    for index in lists.flat_map(lst).filter_map(|eq| general_index(eq)) {
        once.remove(&index);
    }
    once
}

/// What the model cannot be compiled without; empty when it is all lowered.
/// The equations and functions that are not lowered, else the other parts of
/// the model that are not.
fn missing_parts(equations: Vec<Missing>, functions: Vec<Missing>) -> Vec<Missing> {
    let parts: Vec<Missing> = super::native_glue::take_declined()
        .iter()
        .map(|why| Missing::part(why))
        .collect();
    if (parts.is_empty() || equations.is_empty()) && functions.is_empty() {
        return parts;
    }
    equations.into_iter().chain(functions).collect()
}

/// An equation, function or other part of the model that is not lowered.
struct Missing {
    /// Where it is in the Modelica source.
    info: Option<metamodelica::SourceInfo>,
    /// Which equation or function, empty for the model itself.
    what: String,
    why: String,
}

impl Missing {
    fn equation(eq: &metamodelica::Ref<SimCode::SimEqSystem>, why: &str) -> Missing {
        let mut nested = Vec::new();
        with_nested(eq, &mut nested);
        Missing {
            info: nested.iter().find_map(|e| eq_info(e)).cloned(),
            what: format!("equation {} ({})", eq_index_of(eq), eq_kind_name(eq)),
            why: why.to_string(),
        }
    }

    fn function(f: &SimCodeFunction::Function::Function, why: &str) -> Missing {
        use SimCodeFunction::Function::Function as F;
        let (F::FUNCTION { info, .. }
        | F::PARALLEL_FUNCTION { info, .. }
        | F::KERNEL_FUNCTION { info, .. }
        | F::EXTERNAL_FUNCTION { info, .. }
        | F::RECORD_CONSTRUCTOR { info, .. }) = f;
        Missing {
            info: Some(info.clone()),
            what: format!("function {}", crate::Codegen::lower::function_path(f)),
            why: why.to_string(),
        }
    }

    fn part(why: &str) -> Missing {
        Missing {
            info: None,
            what: String::new(),
            why: why.to_string(),
        }
    }
}

/// The name of the model of `sim_code`.
pub(super) fn model_name(sim_code: &SimCode::SimCode) -> String {
    openmodelica_frontend_dump::AbsynUtil::pathString(
        sim_code.modelInfo.name.clone(),
        arcstr::literal!("."),
        true,
        false,
    )
    .map_or_else(|_| sim_code.fileNamePrefix.to_string(), |s| s.to_string())
}

/// One error for each of the first `missing` of `model`, at its place in the
/// Modelica source.
fn report_missing(target: &str, model: &str, missing: &[Missing]) {
    use openmodelica_util::Error;
    const SHOWN: usize = 20;
    for m in missing.iter().take(SHOWN) {
        let why = m.why.trim_start_matches("Codegen: ");
        let text = match m.what.as_str() {
            "" => format!("--simCodeTarget={target} cannot compile {model}: {why}"),
            what => format!("--simCodeTarget={target} cannot compile {what} of {model}: {why}"),
        };
        let _ = match &m.info {
            Some(info) if !info.fileName.is_empty() => {
                Error::addSourceMessage(&Error::COMPILER_ERROR, metamodelica::list![ArcStr::from(text)], info)
            }
            _ => Error::addCompilerError(ArcStr::from(text)),
        };
    }
    if missing.len() > SHOWN {
        let _ = Error::addCompilerError(ArcStr::from(format!(
            "--simCodeTarget={target} cannot compile {} more equations or functions of {model}",
            missing.len() - SHOWN
        )));
    }
}

/// The unit that compiles the code of the `Include` annotations, as wasm-jit
/// does, with the wrappers native code calls: `omc_ext_call_<name>` for a
/// function the code defines, `omc_ext_rec_<name>` for one whose records go in
/// a struct an `Include` defines. `None` without such code.
fn include_unit(
    sim_code: &SimCode::SimCode,
) -> Result<(Option<String>, crate::Codegen::lower::c_external::IncludeUnit)> {
    use crate::Codegen::lower::c_external::{IncludeUnit, declares_only};
    use openmodelica_external_c::{INCLUDE_PREAMBLE, ext_c_type, ext_param_types, ext_wrappers};
    let mut unit = IncludeUnit {
        structs: crate::Codegen::lower::c_records::include_structs(&sim_code.recordDecls)?,
        ..Default::default()
    };
    let mut sigs: Vec<openmodelica_external_c::ExtCallSig> = Vec::new();
    let mut coded = Vec::new();
    let mut texts: Vec<String> = Vec::new();
    for f in lst(&sim_code.modelInfo.functions) {
        let SimCodeFunction::Function::Function::EXTERNAL_FUNCTION { includes, language, .. } = &**f else {
            continue;
        };
        if language.as_str() != "C" {
            continue;
        }
        for inc in &**includes {
            if !texts.iter().any(|t| t == inc.as_str()) {
                texts.push(inc.to_string());
            }
        }
        let Ok(sig) = crate::Codegen::lower::external_import_sig(f) else {
            continue;
        };
        // Functions with the same external C function share its wrapper.
        if sigs.iter().any(|s| s.name == sig.name) {
            continue;
        }
        if !(&**includes).into_iter().all(|inc| declares_only(inc)) {
            coded.push(sig.clone());
        }
        sigs.push(sig);
    }
    let structs = crate::Codegen::lower::external_struct_sources(&sim_code.recordDecls, &sigs)?;
    unit.rec = structs.wrapped.iter().cloned().collect();
    // A record result has no call wrapper: the symbol itself.
    let calls: Vec<_> = coded
        .into_iter()
        .filter(|s| !unit.rec.contains(&s.name))
        .filter(|s| ext_param_types(s).is_some() && s.ret.as_ref().is_none_or(|t| ext_c_type(t).is_some()))
        .collect();
    unit.call = calls.iter().map(|s| s.name.clone()).collect();
    if calls.is_empty() && unit.rec.is_empty() {
        return Ok((None, unit));
    }
    let text = [
        INCLUDE_PREAMBLE,
        &structs.prelude,
        &texts.join("\n"),
        "\n",
        &ext_wrappers(&calls),
        &structs.wrappers,
    ]
    .concat();
    Ok((Some(text), unit))
}

/// The functions and descriptions of the records (`_records.c` of the C
/// target): the objects, or `None` after noting why not.
fn native_records(sim_code: &SimCode::SimCode, state: &State) -> Result<Option<Vec<String>>> {
    use crate::Codegen::lower::c_records;
    let callable = state.sim.c_data.functions.clone();
    let file = match c_records::record_file(&sim_code.recordDecls, &callable) {
        Ok(file) => file,
        Err(why) => {
            let why = decline_key(why);
            super::native_glue::glue_declined(&state.prefix, &why);
            return Ok(None);
        }
    };
    let jobs: Vec<Job> = file
        .functions
        .into_iter()
        .map(|nf| Job {
            name: nf.name,
            params: nf.params,
            result: nf.result,
            locals: nf.locals,
            ops: nf.ops,
            agg: nf.agg,
        })
        .collect();
    let mut objects = Vec::new();
    if !jobs.is_empty() {
        let made = run_workers(
            &state.prefix,
            &format!("{}_rec", state.file_prefix),
            state.threads,
            std::iter::once(Work::Group(0, jobs)),
        )?;
        if made.done.is_empty() {
            for (_, why) in &made.failed {
                super::native_glue::glue_declined(&state.prefix, &format!("records: {why}"));
            }
            if made.failed.is_empty() {
                super::native_glue::glue_declined(&state.prefix, "records not lowered");
            }
            return Ok(None);
        }
        objects.extend(made.objects);
    }
    let mut tables = Vec::new();
    for (name, names) in file.field_tables {
        tables.push(word_table(name, names.into_iter().map(|s| Some(c_string(s))).collect()));
    }
    for (symbol, enc, orig, fields) in file.descs {
        let entries = vec![c_string(enc), c_string(orig), Field::Symbol(fields)];
        tables.push(word_table(symbol, entries.into_iter().map(Some).collect()));
    }
    if !tables.is_empty() {
        let made = run_workers(
            &state.prefix,
            &format!("{}_desc", state.file_prefix),
            1,
            tables.into_iter(),
        )?;
        if made.declined.values().sum::<usize>() != 0 {
            return Err("Codegen: a record description did not compile (internal error)");
        }
        objects.extend(made.objects);
    }
    Ok(Some(objects))
}

/// What [`compile`] made.
pub(super) struct Native {
    pub(super) objects: Vec<String>,
    /// What the model cannot be compiled without, see [`missing_parts`].
    missing: Vec<Missing>,
    /// The module, for [`Target::Wasm`].
    pub(super) wasm: Option<Vec<u8>>,
    /// The C of the `Include` annotations and the wrappers over them.
    pub(super) include_unit: Option<String>,
}

/// The Modelica functions of `_functions.c` as native code: the objects and
/// why the others are not.
fn native_functions(
    sim_code: &SimCode::SimCode,
    state: &State,
    unit: &crate::Codegen::lower::c_external::IncludeUnit,
) -> Result<(Vec<String>, Vec<Missing>)> {
    use crate::Codegen::lower::{c_external, c_functions};
    let mi = &sim_code.modelInfo;
    let callable = state.sim.c_data.functions.clone();
    let mut groups: Vec<Vec<Job>> = Vec::new();
    let mut grouped = Vec::new();
    let mut declined: Declined = Default::default();
    let mut missing = Vec::new();
    for f in lst(&mi.functions) {
        let made = match &**f {
            SimCodeFunction::Function::Function::EXTERNAL_FUNCTION { .. } => {
                c_external::compile_native_external(f, &callable, unit)
            }
            _ => c_functions::compile_native_function(f, &callable).map(|nf| vec![nf]),
        };
        let closures = crate::Codegen::lower::c_closures::take();
        let made = made.map(|mut nfs| {
            nfs.extend(closures);
            nfs
        });
        match made {
            Ok(nfs) => {
                nfs.iter().for_each(|nf| export(&nf.name));
                let group = nfs
                    .into_iter()
                    .map(|nf| Job {
                        name: nf.name,
                        params: nf.params,
                        result: nf.result,
                        locals: nf.locals,
                        ops: nf.ops,
                        agg: nf.agg,
                    })
                    .collect();
                groups.push(group);
                grouped.push(f);
            }
            Err(why) => {
                let why = decline_key(why);
                missing.push(Missing::function(f, &why));
                let key = format!("{why}: {}", crate::Codegen::lower::function_path(f));
                *declined.entry(key).or_default() += 1
            }
        }
    }
    super::inline::inline_small(&mut groups);
    let made = run_workers(
        &state.prefix,
        &format!("{}_fn", state.file_prefix),
        state.threads,
        (groups.into_iter().enumerate()).map(|(i, jobs)| Work::Group(i as i32, jobs)),
    )?;
    for (why, n) in made.declined {
        missing.push(Missing::part(&why));
        *declined.entry(why).or_default() += n;
    }
    for (index, why) in made.failed {
        let f = grouped[index as usize];
        missing.push(Missing::function(f, &why));
        let key = format!("{why}: {}", crate::Codegen::lower::function_path(f));
        *declined.entry(key).or_default() += 1;
    }
    if std::env::var_os("OMC_NATIVE_STATS").is_some() {
        eprintln!("Codegen: {}: {} functions compiled", state.prefix, made.done.len());
        for (why, n) in &declined {
            eprintln!("Codegen:   {n} functions declined: {why}");
        }
    }
    Ok((made.objects, missing))
}

/// `jobs` and the `closure<N>_<f>` functions that their lowering made.
fn with_closures(mut jobs: Vec<Job>) -> Vec<Job> {
    jobs.extend(crate::Codegen::lower::c_closures::take().into_iter().map(|nf| Job {
        name: nf.name,
        params: nf.params,
        result: nf.result,
        locals: nf.locals,
        ops: nf.ops,
        agg: nf.agg,
    }));
    jobs
}

/// A derived size parameter is computed from the others: never from itself.
fn size_params_acyclic(params: &[(u32, Option<Sz>)]) -> Result<()> {
    let deps = |j: usize| {
        let mut ps = Vec::new();
        if let Some(e) = &params[j].1 {
            e.params(&mut ps);
        }
        ps
    };
    for i in 0..params.len() {
        let mut seen = HashSet::default();
        let mut stack = deps(i);
        while let Some(p) = stack.pop() {
            let p = p as usize;
            if p == i {
                return Err("Codegen: a size parameter that depends on itself");
            }
            if p < params.len() && seen.insert(p) {
                stack.extend(deps(p));
            }
        }
    }
    Ok(())
}

/// The model [`compile`] lowers, for the glue.
pub(super) struct State {
    pub(super) sim_code: metamodelica::Ref<SimCode::SimCode>,
    prefix: String,
    file_prefix: String,
    pub(super) sim: SimCtx,
    /// The equations that are native code.
    eqs: HashMap<i32, metamodelica::Ref<SimCode::SimEqSystem>>,
    threads: usize,
    /// The sizes of resizable arrays while the model is lowered.
    _sizes: Option<crate::Codegen::lower::sizes::SizeScope>,
    pub(super) clocks: SystemClocks,
    /// The sparsity of the Jacobians of runtime size, by matrix name.
    pub(super) sym_patterns: HashMap<String, openmodelica_sim_meta::sym_sparsity::SymPattern>,
    /// The variables of Jacobians whose position is only known at runtime: the
    /// position in their seed, tmp or result vector and their dimensions.
    pub(super) jac_dyn: HashMap<String, (Sz, Vec<Sz>)>,
    /// The number of column variables of these Jacobians, by matrix name.
    pub(super) jac_tmp: HashMap<String, Sz>,
}

/// A call sequence of more equations calls the equation functions instead of
/// repeating their code, which takes less memory and time to compile.
const FUSE_MAX_EQUATIONS: usize = 50_000;

pub(super) fn fuse(n: usize) -> bool {
    n <= FUSE_MAX_EQUATIONS
}

/// One equation in an equation function.
/// The `base_array_t`s of the equation are released at `_return:`, where an
/// error goes too.
pub(super) fn lower_one(ctx: &mut FnCtx, eq: &metamodelica::Ref<SimCode::SimEqSystem>, index: i32) -> Result<()> {
    let nested: HashMap<i32, metamodelica::Ref<SimCode::SimEqSystem>> = HashMap::default();
    ctx.eq = index;
    let first = ctx.c_slots.len();
    ctx.emit(we::Instruction::Block(we::BlockType::Empty));
    let outer = ctx.c_return.replace(ctx.ctrl_depth());
    // `equation_withProfile`.
    let all = crate::Codegen::lower::c_runtime::profiling().all;
    let profile = |ctx: &mut FnCtx, tick: bool| {
        crate::Codegen::lower::c_runtime::emit_profile_equation(ctx, tick, None, |ctx| {
            ctx.emit(we::Instruction::I32Const(index));
            Ok(())
        })
    };
    if all {
        profile(ctx, true)?;
    }
    lower_equation_inner(ctx, eq, &nested)?;
    if all {
        profile(ctx, false)?;
    }
    ctx.emit(we::Instruction::End);
    ctx.c_return = outer;
    // The other slots belong to the equations before this one in `ctx`.
    let slots = ctx.c_slots[first..].to_vec();
    crate::Codegen::lower::c_arrays::release_slots(ctx, &slots);
    Ok(())
}

/// `equationIfEquationAssign`: the equation functions of the first branch
/// whose condition holds, else of the else branch.
fn lower_if_equation(ctx: &mut FnCtx, prefix: &str, eq: &SimCode::SimEqSystem, index: i32) -> Result<()> {
    use SimCode::SimEqSystem as E;
    use we::Instruction as I;
    let E::SES_IFEQUATION {
        ifbranches, elsebranch, ..
    } = eq
    else {
        return Err("Codegen: not an if-equation");
    };
    ctx.eq = index;
    ctx.emit(I::Block(we::BlockType::Empty));
    let outer = ctx.c_return.replace(ctx.ctrl_depth());
    let calls = |ctx: &mut FnCtx, eqs: &List<metamodelica::Ref<SimCode::SimEqSystem>>| -> Result<()> {
        for eq in lst(eqs) {
            match &**eq {
                E::SES_ALGORITHM { statements, .. } if statements.is_empty() => {}
                E::SES_RESIDUAL { .. } | E::SES_FOR_RESIDUAL { .. } | E::SES_ALIAS { .. } => {
                    return Err("Codegen: if-equation with a branch of this kind not lowered");
                }
                other => {
                    ctx.emit(I::LocalGet(0));
                    ctx.emit(I::LocalGet(1));
                    ctx.emit(Op::CCall(Arc::new(CFn {
                        name: format!("{prefix}_eqFunction_{}", eq_index_of(other)).into(),
                        params: (&[VTy::Ptr, VTy::Ptr][..]).into(),
                        result: None,
                        agg: None,
                    })));
                    ctx.emit_error_check();
                }
            }
        }
        Ok(())
    };
    let branches: Vec<_> = lst(ifbranches).collect();
    for (cond, eqs) in &branches {
        ctx.emit_condition(cond)?;
        ctx.emit(I::If(we::BlockType::Empty));
        calls(ctx, eqs)?;
        ctx.emit(I::Else);
    }
    calls(ctx, elsebranch)?;
    for _ in &branches {
        ctx.emit(I::End);
    }
    ctx.emit(I::End);
    ctx.c_return = outer;
    let slots = ctx.c_slots.clone();
    crate::Codegen::lower::c_arrays::release_slots(ctx, &slots);
    Ok(())
}

/// C's `if (OMC_ERROR_RAISED()) break;` after an equation of a run.
pub(super) fn emit_error_return(ctx: &mut FnCtx) {
    ctx.emit(we::Instruction::LocalGet(1));
    ctx.emit(we::Instruction::I32Load(mem_arg(error_state(), 2)));
    ctx.emit(we::Instruction::Nop);
    ctx.emit(we::Instruction::If(we::BlockType::Empty));
    ctx.emit(we::Instruction::Return);
    ctx.emit(we::Instruction::End);
}

/// `callee(data, threadData);`
pub(super) fn emit_model_call(ctx: &mut FnCtx, callee: String) {
    ctx.emit(we::Instruction::LocalGet(0));
    ctx.emit(we::Instruction::LocalGet(1));
    ctx.emit(Op::CCall(Arc::new(CFn {
        name: callee.into(),
        params: (&[VTy::Ptr, VTy::Ptr][..]).into(),
        result: None,
        agg: None,
    })));
}

/// [`emit_model_call`] as the C templates call an equation function.
fn emit_call(ctx: &mut FnCtx, callee: String) {
    emit_model_call(ctx, callee);
    emit_error_return(ctx);
}

/// Parts of a system, and other names of an equation.
fn system_part(eq: &SimCode::SimEqSystem) -> bool {
    use SimCode::SimEqSystem as E;
    matches!(
        eq,
        E::SES_RESIDUAL { .. } | E::SES_FOR_RESIDUAL { .. } | E::SES_ALIAS { .. }
    )
}

/// Equations in one function of a list whose code is fused, and calls in one
/// function of a list that calls its equation functions.
pub(super) const FUSED_MAX: usize = 64;
pub(super) const CALLS_MAX: usize = 256;

/// A function of a call sequence.
pub(super) enum Spec {
    /// The code of these equations, one after the other.
    Fused(String, Vec<i32>),
    /// Calls of these functions, one after the other.
    Calls(String, Vec<String>),
}

/// The functions of the call sequence `name` of the equations `eqs`: their code
/// when `fuse`, else calls of their functions.
pub(super) fn list_specs(prefix: &str, name: String, eqs: &[i32], fuse: bool) -> Vec<Spec> {
    let eq_fn = |index: &i32| format!("{prefix}_eqFunction_{index}");
    let mut specs = Vec::new();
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
    if pieces.len() != 1 {
        specs.push(Spec::Calls(name.clone(), (0..pieces.len()).map(piece_fn).collect()));
    }
    specs
}

/// The function or table of `spec`.
pub(super) fn spec_work(state: &State, prefix: &str, spec: Spec) -> Work {
    let eq_fn = |index: &i32| format!("{prefix}_eqFunction_{index}");
    let (name, body) = match spec {
        Spec::Calls(name, callees) => {
            let mut ctx = FnCtx::new_native(state.sim.clone());
            for callee in callees {
                emit_call(&mut ctx, callee);
            }
            (name, ctx.finish_native())
        }
        Spec::Fused(name, eqs) => {
            let fused = (|| {
                let mut ctx = FnCtx::new_native(state.sim.clone());
                for index in &eqs {
                    let eq = state
                        .eqs
                        .get(index)
                        .ok_or("Codegen: a run names an equation that is not lowered")?;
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
            // The caller exists already: so must the function.
            let body = fused.unwrap_or_else(|_| {
                let mut ctx = FnCtx::new_native(state.sim.clone());
                for index in &eqs {
                    emit_call(&mut ctx, eq_fn(index));
                }
                ctx.finish_native()
            });
            (name, body)
        }
    };
    Work::Function(Job::equation(name, body.0, body.1))
}

/// `eq` and the equations inside it that need equation functions of their own, in
/// the same context.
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
            let eqs = lst(&nlSystem.eqs).chain(alternativeTearing.iter().flat_map(|alt| lst(&alt.eqs)));
            for inner in eqs.filter(|eq| !in_residual(eq)) {
                with_nested(inner, out);
            }
        }
        // The equations before the residuals of a torn system.
        E::SES_LINEAR {
            lSystem,
            alternativeTearing,
            ..
        } => {
            let eqs = lst(&lSystem.residual).chain(alternativeTearing.iter().flat_map(|alt| lst(&alt.residual)));
            for inner in eqs.filter(|eq| !in_residual(eq)) {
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

type Declined = std::collections::BTreeMap<String, usize>;

/// `why`, with what the lowering noted about it.
pub(super) fn decline_key(why: &str) -> String {
    match crate::Codegen::lower::take_decline_detail() {
        Some(detail) => format!("{why}: {detail}"),
        None => why.to_string(),
    }
}

/// The extension of an object file, which the linker of the C compiler takes.
#[cfg(all(feature = "native", not(target_arch = "wasm32")))]
/// The extension of an object file of the host.
pub(super) const OBJECT_EXT: &str = if cfg!(windows) { ".obj" } else { ".o" };

/// Functions sent to a worker at a time, at most.
const BATCH: usize = 64;
/// Ops sent to a worker at a time, about: a batch of a few large functions
/// goes to its own worker.
const BATCH_OPS: usize = 4096;

/// A lowered function `result name(params)`.
pub(super) struct Job {
    pub(super) name: String,
    pub(super) params: Vec<VTy>,
    pub(super) result: Option<VTy>,
    pub(super) locals: Vec<VTy>,
    pub(super) ops: Vec<Op>,
    pub(super) agg: Option<Arc<CAggSig>>,
}

impl Job {
    /// `void name(DATA*, threadData_t*)`.
    pub(super) fn equation(name: String, locals: Vec<VTy>, ops: Vec<Op>) -> Job {
        Job {
            name,
            params: vec![VTy::Ptr; 2],
            result: None,
            locals,
            ops,
            agg: None,
        }
    }

    /// Whether the function can run some of its code more than once.
    fn has_loop(&self) -> bool {
        self.ops
            .iter()
            .any(|op| matches!(op, Op::Wasm(we::Instruction::Loop(_))))
    }

    /// The functions of `split`, with `params` pointer parameters.
    pub(super) fn split_off(split: Split, params: usize) -> impl Iterator<Item = Job> {
        split.made.into_iter().map(move |(name, locals, ops)| Job {
            name,
            params: vec![VTy::Ptr; params],
            result: None,
            locals,
            ops,
            agg: None,
        })
    }
}

/// The inner equations of a system as the residual function runs them: the
/// equations before the residuals, then `(res_index, exp)` of the residuals.
pub(super) fn system_parts(
    eqs: &List<metamodelica::Ref<SimCode::SimEqSystem>>,
    resizable: bool,
) -> Result<(
    Vec<metamodelica::Ref<SimCode::SimEqSystem>>,
    Vec<crate::Codegen::lower::c_systems::Residual>,
)> {
    use crate::Codegen::lower::c_systems::Residual;
    use SimCode::SimEqSystem as E;
    const NOT_LOWERED: &str = "Codegen: equation system of this form is not lowered";
    let mut inner = Vec::new();
    let mut residuals = Vec::new();
    for eq in lst(eqs) {
        match &**eq {
            E::SES_RESIDUAL { res_index, exp, .. } => residuals.push(Residual::At(
                u32::try_from(*res_index).map_err(|_| NOT_LOWERED)?,
                exp.clone(),
            )),
            // `systemResiduals`: `res[res_index + k]` of iteration `k`.
            E::SES_FOR_RESIDUAL {
                res_index,
                iterators,
                exp,
                ..
            } => {
                let at = u32::try_from(*res_index).map_err(|_| NOT_LOWERED)?;
                // With resizable arrays a range of parameters is only known at runtime.
                let expanded = match resizable {
                    true => Err(NOT_LOWERED),
                    false => super::events::expand_iter_crossing_c(exp, &Some(iterators.clone())),
                };
                match expanded {
                    Ok(exps) => {
                        for (k, exp) in exps.into_iter().enumerate() {
                            residuals.push(Residual::At(at + k as u32, exp));
                        }
                    }
                    // A range only known at runtime.
                    Err(why) => {
                        let iters: Vec<_> = lst(iterators).cloned().collect();
                        if iters.is_empty() {
                            return Err(why);
                        }
                        residuals.push(Residual::Loop(at, iters, exp.clone()));
                    }
                }
            }
            E::SES_ALGORITHM { statements, .. } if statements.is_empty() => {}
            E::SES_SIMPLE_ASSIGN { .. }
            | E::SES_SIMPLE_ASSIGN_CONSTRAINTS { .. }
            | E::SES_ARRAY_CALL_ASSIGN { .. }
            | E::SES_RESIZABLE_ASSIGN { .. }
            | E::SES_GENERIC_ASSIGN { .. }
            | E::SES_ENTWINED_ASSIGN { .. }
            | E::SES_IFEQUATION { .. }
            | E::SES_ALGORITHM { .. }
            | E::SES_INVERSE_ALGORITHM { .. }
            | E::SES_WHEN { .. }
            | E::SES_MIXED { .. }
            | E::SES_LINEAR {
                alternativeTearing: None,
                ..
            }
            | E::SES_NONLINEAR {
                alternativeTearing: None,
                ..
            } => inner.push(eq.clone()),
            other => {
                crate::Codegen::lower::note_decline(|| eq_kind_name(other).to_string());
                return Err(NOT_LOWERED);
            }
        }
    }
    Ok((inner, residuals))
}

/// The inner equations of a system in its residual function: the code of an
/// assignment, as C inlines its equation function, else a call.
fn emit_system_equations(
    ctx: &mut FnCtx,
    split: &mut Split,
    prefix: &str,
    eqs: &[metamodelica::Ref<SimCode::SimEqSystem>],
) -> Result<()> {
    split.emit(
        ctx,
        false,
        eqs,
        |_| (),
        |ctx, _, eq| emit_system_equation(ctx, prefix, eq),
    )
}

/// Whether the residual function has the code of this inner equation of a system.
/// Nothing calls a function of the equation then.
pub(super) fn in_residual(eq: &SimCode::SimEqSystem) -> bool {
    matches!(eq, SimCode::SimEqSystem::SES_SIMPLE_ASSIGN { .. })
}

/// One of [`emit_system_equations`].
fn emit_system_equation(ctx: &mut FnCtx, prefix: &str, eq: &metamodelica::Ref<SimCode::SimEqSystem>) -> Result<()> {
    use crate::Codegen::lower::c_systems;
    let index = eq_index_of(eq);
    if !in_residual(eq) {
        return c_systems::emit_equation_calls(ctx, &[format!("{prefix}_eqFunction_{index}")]);
    }
    let from = ctx.instr_len();
    lower_one(ctx, eq, index)?;
    if ctx.calls_c_since(from) {
        ctx.emit_error_check();
    }
    Ok(())
}

/// The functions of a linear system, or of one set of a dynamically torn one:
/// the equation function, and `residualFunc<index>` with its body or
/// `setLinearMatrixA<index>` and `setLinearVectorb<index>`; of a casual set
/// also `checkConstraints<index>`.
fn lower_linear(sim: &SimCtx, prefix: &str, ls: &SimCode::LinearSystem, torn: Torn) -> Result<Vec<Job>> {
    use crate::Codegen::lower::c_systems;
    const NOT_LOWERED: &str = "Codegen: linear system of this form is not lowered";
    if ls.partOfJac {
        return Err("Codegen: linear system of a Jacobian is not lowered");
    }
    let index = ls.index;
    let system = u32::try_from(ls.indexLinearSystem).map_err(|_| NOT_LOWERED)?;
    let vars: Vec<metamodelica::Ref<DAE::ComponentRef>> = lst(&ls.vars).map(|v| v.name.clone()).collect();
    let casual = matches!(torn, Torn::Casual(_));
    // The casual set of the C templates has a residual function.
    if casual && (ls.jacobianMatrix.is_none() || vars.len() > PER_PART) {
        return Err(NOT_LOWERED);
    }
    let mut jobs = Vec::new();
    let parts = match vars.len() > PER_PART {
        false => None,
        true => {
            let mut parts = c_systems::LsParts {
                start: Vec::new(),
                solution: Vec::new(),
            };
            for (k, chunk) in vars.chunks(PER_PART).enumerate() {
                let first = k * PER_PART;
                for (kind, start) in [("start", true), ("solution", false)] {
                    let mut ctx = FnCtx::new_native_params(sim.clone(), 3);
                    match start {
                        true => c_systems::emit_ls_start(&mut ctx, chunk, 2, first)?,
                        false => c_systems::emit_ls_solution(&mut ctx, chunk, 2, first)?,
                    }
                    let (locals, ops) = ctx.finish_native();
                    let name = format!("{prefix}_eqFunction_{index}_{kind}_{k}");
                    jobs.push(Job {
                        name: name.clone(),
                        params: vec![VTy::Ptr; 3],
                        result: None,
                        locals,
                        ops,
                        agg: None,
                    });
                    match start {
                        true => parts.start.push(name),
                        false => parts.solution.push(name),
                    }
                }
            }
            Some(parts)
        }
    };
    let mut ctx = FnCtx::new_native(sim.clone());
    let name = format!("{prefix}_eqFunction_{index}");
    match torn {
        Torn::No => {
            c_systems::emit_ls_equation(&mut ctx, index, system, &vars, parts.as_ref())?;
            let (locals, ops) = ctx.finish_native();
            jobs.push(Job::equation(name, locals, ops));
        }
        Torn::Strict => {
            jobs.push(strict_equation(ctx, name, |ctx| {
                c_systems::emit_ls_equation(ctx, index, system, &vars, parts.as_ref())
            })?);
        }
        Torn::Casual(strict) => {
            let checks = format!("checkConstraints{index}");
            let strict_fn = format!("{prefix}_eqFunction_{strict}");
            c_systems::emit_ls_casual_equation(&mut ctx, (index, system), (strict, &strict_fn), &checks, &vars)?;
            let (locals, ops) = ctx.finish_native();
            jobs.push(Job::equation(name, locals, ops));
            jobs.push(check_constraints(sim, index, &ls.residual)?);
        }
    }
    if ls.jacobianMatrix.is_some() {
        let (eqs, residuals) = system_parts(&ls.residual, sim.c_data.is_resizable())?;
        let body = format!("{prefix}_residualFunc{index}_body");
        let mut split = Split::new(body.clone());
        let mut ctx = FnCtx::new_native_params(sim.clone(), 4);
        let equations = |ctx: &mut FnCtx, split: &mut Split| match casual {
            true => emit_casual_equations(ctx, prefix, &eqs, None),
            false => emit_system_equations(ctx, split, prefix, &eqs),
        };
        c_systems::emit_residual(&mut ctx, &mut split, index, false, &vars, equations, &residuals)?;
        let (locals, ops) = ctx.finish_native();
        jobs.extend(Job::split_off(split, 4));
        jobs.push(Job {
            name: body.clone(),
            params: vec![VTy::Ptr; 4],
            result: None,
            locals,
            ops,
            agg: None,
        });
        jobs.push(Job {
            name: format!("residualFunc{index}"),
            params: vec![VTy::Ptr; 4],
            result: None,
            locals: Vec::new(),
            ops: c_systems::residual_entry(body, None),
            agg: None,
        });
        return Ok(jobs);
    }
    let mut entries = Vec::new();
    for (row, col, eq) in lst(&ls.simJac) {
        let SimCode::SimEqSystem::SES_RESIDUAL { exp, .. } = &**eq else {
            return Err(NOT_LOWERED);
        };
        entries.push((*row, *col, exp.clone()));
    }
    let beqs: Vec<metamodelica::Ref<DAE::Exp>> = lst(&ls.beqs).cloned().collect();
    for (name, matrix) in [("setLinearMatrixA", true), ("setLinearVectorb", false)] {
        let n = if matrix { entries.len() } else { beqs.len() };
        let whole = format!("{name}{index}");
        let parts = n.div_ceil(PER_PART).max(1);
        let mut names = Vec::new();
        for k in 0..parts {
            let range = k * PER_PART..((k + 1) * PER_PART).min(n);
            let mut ctx = FnCtx::new_native_params(sim.clone(), 3);
            match matrix {
                true => c_systems::emit_ls_matrix(&mut ctx, index, 2, &entries[range.clone()], range.start)?,
                false => c_systems::emit_ls_vector(&mut ctx, index, 2, &beqs[range.clone()], range.start)?,
            }
            let (locals, ops) = ctx.finish_native();
            let part = if parts == 1 {
                whole.clone()
            } else {
                format!("{whole}_{k}")
            };
            jobs.push(Job {
                name: part.clone(),
                params: vec![VTy::Ptr; 3],
                result: None,
                locals,
                ops,
                agg: None,
            });
            names.push(part);
        }
        if parts > 1 {
            let mut ctx = FnCtx::new_native_params(sim.clone(), 3);
            c_systems::emit_ls_parts(&mut ctx, &names);
            let (locals, ops) = ctx.finish_native();
            jobs.push(Job {
                name: whole,
                params: vec![VTy::Ptr; 3],
                result: None,
                locals,
                ops,
                agg: None,
            });
        }
    }
    Ok(jobs)
}

/// The equation function of the strict set of a dynamically torn system,
/// which `body` writes: it returns 1 after the solution, 0 after an error.
fn strict_equation(mut ctx: FnCtx, name: String, body: impl FnOnce(&mut FnCtx) -> Result<()>) -> Result<Job> {
    use we::Instruction as I;
    let solved = ctx.alloc_temp(VTy::I32);
    ctx.emit(I::Block(we::BlockType::Empty));
    ctx.c_return = Some(ctx.ctrl_depth());
    body(&mut ctx)?;
    ctx.emit(I::I32Const(1));
    ctx.emit(I::LocalSet(solved));
    ctx.emit(I::End);
    ctx.c_return = None;
    ctx.emit(I::LocalGet(solved));
    let (locals, ops) = ctx.finish_native();
    Ok(Job {
        result: Some(VTy::I32),
        ..Job::equation(name, locals, ops)
    })
}

/// `checkConstraints<index>` of a casual set with the equations `eqs`
/// (`createGlobalConstraintsFunction`).
fn check_constraints(sim: &SimCtx, index: i32, eqs: &List<metamodelica::Ref<SimCode::SimEqSystem>>) -> Result<Job> {
    let cons: Vec<_> = lst(eqs)
        .flat_map(|eq| match &**eq {
            SimCode::SimEqSystem::SES_SIMPLE_ASSIGN_CONSTRAINTS { cons, .. } => super::lower_eq::dt_constraints(cons),
            _ => Vec::new(),
        })
        .collect();
    let mut ctx = FnCtx::new_native(sim.clone());
    crate::Codegen::lower::c_systems::emit_check_constraints(&mut ctx, index, &cons)?;
    let (locals, ops) = ctx.finish_native();
    Ok(Job {
        result: Some(VTy::I32),
        ..Job::equation(format!("checkConstraints{index}"), locals, ops)
    })
}

/// The equations of the residual of a casual set, each after its local
/// constraints (`functionExtraResidualsPreBody`).
fn emit_casual_equations(
    ctx: &mut FnCtx,
    prefix: &str,
    eqs: &[metamodelica::Ref<SimCode::SimEqSystem>],
    failed: Option<u32>,
) -> Result<()> {
    use crate::Codegen::lower::c_systems;
    for eq in eqs {
        if let SimCode::SimEqSystem::SES_SIMPLE_ASSIGN_CONSTRAINTS { cons, .. } = &**eq {
            c_systems::emit_local_constraints(ctx, &super::lower_eq::dt_constraints(cons), failed)?;
        }
        emit_system_equation(ctx, prefix, eq)?;
    }
    Ok(())
}

/// Which set of a dynamically torn system a nonlinear system is.
#[derive(Clone, Copy, PartialEq)]
enum Torn {
    No,
    /// Its equation function returns an `int`, for `strictTearingFunctionCall`.
    Strict,
    /// The casual set of the strict set of this equation index.
    Casual(i32),
}

/// The functions of a nonlinear system, or of one set of a dynamically torn
/// one: the equation function, `residualFunc<index>` (of a casual set
/// `residualFuncConstraints<index>`) with its body, `getIterationVarsNLS<index>`,
/// and of a casual set `checkConstraints<index>`.
fn lower_nonlinear(sim: &SimCtx, prefix: &str, nls: &SimCode::NonlinearSystem, torn: Torn) -> Result<Vec<Job>> {
    use crate::Codegen::lower::c_systems;
    use we::Instruction as I;
    const NOT_LOWERED: &str = "Codegen: nonlinear system of this form is not lowered";
    let index = nls.index;
    let system = u32::try_from(nls.indexNonLinearSystem).map_err(|_| NOT_LOWERED)?;
    let crefs: Vec<metamodelica::Ref<DAE::ComponentRef>> = lst(&nls.crefs).cloned().collect();
    let (eqs, residuals) = system_parts(&nls.eqs, sim.c_data.is_resizable())?;
    let mut ctx = FnCtx::new_native(sim.clone());
    let mut jobs = Vec::new();
    let checks = format!("checkConstraints{index}");
    let equation = match torn {
        Torn::No => {
            c_systems::emit_nls_equation(&mut ctx, index, system, &crefs)?;
            let (locals, ops) = ctx.finish_native();
            Job::equation(format!("{prefix}_eqFunction_{index}"), locals, ops)
        }
        Torn::Strict => strict_equation(ctx, format!("{prefix}_eqFunction_{index}"), |ctx| {
            c_systems::emit_nls_equation(ctx, index, system, &crefs)
        })?,
        Torn::Casual(strict) => {
            let strict_fn = format!("{prefix}_eqFunction_{strict}");
            c_systems::emit_nls_casual_equation(&mut ctx, (index, system), (strict, &strict_fn), &checks, &crefs)?;
            let (locals, ops) = ctx.finish_native();
            jobs.push(check_constraints(sim, index, &nls.eqs)?);
            Job::equation(format!("{prefix}_eqFunction_{index}"), locals, ops)
        }
    };

    let body = format!("{prefix}_residualFunc{index}_body");
    let mut split = Split::new(body.clone());
    let mut ctx = FnCtx::new_native_params(sim.clone(), 4);
    let casual = matches!(torn, Torn::Casual(_));
    // `return 1` of a local constraint of the casual set.
    let failed = casual.then(|| ctx.alloc_temp(VTy::I32));
    // A system that is one inverse algorithm has no residual equations.
    let inverse = match lst(&nls.eqs).map(|eq| &**eq).collect::<Vec<_>>()[..] {
        [SimCode::SimEqSystem::SES_INVERSE_ALGORITHM { knownOutputCrefs, .. }] => {
            Some(lst(knownOutputCrefs).cloned().collect::<Vec<_>>())
        }
        _ => None,
    };
    let equations = |ctx: &mut FnCtx, split: &mut Split| match (&inverse, failed) {
        (Some(known), _) => c_systems::emit_inverse_algorithm(ctx, known, crefs.len(), |ctx| {
            emit_system_equations(ctx, split, prefix, &eqs)
        }),
        (None, Some(failed)) => emit_casual_equations(ctx, prefix, &eqs, Some(failed)),
        (None, None) => emit_system_equations(ctx, split, prefix, &eqs),
    };
    c_systems::emit_residual(&mut ctx, &mut split, index, true, &crefs, equations, &residuals)?;
    let result = failed.map(|failed| {
        ctx.emit(I::LocalGet(failed));
        VTy::I32
    });
    let (locals, ops) = ctx.finish_native();
    let residual_body = Job {
        name: body.clone(),
        params: vec![VTy::Ptr; 4],
        result,
        locals,
        ops,
        agg: None,
    };
    let residual = Job {
        name: match casual {
            true => format!("residualFuncConstraints{index}"),
            false => format!("residualFunc{index}"),
        },
        params: vec![VTy::Ptr; 4],
        result,
        locals: Vec::new(),
        ops: c_systems::residual_entry_with(body, None, result),
        agg: None,
    };

    let mut ctx = FnCtx::new_native(sim.clone());
    c_systems::emit_nls_iteration_vars(&mut ctx, &crefs)?;
    let (locals, ops) = ctx.finish_native();
    let iteration_vars = Job::equation(format!("getIterationVarsNLS{index}"), locals, ops);
    jobs.extend(Job::split_off(split, 4));
    jobs.extend([equation, residual_body, residual, iteration_vars]);
    Ok(jobs)
}

/// `residualFuncColumn<index>` and its body, if the system has it.
fn lower_residual_column(
    sim: &SimCtx,
    prefix: &str,
    nls: &SimCode::NonlinearSystem,
    sim_code: &metamodelica::Ref<SimCode::SimCode>,
) -> Result<Vec<Job>> {
    use crate::Codegen::lower::c_systems;
    use openmodelica_codegen_util::SimCodeCodegenUtil;
    let Some(groups) = SimCodeCodegenUtil::residual_column_groups(nls, sim_code)? else {
        return Ok(Vec::new());
    };
    let index = nls.index;
    let crefs: Vec<metamodelica::Ref<DAE::ComponentRef>> = lst(&nls.crefs).cloned().collect();
    let (eqs, residuals) = system_parts(&nls.eqs, false)?;
    let inner: Vec<_> = eqs
        .iter()
        .filter_map(|eq| match &**eq {
            SimCode::SimEqSystem::SES_SIMPLE_ASSIGN { cref, .. } => Some(cref.clone()),
            _ => None,
        })
        .collect();
    let mut ctx = FnCtx::new_native_params(sim.clone(), c_systems::RESIDUAL_COLUMN_PARAMS as u32);
    let equation = |ctx: &mut FnCtx, k: usize| emit_system_equation(ctx, prefix, &eqs[k]);
    c_systems::emit_residual_column(&mut ctx, index, &groups, &crefs, &inner, equation, &residuals)?;
    let (locals, ops) = ctx.finish_native();
    let body = format!("{prefix}_residualFuncColumn{index}_body");
    let entry = c_systems::residual_column_entry(body.clone());
    let job = |name: String, params: usize, locals, ops| Job {
        name,
        params: vec![VTy::Ptr; params],
        result: None,
        locals,
        ops,
        agg: None,
    };
    Ok(vec![
        job(body, c_systems::RESIDUAL_COLUMN_PARAMS, locals, ops),
        job(format!("residualFuncColumn{index}"), 4, Vec::new(), entry),
    ])
}

#[derive(Default)]
struct Compiled {
    /// The equations whose functions compiled.
    done: Vec<i32>,
    declined: Declined,
    /// The groups that did not compile, and why.
    failed: Vec<(i32, String)>,
    /// Time spent in Cranelift and writing the objects.
    busy: std::time::Duration,
    objects: Vec<String>,
    /// The object files that could not be written.
    unwritten: Vec<String>,
    /// How many [`Work`]s compiled.
    defined: usize,
}

impl Compiled {
    fn merge(&mut self, other: Compiled) {
        self.done.extend(other.done);
        self.failed.extend(other.failed);
        self.objects.extend(other.objects);
        self.unwritten.extend(other.unwritten);
        self.defined += other.defined;
        self.busy += other.busy;
        for (why, n) in other.declined {
            *self.declined.entry(why).or_default() += n;
        }
    }

    /// Fails if a file could not be written, and keeps its name for [`compile`].
    fn written(self) -> Result<Compiled> {
        if self.unwritten.is_empty() {
            return Ok(self);
        }
        UNWRITTEN.with_borrow_mut(|u| u.extend(self.unwritten));
        Err("Codegen: cannot write the compiled code")
    }
}

pub(super) enum Work {
    Function(Job),
    /// The functions of the equation with this index: all or none.
    Group(i32, Vec<Job>),
    /// The same for functions that run once: compiled as with -O0.
    Once(i32, Vec<Job>),
    /// Data with this name and size: zero but for these fields at their
    /// offsets; writable or constant.
    Struct(String, usize, Vec<(usize, Field)>, bool),
}

impl Work {
    /// About what it costs to compile.
    fn weight(&self) -> usize {
        match self {
            Work::Function(job) => job.ops.len(),
            Work::Group(_, jobs) => jobs.iter().map(|j| j.ops.len()).sum(),
            Work::Once(_, jobs) => jobs.iter().map(|j| j.ops.len()).sum::<usize>() / 8,
            Work::Struct(_, _, fields, _) => fields.len(),
        }
    }
}

/// The constant `name`: a word for each of `entries`, NULL for `None`.
pub(super) fn word_table(name: String, entries: Vec<Option<Field>>) -> Work {
    let word = crate::Codegen::lower::c_layout::ptr_size() as usize;
    let size = word * entries.len().max(1);
    let fields = entries
        .into_iter()
        .enumerate()
        .filter_map(|(i, f)| f.map(|f| (word * i, f)))
        .collect();
    Work::Struct(name, size, fields, false)
}

/// Compile `jobs` on `threads` threads, one object file `<file><k>.o` for each.
fn run_workers(prefix: &str, file: &str, threads: usize, jobs: impl Iterator<Item = Work>) -> Result<Compiled> {
    run_workers_with(prefix, file, threads, |sink| jobs.for_each(sink))
}

/// [`run_workers`] of what `produce` gives its sink. One thread compiles each
/// job when it is made, so only one is kept.
fn run_workers_with(
    prefix: &str,
    file: &str,
    threads: usize,
    produce: impl FnOnce(&mut dyn FnMut(Work)),
) -> Result<Compiled> {
    if WASM.with_borrow(Option::is_some) {
        let mut w = Worker {
            module: Backend::Wasm,
            #[cfg(feature = "native")]
            stem: String::new(),
            #[cfg(feature = "native")]
            ext: "",
            #[cfg(feature = "llvm")]
            ops: 0,
            once: None,
            made: Compiled::default(),
        };
        produce(&mut |j| w.compile(j));
        return Ok(w.made);
    }
    let c = NATIVE_TARGET.get();
    let (layouts, machine) = (crate::Codegen::lower::c_layout::current(), super::machine::current());
    if threads == 1 {
        let mut w = Worker::new(prefix, format!("{file}0"), c)?;
        produce(&mut |j| w.compile(j));
        let made = w.finish()?.written()?;
        COMPILED_HERE.set(COMPILED_HERE.get() + made.busy);
        return Ok(made);
    }
    let results: Vec<Result<Compiled>> = {
        std::thread::scope(|s| {
            let mut senders = Vec::new();
            let mut handles = Vec::new();
            for k in 0..threads {
                let (tx, rx) = std::sync::mpsc::sync_channel::<Vec<Work>>(2);
                senders.push(tx);
                handles.push(s.spawn(move || {
                    use crate::Codegen::lower::c_layout::with_target;
                    with_target(layouts, || {
                        super::machine::with_machine(machine, || {
                            let mut w = Worker::new(prefix, format!("{file}{k}"), c)?;
                            for batch in rx {
                                batch.into_iter().for_each(|j| w.compile(j));
                            }
                            w.finish()
                        })
                    })
                }));
            }
            let mut batch = Vec::with_capacity(BATCH);
            let mut weight = 0;
            let mut load = vec![0usize; threads];
            let mut send = |batch: Vec<Work>, weight: usize| {
                let k = (0..threads).min_by_key(|&k| load[k]).unwrap_or(0);
                load[k] += weight;
                // A worker that failed to start has dropped its receiver.
                let _ = senders[k].send(batch);
            };
            produce(&mut |job| {
                weight += job.weight();
                batch.push(job);
                if batch.len() == BATCH || weight >= BATCH_OPS {
                    send(
                        core::mem::replace(&mut batch, Vec::with_capacity(BATCH)),
                        core::mem::take(&mut weight),
                    );
                }
            });
            if !batch.is_empty() {
                send(batch, weight);
            }
            drop(senders);
            handles
                .into_iter()
                .map(|h| h.join().unwrap_or(Err("Codegen: a worker thread failed")))
                .collect()
        })
    };
    let mut all = Compiled::default();
    for r in results {
        all.merge(r?);
    }
    all.written()
}

/// A C string as a field of a [`Work::Struct`].
fn c_string(text: String) -> Field {
    let mut bytes = text.into_bytes();
    bytes.push(0);
    Field::Bytes(bytes, 1)
}

/// Translates functions into one object file.
enum Backend {
    #[cfg(feature = "native")]
    Native(clif::NativeModule),
    #[cfg(feature = "native")]
    C(c_src::CModule),
    #[cfg(all(feature = "llvm", not(target_arch = "wasm32")))]
    Llvm(llvm::LlvmModule),
    /// The module in [`WASM`].
    Wasm,
}

impl Backend {
    fn define(&mut self, functions: &[Def]) -> Result<()> {
        match self {
            #[cfg(feature = "native")]
            Backend::Native(m) => m.define(functions),
            #[cfg(feature = "native")]
            Backend::C(m) => m.define(functions),
            #[cfg(all(feature = "llvm", not(target_arch = "wasm32")))]
            Backend::Llvm(m) => m.define(functions),
            Backend::Wasm => WASM.with_borrow_mut(|m| m.as_mut().ok_or(NO_MODULE)?.define(functions)),
        }
    }

    fn define_struct(&mut self, name: &str, size: usize, fields: &[(usize, Field)], writable: bool) -> Result<()> {
        match self {
            #[cfg(feature = "native")]
            Backend::Native(m) => m.define_struct(name, size, fields, writable),
            #[cfg(feature = "native")]
            Backend::C(m) => m.define_struct(name, size, fields, writable),
            #[cfg(all(feature = "llvm", not(target_arch = "wasm32")))]
            Backend::Llvm(m) => m.define_struct(name, size, fields, writable),
            Backend::Wasm => {
                WASM.with_borrow_mut(|m| m.as_mut().ok_or(NO_MODULE)?.define_struct(name, size, fields, writable))
            }
        }
    }
}

const NO_MODULE: &str = "Codegen: no module (internal error)";

pub(super) use crate::Codegen::lower::c_systems::PER_PART;

/// Export `name` from the model module of wasm-jit, for a module that calls it
/// by name.
pub(super) fn export(name: &str) {
    WASM.with_borrow_mut(|m| {
        if let Some(m) = m.as_mut() {
            m.export(name);
        }
    });
}

struct Worker {
    module: Backend,
    /// The path of the files without extension.
    #[cfg(feature = "native")]
    stem: String,
    #[cfg(feature = "native")]
    ext: &'static str,
    #[cfg(feature = "llvm")]
    ops: usize,
    /// For [`Work::Once`].
    once: Option<Box<Worker>>,
    made: Compiled,
}

impl Worker {
    /// [`Work::Once`] in files of its own.
    fn compile_once(&mut self, index: i32, jobs: Vec<Job>) {
        let work = Work::Group(index, jobs);
        #[cfg(feature = "llvm")]
        {
            let machine = super::machine::Machine {
                opt: 0,
                ..super::machine::current()
            };
            let (once, stem) = (&mut self.once, &self.stem);
            super::machine::with_machine(machine, || {
                if once.is_none() {
                    *once = Worker::new(stem, format!("{stem}_once"), Target::Llvm)
                        .ok()
                        .map(Box::new);
                }
                match once {
                    Some(worker) => worker.compile(work),
                    None => self.made.failed.push((index, "no LLVM module".into())),
                }
            });
        }
        #[cfg(not(feature = "llvm"))]
        self.compile(work);
    }

    /// A worker for the object files `<stem>*`, or for its C source.
    #[cfg(feature = "native")]
    fn new(prefix: &str, stem: String, target: Target) -> Result<Self> {
        let (module, ext) = match target {
            Target::C => (Backend::C(c_src::CModule::new()), ".c"),
            #[cfg(feature = "llvm")]
            Target::Llvm => (
                Backend::Llvm(llvm::LlvmModule::new(prefix)?),
                super::machine::current().object_ext(),
            ),
            #[cfg(not(feature = "llvm"))]
            Target::Llvm => return Err("Codegen: this omc build has no LLVM"),
            _ => (
                Backend::Native(clif::NativeModule::new(prefix)?),
                super::machine::current().object_ext(),
            ),
        };
        Ok(Worker {
            module,
            stem,
            ext,
            #[cfg(feature = "llvm")]
            ops: 0,
            once: None,
            made: Compiled::default(),
        })
    }

    #[cfg(not(feature = "native"))]
    fn new(_prefix: &str, _stem: String, _target: Target) -> Result<Self> {
        Err("this omc build has neither cranelift nor C.new")
    }

    fn compile(&mut self, work: Work) {
        let mut work = match work {
            Work::Once(index, jobs) => return self.compile_once(index, jobs),
            work => work,
        };
        let t = openmodelica_wasi::Instant::now();
        let data_off = crate::Codegen::lower::c_arrays::data_off();
        // wasm has no fused multiply-add.
        let fuse = !matches!(self.module, Backend::Wasm) && super::machine::current().fuse;
        let prepare = |job: &mut Job| {
            super::scalar_arrays::scalarize(job, data_off);
            super::peephole::simplify(job, fuse);
        };
        match &mut work {
            Work::Function(job) => prepare(job),
            Work::Group(_, jobs) | Work::Once(_, jobs) => jobs.iter_mut().for_each(prepare),
            Work::Struct(..) => {}
        }
        if std::env::var("OMC_NATIVE_STATS").is_ok_and(|v| v == "2") {
            let jobs: Vec<&Job> = match &work {
                Work::Function(job) => vec![job],
                Work::Group(_, jobs) | Work::Once(_, jobs) => jobs.iter().collect(),
                Work::Struct(..) => Vec::new(),
            };
            for job in jobs.into_iter().filter(|j| j.ops.len() > 100_000) {
                eprintln!("Codegen:   large function {}: {} operations", job.name, job.ops.len());
            }
        }
        fn parts(job: &Job) -> Def<'_> {
            Def {
                name: &job.name,
                params: &job.params,
                result: job.result,
                locals: &job.locals,
                ops: &job.ops,
                agg: job.agg.as_deref(),
            }
        }
        let (defined, index) = match &work {
            Work::Function(job) => (self.module.define(&[parts(job)]), None),
            Work::Group(index, jobs) | Work::Once(index, jobs) => (
                self.module.define(&jobs.iter().map(parts).collect::<Vec<_>>()),
                Some(*index),
            ),
            Work::Struct(name, size, fields, writable) => {
                (self.module.define_struct(name, *size, fields, *writable), None)
            }
        };
        match defined {
            Ok(()) => {
                self.made.defined += 1;
                self.made.done.extend(index);
            }
            Err(why) => match &work {
                Work::Group(index, _) | Work::Once(index, _) => self.made.failed.push((*index, decline_key(why))),
                Work::Function(job) => {
                    let key = format!("{}: {}", decline_key(why), job.name);
                    *self.made.declined.entry(key).or_default() += 1
                }
                Work::Struct(..) => *self.made.declined.entry(decline_key(why)).or_default() += 1,
            },
        }
        #[cfg(feature = "llvm")]
        self.bound_module(work.weight());
        self.made.busy += t.elapsed();
    }

    /// LLVM keeps a module in memory until it is written: writes one with many
    /// operations and goes on in the next object file.
    #[cfg(feature = "llvm")]
    fn bound_module(&mut self, ops: usize) {
        self.ops += ops;
        if self.ops < 32 * crate::Codegen::lower::c_systems::split_ops() || !matches!(self.module, Backend::Llvm(_)) {
            return;
        }
        if let Ok(next) = llvm::LlvmModule::new(&self.stem) {
            self.ops = 0;
            let full = core::mem::replace(&mut self.module, Backend::Llvm(next));
            self.write(full);
        }
    }

    #[cfg(feature = "native")]
    fn write(&mut self, module: Backend) {
        let file = match self.made.objects.len() + self.made.unwritten.len() {
            0 => format!("{}{}", self.stem, self.ext),
            k => format!("{}_{k}{}", self.stem, self.ext),
        };
        let written = match module {
            Backend::Native(m) => m.write(&file),
            Backend::C(m) => m.write(&file),
            #[cfg(feature = "llvm")]
            Backend::Llvm(m) => m.write(&file),
            Backend::Wasm => Ok(()),
        };
        match written {
            Ok(()) => self.made.objects.push(file),
            Err(_) => self.made.unwritten.push(file),
        }
    }

    fn finish(mut self) -> Result<Compiled> {
        if let Some(once) = self.once.take() {
            let made = once.finish()?;
            // `defined` and `objects` count the files of this worker.
            let mut all = self.finish()?;
            all.merge(made);
            return Ok(all);
        }
        let t = openmodelica_wasi::Instant::now();
        #[cfg(feature = "native")]
        if self.made.defined != 0 {
            let module = core::mem::replace(&mut self.module, Backend::Wasm);
            self.write(module);
        }
        self.made.busy += t.elapsed();
        Ok(self.made)
    }
}

/// A C model indexes its arrays with `SimVar.index`: the layout must put every
/// variable at that position.
/// The sparsity of each algebraic loop with iteration variables of runtime
/// size, by the name of its Jacobian and for a nonlinear system also as
/// `NLS<index>`: its columns in the order of the iteration variables.
fn nls_sym_patterns(
    sim_code: &SimCode::SimCode,
    sizes: &mut SizeParams,
    out: &mut HashMap<String, openmodelica_sim_meta::sym_sparsity::SymPattern>,
) {
    let mut systems = Vec::new();
    if super::native_glue::nonlinear_systems(&sim_code.modelInfo.nonLinearSystems, &mut systems).is_none() {
        return;
    }
    let mut loops: Vec<(
        &metamodelica::Ref<SimCode::JacobianMatrix>,
        Vec<&metamodelica::Ref<DAE::ComponentRef>>,
        Option<i32>,
    )> = Vec::new();
    for nls in systems {
        if let Some(jm) = nls.jacobianMatrix.as_ref() {
            loops.push((jm, lst(&nls.crefs).collect(), Some(nls.index)));
        }
    }
    for ls in super::native_glue::linear_systems(&sim_code.modelInfo.linearSystems) {
        if let Some(jm) = ls.jacobianMatrix.as_ref() {
            loops.push((jm, lst(&ls.vars).map(|v| &v.name).collect(), None));
        }
    }
    let mut types: HashMap<String, metamodelica::Ref<DAE::Type>> = HashMap::default();
    for list in all_var_lists(&sim_code.modelInfo.vars) {
        for sv in lst(list) {
            if let Ok(key) = sim_cref_key(&sv.name) {
                types.insert(key, sv.type_.clone());
            }
        }
    }
    for (jm, crefs, nls) in loops {
        let unknowns: Option<Vec<(String, Vec<Sz>)>> = crefs
            .into_iter()
            .map(|cr| {
                let key = sim_cref_key(cr).ok()?;
                let dims = sizes.dims(types.get(&key)?).ok()?;
                Some((key, dims))
            })
            .collect();
        let Some(unknowns) = unknowns.filter(|u| u.iter().any(|(_, d)| d.iter().any(|x| !x.is_const()))) else {
            continue;
        };
        if let Some(p) = super::sparsity::sym_nls_jac(jm, unknowns, sizes) {
            if let Some(index) = nls {
                out.insert(format!("NLS{index}"), p.pattern.clone());
            }
            out.insert(jm.matrixName.to_string(), p.pattern);
        }
    }
}

/// [`State::jac_dyn`]: `jacobianIndexExp` and the dimensions of each Jacobian
/// variable whose position depends on a size parameter.
#[allow(clippy::type_complexity)]
fn jacobian_positions(
    sim_code: &SimCode::SimCode,
    sizes: &mut SizeParams,
) -> (HashMap<String, (Sz, Vec<Sz>)>, HashMap<String, Sz>) {
    use openmodelica_codegen_util::SimCodeCodegenUtil;
    let mut out = HashMap::default();
    let mut tmp = HashMap::default();
    let mut matrices: Vec<&metamodelica::Ref<SimCode::JacobianMatrix>> = lst(&sim_code.jacobianMatrices).collect();
    let mut systems = Vec::new();
    if super::native_glue::nonlinear_systems(&sim_code.modelInfo.nonLinearSystems, &mut systems).is_some() {
        matrices.extend(systems.iter().filter_map(|nls| nls.jacobianMatrix.as_ref()));
    }
    matrices.extend(
        super::native_glue::linear_systems(&sim_code.modelInfo.linearSystems)
            .into_iter()
            .filter_map(|ls| ls.jacobianMatrix.as_ref()),
    );
    for jm in matrices {
        let Some(table) = jm.crefsHT.as_ref() else { continue };
        if let Some(total) = super::sparsity::jac_tmp_size(jm, sizes).filter(|t| !t.is_const()) {
            tmp.insert(jm.matrixName.to_string(), total);
        }
        let listed = super::nls_jac::jac_listed_vars(jm);
        let vars = lst(&jm.seedVars)
            .chain(lst(&jm.columns).flat_map(|c| lst(&c.columnVars)))
            .chain(listed.iter());
        for var in vars {
            let Ok(found) = SimCodeCodegenUtil::simVarFromHT(var.name.clone(), table) else {
                continue;
            };
            let Ok(index) = SimCodeCodegenUtil::jacobianIndexExp(&found, table.clone()) else {
                continue;
            };
            let Ok(dims) = sizes.dims(&found.type_) else { continue };
            if matches!(&*index, DAE::Exp::ICONST { .. }) && dims.iter().all(|d| d.is_const()) {
                continue;
            }
            let (Ok(key), Ok(index)) = (sim_cref_key(&var.name), sizes.sz_of_exp(&index)) else {
                continue;
            };
            out.insert(key, (index, dims));
        }
    }
    (out, tmp)
}

/// The region, static data entry and element of each variable of a model with
/// resizable arrays, by key.
#[allow(clippy::type_complexity)]
fn static_keys(vars: &SimCodeVar::SimVars, dyns: &DynVars) -> Result<HashMap<String, (CRegion, u32, Option<u32>)>> {
    let mut keys = HashMap::default();
    let real_dyns: Vec<&DynVar> = dyns
        .states
        .iter()
        .chain(&dyns.ders)
        .chain(&dyns.algs)
        .chain(&dyns.discrete_algs)
        .collect();
    let lists: [(Vec<&List<metamodelica::Ref<SimCodeVar::SimVar>>>, Vec<&DynVar>, CRegion); 6] = [
        (
            vec![
                &vars.stateVars,
                &vars.derivativeVars,
                &vars.algVars,
                &vars.discreteAlgVars,
            ],
            real_dyns,
            CRegion::RealVars,
        ),
        (
            vec![&vars.paramVars],
            dyns.params.iter().collect(),
            CRegion::RealParameter,
        ),
        (
            vec![&vars.intAlgVars],
            dyns.int_algs.iter().collect(),
            CRegion::IntegerVars,
        ),
        (
            vec![&vars.intParamVars],
            dyns.int_params.iter().collect(),
            CRegion::IntegerParameter,
        ),
        (
            vec![&vars.boolAlgVars],
            dyns.bool_algs.iter().collect(),
            CRegion::BooleanVars,
        ),
        (
            vec![&vars.boolParamVars],
            dyns.bool_params.iter().collect(),
            CRegion::BooleanParameter,
        ),
    ];
    for (lists, dyns, region) in lists {
        let mut count: HashMap<i32, u32> = HashMap::default();
        for sv in lists.iter().flat_map(|l| svs(l)) {
            *count.entry(sv.index).or_default() += 1;
        }
        let mut seen: HashMap<i32, u32> = HashMap::default();
        for sv in lists.iter().flat_map(|l| svs(l)) {
            let entry = u32::try_from(sv.index).map_err(|_| "Codegen: variable without an index")?;
            let k = seen.entry(sv.index).or_default();
            let elem = (count[&sv.index] > 1).then_some(*k);
            *k += 1;
            keys.insert(sim_cref_key(&sv.name)?, (region, entry, elem));
            // the whole array, e.g. for its start values
            if elem.is_some()
                && let Some((base, _)) = crate::Codegen::lower::array_ref_of(&sv.name)?
            {
                keys.entry(base).or_insert((region, entry, None));
            }
        }
        for dv in dyns {
            let entry = u32::try_from(dv.sv.index).map_err(|_| "Codegen: variable without an index")?;
            keys.insert(sim_cref_key(&dv.sv.name)?, (region, entry, None));
        }
    }
    Ok(keys)
}

fn check_positions(
    vars: &SimCodeVar::SimVars,
    map: &SimVarMap,
    l: &openmodelica_sim_meta::Layout<u32>,
    scalarized: bool,
) -> Result<HashMap<(CRegion, u32), (u32, Option<u32>)>> {
    let mut entries = HashMap::default();
    for (lists, base, stride, region) in [
        (
            &[
                &vars.stateVars,
                &vars.derivativeVars,
                &vars.algVars,
                &vars.discreteAlgVars,
            ][..],
            l.real_off,
            8,
            Some(CRegion::RealVars),
        ),
        (&[&vars.paramVars][..], l.rparam_off, 8, Some(CRegion::RealParameter)),
        (&[&vars.intAlgVars][..], l.int_off, 4, Some(CRegion::IntegerVars)),
        (
            &[&vars.intParamVars][..],
            l.iparam_off,
            4,
            Some(CRegion::IntegerParameter),
        ),
        (&[&vars.boolAlgVars][..], l.bool_off, 4, Some(CRegion::BooleanVars)),
        (
            &[&vars.boolParamVars][..],
            l.bparam_off,
            4,
            Some(CRegion::BooleanParameter),
        ),
        (&[&vars.extObjVars][..], l.eobj_off, 4, None),
        (&[&vars.stringAlgVars][..], l.str_off, 4, None),
        (&[&vars.stringParamVars][..], l.sparam_off, 4, None),
    ] {
        // Without scalarization an array is one entry, and its elements start
        // at `<t>VarsIndex[index]`, the sizes of the entries before it.
        let mut start: HashMap<i32, u32> = HashMap::default();
        let mut sizes = std::collections::BTreeMap::<i32, u32>::new();
        if !scalarized {
            for sv in lists.iter().flat_map(|list| svs(list)) {
                *sizes.entry(sv.index).or_default() += 1;
            }
            let mut pos = 0;
            for (&i, &n) in &sizes {
                start.insert(i, pos);
                pos += n;
            }
        }
        // The new backend can list a variable twice; C's `cref2simvar` finds
        // the last entry.
        let listed = lists
            .iter()
            .flat_map(|list| svs(list))
            .map(|sv| Ok((sim_cref_key(&sv.name)?, sv)))
            .collect::<Result<Vec<_>>>()?;
        let mut last: HashMap<&str, usize> = HashMap::with_capacity_and_hasher(listed.len(), Default::default());
        last.extend(listed.iter().enumerate().map(|(pos, (key, _))| (key.as_str(), pos)));
        let mut seen: HashMap<i32, u32> = HashMap::default();
        for (pos, (key, sv)) in listed.iter().enumerate() {
            if last.get(key.as_str()) != Some(&pos) {
                continue;
            }
            let slot = map.vars.get(key);
            if sv.index < 0 {
                return Err("Codegen: variable without an index");
            }
            let index = match scalarized {
                true => sv.index as u32,
                false => {
                    let k = seen.entry(sv.index).or_default();
                    *k += 1;
                    if let Some(region) = region {
                        let elem = (sizes[&sv.index] > 1).then_some(*k - 1);
                        entries.insert((region, start[&sv.index] + *k - 1), (sv.index as u32, elem));
                    }
                    start[&sv.index] + *k - 1
                }
            };
            if slot.map(|s| s.off) != Some(SimOff::from(base + stride * index)) {
                crate::Codegen::lower::note_decline(|| {
                    format!(
                        "{} at index {index}: {}",
                        sim_cref_key(&sv.name).unwrap_or_default(),
                        slot.map_or("no slot".to_string(), |s| format!("slot {:?}", s.off))
                    )
                });
                return Err("Codegen: the layout and the C variable order differ");
            }
        }
    }
    Ok(entries)
}
