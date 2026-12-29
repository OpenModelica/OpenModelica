//! Which `f64` values stay in the 16 registers of x64. Cranelift loads a value
//! that it spilled into a register for each use. A load right before an
//! operation becomes a memory operand of it, which needs no register.

use cranelift_codegen::Context;
use cranelift_codegen::cursor::{Cursor, FuncCursor};
use cranelift_codegen::entity::SecondaryMap;
use cranelift_codegen::ir::{self, Block, Inst, InstBuilder, Opcode, Value, types};
use cranelift_codegen::isa::CallConv;

use crate::Codegen::lower::HashMap;

/// The most values in registers: some are for copies and loads.
const REGISTERS: usize = 15;
/// The position of a use in another block.
const LATER: u32 = u32::MAX;
/// The most entries in the lists of live values, per instruction: the lists of a
/// function with many blocks can be quadratic.
const MOST_LIVE: usize = 8;

/// Whether `v` is an `f64` in a register: an operation reads a constant from memory.
fn in_register(dfg: &ir::DataFlowGraph, v: Value) -> bool {
    dfg.value_type(v) == types::F64
        && (dfg.value_def(v).inst()).is_none_or(|inst| dfg.insts[inst].opcode() != Opcode::F64const)
}

/// The `f64` values that are live between blocks.
struct Live {
    entry: SecondaryMap<Block, Vec<Value>>,
    exit: SecondaryMap<Block, Vec<Value>>,
}

fn liveness(ctx: &Context, blocks: &[Block]) -> Option<Live> {
    let dfg = &ctx.func.dfg;
    let layout = &ctx.func.layout;
    let mut live = Live {
        entry: SecondaryMap::new(),
        exit: SecondaryMap::new(),
    };
    // The blocks that use a value of another block.
    let mut users: Vec<(Value, Block)> = Vec::new();
    let mut left = 0;
    let mut last: SecondaryMap<Value, Option<Block>> = SecondaryMap::new();
    let home = |v: Value| match dfg.value_def(v) {
        ir::ValueDef::Result(inst, _) => layout.inst_block(inst),
        ir::ValueDef::Param(block, _) => Some(block),
        ir::ValueDef::Union(..) => None,
    };
    for block in blocks {
        for inst in layout.block_insts(*block) {
            left += MOST_LIVE;
            for v in dfg.inst_values(inst) {
                if in_register(dfg, v) && last[v] != Some(*block) && home(v) != Some(*block) {
                    last[v] = Some(*block);
                    users.push((v, *block));
                }
            }
        }
    }
    users.sort_by_key(|(v, _)| *v);
    let mut reached: SecondaryMap<Block, Option<Value>> = SecondaryMap::new();
    let mut leaves: SecondaryMap<Block, Option<Value>> = SecondaryMap::new();
    let mut todo = Vec::new();
    for (v, user) in users {
        todo.push(user);
        while let Some(block) = todo.pop() {
            if reached[block].replace(v) == Some(v) {
                continue;
            }
            left = left.checked_sub(1)?;
            live.entry[block].push(v);
            for pred in ctx.cfg.pred_iter(block) {
                if leaves[pred.block].replace(v) != Some(v) {
                    live.exit[pred.block].push(v);
                }
                if home(v) != Some(pred.block) {
                    todo.push(pred.block);
                }
            }
        }
    }
    Some(live)
}

/// Whether `inst` is a call that keeps no `f64` register.
fn clobbers(func: &ir::Function, inst: Inst) -> bool {
    func.dfg.insts[inst].opcode().is_call()
        && (func.dfg.call_signature(inst)).is_none_or(|s| func.dfg.signatures[s].call_conv != CallConv::PreserveAll)
}

/// The values that Cranelift counts as used more than once: also the operands of
/// such a value. A load for one of them does not become a memory operand.
pub(super) fn shared(func: &ir::Function, blocks: &[Block]) -> SecondaryMap<Value, bool> {
    let mut used: SecondaryMap<Value, bool> = SecondaryMap::new();
    let mut shared: SecondaryMap<Value, bool> = SecondaryMap::new();
    let mut todo: Vec<Value> = Vec::new();
    for block in blocks {
        for inst in func.layout.block_insts(*block) {
            for v in func.dfg.inst_values(inst) {
                if core::mem::replace(&mut used[v], true) {
                    todo.push(v);
                }
            }
        }
    }
    while let Some(v) = todo.pop() {
        if !core::mem::replace(&mut shared[v], true)
            && let Some(inst) = func.dfg.value_def(v).inst()
        {
            todo.extend(func.dfg.inst_values(inst));
        }
    }
    shared
}

/// The operand in memory that `inst` can read itself.
fn memory_operand(
    func: &ir::Function,
    inst: Inst,
    shared: &SecondaryMap<Value, bool>,
    in_memory: impl Fn(Value) -> bool,
) -> Option<Value> {
    let (first, constant) = match func.dfg.insts[inst].opcode() {
        Opcode::Fadd | Opcode::Fmul => (0, 1),
        Opcode::Fsub | Opcode::Fdiv => (1, 1),
        Opcode::Fma => (0, 2),
        _ => return None,
    };
    let args = func.dfg.inst_args(inst);
    if shared[func.dfg.first_result(inst)] || !in_register(&func.dfg, args[constant]) {
        return None;
    }
    let once = |v: &Value| args.iter().filter(|a| *a == v).count() == 1;
    args[first..].iter().rev().copied().find(|v| once(v) && in_memory(*v))
}

/// Move the values that do not fit in the registers to the stack: the one whose
/// next use is the farthest goes first, and all when a function is called. The
/// next use is not known in a loop, so a function with a loop stays as it is.
pub(super) fn spill(ctx: &mut Context, blocks: &[Block]) {
    ctx.compute_cfg();
    ctx.compute_domtree();
    ctx.compute_loop_analysis();
    if ctx.loop_analysis.loops().next().is_some() {
        return;
    }
    let Some(live) = liveness(ctx, blocks) else {
        return;
    };
    let func = &mut ctx.func;
    let shared = shared(func, blocks);
    let flags = ir::MemFlagsData::trusted();
    let slot = func.create_sized_stack_slot(ir::StackSlotData::new(ir::StackSlotKind::ExplicitSlot, 0, 3));
    let mut cells: SecondaryMap<Value, Option<i32>> = SecondaryMap::new();
    let mut spilled: Vec<Value> = Vec::new();
    for block in blocks {
        let cold = func.layout.is_cold(*block);
        // The positions of the uses, the next one last.
        let mut uses: HashMap<Value, Vec<u32>> = HashMap::default();
        for v in &live.exit[*block] {
            uses.insert(*v, vec![LATER]);
        }
        let insts: Vec<Inst> = func.layout.block_insts(*block).collect();
        for (n, inst) in insts.iter().enumerate().rev() {
            for v in func.dfg.inst_values(*inst) {
                if in_register(&func.dfg, v) {
                    let uses = uses.entry(v).or_default();
                    if uses.last() != Some(&(n as u32)) {
                        uses.push(n as u32);
                    }
                }
            }
        }
        let mut fit = |regs: &mut Vec<Value>,
                       uses: &HashMap<Value, Vec<u32>>,
                       most: usize,
                       cells: &mut SecondaryMap<Value, Option<i32>>| {
            while regs.len() > most {
                let next = |v: &Value| uses[v].last().copied().unwrap_or(0);
                let far = (0..regs.len()).max_by_key(|i| next(&regs[*i])).unwrap_or_default();
                let v = regs.swap_remove(far);
                if cells[v].is_none() {
                    cells[v] = Some(8 * spilled.len() as i32);
                    spilled.push(v);
                }
            }
        };
        let mut regs: Vec<Value> = (live.entry[*block].iter())
            .chain(func.dfg.block_params(*block))
            .copied()
            .filter(|v| cells[*v].is_none() && uses.contains_key(v))
            .collect();
        if !cold {
            fit(&mut regs, &uses, REGISTERS, &mut cells);
        }
        // The values that were loaded into a register again.
        let mut copies: HashMap<Value, Value> = HashMap::default();
        // An operand in memory has its address in a register.
        let mut base: Option<Value> = None;
        for (n, inst) in insts.into_iter().enumerate() {
            let mut used: Vec<Value> = func
                .dfg
                .inst_values(inst)
                .filter(|v| in_register(&func.dfg, *v))
                .collect();
            used.sort();
            used.dedup();
            let operand = memory_operand(func, inst, &shared, |v| cells[v].is_some() && !regs.contains(&v));
            // The load of the operand is right before the instruction.
            used.sort_by_key(|v| Some(*v) == operand);
            for v in used {
                let left = uses.entry(v).or_default();
                left.pop_if(|at| *at == n as u32);
                let more = left.last().is_some_and(|at| *at != LATER || cells[v].is_none());
                let mut now = copies.get(&v).copied();
                if !regs.contains(&v) {
                    let Some(at) = cells[v] else { continue };
                    let mut pos = FuncCursor::new(func).at_inst(inst);
                    let addr = match base {
                        Some(addr) if Some(v) == operand => addr,
                        _ => pos.ins().stack_addr(types::I64, slot, 0),
                    };
                    now = Some(pos.ins().load(types::F64, flags, addr, at));
                    if Some(v) == operand {
                        base = Some(addr);
                    } else if more {
                        copies.extend(now.map(|now| (v, now)));
                        regs.push(v);
                    }
                } else if !more {
                    regs.retain(|r| *r != v);
                }
                if let Some(now) = now {
                    func.dfg.map_inst_values(inst, |x| if x == v { now } else { x });
                }
            }
            if clobbers(func, inst) {
                base = None;
                if !cold {
                    fit(&mut regs, &uses, 0, &mut cells);
                }
            }
            let made = func.dfg.inst_results(inst).iter();
            regs.extend(made.filter(|v| uses.get(v).is_some_and(|u| !u.is_empty())));
            if !cold {
                fit(&mut regs, &uses, REGISTERS, &mut cells);
            }
        }
    }
    func.sized_stack_slots[slot].size = 8 * spilled.len() as u32;
    for (cell, v) in spilled.iter().enumerate() {
        let mut pos = match func.dfg.value_def(*v) {
            ir::ValueDef::Result(inst, _) => FuncCursor::new(func).after_inst(inst),
            ir::ValueDef::Param(block, _) => FuncCursor::new(func).at_first_insertion_point(block),
            ir::ValueDef::Union(..) => continue,
        };
        let addr = pos.ins().stack_addr(types::I64, slot, 0);
        pos.ins().store(flags, *v, addr, 8 * cell as i32);
    }
}

/// A fused multiply-add overwrites its first factor. If only the second is not
/// used again, swap them: that needs no copy.
pub(super) fn swap_factors(func: &mut ir::Function, blocks: &[Block]) {
    let layout = &func.layout;
    let mut shared: SecondaryMap<Value, bool> = SecondaryMap::new();
    let mut home: SecondaryMap<Value, Option<Block>> = SecondaryMap::new();
    for block in blocks {
        for inst in layout.block_insts(*block) {
            for v in func.dfg.inst_values(inst) {
                shared[v] |= home[v] != Some(*block);
            }
            for v in func.dfg.inst_results(inst) {
                home[*v] = Some(*block);
            }
        }
    }
    let mut later: SecondaryMap<Value, bool> = SecondaryMap::new();
    for block in blocks {
        let mut prev = func.layout.last_inst(*block);
        while let Some(inst) = prev {
            prev = func.layout.prev_inst(inst);
            if func.dfg.insts[inst].opcode() == Opcode::Fma {
                let factor = |v: Value| match func.dfg.value_def(v).inst().map(|i| func.dfg.insts[i]) {
                    Some(ir::InstructionData::Unary {
                        opcode: Opcode::Fneg,
                        arg,
                    }) => arg,
                    _ => v,
                };
                let lives = |v: Value| shared[factor(v)] || later[factor(v)];
                let args = func.dfg.inst_args(inst);
                let [x, y] = [args[0], args[1]];
                if lives(x) && !lives(y) {
                    func.dfg.inst_args_mut(inst)[..2].copy_from_slice(&[y, x]);
                }
            }
            for v in func.dfg.inst_values(inst) {
                later[v] = true;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use cranelift_codegen::ir::condcodes::IntCC;

    /// The function that `body` makes, its blocks in their order.
    fn function(body: impl FnOnce(&mut FuncCursor, Value, Value)) -> (Context, Vec<Block>) {
        let mut ctx = Context::new();
        let block = ctx.func.dfg.make_block();
        let [n, x] = [types::I64, types::F64].map(|t| {
            ctx.func.signature.params.push(ir::AbiParam::new(t));
            ctx.func.dfg.append_block_param(block, t)
        });
        let mut pos = FuncCursor::new(&mut ctx.func);
        pos.insert_block(block);
        body(&mut pos, n, x);
        let blocks = ctx.func.layout.blocks().collect();
        (ctx, blocks)
    }

    /// `count` values that are all live, and their sum.
    fn sum(pos: &mut FuncCursor, x: Value, count: usize) -> Value {
        let mut values = vec![x];
        for k in 1..count {
            values.push(pos.ins().fmul(values[k - 1], x));
        }
        let first = values.remove(0);
        values.into_iter().fold(first, |a, b| pos.ins().fadd(a, b))
    }

    /// The numbers of stores and loads after `spill`.
    fn moves((mut ctx, blocks): (Context, Vec<Block>)) -> (usize, usize) {
        spill(&mut ctx, &blocks);
        let flags = cranelift_codegen::settings::Flags::new(cranelift_codegen::settings::builder());
        cranelift_codegen::verify_function(&ctx.func, &flags).unwrap();
        let insts = blocks.iter().flat_map(|b| ctx.func.layout.block_insts(*b));
        let opcodes: Vec<Opcode> = insts.map(|i| ctx.func.dfg.insts[i].opcode()).collect();
        let count = |opcode| opcodes.iter().filter(|o| **o == opcode).count();
        (count(Opcode::Store), count(Opcode::Load))
    }

    #[test]
    fn values_that_do_not_fit_go_to_the_stack() {
        let straight = |count| {
            function(|pos, _, x| {
                sum(pos, x, count);
                pos.ins().return_(&[]);
            })
        };
        assert_eq!(moves(straight(REGISTERS)), (0, 0));
        let (stores, loads) = moves(straight(2 * REGISTERS));
        assert!(stores >= REGISTERS && loads == stores, "{stores} stores, {loads} loads");
    }

    #[test]
    fn a_function_with_a_loop_stays() {
        let counted = function(|pos, n, x| {
            let [body, end] = [(); 2].map(|_| pos.func.dfg.make_block());
            pos.ins().jump(body, &[]);
            pos.insert_block(body);
            sum(pos, x, 2 * REGISTERS);
            let more = pos.ins().icmp_imm_s(IntCC::NotEqual, n, 0);
            pos.ins().brif(more, body, &[], end, &[]);
            pos.insert_block(end);
            pos.ins().return_(&[]);
        });
        assert_eq!(moves(counted), (0, 0));
    }

    #[test]
    fn a_factor_that_is_used_again_comes_second() {
        let (mut ctx, blocks) = function(|pos, _, x| {
            let y = pos.ins().fadd(x, x);
            let z = pos.ins().fma(x, y, y);
            pos.ins().fma(z, x, x);
            pos.ins().return_(&[]);
        });
        swap_factors(&mut ctx.func, &blocks);
        let func = &ctx.func;
        let insts = func.layout.block_insts(blocks[0]);
        let fma: Vec<Inst> = insts.filter(|i| func.dfg.insts[*i].opcode() == Opcode::Fma).collect();
        let x = func.dfg.block_params(blocks[0])[1];
        assert!(fma.iter().all(|i| func.dfg.inst_args(*i)[1] == x));
    }
}
