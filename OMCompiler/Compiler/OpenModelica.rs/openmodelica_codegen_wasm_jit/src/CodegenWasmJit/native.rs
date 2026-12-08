//! Native code for the equations of a C or C+Rust model: each equation this can
//! lower becomes `<prefix>_eqFunction_<index>` in an object file
//! `<prefix>_native<k>.o`, and the C templates declare those functions instead
//! of defining them. Where the templates call such equations one after the other,
//! they call one function `<prefix>_eqRun_<n>` instead, which [`finish`] writes
//! to `<prefix>_native_run<k>.o`: the C compiler inlines its equation functions
//! into their callers, and this stands in for that.

use super::*;
use crate::CodegenWasmJitFunctions::c_data::{
    Absent, CContext, CData, CRegion, ERROR_STATE, LAMBDA_OFF, SAMPLES_OFF, SKIP_START_OFF, TERMINAL_OFF, abi,
};
use crate::CodegenWasmJitFunctions::{CAggSig, CFn, Op, VTy, mem_arg};

/// The equations compiled, and the object files `<fileNamePrefix>_native<k>.o`
/// that hold them.
pub(super) fn compile(sim_code: &SimCode::SimCode, prefix: &str, guid: &str, linearization: &str) -> Result<Native> {
    STATE.with(|s| s.borrow_mut().take());
    crate::CodegenWasmJitFunctions::set_record_decls(&sim_code.recordDecls)?;
    super::native_glue::take_declined_files();
    let mi = &sim_code.modelInfo;
    let resizable = has_symbolic_dims(&mi.vars);
    if resizable && sim_code.scalarized {
        return Err("CodegenNative: resizable arrays are not lowered with scalarization");
    }
    let sizes = resizable.then(crate::CodegenWasmJitFunctions::sizes::SizeScope::begin);
    let mut size_params = resizable.then(|| SizeParams::new(&mi.vars)).transpose()?;
    let (vars, array_runs, dyn_vars) = scalarize_sim_vars(&mi.vars, size_params.as_mut())?;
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
    let mut lz = openmodelica_sim_meta::Layout::<Sz>::build(resizable_counts(&counts, &dyn_vars), flags);
    if resizable {
        use crate::CodegenWasmJitFunctions::c_data::resizable_start;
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
    let (mut var_map, _, _) = build_var_map(&vars, &array_runs, &layout, &lz, &dyn_vars, true)?;
    var_map.generic_calls = Arc::new(
        lst(&sim_code.generic_loop_calls)
            .map(|c| (super::equations::generic_call_index(c), c.clone()))
            .collect(),
    );
    let entries = match resizable {
        false => check_positions(&vars, &var_map, &l32, sim_code.scalarized)?,
        true => HashMap::default(),
    };

    let n_samples = collect_samples(&sim_code.timeEvents)?.len() as u32;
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
            let off = var_map
                .vars
                .get(key)
                .map(|slot| slot.off)
                .ok_or("CodegenNative: a size parameter is not a variable")?;
            let off = crate::CodegenWasmJitFunctions::sizes::plain_off(off)
                .map_err(|_| "CodegenNative: a size parameter after a resizable Integer parameter")?;
            let (region, off) = c_data.resolve(off)?;
            c_data.size_params.push((region, off, derived));
        }
    }
    c_data.functions = Arc::new(
        lst(&mi.functions)
            .enumerate()
            .filter_map(|(i, f)| {
                let (key, mut cf) = crate::CodegenWasmJitFunctions::c_runtime::c_function(f)?;
                cf.index = i as i32;
                Some((key, cf))
            })
            .collect(),
    );
    let sim = SimCtx {
        c_data: Some(Arc::new(c_data)),
        terminate_off: Absent::Terminate.off(),
        terminal_off: TERMINAL_OFF.into(),
        term_info_off: Absent::TerminateInfo.off(),
        nls_fail_off: Absent::NlsFail.off(),
        n_samples,
        sample_active_off: SAMPLES_OFF.into(),
        relations_off: Absent::Relations.off(),
        rel_fresh_off: Absent::Relations.off(),
        stored_rel_off: Absent::Relations.off(),
        relations_pre_off: Absent::Relations.off(),
        rel_settled_off: Absent::Relations.off(),
        rel_outside_off: Absent::Relations.off(),
        mark_rel_outside_off: Absent::Relations.off(),
        n_relations: mi.varInfo.numRelations.max(0) as u32,
        mathevents_off: Absent::MathEvents.off(),
        n_mathevents: 0,
        lambda_off: LAMBDA_OFF.into(),
        skip_start_off: SKIP_START_OFF.into(),
        old_real: None,
        zctol_off: Absent::ZcTolerance.off(),
        zc_pre_off: Absent::ZeroCrossingsPre.off(),
        clock_fire_off: Absent::ClockFire.off(),
        prof: None,
        checked_divisors: checked_divisors(sim_code)?,
        ..sim_ctx(&var_map)
    };
    let sim = match &sim_code.daeModeData {
        Some(dae) => SimCtx {
            vars: sim.vars.with_overlay(super::native_glue::dae_slots(dae)?),
            ..sim
        },
        None => sim,
    };

    let mut state = State {
        prefix: prefix.to_string(),
        file_prefix: sim_code.fileNamePrefix.to_string(),
        sim,
        array_runs,
        eqs: HashMap::default(),
        threads: openmodelica_util::Config::noProc()?.max(1) as usize,
        _sizes: sizes,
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
        &sim_code.parameterEquations,
        &sim_code.removedEquations,
        &sim_code.algorithmAndEquationAsserts,
    ];
    let mut nested = Vec::new();
    for eq in lists.into_iter().flat_map(lst) {
        with_nested(eq, &mut nested);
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
    let by_name: HashMap<String, FnInfo> = HashMap::default();
    let mut literals = Literals::default();
    let mut seen: HashSet<i32> = HashSet::default();
    let mut declined: Declined = Default::default();
    let mut lowered: HashMap<i32, metamodelica::Ref<SimCode::SimEqSystem>> = HashMap::default();
    let start = std::time::Instant::now();
    let mut lowering = std::time::Duration::ZERO;
    // The lowering reads compiler state that belongs to this thread; only the
    // translation to machine code runs on the workers.
    let mut lower = |eq: &metamodelica::Ref<SimCode::SimEqSystem>,
                     context: CContext,
                     clock: Option<(u32, u32)>|
     -> Option<Work> {
        use SimCode::SimEqSystem as E;
        let index = match &**eq {
            // In another context only the assignments are lowered, in a
            // clocked partition also algorithms and array calls.
            other
                if context != CContext::Simulation
                    && !matches!(other, E::SES_SIMPLE_ASSIGN { .. })
                    && !(clock.is_some()
                        && matches!(
                            other,
                            E::SES_ALGORITHM { .. } | E::SES_ARRAY_CALL_ASSIGN { .. } | E::SES_IFEQUATION { .. }
                        )) =>
            {
                *declined
                    .entry(format!("kind {} outside the simulation context", eq_kind_name(other)))
                    .or_default() += 1;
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
            E::SES_LINEAR {
                lSystem,
                alternativeTearing: None,
                ..
            } => lSystem.index,
            // Parts of a system, and other names of an equation.
            E::SES_RESIDUAL { .. } | E::SES_FOR_RESIDUAL { .. } | E::SES_ALIAS { .. } => return None,
            other => {
                *declined.entry(format!("kind {}", eq_kind_name(other))).or_default() += 1;
                return None;
            }
        };
        if !seen.insert(index) {
            return None;
        }
        let t = std::time::Instant::now();
        let made = match &**eq {
            E::SES_NONLINEAR { nlSystem, .. } => lower_nonlinear(&state.sim, &by_name, &mut literals, prefix, nlSystem)
                .map(|jobs| Work::Group(index, with_closures(jobs))),
            E::SES_LINEAR { lSystem, .. } => lower_linear(&state.sim, &by_name, &mut literals, prefix, lSystem)
                .map(|jobs| Work::Group(index, with_closures(jobs))),
            _ => {
                let sim = SimCtx {
                    c_context: context,
                    c_clock: clock,
                    ..state.sim.clone()
                };
                let mut ctx = FnCtx::new_native(sim, &by_name, &mut literals);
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
                // A run is in the simulation context.
                if context == CContext::Simulation {
                    lowered.insert(index, eq.clone());
                }
                Some(work)
            }
            Err(why) => {
                *declined.entry(decline_key(why)).or_default() += 1;
                None
            }
        }
    };
    let jobs = candidates.filter_map(|(eq, context, clock)| lower(eq, context, clock));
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
    let mut native = Native {
        eqs: made.done,
        objects: made.objects,
        files: Vec::new(),
        functions: Vec::new(),
        missing: Vec::new(),
    };
    let (unit_text, unit) = include_unit(sim_code)?;
    if let Some(text) = unit_text {
        let file = format!("{}_includes.c", state.file_prefix);
        std::fs::write(&file, text).map_err(|_| "CodegenNative: cannot write the unit of the Include code")?;
        native.objects.push(format!("{}_includes.o", state.file_prefix));
    }
    let (functions, objects, fn_declined) = native_functions(sim_code, &state, &by_name, &mut literals, &unit)?;
    native.functions = functions;
    native.objects.extend(objects);
    if fn_declined.is_empty() {
        native.files.push("_functions.c");
    }
    if let Some(objects) = native_records(sim_code, &state, &by_name, &mut literals)? {
        native.objects.extend(objects);
        native.files.push("_records.c");
    }
    let (mut work, files) = super::native_glue::glue(
        sim_code,
        prefix,
        guid,
        linearization,
        &state,
        &done,
        &by_name,
        &mut literals,
    );
    work.extend(with_closures(Vec::new()).into_iter().map(Work::Function));
    if !work.is_empty() {
        let glue = run_workers(
            prefix,
            &format!("{}_native_glue", state.file_prefix),
            state.threads,
            work.into_iter(),
        )?;
        if glue.declined.values().sum::<usize>() != 0 {
            if std::env::var_os("OMC_NATIVE_STATS").is_some() {
                for why in glue.declined.keys() {
                    eprintln!("CodegenNative:   failed: {why}");
                }
            }
            return Err("CodegenNative: a function of a native file did not compile (internal error)");
        }
        native.objects.extend(glue.objects);
        native.files.extend(files);
    }
    native.missing = missing_parts(prefix, &native.files, &declined, &fn_declined);
    STATE.with(|s| *s.borrow_mut() = Some(state));
    Ok(native)
}

/// The C files of the makefile (`CodegenC.tpl:simulationMakefile`).
const C_FILES: [&str; 20] = [
    ".c",
    "_functions.c",
    "_records.c",
    "_01exo.c",
    "_02nls.c",
    "_03lsy.c",
    "_04set.c",
    "_05evt.c",
    "_06inz.c",
    "_07dly.c",
    "_08bnd.c",
    "_09alg.c",
    "_10asr.c",
    "_11mix.c",
    "_12jac.c",
    "_13opt.c",
    "_14lnz.c",
    "_15syn.c",
    "_16dae.c",
    "_18spd.c",
];

/// What keeps a C file of the model, one line each; empty when the model is
/// all native code.
fn missing_parts(prefix: &str, files: &[&'static str], equations: &Declined, functions: &Declined) -> Vec<String> {
    let declined = super::native_glue::take_declined_files();
    let mut missing = Vec::new();
    for file in C_FILES.into_iter().filter(|f| !files.contains(f)) {
        let why = declined
            .iter()
            .find(|(f, _)| f == file)
            .map_or("not lowered", |(_, why)| why.as_str());
        missing.push(format!("{prefix}{file}: {why}"));
    }
    if !missing.is_empty() {
        for (why, n) in equations {
            missing.push(format!("{n} equations: {why}"));
        }
        for (why, n) in functions {
            missing.push(format!("{n} functions: {why}"));
        }
    }
    missing
}

/// The unit that compiles the code of the `Include` annotations, as wasm-jit
/// does, with the wrappers native code calls: `omc_ext_call_<name>` for a
/// function the code defines, `omc_ext_rec_<name>` for one whose records go in
/// a struct an `Include` defines. `None` without such code.
fn include_unit(
    sim_code: &SimCode::SimCode,
) -> Result<(Option<String>, crate::CodegenWasmJitFunctions::c_external::IncludeUnit)> {
    use crate::CodegenWasmJitFunctions::c_external::{IncludeUnit, declares_only};
    use openmodelica_wasm_jit::model::{INCLUDE_PREAMBLE, ext_c_type, ext_param_types, ext_wrappers};
    let mut unit = IncludeUnit {
        structs: crate::CodegenWasmJitFunctions::c_records::include_structs(&sim_code.recordDecls)?,
        ..Default::default()
    };
    let mut sigs = Vec::new();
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
        let Ok(sig) = crate::CodegenWasmJitFunctions::external_import_sig(f) else {
            continue;
        };
        if !(&**includes).into_iter().all(|inc| declares_only(inc)) {
            coded.push(sig.clone());
        }
        sigs.push(sig);
    }
    let structs = crate::CodegenWasmJitFunctions::external_struct_sources(&sim_code.recordDecls, &sigs)?;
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

/// The functions and descriptions of `_records.c` as native code, all or
/// none: the objects, or `None` to keep the C file.
fn native_records(
    sim_code: &SimCode::SimCode,
    state: &State,
    by_name: &HashMap<String, FnInfo>,
    literals: &mut Literals,
) -> Result<Option<Vec<String>>> {
    use crate::CodegenWasmJitFunctions::c_records;
    let stats = std::env::var_os("OMC_NATIVE_STATS").is_some();
    let callable = state
        .sim
        .c_data
        .as_ref()
        .map(|c| c.functions.clone())
        .ok_or("CodegenNative: no C data (internal error)")?;
    let file = match c_records::record_file(&sim_code.recordDecls, &callable, by_name, literals) {
        Ok(file) => file,
        Err(why) => {
            let why = decline_key(why);
            if stats {
                eprintln!("CodegenNative: {}: records stay C: {why}", state.prefix);
            }
            super::native_glue::glue_declined(&state.prefix, "_records.c", &why);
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
            &format!("{}_native_rec", state.file_prefix),
            state.threads,
            std::iter::once(Work::Group(0, jobs)),
        )?;
        if made.done.is_empty() {
            if stats {
                for why in made.declined.keys() {
                    eprintln!("CodegenNative: {}: records stay C: {why}", state.prefix);
                }
            }
            return Ok(None);
        }
        objects.extend(made.objects);
    }
    let mut tables = Vec::new();
    for (name, names) in file.field_tables {
        tables.push(Work::Pointers(name, names.into_iter().map(Pointee::Str).collect()));
    }
    for (symbol, enc, orig, fields) in file.descs {
        tables.push(Work::Pointers(
            symbol,
            vec![Pointee::Str(enc), Pointee::Str(orig), Pointee::Symbol(fields)],
        ));
    }
    if !tables.is_empty() {
        let made = run_workers(
            &state.prefix,
            &format!("{}_native_desc", state.file_prefix),
            1,
            tables.into_iter(),
        )?;
        if made.declined.values().sum::<usize>() != 0 {
            return Err("CodegenNative: a record description did not compile (internal error)");
        }
        objects.extend(made.objects);
    }
    if stats {
        eprintln!("CodegenNative: {}: records native", state.prefix);
    }
    Ok(Some(objects))
}

/// What [`compile`] made: the native equations, the object files, the
/// suffixes of the files of the C templates that are native as a whole, and the
/// C names of the native Modelica functions.
pub(super) struct Native {
    pub(super) eqs: Vec<i32>,
    pub(super) objects: Vec<String>,
    pub(super) files: Vec<&'static str>,
    pub(super) functions: Vec<String>,
    /// What keeps C code in the model, see [`missing_parts`].
    pub(super) missing: Vec<String>,
}

/// The Modelica functions of `_functions.c` that can be native code: their C
/// names, the objects and why the others are not.
fn native_functions(
    sim_code: &SimCode::SimCode,
    state: &State,
    by_name: &HashMap<String, FnInfo>,
    literals: &mut Literals,
    unit: &crate::CodegenWasmJitFunctions::c_external::IncludeUnit,
) -> Result<(Vec<String>, Vec<String>, Declined)> {
    use crate::CodegenWasmJitFunctions::{c_external, c_functions};
    let mi = &sim_code.modelInfo;
    let callable = state
        .sim
        .c_data
        .as_ref()
        .map(|c| c.functions.clone())
        .ok_or("CodegenNative: no C data (internal error)")?;
    let mut names = Vec::new();
    let mut jobs = Vec::new();
    let mut declined: Declined = Default::default();
    for f in lst(&mi.functions) {
        let made = match &**f {
            SimCodeFunction::Function::Function::EXTERNAL_FUNCTION { .. } => {
                c_external::compile_native_external(f, &callable, by_name, literals, unit)
            }
            _ => c_functions::compile_native_function(f, &callable, by_name, literals).map(|nf| vec![nf]),
        };
        let closures = crate::CodegenWasmJitFunctions::c_closures::take();
        let made = made.map(|mut nfs| {
            nfs.extend(closures);
            nfs
        });
        match made {
            Ok(nfs) => {
                let name = nfs[0].name.clone();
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
                jobs.push(Work::Group(names.len() as i32, group));
                names.push(name);
            }
            Err(why) => {
                let key = format!(
                    "{}: {}",
                    decline_key(why),
                    crate::CodegenWasmJitFunctions::function_path(f)
                );
                *declined.entry(key).or_default() += 1
            }
        }
    }
    let made = run_workers(
        &state.prefix,
        &format!("{}_native_fn", state.file_prefix),
        state.threads,
        jobs.into_iter(),
    )?;
    for (why, n) in made.declined {
        *declined.entry(why).or_default() += n;
    }
    if std::env::var_os("OMC_NATIVE_STATS").is_some() {
        eprintln!(
            "CodegenNative: {}: {} functions compiled",
            state.prefix,
            made.done.len()
        );
        for (why, n) in &declined {
            eprintln!("CodegenNative:   {n} functions declined: {why}");
        }
    }
    let functions: Vec<String> = made.done.iter().map(|k| names[*k as usize].clone()).collect();
    // `_functions.c` has nothing else that is used when every function is
    // native: native code passes no `boxvar_` or `boxptr_` of it.
    Ok((functions, made.objects, declined))
}

/// `jobs` and the `closure<N>_<f>` functions that their lowering made.
fn with_closures(mut jobs: Vec<Job>) -> Vec<Job> {
    jobs.extend(
        crate::CodegenWasmJitFunctions::c_closures::take()
            .into_iter()
            .map(|nf| Job {
                name: nf.name,
                params: nf.params,
                result: nf.result,
                locals: nf.locals,
                ops: nf.ops,
                agg: nf.agg,
            }),
    );
    jobs
}

/// What [`finish`] needs of [`compile`]'s model.
pub(super) struct State {
    prefix: String,
    file_prefix: String,
    pub(super) sim: SimCtx,
    array_runs: ArrayRuns,
    /// The equations that are native code.
    eqs: HashMap<i32, metamodelica::Ref<SimCode::SimEqSystem>>,
    threads: usize,
    /// The sizes of resizable arrays, which [`finish`] lowers more code with.
    _sizes: Option<crate::CodegenWasmJitFunctions::sizes::SizeScope>,
    /// The sparsity of the Jacobians of runtime size, by matrix name.
    pub(super) sym_patterns: HashMap<String, openmodelica_sim_meta::sym_sparsity::SymPattern>,
    /// The variables of Jacobians whose position is only known at runtime: the
    /// position in their seed, tmp or result vector and their dimensions.
    pub(super) jac_dyn: HashMap<String, (Sz, Vec<Sz>)>,
    /// The number of column variables of these Jacobians, by matrix name.
    pub(super) jac_tmp: HashMap<String, Sz>,
}

thread_local! {
    static STATE: std::cell::RefCell<Option<State>> = const { std::cell::RefCell::new(None) };
}

/// One equation in an equation function: its body, then C's
/// `threadData->lastEquationSolved = index`.
/// The `base_array_t`s of the equation are released at `_return:`, where an
/// error goes too.
pub(super) fn lower_one(ctx: &mut FnCtx, eq: &metamodelica::Ref<SimCode::SimEqSystem>, index: i32) -> Result<()> {
    let nested: HashMap<i32, metamodelica::Ref<SimCode::SimEqSystem>> = HashMap::default();
    ctx.eq = index;
    let first = ctx.c_slots.len();
    ctx.emit(we::Instruction::Block(we::BlockType::Empty));
    let outer = ctx.c_return.replace(ctx.ctrl_depth());
    // `equation_withProfile`.
    let all = crate::CodegenWasmJitFunctions::c_runtime::profiling().all;
    let profile = |ctx: &mut FnCtx, tick: bool| {
        crate::CodegenWasmJitFunctions::c_runtime::emit_profile_equation(ctx, tick, None, |ctx| {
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
    ctx.emit(we::Instruction::LocalGet(1));
    ctx.emit(we::Instruction::I32Const(index));
    ctx.emit(we::Instruction::I32Store(mem_arg(
        core::mem::offset_of!(abi::threadData_t, lastEquationSolved) as u32,
        2,
    )));
    ctx.emit(we::Instruction::End);
    ctx.c_return = outer;
    // The other slots belong to the equations before this one in `ctx`.
    let slots = ctx.c_slots[first..].to_vec();
    crate::CodegenWasmJitFunctions::c_arrays::release_slots(ctx, &slots);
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
        return Err("CodegenNative: not an if-equation");
    };
    ctx.eq = index;
    ctx.emit(I::Block(we::BlockType::Empty));
    let outer = ctx.c_return.replace(ctx.ctrl_depth());
    let calls = |ctx: &mut FnCtx, eqs: &List<metamodelica::Ref<SimCode::SimEqSystem>>| -> Result<()> {
        for eq in lst(eqs) {
            match &**eq {
                E::SES_ALGORITHM { statements, .. } if statements.is_empty() => {}
                E::SES_RESIDUAL { .. } | E::SES_FOR_RESIDUAL { .. } | E::SES_ALIAS { .. } => {
                    return Err("CodegenNative: if-equation with a branch of this kind not lowered");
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
    ctx.emit(I::LocalGet(1));
    ctx.emit(I::I32Const(index));
    ctx.emit(I::I32Store(mem_arg(
        core::mem::offset_of!(abi::threadData_t, lastEquationSolved) as u32,
        2,
    )));
    ctx.emit(I::End);
    ctx.c_return = outer;
    let slots = ctx.c_slots.clone();
    crate::CodegenWasmJitFunctions::c_arrays::release_slots(ctx, &slots);
    Ok(())
}

/// C's `if (OMC_ERROR_RAISED()) break;` after an equation of a run.
pub(super) fn emit_error_return(ctx: &mut FnCtx) {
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
        agg: None,
    })));
    emit_error_return(ctx);
}

/// Equations in one function of a list whose code is fused, and calls in one
/// function of a list that calls its equation functions.
const FUSED_MAX: usize = 64;
const CALLS_MAX: usize = 256;

/// A function [`finish`] has to make.
pub(super) enum Spec {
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
        specs.extend(list_specs(prefix, format!("{prefix}_eqList_{n}"), &eqs, fuse, table));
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
    let work = specs
        .into_iter()
        .map(|spec| spec_work(&state, &by_name, &mut literals, prefix, spec));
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

/// The functions of the call sequence `name` of the equations `eqs`: their code
/// when `fuse`, else calls of their functions; and `<name>_table`, the addresses
/// of the equation functions, when `table`.
pub(super) fn list_specs(prefix: &str, name: String, eqs: &[i32], fuse: bool, table: bool) -> Vec<Spec> {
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
    if table {
        specs.push(Spec::Table(format!("{name}_table"), eqs.iter().map(eq_fn).collect()));
    }
    specs
}

/// The function or table of `spec`.
pub(super) fn spec_work(
    state: &State,
    by_name: &HashMap<String, FnInfo>,
    literals: &mut Literals,
    prefix: &str,
    spec: Spec,
) -> Work {
    let eq_fn = |index: &i32| format!("{prefix}_eqFunction_{index}");
    let (name, body) = match spec {
        Spec::Table(name, functions) => return Work::Table(name, functions, 2),
        Spec::Calls(name, callees) => {
            let mut ctx = FnCtx::new_native(state.sim.clone(), by_name, literals);
            for callee in callees {
                emit_call(&mut ctx, callee);
            }
            (name, ctx.finish_native())
        }
        Spec::Fused(name, eqs) => {
            let fused = (|| {
                let mut ctx = FnCtx::new_native(state.sim.clone(), by_name, literals);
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
            // The caller exists already: so must the function.
            let body = fused.unwrap_or_else(|_| {
                let mut ctx = FnCtx::new_native(state.sim.clone(), by_name, literals);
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
        // The equations before the residuals of a torn system.
        E::SES_LINEAR {
            lSystem,
            alternativeTearing,
            ..
        } => {
            for inner in lst(&lSystem.residual).chain(alternativeTearing.iter().flat_map(|alt| lst(&alt.residual))) {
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
fn decline_key(why: &str) -> String {
    match crate::CodegenWasmJitFunctions::take_decline_detail() {
        Some(detail) => format!("{why}: {detail}"),
        None => why.to_string(),
    }
}

/// Functions sent to a worker at a time.
const BATCH: usize = 64;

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
}

/// The inner equations of a system as the residual function runs them: the
/// equations before the residuals, then `(res_index, exp)` of the residuals.
pub(super) fn system_parts(
    eqs: &List<metamodelica::Ref<SimCode::SimEqSystem>>,
    resizable: bool,
) -> Result<(
    Vec<metamodelica::Ref<SimCode::SimEqSystem>>,
    Vec<crate::CodegenWasmJitFunctions::c_systems::Residual>,
)> {
    use crate::CodegenWasmJitFunctions::c_systems::Residual;
    use SimCode::SimEqSystem as E;
    const NOT_LOWERED: &str = "CodegenNative: equation system of this form is not lowered";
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
                        let mut iters = lst(iterators);
                        match (iters.next(), iters.next()) {
                            (Some(it @ BackendDAE::SimIterator::SIM_ITERATOR_RANGE { .. }), None) => {
                                residuals.push(Residual::Loop(at, it.clone(), exp.clone()))
                            }
                            _ => return Err(why),
                        }
                    }
                }
            }
            E::SES_ALGORITHM { statements, .. } if statements.is_empty() => {}
            E::SES_SIMPLE_ASSIGN { .. }
            | E::SES_ARRAY_CALL_ASSIGN { .. }
            | E::SES_RESIZABLE_ASSIGN { .. }
            | E::SES_GENERIC_ASSIGN { .. }
            | E::SES_ENTWINED_ASSIGN { .. }
            | E::SES_IFEQUATION { .. }
            | E::SES_ALGORITHM { .. }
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
                crate::CodegenWasmJitFunctions::note_decline(|| eq_kind_name(other).to_string());
                return Err(NOT_LOWERED);
            }
        }
    }
    Ok((inner, residuals))
}

/// The inner equations of a system in its residual function: the code of an
/// assignment, as C inlines its equation function, else a call.
fn emit_system_equations(ctx: &mut FnCtx, prefix: &str, eqs: &[metamodelica::Ref<SimCode::SimEqSystem>]) -> Result<()> {
    use crate::CodegenWasmJitFunctions::c_systems;
    for eq in eqs {
        let index = eq_index_of(eq);
        if !matches!(&**eq, SimCode::SimEqSystem::SES_SIMPLE_ASSIGN { .. }) {
            c_systems::emit_equation_calls(ctx, &[format!("{prefix}_eqFunction_{index}")])?;
            continue;
        }
        let from = ctx.instr_len();
        lower_one(ctx, eq, index)?;
        if ctx.calls_c_since(from) {
            ctx.emit_error_check();
        }
    }
    Ok(())
}

/// The functions of a linear system without dynamic tearing: the equation
/// function, and `residualFunc<index>` with its body or
/// `setLinearMatrixA<index>` and `setLinearVectorb<index>`.
fn lower_linear(
    sim: &SimCtx,
    by_name: &HashMap<String, FnInfo>,
    literals: &mut Literals,
    prefix: &str,
    ls: &SimCode::LinearSystem,
) -> Result<Vec<Job>> {
    use crate::CodegenWasmJitFunctions::c_systems;
    const NOT_LOWERED: &str = "CodegenNative: linear system of this form is not lowered";
    if ls.partOfJac {
        return Err("CodegenNative: linear system of a Jacobian is not lowered");
    }
    let index = ls.index;
    let system = u32::try_from(ls.indexLinearSystem).map_err(|_| NOT_LOWERED)?;
    let vars: Vec<metamodelica::Ref<DAE::ComponentRef>> = lst(&ls.vars).map(|v| v.name.clone()).collect();
    let mut ctx = FnCtx::new_native(sim.clone(), by_name, literals);
    c_systems::emit_ls_equation(&mut ctx, index, system, &vars)?;
    let (locals, ops) = ctx.finish_native();
    let mut jobs = vec![Job::equation(format!("{prefix}_eqFunction_{index}"), locals, ops)];
    if ls.jacobianMatrix.is_some() {
        let (eqs, residuals) = system_parts(&ls.residual, sim.c_data.as_ref().is_some_and(|c| c.is_resizable()))?;
        let body = format!("{prefix}_residualFunc{index}_body");
        let mut ctx = FnCtx::new_native_params(sim.clone(), by_name, literals, 4);
        let equations = |ctx: &mut FnCtx| emit_system_equations(ctx, prefix, &eqs);
        c_systems::emit_residual(&mut ctx, index, false, &vars, equations, &residuals)?;
        let (locals, ops) = ctx.finish_native();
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
        let mut ctx = FnCtx::new_native_params(sim.clone(), by_name, literals, 3);
        match matrix {
            true => c_systems::emit_ls_matrix(&mut ctx, index, &entries)?,
            false => c_systems::emit_ls_vector(&mut ctx, index, &beqs)?,
        }
        let (locals, ops) = ctx.finish_native();
        jobs.push(Job {
            name: format!("{name}{index}"),
            params: vec![VTy::Ptr; 3],
            result: None,
            locals,
            ops,
            agg: None,
        });
    }
    Ok(jobs)
}

/// The functions of a nonlinear system without dynamic tearing: the equation
/// function, `residualFunc<index>` with its body, `getIterationVarsNLS<index>`.
fn lower_nonlinear(
    sim: &SimCtx,
    by_name: &HashMap<String, FnInfo>,
    literals: &mut Literals,
    prefix: &str,
    nls: &SimCode::NonlinearSystem,
) -> Result<Vec<Job>> {
    use crate::CodegenWasmJitFunctions::c_systems;
    use SimCode::SimEqSystem as E;
    const NOT_LOWERED: &str = "CodegenNative: nonlinear system of this form is not lowered";
    if nls.clockIndex.is_some() {
        return Err(NOT_LOWERED);
    }
    let index = nls.index;
    let system = u32::try_from(nls.indexNonLinearSystem).map_err(|_| NOT_LOWERED)?;
    let crefs: Vec<metamodelica::Ref<DAE::ComponentRef>> = lst(&nls.crefs).cloned().collect();
    let (eqs, residuals) = system_parts(&nls.eqs, sim.c_data.as_ref().is_some_and(|c| c.is_resizable()))?;
    let mut ctx = FnCtx::new_native(sim.clone(), by_name, literals);
    c_systems::emit_nls_equation(&mut ctx, index, system, &crefs)?;
    let (locals, ops) = ctx.finish_native();
    let equation = Job::equation(format!("{prefix}_eqFunction_{index}"), locals, ops);

    let body = format!("{prefix}_residualFunc{index}_body");
    let mut ctx = FnCtx::new_native_params(sim.clone(), by_name, literals, 4);
    let equations = |ctx: &mut FnCtx| emit_system_equations(ctx, prefix, &eqs);
    c_systems::emit_residual(&mut ctx, index, true, &crefs, equations, &residuals)?;
    let (locals, ops) = ctx.finish_native();
    let residual_body = Job {
        name: body.clone(),
        params: vec![VTy::Ptr; 4],
        result: None,
        locals,
        ops,
        agg: None,
    };
    let residual = Job {
        name: format!("residualFunc{index}"),
        params: vec![VTy::Ptr; 4],
        result: None,
        locals: Vec::new(),
        ops: c_systems::residual_entry(body, None),
        agg: None,
    };

    let mut ctx = FnCtx::new_native(sim.clone(), by_name, literals);
    c_systems::emit_nls_iteration_vars(&mut ctx, &crefs)?;
    let (locals, ops) = ctx.finish_native();
    let iteration_vars = Job::equation(format!("getIterationVarsNLS{index}"), locals, ops);
    Ok(vec![equation, residual_body, residual, iteration_vars])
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

pub(super) enum Work {
    Function(Job),
    /// The functions of the equation with this index: all or none.
    Group(i32, Vec<Job>),
    /// The constant with this name: the addresses of these functions, which
    /// have this many pointer parameters.
    Table(String, Vec<String>, usize),
    /// The constant with this name: the addresses of these constants.
    Pointers(String, Vec<Pointee>),
    /// Data with this name and size that starts as zero.
    Zeroed(String, usize),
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

/// Constant data that a table of [`Work::Pointers`] points to.
pub(super) enum Pointee {
    /// A C string.
    Str(String),
    Ints(Vec<i32>),
    /// The data of another symbol.
    Symbol(String),
}

impl Pointee {
    fn bytes(&self) -> (Vec<u8>, u64) {
        match self {
            Pointee::Str(text) => {
                let mut bytes = text.as_bytes().to_vec();
                bytes.push(0);
                (bytes, 1)
            }
            Pointee::Ints(values) => (values.iter().flat_map(|v| v.to_ne_bytes()).collect(), 4),
            Pointee::Symbol(_) => (Vec::new(), 8),
        }
    }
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
        fn parts(job: &Job) -> clif::Def<'_> {
            clif::Def {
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
            Work::Group(index, jobs) => (
                self.module.define(&jobs.iter().map(parts).collect::<Vec<_>>()),
                Some(*index),
            ),
            Work::Table(name, functions, params) => (self.module.define_table(name, functions, *params), None),
            Work::Zeroed(name, size) => (self.module.define_zeroed(name, *size), None),
            Work::Pointers(name, pointees) => {
                let targets: Vec<clif::Target> = pointees
                    .iter()
                    .map(|p| match p {
                        Pointee::Symbol(s) => clif::Target::Symbol(s.clone()),
                        other => {
                            let (bytes, align) = other.bytes();
                            clif::Target::Bytes(bytes, align)
                        }
                    })
                    .collect();
                (self.module.define_targets(name, &targets), None)
            }
        };
        match defined {
            Ok(()) => {
                self.defined += 1;
                self.made.done.extend(index);
            }
            Err(why) => {
                // `OMC_NATIVE_STATS=2` names the functions of a group too.
                let named = std::env::var("OMC_NATIVE_STATS").is_ok_and(|v| v == "2");
                let key = match &work {
                    Work::Function(job) => format!("{}: {}", decline_key(why), job.name),
                    Work::Group(_, jobs) if named => {
                        format!("{}: {}", decline_key(why), jobs.first().map_or("", |j| j.name.as_str()))
                    }
                    _ => decline_key(why),
                };
                *self.made.declined.entry(key).or_default() += 1
            }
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
/// The sparsity of each nonlinear system with iteration variables of runtime
/// size, as `NLS<index>`: its columns in the order of the iteration variables.
fn nls_sym_patterns(
    sim_code: &SimCode::SimCode,
    sizes: &mut SizeParams,
    out: &mut HashMap<String, openmodelica_sim_meta::sym_sparsity::SymPattern>,
) {
    let mut systems = Vec::new();
    if super::native_glue::nonlinear_systems(&sim_code.modelInfo.nonLinearSystems, &mut systems).is_none() {
        return;
    }
    let mut types: HashMap<String, metamodelica::Ref<DAE::Type>> = HashMap::default();
    for list in all_var_lists(&sim_code.modelInfo.vars) {
        for sv in lst(list) {
            if let Ok(key) = sim_cref_key(&sv.name) {
                types.insert(key, sv.type_.clone());
            }
        }
    }
    for nls in systems {
        let Some(jm) = nls.jacobianMatrix.as_ref() else {
            continue;
        };
        let unknowns: Option<Vec<(String, Vec<Sz>)>> = lst(&nls.crefs)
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
            out.insert(jm.matrixName.to_string(), p.pattern.clone());
            out.insert(format!("NLS{}", nls.index), p.pattern);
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
    for jm in matrices {
        let Some(table) = jm.crefsHT.as_ref() else { continue };
        let mut total = Some(Sz::lit(0));
        for sv in lst(&jm.columns).flat_map(|c| lst(&c.columnVars)) {
            total = match (total, sizes.dims(&sv.type_)) {
                (Some(t), Ok(dims)) => Some(t + dims.into_iter().fold(Sz::lit(1), |a, d| a * d)),
                _ => None,
            };
        }
        if let Some(total) = total.filter(|t| !t.is_const()) {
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
            let entry = u32::try_from(sv.index).map_err(|_| "CodegenNative: variable without an index")?;
            let k = seen.entry(sv.index).or_default();
            let elem = (count[&sv.index] > 1).then_some(*k);
            *k += 1;
            keys.insert(sim_cref_key(&sv.name)?, (region, entry, elem));
        }
        for dv in dyns {
            let entry = u32::try_from(dv.sv.index).map_err(|_| "CodegenNative: variable without an index")?;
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
        let mut seen: HashMap<i32, u32> = HashMap::default();
        for sv in lists.iter().flat_map(|list| svs(list)) {
            let slot = map.vars.get(&sim_cref_key(&sv.name)?);
            if sv.index < 0 {
                return Err("CodegenNative: variable without an index");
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
                crate::CodegenWasmJitFunctions::note_decline(|| {
                    format!(
                        "{} at index {index}: {}",
                        sim_cref_key(&sv.name).unwrap_or_default(),
                        slot.map_or("no slot".to_string(), |s| format!("slot {:?}", s.off))
                    )
                });
                return Err("CodegenNative: the layout and the C variable order differ");
            }
        }
    }
    Ok(entries)
}
