//! The `dylink.0` metadata of a shared-everything wasm library.
//!
//! An `external "C"` library for a wasm target is a PIC dylink module: it
//! addresses data through `env.__memory_base` and the table through
//! `env.__table_base`, so the loader may place it anywhere in the simulation's
//! memory. Engine-independent — both hosts drive it.

use std::collections::HashSet;

use openmodelica_external_c::{ExtCallSig, ExtLang, SigTy};

/// The `WASM_DYLINK_MEM_INFO` subsection.
#[derive(Debug, Clone, Copy, Default)]
pub struct MemInfo {
    pub mem_size: u32,
    /// Power-of-two exponent, as stored (4 means 16-byte alignment).
    pub mem_p2align: u32,
    pub table_size: u32,
    pub table_p2align: u32,
}

impl MemInfo {
    pub fn mem_align(&self) -> u32 {
        1u32 << self.mem_p2align.min(16)
    }
}

/// A parsed `dylink.0` custom section.
#[derive(Debug, Clone, Default)]
pub struct Dylink {
    pub mem: MemInfo,
    pub needed: Vec<String>,
    /// Weakly bound imports: one that nothing defines is a null address rather
    /// than a link failure, which is how `libc.so` references things only a main
    /// module would have.
    pub weak_imports: Vec<String>,
}

const SUB_MEM_INFO: u8 = 1;
const SUB_NEEDED: u8 = 2;
const SUB_IMPORT_INFO: u8 = 4;
const SYM_WEAK: u32 = 0x01;

fn uleb(bytes: &[u8], pos: &mut usize) -> Option<u32> {
    let mut result: u64 = 0;
    let mut shift = 0;
    loop {
        let b = *bytes.get(*pos)?;
        *pos += 1;
        result |= ((b & 0x7f) as u64) << shift;
        if b & 0x80 == 0 {
            break;
        }
        shift += 7;
        if shift > 35 {
            return None;
        }
    }
    u32::try_from(result).ok()
}

fn name<'a>(bytes: &'a [u8], pos: &mut usize) -> Option<&'a str> {
    let len = uleb(bytes, pos)? as usize;
    let s = bytes.get(*pos..*pos + len)?;
    *pos += len;
    core::str::from_utf8(s).ok()
}

/// The `dylink.0` section, or `None` when the module is not a shared library —
/// which the caller reports, `-c` instead of `-shared` being an easy mistake.
pub fn parse(module: &[u8]) -> Option<Dylink> {
    // Magic + version, then (id, size, payload) sections.
    if module.len() < 8 || &module[..4] != b"\0asm" {
        return None;
    }
    let mut pos = 8;
    while pos < module.len() {
        let id = *module.get(pos)?;
        pos += 1;
        let size = uleb(module, &mut pos)? as usize;
        let end = pos.checked_add(size)?;
        if id != 0 {
            // dylink.0 precedes every non-custom section.
            return None;
        }
        let mut p = pos;
        let sec_name = name(module, &mut p)?;
        if sec_name == "dylink.0" {
            return parse_dylink0(module.get(p..end)?);
        }
        pos = end;
    }
    None
}

/// The ids and the payloads of the sections of `module`.
fn sections(module: &[u8]) -> impl Iterator<Item = (u8, &[u8])> {
    let mut pos = if module.starts_with(b"\0asm") { 8 } else { module.len() };
    std::iter::from_fn(move || {
        let id = *module.get(pos)?;
        pos += 1;
        let size = uleb(module, &mut pos)? as usize;
        let payload = module.get(pos..pos.checked_add(size)?)?;
        pos += size;
        Some((id, payload))
    })
}

/// The payload of the custom section `wanted`.
pub fn custom_section<'a>(module: &'a [u8], wanted: &str) -> Option<&'a [u8]> {
    sections(module).filter(|(id, _)| *id == 0).find_map(|(_, payload)| {
        let mut p = 0;
        (name(payload, &mut p)? == wanted).then(|| &payload[p..])
    })
}

/// The names of the functions that `module` exports.
pub fn exported_functions(module: &[u8]) -> Vec<&str> {
    const EXPORT: u8 = 7;
    const FUNC: u8 = 0;
    let Some((_, exports)) = sections(module).find(|(id, _)| *id == EXPORT) else {
        return Vec::new();
    };
    let mut pos = 0;
    let count = uleb(exports, &mut pos).unwrap_or(0);
    let export = |_| {
        let name = name(exports, &mut pos)?;
        let kind = *exports.get(pos)?;
        pos += 1;
        uleb(exports, &mut pos)?;
        Some((name, kind))
    };
    (0..count)
        .map_while(export)
        .filter(|(_, kind)| *kind == FUNC)
        .map(|(name, _)| name)
        .collect()
}

/// Whether `function` belongs to libc or to a library that omc carries.
pub fn is_system_function(function: &str) -> bool {
    static LIBC: std::sync::OnceLock<HashSet<&str>> = std::sync::OnceLock::new();
    let libc = LIBC.get_or_init(|| exported_functions(crate::LIBC_PIC()).into_iter().collect());
    libc.is_empty() || libc.contains(function) || crate::ondemand_library_for(function).is_some()
}

/// The functions of the runtime module that `libs`, those of a model by their
/// names, define too. The model and its libraries get the ones of `libs`, as in a
/// native link, but one libc and one LAPACK.
pub fn replaced_functions<'a>(
    libs: impl IntoIterator<Item = (&'a str, &'a [u8])>,
    in_runtime: impl Fn(&str) -> bool,
) -> Vec<String> {
    libs.into_iter()
        .filter(|(name, _)| !crate::EXT_FAMILY.iter().any(|(carried, _)| carried == name))
        .flat_map(|(_, module)| exported_functions(module))
        .filter(|f| in_runtime(f) && !is_system_function(f))
        .map(str::to_string)
        .collect()
}

fn parse_dylink0(body: &[u8]) -> Option<Dylink> {
    let mut out = Dylink::default();
    let mut pos = 0usize;
    while pos < body.len() {
        let id = *body.get(pos)?;
        pos += 1;
        let size = uleb(body, &mut pos)? as usize;
        let end = pos.checked_add(size)?;
        match id {
            SUB_MEM_INFO => {
                let mut p = pos;
                out.mem = MemInfo {
                    mem_size: uleb(body, &mut p)?,
                    mem_p2align: uleb(body, &mut p)?,
                    table_size: uleb(body, &mut p)?,
                    table_p2align: uleb(body, &mut p)?,
                };
            }
            SUB_NEEDED => {
                let mut p = pos;
                let count = uleb(body, &mut p)?;
                for _ in 0..count {
                    out.needed.push(name(body, &mut p)?.to_string());
                }
            }
            SUB_IMPORT_INFO => {
                let mut p = pos;
                let count = uleb(body, &mut p)?;
                for _ in 0..count {
                    let _module = name(body, &mut p)?;
                    let field = name(body, &mut p)?;
                    if uleb(body, &mut p)? & SYM_WEAK != 0 {
                        out.weak_imports.push(field.to_string());
                    }
                }
            }
            _ => {}
        }
        pos = end;
    }
    Some(out)
}

/// Round `addr` up to `align` (a power of two).
pub fn align_up(addr: u32, align: u32) -> u32 {
    let align = align.max(1);
    addr.wrapping_add(align - 1) & !(align - 1)
}

/// The stack a loaded library runs on, shared by every side library (they share
/// one `env.__stack_pointer`) and separate from the runtime's own.
pub const SIDE_STACK_SIZE: u32 = 512 * 1024;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_mem_info_and_needed() {
        let mut body = Vec::new();
        body.push(SUB_MEM_INFO);
        body.push(4);
        body.extend_from_slice(&[52, 2, 0, 0]);
        body.push(SUB_NEEDED);
        let needed = b"libc.so";
        body.push((1 + 1 + needed.len()) as u8);
        body.push(1);
        body.push(needed.len() as u8);
        body.extend_from_slice(needed);

        let mut sec = Vec::new();
        sec.push(8u8);
        sec.extend_from_slice(b"dylink.0");
        sec.extend_from_slice(&body);

        let mut module = Vec::new();
        module.extend_from_slice(b"\0asm\x01\0\0\0");
        module.push(0); // custom section
        module.push(sec.len() as u8);
        module.extend_from_slice(&sec);

        let d = parse(&module).expect("dylink.0 parses");
        assert_eq!(d.mem.mem_size, 52);
        assert_eq!(d.mem.mem_align(), 4);
        assert_eq!(d.needed, vec!["libc.so".to_string()]);
    }

    #[test]
    fn exports_are_functions_only() {
        // The function `f` and the memory `m`, after an empty custom section.
        let module = b"\0asm\x01\0\0\0\x00\x02\x01c\x07\x09\x02\x01f\x00\x00\x01m\x02\x00";
        assert_eq!(exported_functions(module), ["f"]);
        assert!(exported_functions(b"\0asm\x01\0\0\0").is_empty());
    }

    #[test]
    fn a_module_without_dylink0_is_not_a_library() {
        let module = b"\0asm\x01\0\0\0";
        assert!(parse(module).is_none());
    }

    #[test]
    fn align_up_rounds_to_power_of_two() {
        assert_eq!(align_up(0, 16), 0);
        assert_eq!(align_up(1, 16), 16);
        assert_eq!(align_up(16, 16), 16);
        assert_eq!(align_up(17, 16), 32);
    }
}

// ── choosing the libraries a model needs ────────────────────────────────────

/// The libraries omc carries that a model reaching `symbols` has to be given,
/// **dependencies first** — the order the native loader places `libc.so` in.
/// Placed the other way, an import can only get a host trampoline, which is slow
/// and, on wasmer's js backend, wrong: it passes an `i64` through a JS number, so
/// HDF5's `hid_t` arguments fail to convert.
///
/// The index (`wasm-blobs/index.json`) names only the entry points a model can
/// declare; the rest follows from `dylink.0` NEEDED. A model that scans a string
/// is given ModelicaExternalC alone; one that reads a table is given zlib → HDF5
/// → ModelicaMatIO → ModelicaIO → ModelicaStandardTables.
pub fn libraries_for(symbols: impl IntoIterator<Item = impl AsRef<str>>) -> Vec<&'static str> {
    let mut wanted: Vec<&'static str> = Vec::new();
    for sym in symbols {
        let Some(file) = crate::ondemand_library_for(sym.as_ref()) else {
            continue;
        };
        push_with_needed(file, &mut wanted);
    }
    wanted
}

/// The manifest of a bundle of prebuilt modules, which the package manager
/// installs into `Resources/Library/wasm32-wasip1/omc-<generation>`.
pub const BUNDLE_MANIFEST: &str = "omc-externals.json";
pub const GENERATION_PREFIX: &str = "omc-";
/// What omc's loader expects of a bundle: the manifest, the wrappers' names and C
/// calling convention, the host imports. Not the toolchain or libc that built it.
pub const PREBUILT_ABI: i32 = 2;

pub fn generation_of(name: &str) -> Option<u64> {
    name.strip_prefix(GENERATION_PREFIX)?.parse().ok()
}

/// [`libraries_for`] `symbols`, and the libraries omc carries that `libs` (a
/// model's own) name in NEEDED, as a library linked against `liblapack.wasm` does.
pub fn carried_libraries<'a>(
    symbols: impl IntoIterator<Item = impl AsRef<str>>,
    libs: impl IntoIterator<Item = &'a [u8]>,
) -> Vec<&'static str> {
    let mut wanted = libraries_for(symbols);
    for bytes in libs {
        let Some(dl) = parse(bytes) else { continue };
        for dep in dl.needed {
            if let Some((known, _)) = crate::EXT_FAMILY.iter().find(|(f, _)| *f == dep) {
                push_with_needed(known, &mut wanted);
            }
        }
    }
    wanted
}

/// Everything `file` needs, then `file`.
fn push_with_needed(file: &'static str, out: &mut Vec<&'static str>) {
    if out.contains(&file) {
        return;
    }
    // Before the recursion, so a cycle cannot spin.
    out.push(file);
    let at = out.len() - 1;
    let Some(bytes) = crate::ext_library(file) else { return };
    let Some(dl) = parse(bytes) else { return };
    for dep in dl.needed {
        // The name a dependency was linked under is the file it ships as; only a
        // library omc carries can be resolved here, and `libc.so` is always given.
        let Some((known, _)) = crate::EXT_FAMILY.iter().find(|(f, _)| *f == dep) else {
            continue;
        };
        push_with_needed(known, out);
    }
    // Everything the recursion added belongs in front of this one.
    let me = out.remove(at);
    out.push(me);
}

/// Whether the import can bind straight to the library's export: every argument
/// and the result already have the representation C expects, so nothing has to be
/// converted. `Ptr` qualifies — an external object is an opaque handle only the
/// library dereferences.
pub fn is_direct_call(sig: &ExtCallSig) -> bool {
    fn scalar(t: &SigTy) -> bool {
        matches!(t, SigTy::Int | SigTy::Real | SigTy::Bool | SigTy::Ptr)
    }
    sig.lang == ExtLang::C
        && sig
            .args
            .iter()
            .enumerate()
            .all(|(j, (t, is_out))| !*is_out && !sig.passes_by_ref(j, t) && scalar(t))
        && sig.ret.as_ref().is_none_or(scalar)
}

/// The module a bundle's manifest aliases `name` to: a `Library` name, or a
/// NEEDED one (`libc++.so`).
pub fn bundle_alias(bundle: &std::path::Path, name: &str) -> Option<std::path::PathBuf> {
    let text = openmodelica_wasi::fs::read(&bundle.join(BUNDLE_MANIFEST).display().to_string()).ok()?;
    let manifest: serde_json::Value = serde_json::from_slice(&text).ok()?;
    Some(bundle.join(manifest.get("libraries")?.get(name)?.get("module")?.as_str()?))
}
