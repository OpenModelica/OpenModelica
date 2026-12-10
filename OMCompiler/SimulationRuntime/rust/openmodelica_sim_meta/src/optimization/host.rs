//! Ipopt for a runtime this process runs in wasm, which imports Ipopt's C API
//! (`omc_ipopt.*`): the host serves it with the native Ipopt and calls back
//! through [`Eval`].

/// Whether this build has Ipopt.
pub const LINKED: bool = cfg!(ipopt);

/// The callbacks of `CreateIpoptProblem`. A structure query passes no `values`
/// (and `x` may be absent), a value query no structure.
pub trait Eval {
    fn f(&mut self, x: &[f64], new_x: bool, obj: &mut f64) -> bool;
    fn grad_f(&mut self, x: &[f64], new_x: bool, grad: &mut [f64]) -> bool;
    fn g(&mut self, x: &[f64], new_x: bool, g: &mut [f64]) -> bool;
    fn jac_g(
        &mut self,
        x: Option<&[f64]>,
        new_x: bool,
        structure: Option<(&mut [i32], &mut [i32])>,
        values: Option<&mut [f64]>,
    ) -> bool;
    #[allow(clippy::too_many_arguments)]
    fn h(
        &mut self,
        x: Option<&[f64]>,
        new_x: bool,
        obj_factor: f64,
        lambda: Option<&[f64]>,
        new_lambda: bool,
        structure: Option<(&mut [i32], &mut [i32])>,
        values: Option<&mut [f64]>,
    ) -> bool;
}

pub struct Problem {
    #[cfg(ipopt)]
    nlp: super::ipopt::Nlp,
    pub n: usize,
    pub m: usize,
    pub nele_jac: usize,
    pub nele_hess: usize,
}

impl Problem {
    /// `CreateIpoptProblem`; `None` without Ipopt or when it refuses.
    #[allow(unused_variables)]
    pub fn new(
        x_l: &mut [f64],
        x_u: &mut [f64],
        g_l: &mut [f64],
        g_u: &mut [f64],
        nele_jac: usize,
        nele_hess: usize,
    ) -> Option<Problem> {
        #[cfg(ipopt)]
        {
            let (n, m) = (x_l.len(), g_l.len());
            let nlp = super::ipopt::Nlp::new(
                super::ipopt::Bounds {
                    x_min: x_l,
                    x_max: x_u,
                    g_min: g_l,
                    g_max: g_u,
                    nele_jac,
                    nele_hess,
                },
                super::ipopt::Callbacks {
                    f: tramp::f,
                    g: tramp::g,
                    grad_f: tramp::grad_f,
                    jac_g: tramp::jac_g,
                    h: tramp::h,
                },
            )
            .ok()?;
            Some(Problem {
                nlp,
                n,
                m,
                nele_jac,
                nele_hess,
            })
        }
        #[cfg(not(ipopt))]
        None
    }

    #[allow(unused_variables)]
    pub fn str_option(&self, keyword: &str, val: &str) -> bool {
        #[cfg(ipopt)]
        return self.nlp.str_option(keyword, val);
        #[cfg(not(ipopt))]
        false
    }

    #[allow(unused_variables)]
    pub fn num_option(&self, keyword: &str, val: f64) -> bool {
        #[cfg(ipopt)]
        return self.nlp.num_option(keyword, val);
        #[cfg(not(ipopt))]
        false
    }

    #[allow(unused_variables)]
    pub fn int_option(&self, keyword: &str, val: i32) -> bool {
        #[cfg(ipopt)]
        return self.nlp.int_option(keyword, val);
        #[cfg(not(ipopt))]
        false
    }

    /// `IpoptSolve`, its `ApplicationReturnStatus`.
    #[allow(unused_variables)]
    pub fn solve(
        &self,
        x: &mut [f64],
        obj: &mut f64,
        mult_g: &mut [f64],
        mult_x_l: &mut [f64],
        mult_x_u: &mut [f64],
        eval: &mut dyn Eval,
    ) -> i32 {
        #[cfg(ipopt)]
        {
            let mut eval = eval;
            let ud = &mut eval as *mut &mut dyn Eval as *mut core::ffi::c_void;
            self.nlp.solve(x, obj, mult_g, mult_x_l, mult_x_u, ud)
        }
        #[cfg(not(ipopt))]
        -1
    }
}

#[cfg(ipopt)]
mod tramp {
    use super::super::ipopt::{Index, Number};
    use super::Eval;
    use core::ffi::c_void;

    unsafe fn eval<'a>(ud: *mut c_void) -> &'a mut dyn Eval {
        unsafe { &mut **(ud as *mut &mut dyn Eval) }
    }

    unsafe fn vals<'a>(p: *mut Number, n: Index) -> Option<&'a mut [f64]> {
        if n <= 0 {
            return Some(&mut []);
        }
        (!p.is_null()).then(|| unsafe { core::slice::from_raw_parts_mut(p, n as usize) })
    }

    unsafe fn structure<'a>(r: *mut Index, c: *mut Index, n: Index) -> Option<(&'a mut [i32], &'a mut [i32])> {
        (!r.is_null() && !c.is_null()).then(|| unsafe {
            (
                core::slice::from_raw_parts_mut(r, n as usize),
                core::slice::from_raw_parts_mut(c, n as usize),
            )
        })
    }

    pub(super) unsafe extern "C" fn f(
        n: Index,
        x: *mut Number,
        new_x: bool,
        obj: *mut Number,
        ud: *mut c_void,
    ) -> bool {
        unsafe {
            let Some(x) = vals(x, n) else { return false };
            eval(ud).f(x, new_x, &mut *obj)
        }
    }

    pub(super) unsafe extern "C" fn grad_f(
        n: Index,
        x: *mut Number,
        new_x: bool,
        grad: *mut Number,
        ud: *mut c_void,
    ) -> bool {
        unsafe {
            let (Some(x), Some(grad)) = (vals(x, n), vals(grad, n)) else {
                return false;
            };
            eval(ud).grad_f(x, new_x, grad)
        }
    }

    pub(super) unsafe extern "C" fn g(
        n: Index,
        x: *mut Number,
        new_x: bool,
        m: Index,
        g: *mut Number,
        ud: *mut c_void,
    ) -> bool {
        unsafe {
            let (Some(x), Some(g)) = (vals(x, n), vals(g, m)) else {
                return false;
            };
            eval(ud).g(x, new_x, g)
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) unsafe extern "C" fn jac_g(
        n: Index,
        x: *mut Number,
        new_x: bool,
        _m: Index,
        nele: Index,
        i_row: *mut Index,
        j_col: *mut Index,
        values: *mut Number,
        ud: *mut c_void,
    ) -> bool {
        unsafe {
            let x = vals(x, n).map(|x| &*x);
            eval(ud).jac_g(x, new_x, structure(i_row, j_col, nele), vals(values, nele))
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) unsafe extern "C" fn h(
        n: Index,
        x: *mut Number,
        new_x: bool,
        obj_factor: Number,
        m: Index,
        lambda: *mut Number,
        new_lambda: bool,
        nele: Index,
        i_row: *mut Index,
        j_col: *mut Index,
        values: *mut Number,
        ud: *mut c_void,
    ) -> bool {
        unsafe {
            let x = vals(x, n).map(|x| &*x);
            let lambda = vals(lambda, m).map(|l| &*l);
            eval(ud).h(
                x,
                new_x,
                obj_factor,
                lambda,
                new_lambda,
                structure(i_row, j_col, nele),
                vals(values, nele),
            )
        }
    }
}
