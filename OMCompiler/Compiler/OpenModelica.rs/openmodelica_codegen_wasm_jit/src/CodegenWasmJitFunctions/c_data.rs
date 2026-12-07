//! Where a C model keeps the data of the layout's regions: the arrays `DATA`
//! points at (`simulation_data.h`).

use core::mem::offset_of;

use metamodelica::Result;

#[path = "../../../../../SimulationRuntime/rust/openmodelica_simulation_runtime/src/abi.rs"]
pub(crate) mod abi;

use abi::{DATA, SIMULATION_DATA, SIMULATION_INFO};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum CRegion {
    /// `localData[0]`, for `timeValue`.
    Local0,
    RealVars,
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
}

impl CRegion {
    /// Byte offsets of the pointers to load, starting at `DATA*`, to reach the
    /// region's base.
    pub(crate) fn chain(self) -> Vec<u32> {
        let local = |field: usize| vec![offset_of!(DATA, localData), 0, field];
        let info = |field: usize| vec![offset_of!(DATA, simulationInfo), field];
        let chain = match self {
            CRegion::Local0 => vec![offset_of!(DATA, localData), 0],
            CRegion::RealVars => local(offset_of!(SIMULATION_DATA, realVars)),
            CRegion::IntegerVars => local(offset_of!(SIMULATION_DATA, integerVars)),
            CRegion::BooleanVars => local(offset_of!(SIMULATION_DATA, booleanVars)),
            CRegion::RealParameter => info(offset_of!(SIMULATION_INFO, realParameter)),
            CRegion::IntegerParameter => info(offset_of!(SIMULATION_INFO, integerParameter)),
            CRegion::BooleanParameter => info(offset_of!(SIMULATION_INFO, booleanParameter)),
            CRegion::RealVarsPre => info(offset_of!(SIMULATION_INFO, realVarsPre)),
            CRegion::IntegerVarsPre => info(offset_of!(SIMULATION_INFO, integerVarsPre)),
            CRegion::BooleanVarsPre => info(offset_of!(SIMULATION_INFO, booleanVarsPre)),
            CRegion::Info => vec![offset_of!(DATA, simulationInfo)],
            CRegion::Relations => info(offset_of!(SIMULATION_INFO, relations)),
            CRegion::RelationsPre => info(offset_of!(SIMULATION_INFO, relationsPre)),
            CRegion::StoredRelations => info(offset_of!(SIMULATION_INFO, storedRelations)),
            CRegion::RelationsSettled => info(offset_of!(SIMULATION_INFO, relationsSettled)),
        };
        chain.into_iter().map(|o| o as u32).collect()
    }
}

/// Fields of `simulationInfo`.
pub(crate) const NO_THROW_DIV_ZERO: u32 = offset_of!(SIMULATION_INFO, noThrowDivZero) as u32;
pub(crate) const INITIAL: u32 = offset_of!(SIMULATION_INFO, initial) as u32;
pub(crate) const DISCRETE_CALL: u32 = offset_of!(SIMULATION_INFO, discreteCall) as u32;
pub(crate) const SOLVE_CONTINUOUS: u32 = offset_of!(SIMULATION_INFO, solveContinuous) as u32;
pub(crate) const NO_THROW_ASSERTS: u32 = offset_of!(SIMULATION_INFO, noThrowAsserts) as u32;
pub(crate) const NEED_TO_RETHROW: u32 = offset_of!(SIMULATION_INFO, needToReThrow) as u32;
/// `threadData->errorState`.
pub(crate) const ERROR_STATE: u32 = offset_of!(abi::threadData_t, errorState) as u32;

/// The regions of a layout that a C model keeps byte for byte the same.
pub(crate) struct CData {
    /// `(start, end, region, offset of start past the region's base)`.
    regions: Vec<(u32, u32, CRegion, u32)>,
    /// The Modelica functions an equation can call, by `compile_call`'s key.
    pub(crate) functions: super::HashMap<String, super::c_runtime::CFunction>,
}

impl CData {
    pub(crate) fn new(l: &openmodelica_sim_meta::Layout<u32>, c: &openmodelica_sim_meta::LayoutCounts<u32>) -> Self {
        let n_real = 2 * c.n_states + c.n_real_alg;
        let mut regions = vec![
            (0, 8, CRegion::Local0, offset_of!(SIMULATION_DATA, timeValue) as u32),
            (
                l.initial_off,
                l.initial_off + 4,
                CRegion::Info,
                offset_of!(SIMULATION_INFO, initial) as u32,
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
        CData {
            regions,
            functions: Default::default(),
        }
    }

    /// The region holding layout offset `off` and the byte offset past its base.
    pub(crate) fn resolve(&self, off: u32) -> Result<(CRegion, u32)> {
        self.regions
            .iter()
            .find(|(start, end, ..)| (*start..*end).contains(&off))
            .map(|(start, _, region, base)| (*region, base + off - start))
            .ok_or("CodegenWasmJit: not a variable of the C data layout")
    }
}
