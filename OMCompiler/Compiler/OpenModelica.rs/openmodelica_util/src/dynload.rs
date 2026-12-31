// Manually written file.
//
// Dynamic loading of native shared objects: `System.loadLibrary`,
// `System.lookupFunction`, `System.freeLibrary` and `System.freeFunction`
// forward here. The new frontend calls `external "C"` functions through it
// (`FFI`), and the wasm-jit simulation host resolves external functions with it.
// The loaded libraries and functions are kept behind a single mutex.
//
// The platform dynamic-loading primitives (dlopen/LoadLibrary etc.) live in the
// [`dl`] submodule, with a POSIX backend and a Windows (kernel32) backend; the
// rest of the module is platform-neutral.

use std::collections::HashMap;
use std::sync::{LazyLock, Mutex};

use core::ffi::c_void;
use metamodelica::Result;

// ---------------------------------------------------------------------------
// Platform dynamic-loading primitives. The POSIX backend wraps libdl; the
// Windows backend wraps the kernel32 module API. Both expose the same set of
// `usize`-handle helpers the loader below is written against.
// ---------------------------------------------------------------------------
#[cfg(unix)]
pub(crate) mod dl {
    use core::ffi::c_void;
    use libc::c_int;
    use metamodelica::Result;
    use std::ffi::{CStr, CString};

    #[cfg(target_os = "linux")]
    const DEEP: c_int = libc::RTLD_DEEPBIND;
    #[cfg(target_os = "freebsd")]
    const DEEP: c_int = 0x4000; // RTLD_DEEPBIND in <dlfcn.h>, not in libc
    #[cfg(not(any(target_os = "linux", target_os = "freebsd")))]
    const DEEP: c_int = 0;

    const LOCAL: c_int = libc::RTLD_LOCAL | DEEP;

    const FLAGS: c_int = LOCAL | libc::RTLD_NOW;

    fn flags(lazy: bool) -> c_int {
        LOCAL | if lazy { libc::RTLD_LAZY } else { libc::RTLD_NOW }
    }

    // C-runtime shared objects external-function libraries link against
    // (DT_NEEDED), preloaded RTLD_GLOBAL so the loader resolves them.
    pub const RUNTIME_LIBS: &[&str] = &["libOpenModelicaRuntimeC.so", "libopenblas.so.0"];

    pub fn last_error() -> String {
        let e = unsafe { libc::dlerror() };
        if e.is_null() {
            "unknown error".to_owned()
        } else {
            unsafe { CStr::from_ptr(e) }.to_string_lossy().into_owned()
        }
    }

    pub fn open(path: &str) -> Result<usize> {
        open_with_binding(path, false)
    }

    pub fn open_with_binding(path: &str, lazy: bool) -> Result<usize> {
        open_library(path, flags(lazy)).map_err(|e| {
            super::record_load_error(e);
            "dlopen `{path}`: {}"
        })
    }

    fn open_library(path: &str, mode: c_int) -> std::result::Result<usize, String> {
        let c = CString::new(path).map_err(|_| "NUL byte in path".to_owned())?;
        let dlopen = |name: &CStr| {
            unsafe { libc::dlerror() }; // clear any stale error
            match unsafe { libc::dlopen(name.as_ptr(), mode) } {
                h if h.is_null() => Err(last_error()),
                h => Ok(h as usize),
            }
        };
        let opened = dlopen(&c);
        #[cfg(target_os = "linux")]
        if opened.is_err()
            && path.contains('/')
            && let Some(stub) = rpath_stub(path)
        {
            use std::os::fd::AsRawFd;
            let name = CString::new(format!("/proc/self/fd/{}", stub.as_raw_fd())).unwrap();
            let loaded = dlopen(&name)?;
            let opened = dlopen(&c);
            close(loaded);
            return opened;
        }
        opened
    }

    /// A shared object with no code that needs the library `path` and has its
    /// directory as DT_RPATH. The loader then looks there for what the library needs,
    /// as it does for a simulation executable.
    #[cfg(target_os = "linux")]
    fn rpath_stub(path: &str) -> Option<std::fs::File> {
        use std::io::{Read, Write};
        use std::os::fd::FromRawFd;
        const EHDR: usize = 64;
        const PHDR: usize = 56;
        const SYM: usize = 24;
        let path = std::path::absolute(path).ok()?;
        let mut header = [0u8; EHDR];
        std::fs::File::open(&path).ok()?.read_exact(&mut header).ok()?;
        const ELF64_LITTLE_ENDIAN: &[u8] = b"\x7fELF\x02\x01";
        if !header.starts_with(ELF64_LITTLE_ENDIAN) {
            return None;
        }

        let mut strings = vec![0u8];
        let mut string = |s: &std::path::Path| {
            let at = strings.len() as u64;
            strings.extend(s.as_os_str().as_encoded_bytes());
            strings.push(0);
            at
        };
        let needed = string(path.file_name()?.as_ref());
        let rpath = string(path.parent()?);

        let dynamic_at = EHDR + 3 * PHDR;
        let symbols_at = dynamic_at + 7 * 16;
        let strings_at = symbols_at + SYM;
        let size = (strings_at + strings.len()) as u64;
        const DT_NULL: i64 = 0;
        const DT_NEEDED: i64 = 1;
        const DT_STRTAB: i64 = 5;
        const DT_SYMTAB: i64 = 6;
        const DT_STRSZ: i64 = 10;
        const DT_SYMENT: i64 = 11;
        const DT_RPATH: i64 = 15;
        let dynamic = [
            (DT_NEEDED, needed),
            (DT_RPATH, rpath),
            (DT_STRTAB, strings_at as u64),
            (DT_STRSZ, strings.len() as u64),
            (DT_SYMTAB, symbols_at as u64),
            (DT_SYMENT, SYM as u64),
            (DT_NULL, 0),
        ];

        let mut image = header.to_vec();
        image[24..48].fill(0); // e_entry, e_phoff, e_shoff
        image[32..40].copy_from_slice(&(EHDR as u64).to_le_bytes());
        for (at, value) in [(54, PHDR as u16), (56, 3), (58, 0), (60, 0), (62, 0)] {
            image[at..at + 2].copy_from_slice(&value.to_le_bytes());
        }
        let segments = [
            (libc::PT_LOAD, 0, size, 0x10000),
            (libc::PT_DYNAMIC, dynamic_at as u64, 7 * 16, 8),
            // Without it, the loader makes the stack executable.
            (libc::PT_GNU_STACK, 0, 0, 16),
        ];
        for (kind, at, size, align) in segments {
            image.extend(kind.to_le_bytes());
            image.extend((libc::PF_R | libc::PF_W).to_le_bytes());
            for word in [at, at, at, size, size, align] {
                image.extend(word.to_le_bytes());
            }
        }
        for (tag, value) in dynamic {
            image.extend(tag.to_le_bytes());
            image.extend(value.to_le_bytes());
        }
        image.extend([0; SYM]);
        image.extend(&strings);

        let fd = unsafe { libc::memfd_create(c"omc-rpath".as_ptr(), libc::MFD_CLOEXEC) };
        if fd < 0 {
            return None;
        }
        let mut file = unsafe { std::fs::File::from_raw_fd(fd) };
        file.write_all(&image).ok()?;
        Some(file)
    }

    /// Open the running process (resolve symbols already in the image).
    pub fn open_self() -> Result<usize> {
        unsafe { libc::dlerror() };
        let h = unsafe { libc::dlopen(std::ptr::null(), FLAGS) };
        if h.is_null() {
            return Err("dlopen process: {}");
        }
        Ok(h as usize)
    }

    /// Where an external library finds the runtime's symbols: the global scope.
    pub fn runtime_scope() -> Option<usize> {
        open_self().ok()
    }

    /// Preload a library into the global scope so later loads resolve its
    /// symbols. Returns true on success.
    pub fn open_global(name: &str) -> bool {
        let Ok(c) = CString::new(name) else { return false };
        unsafe { libc::dlerror() };
        !unsafe { libc::dlopen(c.as_ptr(), libc::RTLD_GLOBAL | libc::RTLD_NOW) }.is_null()
    }

    /// Global scope, deferred binding: for libraries that reference each other, so
    /// the order they are loaded in need not be a topological one.
    pub fn open_global_deferred(name: &str) -> std::result::Result<usize, String> {
        open_global_mode(name, libc::RTLD_LAZY)
    }

    /// Global scope, immediate binding. A lazy bind that fails is not an error the
    /// caller sees: the loader prints `symbol lookup error` and kills the process.
    pub fn open_global_bound(name: &str) -> std::result::Result<usize, String> {
        open_global_mode(name, libc::RTLD_NOW)
    }

    fn open_global_mode(name: &str, binding: c_int) -> std::result::Result<usize, String> {
        // DEEPBIND too, or omc's own symbols interpose the library's
        // (libcom_err's `error_message` over ModelicaSDF's buffer of that name).
        open_library(name, libc::RTLD_GLOBAL | DEEP | binding)
    }

    pub fn sym(handle: usize, name: &str) -> Option<usize> {
        let c = CString::new(name).ok()?;
        let p = unsafe { libc::dlsym(handle as *mut c_void, c.as_ptr()) };
        if p.is_null() { None } else { Some(p as usize) }
    }

    pub fn close(handle: usize) {
        unsafe { libc::dlclose(handle as *mut c_void) };
    }
}

#[cfg(windows)]
pub(crate) mod dl {
    use core::ffi::{c_char, c_void};
    use metamodelica::Result;
    use std::ffi::CString;

    type HMODULE = *mut c_void;

    unsafe extern "system" {
        fn LoadLibraryA(name: *const c_char) -> HMODULE;
        fn GetModuleHandleA(name: *const c_char) -> HMODULE;
        fn GetProcAddress(module: HMODULE, name: *const c_char) -> *mut c_void;
        fn FreeLibrary(module: HMODULE) -> i32;
        fn GetLastError() -> u32;
        fn GetModuleHandleExA(flags: u32, addr: *const c_char, module: *mut HMODULE) -> i32;
    }
    const GET_MODULE_HANDLE_EX_FLAG_PIN: u32 = 0x1;

    // The Windows DLLs an external-function library depends on are resolved by
    // the loader through the executable's directory and PATH; preloading them by
    // name pins the same copy in the process. Names mirror RUNTIME_LIBS above.
    pub const RUNTIME_LIBS: &[&str] = &["OpenModelicaRuntimeC.dll", "libopenblas.dll"];

    pub fn last_error() -> String {
        format!("error {}", unsafe { GetLastError() })
    }

    pub fn open(path: &str) -> Result<usize> {
        open_with_binding(path, false)
    }

    /// Windows resolves imports when the module is loaded and offers no way to
    /// defer it, so `lazy` has nothing to select here.
    pub fn open_with_binding(path: &str, _lazy: bool) -> Result<usize> {
        let c = CString::new(path).map_err(|_| "dynload: NUL byte in path")?;
        let h = unsafe { LoadLibraryA(c.as_ptr()) };
        if h.is_null() {
            super::record_load_error(last_error());
            return Err("LoadLibrary `{path}`: {}");
        }
        Ok(h as usize)
    }

    pub fn open_self() -> Result<usize> {
        let h = unsafe { GetModuleHandleA(std::ptr::null()) };
        if h.is_null() {
            return Err("GetModuleHandle(process): {}");
        }
        Ok(h as usize)
    }

    /// Where an external library finds the runtime's symbols: the runtime DLL
    /// it imports them from.
    pub fn runtime_scope() -> Option<usize> {
        let c = CString::new(RUNTIME_LIBS[0]).ok()?;
        let h = unsafe { GetModuleHandleA(c.as_ptr()) };
        if h.is_null() { None } else { Some(h as usize) }
    }

    pub fn open_global(name: &str) -> bool {
        let Ok(c) = CString::new(name) else { return false };
        let h = unsafe { LoadLibraryA(c.as_ptr()) };
        if h.is_null() {
            return false;
        }
        // Pin it so its globals (PRNG seed, Print/error buffers) survive a
        // later FreeLibrary of a function DLL.
        let mut module: HMODULE = std::ptr::null_mut();
        unsafe {
            GetModuleHandleExA(GET_MODULE_HANDLE_EX_FLAG_PIN, c.as_ptr(), &mut module);
        }
        true
    }

    /// The Windows loader resolves every import at load time and has no global
    /// scope; a plain `LoadLibrary` is what both binding modes mean here.
    pub fn open_global_deferred(name: &str) -> std::result::Result<usize, String> {
        let c = CString::new(name).map_err(|_| "NUL byte in path".to_owned())?;
        let h = unsafe { LoadLibraryA(c.as_ptr()) };
        if h.is_null() { Err(last_error()) } else { Ok(h as usize) }
    }

    pub fn open_global_bound(name: &str) -> std::result::Result<usize, String> {
        open_global_deferred(name)
    }

    pub fn sym(handle: usize, name: &str) -> Option<usize> {
        let c = CString::new(name).ok()?;
        let p = unsafe { GetProcAddress(handle as HMODULE, c.as_ptr()) };
        if p.is_null() { None } else { Some(p as usize) }
    }

    pub fn close(handle: usize) {
        unsafe { FreeLibrary(handle as HMODULE) };
    }
}

struct Registry {
    /// loadLibrary handle → module handle (cast to usize so the map is `Send`).
    libs: HashMap<i32, usize>,
    /// lookupFunction handle → function address.
    funcs: HashMap<i32, usize>,
    next_lib: i32,
    next_func: i32,
}

impl Registry {
    fn new() -> Self {
        Registry {
            libs: HashMap::new(),
            funcs: HashMap::new(),
            next_lib: 1,
            next_func: 1,
        }
    }
}

static REGISTRY: LazyLock<Mutex<Registry>> = LazyLock::new(|| Mutex::new(Registry::new()));

unsafe extern "C" {
    /// Panic-mode variants for the simulation host: the shims report the message
    /// and then call the Rust `omrs_runtime_abort` (a panic) instead of the
    /// runtime's throw — whose simulation-side `longjmp` has no jump buffer set
    /// up here. See [`ensure_sim_error_interception`] and `runtime_error_shim.c`.
    fn omrs_install_modelica_error_panic(err_slot: *mut c_void, verr_slot: *mut c_void);
    fn omrs_install_omc_assert_panic(assert_slot: *mut c_void);

    /// C shim: rebind the runtime's `OpenModelica_ModelicaVFormat{Message,Warning}`
    /// slots so an external function's messages reach the running simulation's
    /// log instead of the runtime's never-enabled `OMC_LOG_STDOUT` stream.
    fn omrs_install_modelica_message(
        msg_slot: *mut c_void,
        warn_slot: *mut c_void,
        msg_hook: ModelicaMessageHook,
        warn_hook: ModelicaMessageHook,
    );
}

/// Renders a `ModelicaMessage`/`ModelicaWarning` for the simulation host;
/// returns whether it took it. See [`install_modelica_message_interception`].
pub type ModelicaMessageHook = extern "C" fn(*const core::ffi::c_char) -> i32;

fn dlsym_addr(handle: usize, name: &str) -> Option<usize> {
    dl::sym(handle, name)
}

/// Preload the OMC C runtime libraries that external-function shared
/// objects link against (DT_NEEDED), once per process.
///
/// Function libraries name `libOpenModelicaRuntimeC.so` as a dependency, and
/// `ffi/libModelicaExternalC.so` and its siblings take `ModelicaUtilities` from
/// whatever process loads them (on Windows they import it from
/// `OpenModelicaRuntimeC.dll`). The Rust port does not link
/// the C runtime, so we dlopen it RTLD_GLOBAL from the installation's omc
/// lib dir before loading user libraries. A missing runtime lib is not an
/// error — libraries without that dependency still load fine.
fn ensure_runtime_solibs() {
    use std::sync::Once;
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        for lib in dl::RUNTIME_LIBS {
            // First by basename: this resolves through the binary's RUNPATH
            // (`$ORIGIN/../lib/<triple>/omc`, see openmodelica/build.rs) and
            // — crucially — registers the library in ld.so's link map under
            // its DT_NEEDED name, since it has no SONAME. Only then does a
            // dependent library's `NEEDED libOpenModelicaRuntimeC.so` match
            // the already-loaded copy, exactly as it does in the reference
            // omc process (which links the library outright). On Windows the
            // loader resolves DLL dependencies via the exe directory and PATH,
            // so the basename load both finds and pins the runtime DLL.
            if dl::open_global(lib) {
                continue;
            }
            // Fallback for uninstalled layouts (e.g. running from
            // target/debug): load by full path from the installation's omc
            // lib dir. This satisfies direct dlopen uses but not DT_NEEDED
            // references (the link-map name is then the full path).
            let Ok(install_dir) = crate::Settings::getInstallationDirectoryPath() else {
                return;
            };
            let path = format!("{install_dir}/lib/{}/omc/{lib}", crate::Autoconf::triple);
            dl::open_global(&path);
        }
    });
}

/// `System.loadLibrary`: open the shared object and return a handle.
/// `relative` resolves the name against the current directory like the C
/// runtime (`./name`); an empty name opens the running process.
/// Why the last [`load_library`] failed, for a caller searching a list of
/// candidate paths: the error it reports is about the whole list, so each
/// path's reason has to survive until it gives up.
static LAST_LOAD_ERROR: Mutex<String> = Mutex::new(String::new());

pub(crate) fn record_load_error(msg: String) {
    *LAST_LOAD_ERROR.lock().unwrap() = msg;
}

/// `System.getLoadLibraryError`.
pub fn last_load_error() -> String {
    LAST_LOAD_ERROR.lock().unwrap().clone()
}

pub fn load_library(path: &str, relative: bool, debug: bool) -> Result<i32> {
    load_library_with_binding(path, relative, debug, false)
}

/// `System.loadLibraryLazy`: as [`load_library`], but binds symbols when they
/// are used rather than when the library is loaded.
pub fn load_library_lazy(path: &str, relative: bool, debug: bool) -> Result<i32> {
    load_library_with_binding(path, relative, debug, true)
}

fn load_library_with_binding(path: &str, relative: bool, debug: bool, lazy: bool) -> Result<i32> {
    ensure_runtime_solibs();
    record_load_error(String::new());
    let handle = if path.is_empty() {
        dl::open_self()?
    } else if relative && !path.starts_with('/') {
        dl::open_with_binding(&format!("./{path}"), lazy)?
    } else {
        dl::open_with_binding(path, lazy)?
    };
    let mut reg = REGISTRY.lock().unwrap();
    let idx = reg.next_lib;
    reg.next_lib += 1;
    reg.libs.insert(idx, handle);
    if debug {
        eprintln!("LIB LOAD [{path}] index[{idx}].");
    }
    Ok(idx)
}

/// `System.lookupFunction`: resolve a symbol inside a loaded library and return
/// a handle to it.
pub fn lookup_function(lib: i32, name: &str) -> Result<i32> {
    let mut reg = REGISTRY.lock().unwrap();
    let handle = *reg
        .libs
        .get(&lib)
        .ok_or_else(|| "lookupFunction: invalid library handle {lib}")?;
    let addr = dlsym_addr(handle, name).ok_or_else(|| "lookupFunction: `{name}` not found: {}")?;
    let idx = reg.next_func;
    reg.next_func += 1;
    reg.funcs.insert(idx, addr);
    Ok(idx)
}

/// `System.freeFunction`: forget a function handle. The owning library stays
/// loaded until `freeLibrary`.
pub fn free_function(func: i32, _debug: bool) -> Result<()> {
    REGISTRY.lock().unwrap().funcs.remove(&func);
    Ok(())
}

/// `System.freeLibrary`: close the shared object. The C runtime libraries are
/// pinned (see [`ensure_runtime_solibs`]), so closing a library never unloads
/// them.
pub fn free_library(lib: i32, _debug: bool) -> Result<()> {
    let handle = REGISTRY.lock().unwrap().libs.remove(&lib);
    if let Some(h) = handle {
        dl::close(h);
    }
    Ok(())
}

/// Address of the function behind a function handle.
pub fn function_addr(func: i32) -> Result<usize> {
    REGISTRY
        .lock()
        .unwrap()
        .funcs
        .get(&func)
        .copied()
        .ok_or_else(|| "dynload: invalid function handle")
}

/// The runtime's `OpenModelica_ModelicaError` and
/// `OpenModelica_ModelicaVFormatError` slots that a `ModelicaError` in an
/// external library goes through, or zeros if the runtime is not loaded.
pub fn modelica_error_slots() -> (usize, usize) {
    ensure_runtime_solibs();
    let Some(scope) = dl::runtime_scope() else {
        return (0, 0);
    };
    match (
        dlsym_addr(scope, "OpenModelica_ModelicaError"),
        dlsym_addr(scope, "OpenModelica_ModelicaVFormatError"),
    ) {
        (Some(err), Some(verr)) => (err, verr),
        _ => (0, 0),
    }
}

/// Resolve an external "C" function for the wasm-jit simulation host. Ensures the
/// C runtime libraries and the bundled `ffi/` libraries (ModelicaStandardTables,
/// ModelicaExternalC, …) are loaded `RTLD_GLOBAL`, then resolves `name` from the
/// process image (self + globally-loaded libraries, incl. libm). Returns the
/// function address, or `None` if no loaded library provides it.
pub fn external_symbol(name: &str) -> Option<usize> {
    ensure_sim_libs();
    let me = dl::open_self().ok()?;
    dl::sym(me, name)
}

/// Load the C runtime libraries and the bundled `ffi/` libraries `RTLD_GLOBAL`:
/// a platform library of a model resolves `ModelicaError` and its friends there.
pub fn ensure_sim_libs() {
    ensure_runtime_solibs();
    ensure_ffi_solibs();
    ensure_sim_error_interception();
}

/// The platform shared libraries a model's `Library` annotations name, which the C
/// target would have linked into the simulation executable. Loaded once per path (a
/// model may be resimulated), into the global scope so they resolve against the C
/// runtime's `ModelicaError` and each other. Returns why any that would not load did
/// not, alongside the handles, in the declared order.
///
/// One of them may leave a symbol a later one defines undefined, which the C target's
/// single link resolves but a loader binding one library at a time does not, so retry
/// the ones that would not load until a pass loads nothing new.
pub fn load_external_libraries(paths: &[String]) -> (Vec<usize>, Vec<String>) {
    load_external_libraries_mode(paths, false)
}

/// As [`load_external_libraries`], but binding immediately: for a library built
/// here, whose dependencies are all loaded, a symbol the lazy binder later fails on
/// takes the process down where this reports it.
pub fn load_external_libraries_bound(paths: &[String]) -> (Vec<usize>, Vec<String>) {
    load_external_libraries_mode(paths, true)
}

fn load_external_libraries_mode(paths: &[String], bind_now: bool) -> (Vec<usize>, Vec<String>) {
    static LOADED: LazyLock<Mutex<HashMap<String, usize>>> = LazyLock::new(|| Mutex::new(HashMap::new()));
    ensure_sim_libs();
    let mut loaded = LOADED.lock().unwrap();
    let mut handles: Vec<Option<usize>> = paths.iter().map(|p| loaded.get(p).copied()).collect();
    let mut errors: Vec<String> = vec![String::new(); paths.len()];
    loop {
        let mut progress = false;
        for (i, path) in paths.iter().enumerate() {
            if handles[i].is_some() {
                continue;
            }
            let opened = match bind_now {
                true => dl::open_global_bound(path),
                false => dl::open_global_deferred(path),
            };
            match opened {
                Ok(h) => {
                    loaded.insert(path.clone(), h);
                    handles[i] = Some(h);
                    progress = true;
                }
                Err(e) => errors[i] = e,
            }
        }
        if !progress {
            break;
        }
    }
    let errors = paths
        .iter()
        .zip(&handles)
        .zip(errors)
        .filter(|((_, h), _)| h.is_none())
        .map(|((path, _), e)| format!("`{path}` could not be loaded: {e}"))
        .collect();
    (handles.into_iter().flatten().collect(), errors)
}

/// Resolve against `handles` — the model's own libraries, which shadow a same-named
/// symbol elsewhere — then against the process image.
pub fn external_symbol_in(handles: &[usize], name: &str) -> Option<usize> {
    symbol_in(handles, name).or_else(|| external_symbol(name))
}

/// Resolve against `handles` alone: for [`usertab`] the process image holds a
/// fallback, so only the model's own definition is an answer.
pub fn symbol_in(handles: &[usize], name: &str) -> Option<usize> {
    handles.iter().find_map(|&h| dl::sym(h, name))
}

/// C's `RHSFinalFlag` (`dassl.c`). External C source declares it `extern` and
/// reads it, so it has to be a real exported symbol of the compiler image.
#[unsafe(no_mangle)]
pub static mut RHSFinalFlag: libc::c_int = 0;

/// A library the linker could only build with a definition of its own (see
/// `ExtArchives::link_attempt`) reads a different `int` from the one above, so
/// every copy is kept in step.
static RHS_FINAL_COPIES: Mutex<Vec<usize>> = Mutex::new(Vec::new());

/// Record the `RHSFinalFlag` each of `handles` exports, if it is not ours.
pub fn register_rhs_final_flag(handles: &[usize]) {
    let mine = (&raw const RHSFinalFlag) as usize;
    let mut copies = RHS_FINAL_COPIES.lock().unwrap();
    copies.clear();
    for &h in handles {
        if let Some(addr) = dl::sym(h, "RHSFinalFlag")
            && addr != mine
            && !copies.contains(&addr)
        {
            copies.push(addr);
        }
    }
}

/// Set [`RHSFinalFlag`] and every copy [`register_rhs_final_flag`] found.
pub fn set_rhs_final_flag(value: bool) {
    let v = value as libc::c_int;
    unsafe { RHSFinalFlag = v };
    for &addr in RHS_FINAL_COPIES.lock().unwrap().iter() {
        unsafe { *(addr as *mut libc::c_int) = v };
    }
}

static USERTAB: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

type UsertabFn = unsafe extern "C-unwind" fn(
    *mut libc::c_char,
    libc::c_int,
    *mut libc::c_int,
    *mut libc::c_int,
    *mut *mut f64,
) -> libc::c_int;

pub fn set_usertab(addr: Option<usize>) {
    USERTAB.store(addr.unwrap_or(0), std::sync::atomic::Ordering::Relaxed);
}

/// `usertab`, for a `tableOnFile` table with no `fileName`. Preempts the weak dummy
/// `libModelicaStandardTables` carries: the compiler image comes first in the scope.
#[unsafe(no_mangle)]
pub unsafe extern "C-unwind" fn usertab(
    table_name: *mut libc::c_char,
    nipo: libc::c_int,
    dim: *mut libc::c_int,
    col_wise: *mut libc::c_int,
    table: *mut *mut f64,
) -> libc::c_int {
    let hook = USERTAB.load(std::sync::atomic::Ordering::Relaxed);
    if hook != 0 {
        let f: UsertabFn = unsafe { std::mem::transmute(hook) };
        return unsafe { f(table_name, nipo, dim, col_wise, table) };
    }
    // The runtime's own, so the installed interception reports and throws.
    if let Some(addr) = dl::open_self().ok().and_then(|me| dl::sym(me, "ModelicaError")) {
        let err: unsafe extern "C-unwind" fn(*const libc::c_char) = unsafe { std::mem::transmute(addr) };
        unsafe { err(c"Function \"usertab\" is not implemented\n".as_ptr()) };
    }
    1
}

/// Install the panic-mode `ModelicaError`/`omc_assert` interception for the
/// simulation host, once. A `ModelicaError` from an external library (e.g. a
/// missing table file) then records its message in the compiler Error buffer and raises a Rust panic
/// (`omrs_runtime_abort`), which the libffi call site catches
/// (`ErrorExt::catch_runtime_error`) — instead of longjmp-ing into an unset jump
/// buffer and crashing. The runtime's `OpenModelica_Modelica*`/`omc_assert`
/// slots resolve through the global scope (`ensure_runtime_solibs` loaded the
/// runtime `RTLD_GLOBAL`).
fn ensure_sim_error_interception() {
    use std::sync::Once;
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        openmodelica_error::ErrorExt::install_runtime_panic_hook();
        let Ok(me) = dl::open_self() else { return };
        let err_slot = dlsym_addr(me, "OpenModelica_ModelicaError");
        let verr_slot = dlsym_addr(me, "OpenModelica_ModelicaVFormatError");
        if let (Some(err_slot), Some(verr_slot)) = (err_slot, verr_slot) {
            unsafe { omrs_install_modelica_error_panic(err_slot as *mut c_void, verr_slot as *mut c_void) };
        }
        if let Some(assert_slot) = dlsym_addr(me, "omc_assert") {
            unsafe { omrs_install_omc_assert_panic(assert_slot as *mut c_void) };
        }
    });
}

/// Route an external function's `ModelicaMessage`/`ModelicaWarning` to `msg_hook`
/// / `warn_hook` — the runtime sends them to `OMC_LOG_STDOUT`, a stream the
/// compiler process never enables, so `Streams.print` output would vanish. A
/// message the hook declines still reaches the original.
pub fn install_modelica_message_interception(msg_hook: ModelicaMessageHook, warn_hook: ModelicaMessageHook) {
    use std::sync::Once;
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        ensure_runtime_solibs();
        let Ok(me) = dl::open_self() else { return };
        let msg_slot = dlsym_addr(me, "OpenModelica_ModelicaVFormatMessage");
        let warn_slot = dlsym_addr(me, "OpenModelica_ModelicaVFormatWarning");
        if msg_slot.is_some() || warn_slot.is_some() {
            unsafe {
                omrs_install_modelica_message(
                    msg_slot.unwrap_or(0) as *mut c_void,
                    warn_slot.unwrap_or(0) as *mut c_void,
                    msg_hook,
                    warn_hook,
                )
            };
        }
    });
}

/// Preload the bundled `ffi/` shared objects (`libModelicaStandardTables.so` and
/// friends) `RTLD_GLOBAL`, once, so their symbols (`ModelicaStandardTables_*`,
/// `ModelicaIO_*`, …) resolve via `dlopen(NULL)`. Loaded leaf-first so each
/// library's `DT_NEEDED`/undefined refs resolve against the previous ones and the
/// already-`RTLD_GLOBAL` C runtime (which provides `ModelicaError` etc.). Called
/// after [`ensure_runtime_solibs`]. Missing libs are not an error.
fn ensure_ffi_solibs() {
    use std::sync::Once;
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        let Ok(install_dir) = crate::Settings::getInstallationDirectoryPath() else {
            return;
        };
        let ffi = format!("{install_dir}/lib/{}/omc/ffi", crate::Autoconf::triple);
        for lib in [
            "libModelicaMatIO.so",
            "libModelicaIO.so",
            "libModelicaExternalC.so",
            "libModelicaStandardTables.so",
        ] {
            dl::open_global(&format!("{ffi}/{lib}"));
        }
    });
}

#[cfg(all(test, target_os = "linux"))]
mod tests {
    /// Like a C compiler makes them by default, with no SONAME and no run path.
    #[test]
    fn library_that_needs_its_neighbor() {
        let dir = std::env::temp_dir().join(format!("omc-dynload-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let build = |name: &str, code: &str, libs: &[&str]| {
            std::fs::write(dir.join(format!("{name}.c")), code).unwrap();
            let status = std::process::Command::new("cc")
                .current_dir(&dir)
                .args(["-shared", "-fPIC", "-o", &format!("lib{name}.so"), &format!("{name}.c")])
                .args(libs)
                .status();
            assert!(status.unwrap().success());
        };
        build("inner", "int inner(void) { return 41; }", &[]);
        build(
            "outer",
            "int inner(void); int outer(void) { return inner() + 1; }",
            &["-L.", "-linner"],
        );
        let path = dir.join("libouter.so");
        let (handles, errors) = super::load_external_libraries(&[path.to_string_lossy().into_owned()]);
        std::fs::remove_dir_all(&dir).unwrap();
        assert_eq!(errors, Vec::<String>::new());
        let outer = super::symbol_in(&handles, "outer").unwrap();
        let outer: extern "C" fn() -> i32 = unsafe { std::mem::transmute(outer) };
        assert_eq!(outer(), 42);
    }
}
