//! Rust mirrors of the C runtime's ABI (`simulation_data.h`, `openmodelica_func.h`).
//!
//! The generated `<Model>.c` puts `DATA`, `MODEL_DATA` and `SIMULATION_INFO` on
//! its own stack and hands us pointers, so these definitions must match the
//! headers exactly. `tests/abi_layout.rs` compiles the headers and compares every
//! offset, so a change to the C side fails the test rather than corrupting memory.
//!
//! Fields the Rust runtime never reads keep their C name and width; pointers to
//! types we do not follow are `*mut c_void`.
//!
//! The C side declares each pointer, `size_t` and `long` member with `OMC_W`
//! (util/omc_abi.h): 8 bytes, aligned to 8, on every target. `build.rs` adds
//! that padding to the structs here; this file declares only the members.

#![allow(non_camel_case_types, non_snake_case, dead_code)]

use core::ffi::{c_char, c_int, c_long, c_uint, c_ulong, c_void};

pub type modelica_real = f64;
/// A simulation's `modelica_integer` and `_index_t` are a C `int`.
pub type modelica_integer = c_int;
pub type modelica_boolean = c_int;
/// A boxed MetaModelica string (`modelica_metatype`); opaque here.
pub type modelica_string = *mut c_void;
pub type _index_t = modelica_integer;

/// `gc/omc_gc.h`'s `errorStage`: `threadData->currentErrorStage`.
pub const ERROR_SIMULATION: i32 = 1;
pub const ERROR_INTEGRATOR: i32 = 2;
pub const ERROR_NONLINEARSOLVER: i32 = 3;
pub const ERROR_EVENTSEARCH: i32 = 4;
pub const ERROR_EVENTHANDLING: i32 = 5;
pub const ERROR_OPTIMIZE: i32 = 6;

/// `util/rtclock.h`: a 16-byte union, `LARGE_INTEGER` on Windows, `uint64_t` on
/// macOS, and a `typedef int` under an FMU's `OMC_MINIMAL_RUNTIME`. It is the last
/// field of `NONLINEAR_SYSTEM_DATA`, so the wrong one gives the right offsets and
/// the wrong stride -- `nonlinearSystemData[1]` then reads `sparsePattern` out of
/// `eqn_simcode_indices`.
#[cfg(all(not(omc_fmi_runtime), not(any(windows, target_vendor = "apple"))))]
#[repr(C)]
#[derive(Clone, Copy)]
pub struct rtclock_t {
    pub a: u64,
    pub b: u64,
}

#[cfg(all(not(omc_fmi_runtime), any(windows, target_vendor = "apple")))]
pub type rtclock_t = u64;

#[cfg(omc_fmi_runtime)]
pub type rtclock_t = c_int;

#[repr(C)]
#[derive(Clone, Copy)]
pub struct FILE_INFO {
    pub filename: *const c_char,
    pub lineStart: c_int,
    pub colStart: c_int,
    pub lineEnd: c_int,
    pub colEnd: c_int,
    pub readonly: c_int,
}

impl FILE_INFO {
    pub const fn dummy() -> Self {
        FILE_INFO {
            filename: c"".as_ptr(),
            lineStart: 0,
            colStart: 0,
            lineEnd: 0,
            colEnd: 0,
            readonly: 0,
            ..unsafe { core::mem::zeroed() }
        }
    }
}

/// `struct base_array_s` -- `real_array`, `integer_array`, ... are all this.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct base_array_t {
    pub ndims: c_int,
    pub dim_size: *mut _index_t,
    pub data: *mut c_void,
    pub flexible: modelica_boolean,
    pub owns_data: modelica_boolean,
}
pub type real_array = base_array_t;
pub type integer_array = base_array_t;
pub type boolean_array = base_array_t;
pub type string_array = base_array_t;

impl base_array_t {
    /// C's `base_array_nr_of_elements`; 0 if the array is unallocated.
    pub fn n_elements(&self) -> usize {
        if self.data.is_null() || self.dim_size.is_null() || self.ndims < 1 {
            return 0;
        }
        (0..self.ndims as usize)
            .map(|d| unsafe { *self.dim_size.add(d) }.max(0) as usize)
            .product()
    }
    /// Index of the attribute element that holds scalar element `i` of the
    /// variable: an attribute with a single element (`each`) holds the value of
    /// every array element. `None` if the array is unallocated or `i` out of range.
    pub fn elem_index(&self, i: usize) -> Option<usize> {
        let n = self.n_elements();
        let j = if n == 1 { 0 } else { i };
        (j < n).then_some(j)
    }
    /// Element `i` of an attribute array, see [`Self::elem_index`]. `fallback` if
    /// there is no such element.
    pub fn elem_at<T: Copy>(&self, i: usize, fallback: T) -> T {
        self.elem_index(i)
            .map_or(fallback, |j| unsafe { *(self.data as *const T).add(j) })
    }
    /// Element `i` of a real attribute array; C's attributes are `real_array` so
    /// an array variable can carry one value per element.
    pub fn real_at(&self, i: usize, fallback: f64) -> f64 {
        self.elem_at(i, fallback)
    }
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct VAR_INFO {
    pub id: c_int,
    pub inputIndex: c_int,
    pub name: *const c_char,
    pub comment: *const c_char,
    pub info: FILE_INFO,
}

#[repr(C)]
pub struct SAMPLE_INFO {
    pub index: c_long,
    pub start: f64,
    pub interval: f64,
}

#[repr(C)]
pub struct CHATTERING_INFO {
    pub numEventLimit: c_int,
    pub lastTimes: *mut f64,
    pub currentIndex: c_int,
    pub stateEventsInARow: c_int,
    pub messageEmitted: c_int,
}

#[repr(C)]
pub struct CALL_STATISTICS {
    pub functionODE: c_long,
    pub updateDiscreteSystem: c_long,
    pub functionZeroCrossingsEquations: c_long,
    pub functionZeroCrossings: c_long,
    pub functionEvalDAE: c_long,
    pub functionAlgebraics: c_long,
}

#[repr(C)]
pub struct SPARSE_PATTERN {
    pub nnz: c_uint,
    pub leadindex: *mut c_uint,
    pub index: *mut c_uint,
    pub colorCols: *mut c_uint,
    pub maxColors: c_uint,
    pub sizeCols: c_uint,
}

#[repr(C)]
pub struct SPARSE_PAIRS {
    pub cols: *mut c_uint,
    pub rows: *mut c_uint,
    pub size: usize,
    pub capacity: usize,
}

#[repr(C)]
pub struct NONLINEAR_PATTERN {
    pub numberOfVars: c_uint,
    pub numberOfEqns: c_uint,
    pub numberOfNonlinear: c_uint,
    pub indexVar: *mut c_uint,
    pub indexEqn: *mut c_uint,
    pub columns: *mut c_uint,
    pub rows: *mut c_uint,
}

pub type jacobianColumn_func_ptr =
    Option<unsafe extern "C" fn(*mut DATA, *mut threadData_t, *mut JACOBIAN, *mut JACOBIAN) -> c_int>;
pub type initialAnalyticalJacobian_func_ptr =
    Option<unsafe extern "C" fn(*mut DATA, *mut threadData_t, *mut JACOBIAN) -> c_int>;

#[repr(C)]
pub struct JACOBIAN {
    pub sizeCols: usize,
    pub sizeRows: usize,
    pub sizeTmpVars: usize,
    pub sizeTmpVarsAdj: usize,

    pub sparsePattern: *mut SPARSE_PATTERN,
    pub sparsePatternT: *mut SPARSE_PATTERN,

    pub seedVars: *mut modelica_real,
    pub tmpVars: *mut modelica_real,
    pub resultVars: *mut modelica_real,

    pub seedVarsAdj: *mut modelica_real,
    pub tmpVarsAdj: *mut modelica_real,
    pub resultVarsAdj: *mut modelica_real,

    pub dae_cj: modelica_real,

    pub dag: *mut c_void,
    pub evalSelectionCol: *mut c_void,
    pub evalColumn: jacobianColumn_func_ptr,
    pub constColEqns: jacobianColumn_func_ptr,

    pub dagT: *mut c_void,
    pub evalSelectionRow: *mut c_void,
    pub evalRow: jacobianColumn_func_ptr,
    pub constRowEqns: jacobianColumn_func_ptr,

    pub recoverMask: *mut u8,
    pub csrToCscMap: *mut c_uint,
}

#[repr(C)]
pub struct EXTERNAL_INPUT {
    pub active: modelica_boolean,
    pub u: *mut *mut modelica_real,
    pub t: *mut modelica_real,
    pub N: modelica_integer,
    pub n: modelica_integer,
    pub i: modelica_integer,
    pub kind: *mut c_int,
    pub eventTimes: *mut modelica_real,
    pub nEvents: modelica_integer,
    pub nextEventTime: modelica_real,
}

#[repr(C)]
pub struct DATA_ALIAS {
    pub negate: c_int,
    pub nameID: c_int,
    pub aliasType: c_int,
    pub info: VAR_INFO,
    pub filterOutput: modelica_boolean,
    pub unit: modelica_string,
    pub displayUnit: modelica_string,
    pub relativeQuantity: modelica_boolean,
}

#[repr(C)]
pub struct array_index_t {
    pub array_idx: usize,
    pub dim_idx: usize,
}

#[repr(C)]
pub struct REAL_ATTRIBUTE {
    pub unit: modelica_string,
    pub displayUnit: modelica_string,
    pub relativeQuantity: modelica_boolean,
    pub min: real_array,
    pub max: real_array,
    pub fixed: modelica_boolean,
    pub useNominal: modelica_boolean,
    pub positiveNominal: real_array,
    pub nominalSign: real_array,
    pub start: real_array,
}

#[repr(C)]
pub struct INTEGER_ATTRIBUTE {
    pub min: integer_array,
    pub max: integer_array,
    pub fixed: modelica_boolean,
    pub start: integer_array,
}

#[repr(C)]
pub struct BOOLEAN_ATTRIBUTE {
    pub fixed: modelica_boolean,
    pub start: boolean_array,
}

#[repr(C)]
pub struct STRING_ATTRIBUTE {
    pub start: string_array,
}

#[repr(C)]
pub struct DIMENSION_ATTRIBUTE {
    pub ty: c_int,
    pub start: modelica_integer,
    pub valueReference: modelica_integer,
}

#[repr(C)]
pub struct DIMENSION_INFO {
    pub numberOfDimensions: usize,
    pub dimensions: *mut DIMENSION_ATTRIBUTE,
    pub scalar_length: usize,
}

#[repr(C)]
pub struct STATIC_REAL_DATA {
    pub dimension: DIMENSION_INFO,
    pub info: VAR_INFO,
    pub attribute: REAL_ATTRIBUTE,
    pub filterOutput: modelica_boolean,
    pub time_unvarying: modelica_boolean,
    pub startFromEquation: modelica_boolean,
}

#[repr(C)]
pub struct ENUMERATION_TYPE {
    pub name: *mut c_char,
    pub nLiterals: usize,
    pub literals: *mut *mut c_char,
}

#[repr(C)]
pub struct STATIC_INTEGER_DATA {
    pub dimension: DIMENSION_INFO,
    pub info: VAR_INFO,
    pub attribute: INTEGER_ATTRIBUTE,
    pub filterOutput: modelica_boolean,
    pub time_unvarying: modelica_boolean,
    pub startFromEquation: modelica_boolean,
    pub enumeration: *const ENUMERATION_TYPE,
}

#[repr(C)]
pub struct STATIC_BOOLEAN_DATA {
    pub dimension: DIMENSION_INFO,
    pub info: VAR_INFO,
    pub attribute: BOOLEAN_ATTRIBUTE,
    pub filterOutput: modelica_boolean,
    pub time_unvarying: modelica_boolean,
    pub startFromEquation: modelica_boolean,
}

#[repr(C)]
pub struct STATIC_STRING_DATA {
    pub dimension: DIMENSION_INFO,
    pub info: VAR_INFO,
    pub attribute: STRING_ATTRIBUTE,
    pub filterOutput: modelica_boolean,
    pub time_unvarying: modelica_boolean,
    pub startFromEquation: modelica_boolean,
}

#[repr(C)]
pub struct RESIDUAL_USERDATA {
    pub data: *mut DATA,
    pub threadData: *mut threadData_t,
    pub solverData: *mut c_void,
}

impl RESIDUAL_USERDATA {
    pub fn new(data: *mut DATA, threadData: *mut threadData_t) -> Self {
        RESIDUAL_USERDATA {
            data,
            threadData,
            solverData: core::ptr::null_mut(),
            ..unsafe { core::mem::zeroed() }
        }
    }
}

pub type residual_func_ptr = Option<unsafe extern "C" fn(*mut RESIDUAL_USERDATA, *const f64, *mut f64, *const c_int)>;

#[repr(C)]
pub struct NONLINEAR_SYSTEM_DATA {
    pub size: modelica_integer,
    pub equationIndex: modelica_integer,
    pub homotopySupport: modelica_boolean,
    pub initHomotopy: modelica_boolean,
    pub mixedSystem: modelica_boolean,
    pub min: *mut modelica_real,
    pub max: *mut modelica_real,
    pub positiveNominal: *mut modelica_real,
    pub nominalSign: *mut modelica_real,
    pub analyticalJacobianColumn: jacobianColumn_func_ptr,
    pub initialAnalyticalJacobian: initialAnalyticalJacobian_func_ptr,
    pub jacobianIndex: modelica_integer,
    pub sparsePattern: *mut SPARSE_PATTERN,
    pub nonlinearPattern: *mut NONLINEAR_PATTERN,
    pub eqn_simcode_indices: *mut c_int,
    pub torn_plus_residual_size: modelica_integer,
    pub residualFunc: residual_func_ptr,
    pub residualFuncConstraints:
        Option<unsafe extern "C" fn(*mut RESIDUAL_USERDATA, *const f64, *mut f64, *const c_int) -> c_int>,
    pub residualFuncColumn: residual_func_ptr,
    pub initializeStaticNLSData: Option<
        unsafe extern "C" fn(
            *mut DATA,
            *mut threadData_t,
            *mut NONLINEAR_SYSTEM_DATA,
            modelica_boolean,
            modelica_boolean,
        ),
    >,
    pub freeStaticNLSData: Option<unsafe extern "C" fn(*mut DATA, *mut threadData_t, *mut NONLINEAR_SYSTEM_DATA)>,
    pub strictTearingFunctionCall: Option<unsafe extern "C" fn(*mut DATA, *mut threadData_t) -> c_int>,
    pub getIterationVars: Option<unsafe extern "C" fn(*mut DATA, *mut f64)>,
    pub checkConstraints: Option<unsafe extern "C" fn(*mut DATA, *mut threadData_t) -> c_int>,
    pub matrixFormat: c_int,
    pub nlsMethod: c_int,
    pub solverData: *mut c_void,
    pub nlsLinearSolver: c_int,
    pub nlsx: *mut modelica_real,
    pub nlsxOld: *mut modelica_real,
    pub nlsxExtrapolation: *mut modelica_real,
    pub oldValueList: *mut c_void,
    pub resValues: *mut modelica_real,
    pub solved: c_int,
    pub lastTimeSolved: modelica_real,
    pub latestTimeSolved: modelica_real,
    pub latestSolution: *mut modelica_real,
    pub logActive: modelica_boolean,
    pub numberOfCall: c_ulong,
    pub numberOfFEval: c_ulong,
    pub numberOfFailures: c_ulong,
    pub numberOfJEval: c_ulong,
    pub numberOfIterations: c_ulong,
    pub totalTime: f64,
    pub totalTimeClock: rtclock_t,
    pub jacobianTime: f64,
    pub jacobianTimeClock: rtclock_t,
    pub csvData: *mut c_void,
    /// Resizable arrays: the size of the system from the size parameters, called
    /// before the system is allocated. `None` if the size is fixed.
    pub updateSize: Option<unsafe extern "C" fn(*mut DATA, *mut threadData_t) -> c_int>,
}

/// The functions of a nonlinear system in the generated code; the runtime takes
/// the other fields from the init file.
#[repr(C)]
pub struct NONLINEAR_SYSTEM_FUNCTIONS {
    pub residualFunc: residual_func_ptr,
    pub residualFuncConstraints:
        Option<unsafe extern "C" fn(*mut RESIDUAL_USERDATA, *const f64, *mut f64, *const c_int) -> c_int>,
    pub residualFuncColumn: residual_func_ptr,
    pub analyticalJacobianColumn: jacobianColumn_func_ptr,
    pub initialAnalyticalJacobian: initialAnalyticalJacobian_func_ptr,
    pub initializeStaticNLSData: Option<
        unsafe extern "C" fn(
            *mut DATA,
            *mut threadData_t,
            *mut NONLINEAR_SYSTEM_DATA,
            modelica_boolean,
            modelica_boolean,
        ),
    >,
    pub freeStaticNLSData: Option<unsafe extern "C" fn(*mut DATA, *mut threadData_t, *mut NONLINEAR_SYSTEM_DATA)>,
    pub strictTearingFunctionCall: Option<unsafe extern "C" fn(*mut DATA, *mut threadData_t) -> c_int>,
    pub getIterationVars: Option<unsafe extern "C" fn(*mut DATA, *mut f64)>,
    pub checkConstraints: Option<unsafe extern "C" fn(*mut DATA, *mut threadData_t) -> c_int>,
    pub updateSize: Option<unsafe extern "C" fn(*mut DATA, *mut threadData_t) -> c_int>,
}

/// The functions of a linear system in the generated code.
#[repr(C)]
pub struct LINEAR_SYSTEM_FUNCTIONS {
    pub setA: Option<unsafe extern "C" fn(*mut DATA, *mut threadData_t, *mut LINEAR_SYSTEM_DATA)>,
    pub setb: Option<unsafe extern "C" fn(*mut DATA, *mut threadData_t, *mut LINEAR_SYSTEM_DATA)>,
    pub analyticalJacobianColumn: jacobianColumn_func_ptr,
    pub initialAnalyticalJacobian: initialAnalyticalJacobian_func_ptr,
    pub residualFunc: residual_func_ptr,
    pub strictTearingFunctionCall: Option<unsafe extern "C" fn(*mut DATA, *mut threadData_t) -> c_int>,
    pub checkConstraints: Option<unsafe extern "C" fn(*mut DATA, *mut threadData_t) -> c_int>,
    pub updateSize: Option<unsafe extern "C" fn(*mut DATA, *mut threadData_t) -> c_int>,
}

#[repr(C)]
pub struct LINEAR_SYSTEM_DATA {
    pub setA: Option<unsafe extern "C" fn(*mut DATA, *mut threadData_t, *mut LINEAR_SYSTEM_DATA)>,
    pub setb: Option<unsafe extern "C" fn(*mut DATA, *mut threadData_t, *mut LINEAR_SYSTEM_DATA)>,
    pub setAElement: Option<unsafe extern "C" fn(c_int, c_int, f64, c_int, *mut LINEAR_SYSTEM_DATA, *mut threadData_t)>,
    pub setBElement: Option<unsafe extern "C" fn(c_int, f64, *mut LINEAR_SYSTEM_DATA, *mut threadData_t)>,
    pub analyticalJacobianColumn: jacobianColumn_func_ptr,
    pub initialAnalyticalJacobian: initialAnalyticalJacobian_func_ptr,
    pub residualFunc: residual_func_ptr,
    pub strictTearingFunctionCall: Option<unsafe extern "C" fn(*mut DATA, *mut threadData_t) -> c_int>,
    pub checkConstraints: Option<unsafe extern "C" fn(*mut DATA, *mut threadData_t) -> c_int>,
    pub updateSize: Option<unsafe extern "C" fn(*mut DATA, *mut threadData_t) -> c_int>,
    pub min: *mut modelica_real,
    pub max: *mut modelica_real,
    pub positiveNominal: *mut modelica_real,
    pub nnz: modelica_integer,
    pub size: modelica_integer,
    pub equationIndex: modelica_integer,
    pub jacobianIndex: modelica_integer,
    pub method: modelica_integer,
    pub matrixFormat: c_int,
    pub useSparseSolver: modelica_boolean,
    pub solverData: [*mut c_void; 2],
    pub A: *mut modelica_real,
    pub b: *mut modelica_real,
    pub x: *mut modelica_real,
    pub parentJacobian: *mut JACOBIAN,
    pub jacobian: *mut JACOBIAN,
    pub solved: modelica_boolean,
    pub failed: modelica_boolean,
    pub logActive: modelica_boolean,
    pub numberOfCall: c_ulong,
    pub numberOfFailures: c_ulong,
    pub numberOfJEval: c_ulong,
    pub totalTime: f64,
    pub totalTimeClock: rtclock_t,
    pub jacobianTime: f64,
}

#[repr(C)]
pub struct MIXED_SYSTEM_DATA {
    pub size: modelica_integer,
    pub equationIndex: modelica_integer,
    pub continuous_solution: modelica_boolean,
    pub solveContinuousPart: Option<unsafe extern "C" fn(*mut c_void)>,
    pub updateIterationExps: Option<unsafe extern "C" fn(*mut c_void)>,
    pub iterationVarsPtr: *mut *mut modelica_boolean,
    pub iterationPreVarsPtr: *mut *mut modelica_boolean,
    pub solverData: *mut c_void,
    pub method: modelica_integer,
    pub solved: modelica_boolean,
    pub logActive: modelica_boolean,
}

#[repr(C)]
pub struct STATE_SET_DATA {
    pub nCandidates: modelica_integer,
    pub nStates: modelica_integer,
    pub nDummyStates: modelica_integer,
    pub A: *mut VAR_INFO,
    pub rowPivot: *mut modelica_integer,
    pub colPivot: *mut modelica_integer,
    pub J: *mut modelica_real,
    pub states: *mut *mut VAR_INFO,
    pub statescandidates: *mut *mut VAR_INFO,
    pub analyticalJacobianColumn: jacobianColumn_func_ptr,
    pub initialAnalyticalJacobian: initialAnalyticalJacobian_func_ptr,
    pub jacobianIndex: modelica_integer,
}

#[repr(C)]
pub struct DAEMODE_DATA {
    pub nResidualVars: c_long,
    pub nAlgebraicDAEVars: c_long,
    pub nAuxiliaryVars: c_long,
    pub residualVars: *mut modelica_real,
    pub auxiliaryVars: *mut modelica_real,
    pub sparsePattern: *mut SPARSE_PATTERN,
    pub evaluateDAEResiduals: Option<unsafe extern "C" fn(*mut DATA, *mut threadData_t, c_int) -> c_int>,
    pub algIndexes: *mut c_int,
    pub solverData: *mut c_void,
}

/// `EQUATION_SECTION`: which generated section an equation belongs to.
pub const EQUATION_SECTION_UNKNOWN: c_int = 0;
pub const EQUATION_SECTION_INIT_LAMBDA0: c_int = 1;
pub const EQUATION_SECTION_INITIAL: c_int = 2;
pub const EQUATION_SECTION_REGULAR: c_int = 3;

#[repr(C)]
pub struct EQUATION_INFO {
    pub id: c_int,
    pub section: c_int,
    pub profileBlockIndex: c_int,
    pub parent: c_int,
    pub numVar: c_int,
    pub vars: *const *const c_char,
}

#[repr(C)]
pub struct FUNCTION_INFO {
    pub id: c_int,
    pub name: *const c_char,
    pub info: FILE_INFO,
}

#[repr(C)]
pub struct MODEL_DATA_XML {
    pub fileName: *const c_char,
    pub initFile: *mut c_void,
    pub nFunctions: c_long,
    pub nEquations: c_long,
    pub nProfileBlocks: c_long,
    pub functionNames: *mut FUNCTION_INFO,
    pub equationInfo: *mut EQUATION_INFO,
}

#[repr(C)]
pub struct MODEL_DATA {
    pub realVarsData: *mut STATIC_REAL_DATA,
    pub integerVarsData: *mut STATIC_INTEGER_DATA,
    pub booleanVarsData: *mut STATIC_BOOLEAN_DATA,
    pub stringVarsData: *mut STATIC_STRING_DATA,

    pub realParameterData: *mut STATIC_REAL_DATA,
    pub integerParameterData: *mut STATIC_INTEGER_DATA,
    pub booleanParameterData: *mut STATIC_BOOLEAN_DATA,
    pub stringParameterData: *mut STATIC_STRING_DATA,

    pub realAlias: *mut DATA_ALIAS,
    pub integerAlias: *mut DATA_ALIAS,
    pub booleanAlias: *mut DATA_ALIAS,
    pub stringAlias: *mut DATA_ALIAS,

    pub realSensitivityData: *mut STATIC_REAL_DATA,

    pub modelDataXml: MODEL_DATA_XML,

    pub modelName: *const c_char,
    pub modelFilePrefix: *const c_char,
    pub modelFileName: *const c_char,
    pub resultFileName: *mut c_char,
    pub modelDir: *const c_char,
    pub modelGUID: *const c_char,
    pub resourcesDir: *mut c_char,
    pub runTestsuite: modelica_boolean,

    pub linearizationDumpLanguage: c_int,
    pub create_linearmodel: modelica_boolean,

    pub nSamples: c_long,
    pub samplesInfo: *mut SAMPLE_INFO,

    pub nBaseClocks: c_long,

    pub nStatesArray: c_long,
    pub nVariablesRealArray: c_long,
    pub nDiscreteRealArray: c_long,
    pub nVariablesIntegerArray: c_long,
    pub nVariablesBooleanArray: c_long,
    pub nVariablesStringArray: c_long,

    pub nParametersRealArray: c_long,
    pub nParametersIntegerArray: c_long,
    pub nParametersBooleanArray: c_long,
    pub nParametersStringArray: c_long,

    pub nAliasRealArray: c_long,
    pub nAliasIntegerArray: c_long,
    pub nAliasBooleanArray: c_long,
    pub nAliasStringArray: c_long,

    pub nStates: c_long,
    pub nVariablesReal: c_long,
    pub nVariablesInteger: c_long,
    pub nVariablesBoolean: c_long,
    pub nVariablesString: c_long,

    pub nParametersReal: c_long,
    pub nParametersInteger: c_long,
    pub nParametersBoolean: c_long,
    pub nParametersString: c_long,

    pub nInputVars: c_long,
    pub nOutputVars: c_long,

    pub nAliasReal: c_long,
    pub nAliasInteger: c_long,
    pub nAliasBoolean: c_long,
    pub nAliasString: c_long,

    pub dag: *mut c_void,

    pub nZeroCrossings: c_long,
    pub nRelations: c_long,
    pub nMathEvents: c_long,
    pub nDelayExpressions: c_long,
    pub nSpatialDistributions: c_long,
    pub nExtObjs: c_long,
    pub nMixedSystems: c_long,
    pub nLinearSystems: c_long,
    pub nNonLinearSystems: c_long,
    pub nStateSets: c_long,
    pub nInlineVars: c_long,
    pub nOptimizeConstraints: c_long,
    pub nOptimizeFinalConstraints: c_long,

    pub nJacobians: c_long,

    pub nSensitivityVars: c_long,
    pub nSensitivityParamVars: c_long,
    pub nSetcVars: c_long,
    pub ndataReconVars: c_long,
    pub nSetbVars: c_long,
    pub nRelatedBoundaryConditions: c_long,

    pub nEnumerationTypes: usize,
    pub enumerationTypes: *mut ENUMERATION_TYPE,
    pub discreteChangeRanges: *const c_long,
    pub staticData: *mut c_void,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct RATIONAL {
    pub num: c_long,
    pub den: c_long,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct CLOCK_STATS {
    pub previousInterval: modelica_real,
    pub count: c_int,
    pub lastActivationTime: f64,
}

#[repr(C)]
pub struct SUBCLOCK_DATA {
    pub shift: RATIONAL,
    pub factor: RATIONAL,
    pub solverMethod: *const c_char,
    pub holdEvents: modelica_boolean,
    pub stats: CLOCK_STATS,
}

#[repr(C)]
pub struct BASECLOCK_DATA {
    pub intervalCounter: c_int,
    pub resolution: c_int,
    pub interval: f64,
    pub subClocks: *mut SUBCLOCK_DATA,
    pub nSubClocks: c_int,
    pub isEventClock: modelica_boolean,
    pub stats: CLOCK_STATS,
}

#[repr(C)]
pub struct SPATIAL_DISTRIBUTION_DATA {
    pub index: c_int,
    pub isInitialized: modelica_boolean,
    pub oldPosX: modelica_real,
    pub startPosXSet: modelica_boolean,
    pub startPosX: modelica_real,
    pub transportedQuantity: *mut c_void,
    pub storedEvents: *mut c_void,
    pub lastStoredEventValue: c_int,
    pub nWarningsRemovedEvents: c_ulong,
    pub nWarningsOutputEvents: c_ulong,
    pub needsHistory: modelica_boolean,
}

/// `simulation_data.h`'s `OMC_CACHE_LINE_SIZE`.
pub const OMC_CACHE_LINE_SIZE: usize = 64;

/// The length of `SOLVE_FLAGS::padding`. A literal, because the build script of the
/// wasm-jit code generator reads only a literal or a named literal constant as an
/// array length; the assertion below keeps it in step with the C expression.
pub const SOLVE_FLAGS_PADDING: usize = 56;

#[repr(C)]
pub struct SOLVE_FLAGS {
    pub solveContinuous: modelica_boolean,
    pub noThrowDivZero: modelica_boolean,
    pub padding: [c_char; SOLVE_FLAGS_PADDING],
}

const _: () = assert!(SOLVE_FLAGS_PADDING == OMC_CACHE_LINE_SIZE - 2 * core::mem::size_of::<modelica_boolean>());
const _: () = assert!(core::mem::size_of::<SOLVE_FLAGS>() == OMC_CACHE_LINE_SIZE);

#[repr(C)]
pub struct SIMULATION_INFO {
    pub startTime: modelica_real,
    pub stopTime: modelica_real,
    pub useStopTime: c_int,
    pub numSteps: modelica_integer,
    pub stepSize: modelica_real,
    pub minStepSize: modelica_real,
    pub tolerance: modelica_real,
    pub solverMethod: *const c_char,
    pub outputFormat: *const c_char,
    pub variableFilter: *const c_char,

    pub loggingTimeRecord: [f64; 2],
    pub useLoggingTime: c_int,
    pub maxWarnDisplays: c_ulong,

    pub lsMethod: c_int,
    pub lssMethod: c_int,
    pub mixedMethod: c_int,

    pub nlsMethod: c_int,
    pub newtonStrategy: c_int,
    pub nlsCsvInfomation: c_int,
    pub nlsLinearSolver: c_int,

    pub currentContext: c_int,
    pub currentContextOld: c_int,
    pub jacobianEvals: c_int,
    pub currentJacobianEval: c_int,

    pub homotopySteps: c_int,
    pub lambda: f64,
    pub heldSolution: c_int,
    pub unsolvedEventReported: modelica_boolean,
    pub skipStartEquations: modelica_boolean,

    pub initial: modelica_boolean,
    pub terminal: modelica_boolean,
    pub discreteCall: modelica_boolean,
    pub needToIterate: modelica_boolean,
    pub discreteStateChanged: modelica_boolean,
    pub simulationSuccess: modelica_boolean,
    pub sampleActivated: modelica_boolean,
    pub solveContinuous: modelica_boolean,
    pub noThrowDivZero: modelica_boolean,
    pub noThrowAsserts: modelica_boolean,
    pub needToReThrow: modelica_boolean,

    pub solverSteps: f64,

    pub extObjs: *mut *mut c_void,

    pub nextSampleEvent: f64,
    pub nextSampleTimes: *mut f64,
    pub samples: *mut modelica_boolean,

    pub baseClocks: *mut BASECLOCK_DATA,
    pub intvlTimers: *mut c_void,

    pub spatialDistributionData: *mut SPATIAL_DISTRIBUTION_DATA,

    pub zeroCrossings: *mut modelica_real,
    pub zeroCrossingsPre: *mut modelica_real,
    pub zeroCrossingsBackup: *mut modelica_real,
    pub relations: *mut modelica_boolean,
    pub relationsPre: *mut modelica_boolean,
    pub storedRelations: *mut modelica_boolean,
    pub relationsSettled: *mut modelica_boolean,
    pub relationsOutside: *mut modelica_boolean,
    pub markRelationsOutside: modelica_boolean,
    pub mathEventsValuePre: *mut modelica_real,
    pub zeroCrossingIndex: *mut c_long,
    pub states_left: *mut modelica_real,
    pub states_right: *mut modelica_real,

    pub realVarsIndex: *mut usize,
    pub integerVarsIndex: *mut usize,
    pub booleanVarsIndex: *mut usize,
    pub stringVarsIndex: *mut usize,

    pub evalSelection: *mut c_void,

    pub realParamsIndex: *mut usize,
    pub integerParamsIndex: *mut usize,
    pub booleanParamsIndex: *mut usize,
    pub stringParamsIndex: *mut usize,

    pub realAliasIndex: *mut usize,
    pub integerAliasIndex: *mut usize,
    pub booleanAliasIndex: *mut usize,
    pub stringAliasIndex: *mut usize,

    pub realVarsReverseIndex: *mut array_index_t,
    pub integerVarsReverseIndex: *mut array_index_t,
    pub booleanVarsReverseIndex: *mut array_index_t,
    pub stringVarsReverseIndex: *mut array_index_t,

    pub realParamsReverseIndex: *mut array_index_t,
    pub integerParamsReverseIndex: *mut array_index_t,
    pub booleanParamsReverseIndex: *mut array_index_t,
    pub stringParamsReverseIndex: *mut array_index_t,

    pub realAliasReverseIndex: *mut array_index_t,
    pub integerAliasReverseIndex: *mut array_index_t,
    pub booleanAliasReverseIndex: *mut array_index_t,
    pub stringAliasReverseIndex: *mut array_index_t,

    pub timeValueOld: modelica_real,
    pub realVarsOld: *mut modelica_real,
    pub integerVarsOld: *mut modelica_integer,
    pub booleanVarsOld: *mut modelica_boolean,
    pub stringVarsOld: *mut modelica_string,

    pub realVarsPre: *mut modelica_real,
    pub integerVarsPre: *mut modelica_integer,
    pub booleanVarsPre: *mut modelica_boolean,
    pub stringVarsPre: *mut modelica_string,

    pub realParameter: *mut modelica_real,
    pub integerParameter: *mut modelica_integer,
    pub booleanParameter: *mut modelica_boolean,
    pub stringParameter: *mut modelica_string,

    pub inputVars: *mut modelica_real,
    pub outputVars: *mut modelica_real,
    pub setcVars: *mut modelica_real,
    pub datainputVars: *mut modelica_real,
    pub setbVars: *mut modelica_real,

    pub external_input: EXTERNAL_INPUT,

    pub sensitivityMatrix: *mut modelica_real,
    pub sensitivityParList: *mut c_int,

    pub analyticJacobians: *mut JACOBIAN,
    pub odeJacobian: *mut JACOBIAN,

    pub nonlinearSystemData: *mut NONLINEAR_SYSTEM_DATA,
    pub linearSystemData: *mut LINEAR_SYSTEM_DATA,
    pub mixedSystemData: *mut MIXED_SYSTEM_DATA,
    pub stateSetData: *mut STATE_SET_DATA,
    pub daeModeData: *mut DAEMODE_DATA,

    pub backupSolverData: *mut c_void,

    pub delayStructure: *mut *mut c_void,
    pub OPENMODELICAHOME: *const c_char,

    pub chatteringInfo: CHATTERING_INFO,
    pub callStatistics: CALL_STATISTICS,

    pub workerSolveFlags: *mut SOLVE_FLAGS,

    pub delayEvents: *mut c_void,
    pub delayPhase: c_int,
}

#[repr(C)]
pub struct SIMULATION_DATA {
    pub timeValue: modelica_real,
    pub realVars: *mut modelica_real,
    pub integerVars: *mut modelica_integer,
    pub booleanVars: *mut modelica_boolean,
    pub stringVars: *mut modelica_string,
    pub inlineVars: *mut modelica_real,
}

/// Not present under `OMC_MINIMAL_RUNTIME`.
#[cfg(not(omc_fmi_runtime))]
#[repr(C)]
pub struct real_time_sync_t {
    pub enabled: c_int,
    pub scaling: f64,
    pub time: f64,
    pub clock: rtclock_t,
    pub maxLate: i64,
}

#[repr(C)]
pub struct DATA {
    pub simulationData: *mut c_void,
    pub localData: *mut *mut SIMULATION_DATA,
    pub modelData: *mut MODEL_DATA,
    pub simulationInfo: *mut SIMULATION_INFO,
    pub callback: *mut OpenModelicaGeneratedFunctionCallbacks,
    // `OMC_MINIMAL_RUNTIME` ends the struct here.
    #[cfg(not(omc_fmi_runtime))]
    pub embeddedServerState: *mut c_void,
    #[cfg(not(omc_fmi_runtime))]
    pub real_time_sync: real_time_sync_t,
}

/// `threadData_s` (gc/omc_gc.h). `threadData_t` is only ever handled as a pointer
/// that came from the generated `main`.
#[repr(C)]
pub struct threadData_t {
    pub mmc_jumper: *mut c_void,
    pub mmc_stack_overflow_jumper: *mut c_void,
    pub simulationData: *mut c_void,
    pub fmiComponent: *mut c_void,
    pub uriLookup: *mut c_void,
    pub currentErrorStage: c_int,
    pub stackBottom: *mut c_void,
    pub errorState: c_int,
    pub externalJumpBuffer: *mut c_void,
    pub solveFlagsIndex: c_int,
}

pub type sim_fn = Option<unsafe extern "C" fn(*mut DATA, *mut threadData_t) -> c_int>;

#[repr(C)]
pub struct OpenModelicaGeneratedFunctionCallbacks {
    pub performSimulation: Option<unsafe extern "C" fn(*mut DATA, *mut threadData_t, *mut c_void) -> c_int>,
    pub updateContinuousSystem: Option<unsafe extern "C" fn(*mut DATA, *mut threadData_t)>,
    pub callExternalObjectDestructors: Option<unsafe extern "C" fn(*mut DATA, *mut threadData_t)>,

    pub nonlinearSystemFunctions: *const NONLINEAR_SYSTEM_FUNCTIONS,
    pub linearSystemFunctions: *const LINEAR_SYSTEM_FUNCTIONS,
    pub initialMixedSystem: Option<unsafe extern "C" fn(c_int, *mut MIXED_SYSTEM_DATA)>,
    pub initializeStateSets: Option<unsafe extern "C" fn(c_int, *mut STATE_SET_DATA, *mut DATA)>,
    pub initializeDAEmodeData: Option<unsafe extern "C" fn(*mut DATA, *mut DAEMODE_DATA) -> c_int>,
    pub getDAG_ODE: Option<unsafe extern "C" fn(*mut DATA, *mut threadData_t)>,

    pub functionODE: sim_fn,
    pub functionAlgebraics: sim_fn,
    pub functionDAE: sim_fn,
    pub functionLocalKnownVars: sim_fn,

    pub input_function: sim_fn,
    pub input_function_init: sim_fn,
    pub input_function_updateStartValues: sim_fn,
    pub data_function: sim_fn,
    pub output_function: sim_fn,
    pub setc_function: sim_fn,
    pub setb_function: sim_fn,

    pub function_storeDelayed: sim_fn,
    pub function_storeSpatialDistribution: sim_fn,
    pub function_initSpatialDistribution: sim_fn,

    pub updateBoundVariableAttributes: sim_fn,
    pub functionInitialEquations: sim_fn,
    pub homotopyMethod: c_int,
    pub functionInitialEquations_lambda0: sim_fn,
    pub functionRemovedInitialEquations: sim_fn,
    pub updateBoundParameters: sim_fn,
    pub updateTunableParameters: Option<unsafe extern "C" fn(*mut DATA, *mut threadData_t, *const u8) -> c_int>,
    pub checkForAsserts: sim_fn,
    pub function_ZeroCrossingsEquations: sim_fn,
    pub function_ZeroCrossings: Option<unsafe extern "C" fn(*mut DATA, *mut threadData_t, *mut f64) -> c_int>,
    pub function_updateRelations: Option<unsafe extern "C" fn(*mut DATA, *mut threadData_t, c_int) -> c_int>,
    pub function_initSample: Option<unsafe extern "C" fn(*mut DATA, *mut threadData_t)>,

    pub INDEX_JAC_A: c_int,
    pub INDEX_JAC_ADJ: c_int,
    pub INDEX_JAC_B: c_int,
    pub INDEX_JAC_C: c_int,
    pub INDEX_JAC_D: c_int,
    pub INDEX_JAC_F: c_int,
    pub INDEX_JAC_H: c_int,

    pub initialAnalyticJacobianA: initialAnalyticalJacobian_func_ptr,
    pub initialAnalyticJacobianADJ: initialAnalyticalJacobian_func_ptr,
    pub initialAnalyticJacobianB: initialAnalyticalJacobian_func_ptr,
    pub initialAnalyticJacobianC: initialAnalyticalJacobian_func_ptr,
    pub initialAnalyticJacobianD: initialAnalyticalJacobian_func_ptr,
    pub initialAnalyticJacobianF: initialAnalyticalJacobian_func_ptr,
    pub initialAnalyticJacobianH: initialAnalyticalJacobian_func_ptr,

    pub functionJacA_column: jacobianColumn_func_ptr,
    pub functionJacADJ_column: jacobianColumn_func_ptr,
    pub functionJacB_column: jacobianColumn_func_ptr,
    pub functionJacC_column: jacobianColumn_func_ptr,
    pub functionJacD_column: jacobianColumn_func_ptr,
    pub functionJacF_column: jacobianColumn_func_ptr,
    pub functionJacH_column: jacobianColumn_func_ptr,

    pub getDAG_JacA: Option<unsafe extern "C" fn(*mut DATA, *mut threadData_t, *mut JACOBIAN)>,

    pub linear_model_frame: Option<unsafe extern "C" fn() -> *const c_char>,
    pub linear_model_datarecovery_frame: Option<unsafe extern "C" fn() -> *const c_char>,

    pub mayer: Option<unsafe extern "C" fn(*mut DATA, *mut *mut modelica_real, *mut i16) -> c_int>,
    pub lagrange: Option<unsafe extern "C" fn(*mut DATA, *mut *mut modelica_real, *mut i16, *mut i16) -> c_int>,
    pub getInputVarIndicesInOptimization: Option<unsafe extern "C" fn(*mut DATA, *mut c_int, *mut c_int) -> c_int>,
    pub pickUpBoundsForInputsInOptimization: Option<
        unsafe extern "C" fn(
            *mut DATA,
            *mut modelica_real,
            *mut modelica_real,
            *mut modelica_real,
            *mut modelica_boolean,
            *mut *mut c_char,
            *mut modelica_real,
            *mut modelica_real,
        ) -> c_int,
    >,
    pub setInputData: Option<unsafe extern "C" fn(*mut DATA) -> c_int>,
    pub getTimeGrid:
        Option<unsafe extern "C" fn(*mut DATA, *mut modelica_integer, *mut *mut modelica_integer) -> c_int>,

    pub function_initSynchronous: Option<unsafe extern "C" fn(*mut DATA, *mut threadData_t)>,
    pub function_updateSynchronous: Option<unsafe extern "C" fn(*mut DATA, *mut threadData_t, c_long)>,
    pub function_equationsSynchronous:
        Option<unsafe extern "C" fn(*mut DATA, *mut threadData_t, c_long, c_long) -> c_int>,

    pub inputNames: Option<unsafe extern "C" fn(*mut DATA, *mut *mut c_char) -> c_int>,
    pub dataReconciliationInputNames: Option<unsafe extern "C" fn(*mut DATA, *mut *mut c_char) -> c_int>,
    pub dataReconciliationUnmeasuredVariables: Option<unsafe extern "C" fn(*mut DATA, *mut *mut c_char) -> c_int>,

    pub initialPartialFMIDER: initialAnalyticalJacobian_func_ptr,
    pub functionJacFMIDER_column: jacobianColumn_func_ptr,
    pub INDEX_JAC_FMIDER: c_int,

    pub initialPartialFMIDERINIT: initialAnalyticalJacobian_func_ptr,
    pub functionJacFMIDERINIT_column: jacobianColumn_func_ptr,
    pub INDEX_JAC_FMIDERINIT: c_int,

    /// Per base type, the alias table an FMI value reference resolves through:
    /// entry `vr - (nVariables + nParameters)` is the value reference this alias
    /// stands for, or `-(vr + 1)` when it stands for its negation.
    pub fmiRealAliasIndexes: *const c_int,
    pub fmiIntegerAliasIndexes: *const c_int,
    pub fmiBooleanAliasIndexes: *const c_int,
    pub fmiStringAliasIndexes: *const c_int,
    /// The size parameters of derived dimensions of resizable arrays (N-1), from
    /// the start values; before the sizes are computed. `None` if the model has none.
    pub updateStructuralParameters: Option<unsafe extern "C" fn(*mut DATA, *mut threadData_t)>,
    /// The next time a `time >= e` / `time < e` relation switches, or `DBL_MAX`.
    pub function_nextTimeEvent: Option<unsafe extern "C" fn(*mut DATA, *mut threadData_t) -> f64>,
}

/// The solver defaults `initializeDataStruc` installs (util/simulation_options.h,
/// mixedSystem.h).
/// `simulation_options.h`'s solver enumerations, as `simulationInfo` holds them.
pub const LS_LAPACK: c_int = 1;
pub const LS_LIS: c_int = 2;
pub const LS_KLU: c_int = 3;
pub const LS_TOTALPIVOT: c_int = 4;
pub const LS_DEFAULT: c_int = 5;
pub const NLS_HYBRID: c_int = 1;
pub const NLS_KINSOL: c_int = 2;
pub const NLS_KINSOL_B: c_int = 3;
pub const NLS_NEWTON: c_int = 4;
pub const NLS_MIXED: c_int = 5;
pub const NLS_HOMOTOPY: c_int = 6;
pub const NLS_LS_DEFAULT: c_int = 1;
pub const NLS_LS_TOTALPIVOT: c_int = 2;
pub const NLS_LS_LAPACK: c_int = 3;
pub const NLS_LS_KLU: c_int = 4;
pub const LSS_DEFAULT: c_int = 1;
pub const LSS_LIS: c_int = 2;
pub const LSS_KLU: c_int = 3;
pub const MIXED_SEARCH: c_int = 1;
pub const NEWTON_DAMPED2: c_int = 2;
/// The `*_MAX` sizes of the name/description tables `-help` prints.
pub const S_MAX: c_int = 15;
pub const IIM_MAX: c_int = 3;
pub const LS_MAX: c_int = 6;
pub const LSS_MAX: c_int = 4;
pub const NLS_MAX: c_int = 7;
pub const NLS_LS_MAX: c_int = 5;
pub const NEWTON_MAX: c_int = 6;
pub const JAC_MAX: c_int = 8;
pub const IDA_LS_MAX: c_int = 6;
pub const OMC_SIM_LOG_MAX: c_int = 58;

/// `omc_alloc_interface_t` (gc/omc_gc.h): the allocator libOpenModelicaRuntimeC
/// builds Strings with. Arrays that hold `modelica_string`s must come from its
/// `malloc_uncollectable`, or the collector does not see them as roots.
#[repr(C)]
pub struct omc_alloc_interface_t {
    pub init: Option<unsafe extern "C" fn()>,
    pub malloc: Option<unsafe extern "C" fn(usize) -> *mut c_void>,
    pub malloc_atomic: Option<unsafe extern "C" fn(usize) -> *mut c_void>,
    pub malloc_string: Option<unsafe extern "C" fn(usize) -> *mut c_char>,
    pub malloc_strdup: Option<unsafe extern "C" fn(*const c_char) -> *mut c_char>,
    pub collect_a_little: Option<unsafe extern "C" fn() -> c_int>,
    pub malloc_uncollectable: Option<unsafe extern "C" fn(usize) -> *mut c_void>,
    pub free_uncollectable: Option<unsafe extern "C" fn(*mut c_void)>,
    pub malloc_string_persist: Option<unsafe extern "C" fn(usize) -> *mut c_void>,
    pub free_string_persist: Option<unsafe extern "C" fn(*mut c_void)>,
}

unsafe extern "C" {
    pub static omc_alloc_interface: omc_alloc_interface_t;
    pub static omc_alloc_interface_rc: omc_alloc_interface_t;
}

/// `enum _FLAG` (util/simulation_options.h), indexing `omc_flag`/`omc_flagValue`.
/// Only the entries the generated code or this runtime reads are named;
/// `tests/abi_layout.rs` checks every one against the header.
pub const FLAG_MAX: usize = 159;
pub const FLAG_NO_SCALING: usize = 101;
pub const FLAG_EMIT_PROTECTED: usize = 15;
pub const FLAG_F: usize = 17;
pub const FLAG_IDAS: usize = 41;
pub const FLAG_IGNORE_HIDERESULT: usize = 42;
pub const FLAG_IIF: usize = 43;
pub const FLAG_INPUT_CSV: usize = 48;
pub const FLAG_INPUT_PATH: usize = 50;
pub const FLAG_LV: usize = 66;
pub const FLAG_MOO_OPTIMIZATION: usize = 77;
pub const FLAG_NOEMIT: usize = 94;
pub const FLAG_OUTPUT_FORMAT: usize = 107;
pub const FLAG_OUTPUT_PATH: usize = 108;
pub const FLAG_OVERRIDE: usize = 109;
pub const FLAG_OVERRIDE_FILE: usize = 110;
pub const FLAG_PARMODNUMTHREADS: usize = 151;
pub const FLAG_R: usize = 112;
pub const FLAG_S: usize = 133;
pub const FLAG_VARIABLE_FILTER: usize = 149;
