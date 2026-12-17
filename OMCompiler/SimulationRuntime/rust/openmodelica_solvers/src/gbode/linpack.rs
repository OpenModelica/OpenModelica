//! LINPACK's dense LU factor/solve (`dgefa`/`dgesl`) and the BLAS-1 kernels they
//! call, from `dlinpk.c` of Cdaskr.
//!
//! Matrices are column-major with leading dimension `lda`; a 1-based element
//! `(i, j)` lives at the 0-based offset `(i - 1) + (j - 1) * lda`.

#![allow(clippy::needless_range_loop, clippy::manual_swap, clippy::assign_op_pattern)]

/// `idamax`: index (1-based) of the element of largest absolute value.
fn idamax(n: i32, dx: &[f64], incx: i32) -> i32 {
    if n < 1 {
        return 0;
    }
    if n == 1 {
        return 1;
    }
    if incx == 1 {
        let mut ret = 1;
        let mut dmax = dx[0].abs();
        for i in 2..=n {
            let v = dx[(i - 1) as usize].abs();
            if v > dmax {
                ret = i;
                dmax = v;
            }
        }
        return ret;
    }
    // increment not equal to 1
    let mut ret = 1;
    let mut ix = 1i32;
    let mut dmax = dx[(ix - 1) as usize].abs();
    ix += incx;
    for i in 2..=n {
        let v = dx[(ix - 1) as usize].abs();
        if v > dmax {
            ret = i;
            dmax = v;
        }
        ix += incx;
    }
    ret
}

/// `ddot`: dot product of two strided vectors (LINPACK unrolled-by-5 order).
fn ddot(n: i32, dx: &[f64], incx: i32, dy: &[f64], incy: i32) -> f64 {
    let mut dtemp = 0.0f64;
    if n <= 0 {
        return 0.0;
    }
    if incx == 1 && incy == 1 {
        let m = n % 5;
        if m != 0 {
            for i in 1..=m {
                let z = (i - 1) as usize;
                dtemp += dx[z] * dy[z];
            }
            if n < 5 {
                return dtemp;
            }
        }
        let mut i = m + 1;
        while i <= n {
            let z = (i - 1) as usize;
            dtemp = dtemp
                + dx[z] * dy[z]
                + dx[z + 1] * dy[z + 1]
                + dx[z + 2] * dy[z + 2]
                + dx[z + 3] * dy[z + 3]
                + dx[z + 4] * dy[z + 4];
            i += 5;
        }
        return dtemp;
    }
    // unequal or non-unit increments
    let mut ix = 1i32;
    let mut iy = 1i32;
    if incx < 0 {
        ix = (-n + 1) * incx + 1;
    }
    if incy < 0 {
        iy = (-n + 1) * incy + 1;
    }
    for _ in 0..n {
        dtemp += dx[(ix - 1) as usize] * dy[(iy - 1) as usize];
        ix += incx;
        iy += incy;
    }
    dtemp
}

/// `dscal`: scale a strided vector in place (`dx := da * dx`).
fn dscal(n: i32, da: f64, dx: &mut [f64], incx: i32) {
    if n <= 0 {
        return;
    }
    if incx == 1 {
        let m = n % 5;
        if m != 0 {
            for i in 1..=m {
                let z = (i - 1) as usize;
                dx[z] = da * dx[z];
            }
            if n < 5 {
                return;
            }
        }
        let mut i = m + 1;
        while i <= n {
            let z = (i - 1) as usize;
            dx[z] = da * dx[z];
            dx[z + 1] = da * dx[z + 1];
            dx[z + 2] = da * dx[z + 2];
            dx[z + 3] = da * dx[z + 3];
            dx[z + 4] = da * dx[z + 4];
            i += 5;
        }
        return;
    }
    // increment not equal to 1
    let nincx = n * incx;
    let mut i = 1i32;
    loop {
        let cont = if incx < 0 { i >= nincx } else { i <= nincx };
        if !cont {
            break;
        }
        let z = (i - 1) as usize;
        dx[z] = da * dx[z];
        i += incx;
    }
}

/// `daxpy`: `dy := dy + da * dx`, LINPACK unrolled by 4.
fn daxpy(n: i32, da: f64, dx: &[f64], incx: i32, dy: &mut [f64], incy: i32) {
    if n <= 0 {
        return;
    }
    if da == 0.0 {
        return;
    }
    if incx == 1 && incy == 1 {
        let m = n % 4;
        if m != 0 {
            for i in 1..=m {
                let z = (i - 1) as usize;
                dy[z] += da * dx[z];
            }
            if n < 4 {
                return;
            }
        }
        let mut i = m + 1;
        while i <= n {
            let z = (i - 1) as usize;
            dy[z] += da * dx[z];
            dy[z + 1] += da * dx[z + 1];
            dy[z + 2] += da * dx[z + 2];
            dy[z + 3] += da * dx[z + 3];
            i += 4;
        }
        return;
    }
    let mut ix = 1i32;
    let mut iy = 1i32;
    if incx < 0 {
        ix = (-n + 1) * incx + 1;
    }
    if incy < 0 {
        iy = (-n + 1) * incy + 1;
    }
    for _ in 0..n {
        dy[(iy - 1) as usize] += da * dx[(ix - 1) as usize];
        ix += incx;
        iy += incy;
    }
}

/// `dgefa`: Gaussian elimination with partial pivoting on a dense matrix.
///
/// `a` is `lda * n` column-major; on return it holds the LU factors, `ipvt`
/// the (1-based) pivot indices, and `info` is 0 or the index of a zero pivot.
pub(super) fn dgefa(a: &mut [f64], lda: i32, n: i32, ipvt: &mut [i32], info: &mut i32) {
    let idx = |i: i32, j: i32| ((i - 1) + (j - 1) * lda) as usize;
    *info = 0;
    let nm1 = n - 1;
    if nm1 >= 1 {
        for k in 1..=nm1 {
            let kp1 = k + 1;

            // pivot index within column k
            let l = idamax(n - k + 1, &a[idx(k, k)..], 1) + k - 1;
            ipvt[(k - 1) as usize] = l;

            if a[idx(l, k)] == 0.0 {
                *info = k;
                continue;
            }

            if l != k {
                a.swap(idx(l, k), idx(k, k));
            }

            // compute multipliers
            let t = -1.0 / a[idx(k, k)];
            dscal(n - k, t, &mut a[idx(k + 1, k)..], 1);

            // row elimination with column indexing
            for j in kp1..=n {
                let tj = a[idx(l, j)];
                if l != k {
                    a[idx(l, j)] = a[idx(k, j)];
                    a[idx(k, j)] = tj;
                }
                // daxpy(n-k, tj, col k, col j) — same array, disjoint columns; its
                // `da == 0` early-out keeps a banded matrix O(n·b²), not O(n³).
                if tj != 0.0 {
                    let xoff = idx(k + 1, k);
                    let yoff = idx(k + 1, j);
                    for ii in 0..(n - k) as usize {
                        a[yoff + ii] += tj * a[xoff + ii];
                    }
                }
            }
        }
    }
    ipvt[(n - 1) as usize] = n;
    if a[idx(n, n)] == 0.0 {
        *info = n;
    }
}

/// `dgesl`: solve `a*x = b` (`job == 0`) or `trans(a)*x = b` (`job != 0`)
/// using the factors from [`dgefa`]. `b` holds the right-hand side on entry and
/// the solution on return.
pub(super) fn dgesl(a: &[f64], lda: i32, n: i32, ipvt: &[i32], b: &mut [f64], job: i32) {
    let idx = |i: i32, j: i32| ((i - 1) + (j - 1) * lda) as usize;
    let nm1 = n - 1;
    if job == 0 {
        // solve l*y = b
        if nm1 >= 1 {
            for k in 1..=nm1 {
                let l = ipvt[(k - 1) as usize];
                let t = b[(l - 1) as usize];
                if l != k {
                    b[(l - 1) as usize] = b[(k - 1) as usize];
                    b[(k - 1) as usize] = t;
                }
                daxpy(n - k, t, &a[idx(k + 1, k)..], 1, &mut b[k as usize..], 1);
            }
        }
        // solve u*x = y
        for kb in 1..=n {
            let k = n + 1 - kb;
            b[(k - 1) as usize] /= a[idx(k, k)];
            let t = -b[(k - 1) as usize];
            daxpy(k - 1, t, &a[((k - 1) * lda) as usize..], 1, &mut b[..], 1);
        }
    } else {
        // solve trans(u)*y = b
        for k in 1..=n {
            let t = ddot(k - 1, &a[((k - 1) * lda) as usize..], 1, &b[..], 1);
            b[(k - 1) as usize] = (b[(k - 1) as usize] - t) / a[idx(k, k)];
        }
        // solve trans(l)*x = y
        if nm1 >= 1 {
            for kb in 1..=nm1 {
                let k = n - kb;
                b[(k - 1) as usize] += ddot(n - k, &a[idx(k + 1, k)..], 1, &b[k as usize..], 1);
                let l = ipvt[(k - 1) as usize];
                if l != k {
                    let t = b[(l - 1) as usize];
                    b[(l - 1) as usize] = b[(k - 1) as usize];
                    b[(k - 1) as usize] = t;
                }
            }
        }
    }
}
