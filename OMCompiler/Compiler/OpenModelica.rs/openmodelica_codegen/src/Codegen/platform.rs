//! The platforms that `buildModelFMU(platforms=...)` can build binaries for.

pub struct Platform {
    /// FMI 3.0's platform tuple, i.e. the `binaries/<name>/` directory, and the
    /// name of the `.cwasm` in `resources/`.
    pub fmi: &'static str,
    /// FMI 2.0's `binaries/<name>/` directory. The names FMI 2.0 §2.1.1
    /// standardises cover 32- and 64-bit x86 only; every other platform uses the
    /// FMI 3.0 tuple, which is what [`Platform::fmi`] already is.
    pub fmi2: &'static str,
    /// What the user may write in `platforms={...}` besides `fmi` and `libdir`.
    pub aliases: &'static [&'static str],
    pub triple: &'static str,
    /// `lib/<libdir>/omc`: this platform's shelf in an omc install, the same name
    /// `Autoconf::triple` gives there. Keyed on the target, not the host, so a
    /// loader for a platform omc does not run on still has somewhere to live.
    pub libdir: &'static str,
    /// The `Resources/Library` directories with its external libraries.
    pub library_dirs: &'static [&'static str],
    /// Shared-library extension, with the dot. FMI names the binary
    /// `<modelIdentifier><ext>` — no `lib` prefix, unlike the platform itself.
    pub ext: &'static str,
}

/// No 32-bit entries: cranelift compiles for them, and its only backends are x86-64, aarch64, riscv64 and s390x.
pub const PLATFORMS: &[Platform] = &[
    Platform {
        fmi: "x86_64-linux",
        fmi2: "linux64",
        aliases: &["linux64", "x86_64-unknown-linux-gnu"],
        triple: "x86_64-unknown-linux-gnu",
        libdir: "x86_64-linux-gnu",
        library_dirs: &["linux64", "x86_64-linux"],
        ext: ".so",
    },
    Platform {
        fmi: "aarch64-linux",
        fmi2: "aarch64-linux",
        aliases: &["linuxarm64", "aarch64-unknown-linux-gnu"],
        triple: "aarch64-unknown-linux-gnu",
        libdir: "aarch64-linux-gnu",
        library_dirs: &["aarch64-linux"],
        ext: ".so",
    },
    Platform {
        fmi: "x86_64-windows",
        fmi2: "win64",
        aliases: &["win64", "x86_64-pc-windows-msvc"],
        triple: "x86_64-pc-windows-msvc",
        libdir: "x86_64-windows-msvc",
        library_dirs: &["win64", "x86_64-windows"],
        ext: ".dll",
    },
    Platform {
        fmi: "aarch64-windows",
        fmi2: "aarch64-windows",
        aliases: &["winarm64", "aarch64-pc-windows-msvc"],
        triple: "aarch64-pc-windows-msvc",
        libdir: "aarch64-windows-msvc",
        library_dirs: &["aarch64-windows"],
        ext: ".dll",
    },
    Platform {
        fmi: "x86_64-darwin",
        fmi2: "darwin64",
        aliases: &["darwin64", "x86_64-apple-darwin"],
        triple: "x86_64-apple-darwin",
        libdir: "x86_64-apple-darwin",
        library_dirs: &["darwin64", "x86_64-darwin"],
        ext: ".dylib",
    },
    Platform {
        fmi: "aarch64-darwin",
        fmi2: "aarch64-darwin",
        aliases: &["darwinarm64", "aarch64-apple-darwin"],
        triple: "aarch64-apple-darwin",
        libdir: "aarch64-apple-darwin",
        // The libraries in darwin64 can be universal ones.
        library_dirs: &["aarch64-darwin", "darwin64"],
        ext: ".dylib",
    },
    Platform {
        fmi: "x86_64-freebsd",
        fmi2: "x86_64-freebsd",
        aliases: &["x86_64-unknown-freebsd"],
        triple: "x86_64-unknown-freebsd",
        libdir: "x86_64-freebsd",
        library_dirs: &["x86_64-freebsd"],
        ext: ".so",
    },
];

/// Whether `name` is a `Resources/Library` directory with the libraries of one platform.
pub fn is_library_dir(name: &str) -> bool {
    ["win32", "linux32", "darwin32"].contains(&name) || PLATFORMS.iter().any(|p| p.library_dirs.contains(&name))
}

/// The `binaries/` directory this platform's loader goes in, for an FMU of
/// `version`.
pub fn fmi_dir(p: &Platform, version: &str) -> &'static str {
    if version == "2.0" { p.fmi2 } else { p.fmi }
}

/// `"native"` is the platform omc runs on: the only one every build carries.
pub fn host_platform() -> Option<&'static Platform> {
    let want = match (std::env::consts::ARCH, std::env::consts::OS) {
        ("x86_64", "linux") => "x86_64-linux",
        ("aarch64", "linux") => "aarch64-linux",
        ("x86_64", "windows") => "x86_64-windows",
        ("aarch64", "windows") => "aarch64-windows",
        ("x86_64", "macos") => "x86_64-darwin",
        ("aarch64", "macos") => "aarch64-darwin",
        ("x86_64", "freebsd") => "x86_64-freebsd",
        _ => return None,
    };
    PLATFORMS.iter().find(|p| p.fmi == want)
}

/// The C cross compiler for `p` in PATH: `<libdir>-cc`, `-gcc` or `-clang`.
pub fn cross_compiler(p: &Platform) -> Option<String> {
    let path = std::env::var_os("PATH")?;
    ["cc", "gcc", "clang"].iter().find_map(|tool| {
        let name = format!("{}-{tool}{}", p.libdir, std::env::consts::EXE_SUFFIX);
        std::env::split_paths(&path)
            .map(|dir| dir.join(&name))
            .find(|file| file.is_file())
            .map(|file| file.to_string_lossy().into_owned())
    })
}

pub fn lookup(name: &str) -> Option<&'static Platform> {
    let name = name.trim();
    if name.eq_ignore_ascii_case("native") {
        return host_platform();
    }
    PLATFORMS.iter().find(|p| {
        p.fmi.eq_ignore_ascii_case(name)
            || p.libdir.eq_ignore_ascii_case(name)
            || p.aliases.iter().any(|a| a.eq_ignore_ascii_case(name))
    })
}

pub fn loader_file_name(p: &Platform, model_id: &str) -> String {
    format!("{model_id}{}", p.ext)
}
