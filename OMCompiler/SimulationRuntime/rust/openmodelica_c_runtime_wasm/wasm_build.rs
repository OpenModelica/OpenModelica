//! What the build scripts of the wasm32-wasip1 runtimes share: this crate and
//! `openmodelica_fmu_runtime_wasm`.

use std::path::{Path, PathBuf};

/// SimulationRuntime/c, from `OMC_SIMRT_INCLUDE_DIRS` (CMake sets it).
pub fn runtime_c_dir() -> PathBuf {
    println!("cargo:rerun-if-env-changed=OMC_SIMRT_INCLUDE_DIRS");
    std::env::var("OMC_SIMRT_INCLUDE_DIRS")
        .expect("OMC_SIMRT_INCLUDE_DIRS (CMake sets it)")
        .split(';')
        .map(PathBuf::from)
        .find(|d| d.join("util/omc_error.c").exists())
        .expect("OMC_SIMRT_INCLUDE_DIRS has no SimulationRuntime/c")
}

pub fn entries(dir: &Path) -> impl Iterator<Item = PathBuf> {
    let entries = std::fs::read_dir(dir).unwrap_or_else(|e| panic!("{}: {e}", dir.display()));
    entries.map(|e| e.expect("a directory entry").path())
}

/// Build again when a header directly in `dir` changes.
pub fn watch_headers(dir: &Path) {
    for path in entries(dir).filter(|p| p.extension().is_some_and(|e| e == "h")) {
        println!("cargo:rerun-if-changed={}", path.display());
    }
}

/// `lib/wasm32-wasip1` of the wasi sysroot.
pub fn sysroot_lib_dir() -> PathBuf {
    println!("cargo:rerun-if-env-changed=WASI_SYSROOT");
    PathBuf::from(std::env::var("WASI_SYSROOT").expect("WASI_SYSROOT")).join("lib/wasm32-wasip1")
}

/// setjmp/longjmp over the exception-handling proposal (exnref).
pub fn c_flags(b: &mut cc::Build) {
    b.flag("-fvisibility=default")
        .flag("-mllvm")
        .flag("-wasm-enable-sjlj")
        .flag("-fwasm-exceptions")
        .flag("-mllvm")
        .flag("-wasm-use-legacy-eh=false");
}

/// `hybrj_` of CMinpack and what it calls.
const HYBRJ: &[&str] = &[
    "dogleg", "dpmpar", "enorm", "hybrj", "qform", "qrfac", "r1mpyq", "r1updt",
];

const SOLVER_ARCHIVES: &[&str] = &[
    "sundials_kinsol",
    "sundials_idas",
    "sundials_cvode",
    "sundials_sunlinsolklu",
    "sundials_sunlinsoldense",
    "sundials_sunlinsolspgmr",
    "sundials_sunlinsolspbcgs",
    "sundials_sunlinsolsptfqmr",
    "sundials_sunnonlinsolnewton",
    "sundials_sunnonlinsolfixedpoint",
    "sundials_sunmatrixsparse",
    "sundials_sunmatrixdense",
    "sundials_nvecserial",
    "sundials_core",
    "klu",
    "amd",
    "colamd",
    "btf",
    "suitesparseconfig",
    "lis",
    "primme",
];

/// The solver of `third_party` that the archives, built without LAPACK, lack.
pub fn lapack_dense(third_party: &Path) -> PathBuf {
    let file = third_party.join("sundials/src/sunlinsol/lapackdense/sunlinsol_lapackdense.c");
    println!("cargo:rerun-if-changed={}", file.display());
    file
}

/// A compiler for files of `runtime`, SimulationRuntime/c, with the headers of
/// the solvers.
pub fn runtime_build(runtime: &Path, third_party: &Path) -> cc::Build {
    let mut b = solver_build();
    // First: its omc_config.h and IpStdCInterface.h are the wasm ones.
    b.include("../openmodelica_c_runtime_wasm/include").include(runtime);
    for dir in [
        "gc",
        "util",
        "simulation",
        "simulation/results",
        "simulation/solver",
        "simulation/solver/initialization",
    ] {
        b.include(runtime.join(dir));
    }
    b.include(solvers_dir().join("include"));
    for dir in [
        "sundials/include",
        "sundials/src/sundials",
        "SuiteSparse/SuiteSparse_config",
        "SuiteSparse/KLU/Include",
        "SuiteSparse/AMD/Include",
        "SuiteSparse/COLAMD/Include",
        "SuiteSparse/BTF/Include",
        "CMinpack",
        "lis-1.4.12/include",
        "primme-3.2.3/include",
        "ryu/ryu",
    ] {
        b.include(third_party.join(dir));
    }
    b.define("OM_HAVE_PTHREADS", None)
        .define("SUNDIALS_STATIC_DEFINE", None)
        .define("_XOPEN_SOURCE", "700")
        .flag("-fwrapv");
    b
}

/// A compiler for the files of a solver.
pub fn solver_build() -> cc::Build {
    let mut b = cc::Build::new();
    c_flags(&mut b);
    b.warnings(false);
    b
}

pub fn compile_cminpack(mut b: cc::Build, third_party: &Path) {
    let dir = third_party.join("CMinpack");
    println!("cargo:rerun-if-changed={}", dir.display());
    b.files(HYBRJ.iter().map(|f| dir.join(format!("{f}_.c"))))
        .define("CMINPACK_NO_DLL", None)
        .compile("cminpack");
}

/// The solver archives and their headers, from CMake.
pub fn solvers_dir() -> PathBuf {
    println!("cargo:rerun-if-env-changed=OMC_SUNDIALS_WASM_DIR");
    PathBuf::from(std::env::var("OMC_SUNDIALS_WASM_DIR").expect("OMC_SUNDIALS_WASM_DIR (CMake sets it)"))
}

/// Link the solvers in this order: each may only depend on later ones.
pub fn link_solver_archives() {
    let lib = solvers_dir().join("lib");
    println!("cargo:rustc-link-search=native={}", lib.display());
    for l in SOLVER_ARCHIVES {
        let archive = lib.join(format!("lib{l}.a"));
        assert!(archive.exists(), "{} is missing", archive.display());
        println!("cargo:rustc-link-lib=static={l}");
        println!("cargo:rerun-if-changed={}", archive.display());
    }
}
