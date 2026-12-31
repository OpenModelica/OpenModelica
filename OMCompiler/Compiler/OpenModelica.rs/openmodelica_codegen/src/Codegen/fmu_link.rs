//! Links the binary of an FMU of `--simCodeTarget=cranelift` or `llvm` for one
//! platform with the lld of the installation: the objects of the model, the FMI
//! interface and the runtime libraries of that platform in `lib/<libdir>/omc`.
//! It needs no SDK, and a C compiler only for the code of `Include`
//! annotations, see [`compile_c`]. Linux, FreeBSD and macOS resolve the C library
//! when the FMU is loaded; Windows imports it from the DLLs that
//! `share/omc/runtime/c/windows/*.def` describe. The shared libraries of
//! external functions go into the FMU, see [`copy_dependencies`].

use std::path::{Path, PathBuf};

use openmodelica_wasi::fs;

use super::machine::{Arch, Machine, Os};
use super::platform::Platform;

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

/// ModelicaUtilities, which shared libraries of the model call.
const UTILITIES: &[&str] = &[
    "Modelica*Message",
    "Modelica*Warning",
    "Modelica*Error",
    "ModelicaAllocateString*",
    "ModelicaDuplicateString*",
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

/// The OpenBLAS of the installation has these; macOS has them in Accelerate.
const LAPACK: &[&str] = &["lapack", "blas", "openblas"];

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
    let mut runtime_dirs = runtime_dirs(&home, fmu.platform, fmu.machine.os);
    let (dirs, externals) = library_flags(fmu.libs);
    let mut dirs: Vec<String> = dirs.iter().map(|d| absolute(d)).collect();
    if host {
        runtime_dirs.push(format!("{home}/lib/{}/omc", openmodelica_util::Autoconf::triple));
        // The DLLs of a Windows installation.
        runtime_dirs.push(format!("{home}/bin"));
    } else {
        dirs = platform_dirs(&dirs, fmu.platform, &home);
    }
    dirs.extend(runtime_dirs.iter().cloned());
    let tmp = scratch_dir()?;
    let find = |name: &str| {
        find_library(&runtime_dirs, name).ok_or_else(|| {
            format!(
                "the {name} library for {} is not in {}; install the OpenModelica build that has the FMU libraries of every platform",
                fmu.platform.fmi, runtime_dirs[0]
            )
        })
    };
    let mut libs = Vec::new();
    for name in runtime(fmu.machine.os) {
        libs.push(find(name)?);
    }
    let mut shared = Vec::new();
    let mut only_lapack = true;
    for lib in externals {
        if SYSTEM.contains(&lib.as_str()) {
            continue;
        }
        if MODELICA.contains(&lib.as_str()) {
            libs.push(find(&lib)?);
            continue;
        }
        let file = match Path::new(&lib).is_absolute() {
            true => host.then(|| lib.clone()),
            false => find_external(&dirs, fmu.machine, &lib),
        };
        let file = match file {
            None if LAPACK.contains(&lib.as_str()) => find_lapack(&dirs, fmu.machine.os, &tmp)?,
            file => file,
        };
        match file {
            Some(file) if is_shared(&file) => {
                only_lapack &= LAPACK.contains(&lib.as_str());
                shared.push(file);
            }
            Some(file) => libs.push(file),
            // Of the system.
            None if host => libs.push(format!("-l{lib}")),
            None => {
                return Err(format!(
                    "the external library {lib} is not in the library directories of the model for {} ({})",
                    fmu.platform.fmi2,
                    dirs.join(", ")
                ));
            }
        }
    }
    let depends = openmodelica_util::Flags::getConfigString(openmodelica_util::Flags::FMU_RUNTIME_DEPENDS.clone())
        .map_err(|_| "no --fmuRuntimeDepends".to_string())?;
    // Without a copy in the FMU, the libraries are where they are now.
    let mut rpaths: Vec<&str> = Vec::new();
    if host && depends.as_str() == "none" {
        rpaths.extend(shared.iter().filter_map(|f| Path::new(f).parent()?.to_str()));
        rpaths.dedup();
    }
    let mut args: Vec<String> = Vec::new();
    let out = absolute(&fmu.out.to_string_lossy());
    let objects: Vec<String> = fmu.objects.iter().map(|o| absolute(o)).collect();
    let file_name = format!("{}{}", fmu.model_id, fmu.platform.ext);
    match fmu.machine.os {
        os @ (Os::Linux | Os::FreeBsd) => {
            let script = tmp.join(format!("{}.ver", fmu.model_id));
            let apis = fmu.apis.iter().map(|a| format!("{a}*; "));
            let globals: String = apis.chain(UTILITIES.iter().map(|u| format!("{u}; "))).collect();
            write(&script, format!("{{ global: {globals}local: *; }};\n").as_bytes())?;
            args.extend(
                [
                    "-flavor",
                    "gnu",
                    "-shared",
                    // The importer can have functions with the same names.
                    "-Bsymbolic",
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
            if os == Os::FreeBsd {
                args.extend(["-m", "elf_x86_64_fbsd", "-z", "origin"].map(str::to_string));
            }
            args.extend(["-soname".into(), file_name.clone(), "-o".into(), out.clone()]);
            args.push(format!("--version-script={}", script.display()));
            // DT_RPATH: unlike DT_RUNPATH, it also finds what an external library needs.
            args.push("--disable-new-dtags".into());
            for dir in ["$ORIGIN"].iter().chain(&rpaths) {
                args.extend(["-rpath".into(), dir.to_string()]);
            }
            for api in fmu.apis {
                args.extend(["-u".into(), entry(api).to_string()]);
            }
            args.extend(["-u".into(), "ModelicaError".into()]);
            args.extend(objects.iter().cloned());
            // As a C compiler driver: the directories of the model, then those of the system.
            #[cfg(not(target_arch = "wasm32"))]
            if host {
                args.extend(
                    dirs.iter()
                        .cloned()
                        .chain(super::link::elf_library_dirs())
                        .map(|d| format!("-L{d}")),
                );
            }
            args.push("--start-group".into());
            args.extend(libs);
            // -l: and not a path, which the FMU would name if the library has no SONAME.
            args.push("-L/".into());
            // The FMU runtime has the part of LAPACK that it uses, often enough for the
            // model. Another external library can need the rest.
            if only_lapack {
                args.push("--as-needed".into());
            }
            args.extend(shared.iter().map(|f| format!("-l:{f}")));
            args.push("--no-as-needed".into());
            // The functions of a 128-bit long double, for SUNDIALS on aarch64.
            args.extend(find_library(&runtime_dirs, "gcc_fmu"));
            args.push("--end-group".into());
            args.extend(c_library_stubs(&lld, fmu.machine)?);
        }
        Os::MacOs => {
            let tbd = tmp.join("libSystem.tbd");
            write(&tbd, tbd_file("/usr/lib/libSystem.B.dylib", &[]).as_bytes())?;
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
            for dir in ["@loader_path"].iter().chain(&rpaths) {
                args.extend(["-rpath".into(), dir.to_string()]);
            }
            for api in fmu.apis {
                args.extend(["-exported_symbol".into(), format!("_{api}*")]);
                args.extend(["-u".into(), format!("_{}", entry(api))]);
            }
            for utility in UTILITIES {
                args.extend(["-exported_symbol".into(), format!("_{utility}")]);
            }
            args.extend(["-u".into(), "_ModelicaError".into()]);
            args.extend(objects.iter().cloned());
            args.extend(libs);
            for dylib in &shared {
                args.push(relocatable_dylib(dylib, fmu.machine.arch, &tmp)?);
            }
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
            for dll in &shared {
                args.push(dll_import_lib(&lld, dll, machine)?);
            }
            args.extend(runtime_dirs.iter().chain(&dirs).map(|d| format!("/libpath:{d}")));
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
    match depends.as_str() {
        "none" => Ok(()),
        depends => copy_dependencies(&out, &dirs, host && depends == "all"),
    }
}

/// The directories and the names, or absolute paths, of the library flags of
/// a model: `-Ldir` and `-lname`, or `/LIBPATH:dir` and `name.lib` for MSVC.
fn library_flags(flags: &[String]) -> (Vec<String>, Vec<String>) {
    let (mut dirs, mut libs) = (Vec::new(), Vec::new());
    for flag in flags {
        let flag = flag.trim().replace('"', "");
        // ModelicaMatIO of an FMU has no HDF5, and the options of the host's
        // linker are not for this one.
        if flag.is_empty() || flag.starts_with("-Wl,") || flag == openmodelica_util::Autoconf::hdf5Libs {
            continue;
        }
        let libpath = flag.get(..9).filter(|p| p.eq_ignore_ascii_case("/libpath:"));
        if let Some(dir) = flag.strip_prefix("-L").or(libpath.map(|_| &flag[9..])) {
            dirs.push(dir.trim_end_matches('/').to_string());
        } else if Path::new(&flag).is_absolute() {
            libs.push(flag);
        } else {
            let name = flag.strip_prefix("-l").or(flag.strip_suffix(".lib")).unwrap_or(&flag);
            libs.push(name.to_string());
        }
    }
    (dirs, libs)
}

/// The library directories of the model for `platform`, from those for the
/// platform omc runs on: the ones named after `platform`, e.g.
/// `Resources/Library/win64`, before the ones that are for no platform. The
/// installation only has libraries for the platform omc runs on.
fn platform_dirs(dirs: &[String], platform: &Platform, home: &str) -> Vec<String> {
    let (mut named, mut others) = (Vec::new(), Vec::new());
    for dir in dirs.iter().map(Path::new).filter(|d| !d.starts_with(home)) {
        let name = dir.file_name().and_then(|n| n.to_str()).unwrap_or_default();
        let root = match super::platform::is_library_dir(name) {
            true => dir.parent().unwrap_or(dir),
            false => dir,
        };
        named.extend(platform.library_dirs.iter().map(|n| root.join(n)));
        if root == dir {
            others.push(dir.to_path_buf());
        }
    }
    let mut out: Vec<String> = Vec::new();
    for dir in named.into_iter().chain(others) {
        let dir = dir.to_string_lossy().into_owned();
        if fs::is_dir(&dir) && !out.contains(&dir) {
            out.push(dir);
        }
    }
    out
}

/// The file of the external library `name`: a static one, which the FMU then
/// contains, before a shared one.
fn find_external(dirs: &[String], machine: Machine, name: &str) -> Option<String> {
    let files = match machine.os {
        Os::Linux | Os::FreeBsd => vec![format!("lib{name}.a"), format!("lib{name}.so")],
        Os::MacOs => vec![format!("lib{name}.a"), format!("lib{name}.dylib")],
        Os::Windows => vec![
            format!("{name}.lib"),
            format!("{name}.dll"),
            format!("lib{name}.dll"),
            format!("lib{name}.a"),
        ],
    };
    dirs.iter()
        .flat_map(|d| files.iter().map(move |f| format!("{d}/{f}")))
        .find(|f| fs::is_file(f) && is_for(f, machine.arch))
}

/// The LAPACK for a model that has none in its library directories.
fn find_lapack(dirs: &[String], os: Os, tmp: &Path) -> Result<Option<String>, String> {
    let file = match os {
        Os::Linux | Os::FreeBsd => "libopenblas.so.0",
        Os::Windows => "libopenblas.dll",
        Os::MacOs => {
            let tbd = tmp.join("Accelerate.tbd");
            let name = "/System/Library/Frameworks/Accelerate.framework/Versions/A/Accelerate";
            write(&tbd, tbd_file(name, &[]).as_bytes())?;
            return Ok(Some(tbd.to_string_lossy().into_owned()));
        }
    };
    Ok(dirs.iter().map(|d| format!("{d}/{file}")).find(|f| available(f)))
}

/// What to link for the library `dylib`, so that the FMU loads it from its run
/// path: a stub, unless the install name of the library is already relative.
fn relocatable_dylib(dylib: &str, arch: Arch, tmp: &Path) -> Result<String, String> {
    use object::read::macho::{FatArch, MachOFatFile32};
    use object::{File, FileKind, NameOrOrdinal, Object};
    let error = |e: object::Error| format!("{dylib}: {e}");
    let image = fs::read(dylib).map_err(|e| format!("{dylib}: {e}"))?;
    let mut slice = image.as_slice();
    if FileKind::parse(slice).map_err(error)? == FileKind::MachOFat32 {
        let fat = MachOFatFile32::parse(slice).map_err(error)?;
        let part = fat.arches().iter().find(|a| a.architecture() == object_arch(arch));
        slice = part.ok_or("no such architecture")?.data(&image[..]).map_err(error)?;
    }
    if install_name(slice).is_none_or(|n| n.starts_with('@')) {
        return Ok(dylib.to_string());
    }
    let file = Path::new(dylib).file_name().and_then(|n| n.to_str()).unwrap_or(dylib);
    let mut symbols = Vec::new();
    for export in File::parse(slice).map_err(error)?.exports().map_err(error)? {
        if let NameOrOrdinal::Name(name) = export.map_err(error)?.name() {
            symbols.push(String::from_utf8_lossy(name).into_owned());
        }
    }
    let tbd = tmp.join(format!("{file}.{arch:?}.tbd"));
    write(&tbd, tbd_file(&format!("@rpath/{file}"), &symbols).as_bytes())?;
    Ok(tbd.to_string_lossy().into_owned())
}

/// `LC_ID_DYLIB` of a 64-bit Mach-O image.
fn install_name(image: &[u8]) -> Option<String> {
    use object::macho::MachHeader64;
    use object::read::macho::{LoadCommandVariant, MachHeader};
    let header = MachHeader64::<object::Endianness>::parse(image, 0).ok()?;
    let endian = header.endian().ok()?;
    let mut commands = header.load_commands(endian, image, 0).ok()?;
    while let Ok(Some(command)) = commands.next() {
        if let Ok(LoadCommandVariant::IdDylib(id)) = command.variant() {
            let name = command.string(endian, id.dylib.name).ok()?;
            return Some(String::from_utf8_lossy(name).into_owned());
        }
    }
    None
}

/// Whether the library `file` has code for `arch`. For macOS, lld leaves out
/// one that has not, without an error.
fn is_for(file: &str, arch: Arch) -> bool {
    use object::read::archive::ArchiveFile;
    use object::read::macho::{FatArch, MachOFatFile32};
    use object::{File, FileKind, Object};
    let Ok(image) = fs::read(file) else {
        return false;
    };
    let image = image.as_slice();
    let archs: Vec<object::Architecture> = match FileKind::parse(image) {
        Ok(FileKind::MachOFat32) => {
            MachOFatFile32::parse(image).map(|f| f.arches().iter().map(FatArch::architecture).collect())
        }
        Ok(FileKind::Archive) => ArchiveFile::parse(image).map(|a| {
            a.members()
                .filter_map(|m| File::parse(m.ok()?.data(image).ok()?).ok())
                .map(|f| f.architecture())
                .take(1)
                .collect()
        }),
        _ => File::parse(image).map(|f| vec![f.architecture()]),
    }
    .unwrap_or_default();
    archs.is_empty() || archs.contains(&object_arch(arch))
}

fn object_arch(arch: Arch) -> object::Architecture {
    match arch {
        Arch::X86_64 => object::Architecture::X86_64,
        Arch::Aarch64 => object::Architecture::Aarch64,
    }
}

fn is_shared(file: &str) -> bool {
    [".so", ".dylib", ".dll"].iter().any(|ext| file.ends_with(ext)) || file.contains(".so.")
}

/// Copies the shared libraries of `dirs` that `binary` needs, and those that
/// they need, next to it (`--fmuRuntimeDepends`). The ones of the system only
/// with `system`.
fn copy_dependencies(binary: &str, dirs: &[String], system: bool) -> Result<(), String> {
    #[cfg(not(target_arch = "wasm32"))]
    let system_dirs = super::link::elf_library_dirs();
    #[cfg(target_arch = "wasm32")]
    let system_dirs: Vec<String> = Vec::new();
    let dirs: Vec<&String> = match system {
        true => dirs.iter().chain(&system_dirs).collect(),
        false => dirs.iter().filter(|d| !system_dirs.contains(d)).collect(),
    };
    let out = Path::new(binary).parent().ok_or("no directory")?;
    let mut copied: Vec<String> = Vec::new();
    let mut pending = vec![binary.to_string()];
    while let Some(file) = pending.pop() {
        let image = read_home_file(&file).map_err(|e| format!("{file}: {e}"))?;
        if file != binary {
            write(&out.join(file.rsplit('/').next().unwrap_or(&file)), &image)?;
        }
        for name in needed(&image) {
            let c_runtime = WINDOWS_DLLS
                .iter()
                .any(|dll| name.eq_ignore_ascii_case(&format!("{dll}.dll")));
            if c_runtime || copied.contains(&name) {
                continue;
            }
            let Some(lib) = dirs.iter().map(|d| format!("{d}/{name}")).find(|f| available(f)) else {
                continue;
            };
            copied.push(name);
            pending.push(lib);
        }
    }
    Ok(())
}

/// The file names of the shared libraries that `image` loads.
fn needed(image: &[u8]) -> Vec<String> {
    use object::Object;
    let Ok(file) = object::File::parse(image) else {
        return Vec::new();
    };
    file.import_libraries()
        .into_iter()
        .flatten()
        .filter_map(|lib| {
            let name = String::from_utf8_lossy(lib.ok()?.name()).into_owned();
            Some(name.rsplit('/').next()?.to_string())
        })
        .collect()
}

/// The FMU platforms that this omc links: those with lld and all the runtime
/// libraries in the installation.
pub fn platforms() -> Vec<&'static str> {
    let Ok(home) = openmodelica_util::Settings::getInstallationDirectoryPath() else {
        return Vec::new();
    };
    if find_lld(&home).is_err() {
        return Vec::new();
    }
    super::platform::PLATFORMS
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
    let ok = run.status.success();
    let mut output = format!(
        "{}{}",
        String::from_utf8_lossy(&run.stdout),
        String::from_utf8_lossy(&run.stderr)
    );
    // The lld of FreeBSD's base system links only ELF and says nothing else.
    if !ok && output.trim().is_empty() {
        output = format!(
            "{lld} cannot link for this platform: {}",
            args[..args.len().min(2)].join(" ")
        );
    }
    Ok(Run { ok, output })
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

/// The paths an argument of lld may name: itself, or what follows `@`, `-l:`,
/// `=` or the `:` of a `/option:`.
#[cfg(target_arch = "wasm32")]
fn named_files(arg: &str) -> Vec<String> {
    let mut paths = vec![arg.to_string()];
    if let Some(p) = arg.strip_prefix('@').or(arg.strip_prefix("-l:")) {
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
    use openmodelica_external_c::{command_line, omc_c_include_dirs, split_cflags};
    let cc = match host_cc {
        Some(cc) => cc.to_string(),
        None => super::platform::cross_compiler(platform).ok_or_else(|| {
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

/// A stub of the macOS library `install_name`. With no symbols, the FMU depends
/// on the library, and `dynamic_lookup` finds its functions when the FMU is loaded.
fn tbd_file(install_name: &str, symbols: &[String]) -> String {
    let targets = "targets: [ x86_64-macos, arm64-macos ]";
    let exports = match symbols {
        [] => String::new(),
        _ => format!("exports:\n  - {targets}\n    symbols: [ '{}' ]\n", symbols.join("', '")),
    };
    format!(
        "--- !tapi-tbd\ntbd-version: 4\n{targets}\ninstall-name: '{install_name}'\ncurrent-version: 1351\n{exports}...\n"
    )
}

/// The functions of FreeBSD's libc.so.7 that have an older version too, as a
/// version script with the default versions. The loader binds a reference
/// without a version to the oldest one, e.g. to the `stat` that fills the
/// `struct stat` of FreeBSD 11.
const FREEBSD_LIBC: &str = "
FBSD_1.1 { __semctl; acl_add_perm; acl_delete_perm; acl_get_perm_np; msgctl; semctl; shmctl; };
FBSD_1.2 { openat; sem_close; sem_destroy; sem_getvalue; sem_init; sem_open; sem_post; sem_timedwait;
  sem_trywait; sem_unlink; sem_wait; setcontext; swapcontext; };
FBSD_1.5 { alphasort; basename; devname; devname_r; dirname; fhstat; fhstatfs; fstat; fstatat; fstatfs;
  fts_children; fts_close; fts_get_clientptr; fts_get_stream; fts_open; fts_read; fts_set;
  fts_set_clientptr; ftw; getdents; getdirentries; getfsstat; getmntinfo; glob; globfree; kevent; lstat;
  mknod; mknodat; nftw; readdir; readdir_r; scandir; stat; statfs; };
FBSD_1.6 { getlogin_r; rand; regcomp; srand; };
FBSD_1.7 { qsort_r; swapoff; };
FBSD_1.8 { getgroups; initgroups; setgroups; timezone; };
";

/// Shared objects named as the C library of the platform, so that the FMU
/// depends on them; its references are resolved when it is loaded. They have
/// only the functions whose version the FMU must name.
fn c_library_stubs(lld: &str, machine: Machine) -> Result<Vec<String>, String> {
    let dir = scratch_dir()?.join(format!("{:?}-{:?}", machine.os, machine.arch));
    fs::create_dir_all(&dir.to_string_lossy()).map_err(|e| e.to_string())?;
    let libraries: &[(&str, &str)] = match machine.os {
        Os::FreeBsd => &[("libm.so.5", ""), ("libthr.so.3", ""), ("libc.so.7", FREEBSD_LIBC)],
        _ => &[
            ("libm.so.6", ""),
            ("libpthread.so.0", ""),
            ("libdl.so.2", ""),
            ("libc.so.6", ""),
        ],
    };
    libraries
        .iter()
        .map(|(soname, versions)| stub(lld, machine.arch, &dir, soname, versions))
        .collect()
}

/// A shared object `soname` with the functions of the version script `versions`.
fn stub(lld: &str, arch: Arch, dir: &Path, soname: &str, versions: &str) -> Result<String, String> {
    use object::write::{Object, StandardSection, Symbol, SymbolSection};
    let path = |ext: &str| dir.join(format!("{soname}{ext}"));
    let out = path("").to_string_lossy().into_owned();
    if fs::is_file(&out) {
        return Ok(out);
    }
    let mut code = Object::new(object::BinaryFormat::Elf, object_arch(arch), object::Endianness::Little);
    let text = code.section_id(StandardSection::Text);
    let nodes = versions.split('}').filter_map(|node| node.split_once('{'));
    for name in nodes.flat_map(|(_, names)| names.split_terminator(';')).map(str::trim) {
        if name.is_empty() {
            continue;
        }
        code.add_symbol(Symbol {
            name: name.as_bytes().to_vec(),
            value: 0,
            size: 0,
            kind: object::SymbolKind::Text,
            scope: object::SymbolScope::Dynamic,
            weak: false,
            section: SymbolSection::Section(text),
            flags: object::SymbolFlags::None,
        });
    }
    let object = path(".o");
    write(&object, &code.write().map_err(|e| e.to_string())?)?;
    let mut args = ["-flavor", "gnu", "-shared", "-soname", soname, "-o"]
        .map(str::to_string)
        .to_vec();
    args.extend([out.clone(), object.to_string_lossy().into_owned()]);
    if !versions.is_empty() {
        let script = path(".ver");
        write(&script, versions.as_bytes())?;
        args.push(format!("--version-script={}", script.display()));
    }
    let run = run_lld(lld, &args)?;
    if run.ok { Ok(out) } else { Err(run.output) }
}

/// The import libraries of the C runtime DLLs, which lld makes from their
/// module-definition files.
fn windows_import_libs(lld: &str, home: &str, machine: &str) -> Result<Vec<String>, String> {
    WINDOWS_DLLS
        .iter()
        .map(|dll| {
            let def = format!("{home}/share/omc/runtime/c/windows/{dll}.def");
            import_lib(lld, dll, &def, machine)
        })
        .collect()
}

/// The import library of the external library `dll`, of its exports.
fn dll_import_lib(lld: &str, dll: &str, machine: &str) -> Result<String, String> {
    let name = Path::new(dll).file_name().and_then(|n| n.to_str()).unwrap_or(dll);
    let image = read_home_file(dll).map_err(|e| format!("{dll}: {e}"))?;
    let text = def_file(name, &image).ok_or_else(|| format!("{dll} is not a DLL"))?;
    let def = scratch_dir()?.join(format!("{name}.def"));
    write(&def, text.as_bytes())?;
    import_lib(lld, name, &def.to_string_lossy(), machine)
}

fn import_lib(lld: &str, name: &str, def: &str, machine: &str) -> Result<String, String> {
    let dir = scratch_dir()?.join(machine);
    fs::create_dir_all(&dir.to_string_lossy()).map_err(|e| e.to_string())?;
    let lib = dir.join(format!("{name}.lib")).to_string_lossy().into_owned();
    if !fs::is_file(&lib) {
        let args = [
            "-flavor".to_string(),
            "link".to_string(),
            "/lib".to_string(),
            "/nologo".to_string(),
            format!("/machine:{machine}"),
            format!("/def:{def}"),
            format!("/out:{lib}"),
        ];
        let run = run_lld(lld, &args)?;
        if !run.ok {
            return Err(format!("{def}: {}", run.output));
        }
    }
    Ok(lib)
}

/// A module-definition file of the C exports of the DLL `image`.
pub(super) fn def_file(dll: &str, image: &[u8]) -> Option<String> {
    use object::read::pe::{PeFile32, PeFile64};
    use object::{NameOrOrdinal, Object};
    fn names<'a>(file: &impl Object<'a>) -> Option<Vec<Vec<u8>>> {
        let exports = file.exports().ok()?;
        Some(
            exports
                .into_iter()
                .filter_map(|e| match e.ok()?.name() {
                    NameOrOrdinal::Name(n) => Some(n.to_vec()),
                    NameOrOrdinal::Ordinal(_) => None,
                })
                .collect(),
        )
    }
    let exports = match object::FileKind::parse(image).ok()? {
        object::FileKind::Pe64 => names(&PeFile64::parse(image).ok()?)?,
        object::FileKind::Pe32 => names(&PeFile32::parse(image).ok()?)?,
        _ => return None,
    };
    let mut def = format!("LIBRARY {dll}\nEXPORTS\n");
    for name in exports {
        let c_name = name.first().is_some_and(|c| c.is_ascii_alphabetic() || *c == b'_')
            && name.iter().all(|c| c.is_ascii_alphanumeric() || *c == b'_');
        if c_name {
            def.push_str("  ");
            def.push_str(std::str::from_utf8(&name).ok()?);
            def.push('\n');
        }
    }
    Some(def)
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn library_flags_of_gcc_and_msvc() {
        let flags = |f: &[&str]| library_flags(&f.iter().map(|s| s.to_string()).collect::<Vec<_>>());
        let expected = (vec!["/a b".to_string()], vec!["foo".to_string()]);
        assert_eq!(flags(&["\"-L/a b/\"", "-Wl,-rpath=\"/a b\"", "-lfoo"]), expected);
        assert_eq!(flags(&["/LIBPATH:\"/a b\"", "foo.lib"]), expected);
    }

    #[test]
    fn library_dirs_of_another_platform() {
        let root = std::env::temp_dir().join(format!("omc-fmu-link-test-{}", std::process::id()));
        let dir = |name: &str| root.join(name).to_string_lossy().into_owned();
        for name in ["linux64", "win64", "darwin64", "home/lib"] {
            std::fs::create_dir_all(dir(name)).unwrap();
        }
        let root_dir = root.to_string_lossy().into_owned();
        let model = [root_dir.clone(), dir("linux64"), dir("linux-x86_64"), dir("home/lib")];
        let dirs = |name: &str| platform_dirs(&model, super::super::platform::lookup(name).unwrap(), &dir("home"));
        let found = ["x86_64-windows", "aarch64-darwin", "aarch64-linux"].map(dirs);
        std::fs::remove_dir_all(&root).unwrap();
        assert_eq!(found[0], [dir("win64"), root_dir.clone()]);
        assert_eq!(found[1], [dir("darwin64"), root_dir.clone()]);
        assert_eq!(found[2], [root_dir]);
    }
}
