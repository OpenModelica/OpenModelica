//! A wasm FMU of a model compiled for the runtime module: an fmi-ls-wasm
//! component linked from `libc.so`, the runtime with its FMI 3.0 interfaces,
//! the model and the model's libraries.

use super::c_model::CModel;
use super::*;

/// The FMU runtime without the `__c_longjmp` tag import that wasm-ld leaves in
/// a PIC module that also defines the tag: the component linker cannot bind a
/// library's import to its own export.
fn fmu_runtime() -> Result<&'static [u8]> {
    static RUNTIME: OnceLock<Option<Vec<u8>>> = OnceLock::new();
    let rt = RUNTIME.get_or_init(|| {
        let blob = openmodelica_wasm_jit::FMU_RUNTIME_WASIP1();
        (!blob.is_empty()).then(|| drop_tag_import(blob, "__c_longjmp").unwrap_or_else(|| blob.to_vec()))
    });
    match rt {
        Some(bytes) => Ok(bytes),
        None => {
            record_error("CodegenWasmJit: this omc has no wasm FMU runtime (fmu_runtime_wasip1.wasm)".to_string());
            Err("CodegenWasmJit: no wasm FMU runtime")
        }
    }
}

/// `module` without its tag import `name`, if it imports one and defines the
/// same tag; `None` if there is nothing to drop.
fn drop_tag_import(module: &[u8], name: &str) -> Option<Vec<u8>> {
    use wasm_encoder::reencode::{Error, Reencode, utils};
    let mut tags = 0u32;
    let mut dropped = None;
    let mut exported = false;
    for payload in wasmparser::Parser::new(0).parse_all(module).flatten() {
        match payload {
            wasmparser::Payload::ImportSection(r) => {
                for imp in r.into_imports().flatten() {
                    if let wasmparser::TypeRef::Tag(_) = imp.ty {
                        if imp.name == name {
                            dropped = Some(tags);
                        }
                        tags += 1;
                    }
                }
            }
            wasmparser::Payload::ExportSection(r) => {
                exported |= r
                    .into_iter()
                    .flatten()
                    .any(|e| e.name == name && e.kind == wasmparser::ExternalKind::Tag);
            }
            _ => {}
        }
    }
    let dropped = dropped.filter(|_| exported)?;
    struct Drop<'a> {
        name: &'a str,
        dropped: u32,
    }
    impl Reencode for Drop<'_> {
        type Error = std::convert::Infallible;
        fn tag_index(&mut self, tag: u32) -> std::result::Result<u32, Error<Self::Error>> {
            Ok(if tag > self.dropped { tag - 1 } else { tag })
        }
        fn parse_imports(
            &mut self,
            section: &mut wasm_encoder::ImportSection,
            imports: wasmparser::Imports<'_>,
        ) -> std::result::Result<(), Error<Self::Error>> {
            match imports {
                wasmparser::Imports::Single(_, imp)
                    if imp.name == self.name && matches!(imp.ty, wasmparser::TypeRef::Tag(_)) =>
                {
                    Ok(())
                }
                other => utils::parse_imports(self, section, other),
            }
        }
    }
    let mut m = wasm_encoder::Module::new();
    Drop { name, dropped }
        .parse_core_module(&mut m, wasmparser::Parser::new(0), module)
        .ok()?;
    Some(m.finish())
}

/// The component of `model`.
pub(super) fn link_component(model: &CModel) -> Result<Vec<u8>> {
    let runtime = fmu_runtime()?;
    let mut l = wit_component::Linker::default();
    l.encoder().validate(true);
    // A library before the runtime, so a symbol it defines wins.
    for lib in &model.libs {
        l.library(&lib.name, &drop_redundant_initialize(&lib.bytes), false)
            .map_err(link_err)?;
    }
    l.library("libSimulationRuntimeRust.so", runtime, false)
        .map_err(link_err)?;
    l.library(
        "om_ext_native.so",
        &natives_bridge(natives_table(model).is_some())?,
        false,
    )
    .map_err(link_err)?;
    l.library("model", &model.wasm, false).map_err(link_err)?;
    l.library("libc.so", LIBC_PIC(), false).map_err(link_err)?;
    l.encoder()
        .adapter("wasi_snapshot_preview1", WASI_P1_ADAPTER())
        .map_err(link_err)?;
    l.encode().map_err(link_err)
}

/// The marshalling table of the model's native externals stub, if it has one.
fn natives_table(model: &CModel) -> Option<String> {
    model.libs.iter().find_map(|l| {
        openmodelica_wasm_jit::dylink::custom_section(&l.bytes, super::ext_libs::NATIVES_SECTION)
            .map(|t| String::from_utf8_lossy(t).into_owned())
    })
}

/// What the FMU runtime calls `om:ext/native` through: the import itself when the
/// model has native externals, else a trap, so only such an FMU imports it.
fn natives_bridge(serves: bool) -> Result<Vec<u8>> {
    const RAW: &str = "omc_ext_native_call_raw";
    let mut types = we::TypeSection::new();
    types.ty().function([we::ValType::I32; 4], []);
    let mut m = we::Module::new();
    m.section(&types);
    if serves {
        let mut imports = we::ImportSection::new();
        imports.import("om:ext/native@0.1.0", "call", we::EntityType::Function(0));
        let mut exports = we::ExportSection::new();
        exports.export(RAW, we::ExportKind::Func, 0);
        m.section(&imports).section(&exports);
    } else {
        let mut functions = we::FunctionSection::new();
        functions.function(0);
        let mut exports = we::ExportSection::new();
        exports.export(RAW, we::ExportKind::Func, 0);
        let mut code = we::CodeSection::new();
        let mut f = we::Function::new([]);
        f.instruction(&we::Instruction::Unreachable);
        f.instruction(&we::Instruction::End);
        code.function(&f);
        m.section(&functions).section(&exports).section(&code);
    }
    let mut bytes = add_dylink0_sized(&m.finish(), 0, 0, 0);
    if serves {
        let mut resolve = wit_parser::Resolve::default();
        let world = resolve
            .push_str(
                "om-ext.wit",
                include_str!("../../../openmodelica_fmi3_wasm/wit/deps/om-ext/native.wit"),
            )
            .and_then(|_| {
                resolve.push_str(
                    "bridge.wit",
                    "package om:bridge; world bridge { import om:ext/native@0.1.0; }",
                )
            })
            .and_then(|pkg| resolve.select_world(&[pkg], Some("bridge")))
            .map_err(link_err)?;
        wit_component::embed_component_metadata(
            &mut bytes,
            &resolve,
            world,
            wit_component::StringEncoding::UTF8,
            false,
        )
        .map_err(link_err)?;
    }
    Ok(bytes)
}

/// The FMU's copy of the natives table, its libraries named by file name, and the
/// libraries for this machine's platform.
fn natives_entries(table: &str, version: &str) -> Result<Vec<(String, Vec<u8>)>> {
    let dir = native_fmu::fmi_dir(natives_platform()?, version);
    let (shipped, mut entries) = native_libraries(table, &format!("binaries/{dir}"))?;
    entries.push((NATIVE_TABLE.to_string(), shipped.into_bytes()));
    Ok(entries)
}

/// This machine's platform, whose native code the FMU's external functions run.
fn natives_platform() -> Result<&'static native_fmu::Platform> {
    native_fmu::host_platform().ok_or_else(|| {
        record_error("CodegenWasmJit: this platform cannot serve native external functions from an FMU".to_string());
        "CodegenWasmJit: no native platform for the FMU's external functions"
    })
}

/// The natives table with its libraries named by file name, and the libraries
/// as entries under `dir`.
fn native_libraries(table: &str, dir: &str) -> Result<(String, Vec<(String, Vec<u8>)>)> {
    let mut entries = Vec::new();
    let mut shipped = String::new();
    for line in table.lines() {
        match line.strip_prefix("lib ") {
            Some(path) => {
                let file = std::path::Path::new(path)
                    .file_name()
                    .map(|f| f.to_string_lossy().into_owned())
                    .unwrap_or_else(|| path.to_string());
                let bytes = std::fs::read(path).map_err(|e| {
                    record_error(format!("CodegenWasmJit: cannot read {path}: {e}"));
                    "CodegenWasmJit: cannot read a native external library"
                })?;
                entries.push((format!("{dir}/{file}"), bytes));
                shipped.push_str(&format!("lib {file}\n"));
            }
            None => {
                shipped.push_str(line);
                shipped.push('\n');
            }
        }
    }
    Ok((shipped, entries))
}

/// Where an unzipped export keeps what an OpenModelica importer links itself:
/// the model module, its own libraries in `lib/`, and the native code of its
/// external functions in a directory per platform. The FMU needs it to run, so
/// it goes under `resources/` (FMI 3.0.1, section 2.5.1.5); any tool may delete
/// what is in `extra/` (section 2.5.1.6).
pub(super) const LINKED_DIR: &str = "resources/org.openmodelica.wasm-jit";

/// `openmodelica_ext_native::TABLE_FILE` in the FMU.
const NATIVE_TABLE: &str = "resources/native_externals.txt";

/// `CodegenWasmJit.emitFmu`.
#[allow(clippy::too_many_arguments)]
pub fn emitFmu(
    sim_code: metamodelica::Ref<SimCode::SimCode>,
    fmu_path: ArcStr,
    guid: ArcStr,
    model_description: ArcStr,
    ls_dae_manifest: ArcStr,
    documentation_dir: ArcStr,
    terminals_dir: ArcStr,
    model_icon: ArcStr,
    simulation_flags_json: ArcStr,
    resources_dir: ArcStr,
    linearization: ArcStr,
) -> Result<()> {
    super::entry::sync_engine_threading()?;
    emit(
        &sim_code,
        &fmu_path,
        &guid,
        &model_description,
        &ls_dae_manifest,
        &documentation_dir,
        &terminals_dir,
        &model_icon,
        &simulation_flags_json,
        &resources_dir,
        &linearization,
    )
}

/// The FMU export (`emit_fmu`) on the runtime module. `resources_dir` holds what
/// the runtime reads: `<prefix>_init.bin`, `_paramdeps.bin` and `_info.json`.
#[allow(clippy::too_many_arguments)]
fn emit(
    sim_code: &metamodelica::Ref<SimCode::SimCode>,
    fmu_path: &str,
    guid: &str,
    model_description: &str,
    ls_dae_manifest: &str,
    documentation_dir: &str,
    terminals_dir: &str,
    model_icon: &str,
    simulation_flags_json: &str,
    resources_dir: &str,
    linearization: &str,
) -> Result<()> {
    // Building the model takes seconds; a host that compiles the native platforms
    // out of process can spend them loading its compiler.
    if !requested_native_platforms().is_empty() {
        native_fmu::preload_aot_compiler();
    }
    let errs_before = openmodelica_util::Error::getNumErrorMessages();
    let outcome = (|| -> Result<()> {
        let model = super::c_model::compile(sim_code, guid, linearization)?;
        export_phase("FMU model module");
        let bare = fmu_directory();
        let version = fmi_version();
        // An unzipped export is for an OpenModelica importer, which links the model
        // module against the FMU runtime it compiled once. A component is compiled
        // whole, the runtime with every model.
        let linked = bare
            && version == "3.0"
            && requested_native_platforms().is_empty()
            && std::env::var("OMC_WASM_LINKED_ARTIFACT").as_deref() != Ok("0");
        let component = if linked { Vec::new() } else { link_component(&model)? };
        if !linked {
            export_phase("FMU component link");
        }
        let model_id = model_name_prefix(sim_code);
        let mut entries = vec![(
            "modelDescription.xml".to_string(),
            declare_log_streams(model_description).into_bytes(),
        )];
        if !ls_dae_manifest.is_empty() {
            entries.push((LS_DAE_MANIFEST.to_string(), ls_dae_manifest.as_bytes().to_vec()));
        }
        if !bare {
            add_directory(&mut entries, documentation_dir, "documentation");
            add_directory(&mut entries, terminals_dir, "terminalsAndIcons");
            if !model_icon.is_empty()
                && let Ok(bytes) = openmodelica_wasi::fs::read(model_icon)
            {
                entries.push(("model.png".to_string(), bytes));
            }
        }
        add_directory(&mut entries, resources_dir, "resources");
        if !simulation_flags_json.is_empty() {
            entries.push((
                format!("resources/{}_flags.json", sim_code.fileNamePrefix),
                simulation_flags_json.as_bytes().to_vec(),
            ));
        }
        let host = if linked {
            None
        } else {
            let host = compile_for_host(&component, bare);
            add_native_platforms(&mut entries, &component, &model_id, &version, host.as_ref())?;
            export_phase("FMU precompile");
            host
        };
        if linked {
            entries.push((format!("{LINKED_DIR}/{model_id}.wasm"), model.wasm.clone()));
            for lib in super::c_model::own_libraries(&model) {
                let file = std::path::Path::new(&lib.name)
                    .file_name()
                    .map_or_else(|| lib.name.clone(), |f| f.to_string_lossy().into_owned());
                entries.push((format!("{LINKED_DIR}/lib/{file}"), lib.bytes.clone()));
            }
            if let Some(table) = natives_table(&model) {
                let dir = format!("{LINKED_DIR}/{}", natives_platform()?.fmi);
                entries.extend(native_libraries(&table, &dir)?.1);
            }
        } else if version == "2.0" {
            if requested_native_platforms().is_empty() {
                record_error(format!(
                    "CodegenWasmJit: an FMI 2.0 FMU can only be loaded through a native binary — \
                     fmi-ls-wasm, which is what platforms={{\"wasm\"}} alone produces, is layered on \
                     FMI 3.0. Add the platforms to serve ({}), or export with version=\"3.0\".",
                    native_fmu::available().join(", ")
                ));
                return Err("CodegenWasmJit: an FMI 2.0 FMU needs a native platform");
            }
            entries.push((
                "resources/fmi2vr.json".to_string(),
                fmi2_vr_offsets(sim_code)?.into_bytes(),
            ));
            if let Some(table) = natives_table(&model) {
                entries.extend(natives_entries(&table, &version)?);
            }
            entries.push((format!("resources/{model_id}.wasm"), component));
        } else if let Some(table) = natives_table(&model) {
            // It imports `om:ext/native`, which no fmi-ls-wasm host defines.
            let _ = openmodelica_util::Error::addCompilerNotification(ArcStr::from(format!(
                "This FMU calls `external \"C\"` functions of a platform library, so its wasm binary \
                 imports `om:ext/native`, which fmi-ls-wasm does not define. It is at \
                 `resources/{model_id}.wasm` rather than `binaries/wasm32-wasip2/`, and runs only \
                 in an OpenModelica host or through one of the FMU's native platform binaries."
            )));
            entries.extend(natives_entries(&table, &version)?);
            entries.push((format!("resources/{model_id}.wasm"), component));
        } else {
            entries.push((format!("binaries/wasm32-wasip2/{model_id}.wasm"), component));
            entries.push((LS_WASM_MANIFEST.to_string(), ls_wasm_manifest().into_bytes()));
        }
        for path in lst(&sim_code.modelInfo.resourcePaths) {
            add_resource(&mut entries, path);
        }
        add_visual_xml(&mut entries, &sim_code.fileNamePrefix);
        let (packed, how) = if bare {
            write_directory(fmu_path, &entries)?;
            (entries.iter().map(|(_, b)| b.len()).sum::<usize>(), "unzipped")
        } else {
            let fmu = openmodelica_zip::zip_entries(&entries).map_err(|e| {
                record_error(format!("CodegenWasmJit: {e}"));
                "CodegenWasmJit: cannot zip the FMU"
            })?;
            let n = fmu.len();
            write_output(fmu_path, &fmu).map_err(|_| "CodegenWasmJit: cannot write .fmu")?;
            (n, "zipped")
        };
        // `simulate(resimulateExecutable=)` of this export runs the model.
        let stem = std::path::Path::new(fmu_path)
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or_default();
        super::c_model::remember(stem, model);
        #[cfg(all(feature = "artifact", not(target_arch = "wasm32")))]
        if let Some(a) = &host {
            let path = std::path::Path::new(fmu_path);
            let resources = path.join("resources");
            if bare && resources.is_dir() {
                a.use_resources(&resources);
            }
            artifact::remember(path, a.clone());
        }
        export_phase(&format!(
            "FMU write ({} MB {how})",
            (packed as f64 / 1.0e6 * 10.0).round() / 10.0
        ));
        Ok(())
    })();
    if let Err(e) = &outcome {
        if openmodelica_util::Error::getNumErrorMessages() == errs_before {
            record_error(format!(
                "CodegenWasmJit: cannot build the FMI {} FMU: {e}",
                fmi_version()
            ));
        }
    }
    outcome
}

/// The runtime's `-lv` streams as log categories of an FMI 3.0 export, so an
/// importer can ask the FMU for the trace `simulate()` would print.
fn declare_log_streams(model_description: &str) -> String {
    let end = model_description
        .find("</LogCategories>")
        .filter(|_| fmi_version() == "3.0");
    let Some(end) = end else {
        return model_description.to_string();
    };
    let categories: String = omclog::STREAM_NAME[1..]
        .iter()
        .map(|s| format!("      <Category name=\"{s}\" />\n"))
        .collect();
    format!(
        "{}{categories}    {}",
        &model_description[..end],
        &model_description[end..]
    )
}

/// The FMI version being exported, `"3.0"` unless `buildModelFMU` asked otherwise.
fn fmi_version() -> String {
    let v =
        openmodelica_util::Flags::getConfigString(openmodelica_util::Flags::FMI_VERSION.clone()).unwrap_or_default();
    if v.is_empty() { "3.0".to_string() } else { v.to_string() }
}

/// `--fmuDirectory`: write the export as an unzipped directory holding only what
/// an OpenModelica importer reads, rather than a portable FMU in a zip.
fn fmu_directory() -> bool {
    openmodelica_util::Flags::getConfigBool(openmodelica_util::Flags::FMU_DIRECTORY.clone()).unwrap_or(false)
}

/// A `-d=execstat` phase, beside the `FMU modelDescription.xml` ones the
/// MetaModelica side emits. Not a compiler notification: those reach
/// `getErrorString()`, where a timing makes every FMU test depend on the clock.
fn export_phase(name: &str) {
    let _ = openmodelica_util::ExecStat::execStat(&ArcStr::from(name));
}

/// The platforms `platforms={...}` named besides `"wasm"`.
fn requested_native_platforms() -> Vec<String> {
    openmodelica_util::Flags::getConfigString(openmodelica_util::Flags::FMU_NATIVE_PLATFORMS.clone())
        .unwrap_or_default()
        .split(',')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
        .collect()
}

/// Per platform named in `platforms={...}` besides `"wasm"`: the component
/// compiled ahead of time for it, plus the loader that serves the FMI C API from
/// that artifact. The FMU then works with a WebAssembly-unaware importer.
/// Compile the component for this machine and keep it, so the runs that follow
/// the export in this session neither serialize it nor read it back.
///
/// An unzipped export is for this omc, so it is always compiled — and then the
/// `.cwasm` need not be written at all unless `platforms` asked for one. A zipped
/// export is only compiled here if it is going to carry this machine's artifact
/// anyway. `None` if the engine refuses it; the caller then falls back to
/// [`native_fmu::precompile`].
#[cfg(all(feature = "artifact", not(target_arch = "wasm32")))]
fn compile_for_host(
    component: &[u8],
    bare: bool,
) -> Option<std::sync::Arc<openmodelica_fmi_driver::component::WasmArtifact>> {
    let host = native_fmu::host_platform()?;
    // An unzipped export is for this omc: compiling here means the runs that
    // follow take the live component rather than each compiling it again.
    if !bare
        && !requested_native_platforms()
            .iter()
            .any(|n| native_fmu::lookup(n).is_some_and(|p| p.fmi == host.fmi))
    {
        return None;
    }
    // The resources it reads through are written after this, so the caller points
    // it at them ([`WasmArtifact::use_resources`]) and remembers it then.
    Some(std::sync::Arc::new(
        openmodelica_fmi_driver::component::WasmArtifact::compile(component, None).ok()?,
    ))
}

#[cfg(not(all(feature = "artifact", not(target_arch = "wasm32"))))]
fn compile_for_host(_component: &[u8], _bare: bool) -> Option<()> {
    None
}

/// The `.cwasm` for `platform`: serialized out of what [`compile_for_host`] just
/// compiled when it is this machine's, and a cross-compile otherwise.
#[cfg(all(feature = "artifact", not(target_arch = "wasm32")))]
fn host_cwasm(
    host: Option<&std::sync::Arc<openmodelica_fmi_driver::component::WasmArtifact>>,
    platform: &native_fmu::Platform,
    component: &[u8],
) -> Result<Vec<u8>> {
    match host.filter(|_| native_fmu::host_platform().is_some_and(|h| h.fmi == platform.fmi)) {
        Some(a) => a.serialize().map_err(|e| {
            record_error(format!(
                "CodegenWasmJit: serializing the artifact for {}: {e}",
                platform.fmi
            ));
            "CodegenWasmJit: cannot serialize the compiled artifact"
        }),
        None => native_fmu::precompile(component, platform),
    }
}

#[cfg(not(all(feature = "artifact", not(target_arch = "wasm32"))))]
fn host_cwasm(_host: Option<&()>, platform: &native_fmu::Platform, component: &[u8]) -> Result<Vec<u8>> {
    native_fmu::precompile(component, platform)
}

/// Per platform named in `platforms={...}` besides `"wasm"`: the component
/// compiled ahead of time for it, and the loader that serves the FMI C API from
/// it, so the FMU works with an importer that knows no WebAssembly.
fn add_native_platforms(
    entries: &mut Vec<(String, Vec<u8>)>,
    component: &[u8],
    model_id: &str,
    version: &str,
    #[cfg(all(feature = "artifact", not(target_arch = "wasm32")))] host: Option<
        &std::sync::Arc<openmodelica_fmi_driver::component::WasmArtifact>,
    >,
    #[cfg(not(all(feature = "artifact", not(target_arch = "wasm32"))))] host: Option<&()>,
) -> Result<()> {
    for name in requested_native_platforms() {
        let Some(platform) = native_fmu::lookup(&name) else {
            record_error(format!(
                "CodegenWasmJit: `{name}` is not a platform a wasm FMU can be built for. \
                 Available: {}.",
                native_fmu::PLATFORMS
                    .iter()
                    .map(|p| p.fmi)
                    .collect::<Vec<_>>()
                    .join(", ")
            ));
            return Err("CodegenWasmJit: unknown FMU platform");
        };
        let dir = native_fmu::fmi_dir(platform, version);
        let Some(loader) = native_fmu::loader(platform) else {
            record_error(format!(
                "CodegenWasmJit: this omc has no FMI loader library for `{}`, so an FMU \
                 cannot serve that platform. Available: {}. Rebuild omc with \
                 OMC_FMU_NATIVE_TARGETS={} to add it.",
                platform.fmi,
                native_fmu::available().join(", "),
                platform.triple
            ));
            return Err("CodegenWasmJit: no FMU loader for the requested platform");
        };
        let cwasm = host_cwasm(host, platform, component)?;
        entries.push((
            format!("binaries/{dir}/{}", native_fmu::loader_file_name(platform, model_id)),
            loader,
        ));
        entries.push((format!("binaries/{dir}/{model_id}.cwasm"), cwasm));
    }
    Ok(())
}

/// Ship the -d=visxml scene as a resource (the <Visualization> annotation
/// points at it), plus the CAD files it references so the scene is
/// self-contained. openmodelica_wasi::fs, not std::fs, which no-ops on wasm.
fn add_visual_xml(entries: &mut Vec<(String, Vec<u8>)>, prefix: &str) {
    if !openmodelica_util::Flags::isSet(openmodelica_util::Flags::VISUAL_XML.clone()).unwrap_or(false) {
        return;
    }
    let visual = format!("{prefix}_visual.xml");
    let Ok(data) = openmodelica_wasi::fs::read(&visual) else {
        return;
    };
    let xml = String::from_utf8_lossy(&data).into_owned();
    entries.push((format!("resources/{visual}"), data));
    for uri in cad_type_refs(&xml) {
        let base = cad_basename(&uri);
        if let Ok(path) = metamodelica::uriToFilename(ArcStr::from(uri.as_str())) {
            if let Ok(bytes) = openmodelica_wasi::fs::read(&path) {
                entries.push((format!("resources/{base}"), bytes));
            }
        }
    }
}

/// `fmi2GetReal` and friends name a base type, not a value-reference space: the
/// loader recovers the component's value reference by adding the offset for the
/// type the call names (`SimCodeUtil.getFMI2ValueReferenceOffsets`).
fn fmi2_vr_offsets(sim_code: &SimCode::SimCode) -> Result<String> {
    let offsets = openmodelica_codegen_util::SimCodeCodegenUtil::getFMI2ValueReferenceOffsets(&sim_code.modelInfo);
    let [real, integer, boolean, string] = lst(&offsets).collect::<Vec<_>>()[..] else {
        return Err("CodegenWasmJit: expected four FMI 2.0 value-reference offsets");
    };
    Ok(format!(
        "{{\"real\":{real},\"integer\":{integer},\"boolean\":{boolean},\"string\":{string}}}\n"
    ))
}

/// The distinct CAD file references (`<type>` values ending in a CAD extension)
/// in a `_visual.xml`, in document order.
fn cad_type_refs(visual_xml: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut rest = visual_xml;
    while let Some(i) = rest.find("<type>") {
        rest = &rest[i + "<type>".len()..];
        let Some(j) = rest.find("</type>") else { break };
        let t = &rest[..j];
        let lower = t.to_ascii_lowercase();
        if [".dxf", ".stl", ".obj", ".3ds"].iter().any(|e| lower.ends_with(e)) && !out.iter().any(|s| s == t) {
            out.push(t.to_string());
        }
        rest = &rest[j + "</type>".len()..];
    }
    out
}

/// The FMU-resource file name for a CAD reference (its basename).
fn cad_basename(uri: &str) -> &str {
    uri.rsplit(['/', '\\']).next().unwrap_or(uri)
}

/// `adapter` is `(plain, with-SUNDIALS)`; the second is picked for a method that needs
/// CVODE/IDA and is empty for Model Exchange.
/// `openmodelica_fmi::lsdae::MANIFEST_PATH`, which the web build does not link.
const LS_DAE_MANIFEST: &str = "extra/org.fmi-standard.fmi-ls-dae/fmi-ls-manifest.xml";

/// `openmodelica_fmi::lswasm::{MANIFEST_PATH, LS_VERSION}`, for the same reason.
const LS_WASM_MANIFEST: &str = "extra/org.modelica.fmi-ls-wasm/manifest.xml";

const LS_WASM_VERSION: &str = "0.1.0-draft+1804e6c";

fn ls_wasm_manifest() -> String {
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>
<fmiLayeredStandardManifest
  xmlns:fmi-ls=\"http://fmi-standard.org/fmi-ls-manifest\"
  fmi-ls:fmi-ls-name=\"org.modelica.fmi-ls-wasm\"
  fmi-ls:fmi-ls-version=\"{LS_WASM_VERSION}\"
  fmi-ls:fmi-ls-description=\"FMI Layered Standard for WebAssembly\"/>
"
    )
}

fn link_err(e: impl core::fmt::Debug) -> &'static str {
    record_error(format!("CodegenWasmJit: FMI3 component link failed: {e:?}"));
    "CodegenWasmJit: FMI3 component link failed"
}
