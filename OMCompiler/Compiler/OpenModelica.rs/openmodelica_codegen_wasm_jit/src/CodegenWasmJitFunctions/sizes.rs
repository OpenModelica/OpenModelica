//! Resizable arrays in the generated code: what depends on a size parameter is
//! read from the model's size table (`openmodelica_sim_meta::resize`). Each entry
//! a function uses is loaded once, in its prologue.
//!
//! The codegen passes a `SimData` offset around as a [`SimOff`]: plain, or tagged
//! with the table entry holding its non-constant part and the bytes past it, so
//! adding to a tagged offset stays within its entry.

use super::*;
use openmodelica_sim_meta::Sz;
use std::cell::RefCell;

#[derive(Default)]
struct SizeTable {
    entries: Vec<Sz>,
    index: HashMap<Sz, u32>,
    /// The tagged offsets the meta records, as `(entry, rel)`.
    meta_offs: Vec<(u32, u32)>,
    meta_index: HashMap<(u32, u32), u32>,
}

thread_local! {
    static TABLE: RefCell<Option<SizeTable>> = const { RefCell::new(None) };
}

/// Collects the size table of one model while alive.
pub(crate) struct SizeScope;

impl SizeScope {
    pub(crate) fn begin() -> SizeScope {
        TABLE.with(|t| *t.borrow_mut() = Some(SizeTable::default()));
        SizeScope
    }
}

impl Drop for SizeScope {
    fn drop(&mut self) {
        // A scope in a thread local outlives the table at thread exit.
        let _ = TABLE.try_with(|t| *t.borrow_mut() = None);
    }
}

fn entry(v: &Sz) -> Result<u32> {
    TABLE.with(|t| {
        let mut t = t.borrow_mut();
        let t = t.as_mut().ok_or("CodegenWasmJit: a resizable size outside a model")?;
        if let Some(&k) = t.index.get(v) {
            return Ok(k);
        }
        let k = u32::try_from(t.entries.len()).map_err(|_| "CodegenWasmJit: too many resizable sizes")?;
        t.entries.push(v.clone());
        t.index.insert(v.clone(), k);
        Ok(k)
    })
}

/// A `SimData` byte offset as the codegen holds it: below 2^31 when plain; when
/// tagged, bit 63, the table entry in bits 32..62 and the bytes past it below.
pub(crate) type SimOff = u64;

const DYN: SimOff = 1 << 63;

fn dyn_off(entry: u32, rel: u32) -> SimOff {
    DYN | (entry as u64) << 32 | rel as u64
}

/// `(entry, rel)` of a tagged offset, `None` for a plain one.
pub(crate) fn split_dyn(off: SimOff) -> Option<(u32, u32)> {
    (off & DYN != 0).then(|| (((off & !DYN) >> 32) as u32, off as u32))
}

pub(crate) fn is_dyn(off: SimOff) -> bool {
    off & DYN != 0
}

/// The `SimData` offset `off` as the codegen passes offsets around: plain if it is
/// a constant, else tagged with the table entry holding its non-constant part.
pub(crate) fn sim_offset(off: &Sz) -> Result<SimOff> {
    if let Some(c) = off.as_const() {
        return u32::try_from(c)
            .map(u64::from)
            .map_err(|_| "CodegenWasmJit: SimData offset out of range");
    }
    let (sym, c) = off.split_const();
    match u32::try_from(c) {
        Ok(c) if c <= i32::MAX as u32 => Ok(dyn_off(entry(&sym)?, c)),
        _ => Ok(dyn_off(entry(off)?, 0)),
    }
}

/// A plain offset as the `u32` it is, for an access that cannot be tagged.
pub(crate) fn plain_off(off: SimOff) -> Result<u32> {
    match is_dyn(off) {
        false => u32::try_from(off).map_err(|_| "CodegenWasmJit: SimData offset out of range"),
        true => Err("CodegenWasmJit: a runtime-sized offset where a constant one is needed"),
    }
}

/// Push the model's `time`.
pub(crate) fn emit_sim_time(ctx: &mut FnCtx) -> Result<()> {
    let rel = ctx.emit_sim_base(0)?;
    ctx.emit(we::Instruction::F64Load(mem_arg(rel, 3)));
    Ok(())
}

/// `off` as the meta records it ([`openmodelica_sim_meta::resize`]).
pub(crate) fn meta_off(off: SimOff) -> Result<u32> {
    let Some(pair) = split_dyn(off) else {
        return plain_off(off);
    };
    TABLE.with(|t| {
        let mut t = t.borrow_mut();
        let t = t.as_mut().ok_or("CodegenWasmJit: a resizable offset outside a model")?;
        let next = u32::try_from(t.meta_offs.len()).map_err(|_| "CodegenWasmJit: too many resizable offsets")?;
        let k = *t.meta_index.entry(pair).or_insert(next);
        if k == next {
            t.meta_offs.push(pair);
        }
        Ok(openmodelica_sim_meta::resize::dyn_off(k))
    })
}

/// The size `sim_offset` made `off` from.
pub(crate) fn off_sz(off: SimOff) -> Sz {
    match split_dyn(off) {
        None => Sz::lit(off as i64),
        Some((k, rel)) => {
            let base = TABLE.with(|t| t.borrow().as_ref().and_then(|t| t.entries.get(k as usize).cloned()));
            base.unwrap_or_default() + Sz::lit(rel as i64)
        }
    }
}

pub(crate) fn is_resizing() -> bool {
    TABLE.with(|t| t.borrow().is_some())
}

/// Locals of one function caching the table entries it reads.
#[derive(Default)]
pub(crate) struct SizeLocals {
    /// entry -> (`data + value` local, `value` local)
    by_entry: HashMap<u32, (Option<u32>, Option<u32>)>,
    /// A C model: (entry, region) -> local of the region's base plus the value.
    c_ptrs: HashMap<(u32, c_data::CRegion), u32>,
}

impl FnCtx {
    fn size_local(&mut self, k: u32, ptr: bool) -> u32 {
        let have = self.size_locals.by_entry.get(&k).copied().unwrap_or_default();
        let cur = if ptr { have.0 } else { have.1 };
        if let Some(l) = cur {
            return l;
        }
        let l = self.alloc_temp(WTy::I32);
        let e = self.size_locals.by_entry.entry(k).or_default();
        if ptr {
            e.0 = Some(l)
        } else {
            e.1 = Some(l)
        }
        l
    }

    /// Push the base address `off` is relative to and return the offset for the
    /// access's memarg: `data` and `off` itself, unless `off` is tagged.
    pub(crate) fn emit_sim_base(&mut self, off: SimOff) -> Result<u32> {
        let c = self.sim()?.c_data.clone();
        let Some((k, rel)) = split_dyn(off) else {
            let (region, rel) = c.resolve(plain_off(off)?)?;
            self.emit_c_base(region)?;
            return Ok(rel);
        };
        let (region, past) = c.resolve_dyn(rel)?;
        self.emit_tagged_base(k, region, past)
    }

    /// The base of a tagged offset `(k, ..)`: `region` plus the value of entry
    /// `k`, and `past` bytes after it.
    fn emit_tagged_base(&mut self, k: u32, region: c_data::CRegion, past: i64) -> Result<u32> {
        let l = match self.size_locals.c_ptrs.get(&(k, region)) {
            Some(l) => *l,
            None => {
                self.c_base_local(region)?;
                let l = self.alloc_temp(VTy::Ptr);
                self.size_locals.c_ptrs.insert((k, region), l);
                l
            }
        };
        self.emit(we::Instruction::LocalGet(l));
        match u32::try_from(past) {
            Ok(past) => Ok(past),
            Err(_) => {
                self.emit(we::Instruction::I32Const(past as i32));
                self.emit(we::Instruction::I32Add);
                Ok(0)
            }
        }
    }

    /// [`Self::emit_sim_base`] of a variable of `RealVars` or a parameter, in
    /// `old` instead of `RealVars`: the same positions in `localData[1]`.
    pub(crate) fn emit_sim_base_old(&mut self, off: SimOff) -> Result<(c_data::CRegion, u32)> {
        use c_data::CRegion;
        let c = self.sim()?.c_data.clone();
        let old = |region: CRegion| match region {
            CRegion::RealVars => Ok(CRegion::RealVarsOld),
            CRegion::RealParameter => Ok(region),
            _ => Err("CodegenWasmJit: linear system variable is not a Real variable"),
        };
        match split_dyn(off) {
            None => {
                let (region, rel) = c.resolve(plain_off(off)?)?;
                let region = old(region)?;
                self.emit_c_base(region)?;
                Ok((region, rel))
            }
            Some((k, rel)) => {
                let (region, past) = c.resolve_dyn(rel)?;
                let region = old(region)?;
                Ok((region, self.emit_tagged_base(k, region, past)?))
            }
        }
    }

    /// The generated function `mangled`, when native code calls it as C does.
    pub(crate) fn c_function(&self, mangled: &str) -> Option<Arc<HashMap<String, c_runtime::CFunction>>> {
        let functions = match (&self.native_fn, self.sim.as_ref().map(|s| &s.c_data)) {
            (Some(f), _) => f.functions.clone(),
            (None, Some(c)) => c.functions.clone(),
            (None, None) => return None,
        };
        functions.contains_key(mangled).then_some(functions)
    }

    pub(crate) fn emit_thread_data(&mut self) {
        self.emit(we::Instruction::LocalGet(self.thread_data));
    }

    /// `OMC_ERROR_CHECK`: leave an equation function, or go to `_return:` of a
    /// Modelica function.
    pub(crate) fn emit_error_check(&mut self) {
        use we::Instruction as I;
        if !self.checks.take() {
            return;
        }
        self.emit_thread_data();
        self.emit(I::I32Load(mem_arg(c_data::error_state(), 2)));
        match self.native_fn.as_ref().map(|f| f.return_level).or(self.c_return) {
            Some(level) => self.emit(I::BrIf(self.ctrl_depth - level)),
            None => {
                self.emit(I::If(we::BlockType::Empty));
                self.emit(I::Return);
                self.emit(I::End);
            }
        }
    }

    /// Push the base of a region of a C model's `DATA`.
    pub(crate) fn emit_c_base(&mut self, region: c_data::CRegion) -> Result<()> {
        let base = self.c_base_local(region)?;
        self.emit(we::Instruction::LocalGet(base));
        Ok(())
    }

    /// The local that [`Self::c_prologue`] loads the base of `region` into.
    fn c_base_local(&mut self, region: c_data::CRegion) -> Result<u32> {
        if let Some(l) = self.sim()?.c_bases.iter().find(|(r, _)| *r == region).map(|(_, l)| *l) {
            return Ok(l);
        }
        let l = self.alloc_temp(VTy::Ptr);
        let sim = self
            .sim
            .as_mut()
            .ok_or("CodegenWasmJit: sim context missing (internal error)")?;
        sim.c_bases.push((region, l));
        Ok(l)
    }

    /// A C model: the sizes and the region positions the body used, computed
    /// from the size parameters. Runs after [`Self::c_prologue`], which it can
    /// add region bases to.
    pub(crate) fn c_size_prologue(&mut self) -> Result<Vec<Op>> {
        use we::Instruction as I;
        let mut values: Vec<(u32, u32)> = self
            .size_locals
            .by_entry
            .iter()
            .filter_map(|(&k, &(_, v))| v.map(|v| (k, v)))
            .collect();
        if values.is_empty() && self.size_locals.c_ptrs.is_empty() {
            return Ok(Vec::new());
        }
        values.sort();
        let entries = TABLE.with(|t| t.borrow().as_ref().map(|t| t.entries.clone()).unwrap_or_default());
        let mut out = Vec::new();
        for (k, v) in values {
            let sz = entries
                .get(k as usize)
                .ok_or("CodegenNative: unknown size (internal error)")?;
            self.sz_ops(sz, &mut out)?;
            out.push(I::LocalSet(v).into());
        }
        let mut ptrs: Vec<_> = self.size_locals.c_ptrs.iter().map(|(&(k, r), &l)| (k, r, l)).collect();
        ptrs.sort_by_key(|(k, _, l)| (*k, *l));
        for (k, region, l) in ptrs {
            let base = self.c_base_local(region)?;
            let sz = entries
                .get(k as usize)
                .ok_or("CodegenNative: unknown size (internal error)")?;
            out.push(I::LocalGet(base).into());
            self.sz_ptr_ops(sz, &mut out)?;
            out.push(I::LocalSet(l).into());
        }
        Ok(out)
    }

    /// Add `v` bytes to the pointer on the stack. A monomial is an element
    /// count, which fits an `i32`; its bytes past 2 GiB need not.
    fn sz_ptr_ops(&mut self, v: &Sz, out: &mut Vec<Op>) -> Result<()> {
        use we::Instruction as I;
        let scale = |k: i64| {
            u32::try_from(k.unsigned_abs()).map_err(|_| "CodegenNative: size coefficient out of range (internal error)")
        };
        let (c, terms) = v.parts();
        for (atoms, k) in terms {
            for (n, atom) in atoms.iter().enumerate() {
                self.atom_ops(atom, out)?;
                if n > 0 {
                    out.push(I::I32Mul.into());
                }
            }
            if *k < 0 {
                out.extend([I::I32Const(-1), I::I32Mul].map(Op::from));
            }
            out.push(Op::PtrIndex(scale(*k)?));
        }
        if c != 0 {
            out.extend([I::I32Const(c.signum() as i32).into(), Op::PtrIndex(scale(c)?)]);
        }
        Ok(())
    }

    /// Push the value of `v` with the size parameters read from C.
    fn sz_ops(&mut self, v: &Sz, out: &mut Vec<Op>) -> Result<()> {
        use we::Instruction as I;
        let (c, terms) = v.parts();
        out.push(I::I32Const(c as i32).into());
        for (atoms, k) in terms {
            out.push(I::I32Const(*k as i32).into());
            for atom in atoms {
                self.atom_ops(atom, out)?;
                out.push(I::I32Mul.into());
            }
            out.push(I::I32Add.into());
        }
        Ok(())
    }

    /// Push the `i32` value of `atom` with the size parameters read from C.
    fn atom_ops(&mut self, atom: &openmodelica_sim_meta::sizes::Atom, out: &mut Vec<Op>) -> Result<()> {
        use openmodelica_sim_meta::sizes::Atom;
        use we::Instruction as I;
        match atom {
            Atom::Param(i) => {
                let cd = self.sim()?.c_data.clone();
                let (entry, derived) = cd
                    .size_params
                    .get(*i as usize)
                    .ok_or("CodegenNative: unknown size parameter (internal error)")?;
                match derived {
                    Some(e) => self.sz_ops(e, out)?,
                    None => {
                        use c_data::abi::STATIC_INTEGER_DATA;
                        let base = self.c_base_local(c_data::CRegion::IntegerParameterData)?;
                        let start = entry * c_layout::c_size::<STATIC_INTEGER_DATA>() as u32
                            + c_layout::c_offset!(STATIC_INTEGER_DATA, attribute.start.data) as u32;
                        out.extend([
                            I::LocalGet(base).into(),
                            Op::PtrLoad(start),
                            I::I32Load(mem_arg(0, 2)).into(),
                        ]);
                    }
                }
            }
            Atom::Align8(e) => {
                self.sz_ops(e, out)?;
                out.extend([I::I32Const(7), I::I32Add, I::I32Const(-8), I::I32And].map(Op::from));
            }
            // `Atom::eval`: a division by zero is 0.
            Atom::Div(a, b) => {
                let d = self.alloc_temp(WTy::I32);
                self.sz_ops(a, out)?;
                self.sz_ops(b, out)?;
                out.extend(
                    [
                        I::LocalTee(d),
                        I::LocalGet(d),
                        I::I32Eqz,
                        I::I32Or,
                        I::I32DivS,
                        I::I32Const(0),
                        I::LocalGet(d),
                        I::Select,
                    ]
                    .map(Op::from),
                );
            }
            Atom::Max(a, b) | Atom::Min(a, b) => {
                let (x, y) = (self.alloc_temp(WTy::I32), self.alloc_temp(WTy::I32));
                self.sz_ops(a, out)?;
                out.push(I::LocalSet(x).into());
                self.sz_ops(b, out)?;
                out.push(I::LocalSet(y).into());
                let cmp = if matches!(atom, Atom::Max(..)) {
                    I::I32GtS
                } else {
                    I::I32LtS
                };
                out.extend(
                    [
                        I::LocalGet(x),
                        I::LocalGet(y),
                        I::LocalGet(x),
                        I::LocalGet(y),
                        cmp,
                        I::Select,
                    ]
                    .map(Op::from),
                );
            }
        }
        Ok(())
    }

    /// The loads of the `DATA` region bases the body used, to run before it.
    pub(crate) fn c_prologue(&self) -> Vec<Op> {
        let mut out = Vec::new();
        for (region, local) in self.sim.iter().flat_map(|s| &s.c_bases) {
            out.push(we::Instruction::LocalGet(region.root()).into());
            out.extend(region.chain().into_iter().map(Op::PtrLoad));
            out.push(we::Instruction::LocalSet(*local).into());
        }
        out
    }

    /// Push the absolute address of `SimData` offset `off`.
    pub(crate) fn emit_sim_addr(&mut self, off: SimOff) -> Result<()> {
        let rel = self.emit_sim_base(off)?;
        if rel != 0 {
            self.emit(we::Instruction::I32Const(rel as i32));
            self.emit(we::Instruction::I32Add);
        }
        Ok(())
    }

    /// Push the i32 value of a size.
    pub(crate) fn emit_size(&mut self, v: &Sz) -> Result<()> {
        if let Some(c) = v.as_const() {
            self.emit(we::Instruction::I32Const(c as i32));
            return Ok(());
        }
        let k = entry(v)?;
        let l = self.size_local(k, false);
        self.emit(we::Instruction::LocalGet(l));
        Ok(())
    }
}
