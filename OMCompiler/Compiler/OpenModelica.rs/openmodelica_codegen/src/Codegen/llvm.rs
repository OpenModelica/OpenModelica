//! Native code for function bodies of `Op`s through LLVM, for
//! `--simCodeTarget=llvm`: the same input and C ABI as [`super::clif`].
//!
//! Locals and block results live in stack slots of the entry block, which
//! SROA turns into SSA values. `-O` sets the optimization level,
//! `OMC_LLVM_PASSES` replaces the pass pipeline,
//! `OMC_LLVM_CPU` the CPU (default: [`super::machine::Cpu`]),
//! `OMC_LLVM_OPTIONS` passes LLVM command line options and
//! `OMC_LLVM_DUMP` writes the optimized IR next to each object file.

use std::ffi::{CStr, CString, c_char, c_uint};
use std::ptr::null_mut;
use std::sync::Once;

use llvm_sys::analysis::{LLVMVerifierFailureAction, LLVMVerifyFunction};
use llvm_sys::core::*;
use llvm_sys::prelude::*;
use llvm_sys::target::*;
use llvm_sys::target_machine::*;
use llvm_sys::transforms::pass_builder::*;
use llvm_sys::{LLVMDLLStorageClass, LLVMIntPredicate as IP, LLVMLinkage, LLVMRealPredicate as RP, LLVMUnnamedAddr};
use wasm_encoder as we;

use metamodelica::Result;

use super::clif::{ParamPass, ResultPass, c_abi};
use super::native::{Def, Field};
use super::scalar_arrays::read_before_write;
use crate::Codegen::lower::{BUILTINS, CArray, CFn, HashMap, MulAdd, Op, VTy};

const UNSUPPORTED: &str = "Codegen: operation not lowered to LLVM";
const BAD_TYPE: &str = "Codegen: operand type not lowered to LLVM";
const INTERNAL: &str = "Codegen: malformed function body (internal error)";
const NONAME: *const c_char = c"".as_ptr();

static INIT: Once = Once::new();

fn cstring(s: &str) -> CString {
    CString::new(s.replace('\0', "")).unwrap_or_default()
}

/// Takes an LLVM message and disposes it.
unsafe fn message(m: *mut c_char) -> String {
    if m.is_null() {
        return String::new();
    }
    let s = unsafe { CStr::from_ptr(m) }.to_string_lossy().into_owned();
    unsafe { LLVMDisposeMessage(m) };
    s
}

struct Types {
    void: LLVMTypeRef,
    i1: LLVMTypeRef,
    i8: LLVMTypeRef,
    i16: LLVMTypeRef,
    i32: LLVMTypeRef,
    i64: LLVMTypeRef,
    f64: LLVMTypeRef,
    ptr: LLVMTypeRef,
}

pub(crate) struct LlvmModule {
    ctx: LLVMContextRef,
    module: LLVMModuleRef,
    builder: LLVMBuilderRef,
    tm: LLVMTargetMachineRef,
    t: Types,
    /// Constant data by content.
    data: HashMap<Vec<u8>, LLVMValueRef>,
    arrays: HashMap<std::sync::Arc<CArray>, LLVMValueRef>,
    /// `Op::CStatic` data by number.
    statics: HashMap<u32, LLVMValueRef>,
    intrinsics: HashMap<&'static str, (LLVMValueRef, LLVMTypeRef)>,
    opt: u8,
    /// Whether the CPU has fused multiply-add.
    fma: bool,
}

impl Drop for LlvmModule {
    fn drop(&mut self) {
        unsafe {
            LLVMDisposeBuilder(self.builder);
            LLVMDisposeModule(self.module);
            LLVMDisposeTargetMachine(self.tm);
            LLVMContextDispose(self.ctx);
        }
    }
}

const REAL_POW: &str = "real_real_pow";
/// [`real_pow_ops`] in a module.
const REAL_POW_COPY: &str = "omc_real_pow";

/// `real_real_pow` as code that LLVM simplifies for a constant exponent: with
/// `fma`, `exact_pow` of the C runtime (util/utility.c), also for quarters.
fn real_pow_ops(fma: bool) -> Vec<Op> {
    use we::Instruction as I;
    let [base, exponent, size, r, re, p, pe, h, n] = [0, 1, 2, 3, 4, 5, 6, 7, 8];
    let get = I::LocalGet;
    let set = I::LocalSet;
    let num = |x: f64| I::F64Const(x.into());
    let when = || I::If(we::BlockType::Empty);
    let call =
        |name, params: &'static [VTy]| Op::CCall(std::sync::Arc::new(CFn::runtime(name, params, Some(VTy::F64))));
    let fused = || call("llvm.fma.f64", &[VTy::F64; 3]);
    let mut ops: Vec<Op> = Vec::new();
    macro_rules! ops {
        ($($op:expr),* $(,)?) => { ops.extend([$(Op::Wasm($op)),*]) };
    }
    // `x + xe` times `y + ye`; `exact` if both errors are 0.
    macro_rules! mul {
        ($x:expr, $xe:expr, $y:expr, $ye:expr, $exact:expr) => {
            ops![get($x), get($y), I::F64Mul, set(h)];
            ops![get($x), get($y), get(h), I::F64Neg];
            ops.push(fused());
            if !$exact {
                ops![
                    get($x),
                    get($ye),
                    I::F64Mul,
                    get($xe),
                    get($y),
                    I::F64Mul,
                    I::F64Add,
                    I::F64Add
                ];
            }
            ops![set($xe), get(h), set($x)];
        };
    }
    ops![get(exponent), num(1.0), I::F64Eq, when(), get(base), I::Return, I::End];
    if fma {
        ops![
            get(exponent),
            I::F64Abs,
            num(4.0),
            I::F64Mul,
            I::LocalTee(size),
            num(32.0),
            I::F64Le,
            when()
        ];
        ops![
            get(size),
            I::I32TruncSatF64S,
            I::LocalTee(n),
            I::F64ConvertI32S,
            get(size),
            I::F64Eq
        ];
        ops![
            get(base),
            num(1e-250),
            I::F64Gt,
            get(n),
            I::I32Const(3),
            I::I32And,
            I::I32Eqz,
            I::I32Or
        ];
        // An odd number of quarters above 2 is not faster than `pow`.
        ops![
            get(n),
            I::I32Const(8),
            I::I32LtS,
            get(n),
            I::I32Const(1),
            I::I32And,
            I::I32Eqz,
            I::I32Or
        ];
        ops![I::I32And, I::I32And, when(), num(1.0), set(r), num(0.0), set(re)];
        ops![get(n), I::I32Const(3), I::I32And, when()];
        ops![get(base), I::F64Sqrt, I::LocalTee(p), I::F64Neg, get(p), get(base)];
        ops.push(fused());
        ops![get(p), get(p), I::F64Add, I::F64Div, set(pe)];
        ops![
            get(n),
            I::I32Const(2),
            I::I32And,
            when(),
            get(p),
            set(r),
            get(pe),
            set(re),
            I::End
        ];
        ops![get(n), I::I32Const(1), I::I32And, when()];
        ops![get(p), I::F64Sqrt, I::LocalTee(size), I::F64Neg, get(size), get(p)];
        ops.push(fused());
        ops![
            get(pe),
            I::F64Add,
            get(size),
            get(size),
            I::F64Add,
            I::F64Div,
            set(pe),
            get(size),
            set(p)
        ];
        ops![get(n), I::I32Const(2), I::I32And, when()];
        mul!(r, re, p, pe, false);
        ops![I::Else, get(p), set(r), get(pe), set(re), I::End, I::End, I::End];
        ops![get(base), set(p), num(0.0), set(pe)];
        for bit in [4, 8, 16, 32] {
            if bit > 4 {
                mul!(p, pe, p, pe, bit == 8);
            }
            ops![get(n), I::I32Const(bit), I::I32And, when()];
            ops![get(n), I::I32Const(bit - 1), I::I32And, when()];
            mul!(r, re, p, pe, false);
            ops![I::Else, get(p), set(r), get(pe), set(re), I::End, I::End];
        }
        ops![
            get(exponent),
            num(0.0),
            I::F64Lt,
            when(),
            num(1.0),
            get(r),
            I::F64Div,
            set(h)
        ];
        ops![get(h), get(h), I::F64Neg, get(r), num(1.0)];
        ops.push(fused());
        ops![
            get(h),
            get(re),
            I::F64Mul,
            I::F64Sub,
            I::F64Mul,
            set(re),
            get(h),
            set(r),
            I::End
        ];
        ops![get(r), get(re), I::F64Add, set(h)];
        ops![
            get(h),
            I::F64Abs,
            num(1e-250),
            I::F64Gt,
            get(h),
            I::F64Abs,
            num(1e250),
            I::F64Lt,
            I::I32And
        ];
        ops![
            get(h),
            get(r),
            get(h),
            I::F64Sub,
            get(re),
            I::F64Add,
            num(1.1),
            I::F64Mul,
            I::F64Add
        ];
        ops![
            get(h),
            I::F64Eq,
            I::I32And,
            when(),
            get(h),
            I::Return,
            I::End,
            I::End,
            I::End
        ];
    }
    ops![get(base), get(exponent)];
    ops.extend([call(REAL_POW, &[VTy::F64; 2]), Op::Wasm(I::End)]);
    ops
}

/// Whether the C runtime calls `name` only to report an error.
fn raises_error(name: &str) -> bool {
    matches!(
        name,
        "omc_assert_in_function"
            | "omc_assert_message"
            | "omc_assert_equation"
            | "omc_assert_model_error"
            | "omc_assert_value"
            | "omc_array_bounds_error"
            | "omc_index_out_of_bounds"
            | "omc_division_by_zero"
            | "omc_invalid_root"
            | "omc_attribute_message"
            | "ModelicaError"
    )
}

/// How many of the first parameters of `name` are for the call only: the array
/// functions of the C runtime keep no pointer to a `base_array_t`.
fn borrowed_arrays(name: &str) -> u32 {
    const OMC: [&str; 3] = ["omc_array_", "omc_string_array_", "omc_record_array_"];
    const TYPED: [&str; 6] = [
        "real_array",
        "integer_array",
        "boolean_array",
        "string_array",
        "generic_array",
        "base_array",
    ];
    let all = match name {
        "omc_array_wrap" | "simple_alloc_1d_base_array" | "simple_alloc_2d_base_array" => return 1,
        _ if name.starts_with("omc_") => OMC.iter().any(|t| name.starts_with(t)),
        _ => TYPED.iter().any(|t| name.contains(t)),
    };
    if all { u32::MAX } else { 0 }
}

struct Frame {
    /// The block after the frame's `end`.
    next: LLVMBasicBlockRef,
    /// A loop's header, which a branch to the frame targets.
    header: Option<LLVMBasicBlockRef>,
    /// The `else` block of an `if` until its `else` comes.
    els: Option<LLVMBasicBlockRef>,
    height: usize,
    /// The type of the result and its slot.
    result: Option<(LLVMTypeRef, LLVMValueRef)>,
}

impl LlvmModule {
    pub(crate) fn new(name: &str) -> Result<Self> {
        INIT.call_once(|| unsafe {
            LLVMInitializeX86TargetInfo();
            LLVMInitializeX86Target();
            LLVMInitializeX86TargetMC();
            LLVMInitializeX86AsmPrinter();
            LLVMInitializeAArch64TargetInfo();
            LLVMInitializeAArch64Target();
            LLVMInitializeAArch64TargetMC();
            LLVMInitializeAArch64AsmPrinter();
            // The machine scheduler is quadratic in the memory operations of a
            // region: keep the regions of long equation runs small.
            let options = std::env::var("OMC_LLVM_OPTIONS").unwrap_or_default();
            let huge = (!options.contains("-dag-maps-huge-region")).then_some("-dag-maps-huge-region=64");
            let args: Vec<CString> = ["omc"]
                .into_iter()
                .chain(huge)
                .chain(options.split_whitespace())
                .map(cstring)
                .collect();
            let argv: Vec<*const c_char> = args.iter().map(|a| a.as_ptr()).collect();
            llvm_sys::support::LLVMParseCommandLineOptions(argv.len() as i32, argv.as_ptr(), NONAME);
        });
        unsafe {
            let machine = super::machine::current();
            let default = LLVMGetDefaultTargetTriple();
            let cross = machine.triple.map(cstring);
            let triple: *const c_char = cross.as_ref().map_or(default.cast_const(), |t| t.as_ptr());
            let mut target = null_mut();
            let mut err = null_mut();
            if LLVMGetTargetFromTriple(triple, &mut target, &mut err) != 0 {
                message(err);
                LLVMDisposeMessage(default);
                return Err("Codegen: target not supported by LLVM");
            }
            let host = message(LLVMGetHostCPUName());
            let cpu = match (std::env::var("OMC_LLVM_CPU"), machine.cpu) {
                (Ok(c), _) if c != "native" => c,
                (Ok(_), _) | (_, super::machine::Cpu::Native) if cross.is_none() => host.clone(),
                (_, super::machine::Cpu::Named(c)) => c.into(),
                _ => "generic".into(),
            };
            let features = match cpu == host {
                true => message(LLVMGetHostCPUFeatures()),
                false => String::new(),
            };
            let fma = machine.arch == super::machine::Arch::Aarch64
                || matches!(cpu.as_str(), "x86-64-v3" | "x86-64-v4")
                || features.split(',').any(|f| f == "+fma");
            let features = cstring(&features);
            let cpu = cstring(&cpu);
            let level = match machine.opt {
                0 => LLVMCodeGenOptLevel::LLVMCodeGenLevelNone,
                1 => LLVMCodeGenOptLevel::LLVMCodeGenLevelLess,
                2 => LLVMCodeGenOptLevel::LLVMCodeGenLevelDefault,
                _ => LLVMCodeGenOptLevel::LLVMCodeGenLevelAggressive,
            };
            let reloc = match machine.os == super::machine::Os::Windows {
                true => LLVMRelocMode::LLVMRelocDefault,
                false => LLVMRelocMode::LLVMRelocPIC,
            };
            let tm = LLVMCreateTargetMachine(
                target,
                triple,
                cpu.as_ptr(),
                features.as_ptr(),
                level,
                reloc,
                LLVMCodeModel::LLVMCodeModelDefault,
            );
            let ctx = LLVMContextCreate();
            LLVMContextSetDiscardValueNames(ctx, 1);
            let module = LLVMModuleCreateWithNameInContext(cstring(name).as_ptr(), ctx);
            LLVMSetTarget(module, triple);
            let layout = LLVMCreateTargetDataLayout(tm);
            LLVMSetModuleDataLayout(module, layout);
            LLVMDisposeTargetData(layout);
            LLVMDisposeMessage(default);
            let t = Types {
                void: LLVMVoidTypeInContext(ctx),
                i1: LLVMInt1TypeInContext(ctx),
                i8: LLVMInt8TypeInContext(ctx),
                i16: LLVMInt16TypeInContext(ctx),
                i32: LLVMInt32TypeInContext(ctx),
                i64: LLVMInt64TypeInContext(ctx),
                f64: LLVMDoubleTypeInContext(ctx),
                ptr: LLVMPointerTypeInContext(ctx, 0),
            };
            Ok(LlvmModule {
                ctx,
                module,
                builder: LLVMCreateBuilderInContext(ctx),
                tm,
                t,
                data: HashMap::default(),
                arrays: HashMap::default(),
                statics: HashMap::default(),
                intrinsics: HashMap::default(),
                opt: machine.opt,
                fma,
            })
        }
    }

    fn vty(&self, v: VTy) -> LLVMTypeRef {
        match v {
            VTy::I32 => self.t.i32,
            VTy::F64 => self.t.f64,
            VTy::Ptr => self.t.ptr,
        }
    }

    fn clif_ty(&self, t: cranelift_codegen::ir::Type) -> LLVMTypeRef {
        use cranelift_codegen::ir::types;
        match t {
            types::F64 => self.t.f64,
            types::I32 => self.t.i32,
            _ => self.t.i64,
        }
    }

    fn fn_type(&self, params: &[LLVMTypeRef], result: LLVMTypeRef) -> LLVMTypeRef {
        let mut p = params.to_vec();
        unsafe { LLVMFunctionType(result, p.as_mut_ptr(), p.len() as c_uint, 0) }
    }

    fn struct_type(&self, ebs: &[(cranelift_codegen::ir::Type, u32, u32)]) -> LLVMTypeRef {
        let mut fields: Vec<LLVMTypeRef> = ebs.iter().map(|(t, ..)| self.clif_ty(*t)).collect();
        match fields.len() {
            1 => fields[0],
            _ => unsafe { LLVMStructTypeInContext(self.ctx, fields.as_mut_ptr(), fields.len() as c_uint, 0) },
        }
    }

    /// `byval` or `sret` of a struct of `size` bytes.
    fn struct_attr(&self, (kind, size): (&CStr, u32)) -> LLVMAttributeRef {
        unsafe {
            let ty = LLVMArrayType2(self.t.i64, u64::from(size.div_ceil(8)));
            let kind = LLVMGetEnumAttributeKindForName(kind.as_ptr(), kind.count_bytes());
            LLVMCreateTypeAttribute(self.ctx, kind, ty)
        }
    }

    /// The machine signature of a C function, and the parameters (0-based)
    /// that are structs copied to the stack (`byval`) or the result in x8 (`sret`).
    fn c_sig(
        &self,
        params: &[VTy],
        result: Option<VTy>,
        agg: Option<&crate::Codegen::lower::CAggSig>,
    ) -> Result<(LLVMTypeRef, Vec<(usize, (&'static CStr, u32))>, super::clif::Abi)> {
        let abi = c_abi(params, result, agg)?;
        let mut types = Vec::new();
        let mut byval = Vec::new();
        for (i, (p, pass)) in params.iter().zip(&abi.pass).enumerate() {
            match pass {
                ParamPass::Scalar => types.push(self.vty(*p)),
                ParamPass::Regs(ebs) => types.extend(ebs.iter().map(|(t, ..)| self.clif_ty(*t))),
                ParamPass::Memory => {
                    let size = agg
                        .and_then(|a| a.params.get(i).cloned().flatten())
                        .ok_or(INTERNAL)?
                        .size;
                    byval.push((types.len(), (c"byval", size)));
                    types.push(self.t.ptr);
                }
                ParamPass::Sret if matches!(abi.result, ResultPass::SretX8) => {
                    let size = agg.and_then(|a| a.result.as_ref()).ok_or(INTERNAL)?.size;
                    byval.push((types.len(), (c"sret", size)));
                    types.push(self.t.ptr);
                }
                ParamPass::Sret | ParamPass::Pointer(_) => types.push(self.t.ptr),
                ParamPass::Hidden(_) => {}
            }
        }
        let ret = match &abi.result {
            ResultPass::None | ResultPass::SretX8 => self.t.void,
            ResultPass::Scalar(_) => self.vty(result.ok_or(INTERNAL)?),
            ResultPass::Sret => self.t.ptr,
            ResultPass::Regs(ebs) => self.struct_type(ebs),
        };
        Ok((self.fn_type(&types, ret), byval, abi))
    }

    /// The function `name` of this module or another object.
    fn function(&self, name: &str, ty: LLVMTypeRef) -> LLVMValueRef {
        let n = cstring(name);
        unsafe {
            let f = LLVMGetNamedFunction(self.module, n.as_ptr());
            if !f.is_null() {
                return f;
            }
            let f = LLVMAddFunction(self.module, n.as_ptr(), ty);
            self.runtime_attributes(f, name);
            f
        }
    }

    /// What LLVM cannot see about the function `name` of the C runtime.
    unsafe fn runtime_attributes(&self, f: LLVMValueRef, name: &str) {
        unsafe {
            let add = |index: u32, attr: &CStr| {
                let kind = LLVMGetEnumAttributeKindForName(attr.as_ptr(), attr.count_bytes());
                if kind != 0 {
                    LLVMAddAttributeAtIndex(f, index, LLVMCreateEnumAttribute(self.ctx, kind, 0));
                }
            };
            if raises_error(name) {
                add(u32::MAX, c"cold");
            }
            if name == "real_real_pow" || BUILTINS.iter().any(|b| b.0 == name) {
                // `memory(none)`: nothing reads errno.
                for attr in [c"memory", c"willreturn", c"nounwind"] {
                    add(u32::MAX, attr);
                }
            }
            for p in 0..borrowed_arrays(name).min(LLVMCountParams(f)) {
                if LLVMTypeOf(LLVMGetParam(f, p)) == self.t.ptr {
                    // `captures(none)`, before LLVM 21 `nocapture`.
                    add(p + 1, c"captures");
                    add(p + 1, c"nocapture");
                }
            }
            if matches!(
                name,
                "omc_array_nr_of_elements_p" | "omc_array_size_p" | "omc_array_copy_data_p" | "omc_array_alloc_copy_p"
            ) {
                add(1, c"readonly");
            }
        }
    }

    fn plain_fn_type(&self, f: &CFn) -> LLVMTypeRef {
        let params: Vec<LLVMTypeRef> = f.params.iter().map(|p| self.vty(*p)).collect();
        let ret = f.result.map_or(self.t.void, |r| self.vty(r));
        self.fn_type(&params, ret)
    }

    /// The data symbol `name` of another object, or of this module.
    fn global(&self, name: &str) -> LLVMValueRef {
        let n = cstring(name);
        unsafe {
            let g = LLVMGetNamedGlobal(self.module, n.as_ptr());
            if !g.is_null() {
                return g;
            }
            LLVMAddGlobal(self.module, self.t.i8, n.as_ptr())
        }
    }

    /// Read-only data with these bytes, made once for a module.
    fn constant(&mut self, bytes: &[u8], align: u32) -> LLVMValueRef {
        if let Some(g) = self.data.get(bytes) {
            unsafe {
                if LLVMGetAlignment(*g) < align {
                    LLVMSetAlignment(*g, align);
                }
            }
            return *g;
        }
        unsafe {
            // LLVM 18 has no LLVMConstStringInContext2.
            #[allow(deprecated)]
            let init = LLVMConstStringInContext(self.ctx, bytes.as_ptr() as *const c_char, bytes.len() as u32, 1);
            let g = LLVMAddGlobal(self.module, LLVMTypeOf(init), NONAME);
            LLVMSetInitializer(g, init);
            LLVMSetGlobalConstant(g, 1);
            LLVMSetLinkage(g, LLVMLinkage::LLVMPrivateLinkage);
            LLVMSetUnnamedAddress(g, LLVMUnnamedAddr::LLVMGlobalUnnamedAddr);
            LLVMSetAlignment(g, align);
            self.data.insert(bytes.to_vec(), g);
            g
        }
    }

    /// The read-only `base_array_t` of a constant array, made once for a module.
    fn array(&mut self, a: &std::sync::Arc<CArray>) -> LLVMValueRef {
        if let Some(g) = self.arrays.get(a) {
            return *g;
        }
        let [sizes, data] = a.addresses().map(|(_, bytes, at)| unsafe {
            let mut at = [LLVMConstInt(self.t.i64, u64::from(at), 0)];
            LLVMConstInBoundsGEP2(self.t.i8, self.constant(bytes, 8), at.as_mut_ptr(), 1)
        });
        unsafe {
            let int = |v: u32| LLVMConstInt(self.t.i32, u64::from(v), 0);
            let mut fields = [int(a.ndims), sizes, data, int(0), int(0)];
            let init = LLVMConstStructInContext(self.ctx, fields.as_mut_ptr(), fields.len() as c_uint, 0);
            let g = LLVMAddGlobal(self.module, LLVMTypeOf(init), NONAME);
            LLVMSetInitializer(g, init);
            LLVMSetGlobalConstant(g, 1);
            LLVMSetLinkage(g, LLVMLinkage::LLVMPrivateLinkage);
            LLVMSetUnnamedAddress(g, LLVMUnnamedAddr::LLVMGlobalUnnamedAddr);
            LLVMSetAlignment(g, 8);
            self.arrays.insert(a.clone(), g);
            g
        }
    }

    fn intrinsic(&mut self, name: &'static str, overloads: &[LLVMTypeRef]) -> Result<(LLVMValueRef, LLVMTypeRef)> {
        if let Some(i) = self.intrinsics.get(name) {
            return Ok(*i);
        }
        let mut o = overloads.to_vec();
        unsafe {
            let id = LLVMLookupIntrinsicID(name.as_ptr() as *const c_char, name.len());
            if id == 0 {
                return Err(INTERNAL);
            }
            let f = LLVMGetIntrinsicDeclaration(self.module, id, o.as_mut_ptr(), o.len());
            let ty = LLVMIntrinsicGetType(self.ctx, id, o.as_mut_ptr(), o.len());
            self.intrinsics.insert(name, (f, ty));
            Ok((f, ty))
        }
    }

    /// Define the exported functions, all or none: a function whose body cannot
    /// be translated leaves the others of the call declarations.
    pub(crate) fn define(&mut self, functions: &[Def]) -> Result<()> {
        let mut made = Vec::with_capacity(functions.len());
        for f in functions {
            match self.define_one(f) {
                Ok(func) => made.push(func),
                Err(e) => {
                    crate::Codegen::lower::note_decline_in(f.name);
                    for func in made {
                        strip_body(func);
                    }
                    return Err(e);
                }
            }
        }
        Ok(())
    }

    fn define_one(&mut self, f: &Def) -> Result<LLVMValueRef> {
        let (ty, byval, abi) = self.c_sig(f.params, f.result, f.agg)?;
        let name = cstring(f.name);
        let func = unsafe {
            let old = LLVMGetNamedFunction(self.module, name.as_ptr());
            if !old.is_null() && LLVMCountBasicBlocks(old) != 0 {
                return Err("Codegen: duplicate function");
            }
            let func = LLVMAddFunction(self.module, name.as_ptr(), ty);
            if !old.is_null() {
                LLVMReplaceAllUsesWith(old, func);
                LLVMDeleteFunction(old);
                LLVMSetValueName2(func, name.as_ptr(), f.name.len());
            }
            let nounwind = LLVMGetEnumAttributeKindForName(c"nounwind".as_ptr(), 8);
            LLVMAddAttributeAtIndex(func, u32::MAX, LLVMCreateEnumAttribute(self.ctx, nounwind, 0));
            for (i, attr) in &byval {
                LLVMAddAttributeAtIndex(func, *i as u32 + 1, self.struct_attr(*attr));
            }
            for (i, size) in f.agg.iter().flat_map(|a| &a.inputs) {
                let at = 1 + abi.pass[..*i].iter().map(ParamPass::machine_params).sum::<u32>();
                for (kind, value) in [(c"noalias", 0), (c"dereferenceable", u64::from(*size))] {
                    let kind = LLVMGetEnumAttributeKindForName(kind.as_ptr(), kind.count_bytes());
                    LLVMAddAttributeAtIndex(func, at, LLVMCreateEnumAttribute(self.ctx, kind, value));
                }
            }
            func
        };
        let r = self.translate(func, f, &abi);
        if r.is_err() {
            strip_body(func);
            return r.map(|()| func);
        }
        let broken = unsafe {
            LLVMVerifyFunction(
                func,
                match std::env::var("OMC_NATIVE_STATS").is_ok_and(|v| v == "2") {
                    true => LLVMVerifierFailureAction::LLVMPrintMessageAction,
                    false => LLVMVerifierFailureAction::LLVMReturnStatusAction,
                },
            )
        };
        if broken != 0 {
            strip_body(func);
            return Err("Codegen: generated IR does not verify (internal error)");
        }
        Ok(func)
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
        let mut bytes = vec![0u8; size];
        for (offset, field) in fields {
            if let Field::I32(value) = field {
                bytes[*offset..*offset + 4].copy_from_slice(&value.to_ne_bytes());
            }
        }
        let mut addrs: Vec<(usize, LLVMValueRef)> = Vec::new();
        for (offset, field) in fields {
            let v = match field {
                Field::Function(f) => {
                    let ty = self.plain_fn_type(f);
                    self.function(&f.name, ty)
                }
                Field::Symbol(symbol) => self.global(symbol),
                Field::Bytes(b, align) => self.constant(b, *align as u32),
                Field::I32(_) => continue,
            };
            addrs.push((*offset, v));
        }
        addrs.sort_by_key(|(o, _)| *o);
        let mut parts = Vec::new();
        let mut at = 0;
        #[allow(deprecated)]
        let raw =
            |b: &[u8]| unsafe { LLVMConstStringInContext(self.ctx, b.as_ptr() as *const c_char, b.len() as u32, 1) };
        for (offset, v) in addrs {
            if offset > at {
                parts.push(raw(&bytes[at..offset]));
            }
            parts.push(v);
            at = offset + 8;
        }
        if at < size {
            parts.push(raw(&bytes[at..]));
        }
        let n = cstring(name);
        unsafe {
            let init = LLVMConstStructInContext(self.ctx, parts.as_mut_ptr(), parts.len() as c_uint, 1);
            let old = LLVMGetNamedGlobal(self.module, n.as_ptr());
            if !old.is_null() && !LLVMGetInitializer(old).is_null() {
                return Err("Codegen: cannot define a struct");
            }
            let g = LLVMAddGlobal(self.module, LLVMTypeOf(init), NONAME);
            if !old.is_null() {
                LLVMReplaceAllUsesWith(old, g);
                LLVMDeleteGlobal(old);
            }
            LLVMSetValueName2(g, n.as_ptr(), name.len());
            LLVMSetInitializer(g, init);
            LLVMSetGlobalConstant(g, (!writable) as i32);
            LLVMSetAlignment(g, 8);
        }
        Ok(())
    }

    /// Calls of `real_real_pow` go to a copy in this module. It is not a local
    /// function: LLVM changes the parameters of these, and [`Self::drop_real_pow`]
    /// needs calls that fit the C runtime.
    fn define_real_pow(&mut self) -> Result<()> {
        unsafe {
            let runtime = LLVMGetNamedFunction(self.module, cstring(REAL_POW).as_ptr());
            if runtime.is_null() {
                return Ok(());
            }
            LLVMSetValueName2(runtime, cstring(REAL_POW_COPY).as_ptr(), REAL_POW_COPY.len());
            let func = self.define_one(&Def {
                name: REAL_POW_COPY,
                params: &[VTy::F64, VTy::F64],
                result: Some(VTy::F64),
                locals: &[VTy::F64, VTy::F64, VTy::F64, VTy::F64, VTy::F64, VTy::F64, VTy::I32],
                ops: &real_pow_ops(self.fma),
                agg: None,
            })?;
            let hint = LLVMGetEnumAttributeKindForName(c"inlinehint".as_ptr(), 10);
            LLVMAddAttributeAtIndex(func, u32::MAX, LLVMCreateEnumAttribute(self.ctx, hint, 0));
        }
        Ok(())
    }

    /// The calls of the copy that are not inline, because the exponent is not
    /// constant, go to the C runtime.
    fn drop_real_pow(&mut self) {
        unsafe {
            let func = LLVMGetNamedFunction(self.module, cstring(REAL_POW_COPY).as_ptr());
            let runtime = LLVMGetNamedFunction(self.module, cstring(REAL_POW).as_ptr());
            if !func.is_null() && !runtime.is_null() {
                LLVMReplaceAllUsesWith(func, runtime);
                LLVMDeleteFunction(func);
            }
        }
    }

    /// Optimizes the module and writes the object file `path`.
    pub(crate) fn write(mut self, path: &str) -> Result<()> {
        if self.opt > 0 {
            self.define_real_pow()?;
        }
        unsafe {
            let passes = std::env::var("OMC_LLVM_PASSES").unwrap_or_else(|_| match self.opt {
                0 => "function(sroa,early-cse,simplifycfg)".to_string(),
                level => format!("default<O{level}>"),
            });
            let opts = LLVMCreatePassBuilderOptions();
            let err = LLVMRunPasses(self.module, cstring(&passes).as_ptr(), self.tm, opts);
            LLVMDisposePassBuilderOptions(opts);
            if !err.is_null() {
                let m = llvm_sys::error::LLVMGetErrorMessage(err);
                eprintln!("Codegen: LLVM passes {passes}: {}", message(m));
                return Err("Codegen: LLVM pass pipeline failed");
            }
            self.drop_real_pow();
            if std::env::var_os("OMC_LLVM_DUMP").is_some() {
                let mut e = null_mut();
                LLVMPrintModuleToFile(self.module, cstring(&format!("{path}.ll")).as_ptr(), &mut e);
                message(e);
            }
            let mut e = null_mut();
            if LLVMTargetMachineEmitToFile(
                self.tm,
                self.module,
                cstring(path).as_ptr(),
                LLVMCodeGenFileType::LLVMObjectFile,
                &mut e,
            ) != 0
            {
                message(e);
                return Err("Codegen: cannot write the object file");
            }
        }
        Ok(())
    }

    fn translate(&mut self, func: LLVMValueRef, f: &Def, abi: &super::clif::Abi) -> Result<()> {
        let Def {
            params, locals, ops, ..
        } = f;
        unsafe {
            let entry = LLVMAppendBasicBlockInContext(self.ctx, func, NONAME);
            let body = LLVMAppendBasicBlockInContext(self.ctx, func, NONAME);
            let allocas = LLVMCreateBuilderInContext(self.ctx);
            LLVMPositionBuilderAtEnd(allocas, entry);
            LLVMPositionBuilderAtEnd(self.builder, body);
            let mut t = Translator {
                m: self,
                func,
                allocas,
                vars: Vec::with_capacity(params.len() + locals.len()),
                stack: Vec::new(),
                frames: Vec::new(),
                ret: abi.result.clone(),
                result: f.result,
                reachable: true,
                dead_depth: 0,
                after_nop: false,
            };
            let r = t.body(f, abi, ops);
            let entry_end = t.allocas;
            if r.is_ok() {
                LLVMBuildBr(entry_end, body);
            }
            LLVMDisposeBuilder(entry_end);
            r
        }
    }
}

/// Make the function `f` a declaration again.
fn strip_body(f: LLVMValueRef) {
    unsafe {
        let ty = LLVMGlobalGetValueType(f);
        let decl = LLVMAddFunction(LLVMGetGlobalParent(f), NONAME, ty);
        let mut len = 0;
        let name = LLVMGetValueName2(f, &mut len);
        let name = CStr::from_ptr(name).to_owned();
        LLVMReplaceAllUsesWith(f, decl);
        LLVMDeleteFunction(f);
        LLVMSetValueName2(decl, name.as_ptr(), len);
    }
}

struct Translator<'a> {
    m: &'a mut LlvmModule,
    func: LLVMValueRef,
    /// A builder at the end of the entry block, which holds the stack slots.
    allocas: LLVMBuilderRef,
    /// The slot and type of each local.
    vars: Vec<(LLVMValueRef, LLVMTypeRef)>,
    stack: Vec<LLVMValueRef>,
    frames: Vec<Frame>,
    ret: ResultPass,
    result: Option<VTy>,
    reachable: bool,
    /// Blocks opened in unreachable code.
    dead_depth: usize,
    /// The last operation was a `nop`: an `if` that follows is unlikely.
    after_nop: bool,
}

impl Translator<'_> {
    fn b(&self) -> LLVMBuilderRef {
        self.m.builder
    }

    fn slot(&self, ty: LLVMTypeRef, align: u32) -> LLVMValueRef {
        unsafe {
            let a = LLVMBuildAlloca(self.allocas, ty, NONAME);
            LLVMSetAlignment(a, align);
            a
        }
    }

    fn block(&self) -> LLVMBasicBlockRef {
        unsafe { LLVMAppendBasicBlockInContext(self.m.ctx, self.func, NONAME) }
    }

    /// Go on in `bb`, placed after the current block: `-O0` keeps the order.
    fn switch_to(&self, bb: LLVMBasicBlockRef) {
        unsafe {
            LLVMMoveBasicBlockAfter(bb, LLVMGetInsertBlock(self.b()));
            LLVMPositionBuilderAtEnd(self.b(), bb);
        }
    }

    fn i32c(&self, v: i64) -> LLVMValueRef {
        unsafe { LLVMConstInt(self.m.t.i32, v as u64, 1) }
    }

    fn i64c(&self, v: i64) -> LLVMValueRef {
        unsafe { LLVMConstInt(self.m.t.i64, v as u64, 1) }
    }

    fn type_of(v: LLVMValueRef) -> LLVMTypeRef {
        unsafe { LLVMTypeOf(v) }
    }

    fn is_word(&self, v: LLVMValueRef) -> bool {
        let t = Self::type_of(v);
        t == self.m.t.ptr || t == self.m.t.i64
    }

    fn body(&mut self, f: &Def, abi: &super::clif::Abi, ops: &[Op]) -> Result<()> {
        let (params, locals) = (f.params, f.locals);
        let incoming: Vec<LLVMValueRef> = (0..unsafe { LLVMCountParams(self.func) })
            .map(|i| unsafe { LLVMGetParam(self.func, i) })
            .collect();
        let mut incoming = incoming.into_iter();
        for (p, pass) in params.iter().zip(&abi.pass) {
            let ty = self.m.vty(*p);
            let var = self.slot(ty, 8);
            let v = match pass {
                ParamPass::Scalar | ParamPass::Memory | ParamPass::Sret | ParamPass::Pointer(_) => {
                    incoming.next().ok_or(INTERNAL)?
                }
                ParamPass::Regs(ebs) => {
                    let size = ebs.iter().map(|(_, _, n)| *n).sum::<u32>().next_multiple_of(8).max(8);
                    let addr = self.slot(unsafe { LLVMArrayType2(self.m.t.i64, u64::from(size / 8)) }, 8);
                    for (t, off, bytes) in ebs {
                        let mut v = incoming.next().ok_or(INTERNAL)?;
                        if self.m.clif_ty(*t) == self.m.t.i64 && *bytes == 4 {
                            v = unsafe { LLVMBuildTrunc(self.allocas, v, self.m.t.i32, NONAME) };
                        }
                        let a = self.gep_with(self.allocas, addr, *off as i64);
                        self.store_with(self.allocas, v, a);
                    }
                    addr
                }
                ParamPass::Hidden(size) => self.slot(
                    unsafe { LLVMArrayType2(self.m.t.i64, u64::from(size.div_ceil(8).max(1))) },
                    8,
                ),
            };
            self.store_with(self.allocas, v, var);
            self.vars.push((var, ty));
        }
        let zeroed = read_before_write(params.len(), locals.len(), ops);
        for (l, zeroed) in locals.iter().zip(&zeroed[params.len()..]) {
            let ty = self.m.vty(*l);
            let var = self.slot(ty, 8);
            if *zeroed {
                self.store_with(self.allocas, unsafe { LLVMConstNull(ty) }, var);
            }
            self.vars.push((var, ty));
        }
        let result = match &abi.result {
            ResultPass::Scalar(_) => {
                let ty = self.m.vty(self.result.ok_or(INTERNAL)?);
                Some((ty, self.slot(ty, 8)))
            }
            _ => None,
        };
        let next = self.block();
        self.frames.push(Frame {
            next,
            header: None,
            els: None,
            height: 0,
            result,
        });
        for op in ops {
            self.op(op)?;
        }
        if !self.frames.is_empty() {
            return Err(INTERNAL);
        }
        if self.reachable {
            self.ret()?;
        }
        Ok(())
    }

    fn pop(&mut self) -> Result<LLVMValueRef> {
        let v = self.stack.pop().ok_or(INTERNAL)?;
        Ok(match self.is_bool(v) {
            true => unsafe { LLVMBuildZExt(self.b(), v, self.m.t.i32, NONAME) },
            false => v,
        })
    }

    /// The result of a comparison, which [`Self::pop`] widens.
    fn is_bool(&self, v: LLVMValueRef) -> bool {
        Self::type_of(v) == self.m.t.i1
    }

    fn bools(&self) -> bool {
        let n = self.stack.len();
        n >= 2 && self.stack[n - 2..].iter().all(|v| self.is_bool(*v))
    }

    /// Pops a value of type `want`; a pointer-sized integer passes for a
    /// pointer and the other way around.
    fn pop_ty(&mut self, want: LLVMTypeRef) -> Result<LLVMValueRef> {
        let v = self.pop()?;
        self.coerce(v, want)
    }

    fn coerce(&self, v: LLVMValueRef, want: LLVMTypeRef) -> Result<LLVMValueRef> {
        let t = Self::type_of(v);
        let (p, i) = (self.m.t.ptr, self.m.t.i64);
        unsafe {
            Ok(match (t == want, t, want) {
                (true, ..) => v,
                (_, a, b) if a == i && b == p => LLVMBuildIntToPtr(self.b(), v, p, NONAME),
                (_, a, b) if a == p && b == i => LLVMBuildPtrToInt(self.b(), v, i, NONAME),
                (_, a, b) if a == self.m.t.i1 && b == self.m.t.i32 => LLVMBuildZExt(self.b(), v, b, NONAME),
                _ => return Err(BAD_TYPE),
            })
        }
    }

    fn pop2(&mut self, want: LLVMTypeRef) -> Result<(LLVMValueRef, LLVMValueRef)> {
        let y = self.pop_ty(want)?;
        let x = self.pop_ty(want)?;
        Ok((x, y))
    }

    fn truth(&mut self) -> Result<LLVMValueRef> {
        if let Some(c) = self.stack.pop_if(|v| Self::type_of(*v) == self.m.t.i1) {
            return Ok(c);
        }
        let c = self.pop_ty(self.m.t.i32)?;
        Ok(unsafe { LLVMBuildICmp(self.b(), IP::LLVMIntNE, c, self.i32c(0), NONAME) })
    }

    /// `!c`, as the opposite comparison where `c` is one.
    fn not(&self, c: LLVMValueRef) -> LLVMValueRef {
        let b = self.b();
        unsafe {
            if !LLVMIsAICmpInst(c).is_null() {
                let cc = match LLVMGetICmpPredicate(c) {
                    IP::LLVMIntEQ => IP::LLVMIntNE,
                    IP::LLVMIntNE => IP::LLVMIntEQ,
                    IP::LLVMIntSLT => IP::LLVMIntSGE,
                    IP::LLVMIntSGE => IP::LLVMIntSLT,
                    IP::LLVMIntSGT => IP::LLVMIntSLE,
                    IP::LLVMIntSLE => IP::LLVMIntSGT,
                    IP::LLVMIntULT => IP::LLVMIntUGE,
                    IP::LLVMIntUGE => IP::LLVMIntULT,
                    IP::LLVMIntUGT => IP::LLVMIntULE,
                    IP::LLVMIntULE => IP::LLVMIntUGT,
                };
                return LLVMBuildICmp(b, cc, LLVMGetOperand(c, 0), LLVMGetOperand(c, 1), NONAME);
            }
            if !LLVMIsAFCmpInst(c).is_null() {
                let cc = match LLVMGetFCmpPredicate(c) {
                    RP::LLVMRealOEQ => RP::LLVMRealUNE,
                    RP::LLVMRealUNE => RP::LLVMRealOEQ,
                    RP::LLVMRealOLT => RP::LLVMRealUGE,
                    RP::LLVMRealUGE => RP::LLVMRealOLT,
                    RP::LLVMRealOLE => RP::LLVMRealUGT,
                    RP::LLVMRealUGT => RP::LLVMRealOLE,
                    RP::LLVMRealOGT => RP::LLVMRealULE,
                    RP::LLVMRealULE => RP::LLVMRealOGT,
                    RP::LLVMRealOGE => RP::LLVMRealULT,
                    RP::LLVMRealULT => RP::LLVMRealOGE,
                    _ => return LLVMBuildNot(b, c, NONAME),
                };
                return LLVMBuildFCmp(b, cc, LLVMGetOperand(c, 0), LLVMGetOperand(c, 1), NONAME);
            }
            LLVMBuildNot(b, c, NONAME)
        }
    }

    fn bit(
        &mut self,
        f: unsafe extern "C" fn(LLVMBuilderRef, LLVMValueRef, LLVMValueRef, *const c_char) -> LLVMValueRef,
    ) -> Result<()> {
        if !self.bools() {
            return self.bin(self.m.t.i32, f);
        }
        let (y, x) = (self.truth()?, self.truth()?);
        self.stack.push(unsafe { f(self.b(), x, y, NONAME) });
        Ok(())
    }

    fn icmp(&mut self, cc: IP) -> Result<()> {
        let n = self.stack.len();
        let words = n >= 2 && self.stack[n - 2..].iter().all(|v| self.is_word(*v));
        let (x, y) = match words && matches!(cc, IP::LLVMIntEQ | IP::LLVMIntNE) {
            true => {
                let y = self.pop()?;
                let x = self.pop()?;
                match Self::type_of(x) == Self::type_of(y) {
                    true => (x, y),
                    false => (self.coerce(x, self.m.t.i64)?, self.coerce(y, self.m.t.i64)?),
                }
            }
            false => self.pop2(self.m.t.i32)?,
        };
        self.stack.push(unsafe { LLVMBuildICmp(self.b(), cc, x, y, NONAME) });
        Ok(())
    }

    fn fcmp(&mut self, cc: RP) -> Result<()> {
        let (x, y) = self.pop2(self.m.t.f64)?;
        self.stack.push(unsafe { LLVMBuildFCmp(self.b(), cc, x, y, NONAME) });
        Ok(())
    }

    fn bin(
        &mut self,
        ty: LLVMTypeRef,
        f: unsafe extern "C" fn(LLVMBuilderRef, LLVMValueRef, LLVMValueRef, *const c_char) -> LLVMValueRef,
    ) -> Result<()> {
        let (x, y) = self.pop2(ty)?;
        let v = unsafe { f(self.b(), x, y, NONAME) };
        self.stack.push(v);
        Ok(())
    }

    /// A wasm shift: the amount is taken modulo 32.
    fn shift(
        &mut self,
        f: unsafe extern "C" fn(LLVMBuilderRef, LLVMValueRef, LLVMValueRef, *const c_char) -> LLVMValueRef,
    ) -> Result<()> {
        let (x, y) = self.pop2(self.m.t.i32)?;
        let v = unsafe {
            let y = LLVMBuildAnd(self.b(), y, self.i32c(31), NONAME);
            f(self.b(), x, y, NONAME)
        };
        self.stack.push(v);
        Ok(())
    }

    fn call_intrinsic(
        &mut self,
        name: &'static str,
        overloads: &[LLVMTypeRef],
        args: &mut [LLVMValueRef],
    ) -> Result<LLVMValueRef> {
        let (f, ty) = self.m.intrinsic(name, overloads)?;
        Ok(unsafe { LLVMBuildCall2(self.b(), ty, f, args.as_mut_ptr(), args.len() as c_uint, NONAME) })
    }

    fn f64_intrinsic(&mut self, name: &'static str, arity: usize) -> Result<()> {
        let mut args = Vec::with_capacity(arity);
        for _ in 0..arity {
            args.push(self.pop_ty(self.m.t.f64)?);
        }
        args.reverse();
        let f64 = self.m.t.f64;
        let v = self.call_intrinsic(name, &[f64], &mut args)?;
        self.stack.push(v);
        Ok(())
    }

    fn mul_add(&mut self, form: MulAdd) -> Result<()> {
        let f64t = self.m.t.f64;
        let mut v = [self.pop_ty(f64t)?, self.pop_ty(f64t)?, self.pop_ty(f64t)?];
        v.reverse();
        if form.addend_first {
            v.rotate_left(1);
        }
        let [mut x, y, mut z] = v;
        let b = self.b();
        unsafe {
            if form.neg_addend {
                z = LLVMBuildFNeg(b, z, NONAME);
            }
            if form.neg_product {
                x = LLVMBuildFNeg(b, x, NONAME);
            }
            let v = match self.m.fma {
                true => self.call_intrinsic("llvm.fma", &[f64t], &mut [x, y, z])?,
                false => LLVMBuildFAdd(b, LLVMBuildFMul(b, x, y, NONAME), z, NONAME),
            };
            self.stack.push(v);
        }
        Ok(())
    }

    /// `i32.add`/`i32.sub`, which also move a pointer by an `i32`.
    fn add_sub(&mut self, add: bool) -> Result<()> {
        let y = self.pop()?;
        let x = self.pop()?;
        let (tx, ty) = (Self::type_of(x), Self::type_of(y));
        let t = &self.m.t;
        let b = self.b();
        let v = unsafe {
            if tx == t.i32 && ty == t.i32 {
                match add {
                    true => LLVMBuildAdd(b, x, y, NONAME),
                    false => LLVMBuildSub(b, x, y, NONAME),
                }
            } else if (tx == t.ptr || tx == t.i64) && ty == t.i32 {
                let mut off = LLVMBuildSExt(b, y, t.i64, NONAME);
                if !add {
                    off = LLVMBuildNeg(b, off, NONAME);
                }
                match tx == t.ptr {
                    true => self.gep_value(x, off),
                    false => LLVMBuildAdd(b, x, off, NONAME),
                }
            } else if tx == t.i32 && (ty == t.ptr || ty == t.i64) && add {
                let off = LLVMBuildSExt(b, x, t.i64, NONAME);
                match ty == t.ptr {
                    true => self.gep_value(y, off),
                    false => LLVMBuildAdd(b, off, y, NONAME),
                }
            } else {
                return Err(BAD_TYPE);
            }
        };
        self.stack.push(v);
        Ok(())
    }

    fn gep_value(&self, base: LLVMValueRef, off: LLVMValueRef) -> LLVMValueRef {
        let mut idx = [off];
        unsafe { LLVMBuildGEP2(self.b(), self.m.t.i8, base, idx.as_mut_ptr(), 1, NONAME) }
    }

    fn gep_with(&self, b: LLVMBuilderRef, base: LLVMValueRef, off: i64) -> LLVMValueRef {
        if off == 0 {
            return base;
        }
        let mut idx = [self.i64c(off)];
        unsafe { LLVMBuildGEP2(b, self.m.t.i8, base, idx.as_mut_ptr(), 1, NONAME) }
    }

    fn store_with(&self, b: LLVMBuilderRef, v: LLVMValueRef, addr: LLVMValueRef) {
        unsafe {
            let s = LLVMBuildStore(b, v, addr);
            LLVMSetAlignment(s, self.align_of(Self::type_of(v)));
        }
    }

    fn align_of(&self, t: LLVMTypeRef) -> u32 {
        let m = &self.m.t;
        if t == m.i8 {
            1
        } else if t == m.i16 {
            2
        } else if t == m.i32 {
            4
        } else {
            8
        }
    }

    fn address(&mut self) -> Result<LLVMValueRef> {
        self.pop_ty(self.m.t.ptr)
    }

    fn offset(m: &we::MemArg) -> Result<i64> {
        i32::try_from(m.offset).map(i64::from).map_err(|_| UNSUPPORTED)
    }

    fn load_at(&self, ty: LLVMTypeRef, addr: LLVMValueRef, off: i64) -> LLVMValueRef {
        let a = self.gep_with(self.b(), addr, off);
        unsafe {
            let v = LLVMBuildLoad2(self.b(), ty, a, NONAME);
            LLVMSetAlignment(v, self.align_of(ty));
            v
        }
    }

    fn load(&mut self, ty: LLVMTypeRef, off: i64) -> Result<()> {
        let a = self.address()?;
        let v = self.load_at(ty, a, off);
        self.stack.push(v);
        Ok(())
    }

    fn store(&mut self, ty: LLVMTypeRef, off: i64) -> Result<()> {
        let v = match ty == self.m.t.ptr {
            true => {
                let v = self.pop()?;
                if !self.is_word(v) {
                    return Err(BAD_TYPE);
                }
                v
            }
            false => self.pop_ty(ty)?,
        };
        let a = self.address()?;
        let a = self.gep_with(self.b(), a, off);
        self.store_with(self.b(), v, a);
        Ok(())
    }

    fn block_result(&self, bt: &we::BlockType) -> Result<Option<(LLVMTypeRef, LLVMValueRef)>> {
        let ty = match bt {
            we::BlockType::Empty => return Ok(None),
            we::BlockType::Result(we::ValType::I32) => self.m.t.i32,
            we::BlockType::Result(we::ValType::F64) => self.m.t.f64,
            _ => return Err(UNSUPPORTED),
        };
        Ok(Some((ty, self.slot(ty, 8))))
    }

    fn new_frame(&mut self, bt: &we::BlockType) -> Result<Frame> {
        Ok(Frame {
            next: self.block(),
            header: None,
            els: None,
            height: self.stack.len(),
            result: self.block_result(bt)?,
        })
    }

    /// Branch to the frame `depth` levels out, passing its result.
    fn branch(&mut self, depth: u32, keep: bool, cond: Option<LLVMValueRef>) -> Result<()> {
        let i = self.frames.len().checked_sub(1 + depth as usize).ok_or(INTERNAL)?;
        let dest = match self.frames[i].header {
            Some(h) => h,
            None => {
                if let Some((ty, slot)) = self.frames[i].result {
                    let v = match keep {
                        true => self.coerce(*self.stack.last().ok_or(INTERNAL)?, ty)?,
                        false => self.pop_ty(ty)?,
                    };
                    self.store_with(self.b(), v, slot);
                }
                self.frames[i].next
            }
        };
        unsafe {
            match cond {
                None => {
                    LLVMBuildBr(self.b(), dest);
                }
                Some(c) => {
                    let fall = self.block();
                    LLVMBuildCondBr(self.b(), c, dest, fall);
                    self.switch_to(fall);
                }
            }
        }
        Ok(())
    }

    /// Start the `else` of the innermost frame, an `if`.
    fn start_else(&mut self) -> Result<()> {
        let frame = self.frames.last_mut().ok_or(INTERNAL)?;
        let els = frame.els.take().ok_or(INTERNAL)?;
        let height = frame.height;
        self.switch_to(els);
        self.stack.truncate(height);
        Ok(())
    }

    /// Close the innermost frame, falling through to the block after it.
    fn end(&mut self) -> Result<()> {
        let frame = self.frames.pop().ok_or(INTERNAL)?;
        if frame.els.is_some() && frame.result.is_some() {
            return Err(INTERNAL);
        }
        if self.reachable {
            if let Some((ty, slot)) = frame.result {
                let v = self.pop_ty(ty)?;
                self.store_with(self.b(), v, slot);
            }
            unsafe { LLVMBuildBr(self.b(), frame.next) };
        }
        if let Some(els) = frame.els {
            self.switch_to(els);
            unsafe { LLVMBuildBr(self.b(), frame.next) };
        }
        self.switch_to(frame.next);
        self.stack.truncate(frame.height);
        if let Some((ty, slot)) = frame.result {
            let v = unsafe { LLVMBuildLoad2(self.b(), ty, slot, NONAME) };
            self.stack.push(v);
        }
        self.reachable = true;
        Ok(())
    }

    fn op(&mut self, op: &Op) -> Result<()> {
        self.op_inner(op).inspect_err(|e| {
            if *e == BAD_TYPE {
                crate::Codegen::lower::note_decline(|| format!("{op:?}"));
            }
        })
    }

    fn push(&mut self, v: LLVMValueRef) -> Result<()> {
        self.stack.push(v);
        Ok(())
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
        let (b, t) = (self.b(), &self.m.t);
        let (i32t, f64t, ptrt, i64t) = (t.i32, t.f64, t.ptr, t.i64);
        let i = match op {
            Op::Wasm(i) => i,
            Op::PtrLoad(off) => return self.load(ptrt, i64::from(*off)),
            Op::PtrStore(off) => return self.store(ptrt, i64::from(*off)),
            Op::CCall(f) => return self.c_call(f, None),
            Op::CCallPtr(f) if f.agg.is_some() => {
                let callee = self.pop_ty(ptrt)?;
                return self.c_call(f, Some(callee));
            }
            Op::CCallPtr(f) => {
                let callee = self.pop_ty(ptrt)?;
                let ty = self.m.plain_fn_type(f);
                return self.call_args(ty, callee, &f.params, f.result);
            }
            Op::CStr(s) => {
                let mut bytes = s.as_bytes().to_vec();
                bytes.push(0);
                let g = self.m.constant(&bytes, 1);
                return self.push(g);
            }
            Op::CInts(v) => {
                let g = self
                    .m
                    .constant(&v.iter().flat_map(|i| i.to_ne_bytes()).collect::<Vec<_>>(), 4);
                return self.push(g);
            }
            Op::CConst(bytes) => {
                let g = self.m.constant(bytes, 8);
                return self.push(g);
            }
            Op::CArray(a) => {
                let g = self.m.array(a);
                return self.push(g);
            }
            Op::CSymbol(name) => {
                let dll = super::machine::current().runtime_dll;
                let g = self.m.global(name);
                if dll {
                    unsafe { LLVMSetDLLStorageClass(g, LLVMDLLStorageClass::LLVMDLLImportStorageClass) };
                }
                return self.push(g);
            }
            Op::CNamed(name) => {
                let g = self.m.global(name);
                return self.push(g);
            }
            Op::CSize(value) => return self.push(self.i64c(i64::from(*value))),
            Op::CFnAddr(f) => {
                let ty = match f.agg.as_deref() {
                    Some(agg) => self.m.c_sig(&f.params, f.result, Some(agg))?.0,
                    None => self.m.plain_fn_type(f),
                };
                let v = self.m.function(&f.name, ty);
                return self.push(v);
            }
            Op::CLong(value) => {
                let v = match crate::Codegen::lower::c_layout::long_size() {
                    8 => self.i64c(i64::from(*value)),
                    _ => self.i32c(i64::from(*value)),
                };
                return self.push(v);
            }
            Op::F64MulAdd(form) => return self.mul_add(*form),
            Op::PtrIndex(scale) => {
                let index = self.pop()?;
                let index = match Self::type_of(index) {
                    t if t == i32t => unsafe { LLVMBuildSExt(b, index, i64t, NONAME) },
                    t if t == i64t || t == ptrt => self.coerce(index, i64t)?,
                    _ => return Err(BAD_TYPE),
                };
                let base = self.pop_ty(ptrt)?;
                let off = unsafe { LLVMBuildMul(b, index, self.i64c(i64::from(*scale)), NONAME) };
                let v = self.gep_value(base, off);
                return self.push(v);
            }
            Op::CScratch(size) => {
                let v = self.slot(unsafe { LLVMArrayType2(i64t, u64::from(size.div_ceil(8).max(1))) }, 8);
                return self.push(v);
            }
            Op::CStatic(n) => {
                let g = match self.m.statics.get(n) {
                    Some(g) => *g,
                    None => unsafe {
                        let g = LLVMAddGlobal(self.m.module, i32t, NONAME);
                        LLVMSetInitializer(g, LLVMConstNull(i32t));
                        LLVMSetLinkage(g, LLVMLinkage::LLVMPrivateLinkage);
                        LLVMSetAlignment(g, 4);
                        self.m.statics.insert(*n, g);
                        g
                    },
                };
                return self.push(g);
            }
        };
        unsafe {
            match i {
                I::Nop => {}
                I::Drop => {
                    self.pop()?;
                }
                I::LocalGet(l) => {
                    let (var, ty) = *self.vars.get(*l as usize).ok_or(INTERNAL)?;
                    let v = LLVMBuildLoad2(b, ty, var, NONAME);
                    self.stack.push(v);
                }
                I::LocalSet(l) | I::LocalTee(l) => {
                    let (var, ty) = *self.vars.get(*l as usize).ok_or(INTERNAL)?;
                    let v = self.pop_ty(ty)?;
                    self.store_with(b, v, var);
                    if matches!(i, I::LocalTee(_)) {
                        self.stack.push(v);
                    }
                }
                I::I32Const(c) => self.stack.push(self.i32c(i64::from(*c))),
                I::F64Const(c) => self.stack.push(LLVMConstReal(f64t, f64::from_bits(c.bits()))),
                I::I32Add => self.add_sub(true)?,
                I::I32Sub => self.add_sub(false)?,
                I::I32Mul => self.bin(i32t, LLVMBuildMul)?,
                I::I32DivS => self.bin(i32t, LLVMBuildSDiv)?,
                I::I32RemS => self.bin(i32t, LLVMBuildSRem)?,
                I::I32And => self.bit(LLVMBuildAnd)?,
                I::I32Or => self.bit(LLVMBuildOr)?,
                I::I32DivU => self.bin(i32t, LLVMBuildUDiv)?,
                I::I32RemU => self.bin(i32t, LLVMBuildURem)?,
                I::I32Xor => self.bin(i32t, LLVMBuildXor)?,
                I::I32Shl => self.shift(LLVMBuildShl)?,
                I::I32ShrS => self.shift(LLVMBuildAShr)?,
                I::I32ShrU => self.shift(LLVMBuildLShr)?,
                I::I32Eqz => {
                    let x = self.stack.pop().ok_or(INTERNAL)?;
                    self.stack.push(match self.is_bool(x) {
                        true => self.not(x),
                        false => LLVMBuildICmp(b, IP::LLVMIntEQ, x, LLVMConstNull(Self::type_of(x)), NONAME),
                    });
                }
                I::I32Eq => self.icmp(IP::LLVMIntEQ)?,
                I::I32Ne => self.icmp(IP::LLVMIntNE)?,
                I::I32LtS => self.icmp(IP::LLVMIntSLT)?,
                I::I32LeS => self.icmp(IP::LLVMIntSLE)?,
                I::I32GtS => self.icmp(IP::LLVMIntSGT)?,
                I::I32GeS => self.icmp(IP::LLVMIntSGE)?,
                I::I32LtU => self.icmp(IP::LLVMIntULT)?,
                I::I32LeU => self.icmp(IP::LLVMIntULE)?,
                I::I32GtU => self.icmp(IP::LLVMIntUGT)?,
                I::I32GeU => self.icmp(IP::LLVMIntUGE)?,
                I::F64Add => self.bin(f64t, LLVMBuildFAdd)?,
                I::F64Sub => self.bin(f64t, LLVMBuildFSub)?,
                I::F64Mul => self.bin(f64t, LLVMBuildFMul)?,
                I::F64Div => self.bin(f64t, LLVMBuildFDiv)?,
                I::F64Min => self.f64_intrinsic("llvm.minimum", 2)?,
                I::F64Max => self.f64_intrinsic("llvm.maximum", 2)?,
                I::F64Copysign => self.f64_intrinsic("llvm.copysign", 2)?,
                I::F64Neg => {
                    let x = self.pop_ty(f64t)?;
                    self.stack.push(LLVMBuildFNeg(b, x, NONAME));
                }
                I::F64Abs => self.f64_intrinsic("llvm.fabs", 1)?,
                I::F64Sqrt => self.f64_intrinsic("llvm.sqrt", 1)?,
                I::F64Floor => self.f64_intrinsic("llvm.floor", 1)?,
                I::F64Ceil => self.f64_intrinsic("llvm.ceil", 1)?,
                I::F64Trunc => self.f64_intrinsic("llvm.trunc", 1)?,
                I::F64Nearest => self.f64_intrinsic("llvm.roundeven", 1)?,
                I::F64Eq => self.fcmp(RP::LLVMRealOEQ)?,
                I::F64Ne => self.fcmp(RP::LLVMRealUNE)?,
                I::F64Lt => self.fcmp(RP::LLVMRealOLT)?,
                I::F64Le => self.fcmp(RP::LLVMRealOLE)?,
                I::F64Gt => self.fcmp(RP::LLVMRealOGT)?,
                I::F64Ge => self.fcmp(RP::LLVMRealOGE)?,
                I::F64ConvertI32S => {
                    let x = self.pop_ty(i32t)?;
                    self.stack.push(LLVMBuildSIToFP(b, x, f64t, NONAME));
                }
                I::F64ConvertI32U => {
                    let x = self.pop_ty(i32t)?;
                    self.stack.push(LLVMBuildUIToFP(b, x, f64t, NONAME));
                }
                // A C cast of an out-of-range value is undefined; saturate.
                I::I32TruncF64S | I::I32TruncSatF64S => {
                    let x = self.pop_ty(f64t)?;
                    let v = self.call_intrinsic("llvm.fptosi.sat", &[i32t, f64t], &mut [x])?;
                    self.stack.push(v);
                }
                I::Select => {
                    let c = self.truth()?;
                    let y = self.pop()?;
                    let x = self.pop()?;
                    let y = self.coerce(y, Self::type_of(x))?;
                    self.stack.push(LLVMBuildSelect(b, c, x, y, NONAME));
                }
                I::F64Load(m) => self.load(f64t, Self::offset(m)?)?,
                I::I32Load(m) => self.load(i32t, Self::offset(m)?)?,
                I::I32Load8U(m) => {
                    let off = Self::offset(m)?;
                    let a = self.address()?;
                    let v = self.load_at(self.m.t.i8, a, off);
                    self.stack.push(LLVMBuildZExt(b, v, i32t, NONAME));
                }
                I::F64Store(m) => self.store(f64t, Self::offset(m)?)?,
                I::I32Store(m) => self.store(i32t, Self::offset(m)?)?,
                I::I32Store16(m) => {
                    let off = Self::offset(m)?;
                    let v = self.pop_ty(i32t)?;
                    let v = LLVMBuildTrunc(b, v, self.m.t.i16, NONAME);
                    let a = self.address()?;
                    let a = self.gep_with(b, a, off);
                    self.store_with(b, v, a);
                }
                I::Block(bt) => {
                    let frame = self.new_frame(bt)?;
                    self.frames.push(frame);
                }
                I::Loop(bt) => {
                    let mut frame = self.new_frame(bt)?;
                    let header = self.block();
                    LLVMBuildBr(b, header);
                    self.switch_to(header);
                    frame.header = Some(header);
                    self.frames.push(frame);
                }
                I::If(bt) => {
                    let c = self.truth()?;
                    let mut frame = self.new_frame(bt)?;
                    let (then, els) = (self.block(), self.block());
                    let br = LLVMBuildCondBr(b, c, then, els);
                    if unlikely {
                        self.cold(br);
                    }
                    frame.els = Some(els);
                    self.frames.push(frame);
                    self.switch_to(then);
                }
                I::Else => {
                    let frame = self.frames.last().ok_or(INTERNAL)?;
                    let (next, result) = (frame.next, frame.result);
                    if let Some((ty, slot)) = result {
                        let v = self.pop_ty(ty)?;
                        self.store_with(b, v, slot);
                    }
                    LLVMBuildBr(b, next);
                    self.start_else()?;
                }
                I::End => self.end()?,
                I::Br(depth) => {
                    self.branch(*depth, false, None)?;
                    self.reachable = false;
                }
                I::BrIf(depth) => {
                    let c = self.truth()?;
                    self.branch(*depth, true, Some(c))?;
                }
                I::Return => {
                    self.ret()?;
                    self.reachable = false;
                }
                I::Unreachable => {
                    self.call_intrinsic("llvm.trap", &[], &mut [])?;
                    LLVMBuildUnreachable(b);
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
        }
        Ok(())
    }

    /// Mark the `then` branch of `br` unlikely.
    fn cold(&self, br: LLVMValueRef) {
        unsafe {
            let ctx = self.m.ctx;
            let kind = LLVMGetMDKindIDInContext(ctx, c"prof".as_ptr(), 4);
            let mut nodes = [
                LLVMMDStringInContext2(ctx, c"branch_weights".as_ptr(), 14),
                LLVMValueAsMetadata(LLVMConstInt(self.m.t.i32, 1, 0)),
                LLVMValueAsMetadata(LLVMConstInt(self.m.t.i32, 2000, 0)),
            ];
            let md = LLVMMDNodeInContext2(ctx, nodes.as_mut_ptr(), nodes.len());
            LLVMSetMetadata(br, kind, LLVMMetadataAsValue(ctx, md));
        }
    }

    /// A call of one of the `libm` functions the wasm module imports first.
    fn call(&mut self, index: u32) -> Result<()> {
        let (name, params, _) = BUILTINS.get(index as usize).ok_or_else(|| {
            crate::Codegen::lower::note_decline(|| "call of a wasm function".to_string());
            UNSUPPORTED
        })?;
        let ps = vec![VTy::F64; params.len()];
        let types = vec![self.m.t.f64; params.len()];
        let ty = self.m.fn_type(&types, self.m.t.f64);
        let f = self.m.function(name, ty);
        self.call_args(ty, f, &ps, Some(VTy::F64))
    }

    fn call_args(&mut self, ty: LLVMTypeRef, callee: LLVMValueRef, params: &[VTy], result: Option<VTy>) -> Result<()> {
        let mut args = Vec::with_capacity(params.len());
        for p in params.iter().rev() {
            let want = self.m.vty(*p);
            args.push(self.pop_ty(want)?);
        }
        args.reverse();
        let v = unsafe { LLVMBuildCall2(self.b(), ty, callee, args.as_mut_ptr(), args.len() as c_uint, NONAME) };
        if result.is_some() {
            self.stack.push(v);
        }
        Ok(())
    }

    /// Return the result: a struct in registers is read from where parameter
    /// 0 points.
    fn ret(&mut self) -> Result<()> {
        let b = self.b();
        unsafe {
            match self.ret.clone() {
                ResultPass::None | ResultPass::SretX8 => {
                    LLVMBuildRetVoid(b);
                }
                ResultPass::Scalar(_) => {
                    let ty = self.m.vty(self.result.ok_or(INTERNAL)?);
                    let v = self.pop_ty(ty)?;
                    LLVMBuildRet(b, v);
                }
                ResultPass::Sret => {
                    let (var, ty) = self.vars[0];
                    LLVMBuildRet(b, LLVMBuildLoad2(b, ty, var, NONAME));
                }
                ResultPass::Regs(ebs) => {
                    let (var, ty) = self.vars[0];
                    let addr = LLVMBuildLoad2(b, ty, var, NONAME);
                    let mut vals = self.load_eightbytes(addr, &ebs);
                    match vals.len() {
                        1 => LLVMBuildRet(b, vals[0]),
                        n => LLVMBuildAggregateRet(b, vals.as_mut_ptr(), n as c_uint),
                    };
                }
            }
        }
        Ok(())
    }

    fn load_eightbytes(
        &self,
        addr: LLVMValueRef,
        ebs: &[(cranelift_codegen::ir::Type, u32, u32)],
    ) -> Vec<LLVMValueRef> {
        ebs.iter()
            .map(|(t, off, bytes)| {
                let ty = self.m.clif_ty(*t);
                match ty == self.m.t.i64 && *bytes == 4 {
                    true => {
                        let v = self.load_at(self.m.t.i32, addr, i64::from(*off));
                        unsafe { LLVMBuildZExt(self.b(), v, self.m.t.i64, NONAME) }
                    }
                    false => self.load_at(ty, addr, i64::from(*off)),
                }
            })
            .collect()
    }

    /// A call of `f`, or of `pointer`, a pointer to a function of the type of `f`.
    fn c_call(&mut self, f: &CFn, pointer: Option<LLVMValueRef>) -> Result<()> {
        let Some(agg) = f.agg.as_deref() else {
            let ty = self.m.plain_fn_type(f);
            let callee = self.m.function(&f.name, ty);
            return self.call_args(ty, callee, &f.params, f.result);
        };
        let (ty, byval, abi) = self.m.c_sig(&f.params, f.result, Some(agg))?;
        let callee = pointer.unwrap_or_else(|| self.m.function(&f.name, ty));
        let mut ops = Vec::with_capacity(f.params.len());
        for p in f.params.iter().rev() {
            let want = self.m.vty(*p);
            ops.push(self.pop_ty(want)?);
        }
        ops.reverse();
        let mut args = Vec::new();
        let mut dest = None;
        for (v, pass) in ops.iter().zip(&abi.pass) {
            match pass {
                ParamPass::Scalar | ParamPass::Memory | ParamPass::Sret => args.push(*v),
                ParamPass::Regs(ebs) => args.extend(self.load_eightbytes(*v, ebs)),
                ParamPass::Hidden(_) => dest = Some(*v),
                ParamPass::Pointer(size) => {
                    let copy = self.slot(unsafe { LLVMArrayType2(self.m.t.i64, u64::from(size.div_ceil(8))) }, 8);
                    for off in (0..*size).step_by(4) {
                        let w = self.load_at(self.m.t.i32, *v, i64::from(off));
                        let a = self.gep_with(self.b(), copy, i64::from(off));
                        self.store_with(self.b(), w, a);
                    }
                    args.push(copy);
                }
            }
        }
        let b = self.b();
        let call = unsafe { LLVMBuildCall2(b, ty, callee, args.as_mut_ptr(), args.len() as c_uint, NONAME) };
        for (i, attr) in &byval {
            unsafe {
                LLVMAddCallSiteAttribute(call, *i as u32 + 1, self.m.struct_attr(*attr));
                if pointer.is_none() && LLVMCountBasicBlocks(callee) == 0 {
                    LLVMAddAttributeAtIndex(callee, *i as u32 + 1, self.m.struct_attr(*attr));
                }
            }
        }
        match &abi.result {
            ResultPass::None | ResultPass::Sret | ResultPass::SretX8 => {}
            ResultPass::Scalar(_) => self.stack.push(call),
            ResultPass::Regs(ebs) => {
                let addr = dest.ok_or(INTERNAL)?;
                for (k, (t, off, bytes)) in ebs.iter().enumerate() {
                    let mut v = match ebs.len() {
                        1 => call,
                        _ => unsafe { LLVMBuildExtractValue(b, call, k as c_uint, NONAME) },
                    };
                    if self.m.clif_ty(*t) == self.m.t.i64 && *bytes == 4 {
                        v = unsafe { LLVMBuildTrunc(b, v, self.m.t.i32, NONAME) };
                    }
                    let a = self.gep_with(b, addr, i64::from(*off));
                    self.store_with(b, v, a);
                }
            }
        }
        Ok(())
    }
}
