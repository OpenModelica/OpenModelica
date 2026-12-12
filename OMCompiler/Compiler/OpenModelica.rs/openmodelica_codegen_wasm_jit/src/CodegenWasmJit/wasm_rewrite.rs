//! Byte-level rewrites of emitted wasm modules: `dylink.0` sections, import
//! module renames, dropping imports/exports, scanning imports and exports.

use super::*;

fn uleb(v: u32, out: &mut Vec<u8>) {
    let mut v = v;
    loop {
        let mut b = (v & 0x7f) as u8;
        v >>= 7;
        if v != 0 {
            b |= 0x80;
        }
        out.push(b);
        if v == 0 {
            break;
        }
    }
}

/// `mem_size` bytes of `__memory_base`-relative data, `mem_align` its log2
/// alignment, and `table_size` slots from `__table_base`.
pub(super) fn add_dylink0_sized(module: &[u8], mem_size: u32, mem_align: u32, table_size: u32) -> Vec<u8> {
    let mut meminfo = Vec::new();
    for v in [mem_size, mem_align, table_size, 0] {
        uleb(v, &mut meminfo); // mem_size, mem_align, table_size, table_align
    }
    let mut sub = Vec::new();
    sub.push(1u8); // WASM_DYLINK_MEM_INFO
    uleb(meminfo.len() as u32, &mut sub);
    sub.extend_from_slice(&meminfo);
    let mut content = Vec::new();
    uleb(8, &mut content);
    content.extend_from_slice(b"dylink.0");
    content.extend_from_slice(&sub);
    let mut sec = Vec::new();
    sec.push(0u8); // custom section id
    uleb(content.len() as u32, &mut sec);
    sec.extend_from_slice(&content);
    let mut out = Vec::with_capacity(module.len() + sec.len());
    out.extend_from_slice(&module[..8]);
    out.extend_from_slice(&sec);
    out.extend_from_slice(&module[8..]);
    out
}

/// `wit_component` rejects a library exporting both `__wasm_call_ctors` and
/// `_initialize`, which is what clang's reactor mode emits. Keep the dylink
/// convention. `openmodelica_wasi_libc` does this to ModelicaExternalC at build
/// time; a model's own `Library=`/`Include=` arrives already built.
pub(super) fn drop_redundant_initialize(lib: &[u8]) -> Vec<u8> {
    let mut has_ctors = false;
    let mut has_initialize = false;
    for payload in wasmparser::Parser::new(0).parse_all(lib).flatten() {
        if let wasmparser::Payload::ExportSection(reader) = payload {
            for e in reader.into_iter().flatten() {
                has_ctors |= e.name == "__wasm_call_ctors";
                has_initialize |= e.name == "_initialize";
            }
        }
    }
    if !(has_ctors && has_initialize) {
        return lib.to_vec();
    }
    struct DropInitialize;
    impl wasm_encoder::reencode::Reencode for DropInitialize {
        type Error = std::convert::Infallible;
        fn parse_export_section(
            &mut self,
            exports: &mut wasm_encoder::ExportSection,
            section: wasmparser::ExportSectionReader<'_>,
        ) -> Result<(), wasm_encoder::reencode::Error<Self::Error>> {
            for e in section {
                let e = e?;
                if e.name != "_initialize" {
                    exports.export(e.name, self.export_kind(e.kind)?, self.external_index(e.kind, e.index)?);
                }
            }
            Ok(())
        }
    }
    use wasm_encoder::reencode::Reencode;
    let mut re = DropInitialize;
    let mut m = wasm_encoder::Module::new();
    match re.parse_core_module(&mut m, wasmparser::Parser::new(0), lib) {
        Ok(()) => m.finish(),
        Err(_) => lib.to_vec(),
    }
}

/// `resources/native_externals.txt`: the platform libraries to load and the
/// functions to serve from them, in the form `openmodelica_ext_native_marshal`
/// parses. `libs` are file names under `binaries/<platform>/`; `system` are the
/// sonames the FMU does not ship, which its loader opens through the platform's.
#[cfg(not(target_arch = "wasm32"))]
pub(super) fn native_externals_table(sigs: &[ExtCallSig], libs: &[String], system: &[String]) -> String {
    use openmodelica_wasm_jit::sig::ExtLang;
    let mut out = String::new();
    for l in libs {
        out.push_str(&format!("lib {l}\n"));
    }
    for l in system {
        out.push_str(&format!("extlib {l}\n"));
    }
    for sig in sigs {
        let mut code = String::new();
        let mut line = format!(
            "fn {} {}",
            sig.name,
            if sig.lang == ExtLang::Fortran77 { "F" } else { "C" }
        );
        match &sig.ret {
            Some(t) => {
                code.clear();
                t.write_code(&mut code);
                line.push_str(&format!(" {code}"));
            }
            None => line.push_str(" -"),
        }
        for (j, (t, out)) in sig.args.iter().enumerate() {
            code.clear();
            t.write_code(&mut code);
            let mark = if *out {
                "*"
            } else if sig.by_ref.get(j) == Some(&true) {
                "&"
            } else {
                ""
            };
            line.push_str(&format!(" {mark}{code}"));
        }
        out.push_str(&line);
        out.push('\n');
    }
    out
}
