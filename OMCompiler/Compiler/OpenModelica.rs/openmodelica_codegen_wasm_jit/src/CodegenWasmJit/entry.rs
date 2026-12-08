//! MetaModelica-facing entry points: `translateModel`, `runSimulation`,
//! `finishCompile`, `emitStandalone`, `runSimulationWasmtime`.

use super::*;
use openmodelica_sim_meta::omclog;

/// Mirror `-n` into the engine, before anything reaches the JIT.
pub(super) fn sync_engine_threading() -> Result<()> {
    openmodelica_wasm_jit::model::set_single_threaded(openmodelica_util::Config::noProc()? == 1);
    Ok(())
}

/// `CodegenWasmJit.translateModel`: lower `simCode` to a model wasm module, write
/// `<prefix>.wasm`, and stash the prepared [`SimModel`] for the later
/// `runSimulation`. On a lowering error the message is recorded to the Error
/// buffer (so `getErrorString` / OMEdit show it) and the failure is returned so
/// translation fails — as the other codegen targets do — never a stderr print or
/// a panic (a panic would trap the wasm instance and lose the buffered message).
pub fn translateModel(simCode: metamodelica::Ref<SimCode::SimCode>) -> Result<()> {
    sync_engine_threading()?;
    sim_runtime::start_runtime_compile();
    let prefix = simCode.fileNamePrefix.to_string();
    let _ = std::fs::remove_file(format!("{prefix}.wasm"));
    {
        let mut files = init_files().lock().unwrap_or_else(|e| e.into_inner());
        match openmodelica_wasi::fs::read(&format!("{prefix}_init.bin"))
            .ok()
            .and_then(|bytes| omc_init::InitFile::parse(&bytes).ok())
        {
            Some(file) => files.insert(prefix.clone(), Arc::new(file)),
            None => files.remove(&prefix),
        };
    }
    let errs_before = openmodelica_util::Error::getNumErrorMessages();
    let outcome = build_sim_model(&simCode, false, ExtHost::SIM, Eh::sim(), "", "").and_then(|model| {
        write_output(&format!("{prefix}.wasm"), &model.wasm).map_err(|_| "CodegenWasmJit: write failed")?;
        sim_models()
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(prefix.clone(), Arc::new(model));
        Ok(())
    });
    if let Err(e) = &outcome {
        if openmodelica_util::Error::getNumErrorMessages() == errs_before {
            record_error(format!(
                "CodegenWasmJit: cannot build simulation module for `{prefix}`: {}",
                with_engine_detail(e)
            ));
        }
    }
    outcome
}

/// `CodegenWasmJit.runSimulation`: run the prepared model in-process and write
/// the result file. Returns 0 on success, 1 on failure (matching the exit code
/// the C target's executable would return, which `simulate` checks).
/// The initialization success line, from the homotopy-step count the last
/// `run_initialization` recorded (0 → "without homotopy method").
fn init_success_line() -> String {
    let steps = sim_driver::init_homotopy_steps();
    if steps == 0 {
        success_line("The initialization finished successfully without homotopy method.")
    } else {
        let local = if sim_driver::init_homotopy_local() {
            "local "
        } else {
            ""
        };
        success_line(&format!(
            "The initialization finished successfully with {steps} {local}homotopy steps."
        ))
    }
}

/// One line of the run's own log in the format the driver's lines use: a
/// `<message>` element under `-logFormat=xml` (as the native runtime's `success`
/// writes it), so OMEdit parses the whole log, else `text`, the C text layout.
fn log_line(stream: omclog::Stream, ty: omclog::LogType, text: &str, msg: &str) -> String {
    if omclog::is_xml() {
        omclog::xml_element(ty, stream, false, msg, &[])
    } else {
        format!("{text}\n")
    }
}

fn success_line(msg: &str) -> String {
    log_line(
        omclog::SUCCESS,
        omclog::INFO,
        &format!("LOG_SUCCESS       | info    | {msg}"),
        msg,
    )
}

/// A run reports itself through `logFile` alone, which `simulate` returns as
/// `messages` — as C's separate simulation executable does. Whatever it left in the
/// Error buffer would also surface from `getErrorString()`, where C returns "".
const RUN_CHECKPOINT: ArcStr = arcstr::literal!("wasm-jit simulation run");

pub fn runSimulation(fileNamePrefix: ArcStr, resultFile: ArcStr, simflags: ArcStr, logFile: ArcStr) -> i32 {
    let (mut prefix, mut result_file) = (fileNamePrefix.to_string(), resultFile.to_string());
    // `resimulateExecutable` may name a wasm artifact: its own simulation is the
    // model this session exported, run the ordinary way, while an FMI face or an
    // artifact from elsewhere runs inside it.
    #[cfg(all(feature = "artifact", not(target_arch = "wasm32")))]
    if let Some(path) = artifact::locate(&fileNamePrefix) {
        match artifact::translated(&path, &simflags) {
            Some(p) => {
                prefix = p;
                result_file = artifact::plain_result_name(&resultFile);
            }
            None => return run_artifact(&path, &logFile, &resultFile, &simflags),
        }
    }
    if let Some(code) = list_variables(&prefix, &simflags, &logFile) {
        return code;
    }
    openmodelica_error::ErrorExt::setCheckpoint(RUN_CHECKPOINT);
    let (res, init_output, sim_output, post_output) = run_simulation_inner(&prefix, &result_file, &simflags);
    openmodelica_error::ErrorExt::rollBack(RUN_CHECKPOINT);
    // `simulate` reads `logFile` after a run; the model's captured stdout
    // (`print`, LOG_STATS, ...) is folded in so it shows in the log rather than the
    // process console.
    let init_line = init_success_line();
    // A failed run keeps the init line too, as C does.
    let init_done = init_output.is_some();
    let init_out = init_output.unwrap_or_default();
    let init_seg = if init_done {
        format!("{init_out}{init_line}")
    } else {
        init_out
    };
    let log = match &res {
        // Init prints, the init line, then the sim prints and the final success.
        Ok(()) => format!(
            "{init_seg}{sim_output}{}{post_output}",
            success_line("The simulation finished successfully.")
        ),
        // Chattering abort (`-abortSlowSimulation`): the driver's output carries the
        // chattering + aborting lines.
        Err(e) if *e == sim_driver::CHATTER_ABORT_ERR => format!("{init_seg}{sim_output}"),
        // A failed assertion, initialization or integrator, or a --daeMode model
        // with a method other than IDA, has logged its own reason (`LOG_ASSERT` /
        // `LOG_INIT` / `model terminate`).
        Err(e)
            if *e == sim_driver::ASSERT_ERR
                || *e == sim_driver::INIT_FAILED_ERR
                || *e == sim_driver::SOLVER_FAILED_ERR
                || *e == sim_driver::DAE_MODE_NEEDS_IDA =>
        {
            format!("{init_seg}{sim_output}")
        }
        // A failed `-reconcile*` procedure runs after the simulation finished and
        // has logged its reason, as C does before its exit(1).
        Err(e) if *e == sim_driver::RECON_ABORTED_ERR => format!(
            "{init_seg}{sim_output}{}{post_output}",
            success_line("The simulation finished successfully.")
        ),
        Err(e) => {
            let msg = format!("wasm-jit simulation failed: {}", with_engine_detail(e));
            let line = log_line(
                omclog::STDOUT,
                omclog::ERROR,
                &format!("LOG_ERROR         | error   | {msg}"),
                &msg,
            );
            format!("{init_seg}{sim_output}{line}")
        }
    };
    // C's `freeNonlinearSystems`, the last thing a simulation executable logs.
    let log = if omclog::active(omclog::NLS) {
        let msg = "free non-linear system solvers";
        format!(
            "{log}{}",
            log_line(
                omclog::NLS,
                omclog::INFO,
                &format!("LOG_NLS           | info    | {msg}"),
                msg
            )
        )
    } else {
        log
    };
    let _ = write_output(&logFile, log.as_bytes());
    // Error is in `logFile` (hence the result `messages`); no stderr.
    match res {
        Ok(()) => 0,
        Err(_) => 1,
    }
}

/// `readInitFile(fileName, json = true, simflags)`: the output of
/// `-listVariables`, with the start values that `simflags` override.
pub fn initFileJson(fileName: ArcStr, simflags: ArcStr) -> Result<ArcStr> {
    let argv: Vec<String> = core::iter::once("model".to_string())
        .chain(split_simflags(&simflags))
        .collect();
    let file = simflags::parse(&argv).map_err(|e| format!("{e}")).and_then(|flags| {
        let bytes =
            openmodelica_wasi::fs::read(fileName.as_str()).map_err(|e| format!("cannot read {fileName}: {e}"))?;
        let file = omc_init::InitFile::parse(&bytes).map_err(|e| format!("{fileName}: {e}"))?;
        Ok(file.list_variables(|n| flags.override_value(n)))
    });
    match file {
        Ok(json) => Ok(ArcStr::from(json)),
        Err(e) => {
            record_error(format!("Failed to read the init file: {e}"));
            Err("readInitFile")
        }
    }
}

/// `-listVariables`: the JSON goes to `logFile`, which
/// `simulate` returns as `messages`.
fn list_variables(prefix: &str, simflags: &str, log_file: &str) -> Option<i32> {
    let argv: Vec<String> = core::iter::once("model".to_string())
        .chain(split_simflags(simflags))
        .collect();
    let flags = simflags::parse(&argv).ok()?;
    if !flags.list_variables {
        return None;
    }
    let file = init_files()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .get(prefix)
        .cloned();
    let (out, code) = match file {
        Some(file) => (file.list_variables(|n| flags.override_value(n)), 0),
        None => (format!("No variables of {prefix}: translateModel not run?\n"), 1),
    };
    let _ = write_output(log_file, out.as_bytes());
    Some(code)
}

/// Simulate an exported wasm artifact. The three faces (`-s fmi3:me[:solver]`,
/// `-s fmi3:cs`, and the artifact's own simulation runtime otherwise) all report
/// themselves through the log file, as a run of a translated model does.
#[cfg(all(feature = "artifact", not(target_arch = "wasm32")))]
fn run_artifact(path: &std::path::Path, log_file: &str, result_file: &str, simflags: &str) -> i32 {
    let (face, rest) = match artifact::select_face(simflags) {
        Ok(v) => v,
        Err(e) => {
            let _ = write_output(log_file, format!("LOG_ERROR         | error   | {e}\n").as_bytes());
            return 1;
        }
    };
    let (res, mut log) = artifact::run(path, face, result_file, &rest);
    match &res {
        Ok(()) => log.push_str("LOG_SUCCESS       | info    | The simulation finished successfully.\n"),
        Err(e) => log.push_str(&format!("LOG_ERROR         | error   | {e}\n")),
    }
    let _ = write_output(log_file, log.as_bytes());
    if res.is_ok() { 0 } else { 1 }
}

/// `CodegenWasmJit.nativeEquations`: compile the equations, functions and
/// glue of a C model to object files and register them for the C templates
/// (`System.nativeEquation`, `System.nativeObjects`). A part that cannot be
/// lowered is an error.
pub fn nativeEquations(
    simCode: metamodelica::Ref<SimCode::SimCode>,
    guid: ArcStr,
    linearization: ArcStr,
) -> Result<()> {
    let prefix = openmodelica_util::System::makeC89Identifier(simCode.fileNamePrefix.clone());
    openmodelica_util::System::set_native_equations(
        &prefix,
        Default::default(),
        Vec::new(),
        Vec::new(),
        Default::default(),
    );
    #[cfg(all(feature = "native", not(target_arch = "wasm32")))]
    {
        let id: ArcStr = "CodegenNative".into();
        openmodelica_error::ErrorExt::setCheckpoint(id.clone());
        let done = native::compile(&simCode, &prefix, guid.as_str(), linearization.as_str());
        openmodelica_error::ErrorExt::rollBack(id);
        let missing = match done {
            Ok(native) if native.missing.is_empty() => {
                openmodelica_util::System::set_native_equations(
                    &prefix,
                    native.eqs.into_iter().collect(),
                    native.objects,
                    native.files,
                    native.functions.into_iter().collect(),
                );
                return Ok(());
            }
            Ok(native) => native.missing,
            Err(e) => vec![match crate::CodegenWasmJitFunctions::take_decline_detail() {
                Some(detail) => format!("{e}: {detail}"),
                None => e.to_string(),
            }],
        };
        const SHOWN: usize = 20;
        let mut text = format!("--simCodeTarget=cranelift cannot compile {prefix} to native code:");
        for line in missing.iter().take(SHOWN) {
            text.push_str("\n  ");
            text.push_str(line);
        }
        if missing.len() > SHOWN {
            text.push_str(&format!("\n  ({} more)", missing.len() - SHOWN));
        }
        let _ = openmodelica_util::Error::addCompilerError(ArcStr::from(text));
        return Err("CodegenNative: the model is not all native code");
    }
    Ok(())
}

/// `CodegenWasmJit.nativeEquationsFinish`: write the run functions the C
/// templates called (`System.nativeRuns`) since [`nativeEquations`].
pub fn nativeEquationsFinish(simCode: metamodelica::Ref<SimCode::SimCode>) -> Result<()> {
    let prefix = openmodelica_util::System::makeC89Identifier(simCode.fileNamePrefix.clone());
    #[cfg(all(feature = "native", not(target_arch = "wasm32")))]
    {
        let id: ArcStr = "CodegenNative".into();
        openmodelica_error::ErrorExt::setCheckpoint(id.clone());
        let objects = native::finish(&simCode, &prefix);
        openmodelica_error::ErrorExt::rollBack(id);
        // The generated C calls these functions: without them it does not link.
        openmodelica_util::System::add_native_objects(&prefix, objects?);
    }
    Ok(())
}

/// `CodegenWasmJit.finishCompile`: force the model's wasm modules to finish
/// compiling. Called from `buildModel`'s compile phase (the wasm-jit counterpart
/// of `compileModel` building the C executable) so the JIT-compile cost is
/// measured as `timeCompile` rather than leaking into `timeSimulation`. It joins
/// the background model-module compile (started by `translateModel`) and forces
/// the runtime module (compiled-once / AOT-cached), stashing the compiled model
/// module for `runSimulation`. A JIT-compile error is deferred — `runSimulation`
/// recompiles and reports it — but the `external "C"` implementations are resolved
/// here, so a broken `Include` fails the build rather than the run.
pub fn finishCompile(fileNamePrefix: ArcStr) -> Result<()> {
    let model = sim_models()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .get(&fileNamePrefix.to_string())
        .cloned();
    let Some(model) = model else { return Ok(()) };
    // Force the runtime module (so its compile/cache-load is in `timeCompile`).
    // It has to be the copy on the engine this model's own module goes to.
    sim_runtime::select_engine_for(&model.wasm);
    let _ = sim_runtime::runtime_module();
    // Join the background model-module compile and stash the result.
    match sim_runtime::take_compiled_model(&model) {
        Ok(m) => *model.prepared.lock().unwrap_or_else(|e| e.into_inner()) = Some(m),
        // A cancelled wait is the build's answer: running would start it again.
        Err(e) if e == openmodelica_wasm_jit::COMPILE_CANCELLED => {
            record_error(e);
            return Err(openmodelica_wasm_jit::COMPILE_CANCELLED);
        }
        // Deferred: `runSimulation` recompiles and reports the error via the log.
        Err(_) => {}
    }
    let missing = missing_ext_symbols(&model.ext_imports, &model.ext_libs);
    if !missing.is_empty() && !native_externals_allowed() {
        let names: Vec<&str> = missing.iter().map(|s| s.name.as_str()).collect();
        let mut msg = format!(
            "CodegenWasmJit: no wasm library defines the model's `external \"C\"` function(s) `{}`, \
             and OMC_WASM_NATIVE_EXTERNALS=0 refuses the native ones",
            names.join("`, `")
        );
        for note in &model.ext_lib_notes {
            msg.push_str("\n  ");
            msg.push_str(note);
        }
        record_error(msg);
        return Err("CodegenWasmJit: external \"C\" implementation unavailable");
    }
    if let Err(e) = sim_runtime::prepare_native_externals(&model, &missing) {
        record_error(format!(
            "CodegenWasmJit: the model's `external \"C\"` implementations are unavailable:\n{e}"
        ));
        return Err("CodegenWasmJit: external \"C\" implementation unavailable");
    }
    Ok(())
}

/// `CodegenWasmJit.emitStandalone`: the `wasm` simCodeTarget's counterpart of
/// [`translateModel`]. Lower the model and `wasm-merge` it with the wasip1 runtime
/// into a self-contained WASI *command* module written to `<prefix>.wasm`, runnable
/// with `wasmtime run <prefix>.wasm --dir .::.` ([`runSimulationWasmtime`]). Unlike
/// `translateModel` it neither JIT-compiles nor stashes the model — the run is a
/// separate `wasmtime` process. Native only (the omc wasm build cannot `wasm-merge`).
/// A failure is recorded to the Error buffer and returned so translation fails.
#[cfg(not(target_arch = "wasm32"))]
pub fn emitStandalone(simCode: metamodelica::Ref<SimCode::SimCode>) -> Result<()> {
    let prefix = simCode.fileNamePrefix.to_string();
    let _ = std::fs::remove_file(format!("{prefix}.wasm"));
    let bytes = emit_standalone_module(&simCode).map_err(|e| {
        record_error(format!(
            "CodegenWasmJit: cannot build standalone module for `{prefix}`: {e:#}"
        ));
        e
    })?;
    write_output(&format!("{prefix}.wasm"), &bytes).map_err(|e| {
        record_error(format!("CodegenWasmJit: cannot write {prefix}.wasm: {e:#}"));
        "CodegenWasmJit: cannot write standalone wasm"
    })?;
    Ok(())
}

/// The omc wasm build cannot `wasm-merge` the standalone module; record why and
/// fail so translation reports it rather than emitting a silent empty module.
#[cfg(target_arch = "wasm32")]
pub fn emitStandalone(simCode: metamodelica::Ref<SimCode::SimCode>) -> Result<()> {
    let _ = simCode;
    let msg = "CodegenWasmJit: simCodeTarget=wasm (standalone export) is unavailable in the wasm omc build";
    record_error(msg.to_string());
    return Err(msg);
}

/// `CodegenWasmJit.runSimulationWasmtime`: run the standalone module emitted by
/// [`emitStandalone`] in a `wasmtime` subprocess (the `wasm` target's counterpart
/// of [`runSimulation`]). The module's `_start` writes `<prefix>_res.mat` via WASI;
/// returns 0 on success, 1 on failure (matching the C executable's exit code).
pub fn runSimulationWasmtime(fileNamePrefix: ArcStr, resultFile: ArcStr, simflags: ArcStr) -> i32 {
    let res = run_wasmtime_inner(&fileNamePrefix, &resultFile, &simflags);
    // The simulate flow reads `<prefix>.log` after a run (the C target's executable
    // writes one); mirror runSimulation so the success path is taken.
    let log = match &res {
        Ok(()) => "LOG_SUCCESS       | info    | The initialization finished successfully without homotopy method.\n\
                    LOG_SUCCESS       | info    | The simulation finished successfully.\n"
            .to_string(),
        Err(e) => format!("LOG_ERROR         | error   | wasm standalone simulation failed: {e:#}\n"),
    };
    let _ = write_output(&format!("{fileNamePrefix}.log"), log.as_bytes());
    // Error already captured in `<prefix>.log` / the result `messages`; no stderr.
    match res {
        Ok(()) => 0,
        Err(_) => 1,
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn run_wasmtime_inner(prefix: &str, result_file: &str, simflags: &str) -> Result<()> {
    use std::process::Command;
    let module = format!("{prefix}.wasm");
    if !std::path::Path::new(&module).exists() {
        return Err("standalone module not found (emitStandalone not run?)");
    }
    let wasmtime = std::env::var("OMC_WASMTIME").unwrap_or_else(|_| "wasmtime".to_owned());
    // `--dir .::.` preopens the cwd as the guest `.`; the module writes the result
    // file there with a relative path. `-W all-proposals=y` matches the `-all` given
    // to `wasm-merge`: models with nonlinear systems use a funcref table + `ref.func`
    // (reference-types / function-references), which the CLI otherwise rejects with
    // "heap types not supported without the gc feature". (The interactive wasmtime
    // crate enables these by default.)
    let status = Command::new(&wasmtime)
        .arg("run")
        .arg("-W")
        .arg("all-proposals=y")
        .arg("--dir")
        .arg(".::.")
        .arg(&module)
        .args(split_simflags(simflags))
        .status()
        .map_err(|e| "cannot run (is it on PATH? override with OMC_WASMTIME)")?;
    if !status.success() {
        return Err("` run ` failed with");
    }
    // The module writes `<prefix>_res.mat`; rename if omc selected another name.
    let produced = format!("{prefix}_res.mat");
    if result_file != produced && std::path::Path::new(&produced).exists() {
        std::fs::rename(&produced, result_file).map_err(|e| "cannot rename ->")?;
    }
    Ok(())
}

#[cfg(target_arch = "wasm32")]
fn run_wasmtime_inner(_prefix: &str, _result_file: &str, _simflags: &str) -> Result<()> {
    return Err("CodegenWasmJit: simCodeTarget=wasm is unavailable in the wasm omc build");
}
