//! `omc_ipopt.*`, Ipopt's C API as the wasm runtime imports it: the native Ipopt
//! solves, and its callbacks call the runtime's through its function table.

use std::cell::RefCell;

use openmodelica_sim_meta::optimization::IPOPT_BANNER;
use openmodelica_sim_meta::optimization::host::{Eval, Problem};
use wasmtime::{Caller, Extern, FuncType, Linker, Memory, Table, TypedFunc, Val, ValType};

use crate::host::HostState;

type Result<T> = wasmtime::Result<T>;

struct Created {
    problem: Problem,
    /// Table indices of `eval_f`, `eval_g`, `eval_grad_f`, `eval_jac_g`, `eval_h`.
    cb: [u32; 5],
    /// Off with the option `sb`.
    banner: bool,
}

const F: usize = 0;
const G: usize = 1;
const GRAD_F: usize = 2;
const JAC_G: usize = 3;
const H: usize = 4;

/// Ipopt's `Internal_Error`.
const INTERNAL_ERROR: i32 = -199;

thread_local! {
    static PROBLEMS: RefCell<Vec<Option<Created>>> = const { RefCell::new(Vec::new()) };
}

pub fn add_to_linker(linker: &mut Linker<HostState>) -> Result<()> {
    use ValType::{F64, I32};
    let engine = linker.engine().clone();
    let ty = |p: Vec<ValType>, r: Vec<ValType>| FuncType::new(&engine, p, r);
    linker.func_new("omc_ipopt", "CreateIpoptProblem", ty(vec![I32; 14], vec![I32]), create)?;
    linker.func_new("omc_ipopt", "FreeIpoptProblem", ty(vec![I32], vec![]), |_, a, _| {
        let h = a[0].unwrap_i32();
        PROBLEMS.with(|p| {
            if let Some(slot) = p.borrow_mut().get_mut((h as usize).wrapping_sub(1)) {
                *slot = None;
            }
        });
        Ok(())
    })?;
    linker.func_new(
        "omc_ipopt",
        "AddIpoptStrOption",
        ty(vec![I32, I32, I32], vec![I32]),
        |mut c, a, out| {
            let mem = export(&mut c, "memory", Extern::into_memory)?;
            let (k, v) = (cstr(&mem, &c, a[1])?, cstr(&mem, &c, a[2])?);
            out[0] = Val::I32(with_problem(a[0], |c| {
                if k == "sb" {
                    c.banner = v != "yes";
                    return true;
                }
                c.problem.str_option(&k, &v)
            }) as i32);
            Ok(())
        },
    )?;
    linker.func_new(
        "omc_ipopt",
        "AddIpoptNumOption",
        ty(vec![I32, I32, F64], vec![I32]),
        |mut c, a, out| {
            let mem = export(&mut c, "memory", Extern::into_memory)?;
            let k = cstr(&mem, &c, a[1])?;
            let v = a[2].unwrap_f64();
            out[0] = Val::I32(with_problem(a[0], |c| c.problem.num_option(&k, v)) as i32);
            Ok(())
        },
    )?;
    linker.func_new(
        "omc_ipopt",
        "AddIpoptIntOption",
        ty(vec![I32, I32, I32], vec![I32]),
        |mut c, a, out| {
            let mem = export(&mut c, "memory", Extern::into_memory)?;
            let k = cstr(&mem, &c, a[1])?;
            let v = a[2].unwrap_i32();
            out[0] = Val::I32(with_problem(a[0], |c| c.problem.int_option(&k, v)) as i32);
            Ok(())
        },
    )?;
    linker.func_new("omc_ipopt", "IpoptSolve", ty(vec![I32; 8], vec![I32]), solve)?;
    Ok(())
}

fn export<T>(c: &mut Caller<'_, HostState>, name: &str, get: impl FnOnce(Extern) -> Option<T>) -> Result<T> {
    c.get_export(name)
        .and_then(get)
        .ok_or_else(|| wasmtime::Error::msg(format!("omc_ipopt: the runtime has no {name}")))
}

fn oob() -> wasmtime::Error {
    wasmtime::Error::msg("omc_ipopt: an array is out of the runtime's memory")
}

fn read_f64(mem: &[u8], at: u32, n: usize) -> Result<Vec<f64>> {
    if at == 0 {
        return Ok(vec![0.0; n]);
    }
    let at = at as usize;
    let bytes = mem.get(at..at + 8 * n).ok_or_else(oob)?;
    Ok(bytes
        .chunks_exact(8)
        .map(|b| f64::from_le_bytes(b.try_into().unwrap()))
        .collect())
}

fn read_i32(mem: &[u8], at: u32, n: usize) -> Result<Vec<i32>> {
    let at = at as usize;
    let bytes = mem.get(at..at + 4 * n).ok_or_else(oob)?;
    Ok(bytes
        .chunks_exact(4)
        .map(|b| i32::from_le_bytes(b.try_into().unwrap()))
        .collect())
}

fn write_f64(mem: &mut [u8], at: u32, v: &[f64]) -> Result<()> {
    if at == 0 {
        return Ok(());
    }
    let at = at as usize;
    let out = mem.get_mut(at..at + 8 * v.len()).ok_or_else(oob)?;
    for (o, x) in out.chunks_exact_mut(8).zip(v) {
        o.copy_from_slice(&x.to_le_bytes());
    }
    Ok(())
}

fn cstr(mem: &Memory, c: &Caller<'_, HostState>, at: Val) -> Result<String> {
    let d = mem.data(c);
    let at = at.unwrap_i32() as u32 as usize;
    let rest = d.get(at..).ok_or_else(oob)?;
    let len = rest.iter().position(|&b| b == 0).ok_or_else(oob)?;
    Ok(String::from_utf8_lossy(&rest[..len]).into_owned())
}

fn with_problem(h: Val, f: impl FnOnce(&mut Created) -> bool) -> bool {
    let h = h.unwrap_i32() as usize;
    PROBLEMS.with(|p| {
        p.borrow_mut()
            .get_mut(h.wrapping_sub(1))
            .and_then(Option::as_mut)
            .is_some_and(f)
    })
}

fn create(mut c: Caller<'_, HostState>, a: &[Val], out: &mut [Val]) -> Result<()> {
    let i = |k: usize| a[k].unwrap_i32();
    let (n, m) = (i(0).max(0) as usize, i(3).max(0) as usize);
    let mem = export(&mut c, "memory", Extern::into_memory)?;
    let d = mem.data(&c);
    let (mut x_l, mut x_u) = (read_f64(d, i(1) as u32, n)?, read_f64(d, i(2) as u32, n)?);
    let (mut g_l, mut g_u) = (read_f64(d, i(4) as u32, m)?, read_f64(d, i(5) as u32, m)?);
    let (nele_jac, nele_hess) = (i(6).max(0) as usize, i(7).max(0) as usize);
    let handle = match Problem::new(&mut x_l, &mut x_u, &mut g_l, &mut g_u, nele_jac, nele_hess) {
        Some(problem) => PROBLEMS.with(|p| {
            // `solve_with` writes the banner.
            problem.str_option("sb", "yes");
            let mut p = p.borrow_mut();
            let cb = [i(9), i(10), i(11), i(12), i(13)].map(|v| v as u32);
            p.push(Some(Created {
                problem,
                cb,
                banner: true,
            }));
            p.len() as i32
        }),
        None => 0,
    };
    out[0] = Val::I32(handle);
    Ok(())
}

fn solve(mut c: Caller<'_, HostState>, a: &[Val], out: &mut [Val]) -> Result<()> {
    let h = a[0].unwrap_i32() as usize;
    let Some(created) = PROBLEMS.with(|p| p.borrow_mut().get_mut(h.wrapping_sub(1)).and_then(Option::take)) else {
        out[0] = Val::I32(INTERNAL_ERROR);
        return Ok(());
    };
    let status = solve_with(&mut c, &created, a);
    PROBLEMS.with(|p| p.borrow_mut()[h - 1] = Some(created));
    out[0] = Val::I32(status?);
    Ok(())
}

/// Where the callbacks' arguments live in the runtime's memory, for one solve.
#[derive(Clone, Copy)]
struct Scratch {
    x: u32,
    grad: u32,
    g: u32,
    jac: u32,
    lambda: u32,
    hess: u32,
    obj: u32,
    jac_row: u32,
    jac_col: u32,
    hess_row: u32,
    hess_col: u32,
}

fn solve_with(c: &mut Caller<'_, HostState>, created: &Created, a: &[Val]) -> Result<i32> {
    let p = &created.problem;
    let (n, m, nj, nh) = (p.n, p.m, p.nele_jac, p.nele_hess);
    let arg = |k: usize| a[k].unwrap_i32() as u32;
    let (x_at, obj_at, mult_g_at, mult_l_at, mult_u_at, ud) = (arg(1), arg(3), arg(4), arg(5), arg(6), arg(7));
    let mem = export(c, "memory", Extern::into_memory)?;
    let table = export(c, "__indirect_function_table", Extern::into_table)?;
    let malloc = export(c, "malloc", Extern::into_func)?.typed::<u32, u32>(&*c)?;
    let free = export(c, "free", Extern::into_func)?.typed::<u32, ()>(&*c)?;
    let fflush = export(c, "fflush", Extern::into_func)?.typed::<u32, i32>(&*c)?;
    fflush.call(&mut *c, 0)?;
    if created.banner {
        openmodelica_wasi::wasi::stdout_write(IPOPT_BANNER.as_bytes());
    }

    let d = mem.data(&*c);
    let mut x = read_f64(d, x_at, n)?;
    let mut obj = read_f64(d, obj_at, 1)?[0];
    let mut mult_g = read_f64(d, mult_g_at, m)?;
    let mut mult_l = read_f64(d, mult_l_at, n)?;
    let mut mult_u = read_f64(d, mult_u_at, n)?;

    let doubles = 2 * n + 2 * m + nj + nh + 1;
    let bytes = 8 * doubles + 4 * (2 * nj + 2 * nh);
    let base = malloc.call(&mut *c, bytes as u32)?;
    if base == 0 {
        return Err(wasmtime::Error::msg("omc_ipopt: out of memory"));
    }
    let mut at = base;
    let mut take = |len: usize, size: u32| {
        let p = at;
        at += len as u32 * size;
        p
    };
    let s = Scratch {
        x: take(n, 8),
        grad: take(n, 8),
        g: take(m, 8),
        jac: take(nj, 8),
        lambda: take(m, 8),
        hess: take(nh, 8),
        obj: take(1, 8),
        jac_row: take(nj, 4),
        jac_col: take(nj, 4),
        hess_row: take(nh, 4),
        hess_col: take(nh, 4),
    };
    let (status, err) = {
        let mut ev = WasmEval {
            c: &mut *c,
            mem,
            table,
            fflush,
            cb: created.cb,
            ud,
            s,
            n,
            m,
            nj,
            nh,
            err: None,
        };
        let status = p.solve(&mut x, &mut obj, &mut mult_g, &mut mult_l, &mut mult_u, &mut ev);
        (status, ev.err)
    };
    free.call(&mut *c, base)?;
    if let Some(e) = err {
        return Err(e);
    }
    let d = mem.data_mut(&mut *c);
    write_f64(d, x_at, &x)?;
    write_f64(d, obj_at, &[obj])?;
    write_f64(d, mult_g_at, &mult_g)?;
    write_f64(d, mult_l_at, &mult_l)?;
    write_f64(d, mult_u_at, &mult_u)?;
    Ok(status)
}

struct WasmEval<'a, 'b> {
    c: &'a mut Caller<'b, HostState>,
    mem: Memory,
    table: Table,
    /// After each callback: Ipopt prints too, not through the runtime's `stdout`.
    fflush: TypedFunc<u32, i32>,
    cb: [u32; 5],
    ud: u32,
    s: Scratch,
    n: usize,
    m: usize,
    nj: usize,
    nh: usize,
    /// The first trap of a callback; every later callback fails at once.
    err: Option<wasmtime::Error>,
}

fn i(v: usize) -> Val {
    Val::I32(v as i32)
}

/// An address in the runtime's memory.
fn p(v: u32) -> Val {
    Val::I32(v as i32)
}

fn b(v: bool) -> Val {
    Val::I32(v as i32)
}

impl WasmEval<'_, '_> {
    fn put(&mut self, at: u32, v: &[f64]) -> bool {
        write_f64(self.mem.data_mut(&mut *self.c), at, v).is_ok()
    }

    fn get(&mut self, at: u32, out: &mut [f64]) -> bool {
        match read_f64(self.mem.data(&*self.c), at, out.len()) {
            Ok(v) => {
                out.copy_from_slice(&v);
                true
            }
            Err(_) => false,
        }
    }

    fn get_i32(&mut self, at: u32, out: &mut [i32]) -> bool {
        match read_i32(self.mem.data(&*self.c), at, out.len()) {
            Ok(v) => {
                out.copy_from_slice(&v);
                true
            }
            Err(_) => false,
        }
    }

    fn call(&mut self, which: usize, args: &[Val]) -> bool {
        if self.err.is_some() {
            return false;
        }
        let func = self
            .table
            .get(&mut *self.c, self.cb[which] as u64)
            .and_then(|r| r.as_func().flatten().cloned());
        let Some(func) = func else {
            self.err = Some(wasmtime::Error::msg(
                "omc_ipopt: a callback is not in the function table",
            ));
            return false;
        };
        let mut r = [Val::I32(0)];
        let called = func
            .call(&mut *self.c, args, &mut r)
            .and_then(|()| self.fflush.call(&mut *self.c, 0));
        match called {
            Ok(_) => r[0].unwrap_i32() != 0,
            Err(e) => {
                self.err = Some(e);
                false
            }
        }
    }

    /// `x` into the scratch, or 0 for none.
    fn x(&mut self, x: Option<&[f64]>) -> Option<u32> {
        match x {
            Some(x) => self.put(self.s.x, x).then_some(self.s.x),
            None => Some(0),
        }
    }
}

impl Eval for WasmEval<'_, '_> {
    fn f(&mut self, x: &[f64], new_x: bool, obj: &mut f64) -> bool {
        let s = self.s;
        self.put(s.x, x)
            && self.call(F, &[i(self.n), p(s.x), b(new_x), p(s.obj), p(self.ud)])
            && self.get(s.obj, std::slice::from_mut(obj))
    }

    fn grad_f(&mut self, x: &[f64], new_x: bool, grad: &mut [f64]) -> bool {
        let s = self.s;
        self.put(s.x, x)
            && self.call(GRAD_F, &[i(self.n), p(s.x), b(new_x), p(s.grad), p(self.ud)])
            && self.get(s.grad, grad)
    }

    fn g(&mut self, x: &[f64], new_x: bool, g: &mut [f64]) -> bool {
        let s = self.s;
        self.put(s.x, x)
            && self.call(G, &[i(self.n), p(s.x), b(new_x), i(self.m), p(s.g), p(self.ud)])
            && self.get(s.g, g)
    }

    fn jac_g(
        &mut self,
        x: Option<&[f64]>,
        new_x: bool,
        structure: Option<(&mut [i32], &mut [i32])>,
        values: Option<&mut [f64]>,
    ) -> bool {
        let s = self.s;
        let Some(x_at) = self.x(x) else { return false };
        let (row, col) = if structure.is_some() {
            (s.jac_row, s.jac_col)
        } else {
            (0, 0)
        };
        let v = if values.is_some() { s.jac } else { 0 };
        let args = [
            i(self.n),
            p(x_at),
            b(new_x),
            i(self.m),
            i(self.nj),
            p(row),
            p(col),
            p(v),
            p(self.ud),
        ];
        self.call(JAC_G, &args)
            && structure.is_none_or(|(r, c)| self.get_i32(s.jac_row, r) && self.get_i32(s.jac_col, c))
            && values.is_none_or(|v| self.get(s.jac, v))
    }

    fn h(
        &mut self,
        x: Option<&[f64]>,
        new_x: bool,
        obj_factor: f64,
        lambda: Option<&[f64]>,
        new_lambda: bool,
        structure: Option<(&mut [i32], &mut [i32])>,
        values: Option<&mut [f64]>,
    ) -> bool {
        let s = self.s;
        let Some(x_at) = self.x(x) else { return false };
        let lambda_at = match lambda {
            Some(l) if !self.put(s.lambda, l) => return false,
            Some(_) => s.lambda,
            None => 0,
        };
        let (row, col) = if structure.is_some() {
            (s.hess_row, s.hess_col)
        } else {
            (0, 0)
        };
        let v = if values.is_some() { s.hess } else { 0 };
        let args = [
            i(self.n),
            p(x_at),
            b(new_x),
            Val::F64(obj_factor.to_bits()),
            i(self.m),
            p(lambda_at),
            b(new_lambda),
            i(self.nh),
            p(row),
            p(col),
            p(v),
            p(self.ud),
        ];
        self.call(H, &args)
            && structure.is_none_or(|(r, c)| self.get_i32(s.hess_row, r) && self.get_i32(s.hess_col, c))
            && values.is_none_or(|v| self.get(s.hess, v))
    }
}
