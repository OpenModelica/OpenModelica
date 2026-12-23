//! Links the objects of `--simCodeTarget=cranelift` or `llvm` with the lld of
//! the installation, without the makefile and the C compiler, into the shared
//! library `<model>.so`, `.dylib` or `.dll`, and copies the launcher
//! `omc_launcher` to `<model>`, which runs its `omcDllMain`. A shared library
//! needs no start files. On Linux and macOS it needs no C library at link time;
//! on Windows lld makes the import libraries of the C runtime from the DLLs that
//! omc has loaded. A model with C sources is left to the makefile.
//!
//! The translation writes the arguments of lld to `<model>.lld.rsp`; omc and
//! OMEdit run `<lld> -flavor <flavor> @<model>.lld.rsp` with the lld of
//! [`installed_lld`].

use std::path::{Path, PathBuf};

/// The lld that cmake/OMCLLVM.cmake installs: next to the DLLs in `bin` on
/// Windows, else next to `omc_launcher`, out of the way of a system lld.
pub(super) fn installed_lld(home: &str) -> String {
    if cfg!(windows) {
        format!("{home}/bin/lld.exe")
    } else {
        format!("{home}/lib/{}/omc/lld", openmodelica_util::Autoconf::triple)
    }
}

/// What the makefile of a model links.
pub(super) struct Inputs {
    pub(super) prefix: String,
    pub(super) files: Vec<String>,
    /// The flags of the external libraries.
    pub(super) libs: Vec<String>,
    /// The flags of the runtime libraries.
    pub(super) runtime: String,
    /// The runtime libraries include C++ ones (`--parmodauto`).
    pub(super) cxx: bool,
}

fn rsp_file(prefix: &str) -> String {
    format!("{prefix}.lld.rsp")
}

/// Write `<prefix>.lld.rsp` in the current directory, or remove an old one
/// when lld cannot link the model.
pub(super) fn write_rsp(inputs: &Inputs) {
    let file = rsp_file(&inputs.prefix);
    let text = inputs
        .files
        .iter()
        .all(|f| f.ends_with(super::native::OBJECT_EXT))
        .then(|| {
            let host = Host::new()?;
            Some(rsp_text(host.install.os, &host.args(inputs)?))
        })
        .flatten();
    let _ = match text {
        Some(text) => std::fs::write(&file, text),
        None => std::fs::remove_file(&file),
    };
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

/// Link `<work_dir>/<prefix>` from `<prefix>.lld.rsp`.
pub(super) fn link_model(prefix: &str, work_dir: &str, log: &str) -> Linked {
    let dir = if work_dir.is_empty() { "." } else { work_dir };
    let rsp = rsp_file(prefix);
    let Some(install) = Install::find().filter(|_| Path::new(dir).join(&rsp).exists()) else {
        return Linked::NotHere;
    };
    let args = [
        "-flavor".to_string(),
        install.os.flavor().to_string(),
        format!("@{rsp}"),
    ];
    let out = std::process::Command::new(&install.lld)
        .args(&args)
        .current_dir(dir)
        .output();
    let (ok, text) = match out {
        Ok(o) => {
            let mut t = String::from_utf8_lossy(&o.stdout).into_owned();
            t.push_str(&String::from_utf8_lossy(&o.stderr));
            (o.status.success(), t)
        }
        Err(e) => (false, format!("{}: {e}\n", install.lld)),
    };
    let header = format!("{} {}\n", install.lld, args.join(" "));
    let _ = std::fs::write(log, header + &text);
    if !ok {
        return Linked::Failed;
    }
    let exe = Path::new(dir).join(format!("{prefix}{}", std::env::consts::EXE_SUFFIX));
    let _ = std::fs::remove_file(&exe);
    match std::fs::copy(&install.launcher, &exe) {
        Ok(_) => Linked::Done,
        Err(e) => {
            let _ = std::fs::write(log, format!("{}: {e}\n", install.launcher));
            Linked::Failed
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Os {
    Linux,
    MacOs,
    Windows,
}

impl Os {
    fn flavor(self) -> &'static str {
        match self {
            Os::Linux => "gnu",
            Os::MacOs => "darwin",
            Os::Windows => "link",
        }
    }
}

/// The files of the installation that a link runs.
struct Install {
    os: Os,
    home: String,
    lib_dir: String,
    lld: String,
    launcher: String,
}

impl Install {
    fn find() -> Option<Install> {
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
        let lld = installed_lld(&home);
        (Path::new(&launcher).exists() && Path::new(&lld).exists()).then_some(Install {
            os,
            home,
            lib_dir,
            lld,
            launcher,
        })
    }
}

/// The files of the installation and of the system that a link uses.
struct Host {
    install: Install,
    /// `std::env::consts::ARCH`
    arch: &'static str,
    /// Linux: the directories of the system libraries. Windows: the import libraries
    /// of the C runtime.
    system: Vec<String>,
}

impl Host {
    fn new() -> Option<Host> {
        let install = Install::find()?;
        let arch = std::env::consts::ARCH;
        let system = match install.os {
            Os::Linux => linux_library_dirs(),
            Os::MacOs => Vec::new(),
            Os::Windows => import_libs(&install.lld, &c_runtime_dlls()?, machine(arch))?,
        };
        Some(Host { install, arch, system })
    }

    fn args(&self, inputs: &Inputs) -> Option<Vec<String>> {
        let Install { os, home, lib_dir, .. } = &self.install;
        let p = &inputs.prefix;
        let mut args: Vec<String> = match os {
            Os::Linux => [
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
        // As the C makefile: the directories of the model first, so that the
        // shared libraries in omc/ffi come before the static ones of FMUs.
        args.extend(library_flags(*os, &inputs.libs)?);
        match os {
            Os::Windows => args.extend([format!("/libpath:{lib_dir}"), format!("/libpath:{home}/lib")]),
            _ => args.extend([format!("-L{lib_dir}"), format!("-L{home}/lib")]),
        }
        for flag in inputs.runtime.split_whitespace() {
            if let Some(lib) = self.runtime_library(flag) {
                args.push(lib);
            }
        }
        // The C++ library that a compiler driver adds. Windows: the makefile
        // links the model.
        match (os, inputs.cxx) {
            (_, false) => {}
            (Os::Linux, true) => args.extend(["-l:libstdc++.so.6".into(), "-l:libgcc_s.so.1".into()]),
            (Os::MacOs, true) => args.push("-lc++".into()),
            (Os::Windows, true) => return None,
        }
        match os {
            Os::Linux => args.extend(self.system.iter().map(|d| format!("-L{d}"))),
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
        if *os != Os::Windows {
            for dir in [lib_dir, &format!("{home}/lib")] {
                args.extend(["-rpath".into(), dir.clone()]);
            }
        }
        Some(args)
    }

    /// A library of the runtime flags that is in the installation, or an
    /// archive given by its path (the coverage runtime); the others belong to
    /// the C library or to a compiler driver.
    fn runtime_library(&self, flag: &str) -> Option<String> {
        let lib_dir = &self.install.lib_dir;
        let exists = |file: String| Path::new(&format!("{lib_dir}/{file}")).exists();
        match (self.install.os, flag.strip_prefix("-l")) {
            (_, None) if Path::new(flag).is_absolute() && Path::new(flag).is_file() => Some(flag.into()),
            (Os::Linux, Some(name)) if exists(format!("lib{name}.so")) || exists(format!("lib{name}.a")) => {
                Some(flag.into())
            }
            (Os::MacOs, Some(name)) if exists(format!("lib{name}.dylib")) || exists(format!("lib{name}.a")) => {
                Some(flag.into())
            }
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
            // The msvc target, also the default of an MSVC omc, writes /LIBPATH:dir and name.lib.
            Os::Windows => {
                let libpath = lib
                    .get(..9)
                    .filter(|p| p.eq_ignore_ascii_case("/libpath:"))
                    .map(|_| &lib[9..]);
                match (lib.strip_prefix("-l"), lib.strip_prefix("-L").or(libpath)) {
                    (Some(name), _) => out.push(format!("{name}.lib")),
                    (_, Some(dir)) => out.push(format!("/libpath:{dir}")),
                    _ if absolute || lib.ends_with(".lib") => out.push(lib),
                    _ if lib.is_empty() => {}
                    _ => return None,
                }
            }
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

/// One argument per line, quoted as lld reads a response file: by the rules
/// of the Windows command line on Windows, else of the GNU tools.
fn rsp_text(os: Os, args: &[String]) -> String {
    let mut text = String::new();
    for arg in args {
        match os {
            Os::Windows => quote_windows(arg, &mut text),
            _ => {
                for c in arg.chars() {
                    if c.is_whitespace() || matches!(c, '\\' | '\'' | '"') {
                        text.push('\\');
                    }
                    text.push(c);
                }
            }
        }
        text.push('\n');
    }
    text
}

fn quote_windows(arg: &str, out: &mut String) {
    if !arg.is_empty() && !arg.contains(|c: char| c.is_whitespace() || c == '"') {
        out.push_str(arg);
        return;
    }
    out.push('"');
    let mut backslashes = 0;
    for c in arg.chars() {
        match c {
            '\\' => backslashes += 1,
            '"' => {
                out.extend(std::iter::repeat_n('\\', 2 * backslashes + 1));
                backslashes = 0;
            }
            _ => {
                out.extend(std::iter::repeat_n('\\', backslashes));
                backslashes = 0;
            }
        }
        if c != '\\' {
            out.push(c);
        }
    }
    out.extend(std::iter::repeat_n('\\', 2 * backslashes));
    out.push('"');
}

/// The `/machine:` of lld-link.
fn machine(arch: &str) -> &'static str {
    if arch == "aarch64" { "arm64" } else { "x64" }
}

/// Where a C compiler driver on Linux looks for the libraries of external
/// functions: the directory of the C library, and the standard directories.
pub(super) fn linux_library_dirs() -> Vec<String> {
    let mut dirs = c_library_dirs();
    dirs.extend(["/usr/local/lib", "/usr/lib", "/lib"].map(str::to_string));
    dirs
}

/// The directory of the C library.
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
            install: Install {
                os,
                home: "/om".into(),
                lib_dir: "/om/lib/t/omc".into(),
                lld: "/om/lib/t/omc/lld".into(),
                launcher: "/om/lib/t/omc/omc_launcher".into(),
            },
            arch: "x86_64",
            system: vec!["/c".into()],
        }
    }

    fn inputs() -> Inputs {
        Inputs {
            prefix: "M".into(),
            files: vec!["M_eqs0.o".into()],
            libs: vec!["-L/ext".into(), "-lfoo".into(), "-lm".into()],
            runtime: "-lSimulationRuntimeC -lm".into(),
            cxx: false,
        }
    }

    #[test]
    fn library_flags_per_os() {
        let libs = inputs().libs;
        assert_eq!(library_flags(Os::Linux, &libs).unwrap(), ["-L/ext", "-lfoo"]);
        assert_eq!(library_flags(Os::Windows, &libs).unwrap(), ["/libpath:/ext", "foo.lib"]);
        let msvc = [r#"/LIBPATH:"C:\ext dir""#.into(), "foo.lib".into()];
        assert_eq!(
            library_flags(Os::Windows, &msvc).unwrap(),
            [r"/libpath:C:\ext dir", "foo.lib"]
        );
        assert!(library_flags(Os::Linux, &["-framework".into()]).is_none());
    }

    #[test]
    fn output_per_os() {
        for (os, out) in [(Os::Linux, "M.so"), (Os::MacOs, "M.dylib"), (Os::Windows, "/out:M.dll")] {
            let args = host(os).args(&inputs()).unwrap();
            assert!(args.iter().any(|a| a == out), "{os:?}: {args:?}");
        }
        let windows = host(Os::Windows).args(&inputs()).unwrap();
        assert!(windows.contains(&"/export:omcDllMain".to_string()));
        assert!(windows.contains(&"/c".to_string()));
        let mac = host(Os::MacOs).args(&inputs()).unwrap();
        assert!(mac.windows(2).any(|w| w == ["-undefined", "dynamic_lookup"]));
    }

    #[test]
    fn model_library_dirs_first() {
        let args = host(Os::Linux).args(&inputs()).unwrap();
        let at = |a: &str| args.iter().position(|x| x == a).unwrap();
        assert!(at("-L/ext") < at("-L/om/lib/t/omc"), "{args:?}");
    }

    #[test]
    fn cxx_library() {
        let cxx = Inputs { cxx: true, ..inputs() };
        let linux = host(Os::Linux).args(&cxx).unwrap();
        assert!(linux.iter().any(|a| a == "-l:libstdc++.so.6"), "{linux:?}");
        assert!(
            host(Os::Linux)
                .args(&inputs())
                .unwrap()
                .iter()
                .all(|a| !a.contains("stdc++"))
        );
        assert!(host(Os::Windows).args(&cxx).is_none());
    }

    #[test]
    fn static_runtime_library() {
        let dir = std::env::temp_dir().join(format!("omc-link-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("libzlib.a"), "").unwrap();
        let mut linux = host(Os::Linux);
        linux.install.lib_dir = dir.to_string_lossy().into_owned();
        assert_eq!(linux.runtime_library("-lzlib").as_deref(), Some("-lzlib"));
        assert_eq!(linux.runtime_library("-lmissing"), None);
        assert_eq!(linux.runtime_library("--coverage"), None);
        let archive = dir.join("libzlib.a").to_string_lossy().into_owned();
        assert_eq!(linux.runtime_library(&archive), Some(archive.clone()));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn rsp_quoting() {
        let args = ["a b".to_string(), r"C:\My Dir\".into(), r#"q"x"#.into(), "plain".into()];
        assert_eq!(rsp_text(Os::Linux, &args), "a\\ b\nC:\\\\My\\ Dir\\\\\nq\\\"x\nplain\n");
        assert_eq!(
            rsp_text(Os::Windows, &args),
            "\"a b\"\n\"C:\\My Dir\\\\\"\n\"q\\\"x\"\nplain\n"
        );
    }
}
