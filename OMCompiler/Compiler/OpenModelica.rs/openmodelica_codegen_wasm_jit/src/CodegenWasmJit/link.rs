//! Links the objects of `--simCodeTarget=cranelift` or `llvm` with the lld of
//! the installation, without the makefile and the C compiler, into the shared
//! library `<model>.so`, `.dylib` or `.dll`, and copies the launcher
//! `omc_launcher` to `<model>`, which runs its `omcDllMain`. A shared library
//! needs no start files. On Linux and macOS it needs no C library at link time;
//! on Windows lld makes the import libraries of the C runtime from the DLLs that
//! omc has loaded. A model with C sources is left to the makefile.

use std::cell::RefCell;
use std::path::{Path, PathBuf};

/// What the makefile of a model links.
pub(super) struct Inputs {
    pub(super) prefix: String,
    pub(super) files: Vec<String>,
    /// The flags of the external libraries.
    pub(super) libs: Vec<String>,
    /// The flags of the runtime libraries.
    pub(super) runtime: String,
}

thread_local! {
    /// The inputs of the model of the last `nativeEquations`.
    static INPUTS: RefCell<Option<Inputs>> = const { RefCell::new(None) };
}

pub(super) fn remember(inputs: Inputs) {
    INPUTS.with_borrow_mut(|i| *i = Some(inputs));
}

/// What [`link_model`] did.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Linked {
    Done = 0,
    /// The makefile must build the model.
    NotHere = 1,
    /// lld failed; its messages are in the log file.
    Failed = 2,
}

/// Link `<work_dir>/<prefix>` from the inputs of the last `nativeEquations`
/// for `prefix`.
pub(super) fn link_model(prefix: &str, work_dir: &str, log: &str) -> Linked {
    let args = INPUTS.with_borrow(|i| {
        let i = i
            .as_ref()
            .filter(|i| i.prefix == prefix && i.files.iter().all(|f| f.ends_with(super::native::OBJECT_EXT)))?;
        Host::new()?.args(i)
    });
    let Some(args) = args else {
        return Linked::NotHere;
    };
    let dir = if work_dir.is_empty() { "." } else { work_dir };
    let out = std::process::Command::new(&args.lld)
        .args(&args.args)
        .current_dir(dir)
        .output();
    let (ok, text) = match out {
        Ok(o) => {
            let mut t = String::from_utf8_lossy(&o.stdout).into_owned();
            t.push_str(&String::from_utf8_lossy(&o.stderr));
            (o.status.success(), t)
        }
        Err(e) => (false, format!("{}: {e}\n", args.lld)),
    };
    let header = format!("{} {}\n", args.lld, args.args.join(" "));
    let _ = std::fs::write(log, header + &text);
    if !ok {
        return Linked::Failed;
    }
    let exe = Path::new(dir).join(format!("{prefix}{}", std::env::consts::EXE_SUFFIX));
    let _ = std::fs::remove_file(&exe);
    match std::fs::copy(&args.launcher, &exe) {
        Ok(_) => Linked::Done,
        Err(e) => {
            let _ = std::fs::write(log, format!("{}: {e}\n", args.launcher));
            Linked::Failed
        }
    }
}

struct Args {
    lld: String,
    args: Vec<String>,
    launcher: String,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Os {
    Linux,
    MacOs,
    Windows,
}

/// The files of the installation and of the system that a link uses.
struct Host {
    os: Os,
    /// `std::env::consts::ARCH`
    arch: &'static str,
    home: String,
    lib_dir: String,
    lld: String,
    launcher: String,
    /// Linux: the directories of the C library. Windows: the import libraries
    /// of the C runtime.
    system: Vec<String>,
}

impl Host {
    fn new() -> Option<Host> {
        let os = match () {
            _ if cfg!(target_os = "linux") => Os::Linux,
            _ if cfg!(target_os = "macos") => Os::MacOs,
            _ if cfg!(windows) => Os::Windows,
            _ => return None,
        };
        let exe = std::env::consts::EXE_SUFFIX;
        let home = openmodelica_util::Settings::getInstallationDirectoryPath()
            .ok()?
            .to_string();
        let lib_dir = format!("{home}/lib/{}/omc", openmodelica_util::Autoconf::triple);
        let launcher = format!("{lib_dir}/omc_launcher{exe}");
        if !Path::new(&launcher).exists() {
            return None;
        }
        // The lld installed with omc (cmake/OMCLLVM.cmake), else the one that
        // the build found.
        let installed = format!("{home}/bin/lld{exe}");
        let lld = [Some(installed.as_str()), option_env!("OMC_LLD")]
            .into_iter()
            .flatten()
            .find(|p| Path::new(p).exists())?
            .to_string();
        let arch = std::env::consts::ARCH;
        let system = match os {
            Os::Linux => c_library_dirs(),
            Os::MacOs => Vec::new(),
            Os::Windows => import_libs(&lld, &c_runtime_dlls()?, machine(arch))?,
        };
        Some(Host {
            os,
            arch,
            home,
            lib_dir,
            lld,
            launcher,
            system,
        })
    }

    fn args(&self, inputs: &Inputs) -> Option<Args> {
        let Host { home, lib_dir, .. } = self;
        let p = &inputs.prefix;
        let mut args: Vec<String> = match self.os {
            Os::Linux => [
                "-flavor",
                "gnu",
                "-shared",
                "--eh-frame-hdr",
                "-z",
                "relro",
                "--hash-style=gnu",
                "--build-id",
                "-o",
                &format!("{p}.so"),
            ]
            .map(str::to_string)
            .to_vec(),
            // The C library is not linked: dynamic_lookup finds it in the
            // process, which the launcher has loaded it into. macOS 13, as the
            // rest of omc's build: chained fixups need no dyld_stub_binder.
            Os::MacOs => [
                "-flavor",
                "darwin",
                "-dylib",
                "-arch",
                if self.arch == "aarch64" { "arm64" } else { self.arch },
                "-platform_version",
                "macos",
                "13.0",
                "13.0",
                "-undefined",
                "dynamic_lookup",
                "-o",
                &format!("{p}.dylib"),
            ]
            .map(str::to_string)
            .to_vec(),
            // No entry point: the model needs no initialisation of the C
            // runtime.
            Os::Windows => [
                "-flavor",
                "link",
                "/nologo",
                "/dll",
                "/noentry",
                "/nodefaultlib",
                &format!("/machine:{}", machine(self.arch)),
                &format!("/out:{p}.dll"),
                "/export:omcDllMain",
            ]
            .map(str::to_string)
            .to_vec(),
        };
        args.extend(inputs.files.iter().cloned());
        match self.os {
            Os::Windows => args.extend([format!("/libpath:{lib_dir}"), format!("/libpath:{home}/lib")]),
            _ => args.extend([format!("-L{lib_dir}"), format!("-L{home}/lib")]),
        }
        args.extend(library_flags(self.os, &inputs.libs)?);
        for flag in inputs.runtime.split_whitespace() {
            if let Some(lib) = self.runtime_library(flag) {
                args.push(lib);
            }
        }
        match self.os {
            Os::Linux => {
                args.extend(self.system.iter().map(|d| format!("-L{d}")));
                args.extend(["-L/usr/local/lib", "-L/usr/lib", "-L/lib"].map(str::to_string));
            }
            Os::MacOs => args.push("-L/usr/local/lib".into()),
            Os::Windows => {
                // _fltused, the stack cookie and __chkstk of the static C
                // runtime, which external libraries use.
                if Path::new(&format!("{lib_dir}/omcmingwcompat.lib")).exists() {
                    args.push("omcmingwcompat.lib".into());
                }
                args.extend(self.system.iter().cloned());
            }
        }
        if self.os != Os::Windows {
            for dir in [lib_dir, &format!("{home}/lib")] {
                args.extend(["-rpath".into(), dir.clone()]);
            }
        }
        Some(Args {
            lld: self.lld.clone(),
            args,
            launcher: self.launcher.clone(),
        })
    }

    /// A library of the runtime flags that is in the installation; the others
    /// belong to the C library or to a compiler driver.
    fn runtime_library(&self, flag: &str) -> Option<String> {
        let lib_dir = &self.lib_dir;
        let exists = |file: String| Path::new(&format!("{lib_dir}/{file}")).exists();
        match (self.os, flag.strip_prefix("-l")) {
            (Os::Linux, Some(name)) if exists(format!("lib{name}.so")) => Some(flag.into()),
            (Os::MacOs, Some(name)) if exists(format!("lib{name}.dylib")) => Some(flag.into()),
            (Os::Windows, Some(name)) if exists(format!("{name}.lib")) => Some(format!("{name}.lib")),
            (Os::Windows, None) if flag.ends_with(".lib") && exists(flag.into()) => Some(flag.into()),
            _ => None,
        }
    }
}

/// The flags of the external libraries as linker arguments; `None` when one
/// of them only a compiler driver understands.
fn library_flags(os: Os, libs: &[String]) -> Option<Vec<String>> {
    let mut out = Vec::new();
    for lib in libs {
        let lib = lib.trim().replace('"', "");
        // The C library: the process has it, or the import libraries.
        if matches!(lib.as_str(), "-lm" | "-lc" | "-ldl" | "-lpthread" | "-lrt") {
            continue;
        }
        let absolute = Path::new(&lib).is_absolute();
        match os {
            Os::Windows => match (lib.strip_prefix("-l"), lib.strip_prefix("-L")) {
                (Some(name), _) => out.push(format!("{name}.lib")),
                (_, Some(dir)) => out.push(format!("/libpath:{dir}")),
                _ if absolute => out.push(lib),
                _ if lib.is_empty() => {}
                _ => return None,
            },
            _ => {
                if let Some(wl) = lib.strip_prefix("-Wl,") {
                    out.extend(wl.split(',').map(str::to_string));
                } else if lib.starts_with("-l") || lib.starts_with("-L") || absolute {
                    out.push(lib);
                } else if !lib.is_empty() {
                    return None;
                }
            }
        }
    }
    Some(out)
}

/// The `/machine:` of lld-link.
fn machine(arch: &str) -> &'static str {
    if arch == "aarch64" { "arm64" } else { "x64" }
}

/// The directory of the C library, where a C compiler driver also looks for
/// the libraries of external functions.
#[cfg(target_os = "linux")]
fn c_library_dirs() -> Vec<String> {
    let mut info: libc::Dl_info = unsafe { std::mem::zeroed() };
    let found = unsafe { libc::dladdr((libc::free as *const ()).cast(), &mut info) } != 0;
    if !found || info.dli_fname.is_null() {
        return Vec::new();
    }
    let name = unsafe { std::ffi::CStr::from_ptr(info.dli_fname) }.to_string_lossy();
    std::fs::canonicalize(&*name)
        .ok()
        .and_then(|f| Some(f.parent()?.to_str()?.to_string()))
        .into_iter()
        .collect()
}

#[cfg(not(target_os = "linux"))]
fn c_library_dirs() -> Vec<String> {
    Vec::new()
}

/// The DLLs of the C runtime that the model can call: next to omc, else in
/// the system directory.
#[cfg(windows)]
fn c_runtime_dlls() -> Option<Vec<PathBuf>> {
    let exe_dir = std::env::current_exe().ok()?.parent()?.to_path_buf();
    let system = PathBuf::from(std::env::var_os("SystemRoot")?).join("System32");
    ["ucrtbase.dll", "vcruntime140.dll", "kernel32.dll"]
        .iter()
        .map(|dll| [exe_dir.join(dll), system.join(dll)].into_iter().find(|p| p.exists()))
        .collect()
}

#[cfg(not(windows))]
fn c_runtime_dlls() -> Option<Vec<PathBuf>> {
    None
}

/// The import libraries of `dlls`, which lld makes from their exports, kept
/// in a temporary directory for the next link.
fn import_libs(lld: &str, dlls: &[PathBuf], machine: &str) -> Option<Vec<String>> {
    use std::hash::{Hash, Hasher};
    let mut hash = std::collections::hash_map::DefaultHasher::new();
    (lld, machine).hash(&mut hash);
    for dll in dlls {
        let meta = std::fs::metadata(dll).ok()?;
        (dll, meta.len(), meta.modified().ok()).hash(&mut hash);
    }
    let dir = std::env::temp_dir().join(format!("omc-crt-{:016x}", hash.finish()));
    let names: Vec<&str> = dlls.iter().map(|d| d.file_stem()?.to_str()).collect::<Option<_>>()?;
    let libs: Vec<PathBuf> = names.iter().map(|n| dir.join(format!("{n}.lib"))).collect();
    if !libs.iter().all(|l| l.exists()) {
        let tmp = dir.with_extension(format!("tmp{}", std::process::id()));
        std::fs::create_dir_all(&tmp).ok()?;
        for (dll, name) in dlls.iter().zip(&names) {
            let def = tmp.join(format!("{name}.def"));
            std::fs::write(&def, def_file(&format!("{name}.dll"), &std::fs::read(dll).ok()?)?).ok()?;
            let out = std::process::Command::new(lld)
                .args(["-flavor", "link", "/lib", "/nologo"])
                .arg(format!("/machine:{machine}"))
                .arg(format!("/def:{}", def.display()))
                .arg(format!("/out:{}", tmp.join(format!("{name}.lib")).display()))
                .output()
                .ok()?;
            if !out.status.success() {
                return None;
            }
        }
        // Another omc may have made them first.
        if std::fs::rename(&tmp, &dir).is_err() {
            let _ = std::fs::remove_dir_all(&tmp);
        }
    }
    libs.iter()
        .map(|l| l.exists().then(|| l.to_str().map(str::to_string)).flatten())
        .collect()
}

/// A module-definition file of the C exports of the DLL `image`.
fn def_file(dll: &str, image: &[u8]) -> Option<String> {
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

#[cfg(test)]
mod tests {
    use super::*;

    fn host(os: Os) -> Host {
        Host {
            os,
            arch: "x86_64",
            home: "/om".into(),
            lib_dir: "/om/lib/t/omc".into(),
            lld: "/om/bin/lld".into(),
            launcher: "/om/lib/t/omc/omc_launcher".into(),
            system: vec!["/c".into()],
        }
    }

    fn inputs() -> Inputs {
        Inputs {
            prefix: "M".into(),
            files: vec!["M_eqs0.o".into()],
            libs: vec!["-L/ext".into(), "-lfoo".into(), "-lm".into()],
            runtime: "-lSimulationRuntimeC -lm".into(),
        }
    }

    #[test]
    fn library_flags_per_os() {
        let libs = inputs().libs;
        assert_eq!(library_flags(Os::Linux, &libs).unwrap(), ["-L/ext", "-lfoo"]);
        assert_eq!(library_flags(Os::Windows, &libs).unwrap(), ["/libpath:/ext", "foo.lib"]);
        assert!(library_flags(Os::Linux, &["-framework".into()]).is_none());
    }

    #[test]
    fn output_per_os() {
        for (os, out) in [(Os::Linux, "M.so"), (Os::MacOs, "M.dylib"), (Os::Windows, "/out:M.dll")] {
            let args = host(os).args(&inputs()).unwrap().args;
            assert!(args.iter().any(|a| a == out), "{os:?}: {args:?}");
        }
        let windows = host(Os::Windows).args(&inputs()).unwrap().args;
        assert!(windows.contains(&"/export:omcDllMain".to_string()));
        assert!(windows.contains(&"/c".to_string()));
        let mac = host(Os::MacOs).args(&inputs()).unwrap().args;
        assert!(mac.windows(2).any(|w| w == ["-undefined", "dynamic_lookup"]));
    }
}
