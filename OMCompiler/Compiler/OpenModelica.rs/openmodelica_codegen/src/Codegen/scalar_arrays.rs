//! Arrays on the stack whose elements a body only reads and writes at constant
//! positions become one local per element, as a C compiler's scalar
//! replacement keeps them in registers.

use wasm_encoder as we;
use we::Instruction as I;

use super::native::Job;
use crate::Codegen::lower::{HashMap, Op, VTy};

#[derive(Clone, Copy, Default, PartialEq)]
enum Val {
    #[default]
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
fn effect(i: &I) -> Option<(usize, usize)> {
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
fn op_effect(op: &Op) -> (usize, usize) {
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

/// The locals that a read can reach before any write. Only these need the
/// zero that a wasm local starts with.
pub(super) fn read_before_write(params: usize, locals: usize, ops: &[Op]) -> Vec<bool> {
    /// The locals written on every path, as bits; `None` in unreachable code.
    type Set = Option<Vec<u64>>;
    fn meet(a: &mut Set, b: &Set) {
        match (a.as_mut(), b) {
            (_, None) => {}
            (None, Some(b)) => *a = Some(b.clone()),
            (Some(a), Some(b)) => a.iter_mut().zip(b).for_each(|(x, y)| *x &= y),
        }
    }
    struct Frame {
        is_loop: bool,
        /// The set at an `if`, for its `else`; `None` for other frames.
        at_if: Option<Set>,
        /// The meet of the sets that reach the end.
        at_end: Set,
    }
    let n = params + locals;
    let mut out = vec![false; n];
    let mut cur: Set = Some(vec![0; n.div_ceil(64)]);
    if let Some(bits) = cur.as_mut() {
        (0..params).for_each(|l| bits[l / 64] |= 1 << (l % 64));
    }
    let mut frames: Vec<Frame> = Vec::new();
    let branch = |frames: &mut Vec<Frame>, cur: &Set, depth: u32| {
        let Some(i) = frames.len().checked_sub(1 + depth as usize) else {
            return;
        };
        if !frames[i].is_loop {
            meet(&mut frames[i].at_end, cur);
        }
    };
    for op in ops {
        let Op::Wasm(i) = op else { continue };
        match i {
            I::LocalGet(l) => {
                let l = *l as usize;
                if let Some(bits) = &cur
                    && l < n
                    && bits[l / 64] & (1 << (l % 64)) == 0
                {
                    out[l] = true;
                }
            }
            I::LocalSet(l) | I::LocalTee(l) => {
                let l = *l as usize;
                if let Some(bits) = cur.as_mut()
                    && l < n
                {
                    bits[l / 64] |= 1 << (l % 64);
                }
            }
            I::Block(_) | I::Loop(_) => frames.push(Frame {
                is_loop: matches!(i, I::Loop(_)),
                at_if: None,
                at_end: None,
            }),
            I::If(_) => frames.push(Frame {
                is_loop: false,
                at_if: Some(cur.clone()),
                at_end: None,
            }),
            I::Else => {
                let Some(f) = frames.last_mut() else { continue };
                meet(&mut f.at_end, &cur);
                let Some(at_if) = f.at_if.take() else {
                    return vec![true; n];
                };
                cur = at_if;
            }
            I::End => {
                let Some(f) = frames.pop() else { continue };
                meet(&mut cur, &f.at_end);
                if let Some(at_if) = &f.at_if {
                    meet(&mut cur, at_if);
                }
            }
            I::Br(d) => {
                branch(&mut frames, &cur, *d);
                cur = None;
            }
            I::BrIf(d) => branch(&mut frames, &cur, *d),
            I::BrTable(targets, d) => {
                for t in targets.iter().chain([d]) {
                    branch(&mut frames, &cur, *t);
                }
                cur = None;
            }
            I::Return | I::Unreachable => cur = None,
            _ => {}
        }
    }
    out
}

/// What a pass knows of the values on the operand stack; the default is a value
/// that it knows nothing of.
#[derive(Default)]
pub(super) struct Stack<V> {
    vals: Vec<V>,
    /// The height at each open block and its results.
    blocks: Vec<(usize, usize)>,
}

impl<V: Default> Stack<V> {
    pub(super) fn pop(&mut self) -> V {
        let floor = self.blocks.last().map_or(0, |b| b.0);
        match self.vals.len() > floor {
            true => self.vals.pop().unwrap_or_default(),
            false => V::default(),
        }
    }

    /// The last `n` values, the lowest first.
    fn take(&mut self, n: usize) -> Vec<V> {
        let mut v: Vec<V> = (0..n).map(|_| self.pop()).collect();
        v.reverse();
        v
    }

    pub(super) fn pops(&mut self, n: usize, mut escape: impl FnMut(V)) {
        (0..n).for_each(|_| escape(self.pop()));
    }

    pub(super) fn push(&mut self, v: V) {
        self.vals.push(v);
    }

    pub(super) fn push_unknown(&mut self, n: usize) {
        self.vals.extend((0..n).map(|_| V::default()));
    }

    fn cut(&mut self, height: usize, escape: impl FnMut(V)) {
        self.vals.drain(height.min(self.vals.len())..).for_each(escape);
    }

    /// Track an instruction; `None` for one that a pass cannot go on after.
    /// `escape` gets the values that it takes.
    pub(super) fn track(&mut self, op: &Op, mut escape: impl FnMut(V)) -> Option<()> {
        let known = match op {
            Op::Wasm(i) => effect(i),
            op => Some(op_effect(op)),
        };
        match (known, op) {
            (Some((pops, pushes)), _) => {
                self.pops(pops, escape);
                self.push_unknown(pushes);
            }
            (None, Op::Wasm(i @ (I::Block(bt) | I::Loop(bt) | I::If(bt)))) => {
                let n = results(bt)?;
                self.pops(matches!(i, I::If(_)) as usize, &mut escape);
                self.blocks.push((self.vals.len(), n));
            }
            (None, Op::Wasm(I::Else)) => self.cut(self.blocks.last()?.0, escape),
            (None, Op::Wasm(I::End)) => {
                let (height, n) = self.blocks.pop().unwrap_or((0, 0));
                self.cut(height, escape);
                self.push_unknown(n);
            }
            _ => return None,
        }
        Some(())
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
    let mut stack: Stack<Val> = Stack::default();
    for op in &job.ops {
        match op {
            Op::Wasm(I::LocalGet(l)) if found.contains_key(l) => stack.push(Val::Data(*l)),
            Op::Wasm(I::LocalGet(l)) if slot_of.contains_key(l) => stack.push(Val::Slot(*l)),
            Op::Wasm(I::I32Const(c)) => stack.push(Val::Const(*c as i64)),
            Op::CSize(c) => stack.push(Val::Const(*c as i64)),
            Op::PtrIndex(scale) => match stack.take(2)[..] {
                [Val::Data(d), Val::Const(k)] if k >= 0 => stack.push(Val::Elem(d, k as u32 * scale, *scale)),
                [a, b] => {
                    escape(&mut elems, &slot_of, a);
                    escape(&mut elems, &slot_of, b);
                    stack.push_unknown(1);
                }
                _ => unreachable!(),
            },
            Op::Wasm(i) if access(i).is_some() => {
                let (ty, off, store) = access(i).expect("an access");
                let v = stack.take(1 + store as usize);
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
                    false => stack.push_unknown(1),
                }
            }
            Op::PtrStore(_) => match stack.take(2)[..] {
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
                let v = stack.take(op_effect(op).0);
                let benign = matches!(
                    (f.name.as_ref(), v.as_slice()),
                    ("omc_array_release", [Val::Slot(_)]) | ("memset", [Val::Data(_), Val::Const(0), Val::Const(_)])
                );
                if !benign {
                    v.into_iter().for_each(|x| escape(&mut elems, &slot_of, x));
                }
                stack.push_unknown(op_effect(op).1);
            }
            Op::Wasm(I::Drop) => {
                stack.pop();
            }
            other => {
                if stack.track(other, |x| escape(&mut elems, &slot_of, x)).is_none() {
                    return;
                }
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
    let mut stack: Stack<Val> = Stack::default();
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
                stack.push_unknown(1);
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
                stack.pops(1 + store as usize, |_| {});
                stack.push_unknown(!store as usize);
                out.push(Op::Wasm(if store { I::LocalSet(l) } else { I::LocalGet(l) }));
                k += 1;
                continue;
            }
        }
        stack.track(op, |_| {});
        markers.retain(|m| m.depth < stack.vals.len());
        out.push(op.clone());
        k += 1;
    }
    job.ops = out;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn locals_read_before_write() {
        let ops: Vec<Op> = [
            I::LocalGet(0),
            I::LocalSet(1),
            I::LocalGet(1),
            I::LocalGet(2),
            I::Drop,
            I::If(we::BlockType::Empty),
            I::I32Const(1),
            I::LocalSet(3),
            I::Else,
            I::I32Const(2),
            I::LocalSet(3),
            I::I32Const(3),
            I::LocalSet(4),
            I::End,
            I::LocalGet(3),
            I::LocalGet(4),
            I::Drop,
            I::Drop,
            I::Block(we::BlockType::Empty),
            I::Br(0),
            I::LocalGet(5),
            I::Drop,
            I::End,
            I::End,
        ]
        .into_iter()
        .map(Op::Wasm)
        .collect();
        assert_eq!(read_before_write(1, 5, &ops), [false, false, true, false, true, false]);
    }
}
