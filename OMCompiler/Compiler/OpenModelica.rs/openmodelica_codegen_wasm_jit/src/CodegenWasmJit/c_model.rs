//! A model compiled as for cranelift, with the C data types and `DATA`, to a
//! wasm side module that runs on the C+Rust runtime in wasm.

use super::ext_libs::CLibrary;
use super::*;

pub(super) struct CModel {
    pub(super) wasm: Vec<u8>,
    /// Loaded before the model, in this order.
    pub(super) libs: Vec<ExtLibrary>,
    /// `NAME=value` variables the libraries need in the guest's environment.
    pub(super) env: Vec<String>,
    /// Whether an external function runs native code; only a native host
    /// isolates the run.
    #[cfg_attr(target_arch = "wasm32", allow(dead_code))]
    pub(super) native: bool,
}

fn models() -> &'static Mutex<HashMap<String, Arc<CModel>>> {
    static MODELS: std::sync::OnceLock<Mutex<HashMap<String, Arc<CModel>>>> = std::sync::OnceLock::new();
    MODELS.get_or_init(Default::default)
}

/// The custom section that lists the libraries of the model, a `<kind>\t<name>`
/// line each, and their environment, an `env\t<NAME=value>` line each.
const LIBRARIES: &str = "omc.libraries";
const ENV_TAG: &str = "env";

fn with_libraries(mut wasm: Vec<u8>, list: &str) -> Vec<u8> {
    use wasm_encoder::Section;
    wasm_encoder::CustomSection {
        name: LIBRARIES.into(),
        data: list.as_bytes().into(),
    }
    .append_to(&mut wasm);
    wasm
}

/// The libraries, their environment and whether one is native code, as
/// [`with_libraries`] recorded them, read again. A `Library` or `Include` build
/// or the natives stub is taken from `dir` when it holds a file of that name.
pub(super) fn libraries_of(wasm: &[u8], dir: Option<&std::path::Path>) -> (Vec<ExtLibrary>, Vec<String>, bool) {
    let (mut libs, mut env, mut native) = (Vec::new(), Vec::new(), false);
    for (tag, name) in recorded(wasm) {
        let name = name.as_str();
        match (tag.as_str(), CLibrary::of_tag(&tag)) {
            (ENV_TAG, _) => env.push(name.to_string()),
            (_, Some(kind)) => {
                native |= kind == CLibrary::Native;
                let shipped = dir
                    .filter(|_| matches!(kind, CLibrary::File | CLibrary::Include | CLibrary::Native))
                    .zip(std::path::Path::new(name).file_name())
                    .map(|(d, f)| d.join(f))
                    .filter(|p| p.is_file());
                libs.extend(match shipped {
                    Some(p) => kind.load(&p.to_string_lossy()),
                    None => kind.load(name),
                });
            }
            _ => {}
        }
    }
    (libs, env, native)
}

/// The `(tag, name)` lines of the model's [`LIBRARIES`] section.
fn recorded(wasm: &[u8]) -> Vec<(String, String)> {
    let list = wasmparser::Parser::new(0)
        .parse_all(wasm)
        .flatten()
        .find_map(|p| match p {
            wasmparser::Payload::CustomSection(c) if c.name() == LIBRARIES => {
                Some(String::from_utf8_lossy(c.data()).into_owned())
            }
            _ => None,
        })
        .unwrap_or_default();
    list.lines()
        .filter_map(|l| l.split_once('\t'))
        .map(|(t, n)| (t.to_string(), n.to_string()))
        .collect()
}

/// The builds of the model's own `Library` and `Include` code and its natives
/// stub, which an omc that links an export of the model does not carry.
pub(super) fn own_libraries(model: &CModel) -> Vec<&ExtLibrary> {
    let own: Vec<String> = recorded(&model.wasm)
        .into_iter()
        .filter(|(t, _)| {
            matches!(
                CLibrary::of_tag(t),
                Some(CLibrary::File | CLibrary::Include | CLibrary::Native)
            )
        })
        .map(|(_, n)| n)
        .collect();
    model.libs.iter().filter(|l| own.contains(&l.name)).collect()
}

/// Compile the model to `<fileNamePrefix>.wasm`.
pub(super) fn translate(sim_code: &metamodelica::Ref<SimCode::SimCode>, guid: &str, linearization: &str) -> Result<()> {
    let file_prefix = sim_code.fileNamePrefix.to_string();
    let _ = std::fs::remove_file(format!("{file_prefix}.wasm"));
    models().lock().unwrap_or_else(|e| e.into_inner()).remove(&file_prefix);
    let model = compile(sim_code, guid, linearization)?;
    write_output(&format!("{file_prefix}.wasm"), &model.wasm).map_err(|_| "CodegenWasmJit: write failed")?;
    remember(&file_prefix, model);
    Ok(())
}

/// Keep `model` as the one `prefix` runs.
pub(super) fn remember(prefix: &str, model: Arc<CModel>) {
    models()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .insert(prefix.to_string(), model);
}

#[cfg(all(feature = "artifact", not(target_arch = "wasm32")))]
pub(super) fn is_compiled(prefix: &str) -> bool {
    models().lock().unwrap_or_else(|e| e.into_inner()).contains_key(prefix)
}

/// The model module of `sim_code` and its libraries; the Include unit is
/// written to `<fileNamePrefix>_includes.wasm`.
pub(super) fn compile(
    sim_code: &metamodelica::Ref<SimCode::SimCode>,
    guid: &str,
    linearization: &str,
) -> Result<Arc<CModel>> {
    let file_prefix = sim_code.fileNamePrefix.to_string();
    let prefix = openmodelica_util::System::makeC89Identifier(sim_code.fileNamePrefix.clone()).to_string();
    let id: ArcStr = "CodegenWasmJit".into();
    openmodelica_error::ErrorExt::setCheckpoint(id.clone());
    let done = super::native::compile(sim_code, &prefix, guid, linearization, super::native::Target::Wasm);
    openmodelica_error::ErrorExt::rollBack(id);
    let missing = match done {
        Ok(native) if native.missing.is_empty() => {
            let wasm = native.wasm.ok_or("CodegenWasmJit: no module (internal error)")?;
            let (found, env) = super::ext_libs::c_model_libraries(sim_code, &wasm, native.include_unit)?;
            let mut list = String::new();
            let mut libs = Vec::with_capacity(found.len());
            let native = found.iter().any(|(k, _)| *k == CLibrary::Native);
            for (kind, mut l) in found {
                if kind == CLibrary::Include {
                    l.name = format!("{file_prefix}_includes.wasm");
                    write_output(&l.name, &l.bytes).map_err(|_| "CodegenWasmJit: write failed")?;
                }
                list.push_str(&format!("{}\t{}\n", kind.tag(), l.name));
                libs.push(l);
            }
            for v in &env {
                list.push_str(&format!("{ENV_TAG}\t{v}\n"));
            }
            let wasm = with_libraries(wasm, &list);
            return Ok(Arc::new(CModel {
                wasm,
                libs,
                env,
                native,
            }));
        }
        Ok(native) => native.missing,
        Err(e) => vec![super::native::Missing::part(&super::native::decline_key(e))],
    };
    super::native::report_missing("wasm-jit", &super::native::model_name(sim_code), &missing);
    Err("CodegenWasmJit: the model is not compiled")
}

/// The engine that runs the runtime module: wasmtime here, wasmer in the
/// browser's omc.
#[cfg(all(feature = "jit", not(feature = "engine-wasmer"), not(target_arch = "wasm32")))]
mod host {
    pub use openmodelica_wasm_jit::c_host::{Session, prepare, run};
    pub type Library = openmodelica_wasm_jit::dylink_engine::Library;

    pub fn libraries(model: &super::CModel) -> Vec<Library> {
        model
            .libs
            .iter()
            .map(|l| Library {
                name: l.name.clone(),
                bytes: l.bytes.clone(),
                fixed: l.fixed,
            })
            .collect()
    }
}

#[cfg(all(feature = "jit", target_arch = "wasm32"))]
mod host {
    pub use openmodelica_wasm_jit::c_host::{Session, run};

    pub fn libraries(model: &super::CModel) -> Vec<(String, Vec<u8>)> {
        model.libs.iter().map(|l| (l.name.clone(), l.bytes.clone())).collect()
    }

    pub fn prepare(_model: &[u8], _libs: &[(String, Vec<u8>)]) -> Result<(), String> {
        openmodelica_wasm_jit::c_host::prepare()
    }
}

#[cfg(not(any(
    all(feature = "jit", not(feature = "engine-wasmer"), not(target_arch = "wasm32")),
    all(feature = "jit", target_arch = "wasm32")
)))]
mod host {
    const NONE: &str = "the wasm engine is not in this omc build";

    pub struct Session;

    impl Session {
        pub fn start(_: &[u8], _: Vec<()>, _: &[String]) -> Result<Session, String> {
            Err(NONE.to_string())
        }
        pub fn advance(&mut self, _: f64) -> i32 {
            -1
        }
        pub fn take_output(&mut self) -> String {
            String::new()
        }
    }

    pub struct Outcome {
        pub exit_code: i32,
        pub output: String,
    }

    pub fn libraries(_: &super::CModel) -> Vec<()> {
        Vec::new()
    }

    pub fn prepare(_: &[u8], _: &[()]) -> Result<(), String> {
        Ok(())
    }

    pub fn run(_: &[u8], _: Vec<()>, _: &[String]) -> Result<Outcome, String> {
        Err(NONE.to_string())
    }
}

/// `buildModel`'s compile: the modules of the run, compiled ahead of it;
/// `None` if `prefix` is not compiled for the runtime module.
pub(super) fn prepare(prefix: &str) -> Option<Result<()>> {
    let model = models()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .get(prefix)
        .cloned()?;
    // The compile of a large module needs the memory the translation freed.
    metamodelica::heap_limit::release();
    if let Err(e) = host::prepare(&model.wasm, &host::libraries(&model)) {
        record_error(format!("CodegenWasmJit: {e}"));
        return Some(Err("CodegenWasmJit: the model does not compile"));
    }
    Some(Ok(()))
}

/// The model `prefix` and the arguments of its run; `None` if it is not compiled.
fn model_and_args(prefix: &str, result_file: &str, simflags: &str) -> Option<(Arc<CModel>, Vec<String>)> {
    let cached = models().lock().unwrap_or_else(|e| e.into_inner()).get(prefix).cloned();
    let model = match cached {
        Some(m) => m,
        None => {
            let wasm = openmodelica_wasi::fs::read(&format!("{prefix}.wasm")).ok()?;
            let (libs, env, native) = libraries_of(&wasm, None);
            Arc::new(CModel {
                wasm,
                libs,
                env,
                native,
            })
        }
    };
    openmodelica_wasi::wasi::set_guest_env(model.env.clone());
    let mut args = vec![prefix.to_string()];
    let flags = split_simflags(simflags);
    if !result_file.is_empty() && !flags.iter().any(|f| f.starts_with("-r=")) {
        args.push(format!("-r={result_file}"));
    }
    args.extend(flags);
    Some((model, args))
}

/// Run the model `prefix` as its executable would, with its output in
/// `log_file`; `None` if it is not compiled.
pub(super) fn run(prefix: &str, result_file: &str, simflags: &str, log_file: &str) -> Option<i32> {
    let (model, args) = model_and_args(prefix, result_file, simflags)?;
    let (code, mut log) = run_model(&model, &args);
    log.push_str(&draw_profiling(prefix, &args));
    let _ = write_output(log_file, log.as_bytes());
    Some(code)
}

/// `+profiling=...+html`: the plots and the html report that C's runtime makes
/// at the end of a run (`printModelInfo`), which the runtime module cannot.
/// The warnings for the log.
fn draw_profiling(prefix: &str, args: &[String]) -> String {
    let level = openmodelica_util::Flags::getConfigString(openmodelica_util::Flags::PROFILING_LEVEL.clone())
        .map(|l| l.to_string())
        .unwrap_or_default();
    let out = args
        .iter()
        .find_map(|a| a.strip_prefix("-outputPath="))
        .map(|p| format!("{p}/"))
        .unwrap_or_default();
    let base = format!("{out}{prefix}");
    if !level.ends_with("+html") || !std::path::Path::new(&format!("{base}_prof.plt")).exists() {
        return String::new();
    }
    let mut log = String::new();
    let cmd = format!("gnuplot {base}_prof.plt");
    if !run_shell(&cmd) {
        log.push_str(&format!("LOG_STDOUT        | warning | Plot command failed: {cmd}\n"));
    }
    let failure = match openmodelica_util::Settings::getInstallationDirectoryPath() {
        Ok(home) => {
            let xsl = format!("{home}/share/omc/scripts/default_profiling.xsl");
            let cmd = format!("xsltproc -o {base}_prof.html {xsl} {base}_prof.xml");
            (!run_shell(&cmd)).then_some(cmd)
        }
        Err(_) => Some("OPENMODELICAHOME missing".to_string()),
    };
    if let Some(cmd) = failure {
        log.push_str(&format!(
            "LOG_STDOUT        | warning | Failed to generate html version of profiling results: {cmd}\n"
        ));
    }
    log
}

/// C's `system(cmd)`; the wasm omc has no processes to run.
fn run_shell(cmd: &str) -> bool {
    #[cfg(not(target_arch = "wasm32"))]
    {
        std::process::Command::new("sh")
            .arg("-c")
            .arg(cmd)
            .status()
            .map(|s| s.success())
            .unwrap_or(false)
    }
    #[cfg(target_arch = "wasm32")]
    {
        let _ = cmd;
        false
    }
}

fn run_failed(e: impl std::fmt::Display) -> (i32, String) {
    (
        1,
        format!("LOG_ERROR         | error   | wasm-jit simulation failed: {e}\n"),
    )
}

/// The exit code and the output of a run of `model`. A model whose external
/// functions run native code runs in a child process, as C's executable does:
/// that code can crash, `exit()` or hang, and here it would take omc with it.
fn run_model(model: &CModel, args: &[String]) -> (i32, String) {
    let here = || match host::run(&model.wasm, host::libraries(model), args) {
        Ok(o) => (o.exit_code, o.output),
        Err(e) => run_failed(e),
    };
    #[cfg(all(feature = "jit", not(feature = "engine-wasmer"), not(target_arch = "wasm32")))]
    let alarm: Option<u32> = args.iter().find_map(|a| a.strip_prefix("-alarm=")?.parse().ok());
    #[cfg(all(feature = "jit", not(feature = "engine-wasmer"), not(target_arch = "wasm32")))]
    if isolated(model, alarm) {
        use openmodelica_wasm_jit::isolate::{self, Outcome};
        // The child has no thread pool to compile with.
        if let Err(e) = host::prepare(&model.wasm, &host::libraries(model)) {
            return run_failed(e);
        }
        let answer = isolate::run(alarm, || {
            let (code, output) = here();
            let mut bytes = code.to_le_bytes().to_vec();
            bytes.extend_from_slice(output.as_bytes());
            bytes
        });
        match answer {
            Some(Outcome::Answered(b)) if b.len() >= 4 => {
                let code = i32::from_le_bytes([b[0], b[1], b[2], b[3]]);
                return (code, String::from_utf8_lossy(&b[4..]).into_owned());
            }
            Some(Outcome::Answered(_)) => return run_failed("the simulation process gave no result"),
            Some(Outcome::Died(why)) => return run_failed(why),
            Some(Outcome::TimedOut) => return run_failed(openmodelica_sim_meta::driver::ALARM_ABORT_ERR),
            Some(Outcome::Cancelled) => return run_failed("the simulation was cancelled"),
            None => {}
        }
    }
    here()
}

/// Whether a run of `model` goes in a child process: also with an `-alarm`,
/// which then ends the run as C's `SIGALRM` does, also inside one long call.
/// `OMC_WASM_ISOLATE_SIM` overrides it.
#[cfg(all(feature = "jit", not(feature = "engine-wasmer"), not(target_arch = "wasm32")))]
fn isolated(model: &CModel, alarm: Option<u32>) -> bool {
    match std::env::var("OMC_WASM_ISOLATE_SIM").as_deref() {
        Ok("0") | Ok("false") => false,
        Ok(_) => true,
        Err(_) => model.native || alarm.is_some(),
    }
}

/// A run that [`session_advance`] continues in steps, for the browser.
#[cfg(feature = "jit")]
struct Running {
    session: host::Session,
    prefix: String,
    result_file: String,
    log: String,
}

#[cfg(feature = "jit")]
thread_local! {
    static SESSION: std::cell::RefCell<Option<Running>> = const { std::cell::RefCell::new(None) };
}

/// Start a run of `prefix` that returns between steps; `None` if it is not
/// compiled for the runtime module.
#[cfg(feature = "jit")]
pub(super) fn session_start(prefix: &str, result_file: &str, simflags: &str) -> Option<Result<()>> {
    session_free();
    let (model, args) = model_and_args(prefix, result_file, simflags)?;
    let result_file = args
        .iter()
        .rev()
        .find_map(|a| a.strip_prefix("-r="))
        .unwrap_or(result_file)
        .to_string();
    match host::Session::start(&model.wasm, host::libraries(&model), &args) {
        Ok(session) => {
            SESSION.with(|s| {
                *s.borrow_mut() = Some(Running {
                    session,
                    prefix: prefix.to_string(),
                    result_file,
                    log: String::new(),
                })
            });
            Some(Ok(()))
        }
        Err(e) => {
            record_error(format!("wasm-jit simulation failed: {e}"));
            Some(Err("CodegenWasmJit: the simulation did not start"))
        }
    }
}

/// Continue the run [`session_start`] began; `None` if there is none.
#[cfg(feature = "jit")]
pub(super) fn session_advance(budget_ms: f64) -> Option<Result<SimStatus>> {
    SESSION.with(|s| {
        let mut slot = s.borrow_mut();
        let run = slot.as_mut()?;
        let status = run.session.advance(budget_ms);
        let output = run.session.take_output();
        run.log.push_str(&output);
        if status == 0 {
            return Some(Ok(SimStatus::Running));
        }
        let run = slot.take()?;
        super::session::set_last_sim_log(run.log);
        if status == 1 || status == 2 {
            let init = init_files()
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .get(&run.prefix)
                .cloned();
            capture_file_sim(init.as_deref(), &run.result_file);
        }
        Some(match status {
            1 => Ok(SimStatus::Done),
            2 => Ok(SimStatus::Terminated),
            3 => Ok(SimStatus::Cancelled),
            _ => {
                record_error("wasm-jit simulation failed; see the simulation log".to_string());
                Err("CodegenWasmJit: the simulation failed")
            }
        })
    })
}

#[cfg(feature = "jit")]
pub(super) fn session_free() {
    SESSION.with(|s| *s.borrow_mut() = None);
}
