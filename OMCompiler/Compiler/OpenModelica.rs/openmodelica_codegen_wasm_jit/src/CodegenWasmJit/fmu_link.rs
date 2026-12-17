//! Links the binary of an FMU of `--simCodeTarget=cranelift` or `llvm` for one
//! platform with the lld of the installation: the objects of the model, the FMI
//! interface and the runtime libraries of that platform in `lib/<libdir>/omc`.
//! It needs no SDK, and a C compiler only for the code of `Include`
//! annotations, see [`compile_c`]. Linux and macOS resolve the C library
//! when the FMU is loaded; Windows imports it from the DLLs that
//! `share/omc/runtime/c/windows/*.def` describe.

use std::path::{Path, PathBuf};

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
    let installed = super::link::installed_lld(&home);
    let lld = [Some(installed.clone()), option_env!("OMC_LLD").map(str::to_string)]
        .into_iter()
        .flatten()
        .find(|p| Path::new(p).exists())
        .ok_or_else(|| format!("{installed} is missing"))?;
    let mut dirs = vec![format!("{home}/lib/{}/omc", fmu.platform.libdir)];
    if fmu.machine.os == Os::MacOs {
        dirs.push(format!("{home}/lib/universal-apple-darwin/omc"));
    }
    if host {
        dirs.push(format!("{home}/lib/{}/omc", openmodelica_util::Autoconf::triple));
        dirs.extend(
            fmu.libs
                .iter()
                .filter_map(|f| Some(f.trim().replace('"', "").strip_prefix("-L")?.to_string())),
        );
    }
    let find = |name: &str| -> Option<String> {
        dirs.iter()
            .flat_map(|d| {
                [
                    format!("lib{name}.a"),
                    format!("{name}.lib"),
                    format!("{name}_static.lib"),
                ]
                .map(|f| format!("{d}/{f}"))
            })
            .find(|f| Path::new(f).is_file())
    };
    let missing = |name: &str| {
        format!(
            "the {name} library for {} is not in {}; install the OpenModelica build that has the FMU libraries of every platform",
            fmu.platform.fmi, dirs[0]
        )
    };
    let mut libs = Vec::new();
    let compat: &[&str] = if fmu.machine.os == Os::Windows {
        &["SimulationRuntimeFMICompat"]
    } else {
        &[]
    };
    for name in RUNTIME.iter().chain(compat) {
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
    let out = fmu.out.to_string_lossy().to_string();
    let file_name = format!("{}{}", fmu.model_id, fmu.platform.ext);
    match fmu.machine.os {
        Os::Linux => {
            let script = tmp.join(format!("{}.ver", fmu.model_id));
            let globals: String = fmu.apis.iter().map(|a| format!("{a}*; ")).collect();
            std::fs::write(&script, format!("{{ global: {globals}local: *; }};\n")).map_err(|e| e.to_string())?;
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
            args.extend(fmu.objects.iter().cloned());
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
                    .find(|f| Path::new(f).is_file()),
            );
            args.push("--end-group".into());
            args.extend(c_library_stubs(&lld, fmu.machine.arch)?);
        }
        Os::MacOs => {
            let tbd = tmp.join("libSystem.tbd");
            std::fs::write(&tbd, LIB_SYSTEM_TBD).map_err(|e| e.to_string())?;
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
            args.extend(fmu.objects.iter().cloned());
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
            args.extend(fmu.objects.iter().cloned());
            args.extend(libs.into_iter().map(|l| match l.strip_prefix("-l") {
                Some(name) => format!("{name}.lib"),
                None => l,
            }));
            args.extend(dirs.iter().map(|d| format!("/libpath:{d}")));
            args.extend(windows_import_libs(&lld, &home, machine)?);
            args.extend(windows_oldnames(&home)?);
        }
    }
    if let Some(dir) = fmu.out.parent() {
        std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    }
    let rsp = tmp.join(format!("{}.{}.rsp", fmu.model_id, fmu.platform.fmi));
    let (flavor, rest) = args.split_at(2);
    std::fs::write(&rsp, rest.iter().map(|a| quote(a)).collect::<Vec<_>>().join("\n")).map_err(|e| e.to_string())?;
    let run = std::process::Command::new(&lld)
        .args(flavor)
        .arg(format!("@{}", rsp.display()))
        .output()
        .map_err(|e| format!("{lld}: {e}"))?;
    if !run.status.success() {
        return Err(format!(
            "{lld} {} @{}:\n{}{}",
            flavor.join(" "),
            rsp.display(),
            String::from_utf8_lossy(&run.stdout),
            String::from_utf8_lossy(&run.stderr)
        ));
    }
    Ok(())
}

/// Compiles `source`, C code of the model, to an object for `platform`: with
/// `host_cc`, the C compiler and `cflags` of the model, for the platform omc
/// runs on, else with the cross compiler of the platform in PATH.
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
    let dir = std::env::temp_dir().join(format!("omc-fmu-link-{}", std::process::id()));
    std::fs::create_dir_all(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    Ok(dir)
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
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let empty = dir.join("empty.o");
    let format = match arch {
        Arch::X86_64 => object::Architecture::X86_64,
        Arch::Aarch64 => object::Architecture::Aarch64,
    };
    let bytes = Object::new(object::BinaryFormat::Elf, format, object::Endianness::Little)
        .write()
        .map_err(|e| e.to_string())?;
    std::fs::write(&empty, bytes).map_err(|e| e.to_string())?;
    let mut stubs = Vec::new();
    for soname in ["libm.so.6", "libpthread.so.0", "libdl.so.2", "libc.so.6"] {
        let stub = dir.join(soname);
        if !stub.exists() {
            let run = std::process::Command::new(lld)
                .args(["-flavor", "gnu", "-shared", "-soname", soname, "-o"])
                .arg(&stub)
                .arg(&empty)
                .output()
                .map_err(|e| format!("{lld}: {e}"))?;
            if !run.status.success() {
                return Err(String::from_utf8_lossy(&run.stderr).to_string());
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
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let mut libs = Vec::new();
    for dll in WINDOWS_DLLS {
        let def = format!("{home}/share/omc/runtime/c/windows/{dll}.def");
        let lib = dir.join(format!("{dll}.lib"));
        if !lib.exists() {
            let run = std::process::Command::new(lld)
                .args(["-flavor", "link", "/lib", "/nologo"])
                .arg(format!("/machine:{machine}"))
                .arg(format!("/def:{def}"))
                .arg(format!("/out:{}", lib.display()))
                .output()
                .map_err(|e| format!("{lld}: {e}"))?;
            if !run.status.success() {
                return Err(format!("{def}: {}", String::from_utf8_lossy(&run.stderr)));
            }
        }
        libs.push(lib.to_string_lossy().to_string());
    }
    Ok(libs)
}

/// The aliases of oldnames.lib, e.g. of `mkdir` for `_mkdir`, as lld options.
fn windows_oldnames(home: &str) -> Result<Vec<String>, String> {
    let file = format!("{home}/share/omc/runtime/c/windows/oldnames.txt");
    let text = std::fs::read_to_string(&file).map_err(|e| format!("{file}: {e}"))?;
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
    let _ = std::fs::remove_dir_all(std::env::temp_dir().join(format!("omc-fmu-link-{}", std::process::id())));
}
