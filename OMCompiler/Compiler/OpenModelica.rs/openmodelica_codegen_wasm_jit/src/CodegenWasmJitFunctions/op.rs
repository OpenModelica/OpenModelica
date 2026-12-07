//! The instruction and value types of generated code: wasm instructions, plus
//! the operations and the type whose width follows the target's pointers.

use super::*;

/// `Ptr` is an address or a heap handle: an `i32` in wasm, pointer-sized in a
/// native target.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum VTy {
    I32,
    F64,
    Ptr,
}

impl VTy {
    pub(crate) fn val(self) -> we::ValType {
        match self {
            VTy::I32 | VTy::Ptr => we::ValType::I32,
            VTy::F64 => we::ValType::F64,
        }
    }
}

impl From<WTy> for VTy {
    fn from(w: WTy) -> Self {
        match w {
            WTy::I32 => VTy::I32,
            WTy::F64 => VTy::F64,
        }
    }
}

pub(crate) trait SigVTy {
    fn vty(&self) -> VTy;
}

impl SigVTy for SigTy {
    fn vty(&self) -> VTy {
        match self {
            SigTy::Real => VTy::F64,
            SigTy::Int | SigTy::Bool => VTy::I32,
            SigTy::Str | SigTy::Array { .. } | SigTy::Record { .. } | SigTy::Ptr | SigTy::Func { .. } => VTy::Ptr,
        }
    }
}

/// A C function: of the simulation runtime, or a generated Modelica function.
#[derive(Debug)]
pub(crate) struct CFn {
    pub(crate) name: std::borrow::Cow<'static, str>,
    pub(crate) params: std::borrow::Cow<'static, [VTy]>,
    pub(crate) result: Option<VTy>,
    /// The structs passed by value.
    pub(crate) agg: Option<Arc<CAggSig>>,
}

/// A C struct: its size and the offsets and types of its scalar members.
#[derive(Debug, PartialEq)]
pub(crate) struct CAgg {
    pub(crate) size: u32,
    pub(crate) fields: Vec<(u32, VTy)>,
}

/// The structs of a C signature that pass by value. A `Ptr` parameter with a
/// struct points at it; with a struct result, parameter 0 points at where the
/// result goes and the function has no other result.
#[derive(Debug, Default, PartialEq)]
pub(crate) struct CAggSig {
    pub(crate) params: Vec<Option<Arc<CAgg>>>,
    pub(crate) result: Option<Arc<CAgg>>,
}

impl CFn {
    pub(crate) const fn runtime(name: &'static str, params: &'static [VTy], result: Option<VTy>) -> Self {
        CFn {
            name: std::borrow::Cow::Borrowed(name),
            params: std::borrow::Cow::Borrowed(params),
            result,
            agg: None,
        }
    }
}

#[derive(Clone, Debug)]
pub(crate) enum Op {
    Wasm(we::Instruction<'static>),
    /// Load a `Ptr` from the address on the stack plus the byte offset.
    PtrLoad(u32),
    /// Store a `Ptr` at the address plus the byte offset: `[address, value]`.
    PtrStore(u32),
    /// Native code only: call a C function.
    CCall(Arc<CFn>),
    /// Native code only: call the C function whose address is on the stack, above
    /// its arguments.
    CCallPtr(Arc<CFn>),
    /// Native code only: push the address of a constant C string.
    CStr(Arc<str>),
    /// Native code only: push the address of a constant `int` array.
    CInts(Arc<[i32]>),
    /// Native code only: push the address of constant bytes, aligned to 8.
    CConst(Arc<[u8]>),
    /// Native code only: push the address of a variable of the C runtime.
    CSymbol(&'static str),
    /// Native code only: push the address of the constant with this name.
    CNamed(Arc<str>),
    /// Native code only: `[address, index]` to `address + index * scale`.
    PtrIndex(u32),
    /// Native code only: push a C `long`.
    CLong(i32),
    /// Native code only: push a C `size_t`.
    CSize(u32),
    /// Native code only: push the address of a C function.
    CFnAddr(Arc<CFn>),
    /// Native code only: push the address of this many bytes of the stack frame.
    CScratch(u32),
    /// Native code only: push the address of the `int` with this number, which
    /// starts at 0 and lives as long as the program.
    CStatic(u32),
}

impl From<we::Instruction<'static>> for Op {
    fn from(i: we::Instruction<'static>) -> Self {
        Op::Wasm(i)
    }
}

impl Op {
    pub(crate) fn wasm(self) -> we::Instruction<'static> {
        match self {
            Op::Wasm(i) => i,
            Op::PtrLoad(off) => we::Instruction::I32Load(mem_arg(off, 2)),
            Op::PtrStore(off) => we::Instruction::I32Store(mem_arg(off, 2)),
            Op::CCall(_)
            | Op::CCallPtr(_)
            | Op::CStr(_)
            | Op::CInts(_)
            | Op::CConst(_)
            | Op::CSymbol(_)
            | Op::CNamed(_)
            | Op::PtrIndex(_)
            | Op::CLong(_)
            | Op::CSize(_)
            | Op::CFnAddr(_)
            | Op::CScratch(_)
            | Op::CStatic(_) => {
                unreachable!("native operation in a wasm module")
            }
        }
    }
}

thread_local! {
    static DECLINE_DETAIL: std::cell::RefCell<Option<String>> = const { std::cell::RefCell::new(None) };
}

/// With `OMC_NATIVE_STATS`: say what made the native lowering give an equation
/// back to C, for the statistics.
pub(crate) fn note_decline(detail: impl FnOnce() -> String) {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    if *ON.get_or_init(|| std::env::var_os("OMC_NATIVE_STATS").is_some()) {
        DECLINE_DETAIL.with(|d| *d.borrow_mut() = Some(detail()));
    }
}

pub(crate) fn take_decline_detail() -> Option<String> {
    DECLINE_DETAIL.with(|d| d.borrow_mut().take())
}
