//! Build script for `openmodelica_wasm_jit`: the wasm blobs omc embeds or
//! fetches on demand, each built once and cached by a stamp of its inputs.

use std::collections::BTreeMap;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Mutex, OnceLock};

/// Run a nested build. Captured, not inherited: concurrent children would
/// interleave, and none may write on this script's `cargo:` stdout.
fn run(cmd: &mut Command, what: &str) -> Result<(), String> {
    let out = cmd
        .stdin(Stdio::null())
        .output()
        .map_err(|e| format!("could not spawn {what}: {e}"))?;
    std::io::stderr().write_all(&out.stderr).ok();
    if !out.status.success() {
        return Err(format!("{what} exited with {}", out.status));
    }
    Ok(())
}

/// Detach a nested build from this one's cargo environment: the flags, and the
/// `CARGO_PROFILE_*` overrides that outrank a manifest's own `[profile]`.
///
/// Each crate below is a standalone workspace whose release profile sets
/// `lto = true`. A wasm side module needs that for correctness, not size:
/// without it every symbol stays exported, and a PIC build then reaches its own
/// statics through `GOT.mem` globals the component linker fills only after the
/// instantiation that runs a model module's `start`.
fn detach_cargo_env(cmd: &mut Command) {
    for (key, _) in std::env::vars_os() {
        let key = key.to_string_lossy();
        // `CARGO_TARGET_<TRIPLE>_RUSTFLAGS` outranks the `RUSTFLAGS` set below it.
        let flags = key.starts_with("CARGO_TARGET_") && key.ends_with("_RUSTFLAGS");
        if flags || key.starts_with("CARGO_PROFILE_") {
            cmd.env_remove(key.as_ref());
        }
    }
    cmd.env_remove("CARGO_ENCODED_RUSTFLAGS")
        .env_remove("CARGO_BUILD_RUSTFLAGS")
        .env_remove("RUSTC_WORKSPACE_WRAPPER");
}

/// The target directory of a nested build, one per `OUT_DIR`. CMake gives a
/// Windows host a shorter base than `OUT_DIR`: cl.exe and link.exe fail on paths
/// longer than 260 characters, also with long paths enabled.
fn nested_target_dir(out_dir: &Path, name: &str) -> PathBuf {
    println!("cargo:rerun-if-env-changed=OMC_NESTED_TARGET_DIR");
    let Some(base) = std::env::var_os("OMC_NESTED_TARGET_DIR") else {
        return out_dir.join(name);
    };
    // The hash of `<package>-<hash>/out`.
    let unit = out_dir
        .parent()
        .and_then(Path::file_name)
        .and_then(|n| n.to_str())
        .and_then(|n| n.rsplit('-').next())
        .expect("OUT_DIR is <package>-<hash>/out");
    PathBuf::from(base).join(unit).join(name)
}

/// `items.iter().map(f)`, one thread each, results in input order; a worker panic
/// resurfaces here. Spawning all at once does not oversubscribe: the nested
/// cargos share this build's jobserver through `CARGO_MAKEFLAGS`.
fn par_map<T: Sync, R: Send>(items: &[T], f: impl Fn(&T) -> R + Sync) -> Vec<R> {
    let f = &f;
    std::thread::scope(|s| {
        let handles: Vec<_> = items.iter().map(|it| s.spawn(move || f(it))).collect();
        handles
            .into_iter()
            .map(|h| h.join().unwrap_or_else(|e| std::panic::resume_unwind(e)))
            .collect()
    })
}

fn main() {
    let crate_dir = PathBuf::from(env("CARGO_MANIFEST_DIR"));
    let out_dir = PathBuf::from(env("OUT_DIR"));
    // SUNDIALS/KLU for the runtime modules. Part of the stamp key: gaining or
    // losing the archives changes the runtime's exports, so the blobs must rebuild.
    // CMake sets OMC_SUNDIALS_WASM_DIR when the sundials feature is enabled.
    println!("cargo::rustc-check-cfg=cfg(sundials)");
    let sundials = sundials_wasm_dir();
    if sundials.is_some() {
        // Backs the crate's `SUNDIALS` const: with the archives, `-lss=klu` is
        // servable.
        println!("cargo:rustc-cfg=sundials");
    }
    std::thread::scope(|s| {
        s.spawn(|| build_wasip1_c_runtime(&crate_dir, &out_dir, sundials.as_ref(), &C_RUNTIME));
        s.spawn(|| build_wasip1_c_runtime(&crate_dir, &out_dir, sundials.as_ref(), &FMU_RUNTIME));
        s.spawn(|| build_native_fmu_loaders(&crate_dir, &out_dir));
        s.spawn(|| build_lapack_dylink(&crate_dir, &out_dir));
    });

    write_ondemand_index(&out_dir);
    publish_prebuilt(&out_dir);
    report_blob_cache();

    // openmodelica_wasi_libc's OUT_DIR, handed over by its `links` metadata.
    println!("cargo::rustc-env=OMC_WASI_BLOB_DIR={}", env("DEP_OMC_WASI_BLOBS_DIR"));
}

struct CRuntime {
    file: &'static str,
    target_dir: &'static str,
    env_override: &'static str,
    package: &'static str,
    /// Its library's name.
    artifact: &'static str,
    /// What it compiles, below SimulationRuntime/c.
    c_dirs: &'static [&'static str],
    /// A PIC side module that links against `libc.so`, not a module of its own.
    side_module: bool,
    label: &'static str,
}

/// The wasm-jit runtime module: SimulationRuntime/c, the solver archives and libc
/// in one non-PIC `wasm32-wasip1` module that exports every symbol, which the
/// model module links against.
const C_RUNTIME: CRuntime = CRuntime {
    file: "c_runtime_wasip1.wasm",
    target_dir: "c-runtime-target",
    env_override: "OMC_C_RUNTIME_WASIP1",
    package: "openmodelica_c_runtime_wasm",
    artifact: "omc_c_runtime",
    c_dirs: &[
        "dataReconciliation",
        "gc",
        "linearization",
        "math-support",
        "optimization",
        "simulation",
        "util",
        "../../3rdParty/CMinpack",
        "../../3rdParty/Cdaskr/solver",
        "../../3rdParty/ryu/ryu",
    ],
    side_module: false,
    label: "wasm-jit runtime module",
};

/// SimulationRuntime/c with the FMI 3.0 component interfaces, as the side module a
/// wasm FMU links beside the model and `libc.so`.
const FMU_RUNTIME: CRuntime = CRuntime {
    file: "fmu_runtime_wasip1.wasm",
    target_dir: "fmu-runtime-target",
    env_override: "OMC_FMU_RUNTIME_WASIP1",
    package: "openmodelica_fmu_runtime_wasm",
    artifact: "omc_fmu_runtime",
    c_dirs: &[
        "cmake",
        "gc",
        "math-support",
        "simulation",
        "util",
        "../fmi/export",
        "../../3rdParty/CMinpack",
    ],
    side_module: true,
    label: "wasm FMU runtime",
};

/// Build `r`; empty without the solver archives.
fn build_wasip1_c_runtime(crate_dir: &Path, out_dir: &Path, sundials: Option<&(PathBuf, String)>, r: &CRuntime) {
    let dest = out_dir.join(r.file);
    let stamp = out_dir.join(format!("{}.hash", r.file));
    println!("cargo:rerun-if-env-changed={}", r.env_override);
    if let Ok(path) = std::env::var(r.env_override) {
        copy(Path::new(&path), &dest);
        std::fs::write(&stamp, format!("override:{path}")).ok();
        return;
    }
    if prebuilt_in(&dest, &stamp) {
        return;
    }
    println!("cargo:rerun-if-env-changed=OMC_SIMRT_INCLUDE_DIRS");
    println!("cargo:rerun-if-env-changed=OMC_WASI_PIC_SYSROOT");
    // Canonical, so `__FILE__` in its messages is the native runtime's.
    let c_dir = std::env::var("OMC_SIMRT_INCLUDE_DIRS").ok().and_then(|dirs| {
        dirs.split(';')
            .map(PathBuf::from)
            .find(|d| d.join("util/omc_error.c").exists())
            .and_then(|d| std::fs::canonicalize(d).ok())
    });
    let (Some((sundials_dir, sundials_key)), Some(c_dir), Ok(sysroot)) =
        (sundials, c_dir, std::env::var("OMC_WASI_PIC_SYSROOT"))
    else {
        std::fs::write(&dest, []).ok();
        std::fs::write(&stamp, "missing").ok();
        return;
    };
    let workspace = crate_dir.parent().expect("crate has a parent dir");
    let rust_dir = workspace.join("../../SimulationRuntime/rust");
    let runtime_dir = rust_dir.join(r.package);
    let mut extra: Vec<PathBuf> = r.c_dirs.iter().map(|d| c_dir.join(d)).collect();
    extra.push(rust_dir.join("openmodelica_c_runtime_wasm/include"));
    if r.side_module {
        extra.push(workspace.join("openmodelica_fmi3_wasm/wit"));
    }
    let (digest, files) = hash_inputs(&runtime_dir, &extra);
    for f in &files {
        println!("cargo:rerun-if-changed={}", f.display());
    }
    // Of both runtimes' build scripts.
    let shared = rust_dir.join("openmodelica_c_runtime_wasm/wasm_build.rs");
    println!("cargo:rerun-if-changed={}", shared.display());
    let mut headers = fnv1a(FNV_OFFSET, &file_digest(&shared).to_le_bytes());
    for entry in std::fs::read_dir(&c_dir).into_iter().flatten().flatten() {
        let p = entry.path();
        if p.extension().is_some_and(|e| e == "h") {
            println!("cargo:rerun-if-changed={}", p.display());
            headers = fnv1a(headers, &file_digest(&p).to_le_bytes());
        }
    }
    let stamp_val = format!("{digest}:{headers:016x}:{sundials_key}:simd128");
    if dest.exists()
        && std::fs::metadata(&dest).map(|m| m.len() > 0).unwrap_or(false)
        && std::fs::read_to_string(&stamp).ok().as_deref() == Some(stamp_val.as_str())
    {
        return;
    }
    if cache_get(&stamp, &stamp_val, &[&dest]) {
        return;
    }
    let target = "wasm32-wasip1";
    let target_dir = nested_target_dir(out_dir, r.target_dir);
    let cargo = std::env::var("CARGO").unwrap_or_else(|_| "cargo".to_owned());
    let clang = std::env::var("OMC_WASI_CLANG").unwrap_or_else(|_| "clang".to_owned());
    let mut cmd = Command::new(cargo);
    cmd.current_dir(workspace);
    if r.side_module {
        // `build-std`: the precompiled std is not PIC. Without `crt-static`,
        // libc is the `libc.so` the component links.
        let lib = Path::new(&sysroot).join("lib/wasm32-wasip1");
        cmd.args(["rustc", "-Zbuild-std=std,panic_abort"]).env(
            "RUSTFLAGS",
            format!(
                "-Crelocation-model=pic -Clink-arg=--experimental-pic -Clink-arg=--shared \
                 -Clink-arg=-Bsymbolic -Clink-arg=--no-entry -Clink-arg=--allow-undefined \
                 -Ctarget-feature=+simd128,-crt-static -Clink-self-contained=no -Lnative={}",
                lib.display()
            ),
        );
    } else {
        cmd.arg("build").env("RUSTFLAGS", "-Ctarget-feature=+simd128");
    }
    cmd.args(["--release", "--target", target, "-p", r.package]);
    cmd.arg("--target-dir")
        .arg(&target_dir)
        .env("OMC_SUNDIALS_WASM_DIR", sundials_dir)
        .env("OMC_SIMRT_INCLUDE_DIRS", &c_dir)
        .env("WASI_SYSROOT", &sysroot)
        .env("CC_wasm32_wasip1", clang)
        .env_remove("RUSTC_WRAPPER");
    detach_cargo_env(&mut cmd);
    match run(&mut cmd, &format!("cargo build ({})", r.label)) {
        Ok(()) => {
            let produced = target_dir
                .join(target)
                .join("release")
                .join(format!("{}.wasm", r.artifact));
            if produced.exists() {
                copy(&produced, &dest);
                std::fs::write(&stamp, &stamp_val).ok();
                cache_put(&stamp_val, &[&dest]);
                return;
            }
            println!("cargo:warning=the {} build produced no wasm", r.label);
        }
        Err(e) => println!("cargo:warning=could not build the {} ({e})", r.label),
    }
    std::fs::write(&dest, []).ok();
    std::fs::write(&stamp, "missing").ok();
}

/// Build the FMI loader (`openmodelica_fmi_ls_wasm_to_native`, both versions) once per
/// platform an exported FMU may run on: this machine's plus
/// `OMC_FMU_NATIVE_TARGETS`. Independent of omc's *own* target, so a wasm omc
/// gets them too.
fn build_native_fmu_loaders(crate_dir: &Path, out_dir: &Path) {
    let loader_dir = crate_dir
        .parent()
        .expect("crate has a parent dir")
        .join("openmodelica_fmi_ls_wasm_to_native");
    println!("cargo:rerun-if-env-changed=OMC_FMU_NATIVE_TARGETS");

    // `(triple, asked for by name)`. A named target that will not build is fatal:
    // shipping an omc that quietly offers fewer platforms than the build asked
    // for is worse than a red build. `OMC_FMU_NATIVE_OPTIONAL` takes the whole
    // set back to best-effort.
    println!("cargo:rerun-if-env-changed=OMC_FMU_NATIVE_OPTIONAL");
    let optional = std::env::var("OMC_FMU_NATIVE_OPTIONAL").is_ok_and(|v| v != "0");
    let mut targets = vec![(env("HOST"), false)];
    for t in std::env::var("OMC_FMU_NATIVE_TARGETS").unwrap_or_default().split(',') {
        let t = t.trim();
        if !t.is_empty() && !targets.iter().any(|(x, _)| x == t) {
            targets.push((t.to_owned(), true));
        }
    }

    // The loader binds the adapter's WIT, so a changed interface rebuilds it too.
    let wit_dir = loader_dir
        .parent()
        .expect("crate has a parent dir")
        .join("openmodelica_fmi3_wasm")
        .join("wit");
    let (digest, files) = hash_inputs(&loader_dir, &[wit_dir]);
    for f in &files {
        println!("cargo:rerun-if-changed={}", f.display());
    }
    let sdk = macos_sdk();

    // cargo-xwin keeps only the CRT architectures it was last asked for, so name
    // every MSVC target's arch up front.
    let mut archs: Vec<&str> = targets
        .iter()
        .map(|(t, _)| t)
        .filter(|t| t.ends_with("-msvc"))
        .filter_map(|t| t.split('-').next())
        .collect();
    archs.sort();
    archs.dedup();
    let xwin_arch = archs.join(",");

    // Not embedded in omc: one native library per platform is ~4 MB that only an
    // FMU export ever reads. CMake collects them from `OMC_FMU_LOADERS_OUT` and
    // installs them (lib/omc/fmu-loaders, or the web bundle), with an index for
    // the browser, which cannot list a directory.
    println!("cargo:rerun-if-env-changed=OMC_FMU_LOADERS_OUT");
    let staging = std::env::var_os("OMC_FMU_LOADERS_OUT")
        .map(PathBuf::from)
        .unwrap_or_else(|| out_dir.join("fmu-loaders"));
    // Libraries an earlier build produced, taken as-is instead of cross-built
    // again. Ignored when it is `staging`, which the next lines empty.
    println!("cargo:rerun-if-env-changed=OMC_FMU_LOADERS_IN");
    std::fs::create_dir_all(&staging).expect("create the FMU loader staging dir");
    let staging_real = staging.canonicalize().unwrap_or_else(|_| staging.clone());
    let prebuilt = std::env::var_os("OMC_FMU_LOADERS_IN")
        .map(PathBuf::from)
        .and_then(|d| d.canonicalize().ok())
        .filter(|d| d.is_dir() && *d != staging_real);
    // Emptied, so dropping a platform from the list also drops its library from
    // the install rather than leaving one nothing indexes.
    std::fs::remove_dir_all(&staging).ok();
    std::fs::create_dir_all(&staging).expect("create the FMU loader staging dir");
    struct Loader {
        target: String,
        requested: bool,
        platform: String,
        artifact: String,
        /// Install-relative path: `<libdir>/omc/fmu-loader<ext>`.
        rel: String,
        ext: String,
        dest: PathBuf,
        stamp: PathBuf,
        hash: String,
        build: bool,
    }
    let mut loaders = Vec::new();
    for (target, requested) in &targets {
        let Some((platform, artifact, libdir)) = loader_artifact_name(target) else {
            let msg = format!(
                "{target} cannot be an FMU platform: the component is compiled by cranelift, \
                 which only has x86-64 and aarch64 backends among the platforms FMI names"
            );
            assert!(!*requested || optional, "{msg}");
            println!("cargo:warning={msg}");
            continue;
        };
        let dest = out_dir.join(format!("fmu_loader_{platform}"));
        let stamp = out_dir.join(format!("fmu_loader_{platform}.hash"));
        let hash = match sdk.as_deref().filter(|_| target.contains("apple")) {
            Some(sdk) => {
                let settings = file_digest(&Path::new(sdk).join("SDKSettings.json"));
                format!("{digest}-{target}-{sdk}-{settings:016x}")
            }
            None => format!("{digest}-{target}"),
        };
        let mut cached = dest.exists()
            && std::fs::metadata(&dest).map(|m| m.len() > 0).unwrap_or(false)
            && std::fs::read_to_string(&stamp).ok().as_deref() == Some(&hash);
        let ext = Path::new(&artifact)
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or("so")
            .to_owned();
        let rel = format!("{libdir}/omc/fmu-loader.{ext}");
        let handed_over = prebuilt.as_ref().map(|d| d.join(&rel)).filter(|f| f.is_file());
        // A hand-over missing a loader is a stale one. Cross-building instead is no
        // recovery: it needs a toolchain such a build is assumed not to have.
        assert!(
            handed_over.is_some() || prebuilt.is_none() || cached || !*requested || optional,
            "{} has no {rel}: it was produced by an incompatible build. Rebuild the \
             hand-over (the `rust_wasm_artifacts` target) or unset OMC_FMU_LOADERS_IN \
             to cross-build the loaders here instead.",
            prebuilt.as_ref().expect("checked above").display()
        );
        if let (false, Some(f)) = (cached, &handed_over) {
            copy(f, &dest);
            std::fs::write(&stamp, &hash).ok();
        } else if !cached && handed_over.is_none() {
            cached = cache_get(&stamp, &hash, &[&dest]);
        }
        loaders.push(Loader {
            target: target.clone(),
            requested: *requested,
            platform,
            artifact,
            rel,
            ext,
            dest,
            stamp,
            hash,
            build: !cached && handed_over.is_none(),
        });
    }

    // A wasmtime-linking cdylib per platform, none filling the machine alone.
    // MSVC targets use `cargo xwin` which races on its clang symlink setup when
    // two instances run concurrently; build them sequentially.
    let store = |l: &Loader, produced: PathBuf| {
        copy(&produced, &l.dest);
        std::fs::write(&l.stamp, &l.hash).ok();
        cache_put(&l.hash, &[&l.dest]);
    };
    let mut xwin_results: Vec<_> = Vec::new();
    let xwin: Vec<_> = loaders
        .iter()
        .filter(|l| l.build && l.target.ends_with("-msvc"))
        .collect();
    for l in &xwin {
        xwin_results.push(
            build_native_loader(&loader_dir, out_dir, &l.target, &l.artifact, &xwin_arch, sdk.as_deref())
                .map(|produced| store(l, produced)),
        );
    }
    let built = par_map(&loaders, |l| {
        if l.target.ends_with("-msvc") {
            return Ok(());
        }
        if !l.build {
            return Ok(());
        }
        build_native_loader(&loader_dir, out_dir, &l.target, &l.artifact, &xwin_arch, sdk.as_deref())
            .map(|produced| store(l, produced))
    });

    let mut index = String::new();
    let mut xwin_results_iter = xwin_results.into_iter();
    for (l, outcome) in loaders.iter().zip(built) {
        let Loader {
            target,
            platform,
            ext,
            rel,
            ..
        } = l;
        // MSVC targets were built sequentially (not through par_map)
        let outcome = if l.target.ends_with("-msvc") && l.build {
            xwin_results_iter.next().unwrap()
        } else {
            outcome
        };
        if let Err(e) = outcome {
            let msg = format!(
                "could not build the FMU loader for {target} ({e}), so an exported FMU \
                 cannot offer the {platform} platform. A cross target needs its Rust \
                 target and a C toolchain: cargo-xwin for *-pc-windows-msvc, \
                 cargo-zigbuild (+ ziglang) otherwise, and a macOS SDK in \
                 OMC_FMU_MACOS_SDK for *-apple-darwin. \
                 Set OMC_FMU_NATIVE_OPTIONAL=1 to build without it."
            );
            assert!(!l.requested || optional, "{msg}");
            println!("cargo:warning={msg}");
            continue;
        }
        let dest = staging.join(rel);
        std::fs::create_dir_all(dest.parent().expect("a loader path has a parent"))
            .expect("create the FMU loader directory");
        copy(&l.dest, &dest);
        index.push_str(&format!(
            "{}{{\"platform\":{platform:?},\"triple\":{target:?},\"file\":{rel:?},\"ext\":\".{ext}\"}}",
            if index.is_empty() { "" } else { "," }
        ));
    }
    std::fs::write(staging.join("index.json"), format!("[{index}]\n")).expect("write the loader index");
}

/// `(FMI platform tuple, library file name, `lib/<libdir>/omc` component)`. The
/// libdir must agree with the `PLATFORMS` table in `openmodelica_codegen/src/Codegen/platform.rs`.
fn loader_artifact_name(target: &str) -> Option<(String, String, String)> {
    let arch = target.split('-').next()?;
    let arch = match arch {
        "x86_64" => "x86_64",
        "aarch64" => "aarch64",
        _ => return None,
    };
    let stem = "openmodelica_fmi_ls_wasm_to_native";
    let (os, env, artifact) = if target.contains("windows") {
        let env = if target.ends_with("-gnu") { "gnu" } else { "msvc" };
        ("windows", env, format!("{stem}.dll"))
    } else if target.contains("darwin") || target.contains("apple") {
        ("darwin", "", format!("lib{stem}.dylib"))
    } else if target.contains("linux") {
        let env = if target.ends_with("-musl") { "musl" } else { "gnu" };
        ("linux", env, format!("lib{stem}.so"))
    } else if target.contains("freebsd") {
        ("freebsd", "", format!("lib{stem}.so"))
    } else {
        return None;
    };
    let libdir = match os {
        "darwin" => format!("{arch}-apple-darwin"),
        "freebsd" => format!("{arch}-freebsd"),
        _ => format!("{arch}-{os}-{env}"),
    };
    Some((format!("{arch}-{os}"), artifact, libdir))
}

/// The glibc the `*-linux-gnu` loaders are built against: EL8's, the oldest
/// distribution omc ships to. zig links its own stubs, so the floor follows the
/// triple and not the build host — which is why the host's own loader is built
/// this way too rather than a second time by whoever needs an older one.
const LINUX_LOADER_GLIBC: &str = "2.28";

/// The cargo subcommand that can *link* for `target`: the loader is an ordinary
/// native library (`wasmtime-wasi` compiles a C fiber), so a cross target needs a
/// cross C toolchain — cargo-xwin for the MSVC CRT/SDK, cargo-zigbuild for the
/// rest. The host's own `*-linux-gnu` goes through zigbuild as well, for the
/// glibc floor above. `OMC_FMU_NATIVE_CARGO_<triple with _ for ->` overrides one
/// target, e.g. to use a real cross gcc.
fn cargo_subcommand(target: &str) -> Vec<String> {
    let key = format!("OMC_FMU_NATIVE_CARGO_{}", target.replace('-', "_"));
    println!("cargo:rerun-if-env-changed={key}");
    if let Ok(v) = std::env::var(&key) {
        return v.split_whitespace().map(str::to_owned).collect();
    }
    let sub = if target == env("HOST") && !target.ends_with("-linux-gnu") {
        vec!["build"]
    } else if target.ends_with("-msvc") {
        vec!["xwin", "build"]
    } else {
        vec!["zigbuild"]
    };
    sub.into_iter().map(str::to_owned).collect()
}

/// An unpacked macOS SDK for the `*-apple-darwin` loaders: zig ships no Apple
/// frameworks and the loader reaches CoreFoundation through `cap-time-ext`.
/// `OMC_FMU_MACOS_SDK` is CMake's `RUST_OMC_MACOS_SDK`.
fn macos_sdk() -> Option<String> {
    println!("cargo:rerun-if-env-changed=OMC_FMU_MACOS_SDK");
    println!("cargo:rerun-if-env-changed=SDKROOT");
    ["OMC_FMU_MACOS_SDK", "SDKROOT"]
        .iter()
        .filter_map(|k| std::env::var(k).ok())
        .find(|v| !v.is_empty())
}

/// zig, cargo-zigbuild and cargo-xwin cache below `$HOME/.cache`, unwritable for
/// a container uid with no passwd entry. A fixed fallback path: cargo-zigbuild's
/// linker wrapper lives there and reaches rustc as `-Clinker=`, an sccache key.
fn cross_toolchain_cache(cmd: &mut Command) {
    if home_cache_writable() {
        return;
    }
    let cache = std::env::temp_dir().join("omc-cross-toolchain-cache");
    for (var, dir) in [
        ("CARGO_ZIGBUILD_CACHE_DIR", "cargo-zigbuild"),
        ("XWIN_CACHE_DIR", "cargo-xwin"),
        ("ZIG_GLOBAL_CACHE_DIR", "zig"),
    ] {
        if std::env::var_os(var).is_none() {
            cmd.env(var, cache.join(dir));
        }
    }
}

fn home_cache_writable() -> bool {
    let Some(dir) = std::env::var_os("XDG_CACHE_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".cache")))
    else {
        return false;
    };
    if std::fs::create_dir_all(&dir).is_err() {
        return false;
    }
    let probe = dir.join(".omc-cache-probe");
    let ok = std::fs::write(&probe, []).is_ok();
    std::fs::remove_file(&probe).ok();
    ok
}

fn build_native_loader(
    loader_dir: &Path,
    out_dir: &Path,
    target: &str,
    artifact: &str,
    xwin_arch: &str,
    macos_sdk: Option<&str>,
) -> Result<PathBuf, String> {
    let target_dir = nested_target_dir(out_dir, &format!("fmu-loader-target-{target}"));
    let cargo = std::env::var("CARGO").unwrap_or_else(|_| "cargo".to_owned());
    let command = |sub: &[String], tgt: &str| -> Result<Command, String> {
        let mut cmd = Command::new(&cargo);
        cross_toolchain_cache(&mut cmd);
        if !xwin_arch.is_empty() {
            cmd.env("XWIN_ARCH", xwin_arch);
        }
        if target.contains("apple") {
            match macos_sdk {
                // zig reports a nonexistent sysroot as the same "framework not found".
                Some(sdk) if !Path::new(sdk).join("System/Library/Frameworks").is_dir() => {
                    return Err(format!("{sdk} is not a macOS SDK (no System/Library/Frameworks)"));
                }
                Some(sdk) => {
                    cmd.env("SDKROOT", sdk);
                }
                // A macOS host has its own SDK, found through xcrun.
                None if env("HOST").contains("apple") => {}
                None => {
                    return Err("no macOS SDK: point OMC_FMU_MACOS_SDK (CMake RUST_OMC_MACOS_SDK) \
                                or SDKROOT at an unpacked MacOSX<version>.sdk"
                        .to_owned());
                }
            }
            // ld64 defaults the install name to the output path, which would put this
            // build directory in every exported FMU.
            cmd.env("RUSTFLAGS", format!("-Clink-arg=-Wl,-install_name,@rpath/{artifact}"));
        } else {
            cmd.env_remove("RUSTFLAGS");
        }
        cmd.current_dir(loader_dir)
            .args(sub)
            .args(["--release", "--target", tgt])
            .arg("--target-dir")
            .arg(&target_dir);
        detach_cargo_env(&mut cmd);
        if sub.first().is_some_and(|s| s == "zigbuild") {
            // The toolchain of an omc build for the same target (omc_cargo_cross_env in CMake).
            let triple = target.replace('-', "_");
            cmd.env_remove(format!("CARGO_TARGET_{}_LINKER", triple.to_uppercase()));
            for tool in ["CC", "CXX", "AR", "CFLAGS", "CXXFLAGS"] {
                cmd.env_remove(format!("{tool}_{triple}"));
            }
        }
        Ok(cmd)
    };
    let sub = cargo_subcommand(target);
    // cargo-zigbuild strips the version before cargo sees the triple, so the
    // artifact still lands under the plain one.
    let pinned = sub.first().is_some_and(|s| s == "zigbuild") && target.ends_with("-linux-gnu");
    let tgt = if pinned {
        format!("{target}.{LINUX_LOADER_GLIBC}")
    } else {
        target.to_owned()
    };
    let mut outcome = run(&mut command(&sub, &tgt)?, &format!("cargo build for {tgt}"));
    if outcome.is_err() && pinned && target == env("HOST") {
        // Without zig a native build still gets its own platform, at this host's
        // glibc instead of the pinned one.
        let native = [String::from("build")];
        outcome = run(&mut command(&native, target)?, &format!("cargo build for {target}"));
    }
    outcome?;
    let produced = target_dir.join(target).join("release").join(artifact);
    if !produced.exists() {
        return Err(format!("expected library not found at {}", produced.display()));
    }
    Ok(produced)
}

/// Build + embed `openmodelica_lapack` as a dylink side module (`liblapack.wasm`)
/// for an FMU whose model calls `external "FORTRAN 77"` LAPACK. Mandatory like
/// the FMI3 adapter: a failure means a broken build environment.
///
/// `build-std=std` because the precompiled `libstd` is not PIC and a dylink side
/// module has to be; `+simd128` for faer's kernels.
fn build_lapack_dylink(crate_dir: &Path, out_dir: &Path) {
    let dest = out_dir.join("liblapack.wasm");
    let stamp = out_dir.join("liblapack.wasm.hash");
    let lapack_dir = crate_dir
        .parent()
        .expect("crate has a parent dir")
        .join("openmodelica_lapack");

    println!("cargo:rerun-if-env-changed=OMC_LAPACK_WASM");
    if let Ok(path) = std::env::var("OMC_LAPACK_WASM") {
        copy(Path::new(&path), &dest);
        std::fs::write(&stamp, format!("override:{path}")).ok();
        return;
    }
    if prebuilt_in(&dest, &stamp) {
        return;
    }

    let (hash, files) = hash_inputs(&lapack_dir, &[]);
    let hash = format!("{hash}-{}", wasm_opt_key());
    for f in &files {
        println!("cargo:rerun-if-changed={}", f.display());
    }
    if dest.exists()
        && std::fs::metadata(&dest).map(|m| m.len() > 0).unwrap_or(false)
        && std::fs::read_to_string(&stamp).ok().as_deref() == Some(&hash)
    {
        return;
    }
    if cache_get(&stamp, &hash, &[&dest]) {
        return;
    }

    match build_lapack_wasm(&lapack_dir, out_dir) {
        Ok(produced) => {
            copy(&produced, &dest);
            wasm_opt(&dest);
            std::fs::write(&stamp, &hash).ok();
            cache_put(&hash, &[&dest]);
        }
        Err(e) => panic!(
            "failed to build the LAPACK dylink module: {e}\n\
             A wasm FMU whose model calls Modelica.Math.Matrices needs it. Needs the wasm \
             target and std sources (`rustup target add wasm32-unknown-unknown`, \
             `rustup component add rust-src`); set OMC_LAPACK_WASM to a prebuilt .wasm to \
             skip the build."
        ),
    }
}

fn build_lapack_wasm(lapack_dir: &Path, out_dir: &Path) -> Result<PathBuf, String> {
    let target = "wasm32-unknown-unknown";
    let target_dir = nested_target_dir(out_dir, "lapack-dylink-target");
    let cargo = std::env::var("CARGO").unwrap_or_else(|_| "cargo".to_owned());
    let rustflags = "-Zcodegen-backend=llvm -Crelocation-model=pic \
        -Clink-arg=--experimental-pic -Clink-arg=--shared -Clink-arg=--no-entry \
        -Clink-arg=--allow-undefined -Ctarget-feature=+simd128";
    let mut cmd = Command::new(cargo);
    cmd.current_dir(lapack_dir)
        .args([
            "build",
            "-Z",
            "build-std=std,panic_abort",
            "--release",
            "--target",
            target,
        ])
        .args(["--features", "fortran-abi"])
        .arg("--target-dir")
        .arg(&target_dir)
        .env("RUSTFLAGS", rustflags);
    detach_cargo_env(&mut cmd);
    run(&mut cmd, "cargo build (LAPACK dylink)")?;
    let produced = target_dir.join(target).join("release").join("openmodelica_lapack.wasm");
    if !produced.exists() {
        return Err(format!("expected dylink wasm not found at {}", produced.display()));
    }
    Ok(produced)
}

/// What `blobs_ondemand!` in src/blobs.rs declares, and whether the file comes
/// from `openmodelica_wasi_libc`'s OUT_DIR rather than this crate's.
const ONDEMAND_BLOBS: &[(&str, bool)] = &[
    ("liblapack.wasm", false),
    ("ModelicaUtilities.wasm", true),
    ("ModelicaExternalC.wasm", true),
];

/// Read off the modules, so the index cannot drift from what they export.
/// Whether an export is a name a model's `external` declaration could name. A PIC
/// library is linked `--export-all`, which also exposes every mangled internal,
/// the loader's own `__wasm_*`/`__dso_handle` and the allocator — none callable
/// from Modelica, and 100 KB of index if left in.
fn model_callable(name: &str) -> bool {
    if matches!(name, "malloc" | "free" | "_initialize") || name.starts_with("__") {
        return false;
    }
    // `_R` is Rust's v0 mangling, `_Z` C++'s (and Rust's legacy).
    if name.starts_with("_R") || name.starts_with("_Z") {
        return false;
    }
    let mut chars = name.chars();
    chars.next().is_some_and(|c| c.is_ascii_alphabetic() || c == '_')
        && chars.all(|c| c.is_ascii_alphanumeric() || c == '_')
}

fn write_ondemand_index(out_dir: &Path) {
    let mut out = String::from("[");
    let mut written = 0;
    let wasi_dir = PathBuf::from(env("DEP_OMC_WASI_BLOBS_DIR"));
    for (file, from_wasi_libc) in ONDEMAND_BLOBS {
        let dir = if *from_wasi_libc { &wasi_dir } else { out_dir };
        let Ok(bytes) = std::fs::read(dir.join(file)) else {
            continue;
        };
        if written > 0 {
            out.push(',');
        }
        written += 1;
        out.push_str(&format!("\n  {{\"file\": {}, \"exports\": [", json_str(file)));
        let names: Vec<String> = exported_functions(&bytes)
            .into_iter()
            .filter(|n| model_callable(n))
            .collect();
        for (k, n) in names.iter().enumerate() {
            out.push_str(if k == 0 { "\n    " } else { ",\n    " });
            out.push_str(&json_str(n));
        }
        out.push_str("\n  ]}");
    }
    out.push_str("\n]\n");
    std::fs::write(out_dir.join("index.json"), out).expect("write the on-demand blob index");
}

fn json_str(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for c in s.chars() {
        match c {
            '"' | '\\' => {
                out.push('\\');
                out.push(c);
            }
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

/// Exported functions only; [`exported_names`] keeps memories and globals too.
fn exported_functions(module: &[u8]) -> std::collections::BTreeSet<String> {
    let mut out = std::collections::BTreeSet::new();
    sections(module, |id, start| {
        if id != 7 {
            return;
        }
        let mut p = start;
        for _ in 0..leb(module, &mut p) {
            let n = name(module, &mut p);
            let kind = module[p];
            p += 1;
            leb(module, &mut p); // index
            if kind == 0 {
                out.insert(n);
            }
        }
    });
    out
}

/// `wasm-opt -O3` the module in place, when CMake found binaryen. Every exported FMU
/// links these, and they are built once per omc build and stamped, so binaryen's
/// optimizer costs the export nothing: ~11% off the module, and the solver libraries'
/// inner loops get -O3 rather than only clang's.
///
/// The feature list comes from CMake (`WASM_OPT_FEATURES`) rather than `-all`: the
/// release `strip` drops the `target_features` section binaryen would auto-detect
/// from, so it defaults to MVP and rejects the bulk-memory/sign-ext ops these carry.
/// A failure is not fatal -- the unoptimized module is correct.
///
/// Not applied to what `openmodelica_wasi_libc` hands over: its side modules are
/// already optimized by wasi-libc and clang, and the vendored `wasi_snapshot_preview1`
/// adapter is a wasmtime release artifact, not a side module of ours.
fn wasm_opt(path: &Path) {
    let Some(exe) = std::env::var_os("OMC_WASM_OPT").filter(|v| !v.is_empty()) else {
        return;
    };
    let tmp = path.with_extension("opt.tmp");
    let mut cmd = Command::new(&exe);
    cmd.arg("-O3");
    for f in std::env::var("OMC_WASM_OPT_FEATURES")
        .unwrap_or_default()
        .split_whitespace()
    {
        cmd.arg(f);
    }
    let ok = cmd
        .arg(path)
        .arg("-o")
        .arg(&tmp)
        .status()
        .map(|s| s.success())
        .unwrap_or(false)
        && std::fs::metadata(&tmp).map(|m| m.len() > 0).unwrap_or(false);
    if !ok {
        std::fs::remove_file(&tmp).ok();
        // Never silently: an unoptimized blob is several times the size, and the
        // layout that comes with it is what a wasm FMU's allocator faults on.
        panic!(
            "wasm-opt failed on {}. Fix the binaryen invocation, or build with \
             -DRUST_OMC_WASM_OPT=OFF to leave every blob unoptimized.",
            path.display()
        );
    }
    std::fs::rename(&tmp, path).expect("replace the blob with the wasm-opt output");
}

/// Part of every stamp that covers a wasm-opt'd module: turning binaryen on or off
/// has to rebuild them, and a cached blob from the other setting is not equivalent.
fn wasm_opt_key() -> String {
    match std::env::var("OMC_WASM_OPT").ok().filter(|v| !v.is_empty()) {
        Some(exe) => format!(
            "opt3:{exe}:{}",
            std::env::var("OMC_WASM_OPT_FEATURES").unwrap_or_default()
        ),
        None => "noopt".to_string(),
    }
}

fn sections(module: &[u8], mut f: impl FnMut(u8, usize)) {
    let mut p = 8; // magic + version
    while p + 1 < module.len() {
        let id = module[p];
        p += 1;
        let size = leb(module, &mut p) as usize;
        f(id, p);
        p = (p + size).min(module.len());
    }
}

fn leb(b: &[u8], p: &mut usize) -> u32 {
    let (mut v, mut shift) = (0u32, 0);
    while let Some(&x) = b.get(*p) {
        *p += 1;
        v |= ((x & 0x7f) as u32) << shift;
        if x & 0x80 == 0 {
            break;
        }
        shift += 7;
    }
    v
}

fn name(b: &[u8], p: &mut usize) -> String {
    let n = leb(b, p) as usize;
    let end = (*p + n).min(b.len());
    let s = String::from_utf8_lossy(&b[*p..end]).into_owned();
    *p = end;
    s
}

/// Return the SUNDIALS/KLU wasm archives dir prebuilt by CMake.
///
/// PRIMME's archive rides in the SUNDIALS hand-off directory; the runtime's
/// `primme` feature is only servable when it is there.
fn has_primme(sundials_dir: Option<&Path>) -> bool {
    sundials_dir.is_some_and(|d| d.join("lib").join("libprimme.a").exists())
}

/// Returns `Some((dir, key))` when `OMC_SUNDIALS_WASM_DIR` is set (the key is
/// appended to the runtime stamp so sundials on/off toggles rebuild the blobs).
/// Returns `None` when the env var is absent (sundials feature disabled).
fn sundials_wasm_dir() -> Option<(PathBuf, String)> {
    println!("cargo:rerun-if-env-changed=OMC_SUNDIALS_WASM_DIR");
    let dir: PathBuf = std::env::var("OMC_SUNDIALS_WASM_DIR").ok()?.into();
    // PRIMME arriving or leaving changes the runtime's features, so it belongs in
    // the key too.
    let base = if has_primme(Some(&dir)) {
        "cmake+primme"
    } else {
        "cmake"
    };
    let key = format!("{base}:{}", archives_key(&dir.join("lib")));
    Some((dir, key))
}

/// The archives the wasip1 runtimes link, as part of the runtime stamp: cargo
/// tracks the crate's sources, not what the linker pulls in. By content, as the
/// blob store compares builds made from different checkouts.
fn archives_key(lib: &Path) -> String {
    let mut archives: Vec<PathBuf> = std::fs::read_dir(lib)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|e| e == "a"))
        .collect();
    archives.sort();
    let mut h = FNV_OFFSET;
    for p in &archives {
        println!("cargo:rerun-if-changed={}", p.display());
        h = fnv1a(h, p.file_name().unwrap_or_default().as_encoded_bytes());
        h = fnv1a(h, &file_digest(p).to_le_bytes());
    }
    format!("{h:016x}")
}

const FNV_OFFSET: u64 = 0xcbf29ce484222325;

fn fnv1a(mut h: u64, bytes: &[u8]) -> u64 {
    for &b in bytes {
        h ^= b as u64;
        h = h.wrapping_mul(0x100000001b3);
    }
    h
}

fn file_digest(path: &Path) -> u64 {
    fnv1a(FNV_OFFSET, &std::fs::read(path).unwrap_or_default())
}

/// Stable hash over the runtime crate's sources + manifests. Returns the hex
/// digest and the list of files that were hashed (for `rerun-if-changed`).
///
/// The path dependencies count too: the driver and the metadata wire format live
/// in `openmodelica_sim_meta`. Miss them and the cache serves a runtime whose
/// `decode` no longer matches the emitted blob, which fails at run time
/// (`rt_sim_start failed`), not at build time.
fn hash_inputs(runtime_dir: &Path, extra_dirs: &[PathBuf]) -> (String, Vec<PathBuf>) {
    let mut files = Vec::new();
    for d in extra_dirs {
        collect_files(d, &mut files);
    }
    // Hash the runtime crate and every crate it reaches via `path = "..."` deps,
    // discovered transitively from the Cargo.toml files: a hardcoded list silently
    // misses edits to an unlisted path-dep and bakes a stale crate into the wasm.
    let mut queue = vec![runtime_dir.to_path_buf()];
    let mut seen: std::collections::BTreeSet<PathBuf> = std::collections::BTreeSet::new();
    while let Some(dir) = queue.pop() {
        let key = std::fs::canonicalize(&dir).unwrap_or_else(|_| dir.clone());
        if !seen.insert(key) {
            continue;
        }
        // The directory too: a new file is invisible to a rerun-if-changed list
        // built from the files that existed last time.
        println!("cargo:rerun-if-changed={}", dir.join("src").display());
        collect_files(&dir.join("src"), &mut files);
        let manifest = dir.join("Cargo.toml");
        // `build.rs` too: it picks the archives and the cfgs, and is not in `src`;
        // `.cargo/config.toml` holds the crate's rustflags.
        for m in ["Cargo.toml", "Cargo.lock", "build.rs", ".cargo/config.toml"] {
            let p = dir.join(m);
            if p.exists() {
                println!("cargo:rerun-if-changed={}", p.display());
                files.push(p);
            }
        }
        for dep in path_deps(&manifest) {
            queue.push(dir.join(dep));
        }
    }
    files.sort();
    files.dedup();
    // Map path -> content, hashed deterministically (FNV-1a over sorted entries).
    let mut entries: BTreeMap<String, Vec<u8>> = BTreeMap::new();
    for f in &files {
        if let Ok(bytes) = std::fs::read(f) {
            entries.insert(f.display().to_string(), bytes);
        }
    }
    let mut h: u64 = 0xcbf29ce484222325;
    let mut feed = |bytes: &[u8]| {
        for &b in bytes {
            h ^= b as u64;
            h = h.wrapping_mul(0x100000001b3);
        }
    };
    for (name, bytes) in &entries {
        feed(name.as_bytes());
        feed(&[0]);
        feed(bytes);
        feed(&[0]);
    }
    (format!("{h:016x}"), files)
}

/// Relative `path = "..."` values from a Cargo.toml (local path dependencies).
fn path_deps(manifest: &Path) -> Vec<String> {
    let Ok(text) = std::fs::read_to_string(manifest) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for line in text.lines() {
        let Some(rest) = line.split_once("path").and_then(|(_, r)| {
            let r = r.trim_start();
            r.strip_prefix('=').map(|r| r.trim_start())
        }) else {
            continue;
        };
        let bytes = rest.as_bytes();
        if bytes.first() != Some(&b'"') {
            continue;
        }
        if let Some(end) = rest[1..].find('"') {
            out.push(rest[1..=end].to_string());
        }
    }
    out
}

fn collect_files(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    for entry in rd.flatten() {
        let p = entry.path();
        if p.is_dir() {
            collect_files(&p, out);
        } else {
            out.push(p);
        }
    }
}

fn copy(from: &Path, to: &Path) {
    std::fs::copy(from, to).unwrap_or_else(|e| panic!("copy {} -> {}: {e}", from.display(), to.display()));
}

/// The blobs this script produces are wasm whatever platform omc itself is being
/// built for, so a multi-stage CI builds them once and hands them over:
/// `OMC_WASM_PREBUILT_OUT` collects them, `OMC_WASM_PREBUILT_IN` takes them. A
/// build reading them needs no wasm toolchain, which is what lets the Windows
/// and macOS cross builds run without one. Missing from the directory, a blob is
/// built as usual. Trusted, not checked, like the per-blob overrides above.
///
/// True when `dest` was filled from the hand-over, in which case the caller is
/// done: the stamp is written so nothing downstream rebuilds it either.
fn prebuilt_in(dest: &Path, stamp: &Path) -> bool {
    println!("cargo:rerun-if-env-changed=OMC_WASM_PREBUILT_IN");
    let Some(dir) = std::env::var_os("OMC_WASM_PREBUILT_IN") else {
        return false;
    };
    let name = dest.file_name().expect("a blob has a file name");
    let src = PathBuf::from(dir).join(name);
    if !src.is_file() {
        return false;
    }
    copy(&src, dest);
    std::fs::write(stamp, format!("prebuilt:{}", src.display())).ok();
    true
}

/// Copy every blob in `out_dir` to `OMC_WASM_PREBUILT_OUT` (a later build's
/// `OMC_WASM_PREBUILT_IN`) and to `OMC_WASM_BLOB_OUT`, which the install rule ships.
fn publish_prebuilt(out_dir: &Path) {
    for var in ["OMC_WASM_PREBUILT_OUT", "OMC_WASM_BLOB_OUT"] {
        println!("cargo:rerun-if-env-changed={var}");
        let Some(dir) = std::env::var_os(var) else { continue };
        let dir = PathBuf::from(dir);
        std::fs::create_dir_all(&dir).expect("create the wasm blob directory");
        for e in std::fs::read_dir(out_dir).expect("read OUT_DIR").flatten() {
            let p = e.path();
            // The blobs only: not the nested cargo target directories, and not the
            // FMU loaders (OMC_FMU_LOADERS_OUT's job).
            let take = p.extension().is_some_and(|x| x == "wasm") || p.file_name().is_some_and(|x| x == "index.json");
            if take && p.is_file() {
                copy(&p, &dir.join(p.file_name().expect("a blob has a file name")));
            }
        }
    }
}

/// A blob store shared between builds, for CI. `OMC_WASM_BLOB_CACHE` names a
/// command run as `<command> get|put <key> <file>`, which keeps the file as
/// `<key>/<file name>`; `get` exits with 1 when it does not have it. A key is a
/// blob's stamp plus [`tool_versions`], which a stamp can leave out as long as
/// it only compares builds on one machine.
struct BlobCache {
    command: std::ffi::OsString,
    tools: String,
}

static BLOB_CACHE: OnceLock<Option<BlobCache>> = OnceLock::new();
static BLOBS_FETCHED: AtomicUsize = AtomicUsize::new(0);
static BLOBS_STORED: AtomicUsize = AtomicUsize::new(0);
static BLOB_CACHE_ERROR: Mutex<Option<String>> = Mutex::new(None);

fn blob_cache() -> Option<&'static BlobCache> {
    BLOB_CACHE
        .get_or_init(|| {
            let command = std::env::var_os("OMC_WASM_BLOB_CACHE").filter(|c| !c.is_empty())?;
            Some(BlobCache {
                command,
                tools: tool_versions(),
            })
        })
        .as_ref()
}

/// What builds the blobs besides the sources their stamps hash: the compilers and
/// linkers, this script with the nested builds' flags, and the cargo configuration
/// those builds read from the directories above them.
fn tool_versions() -> String {
    let rustc = std::env::var("RUSTC").unwrap_or_else(|_| "rustc".to_owned());
    let clang = std::env::var("OMC_WASI_CLANG").unwrap_or_else(|_| "clang".to_owned());
    let cargo = std::env::var("CARGO").unwrap_or_else(|_| "cargo".to_owned());
    let wasm_opt = std::env::var("OMC_WASM_OPT").unwrap_or_default();
    let commands: [&[&str]; 7] = [
        &[&rustc, "-vV"],
        &[&clang, "--version"],
        &[&cargo, "zigbuild", "--version"],
        &[&cargo, "xwin", "--version"],
        &["zig", "version"],
        &["python3", "-m", "ziglang", "version"],
        &[&wasm_opt, "--version"],
    ];
    let mut out = String::new();
    for c in commands {
        if let Ok(o) = Command::new(c[0]).args(&c[1..]).stdin(Stdio::null()).output() {
            out.push_str(&String::from_utf8_lossy(&o.stdout));
            out.push_str(&String::from_utf8_lossy(&o.stderr));
        }
        out.push('\0');
    }
    let crate_dir = PathBuf::from(env("CARGO_MANIFEST_DIR"));
    let cargo_home = std::env::var_os("CARGO_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".cargo")));
    let configs = crate_dir
        .ancestors()
        .skip(1)
        .map(|d| d.join(".cargo"))
        .chain(cargo_home)
        .flat_map(|d| [d.join("config.toml"), d.join("config")]);
    for f in std::iter::once(crate_dir.join("build.rs")).chain(configs) {
        out.push_str(&std::fs::read_to_string(f).unwrap_or_default());
        out.push('\0');
    }
    out
}

/// Fill `files` from the blob store, all of them or none, and stamp them as a
/// build would.
fn cache_get(stamp_file: &Path, stamp: &str, files: &[&Path]) -> bool {
    let Some(cache) = blob_cache() else {
        return false;
    };
    let key = blob_key(stamp, &cache.tools);
    let fetched = files
        .iter()
        .all(|f| blob_store(cache, "get", &key, f) && std::fs::metadata(f).is_ok_and(|m| m.len() > 0));
    if fetched {
        std::fs::write(stamp_file, stamp).ok();
        BLOBS_FETCHED.fetch_add(files.len(), Ordering::Relaxed);
    }
    fetched
}

fn cache_put(stamp: &str, files: &[&Path]) {
    let Some(cache) = blob_cache() else {
        return;
    };
    let key = blob_key(stamp, &cache.tools);
    for f in files {
        if blob_store(cache, "put", &key, f) {
            BLOBS_STORED.fetch_add(1, Ordering::Relaxed);
        }
    }
}

fn blob_key(stamp: &str, tools: &str) -> String {
    let h = fnv1a(fnv1a(fnv1a(FNV_OFFSET, stamp.as_bytes()), &[0]), tools.as_bytes());
    format!("{h:016x}")
}

/// A miss is not an error; the first error is kept for [`report_blob_cache`].
fn blob_store(cache: &BlobCache, op: &str, key: &str, file: &Path) -> bool {
    let name = file.file_name().unwrap_or_default().to_string_lossy();
    let output = Command::new(&cache.command)
        .args([op, key])
        .arg(file)
        .stdin(Stdio::null())
        .output();
    let error = match output {
        Ok(o) if o.status.success() => return true,
        Ok(o) if op == "get" && o.status.code() == Some(1) => return false,
        Ok(o) => format!(
            "{op} {name}: {}: {}",
            o.status,
            String::from_utf8_lossy(&o.stderr).trim()
        ),
        Err(e) => format!("{op} {name}: {e}"),
    };
    BLOB_CACHE_ERROR
        .lock()
        .expect("blob cache error lock")
        .get_or_insert(error.replace('\n', " "));
    false
}

fn report_blob_cache() {
    if BLOB_CACHE.get().and_then(Option::as_ref).is_none() {
        return;
    }
    let error = BLOB_CACHE_ERROR
        .lock()
        .expect("blob cache error lock")
        .take()
        .map(|e| format!("; first error: {e}"))
        .unwrap_or_default();
    println!(
        "cargo:warning=wasm blob cache: {} files fetched, {} stored{error}",
        BLOBS_FETCHED.load(Ordering::Relaxed),
        BLOBS_STORED.load(Ordering::Relaxed)
    );
}

fn env(key: &str) -> String {
    std::env::var(key).unwrap_or_else(|_| panic!("{key} not set"))
}
