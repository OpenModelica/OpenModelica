//! The wasm libraries of a model: exports the component linker rejects, and the
//! table of the functions that a native library serves.

use super::*;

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

/// The natives table: the platform libraries to load and the functions to serve
/// from them, in the form `openmodelica_ext_native_marshal` parses. `libs` are
/// paths; `system` are sonames, which the platform's loader searches for.
#[cfg(not(target_arch = "wasm32"))]
pub(super) fn native_externals_table(sigs: &[ExtCallSig], libs: &[String], system: &[String]) -> String {
    use openmodelica_external_c::ExtLang;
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
