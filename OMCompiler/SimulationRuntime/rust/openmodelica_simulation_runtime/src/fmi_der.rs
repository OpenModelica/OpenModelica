//! The Jacobians of an FMU's `fmi*GetDirectionalDerivative`: `FMIDER` after
//! Initialization Mode and `FMIDERINIT` in it. Their indices do not address
//! `analyticJacobians`, so each instance has its own, as in C's `fmi2Instantiate`.

use core::ffi::c_void;
use core::sync::atomic::{AtomicU32, Ordering};

use crate::abi::*;

pub type Jacs = [*mut JACOBIAN; 2];

#[cfg(feature = "fmi")]
const COLUMN_FNS: [&str; 2] = ["functionJacFMIDER_column", "functionJacFMIDERINIT_column"];
#[cfg(feature = "fmi")]
const CONST_FNS: [&str; 2] = ["functionJacFMIDER_constantEqns", "functionJacFMIDERINIT_constantEqns"];

/// Seeds then results of each matrix, the same for every instance of the model.
static WORDS: [AtomicU32; 2] = [AtomicU32::new(0), AtomicU32::new(0)];

pub fn words() -> [u32; 2] {
    core::array::from_fn(|k| WORDS[k].load(Ordering::Relaxed))
}

fn columns(data: *mut DATA) -> [jacobianColumn_func_ptr; 2] {
    let cb = unsafe { &*(*data).callback };
    [cb.functionJacFMIDER_column, cb.functionJacFMIDERINIT_column]
}

/// `initialPartialFMIDER` and `initialPartialFMIDERINIT`; null where the model
/// has no such matrix.
pub fn initialize(data: *mut DATA, thread_data: *mut threadData_t) -> Jacs {
    let cb = unsafe { &*(*data).callback };
    let inits = [cb.initialPartialFMIDER, cb.initialPartialFMIDERINIT];
    let columns = columns(data);
    core::array::from_fn(|k| {
        let mut j: *mut JACOBIAN = core::ptr::null_mut();
        if let (Some(init), Some(_)) = (inits[k], columns[k]) {
            j = crate::model_data::calloc(1);
            let ok =
                unsafe { init(data, thread_data, j) == 0 && !(*j).seedVars.is_null() && !(*j).resultVars.is_null() };
            if !ok {
                free(&mut j);
            }
        }
        let words = unsafe { j.as_ref() }.map_or(0, |j| (j.sizeCols + j.sizeRows) as u32);
        WORDS[k].store(words, Ordering::Relaxed);
        j
    })
}

fn free(j: &mut *mut JACOBIAN) {
    let p = core::mem::replace(j, core::ptr::null_mut());
    if let Some(r) = unsafe { p.as_mut() } {
        crate::data::free_jacobian(r);
        unsafe { libc::free(p as *mut c_void) };
    }
}

pub fn free_all(jacs: &mut Jacs) {
    jacs.iter_mut().for_each(free);
}

/// The seed and result windows at `offs`, for the region map.
pub fn regions(jacs: &Jacs, offs: [u32; 2]) -> Vec<(u32, u32, *mut c_void)> {
    let mut out = Vec::new();
    for (&j, base) in jacs.iter().zip(offs) {
        let Some(j) = (unsafe { j.as_ref() }) else { continue };
        let seeds = j.sizeCols as u32 * 8;
        out.push((base, seeds, j.seedVars as *mut c_void));
        out.push((base + seeds, j.sizeRows as u32 * 8, j.resultVars as *mut c_void));
    }
    out
}

/// Matrix `k` for the seeds in its window. C's FMU calls the callback, not the
/// Jacobian's `evalColumn`, which `initJacobian` leaves null for a matrix without
/// column equations.
pub fn eval(data: *mut DATA, thread_data: *mut threadData_t, jacs: &Jacs, k: usize, constant: bool) {
    let j = jacs[k];
    let Some(jac) = (unsafe { j.as_ref() }) else { return };
    let f = match constant {
        true => jac.constColEqns,
        false => columns(data)[k],
    };
    if let Some(f) = f {
        unsafe { f(data, thread_data, j, core::ptr::null_mut()) };
    }
}

/// What the component evaluates matrix `k` through: its window at `off` and, per
/// value reference, the column of a known and the row of an unknown. An index
/// outside the matrix is left out.
#[cfg(feature = "fmi")]
pub fn describe(
    jacs: &Jacs,
    k: usize,
    off: u32,
    knowns: Vec<(u32, u32)>,
    unknowns: Vec<(u32, u32)>,
) -> Option<openmodelica_sim_meta::FmiJac> {
    let j = unsafe { jacs[k].as_ref()? };
    let (cols, rows) = (j.sizeCols as u32, j.sizeRows as u32);
    let within = |map: Vec<(u32, u32)>, n: u32| {
        let mut map: Vec<(u32, u32)> = map.into_iter().filter(|&(_, ix)| ix < n).collect();
        map.sort_unstable();
        map
    };
    Some(openmodelica_sim_meta::FmiJac {
        seed_offs: (0..cols).map(|c| off + c * 8).collect(),
        result_offs: (0..rows).map(|r| off + (cols + r) * 8).collect(),
        knowns: within(knowns, cols),
        unknowns: within(unknowns, rows),
        column_fn: COLUMN_FNS[k].to_string(),
        const_fn: match j.constColEqns.is_some() {
            true => CONST_FNS[k].to_string(),
            false => String::new(),
        },
    })
}
