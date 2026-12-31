//! Simplifications of a lowered function before a backend translates it:
//! fewer ops and blocks to compile.

use wasm_encoder as we;
use we::Instruction as I;

use super::native::Job;
use super::scalar_arrays::Stack;
use crate::Codegen::lower::{MulAdd, Op};

pub(super) fn simplify(job: &mut Job, fuse: bool) {
    if fuse {
        fuse_mul_add(&mut job.ops);
    }
    if job.result.is_none() {
        return_to_branch(&mut job.ops);
    }
    drop_branches_to_next(&mut job.ops, job.result.is_none());
}

/// A product that only a sum or difference uses becomes one operation with it.
/// This is the choice of clang's `-ffp-contract=on`, made here so that all
/// targets round alike.
fn fuse_mul_add(ops: &mut [Op]) {
    // The op that made each value on the stack.
    let mut stack: Stack<Option<usize>> = Stack::default();
    for k in 0..ops.len() {
        if let Op::Wasm(i @ (I::F64Add | I::F64Sub)) = &ops[k] {
            let sub = matches!(i, I::F64Sub);
            let y = stack.pop().and_then(|y| product(ops, y));
            let x = stack.pop().and_then(|x| product(ops, x));
            let fused = match (x, y) {
                (Some((mul, neg)), _) => Some((mul, neg, false, neg, sub)),
                (None, Some((mul, neg))) => Some((mul, neg, true, neg != sub, false)),
                (None, None) => None,
            };
            if let Some((mul, neg, addend_first, neg_product, neg_addend)) = fused {
                ops[mul] = Op::Wasm(I::Nop);
                if neg {
                    ops[mul + 1] = Op::Wasm(I::Nop);
                }
                ops[k] = Op::F64MulAdd(MulAdd {
                    addend_first,
                    neg_product,
                    neg_addend,
                });
            }
            stack.push(Some(k));
            continue;
        }
        match &ops[k] {
            Op::Wasm(i @ (I::F64Mul | I::F64Neg)) => {
                stack.pops(1 + matches!(i, I::F64Mul) as usize, |_| {});
                stack.push(Some(k));
            }
            op => {
                if stack.track(op, |_| {}).is_none() {
                    return;
                }
            }
        }
    }
}

/// The multiplication that makes the value of the op at `at`, and whether the
/// value is its negation.
fn product(ops: &[Op], at: usize) -> Option<(usize, bool)> {
    let is_mul = |k: usize| matches!(ops[k], Op::Wasm(I::F64Mul));
    match &ops[at] {
        Op::Wasm(I::F64Mul) => Some((at, false)),
        Op::Wasm(I::F64Neg) if at > 0 && is_mul(at - 1) => Some((at - 1, true)),
        _ => None,
    }
}

/// A `br` or `br_if` that only `end`s separate from the end of its target
/// goes where the code falls through to: it goes, and `br_if` drops its
/// condition. A frame that no branch targets needs no block of its own.
fn drop_branches_to_next(ops: &mut [Op], void: bool) {
    // Whether each open frame is a block or `if` without a result; the
    // function's frame is the first.
    let mut plain: Vec<bool> = vec![void];
    for k in 0..ops.len() {
        let Op::Wasm(i) = &ops[k] else { continue };
        let depth = match i {
            I::Block(bt) | I::If(bt) => {
                plain.push(matches!(bt, we::BlockType::Empty));
                continue;
            }
            I::Loop(_) => {
                plain.push(false);
                continue;
            }
            I::End => {
                plain.pop();
                continue;
            }
            I::Br(d) | I::BrIf(d) => *d as usize,
            _ => continue,
        };
        let replacement = match i {
            I::BrIf(_) => I::Drop,
            _ => I::Nop,
        };
        let falls_through = plain.len() > depth
            && plain[plain.len() - 1 - depth..].iter().all(|p| *p)
            && (1..=depth + 1).all(|j| matches!(ops.get(k + j), Some(Op::Wasm(I::End))));
        if falls_through {
            ops[k] = Op::Wasm(replacement);
        }
    }
}

/// `if return end` to `br_if` to the function's frame, which returns too.
fn return_to_branch(ops: &mut Vec<Op>) {
    let is = |ops: &[Op], k: usize, f: fn(&I) -> bool| matches!(ops.get(k), Some(Op::Wasm(i)) if f(i));
    if !(0..ops.len()).any(|k| is(ops, k, |i| matches!(i, I::Return))) {
        return;
    }
    let mut out = Vec::with_capacity(ops.len());
    let mut depth: u32 = 0;
    let mut k = 0;
    while k < ops.len() {
        if is(ops, k, |i| matches!(i, I::If(we::BlockType::Empty)))
            && is(ops, k + 1, |i| matches!(i, I::Return))
            && is(ops, k + 2, |i| matches!(i, I::End))
        {
            out.push(Op::Wasm(I::BrIf(depth)));
            k += 3;
            continue;
        }
        match &ops[k] {
            Op::Wasm(I::Block(_) | I::Loop(_) | I::If(_)) => depth += 1,
            Op::Wasm(I::End) => depth = depth.saturating_sub(1),
            _ => {}
        }
        out.push(core::mem::replace(&mut ops[k], Op::Wasm(I::Nop)));
        k += 1;
    }
    *ops = out;
}

#[cfg(test)]
mod tests {
    use super::*;

    fn simplified(ops: Vec<I<'static>>) -> String {
        let mut job = Job::equation(String::new(), Vec::new(), ops.into_iter().map(Op::Wasm).collect());
        simplify(&mut job, true);
        format!("{:?}", job.ops)
    }

    fn wasm(ops: Vec<I<'static>>) -> String {
        format!("{:?}", ops.into_iter().map(Op::Wasm).collect::<Vec<_>>())
    }

    fn fused(ops: Vec<I<'static>>) -> Vec<MulAdd> {
        let mut ops: Vec<Op> = ops.into_iter().map(Op::Wasm).collect();
        fuse_mul_add(&mut ops);
        let left = ops.iter().filter(|op| matches!(op, Op::Wasm(I::F64Mul))).count();
        let forms: Vec<MulAdd> = ops
            .iter()
            .filter_map(|op| match op {
                Op::F64MulAdd(form) => Some(*form),
                _ => None,
            })
            .collect();
        assert!(left <= 1);
        forms
    }

    #[test]
    fn product_and_sum_fuse() {
        let [x, y, z] = [I::LocalGet(0), I::LocalGet(1), I::LocalGet(2)];
        let form = |addend_first, neg_product, neg_addend| {
            vec![MulAdd {
                addend_first,
                neg_product,
                neg_addend,
            }]
        };
        let product = [x, y, I::F64Mul];
        let neg = [&product[..], &[I::F64Neg]].concat();
        let after = |p: &[I<'static>], op| [p, &[z.clone(), op]].concat();
        let before = |p: &[I<'static>], op| [&[z.clone()], p, &[op]].concat();
        assert_eq!(fused(after(&product, I::F64Add)), form(false, false, false));
        assert_eq!(fused(after(&product, I::F64Sub)), form(false, false, true));
        assert_eq!(fused(after(&neg, I::F64Sub)), form(false, true, true));
        assert_eq!(fused(before(&product, I::F64Add)), form(true, false, false));
        assert_eq!(fused(before(&product, I::F64Sub)), form(true, true, false));
        assert_eq!(fused(before(&neg, I::F64Sub)), form(true, false, false));
        // Of two products the first fuses.
        let two = [&product[..], &product, &[I::F64Add]].concat();
        assert_eq!(fused(two), form(false, false, false));
    }

    #[test]
    fn product_below_a_block_fuses() {
        let block = [
            I::Block(we::BlockType::Empty),
            I::I32Const(1),
            I::BrIf(0),
            I::F64Const(1.0.into()),
            I::LocalSet(3),
            I::End,
        ];
        let product = [I::LocalGet(0), I::LocalGet(1), I::F64Mul];
        let ops = [&product[..], &block, &[I::LocalGet(3), I::F64Add]].concat();
        assert_eq!(fused(ops).len(), 1);
    }

    #[test]
    fn product_with_other_uses_does_not_fuse() {
        let product = [I::LocalGet(0), I::LocalGet(1), I::F64Mul];
        let kept = [&product[..], &[I::LocalTee(3), I::LocalGet(2), I::F64Add]].concat();
        assert_eq!(fused(kept), vec![]);
        let scaled = [&product[..], &[I::F64Sqrt, I::LocalGet(2), I::F64Add]].concat();
        assert_eq!(fused(scaled), vec![]);
    }

    #[test]
    fn return_becomes_branch_to_function() {
        let ops = vec![
            I::Block(we::BlockType::Empty),
            I::I32Const(1),
            I::If(we::BlockType::Empty),
            I::Return,
            I::End,
            I::I32Const(2),
            I::Drop,
            I::End,
            I::End,
        ];
        let want = vec![
            I::Block(we::BlockType::Empty),
            I::I32Const(1),
            I::BrIf(1),
            I::I32Const(2),
            I::Drop,
            I::End,
            I::End,
        ];
        assert_eq!(simplified(ops), wasm(want));
    }

    #[test]
    fn branch_to_next_drops() {
        let ops = vec![
            I::Block(we::BlockType::Empty),
            I::I32Const(1),
            I::If(we::BlockType::Empty),
            I::I32Const(2),
            I::BrIf(1),
            I::End,
            I::End,
            I::I32Const(3),
            I::If(we::BlockType::Empty),
            I::Return,
            I::End,
            I::End,
        ];
        let want = vec![
            I::Block(we::BlockType::Empty),
            I::I32Const(1),
            I::If(we::BlockType::Empty),
            I::I32Const(2),
            I::Drop,
            I::End,
            I::End,
            I::I32Const(3),
            I::Drop,
            I::End,
        ];
        assert_eq!(simplified(ops), wasm(want));
    }

    #[test]
    fn branch_to_loop_or_result_stays() {
        let ops = vec![
            I::Loop(we::BlockType::Empty),
            I::I32Const(1),
            I::BrIf(0),
            I::End,
            I::Block(we::BlockType::Result(we::ValType::I32)),
            I::I32Const(2),
            I::Br(0),
            I::End,
            I::Drop,
            I::End,
        ];
        assert_eq!(simplified(ops.clone()), wasm(ops));
    }
}
