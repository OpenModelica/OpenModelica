//! Builds the [`SimMeta`] the shared driver runs on, from `MODEL_DATA` and the
//! init XML.
//!
//! The result-signal list is C's `mat4_init4` order -- time, real variables,
//! integer variables, boolean variables, the parameters, then the aliases -- so
//! the `.mat` this runtime writes has the same signals in the same places as the
//! one the C runtime writes for the same model.

use core::ffi::{c_char, c_long};

use openmodelica_sim_meta::VarTy;
use openmodelica_sim_meta::{InputVar, Layout, MetaKind, MetaVar, Neg, ParamVars, SimMeta, SotiVars, WTy, var_filter};
use openmodelica_solvers::omclog;

use crate::abi::*;
use crate::model_data::InitXml;

fn cstr(p: *const c_char) -> String {
    if p.is_null() {
        return String::new();
    }
    unsafe { core::ffi::CStr::from_ptr(p) }.to_string_lossy().into_owned()
}

/// C's `printArrayName`: one name per scalar element, row-major subscripts inside
/// one pair of brackets. A state derivative keeps its `der(...)` parentheses
/// around the subscript.
fn scalar_names(name: &str, dim: &DIMENSION_INFO, is_state_derivative: bool) -> Vec<String> {
    if dim.numberOfDimensions == 0 || dim.dimensions.is_null() {
        return vec![name.to_string()];
    }
    let sizes: Vec<usize> = (0..dim.numberOfDimensions)
        .map(|k| unsafe { (*dim.dimensions.add(k)).start.max(0) as usize })
        .collect();
    let base = if is_state_derivative {
        name.strip_suffix(')').unwrap_or(name)
    } else {
        name
    };
    (0..dim.scalar_length)
        .map(|linear| {
            let mut rem = linear;
            let mut out = base.to_string();
            for k in 0..sizes.len() {
                let stride: usize = sizes[k + 1..].iter().product();
                let ix = rem / stride + 1;
                rem %= stride;
                out.push(if k == 0 { '[' } else { ',' });
                out.push_str(&ix.to_string());
            }
            out.push(']');
            if is_state_derivative {
                out.push(')');
            }
            out
        })
        .collect()
}

/// C's `printArrayDescription`: the comment, with the unit appended in brackets.
fn description(comment: &str, unit: &str) -> String {
    if unit.is_empty() {
        comment.to_string()
    } else {
        format!("{comment} [{unit}]")
    }
}

fn filter_bits(filter_output: c_int_t, is_alias: bool) -> u8 {
    let mut bits = 0u8;
    if filter_output != 0 {
        bits |= var_filter::FILTERED;
    }
    if is_alias {
        bits |= var_filter::ALIAS;
    }
    bits
}

type c_int_t = core::ffi::c_int;

/// The unit of each variable group, straight from the XML (`modelData` keeps it
/// as a MetaModelica string this runtime does not build).
struct Units<'a> {
    xml: &'a InitXml,
}

impl Units<'_> {
    fn attr(&self, class_type: &str, index: usize, attr: &str) -> String {
        self.xml
            .group(class_type)
            .get(index)
            .and_then(|o| o.as_ref())
            .map(|v| v.get(attr).into_owned())
            .unwrap_or_default()
    }
    fn get(&self, class_type: &str, index: usize) -> String {
        self.attr(class_type, index, "unit")
    }
    /// `(unit, displayUnit, isDiscrete)` of a variable.
    fn meta(&self, class_type: &str, index: usize) -> (String, String, bool) {
        (
            self.get(class_type, index),
            self.attr(class_type, index, "displayUnit"),
            self.attr(class_type, index, "isDiscrete") == "true",
        )
    }
    /// FMI's `relativeQuantity`; only a Real declares one.
    fn relative(&self, class_type: &str, index: usize) -> bool {
        self.attr(class_type, index, "relativeQuantity") == "true"
    }
}

pub fn build(data: *mut DATA, thread_data: *mut threadData_t, xml: &InitXml, layout: &Layout, prefix: &str) -> SimMeta {
    let md: &MODEL_DATA = unsafe { &*(*data).modelData };
    let si: &SIMULATION_INFO = unsafe { &*(*data).simulationInfo };
    let units = Units { xml };
    // C's `CONFIG_VERSION`, which only the `-reconcile*` reports sign themselves
    // with; the compiler that wrote the XML put its own version there.
    let version = xml
        .md("generationTool")
        .trim_start_matches("OpenModelica Compiler ")
        .to_string();

    let mut vars: Vec<MetaVar> = Vec::new();
    vars.push(MetaVar {
        name: "time".into(),
        comment: "Simulation time [s]".into(),
        unit: "s".into(),
        display_unit: String::new(),
        relative_quantity: false,
        ty: VarTy::Real,
        discrete: false,
        kind: MetaKind::Time,
        filter: 0,
        unvarying: false,
        enumeration: None,
    });

    // Real variables: states, derivatives, then the algebraic ones. Their result
    // column is the scalar index plus one (column 0 is time). `real_names` is the
    // same names in scalar-index order, which `-s optimization` quotes.
    let mut real_names: Vec<String> = vec![String::new(); md.nVariablesReal.max(0) as usize];
    for a in 0..md.nVariablesRealArray as usize {
        let v = unsafe { &*md.realVarsData.add(a) };
        let base = unsafe { *si.realVarsIndex.add(a) };
        let is_der = (md.nStatesArray as usize..2 * md.nStatesArray as usize).contains(&a);
        let group = if a < md.nStatesArray as usize {
            "rSta"
        } else if is_der {
            "rDer"
        } else {
            "rAlg"
        };
        let index = if group == "rAlg" {
            a - 2 * md.nStatesArray as usize
        } else {
            a % md.nStatesArray.max(1) as usize
        };
        let (unit, display_unit, discrete) = units.meta(group, index);
        let relative_quantity = units.relative(group, index);
        for (k, name) in scalar_names(&cstr(v.info.name), &v.dimension, is_der)
            .into_iter()
            .enumerate()
        {
            if let Some(slot) = real_names.get_mut(base + k) {
                *slot = name.clone();
            }
            vars.push(MetaVar {
                name,
                comment: description(&cstr(v.info.comment), &unit),
                unit: unit.clone(),
                display_unit: display_unit.clone(),
                relative_quantity,
                ty: VarTy::Real,
                discrete,
                kind: MetaKind::Column {
                    col: (base + k) as u32 + 1,
                    negate: Neg::None,
                },
                filter: filter_bits(v.filterOutput, false),
                unvarying: v.time_unvarying != 0,
                enumeration: None,
            });
        }
    }

    // C writes the `$Sensitivities.<par>.<state>` results after the reals, only
    // under `-idaSensitivity`; the first `nSensitivityParamVars` entries of the
    // array are the parameters differentiated against.
    let n_sens_par = md.nSensitivityParamVars.max(0) as usize;
    let mut sens_params = Vec::new();
    if unsafe { crate::support::omc_flag[FLAG_IDAS] } != 0 {
        for i in 0..n_sens_par {
            let v = unsafe { &*md.realSensitivityData.add(i) };
            let name = cstr(v.info.name);
            let off = (0..md.nParametersRealArray as usize)
                .find(|&a| cstr(unsafe { (*md.realParameterData.add(a)).info.name }) == name)
                .map(|a| layout.rparam_off + unsafe { *si.realParamsIndex.add(a) } as u32 * 8);
            sens_params.extend(off);
        }
        for i in n_sens_par..md.nSensitivityVars.max(0) as usize {
            let v = unsafe { &*md.realSensitivityData.add(i) };
            vars.push(MetaVar {
                name: cstr(v.info.name),
                comment: cstr(v.info.comment),
                unit: String::new(),
                display_unit: String::new(),
                relative_quantity: false,
                ty: VarTy::Real,
                discrete: false,
                kind: MetaKind::Column {
                    col: layout.sens_col0() + (i - n_sens_par) as u32,
                    negate: Neg::None,
                },
                filter: filter_bits(v.filterOutput, false),
                unvarying: v.time_unvarying != 0,
                enumeration: None,
            });
        }
    }

    let int_col0 = layout.n_reals_row();
    for a in 0..md.nVariablesIntegerArray as usize {
        let v = unsafe { &*md.integerVarsData.add(a) };
        let base = unsafe { *si.integerVarsIndex.add(a) };
        let (unit, display_unit, _) = units.meta("iAlg", a);
        let enumeration = xml.enumeration("iAlg", a);
        for (k, name) in scalar_names(&cstr(v.info.name), &v.dimension, false)
            .into_iter()
            .enumerate()
        {
            vars.push(MetaVar {
                name,
                comment: cstr(v.info.comment),
                unit: unit.clone(),
                display_unit: display_unit.clone(),
                relative_quantity: false,
                ty: VarTy::Integer,
                discrete: true,
                kind: MetaKind::Column {
                    col: int_col0 + (base + k) as u32,
                    negate: Neg::None,
                },
                filter: filter_bits(v.filterOutput, false),
                unvarying: v.time_unvarying != 0,
                enumeration: enumeration.clone(),
            });
        }
    }
    let bool_col0 = int_col0 + layout.n_int_alg();
    for a in 0..md.nVariablesBooleanArray as usize {
        let v = unsafe { &*md.booleanVarsData.add(a) };
        let base = unsafe { *si.booleanVarsIndex.add(a) };
        for (k, name) in scalar_names(&cstr(v.info.name), &v.dimension, false)
            .into_iter()
            .enumerate()
        {
            vars.push(MetaVar {
                name,
                comment: cstr(v.info.comment),
                unit: String::new(),
                display_unit: String::new(),
                relative_quantity: false,
                ty: VarTy::Boolean,
                discrete: true,
                kind: MetaKind::Column {
                    col: bool_col0 + (base + k) as u32,
                    negate: Neg::None,
                },
                filter: filter_bits(v.filterOutput, false),
                unvarying: v.time_unvarying != 0,
                enumeration: None,
            });
        }
    }
    // After the sensitivities, as interned ids.
    let str_col0 = layout.sens_col0() + layout.n_sens;
    for a in 0..md.nVariablesStringArray as usize {
        let v = unsafe { &*md.stringVarsData.add(a) };
        let base = unsafe { *si.stringVarsIndex.add(a) };
        for (k, name) in scalar_names(&cstr(v.info.name), &v.dimension, false)
            .into_iter()
            .enumerate()
        {
            vars.push(string_var(
                name,
                cstr(v.info.comment),
                true,
                MetaKind::Column {
                    col: str_col0 + (base + k) as u32,
                    negate: Neg::None,
                },
                filter_bits(v.filterOutput, false),
                v.time_unvarying != 0,
            ));
        }
    }

    // Parameters, read out of `SimData` once the run is over.
    for a in 0..md.nParametersRealArray as usize {
        let v = unsafe { &*md.realParameterData.add(a) };
        let base = unsafe { *si.realParamsIndex.add(a) };
        let (unit, display_unit, _) = units.meta("rPar", a);
        let relative_quantity = units.relative("rPar", a);
        for (k, name) in scalar_names(&cstr(v.info.name), &v.dimension, false)
            .into_iter()
            .enumerate()
        {
            vars.push(MetaVar {
                name,
                comment: description(&cstr(v.info.comment), &unit),
                unit: unit.clone(),
                display_unit: display_unit.clone(),
                relative_quantity,
                ty: VarTy::Real,
                discrete: false,
                kind: MetaKind::Param {
                    off: layout.rparam_off + (base + k) as u32 * 8,
                    wty: WTy::F64,
                    negate: Neg::None,
                },
                filter: filter_bits(v.filterOutput, false),
                unvarying: v.time_unvarying != 0,
                enumeration: None,
            });
        }
    }
    for a in 0..md.nParametersIntegerArray as usize {
        let v = unsafe { &*md.integerParameterData.add(a) };
        let base = unsafe { *si.integerParamsIndex.add(a) };
        let (unit, display_unit, _) = units.meta("iPar", a);
        let enumeration = xml.enumeration("iPar", a);
        for (k, name) in scalar_names(&cstr(v.info.name), &v.dimension, false)
            .into_iter()
            .enumerate()
        {
            vars.push(MetaVar {
                name,
                comment: cstr(v.info.comment),
                unit: unit.clone(),
                display_unit: display_unit.clone(),
                relative_quantity: false,
                ty: VarTy::Integer,
                discrete: false,
                kind: MetaKind::Param {
                    off: layout.iparam_off + (base + k) as u32 * 4,
                    wty: WTy::I32,
                    negate: Neg::None,
                },
                filter: filter_bits(v.filterOutput, false),
                unvarying: v.time_unvarying != 0,
                enumeration: enumeration.clone(),
            });
        }
    }
    for a in 0..md.nParametersBooleanArray as usize {
        let v = unsafe { &*md.booleanParameterData.add(a) };
        let base = unsafe { *si.booleanParamsIndex.add(a) };
        for (k, name) in scalar_names(&cstr(v.info.name), &v.dimension, false)
            .into_iter()
            .enumerate()
        {
            vars.push(MetaVar {
                name,
                comment: cstr(v.info.comment),
                unit: String::new(),
                display_unit: String::new(),
                relative_quantity: false,
                ty: VarTy::Boolean,
                discrete: false,
                kind: MetaKind::Param {
                    off: layout.bparam_off + (base + k) as u32 * 4,
                    wty: WTy::I32,
                    negate: Neg::None,
                },
                filter: filter_bits(v.filterOutput, false),
                unvarying: v.time_unvarying != 0,
                enumeration: None,
            });
        }
    }
    let string_param = |nameID: usize, k: usize, negate: Neg| {
        let base = unsafe { *si.stringParamsIndex.add(nameID) } + k;
        MetaKind::Param {
            off: layout.sparam_off + base as u32 * 4,
            wty: WTy::I32,
            negate,
        }
    };
    for a in 0..md.nParametersStringArray as usize {
        let v = unsafe { &*md.stringParameterData.add(a) };
        for (k, name) in scalar_names(&cstr(v.info.name), &v.dimension, false)
            .into_iter()
            .enumerate()
        {
            vars.push(string_var(
                name,
                cstr(v.info.comment),
                false,
                string_param(a, k, Neg::None),
                filter_bits(v.filterOutput, false),
                v.time_unvarying != 0,
            ));
        }
    }

    // Aliases read the slot of the variable or parameter they name, element `k`
    // of an array alias the same element of it.
    let real_alias_kind = |al: &DATA_ALIAS, k: usize| -> MetaKind {
        let neg = if al.negate != 0 { Neg::Arith } else { Neg::None };
        match al.aliasType {
            2 => MetaKind::Column { col: 0, negate: neg },
            1 => {
                let base = unsafe { *si.realParamsIndex.add(al.nameID as usize) } + k;
                MetaKind::Param {
                    off: layout.rparam_off + base as u32 * 8,
                    wty: WTy::F64,
                    negate: neg,
                }
            }
            _ => {
                let base = unsafe { *si.realVarsIndex.add(al.nameID as usize) } + k;
                MetaKind::Column {
                    col: base as u32 + 1,
                    negate: neg,
                }
            }
        }
    };
    // An FMU allocates no alias data (`allocModelDataVars(.., allocAlias=false)`):
    // it resolves aliases through the model description, and writes no result file
    // for them to be a signal in.
    for a in 0..if md.realAlias.is_null() {
        0
    } else {
        md.nAliasRealArray as usize
    } {
        let al = unsafe { &*md.realAlias.add(a) };
        let is_der = al.aliasType == 0 && (md.nStatesArray..2 * md.nStatesArray).contains(&(al.nameID as c_long));
        let dim = alias_dimension(md, al, 0);
        let (unit, display_unit, discrete) = units.meta("rAli", a);
        let relative_quantity = units.relative("rAli", a);
        for (k, name) in scalar_names(&cstr(al.info.name), dim, is_der).into_iter().enumerate() {
            vars.push(MetaVar {
                name,
                comment: cstr(al.info.comment),
                unit: unit.clone(),
                display_unit: display_unit.clone(),
                relative_quantity,
                ty: VarTy::Real,
                discrete,
                kind: real_alias_kind(al, k),
                filter: filter_bits(al.filterOutput, true),
                unvarying: false,
                enumeration: None,
            });
        }
    }
    for (kind_ix, (count, arr)) in [
        (md.nAliasIntegerArray, md.integerAlias),
        (md.nAliasBooleanArray, md.booleanAlias),
    ]
    .into_iter()
    .enumerate()
    {
        for a in 0..if arr.is_null() { 0 } else { count as usize } {
            let al = unsafe { &*arr.add(a) };
            let neg = if al.negate != 0 {
                if kind_ix == 1 { Neg::Not } else { Neg::Arith }
            } else {
                Neg::None
            };
            let kind = |k: usize| {
                if al.aliasType == 1 {
                    let (base, off, wty) = if kind_ix == 0 {
                        (
                            unsafe { *si.integerParamsIndex.add(al.nameID as usize) },
                            layout.iparam_off,
                            WTy::I32,
                        )
                    } else {
                        (
                            unsafe { *si.booleanParamsIndex.add(al.nameID as usize) },
                            layout.bparam_off,
                            WTy::I32,
                        )
                    };
                    MetaKind::Param {
                        off: off + (base + k) as u32 * 4,
                        wty,
                        negate: neg,
                    }
                } else {
                    let (base, col0) = if kind_ix == 0 {
                        (unsafe { *si.integerVarsIndex.add(al.nameID as usize) }, int_col0)
                    } else {
                        (unsafe { *si.booleanVarsIndex.add(al.nameID as usize) }, bool_col0)
                    };
                    MetaKind::Column {
                        col: col0 + (base + k) as u32,
                        negate: neg,
                    }
                }
            };
            let dim = alias_dimension(md, al, kind_ix + 1);
            let (unit, display_unit, _) = units.meta(if kind_ix == 0 { "iAli" } else { "bAli" }, a);
            let enumeration = if kind_ix == 0 { xml.enumeration("iAli", a) } else { None };
            for (k, name) in scalar_names(&cstr(al.info.name), dim, false).into_iter().enumerate() {
                vars.push(MetaVar {
                    name,
                    comment: cstr(al.info.comment),
                    unit: unit.clone(),
                    display_unit: display_unit.clone(),
                    relative_quantity: false,
                    ty: if kind_ix == 0 { VarTy::Integer } else { VarTy::Boolean },
                    discrete: true,
                    kind: kind(k),
                    filter: filter_bits(al.filterOutput, true),
                    unvarying: false,
                    enumeration: enumeration.clone(),
                });
            }
        }
    }
    for a in 0..if md.stringAlias.is_null() {
        0
    } else {
        md.nAliasStringArray as usize
    } {
        let al = unsafe { &*md.stringAlias.add(a) };
        let dim = alias_dimension(md, al, 3);
        for (k, name) in scalar_names(&cstr(al.info.name), dim, false).into_iter().enumerate() {
            let kind = match al.aliasType {
                1 => string_param(al.nameID as usize, k, Neg::None),
                _ => {
                    let base = unsafe { *si.stringVarsIndex.add(al.nameID as usize) } + k;
                    MetaKind::Column {
                        col: str_col0 + base as u32,
                        negate: Neg::None,
                    }
                }
            };
            vars.push(string_var(
                name,
                cstr(al.info.comment),
                true,
                kind,
                filter_bits(al.filterOutput, true),
                false,
            ));
        }
    }

    let soti = soti_vars(md, si);
    let params = param_vars(md, si);
    let (zero_crossings, rel_desc) = crate::support::event_descriptions();
    let (zc_desc, zc_eqs) = zero_crossings.into_iter().map(|z| (z.description, z.equations)).unzip();

    SimMeta {
        layout: *layout,
        start_time: si.startTime,
        stop_time: si.stopTime,
        n_intervals: si.numSteps.max(0) as u32,
        method: cstr(si.solverMethod),
        cs_method: String::new(),
        fmi_solver_flags: String::new(),
        param_deps: Vec::new(),
        tolerance: si.tolerance,
        output_format: cstr(si.outputFormat),
        prefix: prefix.to_string(),
        model_name: cstr(md.modelName),
        vars,
        var_arrays: Vec::new(),
        // `_init.xml` names each variable's unit but defines none.
        units: Vec::new(),
        jac_a: jac_a_info(data, layout),
        state_sets: crate::stateset::describe(data, layout),
        fmi_vrs: Vec::new(),
        fmi_dae_enable_vr: 0,
        fmi_der: None,
        fmi_der_init: None,
        zc_desc,
        zc_eqs,
        rel_desc,
        sample_index: (0..md.nSamples)
            .map(|i| unsafe { (*md.samplesInfo.add(i as usize)).index as i32 })
            .collect(),
        soti,
        params,
        attr_log: Vec::new(),
        removed_init_desc: Vec::new(),
        startup_warnings: Vec::new(),
        sens_params,
        nls_vars: Vec::new(),
        n_lin_systems: md.nLinearSystems as u32,
        dae: dae_info(data, layout),
        clocks: crate::sync::describe(data),
        lin: crate::linearize::describe(data, layout),
        parmod: crate::parmod::describe(),
        inputs: input_vars(data, md, si, layout, &real_names),
        opt: crate::optimization::describe(data, thread_data, layout, real_names),
        recon: crate::datarecon::describe(data, layout, &version),
        prof: crate::equation_info::prof_info(data),
        resize: None,
    }
}

/// `SimMeta::dae` from `simulationInfo->daeModeData`, which the generated
/// `initializeDAEmodeData` filled: the algebraic unknowns IDA carries after the
/// states, and the residual Jacobian's sparsity with its coloring.
fn dae_info(data: *mut DATA, layout: &Layout) -> Option<openmodelica_sim_meta::DaeInfo> {
    if layout.n_dae_res == 0 {
        return None;
    }
    let d = unsafe { &*(*data).simulationInfo.as_ref()?.daeModeData };
    let alg_offs = (0..layout.n_dae_alg as usize)
        .map(|i| {
            let ix = unsafe { *d.algIndexes.add(i) } as u32;
            openmodelica_sim_meta::REAL_OFF + ix * 8
        })
        .collect();
    Some(openmodelica_sim_meta::DaeInfo {
        alg_offs,
        sparsity: sparsity_info(d.sparsePattern, layout.n_dae_res),
    })
}

/// C's `SPARSE_PATTERN` as the driver's `JacAInfo`, without the column evaluator
/// (C's `JACOBIAN_ONLY_SPARSITY`); [`jac_a_info`] adds one where the model has it.
fn sparsity_info(sp: *const SPARSE_PATTERN, n: u32) -> Option<openmodelica_sim_meta::JacAInfo> {
    let sp = unsafe { sp.as_ref()? };
    let n = n as usize;
    if sp.sizeCols as usize != n || sp.maxColors == 0 {
        return None;
    }
    let rows_by_col: Vec<Vec<u32>> = (0..n)
        .map(|c| {
            let from = unsafe { *sp.leadindex.add(c) } as usize;
            let to = unsafe { *sp.leadindex.add(c + 1) } as usize;
            (from..to).map(|k| unsafe { *sp.index.add(k) }).collect()
        })
        .collect();
    // `colorCols[col]` is the column's 1-based colour, as `genSPColors` writes it.
    let mut colors = vec![Vec::new(); sp.maxColors as usize];
    for c in 0..n {
        let col = unsafe { *sp.colorCols.add(c) } as usize;
        if col == 0 || col > colors.len() {
            return None;
        }
        colors[col - 1].push(c as u32);
    }
    if rows_by_col.iter().flatten().any(|&r| r as usize >= n) {
        return None;
    }
    Some(openmodelica_sim_meta::JacAInfo {
        n: n as u32,
        colors,
        rows_by_col,
        sym: None,
    })
}

/// The pattern of the ODE Jacobian, as C's `initSymbolicOdeJacobian` logs it.
fn log_jac_a(j: &JACOBIAN) {
    let Some(sp) = (unsafe { j.sparsePattern.as_ref() }) else {
        return;
    };
    omclog::info(omclog::SIMULATION, true, "Initialized Jacobian:");
    omclog::info!(
        omclog::SIMULATION,
        false,
        "columns: {} rows: {}",
        j.sizeCols,
        j.sizeRows
    );
    omclog::info!(omclog::SIMULATION, false, "NNZ: {} colors: {}", sp.nnz, sp.maxColors);
    omclog::close(omclog::SIMULATION);
}

/// `SimMeta::jac_a` from `analyticJacobians[INDEX_JAC_A]`, which `data::initialize`
/// has already had the model fill. The seeds and results are C's own arrays, which
/// `build_regions` maps onto the layout's Jacobian window.
fn jac_a_info(data: *mut DATA, layout: &Layout) -> Option<openmodelica_sim_meta::JacAInfo> {
    let j = crate::data::jac_a(data)?;
    log_jac_a(j);
    // In DAE mode "A" is the residual Jacobian, `∂F/∂(states, algebraics)`.
    let n = match layout.dae_mode() {
        true => layout.n_dae_res,
        false => layout.n_states,
    };
    let mut info = sparsity_info(j.sparsePattern, n)?;
    if j.evalColumn.is_none() || j.sizeCols != n as usize || j.sizeRows != n as usize {
        return Some(info);
    }
    let cols = j.sizeCols as u32;
    info.sym = Some(openmodelica_sim_meta::JacSym {
        seed_offs: (0..cols).map(|k| layout.nls_jac_off + k * 8).collect(),
        result_offs: (0..n).map(|k| layout.nls_jac_off + (cols + k) * 8).collect(),
        has_constant: j.constColEqns.is_some(),
        adj: jac_adj_info(data, layout, n),
    });
    Some(info)
}

/// JAC_A's adjoint for `-jacobian=bicoloredSymbolical`: seeded by row through the
/// window `build_regions` maps, its results by column.
fn jac_adj_info(data: *mut DATA, layout: &Layout, n: u32) -> Option<openmodelica_sim_meta::JacAdj> {
    let a = unsafe { crate::data::jac_adj_ptr(data).as_ref()? };
    let sp = unsafe { a.sparsePatternT.as_ref()? };
    if a.sizeCols != n as usize || a.sizeRows != n as usize || sp.maxColors == 0 {
        return None;
    }
    let mut row_colors = vec![Vec::new(); sp.maxColors as usize];
    for r in 0..n as usize {
        let color = unsafe { *sp.colorCols.add(r) } as usize;
        if color == 0 || color > row_colors.len() {
            return None;
        }
        row_colors[color - 1].push(r as u32);
    }
    let base = crate::data::extra(layout, unsafe { &*(*data).modelData }).jac_adj;
    let tmp = a.sizeTmpVarsAdj as u32;
    Some(openmodelica_sim_meta::JacAdj {
        seed_offs: (0..n).map(|k| base + k * 8).collect(),
        result_offs: (0..n).map(|k| base + (n + k) * 8).collect(),
        zero_offs: (n..2 * n + tmp).map(|k| base + k * 8).collect(),
        has_constant: a.constRowEqns.is_some(),
        row_colors,
    })
}

/// A String signal: it has no unit, and C marks the variables discrete.
fn string_var(name: String, comment: String, discrete: bool, kind: MetaKind, filter: u8, unvarying: bool) -> MetaVar {
    MetaVar {
        name,
        comment,
        unit: String::new(),
        display_unit: String::new(),
        relative_quantity: false,
        ty: VarTy::String,
        discrete,
        kind,
        filter,
        unvarying,
        enumeration: None,
    }
}

/// The dimension of the variable an alias reads, which gives its element names.
fn alias_dimension(md: &MODEL_DATA, al: &DATA_ALIAS, kind: usize) -> &'static DIMENSION_INFO {
    // A scalar shape for the cases with no array behind them (an alias of time).
    const SCALAR: &DIMENSION_INFO = &DIMENSION_INFO {
        numberOfDimensions: 0,
        dimensions: core::ptr::null_mut(),
        scalar_length: 1,
        ..unsafe { core::mem::zeroed() }
    };
    let ix = al.nameID as usize;
    unsafe {
        match (kind, al.aliasType) {
            (0, 0) => &(*md.realVarsData.add(ix)).dimension,
            (0, 1) => &(*md.realParameterData.add(ix)).dimension,
            (1, 0) => &(*md.integerVarsData.add(ix)).dimension,
            (1, 1) => &(*md.integerParameterData.add(ix)).dimension,
            (2, 0) => &(*md.booleanVarsData.add(ix)).dimension,
            (2, 1) => &(*md.booleanParameterData.add(ix)).dimension,
            (3, 0) => &(*md.stringVarsData.add(ix)).dimension,
            (3, 1) => &(*md.stringParameterData.add(ix)).dimension,
            _ => SCALAR,
        }
    }
}

/// What the `LOG_SOTI` initialization dump walks.
pub(crate) fn soti_vars(md: &MODEL_DATA, si: &SIMULATION_INFO) -> SotiVars {
    let mut v = SotiVars::default();
    unsafe {
        for a in 0..md.nVariablesRealArray as usize {
            let d = &*md.realVarsData.add(a);
            let names = scalar_names(&cstr(d.info.name), &d.dimension, false);
            v.start_from_eq_reals
                .extend(core::iter::repeat_n(d.startFromEquation != 0, names.len()));
            v.reals.extend(names);
        }
        for a in 0..md.nVariablesIntegerArray as usize {
            let d = &*md.integerVarsData.add(a);
            for (k, name) in scalar_names(&cstr(d.info.name), &d.dimension, false)
                .into_iter()
                .enumerate()
            {
                v.ints
                    .push((name, d.attribute.start.elem_at::<modelica_integer>(k, 0) as i32));
                v.start_from_eq_ints.push(d.startFromEquation != 0);
            }
        }
        for a in 0..md.nVariablesBooleanArray as usize {
            let d = &*md.booleanVarsData.add(a);
            for (k, name) in scalar_names(&cstr(d.info.name), &d.dimension, false)
                .into_iter()
                .enumerate()
            {
                v.bools.push((name, d.attribute.start.elem_at(k, 0)));
                v.start_from_eq_bools.push(d.startFromEquation != 0);
            }
        }
        for a in 0..md.nVariablesStringArray as usize {
            let d = &*md.stringVarsData.add(a);
            for (k, name) in scalar_names(&cstr(d.info.name), &d.dimension, false)
                .into_iter()
                .enumerate()
            {
                v.strings.push((
                    name,
                    crate::model_data::string_value(d.attribute.start.elem_at(k, core::ptr::null_mut())),
                ));
            }
        }
    }
    checked_flags(md, si, &mut v);
    v
}

/// The scalars `md.discreteChangeRanges` names for C's `checkForDiscreteChanges`:
/// per type the number of ranges, then the ranges of array indices.
fn checked_flags(md: &MODEL_DATA, si: &SIMULATION_INFO, v: &mut SotiVars) {
    let index = [si.realVarsIndex, si.integerVarsIndex, si.booleanVarsIndex];
    let mut out = [
        vec![false; v.reals.len()],
        vec![false; v.ints.len()],
        vec![false; v.bools.len()],
    ];
    let mut r = md.discreteChangeRanges;
    unsafe {
        for (flags, index) in out.iter_mut().zip(index) {
            let n = *r;
            r = r.add(1);
            for _ in 0..n {
                let (a0, a1) = (*r as usize, *r.add(1) as usize);
                r = r.add(2);
                flags[*index.add(a0)..*index.add(a1)].fill(true);
            }
        }
    }
    [v.checked_reals, v.checked_ints, v.checked_bools] = out;
}

/// What the `LOG_INIT_V` parameter dump reports.
fn param_vars(md: &MODEL_DATA, _si: &SIMULATION_INFO) -> ParamVars {
    let mut p = ParamVars::default();
    unsafe {
        for a in 0..md.nParametersRealArray as usize {
            let d = &*md.realParameterData.add(a);
            for (k, name) in scalar_names(&cstr(d.info.name), &d.dimension, false)
                .into_iter()
                .enumerate()
            {
                p.reals
                    .push((name, d.attribute.start.elem_at(k, 0.0), d.attribute.fixed != 0));
            }
        }
        for a in 0..md.nParametersIntegerArray as usize {
            let d = &*md.integerParameterData.add(a);
            for (k, name) in scalar_names(&cstr(d.info.name), &d.dimension, false)
                .into_iter()
                .enumerate()
            {
                p.ints.push((
                    name,
                    d.attribute.start.elem_at::<modelica_integer>(k, 0) as i32,
                    d.attribute.fixed != 0,
                ));
            }
        }
        for a in 0..md.nParametersBooleanArray as usize {
            let d = &*md.booleanParameterData.add(a);
            for (k, name) in scalar_names(&cstr(d.info.name), &d.dimension, false)
                .into_iter()
                .enumerate()
            {
                p.bools
                    .push((name, d.attribute.start.elem_at(k, 0), d.attribute.fixed != 0));
            }
        }
        for a in 0..md.nParametersStringArray as usize {
            let d = &*md.stringParameterData.add(a);
            for (k, name) in scalar_names(&cstr(d.info.name), &d.dimension, false)
                .into_iter()
                .enumerate()
            {
                p.strings.push((
                    name,
                    crate::model_data::string_value(d.attribute.start.elem_at(k, core::ptr::null_mut())),
                ));
            }
        }
    }
    p
}

/// C's `inputNames` / `nInputVars`: each `input` variable and the slot it
/// occupies, which `-csvInput` drives directly (C copies through `inputVars`).
fn input_vars(
    data: *mut DATA,
    md: &MODEL_DATA,
    si: &SIMULATION_INFO,
    layout: &Layout,
    real_names: &[String],
) -> Vec<InputVar> {
    let n = md.nInputVars.max(0) as usize;
    let Some(f) = (unsafe { (*(*data).callback).inputNames }) else {
        return Vec::new();
    };
    if n == 0 {
        return Vec::new();
    }
    let mut names: Vec<*mut c_char> = vec![core::ptr::null_mut(); n];
    unsafe { f(data, names.as_mut_ptr()) };
    let mut discrete = std::collections::BTreeMap::new();
    for a in 0..md.nVariablesIntegerArray as usize {
        let (v, base) = unsafe { (&*md.integerVarsData.add(a), *si.integerVarsIndex.add(a)) };
        for (k, name) in scalar_names(&cstr(v.info.name), &v.dimension, false)
            .into_iter()
            .enumerate()
        {
            discrete.insert(name, layout.int_off + (base + k) as u32 * 4);
        }
    }
    for a in 0..md.nVariablesBooleanArray as usize {
        let (v, base) = unsafe { (&*md.booleanVarsData.add(a), *si.booleanVarsIndex.add(a)) };
        for (k, name) in scalar_names(&cstr(v.info.name), &v.dimension, false)
            .into_iter()
            .enumerate()
        {
            discrete.insert(name, layout.bool_off + (base + k) as u32 * 4);
        }
    }
    names
        .iter()
        .filter_map(|&p| {
            let name = cstr(p);
            if let Some(&off) = discrete.get(&name) {
                // No slot for the start value, see `extinput::set_discrete_starts`.
                return Some(InputVar {
                    off,
                    start_off: off,
                    wty: WTy::I32,
                    name,
                });
            }
            let i = real_names.iter().position(|r| *r == name)? as u32;
            Some(InputVar {
                off: openmodelica_sim_meta::REAL_OFF + i * 8,
                start_off: layout.real_start_off(i),
                wty: WTy::F64,
                name,
            })
        })
        .collect()
}
