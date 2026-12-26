//! Compiles `src/shim.c`, and derives the ABI layout checks
//! (`tests/abi_layout.rs`) from `src/abi.rs`.
//!
//! Every `#[repr(C)] pub struct` in the mirror becomes a `sizeof` check plus one
//! `offsetof` per field, and every `FLAG_*` constant an index check, each paired
//! with the same expression in C. Generating them keeps the check list from
//! drifting away from the mirror it is checking.

use std::fmt::Write as _;
use std::path::PathBuf;

#[path = "abi_pad.rs"]
mod abi_pad;

/// libOpenModelicaRuntimeC, which owns the state this runtime shares with the
/// generated code. Only an ELF `.so` may leave those to bind from the executable
/// at load, so `--no-undefined` holds it to what a DLL and a dylib require.
fn link_runtime_c() {
    println!("cargo:rerun-if-env-changed=OMC_RUNTIME_C_DIR");
    println!("cargo:rerun-if-env-changed=OMC_RUNTIME_C_LINK");
    println!("cargo:rerun-if-env-changed=OMC_RUNTIME_C_DEF");
    // MSVC links the static archive *into* SimulationRuntimeC.dll, so absorb it
    // the same way. CMake names its dependencies, which an archive lacks.
    if let Ok(libs) = std::env::var("OMC_RUNTIME_C_LINK") {
        for lib in libs.split('|').filter(|s| !s.is_empty()) {
            println!("cargo:rustc-cdylib-link-arg={lib}");
        }
        // Absorbing it leaves its symbols unexported, and --simCodeTarget=C+Rust
        // links this cdylib rather than SimulationRuntimeC.dll. reexport_def.cmake
        // derives /EXPORT: switches from the archive; not a .def, because rustc
        // writes the cdylib's own .def and ours would replace it. They are passed
        // one by one: link.exe does not expand an @file inside rustc's own @file.
        if let Ok(rsp) = std::env::var("OMC_RUNTIME_C_DEF") {
            println!("cargo:rerun-if-changed={rsp}");
            let switches = std::fs::read_to_string(&rsp).unwrap_or_else(|e| panic!("cannot read {rsp}: {e}"));
            for switch in switches.lines().map(str::trim).filter(|s| !s.is_empty()) {
                println!("cargo:rustc-cdylib-link-arg={switch}");
            }
        }
        return;
    }
    let Ok(dir) = std::env::var("OMC_RUNTIME_C_DIR") else {
        return;
    };
    if std::env::var("CARGO_CFG_TARGET_ARCH").as_deref() == Ok("wasm32") {
        return;
    }
    println!("cargo:rustc-link-search=native={dir}");
    println!("cargo:rustc-link-lib=dylib=OpenModelicaRuntimeC");
    match std::env::var("CARGO_CFG_TARGET_OS").as_deref() {
        Ok("windows") => {}
        // It is installed beside the dylib, which links it as @rpath/.
        Ok("macos" | "ios") => println!("cargo:rustc-cdylib-link-arg=-Wl,-rpath,@loader_path"),
        Ok("linux" | "freebsd") => {
            println!("cargo:rustc-cdylib-link-arg=-Wl,--no-undefined");
            // For the LAPACK of the installation, which is opened by name.
            println!("cargo:rustc-cdylib-link-arg=-Wl,-rpath,$ORIGIN");
        }
        _ => println!("cargo:rustc-cdylib-link-arg=-Wl,--no-undefined"),
    }
}

/// ld64 defaults a dylib's install name to its output path in the cargo target
/// directory, which every simulation linking it would then load from.
/// setjmp/longjmp over the exception-handling proposal (exnref).
fn wasm_c_flags(b: &mut cc::Build) {
    if wasm_side_module() {
        b.flag("-fPIC");
    }
    b.flag("-fvisibility=default")
        .flag("-mllvm")
        .flag("-wasm-enable-sjlj")
        .flag("-fwasm-exceptions")
        .flag("-mllvm")
        .flag("-wasm-use-legacy-eh=false");
}

/// The FMU component links this crate as a side module beside the model and
/// `libc.so`, not as the runtime module.
fn wasm_side_module() -> bool {
    std::env::var_os("CARGO_FEATURE_FMI_WIT").is_some()
}

/// The files of libOpenModelicaRuntimeC that the wasm runtime module needs.
const RUNTIME_C_WASM: &[&str] = &[
    "gc/omc_alloc.c",
    "gc/omc_gc.c",
    "gc/omc_rc.c",
    "util/ModelicaUtilities.c",
    "util/OldModelicaTables.c",
    "util/base_array.c",
    "util/boolean_array.c",
    "util/context.c",
    "util/division.c",
    "util/doubleEndedList.c",
    "util/generic_array.c",
    "util/index_spec.c",
    "util/integer_array.c",
    "util/libcsv.c",
    "util/list.c",
    "util/modelica_string.c",
    "util/modelica_string_lit.c",
    "util/omc_box.c",
    "util/omc_error.c",
    "util/omc_file.c",
    "util/omc_fmu_init.c",
    "util/omc_fmu_paramdeps.c",
    "util/omc_init.c",
    "util/omc_init_bin.c",
    "util/omc_mmap.c",
    "util/omc_msvc.c",
    "util/omc_numbers.c",
    "util/omc_stackoverflow.c",
    "util/omc_str_utils.c",
    "util/omc_string.c",
    "util/rational.c",
    "util/read_csv.c",
    "util/read_matlab4.c",
    "util/real_array.c",
    "util/ringbuffer.c",
    "util/rtclock.c",
    "util/simulation_options.c",
    "util/string_array.c",
    "util/tinymt64.c",
    "util/utility.c",
    "util/varinfo.c",
    "util/write_csv.c",
    "util/write_matlab4.c",
];

/// libc and libm functions the generated code calls that the runtime itself
/// may not: an export pulls them out of the archives.
const LIBC_WASM_EXPORTS: &str = "malloc free calloc realloc memcpy memmove memset memcmp strlen strcmp strncmp strcpy strncpy \
     strcat strdup strchr strstr sprintf snprintf vsnprintf printf fprintf puts fputs fflush sin cos \
     tan asin acos atan atan2 sinh cosh tanh exp log log10 log2 pow sqrt fabs floor ceil fmod round \
     trunc cbrt hypot expm1 log1p erf erfc tgamma lgamma fmin fmax nearbyint rint lround llround \
     asinh acosh atanh exp2 frexp ldexp modf copysign nextafter remainder setvbuf fopen fclose fread \
     fwrite fgets fseek ftell getenv atoi atof strtod strtol abort exit";

/// The wasm runtime module: this crate with libOpenModelicaRuntimeC compiled to
/// wasm32, linked as one module that exports every symbol, its memory, table
/// and stack pointer, for the model and its libraries to link against.
fn build_runtime_c_wasm() {
    println!("cargo:rustc-check-cfg=cfg(omc_host)");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("wasi") {
        return;
    }
    let dirs = std::env::var("OMC_SIMRT_INCLUDE_DIRS").expect("OMC_SIMRT_INCLUDE_DIRS (CMake sets it)");
    let src = dirs
        .split(';')
        .map(PathBuf::from)
        .find(|d| d.join("util/omc_error.c").exists())
        .expect("OMC_SIMRT_INCLUDE_DIRS has no SimulationRuntime/c");
    let mut b = cc::Build::new();
    wasm_c_flags(&mut b);
    b.include(&src)
        .include(src.join("util"))
        .define("OM_HAVE_PTHREADS", None)
        .warnings(false)
        .flag("-Wno-pointer-integer-compare")
        .link_lib_modifier("+whole-archive");
    for f in RUNTIME_C_WASM {
        let path = src.join(f);
        println!("cargo:rerun-if-changed={}", path.display());
        b.file(path);
    }
    b.compile("OpenModelicaRuntimeC");

    println!("cargo:rerun-if-env-changed=WASI_SYSROOT");
    if wasm_side_module() {
        // Not `libsetjmp.so`: the component has no copy of it.
        let sysroot = std::env::var("WASI_SYSROOT").expect("WASI_SYSROOT");
        let lib = PathBuf::from(sysroot).join("lib/wasm32-wasip1");
        println!("cargo:rustc-cdylib-link-arg={}", lib.join("libsetjmp.a").display());
        return;
    }
    if let Ok(sysroot) = std::env::var("WASI_SYSROOT") {
        let lib = PathBuf::from(sysroot).join("lib/wasm32-wasip1");
        println!("cargo:rustc-link-search=native={}", lib.display());
        // All of libc, for the libraries a model loads: they link against the
        // `libc.so` of the same sysroot. Its functions are hidden in `libc.a`, so
        // `--export-dynamic` leaves them out.
        let so = lib.join("libc.so");
        println!("cargo:rerun-if-changed={}", so.display());
        let bytes = std::fs::read(&so).unwrap_or_else(|e| panic!("{}: {e}", so.display()));
        for name in wasm_export_names(&bytes) {
            println!("cargo:rustc-cdylib-link-arg=--export-if-defined={name}");
        }
    }
    // omc's host serves `omc_libm` and `omc_clock`.
    println!("cargo:rustc-cfg=omc_host");
    // Ahead of libc: these definitions win over its own.
    println!("cargo:rerun-if-changed=src/host_libm.c");
    let mut libm = cc::Build::new();
    wasm_c_flags(&mut libm);
    libm.file("src/host_libm.c")
        .link_lib_modifier("+whole-archive")
        .compile("omc_host_libm");
    println!("cargo:rustc-cdylib-link-arg=--allow-multiple-definition");
    println!("cargo:rustc-link-lib=static:+whole-archive=c");
    // What all of libc needs beyond Rust's builtins (`long double`).
    println!("cargo:rustc-link-lib=static=clang_rt.builtins-wasm32");
    println!("cargo:rustc-link-lib=static=setjmp");
    for arg in [
        "--export-dynamic",
        "--growable-table",
        "--export-table",
        "--export=__stack_pointer",
        "--export=__wasm_call_ctors",
        "--export=__wasilibc_cwd",
        // libc's data the wasm builds of the external libraries reach.
        "--export=errno",
        "--export=stdout",
        "--export=stderr",
        "--export=_CLOCK_MONOTONIC",
    ] {
        println!("cargo:rustc-cdylib-link-arg={arg}");
    }
    for f in LIBC_WASM_EXPORTS.split_whitespace() {
        println!("cargo:rustc-cdylib-link-arg=--export={f}");
    }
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

/// The wasm32 SUNDIALS, KLU, LIS and PRIMME archives of the wasm runtime module
/// (`OMC_SUNDIALS_WASM_DIR` from CMake), in link order: each may only depend on
/// later ones.
fn link_sundials_wasm() {
    const LIBS: &[&str] = &[
        "sundials_kinsol",
        "sundials_idas",
        "sundials_cvode",
        "sundials_sunlinsolklu",
        "sundials_sunlinsoldense",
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
    println!("cargo:rerun-if-env-changed=OMC_SUNDIALS_WASM_DIR");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("wasi") {
        return;
    }
    let Ok(dir) = std::env::var("OMC_SUNDIALS_WASM_DIR") else {
        return;
    };
    let lib = PathBuf::from(dir).join("lib");
    println!("cargo:rustc-link-search=native={}", lib.display());
    for l in LIBS {
        let archive = lib.join(format!("lib{l}.a"));
        assert!(archive.exists(), "{} is missing", archive.display());
        println!("cargo:rustc-link-lib=static={l}");
        println!("cargo:rerun-if-changed={}", archive.display());
    }
}

fn macos_install_name() {
    if matches!(std::env::var("CARGO_CFG_TARGET_OS").as_deref(), Ok("macos" | "ios")) {
        println!("cargo:rustc-cdylib-link-arg=-Wl,-install_name,@rpath/libSimulationRuntimeRust.dylib");
    }
}

/// BLAS and LAPACK, which a dylib must resolve where an ELF `.so` leaves them to
/// the executable. macOS ships them in Accelerate, under the same Fortran names.
fn link_blas() {
    if !matches!(std::env::var("CARGO_CFG_TARGET_OS").as_deref(), Ok("macos" | "ios")) {
        return;
    }
    // Cross-compiling the frameworks live in the SDK, and only the compiler has
    // been told where that is (-iframework), not the linker.
    println!("cargo:rerun-if-env-changed=SDKROOT");
    if let Ok(sdk) = std::env::var("SDKROOT") {
        println!("cargo:rustc-cdylib-link-arg=-F{sdk}/System/Library/Frameworks");
    }
    println!("cargo:rustc-cdylib-link-arg=-framework");
    println!("cargo:rustc-cdylib-link-arg=Accelerate");
}

/// The architectures src/shim_export.rs has a tail jump for. There Rust owns
/// the public names of shim.c's variadic entry points and rustc exports them
/// like any other, which is what the version script below is for elsewhere.
fn shim_trampolines() -> bool {
    println!("cargo:rustc-check-cfg=cfg(shim_trampolines)");
    let arch = std::env::var("CARGO_CFG_TARGET_ARCH").unwrap_or_default();
    let ok = matches!(arch.as_str(), "x86_64" | "x86" | "aarch64" | "arm" | "riscv64");
    if ok {
        println!("cargo:rustc-cfg=shim_trampolines");
    }
    ok
}

/// The variadic entry points src/shim.c defines.
const SHIM_ENTRY_POINTS: &[&str] = &[
    "omc_assert_simulation",
    "omc_assert_simulation_withEquationIndexes",
    "omc_assert_warning_simulation",
    "omc_assert_warning_simulation_withEquationIndexes",
    "omc_terminate_simulation",
];

/// A cdylib exports only the symbols Rust itself defines, so without this the
/// generated model does not link. Only for the architectures `shim_trampolines`
/// does not cover: ld before 2.41 rejects this version script beside the one
/// rustc writes for its own exports.
fn export_shim_entry_points() {
    let out = PathBuf::from(std::env::var("OUT_DIR").expect("OUT_DIR"));
    match std::env::var("CARGO_CFG_TARGET_OS").as_deref() {
        // link.exe honours the objects' __declspec(dllexport) alongside its /DEF.
        Ok("windows") => {}
        // The wasm runtime module exports every symbol (`--export-dynamic`).
        Ok("wasi") => {}
        Ok("macos" | "ios") => {
            let path = out.join("shim_exports.txt");
            let names: String = SHIM_ENTRY_POINTS.iter().map(|s| format!("_{s}\n")).collect();
            std::fs::write(&path, names).expect("write the export list");
            println!(
                "cargo:rustc-cdylib-link-arg=-Wl,-exported_symbols_list,{}",
                path.display()
            );
        }
        _ => {
            let path = out.join("shim_exports.map");
            let names: String = SHIM_ENTRY_POINTS.iter().map(|s| format!("  {s};\n")).collect();
            std::fs::write(&path, format!("{{\n global:\n{names}}};\n")).expect("write the map");
            println!("cargo:rustc-cdylib-link-arg=-Wl,--version-script={}", path.display());
        }
    }
}

/// Mirror types that are not a C struct of the same name, or whose fields the C
/// side does not have under those names.
const SKIP: &[&str] = &["rtclock_t"];
/// Mirrored for the simulation runtime only: an FMU compiles its own.
const NOT_FMI: &[&str] = &["threadData_t"];
/// `field in Rust` -> `field in C`, where the C name is a Rust keyword.
const RENAME: &[(&str, &str)] = &[("ty", "type")];
/// Mirrors of a plain C `struct` with no typedef, which C must name with the tag.
const C_TAG: &[&str] = &["OpenModelicaGeneratedFunctionCallbacks"];

/// The FMU flavour of this runtime: an archive a source-code FMU links, where the
/// C half is the FMU's own minimal one. What it cannot rely on there is behind
/// `cfg(omc_fmi_runtime)`.
fn fmi_runtime_cfg() -> bool {
    println!("cargo:rustc-check-cfg=cfg(omc_fmi_runtime)");
    println!("cargo:rerun-if-env-changed=OMC_SIMRT_FMI");
    let fmi = std::env::var("OMC_SIMRT_FMI").is_ok_and(|v| v != "0" && !v.is_empty())
        || std::env::var_os("CARGO_FEATURE_FMU_RUNTIME").is_some();
    if fmi {
        println!("cargo:rustc-cfg=omc_fmi_runtime");
    }
    fmi
}

/// The attribute that takes a mirror item out of the FMU flavour. `build.rs` reads
/// `abi.rs` as text, so it has to honour the same gate the compiler will.
const FMI_GATE: &str = "#[cfg(not(omc_fmi_runtime))]";

fn main() {
    let fmi = fmi_runtime_cfg();
    println!("cargo:rerun-if-changed=src/shim.c");
    let trampolines = shim_trampolines();
    let mut shim = cc::Build::new();
    shim.file("src/shim.c").warnings(true);
    if std::env::var("CARGO_CFG_TARGET_ARCH").as_deref() == Ok("wasm32") {
        wasm_c_flags(&mut shim);
    }
    if trampolines {
        shim.define("OMR_SHIM_TRAMPOLINES", None);
    }
    shim.compile("omc_rust_runtime_shim");
    if !trampolines {
        export_shim_entry_points();
    }
    link_runtime_c();
    build_runtime_c_wasm();
    link_sundials_wasm();
    macos_install_name();
    link_blas();
    println!("cargo:rerun-if-changed=src/abi.rs");
    println!("cargo:rerun-if-changed=abi_pad.rs");
    println!("cargo:rerun-if-env-changed=OMC_SIMRT_INCLUDE_DIRS");
    let src = std::fs::read_to_string("src/abi.rs").expect("src/abi.rs");
    let out_dir = PathBuf::from(std::env::var("OUT_DIR").expect("OUT_DIR"));
    std::fs::write(out_dir.join("abi.rs"), abi_pad::padded_abi(&src)).expect("write the padded mirror");
    let mut out = String::from(
        "/// (C expression, the mirror's value). Generated by build.rs from src/abi.rs.\n\
         fn checks() -> Vec<(String, u64)> {\n  let mut v: Vec<(String, u64)> = Vec::new();\n",
    );
    let mut lines = src.lines().peekable();
    let mut gated = false;
    while let Some(line) = lines.next() {
        if line.trim() == FMI_GATE {
            gated = true;
            continue;
        }
        if line.trim() != "#[repr(C)]" {
            if !line.trim().starts_with("#[") {
                gated = false;
            }
            continue;
        }
        // Skip the derives between the attribute and the item.
        let mut head = lines.next().unwrap_or("");
        while head.trim_start().starts_with("#[") {
            head = lines.next().unwrap_or("");
        }
        let struct_gated = core::mem::take(&mut gated);
        let Some(name) = head
            .trim()
            .strip_prefix("pub struct ")
            .and_then(|s| s.split_whitespace().next())
        else {
            continue;
        };
        if !head.trim_end().ends_with('{') || SKIP.contains(&name) || (fmi && (struct_gated || NOT_FMI.contains(&name)))
        {
            continue;
        }
        let c_name = if C_TAG.contains(&name) {
            format!("struct {name}")
        } else {
            name.to_string()
        };
        let _ = writeln!(
            out,
            "  v.push((\"sizeof({c_name})\".into(), core::mem::size_of::<abi::{name}>() as u64));"
        );
        // Fields end at the closing brace; `pub <name>:` at one indent level.
        let mut depth = 1usize;
        let mut field_gated = false;
        for body in lines.by_ref() {
            depth += body.matches('{').count();
            depth -= body.matches('}').count();
            if depth == 0 {
                break;
            }
            let t = body.trim();
            if t == FMI_GATE {
                field_gated = true;
                continue;
            }
            let Some(field) = t.strip_prefix("pub ").and_then(|s| s.split(':').next()) else {
                continue;
            };
            if fmi && core::mem::take(&mut field_gated) {
                continue;
            }
            field_gated = false;
            if !field.chars().all(|c| c.is_alphanumeric() || c == '_') || field.is_empty() {
                continue;
            }
            let c_field = RENAME.iter().find(|(r, _)| *r == field).map_or(field, |(_, c)| *c);
            let _ = writeln!(
                out,
                "  v.push((\"offsetof({c_name}, {c_field})\".into(), core::mem::offset_of!(abi::{name}, {field}) as u64));"
            );
        }
    }
    // The `enum _FLAG` indices `omc_flag`/`omc_flagValue` are addressed with, the
    // `errorStage` values `threadData->currentErrorStage` takes, the solver
    // enumerations `simulationInfo` holds and the table sizes `-help` reads.
    for line in src.lines() {
        let t = line.trim();
        for (prefix, ty) in [
            ("pub const FLAG_", ": usize = "),
            ("pub const ERROR_", ": i32 = "),
            ("pub const LS_", ": c_int = "),
            ("pub const LSS_", ": c_int = "),
            ("pub const NLS_", ": c_int = "),
            ("pub const S_", ": c_int = "),
            ("pub const IIM_", ": c_int = "),
            ("pub const NEWTON_", ": c_int = "),
            ("pub const JAC_", ": c_int = "),
            ("pub const IDA_LS_", ": c_int = "),
            ("pub const OMC_SIM_LOG_", ": c_int = "),
        ] {
            let Some(rest) = t.strip_prefix(prefix) else { continue };
            let Some((name, value)) = rest.split_once(ty) else {
                continue;
            };
            let value = value.trim_end_matches(';');
            let c_name = &prefix["pub const ".len()..];
            let _ = writeln!(out, "  v.push((\"{c_name}{name}\".into(), {value}u64));");
        }
    }
    out.push_str("  v\n}\n");
    let path = PathBuf::from(std::env::var("OUT_DIR").expect("OUT_DIR")).join("abi_layout_checks.rs");
    std::fs::write(&path, out).expect("write the layout checks");
}
