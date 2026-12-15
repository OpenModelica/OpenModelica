//! The wasmtime engines a run of the wasm runtime module and its side modules
//! compiles on, and the on-disk cache of compiled modules.

use std::collections::HashMap;
use std::sync::OnceLock;

/// Seconds before wasm is interrupted, 0 = no hard alarm. `-alarm` is normally
/// served by the driver's per-step deadline; this is the bound C gets from
/// `SIGALRM`, for a run wedged inside one call into wasm. The epoch checks
/// Cranelift then emits cost ~20% of the integration, hence the env var.
static ALARM_SECS: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

/// Install the run's `-alarm`, before the modules are instantiated: a hard alarm
/// selects the other engine.
pub fn set_alarm(seconds: Option<u32>) {
    let hard = seconds.filter(|_| std::env::var("OMC_WASM_HARD_ALARM").is_ok());
    ALARM_SECS.store(hard.unwrap_or(0), std::sync::atomic::Ordering::Relaxed);
}

fn alarm_secs() -> u32 {
    ALARM_SECS.load(std::sync::atomic::Ordering::Relaxed)
}

std::thread_local! {
    /// Set by the epoch-deadline callback, for [`map_alarm`].
    static ALARM_FIRED: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Bump the alarm engine's epoch once a second, so a deadline is a second count.
fn start_epoch_ticker(engine: wasmtime::Engine) {
    std::thread::spawn(move || {
        loop {
            std::thread::sleep(std::time::Duration::from_secs(1));
            engine.increment_epoch();
        }
    });
}

/// Whether the module a compile is about to run on can afford Cranelift's
/// inliner; see [`select_engine_for`].
static INLINING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(true);

/// Cranelift's inliner is superlinear in the body it inlines into, so one enormous
/// function can decide a whole compile, and it costs time and memory in
/// proportion to all the code. Inlining is worth several per cent of an
/// ordinary run, so keep it while every function and the model are small enough
/// for it to stay cheap; `OMC_WASM_INLINE_MAX_BODY` and `OMC_WASM_INLINE_MAX_CODE`
/// move the lines.
fn inline_limit(var: &str, cell: &'static OnceLock<usize>, default: usize) -> usize {
    *cell.get_or_init(|| std::env::var(var).ok().and_then(|v| v.parse().ok()).unwrap_or(default))
}

/// Point the engine selection at the module that is about to be compiled or
/// instantiated. Every module of one run has to land on the same engine (a module
/// belongs to the engine that compiled it), so this is set from the *model*'s
/// bytes and the runtime module follows.
pub fn select_engine_for(wasm: &[u8]) {
    static BODY: OnceLock<usize> = OnceLock::new();
    static CODE: OnceLock<usize> = OnceLock::new();
    let (body, code) = crate::model::code_size(wasm);
    let pays = body <= inline_limit("OMC_WASM_INLINE_MAX_BODY", &BODY, 256 * 1024)
        && code <= inline_limit("OMC_WASM_INLINE_MAX_CODE", &CODE, 2 << 20);
    INLINING.store(pays, std::sync::atomic::Ordering::Relaxed);
}

fn inlining() -> bool {
    std::env::var("OMC_WASM_NO_INLINE").is_err() && INLINING.load(std::sync::atomic::Ordering::Relaxed)
}

/// One process-wide wasmtime `Engine`, so the (model-independent) runtime module
/// can be JIT-compiled once and reused, and so model modules built on background
/// threads share the same engine the run instantiates them on.
/// One per configuration: see [`ALARM_SECS`] and [`select_engine_for`].
pub fn sim_engine() -> &'static wasmtime::Engine {
    engine_for(alarm_secs() != 0, inlining(), constrained())
}

/// Set once the address space cannot hold the default reservation: the process
/// runs on [`crate::engine_config::constrain`]'s engines from then on.
static CONSTRAINED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub fn constrain() {
    CONSTRAINED.store(true, std::sync::atomic::Ordering::Relaxed);
}

/// Also true when the reservation would cross omc's own address-space ceiling,
/// which would end the run as out of memory.
pub fn constrained() -> bool {
    if CONSTRAINED.load(std::sync::atomic::Ordering::Relaxed) {
        return true;
    }
    let room = metamodelica::heap_limit::address_space_room();
    if room.is_some_and(|r| (r as u64) < crate::engine_config::RESERVED) {
        constrain();
        return true;
    }
    false
}

/// Whether `e` is a reservation the address space refused, which [`constrain`]
/// answers. wasmtime reports it with this message over an OS error.
pub fn out_of_address_space(e: &wasmtime::Error) -> bool {
    e.chain().any(|c| {
        c.to_string().starts_with("mmap failed to reserve")
            || c.downcast_ref::<std::io::Error>()
                .is_some_and(|io| io.kind() == std::io::ErrorKind::OutOfMemory)
    })
}

/// A constrained engine does not inline: the inliner needs gigabytes to compile
/// the runtime module, which such a process does not have either.
fn engine_for(epoch: bool, inlining: bool, constrained: bool) -> &'static wasmtime::Engine {
    static ENGINES: [OnceLock<wasmtime::Engine>; 6] = [const { OnceLock::new() }; 6];
    let inlining = inlining && !constrained;
    let slot = match constrained {
        true => 4 + epoch as usize,
        false => epoch as usize * 2 + inlining as usize,
    };
    ENGINES[slot].get_or_init(|| {
        let engine = build_engine_cfg(inlining, |cfg| {
            if epoch {
                cfg.epoch_interruption(true);
            }
            if constrained {
                crate::engine_config::constrain(cfg);
            }
        });
        if epoch {
            start_epoch_ticker(engine.clone());
        }
        engine
    })
}

fn build_engine_cfg(inlining: bool, extra: impl FnOnce(&mut wasmtime::Config)) -> wasmtime::Engine {
    let mut cfg = wasmtime::Config::new();
    crate::tune_memory(&mut cfg);
    // A model with external "C" carries the `model_error` tag its `ext` call sites
    // catch, so the module does not validate without this.
    cfg.wasm_exceptions(true);
    // Lays the model's error paths out of line (`emit_unlikely_if`).
    cfg.wasm_branch_hinting(true);
    // Compile module functions across threads (off by default with
    // default-features=false) — ~4x faster module compilation here.
    cfg.parallel_compilation(!crate::model::single_threaded());
    // Experimental opt-level override; default is wasmtime's `Speed`.
    match std::env::var("OMC_WASM_OPT_LEVEL").as_deref() {
        Ok("none") => {
            cfg.cranelift_opt_level(wasmtime::OptLevel::None);
        }
        Ok("speed_and_size") => {
            cfg.cranelift_opt_level(wasmtime::OptLevel::SpeedAndSize);
        }
        _ => {}
    }
    // Inline across the model/runtime boundary. Generated code reaches the
    // `rt_*` helpers as *imported* functions, and wasmtime's default is no
    // inlining at all, so a handful of instructions cost a call; `Yes` also
    // covers inter-module. Costs module compilation time, which the on-disk
    // AOT cache pays once for the runtime — and which [`select_engine_for`]
    // refuses to pay on a model with an enormous function.
    if inlining {
        cfg.compiler_inlining(wasmtime::Inlining::Yes);
    }
    // `/tmp/perf-<pid>.map`, so `perf report` names the model's functions.
    if std::env::var_os("OMC_WASM_PERFMAP").is_some() {
        cfg.profiler(wasmtime::ProfilingStrategy::PerfMap);
    }
    extra(&mut cfg);
    wasmtime::Engine::new(&cfg).expect("wasm-jit: failed to build wasmtime engine")
}

/// Keyed by the blob and by what wasmtime validates an artifact against: the
/// target, its ISA flags, every tunable and wasmtime's own version. A name that
/// did not move with those would be written once and rejected ever after, at a
/// full recompile each time.
fn aot_cache_key(engine: &wasmtime::Engine, blob: &[u8]) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    blob.len().hash(&mut h);
    blob.hash(&mut h);
    engine.precompile_compatibility_hash().hash(&mut h);
    h.finish()
}

fn aot_cache_name(tag: &str, key: u64) -> String {
    format!("wasmjit-{tag}-{key:016x}.cwasm")
}

/// Where a run leaves the artifacts it compiled, and what
/// `OMC_WASM_PRECOMPILE_CACHE=` fills in advance: the per-user OpenModelica home
/// (`$HOME/.openmodelica/cache`, the same convention as `…/.openmodelica/binaries`),
/// persistent across reboots and not shared between users -- in a world-writable
/// temp dir the sticky bit would stop other users refreshing it. Falls back to
/// the system temp dir if `$HOME` is unset or the directory can't be created.
pub fn aot_cache_dir() -> std::path::PathBuf {
    let home = openmodelica_util::Settings::getHomeDir(false);
    let dir = if home.is_empty() {
        Some(std::env::temp_dir())
    } else {
        let d = std::path::Path::new(&*home).join(".openmodelica").join("cache");
        std::fs::create_dir_all(&d).ok().map(|_| d)
    };
    dir.unwrap_or_else(std::env::temp_dir)
}

fn aot_cache_path(tag: &str, key: u64) -> std::path::PathBuf {
    aot_cache_dir().join(aot_cache_name(tag, key))
}

/// The same artifact as shipped with omc, if the build precompiled it. The
/// per-user cache is filled on first use, so sixteen omc processes started at
/// once each compile these before any writes them. The key still covers the
/// engine configuration: a run that overrides it misses this and compiles.
fn aot_installed_path(tag: &str, key: u64) -> Option<std::path::PathBuf> {
    let root = openmodelica_util::Settings::getInstallationDirectoryPath().ok()?;
    let p = std::path::Path::new(&*root)
        .join("lib")
        .join(openmodelica_util::Autoconf::triple)
        .join("omc")
        .join("cache")
        .join(aot_cache_name(tag, key));
    p.is_file().then_some(p)
}

/// Compile a *fixed* wasm blob through the on-disk AOT cache: the `external "C"`
/// side libraries take ~0.7 s to compile against ~6 ms to load the artifact.
fn aot_module(engine: &wasmtime::Engine, tag: &str, blob: &[u8]) -> std::result::Result<wasmtime::Module, String> {
    let key = aot_cache_key(engine, blob);
    let path = aot_cache_path(tag, key);
    // Try the AOT artifact first (microseconds): the one the build installed, else
    // the one a previous run left in the per-user cache. `deserialize_file` is
    // unsafe because it trusts the artifact; both are ones an OpenModelica build or
    // run produced, and wasmtime validates version/config compatibility (erroring
    // otherwise, which falls through to compiling).
    let cached = || {
        [aot_installed_path(tag, key), path.exists().then(|| path.clone())]
            .into_iter()
            .flatten()
            .find_map(|p| {
                // wine cannot map the file (VirtualProtect: access denied).
                unsafe { wasmtime::Module::deserialize_file(engine, &p) }
                    .or_else(|_| unsafe { wasmtime::Module::deserialize(engine, std::fs::read(&p)?) })
                    .ok()
            })
    };
    if let Some(m) = cached() {
        return Ok(m);
    }
    // One process compiles while the others wait for its artifact: the runtime
    // module takes seconds and gigabytes to compile, and a testsuite starts many
    // processes at once.
    let lock = std::fs::File::create(path.with_extension("lock")).ok();
    if let Some(l) = &lock
        && l.lock().is_ok()
        && let Some(m) = cached()
    {
        return Ok(m);
    }
    // Incompatible/corrupt cache (e.g. a wasmtime upgrade): recompile over it.
    let module = wts(wasmtime::Module::new(engine, blob))?;
    // Best-effort: persist the compiled artifact for the next process. Write to
    // a temp sibling then rename, so a concurrent reader never sees a partial file.
    if let Ok(bytes) = module.serialize() {
        let tmp = path.with_extension(format!("cwasm.tmp{}", std::process::id()));
        if std::fs::write(&tmp, &bytes).is_ok() && std::fs::rename(&tmp, &path).is_err() {
            let _ = std::fs::remove_file(&tmp);
        }
    }
    Ok(module)
}

/// Compile an `external "C"` side library, memoized for the process so
/// re-simulating a model does not recompile it. A [`Library::fixed`] one also
/// takes the on-disk artifact.
pub fn library_module(
    engine: &wasmtime::Engine,
    name: &str,
    blob: &[u8],
    fixed: bool,
) -> std::result::Result<wasmtime::Module, String> {
    let key = aot_cache_key(engine, blob);
    // A module's types belong to the engine that compiled it.
    type Memo = std::sync::Mutex<HashMap<u64, (wasmtime::Engine, wasmtime::Module)>>;
    static MEMO: OnceLock<Memo> = OnceLock::new();
    let memo = MEMO.get_or_init(Default::default);
    if let Some((e, m)) = memo.lock().unwrap_or_else(|e| e.into_inner()).get(&key) {
        if wasmtime::Engine::same(e, engine) {
            return Ok(m.clone());
        }
    }
    // A prebuilt library is named by its path; the key already tells blobs apart.
    let file = std::path::Path::new(name)
        .file_name()
        .and_then(|f| f.to_str())
        .unwrap_or(name);
    let m = match fixed {
        true => aot_module(engine, &format!("lib-{file}"), blob)?,
        false => wts(wasmtime::Module::new(engine, blob))?,
    };
    memo.lock()
        .unwrap_or_else(|e| e.into_inner())
        .insert(key, (engine.clone(), m.clone()));
    Ok(m)
}

/// Compile every fixed blob into `dir`, for the build to install beside omc.
///
/// The names are [`aot_cache_path`]'s, so [`aot_module`] finds them; a blob the
/// build did not produce is skipped. `prune` removes every other artifact, which
/// only the install directory may do: the per-user cache also holds libraries'.
pub fn precompile_fixed_blobs(dir: &std::path::Path, prune: bool) -> std::result::Result<Vec<String>, String> {
    std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    let mut blobs: Vec<(String, &[u8])> = vec![
        ("lib-c_runtime_wasip1.wasm".to_string(), crate::C_RUNTIME_WASIP1()),
        ("lib-fmu_runtime_wasip1.wasm".to_string(), crate::FMU_RUNTIME_WASIP1()),
        ("lib-libc.so".to_string(), crate::LIBC_PIC()),
        ("lib-usertab".to_string(), crate::USERTAB_DYLINK()),
    ];
    // Tagged with the file name, as `library_module` is called with it.
    for (file, bytes) in crate::EXT_FAMILY {
        blobs.push((format!("lib-{file}"), bytes()));
    }
    blobs.retain(|(_, b)| !b.is_empty());
    let engines = all_engines();
    let current: Vec<String> = blobs
        .iter()
        .flat_map(|(tag, blob)| engines.iter().map(move |e| aot_cache_name(tag, aot_cache_key(e, blob))))
        .collect();
    // What an earlier build left for a blob that has since changed. Keyed by the
    // blob's hash, so it will never be looked up again; without this every change
    // adds another artifact to the install.
    if let Some(rd) = prune.then(|| std::fs::read_dir(dir).ok()).flatten() {
        for stale in rd.flatten().map(|e| e.path()).filter(|p| {
            p.extension().is_some_and(|e| e == "cwasm")
                && p.file_name()
                    .and_then(|n| n.to_str())
                    .is_some_and(|n| n.starts_with("wasmjit-") && !current.iter().any(|c| c == n))
        }) {
            let _ = std::fs::remove_file(stale);
        }
    }
    let mut written = Vec::new();
    for (tag, blob) in blobs {
        written.extend(precompile_blob(dir, &tag, blob, &engines)?);
    }
    Ok(written)
}

/// Every engine a run can land on: the inliner is off for a model with one
/// enormous function, and `-alarm` picks the epoch-interrupting engine, which
/// every testsuite and library-testing run asks for.
fn all_engines() -> Vec<&'static wasmtime::Engine> {
    let mut engines = Vec::new();
    for epoch in [true, false] {
        for inlining in [true, false] {
            engines.push(engine_for(epoch, inlining, false));
        }
        engines.push(engine_for(epoch, false, true));
    }
    engines
}

/// Compile `blob` into `dir` for each engine that has no artifact yet, here or
/// beside omc.
fn precompile_blob(
    dir: &std::path::Path,
    tag: &str,
    blob: &[u8],
    engines: &[&wasmtime::Engine],
) -> std::result::Result<Vec<String>, String> {
    let mut written = Vec::new();
    for &engine in engines {
        let key = aot_cache_key(engine, blob);
        let name = aot_cache_name(tag, key);
        let path = dir.join(&name);
        if path.is_file() || aot_installed_path(tag, key).is_some() {
            continue;
        }
        // Gigabytes of Cranelift each, and what one frees stays mapped, so
        // drop it and hand the pages back before compiling the next.
        {
            let module = wts(wasmtime::Module::new(engine, blob))?;
            let bytes = wts(module.serialize())?;
            let tmp = path.with_extension(format!("cwasm.tmp{}", std::process::id()));
            std::fs::write(&tmp, &bytes).map_err(|e| format!("{}: {e}", tmp.display()))?;
            std::fs::rename(&tmp, &path).map_err(|e| format!("{}: {e}", path.display()))?;
        }
        metamodelica::heap_limit::release();
        written.push(name);
    }
    Ok(written)
}

/// Compile these libraries' prebuilt modules into the per-user cache.
pub fn precompile_libraries(dirs: &[std::path::PathBuf]) -> std::result::Result<Vec<String>, String> {
    fn collect(dir: &std::path::Path, out: &mut Vec<std::path::PathBuf>) {
        let Ok(rd) = std::fs::read_dir(dir) else { return };
        for p in rd.flatten().map(|e| e.path()) {
            if p.is_dir() {
                // Another omc's half-unpacked bundle (PackageManagement.unpackWasmTree).
                if !p
                    .file_name()
                    .and_then(|n| n.to_str())
                    .is_some_and(|n| n.contains(".tmp"))
                {
                    collect(&p, out);
                }
            } else if p.extension().is_some_and(|e| e == "wasm" || e == "so") {
                out.push(p);
            }
        }
    }
    let mut files = Vec::new();
    for d in dirs {
        collect(&d.join("Resources").join("Library").join("wasm32-wasip1"), &mut files);
    }
    let cache = aot_cache_dir();
    let engines = all_engines();
    let mut written = Vec::new();
    for f in files {
        let Ok(blob) = std::fs::read(&f) else { continue };
        if !blob.starts_with(b"\0asm") {
            continue;
        }
        let file = f.file_name().and_then(|n| n.to_str()).unwrap_or_default();
        written.extend(precompile_blob(&cache, &format!("lib-{file}"), &blob, &engines)?);
    }
    Ok(written)
}

/// Setup path: keep the real wasmtime message as a `String` for the run log.
fn wts<T, E: std::fmt::Debug>(r: std::result::Result<T, E>) -> std::result::Result<T, String> {
    r.map_err(|e| format!("wasm engine error: {e:?}"))
}
