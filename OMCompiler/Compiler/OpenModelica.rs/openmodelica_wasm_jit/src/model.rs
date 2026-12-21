//! The prepared model the codegen hands to the engine, and the driver-selection
//! knobs. `SimModel` is built by the codegen and consumed by [`crate::sim_runtime`].

use crate::sig::{ExtCallSig, WTy};

#[cfg(target_arch = "wasm32")]
pub type ModelCompileJob = Result<crate::sim_runtime::Module, String>;

/// One resolved `external "C"` library, read at codegen time so a run needs no
/// filesystem.
#[derive(Clone)]
pub struct ExtLibrary {
    pub name: String,
    pub bytes: Vec<u8>,
    /// A prebuilt library a `Library` annotation named, so every run loads the same
    /// bytes: worth an on-disk AOT artifact. False for one compiled out of a
    /// model's own `Include` sources.
    pub fixed: bool,
}

/// The static archives and object files a `Library` annotation resolved to
/// (`libfmilib.a` and friends). No loader can open one, so they are linked into a
/// shared object with the model's `external "C"` functions as the undefined
/// symbols that pull the archive members in — the members the C target's own link
/// pulls in. What is left undefined (`ModelicaFormatError`, libc) resolves in the
/// global scope, as it would there.
#[derive(Clone, Default)]
pub struct ExtArchives {
    /// In link order.
    pub archives: Vec<String>,
    /// The `external "C"` functions to pull out of them.
    pub symbols: Vec<String>,
    pub ccompiler: String,
    pub dllext: String,
    pub prefix: String,
}

impl ExtArchives {
    /// Link them and return the shared object's path, once per process: the model
    /// can be resimulated, and the link is a compiler run.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn link(&self) -> std::result::Result<String, String> {
        use std::sync::{LazyLock, Mutex};
        static LINKED: LazyLock<Mutex<std::collections::HashMap<String, std::result::Result<String, String>>>> =
            LazyLock::new(|| Mutex::new(std::collections::HashMap::new()));
        let key = format!("{}\n{}", self.archives.join("\n"), self.symbols.join(" "));
        LINKED
            .lock()
            .unwrap()
            .entry(key)
            .or_insert_with(|| self.link_uncached())
            .clone()
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn link_uncached(&self) -> std::result::Result<String, String> {
        match self.link_attempt(false) {
            // A non-PIC member cannot reach an *imported* symbol from `.text`, so a
            // runtime global it reads has to be defined in the library itself.
            Err(e) => self.link_attempt(true).map_err(|_| e),
            ok => ok,
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn link_attempt(&self, runtime_globals: bool) -> std::result::Result<String, String> {
        use std::process::Command;
        let dir = std::env::temp_dir().join(format!("om-extc-{}", std::process::id()));
        std::fs::create_dir_all(&dir).map_err(|e| format!("cannot create {}: {e}", dir.display()))?;
        let out = dir.join(format!("{}_libs{}", self.prefix, self.dllext));
        let mut cmd = Command::new(&self.ccompiler);
        cmd.arg("-shared").arg("-o").arg(&out);
        for sym in &self.symbols {
            cmd.arg(format!("-Wl,-u,{sym}"));
        }
        cmd.args(&self.archives);
        if runtime_globals {
            let tu = dir.join(format!("{}_globals.c", self.prefix));
            // `protected` binds the reference at link time — a non-PIC `.text`
            // takes no dynamic relocation — yet keeps the symbol exported, so
            // `dynload::register_rhs_final_flag` can find this copy.
            let vis = if cfg!(windows) {
                ""
            } else {
                " __attribute__((visibility(\"protected\")))"
            };
            std::fs::write(&tu, format!("int RHSFinalFlag{vis};\n"))
                .map_err(|e| format!("cannot write {}: {e}", tu.display()))?;
            cmd.arg("-fPIC").arg(&tu);
        }
        let output = cmd.output().map_err(|e| {
            format!(
                "`{}` could not be run to link the static libraries: {e}",
                self.ccompiler
            )
        })?;
        if !output.status.success() {
            return Err(format!(
                "the static libraries ({}) did not link into a loadable one:\n{}\n{}",
                self.archives.join(", "),
                command_line(&cmd),
                String::from_utf8_lossy(&output.stderr)
            ));
        }
        Ok(out.to_string_lossy().into_owned())
    }

    #[cfg(target_arch = "wasm32")]
    pub fn link(&self) -> std::result::Result<String, String> {
        Err(
            "the implementation comes from a static library, which has to be linked — the browser \
             omc has no linker. Provide it as a `Library` built with \
             `clang --target=wasm32-wasip1 -fPIC -shared -Wl,--export-all`"
                .to_string(),
        )
    }
}

/// The model's `Include` annotations, and what it takes to build them: host C source
/// the C target compiles into the simulation executable. Built only once a symbol
/// turns out to be missing from every library — an `Include` most often just declares
/// what a `Library` defines, and a header-only unit would produce nothing to load.
#[derive(Clone, Default)]
pub struct ExtIncludes {
    pub sources: Vec<String>,
    /// `IncludeDirectory` annotations, already `-I"…"` strings.
    pub include_dirs: Vec<String>,
    /// The platform libraries the wrappers call into: a path or a bare soname.
    pub libs: Vec<String>,
    /// System libraries a wasm build stands in for: what this unit's code calls
    /// when it serves the functions instead. Linked if the platform has them.
    pub system_libs: Vec<String>,
    /// The model's static archives, in link order: this source is what references
    /// their members, so linking them anywhere else pulls in nothing.
    pub archives: Vec<String>,
    /// The `external "C"` functions, forced undefined so an archive member only they
    /// define is pulled in too.
    pub symbols: Vec<String>,
    pub ccompiler: String,
    pub cflags: String,
    pub dllext: String,
    /// Names the object after the model, as the C target does.
    pub prefix: String,
    /// The externals the sources wrap ([`EXT_REC_PREFIX`]): the unit is built for
    /// them even where a library defines the symbol.
    pub record_wrapped: Vec<String>,
}

/// A built `Include` unit: the library to load, and why its wrappers did not
/// compile — which is what explains a symbol still missing from it.
#[derive(Clone)]
pub struct Built {
    pub path: String,
    pub note: Option<String>,
}

impl ExtIncludes {
    /// Build the sources into a host shared library and return its path. Per-process
    /// temp directory: it stays mapped as long as the model can be resimulated.
    /// Built once, so the run reuses what the compile phase built.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn compile(&self, missing: &[ExtCallSig]) -> std::result::Result<Built, String> {
        use std::sync::{LazyLock, Mutex};
        static COMPILED: LazyLock<Mutex<std::collections::HashMap<String, std::result::Result<Built, String>>>> =
            LazyLock::new(|| Mutex::new(std::collections::HashMap::new()));
        let key = format!(
            "{}\n{}\n{}\n{}\n{}\n{}",
            self.prefix,
            self.cflags,
            self.include_dirs.join(" "),
            self.archives.join(" "),
            self.sources.join("\n"),
            missing.iter().map(|s| &*s.name).collect::<Vec<_>>().join(" ")
        );
        let cached = COMPILED.lock().unwrap().get(&key).cloned();
        match cached {
            Some(r) => r,
            None => {
                let r = self.compile_uncached(missing);
                COMPILED.lock().unwrap().insert(key, r.clone());
                r
            }
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn compile_uncached(&self, missing: &[ExtCallSig]) -> std::result::Result<Built, String> {
        let wrappers = ext_wrappers(missing);
        match self.build(&wrappers) {
            // Keep why they did not compile: it explains a symbol still missing.
            Err(e) if !wrappers.is_empty() => self
                .build("")
                .map(|path| Built {
                    path,
                    note: Some(e.clone()),
                })
                .map_err(|_| e),
            r => r.map(|path| Built { path, note: None }),
        }
    }

    /// Retry without the archives: a non-PIC member cannot go into a shared object,
    /// and the unit is then short only the archive's symbols.
    #[cfg(not(target_arch = "wasm32"))]
    fn build(&self, wrappers: &str) -> std::result::Result<String, String> {
        match self.build_with(wrappers, true) {
            Err(e) if !self.system_libs.is_empty() => self.build_with(wrappers, false).map_err(|_| e),
            r => r,
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn build_with(&self, wrappers: &str, system: bool) -> std::result::Result<String, String> {
        match self.compile_tu(wrappers, true, system) {
            Err(e) if !self.archives.is_empty() => self.compile_tu(wrappers, false, system).map_err(|_| e),
            r => r,
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn compile_tu(&self, wrappers: &str, archives: bool, system: bool) -> std::result::Result<String, String> {
        use std::process::Command;
        let dir = std::env::temp_dir().join(format!("om-extc-{}", std::process::id()));
        std::fs::create_dir_all(&dir).map_err(|e| format!("cannot create {}: {e}", dir.display()))?;
        // The fallback build must not be handed the path it just failed to load.
        let stem = match (wrappers.is_empty(), archives) {
            (false, true) => "includes",
            (true, true) => "includes_exports",
            (false, false) => "includes_nolibs",
            (true, false) => "includes_exports_nolibs",
        };
        let tu = dir.join(format!("{}_{stem}.c", self.prefix));
        let out = dir.join(format!("{}_{stem}{}", self.prefix, self.dllext));
        std::fs::write(
            &tu,
            [INCLUDE_PREAMBLE, &self.sources.join("\n"), "\n", wrappers].concat(),
        )
        .map_err(|e| format!("cannot write {}: {e}", tu.display()))?;

        let mut cmd = Command::new(&self.ccompiler);
        cmd.args(["-shared", "-fPIC", "-O1"]);
        cmd.args(split_cflags(&self.cflags));
        // Compiled in a temporary directory, so `#include "x.h"` needs the model's own.
        if let Ok(cwd) = std::env::current_dir() {
            cmd.arg("-I").arg(cwd);
        }
        for dir in omc_c_include_dirs() {
            cmd.arg("-I").arg(dir);
        }
        for inc in &self.include_dirs {
            cmd.arg(inc.trim_matches('"'));
        }
        if archives {
            for sym in &self.symbols {
                cmd.arg(format!("-Wl,-u,{sym}"));
            }
        }
        cmd.arg("-o").arg(&out).arg(&tu);
        if archives {
            cmd.args(&self.archives);
        }
        // A system soname goes back to `-l<name>`: the linker then also accepts a
        // `lib<name>.a`, which is all glibc 2.34+ has for `pthread`.
        let (prefix, suffix) = (std::env::consts::DLL_PREFIX, std::env::consts::DLL_SUFFIX);
        let system_libs = self.system_libs.iter().filter(|_| system);
        for lib in self.libs.iter().chain(system_libs) {
            if lib.contains(['/', '\\']) {
                cmd.arg(lib);
            } else if let Some(name) = lib.strip_prefix(prefix).and_then(|l| l.strip_suffix(suffix)) {
                cmd.arg(format!("-l{name}"));
            } else {
                cmd.arg(format!("-l:{lib}"));
            }
        }
        let output = cmd.output().map_err(|e| {
            format!(
                "`{}` could not be run to compile the `Include` C sources: {e}",
                self.ccompiler
            )
        })?;
        if !output.status.success() {
            return Err(format!(
                "the `Include` C sources did not compile:\n{}\n{}",
                command_line(&cmd),
                String::from_utf8_lossy(&output.stderr)
            ));
        }
        let _ = std::fs::remove_file(&tu);
        Ok(out.to_string_lossy().into_owned())
    }

    #[cfg(target_arch = "wasm32")]
    pub fn compile(&self, _missing: &[ExtCallSig]) -> std::result::Result<Built, String> {
        Err(
            "the implementation comes from an `Include` annotation with C source, which has to be \
             compiled — the browser omc has no compiler. Provide it as a `Library` built with \
             `clang --target=wasm32-wasip1 -fPIC -shared -Wl,--export-all`"
                .to_string(),
        )
    }
}

/// A header-only `Include` may declare every function `static`, exporting nothing;
/// a wrapper handing back the address needs no prototype and reaches it anyway.
pub const EXT_ADDR_PREFIX: &str = "omc_ext_addr_";

/// Calling through the unit is what the C target does: with the declaration in
/// scope the compiler converts each argument to what the callee really takes
/// (`ExternalMedia`'s `setState_ph` declares a `double` for a Modelica `Integer`).
pub const EXT_CALL_PREFIX: &str = "omc_ext_call_";

/// A struct an `Include` defines may order its members differently from the
/// record (MLS 3.7, section 12.9.1.3). This wrapper takes the declaration-order
/// structs the hosts marshal and converts them by member name, so it is called
/// in place of the symbol.
pub const EXT_REC_PREFIX: &str = "omc_ext_rec_";

/// Prologue of a translation unit built from `Include` C sources. `size_t` is the
/// specification's array-dimension type (the C code's `SIMEXTARGSIZE`), so the
/// sources cannot spell their own prototypes without it. Nothing else belongs
/// here — a source needing more gets it from `--cflags` as `-include`. Not
/// `openmodelica.h`: the C target adds it, but it reaches `setjmp.h`, which does
/// not compile for wasm32-wasip1.
pub const INCLUDE_PREAMBLE: &str = "#include <stddef.h> /* the spec's array-dimension type */\n";

/// One wrapper per function still to be found. Taking the address of a function
/// the sources never declare does not compile, so the caller falls back to the
/// unit without these.
pub fn ext_wrappers(sigs: &[ExtCallSig]) -> String {
    let mut out = String::new();
    for sig in sigs {
        let name = &sig.name;
        // C's `extFunDef`.
        if sig.declare {
            if let Some(decl) = ext_prototype(sig) {
                out.push_str(&decl);
            }
        }
        match ext_call_wrapper(sig) {
            // A macro has no address to hand back.
            Some(call) => out.push_str(&format!("{call}#ifndef {name}\n{}#endif\n", ext_addr_wrapper(name))),
            None => out.push_str(&ext_addr_wrapper(name)),
        }
    }
    out
}

fn ext_addr_wrapper(name: &str) -> String {
    format!("void (*{EXT_ADDR_PREFIX}{name}(void))(void) {{ return (void (*)(void)) {name}; }}\n")
}

/// `extern T f(A, …);` in the types [`ext_call_wrapper`] hands the call.
fn ext_prototype(sig: &ExtCallSig) -> Option<String> {
    let params = ext_param_types(sig)?.join(", ");
    let ret = match &sig.ret {
        Some(ty) => ext_c_type(ty)?.to_owned(),
        None => "void".to_owned(),
    };
    Some(format!(
        "extern {ret} {}({});\n",
        sig.name,
        if params.is_empty() { "void".to_owned() } else { params }
    ))
}

/// Fortran passes everything by reference, and so does an `_Out_` or protected C
/// scalar; an array or record is a pointer either way.
pub fn ext_param_types(sig: &ExtCallSig) -> Option<Vec<String>> {
    let byref = sig.lang == crate::sig::ExtLang::Fortran77;
    sig.args
        .iter()
        .enumerate()
        .map(|(j, (ty, is_out))| {
            let ptr = *is_out
                || byref
                || sig.passes_by_ref(j, ty)
                || matches!(ty, crate::sig::SigTy::Array { .. } | crate::sig::SigTy::Record { .. });
            Some(format!("{}{}", ext_c_arg_type(ty)?, if ptr { "*" } else { "" }))
        })
        .collect()
}

/// `T omc_ext_call_f(A a0, …) { return f(a0, …); }`. `None` when the result has no
/// C spelling the declaration alone fixes (a record returned by value).
fn ext_call_wrapper(sig: &ExtCallSig) -> Option<String> {
    let params = ext_param_types(sig)?
        .into_iter()
        .enumerate()
        .map(|(i, ty)| format!("{ty} a{i}"))
        .collect::<Vec<_>>()
        .join(", ");
    let args: Vec<String> = (0..sig.args.len()).map(|i| format!("a{i}")).collect();
    let (ret, call) = match &sig.ret {
        Some(ty) => (ext_c_type(ty)?.to_owned(), "return "),
        None => ("void".to_owned(), ""),
    };
    Some(format!(
        "{ret} {EXT_CALL_PREFIX}{}({}) {{ {call}{}({}); }}\n",
        sig.name,
        if params.is_empty() { "void".to_owned() } else { params },
        sig.name,
        args.join(", ")
    ))
}

/// [`ext_c_type`] for an *argument*: a record goes as a `void*`, which converts to
/// whatever struct pointer the callee declares.
fn ext_c_arg_type(ty: &crate::sig::SigTy) -> Option<&'static str> {
    match ty {
        crate::sig::SigTy::Record { .. } => Some("void"),
        other => ext_c_type(other),
    }
}

/// The C type the language specification maps a Modelica type to; an array is its
/// element type, passed by pointer.
pub fn ext_c_type(ty: &crate::sig::SigTy) -> Option<&'static str> {
    use crate::sig::SigTy;
    Some(match ty {
        SigTy::Int | SigTy::Bool => "int",
        SigTy::Real => "double",
        SigTy::Str => "const char*",
        SigTy::Ptr => "void*",
        SigTy::Array { elem, .. } => ext_c_type(elem)?,
        SigTy::Record { .. } | SigTy::Func { .. } => return None,
    })
}

/// The `-I` set the C target's makefile compiles the same source with.
pub fn omc_c_include_dirs() -> [String; 2] {
    let home = openmodelica_util::Settings::getInstallationDirectoryPath()
        .map(|p| p.to_string())
        .unwrap_or_default();
    [format!("{home}/include/omc/c"), format!("{home}/include/omc")]
}

/// `--cflags` split as the makefile's shell splits it, so a quoted `-I` path with
/// spaces stays one argument. Drops the make variables it is written to expand with.
pub fn split_cflags(cflags: &str) -> Vec<String> {
    let mut args: Vec<String> = Vec::new();
    let mut cur = String::new();
    let mut started = false;
    let mut quote: Option<char> = None;
    for c in cflags.chars() {
        match c {
            '"' | '\'' if quote == Some(c) => quote = None,
            '"' | '\'' if quote.is_none() => {
                quote = Some(c);
                started = true;
            }
            _ if c.is_whitespace() && quote.is_none() => {
                if started {
                    args.push(std::mem::take(&mut cur));
                    started = false;
                }
            }
            _ => {
                cur.push(c);
                started = true;
            }
        }
    }
    if started {
        args.push(cur);
    }
    args.retain(|f| !f.starts_with("${") && !f.starts_with("$("));
    args
}

/// The preprocessor options in `--cflags`, without the host code-generation flags
/// a wasm target rejects.
pub fn cflags_cpp_args(cflags: &str) -> Vec<String> {
    const OPTS: [&str; 4] = ["-I", "-isystem", "-D", "-include"];
    let args = split_cflags(cflags);
    let mut out = Vec::new();
    let mut it = args.into_iter();
    while let Some(a) = it.next() {
        if OPTS.contains(&&*a) {
            if let Some(v) = it.next() {
                out.push(a);
                out.push(v);
            }
        } else if OPTS.iter().any(|o| a.starts_with(o)) {
            out.push(a);
        }
    }
    out
}

/// The command as a shell would have been given it, for an error to show.
#[cfg(not(target_arch = "wasm32"))]
pub fn command_line(cmd: &std::process::Command) -> String {
    std::iter::once(cmd.get_program())
        .chain(cmd.get_args())
        .map(|a| {
            let a = a.to_string_lossy();
            if a.contains(char::is_whitespace) {
                format!("\"{a}\"")
            } else {
                a.into_owned()
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// A user-settable parameter (an editable initial condition): display name, unit,
/// and `SimData` slot so an `-override=name=value` can write it.
#[derive(Clone)]
pub struct EditableParam {
    pub name: String,
    pub comment: String,
    pub unit: String,
    /// The unit it is preferably shown and typed in, a display unit of `unit`.
    pub display_unit: String,
    /// FMI's `relativeQuantity`: a difference in the unit, so a conversion to a
    /// display unit scales it but adds no offset.
    pub relative_quantity: bool,
    pub off: u32,
    pub wty: WTy,
    /// A state's start value (vs. a plain parameter): overridden after `functionInitStartValues`.
    pub is_start: bool,
    /// A Boolean quantity: reads an `-override` value C's `read_value_bool` way.
    pub is_bool: bool,
    /// A String quantity: `off` holds a runtime-String handle, so an `-override`
    /// value is assigned as bytes rather than read as a number.
    pub is_string: bool,
    /// Enumeration literal names (1-based index → name), empty for non-enum.
    pub enum_names: Vec<String>,
}

#[cfg(feature = "jit")]
static SINGLE_THREADED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// The largest function body in a wasm module and the size of its code; see
/// `sim_runtime::select_engine_for`. Walks the code section's length prefixes
/// only. An unparsable module reports 0 and leaves the compiler to report the
/// real problem.
pub fn code_size(wasm: &[u8]) -> (usize, usize) {
    fn uleb(b: &[u8], i: &mut usize) -> Option<usize> {
        let (mut v, mut shift) = (0usize, 0u32);
        loop {
            let byte = *b.get(*i)?;
            *i += 1;
            v |= ((byte & 0x7f) as usize) << shift;
            if byte & 0x80 == 0 {
                return Some(v);
            }
            shift += 7;
            if shift > 63 {
                return None;
            }
        }
    }
    fn scan(wasm: &[u8]) -> Option<(usize, usize)> {
        let mut i = 8; // magic + version
        while i < wasm.len() {
            let id = *wasm.get(i)?;
            i += 1;
            let size = uleb(wasm, &mut i)?;
            if id != 10 {
                i = i.checked_add(size)?;
                continue;
            }
            let mut max = 0;
            let n = uleb(wasm, &mut i)?;
            for _ in 0..n {
                let body = uleb(wasm, &mut i)?;
                max = max.max(body);
                i = i.checked_add(body)?;
            }
            return Some((max, size));
        }
        Some((0, 0))
    }
    scan(wasm).unwrap_or((0, 0))
}

/// Set from `-n`: one processor means no parallel module compilation. Library
/// testing runs many omc processes at once with `-n=1`, each under a limit on
/// its address space.
#[cfg(feature = "jit")]
pub fn set_single_threaded(on: bool) {
    SINGLE_THREADED.store(on, std::sync::atomic::Ordering::Relaxed);
}

#[cfg(feature = "jit")]
pub fn single_threaded() -> bool {
    SINGLE_THREADED.load(std::sync::atomic::Ordering::Relaxed)
}
