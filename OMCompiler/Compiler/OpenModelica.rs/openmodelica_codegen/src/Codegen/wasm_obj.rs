//! wasm32 code for function bodies of `Op`s: the functions and data of a model
//! in one PIC side module (`dylink.0`) that links against the runtime module.
//!
//! A struct passes by value as clang's wasm32 C ABI does: a struct of one
//! scalar as that scalar, any other through a pointer to a copy, and a struct
//! result other than one scalar through a pointer in parameter 0.

use wasm_encoder as we;

use metamodelica::Result;

use super::native::{Def, Field};
use crate::Codegen::lower::{BUILTINS, CAgg, CAggSig, CArray, CFn, HashMap, Op, VTy, c_arrays, mem_arg};

const INTERNAL: &str = "Codegen: malformed function body (internal error)";
const UNSUPPORTED: &str = "Codegen: operation not lowered to wasm";

/// The global imports every module has, in this order.
const STACK_POINTER: u32 = 0;
const MEMORY_BASE: u32 = 1;
const TABLE_BASE: u32 = 2;
const FIXED_GLOBALS: u32 = 3;

/// An instruction with a symbol, whose index is known when the module is done.
enum Ins {
    W(we::Instruction<'static>),
    Call(u32),
    /// The address of a data symbol.
    Data(u32),
    /// The table index of a function symbol.
    Func(u32),
    /// The end of the body at this depth of blocks.
    Return(u32),
    /// `__memory_base`, from a global of the module: an imported one costs a
    /// second load.
    MemoryBase,
}

/// What a struct in data points at, set when the module is placed.
enum Reloc {
    Func(u32),
    Data(u32),
    Const(u32),
}

struct Defined {
    sym: u32,
    ty: u32,
    locals: Vec<we::ValType>,
    body: Vec<Ins>,
}

pub(crate) struct WasmModule {
    types: Vec<(Vec<we::ValType>, Vec<we::ValType>)>,
    type_index: HashMap<(Vec<we::ValType>, Vec<we::ValType>), u32>,
    syms: Vec<String>,
    sym_index: HashMap<String, u32>,
    /// The type of each function symbol a call names.
    called: HashMap<u32, u32>,
    data_used: Vec<u32>,
    func_used: Vec<u32>,
    /// The functions other modules call by name; the rest are not exported, as
    /// a module's exports are limited in size.
    exported: Vec<u32>,
    defined: Vec<Defined>,
    defined_index: HashMap<u32, usize>,
    data: Vec<u8>,
    consts: HashMap<(Vec<u8>, u32), u32>,
    arrays: HashMap<std::sync::Arc<CArray>, u32>,
    statics: HashMap<u32, u32>,
    data_syms: HashMap<u32, u32>,
    relocs: Vec<(u32, Reloc)>,
    /// The type of the runtime's `__c_longjmp` tag, imported when a helper
    /// passes a longjmp on.
    longjmp_tag: Option<u32>,
}

fn val(v: VTy) -> we::ValType {
    v.val()
}

fn vsize(v: VTy) -> u32 {
    match v {
        VTy::F64 => 8,
        VTy::I32 | VTy::Ptr => 4,
    }
}

fn load(v: VTy, off: u32) -> we::Instruction<'static> {
    match v {
        VTy::F64 => we::Instruction::F64Load(mem_arg(off, 3)),
        VTy::I32 | VTy::Ptr => we::Instruction::I32Load(mem_arg(off, 2)),
    }
}

fn store(v: VTy, off: u32) -> we::Instruction<'static> {
    match v {
        VTy::F64 => we::Instruction::F64Store(mem_arg(off, 3)),
        VTy::I32 | VTy::Ptr => we::Instruction::I32Store(mem_arg(off, 2)),
    }
}

/// The scalar of a struct that passes as one.
fn single(agg: &CAgg) -> Option<VTy> {
    match agg.fields.as_slice() {
        [(0, v)] if vsize(*v) == agg.size => Some(*v),
        _ => None,
    }
}

#[derive(Clone, Copy)]
enum Pass {
    Scalar,
    Single(VTy),
    /// A pointer to a copy of this many bytes.
    Copy(u32),
    /// The address of a struct result of one scalar: no parameter.
    Hidden(VTy),
}

struct Abi {
    params: Vec<we::ValType>,
    results: Vec<we::ValType>,
    pass: Vec<Pass>,
    /// The scalar of a struct result of one.
    single_result: Option<VTy>,
}

fn c_abi(params: &[VTy], result: Option<VTy>, agg: Option<&CAggSig>) -> Abi {
    let mut abi = Abi {
        params: Vec::with_capacity(params.len()),
        results: Vec::new(),
        pass: Vec::with_capacity(params.len()),
        single_result: None,
    };
    let struct_result = agg.and_then(|a| a.result.as_deref());
    match struct_result {
        Some(r) => abi.single_result = single(r),
        None => abi.results.extend(result.map(val)),
    }
    for (i, p) in params.iter().enumerate() {
        if i == 0 && struct_result.is_some() {
            match abi.single_result {
                Some(v) => {
                    abi.pass.push(Pass::Hidden(v));
                    abi.results.push(val(v));
                }
                None => {
                    abi.params.push(we::ValType::I32);
                    abi.pass.push(Pass::Scalar);
                }
            }
            continue;
        }
        match agg.and_then(|a| a.params.get(i)).and_then(|s| s.as_deref()) {
            None => {
                abi.params.push(val(*p));
                abi.pass.push(Pass::Scalar);
            }
            Some(s) => match single(s) {
                Some(v) => {
                    abi.params.push(val(v));
                    abi.pass.push(Pass::Single(v));
                }
                None => {
                    abi.params.push(we::ValType::I32);
                    abi.pass.push(Pass::Copy(s.size));
                }
            },
        }
    }
    abi
}

impl WasmModule {
    pub(crate) fn new() -> Self {
        WasmModule {
            types: Vec::new(),
            type_index: HashMap::default(),
            syms: Vec::new(),
            sym_index: HashMap::default(),
            called: HashMap::default(),
            data_used: Vec::new(),
            func_used: Vec::new(),
            exported: Vec::new(),
            defined: Vec::new(),
            defined_index: HashMap::default(),
            data: Vec::new(),
            consts: HashMap::default(),
            arrays: HashMap::default(),
            statics: HashMap::default(),
            data_syms: HashMap::default(),
            relocs: Vec::new(),
            longjmp_tag: None,
        }
    }

    fn ty(&mut self, params: Vec<we::ValType>, results: Vec<we::ValType>) -> u32 {
        let key = (params, results);
        if let Some(t) = self.type_index.get(&key) {
            return *t;
        }
        let t = self.types.len() as u32;
        self.types.push(key.clone());
        self.type_index.insert(key, t);
        t
    }

    fn sym(&mut self, name: &str) -> u32 {
        if let Some(s) = self.sym_index.get(name) {
            return *s;
        }
        let s = self.syms.len() as u32;
        self.syms.push(name.to_string());
        self.sym_index.insert(name.to_string(), s);
        s
    }

    fn alloc(&mut self, size: u32, align: u32) -> u32 {
        let off = (self.data.len() as u32).next_multiple_of(align.max(1));
        self.data.resize((off + size) as usize, 0);
        off
    }

    fn constant(&mut self, bytes: Vec<u8>, align: u32) -> u32 {
        if let Some(off) = self.consts.get(&(bytes.clone(), align)) {
            return *off;
        }
        let off = self.alloc(bytes.len() as u32, align);
        self.data[off as usize..off as usize + bytes.len()].copy_from_slice(&bytes);
        self.consts.insert((bytes, align), off);
        off
    }

    /// The read-only `base_array_t` of a constant array, made once for a module.
    fn array(&mut self, a: &std::sync::Arc<CArray>) -> u32 {
        if let Some(off) = self.arrays.get(a) {
            return *off;
        }
        let off = self.alloc(c_arrays::base_array_size(), 8);
        self.data[off as usize..off as usize + 4].copy_from_slice(&a.ndims.to_le_bytes());
        for (field, bytes, at) in a.addresses() {
            let c = self.constant(bytes.to_vec(), 8);
            self.relocs.push((off + field, Reloc::Const(c + at)));
        }
        self.arrays.insert(a.clone(), off);
        off
    }

    pub(crate) fn export(&mut self, name: &str) {
        let s = self.sym(name);
        self.exported.push(s);
    }

    /// Define the functions, all or none.
    pub(crate) fn define(&mut self, functions: &[Def]) -> Result<()> {
        let mut built = Vec::with_capacity(functions.len());
        for f in functions {
            let sym = self.sym(f.name);
            if self.defined_index.contains_key(&sym) {
                return Err("Codegen: duplicate function");
            }
            built.push(FnBuilder::translate(self, sym, f)?);
        }
        for d in built {
            self.defined_index.insert(d.sym, self.defined.len());
            self.defined.push(d);
        }
        Ok(())
    }

    pub(crate) fn define_struct(
        &mut self,
        name: &str,
        size: usize,
        fields: &[(usize, Field)],
        _writable: bool,
    ) -> Result<()> {
        let sym = self.sym(name);
        if self.data_syms.contains_key(&sym) {
            return Err("Codegen: duplicate data symbol");
        }
        let off = self.alloc(size.max(1) as u32, 8);
        for (at, field) in fields {
            let at = off + *at as u32;
            match field {
                Field::I32(v) => self.data[at as usize..at as usize + 4].copy_from_slice(&v.to_le_bytes()),
                Field::Function(f) => {
                    let s = self.sym(&f.name);
                    self.func_used.push(s);
                    self.relocs.push((at, Reloc::Func(s)));
                }
                Field::Symbol(name) => {
                    let s = self.sym(name);
                    self.data_used.push(s);
                    self.relocs.push((at, Reloc::Data(s)));
                }
                Field::Bytes(bytes, align) => {
                    let c = self.constant(bytes.clone(), *align as u32);
                    self.relocs.push((at, Reloc::Const(c)));
                }
            }
        }
        self.data_syms.insert(sym, off);
        Ok(())
    }

    /// The module, with `dylink.0`.
    pub(crate) fn finish(mut self) -> Result<Vec<u8>> {
        use we::Instruction as I;
        self.define_helpers();
        let n_defined = self.defined.len() as u32;
        // Function imports: called, not defined.
        let mut func_imports: Vec<(u32, u32)> = self
            .called
            .iter()
            .filter(|(s, _)| !self.defined_index.contains_key(s))
            .map(|(s, t)| (*s, *t))
            .collect();
        func_imports.sort_unstable();
        let n_imports = func_imports.len() as u32;
        let mut func_index: HashMap<u32, u32> = HashMap::default();
        for (k, (s, _)) in func_imports.iter().enumerate() {
            func_index.insert(*s, k as u32);
        }
        for (k, d) in self.defined.iter().enumerate() {
            func_index.insert(d.sym, n_imports + k as u32);
        }
        // `GOT.mem` for data that is not here, `GOT.func` for the address of a
        // function that is not here; the module's own are in its table slots.
        let mut got_mem: Vec<u32> = self
            .data_used
            .iter()
            .copied()
            .filter(|s| !self.data_syms.contains_key(s))
            .collect();
        got_mem.sort_unstable();
        got_mem.dedup();
        let mut addressed = self.func_used.clone();
        addressed.sort_unstable();
        addressed.dedup();
        let (own, got_func): (Vec<u32>, Vec<u32>) =
            addressed.into_iter().partition(|s| self.defined_index.contains_key(s));
        let slot: HashMap<u32, u32> = own.iter().enumerate().map(|(k, s)| (*s, k as u32)).collect();
        let mut global_index: HashMap<(bool, u32), u32> = HashMap::default();
        for (k, s) in got_mem.iter().enumerate() {
            global_index.insert((false, *s), FIXED_GLOBALS + k as u32);
        }
        for (k, s) in got_func.iter().enumerate() {
            global_index.insert((true, *s), FIXED_GLOBALS + got_mem.len() as u32 + k as u32);
        }
        let n_global_imports = FIXED_GLOBALS + (got_mem.len() + got_func.len()) as u32;

        let relocs_ty = self.ty(Vec::new(), Vec::new());
        let mut types = we::TypeSection::new();
        for (p, r) in &self.types {
            types.ty().function(p.iter().copied(), r.iter().copied());
        }

        let mut imports = we::ImportSection::new();
        imports.import(
            "env",
            "memory",
            we::MemoryType {
                minimum: 0,
                maximum: None,
                memory64: false,
                shared: false,
                page_size_log2: None,
            },
        );
        imports.import(
            "env",
            "__indirect_function_table",
            we::TableType {
                element_type: we::RefType::FUNCREF,
                table64: false,
                minimum: 0,
                maximum: None,
                shared: false,
            },
        );
        let global = |mutable| we::GlobalType {
            val_type: we::ValType::I32,
            mutable,
            shared: false,
        };
        imports.import("env", "__stack_pointer", global(true));
        imports.import("env", "__memory_base", global(false));
        imports.import("env", "__table_base", global(false));
        for s in &got_mem {
            imports.import("GOT.mem", &self.syms[*s as usize], global(true));
        }
        for s in &got_func {
            imports.import("GOT.func", &self.syms[*s as usize], global(true));
        }
        for (s, t) in &func_imports {
            imports.import("env", &self.syms[*s as usize], we::EntityType::Function(*t));
        }
        if let Some(t) = self.longjmp_tag {
            imports.import(
                "env",
                "__c_longjmp",
                we::EntityType::Tag(we::TagType {
                    kind: we::TagKind::Exception,
                    func_type_idx: t,
                }),
            );
        }

        let mut functions = we::FunctionSection::new();
        for d in &self.defined {
            functions.function(d.ty);
        }
        functions.function(relocs_ty);

        let memory_base = n_global_imports;
        let data_addr = |s: u32, out: &mut Vec<we::Instruction<'static>>| match self.data_syms.get(&s) {
            Some(off) => {
                out.push(I::GlobalGet(memory_base));
                out.push(I::I32Const(*off as i32));
                out.push(I::I32Add);
            }
            None => out.push(I::GlobalGet(global_index[&(false, s)])),
        };
        let func_addr = |s: u32, out: &mut Vec<we::Instruction<'static>>| match slot.get(&s) {
            Some(k) => {
                out.push(I::GlobalGet(TABLE_BASE));
                out.push(I::I32Const(*k as i32));
                out.push(I::I32Add);
            }
            None => out.push(I::GlobalGet(global_index[&(true, s)])),
        };

        let mut code = we::CodeSection::new();
        let mut scratch = Vec::new();
        // Every `if` after a `nop` (the codegen's cold-branch marker) as not taken,
        // so the compiler moves its body out of the hot path.
        let mut hints = we::BranchHints::new();
        for (k, d) in self.defined.iter().enumerate() {
            let mut f = we::Function::new_with_locals_types(d.locals.iter().copied());
            let mut cold = Vec::new();
            let mut after_nop = false;
            for ins in &d.body {
                scratch.clear();
                let nop = matches!(ins, Ins::W(I::Nop));
                if after_nop && matches!(ins, Ins::W(I::If(_))) {
                    cold.push(we::BranchHint {
                        branch_func_offset: f.byte_len() as u32,
                        branch_hint_value: 0,
                    });
                }
                after_nop = nop;
                match ins {
                    Ins::W(i) => {
                        f.instruction(i);
                        continue;
                    }
                    Ins::Call(s) => scratch.push(I::Call(func_index[s])),
                    Ins::Data(s) => data_addr(*s, &mut scratch),
                    Ins::Func(s) => func_addr(*s, &mut scratch),
                    Ins::MemoryBase => scratch.push(I::GlobalGet(memory_base)),
                    Ins::Return(_) => return Err(INTERNAL),
                }
                for i in &scratch {
                    f.instruction(i);
                }
            }
            code.function(&f);
            if !cold.is_empty() {
                hints.function_hints(n_imports + k as u32, cold);
            }
        }
        // A relocation against a base of this module goes in a table in its data,
        // which a loop applies; one through the GOT gets its own store.
        let (mut by_memory, mut by_table, mut by_got) = (Vec::new(), Vec::new(), Vec::new());
        for (at, r) in &self.relocs {
            match r {
                Reloc::Const(off) => by_memory.push((*at, *off)),
                Reloc::Data(s) => match self.data_syms.get(s) {
                    Some(off) => by_memory.push((*at, *off)),
                    None => by_got.push((*at, global_index[&(false, *s)])),
                },
                Reloc::Func(s) => match slot.get(s) {
                    Some(k) => by_table.push((*at, *k)),
                    None => by_got.push((*at, global_index[&(true, *s)])),
                },
            }
        }
        let (p, end) = (0, 1);
        let mut f = we::Function::new([(2, we::ValType::I32)]);
        for (pairs, base) in [(&by_memory, MEMORY_BASE), (&by_table, TABLE_BASE)] {
            if pairs.is_empty() {
                continue;
            }
            let start = (self.data.len() as u32).next_multiple_of(4);
            self.data.resize(start as usize, 0);
            for (at, v) in pairs {
                self.data.extend_from_slice(&at.to_le_bytes());
                self.data.extend_from_slice(&v.to_le_bytes());
            }
            for (local, off) in [(p, start), (end, start + 8 * pairs.len() as u32)] {
                f.instruction(&I::GlobalGet(MEMORY_BASE));
                f.instruction(&I::I32Const(off as i32));
                f.instruction(&I::I32Add);
                f.instruction(&I::LocalSet(local));
            }
            for i in [
                I::Block(we::BlockType::Empty),
                I::Loop(we::BlockType::Empty),
                I::LocalGet(p),
                I::LocalGet(end),
                I::I32GeU,
                I::BrIf(1),
                I::GlobalGet(MEMORY_BASE),
                I::LocalGet(p),
                I::I32Load(mem_arg(0, 2)),
                I::I32Add,
                I::GlobalGet(base),
                I::LocalGet(p),
                I::I32Load(mem_arg(4, 2)),
                I::I32Add,
                I::I32Store(mem_arg(0, 2)),
                I::LocalGet(p),
                I::I32Const(8),
                I::I32Add,
                I::LocalSet(p),
                I::Br(0),
                I::End,
                I::End,
            ] {
                f.instruction(&i);
            }
        }
        for (at, g) in &by_got {
            f.instruction(&I::GlobalGet(MEMORY_BASE));
            f.instruction(&I::GlobalGet(*g));
            f.instruction(&I::I32Store(mem_arg(*at, 2)));
        }
        f.instruction(&I::End);
        code.function(&f);

        let mut globals = we::GlobalSection::new();
        let mut exports = we::ExportSection::new();
        let exported: std::collections::HashSet<u32> = self.exported.iter().copied().collect();
        for (k, d) in self.defined.iter().enumerate() {
            if exported.contains(&d.sym) {
                exports.export(&self.syms[d.sym as usize], we::ExportKind::Func, n_imports + k as u32);
            }
        }
        exports.export("__wasm_apply_data_relocs", we::ExportKind::Func, n_imports + n_defined);
        globals.global(global(false), &we::ConstExpr::global_get(MEMORY_BASE));
        let mut data_syms: Vec<(u32, u32)> = self.data_syms.iter().map(|(s, o)| (*s, *o)).collect();
        data_syms.sort_unstable();
        for (k, (s, off)) in data_syms.iter().enumerate() {
            globals.global(global(false), &we::ConstExpr::i32_const(*off as i32));
            exports.export(
                &self.syms[*s as usize],
                we::ExportKind::Global,
                memory_base + 1 + k as u32,
            );
        }

        let mut data = we::DataSection::new();
        if !self.data.is_empty() {
            data.active(0, &we::ConstExpr::global_get(MEMORY_BASE), self.data.iter().copied());
        }

        let mut m = we::Module::new();
        m.section(&types)
            .section(&imports)
            .section(&functions)
            .section(&globals)
            .section(&exports);
        if !own.is_empty() {
            let mut elements = we::ElementSection::new();
            let funcs: Vec<u32> = own.iter().map(|s| func_index[s]).collect();
            elements.active(
                None,
                &we::ConstExpr::global_get(TABLE_BASE),
                we::Elements::Functions(funcs.into()),
            );
            m.section(&elements);
        }
        m.section(&code);
        if !self.data.is_empty() {
            m.section(&data);
        }
        if !hints.is_empty() {
            m.section(&hints);
        }
        Ok(add_dylink0_sized(
            &m.finish(),
            self.data.len() as u32,
            3,
            own.len() as u32,
        ))
    }
}

/// `omc_rc_release_inline` of the pointer in local `p` (gc/omc_rc.h): a count
/// of -1 is immortal, `omc_rc_free` takes the block when it reaches 0.
fn rc_release(body: &mut Vec<Ins>, p: u32, h: u32, v: u32, free: u32) {
    use we::Instruction as I;
    body.extend(
        [
            I::LocalGet(p),
            I::If(we::BlockType::Empty),
            I::LocalGet(p),
            I::I32Const(4),
            I::I32Sub,
            I::LocalTee(h),
            I::I32Load(mem_arg(0, 2)),
            I::LocalTee(v),
            I::I32Const(-1),
            I::I32Ne,
            I::If(we::BlockType::Empty),
            I::LocalGet(h),
            I::LocalGet(v),
            I::I32Const(1),
            I::I32Sub,
            I::LocalTee(v),
            I::I32Store(mem_arg(0, 2)),
            I::LocalGet(v),
            I::I32Eqz,
            I::If(we::BlockType::Empty),
            I::LocalGet(h),
        ]
        .map(Ins::W),
    );
    body.push(Ins::Call(free));
    body.extend([I::End, I::End, I::End].map(Ins::W));
}

/// `omc_rc_retain_inline` of the pointer in local `p`.
fn rc_retain(body: &mut Vec<Ins>, p: u32, h: u32, v: u32) {
    use we::Instruction as I;
    body.extend(
        [
            I::LocalGet(p),
            I::If(we::BlockType::Empty),
            I::LocalGet(p),
            I::I32Const(4),
            I::I32Sub,
            I::LocalTee(h),
            I::I32Load(mem_arg(0, 2)),
            I::LocalTee(v),
            I::I32Const(-1),
            I::I32Ne,
            I::If(we::BlockType::Empty),
            I::LocalGet(h),
            I::LocalGet(v),
            I::I32Const(1),
            I::I32Add,
            I::I32Store(mem_arg(0, 2)),
            I::End,
            I::End,
        ]
        .map(Ins::W),
    );
}

impl WasmModule {
    /// The reference counting of arrays and Strings of the C runtime, in the
    /// module for the engine to inline: in the runtime each is a call across
    /// modules.
    /// `int omc_ext_try(void (*body)(void*, void*), void *td, void *frame)`: 1 if
    /// `body(td, frame)` ended with an exception. A longjmp of the runtime (a
    /// `ModelicaError` inside) is passed on.
    fn define_ext_try(&mut self) {
        use we::Instruction as I;
        let Some(&sym) = self.sym_index.get("omc_ext_try") else {
            return;
        };
        let Some(&ty) = self.called.get(&sym) else { return };
        if self.defined_index.contains_key(&sym) {
            return;
        }
        let body_ty = self.ty(vec![we::ValType::I32; 2], Vec::new());
        self.longjmp_tag = Some(self.ty(vec![we::ValType::I32], Vec::new()));
        let catches = vec![we::Catch::One { tag: 0, label: 1 }, we::Catch::All { label: 0 }];
        let body: Vec<Ins> = [
            I::Block(we::BlockType::Result(we::ValType::I32)),
            I::Block(we::BlockType::Empty),
            I::TryTable(we::BlockType::Empty, catches.into()),
            I::LocalGet(1),
            I::LocalGet(2),
            I::LocalGet(0),
            I::CallIndirect {
                type_index: body_ty,
                table_index: 0,
            },
            I::I32Const(0),
            I::Return,
            I::End,
            I::Unreachable,
            I::End,
            I::I32Const(1),
            I::Return,
            I::End,
            I::Throw(0),
            I::End,
        ]
        .map(Ins::W)
        .into();
        self.defined_index.insert(sym, self.defined.len());
        self.defined.push(Defined {
            sym,
            ty,
            locals: Vec::new(),
            body,
        });
    }

    fn define_helpers(&mut self) {
        self.define_ext_try();
        use crate::Codegen::lower::c_data::abi;
        use crate::Codegen::lower::c_layout::{WASM32_LAYOUTS, c_offset, with_target};
        use we::Instruction as I;
        let (dim_size, data, owns_data) = with_target(&WASM32_LAYOUTS, || {
            (
                c_offset!(abi::base_array_t, dim_size) as u32,
                c_offset!(abi::base_array_t, data) as u32,
                c_offset!(abi::base_array_t, owns_data) as u32,
            )
        });
        let i32s = |n: usize| vec![we::ValType::I32; n];
        let free_ty = self.ty(i32s(1), Vec::new());
        let free = self.sym("omc_rc_free");
        if self.called.get(&free).is_some_and(|t| *t != free_ty) {
            return;
        }
        for name in [
            "omc_array_release",
            "omc_array_retain",
            "omc_rc_release",
            "omc_rc_retain",
        ] {
            let Some(&sym) = self.sym_index.get(name) else { continue };
            let Some(&ty) = self.called.get(&sym) else { continue };
            if self.defined_index.contains_key(&sym) {
                continue;
            }
            let (params, results) = self.types[ty as usize].clone();
            let returns_ptr = results == i32s(1);
            if params != i32s(1) || !(results.is_empty() || name == "omc_rc_retain" && returns_ptr) {
                continue;
            }
            // Parameter 0, then the pointer, the header and the count.
            let (a, p, h, v) = (0, 1, 2, 3);
            let mut body = Vec::new();
            match name {
                "omc_array_release" => {
                    body.extend([I::Block(we::BlockType::Empty), I::LocalGet(a), I::I32Eqz, I::BrIf(0)].map(Ins::W));
                    body.extend([I::LocalGet(a), I::I32Load(mem_arg(dim_size, 2)), I::LocalSet(p)].map(Ins::W));
                    rc_release(&mut body, p, h, v, free);
                    body.extend(
                        [
                            I::LocalGet(a),
                            I::I32Load(mem_arg(owns_data, 2)),
                            I::If(we::BlockType::Empty),
                            I::LocalGet(a),
                            I::I32Load(mem_arg(data, 2)),
                            I::LocalSet(p),
                        ]
                        .map(Ins::W),
                    );
                    rc_release(&mut body, p, h, v, free);
                    body.push(Ins::W(I::End));
                    for off in [data, dim_size, 0, owns_data] {
                        body.extend([I::LocalGet(a), I::I32Const(0), I::I32Store(mem_arg(off, 2))].map(Ins::W));
                    }
                    body.push(Ins::W(I::End));
                }
                "omc_array_retain" => {
                    body.extend(
                        [
                            I::Block(we::BlockType::Empty),
                            I::LocalGet(a),
                            I::I32Eqz,
                            I::BrIf(0),
                            I::LocalGet(a),
                            I::I32Load(mem_arg(owns_data, 2)),
                            I::If(we::BlockType::Empty),
                            I::LocalGet(a),
                            I::I32Load(mem_arg(data, 2)),
                            I::LocalSet(p),
                        ]
                        .map(Ins::W),
                    );
                    rc_retain(&mut body, p, h, v);
                    body.extend([I::End, I::LocalGet(a), I::I32Load(mem_arg(dim_size, 2)), I::LocalSet(p)].map(Ins::W));
                    rc_retain(&mut body, p, h, v);
                    body.push(Ins::W(I::End));
                }
                "omc_rc_release" => {
                    body.extend([I::LocalGet(a), I::LocalSet(p)].map(Ins::W));
                    rc_release(&mut body, p, h, v, free);
                }
                _ => {
                    body.extend([I::LocalGet(a), I::LocalSet(p)].map(Ins::W));
                    rc_retain(&mut body, p, h, v);
                    if returns_ptr {
                        body.push(Ins::W(I::LocalGet(a)));
                    }
                }
            }
            body.push(Ins::W(I::End));
            self.called.insert(free, free_ty);
            self.defined_index.insert(sym, self.defined.len());
            self.defined.push(Defined {
                sym,
                ty,
                locals: i32s(3),
                body,
            });
        }
    }
}

/// The translation of one function body.
struct FnBuilder<'m> {
    m: &'m mut WasmModule,
    n_params: u32,
    locals: Vec<we::ValType>,
    /// The wasm local of each local of the body.
    map: Vec<u32>,
    body: Vec<Ins>,
    frame: u32,
    fp: Option<u32>,
    /// The blocks open, the body's own included.
    depth: u32,
    free: HashMap<we::ValType, Vec<u32>>,
}

impl FnBuilder<'_> {
    fn translate(m: &mut WasmModule, sym: u32, f: &Def) -> Result<Defined> {
        use we::Instruction as I;
        let abi = c_abi(f.params, f.result, f.agg);
        let ty = m.ty(abi.params.clone(), abi.results.clone());
        let mut b = FnBuilder {
            m,
            n_params: abi.params.len() as u32,
            locals: Vec::new(),
            map: Vec::with_capacity(f.params.len() + f.locals.len()),
            body: Vec::with_capacity(f.ops.len() + 8),
            frame: 0,
            fp: None,
            depth: 1,
            free: HashMap::default(),
        };
        // Spills of the parameters that arrive as a scalar but are a struct here.
        let mut spills = Vec::new();
        let mut next = 0;
        for pass in &abi.pass {
            match pass {
                Pass::Scalar | Pass::Copy(_) => {
                    b.map.push(next);
                    next += 1;
                }
                Pass::Single(v) => {
                    let local = b.local(we::ValType::I32);
                    let slot = b.slot(vsize(*v));
                    spills.push((Some(next), *v, slot, local));
                    b.map.push(local);
                    next += 1;
                }
                Pass::Hidden(v) => {
                    let local = b.local(we::ValType::I32);
                    let slot = b.slot(vsize(*v));
                    spills.push((None, *v, slot, local));
                    b.map.push(local);
                }
            }
        }
        for l in f.locals {
            let local = b.local(val(*l));
            b.map.push(local);
        }
        for op in f.ops {
            b.op(op)?;
        }
        if b.depth != 0 {
            return Err(INTERNAL);
        }
        let frame = b.frame.next_multiple_of(16);
        let outer = frame != 0 || abi.single_result.is_some();
        let mut body = Vec::with_capacity(b.body.len() + 16);
        if let Some(fp) = b.fp {
            body.extend(
                [
                    I::GlobalGet(STACK_POINTER),
                    I::I32Const(frame as i32),
                    I::I32Sub,
                    I::LocalTee(fp),
                    I::GlobalSet(STACK_POINTER),
                ]
                .map(Ins::W),
            );
            for (param, v, slot, local) in &spills {
                if let Some(p) = param {
                    body.extend([I::LocalGet(fp), I::LocalGet(*p), store(*v, *slot)].map(Ins::W));
                }
                body.extend(
                    [
                        I::LocalGet(fp),
                        I::I32Const(*slot as i32),
                        I::I32Add,
                        I::LocalSet(*local),
                    ]
                    .map(Ins::W),
                );
            }
        }
        if outer {
            let bt = match abi.single_result {
                Some(_) => we::BlockType::Empty,
                None => abi
                    .results
                    .first()
                    .map_or(we::BlockType::Empty, |t| we::BlockType::Result(*t)),
            };
            body.push(Ins::W(I::Block(bt)));
        }
        for ins in b.body {
            body.push(match ins {
                Ins::Return(depth) if outer => Ins::W(I::Br(depth)),
                Ins::Return(_) => Ins::W(I::Return),
                other => other,
            });
        }
        if outer {
            if let Some(v) = abi.single_result {
                body.extend([I::LocalGet(b.map[0]), load(v, 0)].map(Ins::W));
            }
            if let Some(fp) = b.fp {
                body.extend(
                    [
                        I::LocalGet(fp),
                        I::I32Const(frame as i32),
                        I::I32Add,
                        I::GlobalSet(STACK_POINTER),
                    ]
                    .map(Ins::W),
                );
            }
            body.push(Ins::W(I::End));
        }
        Ok(Defined {
            sym,
            ty,
            locals: b.locals,
            body,
        })
    }

    fn local(&mut self, t: we::ValType) -> u32 {
        self.locals.push(t);
        self.n_params + self.locals.len() as u32 - 1
    }

    fn temp(&mut self, t: we::ValType) -> u32 {
        match self.free.get_mut(&t).and_then(Vec::pop) {
            Some(l) => l,
            None => self.local(t),
        }
    }

    fn release(&mut self, t: we::ValType, l: u32) {
        self.free.entry(t).or_default().push(l);
    }

    /// A slot of the frame, 8-byte aligned.
    fn slot(&mut self, size: u32) -> u32 {
        if self.fp.is_none() {
            self.fp = Some(self.local(we::ValType::I32));
        }
        let off = self.frame.next_multiple_of(8);
        self.frame = off + size.max(1);
        off
    }

    fn emit(&mut self, i: we::Instruction<'static>) {
        self.body.push(Ins::W(i));
    }

    fn slot_addr(&mut self, off: u32) {
        use we::Instruction as I;
        let fp = self.fp.expect("a slot makes the frame pointer");
        self.emit(I::LocalGet(fp));
        if off != 0 {
            self.emit(I::I32Const(off as i32));
            self.emit(I::I32Add);
        }
    }

    /// Copy `size` bytes from where `src` points to the frame slot at `off`:
    /// `memory.copy` is a call out of the code in wasmtime.
    fn copy(&mut self, src: u32, off: u32, size: u32) {
        use we::Instruction as I;
        let fp = self.fp.expect("a slot makes the frame pointer");
        if size > 64 || size % 4 != 0 {
            self.slot_addr(off);
            self.emit(I::LocalGet(src));
            self.emit(I::I32Const(size as i32));
            self.emit(I::MemoryCopy { src_mem: 0, dst_mem: 0 });
            return;
        }
        let mut at = 0;
        while at < size {
            self.emit(I::LocalGet(fp));
            self.emit(I::LocalGet(src));
            if size - at >= 8 {
                self.emit(I::I64Load(mem_arg(at, 2)));
                self.emit(I::I64Store(mem_arg(off + at, 2)));
                at += 8;
            } else {
                self.emit(I::I32Load(mem_arg(at, 2)));
                self.emit(I::I32Store(mem_arg(off + at, 2)));
                at += 4;
            }
        }
    }

    fn const_addr(&mut self, off: u32) {
        use we::Instruction as I;
        self.body.push(Ins::MemoryBase);
        self.emit(I::I32Const(off as i32));
        self.emit(I::I32Add);
    }

    fn data_addr(&mut self, name: &str) {
        let s = self.m.sym(name);
        self.m.data_used.push(s);
        self.body.push(Ins::Data(s));
    }

    fn local_of(&self, l: u32) -> Result<u32> {
        self.map.get(l as usize).copied().ok_or(INTERNAL)
    }

    fn op(&mut self, op: &Op) -> Result<()> {
        use we::Instruction as I;
        match op {
            Op::Wasm(i) => match i {
                I::LocalGet(l) => {
                    let l = self.local_of(*l)?;
                    self.emit(I::LocalGet(l));
                }
                I::LocalSet(l) => {
                    let l = self.local_of(*l)?;
                    self.emit(I::LocalSet(l));
                }
                I::LocalTee(l) => {
                    let l = self.local_of(*l)?;
                    self.emit(I::LocalTee(l));
                }
                I::Call(index) => {
                    let (name, params, result) = BUILTINS.get(*index as usize).ok_or_else(|| {
                        crate::Codegen::lower::note_decline(|| "call of a wasm function".to_string());
                        UNSUPPORTED
                    })?;
                    let ty = self.m.ty(
                        params.iter().map(|p| VTy::from(*p).val()).collect(),
                        vec![VTy::from(*result).val()],
                    );
                    let s = self.m.sym(name);
                    self.call_sym(s, ty)?;
                }
                I::Return => self.body.push(Ins::Return(self.depth - 1)),
                // Marks an unlikely `if`: see `WasmModule::finish`.
                I::Nop => self.emit(I::Nop),
                I::Block(_) | I::Loop(_) | I::If(_) => {
                    self.depth += 1;
                    self.emit(i.clone());
                }
                I::End => {
                    if self.depth == 0 {
                        return Err(INTERNAL);
                    }
                    self.depth -= 1;
                    self.emit(I::End);
                }
                I::Try(_) | I::TryTable(..) | I::Throw(_) | I::Rethrow(_) | I::Delegate(_) | I::Catch(_) => {
                    return Err(UNSUPPORTED);
                }
                I::GlobalGet(_) | I::GlobalSet(_) | I::CallIndirect { .. } | I::ReturnCall(_) => {
                    return Err(UNSUPPORTED);
                }
                other => self.emit(other.clone()),
            },
            Op::PtrLoad(off) => self.emit(I::I32Load(mem_arg(*off, 2))),
            Op::PtrStore(off) => self.emit(I::I32Store(mem_arg(*off, 2))),
            Op::CCall(f) => self.c_call(f, false)?,
            Op::CCallPtr(f) => self.c_call(f, true)?,
            Op::CStr(s) => {
                let mut bytes = s.as_bytes().to_vec();
                bytes.push(0);
                let off = self.m.constant(bytes, 1);
                self.const_addr(off);
            }
            Op::CInts(v) => {
                let off = self.m.constant(v.iter().flat_map(|i| i.to_le_bytes()).collect(), 4);
                self.const_addr(off);
            }
            Op::CConst(bytes) => {
                let off = self.m.constant(bytes.to_vec(), 8);
                self.const_addr(off);
            }
            Op::CArray(a) => {
                let off = self.m.array(a);
                self.const_addr(off);
            }
            Op::CSymbol(name) => self.data_addr(name),
            Op::CNamed(name) => self.data_addr(name),
            Op::CSize(v) => self.emit(I::I32Const(*v as i32)),
            Op::CLong(v) => self.emit(I::I32Const(*v)),
            Op::CFnAddr(f) => {
                // A struct result through a pointer has the plain type.
                let abi = c_abi(&f.params, f.result, f.agg.as_deref());
                if abi.single_result.is_some() || !abi.pass.iter().all(|p| matches!(p, Pass::Scalar)) {
                    crate::Codegen::lower::note_decline(|| format!("the address of {}", f.name));
                    return Err(UNSUPPORTED);
                }
                let s = self.m.sym(&f.name);
                self.m.func_used.push(s);
                self.body.push(Ins::Func(s));
            }
            Op::PtrIndex(scale) => {
                if *scale != 1 {
                    self.emit(I::I32Const(*scale as i32));
                    self.emit(I::I32Mul);
                }
                self.emit(I::I32Add);
            }
            Op::F64MulAdd(_) => return Err(UNSUPPORTED),
            Op::CScratch(size) => {
                let off = self.slot(*size);
                self.slot_addr(off);
            }
            Op::CStatic(n) => {
                let off = match self.m.statics.get(n) {
                    Some(off) => *off,
                    None => {
                        let off = self.m.alloc(4, 4);
                        self.m.statics.insert(*n, off);
                        off
                    }
                };
                self.const_addr(off);
            }
        }
        Ok(())
    }

    fn call_sym(&mut self, s: u32, ty: u32) -> Result<()> {
        match self.m.called.get(&s) {
            Some(t) if *t != ty => return Err("Codegen: a function is called with two signatures"),
            Some(_) => {}
            None => {
                self.m.called.insert(s, ty);
            }
        }
        self.body.push(Ins::Call(s));
        Ok(())
    }

    /// A call of `f`; for an indirect call its address is on top of the stack.
    fn c_call(&mut self, f: &CFn, indirect: bool) -> Result<()> {
        use we::Instruction as I;
        let abi = c_abi(&f.params, f.result, f.agg.as_deref());
        let ty = self.m.ty(abi.params.clone(), abi.results.clone());
        let call = |b: &mut Self, callee: Option<u32>| -> Result<()> {
            match callee {
                Some(c) => {
                    b.emit(I::LocalGet(c));
                    b.emit(I::CallIndirect {
                        type_index: ty,
                        table_index: 0,
                    });
                    Ok(())
                }
                None if indirect => {
                    b.emit(I::CallIndirect {
                        type_index: ty,
                        table_index: 0,
                    });
                    Ok(())
                }
                None => {
                    let s = b.m.sym(&f.name);
                    b.call_sym(s, ty)
                }
            }
        };
        if abi.pass.iter().all(|p| matches!(p, Pass::Scalar)) {
            return call(self, None);
        }
        let callee = indirect.then(|| {
            let c = self.temp(we::ValType::I32);
            self.emit(I::LocalSet(c));
            c
        });
        let mut args = Vec::with_capacity(f.params.len());
        for p in f.params.iter().rev() {
            let t = self.temp(val(*p));
            self.emit(I::LocalSet(t));
            args.push((t, val(*p)));
        }
        args.reverse();
        if abi.single_result.is_some() {
            self.emit(I::LocalGet(args[0].0));
        }
        for (pass, (arg, _)) in abi.pass.iter().zip(&args) {
            match pass {
                Pass::Scalar => self.emit(I::LocalGet(*arg)),
                Pass::Single(v) => {
                    self.emit(I::LocalGet(*arg));
                    self.emit(load(*v, 0));
                }
                Pass::Copy(size) => {
                    let off = self.slot(*size);
                    self.copy(*arg, off, *size);
                    self.slot_addr(off);
                }
                Pass::Hidden(_) => {}
            }
        }
        call(self, callee)?;
        if let Some(v) = abi.single_result {
            self.emit(store(v, 0));
        }
        if let Some(c) = callee {
            self.release(we::ValType::I32, c);
        }
        for (t, v) in args {
            self.release(v, t);
        }
        Ok(())
    }
}

fn uleb(v: u32, out: &mut Vec<u8>) {
    let mut v = v;
    loop {
        let mut b = (v & 0x7f) as u8;
        v >>= 7;
        if v != 0 {
            b |= 0x80;
        }
        out.push(b);
        if v == 0 {
            break;
        }
    }
}

/// `module` with a `dylink.0` section: `mem_size` bytes of `__memory_base`-relative
/// data, `mem_align` its log2 alignment, and `table_size` slots from `__table_base`.
pub fn add_dylink0_sized(module: &[u8], mem_size: u32, mem_align: u32, table_size: u32) -> Vec<u8> {
    let mut meminfo = Vec::new();
    for v in [mem_size, mem_align, table_size, 0] {
        uleb(v, &mut meminfo); // mem_size, mem_align, table_size, table_align
    }
    let mut sub = Vec::new();
    sub.push(1u8); // WASM_DYLINK_MEM_INFO
    uleb(meminfo.len() as u32, &mut sub);
    sub.extend_from_slice(&meminfo);
    let mut content = Vec::new();
    uleb(8, &mut content);
    content.extend_from_slice(b"dylink.0");
    content.extend_from_slice(&sub);
    let mut sec = Vec::new();
    sec.push(0u8); // custom section id
    uleb(content.len() as u32, &mut sec);
    sec.extend_from_slice(&content);
    let mut out = Vec::with_capacity(module.len() + sec.len());
    out.extend_from_slice(&module[..8]);
    out.extend_from_slice(&sec);
    out.extend_from_slice(&module[8..]);
    out
}
