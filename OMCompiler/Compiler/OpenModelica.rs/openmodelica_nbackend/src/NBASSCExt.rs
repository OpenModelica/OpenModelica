// Manually written file.
//
// The `external "C"` bodies declared in
// `OMCompiler/Compiler/NBackEnd/Util/NBASSC.mo`. They are wired in via
// `external_c_calls::external_c_impl_path` (`ASSC_setMatrix` →
// `crate::NBASSCExt::ASSC_setMatrix`, etc.), so the generated `NBASSC.rs`
// calls into this hand-written module rather than emitting `todo!()`.

use metamodelica::{Array, List, Result};

/// Operation recorded during Bareiss elimination.
enum AsscOp {
    // mode 0: pivot-update (normal Bareiss step)
    PivotUpdate {
        pivot_index: i32,
        pivot_value: i32,
        update_index: i32,
        update_value: i32,
    },
    // mode 1: row swap
    SwapRows {
        index1: i32,
        index2: i32,
    },
    // mode 2: GCD reduction
    Gcd {
        index: i32,
        gcd_value: i32,
    },
}

/// Sparse matrix store: CSR triplets plus sorted per-row `(index, value)` pairs,
/// row permutation, and Bareiss operation log.
#[derive(Default)]
struct AsscMatrix {
    nv: i32,
    ne: i32,
    col_ptrs: Vec<i32>,
    col_ids: Vec<i32>,
    col_val: Vec<i32>,
    rows: Vec<Vec<(i32, i32)>>,
    /// mapping[i] gives the physical row index for logical row i (updated by Bareiss swaps).
    mapping: Vec<usize>,
    /// Operations recorded by the last `ASSC_bareiss()` call.
    operations: Vec<AsscOp>,
}

thread_local! {
    static ASSC_MATRIX: std::cell::RefCell<Option<AsscMatrix>> =
        const { std::cell::RefCell::new(None) };
}

/// `ASSC_setMatrix(nv, ne, nz, adj, val)`: store the adjacency/value matrix in
/// CSR form. `adj` holds 1-based column indices; we store them 0-based, mirroring
/// the C implementation.
pub fn ASSC_setMatrix(nv: i32, ne: i32, nz: i32, adj: Array<List<i32>>, val: Array<List<i32>>) {
    let mut m = AsscMatrix {
        nv,
        ne,
        col_ptrs: Vec::with_capacity(ne as usize + 1),
        col_ids: Vec::with_capacity(nz as usize),
        col_val: Vec::with_capacity(nz as usize),
        rows: Vec::with_capacity(ne as usize),
        mapping: (0..ne as usize).collect(),
        operations: Vec::new(),
    };
    m.col_ptrs.push(0);
    let adj = adj.borrow();
    let val = val.borrow();
    for i in 0..ne as usize {
        let mut row = Vec::new();
        for (a, v) in (&*adj[i]).into_iter().zip(&*val[i]) {
            m.col_ids.push(*a - 1);
            m.col_val.push(*v);
            row.push((*a - 1, *v));
        }
        m.col_ptrs.push(m.col_ids.len() as i32);
        m.rows.push(row);
    }
    ASSC_MATRIX.with(|s| *s.borrow_mut() = Some(m));
}

/// `ASSC_getMatrix(adj, val)`: fill pre-allocated adj/val arrays from the stored
/// rows, respecting the row permutation established by the last Bareiss call.
pub fn ASSC_getMatrix(adj: Array<List<i32>>, val: Array<List<i32>>) {
    ASSC_MATRIX.with(|s| {
        let borrow = s.borrow();
        let Some(m) = borrow.as_ref() else { return };
        let ne = adj.borrow().len();
        for i in 0..ne {
            let row_idx = m.mapping[i];
            if !m.rows[row_idx].is_empty() {
                // Build immutable cons lists in forward order by folding in reverse.
                let adj_list = m.rows[row_idx]
                    .iter()
                    .rev()
                    .fold(metamodelica::nil(), |tail, &(idx, _)| metamodelica::cons(idx, tail));
                let val_list = m.rows[row_idx]
                    .iter()
                    .rev()
                    .fold(metamodelica::nil(), |tail, &(_, v)| metamodelica::cons(v, tail));
                adj.borrow_mut()[i] = adj_list;
                val.borrow_mut()[i] = val_list;
            }
        }
    });
}

/// `ASSC_freeMatrix()`: drop the stored matrix.
pub fn ASSC_freeMatrix() {
    ASSC_MATRIX.with(|s| *s.borrow_mut() = None);
}

/// `ASSC_printMatrix()`: print the stored matrix to stdout in CSR and element-list formats.
pub fn ASSC_printMatrix() {
    ASSC_MATRIX.with(|s| {
        let borrow = s.borrow();
        let Some(m) = borrow.as_ref() else { return };
        use std::fmt::Write;
        let mut out = String::from("Sparse Matrix:\n================\n");
        for i in 0..m.ne as usize {
            let _ = write!(out, "{i}: ");
            for j in m.col_ptrs[i]..m.col_ptrs[i + 1] {
                let _ = write!(out, "({},{})", m.col_ids[j as usize], m.col_val[j as usize]);
            }
            out.push('\n');
        }
        for row in &m.rows {
            for (index, value) in row {
                let _ = write!(out, "({index}: {value}) ");
            }
            out.push('\n');
        }
        metamodelica::host_print(&out);
    });
}

/// `ASSC_bareiss()`: run Bareiss elimination on the stored matrix, updating the row
/// permutation and recording all operations for later retrieval. Fails on an
/// integer overflow.
pub fn ASSC_bareiss() -> Result<()> {
    ASSC_MATRIX.with(|s| {
        let mut borrow = s.borrow_mut();
        let Some(m) = borrow.as_mut() else { return Ok(()) };
        bareiss_impl(m)?;
        Ok(())
    })
}

/// `ASSC_getNumberOfOperations(nop)`: return the number of recorded operations and
/// write it into `nop[0]` (the single-element output array).
pub fn ASSC_getNumberOfOperations(nop: Array<i32>) -> i32 {
    ASSC_MATRIX.with(|s| {
        let borrow = s.borrow();
        let num = borrow.as_ref().map_or(0, |m| m.operations.len() as i32);
        nop.borrow_mut()[0] = num;
        num
    })
}

/// `ASSC_getOperations(op_modes, op_val1..4)`: fill five pre-allocated arrays with
/// the operation log from the last `ASSC_bareiss()` call. Fails without an
/// operation log or when the array sizes do not match.
pub fn ASSC_getOperations(
    op_modes: Array<i32>,
    op_val1: Array<i32>,
    op_val2: Array<i32>,
    op_val3: Array<i32>,
    op_val4: Array<i32>,
) -> Result<()> {
    ASSC_MATRIX.with(|s| {
        let borrow = s.borrow();
        let Some(m) = borrow.as_ref() else {
            return Err("ASSCEXT.getOperations failed because ops == NULL");
        };
        let ops = &m.operations;
        let expected = ops.len();
        let len_modes = op_modes.borrow().len();
        let len1 = op_val1.borrow().len();
        let len2 = op_val2.borrow().len();
        let len3 = op_val3.borrow().len();
        let len4 = op_val4.borrow().len();
        if expected != len_modes {
            return Err("BackendDAEEXT.getAssignment failed because op_modes length={len_modes}!={expected}=op length");
        }
        if expected != len1 {
            return Err("BackendDAEEXT.getAssignment failed because op_val1 length={len1}!={expected}=op length");
        }
        if expected != len2 {
            return Err("BackendDAEEXT.getAssignment failed because op_val2 length={len2}!={expected}=op length");
        }
        if expected != len3 {
            return Err("BackendDAEEXT.getAssignment failed because op_val3 length={len3}!={expected}=op length");
        }
        if expected != len4 {
            return Err("BackendDAEEXT.getAssignment failed because op_val4 length={len4}!={expected}=op length");
        }
        let mut modes = op_modes.borrow_mut();
        let mut v1 = op_val1.borrow_mut();
        let mut v2 = op_val2.borrow_mut();
        let mut v3 = op_val3.borrow_mut();
        let mut v4 = op_val4.borrow_mut();
        for (i, op) in ops.iter().enumerate() {
            match op {
                AsscOp::PivotUpdate {
                    pivot_index,
                    pivot_value,
                    update_index,
                    update_value,
                } => {
                    modes[i] = 0;
                    v1[i] = *pivot_index;
                    v2[i] = *pivot_value;
                    v3[i] = *update_index;
                    v4[i] = *update_value;
                }
                AsscOp::SwapRows { index1, index2 } => {
                    modes[i] = 1;
                    v1[i] = *index1;
                    v2[i] = *index2;
                }
                AsscOp::Gcd { index, gcd_value } => {
                    modes[i] = 2;
                    v1[i] = *index;
                    v2[i] = *gcd_value;
                }
            }
        }
        Ok(())
    })
}

/// GCD of two integers (Euclidean algorithm). Signed: the result keeps the sign
/// the truncating remainders leave, so a row can be divided by a negative GCD.
fn gcd(mut a: i32, mut b: i32) -> i32 {
    while b != 0 {
        let t = b;
        b = a.wrapping_rem(b);
        a = t;
    }
    a
}

/// Fraction-free Bareiss elimination.
///
/// Operates on `m.rows` (sorted sparse rows), updating `m.mapping` to track row
/// swaps and appending to `m.operations`. The algorithm is an integer-preserving
/// Gaussian elimination (Bareiss): no divisions occur until the optional GCD
/// reduction step, so all intermediate values remain exact integers.
fn bareiss_impl(m: &mut AsscMatrix) -> std::result::Result<(), &'static str> {
    let ne = m.ne as usize;
    if ne == 0 || m.nv == 0 {
        return Ok(());
    }
    // Re-initialize mapping (Bareiss resets it on each call).
    for i in 0..ne {
        m.mapping[i] = i;
    }
    // Singular check: if any row is empty the matrix is immediately singular.
    for row in 0..ne {
        if m.rows[m.mapping[row]].is_empty() {
            return Ok(());
        }
    }
    m.operations.clear();
    let mut shift = 0i32;

    for k in 0..ne - 1 {
        if first_index(m, k) != k as i32 + shift {
            // No element at the expected pivot position: the row with the smallest
            // first column becomes the pivot row, an empty column shifts the pivots.
            let mut index_new = i32::MAX;
            let mut pivot_ind = k;
            for k_new in k..ne {
                let first_idx = first_index(m, k_new);
                if first_idx < index_new {
                    index_new = first_idx;
                    pivot_ind = k_new;
                }
            }
            if index_new == i32::MAX {
                // only zero rows left
                break;
            }
            shift = index_new - k as i32;
            if pivot_ind != k {
                m.mapping.swap(k, pivot_ind);
                m.operations.push(AsscOp::SwapRows {
                    index1: k as i32,
                    index2: pivot_ind as i32,
                });
            }
        }

        let pivot_val = m.rows[m.mapping[k]][0].1;

        for i in k + 1..ne {
            if first_index(m, i) != k as i32 + shift {
                continue;
            }
            // Pop the m_{i,k} element from the front of the update row.
            let m_ik = m.rows[m.mapping[i]].remove(0);
            m.operations.push(AsscOp::PivotUpdate {
                pivot_index: k as i32,
                pivot_value: pivot_val,
                update_index: i as i32,
                update_value: m_ik.1,
            });
            // Sparse Bareiss merge-update.
            let pivot_phys = m.mapping[k];
            let update_phys = m.mapping[i];
            bareiss_merge(&mut m.rows, pivot_phys, update_phys, pivot_val, m_ik.1)?;
            // GCD reduction: when every element of the updated row has |v| >= 1000,
            // divide the whole row by the GCD to keep values bounded.
            let row = &m.rows[m.mapping[i]];
            if !row.is_empty() && row.iter().all(|&(_, v)| v.abs() >= 1000) {
                let gcd_val = row.iter().fold(row[0].1, |acc, &(_, v)| gcd(acc, v));
                if gcd_val != 0 {
                    m.operations.push(AsscOp::Gcd {
                        index: i as i32,
                        gcd_value: gcd_val,
                    });
                    for elem in m.rows[m.mapping[i]].iter_mut() {
                        elem.1 /= gcd_val;
                    }
                }
            }
        }
    }
    Ok(())
}

/// Column of the first element of logical row `k`, `i32::MAX` for an empty row.
fn first_index(m: &AsscMatrix, k: usize) -> i32 {
    m.rows[m.mapping[k]].first().map_or(i32::MAX, |e| e.0)
}

/// Values stay below 2^30: MetaModelica Integers of the 32-bit omc (wasm-jit) are
/// 31 bits when boxed in lists.
const VALUE_LIMIT: i64 = 1 << 30;

fn checked_value(v: i64) -> std::result::Result<i32, &'static str> {
    if v.abs() < VALUE_LIMIT {
        Ok(v as i32)
    } else {
        Err("ASSC_bareiss failed because of an integer overflow")
    }
}

/// Sparse Bareiss merge: update `rows[update_phys]` in-place using
/// `rows[pivot_phys]` (from element 1 onward, skipping the pivot at [0]).
///
/// For each column j present in either row:
/// - j in both:      new = update[j]*pivot_val - m_ik*pivot[j]
/// - j only update:  new = update[j]*pivot_val
/// - j only pivot:   new = -(m_ik * pivot[j])  (insert)
/// Zero results are dropped (integer sparsification).
///
/// The three-case sorted merge of two sparse rows.
fn bareiss_merge(
    rows: &mut Vec<Vec<(i32, i32)>>,
    pivot_phys: usize,
    update_phys: usize,
    pivot_val: i32,
    m_ik_val: i32,
) -> std::result::Result<(), &'static str> {
    let n_sentinel = i32::MAX;
    // Clone the pivot tail to avoid aliasing with the mutable update row.
    let pivot_tail: Vec<(i32, i32)> = rows[pivot_phys][1..].to_vec();
    // Take ownership of update row; slot is temporarily empty.
    let update_row = std::mem::take(&mut rows[update_phys]);

    let mut result: Vec<(i32, i32)> = Vec::new();
    let mut pi = 0usize;
    let mut ui = 0usize;

    loop {
        let (pe_idx, pe_val) = pivot_tail.get(pi).copied().unwrap_or((n_sentinel, 0));
        let (ue_idx, ue_val) = update_row.get(ui).copied().unwrap_or((n_sentinel, 0));

        if pe_idx == n_sentinel && ue_idx == n_sentinel {
            // Case 0: both exhausted — merge done.
            break;
        } else if pe_idx == ue_idx {
            // Case 1: same column index — Bareiss formula.
            let nv = checked_value(ue_val as i64 * pivot_val as i64 - m_ik_val as i64 * pe_val as i64)?;
            if nv != 0 {
                result.push((pe_idx, nv));
            }
            pi += 1;
            ui += 1;
        } else if pe_idx > ue_idx {
            // Case 2: update column smaller — scale by pivot.
            let nv = checked_value(ue_val as i64 * pivot_val as i64)?;
            if nv != 0 {
                result.push((ue_idx, nv));
            }
            ui += 1;
        } else {
            // Case 3: pivot column smaller — insert negated m_ik contribution.
            let nv = checked_value(-(m_ik_val as i64) * pe_val as i64)?;
            if nv != 0 {
                result.push((pe_idx, nv));
            }
            pi += 1;
        }
    }

    rows[update_phys] = result;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{AsscMatrix, bareiss_impl};

    fn rows_from_dense(dense: &[i32], nv: usize, ne: usize) -> Vec<Vec<(i32, i32)>> {
        (0..ne)
            .map(|i| {
                (0..nv)
                    .filter(|&j| dense[i * nv + j] != 0)
                    .map(|j| (j as i32, dense[i * nv + j]))
                    .collect()
            })
            .collect()
    }

    /// Eliminates `start` and compares physical row `mapping[i]` with row `i` of `reference`.
    fn check(nv: usize, ne: usize, start: &[i32], reference: &[i32], mapping: &[usize]) {
        let mut m = AsscMatrix {
            nv: nv as i32,
            ne: ne as i32,
            rows: rows_from_dense(start, nv, ne),
            mapping: (0..ne).collect(),
            ..Default::default()
        };
        bareiss_impl(&mut m).unwrap();
        for (i, expected) in rows_from_dense(reference, nv, ne).iter().enumerate() {
            assert_eq!(&m.rows[mapping[i]], expected, "row {i}");
        }
    }

    #[test]
    #[rustfmt::skip]
    fn t01_test_3x3() {
        check(
            3,
            3,
            &[
            1, 0, 1,
            2, 1, 0,
            0, 1, 1,
            ],
            &[
             1,  0,  1,
             0,  1, -2,
             0,  0,  3,
            ],
            &[0, 1, 2],
        );
    }

    #[test]
    #[rustfmt::skip]
    fn t02_singular_4x4() {
        check(
            4,
            4,
            &[
            1, 0, 0, 1,
            1, 1, 0, 0,
            0, 1, 1, 0,
            0, 0, 1, 1,
            ],
            &[
             1,  0,  0,  1,
             0,  1,  0, -1,
             0,  0,  1,  1,
             0,  0,  0,  0,
            ],
            &[0, 1, 2, 3],
        );
    }

    #[test]
    #[rustfmt::skip]
    fn t03_test_4x4() {
        check(
            4,
            4,
            &[
             0, -1, -1,  0,
             1,  1,  0,  0,
             0,  2,  0,  2,
             0,  0,  1,  1,
            ],
            &[
             1,  1,  0,  0,
             0, -1, -1,  0,
             0,  0,  2, -2,
             0,  0,  0,  4,
            ],
            &[1, 0, 2, 3],
        );
    }

    #[test]
    #[rustfmt::skip]
    fn t04_test_10x10() {
        check(
            10,
            10,
            &[
            3, 0, 0, 0, 0, 0, 0, 0, 7, 0,
            0, 5, 0, 0, 0, 0, 0, 9, 0, 0,
            0, 0, 4, 0, 0, 0, 6, 0, 0, 0,
            0, 0, 0, 8, 0, 1, 0, 0, 0, 0,
            2, 0, 0, 0, 5, 0, 0, 0, 0, 0,
            0, 0, 3, 0, 0, 0, 0, 0, 0, 2,
            0, 7, 0, 0, 0, 9, 0, 0, 0, 0,
            0, 0, 0, 0, 4, 0, 0, 1, 0, 0,
            0, 0, 0, 5, 0, 0, 0, 0, 0, 8,
            0, 0, 0, 0, 0, 0, 3, 0, 6, 0,
            ],
            &[
              3,   0,   0,   0,   0,   0,   0,   0,   7,   0,
              0,   5,   0,   0,   0,   0,   0,   9,   0,   0,
              0,   0,   4,   0,   0,   0,   6,   0,   0,   0,
              0,   0,   0,   8,   0,   1,   0,   0,   0,   0,
              0,   0,   0,   0,  15,   0,   0,   0, -14,   0,
              0,   0,   0,   0,   0,  45,   0, -63,   0,   0,
              0,   0,   0,   0,   0,   0, -18,   0,   0,   8,
              0,   0,   0,   0,   0,   0,   0,  15,  56,   0,
              0,   0,   0,   0,   0,   0,   0,   0,  49, 120,
              0,   0,   0,   0,   0,   0,   0,   0,   0,   1,
            ],
            &[0, 1, 2, 3, 4, 6, 5, 7, 8, 9],
        );
    }

    #[test]
    #[rustfmt::skip]
    fn t05_singular_10x10() {
        check(
            10,
            10,
            &[
            1, 1, 0, 0, 0, 0, 0, 0, 0, 0,
            0, 1, 1, 0, 0, 0, 0, 0, 0, 0,
            0, 0, 1, 1, 0, 0, 0, 0, 0, 0,
            0, 0, 0, 1, 1, 0, 0, 0, 0, 0,
            0, 0, 0, 0, 1, 1, 0, 0, 0, 0,
            0, 0, 0, 0, 0, 1, 1, 0, 0, 0,
            0, 0, 0, 0, 0, 0, 1, 1, 0, 0,
            0, 0, 0, 0, 0, 0, 0, 1, 1, 0,
            0, 0, 0, 0, 0, 0, 0, 0, 1, 1,
            1, 0, 0, 0, 0, 0, 0, 0, 0, 1,
            ],
            &[
            1, 1, 0, 0, 0, 0, 0, 0, 0, 0,
            0, 1, 1, 0, 0, 0, 0, 0, 0, 0,
            0, 0, 1, 1, 0, 0, 0, 0, 0, 0,
            0, 0, 0, 1, 1, 0, 0, 0, 0, 0,
            0, 0, 0, 0, 1, 1, 0, 0, 0, 0,
            0, 0, 0, 0, 0, 1, 1, 0, 0, 0,
            0, 0, 0, 0, 0, 0, 1, 1, 0, 0,
            0, 0, 0, 0, 0, 0, 0, 1, 1, 0,
            0, 0, 0, 0, 0, 0, 0, 0, 1, 1,
            0, 0, 0, 0, 0, 0, 0, 0, 0, 0,
            ],
            &[0, 1, 2, 3, 4, 5, 6, 7, 8, 9],
        );
    }

    #[test]
    #[rustfmt::skip]
    fn t06_overflow_10x10() {
        // exact values reach 1.7e12; the old i32 code returned wrapped values
        let start: [i32; 100] = [
             0,  4,  0,  0,  7,  0,  0,  0,  2,  0,
             9,  0,  5,  0,  0,  0,  8,  0,  0,  6,
             0,  0,  0,  3,  0,  4,  0, 10,  0,  0,
             1,  0,  7,  0,  0,  0,  0,  0,  9,  0,
             0,  6,  0,  0,  2,  0, 10,  0,  0,  5,
             8,  0,  0,  0,  0,  9,  0,  0,  3,  0,
             0,  0,  4,  0,  6,  0,  0,  1,  0,  0,
             3,  0,  0,  8,  0,  0,  0,  0,  7,  0,
             0, 10,  0,  0,  0,  2,  0,  5,  0,  0,
             7,  0,  0,  6,  0,  0,  0,  0,  0,  4,
        ];
        let mut m = AsscMatrix {
            nv: 10,
            ne: 10,
            rows: rows_from_dense(&start, 10, 10),
            mapping: (0..10).collect(),
            ..Default::default()
        };
        assert!(bareiss_impl(&mut m).is_err());
    }

    #[test]
    #[rustfmt::skip]
    fn t07_test_4x4() {
        check(
            4,
            4,
            &[
             1,  2,  1, -2,
             2,  3,  0,  1,
             3,  1,  5,  0,
             0,  4,  3,  1,
            ],
            &[
              1,   2,   1,  -2,
              0,  -1,  -2,   5,
              0,   0, -12,  19,
              0,   0,   0, 157,
            ],
            &[0, 1, 2, 3],
        );
    }

    #[test]
    #[rustfmt::skip]
    fn t08_initial_singular_4x4() {
        check(
            4,
            4,
            &[
             1,  2,  1, -2,
             0,  0,  0,  0,
             3,  1,  5,  0,
             0,  4,  3,  1,
            ],
            &[
             1,  2,  1, -2,
             0,  0,  0,  0,
             3,  1,  5,  0,
             0,  4,  3,  1,
            ],
            &[0, 1, 2, 3],
        );
    }

    #[test]
    #[rustfmt::skip]
    fn t09_singular_5x5() {
        check(
            5,
            5,
            &[
            1, 1, 0, 0, 0,
            2, 2, 1, 0, 0,
            0, 0, 1, 1, 0,
            0, 0, 2, 2, 1,
            0, 0, 0, 0, 1,
            ],
            &[
            1, 1, 0, 0, 0,
            0, 0, 1, 0, 0,
            0, 0, 0, 1, 0,
            0, 0, 0, 0, 1,
            0, 0, 0, 0, 0,
            ],
            &[0, 1, 2, 3, 4],
        );
    }

    #[test]
    #[rustfmt::skip]
    fn t10_test_5x5() {
        check(
            5,
            5,
            &[
            1, 2, 0, 0, 0,
            3, 0, 1, 0, 0,
            0, 1, 0, 0, 4,
            0, 0, 2, 2, 0,
            0, 0, 0, 5, 1,
            ],
            &[
               1,    2,    0,    0,    0,
               0,   -6,    1,    0,    0,
               0,    0,   -1,    0,  -24,
               0,    0,    0,   -2,   48,
               0,    0,    0,    0, -242,
            ],
            &[0, 1, 2, 3, 4],
        );
    }

    #[test]
    #[rustfmt::skip]
    fn t11_test_6x6() {
        check(
            6,
            6,
            &[
            2, 0, 3, 0, 0, 0,
            0, 1, 0, 2, 0, 0,
            0, 0, 4, 0, 1, 0,
            0, 0, 0, 3, 0, 2,
            1, 0, 0, 0, 2, 0,
            0, 2, 0, 0, 0, 3,
            ],
            &[
             2,  0,  3,  0,  0,  0,
             0,  1,  0,  2,  0,  0,
             0,  0,  4,  0,  1,  0,
             0,  0,  0,  3,  0,  2,
             0,  0,  0,  0, 19,  0,
             0,  0,  0,  0,  0, 17,
            ],
            &[0, 1, 2, 3, 4, 5],
        );
    }

    #[test]
    #[rustfmt::skip]
    fn t12_test_7x7() {
        check(
            7,
            7,
            &[
            2, 0, 3, 0, 0, 0, 0,
            0, 1, 0, 2, 0, 0, 0,
            0, 0, 4, 0, 0, 0, 1,
            0, 0, 0, 3, 0, 5, 0,
            1, 0, 0, 0, 2, 0, 0,
            0, 2, 0, 0, 0, 3, 0,
            0, 0, 0, 0, 4, 0, 2,
            ],
            &[
             2,  0,  3,  0,  0,  0,  0,
             0,  1,  0,  2,  0,  0,  0,
             0,  0,  4,  0,  0,  0,  1,
             0,  0,  0,  3,  0,  5,  0,
             0,  0,  0,  0, 16,  0,  3,
             0,  0,  0,  0,  0, 29,  0,
             0,  0,  0,  0,  0,  0, 20,
            ],
            &[0, 1, 2, 3, 4, 5, 6],
        );
    }

    #[test]
    #[rustfmt::skip]
    fn t13_test_8x8() {
        check(
            8,
            8,
            &[
            1, 0, 0, 2, 0, 0, 0, 0,
            0, 1, 0, 0, 3, 0, 0, 0,
            0, 0, 3, 0, 1, 0, 0, 0,
            0, 0, 0, 1, 0, 0, 5, 0,
            2, 0, 0, 0, 0, 0, 3, 0,
            0, 3, 0, 0, 0, 0, 0, 4,
            0, 0, 0, 0, 0, 1, 0, 2,
            0, 0, 1, 0, 0, 6, 0, 0,
            ],
            &[
              1,   0,   0,   2,   0,   0,   0,   0,
              0,   1,   0,   0,   3,   0,   0,   0,
              0,   0,   3,   0,   1,   0,   0,   0,
              0,   0,   0,   1,   0,   0,   5,   0,
              0,   0,   0,   0,  -9,   0,   0,   4,
              0,   0,   0,   0,   0,   1,   0,   2,
              0,   0,   0,   0,   0,   0,  23,   0,
              0,   0,   0,   0,   0,   0,   0, 328,
            ],
            &[0, 1, 2, 3, 5, 6, 4, 7],
        );
    }

    #[test]
    #[rustfmt::skip]
    fn t14_test_9x9() {
        check(
            9,
            9,
            &[
            2, 0, 0, 0, 0, 0, 0, 0, 1,
            0, 1, 0, 0, 3, 0, 0, 0, 0,
            0, 0, 3, 0, 1, 0, 0, 0, 0,
            0, 0, 0, 1, 0, 0, 5, 0, 0,
            0, 0, 0, 0, 0, 0, 3, 0, 2,
            0, 3, 0, 0, 0, 0, 0, 4, 0,
            0, 0, 0, 0, 0, 1, 0, 2, 0,
            0, 0, 1, 0, 0, 6, 0, 0, 0,
            4, 0, 0, 1, 0, 0, 0, 0, 0,
            ],
            &[
              2,   0,   0,   0,   0,   0,   0,   0,   1,
              0,   1,   0,   0,   3,   0,   0,   0,   0,
              0,   0,   3,   0,   1,   0,   0,   0,   0,
              0,   0,   0,   1,   0,   0,   5,   0,   0,
              0,   0,   0,   0,  -9,   0,   0,   4,   0,
              0,   0,   0,   0,   0,   1,   0,   2,   0,
              0,   0,   0,   0,   0,   0,   3,   0,   2,
              0,   0,   0,   0,   0,   0,   0, 328,   0,
              0,   0,   0,   0,   0,   0,   0,   0,   8,
            ],
            &[0, 1, 2, 3, 5, 6, 4, 7, 8],
        );
    }

    #[test]
    #[rustfmt::skip]
    fn t15_rectangular_zero_row() {
        check(
            2,
            3,
            &[
            1, 1,
            1, 0,
            0, 1,
            ],
            &[
            1,  1,
            0, -1,
            0,  0,
            ],
            &[0, 1, 2],
        );
    }

    #[test]
    #[rustfmt::skip]
    fn t16_swap_after_empty_column() {
        check(
            4,
            3,
            &[
            1, 1, 0, 0,
            1, 1, 0, 1,
            0, 0, 1, 0,
            ],
            &[
            1, 1, 0, 0,
            0, 0, 1, 0,
            0, 0, 0, 1,
            ],
            &[0, 2, 1],
        );
    }
}
