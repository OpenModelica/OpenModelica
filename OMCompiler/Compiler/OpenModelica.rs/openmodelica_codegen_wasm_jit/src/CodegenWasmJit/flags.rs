//! Simulation flags: solver capabilities, `-s` vocabulary, the FMU flag
//! vocabulary (`fmuAcceptsFlag`, CS solvers, platforms), simflags parsing.

use super::*;

/// Whether the runtime module has CVODE and IDA.
const SUNDIALS_DRIVER: bool = openmodelica_wasm_jit::SUNDIALS;

/// What a run of an artifact can serve, for `simflags::check`. Checked at the host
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

/// The solver flags of a simulation and their values, for a menu: the names in the
/// tables of the C runtime (util/simulation_options.c), without `default`.
pub fn solver_options() -> Vec<(&'static str, Vec<&'static str>)> {
    let mut methods = vec![
        "auto",
        "dassl",
        "ida",
        "cvode",
        "gbode",
        "euler",
        "rungekutta",
        "heun",
        "impeuler",
        "trapezoid",
        "imprungekutta",
        "irksco",
        "rungekuttassc",
    ];
    if IPOPT {
        methods.push("optimization");
    }
    vec![
        ("s", methods),
        (
            "nls",
            vec!["hybrid", "kinsol", "experimental-kinsol", "newton", "mixed", "homotopy"],
        ),
        ("nlsLS", vec!["totalpivot", "lapack", "klu"]),
        ("ls", vec!["lapack", "lis", "klu", "totalpivot"]),
        ("lss", vec!["lis", "klu"]),
        ("iim", vec!["none", "symbolic"]),
        ("idaLS", vec!["dense", "klu", "spgmr", "spbcg", "sptfqmr"]),
        ("cvodeLinearMultistepMethod", vec!["CV_BDF", "CV_ADAMS"]),
        (
            "cvodeNonlinearSolverIteration",
            vec!["CV_ITER_NEWTON", "CV_ITER_FIXED_POINT"],
        ),
    ]
}

/// `CodegenWasmJit.fmuAcceptsFlag`: whether a wasm FMU can honour `-name=value` of
/// its `_flags.json`, of which the FMU reads the solver only (`parseFlags` in
/// fmu_model_interface.c).
pub fn fmuAcceptsFlag(name: ArcStr, value: ArcStr) -> bool {
    name == "s" && fmu_cs_solvers().contains(&value.as_str())
}

/// The `method=` values `buildModelFMU` accepts for a `cs`/`me_cs` wasm FMU, the
/// default first.
pub fn fmu_cs_solvers() -> Vec<&'static str> {
    match openmodelica_wasm_jit::SUNDIALS {
        true => vec!["cvode", "ida", "euler"],
        false => Vec::new(),
    }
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
