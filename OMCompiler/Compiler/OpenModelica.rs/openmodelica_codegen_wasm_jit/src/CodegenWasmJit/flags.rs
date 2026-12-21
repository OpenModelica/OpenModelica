//! Simulation flags: solver capabilities, `-s` vocabulary, the FMU flag
//! vocabulary (`fmuAcceptsFlag`, CS solvers, platforms), simflags parsing.

use super::*;

/// Whether the runtime module has CVODE and IDA.
const SUNDIALS_DRIVER: bool = openmodelica_wasm_jit::SUNDIALS;

/// What the wasm-jit runtimes can serve, for `simflags::check`. Checked at the host
/// parse, where a rejection still has a message channel to report on.
const CAPABILITIES: simflags::Capabilities = simflags::Capabilities {
    klu: openmodelica_wasm_jit::SUNDIALS,
    kinsol: openmodelica_wasm_jit::SUNDIALS,
    lis: openmodelica_wasm_jit::SUNDIALS,
    ida: SUNDIALS_DRIVER,
    cvode: SUNDIALS_DRIVER,
    // Served by the driver's per-step deadline, so every engine has it.
    alarm: true,
    // The `.mat` is written here, where a regex engine is available.
    variable_filter: true,
    // `optimize()`'s solver: omc's Ipopt, which the runtime imports.
    optimization: IPOPT,
    // A `simulate()` run drives the whole trajectory, which is all QSS can do.
};

#[cfg(not(target_arch = "wasm32"))]
const IPOPT: bool = openmodelica_sim_meta::optimization::host::LINKED;
#[cfg(target_arch = "wasm32")]
const IPOPT: bool = false;

/// The solver values a caller may offer for this build, so a menu built from it
/// cannot disagree with [`install_sim_flags`]'s check.
pub fn solver_options() -> Vec<(&'static str, Vec<&'static str>)> {
    simflags::supported(CAPABILITIES)
}

/// What an exported wasm FMU can serve: its runtime has the solver archives
/// linked in when this omc was built with them.
fn fmu_capabilities() -> simflags::Capabilities {
    simflags::Capabilities {
        klu: openmodelica_wasm_jit::SUNDIALS,
        kinsol: openmodelica_wasm_jit::SUNDIALS,
        lis: openmodelica_wasm_jit::SUNDIALS,
        ida: openmodelica_wasm_jit::SUNDIALS,
        cvode: openmodelica_wasm_jit::SUNDIALS,
        // The driver's per-step deadline comes along; a regex engine does not.
        alarm: true,
        variable_filter: false,
        // An FMU has no notion of an optimization problem.
        optimization: false,
        // A Co-Simulation FMU steps to communication points; QSS cannot be stepped.
    }
}

/// `CodegenWasmJit.fmuAcceptsFlag`: whether a wasm FMU can honour `-name=value`
/// (an empty value for a flag that takes none). One it cannot is better dropped
/// where it comes from than baked into `_flags.json`, where it would only
/// surface at the importer's `instantiate`.
pub fn fmuAcceptsFlag(name: ArcStr, value: ArcStr) -> bool {
    fmu_accepts_flag(name.as_str(), value.as_str())
}

/// Flags the importer owns: it sets start values through `fmi3Set*` and decides
/// when the co-simulation ends. `-variableFilter` is refused by [`fmu_capabilities`].
const IMPORTER_FLAGS: &[&str] = &["override", "overrideFile", "steadyState", "steadyStateTol"];

fn fmu_accepts_flag(name: &str, value: &str) -> bool {
    if name == "s" {
        // Baked into the component rather than parsed at instantiation, so only
        // what it linked can serve it.
        return fmu_cs_solvers().contains(&value);
    }
    if IMPORTER_FLAGS.contains(&name) {
        return false;
    }
    let arg = if value.is_empty() {
        format!("-{name}")
    } else {
        format!("-{name}={value}")
    };
    match simflags::parse(&["model".to_string(), arg]) {
        Ok(f) => simflags::check(&f, fmu_capabilities()).is_ok(),
        Err(_) => false,
    }
}

/// The `method=` values `buildModelFMU` accepts for a `cs`/`me_cs` wasm FMU.
pub fn fmu_cs_solvers() -> Vec<&'static str> {
    simflags::supported(fmu_capabilities())
        .into_iter()
        .find(|(flag, _)| *flag == "s")
        .map(|(_, v)| v)
        .unwrap_or_default()
}

/// `CodegenWasmJit.fmuCsSolvers`: [`fmu_cs_solvers`] for the MetaModelica side,
/// which folds an accepted `method=` into the FMU's `_flags.json`.
pub fn fmuCsSolvers() -> List<ArcStr> {
    fmu_cs_solvers().into_iter().map(ArcStr::from).collect()
}

/// The `platforms=` values `buildModelFMU` can serve besides `"wasm"`: those this
/// omc has a loader library for.
pub fn fmu_platforms() -> Vec<String> {
    native_fmu::available()
}

/// The `platforms=` values `buildModelFMU` links for `--simCodeTarget=cranelift`.
#[cfg(feature = "native")]
pub fn fmu_lld_platforms() -> Vec<String> {
    super::fmu_link::platforms().into_iter().map(str::to_string).collect()
}

/// Parse `simflags` as an argv and install the result for this run. omc hands the
/// flags over as one string, which for every other target a shell splits into the
/// executable's argv; `argv[0]` stands in for the program name a WASI command would
/// see, so the same parser serves this path and a standalone `wasmtime model.wasm …`
/// run.
#[cfg(all(feature = "artifact", not(target_arch = "wasm32")))]
pub(super) fn install_sim_flags(simflags: &str) -> std::result::Result<simflags::SimFlags, String> {
    let argv: Vec<String> = core::iter::once("model".to_string())
        .chain(split_simflags(simflags))
        .collect();
    let f = simflags::parse(&argv)?;
    simflags::check(&f, CAPABILITIES)?;
    simflags::set_flags(f.clone());
    Ok(f)
}

/// Split `simflags` as the shell splits `CevalScriptBackend`'s `sim_call` for every
/// other target: on whitespace outside quotes, `'…'`/`"…"` removed.
pub(super) fn split_simflags(s: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut quote: Option<char> = None;
    let mut started = false;
    for c in s.chars() {
        match (quote, c) {
            (Some(q), c) if c == q => quote = None,
            (Some(_), c) => cur.push(c),
            (None, '\'' | '"') => {
                quote = Some(c);
                started = true;
            }
            (None, c) if c.is_whitespace() => {
                if started {
                    out.push(core::mem::take(&mut cur));
                    started = false;
                }
            }
            (None, c) => {
                cur.push(c);
                started = true;
            }
        }
    }
    if started {
        out.push(cur);
    }
    out
}
