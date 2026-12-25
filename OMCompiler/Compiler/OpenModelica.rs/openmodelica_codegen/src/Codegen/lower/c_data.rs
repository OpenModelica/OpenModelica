//! Where a C model keeps the data of the layout's regions: the arrays `DATA`
//! points at (`simulation_data.h`).

use metamodelica::Result;

/// The runtime's mirror `abi.rs`, padded as its build script pads it.
#[allow(non_camel_case_types, non_snake_case, dead_code)]
pub(crate) mod abi {
    include!(concat!(env!("OUT_DIR"), "/abi.rs"));
}

use crate::Codegen::lower::c_layout::c_offset;
use abi::{DATA, SIMULATION_DATA, SIMULATION_INFO};

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub(crate) enum CRegion {
    /// `localData[0]`, for `timeValue`.
    Local0,
    RealVars,
    /// `localData[1]->realVars`.
    RealVarsOld,
    IntegerVars,
    BooleanVars,
    RealParameter,
    IntegerParameter,
    BooleanParameter,
    RealVarsPre,
    IntegerVarsPre,
    BooleanVarsPre,
    /// `simulationInfo`, for its scalar fields.
    Info,
    Relations,
    RelationsPre,
    StoredRelations,
    RelationsSettled,
    RelationsOutside,
    Samples,
    MathEventsPre,
    /// `modelData->integerParameterData`, the static data of the Integer
    /// parameters.
    IntegerParameterData,
    /// `jacobian->seedVars`, `tmpVars` and `resultVars` of an equation of a
    /// Jacobian, whose third parameter is `jacobian`.
    JacSeed,
    JacTmp,
    JacResult,
    /// The same of `parentJacobian`, the fourth parameter.
    ParentJacSeed,
    ParentJacTmp,
    ParentJacResult,
    /// `jacobian->seedVarsAdj`, `tmpVarsAdj` and `resultVarsAdj` of an adjoint
    /// Jacobian.
    JacSeedAdj,
    JacTmpAdj,
    JacResultAdj,
    ParentJacSeedAdj,
    ParentJacTmpAdj,
    ParentJacResultAdj,
    /// `daeModeData->residualVars` and `auxiliaryVars` of DAE mode.
    DaeResidual,
    DaeAux,
    /// `simulationInfo->extObjs`.
    ExtObjs,
    StringVars,
    StringParameter,
}

/// The context of the C templates that the code stands in for.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub(crate) enum CContext {
    /// `contextSimulationDiscrete`.
    #[default]
    Simulation,
    /// `contextOther`.
    Other,
    /// `contextZeroCross`.
    ZeroCrossings,
    /// The context of a Jacobian.
    Jacobian,
}

impl CRegion {
    /// The local that [`Self::chain`] starts at: `data`, or `jacobian`.
    pub(crate) fn root(self) -> u32 {
        match self {
            CRegion::JacSeed
            | CRegion::JacTmp
            | CRegion::JacResult
            | CRegion::JacSeedAdj
            | CRegion::JacTmpAdj
            | CRegion::JacResultAdj => 2,
            CRegion::ParentJacSeed
            | CRegion::ParentJacTmp
            | CRegion::ParentJacResult
            | CRegion::ParentJacSeedAdj
            | CRegion::ParentJacTmpAdj
            | CRegion::ParentJacResultAdj => 3,
            _ => 0,
        }
    }

    /// Byte offsets of the pointers to load, starting at the root, to reach the
    /// region's base.
    pub(crate) fn chain(self) -> Vec<u32> {
        let local = |field: usize| vec![c_offset!(DATA, localData), 0, field];
        let info = |field: usize| vec![c_offset!(DATA, simulationInfo), field];
        let chain = match self {
            CRegion::Local0 => vec![c_offset!(DATA, localData), 0],
            CRegion::RealVars => local(c_offset!(SIMULATION_DATA, realVars)),
            CRegion::RealVarsOld => vec![
                c_offset!(DATA, localData),
                super::c_layout::ptr_size() as usize,
                c_offset!(SIMULATION_DATA, realVars),
            ],
            CRegion::IntegerVars => local(c_offset!(SIMULATION_DATA, integerVars)),
            CRegion::BooleanVars => local(c_offset!(SIMULATION_DATA, booleanVars)),
            CRegion::RealParameter => info(c_offset!(SIMULATION_INFO, realParameter)),
            CRegion::IntegerParameter => info(c_offset!(SIMULATION_INFO, integerParameter)),
            CRegion::BooleanParameter => info(c_offset!(SIMULATION_INFO, booleanParameter)),
            CRegion::RealVarsPre => info(c_offset!(SIMULATION_INFO, realVarsPre)),
            CRegion::IntegerVarsPre => info(c_offset!(SIMULATION_INFO, integerVarsPre)),
            CRegion::BooleanVarsPre => info(c_offset!(SIMULATION_INFO, booleanVarsPre)),
            CRegion::Info => vec![c_offset!(DATA, simulationInfo)],
            CRegion::Relations => info(c_offset!(SIMULATION_INFO, relations)),
            CRegion::RelationsPre => info(c_offset!(SIMULATION_INFO, relationsPre)),
            CRegion::StoredRelations => info(c_offset!(SIMULATION_INFO, storedRelations)),
            CRegion::RelationsSettled => info(c_offset!(SIMULATION_INFO, relationsSettled)),
            CRegion::RelationsOutside => info(c_offset!(SIMULATION_INFO, relationsOutside)),
            CRegion::Samples => info(c_offset!(SIMULATION_INFO, samples)),
            CRegion::MathEventsPre => info(c_offset!(SIMULATION_INFO, mathEventsValuePre)),
            CRegion::IntegerParameterData => vec![
                c_offset!(DATA, modelData),
                c_offset!(abi::MODEL_DATA, integerParameterData),
            ],
            CRegion::JacSeed | CRegion::ParentJacSeed => vec![c_offset!(abi::JACOBIAN, seedVars)],
            CRegion::JacTmp | CRegion::ParentJacTmp => vec![c_offset!(abi::JACOBIAN, tmpVars)],
            CRegion::JacResult | CRegion::ParentJacResult => vec![c_offset!(abi::JACOBIAN, resultVars)],
            CRegion::JacSeedAdj | CRegion::ParentJacSeedAdj => vec![c_offset!(abi::JACOBIAN, seedVarsAdj)],
            CRegion::JacTmpAdj | CRegion::ParentJacTmpAdj => vec![c_offset!(abi::JACOBIAN, tmpVarsAdj)],
            CRegion::JacResultAdj | CRegion::ParentJacResultAdj => vec![c_offset!(abi::JACOBIAN, resultVarsAdj)],
            CRegion::DaeResidual => vec![
                c_offset!(DATA, simulationInfo),
                c_offset!(SIMULATION_INFO, daeModeData),
                c_offset!(abi::DAEMODE_DATA, residualVars),
            ],
            CRegion::DaeAux => vec![
                c_offset!(DATA, simulationInfo),
                c_offset!(SIMULATION_INFO, daeModeData),
                c_offset!(abi::DAEMODE_DATA, auxiliaryVars),
            ],
            CRegion::ExtObjs => info(c_offset!(SIMULATION_INFO, extObjs)),
            CRegion::StringVars => local(c_offset!(SIMULATION_DATA, stringVars)),
            CRegion::StringParameter => info(c_offset!(SIMULATION_INFO, stringParameter)),
        };
        chain.into_iter().map(|o| o as u32).collect()
    }
}

/// Fields of `simulationInfo`.
pub(crate) fn no_throw_div_zero() -> u32 {
    c_offset!(SIMULATION_INFO, noThrowDivZero) as u32
}
pub(crate) fn initial() -> u32 {
    c_offset!(SIMULATION_INFO, initial) as u32
}
pub(crate) fn discrete_call() -> u32 {
    c_offset!(SIMULATION_INFO, discreteCall) as u32
}
pub(crate) fn solve_continuous() -> u32 {
    c_offset!(SIMULATION_INFO, solveContinuous) as u32
}
pub(crate) fn no_throw_asserts() -> u32 {
    c_offset!(SIMULATION_INFO, noThrowAsserts) as u32
}
pub(crate) fn need_to_rethrow() -> u32 {
    c_offset!(SIMULATION_INFO, needToReThrow) as u32
}
pub(crate) fn hold_warnings() -> u32 {
    c_offset!(SIMULATION_INFO, holdWarnings) as u32
}
pub(crate) fn need_to_iterate() -> u32 {
    c_offset!(SIMULATION_INFO, needToIterate) as u32
}
pub(crate) fn mark_relations_outside() -> u32 {
    c_offset!(SIMULATION_INFO, markRelationsOutside) as u32
}
/// `threadData->errorState`.
pub(crate) fn error_state() -> u32 {
    c_offset!(abi::threadData_t, errorState) as u32
}

/// Layout offsets that stand for data a C model keeps outside the layout.
pub(crate) const TERMINAL_OFF: u32 = 1 << 30;
pub(crate) const LAMBDA_OFF: u32 = TERMINAL_OFF + 8;
pub(crate) const SKIP_START_OFF: u32 = TERMINAL_OFF + 16;
pub(crate) const SAMPLES_OFF: u32 = TERMINAL_OFF + (1 << 20);
pub(crate) const JAC_SEED_OFF: u32 = TERMINAL_OFF + (2 << 20);
pub(crate) const JAC_TMP_OFF: u32 = TERMINAL_OFF + (3 << 20);
pub(crate) const JAC_RESULT_OFF: u32 = TERMINAL_OFF + (4 << 20);
pub(crate) const DAE_RESIDUAL_OFF: u32 = TERMINAL_OFF + (5 << 20);
pub(crate) const DAE_AUX_OFF: u32 = TERMINAL_OFF + (6 << 20);
pub(crate) const PARENT_JAC_SEED_OFF: u32 = TERMINAL_OFF + (7 << 20);
pub(crate) const PARENT_JAC_TMP_OFF: u32 = TERMINAL_OFF + (8 << 20);
pub(crate) const PARENT_JAC_RESULT_OFF: u32 = TERMINAL_OFF + (9 << 20);
pub(crate) const JAC_SEED_ADJ_OFF: u32 = TERMINAL_OFF + (10 << 20);
pub(crate) const JAC_TMP_ADJ_OFF: u32 = TERMINAL_OFF + (11 << 20);
pub(crate) const JAC_RESULT_ADJ_OFF: u32 = TERMINAL_OFF + (12 << 20);
pub(crate) const PARENT_JAC_SEED_ADJ_OFF: u32 = TERMINAL_OFF + (13 << 20);
pub(crate) const PARENT_JAC_TMP_ADJ_OFF: u32 = TERMINAL_OFF + (14 << 20);
pub(crate) const PARENT_JAC_RESULT_ADJ_OFF: u32 = TERMINAL_OFF + (15 << 20);
/// Bytes of each of the three regions of a Jacobian.
pub(crate) const JAC_REGION: u32 = 1 << 20;

/// The regions of the variables in the layout of a model with resizable
/// arrays, each at [`resizable_start`]: the constant part of an offset then
/// names its region, and the rest is a runtime position in it.
const RESIZABLE_REGIONS: [CRegion; 15] = [
    CRegion::RealVars,
    CRegion::RealParameter,
    CRegion::IntegerVars,
    CRegion::IntegerParameter,
    CRegion::BooleanVars,
    CRegion::BooleanParameter,
    CRegion::RealVarsPre,
    CRegion::IntegerVarsPre,
    CRegion::BooleanVarsPre,
    CRegion::StringVars,
    CRegion::StringParameter,
    CRegion::ExtObjs,
    CRegion::JacSeed,
    CRegion::JacTmp,
    CRegion::JacResult,
];
const RESIZABLE_REGION: u32 = 1 << 25;

pub(crate) fn resizable_start(region: CRegion) -> u32 {
    let k = RESIZABLE_REGIONS.iter().position(|r| *r == region).unwrap_or(0) as u32;
    (k + 1) * RESIZABLE_REGION
}

/// The regions of a layout that a C model keeps byte for byte the same.
pub(crate) struct CData {
    /// `(start, end, region, offset of start past the region's base)`.
    regions: Vec<(u32, u32, CRegion, u32)>,
    /// The Modelica functions an equation can call, by `compile_call`'s key.
    pub(crate) functions: std::sync::Arc<super::HashMap<String, super::c_runtime::CFunction>>,
    /// Where the other regions of the layout start, for the statistics.
    other: Vec<(u32, &'static str)>,
    /// `(start, end, region)` of the regions of 4-byte handles that C holds as
    /// pointers.
    pointers: Vec<(u32, u32, CRegion)>,
    /// Without scalarization: the entry of the static data of the variable at
    /// a position of a region, and the element of an array.
    pub(crate) entries: super::HashMap<(CRegion, u32), (u32, Option<u32>)>,
    /// With resizable arrays, by the index in `Atom::Param`: the entry of
    /// each size parameter in the static data, whose start value C sizes the
    /// arrays with, and for a derived one its expression, as C computes the
    /// derived sizes from the others (`-override` changes only those).
    pub(crate) size_params: Vec<(u32, Option<openmodelica_sim_meta::Sz>)>,
    /// With resizable arrays, whose positions are only known at runtime: the
    /// region, static data entry and element of each variable by its key.
    pub(crate) keys: super::HashMap<String, (CRegion, u32, Option<u32>)>,
    resizable: bool,
}

impl CData {
    pub(crate) fn new(
        l: &openmodelica_sim_meta::Layout<u32>,
        c: &openmodelica_sim_meta::LayoutCounts<u32>,
        n_samples: u32,
    ) -> Self {
        let n_real = 2 * c.n_states + c.n_real_alg;
        let info = |off: u32, bytes: u32, field: usize| (off, off + bytes, CRegion::Info, field as u32);
        let mut regions = vec![
            (0, 8, CRegion::Local0, c_offset!(SIMULATION_DATA, timeValue) as u32),
            info(TERMINAL_OFF, 4, c_offset!(SIMULATION_INFO, terminal)),
            info(LAMBDA_OFF, 8, c_offset!(SIMULATION_INFO, lambda)),
            info(SKIP_START_OFF, 4, c_offset!(SIMULATION_INFO, skipStartEquations)),
            (SAMPLES_OFF, SAMPLES_OFF + 4 * n_samples, CRegion::Samples, 0),
            (JAC_SEED_OFF, JAC_SEED_OFF + JAC_REGION, CRegion::JacSeed, 0),
            (JAC_TMP_OFF, JAC_TMP_OFF + JAC_REGION, CRegion::JacTmp, 0),
            (JAC_RESULT_OFF, JAC_RESULT_OFF + JAC_REGION, CRegion::JacResult, 0),
            (
                PARENT_JAC_SEED_OFF,
                PARENT_JAC_SEED_OFF + JAC_REGION,
                CRegion::ParentJacSeed,
                0,
            ),
            (
                PARENT_JAC_TMP_OFF,
                PARENT_JAC_TMP_OFF + JAC_REGION,
                CRegion::ParentJacTmp,
                0,
            ),
            (
                PARENT_JAC_RESULT_OFF,
                PARENT_JAC_RESULT_OFF + JAC_REGION,
                CRegion::ParentJacResult,
                0,
            ),
            (JAC_SEED_ADJ_OFF, JAC_SEED_ADJ_OFF + JAC_REGION, CRegion::JacSeedAdj, 0),
            (JAC_TMP_ADJ_OFF, JAC_TMP_ADJ_OFF + JAC_REGION, CRegion::JacTmpAdj, 0),
            (
                JAC_RESULT_ADJ_OFF,
                JAC_RESULT_ADJ_OFF + JAC_REGION,
                CRegion::JacResultAdj,
                0,
            ),
            (
                PARENT_JAC_SEED_ADJ_OFF,
                PARENT_JAC_SEED_ADJ_OFF + JAC_REGION,
                CRegion::ParentJacSeedAdj,
                0,
            ),
            (
                PARENT_JAC_TMP_ADJ_OFF,
                PARENT_JAC_TMP_ADJ_OFF + JAC_REGION,
                CRegion::ParentJacTmpAdj,
                0,
            ),
            (
                PARENT_JAC_RESULT_ADJ_OFF,
                PARENT_JAC_RESULT_ADJ_OFF + JAC_REGION,
                CRegion::ParentJacResultAdj,
                0,
            ),
            (DAE_RESIDUAL_OFF, DAE_RESIDUAL_OFF + JAC_REGION, CRegion::DaeResidual, 0),
            (DAE_AUX_OFF, DAE_AUX_OFF + JAC_REGION, CRegion::DaeAux, 0),
            (
                l.initial_off,
                l.initial_off + 4,
                CRegion::Info,
                c_offset!(SIMULATION_INFO, initial) as u32,
            ),
        ];
        for (start, bytes, region) in [
            (l.real_off, n_real * 8, CRegion::RealVars),
            (l.rparam_off, c.n_real_param * 8, CRegion::RealParameter),
            (l.int_off, c.n_int_alg * 4, CRegion::IntegerVars),
            (l.iparam_off, c.n_int_param * 4, CRegion::IntegerParameter),
            (l.bool_off, c.n_bool_alg * 4, CRegion::BooleanVars),
            (l.bparam_off, c.n_bool_param * 4, CRegion::BooleanParameter),
            (l.pre_real_off, n_real * 8, CRegion::RealVarsPre),
            (l.pre_int_off, c.n_int_alg * 4, CRegion::IntegerVarsPre),
            (l.pre_bool_off, c.n_bool_alg * 4, CRegion::BooleanVarsPre),
        ] {
            if bytes > 0 {
                regions.push((start, start + bytes, region, 0));
            }
        }
        let mut other = vec![
            (l.str_off, "String variables"),
            (l.sparam_off, "String parameters"),
            (l.eobj_off, "external objects"),
            (l.old_real_off, "old reals"),
            (l.terminate_off, "terminate"),
            (l.terminal_off, "terminal"),
            (l.lambda_off, "lambda"),
            (l.sample_off, "samples"),
            (l.zc_off, "zero crossings"),
            (l.relations_off, "relations"),
            (l.stateset_off, "state sets"),
            (l.nls_jac_off, "Jacobian scratch"),
            (l.mathevents_off, "math events"),
            (l.start_off, "start values"),
            (l.real_nom_off, "nominal values"),
            (l.state_nom_off, "state nominal values"),
            (l.linz_off, "linearization"),
            (l.clock_off, "clocks"),
            (l.attr_log_off, "attribute log"),
            (l.total, "past the layout"),
        ];
        other.sort();
        CData {
            regions,
            functions: Default::default(),
            entries: Default::default(),
            size_params: Vec::new(),
            keys: Default::default(),
            resizable: false,
            other,
            pointers: vec![
                (l.eobj_off, l.eobj_off + 4 * c.n_eobj, CRegion::ExtObjs),
                (l.str_off, l.str_off + 4 * c.n_str_alg, CRegion::StringVars),
                (l.sparam_off, l.sparam_off + 4 * c.n_str_param, CRegion::StringParameter),
            ],
        }
    }

    /// The variable regions at [`resizable_start`].
    pub(crate) fn set_resizable(&mut self) {
        self.resizable = true;
        let handles = [CRegion::StringVars, CRegion::StringParameter, CRegion::ExtObjs];
        self.regions.retain(|(_, _, r, _)| !RESIZABLE_REGIONS.contains(r));
        self.pointers.clear();
        for region in RESIZABLE_REGIONS {
            let start = resizable_start(region);
            match handles.contains(&region) {
                true => self.pointers.push((start, start + RESIZABLE_REGION, region)),
                false => self.regions.push((start, start + RESIZABLE_REGION, region, 0)),
            }
        }
    }

    /// Whether the variable regions are at [`resizable_start`].
    pub(crate) fn is_resizable(&self) -> bool {
        self.resizable
    }

    /// [`Self::is_pointer`] of an offset that can be tagged: its constant part
    /// names the region.
    pub(crate) fn is_pointer_at(&self, off: super::SimOff) -> bool {
        match super::sizes::split_dyn(off) {
            Some((_, rel)) => self
                .resolve_dyn(rel)
                .is_ok_and(|(r, _)| matches!(r, CRegion::StringVars | CRegion::StringParameter | CRegion::ExtObjs)),
            None => self.is_pointer(off as u32),
        }
    }

    /// The region of `rel`, the constant part of a tagged offset, and the bytes
    /// of `rel` past its start: below the start when a size has a negative
    /// constant term (`n - 1`).
    pub(crate) fn resolve_dyn(&self, rel: u32) -> Result<(CRegion, i64)> {
        if !self.resizable {
            let (region, byte) = self.resolve(rel)?;
            return Ok((region, byte as i64));
        }
        let half = (RESIZABLE_REGION / 2) as i64;
        for region in RESIZABLE_REGIONS {
            let past = rel as i64 - resizable_start(region) as i64;
            if (-half..half).contains(&past) {
                let handle = matches!(
                    region,
                    CRegion::StringVars | CRegion::StringParameter | CRegion::ExtObjs
                );
                return Ok((region, if handle { handle_scale() as i64 * past } else { past }));
            }
        }
        self.resolve(rel).map(|(region, byte)| (region, byte as i64))
    }

    /// Whether the handle at layout offset `off` is a pointer in C.
    pub(crate) fn is_pointer(&self, off: u32) -> bool {
        self.pointers
            .iter()
            .any(|(start, end, _)| (*start..*end).contains(&off))
    }

    /// The region holding layout offset `off` and the byte offset past its base.
    pub(crate) fn resolve(&self, off: u32) -> Result<(CRegion, u32)> {
        if let Some((start, _, region)) = self
            .pointers
            .iter()
            .find(|(start, end, _)| (*start..*end).contains(&off))
        {
            return Ok((*region, handle_scale() * (off - start)));
        }
        self.regions
            .iter()
            .find(|(start, end, ..)| (*start..*end).contains(&off))
            .map(|(start, _, region, base)| (*region, base + off - start))
            .ok_or_else(|| {
                super::note_decline(|| {
                    let at = self.other.iter().rev().find(|(start, _)| *start <= off);
                    at.map_or("before the variables", |(_, name)| name).to_string()
                });
                "Codegen: not a variable of the C data layout"
            })
    }
}

/// The bytes of a C pointer for each byte of a 4-byte handle of the layout.
fn handle_scale() -> u32 {
    super::c_layout::ptr_size() / 4
}
