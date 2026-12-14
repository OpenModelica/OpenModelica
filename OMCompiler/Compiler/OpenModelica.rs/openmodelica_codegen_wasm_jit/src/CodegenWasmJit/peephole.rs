//! Simplifications of a lowered function before a backend translates it:
//! fewer ops and blocks to compile.

use wasm_encoder as we;
use we::Instruction as I;

use super::native::Job;
use crate::CodegenWasmJitFunctions::Op;

pub(super) fn simplify(job: &mut Job) {
    if job.result.is_none() {
        return_to_branch(&mut job.ops);
    }
    drop_branches_to_next(&mut job.ops, job.result.is_none());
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
        simplify(&mut job);
        format!("{:?}", job.ops)
    }

    fn wasm(ops: Vec<I<'static>>) -> String {
        format!("{:?}", ops.into_iter().map(Op::Wasm).collect::<Vec<_>>())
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
