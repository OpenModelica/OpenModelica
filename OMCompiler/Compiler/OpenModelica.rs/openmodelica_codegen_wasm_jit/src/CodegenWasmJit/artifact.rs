//! Simulating a **wasm artifact**: what one wasm FMU export produces and three
//! ways of running it.
//!
//! `buildModelFMU(M, fmuType="me_cs", version="3.0")` under
//! `--simCodeTarget=wasm-jit` writes `M.fmu`; `simulate(M,
//! resimulateExecutable="M.fmu", simflags=…)` runs it here, without translating
//! the model again:
//!
//! | `-s` | what runs |
//! | --- | --- |
//! | absent, or an ordinary solver | the model this session exported, simulated as usual |
//! | `fmi3:me[:solver]` | Model Exchange, this process integrating (DASKR by default; with `-daeMode`, IDA over the FMU's fmi-ls-dae residuals) |
//! | `fmi3:cs` | Co-Simulation, the artifact integrating itself |
//!
//! The FMU is an fmi-ls-wasm component, which any FMI tool can also open. An
//! unzipped (`--fmuDirectory`) FMI 3.0 export holds the model module instead,
//! which this omc links against the FMU runtime it compiled once
//! ([`super::linked_fmi`]). Every phase is timed and reported in the run's log.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, LazyLock, Mutex};
use std::time::Instant;

use openmodelica_fmi::{Fmu, InterfaceKind};
use openmodelica_fmi_driver::component::WasmArtifact;
use openmodelica_fmi_driver::{Options, Solver, cs, me};
use openmodelica_sim_meta::omclog;

use super::split_simflags;

/// Artifacts this omc has already compiled, by where they were written.
///
/// The export compiles the component to machine code; a run in the same session
/// would otherwise write that out, read it back and relocate it for nothing.
/// Keyed by path, so a re-export of the same name replaces it.
static COMPILED: LazyLock<Mutex<HashMap<PathBuf, Arc<WasmArtifact>>>> = LazyLock::new(|| Mutex::new(HashMap::new()));

/// An absolute key for `path`, resolvable *before* it exists: the export
/// remembers what it compiled under the name it is about to write, and the run
/// that follows looks it up under the name it now finds.
fn canonical(path: &Path) -> PathBuf {
    let Some(name) = path.file_name() else {
        return path.to_path_buf();
    };
    let parent = match path.parent() {
        Some(p) if !p.as_os_str().is_empty() => p.to_path_buf(),
        _ => PathBuf::from("."),
    };
    std::fs::canonicalize(parent)
        .map(|d| d.join(name))
        .unwrap_or_else(|_| path.to_path_buf())
}

pub fn remember(path: &Path, artifact: Arc<WasmArtifact>) {
    COMPILED
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .insert(canonical(path), artifact);
}

fn recall(path: &Path) -> Option<Arc<WasmArtifact>> {
    COMPILED
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .get(&canonical(path))
        .cloned()
}

/// Which of the artifact's three faces a run asked for.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Face {
    Simulation,
    /// The integrator named after `fmi3:me:`; `None` leaves the choice to the mode.
    ModelExchange(Option<Solver>),
    CoSimulation,
}

/// Read `-s fmi3:…` out of the flag list. Returns the face and the flags with
/// the selector removed, since `simflags::parse` knows nothing about it.
///
/// Both spellings C accepts are: `-s=<v>` and `-s <v>`.
pub fn select_face(simflags: &str) -> std::result::Result<(Face, String), String> {
    let args = split_simflags(simflags);
    let mut out: Vec<String> = Vec::with_capacity(args.len());
    let mut face = Face::Simulation;
    let mut i = 0;
    while i < args.len() {
        let a = &args[i];
        let value = if let Some(v) = a.strip_prefix("-s=") {
            Some(v.to_string())
        } else if a == "-s" && i + 1 < args.len() {
            Some(args[i + 1].clone())
        } else {
            None
        };
        match value {
            Some(v) if v.starts_with("fmi3:") => {
                face = parse_face(&v)?;
                i += if a == "-s" { 2 } else { 1 };
                continue;
            }
            _ => {}
        }
        out.push(a.clone());
        i += 1;
    }
    Ok((face, out.join(" ")))
}

fn parse_face(v: &str) -> std::result::Result<Face, String> {
    let mut parts = v.split(':');
    parts.next(); // "fmi3"
    let kind = parts.next().unwrap_or("");
    let solver = parts.next().unwrap_or("");
    let unknown = |what: &str, name: &str| {
        format!(
            "wasm artifact: `-s {v}` names no interface this artifact serves: {what} `{name}`. \
             Use `fmi3:me[:<solver>]`, `fmi3:cs`, or a plain `-s=<solver>` for the artifact's own \
             simulation runtime."
        )
    };
    match kind {
        "me" => {
            let s = match solver {
                "" => None,
                // DASKR is the BDF integrator behind `-s=dassl`; both names reach it.
                "daskr" | "dassl" => Some(Solver::Dassl),
                name => Some(Solver::parse(name).ok_or_else(|| unknown("solver", name))?),
            };
            Ok(Face::ModelExchange(s))
        }
        // The FMU's own integrator is chosen when it is exported (`--fmiFlags=s:…`),
        // not here; naming it is allowed so the two spellings read alike.
        "cs" => Ok(Face::CoSimulation),
        name => Err(unknown("interface", name)),
    }
}

/// The artifact `resimulateExecutable` names, if it names one: a `.fmu`, zipped
/// or (`--fmuDirectory`) unzipped. It has to say `.fmu` outright — a bare prefix
/// is a model this session translated, and a leftover export of the same name
/// must not take a run away from it.
pub fn locate(prefix: &str) -> Option<PathBuf> {
    let path = Path::new(prefix);
    (path.extension().is_some_and(|e| e == "fmu") && path.exists()).then(|| path.to_path_buf())
}

/// The model this session translated for the export at `path`, when the run asks
/// for the artifact's own simulation: the ordinary simulation path runs it, with
/// the solvers and the `external "C"` ladder the runtime inside the artifact lacks.
pub fn translated(path: &Path, simflags: &str) -> Option<String> {
    if !matches!(select_face(simflags), Ok((Face::Simulation, _))) {
        return None;
    }
    let prefix = path.file_stem()?.to_str()?.to_string();
    super::c_model::is_compiled(&prefix).then_some(prefix)
}

/// The result name `simulate` derived from `resimulateExecutable` (`M.fmu_res.mat`),
/// with the artifact's own extension taken out of it.
pub fn plain_result_name(derived: &str) -> String {
    derived.replace(".fmu_res.", "_res.")
}

/// Where the result goes: `-r=` outright, else what `simulate` derived.
fn result_path(flags: &openmodelica_sim_meta::simflags::SimFlags, derived: &str) -> String {
    if let Some(r) = &flags.result_file {
        return r.clone();
    }
    let cleaned = plain_result_name(derived);
    match &flags.output_path {
        Some(dir) => format!(
            "{dir}/{}",
            Path::new(&cleaned).file_name().unwrap_or_default().to_string_lossy()
        ),
        None => cleaned,
    }
}

struct Loaded {
    /// Where the artifact's files are: itself when it was exported unzipped, the
    /// directory it was unpacked into otherwise.
    dir: PathBuf,
    form: Form,
    how: String,
    load_ms: f64,
}

enum Form {
    Component(Arc<WasmArtifact>),
    #[cfg(all(feature = "jit", not(feature = "engine-wasmer")))]
    Linked(Vec<u8>),
}

impl Loaded {
    /// The model description, which only the FMI interfaces need — and which is
    /// megabytes of XML for a big model, so only a run of them parses it.
    fn model_description(&self) -> std::result::Result<Fmu, String> {
        Fmu::from_dir(&self.dir).map_err(|e| format!("wasm artifact {}: {e}", self.dir.display()))
    }
}

/// The FMI platform tuple naming the `.cwasm` this machine can deserialize.
fn platform() -> Option<&'static str> {
    super::native_fmu::host_platform().map(|p| p.fmi)
}

/// Load the artifact out of a directory of files.
///
/// That is what makes a run cheap: `Component::deserialize_file` **maps** the
/// `.cwasm` instead of reading it, and nothing is inflated. An export written
/// with `--fmuDirectory` already is such a directory and is used where it lies;
/// a zipped one is unpacked beside itself once, since inflating a ten-megabyte
/// `.cwasm` per run is most of what a short simulation would otherwise cost.
fn load(path: &Path) -> std::result::Result<Loaded, String> {
    let t = Instant::now();
    #[cfg(all(feature = "jit", not(feature = "engine-wasmer")))]
    if let Some(model) = linked_model(path) {
        return Ok(Loaded {
            dir: path.to_path_buf(),
            how: format!(
                "model module linked against the cached FMU runtime{}",
                mb(model.len() as u64)
            ),
            form: Form::Linked(model),
            load_ms: ms(t),
        });
    }
    if let Some(artifact) = recall(path) {
        // Compiled before it was packed; its files are read from the unpacked copy.
        let dir = if path.is_dir() {
            path.to_path_buf()
        } else {
            let dir = unpacked_dir(path);
            unpack(path, &dir)?;
            let resources = dir.join("resources");
            if resources.is_dir() {
                artifact.use_resources(&resources);
            }
            dir
        };
        return Ok(Loaded {
            dir,
            form: Form::Component(artifact),
            how: "compiled by this omc".to_string(),
            load_ms: ms(t),
        });
    }
    let (dir, unpacked) = if path.is_dir() {
        (path.to_path_buf(), false)
    } else {
        let dir = unpacked_dir(path);
        let unpacked = unpack(path, &dir)?;
        (dir, unpacked)
    };
    // What `Modelica.Utilities.Files.loadResource` and a file-backed table read
    // through: the component sees this directory as its own root.
    let resources = dir.join("resources");
    let resources = resources.is_dir().then_some(resources);
    // Beside the platform's loader; `resources/<platform>.cwasm` in older exports.
    let cwasm = openmodelica_ext_native::binaries_dir(&dir)
        .and_then(|d| std::fs::read_dir(d).ok())
        .and_then(|rd| {
            rd.flatten()
                .map(|e| e.path())
                .find(|p| p.extension().is_some_and(|e| e == "cwasm"))
        })
        .or_else(|| {
            platform()
                .map(|p| dir.join(format!("resources/{p}.cwasm")))
                .filter(|p| p.is_file())
        });
    // A `.cwasm` is tied to one wasmtime build and one engine configuration; if
    // this omc is not the one that wrote it, compiling the component still works.
    if let Some(cwasm) = &cwasm {
        // Safety: the artifact was written by an OpenModelica export; a mismatch is
        // rejected by wasmtime rather than trusted.
        if let Ok(artifact) = unsafe { WasmArtifact::from_cwasm_file(cwasm, resources.as_deref()) } {
            let size = std::fs::metadata(cwasm).map(|m| m.len()).unwrap_or(0);
            return Ok(Loaded {
                form: Form::Component(Arc::new(artifact)),
                how: format!(
                    "{}.cwasm{}, mapped{}",
                    platform().unwrap_or("?"),
                    mb(size),
                    if unpacked { ", unpacked here" } else { "" }
                ),
                load_ms: ms(t),
                dir,
            });
        }
    }
    let fmu = Fmu::from_dir(&dir).map_err(|e| format!("wasm artifact {}: {e}", dir.display()))?;
    let component = component_bytes(&fmu).ok_or_else(|| {
        format!(
            "wasm artifact {}: no artifact this omc can load. It carries no {} and no wasm \
             component to compile one from; export it again with this omc.",
            path.display(),
            cwasm
                .map(|p| p.display().to_string())
                .unwrap_or_else(|| "*.cwasm".to_string())
        )
    })?;
    let artifact = WasmArtifact::compile(&component, resources.as_deref())
        .map_err(|e| format!("wasm artifact {}: {e}", path.display()))?;
    Ok(Loaded {
        form: Form::Component(Arc::new(artifact)),
        how: format!("compiled from the component{}", mb(component.len() as u64)),
        load_ms: ms(t),
        dir,
    })
}

/// The model module of an unzipped export in the linked form.
#[cfg(all(feature = "jit", not(feature = "engine-wasmer")))]
fn linked_model(path: &Path) -> Option<Vec<u8>> {
    let entry = std::fs::read_dir(path.join(super::c_fmu::LINKED_DIR))
        .ok()?
        .flatten()
        .map(|e| e.path())
        .find(|p| p.is_file() && p.extension().is_some_and(|e| e == "wasm"))?;
    std::fs::read(entry).ok()
}

/// The table of the external functions the natives stub among `libs` serves,
/// its libraries named by where they are in `dir`'s directory for this platform.
#[cfg(all(feature = "jit", not(feature = "engine-wasmer")))]
fn linked_natives(libs: &[super::ExtLibrary], dir: &Path) -> std::result::Result<Option<String>, String> {
    let Some(table) = libs
        .iter()
        .find_map(|l| openmodelica_wasm_jit::dylink::custom_section(&l.bytes, super::ext_libs::NATIVES_SECTION))
    else {
        return Ok(None);
    };
    let bin = platform()
        .map(|p| dir.join(p))
        .filter(|d| d.is_dir())
        .ok_or_else(|| format!("wasm artifact {}: no native code for this platform", dir.display()))?;
    let bin = std::fs::canonicalize(&bin).unwrap_or(bin);
    let lines: Vec<String> = String::from_utf8_lossy(table)
        .lines()
        .map(
            |l| match l.strip_prefix("lib ").and_then(|p| Path::new(p).file_name()) {
                Some(file) => format!("lib {}", bin.join(file).display()),
                None => l.to_string(),
            },
        )
        .collect();
    Ok(Some(lines.join("\n")))
}

/// Where the artifact is unpacked, beside itself so a second run finds it there.
fn unpacked_dir(path: &Path) -> PathBuf {
    let stem = path
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();
    path.with_file_name(format!("{stem}_artifact"))
}

/// Unpack the archive into `dir` unless a previous run already did. Returns
/// whether this call was the one that unpacked it.
fn unpack(path: &Path, dir: &Path) -> std::result::Result<bool, String> {
    let stamp = dir.join(".unpacked");
    let exported = std::fs::metadata(path).and_then(|m| m.modified()).ok();
    let ours = std::fs::metadata(&stamp).and_then(|m| m.modified()).ok();
    if let (Some(exported), Some(ours)) = (exported, ours)
        && ours >= exported
    {
        return Ok(false);
    }
    let fmu = Fmu::from_path(path).map_err(|e| format!("wasm artifact {}: {e}", path.display()))?;
    let io = |e: std::io::Error| format!("wasm artifact {}: {e}", dir.display());
    for name in fmu.names().to_vec() {
        let Some(data) = fmu.read(&name) else { continue };
        let out = dir.join(&name);
        if let Some(parent) = out.parent() {
            std::fs::create_dir_all(parent).map_err(io)?;
        }
        std::fs::write(&out, &*data).map_err(io)?;
    }
    std::fs::write(&stamp, b"").map_err(io)?;
    Ok(true)
}

fn component_bytes(fmu: &Fmu) -> Option<Vec<u8>> {
    let name = fmu
        .names()
        .iter()
        .find(|n| n.starts_with("binaries/wasm32-wasip2/") && n.ends_with(".wasm"))
        .or_else(|| {
            fmu.names()
                .iter()
                .find(|n| n.starts_with("resources/") && n.ends_with(".wasm"))
        })?
        .clone();
    fmu.read(&name).map(|b| b.into_owned())
}

fn ms(t: Instant) -> f64 {
    t.elapsed().as_secs_f64() * 1.0e3
}

/// Run `path` the way `face` says, writing the result file and returning the log
/// the caller puts in `<prefix>.log`.
pub fn run(path: &Path, face: Face, result_file: &str, simflags: &str) -> (std::result::Result<(), String>, String) {
    let mut log = String::new();
    // The artifact's platform libraries resolve the C runtime's `ModelicaError`.
    openmodelica_util::dynload::ensure_sim_libs();
    let loaded = match load(path) {
        Ok(l) => l,
        Err(e) => return (Err(e), log),
    };
    log.push_str(&format!(
        "LOG_STDOUT        | info    | wasm artifact loaded{} ({})\n",
        took(loaded.load_ms),
        loaded.how
    ));
    let flags = match super::install_sim_flags(simflags) {
        Ok(f) => f,
        Err(e) => return (Err(e), log),
    };
    let out = result_path(&flags, result_file);
    let res = match face {
        Face::Simulation => Err("this FMU's own simulation runs only in the session that exported it; \
             use `-s fmi3:me` or `-s fmi3:cs` to run it through its FMI interface"
            .to_string()),
        Face::ModelExchange(solver) => {
            // A bare `fmi3:me` integrates with the model's own `-s`, as the standalone would.
            let solver = match (solver, flags.dae_mode) {
                (None, false) => match flags.solver.and_then(master_solver) {
                    Some(s) => s,
                    None => {
                        if let Some(s) = flags.solver {
                            log.push_str(&format!(
                                "LOG_STDOUT        | info    | the Model Exchange master has no {s:?}; integrating with DASKR\n"
                            ));
                        }
                        Solver::Dassl
                    }
                },
                (None, true) | (Some(Solver::Ida), true) => Solver::Ida,
                (Some(s), false) => s,
                (Some(s), true) => {
                    return (
                        Err(format!(
                            "wasm artifact: -daeMode integrates with IDA; `-s fmi3:me:{}` cannot serve a residual form",
                            s.as_str()
                        )),
                        log,
                    );
                }
            };
            run_fmi(&loaded, &flags, &out, Some(solver), &mut log)
        }
        Face::CoSimulation => run_fmi(&loaded, &flags, &out, None, &mut log),
    };
    (res, log)
}

/// The master's integrator for a `-s` the standalone runtime knows; `None` for one
/// the master has no counterpart of.
fn master_solver(s: openmodelica_sim_meta::simflags::Solver) -> Option<Solver> {
    use openmodelica_sim_meta::simflags::Solver as S;
    Some(match s {
        S::Auto | S::Dassl => Solver::Dassl,
        S::Ida => Solver::Ida,
        S::Cvode => Solver::Cvode,
        S::Gbode => Solver::Gbode,
        S::Euler => Solver::Euler,
        S::GbodeShorthand | S::Optimization => return None,
    })
}

/// The run's `-variableFilter`, compiled. `None` keeps everything: an absent,
/// empty or `.*` pattern, or C's "Defaulting to outputting all variables".
fn compile_output_filter(
    flags: &openmodelica_sim_meta::simflags::SimFlags,
    log: &mut String,
) -> Option<openmodelica_util::System::Regex> {
    let pattern = flags
        .variable_filter
        .as_deref()
        .filter(|p| !p.is_empty() && *p != ".*")?;
    match openmodelica_util::System::Regex::new(&format!("^({pattern})$")) {
        Ok(re) => Some(re),
        Err(e) => {
            log.push_str(&format!(
                "LOG_STDOUT        | warning | Failed to compile regular expression: {pattern} \
                 with error: {e}. Defaulting to outputting all variables.\n"
            ));
            None
        }
    }
}

/// Model Exchange (this process integrates) or Co-Simulation (the FMU does).
fn run_fmi(
    loaded: &Loaded,
    flags: &openmodelica_sim_meta::simflags::SimFlags,
    out: &str,
    me_solver: Option<Solver>,
    log: &mut String,
) -> std::result::Result<(), String> {
    let fmu = loaded.model_description()?;
    let md = &fmu.model_description;
    let kind = if me_solver.is_some() {
        InterfaceKind::ModelExchange
    } else {
        InterfaceKind::CoSimulation
    };
    if md.interface(kind).is_none() {
        return Err(format!(
            "wasm artifact: it has no {} interface; export it with fmuType=\"me_cs\"",
            kind.as_str()
        ));
    }
    let mut opts = Options::from_model_description(md);
    // C's `read_experiment`: the run's flags win over what the export baked in.
    if let Some(v) = flags.start_time {
        opts.start_time = v;
    }
    if let Some(v) = flags.stop_time {
        opts.stop_time = v;
    }
    if let Some(v) = flags.tolerance {
        opts.tolerance = Some(v);
    }
    if let Some(v) = flags.step_size.filter(|h| *h > 0.0) {
        opts.step_size = v;
    }
    // The FMU's own `FILTERED_LOG` categories, which are not the `-lv` streams:
    // `-lv=LOG_STATS` asks the *runtime* for a block, not the FMU for a trace of
    // every event, so it alone leaves the FMI logger off.
    opts.logging_on = flags.has_log("LOG_EVENTS") || flags.has_log("LOG_NLS") || flags.has_log("LOG_DSS");
    opts.log_streams = flags.log.clone();
    opts.alarm = flags.alarm;
    // A run wedged inside one call into wasm never reaches the master's deadline;
    // the epoch alarm interrupts that (`OMC_WASM_HARD_ALARM`).
    openmodelica_wasm_jit::sim_runtime::set_alarm(flags.alarm);
    if let Some(s) = me_solver {
        opts.solver = s;
        if flags.dae_mode {
            opts.dae = Some(match fmu.ls_dae_manifest() {
                Some(Ok(m)) => m,
                Some(Err(e)) => return Err(format!("wasm artifact: fmi-ls-dae manifest: {e}")),
                None => {
                    return Err(
                        "wasm artifact: -daeMode asks for fmi-ls-dae, which this FMU does not declare \
                         (export the model with --daeMode)"
                            .to_string(),
                    );
                }
            });
        }
    }
    // C's `doOverride`, as far as FMI reaches: a parameter is settable in
    // Initialization Mode and nothing else is.
    for (name, value) in &flags.overrides {
        if matches!(name.as_str(), "startTime" | "stopTime" | "stepSize" | "tolerance") {
            continue;
        }
        let Some((v, vr, len)) = override_target(md, name) else {
            return Err(format!("wasm artifact: -override names no variable `{name}`"));
        };
        let Ok(value) = value.parse::<f64>() else {
            return Err(format!("wasm artifact: -override={name}={value} is not a number"));
        };
        if len != 1 {
            return Err(format!(
                "wasm artifact: -override={name} names an array of {len} elements; \
                 override them one at a time (`{name}[1]`)"
            ));
        }
        opts.parameters.push(openmodelica_fmi_driver::Parameter {
            value_reference: vr,
            ty: v.ty,
            values: vec![value],
        });
    }

    // The masters record here, so the columns the filter rejects are never sampled.
    let re = compile_output_filter(flags, &mut String::new());
    let emit = !(flags.noemit || flags.output_format.as_deref() == Some("empty"));
    let keep = |name: &str| emit && re.as_ref().is_none_or(|r| r.is_match(name));
    if re.is_some() || !emit {
        opts.keep = Some(&keep);
    }
    if emit {
        opts.result_file = Some(PathBuf::from(out));
    }
    let t = Instant::now();
    let name = instance_name(md);
    let (mut recorder, summary, elapsed) = match &loaded.form {
        Form::Component(a) => {
            let mut inst = match kind {
                InterfaceKind::ModelExchange => a.model_exchange(&name, &md.instantiation_token, opts.logging_on),
                _ => a.co_simulation(&name, &md.instantiation_token, opts.logging_on, opts.event_mode),
            }
            .map_err(|e| e.to_string())?;
            instantiated(log, kind, t);
            drive_logged(&mut inst, |i| i.output(), kind, md, &opts, log)?
        }
        #[cfg(all(feature = "jit", not(feature = "engine-wasmer")))]
        Form::Linked(model) => {
            let linked = loaded.dir.join(super::c_fmu::LINKED_DIR);
            let (libs, env, _) = super::c_model::libraries_of(model, Some(&linked.join("lib")));
            let natives = linked_natives(&libs, &linked)?;
            let libs = libs
                .into_iter()
                .map(|l| openmodelica_wasm_jit::dylink_engine::Library {
                    name: l.name,
                    bytes: l.bytes,
                    fixed: l.fixed,
                })
                .collect();
            let resources = loaded.dir.join("resources");
            let root = if resources.is_dir() {
                resources
            } else {
                loaded.dir.clone()
            };
            let root = std::fs::canonicalize(&root).unwrap_or(root);
            let cs = (!matches!(kind, InterfaceKind::ModelExchange)).then_some(opts.event_mode);
            let mut inst = super::linked_fmi::LinkedInstance::instantiate(
                model,
                libs,
                env,
                natives.as_deref(),
                &root.to_string_lossy(),
                &name,
                &md.instantiation_token,
                opts.logging_on,
                cs,
            )
            .map_err(|e| e.to_string())?;
            instantiated(log, kind, t);
            drive_logged(&mut inst, |i| i.output(), kind, md, &opts, log)?
        }
    };
    log.push_str(&format!(
        "LOG_STDOUT        | info    | {} run: {summary}, {} samples{}\n",
        kind.as_str(),
        recorder.len(),
        took(elapsed)
    ));
    recorder.finish().map_err(|e| format!("cannot write {out}: {e}"))
}

fn instantiated(log: &mut String, kind: InterfaceKind, t: Instant) {
    log.push_str(&format!(
        "LOG_STDOUT        | info    | {} instantiated{}\n",
        kind.as_str(),
        took(ms(t))
    ));
}

/// [`drive`], with what the FMU printed and logged on the way, drained before a
/// failure propagates: that is the only account of why.
fn drive_logged<T>(
    inst: &mut T,
    output: impl FnOnce(&mut T) -> String,
    kind: InterfaceKind,
    md: &openmodelica_fmi::ModelDescription,
    opts: &Options,
    log: &mut String,
) -> std::result::Result<(openmodelica_fmi_driver::record::Recorder, String, f64), String>
where
    T: openmodelica_fmi_driver::api::Fmi3ModelExchange + openmodelica_fmi_driver::api::Fmi3CoSimulation,
{
    let t = Instant::now();
    let driven = drive(inst, kind, md, opts);
    let elapsed = ms(t);
    log.push_str(&output(inst));
    for (_, category, message) in inst.take_log() {
        log.push_str(&format!("LOG_STDOUT        | info    | {category}: {message}\n"));
    }
    let (r, s, events) = driven?;
    log.push_str(&events);
    Ok((r, s, elapsed))
}

/// Run one of the two FMI interfaces to the end, whichever backend serves it.
fn drive<T>(
    inst: &mut T,
    kind: InterfaceKind,
    md: &openmodelica_fmi::ModelDescription,
    opts: &Options,
) -> std::result::Result<(openmodelica_fmi_driver::record::Recorder, String, String), String>
where
    T: openmodelica_fmi_driver::api::Fmi3ModelExchange + openmodelica_fmi_driver::api::Fmi3CoSimulation,
{
    // The master's events under `-lv LOG_EVENTS`, as the standalone driver logs its own.
    let events_log = |events: &[(f64, bool, Option<u32>)]| -> String {
        if !omclog::active(omclog::EVENTS) {
            return String::new();
        }
        events
            .iter()
            .map(|(t, time_event, indicator)| {
                let kind = if *time_event { "time" } else { "state" };
                // The standalone numbers its crossings from 1.
                let on = indicator.map(|k| format!(" [{}]", k + 1)).unwrap_or_default();
                format!("LOG_EVENTS        | info    | {kind} event at time={t:.12}{on}\n")
            })
            .collect()
    };
    match kind {
        InterfaceKind::ModelExchange => {
            let run = me::simulate(inst, md, opts).map_err(|e| e.to_string())?;
            let retried = match run.retries {
                0 => String::new(),
                n => format!(", {n} retried steps"),
            };
            let s = format!(
                "{} steps, {} evaluations, {} Jacobians, {} state events, {} time events{retried}",
                run.steps, run.calls, run.jacobians, run.state_events, run.time_events
            );
            let events: Vec<(f64, bool, Option<u32>)> = run
                .event_times
                .iter()
                .map(|e| (e.time, e.time_event, e.indicator))
                .collect();
            Ok((run.recorder, s, events_log(&events)))
        }
        _ => {
            let run = cs::simulate(inst, md, opts).map_err(|e| e.to_string())?;
            let s = format!(
                "{} communication steps, {} events, {} early returns",
                run.steps, run.events, run.early_returns
            );
            Ok((run.recorder, s, String::new()))
        }
    }
}

/// ` in 4.2 ms`, or nothing under the testsuite: these lines reach a `simulate()`
/// record, where a timing would make the baseline depend on the clock.
fn took(ms: f64) -> String {
    match openmodelica_util::Testsuite::isRunning() {
        Ok(true) => String::new(),
        _ => format!(" in {ms:.1} ms"),
    }
}

/// How big the artifact was, left out of a testsuite run for the same reason the
/// timing is: it moves whenever the adapter or the model kernel is rebuilt, and a
/// baseline that records it fails on changes that are not about this test.
fn mb(bytes: u64) -> String {
    match openmodelica_util::Testsuite::isRunning() {
        Ok(true) => String::new(),
        _ => format!(", {:.1} MB", bytes as f64 / 1.0e6),
    }
}

/// The variable `-override` names, its value reference and how many values it
/// takes. C names an array element (`q[2]`); FMI lists the array under one value
/// reference, with the element's own following it in the FMU's own order.
fn override_target<'a>(
    md: &'a openmodelica_fmi::ModelDescription,
    name: &str,
) -> Option<(&'a openmodelica_fmi::Variable, u32, usize)> {
    if let Some(v) = md.variables.iter().find(|v| v.name == name) {
        return Some((v, v.value_reference, v.fixed_len().unwrap_or(1) as usize));
    }
    let (base, subscripts) = name.strip_suffix(']')?.split_once('[')?;
    let v = md.variables.iter().find(|v| v.name == base)?;
    let subscripts: Vec<u64> = subscripts
        .split(',')
        .map(|s| s.trim().parse().ok())
        .collect::<Option<_>>()?;
    let extents: Vec<u64> = v
        .dimensions
        .iter()
        .map(|d| match d {
            openmodelica_fmi::Dimension::Fixed(k) => Some(*k),
            openmodelica_fmi::Dimension::ValueReference(_) => None,
        })
        .collect::<Option<_>>()?;
    if subscripts.len() != extents.len() {
        return None;
    }
    let mut index = 0u64;
    for (s, extent) in subscripts.iter().zip(&extents) {
        if *s < 1 || s > extent {
            return None;
        }
        index = index * extent + (s - 1);
    }
    Some((v, v.value_reference + index as u32, 1))
}

fn instance_name(md: &openmodelica_fmi::ModelDescription) -> String {
    if md.model_name.is_empty() {
        "model".to_string()
    } else {
        md.model_name.clone()
    }
}
