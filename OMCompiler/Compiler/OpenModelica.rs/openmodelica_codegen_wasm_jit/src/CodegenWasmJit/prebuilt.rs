//! Prebuilt wasm modules for external "C" code, built per library by the package
//! manager from what `getExternalFunctions` describes, and installed into
//! `<library>/Resources/Library/wasm32-wasip1/omc-<generation>`:
//!
//! ```text
//! omc-externals.json  functions -> module, library aliases
//! *.wasm              modules for `Include` sources and `Library` annotations
//! <name>/             system libraries shared with other libraries
//! ```
//!
//! A generation is everything the package manager built with one toolchain and
//! libc. Several can be installed at once; a model takes the newest one all its
//! libraries have, and never mixes them.

use super::*;
use serde_json::Value;

pub(crate) const PREBUILT_ABI: i64 = openmodelica_wasm_jit::dylink::PREBUILT_ABI as i64;
pub(crate) use openmodelica_wasm_jit::dylink::{BUNDLE_MANIFEST as MANIFEST, GENERATION_PREFIX, generation_of};
fn read_manifest(path: &str) -> Option<Value> {
    serde_json::from_slice(&openmodelica_wasi::fs::read(path).ok()?).ok()
}

/// The generations installed in a `wasm32-wasip1` library directory.
fn generations(dir: &str) -> Vec<u64> {
    let dir = dir.trim_end_matches('/');
    let Ok(entries) = openmodelica_wasi::fs::read_dir(dir) else {
        return Vec::new();
    };
    entries
        .into_iter()
        .filter(|e| e.is_dir)
        .filter_map(|e| generation_of(&e.name))
        .filter(|g| openmodelica_wasi::fs::exists(&format!("{dir}/{GENERATION_PREFIX}{g}/{MANIFEST}")))
        .collect()
}

/// The newest generation every library with bundles among `lib_dirs` has.
/// `Err` when they have none in common.
pub(crate) fn bundle_generation<'a>(
    lib_dirs: impl IntoIterator<Item = &'a str>,
) -> std::result::Result<Option<u64>, String> {
    let mut common: Option<Vec<u64>> = None;
    for dir in lib_dirs {
        if !dir.trim_end_matches('/').ends_with("wasm32-wasip1") {
            continue;
        }
        let gens = generations(dir);
        if gens.is_empty() {
            continue;
        }
        common = Some(match common {
            None => gens,
            Some(c) => c.into_iter().filter(|g| gens.contains(g)).collect(),
        });
    }
    match common {
        None => Ok(None),
        Some(c) => c.into_iter().max().map(Some).ok_or_else(|| {
            "the prebuilt wasm modules installed for these libraries are of different generations; \
             upgrade the packages (upgradeInstalledPackages)"
                .to_string()
        }),
    }
}

/// What a manifest in `dir` names `Library="name"` as: a system library the
/// bundle shares with others, and the `NAME=value` environment it needs. Both
/// are relative to `dir`.
pub(crate) fn library_alias(dir: &str, name: &str) -> Option<(String, Vec<String>)> {
    let manifest = read_manifest(&format!("{dir}{MANIFEST}"))?;
    let alias = manifest.get("libraries")?.get(name)?;
    let module = alias.get("module")?.as_str()?;
    let env = alias
        .get("environment")
        .and_then(Value::as_object)
        .map(|e| {
            e.iter()
                .filter_map(|(k, v)| Some(format!("{k}={dir}{}", v.as_str()?)))
                .collect()
        })
        .unwrap_or_default();
    Some((format!("{dir}{module}"), env))
}

/// The `Include` modules the package manager prebuilt into the bundles of
/// generation `generation` among `lib_dirs` for the external functions of
/// `sim_code` that define any of `wanted`: the wrappers a unit compiled here
/// would have, for when it cannot be. The manifest names the module of each
/// function; another module may define the same C name differently.
pub(crate) fn prebuilt_include_modules<'a>(
    sim_code: &SimCode::SimCode,
    lib_dirs: impl IntoIterator<Item = &'a str>,
    generation: u64,
    wanted: &HashSet<&String>,
) -> Vec<ExtLibrary> {
    use openmodelica_wasm_jit::model::{EXT_ADDR_PREFIX, EXT_CALL_PREFIX, EXT_REC_PREFIX};
    let mut out: Vec<ExtLibrary> = Vec::new();
    if wanted.is_empty() {
        return out;
    }
    let bundles: Vec<(String, Value)> = lib_dirs
        .into_iter()
        .filter(|d| d.trim_end_matches('/').ends_with("wasm32-wasip1"))
        .filter_map(|d| {
            let bundle = format!("{}/{GENERATION_PREFIX}{generation}/", d.trim_end_matches('/'));
            let manifest = read_manifest(&format!("{bundle}{MANIFEST}"))?;
            Some((bundle, manifest))
        })
        .collect();
    for f in lst(&sim_code.modelInfo.functions) {
        let SimCodeFunction::Function::Function::EXTERNAL_FUNCTION { extName, includes, .. } = &**f else {
            continue;
        };
        let defines = |prefix: &str| wanted.contains(&format!("{prefix}{extName}"));
        if includes.is_empty()
            || ![EXT_CALL_PREFIX, EXT_REC_PREFIX, EXT_ADDR_PREFIX, ""]
                .into_iter()
                .any(defines)
        {
            continue;
        }
        let path = crate::CodegenWasmJitFunctions::function_path(f);
        let sources = includes.iter().map(|s| s.as_str()).collect::<Vec<_>>().join("\n");
        // A function declared inside a model is named after the component there.
        let module = bundles.iter().find_map(|(bundle, manifest)| {
            let functions = manifest.get("functions")?;
            let entry = functions.get(&path).or_else(|| {
                functions.as_object()?.values().find(|e| {
                    e.get("name").and_then(Value::as_str) == Some(extName.as_str())
                        && e.get("includes").and_then(Value::as_str) == Some(sources.as_str())
                })
            })?;
            Some(format!("{bundle}{}", entry.get("module")?.as_str()?))
        });
        let Some(file) = module.filter(|m| !out.iter().any(|l| &l.name == m)) else {
            continue;
        };
        if let Ok(bytes) = openmodelica_wasi::fs::read(&file) {
            out.push(ExtLibrary {
                name: file,
                bytes,
                fixed: true,
            });
        }
    }
    out
}
