//! Compiles the C files of a native FMU's runtime to wasm32 and links them with
//! the solver archives, beside `libc.so`.

use std::path::{Path, PathBuf};

#[path = "../openmodelica_c_runtime_wasm/wasm_build.rs"]
mod wasm_build;

/// The lists of `cmake/source_code_fmu_config.cmake` that libSimulationRuntimeFMI
/// is built from.
const FILE_LISTS: &[&str] = &[
    "SOURCE_FMU_RUNTIME_C_FILES_LIST",
    "SOURCE_FMU_SIMRT_C_FILES_LIST",
    "SOURCE_FMU_LS_FILES_LIST",
    "SOURCE_FMU_NLS_FILES_LIST",
    "SOURCE_FMU_MIXED_FILES_LIST",
];
/// The ones that depend on what the FMU has.
const INTERFACE_LISTS: &[&str] = &[
    "SOURCE_FMU_SUNDIALS_FILES_LIST",
    "SOURCE_FMU_CVODE_RUNTIME_FILES_LIST",
    "SOURCE_FMU_IDA_RUNTIME_FILES_LIST",
    "SOURCE_FMU_DAE_MODE_RUNTIME_FILES_LIST",
];
/// For external functions of the model. utility.c has `OpenModelica_regex` only
/// without `OMC_MINIMAL_RUNTIME`.
const EXTERNAL: &[&str] = &[
    "util/OldModelicaTables.c",
    "util/read_csv.c",
    "util/read_matlab4.c",
    "util/tinymt64.c",
    "util/utility.c",
    "util/write_matlab4.c",
];

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=src");
    println!("cargo:rerun-if-changed=../openmodelica_c_runtime_wasm/wasm_build.rs");
    println!("cargo:rerun-if-changed=../openmodelica_c_runtime_wasm/include");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("wasi") {
        return;
    }
    let runtime = wasm_build::runtime_c_dir();
    let third_party = runtime.join("../../3rdParty");
    let interface = runtime.join("../fmi/export/openmodelica");
    let lists = runtime.join("cmake/source_code_fmu_config.cmake");
    println!("cargo:rerun-if-changed={}", lists.display());
    println!("cargo:rerun-if-changed={}", interface.display());
    let cmake = std::fs::read_to_string(&lists).unwrap_or_else(|e| panic!("{}: {e}", lists.display()));
    let files = |names: &[&str]| {
        let listed = names.iter().flat_map(|n| cmake_list(&cmake, n));
        listed.map(|f| runtime.join(f)).collect::<Vec<_>>()
    };

    let mut b = wasm_build::runtime_build(&runtime, &third_party);
    b.flag("-fPIC")
        .define("OMC_FMI_RUNTIME", "1")
        .define("WITH_SUITESPARSE", None)
        .link_lib_modifier("+whole-archive");
    let external: Vec<PathBuf> = EXTERNAL.iter().map(|f| runtime.join(f)).collect();
    b.clone()
        .files(&external)
        .file("src/simulation.c")
        .compile("SimulationRuntimeFMIExternal");
    b.define("OMC_MINIMAL_RUNTIME", "1");
    let mut common = files(FILE_LISTS);
    common.retain(|f| !external.contains(f));
    let mut api = files(INTERFACE_LISTS);
    api.extend(["fmu_model_interface.c", "fmu3_model_interface.c"].map(|f| interface.join(f)));
    api.push("src/access.c".into());
    for f in common.iter().chain(&external).chain(&api) {
        println!("cargo:rerun-if-changed={}", f.display());
    }
    for dir in ["", "gc", "util", "simulation", "simulation/solver"] {
        wasm_build::watch_headers(&runtime.join(dir));
    }
    b.clone()
        .files(&api)
        .include(&interface)
        .include(runtime.join("../fmi/export/fmi"))
        .define("OMC_FMI_CO_SIMULATION", "1")
        .define("OMC_FMI_DAE_MODE", "1")
        .define("OMC_FMI_HAVE_IDA", "1")
        .define("OMC_FMU_RUNTIME_MODULE", None)
        .define("FMI3_OVERRIDE_FUNCTION_PREFIX", None)
        .compile("SimulationRuntimeFMIInterface");
    b.files(&common).compile("SimulationRuntimeFMI");
    wasm_build::runtime_build(&runtime, &third_party)
        .flag("-fPIC")
        .file(wasm_build::lapack_dense(&third_party))
        .compile("sunlinsollapackdense");
    let mut solvers = wasm_build::solver_build();
    solvers.flag("-fPIC");
    wasm_build::compile_cminpack(solvers, &third_party);
    // Not `libsetjmp.so`: the component has no copy of it.
    let setjmp = wasm_build::sysroot_lib_dir().join("libsetjmp.a");
    println!("cargo:rustc-cdylib-link-arg={}", setjmp.display());
    wasm_build::link_solver_archives();
}

/// The items of `set(<name> ...)`.
fn cmake_list(cmake: &str, name: &str) -> Vec<String> {
    let start = cmake
        .find(&format!("set({name} "))
        .unwrap_or_else(|| panic!("no list {name}"));
    let mut items = Vec::new();
    for line in cmake[start..].lines().map(|l| l.split('#').next().unwrap_or_default()) {
        let (line, last) = match line.trim_start_matches("set(").split_once(')') {
            Some((l, _)) => (l, true),
            None => (line, false),
        };
        items.extend(line.split_whitespace().map(|i| i.trim_matches('"').to_string()));
        if last {
            break;
        }
    }
    items.retain(|i| Path::new(i).extension().is_some_and(|e| e == "c"));
    assert!(!items.is_empty(), "{name} has no C files");
    items
}
