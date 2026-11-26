//! `modelInfoGetEquation`: the equations of `<Model>_init.bin`.
//!
//! What C's `simulation_info_json.c` reads from `_info.json`. Every generated
//! nonlinear residual names its iteration variables through it on an inf/nan, so
//! the symbol has to exist for such a model to link at all; `LOG_NLS`, the
//! homotopy path CSV and the Newton diagnostics then read the same list.
//!
//! Read lazily and once, as C does, and never freed: the strings are handed out as
//! `const char*` the generated code keeps no ownership of.

use core::ffi::{c_char, c_int, c_long};

use openmodelica_solvers::omclog;

use crate::abi::*;

/// One equation's decoded entry. The `CString`s and the `*const c_char` array over
/// them are leaked with the table, so a handed-out `EQUATION_INFO` stays valid.
struct Entry {
    section: c_int,
    /// C's `profileBlockIndex`: the equation's clock under `+profiling`, -1 for none.
    profile_block: c_int,
    vars: Vec<*const c_char>,
    uses: Vec<*const c_char>,
}

struct Table {
    entries: Vec<Entry>,
    functions: Vec<String>,
    /// C's `nProfileBlocks`.
    n_profile_blocks: c_int,
}

struct TableCell(core::cell::UnsafeCell<(Option<String>, Option<Table>)>);
// A simulation executable runs one model on one thread, as the C runtime does.
unsafe impl Sync for TableCell {}
static TABLE: TableCell = TableCell(core::cell::UnsafeCell::new((None, None)));

/// The init file the model was read from, for the table to be read from later.
pub fn set_init_file(path: &str) {
    let cell = unsafe { &mut *TABLE.0.get() };
    if cell.0.as_deref() != Some(path) {
        *cell = (Some(path.to_owned()), None);
    }
}

/// The empty entry C hands back for a model without the information or an index
/// out of range.
fn dummy() -> EQUATION_INFO {
    // The generated residual reads `vars[i]` before it knows `numVar`, so the
    // dummy still has to point somewhere: one empty string, as C's does.
    struct Empty([*const c_char; 1]);
    unsafe impl Sync for Empty {}
    static EMPTY: Empty = Empty([c"".as_ptr()]);
    EQUATION_INFO {
        id: -1,
        section: EQUATION_SECTION_UNKNOWN,
        profileBlockIndex: 0,
        parent: 0,
        numVar: -1,
        vars: EMPTY.0.as_ptr(),
        numVarUsed: 0,
        varsUsed: core::ptr::null(),
        ..unsafe { core::mem::zeroed() }
    }
}

fn leak_str(s: &str) -> *const c_char {
    let c = std::ffi::CString::new(s).unwrap_or_default();
    Box::leak(c.into_boxed_c_str()).as_ptr()
}

fn section_code(section: u8) -> c_int {
    match section {
        omc_init::EQ_SECTION_INITIAL_LAMBDA0 => EQUATION_SECTION_INIT_LAMBDA0,
        omc_init::EQ_SECTION_INITIAL => EQUATION_SECTION_INITIAL,
        omc_init::EQ_SECTION_REGULAR => EQUATION_SECTION_REGULAR,
        _ => EQUATION_SECTION_UNKNOWN,
    }
}

/// C's `modelInfoInit`: read the table once, from the init file of `md` when no
/// other was named. A model without one keeps an empty table and every lookup is
/// the dummy.
fn load(md: Option<&MODEL_DATA>) -> &'static Table {
    let cell = unsafe { &mut *TABLE.0.get() };
    if cell.0.is_none()
        && let Some(md) = md
    {
        cell.0 = Some(crate::model_data::init_file_path(md));
    }
    if cell.1.is_none() {
        let path = cell.0.clone().unwrap_or_default();
        let table = omc_init::InitFile::read_equations(&path).map(read).unwrap_or_else(|msg| {
            omclog::warning(omclog::STDOUT, true, &msg);
            omclog::warning(
                omclog::STDOUT,
                false,
                "The simulation continues without the equation information: messages do not name the variables of an equation system and profiling data is not available.",
            );
            omclog::close_warning(omclog::STDOUT);
            Table {
                entries: Vec::new(),
                functions: Vec::new(),
                n_profile_blocks: 0,
            }
        });
        cell.1 = Some(table);
    }
    cell.1.as_ref().expect("equation table")
}

fn read(eqs: omc_init::Equations) -> Table {
    // C's `readEquations`: under `+profiling=all` every equation but the dummy is a
    // profile block (block 0 belongs to none), under `blocks` only the systems.
    let level = unsafe { crate::support::measure_time_flag };
    let mut n_profile_blocks = if level & 2 != 0 { 1 } else { 0 };
    let entries = eqs
        .equations
        .iter()
        .enumerate()
        .map(|(i, e)| {
            let system = level & 1 != 0 && matches!(e.tag, omc_init::EQ_TAG_SYSTEM | omc_init::EQ_TAG_TORN_SYSTEM);
            let profile_block = if i > 0 && (level & 2 != 0 || system) {
                n_profile_blocks += 1;
                n_profile_blocks - 1
            } else if system {
                -1
            } else {
                0
            };
            Entry {
                section: section_code(e.section),
                profile_block,
                vars: e.defines.iter().map(|s| leak_str(s)).collect(),
                uses: e.uses.iter().map(|s| leak_str(s)).collect(),
            }
        })
        .collect();
    Table {
        entries,
        functions: eqs.functions,
        n_profile_blocks,
    }
}

/// C's `modelInfoInit` under `+profiling`: the profile-block count the generated
/// code's clock indices are relative to, before anything ticks one.
pub fn init_profiling(md: &mut MODEL_DATA) {
    if unsafe { crate::support::measure_time_flag } == 0 {
        return;
    }
    let table = load(Some(md));
    md.modelDataXml.nProfileBlocks = table.n_profile_blocks as c_long;
}

/// What `+profiling` reports on, from the `_info.json` and `modelData`'s variable
/// arrays in C's `printModelInfo` order. `None` for a model not translated with it.
pub fn prof_info(data: *mut DATA) -> Option<openmodelica_sim_meta::ProfInfo> {
    use openmodelica_sim_meta::{ProfEq, ProfFn, ProfInfo, ProfVar, SrcInfo};
    let level = unsafe { crate::support::measure_time_flag };
    if level == 0 {
        return None;
    }
    let md = unsafe { &*(*data).modelData };
    let table = load(Some(md));
    let cstr = |p: *const c_char| -> String {
        if p.is_null() {
            String::new()
        } else {
            unsafe { core::ffi::CStr::from_ptr(p) }.to_string_lossy().into_owned()
        }
    };
    let src = |i: &FILE_INFO| SrcInfo {
        file: cstr(i.filename),
        line_start: i.lineStart,
        col_start: i.colStart,
        line_end: i.lineEnd,
        col_end: i.colEnd,
        read_only: i.readonly != 0,
    };
    let mut vars = Vec::new();
    let mut push = |info: &VAR_INFO| {
        vars.push(ProfVar {
            id: info.id as u32,
            name: cstr(info.name),
            comment: cstr(info.comment),
            info: src(&info.info),
        });
    };
    unsafe {
        for i in 0..md.nVariablesRealArray.max(0) as usize {
            push(&(*md.realVarsData.add(i)).info);
        }
        for i in 0..md.nParametersRealArray.max(0) as usize {
            push(&(*md.realParameterData.add(i)).info);
        }
        for i in 0..md.nVariablesIntegerArray.max(0) as usize {
            push(&(*md.integerVarsData.add(i)).info);
        }
        for i in 0..md.nParametersIntegerArray.max(0) as usize {
            push(&(*md.integerParameterData.add(i)).info);
        }
        for i in 0..md.nVariablesBooleanArray.max(0) as usize {
            push(&(*md.booleanVarsData.add(i)).info);
        }
        for i in 0..md.nParametersBooleanArray.max(0) as usize {
            push(&(*md.booleanParameterData.add(i)).info);
        }
        for i in 0..md.nVariablesStringArray.max(0) as usize {
            push(&(*md.stringVarsData.add(i)).info);
        }
        for i in 0..md.nParametersStringArray.max(0) as usize {
            push(&(*md.stringParameterData.add(i)).info);
        }
    }
    let functions = table
        .functions
        .iter()
        .map(|n| ProfFn {
            name: n.clone(),
            info: SrcInfo::default(),
        })
        .collect();
    let equations = table
        .entries
        .iter()
        .enumerate()
        .map(|(i, e)| ProfEq {
            id: i as u32,
            defines: e.vars.iter().map(|p| cstr(*p)).collect(),
        })
        .collect();
    // C's `modelInfoGetEquationIndexByProfileBlock`: the dummy (index 0) where no
    // equation owns the block.
    let blocks = (0..table.n_profile_blocks)
        .map(|k| table.entries.iter().position(|e| e.profile_block == k).unwrap_or(0) as u32)
        .collect();
    Some(ProfInfo {
        level: level as u8,
        functions,
        vars,
        equations,
        blocks,
    })
}

/// C's `modelInfoGetEquation`, by value as the generated code calls it.
#[unsafe(no_mangle)]
pub extern "C" fn modelInfoGetEquation(xml: *mut MODEL_DATA_XML, ix: usize) -> EQUATION_INFO {
    if xml.is_null() {
        return dummy();
    }
    let table = load(None);
    let Some(e) = table.entries.get(ix) else {
        return dummy();
    };
    EQUATION_INFO {
        id: ix as c_int,
        section: e.section,
        profileBlockIndex: e.profile_block,
        parent: 0,
        numVar: e.vars.len() as c_int,
        vars: e.vars.as_ptr(),
        numVarUsed: e.uses.len() as c_int,
        varsUsed: e.uses.as_ptr(),
        ..unsafe { core::mem::zeroed() }
    }
}

/// The iteration-variable names of one system, for the shared solver's log lines.
pub fn equation_vars(data: *mut DATA, eq_index: u32) -> Vec<String> {
    let table = load(Some(unsafe { &*(*data).modelData }));
    match table.entries.get(eq_index as usize) {
        Some(e) => e
            .vars
            .iter()
            .map(|p| unsafe { core::ffi::CStr::from_ptr(*p) }.to_string_lossy().into_owned())
            .collect(),
        None => Vec::new(),
    }
}

/// Whether the equation is in the `initialEquations` section, as `LOG_EBDD` labels it.
pub fn is_initial_section(data: *mut DATA, eq_index: u32) -> bool {
    load(Some(unsafe { &*(*data).modelData }))
        .entries
        .get(eq_index as usize)
        .is_some_and(|e| e.section == EQUATION_SECTION_INITIAL)
}

/// Whether the equation is in the section `LOG_NLS_NEWTON_DIAGNOSTICS` reports on:
/// `initialEquations_lambda0`, or `initialEquations` for a model without one.
pub fn is_init_diag_section(data: *mut DATA, eq_index: u32) -> bool {
    let has_lambda0 = unsafe { (*(*data).callback).functionInitialEquations_lambda0.is_some() };
    match load(Some(unsafe { &*(*data).modelData }))
        .entries
        .get(eq_index as usize)
    {
        Some(e) => {
            e.section == EQUATION_SECTION_INIT_LAMBDA0 || (e.section == EQUATION_SECTION_INITIAL && !has_lambda0)
        }
        None => false,
    }
}
