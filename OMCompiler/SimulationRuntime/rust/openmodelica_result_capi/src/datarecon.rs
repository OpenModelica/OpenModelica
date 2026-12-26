//! `omc_datarecon_*`: the C ABI declared in `include/omc_datarecon.h`, over
//! `openmodelica_datarecon`.

#![allow(non_camel_case_types)]

use std::ffi::{CString, c_char, c_double, c_int, c_void};
use std::panic::{AssertUnwindSafe, catch_unwind};

use openmodelica_datarecon::{Info, InputFile, Jacobian, Level, Matrix, Model, ModelResult, Options, Variable};

use crate::cstr;

#[repr(C)]
pub struct omc_datarecon_variable {
    pub name: *const c_char,
    pub display_unit: *const c_char,
    pub comment: *const c_char,
}

#[repr(C)]
pub struct omc_datarecon_info {
    pub prefix: *const c_char,
    pub model_name: *const c_char,
    pub model_file: *const c_char,
    pub model_dir: *const c_char,
    pub version: *const c_char,
    pub measured: *const omc_datarecon_variable,
    pub n_measured: usize,
    pub unmeasured: *const omc_datarecon_variable,
    pub n_unmeasured: usize,
    pub n_setc: usize,
    pub n_related_boundary: usize,
}

#[repr(C)]
pub struct omc_datarecon_options {
    pub reconcile: c_int,
    pub boundary: c_int,
    pub state: c_int,
    pub log_jac: c_int,
    pub sx: *const c_char,
    pub sx_path: *const c_char,
    pub cx: *const c_char,
    pub cx_path: *const c_char,
    pub eps: *const c_char,
    pub input_path: *const c_char,
    pub output_path: *const c_char,
}

#[repr(C)]
pub struct omc_datarecon_model {
    pub model: *mut c_void,
    pub solve: unsafe extern "C" fn(*mut c_void, *const c_double, usize) -> c_int,
    pub setc: *const c_double,
    pub setb: *const c_double,
    pub jacobian: unsafe extern "C" fn(*mut c_void, c_int, *mut usize, *mut usize) -> *const c_double,
    pub log: unsafe extern "C" fn(*mut c_void, c_int, *const c_char),
}

fn slice<'a, T>(p: *const T, n: usize) -> &'a [T] {
    if p.is_null() || n == 0 {
        &[]
    } else {
        unsafe { std::slice::from_raw_parts(p, n) }
    }
}

fn variables(p: *const omc_datarecon_variable, n: usize) -> Vec<Variable> {
    slice(p, n)
        .iter()
        .map(|v| Variable {
            name: cstr(v.name),
            display_unit: cstr(v.display_unit),
            comment: cstr(v.comment),
        })
        .collect()
}

impl omc_datarecon_info {
    fn get(&self) -> Info {
        Info {
            prefix: cstr(self.prefix),
            model_name: cstr(self.model_name),
            model_file: cstr(self.model_file),
            model_dir: cstr(self.model_dir),
            version: cstr(self.version),
            measured: variables(self.measured, self.n_measured),
            unmeasured: variables(self.unmeasured, self.n_unmeasured),
            n_setc: self.n_setc,
            n_related_boundary: self.n_related_boundary,
        }
    }
}

impl omc_datarecon_options {
    fn get(&self) -> Options {
        let string = |p: *const c_char| (!p.is_null()).then(|| cstr(p));
        let file = |name, path| string(name).map(|name| InputFile { name, path: cstr(path) });
        Options {
            reconcile: self.reconcile != 0,
            boundary: self.boundary != 0,
            state: self.state != 0,
            sx: file(self.sx, self.sx_path),
            cx: file(self.cx, self.cx_path),
            eps: string(self.eps),
            input_path: string(self.input_path),
            output_path: string(self.output_path),
            log_jac: self.log_jac != 0,
        }
    }
}

struct CModel<'a> {
    c: &'a omc_datarecon_model,
    n_setc: usize,
    n_setb: usize,
}

impl Model for CModel<'_> {
    fn solve(&mut self, measured: &[f64]) -> ModelResult<()> {
        match unsafe { (self.c.solve)(self.c.model, measured.as_ptr(), measured.len()) } {
            0 => Err("an equation or an assertion failed"),
            _ => Ok(()),
        }
    }

    fn setc(&mut self) -> ModelResult<Vec<f64>> {
        Ok(slice(self.c.setc, self.n_setc).to_vec())
    }

    fn setb(&mut self) -> ModelResult<Vec<f64>> {
        Ok(slice(self.c.setb, self.n_setb).to_vec())
    }

    fn jacobian(&mut self, which: Jacobian) -> ModelResult<Option<Matrix>> {
        let (mut rows, mut cols) = (0, 0);
        let h = (which == Jacobian::H) as c_int;
        let values = unsafe { (self.c.jacobian)(self.c.model, h, &mut rows, &mut cols) };
        Ok((!values.is_null()).then(|| Matrix {
            rows,
            cols,
            data: slice(values, rows * cols).to_vec(),
        }))
    }

    fn log(&mut self, level: Level, message: &str) {
        let message = CString::new(message.replace('\0', "")).unwrap_or_default();
        unsafe { (self.c.log)(self.c.model, level as c_int, message.as_ptr()) }
    }
}

fn with<T>(
    info: *const omc_datarecon_info,
    options: *const omc_datarecon_options,
    model: *const omc_datarecon_model,
    f: impl FnOnce(&Info, &Options, &mut dyn Model) -> T,
) -> Option<T> {
    let (info, options, c) = unsafe { (info.as_ref()?.get(), options.as_ref()?.get(), model.as_ref()?) };
    let mut model = CModel {
        c,
        n_setc: info.n_setc,
        n_setb: info.unmeasured.len(),
    };
    catch_unwind(AssertUnwindSafe(|| f(&info, &options, &mut model))).ok()
}

#[unsafe(no_mangle)]
pub extern "C" fn omc_datarecon_run(
    info: *const omc_datarecon_info,
    options: *const omc_datarecon_options,
    model: *const omc_datarecon_model,
) -> c_int {
    with(info, options, model, openmodelica_datarecon::run).unwrap_or(false) as c_int
}

#[unsafe(no_mangle)]
pub extern "C" fn omc_datarecon_report_run_failure(
    info: *const omc_datarecon_info,
    options: *const omc_datarecon_options,
    model: *const omc_datarecon_model,
) {
    with(info, options, model, openmodelica_datarecon::report_run_failure);
}
