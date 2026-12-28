//! Small Modelica functions go into the functions that call them, and the
//! memory of a record that is then only read and written at constant offsets
//! becomes locals. A C compiler does both; Cranelift does neither.

use wasm_encoder as we;
use we::Instruction as I;

use super::native::Job;
use super::scalar_arrays::{Stack, read_before_write};
use crate::Codegen::lower::c_layout::ptr_size;
use crate::Codegen::lower::{CAgg, CFn, HashMap, HashSet, Op, VTy, mem_arg};

/// The most operations of a function that goes into its callers.
const SMALL: usize = 100;
/// A function with more operations takes in no more.
const LARGE: usize = 20_000;

/// The functions of `groups` with the small ones they call in them. The result
/// of a function goes through a local, so it does not fuse with the caller.
pub(super) fn inline_small(groups: &mut [Vec<Job>]) {
    let mut at: HashMap<String, (usize, usize)> = HashMap::default();
    for (g, jobs) in groups.iter().enumerate() {
        for (j, job) in jobs.iter().enumerate() {
            at.insert(job.name.clone(), (g, j));
        }
    }
    let mut todo: Vec<((usize, usize), bool)> = at.values().map(|k| (*k, false)).collect();
    todo.sort();
    let mut entered: HashSet<(usize, usize)> = HashSet::default();
    let mut small: HashMap<String, Body> = HashMap::default();
    // Callees first. A function that is not done when its caller is calls it.
    while let Some((k @ (g, j), callees_done)) = todo.pop() {
        if !callees_done {
            if !entered.insert(k) {
                continue;
            }
            todo.push((k, true));
            for op in &groups[g][j].ops {
                if let Op::CCall(f) = op
                    && let Some(callee) = at.get(f.name.as_ref())
                    && !entered.contains(callee)
                {
                    todo.push((*callee, false));
                }
            }
            continue;
        }
        let job = &mut groups[g][j];
        if job
            .ops
            .iter()
            .any(|op| matches!(op, Op::CCall(f) if small.contains_key(f.name.as_ref())))
        {
            expand(job, &small);
        }
        records_to_locals(job);
        if let Some(body) = Body::of(job) {
            small.insert(job.name.clone(), body);
        }
    }
}

struct Body {
    params: Vec<VTy>,
    locals: Vec<VTy>,
    /// The locals that a call must set to zero.
    zeroed: Vec<u32>,
    ops: Vec<Op>,
    result: Option<VTy>,
    /// The struct that parameter 0 points at the place of.
    record: Option<std::sync::Arc<CAgg>>,
    /// Whether a branch or `return` goes to the end.
    leaves: bool,
}

impl Body {
    fn of(job: &Job) -> Option<Body> {
        let (Op::Wasm(I::End), ops) = job.ops.split_last()? else {
            return None;
        };
        let agg = job.agg.as_deref();
        if ops.len() > SMALL || agg.is_some_and(|a| a.params.iter().any(Option::is_some)) {
            return None;
        }
        let mut depth = 0u32;
        let mut leaves = false;
        for op in ops {
            match op {
                Op::Wasm(I::Block(_) | I::If(_)) => depth += 1,
                Op::Wasm(I::End) => depth = depth.checked_sub(1)?,
                Op::Wasm(I::Return) => leaves = true,
                Op::Wasm(I::Br(d) | I::BrIf(d)) => leaves |= *d == depth,
                Op::Wasm(I::Loop(_) | I::BrTable(..)) | Op::CStatic(_) => return None,
                _ => {}
            }
        }
        let zeroed = read_before_write(job.params.len(), job.locals.len(), &job.ops);
        Some(Body {
            params: job.params.clone(),
            locals: job.locals.clone(),
            zeroed: (job.params.len()..zeroed.len())
                .filter(|l| zeroed[*l])
                .map(|l| l as u32)
                .collect(),
            ops: ops.to_vec(),
            result: job.result,
            record: agg.and_then(|a| a.result.clone()),
            leaves,
        })
    }

    fn fits(&self, f: &CFn) -> bool {
        let agg = f.agg.as_deref();
        f.params[..] == self.params[..]
            && f.result == self.result
            && agg.is_none_or(|a| a.params.iter().all(Option::is_none))
            && agg.and_then(|a| a.result.as_ref()) == self.record.as_ref()
    }
}

fn expand(job: &mut Job, small: &HashMap<String, Body>) {
    let ops = std::mem::take(&mut job.ops);
    let mut out = Vec::with_capacity(2 * ops.len());
    for op in ops {
        let body = match &op {
            Op::CCall(f) if out.len() < LARGE => small.get(f.name.as_ref()).filter(|b| b.fits(f)),
            _ => None,
        };
        match body {
            Some(body) => splice(job.params.len(), &mut job.locals, body, &mut out),
            None => out.push(op),
        }
    }
    job.ops = out;
}

fn splice(params: usize, locals: &mut Vec<VTy>, body: &Body, out: &mut Vec<Op>) {
    let mut local = |t: VTy| {
        locals.push(t);
        (params + locals.len() - 1) as u32
    };
    let mut map: Vec<u32> = body.params.iter().chain(&body.locals).map(|t| local(*t)).collect();
    out.extend((0..body.params.len()).rev().map(|p| Op::Wasm(I::LocalSet(map[p]))));
    // The function writes its result while its arguments can still be read.
    let dest = map.first().copied();
    if let Some(record) = &body.record {
        map[0] = local(VTy::Ptr);
        out.extend([Op::CScratch(record.size.max(8)), I::LocalSet(map[0]).into()]);
    }
    for l in &body.zeroed {
        out.push(match body.locals[*l as usize - body.params.len()] {
            VTy::F64 => I::F64Const(0.0.into()).into(),
            VTy::I32 => I::I32Const(0).into(),
            VTy::Ptr => Op::CSize(0),
        });
        out.push(I::LocalSet(map[*l as usize]).into());
    }
    let result = body.result.map(&mut local);
    if body.leaves {
        out.push(I::Block(we::BlockType::Empty).into());
    }
    let mut depth = 0u32;
    for op in &body.ops {
        let op = match op {
            Op::Wasm(I::LocalGet(l)) => I::LocalGet(map[*l as usize]).into(),
            Op::Wasm(I::LocalSet(l)) => I::LocalSet(map[*l as usize]).into(),
            Op::Wasm(I::LocalTee(l)) => I::LocalTee(map[*l as usize]).into(),
            Op::Wasm(I::Return) => {
                out.extend(result.map(|r| Op::Wasm(I::LocalSet(r))));
                I::Br(depth).into()
            }
            _ => {
                match op {
                    Op::Wasm(I::Block(_) | I::If(_)) => depth += 1,
                    Op::Wasm(I::End) => depth -= 1,
                    _ => {}
                }
                op.clone()
            }
        };
        out.push(op);
    }
    out.extend(result.map(|r| Op::Wasm(I::LocalSet(r))));
    if body.leaves {
        out.push(I::End.into());
    }
    out.extend(result.map(|r| Op::Wasm(I::LocalGet(r))));
    if let (Some(record), Some(dest)) = (&body.record, dest) {
        for (off, t) in &record.fields {
            out.extend([I::LocalGet(dest).into(), I::LocalGet(map[0]).into()]);
            let (load, store) = match t {
                VTy::F64 => (
                    I::F64Load(mem_arg(*off, 3)).into(),
                    I::F64Store(mem_arg(*off, 3)).into(),
                ),
                VTy::I32 => (
                    I::I32Load(mem_arg(*off, 2)).into(),
                    I::I32Store(mem_arg(*off, 2)).into(),
                ),
                VTy::Ptr => (Op::PtrLoad(*off), Op::PtrStore(*off)),
            };
            out.extend([load, store]);
        }
    }
}

/// A load or store: its type, offset and whether it stores.
fn access(op: &Op) -> Option<(VTy, u32, bool)> {
    Some(match op {
        Op::Wasm(I::F64Load(m)) => (VTy::F64, m.offset as u32, false),
        Op::Wasm(I::F64Store(m)) => (VTy::F64, m.offset as u32, true),
        Op::Wasm(I::I32Load(m)) => (VTy::I32, m.offset as u32, false),
        Op::Wasm(I::I32Store(m)) => (VTy::I32, m.offset as u32, true),
        Op::PtrLoad(off) => (VTy::Ptr, *off, false),
        Op::PtrStore(off) => (VTy::Ptr, *off, true),
        _ => return None,
    })
}

/// The memory of a `CScratch` whose address only goes to loads and stores.
#[derive(Default)]
struct Record {
    size: u32,
    escapes: bool,
    /// The ops that only handle the address.
    address: Vec<usize>,
    /// The loads and stores: the op, the type, the offset and whether it stores.
    fields: Vec<(usize, VTy, u32, bool)>,
}

/// The record that a value is the address of, and the op that pushed it.
type Address = Option<(usize, usize)>;

/// The records of `ops`, or `None` if the pass does not know an instruction.
fn find_records(ops: &[Op], params: usize, locals: usize) -> Option<Vec<Record>> {
    let mut sets = vec![0u32; params + locals];
    for op in ops {
        if let Op::Wasm(I::LocalSet(l) | I::LocalTee(l)) = op {
            sets[*l as usize] += 1;
        }
    }
    let mut records: Vec<Record> = Vec::new();
    // The record that a local points at.
    let mut points: Vec<Option<usize>> = vec![None; params + locals];
    let mut read = vec![false; params + locals];
    let mut stack: Stack<Address> = Stack::default();
    let escape = |records: &mut [Record], v: Address| {
        if let Some((r, _)) = v {
            records[r].escapes = true;
        }
    };
    for (k, op) in ops.iter().enumerate() {
        if let Some((t, off, store)) = access(op) {
            stack.pops(store as usize, |v| escape(&mut records, v));
            if let Some((r, made)) = stack.pop() {
                records[r].address.push(made);
                records[r].fields.push((k, t, off, store));
            }
            stack.push_unknown(!store as usize);
            continue;
        }
        match op {
            Op::CScratch(size) => {
                stack.push(Some((records.len(), k)));
                records.push(Record {
                    size: *size,
                    ..Record::default()
                });
            }
            Op::Wasm(I::LocalGet(l)) => {
                read[*l as usize] = true;
                stack.push(points[*l as usize].map(|r| (r, k)));
            }
            Op::Wasm(I::LocalSet(l)) => {
                let l = *l as usize;
                let v = stack.pop();
                match v {
                    Some((r, made)) if sets[l] == 1 && !read[l] && l >= params => {
                        points[l] = Some(r);
                        records[r].address.extend([made, k]);
                    }
                    _ => escape(&mut records, v),
                }
            }
            _ => stack.track(op, |v| escape(&mut records, v))?,
        }
    }
    Some(records)
}

fn records_to_locals(job: &mut Job) {
    let ops = &job.ops;
    let Some(records) = find_records(ops, job.params.len(), job.locals.len()) else {
        return;
    };
    let mut dropped = vec![false; ops.len()];
    let mut replaced: HashMap<usize, Op> = HashMap::default();
    for r in &records {
        let mut fields: Vec<(u32, VTy)> = r.fields.iter().map(|(_, t, off, _)| (*off, *t)).collect();
        fields.sort_by_key(|(off, _)| *off);
        fields.dedup();
        let end = |(off, t): (u32, VTy)| {
            off + match t {
                VTy::F64 => 8,
                VTy::I32 => 4,
                VTy::Ptr => ptr_size(),
            }
        };
        if r.escapes
            || fields.windows(2).any(|w| end(w[0]) > w[1].0)
            || fields.last().is_some_and(|f| end(*f) > r.size.max(8))
        {
            continue;
        }
        let first = (job.params.len() + job.locals.len()) as u32;
        job.locals.extend(fields.iter().map(|(_, t)| *t));
        r.address.iter().for_each(|k| dropped[*k] = true);
        for (k, _, off, store) in &r.fields {
            let l = first + fields.iter().position(|f| f.0 == *off).expect("a field") as u32;
            replaced.insert(*k, Op::Wasm(if *store { I::LocalSet(l) } else { I::LocalGet(l) }));
        }
    }
    if dropped.contains(&true) {
        let ops = std::mem::take(&mut job.ops);
        job.ops = (ops.into_iter().enumerate())
            .filter(|(k, _)| !dropped[*k])
            .map(|(k, op)| replaced.remove(&k).unwrap_or(op))
            .collect();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    fn job(name: &str, params: &[VTy], result: Option<VTy>, locals: &[VTy], ops: Vec<Op>) -> Job {
        Job {
            name: name.into(),
            params: params.to_vec(),
            result,
            locals: locals.to_vec(),
            ops,
            agg: None,
        }
    }

    fn call(name: &'static str, params: &'static [VTy], result: Option<VTy>) -> Op {
        Op::CCall(Arc::new(CFn::runtime(name, params, result)))
    }

    fn wasm<const N: usize>(ops: [I<'static>; N]) -> Vec<Op> {
        ops.into_iter().map(Op::Wasm).collect()
    }

    /// The ops of the last of `jobs` after the pass.
    fn inlined(jobs: Vec<Job>) -> String {
        let mut groups: Vec<Vec<Job>> = jobs.into_iter().map(|j| vec![j]).collect();
        inline_small(&mut groups);
        format!("{:?}", groups.last().unwrap()[0].ops)
    }

    #[test]
    fn a_small_function_goes_into_its_caller() {
        let square = wasm([I::LocalGet(0), I::LocalGet(0), I::F64Mul, I::End]);
        let mut caller = wasm([I::LocalGet(0)]);
        caller.push(call("square", &[VTy::F64], Some(VTy::F64)));
        caller.extend(wasm([I::LocalGet(0), I::F64Add, I::End]));
        let f64s = [VTy::F64];
        let got = inlined(vec![
            job("square", &f64s, Some(VTy::F64), &[], square),
            job("f", &f64s, Some(VTy::F64), &[], caller),
        ]);
        let want = wasm([
            I::LocalGet(0),
            I::LocalSet(1),
            I::LocalGet(1),
            I::LocalGet(1),
            I::F64Mul,
            I::LocalSet(2),
            I::LocalGet(2),
            I::LocalGet(0),
            I::F64Add,
            I::End,
        ]);
        assert_eq!(got, format!("{want:?}"));
    }

    #[test]
    fn a_return_goes_to_the_end_of_the_block() {
        let positive = wasm([
            I::LocalGet(0),
            I::If(we::BlockType::Empty),
            I::I32Const(1),
            I::Return,
            I::End,
            I::I32Const(0),
            I::End,
        ]);
        let i32s = [VTy::I32];
        let caller = vec![
            I::LocalGet(0).into(),
            call("positive", &[VTy::I32], Some(VTy::I32)),
            I::End.into(),
        ];
        let got = inlined(vec![
            job("positive", &i32s, Some(VTy::I32), &[], positive),
            job("f", &i32s, Some(VTy::I32), &[], caller),
        ]);
        let want = wasm([
            I::LocalGet(0),
            I::LocalSet(1),
            I::Block(we::BlockType::Empty),
            I::LocalGet(1),
            I::If(we::BlockType::Empty),
            I::I32Const(1),
            I::LocalSet(2),
            I::Br(1),
            I::End,
            I::I32Const(0),
            I::LocalSet(2),
            I::End,
            I::LocalGet(2),
            I::End,
        ]);
        assert_eq!(got, format!("{want:?}"));
    }

    #[test]
    fn recursion_stays_a_call() {
        let ops = vec![
            I::LocalGet(0).into(),
            call("f", &[VTy::I32], Some(VTy::I32)),
            I::End.into(),
        ];
        let want = format!("{ops:?}");
        assert_eq!(inlined(vec![job("f", &[VTy::I32], Some(VTy::I32), &[], ops)]), want);
    }

    /// A function that writes `x` to a record on the stack and reads it again,
    /// with `also` between.
    fn record(also: Vec<Op>) -> String {
        let mut ops = vec![Op::CScratch(16), I::LocalSet(1).into()];
        ops.extend(wasm([I::LocalGet(1), I::LocalGet(0), I::F64Store(mem_arg(8, 3))]));
        ops.extend(also);
        ops.extend(wasm([I::LocalGet(1), I::F64Load(mem_arg(8, 3)), I::End]));
        inlined(vec![job("f", &[VTy::F64], Some(VTy::F64), &[VTy::Ptr], ops)])
    }

    #[test]
    fn a_record_becomes_locals_if_its_address_stays() {
        let want = wasm([I::LocalGet(0), I::LocalSet(2), I::LocalGet(2), I::End]);
        assert_eq!(record(Vec::new()), format!("{want:?}"));
        let passed = record(vec![I::LocalGet(1).into(), call("use", &[VTy::Ptr], None)]);
        assert!(passed.contains("CScratch") && passed.contains("F64Store"), "{passed}");
        // A part of a field is no field.
        let part = record(vec![
            I::LocalGet(1).into(),
            I::I32Load(mem_arg(8, 2)).into(),
            I::Drop.into(),
        ]);
        assert!(part.contains("CScratch"), "{part}");
    }

    #[test]
    fn a_record_result_needs_no_memory() {
        let pair = Arc::new(CAgg {
            size: 16,
            fields: vec![(0, VTy::F64), (8, VTy::F64)],
        });
        let agg = |n: usize| {
            Some(Arc::new(crate::Codegen::lower::CAggSig {
                params: vec![None; n],
                result: Some(pair.clone()),
                inputs: Vec::new(),
            }))
        };
        let mut make = job(
            "make",
            &[VTy::Ptr, VTy::F64],
            None,
            &[],
            wasm([
                I::LocalGet(0),
                I::LocalGet(1),
                I::F64Store(mem_arg(0, 3)),
                I::LocalGet(0),
                I::LocalGet(1),
                I::F64Store(mem_arg(8, 3)),
                I::End,
            ]),
        );
        make.agg = agg(2);
        let mut ops = vec![Op::CScratch(16), I::LocalSet(1).into()];
        ops.extend(wasm([I::LocalGet(1), I::LocalGet(0)]));
        ops.push(Op::CCall(Arc::new(CFn {
            name: "make".into(),
            params: vec![VTy::Ptr, VTy::F64].into(),
            result: None,
            agg: agg(2),
        })));
        ops.extend(wasm([I::LocalGet(1), I::F64Load(mem_arg(8, 3)), I::End]));
        let got = inlined(vec![make, job("f", &[VTy::F64], Some(VTy::F64), &[VTy::Ptr], ops)]);
        for memory in ["CScratch", "Store", "Load", "CCall"] {
            assert!(!got.contains(memory), "{got}");
        }
    }
}
