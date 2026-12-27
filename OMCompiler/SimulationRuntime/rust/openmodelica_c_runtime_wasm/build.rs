//! Compiles SimulationRuntime/c to wasm32 and links it with the solver archives
//! and libc to one module, which exports every symbol, its memory, table and
//! stack pointer, for the model and its libraries to link against.

use std::path::{Path, PathBuf};

mod wasm_build;

/// The parts of SimulationRuntime/c in the module: every C file of these, and of
/// `optimization`.
const RUNTIME_DIRS: &[&str] = &[
    "dataReconciliation",
    "gc",
    "linearization",
    "math-support",
    "simulation",
    "util",
];
/// For native FMUs.
const NOT_IN_WASM: &[&str] = &["omc_fmu_win32_compat.c", "omc_mingw_compat.c"];

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=src");
    println!("cargo:rerun-if-changed=include");
    println!("cargo:rerun-if-changed=wasm_build.rs");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("wasi") {
        return;
    }
    let runtime = wasm_build::runtime_c_dir();
    let third_party = runtime.join("../../3rdParty");

    // First, as their definitions win over those of libc.
    let mut host = cc::Build::new();
    wasm_build::c_flags(&mut host);
    host.include("include")
        .file("src/host_libm.c")
        .file("src/host_wasi.c")
        .link_lib_modifier("+whole-archive")
        .compile("omc_host");
    link_arg("--allow-multiple-definition");

    compile_runtime(&runtime, &third_party);
    wasm_build::link_solver_archives();
    link_libc();
    for arg in [
        "--export-dynamic",
        "--growable-table",
        "--export-table",
        "--export=__stack_pointer",
        "--export=__wasm_call_ctors",
        // As a native main thread has.
        "-zstack-size=8388608",
    ] {
        link_arg(arg);
    }
}

fn link_arg(arg: &str) {
    println!("cargo:rustc-cdylib-link-arg={arg}");
}

fn c_files(dir: &Path, files: &mut Vec<PathBuf>) {
    println!("cargo:rerun-if-changed={}", dir.display());
    for path in wasm_build::entries(dir) {
        if path.is_dir() {
            c_files(&path, files);
        } else if path.extension().is_some_and(|e| e == "c") {
            files.push(path);
        }
    }
}

fn compile_runtime(runtime: &Path, third_party: &Path) {
    let result_headers = runtime.join("../rust/openmodelica_result_capi/include");
    wasm_build::watch_headers(runtime);
    wasm_build::watch_headers(&result_headers);
    let mut files = Vec::new();
    for dir in RUNTIME_DIRS {
        c_files(&runtime.join(dir), &mut files);
    }
    files.retain(|f| !NOT_IN_WASM.iter().any(|n| f.ends_with(n)));
    files.push(wasm_build::lapack_dense(third_party));
    files.sort();

    let mut b = wasm_build::runtime_build(runtime, third_party);
    b.include(runtime.join("optimization"))
        .include(&result_headers)
        .define("NO_INTERACTIVE_DEPENDENCY", None)
        .define("NO_PIPE", None)
        .define("OMC_HAVE_IPOPT", None)
        .define("OMC_HAVE_PRIMME", None)
        .define("_WASI_EMULATED_SIGNAL", None)
        .define("_WASI_EMULATED_MMAN", None)
        .define("_WASI_EMULATED_PROCESS_CLOCKS", None)
        .define("_WASI_EMULATED_GETPID", None)
        .flag("-include")
        .flag("include/host_wasi.h");
    let mut optimization = Vec::new();
    c_files(&runtime.join("optimization"), &mut optimization);
    b.clone()
        .files(&optimization)
        .flag("-Xclang")
        .flag("-mlong-double-64")
        .flag("-include")
        .flag("include/long_double_64.h")
        .compile("SimulationRuntimeCOptimization");
    b.files(&files)
        // The model uses more of it than the runtime itself.
        .link_lib_modifier("+whole-archive")
        .compile("SimulationRuntimeC");

    wasm_build::compile_cminpack(wasm_build::solver_build(), third_party);
    let ryu = third_party.join("ryu/ryu");
    println!("cargo:rerun-if-changed={}", ryu.display());
    wasm_build::solver_build()
        .include(third_party.join("ryu"))
        .file(ryu.join("d2s.c"))
        .file(ryu.join("om_format.c"))
        .compile("ryu");
    let daskr = third_party.join("Cdaskr/solver");
    println!("cargo:rerun-if-changed={}", daskr.display());
    wasm_build::solver_build()
        .file(daskr.join("ddaskr.c"))
        .file(daskr.join("dlinpk.c"))
        .compile("cdaskr");
    wasm_build::solver_build()
        .file(daskr.join("daux.c"))
        // See src/host_wasi.c.
        .define("_daskr_str_copy", "omc_daskr_str_copy")
        .compile("cdaskr_aux");
}

fn link_libc() {
    let lib = wasm_build::sysroot_lib_dir();
    println!("cargo:rustc-link-search=native={}", lib.display());
    // All of libc, for the model and the libraries that it loads: they link
    // against the `libc.so` of the same sysroot. Its symbols are hidden in
    // `libc.a`, so `--export-dynamic` leaves them out.
    let so = lib.join("libc.so");
    println!("cargo:rerun-if-changed={}", so.display());
    let bytes = std::fs::read(&so).unwrap_or_else(|e| panic!("{}: {e}", so.display()));
    for name in wasm_export_names(&bytes) {
        link_arg(&format!("--export-if-defined={name}"));
    }
    for l in ["signal", "mman", "process-clocks", "getpid"] {
        println!("cargo:rustc-link-lib=static=wasi-emulated-{l}");
    }
    println!("cargo:rustc-link-lib=static=dl");
    println!("cargo:rustc-link-lib=static:+whole-archive=c");
    // What all of libc needs beyond Rust's builtins (`long double`).
    println!("cargo:rustc-link-lib=static=clang_rt.builtins-wasm32");
    println!("cargo:rustc-link-lib=static=setjmp");
}

fn leb(b: &[u8], p: &mut usize) -> usize {
    let (mut v, mut shift) = (0, 0);
    loop {
        let byte = b[*p];
        *p += 1;
        v |= ((byte & 0x7f) as usize) << shift;
        if byte & 0x80 == 0 {
            return v;
        }
        shift += 7;
    }
}

/// The names a wasm module exports.
fn wasm_export_names(b: &[u8]) -> Vec<String> {
    let mut names = Vec::new();
    let mut p = 8;
    while p < b.len() {
        let id = b[p];
        p += 1;
        let size = leb(b, &mut p);
        let end = p + size;
        if id == 7 {
            let mut q = p;
            for _ in 0..leb(b, &mut q) {
                let len = leb(b, &mut q);
                names.push(String::from_utf8_lossy(&b[q..q + len]).into_owned());
                q += len + 1;
                leb(b, &mut q);
            }
        }
        p = end;
    }
    names
}
