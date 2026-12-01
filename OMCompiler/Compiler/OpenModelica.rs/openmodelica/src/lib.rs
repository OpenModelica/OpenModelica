use std::ffi::CString;
use std::io::Write;
use std::os::raw::{c_char, c_int};

/// Default worker-thread stack size: 64 MiB - use env. var to change it.
///
/// MMC's generated C code eliminates tail calls and uses small stack frames,
/// so the C omc fits deep traversals into the default 8 MiB main stack. The
/// Rust port only lowers *self* tail calls (mmtorust's `#[tailcall]` pass)
/// and its frames are larger, so workloads like `DumpGraphviz.dump` over the
/// whole compiler sources overflow 8 MiB and Rust aborts (no recovery, unlike
/// MMC's SEGV-handler unwind). The frontend's own recursion guards assume the
/// same headroom: `Inst` gives up at a depth of 256, which needs ~16 MiB here.
/// The reservation is virtual address space only — Linux commits stack pages
/// lazily — so the cost of the headroom is nil.
const DEFAULT_STACK_SIZE: usize = 64 * 1024 * 1024;

/// A C entry point of libOpenModelicaCompiler.so that takes this process's
/// `argc`/`argv`.
pub type Entry = unsafe extern "C" fn(c_int, *const *const c_char) -> c_int;

fn run(entry: Entry) -> i32 {
    // Re-marshal this process's argv into NUL-terminated C strings for the
    // shared library's C entry point (which skips argv[0] itself).
    let cargs: Vec<CString> = std::env::args().map(|a| CString::new(a).unwrap_or_default()).collect();
    let ptrs: Vec<*const c_char> = cargs.iter().map(|c| c.as_ptr()).collect();
    // SAFETY: `ptrs` holds `ptrs.len()` valid NUL-terminated C strings, kept
    // alive by `cargs` for the duration of the call.
    unsafe { entry(ptrs.len() as c_int, ptrs.as_ptr()) }
}

/// The stack of a thread that runs omc.
pub fn stack_size() -> usize {
    std::env::var("OPENMODELICA_STACK_SIZE_KB")
        .ok()
        .and_then(|s| s.parse::<usize>().ok())
        .map(|kb| kb * 1024)
        .unwrap_or(DEFAULT_STACK_SIZE)
}

/// Runs `entry` on a thread with a large stack and exits with its status.
pub fn launch(entry: Entry) -> std::process::ExitCode {
    match std::thread::Builder::new()
        .name("omc-main".to_owned())
        .stack_size(stack_size())
        .spawn(move || {
            let code = run(entry);
            // Exit from inside the worker, skipping thread-local destructors:
            // the `-d=gen` dynamic-load pipeline initialises the dlopened MMC
            // runtime's GC and thread keys on this thread, and letting the
            // thread wind down normally runs those keys' destructors against
            // state the runtime has already torn down (observed as a SIGSEGV
            // at exit after any Print-buffer use in a gen'd function). The C
            // omc never destroys its main thread before exit either, so this
            // matches its lifecycle. Flush explicitly: `process::exit` skips
            // Rust's stdout flush-on-main-return.
            let _ = std::io::stdout().flush();
            let _ = std::io::stderr().flush();
            std::process::exit(code);
        }) {
        Ok(handle) => {
            // Only reached if the worker panicked before its process::exit
            // (the default panic hook has already printed the message).
            let _ = handle.join();
            std::process::ExitCode::FAILURE
        }
        // Could not reserve the requested stack (e.g. tight ulimit -v).
        // Run on the main thread rather than failing outright.
        Err(_) => std::process::ExitCode::from(run(entry) as u8),
    }
}
