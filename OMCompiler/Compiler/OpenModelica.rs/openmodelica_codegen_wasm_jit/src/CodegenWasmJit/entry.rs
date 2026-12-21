//! MetaModelica-facing entry points: `translateModel`, `runSimulation`,
//! `finishCompile`, `nativeEquations`.

use super::*;

/// `CodegenWasmJit.translateModel`: compile `simCode` to `<prefix>.wasm`, a side
/// module of the wasm runtime. A failure is recorded to the Error buffer and
/// returned, so translation fails as for the other targets.
pub fn translateModel(simCode: metamodelica::Ref<SimCode::SimCode>, guid: ArcStr, linearization: ArcStr) -> Result<()> {
    sync_engine_threading()?;
    let prefix = simCode.fileNamePrefix.to_string();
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
    c_model::translate(&simCode, guid.as_str(), linearization.as_str())
}

static SINGLE_THREADED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Whether `-n=1` asked for one thread.
#[cfg_attr(not(all(feature = "fmu-native", not(target_arch = "wasm32"))), allow(dead_code))]
pub(super) fn single_threaded() -> bool {
    SINGLE_THREADED.load(std::sync::atomic::Ordering::Relaxed)
}

/// Mirror `-n` into the engines, before anything reaches the JIT.
pub(super) fn sync_engine_threading() -> Result<()> {
    let one = openmodelica_util::Config::noProc()? == 1;
    SINGLE_THREADED.store(one, std::sync::atomic::Ordering::Relaxed);
    #[cfg(feature = "jit")]
    openmodelica_wasm_jit::model::set_single_threaded(one);
    #[cfg(all(feature = "artifact", not(target_arch = "wasm32")))]
    openmodelica_fmi_driver::component::set_single_threaded(one);
    Ok(())
}

/// `CodegenWasmJit.runSimulation`: run the model in-process, as its executable
/// would, with its log in `logFile`. 0 on success, else 1.
pub fn runSimulation(fileNamePrefix: ArcStr, resultFile: ArcStr, simflags: ArcStr, logFile: ArcStr) -> i32 {
    if sync_engine_threading().is_err() {
        return 1;
    }
    // `resimulateExecutable` may name a wasm FMU: its own simulation is the model
    // this session exported, run the ordinary way; an FMI face runs inside it.
    #[cfg(all(feature = "artifact", not(target_arch = "wasm32")))]
    let (prefix, result_file) = match artifact::locate(&fileNamePrefix) {
        Some(path) => match artifact::translated(&path, &simflags) {
            Some(p) => (p, artifact::plain_result_name(&resultFile)),
            None => return run_artifact(&path, &logFile, &resultFile, &simflags),
        },
        None => (fileNamePrefix.to_string(), resultFile.to_string()),
    };
    #[cfg(not(all(feature = "artifact", not(target_arch = "wasm32"))))]
    let (prefix, result_file) = (fileNamePrefix.to_string(), resultFile.to_string());
    if let Some(code) = list_variables(&prefix, &simflags, &logFile) {
        return code;
    }
    match c_model::run(&prefix, &result_file, &simflags, &logFile) {
        Some(code) => code,
        None => {
            let log = format!(
                "LOG_ERROR         | error   | wasm-jit: no compiled model {prefix} (translateModel not run?)\n"
            );
            let _ = write_output(&logFile, log.as_bytes());
            1
        }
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

/// `CodegenWasmJit.nativeEquations`: compile the model to object files for
/// `--simCodeTarget=cranelift` or `llvm`, or to C source files for `C.new`. A
/// part that cannot be lowered is an error.
pub fn nativeEquations(
    simCode: metamodelica::Ref<SimCode::SimCode>,
    guid: ArcStr,
    linearization: ArcStr,
    target: ArcStr,
) -> Result<List<ArcStr>> {
    #[cfg(all(feature = "native", not(target_arch = "wasm32")))]
    {
        let prefix = openmodelica_util::System::makeC89Identifier(simCode.fileNamePrefix.clone());
        let native = native::compile(
            &simCode,
            &prefix,
            guid.as_str(),
            linearization.as_str(),
            match target.as_str() {
                "C.new" => native::Target::C,
                "llvm" => native::Target::Llvm,
                _ => native::Target::Native,
            },
        )?;
        let mp = &simCode.makefileParams;
        let mut libs: Vec<String> = lst(&mp.libs).map(|l| l.to_string()).collect();
        if !simCode.modelInfo.directory.is_empty() {
            libs.insert(0, format!("-L{}", simCode.modelInfo.directory));
        }
        // The libraries that the C target adds to the ldflags of the makefile.
        use openmodelica_util::Flags;
        let parmod = Flags::getConfigBool(Flags::PARMODAUTO.clone())?;
        let mut runtime = mp.runtimelibs.to_string();
        if parmod {
            runtime.insert_str(0, openmodelica_util::Autoconf::parModelicaAutoLibs);
        }
        link::write_rsp(&link::Inputs {
            prefix: simCode.fileNamePrefix.to_string(),
            files: native.objects.clone(),
            libs,
            runtime,
            cxx: parmod,
        });
        Ok(native.objects.into_iter().map(ArcStr::from).collect())
    }
    #[cfg(not(all(feature = "native", not(target_arch = "wasm32"))))]
    {
        let _ = (simCode, guid, linearization);
        let _ = openmodelica_util::Error::addCompilerError(ArcStr::from(format!(
            "--simCodeTarget={} is not available in this omc build.",
            target
        )));
        Err("CodegenNative: not in this build")
    }
}

/// `CodegenWasmJit.nativeFmu`: the binaries of the FMU in `fmuDir` for the
/// platforms of `buildModelFMU`, each compiled for its platform and linked
/// with lld. The names of the platforms it built.
pub fn nativeFmu(
    simCode: metamodelica::Ref<SimCode::SimCode>,
    guid: ArcStr,
    linearization: ArcStr,
    fmuType: ArcStr,
    fmuDir: ArcStr,
) -> Result<List<ArcStr>> {
    #[cfg(feature = "native")]
    {
        let built = native_fmu_binaries(&simCode, &guid, &linearization, &fmuType, &fmuDir);
        super::fmu_link::clean_up();
        Ok(built?.into_iter().map(ArcStr::from).collect())
    }
    #[cfg(not(feature = "native"))]
    {
        let _ = (simCode, guid, linearization, fmuType, fmuDir);
        Err("CodegenNative: not in this build")
    }
}

#[cfg(feature = "native")]
fn native_fmu_binaries(
    sim_code: &metamodelica::Ref<SimCode::SimCode>,
    guid: &str,
    linearization: &str,
    fmu_type: &str,
    fmu_dir: &str,
) -> Result<Vec<String>> {
    use crate::CodegenWasmJitFunctions::c_layout;
    use openmodelica_util::Flags;
    let names = Flags::getConfigString(Flags::FMU_NATIVE_PLATFORMS.clone())?;
    let version = Flags::getConfigString(Flags::FMI_VERSION.clone())?;
    let with_fmi2 = Flags::getConfigBool(Flags::FMU_WITH_FMI2.clone())?;
    let apis: &[&str] = match (version.as_str(), with_fmi2) {
        ("2.0", _) => &["fmi2"],
        (_, true) => &["fmi2", "fmi3"],
        _ => &["fmi3"],
    };
    let dir_version = if with_fmi2 { "2.0" } else { version.as_str() };
    let target = match openmodelica_util::Config::simCodeTargetName()?.as_str() {
        "llvm" => native::Target::Llvm,
        _ => native::Target::Native,
    };
    let host = native_fmu::host_platform();
    let mut platforms: Vec<&'static native_fmu::Platform> = Vec::new();
    for name in names.split(',').map(str::trim).filter(|n| !n.is_empty()) {
        let found = match name {
            "static" | "dynamic" => host,
            _ => native_fmu::lookup(name),
        };
        let Some(p) = found else {
            compiler_error(format!("Unknown FMU platform {name}."));
            return Err("CodegenNative: unknown platform");
        };
        if !platforms.iter().any(|q| std::ptr::eq(*q, p)) {
            platforms.push(p);
        }
    }
    let prefix = openmodelica_util::System::makeC89Identifier(sim_code.fileNamePrefix.clone());
    let mp = &sim_code.makefileParams;
    let libs: Vec<String> = lst(&mp.libs).map(|l| l.to_string()).collect();
    let include_dirs: Vec<String> = lst(&mp.includes).map(|l| l.to_string()).collect();
    let mut built = Vec::new();
    for p in platforms {
        let Some(machine) = super::machine::Machine::of_triple(p.triple) else {
            compiler_error(format!(
                "--simCodeTarget={} cannot compile an FMU for {}.",
                target_flag(target),
                p.fmi
            ));
            return Err("CodegenNative: unsupported platform");
        };
        openmodelica_util::Error::checkCancel()?;
        let layouts = match machine.os {
            super::machine::Os::Windows => &*c_layout::FMU_LLP64_LAYOUTS,
            _ => &*c_layout::FMU_LP64_LAYOUTS,
        };
        let compiled = super::native_glue::with_fmu_type(fmu_type, || {
            c_layout::with_target(layouts, || {
                super::machine::with_machine(machine, || {
                    native::compile(sim_code, &prefix, guid, linearization, target)
                })
            })
        })?;
        let remove = || {
            compiled
                .objects
                .iter()
                .for_each(|o| drop(openmodelica_wasi::fs::remove_file(o)))
        };
        let is_host = host.is_some_and(|h| std::ptr::eq(h, p));
        let mut objects = compiled.objects.clone();
        for object in objects.iter_mut().filter(|o| o.ends_with(".c")) {
            match super::fmu_link::compile_c(
                p,
                machine.os,
                is_host.then_some(mp.ccompiler.as_str()),
                &mp.cflags,
                &include_dirs,
                object,
            ) {
                Ok(compiled_c) => *object = compiled_c,
                Err(e) => {
                    remove();
                    compiler_error(format!(
                        "The model has C code (Include annotations). Compiling it for the FMU platform {} failed: {e}",
                        p.fmi
                    ));
                    return Err("CodegenNative: C code in the model");
                }
            }
        }
        let fmu = super::fmu_link::Fmu {
            platform: p,
            machine,
            model_id: &prefix,
            objects: &objects,
            libs: &libs,
            apis,
            out: std::path::Path::new(fmu_dir)
                .join("binaries")
                .join(native_fmu::fmi_dir(p, dir_version))
                .join(native_fmu::loader_file_name(p, &prefix)),
        };
        let linked = super::fmu_link::link(&fmu, is_host);
        remove();
        if let Err(e) = linked {
            compiler_error(format!("Linking the FMU for {} failed: {e}", p.fmi));
            return Err("CodegenNative: link failed");
        }
        built.push(p.fmi.to_string());
    }
    Ok(built)
}

#[cfg(feature = "native")]
fn compiler_error(message: String) {
    let _ = openmodelica_util::Error::addCompilerError(ArcStr::from(message));
}

#[cfg(feature = "native")]
fn target_flag(target: native::Target) -> &'static str {
    match target {
        native::Target::Llvm => "llvm",
        _ => "cranelift",
    }
}

/// `CodegenWasmJit.fmuPlatform`: the FMI 3.0 platform tuple of a platform name
/// of `buildModelFMU`, empty for other names.
pub fn fmuPlatform(name: ArcStr) -> ArcStr {
    let found = match name.as_str() {
        "static" | "dynamic" => native_fmu::host_platform(),
        name => native_fmu::lookup(name),
    };
    found.map_or_else(ArcStr::default, |p| ArcStr::from(p.fmi))
}

/// `CodegenWasmJit.nativeCompileTick`: tick `RT_CLOCK_BUILD_MODEL` as if it
/// had started when the last `nativeEquations` began to compile on this thread
/// (with `-n=1`); the seconds of that compile.
pub fn nativeCompileTick() -> Result<metamodelica::Real> {
    #[cfg(feature = "native")]
    let busy = native::take_compiled_here();
    #[cfg(not(feature = "native"))]
    let busy = std::time::Duration::ZERO;
    openmodelica_util::System::realtimeTickBefore(
        openmodelica_util::ClockIndexes::RT_CLOCK_BUILD_MODEL,
        u64::try_from(busy.as_nanos()).unwrap_or(u64::MAX),
    )?;
    Ok(metamodelica::OrderedFloat(busy.as_secs_f64()))
}

/// `CodegenWasmJit.nativeCompileAccumulate`: accumulate the seconds of the last
/// `nativeEquations` compile on this thread on `clockIndex`.
pub fn nativeCompileAccumulate(clockIndex: i32) -> Result<metamodelica::Real> {
    #[cfg(feature = "native")]
    let busy = native::compiled_here();
    #[cfg(not(feature = "native"))]
    let busy = std::time::Duration::ZERO;
    openmodelica_util::System::realtimeTickBefore(clockIndex, u64::try_from(busy.as_nanos()).unwrap_or(u64::MAX))?;
    openmodelica_util::System::realtimeAccumulate(clockIndex)
}

/// `CodegenWasmJit.linkModel`: 0 when the model is linked with the lld of the
/// installation, 1 when the makefile must build it, 2 when lld failed (the log
/// file says why).
pub fn linkModel(fileNamePrefix: ArcStr, workingDir: ArcStr, logFile: ArcStr) -> i32 {
    #[cfg(all(feature = "native", not(target_arch = "wasm32")))]
    {
        link::link_model(&fileNamePrefix, &workingDir, &logFile) as i32
    }
    #[cfg(not(all(feature = "native", not(target_arch = "wasm32"))))]
    {
        let _ = (fileNamePrefix, workingDir, logFile);
        1
    }
}

/// `CodegenWasmJit.finishCompile`: compile the modules of the run ahead of it, so
/// the cost counts as `timeCompile`.
pub fn finishCompile(fileNamePrefix: ArcStr) -> Result<()> {
    c_model::prepare(&fileNamePrefix).unwrap_or(Ok(()))
}
