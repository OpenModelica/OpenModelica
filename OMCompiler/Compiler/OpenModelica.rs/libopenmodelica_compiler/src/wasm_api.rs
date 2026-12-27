//! JavaScript bindings for a wasm build of the compiler (wasm-bindgen). Exposes
//! the same string-to-string command interface the interactive ZeroMQ server
//! uses: call [`omc_init`] once to start the runtime, then [`omc_eval`] to
//! evaluate each interactive command and get its reply. Counterpart of the
//! native C-ABI `omc_compiler_init`/`omc_compiler_eval` in `lib.rs`.

use std::cell::RefCell;
use std::panic::{AssertUnwindSafe, catch_unwind};

use arcstr::ArcStr;
use wasm_bindgen::prelude::*;

use openmodelica_backend_main::capi;

#[wasm_bindgen]
extern "C" {
    #[wasm_bindgen(js_namespace = console, js_name = log)]
    fn console_log(s: &str);
    #[wasm_bindgen(js_namespace = console, js_name = error)]
    fn console_error(s: &str);
    // Wall-clock (ms) for the simulation chunk budget; wasm has no `Instant`.
    #[wasm_bindgen(js_namespace = performance, js_name = now)]
    fn perf_now() -> f64;
    // Host cancel poll (control block index 0, a cross-thread `SharedArrayBuffer`
    // flag, OMEdit-wasm). Only called after `omc_enable_cancel_poll`, so the
    // global need not exist otherwise.
    #[wasm_bindgen(js_namespace = globalThis, js_name = __omcPollCancel)]
    fn omc_poll_cancel_js() -> i32;
    // Host progress sink (control block indices 1/2). Only called after
    // `omc_enable_progress_sink`, so the global need not exist otherwise.
    #[wasm_bindgen(js_namespace = globalThis, js_name = __omcReportProgress)]
    fn omc_report_progress_js(permille: i32, phase: i32);
    #[wasm_bindgen(js_namespace = globalThis, js_name = __omcReportProgressMessage)]
    fn omc_report_progress_message_js(message: &str);
    // The FMU native-platform compiler, in its own worker. Only called after
    // `omc_enable_fmu_aot`, so the globals need not exist otherwise.
    #[wasm_bindgen(js_namespace = globalThis, js_name = __omcAotPreload)]
    fn omc_aot_preload_js();
    #[wasm_bindgen(js_namespace = globalThis, js_name = __omcAotCompile, catch)]
    fn omc_aot_compile_js(component: &[u8], triple: &str) -> Result<Vec<u8>, JsValue>;
    // The loader libraries, which a wasm omc does not carry (bundle files).
    #[wasm_bindgen(js_namespace = globalThis, js_name = __omcFmuPlatforms)]
    fn omc_fmu_platforms_js() -> Vec<String>;
    #[wasm_bindgen(js_namespace = globalThis, js_name = __omcFmuLoader)]
    fn omc_fmu_loader_js(platform: &str) -> Option<Vec<u8>>;
    #[wasm_bindgen(js_namespace = globalThis, js_name = __omcWasmBlob)]
    fn omc_wasm_blob_js(file: &str) -> Option<Vec<u8>>;
    // The lld of the page, in its own worker, and the files of the installation.
    // Only called after `omc_enable_fmu_lld`.
    #[wasm_bindgen(js_namespace = globalThis, js_name = __omcLld, catch)]
    fn omc_lld_js(args: &str, home: &str, files: &[u8]) -> Result<Vec<u8>, JsValue>;
    #[wasm_bindgen(js_namespace = globalThis, js_name = __omcHomeFile)]
    fn omc_home_file_js(path: &str) -> Option<Vec<u8>>;
    #[wasm_bindgen(js_namespace = globalThis, js_name = __omcHomeHas)]
    fn omc_home_has_js(path: &str) -> bool;
    #[wasm_bindgen(js_namespace = globalThis, js_name = __omcStoreRead)]
    fn omc_store_read_js(seg: u32, off: f64, buf: &mut [u8]) -> bool;
}

fn wall_ms() -> f64 {
    perf_now()
}

fn poll_cancel() -> bool {
    omc_poll_cancel_js() != 0
}

fn report_progress(permille: i32, phase: i32) {
    omc_report_progress_js(permille, phase);
}

/// Enable the cross-thread cancel poll for any blocking omc call (simulate, and
/// the frontend/loader/backend chokepoints). The worker must define
/// `globalThis.__omcPollCancel` first (OMEdit-wasm); the standalone simulator
/// cancels via `omc_sim_free` instead and doesn't call this.
#[wasm_bindgen]
pub fn omc_enable_cancel_poll() {
    metamodelica::cancel::set_cancel_poll(poll_cancel);
}

/// Enable live progress reporting out of a blocking omc call: the runtime writes
/// permille + phase into the shared control block via `globalThis.__omcReportProgress`
/// (which the worker defines). The UI thread reads the block on its own timer.
/// The label of the step goes to `globalThis.__omcReportProgressMessage`.
#[wasm_bindgen]
pub fn omc_enable_progress_sink() {
    metamodelica::cancel::set_progress_sink(report_progress);
    metamodelica::cancel::set_progress_message_sink(omc_report_progress_message_js);
}

fn aot_preload() {
    omc_aot_preload_js();
}

fn aot_compile(component: &[u8], triple: &str) -> Result<Vec<u8>, String> {
    omc_aot_compile_js(component, triple).map_err(|e| e.as_string().unwrap_or_else(|| format!("{e:?}")))
}

fn lld_run(args: &[String], home: &str, files: &[u8]) -> Result<Vec<u8>, String> {
    omc_lld_js(&args.join("\0"), home, files).map_err(|e| e.as_string().unwrap_or_else(|| format!("{e:?}")))
}

/// Let `buildModelFMU` link the FMUs of `--simCodeTarget=cranelift` with the
/// lld of the page, and with the runtime libraries of the platforms from the
/// bundle. The host must define the globals first — see `wasm/fmu-lld.js`.
#[wasm_bindgen]
pub fn omc_enable_fmu_lld() {
    openmodelica_codegen::Codegen::set_lld(openmodelica_codegen::Codegen::LldHost {
        run: lld_run,
        home_file: omc_home_file_js,
        has: omc_home_has_js,
    });
}

/// Let a model's externals reach a library this omc does not embed, through
/// `globalThis.__omcWasmBlob(file)`. The host defines it — see `wasm/wasm-blobs.js`.
#[wasm_bindgen]
pub fn omc_enable_wasm_blobs() {
    openmodelica_codegen_wasm_jit::CodegenWasmJit::set_wasm_blob_source(omc_wasm_blob_js);
    openmodelica_omgraphics::OMGraphics::set_font_source(font_blob);
}

/// The fonts of the icon PNG, in web/fonts beside wasm-blobs/.
fn font_blob(file: &str) -> Option<Vec<u8>> {
    omc_wasm_blob_js(&format!("../fonts/{file}"))
}

/// Let `buildModelFMU(..., platforms={"wasm", "linux64"})` serve native platforms
/// here: the component is compiled by a wasm32-wasip1 build of wasmtime in another
/// worker, and the loader libraries come from the bundle. The host must define the
/// globals first — see `wasm/fmu-aot.js`.
#[wasm_bindgen]
pub fn omc_enable_fmu_aot() {
    openmodelica_codegen_wasm_jit::CodegenWasmJit::set_fmu_aot(aot_compile, aot_preload);
    openmodelica_codegen_wasm_jit::CodegenWasmJit::set_fmu_loaders(omc_fmu_loader_js, omc_fmu_platforms_js());
}

// The compiler emits stdout/stderr in fragments (a `print` call need not end on
// a line boundary), but `console.log`/`console.error` each render one line. Hold
// a per-stream buffer and flush only complete lines, so multi-call output lands
// on one console line instead of many.
thread_local! {
    static OUT_BUF: RefCell<String> = const { RefCell::new(String::new()) };
    static ERR_BUF: RefCell<String> = const { RefCell::new(String::new()) };
    /// The last panic message the hook saw, so [`omc_eval`] can report the real
    /// reason (location + message) instead of a bare "evaluation panicked".
    static LAST_PANIC: RefCell<Option<String>> = const { RefCell::new(None) };
    static LOADED_MODELS: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
}

unsafe extern "C" fn load_model_callback(_class: *mut std::ffi::c_void, name: *const std::ffi::c_char) {
    if !name.is_null() {
        let name = unsafe { std::ffi::CStr::from_ptr(name) }.to_string_lossy().into_owned();
        LOADED_MODELS.with(|l| l.borrow_mut().push(name));
    }
}

fn buffer_lines(buf: &'static std::thread::LocalKey<RefCell<String>>, s: &str, emit: fn(&str)) {
    buf.with(|b| {
        let mut b = b.borrow_mut();
        b.push_str(s);
        while let Some(i) = b.find('\n') {
            // Emit the line without its trailing '\n' (console adds one).
            emit(&b[..i]);
            b.drain(..=i);
        }
    });
}

fn stdout_sink(s: &str) {
    buffer_lines(&OUT_BUF, s, console_log);
}

fn stderr_sink(s: &str) {
    buffer_lines(&ERR_BUF, s, console_error);
}

/// Seed an environment variable in the wasm in-process environment (there is no
/// OS environment on wasm). Call before [`omc_init`] to point the runtime at its
/// install dir, e.g. `omc_set_env("OPENMODELICAHOME", "/")`.
#[wasm_bindgen]
pub fn omc_set_env(name: &str, value: &str) {
    openmodelica_util::System::setEnv(ArcStr::from(name), ArcStr::from(value), true);
}

/// Initialise the compiler runtime. Returns `true` on success. Must be called
/// once before [`omc_eval`]. Mirrors `omc_compiler_init`, but additionally:
///   * routes the compiler's stdout/stderr (and Rust panics) to the JS console,
///   * defaults the code-generation target to `wasm-jit` — the only simCode
///     target usable in-browser (the C/Cpp/FMU targets need an external
///     toolchain and are unavailable here).
#[wasm_bindgen]
pub fn omc_init() -> bool {
    crate::set_revision();
    // Panics → console.error (instead of the default unwinding into a wasm trap
    // with no message). Installed once; the hook is process-global.
    std::panic::set_hook(Box::new(|info| {
        let msg = format!("{info}");
        console_error(&msg);
        LAST_PANIC.with(|p| *p.borrow_mut() = Some(msg));
    }));
    // stdout/stderr → console. First binding wins, so this is a no-op if a
    // previous omc_init already bound them.
    metamodelica::setStdoutHook(stdout_sink);
    metamodelica::setStderrHook(stderr_sink);

    // Route `plot(...)` through the in-page charton renderer instead of spawning
    // the external OMPlot process (which does not exist on wasm).
    crate::wasm_plot::register();
    openmodelica_util::System::omc_set_loadmodel_callback(std::ptr::null_mut(), Some(load_model_callback));

    // wasm has no `Instant`; give the sim driver a wall-clock for the chunk budget.
    openmodelica_codegen_wasm_jit::CodegenWasmJit::set_clock(wall_ms);

    // `System.loadLibrary` has no dlopen to call here; route it to the wasm
    // side-module loader, so `external "C"` functions can still be evaluated at
    // compile time (NFEvalFunction).
    openmodelica_wasm_jit::ext_eval::install();

    // `-d=-buildExternalLibs`: never try to *build* an external "C" library's
    // Resources/BuildProjects (autotools) — impossible in-browser, and it would
    // abort simcode elaboration of table functions. External functions are
    // provided at run time by the ModelicaStandardTables WASI side module (see
    // `sim_runtime_wasmer::define_external_imports`).
    let args = [
        ArcStr::from("--simCodeTarget=wasm-jit"),
        ArcStr::from("-d=-buildExternalLibs"),
    ];
    matches!(catch_unwind(AssertUnwindSafe(|| capi::init(&args))), Ok(Ok(())))
}

// ── WASI preview1 file surface for the host ───────────────────────────────────
//
// The host reads/lists the worker-owned store through a `wasi_snapshot_preview1`
// view (`openmodelica_wasi::wasi::WasiCtx`) — the same surface the standalone
// wasm-jit command module speaks — so the backing store is swappable. A read is
// the spec flow `path_open` → `fd_read` → `fd_close`; listing/stat are by path.

thread_local! {
    /// The host's WASI view of the store. cwd `"/"` so absolute paths and the
    /// store's keys agree (matching `openmodelica_wasi::normalize`'s default cwd).
    static WASI: RefCell<openmodelica_wasi::wasi::WasiCtx> =
        RefCell::new(openmodelica_wasi::wasi::WasiCtx::new("/", vec!["omc".to_string()]));
}

/// preview1 `path_open` (read-only) of absolute key `path`. Returns the new fd,
/// or `-1` if the file is absent.
#[wasm_bindgen]
pub fn wasi_path_open(path: &str) -> i32 {
    WASI.with(|w| match w.borrow_mut().open_read(path) {
        Some(fd) => fd as i32,
        None => -1,
    })
}

/// preview1 `fd_read` (whole file) of an fd from [`wasi_path_open`], or `None`.
#[wasm_bindgen]
pub fn wasi_fd_read(fd: u32) -> Option<Vec<u8>> {
    WASI.with(|w| w.borrow().read_all(fd))
}

/// preview1 `fd_close`.
#[wasm_bindgen]
pub fn wasi_fd_close(fd: u32) {
    WASI.with(|w| {
        w.borrow_mut().close(fd);
    });
}

/// preview1 `path_filestat_get`'s `size` for absolute key `path`, or `-1` if
/// absent (a JS number; sizes here are small config/result files).
#[wasm_bindgen]
pub fn wasi_path_filestat_get(path: &str) -> f64 {
    openmodelica_wasi::wasi::stat_size(path)
        .map(|n| n as f64)
        .unwrap_or(-1.0)
}

/// List directory `path` (absolute; `"/"` is the root) as an array of
/// `{ name: string, isDir: bool }`. The worker-side of preview1 `fd_readdir` for
/// a JS caller (which cannot pass guest dirent buffers): drives the engine's
/// `QDir` enumeration of worker-owned paths.
#[wasm_bindgen]
pub fn wasi_readdir(path: &str) -> JsValue {
    let arr = js_sys::Array::new();
    for e in openmodelica_wasi::wasi::readdir(path) {
        let item = js_sys::Object::new();
        let _ = js_sys::Reflect::set(&item, &JsValue::from_str("name"), &JsValue::from_str(&e.name));
        let _ = js_sys::Reflect::set(&item, &JsValue::from_str("isDir"), &JsValue::from_bool(e.is_dir));
        arr.push(&item);
    }
    arr.into()
}

/// Create/overwrite absolute key `path` with `bytes` (preview1
/// `path_open`(O_CREAT|O_TRUNC) → `fd_write` → `fd_close` collapsed). Lets the JS
/// host stage downloaded library/result files into the store.
#[wasm_bindgen]
pub fn wasi_write_file(path: &str, bytes: &[u8]) {
    openmodelica_wasi::write(path, bytes.to_vec());
}

/// Write many files in one call, from an array of `{ path: string, bytes:
/// Uint8Array }`. Restoring a cached package tree is one postMessage rather than
/// one per file. Returns how many were written; a malformed entry is skipped.
#[wasm_bindgen]
pub fn wasi_write_files(entries: JsValue) -> usize {
    let Ok(arr) = entries.dyn_into::<js_sys::Array>() else {
        return 0;
    };
    let mut written = 0;
    for entry in arr.iter() {
        let path = js_sys::Reflect::get(&entry, &JsValue::from_str("path"))
            .ok()
            .and_then(|v| v.as_string());
        let bytes = js_sys::Reflect::get(&entry, &JsValue::from_str("bytes"))
            .ok()
            .and_then(|v| v.dyn_into::<js_sys::Uint8Array>().ok());
        if let (Some(path), Some(bytes)) = (path, bytes) {
            openmodelica_wasi::write(&path, bytes.to_vec());
            written += 1;
        }
    }
    written
}

/// Remove `path`, whether it is a file or a directory (the store's directories
/// are implicit, so a directory means every key beneath it). Returns true if
/// anything was removed. Embedded builtins are immutable and unaffected.
#[wasm_bindgen]
pub fn wasi_remove(path: &str) -> bool {
    if openmodelica_wasi::remove(path) {
        return true;
    }
    if openmodelica_wasi::is_dir(path) {
        return openmodelica_wasi::fs::remove_dir_all(path).is_ok();
    }
    false
}

/// Move `from` to `to`, either a single file or a whole subtree.
#[wasm_bindgen]
pub fn wasi_rename(from: &str, to: &str) -> bool {
    openmodelica_wasi::fs::rename(from, to).is_ok()
}

fn store_read(seg: u32, off: u64, buf: &mut [u8]) -> bool {
    omc_store_read_js(seg, off as f64, buf)
}

fn set(obj: &js_sys::Object, key: &str, value: JsValue) {
    let _ = js_sys::Reflect::set(obj, &JsValue::from_str(key), &value);
}

/// Persist `<home>/.openmodelica` and the user's files in `/persist` in the host's
/// segment files (`wasm/omc-store.js`), read through `globalThis.__omcStoreRead`,
/// but not the package manager's downloads in `.openmodelica/cache/`. Returns the
/// `.openmodelica` root.
#[wasm_bindgen]
pub fn omc_store_enable() -> String {
    let root = format!("{}/.openmodelica", openmodelica_util::Settings::getHomeDir(false));
    openmodelica_wasi::set_persistent_root(&root, &["cache"], store_read);
    openmodelica_wasi::add_persistent_root("/persist");
    root
}

/// Mount stored files: NUL-separated `paths`, and `[segment, mtime seconds, mtime
/// nanoseconds, offset, length]` for each in `nums`.
#[wasm_bindgen]
pub fn omc_store_mount(paths: &str, nums: &[f64]) -> usize {
    let mut mounted = 0;
    for (path, f) in paths.split('\0').zip(nums.chunks_exact(5)) {
        let mtime = std::time::Duration::new(f[1] as u64, f[2] as u32);
        openmodelica_wasi::mount(path, mtime, f[0] as u32, f[3] as u64, f[4] as u64);
        mounted += 1;
    }
    mounted
}

/// Take a segment that another client stored: mount its files, given as for
/// [`omc_store_mount`], and drop the NUL-separated `removed` paths, except those
/// this instance changed and did not store yet. Returns how many were applied.
#[wasm_bindgen]
pub fn omc_store_apply(paths: &str, nums: &[f64], removed: &str) -> usize {
    let mut applied = 0;
    if !paths.is_empty() {
        for (path, f) in paths.split('\0').zip(nums.chunks_exact(5)) {
            let mtime = std::time::Duration::new(f[1] as u64, f[2] as u32);
            applied +=
                openmodelica_wasi::mount_unless_changed(path, mtime, f[0] as u32, f[3] as u64, f[4] as u64) as usize;
        }
    }
    for path in removed.split('\0').filter(|p| !p.is_empty()) {
        applied += openmodelica_wasi::unmount_unless_changed(path) as usize;
    }
    applied
}

/// What changed below the roots since the last commit, or `undefined`:
/// `{ paths, nums, data, removed }`, with NUL-separated `paths` and `removed`,
/// `[mtime seconds, mtime nanoseconds, length]` for each file in `nums`, and the
/// files' bytes one after the other in `data`.
#[wasm_bindgen]
pub fn omc_store_snapshot() -> JsValue {
    let Some(snap) = openmodelica_wasi::take_snapshot() else {
        return JsValue::UNDEFINED;
    };
    let paths: Vec<&str> = snap.files.iter().map(|f| f.0.as_str()).collect();
    let nums: Vec<f64> = snap
        .files
        .iter()
        .flat_map(|(_, t, len)| [t.as_secs() as f64, t.subsec_nanos() as f64, *len as f64])
        .collect();
    let obj = js_sys::Object::new();
    set(&obj, "paths", JsValue::from_str(&paths.join("\0")));
    set(&obj, "nums", js_sys::Float64Array::from(&nums[..]).into());
    set(&obj, "data", js_sys::Uint8Array::from(&snap.data[..]).into());
    set(&obj, "removed", JsValue::from_str(&snap.removed.join("\0")));
    obj.into()
}

/// Stop recording changes below the root; the host could not save them.
#[wasm_bindgen]
pub fn omc_store_disable() {
    openmodelica_wasi::stop_persisting();
}

/// The last snapshot is stored in segment `seg`, file `i` at `offsets[i]`.
#[wasm_bindgen]
pub fn omc_store_commit(seg: u32, offsets: &[f64]) {
    let offsets: Vec<u64> = offsets.iter().map(|&o| o as u64).collect();
    openmodelica_wasi::commit(seg, &offsets);
}

/// Drain the files the last command tried to download but did not find in the
/// VFS, as an array of `{ urls: string[], filename: string }`. `omc_eval` is
/// synchronous, so it cannot fetch over the network itself; instead the JS host
/// fetches each pending file (the browser streams it for download progress),
/// stages the bytes with [`wasi_write_file`], and re-runs the command, which then
/// finds them in the VFS. See `openmodelica_download`.
#[wasm_bindgen]
pub fn omc_take_pending_downloads() -> JsValue {
    let arr = js_sys::Array::new();
    for (urls, filename) in openmodelica_script_util::PackageManagerExt::take_pending_downloads() {
        let item = js_sys::Object::new();
        let mirrors = js_sys::Array::new();
        for u in &urls {
            mirrors.push(&JsValue::from_str(u));
        }
        let _ = js_sys::Reflect::set(&item, &JsValue::from_str("urls"), &mirrors);
        let _ = js_sys::Reflect::set(&item, &JsValue::from_str("filename"), &JsValue::from_str(&filename));
        arr.push(&item);
    }
    arr.into()
}

/// Drain the top-level classes that omc loaded on its own (a `uses` annotation, a
/// name lookup) since the last call: the native host's loadModel callback.
#[wasm_bindgen]
pub fn omc_take_loaded_models() -> Vec<String> {
    LOADED_MODELS.with(|l| std::mem::take(&mut *l.borrow_mut()))
}

/// Drain the plot commands the last `omc_eval` recorded, as an array of string
/// arrays (each the 18 `PlotCallback` args in ABI order, result file at index 0).
/// A host with its own renderer (OMNotebook-qt) drains this, then reads each
/// result file from the VFS with [`wasi_path_open`]+[`wasi_fd_read`] and draws it.
#[wasm_bindgen]
pub fn omc_take_plot_commands() -> JsValue {
    let arr = js_sys::Array::new();
    for cmd in crate::wasm_plot::take_plot_commands() {
        let args = js_sys::Array::new();
        for a in &cmd {
            args.push(&JsValue::from_str(a));
        }
        arr.push(&args);
    }
    arr.into()
}

/// Unzip `data` into the VFS, mounting each entry under `mount` (e.g.
/// `mount="/lib"`, entry `Modelica 4.1.0/package.mo` → `/lib/Modelica 4.1.0/
/// package.mo`). One fetch + this call stages a whole Modelica library; point
/// MODELICAPATH at `mount` and `loadModel`. Returns the number of files written
/// or an error string.
#[wasm_bindgen]
pub fn omc_vfs_load_zip(mount: &str, data: &[u8]) -> Result<usize, String> {
    let reader = std::io::Cursor::new(data);
    let mut zip = zip::ZipArchive::new(reader).map_err(|e| format!("zip open: {e}"))?;
    let mut count = 0usize;
    for i in 0..zip.len() {
        let mut entry = zip.by_index(i).map_err(|e| format!("zip entry {i}: {e}"))?;
        if !entry.is_file() {
            continue;
        }
        // `enclosed_name` strips any `..`/absolute components (zip-slip safe).
        let Some(name) = entry.enclosed_name() else { continue };
        let path = format!("{}/{}", mount.trim_end_matches('/'), name.to_string_lossy());
        let mut buf = Vec::with_capacity(entry.size() as usize);
        std::io::Read::read_to_end(&mut entry, &mut buf).map_err(|e| format!("read {name:?}: {e}"))?;
        openmodelica_wasi::write(&path, buf);
        count += 1;
    }
    Ok(count)
}

/// Dispatch one typed OMEdit scripting call: the bridge posts
/// `{"fn": …, "args": […]}` and gets back `{"result": …}` or `{"error": …}`.
/// Present only with the `scripting_api` feature (the OMEdit C-ABI crate).
#[cfg(feature = "scripting_api")]
#[wasm_bindgen]
pub fn omc_abi(request: &str) -> String {
    openmodelica_scripting_qt::scripting_api_qt::omc_abi_dispatch(request)
}

// ── Direct simulation-result access (no intermediate result file) ─────────────
//
// After a `simulate(...)`, the wasm-jit runtime keeps the finished run's signals
// in memory. These read them straight out — the web simulator plots from these
// instead of parsing a `.mat`/`_init.bin`. Index order matches between
// [`omc_sim_series`] and [`omc_sim_column`].

/// Metadata for the last run's signals (excluding `time`): an array of
/// `{ name, comment, unit, displayUnit, relativeQuantity, constant, alias }`.
/// `unit` and `displayUnit` name entries of [`omc_sim_units`]. `constant` marks parameters/constants and
/// signals that never change; `alias` marks a signal that reads the *same stored
/// column* as an earlier one (the `.mat`'s `dataInfo` aliasing — distinct columns
/// are distinct signals). The plot shows only `!constant && !alias`. Empty if no run.
#[wasm_bindgen]
pub fn omc_sim_series() -> JsValue {
    let arr = js_sys::Array::new();
    openmodelica_codegen_wasm_jit::CodegenWasmJit::with_last_sim(|sim| {
        for s in &sim.series {
            let item = js_sys::Object::new();
            let _ = js_sys::Reflect::set(&item, &JsValue::from_str("name"), &JsValue::from_str(&s.name));
            let _ = js_sys::Reflect::set(&item, &JsValue::from_str("comment"), &JsValue::from_str(&s.comment));
            let _ = js_sys::Reflect::set(&item, &JsValue::from_str("unit"), &JsValue::from_str(&s.unit));
            let _ = js_sys::Reflect::set(
                &item,
                &JsValue::from_str("displayUnit"),
                &JsValue::from_str(&s.display_unit),
            );
            let _ = js_sys::Reflect::set(
                &item,
                &JsValue::from_str("relativeQuantity"),
                &JsValue::from_bool(s.relative_quantity),
            );
            let _ = js_sys::Reflect::set(&item, &JsValue::from_str("constant"), &JsValue::from_bool(s.constant));
            let _ = js_sys::Reflect::set(&item, &JsValue::from_str("alias"), &JsValue::from_bool(s.alias));
            arr.push(&item);
        }
    });
    arr.into()
}

/// The last run's editable initial conditions: an array of `{ name, comment,
/// unit, displayUnit, relativeQuantity, value }`, plus `enumNames` for an
/// enumeration (its value is the 1-based index). Feed edits back via
/// `-override=name=value` on the next simulate, in the variable's own `unit`.
#[wasm_bindgen]
pub fn omc_sim_parameters() -> JsValue {
    let arr = js_sys::Array::new();
    openmodelica_codegen_wasm_jit::CodegenWasmJit::with_last_sim(|sim| {
        for p in &sim.params {
            let item = js_sys::Object::new();
            let _ = js_sys::Reflect::set(&item, &JsValue::from_str("name"), &JsValue::from_str(&p.name));
            let _ = js_sys::Reflect::set(&item, &JsValue::from_str("comment"), &JsValue::from_str(&p.comment));
            let _ = js_sys::Reflect::set(&item, &JsValue::from_str("unit"), &JsValue::from_str(&p.unit));
            let _ = js_sys::Reflect::set(
                &item,
                &JsValue::from_str("displayUnit"),
                &JsValue::from_str(&p.display_unit),
            );
            let _ = js_sys::Reflect::set(
                &item,
                &JsValue::from_str("relativeQuantity"),
                &JsValue::from_bool(p.relative_quantity),
            );
            let _ = js_sys::Reflect::set(&item, &JsValue::from_str("value"), &JsValue::from_f64(p.value));
            if !p.enum_names.is_empty() {
                let names = js_sys::Array::new();
                for n in &p.enum_names {
                    names.push(&JsValue::from_str(n));
                }
                let _ = js_sys::Reflect::set(&item, &JsValue::from_str("enumNames"), &names);
            }
            arr.push(&item);
        }
    });
    arr.into()
}

/// The display units of the last run's units: `{ "K": [{ name, factor, offset,
/// inverse }], ... }`, the same shape the FMI simulator gets from an FMU's
/// `<UnitDefinitions>`. A value in the unit shows as `factor * v + offset`
/// (`factor / v` when `inverse`); a `relativeQuantity` signal drops the offset.
#[wasm_bindgen]
pub fn omc_sim_units() -> JsValue {
    let map = js_sys::Object::new();
    openmodelica_codegen_wasm_jit::CodegenWasmJit::with_last_sim(|sim| {
        for u in &sim.units {
            if u.display_units.is_empty() {
                continue;
            }
            let list = js_sys::Array::new();
            for d in &u.display_units {
                let item = js_sys::Object::new();
                let _ = js_sys::Reflect::set(&item, &JsValue::from_str("name"), &JsValue::from_str(&d.name));
                let _ = js_sys::Reflect::set(&item, &JsValue::from_str("factor"), &JsValue::from_f64(d.factor));
                let _ = js_sys::Reflect::set(&item, &JsValue::from_str("offset"), &JsValue::from_f64(d.offset));
                let _ = js_sys::Reflect::set(&item, &JsValue::from_str("inverse"), &JsValue::from_bool(d.inverse));
                list.push(&item);
            }
            let _ = js_sys::Reflect::set(&map, &JsValue::from_str(&u.name), &list);
        }
    });
    map.into()
}

/// `{ model, file, start, stop, rows }` for the last run, or `null` if none.
/// `file` is the result file the run actually wrote, whose suffix is the format
/// it was written in (`-outputFormat` can have moved it off the requested one).
#[wasm_bindgen]
pub fn omc_sim_info() -> JsValue {
    openmodelica_codegen_wasm_jit::CodegenWasmJit::with_last_sim(|sim| {
        let o = js_sys::Object::new();
        let _ = js_sys::Reflect::set(&o, &JsValue::from_str("model"), &JsValue::from_str(&sim.model_name));
        let _ = js_sys::Reflect::set(&o, &JsValue::from_str("file"), &JsValue::from_str(&sim.result_file));
        let _ = js_sys::Reflect::set(&o, &JsValue::from_str("start"), &JsValue::from_f64(sim.start_time));
        let _ = js_sys::Reflect::set(&o, &JsValue::from_str("stop"), &JsValue::from_f64(sim.stop_time));
        let _ = js_sys::Reflect::set(&o, &JsValue::from_str("rows"), &JsValue::from_f64(sim.n_rows() as f64));
        let st = &sim.stats;
        for (k, v) in [
            ("steps", st.steps),
            ("resEvals", st.res_evals),
            ("jacEvals", st.jac_evals),
            ("errTestFails", st.err_test_fails),
            ("convTestFails", st.conv_test_fails),
            ("stateEvents", st.state_events),
            ("timeEvents", st.time_events),
        ] {
            let _ = js_sys::Reflect::set(&o, &JsValue::from_str(k), &JsValue::from_f64(v as f64));
        }
        o.into()
    })
    .unwrap_or(JsValue::NULL)
}

/// The last run's result file as `format` (`arrow`, `mat` or `csv`), for a
/// download in a format other than the one the run wrote. The file's own format
/// is returned unconverted; converting to `mat`/`csv` drops the String variables
/// they cannot hold. `None` on failure — read `getErrorString()`.
#[wasm_bindgen]
pub fn omc_sim_result_as(format: &str) -> Option<Vec<u8>> {
    openmodelica_codegen_wasm_jit::CodegenWasmJit::last_sim_result_as(format)
}

/// The independent `time` column of the last run as a `Float64Array`, or `None`.
#[wasm_bindgen]
pub fn omc_sim_time() -> Option<Vec<f64>> {
    openmodelica_codegen_wasm_jit::CodegenWasmJit::with_last_sim(|sim| sim.time())
}

/// The values of series `index` (as in [`omc_sim_series`]) as a `Float64Array`.
/// A time-invariant signal returns a length-1 array. `None` if out of range /
/// no run.
#[wasm_bindgen]
pub fn omc_sim_column(index: usize) -> Option<Vec<f64>> {
    openmodelica_codegen_wasm_jit::CodegenWasmJit::with_last_sim(|sim| sim.values(index)).flatten()
}

/// Evaluate one interactive command and return its reply — the same string the
/// `--interactive=zmq` server returns for a request. Evaluation errors and
/// panics are returned as `"Error: …"` text rather than thrown, so a REPL can
/// keep running.
#[wasm_bindgen]
pub fn omc_eval(command: &str) -> String {
    LAST_PANIC.with(|p| *p.borrow_mut() = None);
    // An alarm stops only the command in which it runs out.
    if metamodelica::cancel::alarm_expired() {
        metamodelica::cancel::set_alarm(0);
    }
    match catch_unwind(AssertUnwindSafe(|| capi::eval(ArcStr::from(command)))) {
        Ok(Ok((_keep, reply))) => reply.to_string(),
        Ok(Err(e)) => format!("Error: {e}"),
        Err(_) => match LAST_PANIC.with(|p| p.borrow_mut().take()) {
            Some(msg) => format!("Error: evaluation panicked: {msg}"),
            None => "Error: evaluation panicked".to_owned(),
        },
    }
}

/// `simulate(...)` without the string command's O(program) env build; errors returned as `"Error: …"`.
#[wasm_bindgen]
pub fn omc_simulate(
    class_name: &str,
    stop_time: f64,
    number_of_intervals: i32,
    tolerance: f64,
    method: &str,
    simflags: &str,
) -> String {
    LAST_PANIC.with(|p| *p.borrow_mut() = None);
    let run = || {
        capi::simulate(
            ArcStr::from(class_name),
            stop_time,
            number_of_intervals,
            tolerance,
            ArcStr::from(method),
            ArcStr::from(simflags),
        )
    };
    match catch_unwind(AssertUnwindSafe(run)) {
        Ok(reply) => reply.to_string(),
        Err(_) => match LAST_PANIC.with(|p| p.borrow_mut().take()) {
            Some(msg) => format!("Error: simulation panicked: {msg}"),
            None => "Error: simulation panicked".to_owned(),
        },
    }
}

// --- resumable / cancellable simulation --------------------------------------
// The blocking `omc_simulate` can't be interrupted, and killing the worker loses the
// loaded library + warmed JIT. Instead the worker builds the model then drives the
// run in time-bounded chunks (`omc_sim_start`/`omc_sim_advance`/`omc_sim_free`),
// draining a cancel between chunks; results reach the page via the `omc_sim_*`
// getters. See HANDOFF-sim-cancel.md.

/// The last resumable run's model output (prints, `LOG_ASSERT` blocks, chattering,
/// `-lv=LOG_STATS`). Valid until the next `omc_sim_start`; set even on failure.
#[wasm_bindgen]
pub fn omc_sim_log() -> String {
    openmodelica_codegen_wasm_jit::CodegenWasmJit::last_sim_log()
}

/// `{ s, nls, nlsLS, ls, lss }`: the values each solver flag accepts.
#[wasm_bindgen]
pub fn omc_sim_solver_options() -> JsValue {
    let o = js_sys::Object::new();
    for (flag, values) in openmodelica_codegen_wasm_jit::CodegenWasmJit::solver_options() {
        let arr = js_sys::Array::new();
        for v in values {
            arr.push(&JsValue::from_str(v));
        }
        let _ = js_sys::Reflect::set(&o, &JsValue::from_str(flag), &arr);
    }
    o.into()
}

/// The `method=` values a Co-Simulation wasm FMU can be exported with.
#[wasm_bindgen]
pub fn omc_fmu_cs_solvers() -> JsValue {
    let arr = js_sys::Array::new();
    for v in openmodelica_codegen_wasm_jit::CodegenWasmJit::fmu_cs_solvers() {
        arr.push(&JsValue::from_str(v));
    }
    arr.into()
}

/// The JSON reply of the FMI settings guide to a JSON request, see
/// `openmodelica_fmi_guide::call`. For the clients of omc; not a scripting function.
#[wasm_bindgen]
pub fn omc_fmi_guide(request: &str) -> String {
    openmodelica_fmi_guide::call(request)
}

/// The native platforms an exported FMU can serve. Needs [`omc_enable_fmu_aot`].
#[wasm_bindgen]
pub fn omc_fmu_platforms() -> JsValue {
    let arr = js_sys::Array::new();
    for v in openmodelica_codegen_wasm_jit::CodegenWasmJit::fmu_platforms() {
        arr.push(&JsValue::from_str(&v));
    }
    arr.into()
}

/// The native platforms of a `--simCodeTarget=cranelift` FMU. Needs
/// [`omc_enable_fmu_lld`].
#[wasm_bindgen]
pub fn omc_fmu_lld_platforms() -> JsValue {
    let arr = js_sys::Array::new();
    for v in openmodelica_codegen::Codegen::fmu_lld_platforms() {
        arr.push(&JsValue::from_str(&v));
    }
    arr.into()
}

/// Start a resumable run of a model already built by `buildModel` (keyed by its
/// `prefix`; `result_file` is where the result goes, in the format that `simflags`
/// or the model select). `false` on failure — read `getErrorString()`.
#[wasm_bindgen]
pub fn omc_sim_start(prefix: &str, result_file: &str, simflags: &str) -> bool {
    LAST_PANIC.with(|p| *p.borrow_mut() = None);
    let run = || openmodelica_codegen_wasm_jit::CodegenWasmJit::sim_start(prefix, result_file, simflags);
    matches!(catch_unwind(AssertUnwindSafe(run)), Ok(Ok(())))
}

/// Integrate for about `budget_ms` of wall-clock, then return so the worker can
/// yield. Codes: `0` running (call again), `1` done, `2` terminated (`terminate()`),
/// `3` cancelled, `-1` error (read `getErrorString()`). On `1`/`2` the results are
/// ready via the `omc_sim_*` getters and the result file is written; on `3`/`-1`/`1`/`2`
/// the session is freed.
#[wasm_bindgen]
pub fn omc_sim_advance(budget_ms: f64) -> i32 {
    use openmodelica_codegen_wasm_jit::CodegenWasmJit::SimStatus;
    LAST_PANIC.with(|p| *p.borrow_mut() = None);
    let run = || openmodelica_codegen_wasm_jit::CodegenWasmJit::sim_advance(budget_ms);
    match catch_unwind(AssertUnwindSafe(run)) {
        Ok(Ok(SimStatus::Running)) => 0,
        Ok(Ok(SimStatus::Done)) => 1,
        Ok(Ok(SimStatus::Terminated)) => 2,
        Ok(Ok(SimStatus::Cancelled)) => 3,
        _ => -1,
    }
}

/// Drop the active simulation session (freeing its external objects). Used by the
/// worker's Cancel path; safe with no active session.
#[wasm_bindgen]
pub fn omc_sim_free() {
    let _ = catch_unwind(AssertUnwindSafe(
        openmodelica_codegen_wasm_jit::CodegenWasmJit::sim_free,
    ));
}

/// Request cancellation of the running simulation (mirrors the native C ABI). The
/// simulator cancels via `omc_sim_free` instead; this is used by the SAB cancel path.
#[wasm_bindgen]
pub fn omc_request_cancel() {
    openmodelica_codegen_wasm_jit::CodegenWasmJit::request_cancel();
}
