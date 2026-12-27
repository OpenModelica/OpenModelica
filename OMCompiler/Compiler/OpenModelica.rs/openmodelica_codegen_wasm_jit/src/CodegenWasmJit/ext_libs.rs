//! The model's own `external "C"` libraries: resolving `Library`/`Include`
//! annotations, compiling include sources, dylink needs, search paths.

use openmodelica_wasm_jit::dylink::{exported_functions, is_system_function};

use super::*;

/// What the `Library` annotations resolved to. `SimCodeFunctionUtil` emits each
/// one twice: the wasm module name, then the host linker spec.
#[derive(Default)]
pub(crate) struct ExtLibraries {
    pub wasm: Vec<ExtLibrary>,
    /// In link order, for a native host to fall back to.
    pub native: Vec<String>,
    /// The system libraries among them: named by soname, with no file behind them
    /// that an export could ship. Also in `native`/`fallback`, which only dlopen.
    pub native_system: Vec<String>,
    /// The platform LAPACK/BLAS, searched after the process image.
    pub fallback: Vec<String>,
    /// System libraries a wasm build stands in for, by soname: the `Include`
    /// unit links them, as it serves the functions natively.
    pub system_for_include: Vec<String>,
    /// The static archives and object files among them, likewise in link order.
    pub archives: Vec<String>,
    /// `#include` lines for the C sources a `Library` named, which the C target
    /// hands to the compiler rather than the linker.
    pub sources: Vec<String>,
    /// `NAME=value` variables the wasm libraries need in the guest's environment.
    pub env: Vec<String>,
    /// The generation of the prebuilt modules taken, the newest all libraries have.
    pub generation: Option<u64>,
    /// That generation's libc, when its bundles carry one, named by its path.
    pub libc: Option<ExtLibrary>,
}

/// Resolve the `Library` annotations against the library directories. A name that
/// resolves to nothing is reported here, not later as an unresolvable `ext.<fn>`
/// import. `fortran`: a FORTRAN 77 import adds the platform LAPACK/BLAS
/// (`Library="lapack"` names nothing; the C runtime always links them).
pub(crate) fn resolve_ext_libraries(
    mp: &SimCodeFunction::MakefileParams,
    fortran: bool,
    notes: &mut Vec<String>,
) -> Result<ExtLibraries> {
    let mut out = ExtLibraries::default();
    out.generation = bundle_generation(lst(&mp.libPaths).map(|d| d.as_str())).unwrap_or_else(|e| {
        notes.push(e);
        None
    });
    let mut dirs: Vec<String> = vec![String::new()]; // relative to the working directory
    for d in lst(&mp.libPaths) {
        // A bundle's modules before what the library ships itself.
        if let Some(g) = out
            .generation
            .filter(|_| d.trim_end_matches('/').ends_with("wasm32-wasip1"))
        {
            let bundle = format!("{}/{GENERATION_PREFIX}{g}/", d.trim_end_matches('/'));
            if out.libc.is_none() {
                let path = format!("{bundle}libc/libc.so");
                if let Ok(bytes) = openmodelica_wasi::fs::read(&path) {
                    out.libc = Some(ExtLibrary {
                        name: path,
                        bytes,
                        fixed: true,
                    });
                }
            }
            dirs.push(bundle);
        }
        dirs.push(format!("{d}/"));
    }
    for lib in lst(&mp.libs) {
        if let Some(d) = lib.strip_prefix("-L") {
            dirs.push(format!("{}/", d.trim_matches('"')));
        }
    }
    // The rest of the `LDFLAGS=` line the C code generator writes. `ffi/` comes first: it
    // holds the shared build of libraries the lib dir ships only as archives.
    dirs.push(format!(
        "{}/lib/{}/omc/ffi/",
        mp.omhome,
        openmodelica_util::Autoconf::triple
    ));
    dirs.push(format!(
        "{}/lib/{}/omc/",
        mp.omhome,
        openmodelica_util::Autoconf::triple
    ));
    dirs.push(format!("{}/lib/", mp.omhome));
    for d in ld_search_dirs(&mp.ldflags) {
        dirs.push(format!("{d}/"));
    }
    let mut seen: HashSet<String> = HashSet::default();
    // A `Library` yields `<name>.wasm` and the `-l<name>` a native host falls back
    // to, both naming the same file. Placing one twice re-runs its `_initialize`.
    let mut placed: HashSet<String> = HashSet::default();
    for lib in lst(&mp.libs) {
        let lib = lib.to_string();
        if !seen.insert(lib.clone()) {
            continue;
        }
        if !lib.ends_with(".wasm") {
            // A wasm build installed beside the native one: its functions bind
            // wasm->wasm, where the native one costs a host trampoline per call.
            // Both are kept — the `Include` wrappers over the library are served by
            // the host, and those link against the platform build.
            let mut have_wasm = false;
            if let Some((path, bytes)) = find_wasm_library(&lib, &dirs, &mut out.env) {
                have_wasm = true;
                if placed.insert(path.clone()) {
                    out.wasm.push(ExtLibrary {
                        name: path,
                        bytes,
                        fixed: true,
                    });
                }
            }
            if let Some(path) = find_source_library(&lib, &dirs) {
                out.sources.push(format!("#include \"{}\"", path.replace('\\', "/")));
            } else {
                match find_native_library(&lib, &dirs) {
                    Some(NativeLib::Shared(path)) => out.native.push(path),
                    Some(NativeLib::Archive(path)) => out.archives.push(path),
                    // A soname no file backs is the platform's to find. Not worth
                    // asking for when the module is already here.
                    Some(NativeLib::System(soname)) if !have_wasm => {
                        out.native.push(soname.clone());
                        out.native_system.push(soname);
                    }
                    Some(NativeLib::System(soname)) => out.system_for_include.push(soname),
                    _ => (),
                }
            }
            continue;
        }
        let Some((path, bytes)) = find_ext_library(&lib, &dirs, &mut out.env) else {
            notes.push(format!(
                "`{lib}` was not found (looked in {}); a wasm target loads a prebuilt shared \
                 library, built with `clang --target=wasm32-wasip1 -fPIC -shared -Wl,--export-all`",
                dirs.iter()
                    .map(|d| if d.is_empty() { "." } else { d.trim_end_matches('/') })
                    .collect::<Vec<_>>()
                    .join(", ")
            ));
            continue;
        };
        if placed.insert(path.clone()) {
            out.wasm.push(ExtLibrary {
                name: path,
                bytes,
                fixed: true,
            });
        }
    }
    // What modules link against (`libc++.so`), placed first: via a bundle's
    // manifest, else from the toolchain a library of the model's own was built with.
    let toolchain_lib = wasi_sysroot().map(|s| s.join("lib/wasm32-wasip1"));
    let mut k = 0;
    while k < out.wasm.len() {
        let needed = openmodelica_wasm_jit::dylink::parse(&out.wasm[k].bytes)
            .map(|d| d.needed)
            .unwrap_or_default();
        let dep = needed
            .iter()
            .filter(|n| *n != "libc.so")
            .filter_map(|n| {
                dirs.iter()
                    .find_map(|d| library_alias(d, n))
                    .map(|(path, _)| path)
                    .or_else(|| {
                        let path = toolchain_lib.as_ref()?.join(n).display().to_string();
                        openmodelica_wasi::fs::exists(&path).then_some(path)
                    })
            })
            .find(|path| !placed.contains(path))
            .and_then(|path| openmodelica_wasi::fs::read(&path).ok().map(|bytes| (path, bytes)));
        match dep {
            Some((path, bytes)) => {
                placed.insert(path.clone());
                out.wasm.insert(
                    k,
                    ExtLibrary {
                        name: path,
                        bytes,
                        fixed: true,
                    },
                );
            }
            None => k += 1,
        }
    }
    if !out.wasm.is_empty() {
        // A native process has it; CoolProp caches its tables there.
        let home = openmodelica_util::Settings::getHomeDir(openmodelica_util::Testsuite::isRunning().unwrap_or(false));
        if !home.is_empty() && !out.env.iter().any(|v| v.starts_with("HOME=")) {
            out.env.push(format!("HOME={home}"));
        }
        // Modules from no bundle were built against the toolchain, if any.
        if out.libc.is_none() {
            out.libc = toolchain_libc();
        }
    }
    if fortran {
        for lib in ["-llapack", "-lblas"] {
            if !seen.insert(lib.to_string()) {
                continue;
            }
            match find_native_library(lib, &dirs) {
                Some(NativeLib::Shared(path)) => out.fallback.push(path),
                Some(NativeLib::System(soname)) => {
                    out.fallback.push(soname.clone());
                    out.native_system.push(soname);
                }
                _ => (),
            }
        }
    }
    Ok(out)
}

thread_local! {
    static FOR_WASM_FMU: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

const WASM_FMU_HINT: &str = if cfg!(target_arch = "wasm32") {
    "A wasm FMU contains only WebAssembly."
} else {
    "A wasm FMU contains only WebAssembly. --simCodeTarget=cranelift exports an FMU with native code."
};

/// Runs `f` with native externals refused: a wasm FMU has no native code.
pub(crate) fn for_wasm_fmu<T>(f: impl FnOnce() -> T) -> T {
    let before = FOR_WASM_FMU.replace(true);
    let r = f();
    FOR_WASM_FMU.set(before);
    r
}

/// Whether `external "C"` may be served from anything but a prebuilt wasm library:
/// platform libraries, archives and compiled `Include` sources. Never in the browser
/// omc and never in a wasm FMU; `OMC_WASM_NATIVE_EXTERNALS=0` makes a native omc
/// refuse them the same way.
pub(crate) fn native_externals_allowed() -> bool {
    cfg!(not(target_arch = "wasm32"))
        && !FOR_WASM_FMU.get()
        && !matches!(std::env::var("OMC_WASM_NATIVE_EXTERNALS").as_deref(), Ok("0"))
}

#[cfg(not(target_arch = "wasm32"))]
fn compile_include_tu(
    prefix: &str,
    includes: &[String],
    include_dirs: &[String],
    cflags: &str,
    wrappers: &str,
    notes: &mut Vec<String>,
) -> Result<Option<ExtLibrary>> {
    use std::process::Command;
    let Some(sysroot) = wasi_sysroot() else {
        notes.push(
            "no wasm toolchain is installed to compile the `Include` C sources with; \
             installWasmToolchain() fetches it"
                .to_string(),
        );
        return Ok(None);
    };
    let clang = std::env::var("OMC_WASI_CLANG").unwrap_or_else(|_| "clang".to_owned());
    let dir = std::env::temp_dir().join(format!("om-wasm-include-{}-{prefix}", std::process::id()));
    std::fs::create_dir_all(&dir).map_err(|_| "CodegenWasmJit: cannot create a temporary directory")?;
    let tu = dir.join(format!("{prefix}_includes.c"));
    let out = dir.join(format!("{prefix}_includes.wasm"));
    let preamble = openmodelica_external_c::INCLUDE_PREAMBLE;
    std::fs::write(&tu, [preamble, &includes.join("\n"), "\n", wrappers].concat())
        .map_err(|_| "CodegenWasmJit: cannot write the external \"C\" translation unit")?;

    let mut cmd = Command::new(&clang);
    cmd.args(["--target=wasm32-wasip1", "-O1", "-fPIC", "-shared", "-nodefaultlibs"])
        .arg(format!("--sysroot={}", sysroot.display()))
        .args(["-Wl,--export-all", "-Wl,--allow-undefined"]);
    // Only the preprocessor part of `--cflags`: the rest is host code generation.
    cmd.args(openmodelica_external_c::cflags_cpp_args(cflags));
    // Compiled in a temporary directory, so `#include "x.h"` needs the model's own.
    if let Ok(cwd) = std::env::current_dir() {
        cmd.arg("-I").arg(cwd);
    }
    for dir in openmodelica_external_c::omc_c_include_dirs() {
        cmd.arg("-I").arg(dir);
    }
    // `IncludeDirectory` annotations, already `-I"..."` strings.
    for inc in include_dirs {
        cmd.arg(inc.trim_matches('"'));
    }
    cmd.arg("-o").arg(&out).arg(&tu);
    if let Some(builtins) = wasm_builtins(&sysroot) {
        cmd.arg(builtins);
    }
    let output = match cmd.output() {
        Ok(o) => o,
        Err(e) => {
            notes.push(format!(
                "`{clang}` could not be run to compile the `Include` C sources: {e}"
            ));
            return Ok(None);
        }
    };
    if !output.status.success() {
        notes.push(format!(
            "the `Include` C sources did not compile for the wasm target:\n{}\n{}",
            openmodelica_external_c::command_line(&cmd),
            String::from_utf8_lossy(&output.stderr)
        ));
        return Ok(None);
    }
    let bytes = std::fs::read(&out).map_err(|_| "CodegenWasmJit: cannot read the compiled include library")?;
    let _ = std::fs::remove_dir_all(&dir);
    Ok(Some(ExtLibrary {
        name: format!("{prefix}_includes.wasm"),
        bytes,
        fixed: false,
    }))
}

#[cfg(target_arch = "wasm32")]
fn no_compiler_note() -> String {
    "the implementation comes from an `Include` annotation with C source, which has to be \
     compiled — the browser omc has no compiler. Provide it as a `Library` built with \
     `clang --target=wasm32-wasip1 -fPIC -shared -Wl,--export-all`"
        .to_string()
}

/// Where `installWasmToolchain` puts a generation's sysroot.
fn toolchain_dir() -> std::path::PathBuf {
    let running = openmodelica_util::Testsuite::isRunning().unwrap_or(false);
    std::path::PathBuf::from(openmodelica_util::Settings::getHomeDir(running).to_string())
        .join(".openmodelica/wasm32-wasip1")
}

/// The sysroot to compile against: `OMC_WASI_SYSROOT`, else the newest generation
/// `installWasmToolchain` installed.
fn wasi_sysroot() -> Option<std::path::PathBuf> {
    if let Ok(p) = std::env::var("OMC_WASI_SYSROOT") {
        return Some(std::path::PathBuf::from(p));
    }
    let dir = toolchain_dir();
    openmodelica_wasi::fs::read_dir(&dir.display().to_string())
        .ok()?
        .into_iter()
        .filter_map(|e| generation_of(&e.name))
        .filter(|g| {
            openmodelica_wasi::fs::exists(&format!(
                "{}/{GENERATION_PREFIX}{g}/sysroot/lib/wasm32-wasip1/libc.so",
                dir.display()
            ))
        })
        .max()
        .map(|g| dir.join(format!("{GENERATION_PREFIX}{g}")).join("sysroot"))
}

/// The libc of the sysroot `Include` sources are compiled against, which a model
/// whose libraries bring none then runs with.
pub(crate) fn toolchain_libc() -> Option<ExtLibrary> {
    let path = wasi_sysroot()?.join("lib/wasm32-wasip1/libc.so");
    let bytes = openmodelica_wasi::fs::read(&path.display().to_string()).ok()?;
    Some(ExtLibrary {
        name: path.display().to_string(),
        bytes,
        fixed: true,
    })
}

/// The shipped sysroot carries a copy; otherwise probe clang, whose 21 driver
/// looks under a per-triple directory while Debian still uses `lib/wasi`.
#[cfg(not(target_arch = "wasm32"))]
fn wasm_builtins(sysroot: &std::path::Path) -> Option<std::path::PathBuf> {
    let shipped = sysroot.join("lib/wasm32-wasip1/libclang_rt.builtins-wasm32.a");
    if shipped.exists() {
        return Some(shipped);
    }
    let out = std::process::Command::new(std::env::var("OMC_WASI_CLANG").unwrap_or_else(|_| "clang".to_owned()))
        .arg("-print-resource-dir")
        .output()
        .ok()?;
    let res = std::path::PathBuf::from(String::from_utf8_lossy(&out.stdout).trim().to_string());
    [
        res.join("lib/wasm32-unknown-wasip1/libclang_rt.builtins.a"),
        res.join("lib/wasi/libclang_rt.builtins-wasm32.a"),
    ]
    .into_iter()
    .find(|p| p.exists())
}

/// The `-L` directories of a linker flag string (`-Ldir`, `-L"dir"`, `-L dir`).
/// It is a shell command line, so quotes group rather than belong to the path.
fn ld_search_dirs(flags: &str) -> Vec<String> {
    let mut words: Vec<String> = Vec::new();
    let mut word = String::new();
    let mut quote: Option<char> = None;
    for c in flags.chars() {
        match (quote, c) {
            (Some(q), c) if c == q => quote = None,
            (Some(_), c) => word.push(c),
            (None, '"' | '\'') => quote = Some(c),
            (None, c) if c.is_whitespace() => {
                if !word.is_empty() {
                    words.push(std::mem::take(&mut word));
                }
            }
            (None, c) => word.push(c),
        }
    }
    if !word.is_empty() {
        words.push(word);
    }
    let mut dirs = Vec::new();
    let mut words = words.into_iter();
    while let Some(w) = words.next() {
        if w == "-L" {
            dirs.extend(words.next());
        } else if let Some(d) = w.strip_prefix("-L") {
            dirs.push(d.to_owned());
        }
    }
    dirs
}

/// A `Library` naming a C source file, which gcc compiles rather than links.
fn find_source_library(spec: &str, dirs: &[String]) -> Option<String> {
    if !spec.ends_with(".c") && !spec.ends_with(".cc") && !spec.ends_with(".cpp") && !spec.ends_with(".cxx") {
        return None;
    }
    dirs.iter()
        .map(|d| format!("{d}{spec}"))
        .find(|p| openmodelica_wasi::fs::exists(p))
}

/// What a host linker spec resolves to.
enum NativeLib {
    /// A shared object, which the loader opens as it is.
    Shared(String),
    /// A static archive or an object file, which [`ExtArchives`] has to link first.
    Archive(String),
    /// A soname no search directory held a file for, so only the platform's own
    /// loader can find it: a system dependency, not a file an export can ship.
    System(String),
}

fn is_link_input(name: &str) -> bool {
    // `gcc -c -o x.lib` spells an object file the MSVC way. On Windows the suffix
    // is a real static/import library, which no `cc -shared` makes loadable.
    name.ends_with(".a")
        || name.ends_with(".o")
        || (!cfg!(windows) && (name.ends_with(".lib") || name.ends_with(".obj")))
}

/// The platform library a host linker spec names. A `-lfoo` nothing under `dirs`
/// provides stays a plain soname, for the system loader to find the way the linker
/// would.
fn find_native_library(spec: &str, dirs: &[String]) -> Option<NativeLib> {
    if cfg!(target_arch = "wasm32") {
        return None; // no dynamic loader to fall back to
    }
    let (prefix, suffix) = (std::env::consts::DLL_PREFIX, std::env::consts::DLL_SUFFIX);
    let name = match spec.strip_prefix("-l") {
        Some(n) => n,
        // Any other linker flag (`-L`, `-Wl,…`, `-pthread`) names no library.
        None if spec.starts_with('-') => return None,
        None => spec,
    };
    // `.lib` is both spellings on Windows, with no `cc -shared` to sort them out.
    if cfg!(windows) && (name.ends_with(".obj") || name.ends_with(".lib")) {
        return None;
    }
    // A bare name is what the loader searches its own path for, not the working
    // directory `dirs[0]` matched it in.
    let found = |p: String| {
        let p = if p.contains(['/', '\\']) { p } else { format!("./{p}") };
        Some(if is_link_input(&p) {
            NativeLib::Archive(p)
        } else {
            NativeLib::Shared(p)
        })
    };
    if is_link_input(name) || name.contains(suffix) || name.contains(std::path::MAIN_SEPARATOR) {
        return dirs
            .iter()
            .map(|d| format!("{d}{name}"))
            .find(|p| std::path::Path::new(p).exists())
            .and_then(found);
    }
    // As ld searches: a directory at a time, the shared object before the archive.
    for dir in dirs {
        let candidates = [
            format!("{dir}{prefix}{name}{suffix}"),
            format!("{dir}{name}{suffix}"),
            format!("{dir}{prefix}{name}.a"),
        ];
        if let Some(p) = candidates.into_iter().find(|p| std::path::Path::new(p).exists()) {
            return found(p);
        }
    }
    // The C library's own parts are in omc already, and their `lib<name>.so` is a
    // development link that a machine without the headers does not have.
    if matches!(name, "c" | "m" | "pthread" | "rt" | "dl") {
        return None;
    }
    (spec != name).then(|| NativeLib::System(format!("{prefix}{name}{suffix}")))
}

/// `<dir><name>` or `<dir>lib<name>`, the two spellings a `Library="foo"`
/// annotation is written with.
fn find_ext_library(name: &str, dirs: &[String], env: &mut Vec<String>) -> Option<(String, Vec<u8>)> {
    let stem = name.strip_suffix(".wasm").unwrap_or(name);
    for dir in dirs {
        if let Some((candidate, vars)) = library_alias(dir, stem) {
            if let Ok(bytes) = openmodelica_wasi::fs::read(&candidate) {
                for v in vars {
                    if !env.contains(&v) {
                        env.push(v);
                    }
                }
                return Some((candidate, bytes));
            }
        }
        for candidate in [format!("{dir}{stem}.wasm"), format!("{dir}lib{stem}.wasm")] {
            if let Ok(bytes) = openmodelica_wasi::fs::read(&candidate) {
                return Some((candidate, bytes));
            }
        }
    }
    None
}

/// [`find_ext_library`] for a linker spec (`-lFoo`, `Foo`, `dir/Foo.wasm`).
fn find_wasm_library(spec: &str, dirs: &[String], env: &mut Vec<String>) -> Option<(String, Vec<u8>)> {
    let name = match spec.strip_prefix("-l") {
        Some(n) => n,
        // Any other linker flag (`-L`, `-Wl,…`, `-pthread`) names no library.
        None if spec.starts_with('-') => return None,
        None => spec,
    };
    find_ext_library(name, dirs, env)
}

/// The names of the functions `module` needs from elsewhere: imports from `env`,
/// and the functions it takes the address of (`GOT.func`) without defining them.
fn needed_functions(module: &[u8]) -> Vec<String> {
    let (mut names, mut addressed) = (Vec::new(), Vec::new());
    for payload in wasmparser::Parser::new(0).parse_all(module).flatten() {
        match payload {
            // Both sections come before the code.
            wasmparser::Payload::CodeSectionStart { .. } => break,
            wasmparser::Payload::ImportSection(reader) => {
                for imp in reader.into_imports().flatten() {
                    match imp.ty {
                        wasmparser::TypeRef::Func(_) if imp.module == "env" => names.push(imp.name.to_string()),
                        wasmparser::TypeRef::Global(_) if imp.module == "GOT.func" => {
                            addressed.push(imp.name.to_string())
                        }
                        _ => {}
                    }
                }
            }
            _ => {}
        }
    }
    let own = exported_functions(module);
    let imported: HashSet<String> = names.iter().cloned().collect();
    names.extend(
        addressed
            .into_iter()
            .filter(|n| !own.contains(&n.as_str()) && !imported.contains(n)),
    );
    names
}

/// The functions of the runtime that the model is for: the wasm-jit module, or the
/// one of a wasm FMU with its libc.
fn runtime_functions() -> &'static HashSet<&'static str> {
    use openmodelica_wasm_jit::{C_RUNTIME_WASIP1, FMU_RUNTIME_WASIP1, LIBC_PIC};
    static JIT: std::sync::OnceLock<HashSet<&str>> = std::sync::OnceLock::new();
    static FMU: std::sync::OnceLock<HashSet<&str>> = std::sync::OnceLock::new();
    match FOR_WASM_FMU.get() {
        true => FMU.get_or_init(|| {
            let functions = [FMU_RUNTIME_WASIP1(), LIBC_PIC()].map(exported_functions);
            functions.into_iter().flatten().collect()
        }),
        false => JIT.get_or_init(|| exported_functions(C_RUNTIME_WASIP1()).into_iter().collect()),
    }
}

/// The external functions that a `Library` annotation takes from a library, although
/// the runtime has a function with that name.
fn library_functions(sim_code: &SimCode::SimCode, runtime: &HashSet<&str>) -> HashSet<String> {
    use SimCodeFunction::Function::Function::EXTERNAL_FUNCTION;
    lst(&sim_code.modelInfo.functions)
        .filter(|f| matches!(&***f, EXTERNAL_FUNCTION { libs, .. } if lst(libs).next().is_some()))
        .filter_map(|f| Codegen::external_import_sig(f).ok())
        .map(|sig| sig.name)
        .filter(|n| runtime.contains(n.as_str()) && !is_system_function(n))
        .collect()
}

/// Where a library of a model on the wasm runtime module comes from.
#[derive(Clone, Copy, PartialEq)]
pub(crate) enum CLibrary {
    /// A file a `Library` annotation names.
    File,
    /// The model's `Include` code, in `<fileNamePrefix>_includes.wasm`.
    Include,
    /// One of the libraries omc carries.
    Carried,
    Usertab,
    /// The stub serving the externals no wasm library defines from native code,
    /// in `<fileNamePrefix>_natives.wasm`.
    Native,
}

impl CLibrary {
    const TAGS: [(CLibrary, &str); 5] = [
        (CLibrary::File, "file"),
        (CLibrary::Include, "include"),
        (CLibrary::Carried, "carried"),
        (CLibrary::Usertab, "usertab"),
        (CLibrary::Native, "native"),
    ];

    pub(crate) fn tag(self) -> &'static str {
        Self::TAGS.iter().find(|(k, _)| *k == self).map_or("", |(_, t)| t)
    }

    pub(crate) fn of_tag(tag: &str) -> Option<CLibrary> {
        Self::TAGS.iter().find(|(_, t)| *t == tag).map(|(k, _)| *k)
    }

    /// The library `name` of this kind, read again.
    pub(crate) fn load(self, name: &str) -> Option<ExtLibrary> {
        let (bytes, fixed) = match self {
            CLibrary::File => (openmodelica_wasi::fs::read(name).ok()?, true),
            CLibrary::Include | CLibrary::Native => (openmodelica_wasi::fs::read(name).ok()?, false),
            CLibrary::Carried => (openmodelica_wasm_jit::ext_library(name)?.to_vec(), true),
            CLibrary::Usertab => (Some(USERTAB_DYLINK()).filter(|b| !b.is_empty())?.to_vec(), true),
        };
        Some(ExtLibrary {
            name: name.to_string(),
            bytes,
            fixed,
        })
    }
}

fn all_exports(libs: &[(CLibrary, ExtLibrary)]) -> HashSet<String> {
    let names = libs.iter().flat_map(|(_, l)| exported_functions(&l.bytes));
    names.map(str::to_string).collect()
}

/// The libraries loaded before a model that runs on the wasm runtime module, for
/// the functions it calls that the runtime does not have: its `Include` code
/// (`unit`), the wasm builds its `Library` annotations name and the ones omc
/// carries. Also the `NAME=value` environment they need.
pub(crate) fn c_model_libraries(
    sim_code: &SimCode::SimCode,
    model: &[u8],
    unit: Option<String>,
) -> Result<(Vec<(CLibrary, ExtLibrary)>, Vec<String>)> {
    let runtime = runtime_functions();
    let replaced = library_functions(sim_code, runtime);
    let in_runtime = |n: &str| runtime.contains(n) && !replaced.contains(n);
    let needed: Vec<String> = needed_functions(model).into_iter().filter(|n| !in_runtime(n)).collect();
    if needed.is_empty() && unit.is_none() {
        return Ok((Vec::new(), Vec::new()));
    }
    let mp = &sim_code.makefileParams;
    let mut notes = Vec::new();
    let fortran = lst(&sim_code.modelInfo.functions).any(|f| {
        matches!(&**f, SimCodeFunction::Function::Function::EXTERNAL_FUNCTION { language, .. } if language.as_str() == "FORTRAN 77")
    });
    let mut ext = resolve_ext_libraries(mp, fortran, &mut notes)?;
    let mut libs: Vec<(CLibrary, ExtLibrary)> = std::mem::take(&mut ext.wasm)
        .into_iter()
        .map(|l| (CLibrary::File, l))
        .collect();
    let mut sources: Vec<String> = unit
        .map(|u| {
            u.strip_prefix(openmodelica_external_c::INCLUDE_PREAMBLE)
                .unwrap_or(&u)
                .to_string()
        })
        .into_iter()
        .collect();
    sources.extend(ext.sources.iter().cloned());
    let mut prebuilt = Vec::new();
    if !sources.is_empty() {
        let dirs: Vec<String> = lst(&mp.includes).map(|s| s.to_string()).collect();
        let prefix = sim_code.fileNamePrefix.to_string();
        #[cfg(not(target_arch = "wasm32"))]
        if let Some(l) = compile_include_tu(&prefix, &sources, &dirs, &mp.cflags, "", &mut notes)? {
            libs.push((CLibrary::Include, l));
        }
        #[cfg(target_arch = "wasm32")]
        {
            let _ = (prefix, dirs);
            notes.push(no_compiler_note());
        }
        if !libs.iter().any(|(k, _)| *k == CLibrary::Include)
            && let Some(g) = ext.generation
        {
            let defined: HashSet<String> = all_exports(&libs);
            let wanted: HashSet<&String> = needed.iter().filter(|n| !defined.contains(*n)).collect();
            for l in super::prebuilt_include_modules(sim_code, lst(&mp.libPaths).map(|d| d.as_str()), g, &wanted) {
                prebuilt.push(l.name.clone());
                libs.push((CLibrary::File, l));
            }
        }
    }
    // What a library of the model's own defines, as the MSL's bundle does.
    let defined: HashSet<String> = all_exports(&libs);
    let carried = openmodelica_wasm_jit::dylink::carried_libraries(
        needed.iter().filter(|n| !defined.contains(*n)),
        libs.iter().map(|l| &l.1.bytes[..]),
    );
    for file in carried {
        if let Some(l) = CLibrary::Carried.load(file) {
            libs.push((CLibrary::Carried, l));
        }
    }
    if let Some(l) = CLibrary::Usertab.load("usertab") {
        libs.push((CLibrary::Usertab, l));
    }
    // `Include` code calling what only a platform library defines is served from
    // native code as a whole, also when the package manager built it for wasm.
    let defined: HashSet<String> = all_exports(&libs);
    let is_include = |(k, l): &(CLibrary, ExtLibrary)| *k == CLibrary::Include || prebuilt.contains(&l.name);
    let mut unresolved: Vec<String> = libs
        .iter()
        .filter(|l| is_include(l))
        .flat_map(|(_, l)| needed_functions(&l.bytes))
        .filter(|n| !in_runtime(n) && !defined.contains(n))
        .collect();
    unresolved.sort();
    unresolved.dedup();
    if !unresolved.is_empty() && native_externals_allowed() {
        notes.push(format!(
            "the `Include` C sources compiled for wasm but need `{}`, which no wasm library \
             defines; serving them from native code instead",
            unresolved.join("`, `")
        ));
        libs.retain(|l| !is_include(l));
    } else if !unresolved.is_empty() && FOR_WASM_FMU.get() {
        record_error(format!(
            "--simCodeTarget=wasm-jit: the `Include` C sources need `{}`, which no wasm library defines\n  {WASM_FMU_HINT}",
            unresolved.join("`, `")
        ));
        return Err("CodegenWasmJit: external functions not in wasm");
    }
    let defined: HashSet<String> = all_exports(&libs);
    let missing: Vec<&String> = needed.iter().filter(|n| !defined.contains(*n)).collect();
    #[cfg(not(target_arch = "wasm32"))]
    if !missing.is_empty() && native_externals_allowed() {
        let missing: Vec<String> = missing.iter().map(|s| s.to_string()).collect();
        if let Some(stub) = native_externals(sim_code, &missing, &ext, &mut notes)? {
            // The stub's `usertab` stands in for the dummy.
            libs.retain(|(k, _)| *k != CLibrary::Usertab);
            libs.push((CLibrary::Native, stub));
            return Ok((libs, ext.env));
        }
    }
    if !missing.is_empty() {
        let mut text = format!(
            "--simCodeTarget=wasm-jit: no wasm library defines the external functions `{}`",
            missing.iter().map(|s| s.as_str()).collect::<Vec<_>>().join("`, `")
        );
        for n in notes {
            text.push_str("\n  ");
            text.push_str(&n);
        }
        if FOR_WASM_FMU.get() {
            text.push_str("\n  ");
            text.push_str(WASM_FMU_HINT);
        }
        record_error(text);
        return Err("CodegenWasmJit: external functions not in wasm");
    }
    Ok((libs, ext.env))
}

/// The custom section of the native stub that holds its marshalling table.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) const NATIVES_SECTION: &str = "omc.natives";

/// Serve `missing` from native code: the `Include` sources and the `Library`
/// objects and archives built into a host library, called through a stub
/// module. `None` when one of them is no external function of the model.
#[cfg(not(target_arch = "wasm32"))]
fn native_externals(
    sim_code: &SimCode::SimCode,
    missing: &[String],
    ext: &ExtLibraries,
    notes: &mut Vec<String>,
) -> Result<Option<ExtLibrary>> {
    use openmodelica_external_c::{EXT_CALL_PREFIX, EXT_REC_PREFIX, ExtArchives, ExtIncludes};
    let mut by_name: HashMap<String, ExtCallSig> = HashMap::default();
    for f in lst(&sim_code.modelInfo.functions) {
        if let Ok(sig) = Codegen::external_import_sig(f) {
            by_name.insert(sig.name.clone(), sig);
        }
    }
    let mut sigs: Vec<ExtCallSig> = Vec::new();
    let mut entries: Vec<(String, usize)> = Vec::new();
    for sym in missing {
        let base = sym
            .strip_prefix(EXT_CALL_PREFIX)
            .or_else(|| sym.strip_prefix(EXT_REC_PREFIX))
            .unwrap_or(sym);
        let Some(sig) = by_name.get(base) else {
            return Ok(None);
        };
        let index = match sigs.iter().position(|s| s.name == sig.name) {
            Some(i) => i,
            None => {
                sigs.push(sig.clone());
                sigs.len() - 1
            }
        };
        entries.push((sym.clone(), index));
    }
    let mp = &sim_code.makefileParams;
    let prefix = sim_code.fileNamePrefix.to_string();
    let symbols: Vec<String> = sigs.iter().map(|s| s.name.clone()).collect();
    let sources: Vec<String> = lst(&sim_code.externalFunctionIncludes)
        .map(|s| s.to_string())
        .chain(ext.sources.iter().cloned())
        .collect();
    // Opened from wherever the run is.
    let absolute = |l: &String| match l.contains(['/', '\\']) {
        true => std::fs::canonicalize(l).map_or_else(|_| l.clone(), |p| p.to_string_lossy().into_owned()),
        false => l.clone(),
    };
    let mut paths: Vec<String> = ext
        .native
        .iter()
        .chain(&ext.fallback)
        .filter(|l| !ext.native_system.contains(l))
        .map(absolute)
        .collect();
    let built = if !sources.is_empty() {
        let structs = Codegen::external_struct_sources(&sim_code.recordDecls, &sigs)?;
        let includes = ExtIncludes {
            sources: std::iter::once(structs.prelude)
                .chain(sources)
                .chain(std::iter::once(structs.wrappers))
                .filter(|s| !s.is_empty())
                .collect(),
            include_dirs: lst(&mp.includes).map(|s| s.to_string()).collect(),
            libs: ext.native.iter().chain(&ext.fallback).cloned().collect(),
            system_libs: ext.system_for_include.clone(),
            archives: ext.archives.clone(),
            symbols,
            ccompiler: mp.ccompiler.to_string(),
            cflags: mp.cflags.to_string(),
            dllext: mp.dllext.to_string(),
            prefix: prefix.clone(),
            record_wrapped: structs.wrapped,
        };
        includes.compile(&sigs).map(|b| {
            notes.extend(b.note);
            Some(b.path)
        })
    } else if !ext.archives.is_empty() {
        ExtArchives {
            archives: ext.archives.clone(),
            symbols,
            ccompiler: mp.ccompiler.to_string(),
            dllext: mp.dllext.to_string(),
            prefix: prefix.clone(),
        }
        .link()
        .map(Some)
    } else {
        Ok(None)
    };
    match built {
        Ok(path) => paths.extend(path.as_ref().map(absolute)),
        Err(e) => {
            notes.push(e);
            return Ok(None);
        }
    }
    let table = native_externals_table(&sigs, &paths, &ext.native_system);
    let stub = native_stub(&entries, &sigs, &table)?;
    let name = format!("{prefix}_natives.wasm");
    write_output(&name, &stub).map_err(|_| "CodegenWasmJit: write failed")?;
    Ok(Some(ExtLibrary {
        name,
        bytes: stub,
        fixed: false,
    }))
}

/// The side module the model reaches its native externals through. Each export
/// stores its arguments in a frame of 8-byte slots, calls
/// `omc_native_call(index, frame, table, table_len)` and loads the return value
/// from the slot after them. A non-zero result is the message of the error the
/// call raised, raised again here with `ModelicaError`. The table follows the
/// frame in memory, and is in [`NATIVES_SECTION`] too for a host that reads the
/// module. MSL's `usertab` is one more export, called with
/// `marshal::USERTAB`, so a native `Include` can define it.
#[cfg(not(target_arch = "wasm32"))]
fn native_stub(entries: &[(String, usize)], sigs: &[ExtCallSig], table: &str) -> Result<Vec<u8>> {
    use openmodelica_external_c::{ExtLang, WTy};
    use wasm_encoder as we;
    use we::Instruction as I;
    let val = |t: &openmodelica_external_c::SigTy| match t.wty() {
        WTy::I32 => we::ValType::I32,
        WTy::F64 => we::ValType::F64,
    };
    let mem = |offset: u32, wty: WTy| we::MemArg {
        offset: offset as u64,
        align: if wty == WTy::F64 { 3 } else { 2 },
        target: we::MemArgTarget::Memory(0),
        ordering: None,
    };
    let mut types = we::TypeSection::new();
    types.ty().function([we::ValType::I32; 4], [we::ValType::I32]);
    types.ty().function([we::ValType::I32], []);
    let fn_sigs: Vec<_> = sigs
        .iter()
        .map(|s| match s.lang {
            ExtLang::Fortran77 => s.wasm_sig_f77_shared(),
            ExtLang::C => s.wasm_sig_c_shared(),
        })
        .collect();
    let usertab = !entries.iter().any(|(sym, _)| sym == "usertab");
    let mut slots = if usertab { 6 } else { 1 };
    for fs in &fn_sigs {
        types
            .ty()
            .function(fs.params.iter().map(val), fs.results.iter().map(val));
        slots = slots.max(fs.params.len() as u32 + 1);
    }
    let usertab_ty = 2 + fn_sigs.len() as u32;
    types.ty().function([we::ValType::I32; 5], [we::ValType::I32]);
    let mut imports = we::ImportSection::new();
    imports.import(
        "env",
        "memory",
        we::MemoryType {
            minimum: 0,
            maximum: None,
            memory64: false,
            shared: false,
            page_size_log2: None,
        },
    );
    imports.import(
        "env",
        "__memory_base",
        we::GlobalType {
            val_type: we::ValType::I32,
            mutable: false,
            shared: false,
        },
    );
    imports.import("env", "omc_native_call", we::EntityType::Function(0));
    imports.import("env", "ModelicaError", we::EntityType::Function(1));
    let mut functions = we::FunctionSection::new();
    let mut exports = we::ExportSection::new();
    let mut code = we::CodeSection::new();
    let usertab_sig = (vec![WTy::I32; 5], vec![WTy::I32]);
    let stubs = entries
        .iter()
        .map(|(sym, index)| {
            let fs = &fn_sigs[*index];
            let wty = |t: &openmodelica_external_c::SigTy| t.wty();
            (
                sym.as_str(),
                *index as u32 + 2,
                *index as i32,
                (
                    fs.params.iter().map(wty).collect::<Vec<_>>(),
                    fs.results.iter().map(wty).collect::<Vec<_>>(),
                ),
            )
        })
        .chain(usertab.then(|| {
            (
                "usertab",
                usertab_ty,
                openmodelica_wasm_jit::marshal::USERTAB as i32,
                usertab_sig,
            )
        }));
    for (k, (sym, ty, index, (params, results))) in stubs.enumerate() {
        let func = k as u32 + 2;
        functions.function(ty);
        exports.export(sym, we::ExportKind::Func, func);
        let msg = params.len() as u32;
        let mut f = we::Function::new([(1, we::ValType::I32)]);
        for (p, t) in params.iter().enumerate() {
            f.instruction(&I::GlobalGet(0));
            f.instruction(&I::LocalGet(p as u32));
            f.instruction(&match t {
                WTy::F64 => I::F64Store(mem(8 * p as u32, WTy::F64)),
                WTy::I32 => I::I32Store(mem(8 * p as u32, WTy::I32)),
            });
        }
        f.instruction(&I::I32Const(index));
        f.instruction(&I::GlobalGet(0));
        f.instruction(&I::GlobalGet(0));
        f.instruction(&I::I32Const(8 * slots as i32));
        f.instruction(&I::I32Add);
        f.instruction(&I::I32Const(table.len() as i32));
        f.instruction(&I::Call(0));
        f.instruction(&I::LocalTee(msg));
        f.instruction(&I::If(we::BlockType::Empty));
        f.instruction(&I::LocalGet(msg));
        f.instruction(&I::Call(1));
        f.instruction(&I::End);
        if let Some(r) = results.first() {
            let at = 8 * params.len() as u32;
            f.instruction(&I::GlobalGet(0));
            f.instruction(&match r {
                WTy::F64 => I::F64Load(mem(at, WTy::F64)),
                WTy::I32 => I::I32Load(mem(at, WTy::I32)),
            });
        }
        f.instruction(&I::End);
        code.function(&f);
    }
    let mut data = we::DataSection::new();
    let mut bytes = vec![0u8; 8 * slots as usize];
    bytes.extend_from_slice(table.as_bytes());
    data.active(0, &we::ConstExpr::global_get(0), bytes);
    let mut m = we::Module::new();
    m.section(&types)
        .section(&imports)
        .section(&functions)
        .section(&exports)
        .section(&code)
        .section(&data)
        .section(&we::CustomSection {
            name: NATIVES_SECTION.into(),
            data: table.as_bytes().into(),
        });
    Ok(Codegen::add_dylink0_sized(
        &m.finish(),
        8 * slots + table.len() as u32,
        3,
        0,
    ))
}
