//! Entry points: those of the MetaModelica package `Codegen`, and
//! [`compile_wasm`] for the wasm-jit target.

use super::*;

/// `Codegen.nativeEquations`: compile the model to object files for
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
        Err("Codegen: not in this build")
    }
}

/// `Codegen.nativeFmu`: the binaries of the FMU in `fmuDir` for the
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
        Err("Codegen: not in this build")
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
    use super::lower::c_layout;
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
    let host = platform::host_platform();
    let mut platforms: Vec<&'static platform::Platform> = Vec::new();
    for name in names.split(',').map(str::trim).filter(|n| !n.is_empty()) {
        let found = match name {
            "static" | "dynamic" => host,
            _ => platform::lookup(name),
        };
        let Some(p) = found else {
            compiler_error(format!("Unknown FMU platform {name}."));
            return Err("Codegen: unknown platform");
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
    let count = platforms.len();
    for (i, p) in platforms.into_iter().enumerate() {
        let Some(machine) = super::machine::Machine::of_triple(p.triple) else {
            compiler_error(format!(
                "--simCodeTarget={} cannot compile an FMU for {}.",
                target_flag(target),
                p.fmi
            ));
            return Err("Codegen: unsupported platform");
        };
        metamodelica::cancel::report_fmu_platform(p.fmi, i + 1, count);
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
                    return Err("Codegen: C code in the model");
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
                .join(platform::fmi_dir(p, dir_version))
                .join(platform::loader_file_name(p, &prefix)),
        };
        let linked = super::fmu_link::link(&fmu, is_host);
        remove();
        if let Err(e) = linked {
            compiler_error(format!("Linking the FMU for {} failed: {e}", p.fmi));
            return Err("Codegen: link failed");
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

/// `Codegen.fmuPlatform`: the FMI 3.0 platform tuple of a platform name
/// of `buildModelFMU`, empty for other names.
pub fn fmuPlatform(name: ArcStr) -> ArcStr {
    let found = match name.as_str() {
        "static" | "dynamic" => platform::host_platform(),
        name => platform::lookup(name),
    };
    found.map_or_else(ArcStr::default, |p| ArcStr::from(p.fmi))
}

/// `Codegen.nativeCompileTick`: tick `RT_CLOCK_BUILD_MODEL` as if it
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

/// `Codegen.nativeCompileAccumulate`: accumulate the seconds of the last
/// `nativeEquations` compile on this thread on `clockIndex`.
pub fn nativeCompileAccumulate(clockIndex: i32) -> Result<metamodelica::Real> {
    #[cfg(feature = "native")]
    let busy = native::compiled_here();
    #[cfg(not(feature = "native"))]
    let busy = std::time::Duration::ZERO;
    openmodelica_util::System::realtimeTickBefore(clockIndex, u64::try_from(busy.as_nanos()).unwrap_or(u64::MAX))?;
    openmodelica_util::System::realtimeAccumulate(clockIndex)
}

/// `Codegen.linkModel`: 0 when the model is linked with the lld of the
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

/// A model compiled to a wasm side module of the C+Rust simulation runtime.
pub struct WasmModel {
    pub wasm: Vec<u8>,
    /// The C source to build and load with it.
    pub include_unit: Option<String>,
}

pub fn compile_wasm(
    sim_code: &metamodelica::Ref<SimCode::SimCode>,
    prefix: &str,
    guid: &str,
    linearization: &str,
) -> Result<WasmModel> {
    let model = native::compile(sim_code, prefix, guid, linearization, native::Target::Wasm)?;
    Ok(WasmModel {
        wasm: model.wasm.ok_or("Codegen: no module (internal error)")?,
        include_unit: model.include_unit,
    })
}
