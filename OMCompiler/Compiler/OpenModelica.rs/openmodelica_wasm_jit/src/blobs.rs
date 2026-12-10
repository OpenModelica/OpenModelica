//! The wasm artifacts omc runs, links into what it exports, and loads a model's
//! external "C" on top of. Shipped as files under `lib/wasm32-wasip1/omc` and read
//! on first use: 30 MB of an omc, identical on every platform, and carried twice
//! over by a macOS universal build. The browser build has no filesystem and embeds
//! them instead, all but the [`ondemand`] ones. A blob that was not built, or whose
//! file is missing, is an empty slice -- which the callers already read as "cannot".

#![allow(non_snake_case)]

/// In order: `OMC_WASM_BLOB_DIR`, the install tree, then the build directories they
/// came from, so an omc run out of a build tree (which has no install) still works.
/// Resolved per call, not cached: the installation directory is not necessarily
/// known the first time a blob is wanted, and caching the list would then pin the
/// install tree out of it for the life of the process. `Settings` caches the
/// lookup itself, and the bytes are cached per blob by the caller.
#[cfg(not(target_arch = "wasm32"))]
fn load(file: &str) -> &'static [u8] {
    use std::path::PathBuf;
    let mut dirs = Vec::new();
    if let Some(d) = std::env::var_os("OMC_WASM_BLOB_DIR") {
        dirs.push(PathBuf::from(d));
    }
    if let Ok(home) = openmodelica_util::Settings::getInstallationDirectoryPath() {
        dirs.push(PathBuf::from(home.as_str()).join("lib/wasm32-wasip1/omc"));
    }
    dirs.push(PathBuf::from(env!("OUT_DIR")));
    dirs.push(PathBuf::from(env!("OMC_WASI_BLOB_DIR")));
    for dir in dirs {
        if let Ok(bytes) = std::fs::read(dir.join(file)) {
            return Vec::leak(bytes);
        }
    }
    &[]
}

#[cfg(target_arch = "wasm32")]
macro_rules! blob_bytes {
    ($dir:expr, $file:expr) => {
        include_bytes!(concat!($dir, "/", $file))
    };
}

#[cfg(not(target_arch = "wasm32"))]
macro_rules! blob_bytes {
    ($dir:expr, $file:expr) => {{
        static BYTES: std::sync::OnceLock<&'static [u8]> = std::sync::OnceLock::new();
        *BYTES.get_or_init(|| load($file))
    }};
}

macro_rules! blobs {
    ($dir:expr, $($(#[$doc:meta])* $name:ident = $file:expr;)*) => {$(
        $(#[$doc])*
        pub fn $name() -> &'static [u8] {
            blob_bytes!($dir, $file)
        }
    )*};
}

/// Blobs the browser build does not embed; its bundle ships them as files.
#[cfg(target_arch = "wasm32")]
pub mod ondemand {
    use std::cell::RefCell;
    use std::collections::HashMap;

    thread_local! {
        static SOURCE: RefCell<Option<fn(&str) -> Option<Vec<u8>>>> = const { RefCell::new(None) };
        static CACHE: RefCell<HashMap<&'static str, &'static [u8]>> = RefCell::new(HashMap::new());
    }

    pub fn set_source(f: fn(&str) -> Option<Vec<u8>>) {
        SOURCE.with(|s| *s.borrow_mut() = Some(f));
    }

    /// A failed fetch is not cached, so the next simulation tries again.
    pub fn get(file: &'static str) -> &'static [u8] {
        if let Some(b) = CACHE.with(|c| c.borrow().get(file).copied()) {
            return b;
        }
        let Some(src) = SOURCE.with(|s| *s.borrow()) else {
            return &[];
        };
        let Some(bytes) = src(file).filter(|v| !v.is_empty()) else {
            return &[];
        };
        let bytes: &'static [u8] = Vec::leak(bytes);
        CACHE.with(|c| c.borrow_mut().insert(file, bytes));
        bytes
    }
}

macro_rules! blobs_ondemand {
    ($dir:expr, $($(#[$doc:meta])* $name:ident = $file:literal;)*) => {$(
        $(#[$doc])*
        pub fn $name() -> &'static [u8] {
            #[cfg(target_arch = "wasm32")]
            {
                ondemand::get($file)
            }
            #[cfg(not(target_arch = "wasm32"))]
            {
                blob_bytes!($dir, $file)
            }
        }
    )*};
}

blobs_ondemand! {env!("OUT_DIR"),
    /// `openmodelica_lapack` as a PIC dylink library, loaded into the simulation's
    /// memory (or linked into an FMU) when a model's `external "FORTRAN 77"` calls
    /// reach it. 1.3 MB most sessions never ask for, hence on demand.
    LAPACK_DYLINK = "liblapack.wasm";

    /// `[{"file": …, "exports": […]}]`, so a name is looked up before anything is fetched.
    ONDEMAND_INDEX = "index.json";

    /// The wasm-jit runtime module: the C+Rust simulation runtime, the C runtime,
    /// the solvers and libc, which the model module links against. Empty when it
    /// could not be built.
    C_RUNTIME_WASIP1 = "c_runtime_wasip1.wasm";
    /// That runtime as a side module with the FMI 3.0 component interfaces, which
    /// a wasm FMU links beside `libc.so` and the model.
    FMU_RUNTIME_WASIP1 = "fmu_runtime_wasip1.wasm";
}

/// Symbol -> blob file. Cached even when it fails, so a bundle with no index is not
/// fetched again for every name.
fn ondemand_index() -> Option<&'static std::collections::HashMap<String, String>> {
    static MAP: std::sync::OnceLock<Option<std::collections::HashMap<String, String>>> = std::sync::OnceLock::new();
    MAP.get_or_init(|| {
        let json = serde_json::from_slice::<serde_json::Value>(ONDEMAND_INDEX()).ok()?;
        let mut map = std::collections::HashMap::new();
        for entry in json.as_array()? {
            let (Some(file), Some(exports)) = (
                entry.get("file").and_then(|f| f.as_str()),
                entry.get("exports").and_then(|e| e.as_array()),
            ) else {
                continue;
            };
            for name in exports.iter().filter_map(|n| n.as_str()) {
                map.insert(name.to_owned(), file.to_owned());
            }
        }
        Some(map)
    })
    .as_ref()
}

pub fn ondemand_library_for(symbol: &str) -> Option<&'static str> {
    ondemand_index()?.get(symbol).map(String::as_str)
}

/// No index means no on-demand libraries: not the same as a name none exports.
pub fn ondemand_index_read() -> bool {
    ondemand_index().is_some()
}

// Produced by openmodelica_wasi_libc's build.rs; its OUT_DIR reaches this one
// through that crate's `links` metadata (see both build.rs).
blobs_ondemand! {env!("OMC_WASI_BLOB_DIR"),
    /// A `-fPIC` wasi-libc `libc.so` for omc's own side modules (the solvers an
    /// exported FMU links), and for a model whose libraries bring no libc.
    LIBC_PIC = "libc_pic.wasm";
    /// The ModelicaUtilities.h functions for a host-free FMU, whose libraries
    /// cannot import them from a host.
    MODELICA_UTILITIES_DYLINK = "ModelicaUtilities.wasm";
    /// The MSL's ModelicaExternalC, for a model that names it without a library
    /// that brings a wasm build of it, as the C target links omc's own.
    MODELICA_EXTERNAL_C_DYLINK = "ModelicaExternalC.wasm";
}

blobs! {env!("OMC_WASI_BLOB_DIR"),
    /// The dummy `usertab` the MSL's tables import, separate so it can be linked
    /// last; 400 bytes, so embedded rather than fetched.
    USERTAB_DYLINK = "usertab_dylink.wasm";
    /// The `wasi_snapshot_preview1` -> preview2 reactor adapter.
    WASI_P1_ADAPTER = "wasi_snapshot_preview1.reactor.wasm";
}

/// The shared libraries omc carries, by the file name `dylink.0` NEEDED uses:
/// LAPACK, which needs no libc, the ModelicaUtilities.h functions and the MSL's
/// ModelicaExternalC. The libraries' own C code and their libc come with them.
/// Nothing here is linked unconditionally; see `dylink::libraries_for`.
pub const EXT_FAMILY: &[(&str, fn() -> &'static [u8])] = &[
    ("liblapack.wasm", LAPACK_DYLINK),
    ("ModelicaUtilities.wasm", MODELICA_UTILITIES_DYLINK),
    ("ModelicaExternalC.wasm", MODELICA_EXTERNAL_C_DYLINK),
];

/// The bytes of a library named by [`EXT_FAMILY`] or a NEEDED entry.
pub fn ext_library(file: &str) -> Option<&'static [u8]> {
    EXT_FAMILY
        .iter()
        .find(|(f, _)| *f == file)
        .map(|(_, b)| b())
        .filter(|b| !b.is_empty())
}
