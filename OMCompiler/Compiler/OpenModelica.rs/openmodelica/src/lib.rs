use std::ffi::CString;
use std::io::Write;
use std::os::raw::{c_char, c_int};

/// Default worker-thread stack size: 64 MiB - use env. var to change it.
///
/// mmtorust lowers only *self* tail calls (its `#[tailcall]` pass) and the
/// frames are large, so deep recursion over big inputs such as the compiler
/// sources overflows the default 8 MiB main stack and Rust aborts (no
/// recovery). The frontend's own recursion guards assume the
/// same headroom: `Inst` gives up at a depth of 256, which needs ~16 MiB here.
/// The reservation is virtual address space only — Linux commits stack pages
/// lazily — so the cost of the headroom is nil.
const DEFAULT_STACK_SIZE: usize = 64 * 1024 * 1024;

/// A C `main`: an entry point of libOpenModelicaCompiler.so, or the `main` of a
/// GUI client.
pub type Entry = unsafe extern "C" fn(c_int, *const *const c_char) -> c_int;

/// The stack of a thread that runs omc.
pub fn stack_size() -> usize {
    std::env::var("OPENMODELICA_STACK_SIZE_KB")
        .ok()
        .and_then(|s| s.parse::<usize>().ok())
        .map(|kb| kb * 1024)
        .unwrap_or(DEFAULT_STACK_SIZE)
}

/// Runs `entry` with this process's arguments on a thread with a large stack
/// and exits with its status.
pub fn launch(entry: Entry) -> std::process::ExitCode {
    let cargs: Vec<CString> = std::env::args().map(|a| CString::new(a).unwrap_or_default()).collect();
    let ptrs: Vec<*const c_char> = cargs.iter().map(|c| c.as_ptr()).collect();
    // SAFETY: `ptrs` holds `ptrs.len()` valid NUL-terminated C strings, kept
    // alive by `cargs` until the process exits.
    let code = unsafe { launch_with(entry, ptrs.len() as c_int, ptrs.as_ptr()) };
    std::process::ExitCode::from(code as u8)
}

/// Runs `entry(argc, argv)` on a thread with a large stack and exits with its
/// status.
///
/// # Safety
/// `argv` must hold `argc` valid C strings that live until the process exits.
pub unsafe fn launch_with(entry: Entry, argc: c_int, argv: *const *const c_char) -> c_int {
    let argv_addr = argv as usize;
    match std::thread::Builder::new()
        .name("omc-main".to_owned())
        .stack_size(stack_size())
        .spawn(move || {
            // SAFETY: the caller's contract.
            let code = unsafe { entry(argc, argv_addr as *const *const c_char) };
            // Exit from inside the worker, skipping thread-local destructors:
            // those of C runtime libraries dlopened on this thread can run
            // against state the runtime has already torn down. Flush
            // explicitly: `process::exit` skips
            // Rust's stdout flush-on-main-return.
            let _ = std::io::stdout().flush();
            let _ = std::io::stderr().flush();
            std::process::exit(code);
        }) {
        Ok(handle) => {
            // Only reached if the worker panicked before its process::exit
            // (the default panic hook has already printed the message).
            let _ = handle.join();
            1
        }
        // Could not reserve the requested stack (e.g. tight ulimit -v).
        // Run on the main thread rather than failing outright.
        // SAFETY: the caller's contract.
        Err(_) => unsafe { entry(argc, argv) },
    }
}
