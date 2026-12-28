//! Arrays on the stack whose elements a body only reads and writes at constant
//! positions become one local per element, as a C compiler's scalar
//! replacement keeps them in registers.

use wasm_encoder as we;
use we::Instruction as I;

use super::native::Job;
use crate::Codegen::lower::{HashMap, Op, VTy};

#[derive(Clone, Copy, PartialEq)]
enum Val {
    Other,
    /// A candidate's data pointer.
    Data(u32),
    /// A candidate's descriptor.
    Slot(u32),
    Const(i64),
    /// The address of an element: the data pointer, the byte offset, the element size.
    Elem(u32, u32, u32),
}

/// A load or store of an element: its type, offset and whether it stores.
fn access(i: &I) -> Option<(VTy, u32, bool)> {
    Some(match i {
        I::F64Load(m) => (VTy::F64, m.offset as u32, false),
        I::F64Store(m) => (VTy::F64, m.offset as u32, true),
        I::I32Load(m) => (VTy::I32, m.offset as u32, false),
        I::I32Store(m) => (VTy::I32, m.offset as u32, true),
        _ => return None,
    })
}

fn results(bt: &we::BlockType) -> Option<usize> {
    match bt {
        we::BlockType::Empty => Some(0),
        we::BlockType::Result(_) => Some(1),
        _ => None,
    }
}

/// Pops and pushes of an instruction without control flow; `None` for one the
/// pass does not know.
pub(super) fn effect(i: &I) -> Option<(usize, usize)> {
    Some(match i {
        I::Nop | I::Br(_) | I::Return | I::Unreachable => (0, 0),
        I::LocalGet(_) | I::I32Const(_) | I::F64Const(_) => (0, 1),
        I::LocalSet(_) | I::Drop | I::BrIf(_) => (1, 0),
        I::LocalTee(_)
        | I::I32Eqz
        | I::F64Abs
        | I::F64Neg
        | I::F64Sqrt
        | I::F64Floor
        | I::F64Ceil
        | I::F64Trunc
        | I::F64Nearest
        | I::F64ConvertI32S
        | I::F64ConvertI32U
        | I::I32TruncF64S
        | I::I32TruncSatF64S
        | I::F64Load(_)
        | I::I32Load(_)
        | I::I32Load8U(_) => (1, 1),
        I::I32Add
        | I::I32Sub
        | I::I32Mul
        | I::I32DivS
        | I::I32DivU
        | I::I32RemS
        | I::I32RemU
        | I::I32And
        | I::I32Or
        | I::I32Xor
        | I::I32Shl
        | I::I32ShrS
        | I::I32ShrU
        | I::I32Eq
        | I::I32Ne
        | I::I32LtS
        | I::I32LtU
        | I::I32LeS
        | I::I32LeU
        | I::I32GtS
        | I::I32GtU
        | I::I32GeS
        | I::I32GeU
        | I::F64Add
        | I::F64Sub
        | I::F64Mul
        | I::F64Div
        | I::F64Min
        | I::F64Max
        | I::F64Copysign
        | I::F64Eq
        | I::F64Ne
        | I::F64Lt
        | I::F64Gt
        | I::F64Le
        | I::F64Ge => (2, 1),
        I::F64Store(_) | I::I32Store(_) => (2, 0),
        I::Select => (3, 1),
        I::Call(index) => (crate::Codegen::lower::BUILTINS.get(*index as usize)?.1.len(), 1),
        _ => return None,
    })
}

/// Pops and pushes of an op that is not an instruction.
pub(super) fn op_effect(op: &Op) -> (usize, usize) {
    match op {
        Op::PtrLoad(_) => (1, 1),
        Op::PtrStore(_) => (2, 0),
        Op::PtrIndex(_) => (2, 1),
        Op::F64MulAdd(_) => (3, 1),
        Op::CCall(f) => (f.params.len(), f.result.is_some() as usize),
        Op::CCallPtr(f) => (f.params.len() + 1, f.result.is_some() as usize),
        _ => (0, 1),
    }
}

/// The operand stack through a body, with the blocks' heights.
#[derive(Default)]
struct Stack {
    vals: Vec<Val>,
    /// The height at each open block and its results.
    blocks: Vec<(usize, usize)>,
}

impl Stack {
    fn pop(&mut self, n: usize) -> Vec<Val> {
        let floor = self.blocks.last().map_or(0, |b| b.0);
        let at = self.vals.len().saturating_sub(n).max(floor);
        let mut v = self.vals.split_off(at);
        while v.len() < n {
            v.insert(0, Val::Other);
        }
        v
    }

    fn push(&mut self, v: Val, n: usize) {
        self.vals.extend(std::iter::repeat_n(v, n));
    }

    /// Track a control instruction; false for a block type the pass does not know.
    fn control(&mut self, i: &I, mut escape: impl FnMut(Val)) -> Option<bool> {
        match i {
            I::Block(bt) | I::Loop(bt) => {
                let n = results(bt)?;
                self.blocks.push((self.vals.len(), n));
            }
            I::If(bt) => {
                let n = results(bt)?;
                self.pop(1).into_iter().for_each(&mut escape);
                self.blocks.push((self.vals.len(), n));
            }
            I::Else => {
                let (h, _) = *self.blocks.last()?;
                self.vals
                    .split_off(h.min(self.vals.len()))
                    .into_iter()
                    .for_each(&mut escape);
            }
            I::End => {
                let (h, n) = self.blocks.pop().unwrap_or((0, 0));
                self.vals
                    .split_off(h.min(self.vals.len()))
                    .into_iter()
                    .for_each(&mut escape);
                self.push(Val::Other, n);
            }
            _ => return Some(false),
        }
        Some(true)
    }
}

/// The data pointer of each array on the stack, with its descriptor and size:
/// `CScratch` into a local set once, which is stored into a descriptor.
fn candidates(job: &Job, data_off: u32) -> HashMap<u32, (u32, u32)> {
    let ops = &job.ops;
    let mut sets: HashMap<u32, usize> = HashMap::default();
    let mut sizes: HashMap<u32, u32> = HashMap::default();
    for (k, op) in ops.iter().enumerate() {
        if let Op::Wasm(I::LocalSet(l) | I::LocalTee(l)) = op {
            *sets.entry(*l).or_default() += 1;
            if let (Op::Wasm(I::LocalSet(_)), Some(Op::CScratch(size))) = (op, k.checked_sub(1).map(|p| &ops[p])) {
                sizes.insert(*l, *size);
            }
        }
    }
    let mut out = HashMap::default();
    for w in ops.windows(3) {
        if let [
            Op::Wasm(I::LocalGet(slot)),
            Op::Wasm(I::LocalGet(data)),
            Op::PtrStore(off),
        ] = w
            && *off == data_off
            && sets.get(data) == Some(&1)
            && let Some(size) = sizes.get(data)
        {
            out.insert(*data, (*slot, *size));
        }
    }
    out
}

type Elems = HashMap<u32, Option<HashMap<u32, VTy>>>;

/// The candidate behind `v` is no longer one.
fn escape(elems: &mut Elems, slot_of: &HashMap<u32, u32>, v: Val) {
    match v {
        Val::Data(d) | Val::Elem(d, ..) => {
            elems.insert(d, None);
        }
        Val::Slot(s) => {
            elems.insert(slot_of[&s], None);
        }
        _ => {}
    }
}

/// Rewrite `job` with its arrays of constant positions in locals.
pub(super) fn scalarize(job: &mut Job, data_off: u32) {
    let found = candidates(job, data_off);
    if found.is_empty() {
        return;
    }
    let slot_of: HashMap<u32, u32> = found.iter().map(|(d, (s, _))| (*s, *d)).collect();
    // The elements of each candidate that is still one, by offset.
    let mut elems: Elems = found.keys().map(|d| (*d, Some(HashMap::default()))).collect();
    let mut stack = Stack::default();
    for op in &job.ops {
        match op {
            Op::Wasm(I::LocalGet(l)) if found.contains_key(l) => stack.push(Val::Data(*l), 1),
            Op::Wasm(I::LocalGet(l)) if slot_of.contains_key(l) => stack.push(Val::Slot(*l), 1),
            Op::Wasm(I::I32Const(c)) => stack.push(Val::Const(*c as i64), 1),
            Op::CSize(c) => stack.push(Val::Const(*c as i64), 1),
            Op::PtrIndex(scale) => match stack.pop(2)[..] {
                [Val::Data(d), Val::Const(k)] if k >= 0 => stack.push(Val::Elem(d, k as u32 * scale, *scale), 1),
                [a, b] => {
                    escape(&mut elems, &slot_of, a);
                    escape(&mut elems, &slot_of, b);
                    stack.push(Val::Other, 1);
                }
                _ => unreachable!(),
            },
            Op::Wasm(i) if access(i).is_some() => {
                let (ty, off, store) = access(i).expect("an access");
                let v = stack.pop(1 + store as usize);
                match v[0] {
                    Val::Elem(d, base, size) => {
                        let at = base + off;
                        let ok =
                            size == if ty == VTy::F64 { 8 } else { 4 } && at % size == 0 && at + size <= found[&d].1;
                        match elems.get_mut(&d) {
                            Some(Some(e)) if ok && e.get(&at).is_none_or(|t| *t == ty) => {
                                e.insert(at, ty);
                            }
                            _ => {
                                elems.insert(d, None);
                            }
                        }
                    }
                    // A field of the descriptor.
                    Val::Slot(_) => {}
                    a => escape(&mut elems, &slot_of, a),
                }
                match store {
                    true => escape(&mut elems, &slot_of, v[1]),
                    false => stack.push(Val::Other, 1),
                }
            }
            Op::PtrStore(_) => match stack.pop(2)[..] {
                // The data pointer into its own descriptor, which only its
                // release reads.
                [Val::Slot(s), Val::Data(d)] if slot_of[&s] == d => {}
                [Val::Slot(_), b] => escape(&mut elems, &slot_of, b),
                [a, b] => {
                    escape(&mut elems, &slot_of, a);
                    escape(&mut elems, &slot_of, b);
                }
                _ => unreachable!(),
            },
            Op::CCall(f) | Op::CCallPtr(f) => {
                let v = stack.pop(op_effect(op).0);
                let benign = matches!(
                    (f.name.as_ref(), v.as_slice()),
                    ("omc_array_release", [Val::Slot(_)]) | ("memset", [Val::Data(_), Val::Const(0), Val::Const(_)])
                );
                if !benign {
                    v.into_iter().for_each(|x| escape(&mut elems, &slot_of, x));
                }
                stack.push(Val::Other, op_effect(op).1);
            }
            Op::Wasm(i) => match stack.control(i, |x| escape(&mut elems, &slot_of, x)) {
                Some(true) => {}
                Some(false) => {
                    let Some((p, q)) = effect(i) else { return };
                    let v = stack.pop(p);
                    if !matches!(i, I::Drop) {
                        v.into_iter().for_each(|x| escape(&mut elems, &slot_of, x));
                    }
                    stack.push(Val::Other, q);
                }
                None => return,
            },
            other => {
                let (p, q) = op_effect(other);
                stack.pop(p).into_iter().for_each(|x| escape(&mut elems, &slot_of, x));
                stack.push(Val::Other, q);
            }
        }
    }
    let chosen: HashMap<u32, HashMap<u32, VTy>> = elems
        .into_iter()
        .filter_map(|(d, e)| Some((d, e?)))
        .filter(|(_, e)| !e.is_empty())
        .collect();
    if !chosen.is_empty() {
        rewrite(job, &found, &chosen);
    }
}

/// The address of an element whose access is still to come.
#[derive(Clone, Copy)]
struct Marker {
    depth: usize,
    data: u32,
    off: u32,
}

fn rewrite(job: &mut Job, found: &HashMap<u32, (u32, u32)>, chosen: &HashMap<u32, HashMap<u32, VTy>>) {
    let mut local_of: HashMap<(u32, u32), u32> = HashMap::default();
    let mut ds: Vec<&u32> = chosen.keys().collect();
    ds.sort_unstable();
    for d in ds {
        let mut offs: Vec<(&u32, &VTy)> = chosen[d].iter().collect();
        offs.sort_unstable_by_key(|(o, _)| **o);
        for (off, ty) in offs {
            local_of.insert((*d, *off), (job.params.len() + job.locals.len()) as u32);
            job.locals.push(*ty);
        }
    }
    let is_slot = |s: &u32| chosen.keys().any(|d| found[d].0 == *s);
    let ops = std::mem::take(&mut job.ops);
    let mut out = Vec::with_capacity(ops.len());
    let mut stack = Stack::default();
    let mut markers: Vec<Marker> = Vec::new();
    let mut k = 0;
    while k < ops.len() {
        let op = &ops[k];
        let next = |n: usize| ops.get(k + n);
        match (op, next(1), next(2), next(3)) {
            // The array's memory.
            (Op::CScratch(_), Some(Op::Wasm(I::LocalSet(d))), ..) if chosen.contains_key(d) => {
                k += 2;
                continue;
            }
            // `memset(data, 0, n)`, whose result is dropped.
            (Op::Wasm(I::LocalGet(d)), Some(Op::Wasm(I::I32Const(0))), Some(Op::CSize(_)), Some(Op::CCall(f)))
                if chosen.contains_key(d) && f.name == "memset" && matches!(next(4), Some(Op::Wasm(I::Drop))) =>
            {
                k += 5;
                continue;
            }
            // The descriptor gets no data pointer.
            (Op::Wasm(I::LocalGet(s)), Some(Op::Wasm(I::LocalGet(d))), Some(op3 @ Op::PtrStore(_)), _)
                if is_slot(s) && chosen.contains_key(d) =>
            {
                out.extend([op.clone(), Op::CSize(0), op3.clone()]);
                k += 3;
                continue;
            }
            (Op::Wasm(I::LocalGet(d)), Some(Op::Wasm(I::I32Const(c))), Some(Op::PtrIndex(scale)), _)
                if chosen.contains_key(d) =>
            {
                markers.push(Marker {
                    depth: stack.vals.len(),
                    data: *d,
                    off: *c as u32 * scale,
                });
                stack.push(Val::Other, 1);
                k += 3;
                continue;
            }
            _ => {}
        }
        if let Op::Wasm(i) = op
            && let Some((_, moff, store)) = access(i)
        {
            let at = stack.vals.len().saturating_sub(1 + store as usize);
            if let Some(p) = markers.iter().rposition(|m| m.depth == at) {
                let m = markers.remove(p);
                let l = local_of[&(m.data, m.off + moff)];
                stack.pop(1 + store as usize);
                if !store {
                    stack.push(Val::Other, 1);
                }
                out.push(Op::Wasm(if store { I::LocalSet(l) } else { I::LocalGet(l) }));
                k += 1;
                continue;
            }
        }
        match op {
            Op::Wasm(i) => {
                if stack.control(i, |_| {}) == Some(false) {
                    let (p, q) = effect(i).unwrap_or((0, 0));
                    stack.pop(p);
                    stack.push(Val::Other, q);
                }
            }
            other => {
                let (p, q) = op_effect(other);
                stack.pop(p);
                stack.push(Val::Other, q);
            }
        }
        markers.retain(|m| m.depth < stack.vals.len());
        out.push(op.clone());
        k += 1;
    }
    job.ops = out;
}
