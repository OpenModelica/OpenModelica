//! Native code for function bodies of `Op`s: each body is translated to
//! Cranelift IR and the functions are collected in one object file.
//!
//! A value is an `i32`, an `f64` or a pointer. An address must be a pointer: a
//! load or store through an `i32` is an access to wasm linear memory, which has
//! no native meaning, and fails the translation.

use cranelift_codegen::ir::condcodes::{FloatCC, IntCC};
use cranelift_codegen::ir::{self, AbiParam, Block, InstBuilder, TrapCode, Type, Value, types};
use cranelift_codegen::settings::{self, Configurable};
use cranelift_frontend::{FunctionBuilder, FunctionBuilderContext, Variable};
use cranelift_module::{DataDescription, DataId, FuncId, Linkage, Module};
use cranelift_object::{ObjectBuilder, ObjectModule};
use wasm_encoder as we;

use metamodelica::Result;

use crate::CodegenWasmJitFunctions::{BUILTINS, CFn, HashMap, Op, VTy};

const UNSUPPORTED: &str = "CodegenNative: operation not lowered to native code";
const BAD_TYPE: &str = "CodegenNative: operand type not lowered to native code";
const INTERNAL: &str = "CodegenNative: malformed function body (internal error)";

fn ty(v: VTy) -> Type {
    match v {
        VTy::I32 => types::I32,
        VTy::F64 => types::F64,
        VTy::Ptr => types::I64,
    }
}

/// A function `result name(params)` with its other locals and its body.
pub(crate) struct Def<'a> {
    pub(crate) name: &'a str,
    pub(crate) params: &'a [VTy],
    pub(crate) result: Option<VTy>,
    pub(crate) locals: &'a [VTy],
    pub(crate) ops: &'a [Op],
}

pub(crate) struct NativeModule {
    module: ObjectModule,
    ctx: cranelift_codegen::Context,
    fctx: FunctionBuilderContext,
    imports: HashMap<String, FuncId>,
    /// Constant data by content.
    data: HashMap<Vec<u8>, DataId>,
    /// `Op::CStatic` data by number.
    statics: HashMap<u32, DataId>,
    symbols: HashMap<String, DataId>,
}

struct Frame {
    /// The block after the frame's `end`.
    next: Block,
    /// A loop's header, which a branch to the frame targets.
    header: Option<Block>,
    /// An `if` without its `else` yet.
    else_block: Option<Block>,
    height: usize,
    result: Option<Type>,
}

impl NativeModule {
    pub(crate) fn new(name: &str) -> Result<Self> {
        let mut flags = settings::builder();
        for (k, v) in [("opt_level", "speed"), ("is_pic", "true")] {
            flags
                .set(k, v)
                .map_err(|_| "CodegenNative: Cranelift setting rejected")?;
        }
        // The baseline instruction set of the host architecture, as a C compiler
        // uses without `-march`.
        let isa = cranelift_native::builder_with_options(false)?
            .finish(settings::Flags::new(flags))
            .map_err(|_| "CodegenNative: host not supported by Cranelift")?;
        let builder = ObjectBuilder::new(isa, name, cranelift_module::default_libcall_names())
            .map_err(|_| "CodegenNative: object format not supported")?;
        let module = ObjectModule::new(builder);
        let ctx = module.make_context();
        Ok(NativeModule {
            module,
            ctx,
            fctx: FunctionBuilderContext::new(),
            imports: HashMap::default(),
            data: HashMap::default(),
            statics: HashMap::default(),
            symbols: HashMap::default(),
        })
    }

    /// Define the exported functions, all or none: nothing is added to the object
    /// when a body cannot be translated.
    pub(crate) fn define(&mut self, functions: &[Def]) -> Result<()> {
        let mut built = Vec::with_capacity(functions.len());
        for f in functions {
            self.module.clear_context(&mut self.ctx);
            self.ctx.func.signature.params = f.params.iter().map(|p| AbiParam::new(ty(*p))).collect();
            self.ctx.func.signature.returns = f.result.iter().map(|r| AbiParam::new(ty(*r))).collect();
            let translated = self.translate(f).and_then(|()| {
                cranelift_codegen::verify_function(&self.ctx.func, self.module.isa())
                    .map_err(|_| "CodegenNative: generated IR does not verify (internal error)")
            });
            if let Err(e) = translated {
                self.fctx = FunctionBuilderContext::new();
                return Err(e);
            }
            built.push(core::mem::replace(&mut self.ctx.func, ir::Function::new()));
        }
        for (f, func) in functions.iter().zip(built) {
            self.module.clear_context(&mut self.ctx);
            self.ctx.func = func;
            let id = self
                .module
                .declare_function(f.name, Linkage::Export, &self.ctx.func.signature)
                .map_err(|_| "CodegenNative: duplicate function")?;
            self.module
                .define_function(id, &mut self.ctx)
                .map_err(|_| "CodegenNative: Cranelift failed to compile a function")?;
        }
        Ok(())
    }

    /// Define the exported constant `name`: the addresses of `functions`, each
    /// a `void` function of `params` pointers.
    pub(crate) fn define_table(&mut self, name: &str, functions: &[String], params: usize) -> Result<()> {
        const FAILED: &str = "CodegenNative: cannot define a function table";
        let mut sig = self.module.make_signature();
        sig.params = vec![AbiParam::new(types::I64); params];
        let mut data = DataDescription::new();
        data.define(vec![0u8; 8 * functions.len()].into_boxed_slice());
        data.set_align(8);
        for (i, f) in functions.iter().enumerate() {
            let id = match self.imports.get(f) {
                Some(id) => *id,
                None => {
                    let id = self
                        .module
                        .declare_function(f, Linkage::Import, &sig)
                        .map_err(|_| FAILED)?;
                    self.imports.insert(f.clone(), id);
                    id
                }
            };
            let fref = self.module.declare_func_in_data(id, &mut data);
            data.write_function_addr(8 * i as u32, fref);
        }
        let id = self
            .module
            .declare_data(name, Linkage::Export, false, false)
            .map_err(|_| FAILED)?;
        self.module.define_data(id, &data).map_err(|_| FAILED)
    }

    /// Define the exported constant `name`: the addresses of constant data, each
    /// `(bytes, alignment)`.
    pub(crate) fn define_pointers(&mut self, name: &str, targets: &[(Vec<u8>, u64)]) -> Result<()> {
        const FAILED: &str = "CodegenNative: cannot define a table of constants";
        let mut data = DataDescription::new();
        data.define(vec![0u8; 8 * targets.len().max(1)].into_boxed_slice());
        data.set_align(8);
        for (i, (bytes, align)) in targets.iter().enumerate() {
            let id = constant_id(&mut self.module, &mut self.data, bytes, *align)?;
            let gv = self.module.declare_data_in_data(id, &mut data);
            data.write_data_addr(8 * i as u32, gv, 0);
        }
        let id = self
            .module
            .declare_data(name, Linkage::Export, false, false)
            .map_err(|_| FAILED)?;
        self.module.define_data(id, &data).map_err(|_| FAILED)
    }

    /// Define the exported data `name`: `size` bytes that start as zero.
    pub(crate) fn define_zeroed(&mut self, name: &str, size: usize) -> Result<()> {
        const FAILED: &str = "CodegenNative: cannot define static data";
        let mut data = DataDescription::new();
        data.define_zeroinit(size);
        data.set_align(8);
        let id = self
            .module
            .declare_data(name, Linkage::Export, true, false)
            .map_err(|_| FAILED)?;
        self.module.define_data(id, &data).map_err(|_| FAILED)
    }

    pub(crate) fn finish(self) -> Result<Vec<u8>> {
        self.module
            .finish()
            .emit()
            .map_err(|_| "CodegenNative: failed to write the object file")
    }

    fn translate(&mut self, f: &Def) -> Result<()> {
        let Def {
            params,
            result,
            locals,
            ops,
            ..
        } = f;
        let result = result.map(ty);
        let NativeModule {
            module,
            ctx,
            fctx,
            imports,
            data,
            statics,
            symbols,
        } = self;
        let mut b = FunctionBuilder::new(&mut ctx.func, fctx);
        let entry = b.create_block();
        b.append_block_params_for_function_params(entry);
        b.switch_to_block(entry);
        let mut vars: Vec<(Variable, Type)> = Vec::with_capacity(params.len() + locals.len());
        for (i, p) in params.iter().enumerate() {
            let var = b.declare_var(ty(*p));
            let v = b.block_params(entry)[i];
            b.def_var(var, v);
            vars.push((var, ty(*p)));
        }
        for l in locals.iter() {
            let t = ty(*l);
            let var = b.declare_var(t);
            let zero = match t {
                types::F64 => b.ins().f64const(0.0),
                _ => b.ins().iconst(t, 0),
            };
            b.def_var(var, zero);
            vars.push((var, t));
        }
        let exit = b.create_block();
        if let Some(r) = result {
            b.append_block_param(exit, r);
        }
        let mut t = Translator {
            b,
            module,
            imports,
            data,
            statics,
            symbols,
            vars,
            stack: Vec::new(),
            frames: vec![Frame {
                next: exit,
                header: None,
                else_block: None,
                height: 0,
                result,
            }],
            fn_result: result,
            reachable: true,
            dead_depth: 0,
            after_nop: false,
            frefs: HashMap::default(),
        };
        for op in ops.iter() {
            t.op(op)?;
        }
        if !t.frames.is_empty() {
            return Err(INTERNAL);
        }
        match result {
            Some(r) => {
                let v = t.pop_ty(r)?;
                t.b.ins().return_(&[v]);
            }
            None => {
                t.b.ins().return_(&[]);
            }
        }
        t.b.seal_all_blocks();
        let config = t.module.target_config();
        t.b.finalize(config);
        Ok(())
    }
}

struct Translator<'a> {
    b: FunctionBuilder<'a>,
    module: &'a mut ObjectModule,
    imports: &'a mut HashMap<String, FuncId>,
    data: &'a mut HashMap<Vec<u8>, DataId>,
    statics: &'a mut HashMap<u32, DataId>,
    symbols: &'a mut HashMap<String, DataId>,
    vars: Vec<(Variable, Type)>,
    stack: Vec<Value>,
    frames: Vec<Frame>,
    fn_result: Option<Type>,
    reachable: bool,
    /// Blocks opened in unreachable code.
    dead_depth: usize,
    /// The last operation was a `nop`: an `if` that follows is unlikely.
    after_nop: bool,
    frefs: HashMap<FuncId, ir::FuncRef>,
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
        let (x, y) = self.pop2(types::I32)?;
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
                let y = self.b.ins().sextend(types::I64, y);
                match add {
                    true => self.b.ins().iadd(x, y),
                    false => self.b.ins().isub(x, y),
                }
            }
            (types::I32, types::I64, true) => {
                let x = self.b.ins().sextend(types::I64, x);
                self.b.ins().iadd(x, y)
            }
            _ => return Err(BAD_TYPE),
        };
        self.stack.push(v);
        Ok(())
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
        let result = Self::block_result(bt)?;
        let next = self.b.create_block();
        if let Some(t) = result {
            self.b.append_block_param(next, t);
        }
        Ok(Frame {
            next,
            header: None,
            else_block: None,
            height: self.stack.len(),
            result,
        })
    }

    /// The target of a branch to the frame `depth` levels out, and its argument.
    fn branch_target(&mut self, depth: u32, keep: bool) -> Result<(Block, Vec<ir::BlockArg>)> {
        let i = self.frames.len().checked_sub(1 + depth as usize).ok_or(INTERNAL)?;
        let (next, header, result) = (self.frames[i].next, self.frames[i].header, self.frames[i].result);
        if let Some(h) = header {
            return Ok((h, Vec::new()));
        }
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
        let frame = self.frames.pop().ok_or(INTERNAL)?;
        if self.reachable {
            let args = match frame.result {
                None => Vec::new(),
                Some(t) => vec![ir::BlockArg::Value(self.pop_ty(t)?)],
            };
            self.b.ins().jump(frame.next, &args);
        }
        if let Some(e) = frame.else_block {
            if frame.result.is_some() {
                return Err(INTERNAL);
            }
            self.b.switch_to_block(e);
            self.b.ins().jump(frame.next, &[]);
        }
        self.b.switch_to_block(frame.next);
        self.stack.truncate(frame.height);
        if frame.result.is_some() {
            let v = self.b.block_params(frame.next)[0];
            self.stack.push(v);
        }
        self.reachable = true;
        Ok(())
    }

    fn op(&mut self, op: &Op) -> Result<()> {
        use we::Instruction as I;
        if !self.reachable {
            match op {
                Op::Wasm(I::Block(_) | I::Loop(_) | I::If(_)) => self.dead_depth += 1,
                Op::Wasm(I::TryTable(..) | I::Try(_)) => return Err(UNSUPPORTED),
                Op::Wasm(I::Else) if self.dead_depth == 0 => {
                    let frame = self.frames.last_mut().ok_or(INTERNAL)?;
                    let e = frame.else_block.take().ok_or(INTERNAL)?;
                    let height = frame.height;
                    self.b.switch_to_block(e);
                    self.stack.truncate(height);
                    self.reachable = true;
                }
                Op::Wasm(I::End) if self.dead_depth == 0 => self.end()?,
                Op::Wasm(I::End) => self.dead_depth -= 1,
                _ => {}
            }
            return Ok(());
        }
        let unlikely = core::mem::replace(&mut self.after_nop, matches!(op, Op::Wasm(I::Nop)));
        let i = match op {
            Op::Wasm(i) => i,
            Op::PtrLoad(off) => return self.load(types::I64, *off as i32),
            Op::PtrStore(off) => return self.store(types::I64, *off as i32),
            Op::CCall(f) => return self.c_call(f),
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
            Op::CSymbol(name) => return self.symbol(name, true),
            Op::CNamed(name) => return self.symbol(name, false),
            Op::CSize(value) => {
                let v = self.b.ins().iconst(types::I64, i64::from(*value));
                self.stack.push(v);
                return Ok(());
            }
            Op::CFnAddr(f) => {
                let params: Vec<Type> = f.params.iter().map(|p| ty(*p)).collect();
                let fref = self.import(&f.name, &params, f.result.map(ty))?;
                let v = self.b.ins().func_addr(types::I64, fref);
                self.stack.push(v);
                return Ok(());
            }
            Op::CLong(value) => {
                let t = match core::mem::size_of::<core::ffi::c_long>() {
                    8 => types::I64,
                    _ => types::I32,
                };
                let v = self.b.ins().iconst(t, i64::from(*value));
                self.stack.push(v);
                return Ok(());
            }
            Op::PtrIndex(scale) => {
                let index = self.pop()?;
                let index = match self.b.func.dfg.value_type(index) {
                    types::I32 => self.b.ins().sextend(types::I64, index),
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
                let slot =
                    self.b
                        .create_sized_stack_slot(ir::StackSlotData::new(ir::StackSlotKind::ExplicitSlot, *size, 3));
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
                            .map_err(|_| "CodegenNative: cannot declare static data")?;
                        let mut d = DataDescription::new();
                        d.define_zeroinit(4);
                        d.set_align(4);
                        self.module
                            .define_data(id, &d)
                            .map_err(|_| "CodegenNative: cannot define static data")?;
                        self.statics.insert(*n, id);
                        id
                    }
                };
                let gv = self.module.declare_data_in_func(id, self.b.func);
                let v = self.b.ins().symbol_value(types::I64, gv);
                self.stack.push(v);
                return Ok(());
            }
        };
        match i {
            I::Nop => {}
            I::Drop => {
                self.pop()?;
            }
            I::LocalGet(l) => {
                let (var, _) = *self.vars.get(*l as usize).ok_or(INTERNAL)?;
                let v = self.b.use_var(var);
                self.stack.push(v);
            }
            I::LocalSet(l) | I::LocalTee(l) => {
                let (var, t) = *self.vars.get(*l as usize).ok_or(INTERNAL)?;
                let v = self.pop_ty(t)?;
                self.b.def_var(var, v);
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
                let c = self.b.ins().icmp_imm_s(IntCC::Equal, x, 0);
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
            I::F64Add => self.f64_bin(|b, x, y| b.ins().fadd(x, y))?,
            I::F64Sub => self.f64_bin(|b, x, y| b.ins().fsub(x, y))?,
            I::F64Mul => self.f64_bin(|b, x, y| b.ins().fmul(x, y))?,
            I::F64Div => self.f64_bin(|b, x, y| b.ins().fdiv(x, y))?,
            I::F64Min => self.f64_bin(|b, x, y| b.ins().fmin(x, y))?,
            I::F64Max => self.f64_bin(|b, x, y| b.ins().fmax(x, y))?,
            I::F64Copysign => self.f64_bin(|b, x, y| b.ins().fcopysign(x, y))?,
            I::F64Neg => self.f64_un(|b, x| b.ins().fneg(x))?,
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
            I::F64Store(m) => self.store(types::F64, Self::offset(m)?)?,
            I::I32Store(m) => self.store(types::I32, Self::offset(m)?)?,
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
                let mut frame = self.new_frame(bt)?;
                let (then, els) = (self.b.create_block(), self.b.create_block());
                if unlikely {
                    self.b.set_cold_block(then);
                }
                self.b.ins().brif(c, then, &[], els, &[]);
                self.b.switch_to_block(then);
                frame.else_block = Some(els);
                self.frames.push(frame);
            }
            I::Else => {
                let frame = self.frames.last_mut().ok_or(INTERNAL)?;
                let e = frame.else_block.take().ok_or(INTERNAL)?;
                let (next, height, result) = (frame.next, frame.height, frame.result);
                let args = match result {
                    None => Vec::new(),
                    Some(t) => vec![ir::BlockArg::Value(self.pop_ty(t)?)],
                };
                self.b.ins().jump(next, &args);
                self.b.switch_to_block(e);
                self.stack.truncate(height);
            }
            I::End => self.end()?,
            I::Br(depth) => {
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
                match self.fn_result {
                    Some(r) => {
                        let v = self.pop_ty(r)?;
                        self.b.ins().return_(&[v]);
                    }
                    None => {
                        self.b.ins().return_(&[]);
                    }
                }
                self.reachable = false;
            }
            I::Unreachable => {
                self.b.ins().trap(TrapCode::user(1).ok_or(INTERNAL)?);
                self.reachable = false;
            }
            I::Call(f) => self.call(*f)?,
            other => {
                crate::CodegenWasmJitFunctions::note_decline(|| {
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
            crate::CodegenWasmJitFunctions::note_decline(|| {
                let rt = index as usize - BUILTINS.len();
                match crate::CodegenWasmJitFunctions::RT_BUILTINS.get(rt) {
                    Some(f) => f.0.to_string(),
                    None => "call of a wasm function".to_string(),
                }
            });
            UNSUPPORTED
        })?;
        let params = vec![types::F64; params.len()];
        self.call_import(name, &params, Some(types::F64))
    }

    /// Push the address of the data `name` of another object.
    fn symbol(&mut self, name: &str, writable: bool) -> Result<()> {
        let id = match self.symbols.get(name) {
            Some(id) => *id,
            None => {
                let id = self
                    .module
                    .declare_data(name, Linkage::Import, writable, false)
                    .map_err(|_| "CodegenNative: cannot declare a data symbol")?;
                self.symbols.insert(name.to_string(), id);
                id
            }
        };
        let gv = self.module.declare_data_in_func(id, self.b.func);
        let v = self.b.ins().symbol_value(types::I64, gv);
        self.stack.push(v);
        Ok(())
    }

    fn c_call(&mut self, f: &CFn) -> Result<()> {
        let params: Vec<Type> = f.params.iter().map(|p| ty(*p)).collect();
        self.call_import(&f.name, &params, f.result.map(ty))
    }

    /// The function `name` of another object, for a call or its address.
    fn import(&mut self, name: &str, params: &[Type], result: Option<Type>) -> Result<ir::FuncRef> {
        let id = match self.imports.get(name) {
            Some(id) => *id,
            None => {
                let mut sig = self.module.make_signature();
                sig.params = params.iter().map(|p| AbiParam::new(*p)).collect();
                sig.returns = result.iter().map(|r| AbiParam::new(*r)).collect();
                let id = self
                    .module
                    .declare_function(name, Linkage::Import, &sig)
                    .map_err(|_| "CodegenNative: function declared twice (internal error)")?;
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
        .map_err(|_| "CodegenNative: cannot declare constant data")?;
    let mut d = DataDescription::new();
    d.define(bytes.to_vec().into_boxed_slice());
    d.set_align(align);
    module
        .define_data(id, &d)
        .map_err(|_| "CodegenNative: cannot define constant data")?;
    data.insert(bytes.to_vec(), id);
    Ok(id)
}
