//! Links the binary of an FMU of `--simCodeTarget=cranelift` or `llvm` for one
//! platform with the lld of the installation: the objects of the model, the FMI
//! interface and the runtime libraries of that platform in `lib/<libdir>/omc`.
//! It needs no SDK, and a C compiler only for the code of `Include`
//! annotations, see [`compile_c`]. Linux and macOS resolve the C library
//! when the FMU is loaded; Windows imports it from the DLLs that
//! `share/omc/runtime/c/windows/*.def` describe.

use std::path::{Path, PathBuf};

use openmodelica_wasi::fs;

use super::machine::{Arch, Machine, Os};
use super::native_fmu::Platform;

/// The libraries of the FMU runtime, as CMakeLists.txt.in of the FMU links them.
const RUNTIME: &[&str] = &[
    "SimulationRuntimeFMI",
    "sundials_idas",
    "sundials_kinsol",
    "sundials_cvode",
    "sundials_sunlinsolklu",
    "sundials_sunlinsollapackdense",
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
];

/// The libraries of the Modelica Standard Library that the nightly builds for
/// every platform; other libraries exist only for the host.
const MODELICA: &[&str] = &[
    "ModelicaExternalC",
    "ModelicaStandardTables",
    "ModelicaIO",
    "ModelicaMatIO",
    "zlib",
];

const SYSTEM: &[&str] = &["m", "c", "dl", "pthread", "rt"];

/// The C runtime DLLs of a Windows FMU.
const WINDOWS_DLLS: &[&str] = &["ucrtbase", "vcruntime140", "kernel32"];

pub(super) struct Fmu<'a> {
    pub(super) platform: &'static Platform,
    pub(super) machine: Machine,
    pub(super) model_id: &'a str,
    pub(super) objects: &'a [String],
    /// The library flags of the model (`makefileParams.libs`).
    pub(super) libs: &'a [String],
    /// `fmi2`, `fmi3` or both: the C APIs that the FMU exports.
    pub(super) apis: &'a [&'a str],
    pub(super) out: PathBuf,
}

pub(super) fn link(fmu: &Fmu, host: bool) -> Result<(), String> {
    let home = openmodelica_util::Settings::getInstallationDirectoryPath()
        .map_err(|_| "no installation directory".to_string())?
        .to_string();
    let lld = find_lld(&home)?;
    let mut dirs = runtime_dirs(&home, fmu.platform, fmu.machine.os);
    if host {
        dirs.push(format!("{home}/lib/{}/omc", openmodelica_util::Autoconf::triple));
        dirs.extend(
            fmu.libs
                .iter()
                .filter_map(|f| Some(f.trim().replace('"', "").strip_prefix("-L")?.to_string())),
        );
    }
    let find = |name: &str| find_library(&dirs, name);
    let missing = |name: &str| {
        format!(
            "the {name} library for {} is not in {}; install the OpenModelica build that has the FMU libraries of every platform",
            fmu.platform.fmi, dirs[0]
        )
    };
    let mut libs = Vec::new();
    for name in runtime(fmu.machine.os) {
        libs.push(find(name).ok_or_else(|| missing(name))?);
    }
    for flag in fmu.libs {
        let flag = flag.trim().replace('"', "");
        // ModelicaMatIO of an FMU has no HDF5, and the options of the host's
        // linker are not for this one.
        if flag.is_empty() || flag.starts_with("-Wl,") || flag == openmodelica_util::Autoconf::hdf5Libs {
            continue;
        }
        match (flag.strip_prefix("-l"), flag.strip_prefix("-L")) {
            (Some(name), _) if SYSTEM.contains(&name) => {}
            (Some(name), _) if MODELICA.contains(&name) => libs.push(find(name).ok_or_else(|| missing(name))?),
            (Some(name), _) if host => match find(name) {
                Some(lib) => libs.push(lib),
                None => libs.push(flag.clone()),
            },
            (_, Some(_)) => {}
            _ if host && Path::new(&flag).is_absolute() => libs.push(flag.clone()),
            _ => {
                return Err(format!(
                    "the external library {flag} of the model is only available for the platform omc runs on, not for {}",
                    fmu.platform.fmi
                ));
            }
        }
    }
    let tmp = scratch_dir()?;
    let mut args: Vec<String> = Vec::new();
    let out = absolute(&fmu.out.to_string_lossy());
    let objects: Vec<String> = fmu.objects.iter().map(|o| absolute(o)).collect();
    let file_name = format!("{}{}", fmu.model_id, fmu.platform.ext);
    match fmu.machine.os {
        Os::Linux => {
            let script = tmp.join(format!("{}.ver", fmu.model_id));
            let globals: String = fmu.apis.iter().map(|a| format!("{a}*; ")).collect();
            write(&script, format!("{{ global: {globals}local: *; }};\n").as_bytes())?;
            args.extend(
                [
                    "-flavor",
                    "gnu",
                    "-shared",
                    "--eh-frame-hdr",
                    "-z",
                    "relro",
                    "-z",
                    "noexecstack",
                    "--hash-style=gnu",
                    "--build-id",
                    "--gc-sections",
                    "--strip-all",
                ]
                .map(str::to_string),
            );
            args.extend(["-soname".into(), file_name.clone(), "-o".into(), out.clone()]);
            args.push(format!("--version-script={}", script.display()));
            for api in fmu.apis {
                args.extend(["-u".into(), entry(api).to_string()]);
            }
            args.extend(objects.iter().cloned());
            // As a C compiler driver: the directories of the model, then those of the system.
            #[cfg(not(target_arch = "wasm32"))]
            if host {
                args.extend(
                    dirs.iter()
                        .cloned()
                        .chain(super::link::linux_library_dirs())
                        .map(|d| format!("-L{d}")),
                );
            }
            args.push("--start-group".into());
            args.extend(libs);
            // The functions of a 128-bit long double that a C compiler takes
            // from its own library, e.g. for SUNDIALS on aarch64.
            let arch = if fmu.machine.arch == Arch::Aarch64 {
                "aarch64"
            } else {
                "x86_64"
            };
            args.extend(
                [format!("libclang_rt.builtins-{arch}.a"), "libgcc.a".to_string()]
                    .iter()
                    .map(|f| format!("{}/{f}", dirs[0]))
                    .find(|f| available(f)),
            );
            args.push("--end-group".into());
            args.extend(c_library_stubs(&lld, fmu.machine.arch)?);
        }
        Os::MacOs => {
            let tbd = tmp.join("libSystem.tbd");
            write(&tbd, LIB_SYSTEM_TBD.as_bytes())?;
            args.extend(
                [
                    "-flavor",
                    "darwin",
                    "-dylib",
                    "-arch",
                    if fmu.machine.arch == Arch::Aarch64 {
                        "arm64"
                    } else {
                        "x86_64"
                    },
                    // As the runtime libraries of the nightly.
                    "-platform_version",
                    "macos",
                    "13.0",
                    "13.0",
                    "-undefined",
                    "dynamic_lookup",
                    "-dead_strip",
                ]
                .map(str::to_string),
            );
            args.extend([
                "-install_name".into(),
                format!("@rpath/{file_name}"),
                "-o".into(),
                out.clone(),
            ]);
            for api in fmu.apis {
                args.extend(["-exported_symbol".into(), format!("_{api}*")]);
                args.extend(["-u".into(), format!("_{}", entry(api))]);
            }
            args.extend(objects.iter().cloned());
            args.extend(libs);
            args.push(tbd.to_string_lossy().to_string());
        }
        Os::Windows => {
            let machine = if fmu.machine.arch == Arch::Aarch64 {
                "arm64"
            } else {
                "x64"
            };
            args.extend(
                [
                    "-flavor",
                    "link",
                    "/nologo",
                    "/dll",
                    "/noentry",
                    "/nodefaultlib",
                    "/noimplib",
                    "/opt:ref",
                    "/Brepro",
                ]
                .map(str::to_string),
            );
            args.push(format!("/machine:{machine}"));
            args.push(format!("/out:{out}"));
            for api in fmu.apis {
                args.push(format!("/include:{}", entry(api)));
            }
            args.extend(objects.iter().cloned());
            args.extend(libs.into_iter().map(|l| match l.strip_prefix("-l") {
                Some(name) => format!("{name}.lib"),
                None => l,
            }));
            args.extend(dirs.iter().map(|d| format!("/libpath:{d}")));
            args.extend(windows_import_libs(&lld, &home, machine)?);
            args.extend(windows_oldnames(&home)?);
        }
    }
    if let Some(dir) = Path::new(&out).parent() {
        fs::create_dir_all(&dir.to_string_lossy()).map_err(|e| format!("{}: {e}", dir.display()))?;
    }
    let rsp = tmp.join(format!("{}.{}.rsp", fmu.model_id, fmu.platform.fmi));
    let (flavor, rest) = args.split_at(2);
    write(
        &rsp,
        rest.iter().map(|a| quote(a)).collect::<Vec<_>>().join("\n").as_bytes(),
    )?;
    let mut call = flavor.to_vec();
    call.push(format!("@{}", rsp.display()));
    let run = run_lld(&lld, &call)?;
    if !run.ok {
        return Err(format!(
            "{lld} {} @{}:\n{}",
            flavor.join(" "),
            rsp.display(),
            run.output
        ));
    }
    Ok(())
}

/// The FMU platforms that this omc links: those with lld and all the runtime
/// libraries in the installation.
pub(super) fn platforms() -> Vec<&'static str> {
    let Ok(home) = openmodelica_util::Settings::getInstallationDirectoryPath() else {
        return Vec::new();
    };
    if find_lld(&home).is_err() {
        return Vec::new();
    }
    super::native_fmu::PLATFORMS
        .iter()
        .filter(|p| {
            Machine::of_triple(p.triple).is_some_and(|m| {
                let dirs = runtime_dirs(&home, p, m.os);
                runtime(m.os).all(|name| find_library(&dirs, name).is_some())
            })
        })
        .map(|p| p.fmi)
        .collect()
}

fn runtime(os: Os) -> impl Iterator<Item = &'static &'static str> {
    let compat: &[&str] = match os {
        Os::Windows => &["SimulationRuntimeFMICompat"],
        _ => &[],
    };
    RUNTIME.iter().chain(compat)
}

fn runtime_dirs(home: &str, platform: &Platform, os: Os) -> Vec<String> {
    let mut dirs = vec![format!("{home}/lib/{}/omc", platform.libdir)];
    if os == Os::MacOs {
        dirs.push(format!("{home}/lib/universal-apple-darwin/omc"));
    }
    dirs
}

fn find_library(dirs: &[String], name: &str) -> Option<String> {
    dirs.iter()
        .flat_map(|d| {
            [
                format!("lib{name}.a"),
                format!("{name}.lib"),
                format!("{name}_static.lib"),
            ]
            .map(|f| format!("{d}/{f}"))
        })
        .find(|f| available(f))
}

/// `path` relative to the working directory of omc, which a WASI lld does not share.
fn absolute(path: &str) -> String {
    match Path::new(path).is_absolute() {
        true => path.to_string(),
        false => match fs::cwd() {
            Ok(cwd) => format!("{}/{path}", cwd.trim_end_matches('/')),
            Err(_) => path.to_string(),
        },
    }
}

fn write(path: &Path, bytes: &[u8]) -> Result<(), String> {
    fs::write(&path.to_string_lossy(), bytes).map_err(|e| format!("{}: {e}", path.display()))
}

/// What lld printed, and whether it succeeded.
struct Run {
    ok: bool,
    output: String,
}

#[cfg(not(target_arch = "wasm32"))]
fn find_lld(home: &str) -> Result<String, String> {
    let installed = super::link::installed_lld(home);
    [Some(installed.clone()), option_env!("OMC_LLD").map(str::to_string)]
        .into_iter()
        .flatten()
        .find(|p| Path::new(p).exists())
        .ok_or_else(|| format!("{installed} is missing"))
}

#[cfg(not(target_arch = "wasm32"))]
fn run_lld(lld: &str, args: &[String]) -> Result<Run, String> {
    let run = std::process::Command::new(lld)
        .args(args)
        .output()
        .map_err(|e| format!("{lld}: {e}"))?;
    Ok(Run {
        ok: run.status.success(),
        output: format!(
            "{}{}",
            String::from_utf8_lossy(&run.stdout),
            String::from_utf8_lossy(&run.stderr)
        ),
    })
}

#[cfg(not(target_arch = "wasm32"))]
fn read_home_file(path: &str) -> std::io::Result<Vec<u8>> {
    fs::read(path)
}

/// The lld of the page, in a worker, and the files of the installation, which
/// the store of a browser omc does not have. Paths of `home_file` and `has` are
/// relative to the installation directory.
#[cfg(target_arch = "wasm32")]
#[derive(Clone, Copy)]
pub struct LldHost {
    /// The arguments, the installation directory, and the files of the store
    /// that the arguments name ([`pack`]) in; `[ok]` + [`pack`] of what lld
    /// printed and of the files it wrote, out.
    pub run: fn(&[String], &str, &[u8]) -> std::result::Result<Vec<u8>, String>,
    pub home_file: fn(&str) -> Option<Vec<u8>>,
    pub has: fn(&str) -> bool,
}

#[cfg(target_arch = "wasm32")]
thread_local! {
    static LLD: std::cell::Cell<Option<LldHost>> = const { std::cell::Cell::new(None) };
}

#[cfg(target_arch = "wasm32")]
pub fn set_lld(host: LldHost) {
    LLD.set(Some(host));
}

#[cfg(target_arch = "wasm32")]
fn find_lld(_home: &str) -> Result<String, String> {
    match LLD.get() {
        Some(_) => Ok("lld".to_string()),
        None => Err("this omc has no linker".to_string()),
    }
}

#[cfg(target_arch = "wasm32")]
fn home_relative(path: &str) -> Option<String> {
    let home = openmodelica_util::Settings::getInstallationDirectoryPath().ok()?;
    Some(
        path.strip_prefix(home.trim_end_matches('/'))?
            .trim_start_matches('/')
            .to_string(),
    )
}

/// Whether the store or the installation has the file `path`.
#[cfg(target_arch = "wasm32")]
fn available(path: &str) -> bool {
    fs::is_file(path)
        || LLD
            .get()
            .zip(home_relative(path))
            .is_some_and(|(host, rel)| (host.has)(&rel))
}

#[cfg(not(target_arch = "wasm32"))]
fn available(path: &str) -> bool {
    fs::is_file(path)
}

#[cfg(target_arch = "wasm32")]
fn run_lld(_lld: &str, args: &[String]) -> Result<Run, String> {
    let host = LLD.get().ok_or("this omc has no linker")?;
    let home = openmodelica_util::Settings::getInstallationDirectoryPath()
        .map_err(|_| "no installation directory".to_string())?;
    let mut inputs: Vec<(String, Vec<u8>)> = Vec::new();
    let mut pending = args.to_vec();
    while let Some(arg) = pending.pop() {
        for path in named_files(&arg) {
            if inputs.iter().any(|(p, _)| *p == path) {
                continue;
            }
            let Ok(bytes) = fs::read(&path) else { continue };
            if arg.strip_prefix('@') == Some(path.as_str()) {
                let text = String::from_utf8_lossy(&bytes);
                pending.extend(text.lines().map(|l| l.trim_matches('"').to_string()));
            }
            inputs.push((path, bytes));
        }
    }
    let result = (host.run)(args, &home, &pack(&inputs))?;
    let (&ok, rest) = result.split_first().ok_or("lld: no result")?;
    let mut files = unpack(rest)?.into_iter();
    let output = files
        .next()
        .map(|(_, text)| String::from_utf8_lossy(&text).into_owned())
        .unwrap_or_default();
    for (path, bytes) in files {
        if let Some(dir) = Path::new(&path).parent() {
            let _ = fs::create_dir_all(&dir.to_string_lossy());
        }
        fs::write(&path, &bytes).map_err(|e| format!("{path}: {e}"))?;
    }
    Ok(Run { ok: ok != 0, output })
}

/// The paths an argument of lld may name: itself, or what follows `@`, `=` or
/// the `:` of a `/option:`.
#[cfg(target_arch = "wasm32")]
fn named_files(arg: &str) -> Vec<String> {
    let mut paths = vec![arg.to_string()];
    if let Some(p) = arg.strip_prefix('@') {
        paths.push(p.to_string());
    }
    if let Some((_, p)) = arg.split_once('=') {
        paths.push(p.to_string());
    }
    if arg.starts_with('/')
        && let Some((_, p)) = arg.split_once(':')
    {
        paths.push(p.to_string());
    }
    paths.retain(|p| fs::is_file(p));
    paths
}

/// `u32` count, then for each file a `u32` length and the path, a `u32` length
/// and the bytes; little-endian.
#[cfg(target_arch = "wasm32")]
fn pack(files: &[(String, Vec<u8>)]) -> Vec<u8> {
    let mut out = (files.len() as u32).to_le_bytes().to_vec();
    for (path, bytes) in files {
        out.extend((path.len() as u32).to_le_bytes());
        out.extend(path.as_bytes());
        out.extend((bytes.len() as u32).to_le_bytes());
        out.extend(bytes);
    }
    out
}

#[cfg(target_arch = "wasm32")]
fn unpack(mut b: &[u8]) -> Result<Vec<(String, Vec<u8>)>, String> {
    fn take<'a>(b: &mut &'a [u8], n: usize) -> Result<&'a [u8], String> {
        if b.len() < n {
            return Err("lld: truncated result".to_string());
        }
        let (head, rest) = b.split_at(n);
        *b = rest;
        Ok(head)
    }
    let word = |b: &mut &[u8]| -> Result<usize, String> {
        Ok(u32::from_le_bytes(take(b, 4)?.try_into().unwrap_or_default()) as usize)
    };
    let n = word(&mut b)?;
    let mut files = Vec::with_capacity(n);
    for _ in 0..n {
        let len = word(&mut b)?;
        let path = String::from_utf8_lossy(take(&mut b, len)?).into_owned();
        let len = word(&mut b)?;
        files.push((path, take(&mut b, len)?.to_vec()));
    }
    Ok(files)
}

#[cfg(target_arch = "wasm32")]
fn read_home_file(path: &str) -> std::io::Result<Vec<u8>> {
    fs::read(path).or_else(|e| {
        let host = LLD.get().ok_or(e)?;
        home_relative(path)
            .and_then(|rel| (host.home_file)(&rel))
            .ok_or_else(|| std::io::Error::new(std::io::ErrorKind::NotFound, path.to_string()))
    })
}

/// The omc of the browser has no C compiler.
#[cfg(target_arch = "wasm32")]
pub(super) fn compile_c(
    _platform: &'static Platform,
    _os: Os,
    _host_cc: Option<&str>,
    _cflags: &str,
    _include_dirs: &[String],
    _source: &str,
) -> Result<String, String> {
    Err("the omc in the browser has no C compiler".to_string())
}

/// Compiles `source`, C code of the model, to an object for `platform`: with
/// `host_cc`, the C compiler and `cflags` of the model, for the platform omc
/// runs on, else with the cross compiler of the platform in PATH.
#[cfg(not(target_arch = "wasm32"))]
pub(super) fn compile_c(
    platform: &'static Platform,
    os: Os,
    host_cc: Option<&str>,
    cflags: &str,
    include_dirs: &[String],
    source: &str,
) -> Result<String, String> {
    use openmodelica_wasm_jit::model::{command_line, omc_c_include_dirs, split_cflags};
    let cc = match host_cc {
        Some(cc) => cc.to_string(),
        None => super::native_fmu::cross_compiler(platform).ok_or_else(|| {
            let l = platform.libdir;
            format!("no C compiler for it is in PATH ({l}-cc, {l}-gcc or {l}-clang)")
        })?,
    };
    let stem = Path::new(source)
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();
    let out = scratch_dir()?.join(format!("{stem}.{}.o", platform.fmi));
    let mut cmd = std::process::Command::new(&cc);
    cmd.arg("-c")
        .arg(format!("-O{}", super::machine::opt_level()))
        .arg("-fwrapv");
    if os != Os::Windows {
        cmd.arg("-fPIC");
    }
    if host_cc.is_some() {
        cmd.args(split_cflags(cflags));
    }
    for dir in omc_c_include_dirs() {
        cmd.arg("-I").arg(dir);
    }
    for inc in include_dirs {
        cmd.arg(inc.trim_matches('"'));
    }
    cmd.arg("-o").arg(&out).arg(source);
    let run = cmd.output().map_err(|e| format!("{cc}: {e}"))?;
    if !run.status.success() {
        return Err(format!(
            "{}\n{}",
            command_line(&cmd),
            String::from_utf8_lossy(&run.stderr)
        ));
    }
    Ok(out.to_string_lossy().into_owned())
}

/// A function that pulls the object of the FMI C API `api` out of the archive.
fn entry(api: &str) -> &'static str {
    match api {
        "fmi2" => "fmi2Instantiate",
        _ => "fmi3InstantiateModelExchange",
    }
}

fn quote(arg: &str) -> String {
    match arg.contains([' ', '"', '\\']) {
        true => format!("\"{}\"", arg.replace('\\', "\\\\").replace('"', "\\\"")),
        false => arg.to_string(),
    }
}

/// A directory of this process for the files of the links.
fn scratch_dir() -> Result<PathBuf, String> {
    let dir = scratch_root();
    fs::create_dir_all(&dir.to_string_lossy()).map_err(|e| format!("{}: {e}", dir.display()))?;
    Ok(dir)
}

#[cfg(not(target_arch = "wasm32"))]
fn scratch_root() -> PathBuf {
    std::env::temp_dir().join(format!("omc-fmu-link-{}", std::process::id()))
}

#[cfg(target_arch = "wasm32")]
fn scratch_root() -> PathBuf {
    PathBuf::from("/tmp/omc-fmu-link")
}

/// libSystem with no symbols: the FMU depends on it, and `dynamic_lookup`
/// finds its functions when the FMU is loaded.
const LIB_SYSTEM_TBD: &str = "--- !tapi-tbd
tbd-version: 4
targets: [ x86_64-macos, arm64-macos ]
install-name: '/usr/lib/libSystem.B.dylib'
current-version: 1351
...
";

/// Shared objects with no symbols named as the C library of glibc, so that the
/// FMU depends on them; its references are resolved when it is loaded.
fn c_library_stubs(lld: &str, arch: Arch) -> Result<Vec<String>, String> {
    use object::write::Object;
    let dir = scratch_dir()?.join(format!("{arch:?}"));
    fs::create_dir_all(&dir.to_string_lossy()).map_err(|e| e.to_string())?;
    let empty = dir.join("empty.o");
    let format = match arch {
        Arch::X86_64 => object::Architecture::X86_64,
        Arch::Aarch64 => object::Architecture::Aarch64,
    };
    let bytes = Object::new(object::BinaryFormat::Elf, format, object::Endianness::Little)
        .write()
        .map_err(|e| e.to_string())?;
    write(&empty, &bytes)?;
    let mut stubs = Vec::new();
    for soname in ["libm.so.6", "libpthread.so.0", "libdl.so.2", "libc.so.6"] {
        let stub = dir.join(soname);
        if !fs::is_file(&stub.to_string_lossy()) {
            let args = ["-flavor", "gnu", "-shared", "-soname", soname, "-o"]
                .map(str::to_string)
                .into_iter()
                .chain([
                    stub.to_string_lossy().into_owned(),
                    empty.to_string_lossy().into_owned(),
                ])
                .collect::<Vec<_>>();
            let run = run_lld(lld, &args)?;
            if !run.ok {
                return Err(run.output);
            }
        }
        stubs.push(stub.to_string_lossy().to_string());
    }
    Ok(stubs)
}

/// The import libraries of the C runtime DLLs, which lld makes from their
/// module-definition files.
fn windows_import_libs(lld: &str, home: &str, machine: &str) -> Result<Vec<String>, String> {
    let dir = scratch_dir()?.join(machine);
    fs::create_dir_all(&dir.to_string_lossy()).map_err(|e| e.to_string())?;
    let mut libs = Vec::new();
    for dll in WINDOWS_DLLS {
        let def = format!("{home}/share/omc/runtime/c/windows/{dll}.def");
        let lib = dir.join(format!("{dll}.lib"));
        if !fs::is_file(&lib.to_string_lossy()) {
            let args = [
                "-flavor".to_string(),
                "link".to_string(),
                "/lib".to_string(),
                "/nologo".to_string(),
                format!("/machine:{machine}"),
                format!("/def:{def}"),
                format!("/out:{}", lib.display()),
            ];
            let run = run_lld(lld, &args)?;
            if !run.ok {
                return Err(format!("{def}: {}", run.output));
            }
        }
        libs.push(lib.to_string_lossy().to_string());
    }
    Ok(libs)
}

/// The aliases of oldnames.lib, e.g. of `mkdir` for `_mkdir`, as lld options.
fn windows_oldnames(home: &str) -> Result<Vec<String>, String> {
    let file = format!("{home}/share/omc/runtime/c/windows/oldnames.txt");
    let text = read_home_file(&file).map_err(|e| format!("{file}: {e}"))?;
    let text = String::from_utf8_lossy(&text);
    Ok(text
        .lines()
        .filter_map(|l| l.split_once(' '))
        .flat_map(|(name, target)| {
            [
                format!("/alternatename:{name}={target}"),
                format!("/alternatename:__imp_{name}=__imp_{target}"),
            ]
        })
        .collect())
}

/// Removes the files of the links of this process.
pub(super) fn clean_up() {
    let _ = fs::remove_dir_all(&scratch_root().to_string_lossy());
}
