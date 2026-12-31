//! Native code for function bodies of `Op`s: each body is translated to
//! Cranelift IR and the functions are collected in one object file.
//!
//! A value is an `i32`, an `f64` or a pointer. An address must be a pointer: a
//! load or store through an `i32` is an access to wasm linear memory, which has
//! no native meaning, and fails the translation.

use cranelift_codegen::cursor::{Cursor, FuncCursor};
use cranelift_codegen::entity::SecondaryMap;
use cranelift_codegen::ir::condcodes::{CondCode, FloatCC, IntCC};
use cranelift_codegen::ir::{self, AbiParam, Block, Inst, InstBuilder, TrapCode, Type, Value, types};
use cranelift_codegen::isa::OwnedTargetIsa;
use cranelift_codegen::settings::{self, Configurable};
use cranelift_frontend::{FunctionBuilder, FunctionBuilderContext, Variable};
use cranelift_module::{DataDescription, DataId, FuncId, Linkage, Module};
use cranelift_object::{ObjectBuilder, ObjectModule};
use wasm_encoder as we;

use metamodelica::Result;

use super::native::{Def, Field};
use super::scalar_arrays::read_before_write;
use crate::Codegen::lower::{BUILTINS, CAgg, CAggSig, CArray, CFn, HashMap, HashSet, MulAdd, Op, VTy, c_arrays};

const UNSUPPORTED: &str = "Codegen: operation not lowered to Cranelift";
const BAD_TYPE: &str = "Codegen: operand type not lowered to Cranelift";
const INTERNAL: &str = "Codegen: malformed function body (internal error)";

fn ty(v: VTy) -> Type {
    match v {
        VTy::I32 => types::I32,
        VTy::F64 => types::F64,
        VTy::Ptr => types::I64,
    }
}

/// How a parameter of a body reaches it.
#[derive(Clone)]
pub(super) enum ParamPass {
    Scalar,
    /// A struct in registers: its eightbytes, `(type, offset, bytes)`.
    Regs(Vec<(Type, u32, u32)>),
    /// A struct the caller copied to the stack.
    Memory,
    /// The address of a struct result in memory, which the body returns.
    Sret,
    /// The address of a struct result that returns in registers: no parameter.
    Hidden(u32),
    /// The address of a copy of a struct of this size (Windows x64).
    Pointer(u32),
}

impl ParamPass {
    #[cfg(feature = "llvm")]
    pub(super) fn machine_params(&self) -> u32 {
        match self {
            ParamPass::Regs(ebs) => ebs.len() as u32,
            ParamPass::Hidden(_) => 0,
            _ => 1,
        }
    }
}

#[derive(Clone)]
pub(super) enum ResultPass {
    None,
    Scalar(Type),
    Regs(Vec<(Type, u32, u32)>),
    Sret,
    /// AArch64: the address of the result is in x8 and is not returned.
    SretX8,
}

pub(super) struct Abi {
    params: Vec<AbiParam>,
    returns: Vec<AbiParam>,
    pub(super) pass: Vec<ParamPass>,
    pub(super) result: ResultPass,
}

/// The eightbytes of a struct of at most 16 bytes, in the class of their
/// members: SSE when all are doubles (System V x86-64).
fn eightbytes(agg: &CAgg) -> Option<Vec<(Type, u32, u32)>> {
    if agg.size > 16 {
        return None;
    }
    let mut out = Vec::new();
    let mut lo = 0;
    while lo < agg.size {
        let hi = (lo + 8).min(agg.size);
        let mut fields = agg.fields.iter().filter(|(o, _)| *o >= lo && *o < hi).peekable();
        fields.peek()?;
        let sse = fields.all(|(_, t)| *t == VTy::F64);
        out.push((if sse { types::F64 } else { types::I64 }, lo, hi - lo));
        lo = hi;
    }
    Some(out)
}

/// The machine signature of a C function with these parameters and result.
pub(super) fn c_abi(params: &[VTy], result: Option<VTy>, agg: Option<&CAggSig>) -> Result<Abi> {
    let mut abi = Abi {
        params: Vec::new(),
        returns: Vec::new(),
        pass: Vec::new(),
        result: ResultPass::None,
    };
    let Some(agg) = agg else {
        abi.params = params.iter().map(|p| AbiParam::new(ty(*p))).collect();
        abi.returns = result.iter().map(|r| AbiParam::new(ty(*r))).collect();
        abi.pass = vec![ParamPass::Scalar; params.len()];
        abi.result = result.map_or(ResultPass::None, |r| ResultPass::Scalar(ty(r)));
        return Ok(abi);
    };
    use super::machine::{Arch, Os};
    let machine = super::machine::current();
    if machine.arch == Arch::X86_64 && machine.os == Os::Windows {
        return Ok(win64_abi(params, result, agg, abi));
    }
    if machine.arch == Arch::Aarch64 {
        return aarch64_abi(params, result, agg, abi);
    }
    let (mut ints, mut sses) = (6usize, 8usize);
    let mut first = 0;
    match &agg.result {
        Some(r) => {
            first = 1;
            match eightbytes(r) {
                Some(ebs) => {
                    abi.returns = ebs.iter().map(|(t, ..)| AbiParam::new(*t)).collect();
                    abi.pass.push(ParamPass::Hidden(r.size.next_multiple_of(8)));
                    abi.result = ResultPass::Regs(ebs);
                }
                // The hidden first argument, which the function returns.
                None => {
                    abi.params.push(AbiParam::new(types::I64));
                    abi.returns.push(AbiParam::new(types::I64));
                    abi.pass.push(ParamPass::Sret);
                    abi.result = ResultPass::Sret;
                    ints -= 1;
                }
            }
        }
        None => {
            abi.returns = result.iter().map(|r| AbiParam::new(ty(*r))).collect();
            abi.result = result.map_or(ResultPass::None, |r| ResultPass::Scalar(ty(r)));
        }
    }
    for (i, p) in params.iter().enumerate().skip(first) {
        match agg.params.get(i).and_then(|s| s.as_ref()) {
            None => {
                abi.params.push(AbiParam::new(ty(*p)));
                abi.pass.push(ParamPass::Scalar);
                match p {
                    VTy::F64 => sses = sses.saturating_sub(1),
                    _ => ints = ints.saturating_sub(1),
                }
            }
            Some(s) => {
                let regs = eightbytes(s).filter(|ebs| {
                    let n_sse = ebs.iter().filter(|(t, ..)| *t == types::F64).count();
                    n_sse <= sses && ebs.len() - n_sse <= ints
                });
                match regs {
                    Some(ebs) => {
                        for (t, ..) in &ebs {
                            abi.params.push(AbiParam::new(*t));
                            match *t == types::F64 {
                                true => sses -= 1,
                                false => ints -= 1,
                            }
                        }
                        abi.pass.push(ParamPass::Regs(ebs));
                    }
                    None => {
                        abi.params.push(AbiParam::special(
                            types::I64,
                            ir::ArgumentPurpose::StructArgument(s.size.next_multiple_of(8)),
                        ));
                        abi.pass.push(ParamPass::Memory);
                    }
                }
            }
        }
    }
    Ok(abi)
}

/// AAPCS64 (also Apple arm64): a struct of one to four doubles (an HFA) goes in
/// floating-point registers, another struct of at most 16 bytes in integer
/// registers, a larger one by the address of a copy that the caller makes, and
/// a larger result in memory at the address in x8.
fn aarch64_abi(params: &[VTy], result: Option<VTy>, agg: &CAggSig, mut abi: Abi) -> Result<Abi> {
    let regs = |s: &CAgg| -> Option<Vec<(Type, u32, u32)>> {
        let hfa = !s.fields.is_empty() && s.fields.len() <= 4 && s.fields.iter().all(|(_, t)| *t == VTy::F64);
        if hfa {
            return Some(s.fields.iter().map(|(o, _)| (types::F64, *o, 8)).collect());
        }
        (s.size <= 16).then(|| {
            (0..s.size)
                .step_by(8)
                .map(|lo| (types::I64, lo, (s.size - lo).min(8)))
                .collect()
        })
    };
    let mut first = 0;
    match &agg.result {
        Some(r) => {
            first = 1;
            match regs(r) {
                Some(ebs) => {
                    abi.returns = ebs.iter().map(|(t, ..)| AbiParam::new(*t)).collect();
                    abi.pass.push(ParamPass::Hidden(r.size.next_multiple_of(8)));
                    abi.result = ResultPass::Regs(ebs);
                }
                None => {
                    abi.params
                        .push(AbiParam::special(types::I64, ir::ArgumentPurpose::StructReturn));
                    abi.pass.push(ParamPass::Sret);
                    abi.result = ResultPass::SretX8;
                }
            }
        }
        None => {
            abi.returns = result.iter().map(|r| AbiParam::new(ty(*r))).collect();
            abi.result = result.map_or(ResultPass::None, |r| ResultPass::Scalar(ty(r)));
        }
    }
    let (mut ints, mut fps) = (8usize, 8usize);
    for (i, p) in params.iter().enumerate().skip(first) {
        let pass = match agg.params.get(i).and_then(|s| s.as_ref()) {
            None => ParamPass::Scalar,
            Some(s) => match regs(s) {
                Some(ebs) => ParamPass::Regs(ebs),
                None => ParamPass::Pointer(s.size),
            },
        };
        match &pass {
            ParamPass::Regs(ebs) => {
                let n_fp = ebs.iter().filter(|(t, ..)| *t == types::F64).count();
                // A struct that does not fit goes on the stack, which is not lowered.
                if n_fp > fps || ebs.len() - n_fp > ints {
                    return Err("Codegen: a struct passed on the stack is not lowered for AArch64");
                }
                fps -= n_fp;
                ints -= ebs.len() - n_fp;
                abi.params.extend(ebs.iter().map(|(t, ..)| AbiParam::new(*t)));
            }
            ParamPass::Scalar if *p == VTy::F64 => {
                fps = fps.saturating_sub(1);
                abi.params.push(AbiParam::new(ty(*p)));
            }
            _ => {
                ints = ints.saturating_sub(1);
                abi.params.push(AbiParam::new(match pass {
                    ParamPass::Scalar => ty(*p),
                    _ => types::I64,
                }));
            }
        }
        abi.pass.push(pass);
    }
    Ok(abi)
}

/// Windows x64: a struct of 1, 2, 4 or 8 bytes is passed and returned in an
/// integer register, a larger one by the address of a copy that the caller
/// makes, and a larger result in memory at a hidden first parameter.
fn win64_abi(params: &[VTy], result: Option<VTy>, agg: &CAggSig, mut abi: Abi) -> Abi {
    let reg = |s: &CAgg| matches!(s.size, 1 | 2 | 4 | 8).then(|| vec![(types::I64, 0, s.size)]);
    let mut first = 0;
    match &agg.result {
        Some(r) => {
            first = 1;
            match reg(r) {
                Some(ebs) => {
                    abi.returns = vec![AbiParam::new(types::I64)];
                    abi.pass.push(ParamPass::Hidden(r.size.next_multiple_of(8)));
                    abi.result = ResultPass::Regs(ebs);
                }
                None => {
                    abi.params.push(AbiParam::new(types::I64));
                    abi.returns.push(AbiParam::new(types::I64));
                    abi.pass.push(ParamPass::Sret);
                    abi.result = ResultPass::Sret;
                }
            }
        }
        None => {
            abi.returns = result.iter().map(|r| AbiParam::new(ty(*r))).collect();
            abi.result = result.map_or(ResultPass::None, |r| ResultPass::Scalar(ty(r)));
        }
    }
    for (i, p) in params.iter().enumerate().skip(first) {
        let pass = match agg.params.get(i).and_then(|s| s.as_ref()) {
            None => ParamPass::Scalar,
            Some(s) => match reg(s) {
                Some(ebs) => ParamPass::Regs(ebs),
                None => ParamPass::Pointer(s.size),
            },
        };
        abi.params.push(AbiParam::new(match pass {
            ParamPass::Scalar => ty(*p),
            _ => types::I64,
        }));
        abi.pass.push(pass);
    }
    abi
}

pub(crate) struct NativeModule {
    module: ObjectModule,
    /// The target with the optimizer on: `module` has it off, as it only
    /// compiles what [`optimize`] returns. `None` with `-O0`.
    optimizer: Option<OwnedTargetIsa>,
    /// Whether the CPU has fused multiply-add.
    fma: bool,
    ctx: cranelift_codegen::Context,
    fctx: FunctionBuilderContext,
    imports: HashMap<String, FuncId>,
    /// Constant data by content.
    data: HashMap<Vec<u8>, DataId>,
    arrays: HashMap<std::sync::Arc<CArray>, DataId>,
    /// `Op::CStatic` data by number.
    statics: HashMap<u32, DataId>,
    symbols: HashMap<String, DataId>,
    /// The stub of [`Self::cold_stub`] for each function.
    stubs: HashMap<FuncId, Option<FuncId>>,
}

struct Frame {
    /// The block after the frame's `end`, made when a branch first needs it.
    next: Option<Block>,
    /// A loop's header, which a branch to the frame targets.
    header: Option<Block>,
    /// The branches of an `if` without its `else` yet, which target `next`
    /// until the `else` comes.
    if_branches: Vec<ir::Inst>,
    /// The number of its body; an `else` has a number of its own.
    body: u32,
    height: usize,
    result: Option<Type>,
}

impl NativeModule {
    pub(crate) fn new(name: &str) -> Result<Self> {
        let mut flags = settings::builder();
        let machine = super::machine::current();
        // COFF has no GOT: a Windows image is relocated by its base relocations.
        let pic = if machine.os == super::machine::Os::Windows {
            "false"
        } else {
            "true"
        };
        // `define` verifies each function once before it is compiled.
        for (k, v) in [("opt_level", "none"), ("is_pic", pic), ("enable_verifier", "false")] {
            flags.set(k, v).map_err(|_| "Codegen: Cranelift setting rejected")?;
        }
        let mut builder = match machine.triple {
            Some(triple) => cranelift_codegen::isa::lookup_by_name(triple)
                .map_err(|_| "Codegen: target not supported by Cranelift")?,
            #[cfg(not(target_arch = "wasm32"))]
            None => cranelift_native::builder_with_options(machine.cpu == super::machine::Cpu::Native)?,
            #[cfg(target_arch = "wasm32")]
            None => return Err("Codegen: the omc in the browser compiles only for an FMU platform"),
        };
        // A CPU Cranelift has no preset for gets the baseline.
        if let super::machine::Cpu::Named(cpu) = machine.cpu {
            let _ = builder.enable(cpu);
        }
        let finish = |flags: &settings::Builder| {
            builder
                .finish(settings::Flags::new(flags.clone()))
                .map_err(|_| "Codegen: target not supported by Cranelift")
        };
        let isa = finish(&flags)?;
        let optimizer = if machine.opt == 0 {
            None
        } else {
            flags
                .set("opt_level", "speed")
                .map_err(|_| "Codegen: Cranelift setting rejected")?;
            Some(finish(&flags)?)
        };
        let has = |flag: &str| {
            isa.isa_flags()
                .iter()
                .any(|f| f.name == flag && f.as_bool() == Some(true))
        };
        let fma = machine.arch == super::machine::Arch::Aarch64 || (has("has_fma") && has("has_avx"));
        let builder = ObjectBuilder::new(isa, name, cranelift_module::default_libcall_names())
            .map_err(|_| "Codegen: object format not supported")?;
        let module = ObjectModule::new(builder);
        let ctx = module.make_context();
        Ok(NativeModule {
            module,
            optimizer,
            fma,
            ctx,
            fctx: FunctionBuilderContext::new(),
            imports: HashMap::default(),
            data: HashMap::default(),
            arrays: HashMap::default(),
            statics: HashMap::default(),
            symbols: HashMap::default(),
            stubs: HashMap::default(),
        })
    }

    /// Define the exported functions, all or none: nothing is added to the object
    /// when a body cannot be translated.
    pub(crate) fn define(&mut self, functions: &[Def]) -> Result<()> {
        let mut built = Vec::with_capacity(functions.len());
        for f in functions {
            self.module.clear_context(&mut self.ctx);
            let abi = c_abi(f.params, f.result, f.agg)?;
            self.ctx.func.signature.params = abi.params.clone();
            self.ctx.func.signature.returns = abi.returns.clone();
            let translated = self.translate(f, &abi).and_then(|bodies| {
                cranelift_codegen::verify_function(&self.ctx.func, self.module.isa()).map_err(|e| {
                    if std::env::var("OMC_NATIVE_STATS").is_ok_and(|v| v == "2") {
                        eprintln!("Codegen: {}: {e}", f.name);
                    }
                    "Codegen: generated IR does not verify (internal error)"
                })?;
                Ok(bodies)
            });
            match translated {
                Ok(bodies) => built.push((core::mem::replace(&mut self.ctx.func, ir::Function::new()), bodies)),
                Err(e) => {
                    crate::Codegen::lower::note_decline_in(f.name);
                    self.fctx = FunctionBuilderContext::new();
                    return Err(e);
                }
            }
        }
        for (f, (func, bodies)) in functions.iter().zip(built) {
            self.module.clear_context(&mut self.ctx);
            self.ctx.func = func;
            if self.optimizer.is_some() {
                self.cold_calls()?;
            }
            let id = self
                .module
                .declare_function(f.name, Linkage::Export, &self.ctx.func.signature)
                .map_err(|_| {
                    crate::Codegen::lower::note_decline_in(f.name);
                    "Codegen: a function is defined twice or called with other types"
                })?;
            if let Some(isa) = &self.optimizer {
                let math = (BUILTINS
                    .iter()
                    .filter_map(|(name, ..)| self.imports.get(*name))
                    .copied())
                .collect();
                optimize(&mut self.ctx, &**isa, &bodies, &math)?;
            }
            self.module
                .define_function(id, &mut self.ctx)
                .map_err(|_| "Codegen: Cranelift failed to compile a function")?;
        }
        Ok(())
    }

    /// Let the calls that only unlikely blocks make go to stubs that save all
    /// registers. Cranelift saves the registers that a value needs to survive a
    /// call on each entry of the function, not on the way to the call.
    fn cold_calls(&mut self) -> Result<()> {
        let func = &self.ctx.func;
        let mut hot: SecondaryMap<Block, bool> = SecondaryMap::new();
        let mut todo: Vec<Block> = func.layout.entry_block().into_iter().collect();
        while let Some(block) = todo.pop() {
            if !hot[block] && !func.layout.is_cold(block) {
                hot[block] = true;
                todo.extend(func.block_successors(block));
            }
        }
        let calls: Vec<(Inst, FuncId)> = (func.layout.blocks().filter(|b| !hot[*b]))
            .flat_map(|b| func.layout.block_insts(b))
            .filter_map(|inst| match func.dfg.insts[inst] {
                ir::InstructionData::Call { func_ref, .. } => match func.dfg.ext_funcs[func_ref].name {
                    ir::ExternalName::User(name) => {
                        Some((inst, FuncId::from_u32(func.params.user_named_funcs()[name].index)))
                    }
                    _ => None,
                },
                _ => None,
            })
            .collect();
        let mut frefs: HashMap<FuncId, ir::FuncRef> = HashMap::default();
        let mut slot = None;
        for (inst, callee) in calls {
            let Some(stub) = self.cold_stub(callee)? else { continue };
            let func = &mut self.ctx.func;
            let fref = *(frefs.entry(stub)).or_insert_with(|| self.module.declare_func_in_func(stub, func));
            let mut args = func.dfg.inst_args(inst).to_vec();
            let result = func.dfg.inst_results(inst).first().map(|v| func.dfg.value_type(*v));
            let Some(t) = result else {
                func.replace(inst).call(fref, &args);
                continue;
            };
            let slot = *slot.get_or_insert_with(|| {
                func.create_sized_stack_slot(ir::StackSlotData::new(ir::StackSlotKind::ExplicitSlot, 8, 3))
            });
            let mut pos = FuncCursor::new(func).at_inst(inst);
            let addr = pos.ins().stack_addr(types::I64, slot, 0);
            args.push(addr);
            pos.ins().call(fref, &args);
            func.replace(inst).load(t, ir::MemFlagsData::trusted(), addr, 0);
        }
        Ok(())
    }

    /// A function that calls `callee` and changes no register: it writes the
    /// result to the address in its last parameter.
    fn cold_stub(&mut self, callee: FuncId) -> Result<Option<FuncId>> {
        const FAILED: &str = "Codegen: cannot define a stub";
        if let Some(stub) = self.stubs.get(&callee) {
            return Ok(*stub);
        }
        let decl = self.module.declarations().get_function_decl(callee);
        let normal = |p: &AbiParam| p.purpose == ir::ArgumentPurpose::Normal;
        let mut sig = decl.signature.clone();
        if !sig.params.iter().all(normal) || !sig.returns.iter().all(normal) || sig.returns.len() > 1 {
            self.stubs.insert(callee, None);
            return Ok(None);
        }
        let name = format!("{}.cold", decl.linkage_name(callee));
        sig.call_conv = cranelift_codegen::isa::CallConv::PreserveAll;
        let result = sig.returns.pop();
        sig.params.extend(result.map(|_| AbiParam::new(types::I64)));
        let stub = (self.module.declare_function(&name, Linkage::Local, &sig)).map_err(|_| FAILED)?;
        let mut ctx = self.module.make_context();
        ctx.func.signature = sig;
        let callee_ref = self.module.declare_func_in_func(callee, &mut ctx.func);
        let mut b = FunctionBuilder::new(&mut ctx.func, &mut self.fctx);
        let entry = b.create_block();
        b.append_block_params_for_function_params(entry);
        b.switch_to_block(entry);
        let mut args = b.block_params(entry).to_vec();
        let dest = result.and_then(|_| args.pop());
        let call = b.ins().call(callee_ref, &args);
        if let Some(dest) = dest {
            let v = b.inst_results(call)[0];
            b.ins().store(ir::MemFlagsData::trusted(), v, dest, 0);
        }
        b.ins().return_(&[]);
        b.seal_all_blocks();
        b.finalize(self.module.target_config());
        (self.module.define_function(stub, &mut ctx)).map_err(|_| FAILED)?;
        self.stubs.insert(callee, Some(stub));
        Ok(Some(stub))
    }

    /// Define the exported data `name`: `size` bytes, zero but for `fields` at
    /// their offsets.
    pub(crate) fn define_struct(
        &mut self,
        name: &str,
        size: usize,
        fields: &[(usize, Field)],
        writable: bool,
    ) -> Result<()> {
        const FAILED: &str = "Codegen: cannot define a struct";
        let mut bytes = vec![0u8; size];
        for (offset, field) in fields {
            if let Field::I32(value) = field {
                bytes[*offset..*offset + 4].copy_from_slice(&value.to_ne_bytes());
            }
        }
        let mut data = DataDescription::new();
        data.define(bytes.into_boxed_slice());
        data.set_align(8);
        for (offset, field) in fields {
            match field {
                Field::Function(f) => {
                    let id = self.import_function(f)?;
                    let fref = self.module.declare_func_in_data(id, &mut data);
                    data.write_function_addr(*offset as u32, fref);
                }
                Field::Symbol(symbol) => {
                    let id = self.import_data(symbol)?;
                    let gv = self.module.declare_data_in_data(id, &mut data);
                    data.write_data_addr(*offset as u32, gv, 0);
                }
                Field::Bytes(bytes, align) => {
                    let id = constant_id(&mut self.module, &mut self.data, bytes, *align)?;
                    let gv = self.module.declare_data_in_data(id, &mut data);
                    data.write_data_addr(*offset as u32, gv, 0);
                }
                Field::I32(_) => {}
            }
        }
        let id = self
            .module
            .declare_data(name, Linkage::Export, writable, false)
            .map_err(|_| FAILED)?;
        self.module.define_data(id, &data).map_err(|_| FAILED)
    }

    fn import_function(&mut self, f: &CFn) -> Result<FuncId> {
        if let Some(id) = self.imports.get(f.name.as_ref()) {
            return Ok(*id);
        }
        let mut sig = self.module.make_signature();
        sig.params = f.params.iter().map(|p| AbiParam::new(ty(*p))).collect();
        sig.returns = f.result.iter().map(|r| AbiParam::new(ty(*r))).collect();
        let id = self
            .module
            .declare_function(&f.name, Linkage::Import, &sig)
            .map_err(|_| "Codegen: cannot declare a function")?;
        self.imports.insert(f.name.to_string(), id);
        Ok(id)
    }

    fn import_data(&mut self, symbol: &str) -> Result<DataId> {
        if let Some(id) = self.symbols.get(symbol) {
            return Ok(*id);
        }
        let id = self
            .module
            .declare_data(symbol, Linkage::Import, false, false)
            .map_err(|_| "Codegen: cannot declare data")?;
        self.symbols.insert(symbol.to_string(), id);
        Ok(id)
    }

    /// Writes the object file `path`.
    pub(crate) fn write(self, path: &str) -> Result<()> {
        let bytes = self
            .module
            .finish()
            .emit()
            .map_err(|_| "Codegen: failed to write the object file")?;
        openmodelica_wasi::fs::write(path, &bytes).map_err(|_| "Codegen: cannot write the object file")
    }

    /// Returns the `bodies` for [`optimize`].
    fn translate(&mut self, f: &Def, abi: &Abi) -> Result<SecondaryMap<Block, u32>> {
        let Def {
            params, locals, ops, ..
        } = f;
        let result = match abi.result {
            ResultPass::Scalar(t) => Some(t),
            _ => None,
        };
        let NativeModule {
            module,
            ctx,
            fma,
            fctx,
            imports,
            data,
            arrays,
            statics,
            symbols,
            ..
        } = self;
        let mut b = FunctionBuilder::new(&mut ctx.func, fctx);
        let entry = b.create_block();
        b.append_block_params_for_function_params(entry);
        b.switch_to_block(entry);
        let mut vars: Vec<(Variable, Type)> = Vec::with_capacity(params.len() + locals.len());
        let incoming: Vec<Value> = b.block_params(entry).to_vec();
        let mut next = incoming.into_iter();
        for (p, pass) in params.iter().zip(&abi.pass) {
            let var = b.declare_var(ty(*p));
            let v = match pass {
                ParamPass::Scalar | ParamPass::Memory | ParamPass::Sret | ParamPass::Pointer(_) => {
                    next.next().ok_or(INTERNAL)?
                }
                ParamPass::Regs(ebs) => {
                    let size = ebs.iter().map(|(_, _, n)| *n).sum::<u32>().next_multiple_of(8).max(8);
                    let slot =
                        b.create_sized_stack_slot(ir::StackSlotData::new(ir::StackSlotKind::ExplicitSlot, size, 3));
                    let addr = b.ins().stack_addr(types::I64, slot, 0);
                    for (t, off, bytes) in ebs {
                        let mut v = next.next().ok_or(INTERNAL)?;
                        if *t == types::I64 && *bytes == 4 {
                            v = b.ins().ireduce(types::I32, v);
                        }
                        b.ins().store(ir::MemFlagsData::trusted(), v, addr, *off as i32);
                    }
                    addr
                }
                ParamPass::Hidden(size) => {
                    let slot = b.create_sized_stack_slot(ir::StackSlotData::new(
                        ir::StackSlotKind::ExplicitSlot,
                        (*size).max(8),
                        3,
                    ));
                    b.ins().stack_addr(types::I64, slot, 0)
                }
            };
            b.def_var(var, v);
            vars.push((var, ty(*p)));
        }
        let zeroed = read_before_write(params.len(), locals.len(), ops);
        for (l, zeroed) in locals.iter().zip(&zeroed[params.len()..]) {
            let t = ty(*l);
            let var = b.declare_var(t);
            if *zeroed {
                let zero = match t {
                    types::F64 => b.ins().f64const(0.0),
                    _ => b.ins().iconst(t, 0),
                };
                b.def_var(var, zero);
            }
            vars.push((var, t));
        }
        let mut t = Translator {
            b,
            module,
            fma: *fma,
            imports,
            data,
            arrays,
            statics,
            symbols,
            vars,
            stack: Vec::new(),
            frames: vec![Frame {
                next: None,
                header: None,
                if_branches: Vec::new(),
                body: 1,
                height: 0,
                result,
            }],
            ret: abi.result.clone(),
            reachable: true,
            dead_depth: 0,
            after_nop: false,
            raised: false,
            frefs: HashMap::default(),
            straight: straight_locals(params.len(), locals.len(), ops),
            straight_vals: vec![None; params.len() + locals.len()],
            run: 0,
            body: 1,
            bodies: SecondaryMap::new(),
        };
        for op in ops.iter() {
            if starts_run(op) {
                t.run += 1;
            }
            t.op(op)?;
            if let (Some(block), Some(frame)) = (t.b.current_block(), t.frames.last()) {
                t.bodies[block] = frame.body;
            }
        }
        if !t.frames.is_empty() {
            return Err(INTERNAL);
        }
        if t.reachable {
            t.ret()?;
        }
        t.b.seal_all_blocks();
        let config = t.module.target_config();
        t.b.finalize(config);
        Ok(t.bodies)
    }
}

/// What a condition computes: two values with the same text are equal.
fn condition(dfg: &ir::DataFlowGraph, v: Value, depth: u32) -> String {
    let v = dfg.resolve_aliases(v);
    let operands = |op: String, args: &[Value]| {
        let args: Vec<String> = args.iter().map(|v| condition(dfg, *v, depth + 1)).collect();
        format!("({op} {})", args.join(" "))
    };
    match dfg.value_def(v).inst().map(|inst| dfg.insts[inst]) {
        Some(ir::InstructionData::UnaryImm { imm, .. }) => format!("{}:{}", imm.bits(), dfg.value_type(v)),
        Some(ir::InstructionData::IntCompare { cond, args, .. }) if depth < 4 => operands(cond.to_string(), &args),
        Some(ir::InstructionData::Unary {
            opcode: opcode @ ir::Opcode::Uextend,
            arg,
        }) if depth < 4 => operands(opcode.to_string(), &[arg]),
        Some(ir::InstructionData::Binary {
            opcode: opcode @ (ir::Opcode::Iadd | ir::Opcode::Isub | ir::Opcode::Imul),
            args,
        }) if depth < 4 => operands(opcode.to_string(), &args),
        _ => v.to_string(),
    }
}

/// A branch whose condition was tested on the way to it goes one way, e.g. each
/// check of an array index but the first. Returns whether there is one.
fn decide_branches(ctx: &mut cranelift_codegen::Context) -> bool {
    let func = &mut ctx.func;
    // The blocks that run only if a condition holds, or only if it does not.
    let mut tested: HashMap<String, Vec<(Block, bool)>> = HashMap::default();
    let mut decided = false;
    let blocks: Vec<Block> = ctx.domtree.cfg_rpo().copied().collect();
    for block in blocks {
        let Some(branch) = func.layout.last_inst(block) else {
            continue;
        };
        let ir::InstructionData::Brif { arg, blocks, .. } = func.dfg.insts[branch] else {
            continue;
        };
        let known = tested.entry(condition(&func.dfg, arg, 0)).or_default();
        let mut near = known.iter().rev().take(8);
        if let Some((_, holds)) = near.find(|(b, _)| ctx.domtree.block_dominates(*b, block)) {
            func.dfg.insts[branch] = ir::InstructionData::Jump {
                opcode: ir::Opcode::Jump,
                destination: blocks[usize::from(!holds)],
            };
            decided = true;
            continue;
        }
        let ends = blocks.map(|b| b.block(&func.dfg.value_lists));
        if ends[0] != ends[1] {
            let alone = |b: &Block| ctx.cfg.pred_iter(*b).count() == 1;
            known.extend(ends.into_iter().zip([true, false]).filter(|(b, _)| alone(b)));
        }
    }
    decided
}

/// A block and the only block that goes to it become one.
fn merge_blocks(ctx: &mut cranelift_codegen::Context) {
    let func = &mut ctx.func;
    let blocks: Vec<Block> = ctx.domtree.cfg_rpo().copied().collect();
    let mut entries: SecondaryMap<Block, u32> = SecondaryMap::new();
    for block in &blocks {
        func.block_successors(*block).for_each(|b| entries[b] += 1);
    }
    for block in blocks {
        while func.layout.is_block_inserted(block)
            && let Some(jump) = func.layout.last_inst(block)
            && let ir::InstructionData::Jump { destination, .. } = func.dfg.insts[jump]
            && let next = destination.block(&func.dfg.value_lists)
            && entries[next] == 1
            && next != block
            && func.layout.is_cold(next) == func.layout.is_cold(block)
        {
            let args: Vec<Value> = func.dfg.inst_values(jump).collect();
            let params = func.dfg.block_params(next).to_vec();
            func.dfg.detach_block_params(next);
            func.layout.remove_inst(jump);
            for (param, arg) in params.into_iter().zip(args) {
                func.dfg.change_to_alias(param, arg);
            }
            while let Some(inst) = func.layout.first_inst(next) {
                func.layout.remove_inst(inst);
                func.layout.append_inst(inst, block);
            }
            func.layout.remove_block(next);
        }
    }
}

/// Optimize the function, but keep the order of its `f64` arithmetic: Cranelift
/// moves it to the instruction that needs the result, e.g. a store, and leaves
/// the loads. The operands of a long sum are then all live at once.
/// `bodies` has the number of the body (see [`Frame`]) of each block: a block
/// of a body runs whenever a later one of the same body does.
fn optimize(
    ctx: &mut cranelift_codegen::Context,
    isa: &dyn cranelift_codegen::isa::TargetIsa,
    bodies: &SecondaryMap<Block, u32>,
    math: &HashSet<FuncId>,
) -> Result<()> {
    ctx.compute_cfg();
    ctx.compute_domtree();
    if decide_branches(ctx) {
        ctx.compute_cfg();
        ctx.compute_domtree();
        ctx.eliminate_unreachable_code(isa)
            .map_err(|_| "Codegen: Cranelift failed to optimize a function")?;
        merge_blocks(ctx);
    }
    let mut order: SecondaryMap<Inst, Option<(Block, u32)>> = SecondaryMap::new();
    let mut n = 0;
    for block in ctx.func.layout.blocks() {
        for inst in ctx.func.layout.block_insts(block) {
            n += 1;
            order[inst] = Some((block, n));
        }
    }
    ctx.optimize(isa, &mut Default::default())
        .map_err(|_| "Codegen: Cranelift failed to optimize a function")?;
    if reuse_calls(ctx, math) {
        ctx.optimize(isa, &mut Default::default())
            .map_err(|_| "Codegen: Cranelift failed to optimize a function")?;
    }

    let func = &mut ctx.func;
    let blocks: Vec<Block> = ctx.domtree.cfg_rpo().copied().collect();
    let mut rank: SecondaryMap<Block, u32> = SecondaryMap::new();
    for (i, block) in blocks.iter().enumerate() {
        rank[*block] = i as u32;
    }
    // A place is the rank of a block and a slot in it: slot `i` is for the `i`th
    // instruction that cannot move and for those that can up to the next.
    let mut places: SecondaryMap<Inst, (u32, u32)> = SecondaryMap::new();
    let mut first_uses: SecondaryMap<Inst, (u32, u32)> = SecondaryMap::with_default((u32::MAX, 0));
    let mut fixed: Vec<Vec<u32>> = vec![vec![0]; blocks.len()];
    let mut insts: Vec<((u32, u32), Inst)> = Vec::new();
    for block in &blocks {
        let b = rank[*block];
        for inst in func.layout.block_insts(*block) {
            let slots = &mut fixed[b as usize];
            let last = (b, slots.len() as u32 - 1);
            let op = func.dfg.insts[inst].opcode();
            if op == ir::Opcode::F64const {
                insts.push((last, inst));
                continue;
            }
            let place = if op.is_terminator() {
                (b, u32::MAX)
            } else if !is_pure(&func.dfg, inst) {
                slots.push(order[inst].map_or(0, |(_, n)| n).max(slots[last.1 as usize]));
                (b, last.1 + 1)
            } else if func.dfg.value_type(func.dfg.first_result(inst)) != types::F64 {
                last
            } else {
                let operands = (func.dfg.inst_args(inst).iter())
                    .map(|v| match func.dfg.value_def(*v) {
                        ir::ValueDef::Result(def, _) => places[def],
                        ir::ValueDef::Param(block, _) => (rank[block], 0),
                        ir::ValueDef::Union(..) => last,
                    })
                    .max()
                    .unwrap_or_default();
                let earliest = match order[inst] {
                    Some((home, n)) if home == *block || bodies[home] == bodies[*block] => {
                        let home = rank[home];
                        let slot = fixed[home as usize].partition_point(|f| *f < n) as u32 - 1;
                        operands.max((home, slot))
                    }
                    None if operands.0 == b => operands,
                    _ => last,
                };
                match bodies[blocks[earliest.0 as usize]] == bodies[*block] {
                    true => earliest.min(last),
                    false => last,
                }
            };
            places[inst] = place;
            insts.push((place, inst));
            for v in func.dfg.inst_values(inst) {
                if let ir::ValueDef::Result(def, _) = func.dfg.value_def(v) {
                    first_uses[def] = first_uses[def].min(place);
                }
            }
        }
    }
    // A constant is next to its first use, not in a register from its old place.
    for (place, inst) in &mut insts {
        if func.dfg.insts[*inst].opcode() == ir::Opcode::F64const && first_uses[*inst].0 <= place.0 {
            *place = first_uses[*inst];
        }
    }
    insts.sort_by_key(|(place, _)| *place);
    for ((b, _), inst) in insts {
        func.layout.remove_inst(inst);
        func.layout.append_inst(inst, blocks[b as usize]);
    }
    if isa.name() == "x64" {
        super::clif_spill::spill(ctx, &blocks);
        load_constants(&mut ctx.func, &blocks);
        super::clif_spill::swap_factors(&mut ctx.func, &blocks);
    }
    Ok(())
}

/// A call of a function in `math` with the arguments of an earlier call takes
/// its result. Returns whether there is one.
fn reuse_calls(ctx: &mut cranelift_codegen::Context, math: &HashSet<FuncId>) -> bool {
    let func = &mut ctx.func;
    let mut made: HashMap<(FuncId, Vec<Value>), Vec<Inst>> = HashMap::default();
    let mut reused = false;
    let blocks: Vec<Block> = ctx.domtree.cfg_rpo().copied().collect();
    for block in blocks {
        let mut next = func.layout.first_inst(block);
        while let Some(inst) = next {
            next = func.layout.next_inst(inst);
            let ir::InstructionData::Call { func_ref, .. } = func.dfg.insts[inst] else {
                continue;
            };
            let ir::ExternalName::User(name) = func.dfg.ext_funcs[func_ref].name else {
                continue;
            };
            let f = FuncId::from_u32(func.params.user_named_funcs()[name].index);
            if !math.contains(&f) {
                continue;
            }
            let args = func
                .dfg
                .inst_args(inst)
                .iter()
                .map(|v| func.dfg.resolve_aliases(*v))
                .collect();
            let calls = made.entry((f, args)).or_default();
            match calls
                .iter()
                .find(|call| ctx.domtree.dominates(**call, inst, &func.layout))
            {
                Some(call) => {
                    let [v, first] = [inst, *call].map(|i| func.dfg.first_result(i));
                    func.dfg.clear_results(inst);
                    func.dfg.change_to_alias(v, first);
                    func.layout.remove_inst(inst);
                    reused = true;
                }
                None => calls.push(inst),
            }
        }
    }
    reused
}

/// The bits of `v` if it is an `f64` constant.
fn f64_bits(dfg: &ir::DataFlowGraph, v: Value) -> Option<u64> {
    match dfg.insts[dfg.value_def(v).inst()?] {
        ir::InstructionData::UnaryIeee64 { imm, .. } => Some(imm.bits()),
        _ => None,
    }
}

/// Cranelift builds an `f64` constant for a register in two instructions with
/// an integer register, and a negation in three. A load from the constant pool
/// takes one: that is what it does for the lane of a vector constant.
fn load_constants(func: &mut ir::Function, blocks: &[Block]) {
    let mut of_fma: SecondaryMap<Value, bool> = SecondaryMap::new();
    let shared = super::clif_spill::shared(func, blocks);
    for block in blocks {
        for inst in func.layout.block_insts(*block) {
            if func.dfg.insts[inst].opcode() == ir::Opcode::Fma {
                func.dfg.inst_args(inst).iter().for_each(|v| of_fma[*v] = true);
            }
        }
    }
    let load = |pos: &mut FuncCursor, bits: u64| {
        let mut data = [0u8; 16];
        data[..8].copy_from_slice(&bits.to_le_bytes());
        let c = pos.func.dfg.constants.insert(data.to_vec().into());
        let v = pos.ins().vconst(types::F64X2, c);
        pos.ins().extractlane(v, 0)
    };
    let mut pos = FuncCursor::new(func);
    for block in blocks {
        pos.goto_top(*block);
        while let Some(inst) = pos.next_inst() {
            let op = pos.func.dfg.insts[inst].opcode();
            if op == ir::Opcode::Fneg {
                let v = pos.func.dfg.first_result(inst);
                let x = pos.func.dfg.inst_args(inst)[0];
                if !of_fma[v] && pos.func.dfg.value_type(v) == types::F64 {
                    let mask = load(&mut pos, 1 << 63);
                    pos.func.replace(inst).bxor(x, mask);
                }
                continue;
            }
            // The operands that an instruction reads from memory itself.
            let memory = match op {
                ir::Opcode::Fadd | ir::Opcode::Fsub | ir::Opcode::Fmul | ir::Opcode::Fdiv => 1,
                ir::Opcode::Fma => 2,
                ir::Opcode::Fcmp => continue,
                _ => usize::MAX,
            };
            // One operand can be in memory: a load right before the instruction.
            let dfg = &pos.func.dfg;
            let load_before = (pos.func.layout.prev_inst(inst))
                .filter(|prev| dfg.insts[*prev].opcode() == ir::Opcode::Load)
                .map(|prev| dfg.first_result(prev))
                .is_some_and(|v| !shared[v] && dfg.inst_args(inst).contains(&v));
            let memory = if load_before { usize::MAX } else { memory };
            for k in 0..pos.func.dfg.inst_args(inst).len() {
                if k != memory
                    && let Some(c) = f64_bits(&pos.func.dfg, pos.func.dfg.inst_args(inst)[k]).filter(|c| *c != 0)
                {
                    let v = load(&mut pos, c);
                    pos.func.dfg.inst_args_mut(inst)[k] = v;
                }
            }
        }
    }
}

fn is_pure(dfg: &ir::DataFlowGraph, inst: Inst) -> bool {
    let op = dfg.insts[inst].opcode();
    dfg.inst_results(inst).len() == 1
        && !(op.is_call()
            || op.is_branch()
            || op.is_terminator()
            || op.is_return()
            || op.can_trap()
            || op.other_side_effects()
            || op.can_load()
            || op.can_store())
}

/// Whether `op` starts a new run of straight-line code.
fn starts_run(op: &Op) -> bool {
    use we::Instruction as I;
    matches!(op, Op::Wasm(I::Block(_) | I::Loop(_) | I::If(_) | I::Else | I::End))
}

/// The locals that each run of straight-line code writes before it reads them:
/// a write dominates the reads after it in its run, so such a local needs no
/// SSA variable. The SSA builder keeps a map over the blocks for each
/// variable, which a function with many locals and blocks cannot afford.
fn straight_locals(params: usize, locals: usize, ops: &[Op]) -> Vec<bool> {
    use we::Instruction as I;
    let mut straight = vec![false; params];
    straight.resize(params + locals, true);
    let mut last_run = vec![u32::MAX; params + locals];
    let mut run = 0u32;
    for op in ops {
        if starts_run(op) {
            run += 1;
        }
        let (l, read) = match op {
            Op::Wasm(I::LocalGet(l)) => (*l as usize, true),
            Op::Wasm(I::LocalSet(l) | I::LocalTee(l)) => (*l as usize, false),
            _ => continue,
        };
        let Some(last) = last_run.get_mut(l) else { continue };
        if *last != run {
            *last = run;
            if read {
                straight[l] = false;
            }
        }
    }
    straight
}

struct Translator<'a> {
    b: FunctionBuilder<'a>,
    module: &'a mut ObjectModule,
    /// Whether the CPU has fused multiply-add.
    fma: bool,
    imports: &'a mut HashMap<String, FuncId>,
    data: &'a mut HashMap<Vec<u8>, DataId>,
    arrays: &'a mut HashMap<std::sync::Arc<CArray>, DataId>,
    statics: &'a mut HashMap<u32, DataId>,
    symbols: &'a mut HashMap<String, DataId>,
    vars: Vec<(Variable, Type)>,
    stack: Vec<Value>,
    frames: Vec<Frame>,
    ret: ResultPass,
    reachable: bool,
    /// Blocks opened in unreachable code.
    dead_depth: usize,
    /// The last operation was a `nop`: an `if` that follows is unlikely.
    after_nop: bool,
    /// A function of the runtime raised an error: the check that follows always
    /// leaves, so no value has to survive the call.
    raised: bool,
    frefs: HashMap<FuncId, ir::FuncRef>,
    /// The locals of [`straight_locals`], and their value with its run.
    straight: Vec<bool>,
    straight_vals: Vec<Option<(u32, Value)>>,
    run: u32,
    /// The number of bodies so far, and the body of each block.
    body: u32,
    bodies: SecondaryMap<Block, u32>,
}

impl Translator<'_> {
    fn pop(&mut self) -> Result<Value> {
        self.stack.pop().ok_or(INTERNAL)
    }

    fn pop_ty(&mut self, want: Type) -> Result<Value> {
        let v = self.pop()?;
        match self.b.func.dfg.value_type(v) == want {
            true => Ok(v),
            false => Err(BAD_TYPE),
        }
    }

    fn pop2(&mut self, want: Type) -> Result<(Value, Value)> {
        let y = self.pop_ty(want)?;
        let x = self.pop_ty(want)?;
        Ok((x, y))
    }

    fn bool_result(&mut self, c: Value) {
        let v = self.b.ins().uextend(types::I32, c);
        self.stack.push(v);
    }

    fn icmp(&mut self, cc: IntCC) -> Result<()> {
        // Two pointers compare as pointers.
        let pointers = self.stack.len() >= 2
            && self.stack[self.stack.len() - 2..]
                .iter()
                .all(|v| self.b.func.dfg.value_type(*v) == types::I64);
        let (x, y) = self.pop2(if pointers && matches!(cc, IntCC::Equal | IntCC::NotEqual) {
            types::I64
        } else {
            types::I32
        })?;
        let c = self.b.ins().icmp(cc, x, y);
        self.bool_result(c);
        Ok(())
    }

    fn fcmp(&mut self, cc: FloatCC) -> Result<()> {
        let (x, y) = self.pop2(types::F64)?;
        let c = self.b.ins().fcmp(cc, x, y);
        self.bool_result(c);
        Ok(())
    }

    fn i32_bin(&mut self, f: impl FnOnce(&mut FunctionBuilder, Value, Value) -> Value) -> Result<()> {
        let (x, y) = self.pop2(types::I32)?;
        let v = f(&mut self.b, x, y);
        self.stack.push(v);
        Ok(())
    }

    fn f64_bin(&mut self, f: impl FnOnce(&mut FunctionBuilder, Value, Value) -> Value) -> Result<()> {
        let (x, y) = self.pop2(types::F64)?;
        let v = f(&mut self.b, x, y);
        self.stack.push(v);
        Ok(())
    }

    fn f64_un(&mut self, f: impl FnOnce(&mut FunctionBuilder, Value) -> Value) -> Result<()> {
        let x = self.pop_ty(types::F64)?;
        let v = f(&mut self.b, x);
        self.stack.push(v);
        Ok(())
    }

    /// `i32.add`/`i32.sub`, which also move a pointer by an `i32`.
    fn add_sub(&mut self, add: bool) -> Result<()> {
        let y = self.pop()?;
        let x = self.pop()?;
        let (tx, ty) = (self.b.func.dfg.value_type(x), self.b.func.dfg.value_type(y));
        let v = match (tx, ty, add) {
            (types::I32, types::I32, true) => self.b.ins().iadd(x, y),
            (types::I32, types::I32, false) => self.b.ins().isub(x, y),
            (types::I64, types::I32, _) => {
                let y = self.sextend(y);
                match add {
                    true => self.b.ins().iadd(x, y),
                    false => self.b.ins().isub(x, y),
                }
            }
            (types::I32, types::I64, true) => {
                let x = self.sextend(x);
                self.b.ins().iadd(x, y)
            }
            _ => return Err(BAD_TYPE),
        };
        self.stack.push(v);
        Ok(())
    }

    /// `v`, an `i32`, as an `i64`; a constant as a new constant.
    fn sextend(&mut self, v: Value) -> Value {
        let dfg = &self.b.func.dfg;
        if let Some(inst) = dfg.value_def(v).inst()
            && let ir::InstructionData::UnaryImm {
                opcode: ir::Opcode::Iconst,
                imm,
            } = dfg.insts[inst]
        {
            return self.b.ins().iconst(types::I64, i64::from(imm.bits() as i32));
        }
        self.b.ins().sextend(types::I64, v)
    }

    fn address(&mut self) -> Result<Value> {
        self.pop_ty(types::I64)
    }

    fn offset(m: &we::MemArg) -> Result<i32> {
        i32::try_from(m.offset).map_err(|_| UNSUPPORTED)
    }

    fn load(&mut self, t: Type, off: i32) -> Result<()> {
        let a = self.address()?;
        let v = self.b.ins().load(t, ir::MemFlagsData::trusted(), a, off);
        self.stack.push(v);
        Ok(())
    }

    fn store(&mut self, t: Type, off: i32) -> Result<()> {
        let v = self.pop_ty(t)?;
        let a = self.address()?;
        self.b.ins().store(ir::MemFlagsData::trusted(), v, a, off);
        Ok(())
    }

    fn block_result(bt: &we::BlockType) -> Result<Option<Type>> {
        match bt {
            we::BlockType::Empty => Ok(None),
            we::BlockType::Result(we::ValType::I32) => Ok(Some(types::I32)),
            we::BlockType::Result(we::ValType::F64) => Ok(Some(types::F64)),
            _ => Err(UNSUPPORTED),
        }
    }

    fn new_frame(&mut self, bt: &we::BlockType) -> Result<Frame> {
        self.body += 1;
        Ok(Frame {
            next: None,
            header: None,
            if_branches: Vec::new(),
            body: self.body,
            height: self.stack.len(),
            result: Self::block_result(bt)?,
        })
    }

    /// The block after the `end` of the frame `i`.
    fn next_block(&mut self, i: usize) -> Result<Block> {
        let frame = self.frames.get_mut(i).ok_or(INTERNAL)?;
        if let Some(next) = frame.next {
            return Ok(next);
        }
        let next = self.b.create_block();
        if let Some(t) = frame.result {
            self.b.append_block_param(next, t);
        }
        frame.next = Some(next);
        Ok(next)
    }

    /// Cranelift reads a constant from memory only as the right operand.
    fn f64_commutative(&mut self, f: impl FnOnce(&mut FunctionBuilder, Value, Value) -> Value) -> Result<()> {
        self.f64_bin(|b, x, y| match f64_bits(&b.func.dfg, x) {
            Some(_) => f(b, y, x),
            None => f(b, x, y),
        })
    }

    fn mul_add(&mut self, form: MulAdd) -> Result<()> {
        let mut v = [
            self.pop_ty(types::F64)?,
            self.pop_ty(types::F64)?,
            self.pop_ty(types::F64)?,
        ];
        v.reverse();
        if form.addend_first {
            v.rotate_left(1);
        }
        let [x, y, z] = v;
        let v = if self.fma {
            let x = if form.neg_product { self.b.ins().fneg(x) } else { x };
            let z = if form.neg_addend { self.b.ins().fneg(z) } else { z };
            self.b.ins().fma(x, y, z)
        } else {
            self.stack.extend([x, y]);
            self.f64_commutative(|b, x, y| b.ins().fmul(x, y))?;
            let product = self.pop()?;
            match (form.neg_product, form.neg_addend) {
                (false, false) => self.b.ins().fadd(product, z),
                (false, true) => self.b.ins().fsub(product, z),
                (true, false) => self.b.ins().fsub(z, product),
                (true, true) => {
                    let product = self.b.ins().fneg(product);
                    self.b.ins().fsub(product, z)
                }
            }
        };
        self.stack.push(v);
        Ok(())
    }

    fn made_by(&self, v: Value) -> Option<ir::InstructionData> {
        let dfg = &self.b.func.dfg;
        dfg.value_def(v).inst().map(|i| dfg.insts[i])
    }

    /// The value that `v` is the negation of.
    fn negated(&self, v: Value) -> Option<Value> {
        match self.made_by(v)? {
            ir::InstructionData::Unary {
                opcode: ir::Opcode::Fneg,
                arg,
            } => Some(arg),
            _ => None,
        }
    }

    /// The factors of `v` if it is a product with a constant.
    fn scaled(&self, v: Value) -> Option<(Value, f64)> {
        let ir::InstructionData::Binary {
            opcode: ir::Opcode::Fmul,
            args: [x, y],
        } = self.made_by(v)?
        else {
            return None;
        };
        Some((x, f64::from_bits(f64_bits(&self.b.func.dfg, y)?)))
    }

    /// The opposite of `v` if a comparison made it.
    fn opposite(&mut self, v: Value) -> Option<Value> {
        let ir::InstructionData::Unary {
            opcode: ir::Opcode::Uextend,
            arg,
        } = self.made_by(v)?
        else {
            return None;
        };
        match self.made_by(arg)? {
            ir::InstructionData::IntCompare { cond, args: [x, y], .. } => {
                Some(self.b.ins().icmp(cond.complement(), x, y))
            }
            ir::InstructionData::FloatCompare { cond, args: [x, y], .. } => {
                Some(self.b.ins().fcmp(cond.complement(), x, y))
            }
            _ => None,
        }
    }

    /// Before an unlikely `if x == y`: one flag tells whether `x` and `y` are equal
    /// or unordered. Only then a cold block tests both flags.
    fn test_unordered(&mut self, frame: usize, c: Value, next: ir::Block) {
        let dfg = &self.b.func.dfg;
        let inst = |v| dfg.value_def(v).inst().map(|i| dfg.insts[i]);
        let compare = match inst(c) {
            Some(ir::InstructionData::Unary {
                opcode: ir::Opcode::Uextend,
                arg,
            }) => inst(arg),
            other => other,
        };
        let Some(ir::InstructionData::FloatCompare {
            cond: FloatCC::Equal,
            args: [x, y],
            ..
        }) = compare
        else {
            return;
        };
        let maybe = self.b.ins().fcmp(FloatCC::UnorderedOrEqual, x, y);
        let test = self.b.create_block();
        self.b.set_cold_block(test);
        let branch = self.b.ins().brif(maybe, test, &[], next, &[]);
        self.b.switch_to_block(test);
        self.frames[frame].if_branches.push(branch);
    }

    /// Start the `else` of the innermost frame, an `if`.
    fn start_else(&mut self) -> Result<()> {
        let i = self.frames.len().checked_sub(1).ok_or(INTERNAL)?;
        let branches = core::mem::take(&mut self.frames[i].if_branches);
        let next = self.frames[i].next.ok_or(INTERNAL)?;
        let els = self.b.create_block();
        for branch in branches {
            self.b.change_jump_destination(branch, next, els);
        }
        self.b.switch_to_block(els);
        self.body += 1;
        self.frames[i].body = self.body;
        self.stack.truncate(self.frames[i].height);
        Ok(())
    }

    /// The target of a branch to the frame `depth` levels out, and its argument.
    fn branch_target(&mut self, depth: u32, keep: bool) -> Result<(Block, Vec<ir::BlockArg>)> {
        let i = self.frames.len().checked_sub(1 + depth as usize).ok_or(INTERNAL)?;
        if let Some(h) = self.frames[i].header {
            return Ok((h, Vec::new()));
        }
        let result = self.frames[i].result;
        let next = self.next_block(i)?;
        let args = match result {
            None => Vec::new(),
            Some(t) => {
                let v = match keep {
                    true => *self.stack.last().ok_or(INTERNAL)?,
                    false => self.pop()?,
                };
                if self.b.func.dfg.value_type(v) != t {
                    return Err(BAD_TYPE);
                }
                vec![ir::BlockArg::Value(v)]
            }
        };
        Ok((next, args))
    }

    /// Close the innermost frame, falling through to the block after it.
    fn end(&mut self) -> Result<()> {
        if self
            .frames
            .last()
            .is_some_and(|f| !f.if_branches.is_empty() && f.result.is_some())
        {
            return Err(INTERNAL);
        }
        let frame = self.frames.pop().ok_or(INTERNAL)?;
        let result = match frame.result {
            Some(t) if self.reachable => Some(self.pop_ty(t)?),
            _ => None,
        };
        let Some(next) = frame.next else {
            // Nothing branches to the end: the code after it continues the
            // current block, or is unreachable as well.
            self.stack.truncate(frame.height);
            self.stack.extend(result);
            return Ok(());
        };
        if self.reachable {
            let args: Vec<ir::BlockArg> = result.into_iter().map(ir::BlockArg::Value).collect();
            self.b.ins().jump(next, &args);
        }
        self.b.switch_to_block(next);
        self.stack.truncate(frame.height);
        if frame.result.is_some() {
            let v = self.b.block_params(next)[0];
            self.stack.push(v);
        }
        self.reachable = true;
        Ok(())
    }

    fn op(&mut self, op: &Op) -> Result<()> {
        let types: Vec<Type> = (self.stack.iter().rev().take(3))
            .map(|v| self.b.func.dfg.value_type(*v))
            .collect();
        self.op_inner(op).inspect_err(|e| {
            if *e == BAD_TYPE {
                let types: Vec<String> = types.iter().map(Type::to_string).collect();
                crate::Codegen::lower::note_decline(|| format!("{op:?} on [{}]", types.join(", ")));
            }
        })
    }

    fn op_inner(&mut self, op: &Op) -> Result<()> {
        use we::Instruction as I;
        if !self.reachable {
            match op {
                Op::Wasm(I::Block(_) | I::Loop(_) | I::If(_)) => self.dead_depth += 1,
                Op::Wasm(I::TryTable(..) | I::Try(_)) => return Err(UNSUPPORTED),
                Op::Wasm(I::Else) if self.dead_depth == 0 => {
                    self.start_else()?;
                    self.reachable = true;
                }
                Op::Wasm(I::End) if self.dead_depth == 0 => self.end()?,
                Op::Wasm(I::End) => self.dead_depth -= 1,
                _ => {}
            }
            return Ok(());
        }
        let unlikely = core::mem::replace(&mut self.after_nop, matches!(op, Op::Wasm(I::Nop)));
        let raised = match op {
            Op::CCall(f) => matches!(&*f.name, "omc_division_by_zero" | "omc_array_bounds_error"),
            Op::Wasm(I::Drop | I::LocalGet(_) | I::I32Load(_)) => self.raised,
            _ => false,
        };
        let leaves = core::mem::replace(&mut self.raised, raised);
        let i = match op {
            Op::Wasm(i) => i,
            Op::PtrLoad(off) => return self.load(types::I64, *off as i32),
            Op::PtrStore(off) => return self.store(types::I64, *off as i32),
            Op::CCall(f) => return self.c_call(f, None),
            Op::CCallPtr(f) if f.agg.is_some() => {
                let callee = self.pop_ty(types::I64)?;
                return self.c_call(f, Some(callee));
            }
            Op::CCallPtr(f) => {
                let callee = self.pop_ty(types::I64)?;
                let mut sig = self.module.make_signature();
                sig.params = f.params.iter().map(|p| AbiParam::new(ty(*p))).collect();
                sig.returns = f.result.iter().map(|r| AbiParam::new(ty(*r))).collect();
                let sig = self.b.import_signature(sig);
                let mut args = Vec::with_capacity(f.params.len());
                for p in f.params.iter().rev() {
                    args.push(self.pop_ty(ty(*p))?);
                }
                args.reverse();
                let inst = self.b.ins().call_indirect(sig, callee, &args);
                if f.result.is_some() {
                    let v = self.b.inst_results(inst)[0];
                    self.stack.push(v);
                }
                return Ok(());
            }
            Op::CStr(s) => {
                let mut bytes = s.as_bytes().to_vec();
                bytes.push(0);
                return self.constant(bytes, 1);
            }
            Op::CInts(v) => return self.constant(v.iter().flat_map(|i| i.to_ne_bytes()).collect(), 4),
            Op::CConst(bytes) => return self.constant(bytes.to_vec(), 8),
            Op::CArray(a) => {
                let id = array_id(self.module, self.data, self.arrays, a)?;
                return self.data_address(id);
            }
            Op::CSymbol(name) => return self.symbol(name, true),
            Op::CNamed(name) => return self.symbol(name, false),
            Op::CSize(value) => {
                let v = self.b.ins().iconst(types::I64, i64::from(*value));
                self.stack.push(v);
                return Ok(());
            }
            Op::CFnAddr(f) => {
                let fref = match f.agg.as_deref() {
                    Some(agg) => {
                        let abi = c_abi(&f.params, f.result, Some(agg))?;
                        self.import_sig(&f.name, abi.params, abi.returns)?
                    }
                    None => {
                        let params: Vec<Type> = f.params.iter().map(|p| ty(*p)).collect();
                        self.import(&f.name, &params, f.result.map(ty))?
                    }
                };
                let v = self.b.ins().func_addr(types::I64, fref);
                self.stack.push(v);
                return Ok(());
            }
            Op::CLong(value) => {
                let t = match crate::Codegen::lower::c_layout::long_size() {
                    8 => types::I64,
                    _ => types::I32,
                };
                let v = self.b.ins().iconst(t, i64::from(*value));
                self.stack.push(v);
                return Ok(());
            }
            Op::F64MulAdd(form) => return self.mul_add(*form),
            Op::PtrIndex(scale) => {
                let index = self.pop()?;
                let index = match self.b.func.dfg.value_type(index) {
                    types::I32 => self.sextend(index),
                    types::I64 => index,
                    _ => return Err(BAD_TYPE),
                };
                let base = self.pop_ty(types::I64)?;
                let offset = self.b.ins().imul_imm(index, i64::from(*scale));
                let v = self.b.ins().iadd(base, offset);
                self.stack.push(v);
                return Ok(());
            }
            Op::CScratch(size) => {
                let slot = self.b.create_sized_stack_slot(ir::StackSlotData::new(
                    ir::StackSlotKind::ExplicitSlot,
                    (*size).max(8),
                    3,
                ));
                let v = self.b.ins().stack_addr(types::I64, slot, 0);
                self.stack.push(v);
                return Ok(());
            }
            Op::CStatic(n) => {
                let id = match self.statics.get(n) {
                    Some(id) => *id,
                    None => {
                        let id = self
                            .module
                            .declare_anonymous_data(true, false)
                            .map_err(|_| "Codegen: cannot declare static data")?;
                        let mut d = DataDescription::new();
                        d.define_zeroinit(4);
                        d.set_align(4);
                        self.module
                            .define_data(id, &d)
                            .map_err(|_| "Codegen: cannot define static data")?;
                        self.statics.insert(*n, id);
                        id
                    }
                };
                return self.data_address(id);
            }
        };
        match i {
            I::Nop => {}
            I::Drop => {
                self.pop()?;
            }
            I::LocalGet(l) => {
                let v = match self.straight.get(*l as usize) {
                    Some(true) => match self.straight_vals[*l as usize] {
                        Some((run, v)) if run == self.run => v,
                        _ => return Err(INTERNAL),
                    },
                    _ => {
                        let (var, _) = *self.vars.get(*l as usize).ok_or(INTERNAL)?;
                        self.b.use_var(var)
                    }
                };
                self.stack.push(v);
            }
            I::LocalSet(l) | I::LocalTee(l) => {
                let (var, t) = *self.vars.get(*l as usize).ok_or(INTERNAL)?;
                let v = self.pop_ty(t)?;
                match self.straight.get(*l as usize) {
                    Some(true) => self.straight_vals[*l as usize] = Some((self.run, v)),
                    _ => self.b.def_var(var, v),
                }
                if matches!(i, I::LocalTee(_)) {
                    self.stack.push(v);
                }
            }
            I::I32Const(c) => {
                let v = self.b.ins().iconst(types::I32, i64::from(*c));
                self.stack.push(v);
            }
            I::F64Const(c) => {
                let v = self.b.ins().f64const(f64::from_bits(c.bits()));
                self.stack.push(v);
            }
            I::I32Add => self.add_sub(true)?,
            I::I32Sub => self.add_sub(false)?,
            I::I32Mul => self.i32_bin(|b, x, y| b.ins().imul(x, y))?,
            I::I32DivS => self.i32_bin(|b, x, y| b.ins().sdiv(x, y))?,
            I::I32RemS => self.i32_bin(|b, x, y| b.ins().srem(x, y))?,
            I::I32And => self.i32_bin(|b, x, y| b.ins().band(x, y))?,
            I::I32Or => self.i32_bin(|b, x, y| b.ins().bor(x, y))?,
            I::I32DivU => self.i32_bin(|b, x, y| b.ins().udiv(x, y))?,
            I::I32RemU => self.i32_bin(|b, x, y| b.ins().urem(x, y))?,
            I::I32Xor => self.i32_bin(|b, x, y| b.ins().bxor(x, y))?,
            I::I32Shl => self.i32_bin(|b, x, y| b.ins().ishl(x, y))?,
            I::I32ShrS => self.i32_bin(|b, x, y| b.ins().sshr(x, y))?,
            I::I32ShrU => self.i32_bin(|b, x, y| b.ins().ushr(x, y))?,
            I::I32Eqz => {
                let x = self.pop()?;
                let c = match self.opposite(x) {
                    Some(c) => c,
                    None => self.b.ins().icmp_imm_s(IntCC::Equal, x, 0),
                };
                self.bool_result(c);
            }
            I::I32Eq => self.icmp(IntCC::Equal)?,
            I::I32Ne => self.icmp(IntCC::NotEqual)?,
            I::I32LtS => self.icmp(IntCC::SignedLessThan)?,
            I::I32LeS => self.icmp(IntCC::SignedLessThanOrEqual)?,
            I::I32GtS => self.icmp(IntCC::SignedGreaterThan)?,
            I::I32GeS => self.icmp(IntCC::SignedGreaterThanOrEqual)?,
            I::I32LtU => self.icmp(IntCC::UnsignedLessThan)?,
            I::I32LeU => self.icmp(IntCC::UnsignedLessThanOrEqual)?,
            I::I32GtU => self.icmp(IntCC::UnsignedGreaterThan)?,
            I::I32GeU => self.icmp(IntCC::UnsignedGreaterThanOrEqual)?,
            I::F64Add => {
                let (x, y) = self.pop2(types::F64)?;
                let v = match (self.negated(x), self.negated(y)) {
                    (_, Some(y)) => self.b.ins().fsub(x, y),
                    (Some(x), None) => self.b.ins().fsub(y, x),
                    (None, None) if f64_bits(&self.b.func.dfg, x).is_some() => self.b.ins().fadd(y, x),
                    (None, None) => self.b.ins().fadd(x, y),
                };
                self.stack.push(v);
            }
            I::F64Sub => {
                let (x, y) = self.pop2(types::F64)?;
                let v = match self.negated(y) {
                    Some(y) => self.b.ins().fadd(x, y),
                    None => self.b.ins().fsub(x, y),
                };
                self.stack.push(v);
            }
            I::F64Mul => self.f64_commutative(|b, x, y| b.ins().fmul(x, y))?,
            I::F64Div => self.f64_bin(|b, x, y| b.ins().fdiv(x, y))?,
            I::F64Min => self.f64_bin(|b, x, y| b.ins().fmin(x, y))?,
            I::F64Max => self.f64_bin(|b, x, y| b.ins().fmax(x, y))?,
            I::F64Copysign => self.f64_bin(|b, x, y| b.ins().fcopysign(x, y))?,
            I::F64Neg => {
                let x = self.pop_ty(types::F64)?;
                let v = match self.scaled(x) {
                    Some((y, c)) => {
                        let c = self.b.ins().f64const(-c);
                        self.b.ins().fmul(y, c)
                    }
                    None => self.b.ins().fneg(x),
                };
                self.stack.push(v);
            }
            I::F64Abs => self.f64_un(|b, x| b.ins().fabs(x))?,
            I::F64Sqrt => self.f64_un(|b, x| b.ins().sqrt(x))?,
            I::F64Floor => self.f64_un(|b, x| b.ins().floor(x))?,
            I::F64Ceil => self.f64_un(|b, x| b.ins().ceil(x))?,
            I::F64Trunc => self.f64_un(|b, x| b.ins().trunc(x))?,
            I::F64Nearest => self.f64_un(|b, x| b.ins().nearest(x))?,
            I::F64Eq => self.fcmp(FloatCC::Equal)?,
            I::F64Ne => self.fcmp(FloatCC::NotEqual)?,
            I::F64Lt => self.fcmp(FloatCC::LessThan)?,
            I::F64Le => self.fcmp(FloatCC::LessThanOrEqual)?,
            I::F64Gt => self.fcmp(FloatCC::GreaterThan)?,
            I::F64Ge => self.fcmp(FloatCC::GreaterThanOrEqual)?,
            I::F64ConvertI32S => {
                let x = self.pop_ty(types::I32)?;
                let v = self.b.ins().fcvt_from_sint(types::F64, x);
                self.stack.push(v);
            }
            I::F64ConvertI32U => {
                let x = self.pop_ty(types::I32)?;
                let v = self.b.ins().fcvt_from_uint(types::F64, x);
                self.stack.push(v);
            }
            // A C cast of an out-of-range value is undefined; saturate.
            I::I32TruncF64S | I::I32TruncSatF64S => {
                let x = self.pop_ty(types::F64)?;
                let v = self.b.ins().fcvt_to_sint_sat(types::I32, x);
                self.stack.push(v);
            }
            I::Select => {
                let c = self.pop_ty(types::I32)?;
                let y = self.pop()?;
                let x = self.pop()?;
                if self.b.func.dfg.value_type(x) != self.b.func.dfg.value_type(y) {
                    return Err(BAD_TYPE);
                }
                let v = self.b.ins().select(c, x, y);
                self.stack.push(v);
            }
            I::F64Load(m) => self.load(types::F64, Self::offset(m)?)?,
            I::I32Load(m) => self.load(types::I32, Self::offset(m)?)?,
            I::I32Load8U(m) => {
                let off = Self::offset(m)?;
                let a = self.address()?;
                let v = self.b.ins().uload8(types::I32, ir::MemFlagsData::trusted(), a, off);
                self.stack.push(v);
            }
            I::F64Store(m) => self.store(types::F64, Self::offset(m)?)?,
            I::I32Store(m) => self.store(types::I32, Self::offset(m)?)?,
            I::I32Store16(m) => {
                let off = Self::offset(m)?;
                let v = self.pop_ty(types::I32)?;
                let a = self.address()?;
                self.b.ins().istore16(ir::MemFlagsData::trusted(), v, a, off);
            }
            I::Block(bt) => {
                let frame = self.new_frame(bt)?;
                self.frames.push(frame);
            }
            I::Loop(bt) => {
                let mut frame = self.new_frame(bt)?;
                let header = self.b.create_block();
                self.b.ins().jump(header, &[]);
                self.b.switch_to_block(header);
                frame.header = Some(header);
                self.frames.push(frame);
            }
            I::If(bt) => {
                let c = self.pop_ty(types::I32)?;
                let frame = self.new_frame(bt)?;
                self.frames.push(frame);
                let i = self.frames.len() - 1;
                let next = self.next_block(i)?;
                let then = self.b.create_block();
                if unlikely {
                    self.b.set_cold_block(then);
                    self.test_unordered(i, c, next);
                }
                let branch = self.b.ins().brif(c, then, &[], next, &[]);
                self.b.switch_to_block(then);
                self.frames[i].if_branches.push(branch);
            }
            I::Else => {
                let frame = self.frames.last().ok_or(INTERNAL)?;
                let (next, result) = (frame.next.ok_or(INTERNAL)?, frame.result);
                let args = match result {
                    None => Vec::new(),
                    Some(t) => vec![ir::BlockArg::Value(self.pop_ty(t)?)],
                };
                self.b.ins().jump(next, &args);
                self.start_else()?;
            }
            I::End => self.end()?,
            I::Br(depth) => {
                let (dest, args) = self.branch_target(*depth, false)?;
                self.b.ins().jump(dest, &args);
                self.reachable = false;
            }
            I::BrIf(depth) if leaves => {
                self.pop_ty(types::I32)?;
                let (dest, args) = self.branch_target(*depth, false)?;
                self.b.ins().jump(dest, &args);
                self.reachable = false;
            }
            I::BrIf(depth) => {
                let c = self.pop_ty(types::I32)?;
                let (dest, args) = self.branch_target(*depth, true)?;
                let fall = self.b.create_block();
                self.b.ins().brif(c, dest, &args, fall, &[]);
                self.b.switch_to_block(fall);
            }
            I::Return => {
                self.ret()?;
                self.reachable = false;
            }
            I::Unreachable => {
                self.b.ins().trap(TrapCode::user(1).ok_or(INTERNAL)?);
                self.reachable = false;
            }
            I::Call(f) => self.call(*f)?,
            other => {
                crate::Codegen::lower::note_decline(|| {
                    let text = format!("{other:?}");
                    text.split(['(', ' ', '{']).next().unwrap_or_default().to_string()
                });
                return Err(UNSUPPORTED);
            }
        }
        Ok(())
    }

    /// A call of one of the `libm` functions the wasm module imports first.
    fn call(&mut self, index: u32) -> Result<()> {
        let (name, params, _) = BUILTINS.get(index as usize).ok_or_else(|| {
            crate::Codegen::lower::note_decline(|| "call of a wasm function".to_string());
            UNSUPPORTED
        })?;
        let params = vec![types::F64; params.len()];
        self.call_import(name, &params, Some(types::F64))
    }

    /// Push the address of the data `name` of another object: of the runtime's
    /// writable data, or of a constant of the model. On Windows the runtime's
    /// data is in its DLL, at the address in `__imp_<name>`.
    fn symbol(&mut self, name: &str, runtime: bool) -> Result<()> {
        let dll = runtime && super::machine::current().runtime_dll;
        let symbol = match dll {
            true => format!("__imp_{name}"),
            false => name.to_string(),
        };
        let id = match self.symbols.get(&symbol) {
            Some(id) => *id,
            None => {
                let id = self
                    .module
                    .declare_data(&symbol, Linkage::Import, runtime && !dll, false)
                    .map_err(|_| "Codegen: cannot declare a data symbol")?;
                self.symbols.insert(symbol, id);
                id
            }
        };
        let gv = self.module.declare_data_in_func(id, self.b.func);
        let mut v = self.b.ins().symbol_value(types::I64, gv);
        if dll {
            v = self.b.ins().load(types::I64, ir::MemFlagsData::trusted(), v, 0);
        }
        self.stack.push(v);
        Ok(())
    }

    /// Return the result: a struct in registers is read from where parameter
    /// 0 points.
    fn ret(&mut self) -> Result<()> {
        match self.ret.clone() {
            ResultPass::None => {
                self.b.ins().return_(&[]);
            }
            ResultPass::Scalar(t) => {
                let v = self.pop_ty(t)?;
                self.b.ins().return_(&[v]);
            }
            ResultPass::Sret => {
                let v = self.b.use_var(self.vars[0].0);
                self.b.ins().return_(&[v]);
            }
            ResultPass::SretX8 => {
                self.b.ins().return_(&[]);
            }
            ResultPass::Regs(ebs) => {
                let addr = self.b.use_var(self.vars[0].0);
                let vals = Self::load_eightbytes(&mut self.b, addr, &ebs);
                self.b.ins().return_(&vals);
            }
        }
        Ok(())
    }

    fn load_eightbytes(b: &mut FunctionBuilder, addr: Value, ebs: &[(Type, u32, u32)]) -> Vec<Value> {
        ebs.iter()
            .map(|(t, off, bytes)| match (*t, *bytes) {
                (types::I64, 4) => {
                    let v = b.ins().load(types::I32, ir::MemFlagsData::trusted(), addr, *off as i32);
                    b.ins().uextend(types::I64, v)
                }
                _ => b.ins().load(*t, ir::MemFlagsData::trusted(), addr, *off as i32),
            })
            .collect()
    }

    /// A call of `f`, or of `callee`, a pointer to a function of the type of `f`.
    fn c_call(&mut self, f: &CFn, callee: Option<Value>) -> Result<()> {
        let Some(agg) = f.agg.as_deref() else {
            let params: Vec<Type> = f.params.iter().map(|p| ty(*p)).collect();
            return self.call_import(&f.name, &params, f.result.map(ty));
        };
        let abi = c_abi(&f.params, f.result, Some(agg))?;
        let mut ops = Vec::with_capacity(f.params.len());
        for p in f.params.iter().rev() {
            ops.push(self.pop_ty(ty(*p))?);
        }
        ops.reverse();
        let mut args = Vec::with_capacity(abi.params.len());
        let mut dest = None;
        for (v, pass) in ops.iter().zip(&abi.pass) {
            match pass {
                ParamPass::Scalar | ParamPass::Memory | ParamPass::Sret => args.push(*v),
                ParamPass::Regs(ebs) => args.extend(Self::load_eightbytes(&mut self.b, *v, ebs)),
                ParamPass::Hidden(_) => dest = Some(*v),
                ParamPass::Pointer(size) => {
                    let slot = self.b.create_sized_stack_slot(ir::StackSlotData::new(
                        ir::StackSlotKind::ExplicitSlot,
                        size.next_multiple_of(8),
                        4,
                    ));
                    let copy = self.b.ins().stack_addr(types::I64, slot, 0);
                    let flags = ir::MemFlagsData::trusted();
                    for off in (0..*size).step_by(4) {
                        let w = self.b.ins().load(types::I32, flags, *v, off as i32);
                        self.b.ins().store(flags, w, copy, off as i32);
                    }
                    args.push(copy);
                }
            }
        }
        let inst = match callee {
            Some(callee) => {
                let mut sig = self.module.make_signature();
                sig.params = abi.params.clone();
                sig.returns = abi.returns.clone();
                let sig = self.b.import_signature(sig);
                self.b.ins().call_indirect(sig, callee, &args)
            }
            None => {
                let fref = self.import_sig(&f.name, abi.params.clone(), abi.returns.clone())?;
                self.b.ins().call(fref, &args)
            }
        };
        let results = self.b.inst_results(inst).to_vec();
        match &abi.result {
            ResultPass::None | ResultPass::Sret | ResultPass::SretX8 => {}
            ResultPass::Scalar(_) => self.stack.push(*results.first().ok_or(INTERNAL)?),
            ResultPass::Regs(ebs) => {
                let addr = dest.ok_or(INTERNAL)?;
                for ((t, off, bytes), v) in ebs.iter().zip(results) {
                    let v = match (*t, *bytes) {
                        (types::I64, 4) => self.b.ins().ireduce(types::I32, v),
                        _ => v,
                    };
                    self.b.ins().store(ir::MemFlagsData::trusted(), v, addr, *off as i32);
                }
            }
        }
        Ok(())
    }

    /// The function `name` of another object, for a call or its address.
    fn import(&mut self, name: &str, params: &[Type], result: Option<Type>) -> Result<ir::FuncRef> {
        let params = params.iter().map(|p| AbiParam::new(*p)).collect();
        let returns = result.iter().map(|r| AbiParam::new(*r)).collect();
        self.import_sig(name, params, returns)
    }

    fn import_sig(&mut self, name: &str, params: Vec<AbiParam>, returns: Vec<AbiParam>) -> Result<ir::FuncRef> {
        let id = match self.imports.get(name) {
            Some(id) => *id,
            None => {
                let mut sig = self.module.make_signature();
                sig.params = params;
                sig.returns = returns;
                let id = self
                    .module
                    .declare_function(name, Linkage::Import, &sig)
                    .map_err(|_| "Codegen: function declared twice (internal error)")?;
                self.imports.insert(name.to_string(), id);
                id
            }
        };
        Ok(match self.frefs.get(&id) {
            Some(f) => *f,
            None => {
                let f = self.module.declare_func_in_func(id, self.b.func);
                self.frefs.insert(id, f);
                f
            }
        })
    }

    fn call_import(&mut self, name: &str, params: &[Type], result: Option<Type>) -> Result<()> {
        let fref = self.import(name, params, result)?;
        let mut args = Vec::with_capacity(params.len());
        for p in params.iter().rev() {
            args.push(self.pop_ty(*p)?);
        }
        args.reverse();
        let inst = self.b.ins().call(fref, &args);
        if result.is_some() {
            let v = self.b.inst_results(inst)[0];
            self.stack.push(v);
        }
        Ok(())
    }

    /// Push the address of read-only data with these bytes.
    fn constant(&mut self, bytes: Vec<u8>, align: u64) -> Result<()> {
        let id = constant_id(self.module, self.data, &bytes, align)?;
        self.data_address(id)
    }

    fn data_address(&mut self, id: DataId) -> Result<()> {
        let gv = self.module.declare_data_in_func(id, self.b.func);
        let v = self.b.ins().symbol_value(types::I64, gv);
        self.stack.push(v);
        Ok(())
    }
}

/// The read-only data with these bytes, made once for a module.
fn constant_id(
    module: &mut ObjectModule,
    data: &mut HashMap<Vec<u8>, DataId>,
    bytes: &[u8],
    align: u64,
) -> Result<DataId> {
    if let Some(id) = data.get(bytes) {
        return Ok(*id);
    }
    let id = module
        .declare_anonymous_data(false, false)
        .map_err(|_| "Codegen: cannot declare constant data")?;
    let mut d = DataDescription::new();
    d.define(bytes.to_vec().into_boxed_slice());
    d.set_align(align);
    module
        .define_data(id, &d)
        .map_err(|_| "Codegen: cannot define constant data")?;
    data.insert(bytes.to_vec(), id);
    Ok(id)
}

/// The read-only `base_array_t` of a constant array, made once for a module.
fn array_id(
    module: &mut ObjectModule,
    data: &mut HashMap<Vec<u8>, DataId>,
    arrays: &mut HashMap<std::sync::Arc<CArray>, DataId>,
    a: &std::sync::Arc<CArray>,
) -> Result<DataId> {
    if let Some(id) = arrays.get(a) {
        return Ok(*id);
    }
    let mut bytes = vec![0u8; c_arrays::base_array_size() as usize];
    bytes[..4].copy_from_slice(&a.ndims.to_ne_bytes());
    let mut d = DataDescription::new();
    d.define(bytes.into_boxed_slice());
    d.set_align(8);
    for (off, bytes, at) in a.addresses() {
        let id = constant_id(module, data, bytes, 8)?;
        let gv = module.declare_data_in_data(id, &mut d);
        d.write_data_addr(off, gv, i64::from(at));
    }
    let id = module
        .declare_anonymous_data(false, false)
        .map_err(|_| "Codegen: cannot declare constant data")?;
    module
        .define_data(id, &d)
        .map_err(|_| "Codegen: cannot define constant data")?;
    arrays.insert(a.clone(), id);
    Ok(id)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Codegen::lower::mem_arg;
    use we::Instruction as I;

    #[test]
    fn a_sum_of_products_keeps_its_order() {
        let mut ops = vec![I::LocalGet(0)];
        for i in 0..3 {
            let p = 24 * i;
            ops.extend([
                I::LocalGet(0),
                I::F64Load(mem_arg(p, 3)),
                I::LocalGet(0),
                I::F64Load(mem_arg(p + 8, 3)),
                I::F64Mul,
            ]);
            if i > 0 {
                ops.push(I::F64Add);
            }
            ops.extend([I::LocalGet(0), I::I32Load(mem_arg(p + 16, 2)), I::BrIf(0)]);
        }
        ops.extend([I::F64Store(mem_arg(0, 3)), I::End]);
        let ops: Vec<Op> = ops.into_iter().map(Op::Wasm).collect();
        let mut module = NativeModule::new("m").unwrap();
        module
            .define(&[Def {
                name: "f",
                params: &[VTy::Ptr],
                result: None,
                locals: &[],
                ops: &ops,
                agg: None,
            }])
            .unwrap();
        let func = &module.ctx.func;
        let order: Vec<String> = (func.layout.blocks())
            .flat_map(|b| func.layout.block_insts(b))
            .map(|i| func.dfg.insts[i].opcode().to_string())
            .filter(|op| ["load", "fmul", "fadd", "brif", "store"].contains(&op.as_str()))
            .collect();
        assert_eq!(
            order.join(" "),
            "load load fmul load brif load load fmul fadd load brif load load fmul fadd load brif store"
        );
    }

    /// The opcodes of a function of `ops` with two `f64` parameters.
    fn opcodes(ops: Vec<I<'static>>, result: VTy) -> String {
        let ops: Vec<Op> = ops.into_iter().map(Op::Wasm).collect();
        let mut module = NativeModule::new("m").unwrap();
        module
            .define(&[Def {
                name: "f",
                params: &[VTy::F64, VTy::F64],
                result: Some(result),
                locals: &[],
                ops: &ops,
                agg: None,
            }])
            .unwrap();
        let func = &module.ctx.func;
        (func.layout.blocks())
            .flat_map(|b| func.layout.block_insts(b))
            .map(|i| func.dfg.insts[i].opcode().to_string())
            .collect::<Vec<_>>()
            .join(" ")
    }

    #[test]
    fn an_index_is_checked_once() {
        let check = |n: i32| {
            let index = [I::LocalGet(1), I::I32Const(1), I::I32Sub, I::I32Const(n), I::I32GeU];
            let leave = [I::If(we::BlockType::Empty), I::F64Const(0.0.into()), I::Return, I::End];
            let double = [I::LocalGet(0), I::LocalGet(0), I::F64Add, I::LocalSet(0)];
            [&index[..], &leave, &double].concat()
        };
        let branches = |second: i32| {
            let ops = [check(10), check(second), vec![I::LocalGet(0), I::End]].concat();
            let ops: Vec<Op> = ops.into_iter().map(Op::Wasm).collect();
            let mut module = NativeModule::new("m").unwrap();
            module
                .define(&[Def {
                    name: "f",
                    params: &[VTy::F64, VTy::I32],
                    result: Some(VTy::F64),
                    locals: &[],
                    ops: &ops,
                    agg: None,
                }])
                .unwrap();
            let func = &module.ctx.func;
            cranelift_codegen::verify_function(func, module.module.isa()).unwrap();
            let last = func.layout.blocks().filter_map(|b| func.layout.last_inst(b));
            last.filter(|i| func.dfg.insts[*i].opcode() == ir::Opcode::Brif).count()
        };
        assert_eq!(branches(10), 1);
        assert_eq!(branches(5), 2);
    }

    #[test]
    fn negations_go_into_the_operation() {
        let [x, y] = [I::LocalGet(0), I::LocalGet(1)];
        let minus = opcodes(vec![x.clone(), y.clone(), I::F64Neg, I::F64Add, I::End], VTy::F64);
        assert_eq!(minus, "fsub return");
        let scaled = vec![y, I::F64Const(3.0.into()), I::F64Mul, I::F64Neg, I::End];
        assert_eq!(opcodes(scaled, VTy::F64), "f64const fmul return");
        let not_less = vec![x, I::LocalGet(1), I::F64Lt, I::I32Eqz, I::End];
        assert_eq!(opcodes(not_less, VTy::I32), "fcmp uextend return");
    }

    #[test]
    fn a_math_function_is_called_once() {
        let sin = I::Call(BUILTINS.iter().position(|(name, ..)| *name == "sin").unwrap() as u32);
        let [x, y] = [I::LocalGet(0), I::LocalGet(1)];
        let sum = [x.clone(), y.clone(), I::F64Add, sin.clone()];
        let twice = [&sum[..], &sum, &[I::F64Mul, I::End]].concat();
        let calls = |ops| opcodes(ops, VTy::F64).matches("call").count();
        assert_eq!(calls(twice), 1);
        let other = vec![x, sin.clone(), y, sin, I::F64Mul, I::End];
        assert_eq!(calls(other), 2);
    }

    #[test]
    #[cfg(target_arch = "x86_64")]
    fn constants_for_registers_are_loaded() {
        let inverse = vec![I::F64Const(1.0.into()), I::LocalGet(0), I::F64Div, I::End];
        let ops = opcodes(inverse, VTy::F64);
        assert!(ops.contains("vconst extractlane fdiv"), "{ops}");
    }

    #[test]
    fn an_unlikely_call_needs_no_registers() {
        let g = std::sync::Arc::new(CFn::runtime("g", &[VTy::F64], Some(VTy::F64)));
        let call = [I::LocalGet(0).into(), Op::CCall(g), I::LocalSet(0).into()];
        let calls_conv = |start: &[I<'static>], end: &[I<'static>]| {
            let wasm = |ops: &[I<'static>]| ops.iter().cloned().map(Op::Wasm).collect::<Vec<_>>();
            let ops = [wasm(start), call.to_vec(), wasm(end)].concat();
            let mut module = NativeModule::new("m").unwrap();
            module
                .define(&[Def {
                    name: "f",
                    params: &[VTy::F64, VTy::I32],
                    result: Some(VTy::F64),
                    locals: &[],
                    ops: &ops,
                    agg: None,
                }])
                .unwrap();
            let func = &module.ctx.func;
            cranelift_codegen::verify_function(func, module.module.isa()).unwrap();
            (func.layout.blocks())
                .flat_map(|b| func.layout.block_insts(b))
                .filter_map(|i| func.dfg.call_signature(i))
                .map(|s| func.dfg.signatures[s].call_conv.to_string())
                .collect::<Vec<_>>()
        };
        let end = [I::End, I::LocalGet(0), I::End];
        let test = [I::LocalGet(1), I::Nop, I::If(we::BlockType::Empty)];
        assert_eq!(calls_conv(&test, &end), ["preserve_all"]);
        assert_ne!(
            calls_conv(&test[..1], &[I::Drop, I::LocalGet(0), I::End]),
            ["preserve_all"]
        );
        let likely = [I::LocalGet(1), I::If(we::BlockType::Empty)];
        assert_ne!(calls_conv(&likely, &end), ["preserve_all"]);
    }
}
