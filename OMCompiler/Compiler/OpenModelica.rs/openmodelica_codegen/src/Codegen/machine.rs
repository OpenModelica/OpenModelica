//! The machine that cranelift and LLVM generate code for: the host, or the
//! platform of an FMU that `buildModelFMU` cross-compiles.

use std::cell::Cell;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Arch {
    X86_64,
    Aarch64,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Os {
    Linux,
    FreeBsd,
    MacOs,
    Windows,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) struct Machine {
    pub(crate) arch: Arch,
    pub(crate) os: Os,
    /// The target triple, `None` for the host's.
    pub(crate) triple: Option<&'static str>,
    /// The data of the C runtime is in a DLL, at the address in `__imp_<name>`.
    pub(crate) runtime_dll: bool,
    /// `-O`, 0 to 3.
    pub(crate) opt: u8,
    pub(crate) cpu: Cpu,
    /// Whether to fuse multiplications with additions. The testsuite expects
    /// the same results from all targets and CPUs.
    pub(crate) fuse: bool,
}

/// The CPU that code is generated for.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Cpu {
    /// The one omc runs on, for a simulation executable.
    Native,
    /// A CPU by name, for an FMU.
    Named(&'static str),
    /// The architecture's baseline.
    Baseline,
}

pub(super) fn opt_level() -> u8 {
    openmodelica_util::Config::optimizationLevel().map_or(2, |l| l.clamp(0, 3) as u8)
}

fn fuse() -> bool {
    !openmodelica_util::Testsuite::isRunning().unwrap_or(false)
}

impl Machine {
    pub(crate) fn host() -> Machine {
        Machine {
            arch: if cfg!(target_arch = "aarch64") {
                Arch::Aarch64
            } else {
                Arch::X86_64
            },
            os: match () {
                _ if cfg!(windows) => Os::Windows,
                _ if cfg!(target_vendor = "apple") => Os::MacOs,
                _ => Os::Linux,
            },
            triple: None,
            runtime_dll: cfg!(windows),
            opt: opt_level(),
            cpu: Cpu::Native,
            fuse: fuse(),
        }
    }

    /// The machine of `triple`, which links the C runtime statically.
    #[cfg(feature = "native")]
    pub(crate) fn of_triple(triple: &'static str) -> Option<Machine> {
        let arch = match triple.split('-').next()? {
            "x86_64" => Arch::X86_64,
            "aarch64" => Arch::Aarch64,
            _ => return None,
        };
        let os = match () {
            _ if triple.contains("-linux") => Os::Linux,
            _ if triple.contains("-freebsd") => Os::FreeBsd,
            _ if triple.contains("-apple-darwin") => Os::MacOs,
            _ if triple.contains("-windows") => Os::Windows,
            _ => return None,
        };
        let build_arch = match arch {
            Arch::X86_64 => cfg!(target_arch = "x86_64"),
            Arch::Aarch64 => cfg!(target_arch = "aarch64"),
        };
        let cpu = match option_env!("OMC_TARGET_CPU").filter(|c| !c.is_empty()) {
            Some(c) if build_arch => Cpu::Named(c),
            // The CPU of the x86-64 runtime libraries of the other platforms.
            _ if !build_arch && matches!(arch, Arch::X86_64) => Cpu::Named("x86-64-v2"),
            _ => Cpu::Baseline,
        };
        Some(Machine {
            arch,
            os,
            triple: Some(triple),
            runtime_dll: false,
            opt: opt_level(),
            cpu,
            fuse: fuse(),
        })
    }

    #[cfg(feature = "native")]
    pub(crate) fn object_ext(self) -> &'static str {
        if self.os == Os::Windows { ".obj" } else { ".o" }
    }
}

thread_local! {
    static CURRENT: Cell<Option<Machine>> = const { Cell::new(None) };
}

pub(crate) fn current() -> Machine {
    CURRENT.get().unwrap_or_else(Machine::host)
}

/// Runs `f` generating code for `machine`.
pub(crate) fn with_machine<R>(machine: Machine, f: impl FnOnce() -> R) -> R {
    struct Restore(Option<Machine>);
    impl Drop for Restore {
        fn drop(&mut self) {
            CURRENT.set(self.0);
        }
    }
    let _restore = Restore(CURRENT.replace(Some(machine)));
    f()
}
